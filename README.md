# 워십프리젠터 2.x (Rust 판)

교회 예배 순서(큐시트) 통합 송출 프로그램 [워십프리젠터](https://github.com/hahadark/WorshipPresenter)의 2.x 소스입니다. 2.0.0부터 Windows 정식판이고, 지금 공개판은 **2.3.0**입니다.

- 조작 화면: Rust + egui (Electron 없이)
- 예배당 모니터: WebView2 출력 창(`wp-output.exe`). 첫 화면을 다 그린 뒤 한 번에 보입니다.
- OBS: 브라우저 소스 주소는 1.x와 같습니다 — `http://127.0.0.1:37528/outputs/main`(예배당 화면 그대로), `/outputs/overlay`(투명 자막), `/outputs/stage`(무대 화면). 포트가 쓰이면 다음 번호를 씁니다.
- 자료: `%APPDATA%\WorshipPresenter-rs\data`. 처음 켤 때 1.x 자료(`%APPDATA%\WorshipCue\data`)를 복사해 오고, 1.x 원본은 바꾸지 않습니다.

사용법은 [README(main 가지)](https://github.com/hahadark/WorshipPresenter/blob/main/README.md)와 [사용자 설명서](https://github.com/hahadark/WorshipPresenter/blob/main/docs/%EC%82%AC%EC%9A%A9%EC%9E%90%EC%84%A4%EB%AA%85%EC%84%9C.md)를 보세요. 1.x(Electron) 기능과의 대조·검증 범위는 `PARITY.md`, 작업 규칙은 `CLAUDE.md`에 있습니다. 맥(애플 실리콘)판은 2.0.2부터 `.github/workflows/mac.yml`(GitHub 맥 빌드 서버)로 빌드합니다(`tools/mac/package.sh`). 영어 전용판 2.x는 아직 없습니다.

## 외부 큐 연동 (2.3.0)

자막 송출에 맞춰 외부 중계 큐 페이지의 '지금/다음' 위치를 자동으로 따라가게 하는 기능입니다. **설정 → 원격 · 장비 연결**에서 **외부 큐 연동**을 켜고, 외부 큐 주소(`https://…`)와 진행자 PIN(또는 연동 토큰)을 입력한 뒤 **지금 보내 보기**로 연결을 확인하세요. 곡을 송출하고 슬라이드를 넘기면 곡 제목과 현재 부분(찬양 가사의 `[V1]` · `[후렴]` · `[브릿지]` 이름표, 이름표가 없는 PPT·공지는 편집 칸의 **부분 표시**)이 외부 큐 서버(`/api/follow`)로 자동 전송됩니다. 네트워크 전송은 송출과 별도 스레드에서 비동기로 처리되므로 인터넷이 끊겨도 예배당 화면 넘김 지연이 없으며, 연결이 복구되면 마지막 위치를 다시 보냅니다(세부 규칙: `docs/cue-link.md`).

## 변경 기록

- **2.3.0**: 외부 큐 연동 추가 — **설정 → 원격 · 장비 연결**에서 외부 큐 연동 켜기·주소·PIN/토큰 설정 및 **지금 보내 보기**로 연결을 확인하고, 곡 송출·슬라이드 넘김 시 곡 제목과 부분 이름표(또는 PPT·공지의 **부분 표시**)를 외부 큐 서버(`/api/follow`)로 지연 없이 자동 전송합니다. 1.x 에서 옮겨 온 PC 에서 업데이트 뒤 '1.x 자료가 더 최근에 바뀌었습니다' 창이 괜히 뜨던 일도 고쳤습니다. 전체 버전별 변경 기록은 [릴리스 목록](https://github.com/hahadark/WorshipPresenter/releases)을 참고하세요.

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