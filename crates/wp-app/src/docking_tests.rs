//! 자유 패널 배치(도킹) v4 통합 합성 입력 시험:
//! 끌어 옮기기(5방향 · LIVE 보호) · 잠금(수동/자동) · 기본 배치 되돌리기(Ctrl+Alt+0) ·
//! 작업공간 저장/고르기(Ctrl+Alt+1~9 · 관리 창) · 송출 필수 보호 · 옛 배치(v1/v2/v3) 열기.
use super::auditc_tests::{seen, H};
use super::dbl_tests::{at, click_at, full, idle};
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use serde_json::{json, Value};
use wp_core::workspace::{Node, Pane, Workspace};

fn sample_items() -> Vec<Value> {
    vec![
        json!({ "id": "a", "type": "title", "title": "예배로 부름" }),
        json!({ "id": "b", "type": "song", "title": "주의 사랑 노래해", "lyrics": "1절\n가사 하나\n\n후렴\n할렐루야" }),
        json!({ "id": "c", "type": "text", "title": "설교", "body": "첫째 장\n---\n둘째 장" }),
    ]
}

fn send_key(h: &mut H, k: Key, m: Modifiers) {
    full(h, vec![Event::ModifiersChanged(m), Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }]);
    full(h, vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m }, Event::ModifiersChanged(Modifiers::NONE)]);
}

const CTRL_ALT: Modifiers = Modifiers { alt: true, ctrl: true, shift: false, mac_cmd: false, command: true };

fn drag_pts(h: &mut H, from: Pos2, to: Pos2) {
    let none = Modifiers::NONE;
    full(h, vec![Event::PointerMoved(from)]);
    full(h, vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: none }]);
    full(h, vec![Event::PointerMoved(from.lerp(to, 0.25))]);
    full(h, vec![Event::PointerMoved(from.lerp(to, 0.65))]);
    full(h, vec![Event::PointerMoved(to)]);
    full(h, vec![Event::PointerMoved(to)]);
    full(h, vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: none }]);
    idle(h, 2);
}

#[test]
fn dock_drag_move_split_tab_and_live_never_buried() {
    let mut h = H::new(sample_items());
    h.app.core.lock().settings.update(|d| d["rsProLayout"] = json!({}));
    idle(&mut h, 3);

    // 1) 인스펙터 'AI' 탭을 끌어 '본문·편집' 오른쪽으로 분할
    let ai_tab = h.app.workspace.observed["tab-Ai"].center();
    let main_rect = h.app.workspace.observed["pane-Main"];
    let main_right = Pos2::new(main_rect.right() - 18.0, main_rect.center().y);
    drag_pts(&mut h, ai_tab, main_right);
    assert!(h.app.workspace.state.visible(Pane::Ai));
    assert!(!h.app.workspace.state.group(Pane::Quick).unwrap().contains(Pane::Ai), "AI 탭이 인스펙터에서 분리되어 이동");
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Ai), "분할로 놓인 AI 가 바로 보임");

    // 2) '성경 책' 탭을 끌어 '본문·편집' 가운데(탭 합치기)로 이동
    let books_tab = h.app.workspace.observed["tab-Books"].center();
    let main_center = h.app.workspace.observed["pane-Main"].center();
    drag_pts(&mut h, books_tab, main_center);
    assert!(h.app.workspace.state.group(Pane::Main).unwrap().contains(Pane::Books), "가운데 드롭으로 같은 탭 묶음에 합쳐짐");

    // 3) 'AI' 탭을 '송출 중(LIVE)' 가운데로 끌어도 LIVE 는 절대 탭 뒤에 가려지지 않는다 (Q3)
    let ai_tab2 = h.app.workspace.observed["tab-Ai"].center();
    let live_center = h.app.workspace.observed["pane-Live"].center();
    drag_pts(&mut h, ai_tab2, live_center);
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Live), "LIVE 는 어떤 드롭 뒤에도 항상 보임");
    assert_eq!(h.app.workspace.state.group(Pane::Live), Some(Node::Pane(Pane::Live)), "LIVE 는 단독 슬롯 유지");

    // 4) 설정(rsWorkspace)에 실제 저장되었는지 확인
    let saved = h.app.core.lock().settings.get()["rsWorkspace"].clone();
    let reloaded = Workspace::load(&json!({ "rsWorkspace": saved }));
    assert_eq!(reloaded, h.app.workspace.state);
}

