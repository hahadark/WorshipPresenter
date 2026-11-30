// [웹판] 성경 적재(crates/wp-app/src/web/bible.rs)가 넣기 실패 · 끊김 · 순단에도 이 PC 의 정상 보관본(IndexedDB)을 덮지 않는지.
// 2026-11-30 점검 V7 · 01r-F1 · F3 (web-api-qa/qa-2026-11-30 의 bible-partial-upload-probe · bible-cache-probe 틀을 따름).
//   bash tools/web/build.sh   →   node tools/web/bible-load-e2e.mjs [dist-web]
// - 실제 wasm(dist-web) + 합성 HTTP API(번역본 A · B, 각 2절). 서비스 워커 · Cloudflare · D1 · 실제 업로드를 쓰지 않는다.
// - 브라우저는 화면 없는 Edge(--headless=new) 를 임시 프로필로 띄운다 (사관님 Edge 창 · 프로필은 건드리지 않음).
import { createServer } from 'node:http';
import { createServer as netServer } from 'node:net';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, existsSync, statSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve, sep, extname, join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const { default: WebSocket } = await import(pathToFileURL(join(root, 'cloud', 'node_modules', 'ws', 'wrapper.mjs')).href);
const dist = resolve(process.argv[2] || join(root, 'dist-web'));
if (!existsSync(join(dist, 'index.html'))) { console.error(`${dist} 에 index.html 이 없습니다 — bash tools/web/build.sh`); process.exit(2); }
const EDGE = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].find(existsSync);
const profiles = mkdtempSync(join(tmpdir(), 'wp-bible-load-'));

