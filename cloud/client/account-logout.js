// 나가기: 계정(인공랩 통합 아이디)으로 들어온 화면은 계정 서비스 /logout 에 POST 폼, 아니면 이 사이트의 로그인 화면으로.
// 부르기 전에 /auth/logout (이 사이트의 기기 쿠키 지우기)을 먼저 한다.
window.wpLeave = function (next) {
  'use strict';
  let cfg = {};
  try { cfg = JSON.parse(document.getElementById('wp-cfg').textContent) || {}; } catch (e) { /* 설정 없음 */ }
  if (cfg.logoutOrigin) {
    const f = document.createElement('form');
    f.method = 'post';
    f.action = cfg.logoutOrigin + '/logout';
    const i = document.createElement('input');
    i.type = 'hidden'; i.name = 'return'; i.value = cfg.logoutReturn || location.origin + '/';
    f.appendChild(i);
    document.body.appendChild(f);
    f.submit();
    return;
  }
  // 계정 모드에서 기기 열쇠로 들어온 브라우저는 열쇠 칸이 있는 로그인 화면으로
  const q = new URLSearchParams();
  if (cfg.accountMode) q.set('device', '1');
  if (next) q.set('next', next);
  location.replace('/login' + (String(q) ? '?' + q : ''));
};
