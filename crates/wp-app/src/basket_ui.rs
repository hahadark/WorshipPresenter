//! 바구니: 주 화면 아래 서랍 [바구니 | 예배 시간표] (시안 docs/proposals/basket, 2026-11-30)
//!
//! - 담기: 끌어다 놓기 · 오른쪽 클릭 '바구니에 담기' · Ctrl+Shift+B (자료 모양 · 저장은 wp_core::basket)
//! - 한 번 누르기 = '다음'에 올림('누르면 바로 송출' 이면 송출), 두 번 누르기 = 바로 송출 (확인 · 경고 띠 없음)
//! - 칸을 큐시트 줄 사이로 끌면 그 자리에 끼움. 자막 칸은 줄 위에 놓아 '보낼 때 켜기'
//! - 서랍은 접고 · 높이를 바꾸고 · 떼어 띄울 수 있다 (설정 rsProLayout.drawer*)

use crate::app::{Act, App, Snap};
use crate::icons;
use crate::theme::{self, Weight, alpha, pal};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Align, Align2, Color32, Id, Key, Layout, Modifiers, Pos2, Rect, Response, Sense, Stroke, StrokeKind, UiBuilder, Vec2};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use wp_core::basket::{self, COMMON, SERVICE};
use wp_core::i18n::{tr, tr_args};

/// 끌고 있는 것 · 메뉴에서 고른 '담을 것'
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Src {
    /// 바구니 칸 (끼우기 · 차례 바꾸기)
    Tile(String),
    /// 큐시트 순서 (통째)
    Cue(usize),
    /// 뷰어(미리보기 · 송출 중)의 슬라이드 · 본문 목록의 절·가사 줄
    Slide { live: bool, k: usize },
    /// 순서의 k 번째 장 (전체 보기에서)
    ItemSlide { item: usize, k: usize },
    /// 검색 결과의 장절
    Verse(String),
    /// 라이브러리의 그림 · 영상 · 음악 · 카메라 · 찬송가 파일 (순서 모양)
    Item(Value),
    /// 찬양 라이브러리의 곡
    Song(String),
    /// 베들레헴 찬송가 (책, 장)
    Hymnal(String, i64),
    /// 자막(오버레이)
    Overlay(String),
}

/// 끌기에 싣는 것
#[derive(Clone, Debug)]
pub(crate) struct Payload {
    pub src: Src,
    pub label: String,
}

