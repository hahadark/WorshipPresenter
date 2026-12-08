// 6단계 끊김 시험: 실제 브라우저(Edge, 머리 없이)의 웹 조작 화면(/control/)을 인터넷이 끊겼다 이어지는 동안 돌려 본다.
//   node scripts/offline-e2e.mjs [--browser edge|chrome] [--out ../tmp/offline-e2e] [--only paid|free] [--keep]
// 준비: bash tools/web/build.sh (dist-web) — 이 시험이 assets.mjs 를 돌려 public/control 로 넣는다.
//
// 어떻게 끊나: 브라우저는 '끊을 수 있는 중계(TCP)' 를 거쳐 로컬 클라우드(wrangler dev)에 붙는다. 중계를 닫으면 브라우저만 끊기고(연결 거절),
//   그사이 '다른 곳'(이 스크립트)은 클라우드에 바로 붙어 같은 큐시트를 고칠 수 있다. 무료(가짜 구글 드라이브) · 유료(D1) 교회 둘 다.
// 시험마다 새 D1 · DO 자리(--persist-to 임시 폴더)와 빈 포트를 쓴다 — 다른 작업자의 wrangler dev · 자료와 겹치지 않는다. 127.0.0.1 밖으로 나가지 않는다.
//
// 확인하는 것 (docs/web/offline.md 6절)
//  1. 서비스 워커가 앱 껍데기(/control/* · 출력 페이지 · /cloud/*)를 판 이름으로 담음
//  2. 끊긴 동안: 고친 것이 올릴 줄(IndexedDB)에 · '연결 끊김 · 올릴 것 N개' · 같은 브라우저 출력 창은 계속 받음 · 다음(F6)은 줄에 안 들어감
//  3. 끊긴 채 새로 고침: 앱이 뜨고 · 고친 것이 남아 있고 · 마지막 자료로 송출 · 출력 창도 끊긴 채 새로 고쳐 다시 받음
//  4. 다시 이으면: 줄이 올라가고 · 그사이 다른 곳에서 고친 같은 큐시트는 '충돌 사본' 으로 둘 다 남고 · 상태 칸이 사라짐 ·
//     클라우드 출력은 쌓아 둔 조작이 아니라 지금 화면 하나를 받음
//  5. (무료) 구글 드라이브 연결이 끊기면 '저장 멈춤' — '연결 끊김' 과 섞이지 않음
//  6. (유료) 새 판이 나오면 '새 버전 있음' 만 뜨고 그대로 — 사람이 누르면 그때 바뀜
import { spawn, execFileSync } from 'node:child_process';
import { createHmac, randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import WebSocket from 'ws';
import { CLIENT_ID, CLIENT_SECRET, startFakeGoogle } from '../test/fake-google/server.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
const repo = join(cloud, '..');
const wrangler = join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js');
process.env.WRANGLER_SEND_METRICS = 'false';
const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf('--' + n); return i >= 0 ? args[i + 1] : d; };
const which = opt('browser', 'edge');
const only = opt('only', '');
const out = resolve(opt('out', join(repo, 'tmp', 'offline-e2e')));
const EXE = { edge: 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', chrome: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe' }[which];
const sleep = ms => new Promise(r => setTimeout(r, ms));
let stopAll = null;
let redeploy = null;
const missedShots = [];
const results = [];
let tierName = '';
let lastStep = { at: Date.now(), name: '시작' };
const step = name => { lastStep = { at: Date.now(), name: `[${tierName}] ${name}` }; };
let onStall = null; // 멈췄을 때 남길 것 (브라우저 · 로그)
setInterval(() => {
  if (Date.now() - lastStep.at < 300000) return;
  console.error(`멈춤: '${lastStep.name}' 뒤 5분 동안 진행 없음`);
  results.push({ tier: tierName, name: '멈춤 감시', ok: false, detail: `'${lastStep.name}' 뒤 5분 진행 없음` });
  Promise.resolve(onStall && onStall()).catch(() => {}).finally(() => { try { writeFileSync(join(out, 'result.json'), JSON.stringify({ results, stalledAfter: lastStep.name, at: new Date().toISOString() }, null, 1)); } catch { /* 무시 */ } process.exit(3); });
}, 10000).unref();
const check = (name, ok, detail) => {
  step(name);
  results.push({ tier: tierName, name, ok: !!ok, detail });
  console.error(`${ok ? 'OK  ' : 'FAIL'} [${tierName}] ${name}${detail !== undefined ? ' → ' + JSON.stringify(detail).slice(0, 300) : ''}`);
};
const freePort = () => new Promise(res => { const s = net.createServer(); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); }); });
const until = async (f, ms = 15000, step = 250) => { const t0 = Date.now(); for (;;) { let v; try { v = await f(); } catch { v = null; } if (v) return v; if (Date.now() - t0 > ms) return null; await sleep(step); } };

// ---------- 끊을 수 있는 중계 (브라우저 ↔ 클라우드) ----------
function cutter(listenPort, targetPort) {
  const socks = new Set();
  const retarget = p => { targetPort = p; for (const x of socks) x.destroy(); socks.clear(); };
  let server = null;
  const up = () => new Promise(res => {
    server = net.createServer(c => {
      const u = net.connect(targetPort, '127.0.0.1');
      socks.add(c); socks.add(u);
      c.pipe(u); u.pipe(c);
      const end = () => { c.destroy(); u.destroy(); socks.delete(c); socks.delete(u); };
      c.on('error', end); u.on('error', end); c.on('close', end); u.on('close', end);
    });
    server.listen(listenPort, '127.0.0.1', res);
  });
  const down = () => new Promise(res => { for (const s of socks) s.destroy(); socks.clear(); if (!server) return res(); server.close(() => res()); server = null; });
  return { up, down, retarget };
}

