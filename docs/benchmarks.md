# FeltPrep Engine Benchmarks

Reproducible baseline measurements for FeltPrep's Rust postflop solver engine (`engine` + `solver bench`). Every exploitability figure is **measured** by the independent best-response calculator (`engine::br`), and every peak RSS figure is **measured** directly from OS process memory counters (`engine::telemetry`).

## Measurement environment

| Field | Value |
| --- | --- |
| Date | 2026-12-01 |
| Hardware | Apple M5, 10 logical cores, 32 GiB unified RAM |
| OS | macOS (Darwin aarch64) |
| Toolchain | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `--release` (`lto = "thin"`, `codegen-units = 1`) |
| Priority | `nice -n 19` |
| System load | **Heavy background contention** (`load averages: 292.67 – 426.74`, `0% idle`, concurrent builds/tests from sibling projects) |

> **Contention note:** Tree geometry, theoretical storage bytes, measured peak RSS, iteration counts, EVs, and measured exploitability trajectories are completely deterministic and load-independent. Wall-clock timings (`wall`, `cfr`, `br`, `ms/iter`, `evals/sec`) below were captured at `nice -n 19` under heavy concurrent machine load and therefore represent conservative contended timings rather than quiet-host peak throughput. Re-run the commands below on an idle host or `ubuntu-vm` to establish quiet-host speed baselines.

## 7-card evaluator (`engine::evaluator`)

| Check | Result | Command |
| --- | --- | --- |
| 1M-hand reference oracle (`verify_1m_random_vs_reference`) | **1,000,000 hands, 0 mismatches** (`3.562 s`) | `nice -n 19 cargo test -p engine --release --locked verify_1m -- --ignored --nocapture` |
| 10M-hand throughput (`bench_eval`, 3 passes) | **59.00 M evals/sec** best (`59.00`, `54.35`, `57.73 M/s`; checksum `21762412223133`) | `nice -n 19 cargo run -p engine --release --locked --example bench_eval` |

## Canonical spots (`benchmarks/spots/`)

All four canonical spots use `Qs Jh 2h` as the flop core so river, turn, and flop trees share realistic BTN vs BB single-raised-pot ranges:

| Spot config | Street | Board | Pot / Stack | Total nodes | Decision / Chance / Fold / SD | Boards | Root combos (OOP / IP) |
| --- | --- | --- | --- | ---: | --- | ---: | --- |
| `benchmarks/spots/river-srp.toml` | River | `Qs Jh 2h 8c 4d` | `14.0 / 88.0` | 69 | `24 / 0 / 22 / 23` | 1 | `357 / 488` |
| `benchmarks/spots/turn-srp.toml` | Turn | `Qs Jh 2h 8c` | `5.5 / 97.5` | 2,604 | `1,061 / 4 / 675 / 864` | 49 | `363 / 500` |
| `benchmarks/spots/flop-small.toml` | Flop | `Qs Jh 2h` | `6.0 / 40.0` | 149,361 | `68,751 / 395 / 30,823 / 49,392` | 1,226 | `70 / 61` |
| `benchmarks/spots/flop-srp.toml` | Flop | `Qs Jh 2h` | `6.0 / 97.0` | 830,442 | `345,660 / 1,630 / 203,264 / 279,888` | 1,226 | `305 / 196` |

## Memory and convergence baseline (`f32` vs `i16`)

Each row ran in its own fresh process (`./target/release/solver bench`) so peak RSS reflects that spot and storage mode cleanly without cross-run high-water contamination.

