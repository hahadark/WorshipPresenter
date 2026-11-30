//! 바구니 화면 합성 입력 시험: 실제 화면 전체(App::ui_body)를 headless 로 그리고
//! 끌어 담기 · 큐시트에 끼우기 · 한 번/두 번 누르기 · 단축키 · 오른쪽 클릭 · 서랍 · 옛 작업공간 열기를 확인한다.
use super::auditc_tests::{seen, H};
use super::dbl_tests::{at, click_at, dbl_at, full, idle};
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use serde_json::{json, Value};
use wp_core::basket::{COMMON, SERVICE};

fn orders() -> Vec<Value> {
    ["예배로 부름", "대표 기도", "성경봉독", "찬양대", "설교"]
        .iter()
        .map(|t| json!({ "id": format!("i-{t}"), "type": "title", "title": t, "subtitle": "" }))
        .collect()
}

/// 아래 서랍을 켠 시험 화면 (H 는 기본으로 접어 둔다)
fn open(items: Vec<Value>) -> H {
    let h = H::new(items);
    h.app.core.lock().settings.update(|d| d["rsProLayout"] = json!({ "viewers": 0.3 }));
    h
}

fn tile(h: &H, scope: &str, title: &str) -> String {
    let it = wp_core::core::new_item("title", title);
    h.app.core.lock().basket_add(scope, wp_core::basket::tile_of_item(&it), None).unwrap()
}

fn names(h: &H, scope: &str) -> Vec<String> {
    h.app.core.lock().basket_tiles(scope).iter().map(wp_core::basket::name).collect()
}

fn cue_titles(h: &H) -> Vec<String> {
    h.app.core.lock().cue.as_ref().unwrap().items.iter().map(|x| x["title"].as_str().unwrap_or("").to_string()).collect()
}

fn live(h: &H) -> String {
    h.app.core.lock().pres.live.as_ref().map(|l| l.deck.passage["itemTitle"].as_str().unwrap_or("").to_string()).unwrap_or_default()
}

fn preview(h: &H) -> String {
    h.app.core.lock().pres.preview.as_ref().map(|d| d.passage["itemTitle"].as_str().unwrap_or("").to_string()).unwrap_or_default()
}

fn button(h: &mut H, pos: Pos2, b: PointerButton, pressed: bool) {
    full(h, vec![Event::PointerButton { pos, button: b, pressed, modifiers: Default::default() }]);
}

/// 누른 채 끌어서 to 에 놓기 직전까지 (놓기는 release)
fn drag_to(h: &mut H, from: Pos2, to: Pos2) {
    full(h, vec![Event::PointerMoved(from)]);
    button(h, from, PointerButton::Primary, true);
    for k in [0.1, 0.4, 0.8, 1.0, 1.0] {
        full(h, vec![Event::PointerMoved(from.lerp(to, k))]);
    }
}
fn release(h: &mut H, at: Pos2) {
    button(h, at, PointerButton::Primary, false);
    idle(h, 2);
}
fn drag(h: &mut H, from: Pos2, to: Pos2) {
    drag_to(h, from, to);
    release(h, to);
}

fn right_click(h: &mut H, p: Pos2) {
    full(h, vec![Event::PointerMoved(p)]);
    button(h, p, PointerButton::Secondary, true);
    button(h, p, PointerButton::Secondary, false);
    idle(h, 2);
}

fn key(h: &mut H, k: Key, physical: Option<Key>, m: Modifiers) {
    full(h, vec![Event::ModifiersChanged(m), Event::Key { key: k, physical_key: physical, pressed: true, repeat: false, modifiers: m }]);
    full(h, vec![Event::Key { key: k, physical_key: physical, pressed: false, repeat: false, modifiers: m }, Event::ModifiersChanged(Modifiers::NONE)]);
    idle(h, 1);
}
fn ctrl_shift() -> Modifiers {
    Modifiers { ctrl: true, shift: true, command: true, ..Default::default() }
}

