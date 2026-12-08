// 웹 계정으로 설치판 로그인 (docs/web/desktop-login.md). 사관님 결정: 계정 단위 PC 열쇠(Q1) · 루프백 우선 + 6자리 확인 코드 · 막히면 1회용 마무리 코드(Q3).
//
//   설치판 → POST /auth/desktop/start {challenge, port, name, app, os}      → {id, code(6자리), url(승인 화면), expiresAt}
//   브라우저 → GET  /auth/desktop/approve?r=<id>                            (로그인 안 했으면 /login?next=… 로)
//            GET  /auth/desktop/info?r=<id>                               승인 화면이 보일 것 + CSRF 표
//            POST /auth/desktop/approve {r, name, csrf}                  → {redirect: http://127.0.0.1:<서버가 기억한 포트>/callback?r=&x=, manual}
//            POST /auth/desktop/cancel  {r, csrf}
//            GET  /auth/desktop/done?r=<id>                              끝 화면 (설치판 루프백이 여기로 돌려보냄)
//   설치판 → POST /auth/desktop/token {id, verifier, x | manual}         → {key:'wpd1_<id>_<비밀>', account, churches, church}
//   설치판 → GET  /api/v1/desktop/me · POST /api/v1/desktop/logout     (Authorization: Bearer wpd1_…)
//   설치판 → 교회 일: Authorization: Bearer <교회>.wpd1_…               (auth.verify 가 verifyChurchKey 로 넘김 — 설치판 연결 열쇠와 같은 자리)
//   주인   → GET /api/v1/desktops · PATCH/DELETE /api/v1/desktops/{id}  (이 교회에서 끊기 · 이름)
//
// 지키는 것
// - 구글 토큰 · 비밀번호는 설치판에 가지 않는다. 설치판은 PC 열쇠만 받고, 서버에는 그 HMAC 만 둔다.
// - 루프백 주소는 설치판이 start 에서 보낸 포트로 서버가 만든다(127.0.0.1 고정) — 브라우저 주소의 값으로 어디로 보낼지 정하지 않는다(열린 리디렉션 없음).
// - 승인은 같은 곳 · x-worshipcue 머리글 · 요청과 로그인에 묶인 CSRF 표(HMAC)가 모두 맞아야 한다.
// - 교환 코드 · 마무리 코드는 1회용 · 5분 · 틀리면 5번까지, 그리고 설치판이 만든 verifier(PKCE)가 맞아야 한다 → 코드가 새어도 다른 PC 가 받지 못한다.
// - 열쇠: 마지막으로 쓴 뒤 180일 · 계정마다 10대(넘으면 가장 오래 안 쓴 PC 를 끊음) · 로그아웃 · 주인 '끊기' · 사람 계정을 지우면 바로 못 씀.
import * as auth from '../auth.mjs';
import * as guard from '../guard.mjs';
import { fail, json, validChurch } from '../protocol.mjs';
import { page } from '../pages.mjs';
import { readBody } from '../data/documents.mjs';
import { parseCred } from '../identity/members.mjs';
import { leaveCfg, loginUrl } from '../identity/account.mjs';
import * as keys from './keys.mjs';
import { forget, keyRow, memberRole } from './keys.mjs';
export { desktopAlive, noteUse, verifyChurchKey } from './keys.mjs';

