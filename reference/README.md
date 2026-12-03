# Upstream References

This directory holds read-only copies of the upstream source repositories that FeltPrep builds on, references, and cross-checks against. **Do not edit files inside `reference/`** during normal development.

## 1. `ucsandman/postflop` (Primary seed — MIT License)

- **Repository:** https://github.com/ucsandman/postflop
- **Seeded commit:** `5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de` (`main`)
- **License:** MIT (`Copyright (c) 2026 Wes Sander`) — preserved in root [`LICENSE`](../LICENSE) and [`licenses/postflop-MIT.txt`](../licenses/postflop-MIT.txt).
- **Where it lives in FeltPrep:**
  - FeltPrep keeps its own independent Git history rooted at a clean snapshot of `ucsandman/postflop@5fc7ee3`, preserving all copyright and MIT license notices.
  - The live Rust solver workspace (`engine/`, `cli/`, `wasm/`, `Cargo.toml`, `Cargo.lock`) remains at the repository root and is the engine FeltPrep builds on.
  - Upstream's Next.js workbench, static marketing site, and upstream planning/error notes live under:
    - [`reference/postflop-web/`](postflop-web/) — pure UI math modules (`lib/grid.ts`, `lib/range.ts`, `lib/config.ts`, `lib/trainer.ts`) and Next.js components for reference while building FeltPrep's Svelte 5 studio.
    - [`reference/postflop-site/`](postflop-site/) — upstream marketing site and reference screenshots.
    - [`reference/postflop-docs/`](postflop-docs/) — upstream `DECISIONS.md`, `ERRORS.md`, `tournament-plan.md`, `README.md`, and `launch.py`.

## 2. `MatthewPDingle/GTOpen` (Secondary reference & cross-check solver — Apache License 2.0)

- **Repository:** https://github.com/MatthewPDingle/GTOpen
- **Imported commit:** `5983432658429c3f7e63eff6b761b5cf194e59a3` (`master`)
- **License:** Apache License 2.0 — preserved in [`reference/gtopen/LICENSE`](gtopen/LICENSE) and [`licenses/GTOpen-Apache-2.0.txt`](../licenses/GTOpen-Apache-2.0.txt).
- **What is included in [`reference/gtopen/`](gtopen/):**
  - Complete Rust solver and server source (`crates/solver/`, `crates/server/`, `Cargo.toml`, `Cargo.lock`).
  - Complete browser UI (`web/index.html`, `web/css/`, `web/js/` — including `range_editor.js`, `browse.js`, `reports.js`, `best_size.js`, `classify.js`, `api.js`).
  - Technical documentation (`docs/`), benchmarks (`bench/`, `bench_spot.json`), tools (`tools/`), `README.md`, `CHANGELOG.md`, `TODO.md`, `AGENTS.md`, plus the three small JSON files required by `crates/solver` compilation/tests: `research/preflop-evolution/conditional-hu-20260919/subtree.json` (65 KB), `cache/contextual/ignition-nl10-reraise-v1.json` (296 KB), and `research/preflop-evolution/behavior/pass3/evidence-metadata.json` (16 KB) — all exact verbatim files from commit `5983432658429c3f7e63eff6b761b5cf194e59a3`.
- **What was omitted to keep repository size healthy (~4.4 GB excluded):**
  - Raw experiment dumps and disassembly artifacts (`research/` 3.8 GB, `web/research/` 444 MB, `tools/research/` 16 MB, `m5_spots/data/` 15 MB).
  - Pre-trained binary neural-network weights for GTOpen's preflop leaf model (`cache/` 120 MB: `leaf_net_v1..v4.bin`, `archetypes.json`).
  - Nested `.git/` directory (1.1 GB).
  - None of the omitted files are needed to read, compile, or run GTOpen's postflop solver (`crates/solver`) for cross-checking FeltPrep. If ever needed, clone upstream at commit `5983432658429c3f7e63eff6b761b5cf194e59a3`.
- **Workspace isolation & running as a cross-check oracle:**
  - `reference/gtopen` is listed in `exclude` in FeltPrep's root `Cargo.toml` so root `cargo test --workspace` never touches it.
  - To build GTOpen's postflop CLI solver independently for Phase 5 cross-checks:
    ```sh
    cargo build --release --manifest-path reference/gtopen/Cargo.toml -p solver --bin solve-cli
    ```
- **Apache-2.0 compliance:** Whenever reusing or adapting code from `reference/gtopen/` into FeltPrep, preserve Apache-2.0 attribution, add prominent modification notices to modified files per Apache-2.0 §4(b), and record provenance in `licenses/`.
