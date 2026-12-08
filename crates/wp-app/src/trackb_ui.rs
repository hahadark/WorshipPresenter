//! [트랙 B] 조작 화면: 찬양 · 라이브러리 · 오버레이·회중 메시지 · 즉석 자막 · 무대 화면 · 매크로 · 큐시트 관리
//! 도구 줄(위)에서 창을 열고 닫는다. 단축키: Ctrl+M 메시지 · Ctrl+T 즉석 자막 · Ctrl+P 인쇄 · Ctrl+Z/Y 실행 취소 · Alt+1~9 매크로

use crate::app::App;
use eframe::egui::{self, Align2, Key, KeyboardShortcut, Modifiers, RichText, Sense, Vec2};
use serde_json::{json, Value};
use std::process::Command;
use wp_core::presentation::Deck;

#[derive(Default)]
pub struct TbState {
    pub songs: bool,
    pub lib: bool,
    pub overlays: bool,
    pub message: bool,
    pub quick: bool,
    pub stage: bool,
    pub macros: bool,
    pub cues: bool,
    print_options: Option<wp_core::cues::PrintOptions>,
    song_q: String,
    song_edit: Option<Value>,
    import_text: String,
    lib_kind: String,
    lib_q: String,
    msg_text: String,
    msg_tpl: Option<Value>,
    msg_fields: Vec<(String, String)>,
    msg_sec: i64,
    msg_obs: bool,
    quick_text: String,
    quick_was_open: bool,
    quick_focus: bool,
    /// 즉석 자막을 보내기 바로 전에 송출하던 묶음 ([내리기] 로 돌아갈 곳)
    quick_prev: Option<Deck>,
    timer_min: String,
    /// 무대 타이머 '몇 시까지' 칸 ("11:00")
    timer_at: String,
    /// '몇 시까지' 칸에 마지막으로 채워 넣은 실제 끝 시각 (타이머가 바뀌면 다시 채움)
    timer_at_shown: Option<String>,
    stage_msg: String,
    pin_text: String,
    macro_name: String,
    macro_msg: String,
    stage_child: Option<std::process::Child>,
    pub note: String,
}

fn err(r: anyhow::Result<impl Sized>) -> String {
    match r {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    }
}

