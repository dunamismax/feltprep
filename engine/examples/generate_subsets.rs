//! Deterministic generator and out-of-sample verifier for FeltPrep's canonical
//! weighted flop subsets (`25`, `47`, `95`, `184` out of the `1,755` canonical
//! flops from `engine::iso::all_canonical_flops`).
//!
//! Run with:
//! ```sh
//! nice -n 19 cargo run -p engine --release --locked --example generate_subsets
//! ```

use std::time::Instant;

use engine::cards::{cards_to_string, rank, suit, Card, NUM_CARDS};
use engine::cfr::{DcfrParams, Solver, StorageMode};
use engine::config::{PlayerSizings, Sizings, SolveConfig, StreetSizings};
use engine::iso::{all_canonical_flops, CanonicalFlop};
use engine::nlhe::NlheGame;
use engine::range::{combo_cards, Range, NUM_COMBOS};
use engine::terminal::{fold_ev, showdown_ev_ranked, Hand, SortedRanks};
use rayon::prelude::*;

/// Training matchups used to build the feature basis for quadrature optimization.
const TRAIN_MATCHUPS: &[(&str, &str, &str)] = &[
    (
        "BTN_vs_BB_SRP",
        "22+,A2s+,K2s+,Q4s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A7o+,K9o+,Q9o+,J9o+,T9o",
        "22+,A2s+,K2s+,Q2s+,J4s+,T6s+,96s+,85s+,75s+,64s+,54s,43s,A2o+,K7o+,Q8o+,J8o+,T8o+,98o",
    ),
    (
        "CO_vs_BB_SRP",
        "22+,A2s+,K6s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A9o+,KTo+,QTo+,JTo",
        "22+,A2s+,K2s+,Q4s+,J6s+,T7s+,97s+,86s+,75s+,65s,54s,A4o+,K9o+,Q9o+,J9o+,T9o",
    ),
    (
        "UTG_vs_BB_SRP",
        "55+,A5s+,K9s+,Q9s+,J9s+,T9s,98s,87s,ATo+,KJo+,QJo",
        "22-JJ,A2s-AQs,K5s+,Q7s+,J7s+,T7s+,97s+,86s+,76s,65s,54s,A9o-AQo,KTo+,QTo+,JTo",
    ),
    (
        "SB_vs_BB_SRP",
        "22+,A2s+,K2s+,Q2s+,J4s+,T6s+,96s+,85s+,75s+,64s+,54s,A2o+,K5o+,Q7o+,J8o+,T8o+,98o,87o",
        "22-TT,A2s-AJs,K2s-KQs,Q2s+,J2s+,T4s+,95s+,85s+,74s+,64s+,53s+,43s,A2o-ATo,K4o+,Q7o+,J7o+,T7o+,97o+,87o,76o",
    ),
    (
        "BTN_vs_BB_3BP",
        "77+,ATs+,A5s-A4s,KTs+,QTs+,JTs,T9s,98s,AQo+,KQo",
        "66-QQ,A9s-AQs,KTs+,QTs+,J9s+,T9s,98s,87s,76s,AJo-AQo,KQo",
    ),
    (
        "Polar_vs_Cond",
        "JJ+,AKs,AQs,A5s-A2s,76s,65s,54s,AKo",
        "55-TT,A9s-AJs,KTs-KQs,QTs-QJs,JTs,T9s,98s,ATo-AQo,KJo-KQo",
    ),
];

/// Held-out matchups NEVER used during subset selection or weight optimization.
const TEST_MATCHUPS: &[(&str, &str, &str)] = &[
    (
        "HJ_vs_BB_SRP_holdout",
        "33+,A2s+,K8s+,Q9s+,J9s+,T8s+,98s,87s,76s,ATo+,KJo+,QJo",
        "22-JJ,A2s-AQs,K3s+,Q5s+,J7s+,T7s+,96s+,86s+,75s+,65s,54s,A5o-AQo,K9o+,Q9o+,J9o+,T9o",
    ),
    ("UTG_vs_BTN_3BP_holdout", "88+,AJs+,A5s,KQs,QJs,JTs,T9s,AQo+", "77-KK,ATs+,KJs+,QJs,JTs,AJo+,KQo"),
    (
        "BB_vs_SB_Limp_holdout",
        "22+,A2s+,K2s+,Q2s+,J2s+,T4s+,95s+,85s+,74s+,64s+,53s+,43s,A2o+,K2o+,Q5o+,J7o+,T7o+,97o+,87o,76o",
        "22-88,A2s-A9s,K2s-KTs,Q2s-QTs,J4s-JTs,T6s+,96s+,85s+,75s+,64s+,54s,A2o-A9o,K5o-KTo,Q7o-QTo,J8o+,T8o+,98o",
    ),
];

