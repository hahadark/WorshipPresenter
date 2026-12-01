//! 화면 구성 단추 줄 (OBS 장면처럼, 시안 docs/proposals/ai-chat-and-scenes 5 · 6절, 사관님 확정 2026-11-30)
//!
//! 보기 판(다음 · 송출 중 뷰어) 바로 아래. 단추마다 작은 그림 · 이름 · 단축키(Ctrl+1~9).
//! - 바꿀 출력은 줄 머리에서 고른다 (기본: 방송(OBS)).
//! - '미리 보고 바꾸기'(기본 켜짐): 누른 구성은 노랑 '다음 구성' 칸에만 올라가고 [전환](Shift+F9)을 눌러야 나간다.
//!   끄면 누르는 즉시 바뀐다 (리모컨 카드와 같은 동작).
//! - 바꾼 구성은 다음 순서로 넘어가면 원래대로 ('지금 한 번'). '고정' 을 켠 사람만 순서가 넘어가도 남는다.
//! - 송출 중인 구성 = 빨강 테두리, 다음 구성 = 노랑 테두리 (빨강 = 송출 중 · 노랑 = 다음 규칙).
//! - 만든 구성이 하나도 없으면 줄을 그리지 않는다 (2.2.0 화면 그대로).
//! 코어는 wp_core::scenectl (scene_bar · scene_stage · scene_take · scene_switch).

use crate::app::{App, Snap};
use crate::paint;
use crate::theme::{self, pal, Weight};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Align, Color32, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, Vec2};
use serde_json::{json, Value};
use wp_core::i18n::{tr, tr_args};
use wp_core::scenectl;

/// 머리 줄 높이
pub(crate) const HEAD_H: f32 = 28.0;
/// 단추 그림 크기 (16:9)
const THUMB: Vec2 = Vec2::new(112.0, 63.0);
/// 펼친 줄 전체 높이 (머리 + 단추 + 이름)
pub(crate) const OPEN_H: f32 = HEAD_H + THUMB.y + 30.0;

/// 단축키 기본값 (설정 shortcuts.sceneSlot1~9 · sceneTake)
pub(crate) fn slot_key(n: usize) -> String {
    format!("Ctrl+{n}")
}
pub(crate) const TAKE_KEY: &str = "Shift+F9";

/// 한 프레임에 그릴 것 (코어 잠금 한 번에 모음)
struct View {
    bar: scenectl::SceneBar,
    /// (id, 이름, 그릴 구성)
    tiles: Vec<(String, String, Value)>,
    live_id: String,
    stage: Option<(String, String)>,
    pinned: bool,
    transition: Value,
    out_name: String,
    outs: Vec<(String, String)>,
    keys: Vec<String>,
    take_key: String,
}

/// 줄을 그릴지 (만든 구성이 있을 때만) · 높이
pub(crate) fn height(app: &App) -> f32 {
    let c = app.core.lock();
    let s = c.settings.get();
    if !s["scenes"].as_array().is_some_and(|a| !a.is_empty()) {
        return 0.0;
    }
    if scenectl::scene_bar(s).folded { HEAD_H } else { OPEN_H }
}

impl App {
    fn scene_bar_view(&self) -> View {
        let c = self.core.lock();
        let s = c.settings.get();
        let bar = scenectl::scene_bar(s);
        let draw_out = if bar.output == "all" { "overlay".to_string() } else { bar.output.clone() };
        let live = c.pres.live.as_ref().map(|l| &l.deck);
        let tiles = bar
            .ids
            .iter()
            .map(|id| {
                let name = scenectl::scene_name(s, id);
                let sc = match wp_core::scenes::find_scene(s, id) {
                    Some(sc) => c.effective_scene_for(&sc, &draw_out, live),
                    None => json!({ "id": wp_core::scenes::FULL }),
                };
                (id.clone(), name, sc)
            })
            .collect();
        let live_id = c.scene_choice(&draw_out, true).0;
        let stage = c.b.scene_stage.clone();
        let tid = stage.as_ref().map(|x| x.1.clone()).unwrap_or_else(|| live_id.clone());
        let mut outs: Vec<(String, String)> = c.output_list().into_iter().map(|(id, n)| (id.clone(), if id == "main" || id == "overlay" { tr(&n) } else { n })).collect();
        outs.push(("all".into(), tr("모두")));
        let out_name = outs.iter().find(|o| o.0 == bar.output).map(|o| o.1.clone()).unwrap_or_else(|| bar.output.clone());
        let st = json!({ "shortcuts": s["shortcuts"].clone() });
        let keys = (1..=scenectl::BAR_MAX).map(|n| crate::keys::label(&st, &format!("sceneSlot{n}"), &slot_key(n))).collect();
        View { pinned: c.scene_pinned(&draw_out), transition: c.scene_transition_for(&draw_out, &tid), take_key: crate::keys::label(&st, "sceneTake", TAKE_KEY), bar, tiles, live_id, stage, out_name, outs, keys }
    }

