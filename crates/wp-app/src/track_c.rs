//! [트랙 C] 조작 화면에 붙는 것을 한곳에서: 메뉴 줄 · 설정 · 템플릿 · 송출 기록 · 사용 기록 · 정보 · 번역본 가져오기 자리

use crate::app::{Act, App};
use crate::history_ui::HistoryUi;
use crate::menubar;
use crate::settings_ui::{apply_ui_prefs, SettingsUi};
use crate::template_ui::TemplateUi;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};

#[derive(Default)]
pub struct TrackC {
    pub settings: SettingsUi,
    pub templates: TemplateUi,
    pub history: HistoryUi,
    pub slideedit: crate::slideedit_ui::SlideEditUi,
    pub themes: crate::theme_ui::ThemeUi,
    pub import: crate::import_ui::ImportUi,
    pub commentary: crate::commentary_ui::CommentaryUi,
    /// 화면 구성 편집 창 (로드맵 2단계)
    pub scenes: crate::scene_ui::SceneUi,
}

/// 메뉴 항목 하나를 코드에서 열기 (단추 줄의 '구성 편집…' 등)
pub(crate) fn open_menu_id(app: &mut App, id: &str) {
    handle_menu(app, id);
}

/// 메뉴에서 고른 트랙 C 항목
pub fn handle_menu(app: &mut App, id: &str) {
    match id {
        "w:workspaces" => app.workspace.open = true,
        "w:viewers" => app.pro_toggle_viewers(),
        "c:settings" => app.tc.settings.open = true,
        "c:templates" => app.tc.templates.open = true,
        "c:history" => app.tc.history.open = true,
        "c:usage" => app.tc.history.usage_open = true,
        "c:about" => app.tc.history.about_open = true,
        "c:slideedit" => app.tc.slideedit.open = true,
        "c:themes" => app.tc.themes.open = true,
        "c:scenebar" => {
            crate::scenebar_ui::handle_menu(id);
        }
        "c:scenes" => {
            let id = app.core.lock().output_scene("overlay");
            app.tc.scenes.open_with(&id);
        }
        // 화면 언어 (Electron: 보기 > Language · 언어 → updateSettings uiLang). 다음 프레임에 trackd_ui::frame 이 set_lang
        "c:lang-ko" | "c:lang-en" => {
            let lang = if id == "c:lang-en" { "en" } else { "ko" };
            let mut c = app.core.lock();
            c.settings.update(|d| d["uiLang"] = serde_json::json!(lang));
            wp_core::i18n::set_lang(lang);
            c.emit(wp_core::core::Ev::Live); // 출력 웹 화면도 언어 반영
            c.emit(wp_core::core::Ev::Ui);
        }
        "c:obsfull" => { let mut c = app.core.lock(); let f = !c.obs_full; wp_core::themes::set_obs_view(&mut c, Some(f), None); c.notify(if f { wp_core::i18n::tr_s("OBS 자막: 슬라이드 그대로 (예배당 화면 모양)") } else { wp_core::i18n::tr_s("OBS 자막: 자막 템플릿") }, "ok"); }
        "c:obspip" => { let mut c = app.core.lock(); let p = !c.settings.get()["output"]["obsPip"].as_bool().unwrap_or(false); wp_core::themes::set_obs_view(&mut c, None, Some(p)); }
        "c:import-bible" => app.tc.import.open = true,
        "c:commentary" => app.tc.commentary.open = true,
        // 트랙 B 창 (예전 도구 줄)
        "b:songs" => app.tb.songs = true,
        "b:lib" => app.tb.lib = true,
        "b:overlays" => app.tb.overlays = true,
        "b:message" => app.tb.message = true,
        "b:names" => crate::names_ui::open(),
        "b:readings" => crate::readings_ui::open(),
        "b:setsave" => crate::set_ui::ask(true),
        "b:setopen" => crate::set_ui::ask(false),
        "b:pptimport" => crate::pptimport_ui::open(),
        "b:designs" => crate::design_ui::open(),
        "b:wordreplace" => app.open_word_replace(),
        "b:communion" => app.add_communion(),
        "b:quick" => app.tb.quick = true,
        "b:stage" => app.tb.stage = true,
        "b:macros" => app.tb.macros = true,
        "b:cues" => app.tb.cues = true,
        // 파일 → 새 큐시트 (Ctrl+N): 큐시트 판 폴더 단추의 '새 큐시트' 와 같은 Act
        "b:newcue" => app.apply(vec![crate::app::Act::NewCue]),
        "b:conti" => crate::cuemgr_ui::import_conti_dialog(app),
        "b:pptx" => crate::cuemgr_ui::export_pptx_dialog(app),
        "b:print" => app.print_cue(),
        "b:undo" | "b:redo" => {
            app.core.lock().undo_items(id == "b:redo"); // 결과 알림은 코어가 띄운다
            app.edit = None;
        }
        // 트랙 D 도구 창 (예전 임시 도구 단추)
        "d:remote" => crate::tools_ui::open(crate::tools_ui::Tool::Remote),
        "d:team" => crate::tools_ui::open(crate::tools_ui::Tool::Team),
        "d:trigger" => crate::tools_ui::open(crate::tools_ui::Tool::Trigger),
        "d:devices" => crate::tools_ui::open(crate::tools_ui::Tool::Devices),
        "d:lan" => crate::tools_ui::open(crate::tools_ui::Tool::Lan),
        "d:phonecam" => crate::tools_ui::open(crate::tools_ui::Tool::PhoneCam),
        "d:webedit" => crate::tools_ui::open(crate::tools_ui::Tool::WebEdit),
        "d:cloud" => app.tc.settings.open_cat(crate::settings_ui::items::Cat::Account), // 연결 → 웹 계정 · 클라우드… (사관님 결정 Q2)
        d if d.starts_with("d:") && crate::trackd_ui::handle_menu(d) => {} // [트랙 D] 주보 · 출력 · OBS
        a if a.starts_with("ai:") && crate::ai_ui::handle_menu(a) => {} // AI 도우미
        a if a.starts_with("a:") && crate::a_tools::handle_menu(a) => {} // [트랙 A] 설교 포인트 · 예배 전 화면 · 홈페이지 주보
        a if a.starts_with("a:help") && crate::parity_ui::handle_menu(a) => {} // [트랙 A] 도움말
        b if b.starts_with("b:") && crate::system_ui::handle_menu(app, b) => {} // [트랙 B] 동기화 · 점검 · 그리기 · 카메라
        _ => {}
    }
}

