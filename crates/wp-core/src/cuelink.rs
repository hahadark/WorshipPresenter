//! 외부 큐 연동 (2027 신년축복성회 중계 큐 페이지 같은 바깥 큐시트 따라가기)
//!
//! 송출하는 곡 제목과 슬라이드의 부분 표시(V1 · C · B …)를 바깥 큐 서버(Cloudflare Worker `POST /api/follow`)로 보낸다.
//! 송출이 절대 멈추거나 느려지지 않게:
//! - 코어 잠금 안에서는 보낼 글(신호)만 만들고 바로 놓는다. 네트워크는 따로 도는 전송 스레드에서만.
//! - 전송 스레드는 '가장 최근 신호 하나'만 들고 있다. 밀린 신호는 버리고 마지막 것만 보낸다.
//! - 짧은 시간 제한(연결 1.5초 · 전체 3초), 실패는 무시하고 1→2→4…10초 간격으로 마지막 신호를 다시 보낸다.
//!
//! 설정 `cueLink` {enabled, url, token, church}. token 은 큐 서버의 진행자 PIN 이나 연동용 토큰(FOLLOW_TOKEN).
//! `church` 를 켜면 웹 계정으로 로그인한 교회의 중계 큐(웹판 /c/<교회>/cue)로 보낸다 (webacct, 열쇠는 보관함에서).
//! 둘 다 켜져 있으면 따로 띄운 외부 큐(enabled · url)가 먼저다 — 신년성회처럼 따로 띄운 Worker 와 같이 쓸 때 (사관님 결정 Q8).
//! 부분 이름 규칙은 바깥 큐 저장소 README 와 docs/cue-link.md 에 있다.

use crate::core::{Core, Ev, Shared};
use crate::util::now_ms;
use once_cell::sync::Lazy;
use parking_lot::{Condvar, Mutex};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// 보낼 곳
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cfg {
    pub url: String,
    pub token: String,
}

/// 설정에서 연동 정보 (꺼져 있거나 주소가 이상하면 None)
pub fn cfg_of(s: &Value) -> Option<Cfg> {
    let c = &s["cueLink"];
    if !c["enabled"].as_bool().unwrap_or(false) {
        // 교회 중계 큐 (웹 계정): 로그인 · 송출할 수 있는 역할일 때만
        if c["church"].as_bool().unwrap_or(false) {
            return crate::webacct::cue_target(s).map(|(url, token)| Cfg { url, token });
        }
        return None;
    }
    let url = c["url"].as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() < 10 {
        return None;
    }
    Some(Cfg { url, token: c["token"].as_str().unwrap_or("").trim().to_string() })
}

/// 주소 뒤에 /api/follow (이미 붙어 있으면 그대로)
pub fn endpoint(url: &str) -> String {
    let u = url.trim_end_matches('/');
    if u.ends_with("/api/follow") { u.to_string() } else { format!("{u}/api/follow") }
}

/// 부분 표시 글 → 낱말 목록 ("V1 V1 C, V2 C" · 빈칸·쉼표·/·| 로 나눔)
pub fn marks_of(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || ",/|·→>".contains(c)).filter(|x| !x.is_empty()).map(String::from).collect()
}

/// '부분 표시'(item.partMarks)를 슬라이드에 단다: slide.part.
/// 찬송가·PPT 는 원래 슬라이드 번호(이름표 1, 2, … — 차례를 바꾸거나 범위를 골라도 그대로) 차례, 공지·찬양은 글 묶음(src) 차례.
/// 낱말 '-' 나 '_' 는 그 슬라이드를 비워 둔다.
pub fn apply_marks(it: &Value, slides: &mut [Value]) {
    let toks = marks_of(it["partMarks"].as_str().unwrap_or(""));
    if toks.is_empty() {
        return;
    }
    let hymn = it["type"] == "hymn";
    for (pos, s) in slides.iter_mut().enumerate() {
        let k = if hymn {
            s["label"].as_str().map(|l| split_suffix(l).0).and_then(|b| b.parse::<usize>().ok()).filter(|n| *n > 0).map(|n| n - 1)
        } else {
            s["src"].as_u64().map(|x| x as usize)
        }
        .unwrap_or(pos);
        if let Some(t) = toks.get(k).filter(|t| *t != "-" && *t != "_") {
            s["part"] = json!(t);
        }
    }
}

