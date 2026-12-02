-- P2.6: Stripe subscription metadata and idempotent webhook event tracking.
--
-- Table names stay unqualified: on ubuntu-vm they live in the `app` schema through
-- the roles' `search_path`. Never edit applied migrations (0001-0004).

ALTER TABLE subscriptions
    ADD COLUMN IF NOT EXISTS stripe_price_id      text,
    ADD COLUMN IF NOT EXISTS cancel_at_period_end boolean NOT NULL DEFAULT false;

CREATE TABLE stripe_webhook_events (
    event_id    text        PRIMARY KEY,
    event_type  text        NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now()
);