    /// 단추 줄 (rect 안에 그림). 보기 판이 부른다
    pub(crate) fn scene_bar_ui(&mut self, ui: &mut egui::Ui, s: &Snap, rect: Rect) {
        let p = pal();
        let v = self.scene_bar_view();
        widgets::mark("scene-bar", rect);
        ui.painter().rect_filled(rect, 0.0, p.panel);
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, p.edge));
        // ---- 머리 줄
        let head = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEAD_H));
        let mut fold = None;
        let mut set: Option<(&'static str, Value)> = None;
        let mut open_editor = false;
        let mut detach_toggle = false;
        let detached = self.workspace.state.visible(wp_core::workspace::Pane::SceneBar);
        let locked = self.workspace.state.locked;
        ui.scope_builder(UiBuilder::new().max_rect(head.shrink2(Vec2::new(8.0, 2.0))).layout(Layout::left_to_right(Align::Center)).id_salt("scene-bar-head"), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let r = ui.add(Btn::new(tr("화면 구성")).icon(if v.bar.folded { "chevron-right" } else { "chevron-down" }).size(Size::Sm).kind(Kind::Ghost)).on_hover_text(tr("단추 줄 접기 · 펴기 (오른쪽 클릭: 독립 패널로 떼기)"));
            widgets::mark("scene-bar-fold", r.rect);
            if r.clicked() {
                fold = Some(!v.bar.folded);
            }
            r.context_menu(|ui| {
                ui.add_enabled_ui(!locked, |ui| {
                    let lbl = if detached { tr("보기 판 아래로 붙이기") } else { tr("독립 패널로 떼기") };
                    if ui.button(lbl).clicked() {
                        detach_toggle = true;
                        ui.close();
                    }
                });
            });
            // 바꿀 출력
            let mut out = v.bar.output.clone();
            let items: Vec<(String, &str)> = v.outs.iter().map(|(k, n)| (k.clone(), n.as_str())).collect();
            let r = widgets::segmented_with(ui, &mut out, &items, widgets::SegStyle::TINY).on_hover_text(tr("단추 줄이 바꿀 출력"));
            widgets::mark("scene-bar-output", r.rect);
            if out != v.bar.output {
                set = Some(("output", json!(out)));
            }
            if v.bar.folded {
                let cur = v.tiles.iter().find(|t| t.0 == v.live_id).map(|t| t.1.clone()).unwrap_or_else(|| scenectl::scene_name(&json!({}), &v.live_id));
                ui.add(egui::Label::new(theme::rich(tr_args("지금: {1}", &[&cur]), 11.5, Weight::Regular, p.muted)).truncate().selectable(false));
                return;
            }
            let r = ui.add(Btn::new(tr("미리 보고 바꾸기")).size(Size::Sm).selected(v.bar.studio).tooltip(tr("켜면 단추가 '다음 구성' 에만 올리고 [전환] 으로 내보냅니다. 끄면 누르는 즉시 바뀝니다.")));
            widgets::mark("scene-bar-studio", r.rect);
            if r.clicked() {
                set = Some(("studio", json!(!v.bar.studio)));
            }
            let r = ui.add(Btn::new(tr("고정")).icon("lock").size(Size::Sm).selected(v.bar.pin).tooltip(tr("켜면 바꾼 구성이 다음 순서로 넘어가도 남습니다 (순서마다 정한 구성보다 먼저). 끄면 바로 풀립니다.")));
            widgets::mark("scene-bar-pin", r.rect);
            if r.clicked() {
                set = Some(("pin", json!(!v.bar.pin)));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.add(Btn::new(tr("구성 편집…")).size(Size::Sm).kind(Kind::Ghost));
                if r.clicked() {
                    open_editor = true;
                }
                let hint = if v.pinned { tr("고정 중 — 순서마다 정한 구성을 쓰지 않는 중") } else { tr_args("{1} 올리기 · {2} 전환", &[&format!("Ctrl+1~{}", v.tiles.len().clamp(1, 9)), &v.take_key]) };
                ui.add(egui::Label::new(theme::rich(hint, 11.0, Weight::Regular, p.muted)).truncate().selectable(false));
            });
        });
        if let Some(f) = fold {
            set = Some(("folded", json!(f)));
        }
        if open_editor {
            crate::track_c::open_menu_id(self, "c:scenes");
        }
        if detach_toggle {
            self.workspace.state.toggle(wp_core::workspace::Pane::SceneBar);
        }
        if v.bar.folded {
            if let Some((k, val)) = set {
                self.scene_bar_set(k, val);
            }
            return;
        }
        // ---- 단추 · 다음 구성 칸
        let body = Rect::from_min_max(Pos2::new(rect.left(), head.bottom()), rect.max);
        let stage_w = if v.bar.studio { 190.0_f32.min(body.width() * 0.4) } else { 0.0 };
        let tiles_r = Rect::from_min_max(body.min, Pos2::new(body.right() - stage_w, body.bottom()));
        let mut press: Option<(usize, &'static str)> = None;
        let c = paint::Ctx { web_dir: &self.web_dir, data_dir: &self.data_dir };
        let tpl = match v.bar.output.as_str() {
            "main" => &s.tpl_main,
            "overlay" | "all" => &s.tpl_overlay,
            o => s.extra_views.iter().find(|x| x.id == o).map(|x| &x.tpl_live).unwrap_or(&s.tpl_overlay),
        };
        let live_deck = s.live.as_ref().map(|l| &l.deck);
        let slide = live_deck.and_then(|d| d.slides.get(d.index));
        let version = live_deck.map(|d| d.passage["versionName"].as_str().unwrap_or("").to_string()).unwrap_or_default();
        let names = |id: &str| s.source_names.iter().find(|(k, _)| k == id).map(|(_, n)| n.clone()).unwrap_or_else(|| id.to_string());
        ui.scope_builder(UiBuilder::new().max_rect(tiles_r).id_salt("scene-bar-tiles"), |ui| {
            ui.set_clip_rect(tiles_r.intersect(ui.clip_rect()));
            egui::ScrollArea::horizontal().id_salt("scene-bar-scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (k, (id, name, sc)) in v.tiles.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(THUMB.x, THUMB.y + 28.0), Sense::click());
                        widgets::mark(&format!("scene-tile-{}", k + 1), r);
                        let thumb = Rect::from_min_size(r.min + Vec2::new(0.0, 4.0), THUMB);
                        ui.painter().rect_filled(thumb, theme::cr(theme::Rad::Sm), Color32::BLACK);
                        paint::paint_scene(ui, &c, thumb.shrink(2.0), sc, slide, tpl, &version, s.live.as_ref().is_none_or(|l| l.visible), s.logo, s.hide_bg, &names);
                        let is_live = *id == v.live_id && s.live.is_some();
                        let is_next = v.stage.as_ref().is_some_and(|x| x.1 == *id);
                        let (col, w) = if is_live { (p.live, 2.0) } else if is_next { (p.next, 2.0) } else if resp.hovered() { (p.text2, 1.0) } else { (p.line, 1.0) };
                        ui.painter().rect_stroke(thumb, theme::cr(theme::Rad::Sm), Stroke::new(w, col), StrokeKind::Inside);
                        if is_live || is_next {
                            let tag = if is_live { tr("송출 중") } else { tr("다음") };
                            let g = ui.painter().layout_no_wrap(tag, theme::font(10.0, Weight::SemiBold), if is_live { Color32::WHITE } else { p.on_accent });
                            let tr_ = Rect::from_min_size(Pos2::new(thumb.right() - g.size().x - 10.0, thumb.top() + 3.0), g.size() + Vec2::new(6.0, 2.0));
                            ui.painter().rect_filled(tr_, 2.0, if is_live { p.live } else { p.next });
                            ui.painter().galley(tr_.min + Vec2::new(3.0, 1.0), g, Color32::WHITE);
                        }
                        let name_y = thumb.bottom() + 3.0;
                        let key = v.keys.get(k).cloned().unwrap_or_default();
                        let kg = ui.painter().layout_no_wrap(key.clone(), theme::font(10.0, Weight::Regular), p.muted);
                        let room = (THUMB.x - kg.size().x - 6.0).max(20.0);
                        let (ng, _) = widgets::elide(ui, name, theme::font(11.5, Weight::Regular), p.text, room);
                        ui.painter().galley(Pos2::new(r.left(), name_y), ng, p.text);
                        ui.painter().galley(Pos2::new(r.right() - kg.size().x, name_y + 1.0), kg, p.muted);
                        let resp = resp.on_hover_text(if v.bar.studio { tr_args("{1} — 누르면 다음 구성에 올림 ({2}), [전환] 으로 내보냄", &[name, &key]) } else { tr_args("{1} — 누르면 바로 바꿈 ({2})", &[name, &key]) });
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            press = Some((k, "press"));
                        }
                        resp.context_menu(|ui| {
                            if ui.button(tr("다음 구성에 올리기")).clicked() {
                                press = Some((k, "stage"));
                                ui.close();
                            }
                            if ui.button(tr("바로 바꾸기")).clicked() {
                                press = Some((k, "now"));
                                ui.close();
                            }
                            if ui.button(tr("고정해서 바꾸기")).clicked() {
                                press = Some((k, "pin"));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(tr("구성 편집…")).clicked() {
                                open_editor = true;
                                ui.close();
                            }
                            if ui.button(tr("단추 줄 설정…")).clicked() {
                                crate::scenebar_ui::open_settings();
                                ui.close();
                            }
                            if ui.button(tr("단추 줄에서 빼기")).clicked() {
                                press = Some((k, "remove"));
                                ui.close();
                            }
                        });
                    }
                    if v.tiles.len() <= 1 {
                        ui.add(egui::Label::new(theme::rich(tr("화면 → 화면 구성 편집… 에서 만든 구성이 여기에 단추로 생깁니다."), 11.5, Weight::Regular, p.muted)).wrap());
                    }
                });
            });
        });
        // ---- 다음 구성 칸 (미리 보고 바꾸기)
        let mut take = false;
        let mut unstage = false;
        if stage_w > 0.0 {
            let sr = Rect::from_min_max(Pos2::new(tiles_r.right(), body.top()), body.max).shrink2(Vec2::new(6.0, 4.0));
            widgets::mark("scene-bar-stage", sr);
            let staged = v.stage.as_ref().filter(|x| x.0 == v.bar.output);
            ui.painter().rect_stroke(sr, theme::cr(theme::Rad::Sm), Stroke::new(if staged.is_some() { 2.0 } else { 1.0 }, if staged.is_some() { p.next } else { p.line }), StrokeKind::Inside);
            ui.scope_builder(UiBuilder::new().max_rect(sr.shrink(7.0)).layout(Layout::top_down(Align::Min)).id_salt("scene-bar-stage-in"), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                match staged {
                    Some((_, id)) => {
                        let name = v.tiles.iter().find(|t| t.0 == *id).map(|t| t.1.clone()).unwrap_or_else(|| scenectl::scene_name(self.core.lock().settings.get(), id));
                        ui.add(egui::Label::new(theme::rich(tr_args("다음 구성 · {1}", &[&name]), 11.5, Weight::SemiBold, p.next)).truncate().selectable(false));
                        ui.horizontal(|ui| {
                            let r = ui.add(Btn::new(tr("전환")).kbd(v.take_key.clone()).size(Size::Sm).kind(Kind::Primary));
                            widgets::mark("scene-bar-take", r.rect);
                            if r.clicked() {
                                take = true;
                            }
                            let r = ui.add(Btn::icon_only("x").size(Size::Sm).kind(Kind::Ghost).tooltip(tr("다음 구성 내리기")));
                            if r.clicked() {
                                unstage = true;
                            }
                        });
                        let kind = v.transition["type"].as_str().unwrap_or("move");
                        let kname = scenectl::KINDS.iter().find(|k| k.0 == kind).map(|k| tr(k.1)).unwrap_or_default();
                        let ms = v.transition["ms"].as_i64().unwrap_or(0);
                        let t = if kind == "cut" { kname } else { format!("{kname} {:.1}{}", ms as f64 / 1000.0, tr("초")) };
                        ui.add(egui::Label::new(theme::rich(tr_args("{1} 만 바뀝니다 · {2}", &[&v.out_name, &t]), 10.5, Weight::Regular, p.muted)).wrap());
                    }
                    None => {
                        ui.add(egui::Label::new(theme::rich(tr("다음 구성"), 11.5, Weight::SemiBold, p.muted)).selectable(false));
                        ui.add(egui::Label::new(theme::rich(tr("단추를 누르면 여기에 올라가고, [전환] 을 눌러야 나갑니다."), 10.5, Weight::Regular, p.muted)).wrap());
                    }
                }
                ui.add(egui::Label::new(theme::rich(if v.bar.pin { tr("고정: 순서가 넘어가도 남습니다.") } else { tr("순서가 넘어가면 원래대로.") }, 10.5, Weight::Regular, p.muted)).wrap());
            });
        }
        // ---- 적용 (그리기를 마친 뒤 코어에)
        if let Some((k, val)) = set {
            self.scene_bar_set(k, val);
        }
        if open_editor {
            crate::track_c::open_menu_id(self, "c:scenes");
        }
        if detach_toggle {
            self.workspace.state.toggle(wp_core::workspace::Pane::SceneBar);
        }
        if take {
            self.scene_take_ui();
        }
        if unstage {
            self.core.lock().scene_unstage();
        }
        if let Some((k, how)) = press {
            let id = v.tiles.get(k).map(|t| t.0.clone()).unwrap_or_default();
            let mut c = self.core.lock();
            let r = match how {
                "press" => c.scene_bar_press(k).map(|_| ()),
                "stage" => c.scene_stage(&v.bar.output, &id).map(|_| ()),
                "now" => c.scene_switch(&v.bar.output, &id, false).map(|_| ()),
                "pin" => c.scene_switch(&v.bar.output, &id, true).map(|_| ()),
                "remove" => {
                    let ids: Vec<String> = v.bar.ids.iter().filter(|x| **x != id).cloned().collect();
                    c.set_scene_bar("ids", json!(ids))
                }
                _ => Ok(()),
            };
            if let Err(e) = r {
                c.notify(e.to_string(), "warn");
            }
        }
    }

    fn scene_bar_set(&self, k: &str, v: Value) {
        let mut c = self.core.lock();
        if let Err(e) = c.set_scene_bar(k, v) {
            c.notify(e.to_string(), "warn");
        }
    }

    /// [전환] · Shift+F9
    pub(crate) fn scene_take_ui(&self) {
        let mut c = self.core.lock();
        if let Err(e) = c.scene_take(None) {
            c.notify(e.to_string(), "info");
        }
    }

    /// Ctrl+1~9
    pub(crate) fn scene_slot_ui(&self, slot: usize) {
        let mut c = self.core.lock();
        if !c.settings.get()["scenes"].as_array().is_some_and(|a| !a.is_empty()) {
            return; // 만든 구성이 없으면 듣지 않음 (단추 줄도 없음)
        }
        if let Err(e) = c.scene_bar_press(slot) {
            c.notify(e.to_string(), "info");
        }
    }
}

