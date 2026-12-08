//! [트랙 D] 도구 창: 휴대폰 리모컨 · 스트림덱·외부 단추 · Companion·장비 · 내부망 출력
//! 상단 메뉴 줄(트랙 C)이 생기면 `open(Tool::…)` 을 메뉴 항목에서 부르면 된다.

use eframe::egui::{self, Color32, RichText, Vec2};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value};
use wp_core::core::{Ev, Shared};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Remote,
    Trigger,
    Devices,
    Lan,
    PhoneCam,
    WebEdit,
    /// 사회석 진행표 (보기 전용 주소)
    Team,
}

#[derive(Default)]
struct St {
    open: Vec<Tool>,
    msg: String,
    // 장비 넣기 칸
    dv_kind: String,
    dv_name: String,
    dv_host: String,
    dv_port: String,
    dv_proto: String,
    dv_action: String,
    comp_loc: String,
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(|| St { dv_kind: "x32".into(), dv_proto: "sony".into(), ..Default::default() });
/// 다른 스레드(네트워크)에서 끝난 결과 글
static RESULT: crate::uistate::Global<Option<String>> = crate::uistate::Global::new(|| None);

pub fn open(t: Tool) {
    let mut s = ST.lock();
    if !s.open.contains(&t) {
        s.open.push(t);
    }
}

/// 시험용: 그 도구 창이 열려 있었는지 돌려주고 닫는다 (설정 센터의 '… 열기' 단추 시험)
#[cfg(test)]
pub fn close_for_test(t: Tool) -> bool {
    let mut s = ST.lock();
    let was = s.open.contains(&t);
    s.open.retain(|x| *x != t);
    was
}

/// 임시: 기존 상단 줄에 두는 '도구' 단추 (상단 메뉴 줄이 생기면 그쪽으로)
pub fn menu_button(ui: &mut egui::Ui) {
    ui.menu_button(wp_core::i18n::tr("도구"), |ui| {
        for (t, label) in [(Tool::Remote, "휴대폰 리모컨"), (Tool::Trigger, "스트림덱·외부 단추"), (Tool::Devices, "Companion·장비 (X32·PTZ)"), (Tool::Lan, "내부망 출력 (다른 PC 의 OBS)"), (Tool::PhoneCam, "휴대폰 카메라")] {
            if ui.button(label).clicked() {
                open(t);
                ui.close();
            }
        }
    });
}

fn qr(ui: &mut egui::Ui, text: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return };
    let w = code.width();
    let colors = code.to_colors();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4.0, Color32::WHITE);
    let quiet = 2.0;
    let cell = size / (w as f32 + 2.0 * quiet);
    for (i, c) in colors.iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let (x, y) = ((i % w) as f32 + quiet, (i / w) as f32 + quiet);
            p.rect_filled(egui::Rect::from_min_size(rect.min + Vec2::new(x * cell, y * cell), Vec2::splat(cell + 0.3)), 0.0, Color32::BLACK);
        }
    }
}

fn copy_row(ui: &mut egui::Ui, label: &str, url: &str) {
    ui.horizontal(|ui| {
        if !label.is_empty() {
            ui.label(RichText::new(wp_core::i18n::tr(label)).small());
        }
        ui.label(RichText::new(url).monospace().small());
        if ui.small_button(wp_core::i18n::tr("복사")).clicked() {
            crate::widgets::copy_notice(ui.ctx(), url, wp_core::i18n::tr("주소를 복사했습니다."));
        }
    });
}

fn changed(core: &Shared, f: impl FnOnce(&mut Value)) {
    let mut c = core.lock();
    c.settings.update(f);
    c.emit(Ev::Ui);
}

