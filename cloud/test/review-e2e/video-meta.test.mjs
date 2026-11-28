// 점검 17번 세 번째 확인(11/29): 출력 열쇠의 videoMeta 가 송출 주체(코어)의 길이를 바꿔 영상을 일찍 넘기거나 자동 넘김을 멈추던 것.
// recheck.test.mjs 17번은 가짜 설치판이 길이를 바꾸지 않아 이것을 못 잡았다 → 여기 가짜 설치판은 실제 코어(trackb.rs)처럼 군다:
//   받은 videoMeta 의 길이를 기억해 다음 render 의 video.duration 으로 싣고, videoEnded 는 '위치 + 3 < 길이' 면 무시 (길이 = 기억한 것 → 없으면 알림의 것).
//   '이 PC 출력이 잰 길이'(trusted)가 있으면 클라우드에서 온 길이로 바꾸지 않는다 — 고친 코어와 같게 (고치기 전 코어는 늘 마지막 값으로 바꿈: BEFORE=1)
import test from 'node:test';
import assert from 'node:assert/strict';
import { login, socket, fakeBridge, sleep } from '../e2e/helpers.mjs';

async function coreLike({ trusted = 0 } = {}) {
  const bridge = await fakeBridge();
  const st = { key: '', start: 0, offset: 0, duration: trusted || 0, trusted: !!trusted, advanced: [], version: 1 };
  const pos = () => st.offset + (Date.now() - st.start) / 1000;
  const render = () => bridge.send({ t: 'render', client: 'main', data: { version: st.version++, hasLive: true, slide: { kind: 'video' }, template: {}, video: { key: st.key, playing: true, offset: pos(), at: Date.now(), now: Date.now(), ...(st.duration ? { duration: st.duration } : {}) } } });
  bridge.ws.on('message', (data, isBinary) => {
    if (isBinary) return;
    let m; try { m = JSON.parse(data.toString()); } catch { return; }
    if (m.t !== 'cmd' || m.args?.key !== st.key) return;
    const d = Number(m.args.duration) || 0;
    if (m.cmd === 'videoMeta' && d > 0 && (process.env.BEFORE === '1' || !st.trusted)) { st.duration = d; render(); }
    if (m.cmd === 'videoEnded') {
      const len = st.duration || d;
      if (len > 0 && pos() + 3 < len) return; // 코어: 한참 남았는데 끝남 → 무시
      st.advanced.push(pos());
    }
  });
  return { bridge, st, play: (key, offset = 0) => { st.key = key; st.start = Date.now(); st.offset = offset; render(); } };
}

test('17번 세 번째: 출력 열쇠가 짧은 길이(3초)를 알려도 300초 영상을 1.5초에 넘기지 못함', async () => {
  const cookie = await login('output');
  const { bridge, st, play } = await coreLike();
  play('s1');
  await sleep(150);
  const legit = socket('/events?client=main', { cookie }); await legit.opened; await legit.next('render');
  const evil = socket('/events?client=main', { cookie }); await evil.opened; await evil.next('render');
  legit.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 's1', duration: 300 } });
  await sleep(200);
  evil.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 's1', duration: 3 } });
  await sleep(1500);
  evil.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 's1', duration: 3 } });
  await sleep(500);
  assert.deepEqual(st.advanced, [], `일찍 넘어가지 않음 (코어 길이 ${st.duration})`);
  assert.equal(st.duration, 300, '송출 주체의 길이는 진짜 출력의 300');
  for (const s of [legit, evil]) await s.close();
  await bridge.close();
});

test('17번 세 번째: 이 PC 출력이 잰 길이(120)가 있으면 출력 열쇠가 6시간을 알려도 끝에서 넘어감', async () => {
  const cookie = await login('output');
  const { bridge, st, play } = await coreLike({ trusted: 120 });
  play('s2', 0);
  await sleep(150);
  const legit = socket('/events?client=main', { cookie }); await legit.opened; await legit.next('render');
  const evil = socket('/events?client=main', { cookie }); await evil.opened; await evil.next('render');
  evil.send({ t: 'cmd', cmd: 'videoMeta', args: { key: 's2', duration: 6 * 3600 } });
  await sleep(300);
  play('s2', 119); // 끝 가까이로
  await legit.next(m => m.t === 'render' && m.data.video?.offset >= 118, 3000);
  legit.send({ t: 'cmd', cmd: 'videoEnded', args: { key: 's2', duration: 120 } });
  await sleep(500);
  assert.equal(st.advanced.length, 1, `끝에서 한 번 넘어감 (코어 길이 ${st.duration})`);
  for (const s of [legit, evil]) await s.close();
  await bridge.close();
});
