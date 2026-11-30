//! 바구니: 담기 · 정리 · 끼우기 · 두 번 눌러 송출 · 끊긴 자리 · 한 장 담기 · 큐시트와 함께 가기

use super::*;
use crate::core::Core;

fn open(dir: &std::path::Path) -> Core {
    Core::open(dir.to_path_buf(), dir.to_path_buf(), None).unwrap()
}

fn temp() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wp-basket-{}-{}", crate::util::now_ms(), rand::random::<u32>()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bible.db"), b"").unwrap();
    dir
}

fn title(name: &str) -> Value {
    let mut it = new_item("title", name);
    it["title"] = json!(name);
    it
}

/// 큐시트 [예배로 부름, 기도, 성경봉독자리, 찬양대, 설교] 를 연 코어
fn with_cue() -> (Core, std::path::PathBuf) {
    let dir = temp();
    let mut c = open(&dir);
    c.settings.update(|s| s["output"]["autoOnSend"] = json!(false));
    c.new_cue("주일").unwrap();
    for n in ["예배로 부름", "기도", "봉독", "찬양대", "설교"] {
        c.add_item(title(n), None);
    }
    (c, dir)
}

fn song(lyrics: &str) -> Value {
    let mut it = new_item("song", "새 노래");
    it["lyrics"] = json!(lyrics);
    it
}

fn titles(c: &Core) -> Vec<String> {
    c.cue.as_ref().unwrap().items.iter().map(|x| x["title"].as_str().unwrap_or("").to_string()).collect()
}

fn live_title(c: &Core) -> String {
    c.pres.live.as_ref().map(|l| l.deck.passage["itemTitle"].as_str().unwrap_or("").to_string()).unwrap_or_default()
}

fn pv_title(c: &Core) -> String {
    c.pres.preview.as_ref().map(|d| d.passage["itemTitle"].as_str().unwrap_or("").to_string()).unwrap_or_default()
}

#[test]
fn add_move_rename_remove_undo_and_groups_persist() {
    let (mut c, dir) = with_cue();
    let a = c.basket_add(COMMON, tile_of_item(&title("로고")), None).unwrap();
    let b = c.basket_add(COMMON, tile_of_item(&title("헌금 안내")), None).unwrap();
    let s = c.basket_add(SERVICE, tile_of_item(&title("새가족 환영")), None).unwrap();
    assert_eq!(c.basket_tiles(COMMON).len(), 2);
    assert_eq!(c.basket_tiles(SERVICE).len(), 1);
    // 담은 것은 복사본: 순서 id 가 새로
    assert_ne!(c.basket_tiles(SERVICE)[0]["item"]["id"], json!(""));

    c.basket_move(&b, COMMON, Some(0)).unwrap();
    assert_eq!(c.basket_tiles(COMMON)[0]["id"], b.as_str());
    c.basket_move(&b, COMMON, Some(2)).unwrap(); // 제자리 뒤로 (옮기기 전 자리 기준)
    assert_eq!(c.basket_tiles(COMMON)[1]["id"], b.as_str());
    c.basket_rename(&b, "  온라인 헌금  ");
    assert_eq!(name(&c.basket_find(&b).unwrap().tile), "온라인 헌금");

    c.basket_move(&a, SERVICE, None).unwrap();
    assert_eq!(c.basket_tiles(COMMON).len(), 1);
    assert_eq!(c.basket_find(&a).unwrap().scope, SERVICE);

    assert_eq!(c.basket_remove(&s).as_deref(), Some("새가족 환영"));
    assert!(c.basket_find(&s).is_none());
    assert!(c.basket_undo());
    assert_eq!(c.basket_tiles(SERVICE)[0]["id"], s.as_str());

    let g = c.basket_group_new("성탄절").unwrap();
    let h = c.basket_group_new("청년 예배").unwrap();
    c.basket_add(&g, tile_of_item(&title("성탄 광고")), None).unwrap();
    c.basket_group_shift(&h, -1);
    assert_eq!(c.basket_groups().iter().map(|x| x.1.clone()).collect::<Vec<_>>(), ["청년 예배", "성탄절"]);
    c.basket_group_rename(&g, "성탄 예배");
    c.basket_clear(&g);
    assert!(c.basket_tiles(&g).is_empty());
    assert!(c.basket_undo());
    assert_eq!(c.basket_tiles(&g).len(), 1);
    c.basket_group_delete(&g);
    assert_eq!(c.basket_groups().len(), 1);
    assert!(c.basket_undo());
    assert_eq!(c.basket_groups().len(), 2);

    // 다시 켜도 그대로. 다른 큐시트를 열면 '이번 예배'만 바뀐다
    c.flush();
    let first = c.cue.as_ref().unwrap().id.clone();
    drop(c);
    let mut c = open(&dir);
    c.open_cue(&first);
    assert_eq!(c.basket_tiles(SERVICE).len(), 2);
    assert_eq!(c.basket_tiles(COMMON).len(), 1);
    c.new_cue("수요").unwrap();
    assert!(c.basket_tiles(SERVICE).is_empty());
    assert_eq!(c.basket_tiles(COMMON).len(), 1);
    assert_eq!(c.basket_groups().len(), 2, "더한 묶음은 모든 큐시트에서 보인다");
}

