// 워십프리젠터 리모컨 중계 (Cloudflare Worker + Durable Object, WebSocket Hibernation)
// 방(Room) 하나 = 예배 한 번의 리모컨 연결. PC 와 휴대폰 사이의 글을 넘기기만 한다.
// 가사 · 순서 같은 내용은 저장하지 않는다. 저장하는 것은 방 번호 · 예배 번호 · 비밀값의 해시 · 실패 횟수뿐.
import { DurableObject } from 'cloudflare:workers';

// 한도 (요금이 불어나지 않게). 시험에서는 wrangler dev --var 로 줄여 쓴다.
const DEFAULTS = {
  ROOM_TTL_MS: 12 * 3600_000,   // 방 수명
  HOST_GRACE_MS: 10 * 60_000,   // PC 가 끊긴 채 이만큼 지나면 방 삭제
  MAX_ROOMS: 300,               // 한꺼번에 열린 방 (모든 교회 합)
  MAX_ROOMS_PER_IP: 10,
  CREATE_PER_IP_HOUR: 20,
  CREATE_PER_DAY: 1000,
  MAX_PHONES: 5,                // 방마다 휴대폰
  PHONE_MSG_BYTES: 2000,
  HOST_MSG_BYTES: 65536,
  PHONE_BURST: 20,              // 휴대폰 한 대: 몰아서 20개, 그 뒤 초당 2개
  PHONE_PER_SEC: 2,
  HOST_BURST: 60,
  HOST_PER_SEC: 5,
  ROOM_MSG_MAX: 40000,          // 방 하나가 수명 동안 받는 글
  CODE_FAIL_PER_IP: 5,          // 틀린 예배 번호: 한 주소에서 10분에 5번
  CODE_FAIL_GLOBAL: 100,        // 모든 주소를 합해 10분에 100번 (넘으면 번호 입력만 잠깐 막힘, QR 은 됨)
  FAIL_WINDOW_MS: 10 * 60_000,
};
const lim = (env, k) => Number(env[k] ?? DEFAULTS[k]);

const json = (status, body) => new Response(JSON.stringify(body), {
  status,
  headers: { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store' },
});
const fail = (status, error) => json(status, { ok: false, error });

const b64url = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const random = (n = 16) => b64url(crypto.getRandomValues(new Uint8Array(n)));
const sha = async (s) => b64url(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(s))));
const isRoomId = (s) => typeof s === 'string' && /^[A-Za-z0-9_-]{22}$/.test(s);

// 요청한 곳: IPv6 는 앞 64비트로 묶는다
function clientKey(request) {
  const ip = request.headers.get('cf-connecting-ip') || 'local';
  if (!ip.includes(':')) return ip;
  const [head, tail = ''] = ip.split('::');
  const a = head ? head.split(':') : [];
  const b = tail ? tail.split(':') : [];
  const full = ip.includes('::') ? [...a, ...Array(Math.max(0, 8 - a.length - b.length)).fill('0'), ...b] : a;
  return full.slice(0, 4).join(':');
}

const directory = (env) => env.DIRECTORY.get(env.DIRECTORY.idFromName('dir'));
const room = (env, id) => env.ROOM.get(env.ROOM.idFromName(id));

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!url.pathname.startsWith('/api/')) return env.ASSETS ? env.ASSETS.fetch(request) : fail(404, 'not found');
    const ip = clientKey(request);
    // 한 주소에서 쏟아붓는 요청은 Durable Object 에 닿기 전에 막는다
    if (env.LIMITER && !(await env.LIMITER.limit({ key: ip })).success) return fail(429, 'too many requests');

    if (url.pathname === '/api/rooms' && request.method === 'POST') {
      const made = await directory(env).create(ip);
      if (made.error) return fail(made.status, made.error);
      const secret = random(32);
      const ticket = random(16);
      await room(env, made.room).init({ id: made.room, secret: await sha(secret), code: made.code, ticket, expires: made.expires });
      return json(200, { ok: true, room: made.room, secret, code: made.code, ticket, expiresAt: made.expires });
    }

    if (url.pathname === '/api/join' && request.method === 'POST') {
      const origin = request.headers.get('origin');
      if (origin && new URL(origin).host !== url.host) return fail(403, 'origin');
      const text = await request.text();
      if (text.length > 500) return fail(400, 'bad request');
      let body;
      try { body = JSON.parse(text); } catch { return fail(400, 'bad request'); }
      let id = body?.room;
      let ticket = body?.ticket;
      if (body?.code !== undefined) {
        if (!/^\d{6}$/.test(String(body.code))) return fail(401, 'wrong code');
        const found = await directory(env).resolve(String(body.code), ip);
        if (found.error) return fail(found.status, found.error);
        id = found.room;
        ticket = undefined;
      } else if (!isRoomId(id) || typeof ticket !== 'string') {
        return fail(400, 'bad request');
      }
      const r = await room(env, id).join({ ticket, byCode: body?.code !== undefined });
      return r.error ? fail(r.status, r.error) : json(200, { ok: true, room: id, token: r.token });
    }

    if (url.pathname === '/api/host' || url.pathname === '/api/phone') {
      const id = url.searchParams.get('room');
      if (!isRoomId(id)) return fail(404, 'no room');
      if (request.headers.get('upgrade') !== 'websocket') return fail(426, 'websocket');
      return room(env, id).fetch(request);
    }
    return fail(404, 'not found');
  },
};