impl App {
    pub(crate) fn trackb_shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        // 설정 → 단축키에서 바꾼 키를 따른다 (control.js actions.messages · quickText(열고 닫기) · webLyrics · printCue)
        let keyset = json!({ "shortcuts": self.core.lock().settings.get()["shortcuts"].clone() });
        let on = |id: &str, def: &str| crate::keys::pressed(ctx, &keyset, id, def);
        if on("messages", "Ctrl+M") { self.tb.message = true; }
        if on("quickText", "Ctrl+T") { self.tb.quick = !self.tb.quick; }
        if on("webLyrics", "Ctrl+L") { crate::lyrics_ui::open(); }
        if on("printCue", "Ctrl+P") { self.print_cue(); }
        // 템플릿 편집 창 위에서는 Ctrl+Z 가 그 창의 실행 취소 (큐시트 되돌리기가 아님)
        if !ctx.egui_wants_keyboard_input() && !self.tc.templates.owns_undo(ctx) && !self.tc.scenes.owns_undo(ctx) {
            if sc(Modifiers::CTRL, Key::Z) { self.core.lock().undo_items(false); self.edit = None; }
            if sc(Modifiers::CTRL, Key::Y) || sc(Modifiers::CTRL | Modifiers::SHIFT, Key::Z) { self.core.lock().undo_items(true); self.edit = None; }
        }
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (i, k) in keys.iter().enumerate() {
            if sc(Modifiers::ALT, *k) {
                let id = self.core.lock().settings.get()["macros"][i]["id"].as_str().map(String::from);
                if let Some(id) = id {
                    let mut c = self.core.lock();
                    if let Err(e) = c.run_macro(&id) { c.notify(e.to_string(), "warn"); }
                }
            }
        }
        // 예약 실행 (분이 바뀔 때만 확인)
        let now = chrono_now();
        let mut c = self.core.lock();
        c.check_schedule(now.0, &now.1, &now.2);
    }

    pub(crate) fn print_cue(&mut self) {
        let mut c = self.core.lock();
        if c.cue.is_none() {
            c.notify(wp_core::i18n::tr("먼저 큐시트를 여세요."), "warn");
            return;
        }
        self.tb.print_options = Some(serde_json::from_value(c.settings.get()["printCueOptions"].clone()).unwrap_or_default());
    }

    fn print_options_window(&mut self, ctx: &egui::Context) {
        use wp_core::i18n::tr;
        let Some(mut options) = self.tb.print_options.take() else { return };
        let before = serde_json::to_value(&options).unwrap();
        let mut open = true;
        let mut preview = false;
        let mut cancel = false;
        crate::widgets_win::window(ctx, "print-options", tr("큐시트 인쇄"), [390.0, 280.0]).open(&mut open).show(ctx, |ui| {
            ui.label(tr("인쇄할 내용을 고르세요."));
            ui.separator();
            ui.checkbox(&mut options.lyrics, tr("가사·공지 글"));
            ui.checkbox(&mut options.bible, tr("성경 본문"));
            ui.checkbox(&mut options.notes, tr("메모"));
            ui.checkbox(&mut options.chords, tr("코드 (찬양팀)"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut options.big, tr("큰 글씨"));
                ui.checkbox(&mut options.cols, tr("두 단"));
            });
            ui.weak(tr("브라우저에서 인쇄하거나 PDF로 저장할 수 있습니다."));
            crate::widgets_win::footer(ui, |ui| {
                preview = ui.add(crate::widgets_win::primary(tr("인쇄 미리보기 열기…"))).clicked() || crate::widgets_win::enter(ui);
                cancel = ui.add(crate::widgets_win::secondary(tr("취소"))).clicked();
            });
        });
        let after = serde_json::to_value(&options).unwrap();
        if before != after {
            let mut c = self.core.lock();
            c.settings.update(|s| s["printCueOptions"] = after);
            if let Err(e) = c.settings.save_if_dirty() { c.notify(e.to_string(), "error"); }
        }
        if preview {
            let r = self.core.lock().print_cue_file();
            let r = r.map_err(|e| e.to_string()).and_then(|p| wp_core::trackd::open_path(&p));
            if let Err(e) = r { self.core.lock().notify(format!("{}: {}", tr("인쇄 미리보기를 열지 못했습니다."), e), "error"); }
        }
        if open && !cancel { self.tb.print_options = Some(options); }
    }

    pub(crate) fn trackb_windows(&mut self, ctx: &egui::Context) {
        // 점검용: --open songs,lib,overlays,message,quick,stage,macros,cues
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let a: Vec<String> = std::env::args().collect();
            if let Some(v) = a.iter().position(|x| x == "--open").and_then(|i| a.get(i + 1)) {
                for w in v.split(',') {
                    match w { "songs" => self.tb.songs = true, "lib" => self.tb.lib = true, "overlays" => self.tb.overlays = true, "message" => self.tb.message = true, "quick" => self.tb.quick = true, "stage" => self.tb.stage = true, "macros" => self.tb.macros = true, "cues" => self.tb.cues = true, "lyrics" => crate::lyrics_ui::open(), "pptsplit" => crate::pptsplit_ui::want_open(), _ => {} }
                }
            }
        });
        // 메뉴 동작을 지정해 옵션 창을 격리 촬영한다.
        static PRINT_OPENED: std::sync::Once = std::sync::Once::new();
        PRINT_OPENED.call_once(|| {
            let args: Vec<String> = std::env::args().collect();
            if args.iter().position(|x| x == "--open-menu").and_then(|i| args.get(i + 1)).is_some_and(|s| s == "b:print") {
                self.tb.print_options = Some(serde_json::from_value(self.core.lock().settings.get()["printCueOptions"].clone()).unwrap_or_default());
            }
        });
        self.print_options_window(ctx);
        self.songs_window(ctx);
        self.lib_window(ctx);
        self.overlays_window(ctx);
        self.message_window(ctx);
        self.quick_window(ctx);
        self.stage_window(ctx);
        self.macros_window(ctx);
        self.cues_window(ctx);
        self.pptsplit_window(ctx); // [갈래 C] PPT 나누기 창
        self.lyrics_window(ctx);
        self.names_window(ctx); // 이름 자막
        self.readings_window(ctx); // 교독문
        self.set_window(ctx); // 비상용 예배 세트
        self.apply_sheets(); // 악보 붙이기 (PDF 변환이 끝난 것)
        self.design_window(ctx); // 자막 디자인 고르기
        self.word_replace_window(ctx); // 단어 바꾸기
        crate::pptimport_ui::drain();
        self.pptimport_window(ctx); // PPT 찬양 가져오기
        self.trouble_window(ctx); // 증상별 문제 해결
        self.music_tick(ctx);
        self.system_windows(ctx);
    }

    pub(crate) fn add_to_cue(&mut self, it: Value) {
        // 넣고 곧바로 미리보기(바로 송출이면 송출) · 같은 것이 이미 있으면 그 순서를 고름 · 연타 무시 (wp_core::pick)
        let at = self.sel.map(|s| s + 1);
        let r = self.core.lock().add_picked_item(it, at, false);
        crate::app::picked_sel(&mut self.sel, &mut self.edit, r);
    }

    // ---------------- 찬양 ----------------
    fn songs_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.songs;
        crate::widgets_win::window(ctx, "songs", wp_core::i18n::tr("찬양 라이브러리"), [520.0, 560.0]).open(&mut open).show(ctx, |ui|  self.songs_panel(ui));
        self.tb.songs = open;
    }

    // ---------------- 라이브러리 ----------------
    fn lib_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.lib;
        if self.tb.lib_kind.is_empty() { self.tb.lib_kind = "image".into(); }
        crate::widgets_win::window(ctx, "lib", wp_core::i18n::tr("라이브러리 (그림·영상·음악)"), [520.0, 520.0]).open(&mut open).show(ctx, |ui| { ui.set_max_height(520.0f32.min(ctx.content_rect().height() - 200.0)); self.library_panel(ui) }); // 격자가 남은 높이를 다 쓰므로 창 높이를 묶음
        self.tb.lib = open;
    }

    // ---------------- 왼쪽 탭에도 쓰는 패널 ----------------
    pub(crate) fn songs_panel(&mut self, ui: &mut egui::Ui) {
        crate::dnd::zone(crate::dnd::Zone::Songs, ui.available_rect_before_wrap());
        // Electron library.js drawSongs: 검색칸 · + 새 찬양 · 가사 찾기 · 가져오기 ▾ / 목록 줄(🎵 · 굵은 제목 · 흐린 첫 줄 · 고치기)
        use crate::theme::{pal, rich, Weight};
        use crate::widgets::Btn;
        use wp_core::i18n::tr;
        let p = pal();
        let bar_off = ui.data(|d| d.get_temp::<bool>(egui::Id::new("lib-bar-off"))).unwrap_or(false);
        let paste_id = egui::Id::new("song-paste-open");
        let mut paste_open = ui.data(|d| d.get_temp::<bool>(paste_id)).unwrap_or(false);
        if !bar_off {
            // .lib-bar: panel2 바탕 · 여백 7px 8px · 아래 line 선 · 높이 30 칸
            let bar = egui::Frame::new().fill(p.panel2).inner_margin(egui::Margin::symmetric(8, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let bw = 98.0 + 110.0 + 112.0 + 78.0 + 24.0;
                    let w = (ui.available_width() - bw).max(140.0);
                    ui.add_sized([w, 30.0], egui::TextEdit::singleline(&mut self.tb.song_q).hint_text(tr("찬양 제목·가사로 찾기")).vertical_align(egui::Align::Center).margin(egui::Margin::symmetric(9, 4)));
                    if ui.add(Btn::new(tr("새 찬양")).icon("plus").height(30.0).tooltip(tr("새 찬양 가사 입력"))).clicked() {
                        self.tb.song_edit = Some(json!({ "title": "", "lyrics": "", "credit": "", "tags": "", "arrangement": "", "key": "", "meter": "", "bpm": "" }));
                    }
                    if ui.add(Btn::new(tr("가사 찾기")).icon("globe").height(30.0).tooltip(tr("벅스 · 지니 · 멜론에서 가사를 찾아 찬양 슬라이드로 (한 곡씩, Ctrl+L)"))).clicked() {
                        crate::lyrics_ui::open();
                    }
                    if ui.add(Btn::new(tr("PPT에서")).height(30.0).tooltip(tr("PPT 찬양을 글 찬양으로 한꺼번에 가져오기"))).clicked() {
                        crate::pptimport_ui::open();
                    }
                    let imp = ui.add(Btn::new(tr("가져오기")).icon("download").caret().height(30.0).tooltip(tr("파일 · 폴더 통째로 · 여러 곡 붙여넣기")));
                    egui::Popup::menu(&imp).show(|ui| {
                        ui.set_min_width(260.0);
                        if ui.button(tr("파일 고르기… (OpenLP · ChordPro · ProPresenter 6 · PPT · txt · 콘티 json)")).clicked() {
                            ui.close();
                            if let Some(fs) = rfd::FileDialog::new().add_filter(tr("찬양 파일"), &wp_core::songimport::SONG_EXT_PICK).pick_files() {
                                self.import_song_paths(&fs);
                            }
                        }
                        if ui.button(tr("폴더 통째로… (하위 폴더까지)")).clicked() {
                            ui.close();
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                let mut fs = vec![];
                                collect_song_files(&d, &mut fs, 0);
                                if fs.is_empty() { self.tb.note = tr("그 폴더에 찬양 파일이 없습니다."); } else { self.import_song_paths(&fs); }
                            }
                        }
                        if ui.button(tr("여러 곡 붙여넣기…")).clicked() {
                            paste_open = true;
                            ui.close();
                        }
                    });
                });
            });
            ui.painter().hline(bar.response.rect.x_range(), bar.response.rect.bottom() - 0.5, egui::Stroke::new(1.0, p.line));
        }
        if paste_open {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.label(rich(tr("가사 붙여 넣어 가져오기 (여러 곡은 '# 제목' 줄로 나눔)"), 12.0, Weight::Regular, p.muted));
                ui.add(egui::TextEdit::multiline(&mut self.tb.import_text).desired_rows(5).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if ui.add(Btn::new(tr("가져오기")).kind(crate::widgets::Kind::Primary).height(28.0)).clicked() {
                        let r = self.core.lock().import_song_text(&self.tb.import_text, 2);
                        self.tb.note = match r { Ok(v) => format!("{}곡 저장 · 같은 제목 {}곡 건너뜀", v["saved"], v["skipped"]), Err(e) => e.to_string() };
                        paste_open = false;
                    }
                    if ui.add(Btn::new(tr("닫기")).height(28.0)).clicked() { paste_open = false; }
                });
            });
        }
        ui.data_mut(|d| d.insert_temp(paste_id, paste_open));
        // .lib-body: 목록 줄
        let list = self.core.lock().list_songs(&self.tb.song_q);
        let sel_id = egui::Id::new("song-sel");
        let mut sel: Option<String> = ui.data(|d| d.get_temp(sel_id)).flatten();
        ui.add_space(4.0);
        if list.is_empty() {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 12)).show(ui, |ui| {
                ui.label(rich(if self.tb.song_q.trim().is_empty() { tr("저장한 찬양이 없습니다. ＋ 새 찬양 으로 가사를 입력하거나, 큐시트의 찬양 순서에서 '라이브러리에 저장'을 누르세요.") } else { tr("찾는 찬양이 없습니다.") }, 13.0, Weight::Regular, p.muted));
            });
        }
        for s in &list {
            let id = s["id"].as_str().unwrap_or("").to_string();
            // Key 가 있으면 흐린 첫 줄 앞에 (예: "G · 내가 누려왔던…")
            let first = match s["key"].as_str().filter(|k| !k.trim().is_empty()) { Some(k) => format!("{} · {}", k.trim(), s["first"].as_str().unwrap_or("")), None => s["first"].as_str().unwrap_or("").to_string() };
            let (row, edit, add) = song_row(ui, s["title"].as_str().unwrap_or(""), &first, sel.as_deref() == Some(id.as_str()));
            crate::widgets::mark(&format!("song-row-{}", s["title"].as_str().unwrap_or("")), row.rect);
            // ctxmenu.js libraryMenu: 큐시트에 넣기 (더블클릭) · 그 줄의 단추(고치기)
            let bsrc = || crate::basket_ui::Src::Song(id.clone());
            crate::basket_ui::drag_source(ui, &row, s["title"].as_str().unwrap_or(""), bsrc);
            let menu = crate::ctx_ui::lib_menu(&row, s["title"].as_str().unwrap_or(""), true, &[crate::ctx_ui::LibOp::new("edit", Some("pencil"), tr("고치기"))], Some(&bsrc));
            if add || menu == Some("cue") {
                let it = self.core.lock().song_item(&id);
                if let Some(it) = it { self.add_to_cue(it); }
            } else if edit.clicked() || menu == Some("edit") {
                self.tb.song_edit = self.core.lock().get_song(&id);
            } else {
                // library.js:84 한 번 = 고르기, 두 번 = 큐시트에 넣기 (넣기는 한 번만)
                match crate::widgets::click2(ui, ("lib-song", &id), &row) {
                    crate::widgets::Click::Double => {
                        let it = self.core.lock().song_item(&id);
                        if let Some(it) = it { self.add_to_cue(it); }
                    }
                    crate::widgets::Click::Single => sel = Some(id.clone()),
                    crate::widgets::Click::None => {}
                }
            }
            row.on_hover_text(tr("두 번 누르면 큐시트에 넣습니다"));
        }
        ui.data_mut(|d| d.insert_temp(sel_id, sel));
        if !self.tb.note.is_empty() {
            ui.add_space(4.0);
            ui.label(rich(wp_core::i18n::tr_dyn(&self.tb.note), 12.0, Weight::Regular, p.muted));
        }
        if let Some(mut e) = self.tb.song_edit.take() {
            let mut close = false;
            let mut saved: Option<Value> = None;
            ui.add_space(6.0);
            crate::widgets::card_frame().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.label(rich(if e["id"].as_str().is_some() { tr("찬양 고치기") } else { tr("새 찬양") }, 14.0, Weight::SemiBold, p.text));
                let e = &mut e;
                let mut s = |k: &str, ui: &mut egui::Ui, multi: bool| {
                    let mut v = e[k].as_str().unwrap_or("").to_string();
                    let r = if multi { ui.add(egui::TextEdit::multiline(&mut v).desired_rows(8).desired_width(f32::INFINITY)) } else { ui.add(egui::TextEdit::singleline(&mut v).desired_width(f32::INFINITY)) };
                    if r.changed() { e[k] = json!(v); }
                };
                ui.label(tr("제목")); s("title", ui, false);
                ui.label(tr("가사 (빈 줄로 슬라이드, [1절] [후렴] 이름표)")); s("lyrics", ui, true);
                ui.label(tr("곡 정보 (작사·작곡·저작권)")); s("credit", ui, false);
                ui.label(tr("기본 부를 순서 (예: 1 C 2 C)")); s("arrangement", ui, false);
                // 찬양팀용 곡 정보: 큐시트에 넣으면 진행 메모로 따라간다
                ui.horizontal(|ui| {
                    for (k, label, hint, w) in [("key", tr("Key"), "G", 60.0), ("meter", tr("박자"), "4/4", 60.0), ("bpm", tr("빠르기 (BPM)"), "72", 60.0)] {
                        ui.label(label);
                        let mut v = e[k].as_str().unwrap_or("").to_string();
                        if ui.add(egui::TextEdit::singleline(&mut v).hint_text(hint).desired_width(w)).changed() { e[k] = json!(v); }
                    }
                });
                crate::media_ui::song_arrangements(ui, &mut self.core.lock(), e);
                let e2 = e.clone();
                ui.horizontal(|ui| {
                    if ui.add(Btn::new(tr("저장")).kind(crate::widgets::Kind::Primary)).clicked() {
                        let r = self.core.lock().save_song(&e2);
                        match r { Ok(v) => { saved = Some(v); self.tb.note = tr("찬양을 저장했습니다."); } Err(x) => self.tb.note = x.to_string() }
                    }
                    if let Some(id) = e2["id"].as_str() {
                        let q = tr("이 찬양이 라이브러리에서 지워지고 되살릴 수 없습니다.");
                        if crate::widgets::confirm_delete(ui, egui::Id::unique(("song-del", id)), &tr("지우기"), &q) { self.tb.note = err(self.core.lock().delete_song(id)); close = true; }
                    }
                    if ui.add(Btn::new(tr("닫기"))).clicked() { close = true; }
                });
            });
            self.tb.song_edit = if close { None } else { Some(saved.unwrap_or(e)) };
        }
    }

    /// 찬양 파일 여러 개 가져오기 (결과는 tb.note)
    pub(crate) fn import_song_paths(&mut self, fs: &[std::path::PathBuf]) {
        let r = self.core.lock().import_song_files(fs);
        self.tb.note = match r {
            Ok(v) => {
                let errs: Vec<String> = v["errors"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                format!("{}곡 저장 · 같은 제목 {}곡 건너뜀{}", v["saved"], v["skipped"], if errs.is_empty() { String::new() } else { format!(" · 못 읽음: {}", errs.join(" / ")) })
            }
            Err(e) => e.to_string(),
        };
    }

    pub(crate) fn library_panel(&mut self, ui: &mut egui::Ui) {
        crate::dnd::zone(crate::dnd::Zone::Lib(if self.tb.lib_kind == "audio" { "audio".into() } else { "image".into() }), ui.available_rect_before_wrap());

        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tb.lib_kind, "image".to_string(), wp_core::i18n::tr("그림·영상"));
            ui.selectable_value(&mut self.tb.lib_kind, "audio".to_string(), wp_core::i18n::tr("음악"));
            if ui.button(wp_core::i18n::tr("폴더 더하기…")).clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    let k = self.tb.lib_kind.clone();
                    self.tb.note = err(self.core.lock().add_lib_folder(&k, &d));
                }
            }
            if ui.button(wp_core::i18n::tr("파일 넣기…")).on_hover_text(wp_core::i18n::tr("폴더 밖 파일도 (끌어다 놓은 파일처럼 기억)")).clicked() {
                if let Some(fs) = rfd::FileDialog::new().pick_files() {
                    let items = self.core.lock().add_dropped_files(&fs);
                    for it in items { let mut x = wp_core::core::new_item(it["type"].as_str().unwrap_or("image"), ""); wp_core::settings::merge_into(&mut x, &it); self.add_to_cue(x); }
                }
            }
        });
        let kind = self.tb.lib_kind.clone();
        let folders = wp_core::library::folders(self.core.lock().settings.get(), &kind);
        if folders.is_empty() {
            crate::widgets_win::hint(ui, &wp_core::i18n::tr_args("등록한 {1} 폴더가 없습니다. '폴더 더하기…' 로 교회 {2} 폴더를 등록하세요.", &[&(if kind == "audio" { wp_core::i18n::tr_s("음악") } else { wp_core::i18n::tr_s("그림·영상") }), &(if kind == "audio" { wp_core::i18n::tr_s("음악") } else { wp_core::i18n::tr_s("사진") })]));
        }
        for f in &folders {
            ui.horizontal(|ui| {
                ui.label(wp_core::i18n::tr_args("{1} ({2}개){3}", &[&(f["name"].as_str().unwrap_or("")), &(f["count"]), &(if f["exists"] == false { wp_core::i18n::tr_s(" · 폴더 없음") } else { "" })]));
                if ui.small_button(wp_core::i18n::tr("빼기")).clicked() { self.core.lock().remove_lib_folder(&kind, f["path"].as_str().unwrap_or("")); }
            });
        }
        ui.add(egui::TextEdit::singleline(&mut self.tb.lib_q).hint_text(wp_core::i18n::tr("파일 이름으로 찾기")));
        let files = self.core.lock().search_lib(&kind, &self.tb.lib_q, "");
        if kind == "image" {
            self.lib_grid(ui, &files); // 썸네일 격자
        } else {
            // library.js:339-342 음악 줄: ▶ 바로 재생 · 한 번 = 고르기 · 두 번 = 음악 순서로 큐시트에 넣기 (끌어 놓기 대신 '순서로' 단추도)
            let sel_id = egui::Id::new("lib-audio-sel");
            let mut sel: String = ui.data(|d| d.get_temp(sel_id)).unwrap_or_default();
            let mut add: Option<Value> = None;
            egui::ScrollArea::vertical().id_salt("libfiles").show(ui, |ui| {
                for (k, f) in files.iter().take(300).enumerate() {
                    let url = f["url"].as_str().unwrap_or("").to_string();
                    let name = f["name"].as_str().unwrap_or("").to_string();
                    ui.horizontal(|ui| {
                        if ui.small_button("▶").on_hover_text(wp_core::i18n::tr("바로 재생 (조작 PC)")).clicked() {
                            crate::music_ui::play_now(&url, &name);
                        }
                        let row = ui.selectable_label(sel == url, &name).on_hover_text(wp_core::i18n::tr("두 번 누르면 음악 순서로 큐시트에 넣습니다 (고른 순서 다음)"));
                        crate::widgets::mark(&format!("lib-audio-{k}"), row.rect);
                        match crate::widgets::click2(ui, ("lib-audio", url.as_str()), &row) {
                            crate::widgets::Click::Single => sel = url.clone(),
                            crate::widgets::Click::Double => { sel = url.clone(); add = Some(f.clone()); }
                            crate::widgets::Click::None => {}
                        }
                        let bsrc = || crate::basket_ui::Src::Item(crate::media_ui::media_item(f, true));
                        crate::basket_ui::drag_source(ui, &row, &name, bsrc);
                        match crate::ctx_ui::lib_menu(&row, &name, true, &[crate::ctx_ui::LibOp::new("play", Some("play"), wp_core::i18n::tr("바로 재생 (조작 PC)"))], Some(&bsrc)) {
                            Some("cue") => add = Some(f.clone()),
                            Some("play") => crate::music_ui::play_now(&url, &name),
                            _ => {}
                        }
                        ui.weak(f["folder"].as_str().unwrap_or(""));
                        if ui.small_button(wp_core::i18n::tr("순서로")).on_hover_text(wp_core::i18n::tr("음악 순서로 큐시트에 넣기 (두 번 눌러도)")).clicked() { add = Some(f.clone()); }
                        if ui.small_button(wp_core::i18n::tr("고른 순서 배경 음악")).clicked() {
                            if let Some(i) = self.sel {
                                let mut c = self.core.lock();
                                c.remember_items();
                                if let Some(cue) = &mut c.cue { if let Some(it) = cue.items.get_mut(i) { it["music"] = json!(url); } }
                                c.save_cue();
                                self.edit = None;
                            }
                        }
                    });
                }
            });
            ui.data_mut(|d| d.insert_temp(sel_id, sel));
            if let Some(f) = add {
                let name = f["name"].as_str().unwrap_or("").to_string();
                self.add_lib_item(crate::media_ui::media_item(&f, true));
                self.core.lock().notify(wp_core::i18n::tr_args("'{1}' 을(를) 큐시트에 넣었습니다.", &[&name]), "ok");
            }
        }
        let bg_on = self.core.lock().layers.media.is_some();
        crate::widgets_win::footer_split(
            ui,
            |ui| {
                if ui.add(crate::widgets_win::secondary(wp_core::i18n::tr("배경 미디어 끄기")).icon("monitor-off").enabled(bg_on).tooltip(if bg_on { wp_core::i18n::tr("송출 화면의 배경 그림 · 영상을 끕니다") } else { wp_core::i18n::tr("지금 송출 배경으로 쓰는 그림 · 영상이 없습니다") })).clicked() {
                    self.core.lock().set_background_media(None);
                }
            },
            |_| {},
        );
    }

    // ---------------- 오버레이 ----------------
    fn overlays_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.overlays;
        crate::widgets_win::window(ctx, "overlays", wp_core::i18n::tr("오버레이"), [460.0, 420.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            self.overlays_panel(ui);
        });
        self.tb.overlays = open;
    }

    pub(crate) fn overlays_panel(&mut self, ui: &mut egui::Ui) {
            ui.horizontal_wrapped(|ui| {
                for (ty, label) in [("clock", "시계"), ("countdown", "카운트다운"), ("banner", "배너"), ("text", "글자"), ("logo", "로고")] {
                    if ui.button(format!("+ {label}")).clicked() {
                        let base = match ty { "countdown" => json!({ "type": ty, "target": "5", "doneText": "" }), "banner" => json!({ "type": ty, "text": "환영합니다", "bg": "rgba(0,0,0,0.7)", "full": true }), "text" => json!({ "type": ty, "text": "글자" }), "logo" => json!({ "type": ty, "image": "/shared/assets/sa-shield.png" }), _ => json!({ "type": ty }) };
                        self.tb.note = err(self.core.lock().save_overlay(&base));
                    }
                }
                if ui.button(wp_core::i18n::tr("모두 끄기·다시 켜기")).clicked() { self.core.lock().toggle_overlays_off(); }
            });
            let list = self.core.lock().overlays();
            egui::ScrollArea::vertical().id_salt("ovl").show(ui, |ui| {
                for o in list {
                    let id = o["id"].as_str().unwrap_or("").to_string();
                    let mut v = o.clone();
                    let mut changed = false;
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            let mut on = o["on"].as_bool().unwrap_or(false);
                            if ui.checkbox(&mut on, o["name"].as_str().unwrap_or("")).changed() { let _ = self.core.lock().toggle_overlay(&id, Some(on)); }
                            // 종류 이름: 바구니로 끌어 담기 · 오른쪽 클릭
                            let kind = ui.add(egui::Label::new(RichText::new(ov_type_ko(o["type"].as_str().unwrap_or(""))).small().color(crate::theme::pal().muted)).sense(egui::Sense::click())).on_hover_text(wp_core::i18n::tr("끌거나 오른쪽 클릭해 바구니에 담기"));
                            crate::widgets::mark(&format!("ovl-kind-{id}"), kind.rect);
                            let bsrc = || crate::basket_ui::Src::Overlay(id.clone());
                            crate::basket_ui::drag_source(ui, &kind, o["name"].as_str().unwrap_or(""), bsrc);
                            kind.context_menu(|ui| {
                                ui.set_min_width(220.0);
                                crate::basket_ui::menu_items(ui, bsrc);
                            });
                            for (out, lb) in [("main", "예배당"), ("overlay", "OBS")] {
                                let mut has = o["outputs"].as_array().is_some_and(|a| a.iter().any(|x| x == out));
                                if ui.checkbox(&mut has, lb).changed() {
                                    let mut outs: Vec<Value> = o["outputs"].as_array().cloned().unwrap_or_default();
                                    outs.retain(|x| x != out);
                                    if has { outs.push(json!(out)); }
                                    v["outputs"] = json!(outs);
                                    changed = true;
                                }
                            }
                            let q = wp_core::i18n::tr_args("'{1}' 오버레이를 지웁니다.", &[&(o["name"].as_str().unwrap_or(""))]);
                            if crate::widgets::confirm_delete(ui, egui::Id::unique(("ovl-del", &id)), &wp_core::i18n::tr("지우기"), &q) { self.core.lock().delete_overlay(&id); }
                        });
                        ui.horizontal(|ui| {
                            for k in ["text", "target"] {
                                if (k == "text" && ["banner", "text"].contains(&o["type"].as_str().unwrap_or(""))) || (k == "target" && o["type"] == "countdown") {
                                    let mut s = v[k].as_str().unwrap_or("").to_string();
                                    if ui.add(egui::TextEdit::singleline(&mut s).desired_width(200.0).hint_text(if k == "target" { wp_core::i18n::tr_s("HH:MM 또는 분") } else { wp_core::i18n::tr_s("글") })).changed() { v[k] = json!(s); changed = true; }
                                }
                            }
                            egui::ComboBox::from_id_salt(format!("pos{id}")).selected_text(pos_ko(v["position"].as_str().unwrap_or(""))).show_ui(ui, |ui| {
                                for p in wp_core::overlays::POSITIONS { if ui.selectable_label(v["position"] == p, pos_ko(p)).clicked() { v["position"] = json!(p); changed = true; } }
                            });
                            let mut size = v["size"].as_f64().unwrap_or(44.0);
                            if ui.add(egui::DragValue::new(&mut size).range(10.0..=800.0).prefix("크기 ")).changed() { v["size"] = json!(size); changed = true; }
                        });
                    });
                    if changed { self.tb.note = err(self.core.lock().save_overlay(&v)); }
                }
            });
    }

    pub(crate) fn library_kind_panel(&mut self, ui: &mut egui::Ui, kind: &str) {
        self.tb.lib_kind = kind.into();
        self.library_panel(ui);
    }

    // ---------------- 회중 메시지 ----------------
    fn message_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.message;
        crate::widgets_win::window(ctx, "message", wp_core::i18n::tr("회중 메시지"), [460.0, 480.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            use crate::widgets::{self, Btn, HoverOp, Kind, Size};
            use crate::theme::pal;
            use wp_core::i18n::tr;
            let p = pal();
            // Electron messagepanel.js: 설명 · 지금 보이는 메시지 · 틀 · 글 · 채울 칸 · 미리보기 · 표시 시간 · 보이기/숨기기 · 틀로 저장
            ui.label(egui::RichText::new(tr("유아실 호출 · 차량 이동처럼 짧은 알림을 예배당 화면·OBS 아래에 띠로 보입니다. 슬라이드는 그대로입니다.")).small().color(p.muted));
            let now = self.core.lock().b.message.as_ref().map(|m| m.text.clone());
            ui.horizontal_wrapped(|ui| {
                match &now {
                    Some(t) => {
                        widgets::status_dot(ui, p.live, &tr("지금 보이는 중:"));
                        ui.label(egui::RichText::new(t).strong());
                        if ui.add(Btn::new(tr("숨기기")).icon("eye-off").kind(Kind::Danger).size(Size::Sm).tooltip(tr("예배당 화면·OBS 에서 메시지를 내립니다"))).clicked() { self.core.lock().clear_message(); }
                    }
                    None => { widgets::muted(ui, &tr("지금 보이는 메시지 없음")); }
                }
            });
            ui.add_space(4.0);
            let tpls = self.core.lock().settings.get()["messageTemplates"].as_array().cloned().unwrap_or_default();
            let del_id = egui::Id::unique("msg-tpl-del");
            let del_target = egui::Id::unique("msg-tpl-del-target");
            ui.horizontal_wrapped(|ui| {
                for t in &tpls {
                    let tid = t["id"].as_str().unwrap_or("").to_string();
                    let on = self.tb.msg_tpl.as_ref().is_some_and(|c| c["id"] == tid.as_str());
                    let r = ui.add(Btn::new(t["name"].as_str().unwrap_or("")).size(Size::Sm).selected(on).tooltip(tr("이 틀로 글 채우기")));
                    // 지우기는 칩에 마우스를 올렸을 때만 뜨고, 누르면 아래에서 한 번 더 묻는다 (휴리스틱 평가 3번)
                    if widgets::hover_ops_float(ui, egui::Id::unique(("msg-tpl", &tid)), r.rect, &[HoverOp::new("del", "x", tr("이 틀 지우기")).danger()]) == Some("del") {
                        ui.data_mut(|d| d.insert_temp(del_target, (tid.clone(), t["name"].as_str().unwrap_or("").to_string())));
                        widgets::confirm_arm(ui, del_id, true);
                    }
                    if r.clicked() {
                        let text = t["text"].as_str().unwrap_or("").to_string();
                        self.tb.msg_fields = wp_core::overlays::template_fields(&text).into_iter().map(|f| (f, String::new())).collect();
                        self.tb.msg_sec = t["seconds"].as_i64().unwrap_or(0);
                        self.tb.msg_text = text;
                        self.tb.msg_tpl = Some(t.clone());
                    }
                }
                if ui.add(Btn::new(tr("새 글")).icon("plus").kind(Kind::Ghost).size(Size::Sm)).clicked() {
                    self.tb.msg_tpl = None;
                    self.tb.msg_text.clear();
                    self.tb.msg_fields.clear();
                }
            });
            if widgets::confirm_armed(ui, del_id) {
                let (tid, name) = ui.data(|d| d.get_temp::<(String, String)>(del_target)).unwrap_or_default();
                if widgets::confirm_row(ui, del_id, &wp_core::i18n::tr_args("'{1}' 틀을 지웁니다.", &[&name])) {
                    self.core.lock().delete_message_template(&tid);
                    if self.tb.msg_tpl.as_ref().is_some_and(|c| c["id"] == tid.as_str()) { self.tb.msg_tpl = None; }
                }
            }
            ui.add(egui::TextEdit::multiline(&mut self.tb.msg_text).desired_rows(2).desired_width(f32::INFINITY).hint_text(tr("예: {이름} 어린이 부모님, 유아실로 와 주세요")));
            // 틀 버튼뿐 아니라 직접 입력하거나 고친 칸도 즉시 반영하고 기존 입력값은 유지한다.
            let fields = wp_core::overlays::template_fields(&self.tb.msg_text);
            self.tb.msg_fields = fields.into_iter().map(|key| {
                let value = self.tb.msg_fields.iter().find(|(k, _)| k == &key).map(|(_, v)| v.clone()).unwrap_or_default();
                (key, value)
            }).collect();
            if self.tb.msg_fields.is_empty() {
                widgets::muted(ui, &tr("채울 칸이 없습니다 (글에 {이름} 처럼 쓰면 여기에 '이름' 칸이 생깁니다)"));
            }
            for (k, v) in self.tb.msg_fields.iter_mut() {
                ui.horizontal(|ui| { ui.label(k.as_str()); ui.text_edit_singleline(v); });
            }
            // 보내기 전 모습 (휴리스틱 평가 17번): 예배당 화면 16:9 아래 띠
            let filled = wp_core::overlays::fill_template(&self.tb.msg_text, &self.tb.msg_fields);
            ui.label(egui::RichText::new(tr("미리보기")).small().color(p.muted));
            message_preview(ui, &filled);
            crate::widgets::form_row(ui, &tr("표시 시간"), |ui| ui.horizontal_wrapped(|ui| {
                let label = |s: i64| match s { 0 => tr("숨길 때까지 계속"), s if s % 60 == 0 => wp_core::i18n::tr_args("{1}분 뒤 숨김", &[&(s / 60)]), s => wp_core::i18n::tr_args("{1}초 뒤 숨김", &[&s]) };
                egui::ComboBox::from_id_salt("msg-sec").selected_text(label(self.tb.msg_sec)).show_ui(ui, |ui| {
                    for s in MSG_SECS { ui.selectable_value(&mut self.tb.msg_sec, s, label(s)); }
                });
                ui.add(egui::DragValue::new(&mut self.tb.msg_sec).range(0..=3600).suffix(tr("초"))).on_hover_text(tr("직접 정하기 (0이면 숨길 때까지 계속)"));
            }));
            crate::widgets::form_row(ui, &tr("보일 곳"), |ui| ui.horizontal(|ui| {
                let mut main = true;
                ui.add_enabled(false, egui::Checkbox::new(&mut main, tr("예배당 화면"))).on_disabled_hover_text(tr("회중 메시지는 항상 예배당 화면에 보입니다"));
                ui.checkbox(&mut self.tb.msg_obs, tr("OBS 자막에도"));
            }));
            ui.horizontal(|ui| {
                let empty = filled.trim().is_empty();
                let tip = if empty { tr("보일 글을 먼저 쓰거나 위에서 틀을 고르세요") } else { tr("지금 바로 예배당 화면에 띠를 띄웁니다") };
                if ui.add(Btn::new(tr("예배당 화면에 보이기")).icon("megaphone").kind(Kind::Send).enabled(!empty).tooltip(tip)).clicked() {
                    let mut outs = vec!["main".to_string()];
                    if self.tb.msg_obs { outs.push("overlay".into()); }
                    self.tb.note = err(self.core.lock().show_message(&filled, &outs, self.tb.msg_sec));
                }
                if ui.add(Btn::new(tr("숨기기")).icon("eye-off").enabled(now.is_some()).tooltip(if now.is_some() { tr("메시지를 내립니다") } else { tr("지금 보이는 메시지가 없습니다") })).clicked() { self.core.lock().clear_message(); }
                let can_save = !self.tb.msg_text.trim().is_empty();
                if ui.add(Btn::new(tr("틀로 저장")).icon("plus").enabled(can_save).tooltip(if can_save { tr("자주 쓰는 알림을 틀로 저장해 두면 위 단추로 바로 불러옵니다") } else { tr("저장할 글을 먼저 쓰세요") })).clicked() {
                    let name: String = self.tb.msg_text.chars().take(12).collect();
                    let id = self.tb.msg_tpl.as_ref().and_then(|t| t["id"].as_str()).unwrap_or("").to_string();
                    let t = json!({ "id": id, "name": name, "text": self.tb.msg_text, "seconds": self.tb.msg_sec });
                    self.tb.note = err(self.core.lock().save_message_template(&t));
                }
            });
            if !self.tb.note.is_empty() { ui.label(egui::RichText::new(wp_core::i18n::tr_dyn(&self.tb.note)).small().color(p.warn)); }
        });
        self.tb.message = open;
    }

    // ---------------- 즉석 자막 ----------------
    // quicktext.js: Enter 송출 · Shift+Enter 줄 바꿈 · Esc 닫기 · 보낸 글은 최근 목록(12개)에 남아 다시 누르면 또 나감 ·
    // 길면 공지처럼 여러 장으로 나눔(F6 으로 넘김) · '큐시트에 넣기' 는 첫 줄(20자)을 이름으로 한 공지 순서
    pub(crate) fn quick_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.quick;
        let input_id = egui::Id::new("quick-text-input");
        if open && !self.tb.quick_was_open {
            self.tb.quick_focus = true; // 열면 바로 쓸 수 있게 (open → input.focus()) — 창이 처음 그려질 때까지 계속 요청
        }
        // Enter(Shift 없이) 는 줄 바꿈 전에 가로채 송출 · Esc 는 닫기 (보조 화면 끄기보다 먼저)
        let focused = ctx.memory(|m| m.has_focus(input_id));
        let enter = open && focused && ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(Modifiers::NONE, Key::Enter)); // consume_key 는 Shift 를 무시하므로 직접 본다
        if open && focused && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            open = false;
        }
        let mut resend: Option<String> = None;
        let mut forget: Option<String> = None;
        let mut edit: Option<String> = None;
        let mut send = enter;
        let mut add = false;
        // 창이 닫혀 있으면 읽지 않는다. 폴더 경로만 잠금 안에서 꺼내고 파일은 잠금 밖에서 (전에는 매 프레임 잠금을 쥔 채 읽었다)
        let quick_dir = self.core.lock().data_dir.clone();
        let recent = if open { quick_recent(&quick_dir) } else { vec![] };
        let mut down = false;
        let live_now = self.core.lock().quick_is_live();
        crate::widgets_win::window(ctx, "quick", wp_core::i18n::tr("즉석 자막"), [440.0, 330.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            use crate::widgets::{Btn, Kind, Size};
            use crate::widgets_win as win;
            use wp_core::i18n::tr;
            win::lead(ui, &tr("쓴 글을 송출 화면(예배당 · 방송)에 곧바로 띄웁니다."));
            let r = ui.add(egui::TextEdit::multiline(&mut self.tb.quick_text).id(input_id).desired_rows(3).desired_width(f32::INFINITY).hint_text(tr("예: 예배 후 전 교인 식사가 있습니다")));
            crate::widgets::mark("quick-input", r.rect);
            if self.tb.quick_focus { if r.has_focus() { self.tb.quick_focus = false } else { r.request_focus() } }
            win::hint(ui, &tr("Enter 송출 · Shift+Enter 줄 바꿈 · Esc 닫기"));
            ui.add_space(crate::theme::sp::X4);
            ui.horizontal(|ui| {
                let c = ui.add(Btn::new(tr("큐시트에 넣기")).icon("plus").tooltip(tr("고른 순서 다음에 '공지' 순서로 넣습니다")));
                crate::widgets::mark("quick-cue", c.rect);
                add = c.clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = ui.add(Btn::new(tr("송출")).kind(Kind::Primary).icon("play").tooltip(tr("지금 송출 화면에 띄웁니다 (Enter)"))); // 이 창의 주된 일 하나
                    crate::widgets::mark("quick-send", b.rect);
                    send |= b.clicked();
                    let d = ui.add(Btn::new(tr("내리기")).enabled(live_now).tooltip(if live_now { tr("즉석 자막을 내리고 앞에 송출하던 화면으로 돌아갑니다") } else { tr("지금 송출 중인 즉석 자막이 없습니다") }));
                    crate::widgets::mark("quick-down", d.rect);
                    down = d.clicked();
                });
            });
            if live_now {
                win::status(ui, win::Tone::Info, &tr("지금 즉석 자막이 송출 중입니다."));
            }
            win::section(ui, &tr("최근에 보낸 글"));
            if recent.is_empty() {
                win::hint(ui, &tr("보낸 글이 여기에 남습니다. 누르면 다시 송출합니다."));
            }
            for (i, q) in recent.iter().enumerate() {
                let (rect, resp) = win::list_row(ui, crate::theme::ctl_h() + 2.0, false);
                let one = q.replace('\n', " / ");
                let ops_w = 2.0 * (crate::theme::ctl(crate::theme::Ctl::Sm) + 4.0);
                crate::widgets::text_elided(ui, egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, &one, crate::theme::Type::Body.font(), crate::theme::pal().text, rect.width() - 16.0 - ops_w);
                let resp = resp.on_hover_text(tr("누르면 이 글을 다시 송출"));
                crate::widgets::mark(&format!("quick-recent-{i}"), rect);
                let s = crate::theme::ctl(crate::theme::Ctl::Sm);
                let fr = egui::Rect::from_center_size(egui::pos2(rect.right() - 4.0 - s / 2.0, rect.center().y), egui::vec2(s, s));
                let er = fr.translate(egui::vec2(-(s + 4.0), 0.0));
                let e = win::place(ui, er, |ui| ui.add(Btn::icon_only("pencil").kind(Kind::Ghost).size(Size::Sm).tooltip(tr("입력칸으로 가져와 고치기"))));
                let d = win::place(ui, fr, |ui| ui.add(Btn::icon_only("x").kind(Kind::Ghost).size(Size::Sm).tooltip(tr("목록에서 지우기"))));
                crate::widgets::mark(&format!("quick-forget-{i}"), fr);
                if e.clicked() { edit = Some(q.clone()); } else if d.clicked() { forget = Some(q.clone()); } else if resp.clicked() { resend = Some(q.clone()); }
            }
        });
        if down {
            let prev = self.tb.quick_prev.take();
            self.core.lock().quick_take_down(prev);
        }
        if send {
            let text = self.tb.quick_text.clone();
            if self.quick_send(&text) {
                self.tb.quick_text.clear();
                ctx.memory_mut(|m| m.request_focus(input_id));
            }
        }
        if let Some(q) = resend { self.quick_send(&q); }
        if let Some(q) = edit { self.tb.quick_text = q; ctx.memory_mut(|m| m.request_focus(input_id)); }
        if let Some(q) = forget {
            let dir = self.core.lock().data_dir.clone();
            let list: Vec<String> = quick_recent(&dir).into_iter().filter(|x| *x != q).collect();
            quick_save(&dir, &list);
        }
        if add {
            let text = self.tb.quick_text.replace('\r', "").trim().to_string();
            if text.is_empty() {
                self.core.lock().notify(wp_core::i18n::tr("큐시트에 넣을 글을 쓰세요."), "warn");
            } else {
                let first = text.lines().next().unwrap_or("").trim().to_string();
                let title = if first.chars().count() > 20 { format!("{}…", first.chars().take(20).collect::<String>()) } else { first };
                let mut it = wp_core::core::new_item("text", &title);
                it["body"] = json!(text);
                let at = self.sel.map(|s| s + 1);
                let n = { let mut c = self.core.lock(); c.add_item(it, at); c.cue.as_ref().map(|q| q.items.len()).unwrap_or(0) };
                self.sel = Some(at.unwrap_or(n.saturating_sub(1)).min(n.saturating_sub(1)));
                self.edit = None;
                quick_remember(&quick_dir, &text);
                self.core.lock().notify(wp_core::i18n::tr("고른 순서 다음에 공지 순서로 넣었습니다."), "ok");
            }
        }
        self.tb.quick = open;
        self.tb.quick_was_open = open;
    }

    /// 즉석 자막 송출 (quicktext.js send): 공지와 같은 글자 슬라이드, 길면 여러 장. 보내면 최근 목록 맨 위로
    pub(crate) fn quick_send(&mut self, text: &str) -> bool {
        use wp_core::i18n::{tr, tr_args};
        let text = text.replace('\r', "").trim().to_string();
        let mut c = self.core.lock();
        if text.is_empty() {
            c.notify(tr("송출할 글을 쓰세요."), "warn");
            return false;
        }
        let opts = c.split_opts(None);
        let mut slides = wp_core::slides::build_text("", false, &wp_core::slides::text_chunks(&text, 1), &opts);
        if slides.is_empty() { return false; }
        wp_core::reflow::text_slides(c.settings.get(), "text", &mut slides); // 단어 바꾸기
        let n = slides.len();
        let d = Deck { passage: json!({ "title": "즉석 자막", "itemTitle": "즉석 자막", "versionName": "", "cueIndex": -1, "cueId": "", "itemType": "text" }), slides, index: 0 };
        // [내리기] 로 돌아갈 곳: 즉석 자막을 연달아 보내면 처음 것 앞의 화면을 그대로 둔다
        if !c.quick_is_live() {
            self.tb.quick_prev = c.pres.live.as_ref().filter(|l| l.visible).map(|l| l.deck.clone());
        }
        c.send_deck(d);
        quick_remember(&c.data_dir, &text);
        if n > 1 { c.notify(tr_args("즉석 자막을 송출했습니다 ({1}장 — F6 으로 넘김)", &[&n]), "ok"); } else { c.notify(tr("즉석 자막을 송출했습니다."), "ok"); }
        true
    }
    // ---------------- 무대 화면 ----------------
    // 창은 무대 화면 미리 보기와 주소만 (주인 결정 2026-11-28: 조작은 인스펙터 '무대' 탭 한 곳 — workspace_stage).
    // 처음 뜨는 자리는 본문 판 오른쪽 아래 (widgets_win::live_corner) — 뷰어의 '다음' 슬라이드 줄을 가리지 않게
    fn stage_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.stage;
        crate::widgets_win::window(ctx, "stage", wp_core::i18n::tr("무대 화면"), [360.0, 300.0]).live_corner(ctx).open(&mut open).show(ctx, |ui| {
            self.stage_window_body(ui);
        });
        self.tb.stage = open;
    }

    fn stage_window_body(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{self, pal, Type};
        use crate::widgets::{self, Btn, Size};
        use wp_core::i18n::tr;
        let p = pal();
        let (payload, port) = {
            let c = self.core.lock();
            (c.stage_payload(), c.port)
        };
        ui.spacing_mut().item_spacing.y = theme::sp::X6;
        // 시계 · 타이머가 움직이므로 창이 떠 있는 동안 1초마다
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));
        let r = stage_preview(ui, &payload);
        widgets::mark("stage-win-preview", r.rect);
        // ---- 주소
        let url = format!("http://127.0.0.1:{port}/outputs/stage");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            let b = ui.add(Btn::new(tr("주소 복사")).icon("copy").size(Size::Sm).tooltip(tr("무대 화면 주소 복사")));
            widgets::mark("stage-win-copy", b.rect);
            if b.clicked() {
                crate::widgets::copy_notice(ui.ctx(), url.clone(), tr("무대 화면 주소를 복사했습니다."));
            }
            let (g, _) = widgets::elide(ui, &url, Type::Small.font(), p.muted, ui.available_width());
            let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, p.muted);
            resp.on_hover_text(tr("다른 PC·태블릿 브라우저나 OBS 브라우저 소스에 이 주소를 넣으면 무대 화면이 나옵니다"));
        });
        // ---- 조작은 인스펙터 '무대' 탭에서
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            ui.add(egui::Label::new(theme::ty(tr("타이머 · 무대 메시지 · 고정 같은 조작은 인스펙터 '무대' 탭에서 합니다."), Type::Small, p.muted)).wrap());
            let b = ui.add(Btn::new(tr("무대 탭 열기")).size(Size::Sm).tooltip(tr("오른쪽 인스펙터의 '무대' 탭을 엽니다")));
            widgets::mark("stage-win-open-tab", b.rect);
            if b.clicked() {
                self.pro_open_stage_tab(ui.ctx());
            }
        });
    }

    /// 오른쪽 인스펙터를 펴고 '무대' 탭을 고른다 (무대 화면 창 · 시험)
    pub(crate) fn pro_open_stage_tab(&mut self, ctx: &egui::Context) {
        if !self.pro_inspector_visible() {
            self.pro_toggle_inspector();
        }
        self.workspace.state.reveal(wp_core::workspace::Pane::Stage);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("pro-ins-tab"), crate::prolayout_ui::InsTab::Stage));
    }

    pub(crate) fn workspace_stage(&mut self, ui: &mut egui::Ui) {
        // 인스펙터 '무대' 탭 · 무대 화면 창이 같이 쓴다. 양식은 '글자' 탭과 같게: 구획 머리(group_head) + 이름표 열(tpl_controls::row, 78)
        let (timer, port, presets, shown_msg, pin_now) = {
            let c = self.core.lock();
            (c.b.stage.timer_json(), c.port, c.settings.get()["stagePresets"].as_array().cloned().unwrap_or_default(), c.b.stage.message.clone(), c.b.stage.pin.clone())
        };
        use crate::theme::{self, pal, Type};
        use crate::tpl_controls::row;
        use crate::widgets::{self, Btn, Kind, Size};
        use wp_core::i18n::tr;
        let p = pal();
        let rem = timer["remaining"].as_i64().unwrap_or(0);
        let running = timer["running"] == true;
        if running {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)); // 남은 시간이 보이는 동안만
        }
        let set = timer["duration"].as_i64().unwrap_or(0) > 0;
        ui.spacing_mut().item_spacing.y = theme::sp::X6;
        // ---- 남은 시간 (크게, 자릿수 폭 고정): 넘기면 빨강, 1분 안쪽이면 주황
        ui.horizontal(|ui| {
            let col = if !set { p.muted } else if rem < 0 { p.live } else if rem < 60_000 { p.warn } else { p.text };
            let g = widgets::Tnum::new(ui, &timer_text(rem), theme::font(36.0, theme::Weight::Bold), col);
            let (r, _) = ui.allocate_exact_size(g.size + Vec2::new(4.0, 0.0), Sense::hover());
            widgets::mark("stage-timer-big", r);
            g.paint(ui, r.left_center(), Align2::LEFT_CENTER, col);
            ui.add_space(theme::sp::X8);
            ui.vertical(|ui| {
                ui.add_space(theme::sp::X8);
                let st = if running { tr("진행 중") } else if set { tr("멈춤") } else { tr("타이머 꺼짐") };
                widgets::status_dot(ui, if running { p.text2 } else if set { p.warn } else { p.muted2 }, &st);
                ui.add(egui::Label::new(theme::ty(tr("무대 화면에만 보입니다 (회중에게는 안 보임)"), Type::Small, p.muted)).wrap());
            });
        });
        // ---- 타이머
        widgets::group_head(ui, &tr("타이머"));
        row(ui, "빠른 시작", "누르면 그 시간으로 바로 시작", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(theme::sp::X4, theme::sp::X4);
                for m in STAGE_QUICK_MIN {
                    if ui.add(Btn::new(wp_core::i18n::tr_args("{1}분", &[&m])).size(Size::Sm).tooltip(wp_core::i18n::tr_args("{1}분 타이머를 바로 시작", &[&m]))).clicked() {
                        self.tb.timer_min = m.to_string();
                        self.tb.note = err(self.core.lock().stage_timer("start", m as f64));
                    }
                }
            });
        });
        row(ui, "길이", "", |ui| {
            let mut m: f64 = self.tb.timer_min.parse().unwrap_or(30.0);
            // 입력칸 모양 (단추처럼 보이지 않게)
            let dv = ui.add_sized([64.0, theme::ctl(theme::Ctl::Sm)], egui::DragValue::new(&mut m).range(1.0..=180.0).speed(0.5).max_decimals(0).suffix(tr("분"))).on_hover_text(tr("직접 정하기 (1~180분)"));
            if dv.changed() {
                self.tb.timer_min = format!("{m}");
            }
            if ui.add(Btn::new(tr("시작")).icon("play").size(Size::Sm).kind(Kind::Primary)).clicked() {
                self.tb.note = err(self.core.lock().stage_timer("start", m));
            }
        });
        // 몇 시까지: 예배 시작 · 설교 끝 시각에 맞춰 (예: 11:00 → 지금부터 그 시각까지)
        row(ui, "몇 시까지", "", |ui| {
            // 타이머가 켜져 있으면 칸에 실제로 끝나는 시각을 보인다 (리모컨 · /api/trigger/timer · 분 단추로 켠 것도) — 고쳐 쓰는 중이면 그대로
            let end_hm = {
                let t = self.core.lock().b.stage.timer.clone();
                let end = if t.running { Some(t.end_at) } else if t.remaining > 0 { Some(wp_core::util::now_ms() + t.remaining) } else { None };
                end.map(|e| {
                    let m = ((e + wp_core::localtime::local_offset_ms()).div_euclid(60_000)).rem_euclid(1440);
                    format!("{}:{:02}", m / 60, m % 60)
                })
            };
            let focus_id = egui::Id::new("stage-timer-at-edit");
            let editing = ui.memory(|m| m.has_focus(focus_id));
            if let Some(hm) = &end_hm {
                if !editing && self.tb.timer_at_shown.as_deref() != Some(hm.as_str()) {
                    // 켠 시각이 바뀌었을 때만 칸을 채운다 (사용자가 적어 둔 글을 매 프레임 덮지 않게)
                    self.tb.timer_at = hm.clone();
                    self.tb.timer_at_shown = Some(hm.clone());
                }
            } else {
                self.tb.timer_at_shown = None;
            }
            let r = ui.add_sized([64.0, theme::ctl(theme::Ctl::Sm)], egui::TextEdit::singleline(&mut self.tb.timer_at).id(focus_id).hint_text("11:00"));
            crate::widgets::mark("stage-timer-at", r.rect);
            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let empty = self.tb.timer_at.trim().is_empty();
            let b = ui.add(Btn::new(tr("시작")).icon("clock").size(Size::Sm).enabled(!empty).tooltip(if empty { tr("시각을 먼저 적으세요 (예: 11:00 · 오후 2시)") } else { tr("지금부터 그 시각까지 남은 시간으로 시작") }));
            crate::widgets::mark("stage-timer-at-go", b.rect);
            if (b.clicked() || go) && !empty {
                let at = self.tb.timer_at.clone();
                self.tb.note = err(self.core.lock().stage_timer_until(&at));
            }
        });
        row(ui, "조절", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(theme::sp::X4, theme::sp::X4);
                let why = tr("타이머를 먼저 시작하세요");
                if running {
                    if ui.add(Btn::icon_only("pause").size(Size::Sm).tooltip(tr("일시정지 — 잠시 멈춥니다"))).clicked() {
                        let _ = self.core.lock().stage_timer("pause", 0.0);
                    }
                } else if ui.add(Btn::icon_only("play").size(Size::Sm).enabled(set).tooltip(if set { tr("계속 — 멈춘 곳부터 다시") } else { why.clone() })).clicked() {
                    let _ = self.core.lock().stage_timer("resume", 0.0);
                }
                if ui.add(Btn::new(tr("−1분")).size(Size::Sm).enabled(set).tooltip(if set { tr("1분 줄이기") } else { why.clone() })).clicked() {
                    let _ = self.core.lock().stage_timer("add", -1.0);
                }
                if ui.add(Btn::new(tr("+1분")).size(Size::Sm).enabled(set).tooltip(if set { tr("1분 늘리기") } else { why.clone() })).clicked() {
                    let _ = self.core.lock().stage_timer("add", 1.0);
                }
                if ui.add(Btn::new(tr("초기화")).icon("rotate-ccw").size(Size::Sm).enabled(set).tooltip(if set { tr("타이머를 끕니다 (무대 화면에서 사라짐)") } else { why })).clicked() {
                    let _ = self.core.lock().stage_timer("reset", 0.0);
                }
            });
        });
        if !self.tb.note.is_empty() {
            crate::widgets_win::status(ui, crate::widgets_win::Tone::Error, &wp_core::i18n::tr_dyn(&self.tb.note));
        }
        // ---- 무대 메시지 (설교자에게만)
        widgets::group_head(ui, &tr("무대 메시지"));
        if !shown_msg.trim().is_empty() {
            // 지금 무대에 떠 있는 메시지 (리모컨 · 외부 단추로 띄운 것도)
            ui.horizontal(|ui| {
                widgets::status_dot(ui, p.text2, &tr("지금 떠 있음"));
                let (g, cut) = widgets::elide(ui, &shown_msg, Type::Small.font(), p.text, ui.available_width());
                let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, p.text);
                if cut {
                    resp.on_hover_text(shown_msg.clone());
                }
            });
        }
        let mr = ui.add(egui::TextEdit::singleline(&mut self.tb.stage_msg).desired_width(f32::INFINITY).hint_text(tr("무대 메시지 (설교자에게만)")));
        let go = mr.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)); // 글칸에서 Enter = 보내기
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            let empty = self.tb.stage_msg.trim().is_empty();
            if (ui.add(Btn::new(tr("보내기")).size(Size::Sm).kind(Kind::Primary).enabled(!empty).tooltip(if empty { tr("보낼 글을 먼저 쓰세요") } else { tr("무대 화면에 띄웁니다 (Enter)") })).clicked() || go) && !empty {
                self.core.lock().stage_message(&self.tb.stage_msg.clone());
            }
            let has = !shown_msg.trim().is_empty();
            if ui.add(Btn::new(tr("메시지 내리기")).size(Size::Sm).enabled(has).tooltip(if has { tr("무대 화면의 메시지를 없앱니다") } else { tr("지금 떠 있는 메시지가 없습니다") })).clicked() {
                self.tb.stage_msg.clear();
                self.core.lock().stage_message("");
            }
        });
        // ---- 고정 (지금 슬라이드 대신 계속 보이기)
        widgets::group_head(ui, &tr("고정 (지금 슬라이드 대신 계속 보이기)"));
        // 지금 고정한 것 (리모컨 · 외부 단추로 고정한 것도) — 없으면 아무것도 그리지 않음
        if let Some(pin) = &pin_now {
            let what = if pin["mode"] == "order" { tr("순서표") } else { pin["name"].as_str().filter(|x| !x.is_empty()).or(pin["text"].as_str()).unwrap_or("").replace('\n', " / ") };
            ui.horizontal(|ui| {
                widgets::status_dot(ui, p.text2, &tr("지금 고정"));
                let (g, cut) = widgets::elide(ui, &what, Type::Small.font(), p.text, ui.available_width());
                let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, p.text);
                if cut {
                    resp.on_hover_text(what.clone());
                }
            });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            if ui.add(Btn::new(tr("순서표")).size(Size::Sm).tooltip(tr("큐시트 순서표를 무대 화면에 고정"))).clicked() {
                let _ = self.core.lock().stage_pin_set(Some(&json!({ "mode": "order", "name": "순서표" })));
            }
            let pinned = pin_now.is_some();
            if ui.add(Btn::new(tr("풀기")).size(Size::Sm).enabled(pinned).tooltip(if pinned { tr("고정을 풀고 지금 슬라이드를 보입니다") } else { tr("고정한 것이 없습니다") })).clicked() {
                let _ = self.core.lock().stage_pin_set(None);
            }
        });
        ui.add(egui::TextEdit::multiline(&mut self.tb.pin_text).desired_rows(2).desired_width(f32::INFINITY).hint_text(tr("고정할 글")));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            if ui.add(Btn::new(tr("글 고정")).size(Size::Sm)).clicked() {
                let _ = self.core.lock().stage_pin_set(Some(&json!({ "mode": "text", "text": self.tb.pin_text, "name": "" })));
            }
            if ui.add(Btn::new(tr("프리셋으로 저장")).size(Size::Sm)).clicked() {
                let name: String = self.tb.pin_text.chars().take(16).collect();
                self.tb.note = err(self.core.lock().save_stage_preset(&json!({ "mode": "text", "name": name, "text": self.tb.pin_text })));
            }
        });
        let pdel = egui::Id::unique("stage-preset-del");
        let ptarget = egui::Id::unique("stage-preset-del-target");
        if !presets.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(theme::sp::X4, theme::sp::X4);
                for sp in &presets {
                    let pid = sp["id"].as_str().unwrap_or("").to_string();
                    let r = ui.add(Btn::new(sp["name"].as_str().unwrap_or("")).size(Size::Sm).tooltip(tr("누르면 무대 화면에 이 글을 고정")));
                    if r.clicked() {
                        let _ = self.core.lock().stage_pin_set(Some(sp));
                    }
                    // [트랙 A] deleteStagePreset: 마우스를 올리면 ×, 누르면 줄 안 확인
                    let del = widgets::hover_ops_float(ui, egui::Id::unique(("stage-preset", &pid)), r.rect, &[widgets::HoverOp::new("del", "x", tr("이 프리셋 지우기")).danger()]) == Some("del");
                    if del || r.secondary_clicked() {
                        ui.data_mut(|d| d.insert_temp(ptarget, (pid.clone(), sp["name"].as_str().unwrap_or("").to_string())));
                        widgets::confirm_arm(ui, pdel, true);
                    }
                }
            });
        }
        if widgets::confirm_armed(ui, pdel) {
            let (pid, name) = ui.data(|d| d.get_temp::<(String, String)>(ptarget)).unwrap_or_default();
            if widgets::confirm_row(ui, pdel, &wp_core::i18n::tr_args("'{1}' 프리셋을 지웁니다.", &[&name])) {
                self.core.lock().delete_stage_preset(&pid);
            }
        }
        // ---- 무대 화면 (창 · 주소)
        widgets::group_head(ui, &tr("무대 화면"));
        let url = format!("http://127.0.0.1:{port}/outputs/stage");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::sp::X4;
            let running = self.tb.stage_child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            if ui.add(Btn::new(if running { wp_core::i18n::tr_s("무대 화면 창 닫기") } else { wp_core::i18n::tr_s("무대 화면 창 열기") }).icon("monitor").size(Size::Sm)).clicked() {
                if let Some(mut ch) = self.tb.stage_child.take() {
                    let _ = ch.kill();
                }
                if !running {
                    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("wp-output.exe"))).unwrap_or_default();
                    let windowed = self.out.monitors.len() < 3;
                    let mut cmd = Command::new(exe);
                    cmd.args(["--url", &format!("http://127.0.0.1:{port}/outputs/stage?window=1")]);
                    if windowed {
                        cmd.arg("--windowed");
                    } else {
                        cmd.args(["--monitor", "2"]);
                    }
                    self.tb.stage_child = cmd.spawn().ok();
                    if let Some(c) = &self.tb.stage_child {
                        crate::outwin::bind_to_app(c);
                    }
                }
            }
            if ui.add(Btn::new(tr("주소 복사")).icon("copy").size(Size::Sm).tooltip(tr("무대 화면 주소 복사"))).clicked() {
                crate::widgets::copy_notice(ui.ctx(), url.clone(), tr("무대 화면 주소를 복사했습니다."));
            }
        });
        let (g, _) = widgets::elide(ui, &url, Type::Small.font(), p.muted, ui.available_width());
        let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, p.muted);
        resp.on_hover_text(tr("다른 PC·태블릿 브라우저나 OBS 브라우저 소스에 이 주소를 넣으면 무대 화면이 나옵니다"));
    }

    // ---------------- 매크로 ----------------
    fn macros_window(&mut self, ctx: &egui::Context) {
        let mut open = self.tb.macros;
        crate::widgets_win::window(ctx, "macros", wp_core::i18n::tr("매크로 (Alt+1~9)"), [420.0, 320.0]).live(ctx).open(&mut open).show(ctx, |ui| {
            let list = self.core.lock().settings.get()["macros"].as_array().cloned().unwrap_or_default();
            for (i, m) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    let id = m["id"].as_str().unwrap_or("").to_string();
                    if ui.button(format!("{} {}", if i < 9 { format!("Alt+{}", i + 1) } else { String::new() }, m["name"].as_str().unwrap_or(""))).clicked() {
                        let mut c = self.core.lock();
                        if let Err(e) = c.run_macro(&id) { c.notify(e.to_string(), "warn"); }
                    }
                    ui.label(RichText::new(actions_ko(&wp_core::overlays::macro_actions(m), m["music"].as_str().is_some_and(|x| !x.is_empty()))).small().color(crate::theme::pal().muted));
                    let q = wp_core::i18n::tr_args("'{1}' 매크로를 지웁니다.", &[&(m["name"].as_str().unwrap_or(""))]);
                    if crate::widgets::confirm_delete(ui, egui::Id::unique(("macro-del", &id)), &wp_core::i18n::tr("지우기"), &q) { self.core.lock().delete_macro(&id); }
                });
            }
            crate::widgets::group_head(ui, &wp_core::i18n::tr("새 매크로: 지금 상태를 담기"));
            crate::widgets::form_row(ui, &wp_core::i18n::tr("이름"), |ui| ui.text_edit_singleline(&mut self.tb.macro_name));
            crate::widgets::form_row(ui, &wp_core::i18n::tr("무대 메시지"), |ui| ui.text_edit_singleline(&mut self.tb.macro_msg));
            if crate::widgets::form_row(ui, "", |ui| ui.add(crate::widgets::Btn::new(wp_core::i18n::tr("저장")).kind(crate::widgets::Kind::Primary).tooltip(wp_core::i18n::tr("저장 (로고·배경·오버레이 상태 + 무대 메시지)")))).clicked() {
                let mut c = self.core.lock();
                // Electron 매크로는 순서의 '송출할 때 자동으로' 와 같은 칸: logo on|off · bg hide|show · ovOn(하나) · ovOff('*') · stageMsg
                let on: Vec<String> = c.overlays().into_iter().filter(|o| o["on"] == true).filter_map(|o| o["id"].as_str().map(String::from)).collect();
                let mut a = json!({ "logo": if c.layers.logo { "on" } else { "off" }, "bg": if c.layers.hide_bg { "hide" } else { "show" } });
                match on.first() {
                    Some(id) => a["ovOn"] = json!(id),
                    None => a["ovOff"] = json!("*"),
                }
                if !self.tb.macro_msg.trim().is_empty() {
                    a["stageMsg"] = json!(self.tb.macro_msg.trim());
                }
                let m = json!({ "name": self.tb.macro_name, "actions": a });
                self.tb.note = err(c.save_macro(&m));
            }
            // 예약 실행: 요일·시각에 매크로 (시스템 시간대)
            crate::widgets::group_head(ui, &wp_core::i18n::tr("예약 실행 (요일·시각이 되면 매크로)"));
            let sched = self.core.lock().settings.get()["schedule"].as_array().cloned().unwrap_or_default();
            for s in &sched {
                let mut e = s.clone();
                let mut changed = false;
                let mut del = false;
                ui.horizontal_wrapped(|ui| {
                    let mut on = e["enabled"].as_bool().unwrap_or(true);
                    if ui.checkbox(&mut on, "").changed() { e["enabled"] = json!(on); changed = true; }
                    let days: Vec<u64> = e["days"].as_array().into_iter().flatten().filter_map(|d| d.as_u64()).collect();
                    for (k, nm) in wp_core::schedule::DAY_NAMES.iter().enumerate() {
                        let has = days.contains(&(k as u64));
                        if ui.selectable_label(has, *nm).clicked() {
                            let mut d2 = days.clone();
                            if has { d2.retain(|x| *x != k as u64) } else { d2.push(k as u64) }
                            e["days"] = json!(d2);
                            changed = true;
                        }
                    }
                    let mut t = e["time"].as_str().unwrap_or("").to_string();
                    let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(52.0));
                    if r.changed() { e["time"] = json!(t); }
                    if r.lost_focus() { changed = true; }
                    let cur = e["macroId"].as_str().unwrap_or("").to_string();
                    let name = list.iter().find(|m| m["id"] == cur.as_str()).and_then(|m| m["name"].as_str()).unwrap_or("(매크로 고르기)").to_string();
                    egui::ComboBox::from_id_salt(format!("sc-{}", e["id"])).selected_text(name).show_ui(ui, |ui| {
                        for m in &list {
                            if ui.selectable_label(m["id"] == cur.as_str(), m["name"].as_str().unwrap_or("")).clicked() { e["macroId"] = m["id"].clone(); changed = true; }
                        }
                    });
                    if crate::widgets::confirm_delete(ui, egui::Id::unique(("sched-del", e["id"].as_str().unwrap_or(""))), &wp_core::i18n::tr("지우기"), &wp_core::i18n::tr("이 예약을 지웁니다.")) { del = true; }
                });
                let id = e["id"].as_str().unwrap_or("").to_string();
                if del { self.core.lock().delete_schedule(&id); }
                else if changed { self.tb.note = err(self.core.lock().save_schedule(&e)); }
            }
            if ui.button(wp_core::i18n::tr("예약 더하기")).clicked() {
                let first = list.first().map(|m| m["id"].clone()).unwrap_or(json!(""));
                self.tb.note = err(self.core.lock().save_schedule(&json!({ "days": [0], "time": "10:55", "macroId": first, "enabled": true })));
            }
        });
        self.tb.macros = open;
    }

    // ---------------- 큐시트 관리 ----------------
    fn cues_window(&mut self, ctx: &egui::Context) {
        // 큐시트 관리 창 (cuemgr_ui.rs — Electron cuemanager.js)
        let mut open = self.tb.cues;
        self.cuemgr_window(ctx, &mut open);
        self.tb.cues = open;
    }
}

