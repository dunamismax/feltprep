import { describe, expect, it } from 'vitest';
import type { NodeAnalysisView, NodeSnapshot, SolveConfig } from './api-types.ts';
import {
	aggregateStrategyFreqs,
	applyLocalLeastEvLossSpread,
	applyLocalProportionalSpread,
	balanceActionFreqs,
	buildGridFromFlatStrategy,
	buildNodeLocksForSolve,
	computeSpotFingerprint,
	filterComboSlots,
	type PendingNodeLock
} from './locks.ts';

function sampleConfig(): SolveConfig {
	return {
		board: 'Qs Jh 2h 8c',
		oop_range: 'AA,KK,AhKh,AsKs',
		ip_range: 'QQ,JJ,TT',
		starting_pot: 10,
		effective_stack: 50,
		allin_threshold: 67,
		raise_cap: 4,
		max_iterations: 200,
		target_exploitability: 0.25,
		sizings: {
			oop: {
				flop: {
					bet: { percents: [], allin: false },
					raise: { percents: [], allin: false },
					donk: { percents: [], allin: false }
				},
				turn: {
					bet: { percents: [75], allin: false },
					raise: { percents: [], allin: false },
					donk: { percents: [], allin: false }
				},
				river: {
					bet: { percents: [75], allin: true },
					raise: { percents: [], allin: false },
					donk: { percents: [], allin: false }
				}
			},
			ip: {
				flop: {
					bet: { percents: [], allin: false },
					raise: { percents: [], allin: false },
					donk: { percents: [], allin: false }
				},
				turn: {
					bet: { percents: [75], allin: false },
					raise: { percents: [60], allin: false },
					donk: { percents: [], allin: false }
				},
				river: {
					bet: { percents: [75], allin: true },
					raise: { percents: [60], allin: false },
					donk: { percents: [], allin: false }
				}
			}
		}
	};
}

function sampleSnapshot(): NodeSnapshot {
	return {
		node: {
			id: 0,
			line: '',
			kind: 'decision',
			street: 'turn',
			board: ['Qs', 'Jh', '2h', '8c'],
			pot: 10,
			stacks: [50, 50],
			player: 0,
			locked: false,
			actions: [
				{
					label: 'check',
					text: 'check',
					short_code: 'X',
					amount_to: null,
					percent_of_pot: null,
					child: 1
				},
				{
					label: 'bet',
					text: 'bet to 7.50',
					short_code: 'B75',
					amount_to: 7.5,
					percent_of_pot: 75,
					child: 2
				}
			]
		},
		path: [],
		player: 0,
		combos: [
			{ index: 1, cards: 'AhAd', weight: 1.0 },
			{ index: 2, cards: 'AhKh', weight: 1.0 },
			{ index: 3, cards: 'AsKs', weight: 1.0 },
			{ index: 4, cards: 'AcKd', weight: 1.0 }
		],
		strategy: [
			// check
			0.2, 0.5, 0.7, 0.9,
			// bet
			0.8, 0.5, 0.3, 0.1
		],
		range_action_freqs: [0.575, 0.425],
		grid: []
	};
}

function sampleAnalysis(): NodeAnalysisView {
	const blankDraws = {
		flush_draw: false,
		backdoor_flush_draw: false,
		oesd: false,
		gutshot: false,
		combo_draw: false
	};
	const blankBlocker = {
		index: 0,
		cards: '',
		blocked_range_pct: 0,
		blocked_value_pct: 0,
		blocked_bluff_pct: 0,
		blocker_score: 0
	};
	return {
		node: 0,
		player: 0,
		payoff_unit: 'chips',
		metric: 'exploitability',
		range_summary: {
			total_reach: 4,
			total_ev_weight: 4,
			ev: 1,
			ev_regret: 0,
			equity: 0.55,
			eqr: 1.0
		},
		grid: [],
		hand_categories: { made: [], draws: [] },
		combos: [
			{
				index: 1,
				cards: 'AhAd',
				reach: 1,
				ev_weight: 1,
				ev: 2.0,
				action_evs: [0.0, 2.5],
				ev_regret: 0,
				equity: 0.85,
				eqr: 1.1,
				category: { made: 'overpair', draws: blankDraws },
				blocker: blankBlocker
			},
			{
				index: 2,
				cards: 'AhKh',
				reach: 1,
				ev_weight: 1,
				ev: 0.5,
				action_evs: [0.0, 0.2],
				ev_regret: 0,
				equity: 0.45,
				eqr: 1.0,
				category: { made: 'ace_high', draws: { ...blankDraws, flush_draw: true } },
				blocker: blankBlocker
			},
			{
				index: 3,
				cards: 'AsKs',
				reach: 1,
				ev_weight: 1,
				ev: 0.0,
				action_evs: [0.0, -0.1],
				ev_regret: 0,
				equity: 0.35,
				eqr: 0.9,
				category: { made: 'ace_high', draws: blankDraws },
				blocker: blankBlocker
			},
			{
				index: 4,
				cards: 'AcKd',
				reach: 1,
				ev_weight: 1,
				ev: -0.5,
				action_evs: [0.0, -3.0],
				ev_regret: 0,
				equity: 0.25,
				eqr: 0.8,
				category: { made: 'ace_high', draws: blankDraws },
				blocker: blankBlocker
			}
		]
	};
}

