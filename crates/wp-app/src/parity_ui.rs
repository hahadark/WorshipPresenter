//! [트랙 A] 기능 대조(PARITY.md)에서 빠진 작은 화면 기능들
//!  - 큐시트 순서 오른쪽 클릭 메뉴 (Electron ctxmenu.js 의 순서 메뉴)
//!  - 순서 넣기: 카메라 · 슬라이드쇼, 그 편집칸 (영상 편집칸도)
//!  - 도움말: 사용 설명서 · README · OBS 안내 · 단축키 보기 · 새 소식 · 문제 알리기

use crate::app::{Act, App};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};

const REPO: &str = "https://github.com/hahadark/WorshipPresenter";

static KEYS_OPEN: crate::uistate::Global<bool> = crate::uistate::Global::new(|| false);
static RENAME: crate::uistate::Global<(Option<usize>, String)> = crate::uistate::Global::new(|| (None, String::new()));
/// 메뉴 안 메모 칸 (순서 번호, 글)
static NOTE: crate::uistate::Global<(Option<usize>, String)> = crate::uistate::Global::new(|| (None, String::new()));
/// 슬라이드 편집기를 열 수 있는 순서 종류 (ctxmenu.js EDITABLE)
const EDITABLE: [&str; 10] = ["song", "text", "title", "bible", "hymn", "image", "video", "slideshow", "camera", "blank"];

fn open_link(url: &str) {
    let _ = wp_core::trackd::open_link(url);
}