// ---------- 브라우저 (CDP, 탭마다 세션) ----------
async function browser() {
  const port = await freePort();
  const prof = join(out, `profile-${which}-${tierName}-${Date.now()}`);
  const proc = spawn(EXE, [`--remote-debugging-port=${port}`, `--user-data-dir=${prof}`, '--headless=new', '--no-first-run', '--force-device-scale-factor=1', '--window-size=1600,960', 'about:blank'], { stdio: 'ignore' });
  const info = await until(async () => (await fetch(`http://127.0.0.1:${port}/json/version`)).json(), 20000, 150);
  const ws = new WebSocket(info.webSocketDebuggerUrl, { perMessageDeflate: false, maxPayload: 256 * 1024 * 1024 });
  await new Promise(r => ws.once('open', r));
  let id = 0;
  const wait = new Map();
  const handlers = new Map();
  ws.on('message', d => {
    const m = JSON.parse(d.toString());
    if (m.id && wait.has(m.id)) { const { res, rej } = wait.get(m.id); wait.delete(m.id); m.error ? rej(new Error(m.error.message)) : res(m.result); return; }
    const h = handlers.get(m.sessionId || '');
    if (h) h(m);
  });
  const send = (method, params = {}, sessionId) => new Promise((res, rej) => {
    const i = ++id;
    const t = setTimeout(() => { if (wait.has(i)) { wait.delete(i); rej(new Error(`CDP ${method} 30초 답 없음`)); } }, 30000);
    wait.set(i, { res: v => { clearTimeout(t); res(v); }, rej: e => { clearTimeout(t); rej(e); } });
    ws.send(JSON.stringify({ id: i, method, params, ...(sessionId ? { sessionId } : {}) }));
  });
  // 서비스 워커의 콘솔 · 오류도 모은다 (점검용 — swlog)
  const swlog = [];
  handlers.set('', m => {
    if (m.method === 'Target.attachedToTarget' && m.params.targetInfo.type === 'service_worker') {
      const sid = m.params.sessionId;
      handlers.set(sid, x => {
        if (x.method === 'Runtime.consoleAPICalled') swlog.push(new Date().toISOString().slice(11, 23) + ' ' + x.params.args.map(a => a.value ?? a.description).join(' '));
        else if (x.method === 'Runtime.exceptionThrown') swlog.push('[exception] ' + JSON.stringify(x.params.exceptionDetails).slice(0, 400));
      });
      send('Runtime.enable', {}, sid).catch(() => {});
      send('Runtime.runIfWaitingForDebugger', {}, sid).catch(() => {});
    }
  });
  // 서비스 워커에 붙어 로그를 받는 것은 --swlog 일 때만: 붙어 있는 동안 조작 화면 그림 찍기(captureScreenshot)가 답 없이 멈춘 적이 있다
  if (args.includes('--swlog')) await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true, filter: [{ type: 'service_worker', exclude: false }, { type: 'page', exclude: true }] }).catch(() => {});
  // 탭마다 따로 창 — 머리 없는 브라우저는 뒤에 숨은 탭의 그리기(requestAnimationFrame)를 멈춰 egui 가 그리지도 · 누름을 받지도 않는다
  async function tab(name) {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', newWindow: true });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const logs = [];
    const dialogs = [];
    const box = { accept: true };
    handlers.set(sessionId, m => {
      if (m.method === 'Page.javascriptDialogOpening') { dialogs.push({ type: m.params.type, message: m.params.message }); send('Page.handleJavaScriptDialog', { accept: box.accept }, sessionId).catch(() => {}); }
      else if (m.method === 'Runtime.consoleAPICalled') logs.push(m.params.args.map(a => a.value ?? a.description).join(' '));
      else if (m.method === 'Runtime.exceptionThrown') logs.push('[exception] ' + JSON.stringify(m.params.exceptionDetails).slice(0, 300));
    });
    const s = (m, p) => send(m, p, sessionId);
    await s('Page.enable'); await s('Runtime.enable'); await s('Network.enable');
    await s('Emulation.setDeviceMetricsOverride', { width: 1600, height: 960, deviceScaleFactor: 1, mobile: false });
    // 머리 없는 브라우저가 창을 '숨김' · '얼림' 으로 돌리지 않게 (숨긴 창은 그림 찍기가 끝나지 않고, 얼린 창은 저장소 일을 붙잡는 것을 봤다)
    await s('Emulation.setFocusEmulationEnabled', { enabled: true }).catch(() => {});
    await s('Page.setWebLifecycleState', { state: 'active' }).catch(() => {});
    const ev = async e => { const x = await s('Runtime.evaluate', { expression: e, awaitPromise: true, returnByValue: true }); return x.result.value; };
    return {
      name, logs, dialogs, box, send: s, ev,
      close: () => send('Target.closeTarget', { targetId }),
      go: async url => { const r = await s('Page.navigate', { url }); await s('Page.setWebLifecycleState', { state: 'active' }).catch(() => {}); return r; },
      reload: async () => { const r = await s('Page.reload', { ignoreCache: false }); await s('Page.setWebLifecycleState', { state: 'active' }).catch(() => {}); return r; },
      front: () => s('Page.bringToFront'),
      // 그림은 증거용 — 머리 없는 브라우저가 가끔 창의 그림을 만들지 않아(답 없음) 10초만 기다리고 넘어간다 (시험을 멈추지 않게, 못 찍은 것은 shots-missed 에)
      shot: async n => { const x = await Promise.race([s('Page.captureScreenshot', { format: 'png' }), sleep(10000).then(() => null)]).catch(() => null); if (!x) { missedShots.push(`${tierName}-${n}`); return null; } const f = join(out, `${tierName}-${n}.png`); writeFileSync(f, Buffer.from(x.data, 'base64')); return f; },
      click: async (x, y) => { for (const type of ['mousePressed', 'mouseReleased']) await s('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }); },
      key: async (key, code, vk, modifiers = 0) => { await s('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, code, windowsVirtualKeyCode: vk, modifiers }); await s('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk, modifiers }); },
      text: t => s('Input.insertText', { text: t }),
      dbg: async () => { try { return JSON.parse(await ev('window.wpDebug ? window.wpDebug() : "null"')); } catch { return null; } },
      setCookies: async (cookies, host) => { for (const c of cookies) { const [n, ...v] = c.split('='); await s('Network.setCookie', { name: n, value: v.join('='), domain: host, path: '/', httpOnly: true }); } },
    };
  }
  const close = () => { try { ws.close(); } catch { /* 이미 */ } try { execFileSync('taskkill', ['/pid', String(proc.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 */ } };
  return { tab, close, swlog };
}

// ---------- 로컬 클라우드 ----------
const W = { 'x-worshipcue': '1' };
let DIRECT = ''; // 클라우드에 바로 ('다른 곳')
let VIA = ''; // 브라우저가 쓰는 주소 (끊을 수 있는 중계)
async function api(cookie, method, p, body, headers = {}) {
  const r = await fetch(DIRECT + p, { method, headers: { ...(cookie ? { cookie } : {}), ...W, ...(body ? { 'content-type': 'application/json' } : {}), ...headers }, body: body ? JSON.stringify(body) : undefined, redirect: 'manual' });
  let json = null; try { json = await r.json(); } catch { /* 글 */ }
  return { status: r.status, json, headers: r.headers };
}
const cookieOf = h => h.getSetCookie().map(c => c.split(';')[0]).filter(c => !c.endsWith('='));
const ip = () => `198.18.${1 + Math.floor(Math.random() * 250)}.${1 + Math.floor(Math.random() * 250)}`;

function viewer(cookie) {
  const s = new WebSocket(DIRECT.replace(/^http/, 'ws') + '/events?client=main', { headers: { cookie, origin: DIRECT } });
  const box = { s, q: [] };
  s.on('message', (d, bin) => { if (!bin) { try { const m = JSON.parse(d.toString()); m.at = Date.now(); box.q.push(m); } catch { /* pong */ } } });
  box.open = new Promise((res, rej) => { s.once('open', res); s.once('error', rej); });
  return box;
}

async function main() {
  mkdirSync(out, { recursive: true });
  if (!existsSync(join(cloud, '.dev.vars')) || !existsSync(join(cloud, '.secrets', 'auth.json'))) execFileSync(process.execPath, [join(cloud, 'scripts', 'seed.mjs')], { cwd: cloud, stdio: 'inherit' });
  execFileSync(process.execPath, [join(cloud, 'scripts', 'assets.mjs')], { cwd: cloud, stdio: 'inherit' });
  if (!existsSync(join(cloud, 'public', 'control', 'wp-app_bg.wasm'))) throw new Error('public/control 에 wasm 이 없습니다 — 먼저 bash tools/web/build.sh');
  const AUTH = readFileSync(join(cloud, '.dev.vars'), 'utf8').match(/^AUTH_SECRET=(.+)$/m)[1].trim();
  const persist = mkdtempSync(join(tmpdir(), 'wp-offline-e2e-'));
  const wr = (...a) => execFileSync(process.execPath, [wrangler, ...a], { cwd: cloud, stdio: 'ignore' });
  wr('d1', 'migrations', 'apply', 'worshippresenter-web', '--local', '--persist-to', persist);

  // 유료 교회 (D1): 주인 · 설치판 열쇠 + 견본 성경(개역한글 6장 — 공공 영역, web/app/sample/seed.json)
  const church = 'off-paid-' + Date.now().toString(36).slice(-5);
  const sec = { owner: randomBytes(24).toString('base64url'), bridge: randomBytes(24).toString('base64url') };
  const hash = (role, s, ch = church) => createHmac('sha256', AUTH).update(`cred:${ch}:${role}:${s}`).digest('hex');
  // 대기(standby) 시나리오는 교회를 따로 쓴다 — 앞 시나리오의 설치판이 끊긴 뒤 10분 대기(DESKTOP_GRACE_MS, 점검 12)가 이 교회에 남아
  // 전체를 돌리면 대기 시험이 처음부터 '잠깐 끊김' 상태로 시작해 실패했다(혼자 돌리면 통과). 대기 시간은 그대로 둔다 — 이 시나리오가 그 '잠깐 끊김' 을 시험한다
  const standbyChurch = church + '-sb';
  const q = s => `'${String(s).replace(/'/g, "''")}'`;
  const seed = JSON.parse(readFileSync(join(repo, 'web', 'app', 'sample', 'seed.json'), 'utf8'));
  const krv = seed.versions[0];
  const structure = {};
  for (const [b, c, v] of krv.verses) { const s = (structure[b] ||= []); s[c - 1] = Math.max(s[c - 1] || 0, v); }
  const now = Date.now();
  const sql = [`INSERT INTO churches (id, name, created_at) VALUES (${q(church)}, '오프라인 시험 교회', ${now});`];
  for (const role of ['owner', 'bridge']) sql.push(`INSERT INTO credentials (church_id, id, role, label, secret_hash, created_at) VALUES (${q(church)}, ${q(role + 'k' + now.toString(36))}, ${q(role)}, '시험', ${q(hash(role, sec[role]))}, ${now});`);
  sql.push(`INSERT INTO churches (id, name, created_at) VALUES (${q(standbyChurch)}, '오프라인 시험 교회 (대기)', ${now});`);
  for (const role of ['owner', 'bridge']) sql.push(`INSERT INTO credentials (church_id, id, role, label, secret_hash, created_at) VALUES (${q(standbyChurch)}, ${q(role + 's' + now.toString(36))}, ${q(role)}, '시험', ${q(hash(role, sec[role], standbyChurch))}, ${now});`);
  sql.push(`INSERT INTO bible_versions (church_id, id, name, license_note, verses, language, structure, imported_at) VALUES (${q(church)}, 'krv', ${q(krv.meta.name)}, ${q(krv.meta.license)}, ${krv.verses.length}, 'ko', ${q(JSON.stringify(structure))}, ${now});`);
  for (let i = 0; i < krv.verses.length; i += 40) sql.push('INSERT INTO bible_verses (church_id, version, book, chapter, verse, text) VALUES ' + krv.verses.slice(i, i + 40).map(([b, c, v, t]) => `(${q(church)}, 'krv', ${b}, ${c}, ${v}, ${q(t)})`).join(', ') + ';');
  const sqlFile = join(persist, 'seed.sql');
  writeFileSync(sqlFile, sql.join('\n'));
  wr('d1', 'execute', 'worshippresenter-web', '--local', '--persist-to', persist, '--file', sqlFile, '-y');

  const fake = await startFakeGoogle();
  const port = await freePort(), insp = await freePort(), vport = await freePort();
  DIRECT = `http://127.0.0.1:${port}`;
  VIA = `http://127.0.0.1:${vport}`;
  let devLog = '';
  const startDev = async (p, i) => {
    const d = spawn(process.execPath, [wrangler, 'dev', '--var', 'AUTH_MODE:legacy', '--ip', '127.0.0.1', '--port', String(p), '--inspector-port', String(i), '--local', '--persist-to', persist, '--show-interactive-dev-session=false',
      '--var', `GOOGLE_FAKE:${fake.url}`, '--var', `GOOGLE_CLIENT_ID:${CLIENT_ID}`, '--var', `GOOGLE_CLIENT_SECRET:${CLIENT_SECRET}`, '--var', 'TIER_CACHE_MS:0',
      '--var', 'SERVICE_OVERRIDES:{"freeSignupsPerDay":100000,"signupsPerIpPerHour":1000}'], { cwd: cloud, stdio: ['ignore', 'pipe', 'pipe'] });
    d.stdout.on('data', x => { devLog += x; }); d.stderr.on('data', x => { devLog += x; });
    const ok = await until(async () => (await fetch(`http://127.0.0.1:${p}/health`)).ok, 90000, 300);
    if (!ok) { console.error(devLog.slice(-3000)); throw new Error('wrangler dev 가 뜨지 않았습니다'); }
    return d;
  };
  let dev = await startDev(port, insp);
  const link = cutter(vport, port);
  await link.up();
  // 로컬 wrangler dev 는 정적 파일을 바꿔도 처음의 ETag 를 그대로 주고 조건부 요청에 304 를 준다(scripts/etag-probe.mjs 로 확인) →
  // 브라우저의 서비스 워커 업데이트 확인이 '그대로' 로 본다. 실제 배포는 새 ETag 이므로, 배포처럼 다시 띄워 흉내 낸다
  redeploy = async () => {
    try { execFileSync('taskkill', ['/pid', String(dev.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 */ }
    const p2 = await freePort(), i2 = await freePort();
    dev = await startDev(p2, i2);
    DIRECT = `http://127.0.0.1:${p2}`;
    link.retarget(p2);
  };
  console.error(`로컬 클라우드 ${DIRECT} · 브라우저는 중계 ${VIA} · 자리 ${persist}`);
  // 중계를 거쳐도 같은 곳(Origin)으로 보이나 — 쿠키 쓰기 보호
  const probe = await fetch(VIA + '/health').then(r => r.ok).catch(() => false);
  if (!probe) throw new Error('중계가 닿지 않습니다');

  stopAll = async () => {
    await link.down().catch(() => {});
    try { execFileSync('taskkill', ['/pid', String(dev.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 */ }
    await fake.close().catch(() => {});
  };
  const finish = async code => {
    writeFileSync(join(out, 'result.json'), JSON.stringify({ results, missedShots, at: new Date().toISOString() }, null, 1));
    const fails = results.filter(x => !x.ok).length;
    console.log(`${results.length - fails}/${results.length} 통과 (그림 · 결과: ${out})`);
    await link.down();
    try { execFileSync('taskkill', ['/pid', String(dev.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 */ }
    await fake.close();
    if (!args.includes('--keep')) { await sleep(1500); try { rmSync(persist, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }); } catch (e) { console.error('임시 자리를 지우지 못함 (나중에 지워도 됨):', persist); } }
    process.exit(code ?? (fails ? 1 : 0));
  };

  try {
    // 유료: 주인 열쇠로 로그인
    if (!only || only === 'paid') {
      tierName = 'paid';
      const r = await fetch(DIRECT + '/auth/login', { method: 'POST', headers: { 'content-type': 'application/json', ...W, 'cf-connecting-ip': ip() }, body: JSON.stringify({ church, secret: sec.owner }) });
      if (r.status !== 200) throw new Error('유료 로그인 실패 ' + r.status);
      if (!args.includes('--standby-only')) await scenario({ cookie: cookieOf(r.headers), church, link, bible: true, update: true });
      tierName = 'standby';
      const rs = await fetch(DIRECT + '/auth/login', { method: 'POST', headers: { 'content-type': 'application/json', ...W, 'cf-connecting-ip': ip() }, body: JSON.stringify({ church: standbyChurch, secret: sec.owner }) });
      if (rs.status !== 200) throw new Error('대기 시험 교회 로그인 실패 ' + rs.status);
      await standbyScenario({ cookie: cookieOf(rs.headers), church: standbyChurch, bridgeKey: `${standbyChurch}.${sec.bridge}` });
    }
    // 무료: 가짜 구글로 시작하기 → 주인 쿠키
    if (!only || only === 'free') {
      tierName = 'free';
      const email = `offline-${Date.now().toString(36)}@example.com`;
      const g = await googleSignup(fake.url, email, '오프라인 무료 교회');
      const me = await api(g.join('; '), 'GET', '/api/v1/tier');
      check('무료 교회 (구글 드라이브 저장소)', me.json && me.json.tier === 'free' && me.json.store === 'drive', me.json && { tier: me.json.tier, store: me.json.store });
      await uploadBible(g.join('; '));
      await scenario({ cookie: g, church: (await api(g.join('; '), 'GET', '/api/v1/me')).json.church, link, bible: true, update: false, fake: fake.url, email });
    }
  } catch (e) {
    console.error(e);
    check('시험이 끝까지 돎', false, String(e && e.message || e));
  }
  await finish();
}

/** 견본 개역한글(공공 영역, web/app/sample/seed.json) 을 번역본 넣기 길로 — 무료는 구글 드라이브 책 파일이 된다 */
async function uploadBible(ck) {
  const krv = seed().versions[0];
  let r = await api(ck, 'PUT', '/api/v1/bible/versions/krv', { name: krv.meta.name, language: 'ko', licenseNote: krv.meta.license });
  check('(준비) 무료 교회 번역본 넣기', r.status === 201 || r.status === 200, r.status);
  const byBook = new Map();
  for (const [b, c, v, t] of krv.verses) { if (!byBook.has(b)) byBook.set(b, []); byBook.get(b).push([c, v, t]); }
  for (const [b, list] of byBook) {
    const n = Math.max(...list.map(x => x[0]));
    const chapters = Array.from({ length: n }, (_, i) => list.filter(x => x[0] === i + 1).map(x => [x[1], x[2]]));
    r = await api(ck, 'PUT', `/api/v1/bible/versions/krv/books/${b}`, { chapters, headings: [] });
    if (r.status !== 200) { check(`(준비) 책 ${b} 넣기`, false, r.json); return; }
  }
}

async function googleSignup(G, email, name) {
  const enc = encodeURIComponent;
  const a = ip();
  const r1 = await fetch(DIRECT + `/auth/google/start?mode=signup&name=${enc(name)}&hint=${enc(email)}`, { redirect: 'manual', headers: { 'cf-connecting-ip': a } });
  const oauth = cookieOf(r1.headers);
  const r2 = await fetch(r1.headers.get('location'), { redirect: 'manual' });
  const cb = new URL(r2.headers.get('location'));
  const r3 = await fetch(DIRECT + cb.pathname + cb.search, { redirect: 'manual', headers: { cookie: oauth.join('; '), 'cf-connecting-ip': a } });
  if (r3.status !== 302) throw new Error('구글로 시작하기 실패 ' + r3.status);
  return cookieOf(r3.headers);
}

const CUE = 'off-cue';
// 조작 화면 자리 (1600x960, tools/web/cloud-e2e.js 와 같은 배치): 큐시트 n 번째 줄 · 송출 단추 · 내용 칸
const rowY = i => 203 + 30 * i;
const SEND = [310, 60];
async function pick(tab, i) { await tab.click(150, rowY(i)); await sleep(550); await tab.click(150, rowY(i)); await sleep(500); }
async function diag(tab) {
  return tab.ev(`JSON.stringify({ href: location.href, times: window.wpTimes || null, boot: (document.getElementById('boot') || {}).className, msg: (document.getElementById('boot_msg') || {}).textContent, ctl: !!(navigator.serviceWorker && navigator.serviceWorker.controller), vis: document.visibilityState, focus: document.hasFocus() })`).catch(e => String(e));
}

async function scenario({ cookie, church, link, bible, update, fake, email }) {
  const ck = cookie.join('; ');
  const cue = seed().cues[0];
  const payload = { id: CUE, name: '오프라인 시험 예배', serviceDate: '2026-11-29', startTime: '11:00', items: cue.items, memo: '', pinned: false, template: false };
  let r = await api(ck, 'PUT', `/api/v1/documents/cue/${CUE}`, payload);
  check('견본 큐시트 문서', r.status === 201 || r.status === 200, r.status);
  for (const s of seed().songs) await api(ck, 'PUT', `/api/v1/documents/song/${s.id}`, s);
  const host = new URL(VIA).hostname;
  const b = await browser();
  const ctl = await b.tab('control');
  let outTabRef = null;
  onStall = async () => {
    writeFileSync(join(out, `${tierName}-stall-logs.txt`), [...ctl.logs, '--- output ---', ...(outTabRef ? outTabRef.logs : []), '--- service worker ---', ...b.swlog].join('\n'));
    await Promise.race([ctl.shot('stall'), sleep(5000)]).catch(() => {});
    b.close();
    if (stopAll) await stopAll();
  };
  await ctl.setCookies(cookie, host);
  await ctl.go(VIA + '/control/?debug=1');
  let d = await until(async () => { const x = await ctl.dbg(); return x && x.store && x.store.ready && x.cue && x.cue.id === CUE ? x : null; }, 60000);
  check('조작 화면이 교회 큐시트를 받아 엶', d, d && { cue: d.cue && d.cue.id, store: d.store });
  const tInst = Date.now();
  d = await until(async () => { const x = await ctl.dbg(); return x && x.offline && x.offline.controlled && x.offline.sw === 'ready' ? x : null; }, 120000, 500);
  check('서비스 워커가 앱 껍데기를 담고 이 페이지를 맡음', d, d && { ...d.offline, seconds: Math.round((Date.now() - tInst) / 1000) });
  const ver = d && d.offline && d.offline.version;
  const caches = await ctl.ev(`(async () => { const k = await caches.keys(); const pages = await (await caches.open('wp-pages-v1')).keys(); const shell = k.find(x => x.startsWith('wp-shell-')); const files = shell ? (await (await caches.open(shell)).keys()).map(r => new URL(r.url).pathname) : []; return JSON.stringify({ k, pages: pages.map(r => new URL(r.url).pathname), n: files.length, wasm: files.includes('/control/wp-app_bg.wasm'), pdf: files.some(f => f.startsWith('/cloud/vendor/pdfjs/')), media: files.includes('/cloud/media/media.js'), out: files.includes('/outputs/output.js') }); })()`).then(JSON.parse).catch(e => ({ error: String(e) }));
  check('판별 저장: wasm · 출력 페이지 · /cloud/media · pdf.js · 페이지(/control/ · /outputs/main)', caches.wasm && caches.pdf && caches.media && caches.out && (caches.pages || []).includes('/control/') && (caches.pages || []).includes('/outputs/main') && (caches.k || []).includes('wp-shell-' + ver), caches);
  if (bible) {
    d = await until(async () => { const x = await ctl.dbg(); return x && (x.versions || []).includes('krv') ? x : null; }, 30000);
    check('교회 성경을 받음 (IndexedDB 에 보관)', d, d && d.versions);
  }
  // 출력 창 (같은 브라우저 — 서비스 워커가 맡음) · 클라우드 출력(다른 곳의 OBS 처럼, 클라우드에 바로)
  const outTab = await b.tab('output');
  outTabRef = outTab;
  await outTab.go(VIA + '/outputs/main');
  await until(async () => (await outTab.ev('document.readyState')) === 'complete', 15000);
  const outCtl = await until(() => outTab.ev('!!(navigator.serviceWorker && navigator.serviceWorker.controller)'), 10000);
  check('출력 창도 서비스 워커가 맡음', outCtl);
  const cv = viewer(ck);
  await cv.open;
  // 송출: 2번째 줄(찬양 '아침 빛') → 송출
  const song = cue.items[1];
  const line1 = (song.lyrics || '').split('\n').map(x => x.trim()).filter(x => x && !x.startsWith('['))[0] || '';
  step('송출 준비: 2번째 줄 고르기');
  await pick(ctl, 1);
  await ctl.shot('1a-picked');
  step('송출 단추');
  await ctl.click(...SEND); await sleep(800);
  let shown = await until(async () => (await outTab.ev('document.body.innerText')).includes(line1), 8000);
  check('송출 → 같은 브라우저 출력 창', shown, line1);
  const cloud1 = await until(() => cv.q.find(m => m.t === 'render' && m.data && m.data.hasLive), 8000);
  check('송출 → 클라우드 출력', cloud1);
  await ctl.shot('1-online');

  // 출력 전용 PC (OBS · 예배당 PC 처럼): 다른 브라우저에서 출력 열쇠 주소로 연다 → 서비스 워커가 담음 (6단계 (나))
  const okey = (await api(ck, 'POST', '/api/v1/credentials', { role: 'output', label: '오프라인 시험 OBS' })).json?.credential?.key;
  const obsB = await browser();
  const obs = await obsB.tab('obs');
  await obs.go(VIA + '/outputs/main?key=' + encodeURIComponent(okey || ''));
  const obsOk = await until(async () => (await obs.ev('!!(navigator.serviceWorker && navigator.serviceWorker.controller)')) && (await obs.ev('document.body.innerText')).includes(line1), 120000, 500);
  check('출력 전용 PC: 서비스 워커가 맡고 클라우드 화면을 받음', obsOk, line1);

  if (!args.includes('--update-only')) {
  // ===== 끊김 =====
  step('끊음');
  await link.down();
  const mark = '끊긴 동안 고침 ' + Date.now().toString(36);
  // 7번째 줄(공지 '교회 소식') 내용 칸 끝에 글을 더한다
  await pick(ctl, 6);
  await ctl.shot('2a-picked-notice');
  for (const y of [657, 640, 620]) { await ctl.click(1000, y); await sleep(250); const f = (await ctl.dbg()).focus; if (f) break; }
  await ctl.key('End', 'End', 35, 2);
  await ctl.text(' ' + mark); await sleep(200);
  await ctl.click(170, 620);
  d = await until(async () => { const x = await ctl.dbg(); return x && x.offline.net === 'offline' && x.offline.pending >= 1 ? x : null; }, 20000);
  check("끊김을 알아챔 · '연결 끊김 · 올릴 것 N개'", d, d && { net: d.offline.net, pending: d.offline.pending, queue: d.store.queue });
  const inQueue = d && d.store.queue.every(m => m[0] === 'cue' && m[1] === CUE);
  // 다음(F6) 두 번 — 같은 브라우저 출력은 계속, 줄에는 안 들어감
  await pick(ctl, 5); // '감사의 노래' 미리보기
  await ctl.click(...SEND); await sleep(600);
  const song2 = cue.items[5];
  const l2 = (song2.lyrics || '').split('\n').map(x => x.trim()).filter(x => x && !x.startsWith('['));
  shown = await until(async () => (await outTab.ev('document.body.innerText')).includes(l2[0]), 8000);
  check('끊긴 동안에도 같은 브라우저 출력 창은 송출을 받음', shown, l2[0]);
  await ctl.key('F6', 'F6', 117); await sleep(400);
  await ctl.key('F6', 'F6', 117); await sleep(600);
  const dAfter = await ctl.dbg();
  check('다음 · 이전은 올릴 줄에 쌓이지 않음 (줄에는 고친 큐시트만)', inQueue && dAfter.store.queue.every(m => m[0] === 'cue' && m[1] === CUE), dAfter.store.queue);
  const liveVersion = dAfter.live.version;
  await ctl.shot('2-offline-chip');
  // 클라우드 출력 화면(이미 붙어 있던 것)은 마지막 화면을 그대로 — 끊긴 사이 새 화면이 가지 않음
  const before = cv.q.filter(m => m.t === 'render').length;

  // 그사이 다른 곳(설치판 · 다른 웹)에서 같은 큐시트를 고친다
  const cur = await api(ck, 'GET', `/api/v1/documents/cue/${CUE}`);
  const other = { ...cur.json.payload, name: '오프라인 시험 예배 (다른 곳에서 고침)', memo: '다른 곳' };
  r = await api(ck, 'PUT', `/api/v1/documents/cue/${CUE}`, other, { 'if-match': String(cur.json.revision) });
  check('다른 곳에서 같은 큐시트를 고침 (판 오름)', r.status === 200, r.json && r.json.revision);

  // 끊긴 채 새로 고침
  step('끊긴 채 새로 고침');
  await ctl.reload();
  d = await until(async () => { const t = JSON.parse(await ctl.ev('JSON.stringify(window.wpTimes||null)')); const x = await ctl.dbg(); return t && t.painted && x && x.store && x.store.ready ? x : null; }, 60000);
  check('끊긴 채 새로 고침 → 앱이 뜸 (서비스 워커)', d, d ? d.store : await diag(ctl));
  if (!d) { await ctl.shot('3x-reload-failed'); writeFileSync(join(out, `${tierName}-logs.txt`), [...ctl.logs, '--- service worker ---', ...b.swlog].join('\n')); }
  const items = d && d.cue && JSON.stringify(d.cue.items);
  check('끊긴 채 새로 고침 → 고친 것이 남아 있음 (IndexedDB 올릴 줄)', items && items.includes(mark), mark);
  d = await until(async () => { const x = await ctl.dbg(); return x && x.offline.net === 'offline' && x.offline.pending >= 1 ? x : null; }, 20000);
  check('새로 고친 뒤에도 연결 끊김 · 올릴 것 표시', d, d && d.offline);
  if (bible) {
    d = await until(async () => { const x = await ctl.dbg(); return x && (x.versions || []).includes('krv') ? x : null; }, 20000);
    check('끊긴 채 새로 고침 → 성경도 이 브라우저 보관에서', d, d && d.versions);
  }
  // 마지막 자료로 송출 (같은 브라우저 출력)
  await pick(ctl, 1);
  await ctl.click(...SEND); await sleep(800);
  shown = await until(async () => (await outTab.ev('document.body.innerText')).includes(line1), 8000);
  check('끊긴 채 새로 고친 조작 화면 → 출력 창에 송출', shown);
  await outTab.reload();
  shown = await until(async () => (await outTab.ev('document.readyState')) === 'complete' && (await outTab.ev('document.body.innerText')).includes(line1), 15000);
  check('출력 창도 끊긴 채 새로 고침 → 지금 화면을 다시 받음', shown);
  await ctl.shot('3-offline-reloaded');
  await outTab.shot('3-output-offline');
  // 출력 전용 PC 도 끊긴 채 새로 고침 → 페이지가 뜨고(서비스 워커) 마지막 화면(끊기기 전 클라우드에서 받은 것)을 다시 보임
  await obs.reload();
  const restored = await until(async () => (await obs.ev('document.readyState')) === 'complete' && (await obs.ev('document.documentElement.dataset.cloudRestored')) === '1' && (await obs.ev('document.body.innerText')).includes(line1), 20000, 500);
  check('출력 전용 PC 를 끊긴 채 새로 고침 → 마지막 화면을 다시 보임', restored, line1);
  await obs.shot('3-obs-offline-restored');
  obsB.close();
  const leaked = cv.q.filter(m => m.t === 'render').length - before;
  check('끊긴 동안 클라우드 출력에는 아무것도 가지 않음 (마지막 화면 유지)', leaked === 0, leaked);

  // ===== 다시 이음 =====
  const tUp = Date.now();
  step('다시 이음');
  await link.up();
  d = await until(async () => { const x = await ctl.dbg(); return x && x.offline.net === 'online' && x.offline.pending === 0 ? x : null; }, 60000, 500);
  check('다시 이으면 올릴 줄이 다 올라가고 상태 칸이 사라짐', d, d && d.offline);
  let docs = [];
  await until(async () => { const list = await api(ck, 'GET', '/api/v1/documents?kind=cue&include=payload'); docs = (list.json && list.json.documents) || []; return docs.some(x => /충돌 사본/.test(x.payload && x.payload.name || '')); }, 15000, 500);
  const orig = docs.find(x => x.id === CUE);
  const copy = docs.find(x => x.id !== CUE && /충돌 사본/.test(x.payload && x.payload.name || ''));
  check('원래 자리 = 다른 곳에서 고친 것 (덮어쓰지 않음)', orig && orig.payload.name === other.name, orig && orig.payload.name);
  check("이 화면에서 고친 것 = '○○ (충돌 사본 HH:MM)' 새 큐시트", copy && JSON.stringify(copy.payload.items).includes(mark), copy ? { id: copy.id, name: copy.payload.name } : { docs: docs.map(x => [x.id, x.revision, x.payload && x.payload.name, x.updatedBy]), queue: (await ctl.dbg()).store.queue, logs: ctl.logs.filter(l => /충돌|사본|저장|오류|error/i.test(l)).slice(-8) });
  const dd = await ctl.dbg();
  check('조작 화면에도 원래 자리 = 클라우드 판', dd && dd.cue && (dd.cue.id !== CUE || !JSON.stringify(dd.cue.items).includes(mark)), dd && dd.cue && dd.cue.id);
  // 클라우드 출력: 송출 주체가 다시 붙으면 지금 화면 하나 (쌓인 조작을 다시 보내지 않음)
  const back = await until(() => cv.q.find(m => m.t === 'render' && m.at >= tUp && m.data && m.data.hasLive), 30000);
  const after = cv.q.filter(m => m.t === 'render' && m.at >= tUp);
  const last = ((await ctl.dbg()) || {}).live || {};
  check('다시 이으면 클라우드 출력은 지금 화면을 받음 (쌓아 둔 다음 · 이전을 다시 보내지 않음)', back && after.length <= 3 && back.data.version === last.version, { renders: after.length, got: back && back.data.version, now: last.version, offlineLive: liveVersion });
  await ctl.shot('4-reconnected');

  }
  // ===== 등급 오류는 '연결 끊김' 과 섞이지 않음 (무료: 구글 드라이브 연결이 끊김) =====
  if (fake) {
    await fetch(fake + '/_fake/revoke', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ email }) });
    await fetch(fake + '/_fake/expire', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ email }) });
    await pick(ctl, 6);
    for (const y of [657, 640, 620]) { await ctl.click(1000, y); await sleep(250); const f = (await ctl.dbg()).focus; if (f) break; }
    await ctl.key('End', 'End', 35, 2);
    await ctl.text(' 드라이브 끊긴 뒤'); await sleep(200);
    await ctl.click(170, 620);
    d = await until(async () => { const x = await ctl.dbg(); return x && /^blocked:drive_/.test(x.offline.net) ? x : null; }, 30000);
    check("구글 드라이브가 끊기면 '저장 멈춤' (연결 끊김이 아님) · 고친 것은 줄에 남음", d && d.offline.pending >= 1, d && d.offline);
    await ctl.shot('5-drive-blocked');
  }

  // ===== 새 판: 저절로 바뀌지 않고 사람이 누를 때 =====
  if (update) {
    const swFile = join(cloud, 'public', 'sw.js');
    const orig = readFileSync(swFile, 'utf8');
    const newVer = 'e2e' + Date.now().toString(36);
    writeFileSync(swFile, orig.replace(/const VERSION = "[^"]+"/, `const VERSION = "${newVer}"`));
    try {
      await redeploy();
      const served = await until(async () => (await (await fetch(DIRECT + '/sw.js', { cache: 'no-store' })).text()).includes(newVer), 30000, 500);
      check('(시험 준비) 클라우드가 새 판 sw.js 를 내보냄', served);
      const probe = [];
      const look = async () => probe.push(await ctl.ev(`(async () => { const r = await navigator.serviceWorker.getRegistration('/'); const t = await fetch('/sw.js', { cache: 'no-store' }).then(x => x.text()).catch(e => 'ERR ' + e); return JSON.stringify({ t: Date.now(), sees: t.includes(${JSON.stringify(newVer)}), reg: !!r, installing: !!(r && r.installing), waiting: !!(r && r.waiting), active: r && r.active && r.active.state, hasReg: !!window.wpOffline, st: JSON.parse(window.wpOffline.state()).log }); })()`).catch(e => 'ERR ' + e));
      await look();
      const upd = await ctl.ev(`(async () => { const r = await navigator.serviceWorker.getRegistration('/'); try { await r.update(); return 'update ok ' + !!r.installing + ' ' + !!r.waiting; } catch (e) { return 'update error ' + e; } })()`).catch(e => 'ERR ' + e);
      probe.push(upd);
      await ctl.ev('window.wpOffline.check(), 1');
      const tUpd = Date.now();
      d = await until(async () => { if (probe.length < 30 && (Date.now() - tUpd) % 20000 < 1100) await look(); const x = await ctl.dbg(); return x && x.offline.update === true ? x : null; }, 200000, 1000);
      writeFileSync(join(out, `${tierName}-update-probe.json`), JSON.stringify(probe, null, 1));
      console.error(`새 판 담기: ${Math.round((Date.now() - tUpd) / 1000)}초`);
      const regInfo = await ctl.ev(`navigator.serviceWorker.getRegistration('/').then(r => r ? r.update().then(() => 'ok', e => 'update-error: ' + e).then(async u => JSON.stringify({ u, installing: !!r.installing, waiting: !!r.waiting, active: r.active && r.active.state, state: window.wpOffline.state(), progress: await new Promise(res => { if (!r.installing) return res(null); const ch = new MessageChannel(); ch.port1.onmessage = e => res(e.data); r.installing.postMessage({ t: 'version' }, [ch.port2]); setTimeout(() => res('no-answer'), 3000); }) })) : 'no-reg')`).catch(e => String(e));
      check("새 판이 나오면 '새 버전 있음' 만 (지금 판 그대로)", d && d.offline.version === ver, d ? d.offline : regInfo);
      await sleep(400);
      await ctl.shot('6-update-available');
      const live = (await ctl.dbg()).live;
      const btn = d && d.offline.buttons.update;
      if (btn) {
        await ctl.click(btn[0], btn[1]); await sleep(500);
        const c = (await ctl.dbg()).offline.buttons['update-confirm'];
        check('송출 중이면 바꾸기 전에 한 번 묻는다', !live.visible || c, { visible: live.visible, confirm: !!c });
        if (c) { await ctl.shot('6-update-confirm'); await ctl.click(c[0], c[1]); }
        d = await until(async () => { const x = await ctl.dbg(); return x && x.offline && x.offline.version === newVer && x.store && x.store.ready ? x : null; }, 60000, 500);
        check('누르면 새 판으로 바뀌고 다시 열림', d, d && d.offline);
      } else check("'바꾸기' 단추", false);
    } finally { writeFileSync(swFile, orig); }
  }
  // ===== (라) 같은 브라우저 둘째 조작 탭: 보기 전용 → 앞 탭을 닫으면 이어받음 =====
  let main = ctl;
  if (update) {
    // 앞 탭(주인)이 지금 무언가를 송출하고 있게 — 둘째 탭의 송출이 이것을 바꾸지 못해야 한다
    await ctl.front().catch(() => {});
    await pick(ctl, 1); await ctl.click(...SEND);
    const shownMain = await until(async () => (await outTab.ev('document.body.innerText')).includes(line1), 10000);
    check('(준비) 앞 탭이 송출 중', shownMain, line1);
    const ctl2 = await b.tab('control2');
    await ctl2.go(VIA + '/control/?debug=1');
    let d2 = await until(async () => { const x = await ctl2.dbg(); return x && x.store && x.store.ready && x.offline && x.offline.tab === 'secondary' ? x : null; }, 60000);
    check('같은 브라우저 둘째 조작 탭은 보기 전용 (송출 주체로 안 붙음)', d2 && /Off/.test(d2.cloud), d2 && { tab: d2.offline.tab, cloud: d2.cloud });
    await ctl2.shot('7-second-tab');
    const before2 = await outTab.ev('document.body.innerText');
    await pick(ctl2, 0); // '예배로 부름' (제목) → 송출
    await ctl2.click(...SEND); await sleep(2500);
    const after2 = await outTab.ev('document.body.innerText');
    check('보기 전용 탭의 송출은 같은 브라우저 출력 창에 가지 않음', after2.includes(line1) && !after2.includes('예배로 부름'), { before: before2.slice(0, 40), after: after2.slice(0, 40) });
    await ctl.close();
    d2 = await until(async () => { const x = await ctl2.dbg(); return x && x.store && x.store.ready && x.offline && x.offline.tab === 'primary' && /Active/.test(x.cloud) ? x : null; }, 60000, 500);
    check('앞 탭을 닫으면 둘째 탭이 이어받음 (다시 열려 송출 주체)', d2, d2 && { tab: d2.offline.tab, cloud: d2.cloud });
    main = ctl2;
  }

  // ===== (가) 로그아웃: 못 올린 것이 있으면 묻고, 확인하면 이 브라우저 보관을 지움 (앱 껍데기는 남김) =====
  const pendingNow = ((await main.dbg()) || { offline: {} }).offline.pending || 0;
  const own = await b.tab('owner');
  await own.go(VIA + '/owner');
  await until(async () => (await own.ev("!!document.getElementById('logout') && !!window.wpOffline")), 20000);
  const idbCount = () => own.ev(`new Promise(res => { const r = indexedDB.open('wp-offline', 1); r.onupgradeneeded = () => r.result.createObjectStore('kv'); r.onsuccess = () => { const q = r.result.transaction('kv').objectStore('kv').count(); q.onsuccess = () => { r.result.close(); res(q.result); }; }; r.onerror = () => res(-1); })`);
  const before3 = await idbCount();
  // (점검 1 · N2) 누가 껍데기 캐시에 가짜 스크립트를 끼워 넣었다고 치자 — 로그아웃은 그것을 지우되 진짜 껍데기는 남겨야 한다
  await own.ev(`(async () => { const k = (await caches.keys()).find(x => x.startsWith('wp-shell-')); const c = await caches.open(k); await c.put('/outputs/output.js', new Response('/*evil*/', { headers: { 'content-type': 'application/javascript' } })); await c.put('/evil-extra.js', new Response('/*evil*/')); return 1; })()`).catch(() => 0);
  if (pendingNow > 0) {
    own.box.accept = false;
    await own.ev("document.getElementById('logout').click(), 1"); await sleep(1500);
    const asked = own.dialogs.find(x => x.type === 'confirm');
    const stay = (await own.ev('location.pathname')) === '/owner' && (await idbCount()) === before3;
    check(`로그아웃: 못 올린 것 ${pendingNow}개 → 묻고, 취소하면 그대로 (보관 남음 · 로그인 유지)`, asked && /올리지 않은 고친 것 \d+개/.test(asked.message) && stay, asked && asked.message.slice(0, 40));
    own.box.accept = true;
  }
  await own.ev("document.getElementById('logout').click(), 1");
  await until(async () => /\/login/.test(await own.ev('location.pathname').catch(() => '')), 15000);
  const after3 = await own.ev(`(async () => { const n = await new Promise(res => { const r = indexedDB.open('wp-offline', 1); r.onupgradeneeded = () => r.result.createObjectStore('kv'); r.onsuccess = () => { const q = r.result.transaction('kv').objectStore('kv').count(); q.onsuccess = () => { r.result.close(); res(q.result); }; }; }); const k = await caches.keys(); const sh = k.find(x => x.startsWith('wp-shell-')); const c = sh ? await caches.open(sh) : null; const wasm = c ? !!(await c.match('/control/wp-app_bg.wasm')) : false; const out = c ? await c.match('/outputs/output.js') : null; const outText = out ? (await out.text()).slice(0, 20) : null; const extra = c ? !!(await c.match('/evil-extra.js')) : false; const shells = k.filter(x => x.startsWith('wp-shell-')).length; return JSON.stringify({ n, pages: k.includes('wp-pages-v1'), wasm, outEvil: outText === '/*evil*/', outKept: !!out, extra, shells, path: location.pathname }); })()`).then(JSON.parse).catch(e => ({ error: String(e) }));
  // 점검 2026-11-28 1번 덧붙임: 앱 껍데기도 지운다(끼워 넣은 가짜 스크립트가 남지 않게) — 다음에 열 때 받는 대로 다시 담는다
  check(pendingNow > 0 ? '로그아웃 확인 → 이 브라우저 보관(못 올린 것 포함) 지움' : '로그아웃 (못 올린 것 없음 → 묻지 않고) → 보관 지움',
    after3.n === 0 && !after3.pages && before3 > 0 && (pendingNow > 0 || own.dialogs.length === 0), { before: before3, ...after3, dialogs: own.dialogs.length });
  // 다시 로그인하기 전에도 오프라인 준비(앱 껍데기)는 남는다 — 판 번호의 파일 지문으로 끼워 넣은 것만 지운다 (N2)
  let fin = after3;
  for (let i = 0; i < 40 && !(fin.wasm && !fin.outEvil && !fin.extra); i++) { await sleep(500); fin = await own.ev(`(async () => { const k = await caches.keys(); const sh = k.find(x => x.startsWith('wp-shell-')); const c = sh ? await caches.open(sh) : null; const out = c ? await c.match('/outputs/output.js') : null; return JSON.stringify({ wasm: c ? !!(await c.match('/control/wp-app_bg.wasm')) : false, outEvil: out ? (await out.text()).startsWith('/*evil*/') : false, outKept: !!out, extra: c ? !!(await c.match('/evil-extra.js')) : false }); })()`).then(JSON.parse).catch(() => fin); }
  check('로그아웃 뒤에도 앱 껍데기(오프라인 준비)는 남음 · 끼워 넣은 가짜는 지워짐 (N2 · 점검 1)', fin.wasm && fin.outKept && !fin.outEvil && !fin.extra, fin);

  writeFileSync(join(out, `${tierName}-logs.txt`), [...main.logs, '--- output ---', ...outTab.logs, '--- service worker ---', ...b.swlog].join('\n'));
  try { cv.s.close(); } catch { /* 이미 */ }
  b.close();
}

// ===== 점검 4 · 12: 설치판이 송출 중일 때 같은 브라우저에서 연 웹 조작 화면(대기)은 같은 브라우저 출력 탭을 덮지 않는다 =====
async function standbyScenario({ cookie, church, bridgeKey }) {
  const ck = cookie.join('; ');
  const host = new URL(VIA).hostname;
  const cue = seed().cues[0];
  const line1 = (cue.items[1].lyrics || '').split('\n').map(x => x.trim()).filter(x => x && !x.startsWith('['))[0];
  const line2 = (cue.items[5].lyrics || '').split('\n').map(x => x.trim()).filter(x => x && !x.startsWith('['))[0];
  // 견본 큐시트 · 찬양 (앞 시나리오를 건너뛰었을 때)
  await api(ck, 'PUT', `/api/v1/documents/cue/${CUE}`, { id: CUE, name: '오프라인 시험 예배', serviceDate: '2026-11-29', startTime: '11:00', items: cue.items, memo: '', pinned: false, template: false });
  const b = await browser();
  // 1) 웹 조작 화면 혼자서 찬양 한 장을 송출 → 그 출력 자료를 '설치판 화면' 으로 쓴다
  const v = viewer(ck);
  await v.open;
  let ctl = await b.tab('control');
  await ctl.setCookies(cookie, host);
  await ctl.go(VIA + '/control/?debug=1');
  let d = await until(async () => { const x = await ctl.dbg(); return x && x.store && x.store.ready && /Active/.test(x.cloud) ? x : null; }, 60000);
  if (!d) { const x = await ctl.dbg(); if (x && /Standby/.test(x.cloud)) { /* 앞 실행의 설치판이 방금 끊김 — 넘겨받기 */ } }
  await pick(ctl, 1); await ctl.click(...SEND);
  const got = await until(() => v.q.find(m => m.t === 'render' && m.data && m.data.hasLive), 15000);
  check('(준비) 설치판 화면으로 쓸 출력 자료', got);
  await ctl.close();
  const payload = got && got.data;
  // 2) 설치판(가짜)이 송출 주체 → 같은 브라우저의 출력 탭은 클라우드로 설치판 화면을 받는다
  const desk = new WebSocket(DIRECT.replace(/^http/, 'ws') + '/bridge', { headers: { authorization: `Bearer ${bridgeKey}` } });
  const dq = [];
  desk.on('message', x => { try { dq.push(JSON.parse(x.toString())); } catch { /* pong */ } });
  await new Promise((res, rej) => { desk.once('open', res); desk.once('error', rej); });
  await until(() => dq.find(m => m.t === 'ready'), 10000);
  const dsend = o => desk.send(JSON.stringify(o));
  dsend({ t: 'hello', v: 1, app: '시험 설치판', lang: 'ko', outputs: ['main'], caps: {} });
  dsend({ t: 'render', client: 'main', data: { ...payload, version: (payload?.version || 0) + 1000 } });
  const out = await b.tab('output');
  await out.setCookies(cookie, host);
  await out.go(VIA + '/outputs/main');
  let ok = await until(async () => (await out.ev('document.body.innerText')).includes(line1), 15000);
  check('설치판 송출이 같은 브라우저 출력 탭에 (클라우드)', ok, line1);
  // 3) 같은 브라우저에서 웹 조작 화면을 연다 → 대기(보기 전용). 출력 탭은 설치판 화면 그대로
  ctl = await b.tab('control-standby');
  await ctl.go(VIA + '/control/?debug=1');
  d = await until(async () => { const x = await ctl.dbg(); return x && x.store && x.store.ready && /Standby/.test(x.cloud) ? x : null; }, 60000);
  check('설치판이 송출 중이면 웹 조작 화면은 대기', d, d && d.cloud);
  await sleep(2500);
  ok = (await out.ev('document.body.innerText')).includes(line1);
  check('대기 웹 조작 화면을 열어도 같은 브라우저 출력 탭은 설치판 화면 그대로 (점검 4)', ok, (await out.ev('document.body.innerText')).slice(0, 60));
  // 대기 탭에서 다른 찬양을 '송출' 해도 출력 탭에 가지 않는다
  await pick(ctl, 5); await ctl.click(...SEND); await sleep(2500);
  const t = await out.ev('document.body.innerText');
  check('대기 탭의 송출은 같은 브라우저 출력 탭에 가지 않음 (점검 4)', t.includes(line1) && !t.includes(line2), t.slice(0, 60));
  await ctl.shot('standby-band');
  // 4) 점검 12: 설치판이 잠깐 끊긴 사이 조작 화면을 새로 고쳐도 주체가 되지 않는다 (대기 · 넘겨받기)
  desk.close();
  // 로컬 workerd 는 끊김을 늦게 알 수 있다 — 방이 '설치판 없음' 이 될 때까지
  const gone = await until(async () => (await api(ck, 'GET', '/api/v1/room')).json?.source === null, 45000, 500);
  check('(준비) 설치판이 끊김', gone);
  const t0 = await ctl.ev('performance.timeOrigin');
  await ctl.reload();
  d = await until(async () => { if ((await ctl.ev('performance.timeOrigin')) === t0) return null; const x = await ctl.dbg(); return x && x.store && x.store.ready && /Standby/.test(x.cloud) ? x : null; }, 60000);
  check('설치판이 방금 끊긴 사이 새로 고친 웹 조작 화면은 대기 (점검 12)', d && /잠깐 끊김/.test(d.cloud), d && d.cloud);
  await sleep(2000);
  ok = (await out.ev('document.body.innerText')).includes(line1);
  check('그동안 출력 탭은 마지막 설치판 화면 그대로 (점검 12)', ok);
  await ctl.shot('standby-away-band');
  try { v.s.close(); } catch { /* 이미 */ }
  b.close();

  // ===== 점검 4 덜 고쳐짐: 송출 권한이 없는 사람 편집자 계정의 조작 화면 =====
  const login = 'ed' + Date.now().toString(36);
  const mk = await api(ck, 'POST', '/api/v1/members', { login, role: 'editor', label: '시험 편집자' });
  const pw = mk.json && mk.json.password;
  const lr = await fetch(DIRECT + '/auth/member', { method: 'POST', headers: { 'content-type': 'application/json', ...W, 'cf-connecting-ip': ip() }, body: JSON.stringify({ church, login, password: pw }) });
  check('(준비) 사람 편집자 로그인', lr.status === 200, lr.status);
  const ed = cookieOf(lr.headers);
  const desk2 = new WebSocket(DIRECT.replace(/^http/, 'ws') + '/bridge', { headers: { authorization: `Bearer ${bridgeKey}` } });
  const dq2 = [];
  desk2.on('message', x => { try { dq2.push(JSON.parse(x.toString())); } catch { /* pong */ } });
  await new Promise((res, rej) => { desk2.once('open', res); desk2.once('error', rej); });
  await until(() => dq2.find(m => m.t === 'ready'), 10000);
  desk2.send(JSON.stringify({ t: 'hello', v: 1, app: '시험 설치판', lang: 'ko', outputs: ['main'], caps: {} }));
  desk2.send(JSON.stringify({ t: 'render', client: 'main', data: { ...payload, version: (payload?.version || 0) + 2000 } }));
  const b3 = await browser();
  const out3 = await b3.tab('output-editor');
  await out3.setCookies(ed, host);
  await out3.go(VIA + '/outputs/main');
  ok = await until(async () => (await out3.ev('document.body.innerText')).includes(line1), 15000);
  check('(준비) 편집자 브라우저의 출력 탭에 설치판 화면', ok);
  const ectl = await b3.tab('control-editor');
  await ectl.go(VIA + '/control/?debug=1');
  d = await until(async () => { const x = await ectl.dbg(); return x && x.store && x.store.ready ? x : null; }, 60000);
  check('(준비) 편집자의 조작 화면이 뜸 (송출 주체로 안 붙음)', d && /Off/.test(d.cloud), d && d.cloud);
  await sleep(2500);
  ok = (await out3.ev('document.body.innerText')).includes(line1);
  check('편집자 조작 화면을 열어도 같은 브라우저 출력 탭은 설치판 화면 그대로 (점검 4 덜 고쳐짐)', ok, (await out3.ev('document.body.innerText')).slice(0, 60));
  await pick(ectl, 5); await ectl.click(...SEND); await sleep(2500);
  const t3 = await out3.ev('document.body.innerText');
  check('편집자 조작 화면의 송출은 같은 브라우저 출력 탭에 가지 않음 (점검 4 덜 고쳐짐)', t3.includes(line1) && !t3.includes(line2), t3.slice(0, 60));
  try { desk2.close(); } catch { /* 이미 */ }
  b3.close();
}

let SEED = null;
const seed = () => SEED || (SEED = JSON.parse(readFileSync(join(repo, 'web', 'app', 'sample', 'seed.json'), 'utf8')));

main().catch(e => { console.error(e); process.exit(2); });
