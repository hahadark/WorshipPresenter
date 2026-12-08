//! 자막 디자인 고르기 (화면 → 자막 디자인 고르기…): 카드 = 템플릿.
//! 지금 있는 템플릿 · 테마 템플릿 · 새 디자인 몇 가지를 늘어놓고, 누르면 그 출력의 템플릿만 바꾼다.
//! 순서에 따로 지정한 템플릿(tplMain · tplOverlay)은 건드리지 않는다.
//! 기본 제공 템플릿을 여기서 고치면 '내 디자인' 복사본을 만든다.

use crate::core::{Core, Ev};
use serde_json::{json, Value};

/// 묶음: 기본 · 방송형 · 내 디자인
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Base,
    Broadcast,
    Mine,
}

#[derive(Clone, Debug)]
pub struct Card {
    pub template: Value,
    pub group: Group,
    /// 이번에 더한 새 모양
    pub new: bool,
}

const MALGUN: &str = "'Malgun Gothic', '맑은 고딕', 'Apple SD Gothic Neo', 'Noto Sans KR', sans-serif";
const SERIF: &str = "'Nanum Myeongjo', 'Noto Serif KR', Batang, '바탕', serif";

/// 새 디자인: 예배당용(main)과 방송용(overlay) 한 벌씩
fn presets(overlay: bool) -> Vec<Value> {
    let bg = |color: &str| if overlay { json!({ "type": "transparent" }) } else { json!({ "type": "color", "color": color }) };
    let lower = |top: i64, side: i64| json!({ "top": top, "right": side, "bottom": 70, "left": side });
    let full = |v: i64, h: i64| json!({ "top": v, "right": h, "bottom": v, "left": h });
    let pad = |main: Value, over: Value| if overlay { over } else { main };
    let suffix = if overlay { "overlay" } else { "main" };
    let valign = if overlay { "bottom" } else { "middle" };
    let size = |main: i64, over: i64| if overlay { over } else { main };
    let mk = |key: &str, name: &str, patch: Value| {
        let mut t = json!({
            "id": format!("design-{key}-{suffix}"), "name": if overlay { format!("{name} (자막)") } else { name.to_string() }, "preset": true,
            "valign": valign, "clearHidesBackground": overlay,
        });
        crate::settings::merge_into(&mut t, &patch);
        crate::settings::normalize_template(&t)
    };
    vec![
        mk("glass", "반투명 상자", json!({
            "background": bg("#1b232c"),
            "font": { "family": MALGUN, "size": size(64, 46), "minSize": size(44, 32), "weight": 600 },
            "padding": pad(full(150, 160), lower(620, 140)),
            "box": { "enabled": true, "color": "#000000", "opacity": 0.55, "radius": 28, "padding": 40 },
        })),
        mk("serif", "명조", json!({
            "background": bg("#1d170f"),
            "font": { "family": SERIF, "size": size(70, 48), "minSize": size(44, 34), "color": "#f6eeda", "weight": 500, "lineHeight": 1.6 },
            "padding": pad(full(130, 190), lower(640, 160)),
            "reference": { "color": "#d9b56c" },
        })),
        mk("card", "흰 카드", json!({
            "background": bg("#e9e7f0"),
            "font": { "family": MALGUN, "size": size(66, 44), "minSize": size(44, 32), "color": "#1f2340", "weight": 700 },
            "padding": pad(full(130, 170), lower(640, 100)),
            "align": if overlay { "left" } else { "center" },
            "box": { "enabled": true, "color": "#ffffff", "opacity": 0.93, "radius": 24, "padding": 36 },
            "reference": { "color": "#4a36a0", "align": if overlay { "left" } else { "center" } },
            "verseNumbers": { "color": "#4a36a0" },
            "shadow": { "enabled": false },
        })),
        mk("band", "전체 폭 하단 띠", json!({
            "background": if overlay { json!({ "type": "transparent" }) } else { json!({ "type": "gradient", "color": "#0a2f6b", "gradient": "linear-gradient(to bottom, #1f6fd1, #0a2f6b)" }) },
            "font": { "family": MALGUN, "size": size(60, 42), "minSize": size(40, 30), "weight": 600 },
            "valign": "bottom",
            "align": "left",
            "padding": { "top": size(560, 660), "right": 0, "bottom": 40, "left": 0 },
            "box": { "enabled": true, "color": "#082240", "opacity": 0.9, "radius": 0, "padding": 48 },
            "reference": { "color": "#ffd479", "align": "left", "size": 34 },
            "shadow": { "enabled": false },
        })),
        mk("big", "큰 가운데", json!({
            "background": bg("#000000"),
            "font": { "family": MALGUN, "size": size(96, 62), "minSize": size(52, 40), "weight": 700, "lineHeight": 1.4 },
            "padding": pad(full(70, 90), lower(520, 90)),
        })),
    ]
}

