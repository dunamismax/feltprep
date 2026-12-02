//! Shared authoritative query and analytics layer over a solved [`Solution`].
//!
//! Lifted out of `wasm/src/lib.rs` and `cli/src/show.rs` so the native HTTP API server
//! (`feltprep-api`), the CLI (`solver`), and the WASM bindings all execute identical,
//! battle-tested poker math:
//!
//! - Exact memory and tree preflight ([`tree_stats`]) for both `f32` and `i16` storage.
//! - Node metadata, action `% pot` formatting, and `--line` navigation.
//! - Per-combo reach vectors, zero-sum EVs ([`SolutionView::combo_evs`]), per-action EVs
//!   ([`SolutionView::combo_action_evs`]), and [`SolutionView::combo_ev_weights`]
//!   (`reach * compatible_mass`).
//! - Exact card-removal showdown equity ([`SolutionView::combo_equity`]) and equity
//!   realization ([`SolutionView::combo_eqr`]).
//! - Made-hand and draw classification ([`classify_hand`],
//!   [`SolutionView::node_hand_categories`]).
//! - Blocker impact scores ([`SolutionView::blocker_scores`]).
//! - 52-card runout hotness matrix ([`SolutionView::runout_matrix`]).
//! - Instant Max-Exploit Best Response against a locked or overridden profile
//!   ([`SolutionView::max_exploit`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::br::{self, StrategyProfile};
use crate::cards::{self, Card, NUM_CARDS};
use crate::config::SolveConfig;
use crate::evaluator::{eval5, eval7};
use crate::game::Game;
use crate::icm;
use crate::nlhe::NlheGame;
use crate::range::{self, Range, NUM_COMBOS};
use crate::solution::{NodeStrategy, RootEvs, Solution};
use crate::terminal::Hand;
use crate::tree::{Action, ActionLabel, GameTree, NodeKind, Street, Terminal, NO_CHILD};

// =====================================================================================
// Preflight & range utilities
// =====================================================================================

/// Node counts broken down by node kind, serializable for preflight responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCountsView {
    pub decision: usize,
    pub chance: usize,
    pub fold: usize,
    pub showdown: usize,
    pub total: usize,
}

/// Exact tree-geometry and memory preflight for a [`SolveConfig`], built without
/// allocating the solver's regret or strategy arrays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeStats {
    pub nodes: NodeCountsView,
    pub boards: usize,
    pub locks: usize,
    pub root_combos: [usize; 2],
    pub strategy_entries: usize,
    /// Bytes held by regret + cumulative-strategy arrays in `f32` mode (`entries * 8`).
    pub f32_storage_bytes: usize,
    /// Bytes held by regret + cumulative-strategy arrays + scale tables in `i16` mode.
    pub i16_storage_bytes: usize,
    /// Bytes of the final average-strategy payload (`entries * 4`).
    pub solution_strategy_bytes: usize,
    /// Bytes held by the shared per-board chance maps.
    pub chance_map_bytes: usize,
    /// Total solver working-set estimate in `f32` mode (`f32_storage_bytes + chance_map_bytes`).
    pub f32_total_bytes: usize,
    /// Total solver working-set estimate in `i16` mode (`i16_storage_bytes + chance_map_bytes`).
    pub i16_total_bytes: usize,
}

/// Computes exact node counts and `f32` / `i16` memory requirements for `cfg` without
/// allocating solver arrays.
pub fn tree_stats(cfg: &SolveConfig) -> Result<TreeStats, String> {
    let game = NlheGame::new(cfg)?;
    let tree = game.tree();
    let counts = tree.counts();

    let mut entries = 0usize;
    for idx in 0..tree.len() as u32 {
        if let NodeKind::Decision { player, actions } = &tree.node(idx).kind {
            entries += actions.len() * game.live_combos(idx, *player).len();
        }
    }

    let f32_storage_bytes = entries * 2 * std::mem::size_of::<f32>();
    // Matches `cfr::Array::I16::bytes()` for both `regrets` and `strat_sum`:
    // each holds `entries * 2` payload bytes plus `tree.len() * 4` scale-table bytes.
    let i16_storage_bytes = 2 * (entries * std::mem::size_of::<i16>() + tree.len() * std::mem::size_of::<f32>());
    let solution_strategy_bytes = entries * std::mem::size_of::<f32>();
    let chance_map_bytes = game.chance_map_bytes();
    let root = game.root();

    Ok(TreeStats {
        nodes: NodeCountsView {
            decision: counts.decision,
            chance: counts.chance,
            fold: counts.fold,
            showdown: counts.showdown,
            total: counts.total,
        },
        boards: game.num_boards(),
        locks: game.locked_nodes().len(),
        root_combos: [game.live_combos(root, 0).len(), game.live_combos(root, 1).len()],
        strategy_entries: entries,
        f32_storage_bytes,
        i16_storage_bytes,
        solution_strategy_bytes,
        chance_map_bytes,
        f32_total_bytes: f32_storage_bytes + chance_map_bytes,
        i16_total_bytes: i16_storage_bytes + chance_map_bytes,
    })
}

/// Parsed range summary in canonical 1,326-combo order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RangeSummary {
    pub num_combos: usize,
    pub nonzero: usize,
    pub total_weight: f32,
    pub weights: Vec<f32>,
}

/// Parses a PioSOLVER/Equilab range string (or `"random"`) into a [`RangeSummary`].
pub fn parse_range_summary(range: &str) -> Result<RangeSummary, String> {
    let parsed = if range.trim().eq_ignore_ascii_case("random") { Range::uniform_full() } else { Range::parse(range)? };
    let weights = parsed.weights().to_vec();
    let nonzero = weights.iter().filter(|&&w| w > 0.0).count();
    let total_weight = weights.iter().sum::<f32>();
    Ok(RangeSummary { num_combos: NUM_COMBOS, nonzero, total_weight, weights })
}

/// All 1,326 canonical combo strings (`"AhKh"`, ...) in canonical combo-index order.
pub fn all_combo_labels() -> Vec<String> {
    (0..NUM_COMBOS)
        .map(|i| {
            let (a, b) = range::combo_cards(i);
            format!("{}{}", cards::card_to_string(a), cards::card_to_string(b))
        })
        .collect()
}

/// Canonical 13×13 matrix index (`row * 13 + col` in `0..169`) for a concrete combo `(a, b)`.
///
/// Rows and columns run `A..2` (`0..13`); pairs sit on the diagonal, suited combos above
/// (`row < col`), and offsuit combos below (`row > col`).
pub fn grid_cell_index(a: Card, b: Card) -> usize {
    let (ra, rb) = (cards::rank(a), cards::rank(b));
    let (hi, lo) = if ra >= rb { (ra, rb) } else { (rb, ra) };
    let (row, col) = if hi == lo {
        ((12 - hi) as usize, (12 - hi) as usize)
    } else if cards::suit(a) == cards::suit(b) {
        ((12 - hi) as usize, (12 - lo) as usize)
    } else {
        ((12 - lo) as usize, (12 - hi) as usize)
    };
    row * 13 + col
}

/// Canonical 13×13 hand-class label (`"AA"`, `"AKs"`, `"AKo"`, ..., `"22"`) for `(row, col)`.
pub fn grid_cell_label(row: u8, col: u8) -> String {
    let r_row = cards::RANK_CHARS[(12 - row) as usize];
    let r_col = cards::RANK_CHARS[(12 - col) as usize];
    if row == col {
        format!("{r_row}{r_col}")
    } else if row < col {
        format!("{r_row}{r_col}s")
    } else {
        format!("{r_col}{r_row}o")
    }
}

fn finite(v: f32) -> Option<f32> {
    v.is_finite().then_some(v)
}

// =====================================================================================
// Action presentation & line navigation
// =====================================================================================

/// Canonical action kind string (`"fold"`, `"check"`, `"call"`, `"bet"`, `"raise"`, `"allin"`).
pub fn action_kind_str(label: ActionLabel) -> &'static str {
    match label {
        ActionLabel::Fold => "fold",
        ActionLabel::Check => "check",
        ActionLabel::Call => "call",
        ActionLabel::Bet(_) => "bet",
        ActionLabel::Raise(_) => "raise",
        ActionLabel::AllIn => "allin",
    }
}

/// Human-readable action text (`"fold"`, `"check"`, `"call"`, `"all-in"`, `"bet to 5.00"`, ...).
pub fn action_label_text(label: ActionLabel) -> String {
    match label {
        ActionLabel::Fold => "fold".to_string(),
        ActionLabel::Check => "check".to_string(),
        ActionLabel::Call => "call".to_string(),
        ActionLabel::AllIn => "all-in".to_string(),
        ActionLabel::Bet(x) => format!("bet to {x:.2}"),
        ActionLabel::Raise(x) => format!("raise to {x:.2}"),
    }
}

/// Percent-of-pot for a bet or raise action, matching [`SolveConfig`]'s sizing tables:
/// a bet's percent is against the pot at `node`; a raise's percent is against the
/// post-call pot. `None` for fold/check/call/all-in.
pub fn action_percent(tree: &GameTree, node: u32, player: u8, actions: &[Action], action: &Action) -> Option<f64> {
    let n = tree.node(node);
    match action.label {
        ActionLabel::Bet(amount) => Some(100.0 * amount / n.pot),
        ActionLabel::Raise(_) => {
            let call = actions.iter().find(|a| matches!(a.label, ActionLabel::Call))?;
            let post_call_pot = tree.node(call.child).pot;
            let to_call = post_call_pot - n.pot;
            let added = n.stacks[player as usize] - tree.node(action.child).stacks[player as usize];
            Some(100.0 * (added - to_call) / post_call_pot)
        }
        _ => None,
    }
}

/// Short grid/legend code: `"F"`, `"X"`, `"C"`, `"A"`, `"B<pct>"`, or `"R<pct>"`.
pub fn action_short_code(tree: &GameTree, node: u32, player: u8, actions: &[Action], action: &Action) -> String {
    match action.label {
        ActionLabel::Fold => "F".to_string(),
        ActionLabel::Check => "X".to_string(),
        ActionLabel::Call => "C".to_string(),
        ActionLabel::AllIn => "A".to_string(),
        ActionLabel::Bet(_) => {
            let pct = action_percent(tree, node, player, actions, action).unwrap_or(f64::NAN);
            format!("B{}", pct.round() as i64)
        }
        ActionLabel::Raise(_) => {
            let pct = action_percent(tree, node, player, actions, action).unwrap_or(f64::NAN);
            format!("R{}", pct.round() as i64)
        }
    }
}

/// Descriptive token used in error messages and CLI headers (e.g. `"bet:75 (bet to 4.12)"`).
pub fn describe_action(tree: &GameTree, node: u32, player: u8, actions: &[Action], action: &Action) -> String {
    match action.label {
        ActionLabel::Bet(x) => match action_percent(tree, node, player, actions, action) {
            Some(p) => format!("bet:{} ({x:.2})", p.round() as i64),
            None => format!("bet ({x:.2})"),
        },
        ActionLabel::Raise(x) => match action_percent(tree, node, player, actions, action) {
            Some(p) => format!("raise:{} ({x:.2})", p.round() as i64),
            None => format!("raise ({x:.2})"),
        },
        other => action_label_text(other),
    }
}

