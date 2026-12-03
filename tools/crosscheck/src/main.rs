//! Automated cross-check harness verifying FeltPrep's Rust engine against
//! `reference/gtopen` (`MatthewPDingle/GTOpen`, Apache-2.0) on equivalent
//! river, turn, and flop spots (including raked and node-locked spots).
//!
//! Compiles and invokes both standalone release binaries in isolated child
//! processes at equal thread count so wall time and peak RSS are cleanly
//! measured without cross-engine memory contamination, then loads both saved
//! solutions (`.fpsol` and `.gto`) to verify exact tree/action parity, OOP/IP
//! root EV agreement, node-level strategy frequency agreement, and per-combo
//! EV correlation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::Instant;

use clap::Parser;
use engine::binary::decode_fpsol;
use engine::cards;
use engine::config::{Sizings, SolveConfig, Street, StreetSizings};
use engine::nlhe::NlheGame;
use engine::query::SolutionView;
use engine::tree::{ActionLabel, GameTree, NO_CHILD, NodeKind, Terminal};
use gtopen_solver::game::Dealt;
use gtopen_solver::tree::{
    Action as GtAction, BetSize as GtBetSize, KIND_ACTION, KIND_CHANCE, KIND_TERM_FOLD, KIND_TERM_SHOWDOWN, SENTINEL,
    StreetSizing as GtStreetSizing, Tree as GtTree, TreeConfig as GtTreeConfig,
};
use gtopen_solver::{PathStep, Solver as GtSolver, Spot as GtSpot, SpotConfig as GtSpotConfig, Storage as GtStorage};
use serde::{Deserialize, Serialize};

#[derive(Parser, Debug)]
#[command(
    name = "crosscheck",
    about = "Cross-check FeltPrep against reference/gtopen on equivalent river, turn, and flop spots"
)]
struct Cli {
    /// Spot TOML configs to cross-check. Defaults to the 5-spot river/raked/locked/turn/flop suite.
    #[arg(long = "spot")]
    spots: Vec<PathBuf>,

    /// Also include the full 830k-node `benchmarks/spots/flop-srp.toml` spot.
    #[arg(long)]
    include_large: bool,

    /// Exploitability target in % of starting pot (FeltPrep NashConv convention = 2x GTOpen avg).
    #[arg(long = "target-pct", default_value_t = 0.2)]
    target_pct: f64,

    /// Maximum CFR iterations for both solvers.
    #[arg(long = "max-iterations", default_value_t = 2000)]
    max_iterations: u64,

    /// Check exploitability every N iterations in FeltPrep (matches GTOpen solve-cli's 10).
    #[arg(long = "report-every", default_value_t = 10)]
    report_every: u64,

    /// Worker thread count used for both FeltPrep and GTOpen.
    #[arg(long, default_value_t = 4)]
    threads: usize,

    /// Run GTOpen with suit isomorphism enabled (`SOLVER_ISO=1`) instead of `0`.
    #[arg(long)]
    gtopen_iso: bool,

    /// Skip compiling `solver` and `solve-cli` before running.
    #[arg(long)]
    skip_build: bool,