| Spot | Storage | Build (ms) | Storage arrays | Chance maps | Peak RSS (measured) | Iters | Wall (s) | CFR / BR (s) | ms/iter (CFR) | Final expl. (% pot) | Root EV (OOP / IP) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `river-srp` | `f32` | 0.10 | 0.22 MiB | 0.00 MiB | 4.14 MiB | 425 | 0.220 | 0.213 / 0.007 | 0.501 | **0.0940%** | `-0.3739 / +0.3739` |
| `river-srp` | `i16` | 0.09 | 0.11 MiB | 0.00 MiB | 4.00 MiB | 2,000 | 1.318 | 1.282 / 0.037 | 0.641 | **0.4841%** | `-0.3769 / +0.3769` |
| `turn-srp` | `f32` | 1.88 | 7.46 MiB | 0.15 MiB | 14.03 MiB | 425 | 10.298 | 10.030 / 0.268 | 23.601 | **0.0974%** | `-0.2528 / +0.2528` |
| `turn-srp` | `i16` | 1.05 | 3.75 MiB | 0.15 MiB | 10.92 MiB | 1,000 | 24.992 | 24.369 / 0.622 | 24.369 | **0.4556%** | `-0.2523 / +0.2523` |
| `flop-small` | `f32` | 19.33 | 60.14 MiB | 1.10 MiB | 95.39 MiB | 275 | 23.611 | 21.862 / 1.749 | 79.499 | **0.0984%** | `-0.6275 / +0.6275` |
| `flop-small` | `i16` | 15.34 | 31.21 MiB | 1.10 MiB | 67.28 MiB | 1,000 | 95.794 | 89.529 / 6.265 | 89.529 | **0.1304%** | `-0.6277 / +0.6277` |
| `flop-srp` | `f32` | 66.12 | 1,338.05 MiB | 4.22 MiB | 1,494.38 MiB | 400 | 394.760 | 371.559 / 23.201 | 928.898 | **0.2159%** | `-0.7525 / +0.7525` |
| `flop-srp` | `i16` | 41.16 | 675.36 MiB | 4.22 MiB | 835.45 MiB | 400 | 539.544 | 512.957 / 26.587 | 1,282.393 | **0.6106%** | `-0.7527 / +0.7527` |

### Target crossings (measured exploitability `% of pot`)

`river-srp`, `turn-srp`, and `flop-small` reported every 25 iterations; `flop-srp` reported every 50 iterations (up to 400 iterations).

| Spot | Storage | `<= 1.00%` | `<= 0.50%` | `<= 0.30%` | `<= 0.10%` |
| --- | --- | --- | --- | --- | --- |
| `river-srp` | `f32` | — | iter 150 (`0.4901%`, 0.08 s) | iter 225 (`0.2545%`, 0.12 s) | iter 425 (`0.0940%`, 0.22 s) |
| `river-srp` | `i16` | — | iter 175 (`0.4691%`, 0.11 s) | not reached (<=2000) | not reached (<=2000) |
| `turn-srp` | `f32` | — | iter 175 (`0.4912%`, 5.48 s) | iter 250 (`0.2531%`, 7.20 s) | iter 425 (`0.0974%`, 10.30 s) |
| `turn-srp` | `i16` | — | iter 225 (`0.4621%`, 6.58 s) | not reached (<=1000) | not reached (<=1000) |
| `flop-small` | `f32` | — | iter 100 (`0.3773%`, 9.88 s) | iter 125 (`0.2535%`, 12.00 s) | iter 275 (`0.0984%`, 23.61 s) |
| `flop-small` | `i16` | — | iter 100 (`0.4787%`, 12.29 s) | iter 150 (`0.2615%`, 18.52 s) | not reached (<=1000) |
| `flop-srp` | `f32` | iter 150 (`0.9874%`, 152.96 s) | iter 300 (`0.3865%`, 280.62 s) | iter 350 (`0.2827%`, 334.55 s) | not reached (<=400; `0.2159%`) |
| `flop-srp` | `i16` | iter 250 (`0.7304%`, 332.69 s) | not reached (<=400; `0.6106%`) | not reached (<=400) | not reached (<=400) |

### Key baseline observations

1. **Memory overhead is tight and predictable.** On the 830k-node `flop-srp` spot, measured peak RSS is only `~152–156 MiB` above raw regret+strategy+chance-map arrays (`1,494.4 MiB` vs `1,342.3 MiB` for `f32`, `835.5 MiB` vs `679.6 MiB` for `i16`), validating that `tree_stats` preflight (`P0.3`) + a fixed headroom margin can safely guard the `ubuntu-vm` RAM budget (`D-8`).
2. **`i16` cuts peak RAM by 44% on large flops, but deterministic rounding introduces a convergence floor.** On `river-srp` and `turn-srp`, deterministic `i16` quantization stalls near `~0.46–0.48%` pot while `f32` sails cleanly below `0.10%` in 425 iterations. Root EVs remain within `~0.003` chips (`< 0.02%` pot). This motivates Phase 5 (`P5.4`) benchmarking stochastic `i16` rounding and PCFR+.
3. **Sequential best-response reports are ~6% of wall time at `report-every = 50`.** On `flop-srp (f32)`, 8 BR reports took `23.20 s` (`~2.90 s` per report). Parallelizing BR across chance nodes (`P5.2`) will allow much smoother live SSE convergence curves in the web UI.

