// 성경 넣기 도구(scripts/bible-import.mjs): 장이 많은 한글 번역본도 SQL 문 하나가 D1 한도(100,000 바이트) 아래로 나뉜다.
// 예전에는 글자 수로 90,000 을 재서 한글(3바이트)이면 문 하나가 ~270 KB → 로컬 · 원격 D1 에서 SQLITE_TOOBIG.
// 견본은 지어낸 본문이다 (실제 번역본 아님).
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');

test('장이 많은 한글 번역본: SQL 문마다 90,000 바이트 아래 · 절은 하나도 빠지지 않음', () => {
  const dir = mkdtempSync(join(tmpdir(), 'wp-bible-big-'));
  try {
    const file = join(dir, 'bible.db');
    const db = new DatabaseSync(file);
    db.exec(`CREATE TABLE BibleVersions (id TEXT PRIMARY KEY, name TEXT NOT NULL, language TEXT, copyright TEXT, license TEXT, source TEXT, imported_at TEXT, verse_count INTEGER DEFAULT 0);
      CREATE TABLE BibleVerses (rowid INTEGER PRIMARY KEY, version_id TEXT NOT NULL, book_id INTEGER NOT NULL, chapter INTEGER NOT NULL, verse INTEGER NOT NULL, text TEXT NOT NULL, search_text TEXT NOT NULL, search_compact TEXT NOT NULL);`);
    const ins = db.prepare('INSERT INTO BibleVerses (version_id, book_id, chapter, verse, text, search_text, search_compact) VALUES (?, ?, ?, ?, ?, ?, ?)');
    db.exec('BEGIN');
    let n = 0;
    for (let c = 1; c <= 150; c++) for (let v = 1; v <= 20; v++) { const t = '지어낸 견본 시편 본문입니다 '.repeat(4) + `${c}:${v}`; ins.run('BIG', 19, c, v, t, t, t); n++; }
    db.exec('COMMIT');
    db.prepare('INSERT INTO BibleVersions (id, name, language, copyright, verse_count) VALUES (?, ?, ?, ?, ?)').run('BIG', '견본 큰 번역본', 'ko', '견본', n);
    db.close();
    const out = join(dir, 'out.sql');
    execFileSync(process.execPath, [join(cloud, 'scripts', 'bible-import.mjs'), '--db', file, '--version', 'BIG', '--church', 'sample', '--out', out], { stdio: 'ignore' });
    const sql = readFileSync(out, 'utf8');
    const stmts = sql.split(/;\n(?=DELETE|INSERT|UPDATE)/);
    assert.ok(Buffer.byteLength(sql) > 300_000, '시험 자료가 충분히 큼 (예전 방식이면 문 하나가 한도를 넘는 크기)');
    const big = stmts.map(s => Buffer.byteLength(s, 'utf8')).filter(b => b > 90_000);
    assert.deepEqual(big, [], 'SQL 문 하나도 90,000 바이트를 넘지 않음');
    const verseInserts = stmts.filter(s => s.startsWith('INSERT INTO bible_verses'));
    assert.ok(verseInserts.length >= 4, `여러 문으로 나뉨 (${verseInserts.length})`);
    // 2026-11-30 안전한 넣기: 보이지 않는 넣는 중 칸(~stage:BIG)에 넣은 뒤 바꾼다
    const rows = verseInserts.reduce((a, s) => a + (s.match(/\('sample','~stage:BIG',19,/g) || []).length, 0);
    assert.equal(rows, n, '절이 빠지지 않음');
    assert.match(sql, /"19":\[(20,){149}20\]/, '장마다 절 수(150장)');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// 2026-11-30 안전한 넣기: --out SQL 을 D1 과 같은 SQLite 에 실제로 돌려 본다 (표는 migrations/0002_data.sql 그대로).
// 끝까지 돌면 바뀌고, 중간에 끊긴 채(뒤 문들이 안 돈 채) 바꾸기 문이 돌아도 옛 번역본이 그대로여야 한다.
import { makeBibleDb, verseText } from './data-e2e/fixture.mjs';

function d1Like() {
  const db = new DatabaseSync(':memory:');
  const m = readFileSync(join(cloud, 'migrations', '0002_data.sql'), 'utf8');
  for (const t of ['bible_versions', 'bible_verses', 'bible_headings']) db.exec(m.split(/(?=CREATE TABLE )/).find(x => x.startsWith(`CREATE TABLE ${t} (`)).split(/;\r?\n/)[0]);
  return db;
}
// --max-statement 를 작게: 절 INSERT 가 여러 문으로 나뉘어 '중간에 끊김' 을 흉내 낼 수 있게
function sqlFor(dir, tag, more = ['--max-statement', '3000']) {
  const file = join(dir, `${tag}.db`);
  makeBibleDb(file, [{ id: 'SAFE', name: `견본 ${tag}`, language: 'ko', tag }]);
  const out = join(dir, `${tag}.sql`);
  execFileSync(process.execPath, [join(cloud, 'scripts', 'bible-import.mjs'), '--db', file, '--version', 'SAFE', '--church', 'sample', '--out', out, ...more], { stdio: 'ignore' });
  return readFileSync(out, 'utf8').split(/;\n(?=DELETE|INSERT|UPDATE)/).map(s => (s.endsWith(';') ? s : s + ';'));
}
/** 문마다 따로 실행 (원격 D1 의 --file 이 한 트랜잭션인지에 기대지 않음) */
const runAll = (db, stmts) => { for (const s of stmts) db.exec(s); };
const state = db => ({
  row: db.prepare("SELECT verses, imported_at AS at, structure FROM bible_versions WHERE church_id = 'sample' AND id = 'SAFE'").get() || null,
  n: db.prepare("SELECT COUNT(*) AS n FROM bible_verses WHERE church_id = 'sample' AND version = 'SAFE'").get().n,
  h: db.prepare("SELECT COUNT(*) AS n FROM bible_headings WHERE church_id = 'sample' AND version = 'SAFE'").get().n,
  stage: db.prepare("SELECT COUNT(*) AS n FROM bible_verses WHERE version LIKE '~stage:%'").get().n,
  john316: db.prepare("SELECT text FROM bible_verses WHERE church_id = 'sample' AND version = 'SAFE' AND book = 43 AND chapter = 3 AND verse = 16").get()?.text,
});

test('--out SQL: 처음 넣기 · 다시 넣기(바꾸기) · 중간에 끊긴 넣기는 옛 번역본을 그대로 둠', () => {
  const dir = mkdtempSync(join(tmpdir(), 'wp-bible-safe-'));
  try {
    const db = d1Like();
    const A = sqlFor(dir, 'A'), B = sqlFor(dir, 'B');
    runAll(db, A);
    const a = state(db);
    assert.ok(a.row && a.n === a.row.verses && a.n > 200, `처음 넣기: ${JSON.stringify(a.row)} ${a.n}`);
    assert.equal(a.john316, verseText('A', 43, 3, 16));
    assert.equal(a.h, 2); assert.equal(a.stage, 0, '넣는 중 칸이 비어 있음');

    // 끊긴 넣기: 절 INSERT 마지막 문이 돌지 않은 채로 바꾸기 문까지 (wrangler 가 오류 뒤 다음 파일을 돌린 경우와 같음)
    const lastVerseInsert = B.findLastIndex(s => s.startsWith('INSERT INTO bible_verses'));
    runAll(db, B.filter((_, i) => i !== lastVerseInsert));
    const cut = state(db);
    assert.deepEqual({ ...cut, stage: 0 }, { ...a, stage: 0 }, '번역본 줄 · 절 · 소제목 · 본문이 그대로');
    assert.ok(cut.stage > 0 && cut.stage < a.n, `넣다 만 절은 넣는 중 칸에만 (${cut.stage})`);

    // 다시 돌리면 넣는 중 칸을 비우고 처음부터 → 바뀜
    runAll(db, B);
    const b = state(db);
    assert.equal(b.john316, verseText('B', 43, 3, 16));
    assert.equal(b.n, a.n); assert.equal(b.row.verses, a.n); assert.equal(b.h, 2); assert.equal(b.stage, 0);
    assert.ok(b.row.at >= a.row.at);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('--out SQL: 처음 넣는 번역본이 끊기면 목록에 나타나지 않음', () => {
  const dir = mkdtempSync(join(tmpdir(), 'wp-bible-safe-'));
  try {
    const db = d1Like();
    const A = sqlFor(dir, 'A');
    const ins = A.filter(x => x.startsWith('INSERT INTO bible_verses'));
    assert.ok(ins.length > 3, `절 INSERT 여러 문 (${ins.length})`);
    runAll(db, A.filter(x => x !== ins[ins.length - 1]));
    const s = state(db);
    assert.equal(s.row, null, '번역본 줄 없음 (웹 목록 · 본문 길에 보이지 않음)');
    assert.equal(s.n, 0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('--out SQL 바꾸기 문을 하나씩 멈춰 봐도 보이는 번역본이 비지 않음 · 새 판에서 빠진 절은 사라짐', () => {
  const dir = mkdtempSync(join(tmpdir(), 'wp-bible-safe-'));
  try {
    const db = d1Like();
    runAll(db, sqlFor(dir, 'A'));
    const a = state(db);
    // B 판: 요 3:36 이 없음
    const file = join(dir, 'B2.db');
    makeBibleDb(file, [{ id: 'SAFE', name: '견본 B2', language: 'ko', tag: 'B' }]);
    { const d = new DatabaseSync(file); d.prepare('DELETE FROM BibleVerses WHERE book_id = 43 AND chapter = 3 AND verse = 36').run(); d.close(); }
    const out = join(dir, 'B2.sql');
    execFileSync(process.execPath, [join(cloud, 'scripts', 'bible-import.mjs'), '--db', file, '--version', 'SAFE', '--church', 'sample', '--out', out, '--max-statement', '3000'], { stdio: 'ignore' });
    const B = readFileSync(out, 'utf8').split(/;\n(?=DELETE|INSERT|UPDATE)/).map(s => (s.endsWith(';') ? s : s + ';'));
    const firstSwap = B.findIndex(s => s.startsWith('DELETE FROM bible_headings') && s.includes("version = 'SAFE'"));
    assert.ok(firstSwap > 0);
    runAll(db, B.slice(0, firstSwap));
    const texts = () => db.prepare("SELECT text FROM bible_verses WHERE church_id = 'sample' AND version = 'SAFE'").all().map(r => r.text);
    for (let i = firstSwap; i < B.length; i++) {
      db.exec(B[i]);
      const s = state(db), t = texts();
      assert.ok(s.n >= a.n - 1, `문 ${i - firstSwap + 1} 뒤: 보이는 절 ${s.n}`);
      if (i < B.length - 1) assert.deepEqual(s.row, a.row, `문 ${i - firstSwap + 1} 뒤: 번역본 줄(보관본 stamp)은 끝 문 전까지 그대로`);
      const allA = t.every(x => x.startsWith('[A]')), allB = t.every(x => x.startsWith('[B]'));
      assert.ok(allA || allB, `문 ${i - firstSwap + 1} 뒤: 옛 판과 새 판이 섞이지 않음`);
    }
    const b = state(db);
    assert.equal(b.n, a.n - 1); assert.equal(b.row.verses, a.n - 1); assert.equal(b.stage, 0);
    assert.equal(b.john316, verseText('B', 43, 3, 16));
    assert.equal(db.prepare("SELECT COUNT(*) AS n FROM bible_verses WHERE version = 'SAFE' AND book = 43 AND chapter = 3 AND verse = 36").get().n, 0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