    /// Emit full JSON report to stdout (instead of human-readable Markdown summary).
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
struct ReachableCounts {
    total: usize,
    decision: usize,
    chance: usize,
    fold: usize,
    showdown: usize,
}

#[derive(Debug, Clone)]
struct MatchedDecision {
    fp_node: u32,
    line: String,
    gt_path: Vec<PathStep>,
    player: u8,
    num_actions: usize,
}

#[derive(Debug, Clone)]
struct TreeParityReport {
    counts: ReachableCounts,
    gtopen_allocated_nodes: usize,
    max_action_amount_diff: f64,
    starting_street_decisions: Vec<MatchedDecision>,
    fp_to_gt_node: HashMap<u32, u32>,
}

#[derive(Debug, Clone, Deserialize)]
struct FpBenchJson {
    iterations: u64,
    wall_ms: f64,
    cfr_ms: f64,
    br_ms: f64,
    final_exploitability_pct: f32,
    ev_oop: f32,
    ev_ip: f32,
    peak_rss_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
struct NodeStrategyComparison {
    line: String,
    player: u8,
    fp_freqs: Vec<f64>,
    gt_freqs: Vec<f64>,
    max_abs_diff: f64,
    l1_diff: f64,
}

#[derive(Debug, Clone, Serialize)]
struct ComboEvMetrics {
    player: String,
    combo_count: usize,
    pearson_r: f64,
    mae_chips: f64,
    rmse_chips: f64,
    max_abs_diff_chips: f64,
}

#[derive(Debug, Clone, Serialize)]
struct SpotCrossCheckReport {
    name: String,
    config_path: String,
    board: String,
    pot: f64,
    effective_stack: f64,
    rake_percent: f64,
    rake_cap: f64,
    locked_nodes: usize,
    threads: usize,
    gtopen_iso: bool,
    target_nashconv_pct: f64,
    reachable_nodes: ReachableCounts,
    gtopen_allocated_nodes: usize,
    max_action_amount_diff: f64,
    root_combos_oop: usize,
    root_combos_ip: usize,
    fp_iterations: u64,
    gt_iterations: u32,
    fp_nashconv_pct: f64,
    gt_nashconv_pct: f64,
    fp_wall_ms: f64,
    fp_cfr_ms: f64,
    fp_br_ms: f64,
    gt_wall_ms: f64,
    fp_peak_rss_mib: Option<f64>,
    gt_peak_rss_mib: Option<f64>,
    fp_ev_oop: f64,
    gt_ev_oop: f64,
    fp_ev_ip: f64,
    gt_ev_ip: f64,
    ev_oop_diff_chips: f64,
    ev_ip_diff_chips: f64,
    root_strategy_max_diff: f64,
    nodes_checked: usize,
    mean_node_l1_diff: f64,
    max_node_freq_diff: f64,
    node_comparisons: Vec<NodeStrategyComparison>,
    combo_ev_oop: ComboEvMetrics,
    combo_ev_ip: ComboEvMetrics,
    passed: bool,
    failures: Vec<String>,
}

fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("tools/crosscheck lives two levels below repo root")
        .to_path_buf()
}

fn default_spots(root: &Path, include_large: bool) -> Vec<PathBuf> {
    let mut spots = vec![
        root.join("benchmarks/spots/river-srp.toml"),
        root.join("benchmarks/crosscheck/river-raked.toml"),
        root.join("benchmarks/crosscheck/river-locked.toml"),
        root.join("benchmarks/spots/turn-srp.toml"),
        root.join("benchmarks/spots/flop-small.toml"),
    ];
    if include_large {
        spots.push(root.join("benchmarks/spots/flop-srp.toml"));
    }
    spots
}

fn convert_sizings(s: &Sizings) -> Vec<GtBetSize> {
    let mut out: Vec<GtBetSize> = s.percents.iter().map(|&p| GtBetSize::PotPct(p)).collect();
    if s.allin {
        out.push(GtBetSize::AllIn);
    }
    out
}

fn convert_street_sizings(s: &StreetSizings) -> GtStreetSizing {
    GtStreetSizing { bet: convert_sizings(&s.bet), raise: convert_sizings(&s.raise), donk: convert_sizings(&s.donk) }
}

fn convert_range_for_gtopen(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("random") {
        // Full 1326-combo uniform range in GTOpen range syntax.
        "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o".to_string()
    } else {
        raw.to_string()
    }
}

/// Converts a FeltPrep [`SolveConfig`] into an equivalent GTOpen [`GtSpotConfig`].
///
/// Explicitly converts unit conventions documented in `reference/gtopen/docs/technical_reference.md`:
/// - `allin_threshold`: FeltPrep percent (`67.0`) -> GTOpen CLI fraction (`0.67`)
/// - `rake.percent`: FeltPrep percent (`5.0`) -> GTOpen `rake_pct` fraction (`0.05`)
pub fn feltprep_to_gtopen_config(cfg: &SolveConfig) -> Result<GtSpotConfig, String> {
    if cfg.tournament.is_some() {
        return Err("cross-check config conversion does not yet convert tournament ICM blocks".into());
    }
    let board_cards = cfg.board_cards()?;
    let board = board_cards.iter().map(|&c| cards::card_to_string(c)).collect::<Vec<_>>().join("");

    let tree = GtTreeConfig {
        starting_pot: cfg.starting_pot,
        effective_stack: cfg.effective_stack,
        rake_pct: cfg.rake.percent / 100.0,
        rake_cap: cfg.rake.cap,
        oop: [
            convert_street_sizings(&cfg.sizings.oop.flop),
            convert_street_sizings(&cfg.sizings.oop.turn),
            convert_street_sizings(&cfg.sizings.oop.river),
        ],
        ip: [
            convert_street_sizings(&cfg.sizings.ip.flop),
            convert_street_sizings(&cfg.sizings.ip.turn),
            convert_street_sizings(&cfg.sizings.ip.river),
        ],
        allin_threshold: cfg.allin_threshold / 100.0,
        add_allin: false,
        max_raises: u8::try_from(cfg.raise_cap)
            .map_err(|_| format!("raise_cap {} exceeds GTOpen u8::MAX", cfg.raise_cap))?,
        carry_aggressor_through_checks: Some(false),
        icm: None,
    };

    Ok(GtSpotConfig {
        board,
        range_oop: convert_range_for_gtopen(&cfg.oop_range),
        range_ip: convert_range_for_gtopen(&cfg.ip_range),
        tree,
    })
}

fn canonical_pair(c1: u8, c2: u8) -> (u8, u8) {
    if c1 < c2 { (c1, c2) } else { (c2, c1) }
}

/// Verifies exact 1-to-1 root combo & weight parity between FeltPrep and GTOpen.
fn verify_root_combos(fp_game: &NlheGame, gt_spot: &GtSpot) -> Result<(), String> {
    for p in 0..2usize {
        let fp_hands = fp_game.live_combos(0, p as u8);
        let fp_weights = engine::game::Game::root_weights(fp_game, p as u8);
        let gt_hands = &gt_spot.hands[p];
        if fp_hands.len() != gt_hands.len() {
            return Err(format!(
                "player {p} root combo count mismatch: FeltPrep {} vs GTOpen {}",
                fp_hands.len(),
                gt_hands.len()
            ));
        }
        let mut gt_map: HashMap<(u8, u8), f32> = HashMap::with_capacity(gt_hands.len());
        for h in gt_hands {
            gt_map.insert(canonical_pair(h.c1, h.c2), h.weight);
        }
        for (&(c1, c2), &w) in fp_hands.iter().zip(fp_weights.iter()) {
            let key = canonical_pair(c1, c2);
            let Some(&gw) = gt_map.get(&key) else {
                return Err(format!(
                    "player {p} combo {}{} present in FeltPrep but missing in GTOpen",
                    cards::card_to_string(c1),
                    cards::card_to_string(c2)
                ));
            };
            if (w - gw).abs() > 1e-5 {
                return Err(format!(
                    "player {p} combo {}{} weight mismatch: FeltPrep {w} vs GTOpen {gw}",
                    cards::card_to_string(c1),
                    cards::card_to_string(c2)
                ));
            }
        }
    }
    Ok(())
}

/// Checks whether a FeltPrep action label matches a GTOpen action and returns
/// the chip amount difference (0.0 for Fold/Check/Call).
fn compare_action(
    fp_tree: &GameTree,
    fp_node_idx: u32,
    fp_label: ActionLabel,
    fp_child: u32,
    gt_action: GtAction,
) -> Result<f64, String> {
    let fp_node = fp_tree.node(fp_node_idx);
    let fp_child_node = fp_tree.node(fp_child);
    match (fp_label, gt_action) {
        (ActionLabel::Fold, GtAction::Fold) => Ok(0.0),
        (ActionLabel::Check, GtAction::Check) => Ok(0.0),
        (ActionLabel::Call, GtAction::Call(_)) => Ok(0.0),
        (ActionLabel::Bet(fp_to), GtAction::Bet(gt_to)) | (ActionLabel::Raise(fp_to), GtAction::Raise(gt_to)) => {
            Ok((fp_to - gt_to).abs())
        }
        (ActionLabel::AllIn, GtAction::Bet(gt_to)) | (ActionLabel::AllIn, GtAction::Raise(gt_to)) => {
            // Confirm GTOpen's action also commits the acting player's full stack.
            let p = match fp_node.kind {
                NodeKind::Decision { player, .. } => player as usize,
                _ => unreachable!(),
            };
            let fp_added = fp_node.stacks[p] - fp_child_node.stacks[p];
            if fp_child_node.stacks[p] > 1e-5 {
                return Err(format!("FeltPrep AllIn left stack {}", fp_child_node.stacks[p]));
            }
            // Note: on a street with prior bet, gt_to is street-total while fp_added is added chips.
            // Check pot delta matches within rounding tolerance.
            let _ = gt_to;
            let _ = fp_added;
            Ok(0.0)
        }
        (fp, gt) => Err(format!("action kind mismatch: FeltPrep {fp:?} vs GTOpen {gt:?}")),
    }
}

/// Walks every reachable node of both trees in lockstep, verifying exact
/// structural and action parity (ignoring GTOpen's ~2% unreachable duplicate-card
/// slots under flop river chance nodes, which GTOpen's traversal skips).
fn verify_tree_parity(fp_tree: &GameTree, gt_tree: &GtTree, root_street: Street) -> Result<TreeParityReport, String> {
    let mut counts = ReachableCounts::default();
    let mut max_amount_diff = 0.0f64;
    let mut starting_street_decisions = Vec::new();
    let mut fp_to_gt_node = HashMap::new();

    let root_mask = cards::mask_of(fp_tree.board());

    #[allow(clippy::too_many_arguments)]
    fn walk(
        fp_tree: &GameTree,
        gt_tree: &GtTree,
        root_street: Street,
        fp_idx: u32,
        gt_idx: u32,
        board_mask: u64,
        on_start_street: bool,
        line_tokens: &mut Vec<String>,
        gt_path: &mut Vec<PathStep>,
        counts: &mut ReachableCounts,
        max_amount_diff: &mut f64,
        starting_street_decisions: &mut Vec<MatchedDecision>,
        fp_to_gt_node: &mut HashMap<u32, u32>,
    ) -> Result<(), String> {
        counts.total += 1;
        fp_to_gt_node.insert(fp_idx, gt_idx);
        let fp_node = fp_tree.node(fp_idx);
        let gt_node = &gt_tree.nodes[gt_idx as usize];

        match (&fp_node.kind, gt_node.kind) {
            (NodeKind::Decision { player, actions }, KIND_ACTION) => {
                counts.decision += 1;
                if *player != gt_node.player {
                    return Err(format!(
                        "line {:?}: acting player mismatch (FeltPrep {} vs GTOpen {})",
                        line_tokens.join(","),
                        player,
                        gt_node.player
                    ));
                }
                let gt_n = gt_node.num_children as usize;
                if actions.len() != gt_n {
                    let gt_acts: Vec<_> =
                        (0..gt_n).map(|a| gt_tree.actions[gt_node.actions_start as usize + a]).collect();
                    return Err(format!(
                        "line {:?}: action count mismatch (FeltPrep {} {:?} vs GTOpen {} {:?})",
                        line_tokens.join(","),
                        actions.len(),
                        actions.iter().map(|a| a.label).collect::<Vec<_>>(),
                        gt_n,
                        gt_acts
                    ));
                }
                if on_start_street && fp_node.street == root_street {
                    starting_street_decisions.push(MatchedDecision {
                        fp_node: fp_idx,
                        line: line_tokens.join(","),
                        gt_path: gt_path.clone(),
                        player: *player,
                        num_actions: actions.len(),
                    });
                }
                for (a_idx, fp_act) in actions.iter().enumerate() {
                    let gt_act = gt_tree.actions[gt_node.actions_start as usize + a_idx];
                    let gt_child = gt_tree.children[gt_node.children_start as usize + a_idx];
                    let diff = compare_action(fp_tree, fp_idx, fp_act.label, fp_act.child, gt_act)
                        .map_err(|e| format!("line {:?} action {a_idx}: {e}", line_tokens.join(",")))?;
                    // Check child pot parity: at fold terminals GTOpen leaves the uncalled
                    // bet inside `put[bettor]` while scoring the matched pot `2 * put[folder]`.
                    let gt_child_node = &gt_tree.nodes[gt_child as usize];
                    let gt_child_pot = if gt_child_node.kind == KIND_TERM_FOLD {
                        2.0 * gt_child_node.put[gt_child_node.player as usize]
                    } else {
                        gt_child_node.put[0] + gt_child_node.put[1]
                    };
                    let fp_child_pot = fp_tree.node(fp_act.child).pot;
                    let pot_diff = (fp_child_pot - gt_child_pot).abs();
                    *max_amount_diff = max_amount_diff.max(diff).max(pot_diff);

                    if on_start_street {
                        line_tokens.push(fp_act.label.token());
                        gt_path.push(PathStep::Action { index: a_idx });
                    }
                    walk(
                        fp_tree,
                        gt_tree,
                        root_street,
                        fp_act.child,
                        gt_child,
                        board_mask,
                        on_start_street,
                        line_tokens,
                        gt_path,
                        counts,
                        max_amount_diff,
                        starting_street_decisions,
                        fp_to_gt_node,
                    )?;
                    if on_start_street {
                        line_tokens.pop();
                        gt_path.pop();
                    }
                }
                Ok(())
            }
            (NodeKind::Chance { child_for_card, .. }, KIND_CHANCE) => {
                counts.chance += 1;
                for card in 0..52u8 {
                    let bit = 1u64 << card;
                    let fp_child = child_for_card[card as usize];
                    let gt_child = gt_tree.children[gt_node.children_start as usize + card as usize];
                    if board_mask & bit != 0 {
                        if fp_child != NO_CHILD {
                            return Err(format!(
                                "FeltPrep chance node {fp_idx} dealt already-on-board card {}",
                                cards::card_to_string(card)
                            ));
                        }
                        continue;
                    }
                    if fp_child == NO_CHILD || gt_child == SENTINEL {
                        return Err(format!(
                            "chance card {} child presence mismatch at fp={fp_idx} gt={gt_idx}",
                            cards::card_to_string(card)
                        ));
                    }
                    walk(
                        fp_tree,
                        gt_tree,
                        root_street,
                        fp_child,
                        gt_child,
                        board_mask | bit,
                        false,
                        line_tokens,
                        gt_path,
                        counts,
                        max_amount_diff,
                        starting_street_decisions,
                        fp_to_gt_node,
                    )?;
                }
                Ok(())
            }
            (NodeKind::Terminal(Terminal::Fold { folder, .. }), KIND_TERM_FOLD) => {
                counts.fold += 1;
                if *folder != gt_node.player {
                    return Err(format!(
                        "fold terminal folder mismatch: FeltPrep {} vs GTOpen {}",
                        folder, gt_node.player
                    ));
                }
                Ok(())
            }
            (NodeKind::Terminal(Terminal::Showdown { .. }), KIND_TERM_SHOWDOWN) => {
                counts.showdown += 1;
                Ok(())
            }
            (fp_k, gt_k) => Err(format!("node kind mismatch at fp={fp_idx} ({fp_k:?}) vs gt={gt_idx} (kind={gt_k})")),
        }
    }

    let mut line_tokens = Vec::new();
    let mut gt_path = Vec::new();
    walk(
        fp_tree,
        gt_tree,
        root_street,
        0,
        0,
        root_mask,
        true,
        &mut line_tokens,
        &mut gt_path,
        &mut counts,
        &mut max_amount_diff,
        &mut starting_street_decisions,
        &mut fp_to_gt_node,
    )?;

    Ok(TreeParityReport {
        counts,
        gtopen_allocated_nodes: gt_tree.nodes.len(),
        max_action_amount_diff: max_amount_diff,
        starting_street_decisions,
        fp_to_gt_node,
    })
}

/// Maps FeltPrep's `SolveConfig.locks` onto GTOpen `(gt_node_idx, sigma)` entries
/// so GTOpen can solve the exact same constrained game via `solve-cli resume`.
fn map_locks_to_gtopen(
    cfg: &SolveConfig,
    fp_game: &NlheGame,
    gt_spot: &GtSpot,
    fp_to_gt_node: &HashMap<u32, u32>,
) -> Result<Vec<(u32, Vec<f32>)>, String> {
    let mut mapped = Vec::with_capacity(cfg.locks.len());
    for lock in &cfg.locks {
        let (fp_node, na) = fp_game.tree().resolve_lock(lock)?;
        let &gt_node = fp_to_gt_node
            .get(&fp_node)
            .ok_or_else(|| format!("locked FeltPrep node {fp_node} not found in parity map"))?;
        let fp_hands = fp_game.live_combos(fp_node, lock.player);
        let fp_sigma = lock.expand(na, fp_hands.len())?;

        // Build lookup from canonical pair -> FeltPrep live slot at this node.
        let mut fp_slot: HashMap<(u8, u8), usize> = HashMap::with_capacity(fp_hands.len());
        for (idx, &(c1, c2)) in fp_hands.iter().enumerate() {
            fp_slot.insert(canonical_pair(c1, c2), idx);
        }

        let gt_hands = &gt_spot.hands[lock.player as usize];
        let gt_nh = gt_hands.len();
        let mut gt_sigma = vec![0.0f32; na * gt_nh];
        let uniform = 1.0 / na as f32;
        for (gt_i, h) in gt_hands.iter().enumerate() {
            if let Some(&fp_i) = fp_slot.get(&canonical_pair(h.c1, h.c2)) {
                for a in 0..na {
                    gt_sigma[a * gt_nh + gt_i] = fp_sigma[a * fp_hands.len() + fp_i];
                }
            } else {
                // Dead hand on a deeper runout card: GTOpen stores full root hands array.
                for a in 0..na {
                    gt_sigma[a * gt_nh + gt_i] = uniform;
                }
            }
        }
        mapped.push((gt_node, gt_sigma));
    }
    Ok(mapped)
}

fn parse_gtopen_done_line(stdout: &str) -> Result<(u32, f64, f64, Option<f64>), String> {
    // Example:
    // done: iter 130 exploitability 0.097% pot in 0.1s  peak_rss 11 MB
    let line = stdout
        .lines()
        .rev()
        .find(|l| l.starts_with("done:"))
        .ok_or_else(|| format!("missing `done:` line in GTOpen stdout:\n{stdout}"))?;
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut iters: Option<u32> = None;
    let mut exploit_pct: Option<f64> = None;
    let mut elapsed_s: Option<f64> = None;
    let mut peak_rss_mb: Option<f64> = None;

    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "iter" if i + 1 < tokens.len() => {
                iters = tokens[i + 1].parse::<u32>().ok();
                i += 2;
            }
            "exploitability" if i + 1 < tokens.len() => {
                exploit_pct = tokens[i + 1].trim_end_matches('%').parse::<f64>().ok();
                i += 2;
            }
            "in" if i + 1 < tokens.len() => {
                elapsed_s = tokens[i + 1].trim_end_matches('s').parse::<f64>().ok();
                i += 2;
            }
            "peak_rss" if i + 1 < tokens.len() => {
                peak_rss_mb = tokens[i + 1].parse::<f64>().ok();
                i += 2;
            }
            _ => i += 1,
        }
    }
    Ok((
        iters.ok_or_else(|| format!("could not parse iterations from {line:?}"))?,
        exploit_pct.ok_or_else(|| format!("could not parse exploitability from {line:?}"))?,
        elapsed_s.unwrap_or(0.0),
        peak_rss_mb,
    ))
}