/// 상단 메뉴 줄 (top 패널 위, control.css .menubar: menubar 바탕 · 아래 line 1px · 안쪽 3px 6px).
/// 구성은 menubar::menus() 의 표. 상태에 따라 바뀌는 것은 여기서 채운다:
/// 켜기·끄기 ✓ (미리보기 끄기 · OBS 자막 둘) · 하위 메뉴 안(템플릿 목록 · OBS 주소).
pub fn menu_bar(app: &mut App, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    use wp_core::i18n::tr;
    let p = crate::theme::pal();
    let (preview_off, obs_full, obs_pip, templates, active_main, active_overlay, port) = {
        let c = app.core.lock();
        let s = c.settings.get();
        let tpls: Vec<(String, String)> = c.settings.templates().iter().map(|t| (t["id"].as_str().unwrap_or("").to_string(), wp_core::i18n::tr_name(t["name"].as_str().unwrap_or("")))).collect();
        (s["previewMode"].as_bool() == Some(false), c.obs_full, s["output"]["obsPip"].as_bool().unwrap_or(false), tpls, s["activeTemplates"]["main"].as_str().unwrap_or("").to_string(), s["activeTemplates"]["overlay"].as_str().unwrap_or("").to_string(), c.port)
    };
    let shortcuts = serde_json::json!({"shortcuts": app.core.lock().settings.get()["shortcuts"].clone()});
    let mut menus = menubar::menus_with_shortcuts(&shortcuts);
    for (id, on) in [("x:preview-off", preview_off), ("c:obsfull", obs_full), ("c:obspip", obs_pip)] {
        menubar::set_check(&mut menus, id, on);
    }
    let frame = egui::Frame::new().fill(p.menubar).inner_margin(egui::Margin::symmetric(6, 3));
    let picked = egui::Panel::top("menubar").frame(frame).show(ui, |ui| {
        menubar::show_with(ui, &menus, |id, ui| match id {
            // 화면 → 예배당 화면 템플릿 · OBS 자막 템플릿 (고른 것에 ✓)
            "x:tpl-main" | "x:tpl-overlay" => {
                let (slot, active) = if id == "x:tpl-main" { ("main", &active_main) } else { ("overlay", &active_overlay) };
                for (tid, n) in &templates {
                    if menubar::item_row(ui, None, n, "", Some(tid == active)).clicked() { acts.push(Act::SetTemplate(slot, tid.clone())); ui.close(); }
                }
            }
            // 연결 → OBS 주소 복사
            "x:obs-url" => {
                // 주소(오른쪽)와 출력 이름(왼쪽)이 겹치지 않는 너비. 메뉴가 창 가장자리면 egui가 안쪽으로 옮긴다.
                let font = crate::theme::font(13.0, crate::theme::Weight::Regular);
                let label_w = ["예배당 화면 그대로", "투명 자막", "무대 화면"].iter().map(|l| ui.painter().layout_no_wrap(tr(l), font.clone(), p.text).size().x).fold(0.0_f32, f32::max);
                let url_w = ui.painter().layout_no_wrap(format!("http://127.0.0.1:{port}/outputs/overlay"), crate::theme::font(11.0, crate::theme::Weight::Regular), p.muted).size().x;
                ui.set_min_width(label_w + url_w + 65.0);
                for (label, path) in [("예배당 화면 그대로", "/outputs/main"), ("투명 자막", "/outputs/overlay"), ("무대 화면", "/outputs/stage")] {
                    let url = format!("http://127.0.0.1:{port}{path}");
                    if menubar::item_row(ui, None, &tr(label), &url, None).clicked() { crate::widgets::copy_notice(ui.ctx(), url, obs_copied_msg(label)); ui.close(); }
                }
            }
            _ => {}
        })
    }).inner;
    match picked {
        // 송출 → 미리보기 끄기 ✓ · 예배당 화면 켜기·끄기 (조작 화면의 아래 줄 · 막대 단추와 같은 길)
        Some("x:preview-off") => acts.push(Act::TogglePreviewMode),
        Some("x:output-toggle") => acts.push(Act::OutputToggle),
        Some(id) => handle_menu(app, id),
        None => {}
    }
}

