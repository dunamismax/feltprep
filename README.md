<div align="center">

# FeltPrep

**A self-hosted no-limit Texas hold’em GTO solver and study app — native multi-threaded Rust engine on the server, clean Svelte 5 and TypeScript studio in the browser, with every exploitability figure measured rather than asserted.**

### [feltprep.com](https://feltprep.com) *(live)*

[Self-Hosting Guide](docs/self-hosting.md) &middot;
[Benchmarks & Cross-Checks](docs/benchmarks.md) &middot;
[API & `.fpsol` Spec](docs/api.md) &middot;
[Security Review](docs/security-review.md) &middot;
[Contributing](CONTRIBUTING.md)

Open source (MIT) &middot; Free to self-host &middot; Native Rust engine &middot; Svelte 5 studio &middot; Zero trackers

</div>

---

## Tour of the Studio

![FeltPrep Workbench — 13x13 strategy grid, 4-color board cards, and combo inspector](docs/screenshots/01-workbench-grid-combos.png)

<details>
<summary><strong>More screenshots: Custom Spot Setup &amp; Range Editor, Node Locking &amp; Max-Exploit, Side-by-Side Compare, Aggregate Flop Reports</strong></summary>

### Custom Spot Setup & Studio Range Editor
![Custom Spot Setup with 13x13 Studio Range Editor and exact memory preflight](docs/screenshots/02-setup-range-editor.png)

### Interactive Node Locking & Instant Max-Exploit Best Response
![Interactive Node Locking studio with instant Max-Exploit Best Response preview](docs/screenshots/03-node-locking-exploit.png)

### Synchronized Side-by-Side Compare
![Synchronized Side-by-Side Comparison with action frequency shifts and dual 13x13 grids](docs/screenshots/04-side-by-side-compare.png)

### Aggregate Flop Reports
![Aggregate Flop Reports across multiple board textures with weighted exploitability and strategy breakdown](docs/screenshots/05-aggregate-flop-reports.png)

</details>

## What FeltPrep is