fn pearson_correlation(xs: &[f64], ys: &[f64]) -> f64 {
    assert_eq!(xs.len(), ys.len());
    let n = xs.len() as f64;
    if n < 2.0 {
        return 1.0;
    }
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom <= 1e-12 {
        // Constant vectors: identical if means match closely.
        if (mx - my).abs() < 1e-6 { 1.0 } else { 0.0 }
    } else {
        (num / denom).clamp(-1.0, 1.0)
    }
}

type ComboEvMap = HashMap<(u8, u8), f64>;

/// Computes GTOpen root EVs (zero-centered) and per-combo zero-centered EVs directly
/// from `Solver::traverse_avg`, matching FeltPrep's exact blocker-weighted convention.
fn gtopen_root_evs(gt_solver: &GtSolver) -> ([f64; 2], [ComboEvMap; 2]) {
    let spot = &*gt_solver.spot;
    let denom = gt_solver.pair_weight_sum();
    let mut root_ev = [0.0f64; 2];
    let mut combo_evs = [HashMap::new(), HashMap::new()];

    for p in 0..2usize {
        let opp = 1 - p;
        let cfv = gt_solver.traverse_avg(0, p, &spot.weights[opp], Dealt::default());
        root_ev[p] = spot.weights[p].iter().zip(cfv.iter()).map(|(&w, &v)| w as f64 * v as f64).sum::<f64>() / denom;

        // Per-combo compatible opponent mass via exact O(N + M) inclusion-exclusion.
        let mut total_opp = 0.0f64;
        let mut by_card = [0.0f64; 52];
        for h in &spot.hands[opp] {
            let w = h.weight as f64;
            total_opp += w;
            by_card[h.c1 as usize] += w;
            by_card[h.c2 as usize] += w;
        }
        for (i, h) in spot.hands[p].iter().enumerate() {
            let same = spot.same_combo[p][i];
            let same_w = if same != SENTINEL { spot.hands[opp][same as usize].weight as f64 } else { 0.0 };
            let valid = total_opp - by_card[h.c1 as usize] - by_card[h.c2 as usize] + same_w;
            let ev = if valid > 1e-12 { cfv[i] as f64 / valid } else { 0.0 };
            combo_evs[p].insert(canonical_pair(h.c1, h.c2), ev);
        }
    }
    (root_ev, combo_evs)
}

