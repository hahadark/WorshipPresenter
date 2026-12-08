/* 사회석 진행표: 지금 · 다음 · 전체 순서와 시각 · 운영자 메시지 */
(function () {
  'use strict';
  const { $, esc, connect } = window.WPTeam;
  let lastNow = null;
  connect('mc', p => {
    const en = p.lang === 'en';
    $('cue').textContent = p.cueName || '';
    const cur = p.current != null ? p.items[p.current] : null;
    const nx = p.next != null ? p.items[p.next] : null;
    document.querySelector('.card.now').classList.toggle('on', !!p.hasLive && !!p.visible);
    $('now').textContent = p.hasLive ? (cur ? cur.title : p.title) : (en ? 'Nothing on screen' : '송출 중인 화면 없음');
    $('nowsub').textContent = [p.hasLive && !p.visible ? (en ? 'Hidden' : '숨김 중') : '', p.hasLive && p.count > 1 ? `${p.index + 1} / ${p.count}` : '', cur ? cur.note : ''].filter(Boolean).join(' · ');
    $('next').textContent = nx ? nx.title : (en ? 'Last item' : '마지막 순서');
    $('nextsub').textContent = nx ? [nx.time, nx.note].filter(Boolean).join(' · ') : '';
    $('list').innerHTML = p.items.map((it, i) => {
      const cls = i === p.current ? 'now' : i === p.next ? 'next' : p.current != null && i < p.current ? 'done' : '';
      return `<li class="${cls}"><span class="n">${i + 1}</span><span class="t">${esc(it.time)}</span><span>${esc(it.title)}${it.note ? `<span class="note">${esc(it.note)}</span>` : ''}</span></li>`;
    }).join('');
    $('msg').textContent = p.message || '';
    $('msg').hidden = !p.message;
    // 순서가 바뀔 때만 따라 내린다 (손으로 넘겨 보던 자리를 지키게)
    const key = `${p.cueName}/${p.current}`;
    if (key !== lastNow) {
      lastNow = key;
      const row = $('list').querySelector('li.now') || $('list').querySelector('li.next');
      if (row) $('list').scrollTop = row.offsetTop - $('list').offsetTop - row.offsetHeight;
    }
  });
})();
