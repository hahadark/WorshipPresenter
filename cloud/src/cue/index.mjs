// 교회별 중계 큐 (docs/web/church-cue.md). 사관님 결정: 교회 고정 주소(Q6) · 보기는 주소 아는 누구나 + 주인이 '교회 로그인만' 잠금(Q4) ·
// 진행자는 주인 · 편집자 로그인 + 선택적 4자리 현장 임시 PIN(Q5) · 웹에 걸어 둔 큐시트를 설치판이 따라감(Q7).
//
//   GET  /c/<교회>/cue                 보기 화면 (카메라 · 스위처 · 음향)
//   GET  /c/<교회>/cue/control         진행자 화면 (찬양팀 · 중계 PD)
//   GET  /c/<교회>/cue/setup           걸기 · 나눠 주기 (주인 · 편집자)
//   GET  /c/<교회>/cue/ws?role=view|control   실시간 (방 CueRoom)
//   GET  /c/<교회>/cue/api/state        지금 상태 (보기 권한)
//   GET/POST /c/<교회>/cue/api/setup   큐시트 목록 · 걸기 · 열기/닫기 · 잠금 · PIN (주인 · 편집자, 같은 곳에서만)
//   POST /c/<교회>/cue/api/follow      설치판 자동 따라가기 (Authorization: Bearer <교회>.<웹 계정 PC 열쇠 또는 설치판 연결 열쇠>)
import * as auth from '../auth.mjs';
import * as guard from '../guard.mjs';
import { can, fail, json, validChurch } from '../protocol.mjs';
import { page } from '../pages.mjs';
import { readBody } from '../data/documents.mjs';
import { tierOf } from '../tiers/index.mjs';
import * as drive from '../drive/docs.mjs';
import { noteUse } from '../desktop/keys.mjs';
import { buildMeeting } from './build.mjs';
import { AccountUnavailable, leaveCfg, loginUrl } from '../identity/account.mjs';

const RE = /^\/c\/([a-z0-9][a-z0-9-]{0,38}[a-z0-9])\/cue(\/[a-z/]*)?$/;
const ipOf = request => request.headers.get('cf-connecting-ip') || 'local';
const sameOrigin = (request, url) => { const o = request.headers.get('origin'); return !o || o === url.origin; };
const roomOf = (env, church) => env.CUES.get(env.CUES.idFromName(church));
const call = (env, church, path, init = {}) => roomOf(env, church).fetch(new Request(`https://cue${path}`, init));

/** 이 교회의 사람(로그인)인가 · 주인 · 편집자인가 */
async function whoIs(request, env, church) {
  // 공개 보기 · 현장 PIN 은 계정 서비스가 멈춰도 되어야 한다 → 못 물었으면 down 으로 두고, 로그인이 꼭 필요할 때만 503
  let s = null, down = null;
  try {
    s = await auth.sessionOf(request, env, { create: false }); // 남의 교회 큐를 보는 것만으로 교회가 생기지 않게
  } catch (e) {
    if (!(e instanceof AccountUnavailable)) throw e;
    down = e;
  }
  const here = !!s && s.church === church && s.role !== 'demo';
  return { s, down, member: here && can(s.role, 'read'), editor: here && (s.role === 'owner' || s.role === 'member-editor') };
}

/** 큐시트 · 곡 문서 읽기 (등급 저장소: D1 또는 구글 드라이브) */
async function docsOf(env, church, kind, ids = null) {
  const t = await tierOf(env, church);
  const s = { church, role: 'owner', cred: 'cue', tier: t };
  if (t.store === 'drive') {
    const out = [];
    if (ids) {
      for (const id of ids.slice(0, 60)) {
        const u = new URL(`https://x/api/v1/documents/${kind}/${encodeURIComponent(id)}`);
        const r = await drive.getDocument(new Request(u), env, u, s).then(x => x.json()).catch(() => null);
        if (r?.ok) out.push({ id, title: r.title || '', payload: r.payload, updatedAt: r.updatedAt });
      }
      return out;
    }
    const u = new URL(`https://x/api/v1/documents?kind=${kind}&include=payload&limit=200`);
    const r = await drive.listDocuments(new Request(u), env, u, s).then(x => x.json()).catch(() => null);
    return (r?.documents || []).map(d => ({ id: d.id, title: d.title || '', payload: d.payload, updatedAt: d.updatedAt }));
  }
  if (ids) {
    if (!ids.length) return [];
    const marks = ids.slice(0, 60).map((_, i) => `?${i + 3}`).join(',');
    const rows = (await env.DB.prepare(`SELECT id, title, payload, updated_at AS updatedAt FROM documents WHERE church_id = ?1 AND kind = ?2 AND deleted_at IS NULL AND id IN (${marks})`).bind(church, kind, ...ids.slice(0, 60)).all()).results;
    return rows.map(r => ({ ...r, payload: safeJson(r.payload) }));
  }
  const rows = (await env.DB.prepare('SELECT id, title, payload, updated_at AS updatedAt FROM documents WHERE church_id = ?1 AND kind = ?2 AND deleted_at IS NULL ORDER BY updated_at DESC LIMIT 200').bind(church, kind).all()).results;
  return rows.map(r => ({ ...r, payload: safeJson(r.payload) }));
}
const safeJson = t => { if (t && typeof t === 'object') return t; try { return JSON.parse(t); } catch { return null; } };