/// 큐시트 순서 한 줄의 오른쪽 클릭 메뉴
pub fn cue_row_menu(app: &mut App, r: &egui::Response, i: usize, it: &Value, n: usize, acts: &mut Vec<Act>) {
    // 메뉴 안에 제목·메모 글칸이 있어 "안을 눌러도 닫히는" 기본 동작이면 글칸을 누르는 순간 메뉴가 닫힌다 → 바깥을 누를 때만 닫는다
    egui::Popup::context_menu(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(220.0);
        if ui.button(wp_core::i18n::tr("미리보기")).clicked() {
            app.sel = Some(i);
            app.edit = None;
            acts.push(Act::PreviewItem(i));
            ui.close();
        }
        if ui.button(wp_core::i18n::tr("▶ 송출")).clicked() {
            acts.push(Act::SendItem(i));
            ui.close();
        }
        crate::basket_ui::menu_items(ui, || crate::basket_ui::Src::Cue(i));
        if ui.button(wp_core::i18n::tr("편집칸에서 고치기")).clicked() {
            app.show_item_editor(i);
            ui.close();
        }
        // [갈래 C] 슬라이드 편집 Ctrl+E (ctxmenu.js cueItemMenu)
        if ui.add_enabled(EDITABLE.contains(&it["type"].as_str().unwrap_or("")), egui::Button::new(wp_core::i18n::tr("슬라이드 편집")).shortcut_text("Ctrl+E")).clicked() {
            app.sel = Some(i);
            app.edit = None;
            acts.push(Act::PreviewItem(i));
            app.tc.slideedit.open_at("0");
            ui.close();
        }
        // 제목 바꾸기 (메뉴 안에서 바로)
        {
            let mut rn = RENAME.lock();
            if rn.0 != Some(i) {
                *rn = (Some(i), it["title"].as_str().unwrap_or("").to_string());
            }
            ui.horizontal(|ui| {
                ui.label(wp_core::i18n::tr("제목"));
                let resp = ui.add(egui::TextEdit::singleline(&mut rn.1).desired_width(140.0));
                if (resp.lost_focus() && ui.input(|x| x.key_pressed(egui::Key::Enter))) || ui.small_button(wp_core::i18n::tr("바꾸기")).clicked() {
                    let mut x = it.clone();
                    x["title"] = json!(rn.1.trim());
                    acts.push(Act::UpdateItem(i, x));
                    ui.close();
                }
            });
        }
        // [갈래 C] 조작자 메모 달기·고치기 (itemAction 'note': 순서 줄과 무대 화면에 보인다)
        {
            let mut nt = NOTE.lock();
            if nt.0 != Some(i) {
                *nt = (Some(i), it["note"].as_str().unwrap_or("").to_string());
            }
            ui.horizontal(|ui| {
                ui.label(wp_core::i18n::tr("메모")).on_hover_text(wp_core::i18n::tr("조작자 메모 (무대 화면에도 보임)"));
                let resp = ui.add(egui::TextEdit::singleline(&mut nt.1).desired_width(140.0).hint_text(wp_core::i18n::tr("예: 일어서서")));
                crate::widgets::mark("menu-note", resp.rect);
                let ok = ui.small_button(wp_core::i18n::tr("달기"));
                crate::widgets::mark("menu-note-ok", ok.rect);
                if (resp.lost_focus() && ui.input(|x| x.key_pressed(egui::Key::Enter))) || ok.clicked() {
                    let mut x = it.clone();
                    x["note"] = json!(nt.1.trim());
                    acts.push(Act::UpdateItem(i, x));
                    nt.0 = None;
                    ui.close();
                }
            });
        }
        // Electron처럼 진행 시계가 켜진 경우에만 예정 시간을 편집한다.
        let times_on = app.core.lock().settings.get()["cueTimes"] == true;
        if times_on {
            ui.menu_button(wp_core::i18n::tr("예정 시간…"), |ui| {
                crate::trackb_ui::duration_editor(app, ui, i, it);
            });
        }
        if ui.add_enabled(crate::hymns_ui::can_open_ppt_tools(it), egui::Button::new(wp_core::i18n::tr("여러 순서로 나누기…"))).clicked() {
            app.sel = Some(i);
            app.edit = None;
            // 슬라이드를 보며 나누는 창 (cue.js openSplit). 예전에는 편집칸의 PPT 도구만 펼쳤다
            crate::pptsplit_ui::open(app, ui.ctx(), it);
            ui.close();
        }
        // [갈래 C] 테마 (이 순서만): 기본 · 테마들 (cue.js setItemTheme)
        if it["type"] != "audio" {
            let themes = wp_core::themes::list_themes();
            if !themes.is_empty() {
                ui.menu_button(wp_core::i18n::tr("테마 (이 순서만)"), |ui| {
                    let main = it["tplMain"].as_str().unwrap_or("");
                    let cur = main.strip_prefix("theme-").and_then(|x| x.strip_suffix("-main")).unwrap_or("");
                    let none = main.is_empty() && it["tplOverlay"].as_str().unwrap_or("").is_empty();
                    if ui.button(format!("{}{}", if none { "✓ " } else { "" }, wp_core::i18n::tr("기본 (전체 설정 따름)"))).clicked() {
                        let mut x = it.clone();
                        x["tplMain"] = json!("");
                        x["tplOverlay"] = json!("");
                        acts.push(Act::UpdateItem(i, x));
                        ui.close();
                    }
                    for t in themes.iter() {
                        let (id, name) = (t["id"].as_str().unwrap_or(""), t["name"].as_str().unwrap_or(""));
                        if ui.button(format!("{}{name}", if cur == id { "✓ " } else { "" })).clicked() {
                            let r = wp_core::themes::ensure_theme(&mut app.core.lock(), id);
                            match r {
                                Ok(ids) => {
                                    let mut x = it.clone();
                                    x["tplMain"] = ids["main"].clone();
                                    x["tplOverlay"] = ids["overlay"].clone();
                                    acts.push(Act::UpdateItem(i, x));
                                }
                                Err(e) => app.core.lock().notify(e.to_string(), "error"),
                            }
                            ui.close();
                        }
                    }
                });
            }
        }
        ui.separator();
        if it["type"] == "song" && ui.button(wp_core::i18n::tr("찬양 라이브러리에 저장")).clicked() {
            let s = json!({ "id": it["songId"].as_str().unwrap_or(""), "title": it["title"], "lyrics": it["lyrics"], "credit": it["credit"].as_str().unwrap_or(""), "arrangement": it["order"].as_str().unwrap_or("") });
            let mut c = app.core.lock();
            match c.save_song(&s) {
                Ok(saved) => {
                    let mut x = it.clone();
                    x["songId"] = saved["id"].clone();
                    drop(c);
                    acts.push(Act::UpdateItem(i, x));
                    app.core.lock().notify(wp_core::i18n::tr("찬양 라이브러리에 저장했습니다."), "ok");
                }
                Err(e) => c.notify(wp_core::i18n::tr_args("저장하지 못했습니다: {1}", &[&e]), "error"),
            }
            ui.close();
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(i > 0, egui::Button::new(wp_core::i18n::tr("위로"))).clicked() {
                acts.push(Act::MoveItem(i, -1));
                ui.close();
            }
            if ui.add_enabled(i + 1 < n, egui::Button::new(wp_core::i18n::tr("아래로"))).clicked() {
                acts.push(Act::MoveItem(i, 1));
                ui.close();
            }
            if ui.add_enabled(i > 0, egui::Button::new(wp_core::i18n::tr("맨 위로"))).clicked() {
                app.core.lock().move_item_to(i, 0);
                app.sel = Some(0);
                app.edit = None;
                ui.close();
            }
            if ui.add_enabled(i + 1 < n, egui::Button::new(wp_core::i18n::tr("맨 아래로"))).clicked() {
                app.core.lock().move_item_to(i, n - 1);
                app.sel = Some(n - 1);
                app.edit = None;
                ui.close();
            }
        });
        if ui.button(wp_core::i18n::tr("복제")).clicked() {
            let mut c = app.core.lock();
            c.remember_items();
            c.add_item(wp_core::parity_a::duplicate_item(it), Some(i + 1));
            app.sel = Some(i + 1);
            app.edit = None;
            ui.close();
        }
        if ui.button(RichText::new(wp_core::i18n::tr("지우기")).color(crate::theme::pal().danger_text)).clicked() {
            acts.push(Act::RemoveItem(i));
            ui.close();
        }
        // [갈래 C] 이 다음에 넣기: 붙여 넣기 · 종류마다 (itemAction 'addAfter')
        ui.menu_button(wp_core::i18n::tr("이 다음에 넣기"), |ui| {
            let before = acts.len();
            app.sel = Some(i);
            crate::ctx_ui::add_items(app, ui, acts);
            if acts.len() != before {
                app.edit = None;
            }
        });
        ui.separator();
        if ui.button(wp_core::i18n::tr("큐시트를 글로 복사 (순서표)")).clicked() {
            if let Some(t) = app.core.lock().active_cue_text() {
                crate::widgets::copy_notice(ui.ctx(), t, wp_core::i18n::tr("큐시트 순서표를 글로 복사했습니다."));
            }
            ui.close();
        }
    });
}

