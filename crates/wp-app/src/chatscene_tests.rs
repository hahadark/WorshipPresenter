//! 2026-11-30 두 기능의 합성 입력 시험 (실제 화면 전체 App::ui_body 를 창 없이 그림):
//! - 화면 구성 단추 줄: 만든 구성이 있을 때만 보임 · Ctrl+1~9 올리기 · Shift+F9 전환(F9 송출과 섞이지 않음) · 글 쓰는 중에는 Ctrl+숫자 안 들음 · 단추 · [전환]
//! - 인스펙터 'AI' 탭: 말 → (가짜 오픈라우터 답) → 카드 → [적용] → 큐시트만 바뀌고 LIVE 그대로 · 검사기가 막은 답은 아무것도 안 바꿈
use super::auditc_tests::{seen, H};
use super::dbl_tests::{at, click_at, full, idle};
use eframe::egui::{Event, Key, Modifiers};
use serde_json::{json, Value};

fn items() -> Vec<Value> {
    vec![
        json!({ "id": "t1", "type": "title", "title": "이처럼 사랑하사", "subtitle": "홍길동 목사" }),
        json!({ "id": "s1", "type": "song", "title": "주의 사랑 노래해", "lyrics": "[1절]\n주의 사랑 노래해 영원토록 변함없는\n그 크신 은혜 날 감싸네\n\n[3절]\n기쁨의 노래 주께 드리리\n주의 길 따라 걸으며 그 뜻 이루리라\n\n[후렴]\n할렐루야 주를 찬양\n할렐루야 영광 돌려\n온 땅이 주를 노래해\n영원히 영원히", "order": "" }),
        json!({ "id": "n1", "type": "text", "title": "광고", "body": "하나\n---\n둘" }),
    ]
}
fn scenes(h: &H) {
    let mut c = h.app.core.lock();
    c.save_scene(&json!({ "id": "sc-cam", "name": "카메라 + 아래 자막", "layers": [{ "source": "camera:c1" }, { "source": "live", "tpl": "overlay" }] })).unwrap();
    c.save_scene(&json!({ "id": "sc-pip", "name": "가사 + 구석 카메라", "layers": [{ "source": "live" }, { "source": "camera:c1", "rect": [0.7, 0.05, 0.25, 0.25] }] })).unwrap();
}
fn obs(h: &H) -> String {
    h.app.core.lock().output_payload("overlay")["scene"]["id"].as_str().unwrap_or("").to_string()
}
fn key(h: &mut H, k: Key, m: Modifiers) {
    full(h, vec![Event::ModifiersChanged(m), Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }]);
    full(h, vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m }, Event::ModifiersChanged(Modifiers::NONE)]);
}
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: false };

#[test]
fn scene_bar_keys_stage_then_take_without_sending() {
    let mut h = H::new(items());
    assert!(h.app.core.lock().send_item(0));
    idle(&mut h, 3);
    assert!(seen("scene-bar").is_none(), "만든 구성이 없으면 단추 줄 없음 (2.2.0 화면 그대로)");
    key(&mut h, Key::Num2, CTRL);
    assert!(h.app.core.lock().b.scene_stage.is_none(), "구성이 없으면 Ctrl+2 도 듣지 않음");
    scenes(&h);
    idle(&mut h, 3);
    assert!(seen("scene-bar").is_some() && seen("scene-tile-3").is_some(), "전체 화면 + 만든 구성 둘 = 단추 셋");
    // 미리보기는 다른 순서 — F9 가 잘못 눌리면 송출이 바뀐다
    h.app.core.lock().preview_item(2);
    key(&mut h, Key::Num2, CTRL);
    assert_eq!(h.app.core.lock().b.scene_stage, Some(("overlay".into(), "sc-cam".into())), "Ctrl+2 = 두째 단추를 다음 구성에");
    assert_eq!(obs(&h), "full", "올리기만 — 방송 출력 그대로");
    idle(&mut h, 2);
    assert!(seen("scene-bar-take").is_some(), "다음 구성 칸에 [전환]");
    key(&mut h, Key::F9, SHIFT);
    assert_eq!(obs(&h), "sc-cam", "Shift+F9 = 전환");
    let live_title = h.app.core.lock().pres.live.as_ref().map(|l| l.deck.passage["itemTitle"].as_str().unwrap_or("").to_string());
    assert_eq!(live_title.as_deref(), Some("이처럼 사랑하사"), "Shift+F9 가 F9(미리보기 송출)로 먹지 않음");
    assert_eq!(h.app.core.lock().output_payload("main")["scene"]["id"], "full", "예배당은 그대로 (사관님 결정: 방송만)");
    // 단추 누르기 → 다음 구성 → [전환] 단추
    let p = at(&mut h, "scene-tile-3");
    click_at(&mut h, p);
    assert_eq!(h.app.core.lock().b.scene_stage.as_ref().map(|x| x.1.clone()).as_deref(), Some("sc-pip"));
    let p = at(&mut h, "scene-bar-take");
    click_at(&mut h, p);
    idle(&mut h, 1);
    assert_eq!(obs(&h), "sc-pip");
    // 다음 순서로 넘어가면 원래대로
    assert!(h.app.core.lock().send_item(1));
    assert_eq!(obs(&h), "full");
}

