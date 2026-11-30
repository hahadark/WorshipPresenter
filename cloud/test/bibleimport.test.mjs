// 성경 넣기 길 (src/data/bibleimport.mjs) — 2026-11-30 점검의 위험 둘:
//  S1  한글 책 SQL 을 글자 수로 나눠 D1 문 한도(100,000 bytes)의 약 2배 → UTF-8 바이트로 나눔
//  S2·V7  넣기 전에 기존 절을 먼저 지움 → 넣다 끊기면 빈 · 반쯤 든 번역본이 보이고 예배 PC 보관본까지 덮임
//        → 안전한 넣기: 보이지 않는 넣는 중 칸에 넣고, 절 수가 맞을 때만 D1 batch(한 트랜잭션) 하나로 바꿈
// 가짜 D1 = node:sqlite 위, batch 는 한 트랜잭션 · 문 하나 100,000 bytes 넘으면 거절 (원격 D1 처럼). 본문은 지어낸 글.
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as imp from '../src/data/bibleimport.mjs';
import { checkBook } from '../src/drive/format.mjs';
import { dataRoute } from '../src/data/routes.mjs';
import { isWrite } from '../src/tiers/index.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
const D1_LIMIT = 100_000, OURS = 90_000;
const CH = 'synthetic';
const bytes = s => Buffer.byteLength(s, 'utf8');

/** node:sqlite 위의 가짜 D1. failOn(sql) 이 참인 문을 만나면 batch 전체를 되돌리고 던진다 (원격 D1 batch 와 같이) */
function fakeD1() {
  const db = new DatabaseSync(':memory:');
  const m = readFileSync(join(cloud, 'migrations', '0002_data.sql'), 'utf8');
  for (const t of ['bible_versions', 'bible_verses', 'bible_headings']) db.exec(m.split(/(?=CREATE TABLE )/).find(x => x.startsWith(`CREATE TABLE ${t} (`)).split(/;\r?\n/)[0]);
  const named = args => (args.length ? [Object.fromEntries(args.map((v, i) => [`?${i + 1}`, v]))] : []);
  const sent = [];
  const box = { failOn: null };
  const stmt = (sql, args = []) => ({
    sql, args,
    bind: (...a) => stmt(sql, a),
    first: async () => db.prepare(sql).get(...named(args)) ?? null,
    all: async () => ({ results: db.prepare(sql).all(...named(args)) }),
    run: async () => ({ meta: { changes: Number(db.prepare(sql).run(...named(args)).changes) } }),
  });
  const DB = {
    prepare: sql => stmt(sql),
    async batch(list) {
      sent.push(...list.map(s => s.sql));
      const big = list.map(s => bytes(s.sql)).filter(n => n > D1_LIMIT);
      if (big.length) throw new Error(`가짜 D1: 문이 너무 김 (${big.join(', ')} bytes)`);
      db.exec('BEGIN');
      try {
        const out = list.map(s => {
          if (box.failOn?.(s.sql)) throw new Error('가짜 D1: 일부러 낸 실패');
          return { meta: { changes: Number(db.prepare(s.sql).run(...named(s.args)).changes) } };
        });
        db.exec('COMMIT');
        return out;
      } catch (e) { db.exec('ROLLBACK'); throw e; }
    },
  };
  return { db, sent, box, env: { DB } };
}