/// 꼬리 번호 떼기: 이름표에 직접 쓴 둘째 장(Chorus-2)과 화면에 다 안 들어가 나눈 장(-1 · -2)이 겹칠 수 있다(Chorus-2-1).
/// "C" → ("C", None) · "C-1" · "C-1-1" → ("C", Some(1)) 그 부분의 첫 장 · "C-2" · "C-2-1" · "C-1-2" → ("C", Some(2)) 이어지는 장
pub fn split_suffix(l: &str) -> (String, Option<u32>) {
    let mut base = l;
    let mut first: Option<bool> = None;
    while let Some((a, b)) = base.rsplit_once('-') {
        if a.is_empty() || b.is_empty() || !b.chars().all(|c| c.is_ascii_digit()) {
            break;
        }
        let Ok(n) = b.parse::<u32>() else { break };
        first = Some(first.unwrap_or(true) && n == 1);
        base = a;
    }
    (base.to_string(), first.map(|f| if f { 1 } else { 2 }))
}

/// 찬양 가사에 [V1] 같은 이름표 줄이 있나 (없으면 슬라이드 이름표 1, 2, … 는 그냥 차례 번호라 보내지 않는다)
fn song_has_labels(c: &Core, p: &Value) -> bool {
    let i = p["cueIndex"].as_i64().unwrap_or(-1);
    if i < 0 || c.cue.as_ref().map(|x| x.id.as_str()) != p["cueId"].as_str() {
        return false;
    }
    let Some(it) = c.cue.as_ref().and_then(|x| x.items.get(i as usize)) else { return false };
    crate::slides::lyrics_chunks(it["lyrics"].as_str().unwrap_or("")).iter().any(|ch| !ch.label.is_empty())
}

/// 지금 LIVE 상태 → 보낼 신호 (곡이 아닌 성경·음악이거나 송출 중인 것이 없으면 None)
pub fn signal(c: &Core) -> Option<Value> {
    let l = c.pres.live.as_ref()?;
    let d = &l.deck;
    let p = &d.passage;
    let ty = p["itemType"].as_str().unwrap_or("");
    if matches!(ty, "bible" | "audio") || d.slides.is_empty() {
        return None;
    }
    let title = p["itemTitle"].as_str().filter(|x| !x.trim().is_empty() && p["cueIndex"].as_i64().unwrap_or(-1) >= 0).or(p["title"].as_str()).unwrap_or("").trim().to_string();
    if title.is_empty() {
        return None;
    }
    let labels_ok = ty == "song" && song_has_labels(c, p);
    let lab = |s: &Value| -> (String, bool) {
        match s["part"].as_str().filter(|x| !x.trim().is_empty()) {
            Some(m) => (m.trim().to_string(), true),
            None if labels_ok => (s["label"].as_str().unwrap_or("").trim().to_string(), false),
            None => (String::new(), false),
        }
    };
    // 부분 차례: 같은 부분이 이어지는 슬라이드(나눈 C-1 · C-2, 부분 표시가 같은 PPT 여러 장)는 한 차례, 같은 후렴을 또 부르면 새 차례
    let (mut parts, mut part_of) = (Vec::<String>::new(), Vec::<usize>::with_capacity(d.slides.len()));
    let mut prev = String::new();
    for (i, s) in d.slides.iter().enumerate() {
        let (l, marked) = lab(s);
        let (base, suf) = split_suffix(&l);
        let new = i == 0 || base != prev || suf == Some(1) || (suf.is_none() && !marked);
        if new {
            parts.push(base.clone());
        }
        part_of.push(parts.len() - 1);
        prev = base;
    }
    let idx = d.index.min(d.slides.len() - 1);
    let (label, _) = lab(&d.slides[idx]);
    Some(json!({
        "title": title, "label": split_suffix(&label).0, "part": part_of[idx], "parts": parts,
        "index": idx, "count": d.slides.len(), "itemType": ty, "visible": l.visible, "cueIndex": p["cueIndex"],
    }))
}