fn is_overlay_slot(slot: &str) -> bool {
    slot != "main"
}

fn transparent(t: &Value) -> bool {
    t["background"]["type"] == "transparent"
}

/// 이 칸에 보일 카드. 지금 걸린 템플릿 → 내 디자인 → 칸에 어울리는 것 → 새 모양 → 테마 차례
pub fn cards(c: &Core, slot: &str) -> Vec<Card> {
    let over = is_overlay_slot(slot);
    let have = c.settings.templates();
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    let has = |x: &str| have.iter().any(|t| t["id"] == x);
    let news = presets(over);
    let theme_slot = if over { "overlay" } else { "main" };
    let themes: Vec<Value> = crate::themes::list_themes().iter().filter_map(|th| th.get(theme_slot)).map(crate::settings::normalize_template).collect();
    let mut out: Vec<Card> = vec![];
    // 설정에 있는 것
    for t in &have {
        let key = id(t);
        // 다른 칸 전용으로 만든 새 모양 · 테마 템플릿은 그 칸에서만
        let other = presets(!over).iter().any(|p| p["id"] == t["id"]) || crate::themes::list_themes().iter().any(|th| th[if over { "main" } else { "overlay" }]["id"] == t["id"]);
        if other {
            continue;
        }
        let mine = t["preset"] != true;
        let group = if mine { Group::Mine } else if transparent(t) || t["box"]["enabled"] == true || themes.iter().any(|x| x["id"] == t["id"]) { Group::Broadcast } else { Group::Base };
        out.push(Card { template: t.clone(), group, new: key.starts_with("design-") });
    }
    for t in news {
        if !has(&id(&t)) {
            let group = if t["box"]["enabled"] == true { Group::Broadcast } else { Group::Base };
            out.push(Card { template: t, group, new: true });
        }
    }
    for t in themes {
        if !has(&id(&t)) {
            out.push(Card { template: t, group: Group::Broadcast, new: false });
        }
    }
    // 방송 칸은 투명 배경 모양이 앞에
    if over {
        out.sort_by_key(|x| !transparent(&x.template));
    }
    out
}

/// 그 칸에 걸린 템플릿 id (찬송가 칸이 비었으면 성경 자막 것)
pub fn active_id(c: &Core, slot: &str) -> String {
    let s = c.settings.get();
    let get = |k: &str| s["activeTemplates"][k].as_str().filter(|x| !x.is_empty() && c.settings.template(x).is_some()).map(String::from);
    get(slot).or_else(|| if slot == "overlayLyrics" { get("overlay") } else { None }).unwrap_or_default()
}

/// 카드 적용. 설정에 없는 모양(새 디자인 · 테마)은 그때 더한다. 반환: 바꾸기 전 id (되돌리기용)
pub fn apply(c: &mut Core, slot: &str, template: &Value) -> String {
    let before = c.settings.get()["activeTemplates"][slot].as_str().unwrap_or("").to_string();
    let id = template["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return before;
    }
    if c.settings.template(&id).is_none() {
        let t = template.clone();
        c.settings.update(|d| {
            if let Some(a) = d["templates"].as_array_mut() {
                a.push(t);
            }
        });
    }
    c.set_template(slot, &id);
    before
}

/// 그 칸의 템플릿을 고치기 전에 부른다: 기본 제공이면 '내 디자인' 복사본을 만들어 그 칸에 건다. 반환: 고칠 템플릿 id
pub fn editable(c: &mut Core, slot: &str) -> Result<String, String> {
    let id = active_id(c, slot);
    let t = c.settings.template(&id).ok_or_else(|| crate::i18n::tr("템플릿을 찾을 수 없습니다.").to_string())?;
    if t["preset"] != true {
        return Ok(id);
    }
    save_as_mine(c, slot, &crate::i18n::tr_args("{1} (내 디자인)", &[&t["name"].as_str().unwrap_or("")]))
}