describe('computeSpotFingerprint and stale-lock provenance', () => {
	it('ignores iteration budget and locks, but changes on any tree or range edit', () => {
		const base = sampleConfig();
		const fpBase = computeSpotFingerprint(base);

		const moreIters = { ...base, max_iterations: 1000, target_exploitability: 0.05 };
		expect(computeSpotFingerprint(moreIters)).toBe(fpBase);

		const withLocks = { ...base, locks: [{ line: '', player: 0 as const, freqs: [1, 0] }] };
		expect(computeSpotFingerprint(withLocks)).toBe(fpBase);

		expect(computeSpotFingerprint({ ...base, board: 'Qs Jh 2h 9c' })).not.toBe(fpBase);
		expect(computeSpotFingerprint({ ...base, oop_range: 'AA,KK' })).not.toBe(fpBase);
		expect(computeSpotFingerprint({ ...base, starting_pot: 12 })).not.toBe(fpBase);
		expect(computeSpotFingerprint({ ...base, effective_stack: 40 })).not.toBe(fpBase);
		expect(computeSpotFingerprint({ ...base, rake: { percent: 5, cap: 3 } })).not.toBe(fpBase);
	});

	it('excludes stale locks when building SolveConfig locks', () => {
		const fpA = computeSpotFingerprint(sampleConfig());
		const fpB = computeSpotFingerprint({ ...sampleConfig(), board: 'Qs Jh 2h 9d' });
		const pending: PendingNodeLock[] = [
			{
				node: 0,
				line: '',
				player: 0,
				strategy: [1, 1, 0, 0],
				rangeFreqs: [1, 0],
				mode: 'direct',
				summary: 'Direct',
				spotFingerprint: fpA
			}
		];
		expect(buildNodeLocksForSolve(pending, fpA)).toMatchObject({ staleCount: 0 });
		expect(buildNodeLocksForSolve(pending, fpA).locks).toHaveLength(1);

		const staleResult = buildNodeLocksForSolve(pending, fpB);
		expect(staleResult.locks).toHaveLength(0);
		expect(staleResult.staleCount).toBe(1);
	});
});

describe('balanceActionFreqs', () => {
	it('keeps linked sliders summing to 1.0 across 3 actions and respects pins', () => {
		const next = balanceActionFreqs([0.2, 0.5, 0.3], 0, 0.6);
		expect(next[0]).toBeCloseTo(0.6, 6);
		expect(next[1]! + next[2]!).toBeCloseTo(0.4, 6);
		expect(next[1]! / next[2]!).toBeCloseTo(0.5 / 0.3, 4);

		const withPin = balanceActionFreqs([0.2, 0.5, 0.3], 0, 0.9, [false, true, false]);
		expect(withPin[1]).toBeCloseTo(0.5, 6);
		expect(withPin[0]).toBeCloseTo(0.5, 6);
		expect(withPin[2]).toBeCloseTo(0.0, 6);
	});
});

describe('filterComboSlots', () => {
	it('filters by cells, made/draw categories, and suits accurately', () => {
		const snap = sampleSnapshot();
		const anal = sampleAnalysis();

		expect(
			filterComboSlots(snap, anal, {
				scope: 'all',
				cells: [],
				categoryKey: null,
				suitFilter: 'any',
				pinnedComboIndex: null
			})
		).toEqual([0, 1, 2, 3]);

		expect(
			filterComboSlots(snap, anal, {
				scope: 'cells',
				cells: ['AKs'],
				categoryKey: null,
				suitFilter: 'any',
				pinnedComboIndex: null
			})
		).toEqual([1, 2]);

		expect(
			filterComboSlots(snap, anal, {
				scope: 'all',
				cells: [],
				categoryKey: null,
				suitFilter: 'h',
				pinnedComboIndex: null
			})
		).toEqual([0, 1]); // AhAd and AhKh

		expect(
			filterComboSlots(snap, anal, {
				scope: 'category',
				cells: [],
				categoryKey: 'flush_draw',
				suitFilter: 'any',
				pinnedComboIndex: null
			})
		).toEqual([1]); // AhKh
	});
});

describe('local frequency spread previews', () => {
	it('hits target frequencies in proportional and least_ev_loss modes and updates 13x13 grid', () => {
		const snap = sampleSnapshot();
		const anal = sampleAnalysis();
		const allSlots = [0, 1, 2, 3];

		const prop = applyLocalProportionalSpread(
			snap.strategy!,
			snap.combos,
			allSlots,
			[0.25, 0.75],
			2
		);
		const propAgg = aggregateStrategyFreqs(prop, 2, snap.combos);
		expect(propAgg[0]).toBeCloseTo(0.25, 2);
		expect(propAgg[1]).toBeCloseTo(0.75, 2);

		const evFit = applyLocalLeastEvLossSpread(
			snap.strategy!,
			snap,
			anal,
			allSlots,
			[0.25, 0.75],
			2
		);
		const evAgg = aggregateStrategyFreqs(evFit, 2, snap.combos);
		expect(evAgg[0]).toBeCloseTo(0.25, 2);
		expect(evAgg[1]).toBeCloseTo(0.75, 2);
		// AhAd (+2.5 bet EV) bets near 100%, AcKd (-3.0 bet EV) checks near 100%.
		expect(evFit[4]).toBeGreaterThan(0.95);
		expect(evFit[7]).toBeLessThan(0.05);

		const grid = buildGridFromFlatStrategy(snap, evFit, 2);
		expect(grid).toHaveLength(169);
		const aa = grid.find((c) => c.label === 'AA');
		expect(aa?.action_freqs?.[1]).toBeGreaterThan(0.95);
	});
});
