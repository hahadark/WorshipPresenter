// 웹판 안내 (2026-11-29 사관님 "사용법을 잘 안내해. 설치판은 뭐 하라는 거야?") — 주인 화면이 쓰는 글 조각.
// 브라우저(window.WPGuide)와 node 시험(module.exports)이 같이 쓴다. 바깥 글은 모두 esc 를 거친다.
(function (g) {
  'use strict';
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const day = ms => (ms ? new Date(ms).toLocaleString('ko-KR', { dateStyle: 'short', timeStyle: 'short' }) : '—');

  /**
   * 주인 화면 '송출 상태' 구획. j = GET /api/v1/room 답 ({online, source:'desktop'|'web'|null, app, since, viewers, deskSeen})
   * - 지금 누가 클라우드로 송출하는지 (웹 조작 화면 · 교회 PC 의 설치판)
   * - 설치판이 이 교회에 한 번도 붙은 적이 없으면(deskSeen 0) 설치판 이야기는 접어 둔다 — 지금 교회 PC 의 설치판(2.2.0)에는 클라우드 연결이 없다
   */
  function roomHtml(j) {
    const v = (j && j.viewers) || [];
    const by = {};
    for (const x of v) by[x.client] = (by[x.client] || 0) + 1;
    let head;
    if (j && j.online && j.source === 'web') head = `<div><span class="dot on"></span>웹 조작 화면이 송출 중 <span class="muted">(${esc(day(j.since))} 부터)</span></div>`;
    else if (j && j.online) head = `<div><span class="dot on"></span>교회 PC 의 설치판이 클라우드로 송출 중 <span class="muted">(${esc(j.app)} · ${esc(day(j.since))} 부터)</span></div>`;
    else head = '<div><span class="dot"></span>지금 송출 중인 조작 화면이 없습니다. 위의 <b>조작 화면 열기</b>로 시작하세요.</div>';
    const screens = `<div class="muted" style="margin-top:6px">붙어 있는 화면 ${v.length}개${v.length ? ' — ' + Object.entries(by).map(([k, n]) => `${esc(NAME[k] || k)} ${n}`).join(' · ') : ''}</div>`;
    let desk;
    if (j && j.deskSeen) {
      desk = j.online && j.source === 'desktop' ? ''
        : `<p class="muted" style="margin-top:8px">교회 PC 의 설치판이 이 교회에 클라우드로 붙은 적이 있습니다 (마지막 ${esc(day(j.deskSeen))}). 다시 붙이려면 설치판 → 연결 → 클라우드 연결.</p>`;
    } else {
      desk = '<details class="desk" id="desk-note" style="margin-top:8px"><summary class="muted">교회 PC 의 설치판과 맞추고 싶을 때만 (지금 설치판 2.2.0 에는 아직 없음)</summary>'
        + '<p class="muted">지금 교회 PC 의 설치판은 웹과 따로 돕니다. 둘 중 편한 것을 쓰시면 됩니다. 나중에 클라우드 연결이 들어간 설치판이 나오면, 설치판에서 \'클라우드 연결\'을 켜면 큐시트가 웹과 저절로 맞춰지고, 설치판이 송출하는 동안 웹 조작 화면은 보기 전용이 됩니다(필요하면 \'넘겨받기\'). 그때 아래 \'기기 열쇠 → 설치판 연결\' 열쇠를 씁니다.</p></details>';
    }
    return head + screens + desk;
  }
  const NAME = { main: '예배당', overlay: 'OBS 자막', stage: '무대', remote: '리모컨' };

  /** 처음 들어온 사람에게 한 번 보이는 짧은 안내 (닫으면 이 브라우저에서는 다시 안 뜸 — 도움말에서 다시 볼 수 있음) */
  const OWNER_TIPS = [
    ['조작 화면', '아래 <b>조작 화면 열기</b> → 큐시트를 만들고 고치면 클라우드에 바로 저장됩니다. 처음 열 때 성경을 받느라 30초~1분.'],
    ['예배 송출', '조작 화면 <b>연결 → 예배당 화면</b>에서 모니터를 고르고 <b>예배당 화면 켜기</b> → 그 모니터에 전체 화면 (사이트 설정 「자동 전체 화면」 허용이면 한 번, 아니면 [전체 화면] 한 번 더). 다른 PC · TV 는 <b>기기 열쇠 → 출력 화면 · OBS</b>.'],
    ['휴대폰 리모컨', '<b>기기 열쇠 → 휴대폰 리모컨</b> (PIN 8자리). 조작 화면이 어딘가에 켜져 있어야 움직입니다.'],
    ['교회 PC 의 설치판', '지금 설치판(2.2.0)은 웹과 따로 돕니다. 둘 중 편한 것을 쓰세요.'],
  ];
  function tipsHtml() {
    return '<div class="guide" id="guide"><div class="row" style="justify-content:space-between"><b>처음 오셨나요? — 웹에서 쓰는 법</b><button type="button" id="guide-close">닫기</button></div><ul>'
      + OWNER_TIPS.map(([h, t]) => `<li><b>${esc(h)}</b> — ${t}</li>`).join('')
      + '</ul><a href="/help" target="_blank" rel="noopener">도움말 자세히 보기 →</a></div>';
  }
  const KEY = 'wpGuide:owner:v1';
  function seen(store) { try { return store.getItem(KEY) === '1'; } catch (_) { return false; } }
  function markSeen(store) { try { store.setItem(KEY, '1'); } catch (_) { /* 저장 안 됨 — 다음에 또 보임 */ } }

  const api = { roomHtml, tipsHtml, seen, markSeen, KEY, esc };
  g.WPGuide = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof window !== 'undefined' ? window : globalThis);