/// 지금 모양을 내 디자인으로 저장하고 그 칸에 건다
pub fn save_as_mine(c: &mut Core, slot: &str, name: &str) -> Result<String, String> {
    let src = active_id(c, slot);
    // 같은 이름이 있으면 번호를 붙인다
    let taken: Vec<String> = c.settings.templates().iter().filter_map(|t| t["name"].as_str().map(String::from)).collect();
    let mut n = name.to_string();
    let mut k = 2;
    while taken.contains(&n) {
        n = format!("{name} {k}");
        k += 1;
    }
    let copy = crate::templates::duplicate_template(&mut c.settings, &src, Some(&n))?;
    let id = copy["id"].as_str().unwrap_or("").to_string();
    c.set_template(slot, &id);
    Ok(id)
}

/// 옆 칸에서 바로 고치는 항목 (기본 제공이면 복사본에)
pub fn tweak(c: &mut Core, slot: &str, patch: &Value) -> Result<(), String> {
    let id = editable(c, slot)?;
    let mut t = c.settings.template(&id).ok_or_else(|| crate::i18n::tr("템플릿을 찾을 수 없습니다.").to_string())?;
    crate::settings::merge_into(&mut t, patch);
    crate::templates::save_template(&mut c.settings, &t)?;
    c.emit(Ev::Live);
    c.emit(Ev::Ui);
    Ok(())
}

/// 이 칸의 템플릿을 순서에 따로 지정해 둔 순서 수
pub fn overridden_items(c: &Core, slot: &str) -> usize {
    let key = if slot == "main" { "tplMain" } else { "tplOverlay" };
    c.cue.as_ref().map(|q| q.items.iter().filter(|i| i[key].as_str().is_some_and(|x| !x.is_empty())).count()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Cue;

    fn core() -> Core {
        let dir = std::env::temp_dir().join(format!("wp-design-{}", crate::util::short_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        rusqlite::Connection::open(dir.join("bible.db")).unwrap();
        Core::open(dir, std::path::PathBuf::from("."), None).unwrap()
    }

    #[test]
    fn cards_apply_undo_and_copy_on_edit() {
        let mut c = core();
        let main = cards(&c, "main");
        let over = cards(&c, "overlay");
        assert!(main.iter().any(|x| x.new) && over.iter().any(|x| x.new));
        assert!(main.iter().any(|x| x.template["id"] == "design-glass-main"));
        assert!(!main.iter().any(|x| x.template["id"] == "design-glass-overlay"), "방송 전용 모양은 예배당 탭에 없다");
        assert!(over.iter().take(3).all(|x| transparent(&x.template)), "방송 탭은 투명 모양이 앞");
        let mut ids: Vec<_> = main.iter().map(|x| x.template["id"].to_string()).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "카드 id 겹침");

        c.cue = Some(Cue { id: "c1".into(), name: "예배".into(), service_date: String::new(), start_time: String::new(), items: vec![serde_json::json!({ "type": "title", "title": "t", "tplMain": "reading" })], memo: String::new(), pinned: false, template: false });
        assert_eq!(overridden_items(&c, "main"), 1);

        let card = main.iter().find(|x| x.template["id"] == "design-serif-main").unwrap().template.clone();
        let before = apply(&mut c, "main", &card);
        assert_eq!(before, "worship");
        assert_eq!(active_id(&c, "main"), "design-serif-main");
        assert_eq!(c.cue.as_ref().unwrap().items[0]["tplMain"], "reading", "순서에 지정한 것은 그대로");
        // 되돌리기 = 앞 id 를 다시 건다
        c.set_template("main", &before);
        assert_eq!(active_id(&c, "main"), "worship");

        // 기본 제공을 고치면 복사본, 원본은 그대로
        tweak(&mut c, "main", &serde_json::json!({ "font": { "size": 90 } })).unwrap();
        let mine = active_id(&c, "main");
        assert_ne!(mine, "worship");
        assert_eq!(c.settings.template("worship").unwrap()["font"]["size"], 72);
        assert_eq!(c.settings.template(&mine).unwrap()["font"]["size"], 90);
        assert_eq!(c.settings.template(&mine).unwrap()["preset"], false);
        // 내 것은 그 자리에서 고친다
        tweak(&mut c, "main", &serde_json::json!({ "reference": { "show": false } })).unwrap();
        assert_eq!(active_id(&c, "main"), mine);
        assert!(cards(&c, "main").iter().any(|x| x.group == Group::Mine && x.template["id"] == mine.as_str()));
    }
}