/** 길 하나 부르기 (routes → handleImport) */
async function call(env, method, path, body, { tier = { store: 'd1', tier: 'paid' } } = {}) {
  const [p, qs] = path.split('?');
  const r = dataRoute(method, p);
  assert.ok(r, `길이 있음: ${method} ${p}`);
  const url = new URL(`http://x${path}`);
  const request = new Request(url, { method, headers: { 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
  const res = await imp.handleImport(request, env, url, { church: CH }, r, tier);
  return { status: res.status, json: await res.json() };
  void qs;
}

/** 책 하나 (지어낸 본문). tag 로 판을 가른다 */
const book = (tag, b, nCh = 3, nV = 5) => ({
  chapters: Array.from({ length: nCh }, (_, c) => Array.from({ length: nV }, (_, v) => [v + 1, `[${tag}] ${b}권 ${c + 1}:${v + 1} 지어낸 '본문'`])),
  headings: [[1, 1, `[${tag}] ${b}권 소제목`]],
});
const BOOKS = [1, 43, 45];
const per = (nCh = 3, nV = 5) => nCh * nV;

/** 웹 조작 화면이 보는 것: 목록 줄(importedAt:verses = 보관본 stamp) · 책 본문 (control/index.mjs book 과 같은 물음) */
function seen(db, id) {
  const row = db.prepare('SELECT verses, imported_at AS at, structure FROM bible_versions WHERE church_id = ? AND id = ?').get(CH, id) || null;
  const text = (b, c, v) => db.prepare('SELECT text FROM bible_verses WHERE church_id = ? AND version = ? AND book = ? AND chapter = ? AND verse = ?').get(CH, id, b, c, v)?.text ?? null;
  const n = db.prepare('SELECT COUNT(*) AS n FROM bible_verses WHERE church_id = ? AND version = ?').get(CH, id).n;
  const h = db.prepare('SELECT COUNT(*) AS n FROM bible_headings WHERE church_id = ? AND version = ?').get(CH, id).n;
  const stage = db.prepare("SELECT COUNT(*) AS n FROM bible_verses WHERE church_id = ? AND version = ?").get(CH, imp.STAGE_PREFIX + id).n;
  return { row: row && { ...row }, n, h, stage, t1: text(1, 1, 1), t43: text(43, 3, 5) };
}

/** 안전한 넣기 한 번: 시작 → 책마다 → 바꾸기 */
async function safeImport(env, id, tag, books = BOOKS, { only = false, expect } = {}) {
  let r = await call(env, 'POST', `/api/v1/bible/versions/${id}/stage`);
  assert.equal(r.status, 200, JSON.stringify(r.json));
  for (const b of books) {
    r = await call(env, 'PUT', `/api/v1/bible/versions/${id}/books/${b}?stage=1`, book(tag, b));
    assert.equal(r.status, 200, JSON.stringify(r.json));
    assert.equal(r.json.staged, true);
  }
  return call(env, 'POST', `/api/v1/bible/versions/${id}/commit`, { name: `합성 ${tag}`, language: 'ko', licenseNote: '지어낸 본문', expectVerses: expect ?? books.length * per(), ...(only ? { books } : {}) });
}

// ---------- 길 ----------
test('길: stage · commit 은 주인(manage) POST, 쓰기로 셈 (등급 옮기는 동안 막힘)', () => {
  assert.deepEqual(dataRoute('POST', '/api/v1/bible/versions/KRV/stage'), { kind: 'data', cap: 'manage', op: 'stageVersion' });
  assert.deepEqual(dataRoute('POST', '/api/v1/bible/versions/KRV/commit'), { kind: 'data', cap: 'manage', op: 'commitVersion' });
  assert.equal(dataRoute('GET', '/api/v1/bible/versions/KRV/stage'), null);
  assert.equal(dataRoute('PUT', '/api/v1/bible/versions/KRV/commit'), null);
  assert.equal(isWrite({ kind: 'data', op: 'stageVersion' }), true);
  assert.equal(isWrite({ kind: 'data', op: 'commitVersion' }), true);
});

// ---------- 처음 넣기 ----------
test('처음 넣는 번역본: 넣는 동안 목록에 없고, commit 뒤에 한 번에 나타남', async () => {
  const { db, env } = fakeD1();
  let r = await call(env, 'POST', '/api/v1/bible/versions/NEWV/stage');
  assert.equal(r.json.stage, 'new');
  for (const b of BOOKS) await call(env, 'PUT', `/api/v1/bible/versions/NEWV/books/${b}?stage=1`, book('N', b));
  assert.equal(seen(db, 'NEWV').row, null, '넣는 중: 번역본 줄 없음 → 목록 · 본문 길 · passage 에 안 보임');
  r = await call(env, 'POST', '/api/v1/bible/versions/NEWV/commit', { name: '합성 새 번역', expectVerses: 45 });
  assert.equal(r.status, 200, JSON.stringify(r.json));
  assert.equal(r.json.replaced, 'new');
  const s = seen(db, 'NEWV');
  assert.equal(s.row.verses, 45); assert.equal(s.n, 45); assert.equal(s.h, 3); assert.equal(s.stage, 0);
  assert.deepEqual(JSON.parse(s.row.structure), { 1: [5, 5, 5], 43: [5, 5, 5], 45: [5, 5, 5] });
  assert.equal(s.t43, "[N] 43권 3:5 지어낸 '본문'");
});

test('처음 넣는 번역본이 중간에 끊기면 아무것도 보이지 않고, 다시 넣으면 남은 것을 비우고 처음부터', async () => {
  const { db, env } = fakeD1();
  await call(env, 'POST', '/api/v1/bible/versions/NEWV/stage');
  await call(env, 'PUT', '/api/v1/bible/versions/NEWV/books/1?stage=1', book('N', 1));
  // (넣기 도구가 여기서 끊김)
  assert.equal(seen(db, 'NEWV').row, null);
  const r = await safeImport(env, 'NEWV', 'M', [43, 45]);
  assert.equal(r.status, 200, JSON.stringify(r.json));
  const s = seen(db, 'NEWV');
  assert.equal(s.n, 30, '앞서 끊긴 1권은 stage 가 비움'); assert.equal(s.t1, null);
});

// ---------- 다시 넣기 (있던 번역본) ----------
test('있던 번역본: 넣는 동안 옛 본문 · 목록 줄(보관본 stamp)이 그대로, commit 에서 한 번에 바뀜', async () => {
  const { db, env } = fakeD1();
  assert.equal((await safeImport(env, 'KRV', 'A')).status, 200);
  const a = seen(db, 'KRV');
  let r = await call(env, 'POST', '/api/v1/bible/versions/KRV/stage');
  assert.equal(r.json.stage, 'replace');
  for (const b of BOOKS) await call(env, 'PUT', `/api/v1/bible/versions/KRV/books/${b}?stage=1`, book('B', b));
  assert.deepEqual({ ...seen(db, 'KRV'), stage: 0 }, { ...a, stage: 0 }, '넣는 중: 보이는 것은 그대로');
  assert.equal(seen(db, 'KRV').stage, 45);
  await new Promise(res => setTimeout(res, 3));
  r = await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: '합성 B', expectVerses: 45 });
  assert.equal(r.status, 200, JSON.stringify(r.json));
  assert.equal(r.json.replaced, 'all');
  const b = seen(db, 'KRV');
  assert.equal(b.t1, "[B] 1권 1:1 지어낸 '본문'"); assert.equal(b.n, 45); assert.equal(b.row.verses, 45); assert.equal(b.h, 3); assert.equal(b.stage, 0);
  assert.ok(b.row.at > a.row.at, '새 stamp');
});

test('있던 번역본: 책 하나에서 실패(400)하면 commit 하지 않고 옛 번역본이 그대로', async () => {
  const { db, env } = fakeD1();
  await safeImport(env, 'KRV', 'A');
  const a = seen(db, 'KRV');
  await call(env, 'POST', '/api/v1/bible/versions/KRV/stage');
  await call(env, 'PUT', '/api/v1/bible/versions/KRV/books/1?stage=1', book('B', 1));
  const bad = book('B', 43); bad.chapters[0][0][1] = '가'.repeat(4001); // checkBook 이 거절
  const r = await call(env, 'PUT', '/api/v1/bible/versions/KRV/books/43?stage=1', bad);
  assert.equal(r.status, 400);
  assert.deepEqual({ ...seen(db, 'KRV'), stage: 0 }, { ...a, stage: 0 });
});

test('commit: 넣은 절 수가 다르면 409, 아무것도 바꾸지 않음 (넣는 중 칸만 남음)', async () => {
  const { db, env } = fakeD1();
  await safeImport(env, 'KRV', 'A');
  const a = seen(db, 'KRV');
  const r = await safeImport(env, 'KRV', 'B', [1, 43], { expect: 45 }); // 45권을 못 넣음
  assert.equal(r.status, 409); assert.equal(r.json.code, 'stage_mismatch'); assert.equal(r.json.kept, true);
  assert.equal(r.json.staged, 30);
  assert.deepEqual({ ...seen(db, 'KRV'), stage: 0 }, { ...a, stage: 0 });
  assert.equal(seen(db, 'KRV').stage, 30);
  // 빈 넣기도 바꾸지 않음
  await call(env, 'POST', '/api/v1/bible/versions/KRV/stage');
  assert.equal((await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: 'x', expectVerses: 0 })).status, 400);
  assert.equal((await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: 'x', expectVerses: 1 })).status, 409);
  assert.deepEqual({ ...seen(db, 'KRV'), stage: 0 }, { ...a, stage: 0 });
});

