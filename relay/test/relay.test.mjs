// 중계 Worker 시험: wrangler dev(miniflare)를 띄워 진짜 HTTP · WebSocket 으로. 실행: npm test
// 한도는 --var 로 줄여서 본다.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, execSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const PORT = 47913;
const BASE = `http://127.0.0.1:${PORT}`;
const WS = `ws://127.0.0.1:${PORT}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let dev, state;

before(async () => {
  state = mkdtempSync(join(tmpdir(), 'wp-relay-'));
  const vars = { ROOM_TTL_MS: 15000, HOST_GRACE_MS: 1500, CODE_FAIL_PER_IP: 5, MAX_PHONES: 2, MAX_ROOMS_PER_IP: 50, CREATE_PER_IP_HOUR: 50 };
  const args = [join(root, 'node_modules/wrangler/bin/wrangler.js'), 'dev', '--port', String(PORT), '--ip', '127.0.0.1', '--persist-to', state, '--local-upstream', `127.0.0.1:${PORT}`, '--upstream-protocol', 'http'];
  for (const [k, v] of Object.entries(vars)) args.push('--var', `${k}:${v}`);
  dev = spawn(process.execPath, args, { cwd: root, stdio: ['ignore', 'pipe', 'pipe'] });
  let log = '';
  dev.stdout.on('data', (d) => { log += d; });
  dev.stderr.on('data', (d) => { log += d; });
  for (let i = 0; i < 120; i++) {
    try { await fetch(BASE + '/api/none'); return; } catch { await sleep(500); }
  }
  throw new Error('wrangler dev 가 안 떴음\n' + log);
});

after(() => {
  if (process.platform === 'win32') { try { execSync(`taskkill /pid ${dev.pid} /t /f`, { stdio: 'ignore' }); } catch { /* 이미 꺼짐 */ } }
  else dev.kill();
  setTimeout(() => { try { rmSync(state, { recursive: true, force: true }); } catch { /* 잠김 */ } }, 500).unref();
});

const post = async (path, body, headers = {}) => {
  const r = await fetch(BASE + path, { method: 'POST', headers, body: body && JSON.stringify(body) });
  return { status: r.status, ...(await r.json()) };
};

// 받은 글을 차례로 꺼내 보는 WebSocket
function sock(url, opts) {
  const ws = new WebSocket(url, opts);
  const got = [], waiters = [];
  let closed = null;
  const pump = () => { while (waiters.length && (got.length || closed)) waiters.shift()(); };
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.t === 'end') closed ??= m.code; else got.push(m); pump(); };
  ws.onclose = (e) => { closed ??= e.code; pump(); };
  ws.onerror = () => {};
  const wait = () => new Promise((res, rej) => {
    const timer = setTimeout(() => rej(new Error('시간 초과')), 5000);
    waiters.push(() => { clearTimeout(timer); res(); });
    pump();
  });
  return {
    ws,
    send: (o) => ws.send(typeof o === 'string' ? o : JSON.stringify(o)),
    async next(type) {
      for (;;) {
        await wait();
        if (!got.length) throw new Error('닫힘 ' + closed);
        const m = got.shift();
        if (!type || m.t === type) return m;
      }
    },
    async closed() { for (;;) { if (closed) return closed; got.length = 0; await wait(); } },
    close: () => ws.close(1000),
  };
}
const host = (r) => sock(`${WS}/api/host?room=${r.room}`, { headers: { authorization: 'Bearer ' + r.secret } });
const phone = (room, token) => sock(`${WS}/api/phone?room=${room}`, ['wp1', token]);

async function open() {
  const r = await post('/api/rooms');
  assert.equal(r.status, 200);
  const h = host(r);
  const info = await h.next('info');
  assert.equal(info.code, r.code);
  return { r, h };
}

test('방 만들기: 추측할 수 없는 값, 6자리 번호', async () => {
  const { r, h } = await open();
  assert.match(r.room, /^[A-Za-z0-9_-]{22}$/);
  assert.ok(r.secret.length >= 40);
  assert.match(r.code, /^\d{6}$/);
  h.send({ t: 'bye' });
});

test('PC 비밀이 틀리면 PC 자리에 못 앉는다', async () => {
  const { r, h } = await open();
  const bad = sock(`${WS}/api/host?room=${r.room}`, { headers: { authorization: 'Bearer nope' } });
  await bad.closed();
  h.send({ t: 'state', d: { ok: 1 } });
  h.send({ t: 'bye' });
});

test('번호로 들어가 명령 · 상태가 오가고, 새 번호면 모두 끊긴다', async () => {
  const { r, h } = await open();
  const j = await post('/api/join', { code: r.code });
  assert.equal(j.status, 200);
  const p = phone(j.room, j.token);
  assert.equal((await h.next('phones')).n, 1);
  h.send({ t: 'state', d: { live: { index: 0 } } });
  assert.equal((await p.next('state')).d.live.index, 0);
  p.send({ t: 'do', id: 7, d: { action: 'next' } });
  const cmd = await h.next('cmd');
  assert.deepEqual(cmd.d, { action: 'next' });
  h.send({ t: 'res', to: cmd.from, id: cmd.id, ok: true });
  assert.equal((await p.next('res')).ok, true);

  h.send({ t: 'rotate' });
  assert.equal(await p.closed(), 4001);
  const info = await h.next('info');
  assert.notEqual(info.code, r.code);
  assert.equal(await phone(j.room, j.token).closed(), 4001, '옛 토큰');
  assert.equal((await post('/api/join', { code: info.code })).status, 200);
  h.send({ t: 'bye' });
});

test('QR 값은 한 번만', async () => {
  const { r, h } = await open();
  const j = await post('/api/join', { room: r.room, ticket: r.ticket });
  assert.equal(j.status, 200);
  const info = await h.next('info');
  assert.notEqual(info.ticket, r.ticket);
  assert.equal((await post('/api/join', { room: r.room, ticket: r.ticket })).status, 401);
  assert.equal((await post('/api/join', { room: r.room, ticket: info.ticket })).status, 200);
  h.send({ t: 'bye' });
});

test('휴대폰 수 · 보내는 빠르기 · 크기 한도', async () => {
  const { r, h } = await open();
  const j = await post('/api/join', { code: r.code });
  const a = phone(j.room, j.token), b = phone(j.room, j.token);
  assert.equal((await h.next('phones')).n, 1);
  assert.equal((await h.next('phones')).n, 2);
  assert.equal(await phone(j.room, j.token).closed(), 4005);
  assert.equal((await post('/api/join', { code: r.code })).status, 503);
  for (let i = 0; i < 40; i++) a.send({ t: 'do', id: i, d: {} });
  assert.equal(await a.closed(), 4008);
  b.send({ t: 'do', id: 1, d: { text: 'x'.repeat(3000) } });
  assert.equal(await b.closed(), 1009);
  h.send({ t: 'bye' });
});

test('PC 가 끊기면 휴대폰이 끊기고 못 들어가며, 잠시 뒤 방이 사라진다', async () => {
  const { r, h } = await open();
  const j = await post('/api/join', { code: r.code });
  const p = phone(j.room, j.token);
  await h.next('phones');
  h.close();
  assert.equal(await p.closed(), 4002);
  assert.equal((await post('/api/join', { code: r.code })).status, 503);
  assert.equal(await phone(j.room, j.token).closed(), 4002);
  await sleep(2500); // HOST_GRACE_MS
  assert.equal(await phone(j.room, j.token).closed(), 4001);
  assert.equal((await post('/api/join', { room: r.room, ticket: r.ticket })).status, 410);
});

test('수명이 지난 방은 닫힌다', async () => {
  const { r, h } = await open();
  const j = await post('/api/join', { code: r.code });
  const p = phone(j.room, j.token);
  await sleep(16000); // ROOM_TTL_MS
  assert.equal(await p.closed(), 4001);
  assert.equal(await h.closed(), 4001);
  assert.equal((await post('/api/join', { room: r.room, ticket: r.ticket })).status, 410);
});

test('틀린 번호는 5번 뒤 막힌다 (맞는 번호도)', async () => {
  const { r, h } = await open();
  const wrong = r.code === '111111' ? '222222' : '111111';
  for (let i = 0; i < 5; i++) assert.equal((await post('/api/join', { code: wrong })).status, 401);
  assert.equal((await post('/api/join', { code: wrong })).status, 429);
  assert.equal((await post('/api/join', { code: r.code })).status, 429);
  assert.equal((await post('/api/join', { room: r.room, ticket: r.ticket })).status, 200, 'QR 은 된다');
  h.send({ t: 'bye' });
});

test('다른 사이트에서 보낸 들어가기는 거절', async () => {
  assert.equal((await post('/api/join', { code: '123456' }, { origin: 'https://evil.example' })).status, 403);
});
