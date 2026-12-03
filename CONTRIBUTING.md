# Contributing to FeltPrep

Thank you for your interest in contributing to FeltPrep. Read [`AGENTS.md`](AGENTS.md) for full invariants and engineering conventions, and [`BUILD.md`](BUILD.md) for current priorities.

## Prerequisites & Pinned Toolchain

FeltPrep pins every toolchain and dependency exact:

- **Rust `1.99.1`** (selected automatically via [`rust-toolchain.toml`](rust-toolchain.toml); always pass `--locked` to `cargo`)
- **PostgreSQL 18** (for `feltprep-api` local runs and server integration tests)
- **Node.js `26.13.1`** (`web/.node-version`) and **pnpm `12.18.0`** (`web/package.json`, `pnpm install --frozen-lockfile`)

## Local Development Setup

### 1. Rust solver engine, CLI, and server

```sh
# Create local development & test databases
createdb feltprep
createdb feltprep_test

# Run formatting, clippy, and the full release workspace test suite
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
FELTPREP_TEST_DATABASE_URL=postgres://localhost/feltprep_test \
  cargo test --release --workspace --locked

# Verify deterministic sequential / no-default-features fingerprints
cargo test --release -p engine --no-default-features --locked --test fingerprint
```

Start the API server locally in open `selfhost` mode (auto-applies PostgreSQL 18 migrations and seeds curated `.fpsol` examples on boot):

```sh
DATABASE_URL=postgres://localhost/feltprep \
  FELTPREP_DATA_DIR=./artifacts/data \
  cargo run -p feltprep-server --release --locked -- serve --static-dir web/build
```

### 2. Svelte 5 web studio (`web/`)

```sh
cd web
pnpm install --frozen-lockfile
pnpm dev          # proxies /api and /healthz to 127.0.0.1:4326
```

Run the full web verification suite before pushing:

```sh
cd web
pnpm check && pnpm lint && pnpm test && pnpm build
pnpm e2e --project chromium --project chromium-phone
```

If you change art generators under `web/scripts/art/`, run `pnpm art`. If you add or update any browser dependency in `web/package.json`, run `pnpm notices` so `licenses/browser-packages.txt` and `web/static/third-party-notices.txt` stay in sync (otherwise `pnpm build` fails).

## Benchmarks & GTOpen Cross-Checks

Run heavy benchmarks at `nice -n 19` and record measurements in [`docs/benchmarks.md`](docs/benchmarks.md):

```sh
# 1M-hand evaluator oracle & 10M-hand throughput
nice -n 19 cargo test -p engine --release --locked verify_1m -- --ignored --nocapture
nice -n 19 cargo run -p engine --release --locked --example bench_eval

# Canonical river / turn / flop spots
nice -n 19 cargo run -p solver-cli --release --locked -- bench --config benchmarks/spots/turn-srp.toml

# Independent GTOpen cross-check suite (requires building reference/gtopen once)
cargo build --release --manifest-path reference/gtopen/Cargo.toml -p solver --bin solve-cli
nice -n 19 cargo run -p solver-cli --release --locked -- crosscheck --all
```

## Non-Negotiable Invariants

- **Measured, never asserted (`D-1`):** Exploitability (ChipEV) and NashConv (Tournament ICM `cste`) must always come from `engine::br`. Never report regret magnitude as convergence.
- **Exact `combo_ev_weights`:** 13×13 cell EV/equity/regret aggregation weights each combo by `reach[i] * compatible_opponent_mass[i]`, never bare reach; zero compatible opponent mass yields `NaN` (`null`), never `0.0`.
- **Deterministic parallelism & fingerprints:** Keep `engine/tests/fingerprint.rs` green across thread counts and `--no-default-features`.
- **Strict CSP & WCAG 2.2 AA:** Zero inline `<script>`, zero inline `<style>`, zero `style="..."` attributes (`pnpm build` enforces `check-inline-code.js`), and zero `@axe-core/playwright` violations across desktop and mobile.
- **Licensing & attribution:** FeltPrep is MIT-licensed ([`LICENSE`](LICENSE)). Keep upstream `ucsandman/postflop` (MIT) and `MatthewPDingle/GTOpen` (Apache-2.0) notices intact under [`licenses/`](licenses/), and record any added crate or package license.

## Production Deploys (`ubuntu-vm`)

Deploys run fix-forward from `origin/main` via [`deploy/update.sh`](deploy/update.sh) inside `with-deploy-lock`, verifying a read-only `FELTPREP_CANDIDATE=1` server before cutover and skipping service restarts on UI-only releases so active solves are never interrupted. See [`docs/self-hosting.md`](docs/self-hosting.md) for Docker Compose and bare-metal Linux deployment procedures.
