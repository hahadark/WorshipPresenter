// 독립 점검(docs/web/review-2026-11-28.md) 서버 · 페이지 쪽 고침의 재현 시험 — 로컬 wrangler dev (npm run test:e2e)
// 번호는 점검 보고서의 번호. 각 시험은 고치기 전 코드에서 실패하고 고친 뒤 통과한다.
import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BASE, LOCAL, CHURCH, cred, req, login, cookieOf, newIp, socket, fakeBridge, sleep } from '../e2e/helpers.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const W = { 'x-worshipcue': '1', origin: BASE };
const run = Date.now().toString(36);
const skip = !LOCAL ? '로컬 wrangler dev 에서만 (D1 을 직접 본다)' : false;
const ADMIN = (() => { try { return JSON.parse(readFileSync(join(cloud, '.secrets', 'auth.json'), 'utf8')).ADMIN_TOKEN; } catch { return ''; } })();
const admin = (path, body) => req(path, { method: 'POST', headers: { authorization: `Bearer ${ADMIN}` }, body });
const wr = (...a) => execFileSync(process.execPath, [join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js'), ...a], { cwd: cloud, stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, WRANGLER_SEND_METRICS: 'false' } }).toString();
const sqlRows = command => { const out = wr('d1', 'execute', 'worshippresenter-web', '--local', '--json', '--command', command); return JSON.parse(out)[0].results; };

test('1번: 출력 · 무대 · 리모컨 · 편집기 페이지에 CSP(script-src nonce) · 모든 <script> 에 nonce', async () => {
  const cookie = await login('output');
  for (const p of ['/outputs/main', '/outputs/stage']) {
    const r = await req(p, { cookie });
    assert.equal(r.status, 200, p);
    const csp = r.headers.get('content-security-policy') || '';
    const nonce = /'nonce-([A-Za-z0-9]+)'/.exec(csp)?.[1];
    assert.ok(nonce && /script-src 'self' 'nonce-/.test(csp) && /object-src 'none'/.test(csp), csp);
    const tags = r.text.match(/<script\b[^>]*>/g) || [];
    assert.ok(tags.length >= 3 && tags.every(t => t.includes(`nonce="${nonce}"`)), tags.join(' '));
    // 16번: 이 배포의 앱 껍데기 판 (서비스 워커가 자기 판과 맞춰 본다)
    assert.match(r.headers.get('x-wp-shell') || '', /^[0-9a-f]{12}$/, '16번 x-wp-shell');
  }
  const remote = await req(`/remote?c=${CHURCH}`);
  assert.match(remote.headers.get('content-security-policy') || '', /script-src 'self' 'nonce-/);
});

test('5번: 없는 교회 이름으로 틀려도 auth_failures 줄이 생기지 않음 · 한 주소가 1분에 여러 번 틀리면 D1 전에 429', { skip }, async () => {
  const ip = newIp();
  const ghost = `nochurch-${run}`;
  for (let i = 0; i < 3; i++) assert.equal((await req('/auth/login', { method: 'POST', ip, headers: W, body: { church: ghost, secret: `wrong-key-${i}-xxxxxxxxxx` } })).status, 401);
  assert.equal(sqlRows(`SELECT COUNT(*) AS n FROM auth_failures WHERE church_id = '${ghost}'`)[0].n, 0, '없는 교회는 적지 않음');
  // 같은 주소가 1분에 20번 넘게 틀리면 (교회가 여럿이어도) 메모리 막이가 429
  const ip2 = newIp();
  let last = 0;
  for (let i = 0; i < 24; i++) last = (await req('/auth/login', { method: 'POST', ip: ip2, headers: W, body: { church: `ghost-${i}-${run}`, secret: 'x'.repeat(20) } })).status;
  assert.equal(last, 429);
});

test('6번 · 20번: 새 PIN 은 8자리 · PIN 은 머리글(X-PIN)로만 로그인 (주소 ?pin= 은 안 됨)', async () => {
  // 견본 교회는 앞 시험(틀린 PIN 32번)이 교회 전체 PIN 을 잠가 두므로 따로 만든 교회에서
  const ch = ADMIN ? await admin('/api/v1/admin/churches', { id: `rv6-${run}`, name: '점검 6' }) : null;
  const church = ch?.status === 200 ? ch.json.church : CHURCH;
  const owner = ch?.status === 200 ? cookieOf((await req('/auth/login', { method: 'POST', headers: W, body: { church, secret: ch.json.owner.secret }, ip: newIp() })).headers) : await login('owner');
  const made = await req('/api/v1/credentials', { method: 'POST', cookie: owner, headers: W, body: { role: 'remote', label: `점검 ${run}` } });
  assert.equal(made.status, 200, made.text);
  const c = made.json.credential;
  assert.match(c.secret, /^[1-9]\d{7}$/, '8자리');
  const byQuery = await req(`/r/state?pin=${c.secret}&c=${church}`, { ip: newIp() });
  assert.notEqual(byQuery.status, 200, '주소의 PIN 으로는 로그인되지 않음');
  assert.ok(!(byQuery.headers.getSetCookie?.() || []).some(c => c.startsWith('wp_session=v1')));
  const byHeader = await req(`/r/state?c=${church}`, { headers: { 'x-pin': c.secret }, ip: newIp() });
  assert.notEqual(byHeader.status, 401, byHeader.text);
  assert.ok((byHeader.headers.getSetCookie?.() || []).some(c => c.startsWith('wp_session=v1')), 'PIN 머리글로 로그인 쿠키');
  await req(`/api/v1/credentials/${c.id}`, { method: 'DELETE', cookie: owner, headers: W });
});

test('8번: 휴대폰 링크 목록 · 끊기 → 페이지 · 연결 403 · 붙은 휴대폰도 끊김 · 다른 링크로는 같은 id · 이름을 가로채지 못함', async () => {
  const owner = await login('owner');
  const mk = async name => (await req('/api/v1/media/phone-link', { method: 'POST', cookie: owner, headers: W, body: { name } })).json;
  const kOf = u => new URL(u).searchParams.get('k');
  const a = await mk('강단 휴대폰'), b = await mk('다른 휴대폰');
  assert.ok(a.expiresAt - Date.now() <= 12 * 3600_000 + 5000, '기본 12시간');
  const list = await req('/api/v1/media/phone-links', { cookie: owner });
  assert.ok(list.json.links.some(x => x.id === a.id && x.label === '강단 휴대폰'));
  // 진짜 휴대폰(a)이 붙어 id 'phoneA' · 이름 '강단 휴대폰'
  const pa = socket(`/rtc/phone?k=${kOf(a.url)}`, { origin: null }); await pa.opened; await pa.next('ready');
  pa.send({ t: 'hello', id: 'phoneA1', name: '강단 휴대폰' });
  await sleep(200);
  // 다른 링크(b)를 가진 사람이 같은 id 로 → 새로 온 쪽이 닫힘, 앞 휴대폰은 그대로
  const pb = socket(`/rtc/phone?k=${kOf(b.url)}`, { origin: null }); await pb.opened; await pb.next('ready');
  pb.send({ t: 'hello', id: 'phoneA1', name: '아무개' });
  assert.equal((await pb.waitClose()).code, 4009);
  // 같은 이름으로도
  const pc = socket(`/rtc/phone?k=${kOf(b.url)}`, { origin: null }); await pc.opened; await pc.next('ready');
  pc.send({ t: 'hello', id: 'phoneB1', name: '강단 휴대폰' });
  assert.equal((await pc.waitClose()).code, 4009);
  assert.equal(pa.closed, null, '진짜 휴대폰은 그대로');
  // 주인이 a 를 끊으면 붙은 휴대폰도 끊기고 링크도 403
  assert.equal((await req(`/api/v1/media/phone-links/${a.id}`, { method: 'DELETE', cookie: owner, headers: W })).status, 200);
  assert.equal((await pa.waitClose()).code, 4003);
  assert.equal((await req(`/phonecam?k=${kOf(a.url)}`)).status, 403);
  await assert.rejects(socket(`/rtc/phone?k=${kOf(a.url)}`, { origin: null }).opened, e => e.status === 403);
  // 편집 권한(사람 편집자 · 설치판)은 목록 · 끊기를 못 한다
  assert.equal((await req('/api/v1/media/phone-links', { cookie: await login('output') })).status, 403);
  await req(`/api/v1/media/phone-links/${b.id}`, { method: 'DELETE', cookie: owner, headers: W });
});

test('9번: 둘러보기는 큐시트 · 찬양만 고쳐 봄 — 템플릿 · 소스 · 설정은 못 고침 · 견본은 못 지움', { skip: !LOCAL && 'local' }, async () => {
  const r = await req('/demo', { ip: newIp() });
  if (r.status === 404) return; // 둘러보기가 꺼진 클라우드
  const A = cookieOf(r.headers);
  const put = (kind, id, payload, rev) => req(`/api/v1/documents/${kind}/${id}`, { method: 'PUT', cookie: A, headers: { ...W, ...(rev ? { 'if-match': String(rev) } : {}) }, body: payload });
  assert.equal((await put('cue', `demo-try-${run}`, { name: '내 것' })).status, 201);
  for (const kind of ['template', 'source', 'settings', 'scene', 'overlay', 'theme', 'macro']) {
    const x = await put(kind, `evil-${run}`, { name: 'x', sources: [{ kind: 'web', url: 'https://evil.example' }] });
    assert.equal(x.status, 403, kind);
    assert.equal(x.json.code, 'demo_readonly');
  }
  const seed = (await req('/api/v1/documents/cue/demo-cue-1', { cookie: A })).json;
  assert.equal((await req('/api/v1/documents/cue/demo-cue-1', { method: 'DELETE', cookie: A, headers: { ...W, 'if-match': String(seed.revision) } })).status, 403);
  const push = await req('/api/v1/sync', { method: 'POST', cookie: A, headers: W, body: { mutations: [{ mutationId: `m-${run}-x`, kind: 'settings', id: 'church', op: 'put', baseRevision: 0, payload: {} }] } });
  assert.equal(push.status, 403);
});

// 10번(If-Match: 0 · 문서 바이트 · 사람 수)은 test/review.test.mjs 단위 시험 (한도를 낮춘 등급으로)

test('13번: AI 주소의 호스트를 바꾸면 봉인한 키를 지운다 (같은 호스트는 그대로)', { skip: !LOCAL && 'local' }, async () => {
  const owner = await login('owner');
  const put = body => req('/api/v1/ai/settings', { method: 'PUT', cookie: owner, headers: W, body });
  const s = await put({ endpoint: 'mock://echo', model: 'mock-model', key: 'sk-mock-review-1234567890' });
  if (s.status !== 200) return; // AI_MOCK 이 없는 클라우드
  assert.equal((await req('/api/v1/ai/settings', { cookie: owner })).json.hasKey, true);
  await put({ endpoint: 'mock://echo/other-path' });
  assert.equal((await req('/api/v1/ai/settings', { cookie: owner })).json.hasKey, true, '같은 호스트');
  await put({ endpoint: 'mock://fail' });
  const after = (await req('/api/v1/ai/settings', { cookie: owner })).json;
  assert.equal(after.hasKey, false, '다른 호스트로 바꾸면 키가 지워짐');
  await put({ endpoint: '', key: '' });
});

test('15번: 남의 이름으로 여러 번 틀려도 그 이름의 진짜 사람은 (다른 주소에서) 들어온다 · 같은 이름은 다섯 교회까지만', { skip }, async () => {
  const owner = await login('owner');
  const name = `rv15-${run}`;
  const mk = await req('/api/v1/members', { method: 'POST', cookie: owner, headers: W, body: { login: name, role: 'editor', label: '점검 15' } });
  assert.equal(mk.status, 201, mk.text);
  for (let i = 0; i < 12; i++) await req('/auth/password', { method: 'POST', ip: newIp(), headers: W, body: { login: name, password: `wrong-${i}-xxxxxx` } });
  const ok = await req('/auth/password', { method: 'POST', ip: newIp(), headers: W, body: { login: name, password: mk.json.password } });
  assert.equal(ok.status, 200, `예전에는 이름 전역 잠금으로 429: ${ok.status} ${ok.text}`);
  // 같은 이름을 다른 다섯 교회가 쓰고 있으면 여섯째는 만들 수 없다 (쉬운 로그인이 다섯까지만 보므로)
  if (ADMIN) {
    const dup = `rv15d-${run}`;
    for (let i = 0; i < 5; i++) {
      const c = await admin('/api/v1/admin/churches', { id: `rv15c${i}-${run}`, name: 'x' });
      const oc = cookieOf((await req('/auth/login', { method: 'POST', headers: W, body: { church: c.json.church, secret: c.json.owner.secret }, ip: newIp() })).headers);
      assert.equal((await req('/api/v1/members', { method: 'POST', cookie: oc, headers: W, body: { login: dup, role: 'viewer' } })).status, 201);
    }
    const sixth = await req('/api/v1/members', { method: 'POST', cookie: owner, headers: W, body: { login: dup, role: 'viewer' } });
    assert.equal(sixth.status, 409);
    assert.equal(sixth.json.code, 'login_taken');
  }
  await req(`/api/v1/members/${mk.json.member.id}`, { method: 'DELETE', cookie: owner, headers: W });
});

test('17번: 출력 열쇠로 보낸 영상 끝남은 지금 영상 · 끝 가까이 · 한 번만 넘어간다', async () => {
  const cookie = await login('output');
  const bridge = await fakeBridge();
  const T = Date.now();
  bridge.send({ t: 'render', client: 'main', data: { version: 1, hasLive: true, slide: { kind: 'video' }, template: {}, video: { key: 'v1', playing: true, offset: 0, at: T, now: T } } });
  await sleep(150);
  const v = socket('/events?client=main', { cookie }); await v.opened; await v.next('render');
  const cmds = () => bridge.queue.filter(m => m.t === 'cmd');
  v.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 'v1', duration: 120 } });
  v.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'v1', duration: 1 } }); // 막 시작했는데 '끝남' (길이도 속임)
  v.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'other', duration: 1 } }); // 다른 영상
  await sleep(400);
  assert.deepEqual(cmds().map(m => m.cmd), ['videoMeta'], '길이 알림만 넘어감');
  // 끝 가까이(위치 119초) 에서는 한 번만
  bridge.send({ t: 'render', client: 'main', data: { version: 2, hasLive: true, slide: { kind: 'video' }, template: {}, video: { key: 'v1', playing: true, offset: 119, at: Date.now(), now: Date.now() } } });
  await v.next('render');
  v.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'v1', duration: 120 } });
  v.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'v1', duration: 120 } });
  await sleep(400);
  assert.deepEqual(cmds().map(m => m.cmd), ['videoMeta', 'videoEnded']);
  await v.close(); await bridge.close();
});
