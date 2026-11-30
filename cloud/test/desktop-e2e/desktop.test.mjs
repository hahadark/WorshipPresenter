// 끝에서 끝 (docs/web/desktop-login.md · docs/web/church-cue.md): 웹 계정으로 설치판 로그인 · PC 열쇠 · 교회별 중계 큐.
// 가짜 구글(test/fake-google)로 사람 계정을 만들고, 설치판 쪽은 이 시험이 흉내 낸다 (PKCE verifier · 루프백 교환 코드 · 마무리 코드).
// 보안: 남의 교회 열쇠 · 만료 열쇠 · 끊은 PC · 보기만 역할 · CSRF · 다른 곳 · 열린 리디렉션 · 코드 재사용 · 틀린 횟수.
import test, { before } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BASE, LOCAL, CHURCH, cred, req, login, cookieOf, newIp, socket, sleep } from '../e2e/helpers.mjs';

const W = { 'x-worshipcue': '1', origin: BASE };
const enc = encodeURIComponent;
const run = Date.now().toString(36);
const skip = !LOCAL || !process.env.WP_FAKE_GOOGLE ? '로컬 wrangler dev + 가짜 구글에서만' : false;
const cloud = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const b64u = b => Buffer.from(b).toString('base64url');
/** 로컬 D1 에 바로 (만료 시험) — wrangler dev 와 같은 .wrangler/state 를 쓴다 */
function d1(sql) {
  execFileSync(process.execPath, [join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js'), 'd1', 'execute', 'worshippresenter-web', '--local', '--command', sql], { cwd: cloud, stdio: 'ignore' });
}

async function google(mode, { email, name = '', church = '', cookie = '' } = {}) {
  const ip = newIp();
  const r1 = await req(`/auth/google/start?mode=${mode}${name ? `&name=${enc(name)}` : ''}${church ? `&church=${enc(church)}` : ''}&hint=${enc(email)}`, { cookie, ip });
  assert.equal(r1.status, 302, r1.text);
  const loc = new URL(r1.headers.get('location'));
  const oauth = cookieOf(r1.headers);
  const r2 = await fetch(loc, { redirect: 'manual' });
  const cb = new URL(r2.headers.get('location'));
  const r3 = await req(cb.pathname + cb.search, { cookie: [cookie, oauth].filter(Boolean).join('; '), ip });
  return { location: new URL(r3.headers.get('location'), BASE).pathname + new URL(r3.headers.get('location'), BASE).search, cookie: cookieOf(r3.headers) };
}
/** 구글로 로그인해 그 교회 세션 쿠키 (교회가 여럿이면 고르기) */
async function googleSession(email, church) {
  const g = await google('login', { email });
  if (g.location !== '/login?pick=1') return g.cookie;
  const p = await req('/auth/pick', { method: 'POST', cookie: g.cookie, headers: W, body: { church } });
  assert.equal(p.status, 200, p.text);
  return cookieOf(p.headers);
}

/** 설치판 흉내: start → (브라우저) info · approve → 루프백 주소에서 x → token */
async function desktopLogin(cookie, { name = '시험 PC', manual = false, port = 45678 } = {}) {
  const verifier = b64u(randomBytes(48));
  const challenge = b64u(createHash('sha256').update(verifier).digest());
  const s = await req('/auth/desktop/start', { method: 'POST', body: { challenge, port, name, app: 'WorshipPresenter 시험', os: 'Windows' }, ip: newIp() });
  assert.equal(s.status, 200, s.text);
  assert.match(s.json.code, /^\d{6}$/);
  assert.equal(s.json.url, `${BASE}/auth/desktop/approve?r=${s.json.id}`);
  const info = await req(`/auth/desktop/info?r=${s.json.id}`, { cookie });
  assert.equal(info.status, 200, info.text);
  assert.equal(info.json.code, s.json.code, '승인 화면에 설치판과 같은 확인 코드');
  const a = await req('/auth/desktop/approve', { method: 'POST', cookie, headers: W, body: { r: s.json.id, name, csrf: info.json.csrf } });
  assert.equal(a.status, 200, a.text);
  const back = new URL(a.json.redirect);
  assert.equal(back.origin, `http://127.0.0.1:${port}`, '루프백은 서버가 기억한 포트로만');
  assert.equal(back.pathname, '/callback');
  assert.equal(back.searchParams.get('r'), s.json.id);
  assert.match(a.json.manual, /^[A-Z0-9]{3}-[A-Z0-9]{3}$/);
  const t = await req('/auth/desktop/token', { method: 'POST', body: manual ? { id: s.json.id, verifier, manual: a.json.manual.toLowerCase().replace('-', ' ') } : { id: s.json.id, verifier, x: back.searchParams.get('x') }, ip: newIp() });
  assert.equal(t.status, 200, t.text);
  assert.match(t.json.key, /^wpd1_[A-Za-z0-9]{10}_[A-Za-z0-9]{32}$/);
  return { ...t.json, id: s.json.id, verifier, x: back.searchParams.get('x'), manual: a.json.manual };
}
const bearer = (church, key) => ({ authorization: `Bearer ${church}.${key}` });
const sync = (church, key) => req('/api/v1/sync?since=0&limit=1', { headers: bearer(church, key), ip: newIp() });
const me = key => req('/api/v1/desktop/me', { headers: { authorization: `Bearer ${key}` }, ip: newIp() });

let owner = '', alice = '', aliceOwn = '', carol = '', bob = '';
const A = `dt-alice-${run}@example.com`, B = `dt-bob-${run}@example.com`, C = `dt-carol-${run}@example.com`; // dt- : 다른 시험(login-e2e 의 carol- 거르기)과 겹치지 않게
const AC = `dt-${run}-a`, BC = `dt-${run}-b`;

before(async () => {
  if (skip) return;
  owner = await login('owner');
  // 앨리스: 견본 교회 편집자 + 자기 교회 주인 · 밥: 자기 교회만 · 캐럴: 견본 교회 보기만
  aliceOwn = (await google('signup', { email: A, name: `앨리스 교회 ${run}`, church: AC })).cookie;
  bob = (await google('signup', { email: B, name: `밥 교회 ${run}`, church: BC })).cookie;
  for (const [email, role] of [[A, 'editor'], [C, 'viewer']]) {
    const iv = await req('/api/v1/invites', { method: 'POST', cookie: owner, headers: W, body: { email, role } });
    assert.equal(iv.status, 201, iv.text);
  }
  alice = await googleSession(A, CHURCH);
  carol = await googleSession(C, CHURCH);
});

test('로그인 요청: 포트 · challenge 모양, 승인 화면은 로그인 · 사람 계정만', { skip }, async () => {
  const challenge = b64u(createHash('sha256').update('x'.repeat(50)).digest());
  assert.equal((await req('/auth/desktop/start', { method: 'POST', body: { challenge, port: 80 }, ip: newIp() })).status, 400, '1024 아래 포트');
  assert.equal((await req('/auth/desktop/start', { method: 'POST', body: { challenge: 'short', port: 45000 }, ip: newIp() })).status, 400);
  const s = await req('/auth/desktop/start', { method: 'POST', body: { challenge, port: 45000, name: '<b>PC</b>' }, ip: newIp() });
  const page = await req(`/auth/desktop/approve?r=${s.json.id}`);
  assert.equal(page.status, 302);
  assert.equal(page.headers.get('location'), `${BASE}/login?next=${enc(`/auth/desktop/approve?r=${s.json.id}`)}`, '로그인 뒤 돌아올 곳은 이 사이트 안');
  const p2 = await req(`/auth/desktop/approve?r=${s.json.id}`, { cookie: alice });
  assert.equal(p2.status, 200);
  assert.match(p2.headers.get('content-security-policy'), /default-src 'self'/);
  assert.equal(p2.headers.get('x-frame-options'), 'DENY', '다른 사이트 안에 끼워 누르게 하지 못함');
  const devKey = await req(`/auth/desktop/info?r=${s.json.id}`, { cookie: owner });
  assert.equal(devKey.status, 403, '기기 열쇠로 들어온 브라우저는 PC 를 연결하지 못함');
  assert.equal(devKey.json.code, 'not-person');
  const i = await req(`/auth/desktop/info?r=${s.json.id}`, { cookie: alice });
  assert.equal(i.json.name, 'bPC/b', 'PC 이름의 < > 는 뺌');
  assert.deepEqual(i.json.churches.map(c => c.id).sort(), [CHURCH, AC].sort(), '계정이 들어간 교회 둘');
});

test('승인: CSRF 표 · 다른 곳 · 머리글 없는 요청 막음, 한 번만', { skip }, async () => {
  const verifier = b64u(randomBytes(48));
  const s = await req('/auth/desktop/start', { method: 'POST', body: { challenge: b64u(createHash('sha256').update(verifier).digest()), port: 45001 }, ip: newIp() });
  const r = s.json.id;
  const info = await req(`/auth/desktop/info?r=${r}`, { cookie: alice });
  assert.equal((await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: W, body: { r, csrf: 'x'.repeat(32) } })).status, 403, '틀린 CSRF 표');
  assert.equal((await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: { ...W, origin: 'https://evil.example' }, body: { r, csrf: info.json.csrf } })).status, 403, '다른 곳');
  assert.equal((await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: { origin: BASE }, body: { r, csrf: info.json.csrf } })).status, 403, 'x-worshipcue 없음 (폼 · img 로 보낸 것)');
  const bobInfo = await req(`/auth/desktop/info?r=${r}`, { cookie: bob });
  assert.equal((await req('/auth/desktop/approve', { method: 'POST', cookie: bob, headers: W, body: { r, csrf: info.json.csrf } })).status, 403, '남의 CSRF 표 (다른 로그인)');
  assert.notEqual(bobInfo.json.csrf, info.json.csrf);
  assert.equal((await req('/auth/desktop/token', { method: 'POST', body: { id: r, verifier, x: 'nope' }, ip: newIp() })).status, 409, '허용 전에는 열쇠 없음');
  const ok = await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: W, body: { r, csrf: info.json.csrf } });
  assert.equal(ok.status, 200);
  assert.equal((await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: W, body: { r, csrf: info.json.csrf } })).status, 409, '두 번 승인 안 됨');
  // 허용한 계정에게만 마무리 코드를 다시 보여 줌 (루프백이 막혀 돌아온 경우)
  assert.equal((await req(`/auth/desktop/info?r=${r}`, { cookie: alice })).json.manual, ok.json.manual);
  assert.equal((await req(`/auth/desktop/info?r=${r}`, { cookie: bob })).json.manual, undefined);
});