FeltPrep is an **MIT-licensed** heads-up no-limit Texas hold’em postflop solver and study workbench designed to run natively on your own hardware or as a hosted subscription service at [feltprep.com](https://feltprep.com), pairing a multi-threaded Rust engine with a fast, tactile, keyboard-first web interface.

- **Opens straight into study.** Opening `feltprep.com` loads a curated pre-solved spot ready to explore on first paint with zero login wall.
- **Clear visual hierarchy.** The 4-color code-drawn board cards and interactive action history sit directly above a 13×13 strategy grid with Strategy, EV, EV Loss, Equity, and EQR overlays.
- **Deep combo, blocker & runout inspection.** Click any hand class (`AKs`, `QJo`, `88`) to see every individual suit combo (`AhKh`, `AsKs`, …), exact per-action EVs (weighted strictly by `reach × compatible opponent mass`), made-hand & equity distributions, single-card blocker impact, and a 52-card runout matrix showing how strategies and EVs shift across every turn and river card.
- **One-screen custom spot setup.** Paint or paste ranges in a studio Range Editor with built-in presets, pick any river, turn, or flop board, configure pot, stack, optional rake or exact Malmuth-Harville Tournament ICM, choose bet-size presets (with full per-street bet/raise/donk controls when needed), and check an exact RAM & node-count preflight before solving.
- **Server-native Rust engine with live exploitability & cancel.** Multi-threaded Discounted CFR (plus CFR+ and PCFR+) with suit isomorphism runs natively on the server, streaming live **measured exploitability** (or **NashConv** for general-sum tournament ICM) from an independent parallel best-response calculator, with instant Cancel and Solve Deeper.
- **Save and reopen instantaneously.** Solutions persist in compact zstd-compressed, SHA-256-verified binary archives (`.fpsol`) indexed in PostgreSQL 18 for millisecond reopening, with lossless import/export compatibility with `ucsandman/postflop` JSON v1/v2/v3.
- **Built for real study.** Interactive node locking with instant max-exploit best-response previews, synchronized side-by-side comparisons (ranges, sizings, locks, rake, or ChipEV vs ICM), reach-weighted practice drills, and crash-resumable aggregate flop reports across canonical flop subsets (25 / 47 / 95 / 184 / 1,755 flops).
- **Self-host free, or subscribe on `feltprep.com`.** Anyone can clone this MIT-licensed repository and run FeltPrep freely on their own hardware (`FELTPREP_MODE=selfhost`). On the hosted `feltprep.com` site (`FELTPREP_MODE=hosted`), browsing curated pre-solved examples is open to everyone, while server-side solving and private saved libraries require Sign in with Google plus a paid subscription — zero public visitor solves run on the hosted server.

### What it is not

- Not a "trust me, it converged" black box: exploitability and NashConv are always measured by an independent best-response walk (`engine::br`), and quantized `i16` solves are explicitly badged.
- Not single-threaded browser WASM trying to cram flop trees into a tab: heavy solving runs in native multi-threaded Rust on your server.
- Zero third-party analytics, ads, external CDNs, or telemetry — ever.

## Quick start: Self-host with Docker Compose (MIT)

Run the complete FeltPrep stack (`feltprep-api`, Svelte 5 studio, PostgreSQL 18, and Caddy) on your own machine or server in `selfhost` mode (zero paywall, auto-migrated, curated examples seeded on boot):

```sh
git clone https://github.com/dunamismax/feltprep.git
cd feltprep/deploy/docker
cp .env.example .env
# Edit .env to set POSTGRES_PASSWORD and tune FELTPREP_THREADS / FELTPREP_MAX_SOLVE_MEM_MB
docker compose up -d --build
# Open http://localhost:8080
```

See [`docs/self-hosting.md`](docs/self-hosting.md) for bare-metal Linux (systemd + Caddy), RAM sizing, backups, and restore drills.

## Run from source (Rust CLI & API server)

Requires Rust `1.99.1` (selected automatically via [`rust-toolchain.toml`](rust-toolchain.toml)) and PostgreSQL 18 for `feltprep-api`.

```sh
# Build the workspace and run the full release test suite
cargo test --release --workspace --locked

# Solve the bundled turn spot via CLI and inspect the root 13x13 grid
cargo run -p solver-cli --release --locked -- solve \
  --config web-fixture.toml --report-every 100 --out artifacts/turn.json
cargo run -p solver-cli --release --locked -- show \
  --solution artifacts/turn.json --line ""

# Inspect one combo's exact frequencies
cargo run -p solver-cli --release --locked -- show \
  --solution artifacts/turn.json --line "check,bet:75" --combo AhKh

# Run the API server locally (selfhost mode)
createdb feltprep
DATABASE_URL=postgres://localhost/feltprep FELTPREP_DATA_DIR=./artifacts/data \
  cargo run -p feltprep-server --release --locked -- serve --static-dir web/build
curl -s http://127.0.0.1:4326/healthz
```

## Architecture & stack

| Layer | Technology |
| --- | --- |
| Solver engine | Pure Rust (`engine/`): vector-form DCFR / CFR+ / PCFR+, suit isomorphism, O(N+M) exact-blocker fold/showdown sweeps, 7-card evaluator (`59 M evals/sec`), Malmuth-Harville ICM, independent parallel best-response exploitability |
| CLI | Rust (`cli/` → `solver`): `solve`, `show`, `bench`, `crosscheck` (automated parity checks against `reference/gtopen`) |
| Server API | Rust (`server/` → `feltprep-api`): Axum + Tokio + dedicated bounded Rayon pool + SSE progress streaming + LRU `SolutionView` cache |
| Web studio | SvelteKit 3, Svelte 5, strict TypeScript 6, Tailwind CSS 4 (`@sveltejs/adapter-static`): code-drawn 4-color SVG cards, strict CSP, WCAG 2.2 AA verified, zero Node runtime in production |
| Storage | PostgreSQL 18 metadata + compact zstd-compressed `.fpsol` binary archives (plus `postflop` JSON v1/v2/v3 import/export) |
| Operations | Sandboxed `DynamicUser=yes` systemd unit (`1.6 OK` exposure score), Caddy HTTPS + static serving + rate limits, Docker Compose self-hosting kit |

## Roadmap & status

All core 1.0 milestones (Phases 0–6: engine, API server, live `feltprep.com` deployment with Google OAuth & Stripe Live Mode billing, full study studio, aggregate flop reports, engine optimization & GTOpen cross-checks, Docker self-hosting kit, backup/restore drill, staging load test, security review, and WCAG 2.2 AA audit) are implemented and live at [feltprep.com](https://feltprep.com). See [`BUILD.md`](BUILD.md) for the live tracker and [`docs/roadmap.md`](docs/roadmap.md) for post-1.0 research tracks (GPU acceleration, Preflop Lab, 3-way postflop, Restricted Nash Response, hand-history import, and RiverMind Poker integration).

## Repository layout

```text
feltprep/
├── AGENTS.md, BUILD.md, CONTRIBUTING.md, CHANGELOG.md, README.md
├── Cargo.toml, Cargo.lock, rust-toolchain.toml, rustfmt.toml
├── LICENSE, licenses/              MIT license, upstream notices, rust-crates.md, browser-packages.txt
├── engine/                         Pure Rust postflop GTO solver library & tests
├── cli/                            `solver` CLI binary (solve, show, bench, crosscheck)
├── server/                         `feltprep-api` Axum + PostgreSQL 18 API server & migrations
├── wasm/                           WebAssembly bindings (upstream baseline)
├── web/                            SvelteKit 3 + Svelte 5 + Tailwind CSS 4 studio & Playwright E2E
├── benchmarks/                     Canonical river/turn/flop spot TOML configs
├── solutions/examples/             Curated pre-solved `.fpsol` example spots
├── deploy/                         systemd unit, Caddyfile, update/smoke/restore/load scripts, docker/
├── docs/                           roadmap, benchmarks, api, design, engine, self-hosting, security-review, screenshots/
└── reference/                      Read-only upstream references (excluded from root Cargo workspace)
    ├── README.md                   Exact commits, licenses, and how to cross-check
    ├── gtopen/                     MatthewPDingle/GTOpen (Apache-2.0, independent cross-check oracle)
    └── postflop-docs/              Upstream DECISIONS.md, ERRORS.md, tournament-plan.md
```

## Origins and license

FeltPrep is licensed under the **MIT License** ([`LICENSE`](LICENSE)) — anyone is free to clone, modify, and self-host it on their own hardware. FeltPrep builds directly on two open-source Rust poker solver projects:

- **Primary seed — [`ucsandman/postflop`](https://github.com/ucsandman/postflop)** (MIT License, Copyright (c) 2026 Wes Sander). FeltPrep starts from a clean snapshot of `ucsandman/postflop` at commit [`5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de`](https://github.com/ucsandman/postflop/tree/5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de), building on its Rust solver engine, CLI, tests, and benchmarks while replacing its web interface with FeltPrep’s server-backed Svelte 5 studio. See [`LICENSE`](LICENSE) and [`licenses/postflop-MIT.txt`](licenses/postflop-MIT.txt).
- **Secondary reference & independent cross-check solver — [`MatthewPDingle/GTOpen`](https://github.com/MatthewPDingle/GTOpen)** (Apache License 2.0). Included under [`reference/gtopen/`](reference/gtopen/) at commit `5983432658429c3f7e63eff6b761b5cf194e59a3` as an independent solver for cross-validating EVs, strategies, and performance, and as a design reference for range editing, node locking, memory estimates, and aggregate flop reports. Wherever code is reused or adapted from GTOpen, FeltPrep follows Apache 2.0 terms strictly. See [`licenses/GTOpen-Apache-2.0.txt`](licenses/GTOpen-Apache-2.0.txt).
- **Third-party notices:** Complete audited manifests for Rust crates and browser packages live in [`licenses/rust-crates.md`](licenses/rust-crates.md) and [`licenses/browser-packages.txt`](licenses/browser-packages.txt) (also served live at [`https://feltprep.com/third-party-notices.txt`](https://feltprep.com/third-party-notices.txt)).