/// 매 프레임: 열린 도구 창을 그린다
pub fn show(ctx: &egui::Context, core: &Shared) {
    // 점검용: --tool remote|trigger|devices|lan
    static ARGS: std::sync::Once = std::sync::Once::new();
    ARGS.call_once(|| {
        let a: Vec<String> = std::env::args().collect();
        for (i, x) in a.iter().enumerate() {
            if x == "--tool" {
                match a.get(i + 1).map(|s| s.as_str()) { Some("remote") => open(Tool::Remote), Some("trigger") => open(Tool::Trigger), Some("devices") => open(Tool::Devices), Some("lan") => open(Tool::Lan), Some("phonecam") => open(Tool::PhoneCam), Some("webedit") => open(Tool::WebEdit), Some("team") => open(Tool::Team), _ => {} }
            }
        }
    });
    if let Some(r) = RESULT.lock().take() {
        ST.lock().msg = r;
    }
    let open = ST.lock().open.clone();
    for t in open {
        let mut keep = true;
        let title = match t {
            Tool::Remote => "휴대폰 리모컨",
            Tool::Trigger => "스트림덱·외부 단추",
            Tool::Devices => "Companion·장비",
            Tool::Lan => "내부망 출력",
            Tool::PhoneCam => "휴대폰 카메라",
            Tool::WebEdit => "웹 편집기",
            Tool::Team => "진행표 · 찬양팀 패드",
        };
        // 떠 있는 창 기본 자리 (widgets::float_pos) · 제목 번역
        crate::widgets_win::window(ctx, title, wp_core::i18n::tr(title), [580.0, 540.0]).open(&mut keep).show(ctx, |ui| match t {
            Tool::Remote => remote(ui, core),
            Tool::Trigger => trigger(ui, core),
            Tool::Devices => devices(ui, core),
            Tool::Lan => lan(ui, core),
            Tool::PhoneCam => phonecam(ui, core),
            Tool::WebEdit => webedit(ui, core),
            Tool::Team => team(ui, core),
        });
        if !keep {
            ST.lock().open.retain(|x| *x != t);
        }
    }
}

fn remote(ui: &mut egui::Ui, core: &Shared) {
    let (st, mut en, port) = {
        let c = core.lock();
        let r = &c.settings.get()["remote"];
        (wp_core::remote::status(&c), r["enabled"].as_bool().unwrap_or(false), c.port)
    };
    use crate::widgets::{form_row, group_head};
    ui.add(egui::Label::new(RichText::new(wp_core::i18n::tr("같은 Wi-Fi 의 휴대폰·태블릿 브라우저에서 다음·이전·숨김·순서 송출을 합니다.")).small().color(crate::theme::pal().muted)).wrap());
    ui.add_space(4.0);
    if form_row(ui, "", |ui| ui.checkbox(&mut en, wp_core::i18n::tr("휴대폰 리모컨 켜기"))).changed() {
        changed(core, |d| {
            d["remote"]["enabled"] = json!(en);
            if d["remote"]["pin"].as_str().unwrap_or("").is_empty() {
                d["remote"]["pin"] = json!(wp_core::remote::new_pin());
            }
        });
    }
    form_row(ui, "PIN", |ui| ui.horizontal(|ui| {
        ui.label(RichText::new(st["pin"].as_str().unwrap_or("-")).strong().size(20.0).monospace());
        if ui.button(wp_core::i18n::tr("새 PIN")).clicked() {
            changed(core, |d| d["remote"]["pin"] = json!(wp_core::remote::new_pin()));
        }
    }));
    form_row(ui, &wp_core::i18n::tr("포트"), |ui| {
        let mut p = st["port"].as_u64().unwrap_or(37540).to_string();
        if ui.add(egui::TextEdit::singleline(&mut p).desired_width(78.0)).lost_focus() {
            if let Ok(n) = p.trim().parse::<u16>() {
                changed(core, |d| d["remote"]["port"] = json!(n));
            }
        }
    });
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() {
        ui.colored_label(crate::theme::pal().danger_text, err);
    }
    if en {
        crate::firewall_ui::row(ui);
    }
    if st["running"] == json!(true) {
        let urls: Vec<String> = st["urls"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        ui.horizontal(|ui| {
            if let Some(u) = urls.first() {
                qr(ui, u, 150.0);
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(wp_core::i18n::tr("휴대폰 카메라로 QR 을 찍거나 주소를 여세요:")).small());
                for u in &urls {
                    copy_row(ui, "", u);
                }
                if urls.is_empty() {
                    ui.label(RichText::new(wp_core::i18n::tr("이 PC 의 내부망 주소를 찾지 못했습니다 (Wi-Fi·유선 연결 확인).")).small().color(crate::theme::pal().muted));
                }
            });
        });
    } else if en {
        ui.label(RichText::new(wp_core::i18n::tr("서버를 켜는 중…")).small());
    }
    relay(ui, core);
    group_head(ui, &wp_core::i18n::tr("OBS 도킹"));
    ui.label(RichText::new(wp_core::i18n::tr("OBS 도킹 (이 PC 안에서 PIN 없이): OBS → 도킹 → 사용자 정의 브라우저 도킹에 넣기")).small().color(crate::theme::pal().muted));
    copy_row(ui, "", &format!("http://127.0.0.1:{port}/dock"));
}

