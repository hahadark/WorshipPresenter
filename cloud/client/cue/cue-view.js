// 교회별 중계 큐: 보기 화면 (카메라 · 스위처 · 음향). 로그인 없이 주소만으로 (주인이 '교회 로그인만' 으로 잠그면 교회 로그인)
(() => {
  'use strict';
  const $ = id => document.getElementById(id);
  let pos = null;
  function draw() {
    const open = Cue.open && Cue.ok(pos);
    $('waiting').hidden = open;
    $('main').hidden = !open;
    if (!open) { $('mt').innerHTML = `${esc(CFG.churchName || '')} 중계 큐<small>기다리는 중</small>`; document.title = '중계 큐 · 보기'; return; }
    const r = renderNowNext(pos);
    $('mt').innerHTML = `${esc(r.meeting.title)}<small>${esc(meetingSub(r.meeting))}</small>`;
    $('now').innerHTML = r.now;
    $('next').innerHTML = r.next;
    $('list').innerHTML = listHTML(pos, false);
    if ($('all').open) $('list').querySelector('.li.cur')?.scrollIntoView({ block: 'nearest' });
    document.title = `${Cue.song(pos).title} · 중계 큐`;
  }
  $('all').addEventListener('toggle', () => { if ($('all').open) $('list').querySelector('.li.cur')?.scrollIntoView({ block: 'center' }); });
  window.__cue = connect('view', {
    status(on) {
      document.body.classList.toggle('offline', !on);
      $('conn').classList.toggle('on', on);
      $('conn').lastElementChild.textContent = on ? '연결됨' : '재연결 중';
    },
    message(msg) {
      if (msg.type === 'snapshot') { Cue.set(msg); pos = msg.pos; window.__pos = pos; window.__rev = pos?.rev; window.__gotAt = Date.now(); draw(); }
      else if (msg.type === 'state' && Cue.ok(msg.pos)) { pos = msg.pos; window.__pos = pos; window.__rev = pos.rev; window.__gotAt = Date.now(); draw(); }
    },
    closed(reason) {
      // 주인이 닫았거나 '교회 로그인만' 으로 잠금 → 다시 불러 서버가 다시 보게 (로그인이 필요하면 로그인 화면으로)
      if (reason === 'members') location.reload();
      else { Cue.open = false; draw(); setTimeout(() => window.__cue.reconnectNow(), 3000); }
    },
  });
  keepAwake(on => { $('foot').textContent = on ? '화면 꺼짐 방지 켜짐' : '화면 꺼짐 방지: 화면을 한 번 누르면 켜짐(지원 브라우저)'; });
})();
