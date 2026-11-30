// 주인 화면 '로그인된 설치판 PC' 길 (protocol.mjs route() 가 부름 — 다른 것을 들이지 않는다)
export function desktopRoute(method, path) {
  if (path === '/api/v1/desktops' && (method === 'GET' || method === 'HEAD')) return { kind: 'desktops', cap: 'manage', op: 'list' };
  if (/^\/api\/v1\/desktops\/[A-Za-z0-9]{10}$/.test(path)) {
    if (method === 'DELETE') return { kind: 'desktops', cap: 'manage', op: 'revoke' };
    if (method === 'PATCH') return { kind: 'desktops', cap: 'manage', op: 'rename' };
  }
  return null;
}
