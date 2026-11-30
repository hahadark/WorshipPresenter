// 성경 넣기 길 (등급과 상관없이 같은 길 — 7단계, docs/web/tiers.md 4절). 주인(manage)만.
//   안전한 넣기 (2026-11-30, 넣기 도구 scripts/bible-upload.mjs 가 씀 — 유료 D1 만):
//   POST   /api/v1/bible/versions/{id}/stage             {}                                  → 앞서 끊긴 '넣는 중' 본문을 비우고 새로 시작
//   PUT    /api/v1/bible/versions/{id}/books/{책}?stage=1 {chapters, headings?}               → '넣는 중' 칸에 책 하나 (보이는 번역본은 그대로)
//   POST   /api/v1/bible/versions/{id}/commit            {name, language?, licenseNote?, expectVerses, books?}
//          → 넣은 절 수가 expectVerses 와 같을 때만, D1 batch(한 트랜잭션) 하나로 옛 본문을 새 본문으로 바꾼다. 아니면 409, 아무것도 바꾸지 않음.
//            books 를 주면 그 책만 바꾸고 다른 책은 그대로 (이어 넣기 · 고쳐 넣기).
//   - 넣는 중인 본문은 번역본 목록 · 본문 길에 보이지 않는다: 이미 있는 번역본이면 version = '~stage:<id>' 칸에, 처음 넣는 번역본이면
//     bible_versions 줄 없이 <id> 칸에 (줄은 commit 때 생김 — 처음 넣는 번역본의 D1 쓰기를 두 배로 늘리지 않게).
//   - 그래서 넣다가 끊겨도 웹 조작 화면이 빈 번역본 · 반쯤 들어간 번역본을 받지 않는다 (번역본 줄의 importedAt:verses 가 그대로라 보관본도 그대로).
//   옛 길 (등급 옮기기 tiers/move.mjs · 무료 드라이브 교회 · 옛 넣기 도구가 씀 — 번역본 PUT 이 먼저 본문을 비운다):
//   PUT    /api/v1/bible/versions/{id}               {name, language?, licenseNote?}    → 번역본 만들기 · 다시 넣기(책은 비움)
//   PUT    /api/v1/bible/versions/{id}/books/{책}    {chapters:[[[절, 본문], …], …], headings?:[[장, 절, 글], …]}
//   DELETE /api/v1/bible/versions/{id}
// 유료 = D1 bible_versions · bible_verses · bible_headings (넣기 도구 scripts/bible-import.mjs 와 같은 표), 무료 = 드라이브 책 파일 (drive/bible.mjs).
import { fail, json } from '../protocol.mjs';
import { VERSION_RE } from './bible.mjs';
import { readBody } from './documents.mjs';
import { checkBook } from '../drive/format.mjs';
import * as driveBible from '../drive/bible.mjs';
import { limitsOf } from '../tiers/limits.mjs';

const BOOK_MAX = 3 * 1024 * 1024; // 시편 ≈ 0.3~0.5 MB

function parts(url) {
  const p = url.pathname.split('/'); // ['', 'api', 'v1', 'bible', 'versions', id, 'books', n]
  return { id: decodeURIComponent(p[5] || ''), book: p[7] !== undefined ? Number(p[7]) : null };
}

export async function handleImport(request, env, url, s, r, tier) {
  const { id, book } = parts(url);
  if (!VERSION_RE.test(id)) return fail(400, '번역본 id 는 영문 · 숫자 · _ . - 로 40자까지입니다.');
  const drive = tier.store === 'drive';
  const stage = r.op === 'stageVersion' || r.op === 'commitVersion' || (r.op === 'importBook' && url.searchParams.get('stage') === '1');
  // 무료(드라이브) 교회는 아직 옛 길만 (넣기 도구가 --reset-ok 를 받아야 옛 길로 간다)
  if (stage && drive) return fail(501, '이 교회(무료 · 구글 드라이브)는 안전한 넣기를 아직 쓰지 못합니다.', { code: 'stage_unsupported' });
  if (r.op === 'deleteVersion') return drive ? driveBible.deleteVersion(env, s, id) : deleteD1(env, s, id);
  if (r.op === 'importVersion' || r.op === 'commitVersion') {
    const b = await readBody(request, 8000);
    if (b.error) return b.error;
    const a = b.value || {};
    const meta = { name: String(a.name || id).slice(0, 80), language: /^[a-z]{2}(-[A-Za-z]{2})?$/.test(a.language || '') ? a.language : 'ko', licenseNote: String(a.licenseNote || '').slice(0, 400) };
    const exists = drive ? !!(await driveBible.verRow(env, s.church, id)) : await existsD1(env, s, id);
    const over = exists ? null : await overLimit(env, s, tier, drive);
    if (over) return over;
    if (r.op === 'commitVersion') return commitD1(env, s, id, meta, a, exists);
    return drive ? driveBible.importVersion(env, s, id, meta) : versionD1(env, s, id, meta);
  }
  if (r.op === 'stageVersion') {
    const exists = await existsD1(env, s, id);
    const over = exists ? null : await overLimit(env, s, tier, drive);
    if (over) return over;
    return stageD1(env, s, id, exists);
  }
  if (!Number.isInteger(book) || book < 1 || book > 66) return fail(400, '책 번호는 1~66 입니다.');
  const b = await readBody(request, BOOK_MAX);
  if (b.error) return b.error;
  const c = checkBook(b.value);
  if (c.error) return fail(400, c.error);
  if (stage) return stageBookD1(env, s, id, book, c);
  return drive ? driveBible.importBook(env, s, id, book, c) : bookD1(env, s, id, book, c);
}