#[test]
fn empty_basket_then_drag_a_cue_row_into_it() {
    let mut h = open(orders());
    let from = at(&mut h, "cue-row-2");
    let to = at(&mut h, "basket-empty");
    drag(&mut h, from, to);
    assert_eq!(names(&h, SERVICE), ["성경봉독"], "큐시트 줄을 끌면 순서 통째가 '이번 예배'에");
    assert_eq!(cue_titles(&h).len(), 5, "큐시트는 그대로 (순서 옮기기로 보지 않음)");
    assert!(h.app.core.lock().pres.live.is_none());
    // 놓은 열이 어디냐에 따라: 왼쪽 열 = 늘 쓰는 것
    let from = at(&mut h, "cue-row-4");
    let to = at(&mut h, &format!("basket-plus-{COMMON}"));
    drag(&mut h, from, to);
    assert_eq!(names(&h, COMMON), ["설교"]);
    assert!(seen("basket-tile-설교").is_some() && seen("basket-tile-성경봉독").is_some());
}

#[test]
fn drag_a_viewer_slide_into_the_basket_copies_only_that_slide() {
    let mut h = open(vec![json!({ "id": "a", "type": "text", "title": "광고", "body": "첫째 장\n---\n둘째 장\n---\n셋째 장" })]);
    h.app.core.lock().preview_item(0);
    tile(&h, COMMON, "로고");
    let from = at(&mut h, "pv-chip-1");
    let to = at(&mut h, &format!("basket-plus-{SERVICE}"));
    drag(&mut h, from, to);
    let tiles = h.app.core.lock().basket_tiles(SERVICE);
    assert_eq!(tiles.len(), 1);
    assert!(wp_core::basket::is_one_slide(&tiles[0]));
    assert_eq!(tiles[0]["item"]["body"], "둘째 장");
    assert!(h.app.core.lock().pres.live.is_none(), "담기만 하고 송출하지 않는다");
}

#[test]
fn drag_a_tile_between_cue_rows_inserts_there() {
    let mut h = open(orders());
    h.app.core.lock().send_item(3); // 찬양대 송출 중
    tile(&h, COMMON, "설교자 카메라");
    // 2번 줄(대표 기도)의 아래 절반 = 그 다음
    let from = at(&mut h, "basket-tile-설교자 카메라");
    let row = { at(&mut h, "cue-row-1"); seen("cue-row-1").unwrap() };
    let low = Pos2::new(row.center().x, row.bottom() - 4.0);
    drag_to(&mut h, from, low);
    let line = seen("basket-insert-line").expect("끼울 자리 흰 선");
    assert!((line.center().y - row.bottom()).abs() <= 2.0, "{line:?} {row:?}");
    release(&mut h, low);
    assert_eq!(cue_titles(&h), ["예배로 부름", "대표 기도", "설교자 카메라", "성경봉독", "찬양대", "설교"]);
    assert_eq!(live(&h), "찬양대", "끼우기만 하고 화면은 바뀌지 않는다");
    assert_eq!(h.app.core.lock().pres.live.as_ref().unwrap().deck.passage["cueIndex"], json!(4));
    assert_eq!(names(&h, COMMON), ["설교자 카메라"], "칸은 남는다");
    assert_eq!(h.app.core.lock().toast_act, Some("undo"), "알림의 되돌리기");
    // 위 절반 = 그 앞
    let from = at(&mut h, "basket-tile-설교자 카메라");
    let row = { at(&mut h, "cue-row-0"); seen("cue-row-0").unwrap() };
    let high = Pos2::new(row.center().x, row.top() + 3.0);
    drag(&mut h, from, high);
    assert_eq!(cue_titles(&h)[0], "설교자 카메라");
    // Ctrl+Z
    h.app.core.lock().undo_items(false);
    h.app.core.lock().undo_items(false);
    assert_eq!(cue_titles(&h), ["예배로 부름", "대표 기도", "성경봉독", "찬양대", "설교"]);
    // 큐시트 밖에 놓으면 아무 일도 없다
    let from = at(&mut h, "basket-tile-설교자 카메라");
    let out = at(&mut h, "pane-live");
    drag(&mut h, from, out);
    assert_eq!(cue_titles(&h).len(), 5);
    assert_eq!(names(&h, COMMON).len(), 1);
}