#[test]
fn service_tiles_travel_with_the_cue_export_import_duplicate_and_purge() {
    let (mut c, dir) = with_cue();
    let id = c.cue.as_ref().unwrap().id.clone();
    c.basket_add(SERVICE, tile_of_item(&title("새가족 환영")), None).unwrap();
    // 큐시트를 다시 저장해도 (옛 칸만 아는 저장) 바구니는 그대로
    c.save_cue();
    assert_eq!(c.basket_tiles(SERVICE).len(), 1);

    let dup = c.duplicate_cue_as(&id, None, None, false).unwrap();
    let copied = cue_tiles(&c.store, &dup.id);
    assert_eq!(copied.len(), 1);
    assert_ne!(copied[0]["id"], c.basket_tiles(SERVICE)[0]["id"]);

    let file = dir.join("out.json");
    c.export_cues_to(&[id.clone()], &file).unwrap();
    let (n, first, errs) = c.import_cue_files(&[file]);
    assert_eq!((n, errs.len()), (1, 0));
    assert_eq!(name(&cue_tiles(&c.store, &first)[0]), "새가족 환영");

    c.trash_cues(&[dup.id.clone()]).unwrap();
    assert_eq!(cue_tiles(&c.store, &dup.id).len(), 1, "휴지통에 있는 동안은 남는다");
    c.purge_cue_ids(&[dup.id.clone()]).unwrap();
    assert!(cue_tiles(&c.store, &dup.id).is_empty());
}

#[test]
fn service_needs_a_cue() {
    let dir = temp();
    let mut c = open(&dir);
    assert!(c.cue.is_none());
    assert!(c.basket_add(SERVICE, tile_of_item(&title("x")), None).is_err());
    assert!(c.basket_add(COMMON, tile_of_item(&title("x")), None).is_ok());
}

#[test]
fn insert_between_orders_keeps_screen_and_tile_and_undoes() {
    let (mut c, _dir) = with_cue();
    assert!(c.send_item(3)); // 찬양대 송출 중
    c.preview_item(4); // 설교가 '다음'
    let t = c.basket_add(COMMON, tile_of_item(&title("설교자 카메라")), None).unwrap();
    let sent_at = c.pres.live.as_ref().unwrap().sent_at;

    assert_eq!(c.basket_insert(&t, 2).unwrap(), 2);
    assert_eq!(titles(&c), ["예배로 부름", "기도", "설교자 카메라", "봉독", "찬양대", "설교"]);
    // 화면은 그대로, 송출 중 · '다음' 이 가리키는 순서 번호는 같은 순서를 따라감
    assert_eq!(c.pres.live.as_ref().unwrap().sent_at, sent_at);
    assert_eq!(live_title(&c), "찬양대");
    assert_eq!(c.pres.live.as_ref().unwrap().deck.passage["cueIndex"], json!(4));
    assert_eq!(c.pres.preview.as_ref().unwrap().passage["cueIndex"], json!(5));
    assert!(c.basket_find(&t).is_some(), "칸은 남는다");
    // 같은 칸을 또 끼워도 id 가 겹치지 않는다
    c.basket_insert(&t, 99).unwrap();
    let items = &c.cue.as_ref().unwrap().items;
    assert_eq!(items.len(), 7);
    assert_ne!(items[2]["id"], items[6]["id"]);
    // F6 끝 → 설교 (끼운 것 때문에 건너뛰지 않음)
    c.step(1);
    assert_eq!(live_title(&c), "설교");
    c.undo_items(false);
    c.undo_items(false);
    assert_eq!(titles(&c), ["예배로 부름", "기도", "봉독", "찬양대", "설교"]);
}

