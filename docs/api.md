# FeltPrep API (`feltprep-api`)

The HTTP + Server-Sent Events contract between the FeltPrep web studio and the Rust API server (`server/`, binary `feltprep-api`). Every endpoint here is covered by `server/tests/api.rs`.

Status: Phase 1 (`P1.1`–`P1.4`) and Phase 2 billing (`P2.6`) API routes are implemented: health/config/security baseline, preflight/queue/SSE/cancel/resume, solution library/LRU cache/inspection/export/import/curated examples, Google OAuth 2.0/OIDC-only accounts + hosted subscription & super-admin (`owner`) entitlement gating, and hosted Stripe Checkout / Customer Portal / HMAC-verified webhooks. Typed TypeScript interfaces mirroring every JSON response live in `web/src/lib/solver/api-types.ts`.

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
| 400 | `auth_disabled` | Account sign-in endpoint called while running in `FELTPREP_MODE=selfhost` |
| 400 | `bad_request` | Malformed JSON or missing OAuth callback parameters |
| 400 | `oauth_state_mismatch` | Missing, tampered, or mismatched Google OAuth `state` cookie |
| 401 | `unauthenticated` | `hosted` mode without a valid `fp_session` cookie |
| 401 | `invalid_id_token` | Google OIDC `id_token` failed signature, issuer, audience, expiry, or `nonce` check |
| 402 | `subscription_required` | Signed in under `hosted` mode without an active/trialing subscription or `owner` role |
| 403 | `email_not_verified` | Google account email is not verified |
| 403 | `forbidden` | Non-owner account attempted to access a super-admin `/api/v1/admin/*` route |
| 403 | `forbidden_origin` | Unsafe method from a foreign `Origin`, or `Sec-Fetch-Site: cross-site` without one |
| 403 | `featured_read_only` | Attempt to `PATCH` or `DELETE` a bundled `is_featured = true` example |
| 404 | `not_found` | Unknown endpoint, unknown node, or a job or solution that does not exist for this caller |
| 409 | `checkpoint_unavailable` | Solve Deeper on a solution whose warm-start checkpoint was pruned or never existed |
| 413 | `payload_too_large` | Body over `FELTPREP_MAX_BODY_BYTES` (or `FELTPREP_MAX_IMPORT_BYTES` on `/solutions/import`) |
| 415 | `unsupported_media_type` | Body without `content-type: application/json` |
| 422 | `invalid_config` | `SolveConfig`, metadata, query filter, email syntax, or imported archive fails validation or structure guard |
| 422 | `invalid_node` | Node-specific query against the wrong node kind (e.g. `/runouts` on a non-chance node) |
| 422 | `memory_budget_exceeded` | Estimated working set exceeds `FELTPREP_MAX_SOLVE_MEM_MB` (`needed_bytes`, `budget_bytes`) |
| 429 | `queue_full` | Running and queued solves are at capacity (`max_queue_len`) |
| 429 | `rate_limited` | Per-client limit hit; `Retry-After` header gives seconds |
| 503 | `not_accepting` | Candidate check mode, or the server is shutting down |
| 503 | `oauth_not_configured` | Google OAuth requested without `FELTPREP_GOOGLE_CLIENT_ID`/`SECRET` configured |
| 507 | `storage_quota_exceeded` | User's `.fpsol` + `.fpckpt` usage would exceed `FELTPREP_USER_STORAGE_MB` (`used_bytes`, `needed_bytes`, `quota_bytes`) |
| 500 | `internal` | Logged server-side by error type only |

## Modes and access (D-14)

`FELTPREP_MODE=selfhost` (default): the local operator bypasses accounts and subscriptions cleanly; private jobs and solutions carry `user_id = NULL`.

`FELTPREP_MODE=hosted` (`feltprep.com`): `/healthz`, `/api/v1/config`, `/api/v1/auth/*`, `/api/v1/solutions/featured`, and read/inspection/export endpoints targeting bundled `is_featured = true` examples are public so visitors can study immediately on first paint (`D-5`). Sign in with Google (`GET /api/v1/auth/google/start` & `/callback`) is the sole hosted sign-in provider. Every compute endpoint (`preflight`, `solves`, `resume`, `import`) and private solution mutation (`PATCH`/`DELETE`) requires a valid `fp_session` cookie (`401 unauthenticated` if signed out) AND either an active/trialing subscription or the super-admin `owner` role (`FELTPREP_OWNER_EMAILS`, configured as `stephenvsawyer@gmail.com` on `feltprep.com`, else `402 subscription_required`). Hosted super admins (`role == "owner"`) bypass the subscription gate and per-user storage quota (`storage.unlimited = true`), and hold exclusive access to `/api/v1/admin/*` (`403 forbidden` for non-owners). Private solutions and jobs enforce `row.user_id == session.user_id`, returning `404` for other users' IDs.

