// 웹 계정으로 설치판 로그인: 승인 화면 · 끝 화면 (docs/web/desktop-login.md)
// 허용 → 서버가 정한 루프백 주소(http://127.0.0.1:<설치판이 연 포트>/callback)로 한 번 넘긴다. 설치판이 받으면 이 사이트의 끝 화면으로 돌려보낸다.
// 루프백이 막혀 돌아오면(뒤로) 승인한 계정에게만 1회용 마무리 코드를 보여 준다.
(function () {
  'use strict';
  const $ = id => document.getElementById(id);
  const cfg = (() => { try { return JSON.parse($('wp-cfg').textContent); } catch { return {}; } })();
  const R = String(cfg.r || '');
  const ROLE = { owner: '주인', editor: '편집자', viewer: '보기만' };
  const H = { 'content-type': 'application/json', 'x-worshipcue': '1' };
  const tried = () => { try { return sessionStorage.getItem('dk-tried-' + R) === '1'; } catch { return false; } };
  const markTried = () => { try { sessionStorage.setItem('dk-tried-' + R, '1'); } catch { /* 사생활 모드 */ } };
  let info = null, timer = null;

  function show(id) {
    for (const s of ['dk-load', 'dk-error', 'dk-approve', 'dk-done']) $(s).hidden = s !== id;
  }
  function error(title, msg, actions = []) {
    $('dk-error-title').textContent = title;
    $('dk-error-msg').textContent = msg || '';
    const box = $('dk-error-actions');
    box.textContent = '';
    for (const [label, fn] of actions) { const b = document.createElement('button'); b.type = 'button'; b.textContent = label; b.onclick = fn; box.appendChild(b); }
    show('dk-error');
  }
  const fmtCode = c => (c && c.length === 6 ? `${c.slice(0, 3)} — ${c.slice(3)}` : c || '');
  async function relogin() {
    await fetch('/auth/logout', { method: 'POST', headers: H }).catch(() => null);
    location.replace('/login?next=' + encodeURIComponent('/auth/desktop/approve?r=' + R));
  }
  function tick() {
    if (!info) return;
    const left = Math.max(0, Math.round((info.expiresAt - Date.now()) / 1000));
    $('dk-left').textContent = left > 0 ? `만료 ${Math.floor(left / 60)}분 ${String(left % 60).padStart(2, '0')}초` : '시간이 지났습니다';
    if (left <= 0) { clearInterval(timer); $('dk-allow').disabled = true; }
  }
  function churchName(id) {
    const c = (info.churches || []).find(x => x.id === id);
    return c ? `${c.name} (${ROLE[c.role] || c.role})` : id || '';
  }
  function done({ manual, name, waiting, open }) {
    $('dk-done-name').textContent = name || info.name || '';
    $('dk-done-who').textContent = info.account.who + (info.account.email && info.account.email !== info.account.who ? ` (${info.account.email})` : '');
    $('dk-done-church').textContent = churchName(info.church);
    $('dk-owner').hidden = !(info.churches || []).some(c => c.id === info.church && c.role === 'owner');
    if (waiting) {
      $('dk-done-title').textContent = '브라우저에서 허용했습니다';
      $('dk-done-msg').textContent = '설치판이 자동으로 받지 못했다면(방화벽 · 보안 프로그램), 아래 마무리 코드를 설치판의 "코드 직접 입력" 칸에 넣어 주세요.';
    }
    $('dk-manual-box').hidden = !manual;
    if (manual) $('dk-manual').textContent = manual;
    $('dk-manual-box').open = !!open;
    show('dk-done');
  }

  async function load() {
    const r = await fetch('/auth/desktop/info?r=' + encodeURIComponent(R), { headers: { 'x-worshipcue': '1' } });
    const j = await r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
    if (r.status === 401) { location.replace('/login?next=' + encodeURIComponent(location.pathname + location.search)); return; }
    if (!j.ok) {
      if (j.code === 'not-person') return error('사람 계정으로 로그인해 주세요', j.error, [['다른 계정으로 로그인', relogin]]);
      return error('연결할 수 없습니다', j.error);
    }
    info = j;
    if (j.state === 'done') return done({});
    if (j.state === 'approved') return done({ manual: j.manual, waiting: true, open: true });
    if (j.state === 'expired') return error('시간이 지났습니다', '로그인 요청은 5분 동안만 쓸 수 있습니다.');
    if (j.state === 'canceled') return error('취소한 요청입니다', '');
    if (cfg.mode === 'done') return error('아직 허용하지 않았습니다', '');
    // 승인 화면
    $('dk-who').textContent = j.account.who + (j.account.email && j.account.email !== j.account.who ? ` (${j.account.email})` : '');
    $('dk-code').textContent = fmtCode(j.code);
    $('dk-name').value = j.name || '';
    const t = new Date(j.createdAt);
    $('dk-meta').textContent = [j.os, j.app, `요청 시각 ${String(t.getHours()).padStart(2, '0')}:${String(t.getMinutes()).padStart(2, '0')}`].filter(Boolean).join(' · ');
    const ul = $('dk-churches');
    ul.textContent = '';
    for (const c of j.churches) { const li = document.createElement('li'); li.textContent = `${c.name} `; const s = document.createElement('span'); s.className = 'muted'; s.textContent = ROLE[c.role] || c.role; li.appendChild(s); ul.appendChild(li); }
    if (!j.churches.length) { const li = document.createElement('li'); li.className = 'muted'; li.textContent = '(이 계정이 들어간 교회가 없습니다)'; ul.appendChild(li); }
    show('dk-approve');
    tick();
    timer = setInterval(tick, 1000);
  }

  $('dk-switch').onclick = relogin;
  $('dk-allow').onclick = async () => {
    $('dk-allow').disabled = true;
    $('dk-err').textContent = '';
    const r = await fetch('/auth/desktop/approve', { method: 'POST', headers: H, body: JSON.stringify({ r: R, name: $('dk-name').value.trim(), csrf: info.csrf }) });
    const j = await r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
    if (!j.ok) { $('dk-err').textContent = j.error || '허용하지 못했습니다.'; $('dk-allow').disabled = false; return; }
    clearInterval(timer);
    done({ manual: j.manual, name: j.name });
    $('dk-done-msg').textContent = '설치판으로 보내는 중…';
    markTried();
    // 설치판 루프백으로 한 번 (주소는 서버가 정한 127.0.0.1 포트). 막히면 브라우저 오류 화면 → 뒤로 오면 마무리 코드가 보인다
    window.__dkRedirect = j.redirect;
    if (!window.__dkNoRedirect) setTimeout(() => { location.href = j.redirect; }, 300);
  };
  $('dk-cancel').onclick = async () => {
    await fetch('/auth/desktop/cancel', { method: 'POST', headers: H, body: JSON.stringify({ r: R, csrf: info.csrf }) }).catch(() => null);
    clearInterval(timer);
    error('취소했습니다', '이 PC 는 연결되지 않았습니다. 창을 닫으셔도 됩니다.');
  };
  $('dk-copy').onclick = () => {
    try { navigator.clipboard.writeText($('dk-manual').textContent); $('dk-copy').textContent = '복사됨'; } catch { /* 권한 없음 */ }
  };
  if (tried() && cfg.mode !== 'done') { /* 루프백에서 돌아옴: load 가 approved 상태면 마무리 코드를 펼친다 */ }
  load().catch(e => error('연결할 수 없습니다', String(e && e.message || e)));
})();
