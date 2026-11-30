// 넣기 도구 scripts/bible-upload.mjs — 안전한 넣기 (2026-11-30 점검 S2 · V7): 서버 번역본을 먼저 비우는 요청(번역본 PUT)을
// 안전한 길에서는 보내지 않고, 책 하나라도 실패하면 바꾸기(commit)를 부르지 않는다. 배포 전 서버 · 드라이브 교회에서는 옛 길로 몰래 가지 않는다.
// 서버 흉내(로컬 HTTP)만 — 원격 · 실제 번역본 없음. 실제 서버(wrangler dev)와 함께 도는 시험은 test/data-e2e/bible-safe-import.test.mjs.
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
const tool = join(cloud, 'scripts', 'bible-upload.mjs');
const V = '/api/v1/bible/versions/SYNTH';

function sampleDb(dir, books = [1, 43, 45]) {
  const file = join(dir, 'bible.db');
  const db = new DatabaseSync(file);
  db.exec('CREATE TABLE BibleVersions(id TEXT, name TEXT, language TEXT, verse_count INTEGER); CREATE TABLE BibleVerses(version_id TEXT, book_id INTEGER, chapter INTEGER, verse INTEGER, text TEXT); CREATE TABLE BibleHeadings(version_id TEXT, book_id INTEGER, chapter INTEGER, verse INTEGER, text TEXT);');
  db.prepare('INSERT INTO BibleVersions VALUES (?,?,?,?)').run('SYNTH', '합성 번역본', 'ko', books.length * 2);
  for (const b of books) for (const v of [1, 2]) db.prepare('INSERT INTO BibleVerses VALUES (?,?,?,?,?)').run('SYNTH', b, 1, v, `지어낸 ${b}권 1:${v}`);
  db.close();
  return file;
}