/// 다른 망(LTE)에서도 쓰기 — 인터넷 중계 (wp_core::relay)
fn relay(ui: &mut egui::Ui, core: &Shared) {
    use crate::widgets::{form_row, group_head};
    let tr = wp_core::i18n::tr;
    let st = wp_core::relay::status(core.lock().settings.get());
    let mut en = st["enabled"].as_bool().unwrap_or(false);
    let muted = crate::theme::pal().muted;
    group_head(ui, &tr("인터넷 중계"));
    let r = form_row(ui, "", |ui| ui.checkbox(&mut en, tr("다른 망에서도 쓰기 (인터넷 중계)")));
    crate::widgets::mark("relay-on", r.rect);
    if r.changed() {
        changed(core, |d| d["remote"]["relay"]["enabled"] = json!(en));
    }
    if !en {
        ui.add(egui::Label::new(RichText::new(tr("켜면 휴대폰 데이터(LTE)나 다른 Wi-Fi 에서도 넘길 수 있습니다. 지금·다음 순서의 글이 인터넷 중계 서버를 거치며, 서버에 저장하지는 않습니다.")).small().color(muted)).wrap());
    } else if st["state"] == "online" {
        let code = st["code"].as_str().unwrap_or("").to_string();
        form_row(ui, &tr("예배 번호"), |ui| ui.horizontal(|ui| {
            ui.label(RichText::new(&code).strong().size(20.0).monospace());
            let r = ui.button(tr("새 번호")).on_hover_text(tr("번호와 QR 을 바꾸고, 들어와 있는 휴대폰을 모두 끊습니다."));
            crate::widgets::mark("relay-new", r.rect);
            if r.clicked() {
                wp_core::relay::new_code();
            }
        }));
        form_row(ui, &tr("휴대폰"), |ui| ui.label(wp_core::i18n::tr_args("{1}대 연결됨", &[&st["phones"]])));
        let link = st["link"].as_str().unwrap_or("");
        let url = st["url"].as_str().unwrap_or("");
        ui.horizontal(|ui| {
            if !link.is_empty() {
                qr(ui, link, 150.0);
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("QR 을 찍거나, 아래 주소를 열고 예배 번호를 넣으세요:")).small());
                copy_row(ui, "", url);
                ui.label(RichText::new(tr("QR 은 한 번 쓰면 바뀝니다. 다음 휴대폰은 새로 보이는 QR 을 찍으세요.")).small().color(muted));
            });
        });
    } else if st["state"] == "error" {
        ui.colored_label(crate::theme::pal().danger_text, st["error"].as_str().unwrap_or(""));
    } else {
        ui.label(RichText::new(tr("연결하는 중…")).small());
    }
    egui::CollapsingHeader::new(RichText::new(tr("중계 주소 바꾸기")).small()).id_salt("relay-url").show(ui, |ui| {
        let cur = st["url"].as_str().unwrap_or("").to_string();
        let id = ui.id().with("url");
        // 고치는 동안은 글칸에만 두고, 다 고치면 저장 (글자마다 다시 연결하지 않게)
        let mut text = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| cur.clone());
        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(300.0).hint_text(wp_core::relay::DEFAULT_URL));
        if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            let v = text.trim().trim_end_matches('/').to_string();
            if v != cur {
                let save = if v == wp_core::relay::DEFAULT_URL { String::new() } else { v };
                changed(core, |d| d["remote"]["relay"]["url"] = json!(save));
            }
        } else if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text));
        }
    });
    // 번호·휴대폰 수는 뒤에서 바뀐다
    if en {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
}