## Security baseline

- **Origin check.** `POST`/`PUT`/`PATCH`/`DELETE` must carry an `Origin` equal to the request's own host or listed in `FELTPREP_ALLOWED_ORIGINS`. Requests without `Origin` (CLI tools) pass unless `Sec-Fetch-Site: cross-site`. `/api/v1/billing/webhook` (`P2.6`) is exempt; Stripe's HMAC signature authenticates it.
- **Rate limits.** Three token buckets per client: `FELTPREP_RATE_LIMIT_PER_MIN` for every `/api/*` request, `FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN` for preflight/solve/resume/import, and `FELTPREP_AUTH_RATE_LIMIT_PER_MIN` for Google OAuth start and callback. Clients are keyed by `SHA-256(random per-process salt ‖ IPv4 address or IPv6 /64)`; raw addresses are never logged or stored. Behind Caddy set `FELTPREP_TRUST_PROXY=1` to use the last `X-Forwarded-For` hop.
- **Body caps.** `FELTPREP_MAX_BODY_BYTES` (default 1 MiB) on standard routes and `FELTPREP_MAX_IMPORT_BYTES` (default 64 MiB) on `POST /api/v1/solutions/import` (plus strict zstd uncompressed payload caps to defend against zip bombs).
- **Headers** on every response: strict CSP (`default-src 'self'`, no inline script or style), `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`, `Permissions-Policy`.

## Endpoints

### `GET /healthz`

`200` when the database answers and every embedded migration is applied, else `503` with `"status": "degraded"`. Always `cache-control: no-store`.