## `.fpsol` binary archive vs JSON (`P0.3`)

Measured with `nice -n 19 cargo run -p engine --release --locked --example bench_fpsol` (lossless bit-identical round-trip, `FLAG_ZSTD | FLAG_F32_SHUFFLE` 4-lane IEEE-754 byte shuffle, zstd level 6, SHA-256 verified before decompression, full `Solution::validate_structure` guard on every load):

| Solution | Decision nodes | JSON size | `.fpsol` size | Ratio | JSON load (best) | `.fpsol` load (best / median) | `.fpsol` encode |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `fixture-turn.json` (Turn SRP) | 1,061 | 10.75 MiB (`11,268,478 B`) | **2.64 MiB** (`2,772,901 B`) | **4.06×** | 29.51 ms | **7.18 ms / 7.59 ms** | 27.85 ms |
| `flop-small.toml` (100 iters) | 68,751 | 89.95 MiB (`94,321,893 B`) | **6.69 MiB** (`7,018,281 B`) | **13.44×** | 272.39 ms | **33.06 ms / 35.19 ms** | 110.33 ms |

Turn `.fpsol` load is **7.18 ms** (well under the `< 50 ms` target) and flop archives compress **13.44×** smaller than JSON while loading **8.2×** faster.

## GTOpen cross-check parity (`P5.1`)

Automated cross-check harness (`tools/crosscheck/`, compiled against FeltPrep's `solver` and `reference/gtopen`'s `solve-cli` at commit `5983432`) run on 2026-12-02 at `nice -n 19`, `4` threads, `f32` storage, DCFR (`alpha=1.5, beta=0.0, gamma=2.0`), check cadence every `10` iterations, to the same mathematical **0.20% pot NashConv** target (`0.20%` in FeltPrep `gain[0] + gain[1]` = `0.10%` in GTOpen per-player average `(gain[0] + gain[1]) / 2`; explicit unit conversions: `allin_threshold` percent → CLI fraction, `rake.percent` percent → `rake_pct` fraction). System load during capture: `7.1–13.2` on 10-core Apple M5.

### Apples-to-apples (`SOLVER_ISO=0`, DCFR `f32`, 4 threads)

| Spot | Reachable nodes (GTOpen alloc) | Max amt diff | FP / GT iters | FP / GT NashConv (% pot) | EV OOP (FP / GT, Δ) | EV IP (FP / GT, Δ) | Root max Δfreq | Mean node L1 (`N` nodes) | Combo EV `r` (OOP / IP) | Wall ms (FP / GT) | Peak RSS MiB (FP / GT) | Status |
| --- | ---: | ---: | --- | --- | --- | --- | ---: | ---: | --- | --- | --- | --- |
| `river-srp` | 69 (69) | `0.0216` | 280 / 300 | `0.188% / 0.194%` | `-0.3744 / -0.3748` (`0.0004`) | `+0.3744 / +0.3748` (`0.0004`) | `0.0031` | `0.0034` (12) | `1.00000 / 1.00000` | `98.3 / 172.0` | `4.0 / 4.0` | **PASS** |
| `river-raked` (5%, cap 3) | 69 (69) | `0.0216` | 230 / 250 | `0.199% / 0.196%` | `-0.8550 / -0.8555` (`0.0005`) | `-0.1464 / -0.1458` (`0.0006`) | `0.0054` | `0.0063` (12) | `1.00000 / 1.00000` | `85.4 / 76.2` | `4.1 / 4.0` | **PASS** |
| `river-locked` (root OOP) | 69 (69) | `0.0216` | 130 / 130 | `0.200% / 0.192%` | `-2.0364 / -2.0374` (`0.0010`) | `+2.0364 / +2.0374` (`0.0010`) | `0.0000` | `0.0099` (11) | `1.00000 / 1.00000` | `43.5 / 40.4` | `4.1 / 4.0` | **PASS** |
| `turn-srp` | 2,604 (2,604) | `0.0750` | 290 / 280 | `0.192% / 0.194%` | `-0.2531 / -0.2529` (`0.0002`) | `+0.2531 / +0.2529` (`0.0002`) | `0.0023` | `0.0036` (5) | `1.00000 / 1.00000` | `1,591.0 / 995.2` | `13.8 / 16.0` | **PASS** |
| `flop-small` | 149,361 (152,448) | `0.0000` | 150 / 160 | `0.187% / 0.190%` | `-0.6278 / -0.6278` (`0.0001`) | `+0.6278 / +0.6278` (`0.0001`) | `0.0009` | `0.0011` (4) | `1.00000 / 1.00000` | `7,596.2 / 5,378.8` | `94.6 / 95.0` | **PASS** |

