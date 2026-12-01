//! 웹 계정으로 설치판 로그인 (docs/web/desktop-login.md, 사관님 결정 Q1~Q8 추천안).
//!
//! 1. [웹 계정으로 로그인] → 이 PC 의 127.0.0.1 임시 포트에 작은 받는 곳을 열고, 웹판에 로그인 요청(PKCE challenge · 포트 · PC 이름)을 만든다.
//! 2. 기본 브라우저로 웹판 승인 화면(구글 등 사람 계정 로그인 → '이 PC 연결 허용', 6자리 확인 코드 대조)을 연다.
//! 3. 허용하면 브라우저가 http://127.0.0.1:<포트>/callback?r=&x= 로 한 번 온다 → 1회용 교환 코드 + verifier 로 PC 열쇠를 받는다.
//!    루프백이 막힌 PC 는 브라우저 끝 화면의 마무리 코드(K7M-492)를 직접 넣는다 (`finish_manual`).
//! 4. PC 열쇠('wpd1_…')는 Windows 자격 증명 관리자 · 맥 키체인에만 둔다(keystore). 구글 토큰 · 비밀번호는 오지 않는다.
//!    설정 `webAccount` 에는 열쇠가 아닌 것만(주소 · 열쇠 번호 · 계정 이름 · 교회 목록 · 고른 교회).
//!
//! 열쇠는 계정 단위(Q1): 교회 고르기만 바꾸면 그 교회로 중계 큐 · (웹판 줄의) 클라우드 연결이 바뀐다. 교회 일은 '<교회>.<열쇠>'.
//! 네트워크는 모두 따로 도는 스레드에서만 — 송출 · 조작 화면은 기다리지 않는다.

use crate::core::{Ev, Shared};
use crate::util::now_ms;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// 웹판 기본 주소 (설정 webAccount.url 로 바꿈 · 고급)
pub const DEFAULT_URL: &str = "https://worshippresenter-web.hahadark-media.workers.dev";

static LOGIN: Lazy<Mutex<Value>> = Lazy::new(|| Mutex::new(json!({ "phase": "idle" })));
/// 진행 중인 로그인의 비밀 (화면에 내보내지 않음): (요청 id, verifier, 웹판 주소)
static PENDING: Lazy<Mutex<Option<(String, String, String)>>> = Lazy::new(|| Mutex::new(None));
/// 보관함에서 읽어 둔 PC 열쇠 (설정 파일에는 없다)
static KEY: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));
static TARGET: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));
/// 로그인 시도 번호 (취소 · 새로 시작하면 앞 스레드가 그만둔다)
static GEN: AtomicU64 = AtomicU64::new(0);

// ---------------- 설정 ----------------

/// 웹판 주소: 설정 → 환경 변수 WP_WEB_URL(점검용) → 기본
pub fn base_url(s: &Value) -> String {
    let u = s["webAccount"]["url"].as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from).or_else(|| std::env::var("WP_WEB_URL").ok().filter(|x| !x.is_empty())).unwrap_or_else(|| DEFAULT_URL.to_string());
    u.trim_end_matches('/').to_string()
}

/// https 만 (이 PC 안 시험용 http://127.0.0.1 · localhost 는 허용)
pub fn url_ok(u: &str) -> bool {
    let Ok(p) = url::Url::parse(u) else { return false };
    match p.scheme() {
        "https" => p.host_str().is_some(),
        "http" => matches!(p.host_str(), Some("127.0.0.1") | Some("localhost")),
        _ => false,
    }
}

/// 로그인되어 있나 (열쇠 번호가 설정에 있고 보관함 열쇠를 읽어 둠)
pub fn logged_in(s: &Value) -> bool {
    s["webAccount"]["keyId"].as_str().is_some_and(|x| !x.is_empty()) && KEY.lock().is_some()
}

/// 교회 역할 이름 (화면용)
pub fn role_name(r: &str) -> &'static str {
    match r {
        "owner" => "주인",
        "editor" => "편집자",
        "viewer" => "보기만",
        _ => "",
    }
}

/// 송출 · 동기화 · 중계 큐를 보낼 수 있는 역할
pub fn can_send(role: &str) -> bool {
    matches!(role, "owner" | "editor")
}

/// 지금 고른 교회 연결
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conn {
    pub url: String,
    pub church: String,
    pub name: String,
    pub role: String,
    /// '<교회>.<PC 열쇠>' (설치판 연결 열쇠 자리)
    pub bearer: String,
}

