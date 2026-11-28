-- 점검 2026-11-28 고침 (docs/web/review-2026-11-28.md)
-- 8번: 휴대폰 카메라 링크를 서버에 적어 두고 주인이 끊을 수 있게 (예전에는 서명만 — 24시간 되돌릴 수 없었다)
CREATE TABLE phone_links (
  church_id TEXT NOT NULL,
  id TEXT NOT NULL,            -- 링크 안의 무작위 값(n)
  label TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  revoked_at INTEGER,
  PRIMARY KEY (church_id, id)
);
CREATE INDEX phone_links_by_church ON phone_links (church_id, created_at);
