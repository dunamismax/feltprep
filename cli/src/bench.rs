//! `solver bench`: reproducible baseline benchmark runner with target-crossing
//! telemetry and cross-platform peak-RSS measurement.

use std::path::PathBuf;
use std::time::Instant;

use clap::{Args, ValueEnum};
use engine::cfr::{Algorithm, DcfrParams, Solver, StorageMode};
use engine::config::SolveConfig;
use engine::game::Game;
use engine::nlhe::NlheGame;
use engine::telemetry;
use serde::Serialize;

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum BenchStorage {
    F32,
    I16,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum BenchAlgo {
    Dcfr,
    #[value(name = "cfr+")]
    CfrPlus,
    #[value(name = "pcfr+")]
    PcfrPlus,
}

impl From<BenchAlgo> for Algorithm {
    fn from(a: BenchAlgo) -> Self {
        match a {
            BenchAlgo::Dcfr => Algorithm::Dcfr,
            BenchAlgo::CfrPlus => Algorithm::CfrPlus,
            BenchAlgo::PcfrPlus => Algorithm::PcfrPlus,
        }
    }
}

impl From<BenchStorage> for StorageMode {
    fn from(s: BenchStorage) -> Self {
        match s {
            BenchStorage::F32 => StorageMode::F32,
            BenchStorage::I16 => StorageMode::I16,
        }
    }
}

#[derive(Args)]
pub struct BenchArgs {
    /// Path to a canonical spot TOML config (e.g. `benchmarks/spots/turn-srp.toml`).
    #[arg(long)]
    config: PathBuf,

    /// Regret/strategy storage representation (`f32` or `i16`).
    #[arg(long, value_enum, default_value_t = BenchStorage::F32)]
    storage: BenchStorage,

    /// Override maximum iteration count from the config.
    #[arg(long = "max-iterations")]
    max_iterations: Option<u64>,

    /// Measure exploitability every N iterations.
    #[arg(long = "report-every", default_value_t = 25)]
    report_every: u64,

    /// Comma-separated exploitability targets in % of pot (descending or any order).
    #[arg(long, default_value = "0.5,0.3,0.1")]
    targets: String,

    /// Keep running to `max_iterations` even after all targets are crossed.
    #[arg(long = "no-early-stop")]
    no_early_stop: bool,

    /// Override Rayon worker thread count.
    #[arg(long)]
    threads: Option<usize>,

    /// Print a single JSON object with all measured fields instead of human-readable text.
    #[arg(long)]
    json: bool,

    /// Optional path to save the solved spot as a compact `.fpsol` binary archive.
    #[arg(long)]
    save: Option<PathBuf>,

    /// Disable suit isomorphism (solve every chance branch unfolded, for benchmarks/tests).
    #[arg(long = "no-iso")]
    no_iso: bool,

    /// CFR algorithm (`dcfr`, `cfr+`, or `pcfr+`).
    #[arg(long, value_enum, default_value_t = BenchAlgo::Dcfr)]
    algo: BenchAlgo,

    /// Use deterministic reproducible stochastic rounding when `--storage i16` is active.
    #[arg(long = "stochastic-i16")]
    stochastic_i16: bool,
}

#[derive(Debug, Clone, Serialize)]
struct TargetCrossing {
    target_pct: f64,
    reached: bool,
    iteration: Option<u64>,
    wall_ms: Option<f64>,
    cfr_ms: Option<f64>,
    ms_per_iter_cfr: Option<f64>,
    measured_pct: Option<f32>,
    measured_chips: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
struct BenchSummary {
    config: String,
    board: String,
    pot: f64,
    effective_stack: f64,
    storage: String,
    algorithm: String,
    stochastic_i16: bool,
    threads: usize,
    tree_build_ms: f64,
    nodes_total: usize,
    nodes_decision: usize,
    nodes_chance: usize,
    nodes_fold: usize,
    nodes_showdown: usize,
    boards: usize,
    root_combos_oop: usize,
    root_combos_ip: usize,
    storage_bytes: usize,
    chance_map_bytes: usize,
    iterations: u64,
    reports_run: u64,
    wall_ms: f64,
    cfr_ms: f64,
    br_ms: f64,
    ms_per_iter_total: f64,
    ms_per_iter_cfr: f64,
    final_exploitability_chips: f32,
    final_exploitability_pct: f32,
    ev_oop: f32,
    ev_ip: f32,
    peak_rss_bytes: Option<u64>,
    current_rss_bytes: Option<u64>,
    targets: Vec<TargetCrossing>,
}

fn parse_targets(raw: &str) -> Result<Vec<f64>, String> {
    let mut vals = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let v: f64 = part.parse().map_err(|e| format!("invalid target '{part}': {e}"))?;
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("target must be finite and > 0, got {v}"));
        }
        vals.push(v);
    }
    if vals.is_empty() {
        return Err("--targets must contain at least one positive value".into());
    }
    vals.sort_by(|a, b| b.total_cmp(a));
    vals.dedup();
    Ok(vals)
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