/** 큐시트 목록 (걸기 고르기용): 예배 날짜가 가까운 차례 */
async function cueList(env, church) {
  const today = new Date(Date.now() + 9 * 3600_000).toISOString().slice(0, 10);
  const list = (await docsOf(env, church, 'cue')).filter(d => d.payload && !d.payload.template).map(d => {
    const items = Array.isArray(d.payload.items) ? d.payload.items : [];
    return { id: d.id, name: String(d.payload.name || d.title || d.id), date: String(d.payload.serviceDate || ''), time: String(d.payload.startTime || ''), songs: items.filter(i => i?.type === 'song' || i?.type === 'hymn').length, items: items.length, updatedAt: d.updatedAt };
  });
  // 오늘 이후 가까운 것 → 지난 것(최근 먼저) → 날짜 없는 것
  const key = x => (!x.date ? [2, 0] : x.date >= today ? [0, x.date] : [1, -Date.parse(x.date)]);
  return list.sort((a, b) => { const ka = key(a), kb = key(b); return ka[0] - kb[0] || (ka[1] < kb[1] ? -1 : ka[1] > kb[1] ? 1 : 0); }).slice(0, 60);
}

async function hang(env, church, cueId) {
  const [doc] = await docsOf(env, church, 'cue', [cueId]);
  if (!doc?.payload) return null;
  const ids = [...new Set((doc.payload.items || []).map(i => i?.songId).filter(x => typeof x === 'string' && x))];
  const songs = {};
  for (const d of await docsOf(env, church, 'song', ids)) if (d.payload) songs[d.id] = d.payload;
  return { meeting: buildMeeting(doc.payload, songs), cue: { id: doc.id, name: String(doc.payload.name || doc.title || doc.id).slice(0, 120) } };
}