// 예배 번호 → 방, 방 수와 틀린 시도 횟수를 세는 하나뿐인 객체
export class Directory extends DurableObject {
  async rooms() {
    const now = Date.now();
    const all = await this.ctx.storage.list({ prefix: 'code:' });
    const dead = [];
    for (const [k, v] of all) if (v.expires <= now) { dead.push(k); all.delete(k); }
    if (dead.length) await this.ctx.storage.delete(dead.slice(0, 128));
    return all;
  }

  // 창(window) 안의 횟수. add 가 false 면 세지 않고 보기만
  async count(key, windowMs, add) {
    const now = Date.now();
    let c = await this.ctx.storage.get(key);
    if (!c || c.until <= now) c = { n: 0, until: now + windowMs };
    if (add) {
      c.n++;
      await this.ctx.storage.put(key, c);
      if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(now + 3600_000);
    }
    return c.n;
  }

  // 지난 횟수 기록 치우기
  async alarm() {
    const now = Date.now();
    const dead = [];
    let left = 0;
    for (const [k, v] of await this.ctx.storage.list({ prefix: 'n:' })) (v.until <= now ? dead.push(k) : left++);
    while (dead.length) await this.ctx.storage.delete(dead.splice(0, 128));
    if (left) await this.ctx.storage.setAlarm(now + 3600_000);
  }

  async create(ip) {
    const env = this.env;
    if ((await this.count('n:create:' + ip, 3600_000)) >= lim(env, 'CREATE_PER_IP_HOUR')) return { status: 429, error: 'too many rooms from this address' };
    if ((await this.count('n:create-day', 86400_000)) >= lim(env, 'CREATE_PER_DAY')) return { status: 503, error: 'relay is full' };
    const all = await this.rooms();
    if (all.size >= lim(env, 'MAX_ROOMS')) return { status: 503, error: 'relay is full' };
    if ([...all.values()].filter((v) => v.ip === ip).length >= lim(env, 'MAX_ROOMS_PER_IP')) return { status: 429, error: 'too many rooms from this address' };
    await this.count('n:create:' + ip, 3600_000, true);
    await this.count('n:create-day', 86400_000, true);
    const id = random(16); // 128비트
    const expires = Date.now() + lim(env, 'ROOM_TTL_MS');
    const code = this.newCode(all);
    await this.ctx.storage.put('code:' + code, { room: id, ip, expires });
    return { room: id, code, expires };
  }

  newCode(all) {
    for (;;) {
      const code = String(100000 + (crypto.getRandomValues(new Uint32Array(1))[0] % 900000));
      if (!all.has('code:' + code)) return code;
    }
  }

  async rotate(old, id) {
    const cur = await this.ctx.storage.get('code:' + old);
    if (!cur || cur.room !== id) return null;
    const all = await this.rooms();
    const code = this.newCode(all);
    await this.ctx.storage.delete('code:' + old);
    await this.ctx.storage.put('code:' + code, cur);
    return code;
  }

  async release(code, id) {
    const cur = await this.ctx.storage.get('code:' + code);
    if (cur && cur.room === id) await this.ctx.storage.delete('code:' + code);
  }

  async resolve(code, ip) {
    const w = lim(this.env, 'FAIL_WINDOW_MS');
    if ((await this.count('n:fail:' + ip, w)) >= lim(this.env, 'CODE_FAIL_PER_IP') || (await this.count('n:fail-all', w)) >= lim(this.env, 'CODE_FAIL_GLOBAL')) {
      return { status: 429, error: 'locked' };
    }
    const cur = await this.ctx.storage.get('code:' + code);
    if (!cur || cur.expires <= Date.now()) {
      await this.count('n:fail:' + ip, w, true);
      await this.count('n:fail-all', w, true);
      return { status: 401, error: 'wrong code' };
    }
    return { room: cur.room };
  }
}

