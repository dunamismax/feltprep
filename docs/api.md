# FeltPrep API (`feltprep-api`)

The HTTP + Server-Sent Events contract between the FeltPrep web studio and the Rust API server (`server/`, binary `feltprep-api`). Every endpoint here is covered by `server/tests/api.rs`.

Status: `P1.1` (health, config, security baseline) and `P1.2` (preflight, queued solving, SSE progress, cancel, Solve Deeper) are implemented. The solution library and inspection endpoints arrive with `P1.3`, accounts and sessions with `P1.4`.

## Conventions

- JSON bodies, `snake_case` keys. Request bodies reject unknown fields.
- IDs are opaque UUIDs. A job or solution you do not own answers `404`, never `403`, so IDs never leak.
- Floating-point figures that are undefined (for example an EV with zero compatible opponent mass) serialize as `null`, never `0`.
- Every exploitability figure is measured by the best-response calculator (`engine::br`). `metric` says what it is: `exploitability` for zero-sum chip solves, `nashconv` for general-sum tournament (ICM) solves. Never treat one as the other.
- Errors always look like this, with optional extra keys beside `code` and `message`:

```json
{ "error": { "code": "memory_budget_exceeded", "message": "…", "needed_bytes": 15810344, "budget_bytes": 1000 } }
```

| Status | `code` | When |
| --- | --- | --- |
| 400 | `bad_request` | Malformed JSON |
| 401 | `unauthenticated` | `hosted` mode without an entitled session (every compute and private endpoint until `P1.4`) |
| 403 | `forbidden_origin` | Unsafe method from a foreign `Origin`, or `Sec-Fetch-Site: cross-site` without one |
| 404 | `not_found` | Unknown endpoint, or a job or solution that does not exist for this caller |
| 409 | `checkpoint_unavailable` | Solve Deeper on a solution without a warm-start checkpoint |
| 413 | `payload_too_large` | Body over `FELTPREP_MAX_BODY_BYTES` |
| 415 | `unsupported_media_type` | Body without `content-type: application/json` |
| 422 | `invalid_config` | `SolveConfig` fails validation, exceeds server caps, or asks for an unimplemented approximation |
| 422 | `memory_budget_exceeded` | Estimated working set exceeds `FELTPREP_MAX_SOLVE_MEM_MB` (`needed_bytes`, `budget_bytes`) |
| 429 | `queue_full` | Running and queued solves are at capacity (`max_queue_len`) |
| 429 | `rate_limited` | Per-client limit hit; `Retry-After` header gives seconds |
| 503 | `not_accepting` | Candidate check mode, or the server is shutting down |
| 500 | `internal` | Logged server-side by error type only |

## Modes and access (D-14)

`FELTPREP_MODE=selfhost` (default): the local operator can use every endpoint; jobs carry no owner.

`FELTPREP_MODE=hosted` (`feltprep.com`): `/healthz` and `/api/v1/config` are public. Every other endpoint below requires a signed-in user with an active subscription or the owner role. Sessions arrive with `P1.4`; until then a hosted server answers all of them with `401`, so no visitor solve can ever run.

## Security baseline

- **Origin check.** `POST`/`PUT`/`PATCH`/`DELETE` must carry an `Origin` equal to the request's own host or listed in `FELTPREP_ALLOWED_ORIGINS`. Requests without `Origin` (CLI tools) pass unless `Sec-Fetch-Site: cross-site`. `/api/v1/billing/webhook` (`P2.6`) is exempt; Stripe's HMAC signature authenticates it.
- **Rate limits.** Token buckets per client: `FELTPREP_RATE_LIMIT_PER_MIN` for every `/api/*` request and `FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN` for preflight, solve and resume submissions. Clients are keyed by `SHA-256(random per-process salt ‖ IPv4 address or IPv6 /64)`; raw addresses are never logged or stored. Behind Caddy set `FELTPREP_TRUST_PROXY=1` to use the last `X-Forwarded-For` hop.
- **Body cap** `FELTPREP_MAX_BODY_BYTES` (default 1 MiB).
- **Headers** on every response: strict CSP (`default-src 'self'`, no inline script or style), `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`, `Permissions-Policy`.

## Endpoints

### `GET /healthz`

