//! 설정 → 웹 계정 · 클라우드 분류에 줄마다 덧붙이는 구획 (webacct_ui::panel 의 extra, 로그인 여부와 상관없이 불림).
//! 릴리스 줄(rust)에는 클라우드 연결이 아직 없어 비어 있다. 웹판 줄은 여기에 '송출 · 원격 연결' · '자료 동기화'를 그린다.
use eframe::egui;
use wp_core::core::Shared;

pub fn section(_ui: &mut egui::Ui, _core: &Shared) {}