test('commit 이 D1 에서 중간에 실패하면 batch 가 통째로 되돌아가 옛 번역본이 그대로', async () => {
  const { db, env, box } = fakeD1();
  await safeImport(env, 'KRV', 'A');
  const a = seen(db, 'KRV');
  box.failOn = sql => sql.startsWith('UPDATE bible_headings SET version'); // 옛 절을 지운 뒤 · 칸을 옮기는 중
  await assert.rejects(safeImport(env, 'KRV', 'B'), /일부러 낸 실패/);
  assert.deepEqual({ ...seen(db, 'KRV'), stage: 0 }, { ...a, stage: 0 }, '옛 절 · 소제목 · 목록 줄 그대로');
  assert.equal(seen(db, 'KRV').stage, 45, '넣는 중 칸도 그대로 (보이지 않음)');
  box.failOn = null;
  const r = await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: '합성 B', expectVerses: 45 });
  assert.equal(r.status, 200, '실패 뒤 commit 만 다시 해도 됨');
  assert.equal(seen(db, 'KRV').t1, "[B] 1권 1:1 지어낸 '본문'");
});

test('books 를 주면 그 책만 바꾸고 다른 책 · 장절 구조는 그대로', async () => {
  const { db, env } = fakeD1();
  await safeImport(env, 'KRV', 'A');
  await call(env, 'POST', '/api/v1/bible/versions/KRV/stage');
  await call(env, 'PUT', '/api/v1/bible/versions/KRV/books/43?stage=1', { chapters: [[[1, '[C] 43권 1:1']], [[1, '[C] 43권 2:1'], [2, '[C] 43권 2:2']]], headings: [] });
  let r = await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: '합성 C', expectVerses: 3, books: [45] });
  assert.equal(r.status, 409, '넣은 책과 바꿀 책이 다르면 멈춤');
  r = await call(env, 'POST', '/api/v1/bible/versions/KRV/commit', { name: '합성 C', expectVerses: 3, books: [43] });
  assert.equal(r.status, 200, JSON.stringify(r.json));
  assert.equal(r.json.replaced, 'books');
  const s = seen(db, 'KRV');
  assert.equal(s.t1, "[A] 1권 1:1 지어낸 '본문'", '1권 그대로');
  assert.equal(s.t43, null, '43권은 새 판 (3장이 없음)');
  assert.equal(s.n, 30 + 3); assert.equal(s.row.verses, 33);
  assert.deepEqual(JSON.parse(s.row.structure), { 1: [5, 5, 5], 43: [1, 2], 45: [5, 5, 5] });
  assert.equal(s.h, 2, '1 · 45권 소제목은 그대로, 43권 것은 새 판(없음)');
});

