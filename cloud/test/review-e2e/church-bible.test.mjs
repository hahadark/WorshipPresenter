// 교회 기본 성경 번역본 (2026-11-29): 교회 설정 문서 settings/church 의 bibleVersion 을 번역본 목록 맨 앞에 default:true 로.
// 웹 조작 화면은 처음 받는 번역본을 현재로 삼았는데(이름 순서 → NIV 가 먼저), 이제 교회 기본을 따른다 (web/bible.rs).
import test from 'node:test';
import assert from 'node:assert/strict';
import { BASE, login, req } from '../e2e/helpers.mjs';

const W = { 'x-worshipcue': '1', origin: BASE };
const run = Date.now().toString(36).slice(-5).toUpperCase();

test('교회 기본 번역본이 목록 맨 앞 · default:true (없으면 이름 순서 그대로)', async () => {
  const owner = await login('owner');
  const a = `AAA${run}`, z = `ZZZ${run}`;
  try { await body(owner, a, z); } finally {
    for (const id of [a, z]) await req(`/api/v1/bible/versions/${id}`, { method: 'DELETE', cookie: owner, headers: W });
  }
});

async function body(owner, a, z) {
  for (const [id, name] of [[a, 'A 시험 번역'], [z, '하 시험 번역']]) {
    assert.equal((await req(`/api/v1/bible/versions/${id}`, { method: 'PUT', cookie: owner, headers: W, body: { name, language: 'ko', licenseNote: '시험' } })).status, 201);
  }
  const ids = async () => (await req('/api/v1/bible/versions', { cookie: owner })).json.versions;
  const put = (p, rev) => req('/api/v1/documents/settings/church', { method: 'PUT', cookie: owner, headers: { ...W, 'if-match': String(rev || 0) }, body: p });
  // 앞 실행이 남긴 기본을 먼저 지운다
  let cur = await req('/api/v1/documents/settings/church', { cookie: owner });
  const payload = cur.status === 200 && !cur.json.deleted ? { ...cur.json.payload } : {};
  delete payload.bibleVersion;
  let r = await put(payload, cur.status === 200 ? cur.json.revision : 0);
  assert.ok([200, 201].includes(r.status), r.text);
  let v = await ids();
  assert.ok(!v.some(x => x.default), '기본을 정하지 않으면 default 없음');
  // 교회 설정에 기본 번역본
  r = await put({ ...payload, bibleVersion: z }, r.json.revision);
  assert.ok([200, 201].includes(r.status), r.text);
  v = await ids();
  assert.equal(v[0].id, z, '기본이 맨 앞');
  assert.equal(v[0].default, true);
  assert.equal(v.filter(x => x.default).length, 1);
  // 없는 번역본을 적으면 무시
  r = await put({ ...payload, bibleVersion: 'NOPE' }, r.json.revision);
  assert.ok(!(await ids()).some(x => x.default));
  // 정리: 설정 되돌리기 (번역본은 finally 에서 지움)
  await put(payload, r.json.revision);
}