/// (요일 0=일, "HH:MM", 날짜 키) — 시스템 시간대
fn chrono_now() -> (u32, String, String) {
    wp_core::localtime::local_now()
}

#[cfg(test)]
mod tests {
    #[test]
    fn now_shape() {
        let (wd, hm, _) = super::chrono_now();
        assert!(wd < 7 && hm.len() == 5);
    }
}

impl App {
    /// LIVE 영상 조작 줄 (영상 슬라이드를 송출 중일 때만): 재생·멈춤 · 처음부터 · ±10초 · 소리 크기 · 반복
    pub(crate) fn video_bar(&mut self, ui: &mut egui::Ui) {
        // 음악 재생 줄 · 트랙 B 알림 (위 도구 줄이 메뉴로 바뀌어 여기에)
        self.music_bar(ui);
        if !self.tb.note.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(wp_core::i18n::tr_dyn(&self.tb.note)).small().color(crate::theme::pal().warn));
                if ui.small_button(wp_core::i18n::tr("닫기")).clicked() { self.tb.note.clear(); }
            });
        }
        let v = self.core.lock().b.video.clone();
        let Some(v) = v else { return };
        let mut act: Option<(&str, f64)> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(wp_core::i18n::tr("영상")).strong().color(crate::theme::type_ink("camera")));
            if ui.button(if v.playing { wp_core::i18n::tr_s("멈춤") } else { wp_core::i18n::tr_s("재생") }).clicked() { act = Some((if v.playing { "pause" } else { "play" }, 0.0)); }
            if ui.button(wp_core::i18n::tr("처음부터")).clicked() { act = Some(("restart", 0.0)); }
            if ui.button(wp_core::i18n::tr("정지")).clicked() { act = Some(("stop", 0.0)); }
            if ui.button(wp_core::i18n::tr("페이드아웃")).clicked() { act = Some(("fadeout", 3000.0)); }
            let pos = v.position();
            if ui.button(wp_core::i18n::tr("−10초")).clicked() { act = Some(("seek", (pos - 10.0).max(0.0))); }
            if ui.button(wp_core::i18n::tr("+10초")).clicked() { act = Some(("seek", pos + 10.0)); }
            let p = pos.max(0.0) as i64;
            ui.label(RichText::new(format!("{:02}:{:02}{}", p / 60, p % 60, if v.ended { wp_core::i18n::tr_s(" (끝)") } else { "" })).monospace());
            ui.separator();
            let mut vol = v.volume.unwrap_or(1.0) as f32;
            if ui.add(egui::Slider::new(&mut vol, 0.0..=1.0).text(wp_core::i18n::tr("소리"))).changed() { act = Some(("volume", vol as f64)); }
            let mut lp = v.looped.unwrap_or(false);
            if ui.checkbox(&mut lp, wp_core::i18n::tr("반복")).changed() { act = Some(("loop", if lp { 1.0 } else { 0.0 })); }
        });
        let url = self.core.lock().pres.live.as_ref().and_then(|l| l.deck.slides.get(l.deck.index)).and_then(|s| s["image"].as_str()).unwrap_or("").to_owned();
        let reported = self.core.lock().video_duration(&url);
        if let Some(dur) = crate::media_ui::video_duration(ui.ctx(), &url, reported) {
            let mut pos = if v.looped == Some(true) { v.position() % dur } else { v.position().min(dur) };
            if ui.add(egui::Slider::new(&mut pos, 0.0..=dur).text(wp_core::i18n::tr("재생 위치"))).changed() { act = Some(("seek", pos)); }
            ui.label(wp_core::i18n::tr_args("전체 {1}초 · 남은 {2}초", &[&format!("{dur:.0}"), &format!("{:.0}", (dur-pos).max(0.0))]));
        } else { ui.label(wp_core::i18n::tr("영상 길이 확인 불가")); }
        if let Some((a, x)) = act {
            let mut c = self.core.lock();
            if let Err(e) = c.video_control(a, x) { c.notify(e.to_string(), "warn"); }
        }
        if let Some((at, ms)) = v.fade {
            if wp_core::util::now_ms() as f64 >= at as f64 + ms { let _ = self.core.lock().video_control("stop", 0.0); }
        }
        if v.playing { ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)); }
    }
}