export const REQUEST_MS = 5 * 60_000;
const KEY_IDLE_MS = keys.KEY_IDLE_MS;
export const MAX_KEYS = 10;
export const MAX_TRIES = 5;
const enc = new TextEncoder();
const b64u = b => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const hex = b => [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join('');
const ipOf = request => request.headers.get('cf-connecting-ip') || 'local';
const sameOrigin = (request, url) => { const o = request.headers.get('origin'); return !o || o === url.origin; };
const ID_RE = /^[A-Za-z0-9]{32}$/;
/** 마무리 코드 글자: 헷갈리는 0 O 1 I L 을 뺀 대문자 · 숫자 */
const MANUAL_ALPHA = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';

const keyHash = (env, id, secret) => keys.keyHash(env, id, secret);
const hmac = (env, text) => keys.hmac(env, text);
/** 루프백으로 넘기는 교환 코드 (저장하지 않고 다시 계산) */
const exchangeOf = async (env, row) => b64u(await hmac(env, `dx:${row.id}:${row.approved_at}`)).slice(0, 32);
/** 루프백이 막혔을 때 사람이 옮겨 적는 마무리 코드 'K7M-492' (저장하지 않고 다시 계산) */
async function manualOf(env, row) {
  const h = await hmac(env, `dm:${row.id}:${row.approved_at}`);
  const c = [...h.slice(0, 6)].map(b => MANUAL_ALPHA[b % MANUAL_ALPHA.length]).join('');
  return `${c.slice(0, 3)}-${c.slice(3)}`;
}
const normManual = s => String(s || '').toUpperCase().replace(/[^A-Z0-9]/g, '');
/** 승인 화면의 CSRF 표: 요청 id + 지금 로그인(쿠키의 열쇠 칸)에 묶인다 */
const csrfOf = async (env, id, s) => b64u(await hmac(env, `dcsrf:${id}:${s.church}:${s.cred}`)).slice(0, 32);
async function sha256b64u(text) {
  return b64u(await crypto.subtle.digest('SHA-256', enc.encode(text)));
}
const clean = (v, n) => String(v ?? '').replace(/[\u0000-\u001f\u007f<>]/g, '').trim().slice(0, n);
/** 계정이 들어갈 수 있는 교회 [{id, name, role}] (비밀번호 계정은 scope 교회만) */
async function churchesOf(env, key) {
  const rows = (await env.DB.prepare(
    `SELECT m.church_id AS id, h.name AS name, m.role AS role FROM members m JOIN churches h ON h.id = m.church_id
     WHERE m.subject = ?1 AND m.disabled_at IS NULL AND h.disabled_at IS NULL ${key.scope_church ? 'AND m.church_id = ?2' : ''} ORDER BY m.created_at LIMIT 20`,
  ).bind(...(key.scope_church ? [key.subject, key.scope_church] : [key.subject])).all()).results;
  if (!rows.length) return [];
  const blocked = new Set((await env.DB.prepare(`SELECT church_id AS c FROM desktop_key_churches WHERE key_id = ?1 AND revoked_at IS NOT NULL`).bind(key.id).all()).results.map(x => x.c));
  return rows.map(r => ({ id: r.id, name: r.name, role: r.role, blocked: blocked.has(r.id) }));
}

// ---------- 로그인 요청 ----------
async function start(request, env, url) {
  if (!auth.configured(env)) return fail(503, '로그인이 아직 설정되지 않았습니다.');
  const ip = ipOf(request), now = Date.now();
  if (guard.throttled('dstart', ip, 20, now)) return fail(429, '로그인 요청이 너무 많습니다. 잠시 뒤에 다시 해 보세요.');
  const b = await readBody(request, 2000);
  if (b.error) return b.error;
  const a = b.value || {};
  const port = Number(a.port);
  if (typeof a.challenge !== 'string' || !/^[A-Za-z0-9_-]{43}$/.test(a.challenge)) return fail(400, 'challenge 가 올바르지 않습니다.');
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return fail(400, '루프백 포트가 올바르지 않습니다.');
  const id = auth.randomText(32);
  const n = crypto.getRandomValues(new Uint32Array(1))[0] % 1_000_000;
  const code = String(n).padStart(6, '0');
  await env.DB.prepare('INSERT INTO desktop_requests (id, code, challenge, port, name, app, os, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)')
    .bind(id, code, a.challenge, port, clean(a.name, 60), clean(a.app, 60), clean(a.os, 30), now, now + REQUEST_MS).run();
  if (Math.random() < 0.05) await env.DB.prepare('DELETE FROM desktop_requests WHERE expires_at < ?1').bind(now - 86400_000).run().catch(() => null);
  return json({ ok: true, id, code, url: `${url.origin}/auth/desktop/approve?r=${id}`, expiresAt: now + REQUEST_MS });
}

async function requestRow(env, id) {
  if (!ID_RE.test(String(id || ''))) return null;
  return env.DB.prepare('SELECT * FROM desktop_requests WHERE id = ?1').bind(id).first();
}
const stateOf = (row, now = Date.now()) => (!row ? 'missing' : row.canceled_at ? 'canceled' : row.done_at ? 'done' : row.expires_at <= now ? 'expired' : row.approved_at ? 'approved' : 'pending');

/** 승인 화면을 볼 수 있는 로그인: 사람 계정(구글 · 비밀번호 · Access)만. 돌려줌 { s, m } | Response */
async function personOf(request, env) {
  const s = await auth.sessionOf(request, env);
  if (!s) return null;
  const p = parseCred(s.cred);
  if (!p) return { s, m: null };
  const m = await env.DB.prepare('SELECT * FROM members WHERE church_id = ?1 AND id = ?2 AND disabled_at IS NULL').bind(s.church, p.id).first();
  return { s, m };
}

async function info(request, env, url) {
  const row = await requestRow(env, url.searchParams.get('r'));
  const who = await personOf(request, env);
  if (!who) return fail(401, '로그인이 필요합니다.');
  if (!who.m) return fail(403, '사람 계정(구글 · 이름과 비밀번호)으로 로그인해야 PC 를 연결할 수 있습니다. 기기 열쇠로 들어온 브라우저입니다.', { code: 'not-person' });
  const st = stateOf(row);
  if (st === 'missing') return fail(404, '없는 요청입니다. 설치판에서 로그인을 다시 눌러 주세요.');
  const key = { subject: who.m.subject, scope_church: who.m.subject.startsWith('pw:') ? who.s.church : null, id: '' };
  const churches = await churchesOf(env, key);
  const out = {
    ok: true, state: st, code: row.code, name: row.name, app: row.app, os: row.os, createdAt: row.created_at, expiresAt: row.expires_at,
    account: { who: who.m.label || who.m.email || who.m.subject.replace(/^pw:/, ''), email: who.m.email || '' },
    church: who.s.church, churches: churches.map(({ id, name, role }) => ({ id, name, role })),
    csrf: await csrfOf(env, row.id, who.s),
  };
  // 이미 승인했고 아직 설치판이 받지 않았으면, 승인한 그 계정에게만 마무리 코드를 다시 보여 준다 (루프백이 막혀 돌아온 경우)
  if (st === 'approved' && row.subject === who.m.subject) out.manual = await manualOf(env, row);
  return json(out);
}

async function approve(request, env, url) {
  if (!sameOrigin(request, url) || request.headers.get('x-worshipcue') !== '1') return fail(403, '다른 곳에서 온 요청입니다.');
  const b = await readBody(request, 2000);
  if (b.error) return b.error;
  const a = b.value || {};
  const row = await requestRow(env, a.r);
  const who = await personOf(request, env);
  if (!who) return fail(401, '로그인이 필요합니다.');
  if (!who.m) return fail(403, '사람 계정으로 로그인해야 PC 를 연결할 수 있습니다.');
  if (!row) return fail(404, '없는 요청입니다.');
  if (!auth.safeEqual(String(a.csrf || ''), await csrfOf(env, row.id, who.s))) return fail(403, '승인 화면을 다시 열어 주세요 (확인 표가 맞지 않음).');
  const st = stateOf(row);
  if (st !== 'pending') return fail(409, { approved: '이미 승인한 요청입니다.', done: '이미 연결을 마친 요청입니다.', expired: '시간이 지났습니다. 설치판에서 로그인을 다시 눌러 주세요.', canceled: '취소한 요청입니다.' }[st] || '쓸 수 없는 요청입니다.', { state: st });
  const now = Date.now();
  const name = clean(a.name, 60) || row.name || 'PC';
  const scope = who.m.subject.startsWith('pw:') ? who.s.church : null;
  const r = await env.DB.prepare('UPDATE desktop_requests SET subject = ?2, scope_church = ?3, approved_at = ?4, approved_church = ?5, name = ?6, expires_at = ?7 WHERE id = ?1 AND approved_at IS NULL AND canceled_at IS NULL')
    .bind(row.id, who.m.subject, scope, now, who.s.church, name, now + REQUEST_MS).run();
  if (!r.meta.changes) return fail(409, '이미 승인한 요청입니다.');
  const done = { ...row, approved_at: now };
  const x = await exchangeOf(env, done);
  // 루프백 주소: 서버가 기억한 포트로만 (브라우저가 보낸 값은 쓰지 않는다)
  return json({ ok: true, redirect: `http://127.0.0.1:${row.port}/callback?r=${row.id}&x=${x}`, manual: await manualOf(env, done), name, expiresAt: now + REQUEST_MS });
}

async function cancel(request, env, url) {
  if (!sameOrigin(request, url) || request.headers.get('x-worshipcue') !== '1') return fail(403, '다른 곳에서 온 요청입니다.');
  const b = await readBody(request, 1000);
  if (b.error) return b.error;
  const row = await requestRow(env, b.value?.r);
  const who = await personOf(request, env);
  if (!who) return fail(401, '로그인이 필요합니다.');
  if (!row || !auth.safeEqual(String(b.value?.csrf || ''), await csrfOf(env, row.id, who.s))) return fail(403, '승인 화면을 다시 열어 주세요.');
  await env.DB.prepare('UPDATE desktop_requests SET canceled_at = ?2 WHERE id = ?1 AND done_at IS NULL').bind(row.id, Date.now()).run();
  return json({ ok: true });
}

/** 설치판이 열쇠를 받는다 (루프백의 교환 코드 x 또는 사람이 옮겨 적은 마무리 코드) */
async function token(request, env, url) {
  const ip = ipOf(request), now = Date.now();
  if (guard.throttled('dtoken', ip, 30, now)) return fail(429, '요청이 너무 많습니다. 잠시 뒤에 다시 해 보세요.');
  const b = await readBody(request, 2000);
  if (b.error) return b.error;
  const a = b.value || {};
  const row = await requestRow(env, a.id);
  const st = stateOf(row, now);
  if (st !== 'approved') {
    const msg = { pending: '브라우저에서 아직 허용하지 않았습니다.', done: '이미 쓴 코드입니다. 설치판에서 로그인을 다시 눌러 주세요.', expired: '시간이 지났습니다. 설치판에서 로그인을 다시 눌러 주세요.', canceled: '브라우저에서 취소했습니다.' }[st];
    return fail(st === 'pending' ? 409 : 410, msg || '없는 요청입니다.', { state: st });
  }
  if (row.tries >= MAX_TRIES) return fail(410, '코드를 여러 번 틀렸습니다. 설치판에서 로그인을 다시 눌러 주세요.', { state: 'locked' });
  const okVerifier = typeof a.verifier === 'string' && a.verifier.length >= 43 && a.verifier.length <= 128 && auth.safeEqual(await sha256b64u(a.verifier), row.challenge);
  const okCode = typeof a.x === 'string' && a.x ? auth.safeEqual(a.x, await exchangeOf(env, row)) : normManual(a.manual).length === 6 && auth.safeEqual(normManual(a.manual), normManual(await manualOf(env, row)));
  if (!okVerifier || !okCode) {
    await env.DB.prepare('UPDATE desktop_requests SET tries = tries + 1 WHERE id = ?1').bind(row.id).run();
    return fail(401, okVerifier ? '코드가 맞지 않습니다. 브라우저 끝 화면의 코드를 그대로 넣어 주세요.' : '이 PC 에서 시작한 로그인이 아닙니다.', { left: Math.max(0, MAX_TRIES - row.tries - 1) });
  }
  // 한 번만: done_at 을 먼저 잡는다 (동시에 두 번 와도 하나만)
  const kid = auth.newId(), secret = auth.randomText(32);
  const claim = await env.DB.prepare('UPDATE desktop_requests SET done_at = ?2, key_id = ?3 WHERE id = ?1 AND done_at IS NULL').bind(row.id, now, kid).run();
  if (!claim.meta.changes) return fail(410, '이미 쓴 코드입니다.', { state: 'done' });
  const m = await env.DB.prepare('SELECT label, email FROM members WHERE church_id = ?1 AND subject = ?2').bind(row.approved_church, row.subject).first();
  const who = m?.label || m?.email || row.subject.replace(/^pw:/, '');
  // 한도: 계정마다 MAX_KEYS 대 — 넘으면 가장 오래 안 쓴 PC 를 끊는다
  const mine = (await env.DB.prepare('SELECT id, label, COALESCE(last_used_at, created_at) AS t FROM desktop_keys WHERE subject = ?1 AND revoked_at IS NULL AND expires_at > ?2 ORDER BY t').bind(row.subject, now).all()).results;
  const dropped = [];
  for (const k of mine.slice(0, Math.max(0, mine.length - MAX_KEYS + 1))) {
    await env.DB.prepare("UPDATE desktop_keys SET revoked_at = ?2, revoked_by = 'limit' WHERE id = ?1").bind(k.id, now).run();
    forget(k.id);
    dropped.push(k.label);
  }
  await env.DB.prepare('INSERT INTO desktop_keys (id, subject, scope_church, label, who, app, os, secret_hash, created_at, last_used_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)')
    .bind(kid, row.subject, row.scope_church, row.name, who, row.app, row.os, await keyHash(env, kid, secret), now, now + KEY_IDLE_MS).run();
  const key = { id: kid, subject: row.subject, scope_church: row.scope_church };
  const churches = await churchesOf(env, key);
  // 주인 화면에 바로 보이게: 들어갈 수 있는 교회마다 줄을 만든다
  for (const c of churches) await env.DB.prepare('INSERT INTO desktop_key_churches (church_id, key_id, created_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING').bind(c.id, kid, now).run();
  return json({ ok: true, key: `wpd1_${kid}_${secret}`, keyId: kid, name: row.name, account: { who, email: m?.email || '' }, churches, church: row.approved_church, dropped });
}

// ---------- 설치판의 계정 길 (Bearer wpd1_…) ----------
async function desktopApi(request, env, url) {
  const text = (request.headers.get('authorization') || '').replace(/^Bearer\s+/i, '').trim();
  const key = await keyRow(env, text, ipOf(request));
  if (!key) return fail(401, '이 PC 의 웹 계정 연결이 끝났습니다. 설치판에서 다시 로그인해 주세요.', { code: 'key' });
  if (url.pathname === '/api/v1/desktop/me' && request.method === 'GET') {
    const churches = await churchesOf(env, key);
    return json({ ok: true, account: { who: key.who, email: '' }, key: { id: key.id, name: key.label, createdAt: key.created_at, expiresAt: key.expires_at }, churches });
  }
  if (url.pathname === '/api/v1/desktop/logout' && request.method === 'POST') {
    await env.DB.prepare("UPDATE desktop_keys SET revoked_at = ?2, revoked_by = 'self' WHERE id = ?1 AND revoked_at IS NULL").bind(key.id, Date.now()).run();
    forget(key.id);
    await closeEverywhere(env, key.id);
    return json({ ok: true });
  }
  return fail(404, '없는 주소입니다.');
}

/** 그 PC 로 붙어 있던 실시간 연결을 끊는다 (교회마다의 중계실) */
async function closeEverywhere(env, id, only = null) {
  const list = only ? [only] : (await env.DB.prepare('SELECT church_id AS c FROM desktop_key_churches WHERE key_id = ?1').bind(id).all()).results.map(x => x.c);
  for (const c of list) {
    await env.ROOMS.get(env.ROOMS.idFromName(c)).fetch(new Request(`https://room/internal/revoke?cred=${encodeURIComponent(`p:${id}`)}`)).catch(() => null);
  }
}

// ---------- 주인 화면 ----------
export async function handle(request, env, url, s, r) {
  const now = Date.now();
  if (r.op === 'list') {
    const rows = (await env.DB.prepare(
      `SELECT k.id, k.label, k.who, k.app, k.os, k.subject, k.created_at AS createdAt, c.last_used_at AS lastUsedAt, c.uses, m.role, m.email
       FROM desktop_key_churches c JOIN desktop_keys k ON k.id = c.key_id
       JOIN members m ON m.church_id = c.church_id AND m.subject = k.subject AND m.disabled_at IS NULL
       WHERE c.church_id = ?1 AND c.revoked_at IS NULL AND k.revoked_at IS NULL AND k.expires_at > ?2 AND (k.scope_church IS NULL OR k.scope_church = ?1)
       ORDER BY COALESCE(c.last_used_at, k.created_at) DESC LIMIT 100`,
    ).bind(s.church, now).all()).results;
    // 지금 이 교회 중계실에 붙어 있는 설치판 (송출)
    let online = [];
    try { const st = await env.ROOMS.get(env.ROOMS.idFromName(s.church)).fetch(new Request('https://room/internal/creds')).then(x => x.json()); online = st.creds || []; } catch { /* 방 없음 */ }
    return json({ ok: true, desktops: rows.map(x => ({ id: x.id, name: x.label, who: x.who || x.email || '', email: x.email || '', role: x.role, app: x.app, os: x.os, uses: String(x.uses || '').split(',').filter(Boolean), createdAt: x.createdAt, lastUsedAt: x.lastUsedAt, online: online.includes(`p:${x.id}`) })) });
  }
  const id = url.pathname.split('/').pop();
  const exists = await env.DB.prepare('SELECT 1 AS x FROM desktop_key_churches WHERE church_id = ?1 AND key_id = ?2 AND revoked_at IS NULL').bind(s.church, id).first();
  if (!exists) return fail(404, '그런 PC 가 없습니다.');
  if (r.op === 'revoke') {
    await env.DB.prepare('UPDATE desktop_key_churches SET revoked_at = ?3, revoked_by = ?4 WHERE church_id = ?1 AND key_id = ?2').bind(s.church, id, now, String(s.cred).split(':').slice(0, 2).join(':')).run();
    forget(id);
    await closeEverywhere(env, id, s.church);
    return json({ ok: true });
  }
  if (r.op === 'rename') {
    const b = await readBody(request, 500);
    if (b.error) return b.error;
    const name = clean(b.value?.name, 60);
    if (!name) return fail(400, 'PC 이름을 적어 주세요.');
    await env.DB.prepare('UPDATE desktop_keys SET label = ?2 WHERE id = ?1').bind(id, name).run();
    return json({ ok: true, name });
  }
  return fail(404, '없는 주소입니다.');
}

// ---------- 입구 ----------
/** index.mjs 가 로그인 확인 전에 부른다. 해당 없으면 null */
export async function publicRoute(request, env, url) {
  const p = url.pathname, m = request.method;
  if (p === '/auth/desktop/start' && m === 'POST') return start(request, env, url);
  if (p === '/auth/desktop/token' && m === 'POST') return token(request, env, url);
  if (p === '/auth/desktop/info' && m === 'GET') return info(request, env, url);
  if (p === '/auth/desktop/approve' && m === 'POST') return approve(request, env, url);
  if (p === '/auth/desktop/cancel' && m === 'POST') return cancel(request, env, url);
  if ((p === '/auth/desktop/approve' || p === '/auth/desktop/done') && m === 'GET') {
    const r = url.searchParams.get('r') || '';
    if (!ID_RE.test(r)) return fail(404, '없는 요청입니다.');
    const s = await auth.sessionOf(request, env);
    if (!s) return Response.redirect(loginUrl(request, env), 302);
    return page('desktop', { mode: p.endsWith('done') ? 'done' : 'approve', r, church: s.church, ...leaveCfg(env, s, url.href) });
  }
  if (p.startsWith('/api/v1/desktop/')) return desktopApi(request, env, url);
  return null;
}