/// Representative individual hand classes vs a wide BB range (same IP range as `BTN_vs_BB_SRP`,
/// so we compute all 20 hand-class equities from a single showdown sweep!).
const HAND_CLASSES: &[&str] = &[
    "AA", "KK", "QQ", "JJ", "99", "77", "55", "22", "AKs", "AQs", "ATs", "A5s", "KQs", "KJs", "QJs", "JTs", "T9s",
    "87s", "65s", "AKo",
];

fn parse_weights(s: &str) -> [f32; NUM_COMBOS] {
    let r = Range::parse(s).expect("valid range");
    let mut arr = [0.0f32; NUM_COMBOS];
    arr.copy_from_slice(r.weights());
    arr
}

/// Group of OOP ranges sharing the same IP villain range so we only run `showdown_ev_ranked`
/// ONCE per distinct IP range on each turn+river runout.
struct VillainGroup {
    ip: [f32; NUM_COMBOS],
    oops: Vec<(usize, [f32; NUM_COMBOS])>,
}

/// Exact 7-card runout equity of OOP for every pair across all `C(49, 2) = 1,176` turn+river runouts.
///
/// For any compatible pair `(h, v)` live on the flop, exactly `C(45, 2) = 990` of the 1,176
/// runouts avoid both hands' cards, so the denominator is computed once per flop outside the
/// runout loop with zero approximation.
fn eval_flop_equities(flop: [Card; 3], groups: &[VillainGroup], total_outputs: usize) -> Vec<f64> {
    let (f0, f1, f2) = (flop[0], flop[1], flop[2]);
    let is_flop = |c: Card| c == f0 || c == f1 || c == f2;

    let mut live_hands: Vec<Hand> = Vec::with_capacity(1128);
    let mut live_idx: Vec<usize> = Vec::with_capacity(1128);
    for idx in 0..NUM_COMBOS {
        let (a, b) = combo_cards(idx);
        if !is_flop(a) && !is_flop(b) {
            live_hands.push((a, b));
            live_idx.push(idx);
        }
    }
    let n = live_hands.len();

    // Pre-extract flop-live weights and exact denominators (990 * compatible pair mass).
    type SparseOopList = Vec<(usize, Vec<(usize, f32)>)>;
    let mut group_ip: Vec<Vec<f32>> = Vec::with_capacity(groups.len());
    let mut group_oops: Vec<SparseOopList> = Vec::with_capacity(groups.len());
    let mut eq_den = vec![0.0f64; total_outputs];
    let mut compat_buf = vec![0.0f32; n];

    for g in groups {
        let ip_w: Vec<f32> = live_idx.iter().map(|&i| g.ip[i]).collect();
        fold_ev(&live_hands, &live_hands, &ip_w, 1.0, &mut compat_buf);
        let mut sparse_oops = Vec::with_capacity(g.oops.len());
        for (out_slot, oop_arr) in &g.oops {
            let mut nz = Vec::new();
            let mut pair_mass = 0.0f64;
            for (i, &ci) in live_idx.iter().enumerate() {
                let w = oop_arr[ci];
                if w > 0.0 {
                    nz.push((i, w));
                    pair_mass += w as f64 * compat_buf[i] as f64;
                }
            }
            eq_den[*out_slot] = 990.0 * pair_mass;
            sparse_oops.push((*out_slot, nz));
        }
        group_ip.push(ip_w);
        group_oops.push(sparse_oops);
    }

    let deck: Vec<Card> = (0..NUM_CARDS as u8).filter(|&c| !is_flop(c)).collect();
    let mut eq_num = vec![0.0f64; total_outputs];
    let mut ip_masked = vec![0.0f32; n];
    let mut out_eq = vec![0.0f32; n];

    for (ti, &t) in deck.iter().enumerate() {
        for &r in deck.iter().skip(ti + 1) {
            let board = [f0, f1, f2, t, r];
            let ranks = SortedRanks::new(&board, &live_hands);

            for g_idx in 0..groups.len() {
                let bip = &group_ip[g_idx];
                for i in 0..n {
                    let h = live_hands[i];
                    ip_masked[i] = if h.0 == t || h.1 == t || h.0 == r || h.1 == r { 0.0 } else { bip[i] };
                }
                showdown_ev_ranked(&live_hands, &ranks, &live_hands, &ranks, &ip_masked, 1.0, 0.0, 0.5, &mut out_eq);

                for (out_slot, nz) in &group_oops[g_idx] {
                    let mut sum = 0.0f64;
                    for &(i, w) in nz {
                        let h = live_hands[i];
                        if h.0 != t && h.1 != t && h.0 != r && h.1 != r {
                            sum += w as f64 * out_eq[i] as f64;
                        }
                    }
                    eq_num[*out_slot] += sum;
                }
            }
        }
    }

    (0..total_outputs).map(|i| if eq_den[i] > 0.0 { eq_num[i] / eq_den[i] } else { 0.5 }).collect()
}