pub fn run(args: BenchArgs) -> Result<(), String> {
    if args.report_every == 0 {
        return Err("--report-every must be at least 1".into());
    }
    let targets = parse_targets(&args.targets)?;
    let tightest_target = *targets.last().expect("targets non-empty");

    let text = std::fs::read_to_string(&args.config).map_err(|e| format!("cannot read {:?}: {e}", args.config))?;
    let mut cfg = SolveConfig::from_toml_str(&text)?;
    if let Some(m) = args.max_iterations {
        cfg.max_iterations = m;
    }
    cfg.validate()?;

    if let Some(n) = args.threads {
        if let Err(e) = rayon::ThreadPoolBuilder::new().num_threads(n).build_global() {
            eprintln!("warning: could not configure rayon thread pool ({e}); continuing");
        }
    }
    let threads = rayon::current_num_threads();

    let t_build = Instant::now();
    let game = NlheGame::new_with_iso(&cfg, !args.no_iso)?;
    let tree_build_ms = t_build.elapsed().as_secs_f64() * 1000.0;

    let counts = game.tree().counts();
    let boards = game.num_boards();
    let root_combos_oop = game.combo_count(0, 0);
    let root_combos_ip = game.combo_count(0, 1);
    let chance_map_bytes = game.chance_map_bytes();

    let storage_mode: StorageMode = args.storage.into();
    let algo: Algorithm = args.algo.into();
    let mut params = match algo {
        Algorithm::Dcfr => DcfrParams::from_config(&cfg),
        Algorithm::CfrPlus => DcfrParams::cfr_plus(),
        Algorithm::PcfrPlus => DcfrParams::pcfr_plus(),
    };
    params.algorithm = algo;
    let mut solver = Solver::new_with_storage(game, storage_mode);
    solver.set_stochastic_rounding(args.stochastic_i16);

    let mut crossings: Vec<TargetCrossing> = targets
        .iter()
        .map(|&t| TargetCrossing {
            target_pct: t,
            reached: false,
            iteration: None,
            wall_ms: None,
            cfr_ms: None,
            ms_per_iter_cfr: None,
            measured_pct: None,
            measured_chips: None,
        })
        .collect();

    let mut cfr_secs = 0.0f64;
    let mut br_secs = 0.0f64;
    let mut reports_run = 0u64;
    let mut done = 0u64;
    let t_total = Instant::now();

    while done < cfg.max_iterations {
        let chunk = args.report_every.min(cfg.max_iterations - done);
        let t_cfr = Instant::now();
        solver.run(chunk, &params, 0, |_, _, _| {});
        cfr_secs += t_cfr.elapsed().as_secs_f64();
        done += chunk;

        let t_br = Instant::now();
        let report = solver.exploitability();
        br_secs += t_br.elapsed().as_secs_f64();
        reports_run += 1;

        let wall_ms_now = t_total.elapsed().as_secs_f64() * 1000.0;
        let cfr_ms_now = cfr_secs * 1000.0;
        let ms_per_iter_cfr_now = cfr_ms_now / done as f64;

        for c in &mut crossings {
            if !c.reached && (report.pct_of_pot as f64) <= c.target_pct {
                c.reached = true;
                c.iteration = Some(done);
                c.wall_ms = Some(wall_ms_now);
                c.cfr_ms = Some(cfr_ms_now);
                c.ms_per_iter_cfr = Some(ms_per_iter_cfr_now);
                c.measured_pct = Some(report.pct_of_pot);
                c.measured_chips = Some(report.chips);
            }
        }

        if !args.no_early_stop && (report.pct_of_pot as f64) <= tightest_target {
            break;
        }
    }

    let storage_bytes = solver.storage_bytes();
    let wall_ms = t_total.elapsed().as_secs_f64() * 1000.0;
    let cfr_ms = cfr_secs * 1000.0;
    let br_ms = br_secs * 1000.0;
    let final_report = solver.exploitability();
    let ev_oop = solver.expected_value(0);
    let ev_ip = solver.expected_value(1);
    let mem = telemetry::process_memory();

    if let Some(save_path) = &args.save {
        let sol = engine::solution::Solution::from_solver(&solver, wall_ms / 1000.0);
        let bytes = engine::binary::encode_fpsol(&sol)?;
        if let Some(parent) = save_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("failed to create dir {:?}: {e}", parent))?;
            }
        }
        std::fs::write(save_path, bytes).map_err(|e| format!("failed to write {:?}: {e}", save_path))?;
    }

    let summary = BenchSummary {
        config: args.config.display().to_string(),
        board: cfg.board.clone(),
        pot: cfg.starting_pot,
        effective_stack: cfg.effective_stack,
        storage: match storage_mode {
            StorageMode::F32 => "f32".to_string(),
            StorageMode::I16 => "i16".to_string(),
        },
        algorithm: match algo {
            Algorithm::Dcfr => "dcfr".to_string(),
            Algorithm::CfrPlus => "cfr+".to_string(),
            Algorithm::PcfrPlus => "pcfr+".to_string(),
        },
        stochastic_i16: args.stochastic_i16,
        threads,
        tree_build_ms,
        nodes_total: counts.total,
        nodes_decision: counts.decision,
        nodes_chance: counts.chance,
        nodes_fold: counts.fold,
        nodes_showdown: counts.showdown,
        boards,
        root_combos_oop,
        root_combos_ip,
        storage_bytes,
        chance_map_bytes,
        iterations: done,
        reports_run,
        wall_ms,
        cfr_ms,
        br_ms,
        ms_per_iter_total: if done > 0 { wall_ms / done as f64 } else { 0.0 },
        ms_per_iter_cfr: if done > 0 { cfr_ms / done as f64 } else { 0.0 },
        final_exploitability_chips: final_report.chips,
        final_exploitability_pct: final_report.pct_of_pot,
        ev_oop,
        ev_ip,
        peak_rss_bytes: mem.map(|m| m.peak_rss_bytes),
        current_rss_bytes: mem.and_then(|m| m.current_rss_bytes),
        targets: crossings,
    };

    if args.json {
        let out = serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("failed to serialize benchmark summary: {e}"))?;
        println!("{out}");
        return Ok(());
    }

    println!(
        "=== benchmark: {} ({}, {}{}) ===",
        summary.config,
        summary.storage,
        summary.algorithm,
        if summary.stochastic_i16 { ", stochastic" } else { "" }
    );
    println!(
        "spot: board={}  pot={}  stack={}  threads={}",
        summary.board, summary.pot, summary.effective_stack, summary.threads
    );
    println!(
        "tree: {} nodes ({} dec, {} chance, {} fold, {} sd), {} boards, root combos {}/{}  build={:.2} ms",
        summary.nodes_total,
        summary.nodes_decision,
        summary.nodes_chance,
        summary.nodes_fold,
        summary.nodes_showdown,
        summary.boards,
        summary.root_combos_oop,
        summary.root_combos_ip,
        summary.tree_build_ms
    );
    println!(
        "memory: storage={:.2} MiB ({} B)  chance_maps={:.2} MiB ({} B)  peak_rss={}  cur_rss={}",
        mib(summary.storage_bytes as u64),
        summary.storage_bytes,
        mib(summary.chance_map_bytes as u64),
        summary.chance_map_bytes,
        summary.peak_rss_bytes.map(|b| format!("{:.2} MiB ({b} B)", mib(b))).unwrap_or_else(|| "n/a".into()),
        summary.current_rss_bytes.map(|b| format!("{:.2} MiB ({b} B)", mib(b))).unwrap_or_else(|| "n/a".into())
    );
    println!("targets:");
    for c in &summary.targets {
        if c.reached {
            println!(
                "  <= {:>5.2}% pot: iter={:>5}  wall={:>8.2} ms  cfr={:>8.2} ms  ({:.3} ms/iter cfr)  measured={:.4}% ({:.6} chips)",
                c.target_pct,
                c.iteration.unwrap_or(0),
                c.wall_ms.unwrap_or(0.0),
                c.cfr_ms.unwrap_or(0.0),
                c.ms_per_iter_cfr.unwrap_or(0.0),
                c.measured_pct.unwrap_or(0.0),
                c.measured_chips.unwrap_or(0.0),
            );
        } else {
            println!("  <= {:>5.2}% pot: not reached within {} iters", c.target_pct, summary.iterations);
        }
    }
    println!(
        "final: iters={}  wall={:.2} ms (cfr={:.2} ms, br={:.2} ms over {} reports)  ms/iter={:.3} cfr / {:.3} total",
        summary.iterations,
        summary.wall_ms,
        summary.cfr_ms,
        summary.br_ms,
        summary.reports_run,
        summary.ms_per_iter_cfr,
        summary.ms_per_iter_total,
    );
    println!(
        "result: exploitability={:.6} chips ({:.4}% pot)  EV OOP={:.6}  IP={:.6}  sum={:.6}",
        summary.final_exploitability_chips,
        summary.final_exploitability_pct,
        summary.ev_oop,
        summary.ev_ip,
        summary.ev_oop + summary.ev_ip
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_targets;

    #[test]
    fn parse_targets_sorts_descending_and_rejects_bad_values() {
        assert_eq!(parse_targets("0.1, 0.5, 0.3, 0.3").unwrap(), vec![0.5, 0.3, 0.1]);
        assert!(parse_targets("").is_err());
        assert!(parse_targets("0.0").is_err());
        assert!(parse_targets("-0.2").is_err());
        assert!(parse_targets("abc").is_err());
    }
}
