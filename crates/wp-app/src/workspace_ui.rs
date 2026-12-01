//! 자유 패널 배치(도킹) UI — 2.0.8 전문가 맥 뼈대(0px 둥글기 · 1px 구분선 · 고정 컨트롤 막대) 위에
//! 탭 끌기(5방향 놓을 자리) · 틈 크기 조절 · 접기 · 창 안/별도 OS 창 떼어 띄우기 · 잠금 · 작업공간 저장 · 송출 필수 보호를 얹는다.
use crate::app::{Act, App, Snap};
use crate::icons;
use crate::menubar;
use crate::theme::{self, Weight, alpha, pal};
use crate::widgets::{self, Btn, Kind, Size};
use eframe::egui::{self, Align, Align2, Color32, Id, Layout, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, Vec2};
use serde_json::{json, Value};
use std::collections::HashSet;
use wp_core::i18n::{tr, tr_args};
use wp_core::workspace::{Node, Pane, Workspace};

/// 단축키 기본값 (설정 shortcuts.workspace*)
pub(crate) const LOCK_KEY: &str = "Ctrl+Alt+L";
pub(crate) const RESET_KEY: &str = "Ctrl+Alt+0";
pub(crate) const SAVE_KEY: &str = "Ctrl+Alt+S";
pub(crate) const MANAGE_KEY: &str = "Ctrl+Alt+W";

pub struct WorkspaceUi {
    pub open: bool,
    pub focus_save_name: bool,
    pub state: Workspace,
    #[cfg(test)]
    pub(crate) observed: std::collections::BTreeMap<String, Rect>,
    name: String,
    persisted: Value,
    pending: Option<(Pane, Pane, u8)>,
    float: Option<(Pane, bool)>,
    float_group: Option<(Pane, bool)>,
    set_os: Option<(Pane, bool)>,
    merge_group: Option<(Pane, Pane)>,
    toggle_pane: Option<Pane>,
    targets: Vec<Pane>,
    /// 별도 OS 창으로 이미 초기 위치·크기를 넘긴 묶음 (0179bae 깜빡임 방지: 처음 한 번만 위치·크기 지정)
    os_spawned: HashSet<Pane>,
    /// 마지막으로 반영한 외부 탭 설정 (시험 · 메뉴에서 바꿀 때만 따라간다)
    last_side_tab: String,
    last_drawer_tab: String,
    last_viewers_ratio: Option<f32>,
}

impl WorkspaceUi {
    pub fn new(s: &Value) -> Self {
        let state = Workspace::load(s);
        let persisted = serde_json::to_value(&state).unwrap();
        let last_drawer_tab = s["rsProLayout"]["drawerTab"].as_str().unwrap_or("basket").to_string();
        Self {
            open: false,
            focus_save_name: false,
            #[cfg(test)]
            observed: Default::default(),
            state,
            name: String::new(),
            persisted,
            pending: None,
            float: None,
            float_group: None,
            set_os: None,
            merge_group: None,
            toggle_pane: None,
            targets: Vec::new(),
            os_spawned: HashSet::new(),
            last_side_tab: String::new(),
            last_drawer_tab,
            last_viewers_ratio: None,
        }
    }
}

/// 노드가 단일 패널이면 그 패널을 돌려준다
fn single_pane(n: &Node) -> Option<Pane> {
    match n {
        Node::Pane(p) => Some(*p),
        Node::Tabs { panes, .. } if panes.len() == 1 => Some(panes[0]),
        _ => None,
    }
}

/// 기본 '보기' 한 쌍 (왼쪽 다음 | 오른쪽 송출 중) 인가
fn is_paired_viewers(n: &Node) -> bool {
    matches!(
        n,
        Node::Split { horizontal: true, a, b, .. }
            if single_pane(a) == Some(Pane::Preview) && single_pane(b) == Some(Pane::Live)
    )
}

/// 이 노드가 '바구니 | 예배 시간표' 아래 서랍 묶음인가
fn is_drawer_group(panes: &[Pane]) -> bool {
    panes.contains(&Pane::Basket) && panes.contains(&Pane::Timeline)
}

/// 이 노드가 왼쪽 큐시트 판 묶음인가
fn is_side_group(panes: &[Pane]) -> bool {
    panes.contains(&Pane::Cue)
}

/// 이 노드가 오른쪽 인스펙터 묶음인가
fn is_inspector_group(panes: &[Pane]) -> bool {
    panes.contains(&Pane::Quick) || panes.contains(&Pane::Ai)
}

