# 휴대폰 리모컨 인터넷 중계 (Cloudflare Worker `wp-remote-relay`)

같은 와이파이가 아니어도(LTE · 다른 와이파이) 휴대폰으로 장을 넘기게 한다. 주소 https://remote.ingonglab.com
프로그램에서는 **연결 → 휴대폰 리모컨 → 다른 망에서도 쓰기 (인터넷 중계)**. 기본은 꺼짐.

## 짜임

- 방(`Room`, Durable Object · SQLite · WebSocket Hibernation) 하나 = 예배 한 번의 리모컨 연결. `Directory` 하나가 예배 번호 → 방, 방 수, 틀린 횟수를 센다.
- PC (`crates/wp-core/src/relay.rs`) 가 방을 만들고 WebSocket 으로 붙어 있는다. 휴대폰 화면은 `web/remote` 그대로이고, `web/relay-link.js` 가 통신만 바꾼다 (`build.mjs` 가 `public/` 으로 모음).
- Worker 는 글을 넘기기만 한다. 가사 · 순서 내용은 저장하지 않는다.

| 길 | 쓰는 쪽 | 하는 일 |
|---|---|---|
| `POST /api/rooms` | PC | 방 만들기 → 방 ID(128비트) · PC 비밀 · 예배 번호 · QR 값 |
| `GET /api/host?room=` (WebSocket) | PC | `Authorization: Bearer <PC 비밀>` |
| `POST /api/join` | 휴대폰 | `{code}` 또는 `{room, ticket}` → 휴대폰 값 |
| `GET /api/phone?room=` (WebSocket) | 휴대폰 | `Sec-WebSocket-Protocol: wp1, <휴대폰 값>` |

## 보호

- PC 비밀은 PC 메모리에만. 프로그램을 켤 때마다 새 방 · 새 번호.
- QR 값은 한 번 쓰면 바뀐다. 번호는 6자리.
- '새 번호' → 들어온 휴대폰 모두 끊고 값 폐기. PC 가 끊기면 휴대폰도 끊고 새로 못 들어옴, 10분 뒤 방 삭제.
- 휴대폰 명령은 PC 가 허용 목록으로 거른다 (`relay.rs allowed`). 설정을 바꾸는 '화면 구성 계속 쓰기' · OBS 도킹 명령은 넘기지 않는다.

## 한도 (`src/index.js` 의 DEFAULTS, `wrangler.jsonc`)

방 12시간 · 동시 300방 · 한 주소 10방 / 시간당 20번 만들기 · 하루 1000번 만들기 · 방마다 휴대폰 5대 ·
휴대폰 글 2KB, 몰아서 20개 뒤 초당 2개 · PC 글 64KB, 초당 5개 · 방마다 받는 글 40,000개 ·
틀린 번호 한 주소 10분 5번 / 모두 합해 10분 100번 · `/api/*` 한 주소 1분 120번.

## 시험 · 배포

    npm install
    npm test                      # wrangler dev 로 9개
    npm run deploy                # wrangler login 이 되어 있어야 함

실제 앱까지: `tools/relay/e2e.js` 머리말 참고.