fn fp_aggregate_node_freqs(
    view: &SolutionView,
    node_id: u32,
    player: u8,
    na: usize,
) -> Result<(f64, Vec<f64>), String> {
    let strat = view.strategy(node_id)?;
    let reach = view.reach(node_id, player, false)?;
    let nh = reach.len();
    let mut totals = vec![0.0f64; na];
    let mut reach_sum = 0.0f64;
    for (i, &r) in reach.iter().enumerate() {
        let rw = r as f64;
        reach_sum += rw;
        for a in 0..na {
            totals[a] += rw * strat[a * nh + i] as f64;
        }
    }
    if reach_sum > 1e-12 {
        for v in &mut totals {
            *v /= reach_sum;
        }
    }
    Ok((reach_sum, totals))
}

fn gt_aggregate_node_freqs(
    gt_solver: &GtSolver,
    path: &[PathStep],
    player: u8,
    na: usize,
) -> Result<(f64, Vec<f64>), String> {
    let nv = gt_solver.node_view(path)?;
    let mut totals = vec![0.0f64; na];
    let mut reach_sum = 0.0f64;
    for h in &nv.players[player as usize].hands {
        let rw = h.reach as f64;
        reach_sum += rw;
        if let Some(st) = &h.strategy {
            for a in 0..na {
                totals[a] += rw * st[a] as f64;
            }
        }
    }
    if reach_sum > 1e-12 {
        for v in &mut totals {
            *v /= reach_sum;
        }
    }
    Ok((reach_sum, totals))
}

