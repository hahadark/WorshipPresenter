//! 바로 송출 · 미리보기 모드에서 고른 줄(노랑)과 송출(빨강), F5 · F6 · F9 · 슬라이드 클릭 · 곡 끝 넘김 (실제 화면 전체 App::ui_body + 키)
use super::auditc_tests::H;
use super::dbl_tests::{at, click_at, full, idle, live};
use super::Act;
use crate::center_ui::SlideView;
use eframe::egui::{Event, Key};
use serde_json::{json, Value};

fn song() -> Vec<Value> {
    vec![
        json!({ "id": "a", "type": "song", "title": "괴로울 때", "lyrics": "[V1]\n하나\n\n[V1-2]\n둘\n\n[V2]\n셋\n\n[Chorus]\n넷\n\n[Chorus-2]\n다섯\n\n[V3]\n여섯" }),
        json!({ "id": "b", "type": "song", "title": "함께 세워가네", "lyrics": "[V1]\n가\n\n[Chorus]\n나" }),
    ]
}
fn key(h: &mut H, k: Key) {
    for pressed in [true, false] {
        full(h, vec![Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
    }
    idle(h, 1);
}
/// 미리보기(노랑, 고른 줄)의 (순서, 장)
fn sel(h: &H) -> Option<(i64, usize)> {
    let c = h.app.core.lock();
    c.pres.preview.as_ref().map(|p| (p.passage["cueIndex"].as_i64().unwrap_or(-1), p.index))
}

fn start(direct: bool) -> H {
    let mut h = H::new(song());
    if direct {
        h.direct();
    }
    idle(&mut h, 2);
    h.app.apply(vec![Act::PreviewItem(0)]);
    crate::center_ui::test_set_view(&h.ctx, SlideView::List, true);
    idle(&mut h, 2);
    h
}
fn click_row(h: &mut H, k: usize) {
    let p = at(h, &format!("srow-{k}"));
    click_at(h, p);
    idle(h, 3);
}
/// 송출(빨강)과 고른 줄(노랑)
fn both(h: &H) -> (Option<(i64, usize)>, Option<(i64, usize)>) {
    (live(h), sel(h))
}

/// 바로 송출: 클릭해 송출 → F6 은 바로 다음 장, 고른 줄은 늘 송출과 같은 장 (전에는 노랑이 송출 다음 장으로 앞서 가서
/// '선택은 V2 인데 송출은 C', '클릭 송출 뒤 F6 이 한 장 건너뜀' 으로 보였다)
#[test]
fn direct_click_then_f6_f5_f9_arrows_keep_selection_on_live() {
    let mut h = start(true);
    assert_eq!(both(&h), (Some((0, 0)), Some((0, 0))), "바로 송출: 순서를 누르면 첫 장이 나가고 노랑도 그 장");
    click_row(&mut h, 2);
    assert_eq!(both(&h), (Some((0, 2)), Some((0, 2))), "클릭 = 그 장 송출");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 3)), Some((0, 3))), "F6 = 바로 다음 장, 노랑도 같은 장");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 4)), Some((0, 4))));
    key(&mut h, Key::F9);
    assert_eq!(both(&h), (Some((0, 4)), Some((0, 4))), "F9 = 고른 장(= 송출 중인 장) 그대로, 건너뛰지 않음");
    key(&mut h, Key::F5);
    assert_eq!(both(&h), (Some((0, 3)), Some((0, 3))), "F5 = 바로 앞 장");
    key(&mut h, Key::ArrowRight);
    assert_eq!(both(&h), (Some((0, 4)), Some((0, 4))), "→ = 다음 장 송출 (노랑에서 한 장, 송출에서도 한 장)");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 5)), Some((0, 5))), "마지막 장");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((1, 0)), Some((1, 0))), "곡 끝에서 F6 = 다음 곡 첫 장, 노랑도 그 곡 첫 장");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((1, 1)), Some((1, 1))));
    key(&mut h, Key::F5);
    key(&mut h, Key::F5);
    assert_eq!(both(&h), (Some((0, 5)), Some((0, 5))), "곡 처음에서 F5 = 앞 곡 마지막 장");
    click_row(&mut h, 1);
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 2)), Some((0, 2))), "다시 클릭 → F6 도 바로 다음 장");
}

/// 바로 송출: 송출(F9) 뒤 F6
#[test]
fn direct_f9_then_f6_is_next_slide() {
    let mut h = start(true);
    key(&mut h, Key::F9);
    assert_eq!(both(&h), (Some((0, 0)), Some((0, 0))));
    for k in 1..=3 {
        key(&mut h, Key::F6);
        assert_eq!(both(&h), (Some((0, k)), Some((0, k))), "F6 {k}번째");
        key(&mut h, Key::F9);
        assert_eq!(both(&h), (Some((0, k)), Some((0, k))), "F9 는 같은 장");
    }
}

/// 미리보기 모드: '다음 대기'(노랑 = 송출 다음 장)는 그대로, F6 은 한 장씩 (건너뛰지 않음), F9 는 기다리던 다음 장
#[test]
fn preview_mode_keeps_next_waiting_and_f6_does_not_skip() {
    let mut h = start(false);
    assert_eq!(both(&h), (None, Some((0, 0))), "미리보기 모드: 순서를 눌러도 송출하지 않음");
    click_row(&mut h, 2);
    assert_eq!(both(&h), (None, Some((0, 2))), "클릭 = 노랑만");
    key(&mut h, Key::F9);
    assert_eq!(both(&h), (Some((0, 2)), Some((0, 2))), "F9 = 고른 장 송출");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 3)), Some((0, 4))), "F6 = 바로 다음 장, 노랑은 그다음 장에서 대기");
    key(&mut h, Key::F6);
    assert_eq!(both(&h), (Some((0, 4)), Some((0, 5))));
    key(&mut h, Key::F9);
    assert_eq!(both(&h), (Some((0, 5)), Some((0, 5))), "F9 = 기다리던 다음 장");
    key(&mut h, Key::F5);
    assert_eq!(both(&h), (Some((0, 4)), Some((0, 5))), "F5 = 바로 앞 장");
    key(&mut h, Key::F6);
    key(&mut h, Key::F6);
    assert_eq!(live(&h), Some((1, 0)), "곡 끝에서 F6 = 다음 곡 첫 장");
    key(&mut h, Key::F6);
    assert_eq!(live(&h), Some((1, 1)));
}
