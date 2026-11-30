// 화면 구성 단추 줄 (OBS 장면처럼, 2026-11-30) 점검: 실제 웹 출력(output.js)을 머리 없는 엣지로 본다.
//   node tools/scenes/e2e-bar.js --exe target\debug\wp-app.exe --out tmp\bar-e2e --fake-cam
// 앱은 화면 밖(WP_SHOT_OFFSCREEN)에서 띄우고, 이 스크립트가 띄운 PID 만 끈다. 자료는 빈 임시 폴더 (실제 자료를 복사하지 않음).
// 시험 기준:
//   ① '다음 구성에 올리기'(단추 · Ctrl+숫자 · /api/trigger/scene?stage=1)는 출력에 아무 일 없음 — 방송 화면 그대로, 카메라 영상 그대로
//   ② [전환](Shift+F9 · /api/trigger/scene-take)으로 바꾸면 카메라 칸은 같은 video 요소 그대로 옮겨 간다 (끊김 없음 · 멈춤 없음)
//   ③ 다음 순서로 넘기면 원래 구성으로 돌아오고, 그때도 같은 video 요소
//   ④ 페이지를 다시 열지 않음 (SSE)
'use strict';
const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { launch, sleep } = require('../flow-compare/cdp.js');
const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const exe = path.resolve(arg('--exe', 'target/debug/wp-app.exe'));
const out = path.resolve(arg('--out', 'tmp/bar-e2e'));
let fails = 0;
const ok = (c, m) => { console.log((c ? '통과: ' : '실패: ') + m); if (!c) { process.exitCode = 1; fails++; } };
fs.mkdirSync(out, { recursive: true });

const KEY = 'e2e-bar';
const scenes = [
  { id: 'sc-camsub', name: '카메라 + 아래 자막', layers: [{ id: 'l-cam', source: 'camera:' }, { id: 'l-live', source: 'live', tpl: 'overlay' }] },
  { id: 'sc-lyrics-cam', name: '가사 + 구석 카메라', layers: [
    { id: 'l-bg', source: 'background', tpl: 'main' },
    { id: 'l-live', source: 'live', tpl: 'main' },
    { id: 'l-cam2', source: 'camera:', rect: [0.7, 0.68, 0.27, 0.27], radius: 16 }] },
];
const cue = { name: '단추 줄 시험 (○○교회)', items: [
  { id: 'i-t', type: 'title', title: '이처럼 사랑하사', subtitle: '홍길동 목사' },
  { id: 'i-s', type: 'song', title: '주의 사랑 노래해', lyrics: '[1절]\n주의 사랑 노래해\n\n[후렴]\n할렐루야 주를 찬양' },
] };

function makeData() {
  const d = path.join(out, 'data');
  fs.rmSync(d, { recursive: true, force: true });
  fs.mkdirSync(d, { recursive: true });
  fs.writeFileSync(path.join(d, 'bible.db'), ''); // 빈 DB — 실제 1.x 자료를 복사하지 않게
  const s = { autoUpdate: false, telemetry: false, globalShortcuts: false, syncDir: '', triggerKey: KEY, previewMode: true, output: { autoOnSend: false },
    scenes, outputScenes: { overlay: 'sc-camsub' }, sceneBar: { output: 'overlay', studio: true, pin: false } };
  fs.writeFileSync(path.join(d, 'settings.json'), JSON.stringify(s, null, 2));
  const cf = path.join(out, 'cue.json');
  fs.writeFileSync(cf, JSON.stringify({ format: 'worshipcue-cues', version: 1, cues: [cue] }, null, 2));
  return { d, cf };
}

