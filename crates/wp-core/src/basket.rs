//! 바구니: 주 화면 아래에 카메라 · 그림 · 영상 · 슬라이드 · 순서 · 자막 · 음악을 담아 두는 칸.
//! 시안: docs/proposals/basket (2026-11-30, '정할 것' 8가지 모두 추천안).
//!
//! 칸 하나 = `{ "id": "k…", "name": "롬 8:28", "item": <큐시트 순서와 같은 모양> }`
//! 자막(오버레이)만 `{ "id", "name", "overlay": <오버레이 복사본> }`.
//! 담으면 복사본이 들어가므로 원본을 고쳐도 칸은 바뀌지 않는다.
//!
//! 어디에 두나
//! - '늘 쓰는 것'(`common`) · 더한 묶음: 설정 `basket` (없으면 비어 있음 — 기본 설정 칸은 늘리지 않는다)
//! - '이번 예배'(`service`): 큐시트마다 DB 표 `CueBaskets` (내보내기 · 복제 · 동기화에 함께 간다.
//!   별도 표라서 옛 판이 큐시트를 다시 저장해도 지워지지 않는다)

use crate::core::{new_item, Core, Ev};
use crate::db::BibleStore;
use crate::presentation::Deck;
use crate::util::short_id;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};

pub const COMMON: &str = "common";
pub const SERVICE: &str = "service";
/// 칸 한 묶음의 한도 (실수로 폴더째 끌어 놓아도 화면이 멈추지 않게)
pub const MAX_TILES: usize = 60;
/// 더 만들 수 있는 묶음 수
pub const MAX_GROUPS: usize = 12;
const UNDO_MAX: usize = 20;

/// 되돌리기 한 번에 되살릴 것 (바꾸기 전 모습)
#[derive(Clone, Debug)]
pub enum Undo {
    Tiles { scope: String, cue_id: String, tiles: Vec<Value> },
    Groups(Value),
}

/// 담은 곳과 자리
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub scope: String,
    pub index: usize,
    pub tile: Value,
}

// ---------------------------------------------------------------- 큐시트별 칸 (DB)

