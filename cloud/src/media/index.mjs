// 4단계 B 미디어 — Worker 쪽 (휴대폰 링크 · 휴대폰 페이지 · 휴대폰 실시간 연결 넘기기). 중계실 안의 신호는 signal.mjs.
// 휴대폰은 로그인하지 않는다: 주인(또는 편집 권한)이 만든 서명 링크(기본 12시간, D1 phone_links 에 적어 두어 주인이 끊을 수 있음)로만 열린다. 휴대폰에 교회 열쇠 · PIN 을 주지 않는다.
import camHtml from '../../../web/phone/cam.html';
import { fail, json } from '../protocol.mjs';
import { makePhoneLink, readPhoneLink, ICE_SERVERS } from './routes.mjs';

const secretOf = env => (typeof env.AUTH_SECRET === 'string' ? env.AUTH_SECRET : '');

/** 로그인 전에 오는 휴대폰 길 (/phonecam · /rtc/phone). toRoom = index.mjs 의 중계실 넘기기 */
export async function publicRoute(request, env, url, toRoom) {
  const link = await readPhoneLink(secretOf(env), url.searchParams.get('k') || '');
  if (!link) {
    if (url.pathname === '/phonecam') return new Response(PAGE_BAD, { status: 403, headers: { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' } });
    return fail(403, '휴대폰 링크가 맞지 않거나 끝났습니다. 주인 화면에서 새로 만들어 QR 을 다시 찍으세요.');
  }
  // 점검 8번: 서버에 적힌 링크만 (주인이 끊었으면 안 됨). 예전 판이 만든 적히지 않은 링크도 안 됨 — 새로 만들어야 한다
  const row = link.id ? await env.DB.prepare('SELECT revoked_at AS r FROM phone_links WHERE church_id = ?1 AND id = ?2').bind(link.church, link.id).first() : null;
  if (!row || row.r) {
    if (url.pathname === '/phonecam') return new Response(PAGE_BAD, { status: 403, headers: { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' } });
    return fail(403, '휴대폰 링크가 끊겼거나 끝났습니다. 주인 화면에서 새로 만들어 QR 을 다시 찍으세요.');
  }
  if (url.pathname === '/rtc/phone') return toRoom(env, request, { church: link.church, role: 'phone', cred: `phone-link:${link.id}`, exp: link.exp });
  if (request.method !== 'GET' && request.method !== 'HEAD') return fail(405, '없는 주소입니다.');
  const cfg = JSON.stringify({ church: link.church, exp: link.exp, ice: ICE_SERVERS }).replace(/</g, '\\u003c');
  const tag = `<script>window.WP_PHONE=${cfg}</script><script src="/cloud/media/phone.js"></script>`;
  const html = camHtml.replace(/<head([^>]*)>/i, `<head$1>${tag}`);
  return new Response(html, {
    headers: {
      'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store',
      // 링크가 주소에 있으므로 다른 곳으로 새지 않게
      'referrer-policy': 'no-referrer', 'x-frame-options': 'DENY', 'x-content-type-options': 'nosniff',
      'permissions-policy': 'camera=(self), microphone=()',
    },
  });
}

/** 로그인한 길 (protocol mediaRoute kind 'media-api') */
export async function handle(request, env, url, s, r) {
  if (r.op === 'link') {
    let a = {};
    try { a = JSON.parse((await request.text()) || '{}'); } catch { return fail(400, '잘못된 요청'); }
    const hours = Number(a.hours);
    const now = Date.now();
    const { token, expiresAt, id } = await makePhoneLink(secretOf(env), s.church, a.name || '', now, hours > 0 ? hours * 3600_000 : undefined);
    await env.DB.prepare('INSERT INTO phone_links (church_id, id, label, created_by, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)')
      .bind(s.church, id, String(a.name || '').slice(0, 40), String(s.cred || '').split(':').slice(0, 2).join(':'), now, expiresAt).run();
    // 끝난 지 하루 지난 줄은 정리
    await env.DB.prepare('DELETE FROM phone_links WHERE church_id = ?1 AND expires_at < ?2').bind(s.church, now - 86400_000).run();
    return json({ ok: true, url: `${url.origin}/phonecam?k=${token}`, expiresAt, id });
  }
  if (r.op === 'links') {
    const rows = (await env.DB.prepare('SELECT id, label, created_at AS createdAt, expires_at AS expiresAt, revoked_at AS revokedAt FROM phone_links WHERE church_id = ?1 AND expires_at > ?2 ORDER BY created_at DESC LIMIT 100')
      .bind(s.church, Date.now()).all()).results;
    return json({ ok: true, links: rows.map(x => ({ ...x, revoked: !!x.revokedAt })) });
  }
  if (r.op === 'revokeLink') {
    const id = url.pathname.split('/').pop();
    const res = await env.DB.prepare('UPDATE phone_links SET revoked_at = ?3 WHERE church_id = ?1 AND id = ?2 AND revoked_at IS NULL').bind(s.church, id, Date.now()).run();
    if (!res.meta.changes) return fail(404, '그런 링크가 없습니다.');
    // 그 링크로 붙은 휴대폰도 바로 끊는다
    await env.ROOMS.get(env.ROOMS.idFromName(s.church)).fetch(new Request(`https://room/internal/revoke?cred=${encodeURIComponent(`phone-link:${id}`)}`)).catch(() => null);
    return json({ ok: true });
  }
  return fail(404, '없는 주소입니다.');
}

const PAGE_BAD = `<!doctype html><html lang="ko"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>휴대폰 카메라</title>
<body style="font:16px system-ui;background:#111;color:#eee;padding:24px"><h1 style="font-size:18px">링크가 맞지 않거나 끝났습니다</h1>
<p>휴대폰 카메라 링크는 정해진 시간(기본 12시간) 동안만 쓸 수 있고, 주인이 끊으면 바로 끝납니다. 주인 화면(또는 웹 조작 화면)에서 새 링크를 만들어 QR 을 다시 찍어 주세요.</p></body></html>`;