#[test]
fn escape_cancels_a_drag() {
    let mut h = open(orders());
    tile(&h, COMMON, "광고");
    let from = at(&mut h, "basket-tile-광고");
    let to = at(&mut h, "cue-row-1");
    drag_to(&mut h, from, to);
    key(&mut h, Key::Escape, None, Modifiers::NONE);
    assert!(!egui::DragAndDrop::has_any_payload(&h.ctx));
    release(&mut h, to);
    assert_eq!(cue_titles(&h).len(), 5);
}

#[test]
fn click_puts_next_and_double_click_sends_without_any_question() {
    let mut h = open(orders());
    h.app.core.lock().send_item(2); // 성경봉독까지
    tile(&h, COMMON, "헌금 안내");
    let p = at(&mut h, "basket-tile-헌금 안내");
    click_at(&mut h, p);
    idle(&mut h, 1);
    assert_eq!(live(&h), "성경봉독", "한 번 = '다음'에만");
    assert_eq!(preview(&h), "헌금 안내");
    idle(&mut h, 20); // 두 번 누르기 간격 밖
    let p = at(&mut h, "basket-tile-헌금 안내");
    dbl_at(&mut h, p);
    assert_eq!(live(&h), "헌금 안내", "두 번 = 바로 송출");
    assert!(h.app.core.lock().pres.live.as_ref().unwrap().visible);
    assert_eq!(preview(&h), "찬양대", "'다음' = 큐시트의 끊긴 자리 다음");
    assert!(h.app.core.lock().toast.as_ref().is_none_or(|t| t.1 != "warn"), "경고 띠 없음: {:?}", h.app.core.lock().toast);
    // 큐시트 끊긴 자리 표시
    idle(&mut h, 2);
    assert!(seen("cue-resume").is_some(), "'여기까지'");
    // F9 한 번이면 원래 흐름
    key(&mut h, Key::F9, None, Modifiers::NONE);
    assert_eq!(live(&h), "찬양대");
}

#[test]
fn direct_mode_one_click_sends_from_the_basket() {
    let mut h = open(orders());
    h.direct();
    h.app.core.lock().send_item(0);
    tile(&h, COMMON, "헌금 안내");
    let p = at(&mut h, "basket-tile-헌금 안내");
    click_at(&mut h, p);
    idle(&mut h, 1);
    assert_eq!(live(&h), "헌금 안내");
}

#[test]
fn context_menu_adds_to_service_or_common() {
    let mut h = open(orders());
    let p = at(&mut h, "cue-row-1");
    right_click(&mut h, p);
    let m = at(&mut h, "menu-basket");
    click_at(&mut h, m);
    idle(&mut h, 2);
    assert_eq!(names(&h, SERVICE), ["대표 기도"]);
    let p = at(&mut h, "cue-row-3");
    right_click(&mut h, p);
    let m = at(&mut h, "menu-basket-common");
    click_at(&mut h, m);
    idle(&mut h, 2);
    assert_eq!(names(&h, COMMON), ["찬양대"]);
}

#[test]
fn ctrl_shift_b_adds_current_slide_and_does_not_open_bible_books() {
    let mut h = open(vec![json!({ "id": "a", "type": "text", "title": "광고", "body": "첫째 장\n---\n둘째 장" })]);
    h.app.core.lock().preview_item(0);
    idle(&mut h, 2);
    let before = crate::cue_ui::side_tab(&h.ctx);
    key(&mut h, Key::B, Some(Key::B), ctrl_shift());
    assert_eq!(names(&h, SERVICE), ["첫째 장"]);
    assert_eq!(crate::cue_ui::side_tab(&h.ctx), before, "Ctrl+B(성경 책)가 가로채지 않는다");
    // 큐시트 줄을 고른 중(↑↓ 키보드)이면 순서 통째
    h.app.sel = Some(0);
    idle(&mut h, 1);
    let p = at(&mut h, "cue-row-0");
    click_at(&mut h, p);
    idle(&mut h, 2);
    key(&mut h, Key::B, Some(Key::B), ctrl_shift());
    assert_eq!(names(&h, SERVICE), ["첫째 장", "광고"]);
}