impl App {
    /// 큐시트 순서 끌어서 옮기기: 끌기 시작하면 번호를 싣고, 놓은 줄 자리로 (실행 취소 됨)
    pub(crate) fn cue_row_dnd(&mut self, ui: &egui::Ui, r: &egui::Response, i: usize) {
        if r.drag_started() || r.dragged() {
            r.dnd_set_drag_payload(i);
        }
        if r.dragged() {
            // 끌리는 줄: 제자리는 흐리게, 손 옆에 작은 이름표 (그림자 없이 1px 테두리)
            let p = crate::theme::pal();
            ui.painter().rect_filled(r.rect, 0.0, crate::theme::alpha(p.panel, 0.55));
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let title = self.core.lock().cue.as_ref().and_then(|c| c.items.get(i)).map(|it| it["title"].as_str().unwrap_or("").to_string()).unwrap_or_default();
                let text = format!("{}  {title}", i + 1);
                let (g, _) = crate::widgets::elide(ui, &text, crate::theme::Type::Body.font(), p.text, 260.0);
                let rect = egui::Rect::from_min_size(pos + egui::vec2(14.0, -(crate::theme::ROW_H / 2.0)), g.size() + egui::vec2(20.0, crate::theme::ROW_H - g.size().y));
                let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("cue-drag-ghost")));
                fg.rect(rect, crate::theme::cr(crate::theme::Rad::Md), p.raised, egui::Stroke::new(crate::theme::LINE, p.line2), egui::StrokeKind::Inside);
                fg.galley(egui::pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, p.text);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        if let Some(from) = r.dnd_hover_payload::<usize>() {
            if *from != i {
                // 끼움 선: 밝은 무채색 2px + 왼쪽 끝 동그라미 (놓을 자리)
                let p = crate::theme::pal();
                let y = if *from < i { r.rect.bottom() } else { r.rect.top() };
                ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(crate::theme::LINE_EMPH, p.focus));
                ui.painter().circle(egui::pos2(r.rect.left() + 5.0, y), 3.5, p.panel, egui::Stroke::new(crate::theme::LINE_EMPH, p.focus));
            }
        }
        if let Some(from) = r.dnd_release_payload::<usize>() {
            if *from != i {
                self.core.lock().move_item_to(*from, i);
                self.sel = Some(i);
                self.edit = None;
            }
        }
    }
}