async function runApp(data, cueFile) {
  const legacy = path.join(out, 'empty-legacy');
  fs.mkdirSync(legacy, { recursive: true });
  const p = spawn(exe, ['--data', data, '--win', '1600x960', '--import-cue', cueFile, '--item', '0', '--send', '--search', ''], { env: { ...process.env, WP_LEGACY_DATA: legacy, WP_SHOT_OFFSCREEN: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
  let log = '';
  p.stdout.on('data', b => { log += b; });
  p.stderr.on('data', b => { log += b; });
  const logFile = () => { try { const d = path.join(data, 'logs'); return fs.readdirSync(d).map(f => fs.readFileSync(path.join(d, f), 'utf8')).join('\n'); } catch { return ''; } };
  for (let i = 0; i < 160; i++) {
    const m = (log + logFile()).match(/로컬 서버: http:\/\/127\.0\.0\.1:(\d+)/);
    if (m) { await sleep(4000); return { proc: p, port: m[1] }; }
    await sleep(250);
  }
  p.kill();
  throw new Error('앱 서버 주소를 찾지 못함:\n' + log.slice(-2000));
}

const INFO = `(() => { const v = document.querySelector('.wp-layer:not([data-ghost]) .wp-cam video');
  const box = v && v.closest('.wp-layer'); const r = box && box.getBoundingClientRect();
  return JSON.stringify({ scene: document.body.dataset.scene || '', same: !!(v && window.__cam === v), paused: v ? v.paused : null,
    box: r ? [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)] : null, loads: window.__loads || 0 }); })()`;
const REC = `(() => { window.__rec = []; const t0 = performance.now(); const tick = () => {
  const v = document.querySelector('.wp-layer:not([data-ghost]) .wp-cam video'); const box = v && v.closest('.wp-layer');
  if (box) { const r = box.getBoundingClientRect(); const a = box.getAnimations ? box.getAnimations().filter(x => x.playState === 'running') : [];
    window.__rec.push({ t: Math.round(performance.now() - t0), w: Math.round(r.width), anim: a.length, same: window.__cam === v, paused: v.paused, ct: v.currentTime, scene: document.body.dataset.scene }); }
  else window.__rec.push({ t: Math.round(performance.now() - t0), gone: true });
  if (performance.now() - t0 < 2500) requestAnimationFrame(tick); }; requestAnimationFrame(tick); return true; })()`;
const trig = async (base, q) => (await (await fetch(`${base}/api/trigger/${q}${q.includes('?') ? '&' : '?'}key=${KEY}`)).json());

(async () => {
  const camArgs = process.argv.includes('--fake-cam') ? ['--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream'] : ['--use-fake-ui-for-media-stream'];
  const browser = await launch(path.join(out, 'profile'), undefined, camArgs);
  const report = {};
  const { d, cf } = makeData();
  const app = await runApp(d, cf);
  try {
    const base = `http://127.0.0.1:${app.port}`;
    const obs = await browser.open(`${base}/outputs/overlay`, 1920, 1080);
    await obs.eval(`window.__loads = (window.__loads || 0) + 1, true`);
    await obs.waitFor(`!!document.querySelector('.bc-stage .bc-area')`, 20000);
    await obs.waitFor(`document.body.dataset.scene === 'sc-camsub'`, 15000);
    await obs.waitFor(`[...document.querySelectorAll('.wp-cam video')].some(v => v.readyState >= 2 && v.videoWidth > 0)`, 15000);
    await obs.eval(`(() => { const v = document.querySelector('.wp-cam video'); window.__cam = v; return true; })()`);
    const a = JSON.parse(await obs.eval(INFO));
    await obs.shot(path.join(out, '1-camsub.png'));
    ok(a.scene === 'sc-camsub' && a.box && a.box[2] >= 1900, '처음: 방송 = 카메라 + 아래 자막 (카메라 전체 ' + (a.box && a.box[2]) + 'px)');
    // ① 다음 구성에 올리기 — 출력 그대로
    await obs.eval(REC);
    const r1 = await trig(base, 'scene?output=overlay&id=sc-lyrics-cam&stage=1');
    ok(r1.ok === true, '다음 구성에 올리기 (/api/trigger/scene?stage=1): ' + JSON.stringify(r1));
    await sleep(2700);
    const rec1 = JSON.parse(await obs.eval('JSON.stringify(window.__rec || [])'));
    ok(rec1.length > 30 && rec1.every(x => !x.gone && x.same && !x.paused && x.scene === 'sc-camsub' && x.anim === 0), '올린 동안 방송 화면 그대로 (' + rec1.length + '프레임, 구성 · 카메라 · 크기 변함 없음)');
    // ② [전환]
    await obs.eval(REC);
    const r2 = await trig(base, 'scene-take?output=overlay');
    ok(r2.ok === true, '[전환] (/api/trigger/scene-take): ' + JSON.stringify(r2));
    await obs.waitFor(`document.body.dataset.scene === 'sc-lyrics-cam'`, 10000);
    await sleep(2700);
    const rec2 = JSON.parse(await obs.eval('JSON.stringify(window.__rec || [])'));
    const b = JSON.parse(await obs.eval(INFO));
    await obs.shot(path.join(out, '2-lyrics-cam.png'));
    report.take = { rec: rec2.filter((x, i) => i % 3 === 0), info: b };
    const animated = rec2.filter(x => x.anim > 0);
    ok(b.scene === 'sc-lyrics-cam' && b.same, '전환 뒤 방송 = 가사 + 구석 카메라, 카메라는 같은 video 요소 (다시 열지 않음)');
    ok(rec2.length > 30 && rec2.every(x => !x.gone && x.same && !x.paused), '전환하는 동안 영상이 끊기거나 멈추지 않음 (' + rec2.length + '프레임)');
    ok(animated.length >= 3, '옮겨 가기 애니메이션 (' + (animated.length ? (animated[animated.length - 1].t - animated[0].t) + 'ms' : '없음') + ')');
    ok(rec2.length && rec2[rec2.length - 1].ct > rec2[0].ct, '영상 시간이 흐름 (' + (rec2[0] && rec2[0].ct.toFixed(2)) + ' → ' + (rec2[rec2.length - 1] && rec2[rec2.length - 1].ct.toFixed(2)) + '초)');
    ok(b.box && b.box[2] < 1920 * 0.3, '카메라가 구석으로 (' + (b.box && b.box[2]) + 'px)');
    // ③ 다음 순서 → 원래대로
    await obs.eval(REC);
    const r3 = await trig(base, 'cue-next');
    ok(r3.ok === true, '다음 순서로 (/api/trigger/cue-next)');
    await obs.waitFor(`document.body.dataset.scene === 'sc-camsub'`, 10000);
    await sleep(2700);
    const rec3 = JSON.parse(await obs.eval('JSON.stringify(window.__rec || [])'));
    const c = JSON.parse(await obs.eval(INFO));
    await obs.shot(path.join(out, '3-next-item.png'));
    ok(c.scene === 'sc-camsub' && c.same && rec3.every(x => !x.gone && x.same && !x.paused), '다음 순서에서 원래 구성으로 (같은 video 요소, 끊김 없음)');
    ok(c.loads === 1, '페이지를 다시 열지 않음 (SSE)');
    // 올린 것이 없으면 [전환] 은 오류 (아무 일 없음)
    const r4 = await trig(base, 'scene-take?output=overlay');
    ok(r4.ok !== true, '올린 것이 없을 때 [전환] 은 거절: ' + JSON.stringify(r4).slice(0, 120));
  } finally {
    for (const k of Object.keys(browser.pages || {})) try { browser.pages[k].close(); } catch {}
    app.proc.kill();
    browser.proc.kill();
    fs.writeFileSync(path.join(out, 'report.json'), JSON.stringify(report, null, 2));
    console.log(fails ? `실패 ${fails}개` : '모두 통과');
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