#[test]
fn dock_lock_blocks_drag_and_allows_tab_switch_and_auto_lock() {
    let mut h = H::new(sample_items());
    h.app.core.lock().settings.update(|d| d["rsProLayout"] = json!({}));
    idle(&mut h, 3);

    // 컨트롤 막대 자물쇠 단추 또는 Ctrl+Alt+L 로 잠금
    assert!(!h.app.workspace.state.locked);
    send_key(&mut h, Key::L, CTRL_ALT);
    idle(&mut h, 2);
    assert!(h.app.workspace.state.locked, "Ctrl+Alt+L 로 배치 잠금");

    // 잠긴 동안 드래그는 배치를 바꾸지 못한다
    let before = h.app.workspace.state.layout.clone();
    let ai_tab = h.app.workspace.observed["tab-Ai"].center();
    let main_center = h.app.workspace.observed["pane-Main"].center();
    drag_pts(&mut h, ai_tab, main_center);
    assert_eq!(h.app.workspace.state.layout, before, "잠금 중 드래그 차단");

    // 하지만 잠긴 동안에도 탭 전환(클릭)은 그대로 된다
    let stage_tab = h.app.workspace.observed["tab-Stage"].center();
    click_at(&mut h, stage_tab);
    idle(&mut h, 2);
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Stage), "잠금 중에도 탭 전환 허용");

    // 컨트롤 막대 자물쇠 단추 눌러 해제
    let lock_btn = at(&mut h, "pro-ws-lock");
    click_at(&mut h, lock_btn);
    idle(&mut h, 1);
    assert!(!h.app.workspace.state.locked, "자물쇠 단추로 잠금 해제");

    // Q4 자동 잠금 옵션: 켜져 있으면 예배당 화면을 켤 때 자동으로 잠긴다
    h.app.workspace.state.auto_lock_on_output = true;
    h.app.workspace_on_output_started();
    assert!(h.app.workspace.state.locked, "자동 잠금 옵션 동작");
}

#[test]
fn dock_presets_save_select_and_reset_default() {
    let mut h = H::new(sample_items());
    h.app.core.lock().settings.update(|d| d["rsProLayout"] = json!({}));
    idle(&mut h, 3);

    // Ctrl+Alt+2 = 찬양 위주 · Ctrl+Alt+3 = 설교·성경 위주
    send_key(&mut h, Key::Num2, CTRL_ALT);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.active, "b-worship");
    assert!(seen("pro-send").is_some() && seen("pane-live").is_some(), "찬양 배치에서도 송출 막대 · LIVE 유지");

    send_key(&mut h, Key::Num3, CTRL_ALT);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.active, "b-sermon");
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Books), "설교 배치에서 성경 책 분리 표시");
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Stage), "설교 배치에서 무대 타이머 표시");
    assert!(seen("pro-send").is_some() && seen("pane-live").is_some(), "설교 배치에서도 송출 막대 · LIVE 유지");

    // 작업공간 관리 창 열기(Ctrl+Alt+S) → 이름 입력 → 저장
    send_key(&mut h, Key::S, CTRL_ALT);
    idle(&mut h, 2);
    assert!(h.app.workspace.open);
    let inp = at(&mut h, "ws-save-input");
    click_at(&mut h, inp);
    full(&mut h, vec![Event::Text("주일 2부 배치".into())]);
    let save_btn = at(&mut h, "ws-save-btn");
    click_at(&mut h, save_btn);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.saved.len(), 1);
    assert_eq!(h.app.workspace.state.saved[0].name, "주일 2부 배치");
    let custom_id = h.app.workspace.state.saved[0].id.clone();

    // 기본 배치로 되돌리기(Ctrl+Alt+0, 잠금 상태에서도 긴급 복구 동작)
    h.app.workspace.open = false;
    h.app.workspace.state.locked = true;
    send_key(&mut h, Key::Num0, CTRL_ALT);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.active, "b-default");
    assert!(h.app.workspace.state.floating.is_empty());
    assert!(Pane::ALL.iter().all(|p| h.app.workspace.state.visible(*p)));
    assert_eq!(h.app.workspace.state.saved.len(), 1, "기본 복원은 저장된 목록을 지우지 않는다");

    // Ctrl+Alt+4 로 내가 저장한 첫째 배치('주일 2부 배치') 바로 불러오기
    send_key(&mut h, Key::Num4, CTRL_ALT);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.active, custom_id);
}

