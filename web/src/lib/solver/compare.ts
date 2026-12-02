/**
 * Pure Side-by-Side Comparison math, action alignment across identical or divergent
 * bet-sizing trees, per-cell & per-combo Delta Grid computation, Tournament ICM
 * bubble-factor / required-equity helpers, and ChipEV companion config derivation.
 *
 * Invariants preserved:
 * - Cell EVs come from `NodeAnalysisView.grid` (already weighted by `combo_ev_weights`).
 * - Undefined EV/equity (`null` for zero compatible opponent mass) stays `null`, never `0`.
 * - ChipEV (`chips`) and Tournament ICM (`cste`) EVs are in different units and are NEVER
 *   subtracted blindly (`evComparable: false`).
 * - Every heatmap fill uses FeltPrep's verified WCAG 2.2 AA `HEATMAP_STOPS` tokens.
 */

import type {
	ActionView,
	ComboAnalysisEntry,
	ComboEntry,
	GridCellAnalysis,
	GridCellStrategy,
	NodeAnalysisView,
	NodeSnapshot,
	PayoffUnit,
	SolveConfig
} from './api-types.ts';
import { actionVisual, comboToGridLabel, HEATMAP_STOPS, type ActionVisual } from './grid.ts';
import { computeSpotFingerprint } from './locks.ts';

export type CompareViewMode = 'side-by-side' | 'delta';
export type DeltaMetric = 'freq' | 'ev' | 'ev_pct' | 'equity';

export const DELTA_ACTION_MAX_ABS = '__max_abs__';
export const DELTA_ACTION_AGGRESSIVE = '__aggressive__';

export interface AlignedAction {
	key: string;
	label: string;
	shortCode: string;
	idxA: number | null;
	idxB: number | null;
	actionA: ActionView | null;
	actionB: ActionView | null;
	visual: ActionVisual;
	freqA: number | null;
	freqB: number | null;
	delta: number | null;
}

export interface ActionAlignmentResult {
	aligned: AlignedAction[];
	sharedKeys: string[];
	exactActionMatch: boolean;
	aggA: number | null;
	aggB: number | null;
	aggDelta: number | null;
	biggestShift: AlignedAction | null;
}

/**
 * Stable semantic key for matching an action across two solution trees.
 * Uses percent-of-pot for bets/raises so identical relative sizings align cleanly.
 */
export function actionCompareKey(action: ActionView): string {
	switch (action.label) {
		case 'fold':
			return 'fold';
		case 'check':
			return 'check';
		case 'call':
			return 'call';
		case 'allin':
			return 'allin';
		case 'bet': {
			const pct =
				action.percent_of_pot !== null && Number.isFinite(action.percent_of_pot)
					? Math.round(action.percent_of_pot)
					: null;
			return pct !== null ? `bet:${pct}` : `bet:${action.short_code}`;
		}
		case 'raise': {
			const pct =
				action.percent_of_pot !== null && Number.isFinite(action.percent_of_pot)
					? Math.round(action.percent_of_pot)
					: null;
			return pct !== null ? `raise:${pct}` : `raise:${action.short_code}`;
		}
	}
}

export function isAggressiveAction(action: ActionView): boolean {
	return action.label === 'bet' || action.label === 'raise' || action.label === 'allin';
}

/**
 * Aligns legal actions at the current decision node across Solution A and Solution B,
 * preserving natural action ordering and computing range-level frequency shifts (`B - A`).
 */
