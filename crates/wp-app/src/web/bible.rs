//! [웹판] 교회 클라우드의 성경 번역본을 메모리 SQLite 에 넣는다 — 그러면 설치판 코어의 장절 · 낱말 검색이 그대로 돈다.
//! 책마다 `/api/v1/control/bible/book` 으로 받고(번역본 하나 = 66번, 브라우저가 몇 개씩 함께 받음), 받은 것은 IndexedDB 에 둔다.
//! 번역본이 다시 들어오면(importedAt · 절 수가 바뀜) 그때만 다시 받는다 (D1 행 읽기 아끼기).
//! 화면은 먼저 뜨고, 성경은 뒤에서 받는다 (받는 동안 검색 결과가 비어 있음 → 알림).
use eframe::wasm_bindgen::{prelude::*, JsCast as _};
use serde_json::{json, Value};
use wp_core::core::{Ev, Shared};
use wp_core::importer::{Data, Row};

/// index.html 의 window.wpIdb.get/put (Promise)
async fn idb(op: &str, key: &str, val: Option<&str>) -> Option<String> {
    let w = web_sys::window()?;
    let o = js_sys::Reflect::get(&w, &JsValue::from_str("wpIdb")).ok()?;
    let f: js_sys::Function = js_sys::Reflect::get(&o, &JsValue::from_str(op)).ok()?.dyn_into().ok()?;
    let p = match val {
        Some(v) => f.call2(&o, &JsValue::from_str(key), &JsValue::from_str(v)).ok()?,
        None => f.call1(&o, &JsValue::from_str(key)).ok()?,
    };
    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(p)).await.ok()?.as_string()
}

fn rows(v: &Value) -> Vec<Row> {
    v.as_array().into_iter().flatten().filter_map(|r| Some(Row { book: r[0].as_i64()?, chapter: r[1].as_i64()?, verse: r[2].as_i64()?, text: r[3].as_str()?.to_string() })).collect()
}

/// 받은 · 보관한 책 목록 → (절, 소제목)
fn split(books: &[Value]) -> (Vec<Row>, Vec<Row>) {
    let (mut verses, mut headings) = (vec![], vec![]);
    for b in books {
        verses.extend(rows(&b[1]));
        headings.extend(rows(&b[2]));
    }
    (verses, headings)
}

/// 66권을 받는다 → [[책, [[장,절,글]…], [[장,절,글]…]] …]
async fn fetch_books(version: &str) -> Result<Vec<Value>, String> {
    let w = web_sys::window().ok_or("창 없음")?;
    // 모두 먼저 시작해 두면 브라우저가 몇 개씩 함께 받는다
    let started: Vec<(i64, js_sys::Promise)> = (1..=66).map(|b| (b, w.fetch_with_str(&format!("/api/v1/control/bible/book?version={}&book={b}", js_sys::encode_uri_component(version))))).collect();
    let mut out = vec![];
    for (b, p) in started {
        let res: web_sys::Response = wasm_bindgen_futures::JsFuture::from(p).await.map_err(|_| "성경을 받지 못했습니다 (인터넷 연결)".to_string())?.dyn_into().map_err(|_| "응답 오류")?;
        if res.status() == 404 {
            continue;
        }
        let t = wasm_bindgen_futures::JsFuture::from(res.text().map_err(|_| "응답 오류")?).await.ok().and_then(|v| v.as_string()).unwrap_or_default();
        let j: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
        if !res.ok() {
            return Err(j["error"].as_str().unwrap_or("성경을 받지 못했습니다").to_string());
        }
        // 200 인데 본문을 끝까지 읽지 못했거나 JSON 이 깨졌으면 그 책만 빼고 넘어가지 않는다 (빠진 책이 새 판으로 보관되던 곳 — 2026-11-30 점검 01r-F2)
        if !j.is_object() {
            return Err(format!("{b}권 본문을 읽지 못했습니다"));
        }
        let vs: Vec<Value> = j["verses"].as_array().into_iter().flatten().map(|r| json!([b, r[0], r[1], r[2]])).collect();
        if vs.is_empty() {
            continue;
        }
        let hs: Vec<Value> = j["headings"].as_array().into_iter().flatten().map(|r| json!([b, r[0], r[1], r[2]])).collect();
        out.push(json!([b, vs, hs]));
    }
    Ok(out)
}

pub fn start(core: Shared) {
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = load(&core).await {
            core.lock().notify(format!("성경을 받지 못했습니다: {e}"), "error");
        }
    });
}