#[test]
fn scene_keys_are_ignored_while_typing_and_bar_folds() {
    let mut h = H::new(items());
    scenes(&h);
    assert!(h.app.core.lock().send_item(0));
    crate::ai_ui::handle_menu("ai:slidechat"); // 인스펙터 AI 탭 (글 상자)
    let p = at(&mut h, "slidechat-input");
    click_at(&mut h, p);
    idle(&mut h, 1);
    key(&mut h, Key::Num3, CTRL);
    assert!(h.app.core.lock().b.scene_stage.is_none(), "글을 쓰는 칸에서는 Ctrl+3 이 구성을 올리지 않음");
    // 접기 → 머리 줄만
    let p = at(&mut h, "scene-bar-fold");
    click_at(&mut h, p);
    idle(&mut h, 2);
    assert_eq!(h.app.core.lock().settings.get()["sceneBar"]["folded"], true);
    assert!(seen("scene-tile-1").is_none());
}

/// 가짜 오픈라우터 (도구 호출 답) — 실제 돈 드는 호출 없음
fn mock(calls: Value) {
    wp_core::aihelp::set_mock(Some(Box::new(move |_b| {
        let tc: Vec<Value> = calls.as_array().unwrap().iter().map(|c| json!({ "function": { "name": c["tool"], "arguments": c.to_string() } })).collect();
        Ok(json!({ "choices": [{ "message": { "tool_calls": tc } }], "usage": { "cost": 0.0003 } }))
    })));
}
fn wait_plan(h: &mut H) -> Vec<String> {
    for _ in 0..200 {
        idle(h, 1);
        let e = crate::slidechat_ui::test_entries();
        if e.last().is_some_and(|x| x != "pending") {
            return e;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("답이 오지 않음: {:?}", crate::slidechat_ui::test_entries());
}
fn ai_ready(h: &H) {
    h.app.core.lock().settings.update(|d| {
        d["ai"]["slidechat"] = json!({ "engine": "api" });
        d["aiConsent"]["slidechat"] = json!(true);
    });
}
fn type_and_enter(h: &mut H, text: &str) {
    let p = at(h, "slidechat-input");
    click_at(h, p);
    full(h, vec![Event::Text(text.into())]);
    full(h, vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    full(h, vec![Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
}

#[test]
fn ai_tab_card_apply_keeps_live_and_validator_blocks() {
    let mut h = H::new(items());
    ai_ready(&h);
    assert!(h.app.core.lock().send_item(1), "찬양이 송출 중");
    let live_before = h.app.core.lock().pres.live.as_ref().unwrap().deck.slides.clone();
    h.app.sel = Some(1);
    crate::ai_ui::handle_menu("ai:slidechat");
    // ① 검사기가 막는 답 (없는 낱말) → 아무것도 안 바뀜
    mock(json!([{ "tool": "replace_text", "item": "s1", "block": "3절", "line": 1, "find": "평안", "replace": "평화" }]));
    type_and_enter(&mut h, "3절 첫 줄 '평안'을 '평화'로");
    let e = wait_plan(&mut h);
    assert_eq!(e.last().unwrap(), "plan:0:1:Ready", "{e:?}");
    idle(&mut h, 2);
    assert!(seen("slidechat-apply-0").is_none(), "바꿀 것이 없으면 [적용] 없음");
    // ② 맞는 답 → 카드 → [큐시트에만 적용] (송출 중인 순서)
    mock(json!([{ "tool": "replace_text", "item": "s1", "block": "3절", "line": 2, "find": "주의", "replace": "주님의" }, { "tool": "set_part_marks", "item": "s1", "marks": [{ "block": "1절", "mark": "V1" }, { "block": "3절", "mark": "V3" }, { "block": "후렴", "mark": "C" }] }]));
    type_and_enter(&mut h, "3절 둘째 줄 '주의'를 '주님의'로, V1 V3 C 표시도");
    let e = wait_plan(&mut h);
    assert_eq!(e.last().unwrap(), "plan:1:0:Ready", "{e:?}");
    assert!(h.app.core.lock().cue.as_ref().unwrap().items[1]["lyrics"].as_str().unwrap().contains("주의 길"), "[적용] 전에는 그대로");
    let p = at(&mut h, "slidechat-apply-1");
    click_at(&mut h, p);
    idle(&mut h, 2);
    wp_core::aihelp::set_mock(None);
    let it = h.app.core.lock().cue.as_ref().unwrap().items[1].clone();
    assert!(it["lyrics"].as_str().unwrap().contains("주님의 길 따라 걸으며"));
    assert_eq!(it["partMarks"], "V1 V3 C");
    assert_eq!(h.app.core.lock().pres.live.as_ref().unwrap().deck.slides, live_before, "LIVE 덱 그대로 (지금 화면 안 바뀜)");
    assert_eq!(crate::slidechat_ui::test_entries().last().unwrap(), "plan:1:0:Applied");
    // 되돌리기 한 번
    crate::slidechat_ui::test_act(&mut h.app, 1, "undo");
    assert!(h.app.core.lock().cue.as_ref().unwrap().items[1]["lyrics"].as_str().unwrap().contains("주의 길"));
    // ③ 큐시트 일은 말로 시키기로
    type_and_enter(&mut h, "광고 뒤에 순서 넣어줘");
    idle(&mut h, 1);
    assert_eq!(crate::slidechat_ui::test_entries().last().unwrap(), "tosay");
}
