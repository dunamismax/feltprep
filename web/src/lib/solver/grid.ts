/**
 * Pure 13x13 poker grid math, `combo_ev_weights` aggregation, WCAG 2.2 AA verified
 * action & heatmap color mapping, and tabular-numeral formatting helpers.
 */

import { RANKS, SUIT_COLORS, type SuitCode } from '#lib/art/manifest.ts';
import type {
	ActionView,
	ComboAnalysisEntry,
	DrawFlags,
	MadeHandCategory,
	PayoffUnit
} from './api-types.ts';

export type GridOverlay = 'strategy' | 'ev' | 'regret' | 'equity' | 'eqr';

export const OVERLAY_TABS: ReadonlyArray<{
	id: GridOverlay;
	label: string;
	shortcut: string;
}> = [
	{ id: 'strategy', label: 'Strategy', shortcut: 'S' },
	{ id: 'ev', label: 'EV', shortcut: 'E' },
	{ id: 'regret', label: 'EV Loss', shortcut: 'R' },
	{ id: 'equity', label: 'Equity', shortcut: 'Q' },
	{ id: 'eqr', label: 'EQR', shortcut: 'W' }
];

export const ACTION_COLORS = {
	fold: { bg: '#334e6e', ink: '#f0f6fc', pillClass: 'fp-pill-fold' },
	check: { bg: '#196b42', ink: '#f2fcf6', pillClass: 'fp-pill-check' },
	call: { bg: '#1d6f5c', ink: '#f0fdf9', pillClass: 'fp-pill-call' },
	bet1: { bg: '#9c4a08', ink: '#fffaf0', pillClass: 'fp-pill-bet-1' },
	bet2: { bg: '#b41d1d', ink: '#fff5f5', pillClass: 'fp-pill-bet-2' },
	raise: { bg: '#7e1c87', ink: '#fdf4ff', pillClass: 'fp-pill-raise' },
	allin: { bg: '#981539', ink: '#fff1f2', pillClass: 'fp-pill-allin' }
} as const;

export interface ActionVisual {
	bg: string;
	ink: string;
	pillClass: string;
}

/**
 * Maps a legal node action to its verified WCAG 2.2 AA FeltPrep action hue.
 * When multiple bet sizes exist at the same node, smaller bets take amber (`bet-1`)
 * and larger bets take crimson (`bet-2`).
 */
export function actionVisual(action: ActionView, allActions: readonly ActionView[]): ActionVisual {
	switch (action.label) {
		case 'fold':
			return ACTION_COLORS.fold;
		case 'check':
			return ACTION_COLORS.check;
		case 'call':
			return ACTION_COLORS.call;
		case 'raise':
			return ACTION_COLORS.raise;
		case 'allin':
			return ACTION_COLORS.allin;
		case 'bet': {
			const bets = allActions.filter((a) => a.label === 'bet');
			if (bets.length <= 1) {
				const pct = action.percent_of_pot ?? 0;
				return pct >= 60 ? ACTION_COLORS.bet2 : ACTION_COLORS.bet1;
			}
			const idx = bets.findIndex((b) => b.child === action.child);
			return idx >= Math.ceil(bets.length / 2) ? ACTION_COLORS.bet2 : ACTION_COLORS.bet1;
		}
	}
}

export function rankIndex(rankChar: string): number {
	return RANKS.indexOf(rankChar.toUpperCase() as (typeof RANKS)[number]);
}

export function gridLabel(row: number, col: number): string {
	const r1 = RANKS[row] ?? '?';
	const r2 = RANKS[col] ?? '?';
	if (row === col) return `${r1}${r2}`;
	if (row < col) return `${r1}${r2}s`;
	return `${r2}${r1}o`;
}

export function splitComboCards(cards: string): [string, string] {
	return [cards.slice(0, 2), cards.slice(2, 4)];
}

export function comboToGridLabel(cards: string): string {
	const [c1, c2] = splitComboCards(cards);
	const i1 = rankIndex(c1[0] ?? '');
	const i2 = rankIndex(c2[0] ?? '');
	if (i1 < 0 || i2 < 0) return cards;
	if (i1 === i2) return `${RANKS[i1]}${RANKS[i2]}`;
	const hi = Math.min(i1, i2);
	const lo = Math.max(i1, i2);
	const suited = c1[1]?.toLowerCase() === c2[1]?.toLowerCase();
	return suited ? `${RANKS[hi]}${RANKS[lo]}s` : `${RANKS[hi]}${RANKS[lo]}o`;
}

export function cardSuit(card: string): SuitCode {
	const s = card[1]?.toLowerCase();
	if (s === 'c' || s === 'd' || s === 'h' || s === 's') return s;
	return 's';
}

export function cardRank(card: string): string {
	return (card[0] ?? '?').toUpperCase();
}

export function suitSymbol(suit: SuitCode): string {
	switch (suit) {
		case 's':
			return '♠';
		case 'h':
			return '♥';
		case 'd':
			return '♦';
		case 'c':
			return '♣';
	}
}