export async function route(request, env, url) {
  const m = RE.exec(url.pathname);
  if (!m) return null;
  const church = m[1], sub = (m[2] || '').replace(/\/+$/, '');
  if (!validChurch(church) || !env.CUES) return fail(404, '없는 주소입니다.');
  if (!(await guard.churchExists(env, church))) return fail(404, '없는 교회입니다.');
  const method = request.method;
  const base = `/c/${church}/cue`;

  // 설치판 자동 따라가기
  if (sub === '/api/follow') {
    if (method !== 'POST') return fail(405, 'POST 만');
    const key = auth.splitKey((request.headers.get('authorization') || '').replace(/^Bearer\s+/i, '').trim());
    if (!key || key.church !== church) return fail(401, '이 교회 중계 큐에 보낼 열쇠가 아닙니다.');
    const v = await auth.verify(env, church, key.secret, ['bridge'], ipOf(request));
    if (!v.ok) return fail(v.status, v.error);
    const b = await readBody(request, 32_000);
    if (b.error) return b.error;
    await noteUse(env, church, v.cred, 'cue').catch(() => null);
    // 누가 보냈나 (진행자 화면 · 걸기 화면에 PC 이름)
    let pc = '';
    if (String(v.cred).startsWith('p:')) pc = (await env.DB.prepare('SELECT label FROM desktop_keys WHERE id = ?1').bind(String(v.cred).slice(2)).first())?.label || '';
    else pc = (await env.DB.prepare('SELECT label FROM credentials WHERE church_id = ?1 AND id = ?2').bind(church, v.cred).first())?.label || '설치판';
    return call(env, church, '/follow', { method: 'POST', body: JSON.stringify(b.value || {}), headers: { 'x-cue-pc': encodeURIComponent(pc).slice(0, 180) } }).then(async r => {
      const j = await r.json();
      return json(j, r.status);
    });
  }

  const who = await whoIs(request, env, church);
  const st = await call(env, church, '/state').then(r => r.json());
  const canView = st.view === 'public' || who.member;
  if (who.down && ((sub === '/setup' || sub === '/api/setup') || (!canView && sub !== '/control' && sub !== '/ws'))) throw who.down;

  if (method === 'GET' && (sub === '' || sub === '/control' || sub === '/setup')) {
    if (sub === '/setup' && !who.editor) return who.s && who.s.church === church ? page('denied', { church, role: who.s.role, ...leaveCfg(env, who.s, url.origin + '/help') }, 403) : Response.redirect(loginUrl(request, env), 302);
    if (sub === '' && !canView) return Response.redirect(loginUrl(request, env), 302);
    const name = (await env.DB.prepare('SELECT name FROM churches WHERE id = ?1').bind(church).first())?.name || church;
    const res = page(sub === '' ? 'cue-view' : sub === '/control' ? 'cue-control' : 'cue-setup', { church, churchName: name, base, editor: who.editor, member: who.member, view: st.view });
    return res;
  }
  if (sub === '/ws') {
    if (request.headers.get('Upgrade') !== 'websocket') return fail(426, 'websocket only');
    if (!sameOrigin(request, url)) return fail(403, '다른 곳에서 온 요청입니다.');
    const role = url.searchParams.get('role') === 'control' ? 'control' : 'view';
    if (role === 'view' && !canView) return fail(401, '교회 로그인이 필요합니다.');
    if (role === 'view' && guard.throttled('cuews', ipOf(request), 120)) return fail(429, '너무 자주 다시 붙습니다.');
    const h = new Headers({ Upgrade: 'websocket', 'x-cue-member': who.member ? '1' : '0', 'x-cue-editor': who.editor ? '1' : '0', 'x-cue-ip': ipOf(request) });
    return roomOf(env, church).fetch(new Request(`https://cue/ws?role=${role}`, { headers: h }));
  }
  if (sub === '/api/state' && method === 'GET') {
    if (!canView) return fail(401, '교회 로그인이 필요합니다.');
    const out = { ok: true, ...st.snapshot, editor: who.editor };
    return json(out);
  }
  if (sub === '/api/setup') {
    if (!who.editor) return fail(who.s ? 403 : 401, '교회 주인 · 편집자만 중계 큐를 고칠 수 있습니다.');
    if (method === 'GET') {
      const status = { ...st };
      delete status.snapshot;
      return json({ ok: true, status, cues: await cueList(env, church), urls: { view: `${url.origin}${base}`, control: `${url.origin}${base}/control` } });
    }
    if (method !== 'POST') return fail(405, 'GET · POST 만');
    if (!sameOrigin(request, url) || request.headers.get('x-worshipcue') !== '1') return fail(403, '다른 곳에서 온 요청입니다.');
    const b = await readBody(request, 4000);
    if (b.error) return b.error;
    const a = b.value || {};
    const change = {};
    if (typeof a.cue === 'string' && a.cue) {
      const h = await hang(env, church, a.cue);
      if (!h) return fail(404, '그 큐시트가 없습니다.');
      change.hang = h;
      if (a.open === false) change.open = false;
    } else if (a.refresh === true) {
      if (!st.cue?.id) return fail(409, '걸어 둔 큐시트가 없습니다.');
      const h = await hang(env, church, st.cue.id);
      if (!h) return fail(404, '걸어 둔 큐시트가 지워졌습니다. 다른 큐시트를 걸어 주세요.');
      change.hang = h;
      change.open = st.open;
    }
    if (typeof a.open === 'boolean' && !change.hang) { if (a.open && !st.cue) return fail(409, '먼저 큐시트를 걸어 주세요.'); change.open = a.open; }
    if (a.view === 'public' || a.view === 'members') change.view = a.view;
    if (a.pin === 'new' || a.pin === 'off') change.pin = a.pin;
    if (typeof a.follow === 'boolean') change.follow = a.follow;
    const r = await call(env, church, '/setup', { method: 'POST', body: JSON.stringify(change) }).then(x => x.json());
    return json(r);
  }
  return fail(404, '없는 주소입니다.');
}
