// 교회별 중계 큐: 걸기 · 나눠 주기 (주인 · 편집자). 큐시트 고르기 · 열기/닫기 · 보기 잠금 · 현장 임시 PIN · 주소와 QR
(() => {
  'use strict';
  const $ = id => document.getElementById(id);
  const cfg = (() => { try { return JSON.parse($('wp-cfg').textContent); } catch { return {}; } })();
  const H = { 'content-type': 'application/json', 'x-worshipcue': '1' };
  const RESULT = { applied: '따라감', song: '곡만 맞춤', same: '같은 자리', nomatch: '큐에 없는 곡', off: '자동 꺼짐', held: '손 넘김 직후', skip: '곡 아님', probe: '연결 시험', stale: '늦은 신호' };
  let st = null, urls = null;

  function qr(el, text) {
    el.textContent = '';
    try {
      const q = window.qrcode(0, 'M');
      q.addData(text);
      q.make();
      const img = document.createElement('img');
      img.src = q.createDataURL(4, 2);
      img.alt = 'QR';
      el.appendChild(img);
    } catch { el.textContent = '(QR 을 만들지 못함)'; }
  }
  function ago(t) { const s = Math.max(0, Math.round((Date.now() - t) / 1000)); return s < 60 ? `${s}초 전` : s < 3600 ? `${Math.round(s / 60)}분 전` : `${Math.round(s / 3600)}시간 전`; }
  function draw() {
    const s = st;
    $('title').textContent = `중계 큐 · ${cfg.churchName || cfg.church}`;
    const bits = [s.open ? '열림' : '닫힘', `보기 ${s.n?.view ?? 0}대`, `진행 ${s.n?.control ?? 0}명`];
    bits.push(`설치판 자동 따라가기 ${s.follow.on ? '켜짐' : '꺼짐'}${s.follow.last && s.follow.last.pc ? ` (${s.follow.last.pc})` : ''}`);
    $('stat').textContent = bits.join(' · ');
    $('hung').textContent = s.cue ? `걸어 둔 큐시트: ${s.cue.name}${s.stats ? ` (찬양 ${s.stats.songs} · 총 ${s.stats.items}순서)` : ''} · ${ago(s.cue.builtAt)} 불러옴` : '아직 걸어 둔 큐시트가 없습니다.';
    if (s.cue) $('cue').value = s.cue.id;
    $('close').disabled = !s.open;
    $('refresh').disabled = !s.cue;
    $('hang').textContent = s.open && s.cue && $('cue').value === s.cue.id ? '걸려 있음' : '걸고 열기';
    $('follow').checked = !!s.follow.on;
    const l = s.follow.last;
    $('follow-last').textContent = l ? `· 마지막 신호 ${ago(l.at)}: ${[l.title, l.label].filter(Boolean).join(' · ') || '연결 시험'} — ${RESULT[l.result] || l.result}` : '· 설치판 신호 아직 없음';
    $(s.view === 'members' ? 'view-members' : 'view-public').checked = true;
    $('view-who').textContent = s.view === 'members' ? '교회 계정으로 로그인한 사람만' : '로그인 없이 주소만으로';
    $('pin-on').checked = !!s.pin.on;
    $('pin-row').hidden = !s.pin.on;
    if (s.pin.on) { $('pin').textContent = s.pin.value || '----'; $('pin-exp').textContent = `${new Date(s.pin.exp).toLocaleTimeString('ko-KR', { hour: '2-digit', minute: '2-digit' })} 까지`; }
    if (!s.pin.on && s.pin.off === 'tries') $('err').textContent = '현장 PIN 을 여러 번 틀려 꺼졌습니다. 필요하면 다시 켜서 새 PIN 을 나눠 주세요.';
  }
  async function load() {
    const r = await fetch(cfg.base + '/api/setup', { headers: { 'x-worshipcue': '1' } });
    if (r.status === 401) { location.replace('/login?next=' + encodeURIComponent(location.pathname)); return; }
    const j = await r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
    if (!j.ok) { $('err').textContent = j.error || ''; return; }
    const keep = $('cue').value;
    $('cue').innerHTML = j.cues.length ? j.cues.map(c => `<option value="${c.id.replace(/"/g, '&quot;')}">${escape(c.name)}${c.date ? ' — ' + escape(c.date) : ''} (찬양 ${c.songs} · 총 ${c.items}순서)</option>`).join('') : '<option value="">(웹판에 큐시트가 없습니다 — 설치판에서 자료 동기화를 켜 주세요)</option>';
    if (keep && j.cues.some(c => c.id === keep)) $('cue').value = keep;
    urls = j.urls;
    st = j.status;
    $('url-view').textContent = urls.view;
    $('url-control').textContent = urls.control;
    $('open-view').href = urls.view;
    $('open-control').href = urls.control;
    qr($('qr-view'), urls.view);
    qr($('qr-control'), urls.control);
    draw();
  }
  function escape(t) { return String(t ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])); }
  async function post(body) {
    $('err').textContent = '';
    const r = await fetch(cfg.base + '/api/setup', { method: 'POST', headers: H, body: JSON.stringify(body) });
    const j = await r.json().catch(() => ({ ok: false, error: '응답을 읽지 못했습니다.' }));
    if (!j.ok) { $('err').textContent = j.error || '바꾸지 못했습니다.'; return null; }
    await load();
    return j;
  }
  $('hang').onclick = () => { if ($('cue').value) post({ cue: $('cue').value }); };
  $('refresh').onclick = () => post({ refresh: true });
  $('close').onclick = () => post({ open: false });
  $('follow').onchange = e => post({ follow: e.target.checked });
  for (const id of ['view-public', 'view-members']) $(id).onchange = e => post({ view: e.target.value });
  $('pin-on').onchange = e => post({ pin: e.target.checked ? 'new' : 'off' });
  $('pin-new').onclick = () => post({ pin: 'new' });
  $('cue').onchange = () => { if (st) draw(); };
  document.addEventListener('click', e => {
    const b = e.target.closest('[data-copy]');
    if (!b) return;
    try { navigator.clipboard.writeText($(b.dataset.copy).textContent); } catch { /* 권한 없음 */ }
    const t = b.textContent;
    b.textContent = '복사됨';
    setTimeout(() => { b.textContent = t; }, 1400);
  });
  $('save-qr').onclick = () => {
    const img = $('qr-view').querySelector('img');
    if (!img) return;
    const a = document.createElement('a');
    a.href = img.src;
    a.download = `중계큐-${cfg.church}.gif`;
    a.click();
  };
  if (!cfg.editor) $('back').hidden = true;
  load();
  setInterval(() => { if (document.visibilityState === 'visible') load(); }, 15000);
})();
