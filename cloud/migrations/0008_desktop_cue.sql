-- 웹 계정으로 설치판 로그인 · 교회별 중계 큐 (docs/web/desktop-login.md).
-- PC 열쇠는 계정 단위(사관님 결정 Q1): 한 번 로그인하면 그 계정이 속한 교회를 다시 로그인하지 않고 고른다.
-- 그래서 desktop_keys 는 교회 열쇠(church_id)가 아니라 계정(subject)에 붙는다. 교회마다의 사용 · 끊기는 desktop_key_churches (첫 열쇠 church_id).
-- 비밀값 원문은 두지 않는다: 열쇠는 HMAC 만, 루프백 교환 코드 · 마무리 코드(K7M-492)는 저장하지 않고 요청 id · 승인 시각에서 HMAC 으로 다시 계산한다.

-- 설치판이 연 로그인 요청 (5분). 설치판이 만든 PKCE challenge 와 루프백 포트를 서버가 기억한다
--  → 브라우저가 고칠 수 있는 값(주소)으로 어디로 보낼지 정하지 않는다 (열린 리디렉션 막기)
CREATE TABLE desktop_requests (
  id TEXT PRIMARY KEY,               -- 무작위 32자 (승인 화면 주소에 들어감)
  code TEXT NOT NULL,                -- 설치판 · 승인 화면에 같이 보이는 확인 숫자 6자리 (비밀 아님)
  challenge TEXT NOT NULL,           -- base64url(SHA-256(verifier)) — 열쇠를 받을 때 verifier 가 맞아야 한다
  port INTEGER NOT NULL,             -- 127.0.0.1 루프백 포트 (1024~65535)
  name TEXT NOT NULL DEFAULT '',     -- PC 이름 (설치판이 보낸 컴퓨터 이름 → 승인할 때 고칠 수 있음)
  app TEXT NOT NULL DEFAULT '',      -- 'WorshipPresenter 2.3.0'
  os TEXT NOT NULL DEFAULT '',       -- 'Windows' · 'macOS'
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  subject TEXT,                      -- 승인한 계정 (members.subject)
  scope_church TEXT,                 -- 비밀번호 계정(pw:)은 교회마다 다른 사람일 수 있어 승인한 교회로 묶는다
  approved_at INTEGER,
  approved_church TEXT,              -- 승인한 브라우저가 로그인해 있던 교회 (기본 교회)
  tries INTEGER NOT NULL DEFAULT 0,  -- 틀린 교환 · 마무리 코드 횟수 (5번이면 끝)
  done_at INTEGER,                   -- 열쇠를 넘긴 때 (한 번만)
  key_id TEXT,
  canceled_at INTEGER
);
CREATE INDEX desktop_requests_by_exp ON desktop_requests (expires_at);

-- PC 전용 열쇠. 설치판은 'wpd1_<id>_<비밀>' 을 Windows 자격 증명 관리자(맥 키체인)에만 둔다
CREATE TABLE desktop_keys (
  id TEXT PRIMARY KEY,
  subject TEXT NOT NULL,             -- 계정 (google:… · access:… · pw:…)
  scope_church TEXT,                 -- NULL = 계정의 모든 교회 · 값 = 그 교회만 (비밀번호 계정)
  label TEXT NOT NULL DEFAULT '',    -- PC 이름
  who TEXT NOT NULL DEFAULT '',      -- 승인한 사람 이름 · 이메일 (주인 화면 표시)
  app TEXT NOT NULL DEFAULT '',
  os TEXT NOT NULL DEFAULT '',
  secret_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  expires_at INTEGER NOT NULL,       -- 마지막으로 쓴 뒤 180일 (쓰면 하루에 한 번 늘림)
  revoked_at INTEGER,
  revoked_by TEXT
);
CREATE INDEX desktop_keys_by_subject ON desktop_keys (subject);

-- 교회마다: 그 PC 가 이 교회에 붙은 기록 · 주인이 '끊기' 한 것 (끊으면 이 교회에만 못 붙고, 계정의 다른 교회는 그대로)
CREATE TABLE desktop_key_churches (
  church_id TEXT NOT NULL,
  key_id TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  uses TEXT NOT NULL DEFAULT '',     -- 쓴 기능 'send,sync,cue' (주인 화면 '사용 기능')
  revoked_at INTEGER,
  revoked_by TEXT,
  PRIMARY KEY (church_id, key_id)
);
