# AI 채팅으로 슬라이드 고치기 · 화면 구성 단추 줄 (2026-11-30 구현, 릴리스 전)

시안 · 사관님 확정 결정 11개: `docs/proposals/ai-chat-and-scenes/` (seanettle 작업 폴더, README.md '확정 결정'). 결정은 그대로 따랐다.

## 1. 화면 구성 단추 줄 (OBS 장면처럼)

**쓰는 법**: 화면 → 화면 구성 편집… 에서 구성을 하나라도 만들면 보기 판(다음 · 송출 중 뷰어) 바로 아래에 단추 줄이 생긴다.
만든 구성이 없으면 줄을 그리지 않는다 (2.2.0 화면 그대로).

- 단추 = 작은 그림 · 이름 · 단축키. 송출 중인 구성은 빨강 테두리, 다음 구성은 노랑 테두리.
- 기본은 **미리 보고 바꾸기**: 단추(또는 Ctrl+1~9)를 누르면 오른쪽 '다음 구성' 칸에만 올라가고, **[전환] · Shift+F9** 를 눌러야 나간다. 올리는 동안 출력에는 아무 일 없다.
- 바꿀 출력은 줄 머리 [예배당 | OBS | 추가 출력 … | 모두], 기본 **방송(OBS)**.
- 바꾼 구성은 **다음 순서로 넘어가면 원래대로**(지금 한 번). 머리의 **고정** 을 켠 사람만 순서가 넘어가도 남고, 고정을 끄면 바로 풀린다.
- 오른쪽 클릭: 다음 구성에 올리기 · 바로 바꾸기 · 고정해서 바꾸기 · 구성 편집… · 단추 줄 설정… · 단추 줄에서 빼기.
- 화면 → 화면 구성 단추 줄… : 단추 차례(= 단축키) · 더하기 · 빼기, 누르면(미리 보고 / 바로), 바꾼 구성은(지금 한 번 / 고정), 바꿀 출력.
- 단축키: Ctrl+1~9 올리기 · Shift+F9 전환 (설정 → 단축키에서 바꿀 수 있음, `sceneSlot1~9` · `sceneTake`). 글 쓰는 칸에 있을 때는 Ctrl+숫자가 듣지 않는다.
  Shift+F9 는 F9(미리보기 송출)보다 먼저 받는다 — egui 는 단축키의 Shift 를 덜 따져서 F9 가 먹을 수 있었다.
- 외부 단추: `/api/trigger/scene?output=overlay&id=…&stage=1`(올리기만) · `/api/trigger/scene-take?output=overlay`([전환]).

**저장**: 설정 `sceneBar {ids, output, studio, pin, folded}` (덧붙인 키). 올린 '다음 구성' 과 고정은 저장하지 않는다(코어 `b.scene_stage` · `SceneOnce.pinned`).
출력 데이터 · output.js 는 바꾸지 않았다 — [전환] 은 지금 있는 `trigger_scene`('지금 한 번') 길을 그대로 탄다.

**코드**: 코어 `scenectl.rs` (scene_bar · scene_stage · scene_take · scene_switch · scene_bar_press · set_scene_bar), 화면 `scenebar_ui.rs`, 자리 `prolayout_ui.rs`.

## 2. AI 채팅으로 슬라이드 고치기 (인스펙터 'AI' 탭)

**쓰는 법**: 큐시트에서 순서를 고르고 인스펙터 [AI] 탭(또는 메뉴 AI → AI 채팅으로 슬라이드 고치기)에서 말을 쓰고 Enter.
카드에 바뀔 줄(−/+)이 나오고 **[적용]** 을 눌러야 큐시트가 바뀐다. 적용 뒤 Ctrl+Z(또는 카드의 [되돌리기]) 한 번에 모두 되돌린다.

- 편집 명령은 7개뿐: replace_text · resplit · set_part_marks · set_order · set_key · edit_slide · ask_user. 송출 · 삭제 · 순서 넣기 · 설정은 명령이 없다.
- 검사기(`slidechat::validate`)가 찾을 글이 그 줄에 정말 있는지 · 묶음 이름 · 범위 · 키 모양 · 부를 순서 이름을 보고, 틀린 명령은 빼고 까닭을 보인다. 틀린 답이면 아무것도 바꾸지 않는다.
- 송출 중인 순서: 카드 머리 빨강 '송출 중' + 보통 단추 [큐시트에만 적용]. LIVE 덱(보낸 때의 사본)은 그대로이고 다시 보낼 때부터 바뀐다. 나누기 설정(item.split)은 건드리지 않는다.
- 계획 때의 순서 지문이 적용 때와 다르면(편집칸 · 웹 편집기 · 동기화로 그 사이 바뀜) 적용하지 않는다.
- 장 나눔이 바뀌면 `partMarks`(외부 큐 연동과 같은 칸)를 묶음대로 다시 맞춘다.
- 큐시트 일(순서 넣기 · 복제 …)은 '말로 시키기' 로 넘긴다. 앞 대화 6번을 같이 보내고, 프로그램을 끄면 대화는 사라진다.

