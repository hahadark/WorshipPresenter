//! 인스펙터 다섯째 탭 'AI': AI 채팅으로 슬라이드 고치기 (시안 docs/proposals/ai-chat-and-scenes 2절, 사관님 확정 2026-11-30)
//!
//! 말 → (Gemini 구독 agy · 한도 · 없음이면 오픈라우터) → 정해진 편집 명령 → 코어 검사(slidechat::validate) → 카드(−/+ 줄) → [적용].
//! - 고른 순서가 기본 대상. 카드 머리에 순서 번호 · 이름을 크게, 송출 중인 순서면 빨강 '송출 중' 과 보통 단추 [큐시트에만 적용].
//! - 색: 지운 글은 흐린 취소선, 새 글은 밝은 바탕으로만 (빨강 = 송출 중 · 노랑 = 다음 규칙이라 색을 쓰지 않음).
//! - AI 를 기다리는 동안 코어 잠금을 잡지 않는다 (따로 도는 스레드). F9 · F5 · F6 · F10 · Esc 는 글을 쓰는 중에도 그대로.
//! - 큐시트 일(순서 넣기 · 복제 …)은 '말로 시키기' 로 넘긴다. 송출 · 삭제는 말로 하지 않는다.

use crate::app::App;
use crate::theme::{self, pal, Weight};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Color32, Id, Key, RichText, Stroke};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use wp_core::i18n::{tr, tr_args, tr_dyn};
use wp_core::slidechat::{self, AskErr, EditPlan, Via};

#[derive(Clone, Debug, PartialEq)]
enum Card {
    Ready,
    Applied,
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug)]
enum State {
    Pending(String),
    Plan { plan: EditPlan, via: Via, notice: Option<String>, card: Card },
    Error { msg: String, slow: bool, no_way: bool },
    ToSay,
}

#[derive(Clone, Debug)]
struct Entry {
    /// 답이 왔을 때 찾는 번호 (목록 자리는 [다시] 로 바뀔 수 있음)
    id: u64,
    say: String,
    at: String,
    state: State,
    /// [다시] · [이번만 오픈라우터로] 때 같은 대상으로
    sel: Option<usize>,
}

#[derive(Default)]
struct St {
    entries: Vec<Entry>,
    input: String,
    /// 앞 대화 (말, 답 요약) — 프로그램을 끄면 사라짐
    history: Vec<(String, String)>,
    /// 동의를 기다리는 말
    waiting: Option<(String, Option<usize>)>,
    cancel: Option<Arc<AtomicBool>>,
    /// 메뉴 'AI 채팅으로 슬라이드 고치기' → 인스펙터 AI 탭 열기
    open_req: bool,
    next_id: u64,
}

impl St {
    fn push(&mut self, say: String, state: State, sel: Option<usize>) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.entries.push(Entry { id, say, at: now_hm(), state, sel });
        id
    }
}

static ST: crate::uistate::Global<St> = crate::uistate::Global::new(St::default);

pub fn handle_menu(id: &str) -> bool {
    if id != "ai:slidechat" {
        return false;
    }
    if !crate::ai_ui::dry() {
        ST.lock().open_req = true;
    }
    true
}

/// 메뉴로 열어 달라고 했나 (한 번만 true)
pub(crate) fn take_open() -> bool {
    std::mem::take(&mut ST.lock().open_req)
}
pub(crate) fn wants_open() -> bool {
    ST.lock().open_req
}

/// 점검 · 시험: 말을 넣고 보내기
pub(crate) fn submit(app: &App, text: &str) {
    let sel = app.sel;
    send(app, text.trim().to_string(), sel, false);
}