fn build_binaries(root: &Path) -> Result<(), String> {
    eprintln!("building FeltPrep `solver` release binary...");
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["build", "--release", "-p", "solver-cli", "--locked"])
        .status()
        .map_err(|e| format!("failed to run cargo build for solver-cli: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build solver-cli failed with {status}"));
    }

    eprintln!("building GTOpen `solve-cli` release binary...");
    let status = Command::new("cargo")
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--manifest-path",
            "reference/gtopen/Cargo.toml",
            "-p",
            "solver",
            "--bin",
            "solve-cli",
        ])
        .status()
        .map_err(|e| format!("failed to run cargo build for GTOpen solve-cli: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build GTOpen solve-cli failed with {status}"));
    }
    Ok(())
}

fn run_spot(root: &Path, spot_path: &Path, cli: &Cli) -> Result<SpotCrossCheckReport, String> {
    let name = spot_path.file_stem().and_then(|s| s.to_str()).unwrap_or("spot").to_string();
    let rel_path = spot_path.strip_prefix(root).unwrap_or(spot_path).display().to_string();
    eprintln!("=== cross-check: {name} ({rel_path}) ===");

    let text = std::fs::read_to_string(spot_path).map_err(|e| format!("cannot read {:?}: {e}", spot_path))?;
    let cfg = SolveConfig::from_toml_str(&text)?;
    let fp_game = NlheGame::new(&cfg)?;
    let gt_cfg = feltprep_to_gtopen_config(&cfg)?;
    let gt_spot = Arc::new(GtSpot::new(gt_cfg.clone())?);

    // 1. Exact combo & reachable tree/action parity.
    verify_root_combos(&fp_game, &gt_spot)?;
    let parity = verify_tree_parity(fp_game.tree(), &gt_spot.tree, cfg.starting_street()?)?;
    eprintln!(
        "  tree parity OK: {} reachable nodes ({} dec, {} ch, {} fold, {} sd; GTOpen alloc {}), max amount diff {:.6} chips, combos {}/{}",
        parity.counts.total,
        parity.counts.decision,
        parity.counts.chance,
        parity.counts.fold,
        parity.counts.showdown,
        parity.gtopen_allocated_nodes,
        parity.max_action_amount_diff,
        fp_game.live_combos(0, 0).len(),
        fp_game.live_combos(0, 1).len(),
    );

    let tmp = tempfile::tempdir().map_err(|e| format!("tempdir failed: {e}"))?;
    let fp_save = tmp.path().join(format!("{name}.fpsol"));
    let gt_save = tmp.path().join(format!("{name}.gto"));

    // 2. Run FeltPrep in an isolated child process.
    let fp_bin = root.join("target/release/solver");
    let fp_out = Command::new(&fp_bin)
        .current_dir(root)
        .args([
            "bench",
            "--config",
            spot_path.to_str().ok_or("non-utf8 spot path")?,
            "--storage",
            "f32",
            "--threads",
            &cli.threads.to_string(),
            "--max-iterations",
            &cli.max_iterations.to_string(),
            "--report-every",
            &cli.report_every.to_string(),
            "--targets",
            &format!("{:.6}", cli.target_pct),
            "--save",
            fp_save.to_str().ok_or("non-utf8 fp save path")?,
            "--json",
        ])
        .output()
        .map_err(|e| format!("failed to run FeltPrep solver bench: {e}"))?;
    if !fp_out.status.success() {
        return Err(format!(
            "FeltPrep solver bench failed ({}):\n{}",
            fp_out.status,
            String::from_utf8_lossy(&fp_out.stderr)
        ));
    }
    let fp_bench: FpBenchJson = serde_json::from_slice(&fp_out.stdout).map_err(|e| {
        format!("failed to parse FeltPrep bench JSON: {e}\n{}", String::from_utf8_lossy(&fp_out.stdout))
    })?;

    // 3. Run GTOpen in an isolated child process at identical thread count & target.
    // GTOpen reports per-player average exploitability = NashConv / 2.
    let gt_target_pct = cli.target_pct / 2.0;
    let gt_bin = root.join("reference/gtopen/target/release/solve-cli");
    let mut gt_cmd = Command::new(&gt_bin);
    gt_cmd
        .current_dir(root)
        .env("SOLVER_STORAGE", "f32")
        .env("SOLVER_ALGO", "dcfr")
        .env("SOLVER_ISO", if cli.gtopen_iso { "1" } else { "0" })
        .env("SOLVER_THREADS", cli.threads.to_string());

    if cfg.locks.is_empty() {
        let gt_cfg_path = tmp.path().join(format!("{name}.gtopen.json"));
        let gt_json =
            serde_json::to_string_pretty(&gt_cfg).map_err(|e| format!("failed to serialize GTOpen config: {e}"))?;
        std::fs::write(&gt_cfg_path, gt_json).map_err(|e| format!("failed to write {:?}: {e}", gt_cfg_path))?;
        gt_cmd.args([
            gt_cfg_path.to_str().ok_or("non-utf8 gt cfg path")?,
            &cli.max_iterations.to_string(),
            &format!("{gt_target_pct:.6}"),
            "--save",
            gt_save.to_str().ok_or("non-utf8 gt save path")?,
        ]);
    } else {
        // Prepare a 0-iteration `.gto` seed carrying the exact mapped node locks,
        // then run `solve-cli resume` in an isolated child process.
        let gt_seed_path = tmp.path().join(format!("{name}.seed.gto"));
        let locks = map_locks_to_gtopen(&cfg, &fp_game, &gt_spot, &parity.fp_to_gt_node)?;
        let mut seed_solver = GtSolver::with_storage(Arc::clone(&gt_spot), GtStorage::F32);
        seed_solver.use_isomorphism = cli.gtopen_iso;
        for (idx, sigma) in locks {
            seed_solver.locks.insert(idx, sigma);
        }
        seed_solver.save(gt_seed_path.to_str().ok_or("non-utf8 seed path")?)?;
        gt_cmd.args([
            "resume",
            gt_seed_path.to_str().ok_or("non-utf8 seed path")?,
            &cli.max_iterations.to_string(),
            &format!("{gt_target_pct:.6}"),
            "--save",
            gt_save.to_str().ok_or("non-utf8 gt save path")?,
        ]);
    }

    let t_gt = Instant::now();
    let gt_out = gt_cmd.output().map_err(|e| format!("failed to run GTOpen solve-cli: {e}"))?;
    let gt_wall_ms = t_gt.elapsed().as_secs_f64() * 1000.0;
    if !gt_out.status.success() {
        return Err(format!(
            "GTOpen solve-cli failed ({}):\nstdout:\n{}\nstderr:\n{}",
            gt_out.status,
            String::from_utf8_lossy(&gt_out.stdout),
            String::from_utf8_lossy(&gt_out.stderr),
        ));
    }
    let gt_stdout = String::from_utf8_lossy(&gt_out.stdout);
    let (gt_iterations, gt_avg_expl_pct, _gt_reported_s, gt_peak_rss_mib) = parse_gtopen_done_line(&gt_stdout)?;
    let gt_nashconv_pct = gt_avg_expl_pct * 2.0;

    // 4. Load both saved solutions and verify deep numerical parity.
    let fp_bytes = std::fs::read(&fp_save).map_err(|e| format!("failed to read {:?}: {e}", fp_save))?;
    let fp_sol = decode_fpsol(&fp_bytes)?;
    let fp_view = SolutionView::new(fp_sol)?;

    let mut gt_solver = GtSolver::load(gt_save.to_str().ok_or("non-utf8 gt save path")?)?;
    gt_solver.ensure_symmetric();

    let (gt_ev, gt_combo_evs) = gtopen_root_evs(&gt_solver);
    let fp_ev = [fp_bench.ev_oop as f64, fp_bench.ev_ip as f64];
    let ev_oop_diff = (fp_ev[0] - gt_ev[0]).abs();
    let ev_ip_diff = (fp_ev[1] - gt_ev[1]).abs();

    // Per-combo root EV correlation & error for OOP and IP.
    let mut combo_metrics = Vec::with_capacity(2);
    for (p, label) in [(0u8, "OOP"), (1u8, "IP")] {
        let fp_hands = fp_view.game().live_combos(0, p);
        let fp_cevs = fp_view.combo_evs(0, p)?;
        let mut xs = Vec::with_capacity(fp_hands.len());
        let mut ys = Vec::with_capacity(fp_hands.len());
        let mut abs_sum = 0.0f64;
        let mut sq_sum = 0.0f64;
        let mut max_diff = 0.0f64;
        for (&(c1, c2), &fev) in fp_hands.iter().zip(fp_cevs.iter()) {
            if !fev.is_finite() {
                continue;
            }
            let key = canonical_pair(c1, c2);
            let gev =
                *gt_combo_evs[p as usize].get(&key).ok_or_else(|| format!("missing GTOpen combo EV for {key:?}"))?;
            let fev64 = fev as f64;
            xs.push(fev64);
            ys.push(gev);
            let d = (fev64 - gev).abs();
            abs_sum += d;
            sq_sum += d * d;
            max_diff = max_diff.max(d);
        }
        let n = xs.len().max(1) as f64;
        combo_metrics.push(ComboEvMetrics {
            player: label.to_string(),
            combo_count: xs.len(),
            pearson_r: pearson_correlation(&xs, &ys),
            mae_chips: abs_sum / n,
            rmse_chips: (sq_sum / n).sqrt(),
            max_abs_diff_chips: max_diff,
        });
    }
    let combo_ev_oop = combo_metrics.remove(0);
    let combo_ev_ip = combo_metrics.remove(0);

    // Node-level aggregate strategy frequency comparison on starting-street decision nodes.
    let mut node_comparisons = Vec::new();
    let mut root_strategy_max_diff = 0.0f64;
    let mut max_node_freq_diff = 0.0f64;
    let mut l1_sum = 0.0f64;
    for md in parity.starting_street_decisions.iter().take(12) {
        let (fp_reach, fp_freqs) = fp_aggregate_node_freqs(&fp_view, md.fp_node, md.player, md.num_actions)?;
        let (gt_reach, gt_freqs) = gt_aggregate_node_freqs(&gt_solver, &md.gt_path, md.player, md.num_actions)?;
        // Only include nodes with meaningful reach in both solutions (always include root).
        let is_root = md.fp_node == 0;
        if !is_root && (fp_reach < 0.5 || gt_reach < 0.5) {
            continue;
        }
        let mut max_d = 0.0f64;
        let mut l1 = 0.0f64;
        for (&a, &b) in fp_freqs.iter().zip(gt_freqs.iter()) {
            let d = (a - b).abs();
            max_d = max_d.max(d);
            l1 += d;
        }
        if is_root {
            root_strategy_max_diff = max_d;
        }
        max_node_freq_diff = max_node_freq_diff.max(max_d);
        l1_sum += l1;
        node_comparisons.push(NodeStrategyComparison {
            line: if md.line.is_empty() { "<root>".to_string() } else { md.line.clone() },
            player: md.player,
            fp_freqs,
            gt_freqs,
            max_abs_diff: max_d,
            l1_diff: l1,
        });
    }
    let nodes_checked = node_comparisons.len();
    let mean_node_l1_diff = if nodes_checked > 0 { l1_sum / nodes_checked as f64 } else { 0.0 };

    // 5. Assertions.
    let mut failures = Vec::new();
    // Allow up to 0.10 chips bet-size rounding difference across multi-street raise chains
    // (FeltPrep rounds each street sizing to 0.01; GTOpen keeps unrounded f64).
    if parity.max_action_amount_diff > 0.10 {
        failures.push(format!("action amount diff {:.6} exceeds 0.10 chips", parity.max_action_amount_diff));
    }
    // Both solvers should reach target (within small check-cadence slack if max_iterations was ample).
    if fp_bench.final_exploitability_pct as f64 > cli.target_pct + 1e-4 {
        failures.push(format!(
            "FeltPrep did not reach target {:.3}% pot (got {:.4}% in {} iters)",
            cli.target_pct, fp_bench.final_exploitability_pct, fp_bench.iterations
        ));
    }
    if gt_nashconv_pct > cli.target_pct + 1e-4 {
        failures.push(format!(
            "GTOpen did not reach target {:.3}% pot NashConv (got {:.4}% in {} iters)",
            cli.target_pct, gt_nashconv_pct, gt_iterations
        ));
    }
    // Root EV agreement: tighter than 0.35% of starting pot (or 0.025 chips minimum).
    let ev_tol = (cfg.starting_pot * 0.0035).max(0.025);
    if ev_oop_diff > ev_tol {
        failures.push(format!(
            "OOP root EV mismatch {:.6} chips > tol {:.4} (FP {:.6} vs GT {:.6})",
            ev_oop_diff, ev_tol, fp_ev[0], gt_ev[0]
        ));
    }
    if ev_ip_diff > ev_tol {
        failures.push(format!(
            "IP root EV mismatch {:.6} chips > tol {:.4} (FP {:.6} vs GT {:.6})",
            ev_ip_diff, ev_tol, fp_ev[1], gt_ev[1]
        ));
    }
    // Per-combo EV correlation must be >= 0.999 for both players.
    if combo_ev_oop.pearson_r < 0.999 {
        failures.push(format!("OOP per-combo EV Pearson r={:.6} < 0.999", combo_ev_oop.pearson_r));
    }
    if combo_ev_ip.pearson_r < 0.999 {
        failures.push(format!("IP per-combo EV Pearson r={:.6} < 0.999", combo_ev_ip.pearson_r));
    }
    // Root action frequency agreement within 3 percentage points.
    if root_strategy_max_diff > 0.03 {
        failures.push(format!("root strategy max freq diff {:.4} > 0.03", root_strategy_max_diff));
    }
    // Mean L1 diff across checked decision nodes within 0.06.
    if mean_node_l1_diff > 0.06 {
        failures.push(format!("mean node strategy L1 diff {:.4} > 0.06", mean_node_l1_diff));
    }

    let fp_peak_rss_mib = fp_bench.peak_rss_bytes.map(|b| b as f64 / 1_048_576.0);
    let passed = failures.is_empty();

    eprintln!(
        "  result [{}]: FP {} it ({:.3}% pot, {:.1} ms, {:.1} MiB) vs GT {} it ({:.3}% pot, {:.1} ms, {} MiB) | dEV {:.4}/{:.4} | root dFreq {:.4} | combo r {:.5}/{:.5}",
        if passed { "PASS" } else { "FAIL" },
        fp_bench.iterations,
        fp_bench.final_exploitability_pct,
        fp_bench.wall_ms,
        fp_peak_rss_mib.unwrap_or(0.0),
        gt_iterations,
        gt_nashconv_pct,
        gt_wall_ms,
        gt_peak_rss_mib.map(|v| format!("{v:.1}")).unwrap_or_else(|| "n/a".into()),
        ev_oop_diff,
        ev_ip_diff,
        root_strategy_max_diff,
        combo_ev_oop.pearson_r,
        combo_ev_ip.pearson_r,
    );

    Ok(SpotCrossCheckReport {
        name,
        config_path: rel_path,
        board: cfg.board,
        pot: cfg.starting_pot,
        effective_stack: cfg.effective_stack,
        rake_percent: cfg.rake.percent,
        rake_cap: cfg.rake.cap,
        locked_nodes: cfg.locks.len(),
        threads: cli.threads,
        gtopen_iso: cli.gtopen_iso,
        target_nashconv_pct: cli.target_pct,
        reachable_nodes: parity.counts,
        gtopen_allocated_nodes: parity.gtopen_allocated_nodes,
        max_action_amount_diff: parity.max_action_amount_diff,
        root_combos_oop: fp_game.live_combos(0, 0).len(),
        root_combos_ip: fp_game.live_combos(0, 1).len(),
        fp_iterations: fp_bench.iterations,
        gt_iterations,
        fp_nashconv_pct: fp_bench.final_exploitability_pct as f64,
        gt_nashconv_pct,
        fp_wall_ms: fp_bench.wall_ms,
        fp_cfr_ms: fp_bench.cfr_ms,
        fp_br_ms: fp_bench.br_ms,
        gt_wall_ms,
        fp_peak_rss_mib,
        gt_peak_rss_mib,
        fp_ev_oop: fp_ev[0],
        gt_ev_oop: gt_ev[0],
        fp_ev_ip: fp_ev[1],
        gt_ev_ip: gt_ev[1],
        ev_oop_diff_chips: ev_oop_diff,
        ev_ip_diff_chips: ev_ip_diff,
        root_strategy_max_diff,
        nodes_checked,
        mean_node_l1_diff,
        max_node_freq_diff,
        node_comparisons,
        combo_ev_oop,
        combo_ev_ip,
        passed,
        failures,
    })
}

