//! 자막 디자인 고르기 창 (화면 → 자막 디자인 고르기… · 인스펙터 글자 탭 '디자인'). 코어 `wp_core::designs`.
//! 카드를 누르면 바로 적용하고(송출 중이면 화면도), [되돌리기] 로 직전 모양에 돌아간다.

use crate::app::App;
use crate::paint;
use crate::theme::{self, pal, rich, Weight};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use serde_json::{json, Value};
use wp_core::designs::{self, Card, Group};
use wp_core::i18n::{tr, tr_args, tr_name};

#[derive(Default)]
struct St {
    open: bool,
    slot: usize,
    filter: Option<Group>,
    /// 되돌리기: (칸, 바꾸기 전 id)
    undo: Vec<(&'static str, String)>,
    last: String,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

const SLOTS: [(&str, &str); 3] = [("main", "예배당 화면"), ("overlay", "OBS 성경"), ("overlayLyrics", "OBS 찬송가")];
const FONTS: [(&str, &str); 5] = [
    ("맑은 고딕", "'Malgun Gothic', '맑은 고딕', 'Apple SD Gothic Neo', 'Noto Sans KR', sans-serif"),
    ("나눔고딕", "'Nanum Gothic', '나눔고딕', 'Malgun Gothic', sans-serif"),
    ("나눔명조", "'Nanum Myeongjo', 'Noto Serif KR', Batang, '바탕', serif"),
    ("바탕", "Batang, '바탕', serif"),
    ("돋움", "Dotum, '돋움', sans-serif"),
];

pub fn open() {
    open_at(None);
}

/// 인스펙터에서 열 때는 지금 고른 출력 탭으로
pub fn open_at(slot: Option<&str>) {
    let mut s = ST.lock();
    s.open = true;
    if let Some(i) = slot.and_then(|x| SLOTS.iter().position(|(k, _)| *k == x)) {
        s.slot = i;
    }
    s.undo.clear();
    s.last.clear();
}

/// 카드 · 큰 그림에 띄울 글: 지금 고른 순서(미리보기)의 장, 없으면 견본
fn sample_slide(app: &App, slot: &str) -> (Value, String) {
    let c = app.core.lock();
    let want = if slot == "overlayLyrics" { "text" } else { "bible" };
    if let Some(d) = c.pres.preview.as_ref().or(c.pres.live.as_ref().map(|l| &l.deck)) {
        if let Some(s) = d.slides.get(d.index).filter(|s| s["kind"] == want) {
            return (s.clone(), d.passage["versionName"].as_str().unwrap_or("").to_string());
        }
    }
    let s = if want == "text" {
        json!({ "kind": "text", "ref": "", "title": "", "label": "1절", "parts": [{ "book": 0, "chapter": 0, "verse": 0, "text": "잔잔한 물가로 나를 이끄사\n지친 내 마음 쉬게 하시네" }] })
    } else {
        json!({ "kind": "bible", "ref": "요한복음 3:16", "title": "요한복음 3:16", "parts": [{ "book": 43, "chapter": 3, "verse": 16, "text": "하나님이 세상을 이처럼 사랑하사 독생자를 주셨으니" }] })
    };
    (s, String::new())
}

/// 템플릿 그림. 투명 배경(방송)은 카메라 화면을 흉내 낸 바탕 위에
fn picture(ui: &egui::Ui, pc: &paint::Ctx, rect: Rect, slide: &Value, t: &Value, ver: &str) {
    if t["background"]["type"] == "transparent" {
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_rgb(0x74, 0x63, 0x52));
        p.circle_filled(Pos2::new(rect.left() + rect.width() * 0.62, rect.top() + rect.height() * 0.34), rect.height() * 0.09, Color32::from_rgb(0xc9, 0xa9, 0x8a));
        p.rect_filled(Rect::from_min_max(Pos2::new(rect.left(), rect.top() + rect.height() * 0.68), rect.max), 0.0, Color32::from_rgb(0x4a, 0x33, 0x26));
    }
    paint::paint_slide(ui, pc, rect, Some(slide), t, ver, true, false, false);
}

impl App {
    pub(crate) fn design_window(&mut self, ctx: &egui::Context) {
        let mut open = ST.lock().open;
        if !open {
            return;
        }
        let web = self.web_dir.clone();
        let data = self.data_dir.clone();
        crate::widgets_win::window(ctx, "designs", tr("자막 디자인 고르기"), [1000.0, 580.0]).live(ctx).vscroll(false).open(&mut open).show(ctx, |ui| {
            ui.set_min_width(ui.available_width());
            let pc = paint::Ctx { web_dir: &web, data_dir: &data };
            self.design_body(ui, &pc);
        });
        if !open {
            ST.lock().open = false;
        }
    }

