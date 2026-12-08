// 실제 설치판 exe ↔ 로컬 웹판: 웹 계정으로 로그인 · 교회 중계 큐 따라가기 · 보안 (docs/web/desktop-login.md)
//   node scripts/desktop-login-e2e.mjs --exe ..\target\debug\wp-app.exe [--out artifacts\desktop-login-e2e]
// 1) 빈 포트에 wrangler dev + 가짜 구글 (진짜 구글 · 원격 D1 은 부르지 않음)
// 2) 사람 계정(구글로 들어온 편집자)과 견본 큐시트 · 곡을 만들고, 웹판 중계 큐에 건다
// 3) 격리한 자료 폴더로 설치판을 띄움 (--webacct-login · 브라우저 안 열기 WP_NO_BROWSER · 창은 화면 밖)
//    → 머리 없는(headless) 엣지로 승인 화면에서 구글 로그인 · '이 PC 연결 허용' → 루프백으로 설치판이 열쇠를 받음
// 4) 설치판이 송출하는 곡 · 부분을 웹판 중계 큐가 따라감 · 외부 단추로 다음 슬라이드 → 후렴 칸
// 5) 열쇠는 Windows 자격 증명에만 (자료 폴더 · 로그에 'wpd1_' 없음) · 주인이 PC 를 끊으면 더 따라가지 않음 · 남의 교회 거절
// 6) 화면 그림: 승인 · 끝 화면, 설치판 설정 탭(로그인 전 · 중 · 후), 주인 화면 PC 목록, 중계 큐 걸기 · 보기 · 진행자
// 사관님 Edge · Chrome 창은 띄우지 않는다(모두 --headless). 설치판 창은 확인 뒤 바로 닫는다.
import { spawn, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { CLIENT_ID, CLIENT_SECRET, startFakeGoogle } from '../test/fake-google/server.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
const repo = join(cloud, '..');
const require = createRequire(import.meta.url);
const cdp = require(join(repo, 'tools', 'flow-compare', 'cdp.js'));
const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
const exe = resolve(opt('--exe', join(repo, 'target', 'debug', 'wp-app.exe')));
const out = resolve(opt('--out', join(cloud, 'artifacts', 'desktop-login-e2e')));
const wrangler = join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js');
process.env.WRANGLER_SEND_METRICS = 'false';
const sleep = ms => new Promise(r => setTimeout(r, ms));
const freePort = () => new Promise(res => { const s = createServer(); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); }); });
const log = (...a) => console.log('·', ...a);
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(ok ? '  ✔' : '  ✖', name, detail); };
const kill = p => { if (!p || p.exitCode !== null) return; try { execFileSync('taskkill', ['/pid', String(p.pid), '/t', '/f'], { stdio: 'ignore' }); } catch { /* 이미 꺼짐 */ } };
const waitFor = async (fn, ms = 20000, step = 250) => { for (let t0 = Date.now(); Date.now() - t0 < ms; await sleep(step)) { try { const v = await fn(); if (v) return v; } catch { /* 아직 */ } } return null; };
/** 설치판 keystore::target_for 와 같은 셈 */
const targetFor = dir => `WorshipPresenter/web-account/${createHash('sha256').update(`wp-webacct\u0000${dir}`).digest('hex').slice(0, 12)}`;
const credExists = t => { try { return execFileSync('cmdkey', [`/list:${t}`], { encoding: 'utf8' }).includes(t); } catch { return false; } };
function grepTree(dir, needle) {
  const hits = [];
  for (const f of readdirSync(dir)) {
    const p = join(dir, f);
    const st = statSync(p);
    if (st.isDirectory()) hits.push(...grepTree(p, needle));
    else if (st.size < 50 * 1024 * 1024 && readFileSync(p).includes(needle)) hits.push(p);
  }
  return hits;
}

