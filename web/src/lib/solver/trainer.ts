/**
 * Pure Trainer / Practice Drill helpers: EV-loss grade metadata, session scoreboard
 * accumulators, recent-hand exclusion encoding, combo input validation, and 1-click
 * Workbench deep-link builders.
 */

import type { DrillActionOption, DrillGrade, DrillSpotView, Street } from './api-types.ts';

export const DRILL_GRADE_ORDER: readonly DrillGrade[] = [
	'best',
	'good',
	'inaccuracy',
	'mistake',
	'blunder'
];

export interface DrillGradeMeta {
	grade: DrillGrade;
	label: string;
	shortLabel: string;
	thresholdText: string;
	badgeClass: string;
	barFill: string;
	countsAsAccurate: boolean;
}

export const DRILL_GRADE_META: Readonly<Record<DrillGrade, DrillGradeMeta>> = {
	best: {
		grade: 'best',
		label: 'Best',
		shortLabel: 'Best',
		thresholdText: '≤ 0.25% pot',
		badgeClass: 'fp-grade-best',
		barFill: '#10b981',
		countsAsAccurate: true
	},
	good: {
		grade: 'good',
		label: 'Good',
		shortLabel: 'Good',
		thresholdText: '≤ 1.0% pot',
		badgeClass: 'fp-grade-good',
		barFill: '#2dd4bf',
		countsAsAccurate: true
	},
	inaccuracy: {
		grade: 'inaccuracy',
		label: 'Inaccuracy',
		shortLabel: 'Inacc.',
		thresholdText: '≤ 2.5% pot',
		badgeClass: 'fp-grade-inaccuracy',
		barFill: '#fbbf24',
		countsAsAccurate: false
	},
	mistake: {
		grade: 'mistake',
		label: 'Mistake',
		shortLabel: 'Mistake',
		thresholdText: '≤ 5.0% pot',
		badgeClass: 'fp-grade-mistake',
		barFill: '#fb923c',
		countsAsAccurate: false
	},
	blunder: {
		grade: 'blunder',
		label: 'Blunder',
		shortLabel: 'Blunder',
		thresholdText: '> 5.0% pot',
		badgeClass: 'fp-grade-blunder',
		barFill: '#f87171',
		countsAsAccurate: false
	}
};

export interface DrillHistoryEntry {
	id: number;
	solutionKey: string;
	solutionTitle: string;
	spot: DrillSpotView;
	chosenIndex: number;
	chosen: DrillActionOption;
	best: DrillActionOption;
	grade: DrillGrade;
	evLoss: number;
	evLossPctOfPot: number;
}

export interface DrillSessionStats {
	hands: number;
	accurateHands: number;
	bestHands: number;
	accuracyPct: number;
	bestPct: number;
	totalEvLoss: number;
	avgEvLossPctOfPot: number;
	currentStreak: number;
	longestStreak: number;
	gradeCounts: Record<DrillGrade, number>;
}

export function createHistoryEntry(
	id: number,
	solutionKey: string,
	solutionTitle: string,
	spot: DrillSpotView,
	chosenIndex: number
): DrillHistoryEntry {
	const chosen = spot.actions[chosenIndex] ?? spot.actions[0]!;
	const best = spot.actions[spot.best_action_index] ?? spot.actions[0]!;
	return {
		id,
		solutionKey,
		solutionTitle,
		spot,
		chosenIndex,
		chosen,
		best,
		grade: chosen.grade,
		evLoss: chosen.ev_loss,
		evLossPctOfPot: chosen.ev_loss_pct_of_pot
	};
}

/**
 * Computes live session accuracy, average EV loss (% of pot), total EV loss, streaks,
 * and per-grade counts from chronologically recorded history (newest-first or oldest-first
 * — pass `historyNewestFirst` as stored in the UI list).
 */