test('번역본 지우기는 넣는 중 칸도 비움 · 무료(드라이브) 교회는 501 (넣기 도구가 옛 길로 몰래 가지 않게)', async () => {
  const { db, env } = fakeD1();
  await safeImport(env, 'KRV', 'A');
  await call(env, 'POST', '/api/v1/bible/versions/KRV/stage');
  await call(env, 'PUT', '/api/v1/bible/versions/KRV/books/1?stage=1', book('B', 1));
  assert.equal((await call(env, 'DELETE', '/api/v1/bible/versions/KRV')).status, 200);
  assert.deepEqual(seen(db, 'KRV'), { row: null, n: 0, h: 0, stage: 0, t1: null, t43: null });
  const free = { tier: { store: 'drive', tier: 'free' } };
  for (const [m, p, b] of [['POST', '/api/v1/bible/versions/X/stage'], ['PUT', '/api/v1/bible/versions/X/books/1?stage=1', book('A', 1)], ['POST', '/api/v1/bible/versions/X/commit', { expectVerses: 1 }]]) {
    const r = await call(env, m, p, b, free);
    assert.equal(r.status, 501); assert.equal(r.json.code, 'stage_unsupported');
  }
});

test('등급 번역본 수 한도: 새 번역본은 stage · commit 에서 막고, 있던 번역본 바꾸기는 막지 않음', async () => {
  const { env } = fakeD1();
  env.TIER_OVERRIDES = JSON.stringify({ paid: { bibleVersions: 1 } });
  assert.equal((await safeImport(env, 'KRV', 'A')).status, 200);
  assert.equal((await call(env, 'POST', '/api/v1/bible/versions/NIV/stage')).status, 429);
  assert.equal((await call(env, 'POST', '/api/v1/bible/versions/NIV/commit', { expectVerses: 1 })).status, 429);
  assert.equal((await safeImport(env, 'KRV', 'B')).status, 200);
});

// ---------- S1: 바이트로 나누기 ----------
const LINE = '지어낸 견본 본문입니다 함께 읽고 확인합니다 '; // 한글 3바이트 + 빈칸 1바이트
function bigBody() {
  const chapters = Array.from({ length: 150 }, (_, c) => Array.from({ length: 20 }, (_, v) => [v + 1, LINE.repeat(2) + `${c + 1}:${v + 1}`]));
  chapters[0][0][1] = '가'.repeat(4000);          // 가장 긴 절: 12,000 바이트
  chapters[0][1][1] = '가';
  chapters[1][0][1] = '𠀀'.repeat(2000);          // 4바이트 글자
  chapters[1][1][1] = "그가 '보라' 하시니 𠮷 é Ω";
  chapters[2][0][1] = "'".repeat(4000);           // 이스케이프 뒤 8,000 바이트
  const headings = Array.from({ length: 400 }, (_, i) => [(i % 150) + 1, (i % 20) + 1, '견본 소제목 '.repeat(50) + '𠀀']);
  return { chapters, headings };
}