/// Matches a single line token (`fold`, `check`, `call`, `allin`, `bet:75`, `raise:60`)
/// against the actions at a decision node.
pub fn match_action(tree: &GameTree, node: u32, player: u8, actions: &[Action], token: &str) -> Option<usize> {
    let low = token.to_ascii_lowercase();
    if let Some(pct_str) = low.strip_prefix("bet:") {
        let want: i64 = pct_str.trim().parse().ok()?;
        return actions.iter().position(|a| {
            matches!(a.label, ActionLabel::Bet(_))
                && action_percent(tree, node, player, actions, a).map(|p| p.round() as i64) == Some(want)
        });
    }
    if let Some(pct_str) = low.strip_prefix("raise:") {
        let want: i64 = pct_str.trim().parse().ok()?;
        return actions.iter().position(|a| {
            matches!(a.label, ActionLabel::Raise(_))
                && action_percent(tree, node, player, actions, a).map(|p| p.round() as i64) == Some(want)
        });
    }
    let want_label = match low.as_str() {
        "fold" => ActionLabel::Fold,
        "check" => ActionLabel::Check,
        "call" => ActionLabel::Call,
        "allin" => ActionLabel::AllIn,
        _ => return None,
    };
    actions.iter().position(|a| a.label == want_label)
}

/// Walks a comma-separated action line (e.g. `"check,bet:75,call"`) from the root and
/// returns the landing node ID. Empty or `None` returns the root.
pub fn resolve_line(tree: &GameTree, line: Option<&str>) -> Result<u32, String> {
    let mut node = tree.root();
    let Some(line) = line else { return Ok(node) };
    for (step, token) in line.split(',').map(str::trim).filter(|s| !s.is_empty()).enumerate() {
        let NodeKind::Decision { player, actions } = &tree.node(node).kind else {
            return Err(format!(
                "line step {step} (\"{token}\"): node {node} is not a decision node ({:?})",
                tree.node(node).kind
            ));
        };
        let idx = match_action(tree, node, *player, actions, token).ok_or_else(|| {
            let have: Vec<String> = actions.iter().map(|a| describe_action(tree, node, *player, actions, a)).collect();
            format!("line step {step}: no action matches \"{token}\" at node {node}; have [{}]", have.join(", "))
        })?;
        node = actions[idx].child;
    }
    Ok(node)
}

// =====================================================================================
// Hand-category classification (made hands & draws)
// =====================================================================================

/// Detailed made-hand category relative to the current board (3, 4, or 5 cards).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MadeHandCategory {
    StraightFlush,
    Quads,
    FullHouse,
    Flush,
    Straight,
    /// Pocket pair that hit a matching rank on the board.
    Set,
    /// Three of a kind using a paired board plus one hole card (or trips on board).
    Trips,
    TwoPair,
    /// Pocket pair strictly higher than the highest board card.
    Overpair,
    /// Pairs the highest board card.
    TopPair,
    /// Pairs the second-highest distinct board rank (or pocket pair between top and 2nd).
    SecondPair,
    /// Third/bottom pair, pocket pair below second board card, or board pair only.
    WeakPair,
    AceHigh,
    HighCard,
}

impl MadeHandCategory {
    pub const ALL: [MadeHandCategory; 14] = [
        MadeHandCategory::StraightFlush,
        MadeHandCategory::Quads,
        MadeHandCategory::FullHouse,
        MadeHandCategory::Flush,
        MadeHandCategory::Straight,
        MadeHandCategory::Set,
        MadeHandCategory::Trips,
        MadeHandCategory::TwoPair,
        MadeHandCategory::Overpair,
        MadeHandCategory::TopPair,
        MadeHandCategory::SecondPair,
        MadeHandCategory::WeakPair,
        MadeHandCategory::AceHigh,
        MadeHandCategory::HighCard,
    ];

    pub fn key(self) -> &'static str {
        match self {
            MadeHandCategory::StraightFlush => "straight_flush",
            MadeHandCategory::Quads => "quads",
            MadeHandCategory::FullHouse => "full_house",
            MadeHandCategory::Flush => "flush",
            MadeHandCategory::Straight => "straight",
            MadeHandCategory::Set => "set",
            MadeHandCategory::Trips => "trips",
            MadeHandCategory::TwoPair => "two_pair",
            MadeHandCategory::Overpair => "overpair",
            MadeHandCategory::TopPair => "top_pair",
            MadeHandCategory::SecondPair => "second_pair",
            MadeHandCategory::WeakPair => "weak_pair",
            MadeHandCategory::AceHigh => "ace_high",
            MadeHandCategory::HighCard => "high_card",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MadeHandCategory::StraightFlush => "Straight Flush",
            MadeHandCategory::Quads => "Quads",
            MadeHandCategory::FullHouse => "Full House",
            MadeHandCategory::Flush => "Flush",
            MadeHandCategory::Straight => "Straight",
            MadeHandCategory::Set => "Set",
            MadeHandCategory::Trips => "Trips",
            MadeHandCategory::TwoPair => "Two Pair",
            MadeHandCategory::Overpair => "Overpair",
            MadeHandCategory::TopPair => "Top Pair",
            MadeHandCategory::SecondPair => "Second Pair",
            MadeHandCategory::WeakPair => "Weak Pair",
            MadeHandCategory::AceHigh => "Ace High",
            MadeHandCategory::HighCard => "High Card",
        }
    }
}

/// Draw flags relative to a 3-card flop or 4-card turn board (all false on 5-card river).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DrawFlags {
    /// Four cards of one suit using at least one hole card (not already a made flush).
    pub flush_draw: bool,
    /// Flop only: three cards of one suit using at least one hole card.
    pub backdoor_flush_draw: bool,
    /// Open-ended straight draw (8+ distinct ranks complete a straight using a hole card).
    pub oesd: bool,
    /// Gutshot straight draw (4–7 distinct ranks complete a straight using a hole card).
    pub gutshot: bool,
    /// Both a flush draw and a straight draw (`flush_draw && (oesd || gutshot)`).
    pub combo_draw: bool,
}

/// Complete hand classification for one combo on a 3-, 4-, or 5-card board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandClassification {
    pub made: MadeHandCategory,
    pub draws: DrawFlags,
}

fn eval_best_5_to_7(cards_all: &[Card]) -> u32 {
    match cards_all.len() {
        5 => eval5(&[cards_all[0], cards_all[1], cards_all[2], cards_all[3], cards_all[4]]),
        6 => {
            let mut best = 0u32;
            for skip in 0..6 {
                let mut five = [0u8; 5];
                let mut k = 0;
                for (i, &c) in cards_all.iter().enumerate() {
                    if i != skip {
                        five[k] = c;
                        k += 1;
                    }
                }
                best = best.max(eval5(&five));
            }
            best
        }
        7 => eval7(&[cards_all[0], cards_all[1], cards_all[2], cards_all[3], cards_all[4], cards_all[5], cards_all[6]]),
        n => panic!("classify_hand expects 3..=5 board cards (5..=7 total cards), got {n}"),
    }
}

fn has_straight_in_rank_mask(mask: u16) -> bool {
    let x = mask & (mask >> 1) & (mask >> 2) & (mask >> 3) & (mask >> 4);
    if x != 0 {
        return true;
    }
    const WHEEL: u16 = (1 << 12) | 0b1111;
    mask & WHEEL == WHEEL
}

/// Classifies `hole` on `board` (3, 4, or 5 cards) into its made-hand category and draw
/// flags.
pub fn classify_hand(hole: Hand, board: &[Card]) -> HandClassification {
    assert!((3..=5).contains(&board.len()), "board must have 3, 4, or 5 cards, got {}", board.len());
    let mut all = Vec::with_capacity(board.len() + 2);
    all.extend_from_slice(board);
    all.push(hole.0);
    all.push(hole.1);

    let rank_val = eval_best_5_to_7(&all);
    let cat = rank_val >> 20;

    let h0_rank = cards::rank(hole.0);
    let h1_rank = cards::rank(hole.1);
    let is_pocket_pair = h0_rank == h1_rank;

    let mut board_ranks: Vec<u8> = board.iter().map(|&c| cards::rank(c)).collect();
    board_ranks.sort_unstable_by(|a, b| b.cmp(a));
    let mut distinct_board_ranks = board_ranks.clone();
    distinct_board_ranks.dedup();
    let top_board_rank = distinct_board_ranks[0];
    let second_board_rank = distinct_board_ranks.get(1).copied();

    let made = match cat {
        8 => MadeHandCategory::StraightFlush,
        7 => MadeHandCategory::Quads,
        6 => MadeHandCategory::FullHouse,
        5 => MadeHandCategory::Flush,
        4 => MadeHandCategory::Straight,
        3 => {
            if is_pocket_pair && board_ranks.contains(&h0_rank) {
                MadeHandCategory::Set
            } else {
                MadeHandCategory::Trips
            }
        }
        2 => MadeHandCategory::TwoPair,
        1 => {
            if is_pocket_pair {
                if h0_rank > top_board_rank {
                    MadeHandCategory::Overpair
                } else if second_board_rank.is_some_and(|r2| h0_rank > r2) {
                    MadeHandCategory::SecondPair
                } else {
                    MadeHandCategory::WeakPair
                }
            } else if h0_rank == top_board_rank || h1_rank == top_board_rank {
                MadeHandCategory::TopPair
            } else if second_board_rank.is_some_and(|r2| h0_rank == r2 || h1_rank == r2) {
                MadeHandCategory::SecondPair
            } else {
                MadeHandCategory::WeakPair
            }
        }
        _ => {
            if h0_rank == 12 || h1_rank == 12 {
                MadeHandCategory::AceHigh
            } else {
                MadeHandCategory::HighCard
            }
        }
    };

    let mut draws = DrawFlags::default();
    if board.len() < 5 {
        let mut board_suits = [0u8; 4];
        for &c in board {
            board_suits[cards::suit(c) as usize] += 1;
        }
        let mut hole_suits = [0u8; 4];
        hole_suits[cards::suit(hole.0) as usize] += 1;
        hole_suits[cards::suit(hole.1) as usize] += 1;

        // Flush / backdoor flush draws require at least one hole card of that suit and
        // not already having a made flush or better flush.
        if cat < 5 {
            for s in 0..4 {
                let total = board_suits[s] + hole_suits[s];
                if hole_suits[s] > 0 && total == 4 {
                    draws.flush_draw = true;
                } else if board.len() == 3 && hole_suits[s] > 0 && total == 3 {
                    draws.backdoor_flush_draw = true;
                }
            }
        }

        // Straight draws: count distinct ranks (0..13) that complete a straight when
        // added to `all`, where the board alone + that rank does NOT already form the
        // same straight without using at least one hole card.
        if cat < 4 {
            let mut board_mask = 0u16;
            for &c in board {
                board_mask |= 1u16 << cards::rank(c);
            }
            let all_mask = board_mask | (1u16 << h0_rank) | (1u16 << h1_rank);
            let mut completing_ranks = 0u32;
            for r in 0..13u8 {
                let bit = 1u16 << r;
                if all_mask & bit != 0 {
                    continue;
                }
                if has_straight_in_rank_mask(all_mask | bit) && !has_straight_in_rank_mask(board_mask | bit) {
                    completing_ranks += 1;
                }
            }
            if completing_ranks >= 2 {
                draws.oesd = true;
            } else if completing_ranks == 1 {
                draws.gutshot = true;
            }
        }

        draws.combo_draw = draws.flush_draw && (draws.oesd || draws.gutshot);
    }

    HandClassification { made, draws }
}

