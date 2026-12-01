//! Browser bindings for the solver engine, backed by the shared [`engine::query`] layer.
//!
//! Two ways in, one type out:
//!
//! * [`load_solution`] parses a saved `Solution` JSON document, runs its structure
//!   guard, and wraps it in [`SolutionView`].
//! * [`solve_spot`] runs Discounted CFR in the browser and snapshots the result into the
//!   same `Solution`, so both paths hand back an identical [`SolutionHandle`] and a
//!   solved handle round-trips through `to_json()` -> `load_solution`.

use std::sync::atomic::AtomicBool;

use engine::cfr::{DcfrParams, Solver};
use engine::config::SolveConfig;
use engine::nlhe::NlheGame;
use engine::query::{self, SolutionView};
use engine::solution::Solution;
use serde_json::json;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

fn err(msg: impl AsRef<str>) -> JsValue {
    JsValue::from_str(msg.as_ref())
}

// =====================================================================================
// Entry points
// =====================================================================================

/// Parses and validates a saved solution document.
#[wasm_bindgen]
pub fn load_solution(json: &str) -> Result<SolutionHandle, JsValue> {
    let sol = Solution::from_reader(json.as_bytes()).map_err(err)?;
    let view = SolutionView::new(sol).map_err(err)?;
    Ok(SolutionHandle { view })
}

/// Preflight for [`solve_spot`]: exact node counts and `f32`/`i16` byte requirements,
/// without allocating solver arrays.
#[wasm_bindgen]
pub fn tree_stats(config_toml: &str) -> Result<String, JsValue> {
    let cfg = SolveConfig::from_toml_str(config_toml).map_err(err)?;
    let stats = query::tree_stats(&cfg).map_err(err)?;
    Ok(json!({
        "nodes": stats.nodes,
        "boards": stats.boards,
        "locks": stats.locks,
        "root_combos": stats.root_combos,
        "strategy_entries": stats.strategy_entries,
        "solver_storage_bytes": stats.f32_storage_bytes,
        "f32_storage_bytes": stats.f32_storage_bytes,
        "i16_storage_bytes": stats.i16_storage_bytes,
        "solution_strategy_bytes": stats.solution_strategy_bytes,
        "chance_map_bytes": stats.chance_map_bytes,
        "total_bytes": stats.f32_total_bytes,
        "f32_total_bytes": stats.f32_total_bytes,
        "i16_total_bytes": stats.i16_total_bytes,
    })
    .to_string())
}

/// Solves a spot in the browser and returns a handle on the result.
#[wasm_bindgen]
pub fn solve_spot(
    config_toml: &str,
    max_iterations: u32,
    target_pct: f64,
    report_every: u32,
    on_progress: &js_sys::Function,
) -> Result<SolutionHandle, JsValue> {
    if max_iterations == 0 {
        return Err(err("max_iterations must be at least 1"));
    }
    if report_every == 0 {
        return Err(err("report_every must be at least 1 (it drives the stop-condition check)"));
    }

    let mut cfg = SolveConfig::from_toml_str(config_toml).map_err(err)?;
    cfg.max_iterations = max_iterations as u64;
    cfg.target_exploitability = target_pct;
    cfg.validate().map_err(err)?;
    if cfg.turn_chance_sampling {
        return Err(err("turn_chance_sampling is set, but exact search is the only mode implemented \
             - refusing to silently approximate"));
    }

    let game = NlheGame::new(&cfg).map_err(err)?;
    let params = DcfrParams::from_config(&cfg);
    let mut solver = Solver::new(game);
    let never_cancel = AtomicBool::new(false);

    let t0 = js_sys::Date::now();
    solver.run_with_cancel(cfg.max_iterations, &params, report_every as u64, Some(target_pct), &never_cancel, |p| {
        let _ = on_progress.call3(
            &JsValue::NULL,
            &JsValue::from_f64(p.iteration as f64),
            &JsValue::from_f64(p.exploitability_chips as f64),
            &JsValue::from_f64(p.exploitability_pct_of_pot as f64),
        );
    });
    let wall_seconds = (js_sys::Date::now() - t0) / 1000.0;

    let view = SolutionView::new(Solution::from_solver(&solver, wall_seconds)).map_err(err)?;
    Ok(SolutionHandle { view })
}

