//! PPT 찬양 가져오기 창 (파일 → PPT 찬양 가져오기… · 찬양 라이브러리 'PPT에서'). 코어 `wp_core::pptimport`.
//! 파일은 읽기만 하고, [N곡 가져오기] 를 눌러야 라이브러리에 저장한다.

use crate::app::App;
use crate::theme::{pal, rich, Weight};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use wp_core::i18n::{tr, tr_args};
use wp_core::pptimport::{self as imp, Library, Opts, Plan, Source, Status};
use wp_core::core::Ev;

pub struct Row {
    pub src: Source,
    pub plan: Plan,
    pub status: Status,
    pub take: bool,
}

#[derive(Default)]
struct Job {
    done: usize,
    total: usize,
    out: Vec<Source>,
    finished: bool,
}

enum Thumbs {
    Building,
    Ready(Vec<PathBuf>),
}

#[derive(Default)]
struct St {
    open: bool,
    opts: Opts,
    rows: Vec<Row>,
    from: String,
    job: Option<Arc<Mutex<Job>>>,
    /// 비교 화면에서 보는 곡
    view: Option<usize>,
    /// 다 읽으면 열 곡 (점검용)
    want_view: Option<usize>,
    thumbs: HashMap<PathBuf, Arc<Mutex<Thumbs>>>,
    note: String,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

pub fn open() {
    ST.lock().open = true;
}

/// 점검용: 다 읽은 뒤 N 번째 곡의 비교 화면
pub fn view_later(n: usize) {
    ST.lock().want_view = Some(n);
}

pub fn is_open() -> bool {
    ST.lock().open
}

/// 폴더 · 파일을 읽기 시작한다 (끌어다 놓기도 이 길). 읽는 일은 뒤에서
pub fn load(paths: Vec<PathBuf>) {
    let mut s = ST.lock();
    s.open = true;
    s.view = None;
    s.rows.clear();
    s.thumbs.clear();
    s.note.clear();
    s.from = match paths.as_slice() {
        [p] => p.display().to_string(),
        [p, rest @ ..] => tr_args("{1} 외 {2}개", &[&p.display(), &rest.len()]),
        [] => String::new(),
    };
    let job = Arc::new(Mutex::new(Job::default()));
    s.job = Some(job.clone());
    std::thread::Builder::new()
        .name("ppt-import".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let files = imp::collect(&paths);
            job.lock().total = files.len();
            for f in files {
                // 창을 닫았거나 다시 골랐으면 그만
                if Arc::strong_count(&job) == 1 {
                    return;
                }
                let r = imp::read(&f);
                let mut j = job.lock();
                j.out.push(r);
                j.done += 1;
            }
            job.lock().finished = true;
        })
        .ok();
}

/// 옵션 · 제목이 바뀌면 상태를 다시 매긴다. take 는 상태가 달라진 줄만 처음 값으로
fn rejudge(app: &App, rows: &mut [Row], opts: &Opts, all: bool) {
    let lib = Library::load(&app.core.lock().store.db);
    let st = imp::judge(lib, &rows.iter().map(|r| (&r.src, &r.plan)).collect::<Vec<_>>(), opts);
    for (r, s) in rows.iter_mut().zip(st) {
        if all || std::mem::discriminant(&r.status) != std::mem::discriminant(&s) {
            r.take = s.default_take();
        }
        r.status = s;
    }
}

fn thumbs_of(app: &App, s: &mut St, file: &Path) -> Arc<Mutex<Thumbs>> {
    if let Some(t) = s.thumbs.get(file) {
        return t.clone();
    }
    let t = Arc::new(Mutex::new(Thumbs::Building));
    s.thumbs.insert(file.to_path_buf(), t.clone());
    let dir = app.core.lock().data_dir.join("ppt-preview").join(wp_core::util::short_id("p"));
    let (file, out) = (file.to_path_buf(), t.clone());
    std::thread::Builder::new()
        .name("ppt-thumbs".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let r = std::panic::catch_unwind(|| -> Option<Vec<PathBuf>> {
                let ext = file.extension()?.to_string_lossy().to_lowercase();
                if ext == "pps" {
                    return None;
                }
                let bytes = std::fs::read(&file).ok()?;
                std::fs::create_dir_all(&dir).ok()?;
                let b = wp_core::pptx::build::build_into(&bytes, &dir).ok()?;
                Some(b.slides.iter().map(|f| dir.join(f)).collect())
            });
            *out.lock() = Thumbs::Ready(r.ok().flatten().unwrap_or_default());
        })
        .ok();
    t
}