export function alignNodeActions(
	snapA: NodeSnapshot | null,
	snapB: NodeSnapshot | null
): ActionAlignmentResult {
	const actionsA = snapA?.node.actions ?? [];
	const actionsB = snapB?.node.actions ?? [];
	const freqsA = snapA?.range_action_freqs ?? null;
	const freqsB = snapB?.range_action_freqs ?? null;

	const mapB = new Map<string, number>();
	for (let i = 0; i < actionsB.length; i += 1) {
		const key = actionCompareKey(actionsB[i]!);
		if (!mapB.has(key)) mapB.set(key, i);
	}

	const usedB = new Set<number>();
	const aligned: AlignedAction[] = [];

	for (let i = 0; i < actionsA.length; i += 1) {
		const actA = actionsA[i]!;
		const key = actionCompareKey(actA);
		const j = mapB.get(key);
		const actB = j !== undefined ? (actionsB[j] ?? null) : null;
		if (j !== undefined) usedB.add(j);

		const fA = freqsA && freqsA[i] !== undefined ? freqsA[i]! : null;
		const fB = j !== undefined && freqsB && freqsB[j] !== undefined ? freqsB[j]! : null;
		const delta = fA !== null && fB !== null ? fB - fA : null;

		aligned.push({
			key,
			label: actA.text,
			shortCode: actA.short_code,
			idxA: i,
			idxB: j ?? null,
			actionA: actA,
			actionB: actB,
			visual: actionVisual(actA, actionsA),
			freqA: fA,
			freqB: fB,
			delta
		});
	}

	for (let j = 0; j < actionsB.length; j += 1) {
		if (usedB.has(j)) continue;
		const actB = actionsB[j]!;
		const key = actionCompareKey(actB);
		const fB = freqsB && freqsB[j] !== undefined ? freqsB[j]! : null;
		aligned.push({
			key,
			label: actB.text,
			shortCode: actB.short_code,
			idxA: null,
			idxB: j,
			actionA: null,
			actionB: actB,
			visual: actionVisual(actB, actionsB),
			freqA: null,
			freqB: fB,
			delta: null
		});
	}

	const sharedKeys = aligned.filter((a) => a.idxA !== null && a.idxB !== null).map((a) => a.key);
	const exactActionMatch =
		actionsA.length > 0 &&
		actionsA.length === actionsB.length &&
		sharedKeys.length === actionsA.length;

	const sumAggressive = (actions: readonly ActionView[], freqs: readonly number[] | null) => {
		if (!freqs || actions.length === 0) return null;
		let total = 0;
		let hasAgg = false;
		for (let i = 0; i < actions.length; i += 1) {
			if (isAggressiveAction(actions[i]!)) {
				hasAgg = true;
				total += freqs[i] ?? 0;
			}
		}
		return hasAgg ? total : null;
	};

	const aggA = sumAggressive(actionsA, freqsA);
	const aggB = sumAggressive(actionsB, freqsB);
	const aggDelta = aggA !== null && aggB !== null ? aggB - aggA : null;

	let biggestShift: AlignedAction | null = null;
	for (const item of aligned) {
		if (item.delta === null) continue;
		if (biggestShift === null || Math.abs(item.delta) > Math.abs(biggestShift.delta ?? 0)) {
			biggestShift = item;
		}
	}

	return {
		aligned,
		sharedKeys,
		exactActionMatch,
		aggA,
		aggB,
		aggDelta,
		biggestShift
	};
}

export interface DeltaGridCell {
	row: number;
	col: number;
	label: string;
	presence: 'both' | 'only_a' | 'only_b' | 'empty';
	reachA: number;
	reachB: number;
	freqA: number | null;
	freqB: number | null;
	freqDelta: number | null;
	maxAbsFreqDelta: number | null;
	evA: number | null;
	evB: number | null;
	evDelta: number | null;
	evDeltaPctPot: number | null;
	equityA: number | null;
	equityB: number | null;
	equityDelta: number | null;
	metricValue: number | null;
	metricText: string;
	fill: string;
}

export interface DeltaGridResult {
	cells: DeltaGridCell[];
	evComparable: boolean;
	maxAbsMetric: number;
	rangeFreqDelta: number | null;
	rangeEvDelta: number | null;
	rangeEvDeltaPctPot: number | null;
	rangeEquityDelta: number | null;
}

function pickStop(stops: readonly string[], t: number): string {
	const clamped = Math.max(0, Math.min(1, t));
	const idx = Math.min(stops.length - 1, Math.floor(clamped * stops.length));
	return stops[idx] ?? stops[0] ?? HEATMAP_STOPS.neutral;
}