test('열쇠 받기: verifier(PKCE) · 교환 코드 · 5번 틀리면 끝 · 한 번만 · 만료', { skip }, async () => {
  const k = await desktopLogin(alice, { name: '예배당 메인 PC' });
  assert.equal(k.church, CHURCH, '승인한 브라우저의 교회가 기본');
  assert.deepEqual(k.churches.map(c => c.id).sort(), [CHURCH, AC].sort());
  // 같은 코드를 또 쓰면 안 됨
  assert.equal((await req('/auth/desktop/token', { method: 'POST', body: { id: k.id, verifier: k.verifier, x: k.x }, ip: newIp() })).status, 410);
  // 다른 PC 가 교환 코드를 가로채도 verifier 가 없으면 못 받음 · 틀린 코드 5번이면 끝
  const verifier = b64u(randomBytes(48));
  const s = await req('/auth/desktop/start', { method: 'POST', body: { challenge: b64u(createHash('sha256').update(verifier).digest()), port: 45002 }, ip: newIp() });
  const info = await req(`/auth/desktop/info?r=${s.json.id}`, { cookie: alice });
  const a = await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: W, body: { r: s.json.id, csrf: info.json.csrf } });
  const x = new URL(a.json.redirect).searchParams.get('x');
  assert.equal((await req('/auth/desktop/token', { method: 'POST', body: { id: s.json.id, verifier: b64u(randomBytes(48)), x }, ip: newIp() })).status, 401, '다른 verifier');
  for (let i = 0; i < 3; i++) assert.equal((await req('/auth/desktop/token', { method: 'POST', body: { id: s.json.id, verifier, manual: 'AAA-AAA' }, ip: newIp() })).status, 401);
  assert.equal((await req('/auth/desktop/token', { method: 'POST', body: { id: s.json.id, verifier, x: 'z'.repeat(32) }, ip: newIp() })).status, 401);
  const locked = await req('/auth/desktop/token', { method: 'POST', body: { id: s.json.id, verifier, x }, ip: newIp() });
  assert.equal(locked.status, 410, '5번 틀린 뒤에는 맞는 코드도 안 됨');
  assert.equal(locked.json.state, 'locked');
  // 마무리 코드(루프백이 막힌 PC)로도 받음 — 소문자 · 띄어 써도
  const m = await desktopLogin(alice, { manual: true, name: '사무실 PC' });
  assert.ok(m.key);
  // 만료된 요청
  const v2 = b64u(randomBytes(48));
  const s2 = await req('/auth/desktop/start', { method: 'POST', body: { challenge: b64u(createHash('sha256').update(v2).digest()), port: 45003 }, ip: newIp() });
  const i2 = await req(`/auth/desktop/info?r=${s2.json.id}`, { cookie: alice });
  const a2 = await req('/auth/desktop/approve', { method: 'POST', cookie: alice, headers: W, body: { r: s2.json.id, csrf: i2.json.csrf } });
  d1(`UPDATE desktop_requests SET expires_at = 1 WHERE id = '${s2.json.id}'`);
  const late = await req('/auth/desktop/token', { method: 'POST', body: { id: s2.json.id, verifier: v2, x: new URL(a2.json.redirect).searchParams.get('x') }, ip: newIp() });
  assert.equal(late.status, 410);
  assert.equal(late.json.state, 'expired');
});

