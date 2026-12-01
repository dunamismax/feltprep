//! Reproducible `.fpsol` vs JSON size and load-latency benchmark.
//!
//! Run with:
//! `nice -n 19 cargo run -p engine --release --locked --example bench_fpsol`

use std::time::Instant;

use engine::cfr::{DcfrParams, Solver};
use engine::config::SolveConfig;
use engine::nlhe::NlheGame;
use engine::solution::Solution;

fn bench_solution(name: &str, sol: &Solution, existing_json_bytes: Option<&[u8]>) {
    let owned_json;
    let json_bytes: &[u8] = match existing_json_bytes {
        Some(b) => b,
        None => {
            let mut buf = Vec::new();
            sol.to_writer(&mut buf).expect("serialize JSON");
            owned_json = buf;
            &owned_json
        }
    };

    // Measure JSON load latency (best of 3 passes)
    let mut best_json_ms = f64::INFINITY;
    for _ in 0..3 {
        let t = Instant::now();
        let loaded = Solution::from_reader(json_bytes).expect("decode JSON");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(loaded.node_count, sol.node_count);
        best_json_ms = best_json_ms.min(ms);
    }

    // Encode `.fpsol`
    let t_enc = Instant::now();
    let fpsol_bytes = sol.to_fpsol_bytes().expect("encode fpsol");
    let enc_ms = t_enc.elapsed().as_secs_f64() * 1000.0;

    // Measure `.fpsol` load latency (best and median of 5 passes)
    let mut loads = Vec::with_capacity(5);
    for _ in 0..5 {
        let t = Instant::now();
        let loaded = Solution::from_fpsol_bytes(&fpsol_bytes).expect("decode fpsol");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(&loaded, sol, "{name}: fpsol round-trip must be bit-identical");
        loads.push(ms);
    }
    loads.sort_by(|a, b| a.total_cmp(b));
    let best_fpsol_ms = loads[0];
    let median_fpsol_ms = loads[loads.len() / 2];

    let ratio = json_bytes.len() as f64 / fpsol_bytes.len() as f64;
    println!("=== {name} ===");
    println!(
        "  JSON size : {:>10} B ({:.2} MiB)  load best={:.2} ms",
        json_bytes.len(),
        json_bytes.len() as f64 / 1_048_576.0,
        best_json_ms
    );
    println!(
        "  FPSOL size: {:>10} B ({:.2} MiB)  ratio={:.2}x  encode={:.2} ms  load best={:.2} ms  median={:.2} ms",
        fpsol_bytes.len(),
        fpsol_bytes.len() as f64 / 1_048_576.0,
        ratio,
        enc_ms,
        best_fpsol_ms,
        median_fpsol_ms
    );
}

fn main() {
    // 1. Shipped `fixture-turn.json` (11.2 MB JSON)
    let turn_json = std::fs::read("fixture-turn.json").expect("read fixture-turn.json");
    let turn_sol = Solution::from_reader(turn_json.as_slice()).expect("parse fixture-turn.json");
    bench_solution("fixture-turn.json (turn SRP, 2,604 nodes)", &turn_sol, Some(&turn_json));

    // 2. Canonical small flop (`benchmarks/spots/flop-small.toml`, 149,361 nodes)
    let cfg_text = std::fs::read_to_string("benchmarks/spots/flop-small.toml").expect("read flop-small.toml");
    let cfg = SolveConfig::from_toml_str(&cfg_text).expect("parse flop-small.toml");
    let game = NlheGame::new(&cfg).expect("build flop-small");
    let mut solver = Solver::new(game);
    solver.run(100, &DcfrParams::from_config(&cfg), 0, |_, _, _| {});
    let flop_sol = Solution::from_solver(&solver, 0.0);
    bench_solution("flop-small.toml (149,361 nodes, 100 iters)", &flop_sol, None);
}