/// 고른 교회 (없거나 목록에 없으면 첫 교회)
pub fn current(s: &Value) -> Option<Conn> {
    if !logged_in(s) {
        return None;
    }
    let a = &s["webAccount"];
    let list = a["churches"].as_array()?;
    let want = a["church"].as_str().unwrap_or("");
    let c = list.iter().find(|c| c["id"].as_str() == Some(want) && !c["blocked"].as_bool().unwrap_or(false)).or_else(|| list.iter().find(|c| !c["blocked"].as_bool().unwrap_or(false)))?;
    let id = c["id"].as_str()?.to_string();
    let key = KEY.lock().clone()?;
    Some(Conn { url: base_url(s), name: c["name"].as_str().unwrap_or(&id).to_string(), role: c["role"].as_str().unwrap_or("").to_string(), bearer: format!("{id}.{key}"), church: id })
}

/// 교회 중계 큐로 보낼 곳 (cuelink): 로그인 · 보낼 수 있는 역할일 때만
pub fn cue_target(s: &Value) -> Option<(String, String)> {
    let c = current(s)?;
    if !can_send(&c.role) {
        return None;
    }
    Some((format!("{}/c/{}/cue", c.url, c.church), c.bearer))
}

/// 교회 중계 큐 주소 (보기 · 걸기 화면 열기)
pub fn cue_page(s: &Value, setup: bool) -> Option<String> {
    let c = current(s)?;
    Some(format!("{}/c/{}/cue{}", c.url, c.church, if setup { "/setup" } else { "" }))
}

// ---------------- 상태 (화면용) ----------------

/// {phase: idle · starting · waiting · exchanging · done · error, code, url(승인 화면), expiresAt, error, message}
pub fn login_status() -> Value {
    LOGIN.lock().clone()
}

fn set_login(v: Value) {
    *LOGIN.lock() = v.clone();
    // 점검용: 진행 상태를 파일로 (끝에서 끝 시험이 승인 화면 주소를 읽는다 — 열쇠는 들어 있지 않다)
    if let Ok(p) = std::env::var("WP_WEBACCT_STATUS") {
        let _ = std::fs::write(p, v.to_string());
    }
}

fn agent(global_ms: u64) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_millis(5000)))
        .timeout_global(Some(Duration::from_millis(global_ms)))
        .http_status_as_error(false)
        .user_agent(concat!("WorshipPresenter/", env!("CARGO_PKG_VERSION"), " web-account"))
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// 웹판에 JSON 보내기 → (상태 코드, 답 JSON)
fn call(method: &str, url: &str, bearer: Option<&str>, body: Option<&Value>) -> Result<(u16, Value), String> {
    let a = agent(15_000);
    let res = match (method, body) {
        ("POST", b) => {
            let mut r = a.post(url).header("Content-Type", "application/json");
            if let Some(t) = bearer {
                r = r.header("Authorization", &format!("Bearer {t}"));
            }
            r.send(b.cloned().unwrap_or(json!({})).to_string())
        }
        _ => {
            let mut r = a.get(url);
            if let Some(t) = bearer {
                r = r.header("Authorization", &format!("Bearer {t}"));
            }
            r.call()
        }
    };
    let mut resp = res.map_err(|e| match e {
        ureq::Error::Timeout(_) => crate::i18n::tr("웹판이 답하지 않습니다 (시간 초과)."),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => crate::i18n::tr("웹판에 연결하지 못했습니다. 인터넷 연결을 확인해 주세요."),
        e => e.to_string(),
    })?;
    let code = resp.status().as_u16();
    let v: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
    Ok((code, v))
}

