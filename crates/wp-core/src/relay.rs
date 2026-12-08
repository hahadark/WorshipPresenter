//! 다른 망(LTE)에서도 쓰는 휴대폰 리모컨: 인터넷 중계 (relay/ 의 Cloudflare Worker)
//! - 켜면 방을 하나 만들고 WebSocket 으로 붙어 있는다. 휴대폰이 보낸 리모컨 명령만 받아 하고, 지금·다음 상태를 보낸다.
//! - 휴대폰 명령은 여기서 허용 목록(`allowed`)으로 거른다. 파일·설정은 중계로 열지 않는다.
//! - PC 비밀은 메모리에만 (설정 파일에 쓰지 않음). 프로그램을 켤 때마다 방과 예배 번호가 새로 생긴다.
//! - 인터넷이 끊기면 점점 늦춰 가며 다시 붙는다. 같은 와이파이 리모컨(remote.rs)과는 따로 돈다.

use crate::core::{Ev, Shared};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

pub const DEFAULT_URL: &str = "https://remote.ingonglab.com";

#[derive(Clone, Default, PartialEq)]
struct Status {
    /// off | connecting | online | error
    state: &'static str,
    error: String,
    code: String,
    ticket: String,
    room: String,
    phones: u64,
}

static STATUS: Lazy<Mutex<Status>> = Lazy::new(|| Mutex::new(Status { state: "off", ..Default::default() }));
/// 지금 도는 연결 (주소, 차례 번호). 차례 번호가 바뀌면 그 스레드는 방을 닫고 끝난다.
static RUN: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));
static GEN: AtomicU64 = AtomicU64::new(0);
static ROTATE: AtomicBool = AtomicBool::new(false);

/// 설정 remote.relay {enabled, url}. 기본은 꺼짐.
pub fn conf(settings: &Value) -> (bool, String) {
    let r = &settings["remote"]["relay"];
    let url = r["url"].as_str().map(|s| s.trim().trim_end_matches('/')).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_URL);
    (r["enabled"].as_bool().unwrap_or(false), url.to_string())
}

/// 비밀값이 오가므로 https 만. 시험용으로 이 PC(127.0.0.1)만 http 를 받는다.
pub fn check_url(url: &str) -> Result<url::Url, String> {
    let u = url::Url::parse(url).map_err(|_| crate::i18n::tr("중계 주소가 올바르지 않습니다.").to_string())?;
    match (u.scheme(), u.host_str()) {
        ("https", Some(_)) => Ok(u),
        ("http", Some("127.0.0.1" | "localhost")) => Ok(u),
        _ => Err(crate::i18n::tr("중계 주소는 https:// 로 시작해야 합니다.").to_string()),
    }
}

/// 조작 화면 · 점검이 보는 상태. link 는 QR 에 넣는 주소 (한 번 쓰면 새로 바뀜)
pub fn status(settings: &Value) -> Value {
    let (enabled, url) = conf(settings);
    let s = STATUS.lock().clone();
    let online = enabled && s.state == "online";
    json!({
        "enabled": enabled, "url": url, "state": if enabled { s.state } else { "off" }, "error": s.error,
        "code": if online { s.code.clone() } else { String::new() },
        "link": if online && !s.ticket.is_empty() { format!("{url}/#r={}&k={}", s.room, s.ticket) } else { String::new() },
        "phones": if online { s.phones } else { 0 },
    })
}

/// '새 번호': 예배 번호 · QR 을 바꾸고 들어온 휴대폰을 모두 끊는다
pub fn new_code() {
    ROTATE.store(true, Ordering::SeqCst);
}

/// 휴대폰이 보낸 것에서 리모컨 명령만, 아는 칸만 골라 새로 만든다. 나머지는 버린다.
pub fn allowed(a: &Value) -> Option<Value> {
    let text = |k: &str, n: usize| a[k].as_str().unwrap_or("").chars().take(n).collect::<String>();
    let index = || a["index"].as_i64().filter(|i| (-1..100_000).contains(i));
    Some(match a["action"].as_str()? {
        x @ ("next" | "prev" | "toggle" | "off") => json!({ "action": x }),
        x @ ("goto" | "cue") => json!({ "action": x, "index": index().filter(|i| *i >= 0)? }),
        "name" => json!({ "action": "name", "index": index()? }),
        "message" => json!({ "action": "message", "text": text("text", 300) }),
        "timer" => {
            let op = a["op"].as_str().filter(|o| matches!(*o, "start" | "pause" | "resume" | "reset" | "add" | "until"))?;
            json!({ "action": "timer", "op": op, "minutes": a["minutes"].as_f64().unwrap_or(0.0).clamp(-600.0, 600.0), "at": text("at", 12) })
        }
        // hold(출력 기본으로 남기기)는 설정을 바꾸는 일이라 넘기지 않는다
        "scene" => json!({ "action": "scene", "output": text("output", 60), "id": text("id", 60), "clear": a["clear"] == true }),
        _ => return None,
    })
}

