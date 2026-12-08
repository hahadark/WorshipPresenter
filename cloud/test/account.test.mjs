// 인공랩 통합 계정 로그인: Worker 전체(fetch)를 가짜 ACCOUNT 바인딩(안내서 8절) + node:sqlite 로 만든 D1 으로 시험한다
import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { DatabaseSync } from 'node:sqlite';

// wrangler 처럼 .html 은 글로 읽는다
registerHooks({
  resolve(spec, ctx, next) {
    if (spec.startsWith('cloudflare:')) return { url: 'data:text/javascript,export class DurableObject {}', shortCircuit: true };
    return next(spec, ctx);
  },
  load(url, ctx, next) {
    if (url.endsWith('.html')) return { format: 'module', shortCircuit: true, source: `export default ${JSON.stringify(readFileSync(new URL(url), 'utf8'))}` };
    return next(url, ctx);
  },
});
const worker = (await import('../src/index.mjs')).default;
const guard = await import('../src/guard.mjs');
const link = await import('../scripts/link-account.mjs');
const auth = await import('../src/auth.mjs');

function d1() {
  const db = new DatabaseSync(':memory:');
  const dir = new URL('../migrations/', import.meta.url);
  for (const f of readdirSync(dir).sort()) db.exec(readFileSync(new URL(f, dir), 'utf8'));
  const stmt = (sql, args = []) => ({
    bind: (...a) => stmt(sql, a.map(v => (v === undefined ? null : v))),
    first: async () => db.prepare(sql).get(...args) ?? null,
    all: async () => ({ results: db.prepare(sql).all(...args) }),
    run: async () => ({ meta: { changes: Number(db.prepare(sql).run(...args).changes) } }),
  });
  return { raw: db, prepare: sql => stmt(sql), batch: async list => { const out = []; for (const s of list) out.push(await s.run()); return out; } };
}
const people = { dev: { id: '11111111-1111-4111-8111-111111111111', username: 'dev', email: null } };
const fakeAccount = {
  getSessionFromCookie: async c => (c?.includes('__Secure-ingonglab_session=dev') ? people.dev : null),
  getSession: async () => null,
  getAccountByUsername: async u => (u === 'dev' ? people.dev : null),
};
const down = { getSessionFromCookie: async () => { throw new Error('down'); } };
const ORIGIN = 'https://worship-preview.ingonglab.com';
const ACCOUNT = 'https://account-preview.ingonglab.com';
const SIGNED = '__Secure-ingonglab_session=dev';
const cueRooms = view => ({ idFromName: n => n, get: () => ({ fetch: async () => Response.json({ view, open: false, snapshot: {} }) }) });
function makeEnv(extra = {}) {
  guard.resetThrottle();
  return { AUTH_SECRET: 's'.repeat(40), DB: d1(), AUTH_MODE: 'account', ACCOUNT_ORIGIN: ACCOUNT, ACCOUNT: fakeAccount, CUES: cueRooms('public'), ...extra };
}
const get = (env, path, cookie, headers = {}) => worker.fetch(new Request(ORIGIN + path, { headers: { ...(cookie ? { cookie } : {}), ...headers }, redirect: 'manual' }), env);
const count = (env, sql) => env.DB.raw.prepare(sql).get().n;
const toLogin = path => `${ACCOUNT}/login?return=${encodeURIComponent(ORIGIN + path)}`;

test('손님: 로그인이 필요한 곳은 계정 서비스 로그인으로 (돌아올 주소)', async () => {
  const env = makeEnv({ ACCOUNT: down }); // 로그인 쿠키가 없으면 부르지도 않는다
  for (const path of ['/', '/owner', '/control/']) {
    const r = await get(env, path);
    assert.equal(r.status, 302, path);
    assert.equal(r.headers.get('location'), toLogin(path));
  }
  assert.equal((await get(env, '/login?next=/owner')).headers.get('location'), toLogin('/owner'));
  assert.equal((await get(env, '/login?next=//evil.example/x')).headers.get('location'), toLogin('/'));
  const help = await (await get(env, '/help')).text();
  assert.match(help, /인공랩 계정/);
  assert.doesNotMatch(help, /구글로 로그인|id="people"|href="#people"/);
  assert.equal((await get(env, '/health')).status, 200);
  assert.equal((await get(env, '/api/v1/me')).status, 401);
});

