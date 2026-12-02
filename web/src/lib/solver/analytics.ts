/**
 * Pure analytics helpers for Hand-Category Breakdown, Range-vs-Range Equity Distribution,
 * Equity vs EQR realization scatter/summary, and Blocker Impact ranking (`P3.4`).
 *
 * Respects FeltPrep invariants:
 * - Never fabricates `0.0` for undefined (`null`) EV, equity, EQR, or action frequencies.
 * - Uses `combo_ev_weights` (`ev_weight`) for equity-distribution weighting whenever positive.
 */

import { RANKS, type SuitCode } from '#lib/art/manifest.ts';
import type {
	BlockerImpactView,
	CardBlockerImpact,
	CategoryBucketView,
	ComboAnalysisEntry,
	ComboBlockerImpact,
	MadeHandCategory,
	NodeAnalysisView
} from './api-types.ts';
import { comboToGridLabel, HEATMAP_STOPS } from './grid.ts';

export type CategoryKind = 'made' | 'draw';

export interface ActiveCategoryFilter {
	kind: CategoryKind;
	key: string;
	label: string;
}

export interface CategoryMeta {
	key: string;
	label: string;
	shortLabel: string;
}

export const MADE_CATEGORY_ORDER: readonly CategoryMeta[] = [
	{ key: 'straight_flush', label: 'Straight Flush', shortLabel: 'Str Flush' },
	{ key: 'quads', label: 'Quads', shortLabel: 'Quads' },
	{ key: 'full_house', label: 'Full House', shortLabel: 'Full House' },
	{ key: 'flush', label: 'Flush', shortLabel: 'Flush' },
	{ key: 'straight', label: 'Straight', shortLabel: 'Straight' },
	{ key: 'set', label: 'Set', shortLabel: 'Set' },
	{ key: 'trips', label: 'Trips', shortLabel: 'Trips' },
	{ key: 'two_pair', label: 'Two Pair', shortLabel: 'Two Pair' },
	{ key: 'overpair', label: 'Overpair', shortLabel: 'Overpair' },
	{ key: 'top_pair', label: 'Top Pair', shortLabel: 'Top Pair' },
	{ key: 'second_pair', label: 'Middle / 2nd Pair', shortLabel: 'Mid Pair' },
	{ key: 'weak_pair', label: 'Weak Pair', shortLabel: 'Weak Pair' },
	{ key: 'ace_high', label: 'Ace High', shortLabel: 'Ace High' },
	{ key: 'high_card', label: 'High Card / Air', shortLabel: 'High Card' }
] as const;

export const DRAW_CATEGORY_ORDER: readonly CategoryMeta[] = [
	{ key: 'combo_draw', label: 'Combo Draw', shortLabel: 'Combo Draw' },
	{ key: 'flush_draw', label: 'Flush Draw', shortLabel: 'Flush Draw' },
	{ key: 'oesd', label: 'OESD', shortLabel: 'OESD' },
	{ key: 'gutshot', label: 'Gutshot', shortLabel: 'Gutshot' },
	{ key: 'backdoor_flush_draw', label: 'Backdoor FD', shortLabel: 'BDFD' }
] as const;

export interface AlignedCategoryRow {
	kind: CategoryKind;
	key: string;
	label: string;
	shortLabel: string;
	oop: CategoryBucketView | null;
	ip: CategoryBucketView | null;
	viewed: CategoryBucketView | null;
	/** OOP share minus IP share (`oop.range_pct - ip.range_pct`). */
	shareDelta: number;
}

/**
 * Merges OOP and IP hand-category breakdowns into canonical poker strength order,
 * preserving only categories present in at least one player's range.
 */
