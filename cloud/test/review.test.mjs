// 독립 점검(docs/web/review-2026-11-28.md) 고침 — 단위 시험 (Cloudflare 없이 node, 가짜 D1)
import test from 'node:test';
import assert from 'node:assert/strict';
import * as guard from '../src/guard.mjs';
import { prepare, forgetTier, memberLimit, DEMO_WRITABLE } from '../src/tiers/index.mjs';
import { TIER_LIMITS } from '../src/tiers/limits.mjs';

/** 가짜 D1: auth_failures · churches · documents 만 (SQL 앞부분으로 고름) */
function fakeDb({ churches = ['c1'], tier = 'paid', docs = 0, bytes = 0 } = {}) {
  const fails = new Map();
  const db = {
    fails, writes: 0,
    prepare(sql) {
      return { bind: (...a) => ({
        first: async () => {
          if (/FROM auth_failures/.test(sql)) { const r = fails.get(`${a[0]}/${a[1]}`); return r ? { n: r.count, at: r.updated_at, u: r.locked_until } : null; }
          if (/SELECT 1 AS x FROM churches/.test(sql)) return churches.includes(a[0]) ? { x: 1 } : null;
          if (/SELECT tier/.test(sql)) return { tier };
          if (/COUNT\(\*\) AS n FROM documents/.test(sql)) return { n: docs };
          if (/SUM\(size\)/.test(sql)) return { n: bytes };
          if (/tier_usage/.test(sql)) return { requests: 0 };
          return null;
        },
        run: async () => {
          if (/INSERT INTO auth_failures/.test(sql)) { db.writes++; fails.set(`${a[0]}/${a[1]}`, { count: a[2], locked_until: a[3], updated_at: a[4] }); }
          return { meta: { changes: 1 } };
        },
      }) };
    },
  };
  return db;
}

test('5번: 메모리 막이 — 1분에 limit 번 넘으면 true, 1분 지나면 다시', () => {
  guard.resetThrottle();
  const t0 = 1_000_000;
  for (let i = 0; i < 20; i++) assert.equal(guard.throttled('fail', '1.2.3.4', 20, t0 + i), false);
  assert.equal(guard.throttled('fail', '1.2.3.4', 20, t0 + 30, false), false, '보기만 하면 세지 않음');
  assert.equal(guard.throttled('fail', '1.2.3.4', 20, t0 + 31), true);
  assert.equal(guard.throttled('fail', '5.6.7.8', 20, t0 + 31), false, '다른 주소는 따로');
  assert.equal(guard.throttled('fail', '1.2.3.4', 20, t0 + 61_000), false, '1분 뒤 다시');
});

test('5번: 없는 교회는 churchExists false (실패 기록을 쓰지 않는 근거)', async () => {
  const env = { DB: fakeDb({ churches: ['c1'] }) };
  assert.equal(await guard.churchExists(env, 'c1'), true);
  assert.equal(await guard.churchExists(env, 'nope'), false);
  assert.equal(await guard.churchExists(env, '*'), true, "쉬운 로그인의 '*' 는 늘");
});

test('6번: PIN 하루 상한 — 15분 잠금이 풀려도 하루 PIN_DAY 번 넘게는 못 맞혀 봄 (예전: 하루 약 2,880번)', async () => {
  const env = { DB: fakeDb() };
  let now = 1_800_000_000_000;
  let tries = 0;
  // 공격: 잠기지 않았으면 틀린 PIN 을 보낸다, 하루 동안 1초마다
  for (let s = 0; s < 86400; s++, now += 1000) {
    if (await guard.lockedUntil(env, 'c1', 'pins', now) || await guard.lockedUntil(env, 'c1', 'pinday', now)) continue;
    tries++;
    await guard.noteFailure(env, 'c1', 'pins', now, guard.PIN_RULES.pins);
    await guard.noteFailure(env, 'c1', 'pinday', now, guard.PIN_RULES.pinday);
  }
  assert.ok(tries <= guard.PIN_DAY, `하루 ${tries}번`);
  assert.ok(tries >= 30, '처음 30번은 됨');
});

