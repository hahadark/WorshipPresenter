// 끝에서 끝: 안전한 성경 넣기 (2026-11-30 점검 S1 · S2 · V7). 로컬 클라우드(wrangler dev · 로컬 D1)에 두 넣기 도구를 실제로 돌린다.
//  - scripts/bible-upload.mjs (클라우드 주소로): 책 하나가 실패해도 웹 조작 화면이 보는 번역본(목록 줄 importedAt:verses · 책 본문)이 그대로
//  - scripts/bible-import.mjs --local (D1 에 바로): SQL 이 중간에 실패해도 그대로, 처음 넣는 번역본은 끝나기 전에 목록에 없음
// 본문은 지어낸 글 (fixture.mjs). 원격 D1 에는 넣지 않는다.
import test, { after } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BASE, CHURCH, cred, login, req } from '../e2e/helpers.mjs';
import { makeBibleDb, verseText } from './fixture.mjs';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const W = { 'x-worshipcue': '1', origin: BASE };
const run = Date.now().toString(36).slice(-5).toUpperCase();
const UP = `SAFEUP${run}`, DIRECT = `SAFED${run}`, FRESH = `SAFEN${run}`;
const dir = mkdtempSync(join(tmpdir(), 'wp-bible-safe-e2e-'));
let owner;

after(async () => {
  owner ||= await login('owner');
  for (const id of [UP, DIRECT, FRESH]) await req(`/api/v1/bible/versions/${id}`, { method: 'DELETE', cookie: owner, headers: W });
  rmSync(dir, { recursive: true, force: true });
});

/** 견본 db (tag 로 판을 가름). broken: 'long' = 45권 한 절을 4001자로 (서버 checkBook 이 거절), 'dup' = 같은 절을 두 번 (D1 PRIMARY KEY 로 실패) */
function db(id, tag, broken = null) {
  const file = join(dir, `${id}-${tag}-${broken || 'ok'}.db`);
  if (broken === 'dup') {
    const d = new DatabaseSync(file); // UNIQUE 없는 옛 db 모양
    d.exec('CREATE TABLE BibleVersions (id TEXT, name TEXT, language TEXT, copyright TEXT, license TEXT, verse_count INTEGER); CREATE TABLE BibleVerses (version_id TEXT, book_id INTEGER, chapter INTEGER, verse INTEGER, text TEXT);');
    d.prepare('INSERT INTO BibleVersions VALUES (?, ?, ?, ?, ?, ?)').run(id, `견본 ${tag}`, 'ko', '지어낸 본문', '', 0);
    for (const b of [1, 19, 43, 45]) for (let c = 1; c <= 20; c++) for (let v = 1; v <= 20; v++) d.prepare('INSERT INTO BibleVerses VALUES (?, ?, ?, ?, ?)').run(id, b, c, v, verseText(tag, b, c, v) + ' 길게 '.repeat(20));
    d.prepare('INSERT INTO BibleVerses VALUES (?, ?, ?, ?, ?)').run(id, 45, 20, 20, '같은 절을 한 번 더');
    d.close();
    return file;
  }
  makeBibleDb(file, [{ id, name: `견본 ${tag}`, language: 'ko', tag }]);
  if (broken === 'long') { const d = new DatabaseSync(file); d.prepare('UPDATE BibleVerses SET text = ? WHERE version_id = ? AND book_id = 45 AND chapter = 8 AND verse = 1').run('가'.repeat(4001), id); d.close(); }
  return file;
}
const tool = (name, ...a) => {
  const r = spawnSync(process.execPath, [join(cloud, 'scripts', name), ...a], { cwd: cloud, encoding: 'utf8', env: { ...process.env, WRANGLER_SEND_METRICS: 'false' } });
  return { code: r.status, out: r.stdout, err: r.stderr };
};
const upload = (file, id, ...more) => tool('bible-upload.mjs', '--base', BASE, '--church', CHURCH, '--owner-secret', cred('owner').secret, '--db', file, '--version', id, '--license-ok', ...more);
const direct = (file, id, ...more) => tool('bible-import.mjs', '--db', file, '--version', id, '--church', CHURCH, '--local', '--quiet', ...more);