/** 등급의 번역본 수 한도 (새 번역본을 만들 때만) — 넘으면 429 응답, 아니면 null */
async function overLimit(env, s, tier, drive) {
  const L = limitsOf(tier.tier, env);
  if (L.bibleVersions === null) return null;
  const have = drive ? await driveBible.countVersions(env, s.church) : (await env.DB.prepare('SELECT COUNT(*) AS n FROM bible_versions WHERE church_id = ?1').bind(s.church).first())?.n || 0;
  return have >= L.bibleVersions ? fail(429, `이 등급은 번역본을 ${L.bibleVersions}개까지 넣습니다.`, { code: 'tier_limit', limit: 'bibleVersions', tier: tier.tier }) : null;
}

// ---------- 유료 (D1) ----------
async function versionD1(env, s, id, meta) {
  // 다시 넣으면 앞의 본문을 지운다 (bible-import.mjs 와 같음)
  await env.DB.batch([
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2').bind(s.church, id),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2').bind(s.church, id),
    env.DB.prepare(
      `INSERT INTO bible_versions (church_id, id, name, license_note, verses, language, structure, imported_at) VALUES (?1, ?2, ?3, ?4, 0, ?5, '{}', ?6)
       ON CONFLICT (church_id, id) DO UPDATE SET name = excluded.name, license_note = excluded.license_note, verses = 0, language = excluded.language, structure = '{}', imported_at = excluded.imported_at`,
    ).bind(s.church, id, meta.name, meta.licenseNote, meta.language, Date.now()),
  ]);
  return json({ ok: true, version: id }, 201);
}

const q = t => `'${String(t).replace(/'/g, "''")}'`;
/** UTF-8 바이트 수 — TextEncoder 와 같은 셈 (짝 없는 대리 문자는 U+FFFD = 3바이트). Worker 에 Buffer 가 없어도 돈다 */
function utf8Len(s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c < 0xdc00 && i + 1 < s.length && (s.charCodeAt(i + 1) & 0xfc00) === 0xdc00) { n += 4; i++; }
    else n += 3; // 한글 등 BMP · 짝 없는 대리 문자
  }
  return n;
}
/** D1 원격: SQL 문 하나 100,000 bytes · 묶을 값 100개. 글은 90,000 bytes 까지 — 남는 10,000 은 ?1 교회 · ?2 번역본과 여유.
 *  scripts/bible-import.mjs 와 같은 잣대 (예전에는 글자 수로 재서 한글이면 문 하나가 ~270 KB — 2026-11-30 점검 S1) */
const SQL_MAX_BYTES = 90_000;
/** 본문은 글로 묶어 넣는다 (교회 · 번역본만 ?1 ?2 로). 길이는 UTF-8 바이트로 재고, 줄(튜플) 하나는 두 문으로 쪼개지 않는다 */
function chunks(rows, head, fmt, max = SQL_MAX_BYTES) {
  const out = [];
  const headLen = utf8Len(head);
  let cur = [], len = headLen;
  for (const r of rows) {
    const t = fmt(r);
    const b = utf8Len(t);
    if (headLen + b > max) throw new RangeError(`SQL 줄 하나가 ${headLen + b} bytes 로 ${max} 를 넘습니다.`);
    if (cur.length && len + 1 + b > max) { out.push(head + cur.join(',')); cur = []; len = headLen; }
    len += (cur.length ? 1 : 0) + b;
    cur.push(t);
  }
  if (cur.length) out.push(head + cur.join(','));
  return out;
}