async fn load(core: &Shared) -> Result<(), String> {
    let church = super::cloud::church();
    let (st, v) = super::cloud::api("GET", "/api/v1/bible/versions", None, &[]).await;
    // 6단계: 인터넷이 끊겼으면 이 브라우저에 보관한 번역본 목록 · 본문으로 (받은 적이 있을 때)
    let list_key = format!("bible:{church}:versions");
    let versions = if st == 200 {
        let list = v["versions"].as_array().cloned().unwrap_or_default();
        let _ = idb("put", &list_key, Some(&Value::Array(list.clone()).to_string())).await;
        list
    } else {
        match idb("get", &list_key, None).await.and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_array().cloned()) {
            Some(list) if st == 0 || st >= 500 => list,
            _ => return Err(v["error"].as_str().unwrap_or("번역본 목록").to_string()),
        }
    };
    let offline = st != 200;
    if versions.is_empty() {
        core.lock().notify("교회 클라우드에 성경 번역본이 없습니다. 주인이 번역본을 넣어야 성경 검색이 됩니다 (cloud/scripts/bible-import.mjs).", "info");
        return Ok(());
    }
    // 2026-11-30 점검 (V7 · 01r-F1 · F3): 한 번역본이 실패해도 그 번역본만 건너뛰고, 새 판을 쓸 수 없으면 이 PC 에 보관한 옛 판으로 연다.
    // 빈 본 · 받지 못한 본으로 보관본을 덮지 않는다 (예전에는 넣기가 끊긴 번역본(verses 0)을 열면 정상 보관본이 빈 본으로 덮였다).
    let (mut stale, mut skipped): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for ver in versions {
        let id = ver["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let name = ver["name"].as_str().unwrap_or(&id).to_string();
        let stamp = format!("{}:{}", ver["importedAt"], ver["verses"]);
        let key = format!("bible:{church}:{id}");
        let cached: Option<Value> = idb("get", &key, None).await.and_then(|s| serde_json::from_str(&s).ok());
        // 쓸 만한 보관본 = 절이 하나라도 있는 것 (이미 빈 본으로 덮인 것은 적중으로 치지 않음)
        let (same, old) = match cached {
            Some(c) => {
                let d = split(c["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]));
                match (c["stamp"].as_str() == Some(stamp.as_str()), d.0.is_empty()) {
                    (_, true) => (None, None),
                    (true, false) => (Some(d), None),
                    (false, false) => (None, Some(d)),
                }
            }
            None => (None, None),
        };
        let mut why = String::new();
        let fresh = if same.is_some() {
            same
        } else if offline {
            why = "인터넷 연결 끊김".into();
            None
        } else if ver["verses"].as_i64() == Some(0) {
            why = "클라우드의 번역본이 비어 있음 — 넣는 중이거나 넣기 실패".into();
            None
        } else {
            core.lock().notify(format!("성경 '{name}' 받는 중…"), "info");
            match fetch_books(&id).await {
                Ok(b) => {
                    let d = split(&b);
                    if d.0.is_empty() {
                        why = "받은 절이 없음".into();
                        None
                    } else {
                        let _ = idb("put", &key, Some(&json!({ "stamp": stamp, "books": b }).to_string())).await;
                        Some(d)
                    }
                }
                Err(e) => {
                    why = e;
                    None
                }
            }
        };
        let (verses, headings) = match (fresh, old) {
            (Some(d), _) => d,
            (None, Some(d)) => {
                stale.push(format!("'{name}' ({why})"));
                d
            }
            (None, None) => {
                if !why.is_empty() {
                    skipped.push(format!("'{name}' ({why})"));
                }
                continue; // 끊긴 동안 보관하지 않은 번역본 · 받지 못한 번역본은 건너뜀 (빈 번역본을 만들지 않음)
            }
        };
        let note = ver["licenseNote"].as_str().unwrap_or("").to_string();
        let meta = json!({ "id": id, "name": ver["name"], "language": ver["language"], "copyright": note, "license": note, "source": "교회 클라우드" });
        let n = verses.len();
        let mut c = core.lock();
        if let Err(e) = wp_core::importer::replace_version(&c.store.db, &meta, &Data { verses, headings, notes: vec![] }) {
            skipped.push(format!("'{name}' ({e})"));
            continue;
        }
        let _ = c.store.reload_structure();
        if c.version_id().is_empty() || c.store.list_versions().iter().all(|x| x.id != c.version_id()) {
            c.set_version(&id);
        }
        // 교회 기본 번역본 (서버가 맨 앞에 default:true 로 준다): 이 브라우저에서 한 번 따른다 — 예전에 처음 받은 번역본(이름 순서로 NIV 등)이
        // 현재가 된 브라우저도 바로잡는다. 그 뒤 사람이 바꾼 것은 그대로 (기본이 바뀌면 다시 한 번)
        if ver["default"] == true && c.settings.get()["bibleDefaultSeen"].as_str() != Some(id.as_str()) {
            c.set_version(&id);
            let seen = id.clone();
            c.settings.update(|d| d["bibleDefaultSeen"] = json!(seen));
        }
        log::info!("성경 {id}: {n}절");
        c.emit(Ev::Ui);
    }
    // 끝에 한 번 (다음 번역본의 '받는 중…' 이 덮지 않게)
    if !stale.is_empty() || !skipped.is_empty() {
        let mut m = vec![];
        if !stale.is_empty() {
            m.push(format!("이 PC 에 보관한 옛 판으로 엶: {}", stale.join(", ")));
        }
        if !skipped.is_empty() {
            m.push(format!("성경을 열지 못함: {}", skipped.join(", ")));
        }
        let mut c = core.lock();
        c.notify(m.join(" · "), if skipped.is_empty() { "info" } else { "error" });
        c.emit(Ev::Ui);
    }
    Ok(())
}
