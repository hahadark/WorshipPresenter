/* 출력 창 전체 화면 (웹 조작 화면이 연 창에서만: 주소에 ?window=1&fs=<모니터>). 설치판 예배당 창 · OBS 에서는 아무 일도 안 한다.
 * - 사이트 설정 '자동 전체 화면' 이 허용돼 있으면 열리자마자 고른 모니터에 전체 화면 (누르지 않아도 됨).
 * - 아니면 가운데 큰 '전체 화면' 단추 — 한 번 누르면 전체 화면, 단추는 사라진다.
 * - 조작 화면이 누름을 넘겨주면(postMessage delegate:'fullscreen') 바로 전체 화면.
 * - 마우스를 안 움직이면 커서를 숨긴다. Esc 로 나오면 창은 그대로, 조작 화면에 '전체 화면' 단추가 다시 보인다.
 * 화면(슬라이드)은 건드리지 않는다 — 이 단추 층만 위에 얹는다. docs/web/output-fullscreen.md
 */
(function () {
  'use strict';
  const q = new URLSearchParams(location.search);
  if (!q.has('window') || !q.has('fs') || q.get('fs') === '-') return;
  const want = q.get('fs') || '';
  const client = (location.pathname.split('/').pop() || 'main').replace(/\.html$/, '');
  let det = null;
  const keyOf = (s) => `${s.left},${s.top}`;
  const isFs = () => !!document.fullscreenElement;
  const report = () => { try { if (window.opener) window.opener.postMessage({ t: 'wp-fs-state', client, fs: isFs() }, location.origin); } catch {} };

  async function details() {
    if (det || !window.getScreenDetails || !navigator.permissions) return det;
    try {
      if ((await navigator.permissions.query({ name: 'window-management' })).state === 'granted') det = await window.getScreenDetails();
    } catch {}
    return det;
  }
  function go(key) {
    const s = det && key ? det.screens.find((x) => keyOf(x) === key) : null;
    return document.documentElement.requestFullscreen(s ? { screen: s, navigationUI: 'hide' } : { navigationUI: 'hide' });
  }

  // ---- 단추 · 커서 (슬라이드 위 맨 앞 층, 화면 크기에 비례)
  const css = document.createElement('style');
  css.textContent = `
    #wp-fs { position: fixed; inset: 0; z-index: 2147483000; display: none; align-items: center; justify-content: center; pointer-events: none; }
    #wp-fs.on { display: flex; }
    #wp-fs button { pointer-events: auto; font: 600 clamp(18px, 3.2vmin, 44px)/1.3 "Pretendard", "Malgun Gothic", sans-serif; color: #fff; background: rgba(20,20,24,.86); border: 2px solid rgba(255,255,255,.55);
      border-radius: 1.2vmin; padding: 2.4vmin 4.4vmin; cursor: pointer !important; box-shadow: 0 1vmin 4vmin rgba(0,0,0,.5); }
    #wp-fs button small { display: block; font-weight: 400; font-size: .5em; opacity: .8; margin-top: .6vmin; }
    #wp-fs.corner { align-items: flex-start; justify-content: flex-end; padding: 2vmin; }
    #wp-fs.corner button { font-size: clamp(13px, 1.6vmin, 22px); padding: 1vmin 1.8vmin; }
    body.wpfs-move, body.wpfs-move * { cursor: default !important; }
    body.wpfs-idle, body.wpfs-idle * { cursor: none !important; }`;
  document.head.appendChild(css);
  const box = document.createElement('div');
  box.id = 'wp-fs';
  box.innerHTML = '<button type="button">전체 화면<small>누르면 이 모니터에 꽉 차게 · Esc = 나오기</small></button>';
  const btn = box.querySelector('button');
  btn.addEventListener('click', () => { details().then(() => go(want)).catch(() => go('')).catch(() => {}); });
  const mount = () => document.body.appendChild(box);
  if (document.body) mount(); else addEventListener('DOMContentLoaded', mount);

  let shown = false; // 처음 한 번 큰 단추를 보였나 (전체 화면이 된 적 있나)
  let everFs = false;
  let idle = null;
  function show(mode) { box.className = mode ? 'on ' + mode : ''; }
  function update() {
    if (isFs()) { everFs = true; show(''); }
    else if (!everFs) show('big'); // 아직 한 번도 전체 화면이 아님 → 큰 단추
    else show(''); // Esc 로 나옴 → 창은 그대로 (단추는 마우스를 움직일 때만 구석에)
    report();
  }
  addEventListener('mousemove', () => {
    document.body.classList.add('wpfs-move');
    document.body.classList.remove('wpfs-idle');
    if (!isFs() && everFs) show('corner');
    clearTimeout(idle);
    idle = setTimeout(() => {
      document.body.classList.remove('wpfs-move');
      document.body.classList.add('wpfs-idle');
      if (!isFs() && everFs) show('');
    }, 2500);
  });
  document.addEventListener('fullscreenchange', update);
  // 조작 화면이 넘겨준 누름 (같은 출처만)
  addEventListener('message', (e) => {
    if (e.origin !== location.origin || !e.data || e.data.t !== 'wp-fs-go') return;
    go(e.data.screen || want).catch(() => go('').catch(() => update()));
  });

  // 열리자마자: 모니터 정보를 받아 두고, '자동 전체 화면' 이 허용돼 있으면 바로
  (async () => {
    await details();
    let auto = false;
    try { auto = (await navigator.permissions.query({ name: 'fullscreen', allowWithoutGesture: true })).state === 'granted'; } catch {}
    if (auto) { try { await go(want); } catch {} }
    shown = true;
    update();
  })();
  window.wpFsDebug = () => JSON.stringify({ fs: isFs(), button: box.className, want, client, screens: det ? det.screens.length : 0, shown });
})();
