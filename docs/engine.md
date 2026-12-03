# FeltPrep Solver Engine (`engine/`)

Architecture, mathematical invariants, and canonical flop subset methodology for FeltPrep's pure-Rust postflop GTO solver engine (`engine/`).

## Core architecture

`engine` is a self-contained pure-Rust library (zero HTTP, async, or database dependencies) shared across `feltprep-api` (`server/`), `solver` (`cli/`), and `wasm/`:

- **Game tree & configs (`config.rs`, `tree.rs`, `nlhe.rs`):** Deterministic heads-up postflop NLHE tree construction from `SolveConfig` (river, turn, or flop start; per-street bet/raise/donk sizings; all-in threshold in percent; raise cap; optional percentage/cap rake; exact Malmuth-Harville tournament ICM).
- **Exact-blocker terminal sweeps (`evaluator.rs`, `terminal.rs`):** Table-driven `eval5`/`eval7` (verified 1,000,000/1,000,000 against reference evaluator) and `O(N + M)` inclusion-exclusion fold and rank-sorted showdown sweeps. Zero card-removal approximation.
- **Vector-form Discounted CFR (`cfr.rs`):** Deterministic Rayon parallel-map / sequential-reduce across chance nodes (`f32` and `i16` storage modes, lock-free cancellation, structured `SolveProgress` callbacks, and lossless `.fpckpt` warm-start checkpoints).
- **Independent best-response calculator (`br.rs`):** Every exploitability (ChipEV) and NashConv (Tournament ICM) figure is measured by a separate best-response walk (`D-1`), never asserted from regret magnitude.
- **Compact binary storage (`binary.rs`, `solution.rs`):** `.fpsol` archives (4-lane IEEE-754 byte-shuffled zstd + SHA-256 checksum + full `Solution::validate_structure` tree guard) with lossless round-trip compatibility with `ucsandman/postflop` JSON v1/v2/v3.
- **Query, analytics, locking, and trainer (`query.rs`, `fit.rs`):** Exact `combo_ev_weights` (`reach × compatible_opponent_mass`) EV/equity/EQR aggregation, made-hand & draw classification, single-card & per-combo blocker impact, 52-card runout matrices, Max-Exploit Best Response previews, multi-mode lock fitting, and reach-weighted practice drill sampling.
- **Suit isomorphism, canonical flop subsets & multi-flop reports (`iso.rs`, `subsets.rs`, `report.rs`):** Exact canonicalization of all `C(52, 3) = 22,100` raw flops into `1,755` suit-isomorphic equivalence classes, weighted quadrature subsets (`25`/`47`/`95`/`184`/`1,755`), flop texture classification, and Bayes-weighted multi-flop aggregation.

## Suit isomorphism and the 1,755 canonical flops (`engine::iso`)

Because suits have no intrinsic ranking in NLHE, the `22,100` unordered 3-card flops partition under the 24-element symmetric group `S_4` into exactly **1,755** canonical equivalence classes:

| Suit texture | Canonical classes | Raw flops per class | Total raw flops | Share of all flops |
| --- | ---: | ---: | ---: | ---: |
| Monotone (1 suit) | 286 | 4 | 1,144 | 5.18% |
| Two-Tone (2 suits) | 1,014 | 12 | 12,168 | 55.06% |
| Rainbow (3 suits) | 455 | 4, 12, or 24 | 8,788 | 39.76% |
| **Total** | **1,755** | **4 / 12 / 24** | **22,100** | **100.00%** |

By pairing texture, the `22,100` raw flops split into **Unpaired** (`18,304`, `82.82%`), **Paired** (`3,744`, `16.94%`), and **Trips** (`52`, `0.24%`).

Canonical representatives sort cards by display key (rank descending, suit ascending `c < d < h < s`) and choose the lexicographically smallest image under `S_4` (informally: sort high-to-low and relabel suits in first-seen order `c, d, h`). Examples: `Ah Kh 2c → Ac Kc 2d`, `Ah Ac Ks → Ac Ad Kh`, `7s 5s 2s → 7c 5c 2c`.

### Board texture taxonomy (`engine::subsets::FlopTexture`)

Every canonical flop is tagged along four orthogonal axes used by Aggregate Flop Reports (`P4.1`–`P4.2`):

1. **High card (`high_card`, `high_card_group`):** Highest rank on the flop (`A-high` down to `2-high`).
2. **Suit texture (`suit_texture`):** `monotone` (1 suit), `two_tone` (2 suits), `rainbow` (3 suits).
3. **Pairing (`pairing`):** `unpaired` (3 distinct ranks), `paired` (2 distinct ranks), `trips` (1 distinct rank).
4. **Connectedness (`connectedness`):** `connected` when the flop is unpaired and all three cards fit inside a single 5-card straight window (`r_hi - r_lo <= 4`, or wheel-connected Ace-low `r_hi == A && r_mid <= 5`, e.g. `Ac 5d 2h`), and `disconnected` otherwise.

## Canonical weighted flop subsets (`engine::subsets`)

### Provenance and open construction (MIT)

FeltPrep's `25`, `47`, `95`, and `184` canonical flop subsets are **original, deterministic, MIT-licensed quadrature subsets** constructed directly from `engine::iso::all_canonical_flops()` rather than copied from proprietary commercial solver lists. Every subset is reproducible from scratch via:

