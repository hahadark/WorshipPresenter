//! 긴 절 끊기(인스펙터 글자 탭 · 큐시트의 절별 장 수)와 단어 바꾸기 창 (편집 → 단어 바꾸기…). 코어 `wp_core::reflow`.

use crate::app::{Act, App};
use crate::theme::{self, pal, rich, Weight};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Pos2, Sense, Vec2};
use serde_json::json;
use wp_core::i18n::{tr, tr_args};
use wp_core::presentation::Deck;
use wp_core::reflow::{self, Rule, Target};

#[derive(Default)]
struct St {
    open: bool,
    on: bool,
    rules: Vec<Rule>,
    sample: String,
    sample_name: String,
    note: String,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

const SAMPLE: &str = "하나님이 세상을 이처럼 사랑하사 독생자를 주셨으니 이는 그를 믿는 자마다 멸망하지 않고 영생을 얻게 하려 하심이라";

impl App {
    pub(crate) fn open_word_replace(&mut self) {
        let c = self.core.lock();
        let (on, rules) = reflow::stored(c.settings.get());
        // 시험해 보기 글: 지금 고른 순서의 장, 없으면 요 3:16
        let cur = c.pres.preview.as_ref().and_then(|d| d.slides.get(d.index));
        let text = cur.map(|s| s["parts"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" ")).filter(|t| !t.trim().is_empty());
        let name = cur.and_then(|s| s["ref"].as_str()).filter(|x| !x.is_empty()).map(String::from);
        let mut s = ST.lock();
        *s = St {
            open: true,
            on: if rules.is_empty() { true } else { on },
            rules: if rules.is_empty() { vec![Rule::new()] } else { rules },
            sample_name: if text.is_some() { name.unwrap_or_else(|| tr("지금 고른 장")) } else { "요한복음 3:16".into() },
            sample: text.unwrap_or_else(|| SAMPLE.into()),
            note: String::new(),
        };
    }