// =====================================================================================
// View DTOs returned by SolutionView
// =====================================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockSummaryView {
    pub node: u32,
    pub player: u8,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TournamentMetaView {
    pub stacks: Vec<f64>,
    pub payouts: Vec<f64>,
    pub seats: [usize; 2],
    /// Pairwise bubble-factor matrix `m[hero][villain]`, with `None` where non-finite.
    pub bubble_factors: Vec<Vec<Option<f64>>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolutionMetaView {
    pub format_version: u32,
    pub engine_version: String,
    pub iterations: u64,
    pub wall_seconds: f64,
    pub exploitability_chips: f32,
    pub exploitability_pct_of_pot: f32,
    pub payoff_unit: String,
    pub gain: [f32; 2],
    pub tournament: Option<TournamentMetaView>,
    pub root_evs: RootEvs,
    pub node_count: u32,
    pub board: String,
    pub street: Street,
    pub starting_pot: f64,
    pub effective_stack: f64,
    pub oop_range: String,
    pub ip_range: String,
    pub root_combos: [usize; 2],
    pub locks: Vec<LockSummaryView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionView {
    pub label: String,
    pub text: String,
    pub short_code: String,
    pub amount_to: Option<f64>,
    pub percent_of_pot: Option<f64>,
    pub child: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChanceCardView {
    pub card: String,
    pub child: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TerminalView {
    Fold { folder: u8, pot: f64 },
    Showdown { pot: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeView {
    pub id: u32,
    pub kind: String,
    pub street: Street,
    pub board: Vec<String>,
    pub pot: f64,
    pub stacks: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<ActionView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_cards: Option<Vec<ChanceCardView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboEntry {
    pub index: u32,
    pub cards: String,
    pub weight: f32,
}

/// Blocker impact summary for one live hero combo against villain's current reach range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockerScore {
    pub index: u32,
    pub cards: String,
    /// Fraction of villain's total reaching mass removed by holding this combo (`0..=1`).
    pub blocked_range_pct: f32,
    /// Fraction of villain's top-25% strongest reaching combos removed (`0..=1`).
    pub blocked_value_pct: f32,
    /// Fraction of villain's bottom-25% weakest reaching combos removed (`0..=1`).
    pub blocked_bluff_pct: f32,
    /// Net blocker impact (`blocked_value_pct - blocked_bluff_pct`): positive means this
    /// combo disproportionately blocks villain's strongest hands.
    pub blocker_score: f32,
}

/// One card slot in a 52-card runout hotness matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunoutCardCell {
    pub card: String,
    pub live: bool,
    pub child: Option<u32>,
    /// Zero-sum EV for the queried range (weighted by `combo_ev_weights`) or combo (`None` if dead/NaN).
    pub ev: Option<f32>,
    /// Difference from the mean EV across all live runouts (`ev - mean_ev`).
    pub ev_delta: Option<f32>,
    /// Aggregate action frequencies at `child` when `child` is a decision node.
    pub action_freqs: Option<Vec<f32>>,
}

/// 52-card runout matrix for a chance node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunoutMatrix {
    pub chance_node: u32,
    pub player: u8,
    pub combo_index: Option<u32>,
    pub mean_ev: Option<f32>,
    pub cards: Vec<RunoutCardCell>,
}

/// Result of an instant Max-Exploit Best Response calculation against the solution's
/// strategy profile (with optional temporary per-node strategy overrides).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaxExploitResult {
    pub hero: u8,
    pub payoff_unit: String,
    /// Hero's expected value following the base (solution + override) profile.
    pub base_ev: f32,
    /// Hero's expected value playing the exact pure best response against the profile.
    pub br_ev: f32,
    /// Unilateral gain (`br_ev - base_ev`), in chips / CSTE chips per hand.
    pub exploit_gain: f32,
    /// `exploit_gain` as a percentage of the starting pot.
    pub exploit_gain_pct_of_pot: f32,
    /// Hero's pure best-response strategy at each unlocked hero decision node `(node_id, strategy)`.
    pub strategies: HashMap<u32, Vec<f32>>,
}

/// One step along the path from the tree root to a queried node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreadcrumbStep {
    pub node: u32,
    pub street: Street,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
    pub child: u32,
}

/// One cell in the 13×13 aggregated strategy matrix (row-major `A..2`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridCellStrategy {
    pub row: u8,
    pub col: u8,
    pub label: String,
    pub combo_count: usize,
    pub reach: f32,
    /// Reach-weighted action frequencies at a decision node when viewing the acting
    /// player and `reach > 0`; `None` for zero-reach cells or non-acting views.
    pub action_freqs: Option<Vec<f32>>,
}

/// Full node inspection snapshot: geometry, breadcrumb path, combos, strategy, and
/// 13×13 aggregated cell matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeSnapshot {
    pub node: NodeView,
    pub path: Vec<BreadcrumbStep>,
    pub player: u8,
    pub combos: Vec<ComboEntry>,
    pub strategy: Option<Vec<f32>>,
    pub range_action_freqs: Option<Vec<f32>>,
    pub grid: Vec<GridCellStrategy>,
}

/// Per-combo EV, regret, equity, EQR, category, and blocker analytics at a node.
///
/// Undefined floating-point values (e.g., zero compatible opponent mass) are `None`
/// (serialized as `null`), never `0.0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboAnalysisEntry {
    pub index: u32,
    pub cards: String,
    pub reach: f32,
    pub ev_weight: f32,
    pub ev: Option<f32>,
    pub action_evs: Option<Vec<Option<f32>>>,
    pub ev_regret: Option<f32>,
    pub equity: Option<f32>,
    pub eqr: Option<f32>,
    pub category: HandClassification,
    pub blocker: BlockerScore,
}

/// One cell in the 13×13 aggregated analytics matrix, weighted strictly by
/// `combo_ev_weights` (`reach * compatible_opponent_mass`), never bare reach.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridCellAnalysis {
    pub row: u8,
    pub col: u8,
    pub label: String,
    pub combo_count: usize,
    pub reach: f32,
    pub ev_weight: f32,
    pub ev: Option<f32>,
    pub ev_regret: Option<f32>,
    pub equity: Option<f32>,
    pub eqr: Option<f32>,
}

/// Range-wide summary weighted strictly by `combo_ev_weights`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RangeAnalysisSummary {
    pub total_reach: f32,
    pub total_ev_weight: f32,
    pub ev: Option<f32>,
    pub ev_regret: Option<f32>,
    pub equity: Option<f32>,
    pub eqr: Option<f32>,
}

/// One made-hand or draw bucket in the node's hand-category breakdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryBucketView {
    pub key: String,
    pub label: String,
    pub combo_count: usize,
    pub reach: f32,
    pub range_pct: f32,
    pub ev: Option<f32>,
    pub equity: Option<f32>,
    pub action_freqs: Option<Vec<f32>>,
}

/// Made-hand and draw breakdown for `player` at a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandCategoryBreakdown {
    pub made: Vec<CategoryBucketView>,
    pub draws: Vec<CategoryBucketView>,
}

/// Unified analytics response for `GET /api/v1/solutions/:id/nodes/:node/analysis`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeAnalysisView {
    pub node: u32,
    pub player: u8,
    pub payoff_unit: String,
    pub metric: String,
    pub range_summary: RangeAnalysisSummary,
    pub grid: Vec<GridCellAnalysis>,
    pub hand_categories: HandCategoryBreakdown,
    pub combos: Vec<ComboAnalysisEntry>,
}

// =====================================================================================
// SolutionView
// =====================================================================================

#[derive(Clone, Copy)]
enum Edge {
    Action(u32),
    Chance { outcome: u32, card: Card },
}

/// Authoritative in-memory inspection view over a validated [`Solution`].
///
/// Rebuilds deterministic tree/board tables once on construction and validates that every
/// decision node in the tree has a matching strategy array of exact live-combo width.
pub struct SolutionView {
    sol: Solution,
    game: NlheGame,
    by_node: HashMap<u32, usize>,
    parents: Vec<Option<(u32, Edge)>>,
    bubble_factors: Option<Vec<Vec<f64>>>,
}

impl SolutionView {
    /// Builds a [`SolutionView`], validating `sol` against the deterministically rebuilt
    /// [`NlheGame`] and verifying complete decision-node coverage.
    pub fn new(sol: Solution) -> Result<Self, String> {
        sol.validate_structure()?;
        let game = NlheGame::new(&sol.config)?;
        let tree = game.tree();
        let by_node: HashMap<u32, usize> = sol.nodes.iter().enumerate().map(|(i, n)| (n.node, i)).collect();

        for idx in 0..tree.len() as u32 {
            let NodeKind::Decision { player, actions } = &tree.node(idx).kind else {
                continue;
            };
            let &i = by_node.get(&idx).ok_or_else(|| format!("solution has no strategy for decision node {idx}"))?;
            let ns = &sol.nodes[i];
            let live = game.live_combos(idx, *player).len();
            if ns.combo_count as usize != live {
                return Err(format!(
                    "node {idx}: solution stores {} combos for player {player}, but this \
                     board has {live} live",
                    ns.combo_count
                ));
            }
            if ns.strategy.len() != actions.len() * live {
                return Err(format!(
                    "node {idx}: strategy has {} entries, expected {} actions * {live} combos",
                    ns.strategy.len(),
                    actions.len()
                ));
            }
        }

        let mut parents = vec![None; tree.len()];
        for idx in 0..tree.len() as u32 {
            match &tree.node(idx).kind {
                NodeKind::Decision { actions, .. } => {
                    for (a, act) in actions.iter().enumerate() {
                        parents[act.child as usize] = Some((idx, Edge::Action(a as u32)));
                    }
                }
                NodeKind::Chance { child_for_card, .. } => {
                    let mut k = 0u32;
                    for (c, &child) in child_for_card.iter().enumerate() {
                        if child != NO_CHILD {
                            parents[child as usize] = Some((idx, Edge::Chance { outcome: k, card: c as Card }));
                            k += 1;
                        }
                    }
                }
                NodeKind::Terminal(_) => {}
            }
        }

        let bubble_factors = game
            .icm_base_stacks()
            .map(|base| icm::bubble_factors(base, &sol.config.tournament.as_ref().expect("icm").payouts));

        Ok(SolutionView { sol, game, by_node, parents, bubble_factors })
    }

    pub fn solution(&self) -> &Solution {
        &self.sol
    }

    pub fn game(&self) -> &NlheGame {
        &self.game
    }

    pub fn tree(&self) -> &GameTree {
        self.game.tree()
    }

    pub fn node_count(&self) -> u32 {
        self.sol.node_count
    }

