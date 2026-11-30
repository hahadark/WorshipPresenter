//! 외부 큐 연동 점검 (창 없음, 네트워크 없음): 큐시트 파일({worshipcue, cues:[…]} 또는 {items:[…]})의 순서마다
//! 슬라이드를 처음부터 끝까지 넘기며 설치판이 보낼 신호를 한 줄씩 JSON 으로 찍는다.
//! 바깥 큐 저장소의 tools/check-cues.mjs 가 이것을 큐 페이지 규칙(worker/follow.js)에 넣어 본다.
//!
//! cargo run -p wp-core --example cuelink_dump -- <큐시트.json>
//! 한 줄: {"cue": 큐시트 차례, "name", "item": 순서 차례, "type", "title", "k": 슬라이드 차례, "sig": 신호 | null}

use serde_json::{json, Value};
use wp_core::core::Core;
use wp_core::db::Cue;

fn main() {
    let path = std::env::args().nth(1).expect("큐시트 파일");
    let v: Value = serde_json::from_str(std::fs::read_to_string(&path).expect("읽기").trim_start_matches('\u{feff}')).expect("JSON");
    let cues: Vec<Value> = match v["cues"].as_array() {
        Some(a) => a.clone(),
        None => vec![v.clone()],
    };
    let dir = std::env::temp_dir().join(format!("wp-cuelink-dump-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bible.db"), b"").unwrap(); // 사용자의 실제 1.x 자료를 복사해 오지 않게
    let mut c = Core::open(dir.clone(), dir.clone(), None).expect("코어 열기");
    for (ci, cue) in cues.iter().enumerate() {
        let items = cue["items"].as_array().cloned().unwrap_or_default();
        let name = cue["name"].as_str().unwrap_or("").to_string();
        c.cue = Some(Cue { id: format!("c{ci}"), name: name.clone(), service_date: String::new(), start_time: String::new(), items: items.clone(), memo: String::new(), pinned: false, template: false });
        for (i, it) in items.iter().enumerate() {
            let base = json!({ "cue": ci, "name": name, "item": i, "type": it["type"], "title": it["title"] });
            if let Err(e) = wp_core::trigger::send_cue_item(&mut c, i as i64) {
                let mut o = base.clone();
                o["error"] = json!(e);
                println!("{o}");
                continue;
            }
            let n = c.pres.live.as_ref().map(|l| l.deck.slides.len()).unwrap_or(0);
            for k in 0..n {
                c.pres.goto(k);
                let mut o = base.clone();
                o["k"] = json!(k);
                o["sig"] = wp_core::cuelink::signal(&c).unwrap_or(Value::Null);
                println!("{o}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
