# FeltPrep build tracker

What is left to do for FeltPrep 1.0 and beyond, and where it stands. Start with **Now**, then read [AGENTS.md](AGENTS.md) for how to work. The [phase overview](#phase-overview) gives the order, and every open step has verifiable acceptance criteria. [docs/roadmap.md](docs/roadmap.md) explains the architecture and why the phases come in this order.

**Finished work is not kept here.** Once a step or phase is done and its record is complete, move it word for word to [docs/build-history.md](docs/build-history.md), along with older handoffs. Agents do not read that file during normal work: what still applies lives here, in [AGENTS.md](AGENTS.md), and in `docs/` (see [How to keep this file](#how-to-keep-this-file)).

**Jump to:** [Now](#now) · [The 1.0 product](#the-10-product) · [How to keep this file](#how-to-keep-this-file) · [Settled decisions](#settled-decisions) · [Open questions](#open-questions) · [Phase overview](#phase-overview) · [Phase 0](#phase-0--baseline-measurements-and-repository-foundation) · [Phase 1](#phase-1--rust-api-server-authentication-and-solution-storage) · [Phase 2](#phase-2--first-complete-workflow-live-launch-at-feltprepcom-and-stripe-subscriptions) · [Phase 3](#phase-3--best-in-class-study-tools) · [Phase 4](#phase-4--aggregate-flop-reports-and-multi-flop-studies) · [Phase 5](#phase-5--engine-optimization-and-gtopen-cross-check-validation) · [Phase 6](#phase-6--operations-hardening-self-hosting-kit-and-10-release) · [Release checklist](#10-release-checklist) · [Phase 7](#phase-7--research-and-next-generation-engine-expansion-post-10) · [Handoff log](#handoff-log)

## Now

| | |
| --- | --- |
| **Current phase** | [Phase 1 · Rust API server, authentication, and solution storage](#phase-1--rust-api-server-authentication-and-solution-storage) (`P1.1` and `P1.2` done). [Phase 0](#phase-0--baseline-measurements-and-repository-foundation) is implemented; it closes once the first green CI run on `main` is recorded (the first run failed only on the Rust toolchain action input, fixed this session). |
| **Next step** | **`P1.3` · Solution library persistence, warm LRU cache, inspection API, and curated example** — add the `solutions` table (expand migration `0002`), register each finished job's `.fpsol` as a library row, the LRU `SolutionView` cache, node/analysis/runout/export/import endpoints, checkpoint retention, and the seeded featured turn example. First run `gh run list --limit 3`; if CI is green, record `CI:` on `P0.1`–`P0.4` and move closed Phase 0 to `docs/build-history.md`. |
| **In progress** | None. |
| **Background run** | None. |
| **Blockers** | None. Live deploy waits for `P2.5` (no host provisioning, Caddy site or release pipeline exists yet). Stripe live pricing/keys remain an **Owner gate** at `P2.6`; open questions `Q-3`–`Q-8` carry defaults. |
| **Live site** | Not yet deployed (`https://feltprep.com` goes live at `P2.5`). Target stack on `ubuntu-vm`: static SvelteKit bundle served by Caddy from `/srv/feltprep.com/current/web/` plus the sandboxed `feltprep-api` systemd unit (`127.0.0.1:4326`, `FELTPREP_MODE=hosted`) on PostgreSQL 18 (`feltprep`) and `/var/lib/feltprep/`. |
| **`main`** | `feltprep-api` (`server/`) serves `/healthz`, `/api/v1/config`, preflight, queued solving with SSE progress, cancel with snapshot, and Solve Deeper from lossless `.fpckpt` checkpoints; contract in `docs/api.md`. Verified locally against PostgreSQL 18.7 and through the real binary (SSE, resume, SIGTERM snapshot). |
| **Last updated** | 2026-12-01 (`P1.1` server skeleton + security baseline, `P1.2` preflight/queue/SSE/cancel/resume, engine `.fpckpt` checkpoint codec, CI toolchain fix + PostgreSQL 18 service). |

## The 1.0 product

FeltPrep 1.0 is the cleanest, fastest, most trustworthy open-source, self-hosted no-limit Texas hold’em solver and study app on the web — running a native multi-threaded **Rust** engine on the server (`feltprep-api`) behind a tactile, razor-sharp **Svelte 5 + TypeScript** studio interface at [feltprep.com](https://feltprep.com). Anyone can clone the **MIT-licensed** repository and self-host FeltPrep freely on their own hardware (`FELTPREP_MODE=selfhost`); the hosted service at `feltprep.com` (`FELTPREP_MODE=hosted`) funds server compute with a clean paid subscription behind one-click Google or email login.

Every figure is **measured, never asserted**: exploitability (zero-sum chip solves) and NashConv (general-sum tournament ICM solves) come straight from an independent best-response calculator (`engine::br`). Opening `feltprep.com` drops you straight into a **pre-solved example ready to explore** — no splash wall and no login needed to inspect curated spots. The board cards and interactive action history sit cleanly above a luminous **13×13 strategy grid**. Clicking any hand class shows every individual suit combo (`AhKh`, `AsKs`, …) with FeltPrep's 4-color code-drawn cards, exact per-action frequencies, exact per-action EVs, equity and EQR, blocker effects, and a 52-card runout matrix showing how strategy and EV shift across every turn and river card.

Signing in with **Google** or **email** (one-time code / magic link, plus optional Passkeys) and holding an active subscription on `feltprep.com` (or running your own self-hosted instance) unlocks full server-side solving and your private saved library — **zero unauthenticated or public visitor solves run on `feltprep.com`**. Setting up a custom spot takes **one screen** — paint or paste ranges in a studio Range Editor with built-in presets, pick a river, turn, or flop board, set pot, stacks, optional rake or tournament ICM, choose sensible bet-size presets (with full per-street bet/raise/donk and advanced tree controls one click away), and check an exact **memory & node-count preflight** before hitting **Solve**. While the Rust engine runs on the server, the app streams a live measured exploitability curve and lets you **Cancel** or **Solve Deeper** at any time. Save any solution to the server in compact binary format, reopen it later, and browse the entire tree instantaneously. Go deeper with interactive **Node Locking** (plus instant max-exploit best-response previews without re-solving), **Side-by-Side Comparisons** (ranges, bet sizes, locks, or ChipEV vs ICM), **Hand-Category & Equity Distribution** views, a **Practice Trainer**, and **Aggregate Flop Reports** across canonical flop subsets (25 / 47 / 95 / 184 / 1,755 flops) — all cross-checked against `GTOpen` and packaged for effortless self-hosting.

**First release milestone (end of Phase 2):** Open FeltPrep at `https://feltprep.com`, explore a curated solved example immediately, sign in (Google or email) as the owner or a subscriber to configure and solve a custom heads-up spot on the server with live measured exploitability and cancel, understand the strategy, EVs, combos, and runouts at any node, and save and reopen it instantaneously — with zero unauthenticated server solves.

The [1.0 release checklist](#10-release-checklist) defines "done" precisely.

## How to keep this file

1. **Orient.** Read **Now**, then [AGENTS.md](AGENTS.md) (and any scoped `AGENTS.md` in a directory you edit). Run `git status --short --branch` and `git log -5 --oneline`. Preserve unrelated work in the tree. Check recent CI runs (`gh run list --limit 3`): a real failure is the session's first job before any new step.
2. **Choose.** The owner’s current request comes first. Otherwise take **Next step**, or the first unchecked step in the current phase whose dependencies are checked. Claim one step at a time under **In progress** in **Now** (do not create a separate commit just to claim a step).
3. **Build and verify.** Write tests alongside code. Indented checkboxes under each step are its **Done when** criteria — verify every one through its real entry point (CLI, Rust API, browser UI, or live `feltprep.com`) as well as automated suites. Follow the two-tier local gate in [AGENTS.md](AGENTS.md#4-git).
4. **Record concisely.** Tick each verified criterion, then tick the step. Add a **1–2 sentence** `Evidence:` line (commit hash, test counts, key measured numbers); longer benchmark tables and technical write-ups belong in `docs/`. For partial work, leave the step unchecked and add a crisp `Remaining:` line.
5. **Move finished work out immediately.** Once a ticked step's record is complete (`CI:` green and, where applicable, `Deployed:` recorded), cut the entire step from here and paste it verbatim under the marker at the top of [docs/build-history.md](docs/build-history.md). Do not read `docs/build-history.md` during normal work. Durable rules, pitfalls, and invariants belong in `AGENTS.md` or `docs/`, never only in build history.
6. **Advance.** Keep each cell of **Now** to 2–4 crisp sentences. When a phase's exit criteria are all ticked, tick the phase in [Phase overview](#phase-overview), move the closed phase section to `docs/build-history.md`, and advance **Current phase**.
7. **Hand off.** Prepend **3–5 short bullets** to the [Handoff log](#handoff-log) (keep the newest three entries here; move older ones to `docs/build-history.md`).

**Changing the plan.** You may split a step (`P2.2` → `P2.2a`, `P2.2b`), add a step discovered to be necessary, or reword a criterion that proved wrong; explain why in the handoff log. Never delete an unfinished step, lower acceptance criteria, reorder phases, or alter a settled decision without explicit owner approval — raise an open question instead.

**Step format.** `- [ ] **P<phase>.<step> · Title** · Depends on: <step IDs or none>` optionally followed by `· **Owner gate:** <action>`. Indented checkboxes list verification criteria; below them go `Evidence:`, `CI:`, `Deployed:`, and (if partial) `Remaining:`.

**Ticking.** Tick a box only when the work is committed, the tests pass, and the behavior has been verified through its real entry point. Never delete a ticked item (move finished steps to `docs/build-history.md`).

## Settled decisions

Build on these; change one only with the owner’s explicit approval, and record any change here.

| ID | Decision |
| --- | --- |
| D-1 | **Convergence is measured, never asserted.** Every exploitability figure (zero-sum chip solves) and NashConv figure (general-sum tournament ICM solves) is computed by the separate best-response calculator (`engine::br`). Regret magnitude is never presented as convergence. Approximations (`i16` quantization, future sampling/abstraction) are explicitly labelled with measured error bounds; unimplemented approximations (such as `turn_chance_sampling`) are refused loudly. |
| D-2 | **Server-native Rust engine (`feltprep-api`), browser Svelte workbench.** All tree building, memory preflight, multi-threaded CFR solving, best-response exploitability, node/combo/EV/equity/blocker/runout queries, max-exploit previews, and persistence run natively in Rust on the server (`server/` crate on Axum + Tokio + Rayon + `engine`). The browser handles spot setup, interactive exploration, range editing, locking, comparisons, and reporting. Single-threaded WASM is never the primary solve path for `feltprep.com`. |
| D-3 | **Frontend stack: SvelteKit 3 · Svelte 5 · strict TypeScript 6 · Tailwind CSS 4.** Pinned to the `ubuntu-vm` platform baseline (`Node 26.13.1`, `pnpm 12.18.0`, exact dependency pins with `saveExact` and `--frozen-lockfile`, `@tailwindcss/vite`, Vitest, Playwright across Chromium/Firefox/WebKit, `@axe-core/playwright`). Built with `@sveltejs/adapter-static` (prerendered public pages + client-rendered workbench) and served directly by Caddy on `ubuntu-vm` — **zero Node process in production**, preserving host RAM for large poker trees and ensuring frontend-only deploys never interrupt running Rust solves. `feltprep-api` also accepts `--static-dir` for single-binary local runs and Docker self-hosting. |
| D-4 | **Distinctive FeltPrep visual craft.** A dark-studio poker study aesthetic drawn cleanly in CSS and hand-coded SVG on a tokenized Tailwind CSS 4 theme (`web/src/styles/theme.css`), with tabular numerals (`tabular-nums`), FeltPrep's signature **4-color code-drawn playing cards** (clubs green `#19703a`, diamonds blue `#1a58ad`, hearts red `#b4231b`, spades near-black `#1a1d22` on warm white `#fffdf7`), distinct accessible action hues, automated WCAG 2.2 AA contrast verification (`theme.spec.ts`), zero looping `transform` animations, strict CSP with zero inline scripts or styles (`check-inline-code.js`), system fonts (zero external CDNs), and keyboard-first study navigation. |
| D-5 | **Instant study on first paint for curated examples; login + subscription for solves.** Opening `https://feltprep.com` immediately displays a curated, pre-solved example spot (starting with a turn spot, expanding to river, turn, and flop examples) ready to explore with zero sign-up wall and zero server compute. Solving custom spots, running node-lock exploits/re-solves, saving private solutions, and running aggregate reports on `feltprep.com` require signing in and holding an active subscription (or owner role) per `D-14`. |
| D-6 | **Compact binary solution storage + PostgreSQL 18 metadata + CLI JSON compatibility.** Saved solutions store metadata, user ownership, tags, spot configs, and aggregate report indexes in PostgreSQL 18 (on the `ubuntu-vm` host cluster, matching sibling apps) paired with compact versioned zstd-compressed binary strategy archives (`.fpsol`, `/var/lib/feltprep/solutions/`) for instantaneous reopening without parsing huge JSON files. Full import/export compatibility with `ucsandman/postflop` JSON v1/v2/v3 is preserved so `solver` CLI and web round-trip seamlessly. |
| D-7 | **Upstream lineage and strict license compliance.** Rooted at a clean independent Git snapshot of `ucsandman/postflop` at commit `5fc7ee3d92b823b6c58e4f58cbee7d50d5e9e6de` (MIT, Copyright (c) 2026 Wes Sander). `MatthewPDingle/GTOpen` at commit `5983432658429c3f7e63eff6b761b5cf194e59a3` (Apache-2.0) is imported under `reference/gtopen/` (trimmed of ~4.4 GB raw research dumps/weights; source, crates, web UI, bench, and docs intact) as an independent cross-check solver and feature reference. Upstream's Next.js workbench, site, and docs live under `reference/postflop-*`. Every reused or adapted module follows MIT / Apache-2.0 terms with full human attribution and notices preserved in `LICENSE`, `licenses/`, and `README.md`. |
| D-8 | **Shared-host citizenship on `ubuntu-vm`.** `feltprep.com` runs on `ubuntu-vm` under `/home/sawyer/github/ubuntu-vm-backup/docs/web-platform.md` beside `rivermindpoker.com`, `hollerkey.com`, and `fieldcadence.app`. `feltprep-api` runs as a sandboxed `DynamicUser=yes` systemd unit with bounded RAM (`FELTPREP_MAX_SOLVE_MEM_MB` + systemd `MemoryHigh`/`MemoryMax`), bounded worker threads (`FELTPREP_THREADS` + low CPU scheduling weight), and serialized active solving (1 active solve + bounded queue by default) so heavy flop trees never starve or OOM sibling sites on the 16 GB host. |
| D-9 | **Deterministic parallelism and regression fingerprints.** Engine refactors and optimizations must keep `engine/tests/fingerprint.rs` green (bit-exact where unchanged; any intentional algorithmic improvement re-pins fingerprints with documented exploitability and GTOpen cross-check evidence), preserve thread-count determinism where promised, and never introduce silent approximations. |
| D-10 | **Self-hosted first, zero third-party tracking.** Zero ads, zero analytics, zero third-party font/script CDNs, zero telemetry. Ships both the `ubuntu-vm` production deployment (`deploy/`, `FELTPREP_MODE=hosted`) and a turnkey Docker Compose / bare-metal Linux self-hosting kit (`deploy/docker/`, `docs/self-hosting.md`, `FELTPREP_MODE=selfhost`). Hosted auth (Google OAuth) and billing (Stripe Checkout/Portal) talk to Google and Stripe strictly when a user explicitly signs in or manages a subscription — never as background tracking scripts on study pages. |
| D-11 | **Engineering autonomy, two-tier testing, and owner gates.** `main` only (no branches, worktrees, PRs, or force-push); no AI attribution ever in commits, code, or docs; two-tier local test gate scoped to changed areas; fix-forward deploys via `deploy/update.sh`; technical choices and pinned official dependencies/toolchains are pre-approved (licenses recorded in `licenses/`). **Owner gates** always require explicit owner approval in the current conversation: tagging releases (`v1.0.0`), publishing release notes, changing settled decisions, deleting unfinished steps, lowering acceptance criteria, reordering phases, or anything touching money/payments/real identity (including live Stripe pricing, products, and keys in `P2.6`). |
| D-12 | **Measure over assume.** Every performance claim (evals/sec, ms/iter, wall time at fixed exploitability target, peak RSS, `.fpsol` load time, API p95 latency) and correctness claim (Kuhn, AKQ, river indifference, flop convergence, GTOpen cross-check parity) is verified by reproducible commands and recorded in `docs/benchmarks.md`. |
| D-13 | **MIT License, forever open to self-host** (owner, 2026-12-01, answering `Q-1`). FeltPrep keeps the **MIT License** (`LICENSE` at root), preserving `ucsandman/postflop`’s MIT copyright and `GTOpen`’s Apache-2.0 notices in `licenses/`. Anyone may freely clone, build, modify, and self-host the entire project on their own machine or server with zero paywall. |
| D-14 | **Hosted `feltprep.com` login and paid subscription; zero public visitor solves** (owner, 2026-12-01, answering `Q-2`). `feltprep-api` runs in one of two explicit modes via `FELTPREP_MODE`: (1) **`selfhost`** (default for local dev and Docker self-hosters): full solver and library access with no subscription wall; (2) **`hosted`** (`https://feltprep.com` on `ubuntu-vm`): **no unauthenticated or public visitor solves are ever permitted** (no bounded anonymous solves). Public visitors may browse only the bundled read-only featured example spot(s). All server-side solving (custom spots, preflight-to-solve, node-lock exploits/re-solves, aggregate reports) and private saved libraries require signing in with a slick passwordless flow (**Sign in with Google** OAuth 2.0/OIDC and **Email login** via one-time code / magic link, plus optional Passkeys/GitHub) AND holding an active **paid subscription** (via Stripe Checkout + Customer Portal + verified webhooks, `P2.6`) or the **`owner` role** (`FELTPREP_OWNER_EMAILS`, so the owner can run and test solves on `feltprep.com` immediately from `P2.5`). |

## Open questions

Use each default until the owner decides otherwise. `Q-1` and `Q-2` were answered by the owner on 2026-12-01 and are recorded as `D-13` and `D-14`. When a new design or operational question comes up, add a row with a sensible default and keep moving unless blocked on an **Owner gate**.

| ID | Question | Default until decided | Needed by |
| --- | --- | --- | --- |
| Q-1 | *(Answered 2026-12-01 → `D-13`)* License for FeltPrep's original code? | **Keep MIT** (`LICENSE`), preserving MIT and Apache-2.0 notices in `licenses/`. | Settled |
| Q-2 | *(Answered 2026-12-01 → `D-14`)* Public solve & save policy on `feltprep.com`? | **No public visitor solves.** Gate all server solves and private saves on `feltprep.com` behind Google/email login + paid subscription; keep MIT self-hosting free (`FELTPREP_MODE=selfhost`). | Settled |
| Q-3 | **`ubuntu-vm` loopback port and memory limits for `feltprep-api`:** (`4320` rivermind-web, `4322` fieldcadence, `4323` rivermind-voice, `4324` hollerkey-web, `4325` hollerkey-voice). | `127.0.0.1:4326` (verified free with `ss -tlnp` at `P2.5`); `FELTPREP_MAX_SOLVE_MEM_MB=4096`, systemd `MemoryHigh=5G` / `MemoryMax=6G` (sized against live free RAM on `ubuntu-vm`). | P2.5 |
| Q-4 | **Codeberg mirror alongside GitHub?** | Push to GitHub `origin` (`https://github.com/dunamismax/feltprep.git`); add a Codeberg push URL if the owner creates `dunamismax/feltprep` there. | P0.4 |
| Q-5 | **Retire `reference/postflop-web/`, `reference/postflop-site/`, and `wasm/` before `v1.0.0`?** | Keep all `reference/` directories through Phases 0–5 as active references; at `P6.3` decide whether to remove `reference/postflop-web`/`site` (preserved in Git history) while retaining `reference/gtopen/` for ongoing cross-checks. | P6.3 |
| Q-6 | **Hosted `feltprep.com` subscription pricing, billing interval, and per-user storage quota** (**Owner gate** — touches money). | Build Stripe integration (`P2.6`) cleanly around configurable `STRIPE_PRICE_ID_MONTHLY` and `STRIPE_PRICE_ID_ANNUAL` env vars and a configurable per-user library cap (`FELTPREP_USER_STORAGE_MB=1024`), waiting for explicit owner approval before activating live prices/keys. | P2.6 |
| Q-7 | **Transactional email transport for email magic-link / OTP login on `feltprep.com`.** | Standard SMTP (`FELTPREP_SMTP_HOST`/`PORT`/`USER`/`PASS`/`FROM`) with optional HTTP API adapter (e.g., Resend / Cloudflare Email Service) and a dev console-log transport locally; owner supplies live credentials in `/etc/web-apps/feltprep/api.env` at `P2.5`/`P2.6`. | P1.4, P2.5 |
| Q-8 | **Additional slick sign-in methods alongside Google OAuth and Email login?** | Ship **Sign in with Google** (OIDC + PKCE) and **Email one-time code / magic link** in `P1.4`; add **Passkeys (WebAuthn)** and optional **GitHub OAuth** in `P1.4`/`P2.6` if clean and low-dependency. | P1.4 |

## Phase overview

- [ ] **Phase 0 · Baseline, measurements, and repository foundation.** Upstream seed & GTOpen import (`P0.1`, done), reproducible river/turn/flop baseline benchmarks (`P0.2`), server-ready engine APIs + `.fpsol` binary format (`P0.3`), and CI + SvelteKit 3 / Svelte 5 / Tailwind CSS 4 + FeltPrep visual design kit (`P0.4`).
- [ ] **Phase 1 · Rust API server, authentication, and solution storage.** Axum + PostgreSQL 18 `feltprep-api` (`P1.1`), memory preflight + queued async solving + SSE exploitability streaming + cancel/resume (`P1.2`), `.fpsol` solution library + LRU inspection cache + curated example spots (`P1.3`), and user accounts + Google OAuth + email login + hosted subscription entitlement guard (`P1.4`).
- [ ] **Phase 2 · First complete workflow, live launch at `feltprep.com`, and Stripe subscriptions.** Study Workbench (`P2.1`), one-screen Custom Spot Setup + live solve progress & cancel (`P2.2`), Save/Reopen Library + Account/Sign-in flows (`P2.3`), full River/Turn/Flop E2E verification (`P2.4`), live deployment at `https://feltprep.com` on `ubuntu-vm` (`P2.5`), and Stripe subscriptions + Customer Portal + billing webhooks (`P2.6`, Owner gate). **Meets the First Release Goal.**
- [ ] **Phase 3 · Best-in-class study tools.** Studio Range Editor (`P3.1`), interactive Node Locking + instant Max-Exploit Best Response (`P3.2`), Side-by-Side Comparison + ChipEV vs ICM (`P3.3`), Hand-Category / Equity Distribution / Blocker Inspector (`P3.4`), and Practice Trainer Drill Mode (`P3.5`).
- [ ] **Phase 4 · Aggregate flop reports and multi-flop studies.** Canonical weighted flop subsets (25/47/95/184/1,755) + crash-resumable batch report runner (`P4.1`), and Reports UI with flop/high-card/texture/hand-class grouping, side-by-side report compare, and best-size sweep (`P4.2`).
- [ ] **Phase 5 · Engine optimization and GTOpen cross-check validation.** Automated cross-check harness vs `reference/gtopen` (`P5.1`), parallel best-response & hot-path speedups (`P5.2`), suit isomorphism inside the CFR tree (`P5.3`), and algorithm/quantization benchmarks (DCFR vs PCFR+ vs CFR+, stochastic `i16`, ICM `i16` verification) (`P5.4`).
- [ ] **Phase 6 · Operations hardening, self-hosting kit, and 1.0 release.** Docker Compose & bare-metal self-hosting kit (`P6.1`), observability/backups/restore drill/load check (`P6.2`), security + accessibility + license audit (`P6.3`), and polished docs + `v1.0.0` release (`P6.4`).
- Phase 7 · Research and next-generation engine expansion (post-1.0, not gating). GPU acceleration spike (`P7.1`), Preflop Lab & continuation modeling (`P7.2`), 3-way postflop beta (`P7.3`), Restricted Nash Response ("trust the read") & player profiles (`P7.4`), and hand-history importer + optional offline WASM micro-solver (`P7.5`).

---

## Phase 0 · Baseline, measurements, and repository foundation

**Goal:** Lock in an exact, measured baseline of the seeded Rust engine on real river, turn, and flop workloads, add the server-facing engine primitives (cancellation, progress streaming, shared query layer, compact binary format), and establish CI plus the SvelteKit 3 + Svelte 5 + Tailwind CSS 4 frontend scaffold and visual design kit.

**Exit criteria**
- [x] Every step below (`P0.1`–`P0.4`) is ticked.
- [x] Baseline river, turn, and flop solve times, exploitability curves, and peak RSS (`f32` and `i16`) are recorded in `docs/benchmarks.md`.
- [x] Engine cancellation, streaming progress, shared `engine::query`, and `.fpsol` binary storage pass tests with `fingerprint.rs` intact.
- [ ] CI passes on `main` for both Rust (`cargo fmt`, `clippy -D warnings`, `cargo test --release`) and Web (`pnpm check`, `pnpm lint`, `pnpm test`, `pnpm build`, Playwright smoke).

- [x] **P0.1 · Upstream seed, reference import, and workspace hygiene** · Depends on: none
  - [x] Root FeltPrep's independent Git history at a clean snapshot of `ucsandman/postflop` (`5fc7ee3`), preserving Wes Sander's copyright and MIT `LICENSE`.
  - [x] Import `MatthewPDingle/GTOpen` (`5983432`, Apache-2.0) into `reference/gtopen/` (excluding multi-gigabyte raw research dumps and binary neural-net weights, documented in `reference/README.md`) and exclude it from root `Cargo.toml` so it builds independently as a cross-check solver.
  - [x] Organize upstream Next.js `web/`, `site/`, and `docs/` under `reference/postflop-*` so root `web/` and `docs/` are clean for FeltPrep while keeping every upstream reference accessible.
  - [x] Pin Rust toolchain (`rust-toolchain.toml` `1.99.1`, `rustfmt.toml`), record upstream notices in `licenses/`, clean `.gitignore`, author `BUILD.md`, `AGENTS.md`, `README.md`, `docs/roadmap.md`, and `docs/build-history.md`, and verify the baseline Rust workspace test suite passes.
  Evidence (2026-12-01): Rooted `main` at a clean independent snapshot of `ucsandman/postflop@5fc7ee3`, imported `reference/gtopen/` at `5983432` (17 MB, zero files >2 MB, `cargo metadata` verified), organized upstream web/site/docs under `reference/postflop-*`, and ran `cargo test --release --workspace --locked` on Rust `1.99.1`: **160 passed, 0 failed, 3 ignored** (`engine` 143 unit + 5 fingerprint + 5 locking + 1 milestone4; `solver-cli` 6).
  CI: pending (CI workflow lands at `P0.4`).

- [x] **P0.2 · Reproducible baseline benchmarks (river, turn, flop) and memory telemetry** · Depends on: P0.1
  - [x] Add cross-platform peak-RSS reporting (`mach_task_basic_info` / `getrusage` on macOS, `/proc/self/status` `VmHWM` on Linux, `K32GetProcessMemoryInfo` on Windows) to a reusable helper so memory figures are real measurements on both this Mac and `ubuntu-vm`.
  - [x] Commit canonical representative spot configs under `benchmarks/spots/`: `river-srp.toml` (realistic river spot), `turn-srp.toml` (based on `web-fixture.toml` Qs Jh 2h 8c SRP), `flop-small.toml` (fast CI/dev flop spot), and `flop-srp.toml` (`milestone4.toml` Qs Jh 2h 830k-node flop spot), plus a reproducible benchmark binary or `solver bench` subcommand reporting tree build time, node/board counts, theoretical array bytes, measured peak RSS, wall time, ms/iter, and measured exploitability at fixed targets (`0.5%`, `0.3%`, `0.1%` pot) for both `f32` and `i16`.
  - [x] Run the ignored 1M-hand evaluator oracle verification (`verify_1m`) and `bench_eval` on this Mac, plus the canonical river, turn, and flop benchmarks (at `nice -n 19`), and record all measured baseline numbers and hardware specs in `docs/benchmarks.md`.
  Evidence (2026-12-01): Added `engine::telemetry` (macOS `mach_task_basic_info` + `getrusage`, Linux `/proc/self/status`, Windows `K32GetProcessMemoryInfo`), `benchmarks/spots/{river-srp,turn-srp,flop-small,flop-srp}.toml`, and `solver bench`. Verified `verify_1m` (1M hands, 0 mismatches, 3.56 s), `bench_eval` (59.00 M evals/s best), and all 4 canonical spots in `f32`/`i16` (`flop-srp` 830k nodes: `f32` 1,494 MiB peak RSS / 0.2159% pot at 400 iters, `i16` 835 MiB peak RSS / 0.6106% pot) under heavy concurrent Mac load (`nice -n 19`) in `docs/benchmarks.md`.
  CI: pending (CI workflow lands at `P0.4`).

- [x] **P0.3 · Server-ready engine primitives, shared query layer, and `.fpsol` binary format** · Depends on: P0.2
  - [x] Add lock-free cancellation (`&AtomicBool`) and structured progress reporting (`SolveProgress`: iteration, elapsed_ms, exploitability/NashConv chips & % pot, per-player `gain`, root EVs) to `engine::cfr::Solver` (`run_with_cancel`), plus `Solver::from_checkpoint` / `continue_solve` warm-start continuation without restarting regret/strategy accumulators. Verify all 5 `engine/tests/fingerprint.rs` tests stay bit-identical.
  - [x] Lift pure inspection logic out of `wasm/src/lib.rs` into `engine::query` (`SolutionView`, `tree_stats` memory preflight for both `f32` and `i16`, node metadata, action % pot labels, reach vectors, `combo_evs`, `combo_ev_weights`, exact showdown **combo equity**, **EQR = EV / Equity**, **hand-category classification** for made hands & draws, **blocker impact scores**, **runout hotness**, and **instant Max-Exploit Best Response** against a locked profile). Update `wasm/` and `cli/` to call `engine::query` so there is one authoritative implementation everywhere.
  - [x] Implement FeltPrep's versioned binary solution archive format (`.fpsol`: magic bytes `"FPSOL\0"`, format version, zstd-compressed config/meta + compact strategy table with node offset index + SHA-256 integrity checksum), full structure-guard validation on load, and lossless round-trip conversion to/from `Solution` JSON v1/v2/v3. Measure file size and load latency on `fixture-turn.json` (11.2 MB JSON) and a flop solve, targeting ≥5× size reduction and <50 ms turn load time; record in `docs/benchmarks.md`.
  Evidence (2026-12-01): Added `Solver::run_with_cancel`, `SolveProgress`, `SolverCheckpoint` / `from_checkpoint` / `continue_solve`, `br::best_response_policy`, `NlheGame::showdown_equity`, `engine::query` (wired into `wasm/` and `cli/`), and `engine::binary` (`.fpsol` with 4-lane `f32` byte-shuffle, zstd level 6, SHA-256 pre-decompress check, zip-bomb cap, and full structure guard; pinned `zstd 0.13.6` + `sha2 0.10.9` in `licenses/rust-crates.md`). Verified **172 passed, 0 failed, 3 ignored** across the workspace plus all 5 `fingerprint.rs` tests bit-identical (default and `--no-default-features`), and `.fpsol` benchmarks in `docs/benchmarks.md` (`fixture-turn.json`: 10.75 → 2.64 MiB / 4.06× lossless, 7.18 ms load; `flop-small.toml`: 89.95 → 6.69 MiB / 13.44×, 33.06 ms load).
  CI: pending (CI workflow lands at `P0.4`).

- [x] **P0.4 · CI pipeline, SvelteKit 3 + Svelte 5 scaffold, and FeltPrep visual design kit** · Depends on: P0.1
  - [x] Bring the seeded Rust workspace cleanly onto Rust `1.99.1` `rustfmt` and `clippy` (resolving the 7 Rust `1.99.1` clippy lints in `engine/src/{cards,config,evaluator,icm}.rs` while keeping `fingerprint.rs` bit-identical), then add `.github/workflows/test.yml` and `.github/ci-changes.py` (with unit tests) running path-filtered jobs: `rust` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --release --workspace --locked`), `web` (`pnpm check`, `pnpm lint`, `pnpm test`, `pnpm build`), and `e2e` (Chromium, Firefox, WebKit; desktop + mobile), skipping heavy jobs on prose-only pushes.
  - [x] Scaffold `web/` with pinned versions matching `ubuntu-vm` (`web/.node-version` `26.13.1`, `pnpm 12.18.0`, `web/pnpm-workspace.yaml` with `saveExact: true` and `engineStrict: true`, SvelteKit `3.4.0`, Svelte `5.58.1`, strict TypeScript `6.0.3`, Tailwind CSS `4.3.5` via `@tailwindcss/vite`, `@sveltejs/adapter-static`, Vitest `5.1.1`, Playwright `1.65.1`, `@axe-core/playwright` `4.14.1`, ESLint + Prettier).
  - [x] Build FeltPrep's visual design kit (`web/src/styles/theme.css`, `kit.css`, `docs/design.md`), code-drawn **4-color SVG card deck** + icons generator (`web/scripts/art/`, `pnpm art`, with `art.spec.ts`), WCAG 2.2 AA contrast verification (`theme.spec.ts`), strict inline-code build guard (`web/scripts/check-inline-code.js` enforcing zero inline scripts/styles), and a live `/style` reference page showing palette, typography, cards, action pills, 13×13 sample cells, and form controls. Verify zero axe violations on `/style`.
  Evidence (2026-12-01): Resolved all Rust `1.99.1` clippy lints and formatted the workspace (`2652402`, 5/5 `fingerprint.rs` bit-identical), added `.github/workflows/test.yml` + `.github/ci-changes.py` (8/8 unit tests + `actionlint` clean), and scaffolded `web/` (SvelteKit `3.4.0`, Svelte `5.58.1`, TypeScript `6.0.3`, Tailwind `4.3.5`, 52 4-color SVG cards + 10 icons, `theme.spec.ts`, `art.spec.ts`, strict CSP boot externalizer + `check-inline-code.js`, `/style`, `docs/design.md`, `licenses/web-packages.md`). Verified `pnpm check` (0 errors), `pnpm lint` (0 errors), `pnpm test` (6/6 passed), `pnpm build` (strict CSP passed), and `pnpm e2e --project chromium --project chromium-phone` (6/6 passed with zero axe WCAG 2.2 AA violations and zero live `securitypolicyviolation` events).
  CI: pending (run triggered on push).

---

## Phase 1 · Rust API server, authentication, and solution storage

**Goal:** Build `feltprep-api` (`server/` crate), a fast, safe, self-hostable native Rust server exposing tree preflight, streaming cancelable solves, PostgreSQL 18 + `.fpsol` solution persistence, warm LRU tree inspection, curated pre-solved examples, and hosted Google/email authentication with strict subscription entitlement gating (`D-14`).

**Exit criteria**
- [ ] Every step below (`P1.1`–`P1.4`) is ticked.
- [ ] `feltprep-api` runs locally against PostgreSQL 18 in both `selfhost` and `hosted` modes, passes full Rust integration tests (`cargo test --release -p feltprep-server`), enforces memory, concurrency, and subscription/auth boundaries, and documents every endpoint in `docs/api.md`.

- [x] **P1.1 · Axum server skeleton, PostgreSQL 18 schema, and health/config endpoints** · Depends on: P0.3, P0.4
  - [x] Add `server/` workspace crate (`feltprep-server`, binary `feltprep-api`) using pinned `axum`, `tokio`, `tower-http`, `sqlx` (PostgreSQL 18 with checked SQL migrations in `server/migrations/`), `tracing`, and `engine`.
  - [x] Support explicit `FELTPREP_MODE=selfhost|hosted` configuration (`D-14`). Implement `GET /healthz` (returns `{"status":"ok","revision":"<git-sha>","database":"ok","mode":"...","active_solves":0,"queued_solves":0,"memory_budget_mb":...}` with `cache-control: no-store`, `503` on DB failure), `GET /api/v1/config` (engine version, mode, enabled auth providers, limits, storage modes, payout/sizing/range presets), optional `--static-dir` serving for local/Docker self-hosting, and `FELTPREP_CANDIDATE=1` read-only startup check mode for zero-downtime candidate verification in `deploy/update.sh`.
  - [x] Enforce security baseline from day one: strict `Origin` validation on unsafe HTTP methods (`POST`/`PATCH`/`DELETE`), request body size caps, per-IP hashed rate limiting (never logging raw IPs), and clean `SIGTERM`/`SIGINT` graceful shutdown.
  Evidence (2026-12-01): `server/` (axum `0.8.9`, tokio `1.54.1`, sqlx `0.9.1`, tower-http `0.7.1`; licenses in `licenses/rust-crates.md`) with migration `0001_solve_jobs.sql`, `feltprep-api serve|migrate`, `/healthz` (DB + schema readiness, `503` when degraded), `/api/v1/config` (limits + 3 sizing / 4 range / 4 payout presets), `--static-dir` with SvelteKit `200.html` fallback, candidate mode (`503 not_accepting`, no migrations or reconciliation), Origin guard, salted-SHA-256 IPv4 / IPv6-`/64` token buckets, strict CSP headers, and SIGTERM drain. Verified by 10 unit + 11 PostgreSQL 18.7 integration tests and by running the release binary with `--static-dir web/build` (`/healthz`, `/api/v1/config`, `/style`).
  CI: pending (first run with the PostgreSQL 18 service on push).

- [x] **P1.2 · Memory preflight, async solve queue, SSE progress stream, and cancellation** · Depends on: P1.1
  - [x] Implement `POST /api/v1/preflight`: validates `SolveConfig` (including `[[locks]]` and `[tournament]`), calls `engine::query::tree_stats`, and returns exact node counts, board count, combo counts, `f32` and `i16` byte totals, server `memory_budget_mb`, and a clear fit/refusal verdict before allocating solver arrays.
  - [x] Implement a bounded `JobManager`: enforces `FELTPREP_MAX_SOLVE_MEM_MB`, `FELTPREP_MAX_CONCURRENT_SOLVES` (default 1 on `ubuntu-vm`), `FELTPREP_MAX_QUEUE_LEN`, and `FELTPREP_THREADS` (dedicated Rayon pool so solving never starves Tokio HTTP/SSE tasks!). Persist job status and `user_id` ownership in PostgreSQL (`solve_jobs` table) and reconcile interrupted `running`/`queued` rows cleanly on startup.
  - [x] Implement `POST /api/v1/solves`, `GET /api/v1/solves/:id`, `GET /api/v1/solves/:id/events` (Server-Sent Events streaming live `queued`, `started`, `progress` with measured exploitability/NashConv & root EVs, `completed`, `cancelled`, `failed` + keepalive heartbeats), `POST /api/v1/solves/:id/cancel` (triggers `AtomicBool` and optionally snapshots current solution if ≥1 report ran), and `POST /api/v1/solutions/:id/resume` ("Solve Deeper" to a tighter target). Integration tests exercise full solve, live progress events, mid-solve cancel, memory-budget rejection (`422`), and queue backpressure (`429`).
  Evidence (2026-12-01): FIFO `JobManager` (memory + concurrency budgets, `422 memory_budget_exceeded` before allocation, `429 queue_full`), `solve_jobs` ledger with restart reconciliation, SSE `snapshot` + live events, cancel-with-snapshot, and Solve Deeper from the new lossless `engine::checkpoint` `.fpckpt` codec (bit-identical resume in `f32` and `i16`; atomic `.fpsol` + `.fpckpt` writes). Verified via `server/tests/api.rs` (11/11) and the release binary on `turn-srp`: 200 iterations streamed to 0.3816% pot in 3.8 s, resume to 0.1924% at 290 iterations, SIGTERM mid-solve snapshotted 164 iterations and exited in 150 ms.
  Remaining risk: preflight builds the full game tree, so an adversarial sizing config can cost memory before the budget check; two-permit gate for now, revisit in `P6.3`.
  CI: pending (first run with the PostgreSQL 18 service on push).

- [ ] **P1.3 · Solution library persistence, warm LRU cache, inspection API, and curated example** · Depends on: P1.2
  - [ ] Persist solved spots atomically as `.fpsol` files under `FELTPREP_DATA_DIR/solutions/<id>.fpsol` with PostgreSQL `solutions` metadata (`id`, `user_id`, `slug`, `title`, `notes`, `tags`, `street`, `board`, `pot`, `effective_stack`, `payoff_unit`, `iterations`, `exploitability_pct`, `storage_mode`, `file_bytes`, `is_featured`, `created_at`). Scope private solutions strictly to their owning `user_id` (while `is_featured = true` bundled examples are readable by everyone), and enforce per-user storage quotas (`Q-6`).
  - [ ] Implement a memory-bounded LRU cache of loaded `SolutionView`s so navigating nodes, combos, EVs, equity, EQR, blockers, and runouts hits RAM in **< 10 ms** and automatically evicts cold solutions under memory pressure.
  - [ ] Expose full inspection & interoperability endpoints (documented in `docs/api.md` with typed OpenAPI/TS schema parity):
    - `GET /api/v1/solutions` (paginated, scoped to current user + featured examples; filterable by street, board, tag), `GET /api/v1/solutions/featured`, `GET /api/v1/solutions/:id`, `PATCH /api/v1/solutions/:id`, `DELETE /api/v1/solutions/:id`
    - `GET /api/v1/solutions/:id/nodes/:node` (node info, actions with `% pot`, chance cards, live combos + reach, action-major strategy, 13×13 aggregated cell matrix)
    - `GET /api/v1/solutions/:id/nodes/:node/analysis` (per-combo action EVs weighted strictly by `combo_ev_weights`, EV regret, showdown equity, EQR, hand-category summary, blocker impact scores)
    - `GET /api/v1/solutions/:id/nodes/:node/runouts` (52-card runout EV & strategy shift matrix for full range or a selected combo)
    - `GET /api/v1/solutions/:id/export?format=fpsol|json` and `POST /api/v1/solutions/import` (validates structure guard and size limits on upload; full compatibility with `solver` CLI JSON v1/v2/v3)
  - [ ] Register every finished job's `.fpsol` (written by `P1.2` under `FELTPREP_DATA_DIR/solutions/<solution_id>.fpsol`) as a `solutions` row, and bound disk use from `.fpckpt` warm-start checkpoints (counted in per-user storage, pruned by TTL or LRU; Solve Deeper then answers `409 checkpoint_unavailable`).
  - [ ] Generate and bundle a curated pre-solved Turn example spot (`solutions/examples/turn-srp-qjh2h8c.fpsol`, solved to ≤0.15% pot) that `feltprep-api` seeds idempotently on boot so `GET /api/v1/solutions/featured` works out of the box with zero authentication.

- [ ] **P1.4 · User accounts, Google OAuth, email login, and hosted subscription entitlement guard** · Depends on: P1.3 · Uses D-14, Q-7, Q-8
  - [ ] Add PostgreSQL 18 schema & SQLx migrations for `users` (`id`, `email` normalized lowercase unique, `display_name`, `role`: `member|owner`, `created_at`), `oauth_identities` (`provider`: `google` (+ optional `github`), `provider_subject`, `user_id`), `sessions` (opaque random token stored strictly as SHA-256 hash, `expires_at`, `revoked_at`, issued in `fp_session` cookie with `HttpOnly`, `SameSite=Lax`, `Secure` outside loopback), `email_login_tokens` (SHA-256 hashed 6-digit OTP + magic-link token, 10-minute expiry, single-use, rate-limited per email and hashed IP), and `subscriptions` (`user_id`, `stripe_customer_id`, `stripe_subscription_id`, `status`: `none|trialing|active|past_due|canceled`, `current_period_end`).
  - [ ] Implement slick passwordless auth endpoints:
    - **Sign in with Google** (`GET /api/v1/auth/google/start`, `GET /api/v1/auth/google/callback`): full OAuth 2.0 / OIDC Authorization Code flow with PKCE (`S256`), signed `state` + `nonce` cookies, verified `id_token` / `email_verified`, account linking by verified email.
    - **Email login** (`POST /api/v1/auth/email/start`, `POST /api/v1/auth/email/verify`): sends a 6-digit one-time code + one-click magic link via configured SMTP/email adapter (`Q-7`, console log in local dev/test), constant-time hash comparison, zero account enumeration in responses.
    - **Session lifecycle** (`GET /api/v1/auth/me` returning email, role, entitlement status `can_solve`, subscription state, storage usage; `POST /api/v1/auth/logout`; optional Passkeys / WebAuthn registration & sign-in if cleanly supported under `Q-8`).
  - [ ] Enforce the **`FELTPREP_MODE=hosted` entitlement middleware** strictly across all compute and private-write endpoints:
    - **Zero unauthenticated solves (`D-14`):** `POST /api/v1/solves`, `POST /api/v1/preflight`, `POST /api/v1/solutions/:id/resume`, `POST /api/v1/solutions/:id/exploit`, `POST /api/v1/solutions/import`, `POST /api/v1/reports`, and all private solution mutations return `401 Unauthorized` when signed out and `402 Payment Required` (or `403` with machine-readable `{"code":"subscription_required"}`) when signed in without an active subscription or `owner` role (`FELTPREP_OWNER_EMAILS`).
    - Private solutions and jobs enforce `row.user_id == session.user_id` on every read/write/SSE stream (returning `404` for other users' IDs so IDs never leak).
    - Under `FELTPREP_MODE=selfhost`, the middleware bypasses subscription checks cleanly (local single-user mode) so anyone cloning the MIT repo runs with zero friction.
    - Rust integration tests verify every endpoint under both `hosted` (anonymous → `401`, free user → `402/403`, active subscriber → `200`, owner → `200`, cross-user access → `404`) and `selfhost` (`200`).

---

## Phase 2 · First complete workflow, live launch at `feltprep.com`, and Stripe subscriptions

**Goal:** Deliver the complete end-to-end FeltPrep experience — open `https://feltprep.com` to a curated solved spot ready to study, sign in effortlessly with Google or email, configure and solve a custom heads-up spot on the Rust server (starting with turn, extending seamlessly to river and flop) with live measured exploitability and cancel, inspect every node/combo/EV/runout, save and reopen instantaneously — launch live at `https://feltprep.com` with zero public visitor solves, and wire Stripe subscriptions for paid access.

**Exit criteria**
- [ ] Every step below (`P2.1`–`P2.5`) is ticked for the live launch (and `P2.6` once the owner approves live Stripe pricing/keys).
- [ ] `https://feltprep.com` is live over HTTPS on `ubuntu-vm`, passes `deploy/smoke.sh` and `pnpm e2e:live`, blocks all unauthenticated solves (`401`) while serving featured examples publicly, and satisfies the First Release Goal end-to-end on desktop and mobile browsers (Chromium, Firefox, WebKit) with zero axe serious/critical issues.

- [ ] **P2.1 · The Study Workbench — board, action breadcrumb, 13×13 strategy grid, and combo/runout inspector** · Depends on: P0.4, P1.3
  - [ ] Opening `/` immediately loads the featured pre-solved Turn spot into the Study Workbench with zero splash screen and zero wait.
  - [ ] **Top Context Bar:** crisp 4-color code-drawn SVG **Board cards** + interactive **Action History Breadcrumb** (click any prior action or street to jump back; click any legal action chip displaying its aggregate range frequency `%` to step forward; click a chance card chip to jump to another turn/river card) + compact Spot Stat Strip (pot, effective stack, SPR, OOP/IP root EVs, and measured exploitability `% of pot` / NashConv with explicit `[measured]` provenance).
  - [ ] **Center 13×13 Strategy Grid:** responsive, razor-sharp Svelte 5 grid with proportional stacked action-frequency bars weighted by live combo reach, muted rendering for zero-reach cells, instant hover summary, click-to-pin any hand class (`AA`–`22`, suited above diagonal, offsuit below), OOP/IP range viewer switch, and instant overlay tabs (**Strategy**, **EV**, **EV Loss / Regret**, **Equity**, **EQR**). Every cell average follows `combo_ev_weights` (never bare reach), verified by Vitest unit tests with ≥2 differently weighted combos in one cell.
  - [ ] **Right Inspector Drawer:** clicking any hand class shows every live **individual suit combo** (`AhKh`, `AsKs`, …) with 4-color suit pips, reach weight, per-action frequencies, exact per-action EVs, EV diff vs best action, equity & EQR; plus a **52-Card Runout Explorer** colored by EV/frequency shift with keyboard `←`/`→` stepping across runouts and `↑`/`↓` stepping across combos.
  - [ ] Deep-link URL state (`?sol=<id>&node=<id>&hand=AKs&view=strategy`) surviving reload and browser Back/Forward cleanly.

- [ ] **P2.2 · One-screen Custom Spot Setup, live solve progress, and cancel** · Depends on: P2.1
  - [ ] Build the one-screen **New Spot / Setup** view:
    - Interactive 52-card **Board Picker** (3, 4, or 5 cards; instant street detection; clear dead-card conflict feedback).
    - **OOP & IP Range inputs** with live 13×13 preview grid, combo count & `%` of 1,326, PioSOLVER/Equilab syntax parsing with inline validation errors, and 1-click curated preflop spot presets (BTN vs BB SRP, CO vs BTN 3BP, SB vs BB BvB, UTG vs BB SRP).
    - Pot, Effective Stack, optional Rake (`%` + cap), and optional Tournament ICM block (payout presets, seat stacks, OOP/IP seat indices, live client+server validation mirroring `Tournament::validate` and `ICM_WORK_BUDGET`).
    - **Sensible Bet-Size Defaults** (1-click Simple / Standard / Deep sizing presets) with a collapsible **Advanced Tree Controls** drawer (per-player per-street bet/raise/donk `%`, explicit all-in toggles, all-in threshold `%`, raise cap, `f32`/`i16` storage selector, target exploitability `% of pot`, max iterations, report interval).
    - Live **Memory & Tree Preflight** readout (`/api/v1/preflight`, debounced) displaying node count, live root combos, exact RAM needed (`f32` vs `i16`), and server budget fit before starting.
  - [ ] **Live Solve Runner:** submitting starts `POST /api/v1/solves` and streams `/api/v1/solves/:id/events` into an inline progress panel with a real SVG **Measured Exploitability Convergence Curve**, iteration counter, elapsed time, live OOP/IP EVs, queue position (if queued), and a responsive **Cancel** button (cancels immediately on the server; offers "Inspect partial snapshot" if a report completed, or returns cleanly to setup). Once converged, opens straight into the Study Workbench with a **Solve Deeper** action.

- [ ] **P2.3 · Save, reopen, Solution Library, and slick Sign-in / Account UI** · Depends on: P1.4, P2.2
  - [ ] Add a clean **Library** drawer/route listing curated examples and the signed-in user's saved solutions (filter by street, board, search query, chipEV vs ICM, tags), showing board cards, pot/stack, measured exploitability, iterations, file size, and date.
  - [ ] Support **Save / Rename / Tag / Notes**, **Delete** (with confirmation), **Duplicate to Setup** ("Edit & Re-solve"), **Download** (`.fpsol` or `postflop`-compatible `.json`), and **Upload / Import** (`.fpsol` or `.json` from CLI, displaying clear structure-guard errors on tampered/mismatched files). Reopening any saved solution loads straight into the Study Workbench in <100 ms with zero re-solving.
  - [ ] Build the slick **Sign-in & Account** sheet (shown when `mode == "hosted"`): 1-click **Continue with Google**, clean **Continue with Email** (enter email → enter 6-digit code or click magic link), account status pill (email, subscription tier, storage used, Sign out, Manage Billing link once `P2.6` lands). When signed out or unsubscribed on `feltprep.com`, the Spot Setup / Solve button displays an honest, frictionless callout ("Sign in & subscribe to solve custom spots on feltprep.com — or clone and self-host free under MIT") instead of failing opaquely.

- [ ] **P2.4 · River, Turn, and Flop end-to-end polish and Playwright browser suite** · Depends on: P2.3
  - [ ] Generate and bundle curated **River** and **Flop** (`i16` compressed, ≤0.3% pot) example spots alongside the Turn example so all three starting streets are immediately explorable on first visit without signing in.
  - [ ] Verify multi-street Flop → Turn (49 runouts) → River (48 runouts) navigation, memory preflight refusal on oversized trees, `i16` badge labelling, and responsive layouts from desktop (`1440×900`) to tablet (`1024×768`) and phone (`390×844`).
  - [ ] Add full Playwright E2E suite (`web/e2e/`) across Chromium, Firefox, and WebKit (desktop + phone) testing: instant featured spot load (unauthenticated) → unauthenticated solve blocked (`401`) → email login & subscribed session → combo drill-down → runout stepping → custom river & turn solve with live SSE exploitability → mid-run cancel of a flop solve → save → page reload → instant reopen → JSON export/import round-trip → WCAG 2.2 AA (`@axe-core/playwright` zero serious/critical issues) → zero CSP violations or console errors.

- [ ] **P2.5 · Provision `ubuntu-vm` and launch live at `https://feltprep.com`** · Depends on: P2.4 · Uses D-14, Q-3, Q-7
  - [ ] Verify loopback port `127.0.0.1:4326` is free on `ubuntu-vm` (`ss -tlnp`) and provision PostgreSQL 18 (`feltprep` + `feltprep_test`, 4 least-privilege roles `feltprep_owner`/`migration`/`api`/`test`) via idempotent `deploy/setup-database.sh`, storing credentials, `FELTPREP_MODE=hosted`, Google OAuth client secrets, SMTP credentials, and `FELTPREP_OWNER_EMAILS` in root-only `/etc/web-apps/feltprep/{api,migration,test}.env`, and solution storage under `/var/lib/feltprep/solutions/`.
  - [ ] Write hardened `deploy/feltprep-api.service` (`DynamicUser=yes`, `StateDirectory=feltprep`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`, `PrivateDevices=true`, `SystemCallFilter=@system-service`, `MemoryHigh=5G`, `MemoryMax=6G`, `Nice=10`, `CPUWeight=50` so sibling sites stay snappy), `deploy/feltprep.com.caddy` (serving static Svelte build from `/srv/feltprep.com/current/web/`, reverse-proxying `/api/*` and `/healthz` to `127.0.0.1:4326` with SSE flush support, strict CSP/security headers, and rate limits), `deploy/update.sh` (9-step fix-forward release pipeline matching `rivermind-poker`/`hollerkey`, **restarting `feltprep-api` only when the Rust binary, migrations, or unit changed** so UI-only deploys never interrupt running solves!), and `deploy/smoke.sh`.
  - [ ] Register `feltprep.com` in `ubuntu-vm-backup` (`config/applications.json`, `config/paths.txt` for `/var/lib/feltprep/`) and `status.dunamismax.com` monitoring, deploy `origin/main` to `https://feltprep.com`, and verify live with `deploy/smoke.sh https://feltprep.com` and `pnpm e2e:live` (confirming featured examples load publicly, unauthenticated `POST /api/v1/solves` returns `401`, owner login solves/saves/reopens live, and `rivermindpoker.com` and `hollerkey.com` remain completely healthy).

- [ ] **P2.6 · Stripe subscriptions, Customer Portal, and billing webhooks** · Depends on: P2.5 · **Owner gate:** live Stripe account, pricing, products, and keys (`D-11`, `D-14`, `Q-6`)
  - [ ] Implement Stripe billing endpoints in `feltprep-api` (active strictly when `FELTPREP_MODE=hosted`, omitted/no-op in `selfhost` mode):
    - `POST /api/v1/billing/checkout` (authenticated user → creates/reuses Stripe Customer and returns hosted Stripe Checkout session URL for configured monthly/annual price IDs).
    - `POST /api/v1/billing/portal` (authenticated subscriber → returns Stripe Customer Portal URL to manage payment method, switch plan, or cancel cleanly).
    - `POST /api/v1/billing/webhook` (verifies `Stripe-Signature` HMAC-SHA256 with replay-window tolerance against `STRIPE_WEBHOOK_SECRET`, idempotently handles `checkout.session.completed`, `customer.subscription.created`, `updated`, `deleted`, and `invoice.payment_failed`, updating PostgreSQL `subscriptions` atomically so access grants and revokes immediately without stale cache).
  - [ ] Build clean `/pricing` (prerendered public overview comparing **Self-Host Free (MIT)** vs **FeltPrep Hosted Pro**) and Account Billing controls (Upgrade, Manage Billing, clear status badge for Active / Past Due / Canceled).
  - [ ] Verify end-to-end with automated Rust webhook-signature & idempotency tests + Playwright tests against a mock/test Stripe flow; with explicit owner approval, configure live Stripe products, webhook endpoint, and keys in `/etc/web-apps/feltprep/api.env` and verify one real subscribe → solve → portal flow on `https://feltprep.com`.

---

## Phase 3 · Best-in-class study tools

**Goal:** Elevate FeltPrep from a clean single-spot solver into the finest postflop study studio available — tactile range painting, effortless node locking with instant max-exploit previews, side-by-side comparisons, hand-category/equity/blocker analytics, and interactive training drills.

**Exit criteria**
- [ ] Every step below (`P3.1`–`P3.5`) is ticked.
- [ ] All study tools are backed by unit tests (Rust + Vitest) and Playwright E2E coverage, verified live on `https://feltprep.com`.

- [ ] **P3.1 · Studio Range Editor (drag painting, suit-level weights, presets, dead-card awareness)** · Depends on: P2.5
  - [ ] Build a full interactive 13×13 **Range Editor** (studying and surpassing `reference/gtopen/web/js/range_editor.js` and `rangelab.rs`): click-and-drag brush painting with smooth 0–100% weight slider + quick weight buttons (`100%`, `75%`, `50%`, `25%`, `0%`), toggle-to-erase when clicking a cell already at brush weight, and **suit-level combo popover** to set weights on individual combos (e.g. `AhKh` vs `AdKd`) with visual partial-fill indicators.
  - [ ] Live bidirectional sync with PioSOLVER/Equilab text notation (compact canonical serialization), board dead-card graying with accurate live combo counts & `%`, undo/redo stack, Swap OOP↔IP, Clear, and a searchable **Preflop Range Preset Library** (6-max & HU cash at 50/100/200bb + MTT stack depths, cleanly organized by position & pot type).

- [ ] **P3.2 · Interactive Node Locking and instant Max-Exploit Best Response** · Depends on: P3.1
  - [ ] Add an inline **Lock Node** studio inside the Study Workbench: select target combos by clicking cells, filtering by hand category/suit, or choosing "Entire Range"; adjust action frequencies with linked sliders/inputs summing to 100%; support range-level frequency spread modes (**Proportional scale**, **Least EV loss**, **Least exploitable** — adapting concepts from `reference/gtopen/crates/solver/src/fit.rs` under Apache-2.0 with full notice if code is reused).
  - [ ] Add `POST /api/v1/solutions/:id/exploit` computing the opponent's exact **Max-Exploit Best Response** strategy and EV gain against the pending lock(s) in milliseconds — letting users immediately inspect how to punish a leak before deciding whether to run a full equilibrium re-solve.
  - [ ] Support **Re-solve with Locks** (creating a child/linked solved variant with locks persisted in `[[locks]]` format v2/v3), visible Lock badges in the action breadcrumb & tree, lock history with undo/clear, and strict **spot-fingerprint provenance** so editing board/ranges/sizings flags or clears stale locks rather than silently misapplying them (preventing `reference/postflop-docs/ERRORS.md` #3).

- [ ] **P3.3 · Side-by-Side Comparison Workspace (ranges, sizings, locks, and ChipEV vs ICM)** · Depends on: P3.2
  - [ ] Build a synchronized **Compare** mode placing two solutions (Solution A vs Solution B) side by side with linked breadcrumb/node/runout navigation and a **Delta Grid** mode showing per-cell and per-combo frequency shifts (`Δ%` per action) and EV shifts (`Δ chips` / `% pot`).
  - [ ] Add 1-click **"Compare Variant"** flows from any studied spot: tweak OOP/IP range, bet sizings, rake, or locks → solve variant B → land directly in Compare mode.
  - [ ] Add automatic **ChipEV vs Tournament ICM** companion solving for any ICM spot (mirroring and refining upstream's ICM comparison), displaying the pairwise bubble-factor matrix, required equity shifts, and exact NashConv alongside the chipEV equilibrium.

- [ ] **P3.4 · Hand-Category Breakdown, Range-vs-Range Equity Distribution, and Blocker Inspector** · Depends on: P2.5
  - [ ] Add a **Hand Category Breakdown** panel (powered by `engine::query` hand/draw classification) bucketing both OOP and IP ranges into Made Hands (Straight Flush → High Card / Air, distinguishing Overpair, Top Pair, Middle Pair, Weak Pair) and Draws (Combo Draw, Flush Draw, OESD, Gutshot, Backdoor FD) with stacked action-frequency bars per bucket and click-to-filter on the 13×13 grid.
  - [ ] Add a **Range-vs-Range Equity Distribution** SVG chart (cumulative/sorted equity curve comparing OOP vs IP nut advantage and range polarity) and an **Equity vs EQR** scatter/summary view highlighting hands that over-realize or under-realize equity.
  - [ ] Add a dedicated **Blocker Impact Inspector** showing how holding a selected combo (or any single card of the deck) shifts the opponent's aggregate fold/call/bet/raise frequencies at the current node, plus a ranked "Top Blocker / Unblocker" list for the hero's range.

- [ ] **P3.5 · Practice / Trainer Drill Mode** · Depends on: P2.5
  - [ ] Add a **Train** mode built over any featured or saved solution: deals real reach-weighted combos from the tree (with filters for Hero seat, specific street/node, "Close decisions only", or a pinned exact combo like `AhKd`).
  - [ ] Grade every user decision against the engine's exact action EVs (`Best`, `Good`, `Inaccuracy`, `Mistake`, `Blunder` tiers by EV loss % of pot), track session accuracy & total EV loss, show immediate feedback with full combo frequencies + EVs, and offer a 1-click **"Open in Workbench"** link on any reviewed hand.

---

## Phase 4 · Aggregate flop reports and multi-flop studies

**Goal:** Turn single-board intuition into systematic strategy mastery by solving one setup across canonical weighted flop subsets and analyzing frequencies, EV, equity, and EQR across textures and hand classes.

**Exit criteria**
- [ ] Every step below (`P4.1`–`P4.2`) is ticked.
- [ ] A 47-flop aggregate report runs reliably on `feltprep-api`, survives a server restart mid-report without losing completed flops, and compares cleanly against a second report in the UI.

- [ ] **P4.1 · Canonical flop subsets and crash-resumable Aggregate Report Runner** · Depends on: P2.5
  - [ ] Implement canonical weighted flop subsets (**25**, **47**, **95**, **184**, and all **1,755** canonical flops from `engine::iso::all_canonical_flops`, verifying subset weights reproduce full-1,755 range equity & aggregate EV within documented bounds, with tests and provenance documented in `docs/engine.md`).
  - [ ] Build the `AggregateReportRunner` in `feltprep-api` (`reports` and `report_flops` tables in PostgreSQL 18): preflights per-flop memory budget & estimated total time, solves flops sequentially within the single-solve memory cap so `ubuntu-vm` RAM stays flat, persists each finished flop's summary metrics (root & configured line-node action frequencies, OOP/IP EV, equity, EQR, per-hand-class 169-grid aggregates, texture tags, exploitability) + optional `.fpsol` drill-down archive immediately upon completion, and supports **Pause**, **Cancel**, and **Resume** across server restarts with live SSE progress (`flop 18/47 · As Kd 7h · 0.27% pot · ETA`).

- [ ] **P4.2 · Aggregate Flop Reports UI, Texture Grouping, Report Comparison, and Best-Size Sweep** · Depends on: P4.1, P3.3
  - [ ] Build the **Reports** tab: configure a spot + flop subset (25 / 47 / 95 / 184 / 1,755) + exploitability target, monitor live batch progress, and browse saved reports.
  - [ ] Display weighted aggregate strategy bars, EV, equity, and EQR across all flops at any shared line node, with instant grouping & sorting by **Flop** (with 1-click drill-down into the Study Workbench for that flop!), **High Card** (`A-high`–`6-high`), **Texture** (Monotone / Two-Tone / Rainbow; Paired / Unpaired / Trips; Connected / Disconnected), and **Hand Class** (`AA`–`22` averaged across all flops!).
  - [ ] Add **Compare Two Reports** side by side (e.g., 33% c-bet vs 75% c-bet or raked vs rake-free on the same flop subset) and an optional **Best-Size Sweep** mode measuring which single bet size maximizes EV per flop and the aggregate EV cost of simplifying to one sizing.

---

## Phase 5 · Engine optimization and GTOpen cross-check validation

**Goal:** Measure and systematically accelerate FeltPrep's Rust engine against real river, turn, and flop workloads at fixed exploitability targets — and cross-check correctness and performance head-to-head against `reference/gtopen`.

**Exit criteria**
- [ ] Every step below (`P5.1`–`P5.4`) is ticked.
- [ ] Automated cross-check suite passes against `reference/gtopen` across representative river, turn, and flop spots (with and without rake and node locks).
- [ ] Every adopted optimization has before/after wall time, ms/iter, and peak RSS recorded in `docs/benchmarks.md` with zero accuracy regressions.

- [ ] **P5.1 · Automated cross-check harness against GTOpen (`reference/gtopen`)** · Depends on: P0.3
  - [ ] Build a reproducible cross-check binary/harness (`tools/crosscheck/` or `solver crosscheck`) that compiles `reference/gtopen` (`cargo build --release --manifest-path reference/gtopen/Cargo.toml -p solver --bin solve-cli`), converts a shared benchmark suite of equivalent river, turn, and flop spots (matching ranges, board, pot, effective stack, per-street sizings, all-in threshold units carefully converted per `reference/gtopen/docs/technical_reference.md`, raise cap, rake, and locks) into both engines, and solves both to the same exploitability target (e.g., `0.2%` pot).
  - [ ] Assert and report: exact tree node/action parity, OOP/IP root EV agreement (within target tolerance), node-level strategy frequency agreement, per-combo EV correlation, and side-by-side wall time + peak RSS at equal thread count. Record full results in `docs/benchmarks.md`.

- [ ] **P5.2 · Parallel best-response walk and traversal hot-path optimization** · Depends on: P5.1
  - [ ] Parallelize `engine::br` across outermost chance nodes using the same deterministic parallel-map / sequential-reduce pattern as `cfr.rs` so periodic exploitability checks stop dragging down multi-core flop solve times. Verify bit-identical `ExploitReport` across 1/4/N threads.
  - [ ] Profile `engine::terminal`, `engine::cfr`, and `engine::nlhe` on `benchmarks/spots/flop-srp.toml`; evaluate precomputed showdown strength-group boundaries (avoiding repeated binary search/branching in showdown sweeps), zero-opponent-reach subtree skipping on read-only CFV/BR traversals, and cache-line/SIMD-friendly inner combo loops. Keep only changes measured faster with all `fingerprint.rs` and GTOpen cross-check tests green; record before/after numbers in `docs/benchmarks.md`.

- [ ] **P5.3 · Exact suit isomorphism inside the postflop CFR tree** · Depends on: P5.2
  - [ ] Wire exact suit-isomorphism folding into `NlheGame` chance-node expansion whenever the board and both players' ranges share suit symmetry (e.g., two-tone and monotone flops, unpaired rainbow turns): solve canonical runout branches once and mirror back to isomorphic runouts with exact combo-suit permutation maps (preserving bit-exact equivalence with non-isomorphic solving, and disabling cleanly on asymmetric suit-specific ranges or locks).
  - [ ] Verify exact EV and strategy equivalence against the non-isomorphic solver (and against GTOpen on monotone, two-tone, and rainbow boards), measuring wall-time and peak-RAM savings on two-tone (`~1.4×` target) and monotone (`~2.2×` target) flops in `docs/benchmarks.md`.

- [ ] **P5.4 · Algorithm and quantization benchmarks (DCFR vs PCFR+ vs CFR+, stochastic `i16`, ICM `i16`)** · Depends on: P5.3
  - [ ] Implement **PCFR+** (Predictive CFR+) and **CFR+** alongside default **DCFR** as selectable solver algorithms in `engine::cfr`, and benchmark wall time & iterations to `0.3%` and `0.1%` of pot across `benchmarks/spots/`. Keep whichever reaches target fastest as the recommended default (with DCFR always available and `fingerprint.rs` preserved).
  - [ ] Evaluate deterministic reproducible stochastic rounding for `StorageMode::I16` (comparing quantization floor against `f32` on river, turn, and flop spots), and measure `i16` parity specifically under **Tournament ICM** so either `i16`+ICM is verified with a documented error bound or explicitly gated on evidence. Record all tables in `docs/benchmarks.md`.

---

## Phase 6 · Operations hardening, self-hosting kit, and 1.0 release

**Goal:** Package FeltPrep for effortless third-party self-hosting, harden `feltprep.com` with verified backups, load tests, and a full security/accessibility/license audit, and ship `v1.0.0`.

**Exit criteria**
- [ ] Every item in the [1.0 release checklist](#10-release-checklist) is ticked.

- [ ] **P6.1 · Turnkey self-hosting kit (`deploy/docker/` and `docs/self-hosting.md`)** · Depends on: P2.5
  - [ ] Build a clean multi-stage `deploy/docker/Dockerfile` (compiling Rust `feltprep-api` release binary + static Svelte `web/` bundle into a slim unprivileged runtime image), `deploy/docker/compose.yaml` (`feltprep` defaulting to `FELTPREP_MODE=selfhost` with zero subscription wall, PostgreSQL 18, Caddy automatic TLS), `.env.example`, and `deploy/docker/Caddyfile.example`.
  - [ ] Write `docs/self-hosting.md` covering both 5-minute Docker Compose setup and bare-metal Linux systemd + Caddy + PostgreSQL 18 setup, `FELTPREP_MODE=selfhost` vs `hosted`, memory sizing (`FELTPREP_MAX_SOLVE_MEM_MB`, `FELTPREP_THREADS`), and backup/restore.
  - [ ] Verify a clean end-to-end bring-up from scratch in Docker (`FELTPREP_MODE=selfhost`): solve a custom spot with zero login/paywall, save it, restart containers, reopen the saved spot, and verify backup/restore onto fresh volumes.

- [ ] **P6.2 · Observability, backup/restore drill, and shared-host load check** · Depends on: P2.5, P4.1
  - [ ] Add privacy-preserving aggregate counts (`feltprep-api --counts` or Unix admin socket in `RuntimeDirectory`: solutions count, disk bytes, solves completed/cancelled/failed, average solve time, cache hit rate — never IPs or personal data), printed by `deploy/update.sh`, and confirm `status.dunamismax.com` monitors `https://feltprep.com` and `/healthz`.
  - [ ] Write and execute `deploy/restore-drill.sh`: restore a nightly `ubuntu-vm-backup` PostgreSQL dump + `.fpsol` directory into a scratch database/directory, start a candidate `feltprep-api` on `4499`, verify every restored solution loads and passes its structure guard, then clean up.
  - [ ] Run a staging load & resilience check (`deploy/load-test.sh`) on `ubuntu-vm`: concurrent browser inspection traffic + queued solves + `SIGTERM` restart mid-solve and mid-aggregate-report, verifying p95 read latency (<50 ms), peak RSS strictly under `MemoryMax`, clean job recovery, and zero impact on `rivermindpoker.com` and `hollerkey.com`. Record measurements in `docs/benchmarks.md`.

- [ ] **P6.3 · Security, accessibility, license audit, and reference cleanup** · Depends on: P3.5, P4.2, P5.4, P6.1 · Uses D-13, Q-5
  - [ ] Run `cargo audit`, `pnpm audit`, `systemd-analyze security feltprep-api`, HTTP header / CSP / CORS / rate-limit review, auth & subscription boundary verification (Google OAuth PKCE/state/nonce, email OTP brute-force limits, session cookie flags, cross-user isolation, Stripe webhook HMAC & replay checks, confirming zero unauthenticated solves on `hosted` mode), and upload-fuzzing / path-traversal checks on `.json`/`.fpsol` import endpoints. Fix or document every finding in `docs/security-review.md`.
  - [ ] Run a full WCAG 2.2 AA accessibility pass (`@axe-core/playwright` across Workbench, Setup, Range Editor, Node Lock, Compare, Reports, Train, Library, Sign-in/Account, Pricing, and public pages) plus full keyboard-only walkthrough.
  - [ ] Add `pnpm notices` (`web/scripts/third-party.js` writing `licenses/browser-packages.txt`, served at `/third-party-notices.txt`, failing client builds on unlisted packages/versions), audit every Rust crate and upstream MIT/Apache-2.0 notice in `licenses/`, and carry out `Q-5` regarding `reference/postflop-web`/`site`.

- [ ] **P6.4 · Public documentation, screenshots, and `v1.0.0` release** · Depends on: P6.2, P6.3, P2.6 · **Owner gate:** `v1.0.0` tag and release notes
  - [ ] Add prerendered public pages (`/about`, `/methodology`, `/pricing`, `/self-host`, `/privacy`, `/terms`, `/sitemap.xml`) explaining how FeltPrep works, what `[measured]` means, MIT self-hosting vs hosted subscription, and linking licenses/notices.
  - [ ] Capture crisp high-DPI screenshots of `feltprep.com` into `docs/screenshots/` (Workbench 13×13 grid + combo inspector, Custom Setup + Range Editor, Node Locking + Max-Exploit, Side-by-Side Compare, Aggregate Flop Reports) and polish `README.md`, `CONTRIBUTING.md`, and `CHANGELOG.md`.
  - [ ] Verify every item in the [1.0 release checklist](#10-release-checklist), a green CI run on `main`, and live `https://feltprep.com` (`deploy/smoke.sh` + `pnpm e2e:live`). With explicit owner approval, bump versions to `1.0.0`, tag `v1.0.0`, push to `origin`, and publish release notes.

---

## 1.0 release checklist

- [ ] `https://feltprep.com` opens immediately to a curated pre-solved spot ready to explore with zero sign-up wall, while gating all server-side solves and private libraries behind Google/email login + active subscription (zero public visitor solves, `D-5`, `D-14`).
- [ ] Board cards and action history breadcrumb sit above a crisp 13×13 strategy grid; clicking any hand class shows individual 4-color suit combos, per-action frequencies, exact `combo_ev_weights`-averaged EVs, equity/EQR, blockers, and 52-card runout shifts (P2.1, P3.4).
- [ ] One-screen custom spot setup supports river, turn, and flop starts, sensible bet-size defaults, advanced tree controls, studio Range Editor, optional rake & Tournament ICM, and exact memory preflight (P2.2, P2.4, P3.1).
- [ ] Native multi-threaded Rust engine (`feltprep-api`) solves on `ubuntu-vm`, streaming live measured exploitability (or NashConv for ICM) with working Cancel and Solve Deeper (D-1, D-2, P1.2).
- [ ] Solutions save in compact `.fpsol` binary format + PostgreSQL 18 (strictly scoped to the owning user), reopen instantaneously without re-solving, and round-trip `postflop` JSON v1/v2/v3 cleanly (D-6, P1.3, P1.4, P2.3).
- [ ] Hosted Stripe Checkout, Customer Portal, and verified billing webhooks manage subscriptions cleanly on `feltprep.com` (`P2.6`), while self-hosters run freely under the MIT License (`FELTPREP_MODE=selfhost`, `D-13`, `P6.1`).
- [ ] Interactive Node Locking (with instant Max-Exploit Best Response preview), Side-by-Side Comparison (including ChipEV vs ICM), Practice Trainer, and Aggregate Flop Reports (25/47/95/184/1,755 flops) all work end-to-end (Phases 3–4).
- [ ] Engine correctness and performance are verified by unit/fingerprint tests, reproducible river/turn/flop benchmarks, and automated cross-checks against `reference/gtopen` (Phase 5, `docs/benchmarks.md`).
- [ ] Works across current Chromium, Firefox, and Safari (WebKit) on desktop and mobile; passes WCAG 2.2 AA (`@axe-core/playwright`) and strict CSP; zero third-party trackers (D-4, D-10, P6.3).
- [ ] Turnkey Docker Compose + bare-metal self-hosting kit verified from scratch; `ubuntu-vm` backups verified by restore drill; staging load test and security review on record (P6.1–P6.3).
- [ ] MIT (`LICENSE`, `ucsandman/postflop`), Apache-2.0 (`GTOpen`), and bundled package notices are intact in `licenses/` and `README.md` (D-7, D-13, P6.3).
- [ ] CI passes on `main`; `v1.0.0` tag and release notes published with explicit owner approval (P6.4).

---

## Phase 7 · Research and next-generation engine expansion (post-1.0)

Not gating `v1.0.0`. Evaluated strictly by measurement once the heads-up postflop experience at `feltprep.com` is rock-solid.

- [ ] **P7.1 · GPU acceleration spike and backend (Metal / wgpu / CUDA)** · Depends on: P5.4, P6.4
  - [ ] Run a time-boxed spike evaluating level-synchronous GPU CFR (`wgpu` / Metal on Apple Silicon and/or CUDA studying `reference/gtopen/crates/solver/src/gpu/`) on `benchmarks/spots/flop-srp.toml`.
  - [ ] Ship behind an opt-in feature flag (`--features gpu`) with automatic CPU fallback only if measured ≥3× faster to `0.3%` pot with verified CPU cross-check parity and safe VRAM budget guards.

- [ ] **P7.2 · Preflop Lab and continuation modeling** · Depends on: P6.4
  - [ ] Evaluate 2–9 player preflop solving (169-class blocker-aware trees, rake, antes, straddles, per-seat stacks/side pots, ICM, and flop continuation value models — studying `reference/gtopen/crates/solver/src/preflop/`), clearly labelling every modeling assumption and accuracy limit.
  - [ ] Add one-click **"Send to Postflop Setup"** carrying exact ranges, pot, effective stack, rake, and ICM payouts into the postflop Spot Builder.

- [ ] **P7.3 · Three-player (multiway) postflop solving (experimental)** · Depends on: P6.4
  - [ ] Evaluate 3-way postflop solving with per-seat stacks, side pots, and per-seat best-response gap reporting (building on `engine/examples/multiway_spike.rs` and studying `reference/gtopen/crates/solver/src/multiway/`), labelled transparently as general-sum / non-unique equilibrium.

- [ ] **P7.4 · Restricted Nash Response ("Trust the Read") and player profiles** · Depends on: P3.2, P6.4
  - [ ] Add bounded exploitative solving (Johanson, Zinkevich & Bowling RNR trust dial from 0% GTO to 100% max-exploit against a profile lock, studying `reference/gtopen/crates/solver/src/rnr.rs`) with an interactive EV-vs-worst-case sweep curve.

- [ ] **P7.5 · Hand-history importer and optional offline WASM micro-solver** · Depends on: P6.4
  - [ ] Import standard poker hand histories (including RiverMind Poker exports) directly into Custom Spot Setup (auto-populating board, pot, effective stack, and suggested position ranges).
  - [ ] Evaluate keeping a lean offline browser WASM mode for tiny river spots when working without a server connection.

---

## Handoff log

Newest first. Keep three entries (3–5 short bullets each) and move older ones to [docs/build-history.md](docs/build-history.md), at its marker line.

**2026-12-01 · Built `feltprep-api` (`P1.1`, `P1.2`) and fixed CI.**
- **CI fix:** The first GitHub Actions run failed only because `dtolnay/rust-toolchain@master` needs an explicit `toolchain` input; it now pins `1.99.1`, and the Rust job gains a `postgres:18` service with `FELTPREP_TEST_DATABASE_URL`.
- **Server (`P1.1`):** New `server/` crate (`feltprep-api serve|migrate`): config from `FELTPREP_*`, `/healthz` with schema readiness, `/api/v1/config` with presets, `--static-dir`, candidate mode, Origin guard, salted hashed-IP rate limits, CSP headers, SIGTERM drain. Contract in `docs/api.md`.
- **Solving (`P1.2`):** Preflight, FIFO `JobManager` on a dedicated Rayon pool, `solve_jobs` ledger, SSE (`snapshot` then live events), cancel with snapshot, and Solve Deeper via new `engine::checkpoint` (`.fpckpt`, lossless, bit-identical resume). 21 server tests pass on PostgreSQL 18.7.
- **Not deployed:** nothing can deploy before `P2.5` (no host, Caddy site or `deploy/update.sh` yet). Local test DB: `createdb feltprep_test`, then `FELTPREP_TEST_DATABASE_URL=postgres://localhost/feltprep_test`.
- **Next:** Confirm CI green and close Phase 0, then `P1.3` (`solutions` table registering the `.fpsol` files `P1.2` already writes, LRU cache, inspection endpoints, checkpoint retention, featured example).

**2026-12-01 · Completed Phase 0 (`P0.2`, `P0.3`, and `P0.4`).**
- **Benchmarks & RSS telemetry (`P0.2`, `3f67bc4`):** Added cross-platform `engine::telemetry`, canonical spot configs (`benchmarks/spots/{river-srp,turn-srp,flop-small,flop-srp}.toml`), and `solver bench`; verified `verify_1m` (1M hands, 0 mismatches), `bench_eval` (59.0 M evals/s), and all 4 spots in `f32`/`i16` (`flop-srp` 830k nodes: 1,494 MiB `f32` / 835 MiB `i16` peak RSS) under heavy concurrent Mac load (`nice -n 19`) in `docs/benchmarks.md`.
- **Engine primitives, `engine::query`, and `.fpsol` (`P0.3`, `be06cac`):** Added lock-free `Solver::run_with_cancel`, `SolveProgress`, lossless `SolverCheckpoint` / `from_checkpoint` / `continue_solve`, shared `engine::query` (wired into `wasm/` and `cli/`), and zstd + 4-lane `f32` byte-shuffled `.fpsol` archives (`fixture-turn.json`: 4.06× smaller, 7.18 ms load; `flop-small`: 13.44× smaller, 33.06 ms load; pinned `zstd 0.13.6` + `sha2 0.10.9` in `licenses/rust-crates.md`).
- **CI, SvelteKit 3 scaffold & design kit (`P0.4`):** Cleaned all Rust `1.99.1` clippy lints + `cargo fmt` (`2652402`, 5/5 `fingerprint.rs` bit-identical), added path-filtered `.github/workflows/test.yml` + `.github/ci-changes.py` (8/8 tests + `actionlint` clean), and built `web/` (SvelteKit `3.4.0` using `#lib/*` imports + `vite.config.ts` adapter config, Svelte `5.58.1`, Tailwind `4.3.5`, 52 4-color SVG cards + 10 icons, WCAG 2.2 AA contrast proof, strict CSP boot externalizer + `#svelte-announcer` inline-style strip, and `/style` with zero axe/CSP violations across Chromium desktop & mobile).
- **Next:** Verify `P0.4` CI turns green on `main` (`gh run list --limit 3`), move closed Phase 0 steps to `docs/build-history.md`, and start **`P1.1`** (`server/` Axum + PostgreSQL 18 `feltprep-api`).

**2026-12-01 · Recorded `D-13` (MIT license) and `D-14` (hosted login + paid subscription, zero public visitor solves).**
- **Decided (owner):** Keep the MIT License (`D-13`, closing `Q-1`) so anyone can freely clone and self-host FeltPrep (`FELTPREP_MODE=selfhost`); on hosted `feltprep.com` (`FELTPREP_MODE=hosted`), forbid all public visitor solves and gate solving + private libraries behind passwordless login (Google OAuth + email one-time code / magic link) and a paid Stripe subscription (`D-14`, closing `Q-2`).
- **Updated plan:** Added `P1.4` (accounts, Google OAuth, email login, hosted subscription entitlement middleware) and `P2.6` (Stripe Checkout, Customer Portal, verified webhooks — Owner gate for live pricing/keys), scoped `solutions`/`solve_jobs` by `user_id`, and updated `AGENTS.md`, `README.md`, and `docs/roadmap.md`.
- **Open questions added:** `Q-6` (subscription pricing/storage quota, Owner gate at `P2.6`), `Q-7` (SMTP/email provider for OTP/magic links), and `Q-8` (optional Passkeys/GitHub beside Google + email).
- **Next:** `P0.2` (baseline river/turn/flop benchmarks and macOS peak-RSS telemetry in `docs/benchmarks.md`).