/** 책 하나의 절 · 소제목 INSERT 문들 (version 칸 = ?2 에 묶을 값) */
function bookInserts(env, church, key, book, c) {
  const verses = c.chapters.flatMap((ch, i) => ch.map(([v, t]) => [i + 1, v, t]));
  const stmts = [
    ...chunks(verses, 'INSERT INTO bible_verses (church_id, version, book, chapter, verse, text) VALUES ', ([ch, v, t]) => `(?1,?2,${book},${ch},${v},${q(t)})`)
      .map(sql => env.DB.prepare(sql).bind(church, key)),
    ...chunks(c.headings.map((h, i) => [...h, i]), 'INSERT OR IGNORE INTO bible_headings (church_id, version, book, chapter, verse, ord, text) VALUES ', ([ch, v, t, i]) => `(?1,?2,${book},${ch},${v},${i},${q(t)})`)
      .map(sql => env.DB.prepare(sql).bind(church, key)),
  ];
  return { verses, stmts };
}

async function bookD1(env, s, id, book, c) {
  const ver = await env.DB.prepare('SELECT id FROM bible_versions WHERE church_id = ?1 AND id = ?2').bind(s.church, id).first();
  if (!ver) return fail(404, '먼저 번역본을 만들어 주세요 (PUT /api/v1/bible/versions/{id}).');
  const { verses, stmts } = bookInserts(env, s.church, id, book, c);
  await env.DB.batch([
    env.DB.prepare(
      `UPDATE bible_versions SET verses = verses - (SELECT COUNT(*) FROM bible_verses WHERE church_id = ?1 AND version = ?2 AND book = ?3) + ?4,
         structure = json_set(structure, ?5, json(?6)), imported_at = ?7 WHERE church_id = ?1 AND id = ?2`,
    ).bind(s.church, id, book, verses.length, `$."${book}"`, JSON.stringify(c.counts), Date.now()),
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2 AND book = ?3').bind(s.church, id, book),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2 AND book = ?3').bind(s.church, id, book),
    ...stmts,
  ]);
  return json({ ok: true, version: id, book, verses: verses.length, chapters: c.chapters.length });
}

// ---------- 안전한 넣기 (유료 D1): 넣는 중 칸 → 다 들어간 뒤 한 번에 바꾸기 ----------
/** 넣는 중 칸의 version 값. 번역본 id(VERSION_RE)에는 ~ · : 가 없어 겹치지 않는다 */
const STAGE_PREFIX = '~stage:';
const stageKey = (id, exists) => (exists ? STAGE_PREFIX + id : id);
async function existsD1(env, s, id) {
  return !!(await env.DB.prepare('SELECT 1 AS x FROM bible_versions WHERE church_id = ?1 AND id = ?2').bind(s.church, id).first());
}

/** 시작: 앞서 끊긴 넣기가 남긴 칸을 비운다 (보이는 번역본은 건드리지 않음) */
async function stageD1(env, s, id, exists) {
  const key = stageKey(id, exists);
  await env.DB.batch([
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2').bind(s.church, key),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2').bind(s.church, key),
  ]);
  return json({ ok: true, version: id, stage: exists ? 'replace' : 'new' });
}

/** 책 하나를 넣는 중 칸에 (같은 책을 다시 보내면 그 책만 바꿈). 번역본 줄 · 보이는 본문은 그대로 */
async function stageBookD1(env, s, id, book, c) {
  const key = stageKey(id, await existsD1(env, s, id));
  const { verses, stmts } = bookInserts(env, s.church, key, book, c);
  await env.DB.batch([
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2 AND book = ?3').bind(s.church, key, book),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2 AND book = ?3').bind(s.church, key, book),
    ...stmts,
  ]);
  return json({ ok: true, version: id, book, verses: verses.length, chapters: c.chapters.length, staged: true });
}

/**
 * 바꾸기: 넣는 중 칸의 절 수가 a.expectVerses 와 같을 때만. a.books(책 번호 배열)를 주면 그 책만 바꾸고 다른 책은 그대로.
 * 옛 본문 지우기 · 칸 옮기기 · 번역본 줄 고치기를 D1 batch 하나(한 트랜잭션)로 — 중간에 실패하면 모두 되돌아가 옛 번역본이 그대로 남는다.
 */
