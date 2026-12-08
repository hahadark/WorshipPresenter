// 인공랩 통합 계정 로그인 (AUTH_MODE=account). 안내서: hahadark/ingonglab-account INTEGRATION.md · 이 서비스: docs/web/account-login.md
// - 기본(AUTH_MODE 없음 · legacy)은 예전 그대로다. 이 파일의 함수는 계정 모드에서만 부른다 (loginUrl 은 두 모드 모두).
// - 계정 서비스에는 요청마다 묻는다(서비스 쪽에 기억하지 않음). 응답이 없으면 로그아웃이 아니라 503.
// - 사람은 members.account_id 로만 찾는다. 아이디 · 전자우편이 같다고 옛 줄에 잇지 않는다 (잇기는 scripts/link-account.mjs).
import { cookies } from '../auth.mjs';
import { credOf, SESSION_ROLE } from './members.mjs';
import { dayOf, serviceLimits } from '../tiers/limits.mjs';

export const ACCOUNT_COOKIE = '__Secure-ingonglab_session';
const COOKIE_RE = /(?:^|;\s*)__Secure-ingonglab_session=/;
const TIMEOUT_MS = 3000;
/** 계정 로그인 세션의 실시간 연결 수명 — 지나면 끊겨 다시 붙으며 계정 서비스를 다시 묻는다 */
export const SOCKET_MS = 12 * 3600_000;

export const accountMode = env => env.AUTH_MODE === 'account';
export const accountOrigin = env => env.ACCOUNT_ORIGIN === 'https://account-preview.ingonglab.com'
  ? env.ACCOUNT_ORIGIN : 'https://account.ingonglab.com';
export const hasAccountCookie = request => COOKIE_RE.test(request.headers.get('cookie') ?? '');

/**
 * 로그인 쿠키는 *.ingonglab.com 에만 실린다 → 계정 모드에서 workers.dev 로 연 '화면' 은 PUBLIC_HOST 로 넘긴다 (안내서 2절).
 * 설치판은 workers.dev 주소가 기본값이다(webacct.rs): API · POST · 실시간 · 열쇠를 실은 요청은 그대로 두고, 브라우저가 여는 승인 · 끝 화면만 넘어간다.
 * 이미 기기 쿠키가 있는 화면(OBS · 리모컨)도 그대로. 되돌릴 때 브라우저에 남지 않게 302
 */
export function publicRedirect(request, env) {
  const url = new URL(request.url);
  if (!accountMode(env) || !env.PUBLIC_HOST || !url.hostname.endsWith('.workers.dev')) return null;
  if (!['GET', 'HEAD'].includes(request.method) || request.headers.has('authorization') || request.headers.has('upgrade')) return null;
  const desktop = ['/auth/desktop/approve', '/auth/desktop/done'].includes(url.pathname);
  if (!desktop && (/^\/(api|r|e|rtc|health)(\/|$)/.test(url.pathname) || /\/api\//.test(url.pathname) || url.searchParams.has('key') || /(?:^|;\s*)wp_session=/.test(request.headers.get('cookie') ?? ''))) return null;
  url.hostname = env.PUBLIC_HOST;
  return Response.redirect(url.href, 302);
}

/** 로그인하러 보낼 주소. next 를 안 주면 지금 주소로 돌아온다 */
export function loginUrl(request, env, next = null) {
  const url = new URL(request.url);
  let back = new URL(next ?? url.pathname + url.search, url.origin);
  if (back.origin !== url.origin) back = new URL('/', url.origin);
  if (accountMode(env)) {
    // 계정 서비스는 *.ingonglab.com 으로만 돌려보낸다 (workers.dev 에 옛 쿠키가 남아 publicRedirect 를 지나온 브라우저)
    if (env.PUBLIC_HOST && back.hostname.endsWith('.workers.dev')) back.hostname = env.PUBLIC_HOST;
    return accountOrigin(env) + '/login?return=' + encodeURIComponent(back.href);
  }
  return url.origin + '/login?next=' + encodeURIComponent(back.pathname + back.search);
}

/** 페이지에 넣는 로그아웃 값: 계정으로 들어온 사람은 계정 서비스 /logout 으로 POST 한다 (client/account-logout.js) */
export function leaveCfg(env, s, returnTo) {
  if (!accountMode(env)) return {};
  return s?.account ? { accountMode: true, logoutOrigin: accountOrigin(env), logoutReturn: returnTo } : { accountMode: true };
}

export class AccountUnavailable extends Error {}
/** 계정으로는 로그인했지만 이 서비스에 들어올 수 없음 (막힌 사람 · 가입 마감) — 로그인으로 돌려보내면 맴돈다 */
export class AccountDenied extends Error {}

export async function currentAccount(request, env) {
  if (!hasAccountCookie(request)) return null;
  let timer;
  try {
    return await Promise.race([
      env.ACCOUNT.getSessionFromCookie(request.headers.get('cookie')),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('timeout')), TIMEOUT_MS); }),
    ]);
  } catch {
    throw new AccountUnavailable();
  } finally {
    clearTimeout(timer);
  }
}

