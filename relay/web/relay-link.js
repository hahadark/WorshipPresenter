/* 인터넷 중계용 연결: remote.js 가 부르는 /r/state · /r/do 를 중계 WebSocket 으로 바꿔 준다.
 * 화면과 단추는 같은 와이파이 리모컨(remote.js) 그대로. wpweb.js 다음, remote.js 앞에서 부른다.
 */
(function () {
  'use strict';
  var W = window.WPW;
  var request = W.request, session = W.session, t0 = W.t;
  var KEY = 'wp-relay';
  var sess = null;        // { room, token }
  var link = null;        // QR 로 들어온 { room, ticket }
  var ws = null, state = null, gotAt = 0, retryAt = 0, revoked = false, seq = 0, pinger = 0;
  var waiting = [], acks = {};

  try { sess = JSON.parse(session(KEY) || 'null'); } catch (_) { sess = null; }

  var q = new URLSearchParams(location.hash.slice(1));
  if (q.get('r') && q.get('k')) {
    link = { room: q.get('r'), ticket: q.get('k') };
    drop();
    session('wc-pin', '000000');   // remote.js 가 바로 연결을 시도하게
    try { history.replaceState(null, '', location.pathname); } catch (_) { /* 무시 */ }
  }

  // '화면 구성 계속 쓰기'는 설정을 바꾸는 일이라 중계에서는 없다
  var css = document.createElement('style');
  css.textContent = 'label.hold{display:none}';
  document.head.appendChild(css);
  var hint = document.getElementById('scHint');
  if (hint) {
    hint.textContent = t0('누르면 다음 순서로 넘어갈 때까지만 바뀝니다.', 'A tap lasts until the next item.');
    hint.removeAttribute('data-en');
  }

  // remote.js 의 PIN · 같은 Wi-Fi 안내를 예배 번호 · 인터넷 안내로
  W.t = function (ko, en) {
    if (ko.indexOf('같은 Wi-Fi') >= 0) {
      return t0('PC 가 인터넷에 연결되어 있고, 연결 → 휴대폰 리모컨의 인터넷 중계가 켜져 있는지 확인하세요.', 'Check that the PC is online and Internet relay is on under Connect → Phone remote.');
    }
    if (ko.indexOf('조작 PC 에서 새 PIN') >= 0) {
      return t0('QR 이 지났거나 번호가 바뀌었습니다. 연결 → 휴대폰 리모컨 창의 새 QR 을 찍거나 번호를 넣어 주세요.', 'The QR or number is out of date. Scan the new QR or enter the number from Connect → Phone remote.');
    }
    return t0(
      ko.replace(/PIN 이/g, '예배 번호가').replace(/PIN 을/g, '예배 번호를').replace(/PIN/g, '예배 번호'),
      en.replace(/PINs/g, 'service numbers').replace(/PIN/g, 'service number'));
  };

  W.session = function (k, v) {
    if (k === 'wc-pin' && v === null) drop();
    return session(k, v);
  };

  function drop() {
    sess = null;
    state = null;
    session(KEY, null);
    if (ws) { var old = ws; ws = null; try { old.close(); } catch (_) { /* 무시 */ } }
    clearInterval(pinger);
  }

  var OFF = { ok: false, network: true, status: 0 };

  function join(pin) {
    var body = link || { code: pin };
    return request('/api/join', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }, 6000).then(function (r) {
      if (r.ok) {
        link = null;
        revoked = false;
        sess = { room: r.room, token: r.token };
        session(KEY, JSON.stringify(sess));
        return null;
      }
      if (r.status === 429) return { ok: false, status: 429 };
      if (r.status === 401 || r.status === 410) { link = null; return { ok: false, status: 401 }; }
      return OFF;
    });
  }

  function settle() {
    var list = waiting;
    waiting = [];
    list.forEach(function (f) { f(); });
  }

  function open() {
    if (ws || !sess || Date.now() < retryAt) return;
    retryAt = Date.now() + 3000;
    var s = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/api/phone?room=' + encodeURIComponent(sess.room), ['wp1', sess.token]);
    ws = s;
    s.onmessage = function (e) {
      if (ws !== s || e.data === 'pong') return;
      var m;
      try { m = JSON.parse(e.data); } catch (_) { return; }
      if (m.t === 'end') { ended(m.code); try { s.close(); } catch (_) { /* 무시 */ } }
      else if (m.t === 'state') { state = m.d; gotAt = Date.now(); retryAt = 0; settle(); }
      else if (m.t === 'res' && acks[m.id]) { acks[m.id]({ ok: !!m.ok, status: 200, error: m.error }); delete acks[m.id]; }
    };
    function ended(code) {
      if (ws !== s) return;
      ws = null;
      state = null;
      clearInterval(pinger);
      if (code === 4001) { revoked = true; sess = null; session(KEY, null); retryAt = 0; }
      Object.keys(acks).forEach(function (k) { acks[k](OFF); delete acks[k]; });
      settle();
    }
    s.onclose = function (e) { ended(e.code); };
    clearInterval(pinger);
    pinger = setInterval(function () { if (ws && ws.readyState === 1) ws.send('ping'); }, 30000);
  }

  // 마지막으로 받은 상태. 도는 타이머는 지난 시간만큼 뺀다 (remote.js 는 받을 때마다 새 것으로 본다)
  function snapshot() {
    var s = JSON.parse(JSON.stringify(state));
    var tm = s.stage && s.stage.timer;
    if (tm && tm.running) tm.remaining -= Date.now() - gotAt;
    s.ok = true;
    s.status = 200;
    return s;
  }

  function getState(pin, ms) {
    if (revoked) { revoked = false; return Promise.resolve({ ok: false, status: 401 }); }
    var first = sess ? Promise.resolve(null) : join(pin);
    return first.then(function (err) {
      if (err) return err;
      if (state) return snapshot();
      open();
      if (!ws) return OFF;
      return new Promise(function (resolve) {
        var timer = setTimeout(function () { done(); }, ms);
        function done() {
          clearTimeout(timer);
          if (revoked) { revoked = false; resolve({ ok: false, status: 401 }); }
          else resolve(state ? snapshot() : OFF);
        }
        waiting.push(done);
      });
    });
  }

  function send(body, ms) {
    if (!ws || ws.readyState !== 1 || !state) return Promise.resolve(OFF);
    var d = JSON.parse(body);
    delete d.pin;
    var id = ++seq;
    return new Promise(function (resolve) {
      var timer = setTimeout(function () { delete acks[id]; resolve(OFF); }, ms);
      acks[id] = function (r) { clearTimeout(timer); resolve(r); };
      ws.send(JSON.stringify({ t: 'do', id: id, d: d }));
    });
  }

  W.request = function (url, options, ms) {
    if (url.indexOf('/r/state') === 0) return getState(new URLSearchParams(url.split('?')[1] || '').get('pin') || '', ms || 5000);
    if (url === '/r/do') return send(options.body, ms || 6000);
    return request(url, options, ms);
  };
})();