export function buildAlignedCategoryRows(
	oopAnalysis: NodeAnalysisView | null,
	ipAnalysis: NodeAnalysisView | null,
	viewedPlayer: 0 | 1,
	kind: CategoryKind
): AlignedCategoryRow[] {
	const order = kind === 'made' ? MADE_CATEGORY_ORDER : DRAW_CATEGORY_ORDER;
	const oopList =
		kind === 'made'
			? (oopAnalysis?.hand_categories.made ?? [])
			: (oopAnalysis?.hand_categories.draws ?? []);
	const ipList =
		kind === 'made'
			? (ipAnalysis?.hand_categories.made ?? [])
			: (ipAnalysis?.hand_categories.draws ?? []);

	const oopMap = new Map<string, CategoryBucketView>();
	for (const b of oopList) oopMap.set(b.key, b);
	const ipMap = new Map<string, CategoryBucketView>();
	for (const b of ipList) ipMap.set(b.key, b);

	const rows: AlignedCategoryRow[] = [];
	for (const meta of order) {
		const oop = oopMap.get(meta.key) ?? null;
		const ip = ipMap.get(meta.key) ?? null;
		if (!oop && !ip) continue;
		const oopShare = oop?.range_pct ?? 0;
		const ipShare = ip?.range_pct ?? 0;
		if (
			oopShare <= 0 &&
			ipShare <= 0 &&
			(oop?.combo_count ?? 0) === 0 &&
			(ip?.combo_count ?? 0) === 0
		) {
			continue;
		}
		rows.push({
			kind,
			key: meta.key,
			label: meta.label,
			shortLabel: meta.shortLabel,
			oop,
			ip,
			viewed: viewedPlayer === 0 ? oop : ip,
			shareDelta: oopShare - ipShare
		});
	}
	return rows;
}

/** Tests whether a single analyzed combo matches a made-hand or draw category key. */
export function comboMatchesCategory(
	combo: ComboAnalysisEntry,
	kind: CategoryKind,
	key: string
): boolean {
	if (kind === 'made') {
		return combo.category.made === (key as MadeHandCategory);
	}
	const d = combo.category.draws;
	switch (key) {
		case 'combo_draw':
			return d.combo_draw;
		case 'flush_draw':
			return d.flush_draw;
		case 'oesd':
			return d.oesd;
		case 'gutshot':
			return d.gutshot;
		case 'backdoor_flush_draw':
			return d.backdoor_flush_draw;
		default:
			return false;
	}
}

export interface CategoryGridFilterResult {
	handLabels: Set<string>;
	comboIndices: Set<number>;
	matchingComboCount: number;
	matchingReach: number;
	totalReach: number;
	rangePct: number;
}

/**
 * Resolves the exact set of 13×13 grid cells and suit combo indices matching a selected
 * made-hand or draw bucket for the viewed player's current node analysis.
 */
export function buildCategoryGridFilter(
	analysis: NodeAnalysisView | null,
	filter: ActiveCategoryFilter | null
): CategoryGridFilterResult | null {
	if (!analysis || !filter) return null;
	const handLabels = new Set<string>();
	const comboIndices = new Set<number>();
	let matchingComboCount = 0;
	let matchingReach = 0;
	let totalReach = 0;

	for (const combo of analysis.combos) {
		totalReach += combo.reach;
		if (comboMatchesCategory(combo, filter.kind, filter.key)) {
			comboIndices.add(combo.index);
			if (combo.reach > 0) {
				handLabels.add(comboToGridLabel(combo.cards));
				matchingComboCount += 1;
				matchingReach += combo.reach;
			}
		}
	}

	return {
		handLabels,
		comboIndices,
		matchingComboCount,
		matchingReach,
		totalReach,
		rangePct: totalReach > 0 ? matchingReach / totalReach : 0
	};
}

// =====================================================================================
// Range-vs-Range Equity Distribution & Equity vs EQR Scatter
// =====================================================================================

export interface EquityCurvePoint {
	/** Cumulative percentile in `[0, 1]` from weakest (`0`) to nuts (`1`). */
	percentile: number;
	/** Showdown equity in `[0, 1]`. */
	equity: number;
	/** Representative combo at this percentile. */
	sampleCards: string;
}

export interface EquityDistributionSummary {
	points: EquityCurvePoint[];
	meanEquity: number | null;
	p25: number | null;
	p50: number | null;
	p75: number | null;
	p90: number | null;
	/** Fraction of range with showdown equity >= 80% (nut advantage indicator). */
	nutShare80: number;
	/** Average equity of the top 15% strongest combos in range. */
	top15AvgEquity: number | null;
	/** Fraction of range with showdown equity <= 20% (air / bluff tail). */
	airShare20: number;
	/** Fraction of range at extremes (<= 25% or >= 75% equity): measures range polarity. */
	polarityShare: number;
	/** Fraction of range in condensed middle (35%..=65% equity). */
	condensedShare: number;
	totalWeight: number;
}

