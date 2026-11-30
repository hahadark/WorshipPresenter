// 주인 화면: 웹 계정으로 로그인한 설치판 PC 목록 · 이름 · 끊기 (docs/web/desktop-login.md) + 중계 큐 링크
(function () {
  'use strict';
  const $ = id => document.getElementById(id);
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const ROLE = { owner: '주인', editor: '편집자', viewer: '보기만' };
  const USE = { send: '송출', sync: '동기화', cue: '중계 큐' };
  const cfg = (() => { try { return JSON.parse($('wp-cfg').textContent); } catch { return {}; } })();
  if (cfg.church && $('open-cue')) $('open-cue').href = `/c/${encodeURIComponent(cfg.church)}/cue/setup`;
  function ago(t) {
    if (!t) return '—';
    const s = Math.max(0, Math.round((Date.now() - t) / 1000));
    const rel = s < 90 ? '방금' : s < 3600 ? `${Math.round(s / 60)}분 전` : s < 86400 ? `${Math.round(s / 3600)}시간 전` : `${Math.round(s / 86400)}일 전`;
    return `${rel}<div class="muted">${esc(new Date(t).toLocaleString('ko-KR', { dateStyle: 'short', timeStyle: 'short' }))}</div>`;
  }
  async function api(path, opt = {}) {
    const r = await fetch(path, { ...opt, headers: { 'content-type': 'application/json', 'x-worshipcue': '1', ...(opt.headers || {}) } });
    return r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
  }
  async function list() {
    const j = await api('/api/v1/desktops');
    if (!j.ok) { $('pc-err').textContent = j.error || ''; return; }
    $('pc-list').innerHTML = j.desktops.length ? j.desktops.map(x => `<tr data-pc="${esc(x.id)}">
      <td><b>${esc(x.name)}</b><div class="muted">${esc([x.os, x.app].filter(Boolean).join(' · '))}</div></td>
      <td>${esc(x.who)} <span class="muted">${esc(ROLE[x.role] || x.role)}</span></td>
      <td>${x.uses.length ? esc(x.uses.map(u => USE[u] || u).join(' · ')) : '<span class="muted">—</span>'}</td>
      <td>${x.online ? '<span class="dot on"></span>지금 연결됨' : ago(x.lastUsedAt || x.createdAt)}</td>
      <td class="row"><button type="button" data-pc-name="${esc(x.id)}">이름</button><button type="button" data-pc-off="${esc(x.id)}">끊기</button></td></tr>`).join('')
      : '<tr><td colspan="5" class="muted">아직 웹 계정으로 로그인한 설치판 PC 가 없습니다. 설치판 설정 → 웹 계정 · 클라우드 → 웹 계정으로 로그인.</td></tr>';
  }
  document.addEventListener('click', async e => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.dataset.pcOff) {
      const name = b.closest('tr').querySelector('b').textContent;
      if (!confirm(`'${name}' 의 연결을 끊을까요? 이 PC 의 송출 · 동기화 · 중계 큐 보내기가 이 교회에서 바로 멈춥니다.`)) return;
      const j = await api('/api/v1/desktops/' + encodeURIComponent(b.dataset.pcOff), { method: 'DELETE' });
      if (!j.ok) $('pc-err').textContent = j.error || '';
      list();
    }
    if (b.dataset.pcName) {
      const old = b.closest('tr').querySelector('b').textContent;
      const name = prompt('PC 이름 (주인 화면에만 보입니다)', old);
      if (!name || name.trim() === old) return;
      const j = await api('/api/v1/desktops/' + encodeURIComponent(b.dataset.pcName), { method: 'PATCH', body: JSON.stringify({ name: name.trim() }) });
      if (!j.ok) $('pc-err').textContent = j.error || '';
      list();
    }
  });
  list();
})();
