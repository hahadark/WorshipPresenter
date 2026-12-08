// 주인 화면: 처음 안내 · 조작 화면 열기 · 송출 상태 · 기기 열쇠 만들기 · 지우기. 만든 열쇠 원문은 이 화면에 한 번만 보이고 서버에는 해시만 남는다.
(function () {
  'use strict';
  const $ = id => document.getElementById(id);
  const cfg = JSON.parse($('wp-cfg').textContent || '{}');
  const ROLE = { owner: '주인', bridge: '설치판 연결', output: '출력 화면 · OBS', remote: '리모컨', editor: '웹 편집기' };
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const day = ms => (ms ? new Date(ms).toLocaleString('ko-KR', { dateStyle: 'short', timeStyle: 'short' }) : '—');
  $('church').textContent = '교회 ID: ' + (cfg.church || '');
  async function api(path, opt = {}) {
    const r = await fetch(path, { ...opt, headers: { 'content-type': 'application/json', 'x-worshipcue': '1', ...(opt.headers || {}) } });
    if (r.status === 401) { location.replace('/login?next=/owner'); throw new Error('로그인'); }
    return r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
  }
  // 7단계: 등급 · 구글 드라이브 연결 (끊겼으면 다시 연결 안내 — 송출 중인 화면은 마지막 상태 그대로)
  async function tier() {
    const t = await api('/api/v1/tier').catch(() => null);
    if (!t || !t.ok) { $('tier').innerHTML = '<span class="err">등급을 읽지 못했습니다.</span>'; return; }
    let html = '<div><b>' + esc(t.name || t.tier) + '</b>' + (t.moving ? ' <span class="err">(저장소를 옮기는 중 — 잠시 고칠 수 없습니다)</span>' : '') + '</div>';
    if (t.store === 'drive') {
      const d = await api('/api/v1/drive').catch(() => null);
      if (d && d.connected) html += '<div class="muted" style="margin-top:6px"><span class="dot on"></span>구글 드라이브 연결됨 (' + esc(d.email) + ')' + (d.folderUrl ? ' · <a href="' + esc(d.folderUrl) + '" target="_blank" rel="noopener">드라이브 폴더 열기</a>' : '') + ' · <button type="button" id="gdisc">연결 끊기</button></div>';
      else if (d && d.ok && !d.connectedAt) html += '<div style="margin-top:6px"><span class="dot"></span>구글 드라이브를 아직 연결하지 않았습니다. 큐시트 · 찬양 · 그림을 저장하려면 <a href="/auth/google/start?mode=connect">연결하기</a></div>';
      else html += '<div style="margin-top:6px"><span class="dot"></span><span class="err">구글 드라이브 연결이 끊어졌습니다.</span> 송출 중인 화면은 마지막 화면 그대로입니다. <a href="/auth/google/start?mode=connect">다시 연결하기</a></div>';
    }
    $('tier').innerHTML = html;
    const b = $('gdisc');
    if (b) b.onclick = async () => { if (!confirm('구글 드라이브 연결을 끊을까요? 드라이브의 파일은 그대로 남고, 다시 연결하면 이어서 씁니다.')) return; await api('/api/v1/drive/disconnect', { method: 'POST' }); tier(); };
  }
  tier();
  // 송출 상태 (웹 조작 화면 · 교회 PC 의 설치판). 설치판이 붙은 적이 없으면 설치판 이야기는 접어 둔다 (client/guide.js roomHtml)
  let deskOpen = false;
  async function room() {
    const j = await api('/api/v1/room').catch(() => null);
    if (!j || !j.ok) { $('room').innerHTML = '<span class="err">상태를 읽지 못했습니다.</span>'; return; }
    const d = $('desk-note');
    if (d) deskOpen = d.open;
    $('room').innerHTML = window.WPGuide.roomHtml(j);
    const n = $('desk-note');
    if (n && deskOpen) n.open = true;
  }
  // 처음 한 번 안내
  if (!window.WPGuide.seen(localStorage)) {
    $('guide-slot').innerHTML = window.WPGuide.tipsHtml();
    $('guide-close').onclick = () => { window.WPGuide.markSeen(localStorage); $('guide-slot').innerHTML = ''; };
  }
  async function creds() {
    const j = await api('/api/v1/credentials');
    if (!j.ok) { $('err').textContent = j.error || ''; return; }
    $('creds').innerHTML = j.credentials.map(c => `<tr><td>${esc(c.label || '(이름 없음)')}</td><td>${esc(ROLE[c.role] || c.role)}</td><td>${day(c.createdAt)}</td><td>${day(c.lastUsedAt)}</td><td><button type="button" data-del="${esc(c.id)}">지우기</button></td></tr>`).join('');
  }
  function shown(c) {
    const o = location.origin, ch = cfg.church;
    const rows = [];
    if (c.role === 'output') {
      for (const [n, p] of [['예배당 화면', 'main'], ['OBS 투명 자막', 'overlay'], ['무대 화면', 'stage']]) rows.push([n, `${o}/outputs/${p}?key=${c.key}`]);
    } else if (c.role === 'bridge') {
      rows.push(['클라우드 주소', o], ['연결 열쇠', c.key]);
    } else if (c.role === 'remote') {
      rows.push(['리모컨 주소', `${o}/remote?c=${ch}`], ['PIN', c.secret]);
    } else if (c.role === 'editor') {
      rows.push(['편집기 주소', `${o}/editor?c=${ch}`], ['PIN', c.secret]);
    } else rows.push(['교회 ID', ch], ['주인 열쇠', c.secret]);
    $('made').innerHTML = `<div class="secret"><strong>${esc(ROLE[c.role])} 열쇠를 만들었습니다.</strong> <span class="muted">이 창을 닫으면 다시 볼 수 없습니다. 필요한 곳에 지금 넣으세요.</span>`
      + rows.map(([n, v]) => `<label>${esc(n)}</label><div class="row"><code>${esc(v)}</code> <button type="button" data-copy="${esc(v)}">복사</button></div>`).join('') + '</div>';
  }
  $('make').onclick = async () => {
    $('err').textContent = '';
    const j = await api('/api/v1/credentials', { method: 'POST', body: JSON.stringify({ role: $('role').value, label: $('label').value }) });
    if (!j.ok) { $('err').textContent = j.error || ''; return; }
    $('label').value = '';
    shown(j.credential);
    creds();
  };
  document.addEventListener('click', async e => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.dataset.copy) { try { await navigator.clipboard.writeText(b.dataset.copy); b.textContent = '복사함'; } catch (_) { /* 무시 */ } }
    if (b.dataset.del) {
      if (!confirm('이 열쇠를 지울까요? 그 열쇠로 열린 화면은 바로 끊깁니다.')) return;
      const j = await api('/api/v1/credentials/' + encodeURIComponent(b.dataset.del), { method: 'DELETE' });
      if (!j.ok) $('err').textContent = j.error || '';
      creds();
    }
  });
  // 통합 계정 모드: 구글 · 비밀번호 사람 로그인이 꺼져 있으므로 그 사람 · 초대 · 기기 구획은 감춘다
  if ((cfg.churches || []).length > 1) {
    $('switch').hidden = false;
    $('switch').append('교회 바꾸기: ');
    for (const c of cfg.churches.filter(x => x.id !== cfg.church)) {
      const a = document.createElement('a');
      a.href = '/owner?c=' + encodeURIComponent(c.id);
      a.textContent = c.name;
      $('switch').append(a, ' ');
    }
  }
  if (cfg.accountMode) {
    $('legacy-people').hidden = true;
    const why = new URLSearchParams(location.search).get('google');
    if (why) { $('google-why').textContent = `구글 드라이브를 연결하지 못했습니다 (${why}).`; $('google-why').hidden = false; }
  }
  $('logout').onclick = async () => {
    // 6단계: 이 브라우저에 못 올린 고친 것이 있으면 한 번 묻고, 보관한 교회 자료를 지운다 (client/offline/offline.js)
    if (window.wpOffline && !(await window.wpOffline.beforeLogout())) return;
    await api('/auth/logout', { method: 'POST' }).catch(() => {}); window.wpLeave();
  };
  room(); creds();
  setInterval(() => { if (!document.hidden) room(); }, 15000); // 숨긴 탭은 묻지 않는다 (요청 수)
})();
