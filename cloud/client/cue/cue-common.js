// 교회별 중계 큐: 보기 · 진행자 화면 공통 (신년성회 public/common.js 를 교회별로 옮긴 것 — 자료는 서버가 큐시트에서 만들어 실시간으로 보낸다)
'use strict';

const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ESC[c]);
const CFG = (() => { try { return JSON.parse(document.getElementById('wp-cfg').textContent); } catch { return {}; } })();

const Cue = {
  data: { meetings: [] },
  open: false,
  set(snap) {
    this.open = !!snap.open && !!snap.meeting;
    this.data = { meetings: snap.meeting ? [snap.meeting] : [] };
  },
  meeting(pos) { return this.data.meetings[pos.m]; },
  song(pos) { return this.meeting(pos)?.songs[pos.s]; },
  sec(pos) { return this.song(pos)?.sections[pos.x]; },
  ok(pos) { return !!(pos && this.data.meetings[pos.m] && this.sec(pos)); },
  next(pos) {
    const m = this.meeting(pos), s = m.songs[pos.s];
    if (pos.x + 1 < s.sections.length) return { m: pos.m, s: pos.s, x: pos.x + 1 };
    if (pos.s + 1 < m.songs.length) return { m: pos.m, s: pos.s + 1, x: 0 };
    return null;
  },
  prev(pos) {
    const m = this.meeting(pos);
    if (pos.x > 0) return { m: pos.m, s: pos.s, x: pos.x - 1 };
    if (pos.s > 0) return { m: pos.m, s: pos.s - 1, x: m.songs[pos.s - 1].sections.length - 1 };
    return null;
  },
  nextSong(pos) { const m = this.meeting(pos); return pos.s + 1 < m.songs.length ? { m: pos.m, s: pos.s + 1, x: 0 } : null; },
  prevSong(pos) { if (pos.x > 0) return { m: pos.m, s: pos.s, x: 0 }; return pos.s > 0 ? { m: pos.m, s: pos.s - 1, x: 0 } : null; },
};

function secHTML(sec, big) {
  if (!sec) return '';
  const reps = sec.reps ? `<span class="reps">×${sec.reps}</span>` : '';
  const hint = sec.hint ? `<span class="hint">${esc(sec.hint)}</span>` : '';
  const note = sec.note ? `<span class="note tone-${esc(sec.tone || 'none')}">${esc(sec.note)}</span>` : '';
  const quote = sec.label.startsWith('"') || sec.label.length > 6 ? ' long' : '';
  return `<div class="sec ${big ? 'big' : 'small'}"><span class="slabel${quote}">${esc(sec.label)}</span>${reps}${hint}${note}</div>`;
}
function songHead(song, cls = '') {
  if (!song) return '';
  const no = song.no ? `<span class="no">${esc(song.no)}</span>` : '';
  const key = song.key ? `<span class="key">${esc(song.key)}</span>` : '';
  return `<div class="song ${cls}">${no}<span class="title">${esc(song.title)}</span>${key}</div>`;
}
function stripHTML(song, x, clickable) {
  if (!song || song.sections.length < 2) return '';
  const tag = clickable ? 'button' : 'span';
  return `<div class="strip">${song.sections.map((c, i) => {
    const label = c.label.length > 8 ? c.label.slice(0, 7) + '…' : c.label;
    const st = i === x ? 'cur' : x >= 0 && i < x ? 'done' : '';
    return `<${tag} class="chip ${st} ${c.tone ? 't-' + esc(c.tone) : ''}" data-x="${i}" title="${esc(c.note || c.hint || '')}">${esc(label)}${c.reps ? `<b>×${c.reps}</b>` : ''}</${tag}>`;
  }).join('')}</div>`;
}
function cueLine(text, tone, prefix, soft) {
  if (!text) return '';
  return `<div class="cue tone-${esc(tone || 'none')}${soft ? ' soft' : ''}">${prefix ? `<span class="pre">${esc(prefix)}</span>` : ''}<span>${esc(text)}</span></div>`;
}
function renderNowNext(pos) {
  const meeting = Cue.meeting(pos), song = Cue.song(pos), sec = Cue.sec(pos);
  const meta = [song.start && `시작 악기: ${song.start}`, song.memo].filter(Boolean).map(esc).join(' · ');
  const now = `
    <div class="lbl">지금 <span class="pos">${song.sections.length > 1 ? `${pos.x + 1} / ${song.sections.length}` : ''}</span></div>
    ${songHead(song, 'now-song')}
    ${secHTML(sec, true)}
    ${stripHTML(song, pos.x, false)}
    ${meta ? `<div class="meta">${meta}</div>` : ''}
    ${song.end && pos.x < song.sections.length - 1 ? cueLine(song.end, song.endTone, '이 곡 끝에', true) : ''}`;
  const n = Cue.next(pos);
  let next;
  if (!n) next = `<div class="lbl">다음</div>${cueLine(song.end, song.endTone, '곡 끝 →')}<div class="endmark">큐시트 끝</div>`;
  else if (n.s === pos.s) next = `<div class="lbl">다음 <span class="pos">같은 곡</span></div>${secHTML(Cue.sec(n), false)}`;
  else {
    const ns = Cue.song(n);
    next = `<div class="lbl">다음 <span class="pos">${ns.kind === 'item' ? '다음 순서' : '다음 곡'}</span></div>${cueLine(song.end, song.endTone, '곡 끝 →')}${songHead(ns, 'next-song')}${secHTML(Cue.sec(n), false)}`;
  }
  return { meeting, now, next };
}
function listHTML(pos, clickable) {
  const m = Cue.meeting(pos);
  const rows = m.songs.map((s, i) => {
    const cur = i === pos.s;
    const tag = clickable ? 'button' : 'div';
    return `<li class="li ${cur ? 'cur' : ''} ${s.kind || ''}" data-s="${i}">
      <${tag} class="li-head" data-s="${i}"><span class="no">${esc(s.no || '')}</span><span class="title">${esc(s.title)}</span>${s.key ? `<span class="key">${esc(s.key)}</span>` : ''}</${tag}>
      ${s.sections.length > 1 ? stripHTML(s, cur ? pos.x : -1, clickable) : ''}
    </li>`;
  }).join('');
  return `<ol class="list">${rows}</ol><p class="legend">V=절 · C=후렴 · B=브릿지 · ×N=반복 · 부분은 큐시트의 '부를 순서'에서 나옵니다</p>`;
}
function meetingSub(m) {
  return [CFG.churchName, m.date, m.time].filter(Boolean).join(' · ');
}