    /// Approximate heap memory footprint of this loaded view in bytes, used to enforce
    /// a memory-bounded LRU cache in `feltprep-api`.
    pub fn estimated_memory_bytes(&self) -> usize {
        let strategy_bytes: usize = self
            .sol
            .nodes
            .iter()
            .map(|n| n.strategy.len() * std::mem::size_of::<f32>() + std::mem::size_of::<NodeStrategy>())
            .sum();
        let tree_bytes = self.game.tree().len() * 128;
        let board_bytes = self.game.num_boards() * 2048;
        let chance_bytes = self.game.chance_map_bytes();
        let index_bytes = self.by_node.len() * 24 + self.parents.len() * std::mem::size_of::<Option<(u32, Edge)>>();
        4096 + strategy_bytes + tree_bytes + board_bytes + chance_bytes + index_bytes
    }

    fn check_node(&self, id: u32) -> Result<(), String> {
        if id as usize >= self.game.tree().len() {
            return Err(format!("node {id} is out of range (tree has {} nodes)", self.game.tree().len()));
        }
        Ok(())
    }

    fn check_player(&self, player: u8) -> Result<(), String> {
        if player > 1 {
            return Err(format!("player must be 0 (OOP) or 1 (IP), got {player}"));
        }
        Ok(())
    }

