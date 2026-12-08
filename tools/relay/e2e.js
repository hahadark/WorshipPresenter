// 리모컨 인터넷 중계 점검: 진짜 앱(개발 빌드)을 격리 자료로 띄우고, 휴대폰 크기 브라우저로 중계를 거쳐 넘겨 본다.
//   cargo run -p wp-core --example relay_seed -- <빈 폴더>
//   node tools/relay/e2e.js --exe target\debug\wp-app.exe --data <그 폴더> --out tmp\shots-relay [--base https://remote.ingonglab.com] [--wait-expire]
// --rotate x,y: 앱의 '새 번호' 단추 자리(창 1280x900 기준 점)를 20초 뒤에 눌러, 들어와 있던 휴대폰이 끊기는 것만 본다.
// --wait-expire: 앱을 끈 뒤 11분 기다려 방이 사라진 것까지 본다.
'use strict';
const os = require('os');
const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { open, sleep } = require('../webui/browser.js');

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const base = arg('--base', 'https://remote.ingonglab.com');
const out = path.resolve(arg('--out', 'tmp/shots-relay'));
const data = path.resolve(arg('--data'));
fs.mkdirSync(out, { recursive: true });
const rotate = (arg('--rotate', '') || '').split(',').filter(Boolean);
const statusFile = path.join(out, 'status.json');
const legacy = fs.mkdtempSync(path.join(os.tmpdir(), 'wp-legacy-'));
const status = () => { try { return JSON.parse(fs.readFileSync(statusFile, 'utf8')); } catch { return {}; } };
let failed = 0;
const check = (name, ok, extra = '') => { console.log((ok ? 'ok   ' : 'FAIL ') + name + (extra ? '  ' + extra : '')); if (!ok) failed++; };
async function until(f, ms = 15000) {
  const end = Date.now() + ms;
  while (Date.now() < end) { try { const v = await f(); if (v) return v; } catch { /* 아직 */ } await sleep(200); }
  return null;
}
const post = async body => (await fetch(base + '/api/join', { method: 'POST', body: JSON.stringify(body) })).status;
const login = code => `(() => { const p = document.getElementById('pin'); p.value = '${code}'; p.dispatchEvent(new Event('input', { bubbles: true })); return 1; })()`;
const seen = `(() => document.getElementById('main').hidden ? null : { text: document.getElementById('text').textContent, count: document.getElementById('count').textContent, next: document.getElementById('next').textContent, conn: document.getElementById('connText').textContent })()`;
const loginText = `document.getElementById('login').hidden ? '' : document.getElementById('loginErr').textContent`;