// 웹소켓: 자동 재연결 + 하트비트(10초마다 ping, 25초 무응답이면 다시 연결)
function connect(role, handlers) {
  let ws = null, timer = null, last = 0, tries = 0;
  const url = () => `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}${CFG.base}/ws?role=${role}`;
  const api = {
    open: false,
    send(obj) { if (ws && ws.readyState === 1) { ws.send(JSON.stringify(obj)); return true; } return false; },
    reconnectNow,
    drop() { try { ws && ws.close(); } catch { /* */ } },
  };
  function setOpen(v) { if (api.open !== v) { api.open = v; handlers.status?.(v); } }
  function schedule() { clearTimeout(timer); timer = setTimeout(start, Math.min(5000, 400 * 2 ** tries++)); }
  function start() {
    clearTimeout(timer);
    let me;
    try { me = ws = new WebSocket(url()); } catch { return schedule(); }
    me.onopen = () => { if (me !== ws) return; tries = 0; last = Date.now(); setOpen(true); handlers.open?.(api); };
    me.onmessage = e => {
      if (me !== ws) return;
      last = Date.now();
      if (e.data === 'pong') return;
      let msg; try { msg = JSON.parse(e.data); } catch { return; }
      handlers.message?.(msg, api);
    };
    me.onclose = e => {
      if (me !== ws) return;
      setOpen(false);
      // 4003: 잠금 · 닫힘 · PIN 바뀜 — 페이지를 다시 불러 서버가 다시 보게 한다
      if (e.code === 4003) { handlers.closed?.(e.reason); return; }
      schedule();
    };
    me.onerror = () => { try { me.close(); } catch { /* */ } };
  }
  function reconnectNow() { if (ws && (ws.readyState === 0 || ws.readyState === 1)) return; tries = 0; start(); }
  setInterval(() => {
    if (!ws || ws.readyState !== 1) return;
    if (Date.now() - last > 25000) { const old = ws; ws = null; try { old.close(); } catch { /* */ } setOpen(false); tries = 0; start(); return; }
    try { ws.send('ping'); } catch { /* */ }
  }, 10000);
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') reconnectNow(); });
  addEventListener('online', reconnectNow);
  addEventListener('pageshow', reconnectNow);
  start();
  return api;
}

// 화면 꺼짐 방지 (지원하는 브라우저만)
function keepAwake(onChange) {
  let lock = null;
  async function req() {
    if (!('wakeLock' in navigator) || document.visibilityState !== 'visible') return onChange?.(false);
    if (lock && !lock.released) return;
    try { lock = await navigator.wakeLock.request('screen'); onChange?.(true); lock.addEventListener('release', () => onChange?.(false)); } catch { onChange?.(false); }
  }
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') req(); });
  addEventListener('pointerdown', req, { passive: true });
  req();
}