test('PC 열쇠: 계정의 여러 교회 · 남의 교회 · 보기만 · 주인 끊기 · 만료 · 로그아웃', { skip }, async () => {
  const k = await desktopLogin(alice, { name: `끊을 PC ${run}` });
  const who = await me(k.key);
  assert.equal(who.status, 200);
  assert.deepEqual(who.json.churches.map(c => `${c.id}:${c.role}`).sort(), [`${CHURCH}:editor`, `${AC}:owner`].sort());
  assert.equal((await sync(CHURCH, k.key)).status, 200, '견본 교회 (편집자)');
  assert.equal((await sync(AC, k.key)).status, 200, '자기 교회 (주인) — 다시 로그인하지 않고');
  assert.equal((await sync(BC, k.key)).status, 403, '남의 교회 (사람이 아님)');
  assert.equal((await sync(CHURCH, k.key.slice(0, -1) + (k.key.endsWith('A') ? 'B' : 'A'))).status, 401, '틀린 열쇠');
  assert.equal((await req('/api/v1/sync?since=0', { headers: { authorization: `Bearer ${k.key}` }, ip: newIp() })).status, 401, '교회 없이 보낸 열쇠');
  // 브라우저 로그인 자리에는 못 씀
  assert.equal((await req('/auth/login', { method: 'POST', headers: { 'x-worshipcue': '1' }, body: { church: CHURCH, secret: k.key }, ip: newIp() })).status, 401);
  // 보기만 역할은 송출 · 동기화 못 함
  const ck = await desktopLogin(carol, { name: '보기만 PC' });
  assert.equal((await sync(CHURCH, ck.key)).status, 403);
  // 주인 화면 목록 · 사용 기능 · 이름 바꾸기 · 끊기
  const list = await req('/api/v1/desktops', { cookie: owner });
  const row = list.json.desktops.find(x => x.id === k.keyId);
  assert.ok(row, '주인 화면에 보임');
  assert.equal(row.role, 'editor');
  assert.ok(row.uses.includes('sync'));
  assert.ok(list.json.desktops.find(x => x.id === ck.keyId), '보기만 PC 도 목록에는 보임');
  assert.equal((await req(`/api/v1/desktops/${k.keyId}`, { method: 'PATCH', cookie: owner, headers: W, body: { name: '새 이름' } })).status, 200);
  assert.equal((await req('/api/v1/desktops', { cookie: alice })).status, 403, '편집자는 PC 목록을 못 봄 (주인만)');
  assert.equal((await req(`/api/v1/desktops/${ck.keyId}`, { method: 'DELETE', cookie: aliceOwn, headers: W })).status, 404, '다른 교회 주인은 자기 교회와 상관없는 PC 를 못 끊음');
  const b = socket(`/bridge?device=dt-${run}`, { headers: bearer(CHURCH, k.key), origin: null });
  await b.opened;
  await b.next('ready');
  assert.equal((await req(`/api/v1/desktops/${k.keyId}`, { method: 'DELETE', cookie: owner, headers: W })).status, 200);
  const closed = await b.waitClose();
  assert.equal(closed.code, 4003, '끊으면 붙어 있던 송출 연결도 바로 닫힘');
  assert.ok([401, 403].includes((await sync(CHURCH, k.key)).status), '끊은 PC');
  assert.equal((await req(`/bridge?device=dt3-${run}`, { headers: bearer(CHURCH, k.key), ip: newIp() })).status, 403, '끊은 PC 는 송출로도 다시 못 붙음');
  assert.equal((await sync(AC, k.key)).status, 200, '다른 교회는 그대로 (계정 단위 열쇠)');
  assert.ok(!(await req('/api/v1/desktops', { cookie: owner })).json.desktops.some(x => x.id === k.keyId));
  // 만료
  d1(`UPDATE desktop_keys SET expires_at = 1 WHERE id = '${k.keyId}'`);
  assert.equal((await me(k.key)).status, 401, '만료 열쇠');
  // 송출 연결은 붙을 때마다 열쇠를 다시 본다 (동기화 길은 30초 기억 안에서 늦어도 30초 뒤)
  assert.equal((await req(`/bridge?device=dt2-${run}`, { headers: bearer(AC, k.key), ip: newIp() })).status, 401, '만료 열쇠는 어느 교회에도');
  // 로그아웃
  const k2 = await desktopLogin(alice, { name: '로그아웃 PC' });
  assert.equal((await req('/api/v1/desktop/logout', { method: 'POST', headers: { authorization: `Bearer ${k2.key}` }, ip: newIp() })).status, 200);
  assert.equal((await me(k2.key)).status, 401);
  assert.equal((await sync(CHURCH, k2.key)).status, 401);
});