    fn profile(&self) -> FileProfile<'_> {
        FileProfile { nodes: &self.sol.nodes, by_node: &self.by_node, overrides: None }
    }

    fn path_to(&self, node: u32) -> Vec<(u32, Edge)> {
        let mut path = Vec::new();
        let mut cur = node;
        while let Some((parent, edge)) = self.parents[cur as usize] {
            path.push((parent, edge));
            cur = parent;
        }
        path.reverse();
        path
    }

    /// Returns headline solve metadata, root EVs, tournament bubble factors, and lock summaries.
    pub fn meta(&self) -> SolutionMetaView {
        let m = &self.sol.meta;
        let cfg = &self.sol.config;
        let root = self.game.root();

        let tournament = cfg.tournament.as_ref().map(|t| {
            let bf = self
                .bubble_factors
                .as_ref()
                .expect("an ICM solve has precomputed bubble factors")
                .iter()
                .map(|row| row.iter().map(|&f| f.is_finite().then_some(f)).collect())
                .collect();
            TournamentMetaView {
                stacks: t.stacks.clone(),
                payouts: t.payouts.clone(),
                seats: t.seats,
                bubble_factors: bf,
            }
        });

        let locks = self
            .game
            .locked_nodes()
            .into_iter()
            .zip(&cfg.locks)
            .map(|(node, lock)| LockSummaryView { node, player: lock.player, line: lock.line.clone() })
            .collect();

        SolutionMetaView {
            format_version: self.sol.format_version,
            engine_version: m.engine_version.clone(),
            iterations: m.iterations,
            wall_seconds: m.wall_seconds,
            exploitability_chips: m.exploitability_chips,
            exploitability_pct_of_pot: m.exploitability_pct_of_pot,
            payoff_unit: m.payoff_unit.clone(),
            gain: m.gain,
            tournament,
            root_evs: m.root_evs,
            node_count: self.sol.node_count,
            board: cards::cards_to_string(self.game.tree().board()),
            street: self.game.tree().starting_street(),
            starting_pot: cfg.starting_pot,
            effective_stack: cfg.effective_stack,
            oop_range: cfg.oop_range.clone(),
            ip_range: cfg.ip_range.clone(),
            root_combos: [self.game.live_combos(root, 0).len(), self.game.live_combos(root, 1).len()],
            locks,
        }
    }

    /// Returns full metadata for node `id`.
    pub fn node(&self, id: u32) -> Result<NodeView, String> {
        self.check_node(id)?;
        let tree = self.game.tree();
        let n = tree.node(id);
        let board: Vec<String> = self.game.board_at(id).iter().map(|&c| cards::card_to_string(c)).collect();

        match &n.kind {
            NodeKind::Decision { player, actions } => {
                let list = actions
                    .iter()
                    .map(|a| ActionView {
                        label: action_kind_str(a.label).to_string(),
                        text: action_label_text(a.label),
                        short_code: action_short_code(tree, id, *player, actions, a),
                        amount_to: match a.label {
                            ActionLabel::Bet(x) | ActionLabel::Raise(x) => Some(x),
                            _ => None,
                        },
                        percent_of_pot: action_percent(tree, id, *player, actions, a),
                        child: a.child,
                    })
                    .collect();
                Ok(NodeView {
                    id,
                    kind: "decision".to_string(),
                    street: n.street,
                    board,
                    pot: n.pot,
                    stacks: n.stacks,
                    player: Some(*player),
                    locked: Some(self.game.locked_strategy(id).is_some()),
                    actions: Some(list),
                    valid_cards: None,
                    terminal: None,
                })
            }
            NodeKind::Chance { child_for_card, .. } => {
                let list = (0..NUM_CARDS)
                    .filter(|&c| child_for_card[c] != NO_CHILD)
                    .map(|c| ChanceCardView { card: cards::card_to_string(c as u8), child: child_for_card[c] })
                    .collect();
                Ok(NodeView {
                    id,
                    kind: "chance".to_string(),
                    street: n.street,
                    board,
                    pot: n.pot,
                    stacks: n.stacks,
                    player: None,
                    locked: None,
                    actions: None,
                    valid_cards: Some(list),
                    terminal: None,
                })
            }
            NodeKind::Terminal(t) => Ok(NodeView {
                id,
                kind: "terminal".to_string(),
                street: n.street,
                board,
                pot: n.pot,
                stacks: n.stacks,
                player: None,
                locked: None,
                actions: None,
                valid_cards: None,
                terminal: Some(match *t {
                    Terminal::Fold { folder, pot } => TerminalView::Fold { folder, pot },
                    Terminal::Showdown { pot } => TerminalView::Showdown { pot },
                }),
            }),
        }
    }

    pub fn num_actions(&self, id: u32) -> Result<usize, String> {
        self.check_node(id)?;
        Ok(match &self.game.tree().node(id).kind {
            NodeKind::Decision { actions, .. } => actions.len(),
            _ => 0,
        })
    }

    pub fn combo_count(&self, id: u32, player: u8) -> Result<usize, String> {
        self.check_node(id)?;
        self.check_player(player)?;
        Ok(self.game.live_combos(id, player).len())
    }

    /// Action-major average strategy slice at decision node `id`.
    pub fn strategy(&self, id: u32) -> Result<&[f32], String> {
        self.check_node(id)?;
        let &i =
            self.by_node.get(&id).ok_or_else(|| format!("node {id} is not a decision node; it has no strategy"))?;
        Ok(&self.sol.nodes[i].strategy)
    }

    /// `player`'s reach vector at `id`, optionally folding in conditional chance weights.
    pub fn reach(&self, id: u32, player: u8, with_chance_weight: bool) -> Result<Vec<f32>, String> {
        self.check_node(id)?;
        self.check_player(player)?;
        let mut cur = self.game.root_weights(player).to_vec();
        for (n, edge) in self.path_to(id) {
            match edge {
                Edge::Action(a) => {
                    let NodeKind::Decision { player: mover, .. } = &self.game.tree().node(n).kind else {
                        continue;
                    };
                    if *mover != player {
                        continue;
                    }
                    let Some(&i) = self.by_node.get(&n) else { continue };
                    let strategy = &self.sol.nodes[i].strategy;
                    let width = cur.len();
                    let base = a as usize * width;
                    for (slot, w) in cur.iter_mut().enumerate() {
                        *w *= strategy[base + slot];
                    }
                }
                Edge::Chance { outcome: k, .. } => {
                    let edge = self.game.chance_outcome(n, k as usize);
                    let map = edge.parent_of_child[player as usize];
                    let weight = if with_chance_weight { edge.weight } else { 1.0 };
                    cur = map.iter().map(|&p| cur[p as usize] * weight).collect();
                }
            }
        }
        Ok(cur)
    }

    /// Live combos for `player` at `id` with canonical 1,326-index, card string, and reach weight.
    pub fn combos(&self, id: u32, player: u8) -> Result<Vec<ComboEntry>, String> {
        let weights = self.reach(id, player, false)?;
        Ok(self
            .game
            .live_combos(id, player)
            .iter()
            .zip(self.game.combo_indices(id, player))
            .zip(&weights)
            .map(|((&(a, b), &index), &weight)| ComboEntry {
                index,
                cards: format!("{}{}", cards::card_to_string(a), cards::card_to_string(b)),
                weight,
            })
            .collect())
    }

    /// Per-combo zero-sum EV in chips for `player` at `id`.
    ///
    /// Returns `f32::NAN` (never `0.0`) for any combo facing zero compatible opponent mass.
    pub fn combo_evs(&self, id: u32, player: u8) -> Result<Vec<f32>, String> {
        let opp_reach = self.reach(id, 1 - player, true)?;
        let mut values = vec![0.0f32; self.game.live_combos(id, player).len()];
        br::subtree_values(&self.game, id, player, &self.profile(), &opp_reach, false, &mut values);
        let mass = self.game.compatible_mass(id, player, &opp_reach);
        for (v, m) in values.iter_mut().zip(&mass) {
            *v = if *m > 0.0 { *v / *m } else { f32::NAN };
        }
        Ok(values)
    }

    /// Per-action, per-combo zero-sum EVs at decision node `id` for the acting player,
    /// laid out action-major (`out[a * combo_count + i]`).
    ///
    /// Returns `f32::NAN` for combos with zero compatible opponent mass.
    pub fn combo_action_evs(&self, id: u32) -> Result<Vec<f32>, String> {
        self.check_node(id)?;
        let NodeKind::Decision { player, actions } = &self.game.tree().node(id).kind else {
            return Err(format!("node {id} is not a decision node; it has no action EVs"));
        };
        let player = *player;
        let opp_reach = self.reach(id, 1 - player, true)?;
        let mass = self.game.compatible_mass(id, player, &opp_reach);
        let n_combos = self.game.live_combos(id, player).len();
        let mut out = vec![0.0f32; actions.len() * n_combos];
        let profile = self.profile();

        for (a, act) in actions.iter().enumerate() {
            let slice = &mut out[a * n_combos..(a + 1) * n_combos];
            br::subtree_values(&self.game, act.child, player, &profile, &opp_reach, false, slice);
            for (v, m) in slice.iter_mut().zip(&mass) {
                *v = if *m > 0.0 { *v / *m } else { f32::NAN };
            }
        }
        Ok(out)
    }

    /// Aggregation weights (`reach[i] * compatible_opponent_mass[i]`) for averaging
    /// per-combo EVs, regrets, or equities across hand classes or ranges.
    pub fn combo_ev_weights(&self, id: u32, player: u8) -> Result<Vec<f32>, String> {
        let opp_reach = self.reach(id, 1 - player, true)?;
        let mass = self.game.compatible_mass(id, player, &opp_reach);
        let reach = self.reach(id, player, false)?;
        Ok(reach.iter().zip(&mass).map(|(r, m)| r * m).collect())
    }

    /// Exact card-removal showdown equity in `[0.0, 1.0]` for each live combo of `player`
    /// at `id` against the opponent's reaching range. Combos with zero compatible opponent
    /// mass return `f32::NAN`.
    pub fn combo_equity(&self, id: u32, player: u8) -> Result<Vec<f32>, String> {
        let opp_reach = self.reach(id, 1 - player, true)?;
        Ok(self.game.showdown_equity(id, player, &opp_reach))
    }

    /// Equity realization (`EQR = pot_ev / (equity * pot)`) for each live combo of `player`
    /// at `id`, where `pot_ev = ev_zero_sum + starting_pot/2 + (effective_stack - stack[player])`
    /// is the combo's expected share of the current pot at `id`.
    ///
    /// Returns `f32::NAN` when EV or equity is `NaN`, equity is 0, pot is 0, or the spot
    /// is scored in tournament CSTE (where chip pot-ratio EQR is not well-defined).
    pub fn combo_eqr(&self, id: u32, player: u8) -> Result<Vec<f32>, String> {
        self.check_node(id)?;
        self.check_player(player)?;
        if self.sol.config.tournament.is_some() {
            return Ok(vec![f32::NAN; self.game.live_combos(id, player).len()]);
        }
        let evs = self.combo_evs(id, player)?;
        let equities = self.combo_equity(id, player)?;
        let node = self.game.tree().node(id);
        let pot = node.pot as f32;
        let cfg = &self.sol.config;
        let stake_in = (cfg.starting_pot * 0.5 + (cfg.effective_stack - node.stacks[player as usize])) as f32;

        Ok(evs
            .into_iter()
            .zip(equities)
            .map(|(ev, eq)| {
                if !ev.is_finite() || !eq.is_finite() || eq <= 1e-6 || pot <= 0.0 {
                    f32::NAN
                } else {
                    (ev + stake_in) / (eq * pot)
                }
            })
            .collect())
    }

    /// Classifies every live combo of `player` at `id` into made-hand and draw categories.
    pub fn node_hand_categories(&self, id: u32, player: u8) -> Result<Vec<HandClassification>, String> {
        self.check_node(id)?;
        self.check_player(player)?;
        let board = self.game.board_at(id);
        Ok(self.game.live_combos(id, player).iter().map(|&hand| classify_hand(hand, board)).collect())
    }

    /// Computes blocker impact scores for every live combo of `player` at `id` against
    /// the opponent's reaching range.
    ///
    /// Ranks villain's live combos by their showdown equity against `player`'s reaching
    /// range, identifies villain's top-25% (value) and bottom-25% (bluff/weak) reach mass,
    /// and measures how much of each bucket every hero combo removes via card removal.
    pub fn blocker_scores(&self, id: u32, player: u8) -> Result<Vec<BlockerScore>, String> {
        self.check_node(id)?;
        self.check_player(player)?;
        let opp = 1 - player;
        let hero_hands = self.game.live_combos(id, player);
        let hero_indices = self.game.combo_indices(id, player);
        let opp_hands = self.game.live_combos(id, opp);
        let opp_reach = self.reach(id, opp, false)?;
        let opp_equities = self.combo_equity(id, opp)?;

        let total_opp_mass: f64 = opp_reach.iter().map(|&w| w as f64).sum();
        if total_opp_mass <= 0.0 {
            return Ok(hero_hands
                .iter()
                .zip(hero_indices)
                .map(|(&(a, b), &index)| BlockerScore {
                    index,
                    cards: format!("{}{}", cards::card_to_string(a), cards::card_to_string(b)),
                    blocked_range_pct: 0.0,
                    blocked_value_pct: 0.0,
                    blocked_bluff_pct: 0.0,
                    blocker_score: 0.0,
                })
                .collect());
        }

        // Order villain combos with positive reach by descending equity to split top/bottom
        // quartiles by reach mass.
        let mut order: Vec<usize> =
            (0..opp_hands.len()).filter(|&j| opp_reach[j] > 0.0 && opp_equities[j].is_finite()).collect();
        order.sort_by(|&a, &b| opp_equities[b].total_cmp(&opp_equities[a]));

        let mut value_weights = vec![0.0f32; opp_hands.len()];
        let mut bluff_weights = vec![0.0f32; opp_hands.len()];
        let quartile = total_opp_mass * 0.25;

        let mut acc = 0.0f64;
        for &j in &order {
            if acc >= quartile {
                break;
            }
            let take = (opp_reach[j] as f64).min(quartile - acc);
            value_weights[j] = take as f32;
            acc += take;
        }
        let total_value_mass = acc;

        let mut acc_b = 0.0f64;
        for &j in order.iter().rev() {
            if acc_b >= quartile {
                break;
            }
            let take = (opp_reach[j] as f64).min(quartile - acc_b);
            bluff_weights[j] = take as f32;
            acc_b += take;
        }
        let total_bluff_mass = acc_b;

        let compat_all = self.game.compatible_mass(id, player, &opp_reach);
        let compat_val = self.game.compatible_mass(id, player, &value_weights);
        let compat_blf = self.game.compatible_mass(id, player, &bluff_weights);

        Ok(hero_hands
            .iter()
            .zip(hero_indices)
            .enumerate()
            .map(|(i, (&(a, b), &index))| {
                let blocked_range_pct = (1.0 - (compat_all[i] as f64 / total_opp_mass)).clamp(0.0, 1.0) as f32;
                let blocked_value_pct = if total_value_mass > 0.0 {
                    (1.0 - (compat_val[i] as f64 / total_value_mass)).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let blocked_bluff_pct = if total_bluff_mass > 0.0 {
                    (1.0 - (compat_blf[i] as f64 / total_bluff_mass)).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                BlockerScore {
                    index,
                    cards: format!("{}{}", cards::card_to_string(a), cards::card_to_string(b)),
                    blocked_range_pct,
                    blocked_value_pct,
                    blocked_bluff_pct,
                    blocker_score: blocked_value_pct - blocked_bluff_pct,
                }
            })
            .collect())
    }

    /// Path of action and chance transitions from the tree root to `id`.
    pub fn node_path(&self, id: u32) -> Result<Vec<BreadcrumbStep>, String> {
        self.check_node(id)?;
        let tree = self.game.tree();
        let mut steps = Vec::new();
        for (parent, edge) in self.path_to(id) {
            let n = tree.node(parent);
            match edge {
                Edge::Action(a) => {
                    if let NodeKind::Decision { player, actions } = &n.kind {
                        let act = &actions[a as usize];
                        steps.push(BreadcrumbStep {
                            node: parent,
                            street: n.street,
                            kind: "action".to_string(),
                            player: Some(*player),
                            action: Some(ActionView {
                                label: action_kind_str(act.label).to_string(),
                                text: action_label_text(act.label),
                                short_code: action_short_code(tree, parent, *player, actions, act),
                                amount_to: match act.label {
                                    ActionLabel::Bet(x) | ActionLabel::Raise(x) => Some(x),
                                    _ => None,
                                },
                                percent_of_pot: action_percent(tree, parent, *player, actions, act),
                                child: act.child,
                            }),
                            card: None,
                            child: act.child,
                        });
                    }
                }
                Edge::Chance { card, .. } => {
                    if let NodeKind::Chance { child_for_card, .. } = &n.kind {
                        let child = child_for_card[card as usize];
                        steps.push(BreadcrumbStep {
                            node: parent,
                            street: n.street,
                            kind: "chance".to_string(),
                            player: None,
                            action: None,
                            card: Some(cards::card_to_string(card)),
                            child,
                        });
                    }
                }
            }
        }
        Ok(steps)
    }

    fn default_player_for(&self, id: u32, player: Option<u8>) -> Result<u8, String> {
        self.check_node(id)?;
        let p = match player {
            Some(p) => {
                self.check_player(p)?;
                p
            }
            None => match &self.game.tree().node(id).kind {
                NodeKind::Decision { player, .. } => *player,
                _ => 0,
            },
        };
        Ok(p)
    }

    /// Full node inspection snapshot: geometry, breadcrumb path, live combos + reach,
    /// strategy (when viewing the acting player at a decision node), range aggregate
    /// action frequencies, and the 13×13 reach-weighted strategy matrix.
    pub fn node_snapshot(&self, id: u32, player: Option<u8>) -> Result<NodeSnapshot, String> {
        let p = self.default_player_for(id, player)?;
        let node = self.node(id)?;
        let path = self.node_path(id)?;
        let reach = self.reach(id, p, false)?;
        let live = self.game.live_combos(id, p);
        let indices = self.game.combo_indices(id, p);
        let combos: Vec<ComboEntry> = live
            .iter()
            .zip(indices)
            .zip(&reach)
            .map(|((&(a, b), &index), &weight)| ComboEntry {
                index,
                cards: format!("{}{}", cards::card_to_string(a), cards::card_to_string(b)),
                weight,
            })
            .collect();

        let (acting_player, num_actions) = match &self.game.tree().node(id).kind {
            NodeKind::Decision { player: mover, actions } => (Some(*mover), actions.len()),
            _ => (None, 0),
        };

        let strategy_slice = if acting_player == Some(p) { Some(self.strategy(id)?) } else { None };
        let range_action_freqs = match acting_player {
            Some(mover) => {
                let strat = self.strategy(id)?;
                let mover_reach = if mover == p { reach.clone() } else { self.reach(id, mover, false)? };
                let n_combos = mover_reach.len();
                let total: f64 = mover_reach.iter().map(|&r| r as f64).sum();
                if total > 0.0 {
                    Some(
                        (0..num_actions)
                            .map(|a| {
                                let sum: f64 =
                                    (0..n_combos).map(|i| mover_reach[i] as f64 * strat[a * n_combos + i] as f64).sum();
                                (sum / total) as f32
                            })
                            .collect(),
                    )
                } else {
                    Some(vec![0.0; num_actions])
                }
            }
            None => None,
        };

        let mut cell_slots: Vec<Vec<usize>> = vec![Vec::new(); 169];
        for (slot, &(a, b)) in live.iter().enumerate() {
            cell_slots[grid_cell_index(a, b)].push(slot);
        }

        let n_combos = live.len();
        let mut grid = Vec::with_capacity(169);
        for row in 0..13u8 {
            for col in 0..13u8 {
                let slots = &cell_slots[row as usize * 13 + col as usize];
                let cell_reach: f64 = slots.iter().map(|&s| reach[s] as f64).sum();
                let action_freqs = match strategy_slice {
                    Some(strat) if cell_reach > 0.0 => Some(
                        (0..num_actions)
                            .map(|a| {
                                let sum: f64 =
                                    slots.iter().map(|&s| reach[s] as f64 * strat[a * n_combos + s] as f64).sum();
                                (sum / cell_reach) as f32
                            })
                            .collect(),
                    ),
                    _ => None,
                };
                grid.push(GridCellStrategy {
                    row,
                    col,
                    label: grid_cell_label(row, col),
                    combo_count: slots.len(),
                    reach: cell_reach as f32,
                    action_freqs,
                });
            }
        }

        Ok(NodeSnapshot {
            node,
            path,
            player: p,
            combos,
            strategy: strategy_slice.map(|s| s.to_vec()),
            range_action_freqs,
            grid,
        })
    }

    /// Unified per-combo and 13×13 aggregated node analytics (EVs, per-action EVs, EV
    /// regret, showdown equity, EQR, hand-category summary, and blocker impact scores).
    ///
    /// All cell, category, and range EV / regret / equity / EQR averages are weighted
    /// strictly by `combo_ev_weights` (`reach * compatible_opponent_mass`), never bare
    /// reach. Undefined values (zero compatible opponent mass) serialize as `None` (`null`).
    pub fn node_analysis(&self, id: u32, player: Option<u8>) -> Result<NodeAnalysisView, String> {
        let p = self.default_player_for(id, player)?;
        let opp = 1 - p;
        let live = self.game.live_combos(id, p);
        let indices = self.game.combo_indices(id, p);
        let n_combos = live.len();

        let hero_reach = self.reach(id, p, false)?;
        let opp_reach_chance = self.reach(id, opp, true)?;
        let compat_mass = self.game.compatible_mass(id, p, &opp_reach_chance);
        let ev_weights: Vec<f32> = hero_reach.iter().zip(&compat_mass).map(|(r, m)| r * m).collect();

        let profile = self.profile();
        let (is_acting, num_actions, strat_opt) = match &self.game.tree().node(id).kind {
            NodeKind::Decision { player: mover, actions } if *mover == p => {
                (true, actions.len(), Some(self.strategy(id)?))
            }
            _ => (false, 0, None),
        };

        let (combo_evs, action_evs_flat, ev_regrets) = if is_acting {
            let NodeKind::Decision { actions, .. } = &self.game.tree().node(id).kind else { unreachable!() };
            let strat = strat_opt.expect("acting decision node has strategy");
            let mut raw_actions = vec![0.0f32; num_actions * n_combos];
            for (a, act) in actions.iter().enumerate() {
                let slice = &mut raw_actions[a * n_combos..(a + 1) * n_combos];
                br::subtree_values(&self.game, act.child, p, &profile, &opp_reach_chance, false, slice);
            }
            let mut raw_ev = vec![0.0f32; n_combos];
            for a in 0..num_actions {
                let base = a * n_combos;
                for i in 0..n_combos {
                    raw_ev[i] += strat[base + i] * raw_actions[base + i];
                }
            }
            let mut action_evs = raw_actions;
            for a in 0..num_actions {
                let slice = &mut action_evs[a * n_combos..(a + 1) * n_combos];
                for (v, &m) in slice.iter_mut().zip(&compat_mass) {
                    *v = if m > 0.0 { *v / m } else { f32::NAN };
                }
            }
            let mut evs = vec![f32::NAN; n_combos];
            let mut regrets = vec![f32::NAN; n_combos];
            for i in 0..n_combos {
                if compat_mass[i] > 0.0 {
                    let ev = raw_ev[i] / compat_mass[i];
                    evs[i] = ev;
                    let mut best = f32::NEG_INFINITY;
                    for a in 0..num_actions {
                        let aev = action_evs[a * n_combos + i];
                        if aev.is_finite() && aev > best {
                            best = aev;
                        }
                    }
                    if best.is_finite() && ev.is_finite() {
                        regrets[i] = (best - ev).max(0.0);
                    }
                }
            }
            (evs, Some(action_evs), Some(regrets))
        } else {
            let mut raw_ev = vec![0.0f32; n_combos];
            br::subtree_values(&self.game, id, p, &profile, &opp_reach_chance, false, &mut raw_ev);
            for (v, &m) in raw_ev.iter_mut().zip(&compat_mass) {
                *v = if m > 0.0 { *v / m } else { f32::NAN };
            }
            (raw_ev, None, None)
        };

        let equities = self.game.showdown_equity(id, p, &opp_reach_chance);
        let eqrs: Vec<f32> = if self.sol.config.tournament.is_some() {
            vec![f32::NAN; n_combos]
        } else {
            let node = self.game.tree().node(id);
            let pot = node.pot as f32;
            let cfg = &self.sol.config;
            let stake_in = (cfg.starting_pot * 0.5 + (cfg.effective_stack - node.stacks[p as usize])) as f32;
            combo_evs
                .iter()
                .zip(&equities)
                .map(|(&ev, &eq)| {
                    if !ev.is_finite() || !eq.is_finite() || eq <= 1e-6 || pot <= 0.0 {
                        f32::NAN
                    } else {
                        (ev + stake_in) / (eq * pot)
                    }
                })
                .collect()
        };

        let categories = self.node_hand_categories(id, p)?;
        let blockers = self.blocker_scores(id, p)?;

        let weighted_avg = |slots: &[usize], vals: &[f32]| -> Option<f32> {
            let mut num = 0.0f64;
            let mut den = 0.0f64;
            for &s in slots {
                let v = vals[s];
                let w = ev_weights[s];
                if v.is_finite() && w > 0.0 {
                    num += v as f64 * w as f64;
                    den += w as f64;
                }
            }
            (den > 0.0).then_some((num / den) as f32)
        };

        let all_slots: Vec<usize> = (0..n_combos).collect();
        let total_reach: f64 = hero_reach.iter().map(|&r| r as f64).sum();
        let total_ev_weight: f64 = ev_weights.iter().map(|&w| w as f64).sum();
        let range_summary = RangeAnalysisSummary {
            total_reach: total_reach as f32,
            total_ev_weight: total_ev_weight as f32,
            ev: weighted_avg(&all_slots, &combo_evs),
            ev_regret: ev_regrets.as_deref().and_then(|r| weighted_avg(&all_slots, r)),
            equity: weighted_avg(&all_slots, &equities),
            eqr: weighted_avg(&all_slots, &eqrs),
        };

        let mut cell_slots: Vec<Vec<usize>> = vec![Vec::new(); 169];
        for (slot, &(a, b)) in live.iter().enumerate() {
            cell_slots[grid_cell_index(a, b)].push(slot);
        }
        let mut grid = Vec::with_capacity(169);
        for row in 0..13u8 {
            for col in 0..13u8 {
                let slots = &cell_slots[row as usize * 13 + col as usize];
                let reach: f64 = slots.iter().map(|&s| hero_reach[s] as f64).sum();
                let ev_weight: f64 = slots.iter().map(|&s| ev_weights[s] as f64).sum();
                grid.push(GridCellAnalysis {
                    row,
                    col,
                    label: grid_cell_label(row, col),
                    combo_count: slots.len(),
                    reach: reach as f32,
                    ev_weight: ev_weight as f32,
                    ev: weighted_avg(slots, &combo_evs),
                    ev_regret: ev_regrets.as_deref().and_then(|r| weighted_avg(slots, r)),
                    equity: weighted_avg(slots, &equities),
                    eqr: weighted_avg(slots, &eqrs),
                });
            }
        }

        let build_bucket = |key: &str, label: &str, slots: &[usize]| -> CategoryBucketView {
            let reach: f64 = slots.iter().map(|&s| hero_reach[s] as f64).sum();
            let range_pct = if total_reach > 0.0 { (reach / total_reach) as f32 } else { 0.0 };
            let action_freqs = match strat_opt {
                Some(strat) if reach > 0.0 => Some(
                    (0..num_actions)
                        .map(|a| {
                            let sum: f64 =
                                slots.iter().map(|&s| hero_reach[s] as f64 * strat[a * n_combos + s] as f64).sum();
                            (sum / reach) as f32
                        })
                        .collect(),
                ),
                _ => None,
            };
            CategoryBucketView {
                key: key.to_string(),
                label: label.to_string(),
                combo_count: slots.len(),
                reach: reach as f32,
                range_pct,
                ev: weighted_avg(slots, &combo_evs),
                equity: weighted_avg(slots, &equities),
                action_freqs,
            }
        };

        let mut made = Vec::new();
        for cat in MadeHandCategory::ALL {
            let slots: Vec<usize> = (0..n_combos).filter(|&i| categories[i].made == cat).collect();
            if !slots.is_empty() {
                made.push(build_bucket(cat.key(), cat.label(), &slots));
            }
        }
        let mut draws = Vec::new();
        type DrawDef = (&'static str, &'static str, fn(&DrawFlags) -> bool);
        let draw_defs: [DrawDef; 5] = [
            ("combo_draw", "Combo Draw", |d| d.combo_draw),
            ("flush_draw", "Flush Draw", |d| d.flush_draw),
            ("oesd", "OESD", |d| d.oesd),
            ("gutshot", "Gutshot", |d| d.gutshot),
            ("backdoor_flush_draw", "Backdoor Flush Draw", |d| d.backdoor_flush_draw),
        ];
        for (key, label, pred) in draw_defs {
            let slots: Vec<usize> = (0..n_combos).filter(|&i| pred(&categories[i].draws)).collect();
            if !slots.is_empty() {
                draws.push(build_bucket(key, label, &slots));
            }
        }

        let combos = (0..n_combos)
            .map(|i| {
                let (a, b) = live[i];
                let action_evs = action_evs_flat
                    .as_deref()
                    .map(|flat| (0..num_actions).map(|a_idx| finite(flat[a_idx * n_combos + i])).collect());
                ComboAnalysisEntry {
                    index: indices[i],
                    cards: format!("{}{}", cards::card_to_string(a), cards::card_to_string(b)),
                    reach: hero_reach[i],
                    ev_weight: ev_weights[i],
                    ev: finite(combo_evs[i]),
                    action_evs,
                    ev_regret: ev_regrets.as_deref().and_then(|r| finite(r[i])),
                    equity: finite(equities[i]),
                    eqr: finite(eqrs[i]),
                    category: categories[i],
                    blocker: blockers[i].clone(),
                }
            })
            .collect();

        let metric = if self.sol.config.tournament.is_some() { "nashconv" } else { "exploitability" };
        Ok(NodeAnalysisView {
            node: id,
            player: p,
            payoff_unit: self.sol.meta.payoff_unit.clone(),
            metric: metric.to_string(),
            range_summary,
            grid,
            hand_categories: HandCategoryBreakdown { made, draws },
            combos,
        })
    }

    /// Computes a 52-card runout hotness matrix for chance node `chance_node`.
    ///
    /// When `combo_index` is `None`, each runout's EV is `player`'s range EV weighted
    /// strictly by [`SolutionView::combo_ev_weights`] (never bare reach). When
    /// `combo_index` is `Some(idx)`, each runout reports that exact combo's EV (marking
    /// cards that conflict with `idx` as dead).
    pub fn runout_matrix(
        &self,
        chance_node: u32,
        player: u8,
        combo_index: Option<u32>,
    ) -> Result<RunoutMatrix, String> {
        self.check_node(chance_node)?;
        self.check_player(player)?;
        if let Some(idx) = combo_index {
            if idx as usize >= NUM_COMBOS {
                return Err(format!("combo_index {idx} is out of range (expected 0..{NUM_COMBOS})"));
            }
        }
        let NodeKind::Chance { child_for_card, .. } = &self.game.tree().node(chance_node).kind else {
            return Err(format!("node {chance_node} is not a chance node"));
        };

        let opp = 1 - player;
        let parent_hero_reach = self.reach(chance_node, player, false)?;
        let parent_opp_reach_chance = self.reach(chance_node, opp, true)?;
        let parent_opp_reach_raw = self.reach(chance_node, opp, false)?;
        let profile = self.profile();

        let combo_cards = combo_index.map(|idx| range::combo_cards(idx as usize));
        let mut cells = Vec::with_capacity(NUM_CARDS);
        let mut ev_sum = 0.0f64;
        let mut ev_count = 0usize;
        let mut outcome_idx = 0usize;

        for c in 0..NUM_CARDS as u8 {
            let child = child_for_card[c as usize];
            let card_str = cards::card_to_string(c);
            if child == NO_CHILD {
                cells.push(RunoutCardCell {
                    card: card_str,
                    live: false,
                    child: None,
                    ev: None,
                    ev_delta: None,
                    action_freqs: None,
                });
                continue;
            }
            let edge = self.game.chance_outcome(chance_node, outcome_idx);
            outcome_idx += 1;

            let blocks_combo = combo_cards.is_some_and(|(a, b)| a == c || b == c);
            if blocks_combo {
                cells.push(RunoutCardCell {
                    card: card_str,
                    live: false,
                    child: None,
                    ev: None,
                    ev_delta: None,
                    action_freqs: None,
                });
                continue;
            }

            let child_opp_reach: Vec<f32> = edge.parent_of_child[opp as usize]
                .iter()
                .map(|&p| parent_opp_reach_chance[p as usize] * edge.weight)
                .collect();
            let child_hero_reach: Vec<f32> =
                edge.parent_of_child[player as usize].iter().map(|&p| parent_hero_reach[p as usize]).collect();

            let n_hero = self.game.live_combos(child, player).len();
            let mut evs = vec![0.0f32; n_hero];
            br::subtree_values(&self.game, child, player, &profile, &child_opp_reach, false, &mut evs);
            let mass = self.game.compatible_mass(child, player, &child_opp_reach);
            for (v, &m) in evs.iter_mut().zip(&mass) {
                *v = if m > 0.0 { *v / m } else { f32::NAN };
            }

            let ev = match combo_index {
                Some(want_idx) => {
                    self.game.combo_indices(child, player).iter().position(|&idx| idx == want_idx).and_then(|slot| {
                        let v = evs[slot];
                        v.is_finite().then_some(v)
                    })
                }
                None => {
                    let mut num = 0.0f64;
                    let mut den = 0.0f64;
                    for ((&v, &r), &m) in evs.iter().zip(&child_hero_reach).zip(&mass) {
                        let w = r * m;
                        if v.is_finite() && w > 0.0 {
                            num += v as f64 * w as f64;
                            den += w as f64;
                        }
                    }
                    (den > 0.0).then_some((num / den) as f32)
                }
            };

            if let Some(v) = ev {
                ev_sum += v as f64;
                ev_count += 1;
            }

            let action_freqs = match &self.game.tree().node(child).kind {
                NodeKind::Decision { player: mover, actions } => {
                    let strat = self.strategy(child)?;
                    let n_combos = self.game.live_combos(child, *mover).len();
                    let n_act = actions.len();
                    match combo_index {
                        Some(want_idx) if *mover == player => self
                            .game
                            .combo_indices(child, *mover)
                            .iter()
                            .position(|&idx| idx == want_idx)
                            .map(|slot| (0..n_act).map(|a| strat[a * n_combos + slot]).collect()),
                        _ => {
                            let mover_reach: Vec<f32> = if *mover == player {
                                child_hero_reach
                            } else {
                                edge.parent_of_child[*mover as usize]
                                    .iter()
                                    .map(|&p| parent_opp_reach_raw[p as usize])
                                    .collect()
                            };
                            let total: f64 = mover_reach.iter().map(|&r| r as f64).sum();
                            if total > 0.0 {
                                Some(
                                    (0..n_act)
                                        .map(|a| {
                                            let s: f64 = (0..n_combos)
                                                .map(|i| mover_reach[i] as f64 * strat[a * n_combos + i] as f64)
                                                .sum();
                                            (s / total) as f32
                                        })
                                        .collect(),
                                )
                            } else {
                                Some(vec![1.0 / n_act as f32; n_act])
                            }
                        }
                    }
                }
                _ => None,
            };

            cells.push(RunoutCardCell {
                card: card_str,
                live: true,
                child: Some(child),
                ev,
                ev_delta: None,
                action_freqs,
            });
        }

        let mean_ev = (ev_count > 0).then_some((ev_sum / ev_count as f64) as f32);
        if let Some(mean) = mean_ev {
            for cell in &mut cells {
                if let Some(v) = cell.ev {
                    cell.ev_delta = Some(v - mean);
                }
            }
        }

        Ok(RunoutMatrix { chance_node, player, combo_index, mean_ev, cards: cells })
    }

    /// Computes an instant Max-Exploit Best Response for `hero` against this solution's
    /// strategy profile overlaid with `overrides` (`node_id -> action-major strategy`),
    /// without re-solving CFR.
    ///
    /// Validates every override's node ID, length (`num_actions * live_combos`), and
    /// probability distribution before walking the tree.
    pub fn max_exploit(&self, hero: u8, overrides: &[(u32, Vec<f32>)]) -> Result<MaxExploitResult, String> {
        self.check_player(hero)?;
        let tree = self.game.tree();
        let mut override_map: HashMap<u32, &[f32]> = HashMap::with_capacity(overrides.len());

        for (node, strat) in overrides {
            self.check_node(*node)?;
            let NodeKind::Decision { player, actions } = &tree.node(*node).kind else {
                return Err(format!("override node {node} is not a decision node"));
            };
            let n_combos = self.game.live_combos(*node, *player).len();
            let expected = actions.len() * n_combos;
            if strat.len() != expected {
                return Err(format!(
                    "override node {node}: strategy length {} does not match {} actions * {n_combos} combos ({expected})",
                    strat.len(),
                    actions.len()
                ));
            }
            for i in 0..n_combos {
                let mut sum = 0.0f32;
                for a in 0..actions.len() {
                    let p = strat[a * n_combos + i];
                    if !p.is_finite() || p < -1e-4 {
                        return Err(format!("override node {node}: invalid probability {p} at action {a}, combo {i}"));
                    }
                    sum += p;
                }
                if (sum - 1.0).abs() > 1e-2 {
                    return Err(format!("override node {node}: combo {i} probabilities sum to {sum}, expected 1.0"));
                }
            }
            override_map.insert(*node, strat.as_slice());
        }

        let profile = FileProfile { nodes: &self.sol.nodes, by_node: &self.by_node, overrides: Some(&override_map) };
        let base_ev = br::expected_value(&self.game, hero, &profile);
        let (br_ev, policy_vec) = br::best_response_policy(&self.game, hero, &profile);
        let exploit_gain = br_ev - base_ev;
        let exploit_gain_pct_of_pot = 100.0 * exploit_gain / self.game.root_pot();

        Ok(MaxExploitResult {
            hero,
            payoff_unit: self.sol.meta.payoff_unit.clone(),
            base_ev,
            br_ev,
            exploit_gain,
            exploit_gain_pct_of_pot,
            strategies: policy_vec.into_iter().collect(),
        })
    }
}

struct FileProfile<'a> {
    nodes: &'a [NodeStrategy],
    by_node: &'a HashMap<u32, usize>,
    overrides: Option<&'a HashMap<u32, &'a [f32]>>,
}