/// 순서 넣기 단추 (카메라 · 슬라이드쇼)
pub fn add_buttons(ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    if ui.add(egui::Button::new(RichText::new(wp_core::i18n::tr("카메라")).color(crate::theme::type_ink("camera")))).on_hover_text(wp_core::i18n::tr("웹캠·캡처보드를 예배당 화면에 (기기는 편집칸에서)")).clicked() {
        acts.push(Act::AddItem("camera", Some(json!({ "title": "카메라", "deviceId": "", "label": "", "fit": "cover" }))));
    }
    if ui.add(egui::Button::new(RichText::new(wp_core::i18n::tr("슬라이드쇼")).color(crate::theme::type_ink("slideshow")))).on_hover_text(wp_core::i18n::tr("그림 여러 장 + 광고 글을 자동으로 넘기기 (예배 전 화면)")).clicked() {
        acts.push(Act::AddItem("slideshow", Some(json!({ "title": "슬라이드쇼", "images": [], "body": "", "autoSec": 8, "autoLoop": true, "countdown": "", "countdownLabel": "예배 시작까지" }))));
    }
}

/// 카메라 · 슬라이드쇼 · 영상 순서 편집칸 → 바뀌었나
pub fn editor(ui: &mut egui::Ui, e: &mut Value, known_cameras: &[(String, String)]) -> bool {
    let mut changed = false;
    let mut text = |ui: &mut egui::Ui, e: &mut Value, k: &str, hint: &str, multi: bool| {
        let mut s = e[k].as_str().unwrap_or("").to_string();
        let r = if multi { ui.add(egui::TextEdit::multiline(&mut s).desired_rows(4).desired_width(f32::INFINITY).hint_text(hint)) } else { ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY).hint_text(hint)) };
        if r.changed() {
            e[k] = json!(s);
            true
        } else {
            false
        }
    };
    match e["type"].as_str().unwrap_or("") {
        "camera" => {
            ui.label(RichText::new(wp_core::i18n::tr("카메라 기기 (비우면 기본 카메라). '카메라 찾기'를 누르면 연결된 카메라가 이름으로 나옵니다.")).small());
            if !known_cameras.is_empty() {
                let cur = e["deviceId"].as_str().unwrap_or("").to_string();
                let name = known_cameras.iter().find(|c| c.0 == cur).map(|c| c.1.clone()).unwrap_or_else(|| if cur.is_empty() { wp_core::i18n::tr("기본 카메라") } else { cur.chars().take(12).collect() });
                egui::ComboBox::from_id_salt("cam-dev").selected_text(name).show_ui(ui, |ui| {
                    if ui.selectable_label(cur.is_empty(), wp_core::i18n::tr("기본 카메라")).clicked() {
                        e["deviceId"] = json!("");
                        changed = true;
                    }
                    for (id, label) in known_cameras {
                        if ui.selectable_label(&cur == id, label).clicked() {
                            e["deviceId"] = json!(id);
                            e["label"] = json!(label);
                            changed = true;
                        }
                    }
                });
            }
            changed |= text(ui, e, "deviceId", "기기 번호 (직접 넣기)", false);
            let mut fit = e["fit"].as_str().unwrap_or("cover").to_string();
            ui.horizontal(|ui| {
                if ui.radio_value(&mut fit, "cover".into(), wp_core::i18n::tr("화면 가득")).changed() | ui.radio_value(&mut fit, "contain".into(), wp_core::i18n::tr("잘리지 않게")).changed() {
                    e["fit"] = json!(fit);
                    changed = true;
                }
            });
        }
        "slideshow" => {
            crate::dnd::zone(crate::dnd::Zone::Slideshow, ui.available_rect_before_wrap());
            for u in crate::dnd::take_slideshow() {
                if !e["images"].is_array() { e["images"] = json!([]); }
                e["images"].as_array_mut().unwrap().push(json!(u));
                changed = true;
            }
            let imgs: Vec<String> = e["images"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            ui.label(RichText::new(wp_core::i18n::tr_args("그림 {1}장", &[&(imgs.len())])).small());
            let mut del = None;
            let mut left = None;
            for (k, u) in imgs.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = percent_encoding::percent_decode_str(u).decode_utf8_lossy().rsplit(['\\', '/']).next().unwrap_or("").to_string();
                    ui.label(RichText::new(format!("{}. {}", k + 1, name)).small());
                    if ui.add_enabled(k > 0, egui::Button::new(wp_core::i18n::tr("왼쪽으로 이동"))).on_hover_text(wp_core::i18n::tr("이 그림을 앞 그림과 바꿉니다")).clicked() { left = Some(k); }
                    if ui.small_button(wp_core::i18n::tr("빼기")).clicked() {
                        del = Some(k);
                    }
                });
            }
            if let Some(k) = left { changed |= slideshow_left(e, k); }
            if let Some(k) = del {
                e["images"].as_array_mut().unwrap().remove(k);
                changed = true;
            }
            if ui.button(wp_core::i18n::tr("그림 더하기…")).clicked() {
                if let Some(ps) = rfd::FileDialog::new().add_filter("그림", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]).pick_files() {
                    if !e["images"].is_array() {
                        e["images"] = json!([]);
                    }
                    for p in ps {
                        e["images"].as_array_mut().unwrap().push(json!(wp_core::library::file_url(&p)));
                    }
                    changed = true;
                }
            }
            ui.label(RichText::new(wp_core::i18n::tr("광고 글 ('---' 줄로 장 나눔)")).small());
            changed |= text(ui, e, "body", "", true);
            ui.horizontal(|ui| {
                let mut sec = e["autoSec"].as_f64().unwrap_or(8.0);
                ui.label(wp_core::i18n::tr("넘김"));
                if ui.add(egui::DragValue::new(&mut sec).range(2.0..=3600.0).suffix(wp_core::i18n::tr("초"))).changed() {
                    e["autoSec"] = json!(sec);
                    changed = true;
                }
                let mut lp = e["autoLoop"].as_bool().unwrap_or(true);
                if ui.checkbox(&mut lp, wp_core::i18n::tr("반복")).changed() {
                    e["autoLoop"] = json!(lp);
                    changed = true;
                }
                ui.label(wp_core::i18n::tr("카운트다운"));
                let mut cd = e["countdown"].as_str().unwrap_or("").to_string();
                if ui.add(egui::TextEdit::singleline(&mut cd).hint_text("11:00").desired_width(54.0)).changed() {
                    e["countdown"] = json!(cd);
                    changed = true;
                }
            });
        }
        "video" => {
            let f = e["file"].as_str().unwrap_or("").to_string();
            let yt = wp_core::youtube::parse(&f);
            if yt.is_none() {
                ui.label(RichText::new(percent_encoding::percent_decode_str(&f).decode_utf8_lossy().rsplit(['\\', '/']).next().unwrap_or("").to_string()).small());
            }
            if ui.button(wp_core::i18n::tr("영상 고르기…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("영상", &["mp4", "m4v", "webm", "mov"]).pick_file() {
                    e["file"] = json!(wp_core::library::file_url(&p));
                    changed = true;
                }
            }
            // 유튜브 주소 (키 없이 임베드 재생 · 인터넷 필요)
            ui.horizontal(|ui| {
                ui.label(wp_core::i18n::tr("또는 유튜브 주소"));
                let id = egui::Id::new(("yt-url", e["id"].as_str().unwrap_or("")));
                let mut s: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| if yt.is_some() { f.clone() } else { String::new() });
                let r = ui.add(egui::TextEdit::singleline(&mut s).hint_text("https://youtu.be/…").desired_width(260.0));
                crate::widgets::mark("yt-url", r.rect);
                if r.changed() {
                    if wp_core::youtube::is_youtube(&s) {
                        // 파일 영상에 처음 유튜브 주소를 넣으면 방송에는 내보내지 않는 것이 기본
                        if yt.is_none() && e.get("toObs").is_none() {
                            e["toObs"] = json!(false);
                        }
                        e["file"] = json!(s.trim());
                        changed = true;
                    }
                    ui.data_mut(|d| d.insert_temp(id, s.clone()));
                }
                if !s.trim().is_empty() && !wp_core::youtube::is_youtube(&s) {
                    ui.colored_label(crate::theme::pal().danger_text, wp_core::i18n::tr("유튜브 주소가 아닙니다"));
                }
            });
            if let Some((vid, start)) = &yt {
                ui.label(RichText::new(wp_core::i18n::tr_args("유튜브 {1}{2} · 인터넷이 있어야 재생됩니다. 올린 사람이 퍼가기를 막은 영상은 재생되지 않습니다.", &[vid, &if *start > 0 { format!(" ({start}초부터)") } else { String::new() }])).small().color(crate::theme::pal().muted));
                if let Some(why) = wp_core::youtube::embed_problem(vid) {
                    ui.colored_label(crate::theme::pal().warn, why);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); // 확인 결과가 늦게 온다
            }
            let mut air = e["toObs"] != false;
            if ui.checkbox(&mut air, wp_core::i18n::tr("OBS 화면에도 내보내기")).on_hover_text(wp_core::i18n::tr("끄면 예배당 화면에서만 재생되고 방송(OBS)에는 카메라 화면이 그대로 남습니다. 소리는 늘 예배당 화면 창에서만 납니다.")).changed() {
                e["toObs"] = json!(air);
                changed = true;
            }
            ui.horizontal(|ui| {
                let mut snd = e["sound"].as_bool().unwrap_or(true);
                if ui.checkbox(&mut snd, wp_core::i18n::tr("소리")).changed() {
                    e["sound"] = json!(snd);
                    changed = true;
                }
                let mut vol = e["volume"].as_f64().unwrap_or(1.0);
                if ui.add(egui::Slider::new(&mut vol, 0.0..=1.0).text("크기")).changed() {
                    e["volume"] = json!(vol);
                    changed = true;
                }
                let mut lp = e["loop"].as_bool().unwrap_or(false);
                if ui.checkbox(&mut lp, wp_core::i18n::tr("반복")).changed() {
                    e["loop"] = json!(lp);
                    changed = true;
                }
            });
            let mut end = e["endAction"].as_str().unwrap_or("hold").to_string();
            ui.horizontal(|ui| {
                ui.label(wp_core::i18n::tr("끝나면"));
                for (v, l) in [("hold", "마지막 장면"), ("black", "검은 화면"), ("next", "다음 순서")] {
                    if ui.radio_value(&mut end, v.into(), l).changed() {
                        e["endAction"] = json!(end);
                        changed = true;
                    }
                }
            });
        }
        _ => {
            ui.label(RichText::new(wp_core::i18n::tr("이 종류는 아직 Rust 판에서 고칠 수 없습니다.")).color(crate::theme::pal().muted));
        }
    }
    changed
}

