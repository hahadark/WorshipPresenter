# 웹 계정으로 설치판 로그인 (2026-11-30)

시안: `docs/proposals/web-login-cue/index.html` (가지 hahadark/web-login-cue-mockup, 155e502). 사관님이 끝의 Q1~Q8 을 모두 추천안으로 정함.
교회별 중계 큐는 [church-cue.md](church-cue.md).

## 사관님 결정과 구현

| | 결정 (추천안) | 구현 |
|---|---|---|
| Q1 | PC 열쇠는 계정 단위 | `desktop_keys.subject` (구글 `google:…` · Access · 비밀번호 계정). 교회 고르기만 바꾸면 그 교회로. 비밀번호 계정(`pw:`)은 교회마다 다른 사람일 수 있어 승인한 교회로만 묶음 |
| Q2 | 설정 → [웹 계정 · 클라우드] 탭으로 통합 | `settings_items::Cat::Account` · `webacct_ui.rs`. 메뉴 연결 → 웹 계정 · 클라우드(`d:cloud`). 웹판 줄은 클라우드 연결 창도 이 분류로(`webacct_extra.rs`) |
| Q3 | 루프백 우선 + 6자리 확인 코드, 막히면 1회용 코드 | 아래 '흐름' |
| Q8 | 기존 값 보존 + 로그인 뒤 한 번 묻기 | 외부 큐(`cueLink.enabled · url · token`)는 '고급'에 그대로, 켜져 있으면 그쪽이 먼저. 로그인 뒤 '교회 중계 큐로 바꿀까요?' 한 번(`webAccount.askCue`). 웹판 줄의 수동 클라우드 열쇠는 `cloud.source` 를 정하지 않았으면 그대로 쓰고 [웹 계정으로 바꾸기] |

## 흐름

1. 설치판 [웹 계정으로 로그인] (`wp_core::webacct::start_login`): 127.0.0.1 빈 포트에 받는 곳을 열고, PKCE verifier(이 PC 에만) → `POST /auth/desktop/start {challenge, port, name, app, os}` → `{id, code(6자리), url, expiresAt}`.
2. 기본 브라우저로 승인 화면 `/auth/desktop/approve?r=<id>` (로그인 안 했으면 `/login?next=…` → 구글 등). 화면에 확인 코드 · PC 이름(고칠 수 있음) · 계정 · 연결되는 교회.
3. [이 PC 연결 허용] → `POST /auth/desktop/approve {r, name, csrf}` → 서버가 기억한 포트로 `http://127.0.0.1:<포트>/callback?r=&x=` 로 한 번 이동.
4. 설치판 받는 곳이 자기 요청 번호(r)인지 보고 `POST /auth/desktop/token {id, verifier, x}` → `wpd1_<id>_<비밀>` → Windows 자격 증명 관리자(맥 키체인)에 넣고 브라우저를 끝 화면 `/auth/desktop/done?r=` 로 돌려보냄.
5. 루프백이 막힌 PC: 브라우저가 연결 오류로 끝나면 뒤로 → 승인 화면이 '허용했습니다' + 마무리 코드(K7M-492) → 설치판 [코드 직접 입력] → `token {id, verifier, manual}`.

교회 일: `Authorization: Bearer <교회>.wpd1_…` — 설치판 연결 열쇠(`교회.열쇠`)와 같은 자리라 송출 중계(`/bridge`) · 자료 동기화(`/api/v1/sync` · 파일) · 중계 큐 신호가 그대로 받는다 (`auth.verify` → `desktop/keys.mjs verifyChurchKey`). 계정 길: `GET /api/v1/desktop/me` · `POST /api/v1/desktop/logout` (`Bearer wpd1_…`).

## 지키는 것 (보안)

