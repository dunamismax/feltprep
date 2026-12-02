# Working on FeltPrep

The working manual for every coding agent, and every person, who changes this repository. Read it before you change anything, then read **Now** in [BUILD.md](BUILD.md). `BUILD.md` says what to build and records where work stands; this file says how to work. When they disagree about what to build, `BUILD.md` wins. When they disagree about how to work, this file wins.

> **No AI attribution, ever.** Commit messages, tags, release notes, code, comments, docs and file headers never mention Claude, Anthropic, ChatGPT, OpenAI, Gemini or any other AI tool. No `Co-Authored-By` trailers, no “Generated with …” lines, no tool signatures. Use the configured git identity and never change git config. Re-read every commit message before committing and remove anything your tooling added by default.

Contents:

1. [What FeltPrep is](#1-what-feltprep-is)
2. [Session workflow](#2-session-workflow)
3. [Autonomy and owner gates](#3-autonomy-and-owner-gates)
4. [Git](#4-git)
5. [Parallel sessions and background runs](#5-parallel-sessions-and-background-runs)
6. [Stack and layout](#6-stack-and-layout)
7. [Commands](#7-commands)
8. [Conventions and invariants](#8-conventions-and-invariants)
9. [Testing pitfalls](#9-testing-pitfalls)
10. [The live server](#10-the-live-server)
11. [Security baseline](#11-security-baseline)
12. [Repository boundaries](#12-repository-boundaries)
13. [Documentation](#13-documentation)
14. [Toolchain](#14-toolchain)
15. [Context7 documentation lookup](#15-context7-documentation-lookup)

---

## 1. What FeltPrep is

A self-hosted no-limit Texas hold’em postflop GTO solver and study app at https://feltprep.com, pairing a native multi-threaded **Rust** solver engine and API (`feltprep-api`) with a modern **Svelte 5 + SvelteKit 3 + TypeScript** web studio. [BUILD.md](BUILD.md#the-10-product) defines the 1.0 product, and [docs/roadmap.md](docs/roadmap.md) explains the architecture and phase order.

These settled decisions (the `D-n` table in [BUILD.md](BUILD.md#settled-decisions)) settle most design questions. Change one only with the owner’s explicit approval.

- **Measured, never asserted** (D-1). Every exploitability (chipEV) and NashConv (tournament ICM) figure comes from the separate best-response calculator (`engine::br`). Never present regret magnitude as convergence, and never silently approximate.
- **Server-native Rust engine, browser Svelte workbench** (D-2). All solving, tree construction, memory preflight, inspection queries, EV/equity/blocker calculations, and solution persistence run natively in Rust on the server (`server/` + `engine/`). The browser handles setup and study.
- **SvelteKit 3 + Svelte 5 + Tailwind CSS 4 static bundle** (D-3). Built with `@sveltejs/adapter-static` and served directly by Caddy on `ubuntu-vm` (zero Node runtime in production, preserving host RAM for game trees and keeping frontend deploys zero-disruption to active Rust solves).
- **Distinctive FeltPrep visual craft** (D-4). Dark-studio aesthetic in pure CSS and code-drawn SVG, FeltPrep’s 4-color playing cards, WCAG 2.2 AA contrast verified in tests, strict CSP with zero inline scripts or styles, zero external CDNs, tabular numerals, and keyboard-first study navigation.
- **Instant study on first paint for curated examples; Google sign-in + subscription for hosted solves** (D-5, D-14). Opening `feltprep.com` drops directly into a curated pre-solved example spot with zero login wall. Under `FELTPREP_MODE=hosted` (`feltprep.com`), **zero public visitor solves are permitted** — **Sign in with Google** (Google OAuth 2.0 / OIDC) is the **sole** sign-in method ever supported (no email OTP/magic-link, no SMTP, no Passkeys/GitHub), and all server-side solving and private solution libraries require Google sign-in plus an active paid subscription or the super-admin `owner` role (`FELTPREP_OWNER_EMAILS=stephenvsawyer@gmail.com`). Under `FELTPREP_MODE=selfhost` (MIT open-source self-hosting, D-13), users run freely on their own machine with no subscription wall.
- **MIT License, forever open to self-host** (D-13). Keep root `LICENSE` (MIT) and all upstream MIT (`ucsandman/postflop`) and Apache-2.0 (`GTOpen`) notices intact.
- **Fast binary storage + PostgreSQL 18 + CLI JSON compatibility** (D-6). Saved spots use compact zstd-compressed binary archives (`.fpsol`) indexed in PostgreSQL 18 for instantaneous reopen, while supporting lossless import/export with `postflop` JSON v1/v2/v3.
- **Upstream lineage and license compliance** (D-7). Rooted at an independent snapshot of `ucsandman/postflop@5fc7ee3` (MIT) and accompanied by `MatthewPDingle/GTOpen@5983432` under `reference/gtopen/` (Apache-2.0) as an independent cross-check oracle and feature reference.
- **Shared-host citizenship on `ubuntu-vm`** (D-8). Hard RAM limits, bounded threads, and serialized solving ensure FeltPrep never starves or OOMs sibling sites (`rivermindpoker.com`, `hollerkey.com`, `fieldcadence.app`).
- **Deterministic parallelism and regression fingerprints** (D-9). Keep `engine/tests/fingerprint.rs` green and thread-count determinism intact; justify and re-pin intentional algorithmic improvements only with measured exploitability and GTOpen cross-check evidence.
- **Zero third-party tracking** (D-10), **measure over assume** (D-12), and **primary Rust poker focus** (D-16: FeltPrep is the owner's flagship Rust poker solver and active engineering priority after RiverMind Poker's Phase 9 R&D stopped under RiverMind `D-33`, with optional post-1.0 integration back into RiverMind tracked at `P7.6`).

## 2. Session workflow

[BUILD.md](BUILD.md#how-to-keep-this-file)’s **How to keep this file** is the full procedure. The essentials:

1. **Orient.** Read **Now** in `BUILD.md` (plus any scoped `AGENTS.md` if added later). Run `git status --short --branch` and `git log -5 --oneline --decorate`. Preserve unrelated work in the tree. Check whether heavy solves or tests are running ([section 5](#5-parallel-sessions-and-background-runs)). Once CI is live (`P0.4`), check `gh run list --limit 3`: a real CI failure is the session's first job before any new step.
2. **Choose.** The owner’s current request comes first. Otherwise take **Next step**, or the first unchecked step in the current phase whose dependencies are ticked. Note your active step under **In progress** locally; never make a separate commit just to claim a step.
3. **Build and verify.** Write tests with the code. Verify every indented criterion through its real entry point (CLI, Rust API, browser UI, or live `feltprep.com`) as well as automated suites. While working, run targeted fast checks; before pushing, run the scoped local gate matching the directories changed (**Testing in two tiers**, [section 4](#4-git)).
4. **Record concisely.** Tick verified criteria and add a **1–2 sentence** `Evidence:` line (commit hash, test counts, key measured numbers). Put longer benchmark tables and write-ups in `docs/`. For partial work, leave the step unchecked and add a crisp `Remaining:` line. Update **Now** (2–4 sentences per cell).
5. **Hand off.** Prepend **3–5 short bullets** to the [Handoff log](BUILD.md#handoff-log) (keep three entries; move older ones to `docs/build-history.md` at its marker line). Move completed steps whose `CI:` (and `Deployed:`, if applicable) are done out of `BUILD.md` into `docs/build-history.md`. Review `git status` and `git diff` before finishing, then report what was done, what is next, and anything waiting on the owner.

Build on the settled decisions (`D-n`) and use defaults in **Open questions** (`Q-n`) rather than stopping, unless a step hits an **Owner gate**.

## 3. Autonomy and owner gates

**Decide it yourself.** Libraries, crate choices, code structure, API shapes, algorithms, UI layout details, test strategy, and performance tuning are yours to choose. So is splitting a step, adding a step you discover is needed, or rewording a criterion that proved wrong; explain why in the handoff log. Record durable lessons in this file or under `docs/`.

**Technical decisions, downloads, and installs are pre-approved** (D-11). Download, install, and pin official toolchains, Rust crates, npm packages, Playwright browsers, or Docker images as the work requires. Pin exact versions (`Cargo.lock` with `--locked`, `web/pnpm-lock.yaml` with `--frozen-lockfile` and `saveExact: true`), record shipped third-party licenses in `licenses/` ([section 12](#12-repository-boundaries)), and summarize additions in the handoff.

**Owner gates.** Get the owner’s explicit approval, in the current conversation, for each separate action of:

- tagging a release (`v1.0.0`, etc.) or publishing release notes;
- a step marked **Owner gate**, or anything touching money, payments, or real identity;
- changing a settled decision (`D-n`), deleting an unfinished step, lowering acceptance criteria, or reordering phases (raise these as an open question instead).

Approval for one owner-gated action does not carry over to the next.

**Host administration & deploys.** Once `ubuntu-vm` provisioning begins (`P2.5`), follow the host's web platform contract (`/home/sawyer/github/ubuntu-vm-backup/docs/web-platform.md`), keep every sibling site (`rivermindpoker.com`, `hollerkey.com`, `fieldcadence.app`) untouched and healthy, verify ports before binding, and record every host change in `BUILD.md`.

**When blocked,** work on another ready prerequisite within the current phase, or record exactly what is needed to proceed, and stop only at an owner gate or genuine blocker.

## 4. Git

- **`main` only.** Never create branches, worktrees, or pull requests, and never force-push.
- **Commit** verified work to `main` when a step or coherent unit is done, or when the owner asks. Never make a separate commit just to claim a step: commit code, `BUILD.md` updates, and any history moves together.
- **Testing in two tiers, scoped to changed areas:**
  - **While working on a step:** run only what the change touches — affected `cargo test` targets, `pnpm check`, affected Vitest specs, or affected Chromium Playwright specs (`pnpm e2e e2e/<file> --project chromium`).
  - **Once per session, before pushing:** run the local gate for every area changed in this session:
    - **Rust (`engine/`, `cli/`, `server/`, `wasm/`, `Cargo.toml`):**
      `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --release --workspace --locked`
      (plus `FELTPREP_TEST_DATABASE_URL=... cargo test --release -p feltprep-server --locked` once `server/` exists, and benchmark/cross-check verification when engine math or hot loops change).
    - **Web (`web/`):**
      `pnpm check && pnpm lint && pnpm test && pnpm build` and `pnpm e2e --project chromium --project chromium-phone` (plus `pnpm visual` when styles/markup change, once configured).
    - **Deploy / CI (`deploy/`, `.github/`):** `shellcheck` on changed shell scripts, `python3 -m pytest` on `.github/ci-changes.py` tests, `actionlint` if installed.
    - **Docs / prose only (`BUILD.md`, `AGENTS.md`, `README.md`, `docs/` prose, `licenses/`):** no test suite required.
    Fix failures forward with a new commit before pushing.
  - **Other browsers are CI's.** Run Firefox or WebKit locally only for browser-specific changes or to reproduce a CI failure.
- **Before committing:** run `git status` to confirm no stray files, build artifacts, or secrets are staged; stage explicit paths (`git commit -- <paths>`) when sharing a checkout.
- **Messages:** short imperative summary line, then a concise body explaining what changed and why, naming the `BUILD.md` step (`P1.2`) when applicable.
- **No AI attribution** (see the top of this file).

## 5. Parallel sessions and background runs

- **Expect parallel work on this Mac.** Other projects (`rivermind-poker`, `hollerkey`) may run Playwright, Xcode, or Rust training jobs on the same machine. Check `pgrep -fl 'playwright|cargo|solver|xcodebuild'` and the load average before starting heavy benchmarks or browser suites.
- **Heavy local benchmarks and flop solves** run at `nice -n 19` so the machine stays responsive. Always record system load average alongside timing measurements, and never record a benchmark taken under heavy background contention as a baseline.
- **Don't rebuild `web/build` while Playwright is running**, yours or another session's.
- **Disjoint parallel tracks:** Once Phase 0 is done, Rust backend/engine work (`engine/`, `server/`, `cli/`) and Svelte frontend work (`web/`) can proceed in parallel on disjoint files so long as API contract changes (`docs/api.md`, shared DTO types) land cleanly before consumers depend on them. Stage explicit paths only.

## 6. Stack and layout

FeltPrep runs on **Rust `1.99.1`** (`engine`, `cli`, `server` on Axum + Tokio + Rayon + SQLx, `wasm`), **PostgreSQL 18**, **SvelteKit 3 · Svelte 5 · strict TypeScript 6 · Tailwind CSS 4** (`@sveltejs/adapter-static`), and **Caddy** on `ubuntu-vm`. There is **no Python** in the serving or build stack (only `.github/ci-changes.py` / `deploy/ci-status.py` ops helpers matching sibling repos).

| Layer | Service / Location |
| --- | --- |
| Solver engine | `engine/` — Pure Rust vector-form DCFR, exact card removal, 7-card evaluator, ICM, suit isomorphism, node locking, best-response exploitability, shared query layer, `.fpsol` binary archive |
| CLI | `cli/` (`solver` binary) — `solve`, `show`, `bench`, `crosscheck` |
| Solver API server | `server/` (`feltprep-api`, `127.0.0.1:4326`) — Axum HTTP + SSE progress streaming, memory preflight, bounded Rayon solve queue, PostgreSQL 18 metadata, `.fpsol` storage, LRU `SolutionView` cache |
| Web studio | `web/` — SvelteKit 3 + Svelte 5 + TypeScript 6 + Tailwind CSS 4 static bundle served directly by Caddy on `ubuntu-vm` (or `--static-dir` in local/Docker runs) |
| Database | PostgreSQL 18 (`feltprep` / `app` schema) with SQLx migrations (`server/migrations/`) |
| Reference solvers | `reference/gtopen/` (GTOpen Apache-2.0 cross-check solver & feature reference) and `reference/postflop-*` (upstream Next.js workbench/site/docs reference) |
| Hosting | `ubuntu-vm`, Caddy HTTPS + static file serving + `/api/*` reverse proxy to `feltprep-api` systemd unit; plus turnkey Docker Compose kit in `deploy/docker/` |

**Where new code goes:**

- Core poker math, tree building, CFR/PCFR+, best-response exploitability, ICM, suit isomorphism, hand classification, blocker/equity/runout calculations, and `.fpsol`/JSON serialization: **`engine/src/`**. Keep `engine` free of HTTP/async/database dependencies so CLI, server, benchmarks, and WASM share one pure, fast, deterministic library.
- HTTP/SSE API, job queue, memory guardrails, PostgreSQL 18 persistence, LRU cache, and rate limiting: **`server/src/`** (lands at `P1.1`).
- CLI workflows (`solve`, `show`, `bench`, `crosscheck`): **`cli/src/`**.
- Svelte 5 workbench, Range Editor, Node Lock UI, Compare view, Reports view, Train view, visual kit, and Playwright E2E tests: **`web/`** (lands at `P0.4`).
- Never edit files inside **`reference/gtopen/`** or **`reference/postflop-*`** — treat `reference/` as read-only upstream reference material. When adapting ideas or code from `reference/gtopen/` into FeltPrep crates, follow Apache-2.0 attribution terms and record them in `licenses/`.

**Target repository layout:**

```text
feltprep/
├── AGENTS.md, BUILD.md, CONTRIBUTING.md, README.md
├── Cargo.toml, Cargo.lock, rust-toolchain.toml, rustfmt.toml
├── LICENSE, licenses/              MIT (postflop), Apache-2.0 (GTOpen), browser-packages.txt
├── engine/                         Pure Rust postflop solver library
│   ├── src/                        cards, range, evaluator, tree, config, terminal, game,
│   │                               cfr, br, nlhe, icm, iso, solution, query, binary (P0.3)
│   ├── tests/                      fingerprint.rs, locking.rs, milestone4.rs
│   └── examples/                   bench_eval.rs, solve_flop.rs, multiway_spike.rs, configs/
├── cli/                            `solver` CLI binary (solve, show, bench, crosscheck)
├── server/                         `feltprep-api` Rust server (Axum, Tokio, SQLx, SSE, LRU cache; P1.1)
│   ├── src/                        routes, jobs, store, cache, security, config
│   └── migrations/                 PostgreSQL 18 SQL migrations (never edit an applied migration)
├── wasm/                           Upstream WASM bindings (kept compatible via engine::query)
├── web/                            SvelteKit 3 + Svelte 5 + TypeScript 6 + Tailwind CSS 4 studio (P0.4)
│   ├── src/routes/                 Workbench (/), /library, /reports, /train, /style, public SSR/prerender pages
│   ├── src/lib/solver/             API client, SSE progress store, 13×13 grid math, range parser, overlays
│   ├── src/lib/components/         StrategyGrid, ComboPanel, RunoutMatrix, ActionBreadcrumb, RangeEditor, LockPanel
│   ├── src/styles/                 theme.css, kit.css
│   ├── src/lib/art/, static/       Generated 4-color SVG deck & icons (`pnpm art`; never edit by hand)
│   ├── scripts/                    art/, check-inline-code.js, third-party.js (`pnpm notices`)
│   └── e2e/                        Playwright tests (Chromium, Firefox, WebKit; desktop + phone) & *.live.ts
├── benchmarks/                     Canonical river/turn/flop spot TOML configs (P0.2)
├── solutions/examples/             Curated pre-solved `.fpsol` example spots shipped with the app (P1.3)
├── deploy/                         feltprep-api.service, feltprep.com.caddy, setup-database.sh,
│                                   update.sh, smoke.sh, restore-drill.sh, load-test.sh, docker/
├── docs/                           roadmap.md, build-history.md, benchmarks.md, api.md, design.md,
│                                   engine.md, self-hosting.md, security-review.md, screenshots/
├── reference/                      Read-only upstream references (excluded from root Cargo workspace)
│   ├── README.md                   Exact commits, licenses, and usage guide
│   ├── gtopen/                     MatthewPDingle/GTOpen @ 5983432 (Apache-2.0)
│   ├── postflop-web/               Upstream ucsandman/postflop Next.js workbench
│   ├── postflop-site/              Upstream ucsandman/postflop marketing site
│   └── postflop-docs/              Upstream DECISIONS.md, ERRORS.md, tournament-plan.md, README.md
└── artifacts/                      Ignored by Git: scratch solves, profiles, captures, temp outputs
```

## 7. Commands

### Rust engine, CLI, and server

From the repository root, using Rust `1.99.1` (`rust-toolchain.toml`) and `Cargo.lock` (always pass `--locked`):

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release --workspace --locked
cargo build --release --workspace --locked

# Heavyweight engine checks (run explicitly at nice -n 19):
nice -n 19 cargo test -p engine --release --locked verify_1m -- --ignored --nocapture
nice -n 19 cargo test -p engine --release --locked milestone4 -- --ignored --nocapture
nice -n 19 cargo run -p engine --release --locked --example bench_eval
nice -n 19 cargo run -p engine --release --locked --example solve_flop -- engine/examples/configs/milestone4.toml 400

# CLI solve & inspect:
cargo run -p solver-cli --release --locked -- solve --config web-fixture.toml --report-every 100 --out artifacts/turn.json
cargo run -p solver-cli --release --locked -- show --solution artifacts/turn.json --line ""

# Independent GTOpen reference solver (excluded from root workspace; P5.1):
cargo build --release --manifest-path reference/gtopen/Cargo.toml -p solver --bin solve-cli
```

Once `server/` lands (`P1.1`):

```sh
FELTPREP_TEST_DATABASE_URL=postgres://... cargo test --release -p feltprep-server --locked
DATABASE_URL=postgres://... FELTPREP_DATA_DIR=./artifacts/data cargo run -p feltprep-server --release --locked
```

### Web (from `P0.4` onward)

From `web/`, using Node `26.13.1` (`web/.node-version`) and pnpm `12.18.0` (`packageManager`):

```sh
pnpm install --frozen-lockfile
pnpm check && pnpm lint && pnpm test && pnpm build
pnpm format                       # satisfies Prettier half of pnpm lint
pnpm art                          # regenerates 4-color SVG card deck & icons
pnpm notices                      # updates licenses/browser-packages.txt (P6.3)
pnpm e2e                          # Chromium, Firefox, WebKit (desktop + phone)
pnpm e2e e2e/<file> --project chromium --project chromium-phone   # fast inner-loop tier
pnpm e2e:live                     # against https://feltprep.com (or LIVE_URL)
```

## 8. Conventions and invariants

### Solver math and engine invariants (`engine/`)

These invariants are hard-won (several directly from `reference/postflop-docs/DECISIONS.md` and `ERRORS.md`); never regress a single one:

- **EV aggregation uses `combo_ev_weights`, NEVER bare reach.** A hand class’s average EV over its live combos MUST weight each combo `i` by `reach[i] * compatible_opponent_mass[i]` (`combo_ev_weights`), not `reach[i]` alone. On wet/paired boards, bare reach distorts cell EVs, best actions, and regrets because combos block different fractions of the opponent’s range. Every EV aggregation test MUST include ≥2 combos with different compatible masses in the same 13×13 cell.
- **Zero compatible opponent mass → `NaN`, never `0.0`.** A combo facing zero compatible opponent mass at a node has an undefined EV (`f32::NAN`, serialized as `null` in JSON), rendered blank in the UI — never `0.0` (which falsely claims break-even).
- **Conditional chance weights (`1 / (unseen - 4)`).** Every compatible pair holds 4 non-board cards, so conditional deal weights give every compatible pair exactly 1 unit of runout mass at every chance depth (`immortal_royal_is_worth_half_the_pot_at_every_chance_depth`). Never change this to `1 / unseen`.
- **Exploitability vs NashConv honesty.** Under ChipEV (`payoff_unit == "chips"`), the game is zero-sum (or constant-sum under rake) and `BR_0 + BR_1` is exploitability. Under Tournament ICM (`payoff_unit == "cste"`), equity leaks to or drains from the frozen field, so the game is general-sum: report **NashConv** (`gain[0] + gain[1]`) and per-player unilateral gain, and NEVER label it "exploitability" or claim zero guarantees a minimum EV.
- **Node lock renormalization threshold (`1e-6`).** `NodeLock::expand` accepts columns within `LOCK_TOL` (`1e-3`) and renormalizes only columns off by more than `1e-6` — never unconditionally, or converged strategies shift last-ulp bits and break `a_lock_on_every_node_reproduces_the_profile_exactly`.
- **Node lock provenance.** Every lock created in the UI or API carries a normalized spot fingerprint (board, ranges, pot, effective stack, sizings, rake, tournament block). Editing any spot parameter flags/invalidates stale locks before solving so a lock can never silently freeze the wrong strategy on a modified tree.
- **Deterministic parallelism.** Parallel traversal across chance nodes uses parallel-map / sequential-reduce in ascending card order with disjoint storage writes, guaranteeing bit-identical results across thread counts. Never introduce unordered floating-point atomics or non-deterministic reductions into CPU CFR or BR walks.
- **Structure guard on every loaded solution.** Both JSON v1/v2/v3 and `.fpsol` loaders rebuild the deterministic `GameTree` from the embedded `SolveConfig` and verify total node count, per-node player, action count, combo count, and locked distributions before exposing any strategy. Fail loudly on mismatch; never silently serve mismatched arrays.
- **Keep `fingerprint.rs` green.** `engine/tests/fingerprint.rs` pins exact outputs for Kuhn, AKQ, milestone 3 river, and small flop (`f32` and `i16`). Never modify fingerprint hashes silently; any deliberate algorithmic change must be documented with exploitability and GTOpen cross-check evidence.
- **All-in threshold units when cross-checking GTOpen.** FeltPrep (`engine::config::SolveConfig`) uses **percent** (`67.0` = 67%); GTOpen CLI `SpotConfig` uses a **fraction** (`0.67`) while GTOpen HTTP uses percent (`67`). Always convert explicitly in cross-check harnesses and never assume unit auto-detection.

### Rust API server & PostgreSQL 18 (`server/`)

- **Dedicated Rayon pool for solving.** Never run CPU-bound CFR iterations or best-response walks on Tokio’s async runtime threads or share an unbounded global Rayon pool with HTTP handlers; route solves through a dedicated bounded Rayon pool configured by `FELTPREP_THREADS`.
- **Two explicit deployment modes (`FELTPREP_MODE=hosted|selfhost`, D-14).** Under `hosted` (`feltprep.com`), enforce authentication AND active subscription (or `owner` role via `FELTPREP_OWNER_EMAILS`) on every solve, preflight, resume, exploit preview, aggregate report, and private library mutation — **never allow unauthenticated or public visitor solves**. Unauthenticated hosted visitors may read only `/healthz`, `/api/v1/config`, auth/pricing routes, and bundled `is_featured = true` examples. Under `selfhost`, omit the subscription wall so MIT self-hosters run freely.
- **Strict per-user resource isolation.** Every private solution, job, SSE progress stream, export, and report checks `row.user_id == session.user_id` and returns `404` on mismatch so IDs never leak across accounts.
- **Auth & billing hygiene (`P1.4`, `P2.6`).** Store session tokens and email OTP/magic-link tokens strictly as SHA-256 hashes (never plaintext in PostgreSQL), set `fp_session` cookies `HttpOnly`, `SameSite=Lax`, `Secure` outside loopback, validate Google OAuth PKCE + `state` + `nonce` + `email_verified`, verify Stripe webhook `Stripe-Signature` HMAC-SHA256 with replay-window enforcement and idempotent DB updates, and never leak whether an email exists during login initiation.
- **Stripe scheduled cancellations use `cancel_at`.** Flexible billing mode (current API versions, every Customer Portal cancellation) sets `cancel_at` to the period end and leaves `cancel_at_period_end` `false`. Read both (`routes::billing::scheduled_cancellation`); never key "cancels on" UI off the boolean alone.
- **Preflight before allocation.** Every `POST /api/v1/solves` runs `tree_stats` first and rejects any tree exceeding `FELTPREP_MAX_SOLVE_MEM_MB` with HTTP `422` and exact byte breakdown before allocating solver arrays.
- **Atomic `.fpsol` writes.** Write `.fpsol` files to a temporary sibling file in `FELTPREP_DATA_DIR/solutions/`, `sync_all`, and atomically `rename` before committing the PostgreSQL metadata row (or mark ready inside a transaction), so a crash never leaves a corrupt partial archive.
- **Expand-and-contract SQL migrations.** Never edit an applied migration in `server/migrations/`. Keep table names unqualified (they live in `app` schema via `search_path` on `ubuntu-vm`).
- **Candidate checks are strictly read-only.** When `FELTPREP_CANDIDATE=1`, `feltprep-api` starts beside the live service against the same database and data dir: it must NEVER mutate job rows, delete expired solves, run migrations, or start background solves — only check DB connectivity, schema readiness, featured solution readability, and `/healthz`.
- **Safe error logging.** Log database and internal errors by error type/code, never raw connection strings or user IPs.

### Svelte 5 frontend, CSP, and design kit (`web/`)

- **Strict CSP, zero inline scripts/styles.** `pnpm build` runs `check-inline-code.js` and fails on any inline `<script>`, inline `<style>`, or `style="..."` attribute in rendered templates. Dynamic widths/colors in the 13×13 strategy grid MUST be rendered cleanly via `<svg>` `<rect>` elements (or pre-generated classes / Canvas), never inline `style="width: ...%"` attributes! (SVG presentation attributes like `width`, `height`, `x`, `fill` are NOT inline CSS styles and keep `style-src 'self'` 100% strict!)
- **Svelte 5 runes hygiene.** Build `#each` collections in `<script>` using `$derived`, never inline `Array.from(...)` inside templates. Never name a component variable `state` (collides with `$state`). Use `$app/paths`'s `resolve()` on internal links.
- **Tabular numerals everywhere.** Every frequency, EV, equity, EQR, pot, stack, exploitability, and timer readout uses `tabular-nums` so columns never jitter during live solving or hover transitions.
- **Zero looping `transform` animations.** Infinite animations may change color, opacity, or box-shadow glow only — never element coordinates (protects touch/click targets and Playwright click stability). Respect `prefers-reduced-motion`.
- **WCAG 2.2 AA contrast enforced in tests.** Dim secondary/zero-reach text using verified high-contrast palette tokens in `theme.css`, never raw `opacity` hacks that fail axe contrast checks. Name ARIA groups with `aria-label`, never `aria-labelledby` (avoids Firefox Playwright crashes).
- **Never edit generated art by hand.** Modify generators under `web/scripts/art/`, run `pnpm art`, and commit both source and generated SVGs/icons.

## 9. Testing pitfalls

- **Release mode for solver tests.** Debug-mode CFR is 10–30× slower; always run `cargo test --release --workspace --locked` for full engine tests (a quick `cargo test -p engine --lib cards::` in debug is fine for tiny pure unit edits).
- **Pre-`P0.4` Rust `1.99.1` clippy/rustfmt baseline.** Untouched upstream files from `ucsandman/postflop` carry 7 newer Rust `1.99.1` clippy style lints (`engine/src/{cards,config,evaluator,icm}.rs`) and pre-`rustfmt.toml` wrapping; `P0.4` cleans them up before enabling strict `cargo fmt --check` and `cargo clippy -- -D warnings` in CI. Keep all *new* Rust code warning-free and formatted from day one.
- **EV aggregation tests need asymmetric combo weights.** Always test 13×13 EV/regret/equity aggregation with ≥2 combos in one cell that have different `combo_ev_weights` (e.g., one combo blocking villain’s nuts, one unblocked), or bare-reach bugs slip through undetected (`reference/postflop-docs/ERRORS.md`).
- **Playwright file args come before `--project`.** Write `pnpm e2e e2e/workbench.e2e.ts --project chromium`, never `--project chromium e2e/workbench.e2e.ts`.
- **SSE streams in Playwright / Axum tests.** Flush initial SSE headers/events immediately and send periodic keepalives; close EventSource cleanly on route teardown so Chromium/WebKit don't hang waiting for idle connections.
- **Bound every wait by wall-clock time, not ticks.** Never wait solely on event-loop turns or tight poll loops without a timeout.
- **Test DB isolation.** `FELTPREP_TEST_DATABASE_URL` must point to a disposable database whose name contains `test` (guarded in code so tests refuse to touch a production database). Clean up temp `.fpsol` directories via `tempfile::TempDir`.
- **Server tests need PostgreSQL.** `server/tests/api.rs` skips (and passes) when `FELTPREP_TEST_DATABASE_URL` is unset, so always set it locally: `createdb feltprep_test`, then `FELTPREP_TEST_DATABASE_URL=postgres://localhost/feltprep_test cargo test --release -p feltprep-server --locked`. Each test runs in its own throwaway schema; CI sets the variable via a `postgres:18` service.
- **sqlx 0.9 accepts only literal SQL.** `sqlx::query(&format!(...))` does not compile. Build shared column lists with `concat!` macros (see `select_jobs!` in `server/src/routes/solves.rs`); reserve `sqlx::AssertSqlSafe` for identifiers that never come from a request (test schema names).
- **Caddy CSP 304 trap.** If serving static HTML behind Caddy, ensure CSP headers are consistent across `200` and `304` responses (or embedded deterministically) and verified in `pnpm e2e:live` across hard reload and cached reload!

## 10. The live server

`https://feltprep.com` will run on the owner’s `ubuntu-vm` (DNS already configured) under `/home/sawyer/github/ubuntu-vm-backup/docs/web-platform.md` (which wins over this file where they differ). Provisioning and first deploy happen at `P2.5`.

- **Ports (verify free with `ss -tlnp` at `P2.5`):**
  - `feltprep-api`: `127.0.0.1:4326` (sibling services: `4320` rivermind-poker-web, `4322` fieldcadence, `4323` rivermind-poker-voice, `4324` hollerkey-web, `4325` hollerkey-voice).
  - Release candidate checks: `127.0.0.1:4400-4499` (ephemeral).
- **Release layout & zero-disruption deploys (`deploy/update.sh`):**
  - Stages releases under `/srv/feltprep.com/<UTC>-<sha12>/` containing `bin/feltprep-api` and `web/` (static SvelteKit build).
  - Built from `git archive` of `origin/main` as `sawyer`, wrapped in `with-deploy-lock`, verifying candidate `feltprep-api` on `4400-4499` (`FELTPREP_CANDIDATE=1`) before flipping `current`.
  - **UI-only deploys never restart `feltprep-api`:** Caddy serves `/srv/feltprep.com/current/web/` directly, so `update.sh` restarts `feltprep-api.service` ONLY when `bin/feltprep-api`, `server/migrations/`, or `deploy/feltprep-api.service` changed. Never roll `current` back; fix forward.
- **Database & storage:** PostgreSQL 18 (`feltprep` and `feltprep_test`, `app` schema, set up by idempotent `deploy/setup-database.sh`); credentials in root-only `/etc/web-apps/feltprep/{api,migration,test}.env`; `.fpsol` binary archives in `/var/lib/feltprep/solutions/`.
- **Host access & shared-host rules:** Run host administration as `ssh root@ubuntu-vm` (`sawyer` has no passwordless `sudo`; Tailscale SSH may prompt). Run `git` on the host as `sawyer`. Always take `with-deploy-lock` around shared-state changes, update Caddy only via `caddy-apply`, set `COPYFILE_DISABLE=1` when copying files from macOS, register release layout & `/var/lib/feltprep/` in `ubuntu-vm-backup`, and never touch another site's files or ports.

## 11. Security baseline

- Every client request is untrusted: validate `SolveConfig`, range lengths, board cards, tree memory preflight, and JSON/binary upload sizes strictly before allocating memory or writing disk.
- Under `FELTPREP_MODE=hosted`, **zero unauthenticated solves** (D-14): gate every compute and private-storage endpoint behind verified `fp_session` cookies (issued solely via Google OAuth 2.0 / OIDC) + active subscription or super-admin `owner` role (`FELTPREP_OWNER_EMAILS=stephenvsawyer@gmail.com`); gate `/api/v1/admin/*` strictly behind `RequireOwner` (`401`/`403`); scope all private resources by `user_id` returning `404` across users.
- Store session tokens strictly as SHA-256 hashes; validate Google OAuth PKCE (`S256`), signed `state`, `nonce`, JWKS signatures, and `email_verified`; verify Stripe webhook `Stripe-Signature` HMAC-SHA256 and timestamp window on raw request bytes before parsing JSON.
- Reject unsafe HTTP methods (`POST`/`PATCH`/`DELETE`) from foreign `Origin` headers (`403`), exempting only `/api/v1/billing/webhook` (authenticated by Stripe HMAC signature).
- Rate-limit auth endpoints, solve submissions, preflights, imports, and API reads at both Caddy and `feltprep-api` (keyed by hashed IPv4 / IPv6 `/64` prefix; never log raw client IPs).
- Enforce strict memory (`FELTPREP_MAX_SOLVE_MEM_MB`), concurrency (`FELTPREP_MAX_CONCURRENT_SOLVES`), iteration, and per-user disk-storage caps (super-admin `owner` bypasses per-user storage quota while global checkpoint/RAM caps still protect `ubuntu-vm`) so no request can OOM or fill disk on `ubuntu-vm`.
- Enforce strict CSP (`default-src 'self'`, `script-src 'self'`, `style-src 'self'`, `img-src 'self' data:`, `connect-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`), `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Permissions-Policy: camera=(), microphone=(), geolocation=()`.
- Solution import endpoints strictly validate file size, zstd decompression output cap (prevent zip-bomb OOM), and `Solution::validate_structure()` before persisting; solution IDs are opaque UUIDs/slugs (never user-supplied filesystem paths).
- Secrets (Google OAuth client secret, Stripe secret & webhook signing secret, session signing secret, DB credentials) never enter Git; they live solely in root-only `/etc/web-apps/feltprep/*.env` or untracked local `.env`.

## 12. Repository boundaries

- Keep FeltPrep’s independent Git history rooted at its upstream source snapshot (`ucsandman/postflop@5fc7ee3`), preserving the **MIT License** (`LICENSE`, D-13) and its MIT copyright (`Copyright (c) 2026 Wes Sander`).
- Preserve `reference/gtopen/LICENSE` (Apache-2.0) and `licenses/GTOpen-Apache-2.0.txt`. Whenever code or algorithms are adapted from `reference/gtopen/`, comply fully with Apache-2.0 §4 (preserve copyright/license notices and add prominent change notices in modified files) and record provenance in `licenses/`.
- Never add any third-party crate, npm package, font, art asset, or dataset without recording its exact pinned version and license in `licenses/` (client packages tracked automatically by `pnpm notices` in `licenses/browser-packages.txt` from `P6.3`).
- Keep generated scratch solves, profiles, flamegraphs, local DB dumps, and build outputs under `artifacts/` and `target/` / `web/build/`, out of Git.

## 13. Documentation

| File | What belongs there |
| --- | --- |
| [BUILD.md](BUILD.md) | Phases, steps, acceptance criteria, evidence, settled decisions (`D-n`), open questions (`Q-n`), handoff log |
| [docs/build-history.md](docs/build-history.md) | Finished steps, closed phases, and older handoffs moved verbatim from `BUILD.md`. **Do not read** during normal work; paste newest first at its marker line |
| [docs/roadmap.md](docs/roadmap.md) | High-level vision, architecture rationale, and phase ordering |
| [docs/benchmarks.md](docs/benchmarks.md) | Reproducible river/turn/flop solve times, peak RSS, `.fpsol` size/load figures, and GTOpen cross-check tables (created at `P0.2`) |
| [docs/api.md](docs/api.md) | HTTP + SSE API contract, DTO schemas, error codes, and `.fpsol` binary format spec (created at `P1.1`) |
| [docs/design.md](docs/design.md) | Visual tokens, 4-color card deck, 13×13 grid rendering rules, contrast proof, and keyboard shortcuts (created at `P0.4`) |
| [docs/engine.md](docs/engine.md) | Engine architecture, DCFR/PCFR+, suit isomorphism, ICM, node locking, and canonical flop subsets (created as engine evolves) |
| [docs/self-hosting.md](docs/self-hosting.md) | Docker Compose and bare-metal Linux systemd + Caddy deployment guide (created at `P6.1`) |
| [docs/security-review.md](docs/security-review.md) | Security audit findings, CSP/rate-limit verification, and upload/memory hardening (created at `P6.3`) |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Local development setup, PostgreSQL setup, testing, benchmarking, and deploy procedures (created with `P0.4`–`P2.5`) |
| [reference/README.md](reference/README.md) | Provenance, commits, licenses, and usage guide for `reference/gtopen/` and `reference/postflop-*` |
| This file (`AGENTS.md`) | Durable conventions, verified commands, invariants, and recurring pitfalls |

Write plainly, in short sentences. Update this file when you establish a durable convention, verified command, or recurring pitfall; put session status and temporary workarounds in `BUILD.md`.

## 14. Toolchain

Pin every version exact (`rust-toolchain.toml`, `Cargo.lock` with `--locked`, `web/.node-version`, `web/pnpm-workspace.yaml` with `saveExact: true` and `engineStrict: true`, `web/pnpm-lock.yaml` with `--frozen-lockfile`). Web baseline versions match the `ubuntu-vm` web platform contract:

| Tool | Version | Where pinned |
| --- | --- | --- |
| Rust (`rustc`, `cargo`, `clippy`, `rustfmt`) | `1.99.1` | `rust-toolchain.toml`, `Cargo.lock` (`--locked`) |
| Node.js (build & test only; not run in prod) | `26.13.1` | `web/.node-version`, `web/package.json` (`engines`) (from `P0.4`) |
| pnpm | `12.18.0` | `web/package.json` (`packageManager`), `web/pnpm-workspace.yaml` (from `P0.4`) |
| SvelteKit, Svelte | `3.4.0`, `5.58.1` | `web/package.json`, with `@sveltejs/adapter-static` (from `P0.4`) |
| Tailwind CSS | `4.3.5` | `web/package.json` (`@tailwindcss/vite`) (from `P0.4`) |
| TypeScript, Vite, Vitest | `6.0.3`, `8.3.8`, `5.1.1` | `web/package.json` (from `P0.4`) |
| Playwright, `@axe-core/playwright` | `1.65.1`, `4.14.1` | `web/package.json` (Chromium, Firefox, WebKit; from `P0.4`) |
| PostgreSQL | `18` | Host cluster on `ubuntu-vm`, `postgres:18` in CI & Docker Compose |
| Caddy | `2.x` | Host reverse proxy & static server on `ubuntu-vm`, Docker Compose kit |

Look up current documentation rather than relying on memory ([section 15](#15-context7-documentation-lookup)).

## 15. Context7 documentation lookup

Use Context7 MCP whenever working with a library, framework, SDK, API, CLI tool, or platform service — including familiar ones (Svelte 5 runes, SvelteKit 3, Tailwind CSS 4, Axum, Tokio, SQLx, Rayon, Playwright, Caddy). Prefer Context7 to web search for library docs. Skip it for pure poker math or codebase-internal refactoring.

1. Call `resolve-library-id` with the library name and topic unless an exact `/org/project` ID is known.
2. Select the best match by exact name, description relevance, source reputation (High/Medium), and benchmark score.
3. Call `query-docs` with a specific question; query distinct concepts separately.
4. Implement and answer directly from the fetched documentation.
