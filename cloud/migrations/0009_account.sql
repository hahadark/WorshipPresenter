ALTER TABLE members ADD COLUMN account_id TEXT;
ALTER TABLE members ADD COLUMN account_username TEXT;
CREATE UNIQUE INDEX members_account_id ON members (account_id, church_id) WHERE account_id IS NOT NULL;