struct Texture {
    high_rank: u8,
    suit_kind: usize,
    pair_kind: usize,
    connected: bool,
}

fn flop_texture(flop: [Card; 3]) -> Texture {
    let mut ranks = [rank(flop[0]), rank(flop[1]), rank(flop[2])];
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    let mut sm = 0u8;
    for &c in &flop {
        sm |= 1 << suit(c);
    }
    let suit_kind = match sm.count_ones() {
        1 => 0,
        2 => 1,
        _ => 2,
    };
    let pair_kind = if ranks[0] == ranks[2] {
        2
    } else if ranks[0] == ranks[1] || ranks[1] == ranks[2] {
        1
    } else {
        0
    };
    let connected = pair_kind == 0 && ((ranks[0] - ranks[2] <= 4) || (ranks[0] == 12 && ranks[1] <= 3));
    Texture { high_rank: ranks[0], suit_kind, pair_kind, connected }
}

fn build_features(flop: [Card; 3], train_eqs: &[f64]) -> Vec<f64> {
    let tex = flop_texture(flop);
    let mut v = Vec::new();
    for s in 0..3 {
        v.push(if tex.suit_kind == s { 1.5 } else { 0.0 });
    }
    for p in 0..3 {
        v.push(if tex.pair_kind == p { 1.5 } else { 0.0 });
    }
    v.push(if tex.connected { 1.2 } else { 0.0 });
    for r in 4..=12u8 {
        v.push(if tex.high_rank == r { 1.0 } else { 0.0 });
    }
    v.push(if tex.high_rank <= 3 { 1.0 } else { 0.0 });

    let n_matchups = TRAIN_MATCHUPS.len();
    for &eq in &train_eqs[..n_matchups] {
        v.push(eq * 6.0);
        v.push(eq * eq * 3.0);
    }
    for &eq in &train_eqs[n_matchups..] {
        v.push(eq * 2.5);
    }
    v
}