for (const [name, path] of [['옛 길 bookD1', null], ['안전한 넣기 stage', '?stage=1']]) {
  test(`${name}: 한글 · 4바이트 · 작은따옴표 책 — SQL 문마다 90,000 바이트 아래 · 절 · 소제목이 그대로`, async () => {
    const c = checkBook(bigBody());
    assert.equal(c.ok, true, c.error);
    const { db, sent, env } = fakeD1();
    const VER = 'SYNTH', BOOK = 19;
    if (path) {
      const r = await call(env, 'PUT', `/api/v1/bible/versions/${VER}/books/${BOOK}${path}`, bigBody());
      assert.equal(r.status, 200, JSON.stringify(r.json)); // 고치기 전이면 '가짜 D1: 문이 너무 김'
    } else {
      db.prepare("INSERT INTO bible_versions (church_id, id, name, verses, structure) VALUES (?, ?, '합성', 0, '{}')").run(CH, VER);
      assert.equal((await imp.bookD1(env, { church: CH }, VER, BOOK, c)).status, 200);
    }
    const vIns = sent.filter(s => s.startsWith('INSERT INTO bible_verses '));
    const hIns = sent.filter(s => s.startsWith('INSERT OR IGNORE INTO bible_headings '));
    assert.ok([...vIns, ...hIns].reduce((a, s) => a + bytes(s), 0) > 600_000, '시험 자료가 충분히 큼');
    assert.deepEqual(sent.map(bytes).filter(n => n > OURS), [], 'SQL 문 하나도 90,000 바이트를 넘지 않음');
    assert.ok(vIns.length >= 5 && hIns.length >= 3, `여러 문으로 (${vIns.length} · ${hIns.length})`);
    const want = c.chapters.flatMap((ch, i) => ch.map(([v, t]) => [i + 1, v, t]));
    const got = db.prepare('SELECT chapter, verse, text FROM bible_verses WHERE church_id = ? AND book = ? ORDER BY chapter, verse').all(CH, BOOK).map(r => [r.chapter, r.verse, r.text]);
    assert.deepEqual(got, want, '본문이 글자까지 같음');
    const hs = db.prepare('SELECT chapter, verse, text FROM bible_headings WHERE church_id = ? AND book = ? ORDER BY ord').all(CH, BOOK).map(r => [r.chapter, r.verse, r.text]);
    assert.deepEqual(hs, c.headings);
  });
}

test('chunks: 바이트로 재서 경계에서 정확히 나눔 · 줄 하나는 쪼개지 않음', () => {
  const { chunks } = imp;
  const fmt = t => `(${t})`;
  assert.deepEqual(chunks(['가', '나'], 'H ', fmt, 13), ['H (가),(나)']);
  assert.deepEqual(chunks(['가', '나'], 'H ', fmt, 12), ['H (가)', 'H (나)']);
  assert.deepEqual(chunks(['𠀀', '𠀀'], 'H ', fmt, 15), ['H (𠀀),(𠀀)']);
  assert.deepEqual(chunks(['𠀀', '𠀀'], 'H ', fmt, 14), ['H (𠀀)', 'H (𠀀)']);
  assert.throws(() => chunks(['가나다'], 'H ', fmt, 12), RangeError);
  assert.deepEqual(chunks([], 'H ', fmt, 12), []);
  const pool = ['가', 'a', '𠀀', "'", 'é', ' ', '하나님이'];
  let seed = 7; const rnd = n => (seed = (seed * 48271) % 2147483647) % n;
  const rows = Array.from({ length: 500 }, () => Array.from({ length: 1 + rnd(20) }, () => pool[rnd(pool.length)]).join(''));
  for (const max of [250, 400, 1000, 4096]) {
    const out = chunks(rows, 'H ', fmt, max);
    assert.ok(out.every(s => bytes(s) <= max && s.startsWith('H (') && s.endsWith(')')), `max ${max}`);
    assert.equal(out.map(s => s.slice(2)).join(','), rows.map(fmt).join(','));
  }
});

test('utf8Len = Buffer.byteLength (짝 없는 대리 문자 포함)', () => {
  for (const s of ['', 'a', 'é', '가', '𠀀', '\ud800', '\udc00', 'a\ud800b', '😀\ud83d', "'' 가 𠮷 Ω"]) assert.equal(imp.utf8Len(s), bytes(s), JSON.stringify(s));
});