thread_local! {
    /// 메뉴 · 단축키에서 담아 달라고 한 것 (다음 처리 때 담는다 — 메뉴를 그리는 곳은 App 을 다 쓸 수 없다)
    static QUEUE: RefCell<Vec<(String, Src)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn request(scope: &str, src: Src) {
    QUEUE.with(|q| q.borrow_mut().push((scope.to_string(), src)));
}

/// 끌어 담을 수 있게: 줄 · 칸 응답에 끌기를 더한다 (누르기는 그대로)
pub(crate) fn drag_source(ui: &egui::Ui, resp: &Response, label: &str, src: impl FnOnce() -> Src) {
    let r = resp.interact(Sense::drag());
    if r.drag_started_by(egui::PointerButton::Primary) {
        egui::DragAndDrop::set_payload(ui.ctx(), Payload { src: src(), label: label.to_string() });
    }
}

/// 오른쪽 클릭 메뉴의 두 줄 '바구니에 담기 · 늘 쓰는 것에 담기'. 눌렀으면 true
pub(crate) fn menu_items(ui: &mut egui::Ui, src: impl FnOnce() -> Src) -> bool {
    let a = crate::ctx_ui::item(ui, "basket", Some("download"), &tr("바구니에 담기"), "Ctrl+Shift+B", true, false);
    let b = crate::ctx_ui::item(ui, "basket-common", None, &tr("늘 쓰는 것에 담기"), "", true, false);
    if a || b {
        request(if a { SERVICE } else { COMMON }, src());
    }
    a || b
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Basket,
    Timeline,
}

/// 이름 바꾸기 · 새 묶음 입력 창
#[derive(Clone, Debug)]
enum Ask {
    RenameTile(String),
    RenameGroup(String),
    NewGroup,
}

/// 칸 그림 (담은 것 + 지금 템플릿으로 만든 첫 장)
struct Thumb {
    key: String,
    slide: Option<Value>,
    count: usize,
    version: String,
    template: Value,
    missing: bool,
    at: f64,
}

#[derive(Default)]
pub(crate) struct BasketUi {
    /// 고른 칸 (Delete · F2 · 표시)
    pub selected: Option<String>,
    ask: Option<(Ask, String)>,
    thumbs: HashMap<String, Thumb>,
    /// 끌면서 서랍 머리 위에 머문 시각 (잠깐 머물면 바구니가 열림)
    pub(crate) hover_since: Option<f64>,
    /// 큐시트에 방금 끼운 순서 id (잠깐 고른 색)
    pub inserted: Option<(String, f64)>,
}

// ---------------------------------------------------------------- 설정 (rsProLayout)

fn layout_get(app: &App, key: &str) -> Value {
    app.core.lock().settings.get()["rsProLayout"][key].clone()
}

fn layout_set(app: &App, key: &str, v: Value) {
    let key = key.to_string();
    app.core.lock().settings.update(|d| {
        if !d["rsProLayout"].is_object() {
            d["rsProLayout"] = json!({});
        }
        d["rsProLayout"][&key] = v;
    });
}

/// 칸 그림 너비: 작게 | 보통 | 크게
fn tile_w(size: &str) -> f32 {
    match size {
        "s" => 96.0,
        "l" => 184.0,
        _ => 132.0,
    }
}

fn tile_h(w: f32, small: bool) -> f32 {
    w * 9.0 / 16.0 + if small { 20.0 } else { 36.0 }
}

const COL_HEAD: f32 = 22.0;
const PAD: f32 = 8.0;
const GAP: f32 = 8.0;
const PLUS_W: f32 = 36.0;

/// 칸 한 줄이 다 보이는 서랍 몸통 높이
pub(crate) fn body_height(size: &str) -> f32 {
    let w = tile_w(size);
    COL_HEAD + tile_h(w, size == "s") + PAD * 2.0
}

/// 종류 이름 (칸 아래 흐린 글) · 아이콘
fn kind_label(tile: &Value) -> (String, &'static str) {
    let k = basket::kind(tile);
    let one = basket::is_one_slide(tile);
    let (name, icon) = match k {
        "overlay" => ("자막", "type"),
        "camera" => ("카메라", "camera"),
        "image" => ("그림", "image"),
        "video" => ("영상", "clapperboard"),
        "audio" => ("음악", "volume-2"),
        "bible" => (if one { "성경 한 장" } else { "성경" }, "book-open"),
        "song" => (if one { "찬양 한 장" } else { "찬양" }, "music"),
        "hymn" => (if one { "PPT 한 쪽" } else { "PPT" }, "music-2"),
        "text" => ("공지", "megaphone"),
        "title" => ("제목", "tag"),
        "blank" => ("빈 화면", "square"),
        "slideshow" => ("슬라이드쇼", "images"),
        _ => ("순서", "square"),
    };
    (tr(name), icon)
}

// ---------------------------------------------------------------- 담기

impl App {
    /// 담을 것 → 칸 (복사본)
    fn basket_tile_from(&mut self, src: &Src) -> Result<Value, String> {
        let mut c = self.core.lock();
        match src {
            Src::Tile(id) => c.basket_find(id).map(|f| f.tile).ok_or_else(|| tr("바구니에 없는 칸입니다.")),
            Src::Cue(i) => c.basket_tile_of_cue(*i),
            Src::Slide { live, k } => {
                let d = if *live { c.pres.live.as_ref().map(|l| l.deck.clone()) } else { c.pres.preview.clone() };
                let d = d.ok_or_else(|| tr("담을 슬라이드가 없습니다."))?;
                if d.passage["itemType"] == "audio" {
                    return c.basket_tile_of_deck(&d);
                }
                c.basket_tile_of_slide(&d, *k)
            }
            Src::ItemSlide { item, k } => {
                let d = c.item_deck(*item)?;
                c.basket_tile_of_slide(&d, *k)
            }
            Src::Verse(r) => c.basket_tile_of_ref(r),
            Src::Item(v) => {
                let ty = v["type"].as_str().unwrap_or("");
                if ty.is_empty() {
                    return Err(tr("바구니에 담을 수 없는 것입니다."));
                }
                let mut it = wp_core::core::new_item(ty, v["title"].as_str().unwrap_or(""));
                wp_core::settings::merge_into(&mut it, v);
                Ok(basket::tile_of_item(&it))
            }
            Src::Song(id) => {
                let it = c.song_item(id).ok_or_else(|| tr("찬양을 찾을 수 없습니다."))?;
                let mut x = wp_core::core::new_item("song", it["title"].as_str().unwrap_or(""));
                wp_core::settings::merge_into(&mut x, &it);
                Ok(basket::tile_of_item(&x))
            }
            Src::Hymnal(book, number) => {
                let v = wp_core::hymnal::get(&c, book, *number)?;
                let (ty, patch) = if v["kind"] == "reading" {
                    ("text", json!({ "title": v["title"], "body": v["body"] }))
                } else {
                    ("song", json!({ "title": v["title"], "lyrics": v["lyrics"], "order": v["order"], "credit": v["credit"], "creditShow": "", "scoreUrl": v["score"] }))
                };
                let mut x = wp_core::core::new_item(ty, v["title"].as_str().unwrap_or(""));
                wp_core::settings::merge_into(&mut x, &patch);
                Ok(basket::tile_of_item(&x))
            }
            Src::Overlay(id) => c.basket_tile_of_overlay(id),
        }
    }

    /// 담기 (끌어 놓기 · 메뉴 · 단축키 · 파일). at 이 없으면 맨 끝
    pub(crate) fn basket_put(&mut self, scope: &str, src: &Src, at: Option<usize>) {
        if let Src::Tile(id) = src {
            if let Err(e) = self.core.lock().basket_move(id, scope, at) {
                self.core.lock().notify(e, "warn");
            }
            return;
        }
        let tile = self.basket_tile_from(src);
        let mut c = self.core.lock();
        let tile = match tile {
            Ok(t) => t,
            Err(e) => return c.notify(e, "warn"),
        };
        // 큐시트가 없으면 '늘 쓰는 것'에
        let (scope, moved) = if scope == SERVICE && c.cue.is_none() { (COMMON, true) } else { (scope, false) };
        let name = basket::name(&tile);
        let place = match scope {
            COMMON => tr("늘 쓰는 것"),
            SERVICE => tr("이번 예배"),
            g => c.basket_groups().into_iter().find(|x| x.0 == g).map(|x| x.1).unwrap_or_default(),
        };
        match c.basket_add(scope, tile, at) {
            Ok(id) => {
                let msg = if moved { tr_args("큐시트가 없어 '{1}'에 담았습니다: {2}", &[&place, &name]) } else { tr_args("'{1}'에 담았습니다: {2}", &[&place, &name]) };
                c.notify(msg, "ok");
                self.basket.selected = Some(id);
            }
            Err(e) => c.notify(e, "warn"),
        }
    }

    /// Ctrl+Shift+B: 지금 고른 것. 큐시트 줄을 고른 중이면 순서 통째, 아니면 '다음'(미리보기)의 지금 장
    pub(crate) fn basket_add_current(&mut self, ctx: &egui::Context) {
        let cue_focus = crate::cue_ui::nav_owner(ctx) == crate::cue_ui::Nav::Cue;
        let (pv, n) = {
            let c = self.core.lock();
            (c.pres.preview.as_ref().map(|d| (d.index, d.slides.len())), c.cue.as_ref().map(|q| q.items.len()).unwrap_or(0))
        };
        let sel = self.sel.filter(|i| *i < n);
        let src = match (cue_focus, sel, pv) {
            (true, Some(i), _) => Some(Src::Cue(i)),
            (_, _, Some((k, _))) => Some(Src::Slide { live: false, k }),
            (_, Some(i), None) => Some(Src::Cue(i)),
            _ => None,
        };
        match src {
            Some(s) => self.basket_put(SERVICE, &s, None),
            None => self.core.lock().notify(tr("담을 것을 먼저 고르세요 (큐시트 순서나 슬라이드)."), "info"),
        }
    }

    /// 탐색기 파일 → 칸 (그림 · 영상 · 음악 · PPT · txt)
    pub(crate) fn basket_add_files(&mut self, scope: &str, paths: &[std::path::PathBuf], at: Option<usize>) {
        use wp_core::dropfiles as df;
        let list = df::describe(paths);
        let files: Vec<_> = list.iter().filter(|d| df::is_cue_kind(d.kind)).collect();
        if files.is_empty() {
            self.core.lock().notify(tr("바구니에는 PPT·그림·영상·음악·txt 파일을 담습니다."), "info");
            return;
        }
        // 폴더 밖 파일도 예배당 화면에 보이게 '끌어다 놓은 파일' 로 기억
        let regs: Vec<std::path::PathBuf> = files.iter().map(|d| d.path.clone()).collect();
        self.core.lock().add_dropped_files(&regs);
        let items: Vec<Value> = files.iter().filter_map(|d| df::cue_item(d)).collect();
        for (k, it) in items.into_iter().enumerate() {
            self.basket_put(scope, &Src::Item(it), at.map(|a| a + k));
        }
    }

    fn basket_pick_files(&mut self, scope: &str) {
        if let Some(fs) = rfd::FileDialog::new().pick_files() {
            self.basket_add_files(scope, &fs, None);
        }
    }

    // ---------------------------------------------------------------- 누르기

    /// 지금 송출 중인 것의 표시 (바뀌었는지 비교용)
    fn live_mark(&self) -> Option<(i64, u64)> {
        let c = self.core.lock();
        c.pres.live.as_ref().map(|l| (l.sent_at, c.pres.version))
    }

    /// 송출이 일어났으면 다른 송출 길(App::apply)과 같은 '예배당 화면 꺼짐' 안내 (경고 띠 · 확인 창은 없다)
    fn basket_after_action(&mut self, before: Option<(i64, u64)>) {
        if self.live_mark() != before {
            self.warn_output_off_after_send();
        }
    }

    /// 한 번 누르기: '다음'에 올림 · 바로 송출 모드면 송출. 자막 · 음악은 바로 송출 모드에서만 켜고 끈다
    pub(crate) fn basket_single(&mut self, tile_id: &str) {
        let before = self.live_mark();
        self.basket.selected = Some(tile_id.to_string());
        let Some(f) = self.core.lock().basket_find(tile_id) else { return };
        let direct = self.core.lock().direct_mode();
        match basket::kind(&f.tile) {
            "overlay" => {
                if direct {
                    self.basket_double(tile_id, true);
                }
            }
            "audio" if direct => self.basket_double(tile_id, true),
            _ => {
                let r = self.core.lock().basket_preview(tile_id);
                if let Err(e) = r {
                    self.core.lock().notify(e, "warn");
                }
                self.basket_after_action(before);
            }
        }
    }

    /// 두 번 누르기: 바로 송출 (자막은 켜고 끄기, 음악은 틀기 · 멈춤)
    pub(crate) fn basket_double(&mut self, tile_id: &str, from_single: bool) {
        self.basket.selected = Some(tile_id.to_string());
        let Some(f) = self.core.lock().basket_find(tile_id) else { return };
        let kind = basket::kind(&f.tile).to_string();
        // 바로 송출 모드에서 두 번 누르면 첫 번째가 이미 켰다 — 다시 부르면 곧바로 꺼진다
        if !from_single && self.core.lock().direct_mode() && matches!(kind.as_str(), "overlay" | "audio") {
            return;
        }
        if kind == "audio" {
            let url = f.tile["item"]["file"].as_str().unwrap_or("").to_string();
            let stopped = crate::music_ui::MUSIC.with_borrow_mut(|m| {
                if m.url == url && m.playing() {
                    m.fade_out(1500);
                    true
                } else {
                    false
                }
            });
            if stopped {
                return;
            }
        }
        let before = self.live_mark();
        let r = if kind == "overlay" {
            self.core.lock().basket_toggle_overlay(tile_id).map(|_| ())
        } else {
            self.core.lock().basket_send(tile_id)
        };
        if let Err(e) = r {
            self.core.lock().notify(e, "warn");
        }
        self.basket_after_action(before);
    }

    /// Ctrl+Shift+1~9: 왼쪽부터 n 번째 칸을 '다음'에
    pub(crate) fn basket_slot(&mut self, n: usize) {
        let ids = self.basket_numbered();
        let Some(id) = ids.get(n) else {
            self.core.lock().notify(tr_args("바구니에 {1}번 칸이 없습니다.", &[&(n + 1)]), "info");
            return;
        };
        let id = id.clone();
        let Some(f) = self.core.lock().basket_find(&id) else { return };
        let direct = self.core.lock().direct_mode();
        if basket::kind(&f.tile) == "overlay" && !direct {
            self.basket.selected = Some(id);
            self.core.lock().notify(tr("자막 칸은 '다음'에 올리지 않습니다. 두 번 누르면 지금 화면 위에 켜고 끕니다."), "info");
            return;
        }
        self.basket_single(&id);
    }

    /// 번호가 붙는 칸 (늘 쓰는 것 → 고른 묶음, 아홉 개)
    fn basket_numbered(&self) -> Vec<String> {
        let group = self.basket_group();
        let c = self.core.lock();
        c.basket_tiles(COMMON).iter().chain(c.basket_tiles(&group).iter()).take(9).filter_map(|t| t["id"].as_str().map(String::from)).collect()
    }

    /// 오른쪽 칸에 보이는 묶음 (이번 예배 또는 더한 묶음)
    pub(crate) fn basket_group(&self) -> String {
        let g = layout_get(self, "drawerGroup").as_str().unwrap_or(SERVICE).to_string();
        if g != SERVICE && self.core.lock().basket_groups().iter().any(|x| x.0 == g) { g } else { SERVICE.to_string() }
    }

    // ---------------------------------------------------------------- 끼우기

    /// 고른 순서 다음(없으면 맨 끝)에 끼우기
    fn basket_insert_after_sel(&mut self, tile_id: &str) {
        let n = self.core.lock().cue.as_ref().map(|q| q.items.len()).unwrap_or(0);
        let at = self.sel.filter(|i| *i < n).map(|i| i + 1).unwrap_or(n);
        self.basket_insert_at(tile_id, at);
    }

    pub(crate) fn basket_insert_at(&mut self, tile_id: &str, at: usize) {
        let r = self.core.lock().basket_insert(tile_id, at);
        match r {
            Ok(at) => {
                let (id, name) = {
                    let c = self.core.lock();
                    let it = c.cue.as_ref().and_then(|q| q.items.get(at));
                    (it.and_then(|x| x["id"].as_str()).unwrap_or("").to_string(), it.and_then(|x| x["title"].as_str()).unwrap_or("").to_string())
                };
                // 고른 줄이 끼운 자리 뒤면 같은 순서를 계속 고름
                if let Some(s) = self.sel {
                    if s >= at {
                        self.sel = Some(s + 1);
                    }
                }
                self.edit = None;
                self.basket.inserted = Some((id, -1.0));
                self.core.lock().notify_act(tr_args("'{1}' 을(를) {2}번 자리에 끼웠습니다.", &[&name, &(at + 1)]), "ok", "undo");
            }
            Err(e) => self.core.lock().notify(e, "warn"),
        }
    }

    pub(crate) fn basket_drop_on_order(&mut self, tile_id: &str, i: usize) {
        let r = self.core.lock().basket_attach_overlay(tile_id, i);
        match r {
            Ok(title) => self.core.lock().notify_act(tr_args("'{1}' 순서를 보낼 때 이 자막을 켭니다.", &[&title]), "ok", "undo"),
            Err(e) => self.core.lock().notify(e, "warn"),
        }
    }

    pub(crate) fn basket_take_out(&mut self, tile_id: &str) {
        let name = self.core.lock().basket_remove(tile_id);
        if let Some(n) = name {
            self.core.lock().notify_act(tr_args("바구니에서 뺐습니다: {1}", &[&n]), "ok", "undo-basket");
        }
        if self.basket.selected.as_deref() == Some(tile_id) {
            self.basket.selected = None;
        }
    }

    // ---------------------------------------------------------------- 키

    /// 바구니 단축키. 다른 단축키보다 먼저 (egui 는 Ctrl+B 가 Ctrl+Shift+B 까지, Ctrl+1 이 Ctrl+Shift+1 까지 가져간다)
    pub(crate) fn basket_keys(&mut self, ctx: &egui::Context, st: &Value) {
        if crate::keys::pressed(ctx, st, "basketAdd", ADD_KEY) {
            self.basket_add_current(ctx);
        }
        if let Some(n) = take_slot_key(ctx) {
            self.basket_slot(n);
        }
        if crate::cue_ui::nav_owner(ctx) != crate::cue_ui::Nav::Basket || egui::Popup::is_any_open(ctx) {
            return;
        }
        let Some(id) = self.basket.selected.clone() else { return };
        let (del, f2, enter) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::Delete), i.consume_key(Modifiers::NONE, Key::F2), i.consume_key(Modifiers::NONE, Key::Enter)));
        if del {
            self.basket_take_out(&id);
        } else if f2 {
            self.basket_ask_rename(&id);
        } else if enter {
            self.basket_double(&id, false);
        }
    }

    fn basket_ask_rename(&mut self, id: &str) {
        if let Some(f) = self.core.lock().basket_find(id) {
            self.basket.ask = Some((Ask::RenameTile(id.to_string()), basket::name(&f.tile)));
        }
    }

    // ---------------------------------------------------------------- 서랍

    pub(crate) fn drawer_tab(&self) -> Tab {
        if layout_get(self, "drawerTab") == "timeline" { Tab::Timeline } else { Tab::Basket }
    }

    pub(crate) fn drawer_set_tab(&self, t: Tab) {
        layout_set(self, "drawerTab", json!(if t == Tab::Timeline { "timeline" } else { "basket" }));
    }

    /// 펼쳐져 있는가 (접기 단추는 이 실행 동안만. 처음에는 창 높이 760 이상이면 펼침 — 시간표와 같은 규칙)
    pub(crate) fn drawer_open(&self, ctx: &egui::Context) -> bool {
        let small = ctx.content_rect().height() < 760.0;
        ctx.data(|d| d.get_temp::<bool>(Id::new("pro-tl-open"))).unwrap_or(!small)
    }

    pub(crate) fn drawer_set_open(&self, ctx: &egui::Context, open: bool) {
        ctx.data_mut(|d| d.insert_temp(Id::new("pro-tl-open"), open));
    }

    pub(crate) fn drawer_floating(&self) -> bool {
        layout_get(self, "drawerFloat") == true
    }

    pub(crate) fn set_drawer_floating(&self, on: bool) {
        layout_set(self, "drawerFloat", json!(on));
    }

    /// 바구니 칸 크기 고르기 [작게 | 보통 | 크게] (도킹 머리에서도 공용)
    pub(crate) fn basket_size_controls(&mut self, ui: &mut egui::Ui) {
        let mut size = layout_get(self, "drawerSize").as_str().unwrap_or("m").to_string();
        let was = size.clone();
        let (a, b, c) = (tr("작게"), tr("보통"), tr("크게"));
        let (_, cells) = widgets::segmented_cells(ui, &mut size, &[("s".to_string(), a.as_str()), ("m".to_string(), b.as_str()), ("l".to_string(), c.as_str())], widgets::SegStyle::TINY);
        widgets::mark("basket-size-l", cells[2]);
        if size != was {
            layout_set(self, "drawerSize", json!(size));
            layout_set(self, "drawerH", Value::Null);
            ui.ctx().data_mut(|d| d.remove::<f32>(Id::new("basket-drawer-h")));
        }
    }

    /// 바구니 · 시간표 머리 요약 글 (도킹 머리에서도 공용)
    pub(crate) fn basket_summary_text(&self, s: &Snap, tab: Tab, open: bool, dragging: bool) -> String {
        match tab {
            Tab::Timeline => crate::timeline_ui::summary(self, s),
            Tab::Basket => {
                let c = self.core.lock();
                let (a, b) = (c.basket_tiles(COMMON).len(), c.basket_tiles(SERVICE).len());
                if dragging {
                    tr("놓으면 바구니에 담깁니다 · Esc 취소")
                } else if !open {
                    tr_args("늘 쓰는 것 {1} · 이번 예배 {2}", &[&a, &b])
                } else if a + b == 0 && c.basket_groups().is_empty() {
                    tr("아직 담긴 것이 없습니다")
                } else if c.direct_mode() {
                    tr("누르면 바로 송출 · 끌어서 큐시트에 끼우기")
                } else {
                    tr("누르면 '다음' · 두 번 누르면 송출 · 끌어서 큐시트에 끼우기")
                }
            }
        }
    }

    /// 아래 서랍 (prolayout 의 아래 판)
    pub(crate) fn drawer(&mut self, ui: &mut egui::Ui, s: &Snap, acts: &mut Vec<Act>) {
        if self.drawer_floating() {
            return;
        }
        let p = pal();
        let ctx = ui.ctx().clone();
        let tab = self.drawer_tab();
        let open = self.drawer_open(&ctx);
        let size = layout_get(self, "drawerSize").as_str().unwrap_or("m").to_string();
        let frame = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::ZERO);
        let resizable = open && tab == Tab::Basket;
        // 칸 크기마다 높이를 따로 기억 (크기를 바꾸면 그 크기에 맞는 높이로)
        let id = match (tab, open) {
            (Tab::Basket, true) => format!("pro-drawer-basket-{size}"),
            (Tab::Basket, false) => "pro-drawer-folded".to_string(),
            (Tab::Timeline, _) => "pro-timeline".to_string(),
        };
        let mut panel = egui::Panel::bottom(id).frame(frame).resizable(resizable);
        if resizable {
            let min = theme::HEAD_H + body_height("s");
            let max = (ui.available_height() * 0.62).max(min + 40.0);
            let saved = layout_get(self, "drawerH").as_f64().map(|h| h as f32);
            let def = saved.unwrap_or(theme::HEAD_H + body_height(&size)).clamp(min, max);
            panel = panel.default_size(def).size_range(min..=max);
        }
        let r = panel.show(ui, |ui| {
            ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().top() - 0.5, Stroke::new(1.0, p.edge));
            ui.spacing_mut().item_spacing.y = 0.0;
            self.drawer_head(ui, s, tab, open, false);
            if !open {
                return;
            }
            match tab {
                Tab::Timeline => self.timeline(ui, s),
                Tab::Basket => self.basket_body(ui, s, acts),
            }
        });
        // 끌어서 바꾼 높이 기억 (손을 놓을 때)
        if resizable {
            let h = r.response.rect.height();
            let hid = Id::new("basket-drawer-h");
            let seen = ctx.data(|d| d.get_temp::<f32>(hid));
            if seen.is_none() {
                ctx.data_mut(|d| d.insert_temp(hid, h));
            } else if seen.is_some_and(|x| (x - h).abs() > 3.0) && !ctx.input(|i| i.pointer.primary_down()) {
                ctx.data_mut(|d| d.insert_temp(hid, h));
                layout_set(self, "drawerH", json!(h.round()));
            }
        }
    }

    /// 머리 띠: [바구니 | 예배 시간표] · 안내 글 · [작게 | 보통 | 크게] · 떼어 띄우기 · 접기
    fn drawer_head(&mut self, ui: &mut egui::Ui, s: &Snap, tab: Tab, open: bool, floating: bool) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::HEAD_H), Sense::hover());
        ui.painter().rect_filled(hr, 0.0, p.head);
        ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0, p.edge));
        widgets::mark("basket-head", hr);
        // 끌면서 머리 위에 잠깐 머물면 바구니가 열린다
        let dragging = egui::DragAndDrop::has_payload_of_type::<Payload>(&ctx) || egui::DragAndDrop::has_payload_of_type::<usize>(&ctx);
        if dragging && (!open || tab != Tab::Basket) && ctx.pointer_latest_pos().is_some_and(|q| hr.contains(q)) {
            let now = ctx.input(|i| i.time);
            let since = *self.basket.hover_since.get_or_insert(now);
            if now - since > 0.45 {
                self.drawer_set_tab(Tab::Basket);
                self.drawer_set_open(&ctx, true);
                self.basket.hover_since = None;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            self.basket.hover_since = None;
        }
        let mut left = Rect::from_min_max(Pos2::new(hr.left() + theme::sp::PANE, hr.top()), hr.max);
        ui.scope_builder(UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Center)).id_salt("basket-head-tabs"), |ui| {
            let mut t = tab;
            let (a, b) = (tr("바구니"), tr("예배 시간표"));
            let (r, cells) = widgets::segmented_cells(ui, &mut t, &[(Tab::Basket, a.as_str()), (Tab::Timeline, b.as_str())], widgets::SegStyle::TINY);
            widgets::mark("drawer-tab-basket", cells[0]);
            widgets::mark("drawer-tab-timeline", cells[1]);
            if t != tab {
                self.drawer_set_tab(t);
                self.drawer_set_open(&ctx, true);
            } else if r.clicked() && !open {
                self.drawer_set_open(&ctx, true);
            }
            left.min.x = r.rect.right() + 10.0;
        });
        // 오른쪽 단추들
        let mut right_edge = hr.right() - 8.0;
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(left.min.x, hr.top()), Pos2::new(right_edge, hr.bottom()))).layout(Layout::right_to_left(Align::Center)).id_salt("basket-head-right"), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !floating {
                let fr = ui.add(Btn::icon_only(if open { "chevron-down" } else { "chevron-up" }).kind(Kind::Ghost).size(Size::Sm).height(22.0).tooltip(if open { tr("아래 서랍 접기") } else { tr("아래 서랍 펼치기") }));
                widgets::mark("pro-tl-fold", fr.rect);
                if fr.clicked() {
                    self.drawer_set_open(&ctx, !open);
                }
            }
            let label = if floating { tr("제자리에 붙이기") } else { tr("떼어 띄우기") };
            let fl = ui.add(Btn::icon_only(if floating { "panel-bottom" } else { "external-link" }).kind(Kind::Ghost).size(Size::Sm).height(22.0).tooltip(label));
            widgets::mark("drawer-float", fl.rect);
            if fl.clicked() {
                layout_set(self, "drawerFloat", json!(!floating));
            }
            if open && tab == Tab::Basket {
                let mut size = layout_get(self, "drawerSize").as_str().unwrap_or("m").to_string();
                let was = size.clone();
                let (a, b, c) = (tr("작게"), tr("보통"), tr("크게"));
                let (_, cells) = widgets::segmented_cells(ui, &mut size, &[("s".to_string(), a.as_str()), ("m".to_string(), b.as_str()), ("l".to_string(), c.as_str())], widgets::SegStyle::TINY);
                widgets::mark("basket-size-l", cells[2]);
                if size != was {
                    layout_set(self, "drawerSize", json!(size));
                    layout_set(self, "drawerH", Value::Null);
                    ui.ctx().data_mut(|d| d.remove::<f32>(Id::new("basket-drawer-h")));
                }
            }
            right_edge = ui.min_rect().left() - 8.0;
        });
        // 가운데 안내 글
        let text = match tab {
            Tab::Timeline => crate::timeline_ui::summary(self, s),
            Tab::Basket => {
                let c = self.core.lock();
                let (a, b) = (c.basket_tiles(COMMON).len(), c.basket_tiles(SERVICE).len());
                if dragging {
                    tr("놓으면 바구니에 담깁니다 · Esc 취소")
                } else if !open {
                    tr_args("늘 쓰는 것 {1} · 이번 예배 {2}", &[&a, &b])
                } else if a + b == 0 && c.basket_groups().is_empty() {
                    tr("아직 담긴 것이 없습니다")
                } else if c.direct_mode() {
                    tr("누르면 바로 송출 · 끌어서 큐시트에 끼우기")
                } else {
                    tr("누르면 '다음' · 두 번 누르면 송출 · 끌어서 큐시트에 끼우기")
                }
            }
        };
        let room = right_edge - left.min.x;
        if room > 20.0 {
            let (g, _) = widgets::elide(ui, &text, theme::Type::Small.font(), p.muted, room);
            ui.painter().galley(Pos2::new(left.min.x, hr.center().y - g.size().y / 2.0), g, p.muted);
        }
    }

    // ---------------------------------------------------------------- 몸통

    /// 바구니 몸통: 늘 쓰는 것 | [이번 예배 · 묶음 탭 · +]
    pub(crate) fn basket_body(&mut self, ui: &mut egui::Ui, s: &Snap, acts: &mut Vec<Act>) {
        let _ = acts;
        let p = pal();
        let area = ui.available_rect_before_wrap();
        let area = Rect::from_min_size(area.min, Vec2::new(area.width(), area.height().max(40.0)));
        ui.allocate_rect(area, Sense::hover());
        widgets::mark("basket-body", area);
        let ctx = ui.ctx().clone();
        // 누른 곳에 키보드 (Delete · F2 · Enter)
        if ctx.input(|i| i.pointer.any_pressed()) {
            if ui.rect_contains_pointer(area) {
                crate::cue_ui::nav_set(&ctx, crate::cue_ui::Nav::Basket);
            } else {
                crate::cue_ui::nav_release(&ctx, crate::cue_ui::Nav::Basket);
            }
        }
        crate::cue_ui::nav_touch(&ctx, crate::cue_ui::Nav::Basket);
        let size = layout_get(self, "drawerSize").as_str().unwrap_or("m").to_string();
        // 낮으면 '작게' 로 (작은 창)
        let size = if area.height() < body_height(&size) - 8.0 && area.height() < body_height("m") - 8.0 { "s".to_string() } else { size };
        let group = self.basket_group();
        let (common, right, groups) = {
            let c = self.core.lock();
            (c.basket_tiles(COMMON), c.basket_tiles(&group), c.basket_groups())
        };
        let empty = common.is_empty() && right.is_empty() && groups.is_empty() && self.core.lock().basket_tiles(SERVICE).is_empty();
        if empty {
            self.basket_empty(ui, area);
            crate::dnd::zone(crate::dnd::Zone::Basket(SERVICE.to_string()), area);
            return;
        }
        let w = tile_w(&size);
        // 왼쪽 '늘 쓰는 것' 폭: 담긴 칸 + 끝의 [+] 만큼, 반을 넘지 않게
        let need = if common.is_empty() { w * 1.6 } else { common.len() as f32 * (w + GAP) + PLUS_W + PAD * 2.0 + 4.0 };
        let lw = need.min((area.width() * 0.52).max(w + PAD * 2.0)).max((w * 1.6).min(area.width() * 0.5));
        let left = Rect::from_min_size(area.min, Vec2::new(lw, area.height()));
        let rest = Rect::from_min_max(Pos2::new(left.right() + 1.0, area.top()), area.max);
        ui.painter().vline(left.right() + 0.5, area.top() + 4.0..=area.bottom() - 4.0, Stroke::new(1.0, p.line));
        // 머리
        let lh = Rect::from_min_size(left.min, Vec2::new(left.width(), COL_HEAD));
        ui.painter().text(Pos2::new(lh.left() + PAD, lh.center().y + 2.0), Align2::LEFT_CENTER, tr("늘 쓰는 것"), theme::font(11.5, Weight::SemiBold), p.text2);
        let rh = Rect::from_min_size(rest.min, Vec2::new(rest.width(), COL_HEAD));
        self.basket_group_tabs(ui, rh, &group, &groups);
        let ncommon = common.len();
        self.basket_column(ui, s, Rect::from_min_max(Pos2::new(left.left(), lh.bottom()), left.max), COMMON, &common, &size, 0);
        self.basket_column(ui, s, Rect::from_min_max(Pos2::new(rest.left(), rh.bottom()), rest.max), &group, &right, &size, ncommon);
        crate::dnd::zone(crate::dnd::Zone::Basket(COMMON.to_string()), left);
        crate::dnd::zone(crate::dnd::Zone::Basket(group.clone()), rest);
        // 지워진 칸의 그림은 버린다
        if self.basket.thumbs.len() > 400 {
            self.basket.thumbs.clear();
        }
    }

    fn basket_empty(&mut self, ui: &mut egui::Ui, area: Rect) {
        let p = pal();
        let r = area.shrink(PAD);
        let hot = egui::DragAndDrop::has_payload_of_type::<Payload>(ui.ctx()) && ui.rect_contains_pointer(area);
        dashed(ui, r, if hot { p.focus } else { p.line2 });
        widgets::mark("basket-empty", r);
        let tall = r.height() > 86.0;
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink(4.0)).layout(Layout::top_down(Align::Center)).id_salt("basket-empty"), |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            ui.add_space(if tall { (r.height() - 82.0).max(0.0) / 2.0 } else { 2.0 });
            ui.add(egui::Label::new(theme::rich(tr("여기로 끌어다 놓으면 담깁니다"), 13.0, Weight::Regular, p.text2)).selectable(false));
            if tall {
                ui.add_space(4.0);
                ui.add(egui::Label::new(theme::rich(tr("또는 슬라이드 · 순서 · 라이브러리에서 오른쪽 클릭 → '바구니에 담기' (Ctrl+Shift+B)"), 12.0, Weight::Regular, p.muted)).selectable(false));
                ui.add_space(8.0);
            }
            let total = 250.0;
            ui.allocate_ui_with_layout(Vec2::new(total, 28.0), Layout::left_to_right(Align::Center), |ui| {
                let cam = ui.add(Btn::new(tr("카메라 담기")).icon("camera").size(Size::Sm).height(26.0));
                widgets::mark("basket-add-camera", cam.rect);
                egui::Popup::menu(&cam).show(|ui| self.basket_camera_menu(ui, SERVICE));
                let files = ui.add(Btn::new(tr("그림 · 영상 고르기…")).icon("image").size(Size::Sm).height(26.0));
                widgets::mark("basket-add-files", files.rect);
                if files.clicked() {
                    self.basket_pick_files(SERVICE);
                }
            });
        });
        self.basket_column_drop(ui, area, SERVICE, &[]);
    }

    fn basket_camera_menu(&mut self, ui: &mut egui::Ui, scope: &str) {
        ui.set_min_width(200.0);
        let cameras = crate::camscan::choices(&self.core.lock());
        let mut pick: Option<(String, String)> = None;
        if ui.button(tr("기본 카메라")).clicked() {
            pick = Some((String::new(), tr("기본 카메라")));
        }
        for c in &cameras {
            if ui.button(crate::camscan::display_name(c)).clicked() {
                pick = Some((c.device_id.clone(), c.label.clone()));
            }
        }
        if let Some((id, label)) = pick {
            ui.close();
            self.basket_put(scope, &Src::Item(json!({ "type": "camera", "title": label, "deviceId": id, "label": label, "fit": "cover" })), None);
        }
    }

    /// 오른쪽 칸 머리: [이번 예배] [묶음…] [+]
    fn basket_group_tabs(&mut self, ui: &mut egui::Ui, r: Rect, group: &str, groups: &[(String, String)]) {
        let p = pal();
        let mut tabs = vec![(SERVICE.to_string(), tr("이번 예배"))];
        tabs.extend(groups.iter().cloned());
        let mut pick: Option<String> = None;
        let mut op: Option<(&'static str, String)> = None;
        let mut dropped: Option<Src> = None;
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(Vec2::new(PAD, 0.0))).layout(Layout::left_to_right(Align::Center)).id_salt("basket-groups"), |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (id, name)) in tabs.iter().enumerate() {
                let on = id == group;
                let g = ui.painter().layout_no_wrap(name.clone(), theme::font(11.5, if on { Weight::SemiBold } else { Weight::Regular }), if on { p.text } else { p.muted });
                let (tr_, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 18.0), Sense::click());
                if on {
                    ui.painter().rect_filled(tr_, theme::cr(theme::Rad::Sm), p.sel);
                } else if resp.hovered() {
                    ui.painter().rect_filled(tr_, theme::cr(theme::Rad::Sm), p.hover);
                }
                ui.painter().galley(tr_.center() - g.size() / 2.0, g, p.text);
                widgets::mark(&format!("basket-group-{i}"), tr_);
                if resp.clicked() {
                    pick = Some(id.clone());
                }
                // 칸 · 큐시트 줄을 탭 위에 놓으면 그 묶음 끝으로
                let (ours, cue) = (egui::DragAndDrop::payload::<Payload>(ui.ctx()), egui::DragAndDrop::payload::<usize>(ui.ctx()));
                if (ours.is_some() || cue.is_some()) && ui.rect_contains_pointer(tr_) {
                    ui.painter().rect_stroke(tr_, theme::cr(theme::Rad::Sm), Stroke::new(1.5, p.focus), StrokeKind::Inside);
                    if ui.input(|i| i.pointer.any_released()) {
                        dropped = ours.map(|x| x.src.clone()).or_else(|| cue.map(|i| Src::Cue(*i)));
                        egui::DragAndDrop::clear_payload(ui.ctx());
                        op = Some(("drop", id.clone()));
                    }
                }
                resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    crate::ctx_ui::head(ui, &tr_args("묶음 '{1}'", &[name]));
                    let own = id != SERVICE;
                    if own && crate::ctx_ui::item(ui, "group-rename", Some("pencil"), &tr("이름 바꾸기"), "", true, false) {
                        op = Some(("rename", id.clone()));
                    }
                    if own && crate::ctx_ui::item(ui, "group-left", None, &tr("왼쪽으로"), "", i > 1, false) {
                        op = Some(("left", id.clone()));
                    }
                    if own && crate::ctx_ui::item(ui, "group-right", None, &tr("오른쪽으로"), "", i + 1 < tabs.len(), false) {
                        op = Some(("right", id.clone()));
                    }
                    if crate::ctx_ui::item(ui, "group-clear", None, &tr("묶음 비우기"), "", true, false) {
                        op = Some(("clear", id.clone()));
                    }
                    if own && crate::ctx_ui::item(ui, "group-del", Some("trash-2"), &tr("묶음 지우기"), "", true, true) {
                        op = Some(("delete", id.clone()));
                    }
                    ui.separator();
                    if crate::ctx_ui::item(ui, "group-new", Some("plus"), &tr("새 묶음…"), "", true, false) {
                        op = Some(("new", String::new()));
                    }
                });
            }
            let add = ui.add(Btn::icon_only("plus").kind(Kind::Ghost).size(Size::Sm).height(18.0).tooltip(tr("묶음 더하기 (모든 큐시트에서 보입니다)")));
            widgets::mark("basket-group-add", add.rect);
            if add.clicked() {
                op = Some(("new", String::new()));
            }
        });
        if let Some(g) = pick {
            layout_set(self, "drawerGroup", json!(g));
        }
        match op {
            Some(("new", _)) => self.basket.ask = Some((Ask::NewGroup, String::new())),
            Some(("rename", id)) => {
                let n = groups.iter().find(|g| g.0 == id).map(|g| g.1.clone()).unwrap_or_default();
                self.basket.ask = Some((Ask::RenameGroup(id), n));
            }
            Some(("left", id)) => self.core.lock().basket_group_shift(&id, -1),
            Some(("right", id)) => self.core.lock().basket_group_shift(&id, 1),
            Some(("clear", id)) => {
                let mut c = self.core.lock();
                c.basket_clear(&id);
                c.notify_act(tr("묶음을 비웠습니다."), "ok", "undo-basket");
            }
            Some(("delete", id)) => {
                let mut c = self.core.lock();
                c.basket_group_delete(&id);
                c.notify_act(tr("묶음을 지웠습니다."), "ok", "undo-basket");
            }
            Some(("drop", id)) => {
                if let Some(src) = dropped {
                    self.basket_put(&id, &src, None);
                }
            }
            _ => {}
        }
    }

    /// 한 칸(열): 칸들 + 끝의 [+]
    #[allow(clippy::too_many_arguments)]
    fn basket_column(&mut self, ui: &mut egui::Ui, s: &Snap, r: Rect, scope: &str, tiles: &[Value], size: &str, first_no: usize) {
        let w = tile_w(size);
        let small = size == "s";
        let h = tile_h(w, small);
        let rows = ((r.height() - PAD + GAP) / (h + GAP)).floor().max(1.0) as usize;
        let mut rects: Vec<(String, Rect)> = vec![];
        ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(("basket-col", scope)), |ui| {
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            let area = if rows > 1 { egui::ScrollArea::vertical() } else { egui::ScrollArea::horizontal() };
            area.id_salt(("basket-scroll", scope)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 2, bottom: 2 }).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(GAP, GAP);
                    let mut body = |app: &mut App, ui: &mut egui::Ui| {
                        for (i, t) in tiles.iter().enumerate() {
                            let no = (first_no + i < 9).then_some(first_no + i + 1);
                            let rect = app.basket_tile(ui, s, t, w, small, no);
                            rects.push((t["id"].as_str().unwrap_or("").to_string(), rect));
                        }
                        let (pr, resp) = ui.allocate_exact_size(Vec2::new(if tiles.is_empty() { w } else { PLUS_W }, w * 9.0 / 16.0), Sense::click());
                        let p = pal();
                        dashed(ui, pr, if resp.hovered() { p.focus } else { p.line2 });
                        icons::paint(ui, Rect::from_center_size(pr.center(), Vec2::splat(16.0)), "plus", p.muted);
                        widgets::mark(&format!("basket-plus-{scope}"), pr);
                        let resp = resp.on_hover_text(tr("담기 …"));
                        egui::Popup::menu(&resp).show(|ui| {
                            ui.set_min_width(220.0);
                            if ui.button(tr("지금 고른 것 담기")).clicked() {
                                ui.close();
                                let pv = app.core.lock().pres.preview.as_ref().map(|d| d.index);
                                match (pv, app.sel) {
                                    (Some(k), _) => app.basket_put(scope, &Src::Slide { live: false, k }, None),
                                    (None, Some(i)) => app.basket_put(scope, &Src::Cue(i), None),
                                    _ => app.core.lock().notify(tr("담을 것을 먼저 고르세요 (큐시트 순서나 슬라이드)."), "info"),
                                }
                            }
                            ui.menu_button(tr("카메라"), |ui| app.basket_camera_menu(ui, scope));
                            if ui.button(tr("그림 · 영상 고르기…")).clicked() {
                                ui.close();
                                app.basket_pick_files(scope);
                            }
                        });
                    };
                    if rows > 1 {
                        ui.horizontal_wrapped(|ui| body(self, ui));
                    } else {
                        ui.horizontal_top(|ui| body(self, ui));
                    }
                });
            });
        });
        self.basket_column_drop(ui, r.expand2(Vec2::new(0.0, COL_HEAD / 2.0)).intersect(Rect::from_min_max(Pos2::new(r.left(), r.top()), r.max)), scope, &rects);
    }

    /// 열 위에 끌어 놓기: 자리 표시 → 담기(또는 옮기기)
    fn basket_column_drop(&mut self, ui: &mut egui::Ui, r: Rect, scope: &str, rects: &[(String, Rect)]) {
        let ctx = ui.ctx().clone();
        let ours = egui::DragAndDrop::payload::<Payload>(&ctx);
        let cue = egui::DragAndDrop::payload::<usize>(&ctx);
        if ours.is_none() && cue.is_none() {
            return;
        }
        if !ui.rect_contains_pointer(r) {
            return;
        }
        let Some(q) = ctx.pointer_latest_pos() else { return };
        // 놓일 자리: 같은 줄에서 가운데보다 왼쪽인 첫 칸 앞, 윗줄 아래면 다음 줄
        let at = rects.iter().position(|(_, t)| (q.y <= t.bottom() + GAP && q.x < t.center().x) || q.y < t.top() - GAP / 2.0).unwrap_or(rects.len());
        let p = pal();
        ui.painter().rect_stroke(r.shrink(1.0), theme::cr(theme::Rad::Md), Stroke::new(1.5, p.focus), StrokeKind::Inside);
        let mark = if let Some((_, t)) = rects.get(at) {
            Some((t.left() - GAP / 2.0, t.top(), t.bottom()))
        } else {
            rects.last().map(|(_, t)| (t.right() + GAP / 2.0, t.top(), t.bottom()))
        };
        if let Some((x, a, b)) = mark {
            ui.painter().vline(x, a..=b, Stroke::new(theme::LINE_EMPH, p.focus));
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if !ctx.input(|i| i.pointer.any_released()) {
            return;
        }
        // take_payload 는 형식이 달라도 지우므로 실린 형식을 보고 꺼낸다
        if ours.is_some() {
            if let Some(pl) = egui::DragAndDrop::take_payload::<Payload>(&ctx) {
                self.basket_put(scope, &pl.src, Some(at));
            }
        } else if let Some(i) = egui::DragAndDrop::take_payload::<usize>(&ctx) {
            self.basket_put(scope, &Src::Cue(*i), Some(at));
        }
    }

    fn basket_thumb(&mut self, ctx: &egui::Context, tile: &Value) -> (Option<Value>, usize, String, Value, bool) {
        let id = tile["id"].as_str().unwrap_or("").to_string();
        let now = ctx.input(|i| i.time);
        let key = {
            let c = self.core.lock();
            format!("{}|{}|{}", tile["item"], c.settings.get()["activeTemplates"]["main"], c.version_id())
        };
        // 파일이 없어졌는지 · 템플릿을 고쳤는지는 3초마다 다시 본다
        let fresh = self.basket.thumbs.get(&id).is_some_and(|t| t.key == key && now - t.at < 3.0);
        if !fresh {
            let t = if tile["overlay"].is_object() {
                let missing = self.core.lock().basket_missing(tile).is_some();
                Thumb { key, slide: None, count: 1, version: String::new(), template: Value::Null, missing, at: now }
            } else {
                let mut c = self.core.lock();
                let missing = c.basket_missing(tile).is_some();
                let kind = basket::kind(tile);
                let deck = if missing || matches!(kind, "audio" | "camera" | "video") { None } else { c.basket_deck_of(tile).ok() };
                match deck {
                    Some(d) => {
                        let tpl = c.template_for_deck("main", Some(&d));
                        let version = d.passage["versionName"].as_str().unwrap_or("").to_string();
                        Thumb { key, count: d.slides.len(), slide: d.slides.into_iter().next(), version, template: tpl, missing, at: now }
                    }
                    None => Thumb { key, slide: None, count: 1, version: String::new(), template: Value::Null, missing, at: now },
                }
            };
            self.basket.thumbs.insert(id.clone(), t);
        }
        let t = &self.basket.thumbs[&id];
        (t.slide.clone(), t.count, t.version.clone(), t.template.clone(), t.missing)
    }

    /// 칸 하나. 돌려주는 것: 자리
    fn basket_tile(&mut self, ui: &mut egui::Ui, s: &Snap, tile: &Value, w: f32, small: bool, no: Option<usize>) -> Rect {
        let p = pal();
        let id = tile["id"].as_str().unwrap_or("").to_string();
        let th = w * 9.0 / 16.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, tile_h(w, small)), Sense::click_and_drag());
        widgets::mark(&format!("basket-tile-{}", basket::name(tile)), rect);
        if !ui.is_rect_visible(rect) {
            return rect;
        }
        let ctx = ui.ctx().clone();
        let kind = basket::kind(tile).to_string();
        let (slide, count, version, tpl, missing) = self.basket_thumb(&ctx, tile);
        let pic = Rect::from_min_size(rect.min, Vec2::new(w, th));
        // 송출 중(빨강) · '다음'(노랑) · 고름(회색)
        let live_here = if kind == "overlay" {
            self.core.lock().basket_overlay_on(tile)
        } else if kind == "audio" {
            let url = tile["item"]["file"].as_str().unwrap_or("");
            crate::music_ui::MUSIC.with_borrow(|m| !url.is_empty() && m.url == url && m.playing())
        } else {
            s.live.as_ref().is_some_and(|l| l.visible && l.deck.passage["basket"]["tile"] == id.as_str())
        };
        let next_here = !live_here && s.preview_mode && s.preview.as_ref().is_some_and(|d| d.passage["basket"]["tile"] == id.as_str());
        let selected = self.basket.selected.as_deref() == Some(id.as_str());
        if selected || resp.hovered() {
            ui.painter().rect_filled(rect.expand(3.0), theme::cr(theme::Rad::Md), if selected { p.sel } else { p.hover });
        }
        // 여러 장: 겹친 모양
        if count > 1 {
            for k in [2.0_f32, 1.0] {
                let back = pic.translate(Vec2::new(k * 2.0, -k * 2.0));
                ui.painter().rect(back, theme::cr(theme::Rad::Sm), p.raised, Stroke::new(1.0, p.line2), StrokeKind::Inside);
            }
        }
        ui.painter().rect_filled(pic, theme::cr(theme::Rad::Sm), Color32::BLACK);
        if kind == "overlay" {
            overlay_picture(ui, pic, &tile["overlay"]);
        } else if let Some(sl) = slide.as_ref().filter(|x| !matches!(x["kind"].as_str(), Some("camera" | "video"))) {
            let c = crate::paint::Ctx { web_dir: &self.web_dir, data_dir: &self.data_dir };
            // 자리를 차지하지 않는 자식 ui 에 그린다 (칸 간격이 벌어지지 않게)
            let mut child = ui.new_child(UiBuilder::new().max_rect(pic));
            child.set_clip_rect(pic.intersect(ui.clip_rect()));
            crate::paint::paint_slide(&child, &c, pic.shrink(1.0), Some(sl), &tpl, &version, true, false, false);
        } else {
            ui.painter().rect_filled(pic, theme::cr(theme::Rad::Sm), theme::mix(p.panel, 60.0, p.raised));
            let icon = kind_label(tile).1;
            icons::paint(ui, Rect::from_center_size(pic.center() - Vec2::new(0.0, if small { 0.0 } else { 6.0 }), Vec2::splat((th * 0.34).min(28.0))), icon, p.text2);
            // 카메라는 어느 카메라인지(장치 이름) — 칸 이름과 다를 수 있다
            let label = tile["item"]["label"].as_str().unwrap_or("");
            if !small && !label.is_empty() {
                let (g, _) = widgets::elide(ui, label, theme::font(10.5, Weight::SemiBold), p.text2, w - 12.0);
                ui.painter().galley(Pos2::new(pic.center().x - g.size().x / 2.0, pic.bottom() - 19.0), g, p.text2);
            }
        }
        if missing {
            ui.painter().rect_filled(pic, theme::cr(theme::Rad::Sm), alpha(p.panel, 0.82));
            ui.painter().text(pic.center(), Align2::CENTER_CENTER, tr("파일 없음"), theme::font(12.0, Weight::SemiBold), p.warn);
        }
        // 종류 아이콘 · 장 수
        let chip = Rect::from_min_size(Pos2::new(pic.left() + 4.0, pic.bottom() - 20.0), Vec2::splat(16.0));
        ui.painter().rect_filled(chip, theme::cr(theme::Rad::Sm), alpha(Color32::BLACK, 0.7));
        icons::paint(ui, chip.shrink(2.5), kind_label(tile).1, Color32::from_gray(230));
        if count > 1 {
            let g = ui.painter().layout_no_wrap(tr_args("{1}장", &[&count]), theme::font(10.0, Weight::SemiBold), Color32::WHITE);
            let br = Rect::from_min_size(Pos2::new(pic.right() - g.size().x - 12.0, pic.bottom() - 20.0), Vec2::new(g.size().x + 8.0, 16.0));
            ui.painter().rect_filled(br, theme::cr(theme::Rad::Sm), alpha(Color32::BLACK, 0.7));
            ui.painter().galley(br.center() - g.size() / 2.0, g, Color32::WHITE);
        }
        let border = if live_here {
            Stroke::new(3.0, p.live)
        } else if next_here {
            Stroke::new(2.5, p.next)
        } else {
            Stroke::new(1.0, if resp.hovered() { p.focus } else { p.line2 })
        };
        ui.painter().rect_stroke(pic, theme::cr(theme::Rad::Sm), border, StrokeKind::Inside);
        // 이름 · 종류 · 번호
        let name = basket::name(tile);
        let badge_w = if no.is_some() { 20.0 } else { 0.0 };
        let y = pic.bottom() + 3.0;
        let name = if name.is_empty() { kind_label(tile).0 } else { name };
        let (g, _) = widgets::elide(ui, &name, theme::font(11.5, Weight::Medium), p.text, w - 4.0 - if small { badge_w } else { 0.0 });
        ui.painter().galley(Pos2::new(rect.left() + 2.0, y), g, p.text);
        let y2 = if small { y } else { y + 16.0 };
        if !small {
            let (sub, color) = if live_here {
                (tr(if kind == "overlay" { "켜짐" } else if kind == "audio" { "재생 중" } else { "송출 중" }), p.live_text)
            } else {
                (kind_label(tile).0, p.muted2)
            };
            let (g, _) = widgets::elide(ui, &sub, theme::font(10.5, Weight::Regular), color, w - 4.0 - badge_w);
            ui.painter().galley(Pos2::new(rect.left() + 2.0, y2), g, color);
        }
        if let Some(n) = no {
            let br = Rect::from_min_size(Pos2::new(rect.right() - 16.0, y2), Vec2::new(14.0, 13.0));
            ui.painter().rect_stroke(br, theme::cr(theme::Rad::Xs), Stroke::new(1.0, p.line2), StrokeKind::Inside);
            ui.painter().text(br.center(), Align2::CENTER_CENTER, n.to_string(), theme::font(9.5, Weight::SemiBold), p.muted);
        }
        // 끌기: 큐시트에 끼우기 · 차례 바꾸기
        if resp.drag_started_by(egui::PointerButton::Primary) {
            egui::DragAndDrop::set_payload(&ctx, Payload { src: Src::Tile(id.clone()), label: name.clone() });
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let mut tip = name.clone();
        if let Some(n) = no {
            tip.push_str(&format!("  (Ctrl+Shift+{n})"));
        }
        if missing {
            if let Some(path) = self.core.lock().basket_missing(tile) {
                tip.push_str(&format!("\n{}", tr_args("파일이 없습니다: {1}", &[&path])));
            }
        } else {
            tip.push('\n');
            tip.push_str(&tr(match kind.as_str() {
                "overlay" => "두 번 누르면 지금 화면 위에 켜고 끕니다",
                "audio" => "두 번 누르면 틀기 · 멈춤 (화면은 그대로)",
                _ => "두 번 누르면 바로 송출",
            }));
        }
        // 한 번 · 두 번
        match widgets::click2(ui, ("basket-tile", id.as_str()), &resp) {
            widgets::Click::Single => self.basket_single(&id),
            widgets::Click::Double => self.basket_double(&id, false),
            widgets::Click::None => {}
        }
        self.basket_tile_menu(&resp, tile);
        resp.on_hover_text(tip);
        rect
    }

    fn basket_tile_menu(&mut self, resp: &Response, tile: &Value) {
        let id = tile["id"].as_str().unwrap_or("").to_string();
        let kind = basket::kind(tile).to_string();
        let mut op: Option<(&'static str, String)> = None;
        resp.context_menu(|ui| {
            ui.set_min_width(250.0);
            crate::ctx_ui::head(ui, &basket::name(tile));
            let (found, groups) = {
                let c = self.core.lock();
                (c.basket_find(&id), c.basket_groups())
            };
            let scope = found.map(|f| f.scope).unwrap_or_default();
            let send = match kind.as_str() {
                "overlay" => tr("켜기 · 끄기"),
                "audio" => tr("틀기 · 멈춤"),
                _ => tr("바로 송출"),
            };
            if crate::ctx_ui::item(ui, "tile-send", Some("play"), &send, &tr("더블클릭"), true, false) {
                op = Some(("send", String::new()));
            }
            if kind != "overlay" && crate::ctx_ui::item(ui, "tile-next", None, &tr("다음에 올리기"), &tr("클릭"), true, false) {
                op = Some(("next", String::new()));
            }
            if kind != "overlay" && crate::ctx_ui::item(ui, "tile-insert", Some("file-plus"), &tr("큐시트에 끼우기 (고른 순서 다음)"), "", true, false) {
                op = Some(("insert", String::new()));
            }
            ui.separator();
            if crate::ctx_ui::item(ui, "tile-rename", Some("pencil"), &tr("이름 바꾸기"), "F2", true, false) {
                op = Some(("rename", String::new()));
            }
            if scope != COMMON && crate::ctx_ui::item(ui, "tile-common", None, &tr("늘 쓰는 것으로 옮기기"), "", true, false) {
                op = Some(("move", COMMON.to_string()));
            }
            if scope != SERVICE && crate::ctx_ui::item(ui, "tile-service", None, &tr("이번 예배로 옮기기"), "", true, false) {
                op = Some(("move", SERVICE.to_string()));
            }
            if !groups.is_empty() {
                ui.menu_button(tr("다른 묶음으로 옮기기"), |ui| {
                    for (g, n) in groups.iter().filter(|g| g.0 != scope) {
                        if ui.button(n).clicked() {
                            op = Some(("move", g.clone()));
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            if crate::ctx_ui::item(ui, "tile-remove", Some("trash-2"), &tr("바구니에서 빼기"), "Delete", true, true) {
                op = Some(("remove", String::new()));
            }
        });
        match op {
            Some(("send", _)) => self.basket_double(&id, true),
            Some(("next", _)) => {
                let r = self.core.lock().basket_preview(&id);
                if let Err(e) = r {
                    self.core.lock().notify(e, "warn");
                }
            }
            Some(("insert", _)) => self.basket_insert_after_sel(&id),
            Some(("rename", _)) => self.basket_ask_rename(&id),
            Some(("move", to)) => self.basket_put(&to, &Src::Tile(id), None),
            Some(("remove", _)) => self.basket_take_out(&id),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- 큐시트 줄 위에 놓기

    /// 큐시트 순서 줄: 바구니 칸을 끌고 오면 끼울 자리에 흰 선 + 꼬리표 (줄의 위 절반 = 앞, 아래 절반 = 뒤)
    pub(crate) fn basket_cue_row_drop(&mut self, ui: &egui::Ui, r: &Response, i: usize, items: &[Value]) {
        let ctx = ui.ctx().clone();
        let Some(pl) = egui::DragAndDrop::payload::<Payload>(&ctx) else { return };
        let Src::Tile(tile_id) = &pl.src else { return };
        if !ui.rect_contains_pointer(r.rect) {
            return;
        }
        let Some(q) = ctx.pointer_latest_pos() else { return };
        let Some(f) = self.core.lock().basket_find(tile_id) else { return };
        let p = pal();
        let title = |k: usize| items.get(k).map(|it| it["title"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| tr(crate::center_ui::type_name(it["type"].as_str().unwrap_or(""))))).unwrap_or_default();
        let overlay = basket::kind(&f.tile) == "overlay";
        let released = ctx.input(|i| i.pointer.any_released());
        let label;
        let at = if q.y < r.rect.center().y { i } else { i + 1 };
        if overlay {
            ui.painter().rect_stroke(r.rect, 0.0, Stroke::new(theme::LINE_EMPH, p.focus), StrokeKind::Inside);
            label = tr_args("{1} {2} 을(를) 보낼 때 이 자막 켜기", &[&(i + 1), &title(i)]);
        } else {
            let y = if at == i { r.rect.top() } else { r.rect.bottom() };
            let line = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("basket-insert-line")));
            line.hline(r.rect.x_range(), y, Stroke::new(theme::LINE_EMPH, p.focus));
            line.circle(Pos2::new(r.rect.left() + 5.0, y), 3.5, p.panel, Stroke::new(theme::LINE_EMPH, p.focus));
            widgets::mark("basket-insert-line", Rect::from_min_max(Pos2::new(r.rect.left(), y - 1.0), Pos2::new(r.rect.right(), y + 1.0)));
            label = if at == 0 { tr("맨 앞에 끼움") } else { tr_args("{1} {2} 다음에 끼움", &[&at, &title(at - 1)]) };
        }
        tag(&ctx, q + Vec2::new(18.0, -30.0), &label);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if released && egui::DragAndDrop::take_payload::<Payload>(&ctx).is_some() {
            if overlay {
                self.basket_drop_on_order(tile_id, i);
            } else {
                self.basket_insert_at(tile_id, at);
            }
        }
    }

    /// 순서 줄 아래 빈 자리에 놓으면 맨 끝에
    pub(crate) fn basket_cue_end_drop(&mut self, ui: &egui::Ui, area: Rect, n: usize) {
        let ctx = ui.ctx().clone();
        let Some(pl) = egui::DragAndDrop::payload::<Payload>(&ctx) else { return };
        let Src::Tile(tile_id) = &pl.src else { return };
        if area.height() < 4.0 || !ui.rect_contains_pointer(area) {
            return;
        }
        let p = pal();
        ui.painter().hline(area.x_range(), area.top() + 1.0, Stroke::new(theme::LINE_EMPH, p.focus));
        if let Some(q) = ctx.pointer_latest_pos() {
            tag(&ctx, q + Vec2::new(18.0, -30.0), &tr("맨 끝에 끼움"));
        }
        if ctx.input(|i| i.pointer.any_released()) && egui::DragAndDrop::take_payload::<Payload>(&ctx).is_some() {
            self.basket_insert_at(tile_id, n);
        }
    }

    /// 큐시트에 방금 끼운 순서면 true (2초 동안 고른 색)
    pub(crate) fn basket_just_inserted(&mut self, ctx: &egui::Context, item_id: &str) -> bool {
        let now = ctx.input(|i| i.time);
        let Some((id, at)) = &mut self.basket.inserted else { return false };
        if *at < 0.0 {
            *at = now;
        }
        if now - *at > 2.5 {
            self.basket.inserted = None;
            return false;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        id == item_id
    }
}

/// 화면을 다 그린 뒤: 담기 요청 처리 · 떼어 띄운 서랍 · 이름 입력 창 · 끄는 동안 손 옆 이름표
pub(crate) fn finish(app: &mut App, ctx: &egui::Context, s: &Snap, acts: &mut Vec<Act>) {
    for (scope, src) in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
        app.basket_put(&scope, &src, None);
        ctx.request_repaint();
    }
    if app.drawer_floating() {
        let mut open = true;
        widgets::float_window(ctx, "basket-drawer", tr("바구니"), [760.0, 250.0]).open(&mut open).keep_on_outside().resizable(true).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let tab = app.drawer_tab();
            app.drawer_head(ui, s, tab, true, true);
            match tab {
                Tab::Timeline => app.timeline(ui, s),
                Tab::Basket => app.basket_body(ui, s, acts),
            }
        });
        if !open {
            layout_set(app, "drawerFloat", json!(false));
        }
    }
    ask_window(app, ctx);
    if let Some(pl) = egui::DragAndDrop::payload::<Payload>(ctx) {
        if let Some(q) = ctx.pointer_latest_pos() {
            tag(ctx, q + Vec2::new(14.0, 6.0), &pl.label);
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
    }
}

fn ask_window(app: &mut App, ctx: &egui::Context) {
    let Some((ask, mut text)) = app.basket.ask.take() else { return };
    let title = match ask {
        Ask::RenameTile(_) => tr("칸 이름 바꾸기"),
        Ask::RenameGroup(_) => tr("묶음 이름 바꾸기"),
        Ask::NewGroup => tr("새 묶음"),
    };
    let mut open = true;
    let mut ok = false;
    let mut cancel = false;
    widgets::float_window(ctx, "basket-ask", title, [320.0, 100.0]).open(&mut open).keep_on_outside().resizable(false).show(ctx, |ui| {
        let hint = if matches!(ask, Ask::NewGroup) { tr("예: 성탄절 · 청년 예배") } else { String::new() };
        let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(f32::INFINITY));
        widgets::mark("basket-ask-text", r.rect);
        if ui.memory(|m| m.focused().is_none()) {
            r.request_focus();
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            ok = true;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let b = ui.add(Btn::new(tr("확인")).kind(Kind::Primary));
            widgets::mark("basket-ask-ok", b.rect);
            ok |= b.clicked();
            cancel = ui.add(Btn::new(tr("취소"))).clicked();
        });
    });
    if ok && !text.trim().is_empty() {
        let mut c = app.core.lock();
        match ask {
            Ask::RenameTile(id) => c.basket_rename(&id, &text),
            Ask::RenameGroup(id) => c.basket_group_rename(&id, &text),
            Ask::NewGroup => match c.basket_group_new(&text) {
                Ok(id) => {
                    drop(c);
                    layout_set(app, "drawerGroup", json!(id));
                }
                Err(e) => c.notify(e, "warn"),
            },
        }
    } else if open && !cancel {
        app.basket.ask = Some((ask, text));
    }
}

/// 손 옆 작은 꼬리표
fn tag(ctx: &egui::Context, at: Pos2, text: &str) {
    let p = pal();
    let pt = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new(("basket-tag", at.x as i32, at.y as i32))));
    let g = pt.layout_no_wrap(text.chars().take(60).collect(), theme::Type::Body.font(), p.text);
    let r = Rect::from_min_size(at, g.size() + Vec2::new(18.0, 10.0));
    pt.rect(r, theme::cr(theme::Rad::Md), p.raised, Stroke::new(theme::LINE, p.line2), StrokeKind::Inside);
    pt.galley(r.min + Vec2::new(9.0, 5.0), g, p.text);
}

