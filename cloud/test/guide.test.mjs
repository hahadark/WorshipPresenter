// 웹판 안내 (2026-11-29): 주인 화면 '송출 상태' 글이 조건대로 보이고 숨는지 (client/guide.js)
import test from 'node:test';
import assert from 'node:assert/strict';
await import('../client/guide.js'); // 브라우저 스크립트 — globalThis.WPGuide 에 둔다
const G = globalThis.WPGuide;

test('설치판이 이 교회에 붙은 적이 없으면 설치판 이야기는 접어 두고 "켜세요" 같은 말이 없다', () => {
  const h = G.roomHtml({ ok: true, online: false, source: null, viewers: [], deskSeen: 0 });
  assert.match(h, /<details class="desk"/);
  assert.match(h, /지금 설치판 2\.2\.0 에는 아직 없음/);
  assert.doesNotMatch(h, /설치판 연결됨|클라우드 연결 에서 켜세요|설치판이 연결되어 있지 않습니다/);
  assert.match(h, /조작 화면 열기/);
});

test('웹 조작 화면이 송출 중이면 웹이라고 · 설치판이 송출 중이면 설치판이라고', () => {
  assert.match(G.roomHtml({ online: true, source: 'web', since: 1, viewers: [{ client: 'main' }], deskSeen: 0 }), /웹 조작 화면이 송출 중[\s\S]*예배당 1/);
  const d = G.roomHtml({ online: true, source: 'desktop', app: 'WorshipPresenter 2.3', since: 1, viewers: [], deskSeen: 5 });
  assert.match(d, /교회 PC 의 설치판이 클라우드로 송출 중/);
  assert.doesNotMatch(d, /<details/);
  assert.match(G.roomHtml({ online: false, viewers: [], deskSeen: 5 }), /붙은 적이 있습니다/);
});

test('바깥 글은 esc · 처음 안내는 한 번 (닫으면 기억)', () => {
  assert.doesNotMatch(G.roomHtml({ online: true, source: 'desktop', app: '<img src=x>', viewers: [] }), /<img/);
  const store = new Map();
  const ls = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) };
  assert.equal(G.seen(ls), false);
  G.markSeen(ls);
  assert.equal(G.seen(ls), true);
  assert.match(G.tipsHtml(), /href="\/help"/);
});