#[test]
fn send_leaves_the_mark_and_next_is_the_following_order() {
    let (mut c, _dir) = with_cue();
    assert!(c.send_item(2)); // 봉독까지
    let t = c.basket_add(COMMON, tile_of_item(&title("설교자 카메라")), None).unwrap();

    c.basket_send(&t).unwrap();
    let l = c.pres.live.as_ref().unwrap().deck.clone();
    assert_eq!(l.passage["itemTitle"], "설교자 카메라");
    assert_eq!(l.passage["cueIndex"], json!(-1));
    assert_eq!(l.passage["basket"]["tile"], t.as_str());
    assert_eq!(c.basket_resume_index(&l.passage), Some(2));
    assert_eq!(pv_title(&c), "찬양대", "'다음' = 끊긴 자리의 다음 순서");
    // F9 한 번이면 원래 흐름
    c.send_preview();
    assert_eq!(live_title(&c), "찬양대");
    assert_eq!(c.pres.live.as_ref().unwrap().deck.passage["cueIndex"], json!(3));

    // 바구니 것에서 F6 → 끊긴 자리 다음 / F5 → 끊긴 그 순서
    c.basket_send(&t).unwrap();
    c.step(1);
    assert_eq!(live_title(&c), "설교");
    c.basket_send(&t).unwrap();
    c.step(-1);
    assert_eq!(live_title(&c), "설교", "F5 = 끊긴 그 순서");
    // 외부 단추(리모컨 · 스트림덱)의 cue-next 도
    c.send_item(1);
    c.basket_send(&t).unwrap();
    crate::trigger::advance_live_cue(&mut c, 1).unwrap();
    assert_eq!(live_title(&c), "봉독");
    // 바구니를 두 번 이어 보내도 끊긴 자리는 마지막 큐시트 순서
    c.send_item(0);
    c.basket_send(&t).unwrap();
    let u = c.basket_add(COMMON, tile_of_item(&title("헌금 안내")), None).unwrap();
    c.basket_send(&u).unwrap();
    assert_eq!(c.basket_resume_index(&c.pres.live.as_ref().unwrap().deck.passage), Some(0));
    assert_eq!(pv_title(&c), "기도");
}

#[test]
fn double_click_right_after_single_click_sends_once() {
    let (mut c, _dir) = with_cue();
    c.send_item(0);
    let t = c.basket_add(COMMON, tile_of_item(&title("광고")), None).unwrap();
    c.basket_preview(&t).unwrap(); // 한 번: '다음'에만
    assert_eq!(live_title(&c), "예배로 부름");
    assert_eq!(pv_title(&c), "광고");
    c.basket_send(&t).unwrap(); // 두 번: 송출
    assert_eq!(live_title(&c), "광고");
    let (v, at) = (c.pres.version, c.pres.live.as_ref().unwrap().sent_at);
    c.basket_send(&t).unwrap(); // 바로 또 두 번 눌러도 다시 보내지 않음
    assert_eq!((c.pres.version, c.pres.live.as_ref().unwrap().sent_at), (v, at));
    assert_eq!(pv_title(&c), "기도");
}

#[test]
fn direct_mode_single_click_sends() {
    let (mut c, _dir) = with_cue();
    c.settings.update(|s| s["previewMode"] = json!(false));
    c.send_item(1);
    let t = c.basket_add(COMMON, tile_of_item(&title("광고")), None).unwrap();
    c.basket_preview(&t).unwrap();
    assert_eq!(live_title(&c), "광고");
    assert_eq!(pv_title(&c), "광고", "바로 송출에는 '다음 대기'가 없다");
    c.step(1);
    assert_eq!(live_title(&c), "봉독");
}

#[test]
fn one_slide_copy_is_that_slide_only_and_follows_edits() {
    let (mut c, _dir) = with_cue();
    c.add_item(song("[1절]\n첫 줄\n둘째 줄\n\n[후렴]\n후렴 첫 줄\n후렴 둘째 줄\n\n[2절]\n셋째 마디"), None);
    let i = c.cue.as_ref().unwrap().items.len() - 1;
    let deck = c.item_deck(i).unwrap();
    assert_eq!(deck.slides.len(), 3);
    let tile = c.basket_tile_of_slide(&deck, 1).unwrap();
    assert!(is_one_slide(&tile));
    assert_eq!(kind(&tile), "song");
    let t = c.basket_add(SERVICE, tile, None).unwrap();
    // 원본을 고쳐도 칸은 그대로
    c.cue.as_mut().unwrap().items[i]["lyrics"] = json!("바뀐 가사");
    c.save_cue();
    let d = c.basket_deck(&t).unwrap();
    assert_eq!(d.slides.len(), 1);
    assert_eq!(d.slides[0]["parts"], deck.slides[1]["parts"]);
    assert_eq!(d.slides[0]["label"], deck.slides[1]["label"]);
    // 끼우면 한 장짜리 순서
    let at = c.basket_insert(&t, 0).unwrap();
    let d = c.item_deck(at).unwrap();
    assert_eq!(d.slides.len(), 1);
    assert_eq!(d.slides[0]["parts"], deck.slides[1]["parts"]);
    // 끼운 순서의 가사를 고치면 고친 대로
    c.cue.as_mut().unwrap().items[at]["lyrics"] = json!("새 가사");
    let d = c.item_deck(at).unwrap();
    assert_eq!(d.slides[0]["parts"][0]["text"], "새 가사");
}