/// 무대 타이머 빠른 단추 (분). 휴리스틱 평가 16번 · Electron stagepanel.js PRESETS 와 비슷하게
const STAGE_QUICK_MIN: [u32; 4] = [5, 10, 15, 30];

/// 회중 메시지 표시 시간 고르기 (초, 0 = 숨길 때까지 계속)
const MSG_SECS: [i64; 5] = [0, 10, 30, 60, 300];

/// 남은 시간 글 (밀리초 → "MM:SS", 넘으면 앞에 −). 1시간이 넘으면 "H:MM:SS"
fn timer_text(ms: i64) -> String {
    let s = ms.abs() / 1000;
    let sign = if ms < 0 { "−" } else { "" };
    if s >= 3600 { format!("{sign}{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{sign}{:02}:{:02}", s / 60, s % 60) }
}

/// 무대 화면 미리 보기 (웹 /outputs/stage 의 배치를 줄여 그린 근사 — 검은 바탕 · 위 제목 · 메시지 띠 · 지금 슬라이드 · 다음 · 타이머).
/// 실제 무대 화면은 웹이 그린다. 빨강 테두리 = 송출 중인 슬라이드, 고정이면 회색 테두리
fn stage_preview(ui: &mut egui::Ui, st: &Value) -> egui::Response {
    use crate::theme::{self, font, pal, Weight};
    use egui::{pos2, vec2, Color32, Rect, Stroke, StrokeKind};
    use wp_core::i18n::tr;
    let p = pal();
    let w = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), Sense::hover());
    let pt = ui.painter_at(rect);
    let h = rect.height();
    let white = Color32::from_gray(240);
    let dim = Color32::from_gray(150);
    let faint = Color32::from_gray(60);
    pt.rect_filled(rect, theme::cr(theme::Rad::Sm), Color32::BLACK);
    let inner = rect.shrink2(vec2(w * 0.025, h * 0.03));
    let has_live = st["hasLive"] == true;
    let pin = st["pin"].is_object();
    // ---- 위 줄: 제목 · n/m · 시계
    let fs_top = (h * 0.06).max(9.0);
    let now = wp_core::util::now_ms() + wp_core::localtime::local_offset_ms();
    let secs = now.div_euclid(1000).rem_euclid(86_400);
    let clock = format!("{:02}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60);
    let cg = pt.layout_no_wrap(clock, font(fs_top * 1.2, Weight::Bold), white);
    let top_h = cg.size().y;
    let cw = cg.size().x;
    pt.galley(pos2(inner.right() - cw, inner.top()), cg, white);
    let count = if has_live { format!("{} / {}", st["index"].as_i64().unwrap_or(0) + 1, st["count"].as_i64().unwrap_or(0)) } else { String::new() };
    let ng = pt.layout_no_wrap(count, font(fs_top, Weight::Regular), dim);
    let nx = inner.right() - cw - w * 0.02 - ng.size().x;
    pt.galley(pos2(nx, inner.top() + (top_h - ng.size().y) / 2.0), ng, dim);
    let title = st["title"].as_str().unwrap_or("").to_string();
    let (tg, _) = crate::widgets::elide(ui, &title, font(fs_top, Weight::Bold), white, (nx - inner.left() - w * 0.02).max(10.0));
    pt.galley(pos2(inner.left(), inner.top() + (top_h - tg.size().y) / 2.0), tg, white);
    let mut y = inner.top() + top_h + h * 0.02;
    // ---- 무대 메시지 띠
    let msg = st["message"].as_str().unwrap_or("").trim().replace('\n', " ");
    if !msg.is_empty() {
        let mh = h * 0.1;
        let band = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), mh));
        pt.rect_filled(band, theme::cr(theme::Rad::Sm), p.warn);
        let (g, _) = crate::widgets::elide(ui, &msg, font(mh * 0.55, Weight::Bold), Color32::BLACK, band.width() - 8.0);
        pt.galley(band.center() - g.size() / 2.0, g, Color32::BLACK);
        y = band.bottom() + h * 0.02;
    }
    // ---- 아래 줄: 순서 메모 · 타이머 (켜져 있을 때만)
    let t = &st["timer"];
    let tset = t["running"] == true || t["duration"].as_i64().unwrap_or(0) > 0;
    let bot_h = h * 0.13;
    let bot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - bot_h), inner.max);
    if tset {
        let rem = t["remaining"].as_i64().unwrap_or(0);
        let col = if rem < 0 { p.live } else if rem < 5 * 60_000 { p.warn } else { white };
        let txt = timer_text(rem) + if t["running"] == true { "" } else { " ||" };
        let g = pt.layout_no_wrap(txt, font(bot_h * 0.75, Weight::Bold), col);
        pt.galley(pos2(bot.right() - g.size().x, bot.center().y - g.size().y / 2.0), g, col);
    }
    let note = st["note"].as_str().unwrap_or("").trim().to_string();
    if !note.is_empty() {
        let (g, _) = crate::widgets::elide(ui, &note, font(bot_h * 0.4, Weight::Regular), dim, bot.width() * 0.6);
        pt.galley(pos2(bot.left(), bot.center().y - g.size().y / 2.0), g, dim);
    }
    // ---- 다음 칸 (고정 중이면 '지금 화면')
    let next_h = h * 0.17;
    let next = Rect::from_min_max(pos2(inner.left(), bot.top() - h * 0.02 - next_h), pos2(inner.right(), bot.top() - h * 0.02));
    pt.rect_stroke(next, theme::cr(theme::Rad::Sm), Stroke::new(1.0, faint), StrokeKind::Inside);
    let none = tr("송출 중인 화면 없음").to_string();
    let cur_txt = if has_live { wp_core::remote::slide_text(&st["slide"]) } else { none.clone() };
    let (label, next_txt) = if pin {
        (tr("지금 화면").to_string(), cur_txt.clone())
    } else {
        let n = if st["nextSlide"].is_object() {
            wp_core::remote::slide_text(&st["nextSlide"])
        } else if has_live {
            tr("(이 순서의 마지막 슬라이드)").to_string()
        } else {
            String::new()
        };
        (tr("다음").to_string(), n)
    };
    let lg = pt.layout_no_wrap(label, font((next_h * 0.24).max(7.0), Weight::Regular), Color32::from_gray(110));
    let lh = lg.size().y;
    pt.galley(next.min + vec2(6.0, 3.0), lg, Color32::from_gray(110));
    let next_txt = next_txt.split_whitespace().collect::<Vec<_>>().join(" ");
    let (g, _) = crate::widgets::elide(ui, &next_txt, font((next_h * 0.32).max(8.0), Weight::Regular), dim, next.width() - 12.0);
    pt.galley(pos2(next.left() + 6.0, next.top() + 4.0 + lh), g, dim);
    // ---- 지금 슬라이드 (크게): 빨강 테두리 = 송출 중, 고정 = 회색
    let cur = Rect::from_min_max(pos2(inner.left(), y), pos2(inner.right(), next.top() - h * 0.02));
    let hidden = has_live && st["visible"] != true && !pin;
    let border = if pin { Color32::from_gray(120) } else if has_live { p.live } else { faint };
    pt.rect_stroke(cur, theme::cr(theme::Rad::Sm), Stroke::new(1.5, if hidden { theme::alpha(border, 0.5) } else { border }), StrokeKind::Inside);
    let body = if pin {
        let pj = &st["pin"];
        if pj["mode"] == "order" {
            let items = pj["items"].as_array().cloned().unwrap_or_default();
            let at = pj["current"].as_i64().unwrap_or(-1);
            if items.is_empty() {
                tr("열린 큐시트가 없습니다").to_string()
            } else {
                items.iter().enumerate().map(|(i, it)| format!("{}{}. {}", if i as i64 == at { "> " } else { "" }, i + 1, it["title"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
            }
        } else {
            pj["text"].as_str().unwrap_or("").to_string()
        }
    } else {
        cur_txt
    };
    let area = cur.shrink2(vec2(w * 0.03, h * 0.05));
    let col = if hidden { dim } else { white };
    let mut fs = (h * 0.1).max(8.0);
    let galley = loop {
        let g = ui.painter().layout(body.clone(), font(fs, Weight::SemiBold), col, area.width());
        if g.size().y <= area.height() || fs <= 6.0 {
            break g;
        }
        fs -= 0.5;
    };
    let gpos = if pin { area.left_top() } else { area.center() - galley.size() / 2.0 };
    pt.with_clip_rect(area).galley(gpos, galley, col);
    if has_live || pin {
        let badge = if pin { tr("고정") } else if hidden { tr("숨김 중") } else { tr("LIVE") };
        let bg = pt.layout_no_wrap(badge.to_string(), font((h * 0.045).max(7.0), Weight::Bold), white);
        let br = Rect::from_min_size(pos2(cur.right() - bg.size().x - 10.0, cur.top() + 4.0), bg.size() + vec2(6.0, 2.0));
        pt.rect_filled(br, theme::cr(theme::Rad::Sm), if pin { Color32::from_gray(90) } else { theme::alpha(p.live, if hidden { 0.5 } else { 1.0 }) });
        pt.galley(br.min + vec2(3.0, 1.0), bg, white);
    }
    resp.on_hover_text(tr("무대 화면에 보이는 모습 (근사 — 실제 무대 화면은 웹이 그립니다)"))
}

/// 회중 메시지 보내기 전 모습: 예배당 화면(16:9) 아래에 띠. 실제 출력은 웹이 그리므로 자리·글 확인용 근사.
fn message_preview(ui: &mut egui::Ui, text: &str) -> egui::Response {
    use crate::theme::{alpha, pal, font, Weight};
    let p = pal();
    let w = ui.available_width().min(260.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, w * 9.0 / 16.0), egui::Sense::hover());
    let pt = ui.painter();
    pt.rect_filled(rect, crate::theme::cr(crate::theme::Rad::Sm), p.sunken);
    pt.rect_stroke(rect, crate::theme::cr(crate::theme::Rad::Sm), egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    pt.text(rect.center() - egui::vec2(0.0, rect.height() * 0.12), egui::Align2::CENTER_CENTER, wp_core::i18n::tr("(지금 슬라이드는 그대로)"), font(11.0, Weight::Regular), p.muted2);
    if text.trim().is_empty() {
        return resp.on_hover_text(wp_core::i18n::tr("글을 쓰면 여기에 보일 모습이 나옵니다"));
    }
    let band = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - rect.height() * 0.2), rect.max);
    pt.rect_filled(band, egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, alpha(p.live, 0.85));
    let g = pt.layout(text.replace('\n', " "), font(12.0, Weight::SemiBold), p.text, band.width() - 12.0);
    pt.galley(egui::pos2(band.center().x - g.size().x / 2.0, band.center().y - g.size().y / 2.0), g, p.text);
    resp.on_hover_text(wp_core::i18n::tr("회중에게 보일 모습 (예배당 화면 아래 띠)"))
}

