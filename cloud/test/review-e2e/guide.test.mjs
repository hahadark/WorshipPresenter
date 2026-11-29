// 웹판 안내 (2026-11-29): /help 는 로그인한 사람 누구나 · 주인 화면 처음 안내 · 조작 화면 열기 · 설치판이 붙은 적 (deskSeen)
import test from 'node:test';
import assert from 'node:assert/strict';
import { login, req, fakeBridge, sleep } from '../e2e/helpers.mjs';

test('/help: 로그인 안 하면 로그인 화면으로 · 주인 · 출력 열쇠 · 리모컨 쿠키는 열림', async () => {
  const anon = await req('/help');
  assert.equal(anon.status, 302);
  assert.match(anon.headers.get('location') || '', /\/login\?next=%2Fhelp/);
  for (const role of ['owner', 'output']) {
    const r = await req('/help', { cookie: await login(role) });
    assert.equal(r.status, 200, role);
    assert.match(r.text, /쓰는 법/);
    assert.match(r.text, /따로<\/b> 돕니다/);
    assert.match(r.headers.get('content-security-policy') || '', /default-src 'self'/);
  }
});

test('주인 화면: 처음 안내 · 맨 앞 조작 화면 열기 · 송출 상태 (설치판 연결 구획 이름 없음) · deskSeen', async () => {
  const owner = await login('owner');
  const p = await req('/owner', { cookie: owner });
  assert.equal(p.status, 200);
  assert.match(p.text, /id="open-control" href="\/control\/"/);
  assert.ok(p.text.indexOf('id="open-control"') < p.text.indexOf('예배당 화면</a>'), '조작 화면이 맨 앞');
  assert.match(p.text, /<script src="\/cloud\/guide\.js"><\/script>/);
  assert.match(p.text, /<h2>송출 상태<\/h2>/);
  assert.doesNotMatch(p.text, /<h2>설치판 연결<\/h2>/);
  const bridge = await fakeBridge();
  await sleep(200);
  const room = await req('/api/v1/room', { cookie: owner });
  assert.ok(room.json.deskSeen > 0, '설치판이 붙으면 deskSeen 을 적는다');
  await bridge.close();
});
