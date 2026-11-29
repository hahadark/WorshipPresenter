// 예배당 화면을 고른 모니터에 전체 화면으로 (웹 조작 화면) — 끝에서 끝, 화면에 창을 띄우지 않는다(헤드리스).
// 둘째 모니터는 브라우저 점검 기능으로 흉내 낸다 (Emulation.addScreen — 진짜 모니터 정보와 같은 길: getScreenDetails · 창 옮기기 · 전체 화면 화면 고르기).
//   node tools/web/fullscreen-e2e.js [--base http://127.0.0.1:37611] [--out tmp/fullscreen-e2e]
// --base 가 없으면 dist-web 을 직접 띄운다 (bash tools/web/build.sh 뒤). 견본 교회 자료만 (내 PC 시험 모드).
// 경우: A 창 관리 + 자동 전체 화면 허용 → 한 번 눌러 둘째 모니터 전체 화면 / B 창 관리만 → 둘째 모니터에 창 + 큰 단추 · 조작 화면의 [전체 화면] ·
//       이미 열린 창은 새로 열지 않음 · Esc 뒤 [전체 화면] 다시 / C 창 관리 거절 → 이 화면에 창 + 안내 / D 모니터 하나 → 새 창 (옮기지 않음)
const { spawn } = require('child_process');
const fs = require('fs');
const path = require('path');
const WebSocket = require(path.join(__dirname, '..', '..', 'cloud', 'node_modules', 'ws'));
const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const out = path.resolve(arg('--out', path.join(__dirname, '..', '..', 'tmp', 'fullscreen-e2e')));
fs.mkdirSync(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, detail) => { results.push({ name, ok: !!ok, detail }); console.error((ok ? 'OK  ' : 'FAIL') + ' ' + name + (detail !== undefined ? ' → ' + JSON.stringify(detail).slice(0, 300) : '')); };
const EXE = 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe';

async function server() {
  if (arg('--base')) return { base: arg('--base'), stop: () => {} };
  const port = 37611 + Math.floor(Math.random() * 50);
  const p = spawn(process.execPath, [path.join(__dirname, 'serve.js'), path.join(__dirname, '..', '..', 'dist-web'), String(port)], { stdio: 'ignore' });
  await sleep(700);
  return { base: `http://127.0.0.1:${port}`, stop: () => p.kill() };
}

async function cdp(url) {
  const s = new WebSocket(url);
  await new Promise((r) => s.once('open', r));
  let id = 0;
  const wait = new Map();
  s.on('message', (d) => { const m = JSON.parse(d); if (m.id && wait.has(m.id)) { wait.get(m.id)(m); wait.delete(m.id); } });
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; wait.set(i, r); s.send(JSON.stringify({ id: i, method, params })); });
  const ev = async (e, gesture) => { const r = await send('Runtime.evaluate', { expression: e, awaitPromise: true, returnByValue: true, userGesture: !!gesture }); return r.result && r.result.result ? r.result.result.value : undefined; };
  return { s, send, ev, close: () => s.close() };
}