async function main() {
  if (!existsSync(exe)) throw new Error(`설치판 실행 파일이 없습니다: ${exe}`);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(join(out, 'shots'), { recursive: true });
  if (!existsSync(join(cloud, '.secrets', 'sample.json'))) execFileSync(process.execPath, [join(cloud, 'scripts', 'seed.mjs')], { cwd: cloud, stdio: 'inherit' });
  execFileSync(process.execPath, [join(cloud, 'scripts', 'assets.mjs')], { cwd: cloud, stdio: 'ignore' });
  execFileSync(process.execPath, [wrangler, 'd1', 'migrations', 'apply', 'worshippresenter-web', '--local'], { cwd: cloud, stdio: 'ignore' });
  execFileSync(process.execPath, [wrangler, 'd1', 'execute', 'worshippresenter-web', '--local', '--command', 'DELETE FROM auth_failures; DELETE FROM members'], { cwd: cloud, stdio: 'ignore' });
  const S = JSON.parse(readFileSync(join(cloud, '.secrets', 'sample.json'), 'utf8'));
  const CH = S.church;
  const fake = await startFakeGoogle();
  const port = await freePort();
  const base = `http://127.0.0.1:${port}`;
  const dev = spawn(process.execPath, [wrangler, 'dev', '--var', 'AUTH_MODE:legacy', '--ip', '127.0.0.1', '--port', String(port), '--inspector-port', String(await freePort()), '--local', '--show-interactive-dev-session=false',
    '--var', `GOOGLE_FAKE:${fake.url}`, '--var', `GOOGLE_CLIENT_ID:${CLIENT_ID}`, '--var', `GOOGLE_CLIENT_SECRET:${CLIENT_SECRET}`], { cwd: cloud, stdio: 'ignore' });
  let app = null, browser = null;
  const data = join(out, 'data');
  try {
    if (!(await waitFor(async () => (await fetch(base + '/health')).ok, 90000, 300))) throw new Error('wrangler dev 가 뜨지 않음');
    log(`웹판 ${base}`);
    const J = async (path, { method = 'GET', cookie = '', body, headers = {} } = {}) => {
      const r = await fetch(base + path, { method, redirect: 'manual', headers: { ...(cookie ? { cookie } : {}), ...(body ? { 'content-type': 'application/json', origin: base, 'x-worshipcue': '1' } : {}), ...headers }, body: body ? JSON.stringify(body) : undefined });
      return { status: r.status, headers: r.headers, json: await r.json().catch(() => null) };
    };
    const cookieOf = h => h.getSetCookie().map(c => c.split(';')[0]).filter(c => !c.endsWith('=')).join('; ');
    const owner = cookieOf((await J('/auth/login', { method: 'POST', body: { church: CH, secret: S.credentials.owner.secret } })).headers);
    const run = Date.now().toString(36);
    const alice = `dl-alice-${run}@example.com`;
    check('주인이 편집자(구글 이메일) 초대', (await J('/api/v1/invites', { method: 'POST', cookie: owner, body: { email: alice, role: 'editor' } })).status === 201);
    // 견본 큐시트 · 곡 (웹판 문서, 지어낸 가사)
    const songId = `e2e-song-${run}`, cueId = `e2e-cue-${run}`;
    const song = { id: songId, title: '견본 찬양 하나', key: 'G', lyrics: '[1절]\n아침 햇살처럼 오시는 주님\n\n[후렴]\n주 이름 높이며 노래해\n\n[2절]\n저녁 노을처럼 감싸시는 주님', order: '1절 후렴 2절 후렴' };
    const items = [{ id: 'i1', type: 'title', title: '예배로 부름', text: '예배로 부름' }, { id: 'i2', type: 'song', title: '견본 찬양 하나', songId, lyrics: song.lyrics, order: song.order, note: '시작 건반' }, { id: 'i3', type: 'notice', title: '광고', text: '견본 광고' }];
    check('웹판 곡 · 큐시트 문서', (await J(`/api/v1/documents/song/${songId}`, { method: 'PUT', cookie: owner, body: song })).status === 201 && (await J(`/api/v1/documents/cue/${cueId}`, { method: 'PUT', cookie: owner, body: { id: cueId, name: `견본 주일 예배 ${run}`, serviceDate: '2099-01-03', startTime: '11:00', items } })).status === 201);
    const hang = await J(`/c/${CH}/cue/api/setup`, { method: 'POST', cookie: owner, body: { cue: cueId } });
    check('웹판 중계 큐에 큐시트를 걸고 엶', hang.json?.open === true);

    // 설치판 자료 폴더 (격리) — 빈 bible.db · 1.x 자료 없는 빈 폴더
    const legacy = join(out, 'empty-legacy');
    mkdirSync(data, { recursive: true });
    mkdirSync(legacy, { recursive: true });
    writeFileSync(join(data, 'bible.db'), '');
    const localPort = await freePort();
    const triggerKey = `e2etrig${run}`;
    writeFileSync(join(data, 'settings.json'), JSON.stringify({
      port: localPort, uiLang: 'ko', autoUpdate: false, telemetry: false, globalShortcuts: false, triggerKey,
      remote: { enabled: false }, lanOutput: { enabled: false }, webEditor: { enabled: false }, output: { autoOnSend: false }, syncDir: '',
      webAccount: { url: base }, cueLink: { enabled: false, url: '', token: '', church: true },
    }, null, 2));
    const cueFile = join(out, 'cue.json');
    writeFileSync(cueFile, JSON.stringify({ name: `견본 주일 예배 ${run}`, serviceDate: '2099-01-03', items: items.map(({ id, ...x }) => x) }));
    const env = { ...process.env, WP_LEGACY_DATA: legacy, BIBLECAST_DATA: legacy, WP_NO_BROWSER: '1', WP_SHOT_OFFSCREEN: '1' };
    const shotApp = async (name, dir, extra = [], envx = {}) => {
      const f = join(out, 'shots', name);
      const p = spawn(exe, ['--data', dir, '--win', '1600x960', '--settings-cat', 'account', '--shot', f, ...extra], { cwd: repo, env: { ...env, ...envx }, stdio: 'ignore' });
      await waitFor(() => p.exitCode !== null, 60000, 300);
      kill(p);
      return existsSync(f);
    };

    // 설치판 화면 그림: 로그인 전 (따로 빈 자료 폴더)
    const d0 = join(out, 'data-before');
    mkdirSync(d0, { recursive: true });
    writeFileSync(join(d0, 'bible.db'), '');
    writeFileSync(join(d0, 'settings.json'), JSON.stringify({ port: await freePort(), autoUpdate: false, telemetry: false, globalShortcuts: false, remote: { enabled: false }, webAccount: { url: base } }));
    check('설치판 설정 [웹 계정 · 클라우드] 로그인 전 그림', await shotApp('installer-1a-before.png', d0));
    // 로그인 중 (6자리 코드) — 같은 빈 폴더, 켜자마자 로그인 시작 (요청은 5분 뒤 저절로 끝남)
    check('설치판 로그인 중 그림 (확인 코드)', await shotApp('installer-1b-waiting.png', d0, ['--webacct-login']));

    // 실제 로그인 · 따라가기
    const statusFile = join(out, 'webacct-status.json');
    app = spawn(exe, ['--data', data, '--win', '1600x960', '--search', 'x', '--import-cue', cueFile, '--item', '1', '--send', '--webacct-login'], { cwd: repo, env: { ...env, WP_WEBACCT_STATUS: statusFile }, stdio: 'ignore' });
    const waiting = await waitFor(() => { const s = JSON.parse(readFileSync(statusFile, 'utf8')); return s.phase === 'waiting' && s; }, 30000);
    check('설치판이 로그인 요청을 만들고 확인 코드를 보임', waiting && /^\d{6}$/.test(waiting.code), waiting?.code);
    check('승인 화면 주소는 웹판 아래', waiting?.url?.startsWith(`${base}/auth/desktop/approve?r=`));
    browser = await cdp.launch(join(out, 'edge-profile'));
    // 브라우저에서 구글(가짜)로 로그인 → 승인 화면으로 돌아옴
    const next = new URL(waiting.url).pathname + new URL(waiting.url).search;
    const page = await browser.open(`${base}/auth/google/start?mode=login&hint=${encodeURIComponent(alice)}&next=${encodeURIComponent(next)}`, 520, 900);
    check('구글 로그인 뒤 승인 화면', await page.waitFor(`location.pathname === '/auth/desktop/approve' && !document.getElementById('dk-approve').hidden`, 20000));
    const shownCode = await page.eval(`document.getElementById('dk-code').textContent.replace(/\\D/g, '')`);
    check('승인 화면의 확인 코드 = 설치판의 확인 코드', shownCode === waiting.code, shownCode);
    await page.shot(join(out, 'shots', 'web-2a-approve.png'));
    await page.eval(`document.getElementById('dk-name').value = '예배당 메인 PC (시험)'; document.getElementById('dk-allow').click(); true`);
    check('허용 → 루프백 → 설치판이 받고 끝 화면으로', await page.waitFor(`location.pathname === '/auth/desktop/done' && !document.getElementById('dk-done').hidden`, 20000));
    await page.settle(1500);
    await page.shot(join(out, 'shots', 'web-2b-done.png'));
    const done = await waitFor(() => { const s = JSON.parse(readFileSync(statusFile, 'utf8')); return s.phase === 'done' && s; }, 15000);
    check('설치판 로그인 끝', !!done);
    const settings = await waitFor(() => { const s = JSON.parse(readFileSync(join(data, 'settings.json'), 'utf8')); return s.webAccount?.keyId && s; }, 10000);
    check('설정에는 열쇠 번호 · 계정 · 교회만', settings && settings.webAccount.churches?.some(c => c.id === CH && c.role === 'editor') && settings.webAccount.pc === '예배당 메인 PC (시험)', JSON.stringify(settings?.webAccount?.churches));
    const target = targetFor(data);
    check('PC 열쇠는 Windows 자격 증명에', credExists(target), target);
    check('자료 폴더 어디에도 열쇠 원문(wpd1_)이 없음', grepTree(data, 'wpd1_').length === 0, grepTree(data, 'wpd1_').join(', '));

    // 따라가기: 로그인 끝나면 지금 송출 중인 곡(1절)을 바로 보냄
    const st = async () => (await J(`/c/${CH}/cue/api/state`)).json;
    const at = await waitFor(async () => { const s = await st(); return s.pos?.s === 1 && s.pos.by === 'auto' && s; }, 15000);
    check('로그인하자마자 웹판 중계 큐가 송출 중인 곡으로', !!at, at && `s=${at.pos.s} x=${at.pos.x}`);
    const trig = a => fetch(`http://127.0.0.1:${localPort}/api/trigger/${a}?key=${triggerKey}`).then(r => r.status);
    await trig('next');
    const at2 = await waitFor(async () => { const s = await st(); return s.pos?.s === 1 && s.pos.x === 1 && s; }, 10000);
    check('설치판에서 다음 슬라이드 → 중계 큐가 후렴 칸으로', !!at2, at2 && `x=${at2.pos.x} ${at2.meeting?.songs?.[1]?.sections?.[at2.pos.x]?.label}`);
    const list = (await J('/api/v1/desktops', { cookie: owner })).json?.desktops || [];
    const mine = list.find(x => x.name === '예배당 메인 PC (시험)');
    check('주인 화면에 이 PC (사용 기능: 중계 큐)', mine && mine.uses.includes('cue'), mine && mine.uses.join(','));

    // 화면 그림: 설치판 설정 탭 (로그인 후) — 실행 중인 설치판을 끄고 같은 자료 폴더로 한 장
    kill(app); app = null;
    await sleep(800);
    check('설치판 설정 [웹 계정 · 클라우드] 로그인 후 그림', await shotApp('installer-1c-logged-in.png', data));
    // 웹판 화면 그림: 중계 큐 걸기(편집자) · 보기(휴대폰) · 진행자(휴대폰)
    const setup = await browser.open(`${base}/c/${CH}/cue/setup`, 1100, 1000);
    await setup.waitFor(`document.getElementById('url-view').textContent.length > 0`, 10000);
    await setup.settle(1500);
    await setup.shot(join(out, 'shots', 'web-4a-cue-setup.png'));
    const view = await browser.open(`${base}/c/${CH}/cue`, 390, 844);
    check('보기 화면(로그인 없이도 됨)이 지금 칸을 보임', await view.waitFor(`!document.getElementById('main').hidden && document.querySelector('.sec.big .slabel')?.textContent === 'C'`, 10000));
    await view.shot(join(out, 'shots', 'web-4b-cue-view.png'));
    const ctl = await browser.open(`${base}/c/${CH}/cue/control`, 390, 844);
    check('진행자 화면 (편집자 계정이라 PIN 없이)', await ctl.waitFor(`!document.getElementById('app').hidden && /따라감/.test(document.getElementById('flast').textContent)`, 10000));
    await ctl.shot(join(out, 'shots', 'web-4c-cue-control.png'));

    // 보안: 주인이 이 PC 를 끊으면 더 따라가지 않음
    check('주인이 PC 끊기', (await J(`/api/v1/desktops/${mine.id}`, { method: 'DELETE', cookie: owner, body: {} })).status === 200);
    app = spawn(exe, ['--data', data, '--win', '1600x960', '--search', 'x', '--import-cue', cueFile, '--item', '1', '--send'], { cwd: repo, env, stdio: 'ignore' });
    await sleep(6000);
    await trig('next');
    await sleep(2500);
    const after = await st();
    check('끊은 PC 의 신호는 웹판이 받지 않음 (자리 그대로)', after.pos?.x === 1 && after.pos?.rev === at2.pos.rev, `x=${after.pos?.x} rev=${after.pos?.rev}/${at2.pos.rev}`);
    // 주인 화면 그림 (주인 열쇠로 다시 로그인한 브라우저)
    const own = await browser.open(`${base}/login`, 1200, 1100);
    await own.waitFor(`document.readyState === 'complete'`, 5000);
    await own.eval(`fetch('/auth/login', { method: 'POST', headers: { 'content-type': 'application/json', 'x-worshipcue': '1' }, body: JSON.stringify({ church: ${JSON.stringify(CH)}, secret: ${JSON.stringify(S.credentials.owner.secret)} }) }).then(r => r.status)`);
    await own.eval(`location.href = '/owner'; true`);
    await own.waitFor(`document.getElementById('pc-list') && !/불러오는 중/.test(document.getElementById('pc-list').textContent)`, 10000);
    await own.eval(`document.getElementById('pc-list').scrollIntoView(); true`);
    await own.settle(1000);
    await own.shot(join(out, 'shots', 'web-3-owner-pcs.png'));
    kill(app); app = null;
    // 열쇠는 계정 단위(Q1): 주인 '끊기' 는 이 교회만 막는다 → 설치판은 로그인한 채 이 교회를 '주인이 끊음' 으로 보이고 보내지 않음
    check('끊긴 교회는 설치판에 "주인이 끊음" 으로 (계정 열쇠는 그대로)', await shotApp('installer-1d-church-blocked.png', data) && JSON.parse(readFileSync(join(data, 'settings.json'), 'utf8')).webAccount?.churches?.find(c => c.id === CH)?.blocked === true && credExists(target));
  } finally {
    kill(app);
    browser?.close();
    kill(dev);
    await fake.close();
    try { execFileSync('cmdkey', [`/delete:${targetFor(data)}`], { stdio: 'ignore' }); } catch { /* 없음 */ }
  }
  writeFileSync(join(out, 'results.json'), JSON.stringify(results, null, 2));
  const bad = results.filter(r => !r.ok);
  console.log(`\n${results.length - bad.length}/${results.length} 통과 · 그림 ${join(out, 'shots')}`);
  process.exit(bad.length ? 1 : 0);
}
main().catch(e => { console.error(e); process.exit(1); });