- 구글 비밀번호 · 토큰은 설치판에 오지 않는다. 서버에는 PC 열쇠의 HMAC 만, 교환 코드 · 마무리 코드는 저장하지 않고 요청 id · 승인 시각에서 다시 계산.
- 설치판: 열쇠는 보관함에만(설정 파일 · 로그 · 상태 파일에 없음, 끝에서 끝 시험이 자료 폴더 전체에서 `wpd1_` 를 찾아봄). 보관함이 없으면 로그인하지 않음(평문 대신 쓰지 않음). 보관함 이름은 자료 폴더마다 달라 점검 실행(`--data`)이 실제 로그인을 건드리지 않음.
- 열린 리디렉션 없음: 루프백 주소는 start 때 설치판이 보낸 포트로 서버가 만든다(127.0.0.1 고정). 로그인 뒤 돌아올 곳은 `safeNext`(이 사이트 안 경로만).
- 승인 CSRF: 같은 곳(origin) + `x-worshipcue: 1` + 요청 id 와 지금 로그인(쿠키 열쇠 칸)에 묶인 HMAC 표. 승인 화면은 `frame-ancestors 'none'` · `X-Frame-Options: DENY`.
- 코드: 1회 · 5분 · 틀리면 5번까지(그 뒤는 맞는 코드도 안 됨) · verifier(PKCE)가 맞아야 → 코드가 새어도 다른 PC 가 받지 못함. 설치판 받는 곳은 자기 요청 번호만 받음(남의 계정으로 로그인시키기 막기).
- 열쇠: 마지막 사용 뒤 180일 만료(하루 한 번 늘림) · 계정마다 10대(넘으면 가장 오래 안 쓴 PC 를 끊고 끝 화면에 알림) · 설치판 로그아웃은 웹판 열쇠도 끊음 · 사람 계정을 지우거나 역할이 빠지면 바로 못 씀.
- 주인 화면 '로그인된 설치판 PC' (`GET /api/v1/desktops` · `PATCH`(이름) · `DELETE`(끊기)): 끊기는 **그 교회만** 막는다(계정 단위 열쇠라 다른 교회는 그대로). 끊으면 그 PC 로 붙은 송출 연결도 바로 닫음. 설치판은 다음 확인 때 그 교회를 '주인이 이 PC 를 끊음' 으로 보이고 보내지 않는다.
- 보기만 역할: 로그인 · 목록은 되지만 송출 · 동기화 · 중계 큐는 403.
- 브라우저 로그인 자리(`/auth/login`)에는 PC 열쇠를 못 쓴다.

## 설치판 설정 (`webAccount`, 열쇠 없음)

`{url, keyId, pc, who, email, churches:[{id,name,role,blocked}], church, at, askCue, notice}`. 켤 때 보관함에서 열쇠를 읽고 `me` 로 목록을 새로(401 이면 로그아웃 상태 + 알림). 네트워크는 모두 따로 도는 스레드.

## 점검 · 시험

| 할 일 | 명령 |
|---|---|
| 웹판 단위 | `cd cloud; npm test` (중계 큐 자료 `test/cuebuild.test.mjs`) |
| 웹판 끝에서 끝 (로그인 · 보안 · 중계 큐) | `cd cloud; node scripts/e2e.mjs test/desktop-e2e/desktop.test.mjs` (`WP_E2E_LOG=<파일>` 이면 wrangler 출력) |
| 실제 설치판 exe ↔ 로컬 웹판 | `cd cloud; node scripts/desktop-login-e2e.mjs --exe ..\target\debug\wp-app.exe` → `cloud/artifacts/desktop-login-e2e/shots` |
| 설치판 | `cargo test -p wp-core -- webacct keystore cuelink` |

점검 인자 · 환경 변수: `--webacct-login`(켜자마자 로그인) · `WP_NO_BROWSER=1` · `WP_WEBACCT_STATUS=<파일>`(진행 상태, 열쇠 없음) · `WP_WEB_URL` · `--settings-cat account`.

## 배포 전에 할 일 (사관님 확인 뒤 따로)

- 원격 D1 에 `migrations/0008_desktop_cue.sql`, 새 Durable Object `CueRoom`(wrangler `migrations` v2) — 미리보기 재배포 때.
- 맥: 키체인 길(`security -i`, `-X` 16진)은 맥 CI 에서만 컴파일됨 — 실제 맥에서 로그인 확인 필요.
- 실제 구글 로그인 · 교회 PC 방화벽에서 루프백이 막히는지는 실제 장비로 확인 필요(마무리 코드 길은 시험함).
