-- Remove passwordless email OTP/magic-link login storage and restrict OAuth strictly to Google (D-14, Q-7, Q-8).
--
-- Never edit applied migrations (0001-0003); this forward migration drops the unused
-- email_login_tokens table and tightens oauth_identities.provider to 'google' only.

DROP TABLE IF EXISTS email_login_tokens;

ALTER TABLE oauth_identities
    DROP CONSTRAINT IF EXISTS oauth_identities_provider_check;

ALTER TABLE oauth_identities
    ADD CONSTRAINT oauth_identities_provider_check CHECK (provider = 'google');
