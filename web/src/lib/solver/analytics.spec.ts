import { describe, expect, it } from 'vitest';
import type { BlockerImpactView, ComboAnalysisEntry, NodeAnalysisView } from './api-types.ts';
import {
	buildAlignedCategoryRows,
	buildCategoryGridFilter,
	buildEqrScatter,
	buildEquityDistribution,
	organizeBlockerDeck,
	rankBlockerCombos
} from './analytics.ts';

function makeCombo(
	index: number,
	cards: string,
	reach: number,
	evWeight: number,
	equity: number | null,
	eqr: number | null,
	made: ComboAnalysisEntry['category']['made'],
	draws: Partial<ComboAnalysisEntry['category']['draws']> = {}
): ComboAnalysisEntry {
	return {
		index,
		cards,
		reach,
		ev_weight: evWeight,
		ev: equity !== null ? equity * 10 - 5 : null,
		action_evs: null,
		ev_regret: 0,
		equity,
		eqr,
		category: {
			made,
			draws: {
				flush_draw: false,
				backdoor_flush_draw: false,
				oesd: false,
				gutshot: false,
				combo_draw: false,
				...draws
			}
		},
		blocker: {
			index,
			cards,
			blocked_range_pct: 0.08,
			blocked_value_pct: 0.12,
			blocked_bluff_pct: 0.04,
			blocker_score: 0.08
		}
	};
}

function makeAnalysis(
	player: 0 | 1,
	combos: ComboAnalysisEntry[],
	payoffUnit: 'chips' | 'cste' = 'chips'
): NodeAnalysisView {
	const totalReach = combos.reduce((s, c) => s + c.reach, 0);
	const totalEvWeight = combos.reduce((s, c) => s + c.ev_weight, 0);
	return {
		node: 0,
		player,
		payoff_unit: payoffUnit,
		metric: payoffUnit === 'cste' ? 'nashconv' : 'exploitability',
		range_summary: {
			total_reach: totalReach,
			total_ev_weight: totalEvWeight,
			ev: 0.5,
			ev_regret: 0.01,
			equity: 0.52,
			eqr: payoffUnit === 'cste' ? null : 1.02
		},
		grid: [
			{
				row: 0,
				col: 0,
				label: 'AA',
				combo_count: 1,
				reach: 1.0,
				ev_weight: 2.0,
				ev: 4.5,
				ev_regret: 0.0,
				equity: 0.9,
				eqr: payoffUnit === 'cste' ? null : 1.18
			},
			{
				row: 0,
				col: 1,
				label: 'AKs',
				combo_count: 2,
				reach: 1.5,
				ev_weight: 2.0,
				ev: 1.2,
				ev_regret: 0.01,
				equity: 0.55,
				eqr: payoffUnit === 'cste' ? null : 1.22
			},
			{
				row: 5,
				col: 6,
				label: '98s',
				combo_count: 1,
				reach: 1.0,
				ev_weight: 1.0,
				ev: -1.5,
				ev_regret: 0.02,
				equity: 0.35,
				eqr: payoffUnit === 'cste' ? null : 0.72
			}
		],
		hand_categories: {
			made: [
				{
					key: 'overpair',
					label: 'Overpair',
					combo_count: 1,
					reach: 1.0,
					range_pct: 0.35,
					ev: 4.5,
					equity: 0.9,
					eqr: payoffUnit === 'cste' ? null : 1.18,
					action_freqs: [0.2, 0.8]
				},
				{
					key: 'second_pair',
					label: 'Second Pair',
					combo_count: 1,
					reach: 1.0,
					range_pct: 0.25,
					ev: 0.3,
					equity: 0.45,
					eqr: payoffUnit === 'cste' ? null : 0.88,
					action_freqs: [0.9, 0.1]
				}
			],
			draws: [
				{
					key: 'flush_draw',
					label: 'Flush Draw',
					combo_count: 1,
					reach: 1.0,
					range_pct: 0.3,
					ev: 1.2,
					equity: 0.55,
					eqr: payoffUnit === 'cste' ? null : 1.22,
					action_freqs: [0.3, 0.7]
				}
			]
		},
		combos
	};
}