```json
{
  "status": "ok", "revision": "1743e45", "engine_version": "1.0.0",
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
  "api_version": "v1", "engine_version": "1.0.0", "revision": "…", "mode": "selfhost",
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

Body: `{ "config": SolveConfig, "storage": "f32" | "i16", "report_every": 10, "parent_solution_id"?: UUID, "title"?: string }`. `report_every` (iterations between measured progress points, also the stop-check granularity) defaults to 25 on the flop and 10 otherwise. Optional `parent_solution_id` (validated as accessible to the caller) links a derived variant (such as a node-locked re-solve) back to its parent solution; optional `title` sets the saved solution title.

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

`status` is `queued`, `running`, `completed`, `cancelled`, or `failed`. `progress` holds at most 1,024 points; longer curves are thinned 2:1 so their shape is kept. `result.exploitability_*` is re-measured on the final stored profile, so it is exact even when a run stopped between progress points. Every completed or snapshotted solve is also registered automatically in `solutions` (enforcing per-user storage quotas and pruning stale checkpoints). For jobs rebuilt from the database, figures not stored in the row are `null`.

## Solution library, inspection, and interoperability

Solutions are persisted atomically as zstd-compressed `.fpsol` archives under `FELTPREP_DATA_DIR/solutions/{id}.fpsol` and indexed in PostgreSQL (`solutions`). Inspection endpoints read through a memory-bounded LRU cache (`FELTPREP_CACHE_MEM_MB`) of validated `SolutionView` instances so warm queries hit RAM without re-reading disk or rebuilding game trees.

On boot (outside `FELTPREP_CANDIDATE=1`), `feltprep-api` idempotently seeds bundled curated examples from `FELTPREP_EXAMPLES_DIR` (default `solutions/examples/`: `turn-srp-qjh2h8c.fpsol` in `f32` at `0.0974%` pot as default, `river-srp-qjh2h8c4d.fpsol` in `f32` at `0.0940%` pot, and `flop-srp-qjh2h.fpsol` in `i16` at `0.2102%` pot) with `is_featured = true`.

### `GET /api/v1/solutions/featured`

Public (zero authentication required in both `selfhost` and `hosted` modes). Returns `{ "items": [SolutionSummary, …], "default": SolutionSummary | null }`.

### `GET /api/v1/solutions`

Paginated library scoped to the caller's own solutions plus featured examples (`hosted` unauthenticated callers receive featured examples only). Query parameters: `street` (`flop|turn|river`), `board` (case-insensitive substring), `tag` (exact lowercase tag), `q` (search across title, board, notes, tags), `payoff_unit` (`chips|cste`), `featured` (`true|false`), `limit` (`1..=100`, default `20`), `offset` (`>= 0`, default `0`).

Response: `{ "items": [SolutionSummary, …], "total": N, "limit": L, "offset": O }`.

### `GET /api/v1/solutions/{id}`

Accepts a UUID or a featured `slug` (for example `turn-srp-qjh2h8c`). Loads the solution through the LRU cache (warming it for immediate node browsing) and returns all `SolutionSummary` fields flattened alongside `meta` (`SolutionMetaView`: root EVs, measured exploitability/NashConv, tournament bubble factors, locks, root combo counts) and `config` (`SolveConfig`). Returns `404` for private solutions the caller does not own.

### `PATCH /api/v1/solutions/{id}`

Requires `Entitled`. Body: `{ "title"?: string, "notes"?: string, "tags"?: string[] }`. Trims title (`1..=200` chars), bounds notes (`<= 10,000` chars), normalizes and deduplicates tags (up to 20 tags, `<= 40` chars each). Refuses bundled featured examples with `403 featured_read_only`. Returns the updated `SolutionSummary`.

### `DELETE /api/v1/solutions/{id}`

Requires `Entitled`. Refuses bundled featured examples with `403 featured_read_only`. Deletes the PostgreSQL row, evicts the `SolutionView` from the LRU cache, removes `solutions/{id}.fpsol` and `checkpoints/{id}.fpckpt`, and returns `204 No Content`.

### `GET /api/v1/solutions/{id}/resolve?line=<canonical_line>`

Resolves a canonical comma-separated action and chance-card line (for example `""`, `"check,bet:4.12"`, or `"check,check,Ah"`) against the solution's deterministic tree. Used by synchronized Compare mode to map nodes across solutions with identical or divergent bet sizings.

Returns `ResolvedLineView`: `requested_line`, `resolved_line`, `node` (exact match or deepest common ancestor), `matched`, `matched_steps`, `total_steps`, and optional `mismatch_step`, `mismatch_token`, `mismatch_reason`.

### `GET /api/v1/solutions/{id}/drill`

Deals one real reach-weighted practice hand from a featured or user-owned solution (`Cache-Control: no-store`). Publicly readable on featured examples; private solutions return `404` across accounts.

Query parameters (all optional):
- `hero=0|1`: restrict to OOP (`0`) or IP (`1`); omit for either seat.
- `street=flop|turn|river`: restrict equilibrium tree playouts to decisions on that street (ignored when `node` is specified; returns `422` if earlier than the solution's starting street).
- `node=<u32>`: deal directly from a specific decision node weighted by `combo_ev_weights` (`reach * compatible_opponent_mass`).
- `close_only=true|false`: restrict deals to close / mixed decisions (`ev_gap_pct_of_pot <= 3.0%` pot or max action frequency `<= 85%`).
- `combo=<cards>`: pin one exact 2-card combo (e.g. `AhKd`, case-insensitive, either card order).
- `exclude=<node:combo_index,...>`: comma-separated list of up to 64 recently dealt `(node, combo_index)` pairs to avoid immediate repeats when other eligible hands exist.
- `seed=<u64>`: optional deterministic RNG seed (defaults to a fresh cryptographic seed).

Returns `DrillSpotView`: `node`, `path`, `hero`, `payoff_unit`, `metric`, `combo_index`, `cards`, `hand_class`, `reach`, `ev_weight`, `ev`, `best_ev`, `best_action_index`, `ev_gap_pct_of_pot`, `is_close`, `equity`, `eqr` (`null` under Tournament ICM), `category`, `blocker`, `range_action_freqs`, `eligible_combos`, `seed`, and `actions` (`DrillActionOption[]`: `index`, `action`, `frequency`, `ev`, `ev_loss`, `ev_loss_pct_of_pot`, `grade`: `best` `<= 0.25%` pot | `good` `<= 1.0%` | `inaccuracy` `<= 2.5%` | `mistake` `<= 5.0%` | `blunder` `> 5.0%`). Zero-compatible-opponent-mass combos are never dealt, so every returned action EV is guaranteed finite.

### `GET /api/v1/solutions/{id}/nodes/{node}`

Query: optional `player=0|1` (defaults to the acting player at decision nodes, `0` otherwise). Returns `NodeSnapshot`:

- `node`: geometry, canonical `line` (`""` for root), street, board cards, pot, stacks, acting player, lock flag, legal `actions` (with `percent_of_pot`, `short_code`, `amount_to`, `child`), `valid_cards` on chance nodes, or `terminal`.
- `path`: `BreadcrumbStep[]` from root to `node` (actions and dealt chance cards).
- `player`: viewed player (`0` = OOP, `1` = IP).
- `combos`: live `ComboEntry[]` (`index`, `cards`, `weight` = reach).
- `strategy`: action-major `f32[]` (`strategy[a * combos.len() + i]`) when viewing the acting player at a decision node, else `null`.
- `range_action_freqs`: acting player's reach-weighted aggregate frequency for each legal action at a decision node.
- `grid`: 169-cell 13×13 row-major (`A..2`) strategy matrix (`row`, `col`, `label`, `combo_count`, `reach`, `action_freqs`). Zero-reach cells carry `action_freqs: null`.

### `GET /api/v1/solutions/{id}/nodes/{node}/analysis`

Query: optional `player=0|1`. Returns `NodeAnalysisView`:

- `range_summary`: range-wide `ev`, `ev_regret`, `equity`, `eqr`, `total_reach`, `total_ev_weight`.
- `grid`: 169-cell 13×13 analytics matrix (`ev`, `ev_regret`, `equity`, `eqr`, `reach`, `ev_weight`). Every cell, category, and range average is weighted strictly by `combo_ev_weights` (`reach * compatible_opponent_mass`), **never** bare reach.
- `hand_categories`: `{ made: CategoryBucketView[], draws: CategoryBucketView[] }` with combo counts, reach, range share, `combo_ev_weights`-weighted EV/equity/EQR, and reach-weighted action frequencies.
- `combos`: per-combo `ev`, `action_evs`, `ev_regret`, `equity`, `eqr`, made-hand & draw `category`, and `blocker` scores (`blocked_range_pct`, `blocked_value_pct`, `blocked_bluff_pct`, `blocker_score`). Any combo with zero compatible opponent mass reports `null` (never `0.0`).

### `GET /api/v1/solutions/{id}/nodes/{node}/blockers`

Query: optional `player=0|1` (defaults to the node's acting player, or `0` on chance/terminal nodes) and optional `target_node=<u32>` (selecting one of `target_options`). Publicly readable on featured examples; private solutions return `404` across accounts.

Returns `BlockerImpactView`:

- `target_options`: selectable opponent decision nodes — the current node when `opponent` acts here, or immediate child decision nodes where `opponent` responds to `hero`'s actions (defaulting to the primary aggressive action response when available).
- `target_node`, `target_line`, `target_actions`, `baseline_action_freqs`: the opponent's unconditioned aggregate action frequencies at `target_node`.
- `cards`: 52 `CardBlockerImpact` entries (`card`, `live`, `blocked_range_pct`, `blocked_value_pct`, `blocked_bluff_pct`, `blocker_score`, `action_freqs`, `action_freq_deltas`) measuring exact single-card removal impact.
- `combos`: per-live-hero-combo `ComboBlockerImpact` entries computed via exact inclusion-exclusion, reporting `null` for `action_freqs` / `action_freq_deltas` whenever zero compatible opponent mass remains.

### `GET /api/v1/solutions/{id}/nodes/{node}/runouts`

Query: `player=0|1` (default `0`), plus optional `combo_index=<0..1325>` **or** `combo=<e.g. AhKh>`. Returns `422 invalid_node` if `node` is not a chance node. Returns `RunoutMatrix` with `mean_ev` and 52 `RunoutCardCell` entries (`card`, `live`, `child`, `ev`, `ev_delta`, `action_freqs`). Range-wide runout EVs are weighted strictly by `combo_ev_weights`; combo-filtered runouts mark conflicting cards `live: false`.

### `POST /api/v1/solutions/{id}/exploit`

Requires `Entitled` (zero unauthenticated compute under `hosted` mode, `D-5` / `D-14`) and consumes a `Compute` rate-limit token. Computes an instant exact **Max-Exploit Best Response** against pending node lock(s) without re-solving CFR.

Body: `{ "hero"?: 0 | 1, "locks": [{ "node"?: u32, "line"?: string, "player"?: 0 | 1, "freqs"?: f64[], "strategy"?: f64[] }], "inspect_node"?: u32 }`. When `hero` is omitted, infers the opponent of the first locked node (or the acting player of `inspect_node`).

Returns `ExploitResponse`: `hero`, `payoff_unit`, `metric`, `equilibrium_ev`, `base_ev`, `br_ev`, `exploit_gain`, `exploit_gain_pct_of_pot`, `total_gain_vs_eq`, `total_gain_vs_eq_pct_of_pot`, `locked_nodes`, `top_shifts` (up to 12 highest-impact reached hero decision nodes with `base_freqs`, `br_freqs`, and `max_freq_delta`), `inspected` (full 13×13 `grid` + `base_grid` + per-combo `br_strategy` vs `base_strategy` for `inspect_node` or the top shifted node), and `elapsed_ms`.

### `POST /api/v1/solutions/{id}/lock-fit`

Requires `Entitled` and consumes a `Compute` rate-limit token. Computes a fitted per-combo node-lock strategy hitting `target_freqs` over `combo_indices` (or the entire live range when omitted) under one of four spread modes: `direct`, `proportional` (iterative proportional fitting), `least_ev_loss` (KL-regularized EV-optimal softmax fit), or `least_exploitable` (best-response-guided minimax fit minimizing the opponent's measured Max-Exploit Best Response gain).

Body: `{ "node": u32, "mode": "direct" | "proportional" | "least_ev_loss" | "least_exploitable", "target_freqs": f32[], "combo_indices"?: u32[], "locks"?: LockOverrideInput[] }`.

Returns `LockFitResponse`: `node`, `line`, `player`, `mode`, `target_freqs`, `achieved_freqs`, `range_action_freqs`, `strategy` (action-major `f32[]`), `grid` (169-cell 13×13 strategy preview), `immediate_ev_delta` (weighted strictly by `combo_ev_weights`), `opp_exploit_gain_chips`, and `elapsed_ms`.

### `GET /api/v1/solutions/{id}/export?format=fpsol|json`

Downloads the solution as a compact `.fpsol` archive (`format=fpsol`, default, `application/octet-stream`) or `solver` CLI-compatible JSON v1/v2/v3 (`format=json`, `application/json`) with `Content-Disposition: attachment`.

### `POST /api/v1/solutions/import`

Requires `Entitled` and consumes a `Compute` rate-limit token. Accepts raw `.fpsol` binary (`application/octet-stream`) or `postflop` JSON v1/v2/v3 (`application/json`) up to `FELTPREP_MAX_IMPORT_BYTES` (default 64 MiB). Optional query parameters: `title`, `notes`, `tags` (comma-separated). Verifies SHA-256 (for `.fpsol`), zstd decompression cap, full `Solution::validate_structure()` + `SolutionView::new` tree guard, memory fit, and per-user storage quota (`507 storage_quota_exceeded`), writes a canonical `.fpsol` atomically, warms the LRU cache, and returns `201 Created` with `Location: /api/v1/solutions/{id}` and the `SolutionSummary`.

## Aggregate Flop Reports (`P4.1`)

All report compute and read/mutation routes require `Entitled` (and enforce strict `user_id` isolation returning `404` across users); `GET /api/v1/reports/subsets` is public catalog metadata. Reports execute sequentially inside `JobManager`'s shared single-solve memory budget and dedicated Rayon pool so host RAM stays flat (`D-8`), persisting each flop's metrics and optional `.fpsol` drill-down archive immediately upon completion.

### `GET /api/v1/reports/subsets?include_flops=false`

Public catalog of FeltPrep's canonical weighted flop subsets (`25`, `47`, `95`, `184`, and `1755`), reporting flop count, total weight (`22,100.0`), texture distributions (`suit_distribution`, `pairing_distribution`, `connected_pct`), and measured holdout range-equity & Nash-EV error bounds (`docs/engine.md`). Pass `?include_flops=true` to include each canonical `(board, weight, probability, texture)` entry.

### `POST /api/v1/reports/preflight`

Requires `Entitled` and consumes a `Compute` rate-limit token. Body: `{ "config": SolveConfig, "subset": "25"|"47"|"95"|"184"|"1755"|"custom", "custom_flops"?: string[], "storage"?: "f32"|"i16", "save_solutions"?: bool, "lines"?: string[] }`.

Samples representative flops (including the lowest-rank unpaired flop in the subset for worst-case live combo count), validates any requested shared flop-street `lines` (defaulting to BFS-discovered flop-street decision nodes via `discover_flop_lines`), and returns worst-case per-flop `TreeStats`, `admission_bytes`, `fits`, `verdict`, `estimated_seconds_per_flop`, `estimated_total_seconds`, `estimated_disk_bytes`, `available_lines`, and `lines`. Rejects board-specific node `locks` (`422 invalid_config`).

### `POST /api/v1/reports`

Requires `Entitled` and consumes a `Compute` rate-limit token. Same body as preflight plus optional `title` and `notes`. Verifies per-flop memory budget (`422 memory_budget_exceeded`) and estimated storage quota when `save_solutions: true` (`507 storage_quota_exceeded`), inserts `reports` and `report_flops` atomically, enqueues sequential solving, and returns `202 Accepted` with `Location: /api/v1/reports/{id}` and `ReportSummary`.

### `GET /api/v1/reports` & `GET /api/v1/reports/{id}`

- `GET /api/v1/reports?status=&limit=20&offset=0`: paginated list of the caller's reports ordered by `created_at DESC`.
- `GET /api/v1/reports/{id}`: full `ReportDetail` (`ReportSummary` + base `config` + per-flop `ReportFlopSummary[]` with board, weight, texture tags, status, iterations, exploitability, wall time, and optional drill-down `solution_id`).

### `GET /api/v1/reports/{id}/aggregate?line=`

Returns `AggregateReportView` across all completed flops at the requested shared flop-street `line` (default `""` for root; `409 no_completed_flops` before the first flop completes):

- Overall weighted action frequencies, OOP/IP EV, equity, EQR (`null` in Tournament ICM), and average exploitability, weighted by `flop.weight * (pair_mass(line) / pair_mass(root))` (exact canonical subset weights at root; Bayes-exact reach weighting at deeper lines).
- `flops`: per-flop rows with `node_id` and `solution_id` for 1-click Study Workbench drill-down.
- `by_high_card` (`A-high`–`2-high`), `by_suit_texture` (`monotone`, `two_tone`, `rainbow`), `by_pairing` (`unpaired`, `paired`, `trips`), `by_connectedness` (`connected`, `disconnected`), and `by_hand_class` (all 169 cells `AA`–`22` averaged across completed flops using `combo_ev_weights`).

### `GET /api/v1/reports/{id}/events`

Server-Sent Events (`text/event-stream`, `cache-control: no-store`, `x-accel-buffering: no`). Emits an immediate `snapshot` followed by `started`, `flop_started`, `flop_progress`, `flop_completed`, `flop_failed`, `paused`, `resumed`, `completed`, `cancelled`, and `failed` events carrying formatted `summary` readouts (e.g. `flop 18/47 · As Kd 7h · 0.27% pot · ETA 4m 12s`).

### `POST /api/v1/reports/{id}/{pause,resume,cancel}`, `PATCH` & `DELETE /api/v1/reports/{id}`

- `POST /pause`: cancels any in-flight flop at its next iteration boundary, resets that flop to `pending`, sets status `paused`, and preserves all completed flops.
- `POST /resume` (consumes a `Compute` token): resumes a `paused` or `failed` report from its first pending flop, including across server restarts.
- `POST /cancel`: cancels an active or paused report cleanly while preserving already-completed flops.
- `PATCH /api/v1/reports/{id}`: updates `title` and/or `notes`.
- `DELETE /api/v1/reports/{id}`: cancels if active and removes the report and its `report_flops` (`204 No Content`).

On `SIGTERM` or crash recovery, `feltprep-api` (outside `FELTPREP_CANDIDATE=1`) resets any interrupted `running` flop back to `pending` and automatically resumes `queued`/`running` reports on startup without losing completed flops.

## Authentication, accounts, and super-admin routes (`FELTPREP_MODE=hosted`)

Sign in with Google (OAuth 2.0 / OIDC) is the **sole** hosted sign-in provider (`D-14`). Sessions use an opaque 32-byte random cookie (`fp_session`, `HttpOnly`, `SameSite=Lax`, `Secure` outside loopback) stored strictly as a SHA-256 digest in PostgreSQL (`sessions`). All auth and admin endpoints respond with `cache-control: no-store`.

### `GET /api/v1/auth/me`

Returns `{ "mode", "authenticated", "is_owner", "can_solve", "user", "subscription", "storage" }`. In `selfhost` mode `can_solve` is always `true`. In `hosted` mode `can_solve` is `true` only when `user.role == "owner"` (`is_owner == true`, with `storage.unlimited == true`) or `subscription.status` is `"active"` or `"trialing"`.

### `POST /api/v1/auth/logout`

Revokes the current `fp_session` row (`revoked_at = now()`) and clears the `fp_session` cookie.

### `GET /api/v1/auth/google/start` & `GET /api/v1/auth/google/callback`

OAuth 2.0 / OIDC Authorization Code flow with PKCE (`S256`) and HMAC-SHA256-signed `fp_oauth` cookie (`state`, `nonce`, `code_verifier`, safe relative `next` path, 10-minute expiry). On callback, verifies the signed cookie and `state`, exchanges the code with `code_verifier`, verifies the `id_token` signature (`RS256` / `ES256`) against cached Google JWKS (re-fetching once on key rotation), validates `iss`, `aud`, `exp`, `nonce`, and `email_verified == true`, links or creates the user by verified email in `oauth_identities`, promotes emails listed in `FELTPREP_OWNER_EMAILS` to `owner`, sets `fp_session`, clears `fp_oauth`, and redirects `302` to `next`.

### `GET /api/v1/admin/overview`

Super-admin only (`RequireOwner`: `401` if signed out, `403 forbidden` for non-owners). Returns privacy-safe operational totals (`total_users`, `owner_users`, `active_subscriptions`, `private_solutions`, `featured_solutions`, `total_solution_bytes`, `total_checkpoint_bytes`, `total_jobs`, `active_solves`, `queued_solves`) and the recent user directory with per-account spot counts and disk usage.

### `PATCH /api/v1/admin/users/{id}/access`

Super-admin only (`RequireOwner`). Body: `{ "subscription_status": "active" | "trialing" | "none" }`. Grants or revokes complimentary solving access for a user account and returns the updated `AdminUserRow`.

## Hosted Stripe billing (`FELTPREP_MODE=hosted`, `P2.6`)

Active strictly when `FELTPREP_MODE=hosted` and `STRIPE_SECRET_KEY` + `STRIPE_WEBHOOK_SECRET` are configured. In `selfhost` mode, all three routes return `404 not_found`.

### `POST /api/v1/billing/checkout`

Authenticated hosted user (`401` if signed out, `400 already_entitled` for super-admin owners, `409 already_subscribed` if already `active`/`trialing` with a Stripe customer). Body: `{ "interval": "monthly" | "annual" }`. Creates or reuses the user's `stripe_customer_id` (using a deterministic `Idempotency-Key`), creates a Stripe Checkout Session for the configured price ID, and returns `{ "url": "...", "session_id": "..." }` with `cache-control: no-store`.

### `POST /api/v1/billing/portal`

Authenticated hosted user with an existing `stripe_customer_id` (`401` if signed out, `400 no_billing_account` if no customer exists). Returns `{ "url": "..." }` for Stripe Customer Portal with `cache-control: no-store`.

### `POST /api/v1/billing/webhook`

Exempt from the `Origin` check; authenticated strictly by the `Stripe-Signature` HMAC-SHA256 header computed over `{timestamp}.{raw_body}` with constant-time comparison and configurable replay-window tolerance (`STRIPE_WEBHOOK_TOLERANCE_SECS`, default 300s) before JSON parsing. Deduplicates event IDs atomically in `stripe_webhook_events` and updates `subscriptions` in the same transaction for `checkout.session.completed`, `customer.subscription.created`, `customer.subscription.updated`, `customer.subscription.deleted`, and `invoice.payment_failed`. A subscription counts as cancelling (`subscription.cancel_at_period_end: true` in `/api/v1/auth/me`) when Stripe sends either `cancel_at_period_end: true` or a `cancel_at` timestamp; flexible billing mode and Customer Portal cancellations use `cancel_at` and leave the boolean `false`. When `cancel_at` precedes the period end, `current_period_end` reports `cancel_at`. Entitlement follows `status` only.

## Server configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | PostgreSQL 18 connection string (never logged) |
| `FELTPREP_MODE` | `selfhost` | `selfhost` or `hosted` (D-14) |
| `FELTPREP_BIND` | `127.0.0.1:4326` | Listen address (`--bind` overrides) |
| `FELTPREP_PUBLIC_URL` | `http://<bind>` | Public origin for Google OAuth redirect URI and cookie `Secure` default |
| `FELTPREP_COOKIE_SECURE` | auto (`true` outside loopback / `https`) | Force `Secure` attribute on `fp_session` and `fp_oauth` cookies |
| `FELTPREP_SESSION_SECRET` | random 32B per process | HMAC signing key for OAuth state cookies (set fixed 32+ bytes in production) |
| `FELTPREP_SESSION_TTL_DAYS` | `30` | Lifetime of `fp_session` cookies |
| `FELTPREP_OWNER_EMAILS` | none | Comma-separated super-admin emails automatically granted the `owner` role (`stephenvsawyer@gmail.com` on `feltprep.com`, `D-14`) |
| `FELTPREP_GOOGLE_CLIENT_ID` | unset | Google OIDC client ID (requires `FELTPREP_GOOGLE_CLIENT_SECRET`) |
| `FELTPREP_GOOGLE_CLIENT_SECRET` | unset | Google OIDC client secret |
| `FELTPREP_GOOGLE_AUTH_URL` / `TOKEN_URL` / `JWKS_URL` / `ISSUERS` | Google production OIDC endpoints | Optional OIDC endpoint overrides for local/E2E mock OIDC testing |
| `STRIPE_SECRET_KEY` / `STRIPE_WEBHOOK_SECRET` | unset | Hosted Stripe secret key & webhook signing secret (must be set together; ignored in `selfhost`) |
| `STRIPE_PRICE_ID_MONTHLY` / `STRIPE_PRICE_ID_ANNUAL` | unset | Hosted Stripe recurring Price IDs for Monthly and Annual Checkout plans (`Q-6`) |
| `STRIPE_API_BASE` / `STRIPE_WEBHOOK_TOLERANCE_SECS` | `https://api.stripe.com` / `300` | Optional Stripe API base URL (mock testing) and webhook replay tolerance in seconds |
| `FELTPREP_DATA_DIR` | `./artifacts/data` | `solutions/` and `checkpoints/` live here |
| `FELTPREP_EXAMPLES_DIR` | auto (`solutions/examples`) | Directory holding bundled featured `.fpsol` examples |
| `FELTPREP_STATIC_DIR` | unset | Serve the web bundle at `/` (`--static-dir` overrides) |
| `FELTPREP_CANDIDATE` | `0` | Read-only candidate check: no migrations, no seeding, no pruning, no job changes, no solves (`503 not_accepting`) |
| `FELTPREP_AUTO_MIGRATE` | `1` in selfhost, `0` in hosted | Apply migrations at startup; otherwise run `feltprep-api migrate` with the migration role |
| `FELTPREP_REVISION` | build-time `FELTPREP_REVISION`, else `dev` | Reported by `/healthz` |
| `FELTPREP_MAX_SOLVE_MEM_MB` | `4096` | Admission budget for solver working sets |
| `FELTPREP_CACHE_MEM_MB` | `512` | Memory budget for the LRU `SolutionView` cache |
| `FELTPREP_USER_STORAGE_MB` | `1024` | Per-user storage quota for `.fpsol` + `.fpckpt` files (`Q-6`) |
| `FELTPREP_CHECKPOINT_TTL_SECS` | `86400` | Max idle age for `.fpckpt` warm-start checkpoints before pruning |
| `FELTPREP_MAX_CHECKPOINT_DISK_MB` | `2048` | Global LRU disk cap across all `.fpckpt` checkpoints |
| `FELTPREP_MAX_CONCURRENT_SOLVES` | `1` | Solves running at once |
| `FELTPREP_MAX_QUEUE_LEN` | `4` | Solves waiting behind them |
| `FELTPREP_THREADS` | all CPUs | Dedicated solver Rayon pool size |
| `FELTPREP_MAX_ITERATIONS` | `5000` | Cap on `max_iterations` and on resume increments |
| `FELTPREP_MAX_BODY_BYTES` | `1048576` | Request body cap for standard JSON endpoints |
| `FELTPREP_MAX_IMPORT_BYTES` | `67108864` | Upload body cap for `POST /api/v1/solutions/import` (64 MiB) |
| `FELTPREP_ALLOWED_ORIGINS` | none | Comma-separated extra origins for unsafe methods |
| `FELTPREP_TRUST_PROXY` | `0` | Use the last `X-Forwarded-For` hop for rate limiting |
| `FELTPREP_RATE_LIMIT_PER_MIN` | `600` | Per-client `/api/*` requests per minute |
| `FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN` | `30` | Per-client preflight/solve/resume/import per minute |
| `FELTPREP_AUTH_RATE_LIMIT_PER_MIN` | `10` | Per-client auth start/verify requests per minute |
| `FELTPREP_JOB_RETENTION_SECS` | `3600` | How long finished jobs keep their in-memory curve |
| `FELTPREP_SSE_KEEPALIVE_SECS` | `15` | SSE keepalive interval |
| `FELTPREP_LOG` | `info,sqlx=warn,tower_http=info` | `tracing` filter |