// ---------------- 단추 줄 설정 창 (화면 → 화면 구성 단추 줄…) ----------------

static OPEN: crate::uistate::Global<bool> = crate::uistate::Global::new(|| false);

pub(crate) fn open_settings() {
    *OPEN.lock() = true;
}

pub(crate) fn handle_menu(id: &str) -> bool {
    if id == "c:scenebar" {
        if !crate::ai_ui::dry() {
            open_settings();
        }
        return true;
    }
    false
}

pub(crate) fn settings_window(app: &mut App, ctx: &egui::Context) {
    let mut open = *OPEN.lock();
    if !open {
        return;
    }
    let (bar, all, outs) = {
        let c = app.core.lock();
        let s = c.settings.get();
        let mut all: Vec<(String, String)> = vec![(wp_core::scenes::FULL.into(), tr("전체 화면 (기본)"))];
        all.extend(c.scenes().iter().map(|x| (x["id"].as_str().unwrap_or("").to_string(), x["name"].as_str().unwrap_or("").to_string())));
        let mut outs: Vec<(String, String)> = c.output_list().into_iter().map(|(id, n)| (id.clone(), if id == "main" || id == "overlay" { tr(&n) } else { n })).collect();
        outs.push(("all".into(), tr("모두")));
        (scenectl::scene_bar(s), all, outs)
    };
    let mut ids = bar.ids.clone();
    let mut changed: Vec<(&'static str, Value)> = vec![];
    crate::widgets_win::window(ctx, "scenebar", tr("화면 구성 단추 줄"), [420.0, 460.0]).open(&mut open).show(ctx, |ui| {
        let p = pal();
        crate::widgets::group_head(ui, &tr("단추 줄에 넣을 구성 · 차례 = 단축키"));
        let mut mv: Option<(usize, i64)> = None;
        for (k, id) in ids.clone().iter().enumerate() {
            ui.horizontal(|ui| {
                let name = all.iter().find(|a| a.0 == *id).map(|a| a.1.clone()).unwrap_or_default();
                ui.label(theme::rich(format!("Ctrl+{}", k + 1), 11.0, Weight::Regular, p.muted));
                ui.label(name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Btn::icon_only("x").size(Size::Sm).tooltip(tr("빼기"))).clicked() {
                        mv = Some((k, 0));
                    }
                    if ui.add(Btn::icon_only("arrow-down").size(Size::Sm).enabled(k + 1 < ids.len())).clicked() {
                        mv = Some((k, 1));
                    }
                    if ui.add(Btn::icon_only("arrow-up").size(Size::Sm).enabled(k > 0)).clicked() {
                        mv = Some((k, -1));
                    }
                });
            });
        }
        if let Some((k, d)) = mv {
            if d == 0 {
                ids.remove(k);
            } else {
                let j = (k as i64 + d) as usize;
                ids.swap(k, j);
            }
            changed.push(("ids", json!(ids)));
        }
        let rest: Vec<&(String, String)> = all.iter().filter(|a| !ids.contains(&a.0)).collect();
        if !rest.is_empty() && ids.len() < scenectl::BAR_MAX {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::rich(tr("더하기:"), 11.5, Weight::Regular, p.muted));
                for (id, name) in rest {
                    if ui.add(Btn::new(name.clone()).icon("plus").size(Size::Sm)).clicked() {
                        let mut v = ids.clone();
                        v.push(id.clone());
                        changed.push(("ids", json!(v)));
                    }
                }
            });
        }
        crate::widgets::group_head(ui, &tr("단추를 누르면"));
        let mut studio = bar.studio;
        ui.radio_value(&mut studio, true, tr("다음 구성에 올리고 [전환] 으로 내보냄 (미리 보고 바꾸기)"));
        ui.radio_value(&mut studio, false, tr("바로 바꿈"));
        if studio != bar.studio {
            changed.push(("studio", json!(studio)));
        }
        crate::widgets::group_head(ui, &tr("바꾼 구성은"));
        let mut pin = bar.pin;
        ui.radio_value(&mut pin, false, tr("다음 순서로 넘어가면 원래대로 (지금 한 번)"));
        ui.radio_value(&mut pin, true, tr("다시 바꿀 때까지 유지 (고정 — 순서마다 정한 구성보다 먼저)"));
        if pin != bar.pin {
            changed.push(("pin", json!(pin)));
        }
        crate::widgets::group_head(ui, &tr("바꿀 출력"));
        let mut out = bar.output.clone();
        ui.horizontal_wrapped(|ui| {
            for (id, n) in &outs {
                ui.radio_value(&mut out, id.clone(), n);
            }
        });
        if out != bar.output {
            changed.push(("output", json!(out)));
        }
        ui.add_space(4.0);
        ui.label(theme::rich(tr("단축키는 설정 → 단축키에서 바꿀 수 있습니다. 글을 쓰는 칸에 있을 때는 Ctrl+1~9 가 동작하지 않습니다."), 11.0, Weight::Regular, p.muted));
    });
    for (k, v) in changed {
        app.scene_bar_set(k, v);
    }
    *OPEN.lock() = open;
}
