// 웹 계정 PC 열쇠 확인 (docs/web/desktop-login.md). auth.mjs · data · cue 가 같이 쓴다 — Cloudflare 전용 API · 페이지를 들이지 않는다 (단위 시험이 읽음).
import * as auth from '../auth.mjs';
import * as guard from '../guard.mjs';
import { validChurch } from '../protocol.mjs';

export const KEY_IDLE_MS = 180 * 86400_000;
const enc = new TextEncoder();
const hex = b => [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join('');
export const KEY_RE = /^wpd1_([A-Za-z0-9]{10})_([A-Za-z0-9]{32})$/;
export async function hmac(env, text) {
  const key = await crypto.subtle.importKey('raw', enc.encode(env.AUTH_SECRET), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return new Uint8Array(await crypto.subtle.sign('HMAC', key, enc.encode(text)));
}
export const keyHash = async (env, id, secret) => hex(await hmac(env, `pc:${id}:${secret}`));
/** 이 교회에서 그 계정이 지금 맡은 역할 (owner · editor · viewer) | null */
export async function memberRole(env, church, subject) {
  const r = await env.DB.prepare(
    'SELECT m.role AS role FROM members m JOIN churches h ON h.id = m.church_id WHERE m.church_id = ?1 AND m.subject = ?2 AND m.disabled_at IS NULL AND h.disabled_at IS NULL',
  ).bind(church, subject).first();
  return r?.role || null;
}
// ---------- 열쇠 확인 (설치판이 보낸 Bearer) ----------
const live = new Map(); // `${church}/${id}` → { ok, role, at } (30초)
const LIVE_MS = 30_000;
export function forget(id) { for (const k of live.keys()) if (k.endsWith(`/${id}`)) live.delete(k); }

/** 'wpd1_…' → 살아 있는 열쇠 줄 | null (틀리면 틀린 횟수를 센다) */
export async function keyRow(env, text, ip, now = Date.now()) {
  const m = KEY_RE.exec(String(text || ''));
  if (!m) return null;
  if (guard.throttled('fail', ip || '-', guard.MEM_LIMITS.failures, now, false)) return null;
  const row = await env.DB.prepare('SELECT * FROM desktop_keys WHERE id = ?1').bind(m[1]).first();
  const ok = row && auth.safeEqual(row.secret_hash, await keyHash(env, m[1], m[2])) && !row.revoked_at && row.expires_at > now;
  if (!ok) { guard.throttled('fail', ip || '-', guard.MEM_LIMITS.failures, now, true); return null; }
  // 하루에 한 번만: 마지막 사용 · 180일 늘리기
  if (!row.last_used_at || now - row.last_used_at > 86400_000) {
    await env.DB.prepare('UPDATE desktop_keys SET last_used_at = ?2, expires_at = ?3 WHERE id = ?1').bind(row.id, now, now + KEY_IDLE_MS).run();
  }
  return row;
}

/** 이 교회에 붙어도 되는가 → { ok, role(사람 역할), why } */
export async function churchAccess(env, church, key, now = Date.now()) {
  if (key.scope_church && key.scope_church !== church) return { ok: false, why: 'scope' };
  const role = await memberRole(env, church, key.subject);
  if (!role) return { ok: false, why: 'member' };
  const dkc = await env.DB.prepare('SELECT revoked_at AS r FROM desktop_key_churches WHERE church_id = ?1 AND key_id = ?2').bind(church, key.id).first();
  if (dkc?.r) return { ok: false, why: 'blocked' };
  if (!dkc) await env.DB.prepare('INSERT INTO desktop_key_churches (church_id, key_id, created_at, last_used_at) VALUES (?1, ?2, ?3, ?3) ON CONFLICT DO NOTHING').bind(church, key.id, now).run();
  return { ok: true, role };
}

/**
 * auth.verify 가 '교회.wpd1_…' 을 여기로 넘긴다. 설치판 연결(bridge) 자리로만 — 브라우저 로그인 · 출력 열쇠 자리에는 쓰지 못한다.
 * 보기만 역할은 송출 · 동기화 · 중계 큐를 보내지 못한다.
 */
export async function verifyChurchKey(env, church, secret, roles, ip, now = Date.now()) {
  const bad = { ok: false, status: 401, error: '이 PC 의 웹 계정 연결이 끝났습니다. 설치판에서 다시 로그인해 주세요.' };
  if (!roles.includes('bridge') || !validChurch(church)) return bad;
  const key = await keyRow(env, secret, ip, now);
  if (!key) return bad;
  const a = await churchAccess(env, church, key, now);
  if (!a.ok) return { ok: false, status: 403, error: a.why === 'blocked' ? '이 교회 주인이 이 PC 연결을 끊었습니다.' : '이 계정은 그 교회 사람이 아닙니다.' };
  if (a.role === 'viewer') return { ok: false, status: 403, error: '보기만 역할은 설치판에서 송출 · 동기화 · 중계 큐를 보낼 수 없습니다.' };
  live.set(`${church}/${key.id}`, { ok: true, at: now });
  return { ok: true, role: 'bridge', cred: `p:${key.id}` };
}

/** auth.credentialAlive 의 'p:' 열쇠 (30초 기억) */
export async function desktopAlive(env, church, cred, now = Date.now()) {
  const id = String(cred).slice(2);
  const k = `${church}/${id}`;
  const hit = live.get(k);
  if (hit && now - hit.at < LIVE_MS) return hit.ok;
  const key = await env.DB.prepare('SELECT * FROM desktop_keys WHERE id = ?1').bind(id).first();
  let ok = !!key && !key.revoked_at && key.expires_at > now;
  if (ok) { const a = await churchAccess(env, church, key, now); ok = a.ok && a.role !== 'viewer'; }
  if (live.size > 5000) live.clear();
  live.set(k, { ok, at: now });
  return ok;
}

/** 주인 화면 '사용 기능' (send · sync · cue). 같은 Worker 에서 10분에 한 번만 쓴다 */
const used = new Map();
export async function noteUse(env, church, cred, what, now = Date.now()) {
  if (!String(cred).startsWith('p:')) return;
  const id = String(cred).slice(2), k = `${church}/${id}/${what}`;
  if (now - (used.get(k) || 0) < 600_000) return;
  used.set(k, now);
  if (used.size > 5000) used.clear();
  const row = await env.DB.prepare('SELECT uses FROM desktop_key_churches WHERE church_id = ?1 AND key_id = ?2').bind(church, id).first();
  const set = new Set(String(row?.uses || '').split(',').filter(Boolean));
  set.add(what);
  await env.DB.prepare('UPDATE desktop_key_churches SET uses = ?3, last_used_at = ?4 WHERE church_id = ?1 AND key_id = ?2').bind(church, id, [...set].sort().join(','), now).run();
}