async function newChurch(env, account, now = Date.now()) {
  const today = (await env.DB.prepare("SELECT COUNT(*) AS n FROM churches WHERE tier = 'free' AND created_at >= ?1").bind(Date.parse(dayOf(now))).first())?.n || 0;
  if (today >= serviceLimits(env).freeSignupsPerDay) throw new AccountDenied('오늘 무료 가입이 가득 찼습니다. 내일 다시 해 주세요.');
  const subject = 'account:' + account.id;
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(subject));
  const church = 'c-' + Array.from(new Uint8Array(digest).slice(0, 7), n => n.toString(16).padStart(2, '0')).join('');
  // 같은 계정의 요청이 한꺼번에 와도 교회 · 사람 줄은 하나 (교회 id 는 계정 번호에서 나온다)
  await env.DB.batch([
    env.DB.prepare("INSERT INTO churches (id, name, created_at, tier, tier_changed_at, signup_by) SELECT ?1, ?2, ?3, 'free', ?3, ?4 WHERE NOT EXISTS (SELECT 1 FROM members WHERE account_id = ?5) ON CONFLICT (id) DO NOTHING")
      .bind(church, account.username, now, subject, account.id),
    env.DB.prepare("INSERT INTO members (church_id, subject, role, created_at, id, label, gen, updated_at, account_id, account_username) SELECT id, ?2, 'owner', ?3, ?4, ?6, 1, ?3, ?5, ?6 FROM churches WHERE id = ?1 AND signup_by = ?2 ON CONFLICT (church_id, subject) DO NOTHING")
      .bind(church, subject, now, crypto.randomUUID().replaceAll('-', '').slice(0, 10), account.id, account.username),
  ]);
}

/**
 * 계정 → 이 서비스의 세션 { church, role, cred, exp, account:true }.
 * create=false 면 처음 온 계정에 아무것도 만들지 않고 null (공개 화면을 보기만 할 때)
 */
export async function accountSession(request, env, account, { create = true } = {}) {
  const url = new URL(request.url);
  // 교회가 여럿이면: 주소(/c/<교회> · ?c=) → 마지막에 고른 교회(wp_church) → 가장 먼저 만든 줄
  const hinted = /^\/c\/([a-z0-9-]+)/.exec(url.pathname)?.[1] || url.searchParams.get('c') || cookies(request).wp_church || '';
  const find = () => env.DB.prepare(
    'SELECT m.*, h.disabled_at AS church_disabled FROM members m JOIN churches h ON h.id = m.church_id WHERE m.account_id = ?1 ORDER BY m.disabled_at IS NOT NULL, h.disabled_at IS NOT NULL, CASE WHEN m.church_id = ?2 THEN 0 ELSE 1 END, m.created_at, m.church_id LIMIT 1',
  ).bind(account.id, hinted).first();

  let member = await find();
  if (!member) {
    if (!create) return null;
    await newChurch(env, account);
    member = await find();
  }
  if (!member || member.disabled_at != null || member.church_disabled != null) {
    if (!create) return null;
    throw new AccountDenied('이 계정은 이 서비스에서 막혀 있습니다. 교회 주인에게 알려 주세요.');
  }
  if (member.account_username !== account.username) {
    await env.DB.prepare('UPDATE members SET account_username = ?2 WHERE account_id = ?1').bind(account.id, account.username).run();
  }
  return { church: member.church_id, role: SESSION_ROLE[member.role], cred: credOf(member), exp: Date.now() + SOCKET_MS, account: true };
}

/** 이 계정이 들어갈 수 있는 교회 [{id, name}] — 주인 화면의 교회 바꾸기 */
export async function accountChurches(env, church, cred) {
  const memberId = /^m:([A-Za-z0-9]+):/.exec(cred)?.[1] || '';
  return (await env.DB.prepare(
    'SELECT h.id AS id, h.name AS name FROM members me JOIN members m ON m.account_id = me.account_id JOIN churches h ON h.id = m.church_id WHERE me.church_id = ?1 AND me.id = ?2 AND m.disabled_at IS NULL AND h.disabled_at IS NULL ORDER BY m.created_at LIMIT 20',
  ).bind(church, memberId).all()).results;
}

/** 계정 모드의 HTML 응답: 로그아웃 폼(form-action) · Cloudflare Web Analytics 비컨(안내서 8절) 허용 */
export function accountHeaders(res, env) {
  const csp = res.headers.get('content-security-policy');
  if (!accountMode(env) || res.status === 101 || !csp) return res;
  const list = csp.split(';').map(x => x.trim()).filter(Boolean);
  const add = (name, value) => {
    const i = list.findIndex(x => x === name || x.startsWith(name + ' '));
    if (i >= 0) list[i] += ' ' + value;
    else list.push(`${name} 'self' ${value}`);
  };
  add('script-src', 'https://static.cloudflareinsights.com');
  add('connect-src', 'https://cloudflareinsights.com');
  add('form-action', accountOrigin(env));
  const out = new Response(res.body, res);
  out.headers.set('content-security-policy', list.join('; '));
  return out;
}
