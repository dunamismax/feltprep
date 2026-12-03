# Changelog

All notable changes to FeltPrep are documented in this file. FeltPrep follows [Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-03

First stable open-source release of FeltPrep (MIT License), live at [feltprep.com](https://feltprep.com).

### Solver Engine (`engine/`, `cli/`)
- **Multi-threaded postflop GTO solver:** Vector-form Discounted CFR (default), CFR+, and PCFR+ with exact card removal, 7-card evaluator (`59.0 M evals/sec`, `1,000,000/1,000,000` reference-oracle verified), optional rake, and exact Malmuth-Harville Tournament ICM (`cste` general-sum NashConv reporting).
- **Measured convergence:** Separate parallelized best-response calculator (`engine::br`) computing exact ChipEV exploitability and per-player Tournament ICM NashConv — never estimated from internal regret.
- **Performance & memory optimizations:** Parallel best-response traversal, hot-path showdown/fold speedups, exact suit isomorphism inside flop and turn CFR trees (up to `~2.2–4.2×` speedup on monotone/paired/rainbow flops with deterministic bit-identical thread scaling), and deterministic stochastic `i16` quantization cutting peak flop RAM by ~44%.
- **Compact `.fpsol` binary archive format:** Zstd-compressed, 4-lane IEEE-754 byte-shuffled, SHA-256-verified `.fpsol` archives (`4–13×` smaller and `4–8×` faster to load than JSON) with strict structure guards, anti-zip-bomb decompression caps, and lossless round-trip compatibility with `ucsandman/postflop` JSON v1/v2/v3.
- **Automated GTOpen cross-checks:** `solver crosscheck` validates FeltPrep against the independent Apache-2.0 `MatthewPDingle/GTOpen` oracle across river, turn, and flop canonical benchmarks (`docs/benchmarks.md`).

### Rust API Server (`server/` · `feltprep-api`)
- **Server-native architecture:** Axum + Tokio HTTP/SSE API backed by PostgreSQL 18 (`sqlx` migrations), dedicated bounded Rayon solve pool (`FELTPREP_THREADS`), exact RAM preflight admission (`422` before allocation), queued solving with live SSE exploitability streaming, instant Cancel with partial snapshot, and warm-start Solve Deeper (`.fpckpt`).
- **Two explicit deployment modes (`FELTPREP_MODE`):**
  - `selfhost` (MIT open-source default): full solver, node-locking, reports, and library access with zero sign-in or subscription wall and automatic migration + curated example seeding.
  - `hosted` (`https://feltprep.com`): public first-paint access to curated river, turn, and flop `.fpsol` examples with zero public visitor solves; Google OAuth 2.0 / OIDC (PKCE `S256` + JWKS) authentication, super-admin `owner` role, strict per-user tenant isolation (`404` across accounts), and Stripe Checkout + Customer Portal + HMAC-verified idempotent billing webhooks.
- **Operational hardening:** Read-only `FELTPREP_CANDIDATE=1` verification mode, privacy-preserving Unix socket counts (`feltprep-api --counts`), salted hashed-IP rate limiting, strict `Origin` checks, and hardened `DynamicUser=yes` systemd unit (`1.6 OK` exposure score).

### Web Studio (`web/`)
- **SvelteKit 3 · Svelte 5 · TypeScript 6 · Tailwind CSS 4 static bundle:** Zero Node runtime in production (`@sveltejs/adapter-static`), strict CSP (`script-src 'self'`, `style-src 'self'`, zero inline scripts/styles), zero third-party trackers or CDNs, and FeltPrep’s code-drawn 4-color SVG playing cards.
- **Complete study workbench:** 13×13 Strategy / EV / EV Loss / Equity / EQR matrix, individual suit combo inspector (`combo_ev_weights` weighted), 52-card runout matrix, Hand-Category & Equity Distribution analytics, and single-card + combo Blocker Impact inspector.
- **Spot Setup & Studio Range Editor:** One-screen river/turn/flop spot builder with brush-painted weighted 13×13 Range Editor, suit-combo popover, preflop preset library, Tournament ICM presets, and live exact memory preflight.
- **Interactive Node Locking & Max-Exploit:** Per-cell, hand-category, suit, and range-wide locking with Direct, Proportional, Least EV Loss, and Least Exploitable fitting, instant Max-Exploit Best Response preview without re-solving, spot-fingerprint provenance guards, and linked child re-solves.
- **Side-by-Side Comparison & Practice Trainer:** Synchronized dual-solution workspace with Delta Grid (`B − A` freq, EV, equity) and ChipEV vs ICM comparison, plus a reach-weighted Practice Trainer with exact EV-loss grading.
- **Aggregate Flop Reports:** Canonical weighted flop subsets (25 / 47 / 95 / 184 / 1,755 flops), crash-resumable batch runner, flop/high-card/texture/hand-class grouping, side-by-side report compare, Best-Size Sweep, and Workbench drill-down.
- **Public documentation & compliance:** Prerendered `/about`, `/methodology`, `/pricing`, `/self-host`, `/privacy`, `/terms`, `/sitemap.xml`, `/robots.txt`, and build-enforced `/third-party-notices.txt` (`pnpm notices`); full WCAG 2.2 AA & keyboard accessibility verified across desktop and mobile.

### Self-Hosting & Operations (`deploy/`, `docs/`)
- **Turnkey Docker Compose kit (`deploy/docker/`, `docs/self-hosting.md`):** Multi-stage unprivileged Debian image + PostgreSQL 18 + Caddy, verified end-to-end including backup and restore onto fresh volumes.
- **Production verification:** Verified live backup/restore drill (`deploy/restore-drill.sh`), production-cgroup staging load & `SIGTERM` resilience test (`deploy/load-test.sh`), and full security review (`docs/security-review.md`).