// ---------------- 상태 (설정 화면 표시용) ----------------

static STATUS: Lazy<Mutex<Value>> = Lazy::new(|| Mutex::new(json!({})));

/// {on, sentAt, okAt, title, label, result, error, failing, pending}
pub fn status() -> Value {
    STATUS.lock().clone()
}

fn set_status(f: impl FnOnce(&mut Value)) {
    let mut s = STATUS.lock();
    f(&mut s);
}

// ---------------- 전송 ----------------

struct Slot {
    /// 보낼 것 (가장 최근 하나)
    next: Option<(Cfg, Value)>,
    /// 지금 시험으로 다시 보내라
    stop: bool,
}

struct Link {
    slot: Mutex<Slot>,
    cv: Condvar,
}

static LINK: Lazy<Arc<Link>> = Lazy::new(|| {
    let l = Arc::new(Link { slot: Mutex::new(Slot { next: None, stop: false }), cv: Condvar::new() });
    let l2 = l.clone();
    let _ = std::thread::Builder::new().name("cue-link-send".into()).spawn(move || sender(l2));
    l
});

/// 보낼 신호를 맡긴다 (바로 돌아온다)
pub fn offer(cfg: Cfg, sig: Value) {
    let mut s = LINK.slot.lock();
    s.next = Some((cfg, sig));
    s.stop = false;
    LINK.cv.notify_one();
    set_status(|st| st["pending"] = json!(true));
}

/// 연동을 껐다: 밀린 신호를 버린다
pub fn cancel() {
    let mut s = LINK.slot.lock();
    s.next = None;
    s.stop = true;
    set_status(|st| {
        st["pending"] = json!(false);
        st["failing"] = json!(false);
    });
}

fn agent() -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_millis(1500)))
        .timeout_global(Some(Duration::from_millis(3000)))
        .http_status_as_error(false)
        .user_agent(concat!("WorshipPresenter/", env!("CARGO_PKG_VERSION"), " cue-link"))
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// 한 번 보내기. Ok(응답 JSON) · Err(까닭)
pub fn post(agent: &ureq::Agent, cfg: &Cfg, body: &Value) -> Result<Value, String> {
    let mut req = agent.post(&endpoint(&cfg.url)).header("Content-Type", "application/json");
    if !cfg.token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", cfg.token));
    }
    let mut resp = req.send(body.to_string()).map_err(|e| match e {
        ureq::Error::Timeout(_) => "응답 없음 (시간 초과)".to_string(),
        ureq::Error::HostNotFound => "주소를 찾을 수 없음 (인터넷 연결 확인)".to_string(),
        ureq::Error::ConnectionFailed => "연결 실패 (인터넷 연결 확인)".to_string(),
        e => e.to_string(),
    })?;
    let code = resp.status().as_u16();
    let v: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
    match code {
        200..=299 => Ok(v),
        // 웹판 교회 중계 큐는 까닭을 글로 준다 (끊긴 PC · 보기만 역할 …)
        401 | 403 => Err(v["error"].as_str().map(String::from).unwrap_or_else(|| format!("PIN·토큰이 틀림 (HTTP {code})"))),
        _ => Err(format!("HTTP {code} {}", v["reason"].as_str().unwrap_or(""))),
    }
}