/**
 * Diverging WCAG 2.2 AA dark-studio delta fill (`+Δ` emerald, `-Δ` crimson, `~0` neutral slate).
 * Every fill is drawn from FeltPrep's verified `HEATMAP_STOPS` palette (>= 4.5:1 vs `#f3f5f8`).
 */
export function deltaHeatFill(delta: number | null, maxAbs: number, zeroThreshold = 0.005): string {
	if (delta === null || !Number.isFinite(delta)) return HEATMAP_STOPS.empty;
	if (Math.abs(delta) < zeroThreshold) return HEATMAP_STOPS.neutral;
	const scale = Math.max(maxAbs, zeroThreshold * 2);
	const norm = Math.min(1, Math.abs(delta) / scale);
	return delta > 0 ? pickStop(HEATMAP_STOPS.evPos, norm) : pickStop(HEATMAP_STOPS.evNeg, norm);
}

/**
 * Unsigned magnitude fill for "Max |Δ Freq|" (amber/crimson intensity scale from verified stops).
 */
export function magnitudeHeatFill(mag: number | null, maxAbs: number): string {
	if (mag === null || !Number.isFinite(mag)) return HEATMAP_STOPS.empty;
	if (mag < 0.01) return HEATMAP_STOPS.neutral;
	const scale = Math.max(maxAbs, 0.05);
	return pickStop(HEATMAP_STOPS.regret, Math.min(1, mag / scale));
}

function cellFreqForTarget(
	cell: GridCellStrategy | null,
	actions: readonly ActionView[],
	targetKey: string,
	alignment: ActionAlignmentResult,
	side: 'a' | 'b'
): number | null {
	if (!cell || cell.reach <= 0 || !cell.action_freqs) return null;
	if (targetKey === DELTA_ACTION_AGGRESSIVE) {
		let sum = 0;
		let hasAgg = false;
		for (let i = 0; i < actions.length; i += 1) {
			if (isAggressiveAction(actions[i]!)) {
				hasAgg = true;
				sum += cell.action_freqs[i] ?? 0;
			}
		}
		return hasAgg ? sum : null;
	}
	const entry = alignment.aligned.find((a) => a.key === targetKey);
	if (!entry) return null;
	const idx = side === 'a' ? entry.idxA : entry.idxB;
	if (idx === null || cell.action_freqs[idx] === undefined) return null;
	return cell.action_freqs[idx]!;
}

/**
 * Builds the 169-cell 13x13 Delta Matrix comparing Solution B minus Solution A.
 */