/// OBS 주소를 복사한 뒤 알림 (연결 메뉴 · 출력 설정 창 공용)
pub fn obs_copied_msg(label: &str) -> String {
    if label == "OBS 조작 도킹" {
        return wp_core::i18n::tr("주소를 복사했습니다. OBS → 독 → 사용자 지정 브라우저 독에 붙여 넣으세요.");
    }
    wp_core::i18n::tr_args("'{1}' 주소를 복사했습니다. OBS 브라우저 소스의 주소 칸에 붙여 넣으세요.", &[&wp_core::i18n::tr(label)])
}

/// 창들 · 단축키 · 조작 화면 테마
pub fn windows(app: &mut App, ctx: &egui::Context, acts: &mut Vec<Act>) {
    let sc = serde_json::json!({ "shortcuts": app.core.lock().settings.get()["shortcuts"].clone() });
    if crate::keys::pressed(ctx, &sc, "openHistory", "Ctrl+H") {
        app.tc.history.open = !app.tc.history.open;
    }
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::CTRL, Key::Comma))) {
        app.tc.settings.open = true;
    }
    // 테마·글자 크기만 뜬다 (전에는 프레임마다 설정 전체 — 템플릿·송출 기록까지 — 를 복사했다)
    let s = serde_json::json!({ "ui": app.core.lock().settings.get()["ui"].clone() });
    apply_ui_prefs(ctx, &s);
    let core = app.core.clone();
    let env = crate::settings_ui::Env {
        out_running: app.out.running(),
        monitor: app.out.monitors.iter().find(|m| m.index == app.monitor).map(|m| m.name.clone()).unwrap_or_default(),
        data_dir: app.data_dir.clone(),
    };
    app.tc.settings.show(ctx, &core, &env);
    // 설정 센터의 '… 열기' 단추: 메뉴에서 고른 것과 같은 길로 그 창을 연다
    for id in std::mem::take(&mut app.tc.settings.pending) {
        handle_menu(app, id);
    }
    app.tc.templates.show(ctx, &core, &app.web_dir, &app.data_dir);
    app.tc.scenes.show(ctx, &core, &app.web_dir, &app.data_dir);
    app.tc.history.show(ctx, &core, acts);
    if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::E))) { app.tc.slideedit.open = !app.tc.slideedit.open; }
    // Ctrl+N = 새 큐시트 (파일 메뉴 맨 위). 글을 쓰는 중에는 글칸 몫으로 둔다
    if !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::N))) {
        handle_menu(app, "b:newcue");
    }
    let (sel, wd, dd) = (app.sel, app.web_dir.clone(), app.data_dir.clone());
    app.tc.slideedit.show(ctx, &core, sel, &wd, &dd, acts);
    app.tc.themes.show(ctx, &core, &app.web_dir, &app.data_dir);
    if let Some(id) = app.tc.themes.take_edit_request() {
        app.tc.themes.open = false; // 디자인을 편집할 때는 관리 창이 편집 창을 가리지 않게 한다
        app.tc.templates.open_with(&id);
        ctx.request_repaint();
    }
    app.tc.import.show(ctx, &core);
    app.tc.commentary.show(ctx, &core);
    // 점검용: --open-c settings|templates|history|usage|about
    if let Some(w) = std::env::args().position(|x| x == "--open-c").and_then(|i| std::env::args().nth(i + 1)) {
        if !OPENED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            handle_menu(app, &format!("c:{w}"));
        }
    }
    // 점검용: --open-menu d:bulletin 처럼 메뉴 항목 id 로 아무 창이나 연다
    if let Some(id) = std::env::args().position(|x| x == "--open-menu").and_then(|i| std::env::args().nth(i + 1)) {
        if !MENU_OPENED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            if id.starts_with("d:") {
                crate::trackd_ui::handle_menu(&id);
            } else {
                handle_menu(app, &id);
            }
        }
    }
    // 다른 창 · 메뉴에서 '웹 계정 · 클라우드 분류를 열어 달라' (webacct_ui::request_open)
    if crate::webacct_ui::take_open_request() {
        app.tc.settings.open_cat(crate::settings_ui::items::Cat::Account);
    }
    // 점검용: --settings-cat send|output|obs|ui|keys|data|backup|account|remote|about · --settings-q "찾을 글"
    if !SET_ARGS.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let arg = |n: &str| std::env::args().position(|x| x == n).and_then(|i| std::env::args().nth(i + 1));
        if let Some(cat) = arg("--settings-cat").and_then(|k| crate::settings_ui::items::Cat::from_key(&k)) {
            app.tc.settings.open_cat(cat);
        }
        // 점검용 --settings-goto <항목 id>: 검색 결과를 누른 것처럼 그 항목으로 (분류 열고 보이게 스크롤)
        if let Some(id) = arg("--settings-goto") {
            app.tc.settings.open = true;
            app.tc.settings.goto(&id, 0.0);
        }
        if let Some(q) = arg("--settings-q") {
            app.tc.settings.open = true;
            app.tc.settings.query = q;
        }
    }
}

static MENU_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SET_ARGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