const mode = { stampA: 1, failA: false, offlineApi: false, emptyA: false };
const requests = [];
const versions = () => [
  { id: 'SYN_A', name: '합성 A', language: 'ko', verses: mode.emptyA ? 0 : 2, importedAt: mode.emptyA ? 3 : mode.stampA, default: true },
  { id: 'SYN_B', name: '합성 B', language: 'ko', verses: 2, importedAt: 1, default: false },
];
const mime = { '.js': 'application/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json', '.ttf': 'font/ttf', '.woff2': 'font/woff2', '.html': 'text/html' };
const server = createServer((req, res) => {
  const u = new URL(req.url, 'http://127.0.0.1'); const p = u.pathname;
  const reply = (status, value) => { requests.push({ path: p, query: u.search, status }); res.statusCode = status; res.setHeader('content-type', 'application/json'); res.setHeader('cache-control', 'no-store'); res.end(JSON.stringify(value)); };
  if (p.startsWith('/api/')) {
    if (mode.offlineApi) return reply(503, { ok: false, error: '합성 API 연결 끊김' });
    if (p === '/api/v1/bible/versions') return reply(200, { ok: true, versions: versions() });
    if (p === '/api/v1/control/bible/book') {
      const v = u.searchParams.get('version'), b = Number(u.searchParams.get('book'));
      if (v === 'SYN_A' && b === 19 && mode.failA) return reply(503, { ok: false, error: '합성 책 요청 순단' });
      if (v === 'SYN_A' && mode.emptyA) return reply(404, { ok: false, error: '합성: 넣기가 멈춰 이 책 없음' });
      if ([1, 43].includes(b)) return reply(200, { ok: true, version: v, book: b, verses: [[1, 1, `합성 ${v} ${b}권 본문 판${v === 'SYN_A' ? mode.stampA : 1}`]], headings: [] });
      return reply(404, { ok: false, error: '합성 자료에 없는 책' });
    }
    if (p === '/api/v1/sync') return reply(200, { ok: true, head: 1, changes: [], next: 1, more: false, reset: false, results: [] });
    if (p === '/api/v1/documents') return reply(200, { ok: true, documents: [], next: null });
    return reply(200, { ok: true, documents: [], versions: [], head: 1 });
  }
  if (p === '/control/' || p === '/') {
    const html = readFileSync(dist + '/index.html', 'utf8').replace('<head>', '<head><script>window.WP_CLOUD={church:"qa-synthetic",role:"owner",authed:true,demo:false};</script>');
    res.setHeader('content-type', 'text/html'); res.end(html); return;
  }
  const rel = p.startsWith('/control/') ? p.slice('/control/'.length) : p.slice(1); const file = resolve(dist, rel);
  if (file.startsWith(dist + sep) && existsSync(file) && statSync(file).isFile()) { res.setHeader('content-type', mime[extname(file)] || 'application/octet-stream'); res.end(readFileSync(file)); return; }
  res.statusCode = 404; res.end('synthetic missing');
});
server.on('upgrade', (_req, socket) => socket.destroy());
await new Promise(r => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}`;
const sleep = ms => new Promise(r => setTimeout(r, ms));

async function open(name) {
  const port = await new Promise(r => { const s = netServer(); s.listen(0, '127.0.0.1', () => { const n = s.address().port; s.close(() => r(n)); }); });
  const child = spawn(EDGE, [`--remote-debugging-port=${port}`, `--user-data-dir=${join(profiles, name)}`, '--headless=new', '--no-first-run', '--disable-background-timer-throttling', '--window-size=1600,960', 'about:blank'], { stdio: 'ignore' });
  const kill = () => { try { execFileSync('taskkill', ['/pid', String(child.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 */ } };
  let ws, tab;
  try {
    for (let i = 0; i < 200 && !tab; i++) { try { tab = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page'); } catch { /* 아직 */ } if (!tab) await sleep(150); }
    if (!tab) throw new Error('브라우저 시작 실패');
    ws = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((r, j) => { ws.once('open', r); ws.once('error', j); });
    let id = 0; const pending = new Map();
    ws.on('message', d => { const m = JSON.parse(d); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
    const send = (method, params = {}) => new Promise((r, j) => { const n = ++id; const t = setTimeout(() => { pending.delete(n); j(new Error(method + ' timeout')); }, 20000); pending.set(n, m => { clearTimeout(t); r(m); }); ws.send(JSON.stringify({ id: n, method, params })); });
    const ev = async expression => { const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.text); return r.result?.result?.value; };
    await send('Page.enable'); await send('Runtime.enable');
    const state = async () => JSON.parse(await ev(`(async()=>{const key=Object.keys(localStorage).find(k=>k.startsWith('wpfs:')&&k.endsWith('/settings.json'));const d=window.wpDebug?JSON.parse(window.wpDebug()):null;return {versions:d?.versions||null,toast:d?.toast?.text||'',painted:!!window.wpTimes?.painted,versionId:key?JSON.parse(localStorage.getItem(key)).versionId:null,cacheA:window.wpIdb?JSON.parse(await window.wpIdb.get('bible:qa-synthetic:SYN_A')||'null'):null}})().then(JSON.stringify)`));
    const until = async (pred, ms = 30000) => { let s; const t0 = Date.now(); while (Date.now() - t0 < ms) { try { s = await state(); if (pred(s)) return s; } catch { /* 적재 중 */ } await sleep(200); } return s; };
    await send('Page.navigate', { url: base + '/control/?debug=1' });
    return { send, until, state, close() { try { ws.close(); } catch { /* */ } kill(); } };
  } catch (e) { try { ws?.close(); } catch { /* */ } kill(); throw e; }
}

const has = (s, ...ids) => ids.every(i => s?.versions?.includes(i));
const booksA = () => requests.filter(r => r.path.endsWith('/book') && r.query.includes('SYN_A')).length;
const checks = {};
const seen = {};
try {
  // 1. 보관본이 생긴 PC 에서, 넣기가 멈춘 번역본(verses 0 · 책 404)을 온라인으로 열기 → 끊긴 채 열기 → 고친 뒤 온라인
  const pc = await open('pc');
  try {
    let s = await pc.until(x => has(x, 'SYN_A', 'SYN_B') && x.cacheA?.stamp === '1:2');
    seen.baseline = s; checks.baseline = s?.cacheA?.books?.length === 2;

    mode.emptyA = true; requests.length = 0;
    await pc.send('Page.reload');
    s = await pc.until(x => x.toast.includes('옛 판'));
    await sleep(1500); s = await pc.state();
    seen.emptyUpload = { ...s, booksA: booksA() };
    checks.emptyUpload_keepsCache = s.cacheA?.stamp === '1:2' && s.cacheA?.books?.length === 2 && has(s, 'SYN_A', 'SYN_B') && booksA() === 0 && s.toast.includes('비어 있음');

    mode.emptyA = false; mode.stampA = 4; mode.offlineApi = true;
    await pc.send('Page.reload');
    s = await pc.until(x => x.toast.includes('옛 판'));
    await sleep(1500); s = await pc.state();
    seen.offline = s;
    checks.offline_usesOldCache = s.cacheA?.stamp === '1:2' && s.cacheA?.books?.length === 2 && has(s, 'SYN_A') && s.toast.includes('인터넷 연결 끊김');

    mode.offlineApi = false; requests.length = 0;
    await pc.send('Page.reload');
    s = await pc.until(x => x.cacheA?.stamp === '4:2' && has(x, 'SYN_A', 'SYN_B'));
    await sleep(1000); s = await pc.state();
    seen.recovered = { ...s, booksA: booksA() };
    checks.recovered = s.cacheA?.stamp === '4:2' && s.cacheA?.books?.length === 2 && booksA() === 66 && !s.toast.includes('옛 판');

    // 2. 보관본이 있는데 새 판을 받다가 한 책이 순단(503) → 옛 판으로, 보관본은 그대로
    mode.stampA = 5; mode.failA = true; requests.length = 0;
    await pc.send('Page.reload');
    s = await pc.until(x => x.toast.includes('옛 판'));
    await sleep(1500); s = await pc.state();
    seen.flaky = s;
    checks.flaky_usesOldCache = s.cacheA?.stamp === '4:2' && has(s, 'SYN_A', 'SYN_B') && s.toast.includes('합성 책 요청 순단');
  } finally { pc.close(); }

  // 3. 보관본 없는 새 PC 에서 A 가 순단 → A 만 빠지고 B 는 열림 (예전에는 B 까지 막힘)
  mode.stampA = 6; mode.failA = true; requests.length = 0;
  const fresh = await open('fresh');
  try {
    const s = await fresh.until(x => x.toast.includes('열지 못함'));
    await sleep(1500);
    const t = await fresh.state();
    seen.cold = t;
    checks.cold_otherVersionsStillLoad = has(t, 'SYN_B') && !has(t, 'SYN_A') && t.cacheA === null && t.toast.includes('열지 못함');
    void s;
  } finally { fresh.close(); }
} finally {
  await new Promise(r => server.close(r));
  // 화면 없는 Edge 가 꺼지는 데 몇 초 걸린다 (그동안 프로필 파일을 쥐고 있음)
  for (let i = 0; i < 30 && existsSync(profiles); i++) { try { rmSync(profiles, { recursive: true, force: true }); } catch { /* 아직 쥐고 있음 */ } if (existsSync(profiles)) await sleep(500); }
}
const ok = Object.values(checks).every(Boolean);
console.log(JSON.stringify({ ok, checks, seen: Object.fromEntries(Object.entries(seen).map(([k, v]) => [k, { versions: v?.versions, toast: v?.toast, cacheStamp: v?.cacheA?.stamp, cacheBooks: v?.cacheA?.books?.length, booksA: v?.booksA }])) }, null, 1));
process.exitCode = ok ? 0 : 1;