/// 5방향 놓을 자리 계산. LIVE 가 끼어 있으면 가운데(4: 탭 합치기)를 제외해 가려짐을 막는다
fn drop_side(rect: Rect, pos: Pos2, allow_center: bool) -> u8 {
    let x = ((pos.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let y = ((pos.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
    if allow_center && x > 0.25 && x < 0.75 && y > 0.25 && y < 0.75 {
        4
    } else if x.min(1.0 - x) < y.min(1.0 - y) {
        if x < 0.5 { 0 } else { 1 }
    } else if y < 0.5 {
        2
    } else {
        3
    }
}

/// 놓을 자리 미리보기(무채색 밝은 초점선 + 가운데 5방향 나침반) — 빨강(송출 중)·노랑(다음)을 침범하지 않는다
fn paint_drop_overlay(ui: &egui::Ui, rect: Rect, side: u8, allow_center: bool) {
    let p = pal();
    let pt = ui.painter();
    let mut hl = rect;
    match side {
        0 => hl.max.x = rect.center().x,
        1 => hl.min.x = rect.center().x,
        2 => hl.max.y = rect.center().y,
        3 => hl.min.y = rect.center().y,
        _ => {}
    }
    let hl = hl.shrink(1.5);
    pt.rect_filled(hl, 0.0, alpha(p.focus, if side == 4 { 0.14 } else { 0.11 }));
    pt.rect_stroke(hl, 0.0, Stroke::new(theme::LINE_EMPH, p.focus), StrokeKind::Inside);

    // 가운데 5방향(또는 LIVE 보호 시 4방향) 나침반
    if rect.width() >= 90.0 && rect.height() >= 84.0 {
        let c = rect.center();
        let sz = 20.0;
        let gap = 3.0;
        let step = sz + gap;
        let cells: [(u8, Vec2, &str); 5] = [
            (2, Vec2::new(0.0, -step), "위"),
            (0, Vec2::new(-step, 0.0), "왼"),
            (4, Vec2::ZERO, "탭"),
            (1, Vec2::new(step, 0.0), "오"),
            (3, Vec2::new(0.0, step), "아래"),
        ];
        for (k, off, lbl) in cells {
            if k == 4 && !allow_center {
                continue;
            }
            let r = Rect::from_center_size(c + off, Vec2::splat(sz));
            let on = k == side;
            let bg = if on { p.focus } else { alpha(p.sunken, 0.92) };
            let fg = if on { p.edge } else { p.muted };
            let bd = if on { p.focus } else { p.line2 };
            pt.rect_filled(r, theme::cr(theme::Rad::Md), bg);
            pt.rect_stroke(r, theme::cr(theme::Rad::Md), Stroke::new(1.0, bd), StrokeKind::Inside);
            pt.text(r.center(), Align2::CENTER_CENTER, tr(lbl), theme::font(9.5, Weight::SemiBold), fg);
        }
    }
}

/// 끄는 중인 탭 이름표(커서 옆)
fn paint_drag_ghost(ctx: &egui::Context, pos: Pos2, label: &str) {
    let p = pal();
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("dock-drag-ghost"));
    let pt = ctx.layer_painter(layer);
    let g = pt.layout_no_wrap(label.to_string(), theme::font(11.5, Weight::SemiBold), p.text);
    let r = Rect::from_min_size(pos + Vec2::new(12.0, 10.0), Vec2::new(g.size().x + 16.0, 24.0));
    pt.rect_filled(r, theme::cr(theme::Rad::Md), p.bar);
    pt.rect_stroke(r, theme::cr(theme::Rad::Md), Stroke::new(1.0, p.line2), StrokeKind::Inside);
    pt.galley(Pos2::new(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, p.text);
}

/// 접힌 좌·우 판 손잡이 (10px 띠 + 가운데 삼각형, 누르면 true)
fn paint_edge_handle(ui: &mut egui::Ui, rect: Rect, id_str: &str, left: bool, tip: &str) -> bool {
    let p = pal();
    let resp = ui.interact(rect, Id::new((id_str, "dock-handle")), Sense::click()).on_hover_text(tip);
    widgets::mark(id_str, rect);
    let pt = ui.painter();
    pt.rect_filled(rect, 0.0, if resp.hovered() { p.hover } else { p.head });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let c = rect.center();
    pt.vline(c.x, egui::Rangef::new(c.y - 20.0, c.y - 7.0), Stroke::new(2.0, p.muted2));
    pt.vline(c.x, egui::Rangef::new(c.y + 7.0, c.y + 20.0), Stroke::new(2.0, p.muted2));
    let d = if left { 1.0 } else { -1.0 };
    let tri = vec![
        Pos2::new(c.x - 2.0 * d, c.y - 4.0),
        Pos2::new(c.x + 2.5 * d, c.y),
        Pos2::new(c.x - 2.0 * d, c.y + 4.0),
    ];
    pt.add(egui::Shape::convex_polygon(tri, if resp.hovered() { p.text } else { p.muted }, Stroke::NONE));
    resp.clicked()
}

/// 위·아래 분할 안의 '보기 | 본문' 비율을 rsProLayout.viewers 와 동기화
fn sync_viewers_ratio(n: &mut Node, want: f32) {
    match n {
        Node::Split { horizontal: false, ratio, a, b } if is_paired_viewers(a) && single_pane(b) == Some(Pane::Main) => {
            *ratio = want.clamp(0.25, 0.8);
        }
        Node::Split { a, b, .. } => {
            sync_viewers_ratio(a, want);
            sync_viewers_ratio(b, want);
        }
        _ => {}
    }
}

/// 컨트롤 막대 작업공간 메뉴 + 자물쇠 상태에 쓰는 잠금 토글 · 기본 복원 · 슬롯 전환
impl App {
    pub(crate) fn workspace_toggle_lock(&mut self) {
        self.workspace.state.locked = !self.workspace.state.locked;
        let msg = if self.workspace.state.locked {
            tr("배치를 잠갔습니다. 탭 끌기 · 크기 조절이 막힙니다.")
        } else {
            tr("배치 잠금을 풀었습니다. 패널 탭을 끌어 자유롭게 옮길 수 있습니다.")
        };
        self.core.lock().notify(msg, "info");
        self.workspace_persist_now();
    }

    pub(crate) fn workspace_reset_default(&mut self) {
        self.workspace.state.reset_default();
        self.workspace.os_spawned.clear();
        self.core.lock().settings.update(|s| {
            s["rsProLayout"] = json!({});
        });
        self.workspace.last_viewers_ratio = None;
        self.core.lock().notify(tr("기본 배치로 되돌렸습니다."), "ok");
        self.workspace_persist_now();
    }

    pub(crate) fn workspace_select(&mut self, id: &str) {
        self.workspace.state.select(id);
        self.workspace.os_spawned.clear();
        // 새 프리셋 선택 시 rsProLayout 의 강제 접기 플래그 정리
        self.core.lock().settings.update(|s| {
            if let Some(o) = s["rsProLayout"].as_object_mut() {
                o.remove("side");
                o.remove("inspector");
                o.remove("timeline");
                o.remove("viewers");
                o.remove("drawerFloat");
            }
        });
        self.workspace.last_viewers_ratio = None;
        let name = self.workspace.state.active_name();
        self.core.lock().notify(tr_args("배치를 바꿨습니다: {1}", &[&name]), "ok");
        self.workspace_persist_now();
    }

    pub(crate) fn workspace_select_slot(&mut self, slot: usize) {
        if let Some(name) = self.workspace.state.select_slot(slot) {
            self.workspace.os_spawned.clear();
            self.core.lock().settings.update(|s| {
                if let Some(o) = s["rsProLayout"].as_object_mut() {
                    o.remove("side");
                    o.remove("inspector");
                    o.remove("timeline");
                    o.remove("viewers");
                    o.remove("drawerFloat");
                }
            });
            self.workspace.last_viewers_ratio = None;
            self.core.lock().notify(tr_args("배치를 바꿨습니다: {1}", &[&name]), "ok");
            self.workspace_persist_now();
        }
    }

    /// 예배당 화면을 켤 때 자동 잠금 옵션이 켜져 있으면 배치를 잠근다 (Q4 추천안 B)
    pub(crate) fn workspace_on_output_started(&mut self) {
        if self.workspace.state.auto_lock_on_output && !self.workspace.state.locked {
            self.workspace.state.locked = true;
            self.core.lock().notify(tr("예배당 화면을 켜서 배치를 자동으로 잠갔습니다 (Ctrl+Alt+L 로 해제)."), "info");
            self.workspace_persist_now();
        }
    }

    pub(crate) fn workspace_persist_now(&mut self) {
        let value = serde_json::to_value(&self.workspace.state).unwrap();
        if value != self.workspace.persisted {
            let mut c = self.core.lock();
            c.settings.update(|s| s["rsWorkspace"] = value.clone());
            self.workspace.persisted = value;
        }
    }

    /// 컨트롤 막대의 작업공간 펼침 메뉴
    pub(crate) fn workspace_popup_menu(&mut self, resp: &egui::Response) {
        let active = self.workspace.state.active.clone();
        let locked = self.workspace.state.locked;
        let saved: Vec<(String, String)> = self.workspace.state.saved.iter().map(|s| (s.id.clone(), s.name.clone())).collect();
        let st = json!({ "shortcuts": self.core.lock().settings.get()["shortcuts"].clone() });
        let sk = |id: &str, d: &str| crate::keys::label(&st, id, d);
        let mut pick_id: Option<String> = None;
        let mut do_save = false;
        let mut do_lock = false;
        let mut do_reset = false;
        let mut do_manage = false;
        egui::Popup::menu(resp).frame(menubar::drop_frame()).gap(2.0).show(|ui| {
            ui.set_min_width(236.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            menubar::head(ui, &tr("기본 배치"));
            for (idx, (id, name)) in Workspace::BUILTINS.iter().enumerate() {
                let k = format!("Ctrl+Alt+{}", idx + 1);
                if menubar::item_row(ui, None, &tr(name), &k, Some(active == *id)).clicked() {
                    pick_id = Some((*id).to_string());
                    ui.close();
                }
            }
            if !saved.is_empty() {
                menubar::sep(ui);
                menubar::head(ui, &tr("내가 저장한 배치"));
                for (i, (id, name)) in saved.iter().enumerate() {
                    let slot = Workspace::BUILTINS.len() + i + 1;
                    let k = if slot <= 9 { format!("Ctrl+Alt+{slot}") } else { String::new() };
                    if menubar::item_row(ui, None, name, &k, Some(active == *id)).clicked() {
                        pick_id = Some(id.clone());
                        ui.close();
                    }
                }
            }
            menubar::sep(ui);
            if menubar::item_row(ui, Some("save"), &tr("현재 배치 저장…"), &sk("workspaceSave", SAVE_KEY), None).clicked() {
                do_save = true;
                ui.close();
            }
            if menubar::item_row(ui, Some("lock"), &tr("배치 잠금"), &sk("workspaceLock", LOCK_KEY), Some(locked)).clicked() {
                do_lock = true;
                ui.close();
            }
            if menubar::item_row(ui, Some("rotate-ccw"), &tr("기본 배치로 되돌리기"), &sk("workspaceReset", RESET_KEY), None).clicked() {
                do_reset = true;
                ui.close();
            }
            menubar::sep(ui);
            if menubar::item_row(ui, Some("columns-2"), &tr("작업공간 · 패널 관리…"), &sk("workspaceManage", MANAGE_KEY), None).clicked() {
                do_manage = true;
                ui.close();
            }
        });
        if let Some(id) = pick_id {
            self.workspace_select(&id);
        }
        if do_save {
            self.workspace.open = true;
            self.workspace.focus_save_name = true;
        }
        if do_lock {
            self.workspace_toggle_lock();
        }
        if do_reset {
            self.workspace_reset_default();
        }
        if do_manage {
            self.workspace.open = true;
        }
    }

    /// '배치 · 작업공간' 관리 창 (보기 → 배치 · Ctrl+Alt+W · Ctrl+Alt+S)
    pub(crate) fn workspace_window(&mut self, ctx: &egui::Context) {
        let mut open = self.workspace.open;
        if !open {
            return;
        }
        let preview_mode = self.core.lock().settings.get()["previewMode"].as_bool().unwrap_or(true);
        let mut action_select: Option<String> = None;
        let mut action_save: Option<String> = None;
        let mut action_delete: Option<String> = None;
        let mut action_up: Option<String> = None;
        let mut action_reset = false;
        let mut action_toggle_pane: Option<Pane> = None;
        let mut changed = false;

        crate::widgets_win::window(ctx, "workspace", tr("작업공간 · 배치 관리"), [500.0, 500.0])
            .open(&mut open)
            .resizable(true)
            .show(ctx, |ui| {
                let p = pal();
                crate::widgets::muted(
                    ui,
                    &tr("패널 탭을 끌어 위·아래·양옆으로 나누거나 탭으로 합치고, 둘째 모니터로 떼어 띄울 수 있습니다."),
                );
                ui.add_space(8.0);

                // ---- 기본 제공 배치 3종
                ui.label(theme::ty(tr("기본 배치 (Ctrl+Alt+1~3)"), theme::Type::SmallStrong, p.text));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (idx, (id, name)) in Workspace::BUILTINS.iter().enumerate() {
                        let on = self.workspace.state.active == *id;
                        let r = ui.add(Btn::new(format!("{}  (Ctrl+Alt+{})", tr(name), idx + 1)).size(Size::Sm).selected(on));
                        widgets::mark(&format!("ws-builtin-{id}"), r.rect);
                        if r.clicked() {
                            action_select = Some((*id).to_string());
                        }
                    }
                });

                ui.add_space(10.0);
                // ---- 현재 배치 이름으로 저장
                ui.label(theme::ty(tr("현재 배치 저장"), theme::Type::SmallStrong, p.text));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.workspace.name)
                            .hint_text(tr("예: 주일 2부 (듀얼 모니터) · 금요 철야"))
                            .desired_width((ui.available_width() - 108.0).max(160.0)),
                    );
                    widgets::mark("ws-save-input", edit.rect);
                    if std::mem::take(&mut self.workspace.focus_save_name) {
                        edit.request_focus();
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let btn = ui.add_enabled(!self.workspace.name.trim().is_empty(), Btn::new(tr("저장")).kind(Kind::Primary).size(Size::Md));
                    widgets::mark("ws-save-btn", btn.rect);
                    if (btn.clicked() || enter) && !self.workspace.name.trim().is_empty() {
                        action_save = Some(self.workspace.name.trim().to_string());
                        self.workspace.name.clear();
                    }
                });

                // ---- 내가 저장한 배치 목록
                if !self.workspace.state.saved.is_empty() {
                    ui.add_space(8.0);
                    ui.label(theme::ty(tr("저장한 배치"), theme::Type::SmallStrong, p.text));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().id_salt("ws-saved-list").max_height(110.0).show(ui, |ui| {
                        for (i, s) in self.workspace.state.saved.iter().enumerate() {
                            let on = self.workspace.state.active == s.id;
                            let slot = Workspace::BUILTINS.len() + i + 1;
                            ui.horizontal(|ui| {
                                let label = if slot <= 9 {
                                    format!("{}  (Ctrl+Alt+{slot})", s.name)
                                } else {
                                    s.name.clone()
                                };
                                let r = ui.add(Btn::new(label).size(Size::Sm).selected(on));
                                widgets::mark(&format!("ws-saved-{}", s.id), r.rect);
                                if r.clicked() {
                                    action_select = Some(s.id.clone());
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(Btn::icon_only("trash-2").size(Size::Sm).tooltip(tr("저장한 배치 지우기"))).clicked() {
                                        action_delete = Some(s.id.clone());
                                    }
                                    if i > 0 && ui.add(Btn::icon_only("arrow-up").size(Size::Sm).tooltip(tr("위로"))).clicked() {
                                        action_up = Some(s.id.clone());
                                    }
                                });
                            });
                        }
                    });
                }

                ui.add_space(10.0);
                // ---- 잠금 옵션
                ui.separator();
                ui.add_space(6.0);
                let mut locked = self.workspace.state.locked;
                let lock_cb = ui.checkbox(&mut locked, tr("배치 잠금 — 예배 중 탭 끌기 · 크기 조절 · 닫기 막기 (Ctrl+Alt+L)"));
                widgets::mark("ws-lock-cb", lock_cb.rect);
                if lock_cb.changed() {
                    self.workspace.state.locked = locked;
                    changed = true;
                }
                let mut auto_lock = self.workspace.state.auto_lock_on_output;
                let auto_cb = ui.checkbox(&mut auto_lock, tr("예배당 화면을 켜면 자동으로 배치 잠그기"));
                widgets::mark("ws-autolock-cb", auto_cb.rect);
                if auto_cb.changed() {
                    self.workspace.state.auto_lock_on_output = auto_lock;
                    changed = true;
                }

                // ---- 패널 보이기 · 숨기기 (LIVE · 미리보기 보호 규칙 명시)
                ui.add_space(8.0);
                ui.label(theme::ty(tr("패널 보이기 · 숨기기 (송출 중 화면은 항상 보입니다)"), theme::Type::SmallStrong, p.text));
                ui.add_space(4.0);
                let locked_now = self.workspace.state.locked;
                egui::Grid::new("ws-panes-grid").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
                    for (idx, pane) in Pane::ALL_WITH_OPTIONAL.iter().copied().enumerate() {
                        let mut vis = self.workspace.state.visible(pane);
                        let protected = pane.is_protected(preview_mode);
                        let label = if pane == Pane::Live {
                            format!("{} ({})", tr(pane.title()), tr("고정"))
                        } else if pane == Pane::SceneBar {
                            format!("{} ({})", tr(pane.title()), tr("독립"))
                        } else {
                            tr(pane.title())
                        };
                        let enabled = !locked_now && !(vis && protected);
                        let cb = ui.add_enabled(enabled, egui::Checkbox::new(&mut vis, label));
                        if pane == Pane::Live {
                            cb.on_disabled_hover_text(tr("송출 중(LIVE) 화면은 예배 안전을 위해 숨길 수 없습니다."));
                        } else if pane == Pane::Preview && preview_mode {
                            cb.on_disabled_hover_text(tr("미리보기 모드에서는 '다음' 화면을 숨길 수 없습니다."));
                        } else if cb.changed() {
                            action_toggle_pane = Some(pane);
                        }
                        if idx % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let rb = ui.add(Btn::new(tr("기본 배치로 되돌리기 (Ctrl+Alt+0)")).icon("rotate-ccw").size(Size::Md));
                    widgets::mark("ws-reset-btn", rb.rect);
                    if rb.clicked() {
                        action_reset = true;
                    }
                });
            });

        self.workspace.open = open;
        if let Some(id) = action_select {
            self.workspace_select(&id);
        }
        if let Some(name) = action_save {
            self.workspace.state.save_as(&name);
            self.core.lock().notify(tr_args("현재 배치를 '{1}'(으)로 저장했습니다.", &[&name]), "ok");
            changed = true;
        }
        if let Some(id) = action_delete {
            self.workspace.state.delete(&id);
            changed = true;
        }
        if let Some(id) = action_up {
            self.workspace.state.move_up(&id);
            changed = true;
        }
        if let Some(p) = action_toggle_pane {
            self.workspace.state.toggle_with_preview(p, preview_mode);
            changed = true;
        }
        if action_reset {
            self.workspace_reset_default();
            changed = false;
        }
        if changed {
            self.workspace_persist_now();
        }
    }

    /// 주 화면 도킹 배치 (App::ui_body 가 위 컨트롤 막대 · 아래 상태 줄 사이에 부른다)
    pub(crate) fn dock_layout(&mut self, ui: &mut egui::Ui, s: &Snap, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        crate::prolayout_ui::LAST_W.store(ctx.content_rect().width() as u32, std::sync::atomic::Ordering::Relaxed);
        // 바로 송출에서 '이번만 둘 다' 는 미리보기 모드로 돌아오면 지운다 (원래 고른 방식으로)
        if !self.core.lock().direct_mode() {
            self.viewer_direct_both = false;
        }

        // 1. 메뉴 AI → 'AI 채팅으로 슬라이드 고치기' 요청 반영
        if crate::slidechat_ui::take_open() || crate::slidechat_ui::wants_open() {
            if !self.pro_inspector_visible() {
                self.pro_toggle_inspector();
            }
            self.workspace.state.reveal(Pane::Ai);
        }

        // 2. 점검용 --ins-tab sources|stage|media|ai (처음 한 번)
        let cli_done = Id::new("dock-cli-ins-applied");
        if !ctx.data(|d| d.get_temp::<bool>(cli_done)).unwrap_or(false) {
            ctx.data_mut(|d| d.insert_temp(cli_done, true));
            if let Some(tab) = std::env::args().position(|x| x == "--ins-tab").and_then(|i| std::env::args().nth(i + 1)) {
                let p = match tab.as_str() {
                    "sources" => Some(Pane::Sources),
                    "stage" => Some(Pane::Stage),
                    "media" => Some(Pane::Media),
                    "ai" => Some(Pane::Ai),
                    _ => None,
                };
                if let Some(p) = p {
                    self.workspace.state.reveal(p);
                }
            }
        }

        // 3. 외부(Ctrl+B · 테스트 cue_ui::set_side_tab)에서 side_tab 이 바뀌면 도킹 활성 탭도 동기화
        let cur_side = crate::cue_ui::side_tab(&ctx);
        if cur_side != self.workspace.last_side_tab {
            self.workspace.last_side_tab = cur_side.clone();
            let want = match cur_side.as_str() {
                "books" => Some(Pane::Books),
                "library" => Some(Pane::Library),
                "cue" => Some(Pane::Cue),
                _ => None,
            };
            if let Some(p) = want {
                if self.workspace.state.group(Pane::Cue).is_some_and(|g| g.contains(p)) {
                    self.workspace.state.reveal(p);
                }
            }
        }

        // 4. 외부(테스트 rsProLayout.drawerTab)가 바뀌면 Basket | Timeline 활성 탭 동기화
        let cur_drawer = self.core.lock().settings.get()["rsProLayout"]["drawerTab"].as_str().unwrap_or("basket").to_string();
        if cur_drawer != self.workspace.last_drawer_tab {
            self.workspace.last_drawer_tab = cur_drawer.clone();
            let p = if cur_drawer == "timeline" { Pane::Timeline } else { Pane::Basket };
            if self.workspace.state.group(Pane::Basket).is_some_and(|g| g.contains(p)) {
                self.workspace.state.reveal(p);
            }
        }

        // 5. 외부(테스트 rsProLayout.viewers = 0.3 등)가 바뀌면 보기/본문 세로 분할 비율 동기화 (옛 rsWorkspace 저장값은 건드리지 않음)
        let cur_vr = self.core.lock().settings.get()["rsProLayout"]["viewers"].as_f64().map(|v| v as f32);
        if cur_vr != self.workspace.last_viewers_ratio {
            self.workspace.last_viewers_ratio = cur_vr;
            if let (Some(r), Some(n)) = (cur_vr, self.workspace.state.layout.as_mut()) {
                sync_viewers_ratio(n, r);
                self.workspace.persisted = serde_json::to_value(&self.workspace.state).unwrap();
            }
        }

        // 6. CentralPanel 안에 도킹 트리 그리기 (0px 둥글기 · 1px 구분선)
        let p = pal();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.panel).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                self.workspace_content(ui, s, acts);
            });

        // 알림 상자가 아래 서랍을 덮지 않게 높이 기록
        let bottom_h = if self.pro_timeline_visible() && !self.drawer_floating() { 150.0 } else { 24.0 };
        ctx.data_mut(|d| d.insert_temp(Id::new("pro-bottom-h"), bottom_h));
    }

    pub(crate) fn workspace_content(&mut self, ui: &mut egui::Ui, s: &Snap, acts: &mut Vec<Act>) {
        #[cfg(test)]
        self.workspace.observed.clear();
        self.workspace.targets = Pane::ALL_WITH_OPTIONAL
            .into_iter()
            .filter(|p| self.workspace.state.visible(*p))
            .collect();

        let screen = ui.ctx().content_rect();
        let rect = ui.available_rect_before_wrap();
        let mut layout = self.workspace.state.layout.take();
        if let Some(n) = &mut layout {
            self.workspace_node(ui, rect, n, s, acts, 1, false, true);
        } else {
            ui.label(tr("표시된 패널이 없습니다. '작업공간 · 배치 관리'에서 기본 배치로 되돌리세요."));
        }
        self.workspace.state.layout = layout;
        ui.allocate_rect(rect, Sense::hover());

        // 드래그 중인 탭 고스트 + 메인 창 바깥으로 끌어 놓으면 별도 OS 창 승격 (Q1 추천안 C)
        if !self.workspace.state.locked {
            if let Some(payload) = egui::DragAndDrop::payload::<Pane>(ui.ctx()) {
                let pane = *payload;
                if let Some(pos) = ui.ctx().pointer_latest_pos() {
                    paint_drag_ghost(ui.ctx(), pos, &tr(pane.title()));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    let outside = !screen.shrink(2.0).contains(pos);
                    if outside && ui.input(|i| i.pointer.any_released()) {
                        if let Some(p) = egui::DragAndDrop::take_payload::<Pane>(ui.ctx()) {
                            self.workspace.float = Some((*p, true));
                        }
                    }
                }
            }
        }

        // 지연된 도킹 동작 적용
        let preview_mode = s.preview_mode;
        if let Some(p) = self.workspace.toggle_pane.take() {
            self.workspace.state.toggle_with_preview(p, preview_mode);
        }
        if let Some((p, t, side)) = self.workspace.pending.take() {
            self.workspace.state.move_to(p, t, side);
        }
        if let Some((p, os_win)) = self.workspace.float.take() {
            if os_win {
                self.workspace.state.float_os(p);
            } else {
                self.workspace.state.float(p);
            }
        }
        if let Some((p, os_win)) = self.workspace.float_group.take() {
            if os_win {
                self.workspace.state.float_group_os(p);
            } else {
                self.workspace.state.float_group(p);
            }
        }
        if let Some((p, os_win)) = self.workspace.set_os.take() {
            self.workspace.os_spawned.remove(&p);
            self.workspace.state.set_floating_os(p, os_win);
        }
        if let Some((p, t)) = self.workspace.merge_group.take() {
            self.workspace.state.merge_group(p, t);
        }

        // 떠 있는 창들 (창 안 상자 + 별도 OS 창 하이브리드)
        self.render_floating_windows(ui.ctx(), s, acts);

        // 바뀐 배치를 settings["rsWorkspace"] 에만 저장 (유휴 프레임에서는 건드리지 않음)
        let value = serde_json::to_value(&self.workspace.state).unwrap();
        if value != self.workspace.persisted {
            let mut c = self.core.lock();
            c.settings.update(|s| s["rsWorkspace"] = value.clone());
            self.workspace.persisted = value;
        }
    }

    /// 떠 있는 묶음 그리기: os_window == false → 창 안 떠 있는 상자, os_window == true → 둘째 모니터 별도 OS 창
    fn render_floating_windows(&mut self, ctx: &egui::Context, s: &Snap, acts: &mut Vec<Act>) {
        let screen = ctx.content_rect();
        let locked = self.workspace.state.locked;
        for f in self.workspace.state.floating.clone() {
            let mut attach = false;
            let mut attach_force = false;
            let mut switch_os: Option<bool> = None;
            let mut node = f.node();
            let def_size = f.size.unwrap_or([560.0, 420.0]);
            let title = format!("{} — {}", tr(f.pane.title()), tr("워십프리젠터"));

            let geometry = if f.os_window && !cfg!(test) {
                // 별도 OS 창 (둘째 모니터): 처음 한 번만 위치·크기를 넘겨 0179bae 깜빡임을 막는다
                let mut builder = egui::ViewportBuilder::default().with_title(title);
                if !self.workspace.os_spawned.contains(&f.pane) {
                    let sz = [def_size[0].clamp(260.0, 3840.0), def_size[1].clamp(180.0, 2160.0)];
                    builder = builder.with_inner_size(sz);
                    if let Some(pos) = f.position {
                        if pos[0].abs() < 16000.0 && pos[1].abs() < 16000.0 {
                            builder = builder.with_position(pos);
                        }
                    }
                    self.workspace.os_spawned.insert(f.pane);
                }
                let mut geo = None;
                ctx.show_viewport_immediate(
                    egui::ViewportId::from_hash_of(("workspace-os", format!("{:?}", f.pane))),
                    builder,
                    |vctx, _| {
                        let p = pal();
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new().fill(p.panel).inner_margin(Margin::ZERO))
                            .show(vctx, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                // 상단 작은 도구 띠: 제자리에 붙이기 · 창 안으로
                                let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::HEAD_H), Sense::hover());
                                ui.painter().rect_filled(hr, 0.0, p.bar);
                                ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0, p.edge));
                                ui.scope_builder(UiBuilder::new().max_rect(hr.shrink2(Vec2::new(8.0, 2.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
                                    if ui.add_enabled(!locked, Btn::new(tr("제자리에 붙이기")).icon("minimize").size(Size::Sm)).clicked() {
                                        attach = true;
                                    }
                                    if ui.add_enabled(!locked, Btn::new(tr("창 안으로")).size(Size::Sm).kind(Kind::Ghost)).clicked() {
                                        switch_os = Some(false);
                                    }
                                });
                                let rect = ui.available_rect_before_wrap();
                                self.workspace_node(ui, rect, &mut node, s, acts, 200 + f.pane as u64, false, false);
                                ui.allocate_rect(rect, Sense::hover());
                            });
                        // 사용자가 놓은 뒤에만 자리·크기 저장 (프레임마다 흔들림 방지)
                        let dragging_now = vctx.input(|i| i.pointer.primary_down());
                        if !dragging_now {
                            geo = vctx.input(|i| {
                                let v = i.viewport();
                                if v.minimized == Some(true) || v.maximized == Some(true) {
                                    return None;
                                }
                                let pos = v.outer_rect?.min;
                                let sz = v.inner_rect?.size();
                                Some(([pos.x.round(), pos.y.round()], [sz.x.round(), sz.y.round()]))
                            });
                        }
                        if vctx.input(|i| i.viewport().close_requested()) {
                            vctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                            attach_force = true;
                        }
                    },
                );
                geo
            } else {
                // 프로그램 안 떠 있는 창 (1모니터 안정 기본)
                let size = egui::vec2(
                    def_size[0].min((screen.width() - 40.0).max(240.0)).max(240.0),
                    def_size[1].min((screen.height() - 80.0).max(160.0)).max(160.0),
                );
                let pos = f.position.map(|p| egui::pos2(p[0], p[1])).unwrap_or(screen.center() - size / 2.0);
                let pos = egui::pos2(
                    pos.x.clamp(screen.left(), (screen.right() - 120.0).max(screen.left())),
                    pos.y.clamp(screen.top(), (screen.bottom() - 60.0).max(screen.top())),
                );
                let mut open = true;
                let resp = egui::Window::new(tr(f.pane.title()))
                    .id(Id::new(("workspace-float", format!("{:?}", f.pane))))
                    .default_pos(pos)
                    .default_size(size)
                    .collapsible(false)
                    .resizable(true)
                    .constrain(true)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let r = ui
                                .add_enabled(!locked, Btn::new(tr("제자리에 붙이기")).size(Size::Sm))
                                .on_hover_text(tr("이 묶음을 다시 프로그램 배치 안으로 넣습니다"));
                            widgets::mark(&format!("float-attach-{:?}", f.pane), r.rect);
                            if r.clicked() {
                                attach = true;
                            }
                            let os_btn = ui
                                .add_enabled(!locked, Btn::new(tr("별도 창으로 ↗")).size(Size::Sm).kind(Kind::Ghost))
                                .on_hover_text(tr("둘째 모니터로 옮길 수 있는 별도 OS 창으로 엽니다"));
                            widgets::mark(&format!("float-os-{:?}", f.pane), os_btn.rect);
                            if os_btn.clicked() {
                                switch_os = Some(true);
                            }
                        });
                        ui.add_space(4.0);
                        let rect = ui.available_rect_before_wrap();
                        self.workspace_node(ui, rect, &mut node, s, acts, 100 + f.pane as u64, false, false);
                        ui.allocate_rect(rect, Sense::hover());
                    });
                if !open {
                    attach_force = true;
                }
                resp.map(|r| {
                    let rr = r.response.rect;
                    ([rr.min.x.round(), rr.min.y.round()], [rr.width().round(), rr.height().round()])
                })
            };

            if let Some(saved) = self.workspace.state.floating.iter_mut().find(|x| x.pane == f.pane) {
                saved.group = Some(node);
                if let Some((position, size)) = geometry {
                    if size.iter().all(|x| *x >= 100.0) {
                        let tol = if f.os_window { 4.0 } else { 2.0 };
                        let moved = |a: Option<[f32; 2]>, b: [f32; 2]| {
                            a.is_none_or(|a| (a[0] - b[0]).abs() >= tol || (a[1] - b[1]).abs() >= tol)
                        };
                        if moved(saved.position, position) {
                            saved.position = Some(position);
                        }
                        if moved(saved.size, size) {
                            saved.size = Some(size);
                        }
                    }
                }
            }
            if let Some(os) = switch_os {
                self.workspace.set_os = Some((f.pane, os));
            }
            if attach_force {
                self.workspace.os_spawned.remove(&f.pane);
                self.workspace.state.attach_group_force(f.pane);
            } else if attach {
                self.workspace.os_spawned.remove(&f.pane);
                self.workspace.state.attach_group(f.pane);
            }
        }
    }

    /// 이 노드가 '접힌 아래 서랍' 상태인가 (rsProLayout.timeline == false 로 숨기거나 drawer_open == false)
    fn node_is_drawer(&self, n: &Node) -> bool {
        match n {
            Node::Tabs { panes, .. } => is_drawer_group(panes),
            Node::Pane(Pane::Basket | Pane::Timeline) => true,
            _ => false,
        }
    }

    /// 이 노드가 왼쪽 큐시트 판 묶음이고 컨트롤 막대 단추로 숨겨져 있는가
    fn node_side_collapsed(&self, n: &Node) -> bool {
        match n {
            Node::Tabs { panes, collapsed, .. } if is_side_group(panes) => *collapsed || !self.pro_side_visible(),
            Node::Pane(Pane::Cue) => !self.pro_side_visible(),
            _ => false,
        }
    }

    /// 이 노드가 오른쪽 인스펙터 묶음이고 컨트롤 막대 단추로 숨겨져 있는가
    fn node_ins_collapsed(&self, n: &Node) -> bool {
        match n {
            Node::Tabs { panes, collapsed, .. } if is_inspector_group(panes) => *collapsed || !self.pro_inspector_visible(),
            Node::Pane(Pane::Quick | Pane::Ai) => !self.pro_inspector_visible(),
            _ => false,
        }
    }

    fn workspace_node(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        n: &mut Node,
        s: &Snap,
        acts: &mut Vec<Act>,
        id: u64,
        foldable_v: bool,
        in_main: bool,
    ) {
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        // 기본 '보기' 한 쌍(Preview | Live)이 그대로 붙어 있으면 통합 보기 머리로 그린다 (탭을 끌면 즉시 분리!)
        if in_main && is_paired_viewers(n) {
            self.render_paired_viewers(ui, rect, n, s, acts, id);
            return;
        }

        // 세로 분할: 위가 기본 '보기' 한 쌍 + 아래가 '본문·편집' 인 경우
        if in_main {
            if let Node::Split { horizontal: false, a, b, .. } = n {
                if is_paired_viewers(a) && single_pane(b) == Some(Pane::Main) {
                    if crate::app::editor_big(ui.ctx()) {
                        self.workspace_node(ui, rect, b, s, acts, id * 2 + 1, false, in_main);
                        return;
                    }
                    if self.pro_live_only() {
                        self.pro_center_live_only(ui, s, rect, acts);
                        return;
                    }
                }
            }
        }

        match n {
            Node::Split {
                horizontal,
                ratio,
                a,
                b,
            } => {
                let ctx = ui.ctx().clone();
                // 아래 서랍이 rsProLayout.timeline == false 로 숨겨졌거나 drawer_floating() 중이면 위쪽이 전체 사용
                if in_main && !*horizontal && self.node_is_drawer(b) && (!self.pro_timeline_visible() || self.drawer_floating()) {
                    self.workspace_node(ui, rect, a, s, acts, id * 2, foldable_v, in_main);
                    return;
                }
                let len = if *horizontal { rect.width() } else { rect.height() };
                let a_folded_h = *horizontal && (a.folded() || self.node_side_collapsed(a));
                let b_folded_h = *horizontal && (b.folded() || self.node_ins_collapsed(b));
                let a_folded_v = !*horizontal && (a.folded() || (in_main && self.node_is_drawer(a) && !self.drawer_open(&ctx)));
                let b_folded_v = !*horizontal && (b.folded() || (in_main && self.node_is_drawer(b) && !self.drawer_open(&ctx)));

                let handle_w = crate::prolayout_ui::HANDLE_W;
                let head_h = theme::HEAD_H;
                let mut at = if a_folded_h {
                    handle_w
                } else if b_folded_h {
                    (len - handle_w - 1.0).max(0.0)
                } else if a_folded_v {
                    head_h
                } else if b_folded_v {
                    (len - head_h - 1.0).max(0.0)
                } else {
                    (len - 1.0).max(0.0) * *ratio
                };

                // 송출 보호: 가로 분할에서 LIVE 쪽이 최소 260px(좁은 창 40%) 아래로 줄어들지 않게
                if *horizontal && !a_folded_h && !b_folded_h {
                    let min_live = 260.0_f32.min(len * 0.42);
                    if a.contains(Pane::Live) && at < min_live {
                        at = min_live;
                    }
                    if b.contains(Pane::Live) && len - 1.0 - at < min_live {
                        at = (len - 1.0 - min_live).max(0.0);
                    }
                }

                let (mut ra, mut rb, mut hit) = (rect, rect, rect);
                if *horizontal {
                    ra.max.x = (rect.min.x + at).min(rect.max.x);
                    rb.min.x = (ra.max.x + 1.0).min(rect.max.x);
                    hit.min.x = ra.max.x - 2.5;
                    hit.max.x = ra.max.x + 3.5;
                } else {
                    ra.max.y = (rect.min.y + at).min(rect.max.y);
                    rb.min.y = (ra.max.y + 1.0).min(rect.max.y);
                    hit.min.y = ra.max.y - 2.5;
                    hit.max.y = ra.max.y + 3.5;
                }

                // 1px 어두운 구분선 (2.0.8 전문가 맥 원칙)
                let p = pal();
                if *horizontal {
                    ui.painter().vline(ra.max.x + 0.5, rect.y_range(), Stroke::new(1.0, p.edge));
                } else {
                    ui.painter().hline(rect.x_range(), ra.max.y + 0.5, Stroke::new(1.0, p.edge));
                }

                // 먼저 자식 둘을 그린 뒤, 경계선 상호작용을 위에 올린다
                let a_is_edge_handle = a_folded_h && in_main && self.node_side_collapsed(a);
                let b_is_edge_handle = b_folded_h && in_main && self.node_ins_collapsed(b);
                if a_is_edge_handle {
                    if paint_edge_handle(ui, ra, "pro-side-handle", true, &tr("큐시트 판 펴기")) {
                        self.pro_toggle_side();
                        a.set_collapsed(Pane::Cue, false);
                    }
                } else {
                    self.workspace_node(ui, ra, a, s, acts, id * 2, !*horizontal, in_main);
                }
                if b_is_edge_handle {
                    if paint_edge_handle(ui, rb, "pro-ins-handle", false, &tr("인스펙터 펴기")) {
                        self.pro_toggle_inspector();
                        b.set_collapsed(Pane::Quick, false);
                        b.set_collapsed(Pane::Ai, false);
                    }
                } else {
                    self.workspace_node(ui, rb, b, s, acts, id * 2 + 1, !*horizontal, in_main);
                }

                // 경계선 끌기 (잠겨 있거나 한쪽이 접혀 있으면 비활성)
                let can_resize = !self.workspace.state.locked && !a_folded_h && !b_folded_h && !a_folded_v && !b_folded_v;
                let resp = ui.interact(
                    hit,
                    ui.id().with(("dock-split", id)),
                    if can_resize { Sense::click_and_drag() } else { Sense::hover() },
                );
                if can_resize {
                    if resp.hovered() || resp.dragged() {
                        ui.ctx().set_cursor_icon(if *horizontal {
                            egui::CursorIcon::ResizeHorizontal
                        } else {
                            egui::CursorIcon::ResizeVertical
                        });
                        let grip = if *horizontal {
                            Rect::from_min_max(Pos2::new(ra.max.x - 1.5, rect.top()), Pos2::new(ra.max.x + 2.5, rect.bottom()))
                        } else {
                            Rect::from_min_max(Pos2::new(rect.left(), ra.max.y - 1.5), Pos2::new(rect.right(), ra.max.y + 2.5))
                        };
                        ui.painter().rect_filled(grip, 0.0, alpha(p.text2, 0.45));
                    }
                    if resp.double_clicked() {
                        *ratio = 0.5;
                    } else if resp.dragged() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let offset = if *horizontal { pos.x - rect.min.x } else { pos.y - rect.min.y };
                            Node::resize_ratio(ratio, a, b, offset / (len - 1.0).max(1.0));
                            // 보기/본문 경계선이면 rsProLayout.viewers 도 함께 맞춰 둔다
                            if !*horizontal && is_paired_viewers(a) && single_pane(b) == Some(Pane::Main) {
                                let r = ((*ratio) * 100.0).round() / 100.0;
                                self.workspace.last_viewers_ratio = Some(r);
                                self.core.lock().settings.update(|d| {
                                    if !d["rsProLayout"].is_object() {
                                        d["rsProLayout"] = json!({});
                                    }
                                    d["rsProLayout"]["viewers"] = json!(r);
                                });
                            }
                        }
                    }
                }
            }
            Node::Pane(single) => {
                let mut active = *single;
                let mut collapsed = false;
                let panes = [active];
                self.render_tabs_node(ui, rect, &panes, &mut active, &mut collapsed, s, acts, id, foldable_v, in_main);
                if collapsed && active != Pane::Live {
                    *n = Node::Tabs { panes: vec![active], active, collapsed: true };
                }
            }
            Node::Tabs {
                panes,
                active,
                collapsed,
            } => {
                self.render_tabs_node(ui, rect, panes, active, collapsed, s, acts, id, foldable_v, in_main);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tabs_node(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        panes: &[Pane],
        active: &mut Pane,
        collapsed: &mut bool,
        s: &Snap,
        acts: &mut Vec<Act>,
        id: u64,
        foldable_v: bool,
        in_main: bool,
    ) {
                // 점검용 --pane library: 그 탭을 앞으로
                if let Some(want) = std::env::args().position(|x| x == "--pane").and_then(|i| std::env::args().nth(i + 1)) {
                    if let Some(t) = panes.iter().copied().find(|t| format!("{t:?}").eq_ignore_ascii_case(&want)) {
                        if *active != t {
                            *active = t;
                            *collapsed = false;
                        }
                    }
                }
                // LIVE 는 절대 접히지 않음
                if panes.contains(&Pane::Live) {
                    *collapsed = false;
                }
                let p = pal();
                let locked = self.workspace.state.locked;
                let active_pane = *active;
                let drawer_grp = is_drawer_group(panes);
                let drawer_open = if drawer_grp && in_main { self.drawer_open(ui.ctx()) && !*collapsed } else { !*collapsed };

                // 0px 둥글기 판 바탕 (2.0.8 전문가 맥 원칙 — 카드·틈 없음)
                ui.painter().rect_filled(rect, 0.0, p.panel);

                // 가로로 좁게 접힌 상태(10px 손잡이)
                if *collapsed && rect.width() <= 16.0 {
                    let is_left = rect.left() <= ui.ctx().content_rect().left() + 20.0;
                    let hid = if is_side_group(panes) { "pro-side-handle" } else if is_inspector_group(panes) { "pro-ins-handle" } else { "dock-fold-handle" };
                    if paint_edge_handle(ui, rect, hid, is_left, &tr("판 펴기")) {
                        *collapsed = false;
                    }
                    return;
                }

                ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(("dock-pane", id)), |ui| {
                    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                    ui.set_min_size(rect.size());
                    ui.spacing_mut().item_spacing.y = 0.0;

                    // ---- 판 머리 띠 (28px, head 바탕, 아래 1px edge 선)
                    let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::HEAD_H), Sense::hover());
                    ui.painter().rect_filled(hr, 0.0, p.head);
                    ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0, p.edge));

                    if is_side_group(panes) {
                        widgets::mark("pro-cue-head", hr);
                    }
                    if is_inspector_group(panes) {
                        widgets::mark("pro-ins-head", hr);
                    }
                    if drawer_grp {
                        widgets::mark("basket-head", hr);
                        // 바구니/순서 끌면서 머리 위에 잠깐 머물면 바구니가 열림 (basket_ui.rs 와 동일 동작)
                        let dragging_item = egui::DragAndDrop::has_payload_of_type::<crate::basket_ui::Payload>(ui.ctx())
                            || egui::DragAndDrop::has_payload_of_type::<usize>(ui.ctx());
                        if dragging_item
                            && (!drawer_open || *active != Pane::Basket)
                            && ui.ctx().pointer_latest_pos().is_some_and(|q| hr.contains(q))
                        {
                            let now = ui.ctx().input(|i| i.time);
                            let since = *self.basket.hover_since.get_or_insert(now);
                            if now - since > 0.45 {
                                *active = Pane::Basket;
                                *collapsed = false;
                                self.drawer_set_tab(crate::basket_ui::Tab::Basket);
                                self.drawer_set_open(ui.ctx(), true);
                                self.workspace.last_drawer_tab = "basket".into();
                                self.basket.hover_since = None;
                            }
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                        } else if !dragging_item {
                            self.basket.hover_since = None;
                        }
                    }

                    // 오른쪽 동작 아이콘 먼저 자리 잡기 (잠금이면 숨김, 단 서랍 접기/크기는 유지)
                    let mut right_edge = hr.right() - 6.0;
                    let can_close_active = !locked
                        && !active_pane.is_protected(s.preview_mode)
                        && self.workspace.targets.len() > 1;
                    let can_fold = !active_pane.is_live() && (foldable_v || *collapsed || drawer_grp || is_side_group(panes) || is_inspector_group(panes));

                    ui.scope_builder(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_max(Pos2::new(hr.left() + 60.0, hr.top()), Pos2::new(right_edge, hr.bottom())))
                            .layout(Layout::right_to_left(Align::Center))
                            .id_salt(("dock-head-r", id)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            // 닫기(✕): 보호 패널(LIVE · 미리보기모드의 다음)에는 아예 그리지 않음
                            if can_close_active && !drawer_grp && ui.rect_contains_pointer(hr) {
                                let xr = ui.add(Btn::icon_only("x").kind(Kind::Ghost).size(Size::Sm).height(20.0).tooltip(tr("패널 숨기기")));
                                if xr.clicked() {
                                    self.workspace.toggle_pane = Some(active_pane);
                                }
                            }
                            // 접기/펴기 단추
                            if can_fold && (!locked || drawer_grp) {
                                let icon = if drawer_grp {
                                    if drawer_open { "chevron-down" } else { "chevron-up" }
                                } else if *collapsed {
                                    "chevron-right"
                                } else if foldable_v {
                                    "chevron-down"
                                } else if is_side_group(panes) {
                                    "chevron-left"
                                } else {
                                    "chevron-right"
                                };
                                let tip = if drawer_grp {
                                    if drawer_open { tr("아래 서랍 접기") } else { tr("아래 서랍 펼치기") }
                                } else if *collapsed {
                                    tr("펼치기")
                                } else {
                                    tr("접기")
                                };
                                let fr = ui.add(Btn::icon_only(icon).kind(Kind::Ghost).size(Size::Sm).height(20.0).tooltip(tip));
                                if drawer_grp {
                                    widgets::mark("pro-tl-fold", fr.rect);
                                }
                                if fr.clicked() {
                                    if drawer_grp && in_main {
                                        self.drawer_set_open(ui.ctx(), !drawer_open);
                                        *collapsed = false;
                                    } else if is_side_group(panes) && in_main && !foldable_v {
                                        self.pro_toggle_side();
                                    } else if is_inspector_group(panes) && in_main && !foldable_v {
                                        self.pro_toggle_inspector();
                                    } else {
                                        *collapsed = !*collapsed;
                                    }
                                }
                            }
                            // 떼어 띄우기 단추 (잠금 중 숨김)
                            if in_main && (!locked || drawer_grp) {
                                let fl = ui.add(
                                    Btn::icon_only("external-link")
                                        .kind(Kind::Ghost)
                                        .size(Size::Sm)
                                        .height(20.0)
                                        .tooltip(tr("떼어 띄우기 (오른쪽 클릭: 별도 OS 창)")),
                                );
                                if drawer_grp {
                                    widgets::mark("drawer-float", fl.rect);
                                }
                                if fl.clicked() {
                                    if drawer_grp {
                                        self.set_drawer_floating(true);
                                    } else if !locked {
                                        self.workspace.float_group = Some((active_pane, false));
                                    }
                                }
                            }
                            // 바구니 크기 조절 [작게 | 보통 | 크게]
                            if drawer_grp && drawer_open && *active == Pane::Basket {
                                self.basket_size_controls(ui);
                            }
                            right_edge = ui.min_rect().left() - 6.0;
                        },
                    );

                    // 왼쪽 탭 줄 (단독 패널 = 조용한 굵은 제목, 2개+ = 맥 프로 필 탭)
                    let tab_area = Rect::from_min_max(Pos2::new(hr.left() + 8.0, hr.top()), Pos2::new(right_edge.max(hr.left() + 40.0), hr.bottom()));
                    let mut tabs_end_x = tab_area.left();
                    ui.scope_builder(
                        UiBuilder::new().max_rect(tab_area).layout(Layout::left_to_right(Align::Center)).id_salt(("dock-tabs", id)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let single = panes.len() == 1;
                            let tab_strip_start = ui.cursor().min;
                            for tab in panes.iter().copied() {
                                let on = tab == *active;
                                let label = if single { tr(tab.title()) } else { tr(tab.tab_title()) };
                                let dot_col = match tab {
                                    Pane::Live => Some(p.live),
                                    Pane::Preview => Some(p.next),
                                    _ => None,
                                };
                                let font = if on || single { theme::font(11.5, Weight::SemiBold) } else { theme::font(11.5, Weight::Regular) };
                                let g = ui.painter().layout_no_wrap(label, font, p.text);
                                let dot_w = if dot_col.is_some() { 9.0 } else { 0.0 };
                                let pad_x = if single { 4.0 } else { 7.0 };
                                let tw = (pad_x * 2.0 + dot_w + g.size().x).min(tab_area.width());
                                let (tr_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(tw, 20.0),
                                    if locked { Sense::click() } else { Sense::click_and_drag() },
                                );
                                #[cfg(test)]
                                {
                                    self.workspace.observed.insert(format!("tab-{tab:?}"), tr_rect);
                                    self.workspace.observed.insert(format!("pane-{tab:?}"), rect);
                                }
                                if drawer_grp && tab == Pane::Basket {
                                    widgets::mark("drawer-tab-basket", tr_rect);
                                }
                                if drawer_grp && tab == Pane::Timeline {
                                    widgets::mark("drawer-tab-timeline", tr_rect);
                                }

                                let being_dragged = egui::DragAndDrop::payload::<Pane>(ui.ctx()).is_some_and(|x| *x == tab);
                                let bg = if !single && on {
                                    p.sel
                                } else if resp.hovered() {
                                    p.hover
                                } else {
                                    Color32::TRANSPARENT
                                };
                                if bg != Color32::TRANSPARENT {
                                    ui.painter().rect_filled(tr_rect, theme::cr(theme::Rad::Sm), bg);
                                }
                                if being_dragged {
                                    ui.painter().rect_stroke(tr_rect, theme::cr(theme::Rad::Sm), Stroke::new(1.0, p.muted), StrokeKind::Inside);
                                }
                                let mut tx = tr_rect.left() + pad_x;
                                if let Some(dc) = dot_col {
                                    ui.painter().circle_filled(Pos2::new(tx + 2.5, tr_rect.center().y), 2.5, dc);
                                    tx += dot_w;
                                }
                                let fg = if being_dragged {
                                    p.muted2
                                } else if on || single {
                                    p.text
                                } else if resp.hovered() {
                                    p.text2
                                } else {
                                    p.muted
                                };
                                ui.painter().galley(Pos2::new(tx, tr_rect.center().y - g.size().y / 2.0), g, fg);

                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(if locked { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Grab });
                                }
                                if !locked {
                                    resp.dnd_set_drag_payload(tab);
                                }
                                if resp.clicked() {
                                    *active = tab;
                                    *collapsed = false;
                                    if is_side_group(panes) {
                                        let key = match tab {
                                            Pane::Books => "books",
                                            Pane::Library => "library",
                                            _ => "cue",
                                        };
                                        crate::cue_ui::set_side_tab(ui.ctx(), key);
                                        self.workspace.last_side_tab = key.into();
                                    }
                                    if drawer_grp {
                                        let dt = if tab == Pane::Timeline {
                                            crate::basket_ui::Tab::Timeline
                                        } else {
                                            crate::basket_ui::Tab::Basket
                                        };
                                        self.drawer_set_tab(dt);
                                        self.drawer_set_open(ui.ctx(), true);
                                        self.workspace.last_drawer_tab = if tab == Pane::Timeline { "timeline" } else { "basket" }.into();
                                    }
                                }
                                // 탭 오른쪽 클릭 메뉴
                                let targets = self.workspace.targets.clone();
                                let multi = panes.len() > 1;
                                let is_prot = tab.is_protected(s.preview_mode);
                                resp.context_menu(|ui| {
                                    ui.add_enabled_ui(!locked, |ui| {
                                        if ui.button(tr("창 안으로 떼어 띄우기")).clicked() {
                                            self.workspace.float = Some((tab, false));
                                            ui.close();
                                        }
                                        if ui.button(tr("별도 OS 창으로 열기 (둘째 모니터)")).clicked() {
                                            self.workspace.float = Some((tab, true));
                                            ui.close();
                                        }
                                        if multi {
                                            ui.separator();
                                            if ui.button(tr("묶음 전체 창 안으로 띄우기")).clicked() {
                                                self.workspace.float_group = Some((tab, false));
                                                ui.close();
                                            }
                                            if ui.button(tr("묶음 전체 별도 OS 창")).clicked() {
                                                self.workspace.float_group = Some((tab, true));
                                                ui.close();
                                            }
                                            if !panes.contains(&Pane::Live) {
                                                ui.menu_button(tr("묶음 전체 합치기"), |ui| {
                                                    for target in &targets {
                                                        if !panes.contains(target) && *target != Pane::Live && ui.button(tr(target.title())).clicked() {
                                                            self.workspace.merge_group = Some((tab, *target));
                                                            ui.close();
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                        ui.separator();
                                        let hide_btn = ui.add_enabled(!is_prot, egui::Button::new(tr("패널 숨기기")));
                                        if is_prot {
                                            hide_btn.on_disabled_hover_text(tr("송출 필수 화면은 숨길 수 없습니다."));
                                        } else if hide_btn.clicked() {
                                            self.workspace.toggle_pane = Some(tab);
                                            ui.close();
                                        }
                                    });
                                    ui.separator();
                                    if ui.button(tr("기본 배치로 되돌리기")).clicked() {
                                        self.workspace_reset_default();
                                        ui.close();
                                    }
                                });
                                tabs_end_x = tr_rect.right();
                            }
                            let strip_rect = Rect::from_min_max(tab_strip_start, Pos2::new(tabs_end_x, tab_area.bottom()));
                            if is_side_group(panes) {
                                widgets::mark("pro-side-tabs", strip_rect);
                            }
                            if is_inspector_group(panes) {
                                widgets::mark("pro-ins-tabs", strip_rect);
                            }
                        },
                    );

                    // 서랍 머리 가운데 요약 글 (바구니 · 시간표)
                    if drawer_grp {
                        let dragging_item = egui::DragAndDrop::has_payload_of_type::<crate::basket_ui::Payload>(ui.ctx())
                            || egui::DragAndDrop::has_payload_of_type::<usize>(ui.ctx());
                        let dt = if *active == Pane::Timeline { crate::basket_ui::Tab::Timeline } else { crate::basket_ui::Tab::Basket };
                        let text = self.basket_summary_text(s, dt, drawer_open, dragging_item);
                        let room = right_edge - (tabs_end_x + 10.0);
                        if room > 24.0 {
                            let (g, _) = widgets::elide(ui, &text, theme::Type::Small.font(), p.muted, room);
                            ui.painter().galley(Pos2::new(tabs_end_x + 10.0, hr.center().y - g.size().y / 2.0), g, p.muted);
                        }
                    }

                    // ---- 패널 몸통
                    if drawer_open {
                        let body = Rect::from_min_max(Pos2::new(rect.left(), hr.bottom()), rect.max);
                        if body.height() > 2.0 {
                            ui.scope_builder(UiBuilder::new().max_rect(body).id_salt(("dock-body", id, *active)), |ui| {
                                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                                self.workspace_panel(ui, *active, s, acts, body);
                            });
                        }
                    }

                    // ---- 5방향 놓을 자리 표시 & 드롭 받기
                    if !locked {
                        if let Some(payload) = egui::DragAndDrop::payload::<Pane>(ui.ctx()) {
                            let drag_p = *payload;
                            if drag_p != *active && !panes.contains(&drag_p) {
                                if let Some(pos) = ui.ctx().pointer_hover_pos().filter(|pos| rect.contains(*pos)) {
                                    // Q3: LIVE 는 탭으로 합쳐 가려지지 않는다
                                    let allow_center = drag_p != Pane::Live && !panes.contains(&Pane::Live);
                                    let side = drop_side(rect, pos, allow_center);
                                    paint_drop_overlay(ui, rect, side, allow_center);
                                    if ui.input(|i| i.pointer.any_released()) {
                                        if let Some(p_take) = egui::DragAndDrop::take_payload::<Pane>(ui.ctx()) {
                                            self.workspace.pending = Some((*p_take, *active, side));
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
    }

    /// 기본 '보기' 한 쌍 (Preview | Live) — 통합 머리 + [둘 다 | 송출 중만] + 드래그로 분리 가능 + 화면 구성 단추 줄 동반
    fn render_paired_viewers(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        n: &mut Node,
        s: &Snap,
        acts: &mut Vec<Act>,
        id: u64,
    ) {
        let p = pal();
        let locked = self.workspace.state.locked;
        crate::widgets_win::note_viewers(ui.ctx(), rect);
        ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(("dock-viewers-pair", id)), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 0.0;

            // ---- 통합 머리 띠 (28px, pro-view-head)
            let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), theme::HEAD_H), Sense::hover());
            ui.painter().rect_filled(hr, 0.0, p.head);
            ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, Stroke::new(1.0, p.edge));
            widgets::mark("pro-view-head", hr);

            let mut pick = None;
            let mut right_edge = hr.right() - 8.0;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(Rect::from_min_max(Pos2::new(hr.left() + 100.0, hr.top()), Pos2::new(right_edge, hr.bottom())))
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if !locked && ui.rect_contains_pointer(hr) {
                        if ui.add(Btn::icon_only("external-link").kind(Kind::Ghost).size(Size::Sm).height(20.0).tooltip(tr("송출 중 화면 별도 OS 창으로 열기"))).clicked() {
                            self.workspace.float = Some((Pane::Live, true));
                        }
                    }
                    pick = self.viewer_mode_buttons(ui, false);
                    right_edge = ui.min_rect().left() - 8.0;
                },
            );
            if let Some(v) = pick {
                self.pro_set_live_only(v);
            }

            // 왼쪽: '보기' 제목 + 드래그 가능한 [다음] · [송출 중] 칩 (끌면 즉시 따로 분리!)
            let left_r = Rect::from_min_max(Pos2::new(hr.left() + 10.0, hr.top()), Pos2::new(right_edge.max(hr.left() + 60.0), hr.bottom()));
            ui.scope_builder(UiBuilder::new().max_rect(left_r).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(egui::Label::new(theme::ty(tr("보기"), theme::Type::BodyStrong, p.text)).selectable(false));
                for (pane, dot) in [(Pane::Preview, p.next), (Pane::Live, p.live)] {
                    let lbl = tr(pane.tab_title());
                    let g = ui.painter().layout_no_wrap(lbl, theme::font(11.0, Weight::Medium), p.text2);
                    let (cr, resp) = ui.allocate_exact_size(
                        Vec2::new(g.size().x + 17.0, 19.0),
                        if locked { Sense::hover() } else { Sense::click_and_drag() },
                    );
                    #[cfg(test)]
                    self.workspace.observed.insert(format!("tab-{pane:?}"), cr);
                    if resp.hovered() && !locked {
                        ui.painter().rect_filled(cr, theme::cr(theme::Rad::Sm), p.hover);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    ui.painter().circle_filled(Pos2::new(cr.left() + 6.0, cr.center().y), 2.5, dot);
                    ui.painter().galley(Pos2::new(cr.left() + 12.0, cr.center().y - g.size().y / 2.0), g, if resp.hovered() { p.text } else { p.muted });
                    if !locked {
                        resp.dnd_set_drag_payload(pane);
                        resp.clone().on_hover_text(tr("끌어서 다른 자리나 별도 창으로 분리"));
                    }
                    resp.context_menu(|ui| {
                        ui.add_enabled_ui(!locked, |ui| {
                            if ui.button(tr("창 안으로 떼어 띄우기")).clicked() {
                                self.workspace.float = Some((pane, false));
                                ui.close();
                            }
                            if ui.button(tr("별도 OS 창으로 열기 (둘째 모니터)")).clicked() {
                                self.workspace.float = Some((pane, true));
                                ui.close();
                            }
                        });
                    });
                }
            });

            // ---- 화면 구성 단추 줄 (독립 패널로 떼어내지 않았을 때 보기 판 바로 아래 동반)
            let detached_bar = self.workspace.state.visible(Pane::SceneBar);
            let bar_h = if detached_bar {
                0.0
            } else {
                crate::scenebar_ui::height(self).min((rect.height() - theme::HEAD_H - 120.0).max(0.0))
            };
            let body = Rect::from_min_max(Pos2::new(rect.left(), hr.bottom()), Pos2::new(rect.right(), rect.bottom() - bar_h));
            if bar_h > 0.0 {
                let br = Rect::from_min_max(Pos2::new(rect.left(), body.bottom()), rect.max);
                self.scene_bar_ui(ui, s, br);
            }

            let ratio = match n {
                Node::Split { ratio, .. } => ratio,
                _ => unreachable!(),
            };
            let left_w = ((body.width() - 1.0) * *ratio).clamp(160.0_f32.min(body.width() * 0.45), (body.width() - 160.0).max(body.width() * 0.55));
            let left = Rect::from_min_size(body.min, Vec2::new(left_w, body.height()));
            let right = Rect::from_min_max(Pos2::new(left.right() + 1.0, body.top()), body.max);
            ui.painter().rect_filled(body, 0.0, p.edge);
            let vbg = theme::mix(p.panel, 80.0, p.bg);

            for (pane, r) in [(Pane::Preview, left), (Pane::Live, right)] {
                #[cfg(test)]
                self.workspace.observed.insert(format!("pane-{pane:?}"), r);
                ui.painter().rect_filled(r, 0.0, vbg);
                ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(("pro-viewer", pane == Pane::Live)), |ui| {
                    ui.set_clip_rect(r.intersect(ui.clip_rect()));
                    egui::ScrollArea::vertical().id_salt(("pro-viewer-scroll", pane == Pane::Live)).auto_shrink([false, false]).show(ui, |ui| {
                        if pane == Pane::Live {
                            self.deck_view(ui, &tr("LIVE"), s.live.as_ref().map(|l| &l.deck), true, s.live.as_ref(), s, acts);
                        } else {
                            self.deck_view(ui, &tr("미리보기"), s.preview.as_ref(), false, None, s, acts);
                        }
                    });
                });
                // 다른 패널을 끌어다 놓을 때 놓을 자리 표시
                if !locked {
                    if let Some(payload) = egui::DragAndDrop::payload::<Pane>(ui.ctx()) {
                        let drag_p = *payload;
                        if drag_p != pane {
                            if let Some(pos) = ui.ctx().pointer_hover_pos().filter(|pos| r.contains(*pos)) {
                                let allow_center = drag_p != Pane::Live && pane != Pane::Live;
                                let side = drop_side(r, pos, allow_center);
                                paint_drop_overlay(ui, r, side, allow_center);
                                if ui.input(|i| i.pointer.any_released()) {
                                    if let Some(p_take) = egui::DragAndDrop::take_payload::<Pane>(ui.ctx()) {
                                        self.workspace.pending = Some((*p_take, pane, side));
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 두 뷰어 사이 경계선 끌기 (잠금 해제 시)
            if !locked {
                let hit = Rect::from_min_max(Pos2::new(left.right() - 2.0, body.top()), Pos2::new(left.right() + 3.0, body.bottom()));
                let resp = ui.interact(hit, Id::new(("pair-viewer-split", id)), Sense::click_and_drag());
                if resp.hovered() || resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().rect_filled(hit.shrink2(Vec2::new(1.0, 0.0)), 0.0, alpha(p.text2, 0.45));
                }
                if resp.double_clicked() {
                    *ratio = 0.5;
                } else if resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        *ratio = ((pos.x - body.left()) / (body.width() - 1.0).max(1.0)).clamp(0.25, 0.75);
                    }
                }
            }
        });
    }

    fn workspace_panel(&mut self, ui: &mut egui::Ui, p: Pane, s: &Snap, acts: &mut Vec<Act>, body_rect: Rect) {
        let pal_ = pal();
        ui.set_max_width(body_rect.width());
        match p {
            Pane::Cue => {
                ui.spacing_mut().item_spacing.y = 4.0;
                crate::hymns_ui::global(self, ui, acts);
                ui.add_space(6.0);
                self.cue_panel(ui, s, acts);
            }
            Pane::Books => {
                ui.spacing_mut().item_spacing.y = 4.0;
                crate::hymns_ui::global(self, ui, acts);
                ui.add_space(6.0);
                crate::cue_ui::books(self, ui);
            }
            Pane::Main => {
                crate::widgets_win::note_body(ui.ctx(), body_rect);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.main_panel(ui, s, acts);
            }
            Pane::Quick => {
                self.inspector_text_head(ui, s);
                ui.spacing_mut().item_spacing.y = 4.0;
                self.quick_panel(ui, s, acts);
            }
            Pane::Library => {
                ui.spacing_mut().item_spacing.y = 4.0;
                crate::hymns_ui::global(self, ui, acts);
                egui::ScrollArea::vertical().id_salt("pro-lib").auto_shrink([false, false]).show(ui, |ui| self.library_tabs_panel(ui, acts));
            }
            Pane::Stage => {
                egui::ScrollArea::vertical().id_salt("pro-stage").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(Margin { left: 12, right: 12, top: 8, bottom: 12 }).show(ui, |ui| self.workspace_stage(ui));
                });
            }
            Pane::Media => {
                egui::ScrollArea::vertical().id_salt("pro-media").auto_shrink([false, false]).show(ui, |ui| {
                    self.media_panel(ui);
                });
            }
            Pane::Sources => {
                egui::ScrollArea::vertical().id_salt("pro-sources").auto_shrink([false, false]).show(ui, |ui| self.sources_panel(ui));
            }
            Pane::Ai => {
                self.slidechat_panel(ui);
            }
            Pane::Basket => {
                self.basket_body(ui, s, acts);
            }
            Pane::Timeline => {
                self.timeline(ui, s);
            }
            Pane::SceneBar => {
                self.scene_bar_ui(ui, s, body_rect);
            }
            Pane::Preview => {
                ui.painter().rect_filled(body_rect, 0.0, theme::mix(pal_.panel, 80.0, pal_.bg));
                egui::ScrollArea::vertical().id_salt("dock-preview-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    self.deck_view(ui, &tr("미리보기"), s.preview.as_ref(), false, None, s, acts);
                });
            }
            Pane::Live => {
                crate::widgets_win::note_viewers(ui.ctx(), body_rect);
                ui.painter().rect_filled(body_rect, 0.0, theme::mix(pal_.panel, 80.0, pal_.bg));
                let bar_h = if self.workspace.state.visible(Pane::SceneBar) {
                    0.0
                } else {
                    crate::scenebar_ui::height(self).min((body_rect.height() - 120.0).max(0.0))
                };
                let vrect = Rect::from_min_max(body_rect.min, Pos2::new(body_rect.right(), body_rect.bottom() - bar_h));
                ui.scope_builder(UiBuilder::new().max_rect(vrect).id_salt("dock-live-inner"), |ui| {
                    ui.set_clip_rect(vrect.intersect(ui.clip_rect()));
                    egui::ScrollArea::vertical().id_salt("dock-live-scroll").auto_shrink([false, false]).show(ui, |ui| {
                        self.deck_view(ui, &tr("LIVE"), s.live.as_ref().map(|l| &l.deck), true, s.live.as_ref(), s, acts);
                    });
                });
                if bar_h > 0.0 {
                    let br = Rect::from_min_max(Pos2::new(body_rect.left(), vrect.bottom()), body_rect.max);
                    self.scene_bar_ui(ui, s, br);
                }
            }
        }
        let _ = icons::has;
    }
}
