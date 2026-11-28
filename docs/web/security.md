# 웹판 보안 · 한도 고침 (점검 2026-11-28 서버 · 페이지 쪽)

점검 보고서 `docs/web/review-2026-11-28.md`(가지 web-review)의 번호대로. 가지 `web-fix-server`.
재현 시험: 고치기 전 코드(origin/web 05be63f)에서 모두 실패하고, 고친 뒤 통과한다.

- 단위: `cloud/test/render-safety.test.mjs`(1번 render.js) · `cloud/test/review.test.mjs`(5 · 6 · 9 · 10번)
- 끝에서 끝: `cloud/test/review-e2e/review.test.mjs`(1 · 5 · 6 · 8 · 9 · 13 · 15 · 17 · 20번 — `npm run test:e2e` 에 들어 있음)
- 코어: `crates/wp-core/src/slideedit.rs injection_tests`(1번 normalize_edit)

| 번호 | 고친 것 | 어디 |
|---|---|---|
| 1 | render.js: 템플릿 · 슬라이드 · 겹침의 글 아닌 값에서 `"` → `'`, `< > \`` 지움(`scrub`, 바깥 함수 모두) · `safeUrl` 은 이미 인코딩된 주소여도 `" ' < > \ ( )` 공백을 늘 인코딩, `javascript:` 는 빈 주소 · 코어 `decorate` 가 `normalize_edit_stable` 로 정리한 편집만 싣는다 · 출력 · 무대 · 리모컨 · 편집기 페이지에 CSP `script-src 'self' 'nonce-…'`(페이지의 `<script>` 에만 nonce) · 같은 곳(이 서버) 웹 페이지는 웹 소스로 끼우지 않음 · 로그아웃 때 앱 껍데기 캐시도 지움 | `web/shared/render.js` · `crates/wp-core/src/slideedit.rs` · `cloud/src/pages.mjs` · `web/output/output.js` · `cloud/client/offline/sw.js` |
| 5 | 로그인 없는 요청(쿠키 · 열쇠 없음)은 주소마다 1분 300번, 틀린 로그인은 주소마다 1분 20번 — isolate 메모리에서 먼저 막아 D1 을 읽고 쓰지 않음 · 없는 교회 이름은 실패 기록을 쓰지 않음 · 하루 지난 `auth_failures` 줄은 가끔 지움 · 교회 하루 요청 한도: 무료 · 둘러보기 1만, 유료 3만 (계정 무료 10만의 몇 분의 일) | `cloud/src/guard.mjs` · `auth.mjs` · `identity/*.mjs` · `index.mjs` · `tiers/limits.mjs` |
| 6 | 새 리모컨 · 편집기 PIN 은 8자리(예전 6자리도 그대로 됨) · 교회 전체 PIN 하루 상한 200번(넘으면 24시간 새 PIN 로그인 막음, 15분 30번 잠금은 그대로) · 잠금 안내에 '이미 로그인한 기기는 그대로 · 주인 화면에서 새 PIN' | `auth.mjs` · `guard.mjs` · `client/owner.html` · `web/remote/index.html`(입력 칸 12자) |
| 8 | 휴대폰 카메라 링크를 D1 `phone_links`(0007)에 적음 · 주인 `GET /api/v1/media/phone-links` · `DELETE …/{id}`(붙은 휴대폰도 4003 으로 끊김) · 적히지 않았거나 끊긴 링크는 403 · 기본 12시간(만들 때 `hours` 1~24) · 같은 휴대폰 id 는 같은 링크로만 이어받고, 다른 링크가 같은 id · 이름으로 붙으면 새로 온 쪽을 4009 로 닫음 | `cloud/src/media/*.mjs` · `client/media/phone.js` · `migrations/0007_review.sql` |
| 9 | 둘러보기 쓰기는 큐시트 · 찬양 · 사용 기록만(템플릿 · 테마 · 겹침 · 매크로 · 화면 구성 · 소스 · 설정은 403 `demo_readonly`) · 견본 문서는 못 지움 | `cloud/src/tiers/index.mjs demoWriteCheck` |
| 10 | `If-Match: 0` 도 새로 만들기로 셈 · 교회 문서 전체 바이트 `docBytes`(유료 500 MiB · 둘러보기 20 MiB) · 파일 전체 바이트 `fileBytes`(유료 2,000 MiB, 손으로 넣는 `asset_limits` 와 작은 쪽) · 사람 수 `members`(무료 10 · 유료 50)를 등급표에서 | `cloud/src/tiers/*.mjs` · `assets/usage.mjs` · `identity/*.mjs` |
| 11 | 문서에서 주인 개인 이메일을 '주인 구글 계정' 으로 | `docs/web/login.md` |
| 13 | AI 주소의 호스트가 바뀌면 봉인한 키를 지움(같은 요청에 새 키를 주면 그것) | `cloud/src/ai/index.mjs` |
| 15 | 쉬운 로그인의 이름 전역 잠금(`plogin:<이름>`)을 없앰 — 주소별 잠금 + 메모리 막이만 · 같은 로그인 이름은 다섯 교회까지만 만듦(409 `login_taken`, 쉬운 로그인이 다섯까지 보므로) | `cloud/src/identity/*.mjs` |
| 16 | 오프라인 페이지에 이 배포의 앱 껍데기 판 `x-wp-shell` · 서비스 워커는 판이 다르면(새 배포 뒤 '바꾸기' 전) 껍데기도 인터넷 먼저 + 그 HTML 은 담지 않음 | `cloud/src/index.mjs withShell` · `client/offline/sw.js` |
| 17 | 출력 화면이 보낸 '영상 끝남' 은 지금 송출 중인 영상의 열쇠 · 재생 중 · 그 영상에 한 번만 · 위치가 알려진 길이(여러 화면이 알린 것 중 가장 긴 것)의 끝 가까이일 때만 넘김 | `cloud/src/room.mjs viewCommand` |
| 18 | 계정 전체 R2 숫자(저장량 · 작업 수)는 교회 주인에게 보이지 않음(올리기가 멈췄는지 · 까닭만) — 서비스 관리자 `GET /api/v1/admin/usage` | `cloud/src/assets/usage.mjs` · `tiers/admin.mjs` |
| 20 | 리모컨 PIN 은 `X-PIN` 머리글로만 로그인(주소 `?pin=` 은 안 됨 — 다른 사이트의 `<img>` 로그인 · 방문 기록). 클라우드 어댑터가 리모컨 페이지의 `?pin=` 을 머리글로 바꿔 보냄 | `cloud/src/index.mjs` · `client/adapter.js` |

