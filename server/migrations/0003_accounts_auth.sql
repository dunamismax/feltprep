-- P1.4: user accounts, OAuth identities, hashed sessions, email login tokens, and subscriptions.
--
-- Table names stay unqualified: on ubuntu-vm they live in the `app` schema through
-- the roles' `search_path`. Never edit this file once applied; add a new migration.
--
-- Session tokens and email login OTP / magic-link tokens are stored strictly as
-- 32-byte SHA-256 digests — never plaintext.

CREATE TABLE users (
    id            uuid        PRIMARY KEY,
    email         text        NOT NULL CHECK (email = lower(email) AND length(email) > 0),
    display_name  text        NOT NULL DEFAULT '',
    role          text        NOT NULL DEFAULT 'member' CHECK (role IN ('member', 'owner')),
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX users_email_idx ON users (email);

CREATE TABLE oauth_identities (
    provider          text        NOT NULL CHECK (provider IN ('google', 'github')),
    provider_subject  text        NOT NULL,
    user_id           uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    email             text        NOT NULL CHECK (email = lower(email)),
    created_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, provider_subject)
);

CREATE INDEX oauth_identities_user_idx ON oauth_identities (user_id);

CREATE TABLE sessions (
    id          uuid        PRIMARY KEY,
    user_id     uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash  bytea       NOT NULL CHECK (octet_length(token_hash) = 32),
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL,
    revoked_at  timestamptz
);

CREATE UNIQUE INDEX sessions_token_hash_idx ON sessions (token_hash);
CREATE INDEX sessions_user_active_idx ON sessions (user_id, expires_at DESC) WHERE revoked_at IS NULL;

CREATE TABLE email_login_tokens (
    id           uuid        PRIMARY KEY,
    email        text        NOT NULL CHECK (email = lower(email)),
    otp_hash     bytea       NOT NULL CHECK (octet_length(otp_hash) = 32),
    magic_hash   bytea       NOT NULL CHECK (octet_length(magic_hash) = 32),
    attempts     integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    consumed_at  timestamptz
);

CREATE INDEX email_login_tokens_email_active_idx
    ON email_login_tokens (email, created_at DESC)
    WHERE consumed_at IS NULL;
CREATE UNIQUE INDEX email_login_tokens_magic_hash_idx ON email_login_tokens (magic_hash);

CREATE TABLE subscriptions (
    user_id                 uuid        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    stripe_customer_id      text,
    stripe_subscription_id  text,
    status                  text        NOT NULL DEFAULT 'none'
                                        CHECK (status IN ('none', 'trialing', 'active', 'past_due', 'canceled')),
    current_period_end      timestamptz,
    updated_at              timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX subscriptions_stripe_customer_idx
    ON subscriptions (stripe_customer_id)
    WHERE stripe_customer_id IS NOT NULL;
CREATE UNIQUE INDEX subscriptions_stripe_sub_idx
    ON subscriptions (stripe_subscription_id)
    WHERE stripe_subscription_id IS NOT NULL;

ALTER TABLE solve_jobs
    ADD CONSTRAINT solve_jobs_user_id_fkey
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE SET NULL;

ALTER TABLE solutions
    ADD CONSTRAINT solutions_user_id_fkey
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