/// 웹 편집기 (webedit.rs): 켜기 · PIN · 주소. PIN 을 비우면 이 PC 의 브라우저에서만 (PIN 을 묻지 않음)
fn webedit(ui: &mut egui::Ui, core: &Shared) {
    let tr = wp_core::i18n::tr;
    let st = wp_core::webedit::status(&core.lock());
    let mut en = st["enabled"].as_bool().unwrap_or(false);
    use crate::widgets::form_row;
    ui.add(egui::Label::new(RichText::new(tr("다른 컴퓨터(찬양팀 · 방송실)의 브라우저에서 큐시트를 고칩니다: 순서 차례 · 제목 · 가사 · 장절 · 공지 글 · 메모. 저장하면 이 화면에도 바로 들어갑니다.")).small().color(crate::theme::pal().muted)).wrap());
    ui.add_space(4.0);
    let r = form_row(ui, "", |ui| ui.checkbox(&mut en, tr("웹 편집기 켜기")));
    crate::widgets::mark("we-on", r.rect);
    if r.changed() {
        changed(core, |d| d["webEditor"]["enabled"] = json!(en));
    }
    let mut pin = st["pin"].as_str().unwrap_or("").to_string();
    form_row(ui, "PIN", |ui| ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut pin).desired_width(110.0).font(egui::TextStyle::Monospace).hint_text(tr("없음")));
        crate::widgets::mark("we-pin", r.rect);
        if r.changed() {
            let p: String = pin.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect();
            changed(core, |d| d["webEditor"]["pin"] = json!(p));
        }
        if ui.button(tr("새 PIN")).clicked() {
            changed(core, |d| d["webEditor"]["pin"] = json!(wp_core::remote::new_pin()));
        }
        if !pin.is_empty() && ui.button(tr("PIN 지우기")).clicked() {
            changed(core, |d| d["webEditor"]["pin"] = json!(""));
        }
    }));
    form_row(ui, &tr("포트"), |ui| {
        let mut p = st["port"].as_u64().unwrap_or(wp_core::webedit::DEFAULT_PORT as u64).to_string();
        if ui.add(egui::TextEdit::singleline(&mut p).desired_width(70.0)).lost_focus() {
            if let Ok(n) = p.trim().parse::<u16>() {
                changed(core, |d| d["webEditor"]["port"] = json!(n));
            }
        }
    });
    ui.label(RichText::new(if pin.is_empty() { tr("PIN 이 없으면 이 PC 의 브라우저에서만 열리고 PIN 을 묻지 않습니다. 다른 컴퓨터에서 쓰려면 PIN 을 정하세요.") } else { tr("PIN 을 정했으므로 같은 내부망의 다른 컴퓨터에서 열 수 있고, 열 때 PIN 을 묻습니다 (5번 틀리면 30초 막음).") }).small().color(crate::theme::pal().muted));
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() {
        ui.colored_label(crate::theme::pal().danger_text, err);
    }
    if en && !pin.is_empty() {
        crate::firewall_ui::row(ui);
    }
    if st["running"] == json!(true) {
        let urls: Vec<String> = st["urls"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        for u in &urls {
            ui.horizontal(|ui| {
                copy_row(ui, "", u);
                if ui.small_button(tr("열기")).clicked() {
                    if let Err(e) = wp_core::trackd::open_link(u) {
                        core.lock().notify(format!("{e} ({u})"), "warn");
                    }
                }
            });
        }
        ui.label(RichText::new(tr("같은 큐시트를 조작 화면과 브라우저에서 함께 고치면, 나중에 저장하는 쪽이 '다시 불러오기' 를 하라는 안내를 받습니다 (서로 덮어쓰지 않음).")).small().color(crate::theme::pal().muted));
    } else if en {
        ui.label(RichText::new(tr("서버를 켜는 중…")).small());
    }
}

fn trigger(ui: &mut egui::Ui, core: &Shared) {
    let (info, port) = {
        let mut c = core.lock();
        let i = wp_core::trigger::info(&mut c);
        (i, c.port)
    };
    let key = info["key"].as_str().unwrap_or("").to_string();
    ui.label(wp_core::i18n::tr("스트림덱(웹 요청)·Companion·다른 프로그램에서 아래 주소를 부르면 그 동작을 합니다 (이 PC 안에서만)."));
    ui.horizontal(|ui| {
        ui.label(wp_core::i18n::tr("열쇠"));
        ui.label(RichText::new(&key).monospace());
        if ui.button(wp_core::i18n::tr("새 열쇠 (예전 주소는 안 됨)")).clicked() {
            let mut c = core.lock();
            wp_core::trigger::new_key(&mut c);
        }
    });
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for a in info["actions"].as_array().into_iter().flatten() {
            let id = a["id"].as_str().unwrap_or("");
            copy_row(ui, a["name"].as_str().unwrap_or(""), &format!("http://127.0.0.1:{port}/api/trigger/{id}?key={key}"));
        }
    });
}

