//! `GET /api/v1/config`: what this server is and what it allows, plus the setup
//! presets (bet sizings, preflop ranges, tournament payouts) the web studio offers.

use axum::extract::State;
use axum::Json;
use engine::config::{BetSizings, PlayerSizings, Sizings, StreetSizings};
use serde::Serialize;
use serde_json::{json, Value};

use crate::config::Mode;
use crate::state::AppState;

pub async fn config(State(state): State<AppState>) -> Json<Value> {
    let cfg = state.config();
    Json(json!({
        "api_version": "v1",
        "engine_version": engine::VERSION,
        "revision": cfg.revision,
        "mode": cfg.mode,
        "auth": {
            "required_for_solve": cfg.mode == Mode::Hosted,
            "providers": cfg.enabled_auth_providers(),
        },
        "billing": {
            "enabled": cfg.billing_enabled(),
            "plans": {
                "monthly": cfg.billing_enabled()
                    && cfg.stripe.as_ref().and_then(|s| s.price_id_monthly.as_ref()).is_some(),
                "annual": cfg.billing_enabled()
                    && cfg.stripe.as_ref().and_then(|s| s.price_id_annual.as_ref()).is_some(),
            },
        },
        "limits": {
            "memory_budget_mb": cfg.memory_budget_mb(),
            "cache_mem_mb": cfg.cache_mem_mb(),
            "user_storage_mb": cfg.user_storage_mb(),
            "checkpoint_ttl_secs": cfg.checkpoint_ttl_secs,
            "max_concurrent_solves": cfg.max_concurrent_solves,
            "max_queue_len": cfg.max_queue_len,
            "max_iterations": cfg.max_iterations,
            "max_body_bytes": cfg.max_body_bytes,
            "max_import_bytes": cfg.max_import_bytes,
            "threads": cfg.threads,
        },
        "storage_modes": ["f32", "i16"],
        "presets": {
            "sizings": sizing_presets(),
            "ranges": range_presets(),
            "payouts": payout_presets(),
        },
    }))
}

#[derive(Serialize)]
pub struct SizingPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub sizings: BetSizings,
}

fn street(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizings {
    StreetSizings { bet: Sizings::new(bet, allin), raise: Sizings::new(raise, allin), donk: Sizings::default() }
}

fn symmetric(flop: StreetSizings, turn: StreetSizings, river: StreetSizings) -> BetSizings {
    let p = PlayerSizings { flop, turn, river };
    BetSizings { oop: p.clone(), ip: p }
}

pub fn sizing_presets() -> Vec<SizingPreset> {
    vec![
        SizingPreset {
            id: "simple",
            label: "Simple",
            description: "One bet size per street and one raise size; fastest to solve.",
            sizings: symmetric(
                street(&[33.0], &[100.0], false),
                street(&[75.0], &[100.0], false),
                street(&[75.0], &[100.0], true),
            ),
        },
        SizingPreset {
            id: "standard",
            label: "Standard",
            description: "Small and large flop bets, one turn and river size, 60% raises, river all-in.",
            sizings: symmetric(
                street(&[33.0, 75.0], &[60.0], false),
                street(&[75.0], &[60.0], false),
                street(&[75.0], &[60.0], true),
            ),
        },
        SizingPreset {
            id: "deep",
            label: "Deep",
            description: "Three flop and river sizes including overbets; much larger trees.",
            sizings: symmetric(
                street(&[33.0, 75.0, 125.0], &[60.0, 100.0], false),
                street(&[50.0, 100.0], &[60.0], false),
                street(&[33.0, 75.0, 150.0], &[60.0], true),
            ),
        },
    ]
}

#[derive(Serialize)]
pub struct RangePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub oop_range: &'static str,
    pub ip_range: &'static str,
    pub starting_pot: f64,
    pub effective_stack: f64,
}