pub fn cue_tiles(store: &BibleStore, cue_id: &str) -> Vec<Value> {
    store
        .db
        .query_row("SELECT items FROM CueBaskets WHERE cue_id = ?", [cue_id], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
        .map(|v| v.into_iter().filter(valid_tile).collect())
        .unwrap_or_default()
}

/// 칸 목록을 그대로 적는다 (비면 줄을 지움)
pub fn set_cue_tiles(store: &BibleStore, cue_id: &str, tiles: &[Value]) -> anyhow::Result<()> {
    if cue_id.is_empty() {
        anyhow::bail!("열린 큐시트가 없습니다.");
    }
    if tiles.is_empty() {
        store.db.execute("DELETE FROM CueBaskets WHERE cue_id = ?", [cue_id])?;
    } else {
        store.db.execute("INSERT OR REPLACE INTO CueBaskets (cue_id, items) VALUES (?, ?)", params![cue_id, serde_json::to_string(tiles)?])?;
    }
    Ok(())
}

/// 가져오기 · 복제: 새 칸 id 로 (같은 id 가 두 곳에 있으면 어느 칸인지 헷갈린다)
pub fn fresh_tiles(tiles: &[Value]) -> Vec<Value> {
    tiles
        .iter()
        .filter(|t| valid_tile(t))
        .take(MAX_TILES)
        .map(|t| {
            let mut x = t.clone();
            x["id"] = json!(short_id("k"));
            x
        })
        .collect()
}

pub fn copy_cue_tiles(store: &BibleStore, from: &str, to: &str) {
    let tiles = fresh_tiles(&cue_tiles(store, from));
    if !tiles.is_empty() {
        if let Err(e) = set_cue_tiles(store, to, &tiles) {
            log::warn!("바구니 복사 실패: {e}");
        }
    }
}

/// 큐시트가 없어진 바구니 줄 치우기 (휴지통 비우기 뒤)
pub fn purge_orphans(store: &BibleStore) {
    let _ = store.db.execute("DELETE FROM CueBaskets WHERE cue_id NOT IN (SELECT id FROM Cuesheets)", []);
}

fn valid_tile(t: &Value) -> bool {
    t["id"].as_str().is_some_and(|x| !x.is_empty()) && (t["item"]["type"].is_string() || t["overlay"]["id"].is_string())
}

// ---------------------------------------------------------------- 칸 모양

/// 칸 종류: 자막은 "overlay", 나머지는 순서 종류
pub fn kind(tile: &Value) -> &str {
    if tile["overlay"].is_object() {
        "overlay"
    } else {
        tile["item"]["type"].as_str().unwrap_or("")
    }
}

/// 여러 장일 수 있는 순서에서 한 장만 담은 칸인가
pub fn is_one_slide(tile: &Value) -> bool {
    tile["item"]["oneSlide"].is_object()
}

/// 칸 이름 (붙인 이름 → 순서 제목 → 종류)
pub fn name(tile: &Value) -> String {
    let s = |v: &Value| v.as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    s(&tile["name"])
        .or_else(|| s(&tile["item"]["title"]))
        .or_else(|| s(&tile["item"]["ref"]))
        .or_else(|| s(&tile["overlay"]["name"]))
        .unwrap_or_default()
}

fn tile_with(item: Value, name: String) -> Value {
    json!({ "id": short_id("k"), "name": name.chars().take(80).collect::<String>(), "item": item })
}

/// 순서 통째 → 칸 (복사본)
pub fn tile_of_item(item: &Value) -> Value {
    let mut it = item.clone();
    it["id"] = json!(short_id("i"));
    let n = item["title"].as_str().map(str::trim).filter(|x| !x.is_empty()).or_else(|| item["ref"].as_str()).unwrap_or("").to_string();
    tile_with(it, n)
}

// ---- 한 장 담기

/// 한 장짜리 복사본의 '내용 지문'. 큐시트에 끼운 뒤 글·장절 등을 고치면 지문이 달라져 담아 둔 장 대신 고친 내용으로 만든다
fn content_sig(it: &Value) -> String {
    const KEYS: [&str; 16] = ["type", "title", "subtitle", "ref", "versionId", "lyrics", "order", "body", "image", "file", "images", "range", "skip", "slideOrder", "extra", "edits"];
    let mut m = Map::new();
    for k in KEYS {
        if !it[k].is_null() {
            m.insert(k.to_string(), it[k].clone());
        }
    }
    m.insert("bg".into(), it["bg"].clone());
    // FNV-1a (같은 PC 안에서만 비교)
    let mut h: u64 = 0xcbf29ce484222325;
    for b in Value::Object(m).to_string().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// 담아 둔 한 장 (내용을 고치지 않았으면)
pub fn frozen_slide(it: &Value) -> Option<Value> {
    let one = it.get("oneSlide")?;
    let slide = one.get("slide").filter(|s| s.is_object())?;
    (one["sig"].as_str() == Some(content_sig(it).as_str())).then(|| slide.clone())
}

fn first_line(sl: &Value) -> String {
    let t = sl["parts"].as_array().and_then(|p| p.first()).and_then(|p| p["text"].as_str()).filter(|x| !x.is_empty()).or_else(|| sl["ref"].as_str()).unwrap_or("");
    let line = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    line.chars().take(30).collect()
}

/// 슬라이드 글 (여러 부분이면 줄 바꿈으로)
fn slide_text(sl: &Value) -> String {
    sl["parts"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
}

/// 성경 슬라이드가 담은 장절 글 ("요한복음 3:16-17")
fn bible_ref(deck: &Deck, sl: &Value) -> Option<String> {
    let parts = sl["parts"].as_array()?;
    let (a, b) = (parts.first()?, parts.last()?);
    let (ac, av, bc, bv) = (a["chapter"].as_i64()?, a["verse"].as_i64()?, b["chapter"].as_i64()?, b["verse"].as_i64()?);
    if av <= 0 {
        return None;
    }
    let id = a["book"].as_i64().filter(|x| *x > 0).or_else(|| deck.passage["book"]["id"].as_i64())?;
    let book = crate::books::get_book(id)?.name.to_string();
    Some(if ac != bc { format!("{book} {ac}:{av}-{bc}:{bv}") } else if av != bv { format!("{book} {ac}:{av}-{bv}") } else { format!("{book} {ac}:{av}") })
}

/// 덱의 슬라이드 모양에 맞는 순서 하나 (큐시트에 없는 덱: 검색 본문 · 라이브러리 바로 송출 등)
fn item_from_slide(deck: &Deck, sl: &Value) -> Value {
    let title = deck.passage["itemTitle"].as_str().filter(|x| !x.is_empty()).or_else(|| deck.passage["title"].as_str()).unwrap_or("").to_string();
    let img = sl["image"].as_str().unwrap_or("");
    let (ty, patch) = match sl["kind"].as_str().unwrap_or("") {
        "image" => ("image", json!({ "image": img })),
        "score" => ("image", json!({ "image": img, "score": true, "scoreBg": sl["bg"].as_str().unwrap_or("#ffffff") })),
        "video" => ("video", json!({ "file": img, "sound": sl["video"]["sound"].as_bool().unwrap_or(true), "volume": sl["video"]["volume"].as_f64().unwrap_or(1.0), "loop": sl["video"]["loop"].as_bool().unwrap_or(false), "endAction": sl["video"]["endAction"].as_str().unwrap_or("hold") })),
        "camera" => ("camera", json!({ "deviceId": sl["camera"]["deviceId"], "label": sl["camera"]["label"], "fit": sl["camera"]["fit"] })),
        "title" => ("title", json!({ "subtitle": sl["subtitle"].as_str().unwrap_or("") })),
        "blank" => ("blank", json!({ "mode": sl["mode"].as_str().unwrap_or("black") })),
        _ => ("text", json!({ "body": slide_text(sl) })),
    };
    let mut it = new_item(ty, &title);
    crate::settings::merge_into(&mut it, &patch);
    it
}

// ---------------------------------------------------------------- 코어

impl Core {
    fn basket_cue_id(&self) -> String {
        self.cue.as_ref().map(|c| c.id.clone()).unwrap_or_default()
    }

    /// 더한 묶음 (id, 이름)
    pub fn basket_groups(&self) -> Vec<(String, String)> {
        self.settings.get()["basket"]["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| Some((g["id"].as_str()?.to_string(), g["name"].as_str().unwrap_or("").to_string())))
            .filter(|g| g.0 != COMMON && g.0 != SERVICE)
            .collect()
    }

    /// 있는 모든 자리: 늘 쓰는 것 · 이번 예배 · 더한 묶음
    pub fn basket_scopes(&self) -> Vec<String> {
        let mut v = vec![COMMON.to_string(), SERVICE.to_string()];
        v.extend(self.basket_groups().into_iter().map(|g| g.0));
        v
    }

    pub fn basket_tiles(&self, scope: &str) -> Vec<Value> {
        let s = self.settings.get();
        let list = |v: &Value| v.as_array().into_iter().flatten().filter(|t| valid_tile(t)).cloned().collect::<Vec<_>>();
        match scope {
            COMMON => list(&s["basket"]["common"]),
            SERVICE => {
                let id = self.basket_cue_id();
                if id.is_empty() { vec![] } else { cue_tiles(&self.store, &id) }
            }
            g => s["basket"]["groups"].as_array().into_iter().flatten().find(|x| x["id"] == g).map(|x| list(&x["items"])).unwrap_or_default(),
        }
    }

    fn basket_write(&mut self, scope: &str, tiles: Vec<Value>) -> Result<(), String> {
        match scope {
            SERVICE => {
                let id = self.basket_cue_id();
                set_cue_tiles(&self.store, &id, &tiles).map_err(|e| crate::i18n::tr_args("바구니를 저장하지 못했습니다: {1}", &[&e]))?;
                // 동기화 · '큐시트가 바뀜' 판단이 알아차리게 고친 시각을 새로
                let _ = self.store.db.execute("UPDATE Cuesheets SET updated_at = ? WHERE id = ?", params![crate::util::iso_now(), id]);
                self.cues = self.store.list_cues();
            }
            _ => {
                if scope != COMMON && !self.basket_groups().iter().any(|g| g.0 == scope) {
                    return Err(crate::i18n::tr("그 묶음이 없습니다.").into());
                }
                let scope = scope.to_string();
                self.settings.update(|d| {
                    if !d["basket"].is_object() {
                        d["basket"] = json!({});
                    }
                    if scope == COMMON {
                        d["basket"]["common"] = json!(tiles);
                    } else if let Some(g) = d["basket"]["groups"].as_array_mut().and_then(|a| a.iter_mut().find(|g| g["id"] == scope.as_str())) {
                        g["items"] = json!(tiles);
                    }
                });
            }
        }
        self.emit(Ev::Ui);
        Ok(())
    }

    fn basket_remember(&mut self, scope: &str) {
        let tiles = self.basket_tiles(scope);
        let cue_id = self.basket_cue_id();
        self.b.basket.undo.push(Undo::Tiles { scope: scope.to_string(), cue_id, tiles });
        if self.b.basket.undo.len() > UNDO_MAX {
            self.b.basket.undo.remove(0);
        }
    }

    pub fn basket_find(&self, tile_id: &str) -> Option<Found> {
        self.basket_scopes().into_iter().find_map(|scope| {
            let tiles = self.basket_tiles(&scope);
            let index = tiles.iter().position(|t| t["id"] == tile_id)?;
            Some(Found { tile: tiles[index].clone(), scope, index })
        })
    }

    /// 담기. at 이 없으면 맨 끝. 돌려주는 것: 칸 id
    pub fn basket_add(&mut self, scope: &str, tile: Value, at: Option<usize>) -> Result<String, String> {
        if !valid_tile(&tile) {
            return Err(crate::i18n::tr("바구니에 담을 수 없는 것입니다.").into());
        }
        if scope == SERVICE && self.basket_cue_id().is_empty() {
            return Err(crate::i18n::tr("'이번 예배'에 담으려면 큐시트를 먼저 열거나 만드세요.").into());
        }
        let mut tiles = self.basket_tiles(scope);
        if tiles.len() >= MAX_TILES {
            return Err(crate::i18n::tr_args("한 묶음에는 {1}칸까지 담습니다.", &[&MAX_TILES]));
        }
        let id = tile["id"].as_str().unwrap_or("").to_string();
        let at = at.unwrap_or(tiles.len()).min(tiles.len());
        tiles.insert(at, tile);
        self.basket_write(scope, tiles)?;
        Ok(id)
    }

    /// 빼기 (원본 파일 · 순서는 그대로). 되돌리기 됨
    pub fn basket_remove(&mut self, tile_id: &str) -> Option<String> {
        let f = self.basket_find(tile_id)?;
        self.basket_remember(&f.scope);
        let mut tiles = self.basket_tiles(&f.scope);
        tiles.remove(f.index);
        if let Err(e) = self.basket_write(&f.scope, tiles) {
            self.notify(e, "error");
            return None;
        }
        Some(name(&f.tile))
    }

    /// 칸 옮기기 · 차례 바꾸기. at 은 '옮기기 전' 그 묶음에서의 자리 (그 칸 앞에)
    pub fn basket_move(&mut self, tile_id: &str, to: &str, at: Option<usize>) -> Result<(), String> {
        let f = self.basket_find(tile_id).ok_or_else(|| crate::i18n::tr("바구니에 없는 칸입니다.").to_string())?;
        if to == SERVICE && self.basket_cue_id().is_empty() {
            return Err(crate::i18n::tr("'이번 예배'에 담으려면 큐시트를 먼저 열거나 만드세요.").into());
        }
        if to == f.scope {
            let mut tiles = self.basket_tiles(to);
            let mut at = at.unwrap_or(tiles.len()).min(tiles.len());
            if at == f.index || at == f.index + 1 {
                return Ok(());
            }
            let t = tiles.remove(f.index);
            if at > f.index {
                at -= 1;
            }
            tiles.insert(at, t);
            return self.basket_write(to, tiles);
        }
        let mut dst = self.basket_tiles(to);
        if dst.len() >= MAX_TILES {
            return Err(crate::i18n::tr_args("한 묶음에는 {1}칸까지 담습니다.", &[&MAX_TILES]));
        }
        let at = at.unwrap_or(dst.len()).min(dst.len());
        dst.insert(at, f.tile.clone());
        self.basket_write(to, dst)?;
        let mut src = self.basket_tiles(&f.scope);
        src.retain(|t| t["id"] != tile_id);
        self.basket_write(&f.scope, src)
    }

    pub fn basket_rename(&mut self, tile_id: &str, new_name: &str) {
        let Some(f) = self.basket_find(tile_id) else { return };
        let n: String = new_name.trim().chars().take(80).collect();
        let mut tiles = self.basket_tiles(&f.scope);
        tiles[f.index]["name"] = json!(n);
        if let Err(e) = self.basket_write(&f.scope, tiles) {
            self.notify(e, "error");
        }
    }

    /// 빼기 · 비우기 · 묶음 지우기 되돌리기
    pub fn basket_undo(&mut self) -> bool {
        let Some(u) = self.b.basket.undo.pop() else { return false };
        match u {
            Undo::Tiles { scope, cue_id, tiles } => {
                if scope == SERVICE && cue_id != self.basket_cue_id() {
                    self.notify(crate::i18n::tr("그 칸을 담았던 큐시트를 먼저 여세요."), "info");
                    self.b.basket.undo.push(Undo::Tiles { scope, cue_id, tiles });
                    return false;
                }
                if let Err(e) = self.basket_write(&scope, tiles) {
                    self.notify(e, "error");
                    return false;
                }
            }
            Undo::Groups(g) => {
                self.settings.update(|d| d["basket"] = g);
                self.emit(Ev::Ui);
            }
        }
        true
    }

    fn basket_groups_edit(&mut self, f: impl FnOnce(&mut Vec<Value>)) {
        self.settings.update(|d| {
            if !d["basket"].is_object() {
                d["basket"] = json!({});
            }
            let mut g = d["basket"]["groups"].as_array().cloned().unwrap_or_default();
            f(&mut g);
            d["basket"]["groups"] = json!(g);
        });
        self.emit(Ev::Ui);
    }

    pub fn basket_group_new(&mut self, group_name: &str) -> Result<String, String> {
        let n: String = group_name.trim().chars().take(30).collect();
        if n.is_empty() {
            return Err(crate::i18n::tr("묶음 이름을 입력하세요.").into());
        }
        if self.basket_groups().len() >= MAX_GROUPS {
            return Err(crate::i18n::tr_args("묶음은 {1}개까지 만듭니다.", &[&MAX_GROUPS]));
        }
        let id = short_id("g");
        let g = json!({ "id": id, "name": n, "items": [] });
        self.basket_groups_edit(|a| a.push(g));
        Ok(id)
    }

    pub fn basket_group_rename(&mut self, id: &str, group_name: &str) {
        let n: String = group_name.trim().chars().take(30).collect();
        if n.is_empty() {
            return;
        }
        self.basket_groups_edit(|a| {
            if let Some(g) = a.iter_mut().find(|g| g["id"] == id) {
                g["name"] = json!(n);
            }
        });
    }

    /// 묶음 탭 차례 바꾸기 (d = -1 왼쪽, 1 오른쪽)
    pub fn basket_group_shift(&mut self, id: &str, d: i64) {
        self.basket_groups_edit(|a| {
            let Some(i) = a.iter().position(|g| g["id"] == id) else { return };
            let j = i as i64 + d;
            if j >= 0 && (j as usize) < a.len() {
                a.swap(i, j as usize);
            }
        });
    }

    /// 묶음 비우기 (되돌리기 됨). '늘 쓰는 것' · '이번 예배'도 됨
    pub fn basket_clear(&mut self, scope: &str) {
        if self.basket_tiles(scope).is_empty() {
            return;
        }
        self.basket_remember(scope);
        if let Err(e) = self.basket_write(scope, vec![]) {
            self.notify(e, "error");
        }
    }

    pub fn basket_group_delete(&mut self, id: &str) {
        if !self.basket_groups().iter().any(|g| g.0 == id) {
            return;
        }
        let before = self.settings.get()["basket"].clone();
        self.b.basket.undo.push(Undo::Groups(before));
        self.basket_groups_edit(|a| a.retain(|g| g["id"] != id));
    }

    // ---------------- 담을 것 만들기 ----------------

    /// 덱의 k 번째 장 한 장 → 칸. 여러 장이 아닌 순서면 순서 통째.
    pub fn basket_tile_of_slide(&mut self, deck: &Deck, k: usize) -> Result<Value, String> {
        let sl = deck.slides.get(k).cloned().ok_or_else(|| crate::i18n::tr("담을 슬라이드가 없습니다.").to_string())?;
        // 바구니에서 띄운 것을 다시 담으면 그 칸의 복사본
        let from_tile = deck.passage["basket"]["tile"].as_str().and_then(|id| self.basket_find(id)).map(|f| f.tile);
        if let Some(t) = &from_tile {
            if deck.slides.len() == 1 && t["item"].is_object() {
                let mut x = t.clone();
                x["id"] = json!(short_id("k"));
                return Ok(x);
            }
        }
        let cue_item = self.deck_cue_item(deck).or_else(|| from_tile.map(|t| t["item"].clone()).filter(|v| v.is_object()));
        let base = match &cue_item {
            Some(it) => it.clone(),
            None if deck.passage["itemType"] == "bible" => {
                let q = deck.passage["query"].as_str().filter(|x| !x.is_empty()).or_else(|| deck.passage["title"].as_str()).unwrap_or("");
                let mut it = new_item("bible", deck.passage["title"].as_str().unwrap_or(q));
                it["ref"] = json!(q);
                it["versionId"] = deck.passage["versionId"].clone();
                it
            }
            None => item_from_slide(deck, &sl),
        };
        if deck.slides.len() <= 1 {
            let mut t = tile_of_item(&base);
            if cue_item.is_none() && base["type"] == "bible" {
                t["name"] = json!(deck.passage["title"].as_str().unwrap_or(""));
            }
            return Ok(t);
        }
        let ty = base["type"].as_str().unwrap_or("").to_string();
        let mut it = base.clone();
        it["id"] = json!(short_id("i"));
        // 순서 단위 동작(타이머 · 배경 음악 · 자동 넘김)은 한 장짜리에 가져가지 않는다
        if let Some(o) = it.as_object_mut() {
            for k in ["actions", "music", "autoSec", "autoLoop", "extra", "slideOrder", "skip", "oneSlide", "duration", "pickPreview"] {
                o.remove(k);
            }
        }
        let title = it["title"].as_str().unwrap_or("").to_string();
        // 그 장에 한 꾸미기만 첫 장 몫으로
        let ekey = sl["ekey"].as_str().unwrap_or("").to_string();
        let edit = base["edits"].get(&ekey).cloned();
        let star = base["edits"].get("*").cloned();
        if let Some(o) = it.as_object_mut() {
            o.remove("edits");
        }
        let mut edits = Map::new();
        if let Some(e) = star {
            edits.insert("*".into(), e);
        }
        let mut label = first_line(&sl);
        match ty.as_str() {
            "song" => {
                it["lyrics"] = json!(slide_text(&sl));
                it["order"] = json!("");
                it["songId"] = json!("");
                it["creditShow"] = json!(if sl["footer"].is_string() { "first" } else { "" });
                if !title.is_empty() {
                    label = format!("{title} · {label}");
                }
                if let Some(e) = edit {
                    edits.insert("0".into(), e);
                }
            }
            "text" => {
                it["body"] = json!(slide_text(&sl));
                it["roleLabels"] = json!(false);
                if let Some(e) = edit {
                    edits.insert("0".into(), e);
                }
            }
            "bible" => {
                if let Some(r) = bible_ref(deck, &sl) {
                    it["ref"] = json!(r);
                    label = r;
                }
                if it["versionId"].as_str().unwrap_or("").is_empty() {
                    it["versionId"] = deck.passage["versionId"].clone();
                }
                if let Some(e) = edit {
                    edits.insert("0".into(), e);
                }
            }
            "slideshow" => {
                let mut x = item_from_slide(deck, &sl);
                x["title"] = json!(title);
                it = x;
                label = format!("{title} · {}", k + 1);
            }
            "title" => {
                it["title"] = json!(sl["ref"].as_str().unwrap_or(&title));
                it["subtitle"] = json!(sl["subtitle"].as_str().unwrap_or(""));
                label = sl["ref"].as_str().unwrap_or(&title).to_string();
            }
            _ => {
                // 찬송가·PPT 처럼 파일의 쪽: 같은 파일에서 다른 쪽은 건너뛰기
                let keep = sl["base"].as_u64().or_else(|| ekey.parse::<u64>().ok()).unwrap_or(k as u64);
                let n = deck.slides.iter().filter_map(|s| s["base"].as_u64()).max().map(|m| m + 1).unwrap_or(deck.slides.len() as u64);
                let skip: Vec<u64> = (0..n.max(keep + 1)).filter(|x| *x != keep).collect();
                it["skip"] = json!(skip);
                if let Some(e) = edit {
                    edits.insert(ekey.clone(), e);
                }
                label = format!("{title} · {}", sl["label"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| (k + 1).to_string()));
            }
        }
        if !edits.is_empty() {
            it["edits"] = Value::Object(edits);
        }
        // 담은 그대로의 모양 (원본을 고치거나 분할 설정이 바뀌어도 이 장이 나가게)
        let mut frozen = crate::reflow::whole_page(&deck.slides, k);
        if let Some(o) = frozen.as_object_mut() {
            for k in ["src", "ekey", "base", "skipped", "xid", "countdown"] {
                o.remove(k);
            }
        }
        frozen["src"] = json!(0);
        frozen["ekey"] = json!("0");
        let sig = content_sig(&it);
        it["oneSlide"] = json!({ "slide": frozen, "sig": sig });
        Ok(tile_with(it, label))
    }

    /// 덱이 열린 큐시트의 순서에서 온 것이면 그 순서
    fn deck_cue_item(&self, deck: &Deck) -> Option<Value> {
        let i = deck.passage["cueIndex"].as_i64().filter(|i| *i >= 0)? as usize;
        let c = self.cue.as_ref().filter(|c| deck.passage["cueId"] == c.id.as_str())?;
        c.items.get(i).cloned()
    }

    /// 덱 통째 → 칸 (큐시트 순서면 그 순서, 아니면 덱에서 만든 것)
    pub fn basket_tile_of_deck(&mut self, deck: &Deck) -> Result<Value, String> {
        if let Some(it) = self.deck_cue_item(deck) {
            return Ok(tile_of_item(&it));
        }
        self.basket_tile_of_slide(deck, deck.index)
    }

    pub fn basket_tile_of_cue(&self, i: usize) -> Result<Value, String> {
        self.cue.as_ref().and_then(|c| c.items.get(i)).map(tile_of_item).ok_or_else(|| crate::i18n::tr("순서를 찾을 수 없습니다.").to_string())
    }

    /// 성경 장절 → 칸 (검색 결과 줄)
    pub fn basket_tile_of_ref(&mut self, reference: &str) -> Result<Value, String> {
        let v = self.version_id();
        let r = self.store.resolve_reference(&v, reference);
        if r["ok"] != json!(true) {
            return Err(r["error"].as_str().unwrap_or("본문을 찾지 못했습니다.").to_string());
        }
        let title = r["passage"]["title"].as_str().unwrap_or(reference).to_string();
        let mut it = new_item("bible", &title);
        it["ref"] = json!(title);
        it["versionId"] = json!(v);
        Ok(tile_with(it, title))
    }

    pub fn basket_tile_of_overlay(&self, overlay_id: &str) -> Result<Value, String> {
        let o = self.overlays().into_iter().find(|o| o["id"] == overlay_id).ok_or_else(|| crate::i18n::tr("오버레이를 찾을 수 없습니다.").to_string())?;
        let mut snap = o.clone();
        if let Some(m) = snap.as_object_mut() {
            m.remove("on");
            m.remove("hideAt");
            m.remove("startedAt");
        }
        let n = if o["type"] == "name" { o["text"].as_str() } else { o["name"].as_str().filter(|x| !x.is_empty()).or(o["text"].as_str()) }.unwrap_or("").to_string();
        Ok(json!({ "id": short_id("k"), "name": n, "overlay": snap }))
    }

    // ---------------- 덱 · 파일 ----------------

    /// 칸에 필요한 파일이 없으면 그 경로
    pub fn basket_missing(&self, tile: &Value) -> Option<String> {
        let miss = |v: &Value| v.as_str().and_then(|r| crate::diagnose::missing_file(self, r));
        if tile["overlay"].is_object() {
            return miss(&tile["overlay"]["image"]);
        }
        let it = &tile["item"];
        if let Some(s) = it.get("oneSlide").map(|o| &o["slide"]) {
            if frozen_slide(it).is_some() {
                return miss(&s["image"]).or_else(|| miss(&s["bg"]));
            }
        }
        let ty = it["type"].as_str().unwrap_or("");
        if ty == "hymn" {
            let f = it["file"].as_str().unwrap_or("");
            return (!f.is_empty() && !std::path::Path::new(f).is_file()).then(|| f.to_string());
        }
        miss(&it["image"])
            .or_else(|| miss(&it["file"]))
            .or_else(|| it["images"].as_array().into_iter().flatten().find_map(miss))
    }

    /// 칸 → 슬라이드 묶음 (큐시트에 매이지 않은 덱: cueId '', cueIndex -1)
    pub fn basket_deck(&mut self, tile_id: &str) -> Result<Deck, String> {
        let f = self.basket_find(tile_id).ok_or_else(|| crate::i18n::tr("바구니에 없는 칸입니다.").to_string())?;
        self.basket_deck_of(&f.tile)
    }

    pub fn basket_deck_of(&mut self, tile: &Value) -> Result<Deck, String> {
        if tile["overlay"].is_object() {
            return Err(crate::i18n::tr("자막은 지금 화면 위에 켜고 끕니다.").into());
        }
        if let Some(p) = self.basket_missing(tile) {
            return Err(crate::i18n::tr_args("파일이 없습니다: {1}", &[&p]));
        }
        let it = tile["item"].clone();
        let mut d = self.deck_of_item(it.clone(), 0)?;
        let n = name(tile);
        d.passage["cueId"] = json!("");
        d.passage["cueIndex"] = json!(-1);
        if !n.is_empty() {
            d.passage["itemTitle"] = json!(n);
        }
        // 순서 자동 동작 · 배경 음악은 순서 통째 칸일 때만 (송출할 때 trackd · 조작 화면이 읽는다)
        d.passage["basket"] = json!({ "tile": tile["id"], "actions": it["actions"], "music": it["music"], "musicVolume": it["musicVolume"], "resume": null });
        Ok(d)
    }

    // ---------------- 누르기 · 두 번 누르기 ----------------

    /// 한 번 누르기: '다음'에 올림 ('누르면 바로 송출' 이면 송출)
    pub fn basket_preview(&mut self, tile_id: &str) -> Result<(), String> {
        let d = self.basket_deck(tile_id)?;
        self.pres.preview = Some(d);
        self.after_preview();
        Ok(())
    }

    /// 두 번 누르기: 바로 송출 (미리보기를 거치지 않고, 확인 창·경고 없이). 음악 칸은 화면을 두고 재생
    pub fn basket_send(&mut self, tile_id: &str) -> Result<(), String> {
        let d = self.basket_deck(tile_id)?;
        if d.passage["itemType"] == "audio" {
            self.send_deck(d);
            return Ok(());
        }
        self.pick.want = None;
        self.pick.want_send = None;
        self.pres.preview = Some(d);
        self.send_preview();
        Ok(())
    }

    /// 자막 칸이 지금 켜져 있는가
    pub fn basket_overlay_on(&self, tile: &Value) -> bool {
        let o = &tile["overlay"];
        self.overlays().iter().any(|x| x["id"] == o["id"] && x["on"] == true && (o["type"] != "name" || (x["text"] == o["text"] && x["sub"] == o["sub"])))
    }

    /// 자막 칸 켜고 끄기 → 켰으면 true
    pub fn basket_toggle_overlay(&mut self, tile_id: &str) -> Result<bool, String> {
        let f = self.basket_find(tile_id).ok_or_else(|| crate::i18n::tr("바구니에 없는 칸입니다.").to_string())?;
        let o = f.tile["overlay"].clone();
        let id = o["id"].as_str().ok_or_else(|| crate::i18n::tr("자막 칸이 아닙니다.").to_string())?.to_string();
        let on = self.basket_overlay_on(&f.tile);
        if o["type"] == "name" {
            // 이름 자막은 하나뿐이라 담아 둔 이름·직분을 다시 넣어 띄운다
            if on {
                self.hide_name_tag();
            } else {
                self.show_name_tag(o["text"].as_str().unwrap_or(""), o["sub"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
            }
            return Ok(!on);
        }
        if !self.overlays().iter().any(|x| x["id"] == id.as_str()) {
            // 원본 오버레이를 지웠으면 담아 둔 모양으로 되살린다
            self.save_overlay(&o).map_err(|e| e.to_string())?;
        }
        self.toggle_overlay(&id, Some(!on)).map_err(|e| e.to_string())?;
        Ok(!on)
    }

    // ---------------- 큐시트에 끼우기 ----------------

    /// 칸을 큐시트의 at 자리에 끼운다. 칸은 남는다. 송출 중인 화면과 '다음'은 그대로
    pub fn basket_insert(&mut self, tile_id: &str, at: usize) -> Result<usize, String> {
        let f = self.basket_find(tile_id).ok_or_else(|| crate::i18n::tr("바구니에 없는 칸입니다.").to_string())?;
        if f.tile["overlay"].is_object() {
            return Err(crate::i18n::tr("자막은 순서가 아니라서 줄 사이에 넣지 못합니다. 순서 줄 위에 놓으면 '보낼 때 켜기'로 답니다.").into());
        }
        if self.cue.is_none() {
            return Err(crate::i18n::tr("큐시트를 먼저 열거나 만드세요.").into());
        }
        let mut it = f.tile["item"].clone();
        it["id"] = json!(short_id("i"));
        if it["title"].as_str().unwrap_or("").trim().is_empty() {
            it["title"] = json!(name(&f.tile));
        }
        let n = self.cue.as_ref().map(|c| c.items.len()).unwrap_or(0);
        let at = at.min(n);
        self.add_item(it, Some(at));
        self.basket_shift_decks(at);
        self.emit(Ev::Ui);
        Ok(at)
    }

    /// 순서를 at 에 끼운 뒤: 송출 중 · 미리보기 덱이 가리키는 순서 번호를 같은 순서로 맞춘다
    fn basket_shift_decks(&mut self, at: usize) {
        let Some(id) = self.cue.as_ref().map(|c| c.id.clone()) else { return };
        let shift = |p: &mut Value| {
            if p["cueId"] == id.as_str() {
                if let Some(i) = p["cueIndex"].as_u64().filter(|i| *i as usize >= at) {
                    p["cueIndex"] = json!(i + 1);
                }
            }
        };
        if let Some(l) = &mut self.pres.live {
            shift(&mut l.deck.passage);
        }
        if let Some(p) = &mut self.pres.preview {
            shift(&mut p.passage);
        }
        if let Some(m) = &mut self.b.basket.mark {
            if m.cue_id == id && m.index >= at {
                m.index += 1;
            }
        }
    }

    /// 자막 칸을 순서 줄 위에 놓음: '이 순서를 보낼 때 이 자막 켜기'
    pub fn basket_attach_overlay(&mut self, tile_id: &str, i: usize) -> Result<String, String> {
        let f = self.basket_find(tile_id).ok_or_else(|| crate::i18n::tr("바구니에 없는 칸입니다.").to_string())?;
        let id = f.tile["overlay"]["id"].as_str().ok_or_else(|| crate::i18n::tr("자막 칸이 아닙니다.").to_string())?.to_string();
        if !self.overlays().iter().any(|x| x["id"] == id.as_str()) {
            return Err(crate::i18n::tr("오버레이를 찾을 수 없습니다.").into());
        }
        if self.cue.as_ref().is_none_or(|c| i >= c.items.len()) {
            return Err(crate::i18n::tr("순서를 찾을 수 없습니다.").into());
        }
        self.remember_items();
        let mut title = String::new();
        if let Some(it) = self.cue.as_mut().and_then(|c| c.items.get_mut(i)) {
            if !it["actions"].is_object() {
                it["actions"] = json!({});
            }
            it["actions"]["ovOn"] = json!(id);
            title = it["title"].as_str().unwrap_or("").to_string();
        }
        self.save_cue();
        Ok(title)
    }

    // ---------------- 송출 길목 ----------------

    /// 바구니 것을 내보내기 직전: 끊긴 자리(마지막으로 보낸 큐시트 순서)를 덱에 적는다
    pub(crate) fn basket_stamp(&mut self) {
        let mark = self.b.basket.mark.clone();
        if let Some(p) = &mut self.pres.preview {
            stamp(&mut p.passage, mark.as_ref());
        }
    }

    /// 송출한 뒤: 큐시트 순서면 그 자리를 기억. 바구니 것이면 '다음'에 끊긴 자리의 다음 순서를 올린다
    pub(crate) fn basket_after_send(&mut self) {
        let Some(p) = self.pres.live.as_ref().map(|l| l.deck.passage.clone()) else { return };
        if p["basket"].is_object() {
            if self.direct_mode() {
                return; // 바로 송출에는 '다음 대기'가 없다 (고른 것 = 송출 중)
            }
            let Some(i) = self.basket_resume_index(&p) else { return };
            if let Ok(d) = self.item_deck(i + 1) {
                self.pres.preview = Some(d);
            }
            return;
        }
        let cue_id = p["cueId"].as_str().unwrap_or("");
        let Some(index) = p["cueIndex"].as_i64().filter(|i| *i >= 0).map(|i| i as usize) else { return };
        let Some(c) = self.cue.as_ref().filter(|c| !cue_id.is_empty() && c.id == cue_id) else { return };
        let item_id = c.items.get(index).and_then(|it| it["id"].as_str()).unwrap_or("").to_string();
        self.b.basket.mark = Some(Mark { cue_id: cue_id.to_string(), item_id, index });
    }

    /// 바구니 덱이 기억한 끊긴 자리 = 열린 큐시트에서 몇 번째 순서인가 (순서를 옮겼으면 id 로 따라간다)
    pub fn basket_resume_index(&self, passage: &Value) -> Option<usize> {
        let r = &passage["basket"]["resume"];
        let c = self.cue.as_ref().filter(|c| r["cueId"] == c.id.as_str())?;
        let item = r["itemId"].as_str().unwrap_or("");
        let by_id = (!item.is_empty()).then(|| c.items.iter().position(|it| it["id"] == item)).flatten();
        by_id.or_else(|| r["index"].as_u64().map(|i| i as usize).filter(|i| *i < c.items.len()))
    }
}

fn stamp(passage: &mut Value, mark: Option<&Mark>) {
    if passage["basket"].is_object() {
        passage["basket"]["resume"] = mark.map(|m| json!({ "cueId": m.cue_id, "itemId": m.item_id, "index": m.index })).unwrap_or(Value::Null);
    }
}

/// 마지막으로 보낸 큐시트 순서
#[derive(Clone, Debug)]
pub struct Mark {
    pub cue_id: String,
    pub item_id: String,
    pub index: usize,
}

#[derive(Default)]
pub struct State {
    pub undo: Vec<Undo>,
    pub mark: Option<Mark>,
}

#[cfg(test)]
#[path = "basket_tests.rs"]
mod tests;