    /// 인스펙터 글자 탭: 분할 아래 '긴 절 끊기' · 단어 바꾸기 줄
    pub(crate) fn reflow_rows(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        let (main, over, orphan, on, n) = {
            let c = self.core.lock();
            let s = c.settings.get();
            let (m, o) = reflow::lines(s);
            let (on, rules) = reflow::stored(s);
            (m, o, reflow::no_orphan(s), on, rules.len())
        };
        let (mut m, mut o, mut keep) = (main, over, orphan);
        let mut on2 = on;
        let off = tr("끔");
        let four = tr("4줄");
        let items = [(0usize, off.as_str()), (1, "1"), (2, "2"), (3, "3"), (4, four.as_str())];
        let row = |ui: &mut egui::Ui, label: &str, f: &mut dyn FnMut(&mut egui::Ui)| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(64.0, 22.0), Sense::hover());
                ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, label, theme::font(11.5, Weight::Regular), p.muted);
                f(ui);
            });
        };
        row(ui, "", &mut |ui| {
            ui.label(rich(tr("긴 절 끊기"), 12.0, Weight::SemiBold, p.text)).on_hover_text(tr("한 절을 화면 줄 수대로 여러 장으로 나눕니다. 낱말 중간에서는 끊지 않습니다."));
        });
        row(ui, &tr("예배당"), &mut |ui| {
            let r = widgets::segmented_cells(ui, &mut m, &items, widgets::SegStyle::COMPACT).1;
            for (k, rect) in r.iter().enumerate() {
                widgets::mark(&format!("lines-main-{k}"), *rect);
            }
        });
        row(ui, &tr("방송"), &mut |ui| {
            widgets::segmented(ui, &mut o, &items);
        });
        if m > 0 || o > 0 {
            row(ui, "", &mut |ui| {
                ui.checkbox(&mut keep, tr("마지막 장 한 줄만 남지 않게"));
            });
            ui.label(rich(tr("예배당 기준 · 방송이 더 잘게 끊기면 방송 장부터 넘깁니다"), 11.0, Weight::Regular, p.muted))
                .on_hover_text(tr("F6 은 방송 장을 하나씩 먼저 넘기고, 다 넘기면 다음 예배당 장으로 갑니다. F5 는 거꾸로입니다. 휴대폰 리모컨도 같습니다."));
        }
        let mut edit = false;
        row(ui, &tr("단어 바꾸기"), &mut |ui| {
            ui.add_enabled(n > 0, egui::Checkbox::new(&mut on2, tr_args("사용 ({1}개)", &[&n])));
            edit = ui.add(Btn::new(tr("편집…")).size(Size::Sm)).clicked();
        });
        if (m, o, keep) != (main, over, orphan) || on2 != on {
            self.core.lock().settings.update(|d| {
                if (m, o) != (main, over) {
                    d["split"]["lines"] = json!({ "main": m, "overlay": o });
                }
                if keep != orphan {
                    d["split"]["noOrphan"] = json!(keep);
                }
                if on2 != on {
                    d["wordReplace"]["on"] = json!(on2);
                }
            });
            self.panel_rebuild();
        }
        if edit {
            self.open_word_replace();
        }
    }

    /// 큐시트에서 지금 나가는(고른) 성경 순서 아래: 절마다 장 수와 지금 장
    pub(crate) fn verse_rows(&mut self, ui: &mut egui::Ui, deck: &Deck, live: bool, acts: &mut Vec<Act>) {
        if deck.passage["itemType"] != "bible" {
            return;
        }
        let counts = reflow::verse_pages(&deck.slides);
        if !counts.iter().any(|c| c.1.len() > 1) {
            return;
        }
        let p = pal();
        let col = if live { p.live } else { p.next };
        for (verse, at) in counts {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::click());
            let (n, first, here) = (at.len(), at[0], at.contains(&deck.index));
            if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, p.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let y = r.center().y;
            widgets::text_at(ui, Pos2::new(r.left() + 58.0, y), egui::Align2::LEFT_CENTER, &tr_args("{1}절", &[&verse]), 11.5, Weight::Regular, if here { p.text } else { p.text2 });
            widgets::text_at(ui, Pos2::new(r.left() + 106.0, y), egui::Align2::LEFT_CENTER, &tr_args("{1}장", &[&n]), 11.0, Weight::Regular, p.muted);
            // 장마다 점 하나 (지금 장은 채움)
            for (k, i) in at.iter().take(12).enumerate() {
                let c = Pos2::new(r.right() - 14.0 - (n.min(12) - 1 - k) as f32 * 11.0, y);
                if *i == deck.index {
                    ui.painter().circle_filled(c, 4.0, col);
                } else {
                    ui.painter().circle_stroke(c, 3.5, egui::Stroke::new(1.0, p.muted));
                }
            }
            widgets::mark(&format!("cue-verse-{verse}"), r);
            if resp.clicked() {
                acts.push(if live { Act::LiveGoto(first) } else { Act::PreviewIndex(first) });
            }
        }
    }

    pub(crate) fn word_replace_window(&mut self, ctx: &egui::Context) {
        let mut open = ST.lock().open;
        if !open {
            return;
        }
        let mut save = false;
        let mut close = false;
        crate::widgets_win::window(ctx, "wordrep", tr("단어 바꾸기"), [700.0, 460.0]).vscroll(false).open(&mut open).keep_on_outside().show(ctx, |ui| {
            ui.set_min_width(ui.available_width());
            let p = pal();
            let mut s = ST.lock();
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.on, tr("단어 바꾸기 사용"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(Btn::new(tr("내보내기…")).size(Size::Sm).enabled(s.rules.iter().any(|r| !r.from.is_empty()))).clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name("word-replace.json").save_file() {
                            let r = std::fs::write(&f, reflow::export(&s.rules));
                            s.note = match r { Ok(_) => tr("저장했습니다."), Err(e) => e.to_string() };
                        }
                    }
                    if ui.add(Btn::new(tr("가져오기…")).size(Size::Sm)).clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                            let r = std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| reflow::import(&t));
                            s.note = match r {
                                Ok(new) => {
                                    s.rules.retain(|r| !r.from.is_empty());
                                    let before = s.rules.len();
                                    for r in new {
                                        if !s.rules.contains(&r) {
                                            s.rules.push(r);
                                        }
                                    }
                                    tr_args("{1}개를 더했습니다. [저장]을 눌러야 남습니다.", &[&(s.rules.len() - before)])
                                }
                                Err(e) => e,
                            };
                        }
                    }
                    if ui.add(Btn::new(tr("낱말 추가")).icon("plus").size(Size::Sm)).clicked() {
                        s.rules.push(Rule::new());
                    }
                });
            });
            ui.separator();
            let list_h = (ui.available_height() - 140.0).max(100.0);
            let mut del = None;
            egui::ScrollArea::vertical().id_salt("wordrep-list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("wordrep-grid").num_columns(7).spacing([8.0, 4.0]).striped(true).show(ui, |ui| {
                    for h in ["켜기", "바꿀 말", "", "띄울 말", "대상", "화면", ""] {
                        ui.label(rich(if h.is_empty() { String::new() } else { tr(h) }, 11.5, Weight::SemiBold, p.muted));
                    }
                    ui.end_row();
                    for (i, r) in s.rules.iter_mut().enumerate() {
                        ui.checkbox(&mut r.on, "");
                        ui.add_sized([150.0, 22.0], egui::TextEdit::singleline(&mut r.from).char_limit(100));
                        ui.label(rich("→", 12.0, Weight::Regular, p.muted));
                        ui.add_sized([150.0, 22.0], egui::TextEdit::singleline(&mut r.to).char_limit(100));
                        let names: Vec<String> = [(r.bible, "성경"), (r.song, "찬양"), (r.notice, "공지·자막")].iter().filter(|x| x.0).map(|x| tr(x.1)).collect();
                        let label = if names.is_empty() { tr("없음") } else { names.join("·") };
                        let b = ui.add(Btn::new(label).caret().size(Size::Sm));
                        egui::Popup::menu(&b).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                            ui.checkbox(&mut r.bible, tr("성경"));
                            ui.checkbox(&mut r.song, tr("찬양"));
                            ui.checkbox(&mut r.notice, tr("공지·자막"));
                        });
                        let screen = |v: &str| tr(match v { "main" => "예배당만", "overlay" => "방송만", _ => "모두" });
                        egui::ComboBox::from_id_salt(("wordrep-screen", i)).width(80.0).selected_text(screen(&r.screen)).show_ui(ui, |ui| {
                            for v in ["all", "main", "overlay"] {
                                ui.selectable_value(&mut r.screen, v.to_string(), screen(v));
                            }
                        });
                        if ui.add(Btn::icon_only("x").kind(Kind::Ghost).size(Size::Sm).tooltip(tr("지우기"))).clicked() {
                            del = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(i) = del {
                s.rules.remove(i);
            }
            ui.separator();
            ui.label(rich(tr_args("시험해 보기 · {1} (바뀌는 곳 노랑 밑줄)", &[&s.sample_name]), 11.5, Weight::Regular, p.muted));
            ui.add(egui::TextEdit::singleline(&mut s.sample).desired_width(f32::INFINITY));
            let live: Vec<Rule> = if s.on { s.rules.clone() } else { vec![] };
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = ui.available_width();
            // 대상이 겹치지 않게: 성경 규칙이 있으면 성경으로, 없으면 찬양 · 공지로 시험
            let t = if live.iter().any(|r| r.bible) { Target::Bible } else if live.iter().any(|r| r.song) { Target::Song } else { Target::Notice };
            for (text, marked) in reflow::preview_marks(&s.sample, &live, t, false) {
                let mut f = egui::TextFormat { font_id: theme::font(13.0, Weight::Regular), color: p.text, ..Default::default() };
                if marked {
                    f.underline = egui::Stroke::new(2.0, p.next);
                }
                job.append(&text, 0.0, f);
            }
            ui.label(job);
            ui.separator();
            ui.horizontal(|ui| {
                let note = if s.note.is_empty() { tr("원문은 바꾸지 않고 띄울 때만 바꿉니다. 위에서부터 차례로 적용합니다.") } else { s.note.clone() };
                ui.label(rich(note, 11.5, Weight::Regular, p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = ui.add(Btn::new(tr("저장")).kind(Kind::Primary).size(Size::Sm)).clicked();
                    close = ui.add(Btn::new(tr("취소")).size(Size::Sm)).clicked();
                });
            });
        });
        if save {
            let (on, rules) = {
                let s = ST.lock();
                (s.on, s.rules.clone())
            };
            self.core.lock().settings.update(|d| reflow::store(d, on, &rules));
            self.panel_rebuild();
        }
        if !open || save || close {
            ST.lock().open = false;
        }
    }
}