/// 고를 수 있는 카메라들 (deviceId, 이름): 연결된 것 → 설정 → 큐시트. 화면 셋이 같은 목록(camscan)을 쓴다.
pub fn known_cameras(core: &wp_core::core::Core) -> Vec<(String, String)> {
    crate::camscan::known_cameras(core)
}

/// 도움말 메뉴 'a:help-…' (모르는 id 면 false)
pub fn handle_menu(id: &str) -> bool {
    match id {
        "a:help-manual" => open_link(&format!("{REPO}/blob/main/docs/%EC%82%AC%EC%9A%A9%EC%9E%90%EC%84%A4%EB%AA%85%EC%84%9C.md")),
        // 저장소 기본 가지가 rust 라 `#readme` 는 개발용 README 를 연다 — 사용자용 README 는 main 에 있다
        "a:help-readme" => open_link(&format!("{REPO}/blob/main/README.md")),
        "a:help-obs" => open_link(&format!("{REPO}/blob/main/docs/OBS%EC%84%A4%EC%A0%95%EA%B0%80%EC%9D%B4%EB%93%9C.md")),
        "a:help-news" => open_link(&format!("{REPO}/releases")),
        "a:help-issue" => open_link(&format!("{REPO}/issues")),
        "a:help-keys" => *KEYS_OPEN.lock() = true,
        "a:help-trouble" => crate::trouble_ui::open(),
        _ => return false,
    }
    true
}

