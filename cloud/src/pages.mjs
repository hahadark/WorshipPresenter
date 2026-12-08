// 페이지(HTML): 설치판과 같은 web/ 의 파일을 그대로 가져와(복사본을 두지 않는다) 머리에 어댑터만 끼운다.
// 어댑터(client/adapter.js)가 EventSource('/events') 를 클라우드 실시간 연결로 바꿔 주므로 페이지 · 렌더러는 고치지 않는다.
import outputHtml from '../../web/output/index.html';
import stageHtml from '../../web/output/stage.html';
import remoteHtml from '../../web/remote/index.html';
import editorHtml from '../../web/editor/index.html';
import loginHtml from '../client/login.html';
import ownerHtml from '../client/owner.html';
import deniedHtml from '../client/denied.html';
import controlHtml from '../../web/app/index.html'; // 3단계 웹 조작 화면 (wasm 은 정적 파일 /control/*)
import camerasHtml from '../client/media/cameras.html'; // 4단계 B: 카메라를 이름으로 맞추기
import demoHtml from '../client/demo.html'; // 7단계 둘러보기
import helpHtml from '../client/help.html'; // 도움말 (2026-11-29)
import desktopHtml from '../client/desktop.html'; // 웹 계정으로 설치판 로그인: 승인 · 끝 화면
import cueViewHtml from '../client/cue/view.html'; // 교회별 중계 큐: 보기
import cueControlHtml from '../client/cue/control.html'; // 진행자
import cueSetupHtml from '../client/cue/setup.html'; // 걸기 · 나눠 주기
import { logoutTag, offlineTag } from './offline.mjs'; // 6단계 오프라인

const PAGES = { output: outputHtml, stage: stageHtml, remote: remoteHtml, editor: editorHtml, login: loginHtml, owner: ownerHtml, denied: deniedHtml, cameras: camerasHtml, demo: demoHtml, control: controlHtml, help: helpHtml, desktop: desktopHtml, 'cue-view': cueViewHtml, 'cue-control': cueControlHtml, 'cue-setup': cueSetupHtml };
/** 웹판이 새로 만든 페이지 (어댑터가 필요 없고, 엄격한 보안 머리글을 붙인다) */
const OWN = ['login', 'owner', 'denied', 'cameras', 'demo', 'help', 'desktop', 'cue-view', 'cue-control', 'cue-setup'];

/** 통합 계정 모드의 도움말: 구글 로그인 · 구글 이메일 초대 안내를 바꾼다 */
const accountHelp = html => html
  .replace('<b>구글로 로그인</b> → 교회가 여럿이면 <b>교회 고르기</b>.', '<b>인공랩 계정</b>(아이디 · 비밀번호)으로 로그인 → 교회가 여럿이면 주인 화면의 <b>교회 바꾸기</b>.')
  .replace(/<a href="#people">[^<]*<\/a>/, '')
  .replace(/<h2 id="people">[\s\S]*?(?=<h2 )/, '');

/** <head> 바로 뒤에 설정과 어댑터를 넣는다. 설정 값이 글 밖으로 새지 않게 '<' 를 바꾼다 */
export function inject(html, cfg, nonce = '') {
  const data = JSON.stringify(cfg).replace(/</g, '\\u003c');
  // 2C: 로그인한 페이지는 교회가 올린 글꼴(@font-face)을 받는다 — 글꼴이 없는 PC 의 OBS · 브라우저에서도 템플릿 글꼴로 보이게
  const fonts = cfg.authed ? '<link rel="stylesheet" href="/api/v1/assets/fonts.css">' : '';
  // 출력 · 무대 화면에는 4단계 B 미디어 부품(카메라 이름 맞추기 · 휴대폰 카메라 신호 · 탭끼리 영상 맞추기)도
  const media = cfg && (cfg.page === 'output' || cfg.page === 'stage') ? '<script src="/cloud/media/media.js"></script>' : '';
  // 6단계: 출력 · 무대 화면(OBS · 예배당 PC)도 오프라인 담기 — 끊긴 채 새로 고쳐도 페이지가 뜨고 마지막 화면을 보인다 (offline.js · adapter.js)
  const offline = cfg && (cfg.page === 'output' || cfg.page === 'stage') ? offlineTag(cfg) : '';
  const tag = `<script>window.WP_CLOUD=${data}</script><script src="/cloud/adapter.js"></script>${fonts}${media}${offline}`;
  const out = /<head[^>]*>/i.test(html) ? html.replace(/<head([^>]*)>/i, `<head$1>${tag}`) : tag + html;
  // 점검 1번: 이 페이지들은 CSP(script-src 'self' 'nonce-…')로 돈다 — 페이지에 원래 있던 · 끼운 <script> 에만 nonce 를 붙인다 (글 안에 끼어든 것은 못 돈다)
  return nonce ? out.replace(/<script(?=[\s>])/gi, `<script nonce="${nonce}"`) : out;
}

