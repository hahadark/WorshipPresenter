// 성경 넣기 도구: 설치판 bible.db(복사본) → D1 bible_versions · bible_verses · bible_headings
//   node scripts/bible-import.mjs --db <bible.db> --list                                  번역본 목록만
//   node scripts/bible-import.mjs --db <bible.db> --version KRV --church sample --out krv.sql   SQL 파일만 만듦
//   node scripts/bible-import.mjs --db <bible.db> --version KRV --church sample --local         로컬 D1 (wrangler dev) 에 넣음
//   … --only 43:1-3,45:8   책:장 범위만 (견본 · 시험용)
//   … --remote --license-ok   배포한 D1 에 넣음. 저작권 허락이 있는 번역본만 — 어떤 번역본을 올릴지는 사관님이 정한다.
// - 실제 자료를 건드리지 않게 db 를 먼저 임시 폴더로 복사해서(-wal · -shm 포함) 그 사본만 읽는다.
// - 같은 교회 · 같은 번역본을 다시 넣으면 앞의 것을 바꾼다. 안전한 넣기 (2026-11-30): 먼저 보이지 않는 '넣는 중' 칸에 다 넣고 절 수를 확인한 뒤
//   바꾼다 — 중간에 끊기면 보이는 번역본은 그대로 (예전에는 먼저 지우고 넣어서, 끊기면 빈 · 반쯤 든 번역본이 웹 조작 화면 보관본까지 덮을 수 있었다).
//   --only 는 그 범위만 남기고 번역본 전체를 바꾼다 (견본 · 시험용 — 실제 번역본에는 쓰지 말 것).
// - D1 은 SQL 문 하나 100 KB(바이트)까지라 INSERT 를 90,000 바이트 아래로 나눈다. 글자 수가 아니라 UTF-8 바이트로 잰다
//   (한글은 한 글자 3바이트 — 글자 수로 재던 때는 장이 많은 번역본에서 SQLITE_TOOBIG 으로 실패했다).
// - 넣을 때는 SQL 을 4 MiB 아래의 파일 여러 개로 나눠 차례로 실행한다 (한 번에 큰 파일을 보내지 않게).
import { DatabaseSync } from 'node:sqlite';
import { copyFileSync, existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';

const cloud = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
const has = k => args.includes(k);
const die = m => { console.error(m); process.exit(2); };

const dbFile = opt('--db');
if (!dbFile || !existsSync(dbFile)) die('--db <bible.db 경로> 가 필요합니다.');
const church = opt('--church', 'sample');
if (!/^[a-z0-9][a-z0-9-]{0,38}[a-z0-9]$/.test(church)) die('교회 ID 는 영문 소문자 · 숫자 · - 로 2~40자');
const config = opt('--config', 'wrangler.jsonc');
if (has('--remote') && !has('--license-ok')) die('--remote 는 --license-ok 와 같이 주세요 (그 번역본을 교회가 쓸 허락이 있을 때만).');

// ---------- 사본 만들기 ----------
const work = mkdtempSync(join(tmpdir(), 'wp-bible-'));
const copy = join(work, basename(dbFile));
copyFileSync(dbFile, copy);
for (const x of ['-wal', '-shm']) if (existsSync(dbFile + x)) copyFileSync(dbFile + x, copy + x);
const db = new DatabaseSync(copy);

function cleanup() {
  try { db.close(); } catch { /* 이미 */ }
  rmSync(work, { recursive: true, force: true });
}
process.on('exit', cleanup); // die() · process.exit 로 끝나도 사본을 지운다

try {
  const versions = db.prepare("SELECT id, name, COALESCE(language,'') AS language, COALESCE(copyright,'') AS copyright, COALESCE(license,'') AS license, COALESCE(verse_count,0) AS verses FROM BibleVersions ORDER BY name").all();
  if (has('--list')) {
    for (const v of versions) console.log(`${v.id}\t${v.name}\t${v.language || 'ko'}\t${v.verses}절\t${v.copyright || v.license}`);
    process.exit(0);
  }
  const versionId = opt('--version');
  const v = versions.find(x => x.id === versionId);
  if (!v) die(`--version 이 없습니다. 있는 것: ${versions.map(x => x.id).join(', ')}`);
  if (!/^[A-Za-z0-9_.-]{1,40}$/.test(v.id)) die(`번역본 id '${v.id}' 는 웹판에서 쓸 수 없는 글자가 있습니다.`);

  // --only 43:1-3,45:8,19 → [[책, 첫 장, 끝 장]]
  const only = opt('--only') ? opt('--only').split(',').map(t => {
    const m = /^(\d+)(?::(\d+)(?:-(\d+))?)?$/.exec(t.trim());
    if (!m) die(`--only 모양이 틀렸습니다: ${t} (예: 43:1-3,45:8,19)`);
    return [Number(m[1]), m[2] ? Number(m[2]) : 1, m[3] ? Number(m[3]) : m[2] ? Number(m[2]) : 999];
  }) : null;
  const inOnly = (b, c) => !only || only.some(([ob, s, e]) => ob === b && c >= s && c <= e);

  const rows = db.prepare('SELECT book_id AS b, chapter AS c, verse AS v, text FROM BibleVerses WHERE version_id = ? ORDER BY book_id, chapter, verse').all(v.id).filter(r => inOnly(r.b, r.c));
  let heads = [];
  try { heads = db.prepare('SELECT book_id AS b, chapter AS c, verse AS v, text FROM BibleHeadings WHERE version_id = ? ORDER BY book_id, chapter, verse, rowid').all(v.id).filter(r => inOnly(r.b, r.c)); } catch { /* 옛 db */ }
  if (!rows.length) die('넣을 절이 없습니다.');

  // 장마다 절 수 (설치판 reload_structure 와 같이: 장 번호 자리에 그 장의 가장 큰 절 번호). 넣는 책만, 장은 그 책 전체
  const books = new Set(rows.map(r => r.b));
  const structure = {};
  for (const r of db.prepare('SELECT book_id AS b, chapter AS c, MAX(verse) AS m FROM BibleVerses WHERE version_id = ? GROUP BY book_id, chapter').all(v.id)) {
    if (!books.has(r.b)) continue;
    const ch = (structure[r.b] ||= []);
    while (ch.length < r.c) ch.push(0);
    ch[r.c - 1] = r.m;
  }

  const q = s => `'${String(s).replace(/'/g, "''")}'`;
  /** D1 SQL 문 하나의 한도는 100,000 바이트 — 넉넉히 아래로 */
  const MAX_STATEMENT = Number(opt('--max-statement', 90_000));
  /** 한 번에 실행하는 SQL 파일 크기 */
  const MAX_FILE = Number(opt('--max-file', 4 * 1024 * 1024));
  const now = Date.now();
  const bytes = t => Buffer.byteLength(t, 'utf8');
  const N = rows.length, H = heads.length;
  const C = q(church), I = q(v.id);
  /** 넣는 중 칸 (src/data/bibleimport.mjs STAGE_PREFIX 와 같음). 번역본 id 에는 ~ · : 가 없어 겹치지 않는다 */
  const STAGE = `~stage:${v.id}`;

  // ---------- 넣는 중 칸에 넣기: 칸 비우기 + INSERT (절 · 소제목) ----------
  const stageSql = key => {
    const K = q(key);
    const out = [
      `DELETE FROM bible_verses WHERE church_id = ${C} AND version = ${K};`,
      `DELETE FROM bible_headings WHERE church_id = ${C} AND version = ${K};`,
    ];
    const chunked = (table, cols, list, row) => {
      const head = `INSERT INTO ${table} (${cols}) VALUES\n`;
      let cur = [], size = bytes(head) + 1;
      const flush = () => { if (cur.length) out.push(`${head}${cur.join(',\n')};`); cur = []; size = bytes(head) + 1; };
      for (const x of list) {
        const t = row(x);
        const n = bytes(t) + 2;
        if (size + n > MAX_STATEMENT && cur.length) flush();
        if (bytes(head) + n > MAX_STATEMENT) die(`절 하나가 SQL 문 한도보다 큽니다 (${n} 바이트).`);
        cur.push(t); size += n;
      }
      flush();
    };
    chunked('bible_verses', 'church_id, version, book, chapter, verse, text', rows, r => `(${C},${K},${r.b},${r.c},${r.v},${q(r.text)})`);
    const ord = new Map();
    chunked('bible_headings', 'church_id, version, book, chapter, verse, ord, text', heads, h => {
      const k = `${h.b}/${h.c}/${h.v}`; const o = (ord.get(k) || 0) + 1; ord.set(k, o);
      return `(${C},${K},${h.b},${h.c},${h.v},${o},${q(h.text)})`;
    });
    return out;
  };

  // ---------- 바꾸기: 넣는 중 칸의 절이 다 있을 때만 (문마다 조건을 달아, 파일이 중간에 끊겨도 반쯤 바뀐 번역본 줄이 생기지 않게) ----------
  const countAt = key => `(SELECT COUNT(*) FROM bible_verses WHERE church_id = ${C} AND version = ${q(key)})`;
  const versionRow = extra => `INSERT INTO bible_versions (church_id, id, name, license_note, verses, language, structure, imported_at)
  SELECT ${C}, ${I}, ${q(v.name)}, ${q(v.copyright || v.license)}, ${N}, ${q(v.language || 'ko')}, ${q(JSON.stringify(structure))}, ${now} WHERE ${countAt(v.id)} = ${N}${extra}
  ON CONFLICT (church_id, id) DO UPDATE SET name = excluded.name, license_note = excluded.license_note, verses = excluded.verses, language = excluded.language, structure = excluded.structure, imported_at = excluded.imported_at;`;
  // 있던 번역본: 넣는 중 칸(~stage:)의 절이 N 개일 때만 바꾸고, 번역본 줄은 맨 끝에 (웹 조작 화면은 이 줄의 importedAt:verses 로 보관본을 고른다).
  // wrangler --file 이 한 트랜잭션이 아니어서 어느 문 뒤에서 멈춰도 보이는 번역본이 비지 않게: 새 판에 없는 절만 먼저 지우고,
  // 옛 절을 새 절로 바꾸는 것은 문 하나(UPDATE OR REPLACE — SQLite 문 하나는 원자적)로.
  const SK = q(STAGE), ready = `${countAt(STAGE)} = ${N}`;
  const notInStage = (t, cols) => `NOT EXISTS (SELECT 1 FROM ${t} s WHERE s.church_id = ${C} AND s.version = ${SK} AND ${cols.map(c => `s.${c} = ${t}.${c}`).join(' AND ')})`;
  const swapSql = [
    `DELETE FROM bible_headings WHERE church_id = ${C} AND version = ${I} AND ${ready} AND ${notInStage('bible_headings', ['book', 'chapter', 'verse', 'ord'])};`,
    `DELETE FROM bible_verses WHERE church_id = ${C} AND version = ${I} AND ${ready} AND ${notInStage('bible_verses', ['book', 'chapter', 'verse'])};`,
    `UPDATE OR REPLACE bible_headings SET version = ${I} WHERE church_id = ${C} AND version = ${SK} AND ${ready};`,
    `UPDATE OR REPLACE bible_verses SET version = ${I} WHERE church_id = ${C} AND version = ${SK} AND ${ready};`,
    versionRow(` AND ${countAt(STAGE)} = 0`), // 다 옮겼을 때만 (넣다 만 절이 넣는 중 칸에 남아 있으면 줄을 고치지 않음)
  ];

  console.log(`${v.name}(${v.id}) → 교회 '${church}': 절 ${N}개 · 소제목 ${H}개 · 책 ${books.size}권`);
  if (!has('--local') && !has('--remote')) {
    // SQL 파일만: 있는지 물어볼 수 없으니 늘 넣는 중 칸 → 바꾸기 (있든 없든 맞게 돈다)
    const text = [...stageSql(STAGE), ...swapSql].join('\n');
    const out = opt('--out') || join(work, `bible-${church}-${v.id}.sql`);
    writeFileSync(out, text);
    console.log(`SQL ${(text.length / 1024).toFixed(0)} KiB${opt('--out') ? `: ${out}` : ''}`);
  } else {
    const wrangler = join(cloud, 'node_modules', 'wrangler', 'bin', 'wrangler.js');
    const where = has('--remote') ? '--remote' : '--local';
    const env = { ...process.env, WRANGLER_SEND_METRICS: 'false' };
    // 읽기만 하는 물음은 세 번까지 (로컬 D1 은 wrangler dev 가 같이 쓰면 드물게 'internal error', 원격은 잠깐 끊길 수 있음). 쓰기(runFile)는 다시 하지 않는다
    const query = sql => {
      for (let i = 0; ; i++) {
        try {
          return JSON.parse(execFileSync(process.execPath, [wrangler, 'd1', 'execute', 'worshippresenter-web', where, '-c', config, '--json', '-y', '--command', sql], {
            cwd: cloud, stdio: ['ignore', 'pipe', 'pipe'], env, maxBuffer: 16 * 1024 * 1024,
          }).toString())[0].results;
        } catch (e) {
          if (i >= 2) die(`D1 읽기 실패: ${String(e.stdout || e.message).trim().split('\n').slice(0, 4).join(' ')}`);
          execFileSync(process.execPath, ['-e', 'setTimeout(() => {}, 1500)']);
        }
      }
    };
    let fileNo = 0;
    const runFile = text => {
      const f = join(work, `part-${String(++fileNo).padStart(3, '0')}.sql`);
      writeFileSync(f, text);
      execFileSync(process.execPath, [wrangler, 'd1', 'execute', 'worshippresenter-web', where, '-c', config, '--file', f, '-y'], {
        cwd: cloud, stdio: ['ignore', has('--quiet') ? 'ignore' : 'inherit', 'inherit'], env,
      });
    };
    const KEPT = '보이는 번역본은 그대로입니다 (넣는 중 칸만 남음 — 목록 · 본문에 보이지 않고, 다시 돌리면 처음부터 다시 넣습니다).';
    const before = query(`SELECT verses, imported_at AS importedAt FROM bible_versions WHERE church_id = ${C} AND id = ${I}`)[0] || null;
    // 처음 넣는 번역본은 번역본 줄 없이 <id> 칸에 바로 (줄이 없으면 아무에게도 보이지 않음 — D1 쓰기를 두 배로 늘리지 않게)
    const key = before ? STAGE : v.id;
    console.log(before ? `있던 번역본 (${before.verses}절) → 다 넣은 뒤 한 번에 바꿈` : '처음 넣는 번역본 → 다 넣은 뒤 목록에 나타남');
    console.log(`D1 쓰기 어림: ${before ? `${N + H} (넣기) + ${before.verses} (옛 절 지우기) + ${N + H} (칸 옮기기)` : `${N + H} (넣기)`} 줄`);
    // SQL 문을 4 MiB 아래의 파일 여러 개로 나눠 차례로
    const parts = [];
    let cur = [], size = 0;
    for (const st of stageSql(key)) {
      const n = bytes(st) + 1;
      if (size + n > MAX_FILE && cur.length) { parts.push(cur.join('\n')); cur = []; size = 0; }
      cur.push(st); size += n;
    }
    if (cur.length) parts.push(cur.join('\n'));
    parts.forEach((t, i) => {
      try { runFile(t); } catch (e) { die(`넣는 중 ${i + 1}/${parts.length} 실패: ${String(e.message).split('\n')[0]}\n${KEPT}`); }
      if (parts.length > 1) console.log(`  ${i + 1}/${parts.length} 넣음 (넣는 중 칸)`);
    });
    const got = query(`SELECT ${countAt(key)} AS n, (SELECT COUNT(*) FROM bible_headings WHERE church_id = ${C} AND version = ${q(key)}) AS h`)[0];
    if (got.n !== N || got.h !== H) die(`넣는 중 칸의 절 ${got.n}/${N} · 소제목 ${got.h}/${H} 가 맞지 않습니다.\n${KEPT}`);
    try { runFile((before ? swapSql : [versionRow('')]).join('\n')); } catch (e) { die(`바꾸기 실패: ${String(e.message).split('\n')[0]}\n${before ? '다시 돌리면 처음부터 다시 넣고 바꿉니다. 읽기로 확인하세요 (verses · imported_at).' : KEPT}`); }
    const after = query(`SELECT verses, imported_at AS importedAt, ${countAt(v.id)} AS n FROM bible_versions WHERE church_id = ${C} AND id = ${I}`)[0];
    if (!after || after.importedAt !== now || after.verses !== N || after.n !== N) die(`바꾸기 뒤 확인 실패: ${JSON.stringify(after)} (기대 ${N}절 · imported_at ${now})`);
    console.log(has('--remote') ? `배포한 D1 에 넣었습니다 (${N}절).` : `로컬 D1 에 넣었습니다 (${N}절).`);
  }
} finally {
  cleanup();
}