export function computeDeltaGrid(params: {
	snapA: NodeSnapshot | null;
	snapB: NodeSnapshot | null;
	analA: NodeAnalysisView | null;
	analB: NodeAnalysisView | null;
	alignment: ActionAlignmentResult;
	metric: DeltaMetric;
	actionKey: string;
	unitA: PayoffUnit;
	unitB: PayoffUnit;
	potRef: number;
}): DeltaGridResult {
	const { snapA, snapB, analA, analB, alignment, metric, actionKey, unitA, unitB, potRef } = params;
	const evComparable = unitA === unitB;
	const actionsA = snapA?.node.actions ?? [];
	const actionsB = snapB?.node.actions ?? [];

	const stratA = new Map<string, GridCellStrategy>();
	for (const c of snapA?.grid ?? []) stratA.set(c.label, c);
	const stratB = new Map<string, GridCellStrategy>();
	for (const c of snapB?.grid ?? []) stratB.set(c.label, c);

	const aAnalMap = new Map<string, GridCellAnalysis>();
	for (const c of analA?.grid ?? []) aAnalMap.set(c.label, c);
	const bAnalMap = new Map<string, GridCellAnalysis>();
	for (const c of analB?.grid ?? []) bAnalMap.set(c.label, c);

	const template = snapA?.grid.length === 169 ? snapA.grid : (snapB?.grid ?? []);

	const rawCells = template.map((tpl) => {
		const cA = stratA.get(tpl.label) ?? null;
		const cB = stratB.get(tpl.label) ?? null;
		const gA = aAnalMap.get(tpl.label) ?? null;
		const gB = bAnalMap.get(tpl.label) ?? null;

		const reachA = cA?.reach ?? 0;
		const reachB = cB?.reach ?? 0;
		const liveA = reachA > 0;
		const liveB = reachB > 0;
		const presence: DeltaGridCell['presence'] =
			liveA && liveB ? 'both' : liveA ? 'only_a' : liveB ? 'only_b' : 'empty';

		// Compute max |Δ freq| across all shared aligned actions (or aggregate aggression if no shared actions)
		let maxAbsFreqDelta: number | null = null;
		if (liveA && liveB && cA?.action_freqs && cB?.action_freqs) {
			if (alignment.sharedKeys.length > 0) {
				let best = 0;
				for (const item of alignment.aligned) {
					if (item.idxA !== null && item.idxB !== null) {
						const d = Math.abs(
							(cB.action_freqs[item.idxB] ?? 0) - (cA.action_freqs[item.idxA] ?? 0)
						);
						if (d > best) best = d;
					}
				}
				maxAbsFreqDelta = best;
			} else {
				const aggAVal = cellFreqForTarget(cA, actionsA, DELTA_ACTION_AGGRESSIVE, alignment, 'a');
				const aggBVal = cellFreqForTarget(cB, actionsB, DELTA_ACTION_AGGRESSIVE, alignment, 'b');
				if (aggAVal !== null && aggBVal !== null) {
					maxAbsFreqDelta = Math.abs(aggBVal - aggAVal);
				}
			}
		}

		let freqA: number | null = null;
		let freqB: number | null = null;
		let freqDelta: number | null = null;
		if (actionKey === DELTA_ACTION_MAX_ABS) {
			freqDelta = maxAbsFreqDelta;
		} else {
			freqA = cellFreqForTarget(cA, actionsA, actionKey, alignment, 'a');
			freqB = cellFreqForTarget(cB, actionsB, actionKey, alignment, 'b');
			if (freqA !== null && freqB !== null) {
				freqDelta = freqB - freqA;
			}
		}

		const evA = gA?.ev ?? null;
		const evB = gB?.ev ?? null;
		const evDelta = evComparable && evA !== null && evB !== null ? evB - evA : null;
		const evDeltaPctPot = evDelta !== null && potRef > 0 ? (100 * evDelta) / potRef : null;

		const equityA = gA?.equity ?? null;
		const equityB = gB?.equity ?? null;
		const equityDelta = equityA !== null && equityB !== null ? equityB - equityA : null;

		let metricValue: number | null = null;
		if (metric === 'freq') metricValue = freqDelta;
		else if (metric === 'ev') metricValue = evDelta;
		else if (metric === 'ev_pct') metricValue = evDeltaPctPot;
		else if (metric === 'equity') metricValue = equityDelta;

		return {
			row: tpl.row,
			col: tpl.col,
			label: tpl.label,
			presence,
			reachA,
			reachB,
			freqA,
			freqB,
			freqDelta,
			maxAbsFreqDelta,
			evA,
			evB,
			evDelta,
			evDeltaPctPot,
			equityA,
			equityB,
			equityDelta,
			metricValue
		};
	});

	let maxAbsMetric = 0;
	for (const c of rawCells) {
		if (c.metricValue !== null && Number.isFinite(c.metricValue)) {
			maxAbsMetric = Math.max(maxAbsMetric, Math.abs(c.metricValue));
		}
	}
	if (metric === 'freq' || metric === 'equity') {
		maxAbsMetric = Math.max(maxAbsMetric, 0.15);
	} else if (metric === 'ev_pct') {
		maxAbsMetric = Math.max(maxAbsMetric, 2.0);
	} else {
		maxAbsMetric = Math.max(maxAbsMetric, 0.1);
	}

	const cells: DeltaGridCell[] = rawCells.map((c) => {
		let fill: string = HEATMAP_STOPS.empty;
		let metricText = '';

		if (c.presence === 'only_a') {
			fill = HEATMAP_STOPS.neutral;
			metricText = 'A only';
		} else if (c.presence === 'only_b') {
			fill = HEATMAP_STOPS.neutral;
			metricText = 'B only';
		} else if (c.presence === 'both') {
			if (metric === 'freq') {
				if (actionKey === DELTA_ACTION_MAX_ABS) {
					fill = magnitudeHeatFill(c.metricValue, maxAbsMetric);
					metricText = c.metricValue !== null ? `Δ${Math.round(c.metricValue * 100)}%` : '—';
				} else {
					fill = deltaHeatFill(c.metricValue, maxAbsMetric, 0.005);
					if (c.metricValue !== null) {
						const pts = Math.round(c.metricValue * 100);
						metricText = `${pts > 0 ? '+' : ''}${pts}%`;
					} else {
						metricText = '—';
					}
				}
			} else if (metric === 'ev') {
				fill = deltaHeatFill(c.metricValue, maxAbsMetric, 0.005);
				if (c.metricValue !== null) {
					const sign = c.metricValue > 0 ? '+' : '';
					metricText = `${sign}${c.metricValue.toFixed(2)}`;
				} else {
					metricText = '—';
				}
			} else if (metric === 'ev_pct') {
				fill = deltaHeatFill(c.metricValue, maxAbsMetric, 0.05);
				if (c.metricValue !== null) {
					const sign = c.metricValue > 0 ? '+' : '';
					metricText = `${sign}${c.metricValue.toFixed(1)}%`;
				} else {
					metricText = '—';
				}
			} else if (metric === 'equity') {
				fill = deltaHeatFill(c.metricValue, maxAbsMetric, 0.002);
				if (c.metricValue !== null) {
					const pts = c.metricValue * 100;
					metricText = `${pts > 0 ? '+' : ''}${pts.toFixed(1)}%`;
				} else {
					metricText = '—';
				}
			}
		}

		return { ...c, metricText, fill };
	});

	let rangeFreqDelta: number | null;
	if (actionKey === DELTA_ACTION_AGGRESSIVE) {
		rangeFreqDelta = alignment.aggDelta;
	} else if (actionKey === DELTA_ACTION_MAX_ABS) {
		rangeFreqDelta =
			alignment.biggestShift?.delta !== null && alignment.biggestShift?.delta !== undefined
				? Math.abs(alignment.biggestShift.delta)
				: alignment.aggDelta !== null
					? Math.abs(alignment.aggDelta)
					: null;
	} else {
		rangeFreqDelta = alignment.aligned.find((a) => a.key === actionKey)?.delta ?? null;
	}

	const rangeEvA = analA?.range_summary.ev ?? null;
	const rangeEvB = analB?.range_summary.ev ?? null;
	const rangeEvDelta =
		evComparable && rangeEvA !== null && rangeEvB !== null ? rangeEvB - rangeEvA : null;
	const rangeEvDeltaPctPot =
		rangeEvDelta !== null && potRef > 0 ? (100 * rangeEvDelta) / potRef : null;

	const rangeEqA = analA?.range_summary.equity ?? null;
	const rangeEqB = analB?.range_summary.equity ?? null;
	const rangeEquityDelta = rangeEqA !== null && rangeEqB !== null ? rangeEqB - rangeEqA : null;

	return {
		cells,
		evComparable,
		maxAbsMetric,
		rangeFreqDelta,
		rangeEvDelta,
		rangeEvDeltaPctPot,
		rangeEquityDelta
	};
}

