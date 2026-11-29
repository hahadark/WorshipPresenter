//! [웹판] 같은 브라우저(같은 PC)의 출력 화면으로 송출한다 — 계약 docs/web/architecture.md 5절.
//!
//! - `BroadcastChannel('wp-live')` 로 `{t:'render', client, data, church}` · `{t:'draw', data, church}` 를 보낸다.
//!   data 는 설치판 SSE 와 같은 `Core::output_payload` · `stage_payload` · `draw_json` 그대로 → web/output 을 고치지 않는다.
//! - 새 출력 탭이 `{t:'sync', church}` 를 보내면 모든 화면을 다시 보낸다.
//! - 출력 탭(web/app/local-live.js · 클라우드 어댑터)이 `{t:'out', id, client, kind, ack?}` 를 2초마다 보내면
//!   설치판처럼 '연결된 출력' (core.outputs) 에 넣고, 6초 넘게 소식이 없으면 뺀다.
//! - 예배당 화면 켜기 = 같은 브라우저의 새 창 (누른 직후에만 열 수 있다 — 브라우저의 팝업 규칙).
//!   고른 모니터로 옮기고 그 모니터에 전체 화면 — web/app/outwin-glue.js · web/shared/fswin.js, docs/web/output-fullscreen.md
//! 인터넷이 없어도 같은 브라우저 안에서 돈다 (BroadcastChannel 은 네트워크를 쓰지 않는다).
use crate::outwin::Monitor;
use eframe::wasm_bindgen::{self, prelude::*, JsCast as _};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use wp_core::core::{Ev, OutputClient, Shared};

const CHANNEL: &str = "wp-live";
/// 같은 PC 송출의 교회 표시: 로그인한 교회 ID (둘러보기 · 내 PC 시험은 빈 글). 클라우드 어댑터 · local-live.js 가 같은 교회 것만 받는다
fn church() -> String {
    super::cloud::church()
}

struct Live {
    bc: web_sys::BroadcastChannel,
    core: Shared,
    /// 화면마다 마지막으로 보낸 글 (같으면 다시 보내지 않음)
    last: HashMap<String, String>,
    last_draw: String,
    /// 출력 탭 id → 마지막 소식 (ms)
    seen: HashMap<u64, f64>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
}

fn now() -> f64 {
    js_sys::Date::now()
}

/// 지금 송출할 화면들: main · overlay · stage + 설정의 추가 출력
fn clients(core: &wp_core::core::Core) -> Vec<String> {
    let mut v: Vec<String> = ["main", "overlay", "stage"].iter().map(|s| s.to_string()).collect();
    for o in wp_core::outputs::extra_outputs(core.settings.get()) {
        if let Some(id) = o["id"].as_str() {
            v.push(id.to_string());
        }
    }
    v
}

fn post(bc: &web_sys::BroadcastChannel, msg: &Value) {
    // 구조화 복제로 보낸다 (받는 쪽 어댑터가 data 를 그대로 render 이벤트로 넘긴다)
    match js_sys::JSON::parse(&msg.to_string()) {
        Ok(v) => {
            let _ = bc.post_message(&v);
        }
        Err(e) => log::warn!("송출 글을 만들지 못함: {e:?}"),
    }
}

impl Live {
    /// 바뀐 화면만 (force 면 모두)
    fn push(&mut self, force: bool) {
        if !super::offline::is_primary() || !super::cloud::local_ok() {
            return; // 6단계: 같은 브라우저의 다른 탭이 송출 중 · 점검 4: 클라우드 대기(설치판이 송출 중) — 이 탭은 보기 전용
        }
        let (renders, draw) = {
            let c = self.core.lock();
            let r: Vec<(String, Value)> = clients(&c).into_iter().map(|cl| {
                let d = if cl == "stage" { c.stage_payload() } else { c.output_payload(&cl) };
                (cl, d)
            }).collect();
            (r, c.draw_json())
        };
        for (cl, data) in renders {
            let s = data.to_string();
            if !force && self.last.get(&cl) == Some(&s) {
                continue;
            }
            self.last.insert(cl.clone(), s);
            post(&self.bc, &json!({ "t": "render", "client": cl, "data": data, "church": church() }));
            super::cloud::send(&json!({ "t": "render", "client": cl, "data": data })); // 클라우드 출력 (송출 주체일 때만)
        }
        let ds = draw.to_string();
        if force || ds != self.last_draw {
            self.last_draw = ds;
            post(&self.bc, &json!({ "t": "draw", "data": draw, "church": church() }));
            super::cloud::send(&json!({ "t": "draw", "data": draw }));
        }
    }

