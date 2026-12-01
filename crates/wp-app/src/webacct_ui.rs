//! 설정 → [웹 계정 · 클라우드] (사관님 결정 Q2): 로그인 전 · 중 · 후, 교회 고르기, 교회 중계 큐 자동 따라가기 (시안 1-A · 1-B · 1-C).
//! 따로 띄운 외부 큐(cueLink.enabled · url · token)와 웹판 주소는 같은 분류의 '고급'에 그대로 (Q8).
//! wp_core::webacct 가 네트워크 · 보관함을 맡고, 여기는 그리기만 (송출 화면을 기다리게 하지 않는다).

use crate::widgets::{mark, Btn, Kind as BtnKind, Size};
use eframe::egui::{self, RichText};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use wp_core::core::{Ev, Shared};
use wp_core::i18n::{tr, tr_args};
use wp_core::webacct;

/// 메뉴 · 다른 창에서 '이 분류를 열어 달라' (track_c 가 프레임마다 가져간다)
static OPEN_REQ: AtomicBool = AtomicBool::new(false);
pub fn request_open() {
    OPEN_REQ.store(true, Ordering::SeqCst);
}
pub fn take_open_request() -> bool {
    OPEN_REQ.swap(false, Ordering::SeqCst)
}

struct St {
    manual: String,
    confirm_logout: bool,
    refreshed: Option<std::time::Instant>,
    msg: String,
    copied_at: Option<std::time::Instant>,
    fallback_url: Option<(String, String)>,
}
static ST: Lazy<Mutex<St>> = Lazy::new(|| Mutex::new(St { manual: String::new(), confirm_logout: false, refreshed: None, msg: String::new(), copied_at: None, fallback_url: None }));

fn open_or_fallback(url: String) {
    match wp_core::trackd::open_link(&url) {
        Ok(()) => ST.lock().fallback_url = None,
        Err(e) => ST.lock().fallback_url = Some((url, e)),
    }
}

fn copy_url(ui: &egui::Ui, url: &str) {
    ui.ctx().copy_text(url.to_string());
    ST.lock().copied_at = Some(std::time::Instant::now());
}

fn recently_copied() -> bool {
    ST.lock().copied_at.is_some_and(|t| t.elapsed().as_secs() < 4)
}

fn set(core: &Shared, f: impl FnOnce(&mut Value)) {
    let mut c = core.lock();
    c.settings.update(f);
    c.emit(Ev::Ui);
}

fn sunken<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = crate::theme::pal();
    egui::Frame::new()
        .fill(p.sunken)
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(crate::theme::cr(crate::theme::Rad::Md))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn note(ui: &mut egui::Ui, text: &str) {
    let p = crate::theme::pal();
    ui.add(egui::Label::new(RichText::new(text).small().color(p.muted)).wrap());
}

fn step_guide(ui: &mut egui::Ui, text: &str) {
    let p = crate::theme::pal();
    ui.add(egui::Label::new(RichText::new(text).color(p.text2)).wrap());
}

fn url_fallback_box(ui: &mut egui::Ui, url: &str, err: &str, primary_copy: bool, copy_mark: &str, closable: bool) {
    let p = crate::theme::pal();
    egui::Frame::new()
        .fill(p.panel2)
        .stroke(egui::Stroke::new(1.0, p.warn))
        .corner_radius(crate::theme::cr(crate::theme::Rad::Sm))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !err.is_empty() {
                ui.add(egui::Label::new(RichText::new(tr_args("사유: {1}", &[&err])).small().color(p.warn)).wrap());
            }
            let r = ui.add(egui::Label::new(RichText::new(url).monospace().small().color(p.text)).wrap().selectable(true));
            mark("webacct-fallback-url", r.rect);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let kind = if primary_copy { BtnKind::Primary } else { BtnKind::Default };
                let btn = ui.add(Btn::new(tr("주소 복사")).icon("copy").kind(kind).size(Size::Sm));
                mark(copy_mark, btn.rect);
                if btn.clicked() {
                    copy_url(ui, url);
                }
                if recently_copied() {
                    ui.label(RichText::new(tr("주소를 복사했습니다")).small().color(p.ok_text));
                }
                if closable && ui.add(Btn::new(tr("닫기")).size(Size::Sm)).clicked() {
                    ST.lock().fallback_url = None;
                }
            });
        });
}