#[cfg(test)]
mod tests_ux {
    use super::*;
    #[test]
    fn 남은_시간_글() {
        assert_eq!(timer_text(0), "00:00");
        assert_eq!(timer_text(5 * 60_000), "05:00");
        assert_eq!(timer_text(-61_000), "−01:01");
        assert_eq!(timer_text(3_723_000), "1:02:03");
    }
    #[test]
    fn 빠른_단추_범위() {
        // 모두 DragValue 범위(1~180분) 안, 표시 시간 첫 칸은 '계속'(0)
        assert!(STAGE_QUICK_MIN.iter().all(|m| (1..=180).contains(m)));
        assert_eq!(MSG_SECS[0], 0);
    }
    #[test]
    fn 회중_메시지_미리보기는_16대_9() {
        let ctx = egui::Context::default();
        let mut seen = vec![];
        for text in ["", "홍길동 어린이 부모님, 유아실로 와 주세요"] {
            let mut out = ctx.run_pass(Default::default(), |ctx| {
                egui::Area::new(egui::Id::unique("t-msg-prev")).show(ctx, |ui| { seen.push(message_preview(ui, text).rect); });
            });
            out.textures_delta.clear();
        }
        for r in seen {
            assert!((r.width() / r.height() - 16.0 / 9.0).abs() < 0.01, "{r:?}");
            assert!(r.width() <= 260.0);
        }
    }
    #[test]
    fn 타이머_빠른단추와_빼기() {
        // 빠른 단추가 부르는 코어 동작: start(5분) 뒤 add(-1) 이면 남은 시간이 4분 안쪽
        let mut st = wp_core::overlays::Stage::default();
        st.timer_action("start", 5.0).unwrap();
        st.timer_action("pause", 0.0).unwrap();
        st.timer_action("add", -1.0).unwrap();
        let r = st.timer_json()["remaining"].as_i64().unwrap();
        assert!(r <= 4 * 60_000 && r > 4 * 60_000 - 2_000, "{r}");
    }
}