test('열쇠 한도: 계정마다 10대 — 넘으면 가장 오래 안 쓴 PC 를 끊음', { skip }, async () => {
  const keys = [];
  for (let i = 0; i < 11; i++) keys.push(await desktopLogin(aliceOwn, { name: `한도 ${i}` }));
  assert.ok(keys[10].dropped.length >= 1, '11번째에서 하나를 끊었다고 알림');
  assert.equal((await me(keys[10].key)).status, 200);
  const alive = await Promise.all(keys.map(k => me(k.key).then(r => r.status)));
  assert.ok(alive.filter(s => s === 200).length <= 10);
});

test('교회별 중계 큐: 걸기 · 보기 · 설치판 따라가기 · 잠금 · 진행자(계정 · 현장 PIN) · 손 넘김 15초', { skip }, async () => {
  // 큐시트 · 곡 문서 (주인이 웹에서 만든 것처럼)
  const songId = `dt-song-${run}`, cueId = `dt-cue-${run}`;
  assert.equal((await req(`/api/v1/documents/song/${songId}`, { method: 'PUT', cookie: owner, headers: W, body: { id: songId, title: '시험 찬양 하나', key: 'A', lyrics: '[1절]\n가\n\n[후렴]\n나\n\n[2절]\n다', order: ['1절', '후렴', '2절', '후렴', '후렴'] } })).status, 201);
  assert.equal((await req(`/api/v1/documents/cue/${cueId}`, { method: 'PUT', cookie: owner, headers: W, body: { id: cueId, name: `시험 주일 예배 ${run}`, serviceDate: '2099-01-03', items: [{ id: 'a', type: 'title', title: '예배로 부름' }, { id: 'b', type: 'song', title: '시험 찬양 하나', songId, order: '1절 후렴 2절 후렴 후렴', note: '시작 건반' }, { id: 'c', type: 'bible', title: '성경 봉독', ref: '요3:16' }, { id: 'd', type: 'notice', title: '광고' }] } })).status, 201);
  const base = `/c/${CHURCH}/cue`;
  assert.equal((await req(`${base}/api/setup`)).status, 401, '로그인 없으면 걸기 못 함');
  assert.equal((await req(`${base}/api/setup`, { cookie: carol })).status, 403, '보기만은 걸기 못 함');
  const setup = await req(`${base}/api/setup`, { cookie: alice });
  assert.equal(setup.status, 200, '편집자는 걸기 가능');
  assert.ok(setup.json.cues.some(c => c.id === cueId && c.songs === 1 && c.items === 4));
  assert.equal(setup.json.urls.view, `${BASE}${base}`);
  assert.equal((await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: { ...W, origin: 'https://evil.example' }, body: { cue: cueId } })).status, 403);
  const hang = await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { cue: cueId } });
  assert.equal(hang.status, 200, hang.text);
  assert.equal(hang.json.open, true);
  // 보기: 로그인 없이
  const st = await req(`${base}/api/state`);
  assert.equal(st.status, 200);
  const song = st.json.meeting.songs[1];
  assert.deepEqual(song.sections.map(s => s.label + (s.reps ? `x${s.reps}` : '')), ['V1', 'C', 'V2', 'Cx2'], '부를 순서 → 칸 · 이어지는 후렴은 ×2');
  assert.equal(song.key, 'A');
  assert.equal(st.json.meeting.songs[2].kind, 'item');
  assert.equal((await req(base)).status, 200, '보기 화면 (로그인 없이)');
  const view = socket(`${base}/ws?role=view`);
  await view.opened;
  const snap = await view.next(m => m.type === 'snapshot');
  assert.equal(snap.open, true);
  // 설치판 신호: 웹 계정 PC 열쇠
  const k = await desktopLogin(alice, { name: `중계 PC ${run}` });
  const follow = (body, key = `${CHURCH}.${k.key}`, church = CHURCH) => req(`/c/${church}/cue/api/follow`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body, ip: newIp() });
  const parts = ['1절', '후렴', '2절', '후렴', '후렴'];
  const sig = (part, seq) => ({ title: '시험 찬양 하나', label: parts[part], part, parts, index: part, count: 5, itemType: 'song', sid: `s-${run}`, seq });
  const f1 = await follow(sig(1, 1));
  assert.equal(f1.status, 200, f1.text);
  assert.equal(f1.json.result, 'applied');
  assert.deepEqual([f1.json.pos.s, f1.json.pos.x], [1, 1], '곡 · 후렴 칸');
  const moved = await view.next(m => m.type === 'state');
  assert.deepEqual([moved.pos.s, moved.pos.x], [1, 1], '보기 화면이 따라옴');
  assert.equal((await follow(sig(4, 2))).json.pos.x, 3, '두 번째 후렴 묶음(×2) 칸');
  assert.equal((await follow(sig(4, 1))).json.result, 'stale', '늦게 온 옛 신호는 버림');
  // 남의 교회 · 다른 교회 주소 · 예전 설치판 연결 열쇠
  const bk = await desktopLogin(bob, { name: '밥 PC' });
  assert.equal((await follow(sig(0, 3), `${CHURCH}.${bk.key}`)).status, 403, '남의 교회 PC 열쇠');
  assert.equal((await follow(sig(0, 3), `${BC}.${bk.key}`)).status, 401, '다른 교회 열쇠로 이 교회 주소에');
  assert.equal((await follow(sig(0, 3), 'garbage')).status, 401);
  assert.equal((await follow({ ...sig(0, 1), sid: `m-${run}` }, cred('bridge').key)).status, 200, '설치판 연결 열쇠(수동)도 됨');
  // 진행자: 로그인 없는 기기 → PIN 꺼져 있으면 못 넘김
  const anon = socket(`${base}/ws?role=control`);
  await anon.opened;
  const a0 = await anon.next(m => m.type === 'auth');
  assert.deepEqual([a0.ok, a0.pin], [false, false]);
  anon.send({ type: 'set', pos: { m: 0, s: 3, x: 0 } });
  assert.equal((await anon.next(m => m.type === 'denied')).type, 'denied');
  // 주인 · 편집자 계정은 바로 진행자
  const ctl = socket(`${base}/ws?role=control`, { cookie: alice });
  await ctl.opened;
  const a1 = await ctl.next(m => m.type === 'auth');
  assert.deepEqual([a1.ok, a1.via], [true, 'account']);
  ctl.send({ type: 'set', pos: { m: 0, s: 3, x: 0 }, cid: 'c1', seq: 1 });
  assert.equal((await view.next(m => m.type === 'state' && m.pos.s === 3)).pos.by, 'hand', '손 넘김이 보기 화면으로');
  assert.equal((await follow(sig(1, 4))).json.result, 'held', '손 넘김 15초 안에는 자동 신호를 쉼');
  ctl.send({ type: 'follow', on: false });
  await ctl.next(m => m.type === 'follow' && m.follow.on === false);
  assert.equal((await follow(sig(1, 5))).json.result, 'off');
  ctl.send({ type: 'follow', on: true });
  await ctl.next(m => m.type === 'follow' && m.follow.on === true);
  assert.equal((await follow(sig(1, 6))).json.result, 'applied', '다시 켜면 쉬는 시간 없이 바로');
  // 현장 임시 PIN: 켜기 → 틀리면 5번에 잠금 → 새 PIN 은 됨
  const pinOn = await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { pin: 'new' } });
  assert.match(pinOn.json.pin, /^\d{4}$/);
  const pin = pinOn.json.pin, wrong = pin === '1111' ? '2222' : '1111';
  const pc = socket(`${base}/ws?role=control`);
  await pc.opened;
  assert.equal((await pc.next(m => m.type === 'auth')).pin, true);
  for (let i = 0; i < 5; i++) { pc.send({ type: 'auth', pin: wrong }); assert.equal((await pc.next(m => m.type === 'auth')).ok, false); }
  pc.send({ type: 'auth', pin });
  const lockedPin = await pc.next(m => m.type === 'auth');
  assert.equal(lockedPin.ok, false, '5번 틀리면 맞는 PIN 도 잠시 막힘');
  const pin2 = (await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { pin: 'new' } })).json.pin;
  const pc2 = socket(`${base}/ws?role=control`);
  await pc2.opened;
  await pc2.next(m => m.type === 'auth');
  pc2.send({ type: 'auth', pin: pin2 });
  const okPin = await pc2.next(m => m.type === 'auth');
  assert.deepEqual([okPin.ok, okPin.via], [true, 'pin']);
  // 보기 잠금: 교회 로그인만
  assert.equal((await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { view: 'members' } })).status, 200);
  assert.equal((await view.waitClose()).code, 4003, '로그인 안 한 보기 화면은 내보냄');
  assert.equal((await req(`${base}/api/state`)).status, 401);
  assert.equal((await req(base)).status, 302, '보기 화면은 로그인으로');
  assert.equal((await req(`${base}/api/state`, { cookie: carol })).status, 200, '교회 사람(보기만)은 봄');
  assert.equal((await req(`${base}/api/state`, { cookie: bob })).status, 401, '다른 교회 사람은 못 봄');
  await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { view: 'public', pin: 'off' } });
  // 닫기 → 설치판 신호는 'closed'
  await req(`${base}/api/setup`, { method: 'POST', cookie: alice, headers: W, body: { open: false } });
  assert.equal((await follow(sig(0, 7))).json.result, 'closed');
  // 주인 화면 '사용 기능' 에 중계 큐
  const row = (await req('/api/v1/desktops', { cookie: owner })).json.desktops.find(x => x.id === k.keyId);
  assert.ok(row.uses.includes('cue'));
  for (const s of [anon, ctl, pc, pc2]) await s.close();
  assert.equal((await req('/c/no-such-church-zz/cue')).status, 404);
});