/// 화면 맨 위 짧은 기능 설명 + '자세히' 도움말
fn intro(ui: &mut egui::Ui, s: &Value) {
    let p = crate::theme::pal();
    let r = egui::Frame::new()
        .fill(p.panel2)
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(crate::theme::cr(crate::theme::Rad::Md))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(tr("웹판 계정으로 이 PC를 연결해 교회 자료와 중계 큐를 함께 쓰는 기능입니다.")).strong().color(p.text)).wrap());
            ui.add_space(4.0);
            note(ui, &tr("• 로그인하면: 송출 중인 곡과 절이 교회 중계 큐(카메라·스위처·찬양팀 화면)에 자동으로 따라가고, 같은 계정의 교회 자료와 연결됩니다."));
            note(ui, &tr("• 로그인하지 않아도: 이 PC의 예배 송출, 성경 검색, 큐시트 기능은 모두 그대로 쓸 수 있습니다."));
            ui.add_space(4.0);
            let head = egui::CollapsingHeader::new(tr("자세히")).id_salt("webacct-help").show(ui, |ui| {
                ui.add_space(2.0);
                ui.label(RichText::new(tr("어떻게 연결하나요?")).small().strong().color(p.text));
                note(ui, &tr("[웹 계정으로 로그인]을 누르면 기본 브라우저에 웹판 승인 화면이 열립니다. 웹판 계정(구글 등)으로 로그인하고, 이 화면에 뜬 숫자 6자리가 같은지 확인한 뒤 [허용]을 누르면 연결됩니다."));
                ui.add_space(4.0);
                ui.label(RichText::new(tr("비밀번호와 계정 안전")).small().strong().color(p.text));
                note(ui, &tr("구글 비밀번호나 로그인 토큰은 이 PC에 저장하지 않습니다. 이 PC에서만 쓰는 연결 열쇠만 운영체제 보관함(Windows 자격 증명 · 맥 키체인)에 저장하며, 언제든 로그아웃하거나 웹판에서 연결을 끊을 수 있습니다."));
                ui.add_space(4.0);
                ui.label(RichText::new(tr("웹판 계정이 없다면?")).small().strong().color(p.text));
                note(ui, &tr_args("웹판에서 무료로 교회를 만들거나, 교회 담당자에게 초대를 받아 시작할 수 있습니다. (웹판 주소: {1})", &[&webacct::base_url(s)]));
                ui.add_space(4.0);
                ui.label(RichText::new(tr("여러 PC에서 함께 쓰기")).small().strong().color(p.text));
                note(ui, &tr("교회 방송실 PC, 목양실 PC, 집 PC 등에 각각 로그인해 같은 교회에 연결할 수 있습니다. 로그아웃해도 이 PC에 저장된 큐시트와 성경 자료는 지워지지 않습니다."));
            });
            mark("webacct-help", head.header_response.rect);
        })
        .response;
    mark("webacct-intro", r.rect);
}

/// 보관함 이름 (화면 바닥 줄)
fn vault_name() -> String {
    tr(if cfg!(target_os = "macos") { "맥 키체인에 보관 중" } else { "Windows 자격 증명에 보관 중" })
}

