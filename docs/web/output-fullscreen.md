# 웹: 예배당 화면을 고른 모니터에 전체 화면으로 (2026-11-30, 가지 `web-fullscreen`)

사관님 뜻: "출력 화면을 띄울 때 지금은 그냥 브라우저 창 하나 띄우는 방식인데 이거밖에 못 하나?" → **모니터를 고르면 둘째 모니터에 바로 전체 화면(브라우저 막대 없음)**.
앱 설치(PWA) · 키오스크 · Cast · 설치판 창은 이번에 하지 않음.

## 브라우저가 허락하는 것 (문서 + 이 PC 의 Edge 158 · Chrome 158 로 확인)

| 기능 | 하는 일 · 조건 | 근거 |
|---|---|---|
| Window Management API (`getScreenDetails`, 권한 `window-management`) | 모니터 목록 · 이름 · 크기 · 주 모니터, 창을 다른 모니터로 옮기기. 권한을 사용자가 허락 (Chrome · Edge 100+, Firefox · Safari 없음) | https://developer.chrome.com/docs/capabilities/web-apis/window-management · https://developer.mozilla.org/en-US/docs/Web/API/Window_Management_API |
| `requestFullscreen({ screen })` | 그 모니터에 전체 화면. **그 창 안의 사용자 동작(누름)이 있어야 함** | https://developer.mozilla.org/en-US/docs/Web/API/Element/requestFullscreen |
| 자동 전체 화면 (Automatic Fullscreen content setting) | 사용자 동작 없이 전체 화면. **사이트가 물을 수 없고 사용자가 설정에서 허용**, 창 관리 · 팝업 허용도 필요. Chrome 127+ 데스크톱 | https://chromestatus.com/api/v0/features?q=fullscreen%20popup (id 6218822004768768) |
| `window.open(…, 'popup,fullscreen')` | **없어짐** — Chrome 119~122 시험만 하고 '더 하지 않음' (위 자동 전체 화면으로 바뀜). 이 PC 에서도 무시됨 | https://developer.chrome.com/blog/fullscreen-popups-origin-trial · chromestatus id 6002307972464640 |
| 누름 넘겨주기 `postMessage(msg, {delegate: 'fullscreen'})` | 조작 화면의 누름으로 **이미 열린** 출력 창을 전체 화면. 문서는 '진행 중' 이지만 **Edge · Chrome 158 에서 됨**. `window.open` 이 누름을 써 버려서 '새로 열기 + 넘겨주기' 를 한 번에는 안 됨 | https://github.com/WICG/capability-delegation |
| 조작 화면이 팝업 문서에 바로 `requestFullscreen` | 안 됨 ('Permissions check failed') | 이 PC 시험 |
| `window.open` 의 left/top 으로 다른 모니터에 | Chrome 158 은 무시 → 연 뒤 `moveTo` · `resizeTo` 로 옮김 (창 관리 권한이 있으면 됨) | 이 PC 시험 |

## 하는 일

예배당 화면 켜기(컨트롤 막대 · Ctrl+Shift+F · 연결 → 예배당 화면)를 누르면 (`web/app/outwin-glue.js` · `crates/wp-app/src/web/live.rs`):

1. **모니터 고르기**: 창 관리 권한이 있으면 모니터마다 이름 · 크기 (연결 → 예배당 화면 '모니터'). 기본은 주 모니터가 아닌 것, 고른 것은 이 브라우저에 기억(localStorage `wp:outScreen` — PC 마다 다르니 교회 설정에 두지 않음).
2. 새 창을 열어 고른 모니터로 옮기고 그 모니터 크기로.
3. 전체 화면:
   - 사이트 설정 '자동 전체 화면' 이 허용돼 있으면 **창이 스스로 그 모니터에 전체 화면 (한 번 누르기)**.
   - 아니면 출력 창 가운데 큰 **[전체 화면]** 단추(누르면 전체 화면, 단추는 사라짐) 또는 조작 화면 알림 줄의 **[전체 화면]** (누름 넘겨주기) — 한 번 더 누르기.