#[test]
fn ctrl_shift_number_puts_that_tile_next() {
    let mut h = open(orders());
    h.app.core.lock().send_item(0);
    tile(&h, COMMON, "로고 화면");
    tile(&h, SERVICE, "새가족 환영");
    idle(&mut h, 2);
    // 자판에 따라 Shift+2 는 '@' 같은 다른 글쇠로 온다 — 자판 자리(physical key)로 알아본다
    key(&mut h, Key::Quote, Some(Key::Num2), ctrl_shift());
    assert_eq!(preview(&h), "새가족 환영");
    assert_eq!(live(&h), "예배로 부름", "올리기만");
    key(&mut h, Key::Num1, Some(Key::Num1), ctrl_shift());
    assert_eq!(preview(&h), "로고 화면");
    key(&mut h, Key::F9, None, Modifiers::NONE);
    assert_eq!(live(&h), "로고 화면");
    // 서랍이 접혀 있어도 듣는다
    h.app.core.lock().settings.update(|d| d["rsProLayout"]["timeline"] = json!(false));
    idle(&mut h, 2);
    key(&mut h, Key::Num2, Some(Key::Num2), ctrl_shift());
    assert_eq!(preview(&h), "새가족 환영");
}

#[test]
fn delete_takes_the_selected_tile_out_and_undo_brings_it_back() {
    let mut h = open(orders());
    tile(&h, COMMON, "광고");
    let p = at(&mut h, "basket-tile-광고");
    click_at(&mut h, p);
    idle(&mut h, 20);
    key(&mut h, Key::Delete, None, Modifiers::NONE);
    assert!(names(&h, COMMON).is_empty());
    assert_eq!(cue_titles(&h).len(), 5, "큐시트 순서를 지우지 않는다");
    assert_eq!(h.app.core.lock().toast_act, Some("undo-basket"));
    h.app.apply(vec![crate::app::Act::ToastAct("undo-basket")]);
    assert_eq!(names(&h, COMMON), ["광고"]);
}

#[test]
fn tile_menu_inserts_after_selected_order_and_groups_are_made() {
    let mut h = open(orders());
    h.app.sel = Some(2);
    tile(&h, COMMON, "광고");
    let p = at(&mut h, "basket-tile-광고");
    right_click(&mut h, p);
    let m = at(&mut h, "menu-tile-insert");
    click_at(&mut h, m);
    idle(&mut h, 2);
    assert_eq!(cue_titles(&h)[3], "광고");
    // [+] 새 묶음
    let p = at(&mut h, "basket-group-add");
    click_at(&mut h, p);
    idle(&mut h, 3);
    full(&mut h, vec![Event::Text("성탄절".into())]);
    let ok = at(&mut h, "basket-ask-ok");
    click_at(&mut h, ok);
    idle(&mut h, 2);
    assert_eq!(h.app.core.lock().basket_groups().iter().map(|g| g.1.clone()).collect::<Vec<_>>(), ["성탄절"]);
    assert_eq!(h.app.basket_group(), h.app.core.lock().basket_groups()[0].0, "만든 묶음이 보인다");
}

#[test]
fn drawer_tabs_fold_float_and_timeline() {
    let mut h = open(orders());
    idle(&mut h, 3);
    assert!(seen("basket-body").is_some(), "처음 탭은 바구니");
    let p = at(&mut h, "drawer-tab-timeline");
    click_at(&mut h, p);
    idle(&mut h, 3);
    assert!(seen("basket-body").is_none());
    assert_eq!(h.app.core.lock().settings.get()["rsProLayout"]["drawerTab"], "timeline", "마지막에 본 탭을 기억");
    // 시간표 탭이어도 서랍 머리 위에 잠깐 멈추면 바구니가 열린다
    let from = at(&mut h, "cue-row-1");
    let head = at(&mut h, "basket-head");
    drag_to(&mut h, from, head);
    idle(&mut h, 12);
    assert!(seen("basket-body").is_some(), "끌면서 머리에 머물면 바구니");
    let to = at(&mut h, "basket-empty");
    full(&mut h, vec![Event::PointerMoved(to)]);
    release(&mut h, to);
    assert_eq!(names(&h, SERVICE), ["대표 기도"]);
    // 접기
    let p = at(&mut h, "pro-tl-fold");
    click_at(&mut h, p);
    idle(&mut h, 3);
    assert!(seen("basket-body").is_none() && seen("basket-head").is_some());
    let p = at(&mut h, "pro-tl-fold");
    click_at(&mut h, p);
    // 떼어 띄우기 → 제자리
    let p = at(&mut h, "drawer-float");
    click_at(&mut h, p);
    idle(&mut h, 3);
    assert!(h.app.drawer_floating() && seen("basket-body").is_some(), "뜬 창에 바구니");
    let p = at(&mut h, "drawer-float");
    click_at(&mut h, p);
    idle(&mut h, 3);
    assert!(!h.app.drawer_floating());
}

