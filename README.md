<div align="center">

# FeltPrep

**A self-hosted no-limit Texas hold’em GTO solver and study app — native multi-threaded Rust engine on the server, clean Svelte 5 and TypeScript studio in the browser, with every exploitability figure measured rather than asserted.**

### [feltprep.com](https://feltprep.com) *(live)*

[Build plan & status](BUILD.md) &middot;
[Roadmap & architecture](docs/roadmap.md) &middot;
[Agent & developer manual](AGENTS.md) &middot;
[Upstream references](reference/README.md)

Open source (MIT) &middot; Free to self-host &middot; Native Rust engine &middot; Svelte 5 studio &middot; Zero trackers

</div>

---

## What FeltPrep is

FeltPrep is an **MIT-licensed** heads-up no-limit Texas hold’em postflop solver and study workbench designed to run natively on your own hardware or as a hosted subscription service at [feltprep.com](https://feltprep.com), pairing a multi-threaded Rust engine with a fast, tactile, keyboard-first web interface.

- **Opens straight into study.** Opening `feltprep.com` loads a curated pre-solved spot ready to explore on first paint with zero login wall.
- **Clear visual hierarchy.** The 4-color board cards and interactive action history sit directly above a 13×13 strategy grid with Strategy, EV, Regret, Equity, and EQR overlays.
- **Deep combo & runout inspection.** Click any hand class (`AKs`, `QJo`, `88`) to see every individual suit combo (`AhKh`, `AsKs`, …), exact per-action EVs (weighted strictly by `reach × compatible opponent mass`), blocker effects, and a 52-card runout matrix showing how strategies and EVs shift across every turn and river card.
- **One-screen custom spot setup.** Paint or paste ranges in a studio Range Editor, pick any river, turn, or flop board, configure pot, stack, optional rake or exact Malmuth-Harville tournament ICM, choose sensible bet-size defaults (with full per-street bet/raise/donk controls when needed), and check an exact RAM & node-count preflight before solving.
- **Server-native Rust engine with live exploitability & cancel.** Multi-threaded Discounted CFR runs natively on the server, streaming live **measured exploitability** (or **NashConv** for tournament ICM) from an independent best-response calculator, with instant Cancel and Solve Deeper.
- **Save and reopen instantaneously.** Solutions persist in compact compressed binary archives (`.fpsol`) indexed in PostgreSQL 18 for instant tree browsing, with full import/export compatibility with `ucsandman/postflop` JSON v1/v2/v3.
- **Built for real study.** Interactive node locking with instant max-exploit best-response previews, side-by-side comparisons (ranges, sizings, locks, ChipEV vs ICM), hand-category & equity-distribution analytics, practice drills, and aggregate flop reports across canonical flop subsets (25 / 47 / 95 / 184 / 1,755 flops).
- **Self-host free, or subscribe on `feltprep.com`.** Anyone can clone this MIT-licensed repository and run FeltPrep freely on their own server (`FELTPREP_MODE=selfhost`). On the hosted `feltprep.com` site (`FELTPREP_MODE=hosted`), browsing curated pre-solved examples is open to everyone, while server-side solving and private saved libraries require Sign in with Google plus a paid subscription — zero public visitor solves run on the hosted server.

### What it is not

- Not a "trust me, it converged" black box: exploitability and NashConv are always measured by an independent best-response walk, and approximations (`i16` quantization, future models) are labelled explicitly.
- Not single-threaded browser WASM trying to cram flop trees into a tab: heavy solving belongs in native multi-threaded Rust on your server.
- No third-party analytics, ads, external CDNs, or telemetry — ever.

## Status and roadmap

**Live at [feltprep.com](https://feltprep.com) with Google OAuth, Stripe Live Mode billing, the complete Phase 3 study studio, and Phase 4 Aggregate Flop Reports (`P3.1`–`P4.2` live; Phase 5 Engine Optimization & GTOpen Cross-Checks next).** Built on a clean snapshot of `ucsandman/postflop`’s audited Rust engine (`5fc7ee3`) with `MatthewPDingle/GTOpen` (`5983432`) under [`reference/gtopen/`](reference/gtopen/) as an independent cross-check oracle.

[BUILD.md](BUILD.md) tracks every open step and acceptance criterion starting at **Now**, and [docs/roadmap.md](docs/roadmap.md) explains why the phases come in this order.

| Phase | What | Status |
| --- | --- | --- |
| 0 | Baseline, measurements, and repository foundation: upstream seed, river/turn/flop benchmarks, server-ready engine APIs + `.fpsol`, CI, SvelteKit 3 + Svelte 5 + design kit | Done (`P0.1`–`P0.4`) |
| 1 | Rust API server (`feltprep-api`), auth & storage: Axum + PostgreSQL 18, memory preflight, async solve queue + SSE exploitability streaming + cancel, `.fpsol` storage & LRU cache, Sign in with Google OAuth + hosted subscription & super-admin guard | Done (`P1.1`–`P1.4`) |
| 2 | First complete workflow, live launch at `feltprep.com` & Stripe billing: Study Workbench, one-screen Custom Setup, Save/Reopen Library + Sign-in UI, River/Turn/Flop E2E, live `hosted` deploy on `ubuntu-vm`, Stripe Live Mode subscriptions & portal | Live (`P2.1`–`P2.4` archived; `P2.5`–`P2.6` live) |
| 3 | Best-in-class study tools: Studio Range Editor, interactive Node Locking + instant Max-Exploit BR, Side-by-Side Compare + ChipEV vs ICM, Hand Categories / Equity / Blockers, Practice Trainer | Done (`P3.1`–`P3.5` live & archived) |
| 4 | Aggregate flop reports: canonical subsets (25/47/95/184/1,755 flops), crash-resumable batch runner, texture & hand-class grouping, report comparison, best-size sweep | Done (`P4.1`–`P4.2` live & archived) |
| 5 | Engine optimization & GTOpen cross-checks: automated cross-check harness, parallel BR & hot-path speedups, suit isomorphism in CFR, PCFR+/CFR+ & `i16` benchmarks | **Next** (`P5.1`–`P5.4`) |
| 6 | Operations hardening, Docker Compose self-hosting kit, backup/restore drills, load check, security & WCAG 2.2 AA audit, and `v1.0.0` release | Planned |
| 7 | Post-1.0 research (evaluated by measurement): GPU acceleration spike, Preflop Lab, 3-way postflop beta, Restricted Nash Response, hand-history importer, RiverMind Poker engine integration (`P7.6`) | Post-1.0 |

## How it works

| Layer | Technology |
| --- | --- |
| Solver engine | Pure Rust (`engine/`): vector-form Discounted CFR, O(N+M) exact-blocker fold/showdown sweeps, 7-card evaluator, Malmuth-Harville ICM, suit isomorphism, independent best-response exploitability |
| CLI | Rust (`cli/` → `solver`): solve spots from TOML configs, inspect nodes & combos, run benchmarks and GTOpen cross-checks |
| Server API | Rust (`server/` → `feltprep-api`, Phase 1): Axum + Tokio + bounded Rayon pool + SSE progress streaming + LRU `SolutionView` cache |
| Web studio | SvelteKit 3, Svelte 5, strict TypeScript 6, Tailwind CSS 4 (`@sveltejs/adapter-static`, Phase 0.4): pure CSS + code-drawn 4-color SVG cards, strict CSP, zero Node runtime in production |
| Storage | PostgreSQL 18 metadata + compact zstd-compressed `.fpsol` binary strategy archives (plus `postflop` JSON v1/v2/v3 import/export) |
| Hosting | Self-hosted at `feltprep.com` with Caddy (HTTPS + static bundle + `/api/*` reverse proxy) and a sandboxed `feltprep-api` systemd unit, plus a turnkey Docker Compose kit |

## Run the engine today

Requires Rust `1.99.1` (selected automatically via [`rust-toolchain.toml`](rust-toolchain.toml)).

```sh
# Build the workspace and run the full baseline test suite
cargo test --release --workspace --locked

# Solve the bundled turn spot and inspect the root 13x13 strategy grid
cargo run -p solver-cli --release --locked -- solve \
  --config web-fixture.toml --report-every 100 --out artifacts/turn.json
cargo run -p solver-cli --release --locked -- show \
  --solution artifacts/turn.json --line ""

# Inspect one hand combo's exact frequencies
cargo run -p solver-cli --release --locked -- show \
  --solution artifacts/turn.json --line "check,bet:75" --combo AhKh

# Run the full 830k-node flop benchmark example
cargo run -p engine --release --locked --example solve_flop -- \
  engine/examples/configs/milestone4.toml 400
```

## Run the API server locally

`feltprep-api` needs PostgreSQL 18. In `selfhost` mode it applies its migrations at startup. The full HTTP + SSE contract is in [docs/api.md](docs/api.md).

```sh
createdb feltprep
DATABASE_URL=postgres://localhost/feltprep FELTPREP_DATA_DIR=./artifacts/data \
  cargo run -p feltprep-server --release --locked -- --static-dir web/build
curl -s http://127.0.0.1:4326/healthz
```

## Repository layout

```text
feltprep/
├── AGENTS.md, BUILD.md, README.md  Working manual, build tracker, project overview
├── Cargo.toml, Cargo.lock          Rust workspace (engine, cli, server, wasm)
├── rust-toolchain.toml             Pinned Rust 1.99.1 toolchain
├── LICENSE, licenses/              MIT license and upstream third-party notices
├── engine/                         Pure Rust postflop GTO solver library & tests
├── cli/                            `solver` CLI binary (solve, show)
├── wasm/                           WebAssembly bindings (upstream baseline)
├── docs/                           Roadmap, build history, benchmarks & design docs
├── reference/                      Read-only upstream source references
│   ├── README.md                   Exact commits, licenses, and how to cross-check
│   ├── gtopen/                     MatthewPDingle/GTOpen (Apache-2.0, independent oracle)
│   ├── postflop-web/               Upstream ucsandman/postflop Next.js workbench
│   ├── postflop-site/              Upstream ucsandman/postflop static site
│   └── postflop-docs/              Upstream DECISIONS.md, ERRORS.md, tournament-plan.md
├── fixture-river.json              Upstream river solution fixture
├── fixture-turn.json               Upstream turn solution fixture
└── web-fixture.toml                Bundled turn spot config (Qs Jh 2h 8c SRP)
```

## Develop

Read [AGENTS.md](AGENTS.md) and **Now** in [BUILD.md](BUILD.md) before making changes.

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --release --workspace --locked
```

## Origins and license

FeltPrep is licensed under the **MIT License** ([LICENSE](LICENSE)) — anyone is free to clone, modify, and self-host it on their own hardware. FeltPrep builds directly on two outstanding open-source Rust poker solver projects:

- **Primary seed — [`ucsandman/postflop`](https://github.com/ucsandman/postflop)** (MIT License, Copyright (c) 2026 Wes Sander). FeltPrep starts from a clean snapshot of `ucsandman/postflop` at commit [`5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de`](https://github.com/ucsandman/postflop/tree/5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de), building on its Rust solver engine, CLI, tests, and benchmarks while replacing its web interface with FeltPrep's server-backed Svelte 5 studio. See [LICENSE](LICENSE) and [licenses/postflop-MIT.txt](licenses/postflop-MIT.txt).
- **Secondary reference & independent cross-check solver — [`MatthewPDingle/GTOpen`](https://github.com/MatthewPDingle/GTOpen)** (Apache License 2.0). Included under [`reference/gtopen/`](reference/gtopen/) at commit `5983432658429c3f7e63eff6b761b5cf194e59a3` as an independent solver for cross-validating EVs, strategies, and performance, and as a design reference for range editing, node locking, memory estimates, and aggregate flop reports. Wherever code is reused or adapted from GTOpen, FeltPrep follows Apache 2.0 terms strictly. See [licenses/GTOpen-Apache-2.0.txt](licenses/GTOpen-Apache-2.0.txt).