    fn design_body(&mut self, ui: &mut egui::Ui, pc: &paint::Ctx) {
        let p = pal();
        let mut s = ST.lock();
        let slot = SLOTS[s.slot].0;
        ui.horizontal(|ui| {
            let labels: Vec<String> = SLOTS.iter().map(|(_, l)| tr(l)).collect();
            let items: Vec<(usize, &str)> = labels.iter().enumerate().map(|(i, l)| (i, l.as_str())).collect();
            widgets::segmented(ui, &mut s.slot, &items);
            ui.add_space(12.0);
            let f = [tr("전체"), tr("기본"), tr("방송형"), tr("내 디자인")];
            widgets::segmented(ui, &mut s.filter, &[(None, f[0].as_str()), (Some(Group::Base), f[1].as_str()), (Some(Group::Broadcast), f[2].as_str()), (Some(Group::Mine), f[3].as_str())]);
        });
        ui.separator();
        let (cards, active, over, active_t) = {
            let c = self.core.lock();
            let active = designs::active_id(&c, slot);
            let t = c.settings.template(&active).unwrap_or(Value::Null);
            (designs::cards(&c, slot), active, designs::overridden_items(&c, slot), t)
        };
        let (slide, ver) = sample_slide(self, slot);
        let body_h = (ui.available_height() - 40.0).max(220.0);
        let side_w = 300.0;
        let mut pick: Option<Card> = None;
        let mut tweak: Option<Value> = None;
        let mut detail = false;
        let mut save = false;
        ui.horizontal_top(|ui| {
            let grid_w = (ui.available_width() - side_w - 12.0).max(320.0);
            ui.allocate_ui_with_layout(Vec2::new(grid_w, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt(("design-cards", slot)).auto_shrink([false, false]).max_height(body_h).show(ui, |ui| {
                    let cols = ((grid_w / 160.0) as usize).clamp(2, 5);
                    let gap = 8.0;
                    let cw = ((grid_w - 12.0 - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                    let ch = (cw - 6.0) * 9.0 / 16.0 + 26.0;
                    let shown: Vec<&Card> = cards.iter().filter(|c| s.filter.is_none_or(|f| c.group == f)).collect();
                    if shown.is_empty() {
                        widgets::empty_state(ui, &tr("내 디자인이 없습니다. 오른쪽 [내 디자인으로 저장]으로 만드세요."));
                    }
                    ui.spacing_mut().item_spacing = Vec2::splat(gap);
                    for row in shown.chunks(cols) {
                        ui.horizontal(|ui| {
                            for card in row {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, ch), Sense::click());
                                if !ui.is_rect_visible(r) {
                                    continue;
                                }
                                let on = card.template["id"] == active.as_str();
                                ui.painter().rect_filled(r, theme::cr(theme::Rad::Md), p.edge);
                                let pic = Rect::from_min_size(r.min + Vec2::splat(3.0), Vec2::new(cw - 6.0, (cw - 6.0) * 9.0 / 16.0));
                                picture(ui, pc, pic, &slide, &card.template, &ver);
                                if on || resp.hovered() {
                                    ui.painter().rect_stroke(r, theme::cr(theme::Rad::Md), Stroke::new(2.0, if on { p.text } else { p.muted }), StrokeKind::Inside);
                                }
                                let name = tr_name(card.template["name"].as_str().unwrap_or(""));
                                let badge = if card.new { tr("새") } else { tr(match card.group { Group::Base => "기본", Group::Broadcast => "방송형", Group::Mine => "내 것" }) };
                                let y = pic.bottom() + 11.0;
                                let g = ui.painter().layout_no_wrap(badge, theme::font(10.5, Weight::Regular), p.muted);
                                let bw = g.size().x;
                                ui.painter().galley(Pos2::new(r.right() - bw - 6.0, y - g.size().y / 2.0), g, p.muted);
                                let label = if on { format!("• {name}") } else { name.clone() };
                                ui.painter_at(Rect::from_min_max(Pos2::new(r.left(), pic.bottom()), Pos2::new(r.right() - bw - 10.0, r.bottom())))
                                    .text(Pos2::new(r.left() + 6.0, y), egui::Align2::LEFT_CENTER, label, theme::font(11.5, if on { Weight::SemiBold } else { Weight::Regular }), p.text);
                                if resp.on_hover_text(name).clicked() {
                                    pick = Some((*card).clone());
                                }
                            }
                        });
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(side_w - 8.0);
                ui.label(rich(tr_args("{1}에 적용됨", &[&tr(SLOTS[s.slot].1)]), 11.5, Weight::Regular, p.muted));
                let w = side_w - 8.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, w * 9.0 / 16.0), Sense::hover());
                if !active_t.is_null() {
                    picture(ui, pc, r, &slide, &active_t, &ver);
                }
                ui.label(rich(tr_name(active_t["name"].as_str().unwrap_or("")), 14.0, Weight::SemiBold, p.text));
                let size = active_t["font"]["size"].as_f64().unwrap_or(72.0) as i64;
                widgets::form_row(ui, &tr("글자 크기"), |ui| ui.horizontal(|ui| {
                    if ui.add(Btn::new("－").size(Size::Sm)).clicked() {
                        let v = (size - 4).max(16);
                        tweak = Some(json!({ "font": { "size": v, "minSize": active_t["font"]["minSize"].as_f64().unwrap_or(44.0).min(v as f64) } }));
                    }
                    ui.label(format!("{size}px"));
                    if ui.add(Btn::new("＋").size(Size::Sm)).clicked() {
                        tweak = Some(json!({ "font": { "size": (size + 4).min(300) } }));
                    }
                }));
                let family = active_t["font"]["family"].as_str().unwrap_or("");
                let first = |f: &str| f.split(',').next().unwrap_or("").trim().trim_matches('\'').to_lowercase();
                let cur = FONTS.iter().find(|(_, f)| first(f) == first(family)).map(|(n, _)| n.to_string()).unwrap_or_else(|| family.split(',').next().unwrap_or("").trim().trim_matches('\'').to_string());
                widgets::form_row(ui, &tr("글꼴"), |ui| {
                    egui::ComboBox::from_id_salt("design-font").selected_text(cur.clone()).width(150.0).show_ui(ui, |ui| {
                        for (n, f) in FONTS {
                            if ui.selectable_label(cur == n, n).clicked() {
                                tweak = Some(json!({ "font": { "family": f } }));
                            }
                        }
                    });
                });
                let mut pos = if active_t["reference"]["show"] != true { 2u8 } else if active_t["reference"]["position"] == "bottom" { 1 } else { 0 };
                let before = pos;
                widgets::form_row(ui, &tr("장절 위치"), |ui| {
                    let l = [tr("위"), tr("아래"), tr("숨김")];
                    widgets::segmented(ui, &mut pos, &[(0u8, l[0].as_str()), (1, l[1].as_str()), (2, l[2].as_str())]);
                });
                if pos != before {
                    tweak = Some(match pos {
                        0 => json!({ "reference": { "show": true, "position": "top" } }),
                        1 => json!({ "reference": { "show": true, "position": "bottom" } }),
                        _ => json!({ "reference": { "show": false } }),
                    });
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    detail = ui.add(Btn::new(tr("세부 수정…")).icon("sliders-horizontal").size(Size::Sm)).clicked();
                    save = ui.add(Btn::new(tr("내 디자인으로 저장")).icon("copy").size(Size::Sm)).clicked();
                });
                if active_t["preset"] == true {
                    ui.label(rich(tr("기본 제공 모양은 고치면 '내 디자인' 복사본이 생깁니다."), 11.5, Weight::Regular, p.muted));
                }
                if over > 0 {
                    ui.label(rich(tr_args("순서에 따로 지정한 템플릿이 있는 {1}개 순서는 바뀌지 않습니다.", &[&over]), 11.5, Weight::Regular, p.muted));
                }
            });
        });
        ui.separator();
        let mut undo = false;
        let mut close = false;
        ui.horizontal(|ui| {
            undo = ui.add(Btn::new(tr("되돌리기")).icon("undo-2").size(Size::Sm).enabled(!s.undo.is_empty())).clicked();
            let note = if s.last.is_empty() { tr("카드를 누르면 바로 적용됩니다") } else { s.last.clone() };
            ui.label(rich(note, 12.0, Weight::Regular, p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add(Btn::new(tr("닫기")).kind(Kind::Primary).size(Size::Sm)).clicked();
            });
        });

        let mut changed = false;
        if let Some(card) = pick.filter(|c| c.template["id"] != active.as_str()) {
            let before = designs::apply(&mut self.core.lock(), slot, &card.template);
            s.undo.push((slot, before));
            s.last = format!("{} → {}", tr(SLOTS[s.slot].1), tr_name(card.template["name"].as_str().unwrap_or("")));
            changed = true;
        }
        if tweak.is_some() || detail || save {
            let before = self.core.lock().settings.get()["activeTemplates"][slot].as_str().unwrap_or("").to_string();
            let r = {
                let mut c = self.core.lock();
                if let Some(t) = &tweak {
                    designs::tweak(&mut c, slot, t).map(|_| String::new())
                } else if save {
                    let name = tr_args("{1} (내 디자인)", &[&active_t["name"].as_str().unwrap_or("")]);
                    designs::save_as_mine(&mut c, slot, &name).map(|_| tr("내 디자인에 저장했습니다."))
                } else {
                    designs::editable(&mut c, slot).map(|_| String::new())
                }
            };
            match r {
                Ok(note) => {
                    let (now, id) = {
                        let c = self.core.lock();
                        (c.settings.get()["activeTemplates"][slot].as_str().unwrap_or("").to_string(), designs::active_id(&c, slot))
                    };
                    if now != before {
                        s.undo.push((slot, before));
                    }
                    if !note.is_empty() {
                        s.last = note;
                    }
                    if detail {
                        self.tc.templates.open_with(&id);
                        s.open = false;
                    }
                    changed = true;
                }
                Err(e) => s.last = e,
            }
        }
        if undo {
            if let Some((slot, id)) = s.undo.pop() {
                self.core.lock().set_template(slot, &id);
                s.last = tr("되돌렸습니다.");
                changed = true;
            }
        }
        if close {
            s.open = false;
        }
        drop(s);
        if changed {
            self.panel_rebuild();
        }
    }
}