fn dashed(ui: &egui::Ui, r: Rect, color: Color32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    ui.painter().extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, color), 4.0, 3.0));
}

/// 자막 칸 그림: 바둑판 위에 자막 글
fn overlay_picture(ui: &egui::Ui, r: Rect, o: &Value) {
    let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    pt.rect_filled(r, 0.0, Color32::from_gray(44));
    let step = 8.0;
    let (nx, ny) = ((r.width() / step).ceil() as i32, (r.height() / step).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 0 {
                pt.rect_filled(Rect::from_min_size(r.min + Vec2::new(x as f32 * step, y as f32 * step), Vec2::splat(step)), 0.0, Color32::from_gray(58));
            }
        }
    }
    let s = |k: &str| o[k].as_str().unwrap_or("").to_string();
    let (a, b) = match o["type"].as_str().unwrap_or("") {
        "clock" => ("12:00".to_string(), String::new()),
        "countdown" => ("05:00".to_string(), String::new()),
        "logo" => (tr("로고"), String::new()),
        "name" => (s("text"), s("sub")),
        _ => (s("text"), String::new()),
    };
    let a = if a.is_empty() { s("name") } else { a };
    let g = pt.layout(a, theme::font((r.height() * 0.16).clamp(9.0, 14.0), Weight::Bold), Color32::WHITE, r.width() - 14.0);
    let g2 = (!b.is_empty()).then(|| pt.layout_no_wrap(b, theme::font((r.height() * 0.12).clamp(8.0, 11.0), Weight::Regular), Color32::from_gray(210)));
    let h = g.size().y + g2.as_ref().map(|g| g.size().y).unwrap_or(0.0);
    let top = r.center().y - h / 2.0;
    let w = g.size().x.max(g2.as_ref().map(|g| g.size().x).unwrap_or(0.0));
    let box_ = Rect::from_min_size(Pos2::new(r.center().x - w / 2.0 - 6.0, top - 3.0), Vec2::new(w + 12.0, h + 6.0));
    pt.rect_filled(box_, 2.0, Color32::from_black_alpha(200));
    let gh = g.size().y;
    pt.galley(Pos2::new(r.center().x - w / 2.0, top), g, Color32::WHITE);
    if let Some(g2) = g2 {
        pt.galley(Pos2::new(r.center().x - w / 2.0, top + gh), g2, Color32::from_gray(210));
    }
}

