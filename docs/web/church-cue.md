# 교회별 중계 큐 (2026-11-30)

2027 신년축복성회 중계 큐(`F:\aside\newyear2027-praise`)를 웹판의 교회마다 쓰는 기능으로 옮긴 것. 사관님 결정(시안 Q4~Q7 추천안):

| | 결정 | 구현 |
|---|---|---|
| Q6 | 교회 고정 주소 | 보기 `/c/<교회>/cue` · 진행자 `/c/<교회>/cue/control` · 걸기 `/c/<교회>/cue/setup`. 매주 큐시트만 바꿔 걸면 부스에 붙인 QR 을 계속 씀 |
| Q4 | 보기는 주소 아는 누구나 + 주인이 '교회 로그인만' 잠금 | `view: public · members`. 잠그면 로그인 안 한 보기 화면은 바로 내보냄(4003) |
| Q5 | 진행자는 주인 · 편집자 로그인 + 선택적 4자리 현장 임시 PIN | 계정이면 PIN 없이. PIN: 12시간 · 15분에 5번 틀리면 15분 잠금 · 30번 틀리면 꺼짐 · 새로 뽑으면 앞 PIN 으로 들어온 진행자 내보냄 |
| Q7 | 웹에 걸어 둔 큐시트를 설치판이 따라감 | 설치판은 곡 · 부분 신호만(`cuelink`), 웹 중계 큐가 걸린 큐시트 안에서 맞춤 (`cue/follow.mjs` = 신년성회 `worker/follow.js`) |

## 구조

- `cloud/src/cue/room.mjs` `CueRoom` — 교회마다 Durable Object 하나(SQLite · WebSocket Hibernation). 설정 · 걸린 자료 · 지금 자리 · 자동 따라가기 · PIN.
- `cloud/src/cue/index.mjs` — Worker 쪽 길 · 권한. 보기/진행자 권한은 Worker 가 로그인을 보고 방에 머리글로 넘긴다.
- `cloud/src/cue/build.mjs` — **어느 큐시트든** 중계 큐 자료로 (신년성회 `data.json` 의 집회 한 칸과 같은 모양).
- 화면 `cloud/client/cue/` (신년성회 `public/` 의 화면 · 신호 색 그대로, 스크립트는 CSP 때문에 파일로).
- 주인 화면 '화면 열기' 줄의 '중계 큐' → 걸기 화면.

## 큐시트 → 중계 큐 자료

`buildMeeting(cue, songs)` → `{title, date, time, songs:[{no, title, key, kind, memo, start, end, endTone, sections:[{label, hint, reps, note, tone}]}]}`

- 찬양: 순서의 '부를 순서'(`order`, 없으면 곡 문서의 순서, 그것도 없으면 가사 이름표)를 칸으로. 이어지는 같은 부분은 반복(×N) 한 칸 — 설치판 신호의 `parts` 와 같은 셈이라 C×3 동안 같은 칸에 머문다.
- 찬송가 · PPT: 설치판 '부분 표시'(`partMarks`, 슬라이드마다)를 칸으로(같은 부분 여러 장 = 한 칸).
- 성경 · 공지 · 제목 같은 순서도 목록에 한 칸 (`kind: 'item'`). 건너뛴 순서는 뺌.
- **사람 · AI 가 직접 채우는 칸**: 큐시트 순서에 `cue` 를 넣으면 위 규칙보다 먼저 쓴다.
  ```json
  { "type": "song", "title": "괴로울 때 주님의 얼굴 보라",
    "cue": { "key": "A", "start": "건반", "end": "합심기도", "endTone": "pray", "memo": "위클레시아 버전",
             "sections": [ { "label": "V1", "hint": "1절" }, { "label": "C", "reps": 3, "hint": "후렴" },
                           { "label": "C", "note": "목소리만", "tone": "arr" } ] } }
  ```
  `tone`: `arr`(편성 · 노랑) · `pray`(기도 · 보라) · `fin`(마무리 · 초록) · `link`(바로 연결 · 파랑). 모르는 칸은 버린다.
  나중에 AI 챗봇이 큐시트를 만들 때 이 `cue` 를 함께 채우면 중계 큐가 그대로 그 모양이 된다 (신년성회 `cuesheet.py` 의 진행 순서 · 신호도 이 칸으로 옮길 수 있음).
- 걸 때 한 번 만든다(`걸고 열기`). 큐시트를 고친 뒤에는 [다시 불러오기].

## 설치판에서

설정 → 웹 계정 · 클라우드 → '중계 큐 자동 따라가기' (`cueLink.church`). 보내는 곳 `POST /c/<교회>/cue/api/follow` (`Bearer <교회>.<PC 열쇠>`, 예전 '설치판 연결' 열쇠도 받음). 따로 띄운 외부 큐(`cueLink.enabled`, 신년성회 Worker)가 켜져 있으면 그쪽이 먼저. 결과: `applied · song · same · nomatch · off · held · skip · stale · closed(닫힘) · nocue(안 걸림)`.

## 시험

`cloud/test/desktop-e2e/desktop.test.mjs` 의 '교회별 중계 큐' (걸기 권한 · 다른 곳 · 보기 로그인 없이 · 설치판 신호 · 반복 칸 · 늦은 신호 · 남의 교회 열쇠 · 설치판 연결 열쇠 · 진행자 계정/PIN · PIN 5번 잠금 · 손 넘김 15초 · 자동 끔 · 잠금 · 닫힘), `test/cuebuild.test.mjs`, 실제 설치판은 `scripts/desktop-login-e2e.mjs`.