/// 웹 계정 분류 전체. extra: 줄마다 다른 구획(웹판 줄의 '송출 · 원격 연결' · '자료 동기화' · 수동 연결 열쇠)을 맨 아래에 그린다 (로그인 여부와 상관없이 — 안에서 가린다)
pub fn panel(ui: &mut egui::Ui, core: &Shared, extra: &mut dyn FnMut(&mut egui::Ui, &Shared)) {
    let s = core.lock().settings.get().clone();
    let st = webacct::login_status();
    let phase = st["phase"].as_str().unwrap_or("idle").to_string();
    intro(ui, &s);
    ui.add_space(8.0);
    if webacct::logged_in(&s) && phase != "starting" && phase != "waiting" && phase != "exchanging" {
        logged_in(ui, core, &s, &st);
    } else if matches!(phase.as_str(), "starting" | "waiting" | "exchanging") {
        waiting(ui, core, &st);
    } else {
        logged_out(ui, core, &s, &st);
    }
    extra(ui, core);
    if webacct::logged_in(&s) {
        let p = crate::theme::pal();
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            crate::widgets::status_mark(ui, "ok");
            ui.label(RichText::new(vault_name()).small().color(p.muted));
            ui.label(RichText::new(tr("· 로그아웃하면 이 PC 의 열쇠를 지우고 보내기를 멈춥니다 (PC 안 자료는 그대로).")).small().color(p.muted));
        });
    }
    // 로그인 · 로그아웃 · 교회 목록이 바뀌는 것을 보이게
    if phase != "idle" && phase != "done" {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
}

// ---------------- 1-A 로그인 전 ----------------
fn logged_out(ui: &mut egui::Ui, core: &Shared, s: &Value, st: &Value) {
    let p = crate::theme::pal();
    sunken(ui, |ui| {
        ui.label(RichText::new(tr("로그인되어 있지 않습니다")).strong().color(p.text));
        step_guide(ui, &tr("지금 할 일: 아래 [웹 계정으로 로그인]을 누르면 기본 브라우저에 승인 화면이 열립니다."));
        ui.add_space(6.0);
        let r = ui.add(Btn::new(tr("웹 계정으로 로그인")).icon("external-link").kind(BtnKind::Primary));
        mark("webacct-login", r.rect);
        if r.clicked() {
            webacct::start_login(core);
        }
        let notice = s["webAccount"]["notice"].as_str().unwrap_or("");
        if !notice.is_empty() {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(notice).small().color(p.warn)).wrap());
        }
        if st["phase"] == "error" {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(st["error"].as_str().unwrap_or("")).small().color(p.danger_text)).wrap());
        }
    });
}