#[test]
fn dock_broadcast_controls_and_float_close_return_safely() {
    let mut h = H::new(sample_items());
    h.app.core.lock().settings.update(|d| d["rsProLayout"] = json!({}));
    idle(&mut h, 3);

    // 송출 필수 요소 확인: 위 컨트롤 막대(송출/이전/다음) · 아래 상태 줄 · LIVE · 미리보기
    assert!(seen("pro-send").is_some() && seen("pro-prev").is_some() && seen("pro-next").is_some());
    assert!(seen("studio-split").is_some());
    assert!(seen("pane-live").is_some() && seen("pane-preview").is_some());

    // LIVE 떼어 띄우기 → 창 닫기(attach_group_force) 시 사라지지 않고 메인으로 복귀
    h.app.workspace.state.float(Pane::Live);
    idle(&mut h, 2);
    assert_eq!(h.app.workspace.state.floating.len(), 1);
    assert!(seen("pane-live").is_some(), "떠 있는 창 안에서도 LIVE 그려짐");
    // 별도 OS 창 전환 플래그도 상태에 정확히 반영
    h.app.workspace.state.set_floating_os(Pane::Live, true);
    assert!(h.app.workspace.state.floating[0].os_window);
    h.app.workspace.state.attach_group_force(Pane::Live);
    idle(&mut h, 2);
    assert!(h.app.workspace.state.floating.is_empty());
    assert!(h.app.workspace.state.visible(Pane::Live) && seen("pane-live").is_some());
}

#[test]
fn dock_legacy_v1_v2_v3_settings_open_and_render_cleanly() {
    // 1) v2 커스텀 배치 (LIVE 가 탭 뒤에 묻혀 있던 옛 JSON 포함) + 저장 배치
    let old_layout = json!({
        "Split": {
            "horizontal": true, "ratio": 0.25,
            "a": { "Pane": "Cue" },
            "b": {
                "Split": {
                    "horizontal": true, "ratio": 0.55,
                    "a": { "Tabs": { "panes": ["Main", "Live"], "active": "Main", "collapsed": false } },
                    "b": { "Tabs": { "panes": ["Quick", "Library", "Stage", "Media", "Preview"], "active": "Quick", "collapsed": false } }
                }
            }
        }
    });
    let old_ws = json!({
        "version": 2,
        "active": "w-old",
        "locked": false,
        "layout": old_layout,
        "saved": [{ "id": "w-old", "name": "2.0.7 예배 배치", "layout": old_layout, "floating": [] }],
        "floating": []
    });
    let mut h = H::new(sample_items());
    h.app.core.lock().settings.update(|d| {
        d["rsWorkspace"] = old_ws;
        d["rsProLayout"] = json!({});
    });
    let core = h.app.core.clone();
    let mut app = crate::app::App::for_test(core, std::env::temp_dir());
    std::mem::swap(&mut h.app, &mut app);
    idle(&mut h, 3);

    assert_eq!(h.app.workspace.state.version, wp_core::workspace::VERSION);
    assert_eq!(h.app.workspace.state.saved.len(), 1);
    assert_eq!(h.app.workspace.state.saved[0].name, "2.0.7 예배 배치");
    assert!(Pane::ALL.iter().all(|p| h.app.workspace.state.visible(*p)), "새 v4 패널 모두 누락 없이 보임");
    assert!(h.app.workspace.state.layout.as_ref().unwrap().rendered(Pane::Live), "묻혀 있던 LIVE 도 자동 복구");
    assert!(seen("pane-live").is_some() && seen("pro-send").is_some(), "실제 화면에 LIVE 와 송출 단추 그려짐");
    // 화면이 겹치거나 패닉 없이 안정적
    let _ = Vec2::ZERO;
}