export interface ComboDeltaRow {
	cards: string;
	presence: 'both' | 'only_a' | 'only_b';
	reachA: number;
	reachB: number;
	evA: number | null;
	evB: number | null;
	evDelta: number | null;
	evDeltaPctPot: number | null;
	equityA: number | null;
	equityB: number | null;
	equityDelta: number | null;
	freqsA: number[] | null;
	freqsB: number[] | null;
	alignedDeltas: Array<{
		key: string;
		shortCode: string;
		label: string;
		freqA: number | null;
		freqB: number | null;
		delta: number | null;
		visual: ActionVisual;
	}>;
	maxAbsFreqDelta: number | null;
}

function extractComboStrategy(
	snap: NodeSnapshot | null,
	comboPos: number,
	numActions: number
): number[] | null {
	if (!snap?.strategy || numActions === 0 || comboPos < 0) return null;
	const n = snap.combos.length;
	const out: number[] = [];
	for (let a = 0; a < numActions; a += 1) {
		out.push(snap.strategy[a * n + comboPos] ?? 0);
	}
	return out;
}

/**
 * Joins every individual suit combo in `cellLabel` across Solution A and Solution B,
 * producing per-combo strategy shifts and EV/equity shifts.
 */
export function computeComboDeltas(params: {
	snapA: NodeSnapshot | null;
	snapB: NodeSnapshot | null;
	analA: NodeAnalysisView | null;
	analB: NodeAnalysisView | null;
	cellLabel: string;
	alignment: ActionAlignmentResult;
	unitA: PayoffUnit;
	unitB: PayoffUnit;
	potRef: number;
}): ComboDeltaRow[] {
	const { snapA, snapB, analA, analB, cellLabel, alignment, unitA, unitB, potRef } = params;
	const evComparable = unitA === unitB;
	const numActionsA = snapA?.node.actions?.length ?? 0;
	const numActionsB = snapB?.node.actions?.length ?? 0;

	const mapA = new Map<string, { entry: ComboEntry; pos: number }>();
	if (snapA) {
		snapA.combos.forEach((entry, pos) => {
			if (comboToGridLabel(entry.cards) === cellLabel) {
				mapA.set(entry.cards, { entry, pos });
			}
		});
	}

	const mapB = new Map<string, { entry: ComboEntry; pos: number }>();
	if (snapB) {
		snapB.combos.forEach((entry, pos) => {
			if (comboToGridLabel(entry.cards) === cellLabel) {
				mapB.set(entry.cards, { entry, pos });
			}
		});
	}

	const analMapA = new Map<string, ComboAnalysisEntry>();
	for (const c of analA?.combos ?? []) {
		if (comboToGridLabel(c.cards) === cellLabel) analMapA.set(c.cards, c);
	}
	const analMapB = new Map<string, ComboAnalysisEntry>();
	for (const c of analB?.combos ?? []) {
		if (comboToGridLabel(c.cards) === cellLabel) analMapB.set(c.cards, c);
	}

	const allCards = Array.from(new Set([...mapA.keys(), ...mapB.keys()])).sort();
	const rows: ComboDeltaRow[] = allCards.map((cards) => {
		const a = mapA.get(cards) ?? null;
		const b = mapB.get(cards) ?? null;
		const cAnalA = analMapA.get(cards) ?? null;
		const cAnalB = analMapB.get(cards) ?? null;

		const reachA = a?.entry.weight ?? 0;
		const reachB = b?.entry.weight ?? 0;
		const presence: ComboDeltaRow['presence'] = a && b ? 'both' : a ? 'only_a' : 'only_b';

		const freqsA = a ? extractComboStrategy(snapA, a.pos, numActionsA) : null;
		const freqsB = b ? extractComboStrategy(snapB, b.pos, numActionsB) : null;

		let maxAbsFreqDelta: number | null = null;
		const alignedDeltas = alignment.aligned.map((al) => {
			const fA = al.idxA !== null && freqsA ? (freqsA[al.idxA] ?? null) : null;
			const fB = al.idxB !== null && freqsB ? (freqsB[al.idxB] ?? null) : null;
			const d = fA !== null && fB !== null ? fB - fA : null;
			if (d !== null) {
				maxAbsFreqDelta =
					maxAbsFreqDelta === null ? Math.abs(d) : Math.max(maxAbsFreqDelta, Math.abs(d));
			}
			return {
				key: al.key,
				shortCode: al.shortCode,
				label: al.label,
				freqA: fA,
				freqB: fB,
				delta: d,
				visual: al.visual
			};
		});

		const evA = cAnalA?.ev ?? null;
		const evB = cAnalB?.ev ?? null;
		const evDelta = evComparable && evA !== null && evB !== null ? evB - evA : null;
		const evDeltaPctPot = evDelta !== null && potRef > 0 ? (100 * evDelta) / potRef : null;

		const equityA = cAnalA?.equity ?? null;
		const equityB = cAnalB?.equity ?? null;
		const equityDelta = equityA !== null && equityB !== null ? equityB - equityA : null;

		return {
			cards,
			presence,
			reachA,
			reachB,
			evA,
			evB,
			evDelta,
			evDeltaPctPot,
			equityA,
			equityB,
			equityDelta,
			freqsA,
			freqsB,
			alignedDeltas,
			maxAbsFreqDelta
		};
	});

	// Sort by largest frequency shift descending, then combined reach descending
	rows.sort((x, y) => {
		const dx = x.maxAbsFreqDelta ?? -1;
		const dy = y.maxAbsFreqDelta ?? -1;
		if (Math.abs(dy - dx) > 1e-6) return dy - dx;
		return y.reachA + y.reachB - (x.reachA + x.reachB);
	});

	return rows;
}