#[test]
fn one_page_of_a_slideshow_and_whole_order() {
    let (mut c, dir) = with_cue();
    for n in ["a.png", "b.png", "c.png"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let p = |n: &str| dir.join(n).to_string_lossy().to_string();
    let mut it = new_item("slideshow", "사진");
    it["images"] = json!([p("a.png"), p("b.png"), p("c.png")]);
    c.add_item(it, Some(0));
    let deck = c.item_deck(0).unwrap();
    let one = c.basket_tile_of_slide(&deck, 2).unwrap();
    assert_eq!(kind(&one), "image");
    assert_eq!(one["item"]["image"], json!(p("c.png")));
    let whole = c.basket_tile_of_cue(0).unwrap();
    let a = c.basket_add(COMMON, one, None).unwrap();
    let b = c.basket_add(COMMON, whole, None).unwrap();
    assert_eq!(c.basket_deck(&a).unwrap().slides.len(), 1);
    assert_eq!(c.basket_deck(&b).unwrap().slides.len(), 3);

    // 파일이 없어지면 '파일 없음' 이고 송출하지 않는다
    std::fs::remove_file(dir.join("c.png")).unwrap();
    assert!(c.basket_missing(&c.basket_find(&a).unwrap().tile).is_some());
    c.send_item(1);
    let before = live_title(&c);
    assert!(c.basket_send(&a).unwrap_err().contains("c.png"));
    assert!(c.basket_preview(&b).is_err());
    assert_eq!(live_title(&c), before);
}

#[test]
fn audio_tile_plays_and_leaves_the_screen() {
    let (mut c, dir) = with_cue();
    std::fs::write(dir.join("bg.mp3"), b"x").unwrap();
    c.send_item(1);
    let mut it = new_item("audio", "배경 음악");
    it["file"] = json!(dir.join("bg.mp3").to_string_lossy().to_string());
    let t = c.basket_add(COMMON, tile_of_item(&it), None).unwrap();
    c.basket_send(&t).unwrap();
    assert_eq!(live_title(&c), "기도");
    assert!(c.take_pending_audio().is_some());
}

#[test]
fn overlay_tile_toggles_and_attaches_to_an_order() {
    let (mut c, _dir) = with_cue();
    let o = c.save_overlay(&json!({ "type": "banner", "name": "헌금 계좌", "text": "○○은행" })).unwrap();
    let id = o["id"].as_str().unwrap().to_string();
    let tile = c.basket_tile_of_overlay(&id).unwrap();
    assert_eq!(kind(&tile), "overlay");
    let t = c.basket_add(COMMON, tile, None).unwrap();
    c.send_item(0);
    let before = live_title(&c);
    assert!(c.basket_toggle_overlay(&t).unwrap());
    assert!(c.basket_overlay_on(&c.basket_find(&t).unwrap().tile));
    assert_eq!(live_title(&c), before, "지금 화면 위에 켤 뿐");
    assert!(!c.basket_toggle_overlay(&t).unwrap());
    // 줄 사이에는 못 넣고, 순서에 '보낼 때 켜기'
    assert!(c.basket_insert(&t, 1).is_err());
    c.basket_attach_overlay(&t, 2).unwrap();
    assert_eq!(c.cue.as_ref().unwrap().items[2]["actions"]["ovOn"], id.as_str());
    c.send_item(2);
    assert!(c.basket_overlay_on(&c.basket_find(&t).unwrap().tile));
    // 원본을 지워도 칸에서 되살린다
    c.delete_overlay(&id);
    assert!(c.basket_toggle_overlay(&t).unwrap());
    assert!(c.overlays().iter().any(|x| x["id"] == id.as_str() && x["on"] == true));
}

#[test]
fn name_tag_tile_brings_back_its_own_person() {
    let (mut c, _dir) = with_cue();
    c.show_name_tag("홍길동 목사", "담임").unwrap();
    let id = c.overlays().iter().find(|o| o["type"] == "name").unwrap()["id"].as_str().unwrap().to_string();
    let tile = c.basket_tile_of_overlay(&id).unwrap();
    assert_eq!(name(&tile), "홍길동 목사");
    let t = c.basket_add(COMMON, tile, None).unwrap();
    c.show_name_tag("김철수 장로", "").unwrap();
    assert!(!c.basket_overlay_on(&c.basket_find(&t).unwrap().tile));
    assert!(c.basket_toggle_overlay(&t).unwrap());
    assert_eq!(c.name_tag_on().unwrap()["name"], "홍길동 목사");
}

#[test]
fn whole_order_tile_runs_its_send_actions() {
    let (mut c, _dir) = with_cue();
    let mut it = title("로고 순서");
    it["actions"] = json!({ "logo": "on" });
    let t = c.basket_add(COMMON, tile_of_item(&it), None).unwrap();
    c.basket_send(&t).unwrap();
    assert!(c.layers.logo);
}
