//! 교독문 창 (큐시트 → 교독문): 번호 · 제목으로 찾아 순서에 넣거나 바로 송출. 자료는 사용자가 파일로 가져온다 (readings.rs)

use crate::app::{App, picked_sel};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, RichText};
use wp_core::i18n::{tr, tr_args};
use wp_core::readings::{self, Book};

#[derive(Default)]
struct St {
    open: bool,
    book: Option<Book>,
    q: String,
    sel: Option<u32>,
    note: String,
    focus: bool,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

pub fn open() {
    let mut s = ST.lock();
    s.open = true;
    s.focus = true;
    s.book = None; // 열 때 파일을 새로 읽는다
}

impl App {
    pub(crate) fn readings_window(&mut self, ctx: &egui::Context) {
        let mut open = ST.lock().open;
        if !open {
            return;
        }
        // (교독문, 번호, 바로 송출인지)
        let mut put: Option<(wp_core::readings::Reading, u32, bool)> = None;
        crate::widgets_win::window(ctx, "readings", tr("교독문"), [520.0, 580.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            let p = crate::theme::pal();
            let mut st = ST.lock();
            if st.book.is_none() {
                st.book = Some(readings::load(&self.data_dir));
            }
            let book = st.book.take().unwrap_or_default();
            let mut reload = false; // 가져오기 · 지우기 뒤에는 다음 프레임에 파일을 다시 읽는다
            ui.horizontal(|ui| {
                if ui.add(Btn::new(tr("파일 가져오기…")).icon("download").size(Size::Sm)).clicked() {
                    if let Some(f) = rfd::FileDialog::new().set_title(tr("교독문 파일")).add_filter(tr("글 · JSON"), &["txt", "json"]).pick_file() {
                        st.note = match readings::import(&self.data_dir, &f) {
                            Ok((n, total)) => tr_args("{1}편을 가져왔습니다 (모두 {2}편)", &[&n, &total]),
                            Err(e) => e,
                        };
                        reload = true;
                    }
                }
                if !book.is_empty() && widgets::confirm_delete(ui, egui::Id::new("readings-clear"), &tr("모두 지우기"), &tr("가져온 교독문을 모두 지울까요? 큐시트에 넣은 순서는 남습니다.")) {
                    readings::clear(&self.data_dir);
                    reload = true;
                    st.sel = None;
                    st.note.clear();
                }
            });
            if !st.note.is_empty() {
                ui.label(RichText::new(&st.note).small().color(p.muted));
            }
            if book.is_empty() {
                ui.add_space(8.0);
                ui.label(tr("교회에서 쓰는 교독문 파일을 한 번 가져오면 번호나 제목으로 찾아 넣을 수 있습니다. 교독문 본문은 저작권이 있어 프로그램에 들어 있지 않습니다."));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("글 파일 모양 (.txt)")).strong());
                ui.label(RichText::new(tr("1. 제목\n첫째 줄 (인도자)\n둘째 줄 (회중)\n(다같이)\n마지막 줄")).monospace().color(p.text2));
                ui.label(RichText::new(tr("번호 줄 아래의 줄은 인도자 · 회중이 번갈아 읽습니다.")).small().color(p.muted));
            } else {
                let r = ui.add(egui::TextEdit::singleline(&mut st.q).hint_text(tr("번호 · 제목 · 본문 낱말")).desired_width(f32::INFINITY));
                if std::mem::take(&mut st.focus) {
                    r.request_focus();
                }
                let hits = readings::search(&book, &st.q);
                if st.sel.is_none_or(|n| !hits.contains(&n)) {
                    st.sel = hits.first().copied();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(n) = st.sel {
                        put = Some((book[&n].clone(), n, false));
                    }
                }
                ui.label(RichText::new(tr_args("{1}편", &[&hits.len()])).small().color(p.muted));
                egui::ScrollArea::vertical().id_salt("readings-list").max_height(220.0).auto_shrink([false, false]).show(ui, |ui| {
                    for n in &hits {
                        let row = ui.selectable_label(st.sel == Some(*n), format!("{n}. {}", book[n].title));
                        widgets::mark(&format!("reading-{n}"), row.rect);
                        if row.clicked() {
                            st.sel = Some(*n);
                        }
                        if row.double_clicked() {
                            put = Some((book[n].clone(), *n, true));
                        }
                    }
                });
                ui.separator();
                if let Some(x) = st.sel.and_then(|n| book.get(&n).map(|r| (n, r))) {
                    egui::ScrollArea::vertical().id_salt("readings-body").max_height(140.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.label(RichText::new(&x.1.text).color(p.text2));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add(Btn::new(tr("순서에 넣기")).icon("plus").kind(Kind::Primary)).on_hover_text(tr("고른 순서 다음에 넣습니다 (Enter)")).clicked() {
                            put = Some((x.1.clone(), x.0, false));
                        }
                        if ui.add(Btn::new(tr("바로 송출")).icon("radio")).on_hover_text(tr("순서에 넣고 곧바로 송출합니다 (두 번 눌러도 됩니다)")).clicked() {
                            put = Some((x.1.clone(), x.0, true));
                        }
                    });
                }
            }
            if reload {
                ui.ctx().request_repaint();
            } else {
                st.book = Some(book);
            }
        });
        if let Some((r, n, send)) = put {
            let mut c = self.core.lock();
            let at = self.sel.map(|s| s + 1);
            picked_sel(&mut self.sel, &mut self.edit, c.add_picked_item(readings::item(n, &r), at, true));
            // 바로 송출 방식이면 넣을 때 이미 나갔다
            if send && c.settings.get()["previewMode"].as_bool().unwrap_or(true) {
                c.send_preview();
            }
        }
        ST.lock().open = open;
    }

    /// 성찬 예식 기본 틀(제목 · 제정의 말씀 · 나눔 글)을 고른 순서 다음에 한 번에 넣는다
    pub(crate) fn add_communion(&mut self) {
        let mut c = self.core.lock();
        let first = c.add_communion(self.sel.map(|s| s + 1));
        self.sel = Some(first);
        self.edit = None;
    }
}