//// 단축키 보기 창: 하는 일끼리 묶고(송출 · 미리보기 · 큐시트 · 찾기와 창), 키는 키 모양 칩으로 (Escape → Esc, ArrowDown → ↓)
pub fn show(app: &mut App, ctx: &egui::Context) {
    use crate::widgets_win as win;
    use wp_core::i18n::tr;
    let mut open = *KEYS_OPEN.lock();
    if !open {
        return;
    }
    let (labels, keys) = {
        let c = app.core.lock();
        (wp_core::settings::SHORTCUTS["labels"].clone(), c.settings.get()["shortcuts"].clone())
    };
    let defaults = &wp_core::settings::SHORTCUTS["defaults"];
    let key_of = |id: &str| keys[id].as_str().or(defaults[id].as_str()).unwrap_or("").to_string();
    // (구획, [단축키 id 또는 고정 키 "=키|설명"])
    const GROUPS: [(&str, &[&str]); 6] = [
        ("송출", &["sendPreview", "sendNow", "nextSlide", "prevSlide", "=Space|다음 슬라이드 (입력칸 밖)", "toggleClear", "toggleOutputWindow", "outputOff"]),
        ("미리보기", &["previewNextSlide", "previewPrevSlide", "previewNextVerse", "previewPrevVerse", "previewChapterStart"]),
        ("큐시트", &["cueNext", "cuePrev", "cueEdit", "toggleEditor", "=Ctrl+N|새 큐시트", "=Ctrl+E|슬라이드 편집", "=Ctrl+V|클립보드에서 붙여 넣기 (새 순서)", "=Ctrl+Z / Ctrl+Y|실행 취소 · 다시", "printCue"]),
        ("찾기 · 창", &["focusSearch", "openBooks", "openHistory", "webLyrics", "quickText", "messages", "toggleViewers", "=Alt+1~9|매크로"]),
        ("화면 구성", &["sceneSlot1", "sceneSlot2", "sceneSlot3", "sceneSlot4", "sceneSlot5", "sceneSlot6", "sceneSlot7", "sceneSlot8", "sceneSlot9", "sceneTake"]),
        ("바구니 · 배치", &["basketAdd", "=Ctrl+Shift+1~9|바구니 칸 '다음'에 올리기", "workspaceLock", "workspaceReset", "workspaceSave", "workspaceManage", "=Ctrl+Alt+1~9|기본 · 저장한 배치 바꾸기"]),
    ];
    let listed: Vec<&str> = GROUPS.iter().flat_map(|g| g.1.iter().copied()).collect();
    crate::widgets_win::window(ctx, "shortcuts", tr("단축키"), [520.0, 620.0]).open(&mut open).show(ctx, |ui| {
        let row = |ui: &mut egui::Ui, key: &str, what: &str| {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::theme::ctl_h());
                let (r, _) = ui.allocate_exact_size(egui::vec2(150.0, crate::theme::ctl_h()), egui::Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                for (i, part) in key.split(" / ").enumerate() {
                    if i > 0 {
                        child.label(crate::theme::ty("/", crate::theme::Type::Small, crate::theme::pal().muted));
                    }
                    crate::widgets::kbd(&mut child, &key_name(part));
                }
                ui.add(egui::Label::new(crate::theme::ty(what, crate::theme::Type::Body, crate::theme::pal().text)).wrap());
            });
        };
        for (head, ids) in GROUPS {
            win::section(ui, &tr(head));
            for id in ids.iter() {
                if let Some(fixed) = id.strip_prefix('=') {
                    let (k, l) = fixed.split_once('|').unwrap_or((fixed, ""));
                    row(ui, k, &tr(l));
                } else if let Some(l) = labels[*id].as_str() {
                    row(ui, &key_of(id), &tr(l));
                }
            }
        }
        // 묶음에 없는 새 단축키도 빠짐없이 (다른 작업에서 더한 것)
        let rest: Vec<(String, String)> = labels.as_object().into_iter().flatten().filter(|(k, _)| !listed.contains(&k.as_str())).map(|(k, l)| (k.clone(), l.as_str().unwrap_or("").to_string())).collect();
        if !rest.is_empty() {
            win::section(ui, &tr("그 밖"));
            for (k, l) in rest {
                row(ui, &key_of(&k), &tr(&l));
            }
        }
        ui.add_space(crate::theme::sp::X8);
        win::hint(ui, &tr("단축키는 설정 → 단축키에서 바꿀 수 있습니다."));
    });
    *KEYS_OPEN.lock() = open;
}