fn err_of(v: &Value, code: u16) -> String {
    v["error"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {code}"))
}

fn b64url(d: &[u8]) -> String {
    crate::dpapi::b64url(d)
}

fn os_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

// ---------------- 켜기 ----------------

/// 프로그램을 켤 때 한 번: 보관함에서 열쇠를 읽고, 계정 · 교회 목록을 새로 받는다 (따로 도는 스레드)
pub fn init(core: &Shared) {
    let (dir, has) = {
        let c = core.lock();
        (c.data_dir.clone(), c.settings.get()["webAccount"]["keyId"].as_str().is_some_and(|x| !x.is_empty()))
    };
    *TARGET.lock() = crate::keystore::target_for(&dir);
    if has {
        match crate::keystore::get(&TARGET.lock()) {
            Ok(Some(k)) if k.starts_with("wpd1_") => *KEY.lock() = Some(k),
            Ok(_) => {
                // 설정에는 로그인했다고 되어 있는데 보관함에 열쇠가 없다 (다른 PC 로 자료를 옮긴 경우 등) → 로그아웃 상태로
                log::warn!(target: "webacct", "보관함에 웹 계정 열쇠가 없어 로그아웃 상태로 둡니다");
                clear_account(core, Some(crate::i18n::tr("이 PC 의 보관함에 웹 계정 열쇠가 없습니다. 다시 로그인해 주세요.")));
            }
            Err(e) => log::warn!(target: "webacct", "보관함을 읽지 못함: {e}"),
        }
        let c2 = core.clone();
        let _ = std::thread::Builder::new().name("webacct-refresh".into()).spawn(move || {
            let _ = refresh(&c2);
        });
    }
    // 점검용 --webacct-login: 켜자마자 로그인 시작 (끝에서 끝 시험)
    if std::env::args().any(|a| a == "--webacct-login") {
        start_login(core);
    }
}

fn clear_account(core: &Shared, why: Option<String>) {
    *KEY.lock() = None;
    let _ = crate::keystore::delete(&TARGET.lock());
    let mut c = core.lock();
    c.settings.update(|d| {
        let url = d["webAccount"]["url"].clone();
        d["webAccount"] = json!({ "url": url, "notice": why.clone().unwrap_or_default() });
    });
    c.emit(Ev::Ui);
    drop(c);
    crate::cuelink::cancel();
}

// ---------------- 로그인 ----------------

/// [웹 계정으로 로그인] (바로 돌아온다). 진행은 login_status()
pub fn start_login(core: &Shared) {
    let attempt = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let base = base_url(core.lock().settings.get());
    if !url_ok(&base) {
        set_login(json!({ "phase": "error", "error": crate::i18n::tr("웹판 주소는 https:// 로 시작해야 합니다 (고급에서 고치기).") }));
        return;
    }
    set_login(json!({ "phase": "starting" }));
    let core = core.clone();
    let _ = std::thread::Builder::new().name("webacct-login".into()).spawn(move || {
        if let Err(e) = login_thread(&core, attempt, &base) {
            if GEN.load(Ordering::SeqCst) == attempt {
                log::warn!(target: "webacct", "로그인 못 함: {e}");
                set_login(json!({ "phase": "error", "error": e }));
            }
        }
    });
}

/// 기다리는 로그인 그만두기
pub fn cancel_login() {
    GEN.fetch_add(1, Ordering::SeqCst);
    *PENDING.lock() = None;
    set_login(json!({ "phase": "idle" }));
}

/// 브라우저 다시 열기 (승인 화면 주소). 실패하면 LOGIN["browserError"] 에 남긴다
pub fn reopen_browser() -> Result<(), String> {
    let url = LOGIN.lock()["url"].as_str().map(String::from);
    let Some(u) = url else { return Ok(()) };
    open_browser(&u)
}

fn open_browser(u: &str) -> Result<(), String> {
    let r = crate::trackd::open_link(u);
    let mut v = LOGIN.lock().clone();
    if v["phase"] == "waiting" {
        match &r {
            Ok(()) => v["browserError"] = Value::Null,
            Err(e) => {
                log::warn!(target: "webacct", "브라우저를 열지 못함: {e}");
                v["browserError"] = json!(e);
            }
        }
        set_login(v);
    } else if let Err(e) = &r {
        log::warn!(target: "webacct", "브라우저를 열지 못함: {e}");
    }
    r
}

fn login_thread(core: &Shared, attempt: u64, base: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    // 1) 이 PC 안에서만 받는 곳 (127.0.0.1, 빈 포트)
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("{} ({e})", crate::i18n::tr("이 PC 에서 받을 곳을 열지 못했습니다")))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    // 2) PKCE: verifier 는 이 PC 에만, 서버에는 SHA-256 만
    let raw: Vec<u8> = (0..6).flat_map(|_| rand::random::<u64>().to_le_bytes()).collect();
    let verifier = b64url(&raw);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let pc = crate::sync::hostname();
    let (code, v) = call("POST", &format!("{base}/auth/desktop/start"), None, Some(&json!({ "challenge": challenge, "port": port, "name": pc, "app": concat!("WorshipPresenter ", env!("CARGO_PKG_VERSION")), "os": os_name() })))?;
    if code != 200 {
        return Err(err_of(&v, code));
    }
    if GEN.load(Ordering::SeqCst) != attempt {
        return Ok(());
    }
    let id = v["id"].as_str().unwrap_or("").to_string();
    let approve = v["url"].as_str().unwrap_or("").to_string();
    // 승인 화면 주소는 웹판 주소 아래여야 한다 (다른 곳을 열지 않게)
    if id.is_empty() || !approve.starts_with(&format!("{base}/auth/desktop/approve?r=")) {
        return Err(crate::i18n::tr("웹판의 답이 이상합니다.").into());
    }
    let expires = v["expiresAt"].as_i64().unwrap_or(now_ms() + 300_000);
    *PENDING.lock() = Some((id.clone(), verifier.clone(), base.to_string()));
    set_login(json!({ "phase": "waiting", "code": v["code"], "url": approve, "expiresAt": expires, "port": port }));
    let _ = open_browser(&approve);
    // 3) 브라우저가 루프백으로 올 때까지 (취소 · 만료 · 마무리 코드로 끝나면 그만)
    loop {
        if GEN.load(Ordering::SeqCst) != attempt || LOGIN.lock()["phase"] == "done" {
            return Ok(());
        }
        if now_ms() > expires + 5 * 60_000 {
            set_login(json!({ "phase": "error", "error": crate::i18n::tr("시간이 지났습니다. 다시 로그인을 눌러 주세요.") }));
            *PENDING.lock() = None;
            return Ok(());
        }
        match listener.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = head.lines().next().unwrap_or("");
                let path = line.split_whitespace().nth(1).unwrap_or("");
                let q = url::Url::parse(&format!("http://127.0.0.1{path}")).ok();
                let get = |k: &str| q.as_ref().and_then(|u| u.query_pairs().find(|(a, _)| a == k).map(|(_, b)| b.to_string())).unwrap_or_default();
                if !line.starts_with("GET ") || !path.starts_with("/callback") {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                // 이 PC 가 연 요청의 답만 받는다 (다른 요청 번호는 무시 — 남의 계정으로 로그인시키기 막기)
                if get("r") != id {
                    let _ = s.write_all(html(400, "이 PC 에서 시작한 로그인이 아닙니다. 설치판에서 다시 로그인을 눌러 주세요.").as_bytes());
                    continue;
                }
                match exchange(core, Some(&get("x")), None) {
                    Ok(()) => {
                        let done = format!("{base}/auth/desktop/done?r={id}");
                        let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {done}\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                        return Ok(());
                    }
                    Err(e) => {
                        let _ = s.write_all(html(400, &e).as_bytes());
                        set_login(json!({ "phase": "error", "error": e }));
                        return Ok(());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn html(status: u16, msg: &str) -> String {
    let esc = msg.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let body = format!("<!doctype html><meta charset=utf-8><title>WorshipPresenter</title><body style=\"font-family:sans-serif;padding:24px\"><p>{esc}</p></body>");
    format!("HTTP/1.1 {status} Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

/// 루프백이 막힌 PC: 브라우저 끝 화면의 마무리 코드로 (따로 도는 스레드)
pub fn finish_manual(core: &Shared, code: &str) {
    let code = code.trim().to_string();
    if code.is_empty() {
        return;
    }
    let core = core.clone();
    let _ = std::thread::Builder::new().name("webacct-manual".into()).spawn(move || {
        if let Err(e) = exchange(&core, None, Some(&code)) {
            let mut v = LOGIN.lock().clone();
            v["manualError"] = json!(e);
            set_login(v);
        }
    });
}

/// 교환 코드(x) 또는 마무리 코드 → PC 열쇠를 받아 보관함에
fn exchange(core: &Shared, x: Option<&str>, manual: Option<&str>) -> Result<(), String> {
    let Some((id, verifier, base)) = PENDING.lock().clone() else { return Err(crate::i18n::tr("기다리는 로그인이 없습니다. 다시 로그인을 눌러 주세요.").into()) };
    {
        let mut v = LOGIN.lock().clone();
        v["phase"] = json!("exchanging");
        set_login(v);
    }
    let mut body = json!({ "id": id, "verifier": verifier });
    if let Some(x) = x {
        body["x"] = json!(x);
    }
    if let Some(m) = manual {
        body["manual"] = json!(m);
    }
    let (code, v) = call("POST", &format!("{base}/auth/desktop/token"), None, Some(&body))?;
    if code != 200 {
        let mut st = LOGIN.lock().clone();
        // 마무리 코드가 틀린 것은 다시 넣을 수 있게 기다리는 상태로 둔다 (5번까지 — 서버가 셈)
        if code == 401 && manual.is_some() {
            st["phase"] = json!("waiting");
            set_login(st);
        }
        return Err(err_of(&v, code));
    }
    let key = v["key"].as_str().unwrap_or("").to_string();
    if !key.starts_with("wpd1_") {
        return Err(crate::i18n::tr("웹판의 답이 이상합니다.").into());
    }
    if let Err(e) = crate::keystore::set(&TARGET.lock(), &key) {
        // 보관함에 못 넣으면 열쇠를 버린다 (설정 파일에 대신 쓰지 않음) — 서버 쪽 열쇠도 끊는다
        let _ = call("POST", &format!("{base}/api/v1/desktop/logout"), Some(&key), None);
        return Err(format!("{} ({e})", crate::i18n::tr("이 PC 의 자격 증명 보관함에 넣지 못했습니다")));
    }
    *KEY.lock() = Some(key);
    *PENDING.lock() = None;
    let mut c = core.lock();
    let prev = c.settings.get()["webAccount"].clone();
    // 앞에 고른 교회가 새 목록에도 있으면 그대로
    let church = prev["church"].as_str().filter(|p| v["churches"].as_array().is_some_and(|l| l.iter().any(|x| x["id"].as_str() == Some(p)))).map(String::from).unwrap_or_else(|| v["church"].as_str().unwrap_or("").to_string());
    c.settings.update(|d| {
        d["webAccount"] = json!({
            "url": base, "keyId": v["keyId"], "pc": v["name"], "who": v["account"]["who"], "email": v["account"]["email"],
            "churches": v["churches"], "church": church, "at": now_ms(), "askCue": true, "notice": "",
        });
    });
    c.emit(Ev::Ui);
    drop(c);
    set_login(json!({ "phase": "done", "dropped": v["dropped"] }));
    log::info!(target: "webacct", "웹 계정으로 로그인함 (PC 열쇠 {})", v["keyId"].as_str().unwrap_or(""));
    crate::cuelink::resend(core); // 교회 중계 큐를 켜 두었으면 지금 자리를 바로
    Ok(())
}

// ---------------- 로그인 뒤 ----------------

/// 계정 · 교회 목록 새로 받기 (따로 도는 스레드에서 부를 것). 열쇠가 끊겼으면(401) 로그아웃 상태로
pub fn refresh(core: &Shared) -> Result<(), String> {
    let (base, key) = {
        let c = core.lock();
        (base_url(c.settings.get()), KEY.lock().clone())
    };
    let Some(key) = key else { return Ok(()) };
    let (code, v) = call("GET", &format!("{base}/api/v1/desktop/me"), Some(&key), None)?;
    if code == 401 {
        clear_account(core, Some(crate::i18n::tr("웹판에서 이 PC 연결이 끝났습니다 (끊기 · 만료 · 로그아웃). 다시 로그인해 주세요.")));
        return Err(err_of(&v, code));
    }
    if code != 200 {
        return Err(err_of(&v, code));
    }
    let mut c = core.lock();
    c.settings.update(|d| {
        d["webAccount"]["churches"] = v["churches"].clone();
        d["webAccount"]["pc"] = v["key"]["name"].clone();
        if let Some(w) = v["account"]["who"].as_str().filter(|x| !x.is_empty()) {
            d["webAccount"]["who"] = json!(w);
        }
        d["webAccount"]["at"] = json!(now_ms());
    });
    c.emit(Ev::Ui);
    Ok(())
}

/// 교회 고르기 (중계 큐 · 클라우드 연결이 그 교회로)
pub fn set_church(core: &Shared, id: &str) {
    let mut c = core.lock();
    c.settings.update(|d| d["webAccount"]["church"] = json!(id));
    c.emit(Ev::Ui);
    drop(c);
    crate::cuelink::resend(core);
}

/// 로그아웃: 웹판 열쇠를 끊고(되면) 보관함 · 설정의 계정을 지운다. PC 안의 자료는 그대로
pub fn logout(core: &Shared) {
    let (base, key) = {
        let c = core.lock();
        (base_url(c.settings.get()), KEY.lock().clone())
    };
    clear_account(core, None);
    if let Some(k) = key {
        let _ = std::thread::Builder::new().name("webacct-logout".into()).spawn(move || {
            let _ = call("POST", &format!("{base}/api/v1/desktop/logout"), Some(&k), None);
        });
    }
    set_login(json!({ "phase": "idle" }));
}

/// 로그인 뒤 한 번 묻기(Q8)를 했다고 적기
pub fn asked_cue(core: &Shared) {
    let mut c = core.lock();
    c.settings.update(|d| d["webAccount"]["askCue"] = json!(false));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_rules() {
        assert!(url_ok("https://worshippresenter-web.hahadark-media.workers.dev"));
        assert!(url_ok("http://127.0.0.1:8787"));
        assert!(url_ok("http://localhost:8787"));
        assert!(!url_ok("http://example.com"), "https 가 아닌 바깥 주소");
        assert!(!url_ok("javascript:alert(1)"));
        assert_eq!(base_url(&json!({ "webAccount": { "url": "https://x.example/ " } })), "https://x.example");
    }

    #[test]
    fn current_church_and_cue_target() {
        *KEY.lock() = Some("wpd1_AAAAAAAAAA_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into());
        let s = json!({ "webAccount": { "url": "https://w.example", "keyId": "AAAAAAAAAA", "church": "nyc", "churches": [
            { "id": "sarang", "name": "사랑의교회", "role": "owner" }, { "id": "nyc", "name": "신년성회", "role": "viewer" }, { "id": "old", "name": "끊긴 교회", "role": "owner", "blocked": true } ] } });
        let c = current(&s).unwrap();
        assert_eq!((c.church.as_str(), c.role.as_str()), ("nyc", "viewer"));
        assert_eq!(cue_target(&s), None, "보기만 역할은 중계 큐로 보내지 않음");
        let mut s2 = s.clone();
        s2["webAccount"]["church"] = json!("old");
        assert_eq!(current(&s2).unwrap().church, "sarang", "주인이 끊은 교회는 고르지 않음");
        s2["webAccount"]["church"] = json!("sarang");
        let (u, t) = cue_target(&s2).unwrap();
        assert_eq!(u, "https://w.example/c/sarang/cue");
        assert!(t.starts_with("sarang.wpd1_"));
        assert_eq!(crate::cuelink::endpoint(&u), "https://w.example/c/sarang/cue/api/follow");
        *KEY.lock() = None;
        assert_eq!(current(&s2), None, "보관함 열쇠가 없으면 로그아웃");
    }

    #[test]
    fn open_browser_failure_keeps_waiting_and_url_for_copy_fallback() {
        let approve = "https://worshippresenter-web.hahadark-media.workers.dev/auth/desktop/approve?r=req_42&code=482910&from=desktop";
        set_login(json!({ "phase": "waiting", "code": "482910", "url": approve, "expiresAt": now_ms() + 300_000 }));
        let seen_url = std::sync::Arc::new(Mutex::new(String::new()));
        let seen_url2 = seen_url.clone();
        {
            let _g = crate::trackd::override_link_opener(move |plan| {
                *seen_url2.lock() = plan.url().to_string();
                Err("기본 브라우저가 설정되어 있지 않거나 찾을 수 없습니다.".into())
            });
            assert!(reopen_browser().is_err());
        }
        assert_eq!(seen_url.lock().as_str(), approve, "& 포함 주소가 그대로 전달됨");
        let st = login_status();
        assert_eq!(st["phase"], "waiting", "실패해도 로그인 대기 상태는 유지");
        assert_eq!(st["url"], approve, "주소 복사용 전체 주소 유지");
        assert_eq!(st["code"], "482910");
        assert!(st["browserError"].as_str().unwrap_or("").contains("기본 브라우저"));

        // 다시 열기가 성공하면 browserError 가 지워진다
        {
            let _g = crate::trackd::override_link_opener(|_| Ok(()));
            assert!(reopen_browser().is_ok());
        }
        let st2 = login_status();
        assert_eq!(st2["phase"], "waiting");
        assert!(st2["browserError"].is_null(), "성공 시 오류 해제");
        cancel_login();
    }
}