async function commitD1(env, s, id, meta, a, exists) {
  const key = stageKey(id, exists);
  const expect = a.expectVerses;
  if (!Number.isInteger(expect) || expect < 1) return fail(400, 'expectVerses(넣은 절 수)를 주세요.');
  let only = null;
  if (a.books !== undefined) {
    if (!Array.isArray(a.books) || !a.books.length || !a.books.every(b => Number.isInteger(b) && b >= 1 && b <= 66)) return fail(400, 'books 는 1~66 책 번호 배열입니다.');
    only = [...new Set(a.books)].sort((x, y) => x - y);
  }
  // 넣는 중 칸의 장마다 절 수 (설치판 reload_structure · bible-import.mjs 와 같이: 장 자리에 가장 큰 절 번호, 빠진 장은 0)
  const rows = (await env.DB.prepare('SELECT book, chapter, MAX(verse) AS m, COUNT(*) AS n FROM bible_verses WHERE church_id = ?1 AND version = ?2 GROUP BY book, chapter ORDER BY book, chapter')
    .bind(s.church, key).all()).results || [];
  const staged = rows.reduce((n, r) => n + r.n, 0);
  const keep = { ok: false, kept: true };
  if (staged !== expect) {
    return json({ ...keep, error: `넣은 절이 ${staged}개로 ${expect}개와 다릅니다. 번역본은 그대로입니다 (넣기를 처음부터 다시 하세요).`, code: 'stage_mismatch', staged, expect }, 409);
  }
  const built = {};
  for (const r of rows) {
    const ch = (built[r.book] ||= []);
    while (ch.length < r.chapter) ch.push(0);
    ch[r.chapter - 1] = r.m;
  }
  const stagedBooks = Object.keys(built).map(Number);
  if (only && (stagedBooks.length !== only.length || stagedBooks.some((b, i) => b !== only[i]))) {
    return json({ ...keep, error: `넣은 책(${stagedBooks.join(',')})이 바꿀 책(${only.join(',')})과 다릅니다. 번역본은 그대로입니다.`, code: 'stage_mismatch' }, 409);
  }
  let structure = built;
  if (only && exists) {
    const old = await env.DB.prepare('SELECT structure FROM bible_versions WHERE church_id = ?1 AND id = ?2').bind(s.church, id).first();
    try { structure = { ...JSON.parse(old?.structure || '{}'), ...built }; } catch { structure = built; }
  }
  const inBooks = only ? ` AND book IN (${only.join(',')})` : ''; // 정수만 (위에서 확인)
  const stmts = [];
  if (exists) {
    stmts.push(
      env.DB.prepare(`DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2${inBooks}`).bind(s.church, id),
      env.DB.prepare(`DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2${inBooks}`).bind(s.church, id),
      env.DB.prepare('UPDATE bible_verses SET version = ?2 WHERE church_id = ?1 AND version = ?3').bind(s.church, id, key),
      env.DB.prepare('UPDATE bible_headings SET version = ?2 WHERE church_id = ?1 AND version = ?3').bind(s.church, id, key),
    );
  }
  stmts.push(env.DB.prepare(
    `INSERT INTO bible_versions (church_id, id, name, license_note, verses, language, structure, imported_at)
       VALUES (?1, ?2, ?3, ?4, (SELECT COUNT(*) FROM bible_verses WHERE church_id = ?1 AND version = ?2), ?5, ?6, ?7)
     ON CONFLICT (church_id, id) DO UPDATE SET name = excluded.name, license_note = excluded.license_note, verses = excluded.verses,
       language = excluded.language, structure = excluded.structure, imported_at = excluded.imported_at`,
  ).bind(s.church, id, meta.name, meta.licenseNote, meta.language, JSON.stringify(structure), Date.now()));
  await env.DB.batch(stmts);
  const v = await env.DB.prepare('SELECT verses, imported_at AS importedAt FROM bible_versions WHERE church_id = ?1 AND id = ?2').bind(s.church, id).first();
  return json({ ok: true, version: id, verses: v?.verses ?? null, importedAt: v?.importedAt ?? null, replaced: exists ? (only ? 'books' : 'all') : 'new', books: stagedBooks });
}

async function deleteD1(env, s, id) {
  const r = await env.DB.batch([
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2').bind(s.church, id),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2').bind(s.church, id),
    env.DB.prepare('DELETE FROM bible_versions WHERE church_id = ?1 AND id = ?2').bind(s.church, id),
    // 끊긴 안전한 넣기가 남긴 칸도 (보이지 않던 것)
    env.DB.prepare('DELETE FROM bible_verses WHERE church_id = ?1 AND version = ?2').bind(s.church, STAGE_PREFIX + id),
    env.DB.prepare('DELETE FROM bible_headings WHERE church_id = ?1 AND version = ?2').bind(s.church, STAGE_PREFIX + id),
  ]);
  if (!r[2].meta.changes) return fail(404, '그런 번역본이 없습니다.');
  return json({ ok: true, deleted: true });
}

export { bookD1, versionD1, chunks, utf8Len, SQL_MAX_BYTES, STAGE_PREFIX };
