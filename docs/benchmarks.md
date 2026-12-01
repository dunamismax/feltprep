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
