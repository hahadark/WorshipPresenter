// 점검 '다시 확인(11/29)' 의 5 · 6 · 15 · 17 — 재현 시험 (로컬 wrangler dev). 고치기 전(22145a8)에는 실패한다.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BASE, LOCAL, req, login, cookieOf, newIp, socket, fakeBridge, sleep } from '../e2e/helpers.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const W = { 'x-worshipcue': '1', origin: BASE };
const run = Date.now().toString(36);
const ADMIN = (() => { try { return JSON.parse(readFileSync(join(cloud, '.secrets', 'auth.json'), 'utf8')).ADMIN_TOKEN; } catch { return ''; } })();
const skip = !LOCAL || !ADMIN ? '로컬 wrangler dev + 관리자 열쇠에서만' : false;
const admin = (path, body) => req(path, { method: 'POST', headers: { authorization: `Bearer ${ADMIN}` }, body });
async function newChurch(tag) {
  const c = await admin('/api/v1/admin/churches', { id: `${tag}-${run}`, name: tag });
  assert.equal(c.status, 200, c.text);
  const owner = cookieOf((await req('/auth/login', { method: 'POST', headers: W, body: { church: c.json.church, secret: c.json.owner.secret }, ip: newIp() })).headers);
  return { church: c.json.church, owner };
}

test('5번 다시: wp_session= 글자만 붙인 요청은 로그인으로 치지 않음 (서명 확인된 세션만)', { skip: !LOCAL && 'local' }, async () => {
  // 다른 시험의 newIp() 와 겹치지 않는 대역 (newIp 는 500번 뒤 되풀이 — 이 주소의 1분 막이가 뒤 시험의 로그인에 번지던 것)
  const ip = `203.0.113.${1 + Math.floor(Math.random() * 250)}`;
  let last = 0;
  for (let i = 0; i < 320 && last !== 429; i++) last = (await req('/health', { cookie: 'wp_session=anything', ip })).status;
  assert.equal(last, 429, '아무 값이나 붙여도 로그인 없는 요청 막이(1분 300번)에 걸림');
  // 진짜 세션은 막이에 들지 않음
  const out = await login('output');
  const ok = await req('/api/v1/me', { cookie: out, ip });
  assert.equal(ok.status, 200);
});

test('6번 다시: PIN 교회 잠금 중에도 주소마다 한 번은 맞혀 볼 수 있어 진짜 리모컨은 들어옴 · 틀린 주소는 그날 막힘', { skip }, async () => {
  const { church, owner } = await newChurch('rc6');
  const made = await req('/api/v1/credentials', { method: 'POST', cookie: owner, headers: W, body: { role: 'remote', label: '리모컨' } });
  const pin = made.json.credential.secret;
  for (let i = 0; i < 31; i++) await req(`/r/state?c=${church}`, { headers: { 'x-pin': String(10000000 + i) }, ip: newIp() });
  // 교회 전체가 잠긴 뒤: 새 주소에서 맞는 PIN → 들어옴 (예전: 429)
  const real = await req(`/r/state?c=${church}`, { headers: { 'x-pin': pin }, ip: newIp() });
  assert.notEqual(real.status, 429, real.text);
  assert.ok((real.headers.getSetCookie?.() || []).some(c => c.startsWith('wp_session=v1')), '진짜 리모컨 로그인');
  // 잠긴 동안 한 번 틀린 주소는 맞는 PIN 이어도 그날은 막힘
  const ip = newIp();
  assert.equal((await req(`/r/state?c=${church}`, { headers: { 'x-pin': '99999999' }, ip })).status, 401);
  assert.equal((await req(`/r/state?c=${church}`, { headers: { 'x-pin': pin }, ip })).status, 429);
});

test('15번 다시: 쉬운 로그인 계정별 한도 — 여러 주소로 나눠 틀려도 계정 하루 한도 뒤에는 주소마다 한 번 · 진짜 사람은 들어옴', { skip }, async () => {
  const { owner } = await newChurch('rc15');
  const name = `rc15-${run}`;
  const mk = await req('/api/v1/members', { method: 'POST', cookie: owner, headers: W, body: { login: name, role: 'editor' } });
  assert.equal(mk.status, 201, mk.text);
  for (let i = 0; i < 50; i++) await req('/auth/password', { method: 'POST', ip: newIp(), headers: W, body: { login: name, password: `guess-${i}-abcdef` } });
  // 한도 뒤: 이미 한 번 틀린 주소는 그 계정에 그날 막힘 (예전: 주소만 바꾸면 계속 맞혀 봄)
  const ip = newIp();
  assert.equal((await req('/auth/password', { method: 'POST', ip, headers: W, body: { login: name, password: 'wrong-again-xx' } })).status, 401);
  assert.equal((await req('/auth/password', { method: 'POST', ip, headers: W, body: { login: name, password: mk.json.password } })).status, 429);
  // 진짜 사람(새 주소, 맞는 비밀번호)은 들어옴
  assert.equal((await req('/auth/password', { method: 'POST', ip: newIp(), headers: W, body: { login: name, password: mk.json.password } })).status, 200);
});

test('17번 다시: 출력 열쇠가 videoMeta 로 긴 길이를 알려도 자동 넘김이 멈추지 않음 (송출 주체의 길이 · 없으면 화면마다 하나씩의 중간값)', async () => {
  const cookie = await login('output');
  const bridge = await fakeBridge();
  const cmds = () => bridge.queue.filter(m => m.t === 'cmd').map(m => m.cmd);
  const send = (version, video) => bridge.send({ t: 'render', client: 'main', data: { version, hasLive: true, slide: { kind: 'video' }, template: {}, video } });
  // (가) 송출 주체가 길이를 안다 (render video.duration = 120) — 출력 열쇠가 6시간이라 해도 무시
  let T = Date.now();
  send(1, { key: 'w1', playing: true, offset: 0, at: T, now: T, duration: 120 });
  await sleep(150);
  const legit = socket('/events?client=main', { cookie }); await legit.opened; await legit.next('render');
  const evil = socket('/events?client=main', { cookie }); await evil.opened; await evil.next('render');
  evil.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 'w1', duration: 6 * 3600 } });
  T = Date.now();
  send(2, { key: 'w1', playing: true, offset: 119, at: T, now: T, duration: 120 });
  await legit.next('render'); await evil.next('render');
  legit.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'w1', duration: 120 } });
  await sleep(400);
  assert.ok(cmds().includes('videoEnded'), `끝남이 넘어감: ${cmds().join(',')}`);
  // (나) 송출 주체가 길이를 모른다 — 화면마다 하나씩의 중간값 (진짜 둘 · 속이는 하나)
  bridge.queue.length = 0;
  T = Date.now();
  send(3, { key: 'w2', playing: true, offset: 0, at: T, now: T });
  await legit.next('render'); await evil.next('render');
  const legit2 = socket('/events?client=main', { cookie }); await legit2.opened; await legit2.next('render');
  legit.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 'w2', duration: 60 } });
  legit2.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 'w2', duration: 60 } });
  for (let i = 0; i < 3; i++) evil.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 'w2', duration: 6 * 3600 } }); // 같은 연결이 여러 번 알려도 하나로
  T = Date.now();
  send(4, { key: 'w2', playing: true, offset: 59, at: T, now: T });
  await legit.next('render');
  legit.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 'w2', duration: 60 } });
  await sleep(400);
  assert.ok(cmds().includes('videoEnded'), `중간값 60 으로 끝남이 넘어감: ${cmds().join(',')}`);
  for (const s of [legit, legit2, evil]) await s.close();
  await bridge.close();
});