/** 웹 조작 화면이 보는 것: 목록 줄 · 책 본문 (web/bible.rs 가 부르는 길 그대로) · 장절 */
async function view(id) {
  owner ||= await login('owner');
  const list = (await req('/api/v1/bible/versions', { cookie: owner })).json.versions;
  const v = list.find(x => x.id === id) || null;
  const book = async b => {
    const r = await req(`/api/v1/control/bible/book?version=${id}&book=${b}`, { cookie: owner });
    return r.status === 200 ? r.json.verses.length : r.status;
  };
  const p = await req(`/api/v1/bible/passage?version=${id}&ref=${encodeURIComponent('요3:16')}`, { cookie: owner });
  return { row: v && { verses: v.verses, importedAt: v.importedAt }, john: p.status === 200 ? p.json.passage.verses[0].text : p.status, b1: await book(1), b43: await book(43), b45: await book(45) };
}

test('넣기 도구(클라우드 주소): 책 하나가 실패해도 보이는 번역본 그대로 → 다시 넣으면 한 번에 바뀜 → --only 는 그 책만', { timeout: 180_000 }, async () => {
  let r = upload(db(UP, 'A'), UP);
  assert.equal(r.code, 0, r.err + r.out);
  const a = await view(UP);
  assert.ok(a.row && a.row.verses === 247, JSON.stringify(a));
  assert.equal(a.john, verseText('A', 43, 3, 16));

  // 45권에서 서버가 거절 (앞 책들은 넣는 중 칸에 들어간 뒤)
  r = upload(db(UP, 'B', 'long'), UP);
  assert.equal(r.code, 2, r.out);
  assert.match(r.err, /45권 실패 400/); assert.match(r.err, /그대로/);
  assert.deepEqual(await view(UP), a, '목록 줄(보관본 stamp) · 책 본문 · 장절이 그대로');

  r = upload(db(UP, 'B'), UP);
  assert.equal(r.code, 0, r.err + r.out);
  const b = await view(UP);
  assert.equal(b.john, verseText('B', 43, 3, 16));
  assert.equal(b.row.verses, 247); assert.ok(b.row.importedAt > a.row.importedAt);
  assert.deepEqual([b.b1, b.b43, b.b45], [a.b1, a.b43, a.b45]);

  r = upload(db(UP, 'C'), UP, '--only', '43');
  assert.equal(r.code, 0, r.err + r.out);
  const c = await view(UP);
  assert.equal(c.john, verseText('C', 43, 3, 16));
  assert.equal(c.row.verses, 247, '절 수 그대로 (43권만 바뀜)');
  const gen = await req(`/api/v1/bible/passage?version=${UP}&ref=${encodeURIComponent('창1:1')}`, { cookie: owner });
  assert.equal(gen.json.passage.verses[0].text, verseText('B', 1, 1, 1), '1권은 앞 판 그대로');
});

test('넣기 도구(D1 에 바로 --local): SQL 이 중간에 실패해도 그대로 → 다시 넣으면 바뀜', { timeout: 300_000 }, async () => {
  let r = direct(db(DIRECT, 'A'), DIRECT);
  assert.equal(r.code, 0, r.err + r.out);
  const a = await view(DIRECT);
  assert.equal(a.row.verses, 247); assert.equal(a.john, verseText('A', 43, 3, 16));

  // 같은 절이 두 번 → 뒤쪽 SQL 파일에서 D1 이 거절 (앞 파일들은 넣는 중 칸에 들어간 뒤)
  r = direct(db(DIRECT, 'B', 'dup'), DIRECT, '--max-file', '60000');
  assert.notEqual(r.code, 0, r.out);
  assert.match(r.err, /넣는 중 \d+\/\d+ 실패/); assert.match(r.err, /그대로/);
  assert.match(r.out, /1\/\d+ 넣음/, '실패 전에 앞 파일은 들어갔음');
  assert.deepEqual(await view(DIRECT), a, '목록 줄 · 책 본문 · 장절이 그대로');

  r = direct(db(DIRECT, 'C'), DIRECT);
  assert.equal(r.code, 0, r.err + r.out);
  const c = await view(DIRECT);
  assert.equal(c.john, verseText('C', 43, 3, 16)); assert.equal(c.row.verses, 247); assert.ok(c.row.importedAt > a.row.importedAt);
});

test('넣기 도구(D1 에 바로 --local): 처음 넣는 번역본이 중간에 실패하면 목록에 나타나지 않음', { timeout: 180_000 }, async () => {
  const r = direct(db(FRESH, 'A', 'dup'), FRESH, '--max-file', '60000');
  assert.notEqual(r.code, 0, r.out);
  assert.match(r.out, /처음 넣는 번역본/);
  const v = await view(FRESH);
  assert.equal(v.row, null, '목록에 없음');
  assert.equal(v.b43, 404, '책 본문 길도 없음');
});