/**
 * Computes a weighted cumulative sorted equity distribution (0% weakest → 100% nuts)
 * and nut-advantage / polarity summary metrics from `NodeAnalysisView`.
 */
export function buildEquityDistribution(
	analysis: NodeAnalysisView | null,
	sampleCount = 64
): EquityDistributionSummary {
	const empty: EquityDistributionSummary = {
		points: [],
		meanEquity: analysis?.range_summary.equity ?? null,
		p25: null,
		p50: null,
		p75: null,
		p90: null,
		nutShare80: 0,
		top15AvgEquity: null,
		airShare20: 0,
		polarityShare: 0,
		condensedShare: 0,
		totalWeight: 0
	};
	if (!analysis || analysis.combos.length === 0) return empty;

	const useEvWeights = analysis.range_summary.total_ev_weight > 0;
	const entries: Array<{ eq: number; w: number; cards: string }> = [];
	let totalWeight = 0;

	for (const c of analysis.combos) {
		if (c.equity === null || !Number.isFinite(c.equity)) continue;
		const w = useEvWeights ? c.ev_weight : c.reach;
		if (w <= 0) continue;
		entries.push({ eq: Math.max(0, Math.min(1, c.equity)), w, cards: c.cards });
		totalWeight += w;
	}

	if (entries.length === 0 || totalWeight <= 0) return empty;
	entries.sort((a, b) => a.eq - b.eq || a.cards.localeCompare(b.cards));

	let nutW = 0;
	let airW = 0;
	let extremeW = 0;
	let condensedW = 0;
	let weightedEqSum = 0;

	const cum: Array<{ endPct: number; startPct: number; eq: number; cards: string; w: number }> = [];
	let acc = 0;
	for (const e of entries) {
		const startPct = acc / totalWeight;
		acc += e.w;
		const endPct = acc / totalWeight;
		cum.push({ startPct, endPct, eq: e.eq, cards: e.cards, w: e.w });
		weightedEqSum += e.eq * e.w;
		if (e.eq >= 0.8) nutW += e.w;
		if (e.eq <= 0.2) airW += e.w;
		if (e.eq <= 0.25 || e.eq >= 0.75) extremeW += e.w;
		if (e.eq >= 0.35 && e.eq <= 0.65) condensedW += e.w;
	}

	const sampleAt = (p: number): { equity: number; sampleCards: string } => {
		const target = Math.max(0, Math.min(1, p));
		// Binary search for first interval with endPct >= target
		let lo = 0;
		let hi = cum.length - 1;
		while (lo < hi) {
			const mid = (lo + hi) >> 1;
			if (cum[mid]!.endPct < target) lo = mid + 1;
			else hi = mid;
		}
		const item = cum[lo]!;
		return { equity: item.eq, sampleCards: item.cards };
	};

	const steps = Math.max(8, sampleCount);
	const points: EquityCurvePoint[] = [];
	for (let s = 0; s <= steps; s += 1) {
		const pct = s / steps;
		const hit = sampleAt(pct);
		points.push({ percentile: pct, equity: hit.equity, sampleCards: hit.sampleCards });
	}

	// Top 15% average equity (percentile 0.85..1.0)
	let top15Num = 0;
	let top15Den = 0;
	for (const seg of cum) {
		if (seg.endPct <= 0.85) continue;
		const overlap = Math.min(1, seg.endPct) - Math.max(0.85, seg.startPct);
		if (overlap > 0) {
			top15Num += seg.eq * overlap;
			top15Den += overlap;
		}
	}

	return {
		points,
		meanEquity: analysis.range_summary.equity ?? weightedEqSum / totalWeight,
		p25: sampleAt(0.25).equity,
		p50: sampleAt(0.5).equity,
		p75: sampleAt(0.75).equity,
		p90: sampleAt(0.9).equity,
		nutShare80: nutW / totalWeight,
		top15AvgEquity: top15Den > 0 ? top15Num / top15Den : null,
		airShare20: airW / totalWeight,
		polarityShare: extremeW / totalWeight,
		condensedShare: condensedW / totalWeight,
		totalWeight
	};
}

