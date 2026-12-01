//! `solver show`: inspect a saved solution (`.fpsol` or JSON) without re-solving,
//! powered by the shared [`engine::query::SolutionView`] layer.

use std::collections::HashMap;
use std::path::PathBuf;

use clap::Args;
use engine::cards::{self, Card, RANK_CHARS};
use engine::query::{self, SolutionView};
use engine::solution::Solution;
use engine::tree::{Action, NodeKind};

#[derive(Args)]
pub struct ShowArgs {
    /// Path to a saved solution file (`.fpsol` binary archive or JSON v1/v2/v3).
    #[arg(long)]
    solution: PathBuf,

    /// Action path from the root, comma-separated, e.g. "check,bet:75,call".
    /// "bet:PCT"/"raise:PCT" match the sizing whose percent-of-pot rounds to PCT;
    /// "fold"/"check"/"call"/"allin" match literally. Omit to show the root.
    #[arg(long)]
    line: Option<String>,

    /// Print this exact combo's action distribution instead of the rank grid,
    /// e.g. "AhKh".
    #[arg(long)]
    combo: Option<String>,
}

pub fn run(args: ShowArgs) -> Result<(), String> {
    let sol = Solution::load_auto(&args.solution)?;
    let view = SolutionView::new(sol)?;
    let tree = view.tree();

    let node = query::resolve_line(tree, args.line.as_deref())?;
    print_node_header(&view, node);

    let NodeKind::Decision { player, actions } = &tree.node(node).kind else {
        if args.combo.is_some() {
            return Err(format!("node {node} is not a decision node; --combo has nothing to show"));
        }
        println!("node {node} is not a decision node ({:?}); nothing to show.", tree.node(node).kind);
        return Ok(());
    };
    let strategy = view.strategy(node)?;

    match &args.combo {
        Some(combo) => print_combo(&view, node, *player, actions, strategy, combo),
        None => {
            print_rank_grid(&view, node, *player, actions, strategy);
            Ok(())
        }
    }
}

fn print_node_header(view: &SolutionView, node: u32) {
    let game = view.game();
    let n = game.node_at(node);
    println!(
        "node {node}: street {:?}  board {}  pot {:.2}  stacks [OOP {:.2}, IP {:.2}]",
        n.street,
        cards::cards_to_string(game.board_at(node)),
        n.pot,
        n.stacks[0],
        n.stacks[1]
    );
}

/// `(high_rank, low_rank, suited)`. Pairs always come out `suited = false` since a
/// pair's two cards necessarily differ in suit.
fn bucket_key(a: Card, b: Card) -> (u8, u8, bool) {
    let (ra, rb) = (cards::rank(a), cards::rank(b));
    let suited = cards::suit(a) == cards::suit(b);
    if ra >= rb {
        (ra, rb, suited)
    } else {
        (rb, ra, suited)
    }
}

/// 13x13 rank grid: per cell, the dominant action and its frequency, averaged
/// uniformly (weight 1 per combo) over the live combos in that cell.
fn print_rank_grid(view: &SolutionView, node: u32, player: u8, actions: &[Action], strategy: &[f32]) {
    let tree = view.tree();
    let game = view.game();
    let live = game.live_combos(node, player);
    let combo_count = live.len();
    let codes: Vec<String> = actions.iter().map(|a| query::action_short_code(tree, node, player, actions, a)).collect();

    let mut buckets: HashMap<(u8, u8, bool), Vec<usize>> = HashMap::new();
    for (i, &(a, b)) in live.iter().enumerate() {
        buckets.entry(bucket_key(a, b)).or_default().push(i);
    }

    const COL_WIDTH: usize = 9;
    print!("     ");
    for g in 0..13 {
        print!("{:>COL_WIDTH$}", RANK_CHARS[12 - g]);
    }
    println!();
    for g_row in 0..13usize {
        print!("{:>4} ", RANK_CHARS[12 - g_row]);
        for g_col in 0..13usize {
            let rank_row = (12 - g_row) as u8;
            let rank_col = (12 - g_col) as u8;
            let key = if g_row == g_col {
                (rank_row, rank_row, false)
            } else if g_row < g_col {
                (rank_row, rank_col, true)
            } else {
                (rank_col, rank_row, false)
            };
            let cell = match buckets.get(&key) {
                None => "--".to_string(),
                Some(slots) if slots.is_empty() => "--".to_string(),
                Some(slots) => {
                    let (mut best_a, mut best_freq) = (0usize, -1.0f32);
                    for a in 0..actions.len() {
                        let f = slots.iter().map(|&i| strategy[a * combo_count + i]).sum::<f32>() / slots.len() as f32;
                        if f > best_freq {
                            best_freq = f;
                            best_a = a;
                        }
                    }
                    format!("{:<4} {:>3.0}%", codes[best_a], best_freq * 100.0)
                }
            };
            print!("{cell:>COL_WIDTH$}");
        }
        println!();
    }
    println!();
    let legend: Vec<String> =
        codes.iter().zip(actions).map(|(c, a)| format!("{c}={}", query::action_label_text(a.label))).collect();
    println!("legend: {}", legend.join("  "));
}

/// One combo's exact action distribution at `node`.
fn print_combo(
    view: &SolutionView,
    node: u32,
    player: u8,
    actions: &[Action],
    strategy: &[f32],
    combo: &str,
) -> Result<(), String> {
    let parsed = cards::parse_cards(combo).map_err(|e| format!("--combo {combo:?}: {e}"))?;
    if parsed.len() != 2 {
        return Err(format!("--combo {combo:?} must name exactly 2 cards"));
    }
    let want = (parsed[0], parsed[1]);
    let tree = view.tree();
    let game = view.game();
    let live = game.live_combos(node, player);
    let combo_count = live.len();
    let who = if player == 0 { "OOP" } else { "IP" };
    let slot = live.iter().position(|&(a, b)| (a, b) == want || (b, a) == want).ok_or_else(|| {
        format!("{combo} is not live for {who} at node {node} (blocked by the board or not in range)")
    })?;

    println!("combo {combo} ({who}):");
    for (a, action) in actions.iter().enumerate() {
        let code = query::action_short_code(tree, node, player, actions, action);
        let freq = strategy[a * combo_count + slot];
        println!("  {code:<5} {:<16} {:.2}%", query::action_label_text(action.label), freq * 100.0);
    }
    Ok(())
}