impl StrategyProfile for FileProfile<'_> {
    fn strategy_into(&self, node: u32, out: &mut [f32]) {
        if let Some(ov) = self.overrides.and_then(|m| m.get(&node)) {
            out.copy_from_slice(ov);
            return;
        }
        match self.by_node.get(&node) {
            Some(&i) => out.copy_from_slice(&self.nodes[i].strategy),
            None => out.fill(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfr::{DcfrParams, Solver};
    use crate::config::Sizings;

    fn river_cfg() -> SolveConfig {
        let mut cfg = SolveConfig {
            board: "Ks 7d 2c 8h 3d".to_string(),
            oop_range: "KK,A4s,A5s".to_string(),
            ip_range: "TT,JJ".to_string(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[100.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[100.0], false);
        cfg
    }

    fn turn_cfg() -> SolveConfig {
        let mut cfg = SolveConfig {
            board: "Qs Jh 2h 8c".to_string(),
            oop_range: "AA,KK,QQ,AKs,Ah5h,Ac5c".to_string(),
            ip_range: "JJ,TT,AQo,KhTh".to_string(),
            effective_stack: 20.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.turn.bet = Sizings::new(&[75.0], false);
        cfg.sizings.ip.turn.bet = Sizings::new(&[75.0], false);
        cfg.sizings.oop.river.bet = Sizings::new(&[75.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[75.0], false);
        cfg
    }

    #[test]
    fn tree_stats_matches_actual_f32_and_i16_solver_bytes() {
        let cfg = turn_cfg();
        let stats = tree_stats(&cfg).expect("tree_stats");
        let g_f32 = NlheGame::new(&cfg).unwrap();
        let s_f32 = Solver::new_with_storage(g_f32, crate::cfr::StorageMode::F32);
        let g_i16 = NlheGame::new(&cfg).unwrap();
        let s_i16 = Solver::new_with_storage(g_i16, crate::cfr::StorageMode::I16);

        assert_eq!(stats.f32_storage_bytes, s_f32.storage_bytes());
        assert_eq!(stats.i16_storage_bytes, s_i16.storage_bytes());
        assert_eq!(stats.chance_map_bytes, s_f32.game().chance_map_bytes());
        assert!(stats.i16_storage_bytes < stats.f32_storage_bytes);
    }

    #[test]
    fn ev_aggregation_uses_combo_ev_weights_with_asymmetric_compatible_mass() {
        // Construct a river spot where one 13x13 cell (A5s) has two live combos (`Ac5c` and
        // `As5s`) with DIFFERENT compatible opponent masses: IP holds ONLY `AcKd` + `AdKc`,
        // so `Ac5c` blocks `AcKd` (compatible mass = 1) while `As5s` blocks neither
        // (compatible mass = 2).
        let mut cfg = SolveConfig {
            board: "2h 7d 9c Jd 3s".to_string(),
            oop_range: "Ac5c,As5s".to_string(),
            ip_range: "AcKd,AdKc".to_string(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[50.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[50.0], false);

        let game = NlheGame::new(&cfg).unwrap();
        let mut solver = Solver::new(game);
        solver.run(200, &DcfrParams::default(), 0, |_, _, _| {});
        let view = SolutionView::new(Solution::from_solver(&solver, 0.0)).unwrap();

        let root = view.tree().root();
        let evs = view.combo_evs(root, 0).unwrap();
        let weights = view.combo_ev_weights(root, 0).unwrap();
        let combos = view.combos(root, 0).unwrap();
        assert_eq!(combos.len(), 2);
        // Bare reach is identical (1.0, 1.0), but compatible opponent mass differs (1.0 vs 2.0)!
        assert!((combos[0].weight - combos[1].weight).abs() < 1e-6);
        assert!((weights[0] - weights[1]).abs() > 0.5, "weights must differ due to card removal: {weights:?}");

        let weighted_ev: f32 = evs.iter().zip(&weights).map(|(e, w)| e * w).sum::<f32>() / weights.iter().sum::<f32>();
        let root_ev0 = view.meta().root_evs.zero_sum[0];
        assert!(
            (weighted_ev - root_ev0).abs() < 1e-5,
            "combo_ev_weights average ({weighted_ev}) must equal root EV ({root_ev0})"
        );
    }

    #[test]
    fn zero_compatible_opponent_mass_yields_nan_never_zero() {
        // OOP has AcAd; IP has ONLY AcKd -> AcAd shares Ac with IP's sole combo -> 0 mass!
        let cfg = SolveConfig {
            board: "2h 7d 9c Jd 3s".to_string(),
            oop_range: "AcAd,AsAh".to_string(),
            ip_range: "AcKd".to_string(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        let game = NlheGame::new(&cfg).unwrap();
        let mut solver = Solver::new(game);
        solver.run(10, &DcfrParams::default(), 0, |_, _, _| {});
        let view = SolutionView::new(Solution::from_solver(&solver, 0.0)).unwrap();
        let root = view.tree().root();

        let combos = view.combos(root, 0).unwrap();
        let evs = view.combo_evs(root, 0).unwrap();
        let eqs = view.combo_equity(root, 0).unwrap();
        let eqrs = view.combo_eqr(root, 0).unwrap();

        let acad_slot = combos.iter().position(|c| c.cards == "AcAd" || c.cards == "AdAc").unwrap();
        assert!(evs[acad_slot].is_nan(), "zero compatible mass EV must be NaN, got {}", evs[acad_slot]);
        assert!(eqs[acad_slot].is_nan(), "zero compatible mass equity must be NaN");
        assert!(eqrs[acad_slot].is_nan(), "zero compatible mass EQR must be NaN");

        let other_slot = 1 - acad_slot;
        assert!(evs[other_slot].is_finite());
        assert!((eqs[other_slot] - 1.0).abs() < 1e-5, "AA vs AK on brick river has 100% equity");
        assert!((eqrs[other_slot] - 1.0).abs() < 1e-4, "check-down showdown EQR must be 1.0");
    }

    #[test]
    fn classify_hand_covers_made_hands_and_draws() {
        let flop = cards::parse_cards("Qs Jh 2h").unwrap();
        let c_set = classify_hand((cards::parse_card("Qc").unwrap(), cards::parse_card("Qd").unwrap()), &flop);
        assert_eq!(c_set.made, MadeHandCategory::Set);
        assert!(!c_set.draws.flush_draw);

        let c_overpair = classify_hand((cards::parse_card("As").unwrap(), cards::parse_card("Ad").unwrap()), &flop);
        assert_eq!(c_overpair.made, MadeHandCategory::Overpair);

        let c_top = classify_hand((cards::parse_card("Ah").unwrap(), cards::parse_card("Qh").unwrap()), &flop);
        assert_eq!(c_top.made, MadeHandCategory::TopPair);
        assert!(c_top.draws.flush_draw);

        let c_combo = classify_hand((cards::parse_card("Kh").unwrap(), cards::parse_card("Th").unwrap()), &flop);
        assert_eq!(c_combo.made, MadeHandCategory::HighCard);
        assert!(c_combo.draws.flush_draw);
        assert!(c_combo.draws.oesd);
        assert!(c_combo.draws.combo_draw);

        let c_gutshot = classify_hand((cards::parse_card("Ac").unwrap(), cards::parse_card("Td").unwrap()), &flop);
        assert_eq!(c_gutshot.made, MadeHandCategory::AceHigh);
        assert!(c_gutshot.draws.gutshot);
        assert!(!c_gutshot.draws.oesd);

        let paired = cards::parse_cards("Qs Qh 2d 8c").unwrap();
        let c_trips = classify_hand((cards::parse_card("As").unwrap(), cards::parse_card("Qc").unwrap()), &paired);
        assert_eq!(c_trips.made, MadeHandCategory::Trips);
    }

    #[test]
    fn runout_matrix_blockers_and_max_exploit_work_end_to_end() {
        let cfg = turn_cfg();
        let game = NlheGame::new(&cfg).unwrap();
        let mut solver = Solver::new(game);
        solver.run(100, &DcfrParams::default(), 0, |_, _, _| {});
        let view = SolutionView::new(Solution::from_solver(&solver, 0.05)).unwrap();

        // Blocker scores on root
        let blockers = view.blocker_scores(0, 0).unwrap();
        assert_eq!(blockers.len(), view.combo_count(0, 0).unwrap());
        assert!(blockers.iter().all(|b| b.blocked_range_pct >= 0.0 && b.blocked_range_pct <= 1.0));

        // Find a chance node and inspect its 52-card runout matrix
        let chance_node = (0..view.node_count())
            .find(|&n| matches!(view.tree().node(n).kind, NodeKind::Chance { .. }))
            .expect("turn tree has chance nodes");
        let rm = view.runout_matrix(chance_node, 0, None).unwrap();
        assert_eq!(rm.cards.len(), 52);
        let live_count = rm.cards.iter().filter(|c| c.live).count();
        assert_eq!(live_count, 48);
        assert!(rm.mean_ev.is_some());

        // Instant Max-Exploit against a severely mis-locked OOP root (always check)
        let root_combos = view.combo_count(0, 0).unwrap();
        let root_actions = view.num_actions(0).unwrap();
        assert_eq!(root_actions, 2); // check, bet
        let mut always_check = vec![0.0f32; root_actions * root_combos];
        always_check[..root_combos].fill(1.0); // action 0 = check
        let exploit = view.max_exploit(1, &[(0, always_check)]).unwrap();
        assert!(exploit.br_ev >= exploit.base_ev - 1e-5);
        assert!(exploit.exploit_gain >= -1e-5);
        assert!(!exploit.strategies.is_empty());

        // Verify river combo_action_evs matches strategy-weighted combo_evs
        let rcfg = river_cfg();
        let rgame = NlheGame::new(&rcfg).unwrap();
        let mut rsolver = Solver::new(rgame);
        rsolver.run(200, &DcfrParams::default(), 0, |_, _, _| {});
        let rview = SolutionView::new(Solution::from_solver(&rsolver, 0.01)).unwrap();
        let evs = rview.combo_evs(0, 0).unwrap();
        let aevs = rview.combo_action_evs(0).unwrap();
        let strat = rview.strategy(0).unwrap();
        let nc = rview.combo_count(0, 0).unwrap();
        let na = rview.num_actions(0).unwrap();
        for i in 0..nc {
            let mut mixed = 0.0f32;
            for a in 0..na {
                mixed += strat[a * nc + i] * aevs[a * nc + i];
            }
            assert!((mixed - evs[i]).abs() < 1e-4, "combo {i}: mixed {mixed} != ev {}", evs[i]);
        }
    }

    #[test]
    fn grid_cell_mapping_and_labels_follow_standard_13x13_layout() {
        let ah = cards::parse_card("Ah").unwrap();
        let ad = cards::parse_card("Ad").unwrap();
        let kh = cards::parse_card("Kh").unwrap();
        let kd = cards::parse_card("Kd").unwrap();
        let c2 = cards::parse_card("2c").unwrap();
        let d2 = cards::parse_card("2d").unwrap();

        assert_eq!(grid_cell_index(ah, ad), 0);
        assert_eq!(grid_cell_label(0, 0), "AA");
        assert_eq!(grid_cell_index(ah, kh), 1);
        assert_eq!(grid_cell_label(0, 1), "AKs");
        assert_eq!(grid_cell_index(ah, kd), 13);
        assert_eq!(grid_cell_label(1, 0), "AKo");
        assert_eq!(grid_cell_index(c2, d2), 168);
        assert_eq!(grid_cell_label(12, 12), "22");
    }

    #[test]
    fn node_snapshot_and_analysis_preserve_ev_weight_invariants_and_null_for_zero_mass() {
        // Asymmetric compatible mass inside one 13x13 cell (A5s): Ac5c vs As5s against AcKd,AdKc.
        let mut cfg = SolveConfig {
            board: "2h 7d 9c Jd 3s".to_string(),
            oop_range: "Ac5c,As5s,AcAd".to_string(),
            ip_range: "AcKd,AdKc".to_string(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[50.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[50.0], false);

        let game = NlheGame::new(&cfg).unwrap();
        let mut solver = Solver::new(game);
        solver.run(100, &DcfrParams::default(), 0, |_, _, _| {});
        let view = SolutionView::new(Solution::from_solver(&solver, 0.01)).unwrap();

        let snap = view.node_snapshot(0, None).unwrap();
        assert_eq!(snap.grid.len(), 169);
        assert_eq!(snap.player, 0);
        assert!(snap.path.is_empty());
        assert!(snap.strategy.is_some());
        assert_eq!(snap.range_action_freqs.as_ref().unwrap().len(), 2);

        let analysis = view.node_analysis(0, None).unwrap();
        assert_eq!(analysis.grid.len(), 169);
        assert_eq!(analysis.combos.len(), 3);

        // AcAd shares BOTH cards with IP's combos -> zero compatible opponent mass -> None, never 0.0.
        let aa_combo = analysis.combos.iter().find(|c| c.cards == "AcAd" || c.cards == "AdAc").unwrap();
        assert_eq!(aa_combo.ev_weight, 0.0);
        assert!(aa_combo.ev.is_none());
        assert!(aa_combo.equity.is_none());
        assert!(aa_combo.eqr.is_none());
        let aa_cell = analysis.grid.iter().find(|c| c.label == "AA").unwrap();
        assert!(aa_cell.ev.is_none());
        assert!(aa_cell.equity.is_none());

        // A5s cell has two combos with different ev_weights (1.0 vs 2.0): cell EV must match
        // combo_ev_weights weighted average, NOT bare reach average.
        let a5s_cell = analysis.grid.iter().find(|c| c.label == "A5s").unwrap();
        let c0 = analysis.combos.iter().find(|c| c.cards == "Ac5c" || c.cards == "5cAc").unwrap();
        let c1 = analysis.combos.iter().find(|c| c.cards == "As5s" || c.cards == "5sAs").unwrap();
        assert!((c0.ev_weight - c1.ev_weight).abs() > 0.5);
        let expected_ev =
            (c0.ev.unwrap() * c0.ev_weight + c1.ev.unwrap() * c1.ev_weight) / (c0.ev_weight + c1.ev_weight);
        assert!((a5s_cell.ev.unwrap() - expected_ev).abs() < 1e-5);
        assert!((analysis.range_summary.ev.unwrap() - view.meta().root_evs.zero_sum[0]).abs() < 1e-5);
        assert!(!analysis.hand_categories.made.is_empty());

        // Turn breadcrumb & out-of-range combo_index check.
        let tcfg = turn_cfg();
        let mut tsolver = Solver::new(NlheGame::new(&tcfg).unwrap());
        tsolver.run(20, &DcfrParams::default(), 0, |_, _, _| {});
        let tview = SolutionView::new(Solution::from_solver(&tsolver, 0.01)).unwrap();
        let chance_node =
            (0..tview.node_count()).find(|&n| matches!(tview.tree().node(n).kind, NodeKind::Chance { .. })).unwrap();
        assert!(tview.runout_matrix(chance_node, 0, Some(9999)).is_err());
        let rm = tview.runout_matrix(chance_node, 0, None).unwrap();
        let river_child = rm.cards.iter().find_map(|c| c.child).unwrap();
        let river_snap = tview.node_snapshot(river_child, None).unwrap();
        assert!(river_snap.path.iter().any(|s| s.kind == "chance" && s.card.is_some()));
        assert!(tview.estimated_memory_bytes() > 4096);
    }
}