/**
 * Raw equity required to break even on a symmetric all-in flip at bubble factor `bf`:
 * `bf / (bf + 1)`. Returns `null` when `bf` is non-finite (e.g. seat already locks up every prize).
 */
export function requiredEquityFromBf(bf: number | null | undefined): number | null {
	if (bf === null || bf === undefined || !Number.isFinite(bf) || bf < 0) return null;
	return bf / (bf + 1);
}

/**
 * Extra equity required above ChipEV's 50.0% baseline on a symmetric all-in flip (`bf/(bf+1) - 0.5`).
 */
export function riskPremiumFromBf(bf: number | null | undefined): number | null {
	const req = requiredEquityFromBf(bf);
	return req === null ? null : req - 0.5;
}

export function formatBf(bf: number | null | undefined): string {
	if (bf === null || bf === undefined || !Number.isFinite(bf)) return '∞';
	return `${bf.toFixed(2)}×`;
}

export interface ConfigDiffItem {
	kind: 'board' | 'ranges' | 'pot_stack' | 'sizings' | 'rake' | 'locks' | 'icm';
	label: string;
	detail: string;
}

/**
 * Summarizes every solve-affecting configuration difference between Solution A and Solution B.
 */
export function summarizeConfigDiff(cfgA: SolveConfig, cfgB: SolveConfig): ConfigDiffItem[] {
	const diffs: ConfigDiffItem[] = [];
	const norm = (s: string) => s.trim().replace(/\s+/g, ' ');

	if (norm(cfgA.board).toLowerCase() !== norm(cfgB.board).toLowerCase()) {
		diffs.push({
			kind: 'board',
			label: 'Board',
			detail: `${cfgA.board} vs ${cfgB.board}`
		});
	}

	const oopDiff = norm(cfgA.oop_range) !== norm(cfgB.oop_range);
	const ipDiff = norm(cfgA.ip_range) !== norm(cfgB.ip_range);
	if (oopDiff || ipDiff) {
		const who = oopDiff && ipDiff ? 'OOP & IP' : oopDiff ? 'OOP' : 'IP';
		diffs.push({
			kind: 'ranges',
			label: `${who} Ranges`,
			detail: `Different ${who} starting ranges`
		});
	}

	if (
		Math.abs(cfgA.starting_pot - cfgB.starting_pot) > 1e-6 ||
		Math.abs(cfgA.effective_stack - cfgB.effective_stack) > 1e-6
	) {
		diffs.push({
			kind: 'pot_stack',
			label: 'Pot / Stack',
			detail: `Pot ${cfgA.starting_pot} / ${cfgA.effective_stack} vs ${cfgB.starting_pot} / ${cfgB.effective_stack}`
		});
	}

	const szA = JSON.stringify(cfgA.sizings ?? null);
	const szB = JSON.stringify(cfgB.sizings ?? null);
	if (
		szA !== szB ||
		(cfgA.allin_threshold ?? 67) !== (cfgB.allin_threshold ?? 67) ||
		(cfgA.raise_cap ?? 4) !== (cfgB.raise_cap ?? 4)
	) {
		diffs.push({
			kind: 'sizings',
			label: 'Bet Sizings',
			detail: 'Different bet/raise tree geometry'
		});
	}

	const rA = cfgA.rake?.percent ?? 0;
	const rB = cfgB.rake?.percent ?? 0;
	const cA = cfgA.rake?.cap ?? 0;
	const cB = cfgB.rake?.cap ?? 0;
	if (Math.abs(rA - rB) > 1e-6 || (rA > 0 && Math.abs(cA - cB) > 1e-6)) {
		diffs.push({
			kind: 'rake',
			label: 'Rake',
			detail: `${rA}% (cap ${cA}) vs ${rB}% (cap ${cB})`
		});
	}

	const lA = JSON.stringify(cfgA.locks ?? []);
	const lB = JSON.stringify(cfgB.locks ?? []);
	if (lA !== lB) {
		const nA = cfgA.locks?.length ?? 0;
		const nB = cfgB.locks?.length ?? 0;
		diffs.push({
			kind: 'locks',
			label: 'Node Locks',
			detail: `${nA} lock${nA === 1 ? '' : 's'} vs ${nB} lock${nB === 1 ? '' : 's'}`
		});
	}

	const tA = cfgA.tournament ?? null;
	const tB = cfgB.tournament ?? null;
	if (JSON.stringify(tA) !== JSON.stringify(tB)) {
		if (!tA && tB) {
			diffs.push({
				kind: 'icm',
				label: 'ChipEV vs ICM',
				detail: `ChipEV vs ${tB.stacks.length}-seat ICM (${tB.payouts.length} paid)`
			});
		} else if (tA && !tB) {
			diffs.push({
				kind: 'icm',
				label: 'ICM vs ChipEV',
				detail: `${tA.stacks.length}-seat ICM (${tA.payouts.length} paid) vs ChipEV`
			});
		} else if (tA && tB) {
			diffs.push({
				kind: 'icm',
				label: 'ICM Structure',
				detail: `${tA.stacks.length}s/${tA.payouts.length}p vs ${tB.stacks.length}s/${tB.payouts.length}p`
			});
		}
	}

	return diffs;
}

/**
 * Produces the exact ChipEV twin `SolveConfig` for any Tournament ICM spot
 * (identical board, ranges, pot, effective stack, sizings, locks, and iteration budget,
 * with `tournament` stripped).
 */
export function buildChipEvCompanionConfig(icmConfig: SolveConfig): SolveConfig {
	const copy = JSON.parse(JSON.stringify(icmConfig)) as SolveConfig;
	delete copy.tournament;
	return copy;
}

/**
 * Checks whether `candidateConfig` is the exact ChipEV twin of `icmConfig`
 * (same spot geometry/ranges/sizings/locks via normalized spot fingerprint once tournament is stripped).
 */
export function isChipEvCompanionConfig(
	icmConfig: SolveConfig,
	candidateConfig: SolveConfig
): boolean {
	if (!icmConfig.tournament || candidateConfig.tournament) return false;
	const expectedChip = buildChipEvCompanionConfig(icmConfig);
	if (computeSpotFingerprint(expectedChip) !== computeSpotFingerprint(candidateConfig)) {
		return false;
	}
	return JSON.stringify(expectedChip.locks ?? []) === JSON.stringify(candidateConfig.locks ?? []);
}