test('10번: If-Match: 0 도 새 문서로 셈 · 문서 바이트 한도 · 사람 수는 등급표', async () => {
  const save = { ...TIER_LIMITS.paid };
  const env = { TIER_CACHE_MS: '0', TIER_OVERRIDES: JSON.stringify({ paid: { documents: 5, docBytes: 1000 } }) };
  const s = { church: 'c1', role: 'owner' };
  const put = (headers = {}) => new Request('https://x/api/v1/documents/cue/a', { method: 'PUT', headers: { 'content-length': '10', ...headers } });
  const url = new URL('https://x/api/v1/documents/cue/a');
  const r = { kind: 'data', op: 'put' };
  forgetTier('c1');
  let res = await prepare(put({ 'if-match': '0' }), { ...env, DB: fakeDb({ docs: 5 }) }, url, s, r);
  assert.ok(res instanceof Response && res.status === 429, 'If-Match: 0 은 만들기 — 한도에 닿으면 429 (예전에는 지나감)');
  assert.equal((await res.json()).limit, 'documents');
  forgetTier('c1');
  res = await prepare(put({ 'if-match': '3' }), { ...env, DB: fakeDb({ docs: 5 }) }, url, s, r);
  assert.ok(!(res instanceof Response), '고치기(판 있음)는 됨');
  forgetTier('c1');
  res = await prepare(put({ 'if-match': '3', 'content-length': '900' }), { ...env, DB: fakeDb({ docs: 1, bytes: 200 }) }, new URL('https://x/api/v1/documents/cue/zz'), { church: 'c2', role: 'owner' }, r);
  assert.ok(res instanceof Response && res.status === 429 && (await res.json()).limit === 'docBytes', '문서 바이트 한도');
  // 사람 수: 무료 10 · 유료 50 (코드의 기술 한도 50 과 작은 쪽)
  forgetTier('f1');
  assert.equal(await memberLimit({ TIER_CACHE_MS: '0', DB: fakeDb({ tier: 'free' }) }, 'f1', 50), 10);
  forgetTier('p1');
  assert.equal(await memberLimit({ TIER_CACHE_MS: '0', DB: fakeDb({ tier: 'paid' }) }, 'p1', 50), 50);
  assert.deepEqual(TIER_LIMITS.paid, save, '표는 그대로');
  assert.ok(TIER_LIMITS.paid.requestsPerDay <= 100_000 / 3 && TIER_LIMITS.free.requestsPerDay <= 100_000 / 5, '5번: 교회 하루 요청 한도는 계정 무료 10만의 몇 분의 일');
  assert.ok(TIER_LIMITS.paid.fileBytes <= 8e9, '10번: 유료 교회 하나가 R2 무료 범위 안전장치(8 GB)를 넘지 못함 (7,000 MiB, 2026-11-29)');
});

test('9번: 둘러보기는 큐시트 · 찬양만 고침 (템플릿 · 소스 · 설정 · 화면 구성은 막음) · 견본은 못 지움', async () => {
  assert.deepEqual(DEMO_WRITABLE, ['cue', 'song', 'usage']);
  const env = { TIER_CACHE_MS: '0', DB: fakeDb({ tier: 'demo' }) };
  const s = { church: 'demo', role: 'demo' };
  const go = async (method, path, body) => {
    forgetTier('demo');
    const x = await prepare(new Request('https://x' + path, { method, headers: { 'content-type': 'application/json' }, body: body ? JSON.stringify(body) : undefined }), env, new URL('https://x' + path), s,
      { kind: 'data', op: path === '/api/v1/sync' ? 'push' : method === 'DELETE' ? 'delete' : 'put' });
    return x instanceof Response ? x.status : 'ok';
  };
  assert.equal(await go('PUT', '/api/v1/documents/cue/mine'), 'ok');
  assert.equal(await go('PUT', '/api/v1/documents/template/t1'), 403);
  assert.equal(await go('PUT', '/api/v1/documents/source/s1'), 403);
  assert.equal(await go('PUT', '/api/v1/documents/settings/church'), 403);
  assert.equal(await go('DELETE', '/api/v1/documents/cue/demo-cue-1'), 403);
  assert.equal(await go('DELETE', '/api/v1/documents/cue/mine'), 'ok');
  assert.equal(await go('POST', '/api/v1/sync', { mutations: [{ kind: 'cue', id: 'a', op: 'put' }, { kind: 'scene', id: 'b', op: 'put' }] }), 403);
});

test('15번 다시: 흔한 비밀번호 막기 (숫자만 · 자판 줄 · 되풀이 · 잘 알려진 낱말 + 숫자)', async () => {
  const { weakPassword, commonPassword } = await import('../src/identity/password.mjs');
  for (const p of ['1234567890', '0000000000', 'qwertyuiop', 'password12', 'Password2024!', 'jesus12345', 'hallelujah1', 'abc123abc123']) assert.ok(commonPassword(p), p);
  for (const p of ['Tr0ub4dor&3x', '사랑의교회2024ab', 'correct horse battery', 'xK9#mQ2!pLw7']) assert.ok(!weakPassword(p, 'kim'), p);
});