/** 출력 · 무대 · 리모컨 · 편집기 페이지의 CSP (점검 2026-11-28 1번 — 출력 화면에 글이 끼어들어도 스크립트는 돌지 않게).
 *  그림 · 영상은 어디서든(교회가 넣은 바깥 주소), 웹 소스 · 유튜브는 iframe 으로, 연결 · 스크립트는 같은 곳에서만 */
export const outputCsp = nonce => `default-src 'self'; script-src 'self' 'nonce-${nonce}'; style-src 'self' 'unsafe-inline'; img-src * data: blob:; media-src * data: blob:; font-src 'self' data:; frame-src http: https:; connect-src 'self'; worker-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'`;
const CSP_PAGES = ['output', 'stage', 'remote', 'editor'];

export function pageFor(name, cfg, nonce = '') {
  const html = PAGES[name];
  if (!html) throw new Error(`모르는 페이지: ${name}`);
  // 3단계: 조작 화면은 어댑터 없이 설정 · 기준 주소(/control/)만
  if (name === 'control') return html.replace(/<head([^>]*)>/i, `<head$1><base href="/control/"><script>window.WP_CLOUD=${JSON.stringify(cfg).replace(/</g, '\\u003c')}</script>${cfg.authed ? '<link rel="stylesheet" href="/api/v1/assets/fonts.css">' : ''}${offlineTag(cfg)}`);
  if (OWN.includes(name)) {
    const own = name === 'help' && cfg.accountMode ? accountHelp(html) : html;
    const page = own.replace('"__WP_CLOUD__"', JSON.stringify(cfg).replace(/</g, '\\u003c'));
    // 6단계: 로그아웃 단추가 있는 페이지는 못 올린 고친 것 확인 · 보관 지우기
    return name === 'owner' || name === 'denied' ? page.replace('</head>', `${logoutTag}</head>`) : page;
  }
  return inject(html, cfg, nonce);
}

/**
 * 페이지 응답. 새로 만든 페이지(로그인 · 주인)는 엄격한 CSP, 리모컨 · 편집기는 다른 사이트 안에 끼워 넣지 못하게만,
 * 출력 · 무대 · 리모컨 · 편집기는 스크립트만 같은 곳 + nonce 로 막고 그림 · 영상 · 웹 소스는 열어 둔다 (outputCsp).
 */
export function page(name, cfg, status = 200) {
  const headers = {
    'content-type': 'text/html; charset=utf-8',
    'cache-control': 'no-store',
    'referrer-policy': 'no-referrer',
    'x-content-type-options': 'nosniff',
  };
  if (OWN.includes(name)) headers['content-security-policy'] = "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";
  if (OWN.includes(name) || name === 'remote' || name === 'editor') headers['x-frame-options'] = 'DENY';
  // 3단계 조작 화면: wasm 을 돌리고(wasm-unsafe-eval) 같은 곳에만 붙는다. 다른 사이트 안에 끼우지 못하게
  if (name === 'control') {
    headers['content-security-policy'] = "default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'";
    headers['x-frame-options'] = 'DENY';
  }
  let nonce = '';
  if (CSP_PAGES.includes(name)) {
    nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16)))).replace(/[+/=]/g, '');
    headers['content-security-policy'] = outputCsp(nonce);
  }
  return new Response(pageFor(name, cfg, nonce), { status, headers });
}
