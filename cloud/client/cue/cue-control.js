// 교회별 중계 큐: 진행자 화면. 주인 · 편집자 로그인이면 바로, 아니면 현장 임시 PIN(켠 때만)
(() => {
  'use strict';
  const $ = id => document.getElementById(id);
  const cid = Math.random().toString(36).slice(2);
  const PIN_KEY = `wp-cue-pin:${CFG.church}`;
  let pos = null, seq = 0, authed = false, via = '', pinOn = false, sock = null, follow = null, cues = null, hung = null;
  const store = {
    get() { try { return sessionStorage.getItem(PIN_KEY) || ''; } catch { return ''; } },
    set(v) { try { if (v) sessionStorage.setItem(PIN_KEY, v); else sessionStorage.removeItem(PIN_KEY); } catch { /* */ } },
  };
  let pin = store.get();
  const loginHref = '/login?next=' + encodeURIComponent(location.pathname);
  $('login-link').href = loginHref;
  $('login-link2').href = loginHref;
  const RESULT = { applied: '따라감', song: '곡만 맞춤 (부분은 못 찾음)', same: '이미 같은 자리', nomatch: '큐에 없는 곡 — 그대로 둠', off: '자동이 꺼져 있어 안 따라감', held: '손으로 넘긴 직후라 안 따라감', skip: '곡 아님 (성경 등)', probe: '연결 시험', stale: '늦게 온 신호 — 버림' };
  function secName(p) {
    const s = Cue.ok(p) && Cue.song(p), c = s && Cue.sec(p);
    return s ? `${s.title}${s.sections.length > 1 ? ' · ' + c.label : ''}` : '';
  }
  function drawFollow() {
    if (!follow) return;
    window.__follow = follow;
    const b = $('bFollow');
    b.setAttribute('aria-pressed', String(!!follow.on));
    b.classList.toggle('on', !!follow.on);
    b.lastElementChild.textContent = follow.on ? '켜짐' : '꺼짐';
    b.disabled = !(authed && sock && sock.open);
    const now = Date.now(), l = follow.last;
    const held = follow.on && follow.manualAt && now - follow.manualAt < follow.hold;
    let txt = '';
    if (held) txt += `손으로 넘김 — 자동은 ${Math.ceil((follow.hold - (now - follow.manualAt)) / 1000)}초 뒤 다시 · `;
    if (!l) txt += '설치판 신호 아직 없음';
    else {
      const ago = Math.max(0, Math.round((now - l.at) / 1000));
      const what = [l.title, l.label].filter(Boolean).join(' · ') || '연결 시험';
      const where = l.pos && (l.result === 'applied' || l.result === 'song') ? ` → ${secName(l.pos)}` : '';
      txt += `마지막 신호 ${ago < 60 ? ago + '초' : Math.round(ago / 60) + '분'} 전${l.pc ? ` (${l.pc})` : ''}: ${what} — ${RESULT[l.result] || l.result}${where}`;
    }
    $('flast').textContent = txt;
    $('flast').className = 'flast r-' + (l ? l.result : 'none') + (held ? ' held' : '');
  }
  setInterval(drawFollow, 1000);

  function toast(t) {
    const el = $('toast');
    el.textContent = t;
    el.style.display = 'block';
    clearTimeout(toast.t);
    toast.t = setTimeout(() => { el.style.display = 'none'; }, 2500);
  }
  function screen(which) {
    $('pinbox').hidden = which !== 'pin';
    $('needlogin').hidden = which !== 'login';
    $('app').hidden = which !== 'app';
    $('pad').hidden = which !== 'app';
    if (which === 'pin') $('pin').focus();
  }
  function enable() {
    const ok = authed && sock && sock.open && Cue.open && Cue.ok(pos);
    $('bNext').disabled = !ok || !Cue.next(pos);
    $('bPrev').disabled = !ok || !Cue.prev(pos);
    $('bNextSong').disabled = !ok || !Cue.nextSong(pos);
    $('bPrevSong').disabled = !ok || !Cue.prevSong(pos);
    $('meet').disabled = !(authed && via === 'account');
    drawFollow();
  }
  async function loadCues() {
    if (via !== 'account' || cues) return;
    const r = await fetch(CFG.base + '/api/setup', { headers: { 'x-worshipcue': '1' } }).then(x => x.json()).catch(() => null);
    if (!r || !r.ok) return;
    cues = r.cues;
    fillMeet();
  }
  function fillMeet() {
    const list = (cues || []).slice();
    if (hung && !list.some(c => c.id === hung.id)) list.unshift({ id: hung.id, name: hung.name, date: '' });
    $('meet').innerHTML = (hung ? '' : '<option value="">(큐시트를 고르세요)</option>') + list.map(c => `<option value="${esc(c.id)}">${esc(c.name)}${c.date ? ' — ' + esc(c.date) : ''}${c.songs != null ? ` (찬양 ${c.songs})` : ''}</option>`).join('');
    if (hung) $('meet').value = hung.id;
    const m = Cue.open ? Cue.meeting({ m: 0 }) : null;
    $('sub').textContent = m ? `${CFG.churchName || ''} · ${m.title}` : '중계 큐 넘기기';
  }
  function draw() {
    fillMeet();
    $('closedCard').hidden = Cue.open;
    $('now').hidden = !Cue.open;
    $('next').hidden = !Cue.open;
    if (!Cue.open || !Cue.ok(pos)) { $('list').innerHTML = ''; enable(); return; }
    const r = renderNowNext(pos);
    $('now').innerHTML = r.now;
    $('next').innerHTML = r.next;
    const L = $('list'), keep = L.scrollTop;
    L.innerHTML = listHTML(pos, true);
    L.scrollTop = keep;
    const cur = L.querySelector('.li.cur');
    if (cur && (cur.offsetTop < L.scrollTop || cur.offsetTop + cur.offsetHeight > L.scrollTop + L.clientHeight)) L.scrollTop = cur.offsetTop - 8;
    const n = Cue.next(pos);
    $('goHint').textContent = !n ? '끝' : n.s === pos.s ? `→ ${Cue.sec(n).label}${Cue.sec(n).reps ? ' ×' + Cue.sec(n).reps : ''}` : `→ ${Cue.song(n).kind === 'item' ? '' : '다음 곡: '}${Cue.song(n).title}`;
    enable();
  }
  function go(p) {
    if (!p || !authed || !sock || !sock.open) return;
    pos = { ...p };
    seq++;
    window.__sentAt = Date.now();
    sock.send({ type: 'set', pos: { m: 0, s: p.s, x: p.x }, cid, seq });
    draw();
  }
  window.__go = go;
  $('bNext').onclick = () => go(Cue.next(pos));
  $('bPrev').onclick = () => go(Cue.prev(pos));
  $('bNextSong').onclick = () => go(Cue.nextSong(pos));
  $('bPrevSong').onclick = () => go(Cue.prevSong(pos));
  $('meet').onchange = async e => {
    const id = e.target.value;
    if (!id || via !== 'account') return;
    const r = await fetch(CFG.base + '/api/setup', { method: 'POST', headers: { 'content-type': 'application/json', 'x-worshipcue': '1' }, body: JSON.stringify({ cue: id }) }).then(x => x.json()).catch(() => null);
    if (!r || !r.ok) toast((r && r.error) || '큐시트를 걸지 못했습니다');
  };
  $('bFollow').onclick = () => { if (follow && authed) sock.send({ type: 'follow', on: !follow.on }); };
  $('list').addEventListener('click', e => {
    const chip = e.target.closest('.chip'), li = e.target.closest('.li');
    if (!li) return;
    go({ m: 0, s: +li.dataset.s, x: chip ? +chip.dataset.x : 0 });
  });
  addEventListener('keydown', e => {
    if ($('app').hidden || e.target.closest('input,select,textarea') || e.altKey || e.ctrlKey || e.metaKey) return;
    if (!Cue.ok(pos)) return;
    const k = e.key;
    let p;
    if (k === 'ArrowRight' || k === ' ' || k === 'PageDown' || k === 'Enter') p = Cue.next(pos);
    else if (k === 'ArrowLeft' || k === 'PageUp') p = Cue.prev(pos);
    else if (k === 'ArrowDown') p = Cue.nextSong(pos);
    else if (k === 'ArrowUp') p = Cue.prevSong(pos);
    else return;
    e.preventDefault();
    if (e.repeat) return;
    go(p);
  });
  $('pinbox').addEventListener('submit', e => {
    e.preventDefault();
    pin = $('pin').value.trim();
    if (!pin) return;
    $('pinerr').textContent = '확인 중…';
    if (!sock.send({ type: 'auth', pin })) $('pinerr').textContent = '연결 안 됨 — 잠시 뒤 다시';
  });

  sock = connect('control', {
    status(on) {
      document.body.classList.toggle('offline', !on);
      $('conn').classList.toggle('on', on);
      $('conn').lastElementChild.textContent = on ? '연결됨' : '재연결 중';
      if (!on) authed = false;
      enable();
    },
    message(msg) {
      if (msg.type === 'auth') {
        pinOn = !!msg.pin;
        if (msg.ok) {
          authed = true;
          via = msg.via;
          if (via === 'pin') store.set(pin);
          $('via').textContent = via === 'pin' ? '현장 PIN 으로 들어옴' : '';
          $('pin').value = '';
          $('pinerr').textContent = '';
          screen('app');
          draw();
          loadCues();
        } else if (!msg.via && pinOn && pin && !msg.reason) {
          sock.send({ type: 'auth', pin }); // 이 탭에서 맞혔던 PIN 으로 바로 (다시 붙을 때)
        } else {
          authed = false;
          if (msg.reason && pin) { store.set(''); pin = ''; }
          if (pinOn) { screen('pin'); $('pinerr').textContent = msg.reason || ''; } else screen('login');
        }
        enable();
      } else if (msg.type === 'snapshot') {
        Cue.set(msg);
        hung = msg.cue;
        pos = msg.pos;
        window.__pos = pos;
        draw();
      } else if (msg.type === 'state') {
        if (msg.cid === cid && msg.seq < seq) return;
        if (Cue.ok(msg.pos)) { pos = msg.pos; window.__pos = pos; draw(); }
      } else if (msg.type === 'follow') {
        follow = msg.follow;
        drawFollow();
      } else if (msg.type === 'denied') {
        toast(msg.reason || '거절됨');
        if (Cue.ok(msg.pos)) { pos = msg.pos; draw(); }
      } else if (msg.type === 'presence') {
        $('who').innerHTML = `보기 <b>${msg.view}</b>대${msg.control > 1 ? ` · 진행 ${msg.control}` : ''}`;
        window.__presence = msg;
      }
    },
    closed() { store.set(''); pin = ''; authed = false; setTimeout(() => sock.reconnectNow(), 500); },
  });
  window.__cue = sock;
  keepAwake();
})();