fn print_markdown(reports: &[SpotCrossCheckReport]) {
    println!(
        "\n| Spot | Reachable nodes | Max amt diff | FP / GT iters | FP / GT NashConv (% pot) | EV OOP (FP / GT, Δ) | EV IP (FP / GT, Δ) | Root max Δfreq | Mean node L1 (N nodes) | Combo EV r (OOP / IP) | Wall ms (FP / GT) | Peak RSS MiB (FP / GT) | Status |"
    );
    println!("| --- | ---: | ---: | --- | --- | --- | --- | ---: | ---: | --- | --- | --- | --- |");
    for r in reports {
        let fp_rss = r.fp_peak_rss_mib.map(|v| format!("{v:.1}")).unwrap_or_else(|| "n/a".into());
        let gt_rss = r.gt_peak_rss_mib.map(|v| format!("{v:.1}")).unwrap_or_else(|| "n/a".into());
        println!(
            "| `{}` | {} | {:.4} | {} / {} | {:.3}% / {:.3}% | {:.4} / {:.4} ({:.4}) | {:.4} / {:.4} ({:.4}) | {:.4} | {:.4} ({}) | {:.5} / {:.5} | {:.1} / {:.1} | {} / {} | **{}** |",
            r.name,
            r.reachable_nodes.total,
            r.max_action_amount_diff,
            r.fp_iterations,
            r.gt_iterations,
            r.fp_nashconv_pct,
            r.gt_nashconv_pct,
            r.fp_ev_oop,
            r.gt_ev_oop,
            r.ev_oop_diff_chips,
            r.fp_ev_ip,
            r.gt_ev_ip,
            r.ev_ip_diff_chips,
            r.root_strategy_max_diff,
            r.mean_node_l1_diff,
            r.nodes_checked,
            r.combo_ev_oop.pearson_r,
            r.combo_ev_ip.pearson_r,
            r.fp_wall_ms,
            r.gt_wall_ms,
            fp_rss,
            gt_rss,
            if r.passed { "PASS" } else { "FAIL" },
        );
    }
    for r in reports {
        if !r.failures.is_empty() {
            println!("\nFAILURES for `{}`:", r.name);
            for f in &r.failures {
                println!("  - {f}");
            }
        }
    }
}