## 코드로는 다 막을 수 없는 것 · 남은 일 (사관님이 정할 것)

- **5번 Worker 요청 수**: 요청이 Worker 에 닿아야 막을 수 있으므로, 누군가 `/health` 를 10만 번 부르면 무료 플랜 계정의 하루 요청은 그래도 끝난다. 실제 교회를 올리기 전에 **Workers 유료($5/월)** 또는 **사용자 도메인 + 속도 제한 규칙(WAF)** 로 로그인 없는 길을 주소마다 막을 것 (계정 설정이라 이번에 하지 않음).
- **6번 예전 6자리 PIN**: 그대로 되므로, 실제 교회는 주인 화면에서 PIN 을 새로 만들어(8자리) 바꾸는 것이 좋다. 하루 상한 200번 안에서 6자리 PIN 10개면 하루 약 0.2%.
- **6번 잠금으로 막기**: 누군가 하루 200번을 틀리면 그날 새 리모컨 PIN 로그인이 막힌다(이미 로그인한 기기는 그대로). 주인 계정으로 로그인한 휴대폰은 PIN 없이 리모컨이 된다.
- **9번 둘러보기**: 방문자마다 따로 쓰는 사본은 아직 없다 — 큐시트 · 찬양은 여전히 모든 방문자가 같이 고친다(글은 render.js 가 esc, 하루마다 되돌림). 켜기 전에 이것으로 충분한지 정할 것.
- **11번**: 이력(git)에 남은 주소는 지우지 않았다. 미리보기 견본 교회의 '끝 없는 주인 초대'(이미 받았으면 무관)는 원격 자료라 이번에 손대지 않았다.
- **1번 CSS 안**: 값이 style 속성 밖으로는 못 나가지만, 같은 style 안에서 `;` 로 다른 CSS 를 더하는 것은 남는다(바깥 그림 주소를 부르는 정도 — 출력 CSP 의 `img-src` 는 교회가 넣은 바깥 그림 때문에 열어 둠).

## 다시 확인(11/29) 뒤 고친 것 (가지 web-fix-server2)

재현 시험 `cloud/test/review-e2e/recheck.test.mjs` — 고치기 전(22145a8) 4개 모두 실패, 고친 뒤 통과.

| 번호 | 고친 것 |
|---|---|
| 5 | 로그인 없는 요청 막이는 **서명 · 만료가 맞는 세션 쿠키**(또는 `교회.열쇠` 모양 열쇠 머리글)만 로그인으로 셈 — 쿠키에 `wp_session=` 글자만 붙이면 지나가던 것 (`index.mjs`, HMAC 하나 · D1 없음) |
| 6 | 교회 전체 PIN 잠금(15분 30번 · 하루 200번)에 걸려도 **주소마다 하루 한 번**은 맞혀 볼 수 있다(`probe:<주소>`) — 진짜 리모컨은 새 주소에서 맞는 PIN 으로 들어오고, 잠긴 동안 틀린 주소는 그날 막힌다. 맞히는 쪽은 주소 수만큼만. 리모컨 안내 글은 'PIN 숫자(6~8자리)' (설치판은 6자리 그대로) |
| 15 | 쉬운 로그인 **계정별 한도**(이름 전역 잠금은 없음): 계정 · 주소마다 5번 틀리면 30초부터 두 배, 계정 하루 50번 틀리면 그날은 주소마다 한 번(`pprobe:`). 흔한 비밀번호(숫자만 · 자판 줄 · 되풀이 · 잘 알려진 낱말 + 숫자)는 새로 정할 때 거절 |
| 17 | 영상 길이는 **송출 주체가 아는 값**(코어 `video_payload` 의 `duration` — 출력이 알려 준 길이)을 먼저, 없으면 **화면(연결)마다 하나씩** 알린 값의 중간값(작은 쪽) — 출력 열쇠가 6시간이라 알려 자동 넘김을 멈추던 것 |

남는 것: 6번 · 15번의 '주소마다 한 번' 은 주소를 많이 가진 쪽(봇넷)에게는 주소 수만큼의 시도가 된다 — 8자리 PIN · 10자 이상 비밀번호라 맞히기는 어렵지만, 예전 6자리 PIN 은 바꾸기를 권한다.