fn now_hm() -> String {
    let t = wp_core::util::now_ms() + wp_core::localtime::local_offset_ms();
    let m = (t / 60_000).rem_euclid(24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn send(app: &App, text: String, sel: Option<usize>, force_api: bool) {
    if text.is_empty() {
        return;
    }
    let mut st = ST.lock();
    if slidechat::is_cue_task(&text) {
        st.push(text, State::ToSay, sel);
        return;
    }
    if !app.core.lock().ai_consented("slidechat") {
        st.waiting = Some((text, sel));
        drop(st);
        crate::ai_ui::ask_consent("slidechat");
        return;
    }
    let (ctx, cfg) = {
        let c = app.core.lock();
        (c.slidechat_ctx(sel), c.slidechat_cfg())
    };
    let prompt = slidechat::user_prompt(&ctx, &text, &st.history);
    let engine = if force_api || cfg.engine == "api" { tr("오픈라우터") } else { tr("Gemini 구독") };
    let eid = st.push(text.clone(), State::Pending(engine), sel);
    let cancel = Arc::new(AtomicBool::new(false));
    st.cancel = Some(cancel.clone());
    drop(st);
    let core = app.core.clone();
    // AI 를 기다리는 동안 코어 잠금을 잡지 않는다 (송출 · 단축키는 그대로)
    crate::uistate::spawn(move || {
        let r = slidechat::ask(&cfg, &prompt, force_api, &cancel).map(|a| (slidechat::validate(&a.value, &ctx), a));
        let mut st = ST.lock();
        st.cancel = None;
        let state = match r {
            Ok((plan, a)) => {
                st.history.push((text, slidechat::summary(&plan)));
                if st.history.len() > 20 {
                    st.history.remove(0);
                }
                State::Plan { plan, via: a.via, notice: a.notice, card: Card::Ready }
            }
            Err(AskErr::Slow) => State::Error { msg: tr_args("답이 늦습니다 ({1}초). 아무것도 바꾸지 않았습니다.", &[&cfg.timeout]), slow: true, no_way: false },
            Err(AskErr::NoWay(m)) => State::Error { msg: m, slow: false, no_way: true },
            Err(AskErr::Failed(m)) => State::Error { msg: m, slow: false, no_way: false },
        };
        if let Some(e) = st.entries.iter_mut().find(|e| e.id == eid) {
            e.state = state;
        }
        drop(st);
        core.lock().emit(wp_core::core::Ev::Ui);
    });
}

/// 동의 창에서 동의하면 기다리던 말을 보낸다
fn resume_after_consent(app: &App) {
    if crate::ai_ui::take_granted("slidechat") {
        let w = ST.lock().waiting.take();
        if let Some((t, sel)) = w {
            send(app, t, sel, false);
        }
    }
}

impl App {
    /// 인스펙터 'AI' 탭
    pub(crate) fn slidechat_panel(&mut self, ui: &mut egui::Ui) {
        resume_after_consent(self);
        let p = pal();
        let full_h = ui.available_height();
        // ---- 대상
        let (target, live) = {
            let c = self.core.lock();
            let ctx = c.slidechat_ctx(self.sel);
            match ctx.selected {
                Some(i) => (format!("{} {} — {}", i + 1, tr(slidechat::type_name(&ctx.infos[i].ty)), ctx.infos[i].title), ctx.live == Some(i)),
                None => (String::new(), false),
            }
        };
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 8, bottom: 6 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::rich(tr("대상"), 11.5, Weight::Regular, p.muted));
                if target.is_empty() {
                    ui.add(egui::Label::new(theme::rich(tr("고른 순서 없음 — 큐시트에서 순서를 고르세요"), 11.5, Weight::Regular, p.muted)).truncate());
                } else {
                    if live {
                        live_tag(ui);
                    }
                    ui.add(egui::Label::new(theme::rich(format!("{} · {target}", tr("고른 순서")), 12.0, Weight::SemiBold, p.text)).truncate());
                }
            });
        });
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, p.line));
        let live_now = self.core.lock().slidechat_ctx(None).live;
        // ---- 대화 (카드)
        let input_h = 104.0;
        let list_h = (full_h - input_h - 40.0).max(80.0);
        let mut act: Option<(usize, &'static str)> = None;
        {
            let st = ST.lock();
            egui::ScrollArea::vertical().id_salt("slidechat-list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 6, bottom: 6 }).show(ui, |ui| {
                    if st.entries.is_empty() {
                        ui.add_space(8.0);
                        ui.label(theme::rich(tr("고칠 것을 말로 쓰세요. AI 가 바꿀 줄을 보여 주고, [적용] 을 눌러야 큐시트가 바뀝니다."), 11.5, Weight::Regular, p.muted));
                        ui.add_space(4.0);
                        for ex in ["3절 둘째 줄 '주의'를 '주님의'로", "후렴을 한 장 2줄로", "이 곡에 V1 V2 C 표시 달아", "다음 곡 키 A로"] {
                            ui.label(theme::rich(format!("· {}", tr(ex)), 11.5, Weight::Regular, p.text2));
                        }
                        ui.add_space(4.0);
                        ui.label(theme::rich(tr("송출 · 삭제는 말로 하지 않습니다. 송출 중인 순서는 큐시트에만 저장되고 지금 화면은 그대로입니다."), 11.0, Weight::Regular, p.muted));
                    }
                    for (k, e) in st.entries.iter().enumerate() {
                        entry_ui(ui, k, e, live_now, &mut act);
                        ui.add_space(8.0);
                    }
                });
            });
        }
        // ---- 입력칸
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, p.line));
        let mut submit_now = false;
        let mut apply_last = false;
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 6, bottom: 6 }).show(ui, |ui| {
            let id = Id::new("slidechat-input");
            let focused = ui.ctx().memory(|m| m.has_focus(id));
            // Enter = 보내기 (Shift+Enter = 줄바꿈). 글 상자가 Enter 를 먹기 전에 가져온다
            if focused && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt) {
                ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, .. })));
                if ST.lock().input.trim().is_empty() {
                    apply_last = true; // 빈 칸에서 Enter = 맨 아래 카드 [적용]
                } else {
                    submit_now = true;
                }
            }
            let busy = ST.lock().entries.iter().any(|e| matches!(e.state, State::Pending(_)));
            let mut st = ST.lock();
            let r = ui.add(egui::TextEdit::multiline(&mut st.input).id(id).desired_rows(2).desired_width(f32::INFINITY).hint_text(tr("고칠 것을 말로 쓰세요. 예: 후렴을 한 장 2줄로")));
            widgets::mark("slidechat-input", r.rect);
            drop(st);
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(theme::rich(tr("Enter 보내기 · Shift+Enter 줄바꿈"), 10.5, Weight::Regular, p.muted)).truncate()).on_hover_text(tr("송출 · 삭제는 말로 하지 않습니다"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.add(Btn::new(if busy { tr("만드는 중…") } else { tr("보내기") }).size(Size::Sm).enabled(!busy));
                    widgets::mark("slidechat-send", r.rect);
                    if r.clicked() {
                        submit_now = true;
                    }
                });
            });
        });
        if submit_now && !ST.lock().entries.iter().any(|e| matches!(e.state, State::Pending(_))) {
            let text = std::mem::take(&mut ST.lock().input);
            send(self, text.trim().to_string(), self.sel, false);
        }
        if apply_last {
            let last = ST.lock().entries.iter().rposition(|e| matches!(&e.state, State::Plan { card: Card::Ready, plan, .. } if !plan.is_empty()));
            if let Some(k) = last {
                act = Some((k, "apply"));
            }
        }
        if let Some((k, what)) = act {
            self.slidechat_act(k, what);
        }
    }

    fn slidechat_act(&mut self, k: usize, what: &str) {
        let e = ST.lock().entries.get(k).cloned();
        let Some(e) = e else { return };
        match what {
            "apply" => {
                let State::Plan { plan, .. } = &e.state else { return };
                let r = self.core.lock().slidechat_apply(plan);
                let card = match r {
                    Ok(m) => {
                        // 아래 편집칸이 같은 순서를 열고 있으면 그 사본도 새 글로 (입력하다 저장할 때 AI 편집이 덮이지 않게)
                        if let Some((eid, ev)) = &mut self.edit {
                            if let Some(ch) = plan.changes.iter().find(|c| !c.id.is_empty() && c.id == *eid) {
                                *ev = ch.after.clone();
                            }
                        }
                        self.core.lock().notify(tr_dyn(&m), "ok");
                        Card::Applied
                    }
                    Err(m) => Card::Failed(m),
                };
                if let Some(State::Plan { card: c, .. }) = ST.lock().entries.get_mut(k).map(|x| &mut x.state) {
                    *c = card;
                }
            }
            "cancel" => {
                if let Some(State::Plan { card: c, .. }) = ST.lock().entries.get_mut(k).map(|x| &mut x.state) {
                    *c = Card::Cancelled;
                }
            }
            "undo" => {
                self.core.lock().undo_items(false);
                if let Some(State::Plan { card: c, .. }) = ST.lock().entries.get_mut(k).map(|x| &mut x.state) {
                    *c = Card::Cancelled;
                }
            }
            "retry" | "api" => {
                ST.lock().entries.remove(k);
                send(self, e.say, e.sel, what == "api");
            }
            "say" => crate::say_ui::open_with(&e.say),
            "settings" => {
                crate::ai_ui::handle_menu("ai:settings");
            }
            _ => {}
        }
    }
}