// ---------------- 1-B 로그인 중 ----------------
fn waiting(ui: &mut egui::Ui, core: &Shared, st: &Value) {
    let p = crate::theme::pal();
    let phase = st["phase"].as_str().unwrap_or("waiting");
    let url = st["url"].as_str().unwrap_or("");
    let browser_err = st["browserError"].as_str().unwrap_or("");
    sunken(ui, |ui| {
        if phase == "starting" {
            ui.label(RichText::new(tr("로그인을 준비하고 있습니다")).strong().color(p.text));
            step_guide(ui, &tr("지금 할 일: 웹판에 연결 요청을 보내는 중입니다. 잠시만 기다려 주세요."));
            ui.add_space(6.0);
            let r = ui.add(Btn::new(tr("취소")).size(Size::Sm));
            mark("webacct-cancel", r.rect);
            if r.clicked() {
                webacct::cancel_login();
            }
            return;
        }
        if phase == "exchanging" {
            ui.label(RichText::new(tr("연결을 마무리하는 중입니다")).strong().color(p.text));
            step_guide(ui, &tr("지금 할 일: 브라우저 승인을 확인하고 이 PC를 연결하고 있습니다. 잠시만 기다려 주세요."));
            return;
        }
        if browser_err.is_empty() {
            ui.label(RichText::new(tr("브라우저에서 로그인을 마무리해 주세요")).strong().color(p.text));
            step_guide(ui, &tr("지금 할 일: 열린 브라우저에서 로그인한 뒤, 아래 숫자 6자리가 같은지 확인하고 [허용]을 눌러 주세요."));
        } else {
            ui.label(RichText::new(tr("기본 브라우저를 열지 못했습니다 — 주소를 복사해서 직접 열어 주세요")).strong().color(p.warn));
            step_guide(ui, &tr("지금 할 일: 아래 [주소 복사]를 눌러 크롬·엣지 같은 브라우저 주소창에 붙여 넣고, 숫자 6자리를 확인한 뒤 [허용]을 눌러 주세요."));
            ui.add_space(6.0);
            url_fallback_box(ui, url, browser_err, true, "webacct-copy-url", false);
        }
        ui.add_space(8.0);
        let code = st["code"].as_str().unwrap_or("");
        let shown = if code.len() == 6 { format!("{} — {}", &code[..3], &code[3..]) } else { code.to_string() };
        ui.horizontal(|ui| {
            let r = ui.label(RichText::new(shown).monospace().size(24.0).strong().color(p.text));
            mark("webacct-code", r.rect);
            let left = ((st["expiresAt"].as_i64().unwrap_or(0) - wp_core::util::now_ms()) / 1000).max(0);
            ui.vertical(|ui| {
                ui.label(RichText::new(tr_args("확인 코드 · 남은 시간 {1}:{2}", &[&(left / 60), &format!("{:02}", left % 60)])).small().color(p.muted));
                ui.label(RichText::new(tr("받는 주소: 127.0.0.1 (이 PC 안에서만)")).small().color(p.muted));
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let reopen = ui.add(Btn::new(tr("브라우저 다시 열기")).icon("external-link").size(Size::Sm));
            mark("webacct-reopen", reopen.rect);
            if reopen.clicked() {
                let _ = webacct::reopen_browser();
            }
            if browser_err.is_empty() {
                let copy = ui.add(Btn::new(tr("주소 복사")).icon("copy").size(Size::Sm));
                mark("webacct-copy-url", copy.rect);
                if copy.clicked() {
                    copy_url(ui, url);
                }
                if recently_copied() {
                    ui.label(RichText::new(tr("주소를 복사했습니다")).small().color(p.ok_text));
                }
            }
            let r = ui.add(Btn::new(tr("취소")).size(Size::Sm));
            mark("webacct-cancel", r.rect);
            if r.clicked() {
                webacct::cancel_login();
            }
        });
    });
    ui.add_space(6.0);
    egui::CollapsingHeader::new(tr("브라우저에서 허용했는데도 자동으로 안 돌아오나요? (코드 직접 입력)")).id_salt("webacct-manual").show(ui, |ui| {
        note(ui, &tr("교회 PC 방화벽 · 보안 프로그램이 이 PC 안 연결을 막은 경우, 브라우저 끝 화면의 1회용 마무리 코드를 여기에 넣으세요."));
        ui.horizontal(|ui| {
            let mut s = ST.lock();
            let r = ui.add(egui::TextEdit::singleline(&mut s.manual).hint_text("K7M-492").desired_width(120.0).char_limit(9));
            mark("webacct-manual-input", r.rect);
            let go = ui.add_enabled(s.manual.trim().len() >= 6, egui::Button::new(tr("연결 마무리")));
            mark("webacct-manual-go", go.rect);
            if go.clicked() {
                webacct::finish_manual(core, &s.manual);
                s.manual.clear();
            }
        });
        if let Some(e) = st["manualError"].as_str() {
            ui.label(RichText::new(e).small().color(crate::theme::pal().danger_text));
        }
    });
    note(ui, &tr("로그인을 기다리는 동안에도 예배 송출은 그대로 됩니다."));
}

// ---------------- 1-C 로그인 후 ----------------
fn logged_in(ui: &mut egui::Ui, core: &Shared, s: &Value, st: &Value) {
    let p = crate::theme::pal();
    let a = &s["webAccount"];
    // 열 때 교회 목록을 새로 (1분에 한 번, 따로 도는 스레드)
    {
        let mut st = ST.lock();
        if st.refreshed.is_none_or(|t| t.elapsed().as_secs() > 60) {
            st.refreshed = Some(std::time::Instant::now());
            let c2 = core.clone();
            let _ = std::thread::Builder::new().name("webacct-refresh-ui".into()).spawn(move || {
                if let Err(e) = webacct::refresh(&c2) {
                    ST.lock().msg = e;
                } else {
                    ST.lock().msg.clear();
                }
            });
        }
    }
    let conn = webacct::current(s);
    let who = a["who"].as_str().unwrap_or("");
    let role = conn.as_ref().map(|c| c.role.clone()).unwrap_or_default();
    let custom_on = s["cueLink"]["enabled"].as_bool().unwrap_or(false);
    let church_on = s["cueLink"]["church"].as_bool().unwrap_or(false);

    // 승인 후 / 연결 상태 한 줄 안내
    if st["phase"] == "done" {
        step_guide(ui, &tr("이 PC가 웹 계정에 연결되었습니다. 아래에서 교회를 확인하고 중계 큐를 켜면 송출할 때 자동으로 따라갑니다."));
        ui.add_space(4.0);
    } else if conn.is_some() && webacct::can_send(&role) {
        if church_on || custom_on {
            step_guide(ui, &tr("연결됨: 예배를 송출하면 선택한 교회의 중계 큐가 자동으로 따라갑니다."));
        } else {
            step_guide(ui, &tr("지금 할 일: 아래에서 교회를 확인하고 [교회 중계 큐]를 켜면 송출하는 곡이 중계 화면에 바로 따라갑니다."));
        }
        ui.add_space(4.0);
    }

    // 계정 줄
    egui::Frame::new().fill(p.panel2).stroke(egui::Stroke::new(1.0, p.line)).corner_radius(crate::theme::cr(crate::theme::Rad::Md)).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter().circle(rect.center(), 15.0, p.panel, egui::Stroke::new(1.0, p.line2));
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, who.chars().next().unwrap_or('?').to_string(), egui::FontId::proportional(13.0), p.text);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let r = ui.label(RichText::new(who).strong().color(p.text));
                    mark("webacct-who", r.rect);
                    if !role.is_empty() {
                        ui.label(RichText::new(tr(webacct::role_name(&role))).small().color(p.text2).background_color(p.panel));
                    }
                });
                let email = a["email"].as_str().unwrap_or("");
                let pc = a["pc"].as_str().unwrap_or("");
                ui.label(RichText::new([email, pc].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ")).small().color(p.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut st = ST.lock();
                if st.confirm_logout {
                    let yes = ui.add(Btn::new(tr("로그아웃")).kind(BtnKind::Warn).size(Size::Sm));
                    mark("webacct-logout-yes", yes.rect);
                    if yes.clicked() {
                        st.confirm_logout = false;
                        drop(st);
                        webacct::logout(core);
                        return;
                    }
                    if ui.add(Btn::new(tr("그만두기")).size(Size::Sm)).clicked() {
                        st.confirm_logout = false;
                    }
                } else {
                    let r = ui.add(Btn::new(tr("로그아웃")).size(Size::Sm).tooltip(tr("이 PC 의 웹 계정 열쇠를 지우고 웹판에서도 끊습니다. PC 안 자료는 그대로입니다.")));
                    mark("webacct-logout", r.rect);
                    if r.clicked() {
                        st.confirm_logout = true;
                    }
                    if role == "owner" && ui.add(Btn::new(tr("웹 주인 화면")).icon("external-link").size(Size::Sm)).clicked() {
                        drop(st);
                        open_or_fallback(format!("{}/owner", webacct::base_url(s)));
                        return;
                    }
                }
            });
        });
    });
    if ST.lock().confirm_logout {
        note(ui, &tr("로그아웃하면 이 PC 의 저장된 열쇠를 지우고 교회 중계 큐 · 클라우드 보내기를 멈춥니다 (PC 안 자료는 그대로)."));
    }
    if let Some((u, err)) = ST.lock().fallback_url.clone() {
        ui.add_space(6.0);
        ui.label(RichText::new(tr("기본 브라우저를 열지 못했습니다 — 아래 주소를 복사해서 브라우저에 붙여 넣어 주세요")).small().color(p.warn));
        url_fallback_box(ui, &u, &err, true, "webacct-fallback-copy", true);
    }
    let msg = ST.lock().msg.clone();
    if !msg.is_empty() {
        ui.add(egui::Label::new(RichText::new(tr_args("웹판 확인 못 함: {1} (마지막으로 받은 목록으로 씀)", &[&msg])).small().color(p.warn)).wrap());
    }
    ui.add_space(8.0);

    // 로그인 뒤 한 번 묻기 (Q8): 교회 중계 큐로 바꿀까요?
    if a["askCue"].as_bool().unwrap_or(false) && webacct::can_send(&role) && !(church_on && !custom_on) {
        sunken(ui, |ui| {
            ui.label(RichText::new(tr(if custom_on { "따로 띄운 외부 큐 대신 우리 교회 중계 큐로 바꿀까요?" } else { "송출하는 곡 · 부분을 우리 교회 중계 큐로 보낼까요?" })).strong());
            note(ui, &tr("웹판 중계 큐(카메라 · 스위처 · 찬양팀 휴대폰 화면)가 설치판에서 넘기는 곡과 부분을 따라갑니다. 넣어 둔 외부 큐 주소 · PIN 은 '고급'에 그대로 남습니다."));
            ui.horizontal(|ui| {
                let yes = ui.add(Btn::new(tr("교회 중계 큐로 보내기")).kind(BtnKind::Primary).size(Size::Sm));
                mark("webacct-ask-yes", yes.rect);
                if yes.clicked() {
                    set(core, |d| {
                        d["cueLink"]["enabled"] = json!(false);
                        d["cueLink"]["church"] = json!(true);
                    });
                    webacct::asked_cue(core);
                    wp_core::cuelink::resend(core);
                }
                let no = ui.add(Btn::new(tr("나중에")).size(Size::Sm));
                mark("webacct-ask-no", no.rect);
                if no.clicked() {
                    webacct::asked_cue(core);
                }
            });
        });
        ui.add_space(6.0);
    }

    // 연결된 교회
    let list: Vec<Value> = a["churches"].as_array().cloned().unwrap_or_default();
    crate::widgets::form_row(ui, &tr("연결된 교회"), |ui| {
        ui.vertical(|ui| {
            let label_of = |c: &Value| format!("{} ({})", c["name"].as_str().unwrap_or(""), tr(webacct::role_name(c["role"].as_str().unwrap_or(""))));
            if list.len() > 1 {
                let cur = conn.as_ref().map(|c| c.church.clone()).unwrap_or_default();
                let shown = list.iter().find(|c| c["id"].as_str() == Some(cur.as_str())).map(label_of).unwrap_or_default();
                let r = egui::ComboBox::from_id_salt("webacct-church").selected_text(shown).width(ui.available_width().min(300.0)).show_ui(ui, |ui| {
                    for c in &list {
                        let id = c["id"].as_str().unwrap_or("");
                        let blocked = c["blocked"].as_bool().unwrap_or(false);
                        let text = if blocked { format!("{} — {}", label_of(c), tr("주인이 이 PC 를 끊음")) } else { label_of(c) };
                        if ui.add_enabled(!blocked, egui::Button::selectable(cur == id, text)).clicked() {
                            webacct::set_church(core, id);
                        }
                    }
                });
                mark("webacct-church", r.response.rect);
                note(ui, &tr("고른 교회로 중계 큐 · 클라우드 연결 · 자료 동기화가 함께 바뀝니다."));
            } else if let Some(c) = list.first() {
                ui.label(label_of(c));
            }
            if !list.is_empty() && conn.is_none() {
                // 계정의 교회를 모두 주인이 끊음 (계정 열쇠는 살아 있음)
                let r = ui.label(RichText::new(tr("이 교회 주인이 웹판에서 이 PC 연결을 끊었습니다. 다시 쓰려면 주인에게 부탁하거나 로그아웃 뒤 다시 로그인하세요.")).small().color(p.warn));
                mark("webacct-blocked", r.rect);
            } else if list.is_empty() {
                ui.label(RichText::new(tr("이 계정이 들어간 교회가 없습니다. 웹판에서 교회를 만들거나 초대를 받아 주세요.")).color(p.warn));
            }
            if !role.is_empty() && !webacct::can_send(&role) {
                ui.label(RichText::new(tr("보기만 역할이라 이 교회로는 송출 · 중계 큐를 보내지 않습니다 (자료 받기만).")).small().color(p.warn));
            }
        });
    });

    // 중계 큐 자동 따라가기 (기존 '외부 큐 연동' 합침)
    crate::widgets::group_head(ui, &tr("중계 큐 자동 따라가기"));
    let ok_role = webacct::can_send(&role);
    let mut on = church_on;
    crate::widgets::form_row(ui, &tr("교회 중계 큐"), |ui| {
        ui.vertical(|ui| {
            let r = ui.add_enabled(ok_role, egui::Checkbox::new(&mut on, tr("송출하는 곡 · 부분(1절 · 후렴 · 브릿지)을 우리 교회 중계 큐로 보내기")));
            mark("webacct-cue", r.rect);
            if r.changed() {
                set(core, |d| d["cueLink"]["church"] = json!(on));
                if on {
                    wp_core::cuelink::resend(core);
                } else if !custom_on {
                    wp_core::cuelink::cancel();
                }
            }
            note(ui, &tr("인터넷이 끊겨도 예배 송출은 멈추지 않고, 다시 이어지면 마지막 자리만 보냅니다."));
            if custom_on {
                ui.label(RichText::new(tr("'고급'의 따로 띄운 외부 큐가 켜져 있어 그쪽으로 보냅니다 (교회 중계 큐 대신).")).small().color(p.warn));
            } else if on && conn.is_none() {
                ui.label(RichText::new(tr("보낼 교회가 없어 보내지 않습니다.")).small().color(p.warn));
            } else if on {
                let (txt, warn) = cue_status();
                let r = ui.label(RichText::new(txt).small().color(if warn { p.warn } else { p.text2 }));
                mark("webacct-cue-status", r.rect);
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
            ui.horizontal_wrapped(|ui| {
                let r = ui.add(Btn::new(tr("지금 보내 보기")).icon("refresh-cw").size(Size::Sm).enabled(ok_role && on && !custom_on));
                if r.clicked() {
                    wp_core::cuelink::resend(core);
                }
                if let Some(u) = webacct::cue_page(s, ok_role) {
                    let open = ui.add(Btn::new(tr("중계 큐 주소 · QR 열기")).icon("external-link").size(Size::Sm).tooltip(tr("웹판 중계 큐: 큐시트 걸기 · 보기 화면 주소와 QR · 진행자 화면")));
                    mark("webacct-cue-open", open.rect);
                    if open.clicked() {
                        open_or_fallback(u);
                    }
                }
            });
        });
    });

}