/// 중계로 보내는 상태: 이 PC 안의 파일 주소(image)는 뺀다
fn state_out(core: &Shared) -> Value {
    let mut v = crate::remote::state_for(&core.lock());
    v["live"]["image"] = json!("");
    v
}

/// 바뀐 것이 있는지 비교하는 열쇠: 도는 타이머의 남은 시간은 끝나는 때로 바꿔 본다 (1초마다 보내지 않게)
fn state_key(v: &Value) -> String {
    let mut k = v.clone();
    let t = &v["stage"]["timer"];
    if t.is_object() {
        let end = if t["running"] == true { (t["remaining"].as_f64().unwrap_or(0.0) + t["now"].as_f64().unwrap_or(0.0)) / 2000.0 } else { t["remaining"].as_f64().unwrap_or(0.0) };
        k["stage"]["timer"] = json!([t["running"], t["duration"], end.round()]);
    }
    k.to_string()
}

fn changed(core: &Shared, mine: u64, f: impl FnOnce(&mut Status)) {
    let dirty = {
        let mut s = STATUS.lock();
        if GEN.load(Ordering::SeqCst) != mine {
            return;
        }
        let before = s.clone();
        f(&mut s);
        // 점검용 (개발 빌드에만 들어감): tools/relay/e2e.js 가 번호·QR 을 읽는다
        #[cfg(debug_assertions)]
        if let Ok(p) = std::env::var("WP_RELAY_STATUS") {
            let _ = std::fs::write(p, json!({ "state": s.state, "code": s.code, "ticket": s.ticket, "room": s.room, "phones": s.phones }).to_string());
        }
        *s != before
    };
    if dirty {
        core.lock().emit(Ev::Ui);
    }
}

struct Room {
    id: String,
    secret: String,
}

fn create_room(url: &str) -> Result<Room, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
    let mut res = agent.post(format!("{url}/api/rooms")).send_empty().map_err(|_| crate::i18n::tr("중계 서버에 닿지 않습니다. 인터넷 연결을 확인하세요.").to_string())?;
    match res.status().as_u16() {
        200 => {}
        429 => return Err(crate::i18n::tr("이 인터넷 주소에서 방을 너무 많이 만들었습니다. 잠시 뒤 다시 시도합니다.").to_string()),
        503 => return Err(crate::i18n::tr("중계 서버가 가득 찼습니다. 잠시 뒤 다시 시도합니다.").to_string()),
        c => return Err(format!("{} ({c})", crate::i18n::tr("중계 서버가 응답하지 않습니다."))),
    }
    let v: Value = res.body_mut().read_json().map_err(|e| e.to_string())?;
    match (v["room"].as_str(), v["secret"].as_str()) {
        (Some(id), Some(secret)) => Ok(Room { id: id.into(), secret: secret.into() }),
        _ => Err(crate::i18n::tr("중계 서버가 응답하지 않습니다.").to_string()),
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// 연결. Err(true) 면 방이 없어진 것 (새로 만들어야 함)
fn connect(base: &url::Url, room: &Room) -> Result<(Ws, TcpStream), bool> {
    let host = base.host_str().ok_or(false)?;
    let tls = base.scheme() == "https";
    let port = base.port_or_known_default().unwrap_or(443);
    let tcp = (host, port).to_socket_addrs().map_err(|_| false)?.find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(8)).ok()).ok_or(false)?;
    tcp.set_read_timeout(Some(Duration::from_secs(10))).ok();
    tcp.set_write_timeout(Some(Duration::from_secs(10))).ok();
    let handle = tcp.try_clone().map_err(|_| false)?;
    let addr = format!("{}://{host}:{port}/api/host?room={}", if tls { "wss" } else { "ws" }, room.id);
    let mut req = addr.into_client_request().map_err(|_| false)?;
    req.headers_mut().insert("authorization", format!("Bearer {}", room.secret).parse().map_err(|_| false)?);
    match tungstenite::client_tls_with_config(req, tcp, None, None) {
        Ok((ws, _)) => Ok((ws, handle)),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => Err(matches!(r.status().as_u16(), 401 | 404 | 410)),
        Err(_) => Err(false),
    }
}

