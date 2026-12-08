//! 비상용 예배 세트 (큐시트 메뉴): 지금 큐시트를 파일 하나로 저장 · 다른 PC 에서 열기 (wp_core::serviceset)

use crate::app::App;
use crate::widgets_win as win;
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use wp_core::i18n::{tr, tr_args};

#[derive(Default)]
struct St {
    open: bool,
    busy: bool,
    ok: bool,
    text: String,
    warnings: Vec<String>,
    /// 풀어 놓은 세트 (이 폴더로 다시 켜기)
    dir: Option<PathBuf>,
    /// 메뉴에서 고른 것 (Some(true) = 저장) — 파일 고르기는 다음 프레임에
    ask: Option<bool>,
}

pub fn ask(save: bool) {
    ST.lock().ask = Some(save);
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(Default::default);

fn begin(text: String) {
    *ST.lock() = St { open: true, busy: true, text, ..Default::default() };
}

fn finish(r: Result<(String, Vec<String>, Option<PathBuf>), String>) {
    let mut s = ST.lock();
    s.busy = false;
    match r {
        Ok((text, warnings, dir)) => (s.ok, s.text, s.warnings, s.dir) = (true, text, warnings, dir),
        Err(e) => (s.ok, s.text) = (false, e),
    }
}

fn strings(v: &serde_json::Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

impl App {
    /// 지금 큐시트 → out (.wpset)
    pub(crate) fn save_set_to(&mut self, ctx: egui::Context, out: PathBuf) {
        begin(tr("예배 세트를 만드는 중…"));
        let plan = wp_core::serviceset::plan(&self.core.lock());
        let plan = match plan {
            Ok(p) => p,
            Err(e) => return finish(Err(format!("{e:#}"))),
        };
        crate::uistate::spawn(move || {
            finish(wp_core::serviceset::write(&plan, &out).map(|v| {
                let mb = format!("{:.1}", v["size"].as_f64().unwrap_or(0.0) / 1048576.0);
                (tr_args("예배 세트를 저장했습니다 ({1}MB): {2}", &[&mb, &out.display()]), strings(&v["warnings"]), None)
            }).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// .wpset → 이 PC 의 자료 폴더 안 sets/ 에 풀기
    pub(crate) fn open_set_file(&mut self, ctx: egui::Context, file: PathBuf) {
        begin(tr("예배 세트를 푸는 중…"));
        let local = self.core.lock().settings.get().clone();
        let base = self.data_dir.clone();
        crate::uistate::spawn(move || {
            finish(wp_core::serviceset::open_set(&base, &file, &local).map(|v| {
                (tr_args("'{1}' 세트를 풀었습니다. 이 PC 의 자료는 그대로입니다.", &[&v["name"].as_str().unwrap_or("")]), strings(&v["warnings"]), v["dir"].as_str().map(PathBuf::from))
            }).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    pub(crate) fn save_set_dialog(&mut self, ctx: egui::Context) {
        let name = self.core.lock().cue.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        let name: String = name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
        let name = format!("{}-{}.{}", tr("예배세트"), name.trim(), wp_core::serviceset::EXT);
        if let Some(f) = rfd::FileDialog::new().set_title(tr("비상용 예배 세트 저장")).set_file_name(name).add_filter(tr("예배 세트"), &[wp_core::serviceset::EXT]).save_file() {
            self.save_set_to(ctx, f);
        }
    }

    pub(crate) fn open_set_dialog(&mut self, ctx: egui::Context) {
        if let Some(f) = rfd::FileDialog::new().set_title(tr("비상용 예배 세트 열기")).add_filter(tr("예배 세트"), &[wp_core::serviceset::EXT]).pick_file() {
            self.open_set_file(ctx, f);
        }
    }

    pub(crate) fn set_window(&mut self, ctx: &egui::Context) {
        let asked = ST.lock().ask.take();
        match asked {
            Some(true) => self.save_set_dialog(ctx.clone()),
            Some(false) => self.open_set_dialog(ctx.clone()),
            None => {}
        }
        let mut open = ST.lock().open;
        if !open {
            return;
        }
        let mut start: Option<PathBuf> = None;
        win::window(ctx, "serviceset", tr("비상용 예배 세트"), [520.0, 380.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            let s = ST.lock();
            if s.busy {
                win::busy(ui, &s.text);
                return;
            }
            win::status(ui, if s.ok { win::Tone::Ok } else { win::Tone::Error }, &s.text);
            if !s.warnings.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(tr("옮기기 전에 확인할 것")).strong());
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    for w in &s.warnings {
                        ui.add(egui::Label::new(format!("• {w}")).wrap());
                    }
                });
            }
            if let Some(dir) = &s.dir {
                ui.add_space(6.0);
                win::hint(ui, &tr("'이 세트로 다시 켜기' 를 누르면 지금 창을 닫고 세트만 담긴 창을 켭니다. 다음에 평소처럼 켜면 이 PC 의 자료로 돌아옵니다."));
                win::footer(ui, |ui| {
                    if ui.add(win::primary(tr("이 세트로 다시 켜기"))).clicked() {
                        start = Some(dir.clone());
                    }
                });
            }
        });
        ST.lock().open = open;
        if let Some(dir) = start {
            match restart_with(&dir, &[]) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.core.lock().notify(e, "error"),
            }
        }
    }
}

/// 이 프로그램이 끝나면 `--data <dir>` 로 다시 켠다
pub(crate) fn restart_with(dir: &std::path::Path, extra: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg("--data").arg(dir).arg("--wait-pid").arg(std::process::id().to_string()).args(extra).spawn().map(|_| ()).map_err(|e| tr_args("프로그램을 다시 켜지 못했습니다: {1}", &[&e]))
}