fn run_bg(f: impl FnOnce() -> Result<Value, String> + Send + 'static) {
    ST.lock().msg = wp_core::i18n::tr("보내는 중…").into();
    crate::uistate::spawn(move || {
        let r = f();
        *RESULT.lock() = Some(match r {
            Ok(v) => format!("보냈습니다 {v}"),
            Err(e) => e,
        });
    });
}

fn devices(ui: &mut egui::Ui, core: &Shared) {
    let (comp, devs) = {
        let c = core.lock();
        (c.settings.get()["companion"].clone(), c.settings.get()["devices"].clone())
    };
    use crate::widgets::{form_row, group_head};
    group_head(ui, &wp_core::i18n::tr("Companion (Bitfocus Companion 3 이상)"));
    form_row(ui, &wp_core::i18n::tr("주소"), |ui| ui.horizontal(|ui| {
        let mut host = comp["host"].as_str().unwrap_or("127.0.0.1").to_string();
        let mut port = comp["port"].as_u64().unwrap_or(8000).to_string();
        if ui.add(egui::TextEdit::singleline(&mut host).desired_width(130.0)).changed() {
            changed(core, |d| d["companion"]["host"] = json!(host.trim()));
        }
        ui.label(wp_core::i18n::tr("포트"));
        if ui.add(egui::TextEdit::singleline(&mut port).desired_width(60.0)).changed() {
            if let Ok(n) = port.trim().parse::<u16>() {
                changed(core, |d| d["companion"]["port"] = json!(n));
            }
        }
    }));
    {
        let mut s = ST.lock();
        form_row(ui, &wp_core::i18n::tr("단추 자리 (페이지/줄/칸)"), |ui| ui.horizontal(|ui| {
            // '1/0/2' 같은 값을 쉬운 말로 (휴리스틱 평가 12번)
            ui.add(egui::TextEdit::singleline(&mut s.comp_loc).hint_text("1/0/2, 2/1/0").desired_width(150.0))
                .on_hover_text(wp_core::i18n::tr("Companion 화면의 단추 자리를 '페이지/줄/칸' 숫자로 씁니다. 예: 1/0/2 = 1페이지 맨 윗줄(0) 세 번째 칸(2). 여러 개는 쉼표로: 1/0/2, 1/1/0"));
            let ok = !wp_core::companion::parse_locations(&s.comp_loc).is_empty();
            if ui.add_enabled(ok, egui::Button::new(wp_core::i18n::tr("지금 한 번 눌러 보기"))).on_disabled_hover_text(wp_core::i18n::tr("단추 자리를 먼저 쓰세요 (예: 1/0/2)")).clicked() {
                let (c2, loc) = (comp.clone(), s.comp_loc.clone());
                drop(s);
                run_bg(move || wp_core::companion::press(&c2, &loc));
            }
        }));
    }
    group_head(ui, &wp_core::i18n::tr("장비 직접 (Companion 없이)"));
    let mut del = None;
    let list = devs.as_array().cloned().unwrap_or_default();
    for d in &list {
        ui.horizontal(|ui| {
            let kind = if d["kind"] == "x32" { wp_core::i18n::tr_s("X32 음향") } else { wp_core::i18n::tr_s("PTZ 카메라") };
            ui.label(format!("{} · {} · {}:{}", d["name"].as_str().unwrap_or(""), kind, d["host"].as_str().unwrap_or(""), d["port"]));
            let mut s = ST.lock();
            ui.add(egui::TextEdit::singleline(&mut s.dv_action).hint_text(if d["kind"] == "x32" { "ch1 on, scene 3" } else { wp_core::i18n::tr_s("프리셋 번호·home") }).desired_width(140.0));
            if ui.add_enabled(!s.dv_action.trim().is_empty(), egui::Button::new(wp_core::i18n::tr("지금 한 번 보내 보기"))).on_disabled_hover_text(wp_core::i18n::tr("왼쪽 칸에 보낼 동작을 먼저 쓰세요")).clicked() {
                let (all, id, act) = (devs.clone(), d["id"].as_str().unwrap_or("").to_string(), s.dv_action.clone());
                drop(s);
                run_bg(move || wp_core::devices::run(&all, &id, &act));
            } else {
                drop(s);
            }
            let did = d["id"].as_str().unwrap_or("").to_string();
            let q = wp_core::i18n::tr_args("'{1}' 장비 등록을 지웁니다.", &[&(d["name"].as_str().unwrap_or(""))]);
            if crate::widgets::confirm_delete(ui, egui::Id::unique(("dev-del", &did)), &wp_core::i18n::tr("지우기"), &q) {
                del = Some(did);
            }
        });
    }
    if let Some(id) = del {
        changed(core, |d| {
            if let Some(a) = d["devices"].as_array_mut() {
                a.retain(|x| x["id"] != id.as_str());
            }
        });
    }
    let mut s = ST.lock();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("dvkind").selected_text(if s.dv_kind == "x32" { "X32·M32" } else { "PTZ (VISCA)" }).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.dv_kind, "x32".to_string(), "X32·M32");
            ui.selectable_value(&mut s.dv_kind, "visca".to_string(), "PTZ (VISCA)");
        });
        ui.add(egui::TextEdit::singleline(&mut s.dv_name).hint_text(wp_core::i18n::tr("이름")).desired_width(80.0));
        ui.add(egui::TextEdit::singleline(&mut s.dv_host).hint_text("192.168.1.50").desired_width(110.0));
        ui.add(egui::TextEdit::singleline(&mut s.dv_port).hint_text(wp_core::i18n::tr("포트")).desired_width(50.0));
        if s.dv_kind == "visca" {
            ui.selectable_value(&mut s.dv_proto, "sony".to_string(), wp_core::i18n::tr("Sony 머리글"));
            ui.selectable_value(&mut s.dv_proto, "raw".to_string(), wp_core::i18n::tr("그대로"));
        }
        if ui.button(wp_core::i18n::tr("넣기")).clicked() {
            let x = json!({ "kind": s.dv_kind, "name": s.dv_name, "host": s.dv_host, "port": s.dv_port.trim().parse::<u16>().ok(), "proto": s.dv_proto });
            match wp_core::devices::normalize_device(&x) {
                Ok(d) => {
                    s.dv_name.clear();
                    s.dv_host.clear();
                    s.dv_port.clear();
                    changed(core, |st| {
                        if !st["devices"].is_array() {
                            st["devices"] = json!([]);
                        }
                        st["devices"].as_array_mut().unwrap().push(d);
                    });
                }
                Err(e) => s.msg = e,
            }
        }
    });
    if !s.msg.is_empty() {
        ui.label(RichText::new(wp_core::i18n::tr_dyn(&s.msg)).small().color(crate::theme::pal().warn));
    }
    ui.label(RichText::new(wp_core::i18n::tr("보낼 동작 예 — X32 음향: ch1 on(1번 채널 켜기) · ch5 fader 0.75(5번 볼륨 75%) · main off · scene 3(장면 3) · dca1 off  /  PTZ 카메라: 프리셋 번호 0~254 · home(처음 자리)")).small().color(crate::theme::pal().muted));
}