fn send(ws: &mut Ws, v: Value) -> bool {
    ws.send(Message::text(v.to_string())).is_ok()
}

/// 붙어 있는 동안. true 면 방이 닫힌 것 (새 방을 만들어야 함)
fn session(core: &Shared, ws: &mut Ws, sock: &TcpStream, mine: u64) -> bool {
    // 명령이 오면 바로 읽히고, 아무것도 없으면 0.1초마다 깨어 상태가 바뀌었는지 본다
    sock.set_read_timeout(Some(Duration::from_millis(100))).ok();
    let mut sent = String::new();
    let mut checked = Instant::now();
    let mut pinged = Instant::now();
    let mut heard = Instant::now();
    let mut phones = 0u64;
    let mut dirty = false;
    loop {
        if GEN.load(Ordering::SeqCst) != mine {
            send(ws, json!({ "t": "bye" }));
            let _ = ws.close(None);
            let _ = ws.flush();
            return false;
        }
        if ROTATE.swap(false, Ordering::SeqCst) && !send(ws, json!({ "t": "rotate" })) {
            return false;
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                let Ok(m) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                match m["t"].as_str().unwrap_or("") {
                    "info" => {
                        let n = m["phones"].as_u64().unwrap_or(0);
                        dirty |= n > phones;
                        phones = n;
                        changed(core, mine, |s| {
                            s.state = "online";
                            s.error.clear();
                            s.code = m["code"].as_str().unwrap_or("").into();
                            s.ticket = m["ticket"].as_str().unwrap_or("").into();
                            s.phones = n;
                        });
                    }
                    "phones" => {
                        let n = m["n"].as_u64().unwrap_or(0);
                        if n > phones {
                            sent.clear(); // 새로 들어온 휴대폰에게 지금 상태를 다시
                            dirty = true;
                        }
                        phones = n;
                        changed(core, mine, |s| s.phones = n);
                    }
                    "cmd" => {
                        let done = match allowed(&m["d"]) {
                            // 잠금을 먼저 풀고 답을 보낸다
                            Some(a) => {
                                let r = crate::remote::act(&mut core.lock(), &a);
                                r.map(|_| ())
                            }
                            None => Err(crate::i18n::tr("알 수 없는 조작입니다.").to_string()),
                        };
                        // 바뀐 화면을 먼저, 답을 그다음 (휴대폰이 답을 받으면 새 상태가 이미 있게)
                        let now = state_out(core);
                        let key = state_key(&now);
                        if key != sent {
                            sent = key;
                            if !send(ws, json!({ "t": "state", "d": now })) {
                                return false;
                            }
                        }
                        if !send(ws, json!({ "t": "res", "to": m["from"], "id": m["id"], "ok": done.is_ok(), "error": done.err() })) {
                            return false;
                        }
                    }
                    "end" => return m["code"] == 4001,
                    _ => {}
                }
            }
            Ok(Message::Close(c)) => return c.is_some_and(|c| u16::from(c.code) == 4001),
            Ok(_) => heard = Instant::now(),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return false,
        }
        // 휴대폰이 있을 때만 상태를 보낸다
        if phones > 0 && (dirty || checked.elapsed() >= Duration::from_millis(400)) {
            checked = Instant::now();
            dirty = false;
            let now = state_out(core);
            let key = state_key(&now);
            if key != sent {
                sent = key;
                if !send(ws, json!({ "t": "state", "d": now })) {
                    return false;
                }
            }
        }
        if pinged.elapsed() >= Duration::from_secs(25) {
            pinged = Instant::now();
            if ws.send(Message::Ping(Default::default())).is_err() {
                return false;
            }
        }
        if heard.elapsed() >= Duration::from_secs(60) {
            return false;
        }
    }
}

