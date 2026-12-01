-- P1.1 / P1.2: the solve job ledger.
--
-- Table names stay unqualified: on ubuntu-vm they live in the `app` schema through
-- the roles' `search_path`. Never edit this file once applied; add a new migration.
--
-- `user_id` is nullable: self-hosted (`FELTPREP_MODE=selfhost`) solves have no
-- account. The foreign key to `users` arrives with the accounts migration (P1.4).

CREATE TABLE solve_jobs (
    id                  uuid PRIMARY KEY,
    user_id             uuid,
    kind                text        NOT NULL CHECK (kind IN ('solve', 'resume')),
    parent_solution_id  uuid,
    status              text        NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'cancelled', 'failed')),
    street              text        NOT NULL CHECK (street IN ('flop', 'turn', 'river')),
    board               text        NOT NULL,
    storage_mode        text        NOT NULL CHECK (storage_mode IN ('f32', 'i16')),
    payoff_unit         text        NOT NULL CHECK (payoff_unit IN ('chips', 'cste')),
    config              jsonb       NOT NULL,
    estimated_bytes     bigint      NOT NULL CHECK (estimated_bytes >= 0),
    iterations          bigint      NOT NULL DEFAULT 0,
    exploitability_pct  real,
    result_solution_id  uuid,
    error               text,
    created_at          timestamptz NOT NULL DEFAULT now(),
    started_at          timestamptz,
    finished_at         timestamptz
);

CREATE INDEX solve_jobs_user_created_idx ON solve_jobs (user_id, created_at DESC);
CREATE INDEX solve_jobs_active_idx ON solve_jobs (status) WHERE status IN ('queued', 'running');
CREATE UNIQUE INDEX solve_jobs_result_solution_idx ON solve_jobs (result_solution_id) WHERE result_solution_id IS NOT NULL;