test('기기 접속 열쇠 화면(?device=1)은 남고, 옛 사람 로그인 길은 닫힌다', async () => {
  const env = makeEnv();
  const r = await get(env, '/login?device=1');
  assert.equal(r.status, 200);
  assert.match(await r.text(), /"accountLogin":"https:\/\/account-preview\.ingonglab\.com\/login\?return=/);
  const g = await get(env, '/auth/google/start?mode=login', null);
  assert.ok(g.status === 404 || g.headers.get('location').startsWith(ACCOUNT));
  const pw = await worker.fetch(new Request(ORIGIN + '/auth/password', { method: 'POST', body: '{}' }), env);
  assert.ok(pw.status === 401 || pw.status === 404, String(pw.status));
});

test('처음 온 계정: 교회 · 구성원 줄 하나만 만들고, 주인 화면에 계정 서비스 로그아웃', async () => {
  const env = makeEnv();
  const r = await get(env, '/owner', SIGNED);
  assert.equal(r.status, 200);
  const html = await r.text();
  assert.match(html, /"logoutOrigin":"https:\/\/account-preview\.ingonglab\.com"/);
  assert.match(html, /account-logout\.js/);
  const csp = r.headers.get('content-security-policy');
  assert.match(csp, /form-action 'self' https:\/\/account-preview\.ingonglab\.com/);
  assert.match(csp, /script-src 'self' https:\/\/static\.cloudflareinsights\.com/);
  assert.match(csp, /connect-src 'self' https:\/\/cloudflareinsights\.com/);
  assert.equal(r.headers.get('referrer-policy'), 'no-referrer');
  assert.equal((await (await get(env, '/api/v1/me', SIGNED)).json()).role, 'owner');
  assert.equal(count(env, 'SELECT COUNT(*) n FROM members'), 1);
  assert.equal(count(env, 'SELECT COUNT(*) n FROM churches'), 1);
});

test('아이디가 같아도 옛 줄에 잇지 않는다 · 이은 줄은 교회를 바꿔 가며 쓴다 · 막힌 사람은 403 (맴돌지 않음)', async () => {
  const env = makeEnv();
  const db = env.DB.raw;
  db.exec(`INSERT INTO churches (id, name, created_at) VALUES ('one', '하나', 1), ('two', '둘', 2);
    INSERT INTO members (church_id, subject, role, created_at, id, label) VALUES ('one', 'pw:dev', 'owner', 1, 'oldMember1', 'dev'), ('two', 'google:1', 'owner', 2, 'oldMember2', 'dev')`);
  assert.notEqual((await (await get(env, '/api/v1/me', SIGNED)).json()).church, 'one');
  assert.equal(count(env, "SELECT COUNT(*) n FROM members WHERE id LIKE 'oldMember%' AND account_id IS NOT NULL"), 0);

  // 잇기 스크립트의 계획: 빈 새 교회를 치우고 옛 줄에 채운다
  const a = link.parseArgs(['--account', people.dev.id, '--username', 'dev', '--member', 'oldMember1', '--member', 'oldMember2']);
  const p = link.plan(a, db.prepare(link.readSql(a)).all());
  assert.deepEqual(p.stop, []);
  for (const s of p.steps) if (s.sql) db.exec(s.sql);
  assert.equal((await (await get(env, '/api/v1/me', SIGNED)).json()).church, 'one');
  const picked = await get(env, '/owner?c=two', SIGNED);
  assert.match(picked.headers.get('set-cookie') || '', /wp_church=two/);
  assert.match(await picked.text(), /"church":"two".*"churches":\[/s);
  assert.equal((await (await get(env, '/api/v1/me', `${SIGNED}; wp_church=two`)).json()).church, 'two');
  assert.equal(link.plan(a, db.prepare(link.readSql(a)).all()).steps.filter(s => s.sql).length, 0, '다시 돌려도 쓸 것 없음');

  db.exec('UPDATE members SET disabled_at = 5 WHERE account_id IS NOT NULL');
  const r = await get(env, '/owner', SIGNED);
  assert.equal(r.status, 403);
  assert.equal(count(env, 'SELECT COUNT(*) n FROM churches WHERE disabled_at IS NULL'), 2);
});

test('계정 서비스가 응답하지 않으면 503 · 로그인 없는 기능은 그대로', async () => {
  const env = makeEnv({ ACCOUNT: down });
  for (const path of ['/owner', '/', '/api/v1/me']) {
    const r = await get(env, path, SIGNED);
    assert.equal(r.status, 503, path);
    assert.equal(r.headers.get('location'), null);
  }
  assert.equal((await get(env, '/help', SIGNED)).status, 200);
  env.DB.raw.exec("INSERT INTO churches (id, name, created_at) VALUES ('one', '하나', 1)");
  assert.equal((await get(env, '/remote?c=one', SIGNED)).status, 200, '리모컨 PIN 칸');
  assert.equal((await get(env, '/c/one/cue', SIGNED)).status, 200, '공개 중계 큐');
  assert.equal((await get(env, '/c/one/cue/setup', SIGNED)).status, 503);
  assert.equal((await get({ ...env, CUES: cueRooms('members') }, '/c/one/cue', SIGNED)).status, 503);
});

test('남의 교회 큐를 보기만 해서는 교회가 생기지 않는다', async () => {
  const env = makeEnv();
  env.DB.raw.exec("INSERT INTO churches (id, name, created_at) VALUES ('one', '하나', 1)");
  assert.equal((await get(env, '/c/one/cue', SIGNED)).status, 200);
  assert.equal(count(env, 'SELECT COUNT(*) n FROM members'), 0);
});

test('기기 열쇠 쿠키는 계정 서비스 없이 그대로 · 옛 사람 쿠키(m:)는 계정 모드에서 안 통한다', async () => {
  const env = makeEnv({ ACCOUNT: down });
  env.DB.raw.exec("INSERT INTO churches (id, name, created_at) VALUES ('one', '하나', 1)");
  const c = await auth.createCredential(env, 'one', 'owner', '시험');
  const t = await auth.issueToken(env, { church: 'one', role: 'owner', cred: c.id });
  assert.equal((await (await get(env, '/api/v1/me', `wp_session=${t.token}; ${SIGNED}`)).json()).church, 'one');
  env.DB.raw.exec("INSERT INTO members (church_id, subject, role, created_at, id, gen) VALUES ('one', 'google:1', 'owner', 1, 'oldMember1', 1)");
  const old = await auth.issueToken(env, { church: 'one', role: 'owner', cred: 'm:oldMember1:1' });
  assert.equal((await get(env, '/api/v1/me', `wp_session=${old.token}`)).status, 401);
});

test('스위치를 안 켜면(legacy) 예전 그대로: ACCOUNT 없이, 로그인은 이 사이트에서', async () => {
  const env = makeEnv({ AUTH_MODE: undefined, ACCOUNT: undefined });
  const r = await get(env, '/owner', SIGNED);
  assert.equal(r.headers.get('location'), `${ORIGIN}/login?next=%2Fowner`);
  const l = await get(env, '/login');
  assert.equal(l.status, 200);
  assert.doesNotMatch(l.headers.get('content-security-policy'), /cloudflareinsights|ingonglab/);
  assert.equal(l.headers.get('referrer-policy'), 'no-referrer');
});

test('브라우저 스크립트에 문법 오류가 없다 (주인 화면이 통째로 죽던 것)', () => {
  const dir = new URL('../client/', import.meta.url);
  for (const f of readdirSync(dir).filter(f => f.endsWith('.js'))) assert.doesNotThrow(() => new Function(readFileSync(new URL(f, dir), 'utf8')), f);
});

test('설치판 로그인: 계정으로 들어온 브라우저가 승인 → PC 열쇠를 받고, 그 계정의 교회가 보인다', async () => {
  const env = makeEnv();
  const verifier = 'v'.repeat(64);
  const challenge = Buffer.from(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier))).toString('base64url');
  const post = (path, body, headers = {}) => worker.fetch(new Request(ORIGIN + path, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) }), env);
  const start = await (await post('/auth/desktop/start', { challenge, port: 40000, name: '시험 PC', app: 't', os: 'w' })).json();
  const guest = await get(env, `/auth/desktop/approve?r=${start.id}`);
  assert.equal(guest.headers.get('location'), toLogin(`/auth/desktop/approve?r=${start.id}`));
  const info = await (await get(env, `/auth/desktop/info?r=${start.id}`, SIGNED)).json();
  assert.equal(info.account.who, 'dev');
  const ok = await (await post('/auth/desktop/approve', { r: start.id, name: '시험 PC', csrf: info.csrf }, { cookie: SIGNED, origin: ORIGIN, 'x-worshipcue': '1' })).json();
  const x = new URL(ok.redirect).searchParams.get('x');
  const token = await (await post('/auth/desktop/token', { id: start.id, verifier, x })).json();
  assert.match(token.key || '', /^wpd1_/, JSON.stringify(token));
  assert.equal(token.churches.length, 1);
});