#[test]
fn library_images_drag_into_basket_and_dropped_files() {
    let mut h = open(orders());
    let dir = std::env::temp_dir().join(format!("wp-basket-ui-{}", wp_core::util::short_id("t")));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("헌금.png");
    std::fs::write(&f, b"x").unwrap();
    // 탐색기에서 파일을 바구니에 (dnd::handle 이 칸 자리를 보고 넘기는 길과 같음)
    h.app.basket_add_files(COMMON, std::slice::from_ref(&f), None);
    assert_eq!(h.app.core.lock().basket_tiles(COMMON)[0]["item"]["type"], "image");
    // 파일이 없어지면 '파일 없음' — 두 번 눌러도 송출하지 않는다
    std::fs::remove_file(&f).unwrap();
    idle(&mut h, 80); // 칸 그림 다시 보기(3초)
    h.app.core.lock().send_item(0);
    let id = h.app.core.lock().basket_tiles(COMMON)[0]["id"].as_str().unwrap().to_string();
    h.app.basket_double(&id, false);
    assert_eq!(live(&h), "예배로 부름");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 바구니가 생기기 전(2.3.0 까지)의 설정 · 저장한 작업공간 배치를 그대로 연다
#[test]
fn old_workspace_settings_open_with_basket_in_default_place() {
    use wp_core::workspace::{Pane, Workspace};
    let h = H::new(orders());
    let old = json!({"Split":{"horizontal":true,"ratio":0.25,"a":{"Pane":"Cue"},"b":{"Split":{"horizontal":true,"ratio":0.55,
        "a":{"Split":{"horizontal":false,"ratio":0.6,"a":{"Pane":"Main"},"b":{"Tabs":{"panes":["Quick","Library","Stage","Media"],"active":"Quick","collapsed":false}}}},
        "b":{"Split":{"horizontal":false,"ratio":0.5,"a":{"Pane":"Preview"},"b":{"Pane":"Live"}}}}}}});
    let saved = json!({"version":2,"active":"b-default","locked":false,"layout":old,"saved":[],"floating":[]});
    // 옛 아래 판 설정: 시간표를 켜 둔 사람
    h.app.core.lock().settings.update(|d| {
        d["rsWorkspace"] = saved.clone();
        d["rsProLayout"] = json!({ "timeline": true, "viewers": 0.5, "side": true });
    });
    let core = h.app.core.clone();
    let mut app = crate::app::App::for_test(core, std::env::temp_dir());
    assert!(app.workspace.state.visible(Pane::Basket), "새 패널은 기본 자리에");
    for p in Pane::ALL {
        assert!(app.workspace.state.visible(p), "{p:?} 가 빠지면 안 된다");
    }
    assert_ne!(app.workspace.state, Workspace::default(), "저장한 배치가 기본값으로 되돌아가지 않는다");
    // 실제 화면: 서랍이 [바구니 | 예배 시간표] 로 열리고, 옛 배치 설정은 건드리지 않는다
    let mut h2 = h;
    std::mem::swap(&mut h2.app, &mut app);
    idle(&mut h2, 3);
    assert!(seen("drawer-tab-basket").is_some() && seen("basket-body").is_some());
    assert_eq!(h2.app.core.lock().settings.get()["rsWorkspace"], saved);
}

/// 담는 자리마다: 라이브러리 찬양 · 오버레이, 본문의 가사 줄, 성경 검색 결과
#[test]
fn other_sources_library_overlay_lyric_line_and_bible_search() {
    let mut h = open(vec![json!({ "id": "a", "type": "song", "title": "찬양대", "lyrics": "첫 마디\n\n둘째 마디" })]);
    h.app.core.lock().save_song(&json!({ "title": "은혜 아니면", "lyrics": "은혜 아니면\n\n나 서지 못하네" })).unwrap();
    let o = h.app.core.lock().save_overlay(&json!({ "type": "banner", "name": "헌금", "text": "○○은행" })).unwrap();
    tile(&h, COMMON, "로고");
    // 본문 판의 가사 줄을 끌어 담기 (목록 안에서 끄는 차례 바꾸기와 같은 손동작)
    h.app.core.lock().preview_item(0);
    h.app.sel = None;
    let from = at(&mut h, "srow-1");
    let to = at(&mut h, &format!("basket-plus-{SERVICE}"));
    drag(&mut h, from, to);
    let t = h.app.core.lock().basket_tiles(SERVICE);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0]["item"]["lyrics"], "둘째 마디");
    assert_eq!(h.app.core.lock().cue.as_ref().unwrap().items[0]["lyrics"], "첫 마디\n\n둘째 마디", "차례는 바뀌지 않는다");
    // 라이브러리 찬양: 오른쪽 클릭
    crate::cue_ui::set_side_tab(&h.ctx, "library");
    let p = at(&mut h, "song-row-은혜 아니면");
    right_click(&mut h, p);
    let m = at(&mut h, "menu-basket-common");
    click_at(&mut h, m);
    idle(&mut h, 2);
    assert_eq!(names(&h, COMMON), ["로고", "은혜 아니면"]);
    // 라이브러리 찬양: 끌어 담기
    let from = at(&mut h, "song-row-은혜 아니면");
    let to = at(&mut h, &format!("basket-plus-{SERVICE}"));
    drag(&mut h, from, to);
    assert_eq!(names(&h, SERVICE).len(), 2);
    // 오버레이 담기 (탭에서 종류 이름을 오른쪽 클릭)
    h.app.basket_put(COMMON, &crate::basket_ui::Src::Overlay(o["id"].as_str().unwrap().to_string()), None);
    assert_eq!(wp_core::basket::kind(h.app.core.lock().basket_tiles(COMMON).last().unwrap()), "overlay");
    // 성경 검색 결과 줄: 오른쪽 클릭 → 담기
    crate::cue_ui::set_side_tab(&h.ctx, "cue");
    h.app.sel = None;
    h.app.core.lock().pres.preview = None;
    h.app.search = "요3:16".into();
    h.app.apply(vec![crate::app::Act::Search("요3:16".into())]);
    let p = at(&mut h, "row-0");
    right_click(&mut h, p);
    let m = at(&mut h, "menu-basket");
    click_at(&mut h, m);
    idle(&mut h, 2);
    let t = h.app.core.lock().basket_tiles(SERVICE);
    let b = t.last().unwrap();
    assert_eq!(wp_core::basket::kind(b), "bible", "{b}");
    assert!(b["item"]["ref"].as_str().unwrap().contains("3:16"), "{b}");
}