/// 설정에 적힌 키 이름을 화면에 보일 이름으로 (Escape → Esc, ArrowDown → ↓, Control → Ctrl)
pub(crate) fn key_name(k: &str) -> String {
    k.split('+')
        .map(|p| match p.trim() {
            "Escape" => "Esc",
            "ArrowDown" => "↓",
            "ArrowUp" => "↑",
            "ArrowLeft" => "←",
            "ArrowRight" => "→",
            "Control" => "Ctrl",
            "Delete" => "Del",
            x => x,
        })
        .collect::<Vec<_>>()
        .join("+")
}
// 원본과 같이 바로 앞 그림과 맞바꾼다. 첫 그림·잘못된 번호는 그대로 둔다.
fn slideshow_left(it: &mut Value, k: usize) -> bool {
    let Some(images) = it["images"].as_array_mut() else { return false };
    if k == 0 || k >= images.len() { return false; }
    images.swap(k - 1, k);
    true
}
#[cfg(test)]
mod small_slideshow_tests {
    use super::*;
    #[test]
    fn small_slideshow_left_preserves_images() {
        let mut it = json!({"images":["a","b","c"]});
        assert!(slideshow_left(&mut it, 2));
        assert_eq!(it["images"], json!(["a","c","b"]));
        assert!(!slideshow_left(&mut it, 0));
        assert!(!slideshow_left(&mut it, 3));
        assert_eq!(it["images"], json!(["a","c","b"]));
    }
}