/// 오버레이 종류 이름
fn ov_type_ko(t: &str) -> &'static str {
    match t { "clock" => "시계", "countdown" => "카운트다운", "banner" => "배너", "text" => "글자", "logo" => "로고", "name" => "이름 자막", _ => "오버레이" }
}

/// 자리 이름 (top-left → 왼쪽 위)
fn pos_ko(p: &str) -> String {
    match p {
        "top-left" => "왼쪽 위", "top-center" => "가운데 위", "top-right" => "오른쪽 위",
        "middle-left" => "왼쪽 가운데", "center" => "한가운데", "middle-right" => "오른쪽 가운데",
        "bottom-left" => "왼쪽 아래", "bottom-center" => "가운데 아래", "bottom-right" => "오른쪽 아래",
        x => x,
    }.to_string()
}

/// 매크로 동작 요약 (Electron cue.js actSummary 와 같은 칸: 순서의 '송출할 때 자동으로')
fn actions_ko(a: &Value, music: bool) -> String {
    let mut out: Vec<String> = vec![];
    let s = |k: &str| a[k].as_str().unwrap_or("");
    if music { out.push("배경 음악".into()); }
    if let Some(m) = a["timer"].as_f64().filter(|x| *x > 0.0) { out.push(format!("타이머 {m}분")); }
    if !s("stageMsg").is_empty() { out.push(format!("무대 메시지 '{}'", s("stageMsg").chars().take(12).collect::<String>())); }
    if a["clearStage"] == true { out.push("무대 메시지 지움".into()); }
    match s("logo") { "on" => out.push(wp_core::i18n::tr_s("로고 켜기").into()), "off" => out.push(wp_core::i18n::tr_s("로고 끄기").into()), _ => {} }
    match s("bg") { "hide" => out.push(wp_core::i18n::tr_s("배경 끄기").into()), "show" => out.push(wp_core::i18n::tr_s("배경 켜기").into()), _ => {} }
    if !s("ovOn").is_empty() { out.push(format!("오버레이 켜기: {}", s("ovOn"))); }
    if s("ovOff") == "*" { out.push("오버레이 모두 끄기".into()); } else if !s("ovOff").is_empty() { out.push(format!("오버레이 끄기: {}", s("ovOff"))); }
    if a["stopMusic"] == true { out.push("음악 멈춤".into()); }
    match s("stagePin") { "" => {}, "live" => out.push("무대 고정 풀기".into()), "order" => out.push("무대: 순서표".into()), p => out.push(format!("무대 고정: {p}")) }
    if !s("macro").is_empty() { out.push(format!("매크로: {}", s("macro"))); }
    if !s("companion").is_empty() { out.push(format!("Companion {}", s("companion"))); }
    if let Some(n) = a["dev"].as_array().map(|x| x.len()).filter(|n| *n > 0) { out.push(format!("장비 {n}개")); }
    if !s("obsScene").is_empty() { out.push(format!("OBS 장면: {}", s("obsScene"))); }
    if !s("obsStream").is_empty() { out.push(format!("OBS 방송 {}", if s("obsStream") == "start" { "시작" } else { "끝" })); }
    if !s("obsRecord").is_empty() { out.push(format!("OBS 녹화 {}", if s("obsRecord") == "start" { "시작" } else { "끝" })); }
    if out.is_empty() { "동작 없음".into() } else { out.join(" · ") }
}

