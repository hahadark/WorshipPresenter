# 외부 큐 연동 (2026-11-30, 2027 신년축복성회 중계용)

자막 담당이 설치판에서 곡·슬라이드를 넘기면 바깥 큐 페이지(예: 신년성회 중계 큐 `https://nyc2027-cue.hahadark-media.workers.dev`, 저장소 `F:\aside\newyear2027-praise` — 로컬 git 만)의 "지금/다음"이 저절로 따라간다.

## 설치판

- 설정 → 원격 · 장비 연결 → `외부 큐 연동` (켜기) · `외부 큐 주소` · `외부 큐 PIN · 연동 토큰`(가려서 보임) · `외부 큐 연동 상태`(마지막으로 보낸 곡·부분·결과, `지금 보내 보기`). 설정 키 `cueLink {enabled, url, token}` (기본 꺼짐).
- 코드: `crates/wp-core/src/cuelink.rs`
  - `install` (main.rs prepare): 코어 알림(`Ev::Live`)을 지켜보는 스레드. 잠금 안에서는 신호만 만들고 바로 놓는다. 같은 곡·같은 슬라이드면 다시 보내지 않는다.
  - 전송 스레드는 가장 최근 신호 하나만 들고 `POST <주소>/api/follow` (`Authorization: Bearer <토큰>`, 연결 1.5초 · 전체 3초). 실패는 로그만 남기고 1→2→4…10초 간격으로 마지막 신호를 다시 보낸다. 송출·넘김은 네트워크를 기다리지 않는다 (시험 `blackholed_server_does_not_slow_live`: 응답 없는 서버에서 넘김 최대 < 50ms).
  - 신호 `{title, label, part, parts, index, count, itemType, visible, cueIndex, sid, seq, at, app}`. `label` = 슬라이드 부분 이름: `slide.part`(부분 표시) → 찬양 가사에 `[V1]` 같은 이름표가 있을 때만 `slide.label`(나눈 꼬리 `-2` 뺌). 이름표 없는 가사·PPT 의 번호 이름표(1, 2, …)는 보내지 않는다. `parts` = 순서 안의 부를 차례(같은 부분이 이어지는 나눈 슬라이드는 한 차례, 같은 후렴을 또 부르면 새 차례), `part` = 그 안의 지금 자리. 성경 · 음악 순서는 보내지 않는다.
  - `apply_marks` (core.rs item_deck): 순서의 `partMarks` ("V1 V1 C V2 C", `-` 는 비움)를 `slide.part` 로. 찬송가·PPT 는 원래 슬라이드 번호(이름표) 차례, 찬양·공지는 글 묶음(`src`) 차례. 편집칸 `부분 표시` 는 외부 큐 연동을 켰을 때만 보인다 (app.rs).
- **가사 이름표 `[C]` `[B]` `[E]` 는 코드로 읽혀 이름표가 되지 않는다** (`slides.rs CHORD`). 후렴은 `[후렴]`, 브릿지는 `[브릿지]`, 부를 순서에서는 `C` `B` 줄임 그대로. 이름 규칙 표는 바깥 큐 저장소 README "부분 이름 규칙".
- 점검: `WP_SHOT_OFFSCREEN=1` 이면 `--shot` 창을 화면 밖 · 작업 표시줄 없이 띄운다. `--settings-goto <항목 id>` 는 설정을 열고 그 항목으로 스크롤.
- 가사 작업(바깥 저장소 `lyrics/`)은 `[V1]` `[Chorus]` `[Chorus-2]`(한 부분의 둘째 장) `[Bridge]` `[Pre]` `[Tag]` `[End]` 를 쓴다. 신호의 부분 이름은 꼬리 `-숫자`(겹쳐도 `Chorus-2-1`)를 모두 뗀 것이고, `-2` 이상이 붙은 장은 앞 장과 같은 차례로 센다.
- 점검 `crates/wp-core/examples/cuelink_dump.rs <큐시트.json>`: 순서마다 모든 슬라이드의 신호를 JSON 줄로. 바깥 저장소 `tools/check-cues.mjs` 가 이것을 큐 페이지 규칙에 넣어 본다 (2026-11-30 가사 큐시트 56개 중 54개가 모든 칸을 차례대로, 열려라 에바다 2개는 `간주` 슬라이드가 없어 그 칸만 건너뜀).
- 시험 구동기 `crates/wp-core/examples/cuelink_drive.rs` (창 없음, 표준 입력 `send N` · `step ±1` · `blackhole` · `status`). 바깥 큐 저장소의 `tools/e2e-follow.mjs` 가 `WP_CUELINK_DRIVER` 로 부른다.

## 교회 중계 큐 (웹 계정, 2026-11-30 밤)

- 설정 → **웹 계정 · 클라우드**(새 분류). 위 외부 큐 칸은 이 분류의 '고급'으로 옮겼다(값 그대로). 웹 계정으로 로그인한 뒤 '중계 큐 자동 따라가기'(`cueLink.church`)를 켜면 웹판의 우리 교회 중계 큐(`<웹판>/c/<교회>/cue/api/follow`, `Bearer <교회>.<PC 열쇠>`)로 같은 신호를 보낸다. 외부 큐(`cueLink.enabled`)가 켜져 있으면 그쪽이 먼저.
- 편집칸 `부분 표시` 는 외부 큐나 교회 중계 큐를 켰을 때 보인다. 로그인 · 열쇠 · 보안은 `wp_core::webacct` · `keystore`, 웹판 쪽 문서는 웹판 줄의 docs/web/desktop-login.md · church-cue.md.

## 큐 Worker (바깥 저장소)

`worker/follow.js` 가 곡 이름(띄어쓰기·괄호·앞 번호 무시, 악보 제목·별칭)으로 곡을 찾고, 부를 차례를 큐시트 진행 순서(반복만큼 펼침)와 맞대어 칸을 고른다. 반복(C×3)은 같은 칸에 머문다. 못 찾으면 곡만. 진행자가 손으로 넘기면 15초 동안 자동 신호를 쉬고(손으로 넘긴 값 우선), 진행자 화면에 `자동 따라가기` 켜기·끄기와 마지막 자동 신호가 보인다.