export function computeSessionStats(
	historyNewestFirst: readonly DrillHistoryEntry[]
): DrillSessionStats {
	const gradeCounts: Record<DrillGrade, number> = {
		best: 0,
		good: 0,
		inaccuracy: 0,
		mistake: 0,
		blunder: 0
	};
	const hands = historyNewestFirst.length;
	if (hands === 0) {
		return {
			hands: 0,
			accurateHands: 0,
			bestHands: 0,
			accuracyPct: 0,
			bestPct: 0,
			totalEvLoss: 0,
			avgEvLossPctOfPot: 0,
			currentStreak: 0,
			longestStreak: 0,
			gradeCounts
		};
	}

	let accurateHands = 0;
	let totalEvLoss = 0;
	let totalEvLossPct = 0;
	let longestStreak = 0;
	let running = 0;

	// Walk oldest -> newest so streaks reflect chronological order
	for (let i = hands - 1; i >= 0; i -= 1) {
		const entry = historyNewestFirst[i]!;
		gradeCounts[entry.grade] += 1;
		totalEvLoss += entry.evLoss;
		totalEvLossPct += entry.evLossPctOfPot;
		if (DRILL_GRADE_META[entry.grade].countsAsAccurate) {
			accurateHands += 1;
			running += 1;
			if (running > longestStreak) longestStreak = running;
		} else {
			running = 0;
		}
	}

	return {
		hands,
		accurateHands,
		bestHands: gradeCounts.best,
		accuracyPct: (100 * accurateHands) / hands,
		bestPct: (100 * gradeCounts.best) / hands,
		totalEvLoss,
		avgEvLossPctOfPot: totalEvLossPct / hands,
		currentStreak: running,
		longestStreak,
		gradeCounts
	};
}

/**
 * Builds the 1-click "Open in Workbench" query string targeting the exact solution,
 * decision node, hand class, exact suit combo, and acting seat of a drilled spot.
 */
export function buildWorkbenchQueryForDrill(solutionKey: string, spot: DrillSpotView): string {
	const pairs = [
		`sol=${encodeURIComponent(solutionKey)}`,
		`node=${spot.node.id}`,
		`hand=${encodeURIComponent(spot.hand_class)}`,
		`combo=${encodeURIComponent(spot.cards)}`,
		`view=strategy`,
		`player=${spot.hero}`
	];
	return `?${pairs.join('&')}`;
}

/**
 * Extracts recent `(node, combo_index)` pairs from session history for the same solution
 * to pass via `?exclude=` so consecutive deals stay fresh.
 */
export function recentExcludePairs(
	historyNewestFirst: readonly DrillHistoryEntry[],
	solutionKey: string,
	limit = 24
): Array<readonly [number, number]> {
	const out: Array<readonly [number, number]> = [];
	for (const entry of historyNewestFirst) {
		if (entry.solutionKey !== solutionKey) continue;
		out.push([entry.spot.node.id, entry.spot.combo_index]);
		if (out.length >= limit) break;
	}
	return out;
}

const CARD_RE = /^[2-9tjqka][cdhs]$/i;

/**
 * Validates a user-typed pinned exact combo like `AhKd` (or `Ah Kd`).
 * Returns normalized 4-char form (e.g. `AhKd`) or `null` if invalid.
 */
export function normalizePinnedCombo(raw: string): string | null {
	const compact = raw.replace(/\s+/g, '');
	if (compact.length !== 4) return null;
	const c1 = compact.slice(0, 2);
	const c2 = compact.slice(2, 4);
	if (!CARD_RE.test(c1) || !CARD_RE.test(c2)) return null;
	const n1 = `${c1[0]!.toUpperCase()}${c1[1]!.toLowerCase()}`;
	const n2 = `${c2[0]!.toUpperCase()}${c2[1]!.toLowerCase()}`;
	if (n1 === n2) return null;
	return `${n1}${n2}`;
}

/**
 * Returns the streets reachable from a solution's starting street.
 */
export function availableStreetsForStart(startStreet: Street): Street[] {
	if (startStreet === 'flop') return ['flop', 'turn', 'river'];
	if (startStreet === 'turn') return ['turn', 'river'];
	return ['river'];
}

/**
 * Formats a concise human-readable action line summary for a drill spot.
 */
export function summarizeDrillLine(spot: DrillSpotView): string {
	if (spot.path.length === 0) return 'Root decision';
	return spot.path
		.map((step) => {
			if (step.kind === 'chance') {
				return `[${step.card ?? '?'}]`;
			}
			const seat = step.player === 0 ? 'OOP' : 'IP';
			return `${seat} ${step.action?.short_code ?? step.action?.text ?? '?'}`;
		})
		.join(' → ');
}