`200` when the database answers and every embedded migration is applied, else `503` with `"status": "degraded"`. Always `cache-control: no-store`.

```json
{
  "status": "ok", "revision": "1743e45", "engine_version": "0.1.0",
  "database": "ok", "schema": "ok", "mode": "selfhost", "candidate": false,
  "accepting_solves": true, "active_solves": 0, "queued_solves": 0,
  "memory_budget_mb": 4096, "memory_reserved_mb": 0, "threads": 4, "uptime_seconds": 12
}
```

`schema` is `ok`, `pending` (migrations not applied), `error`, or `unknown` (database down).

### `GET /api/v1/config`

What this server is and allows, plus setup presets for the web studio.

```json
{
  "api_version": "v1", "engine_version": "0.1.0", "revision": "…", "mode": "selfhost",
  "auth": { "required_for_solve": false, "providers": [] },
  "limits": { "memory_budget_mb": 4096, "max_concurrent_solves": 1, "max_queue_len": 4,
              "max_iterations": 5000, "max_body_bytes": 1048576, "threads": 4 },
  "storage_modes": ["f32", "i16"],
  "presets": {
    "sizings": [{ "id": "simple|standard|deep", "label": "…", "description": "…", "sizings": { "oop": {…}, "ip": {…} } }],
    "ranges":  [{ "id": "btn-vs-bb-srp", "label": "…", "description": "…", "oop_range": "…", "ip_range": "…", "starting_pot": 5.5, "effective_stack": 97.5 }],
    "payouts": [{ "id": "sng-9max", "label": "…", "payouts": [50, 30, 20] }]
  }
}
```

Range presets are approximate 100bb study ranges; the full preset library arrives with the Range Editor (`P3.1`).

### `SolveConfig`

The body field `config` is the engine's `SolveConfig` in JSON, exactly the TOML schema the `solver` CLI reads (`engine/src/config.rs`): `board`, `oop_range`, `ip_range`, `effective_stack`, `starting_pot`, and optional `allin_threshold` (percent), `raise_cap`, `target_exploitability` (percent of pot), `max_iterations`, `alpha`, `beta`, `gamma`, `regret_floor`, `rake`, `sizings`, `locks`, `tournament`. Sizing tables look like `{"sizings": {"oop": {"river": {"bet": {"percents": [75.0], "allin": true}}}}}`.

Server checks beyond `SolveConfig::validate`: range strings at most 8,192 characters, at most 64 locks, `max_iterations` at most `FELTPREP_MAX_ITERATIONS`, and `turn_chance_sampling: true` is refused (not implemented; FeltPrep never approximates silently). Lock arity and per-combo sums are checked when the tree is built and also answer `422 invalid_config`.

### `POST /api/v1/preflight`

Builds the tree (no solver arrays) and reports exact geometry and memory. Example: the canonical turn spot (`benchmarks/spots/turn-srp.toml`). Body: `{ "config": SolveConfig, "storage": "f32" | "i16" }` (`storage` defaults to `f32`).

```json
{
  "street": "turn", "metric": "exploitability", "payoff_unit": "chips", "storage": "f32",
  "stats": {
    "nodes": { "decision": 1061, "chance": 4, "fold": 675, "showdown": 864, "total": 2604 },
    "boards": 49, "locks": 0, "root_combos": [363, 500], "strategy_entries": 978222,
    "f32_storage_bytes": 7825776, "i16_storage_bytes": 3933720, "solution_strategy_bytes": 3912888,
    "chance_map_bytes": 158792, "f32_total_bytes": 7984568, "i16_total_bytes": 4092512
  },
  "admission_bytes": 15810344, "admission_bytes_f32": 15810344, "admission_bytes_i16": 11918288,
  "memory_budget_bytes": 4294967296, "fits": true, "verdict": "fits",
  "message": "fits: about 16 MiB of the 4096 MiB budget"
}
```

`admission_bytes` is what the queue reserves: solver arrays and chance maps (`*_total_bytes`) plus twice `solution_strategy_bytes` for the average-strategy copy and `.fpsol` encoding. `verdict` is `fits`, `fits_i16_only`, or `too_large`. At most two preflights build trees at once.

### `POST /api/v1/solves`

