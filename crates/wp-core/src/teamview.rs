//! 예배 섬김이용 보기 전용 화면의 자료: 사회석 진행표(/outputs/mc) · 찬양팀 패드(/outputs/pad).
//! 무대 화면과 같은 SSE(/events?client=…)로 보내고, 다른 기기는 내부망 출력(lan.rs)의 열쇠 주소로 연다. 조작은 할 수 없다.

use crate::core::Core;
use crate::db::Cue;
use serde_json::{json, Value};

/// 이 모듈이 자료를 만드는 화면 이름
pub fn is_view(client: &str) -> bool {
    matches!(client, "mc" | "pad")
}

pub fn payload(core: &Core, client: &str) -> Value {
    if client == "pad" { pad(core) } else { mc(core) }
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

/// 악보를 보일 순서인가: 찬양 · 찬송가 · 악보 그림 · 악보를 붙인 순서
fn is_song(it: &Value) -> bool {
    matches!(it["type"].as_str(), Some("song" | "hymn")) || it["score"] == true || !sheets_of(it).is_empty()
}

fn sheets_of(it: &Value) -> Vec<String> {
    it["sheets"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// 곡의 Key (순서에 적은 것 → 찬양 라이브러리)
fn key_of(core: &Core, it: &Value) -> String {
    let own = it["key"].as_str().unwrap_or("").trim().to_string();
    if !own.is_empty() {
        return own;
    }
    it["songId"].as_str().filter(|x| !x.is_empty()).and_then(|id| crate::songs::get_song(&core.store.db, id)).and_then(|s| s["key"].as_str().map(String::from)).unwrap_or_default()
}

/// 새찬송가 몇 장인지: 찬송가 PPT 의 번호, 베들레헴에서 넣은 찬양의 '새찬송가 N장'
fn hymn_number(it: &Value) -> Option<(String, i64)> {
    if it["type"] == "hymn" {
        let n = it["number"].as_i64().or_else(|| it["number"].as_str().and_then(|x| x.trim().parse().ok()))?;
        return (n > 0).then(|| ("새찬송가".to_string(), n));
    }
    let c = it["credit"].as_str()?.strip_suffix('장')?;
    let (book, n) = c.rsplit_once(' ')?;
    Some((book.to_string(), n.parse().ok()?))
}

fn score_url(book: &str, n: i64) -> String {
    let enc: String = book.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("/hymnal/score/{enc}/{n}.png")
}

fn slide_lines(sl: &Value) -> String {
    sl["parts"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
}

fn pad(core: &Core) -> Value {
    let live = core.pres.live_state();
    let p = &live["passage"];
    let (cue, current) = live_cue(core, p);
    let item = current.and_then(|i| cue.as_ref().and_then(|c| c.items.get(i)));
    let has = live["hasLive"] == true;
    let deck = core.pres.live.as_ref().map(|l| &l.deck);
    let (index, count) = (live["index"].as_u64().unwrap_or(0) as usize, live["count"].as_u64().unwrap_or(0) as usize);
    let song = has && match item {
        Some(it) => is_song(it),
        None => deck.is_some_and(|d| d.slides.get(d.index).is_some_and(|s| s["kind"] == "score")),
    };
    let (mut pages, mut page, mut slides) = (Vec::<String>::new(), 0usize, Vec::<Value>::new());
    if song {
        // 1) 붙인 악보  2) 베들레헴 찬송가 악보  3) 송출 중인 악보 슬라이드  4) 가사와 코드
        pages = item.map(sheets_of).unwrap_or_default();
        if pages.is_empty() {
            if let Some((book, n)) = item.and_then(hymn_number) {
                if crate::hymnal::score(core, &book, n).is_some() {
                    pages = vec![score_url(&book, n)];
                }
            }
        }
        // 여러 쪽이면 송출 위치에 맞춰 넘긴다
        if !pages.is_empty() && count > 0 {
            page = (index * pages.len() / count).min(pages.len() - 1);
        }
        if pages.is_empty() {
            if let Some(d) = deck {
                if d.slides.iter().all(|s| matches!(s["kind"].as_str(), Some("image" | "score"))) {
                    pages = d.slides.iter().filter_map(|s| s["image"].as_str().map(String::from)).collect();
                    page = index.min(pages.len().saturating_sub(1));
                } else {
                    slides = d.slides.iter().map(|s| json!({ "label": s["label"], "text": slide_lines(s) })).collect();
                }
            }
        }
    }
    let title = item.and_then(|it| it["title"].as_str()).or(p["title"].as_str()).unwrap_or("");
    // 다음 곡: 지금 순서 뒤의 첫 곡
    let next = cue.as_ref().and_then(|c| c.items.iter().skip(current.map(|i| i + 1).unwrap_or(0)).find(|it| is_song(it)));
    json!({
        "lang": lang(core),
        "hasLive": has, "visible": live["visible"], "song": song,
        "title": if has { title } else { "" },
        "key": item.map(|it| key_of(core, it)).unwrap_or_default(),
        "meta": item.map(|it| core.song_meta_of(it)).unwrap_or_default(),
        "pages": pages, "page": page, "slides": slides, "index": index,
        "next": next.map(|it| json!({ "title": it["title"], "key": key_of(core, it) })),
        "message": core.b.stage.message,
    })
}

/// 악보 파일(그림 · PDF) → 자료 폴더 media/ 에 복사해 출력 화면 주소로. PDF 는 쪽마다 그림 (시간이 걸리므로 화면 밖에서 부를 것)
pub fn import_sheets(data_dir: &std::path::Path, files: &[std::path::PathBuf]) -> anyhow::Result<Vec<String>> {
    let media = data_dir.join("media");
    std::fs::create_dir_all(&media)?;
    let mut out = vec![];
    for f in files {
        let ext = f.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let pages = match ext.as_str() {
            "pdf" => crate::pdf::render(data_dir, f)?,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => vec![f.clone()],
            _ => anyhow::bail!(crate::i18n::tr("악보는 그림(png · jpg …)이나 PDF 파일을 고르세요.")),
        };
        for p in pages {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "png".into());
            let name = format!("{}.{ext}", crate::util::short_id("sheet"));
            std::fs::copy(&p, media.join(&name))?;
            out.push(format!("/media/{name}"));
        }
    }
    Ok(out)
}

impl Core {
    /// 순서(id)에 악보 붙이기 (뒤에 더함). 열린 큐시트에 그 순서가 없으면 false
    pub fn add_sheets(&mut self, item_id: &str, urls: &[String]) -> bool {
        let Some(i) = self.cue.as_ref().and_then(|c| c.items.iter().position(|x| x["id"] == item_id)) else { return false };
        self.remember_items();
        if let Some(it) = self.cue.as_mut().and_then(|c| c.items.get_mut(i)) {
            let mut all = sheets_of(it);
            all.extend(urls.iter().cloned());
            it["sheets"] = json!(all);
        }
        self.save_cue();
        true
    }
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

    #[test]
    fn pad_shows_chords_then_attached_sheet_pages() {
        let dir = std::env::temp_dir().join(format!("wp-pad-{}-{}", std::process::id(), crate::util::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bible.db"), b"").unwrap();
        let mut c = Core::open(dir.clone(), dir.clone(), None).unwrap();
        c.new_cue("주일").unwrap();
        let mut a = crate::core::new_item("song", "첫 곡");
        a["lyrics"] = json!("[G]가 나 다\n\n[C]라 마 바");
        a["key"] = json!("G");
        c.add_item(a, None);
        c.add_item(crate::core::new_item("title", "기도"), None);
        let mut b = crate::core::new_item("song", "둘째 곡");
        b["lyrics"] = json!("하나\n\n둘\n\n셋\n\n넷");
        b["key"] = json!("D");
        c.add_item(b, None);
        assert!(c.send_item(0));
        let v = payload(&c, "pad");
        assert_eq!((v["song"].clone(), v["key"].clone(), v["next"]["key"].clone()), (json!(true), json!("G"), json!("D")), "{v}");
        assert!(v["slides"][0]["text"].as_str().unwrap().contains("[G]"), "코드가 남아 있어야 한다: {v}");
        assert!(v["pages"].as_array().unwrap().is_empty());
        assert!(c.send_item(1));
        let v = payload(&c, "pad");
        assert_eq!((v["song"].clone(), v["next"]["title"].clone()), (json!(false), json!("둘째 곡")));
        // 악보 두 쪽을 붙이면 송출 위치에 따라 쪽이 넘어간다
        let src = dir.join("악보.png");
        std::fs::write(&src, b"png").unwrap();
        let urls = import_sheets(&dir, &[src.clone(), src.clone()]).unwrap();
        let id = c.cue.as_ref().unwrap().items[2]["id"].as_str().unwrap().to_string();
        assert!(c.add_sheets(&id, &urls));
        assert!(c.send_item(2));
        let first = payload(&c, "pad");
        assert_eq!((first["pages"].as_array().unwrap().len(), first["page"].clone()), (2, json!(0)));
        let n = c.pres.live_state()["count"].as_u64().unwrap();
        c.goto_live(n as usize - 1);
        assert_eq!(payload(&c, "pad")["page"], 1);
        assert!(import_sheets(&dir, &[dir.join("bible.db")]).is_err());
        drop(c);
        let _ = std::fs::remove_dir_all(dir);
    }
}