/// Approximate 100bb cash study ranges. Labelled as approximations in the UI; the
/// Range Editor (P3.1) ships the full preset library.
pub fn range_presets() -> Vec<RangePreset> {
    vec![
        RangePreset {
            id: "btn-vs-bb-srp",
            label: "BTN vs BB · single-raised pot",
            description: "BTN opens 2.5bb, BB calls. OOP is BB.",
            oop_range: "22+,A2s+,K4s+,Q5s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A8o+,K9o+,QTo+,J9o+",
            ip_range: "22+,A2s+,K2s+,Q2s+,J2s+,T3s+,95s+,85s+,74s+,64s+,53s+,43s,A5o+,K8o+,Q9o+,J9o+,T9o,98o",
            starting_pot: 5.5,
            effective_stack: 97.5,
        },
        RangePreset {
            id: "co-vs-btn-3bp",
            label: "CO vs BTN · 3-bet pot",
            description: "CO opens, BTN 3-bets to 8bb, CO calls. OOP is CO.",
            oop_range: "TT-66,AQs-ATs,KQs,KJs,QJs,JTs,T9s,98s,87s,AQo",
            ip_range: "QQ+,AK,AQs,A5s-A4s,KQs,JTs,T9s,76s,65s,AJo",
            starting_pot: 17.5,
            effective_stack: 92.0,
        },
        RangePreset {
            id: "sb-vs-bb-bvb",
            label: "SB vs BB · blind vs blind",
            description: "SB raises to 3bb, BB calls. OOP is SB.",
            oop_range: "22+,A2s+,K2s+,Q4s+,J6s+,T6s+,96s+,85s+,75s+,64s+,54s,A2o+,K7o+,Q9o+,J9o+,T9o",
            ip_range:
                "22-99,A2s-AJs,K2s-KJs,Q2s+,J4s+,T5s+,95s+,85s+,74s+,63s+,53s+,43s,A2o-AJo,K8o+,Q9o+,J9o+,T8o+,98o,87o",
            starting_pot: 6.0,
            effective_stack: 97.0,
        },
        RangePreset {
            id: "utg-vs-bb-srp",
            label: "UTG vs BB · single-raised pot",
            description: "UTG opens 2.5bb, BB calls. OOP is BB.",
            oop_range: "22-JJ,A2s-AJs,K6s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,ATo-AJo,KTo+,QTo+,JTo",
            ip_range: "22+,A2s+,K9s+,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+",
            starting_pot: 5.5,
            effective_stack: 97.5,
        },
    ]
}

#[derive(Serialize)]
pub struct PayoutPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub payouts: Vec<f64>,
}

pub fn payout_presets() -> Vec<PayoutPreset> {
    vec![
        PayoutPreset { id: "winner-take-all", label: "Winner takes all", payouts: vec![100.0] },
        PayoutPreset { id: "sng-9max", label: "9-max sit & go (50/30/20)", payouts: vec![50.0, 30.0, 20.0] },
        PayoutPreset { id: "sng-6max", label: "6-max sit & go (65/35)", payouts: vec![65.0, 35.0] },
        PayoutPreset {
            id: "mtt-final-table-9",
            label: "MTT final table (9 paid)",
            payouts: vec![30.0, 20.0, 14.0, 10.5, 8.0, 6.5, 5.0, 3.5, 2.5],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::config::SolveConfig;

    #[test]
    fn every_range_preset_parses_and_every_sizing_preset_validates() {
        for r in range_presets() {
            engine::query::parse_range_summary(r.oop_range).unwrap_or_else(|e| panic!("{}: oop {e}", r.id));
            engine::query::parse_range_summary(r.ip_range).unwrap_or_else(|e| panic!("{}: ip {e}", r.id));
        }
        for s in sizing_presets() {
            for board in ["Qs Jh 2h", "Qs Jh 2h 8c", "Qs Jh 2h 8c 3d"] {
                let cfg = SolveConfig {
                    board: board.into(),
                    oop_range: "AA".into(),
                    ip_range: "KK".into(),
                    sizings: s.sizings.clone(),
                    ..SolveConfig::default()
                };
                cfg.validate().unwrap_or_else(|e| panic!("{} on {board}: {e}", s.id));
            }
        }
    }

    #[test]
    fn payout_presets_are_non_increasing_and_positive() {
        for p in payout_presets() {
            assert!(p.payouts.iter().all(|&x| x > 0.0), "{}", p.id);
            assert!(p.payouts.windows(2).all(|w| w[0] >= w[1]), "{}", p.id);
        }
    }
}
