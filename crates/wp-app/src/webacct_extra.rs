//! 설정 → 웹 계정 · 클라우드 분류에 줄마다 덧붙이는 구획 (webacct_ui::panel 의 extra, 로그인 여부와 상관없이 불림).
//! 웹판 줄: 시안 1-C 의 '송출 · 원격 연결 (기존 클라우드 연결)' · '자료 동기화', 그리고 '고급' 수동 연결 열쇠 (사관님 결정 Q2 · Q8).
//! - 웹 계정으로 로그인했으면 연결 열쇠 칸 없이 켜기 · 받을 것 · 동기화만 (열쇠는 고른 교회 + 보관함의 PC 열쇠).
//! - 예전에 손으로 넣은 '교회.열쇠' 는 그대로 쓰고(cloud.source 를 정하지 않았으면), [웹 계정으로 바꾸기] 를 보여 준다.
use eframe::egui;
use wp_core::core::Shared;

pub fn section(ui: &mut egui::Ui, core: &Shared) {
    #[cfg(not(target_arch = "wasm32"))]
    imp(ui, core);
    #[cfg(target_arch = "wasm32")]
    let _ = (ui, core); // 브라우저 조작 화면은 그 자체가 클라우드 쪽 — 설치판 연결 칸이 없다
}

#[cfg(not(target_arch = "wasm32"))]
fn imp(ui: &mut egui::Ui, core: &Shared) {
    use egui::RichText;
    use serde_json::json;
    use wp_core::i18n::tr;
    let p = crate::theme::pal();
    let (s, manual) = {
        let c = core.lock();
        (c.settings.get().clone(), wp_core::cloud::has_manual_key(&c))
    };
    let acct = wp_core::webacct::current(&s);
    let source = wp_core::cloud::source_of(&s, manual);
    let set_source = |v: &str| {
        let mut c = core.lock();
        c.settings.update(|d| d["cloud"]["source"] = json!(v));
        c.emit(wp_core::core::Ev::Ui);
    };
    if let Some(a) = &acct {
        crate::widgets::group_head(ui, &tr("송출 · 원격 연결 (클라우드)"));
        if source == "manual" {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("'고급'에 손으로 넣은 연결 열쇠를 쓰는 중입니다.")).small().color(p.warn));
                let r = ui.add(crate::widgets::Btn::new(tr("웹 계정으로 바꾸기")).size(crate::widgets::Size::Sm));
                crate::widgets::mark("cloud-use-account", r.rect);
                if r.clicked() {
                    set_source("account");
                }
            });
        } else if !wp_core::webacct::can_send(&a.role) {
            ui.label(RichText::new(tr("보기만 역할이라 이 교회로 송출 화면을 보내지 않습니다.")).small().color(p.warn));
        } else {
            ui.label(RichText::new(wp_core::i18n::tr_args("{1} · 주소 · 열쇠 자동 연결 (웹 계정)", &[&a.name])).small().color(p.text2));
        }
        crate::cloud_ui::send_section(ui, core);
        crate::cloudsync_ui::section(ui, core);
    }
    ui.add_space(6.0);
    egui::CollapsingHeader::new(tr("고급: 클라우드 수동 연결 (교회 ID · 연결 열쇠)")).id_salt("webacct-cloud-manual").show(ui, |ui| {
        ui.add(egui::Label::new(RichText::new(tr("웹 계정 로그인을 쓰지 않거나, 주인 화면에서 만든 '설치판 연결' 열쇠를 그대로 쓸 때만 넣습니다.")).small().color(p.muted)).wrap());
        if acct.is_some() {
            let mut m = source == "manual";
            if ui.checkbox(&mut m, tr("웹 계정 대신 아래 열쇠로 연결")).changed() {
                set_source(if m { "manual" } else { "account" });
            }
        }
        crate::cloud_ui::manual_section(ui, core);
        if acct.is_none() {
            crate::cloud_ui::send_section(ui, core);
            crate::cloudsync_ui::section(ui, core);
        }
    });
}