// 닫는 까닭 (휴대폰 · PC 가 보고 다음 할 일을 정한다)
const GONE = 4001;     // 들어올 자격이 없어짐: 새 번호 · 방 닫힘 · 틀린 값
const HOST_OFF = 4002; // PC 가 끊김 (돌아오면 다시 붙을 수 있음)
const REPLACED = 4003; // PC 가 새 연결로 바꿈
const FULL = 4005;
const TOO_FAST = 4008;

export class Room extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    // 살아 있는지 확인하는 글은 객체를 깨우지 않고 답한다
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
  }

  meta() { return this.ctx.storage.get('room'); }
  save(m) { return this.ctx.storage.put('room', m); }

  async init(m) {
    await this.save({ ...m, tokens: [] });
    await this.ctx.storage.setAlarm(Date.now() + lim(this.env, 'HOST_GRACE_MS'));
  }

  hosts() { return this.ctx.getWebSockets('host').filter((w) => w.readyState === 1); }
  phones() { return this.ctx.getWebSockets('phone').filter((w) => w.readyState === 1); }
  tell(ws, o) { try { ws.send(JSON.stringify(o)); } catch { /* 닫히는 중 */ } }
  // 닫는 까닭을 글로 먼저 알린다: 닫기 신호가 늦게 닿아도 받은 쪽이 바로 알 수 있게
  shut(ws, code, why) {
    if (code >= 4000) this.tell(ws, { t: 'end', code });
    try { ws.close(code, why); } catch { /* 이미 닫힘 */ }
  }
  kickPhones(code, why) { for (const p of this.phones()) this.shut(p, code, why); }
  info(m) { return { t: 'info', code: m.code, ticket: m.ticket, expiresAt: m.expires, phones: this.phones().length }; }
  count(except) { const n = this.phones().filter((p) => p !== except).length; for (const h of this.hosts()) this.tell(h, { t: 'phones', n }); }

  async join({ ticket, byCode }) {
    const m = await this.meta();
    if (!m || m.expires <= Date.now()) return { status: 410, error: 'room closed' };
    if (!byCode && ticket !== m.ticket) return { status: 401, error: 'used or wrong link' };
    const host = this.hosts()[0];
    if (!host) return { status: 503, error: 'pc offline' };
    if (this.phones().length >= lim(this.env, 'MAX_PHONES')) return { status: 503, error: 'room full' };
    const token = random(24);
    m.tokens = [...m.tokens, await sha(token)].slice(-20);
    if (!byCode) m.ticket = random(16); // QR 은 한 번만: 새 값을 PC 에 알려 QR 을 바꾼다
    await this.save(m);
    if (!byCode) this.tell(host, this.info(m));
    return { token };
  }

  async fetch(request) {
    const url = new URL(request.url);
    const m = await this.meta();
    const alive = m && m.expires > Date.now();
    if (url.pathname === '/api/host') {
      if (!alive) return fail(410, 'room closed');
      const secret = (request.headers.get('authorization') || '').replace(/^Bearer /, '');
      if ((await sha(secret)) !== m.secret) return fail(401, 'wrong secret');
      const [client, server] = Object.values(new WebSocketPair());
      for (const old of this.hosts()) this.shut(old, REPLACED, 'replaced');
      this.ctx.acceptWebSocket(server, ['host']);
      server.serializeAttachment({ role: 'host', tk: lim(this.env, 'HOST_BURST'), at: Date.now(), total: 0 });
      await this.ctx.storage.setAlarm(m.expires);
      this.tell(server, this.info(m));
      return new Response(null, { status: 101, webSocket: client });
    }
    // 휴대폰: 브라우저는 머리글을 못 넣으므로 값은 Sec-WebSocket-Protocol 로 (주소에 남기지 않는다)
    const [proto, token] = (request.headers.get('sec-websocket-protocol') || '').split(',').map((s) => s.trim());
    const [client, server] = Object.values(new WebSocketPair());
    const headers = proto === 'wp1' ? { 'sec-websocket-protocol': 'wp1' } : {};
    const reject = (code, why) => {
      server.accept();
      this.shut(server, code, why);
      return new Response(null, { status: 101, webSocket: client, headers });
    };
    if (!alive || proto !== 'wp1' || !token || !m.tokens.includes(await sha(token))) return reject(GONE, 'not allowed');
    if (!this.hosts().length) return reject(HOST_OFF, 'pc offline');
    if (this.phones().length >= lim(this.env, 'MAX_PHONES')) return reject(FULL, 'room full');
    const id = random(6);
    this.ctx.acceptWebSocket(server, ['phone', 'p:' + id]);
    server.serializeAttachment({ role: 'phone', id, tk: lim(this.env, 'PHONE_BURST'), at: Date.now() });
    this.count();
    return new Response(null, { status: 101, webSocket: client, headers });
  }

  // 글 하나를 받아도 되는지 (연결마다 통 채우기)
  take(ws, a, burst, perSec) {
    const now = Date.now();
    a.tk = Math.min(burst, a.tk + ((now - a.at) / 1000) * perSec) - 1;
    a.at = now;
    const ok = a.tk >= 0;
    if (!ok) a.tk = 0;
    ws.serializeAttachment(a);
    return ok;
  }

  async webSocketMessage(ws, raw) {
    const a = ws.deserializeAttachment();
    if (!a || typeof raw !== 'string') return this.shut(ws, 1003, 'text only');
    const isHost = a.role === 'host';
    if (raw.length > lim(this.env, isHost ? 'HOST_MSG_BYTES' : 'PHONE_MSG_BYTES')) return this.shut(ws, 1009, 'too big');
    const host = isHost ? ws : this.hosts()[0];
    if (!host) return this.shut(ws, HOST_OFF, 'pc offline');
    // 방 전체 글 수 (PC 연결에 적어 둔다)
    const h = isHost ? a : host.deserializeAttachment();
    h.total = (h.total || 0) + 1;
    if (h.total > lim(this.env, 'ROOM_MSG_MAX')) return this.destroy('message limit');
    if (!isHost) host.serializeAttachment(h);
    const ok = isHost ? this.take(ws, a, lim(this.env, 'HOST_BURST'), lim(this.env, 'HOST_PER_SEC')) : this.take(ws, a, lim(this.env, 'PHONE_BURST'), lim(this.env, 'PHONE_PER_SEC'));
    if (!ok) return isHost ? undefined : this.shut(ws, TOO_FAST, 'too fast');

    let msg;
    try { msg = JSON.parse(raw); } catch { return; }
    if (!isHost) {
      if (msg.t === 'do') this.tell(host, { t: 'cmd', from: a.id, id: msg.id, d: msg.d });
      return;
    }
    if (msg.t === 'state') {
      const out = JSON.stringify({ t: 'state', d: msg.d });
      for (const p of this.phones()) { try { p.send(out); } catch { /* 닫히는 중 */ } }
    } else if (msg.t === 'res') {
      for (const p of this.ctx.getWebSockets('p:' + msg.to)) this.tell(p, { t: 'res', id: msg.id, ok: msg.ok, error: msg.error });
    } else if (msg.t === 'rotate') {
      const m = await this.meta();
      if (!m) return;
      const code = await directory(this.env).rotate(m.code, m.id);
      if (!code) return;
      Object.assign(m, { code, ticket: random(16), tokens: [] });
      await this.save(m);
      this.kickPhones(GONE, 'new code');
      this.tell(ws, { ...this.info(m), phones: 0 });
    } else if (msg.t === 'bye') {
      await this.destroy('closed by pc');
    }
  }

  async webSocketClose(ws, code) { await this.left(ws); this.shut(ws, code === 1005 || code === 1006 ? 1000 : code, 'bye'); }
  async webSocketError(ws) { await this.left(ws); }

  async left(ws) {
    const a = ws.deserializeAttachment();
    if (!a) return;
    if (a.role === 'phone') return this.count(ws);
    if (this.hosts().some((h) => h !== ws)) return;
    this.kickPhones(HOST_OFF, 'pc offline');
    const m = await this.meta();
    if (m) await this.ctx.storage.setAlarm(Math.min(m.expires, Date.now() + lim(this.env, 'HOST_GRACE_MS')));
  }

  async destroy(why) {
    const m = await this.meta();
    for (const w of this.ctx.getWebSockets()) this.shut(w, GONE, why);
    if (m) await directory(this.env).release(m.code, m.id);
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  async alarm() {
    const m = await this.meta();
    if (!m) return;
    if (m.expires <= Date.now() || !this.hosts().length) await this.destroy('expired');
    else await this.ctx.storage.setAlarm(m.expires);
  }
}
