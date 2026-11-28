# 웹에서 PowerPoint 슬라이드를 그림으로 (2026-11-29, 가지 `web-scenes`)

웹 조작 화면에 `.pptx` · `.ppsx` 를 넣으면(띠의 [파일 넣기…] · 끌어다 놓기) 슬라이드마다 1920 폭 PNG 를 만들어 교회 저장소(2C)에 올리고,
PDF 와 같은 **슬라이드쇼 순서**(`{type:'slideshow', images:[…], pptx:true, texts:[슬라이드 글…]}`)로 큐시트 끝에 넣는다.
옛 형식(`.ppt` · `.pps`)은 예전처럼 올리기만 한다 (PowerPoint 에서 `.pptx` 로 저장해 넣거나 설치판에서).
클라우드 서버 쪽 변환(유료 서비스)은 쓰지 않는다 — 모두 그 브라우저 안에서 한다.

## 설치판은 어떻게 하나

`hymns.rs build_meta` 가 고른다:

1. PowerPoint 가 있으면 COM 으로 슬라이드를 PNG 로 내보낸다 (픽셀 그대로).
2. 없거나 '직접(direct)' 으로 정했으면 **`wp_core::pptx` — 순수 Rust 파서** (Electron `pptxparse.js` 를 옮긴 것):
   글상자 · 개체 틀 상속 · 테마 색/글꼴 · 채우기(단색 · 그라데이션 · 그림) · 선 · 그룹 · 그림 자르기 · 표 · 차트 기본 → 슬라이드 SVG(`pptx/svg.rs`)
   → resvg 로 PNG(그 PC 글꼴, `pptx/build.rs render_png`). 맥 설치판은 늘 이 길이다.

## 브라우저 안에서 무료로 되는 길 — 비교

시험 자료: PowerPoint 로 만든 예배용 3장(가사 · 소식+그림+번호 목록 · 반투명 도형 위 구절, `tools/web/fixtures/worship-sample.pptx`)과
Electron 판 시험 파일 둘(`elements.pptx` 5장 · `chart-table.pptx` 2장). 기준 = 이 PC 의 PowerPoint 가 내보낸 PNG.
점수 = 둘 다 1.5px 흐리게 한 뒤 밝기 차이 40 넘는 화소 비율(%) — 낮을수록 PowerPoint 와 같다.

| 길 | 방식 | 크기 · 라이선스 | PowerPoint 와 차이 (10장 평균 / 최대) | 판단 |
|---|---|---|---|---|
| **A. 설치판 Rust 파서 + 브라우저가 SVG 를 그림 (고름)** | wasm 이 설치판과 같은 SVG 를 만들고(`slide_svgs`), 브라우저가 `<img>` → canvas 로 그 PC 글꼴(윈도우면 맑은 고딕)로 그림. 줄바꿈 폭도 브라우저 canvas `measureText` 로 잼 | 새 의존성 없음 (wasm +0.3 MB) · GPL 그대로 | **3.2 / 11.3** · 설치판 직접 그리기와 차이 0~0.4% | 설치판과 같은 그림 · 같은 슬라이드 글. 한 벌 10장에 0.1~0.3초 |
| B. 같은 Rust 파서 + resvg 를 wasm 에서 | SVG 를 wasm 안 resvg 로 PNG | resvg 는 이미 들어 있음 | (재지 않음) | 브라우저는 그 PC 글꼴 파일을 줄 수 없어 Pretendard 같은 받은 글꼴로만 그림 → 맑은 고딕 PPT 가 다른 글꼴로 나옴. A 보다 나쁨 |
| C. `@aiden0z/pptx-renderer` 1.4.0 (npm) | PPTX → HTML/SVG DOM | 5.5 MB(ECharts · JSZip 포함) · Apache-2.0 | 5.3 / 11.2 (DOM 을 그대로 찍은 값 — 가장 좋은 경우) | 화살표 같은 도형 · 일부 줄바꿈은 A 보다 낫다. 그러나 결과가 DOM 이라 그림으로 만들려면 DOM→그림(html2canvas · foreignObject)을 한 번 더 거쳐야 하고 그때 글꼴 · 그라데이션이 더 틀어진다. 설치판과 다른 그림 |
| D. `pptx-preview` 1.0.7 (npm) | PPTX → DOM | 1.8 MB · ISC | 70 (자른 자리가 어긋난 장이 많아 불완전 — 첫 장도 글꼴 굵기 · 줄 간격이 다름) | 충실도 낮음 |
| (E. LibreOffice wasm) | 오피스 전체를 wasm 으로 | 수십~100 MB 이상 | 재지 않음 | 예배 PC 에서 처음 열 때 너무 무겁다 |