#[cfg(test)]
mod tests_ko {
    #[test]
    fn labels() {
        assert_eq!(super::pos_ko("top-left"), "왼쪽 위");
        assert_eq!(super::actions_ko(&serde_json::json!({ "logo": "off", "stageMsg": "홍길동 어린이 부모님" }), false), "무대 메시지 '홍길동 어린이 부모님' · 로고 끄기");
        // 예전 Rust 칸으로 저장된 매크로도 변환해 요약
        let old = serde_json::json!({ "actions": { "logo": false, "bgOff": true } });
        assert_eq!(super::actions_ko(&wp_core::overlays::macro_actions(&old), false), "로고 끄기 · 배경 끄기");
    }
}

/// 관리창과 순서 우클릭 메뉴가 함께 쓰는 예정 시간 편집. 예약/auto 등은 건드리지 않는다.
pub(crate) fn duration_editor(app: &mut App, ui: &mut egui::Ui, i: usize, it: &Value) {
    let mut minutes = it["duration"].as_f64().or_else(|| it["duration"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0);
    if ui.add(egui::DragValue::new(&mut minutes).range(0.0..=600.0).max_decimals(0).speed(1.0).suffix(wp_core::i18n::tr("분"))).changed() {
        let mut c = app.core.lock();
        // 프레임 도중 큐/순서가 바뀌었다면 다른 항목에 쓰지 않는다.
        if !c.cue.as_ref().and_then(|q| q.items.get(i)).is_some_and(|x| x["id"] == it["id"]) { return; }
        c.remember_items();
        if let Some(x) = c.cue.as_mut().and_then(|q| q.items.get_mut(i)) { set_duration(x, minutes); }
        c.save_cue();
        // 같은 프레임의 이전 스냅샷으로 편집칸이 duration을 되돌리지 않게 갱신한다.
        app.edit = c.cue.as_ref().and_then(|q| q.items.get(i)).map(|x| (x["id"].as_str().unwrap_or("").to_string(), x.clone()));
    }
}

fn set_duration(it: &mut Value, minutes: f64) {
    // Electron itemAction('duration')와 같은 정수 분 범위.
    it["duration"] = json!(if minutes.is_finite() { minutes.clamp(0.0, 600.0).trunc() as u64 } else { 0 });
}

#[cfg(test)]
mod cue_duration_tests {
    use super::*;

    #[test]
    fn duration_matches_electron_limits_and_preserves_metadata() {
        let original = json!({"id":"i1", "type":"hymn", "duration":"5", "auto":{"sec":8,"loop":true}, "schedule":{"time":"11:00"}, "range":"2-7", "note":"진행 메모"});
        for (input, expected) in [(-1.0, 0), (0.0, 0), (12.9, 12), (600.0, 600), (900.0, 600), (f64::NAN, 0)] {
            let mut item = original.clone();
            set_duration(&mut item, input);
            assert_eq!(item["duration"], json!(expected));
            item["duration"] = original["duration"].clone();
            assert_eq!(item, original);
        }
    }
}

/// 찬양 목록 줄 (.lib-row: 여백 6px 10px · 아래 line-soft 선 · 음표 아이콘 · 굵은 제목 · 흐린 첫 줄 · 오른쪽 '고치기')
fn song_row(ui: &mut egui::Ui, title: &str, first: &str, selected: bool) -> (egui::Response, egui::Response, bool) {
    use crate::theme::{font, pal, Weight};
    use eframe::egui::{Pos2, Rect, Sense, Stroke, Vec2};
    let p = pal();
    let w = ui.available_width();
    let tg = ui.painter().layout_no_wrap(title.to_string(), font(14.0, Weight::Bold), p.text);
    let fg = (!first.is_empty()).then(|| ui.painter().layout_no_wrap(first.to_string(), font(12.0, Weight::Regular), p.muted));
    let h = 12.0 + tg.size().y + fg.as_ref().map(|g| g.size().y).unwrap_or(0.0);
    let (r, row) = ui.allocate_exact_size(Vec2::new(w, h.max(34.0)), Sense::click());
    let eg = ui.painter().layout_no_wrap(wp_core::i18n::tr("고치기"), font(12.0, Weight::Regular), p.text);
    let er = Rect::from_min_size(Pos2::new(r.right() - 10.0 - eg.size().x - 18.0, r.center().y - 12.0), Vec2::new(eg.size().x + 18.0, 24.0));
    let edit = ui.interact(er, row.id.with("edit"), Sense::click());
    // 마우스 올림: 고치기 왼쪽에 '큐시트에 넣기' 아이콘 (docs/ux-rules.md 3절, 두 번 누르기와 같은 동작을 눈에 보이게)
    let hot = ui.rect_contains_pointer(r);
    let ar = Rect::from_min_size(Pos2::new(er.left() - 6.0 - crate::widgets::HOVER_BTN, r.center().y - crate::widgets::HOVER_BTN / 2.0), Vec2::splat(crate::widgets::HOVER_BTN));
    let pt = ui.painter();
    if selected { pt.rect_filled(r, 0.0, p.sel); } else if hot { pt.rect_filled(r, 0.0, p.hover); }
    pt.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, p.line_soft));
    crate::icons::paint(ui, Rect::from_center_size(Pos2::new(r.left() + 10.0 + 10.0, r.center().y), Vec2::splat(16.0)), "music", crate::theme::type_ink("song"));
    let tx = r.left() + 10.0 + 20.0 + 8.0;
    let clip = Rect::from_min_max(Pos2::new(tx, r.top()), Pos2::new(if hot { ar.left() } else { er.left() } - 8.0, r.bottom()));
    let pt = ui.painter().with_clip_rect(clip);
    let mut y = r.center().y - (h - 12.0) / 2.0;
    let th = tg.size().y;
    pt.galley(Pos2::new(tx, y), tg, p.text);
    y += th;
    if let Some(g) = fg { pt.galley(Pos2::new(tx, y), g, p.muted); }
    let (bg, border) = if edit.hovered() { (p.hover, p.line2) } else { (p.panel2, p.line) };
    ui.painter().rect(er, crate::theme::cr(crate::theme::Rad::Md), bg, Stroke::new(p.border_w, border), eframe::egui::StrokeKind::Inside);
    ui.painter().galley(er.center() - eg.size() / 2.0, eg, p.text);
    if row.hovered() || edit.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let add = hot && crate::widgets::overlay_btn(ui, row.id.with("add"), ar, "file-plus", &wp_core::i18n::tr("큐시트에 넣기 (고른 순서 다음, 두 번 눌러도)"), false).clicked();
    #[cfg(test)]
    if hot { crate::widgets::HOVER_SEEN.with(|m| m.borrow_mut().insert("song-add".into(), ar)); }
    (row, edit.on_hover_text(wp_core::i18n::tr("가사 고치기")), add)
}

/// 폴더 안 찬양 파일 모으기 (하위 폴더까지, 깊이 8까지)
fn collect_song_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>, depth: usize) {
    if depth > 8 { return; }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        // NAS 시스템 폴더(@eaDir · #recycle) · 휴지통 · 숨김 폴더는 들어가지 않고, 맥의 ._이름 · 오피스 임시 파일은 뺀다
        if e.file_type().map(|t| t.is_dir()).unwrap_or_else(|_| path.is_dir()) {
            if !wp_core::library::skip_dir(&name) { collect_song_files(&path, out, depth + 1); }
            continue;
        }
        if wp_core::library::skip_file(&name) { continue; }
        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if wp_core::songimport::SONG_EXT.contains(&ext.as_str()) { out.push(path); }
    }
}

/// 즉석 자막 최근 목록 (Electron 은 localStorage 'wc-quick-texts', 이 PC 에만 · 12개)
const QUICK_MAX: usize = 12;
fn quick_file(dir: &std::path::Path) -> std::path::PathBuf { dir.join("quick-texts.json") }
/// 최근 목록을 한 번 읽어 기억해 둔다 (이 파일은 이 프로그램만 쓴다 — 쓸 때 함께 고친다)
static QUICK_CACHE: once_cell::sync::Lazy<parking_lot::Mutex<Option<(std::path::PathBuf, Vec<String>)>>> = once_cell::sync::Lazy::new(Default::default);
pub(crate) fn quick_recent(dir: &std::path::Path) -> Vec<String> {
    if let Some((d, list)) = QUICK_CACHE.lock().as_ref() {
        if d == dir {
            return list.clone();
        }
    }
    let v: Value = std::fs::read_to_string(quick_file(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let list: Vec<String> = v.as_array().into_iter().flatten().filter_map(|x| x.as_str()).filter(|x| !x.trim().is_empty()).take(QUICK_MAX).map(String::from).collect();
    *QUICK_CACHE.lock() = Some((dir.to_path_buf(), list.clone()));
    list
}
fn quick_save(dir: &std::path::Path, list: &[String]) {
    *QUICK_CACHE.lock() = Some((dir.to_path_buf(), list.to_vec()));
    let _ = std::fs::write(quick_file(dir), serde_json::to_string(list).unwrap_or_default());
}
fn quick_remember(dir: &std::path::Path, text: &str) {
    let mut list = vec![text.to_string()];
    list.extend(quick_recent(dir).into_iter().filter(|x| x != text));
    list.truncate(QUICK_MAX);
    quick_save(dir, &list);
}

#[cfg(test)]
impl TbState {
    #[cfg(test)]
    pub(crate) fn timer_at_for_test(&self) -> &str {
        &self.timer_at
    }
    pub(crate) fn quick_text(&self) -> &str { &self.quick_text }
    pub(crate) fn set_quick_text(&mut self, s: &str) { self.quick_text = s.to_string(); }
}