/// Expands a range string into per-combo weights, for a range-editor preview grid.
#[wasm_bindgen]
pub fn parse_range(range: &str) -> Result<String, JsValue> {
    let summary = query::parse_range_summary(range).map_err(err)?;
    serde_json::to_string(&summary).map_err(|e| err(e.to_string()))
}

/// The 1,326 canonical combo labels (`"AhKh"`) in combo-index order, as a JSON array.
#[wasm_bindgen]
pub fn combo_labels() -> String {
    json!(query::all_combo_labels()).to_string()
}

// =====================================================================================
// The handle
// =====================================================================================

/// A loaded or freshly solved spot backed by [`engine::query::SolutionView`].
#[wasm_bindgen]
pub struct SolutionHandle {
    view: SolutionView,
}

#[wasm_bindgen]
impl SolutionHandle {
    /// Number of nodes in the tree. Valid ids are `0 .. node_count()`.
    #[wasm_bindgen(getter)]
    pub fn node_count(&self) -> u32 {
        self.view.node_count()
    }

    /// Solve metadata and headline numbers as a JSON string.
    pub fn meta(&self) -> String {
        serde_json::to_string(&self.view.meta()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Root EVs in both display conventions, as a JSON string.
    pub fn root_evs(&self) -> String {
        let e = &self.view.solution().meta.root_evs;
        json!({ "zero_sum": e.zero_sum, "pot_share": e.pot_share }).to_string()
    }

    /// Full metadata for one node as a JSON string.
    pub fn node(&self, id: u32) -> Result<String, JsValue> {
        let n = self.view.node(id).map_err(err)?;
        serde_json::to_string(&n).map_err(|e| err(e.to_string()))
    }

    /// Actions at a decision node; 0 at a chance or terminal node.
    pub fn num_actions(&self, id: u32) -> Result<usize, JsValue> {
        self.view.num_actions(id).map_err(err)
    }

    /// Live combos `player` can hold at `id`.
    pub fn combo_count(&self, id: u32, player: u8) -> Result<usize, JsValue> {
        self.view.combo_count(id, player).map_err(err)
    }

    /// Average strategy at decision node `id`, action-major.
    pub fn strategy(&self, id: u32) -> Result<Vec<f32>, JsValue> {
        self.view.strategy(id).map(|s| s.to_vec()).map_err(err)
    }

    /// `player`'s live combos at `id` with reach weights, as JSON.
    pub fn combos(&self, id: u32, player: u8) -> Result<String, JsValue> {
        let list = self.view.combos(id, player).map_err(err)?;
        serde_json::to_string(&list).map_err(|e| err(e.to_string()))
    }

    /// Per-combo zero-sum EV in chips for `player` at `id` (`NaN` when zero compatible mass).
    pub fn combo_evs(&self, id: u32, player: u8) -> Result<Vec<f32>, JsValue> {
        self.view.combo_evs(id, player).map_err(err)
    }

    /// Aggregation weights (`reach * compatible_mass`) for averaging EVs at `id`.
    pub fn combo_ev_weights(&self, id: u32, player: u8) -> Result<Vec<f32>, JsValue> {
        self.view.combo_ev_weights(id, player).map_err(err)
    }

    /// Exact card-removal showdown equity in `[0, 1]` for `player` at `id` (`NaN` on zero mass).
    pub fn combo_equity(&self, id: u32, player: u8) -> Result<Vec<f32>, JsValue> {
        self.view.combo_equity(id, player).map_err(err)
    }

    /// Equity realization (`EQR`) for `player` at `id` (`NaN` when undefined).
    pub fn combo_eqr(&self, id: u32, player: u8) -> Result<Vec<f32>, JsValue> {
        self.view.combo_eqr(id, player).map_err(err)
    }

    /// Re-serializes this solution to JSON.
    pub fn to_json(&self) -> Result<String, JsValue> {
        let mut out = Vec::new();
        self.view.solution().to_writer(&mut out).map_err(err)?;
        String::from_utf8(out).map_err(|e| err(e.to_string()))
    }
}
