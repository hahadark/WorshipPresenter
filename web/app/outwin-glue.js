/* 워십프리젠터 웹 조작 화면 — 출력 창(예배당 · 무대 · 추가 출력)을 고른 모니터에 전체 화면으로 (window.wpOut).
 * Rust(crates/wp-app/src/web/live.rs)가 부른다. 같은 브라우저 · 같은 PC 의 새 창이고, 화면은 BroadcastChannel 로 그대로 받는다.
 *
 * 브라우저가 허락하는 것 (Edge · Chrome 158 로 확인, docs/web/output-fullscreen.md):
 *  - 창 관리(window-management) 권한이 있으면 getScreenDetails 로 모니터 목록 · 이름 · 크기, 새 창을 그 모니터로 옮기기(moveTo).
 *  - 전체 화면은 그 창 안에서 사용자 동작이 있어야 한다. 조작 화면의 누름은 window.open 이 써 버린다.
 *    → (1) 사이트 설정 '자동 전체 화면' 을 허용했으면 출력 창이 스스로 전체 화면 (한 번 누르기)
 *      (2) 이미 열린 창이면 조작 화면의 누름을 넘겨준다(postMessage delegate:'fullscreen') — 한 번 누르기
 *      (3) 아니면 출력 창 가운데 큰 '전체 화면' 단추 (/shared/fswin.js) 또는 조작 화면의 '전체 화면' 을 한 번 더
 *  - window.open 의 'fullscreen' 기능 글은 이제 듣지 않는다 (Chrome 119~122 시험만 했고 접음).
 */
(function () {
  'use strict';
  const KEY = 'wp:outScreen';
  const wins = {}; // client → Window
  const fsState = {}; // client → 전체 화면인가 (출력 창이 알려 줌)
  let det = null; // ScreenDetails
  let perm = 'unknown'; // granted | prompt | denied | unsupported
  const J = (v) => JSON.stringify(v);
  const keyOf = (s) => `${s.left},${s.top}`;
  const store = { get: () => { try { return localStorage.getItem(KEY) || ''; } catch { return ''; } }, set: (v) => { try { localStorage.setItem(KEY, v); } catch {} } };

  async function query() {
    if (!window.getScreenDetails || !navigator.permissions) return 'unsupported';
    try { return (await navigator.permissions.query({ name: 'window-management' })).state; } catch { return 'unsupported'; }
  }
  /** 모니터 목록을 다시 읽는다. ask = 권한을 물어도 되나 (누른 직후에만) */
  async function refresh(ask) {
    perm = await query();
    if (perm === 'granted' || (ask && perm === 'prompt')) {
      try {
        det = await window.getScreenDetails();
        perm = 'granted';
        det.addEventListener('screenschange', () => { if (window.wpOutChanged) window.wpOutChanged(); });
      } catch { perm = await query(); if (perm === 'prompt') perm = 'denied'; det = null; }
    }
    if (window.wpOutChanged) window.wpOutChanged();
    return list();
  }
  function screens() {
    if (!det) return [];
    return det.screens.map((s, i) => ({ key: keyOf(s), label: s.label || `모니터 ${i + 1}`, w: s.width, h: s.height, primary: !!s.isPrimary, here: s === det.currentScreen }));
  }
  /** 지금 아는 것 (동기) */
  function list() {
    let extended = false;
    try { extended = !!window.screen.isExtended; } catch {}
    return J({ perm, extended, screens: screens(), chosen: store.get(), sw: window.screen.width, sh: window.screen.height });
  }
  function screenFor(key) { return det && key ? det.screens.find((s) => keyOf(s) === key) || null : null; }
  function choose(key) { store.set(key || ''); }
  function alive(client) { const w = wins[client]; return !!(w && !w.closed); }

  /** 조작 화면의 누름이 넘겨준 전체 화면 (이미 열린 창). 누른 직후에만 된다 */
  function delegate(client, key) {
    const w = wins[client];
    if (!w || w.closed) return false;
    try { w.postMessage({ t: 'wp-fs-go', screen: key || '' }, { targetOrigin: location.origin, delegate: 'fullscreen' }); return true; } catch {}
    try { w.postMessage({ t: 'wp-fs-go', screen: key || '' }, location.origin); } catch {}
    return false;
  }
  function place(w, key) {
    const s = screenFor(key);
    if (!s) return false;
    try { w.moveTo(s.availLeft, s.availTop); w.resizeTo(s.availWidth, s.availHeight); return true; } catch { return false; }
  }

  /** 출력 창 열기 (누른 직후, 동기로). small = 시험용 작은 창 */
  function open(client, url, key, small) {
    const name = 'wp-out-' + client;
    if (alive(client)) {
      // 이미 열린 창: 새로 열지 않는다 (화면이 끊기지 않게) — 그 모니터로 옮기고 전체 화면을 넘겨준다
      const w = wins[client];
      const moved = small ? false : place(w, key);
      const delegated = small ? false : delegate(client, key);
      try { w.focus(); } catch {}
      return J({ ok: true, fresh: false, moved, delegated, perm });
    }
    const feat = small ? 'popup,width=960,height=540' : 'popup,width=1280,height=720';
    const w = window.open('', name, feat);
    if (!w) return J({ ok: false, blocked: true, perm });
    let blank = true;
    try { blank = w.location.href === 'about:blank'; } catch { blank = true; }
    const full = url + (url.includes('?') ? '&' : '?') + 'fs=' + encodeURIComponent(small ? '-' : key || '');
    if (blank) w.location.replace(full); // 조작 화면을 다시 연 뒤에는 남아 있던 출력 창을 그대로 (다시 읽지 않음)
    wins[client] = w;
    const moved = small ? false : place(w, key);
    return J({ ok: true, fresh: blank, moved, delegated: false, perm });
  }
  /** 조작 화면의 '전체 화면' 단추 (누른 직후) */
  function fullscreen(client, key) {
    if (!alive(client)) return false;
    place(wins[client], key);
    return delegate(client, key);
  }
  /** 권한을 받은 뒤 이미 연 창을 그 모니터로 옮기기 */
  function move(client, key) { return alive(client) ? place(wins[client], key) : false; }
  function state(client) { return J({ open: alive(client), fs: alive(client) ? fsState[client] ?? null : null }); }
  function close(client) { const w = wins[client]; if (w && !w.closed) { try { w.close(); } catch {} } delete wins[client]; delete fsState[client]; }

  // 출력 창이 알려 주는 전체 화면 상태 (/shared/fswin.js)
  addEventListener('message', (e) => {
    if (e.origin !== location.origin || !e.data || e.data.t !== 'wp-fs-state') return;
    fsState[e.data.client] = !!e.data.fs;
    if (window.wpOutChanged) window.wpOutChanged();
  });

  window.wpOut = { refresh, list, choose, open, fullscreen, move, state, close };
  refresh(false); // 권한이 이미 있으면 묻지 않고 목록을 받아 둔다
})();