(async () => {
  try { fs.unlinkSync(statusFile); } catch { /* 없음 */ }
  const app = spawn(path.resolve(arg('--exe')), ['--data', data, '--search', 'x', '--item', '1', '--send',
    ...(rotate.length ? ['--tool', 'remote', '--win', '1280x900', '--input', `20 move ${rotate[0]} ${rotate[1]}; 20.3 down; 20.5 up`] : [])], {
    stdio: 'ignore', env: { ...process.env, WP_RELAY_STATUS: statusFile, WP_LEGACY_DATA: legacy, WP_SHOT_OFFSCREEN: '1' },
  });
  const b = await open(fs.mkdtempSync(path.join(os.tmpdir(), 'wp-relay-b-')));
  const phone = (url = base + '/') => b.page(url, { w: 390, h: 844 });
  try {
    check('앱이 중계에 연결', !!await until(() => status().state === 'online', 30000));
    const { code, room, ticket } = status();
    await sleep(4000); // 첫 송출이 끝날 때까지

    const p = await phone();
    await sleep(800);
    await p.shot(path.join(out, '01-code-entry.png'));
    await p.eval(login(code));
    const a = await until(async () => { const s = await p.eval(seen); return s && s.count && s; });
    check('예배 번호로 들어가 지금 화면이 보임', !!a, a ? a.count : '');
    check('PC 에 휴대폰 1대', !!await until(() => status().phones === 1));
    await p.shot(path.join(out, '02-before-next.png'));
    if (rotate.length) {
      check('새 번호 단추 → 번호가 바뀜', !!await until(() => status().code && status().code !== code, 30000));
      const gone = await until(() => p.eval(loginText), 20000);
      check('들어와 있던 휴대폰은 번호 화면으로', !!gone, gone || '');
      await p.shot(path.join(out, '12-new-code.png'));
      const old = await post({ code });
      check('옛 번호는 막힘', old === 401, 'HTTP ' + old);
      return;
    }
    let t0 = Date.now();
    await p.tapOn('#bNext');
    const n = await until(async () => { const s = await p.eval(seen); return s.count !== a.count && s; });
    check('다음', !!n, n ? `${a.count} → ${n.count} (${Date.now() - t0}ms)` : '');
    await sleep(500);
    await p.shot(path.join(out, '03-after-next.png'));
    t0 = Date.now();
    await p.tapOn('#bPrev');
    const v = await until(async () => { const s = await p.eval(seen); return s.count === a.count && s; });
    check('이전', !!v, v ? `→ ${v.count} (${Date.now() - t0}ms)` : '');
    await sleep(500);
    await p.shot(path.join(out, '04-after-prev.png'));

    const q = await phone(`${base}/#r=${room}&k=${ticket}`);
    check('QR 주소로 들어감', !!await until(async () => { const s = await q.eval(seen); return s && s.count; }));
    check('쓴 QR 은 바뀜', !!await until(() => status().ticket && status().ticket !== ticket));
    await q.shot(path.join(out, '05-qr.png'));
    const q2 = await phone(`${base}/#r=${room}&k=${ticket}`);
    const used = await until(() => q2.eval(loginText));
    check('이미 쓴 QR 은 막힘', !!used, used || '');
    await q2.shot(path.join(out, '06-used-qr.png'));
    await q.close(); await q2.close();

    const w = await phone();
    await sleep(600);
    await w.eval(login(code === '111111' ? '222222' : '111111'));
    const wrong = await until(() => w.eval(loginText));
    check('틀린 번호는 막힘', !!wrong, wrong || '');
    await w.shot(path.join(out, '07-wrong-code.png'));

    app.kill();
    check('PC 를 끄면 휴대폰에 끊김 표시', !!await until(() => p.eval(`!document.getElementById('lost').hidden`), 20000));
    await p.shot(path.join(out, '08-pc-off.png'));
    const st = await post({ code });
    check('PC 가 끊긴 뒤 번호로 못 들어감', st === 503, 'HTTP ' + st);
    await w.eval(login(code));
    const off = await until(() => w.eval(loginText));
    check('PC 가 끊긴 뒤 휴대폰 화면', !!off, off || '');
    await w.shot(path.join(out, '09-join-after-pc-off.png'));

    if (process.argv.includes('--wait-expire')) {
      console.log('방이 사라지기를 11분 기다림…');
      await sleep(11 * 60 * 1000);
      const c = await post({ code });
      const t = await post({ room, ticket: status().ticket });
      check('사라진 방: 번호', c === 401, 'HTTP ' + c);
      check('사라진 방: QR', t === 410, 'HTTP ' + t);
      const gone = await until(() => p.eval(loginText), 20000);
      check('들어와 있던 휴대폰은 번호 화면으로', !!gone, gone || '');
      await p.shot(path.join(out, '10-room-expired.png'));
    }
  } finally {
    try { app.kill(); } catch { /* 끝남 */ }
    b.close();
    try { fs.unlinkSync(statusFile); } catch { /* 없음 */ }
    process.exitCode = failed ? 1 : 0;
    setTimeout(() => process.exit(), 500);
  }
  process.exit(failed ? 1 : 0);
})().catch(e => { console.error(e); process.exit(1); });
