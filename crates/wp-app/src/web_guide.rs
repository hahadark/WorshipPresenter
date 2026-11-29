//! [웹판] 처음 안내 · 도움말 메뉴 — 브라우저와 무관한 부분 (설치판 시험으로 돌린다). 그리는 것은 web/guide.rs.
//! 2026-11-29 사관님 "사용법을 잘 안내해. 설치판은 뭐 하라는 거야?"
use crate::menubar::{Item, Menu, Sub};

/// 처음 안내에 보일 것 (제목, 글). 짧고 쉬운 말로 — 자세한 것은 /help
pub const TIPS: &[(&str, &str)] = &[
    ("큐시트 · 송출", "왼쪽 큐시트에서 순서를 누르면 미리보기, 위의 [송출](F9)로 내보냅니다. 다음 장 F6 · 이전 장 F5. 고친 것은 클라우드에 바로 저장됩니다."),
    ("예배당 화면", "'송출 → 예배당 화면 켜기·끄기'(Ctrl+Shift+F)로 창을 열어 둘째 모니터로 옮기세요. 브라우저가 창 배치를 물으면 허용, 전체 화면은 F11. 다른 PC · TV 는 주인 화면의 '기기 열쇠 → 출력 화면 · OBS'."),
    ("처음 열 때", "성경을 받느라 30초~1분 걸립니다 (다음부터는 바로)."),
    ("교회 PC 의 설치판", "지금 설치판(2.2.0)은 웹과 따로 돕니다. 둘 중 편한 것을 쓰시면 됩니다."),
];

/// 설정에 '안내를 봤음' 을 적는 칸 (이 브라우저의 설정 — localStorage)
pub const SEEN_KEY: &str = "webGuideSeen";

/// 처음 안내를 띄울까: 로그인했고 · 둘러보기가 아니고 · 아직 닫지 않았으면
pub fn should_show(seen: bool, authed: bool, demo: bool) -> bool {
    authed && !demo && !seen
}

/// 웹의 '도움말' 메뉴: 설치판용 안내(GitHub 설명서 · README · OBS · 새 소식)는 빼고 맨 앞에 '웹 사용 안내' · '처음 안내 다시 보기'
pub const HIDE: &[&str] = &["a:help-manual", "a:help-readme", "a:help-obs", "a:help-news"];
pub fn web_help(menus: &mut [Menu]) {
    let Some(m) = menus.iter_mut().find(|m| m.label == "도움말") else { return };
    m.items.retain(|i| !HIDE.contains(&i.id));
    let item = |id: &'static str, label: &'static str, desc: &'static str| Item { id, label, desc, key: String::new(), check: None, sub: Sub::No };
    m.items.insert(0, item("a:help-web", "웹 사용 안내", "도움말 페이지 (새 탭)"));
    m.items.insert(1, item("a:help-intro", "처음 안내 다시 보기", ""));
    m.items.insert(2, item("-", "", ""));
    while m.items.get(3).is_some_and(|i| i.id == "-") {
        m.items.remove(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_shows_once_for_logged_in_people() {
        assert!(should_show(false, true, false), "처음 들어온 사람");
        assert!(!should_show(true, true, false), "닫은 뒤에는 안 뜸");
        assert!(!should_show(false, false, false), "로그인 전");
        assert!(!should_show(false, true, true), "둘러보기");
        let all: String = TIPS.iter().map(|(h, t)| format!("{h} {t}")).collect();
        assert!(all.contains("따로 돕니다") && !all.contains("설치판에서 하세요"), "설치판은 따로 돈다는 말만");
    }

    #[test]
    fn web_help_menu_points_to_web_guide() {
        let mut m = crate::menubar::menus();
        web_help(&mut m);
        let help = m.iter().find(|x| x.label == "도움말").unwrap();
        let ids: Vec<&str> = help.items.iter().map(|i| i.id).collect();
        assert_eq!(&ids[..2], &["a:help-web", "a:help-intro"]);
        assert!(HIDE.iter().all(|h| !ids.contains(h)), "설치판용 안내는 웹에서 뺌: {ids:?}");
        assert!(ids.windows(2).all(|w| !(w[0] == "-" && w[1] == "-")), "구분선이 겹치지 않음");
    }
}
