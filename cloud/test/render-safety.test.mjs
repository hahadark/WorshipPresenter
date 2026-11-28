// 점검 2026-11-28 1번: 출력 화면 render.js 가 문서 값(템플릿 · 슬라이드 편집 · 겹침)을 속성 · style 에 그대로 넣어 스크립트가 들어가던 것
// DOM 없이 node vm 으로 render.js 를 띄우고, 그린 HTML 글에 속성을 깨고 나온 요소(onerror · <img src=x)가 없는지 본다.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const el = () => { const e = { style: {}, dataset: {}, children: [], innerHTML: '', classList: { add() {} }, appendChild(c) { this.children.push(c); this.innerHTML += c.innerHTML || ''; return c; }, insertAdjacentHTML(_, h) { this.innerHTML += h; }, querySelectorAll: () => [], querySelector: () => null, insertBefore(c) { this.children.push(c); this.innerHTML += c.innerHTML || ''; return c; } }; return e; };
const win = { document: { createElement: el, createTextNode: s => ({ innerHTML: String(s) }), getElementById: () => null, head: el(), documentElement: el() }, location: { origin: "https://x.example" }, navigator: {}, setTimeout, clearTimeout, setInterval: () => 0, clearInterval() {}, requestAnimationFrame: () => 0, console };
win.window = win;
runInNewContext(readFileSync(join(root, 'web', 'shared', 'render.js'), 'utf8'), win);
const R = win.BCRender;
const tpl = JSON.parse(readFileSync(join(root, 'crates', 'wp-core', 'data', 'template-base.json'), 'utf8'));
const EVIL = 'cover"><img src=x onerror=alert(1)>';
const broke = h => /<img src=x|<b>|" ?on\w+=/.test(h); // 속성 밖으로 나온 요소 · 이벤트 속성 (값 안에 남은 글자는 해 없음)

test('safeUrl: 이미 인코딩된 주소여도 따옴표 · 꺾쇠는 늘 막음 · javascript: 는 빈 주소', () => {
  assert.equal(R.safeUrl('/lib/file?p=a%20b"><img src=x onerror=alert(1)>'), '/lib/file?p=a%20b%22%3E%3Cimg%20src=x%20onerror=alert%281%29%3E');
  assert.equal(R.safeUrl("/x%41.png') ;background:url(//evil"), "/x%41.png%27%29%20;background:url%28//evil");
  assert.equal(R.safeUrl('javascript:alert(1)'), '');
  assert.equal(R.safeUrl('/api/v1/assets/abc/file'), '/api/v1/assets/abc/file', '보통 주소는 그대로');
  assert.equal(R.safeUrl('/lib/file?p=C%3A%5Cx.png'), '/lib/file?p=C%3A%5Cx.png');
});

test('슬라이드 편집 요소(fit · align · opacity · font) 의 이상한 값이 속성 밖으로 못 나감 · 글 내용은 그대로', () => {
  const slide = { kind: 'text', ref: '', parts: [{ verse: 0, text: '가사 "따옴표"' }], edit: { allOutputs: true, items: [
    { type: 'image', src: 'a%20.png', fit: EVIL, x: 1, y: 1, w: 10, h: 10, opacity: '1"><b>' },
    { type: 'text', text: '글 "그대로"', align: EVIL, color: EVIL, valign: EVIL, x: 1, y: 1, w: 10, h: 10, radius: '0"><b>' },
    { type: 'shape', fill: EVIL, x: 1, y: 1, w: 10, h: 10 },
  ] } };
  const h = R.buildContent(slide, tpl, '').innerHTML;
  assert.ok(!broke(h), h);
  assert.ok(h.includes('글 &quot;그대로&quot;') && h.includes('가사 &quot;따옴표&quot;'), '글은 esc 로 그대로');
});

test('템플릿 값(글꼴 · 색 · 그림자 · 상자 · 배경 · 로고)의 이상한 값이 style 밖으로 못 나감', () => {
  const t = { ...tpl, font: { ...tpl.font, color: EVIL, family: `'Malgun Gothic"><img src=x onerror=alert(1)>'` }, shadow: { ...tpl.shadow, enabled: true, color: EVIL },
    box: { ...tpl.box, enabled: true, gradient: EVIL }, background: { type: 'image', image: '/a%20.png"><img src=x onerror=alert(1)>', imageFit: EVIL, color: EVIL },
    logo: { show: true, image: '/l.png', opacity: '1"><img src=x onerror=alert(1)>' } };
  const slide = { kind: 'title', ref: '제목', bg: '/bg%20.png\') ;x:url("><img src=x onerror=alert(1)>' };
  assert.ok(!broke(R.buildContent(slide, t, '').innerHTML));
  assert.ok(!broke(R.backgroundCss(t)), R.backgroundCss(t));
  assert.ok(!broke(R.buildStage(t).innerHTML));
});

test('겹침(자막 · 이름 자막 · 로고) 값도 거름', () => {
  const list = [{ id: 'a', type: 'text', text: '공지 "글"', size: '40"><img src=x onerror=alert(1)>', color: '#fff', opacity: EVIL, position: 'bottom' },
    { id: 'b', type: 'logo', image: '/a.png', size: EVIL }];
  const h = R.buildOverlays(list, tpl).innerHTML;
  assert.ok(!broke(h), h);
  assert.ok(h.includes('공지 &quot;글&quot;'));
});
