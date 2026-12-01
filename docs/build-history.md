# Build history

> **Agents: do not read this file.** It is the record of finished work, kept so that
> [BUILD.md](../BUILD.md) can stay short. Nothing in it is needed to do the work: what is
> still to do is in `BUILD.md`, and every rule or lesson that still applies is in
> [AGENTS.md](../AGENTS.md) and the other files in `docs/`. Open it only when the owner asks
> about the history, or to follow a link that points here, and then search it (`grep`)
> instead of reading it through.

How it is kept: when a session's entry leaves `BUILD.md`'s handoff log, or a finished step or
phase leaves `BUILD.md`, paste it under the marker below, newest first, under a heading that
says when and what, without reading the rest of this file. Preserve the text verbatim. Commit
hashes refer to `main`.

<!-- newest entries go directly below this line -->

### Handoff moved from BUILD.md on 2026-12-01

**2026-12-01 · Repository seeded and prepared for agent development (`P0.1`).**
- **Seeded:** Rooted FeltPrep's independent Git history at a clean snapshot of `ucsandman/postflop` at `5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de` (copyright and MIT `LICENSE` preserved). Organized upstream Next.js workbench, marketing site, and upstream docs under `reference/postflop-web/`, `reference/postflop-site/`, and `reference/postflop-docs/`.
- **Reference imported:** Downloaded `MatthewPDingle/GTOpen` at `5983432658429c3f7e63eff6b761b5cf194e59a3` (Apache-2.0) into `reference/gtopen/` (17 MB source/crates/web/bench/docs; ~4.4 GB raw experiment dumps and binary weights omitted and documented in `reference/README.md`) and added `exclude = ["reference/gtopen"]` to root `Cargo.toml`.
- **Verified:** Baseline Rust workspace passes cleanly on Rust `1.99.1` (`cargo test --release --workspace --locked`: **160 passed, 0 failed, 3 ignored** — 143 engine unit, 5 fingerprint, 5 locking, 1 small flop milestone4, 6 CLI). Verified `reference/gtopen/Cargo.toml` metadata loads cleanly.
- **Prepared:** Authored `BUILD.md`, `AGENTS.md`, `README.md`, `docs/roadmap.md`, `docs/build-history.md`, `reference/README.md`, `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore`, and `licenses/` (`postflop-MIT.txt`, `GTOpen-Apache-2.0.txt`).
- **Next:** `P0.2` (add macOS peak-RSS telemetry, commit canonical river/turn/flop benchmark configs under `benchmarks/spots/`, run evaluator 1M oracle + baseline solves, and record numbers in `docs/benchmarks.md`), then `P0.3` and `P0.4`.