/// 담기 기본 단축키 (설정 shortcuts.basketAdd)
pub(crate) const ADD_KEY: &str = "Ctrl+Shift+B";

/// Ctrl+Shift+1~9 (자판마다 Shift+숫자가 다른 글자로 오므로 자판의 자리(physical key)도 본다) → 0~8
fn take_slot_key(ctx: &egui::Context) -> Option<usize> {
    const NUMS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    ctx.input_mut(|i| {
        let mut hit = None;
        i.events.retain(|e| {
            if hit.is_none() {
                if let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = e {
                    if modifiers.command && modifiers.shift && !modifiers.alt {
                        if let Some(n) = NUMS.iter().position(|k| physical_key.as_ref() == Some(k)).or_else(|| NUMS.iter().position(|k| k == key)) {
                            hit = Some(n);
                            return false;
                        }
                    }
                }
            }
            true
        });
        hit
    })
}

/// 점검용 --input "2.0 move 100 200; 2.2 down; 2.4 move 300 400; 3.0 up; 4.0 rdown; 4.1 rup"
/// (앞 숫자 = 켠 뒤 초, 좌표 = 창 안 점). 숨은 데스크톱에서 끌기 · 두 번 누르기 화면을 찍을 때. 인자가 없으면 아무것도 안 함
pub(crate) fn inject_test_input(ctx: &egui::Context, raw: &mut egui::RawInput) {
    type Step = (f64, String, Option<Pos2>);
    static SCRIPT: once_cell::sync::Lazy<Vec<Step>> = once_cell::sync::Lazy::new(|| {
        let a: Vec<String> = std::env::args().collect();
        let Some(s) = a.iter().position(|x| x == "--input").and_then(|i| a.get(i + 1)) else { return vec![] };
        s.split(';')
            .filter_map(|part| {
                let w: Vec<&str> = part.split_whitespace().collect();
                let at = w.first()?.parse().ok()?;
                let pos = (w.len() >= 4).then(|| Pos2::new(w[2].parse().unwrap_or(0.0), w[3].parse().unwrap_or(0.0)));
                Some((at, w.get(1)?.to_string(), pos))
            })
            .collect()
    });
    static STATE: parking_lot::Mutex<(usize, Option<std::time::Instant>, Option<Pos2>)> = parking_lot::Mutex::new((0, None, None));
    if SCRIPT.is_empty() {
        return;
    }
    let mut st = STATE.lock();
    let t0 = *st.1.get_or_insert_with(std::time::Instant::now);
    // 한 프레임에 한 단계 (누름과 놓음이 같은 프레임에 겹치지 않게)
    if let Some((at, kind, pos)) = SCRIPT.get(st.0) {
        if t0.elapsed().as_secs_f64() >= *at {
            if let Some(p) = pos {
                st.2 = Some(*p);
            }
            let p = st.2.unwrap_or(Pos2::ZERO);
            let button = |b, pressed| egui::Event::PointerButton { pos: p, button: b, pressed, modifiers: Default::default() };
            match kind.as_str() {
                "move" => raw.events.push(egui::Event::PointerMoved(p)),
                "down" => raw.events.push(button(egui::PointerButton::Primary, true)),
                "up" => raw.events.push(button(egui::PointerButton::Primary, false)),
                "rdown" => raw.events.push(button(egui::PointerButton::Secondary, true)),
                "rup" => raw.events.push(button(egui::PointerButton::Secondary, false)),
                _ => {}
            }
            st.0 += 1;
        }
    }
    if st.0 < SCRIPT.len() {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
}