fn lan(ui: &mut egui::Ui, core: &Shared) {
    let st = { let mut c = core.lock(); wp_core::lan::info(&mut c) };
    let mut en = st["enabled"].as_bool().unwrap_or(false);
    ui.label(wp_core::i18n::tr("송출 PC 가 따로 있으면, 그 PC 의 OBS 에서 이 PC 의 출력 화면을 브라우저 소스로 엽니다 (열쇠가 든 주소로만)."));
    if en {
        crate::firewall_ui::row(ui); // 다른 PC 에서 안 열리면 대개 방화벽
    }
    ui.horizontal(|ui| {
        if ui.checkbox(&mut en, wp_core::i18n::tr("내부망 출력 켜기")).changed() {
            changed(core, |d| d["lanOutput"]["enabled"] = json!(en));
        }
        ui.label(wp_core::i18n::tr("포트"));
        let mut p = st["port"].as_u64().unwrap_or(37550).to_string();
        if ui.add(egui::TextEdit::singleline(&mut p).desired_width(60.0)).lost_focus() {
            if let Ok(n) = p.trim().parse::<u16>() {
                changed(core, |d| d["lanOutput"]["port"] = json!(n));
            }
        }
        if ui.button(wp_core::i18n::tr("새 열쇠")).clicked() {
            let mut c = core.lock();
            wp_core::lan::new_key(&mut c);
        }
    });
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() {
        ui.colored_label(crate::theme::pal().danger_text, err);
    }
    for (k, label) in [("main", "예배당 화면"), ("overlay", "투명 자막"), ("stage", "무대 화면")] {
        for u in st[k].as_array().into_iter().flatten() {
            copy_row(ui, label, u.as_str().unwrap_or(""));
        }
    }
}