export type RealizationTier = 'over' | 'par' | 'under';

export interface EqrScatterPoint {
	label: string;
	equity: number;
	eqr: number;
	/** EQR clamped to `[0, maxEqrPlot]` for clean SVG plotting. */
	eqrClamped: number;
	clampedHigh: boolean;
	reach: number;
	ev: number | null;
	tier: RealizationTier;
	dominantMade: string;
}

export interface EqrScatterSummary {
	points: EqrScatterPoint[];
	overRealizers: EqrScatterPoint[];
	underRealizers: EqrScatterPoint[];
	overCount: number;
	parCount: number;
	underCount: number;
	maxEqrPlot: number;
}

const MADE_LABEL_MAP = new Map(MADE_CATEGORY_ORDER.map((m) => [m.key, m.shortLabel]));

/**
 * Builds 13×13 hand-class Equity vs EQR scatter points and ranked Over-Realizer /
 * Under-Realizer lists from `NodeAnalysisView`.
 */
export function buildEqrScatter(
	analysis: NodeAnalysisView | null,
	maxEqrPlot = 2.0
): EqrScatterSummary {
	const empty: EqrScatterSummary = {
		points: [],
		overRealizers: [],
		underRealizers: [],
		overCount: 0,
		parCount: 0,
		underCount: 0,
		maxEqrPlot
	};
	if (!analysis || analysis.payoff_unit === 'cste') return empty;

	// Determine dominant made category per 13×13 cell by reach
	const cellMadeReach = new Map<string, Map<string, number>>();
	for (const combo of analysis.combos) {
		if (combo.reach <= 0) continue;
		const label = comboToGridLabel(combo.cards);
		let byMade = cellMadeReach.get(label);
		if (!byMade) {
			byMade = new Map();
			cellMadeReach.set(label, byMade);
		}
		byMade.set(combo.category.made, (byMade.get(combo.category.made) ?? 0) + combo.reach);
	}

	const points: EqrScatterPoint[] = [];
	let overCount = 0;
	let parCount = 0;
	let underCount = 0;

	for (const cell of analysis.grid) {
		if (cell.reach <= 0) continue;
		if (
			cell.equity === null ||
			cell.eqr === null ||
			!Number.isFinite(cell.equity) ||
			!Number.isFinite(cell.eqr)
		) {
			continue;
		}
		const tier: RealizationTier = cell.eqr >= 1.1 ? 'over' : cell.eqr <= 0.9 ? 'under' : 'par';
		if (tier === 'over') overCount += 1;
		else if (tier === 'under') underCount += 1;
		else parCount += 1;

		let dominantKey = 'high_card';
		let bestR = -1;
		const byMade = cellMadeReach.get(cell.label);
		if (byMade) {
			for (const [k, r] of byMade.entries()) {
				if (r > bestR) {
					bestR = r;
					dominantKey = k;
				}
			}
		}

		points.push({
			label: cell.label,
			equity: Math.max(0, Math.min(1, cell.equity)),
			eqr: cell.eqr,
			eqrClamped: Math.max(0, Math.min(maxEqrPlot, cell.eqr)),
			clampedHigh: cell.eqr > maxEqrPlot,
			reach: cell.reach,
			ev: cell.ev,
			tier,
			dominantMade: MADE_LABEL_MAP.get(dominantKey) ?? dominantKey
		});
	}

	const overRealizers = points
		.filter((p) => p.tier === 'over' && p.equity >= 0.05)
		.sort((a, b) => (b.eqr - 1) * Math.sqrt(b.reach) - (a.eqr - 1) * Math.sqrt(a.reach))
		.slice(0, 6);

	const underRealizers = points
		.filter((p) => p.tier === 'under' && p.equity >= 0.05)
		.sort((a, b) => (1 - b.eqr) * Math.sqrt(b.reach) - (1 - a.eqr) * Math.sqrt(a.reach))
		.slice(0, 6);

	return {
		points,
		overRealizers,
		underRealizers,
		overCount,
		parCount,
		underCount,
		maxEqrPlot
	};
}

// =====================================================================================
// Blocker Impact Ranking & 52-Card Deck Ordering
// =====================================================================================