fn live_tag(ui: &mut egui::Ui) {
    let p = pal();
    let g = ui.painter().layout_no_wrap(tr("송출 중"), theme::font(10.5, Weight::SemiBold), Color32::WHITE);
    let (r, _) = ui.allocate_exact_size(g.size() + egui::vec2(8.0, 4.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 3.0, p.live);
    ui.painter().galley(r.min + egui::vec2(4.0, 2.0), g, Color32::WHITE);
}

fn entry_ui(ui: &mut egui::Ui, k: usize, e: &Entry, live_now: Option<usize>, act: &mut Option<(usize, &'static str)>) {
    let p = pal();
    // 내 말 (오른쪽 정렬 말풍선 대신 흐린 바탕 한 줄 — 좁은 인스펙터에서 읽기 쉽게)
    egui::Frame::new().fill(theme::mix(p.panel2, 60.0, p.panel)).corner_radius(theme::cr(theme::Rad::Sm)).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&e.say).color(p.text)).wrap());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| ui.label(theme::rich(&e.at, 10.5, Weight::Regular, p.muted)));
        });
    });
    ui.add_space(4.0);
    let frame = egui::Frame::new().stroke(Stroke::new(1.0, p.line)).corner_radius(theme::cr(theme::Rad::Sm)).inner_margin(egui::Margin::symmetric(9, 7));
    match &e.state {
        State::Pending(engine) => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::rich(tr_args("고칠 것을 만드는 중 · {1}", &[engine]), 11.5, Weight::Regular, p.muted));
                });
            });
        }
        State::ToSay => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::rich(tr("순서 넣기 · 옮기기 · 복제 같은 큐시트 일은 '말로 시키기' 에서 합니다."), 11.5, Weight::Regular, p.text2));
                if ui.add(Btn::new(tr("말로 시키기로 열기")).size(Size::Sm)).clicked() {
                    *act = Some((k, "say"));
                }
            });
        }
        State::Error { msg, slow, no_way } => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(theme::rich(tr_dyn(msg), 11.5, Weight::Regular, p.text2)).wrap());
                ui.horizontal_wrapped(|ui| {
                    if *slow {
                        if ui.add(Btn::new(tr("다시")).size(Size::Sm)).clicked() {
                            *act = Some((k, "retry"));
                        }
                        if ui.add(Btn::new(tr("이번만 오픈라우터로")).size(Size::Sm)).clicked() {
                            *act = Some((k, "api"));
                        }
                    }
                    if *no_way && ui.add(Btn::new(tr("AI 설정 열기")).size(Size::Sm)).clicked() {
                        *act = Some((k, "settings"));
                    }
                });
            });
        }
        State::Plan { plan, via, notice, card } => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(n) = notice {
                    ui.add(egui::Label::new(theme::rich(tr_dyn(n), 10.5, Weight::Regular, p.muted)).wrap());
                    ui.add_space(2.0);
                }
                for ch in &plan.changes {
                    let is_live = ch.live || live_now == Some(ch.index);
                    let n = ch.diff.iter().filter(|d| d.kind == '+').count().max(ch.diff.iter().filter(|d| d.kind == '-').count());
                    ui.horizontal(|ui| {
                        if is_live {
                            live_tag(ui);
                        }
                        ui.add(egui::Label::new(theme::rich(format!("{} {}", ch.index + 1, ch.title), 13.0, Weight::SemiBold, p.text)).truncate());
                        ui.label(theme::rich(tr_args("· {1}곳", &[&n]), 11.0, Weight::Regular, p.muted));
                    });
                    if ch.slides.0 != ch.slides.1 {
                        ui.label(theme::rich(tr_args("슬라이드 {1} → {2}장", &[&ch.slides.0, &ch.slides.1]), 11.0, Weight::Regular, p.text2));
                    }
                    for l in &ch.labels {
                        ui.label(theme::rich(tr_dyn(l), 10.5, Weight::Regular, p.muted));
                    }
                    let mut last_at = String::new();
                    for d in ch.diff.iter().filter(|d| d.kind != '=').take(16) {
                        if d.at != last_at {
                            ui.label(theme::rich(&d.at, 10.5, Weight::Regular, p.muted));
                            last_at = d.at.clone();
                        }
                        let text = if d.text.is_empty() { tr("— 장 나눔 —") } else { d.text.clone() };
                        let (rt, fill) = if d.kind == '-' {
                            (RichText::new(format!("−  {text}")).color(p.muted).strikethrough(), Color32::TRANSPARENT)
                        } else {
                            (RichText::new(format!("+  {text}")).color(theme::strong_text()), theme::mix(p.sel, 70.0, p.panel))
                        };
                        egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(4, 1)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(rt).wrap());
                        });
                    }
                    for n in &ch.notes {
                        ui.label(theme::rich(tr_dyn(n), 11.0, Weight::Regular, p.text2));
                    }
                    if is_live {
                        ui.add(egui::Label::new(theme::rich(tr("지금 화면은 바뀌지 않습니다. 큐시트에만 저장되고, 이 순서를 다시 보낼 때부터 나옵니다."), 10.5, Weight::Regular, p.muted)).wrap());
                    }
                    ui.add_space(4.0);
                }
                for a in &plan.asks {
                    ui.add(egui::Label::new(RichText::new(a).color(p.text)).wrap());
                }
                for r in &plan.rejected {
                    ui.add(egui::Label::new(theme::rich(format!("· {}", tr_dyn(r)), 11.0, Weight::Regular, p.text2)).wrap());
                }
                if plan.changes.is_empty() && !plan.rejected.is_empty() {
                    ui.label(theme::rich(tr("아무것도 바꾸지 않았습니다."), 10.5, Weight::Regular, p.muted));
                }
                if plan.asks.iter().any(|a| a.contains("말로 시키기")) && ui.add(Btn::new(tr("말로 시키기로 열기")).size(Size::Sm)).clicked() {
                    *act = Some((k, "say"));
                }
                ui.add(egui::Label::new(theme::rich(via.label(), 10.0, Weight::Regular, p.muted)).truncate());
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    match card {
                        Card::Ready if !plan.changes.is_empty() => {
                            let live = plan.changes.iter().any(|c| c.live || live_now == Some(c.index));
                            let b = if live { Btn::new(tr("큐시트에만 적용")).size(Size::Sm) } else { Btn::new(tr("적용")).kbd("Enter").size(Size::Sm).kind(Kind::Primary) };
                            let r = ui.add(b);
                            widgets::mark(&format!("slidechat-apply-{k}"), r.rect);
                            if r.clicked() {
                                *act = Some((k, "apply"));
                            }
                            if ui.add(Btn::new(tr("취소")).size(Size::Sm)).clicked() {
                                *act = Some((k, "cancel"));
                            }
                        }
                        Card::Applied => {
                            ui.label(theme::rich(tr("적용함"), 11.0, Weight::SemiBold, p.text2));
                            if ui.add(Btn::new(tr("되돌리기")).icon("undo-2").size(Size::Sm)).clicked() {
                                *act = Some((k, "undo"));
                            }
                        }
                        Card::Cancelled => {
                            ui.label(theme::rich(tr("적용하지 않음"), 11.0, Weight::Regular, p.muted));
                        }
                        Card::Failed(m) => {
                            ui.add(egui::Label::new(theme::rich(tr_dyn(m), 11.0, Weight::Regular, p.text2)).wrap());
                            if ui.add(Btn::new(tr("다시 묻기")).size(Size::Sm)).clicked() {
                                *act = Some((k, "retry"));
                            }
                        }
                        _ => {}
                    }
                });
            });
        }
    }
}

#[cfg(test)]
pub(crate) fn test_entries() -> Vec<String> {
    ST.lock()
        .entries
        .iter()
        .map(|e| match &e.state {
            State::Pending(_) => "pending".to_string(),
            State::ToSay => "tosay".to_string(),
            State::Error { msg, .. } => format!("error:{msg}"),
            State::Plan { plan, card, .. } => format!("plan:{}:{}:{:?}", plan.changes.len(), plan.rejected.len(), card),
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn test_act(app: &mut App, k: usize, what: &'static str) {
    app.slidechat_act(k, what);
}
