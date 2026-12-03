-- P4.1: aggregate flop reports and per-flop summary persistence.
--
-- Table names stay unqualified: on ubuntu-vm they live in the `app` schema through
-- the roles' `search_path`. Never edit this file once applied; add a new migration.
--
-- `user_id` is nullable for `FELTPREP_MODE=selfhost` reports without user accounts.

CREATE TABLE reports (
    id                      uuid             PRIMARY KEY,
    user_id                 uuid             REFERENCES users (id) ON DELETE CASCADE,
    title                   text             NOT NULL,
    notes                   text             NOT NULL DEFAULT '',
    status                  text             NOT NULL
                                             CHECK (status IN ('queued', 'running', 'paused', 'completed', 'cancelled', 'failed')),
    subset_id               text             NOT NULL
                                             CHECK (subset_id IN ('25', '47', '95', '184', '1755', 'custom')),
    storage_mode            text             NOT NULL CHECK (storage_mode IN ('f32', 'i16')),
    payoff_unit             text             NOT NULL CHECK (payoff_unit IN ('chips', 'cste')),
    save_solutions          boolean          NOT NULL DEFAULT false,
    config                  jsonb            NOT NULL,
    lines                   text[]           NOT NULL DEFAULT '{}',
    total_flops             integer          NOT NULL CHECK (total_flops > 0),
    completed_flops         integer          NOT NULL DEFAULT 0 CHECK (completed_flops >= 0),
    failed_flops            integer          NOT NULL DEFAULT 0 CHECK (failed_flops >= 0),
    estimated_flop_bytes    bigint           NOT NULL CHECK (estimated_flop_bytes >= 0),
    estimated_total_secs    double precision NOT NULL DEFAULT 0 CHECK (estimated_total_secs >= 0),
    elapsed_ms              bigint           NOT NULL DEFAULT 0 CHECK (elapsed_ms >= 0),
    error                   text,
    created_at              timestamptz      NOT NULL DEFAULT now(),
    started_at              timestamptz,
    paused_at               timestamptz,
    finished_at             timestamptz,
    updated_at              timestamptz      NOT NULL DEFAULT now()
);

CREATE INDEX reports_user_created_idx ON reports (user_id, created_at DESC);
CREATE INDEX reports_active_idx ON reports (status) WHERE status IN ('queued', 'running', 'paused');

CREATE TABLE report_flops (
    report_id               uuid             NOT NULL REFERENCES reports (id) ON DELETE CASCADE,
    flop_index              integer          NOT NULL CHECK (flop_index >= 0),
    board                   text             NOT NULL,
    weight                  double precision NOT NULL CHECK (weight > 0),
    high_card               text             NOT NULL,
    suit_texture            text             NOT NULL CHECK (suit_texture IN ('monotone', 'two_tone', 'rainbow')),
    pairing                 text             NOT NULL CHECK (pairing IN ('unpaired', 'paired', 'trips')),
    connectedness           text             NOT NULL CHECK (connectedness IN ('connected', 'disconnected')),
    status                  text             NOT NULL
                                             CHECK (status IN ('pending', 'running', 'completed', 'failed')),
    iterations              bigint           NOT NULL DEFAULT 0 CHECK (iterations >= 0),
    exploitability_chips    real,
    exploitability_pct      real,
    wall_seconds            double precision,
    solution_id             uuid             REFERENCES solutions (id) ON DELETE SET NULL,
    metrics                 jsonb,
    error                   text,
    started_at              timestamptz,
    finished_at             timestamptz,
    PRIMARY KEY (report_id, flop_index)
);

CREATE INDEX report_flops_status_idx ON report_flops (report_id, status, flop_index);
CREATE INDEX report_flops_solution_idx ON report_flops (solution_id) WHERE solution_id IS NOT NULL;