/// 사회석 진행표: 보기 전용 주소. 다른 기기는 내부망 출력의 열쇠 주소로 연다
fn team(ui: &mut egui::Ui, core: &Shared) {
    use wp_core::i18n::tr;
    let (st, port) = {
        let mut c = core.lock();
        (wp_core::lan::info(&mut c), c.port)
    };
    let mut en = st["enabled"].as_bool().unwrap_or(false);
    ui.add(egui::Label::new(tr("휴대폰 · 태블릿 · 모니터의 브라우저로 여는 보기 전용 화면입니다. 송출을 따라 저절로 바뀝니다.")).wrap());
    ui.add(egui::Label::new(tr("진행표(사회자 · 반주자): 지금 · 다음 순서, 전체 순서와 시각, 운영자 메시지. 패드(찬양팀): 지금 곡의 악보나 가사와 코드, 다음 곡과 Key. 악보는 순서 편집칸에서 붙입니다.")).wrap());
    ui.add(egui::Label::new(RichText::new(tr("운영자 메시지는 화면 → 무대 화면에서 보냅니다.")).small().color(crate::theme::pal().muted)).wrap());
    if ui.checkbox(&mut en, tr("같은 와이파이의 기기에서 열기 (내부망 출력 켜기)")).changed() {
        changed(core, |d| d["lanOutput"]["enabled"] = json!(en));
    }
    if en {
        crate::firewall_ui::row(ui);
    }
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() {
        ui.colored_label(crate::theme::pal().danger_text, err);
    }
    for (k, label) in [("mc", "사회석 진행표"), ("pad", "찬양팀 패드")] {
        crate::widgets::group_head(ui, &tr(label));
        copy_row(ui, "이 PC", &format!("http://127.0.0.1:{port}/outputs/{k}"));
        let urls: Vec<&str> = st[k].as_array().into_iter().flatten().filter_map(|u| u.as_str()).collect();
        for u in &urls {
            copy_row(ui, "다른 기기", u);
        }
        if let Some(u) = urls.first() {
            qr(ui, u, 130.0);
        }
    }
}

/// 리모컨에서 '끄기' 를 눌렀는지 (조작 화면이 예배당 창을 닫는다)
pub fn take_off_request() -> bool {
    wp_core::remote::OFF_REQUEST.swap(false, std::sync::atomic::Ordering::SeqCst)
}

