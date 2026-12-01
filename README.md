# 워십프리젠터 2.x (Rust 판)

교회 예배 순서(큐시트) 통합 송출 프로그램 [워십프리젠터](https://github.com/hahadark/WorshipPresenter)의 2.x 소스입니다. 2.0.0부터 Windows 정식판이고, 지금 공개판은 **2.4.0**입니다.

- 조작 화면: Rust + egui (Electron 없이)
- 예배당 모니터: WebView2 출력 창(`wp-output.exe`). 첫 화면을 다 그린 뒤 한 번에 보입니다.
- OBS: 브라우저 소스 주소는 1.x와 같습니다 — `http://127.0.0.1:37528/outputs/main`(예배당 화면 그대로), `/outputs/overlay`(투명 자막), `/outputs/stage`(무대 화면). 포트가 쓰이면 다음 번호를 씁니다.
- 자료: `%APPDATA%\WorshipPresenter-rs\data`. 처음 켤 때 1.x 자료(`%APPDATA%\WorshipCue\data`)를 복사해 오고, 1.x 원본은 바꾸지 않습니다.

사용법은 [README(main 가지)](https://github.com/hahadark/WorshipPresenter/blob/main/README.md)와 [사용자 설명서](https://github.com/hahadark/WorshipPresenter/blob/main/docs/%EC%82%AC%EC%9A%A9%EC%9E%90%EC%84%A4%EB%AA%85%EC%84%9C.md)를 보세요. 1.x(Electron) 기능과의 대조·검증 범위는 `PARITY.md`, 작업 규칙은 `CLAUDE.md`에 있습니다. 맥(애플 실리콘)판은 2.0.2부터 `.github/workflows/mac.yml`(GitHub 맥 빌드 서버)로 빌드합니다(`tools/mac/package.sh`). 영어 전용판 2.x는 아직 없습니다.

## 2.4.0 새 기능

- **하단 바구니**: 주 화면 아래 **[바구니 | 예배 시간표]** 서랍에 자주 쓰는 슬라이드·순서·그림·영상·음악·자막을 끌어다 놓거나 `Ctrl+Shift+B`로 담아 둡니다. 두 번 눌러 바로 송출하거나(`Ctrl+Shift+1~9`로 '다음'에 올리기), 큐시트 줄 사이로 끌어 끼워 넣을 수 있습니다(`docs/basket.md`).
- **AI 채팅으로 슬라이드 고치기**: 큐시트 순서를 고른 뒤 인스펙터 **AI** 탭(또는 **AI → AI 채팅으로 슬라이드 고치기**)에 고칠 내용을 적고 Enter를 누르면 바뀔 줄을 미리 보여 줍니다. **[적용]**을 눌러 반영하고, `Ctrl+Z` 한 번으로 되돌립니다(`docs/ai-chat-and-scenes.md`).
- **화면 구성 단추 줄**: **화면 → 화면 구성 편집…**에서 만든 구성이 있으면 보기 판 바로 아래에 단추 줄이 나타납니다. 단추나 `Ctrl+1~9`로 '다음 구성'에 올려 미리 보고 **[전환]**(`Shift+F9`)으로 바꿉니다(`docs/ai-chat-and-scenes.md`).
- **웹 계정 로그인 · 교회 중계 큐 따라가기**: **연결 → 웹 계정 · 클라우드**(또는 **설정 → 웹 계정 · 클라우드**)에서 웹판 계정으로 로그인하고 교회를 고른 뒤 **중계 큐 자동 따라가기**를 켜면 우리 교회 중계 큐가 송출 위치에 맞춰 자동으로 따라갑니다. 따로 띄운 외부 큐 연동 설정은 같은 분류의 **고급**에 있습니다(`docs/cue-link.md`).
- **창(패널) 자유 배치**: 패널 탭을 끌어 위·아래·양옆으로 나누거나 탭으로 합치고, 별도 창으로 떼어 둘째 모니터에 띄울 수 있습니다. 위쪽 작업공간 메뉴나 `Ctrl+Alt+1~9`(기본 배치 3종 · 저장한 배치), `Ctrl+Alt+L`(잠금), `Ctrl+Alt+0`(기본으로 되돌리기)로 관리합니다.

## 변경 기록

- **2.4.1**: 설정 **웹 계정 · 클라우드** 화면 맨 위에 기능 설명과 **자세히** 도움말, 로그인 단계별 안내를 추가했습니다. Windows에서 웹 로그인·브라우저 열기 단추가 기본 브라우저 대신 파일 탐색기를 열던 버그(`explorer.exe` 호출)를 `ShellExecuteExW`로 고치고, 기본 브라우저가 없거나 열지 못할 때 전체 주소 표시와 **[주소 복사]** 단추로 물러서도록 보완했습니다.
- **2.4.0**: 하단 바구니, AI 채팅으로 슬라이드 고치기, 화면 구성 단추 줄, 웹 계정 로그인 · 교회별 중계 큐 따라가기, 창(패널) 자유 배치(도킹)를 추가했습니다. 바로 송출 모드에서 슬라이드를 고르고 `F6`을 누를 때 한 장 건너뛰던 문제도 고쳤습니다.
- **2.3.0**: 외부 큐 연동 추가 — 곡 송출·슬라이드 넘김 시 곡 제목과 부분 이름표(또는 PPT·공지의 **부분 표시**)를 외부 큐 서버(`/api/follow`)로 지연 없이 자동 전송합니다(2.4.0부터 **설정 → 웹 계정 · 클라우드** 고급에 위치). 1.x 에서 옮겨 온 PC 에서 업데이트 뒤 '1.x 자료가 더 최근에 바뀌었습니다' 창이 괜히 뜨던 일도 고쳤습니다. 전체 버전별 변경 기록은 [릴리스 목록](https://github.com/hahadark/WorshipPresenter/releases)을 참고하세요.

## 설치·업데이트

- [릴리스](https://github.com/hahadark/WorshipPresenter/releases/latest)의 `WorshipPresenter-X.Y.Z-Setup.exe`(설치판) 또는 `…-Portable.zip`.
- 1.x 설치판은 끌 때 자동 업데이트(`latest.yml`)로 같은 자리에 2.x가 설치됩니다.
- 2.x끼리는 **도움말 → 새 버전 확인 → [검증하여 다운로드] → [지금 설치 요청]**.

## 개발·검증

```powershell
cargo test --workspace
cargo build
.\target\debug\wp-app.exe --data .\tmp\test-data --search "요3:16" --send --shot .\tmp\test.png
```

- 점검은 별도 `--data` 폴더에서 합니다. 기존 자료 복사를 막으려면 `WP_LEGACY_DATA`를 빈 폴더로 지정하세요. 이 폴더를 저장소에 넣지 마세요. 사용자 원본 자료와 이미 실행 중인 앱은 변경하거나 종료하지 않습니다.
- 릴리스 전에는 `tools\parity\run.ps1`과 `tools\parity\verify.js`로 조작 화면 그림과 실제 웹 출력을 나란히 비교합니다(`docs/slide-parity.md`).
- 릴리스 파일: `tools\release.ps1 -Version X.Y.Z` → `dist\`에 Setup.exe · Portable.zip · latest.yml. 순서는 `CLAUDE.md` 참고.

라이선스: GPL-3.0-or-later