test('막힌 사람이 화면을 열면 로그인으로 보내지 않고 로그아웃 단추가 있는 403', async () => {
  const env = makeEnv();
  env.DB.raw.exec(`INSERT INTO churches (id, name, created_at) VALUES ('one', '하나', 1);
    INSERT INTO members (church_id, subject, role, created_at, id, account_id, disabled_at) VALUES ('one', 'google:1', 'owner', 1, 'oldMember1', '${people.dev.id}', 5)`);
  const r = await get(env, '/owner', SIGNED, { accept: 'text/html' });
  assert.equal(r.status, 403);
  assert.equal(r.headers.get('location'), null);
  assert.match(await r.text(), /"reason":.*"logoutOrigin":"https:\/\/account-preview/);
});

test('workers.dev: 계정 모드에서 브라우저 화면만 ingonglab.com 으로, 설치판 API 는 그대로', async () => {
  const env = makeEnv({ PUBLIC_HOST: 'worship.ingonglab.com' });
  const dev = 'https://worshippresenter-web.hahadark-media.workers.dev';
  const go = (path, init = {}) => worker.fetch(new Request(dev + path, { redirect: 'manual', ...init }), env);
  for (const path of ['/owner', '/auth/desktop/approve?r=x', '/auth/desktop/done?r=x']) {
    const r = await go(path);
    assert.equal(r.status, 302, path);
    assert.equal(r.headers.get('location'), 'https://worship.ingonglab.com' + path);
  }
  assert.equal((await go('/health')).status, 200);
  assert.equal((await go('/api/v1/desktop/me', { headers: { authorization: 'Bearer x' } })).headers.get('location'), null);
  assert.equal((await go('/auth/desktop/start', { method: 'POST', body: '{}' })).headers.get('location'), null);
  assert.ok(!(await go('/outputs/main?key=a.b')).headers.get('location')?.startsWith('https://worship.ingonglab.com'));
  const stale = await go('/owner', { headers: { cookie: 'wp_session=old' } });
  assert.equal(stale.headers.get('location'), `${ACCOUNT}/login?return=${encodeURIComponent('https://worship.ingonglab.com/owner')}`);
  const legacy = await worker.fetch(new Request(dev + '/login'), { ...env, AUTH_MODE: undefined });
  assert.equal(legacy.status, 200);
});