export function suitColor(suit: SuitCode): string {
	return SUIT_COLORS[suit];
}

export function suitCssClass(suit: SuitCode): string {
	switch (suit) {
		case 's':
			return 'fp-suit-s';
		case 'h':
			return 'fp-suit-h';
		case 'd':
			return 'fp-suit-d';
		case 'c':
			return 'fp-suit-c';
	}
}

export interface AggregatedCellMetrics {
	label: string;
	comboCount: number;
	totalReach: number;
	totalEvWeight: number;
	ev: number | null;
	evRegret: number | null;
	equity: number | null;
	eqr: number | null;
}

/**
 * Aggregates per-combo analytics for one 13x13 cell strictly using `combo.ev_weight`
 * (`reach * compatible_opponent_mass`), NEVER bare `reach`.
 *
 * Returns `null` (never `0.0`) for any metric when total `ev_weight === 0` or all
 * contributing combo values are undefined (`null`).
 */
export function aggregateCellByEvWeight(
	combos: readonly ComboAnalysisEntry[],
	cellLabel: string
): AggregatedCellMetrics {
	let comboCount = 0;
	let totalReach = 0;
	let totalEvWeight = 0;

	let evNum = 0;
	let evDen = 0;
	let regretNum = 0;
	let regretDen = 0;
	let eqNum = 0;
	let eqDen = 0;
	let eqrNum = 0;
	let eqrDen = 0;

	for (const combo of combos) {
		if (comboToGridLabel(combo.cards) !== cellLabel) continue;
		comboCount += 1;
		totalReach += combo.reach;
		const w = combo.ev_weight;
		totalEvWeight += w;
		if (w <= 0) continue;

		if (combo.ev !== null && Number.isFinite(combo.ev)) {
			evNum += w * combo.ev;
			evDen += w;
		}
		if (combo.ev_regret !== null && Number.isFinite(combo.ev_regret)) {
			regretNum += w * combo.ev_regret;
			regretDen += w;
		}
		if (combo.equity !== null && Number.isFinite(combo.equity)) {
			eqNum += w * combo.equity;
			eqDen += w;
		}
		if (combo.eqr !== null && Number.isFinite(combo.eqr)) {
			eqrNum += w * combo.eqr;
			eqrDen += w;
		}
	}

	return {
		label: cellLabel,
		comboCount,
		totalReach,
		totalEvWeight,
		ev: evDen > 0 ? evNum / evDen : null,
		evRegret: regretDen > 0 ? regretNum / regretDen : null,
		equity: eqDen > 0 ? eqNum / eqDen : null,
		eqr: eqrDen > 0 ? eqrNum / eqrDen : null
	};
}

/**
 * Verified dark-studio heatmap palettes. Every fill color maintains >= 4.5:1 WCAG 2.2 AA
 * contrast against `--color-ink-primary` (`#f3f5f8`) so overlaid cell labels never fail axe.
 */
export const HEATMAP_STOPS = {
	empty: '#10141b',
	neutral: '#1e293b',
	evPos: ['#15493a', '#145a40', '#126b44', '#0f7a49'] as const,
	evNeg: ['#4e222a', '#68212b', '#811e2b', '#9a1b2a'] as const,
	regret: ['#1b2a38', '#4c3a14', '#743710', '#8f1f24'] as const,
	equity: ['#2d2846', '#1f3b5c', '#185468', '#146b57', '#137749'] as const,
	eqr: ['#5c2434', '#383052', '#1e3c5c', '#165a52', '#12734b'] as const
} as const;

function pickStop(stops: readonly string[], t: number): string {
	const clamped = Math.max(0, Math.min(1, t));
	const idx = Math.min(stops.length - 1, Math.floor(clamped * stops.length));
	return stops[idx] ?? stops[0] ?? HEATMAP_STOPS.neutral;
}

export function evHeatFill(ev: number | null, maxAbsEv: number): string {
	if (ev === null || !Number.isFinite(ev)) return HEATMAP_STOPS.empty;
	const scale = Math.max(maxAbsEv, 0.01);
	const norm = Math.abs(ev) / scale;
	if (norm < 0.04) return HEATMAP_STOPS.neutral;
	return ev >= 0 ? pickStop(HEATMAP_STOPS.evPos, norm) : pickStop(HEATMAP_STOPS.evNeg, norm);
}

export function regretHeatFill(regret: number | null, pot: number): string {
	if (regret === null || !Number.isFinite(regret)) return HEATMAP_STOPS.empty;
	const pctOfPot = pot > 0 ? Math.max(0, regret) / pot : 0;
	if (pctOfPot < 0.002) return HEATMAP_STOPS.regret[0];
	// Scale so >= 5% pot EV loss saturates the top bucket
	return pickStop(HEATMAP_STOPS.regret, Math.min(1, pctOfPot / 0.05));
}