On `SIGTERM`/`SIGINT` the server stops accepting solves, cancels running ones (each snapshots its progress), ends SSE streams, waits up to 60 seconds for snapshots, and exits. On the next start, rows still `queued` or `running` are marked `failed` ("interrupted by a server restart").

## Database

Migrations live in `server/migrations/` and are embedded in the binary. Never edit an applied migration; add a new one. Table names are unqualified (the `app` schema on `ubuntu-vm` is selected by the roles' `search_path`).

- `0001_solve_jobs.sql`: `solve_jobs` (id, nullable `user_id`, kind, parent solution, status, street, board, storage mode, payoff unit, config JSON, estimated bytes, iterations, measured exploitability, result solution id, error, timestamps).
- `0002_solutions.sql`: `solutions` (id, nullable `user_id`, unique `slug`, title, notes, `tags text[]`, street, board, pot, effective_stack, payoff_unit, iterations, exploitability chips & `%` pot, root EVs, node count, has_locks, storage mode, `file_bytes`, `checkpoint_bytes`, `checkpoint_accessed_at`, `parent_solution_id`, `is_featured`, timestamps).
- `0003_accounts_auth.sql`: `users` (normalized lowercase unique `email`, `display_name`, `role`: `member|owner`), `oauth_identities`, `sessions` (SHA-256 `token_hash`), `email_login_tokens`, `subscriptions` (`stripe_customer_id`, `stripe_subscription_id`, `status`: `none|trialing|active|past_due|canceled`, `current_period_end`), and `user_id` foreign keys on `solve_jobs` and `solutions`.
- `0004_google_oauth_only.sql`: drops unused `email_login_tokens` and tightens `oauth_identities.provider` to `'google'` only (`D-14`).
- `0005_stripe_billing.sql`: `stripe_webhook_events` deduplication table plus `stripe_price_id` and `cancel_at_period_end` on `subscriptions` (`P2.6`).
- `0006_aggregate_reports.sql`: `reports` (report config, subset ID, tracked lines, progress counters, estimated bytes/time, lifecycle timestamps) and `report_flops` (canonical board, weight, texture axes, per-flop status, exploitability, optional `solution_id`, and JSONB per-line/169-cell metrics) (`P4.1`).

## On-disk formats

- `.fpsol`: compact solution archive; layout in `engine/src/binary.rs`, measurements in `docs/benchmarks.md`.
- `.fpckpt`: warm-start checkpoint (cumulative regrets, strategy sums, iteration count), zstd level 1 with a SHA-256 checksum; layout in `engine/src/checkpoint.rs`. Lossless: a resumed solve is bit-identical to an uninterrupted one in both `f32` and `i16` storage. Checkpoints are about twice the size of the solution archive (6.5 MiB vs 2.8 MiB on the canonical turn spot).