// ---------------- 휴대폰 카메라 ----------------
fn phonecam(ui: &mut egui::Ui, core: &Shared) {
    use wp_core::i18n::tr;
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); // 휴대폰 목록이 저절로 바뀌게
    let (st, mut en) = {
        let c = core.lock();
        (wp_core::phonecam::status(&c), c.settings.get()["phoneCam"]["enabled"].as_bool().unwrap_or(false))
    };
    ui.label(tr("같은 Wi-Fi 의 휴대폰을 카메라로 씁니다. QR 을 찍어 브라우저로 열면 앱 설치 없이 바로 됩니다. 영상은 인터넷을 거치지 않고 이 PC 로 바로 옵니다."));
    ui.horizontal(|ui| {
        if ui.checkbox(&mut en, tr("휴대폰 카메라 켜기")).changed() {
            changed(core, |d| {
                if !d["phoneCam"].is_object() {
                    d["phoneCam"] = json!({});
                }
                d["phoneCam"]["enabled"] = json!(en);
                if d["phoneCam"]["key"].as_str().unwrap_or("").is_empty() {
                    d["phoneCam"]["key"] = json!(wp_core::phonecam::new_key());
                }
            });
        }
        ui.separator();
        ui.label(tr("포트"));
        let mut p = st["port"].as_u64().unwrap_or(wp_core::phonecam::DEFAULT_PORT as u64).to_string();
        if ui.add(egui::TextEdit::singleline(&mut p).desired_width(72.0)).lost_focus() {
            if let Ok(n) = p.trim().parse::<u16>() {
                changed(core, |d| d["phoneCam"]["port"] = json!(n));
            }
        }
        if ui.small_button(tr("새 열쇠")).on_hover_text(tr("QR 주소의 열쇠를 바꿉니다. 이미 연결한 휴대폰은 새 QR 을 다시 찍어야 합니다.")).clicked() {
            changed(core, |d| d["phoneCam"]["key"] = json!(wp_core::phonecam::new_key()));
        }
    });
    let err = st["error"].as_str().unwrap_or("");
    if !err.is_empty() {
        ui.colored_label(crate::theme::pal().danger_text, err);
    }
    if !en {
        return;
    }
    crate::firewall_ui::row(ui);
    if st["running"] == json!(true) {
        let urls: Vec<String> = st["urls"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        ui.horizontal(|ui| {
            if let Some(u) = urls.first() {
                qr(ui, u, 170.0);
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("휴대폰 기본 카메라로 QR 을 찍으세요 (카카오톡 안에서 열면 카메라가 안 됩니다).")).small());
                for u in &urls {
                    copy_row(ui, "", u);
                }
                if urls.is_empty() {
                    ui.label(RichText::new(tr("이 PC 의 내부망 주소를 찾지 못했습니다 (Wi-Fi·유선 연결 확인).")).small().color(crate::theme::pal().muted));
                }
                ui.add_space(4.0);
                ui.label(RichText::new(tr("처음 한 번 '연결이 비공개로 설정되어 있지 않습니다' 안내가 나옵니다. 이 PC 가 스스로 만든 인증서라서 나오는 것이니 [고급] → [… (으)로 이동(안전하지 않음)]을 누르세요 (아이폰: [세부사항 보기] → [이 웹 사이트 방문]).")).small().color(Color32::LIGHT_GRAY));
            });
        });
    }
    ui.separator();
    let phones = st["phones"].as_array().cloned().unwrap_or_default();
    if phones.is_empty() {
        ui.label(RichText::new(tr("아직 연결된 휴대폰이 없습니다.")).small().color(crate::theme::pal().muted));
    }
    for p in phones {
        ui.horizontal_wrapped(|ui| {
            let online = p["online"].as_bool().unwrap_or(false);
            ui.label(RichText::new(if online { "●" } else { "○" }).color(if online { crate::theme::pal().ok_text } else { crate::theme::pal().muted }));
            ui.label(RichText::new(format!("휴대폰 · {}", p["name"].as_str().unwrap_or(""))).strong());
            let viewers = p["viewers"].as_u64().unwrap_or(0);
            let size = p["size"].as_str().unwrap_or("");
            ui.label(RichText::new(if !online { tr("끊김") } else if viewers > 0 { wp_core::i18n::tr_args("화면 {1}곳에 보내는 중 · {2}", &[&viewers, &size]) } else { wp_core::i18n::tr_args("대기 · {1}", &[&size]) }).small());
            if ui.small_button(tr("큐시트에 카메라 순서로 넣기")).on_hover_text(tr("이 휴대폰 영상을 보여 주는 카메라 순서를 큐시트에 넣습니다")).clicked() {
                let name = format!("휴대폰 · {}", p["name"].as_str().unwrap_or(""));
                let mut it = wp_core::core::new_item("camera", &name);
                it["deviceId"] = p["deviceId"].clone();
                it["label"] = json!(name);
                it["fit"] = json!("cover");
                let mut c = core.lock();
                if c.cue.is_none() {
                    ST.lock().msg = tr("큐시트를 먼저 여세요.");
                } else {
                    c.add_item(it, None);
                    ST.lock().msg = tr("큐시트 끝에 카메라 순서를 넣었습니다.");
                }
            }
        });
    }
    ui.label(RichText::new(tr("다른 곳에서도 이 휴대폰을 고를 수 있습니다: 카메라 순서 · 템플릿 배경 · 화면 층의 카메라 목록에 '휴대폰 · 이름' 으로 나옵니다.")).small().color(crate::theme::pal().muted));
    let msg = ST.lock().msg.clone();
    if !msg.is_empty() {
        ui.label(RichText::new(msg).small().color(Color32::LIGHT_GRAY));
    }
}