Body: `{ "config": SolveConfig, "storage": "f32" | "i16", "report_every": 10 }`. `report_every` (iterations between measured progress points, also the stop-check granularity) defaults to 25 on the flop and 10 otherwise.

Runs the preflight, refuses with `422 memory_budget_exceeded` before allocating anything if the estimate exceeds the budget, otherwise queues the job: `202 Accepted`, `Location: /api/v1/solves/{id}`, body a [job](#job-object). `429 queue_full` when `max_concurrent_solves` are running and `max_queue_len` are waiting.

Scheduling is FIFO under two budgets: at most `FELTPREP_MAX_CONCURRENT_SOLVES` running, with combined `admission_bytes` within `FELTPREP_MAX_SOLVE_MEM_MB`. Solves run on a dedicated Rayon pool of `FELTPREP_THREADS` threads, never on the HTTP runtime.

A solve stops at `max_iterations`, when measured exploitability reaches `target_exploitability`, or when cancelled. On finishing (or on cancel after at least one progress point) it writes `FELTPREP_DATA_DIR/solutions/{solution_id}.fpsol` and a warm-start checkpoint `FELTPREP_DATA_DIR/checkpoints/{solution_id}.fpckpt` atomically (temp file, `fsync`, rename) before the job row is marked done.

### `GET /api/v1/solves`

The caller's most recent jobs, newest first: `{ "items": [job, …] }` without progress curves. `?limit=` 1–100 (default 20).

### `GET /api/v1/solves/{id}`

The [job](#job-object). Finished jobs stay in memory for `FELTPREP_JOB_RETENTION_SECS` (default 1 hour) with their full progress curve; after that the job is rebuilt from its row with final figures only.

### `GET /api/v1/solves/{id}/events`

`text/event-stream`, `cache-control: no-store`, `x-accel-buffering: no`, keepalive comments every `FELTPREP_SSE_KEEPALIVE_SECS` (default 15). Each message's `event:` name matches its payload's `type`.

1. `snapshot`: the full [job](#job-object), including the progress curve so far. Taken atomically with the subscription, so no later event is missed.
2. Then, until a terminal event: `queued {position}`, `started {started_at}`, `progress {iteration, elapsed_ms, exploitability_chips, exploitability_pct_of_pot, gain: [oop, ip], root_evs: [oop, ip]}`.
3. Exactly one terminal event, after which the stream ends: `completed {result}`, `cancelled {result | null}`, or `failed {error}`.

A finished job's stream sends only the `snapshot` (with `status` and `result`) and ends. Streams close cleanly when the server shuts down.

### `POST /api/v1/solves/{id}/cancel`

`202` with the job. A queued job is cancelled at once (`result: null`). A running job stops at its next iteration boundary; if it measured any progress it snapshots its solution and checkpoint, and the `cancelled` event carries that `result`. Cancelling a finished job returns its final state unchanged.

### `POST /api/v1/solutions/{solution_id}/resume`

"Solve Deeper": continue a finished or snapshotted solution from its checkpoint, bit-identically to a solve that never stopped. Body (all optional): `{ "additional_iterations": 500, "target_exploitability": 0.1, "report_every": 10 }`. `additional_iterations` defaults to the original `max_iterations` (server-capped). Creates a new job (`kind: "resume"`, `parent_solution_id`) that writes a new solution; `202` like a new solve. `404` for an unknown solution, `409 checkpoint_unavailable` if its checkpoint is gone.

### Job object

```json
{
  "id": "ade408cf-…", "kind": "solve", "status": "running",
  "street": "turn", "board": "Qs Jh 2h 8c", "storage": "f32",
  "payoff_unit": "chips", "metric": "exploitability",
  "estimated_bytes": 15810344, "queue_position": null, "parent_solution_id": null,
  "created_at": "2026-12-01T21:40:20Z", "started_at": "2026-12-01T21:40:20Z", "finished_at": null,
  "latest": { "iteration": 200, "elapsed_ms": 3774, "exploitability_chips": 0.021,
              "exploitability_pct_of_pot": 0.38, "gain": [-0.243, 0.264], "root_evs": [-0.253, 0.253] },
  "progress": [ … ],
  "result": {
    "solution_id": "8519e203-…", "iterations": 200, "exploitability_chips": 0.021,
    "exploitability_pct_of_pot": 0.38, "gain": [-0.243, 0.264], "root_evs": [-0.253, 0.253],
    "wall_seconds": 3.8, "reached_target": false, "file_bytes": 2903040
  },
  "error": null,
  "events_url": "/api/v1/solves/ade408cf-…/events"
}
```

`status` is `queued`, `running`, `completed`, `cancelled`, or `failed`. `progress` holds at most 1,024 points; longer curves are thinned 2:1 so their shape is kept. `result.exploitability_*` is re-measured on the final stored profile, so it is exact even when a run stopped between progress points. For jobs rebuilt from the database, figures not stored in the row are `null`.

## Server configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | PostgreSQL 18 connection string (never logged) |
| `FELTPREP_MODE` | `selfhost` | `selfhost` or `hosted` (D-14) |
| `FELTPREP_BIND` | `127.0.0.1:4326` | Listen address (`--bind` overrides) |
| `FELTPREP_DATA_DIR` | `./artifacts/data` | `solutions/` and `checkpoints/` live here |
| `FELTPREP_STATIC_DIR` | unset | Serve the web bundle at `/` (`--static-dir` overrides) |
| `FELTPREP_CANDIDATE` | `0` | Read-only candidate check: no migrations, no job reconciliation, no solves (`503 not_accepting`) |
| `FELTPREP_AUTO_MIGRATE` | `1` in selfhost, `0` in hosted | Apply migrations at startup; otherwise run `feltprep-api migrate` with the migration role |
| `FELTPREP_REVISION` | build-time `FELTPREP_REVISION`, else `dev` | Reported by `/healthz` |
| `FELTPREP_MAX_SOLVE_MEM_MB` | `4096` | Admission budget for solver working sets |
| `FELTPREP_MAX_CONCURRENT_SOLVES` | `1` | Solves running at once |
| `FELTPREP_MAX_QUEUE_LEN` | `4` | Solves waiting behind them |
| `FELTPREP_THREADS` | all CPUs | Dedicated solver Rayon pool size |
| `FELTPREP_MAX_ITERATIONS` | `5000` | Cap on `max_iterations` and on resume increments |
| `FELTPREP_MAX_BODY_BYTES` | `1048576` | Request body cap |
| `FELTPREP_ALLOWED_ORIGINS` | none | Comma-separated extra origins for unsafe methods |
| `FELTPREP_TRUST_PROXY` | `0` | Use the last `X-Forwarded-For` hop for rate limiting |
| `FELTPREP_RATE_LIMIT_PER_MIN` | `600` | Per-client `/api/*` requests per minute |
| `FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN` | `30` | Per-client preflight/solve/resume per minute |
| `FELTPREP_JOB_RETENTION_SECS` | `3600` | How long finished jobs keep their in-memory curve |
| `FELTPREP_SSE_KEEPALIVE_SECS` | `15` | SSE keepalive interval |
| `FELTPREP_LOG` | `info,sqlx=warn,tower_http=info` | `tracing` filter |

On `SIGTERM`/`SIGINT` the server stops accepting solves, cancels running ones (each snapshots its progress), ends SSE streams, waits up to 60 seconds for snapshots, and exits. On the next start, rows still `queued` or `running` are marked `failed` ("interrupted by a server restart").

## Database

Migrations live in `server/migrations/` and are embedded in the binary. Never edit an applied migration; add a new one. Table names are unqualified (the `app` schema on `ubuntu-vm` is selected by the roles' `search_path`).

- `0001_solve_jobs.sql`: `solve_jobs` (id, nullable `user_id` until `P1.4` adds the `users` foreign key, kind, parent solution, status, street, board, storage mode, payoff unit, config JSON, estimated bytes, iterations, measured exploitability, result solution id, error, timestamps).

## On-disk formats

- `.fpsol`: compact solution archive; layout in `engine/src/binary.rs`, measurements in `docs/benchmarks.md`.
- `.fpckpt`: warm-start checkpoint (cumulative regrets, strategy sums, iteration count), zstd level 1 with a SHA-256 checksum; layout in `engine/src/checkpoint.rs`. Lossless: a resumed solve is bit-identical to an uninterrupted one in both `f32` and `i16` storage. Checkpoints are about twice the size of the solution archive (6.5 MiB vs 2.8 MiB on the canonical turn spot).
