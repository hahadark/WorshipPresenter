/* 진행표 · 패드가 함께 쓰는 것: 연결(보기 전용 SSE) · 시계 · 타이머 · 영어 문구 */
(function () {
  'use strict';
  const $ = id => document.getElementById(id);
  const pad = n => String(n).padStart(2, '0');
  const EN = { now: 'Now', next: 'Next', nextsong: 'Next song', conn: 'Disconnected — reconnecting…' };
  let timer = null, offset = 0;
  function tick() {
    const d = new Date();
    $('clock').textContent = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
    const el = $('timer');
    if (!el) return;
    if (!timer || (!timer.running && !timer.duration)) { el.hidden = true; return; }
    const left = timer.running ? timer.remaining - (Date.now() + offset - timer.now) : timer.remaining;
    const s = Math.floor(Math.abs(left) / 1000);
    el.hidden = false;
    el.textContent = (left < 0 ? '+' : '') + pad(Math.floor(s / 60)) + ':' + pad(s % 60);
    el.classList.toggle('over', left < 0);
  }
  window.WPTeam = {
    $,
    esc: s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])),
    connect(client, render) {
      const es = new EventSource('/events?client=' + client);
      es.addEventListener('render', e => {
        $('conn').hidden = true;
        const p = JSON.parse(e.data);
        timer = p.timer; offset = timer && timer.now ? timer.now - Date.now() : 0;
        if (p.lang === 'en') { document.documentElement.lang = 'en'; document.querySelectorAll('[data-t]').forEach(x => { x.textContent = EN[x.dataset.t] || x.textContent; }); }
        render(p);
        tick();
      });
      es.onerror = () => { $('conn').hidden = false; };
      setInterval(tick, 500);
      tick();
    },
  };
})();
