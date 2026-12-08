/* 찬양팀 패드: 송출 중인 곡의 악보(붙인 것 · 찬송가) 또는 코드가 있는 가사. 송출을 따라 넘어간다 */
(function () {
  'use strict';
  const { $, esc, connect } = window.WPTeam;
  const G = window.BCGroup;
  let pages = [], page = 0, auto = '', wide = false, en = false;
  try { wide = localStorage.getItem('padWide') === '1'; } catch (e) { /* 저장 못 해도 됨 */ }

  function showPage() {
    const sheet = $('sheet');
    sheet.classList.toggle('wide', wide);
    if ($('img').getAttribute('src') !== pages[page]) { $('img').src = pages[page]; sheet.scrollTop = 0; }
    $('pageno').textContent = `${page + 1} / ${pages.length}`;
    $('fit').textContent = wide ? (en ? 'Whole page' : '한 쪽 보기') : (en ? 'Fit width' : '크게 (너비 맞춤)');
    for (const id of ['prevp', 'nextp', 'pageno']) $(id).hidden = pages.length < 2;
  }
  // 손으로 넘기는 것은 이 기기에서만 (보기 전용) — 송출이 넘어가면 다시 따라간다
  $('prevp').onclick = () => { page = Math.max(0, page - 1); showPage(); };
  $('nextp').onclick = () => { page = Math.min(pages.length - 1, page + 1); showPage(); };
  $('fit').onclick = () => { wide = !wide; try { localStorage.setItem('padWide', wide ? '1' : '0'); } catch (e) { /* 그대로 */ } showPage(); };

  const lines = text => String(text || '').split('\n').map(l => /^\s*>/.test(l) ? ''
    : G && G.hasChords(l) ? G.chordHtml(G.stripFmt ? G.stripFmt(l) : l, esc) : `<div class="cl">${esc(G && G.stripFmt ? G.stripFmt(l) : l) || '&nbsp;'}</div>`).join('');

  connect('pad', p => {
    en = p.lang === 'en';
    $('title').textContent = p.title || '';
    $('key').hidden = !p.key;
    $('key').textContent = 'Key ' + p.key;
    pages = p.pages || [];
    const key = `${p.title}/${p.index}/${pages.join()}`;
    if (key !== auto) { auto = key; page = p.page || 0; }
    $('sheet').hidden = !pages.length;
    $('tools').hidden = !pages.length;
    if (pages.length) showPage(); else $('img').removeAttribute('src');
    const slides = pages.length ? [] : p.slides || [];
    const box = $('lyrics');
    box.hidden = !slides.length;
    box.innerHTML = slides.map((s, i) => `<div class="block${i === p.index ? ' now' : ''}">${s.label && !/^\d+$/.test(s.label) ? `<div class="lb">${esc(s.label)}</div>` : ''}${lines(s.text)}</div>`).join('');
    const now = box.querySelector('.now');
    if (now) box.scrollTop = now.offsetTop - box.offsetTop - 8;
    $('idle').hidden = !!(pages.length || slides.length);
    $('idle').textContent = !p.hasLive ? (en ? 'Nothing on screen' : '송출 중인 화면 없음') : (en ? 'Not a song' : '지금은 곡이 아닙니다');
    $('nextbar').hidden = !p.next;
    if (p.next) {
      $('next').textContent = p.next.title;
      $('nextkey').hidden = !p.next.key;
      $('nextkey').textContent = 'Key ' + p.next.key;
    }
    $('msg').textContent = p.message || '';
    $('msg').hidden = !p.message;
  });
})();