export function equityHeatFill(equity: number | null): string {
	if (equity === null || !Number.isFinite(equity)) return HEATMAP_STOPS.empty;
	return pickStop(HEATMAP_STOPS.equity, equity);
}

export function eqrHeatFill(eqr: number | null): string {
	if (eqr === null || !Number.isFinite(eqr)) return HEATMAP_STOPS.empty;
	// Center around 1.0 (0.4 .. 1.6)
	const t = (eqr - 0.4) / 1.2;
	return pickStop(HEATMAP_STOPS.eqr, t);
}

export function runoutShiftFill(evDelta: number | null, maxAbsDelta: number): string {
	if (evDelta === null || !Number.isFinite(evDelta)) return HEATMAP_STOPS.empty;
	const scale = Math.max(maxAbsDelta, 0.01);
	const norm = Math.abs(evDelta) / scale;
	if (norm < 0.08) return HEATMAP_STOPS.neutral;
	return evDelta >= 0 ? pickStop(HEATMAP_STOPS.evPos, norm) : pickStop(HEATMAP_STOPS.evNeg, norm);
}

export function formatPct(fraction: number | null | undefined, decimals = 1): string {
	if (fraction === null || fraction === undefined || !Number.isFinite(fraction)) return '—';
	return `${(fraction * 100).toFixed(decimals)}%`;
}

export function formatNumber(value: number | null | undefined, decimals = 2): string {
	if (value === null || value === undefined || !Number.isFinite(value)) return '—';
	return value.toFixed(decimals);
}

export function formatSigned(value: number | null | undefined, decimals = 2): string {
	if (value === null || value === undefined || !Number.isFinite(value)) return '—';
	const sign = value > 0 ? '+' : '';
	return `${sign}${value.toFixed(decimals)}`;
}

export function formatEvShort(value: number | null | undefined): string {
	if (value === null || value === undefined || !Number.isFinite(value)) return '—';
	const sign = value > 0 ? '+' : '';
	const abs = Math.abs(value);
	if (abs >= 100) return `${sign}${value.toFixed(0)}`;
	if (abs >= 10) return `${sign}${value.toFixed(1)}`;
	return `${sign}${value.toFixed(2)}`;
}

export function formatUnitSuffix(unit: PayoffUnit): string {
	return unit === 'cste' ? 'cste' : 'bb';
}

export function formatEqr(eqr: number | null | undefined): string {
	if (eqr === null || eqr === undefined || !Number.isFinite(eqr)) return '—';
	return `${(eqr * 100).toFixed(0)}%`;
}

export function formatBytes(bytes: number): string {
	if (!Number.isFinite(bytes) || bytes < 0) return '0 B';
	if (bytes < 1024) return `${Math.round(bytes)} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
	if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
	return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

export function formatDurationMs(ms: number): string {
	if (!Number.isFinite(ms) || ms < 0) return '0.0s';
	if (ms < 1000) return `${Math.round(ms)} ms`;
	const secs = ms / 1000;
	if (secs < 60) return `${secs.toFixed(1)}s`;
	const mins = Math.floor(secs / 60);
	const rem = secs % 60;
	return `${mins}m ${rem.toFixed(0).padStart(2, '0')}s`;
}

export function formatDateShort(iso: string): string {
	const dt = new Date(iso);
	if (Number.isNaN(dt.getTime())) return iso;
	return dt.toLocaleDateString('en-US', {
		month: 'short',
		day: 'numeric',
		year: 'numeric'
	});
}

const MADE_LABELS: Record<MadeHandCategory, string> = {
	straight_flush: 'Straight Flush',
	quads: 'Quads',
	full_house: 'Full House',
	flush: 'Flush',
	straight: 'Straight',
	set: 'Set',
	trips: 'Trips',
	two_pair: 'Two Pair',
	overpair: 'Overpair',
	top_pair: 'Top Pair',
	second_pair: 'Second Pair',
	weak_pair: 'Weak Pair',
	ace_high: 'Ace High',
	high_card: 'High Card'
};

export function madeCategoryLabel(made: MadeHandCategory): string {
	return MADE_LABELS[made] ?? made;
}

export function drawTagList(draws: DrawFlags): string[] {
	const out: string[] = [];
	if (draws.combo_draw) {
		out.push('Combo Draw');
	} else {
		if (draws.flush_draw) out.push('Flush Draw');
		if (draws.oesd) out.push('OESD');
		if (draws.gutshot) out.push('Gutshot');
	}
	if (draws.backdoor_flush_draw && !draws.flush_draw) {
		out.push('BDFD');
	}
	return out;
}

export function playerLabel(player: 0 | 1): 'OOP' | 'IP' {
	return player === 0 ? 'OOP' : 'IP';
}

export function streetLabel(street: string): string {
	if (!street) return '';
	return street[0]!.toUpperCase() + street.slice(1);
}

export function formatActionText(text: string): string {
	if (!text) return '';
	return text[0]!.toUpperCase() + text.slice(1);
}