/// 자막 칸: 두 번 누르면 지금 화면 위에 켜고 끈다. 순서 줄에 놓으면 '보낼 때 켜기'
#[test]
fn overlay_tile_double_click_toggles_and_drop_on_row_attaches() {
    let mut h = open(orders());
    let o = h.app.core.lock().save_overlay(&json!({ "type": "banner", "name": "헌금", "text": "○○은행" })).unwrap();
    let id = o["id"].as_str().unwrap().to_string();
    h.app.basket_put(COMMON, &crate::basket_ui::Src::Overlay(id.clone()), None);
    h.app.core.lock().send_item(0);
    let on = |h: &H| h.app.core.lock().overlays().iter().any(|x| x["id"] == id.as_str() && x["on"] == true);
    let p = at(&mut h, "basket-tile-헌금");
    dbl_at(&mut h, p);
    assert!(on(&h));
    assert_eq!(live(&h), "예배로 부름", "화면은 그대로");
    idle(&mut h, 20);
    let p = at(&mut h, "basket-tile-헌금");
    dbl_at(&mut h, p);
    assert!(!on(&h));
    let from = at(&mut h, "basket-tile-헌금");
    let to = at(&mut h, "cue-row-2");
    drag(&mut h, from, to);
    let items = h.app.core.lock().cue.as_ref().unwrap().items.clone();
    assert_eq!(items.len(), 5, "순서로 끼우지 않는다");
    assert_eq!(items[2]["actions"]["ovOn"], id.as_str());
}