fn sender(l: Arc<Link>) {
    let agent = agent();
    let sid = crate::util::short_id("s");
    let mut seq: u64 = 0;
    let mut fails: u32 = 0;
    loop {
        // 맡긴 것을 기다린다
        let (cfg, sig) = {
            let mut s = l.slot.lock();
            while s.next.is_none() {
                l.cv.wait(&mut s);
            }
            s.next.take().unwrap()
        };
        seq += 1;
        let mut body = sig.clone();
        body["sid"] = json!(sid);
        body["seq"] = json!(seq);
        body["at"] = json!(now_ms());
        body["app"] = json!(concat!("WorshipPresenter ", env!("CARGO_PKG_VERSION")));
        set_status(|st| st["sentAt"] = json!(now_ms()));
        match post(&agent, &cfg, &body) {
            Ok(v) => {
                fails = 0;
                set_status(|st| {
                    st["okAt"] = json!(now_ms());
                    st["title"] = sig["title"].clone();
                    st["label"] = sig["label"].clone();
                    st["result"] = v["result"].clone();
                    st["matched"] = v["match"].clone();
                    st["error"] = json!("");
                    st["failing"] = json!(false);
                });
                let s = l.slot.lock();
                if s.next.is_none() {
                    set_status(|st| st["pending"] = json!(false));
                }
            }
            Err(e) => {
                fails += 1;
                log::warn!(target: "cuelink", "외부 큐로 보내지 못함 ({fails}번째): {e}");
                set_status(|st| {
                    st["error"] = json!(e);
                    st["errorAt"] = json!(now_ms());
                    st["failing"] = json!(true);
                });
                // 그 사이 새 신호가 없으면 이것을 다시 보낸다 (기다리는 동안 새 신호가 오면 바로 깬다)
                let wait = Duration::from_millis((1000u64 << (fails.min(4) - 1)).min(10_000));
                let mut s = l.slot.lock();
                if s.next.is_none() && !s.stop {
                    s.next = Some((cfg, sig));
                    let _ = l.cv.wait_for(&mut s, wait);
                }
            }
        }
    }
}

// ---------------- 감시 ----------------