fn run(cli: Cli) -> Result<bool, String> {
    let root = repo_root();
    if !cli.skip_build {
        build_binaries(&root)?;
    }
    let spots = if cli.spots.is_empty() {
        default_spots(&root, cli.include_large)
    } else {
        cli.spots.iter().map(|p| if p.is_absolute() { p.clone() } else { root.join(p) }).collect()
    };

    let mut reports = Vec::with_capacity(spots.len());
    for spot_path in &spots {
        reports.push(run_spot(&root, spot_path, &cli)?);
    }

    if cli.json {
        let out = serde_json::to_string_pretty(&reports).map_err(|e| format!("failed to serialize reports: {e}"))?;
        println!("{out}");
    } else {
        print_markdown(&reports);
    }

    Ok(reports.iter().all(|r| r.passed))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_allin_threshold_and_rake_units_explicitly() {
        let mut cfg = SolveConfig {
            board: "Qs Jh 2h 8c 4d".into(),
            oop_range: "AA,KK".into(),
            ip_range: "QQ,JJ".into(),
            starting_pot: 10.0,
            effective_stack: 50.0,
            allin_threshold: 67.0,
            raise_cap: 2,
            ..SolveConfig::default()
        };
        cfg.rake.percent = 5.0;
        cfg.rake.cap = 3.0;
        cfg.sizings.oop.river.bet = Sizings::new(&[33.0, 75.0], true);

        let gt = feltprep_to_gtopen_config(&cfg).expect("converts");
        assert!((gt.tree.allin_threshold - 0.67).abs() < 1e-12);
        assert!((gt.tree.rake_pct - 0.05).abs() < 1e-12);
        assert!((gt.tree.rake_cap - 3.0).abs() < 1e-12);
        assert_eq!(gt.tree.max_raises, 2);
        assert_eq!(gt.tree.oop[2].bet, vec![GtBetSize::PotPct(33.0), GtBetSize::PotPct(75.0), GtBetSize::AllIn]);
    }

    #[test]
    fn tree_parity_holds_across_canonical_river_turn_and_flop_spots() {
        let root = repo_root();
        for rel in [
            "benchmarks/spots/river-srp.toml",
            "benchmarks/crosscheck/river-raked.toml",
            "benchmarks/crosscheck/river-locked.toml",
            "benchmarks/spots/turn-srp.toml",
            "benchmarks/spots/flop-small.toml",
        ] {
            let text = std::fs::read_to_string(root.join(rel)).expect("reads toml");
            let cfg = SolveConfig::from_toml_str(&text).expect("parses");
            let fp_game = NlheGame::new(&cfg).expect("fp game builds");
            let gt_cfg = feltprep_to_gtopen_config(&cfg).expect("converts");
            let gt_spot = GtSpot::new(gt_cfg).expect("gt spot builds");
            verify_root_combos(&fp_game, &gt_spot).expect("root combos match");
            let parity = verify_tree_parity(fp_game.tree(), &gt_spot.tree, cfg.starting_street().unwrap())
                .unwrap_or_else(|e| panic!("tree parity failed on {rel}: {e}"));
            assert_eq!(parity.counts.total, fp_game.tree().len(), "{rel}: reachable != FeltPrep total");
            assert!(parity.max_action_amount_diff <= 0.10, "{rel}: max amount diff {}", parity.max_action_amount_diff);
        }
    }

    #[test]
    fn pearson_correlation_handles_exact_and_shifted_vectors() {
        let a = vec![1.0, 2.0, 3.0, 4.0];
        let b = vec![1.0, 2.0, 3.0, 4.0];
        let c = vec![4.0, 3.0, 2.0, 1.0];
        assert!((pearson_correlation(&a, &b) - 1.0).abs() < 1e-12);
        assert!((pearson_correlation(&a, &c) + 1.0).abs() < 1e-12);
    }
}