    fn on_message(&mut self, m: Value) {
        if m["church"].as_str().unwrap_or("") != church() {
            return;
        }
        match m["t"].as_str() {
            Some("sync") => self.push(true),
            Some("out") => {
                let Some(id) = m["id"].as_u64() else { return };
                // 클라우드로도 붙은 출력은 중계실의 viewers 로 센다 (두 번 세지 않게)
                if m["cloud"].as_bool().unwrap_or(false) && super::cloud::active() {
                    return;
                }
                let client = m["client"].as_str().unwrap_or("main").to_string();
                let kind = m["kind"].as_str().unwrap_or("browser").to_string();
                let first = !self.seen.contains_key(&id);
                self.seen.insert(id, now());
                let mut c = self.core.lock();
                let o = c.outputs.entry(id).or_insert_with(|| OutputClient { client, kind, connected_at: now() as i64, ack: None });
                if m["ack"].is_object() {
                    let a = &m["ack"];
                    o.ack = Some(json!({ "version": a["version"], "at": now() as i64, "width": a["width"], "height": a["height"], "visible": a["visible"], "latency": a["latency"] }));
                }
                if first || m["ack"].is_object() {
                    c.emit(Ev::Outputs);
                }
            }
            Some("bye") => {
                if let Some(id) = m["id"].as_u64() {
                    self.seen.remove(&id);
                    let mut c = self.core.lock();
                    c.outputs.remove(&id);
                    c.emit(Ev::Outputs);
                }
            }
            Some("cmd") if super::offline::is_primary() && super::cloud::local_ok() => {
                // 출력 화면의 영상 알림 (설치판 /api/command 의 videoMeta · videoEnded 만)
                let key = m["args"]["key"].as_str().unwrap_or("").to_string();
                let dur = m["args"]["duration"].as_f64();
                let mut c = self.core.lock();
                match m["cmd"].as_str() {
                    Some("videoMeta") => c.video_meta(&key, dur),
                    Some("videoEnded") => c.video_ended(&key, dur),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// 소식이 끊긴 출력 탭 빼기
    fn prune(&mut self) {
        let t = now();
        let gone: Vec<u64> = self.seen.iter().filter(|(_, at)| t - **at > 6000.0).map(|(id, _)| *id).collect();
        if gone.is_empty() {
            return;
        }
        let mut c = self.core.lock();
        for id in gone {
            self.seen.remove(&id);
            c.outputs.remove(&id);
        }
        c.emit(Ev::Outputs);
    }
}

/// 시작: 채널을 열고 코어의 송출 알림(Ev::Live · Ev::Draw)을 듣는다
pub fn start(core: Shared) {
    // 출력 창 도우미가 모니터 목록 · 전체 화면 상태가 바뀌었다고 알리면 화면을 다시 그린다 (outwin-glue.js wpOutChanged)
    if let Some(w) = web_sys::window() {
        let f = Closure::<dyn Fn()>::new(super::cloud::repaint_now);
        let _ = js_sys::Reflect::set(&w, &JsValue::from_str("wpOutChanged"), f.as_ref());
        f.forget();
    }
    let bc = match web_sys::BroadcastChannel::new(CHANNEL) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("BroadcastChannel 을 열지 못함 — 같은 PC 송출 없음: {e:?}");
            return;
        }
    };
    let onmsg = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(|e: web_sys::MessageEvent| {
        let v: Value = js_sys::JSON::stringify(&e.data()).ok().and_then(|s| s.as_string()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        LIVE.with(|l| {
            if let Some(l) = l.borrow_mut().as_mut() {
                l.on_message(v);
            }
        });
    });
    bc.set_onmessage(Some(onmsg.as_ref().unchecked_ref()));
    onmsg.forget();
    let mut rx = core.lock().tx.subscribe();
    LIVE.with(|l| *l.borrow_mut() = Some(Live { bc, core, last: HashMap::new(), last_draw: String::new(), seen: HashMap::new() }));
    with(|l| l.push(true));
    wasm_bindgen_futures::spawn_local(async move {
        loop {
            match rx.recv().await {
                Ok(Ev::Live) | Ok(Ev::Draw) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => with(|l| l.push(false)),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
    let tick = Closure::<dyn FnMut()>::new(|| with(|l| l.prune()));
    if let Some(w) = web_sys::window() {
        let _ = w.set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 2000);
    }
    tick.forget();
}

/// 모든 화면을 다시 보낸다 (새 출력 탭 · 클라우드 sync)
pub fn push_all() {
    with(|l| l.push(true));
}

fn with(f: impl FnOnce(&mut Live)) {
    LIVE.with(|l| {
        if let Some(l) = l.borrow_mut().as_mut() {
            f(l);
        }
    });
}

// ---------------- 예배당 화면 창 (outwin.rs 의 웹 자리) ----------------
// 모니터 고르기 · 그 모니터에 전체 화면은 브라우저 도우미 web/app/outwin-glue.js (window.wpOut) 가 한다 — docs/web/output-fullscreen.md

fn out_glue() -> Option<JsValue> {
    let w = web_sys::window()?;
    let g = js_sys::Reflect::get(&w, &JsValue::from_str("wpOut")).ok()?;
    (!g.is_undefined()).then_some(g)
}

fn out_call(name: &str, args: &[JsValue]) -> Option<JsValue> {
    let g = out_glue()?;
    let f: js_sys::Function = js_sys::Reflect::get(&g, &JsValue::from_str(name)).ok()?.dyn_into().ok()?;
    let arr = js_sys::Array::new();
    for a in args {
        arr.push(a);
    }
    f.apply(&g, &arr).ok()
}

fn out_json(name: &str, args: &[JsValue]) -> Value {
    out_call(name, args).and_then(|v| v.as_string()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

/// 도우미가 아는 화면 목록 (창 관리 권한이 있을 때만 이름 · 크기)
fn screen_list() -> Value {
    out_json("list", &[])
}

/// 화면 목록. 창 관리 권한이 있으면 모니터마다 이름 · 크기, 없으면 '이 화면' (+ 다른 화면이 있으면 '다른 화면')
pub fn monitors() -> Vec<Monitor> {
    let l = screen_list();
    let scr = l["screens"].as_array().cloned().unwrap_or_default();
    if !scr.is_empty() {
        return scr
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let here = if s["here"] == true { " · 조작 화면" } else { "" };
                Monitor { index: i, name: format!("{}{here}", s["label"].as_str().unwrap_or("모니터")), size: (s["w"].as_i64().unwrap_or(0) as i32, s["h"].as_i64().unwrap_or(0) as i32), primary: s["primary"] == true }
            })
            .collect();
    }
    let Some(w) = web_sys::window() else { return vec![] };
    let (sw, sh) = w.screen().map(|s| (s.width().unwrap_or(1920), s.height().unwrap_or(1080))).unwrap_or((1920, 1080));
    let mut v = vec![Monitor { index: 0, name: "이 화면".into(), size: (sw, sh), primary: true }];
    if l["extended"] == true {
        v.push(Monitor { index: 1, name: "다른 화면 (창 관리 권한을 주면 이름 · 크기)".into(), size: (sw, sh), primary: false });
    }
    v
}

/// 모니터 번호 → 도우미의 화면 열쇠 ('left,top'). 이름을 모르면 빈 글
fn screen_key(index: usize) -> String {
    screen_list()["screens"].get(index).and_then(|s| s["key"].as_str()).unwrap_or("").to_string()
}

/// 이 브라우저가 기억한 모니터 (localStorage — 브라우저 · PC 마다 다르니 교회 설정에 두지 않는다)
pub fn chosen_monitor() -> Option<usize> {
    let l = screen_list();
    let key = l["chosen"].as_str().unwrap_or("");
    if key.is_empty() {
        return None;
    }
    l["screens"].as_array()?.iter().position(|s| s["key"] == key)
}

pub fn choose_monitor(index: usize) {
    let k = screen_key(index);
    if !k.is_empty() {
        out_call("choose", &[JsValue::from_str(&k)]);
    }
}

/// 모니터 목록을 다시 읽는다 (권한을 물어도 되면 ask — 누른 직후에만). 끝나면 화면을 다시 그림
pub fn refresh_monitors(ask: bool) {
    if let Some(p) = out_call("refresh", &[JsValue::from_bool(ask)]).and_then(|v| v.dyn_into::<js_sys::Promise>().ok()) {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(p).await;
            super::cloud::repaint_now();
        });
    }
}

fn client_state(client: &str) -> Value {
    out_json("state", &[JsValue::from_str(client)])
}

pub fn window_open() -> bool {
    is_open("main")
}

pub fn is_open(client: &str) -> bool {
    client_state(client)["open"] == true
}

/// 출력 창이 전체 화면인가 (창이 알려 준 것, 모르면 None)
pub fn is_fullscreen(client: &str) -> Option<bool> {
    client_state(client)["fs"].as_bool()
}

/// 조작 화면의 '전체 화면' 단추 (누른 직후): 이미 열린 출력 창을 고른 모니터에 전체 화면으로
pub fn fullscreen(client: &str, monitor: usize) -> bool {
    out_call("fullscreen", &[JsValue::from_str(client), JsValue::from_str(&screen_key(monitor))]).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn notify_later(msg: String, kind: &'static str) {
    wp_core::web::defer(0, move || with(|l| l.core.lock().notify(msg.clone(), kind)));
}

/// 출력 창 열기 (누른 직후, 같은 프레임에서). 이미 열려 있으면 새로 열지 않고 그 창을 그 모니터 · 전체 화면으로.
/// 팝업이 막히면 오류 글
pub fn open_window(client: &str, monitor: usize, windowed: bool) -> Result<(), String> {
    let url = format!("{}{client}?window=1", super::cloud::outputs_base());
    // 모니터가 하나뿐이면 옮기지 않는다 (조작 화면을 덮지 않게) — 지금처럼 새 창 + 안내
    let single = screen_list()["screens"].as_array().is_some_and(|a| a.len() <= 1);
    let key = if windowed || single { String::new() } else { screen_key(monitor) };
    let r = out_json("open", &[JsValue::from_str(client), JsValue::from_str(&url), JsValue::from_str(&key), JsValue::from_bool(windowed)]);
    if r.is_null() {
        return Err("출력 창 도우미(outwin-glue.js)를 찾지 못했습니다. 페이지를 다시 열어 주세요.".into());
    }
    if r["ok"] != true {
        return Err("브라우저가 새 창을 막았습니다. 주소 표시줄의 팝업 허용을 눌러 주세요.".into());
    }
    if windowed {
        return Ok(());
    }
    let perm = r["perm"].as_str().unwrap_or("").to_string();
    let extended = screen_list()["extended"] == true;
    if key.is_empty() && extended && monitor > 0 {
        // 다른 모니터가 있는데 이름을 모름 = 창 관리 권한이 아직 → 지금 묻고(누른 직후), 받으면 그 모니터로 옮긴다
        if perm == "denied" || perm == "unsupported" {
            notify_later("출력 창을 이 화면에 열었습니다. 다른 모니터로 옮기려면 주소 표시줄의 사이트 설정에서 '창 관리' 를 허용해 주세요 (아니면 창을 끌어다 놓고 F11).".into(), "info");
        } else {
            let client = client.to_string();
            if let Some(p) = out_call("refresh", &[JsValue::TRUE]).and_then(|v| v.dyn_into::<js_sys::Promise>().ok()) {
                wasm_bindgen_futures::spawn_local(async move {
                    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
                    // 권한을 받았으면 주 모니터가 아닌 첫 모니터(또는 기억한 것)로
                    let mons = monitors();
                    let to = chosen_monitor().or_else(|| mons.iter().find(|m| !m.primary).map(|m| m.index));
                    if let Some(i) = to {
                        let k = screen_key(i);
                        if !k.is_empty() {
                            out_call("move", &[JsValue::from_str(&client), JsValue::from_str(&k)]);
                            notify_later("출력 창을 다른 모니터로 옮겼습니다. 그 창의 '전체 화면' 단추나 조작 화면의 [전체 화면] 을 한 번 누르세요.".into(), "info");
                        }
                    }
                    super::cloud::repaint_now();
                });
            }
        }
        return Ok(());
    }
    if single && r["fresh"] == true {
        notify_later("모니터가 하나라 출력 창을 이 화면에 열었습니다. 예배당 모니터를 연결하면 '모니터 다시 찾기' 로 고를 수 있습니다.".into(), "info");
        return Ok(());
    }
    if r["fresh"] == true {
        // 새 창: '자동 전체 화면' 이 허용돼 있으면 창이 스스로 전체 화면이 된다. 1.5초 뒤에도 아니면 한 번 더 누르는 길을 알린다
        let client = client.to_string();
        wp_core::web::defer(1500, move || {
            if is_fullscreen(&client) != Some(true) && is_open(&client) {
                let msg = "출력 창을 열었습니다. 전체 화면은 그 창 가운데 [전체 화면] 이나 여기 [전체 화면] 을 한 번 누르세요. (사이트 설정에서 '자동 전체 화면' 을 허용하면 다음부터 바로)";
                with(|l| if client == "main" { l.core.lock().notify_act(msg, "info", "output-fs") } else { l.core.lock().notify(msg, "info") });
            }
            super::cloud::repaint_now();
        });
    }
    Ok(())
}

pub fn close_window() {
    close("main");
}

pub fn close(client: &str) {
    out_call("close", &[JsValue::from_str(client)]);
}
