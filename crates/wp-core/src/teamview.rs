//! 예배 섬김이용 보기 전용 화면의 자료: 사회석 진행표(/outputs/mc).
//! 무대 화면과 같은 SSE(/events?client=…)로 보내고, 다른 기기는 내부망 출력(lan.rs)의 열쇠 주소로 연다. 조작은 할 수 없다.

use crate::core::Core;
use crate::db::Cue;
use serde_json::{json, Value};

/// 이 모듈이 자료를 만드는 화면 이름
pub fn is_view(client: &str) -> bool {
    client == "mc"
}

pub fn payload(core: &Core, client: &str) -> Value {
    let _ = client;
    mc(core)
}

/// 화면에 보이는 것이 바뀌었는지 견주는 글 (타이머의 '지금 시각' 은 뺀다)
pub fn fingerprint(core: &Core, client: &str) -> String {
    let mut v = payload(core, client);
    if let Some(t) = v["timer"].as_object_mut() {
        t.remove("now");
        t.remove("remaining");
    }
    v.to_string()
}

/// 지금 보일 큐시트: 송출 중인 순서의 큐시트(열어 둔 것과 다를 수 있다), 아니면 열어 둔 것.
/// 두 번째 값은 그 큐시트에서 송출 중인 순서 번호
pub(crate) fn live_cue(core: &Core, passage: &Value) -> (Option<Cue>, Option<usize>) {
    let id = passage["cueId"].as_str().unwrap_or("");
    let index = passage["cueIndex"].as_i64().filter(|i| *i >= 0).map(|i| i as usize);
    if !id.is_empty() && index.is_some() {
        let cue = match &core.cue {
            Some(c) if c.id == id => Some(c.clone()),
            _ => core.store.get_cue(id),
        };
        if cue.is_some() {
            return (cue, index);
        }
    }
    (core.cue.clone(), None)
}

/// 다음에 올 순서 (음악 순서는 화면이 아니므로 건너뛴다 — 리모컨과 같은 규칙)
pub(crate) fn next_index(cue: &Cue, current: Option<usize>) -> Option<usize> {
    let from = current.map(|i| i + 1).unwrap_or(0);
    (from..cue.items.len()).find(|i| cue.items[*i]["type"] != "audio")
}

pub(crate) fn lang(core: &Core) -> &'static str {
    if core.settings.get()["uiLang"] == "en" { "en" } else { "ko" }
}

fn mc(core: &Core) -> Value {
    let live = core.pres.live_state();
    let p = &live["passage"];
    let (cue, current) = live_cue(core, p);
    let items: Vec<Value> = cue
        .as_ref()
        .map(|c| {
            let times = crate::cues::planned_times(&c.start_time, &c.items);
            c.items.iter().zip(times).map(|(it, time)| json!({ "title": it["title"], "type": it["type"], "time": time, "note": it["note"].as_str().unwrap_or("") })).collect()
        })
        .unwrap_or_default();
    let title = p["itemTitle"].as_str().filter(|x| current.is_some() && !x.is_empty()).or(p["title"].as_str()).unwrap_or("");
    json!({
        "lang": lang(core),
        "cueName": cue.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
        "items": items,
        "current": current,
        "next": cue.as_ref().and_then(|c| next_index(c, current)),
        "hasLive": live["hasLive"], "visible": live["visible"], "title": title, "index": live["index"], "count": live["count"],
        "message": core.b.stage.message, "timer": core.b.stage.timer_json(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mc_follows_the_live_cue_even_when_another_is_open() {
        let dir = std::env::temp_dir().join(format!("wp-team-{}-{}", std::process::id(), crate::util::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bible.db"), b"").unwrap();
        let mut c = Core::open(dir.clone(), dir.clone(), None).unwrap();
        c.new_cue("주일").unwrap();
        c.cue.as_mut().unwrap().start_time = "11:00".into();
        for (ty, t, d) in [("title", "부름", 3), ("audio", "반주", 2), ("title", "설교", 20)] {
            let mut it = crate::core::new_item(ty, t);
            it["duration"] = json!(d);
            c.add_item(it, None);
        }
        let v = payload(&c, "mc");
        assert_eq!((v["current"].clone(), v["next"].clone()), (Value::Null, json!(0)));
        assert!(c.send_item(0));
        c.new_cue("수요").unwrap();
        c.stage_message("광고를 먼저 해 주세요");
        let v = payload(&c, "mc");
        assert_eq!(v["cueName"], "주일");
        assert_eq!((v["current"].clone(), v["next"].clone()), (json!(0), json!(2)));
        assert_eq!(v["items"][2]["time"], "11:05");
        assert_eq!(v["message"], "광고를 먼저 해 주세요");
        drop(c);
        let _ = std::fs::remove_dir_all(dir);
    }
}
