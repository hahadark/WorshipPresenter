# 실제 교회 자료를 미리보기 클라우드에 (2026-11-29, 사관님 '실제 교회 자료 다 올려')

교회 `daegusarang`(구세군대구사랑영문, 유료 등급 D1 · R2). 견본 교회 `sample` 은 그대로. 열쇠 · PIN 은 이 PC `cloud/.secrets/daegusarang.remote.json` 에만 (PIN 8자리).
주인 = 사관님 구글 계정 초대(비밀번호 없음, 견본 교회와 같은 방식). 원본 자료 폴더 · 사관님 설치판 · 글꼴 폴더는 읽기만 했고 복사본은 지웠다.

## 어떻게 올렸나 (다시 할 때)

1. 교회: `node scripts/seed.mjs --remote --church daegusarang --name "…" --config wrangler.preview.jsonc` (PIN 8자리) + 주인 초대 줄(`invites`, role owner).
2. 성경: 설치판 `bible.db` 를 SQLite backup 으로 복사 → `node scripts/bible-import.mjs --db <복사본> --version <id> --church daegusarang --remote --license-ok --config wrangler.preview.jsonc`.
   **D1 무료 플랜은 하루(UTC) 쓰기 10만 줄** — 번역본 하나 = 약 31,100줄. 하루 2개까지만 넣는다.
3. 문서 · 문서가 가리키는 파일: 자료 복사본으로 설치판 동기화 엔진을 한 번 (`cargo test -p wp-core --lib cloudsync::tests::upload_copy_once -- --ignored`, 환경 `WP_SYNC_UP_URL · WP_SYNC_UP_KEY(설치판 연결 열쇠) · WP_SYNC_UP_DATA(복사본) · WP_LEGACY_DATA(빈 폴더)`).
   같은 시험이 큐시트의 찬송가 · PPT 순서를 **이 PC PowerPoint 로 슬라이드 그림**(설치판과 같은 그림)으로 만들어 올리고, 클라우드 큐시트의 그 순서를 슬라이드쇼(`images` · `texts` · `pptx:true`, 원래 파일은 `hymnFile`)로 바꾼다 — 웹 조작 화면은 옛 `.pps` 를 그리지 못하므로.
4. 글꼴 · 등록 폴더 파일: `POST /api/v1/assets`(설치판 열쇠, sha256 로 같은 것 건너뜀). 글꼴은 `X-Asset-Font-Family` · `Weight` 로 템플릿 이름과 같게 (Malgun Gothic 300/400/700 · 구세군체 Bold · 구세군체 Regular).

## 올린 것 (2026-11-29)

| 종류 | 개수 · 크기 |
|---|---|
| 문서 | 큐시트 7 · 찬양 2 · 템플릿 14 · 교회 설정 1 · 사용 기록 4 |
| 찬송가 · PPT 순서 → 그림 슬라이드쇼 | 22개 순서 (그림 약 170장) |
| 큐시트가 쓰는 파일 | 그림 4 · PowerPoint 15 (pps 12 · 붙여 넣은 pptx 3) |
| 글꼴 | 5 (약 21 MB + 구세군체) |
| 성경 | 개역개정 · 개역한글 · NIV(2011) — 각 31,102절 |
| 등록 폴더 | 새찬송가 556/645 (1.82 GB) |
| 합 | R2 2.09 GB (계정 무료 10 GB 의 21%) · D1 18 MB (500 MB 의 4%) |

## 못 올린 것

- **교회 파일 한도(유료 등급 `fileBytes` 2,000 MiB, 점검 10번)에 닿아 멈춤**: 새찬송가 89개(225 MB) · 구세군 찬송가 188개(402 MB) · 교독문 146개(196 MB) · 그림 폴더 125개(676 MB, 영상 .mov 1개 포함). 한도를 올릴지는 사관님이 정할 일 (`TIER_OVERRIDES` 또는 표).
- 받지 않는 종류: 그림 폴더의 .zip(681 MB) · .heic 2개(5 MB). 베들레헴 찬송가 자료(`hymnal/*.cmp · *.hdb`, 220 MB) · 백업 폴더는 올리지 않음.
- 성경 나머지 4개(공동번역 · 쉬운성경 · 우리말성경 · 현대인의성경): D1 하루 쓰기 한도 때문에 다음 UTC 날 둘, 그다음 날 둘.

## 확인 · 찾은 것

- 시험 사람 계정(주인 역할)을 만들어 `/control` 에서 실제 큐시트를 열고 송출 → 클라우드 예배당 화면(헤드리스 Edge): 찬송가 27장 · 93장(PowerPoint 그림) · 찬양 가사 · 성경(개역개정) · 제목 · 붙여 넣은 PPT. 계정은 지움.
- **고친 것**: 슬라이드쇼 편집칸이 보이기만 해도 '넘김' 0(끔)을 2초로 바꿔 PDF · PPT · 찬송가 그림이 2초마다 저절로 넘어가던 것 (`parity_ui.rs`, 시험 `slideshow_auto_tests`, web 2d630d1).
- 웹 조작 화면의 현재 번역본은 브라우저마다 처음 받은 번역본(이름 순서로 NIV)이 된다 → 큐시트의 성경 순서에 설치판 현재 번역본(개역개정)을 적어 둠. 성경 검색칸은 처음 한 번 '개역개정' 을 고르면 그 브라우저에 남는다.
