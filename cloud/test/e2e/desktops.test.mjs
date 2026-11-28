// 점검 3: 설치판 두 대(예배당 PC · 사무실 PC)가 같은 교회에 붙어도 서로 밀어내지 않는다.
// 먼저 붙은 쪽이 송출 주체, 뒤에 온 다른 PC 는 대기(화면 자료가 출력에 닿지 않음) — 주체가 떠나면 대기가 이어받는다.
// 같은 PC 가 다시 붙은 것(끊긴 줄 모르고 남은 앞 연결)은 바꾼다.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fakeBridge, login, socket } from './helpers.mjs';

const render = (box, tag) => box.send({ t: 'render', client: 'main', data: { version: tag, tag } });
const gotRender = (viewer, tag, ms = 3000) => viewer.next(m => m && m.t === 'render' && m.data?.tag === tag, ms);

test('다른 PC 의 설치판은 대기로 붙고, 먼저 붙은 설치판이 송출을 지킨다 (서로 밀어내지 않음)', { timeout: 30_000 }, async () => {
  const output = await login('output');
  const a = await fakeBridge({ device: 'pc-sanctuary' });
  assert.equal(a.ready.standby, false);
  const viewer = socket('/events?client=main', { cookie: output });
  await viewer.opened;
  await viewer.next('hello');
  render(a, 'a1');
  await gotRender(viewer, 'a1');

  // 사무실 PC 가 붙음 → 대기, 예배당 PC 는 끊기지 않음
  const b = await fakeBridge({ device: 'pc-office' });
  assert.equal(b.ready.standby, true, '뒤에 온 다른 PC 는 대기');
  assert.equal(b.ready.active.source, 'desktop');
  render(b, 'b1');
  await assert.rejects(gotRender(viewer, 'b1', 800), /오지 않음/, '대기 중인 설치판 화면은 출력에 가지 않는다');
  await new Promise(r => setTimeout(r, 300));
  assert.equal(a.closed, null, '먼저 붙은 설치판이 끊기면 안 됨');
  render(a, 'a2');
  await gotRender(viewer, 'a2');

  // 예배당 PC 가 떠나면 → 사무실 PC 가 이어받고 전부 다시 (sync)
  await a.close();
  await b.next('active');
  await b.next('sync');
  render(b, 'b2');
  await gotRender(viewer, 'b2');

  // 예배당 PC 가 다시 와도 이제는 대기 (먼저 붙은 쪽이 이긴다 — 1분마다 번갈아 바뀌지 않음)
  const a2 = await fakeBridge({ device: 'pc-sanctuary' });
  assert.equal(a2.ready.standby, true);
  // 같은 PC(사무실) 가 다시 붙으면 앞 연결을 바꾼다
  const b2 = await fakeBridge({ device: 'pc-office' });
  assert.equal(b2.ready.standby, false);
  assert.equal((await b.waitClose()).code, 4001);
  render(b2, 'b3');
  await gotRender(viewer, 'b3');
  await Promise.all([viewer.close(), a2.close(), b2.close()]);
});
