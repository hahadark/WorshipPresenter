// 통합 계정이 이 서비스에서 막힌 경우: 까닭을 보이고 단추는 로그아웃
(() => {
  let cfg = {};
  try { cfg = JSON.parse(document.getElementById('wp-cfg').textContent) || {}; } catch (e) { return; }
  if (!cfg.reason) return;
  document.querySelector('h1').textContent = '들어올 수 없는 계정입니다';
  document.querySelector('main p').textContent = cfg.reason;
  document.getElementById('out').textContent = '로그아웃';
})();
document.getElementById('out').addEventListener('click', async () => {
  if (window.wpOffline && !(await window.wpOffline.beforeLogout())) return; // 6단계: 못 올린 고친 것 확인 · 보관 지우기
  await fetch('/auth/logout', { method: 'POST', headers: { 'x-worshipcue': '1' } }).catch(() => {});
  window.wpLeave(location.pathname + location.search);
});