fn project_simplex_box(x: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let mut low = x.iter().cloned().fold(f64::INFINITY, f64::min) - hi - 1.0;
    let mut high = x.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - lo + 1.0;
    for _ in 0..80 {
        let mid = 0.5 * (low + high);
        let s: f64 = x.iter().map(|&v| (v - mid).clamp(lo, hi)).sum();
        if s > 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    let tau = 0.5 * (low + high);
    let mut out: Vec<f64> = x.iter().map(|&v| (v - tau).clamp(lo, hi)).collect();
    let s: f64 = out.iter().sum();
    if s > 0.0 {
        for v in &mut out {
            *v /= s;
        }
    }
    out
}

fn optimize_weights(features: &[Vec<f64>], target: &[f64], indices: &[usize], reg: f64) -> (Vec<f64>, f64) {
    let k = indices.len();
    let d = target.len();
    let unif = 1.0 / k as f64;
    let lo = unif * 0.15;
    let hi = unif * 4.5;

    let mut gram = vec![0.0f64; k * k];
    let mut rhs = vec![0.0f64; k];
    for i in 0..k {
        let fi = &features[indices[i]];
        let mut bi = reg * unif;
        for m in 0..d {
            bi += fi[m] * target[m];
        }
        rhs[i] = bi;
        for j in i..k {
            let fj = &features[indices[j]];
            let mut g = if i == j { reg } else { 0.0 };
            for m in 0..d {
                g += fi[m] * fj[m];
            }
            gram[i * k + j] = g;
            gram[j * k + i] = g;
        }
    }

    let mut v = vec![1.0 / (k as f64).sqrt(); k];
    let mut lip = 1.0;
    for _ in 0..25 {
        let mut gv = vec![0.0; k];
        for i in 0..k {
            let mut s = 0.0;
            for j in 0..k {
                s += gram[i * k + j] * v[j];
            }
            gv[i] = s;
        }
        let norm = gv.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
        lip = norm;
        for i in 0..k {
            v[i] = gv[i] / norm;
        }
    }
    let step = 0.95 / lip.max(1e-9);

    let mut w = vec![unif; k];
    let mut y = w.clone();
    let mut t = 1.0f64;
    let mut next_x = vec![0.0f64; k];

    for _ in 0..400 {
        for i in 0..k {
            let mut g = -rhs[i];
            for j in 0..k {
                g += gram[i * k + j] * y[j];
            }
            next_x[i] = y[i] - step * g;
        }
        let w_next = project_simplex_box(&next_x, lo, hi);
        let t_next = 0.5 * (1.0 + (1.0 + 4.0 * t * t).sqrt());
        let beta = (t - 1.0) / t_next;
        for i in 0..k {
            y[i] = w_next[i] + beta * (w_next[i] - w[i]);
        }
        w = w_next;
        t = t_next;
    }

    let mut err2 = 0.0f64;
    for m in 0..d {
        let mut pred = 0.0;
        for i in 0..k {
            pred += features[indices[i]][m] * w[i];
        }
        let diff = pred - target[m];
        err2 += diff * diff;
    }
    (w, err2.sqrt())
}

fn select_subset(
    flops: &[CanonicalFlop],
    features: &[Vec<f64>],
    target: &[f64],
    k: usize,
) -> (Vec<usize>, Vec<f64>, f64) {
    let n = flops.len();
    let d = target.len();
    let reg = 0.002 * (k as f64);

    let mut chosen: Vec<usize> = Vec::with_capacity(k);
    let mut used = vec![false; n];

    type TexturePred = Box<dyn Fn(&Texture) -> bool>;
    let must_have_preds: Vec<TexturePred> = if k >= 47 {
        vec![
            Box::new(|t| t.pair_kind == 2),
            Box::new(|t| t.suit_kind == 0 && t.high_rank == 12),
            Box::new(|t| t.suit_kind == 0 && t.high_rank <= 8),
            Box::new(|t| t.pair_kind == 1 && t.suit_kind == 1),
            Box::new(|t| t.pair_kind == 1 && t.suit_kind == 2),
            Box::new(|t| t.connected && t.suit_kind == 1),
            Box::new(|t| t.connected && t.suit_kind == 2),
        ]
    } else {
        vec![
            Box::new(|t| t.suit_kind == 0 && t.high_rank >= 10),
            Box::new(|t| t.pair_kind == 1 && t.suit_kind == 1),
            Box::new(|t| t.pair_kind == 1 && t.suit_kind == 2),
            Box::new(|t| t.connected && t.suit_kind == 1),
        ]
    };

    for pred in &must_have_preds {
        let mut best_i = None;
        let mut best_dist = f64::INFINITY;
        for i in 0..n {
            if used[i] {
                continue;
            }
            let tex = flop_texture(flops[i].flop);
            if !pred(&tex) {
                continue;
            }
            let dist: f64 = (0..d).map(|m| (features[i][m] - target[m]).powi(2)).sum();
            if dist < best_dist {
                best_dist = dist;
                best_i = Some(i);
            }
        }
        if let Some(i) = best_i {
            chosen.push(i);
            used[i] = true;
        }
    }

    while chosen.len() < k {
        let mut cur = vec![0.0f64; d];
        if !chosen.is_empty() {
            let (w, _) = optimize_weights(features, target, &chosen, reg);
            for (pos, &idx) in chosen.iter().enumerate() {
                for m in 0..d {
                    cur[m] += w[pos] * features[idx][m];
                }
            }
        }
        let mut best_i = 0usize;
        let mut best_score = f64::NEG_INFINITY;
        for i in 0..n {
            if used[i] {
                continue;
            }
            let fi = &features[i];
            let mut dot = 0.0;
            let mut norm2 = 0.0;
            for m in 0..d {
                let dm = fi[m] - cur[m];
                dot += (target[m] - cur[m]) * dm;
                norm2 += dm * dm;
            }
            let score = if norm2 > 1e-12 { dot * dot / norm2 } else { 0.0 };
            if score > best_score {
                best_score = score;
                best_i = i;
            }
        }
        chosen.push(best_i);
        used[best_i] = true;
    }

    let (mut best_w, mut best_err) = optimize_weights(features, target, &chosen, reg);
    let max_passes = if k <= 47 {
        4
    } else if k <= 95 {
        2
    } else {
        1
    };
    let protected = must_have_preds.len();
    for _pass in 0..max_passes {
        let mut improved = false;
        for pos in protected..k {
            let old = chosen[pos];
            let mut cur_excl = vec![0.0f64; d];
            for (p, &idx) in chosen.iter().enumerate() {
                if p == pos {
                    continue;
                }
                for m in 0..d {
                    cur_excl[m] += best_w[p] * features[idx][m];
                }
            }
            let mut cands: Vec<(usize, f64)> = (0..n)
                .filter(|&i| !used[i])
                .map(|i| {
                    let fi = &features[i];
                    let mut dist = 0.0;
                    let w_pos = best_w[pos];
                    for m in 0..d {
                        let diff = cur_excl[m] + w_pos * fi[m] - target[m];
                        dist += diff * diff;
                    }
                    (i, dist)
                })
                .collect();
            cands.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
            cands.truncate(8);

            for (cand, _) in cands {
                chosen[pos] = cand;
                let (w_try, err_try) = optimize_weights(features, target, &chosen, reg);
                if err_try + 1e-6 < best_err {
                    used[old] = false;
                    used[cand] = true;
                    best_w = w_try;
                    best_err = err_try;
                    improved = true;
                    break;
                } else {
                    chosen[pos] = old;
                }
            }
        }
        if !improved {
            break;
        }
    }

    let mut pairs_out: Vec<(usize, f64)> = chosen.into_iter().zip(best_w).collect();
    pairs_out.sort_unstable_by_key(|&(idx, _)| idx);
    let indices: Vec<usize> = pairs_out.iter().map(|&(i, _)| i).collect();
    let weights: Vec<f64> = pairs_out.iter().map(|&(_, w)| w * 22100.0).collect();
    (indices, weights, best_err)
}

/// Solves a crisp flop check-or-shove game on `flop` using the real `engine::cfr::Solver`
/// (exact card removal, all 1,176 runouts) to measure real out-of-sample Nash aggregate EV!
fn solve_fast_flop_ev(flop: [Card; 3], oop_range: &str, ip_range: &str) -> f64 {
    let flop_jam = StreetSizings {
        bet: Sizings { percents: vec![], allin: true },
        raise: Sizings { percents: vec![], allin: true },
        donk: Sizings::default(),
    };
    let check_only = StreetSizings::default();
    let cfg = SolveConfig {
        board: cards_to_string(&flop),
        oop_range: oop_range.to_string(),
        ip_range: ip_range.to_string(),
        starting_pot: 10.0,
        effective_stack: 10.0,
        raise_cap: 1,
        allin_threshold: 67.0,
        max_iterations: 35,
        target_exploitability: 0.5,
        sizings: engine::config::BetSizings {
            oop: PlayerSizings { flop: flop_jam.clone(), turn: check_only.clone(), river: check_only.clone() },
            ip: PlayerSizings { flop: flop_jam, turn: check_only.clone(), river: check_only },
        },
        ..Default::default()
    };

    let game = NlheGame::new(&cfg).expect("valid flop game");
    let mut solver = Solver::new_with_storage(game, StorageMode::F32);
    let params = DcfrParams::from_config(&cfg);
    solver.run(35, &params, 0, |_, _, _| {});
    let br = solver.exploitability();
    // In a zero-sum game, `br[0] = EV[0] + gain_0` and `br[1] = -EV[0] + gain_1`,
    // so `0.5 * (br[0] - br[1])` is the exact midpoint equilibrium OOP EV in chips.
    0.5 * (br.br[0] - br.br[1]) as f64
}

fn main() {
    let t0 = Instant::now();
    let flops = all_canonical_flops();
    assert_eq!(flops.len(), 1755);
    let total_raw: f64 = flops.iter().map(|f| f.weight as f64).sum();
    assert_eq!(total_raw as u32, 22100);

    // Group pairs by identical IP villain range (9 sweeps instead of 29!).
    // Output slots:
    //   0..TRAIN_MATCHUPS.len() -> train matchups
    //   TRAIN_MATCHUPS.len()..n_train -> HAND_CLASSES vs BTN_vs_BB_SRP's BB range
    //   n_train..total_outputs -> TEST_MATCHUPS
    let n_train = TRAIN_MATCHUPS.len() + HAND_CLASSES.len();
    let total_outputs = n_train + TEST_MATCHUPS.len();

    let mut groups: Vec<VillainGroup> = Vec::new();
    for (slot, &(_, oop, ip)) in TRAIN_MATCHUPS.iter().enumerate() {
        let mut oops = vec![(slot, parse_weights(oop))];
        if slot == 0 {
            for (hc_i, &hc) in HAND_CLASSES.iter().enumerate() {
                oops.push((TRAIN_MATCHUPS.len() + hc_i, parse_weights(hc)));
            }
        }
        groups.push(VillainGroup { ip: parse_weights(ip), oops });
    }
    for (t_i, &(_, oop, ip)) in TEST_MATCHUPS.iter().enumerate() {
        groups.push(VillainGroup { ip: parse_weights(ip), oops: vec![(n_train + t_i, parse_weights(oop))] });
    }

    eprintln!(
        "Computing exact 7-card runout equities for all 1,755 flops ({} distinct IP sweeps for {} outputs)...",
        groups.len(),
        total_outputs
    );
    let all_eqs: Vec<Vec<f64>> =
        flops.par_iter().map(|cf| eval_flop_equities(cf.flop, &groups, total_outputs)).collect();
    eprintln!("Equities computed in {:.2}s", t0.elapsed().as_secs_f64());

    let features: Vec<Vec<f64>> =
        flops.iter().enumerate().map(|(i, cf)| build_features(cf.flop, &all_eqs[i][..n_train])).collect();
    let d = features[0].len();
    let mut target = vec![0.0f64; d];
    for (i, cf) in flops.iter().enumerate() {
        let p = cf.weight as f64 / total_raw;
        for m in 0..d {
            target[m] += p * features[i][m];
        }
    }

    let mut true_test_eq = vec![0.0f64; TEST_MATCHUPS.len()];
    for (i, cf) in flops.iter().enumerate() {
        let p = cf.weight as f64 / total_raw;
        for t in 0..TEST_MATCHUPS.len() {
            true_test_eq[t] += p * all_eqs[i][n_train + t];
        }
    }
    let mut true_train_eq = vec![0.0f64; TRAIN_MATCHUPS.len()];
    for (i, cf) in flops.iter().enumerate() {
        let p = cf.weight as f64 / total_raw;
        for t in 0..TRAIN_MATCHUPS.len() {
            true_train_eq[t] += p * all_eqs[i][t];
        }
    }

    let t_ev = Instant::now();
    let ev_oop = "QQ+,AKs,AQs,KQs,JTs,87s";
    let ev_ip = "JJ+,AJs+,KQs,QJs,T9s,76s";
    let done_cnt = std::sync::atomic::AtomicUsize::new(0);
    eprintln!("Solving flop Nash EV across all 1,755 canonical flops for out-of-sample EV verification...");
    let all_nash_ev: Vec<f64> = flops
        .par_iter()
        .map(|cf| {
            let v = solve_fast_flop_ev(cf.flop, ev_oop, ev_ip);
            let n = done_cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if n.is_multiple_of(350) {
                eprintln!("  solved {n}/1755 flops ({:.1}s)...", t_ev.elapsed().as_secs_f64());
            }
            v
        })
        .collect();
    let true_nash_ev: f64 =
        flops.iter().enumerate().map(|(i, cf)| (cf.weight as f64 / total_raw) * all_nash_ev[i]).sum();
    eprintln!(
        "1,755 flop Nash EVs computed in {:.2}s (ground-truth OOP root EV = {:+.4} chips on pot=10.0)",
        t_ev.elapsed().as_secs_f64(),
        true_nash_ev
    );

    println!("// Generated by `cargo run -p engine --release --example generate_subsets`");
    println!("// Ground truth (1,755 flops, weight 22,100):");
    for (t, (name, _, _)) in TRAIN_MATCHUPS.iter().enumerate() {
        println!("//   train {name}: eq = {:.6}", true_train_eq[t]);
    }
    for (t, (name, _, _)) in TEST_MATCHUPS.iter().enumerate() {
        println!("//   holdout {name}: eq = {:.6}", true_test_eq[t]);
    }
    println!("//   holdout Nash EV (pot=10.0): {:+.6} chips", true_nash_ev);

    for &k in &[25usize, 47, 95, 184] {
        let (indices, weights, err) = select_subset(&flops, &features, &target, k);
        let wsum: f64 = weights.iter().sum();

        let mut max_train_eq_err = 0.0f64;
        for t in 0..TRAIN_MATCHUPS.len() {
            let pred: f64 = indices.iter().zip(&weights).map(|(&i, &w)| (w / wsum) * all_eqs[i][t]).sum();
            max_train_eq_err = max_train_eq_err.max((pred - true_train_eq[t]).abs() * 100.0);
        }
        let mut max_test_eq_err = 0.0f64;
        for t in 0..TEST_MATCHUPS.len() {
            let pred: f64 = indices.iter().zip(&weights).map(|(&i, &w)| (w / wsum) * all_eqs[i][n_train + t]).sum();
            max_test_eq_err = max_test_eq_err.max((pred - true_test_eq[t]).abs() * 100.0);
        }
        let pred_nash_ev: f64 = indices.iter().zip(&weights).map(|(&i, &w)| (w / wsum) * all_nash_ev[i]).sum();
        let nash_ev_err_pct_pot = (pred_nash_ev - true_nash_ev).abs() / 10.0 * 100.0;

        let mut suits = [0.0f64; 3];
        let mut pairs_cnt = [0.0f64; 3];
        let mut conn = 0.0f64;
        for (&i, &w) in indices.iter().zip(&weights) {
            let p = w / wsum * 100.0;
            let tx = flop_texture(flops[i].flop);
            suits[tx.suit_kind] += p;
            pairs_cnt[tx.pair_kind] += p;
            if tx.connected {
                conn += p;
            }
        }

        eprintln!(
            "Subset {k:3}: feat_err={err:.4}, max_train_eq_err={max_train_eq_err:.3}pp, max_holdout_eq_err={max_test_eq_err:.3}pp, holdout_ev_err={nash_ev_err_pct_pot:.3}% pot | mono={:.1}% tt={:.1}% rb={:.1}% | unp={:.1}% pair={:.1}% trips={:.2}% | conn={:.1}%",
            suits[0], suits[1], suits[2], pairs_cnt[0], pairs_cnt[1], pairs_cnt[2], conn
        );

        println!("\npub const SUBSET_{k}: &[(&str, f64)] = &[");
        for (&i, &w) in indices.iter().zip(&weights) {
            println!("    (\"{}\", {:.4}),", cards_to_string(&flops[i].flop), w);
        }
        println!("];");
    }
}