```sh
nice -n 19 cargo run -p engine --release --locked --example generate_subsets
```

### Construction methodology

1. **Full-1,755 exact 7-card feature basis.** For each of the 1,755 canonical flops, `generate_subsets` evaluates exact 7-card runout equity across all `C(49, 2) = 1,176` turn+river runouts (exact card removal, zero Monte Carlo noise) for:
   - 6 diverse training range-vs-range matchups (`BTN vs BB SRP`, `CO vs BB SRP`, `UTG vs BB SRP`, `SB vs BB SRP`, `BTN vs BB 3BP`, `Polar vs Condensed`) — both mean equity and squared equity (preserving equity dispersion across boards).
   - 20 individual hand classes (`AA`–`22`, `AKs`–`A5s`, `KQs`–`65s`, `AKo`) vs a wide BB defense range.
   - Exact board texture indicators (monotone / two-tone / rainbow, unpaired / paired / trips, connected / disconnected, high-card rank bins `A`..`6` and `<=5`).
2. **Stratified greedy herding + coordinate swap refinement.** Deterministic stratified seeding guarantees balanced texture coverage (including trips for `k >= 47`), followed by greedy residual-aligned selection and deterministic coordinate-swap passes.
3. **Bounded non-negative quadrature weights (`FISTA` simplex-box projection).** Weights minimize `||Φ_S^T w - μ||_2^2 + λ ||w - 1/K||_2^2` subject to `sum(w_i) = 22,100` and bounded positive weights `w_i ∈ [0.15, 4.5] × (22,100 / K)`, preventing degenerate near-zero or extreme outlier weights.
4. **Strict out-of-sample verification.** Accuracy is verified against **held-out** matchups never seen during optimization (`HJ vs BB SRP`, `UTG vs BTN 3BP`, `BB vs SB Limp`) AND a **real 1,755-flop Nash equilibrium CFR solve** (`engine::cfr::Solver` on `QQ+,AKs,AQs,KQs,JTs,87s` vs `JJ+,AJs+,KQs,QJs,T9s,76s`, `pot = 10`, `stack = 10`, exact card removal across all 1,755 canonical flops).

### Measured accuracy vs all 1,755 canonical flops

Ground truth across all `1,755` canonical flops (weights summing to `22,100`):
- Held-out `HJ vs BB SRP` exact 7-card equity: `56.5234%`
- Held-out `UTG vs BTN 3BP` exact 7-card equity: `53.8751%`
- Held-out `BB vs SB Limp` exact 7-card equity: `51.0618%`
- Held-out 1,755-flop Nash equilibrium OOP root EV (`pot = 10.0`): `+0.426626` chips

| Subset | Weight sum | Max train equity err | Max holdout equity err | Holdout Nash EV err (`% pot`) | Mono / Two-Tone / Rainbow | Unpaired / Paired / Trips | Connected |
| --- | ---: | ---: | ---: | ---: | --- | --- | ---: |
| `25` | `22,100.0` | `0.114 pp` | `0.053 pp` | `1.290%` | `5.4% / 54.9% / 39.7%` | `83.0% / 17.0% / 0.00%` | `18.6%` |
| `47` | `22,100.0` | `0.021 pp` | `0.075 pp` | `0.443%` | `5.2% / 55.0% / 39.7%` | `82.7% / 16.9% / 0.32%` | `18.6%` |
| `95` | `22,100.0` | `0.008 pp` | `0.075 pp` | `0.362%` | `5.2% / 55.1% / 39.8%` | `82.8% / 16.9% / 0.26%` | `18.5%` |
| `184` | `22,100.0` | `0.015 pp` | `0.021 pp` | `0.094%` | `5.2% / 55.0% / 39.7%` | `82.8% / 16.9% / 0.29%` | `18.5%` |
| `1,755` | `22,100.0` | `0.000 pp` | `0.000 pp` | `0.000%` | `5.2% / 55.1% / 39.8%` | `82.8% / 16.9% / 0.24%` | `18.6%` |

Reproduction commands:

```sh
# Fast unit verification (structure, textures, holdout equity, and 25/47 holdout Nash EV):
cargo test -p engine --release --locked -- subsets:: report::

# Full 1,755-flop out-of-sample Nash EV cross-check across all 4 subsets:
nice -n 19 cargo test -p engine --release --locked verify_all_subsets_holdout_nash_ev_vs_1755 -- --ignored --nocapture
```

## Multi-flop report aggregation invariants (`engine::report`)

- **Within each flop node:** EV, showdown equity, and EQR are weighted strictly by `combo_ev_weights` (`reach × compatible_opponent_mass`), matching `engine::query::SolutionView::node_analysis`. Zero compatible opponent mass serializes as `null`, never `0.0`. EQR is computed as `(ev + stake_in) / (equity * pot)` for ChipEV and left `null` for Tournament ICM (`payoff_unit == "cste"`).
- **Across flops at shared line `L`:** Each completed flop contributes effective weight `flop.weight * reach_fraction(L | flop)`, where `reach_fraction = pair_mass(L) / pair_mass(root)`. At root (`""`), `reach_fraction == 1.0`, reproducing the exact canonical subset weights; at deeper shared flop-street lines (`"check"`, `"check,bet:33"`), flops are Bayes-weighted by how often the line actually occurs on each board.