With GTOpen suit isomorphism enabled (`SOLVER_ISO=1`, target reference for `P5.3`), `flop-small` (`Qs Jh 2h`, two-tone) drops from `5,378.8 ms` to `2,843.1 ms` (`1.89×` speedup, `87.0 MiB` RSS) with identical EV/strategy parity (`dEV 0.0001`, `r = 1.00000 / 1.00000`).

### Cross-check notes

1. **Exact structural & mathematical parity.** Every reachable decision, chance, fold, and showdown node matches 1-to-1 across all 5 spots (GTOpen allocates ~2% unreachable duplicate-card slots under flop river chance nodes that its traversal skips). Root EVs agree within `0.0001–0.0010` chips (`< 0.01%` pot), root action frequencies agree within `0.00–0.54` percentage points, and per-combo root EV Pearson correlation is **`1.00000`** for both OOP and IP across every spot.
2. **Real bug caught during `P5.1`.** Cross-checking `river-raked` caught that `NlheGame::zero_sum()` previously returned `true` for raked cash games, causing `br::exploitability` to report `BR_0 + BR_1` shifted by `-E[rake]` (negative!) and tripping early-stop immediately on iteration 1. Fixing `NlheGame::zero_sum()` to `self.icm.is_none() && self.cfg.rake.percent == 0.0` (matching GTOpen's `general_sum()`) restored true non-negative unilateral-gain measurement and `0.0005` chip parity against GTOpen.
3. **Bet-amount rounding difference.** FeltPrep rounds each bet/raise to the `0.01` chip grid while GTOpen keeps unrounded `f64` (`0.0000` diff on exact-grid `flop-small`; `0.0216`–`0.0750` chips across multi-raise pots on `river-srp`/`turn-srp`).

```sh
nice -n 19 cargo test --release --manifest-path tools/crosscheck/Cargo.toml
nice -n 19 cargo run --release --manifest-path tools/crosscheck/Cargo.toml -- --threads 4 --target-pct 0.2
```

## Parallel best-response and hot-path optimizations (`P5.2`)

Same-session before/after comparison on 2026-12-02 (`nice -n 19`, `f32`, `4` threads, `--report-every 25`, `--no-early-stop`, Apple M5; load `10.0` before / `17.2` after). Every optimization is **100% bit-identical** to the baseline (`fingerprint.rs` 5/5 unchanged, `br::parallel_tests` bit-exact across 1/2/4 threads, `terminal::indexed_variants_are_bit_identical_to_baseline` bit-exact, and `tools/crosscheck` 5/5 PASS):

- **Parallel deterministic `engine::br`** across outermost chance nodes (`PAR_MIN_OUTCOMES`, parallel-map / sequential-reduce in ascending card order) + exact zero-opponent-reach subtree skipping on read-only CFV/BR traversals.
- **Zero-memset terminal sweeps (`fold_ev_indexed` / `showdown_ev_indexed`)** with precomputed `same_combo` index tables per `BoardData` (eliminating the `10.6 KiB` `[f64; 1326]` stack zeroing and `combo_index` arithmetic on every terminal), packed 4-byte `RankedHand { idx, c0, c1 }` entries, and precomputed `RankGroup` boundaries inside `SortedRanks`.
- **Parallel `Solver::discount` / `Array::scale_all`** across `65,536`-element Rayon chunks + specialized contiguous-slice SIMD-friendly loops for `regret_matching` (`n_act = 2/3/4`), `average_strategy_into`, `node_value`, `accumulate`, and reach multiplies.

| Spot (`f32`, 4 threads) | Metric | Before (`P5.1`) | After (`P5.2`) | Speedup |
| --- | --- | ---: | ---: | ---: |
| `turn-srp` (200 it, 8 BR) | Wall / CFR / BR (ms) | `840.6 / 762.1 / 78.5` | **`599.7 / 578.8 / 20.9`** | **1.40× wall · 3.76× BR** |
| `turn-srp` | ms/iter (CFR) / Peak RSS | `3.811` / `13.6 MiB` | **`2.894`** / `14.5 MiB` | **1.32× CFR** |
| `flop-small` (200 it, 8 BR) | Wall / CFR / BR (ms) | `7,854.0 / 7,105.8 / 748.3` | **`4,557.4 / 4,400.7 / 156.8`** | **1.72× wall · 4.77× BR** |
| `flop-small` | ms/iter (CFR) / Peak RSS | `35.529` / `94.7 MiB` | **`22.003`** / `96.4 MiB` | **1.61× CFR** |
| `flop-srp` (100 it, 4 BR) | Wall / CFR / BR (ms) | `76,457.4 / 69,240.5 / 7,216.9` | **`44,931.0 / 43,457.4 / 1,473.6`** | **1.70× wall · 4.90× BR** |
| `flop-srp` | ms/iter (CFR) / Peak RSS | `692.405` / `1,492.6 MiB` | **`434.574`** / `1,504.7 MiB` | **1.59× CFR** |

### Head-to-head vs GTOpen after `P5.2` (`SOLVER_ISO=0`, DCFR `f32`, 4 threads, `0.20%` NashConv target)

| Spot | FeltPrep wall (`P5.1` → `P5.2`) | GTOpen wall (`iso=off`) | Peak RSS (FP / GT) | Parity |
| --- | --- | ---: | --- | --- |
| `river-srp` | `98.3 ms` → **`70.8 ms`** | `85.2 ms` | `4.0 / 4.0 MiB` | **PASS** (`dEV 0.0004`, `r = 1.00000`) |
| `river-raked` | `85.4 ms` → **`55.1 ms`** | `73.5 ms` | `4.1 / 4.0 MiB` | **PASS** (`dEV 0.0006`, `r = 1.00000`) |
| `river-locked` | `43.5 ms` → **`28.5 ms`** | `38.4 ms` | `4.1 / 4.0 MiB` | **PASS** (`dEV 0.0010`, `r = 1.00000`) |
| `turn-srp` | `1,591.0 ms` → **`997.1 ms`** | `893.0 ms` | `14.7 / 16.0 MiB` | **PASS** (`dEV 0.0002`, `r = 1.00000`) |
| `flop-small` | `7,596.2 ms` → **`3,493.5 ms`** | `3,878.6 ms` | `96.4 / 102.0 MiB` | **PASS** (`dEV 0.0001`, `r = 1.00000`) |

## Exact suit isomorphism inside the postflop CFR tree (`P5.3`)

Same-session comparison on 2026-12-02 (`nice -n 19`, `f32`, `4` threads, `--report-every 25`, `--no-early-stop`, Apple M5, load `10.6–11.2`). `NlheGame` computes the root suit-symmetry group `G_0 ⊆ S_4` fixing the root board set and both players' exact combo weights (disabling cleanly on asymmetric suit-specific ranges or node locks), folds chance-node orbits at every chance depth (`Stab(B)`), allocates zero `regrets`/`strat_sum` storage for non-canonical mirror nodes, and synthesizes mirrored strategies on demand via exact combo-suit permutation maps (`Game::canonical_mirror`) so `.fpsol`, JSON export, `SolutionView`, and `fingerprint.rs` (7/7 parallel & sequential) all remain seamless.

### Non-isomorphic (`--no-iso`) vs Suit-isomorphic (default)

| Spot (`f32`, 4 threads) | `\|G_0\|` | Mode | Storage arrays | Peak RSS | Wall / CFR / BR (ms) | ms/iter (CFR) | Final expl. (% pot) | Root EV OOP | Savings (Wall / Storage) |
| --- | ---: | --- | ---: | ---: | --- | ---: | ---: | ---: | --- |
| `flop-small` (two-tone `Qs Jh 2h`, 200 it) | `2` | `--no-iso` | `60.14 MiB` | `96.47 MiB` | `4,205.6 / 4,051.4 / 154.1` | `20.257` | `0.1460%` | `-0.627610` | — |
| `flop-small` (two-tone `Qs Jh 2h`, 200 it) | `2` | **iso** | **`36.62 MiB`** | **`82.12 MiB`** | **`2,580.0 / 2,491.9 / 88.1`** | **`12.459`** | **`0.1166%`** | `-0.627532` | **1.63× wall · 1.64× storage** |
| `flop-monotone` (`Qs Js 2s`, 200 it) | `6` | `--no-iso` | `60.14 MiB` | `96.59 MiB` | `4,676.0 / 4,525.9 / 150.1` | `22.630` | `0.1247%` | `-0.728660` | — |
| `flop-monotone` (`Qs Js 2s`, 200 it) | `6` | **iso** | **`17.37 MiB`** | **`60.70 MiB`** | **`1,573.0 / 1,515.8 / 57.2`** | **`7.579`** | **`0.1156%`** | `-0.728664` | **2.97× wall · 3.46× storage** |
| `flop-rainbow` (`Qs Jh 2d`, 200 it) | `1` | `--no-iso` | `60.14 MiB` | `96.42 MiB` | `4,133.3 / 3,994.5 / 138.8` | `19.973` | `0.1398%` | `-0.671736` | — |
| `flop-rainbow` (`Qs Jh 2d`, 200 it) | `1` | **iso** | `60.14 MiB` | `96.44 MiB` | `4,453.5 / 4,302.1 / 151.4` | `21.511` | `0.1398%` | `-0.671736` | `1.00×` (bit-exact fallback) |
| `flop-srp` (two-tone `Qs Jh 2h`, 100 it) | `2` | `P5.1` baseline | `1,338.05 MiB` | `1,492.56 MiB` | `76,457.4 / 69,240.5 / 7,216.9` | `692.405` | `1.9360%` | `-0.751796` | — |
| `flop-srp` (two-tone `Qs Jh 2h`, 100 it) | `2` | `P5.2` (no-iso) | `1,338.05 MiB` | `1,504.66 MiB` | `44,931.0 / 43,457.4 / 1,473.6` | `434.574` | `1.9360%` | `-0.751796` | `1.70×` wall vs `P5.1` |
| `flop-srp` (two-tone `Qs Jh 2h`, 100 it) | `2` | **`P5.3` (iso)** | **`814.24 MiB`** | **`999.39 MiB`** | **`28,807.8 / 27,775.4 / 1,032.3`** | **`277.754`** | `1.9476%` | `-0.751730` | **2.65× wall vs `P5.1` · 1.64× storage (`-505 MiB` RSS)** |

### Head-to-head vs GTOpen with suit isomorphism (`SOLVER_ISO=1`, DCFR `f32`, 4 threads, `0.20%` NashConv target)

| Spot | FeltPrep wall / Peak RSS | GTOpen (`iso=on`) wall / Peak RSS | EV OOP (FP / GT, Δ) | Root max Δfreq | Combo EV `r` (OOP / IP) | Status |
| --- | --- | --- | --- | ---: | --- | --- |
| `flop-small` (two-tone) | **`2,218.4 ms` / `82.1 MiB`** | `2,452.5 ms` / `84.0 MiB` | `-0.6279 / -0.6277` (`0.0001`) | `0.0019` | `1.00000 / 1.00000` | **PASS** |
| `flop-monotone` | **`968.0 ms` / `60.6 MiB`** | `1,138.2 ms` / `71.0 MiB` | `-0.7290 / -0.7290` (`0.0000`) | `0.0027` | `1.00000 / 1.00000` | **PASS** |
| `flop-rainbow` | **`3,805.3 ms` / `96.4 MiB`** | `4,647.0 ms` / `103.0 MiB` | `-0.6719 / -0.6717` (`0.0002`) | `0.0004` | `1.00000 / 1.00000` | **PASS** |

## Reproduction commands

```sh
cargo build --release -p solver-cli --locked

for spot in river-srp turn-srp flop-small; do
  for st in f32 i16; do
    nice -n 19 ./target/release/solver bench \
      --config "benchmarks/spots/${spot}.toml" \
      --storage "$st" \
      --report-every 25 \
      --targets "0.5,0.3,0.1"
  done
done

for st in f32 i16; do
  nice -n 19 ./target/release/solver bench \
    --config benchmarks/spots/flop-srp.toml \
    --storage "$st" \
    --max-iterations 400 \
    --report-every 50 \
    --targets "1.0,0.5,0.3,0.1"
done
```
