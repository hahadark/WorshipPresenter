// 성경 넣기 (클라우드 주소로): 설치판 bible.db 사본 → 안전한 넣기 길 (src/data/bibleimport.mjs)
//   node scripts/bible-upload.mjs --db <bible.db> --list
//   node scripts/bible-upload.mjs --base https://<주소> --church <교회> --owner-secret <주인 열쇠> --db <bible.db> --version KRV --license-ok
//       옵션 없음       = 번역본 전체를 바꿈 (처음 넣는 번역본이면 새로)
//       --only 43,45    = 그 책만 바꾸고 다른 책은 그대로 (끊긴 넣기를 고쳐 넣을 때도)
// - 안전한 넣기 (2026-11-30): 책을 서버의 '넣는 중' 칸에 모두 넣은 뒤, 절 수가 맞을 때만 한 번에(D1 batch 하나) 바꾼다.
//   중간에 끊기거나 실패하면 보이는 번역본은 그대로다 — 웹 조작 화면이 빈 번역본 · 반쯤 들어간 번역본을 받지 않아 PC 의 보관본도 그대로.
//   다시 돌리면 넣는 중 칸을 비우고 처음부터 넣는다.
// - 무료(구글 드라이브) 교회는 서버가 아직 안전한 넣기를 모른다 → --reset-ok 를 주면 옛 길(번역본을 먼저 비우고 책마다 넣기)로 넣는다.
// - 안전한 넣기 길이 없는 (배포 전) 서버에는 아무것도 보내지 않고 멈춘다 (옛 길로 몰래 가지 않음).
// - 실제 자료를 건드리지 않게 db 를 임시 폴더로 복사해 사본만 읽는다. 저작권 허락이 있는 번역본만 (--license-ok).
import { DatabaseSync } from 'node:sqlite';
import { copyFileSync, existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';

const args = process.argv.slice(2);
// die 는 process.exit 를 부르지 않는다: 표식 있는 Error 를 던지고, 맨 아래에서 잡아 메시지를 찍고 db 를 닫고 사본을 지운 뒤 exitCode = 2
const STOP = Symbol('bible-upload-stop');
const die = m => { const e = new Error(m); e[STOP] = true; throw e; };
const NOTHING_SENT = '아무 요청도 보내지 않았습니다.';
const KEPT = '서버의 번역본은 그대로입니다 (넣는 중 칸만 남음 — 보이지 않고, 다시 돌리면 처음부터 다시 넣습니다).';

let db = null;
let work = null;
const cleanup = () => {
  try { db?.close(); } catch { /* 이미 닫힘 */ }
  db = null;
  if (work) {
    try { rmSync(work, { recursive: true, force: true }); } catch { /* 지우지 못함 */ }
    work = null;
  }
};

async function main() {
  // 인수 검사: 아무것도 읽거나 보내기 전에. 모르는 인수 · 값 없는 옵션 · 두 번 준 옵션은 멈춘다.
  const VALUE_ARGS = new Set(['--db', '--base', '--church', '--owner-secret', '--version', '--only', '--license-note']);
  const FLAG_ARGS = new Set(['--list', '--license-ok', '--reset-ok']);
  {
    const seen = new Set();
    for (let i = 0; i < args.length; i++) {
      const a = args[i];
      if (seen.has(a)) die(`${a} 를 두 번 주었습니다. ${NOTHING_SENT}`);
      if (VALUE_ARGS.has(a)) {
        const v = args[i + 1];
        if (v === undefined || v.startsWith('--')) die(`${a} 다음에 값이 필요합니다. ${NOTHING_SENT}`);
        i++;
      } else if (!FLAG_ARGS.has(a)) {
        die(`모르는 인수 "${a}" — 철자를 확인하세요 (--only 는 쉼표로: --only 43,45). ${NOTHING_SENT}`);
      }
      seen.add(a);
    }
  }
  const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
  const has = k => args.includes(k);

  const dbFile = opt('--db');
  if (!dbFile || !existsSync(dbFile)) die('--db <bible.db 경로> 가 필요합니다.');
  work = mkdtempSync(join(tmpdir(), 'wp-bible-up-'));
  const copy = join(work, basename(dbFile));
  copyFileSync(dbFile, copy);
  for (const x of ['-wal', '-shm']) if (existsSync(dbFile + x)) copyFileSync(dbFile + x, copy + x);
  db = new DatabaseSync(copy);

  if (has('--list')) {
    for (const v of db.prepare('SELECT id, name, language, verse_count AS n FROM BibleVersions ORDER BY id').all()) console.log(`${v.id}\t${v.name}\t${v.language || ''}\t${v.n}`);
    return;
  }
  if (!has('--license-ok')) die('--license-ok 를 같이 주세요 (그 번역본을 교회가 쓸 허락이 있을 때만).');
  const base = opt('--base', 'http://127.0.0.1:8787'), church = opt('--church'), secret = opt('--owner-secret') || process.env.WP_OWNER_SECRET, version = opt('--version');
  if (!church || !secret || !version) die('--church · --owner-secret(또는 WP_OWNER_SECRET) · --version 이 필요합니다.');
  const ver = db.prepare('SELECT id, name, language FROM BibleVersions WHERE id = ?').get(version);
  if (!ver) die(`번역본 ${version} 이 db 에 없습니다.`);
  const dbBooks = db.prepare('SELECT DISTINCT book_id AS b FROM BibleVerses WHERE version_id = ? ORDER BY book_id').all(version).map(x => x.b);
  const allBooks = dbBooks.filter(b => b >= 1 && b <= 66); // 웹판은 66권만 (외경 등은 본문 길이 받지 않음)
  const extra = dbBooks.filter(b => !allBooks.includes(b));
  if (!allBooks.length) die(`db 에 번역본 ${version} 의 절이 없습니다. ${NOTHING_SENT}`);

  let only = null;
  if (has('--only')) {
    const raw = opt('--only');
    const parts = raw.split(',').map(s => s.trim());
    const bad = parts.filter(p => !/^\d{1,2}$/.test(p) || !allBooks.includes(Number(p)));
    if (bad.length) die(`--only "${raw}" 을 읽을 수 없습니다 (${bad.map(p => `"${p}"`).join(', ')}). 책 번호를 쉼표로, db 에 있는 책만 주세요 (이 db: ${allBooks.join(',')}). ${NOTHING_SENT}`);
    only = new Set(parts.map(Number));
  }
  const books = only ? allBooks.filter(b => only.has(b)) : allBooks;
  if (extra.length && !only) console.log(`66권 밖의 책 ${extra.join(',')} 은 넣지 않습니다 (웹판은 66권만).`);
  const bookBody = b => {
    const rows = db.prepare('SELECT chapter, verse, text FROM BibleVerses WHERE version_id = ? AND book_id = ? ORDER BY chapter, verse').all(version, b);
    const chapters = [];
    for (const x of rows) { while (chapters.length < x.chapter) chapters.push([]); chapters[x.chapter - 1].push([x.verse, x.text]); }
    let headings = [];
    try { headings = db.prepare('SELECT chapter, verse, text FROM BibleHeadings WHERE version_id = ? AND book_id = ? ORDER BY chapter, verse').all(version, b).map(h => [h.chapter, h.verse, h.text]); } catch { /* 옛 db */ }
    return { body: { chapters, headings }, verses: rows.length };
  };

  const lr = await fetch(`${base}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-worshipcue': '1' }, body: JSON.stringify({ church, secret }) });
  await lr.arrayBuffer().catch(() => {}); // 본문을 다 읽어 연결을 놓아 줌
  if (!lr.ok) die(`로그인 실패 ${lr.status}`);
  const cookie = lr.headers.getSetCookie().map(c => c.split(';')[0]).join('; ');
  const call = (method, path, body) => fetch(`${base}${path}`, { method, headers: { cookie, 'content-type': 'application/json', 'x-worshipcue': '1' }, body: JSON.stringify(body ?? {}) })
    .then(async r => ({ status: r.status, json: await r.json().catch(() => ({})) }));
  const vpath = `/api/v1/bible/versions/${encodeURIComponent(version)}`;
  const meta = { name: ver.name, language: ver.language || 'ko', licenseNote: opt('--license-note', '') };

  // 1. 넣는 중 칸 비우고 시작 (보이는 번역본은 그대로)
  let r = await call('POST', `${vpath}/stage`);
  if (r.status === 501 && r.json.code === 'stage_unsupported') return legacy({ call, vpath, meta, books, bookBody, only, has, why: r.json.error });
  if (r.status === 404 || r.status === 405) die(`이 서버는 안전한 넣기 길이 없습니다 (${r.status} — Worker 를 새로 배포해야 함). 번역본을 비우는 옛 길로 가지 않고 멈춥니다. 서버의 번역본은 그대로입니다.`);
  if (r.status !== 200) die(`넣기 시작 실패 ${r.status} ${JSON.stringify(r.json)} — 서버의 번역본은 그대로입니다.`);
  console.log(r.json.stage === 'replace' ? `번역본 ${version} 이 서버에 있음 → 다 넣은 뒤 ${only ? `${[...only].join(',')}권만` : '전체를'} 한 번에 바꿈` : `번역본 ${version} 을 처음 넣음 → 다 넣은 뒤 목록에 나타남`);

  // 2. 책마다 넣는 중 칸에
  let expectVerses = 0;
  for (let i = 0; i < books.length; i++) {
    const b = books[i];
    const { body, verses } = bookBody(b);
    r = await call('PUT', `${vpath}/books/${b}?stage=1`, body);
    if (r.status !== 200) die(`${b}권 실패 ${r.status} ${JSON.stringify(r.json)}\n${KEPT}`);
    if (r.json.verses !== verses) die(`${b}권: 서버가 ${r.json.verses}절을 받았다고 합니다 (보낸 것 ${verses}절).\n${KEPT}`);
    expectVerses += verses;
    console.log(`${b}권 ${verses}절 (넣는 중 ${i + 1}/${books.length})`);
  }

  // 3. 절 수가 맞을 때만 한 번에 바꾸기
  r = await call('POST', `${vpath}/commit`, { ...meta, expectVerses, ...(only ? { books } : {}) });
  if (r.status !== 200) die(`바꾸기 실패 ${r.status} ${JSON.stringify(r.json)}\n${r.json.kept ? KEPT : '서버 상태를 읽기로 확인하세요 (GET /api/v1/bible/versions).'}`);
  console.log(`끝: ${books.length}권 ${expectVerses}절 ${r.json.replaced === 'new' ? '새로 넣음' : r.json.replaced === 'books' ? '그 책만 바꿈' : '전체를 바꿈'} · 서버 번역본 ${r.json.verses}절 (importedAt ${r.json.importedAt})`);
}

/** 옛 길 (무료 드라이브 교회): 번역본을 먼저 비우고 책마다 넣는다 — 중간에 끊기면 비거나 반쯤 들어간 번역본이 보인다. --reset-ok 일 때만 */
async function legacy({ call, vpath, meta, books, bookBody, only, has, why }) {
  if (!has('--reset-ok')) die(`${why}\n옛 길은 번역본을 먼저 비운 뒤 넣어서, 중간에 끊기면 예배 PC 가 빈 번역본을 받을 수 있습니다. 그래도 넣으려면 --reset-ok 를 같이 주세요. 서버의 번역본은 그대로입니다.`);
  if (only) die(`옛 길에서 --only 를 주면 다른 책이 서버에서 사라집니다. --only 없이 전체를 넣으세요. 서버의 번역본은 그대로입니다.`);
  console.log('옛 길: 번역본을 비운 뒤 책마다 넣습니다 (--reset-ok).');
  let r = await call('PUT', vpath, meta);
  if (r.status !== 201) die(`번역본 만들기 실패 ${r.status} ${JSON.stringify(r.json)}`);
  for (const b of books) {
    r = await call('PUT', `${vpath}/books/${b}`, bookBody(b).body);
    if (r.status !== 200) die(`${b}권 실패 ${r.status} ${JSON.stringify(r.json)}\n번역본이 반쯤 들어간 채입니다 — 같은 명령(--reset-ok, --only 없이)을 다시 돌려 전체를 넣으세요.`);
    console.log(`${b}권 ${r.json.verses}절`);
  }
  console.log(`끝: ${books.length}권 (옛 길)`);
}

try {
  await main();
} catch (e) {
  if (e && e[STOP]) { console.error(e.message); process.exitCode = 2; }
  else { console.error(e); process.exitCode = 1; }
} finally {
  cleanup();
}