export type BlockerRankMetric = { kind: 'action'; actionIndex: number } | { kind: 'score' };

export interface RankedBlockerItem {
	combo: ComboBlockerImpact;
	handLabel: string;
	metricValue: number;
}

export interface BlockerRankingResult {
	topBlockers: RankedBlockerItem[];
	topUnblockers: RankedBlockerItem[];
	totalRanked: number;
}

/**
 * Ranks reaching hero combos (`reach > 0`) into Top Blockers (highest positive shift)
 * and Top Unblockers (most negative shift) by either an opponent action-frequency delta
 * or net Value−Bluff `blocker_score`.
 */
export function rankBlockerCombos(
	impact: BlockerImpactView | null,
	metric: BlockerRankMetric,
	limit = 8
): BlockerRankingResult {
	if (!impact || impact.combos.length === 0) {
		return { topBlockers: [], topUnblockers: [], totalRanked: 0 };
	}

	const scored: RankedBlockerItem[] = [];
	for (const combo of impact.combos) {
		if (combo.reach <= 0) continue;
		const val: number | null =
			metric.kind === 'score'
				? Number.isFinite(combo.blocker_score)
					? combo.blocker_score
					: null
				: (() => {
						const d = combo.action_freq_deltas?.[metric.actionIndex];
						return d !== undefined && Number.isFinite(d) ? d : null;
					})();
		if (val === null) continue;
		scored.push({
			combo,
			handLabel: comboToGridLabel(combo.cards),
			metricValue: val
		});
	}

	scored.sort((a, b) => b.metricValue - a.metricValue || b.combo.reach - a.combo.reach);
	const topBlockers = scored.slice(0, limit);
	const topUnblockers = [...scored].reverse().slice(0, limit);

	return {
		topBlockers,
		topUnblockers,
		totalRanked: scored.length
	};
}

const SUIT_ROW_ORDER: readonly SuitCode[] = ['s', 'h', 'd', 'c'];

export interface DeckCardRow {
	suit: SuitCode;
	cards: CardBlockerImpact[];
}

/**
 * Organizes the 52 `CardBlockerImpact` entries into a standard 4×13 matrix
 * (rows: spades, hearts, diamonds, clubs; columns: A..2) for single-card blocker inspection.
 */
export function organizeBlockerDeck(cards: readonly CardBlockerImpact[]): DeckCardRow[] {
	const byCode = new Map<string, CardBlockerImpact>();
	for (const c of cards) {
		byCode.set(c.card.toLowerCase(), c);
	}
	return SUIT_ROW_ORDER.map((suit) => ({
		suit,
		cards: RANKS.map((rank) => {
			const code = `${rank}${suit}`;
			return (
				byCode.get(code.toLowerCase()) ?? {
					card: code,
					live: false,
					blocked_range_pct: 0,
					blocked_value_pct: 0,
					blocked_bluff_pct: 0,
					blocker_score: 0,
					action_freqs: null,
					action_freq_deltas: null
				}
			);
		})
	}));
}

/**
 * Returns a WCAG 2.2 AA dark-studio background fill for a signed blocker shift
 * (`delta` in `[-maxAbs, +maxAbs]`) so white/primary text stays >= 4.5:1 contrast.
 */
export function blockerShiftFill(delta: number | null | undefined, maxAbs: number): string {
	if (delta === null || delta === undefined || !Number.isFinite(delta)) {
		return HEATMAP_STOPS.empty;
	}
	const scale = Math.max(maxAbs, 0.01);
	const norm = Math.abs(delta) / scale;
	if (norm < 0.08) return HEATMAP_STOPS.neutral;
	const stops = delta >= 0 ? HEATMAP_STOPS.evPos : HEATMAP_STOPS.evNeg;
	const idx = Math.min(stops.length - 1, Math.floor(Math.min(1, norm) * stops.length));
	return stops[idx] ?? HEATMAP_STOPS.neutral;
}

export function formatSignedPct(delta: number | null | undefined, decimals = 1): string {
	if (delta === null || delta === undefined || !Number.isFinite(delta)) return '—';
	const pct = delta * 100;
	const sign = pct > 0.0001 ? '+' : '';
	return `${sign}${pct.toFixed(decimals)}%`;
}