/** mode: 'safe'(새 서버) | 'old'(배포 전 — stage 길 없음) | 'drive'(무료 교회). failBook: 그 책 PUT 에 500 */
async function withServer({ mode = 'safe', failBook = null, books } = {}, fn) {
  const dir = mkdtempSync(join(tmpdir(), 'wp-bible-up-test-'));
  const s = { calls: [], bodies: {} };
  const server = createServer(async (req, res) => {
    let body = '';
    for await (const c of req) body += c;
    const key = `${req.method} ${req.url}`;
    s.calls.push(key);
    try { s.bodies[key] = JSON.parse(body); } catch { /* 없음 */ }
    res.setHeader('content-type', 'application/json');
    const send = (st, j) => { res.statusCode = st; res.end(JSON.stringify(j)); };
    if (req.url === '/auth/login') { res.setHeader('set-cookie', 'wp_session=synthetic'); return send(200, { ok: true }); }
    if (key === `POST ${V}/stage`) {
      if (mode === 'old') return send(404, { ok: false, error: '없는 주소입니다.' });
      if (mode === 'drive') return send(501, { ok: false, error: '드라이브 교회', code: 'stage_unsupported' });
      return send(200, { ok: true, stage: 'replace' });
    }
    const m = req.url.match(/^\/api\/v1\/bible\/versions\/SYNTH\/books\/(\d+)(\?stage=1)?$/);
    if (req.method === 'PUT' && m) {
      if (Number(m[1]) === failBook) return send(500, { ok: false, error: '합성 실패' });
      const n = JSON.parse(body).chapters.reduce((a, c) => a + c.length, 0);
      return send(200, { ok: true, verses: n, staged: !!m[2] });
    }
    if (key === `POST ${V}/commit`) return send(200, { ok: true, verses: 99, importedAt: 1, replaced: 'all' });
    if (key === `PUT ${V}`) return send(201, { ok: true });
    return send(404, {});
  });
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${server.address().port}`;
  const db = sampleDb(dir, books);
  const run = extra => new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [tool, '--db', db, '--base', base, '--church', 'synthetic', '--version', 'SYNTH', '--license-ok', ...extra],
      { env: { ...process.env, WP_OWNER_SECRET: 'synthetic-local-only' }, stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '', err = '';
    child.stdout.on('data', d => { out += d; }); child.stderr.on('data', d => { err += d; });
    child.on('error', reject); child.on('exit', code => resolve({ code, out, err }));
  });
  try { await fn({ s, run }); }
  finally { await new Promise(r => server.close(r)); rmSync(dir, { recursive: true, force: true }); }
}
const destructive = s => s.calls.filter(c => c === `PUT ${V}` || /^PUT .*\/books\/\d+$/.test(c));

test('전체 넣기: stage → 책마다 ?stage=1 → commit(expectVerses). 번역본을 비우는 PUT 은 없음', () => withServer({}, async ({ s, run }) => {
  const r = await run([]);
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(s.calls, ['POST /auth/login', `POST ${V}/stage`, `PUT ${V}/books/1?stage=1`, `PUT ${V}/books/43?stage=1`, `PUT ${V}/books/45?stage=1`, `POST ${V}/commit`]);
  assert.deepEqual(s.bodies[`POST ${V}/commit`], { name: '합성 번역본', language: 'ko', licenseNote: '', expectVerses: 6 });
}));

test('책 하나가 실패하면 commit 을 부르지 않고 멈춤 (서버 번역본은 그대로라고 알림)', () => withServer({ failBook: 43 }, async ({ s, run }) => {
  const r = await run([]);
  assert.equal(r.code, 2);
  assert.match(r.err, /43권 실패 500/); assert.match(r.err, /그대로/);
  assert.ok(!s.calls.includes(`POST ${V}/commit`));
  assert.deepEqual(destructive(s), []);
}));

test('--only 43,45: 그 책만 넣고 commit 에 books 를 줌 (다른 책은 서버에서 그대로)', () => withServer({}, async ({ s, run }) => {
  const r = await run(['--only', '43,45']);
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(s.calls.slice(2), [`PUT ${V}/books/43?stage=1`, `PUT ${V}/books/45?stage=1`, `POST ${V}/commit`]);
  assert.deepEqual(s.bodies[`POST ${V}/commit`].books, [43, 45]);
  assert.equal(s.bodies[`POST ${V}/commit`].expectVerses, 4);
}));

test('배포 전 서버(stage 길 없음): 번역본을 비우는 옛 길로 가지 않고 멈춤', () => withServer({ mode: 'old' }, async ({ s, run }) => {
  const r = await run([]);
  assert.equal(r.code, 2);
  assert.match(r.err, /안전한 넣기 길이 없습니다/);
  assert.deepEqual(s.calls, ['POST /auth/login', `POST ${V}/stage`]);
}));

test('무료(드라이브) 교회: --reset-ok 없으면 멈춤 · --only 와 같이면 멈춤 · --reset-ok 면 옛 길', async () => {
  await withServer({ mode: 'drive' }, async ({ s, run }) => {
    let r = await run([]);
    assert.equal(r.code, 2); assert.match(r.err, /--reset-ok/);
    r = await run(['--reset-ok', '--only', '43']);
    assert.equal(r.code, 2); assert.match(r.err, /--only/);
    assert.deepEqual(destructive(s), []);
    r = await run(['--reset-ok']);
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(destructive(s), [`PUT ${V}`, `PUT ${V}/books/1`, `PUT ${V}/books/43`, `PUT ${V}/books/45`]);
  });
});

test('인수 잘못 · 66권 밖 책', async () => {
  await withServer({ books: [1, 43, 67] }, async ({ s, run }) => {
    for (const extra of [['--append'], ['--reset-version'], ['--only'], ['--only', '43', '--only', '45'], ['--only', '2'], ['--only', '67'], ['--onyl', '43']]) {
      const r = await run(extra);
      assert.equal(r.code, 2, `${extra.join(' ')}: ${r.err}`);
    }
    assert.deepEqual(s.calls, [], '아무 요청도 보내지 않음');
    const r = await run([]);
    assert.equal(r.code, 0, r.err);
    assert.match(r.out, /66권 밖의 책 67/);
    assert.ok(!s.calls.some(c => c.includes('/books/67')));
    assert.equal(s.bodies[`POST ${V}/commit`].expectVerses, 4);
  });
});