describe('P3.4 analytics library', () => {
	it('aligns OOP and IP made/draw categories in canonical order and filters mixed-suit 13x13 cells', () => {
		const oop = makeAnalysis(0, [
			makeCombo(1, 'AhKh', 1.0, 1.0, 0.65, 1.25, 'ace_high', { flush_draw: true }),
			makeCombo(2, 'AsKs', 0.5, 0.5, 0.4, 0.85, 'ace_high', { flush_draw: false }),
			makeCombo(3, 'AcAd', 1.0, 2.0, 0.9, 1.18, 'overpair'),
			makeCombo(4, '9h8h', 1.0, 1.0, 0.35, 0.72, 'second_pair')
		]);
		const ip = makeAnalysis(1, [makeCombo(10, 'QdJd', 1.0, 1.0, 0.75, 1.05, 'top_pair')]);
		ip.hand_categories.made = [
			{
				key: 'top_pair',
				label: 'Top Pair',
				combo_count: 1,
				reach: 1.0,
				range_pct: 0.6,
				ev: 2.1,
				equity: 0.75,
				eqr: 1.05,
				action_freqs: null
			}
		];

		const madeRows = buildAlignedCategoryRows(oop, ip, 0, 'made');
		expect(madeRows.map((r) => r.key)).toEqual(['overpair', 'top_pair', 'second_pair']);
		expect(madeRows[2]!.label).toBe('Middle / 2nd Pair');
		expect(madeRows[0]!.shareDelta).toBeCloseTo(0.35, 6);
		expect(madeRows[1]!.shareDelta).toBeCloseTo(-0.6, 6);

		// Flush draw filter picks AhKh inside AKs (highlighting AKs cell, matching only combo 1)
		const fdFilter = buildCategoryGridFilter(oop, {
			kind: 'draw',
			key: 'flush_draw',
			label: 'Flush Draw'
		});
		expect(fdFilter).not.toBeNull();
		expect(fdFilter!.handLabels.has('AKs')).toBe(true);
		expect(fdFilter!.handLabels.has('AA')).toBe(false);
		expect(fdFilter!.comboIndices.has(1)).toBe(true);
		expect(fdFilter!.comboIndices.has(2)).toBe(false);
		expect(fdFilter!.matchingReach).toBeCloseTo(1.0, 6);
		expect(fdFilter!.rangePct).toBeCloseTo(1.0 / 3.5, 5);
	});

	it('computes ev_weight-weighted equity distribution quantiles, nut advantage, and polarity', () => {
		// Weight 3 on a 90% equity combo and weight 1 on a 10% equity combo -> 75% nut share, 100% extreme polarity
		const anal = makeAnalysis(0, [
			makeCombo(1, 'AcAd', 1.0, 3.0, 0.9, 1.15, 'overpair'),
			makeCombo(2, '7c6c', 1.0, 1.0, 0.1, 0.6, 'high_card')
		]);
		const dist = buildEquityDistribution(anal, 20);
		expect(dist.points.length).toBe(21);
		expect(dist.nutShare80).toBeCloseTo(0.75, 5);
		expect(dist.airShare20).toBeCloseTo(0.25, 5);
		expect(dist.polarityShare).toBeCloseTo(1.0, 5);
		expect(dist.condensedShare).toBeCloseTo(0.0, 5);
		expect(dist.p50).toBeCloseTo(0.9, 5);
		expect(dist.top15AvgEquity).toBeCloseTo(0.9, 5);
	});

	it('builds Equity vs EQR scatter points and hides EQR under Tournament ICM', () => {
		const chip = makeAnalysis(0, [
			makeCombo(1, 'AcAd', 1.0, 2.0, 0.9, 1.18, 'overpair'),
			makeCombo(2, 'AhKh', 1.5, 2.0, 0.55, 1.22, 'ace_high'),
			makeCombo(3, '9h8h', 1.0, 1.0, 0.35, 0.72, 'second_pair')
		]);
		const scatter = buildEqrScatter(chip);
		expect(scatter.points).toHaveLength(3);
		expect(scatter.overCount).toBe(2);
		expect(scatter.underCount).toBe(1);
		expect(scatter.overRealizers[0]!.label).toBe('AKs');
		expect(scatter.underRealizers[0]!.label).toBe('98s');

		const icm = makeAnalysis(0, [makeCombo(1, 'AcAd', 1.0, 2.0, 0.9, null, 'overpair')], 'cste');
		expect(buildEqrScatter(icm).points).toHaveLength(0);
	});

	it('ranks Top Blockers and Top Unblockers by action shift and organizes 52-card deck', () => {
		const impact: BlockerImpactView = {
			node: 0,
			hero: 0,
			opponent: 1,
			target_options: [],
			target_node: 2,
			target_line: 'bet:7.5',
			target_actions: [],
			baseline_action_freqs: [0.4, 0.5, 0.1],
			cards: [
				{
					card: 'As',
					live: true,
					blocked_range_pct: 0.12,
					blocked_value_pct: 0.2,
					blocked_bluff_pct: 0.05,
					blocker_score: 0.15,
					action_freqs: [0.46, 0.46, 0.08],
					action_freq_deltas: [0.06, -0.04, -0.02]
				}
			],
			combos: [
				{
					index: 1,
					cards: 'AhKh',
					reach: 1.0,
					blocked_range_pct: 0.15,
					blocked_value_pct: 0.25,
					blocked_bluff_pct: 0.05,
					blocker_score: 0.2,
					action_freqs: [0.48, 0.44, 0.08],
					action_freq_deltas: [0.08, -0.06, -0.02]
				},
				{
					index: 2,
					cards: '7c6c',
					reach: 1.0,
					blocked_range_pct: 0.1,
					blocked_value_pct: 0.04,
					blocked_bluff_pct: 0.18,
					blocker_score: -0.14,
					action_freqs: [0.35, 0.53, 0.12],
					action_freq_deltas: [-0.05, 0.03, 0.02]
				},
				{
					index: 3,
					cards: '2s2d',
					reach: 0.0,
					blocked_range_pct: 0.2,
					blocked_value_pct: 0.5,
					blocked_bluff_pct: 0.0,
					blocker_score: 0.5,
					action_freqs: [0.7, 0.2, 0.1],
					action_freq_deltas: [0.3, -0.3, 0.0]
				}
			]
		};

		// Zero-reach combo (2s2d) must be excluded from ranking
		const byFold = rankBlockerCombos(impact, { kind: 'action', actionIndex: 0 }, 5);
		expect(byFold.totalRanked).toBe(2);
		expect(byFold.topBlockers[0]!.combo.cards).toBe('AhKh');
		expect(byFold.topBlockers[0]!.metricValue).toBeCloseTo(0.08, 6);
		expect(byFold.topUnblockers[0]!.combo.cards).toBe('7c6c');

		const deck = organizeBlockerDeck(impact.cards);
		expect(deck).toHaveLength(4);
		expect(deck[0]!.suit).toBe('s');
		expect(deck[0]!.cards).toHaveLength(13);
		expect(deck[0]!.cards[0]!.card).toBe('As');
		expect(deck[0]!.cards[0]!.live).toBe(true);
		expect(deck[0]!.cards[1]!.live).toBe(false);
	});
});
