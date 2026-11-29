//! [웹판] 처음 들어온 사람에게 한 번 보이는 짧은 안내 창 (2026-11-29). 글 · 띄울지는 web_guide.rs (설치판 시험).
//! 닫으면 이 브라우저 설정(webGuideSeen)에 적어 다시 안 뜬다. 도움말 메뉴 '처음 안내 다시 보기' 로 다시.
use crate::web_guide::{should_show, SEEN_KEY, TIPS};
use eframe::egui;
use serde_json::json;
use std::cell::Cell;
use wp_core::core::Shared;

thread_local! {
    static OPEN: Cell<Option<bool>> = const { Cell::new(None) };
}

/// 도움말 메뉴 '처음 안내 다시 보기'
pub fn reopen() {
    OPEN.with(|o| o.set(Some(true)));
}

pub fn ui(ctx: &egui::Context, core: &Shared) {
    let open = OPEN.with(|o| o.get()).unwrap_or_else(|| {
        let seen = core.try_lock().map(|g| g.settings.get()[SEEN_KEY] == json!(true)).unwrap_or(true);
        let v = should_show(seen, super::cloud::authed(), super::cloud::demo());
        OPEN.with(|o| o.set(Some(v)));
        v
    });
    if !open {
        return;
    }
    let mut close = false;
    egui::Window::new("처음 오셨나요? — 웹 조작 화면 쓰는 법")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .default_width(460.0)
        .show(ctx, |ui| {
            for (h, t) in TIPS {
                ui.label(egui::RichText::new(*h).strong());
                ui.label(*t);
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                if ui.button("도움말 자세히 (새 탭)").clicked() {
                    super::menu::open_link("/help");
                }
                if ui.button("닫기").clicked() {
                    close = true;
                }
            });
        });
    if close {
        OPEN.with(|o| o.set(Some(false)));
        if let Some(mut g) = core.try_lock() {
            g.settings.update(|d| d[SEEN_KEY] = json!(true));
        }
    }
}