/** 브라우저 하나 (경우마다 새 프로필) */
async function browser(base, { perms = [], deny = [], screens = 2 } = {}) {
  const port = 9400 + Math.floor(Math.random() * 400);
  const prof = path.join(out, 'prof-' + Date.now() + '-' + Math.floor(Math.random() * 1e6));
  const proc = spawn(EXE, [`--remote-debugging-port=${port}`, `--user-data-dir=${prof}`, '--headless=new', '--no-first-run', '--force-device-scale-factor=1', '--window-size=1600,960',
    '--disable-features=CalculateNativeWinOcclusion', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling', 'about:blank'], { stdio: 'ignore' });
  const http = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) { try { if ((await fetch(http + '/json/version')).ok) break; } catch {} await sleep(150); }
  const B = await cdp((await (await fetch(http + '/json/version')).json()).webSocketDebuggerUrl);
  const tab = (await (await fetch(http + '/json/list')).json()).find((t) => t.type === 'page');
  const P = await cdp(tab.webSocketDebuggerUrl);
  await P.send('Page.enable'); await P.send('Runtime.enable');
  // 모니터: 주 모니터(1600×960, 조작 화면) + 둘째(예배당, 1920×1080)
  await P.send('Emulation.updateScreen', { screenId: (await P.send('Emulation.getScreenInfos')).result.screenInfos[0].id, width: 1600, height: 960, left: 0, top: 0, workAreaInsets: {} }).catch(() => {});
  if (screens > 1) await P.send('Emulation.addScreen', { left: 1600, top: 0, width: 1920, height: 1080, label: '예배당 프로젝터 (흉내)', isInternal: false });
  if (perms.length) await B.send('Browser.grantPermissions', { origin: base, permissions: perms });
  for (const name of deny) await B.send('Browser.setPermission', { origin: base, permission: { name }, setting: 'denied' });
  await P.send('Page.navigate', { url: base + '/?debug=1' });
  let ready = false;
  for (let i = 0; i < 150 && !ready; i++) { await sleep(200); ready = await P.ev('!!(window.wpTimes && window.wpTimes.painted && window.wpDebug && window.wpOut)').catch(() => false); }
  const dbg = async () => { try { return JSON.parse(await P.ev('window.wpDebug()')); } catch { return null; } };
  const outputTarget = async () => (await (await fetch(http + '/json/list')).json()).find((t) => t.type === 'page' && /\/outputs\/main/.test(t.url));
  const pages = async () => (await (await fetch(http + '/json/list')).json()).filter((t) => t.type === 'page').length;
  // 단축키 Ctrl+Shift+F = 예배당 화면 켜기 (사람이 누른 것과 같은 사용자 동작)
  const toggle = async () => {
    await P.send('Page.bringToFront');
    for (const type of ['rawKeyDown', 'keyUp']) await P.send('Input.dispatchKeyEvent', { type, key: 'F', code: 'KeyF', windowsVirtualKeyCode: 70, modifiers: 2 | 8 });
  };
  const popup = async () => {
    let t = null;
    for (let i = 0; i < 40 && !t; i++) { t = await outputTarget(); if (!t) await sleep(150); }
    if (!t) return null;
    const c = await cdp(t.webSocketDebuggerUrl);
    await c.send('Runtime.enable');
    for (let i = 0; i < 40; i++) { if (await c.ev('typeof window.wpFsDebug === "function"').catch(() => false)) break; await sleep(150); }
    c.state = async () => { try { return JSON.parse(await c.ev('JSON.stringify({ d: JSON.parse(window.wpFsDebug()), x: screenX, y: screenY, w: outerWidth, h: outerHeight, fsEl: !!document.fullscreenElement, slide: !!document.querySelector("#screen *"), mark: window.__mark || 0 })')); } catch (e) { return { err: String(e.message || e) }; } };
    return c;
  };
  return { B, P, dbg, toggle, popup, pages, shot: async (c, name) => { const r = await c.send('Page.captureScreenshot', { format: 'png' }); if (r.result) fs.writeFileSync(path.join(out, name + '.png'), Buffer.from(r.result.data, 'base64')); }, close: async () => { try { await B.send('Browser.close'); } catch {} proc.kill(); await sleep(300); try { fs.rmSync(prof, { recursive: true, force: true }); } catch {} } };
}

async function waitFor(fn, ms = 6000) { const t0 = Date.now(); let v; while (Date.now() - t0 < ms) { v = await fn(); if (v) return v; await sleep(200); } return v; }

(async () => {
  const srv = await server();
  const base = srv.base;
  try {
    // A. 창 관리 + 자동 전체 화면 허용 → 한 번 눌러 둘째 모니터에 바로 전체 화면
    {
      const b = await browser(base, { perms: ['windowManagement', 'automaticFullscreen'] });
      const d0 = await waitFor(async () => { const d = await b.dbg(); return d && d.out && d.out.monitors.length === 2 ? d : null; });
      check('A 모니터 목록: 이름 · 크기 (창 관리 권한)', d0 && d0.out.monitors.some((m) => /예배당 프로젝터/.test(m.name) && m.w === 1920), d0 && d0.out.monitors);
      check('A 기본 모니터 = 주 모니터가 아닌 것', d0 && d0.out.monitors[d0.out.chosen] && !d0.out.monitors[d0.out.chosen].primary, d0 && d0.out.chosen);
      await b.toggle();
      const c = await b.popup();
      const st = c && await waitFor(async () => { const s = await c.state(); return s.fsEl ? s : null; });
      check('A 한 번 눌러 → 둘째 모니터(1600~)에 전체 화면', st && st.fsEl && st.x >= 1600 && st.w === 1920, st || (c && await c.state()));
      check('A 단추 없음 (전체 화면이라)', st && st.d.button === '', st && st.d.button);
      const d1 = await waitFor(async () => { const d = await b.dbg(); return d && d.out.fs === true ? d : null; });
      check('A 조작 화면이 전체 화면을 앎', d1 && d1.out.open && d1.out.fs === true, d1 && d1.out);
      if (c) await b.shot(c, 'A-output-fullscreen');
      await b.close();
    }
    // B. 창 관리만 (자동 전체 화면 없음) → 둘째 모니터에 창 + 큰 단추, 조작 화면 [전체 화면] = 한 번, 이미 열린 창 다시 쓰기, Esc 뒤 다시
    {
      const b = await browser(base, { perms: ['windowManagement'] });
      await waitFor(async () => { const d = await b.dbg(); return d && d.out && d.out.monitors.length === 2; });
      // 송출 하나 (화면이 끊기지 않는지 보려고)
      await b.P.ev("window.wpOpenCue && 1");
      await b.toggle();
      const c = await b.popup();
      const s1 = c && await waitFor(async () => { const s = await c.state(); return s.d && s.d.shown ? s : null; });
      check('B 둘째 모니터에 창 (모니터 크기)', s1 && s1.x >= 1600 && s1.w >= 1900 && !s1.fsEl, s1);
      check('B 출력 창 가운데 큰 [전체 화면] 단추', s1 && s1.d.button === 'on big', s1 && s1.d);
      if (c) await b.shot(c, 'B-output-button');
      const tz = await waitFor(async () => { const d = await b.dbg(); return d && d.toast && d.toast.act === 'output-fs' ? d.toast : null; }, 4000);
      check('B 조작 화면 알림에 [전체 화면]', tz && /전체 화면/.test(tz.text), tz);
      await b.shot(b.P, 'B-control-toast');
      await c.ev('window.__mark = 7; 1');
      // 조작 화면의 [전체 화면] (사용자 동작) → 넘겨줌 → 둘째 모니터에 전체 화면
      const del = await b.P.ev('window.wpOutFs()', true);
      const s2 = await waitFor(async () => { const s = await c.state(); return s.fsEl ? s : null; });
      check('B 조작 화면 [전체 화면] 한 번 → 둘째 모니터 전체 화면 (누름 넘겨주기)', del === true && s2 && s2.x >= 1600 && s2.d.button === '', { del, s2 });
      // Esc 로 나옴 → 창은 그대로, 조작 화면 알림에 [전체 화면] 다시
      await c.ev('document.exitFullscreen().then(() => 1)');
      const s3 = await waitFor(async () => { const s = await c.state(); return !s.fsEl ? s : null; });
      const t3 = await waitFor(async () => { const d = await b.dbg(); return d && d.out.fs === false && d.toast && /나왔습니다/.test(d.toast.text || '') ? d : null; });
      check('B Esc 뒤 창은 그대로 · 단추 숨김 · 조작 화면에 [전체 화면] 다시', s3 && s3.mark === 7 && s3.d.button === '' && t3 && t3.toast.act === 'output-fs', { s3, toast: t3 && t3.toast });
      // 이미 열린 창이 있으면 새로 열지 않고 그 창을 전체 화면으로 (다시 읽지 않음 → 화면이 끊기지 않음)
      const n0 = await b.pages();
      const err = await b.P.ev('window.wpOutOpen()', true);
      const s4 = await waitFor(async () => { const s = await c.state(); return s.fsEl ? s : null; });
      check('B 다시 열기 = 같은 창 그대로(새 창 없음 · 다시 읽지 않음) + 전체 화면', err === '' && (await b.pages()) === n0 && s4 && s4.mark === 7 && s4.x >= 1600, { err, pages: n0, s4 });
      // 출력 창 안의 큰 단추를 사람이 누르는 길
      await c.ev('document.exitFullscreen().then(() => 1)');
      await waitFor(async () => !(await c.state()).fsEl);
      await c.ev("document.getElementById('wp-fs').className = 'on big'; 1");
      const box = JSON.parse(await c.ev("JSON.stringify(document.querySelector('#wp-fs button').getBoundingClientRect())"));
      for (const type of ['mousePressed', 'mouseReleased']) await c.send('Input.dispatchMouseEvent', { type, x: box.x + box.width / 2, y: box.y + box.height / 2, button: 'left', clickCount: 1 });
      const s5 = await waitFor(async () => { const s = await c.state(); return s.fsEl ? s : null; });
      check('B 출력 창의 큰 단추 한 번 → 그 모니터 전체 화면', s5 && s5.x >= 1600 && s5.d.button === '', s5);
      await b.close();
    }
    // C. 창 관리를 거절 → 이 화면에 새 창 + 안내 한 줄 (지금처럼)
    {
      const b = await browser(base, { deny: ['window-management'] });
      const d0 = await waitFor(async () => { const d = await b.dbg(); return d && d.out ? d : null; });
      await b.toggle();
      const c = await b.popup();
      const s = c && await waitFor(async () => { const x = await c.state(); return x.d && x.d.shown ? x : null; });
      const t = await waitFor(async () => { const d = await b.dbg(); return d && d.toast && /창 관리|전체 화면/.test(d.toast.text || '') ? d.toast : null; });
      check('C 거절: 새 창은 열림 (이 화면) + 안내', s && s.x < 1600 && t, { monitors: d0 && d0.out.monitors.map((m) => m.name), s, t });
      await b.close();
    }
    // D. 모니터 하나 → 새 창 (옮기지 않음) + 큰 단추
    {
      const b = await browser(base, { perms: ['windowManagement'], screens: 1 });
      const d0 = await waitFor(async () => { const d = await b.dbg(); return d && d.out && d.out.monitors.length >= 1 ? d : null; });
      await b.toggle();
      const c = await b.popup();
      const s = c && await waitFor(async () => { const x = await c.state(); return x.d && x.d.shown ? x : null; });
      const t = await waitFor(async () => { const d = await b.dbg(); return d && d.toast && /모니터가 하나/.test(d.toast.text || '') ? d.toast : null; });
      check('D 모니터 하나: 새 창(옮기지 않음) + 큰 단추 + 안내', d0 && d0.out.monitors.length === 1 && s && s.d.button === 'on big' && s.d.want === '' && t, { monitors: d0 && d0.out.monitors, s, t });
      await b.close();
    }
  } finally {
    srv.stop();
  }
  const pass = results.filter((r) => r.ok).length;
  console.error(`${pass}/${results.length} 통과`);
  fs.writeFileSync(path.join(out, 'result.json'), JSON.stringify(results, null, 1));
  process.exit(pass === results.length ? 0 : 1);
})();
