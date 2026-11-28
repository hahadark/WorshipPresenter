/* 워십프리젠터 공용 렌더러
 * 미리보기·Live 모니터·전체 화면 창·OBS 출력이 모두 같은 코드로 그린다.
 * 모든 크기는 템플릿 해상도(width×height) 기준이며, 화면에는 transform: scale 로 맞춘다.
 */
(function (global) {
  'use strict';

  /**
   * 글꼴 이름 → 그 글꼴 파일을 직접 가리키는 별칭 (@font-face src: local(이름))
   * 윈도우의 DirectWrite(크롬·Electron)는 글꼴을 스타일별 가족으로 묶어, '구세군체 Bold' 처럼 이름은 Bold 인데 파일 안의 굵기가 400 인
   * 글꼴을 Regular 와 겹친다고 보고 숨긴다 — PowerPoint(GDI)에서는 보이는데 화면에서는 기본 글꼴로 나왔다 (2026-11-10).
   * local() 은 글꼴의 전체 이름·PostScript 이름으로 파일을 찾아 이 문제가 없다. 못 찾으면 뒤의 보통 이름으로 넘어간다.
   */
  const localFonts = new Map();
  function localFontAlias(name) {
    const n = String(name || '').trim();
    if (!n || typeof document === 'undefined') return `'${n}'`;
    let alias = localFonts.get(n);
    if (!alias) {
      alias = 'wpf-' + (localFonts.size + 1);
      localFonts.set(n, alias);
      const q = s => '"' + s.replace(/["\\]/g, '') + '"';
      const names = [n, n.replace(/\s+/g, '')].filter((v, i, a) => a.indexOf(v) === i);
      let st = document.getElementById('wp-local-fonts');
      if (!st) { st = document.createElement('style'); st.id = 'wp-local-fonts'; (document.head || document.documentElement).appendChild(st); }
      st.appendChild(document.createTextNode(`@font-face{font-family:${q(alias)};src:${names.map(x => `local(${q(x)})`).join(',')};}\n`));
    }
    return `'${alias}'`;
  }

  /** 템플릿 글꼴 목록('구세군체 Bold', 'Malgun Gothic', …)의 첫 글꼴에 local() 별칭을 앞에 (일반 글꼴 이름이면 그대로 작동) */
  function withLocalFont(family) {
    const s = String(family || '');
    const m = /^\s*['"]([^'"]{1,60})['"]/.exec(s);
    if (!m || /^(sans-serif|serif|monospace|system-ui)$/i.test(m[1])) return s;
    return `${localFontAlias(m[1])},${s}`;
  }

  function esc(s) {
    return String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }

  /**
   * 값 거르기 (점검 2026-11-28 1번): 템플릿 · 슬라이드 · 겹침 값은 여기서 style · 속성에 그대로 들어간다.
   * 글 내용(TEXT_KEYS — 그릴 때 늘 esc)이 아닌 모든 글 값에서 속성을 깨는 글자를 바꾼다: " → ' , < > ` 는 지움.
   * 숫자 · 참거짓은 그대로, DOM 요소 같은 평범하지 않은 것은 손대지 않는다. 바깥으로 내보내는 함수는 모두 이것을 거친다(맨 아래).
   */
  const TEXT_KEYS = new Set(['text', 'text2', 'ref', 'title', 'subtitle', 'label', 'heading', 'caption', 'doneText', 'sub', 'note', 'versionName', 'footer']);
  const plain = v => v && typeof v === 'object' && (Array.isArray(v) || Object.prototype.toString.call(v) === '[object Object]');
  function scrub(v, key, depth = 0) {
    if (typeof v === 'string') return TEXT_KEYS.has(key) ? v : v.replace(/"/g, "'").replace(/[<>`]/g, '');
    if (!plain(v) || depth > 12) return v;
    if (Array.isArray(v)) return v.map(x => scrub(x, key, depth + 1));
    const o = {};
    for (const k of Object.keys(v)) o[k] = scrub(v[k], k, depth + 1);
    return o;
  }

  function hexToRgba(hex, a) {
    const m = /^#?([0-9a-f]{6})$/i.exec(hex || '');
    if (!m) return hex || 'transparent';
    const n = parseInt(m[1], 16);
    return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
  }

  /** 안전영역·여백을 반영한 본문 영역 (px) */
  function contentRect(t) {
    const sx = t.width * (t.safeArea || 0) / 100;
    const sy = t.height * (t.safeArea || 0) / 100;
    const p = t.padding;
    return { left: sx + p.left, top: sy + p.top, width: t.width - 2 * sx - p.left - p.right, height: t.height - 2 * sy - p.top - p.bottom };
  }

  function textStyle(t) {
    const f = t.font;
    const css = [
      `font-family:${withLocalFont(f.family)}`, `font-weight:${f.weight}`, `color:${f.color}`,
      `line-height:${f.lineHeight}`, `letter-spacing:${f.letterSpacing || 0}px`,
    ];
    if (f.style) css.push(`font-style:${f.style}`);
    const shadows = [];
    if (t.shadow && t.shadow.enabled) shadows.push(`${t.shadow.x}px ${t.shadow.y}px ${t.shadow.blur}px ${t.shadow.color}`);
    if (shadows.length) css.push(`text-shadow:${shadows.join(',')}`);
    if (t.stroke && t.stroke.width > 0) css.push(`-webkit-text-stroke:${t.stroke.width * 2}px ${t.stroke.color}`, 'paint-order:stroke fill');
    return css.join(';');
  }

  // 'hanging' = 왼쪽 정렬 + 내어쓰기 (절 번호를 왼쪽 칸에 두고 본문 줄을 맞춘다)
  const isHanging = t => t.align === 'hanging';
  const textAlign = a => (a === 'hanging' ? 'left' : a);

  /** 장절 글자: 슬라이드별 범위 또는 전체 범위(고정) */
  function refText(slide, t) {
    return t.reference.mode === 'passage' && slide.title ? slide.title : slide.ref;
  }

  function refHtml(slide, t, pos) {
    const r = t.reference;
    if (!r.show || r.position !== pos || !refText(slide, t)) return '';
    return `<div class="bc-ref" style="font-size:${r.size}px;color:${r.color};font-weight:${r.weight};text-align:${textAlign(r.align || t.align)}">${esc(refText(slide, t))}</div>`;
  }

  /** 화면 위/아래 가장자리에 고정된 장절 (본문 길이와 상관없이 같은 자리) */
  function fixedRefHtml(slide, t, rect) {
    const r = t.reference;
    if (!r.show || !String(r.position).startsWith('fixed') || !refText(slide, t)) return '';
    const off = Number(r.offset ?? 60);
    const sy = t.height * (t.safeArea || 0) / 100;
    // 본문 영역(area) 기준 좌표로 바꿔 배치
    const vpos = r.position === 'fixed-top'
      ? `top:${sy + off - rect.top}px`
      : `bottom:${sy + off - (t.height - rect.top - rect.height)}px`;
    return `<div class="bc-ref bc-ref-fixed" style="position:absolute;left:0;right:0;${vpos};margin:0;font-size:${r.size}px;color:${r.color};font-weight:${r.weight};text-align:${textAlign(r.align || t.align)};${textStyle(t).replace(/font-weight:[^;]+;?/, '').replace(/color:[^;]+;?/, '')}">${esc(refText(slide, t))}</div>`;
  }

  /** 내어쓰기: 절마다 [번호 칸 | 본문] 두 칸. 줄이 바뀌어도 본문 시작 위치가 맞는다 */
  function hangingHtml(slide, t) {
    const vn = t.verseNumbers;
    const digits = Math.max(1, ...slide.parts.map(p => String(p.verse).length));
    const numW = vn.show ? `calc(${(digits * 0.6 * vn.scale).toFixed(2)}em + 0.1em)` : '0px';
    return slide.parts.map(p => {
      let h = '';
      if (p.heading && t.headings.show && (!p.partIndex || p.partIndex === 1)) {
        h += `<div class="bc-heading" style="font-size:${t.headings.size}px;color:${t.headings.color}">${esc(p.heading)}</div>`;
      }
      const showNum = vn.show && (!p.partIndex || p.partIndex === 1);
      const pre = p.partIndex > 1 ? '… ' : '';
      const post = p.partIndex && p.partIndex < p.partCount ? ' …' : '';
      h += `<div class="bc-hang" style="grid-template-columns:${numW} 1fr;column-gap:${vn.show ? '0.35em' : '0'}">`
        + `<span class="bc-hn" style="color:${vn.color};font-size:${vn.scale}em">${showNum ? p.verse : ''}</span>`
        + `<span class="bc-ht">${esc(pre + p.text + post)}${p.text2 ? `<span class="bc-par">${esc(p.text2)}</span>` : ''}</span></div>`;
      return h;
    }).join('');
  }

  function partsHtml(slide, t) {
    // 가사·공지(text)는 내어쓰기와 상관없이 줄바꿈을 지킨다 (내어쓰기는 성경 절 번호용 — 찬송가 두 줄이 한 줄로 합쳐지던 문제)
    if (isHanging(t) && slide.kind !== 'text') return hangingHtml(slide, t);
    if (slide.kind === 'text') {
      const strip = global.BCGroup ? global.BCGroup.stripChords : (t => t);
      return slide.parts.map(p => {
        const t = strip(p.text);
        const fmt = s => (global.BCGroup && global.BCGroup.fmtHtml ? global.BCGroup.fmtHtml(s, esc) : esc(s)); // **굵게** · {크기:…} · {색:…}
        if (!/^\s*>/m.test(t)) return `<span class="bc-verse bc-pre">${fmt(t)}</span>`;
        // 번역 줄 ('> Amazing grace') 은 원래 줄 밑에 작게
        return `<span class="bc-verse">${t.split('\n').map(l => /^\s*>/.test(l) ? `<span class="bc-tr">${fmt(l.replace(/^\s*>\s?/, ''))}</span>` : `<span class="bc-line">${fmt(l) || '&nbsp;'}</span>`).join('')}</span>`;
      }).join('');
    }
    const vn = t.verseNumbers;
    return slide.parts.map(p => {
      let h = '';
      if (p.heading && t.headings.show && (!p.partIndex || p.partIndex === 1)) {
        h += `<span class="bc-heading" style="font-size:${t.headings.size}px;color:${t.headings.color}">${esc(p.heading)}</span>`;
      }
      const showNum = vn.show && (!p.partIndex || p.partIndex === 1);
      const pre = p.partIndex > 1 ? '… ' : '';
      const post = p.partIndex && p.partIndex < p.partCount ? ' …' : '';
      h += `<span class="bc-verse${t.verseBreak ? ' bc-break' : ''}">`
        + (showNum ? `<span class="bc-vn" style="color:${vn.color};font-size:${vn.scale}em">${p.verse}</span>` : '')
        + esc(pre + p.text + post) + (p.text2 ? `<span class="bc-par">${esc(p.text2)}</span>` : '') + '</span>';
      return h;
    }).join(t.verseBreak ? '' : ' ');
  }

  /** 슬라이드 본문 DOM 생성 (아직 크기 맞춤 전) */
  /** 주소를 한 번만 인코딩 (/lib/file?p=%3A… 처럼 이미 인코딩된 주소는 그대로) */
  function safeUrl(u) {
    u = String(u || '');
    u = /%[0-9A-Fa-f]{2}/.test(u) ? u : encodeURI(u);
    // 이미 인코딩된 주소여도 속성 · CSS url('…') 밖으로 나가는 글자는 늘 막는다 (점검 1번). javascript: 같은 것은 빈 주소로
    if (/^\s*(javascript|vbscript|data:text\/html)/i.test(u)) return '';
    return u.replace(/["'<>\\\s()`]/g,c => '%' + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0'));
  }

  /** 영상 파일 주소인가 (/lib/file?p=…mp4 등) */
  function isVideo(url) {
    if (!url) return false;
    let u = String(url);
    try { u = decodeURIComponent(u); } catch { /* 그대로 */ }
    return /\.(mp4|m4v|webm|mov)$/i.test(u.split('#')[0]);
  }
  /** 소리 없이 반복 재생하는 배경 영상 */
  const videoTag = (url, cls, style = '', fit = 'cover') => `<video class="${cls}" src="${safeUrl(url)}" autoplay muted loop playsinline preload="auto" style="object-fit:${fit};${style}"></video>`;

  /** 이 출력에서 PPT·찬송가 슬라이드를 가사 글자만으로 보이는가 */
  function lyricsOnly(t) {
    return t.pptMode ? t.pptMode === 'lyrics' : !!(t.background && t.background.type === 'transparent');
  }

  /**
   * 슬라이드 편집(slide.edit) 을 이 출력에 적용: 글상자 위치·꾸미기를 반영한 템플릿과 영역
   * 투명 배경(OBS 자막) 출력에는 '모든 출력에 적용' 일 때만 (글 내용은 늘 반영)
   */
  function editFor(slide, t) {
    const e = slide.edit;
    if (!e || (!e.allOutputs && lyricsOnly(t))) return null;
    const k = t.height / 1080;
    const s = e.style || {};
    const t2 = { ...t, font: { ...t.font }, box: { ...t.box } };
    if (s.size) { t2.font.size = Math.round(s.size * k); t2.font.minSize = Math.min(t.font.minSize, t2.font.size); }
    if (typeof s.autoFit === 'boolean') t2.font.autoFit = s.autoFit;
    if (s.color) t2.font.color = s.color;
    if (typeof s.bold === 'boolean') t2.font.weight = s.bold ? 700 : 400;
    if (s.italic) t2.font.style = 'italic';
    if (s.lineHeight) t2.font.lineHeight = s.lineHeight;
    if (s.align) t2.align = s.align;
    if (s.valign) t2.valign = s.valign;
    if (s.boxColor) t2.box = { ...t.box, enabled: true, gradient: '', color: s.boxColor, opacity: s.boxOpacity ?? 0.6, radius: s.radius ?? t.box.radius ?? 12, padding: s.padding ?? t.box.padding ?? 24 };
    if (s.shadow === false) t2.shadow = { ...(t.shadow || {}), enabled: false };
    const b = e.box;
    const rect = b ? { left: b.x * t.width / 100, top: b.y * t.height / 100, width: b.w * t.width / 100, height: b.h * t.height / 100 } : contentRect(t);
    return { t: t2, rect, e };
  }

  /** 덧붙인 글상자·그림·도형 (본문 영역 기준 좌표로) */
  function editItemsHtml(items, t, rect, below) {
    const k = t.height / 1080;
    return (items || []).filter(x => !!x.below === below).map(x => {
      const pos = `position:absolute;left:${x.x * t.width / 100 - rect.left}px;top:${x.y * t.height / 100 - rect.top}px;width:${x.w * t.width / 100}px;height:${x.h * t.height / 100}px;opacity:${x.opacity ?? 1};border-radius:${x.type === 'shape' && x.ellipse ? '50%' : (x.radius || 0) + 'px'};overflow:hidden;box-sizing:border-box;`;
      if (x.type === 'image') {
        if (!x.src) return '';
        if (isVideo(x.src)) return videoTag(x.src, 'bc-eitem', pos, x.fit || 'cover');
        const c = x.crop;
        if (c && (c.l || c.t || c.r || c.b)) { // 자른 그림 (PPT srcRect): 그림을 키워 놓고 상자 밖은 잘라 낸다
          const cw = Math.max(0.01, 1 - (c.l || 0) - (c.r || 0)), ch = Math.max(0.01, 1 - (c.t || 0) - (c.b || 0));
          return `<div class="bc-eitem" style="${pos}"><img alt="" src="${safeUrl(x.src)}" style="position:absolute;left:${-(c.l || 0) / cw * 100}%;top:${-(c.t || 0) / ch * 100}%;width:${100 / cw}%;height:${100 / ch}%;max-width:none;display:block"></div>`;
        }
        return `<img class="bc-eitem" alt="" src="${safeUrl(x.src)}" style="${pos}object-fit:${x.fit || 'cover'}">`;
      }
      if (x.type === 'shape') return `<div class="bc-eitem" style="${pos}background:${esc(x.fill || '#1d3557')}"></div>`;
      if (x.type === 'camera') return camTag(x.deviceId, x.fit, pos + 'background:#000', 'bc-eitem');
      const just = { top: 'flex-start', middle: 'center', bottom: 'flex-end' }[x.valign] || 'center';
      const shadow = t.shadow && t.shadow.enabled && !x.fill && x.shadow !== false ? `text-shadow:${t.shadow.x}px ${t.shadow.y}px ${t.shadow.blur}px ${t.shadow.color};` : '';
      // font: 글상자 글꼴 (PPT 에서 꺼낸 글 등, 없으면 템플릿 글꼴) · fit: 넘치면 글자를 줄임 (fitItems)
      const family = x.font && /^[\w가-힣\u3131-\u318e .+\-()]{1,60}$/.test(x.font) ? `${localFontAlias(x.font)},'${x.font}',${t.font.family}` : t.font.family;
      return `<div class="bc-eitem bc-etext"${x.fit ? ' data-fit="1"' : ''} style="${pos}display:flex;flex-direction:column;justify-content:${just};padding:${(x.padding ?? 12) * k}px;${x.fill ? `background:${esc(x.fill)};` : ''}font-family:${esc(family)};font-size:${(x.size || 60) * k}px;color:${esc(x.color || '#fff')};font-weight:${x.bold ? 700 : 400};${x.italic ? 'font-style:italic;' : ''}line-height:${Number(x.lineHeight) || 1.3};text-align:${x.align || 'center'};white-space:pre-wrap;${shadow}">${esc(x.text || '')}</div>`;
    }).join('');
  }

  /** 슬라이드쇼 카운트다운: '예배 시작까지 04:59' (화면 오른쪽 아래) */
  function countdownHtml(slide, t) {
    const c = slide.countdown;
    if (!c || !c.target) return '';
    const s = Math.round(t.height / 1080 * 100) / 100;
    startTicking();
    return `<div class="bc-cd" style="position:absolute;right:${60 * s}px;bottom:${50 * s}px;padding:${14 * s}px ${26 * s}px;border-radius:${16 * s}px;background:rgba(0,0,0,.62);color:#fff;font-family:${t.font.family};text-align:center;z-index:5">`
      + (c.label ? `<div style="font-size:${30 * s}px;opacity:.85">${esc(c.label)}</div>` : '')
      + `<div class="bc-ov" data-ov="countdown" data-o='${esc(JSON.stringify({ target: c.target, doneText: c.doneText || '' }))}' style="font-size:${78 * s}px;font-weight:800;font-variant-numeric:tabular-nums;line-height:1.1">${esc(countdownText({ target: c.target }))}</div></div>`;
  }

  /** 카메라 영상 자리 (만든 뒤 attachCameras 로 연결) */
  function camTag(deviceId, fit, style, cls = '') {
    return `<video class="bc-camv ${cls}" data-cam="${esc(deviceId || '')}" muted autoplay playsinline style="object-fit:${fit === 'contain' ? 'contain' : 'cover'};${style}"></video>`;
  }
  function attachCameras(root) { root.querySelectorAll('video[data-cam]').forEach(v => attachCamera(v, v.dataset.cam)); }

  function buildContent(slide, t, versionName, opts = {}) {
    const area = buildContentInner(slide, t, versionName, opts);
    // 글 없는 슬라이드: 덧붙인 글상자·그림·도형·카메라를 화면 전체 기준으로
    const ed = slide.edit;
    if (ed && ed.items && ed.items.length && ['image', 'score', 'video', 'camera', 'blank'].includes(slide.kind) && (ed.allOutputs || !lyricsOnly(t))) {
      const full = { left: 0, top: 0, width: t.width, height: t.height };
      area.insertAdjacentHTML('beforeend', editItemsHtml(ed.items, t, full, true) + editItemsHtml(ed.items, t, full, false));
    }
    attachCameras(area);
    const cd = countdownHtml(slide, t);
    if (cd) {
      // 화면 기준 위치로 (본문 영역 안쪽 좌표 → 화면 전체)
      const wrap = document.createElement('div');
      wrap.style.cssText = `position:absolute;left:${-parseFloat(area.style.left || 0)}px;top:${-parseFloat(area.style.top || 0)}px;width:${t.width}px;height:${t.height}px;pointer-events:none`;
      wrap.innerHTML = cd;
      area.appendChild(wrap);
    }
    return area;
  }

  function buildContentInner(slide, t, versionName, opts = {}) {
    let rect = contentRect(t);
    const area = document.createElement('div');
    area.className = 'bc-area';
    let kind = slide.kind || 'bible';
    const asLyrics = lyricsOnly(t);
    // PPT·찬송가 그림 슬라이드 → 가사만 (예: OBS 하단 자막). 가사가 없으면 아무것도 안 보인다
    if (asLyrics && (kind === 'score' || kind === 'image') && typeof slide.caption === 'string') {
      if (!slide.caption.trim()) { area.style.cssText = `left:0;top:0;width:${t.width}px;height:${t.height}px;`; return area; }
      slide = { kind: 'text', ref: '', label: slide.label, parts: [{ book: 0, chapter: 0, verse: 0, text: slide.caption.trim() }] };
      kind = 'text';
    }
    // 영상 재생: 화면 전체 (소리·재생 위치는 출력 화면이 syncVideo 로 맞춘다)
    if (kind === 'video') {
      area.style.cssText = `left:0;top:0;width:${t.width}px;height:${t.height}px;`;
      // 유튜브 주소: 임베드 (API 키 없음). 재생·위치·소리는 출력 화면이 syncYouTube 로 코어 상태에 맞춘다
      const yt = slide.youtube && /^[A-Za-z0-9_-]{11}$/.test(slide.youtube.id || '') ? slide.youtube : null;
      if (yt) {
        const st0 = Math.max(0, Math.floor(+yt.start || 0));
        const origin = encodeURIComponent(location.origin);
        area.innerHTML = `<div class="bc-block bc-imgslide" style="background:#000"><iframe class="bc-yt" data-start="${st0}" src="https://www.youtube-nocookie.com/embed/${yt.id}?enablejsapi=1&autoplay=0&mute=1&controls=0&disablekb=1&fs=0&iv_load_policy=3&modestbranding=1&playsinline=1&rel=0&cc_load_policy=0&hl=ko&start=${st0}&origin=${origin}" allow="autoplay; encrypted-media" referrerpolicy="strict-origin-when-cross-origin" style="width:100%;height:100%;border:0;display:block;background:#000;pointer-events:none"></iframe></div>`;
        return area;
      }
      area.innerHTML = `<div class="bc-block bc-imgslide"><video class="bc-play" src="${safeUrl(slide.image || '')}" playsinline preload="auto" muted style="width:100%;height:100%;object-fit:contain;background:#000;display:block"></video></div>`;
      return area;
    }
    // 카메라 슬라이드: 화면 가득
    if (kind === 'camera') {
      const c = slide.camera || {};
      area.style.cssText = `left:0;top:0;width:${t.width}px;height:${t.height}px;`;
      area.innerHTML = `<div class="bc-block bc-imgslide" style="background:#000">${camTag(c.deviceId, c.fit, 'position:absolute;inset:0;width:100%;height:100%')}</div>`;
      return area;
    }
    // 이미지·빈 화면: 화면 전체를 쓴다
    if (kind === 'image' || kind === 'blank' || kind === 'score') {
      area.style.cssText = `left:0;top:0;width:${t.width}px;height:${t.height}px;`;
      if (kind === 'score') {
        // 찬송가: (배경) + 투명 악보 그림을 화면에 맞춰 겹친다
        const sbg = !slide.bg ? '' : slide.bg.startsWith('#') ? `<div class="bc-score-bg" style="background:${esc(slide.bg)}"></div>` : `<img class="bc-score-bg" alt="" src="${safeUrl(slide.bg)}">`;
        area.innerHTML = `<div class="bc-block bc-score">${sbg}<img class="bc-score-img" alt="" src="${safeUrl(slide.image || '')}"></div>`;
      } else {
        area.innerHTML = kind === 'image'
          ? (isVideo(slide.image) ? `<div class="bc-block bc-imgslide">${videoTag(slide.image, 'bc-vid', 'width:100%;height:100%;display:block', 'contain')}</div>` : `<div class="bc-block bc-imgslide"><img alt="" src="${safeUrl(slide.image || '')}"></div>`)
          : `<div class="bc-block bc-blank ${slide.mode === 'background' ? '' : 'bc-black'}"></div>`;
      }
      return area;
    }
    // 슬라이드 편집: 글상자 위치·꾸미기, 덧붙인 글·그림·도형
    const ed = editFor(slide, t);
    let below = '', above = '';
    if (ed) {
      t = ed.t; rect = ed.rect;
      area.bcT = t; // 크기 맞춤(fit)도 이 꾸미기로
      below = editItemsHtml(ed.e.items, t, rect, true);
      above = editItemsHtml(ed.e.items, t, rect, false);
      if (ed.e.hideMain) area.classList.add('bc-hidemain');
    }
    // 슬라이드 자체 배경 (예: 교독문의 원래 배경): 화면 전체에 깔고 그 위에 글자
    const bgVid = slide.bg && !asLyrics && isVideo(slide.bg);
    const bgCam = slide.bg && !asLyrics && String(slide.bg).startsWith('camera:');
    const slideBg = bgCam ? camTag(String(slide.bg).slice(7), 'cover', `position:absolute;left:${-rect.left}px;top:${-rect.top}px;width:${t.width}px;height:${t.height}px;background:#000`, 'bc-slidebg')
      : bgVid ? (opts.videoBgLayer ? '' : videoTag(slide.bg, 'bc-slidebg', `left:${-rect.left}px;top:${-rect.top}px;width:${t.width}px;height:${t.height}px;background:#000`))
      : slide.bg && !asLyrics ? `<div class="bc-slidebg" style="left:${-rect.left}px;top:${-rect.top}px;width:${t.width}px;height:${t.height}px;background:${slide.bg.startsWith('#') ? esc(slide.bg) : `#000 url('${safeUrl(slide.bg)}') center/cover no-repeat`}"></div>` : '';
    const justify = { top: 'flex-start', middle: 'center', bottom: 'flex-end' }[t.valign] || 'center';
    area.style.cssText = `left:${rect.left}px;top:${rect.top}px;width:${rect.width}px;height:${rect.height}px;justify-content:${justify};`;
    const b = t.box;
    const boxCss = b.enabled ? `background:${b.gradient ? b.gradient : hexToRgba(b.color, b.opacity)};border-radius:${b.radius}px;padding:${b.padding}px;` : '';
    const ver = t.versionLabel.show && versionName
      ? `<div class="bc-version" style="font-size:${t.versionLabel.size}px;color:${t.versionLabel.color};text-align:${textAlign(t.align)}">${esc(versionName)}</div>` : '';
    if (kind === 'title') {
      // 제목 카드: 큰 제목 + 부제 (장절 표시 없음)
      area.innerHTML = slideBg + below + `<div class="bc-block" style="${boxCss}text-align:${textAlign(t.align)};${textStyle(t)}">`
        + `<div class="bc-text bc-titlecard" style="font-size:${t.font.size}px"><div class="bc-t1">${esc(slide.ref)}</div>`
        + (slide.subtitle ? `<div class="bc-t2" style="color:${t.reference.color}">${esc(slide.subtitle)}</div>` : '') + '</div></div>' + above;
      return area;
    }
    const footer = slide.footer && !lyricsOnly(t)
      ? `<div class="bc-footer" style="position:absolute;left:${t.width * 0.04 - rect.left}px;right:${rect.left + rect.width - t.width * 0.96}px;bottom:${(rect.top + rect.height) - t.height * 0.965}px;font-family:${t.font.family};font-size:${Math.round(t.height * 0.024)}px;color:${t.font.color};opacity:.78;text-align:${textAlign(t.align === 'right' ? 'right' : 'left')};${t.shadow && t.shadow.enabled ? `text-shadow:0 1px 4px rgba(0,0,0,.9);` : ''}">${esc(slide.footer)}</div>` : '';
    area.innerHTML = slideBg + below + `<div class="bc-block" style="${boxCss}text-align:${textAlign(t.align)};${textStyle(t)}">`
      + refHtml(slide, t, 'top')
      + `<div class="bc-text" style="font-size:${t.font.size}px">${partsHtml(slide, t)}</div>`
      + refHtml(slide, t, 'bottom') + ver + '</div>'
      + fixedRefHtml(slide, t, rect) + above + footer;
    return area;
  }

  function overflows(area) {
    const block = area.querySelector('.bc-block');
    return block.offsetHeight > area.clientHeight + 0.5 || block.scrollWidth > area.clientWidth + 0.5;
  }

  /**
   * 글꼴 크기 맞춤. area 는 문서에 붙어 있어야 한다.
   * autoFit 이면 설정 크기에서 최소 크기까지 줄여 가며 들어가는 가장 큰 크기를 찾는다.
   */
  /** 덧붙인 글상자 중 '넘치면 줄이기'(PPT 에서 꺼낸 글 등): 상자에 들어갈 때까지 글자를 줄인다 (키우지는 않음) */
  function fitItems(root) {
    root.querySelectorAll('.bc-etext[data-fit]').forEach(el => {
      let s = parseFloat(el.style.fontSize) || 0;
      const min = s * 0.35;
      for (let n = 0; n < 40 && s > min && (el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1); n++) {
        s = Math.max(min, s * 0.93);
        el.style.fontSize = s + 'px';
      }
    });
  }

  function fit(area, t, fixedSize) {
    fitItems(area);
    if (area.bcT) { t = area.bcT; fixedSize = 0; } // 슬라이드 편집 꾸미기
    const text = area.querySelector('.bc-text');
    if (!text) return { size: 0, fits: true }; // 이미지·빈 화면
    const set = s => { text.style.fontSize = s + 'px'; };
    if (fixedSize) { set(fixedSize); return { size: fixedSize, fits: !overflows(area) }; }
    set(t.font.size);
    if (!overflows(area)) return { size: t.font.size, fits: true };
    if (!t.font.autoFit) return { size: t.font.size, fits: false };
    let lo = t.font.minSize, hi = t.font.size;
    set(lo);
    if (overflows(area)) return { size: lo, fits: false };
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      set(mid);
      if (overflows(area)) hi = mid; else lo = mid;
    }
    set(lo);
    return { size: lo, fits: true };
  }

  function backgroundCss(t) {
    const bg = t.background;
    if (bg.type === 'transparent') return 'background:transparent;';
    if (bg.type === 'video' || bg.type === 'camera') return `background:${bg.color || '#000'};`;
    if (bg.type === 'gradient' && bg.gradient) return `background:${bg.gradient};`;
    if (bg.type === 'image' && bg.image) {
      return `background:${bg.color || '#000'} url("${safeUrl(bg.image)}") center/${bg.imageFit || 'cover'} no-repeat;`;
    }
    return `background:${bg.color || '#000'};`;
  }


  // ---------- 움직이는 배경 (템플릿 background.motion: aurora · waves · stars · bokeh) ----------
  // 배경(단색·그라데이션·그림) 위에 캔버스로 겹친다. 조작 화면 미리보기(paint.rs motion)는 같은 수식의 t=0 장면을 그린다.
  // 시각은 Date.now() 를 쓰므로 슬라이드가 바뀌어 다시 만들어져도 끊기지 않고, 화면끼리도 거의 같다.
  const MOTIONS = ['aurora', 'waves', 'stars', 'bokeh'];
  function mulberry(seed) { let a = seed >>> 0; return () => { a = (a + 0x6D2B79F5) >>> 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
  function rgba(hex, a) { const n = parseInt(hex.slice(1), 16); return `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},${a})`; }
  function blob(g, x, y, r, hex, a) { const gr = g.createRadialGradient(x, y, 0, x, y, r); gr.addColorStop(0, rgba(hex, a)); gr.addColorStop(1, rgba(hex, 0)); g.fillStyle = gr; g.fillRect(x - r, y - r, r * 2, r * 2); }
  function motionFrame(g, kind, W, H, t) {
    g.clearRect(0, 0, W, H);
    if (kind === 'aurora') {
      const C = [['#22d3a6', 0.25, 0.30], ['#6d5dfc', 0.70, 0.35], ['#1fb6ff', 0.45, 0.75]];
      C.forEach(([hex, cx, cy], i) => blob(g, W * cx + W * 0.18 * Math.sin(t * 0.07 * (i + 1) + i * 2), H * cy + H * 0.12 * Math.cos(t * 0.05 * (i + 1) + i), W * 0.4, hex, 0.45));
    } else if (kind === 'waves') {
      for (let i = 0; i < 3; i++) {
        const base = H * (0.58 + 0.1 * i), A = H * (0.05 - 0.01 * i), L = W * (0.9 - 0.2 * i), ph = t * (0.35 + 0.15 * i) + i * 1.7;
        g.beginPath(); g.moveTo(0, H);
        for (let x = 0; x <= W; x += W / 96) g.lineTo(x, base + A * Math.sin((2 * Math.PI * x) / L + ph));
        g.lineTo(W, H); g.closePath(); g.fillStyle = rgba(['#3b82f6', '#22d3ee', '#1d4ed8'][i], 0.22); g.fill();
      }
    } else if (kind === 'stars') {
      blob(g, W * 0.3, H * 0.4, W * 0.45, '#7c3aed', 0.28); blob(g, W * 0.72, H * 0.62, W * 0.4, '#2563eb', 0.24);
      const rnd = mulberry(7);
      for (let i = 0; i < 220; i++) {
        const x = rnd() * W, y = rnd() * H, r = (0.6 + rnd() * 1.6) * H / 1080, f = 0.4 + rnd() * 1.2, p = rnd() * 6.283;
        g.fillStyle = `rgba(255,255,255,${(0.35 + 0.65 * Math.abs(Math.sin(t * f + p))).toFixed(3)})`;
        g.beginPath(); g.arc((x + t * W * 0.004) % W, y, r, 0, 6.283); g.fill();
      }
    } else if (kind === 'bokeh') {
      const rnd = mulberry(11), C = ['#ffd28a', '#ff9e6b', '#ffe9b8'];
      for (let i = 0; i < 16; i++) {
        const x0 = rnd() * W, y0 = rnd() * H, r = W * (0.03 + rnd() * 0.06), a = 0.18 + rnd() * 0.22, sp = H * (0.01 + rnd() * 0.02), hex = C[i % 3];
        const span = H + r * 2, y = ((((y0 - t * sp + r) % span) + span) % span) - r;
        blob(g, x0 + Math.sin(t * 0.2 + i) * W * 0.01, y, r, hex, a);
      }
    }
  }
  function motionLayer(kind, W, H) {
    const c = document.createElement('canvas');
    c.className = 'bc-motion';
    // 반 크기로 그리고 늘인다 (흐린 그림이라 티가 안 나고 가볍다)
    c.width = Math.max(2, Math.round(W / 2)); c.height = Math.max(2, Math.round(H / 2));
    c.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;pointer-events:none';
    const g = c.getContext('2d');
    let last = 0;
    const tick = (now) => {
      if (!c.isConnected && last) return; // 화면에서 빠지면 멈춘다
      if (now - last > 33) { last = now || 1; motionFrame(g, kind, c.width, c.height, Date.now() / 1000); }
      requestAnimationFrame(tick);
    };
    motionFrame(g, kind, c.width, c.height, Date.now() / 1000);
    requestAnimationFrame(tick);
    return c;
  }

  /** 템플릿 해상도의 무대(stage) 생성: 배경층 + 본문층 */
  function buildStage(t) {
    const stage = document.createElement('div');
    stage.className = 'bc-stage';
    stage.style.width = t.width + 'px';
    stage.style.height = t.height + 'px';
    const bg = document.createElement('div');
    bg.className = 'bc-bg';
    bg.style.cssText = backgroundCss(t);
    if (t.background.type === 'video' && t.background.video) {
      bg.innerHTML = videoTag(t.background.video, 'bc-bgvid', 'position:absolute;inset:0;width:100%;height:100%', t.background.imageFit || 'cover');
    }
    if (t.background.type === 'camera') {
      // 카메라 (웹캠·캡처보드): 같은 화면 안에서는 한 번 연 것을 같이 쓴다
      const v = document.createElement('video');
      v.className = 'bc-cam';
      v.muted = true; v.autoplay = true; v.playsInline = true;
      v.style.cssText = `position:absolute;inset:0;width:100%;height:100%;object-fit:${t.background.imageFit || 'cover'}`;
      bg.appendChild(v);
      attachCamera(v, (t.background.camera || {}).deviceId || '');
    }
    // 움직이는 배경 (단색·그라데이션·그림 위에). 없으면 예전과 같다
    if (MOTIONS.includes(t.background.motion) && ['color', 'gradient', 'image', undefined, ''].includes(t.background.type)) {
      bg.appendChild(motionLayer(t.background.motion, t.width, t.height));
    }
    if ((t.background.type === 'image' || t.background.type === 'video' || t.background.type === 'camera') && t.background.dim > 0) {
      bg.insertAdjacentHTML('beforeend', `<div class="bc-dim" style="background:rgba(0,0,0,${t.background.dim})"></div>`);
    }
    // 로고: 배경층에 함께 둬서 본문이 바뀌어도 그대로 보인다
    const lg = t.logo;
    if (lg && lg.show && lg.image) {
      const m = Number(lg.margin ?? 40);
      const pos = {
        'top-left': `top:${m}px;left:${m}px`, 'top-center': `top:${m}px;left:50%;transform:translateX(-50%)`, 'top-right': `top:${m}px;right:${m}px`,
        'bottom-left': `bottom:${m}px;left:${m}px`, 'bottom-center': `bottom:${m}px;left:50%;transform:translateX(-50%)`, 'bottom-right': `bottom:${m}px;right:${m}px`,
      }[lg.position] || `top:${m}px;right:${m}px`;
      bg.insertAdjacentHTML('beforeend', `<img class="bc-logo" alt="" src="${safeUrl(lg.image)}" style="position:absolute;${pos};height:${Number(lg.size) || 120}px;opacity:${lg.opacity ?? 1}">`);
    }
    stage.appendChild(bg);
    return stage;
  }

  // ---------- 카메라 배경 ----------
  const cams = new Map(); // deviceId → Promise<MediaStream>
  // 카메라 세부 설정 (설정 → cameras): 해상도·프레임은 열 때, 밝기·대비·채도·좌우 반전은 화면에서
  let camPrefs = {};
  const RES = { 720: [1280, 720], 1080: [1920, 1080], 1440: [2560, 1440], 2160: [3840, 2160] };
  const camKey = id => { const p = camPrefs[id] || {}; return JSON.stringify([p.res || 'auto', p.fps || 0, !!p.exact]); };
  const opened = new Map(); // deviceId → 열 때 쓴 설정 키
  function camConstraints(deviceId, strict) {
    const p = camPrefs[deviceId] || {};
    const [w, h] = RES[p.res] || RES[1080];
    const want = (v, exact) => (exact ? { ideal: v, min: v } : { ideal: v });
    const strictOn = strict && p.exact && p.res && p.res !== 'auto';
    return {
      ...(deviceId ? { deviceId: { exact: deviceId } } : {}),
      width: want(w, strictOn), height: want(h, strictOn),
      ...(p.fps ? { frameRate: want(p.fps, strict && p.exact) } : { frameRate: { ideal: 30 } }),
      resizeMode: 'none', // 브라우저가 줄여서 늘리지 않게: 카메라가 실제로 내보내는 화질 그대로
    };
  }
  // ---------- 휴대폰 카메라 (deviceId 'phone:<id>') ----------
  // 워십프리젠터 서버가 연결 정보만 이어 주고, 영상은 휴대폰에서 이 화면으로 같은 내부망 안에서 바로 온다 (WebRTC).
  // 돌려주는 MediaStream 은 그대로 두고, 끊기면 3초마다 다시 잇고 새 영상 트랙만 바꿔 끼운다 (휴대폰이 늦게 켜져도 저절로 나온다).
  const phones = new Map(); // deviceId → { stream, close }
  function phoneStream(deviceId) {
    const phone = deviceId.slice(6);
    const ms = new MediaStream();
    let pc = null;
    let viewer = '';
    let closed = false;
    let timer = null;
    const H = { 'Content-Type': 'application/json', 'X-WorshipCue': '1' };
    const sleep = ms2 => new Promise(r => setTimeout(r, ms2));
    const again = () => { if (!closed && !timer) timer = setTimeout(() => { timer = null; connect(); }, 3000); };
    const bye = () => { if (viewer) fetch('/phonecam/bye', { method: 'POST', headers: H, body: JSON.stringify({ phone, viewer }) }).catch(() => {}); };
    async function connect() {
      if (closed) return;
      if (pc) { try { pc.close(); } catch { /* 무시 */ } bye(); }
      viewer = 'v' + Math.random().toString(36).slice(2, 12);
      const my = pc = new RTCPeerConnection({ iceServers: [] });
      my.addTransceiver('video', { direction: 'recvonly' });
      my.ontrack = e => { for (const t of ms.getVideoTracks()) ms.removeTrack(t); ms.addTrack(e.track); document.querySelectorAll('video[data-cam]').forEach(v => { if (v.dataset.cam === deviceId) { v.srcObject = ms; v.play().catch(() => {}); } }); };
      my.onconnectionstatechange = () => { if (my === pc && ['failed', 'disconnected', 'closed'].includes(my.connectionState)) again(); };
      try {
        await my.setLocalDescription(await my.createOffer());
        await new Promise(res => { if (my.iceGatheringState === 'complete') return res(); my.addEventListener('icegatheringstatechange', () => { if (my.iceGatheringState === 'complete') res(); }); setTimeout(res, 1500); });
        const r = await fetch('/phonecam/offer', { method: 'POST', headers: H, body: JSON.stringify({ phone, viewer, sdp: my.localDescription.sdp }) }).then(x => x.json());
        if (!r.ok) throw new Error(r.error || 'offer');
        for (let i = 0; i < 48 && !closed && my === pc; i++) {
          await sleep(250);
          const a = await fetch('/phonecam/answer?viewer=' + viewer, { cache: 'no-store' }).then(x => x.json());
          if (a.sdp) { await my.setRemoteDescription({ type: 'answer', sdp: a.sdp }); return; }
        }
        throw new Error('timeout');
      } catch { if (my === pc) again(); }
    }
    connect();
    return { stream: ms, close() { closed = true; clearTimeout(timer); bye(); if (pc) try { pc.close(); } catch { /* 무시 */ } for (const t of ms.getTracks()) t.stop(); } };
  }
  function cameraStream(deviceId) {
    if (String(deviceId || '').startsWith('phone:')) {
      if (typeof RTCPeerConnection !== 'function') return Promise.reject(new Error('휴대폰 카메라를 받을 수 없는 화면입니다.'));
      if (!cams.has(deviceId)) {
        const h = phoneStream(deviceId);
        phones.set(deviceId, h);
        cams.set(deviceId, Promise.resolve(h.stream));
        opened.set(deviceId, camKey(deviceId));
      }
      return cams.get(deviceId);
    }
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) return Promise.reject(new Error('카메라를 쓸 수 없는 화면입니다.'));
    if (!cams.has(deviceId)) {
      // '꼭 맞추기' 가 안 되는 카메라면 가까운 화질로 다시
      const p = navigator.mediaDevices.getUserMedia({ video: camConstraints(deviceId, true), audio: false })
        .catch(e => (e && e.name === 'OverconstrainedError' ? navigator.mediaDevices.getUserMedia({ video: camConstraints(deviceId, false), audio: false }) : Promise.reject(e)));
      p.catch(() => cams.delete(deviceId));
      cams.set(deviceId, p);
      opened.set(deviceId, camKey(deviceId));
    }
    return cams.get(deviceId);
  }
  // 쓰는 곳(화면의 video[data-cam])이 없어진 카메라는 4초 뒤 닫는다
  // (디졸브·순서 넘김처럼 잠깐 빠졌다 다시 쓰는 경우는 그대로 이어서)
  const camIdle = new Map(); // deviceId → 처음 안 쓰인 시각
  function closeCamera(id) {
    const p = cams.get(id);
    cams.delete(id);
    opened.delete(id);
    camIdle.delete(id);
    const ph = phones.get(id);
    if (ph) { phones.delete(id); ph.close(); return; }
    if (p) p.then(s => s.getTracks().forEach(t => t.stop())).catch(() => {});
  }
  if (typeof setInterval === 'function' && typeof document !== 'undefined') setInterval(() => {
    for (const id of [...opened.keys()]) {
      const used = [...document.querySelectorAll('video[data-cam]')].some(v => v.dataset.cam === id && v.isConnected && !v.closest('.bc-measure') && !(v.closest('.bc-stage.hide-bg') && v.closest('.bc-bg, .bc-slidebg, .bc-medialayer')));
      if (used) { camIdle.delete(id); continue; }
      if (!camIdle.has(id)) camIdle.set(id, Date.now());
      else if (Date.now() - camIdle.get(id) > 4000) closeCamera(id);
    }
  }, 1000);
  /** 열려 있는 카메라 (시험·상태 확인용) */
  function openCameras() { return [...opened.keys()]; }
  /** 지금 받는 화질과 카메라가 낼 수 있는 최대 */
  async function cameraInfo(deviceId) {
    const s = await cameraStream(deviceId);
    const tr = s.getVideoTracks()[0];
    const st = tr.getSettings ? tr.getSettings() : {};
    const cap = tr.getCapabilities ? tr.getCapabilities() : {};
    return { width: st.width, height: st.height, fps: st.frameRate, maxWidth: cap.width && cap.width.max, maxHeight: cap.height && cap.height.max, maxFps: cap.frameRate && cap.frameRate.max };
  }
  /** 카메라 설정을 받는다 (조작 화면·출력 화면). 해상도·프레임이 바뀐 카메라는 다시 연다 */
  function setCameraPrefs(prefs) {
    camPrefs = prefs && typeof prefs === 'object' ? prefs : {};
    // 밝기·대비·채도·좌우 반전: 화면의 모든 그 카메라 영상에
    let css = '';
    for (const [id, p] of Object.entries(camPrefs)) {
      const f = [p.brightness !== 100 && p.brightness ? `brightness(${p.brightness / 100})` : '', p.contrast !== 100 && p.contrast ? `contrast(${p.contrast / 100})` : '', p.saturation !== 100 && p.saturation != null ? `saturate(${p.saturation / 100})` : ''].filter(Boolean).join(' ');
      if (f || p.mirror) css += `video[data-cam="${CSS.escape(id)}"]{${f ? `filter:${f};` : ''}${p.mirror ? 'transform:scaleX(-1);' : ''}}\n`;
    }
    let st = document.getElementById('bc-cam-style');
    if (!st) { st = document.createElement('style'); st.id = 'bc-cam-style'; document.head.appendChild(st); }
    if (st.textContent !== css) st.textContent = css;
    for (const [id, key] of [...opened]) {
      if (camKey(id) === key || id.startsWith('phone:')) continue; // 휴대폰은 화질을 휴대폰에서 고른다
      const old = cams.get(id);
      // 예전 스트림을 완전히 닫은 뒤에 새 화질로 연다 (열려 있으면 카메라가 예전 화질을 그대로 준다)
      const closed = (old || Promise.resolve(null)).then(s => { if (s) s.getTracks().forEach(t => t.stop()); }).catch(() => {}).then(() => new Promise(r => setTimeout(r, 250)));
      const next = closed.then(() => { cams.delete(id); return cameraStream(id); });
      next.catch(() => {});
      cams.set(id, next); // 그 사이에 찾는 곳도 새 스트림을 기다린다
      opened.set(id, camKey(id));
      document.querySelectorAll('video[data-cam]').forEach(v => { if (v.dataset.cam === id) { v.srcObject = null; next.then(s => { v.srcObject = s; v.play().catch(() => {}); }).catch(() => {}); } });
    }
  }
  function attachCamera(v, deviceId) {
    if (!v.dataset.cam) v.dataset.cam = deviceId || '';
    // 크기 재기용 숨은 무대에는 붙이지 않는다 (화면에 붙은 뒤에 본다)
    setTimeout(() => {
      if (!v.isConnected || v.closest('.bc-measure')) return;
      // 작은 그림(격자·편집기 썸네일, .bc-nocam 안)에는 산 영상 대신 표시만 — 카메라를 붙들고 있지 않게
      if (v.closest('.bc-nocam')) { v.replaceWith(Object.assign(document.createElement('div'), { className: 'bc-cam-off bc-cam-still', textContent: '📷' })); return; }
      cameraStream(deviceId).then(s => { v.srcObject = s; v.play().catch(() => {}); }).catch(() => { v.replaceWith(Object.assign(document.createElement('div'), { className: 'bc-cam-off', textContent: '📷 카메라 없음' })); });
    }, 0);
  }

  /** 배경 미디어 층: 카메라 · 그림 · 영상 (템플릿 배경 바로 위, 글자 아래) */
  function buildMediaLayer(m) {
    const el = document.createElement('div');
    el.className = 'bc-medialayer';
    el.dataset.key = JSON.stringify([m.type, m.deviceId, m.url, m.fit]);
    const st = 'position:absolute;inset:0;width:100%;height:100%';
    el.innerHTML = m.type === 'camera' ? camTag(m.deviceId, m.fit, st)
      : m.type === 'video' ? videoTag(m.url, 'bc-mvid', st, m.fit)
        : `<img alt="" src="${safeUrl(m.url)}" style="${st};object-fit:${m.fit === 'contain' ? 'contain' : 'cover'}">`;
    attachCameras(el);
    return el;
  }

  // ---------- 화면 구성 칸 (로드맵 2단계, docs/roadmap-sources.md) ----------
  // 칸 = 무대(템플릿 크기) 위의 상자. rect [x,y,w,h] · crop [l,t,r,b] 는 비율, radius · border.width 는 무대 px.
  // 상자가 필요 없는 칸(전체 · 자르기 없음 · 같은 템플릿 · 둥글기/테두리 없음)은 예전처럼 무대에 바로 그린다 → 기본 구성과 화소까지 같음.
  const isFull = r => !r || (r[0] === 0 && r[1] === 0 && r[2] === 1 && r[3] === 1);
  function sceneRect(l) {
    const r = Array.isArray(l.rect) && l.rect.length === 4 ? l.rect.map(Number) : null;
    return r && r.every(Number.isFinite) ? r : [0, 0, 1, 1];
  }
  function sceneCrop(l) {
    const c = Array.isArray(l.crop) && l.crop.length === 4 ? l.crop.map(Number) : null;
    return c && c.every(Number.isFinite) && c.some(x => x > 0) ? c : null;
  }
  function sceneNeedsBox(l) {
    return !isFull(sceneRect(l)) || !!sceneCrop(l) || !!(l.template && typeof l.template === 'object') || Number(l.radius) > 0 || Number(l.border && l.border.width) > 0;
  }
  /** 칸 상자 크기에 맞춘 템플릿 (wp-core scenes::box_template 과 같다): 높이 그대로, 폭은 칸 비율 → 글자는 칸 높이에 비례, 넘치면 fit 이 줄임 */
  function sceneTemplate(t, w, h) {
    const th = Number(t.height) || 1080;
    return w > 0 && h > 0 ? { ...t, width: Math.max(1, Math.round(th * w / h)), height: th } : t;
  }
  /** 칸 상자의 스타일 (무대 안 자리 · 투명도 · 둥글기 · 보이기) */
  function sceneBoxCss(l) {
    const css = ['position:absolute'];
    const r = sceneRect(l);
    css.push(isFull(r) ? 'inset:0' : `left:${r[0] * 100}%;top:${r[1] * 100}%;width:${r[2] * 100}%;height:${r[3] * 100}%`);
    if (sceneNeedsBox(l)) css.push('overflow:hidden');
    if (Number(l.radius) > 0) css.push(`border-radius:${Number(l.radius)}px`);
    if (l.opacity != null && Number(l.opacity) < 1) css.push(`opacity:${Math.max(0, Number(l.opacity) || 0)}`);
    if (l.visible === false) css.push('display:none');
    return css.join(';');
  }
  /**
   * 상자가 필요한 칸: 상자(box) 안에 그릴 자리(host)를 만든다. 자르기만큼 키워 상자 밖은 잘리고,
   * host 는 칸 템플릿(l.template 또는 무대 템플릿)을 칸 크기에 맞춘 무대 크기 → scale 로 줄인다.
   * 돌려줌 { host, t } — t 로 buildContent · fit · buildStage 를 부르면 칸 크기에 맞춰 글자를 다시 맞춘다.
   */
  function sceneHost(box, l, stageT) {
    const host = document.createElement('div');
    host.className = 'wp-host';
    box.appendChild(host);
    return { host, t: sceneHostFit(box, host, l, stageT) };
  }
  /** 이미 있는 칸 상자 · 그릴 자리를 새 칸 값(자리 · 자르기 · 테두리)에 맞춘다 — 안의 영상 · 카메라 · 웹 페이지는 그대로 (로드맵 4단계 옮겨 가기). 돌려줌: 칸 템플릿 */
  function sceneHostFit(box, host, l, stageT) {
    const r = sceneRect(l), c = sceneCrop(l) || [0, 0, 0, 0];
    const bw = stageT.width * r[2], bh = stageT.height * r[3];
    const iw = bw / Math.max(0.05, 1 - c[0] - c[2]), ih = bh / Math.max(0.05, 1 - c[1] - c[3]);
    const t = sceneTemplate(l.template && typeof l.template === 'object' ? l.template : stageT, iw, ih);
    const k = ih / t.height;
    host.style.cssText = `position:absolute;left:${-c[0] * iw}px;top:${-c[1] * ih}px;width:${t.width}px;height:${t.height}px;transform:scale(${k});transform-origin:0 0;overflow:hidden`;
    box.querySelectorAll(':scope > .wp-frame').forEach(x => x.remove());
    const bwid = Number(l.border && l.border.width) || 0;
    if (bwid > 0) {
      const f = document.createElement('div');
      f.className = 'wp-frame';
      f.style.cssText = `position:absolute;inset:0;box-sizing:border-box;border:${bwid}px solid ${esc((l.border && l.border.color) || '#ffffff')};border-radius:${Number(l.radius) || 0}px;pointer-events:none;z-index:1`;
      box.appendChild(f);
    }
    return t;
  }

  /** 컨테이너 크기에 맞춰 stage 를 축소/확대 */
  function scaleStage(stage, container, t) {
    const cw = container.clientWidth, ch = container.clientHeight;
    if (!cw || !ch) return 1;
    const s = Math.min(cw / t.width, ch / t.height);
    stage.style.transform = `translate(${(cw - t.width * s) / 2}px, ${(ch - t.height * s) / 2}px) scale(${s})`;
    return s;
  }

  // ---------- 측정 (슬라이드 분할용) ----------
  const measurers = new Map();
  function measurer(t) {
    const key = JSON.stringify(t);
    let m = measurers.get(key);
    if (!m) {
      const host = document.createElement('div');
      host.className = 'bc-measure';
      host.setAttribute('aria-hidden', 'true');
      const stage = buildStage(t);
      host.appendChild(stage);
      document.body.appendChild(host);
      m = { host, stage };
      measurers.set(key, m);
      if (measurers.size > 12) {
        const [k0, m0] = measurers.entries().next().value;
        m0.host.remove(); measurers.delete(k0);
      }
    }
    return m;
  }

  /** slide 가 템플릿 t 에서 size(px) 글꼴로 넘치지 않는가 */
  function fitsAt(slide, t, size, versionName) {
    const m = measurer(t);
    const area = buildContent(slide, t, versionName);
    m.stage.appendChild(area);
    const r = fit(area, t, size);
    area.remove();
    return r.fits;
  }

  // ---------- 오버레이 층 (로고·시계·카운트다운·배너·글자) ----------
  const pad2 = n => String(n).padStart(2, '0');
  function clockText(o, now = new Date()) {
    let h = now.getHours();
    const ap = o.format === '12' ? (h < 12 ? '오전 ' : '오후 ') : '';
    if (o.format === '12') h = h % 12 || 12;
    return ap + pad2(h) + ':' + pad2(now.getMinutes()) + (o.showSeconds ? ':' + pad2(now.getSeconds()) : '');
  }
  /** 카운트다운 남은 시간: target "HH:MM" = 오늘 그 시각까지, 숫자 = 켠 뒤 그 분만큼 */
  function countdownText(o, now = Date.now()) {
    let end = 0;
    const m = /^(\d{1,2}):(\d{2})$/.exec(o.target || '');
    if (m) { const d = new Date(now); d.setHours(+m[1], +m[2], 0, 0); end = d.getTime(); }
    else end = (o.startedAt || now) + (Number(o.target) || 5) * 60000;
    const left = Math.max(0, Math.ceil((end - now) / 1000));
    if (!left && o.doneText) return o.doneText;
    const h = Math.floor(left / 3600), mm = Math.floor(left / 60) % 60, ss = left % 60;
    return (h ? h + ':' + pad2(mm) : pad2(mm)) + ':' + pad2(ss);
  }
  function ovPosCss(o) {
    const m = Number(o.margin) || 0;
    const [v, h] = o.position === 'center' ? ['middle', 'center'] : String(o.position).split('-');
    const css = [];
    const tr = [];
    if (v === 'top') css.push(`top:${m}px`); else if (v === 'bottom') css.push(`bottom:${m}px`); else { css.push('top:50%'); tr.push('translateY(-50%)'); }
    if (o.full) css.push(`left:${m}px`, `right:${m}px`);
    else if (h === 'left') css.push(`left:${m}px`); else if (h === 'right') css.push(`right:${m}px`); else { css.push('left:50%'); tr.push('translateX(-50%)'); }
    if (tr.length) css.push('transform:' + tr.join(' '));
    return css.join(';');
  }
  // 이름 자막 (설교자 · 기도자): 이름 + 직분. 모양 bar(왼쪽 색 띠 + 반투명 바탕) · box(강조색 상자) · plain(글자만)
  function nameTagHtml(o, t, base) {
    const s = o.size || 52;
    const style = o.style || 'bar';
    const accent = o.accent || '#3d7bff';
    const fam = `font-family:${t.font.family};`;
    const nameCss = `${fam}font-size:${s}px;font-weight:800;color:${esc(o.color || '#ffffff')};line-height:1.15;white-space:nowrap`;
    const subCss = `${fam}font-size:${Math.round(s * 0.55)}px;font-weight:600;line-height:1.2;margin-top:${Math.round(s * 0.12)}px;white-space:nowrap;`;
    let box;
    if (style === 'box') box = `background:${esc(accent)};padding:${Math.round(s * 0.3)}px ${Math.round(s * 0.55)}px;border-radius:${Math.round(s * 0.22)}px;box-shadow:0 6px 24px rgba(0,0,0,.35);`;
    else if (style === 'plain') box = 'text-shadow:0 2px 10px rgba(0,0,0,.9);';
    else box = `background:${esc(o.bg || 'rgba(10,14,22,0.78)')};border-left:${Math.max(4, Math.round(s * 0.16))}px solid ${esc(accent)};padding:${Math.round(s * 0.28)}px ${Math.round(s * 0.6)}px ${Math.round(s * 0.3)}px ${Math.round(s * 0.45)}px;border-radius:${Math.round(s * 0.08)}px;`;
    const subColor = style === 'box' ? 'rgba(255,255,255,.88)' : style === 'plain' ? '#e6e9ef' : '#c9d1e0';
    const sub = o.sub ? `<div style="${subCss}color:${subColor}">${esc(o.sub)}</div>` : '';
    return `<div class="bc-ov bc-name" data-name-style="${esc(style)}" style="${base}${box}"><div style="${nameCss}">${esc(o.text || '')}</div>${sub}</div>`;
  }
  function buildOverlays(list, t) {
    const layer = document.createElement('div');
    layer.className = 'bc-ovl';
    for (const o of list || []) {
      const box = o.bg ? `background:${esc(o.bg)};padding:${Math.round(o.size * 0.35)}px ${Math.round(o.size * 0.6)}px;border-radius:${Math.round(o.size * 0.25)}px;` : '';
      const font = `font-family:${t.font.family};font-size:${o.size}px;color:${esc(o.color)};font-weight:700;${o.bg ? '' : 'text-shadow:0 2px 8px rgba(0,0,0,.85);'}`;
      const base = `position:absolute;${ovPosCss(o)};opacity:${o.opacity ?? 1};`;
      let html;
      if (o.type === 'logo') html = o.image ? `<img class="bc-ov" alt="" src="${safeUrl(o.image)}" style="${base}height:${o.size}px">` : '';
      else if (o.type === 'clock') html = `<div class="bc-ov" data-ov="clock" data-o='${esc(JSON.stringify({ format: o.format, showSeconds: o.showSeconds }))}' style="${base}${font}${box}white-space:nowrap">${esc(clockText(o))}</div>`;
      else if (o.type === 'name') html = nameTagHtml(o, t, base);
      else if (o.type === 'countdown') html = `<div class="bc-ov" data-ov="countdown" data-o='${esc(JSON.stringify({ target: o.target, startedAt: o.startedAt, doneText: o.doneText }))}' style="${base}${font}${box}white-space:nowrap">${esc(countdownText(o))}</div>`;
      else html = `<div class="bc-ov" style="${base}${font}${box}${o.full ? 'text-align:center;' : 'max-width:90%;'}white-space:pre-line;line-height:1.35">${esc(o.text)}</div>`;
      layer.insertAdjacentHTML('beforeend', html);
    }
    startTicking();
    return layer;
  }
  let ticking = null;
  function startTicking() {
    if (ticking) return;
    ticking = setInterval(() => {
      for (const el of document.querySelectorAll('.bc-ov[data-ov]')) {
        let o = {};
        try { o = JSON.parse(el.dataset.o || '{}'); } catch { /* 무시 */ }
        const txt = el.dataset.ov === 'clock' ? clockText(o) : countdownText(o);
        if (el.textContent !== txt) el.textContent = txt;
      }
    }, 250);
  }

  /**
   * 영상 재생 상태 맞추기: st = { playing, offset, at, now } (코어 기준 시각)
   * 소리는 sound=true 인 곳(예배당 전체화면 창)에서만
   */
  function syncVideo(v, st, { sound = false, volume = 1, loop = false } = {}) {
    if (!v || !st) return;
    v.loop = loop;
    v.muted = !sound;
    v.volume = Math.max(0, Math.min(1, volume));
    const skew = Date.now() - (st.now || Date.now()); // 코어와 이 화면의 시계 차이
    const target = st.offset + (st.playing ? (Date.now() - skew - st.at) / 1000 : 0);
    const dur = v.duration || 0;
    const want = dur && !loop ? Math.min(target, Math.max(0, dur - 0.05)) : dur && loop ? target % dur : target;
    if (Math.abs((v.currentTime || 0) - want) > 0.5 && (v.readyState >= 1)) { try { v.currentTime = want; } catch { /* 아직 불러오는 중 */ } }
    if (st.playing && v.paused && !(dur && !loop && target >= dur)) v.play().catch(() => { v.muted = true; v.play().catch(() => {}); });
    if (!st.playing && !v.paused) v.pause();
  }

  /** '로고 화면': 검은 바탕 가운데 큰 로고 (모든 것 위에) */
  function buildLogoScreen(image) {
    const el = document.createElement('div');
    el.className = 'bc-logoscreen';
    el.innerHTML = `<img alt="" src="${safeUrl(image)}">`;
    return el;
  }

  /** 미리보기/모니터용: 컨테이너에 슬라이드를 즉시 그린다 */
  function renderInto(container, slide, t, opts = {}) {
    const prev = [...container.children].filter(n => !n.classList.contains('bc-keep')); // 그리기 받는 층 등은 그대로
    const stage = buildStage(t);
    if (opts.checker && t.background.type === 'transparent') stage.classList.add('bc-checker');
    if (opts.hidden && t.clearHidesBackground) stage.firstChild.style.opacity = '0';
    container.appendChild(stage);
    let result = { size: 0, fits: true };
    if (slide) {
      const area = buildContent(slide, t, opts.versionName);
      if (opts.hidden) area.style.opacity = '0';
      stage.appendChild(area);
      result = fit(area, t);
    }
    if (opts.overlays && opts.overlays.length) stage.appendChild(buildOverlays(opts.overlays, t));
    if (opts.layers && opts.layers.media) stage.insertBefore(buildMediaLayer(opts.layers.media), stage.children[1] || null);
    if (opts.layers && opts.layers.hideBg) { stage.classList.add('hide-bg'); stage.firstChild.style.opacity = '0'; stage.querySelectorAll('.bc-slidebg, .bc-medialayer').forEach(x => { x.style.opacity = '0'; }); }
    if (opts.layers && opts.layers.logo) stage.appendChild(buildLogoScreen(opts.layers.logoImage));
    scaleStage(stage, container, t);
    // 이전 화면은 새 화면의 그림이 준비될 때까지 뒤에 둔다
    const imgs = [...stage.querySelectorAll('img')].filter(i => !i.complete);
    if (!imgs.length) prev.forEach(n => n.remove());
    else {
      stage.style.visibility = 'hidden';
      const swap = () => { stage.style.visibility = ''; prev.forEach(n => n.remove()); };
      Promise.race([Promise.all(imgs.map(i => (i.decode ? i.decode() : Promise.resolve()).catch(() => {}))), new Promise(r => setTimeout(r, 1000))]).then(swap);
    }
    return { stage, ...result };
  }

  /** 그리기·강조 층 (stage 맨 위). d = { strokes: [{pts:[[x,y]], color, width, alpha}], spot: {x,y,r} } */
  function paintDraw(stage, d, t) {
    if (!stage) return;
    let svg = stage.querySelector(':scope > .bc-draw');
    const has = d && ((d.strokes && d.strokes.length) || d.spot);
    if (!has) { if (svg) svg.remove(); return; }
    const W = t.width, H = t.height;
    if (!svg) {
      svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      svg.setAttribute('class', 'bc-draw');
      stage.appendChild(svg);
    }
    svg.setAttribute('viewBox', `0 0 ${W} ${H}`);
    svg.style.cssText = `position:absolute;left:0;top:0;width:${W}px;height:${H}px;pointer-events:none;z-index:50`;
    const sp = d.spot;
    const spot = sp ? `<defs><mask id="bcSpot"><rect width="${W}" height="${H}" fill="#fff"/><circle cx="${sp.x * W}" cy="${sp.y * H}" r="${sp.r * H}" fill="#000"/></mask></defs><rect width="${W}" height="${H}" fill="rgba(0,0,0,.66)" mask="url(#bcSpot)"/>` : '';
    const lines = (d.strokes || []).filter(s => s.pts && s.pts.length).map(s => {
      const pts = s.pts.map(p => `${(p[0] * W).toFixed(1)},${(p[1] * H).toFixed(1)}`);
      const w = s.width * H;
      return s.pts.length === 1
        ? `<circle cx="${s.pts[0][0] * W}" cy="${s.pts[0][1] * H}" r="${w / 2}" fill="${esc(s.color)}" fill-opacity="${s.alpha}"/>`
        : `<polyline points="${pts.join(' ')}" fill="none" stroke="${esc(s.color)}" stroke-opacity="${s.alpha}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
    }).join('');
    svg.innerHTML = spot + lines;
  }

  // 바깥에서 부르는 그리기 함수는 값 거르기를 거친다 (안에서 서로 부를 때는 이미 거른 값)
  const clean = f => function (...a) { return f.apply(this, a.map(x => scrub(x))); };
  global.BCRender = {
    sceneNeedsBox, sceneTemplate: clean(sceneTemplate), sceneHostFit: clean(sceneHostFit), sceneRect, sceneBoxCss: clean(sceneBoxCss), sceneHost: clean(sceneHost), MOTIONS, motionFrame,
    buildMediaLayer: clean(buildMediaLayer), attachCameras, cameraStream, cameraInfo, setCameraPrefs, openCameras, closeCamera, paintDraw: clean(paintDraw), editFor: clean(editFor), esc,
    buildLogoScreen: clean(buildLogoScreen), syncVideo, safeUrl, isVideo, lyricsOnly, buildOverlays: clean(buildOverlays), clockText, countdownText, buildContent: clean(buildContent),
    buildStage: clean(buildStage), scaleStage, fit: clean(fit), fitsAt: clean(fitsAt), renderInto: clean(renderInto), backgroundCss: clean(backgroundCss), contentRect, scrub,
  };
})(window);