4. **이미 열린 창**이 있으면 새로 열지 않고(다시 읽지 않음 → 화면이 끊기지 않음) 그 창을 그 모니터로 옮겨 전체 화면 (한 번 누르기).
5. 전체 화면에서 **Esc** 로 나오면 창은 그대로 송출, 조작 화면 알림 줄에 **[전체 화면]** (다시) · 연결 → 예배당 화면에도 [전체 화면].
6. 창 관리 권한을 거절했으면 지금처럼 이 화면에 새 창 + 안내 한 줄, 모니터가 하나면 새 창(화면을 덮지 않음) + 안내.
7. 출력 창에서 마우스를 안 움직이면 커서를 숨김 (`web/shared/fswin.js` — 주소에 `fs=` 가 있는 창만, 설치판 예배당 창 · OBS 는 그대로).

무대 화면(연결 → 무대 화면 창 열기)과 추가 출력(모니터에 띄우기)도 같은 길 — 무대는 예배당과 다른 모니터가 있으면 그 모니터, 없으면 작은 창.

송출은 그대로: 출력 창은 같은 브라우저의 BroadcastChannel 로 화면을 받는다. 전체 화면이 되거나 모니터를 옮겨도 페이지를 다시 읽지 않는다.

## 브라우저별

| | 한 번 누르기로 둘째 모니터 전체 화면 | 물러서는 길 |
|---|---|---|
| Chrome (127+) | 창 관리 허용 + 사이트 설정 '자동 전체 화면' 허용 | 창 관리만: 둘째 모니터에 창 → [전체 화면] 한 번 더. 이미 열린 창은 한 번 |
| Edge (158) | 같음 (자동 전체 화면은 설정 → 쿠키 및 사이트 권한 → **모든 권한** 에 있음, 사이트 한 곳의 설정 화면에는 안 보임) | 같음 |
| Firefox · Safari | 창 관리 API 가 없음 | 새 창 + 안내 (창을 끌어다 놓고 출력 창의 [전체 화면]) |

## 사관님이 해 보실 순서 (실제 두 모니터)

1. Chrome 또는 Edge 로 웹 조작 화면을 연다.
2. 연결 → 예배당 화면 → '모니터 다시 찾기' → 브라우저가 **창 관리** 를 물으면 허용 → 모니터 이름 · 크기가 보이면 예배당 모니터를 고른다.
3. (한 번 누르기로 하려면) 주소 표시줄 왼쪽 아이콘 → 사이트 설정 → **자동 전체 화면: 허용** (Edge 는 설정 → 쿠키 및 사이트 권한 → 모든 권한 → 자동 전체 화면 → 허용에 교회 주소 추가).
4. 예배당 화면 켜기 (컨트롤 막대 또는 Ctrl+Shift+F) → 둘째 모니터에 전체 화면. 3을 안 했으면 알림 줄이나 그 창의 [전체 화면] 을 한 번 더.
5. 그 창에서 Esc → 창은 남고, 알림 줄의 [전체 화면] 으로 다시.

## 시험

`node tools/web/fullscreen-e2e.js` — 헤드리스 Edge(화면에 창을 띄우지 않음) + 가짜 둘째 모니터(`Emulation.addScreen`, 진짜와 같은 getScreenDetails · 창 옮기기 · 전체 화면 길):
A 창 관리 + 자동 전체 화면 → 한 번에 둘째 모니터 전체 화면 · B 창 관리만 → 둘째 모니터 창 + 큰 단추 · 조작 화면 [전체 화면] · Esc 뒤 다시 · 이미 열린 창 다시 쓰기(다시 읽지 않음) · 출력 창 단추 ·
C 창 관리 거절 → 이 화면에 새 창 + 안내 · D 모니터 하나 → 새 창 + 안내.

실제 두 모니터에서는 2026-11-30 이 PC(2560×1440 두 대)의 Edge · Chrome 158 에서 같은 길(옮기기 · 넘겨주기 · 자동 전체 화면)을 시험 페이지로 확인했다. 웹 조작 화면 자체를 실제 둘째 모니터에 띄운 그림은 사관님이 이 PC 를 쓰시는 중이라 찍지 않았다 — 위 '해 보실 순서' 로.
