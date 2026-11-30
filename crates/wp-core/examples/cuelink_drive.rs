//! 외부 큐 연동 시험 구동기 (창 없음): 임시 자료 폴더로 설치판 코어를 열고, 표준 입력 명령대로 송출·넘김을 한다.
//! 바깥 큐 저장소의 tools/e2e-follow.mjs 가 WP_CUELINK_DRIVER 로 부른다.
//!
//! cargo run -p wp-core --example cuelink_drive -- --url http://127.0.0.1:8787 --token <토큰>
//! 명령(줄마다): hello · send <순서 번호> · step <+1|-1> · status · blackhole(응답 없는 주소로 바꿈) · quit
//! 대답(줄마다 JSON): {"ok":true,"ms":<걸린 밀리초>,"live":{title,index,count,label},"status":{…}}

use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::Arc;
use wp_core::core::{Core, Shared};
use wp_core::db::Cue;

fn arg(k: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned())
}

fn main() {
    let url = arg("--url").unwrap_or_else(|| "http://127.0.0.1:8787".into());
    let token = arg("--token").unwrap_or_default();
    let dir = std::env::temp_dir().join(format!("wp-cuelink-drive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 빈 DB: 사용자의 실제 1.x 자료를 복사해 오지 않게
    std::fs::write(dir.join("bible.db"), b"").unwrap();
    let mut c = Core::open(dir.clone(), dir.clone(), None).expect("코어 열기");
    c.settings.update(|d| d["cueLink"] = json!({ "enabled": true, "url": url, "token": token }));
    // 신년성회 첫째 날 저녁집회 곡으로 (찬양 가사 작업자 규칙: [V1] [V2] [후렴] 이름표 + 부를 순서)
    let items = vec![
        json!({ "type": "song", "title": "괴로울 때 주님의 얼굴 보라",
            "lyrics": "[V1]\n괴로울 때 주님의 얼굴 보라\n\n[V2]\n외로울 때 주님의 얼굴 보라\n\n[후렴]\n주님의 얼굴 보라",
            "order": "V1 V2 C V1 V2 C C C C C" }),
        json!({ "type": "song", "title": "열려라 에바다",
            "lyrics": "[V1]\n첫 절\n\n[후렴]\n열려라 에바다\n\n[간주]\n(간주)\n\n[V2]\n둘째 절\n\n[태그]\n나의 눈을 뜨게",
            "order": "V1 C 간주 V2 C C C C V2 C C C 태그" }),
        // PPT 처럼 슬라이드마다 부분 표시를 단 순서 (공지 글 '---' = 슬라이드)
        json!({ "type": "text", "title": "길을 찾는 너를 위해", "body": "가사 1\n---\n후렴 가사\n---\n가사 2\n---\n후렴 가사", "partMarks": "V C V C" }),
    ];
    c.cue = Some(Cue { id: "e2e".into(), name: "외부 큐 시험".into(), service_date: String::new(), start_time: String::new(), items, memo: String::new(), pinned: false, template: false });
    let core: Shared = Arc::new(wp_core::lockcheck::Mutex::new(c));
    wp_core::cuelink::install(&core);

    let live = |c: &Core| -> Value {
        match c.pres.live.as_ref() {
            Some(l) => json!({ "title": l.deck.passage["itemTitle"], "index": l.deck.index, "count": l.deck.slides.len(), "label": l.deck.slides.get(l.deck.index).map(|s| s["label"].clone()) }),
            None => Value::Null,
        }
    };
    let mut hole: Option<std::net::TcpListener> = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let mut w = line.split_whitespace();
        let cmd = w.next().unwrap_or("");
        let n: i64 = w.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let t = std::time::Instant::now();
        let mut out = json!({ "ok": true });
        match cmd {
            "send" => {
                let r = wp_core::trigger::send_cue_item(&mut core.lock(), n);
                if let Err(e) = r { out = json!({ "ok": false, "error": e }); }
            }
            "step" => core.lock().step(if n < 0 { -1 } else { 1 }),
            "blackhole" => {
                // 연결은 받지만 답하지 않는 서버 → 보내기는 시간 제한까지 매달린다
                let ln = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                let u = format!("http://127.0.0.1:{}", ln.local_addr().unwrap().port());
                hole = Some(ln);
                core.lock().settings.update(|d| d["cueLink"]["url"] = json!(u));
                out["url"] = json!(u);
            }
            "status" | "hello" => {}
            "quit" => break,
            _ => out = json!({ "ok": false, "error": "모르는 명령" }),
        }
        out["ms"] = json!(t.elapsed().as_millis() as u64);
        {
            let c = core.lock();
            out["live"] = live(&c);
        }
        out["status"] = wp_core::cuelink::status();
        println!("{out}");
    }
    drop(hole);
    let _ = std::fs::remove_dir_all(&dir);
}
