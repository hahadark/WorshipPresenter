//! [웹판] 사용 기록을 교회 클라우드에 — '예배 후 정리'(recap_ui)가 웹에서도 그날 송출 기록을 보게.
//!
//! - 웹 조작 화면의 DB 는 메모리라 페이지를 다시 열면 기록이 사라진다. 그래서 송출 주체로 송출한 기록(usage::record)을
//!   하루 · 이 브라우저 하나에 문서 하나(kind 'usage', id '<날짜>~<기기>', wp_core::usage::day_doc)로 30초마다 올린다.
//! - 설치판도 클라우드 동기화가 켜져 있으면 같은 모양으로 올린다(cloudsync push_usage) → 설치판이 송출한 날도 웹에서 정리할 수 있다.
//! - 읽기: `fetch_day(날짜)` 가 그날 문서를 모두 모아 Row 로. docs/web/recap-web.md
use eframe::wasm_bindgen::{prelude::*, JsCast as _};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use wp_core::core::Shared;
use wp_core::usage::Row;

#[derive(Default)]
struct St {
    sent_max: i64,
    rev: HashMap<String, i64>,
    busy: bool,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

/// 이 브라우저의 이름 (localStorage 'wp:device', 처음에 무작위)
pub fn device() -> String {
    let st = web_sys::window().and_then(|w| w.local_storage().ok().flatten());
    if let Some(v) = st.as_ref().and_then(|s| s.get_item("wp:device").ok().flatten()).filter(|v| !v.is_empty()) {
        return v;
    }
    let v = format!("w{}", wp_core::util::to36((js_sys::Math::random() * 1e15) as u64));
    if let Some(s) = st {
        let _ = s.set_item("wp:device", &v);
    }
    v
}

fn doc_path(id: &str) -> String {
    format!("/api/v1/documents/usage/{}", String::from(js_sys::encode_uri_component(id)))
}

/// 30초마다: 새 기록이 있으면 그날 문서를 올린다 (로그인했을 때만 부름)
pub fn start(core: Shared) {
    let tick = Closure::<dyn FnMut()>::new(move || wasm_bindgen_futures::spawn_local(push(core.clone())));
    if let Some(w) = web_sys::window() {
        let _ = w.set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 30_000);
    }
    tick.forget();
}

/// 지금 올리기 (점검 · 창을 열 때)
pub async fn push(core: Shared) {
    if ST.with(|s| std::mem::replace(&mut s.borrow_mut().busy, true)) {
        return;
    }
    let dev = device();
    let (max, docs) = {
        let c = core.lock();
        let db = &c.store.db;
        let max = wp_core::usage::max_id(db);
        let after = ST.with(|s| s.borrow().sent_max);
        if max <= after {
            (max, vec![])
        } else {
            let docs: Vec<(String, Value)> = wp_core::usage::days_after(db, after).iter().filter_map(|d| wp_core::usage::day_doc(db, d, &dev, "web").map(|p| (wp_core::usage::day_doc_id(d, &dev), p))).collect();
            (max, docs)
        }
    };
    let mut ok = true;
    for (id, p) in docs {
        // 판을 모르면(처음 · 다시 연 페이지) 한 번 물어본다
        let mut rev = ST.with(|s| s.borrow().rev.get(&id).copied());
        if rev.is_none() {
            let (st, v) = super::cloud::api("GET", &doc_path(&id), None, &[]).await;
            if st == 200 {
                rev = v["revision"].as_i64();
            }
        }
        let mid = format!("u{}{}", wp_core::util::to36(js_sys::Date::now() as u64), wp_core::util::to36((js_sys::Math::random() * 1e9) as u64));
        let rv = rev.map(|r| r.to_string()).unwrap_or_default();
        let mut h: Vec<(&str, &str)> = vec![("x-mutation-id", &mid)];
        if rev.is_some() {
            h.push(("if-match", &rv));
        }
        let (st, v) = super::cloud::api("PUT", &doc_path(&id), Some(&p), &h).await;
        if st == 200 || st == 201 {
            ST.with(|s| s.borrow_mut().rev.insert(id.clone(), v["revision"].as_i64().unwrap_or(0)));
        } else {
            ok = false;
            if let Some(r) = v["current"]["revision"].as_i64() {
                ST.with(|s| s.borrow_mut().rev.insert(id.clone(), r)); // 다음에 그 판으로 다시
            }
            log::warn!("사용 기록을 올리지 못함 ({st}): {}", v["error"].as_str().unwrap_or(""));
        }
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        if ok {
            s.sent_max = max;
        }
        s.busy = false;
    });
}

/// 그날 클라우드 사용 기록 (이 교회 모든 기기)
pub async fn fetch_day(day: &str) -> Result<Vec<Row>, String> {
    let prefix = format!("{day}~");
    let mut docs: Vec<Value> = vec![];
    let mut cursor = String::new();
    for _ in 0..50 {
        let c = if cursor.is_empty() { String::new() } else { format!("&cursor={}", String::from(js_sys::encode_uri_component(&cursor))) };
        let (st, v) = super::cloud::api("GET", &format!("/api/v1/documents?kind=usage&include=payload&limit=200{c}"), None, &[]).await;
        if st != 200 {
            return Err(v["error"].as_str().unwrap_or("사용 기록을 받지 못했습니다.").to_string());
        }
        for d in v["documents"].as_array().into_iter().flatten() {
            if d["id"].as_str().is_some_and(|i| i.starts_with(&prefix)) && !d["deleted"].as_bool().unwrap_or(false) {
                docs.push(d["payload"].clone());
            }
        }
        match v["next"].as_str() {
            Some(n) if !n.is_empty() => cursor = n.to_string(),
            _ => break,
        }
    }
    Ok(wp_core::usage::rows_of_docs(docs.iter()))
}

/// 점검용 (?debug): 상태
pub fn debug() -> Value {
    ST.with(|s| {
        let s = s.borrow();
        json!({ "device": device(), "sentMax": s.sent_max, "docs": s.rev.len() })
    })
}
