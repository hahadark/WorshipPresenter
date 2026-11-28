// 틀린 로그인 · 로그인 없는 요청 막기 (점검 2026-11-28 5 · 6 · 15번). auth.mjs · identity/*.mjs 가 같이 쓴다.
// 1) D1 앞의 isolate 메모리 막이 — 주소마다 1분에 몇 번 넘게 틀리거나(로그인) 로그인 없는 길을 두드리면 D1 을 읽고 쓰기 전에 429.
//    Worker 요청 수 자체는 코드로 줄일 수 없다(요청이 와야 막으니까) — 그것은 유료 플랜 또는 사용자 도메인의 속도 제한 규칙(WAF) 몫 (docs/web/security.md).
// 2) D1 기록(auth_failures) — 없는 교회에는 쓰지 않고, 하루 지난 줄은 가끔 지운다.
// 3) PIN 은 교회 전체 15분 30번 + 하루 상한(PIN_DAY) — 풀리면 다시 1 부터 세던 것(하루 약 2,880번)을 막는다.
export const ipOf = request => request.headers.get('cf-connecting-ip') || 'local';

const mem = new Map(); // `${kind}:${ip}` → { n, at }
const MEM_MAX = 20_000;
/** 메모리 막이: 이번 1분에 kind 를 limit 번 넘게 했으면 true. hit=false 면 세지 않고 보기만 */
export function throttled(kind, ip, limit, now = Date.now(), hit = true, windowMs = 60_000) {
  const key = `${kind}:${ip}`;
  let r = mem.get(key);
  if (!r || now - r.at >= windowMs) r = { n: 0, at: now };
  if (hit) r.n += 1;
  if (mem.size > MEM_MAX) mem.clear();
  mem.set(key, r);
  return r.n > limit;
}
/** 시험용: 메모리 막이를 비움 */
export function resetThrottle() { mem.clear(); }

/** 1분에 주소마다: 틀린 로그인(모든 길 합) · 로그인 없는 요청 (페이지 · /health · 404 · /auth/*) */
export const MEM_LIMITS = { failures: 20, anon: 300 };

const WINDOW = 15 * 60_000, LOCK_MAX = 15 * 60_000, DAY = 86400_000;
export async function lockedUntil(env, church, scope, now = Date.now()) {
  const r = await env.DB.prepare('SELECT locked_until AS u FROM auth_failures WHERE church_id = ?1 AND scope = ?2').bind(church, scope).first();
  return r && r.u > now ? r.u : 0;
}
/**
 * 틀린 것 하나 적기. step 번마다 잠금(lock → 두 배씩, 최대 max). window 안에서만 이어 센다.
 * 돌려줌: 새 셈
 */
export async function noteFailure(env, church, scope, now = Date.now(), { step = 5, lock = 30_000, max = LOCK_MAX, window = WINDOW } = {}) {
  const r = await env.DB.prepare('SELECT count AS n, updated_at AS at, locked_until AS u FROM auth_failures WHERE church_id = ?1 AND scope = ?2').bind(church, scope).first();
  // 창(window)은 처음 틀린 때가 아니라 마지막 틀린 때부터 — 다만 하루 상한(window=DAY)은 잠긴 동안 다시 세지 않는다
  const n = r && now - r.at < window ? r.n + 1 : 1;
  const until = n % step === 0 ? now + Math.min(lock * 2 ** (n / step - 1), max) : (r && r.u > now ? r.u : 0);
  await env.DB.prepare(
    'INSERT INTO auth_failures (church_id, scope, count, locked_until, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (church_id, scope) DO UPDATE SET count = ?3, locked_until = ?4, updated_at = ?5',
  ).bind(church, scope, n, until, now).run();
  if (Math.random() < 0.02) await sweep(env, now).catch(() => null);
  return n;
}
/** 하루 넘게 지났고 잠기지 않은 줄을 지운다 (auth_failures 가 끝없이 늘지 않게) */
export async function sweep(env, now = Date.now()) {
  await env.DB.prepare('DELETE FROM auth_failures WHERE updated_at < ?1 AND locked_until < ?2').bind(now - DAY - 60_000, now).run();
}
/** 그 교회가 있는가 (없는 교회 이름으로는 실패 기록을 쓰지 않는다 — 아무 이름으로 줄을 무한히 만들지 못하게) */
export async function churchExists(env, church) {
  if (!church || church === '*') return true;
  return !!(await env.DB.prepare('SELECT 1 AS x FROM churches WHERE id = ?1').bind(church).first());
}

/** PIN: 교회 전체 15분에 30번 → 15분 잠금(기존) + 하루 PIN_DAY 번 → 그날(24시간) 새 PIN 로그인 막음 */
export const PIN_DAY = 200;
/** 잠긴 동안 주소마다 한 번 (틀리면 그날 그 주소는 막힘) — PIN · 쉬운 로그인 계정 한도가 같이 쓴다 */
export const PROBE_RULE = { step: 1, lock: DAY, max: DAY, window: DAY };
export const PIN_RULES = {
  pins: { step: 30, lock: 15 * 60_000, max: 15 * 60_000 },
  pinday: { step: PIN_DAY, lock: DAY, max: DAY, window: DAY },
};