/// 교회 중계 큐 보낸 상태 한 줄 (cuelink 상태)
pub fn cue_status() -> (String, bool) {
    let st = wp_core::cuelink::status();
    let ago = |k: &str| st[k].as_i64().map(|t| ((wp_core::util::now_ms() - t) / 1000).max(0));
    let result = |r: &str| -> String {
        tr(match r {
            "applied" => "중계 큐가 따라감",
            "song" => "곡만 맞춤 (부분은 그대로)",
            "same" => "이미 같은 자리",
            "nomatch" => "걸어 둔 큐시트에 없는 곡 (그대로 둠)",
            "off" => "중계 큐에서 자동 따라가기가 꺼져 있음",
            "held" => "진행자가 방금 손으로 넘겨서 잠시 쉼",
            "probe" => "연결됨",
            "skip" => "곡이 아님 (그대로 둠)",
            "closed" => "중계 큐가 닫혀 있음 (웹판에서 열기)",
            "nocue" => "중계 큐에 걸어 둔 큐시트가 없음 (웹판에서 걸기)",
            _ => "받음",
        })
    };
    if st["failing"].as_bool().unwrap_or(false) {
        return (tr_args("보내지 못함: {1} — 송출은 그대로이고, 다시 시도하는 중", &[&st["error"].as_str().unwrap_or("")]), true);
    }
    if let Some(s) = ago("okAt") {
        let what = [st["title"].as_str().unwrap_or(""), st["label"].as_str().unwrap_or("")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
        let r = st["result"].as_str().unwrap_or("");
        return (tr_args("{1}초 전 보냄{2} → {3}", &[&s, &(if what.is_empty() { String::new() } else { format!(" ({what})") }), &result(r)]), matches!(r, "closed" | "nocue"));
    }
    if st["pending"].as_bool().unwrap_or(false) {
        return (tr("보내는 중…"), false);
    }
    (tr("켜짐 — 곡을 송출하면 보냅니다"), false)
}
