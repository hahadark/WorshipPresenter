//! 순서 편집칸의 '악보' 줄: 그림 · PDF 를 붙이면 찬양팀 패드에 보인다 (wp_core::teamview)

use crate::app::App;
use crate::widgets::{Btn, Size};
use eframe::egui;
use serde_json::{json, Value};
use std::path::PathBuf;
use wp_core::core::Shared;
use wp_core::i18n::{tr, tr_args};

#[derive(Default)]
struct St {
    busy: bool,
    /// (순서 id, 붙일 주소들 또는 오류)
    done: Option<(String, Result<Vec<String>, String>)>,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

/// 파일들을 다른 스레드에서 복사 · 변환한 뒤 그 순서에 붙인다
pub(crate) fn attach(ctx: egui::Context, core: &Shared, item_id: String, files: Vec<PathBuf>) {
    let dir = core.lock().data_dir.clone();
    ST.lock().busy = true;
    crate::uistate::spawn(move || {
        let r = wp_core::teamview::import_sheets(&dir, &files).map_err(|e| format!("{e:#}"));
        let mut s = ST.lock();
        s.busy = false;
        s.done = Some((item_id, r));
        drop(s);
        ctx.request_repaint();
    });
}

/// 편집칸 줄. 바뀌면 true
pub(crate) fn row(ui: &mut egui::Ui, e: &mut Value, core: &Shared) -> bool {
    let n = e["sheets"].as_array().map(|a| a.len()).unwrap_or(0);
    let busy = ST.lock().busy;
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let p = crate::theme::pal();
        let text = if busy { tr("악보를 넣는 중…") } else if n == 0 { tr("붙인 악보 없음 (패드에는 가사와 코드가 보입니다)") } else { tr_args("악보 {1}쪽", &[&n]) };
        ui.label(crate::theme::rich(text, 14.0, crate::theme::Weight::Regular, p.muted));
        let b = ui.add(Btn::new(tr("악보 붙이기…")).icon("image").size(Size::Sm).enabled(!busy).tooltip(tr("찬양팀 패드에 보일 악보 그림 · PDF. 여러 개를 고르면 이름 순서대로 붙습니다.")));
        if b.clicked() {
            if let Some(mut files) = rfd::FileDialog::new().add_filter(tr("악보 (그림 · PDF)"), &["png", "jpg", "jpeg", "webp", "gif", "bmp", "pdf"]).pick_files() {
                files.sort();
                if let Some(id) = e["id"].as_str() {
                    attach(ui.ctx().clone(), core, id.to_string(), files);
                }
            }
        }
        if n > 0 && ui.add(Btn::new(tr("떼기")).size(Size::Sm)).clicked() {
            e["sheets"] = json!([]);
            changed = true;
        }
    });
    changed
}

impl App {
    pub(crate) fn apply_sheets(&mut self) {
        let Some((id, r)) = ST.lock().done.take() else { return };
        let mut c = self.core.lock();
        match r {
            Ok(urls) => {
                if c.add_sheets(&id, &urls) {
                    c.notify(tr_args("악보 {1}쪽을 붙였습니다.", &[&urls.len()]), "ok");
                    // 열어 둔 편집칸의 사본도 맞춘다 (안 맞추면 다음 고침이 악보를 지운다)
                    let sheets = c.cue.as_ref().and_then(|c| c.items.iter().find(|x| x["id"] == id.as_str())).map(|x| x["sheets"].clone());
                    if let (Some(s), Some((key, e))) = (sheets, self.edit.as_mut()) {
                        if *key == id {
                            e["sheets"] = s;
                        }
                    }
                } else {
                    c.notify(tr("악보를 붙일 순서를 찾지 못했습니다."), "warn");
                }
            }
            Err(e) => c.notify(e, "warn"),
        }
    }
}
