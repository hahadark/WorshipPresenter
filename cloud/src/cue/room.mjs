// 교회마다 하나 있는 중계 큐 방 (Durable Object, SQLite · WebSocket Hibernation). 신년성회 worker/index.js 의 CueRoom 을 교회별로 옮긴 것.
// - 걸어 둔 큐시트(자료) · 지금 자리 · 자동 따라가기 · 설정(열림 · 보기 잠금 · 현장 임시 PIN)을 저장한다.
// - 이 클래스는 Worker(cue/index.mjs)만 부른다. 누구인지(x-cue-*)는 Worker 가 로그인 · 열쇠를 확인해 붙인 값이다.
// - 진행자: 교회 주인 · 편집자로 로그인한 기기는 붙자마자 진행자, 아니면 현장 임시 PIN(4자리, 켠 때만)을 맞혀야 한다.
import { DurableObject } from 'cloudflare:workers';
import { matchSignal } from './follow.mjs';

/** 진행자가 손으로 넘긴 뒤 자동 신호를 쉬는 시간 (손으로 넘긴 값이 우선) */
export const HOLD_MS = 15_000;
/** 현장 임시 PIN: 12시간 · 15분에 5번 틀리면 15분 잠금 · 30번 틀리면 PIN 이 꺼진다 (4자리라 맞히기 막기) */
export const PIN_MS = 12 * 3600_000;
const PIN_STEP = 5, PIN_LOCK = 15 * 60_000, PIN_MAX = 30;
const enc = new TextEncoder();
const hex = b => [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join('');
const J = (obj, status = 200) => Response.json(obj, { status, headers: { 'cache-control': 'no-store' } });
const str = (v, n) => (typeof v === 'string' ? v.slice(0, n) : '');
const int = v => (Number.isInteger(v) && v >= 0 && v < 100000 ? v : -1);

/** 설치판 신호 정리 (모르는 칸은 버림) — 신년성회 cleanSignal 과 같게 */
export function cleanSignal(b) {
  return {
    title: str(b.title, 200).trim(), label: str(b.label, 60).trim(), part: int(b.part),
    parts: Array.isArray(b.parts) ? b.parts.slice(0, 400).map(x => str(x, 60)) : [],
    index: int(b.index), count: int(b.count), itemType: str(b.itemType, 20), probe: b.probe === true,
    sid: str(b.sid, 40), seq: Number.isInteger(b.seq) ? b.seq : 0, app: str(b.app, 60),
  };
}

export class CueRoom extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.env = env;
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
    this.mem = {};
  }

  async get(k, def) {
    if (!(k in this.mem)) this.mem[k] = (await this.ctx.storage.get(k)) ?? def;
    return this.mem[k];
  }
  async put(k, v) { this.mem[k] = v; await this.ctx.storage.put(k, v); }
  /** 설정 { open, view:'public'|'members', cue:{id,name,builtAt}|null, pin:{hash,exp,fails,lockUntil,windowAt}|null } */
  cfg() { return this.get('cfg', { open: false, view: 'public', cue: null, pin: null }); }
  data() { return this.get('data', null); }
  async pos() { return this.get('pos', { m: 0, s: 0, x: 0, rev: 0, t: 0 }); }
  follow() { return this.get('follow', { on: true, manualAt: 0, last: null }); }

  async pinHash(pin) {
    const key = await crypto.subtle.importKey('raw', enc.encode(this.env.AUTH_SECRET || 'x'), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
    return hex(await crypto.subtle.sign('HMAC', key, enc.encode(`cuepin:${pin}`)));
  }

  followView(f) {
    const l = f.last;
    return { on: f.on, manualAt: f.manualAt, hold: HOLD_MS, last: l && { at: l.at, title: l.title, label: l.label, part: l.part, index: l.index, count: l.count, result: l.result, pos: l.pos || null, app: l.app, pc: l.pc || '' } };
  }
  counts(except) {
    const n = tag => this.ctx.getWebSockets(tag).filter(w => w !== except && w.readyState === WebSocket.OPEN).length;
    return { view: n('view'), control: n('control') };
  }
  send(ws, obj) { try { ws.send(JSON.stringify(obj)); } catch { /* 닫힘 */ } }
  broadcast(obj, except, tag) {
    const msg = JSON.stringify(obj);
    for (const ws of this.ctx.getWebSockets(tag)) { if (ws !== except) try { ws.send(msg); } catch { /* 닫힘 */ } }
  }
  presence(except) {
    const c = this.counts(except);
    for (const ws of this.ctx.getWebSockets('control')) if (ws !== except) this.send(ws, { type: 'presence', ...c });
  }
  /** 화면에 줄 전체 (자료 포함) */
  async snapshot() {
    const c = await this.cfg();
    return { type: 'snapshot', open: c.open, cue: c.cue, view: c.view, meeting: c.open ? await this.data() : null, pos: await this.pos() };
  }
  async status() {
    const c = await this.cfg(), f = await this.follow();
    const pin = c.pin && c.pin.exp > Date.now() && c.pin.fails < PIN_MAX ? { on: true, exp: c.pin.exp, value: c.pin.plain || '' } : { on: false, off: c.pin && c.pin.fails >= PIN_MAX ? 'tries' : '' };
    return { open: c.open, view: c.view, cue: c.cue, pin, follow: this.followView(f), pos: await this.pos(), n: this.counts(), stats: (await this.data())?.stats || null };
  }

  valid(p, d) {
    const s = d?.songs?.[p?.s];
    return !!(s && p.m === 0 && Number.isInteger(p.x) && p.x >= 0 && p.x < s.sections.length);
  }
  async setPos(p, by) {
    const cur = await this.pos();
    const pos = { m: 0, s: p.s, x: p.x, rev: cur.rev + 1, t: Date.now(), by };
    await this.put('pos', pos);
    return pos;
  }

  // ---------- Worker 가 부르는 길 ----------
  async fetch(req) {
    const url = new URL(req.url);
    const p = url.pathname;
    if (p === '/ws') return this.accept(req, url);
    if (p === '/state') return J({ ok: true, ...(await this.status()), snapshot: await this.snapshot() });
    if (p === '/follow') return this.followApi(req);
    if (p === '/setup' && req.method === 'POST') return this.setup(await req.json().catch(() => ({})));
    return J({ ok: false }, 404);
  }

  /** 걸기 · 열기 · 잠금 · PIN (Worker 가 주인 · 편집자인지 본 뒤) */
  async setup(a) {
    const c = { ...(await this.cfg()) };
    const now = Date.now();
    let reset = false, out = {};
    if (a.hang) { // { meeting, cue:{id,name} } — 큐시트 걸기 · 다시 불러오기
      const old = c.cue?.id;
      await this.put('data', a.hang.meeting);
      c.cue = { id: a.hang.cue.id, name: a.hang.cue.name, builtAt: now };
      if (old !== c.cue.id) reset = true;
      else { const pos = await this.pos(); if (!this.valid(pos, a.hang.meeting)) reset = true; }
      if (a.open !== false) c.open = true;
    }
    if (typeof a.open === 'boolean') c.open = a.open && !!c.cue;
    if (a.view === 'public' || a.view === 'members') c.view = a.view;
    if (a.pin === 'off') c.pin = null;
    if (a.pin === 'new') {
      const n = String(1000 + (crypto.getRandomValues(new Uint32Array(1))[0] % 9000));
      // 현장에 나눠 주는 임시 PIN 이라 주인 · 편집자가 다시 볼 수 있게 둔다(12시간 뒤 꺼짐). 진행자 확인은 해시로
      c.pin = { hash: await this.pinHash(n), plain: n, exp: now + PIN_MS, fails: 0, lockUntil: 0, windowAt: 0, n: 0 };
      // 앞 PIN 으로 들어온 진행자는 내보낸다
      for (const ws of this.ctx.getWebSockets('control')) { const t = this.att(ws); if (t.via === 'pin') try { ws.close(4003, 'pin'); } catch { /* 닫힘 */ } }
      out.pin = n;
    }
    if (typeof a.follow === 'boolean') { const f = await this.follow(); f.on = a.follow; if (f.on) f.manualAt = 0; await this.put('follow', f); this.broadcast({ type: 'follow', follow: this.followView(f) }, null, 'control'); }
    await this.put('cfg', c);
    if (reset) await this.setPos({ s: 0, x: 0 }, 'setup');
    // 닫았거나 '교회 로그인만' 으로 바꾸면, 로그인 안 한 보기 화면은 내보낸다 (다시 붙을 때 Worker 가 다시 본다)
    if (!c.open || c.view === 'members') for (const ws of this.ctx.getWebSockets('view')) { if (!c.open || !this.att(ws).member) try { ws.close(4003, c.open ? 'members' : 'closed'); } catch { /* 닫힘 */ } }
    this.broadcast(await this.snapshot());
    return J({ ok: true, ...(await this.status()), ...out });
  }

  att(ws) { try { return ws.deserializeAttachment() || {}; } catch { return {}; } }

  async accept(req, url) {
    if (req.headers.get('Upgrade') !== 'websocket') return new Response('websocket only', { status: 426 });
    const role = url.searchParams.get('role') === 'control' ? 'control' : 'view';
    const member = req.headers.get('x-cue-member') === '1'; // 교회 로그인 (보기 잠금용)
    const editor = req.headers.get('x-cue-editor') === '1'; // 주인 · 편집자 (진행자 바로)
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    this.ctx.acceptWebSocket(server, [role]);
    server.serializeAttachment({ role, member, authed: role === 'control' && editor, via: editor ? 'account' : '', ip: req.headers.get('x-cue-ip') || '' });
    this.send(server, await this.snapshot());
    if (role === 'control') {
      const c = await this.cfg();
      const pinOn = !!(c.pin && c.pin.exp > Date.now() && c.pin.fails < PIN_MAX);
      this.send(server, { type: 'auth', ok: role === 'control' && editor, via: editor ? 'account' : '', pin: pinOn, reason: editor ? '' : pinOn ? '' : '교회 주인 · 편집자 계정으로 로그인해 주세요 (현장 임시 PIN 이 꺼져 있음).' });
      if (editor) { this.send(server, { type: 'presence', ...this.counts() }); this.send(server, { type: 'follow', follow: this.followView(await this.follow()) }); }
    }
    this.presence();
    return new Response(null, { status: 101, webSocket: client });
  }

  /** 현장 임시 PIN 확인 (잠금 · 횟수) → true · false · null(잠김/꺼짐) */
  async tryPin(pin) {
    const c = { ...(await this.cfg()) };
    const now = Date.now();
    if (!c.pin || c.pin.exp <= now || c.pin.fails >= PIN_MAX) return null;
    if (c.pin.lockUntil > now) return null;
    if (typeof pin === 'string' && /^\d{4}$/.test(pin) && (await this.pinHash(pin)) === c.pin.hash) return true;
    const pn = { ...c.pin };
    pn.fails += 1;
    if (now - pn.windowAt > PIN_LOCK) { pn.windowAt = now; pn.n = 0; }
    pn.n += 1;
    if (pn.n >= PIN_STEP) { pn.lockUntil = now + PIN_LOCK; pn.n = 0; }
    c.pin = pn;
    await this.put('cfg', c);
    return false;
  }

  async followApi(req) {
    const sig = cleanSignal((await req.json().catch(() => null)) || {});
    let pc = '';
    try { pc = str(decodeURIComponent(req.headers.get('x-cue-pc') || ''), 60); } catch { /* 이상한 글 */ }
    const c = await this.cfg();
    if (!c.open || !c.cue) return J({ ok: true, result: c.cue ? 'closed' : 'nocue' });
    const f = { ...(await this.follow()) };
    const now = Date.now();
    if (f.last && sig.sid && f.last.sid === sig.sid && sig.seq && sig.seq <= f.last.seq) return J({ ok: true, result: 'stale' });
    const data = { meetings: [await this.data()] };
    const pos = await this.pos();
    const r = matchSignal(data, pos, sig, f.last && { title: f.last.title, index: f.last.index });
    let result = r.result;
    if (r.pos && (result === 'applied' || result === 'song')) {
      if (!f.on) result = 'off';
      else if (now - (f.manualAt || 0) < HOLD_MS) result = 'held';
    }
    let applied = null;
    if ((result === 'applied' || result === 'song') && r.pos && this.valid(r.pos, data.meetings[0])) {
      applied = await this.setPos(r.pos, 'auto');
      this.broadcast({ type: 'state', pos: applied });
    }
    f.last = { at: now, title: sig.title, label: sig.label, part: sig.part, index: sig.index, count: sig.count, result, how: r.how, pos: r.pos || null, sid: sig.sid, seq: sig.seq, app: sig.app, pc };
    await this.put('follow', f);
    this.broadcast({ type: 'follow', follow: this.followView(f) }, null, 'control');
    return J({ ok: true, result, match: r.pos || null, how: r.how, pos: applied || pos });
  }

  async webSocketMessage(ws, raw) {
    let msg;
    try { msg = JSON.parse(raw); } catch { return; }
    const att = this.att(ws);
    if (msg.type === 'auth') {
      if (att.role !== 'control') return;
      const ok = await this.tryPin(String(msg.pin || ''));
      if (ok) ws.serializeAttachment({ ...att, authed: true, via: 'pin' });
      this.send(ws, { type: 'auth', ok: !!ok, via: ok ? 'pin' : '', pin: true, reason: ok ? '' : ok === null ? 'PIN 이 꺼졌거나 여러 번 틀려 잠시 막혔습니다. 주인 · 편집자에게 새 PIN 을 받으세요.' : 'PIN 이 틀립니다.' });
      if (ok) { this.send(ws, { type: 'presence', ...this.counts() }); this.send(ws, { type: 'follow', follow: this.followView(await this.follow()) }); }
      return;
    }
    if ((msg.type === 'set' || msg.type === 'follow') && (att.role !== 'control' || !att.authed)) {
      return this.send(ws, { type: 'denied', reason: '진행자만 넘길 수 있습니다', pos: await this.pos() });
    }
    if (msg.type === 'set') {
      const d = await this.data();
      const p = { m: 0, s: msg.pos?.s, x: msg.pos?.x };
      if (!(await this.cfg()).open || !this.valid(p, d)) return this.send(ws, { type: 'denied', reason: '잘못된 위치', pos: await this.pos() });
      const pos = await this.setPos(p, 'hand');
      const f = { ...(await this.follow()) };
      f.manualAt = Date.now();
      await this.put('follow', f);
      this.broadcast({ type: 'state', pos, cid: msg.cid, seq: msg.seq });
      this.broadcast({ type: 'follow', follow: this.followView(f) }, null, 'control');
      return;
    }
    if (msg.type === 'follow') {
      const f = { ...(await this.follow()) };
      f.on = !!msg.on;
      if (f.on) f.manualAt = 0;
      await this.put('follow', f);
      this.broadcast({ type: 'follow', follow: this.followView(f) }, null, 'control');
      return;
    }
    if (msg.type === 'hello') this.send(ws, await this.snapshot());
  }

  async webSocketClose(ws, code) {
    try { ws.close(code === 1005 ? 1000 : code, 'bye'); } catch { /* 닫힘 */ }
    this.presence(ws);
  }
  async webSocketError(ws) { this.presence(ws); }
}
