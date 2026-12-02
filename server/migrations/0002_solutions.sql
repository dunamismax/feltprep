-- P1.3: the saved solution library and checkpoint retention metadata.
--
-- Table names stay unqualified: on ubuntu-vm they live in the `app` schema through
-- the roles' `search_path`. Never edit this file once applied; add a new migration.
--
-- `user_id` is nullable for self-hosted solves and bundled `is_featured = true`
-- examples. The foreign key to `users` arrives with the accounts migration (P1.4).

CREATE TABLE solutions (
    id                      uuid             PRIMARY KEY,
    user_id                 uuid,
    slug                    text,
    title                   text             NOT NULL,
    notes                   text             NOT NULL DEFAULT '',
    tags                    text[]           NOT NULL DEFAULT '{}',
    street                  text             NOT NULL CHECK (street IN ('flop', 'turn', 'river')),
    board                   text             NOT NULL,
    pot                     double precision NOT NULL CHECK (pot > 0),
    effective_stack         double precision NOT NULL CHECK (effective_stack >= 0),
    payoff_unit             text             NOT NULL CHECK (payoff_unit IN ('chips', 'cste')),
    iterations              bigint           NOT NULL CHECK (iterations >= 0),
    exploitability_chips    real             NOT NULL DEFAULT 0,
    exploitability_pct      real             NOT NULL,
    root_ev_oop             real             NOT NULL DEFAULT 0,
    root_ev_ip              real             NOT NULL DEFAULT 0,
    node_count              integer          NOT NULL DEFAULT 0 CHECK (node_count >= 0),
    has_locks               boolean          NOT NULL DEFAULT false,
    storage_mode            text             NOT NULL CHECK (storage_mode IN ('f32', 'i16')),
    file_bytes              bigint           NOT NULL CHECK (file_bytes >= 0),
    checkpoint_bytes        bigint           NOT NULL DEFAULT 0 CHECK (checkpoint_bytes >= 0),
    checkpoint_accessed_at  timestamptz,
    parent_solution_id      uuid,
    is_featured             boolean          NOT NULL DEFAULT false,
    created_at              timestamptz      NOT NULL DEFAULT now(),
    updated_at              timestamptz      NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX solutions_slug_idx ON solutions (slug) WHERE slug IS NOT NULL;
CREATE INDEX solutions_user_created_idx ON solutions (user_id, created_at DESC) WHERE NOT is_featured;
CREATE INDEX solutions_featured_idx ON solutions (created_at ASC) WHERE is_featured;
CREATE INDEX solutions_street_idx ON solutions (street);
CREATE INDEX solutions_tags_gin_idx ON solutions USING gin (tags);
CREATE INDEX solutions_checkpoints_lru_idx ON solutions (checkpoint_accessed_at ASC) WHERE checkpoint_bytes > 0;