![PowerPoint · 웹(A) · pptx-renderer(C) · pptx-preview(D)](images/pptx-web-compare.jpg)

왼쪽부터 PowerPoint · **웹(A)** · pptx-renderer(C) · pptx-preview(D, 둘째 장부터 자른 자리가 어긋남).

**고른 까닭**: A 는 설치판과 그림이 같아서(차이 0~0.4%) 미리보기 · 송출 · 설치판 캐시가 한 모양이고, 새 라이브러리 없이 이미 있는 파서를 그대로 쓴다.
예배용 슬라이드(가사 · 소식 · 구절 · 그림 · 표)는 PowerPoint 와 거의 같다 — 예배에 쓸 수 있다.

## 한계 (설치판 직접 그리기와 같은 것)

- 화살표 등 일부 도형은 사각형으로 (pptx-renderer 는 그림). 애니메이션 · 동영상 · 효과(그림자 일부) · SmartArt 는 그리지 않는다.
- 글꼴은 **그 컴퓨터에 깔린 것**: 윈도우 PC 는 맑은 고딕 · 바탕 등 PowerPoint 와 같고, 맥 · 휴대폰은 비슷한 글꼴로 바뀐다.
  교회가 올린 글꼴(2C `fonts.css`)은 SVG 그림 안에서 쓰지 않는다(브라우저가 그림 속 웹 글꼴을 막음) — 다음 일: 그 글꼴을 SVG 에 data: 로 넣기.
- 숨긴 슬라이드는 넣지 않는다 (설치판과 같음, PowerPoint 내보내기는 넣음).
- 슬라이드 1000장까지(실제 PPT 2060개 가운데 가장 많은 것 340장). PNG 를 한 장씩 올리므로 많으면 시간이 걸린다 (띠에 'n/전체장').

## 큰 파일 · 영상 (점검 N3, 2026-11-29)

- zip 을 풀 때 그리는 데 쓰는 항목(XML · 관계 · 그림)만 읽는다 — 영상 · 소리 · 넣은 개체는 읽지도 세지도 않는다. 상한: 항목 하나 64 MiB · 합 512 MiB · 항목 2만 개 (`pptx::Pkg::open`).
- 이 PC 실제 PPT 2060개로 잼: 쓰는 항목 하나 최대 31 MB · 합 최대 265 MB · 항목 수 최대 1266 · 슬라이드 최대 340장. 영상이 든 것 125개.
- 가장 큰 것 · 영상이 든 것 19개(94 MB ~ 1.2 GB, 영상 최대 13개 · 333 MB)를 설치판 길(`real_pptx_list`)과 웹 길(wasm → canvas PNG) 모두로 열어 슬라이드가 다 나옴.
  처음 상한(전체 256 MiB, 영상도 셈)에서는 2개가 막혔고, 웹은 300장 상한에 340장짜리 하나가 막혔다 → 고침.

## 코드

| 곳 | 하는 일 |
|---|---|
| `wp-core/src/pptx/build.rs slide_svgs` | pptx 바이트 → 슬라이드마다 (그림을 data: 로 넣은 SVG, 슬라이드 글). `build_into` 의 `slide-NNN.svg` 와 같다 (시험 `web_svg_tests`) |
| `wp-core/src/pptx/svg.rs run_width` | 웹에서는 글 폭을 `crate::web::measure_text`(브라우저 canvas)로 — 그리는 글꼴과 줄바꿈이 맞게 |
| `wp-app/src/web/media.rs install` | `window.wpPptSvgs(Uint8Array)` |
| `web/app/media-glue.js pptSlides · svgToPng` | SVG → canvas → PNG, 올리기, 슬라이드쇼 순서 |

## 확인

- `tools/web/media-e2e.js` 23개: PowerPoint 3장 → 순서 하나(슬라이드쇼 · 슬라이드 글) · 교회 저장소에서 PNG 1920×1080 · 클라우드 출력 탭에 첫 슬라이드 그림.
- `cargo test -p wp-core web_svg_tests` (설치판 SVG 와 같음).
- 위 비교표: `tmp/pptweb`(PowerPoint COM 내보내기 · `real_pptx` 시험 · 웹 탭 · npm 두 라이브러리를 Edge 헤드리스로 찍음) — 시험 자료 외에는 저장소에 넣지 않음.