**연결** (AI → AI 설정 → 'AI 채팅 (슬라이드 고치기) 연결', 설정 `ai.slidechat {engine, agyModel, apiModel, fallback, timeoutSec}`):
- 먼저 Antigravity CLI(`agy`, Gemini 구독) — 기본 모델 `gemini-4-hydrogen-low`, `gemini-3.8-flash-low` 로 바꿀 수 있음. `%LOCALAPPDATA%\agy\bin\agy.exe` 또는 PATH.
  빈 임시 폴더 · 창 없이 · `--json-schema`(답 모양 고정) · `--input-format stream-json`(말을 표준 입력으로, `{"event":"user","message":{"content":…}}`) · `--print-timeout`.
  끝나면 **그 대화 id 만** `agy conversations clean -y <id>` (UUID 모양이 아니면 부르지 않음, 따로 도는 스레드에서 약 0.4초 — 프로그램을 끌 때 끝나기를 3초까지 기다림). `--dangerously-skip-permissions` 는 쓰지 않는다. 프로그램을 끌 때 남은 agy 는 묶음째 끝낸다.
- 구독 한도 · CLI 없음 · 로그인 안 됨일 때만 오픈라우터(`google/gemini-3.5-flash-lite`, 도구 호출 strict). AI 설정의 키 · 주소가 오픈라우터일 때만 (DeepSeek · OpenAI 키로는 보내지 않음).
  카드에 한 줄 알림. 느리기만 할 때(40초)는 넘기지 않고 [다시] · [이번만 오픈라우터로].
- 처음 쓸 때 동의 창 (`aiConsent.slidechat`, 저작권 가사가 Google 또는 오픈라우터로 감을 알림).
- 실행 · 시간 제한 · 프로세스 정리 · 한도 문구 틀은 신학서재 `studycli.rs`(GPL-3.0-or-later, 사관님 허락)에서 옮겼고 agy 부분은 새로 썼다. 2026-11-30 실측 한도 문구 `Individual quota reached … Resets in …` · `RESOURCE_EXHAUSTED` · 429 를 넣었다.

**코드**: 코어 `slidechat.rs` · `agycli.rs` · `aihelp::chat_tools`, 화면 `slidechat_ui.rs`, AI 설정 `ai_ui.rs slidechat_settings`.

## 3. 시험 · 실측

| 무엇 | 결과 |
|---|---|
| 전체 (origin/rust 849ceff 바구니 위로 다시 얹은 뒤) | wp-core 425 통과 · 22 제외, wp-app 303 통과 · 1 제외, wp-output 1 |
| 코어 새 시험 | scenectl::bar_tests 4 · slidechat::tests 8 · agycli::tests 4 (가짜 agy .cmd 로 한도 · 성공 · 늦음 · 없음) |
| 화면 합성 시험 | chatscene_tests 3 — 구성이 없으면 줄 없음 · Ctrl+2 올리기 · Shift+F9 전환이 F9 송출로 먹지 않음 · 글 쓰는 중 Ctrl+3 안 들음 · 접기 · AI 탭 Enter → 카드 → [큐시트에만 적용] → LIVE 그대로 · 검사기 거절 · 되돌리기 · 큐시트 일 넘기기 |
| 실제 웹 출력 | `node tools/scenes/e2e-bar.js --exe target\debug\wp-app.exe --out <폴더> --fake-cam` 13개: 올리는 동안 151프레임 방송 그대로, [전환] 동안 152프레임 같은 video 요소 · 재생 계속, 옮겨 가기 0.38~0.40초, 다음 순서에서 원래대로, 페이지 다시 열지 않음. 다시 얹은 뒤 첫 번(빌드 직후 기계가 바쁨)은 머리 없는 엣지가 프레임을 그리지 않아 기록이 비어 4개 실패(그때도 같은 video 요소 · 재생 중), 이어 세 번 연속 13/13 |
| 오픈라우터 실제 8문장 | 8/8 (5번은 AI 가 없는 낱말 '평안' 을 바꾸려 했고 검사기가 막음), 평균 1.1초, 한 번 약 0.6~0.8원 |
| agy(Gemini 구독) 실제 8문장 | 8/8 (2026-12-01 01시, gemini-4-hydrogen-low, stream-json 표준 입력 + --json-schema), 평균 9.0초 · 가장 늦음 11.0초. 5번은 AI 가 처음부터 되물음. 8번 모두 그 대화만 지워짐 (다른 대화 그대로) |
| 실제 앱 캡처 | 오픈라우터 카드(1.3초 · 약 0.7원) · agy 송출 중 카드(9.9초, [큐시트에만 적용]) · 단추 줄(다음 구성 · [전환]) |

실제 AI 점검: `WP_SLIDECHAT_LIVE=agy cargo test -p wp-core --lib -- --ignored slidechat_live --nocapture` (`=api` 면 `OPENROUTER_API_KEY` 필요).
점검 인자: `--chat "<말>"`(AI 탭을 열고 보냄, `--item N` 이 대상) · `--scene-stage N`(단추 N 누름) · `--ins-tab ai`.

## 4. 하지 않은 것 · 확인 못 한 것

- 가운데 본문 목록에 바뀔 줄을 점선으로 같이 보이기 (시안 그림 1) — 카드에만 보인다.
- set_key 를 라이브러리 곡에도 저장하는 체크 (시안: 기본 꺼짐) — 순서의 key 만.
- 2단계: 찬송가 · PPT 꺼낸 글, 성경 나누기 설정, '모든 찬양 2줄로' 같은 여러 순서 한 번에.
- 단추 줄: 한 번만 쓸 전환 고르기 · 단추 복제 · 단축키 바꾸기 메뉴 · 휴대폰 리모컨 웹 화면의 올리기/전환 단추 · 인스펙터 '이 구성의 요소' 눈 켜고 끄기 (시안 6절 3단계).
- 맥: agy 경로(~/.local/bin/agy)를 찾지만 맥에서 돌려 보지 않았다.