/// 원본 그림은 보는 동안만 쓴다
fn drop_previews(app: &App) {
    let dir = app.core.lock().data_dir.join("ppt-preview");
    let _ = std::fs::remove_dir_all(dir);
}

fn status_text(s: &Status) -> (String, bool) {
    match s {
        Status::New => (tr("새 곡"), false),
        Status::Same(p, name) => (tr_args("같은 곡 있음 · 가사 {1}% 같음 ({2})", &[p, name]), true),
        Status::TitleOnly(p) => (tr_args("제목만 같음 · 가사 {1}%", &[p]), true),
        Status::NoText => (tr("글 없음 (그림)"), true),
        Status::Error(_) => (tr("읽을 수 없음"), true),
    }
}

impl App {
    pub(crate) fn pptimport_window(&mut self, ctx: &egui::Context) {
        let mut s = ST.lock();
        if !s.open {
            return;
        }
        // 읽기가 끝난 만큼 줄에 올린다
        if let Some(job) = s.job.clone() {
            let (finished, new): (bool, Vec<Source>) = {
                let mut j = job.lock();
                (j.finished, std::mem::take(&mut j.out))
            };
            let opts = s.opts.clone();
            for src in new {
                let plan = imp::plan(&src, &opts);
                s.rows.push(Row { src, plan, status: Status::New, take: true });
            }
            if finished {
                s.job = None;
                rejudge(self, &mut s.rows, &opts, true);
                s.view = s.want_view.take().filter(|i| *i < s.rows.len());
                if s.rows.is_empty() {
                    s.note = tr("PPT 파일이 없습니다.");
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        let mut open = true;
        let title = match s.view.and_then(|i| s.rows.get(i)) {
            Some(r) => tr_args("{1} · 추출 글 비교", &[&r.plan.title]),
            None => tr("PPT 찬양 가져오기"),
        };
        crate::widgets_win::window(ctx, "pptimport", title, [1020.0, 600.0]).vscroll(false).open(&mut open).keep_on_outside().show(ctx, |ui| {
            ui.set_min_width(ui.available_width());
            if s.view.is_some() {
                self.ppt_compare(ui, &mut s);
            } else {
                self.ppt_list(ui, &mut s);
            }
        });
        if !open {
            s.open = false;
            s.rows.clear();
            s.job = None;
            s.view = None;
            s.thumbs.clear();
            drop_previews(self);
        }
    }

    fn ppt_list(&mut self, ui: &mut egui::Ui, s: &mut St) {
        let p = pal();
        ui.horizontal(|ui| {
            if ui.add(Btn::new(tr("폴더 고르기…")).icon("folder-open").size(Size::Sm)).clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    queue(vec![d]);
                }
            }
            if ui.add(Btn::new(tr("파일 고르기…")).icon("download").size(Size::Sm)).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("PowerPoint", &["pptx", "ppsx", "pps"]).pick_files() {
                    queue(f);
                }
            }
            if !s.from.is_empty() {
                ui.add(egui::Label::new(rich(&s.from, 12.0, Weight::Regular, p.text2)).truncate());
            }
        });
        let count = |f: fn(&Status) -> bool| s.rows.iter().filter(|r| f(&r.status)).count();
        if let Some(job) = &s.job {
            let j = job.lock();
            ui.label(rich(tr_args("읽는 중… {1} / {2}", &[&j.done, &j.total]), 12.0, Weight::Regular, p.muted));
        } else if !s.rows.is_empty() {
            let (n, new, dup, none) = (s.rows.len(), count(|s| *s == Status::New), count(|s| matches!(s, Status::Same(..) | Status::TitleOnly(_))), count(|s| !s.importable()));
            ui.label(rich(tr_args("파일 {1}개 · 새 곡 {2} · 겹침 {3} · 글 없음·오류 {4}", &[&n, &new, &dup, &none]), 12.0, Weight::Regular, p.muted));
        } else {
            let t = if s.note.is_empty() { tr("폴더(하위 폴더 포함)나 PPT 파일을 고르거나 이 창에 끌어다 놓으세요. 원본은 바꾸지 않습니다.") } else { s.note.clone() };
            widgets::empty_state(ui, &t);
        }
        if !s.note.is_empty() && !s.rows.is_empty() {
            ui.label(rich(&s.note, 12.0, Weight::Regular, p.text2));
        }
        ui.separator();
        let body_h = (ui.available_height() - 40.0).max(180.0);
        let side_w = 240.0;
        let mut changed = false;
        let mut retitled = false;
        ui.horizontal_top(|ui| {
            let table_w = (ui.available_width() - side_w - 12.0).max(420.0);
            ui.allocate_ui_with_layout(egui::vec2(table_w, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                let busy = s.job.is_some();
                TableBuilder::new(ui)
                    .striped(true)
                    .max_scroll_height(body_h - 26.0)
                    .min_scrolled_height(body_h - 26.0)
                    .sense(Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(22.0))
                    .column(Column::initial(table_w * 0.23).clip(true).resizable(true))
                    .column(Column::initial(table_w * 0.25).clip(true).resizable(true))
                    .column(Column::exact(58.0))
                    .column(Column::remainder().clip(true))
                    .column(Column::exact(96.0))
                    .header(20.0, |mut h| {
                        h.col(|ui| {
                            let mut all = s.rows.iter().any(|r| r.take) && s.rows.iter().all(|r| r.take || !r.status.default_take());
                            if ui.checkbox(&mut all, "").changed() {
                                for r in s.rows.iter_mut() {
                                    r.take = all && r.status.default_take();
                                }
                            }
                        });
                        for t in ["파일 이름", "뽑은 제목 (눌러서 고침)", "슬라이드", "상태", "처리"] {
                            h.col(|ui| {
                                ui.label(rich(tr(t), 11.5, Weight::SemiBold, p.muted));
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(24.0, s.rows.len(), |mut row| {
                            let i = row.index();
                            let r = &mut s.rows[i];
                            let ok = r.status.importable() && !busy;
                            row.col(|ui| {
                                ui.add_enabled(ok, egui::Checkbox::new(&mut r.take, ""));
                            });
                            row.col(|ui| {
                                let name = r.src.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                ui.add(egui::Label::new(rich(name, 12.0, Weight::Regular, p.text2)).truncate().selectable(false)).on_hover_text(r.src.path.display().to_string());
                            });
                            row.col(|ui| {
                                if !r.status.importable() {
                                    ui.label(rich("—", 12.0, Weight::Regular, p.muted));
                                    return;
                                }
                                let w = ui.available_width() - if r.plan.key.is_empty() && r.plan.title_from == "file" { 4.0 } else { 52.0 };
                                let e = ui.add(egui::TextEdit::singleline(&mut r.plan.title).frame(egui::Frame::NONE).desired_width(w));
                                retitled |= e.lost_focus();
                                if !r.plan.key.is_empty() {
                                    ui.label(rich(tr_args("{1} 조", &[&r.plan.key]), 10.5, Weight::Regular, p.muted));
                                } else if r.plan.title_from == "first" {
                                    ui.label(rich(tr("첫 줄에서"), 10.5, Weight::Regular, p.muted));
                                }
                            });
                            row.col(|ui| {
                                let (a, b) = (r.src.slides.len(), r.plan.count());
                                let t = if a == b || !r.status.importable() { a.to_string() } else { format!("{a} → {b}") };
                                ui.add(egui::Label::new(rich(t, 12.0, Weight::Regular, p.text2)).selectable(false));
                            });
                            row.col(|ui| {
                                let (t, warn) = status_text(&r.status);
                                let l = ui.add(egui::Label::new(rich(t.clone(), 12.0, Weight::Regular, if warn { p.warn } else { p.text2 })).truncate().selectable(false));
                                if let Status::Error(e) = &r.status {
                                    l.on_hover_text(e);
                                } else {
                                    l.on_hover_text(t);
                                }
                            });
                            row.col(|ui| match &r.status {
                                Status::Same(..) | Status::TitleOnly(_) => {
                                    egui::ComboBox::from_id_salt(("ppt-act", i)).width(80.0).selected_text(tr(if r.take { "둘 다 두기" } else { "건너뛰기" })).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut r.take, false, tr("건너뛰기"));
                                        ui.selectable_value(&mut r.take, true, tr("둘 다 두기"));
                                    });
                                }
                                x => {
                                    ui.label(rich(tr(if !x.importable() { "가져올 수 없음" } else if r.take { "추가" } else { "제외" }), 12.0, Weight::Regular, p.muted));
                                }
                            });
                            if row.response().clicked() && s.rows[i].status.importable() && !busy {
                                s.view = Some(i);
                            }
                        });
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(side_w - 8.0);
                widgets::group_head(ui, &tr("자동 정리"));
                let o = &mut s.opts;
                changed |= ui.checkbox(&mut o.drop_title, tr("슬라이드마다 반복되는 제목 빼기")).changed();
                changed |= ui.checkbox(&mut o.drop_pageno, tr("쪽번호 빼기 (1/6, - 2 -)")).changed();
                changed |= ui.checkbox(&mut o.credit, tr("저작권 줄은 곡 정보로")).changed();
                changed |= ui.checkbox(&mut o.drop_empty, tr("빈 장 · 제목만 있는 장 빼기")).changed();
                changed |= ui.checkbox(&mut o.dedupe, tr("똑같은 후렴은 한 번만 (부를 순서)")).changed();
                widgets::group_head(ui, &tr("한 장의 줄 수"));
                let before = o.lines;
                let whole = tr("PPT 그대로");
                let two = tr("2줄");
                let four = tr("4줄");
                widgets::segmented(ui, &mut o.lines, &[(0usize, whole.as_str()), (2, two.as_str()), (4, four.as_str())]);
                changed |= before != o.lines;
                ui.add_space(8.0);
                ui.label(rich(tr("줄을 누르면 슬라이드별 비교 화면이 열립니다."), 11.5, Weight::Regular, p.muted));
            });
        });
        if changed {
            let o = s.opts.clone();
            for r in s.rows.iter_mut() {
                let title = r.plan.title.clone();
                r.plan = imp::plan(&r.src, &o);
                r.plan.title = title;
            }
        }
        if (changed || retitled) && s.job.is_none() {
            let o = s.opts.clone();
            rejudge(self, &mut s.rows, &o, false);
        }
        ui.separator();
        let n = s.rows.iter().filter(|r| r.take && r.status.importable()).count();
        let undo_n = imp::undoable(&self.core.lock().settings);
        let mut do_import = false;
        let mut do_undo = false;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(rich(tr_args("고른 곡 {1}개", &[&n]), 12.0, Weight::Regular, p.muted));
            if undo_n > 0 && ui.add(Btn::new(tr_args("가져온 {1}곡 되돌리기", &[&undo_n])).icon("trash-2").size(Size::Sm)).clicked() {
                do_undo = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                do_import = ui.add(Btn::new(tr_args("{1}곡 가져오기", &[&n])).kind(Kind::Primary).size(Size::Sm).enabled(n > 0 && s.job.is_none())).clicked();
                close = ui.add(Btn::new(tr("닫기")).size(Size::Sm)).clicked();
            });
        });
        if do_import {
            let r = {
                let mut g = self.core.lock();
                let c = &mut *g;
                let plans: Vec<&Plan> = s.rows.iter().filter(|r| r.take && r.status.importable()).map(|r| &r.plan).collect();
                let r = imp::import(&c.store.db, &mut c.settings, &plans, &s.opts);
                c.emit(Ev::Ui);
                r
            };
            s.note = match r {
                Ok(n) => tr_args("{1}곡을 찬양 라이브러리에 저장했습니다.", &[&n]),
                Err(e) => e.to_string(),
            };
            let o = s.opts.clone();
            rejudge(self, &mut s.rows, &o, true);
        }
        if do_undo {
            let r = {
                let mut g = self.core.lock();
                let c = &mut *g;
                let r = imp::undo(&c.store.db, &mut c.settings);
                c.emit(Ev::Ui);
                r
            };
            s.note = match r {
                Ok((gone, 0)) => tr_args("{1}곡을 지웠습니다.", &[&gone]),
                Ok((gone, kept)) => tr_args("{1}곡을 지웠습니다. 가져온 뒤 고친 {2}곡은 남겼습니다.", &[&gone, &kept]),
                Err(e) => e.to_string(),
            };
            let o = s.opts.clone();
            rejudge(self, &mut s.rows, &o, true);
        }
        if close {
            s.open = false;
            s.rows.clear();
            s.job = None;
            s.thumbs.clear();
            drop_previews(self);
        }
    }

    fn ppt_compare(&mut self, ui: &mut egui::Ui, s: &mut St) {
        let p = pal();
        let Some(cur) = s.view.filter(|i| *i < s.rows.len()) else {
            s.view = None;
            return;
        };
        let thumbs = thumbs_of(self, s, &s.rows[cur].src.path.clone());
        let body_h = (ui.available_height() - 40.0).max(180.0);
        let mut go = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(190.0, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("ppt-songs").auto_shrink([false, false]).max_height(body_h).show(ui, |ui| {
                    for (i, r) in s.rows.iter().enumerate().filter(|(_, r)| r.status.importable()) {
                        let mark = if matches!(r.status, Status::New) { r.plan.count().to_string() } else { tr("겹침") };
                        if ui.selectable_label(i == cur, format!("{}  ({mark})", r.plan.title)).clicked() {
                            go = Some(i);
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                let w = ui.available_width();
                let (n_w, img_w) = (24.0, 200.0);
                let col = ((w - n_w - img_w - 40.0) / 2.0).max(150.0);
                ui.horizontal(|ui| {
                    for (t, cw) in [("장", n_w), ("원본 슬라이드", img_w), ("PPT에 있는 글 (누르면 빼기/남기기)", col), ("가져올 가사 (바로 고칠 수 있음)", col)] {
                        ui.allocate_ui_with_layout(egui::vec2(cw, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_width(cw);
                            ui.label(rich(tr(t), 11.5, Weight::SemiBold, p.muted));
                        });
                    }
                });
                egui::ScrollArea::vertical().id_salt(("ppt-pages", cur)).auto_shrink([false, false]).max_height(body_h - 22.0).show(ui, |ui| {
                    let paths: Option<Vec<PathBuf>> = match &*thumbs.lock() {
                        Thumbs::Building => None,
                        Thumbs::Ready(v) => Some(v.clone()),
                    };
                    if paths.is_none() {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                    }
                    for (k, page) in s.rows[cur].plan.pages.iter_mut().enumerate() {
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(egui::vec2(n_w, 20.0), |ui| {
                                ui.set_width(n_w);
                                ui.label((k + 1).to_string());
                            });
                            let (r, _) = ui.allocate_exact_size(egui::vec2(img_w, img_w * 9.0 / 16.0), Sense::hover());
                            ui.painter().rect_filled(r, 2.0, p.edge);
                            match paths.as_ref().and_then(|v| v.get(k)) {
                                Some(f) => {
                                    egui::Image::new(format!("file:///{}", f.display().to_string().replace('\\', "/"))).paint_at(ui, r);
                                }
                                None => {
                                    let t = if paths.is_none() { tr("그리는 중…") } else { tr("그림 없음") };
                                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t, crate::theme::font(11.0, Weight::Regular), p.muted);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                let mut flip = None;
                                for (j, l) in page.lines.iter().enumerate() {
                                    let mut t = rich(&l.text, 12.5, Weight::Regular, if l.dropped { p.warn } else { p.text });
                                    if l.dropped {
                                        t = t.strikethrough();
                                    }
                                    if ui.add(egui::Label::new(t).sense(Sense::click()).wrap()).clicked() {
                                        flip = Some(j);
                                    }
                                }
                                if let Some(j) = flip {
                                    imp::toggle_line(page, j);
                                }
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                if !page.label.is_empty() {
                                    ui.label(rich(format!("[{}]", page.label), 11.0, Weight::SemiBold, p.muted));
                                }
                                if page.out.is_empty() && !page.why.is_empty() {
                                    ui.label(rich(tr_args("{1} — 가져오지 않음", &[&tr(page.why)]), 12.0, Weight::Regular, p.muted));
                                } else {
                                    ui.add(egui::TextEdit::multiline(&mut page.out).desired_rows(2).desired_width(col - 6.0));
                                }
                            });
                        });
                        ui.separator();
                    }
                });
            });
        });
        ui.separator();
        let mut back = false;
        ui.horizontal(|ui| {
            let credit = &s.rows[cur].plan.credit;
            if !credit.is_empty() {
                ui.add(egui::Label::new(rich(tr_args("저작권: {1} → 곡 정보에 저장", &[credit]), 12.0, Weight::Regular, p.muted)).truncate());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                back = ui.add(Btn::new(tr("목록으로")).kind(Kind::Primary).size(Size::Sm)).clicked();
                let next = (cur + 1..s.rows.len()).find(|i| s.rows[*i].status.importable());
                let prev = (0..cur).rev().find(|i| s.rows[*i].status.importable());
                if ui.add(Btn::new(tr("다음 곡 ›")).size(Size::Sm).enabled(next.is_some())).clicked() {
                    go = next;
                }
                if ui.add(Btn::new(tr("‹ 이전 곡")).size(Size::Sm).enabled(prev.is_some())).clicked() {
                    go = prev;
                }
            });
        });
        if let Some(i) = go {
            s.view = Some(i);
        }
        if back {
            s.view = None;
        }
    }
}

/// 창을 그리는 중(상태 잠금 안)에 고른 파일은 다음 틀에서 읽는다
static QUEUE: crate::uistate::Global<Vec<PathBuf>> = crate::uistate::Global::new(Default::default);

fn queue(paths: Vec<PathBuf>) {
    *QUEUE.lock() = paths;
}

/// 틀 앞에서 한 번 (창 그리기 전)
pub fn drain() {
    let p = std::mem::take(&mut *QUEUE.lock());
    if !p.is_empty() {
        load(p);
    }
}
