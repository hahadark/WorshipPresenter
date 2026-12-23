# 자막 디자인 고르기 · PPT 찬양 가져오기 · 긴 절 끊기와 단어 바꾸기

시안: `docs/mockups/2026-12-08-caption-ppt-bible/index.html`

## 자막 디자인 고르기
- 화면 → 자막 디자인 고르기…, 인스펙터 글자 탭 '디자인'. 코어 `designs.rs`, 화면 `design_ui.rs`.
- 카드를 누르면 바로 적용. 순서에 따로 지정한 템플릿은 바꾸지 않는다. 기본 제공 모양을 고치면 '내 디자인' 복사본.

## PPT 찬양 → 텍스트 찬양
- 파일 → PPT 찬양 가져오기…, 찬양 라이브러리 'PPT에서', 창을 연 채 폴더·.pptx 끌어 놓기. 코어 `pptimport.rs`, 화면 `pptimport_ui.rs`.
- 원본은 읽기만 한다. 겹침(가사 80% 이상)은 기본 건너뛰기. 가져온 묶음은 한 번에 되돌린다(그 뒤 고친 곡은 남긴다).

## 긴 절 끊기 · 단어 바꾸기
- 인스펙터 글자 탭, 편집 → 단어 바꾸기…. 코어 `reflow.rs`, 화면 `reflow_ui.rs`.
- 설정 `split.lines{main,overlay}` · `split.noOrphan` · `wordReplace{on,rules}` (defaults.json 에는 넣지 않는다: 1.x 설정 지문).
- F5 · F6 은 예배당 장을 넘긴다. 방송 화면은 slide["alt"]["overlay"] 에서 지금 장에 맞는 장. 방송이 더 잘게 끊기면 같은 예배당 장을 되풀이해(`sub`) 방송 장부터 넘긴다.

## 점검 인자
`--menu-act <id>` · `--ppt-load <폴더>` · `--ppt-view N`