fn run(core: Shared, url: String, mine: u64) {
    let base = match check_url(&url) {
        Ok(u) => u,
        Err(e) => {
            changed(&core, mine, |s| {
                s.state = "error";
                s.error = e;
            });
            return;
        }
    };
    let mut room: Option<Room> = None;
    let mut wait = 2u64;
    while GEN.load(Ordering::SeqCst) == mine {
        let mut error = String::new();
        if room.is_none() {
            match create_room(&url) {
                Ok(r) => room = Some(r),
                Err(e) => error = e,
            }
        }
        if let Some(r) = &room {
            let id = r.id.clone();
            changed(&core, mine, |s| s.room = id);
            match connect(&base, r) {
                Ok((mut ws, sock)) => {
                    log::info!("리모컨 인터넷 중계에 연결됨");
                    wait = 2;
                    if session(&core, &mut ws, &sock, mine) {
                        room = None;
                    }
                    if GEN.load(Ordering::SeqCst) != mine {
                        return;
                    }
                    error = crate::i18n::tr("중계와 연결이 끊겼습니다. 다시 붙는 중입니다.").to_string();
                }
                Err(gone) => {
                    if gone {
                        room = None;
                    }
                    error = crate::i18n::tr("중계 서버에 닿지 않습니다. 인터넷 연결을 확인하세요.").to_string();
                }
            }
        }
        log::warn!("리모컨 인터넷 중계: {error}");
        changed(&core, mine, |s| {
            s.state = "error";
            s.error = error;
            s.phones = 0;
        });
        // 기다리는 동안에도 끄면 바로 끝낸다
        let until = Instant::now() + Duration::from_secs(wait);
        while Instant::now() < until && GEN.load(Ordering::SeqCst) == mine {
            std::thread::sleep(Duration::from_millis(200));
        }
        wait = (wait * 2).min(60);
    }
}

/// 설정에 맞춰 켜고 끈다 (remote::init 이 설정이 바뀔 때마다 부름)
pub fn sync(core: Shared) {
    let (enabled, url) = conf(core.lock().settings.get());
    let want = enabled.then_some(url);
    let mut cur = RUN.lock();
    if *cur == want {
        return;
    }
    *cur = want.clone();
    let mine = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    ROTATE.store(false, Ordering::SeqCst);
    *STATUS.lock() = Status { state: if want.is_some() { "connecting" } else { "off" }, ..Default::default() };
    if let Some(url) = want {
        // 명령을 처리하다 tokio 작업을 띄우는 곳이 있어 같은 런타임 안에서 돌린다
        let rt = tokio::runtime::Handle::current();
        let c = core.clone();
        std::thread::spawn(move || {
            let _g = rt.enter();
            run(c, url, mine);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_remote_commands_pass() {
        assert_eq!(allowed(&json!({ "action": "next", "pin": "1", "path": "C:/" })), Some(json!({ "action": "next" })));
        assert_eq!(allowed(&json!({ "action": "cue", "index": 3 })), Some(json!({ "action": "cue", "index": 3 })));
        assert_eq!(allowed(&json!({ "action": "cue", "index": -1 })), None);
        assert_eq!(allowed(&json!({ "action": "name", "index": -1 })), Some(json!({ "action": "name", "index": -1 })));
        for a in ["obsPip", "obsFull", "settings", "open", "save", ""] {
            assert_eq!(allowed(&json!({ "action": a })), None, "{a}");
        }
        assert_eq!(allowed(&json!("next")), None);
        assert_eq!(allowed(&json!({ "action": "timer", "op": "delete" })), None);
        let s = allowed(&json!({ "action": "scene", "output": "main", "id": "full", "hold": true })).unwrap();
        assert!(s.get("hold").is_none(), "설정을 바꾸는 '계속 쓰기'는 넘기지 않음");
        assert_eq!(allowed(&json!({ "action": "message", "text": "가".repeat(900) })).unwrap()["text"].as_str().unwrap().chars().count(), 300);
    }

    #[test]
    fn url_and_defaults() {
        assert_eq!(conf(&json!({ "remote": { "pin": "1" } })), (false, DEFAULT_URL.to_string()));
        assert_eq!(conf(&json!({ "remote": { "relay": { "enabled": true, "url": " https://a.example/ " } } })), (true, "https://a.example".to_string()));
        assert!(check_url(DEFAULT_URL).is_ok());
        assert!(check_url("http://127.0.0.1:8787").is_ok());
        assert!(check_url("http://remote.ingonglab.com").is_err());
        assert!(check_url("remote").is_err());
    }

    #[test]
    fn running_timer_does_not_resend_every_second() {
        let a = json!({ "stage": { "timer": { "running": true, "remaining": 60000, "duration": 60000, "now": 1000000 } } });
        let b = json!({ "stage": { "timer": { "running": true, "remaining": 59000, "duration": 60000, "now": 1001000 } } });
        let c = json!({ "stage": { "timer": { "running": true, "remaining": 359000, "duration": 360000, "now": 1001000 } } });
        assert_eq!(state_key(&a), state_key(&b));
        assert_ne!(state_key(&a), state_key(&c));
    }
}
