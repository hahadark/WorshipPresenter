# 인공랩 통합 계정 로그인

연동 안내서: `hahadark/ingonglab-account` 의 `INTEGRATION.md`. 코드: `cloud/src/identity/account.mjs`.

## 스위치

| 변수 | 값 |
|---|---|
| `AUTH_MODE` | 없음 · `legacy` = 예전 그대로(구글 · 비밀번호). `account` = 통합 계정 |
| `ACCOUNT_ORIGIN` | 시험용 `https://account-preview.ingonglab.com`, 그 밖은 `https://account.ingonglab.com` |
| 바인딩 `ACCOUNT` | 시험용 `ingonglab-account-preview`, 운영 `ingonglab-account` |

시험용(`env.preview`): https://worship-preview.ingonglab.com — D1 `worshippresenter-web-preview`, R2 `worshippresenter-web-preview-assets`, 올리기 `npm run deploy:preview`.

## 계정 모드에서 달라지는 것

- 로그인이 필요한 곳은 계정 서비스로 보낸다. 로그아웃은 계정 서비스 `/logout` POST 폼.
- 그대로: 기기 접속 열쇠 · PIN(`/login?device=1`), 출력 주소 `?key=`, 설치판 열쇠, 휴대폰 카메라 링크, 둘러보기, 구글 드라이브 연결.
- 꺼짐: 구글 · 이름/비밀번호 · Access 로그인, 구글 가입, 초대. 주인 화면의 사람 · 초대 · 로그인한 기기 구획은 감춘다(아이디로 초대는 아직 없음).
- 계정은 `members.account_id` 로만 찾는다. 처음 온 계정에는 무료 교회와 주인 줄을 만든다(하루 가입 한도 안에서). 중계 큐를 보기만 해서는 만들지 않는다.
- `account_id` 의 UNIQUE 는 교회마다(`account_id, church_id`)다 — 한 사람이 여러 교회의 구성원이기 때문. 교회는 주인 화면의 '교회 바꾸기'(`?c=`)로 고른다.
- 계정 서비스가 3초 안에 답하지 않으면 503. 공개 중계 큐 · 리모컨/편집기의 PIN 칸 · 기기 열쇠 쿠키는 그대로 된다.
- 실시간 연결은 12시간마다 끊겨 다시 확인한다. 계정 서비스에서 로그아웃해도 이미 붙은 연결은 그때까지 남는다.

## 설치판

설치판의 기본 웹판 주소는 `…workers.dev` 다. 계정 모드에서는 `PUBLIC_HOST` 가 있으면 브라우저가 여는 승인 · 끝 화면(과 로그인이 필요한 화면)만 `worship.ingonglab.com` 으로 302 하고, 설치판의 API · 실시간 연결은 그대로다. **`PUBLIC_HOST` 를 빼고 켜면 설치판 웹 로그인이 로그인 화면에서 맴돈다.**

설치판은 브라우저로 `/auth/desktop/approve` 를 열고 PC 열쇠를 받는다. 흐름 · 열쇠 형식은 그대로라 설치판은 고치지 않는다.
이미 연결한 PC 는 구성원 줄의 `subject` 에 묶여 있고, 계정을 이어도 `subject` 는 바꾸지 않으므로 그대로 된다.
**옛 줄을 잇기 전에** 통합 계정으로 PC 를 연결하면 새 빈 교회에 연결되므로, 잇기를 먼저 한다.

## 운영 전환 기록 (2026-12-08)

- 1단계(옛 모드) 8ad963e2 → 0009 적용 → 옛 줄 3개를 tgkim 에 이음 → 2단계(계정 모드) a57adb50. 전환 전 버전 50e12f51.
- 운영 설정은 `cloud/wrangler.jsonc` 맨 위의 `vars` · `services` 다. 아래 '운영 반영' 절차는 이미 끝났다.
- 배포: `cloud/` 에서 D1 id 를 채운 `wrangler.preview.jsonc` 를 만든 뒤 `npx wrangler deploy -c wrangler.preview.jsonc --env=""` (비밀값은 Worker 에 있는 것이 그대로 남는다).
- 되돌리기(옛 로그인): `npx wrangler rollback 8ad963e2-66a4-48c9-9497-7d749c0c82de --name worshippresenter-web`. 이은 account_id 는 남겨 둔다.

## 운영 반영 (사관님 확인 뒤)

옛 줄 잇기(6)를 끝낸 뒤에 계정 모드를 배포(7)한다. 그 전에 운영 계정 서비스에 `Origin: null` 로그아웃 수정(안내서 7ef375d)이 올라가 있어야 한다.

1. 백업: `npx wrangler d1 export worshippresenter-web --remote --output backup-worship.sql -c <D1 id 를 적은 설정>`
2. 운영 계정 서비스 `ingonglab-account` 가 있는지 확인.
3. `wrangler.jsonc` 맨 위에 `"vars": { "AUTH_MODE": "account", "ACCOUNT_ORIGIN": "https://account.ingonglab.com", "PUBLIC_HOST": "worship.ingonglab.com" }` · `"services": [{ "binding": "ACCOUNT", "service": "ingonglab-account" }]` 를 넣는다.
4. 사관님이 계정을 만들고 `account_identities`(provider `legacy:worship`)를 건넨다.
5. 마이그레이션 0009: `npx wrangler d1 migrations apply worshippresenter-web --remote -c wrangler.preview.jsonc` (칸만 더하므로 옛 코드도 그대로 돈다).
6. 잇기(계획 → 쓰기):
   `WP_D1_DATABASE_ID=<id> node scripts/link-account.mjs --account <번호> --username tgkim --member <id> …` 뒤에 `--apply`.
7. 배포: `bash tools/web/build.sh` → `cd cloud; node scripts/deploy.mjs` (설정 파일 이름이 `wrangler.preview.jsonc` 지만 **운영** Worker 를 올린다). `WP_D1_DATABASE_ID` 와 **지금 쓰는** `WP_AUTH_SECRET`(또는 `.secrets/auth.remote.json`)이 필요하다 — 새 값을 만들면 기기 열쇠 · PC 열쇠가 모두 끊긴다.
8. 확인: 로그인 → 교회 셋 · 자료 · 설치판 PC 연결 → 로그아웃.

## 되돌리기

맨 위 설정에서 `AUTH_MODE` · `services` 를 빼고 `node scripts/deploy.mjs` (또는 `npx wrangler rollback <앞 버전>`).
0009 의 칸은 남겨 둬도 옛 코드에 영향이 없다. 계정 모드에서 새로 생긴 교회는 남는다.