/// 코어 알림을 지켜보다 LIVE 가 바뀌면 신호를 맡긴다. 프로그램을 켤 때 한 번.
pub fn install(core: &Shared) {
    let core = core.clone();
    let mut rx = core.lock().tx.subscribe();
    let _ = std::thread::Builder::new().name("cue-link-watch".into()).spawn(move || {
        let mut last: Option<(Cfg, Value)> = None;
        let mut on = false;
        check(&core, &mut last, &mut on);
        loop {
            match rx.blocking_recv() {
                Ok(Ev::Live) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => check(&core, &mut last, &mut on),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
}

/// 다시 보내기 (설정 화면 '지금 보내 보기')
pub fn resend(core: &Shared) -> bool {
    let (cfg, sig) = {
        let c = core.lock();
        (cfg_of(c.settings.get()), signal(&c))
    };
    match (cfg, sig) {
        (Some(cfg), Some(sig)) => {
            offer(cfg, sig);
            true
        }
        (Some(cfg), None) => {
            // 송출 중인 곡이 없으면 연결 시험만 (서버는 곡이 없다고 답한다)
            offer(cfg, json!({ "title": "", "label": "", "part": 0, "parts": [], "index": 0, "count": 0, "itemType": "", "probe": true }));
            true
        }
        _ => false,
    }
}

fn check(core: &Shared, last: &mut Option<(Cfg, Value)>, on: &mut bool) {
    // 잠금 안에서는 신호만 만든다 (네트워크 없음)
    let (cfg, sig) = {
        let c = core.lock();
        let cfg = cfg_of(c.settings.get());
        let sig = if cfg.is_some() { signal(&c) } else { None };
        (cfg, sig)
    };
    let Some(cfg) = cfg else {
        if *on {
            *on = false;
            *last = None;
            cancel();
            set_status(|st| st["on"] = json!(false));
        }
        return;
    };
    if !*on {
        *on = true;
        set_status(|st| st["on"] = json!(true));
    }
    let Some(sig) = sig else { return };
    // 같은 곡 · 같은 슬라이드면 다시 보내지 않는다 (숨김·배경 같은 다른 변화)
    let key = |s: &Value| (s["title"].clone(), s["index"].clone(), s["part"].clone(), s["label"].clone(), s["cueIndex"].clone(), s["count"].clone());
    if last.as_ref().is_some_and(|(c, s)| *c == cfg && key(s) == key(&sig)) {
        return;
    }
    *last = Some((cfg.clone(), sig.clone()));
    offer(cfg, sig);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Cue;

    fn core() -> Core {
        let dir = std::env::temp_dir().join(format!("wp-cuelink-{}", crate::util::short_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bible.db"), b"").unwrap();
        Core::open(dir.clone(), dir, None).unwrap()
    }
    fn cue(items: Vec<Value>) -> Cue {
        Cue { id: "A".into(), name: "A".into(), service_date: String::new(), start_time: String::new(), items, memo: String::new(), pinned: false, template: false }
    }
    const LYR: &str = "[V1]\n첫 절 가사\n\n[V2]\n둘째 절 가사\n\n[후렴]\n후렴 가사";

    #[test]
    fn parts_follow_arrangement_and_repeats() {
        let mut c = core();
        c.cue = Some(cue(vec![json!({"type":"song","title":"괴로울 때 주님의 얼굴 보라","lyrics":LYR,"order":"V1 V2 C V1 V2 C C C"})]));
        crate::trigger::send_cue_item(&mut c, 0).unwrap();
        let s = signal(&c).unwrap();
        assert_eq!(s["title"], "괴로울 때 주님의 얼굴 보라");
        assert_eq!(s["label"], "V1");
        assert_eq!(s["parts"], json!(["V1", "V2", "후렴", "V1", "V2", "후렴", "후렴", "후렴"]));
        let mut seen = vec![];
        for _ in 0..7 {
            c.pres.move_by(1, false);
            let s = signal(&c).unwrap();
            seen.push((s["label"].as_str().unwrap().to_string(), s["part"].as_u64().unwrap()));
        }
        assert_eq!(seen.last().unwrap(), &("후렴".to_string(), 7));
        assert_eq!(seen[4], ("후렴".to_string(), 5));
    }

    #[test]
    fn unlabeled_song_sends_no_label_and_marks_apply() {
        let mut c = core();
        c.cue = Some(cue(vec![
            json!({"type":"song","title":"가사만","lyrics":"하나\n\n둘"}),
            json!({"type":"text","title":"공지 가사","body":"가\n---\n나\n---\n다","partMarks":"V1 C -"}),
        ]));
        crate::trigger::send_cue_item(&mut c, 0).unwrap();
        let s = signal(&c).unwrap();
        assert_eq!(s["label"], "");
        assert_eq!(s["parts"], json!(["", ""]));
        crate::trigger::send_cue_item(&mut c, 1).unwrap();
        let s = signal(&c).unwrap();
        assert_eq!(s["label"], "V1");
        assert_eq!(s["parts"], json!(["V1", "C", ""]));
    }

    #[test]
    fn hymn_marks_use_original_slide_number() {
        let mut v = vec![json!({"label":"3"}), json!({"label":"1"}), json!({"label":"2-1"}), json!({"label":"2-2"})];
        apply_marks(&json!({"type":"hymn","partMarks":"V1, C V2"}), &mut v);
        assert_eq!(v[0]["part"], "V2");
        assert_eq!(v[1]["part"], "V1");
        assert_eq!(v[2]["part"], "C");
        assert_eq!(v[3]["part"], "C");
    }

    /// 가사 작업자 규칙: 한 부분이 여러 장이면 [Chorus] [Chorus-2] 처럼 이름표를 따로 단다. 반복은 부를 순서에서 펼침
    #[test]
    fn explicit_second_pages_and_suffixes() {
        assert_eq!(split_suffix("Chorus"), ("Chorus".into(), None));
        assert_eq!(split_suffix("Chorus-2"), ("Chorus".into(), Some(2)));
        assert_eq!(split_suffix("Chorus-2-1"), ("Chorus".into(), Some(2)));
        assert_eq!(split_suffix("Chorus-1"), ("Chorus".into(), Some(1)));
        assert_eq!(split_suffix("V1-1-1"), ("V1".into(), Some(1)));
        let mut c = core();
        let lyr = "[V1]\n가\n\n[Chorus]\n후렴 첫 장\n\n[Chorus-2]\n후렴 둘째 장\n\n[Tag]\n끝 구절";
        c.cue = Some(cue(vec![json!({"type":"song","title":"열려라 에바다","lyrics":lyr,"order":"V1 Chorus Chorus-2 Chorus Chorus-2 Tag"})]));
        crate::trigger::send_cue_item(&mut c, 0).unwrap();
        let s = signal(&c).unwrap();
        assert_eq!(s["parts"], json!(["V1", "Chorus", "Chorus", "Tag"]));
        c.pres.move_by(2, false);
        let s = signal(&c).unwrap();
        assert_eq!((s["label"].as_str().unwrap(), s["part"].as_u64().unwrap()), ("Chorus", 1));
    }

    #[test]
    fn cfg_and_endpoint() {
        assert!(cfg_of(&json!({"cueLink":{"enabled":false,"url":"https://a.example"}})).is_none());
        assert!(cfg_of(&json!({"cueLink":{"enabled":true,"url":"ftp://x"}})).is_none());
        let c = cfg_of(&json!({"cueLink":{"enabled":true,"url":" https://nyc.example.dev/ ","token":"1234"}})).unwrap();
        assert_eq!(endpoint(&c.url), "https://nyc.example.dev/api/follow");
        assert_eq!(endpoint("https://x.dev/api/follow"), "https://x.dev/api/follow");
    }

    /// 네트워크가 막혀(응답하지 않는 서버) 있어도 송출·넘김은 느려지지 않는다
    #[test]
    fn blackholed_server_does_not_slow_live() {
        use std::net::TcpListener;
        // 받기만 하고 답하지 않는 서버 (요청이 시간 제한까지 매달림)
        let ln = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = ln.local_addr().unwrap().port();
        let hold = std::thread::spawn(move || {
            let mut keep = vec![];
            ln.set_nonblocking(true).unwrap();
            let t0 = std::time::Instant::now();
            while t0.elapsed() < Duration::from_secs(8) {
                if let Ok((s, _)) = ln.accept() { keep.push(s); }
                std::thread::sleep(Duration::from_millis(5));
            }
            keep.len()
        });
        let mut c = core();
        c.settings.update(|d| d["cueLink"] = json!({"enabled": true, "url": format!("http://127.0.0.1:{port}"), "token": "x"}));
        let lyr: String = (1..=30).map(|k| format!("[V{k}]\n가사 {k}")).collect::<Vec<_>>().join("\n\n");
        c.cue = Some(cue(vec![json!({"type":"song","title":"막힌 길 시험","lyrics":lyr})]));
        let shared: Shared = Arc::new(crate::lockcheck::Mutex::new(c));
        install(&shared);
        crate::trigger::send_cue_item(&mut shared.lock(), 0).unwrap();
        let mut worst = Duration::ZERO;
        for _ in 0..29 {
            let t = std::time::Instant::now();
            shared.lock().step(1);
            worst = worst.max(t.elapsed());
            std::thread::sleep(Duration::from_millis(40));
        }
        assert_eq!(shared.lock().pres.live.as_ref().unwrap().deck.index, 29);
        assert!(worst < Duration::from_millis(50), "넘김이 느려짐: {worst:?}");
        assert!(status()["pending"].as_bool().unwrap_or(false) || status()["failing"].as_bool().unwrap_or(false));
        drop(hold);
    }

    /// 외부 큐 연동을 끈 상태에서도 송출·넘김 지연이 없고 서버로 요청을 보내지 않는다
    #[test]
    fn disabled_cuelink_does_not_slow_live_or_send() {
        use std::net::TcpListener;
        let ln = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = ln.local_addr().unwrap().port();
        ln.set_nonblocking(true).unwrap();
        let mut c = core();
        c.settings.update(|d| d["cueLink"] = json!({"enabled": false, "url": format!("http://127.0.0.1:{port}"), "token": "x"}));
        let lyr: String = (1..=30).map(|k| format!("[V{k}]\n가사 {k}")).collect::<Vec<_>>().join("\n\n");
        c.cue = Some(cue(vec![json!({"type":"song","title":"연동 끔 시험","lyrics":lyr})]));
        let shared: Shared = Arc::new(crate::lockcheck::Mutex::new(c));
        install(&shared);
        crate::trigger::send_cue_item(&mut shared.lock(), 0).unwrap();
        let mut worst = Duration::ZERO;
        for _ in 0..29 {
            let t = std::time::Instant::now();
            shared.lock().step(1);
            worst = worst.max(t.elapsed());
        }
        assert_eq!(shared.lock().pres.live.as_ref().unwrap().deck.index, 29);
        assert!(worst < Duration::from_millis(50), "연동 끔 상태에서 넘김이 느려짐: {worst:?}");
        std::thread::sleep(Duration::from_millis(100));
        assert!(ln.accept().is_err(), "연동을 껐는데 서버로 요청이 갔습니다");
    }
}
