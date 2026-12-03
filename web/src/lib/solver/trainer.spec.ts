import { describe, expect, it } from 'vitest';
import type { DrillSpotView } from './api-types.ts';
import {
	availableStreetsForStart,
	buildWorkbenchQueryForDrill,
	computeSessionStats,
	createHistoryEntry,
	DRILL_GRADE_META,
	normalizePinnedCombo,
	recentExcludePairs,
	summarizeDrillLine
} from './trainer.ts';

function makeSpot(overrides: Partial<DrillSpotView> = {}): DrillSpotView {
	return {
		node: {
			id: 4,
			line: 'check',
			kind: 'decision',
			street: 'turn',
			board: ['Qs', 'Jh', '2h', '8c'],
			pot: 5.5,
			stacks: [20, 20],
			player: 1,
			locked: false
		},
		path: [
			{
				node: 0,
				street: 'turn',
				kind: 'action',
				player: 0,
				action: {
					label: 'check',
					text: 'check',
					short_code: 'X',
					amount_to: null,
					percent_of_pot: null,
					child: 4
				},
				child: 4
			}
		],
		hero: 1,
		payoff_unit: 'chips',
		metric: 'exploitability',
		combo_index: 123,
		cards: 'AhKd',
		hand_class: 'AKo',
		reach: 0.9,
		ev_weight: 42.5,
		ev: 1.4,
		best_ev: 1.45,
		best_action_index: 1,
		ev_gap_pct_of_pot: 1.8,
		is_close: true,
		equity: 0.48,
		eqr: 0.95,
		category: {
			made: 'ace_high',
			draws: {
				flush_draw: false,
				backdoor_flush_draw: false,
				oesd: false,
				gutshot: true,
				combo_draw: false
			}
		},
		blocker: {
			index: 123,
			cards: 'AhKd',
			blocked_range_pct: 0.041,
			blocked_value_pct: 0.052,
			blocked_bluff_pct: 0.031,
			blocker_score: 0.021
		},
		range_action_freqs: [0.62, 0.38],
		actions: [
			{
				index: 0,
				action: {
					label: 'check',
					text: 'check',
					short_code: 'X',
					amount_to: null,
					percent_of_pot: null,
					child: 5
				},
				frequency: 0.35,
				ev: 1.41,
				ev_loss: 0.04,
				ev_loss_pct_of_pot: 0.73,
				grade: 'good'
			},
			{
				index: 1,
				action: {
					label: 'bet',
					text: 'bet 75%',
					short_code: 'B75',
					amount_to: 4.12,
					percent_of_pot: 75,
					child: 6
				},
				frequency: 0.65,
				ev: 1.45,
				ev_loss: 0,
				ev_loss_pct_of_pot: 0,
				grade: 'best'
			},
			{
				index: 2,
				action: {
					label: 'allin',
					text: 'all-in',
					short_code: 'AI',
					amount_to: 20,
					percent_of_pot: 363.6,
					child: 7
				},
				frequency: 0,
				ev: 0.9,
				ev_loss: 0.55,
				ev_loss_pct_of_pot: 10.0,
				grade: 'blunder'
			}
		],
		eligible_combos: 210,
		seed: 42,
		...overrides
	};
}

describe('Practice Trainer pure logic (trainer.ts)', () => {
	it('computes session accuracy, EV loss, grade counts, and chronological streaks accurately', () => {
		const spot = makeSpot();
		// Chronological: hand 1 = best, hand 2 = blunder, hand 3 = good, hand 4 = best
		// Newest-first array order: [4, 3, 2, 1]
		const h1 = createHistoryEntry(1, 'turn-srp', 'Turn SRP', spot, 1); // best (0)
		const h2 = createHistoryEntry(2, 'turn-srp', 'Turn SRP', spot, 2); // blunder (0.55, 10%)
		const h3 = createHistoryEntry(3, 'turn-srp', 'Turn SRP', spot, 0); // good (0.04, 0.73%)
		const h4 = createHistoryEntry(4, 'turn-srp', 'Turn SRP', spot, 1); // best (0)

		const stats = computeSessionStats([h4, h3, h2, h1]);
		expect(stats.hands).toBe(4);
		expect(stats.bestHands).toBe(2);
		expect(stats.accurateHands).toBe(3);
		expect(stats.accuracyPct).toBeCloseTo(75, 5);
		expect(stats.bestPct).toBeCloseTo(50, 5);
		expect(stats.totalEvLoss).toBeCloseTo(0.59, 5);
		expect(stats.avgEvLossPctOfPot).toBeCloseTo(10.73 / 4, 4);
		expect(stats.currentStreak).toBe(2);
		expect(stats.longestStreak).toBe(2);
		expect(stats.gradeCounts).toEqual({
			best: 2,
			good: 1,
			inaccuracy: 0,
			mistake: 0,
			blunder: 1
		});
		expect(DRILL_GRADE_META.best.countsAsAccurate).toBe(true);
		expect(DRILL_GRADE_META.inaccuracy.countsAsAccurate).toBe(false);
	});

	it('builds 1-click Workbench deep-link query with exact solution, node, hand class, combo, and seat', () => {
		const spot = makeSpot();
		const q = buildWorkbenchQueryForDrill('turn-srp-qjh2h8c', spot);
		const sp = new URLSearchParams(q);
		expect(sp.get('sol')).toBe('turn-srp-qjh2h8c');
		expect(sp.get('node')).toBe('4');
		expect(sp.get('hand')).toBe('AKo');
		expect(sp.get('combo')).toBe('AhKd');
		expect(sp.get('player')).toBe('1');
		expect(sp.get('view')).toBe('strategy');
	});

	it('normalizes valid exact combos and rejects duplicates or malformed input', () => {
		expect(normalizePinnedCombo('ahkd')).toBe('AhKd');
		expect(normalizePinnedCombo('  Ts 9h ')).toBe('Ts9h');
		expect(normalizePinnedCombo('AhAh')).toBeNull();
		expect(normalizePinnedCombo('AKs')).toBeNull();
		expect(normalizePinnedCombo('1hKd')).toBeNull();
	});

	it('filters exclude pairs by active solution and summarizes action lines cleanly', () => {
		const spot = makeSpot();
		const a = createHistoryEntry(1, 'sol-a', 'A', spot, 1);
		const b = createHistoryEntry(2, 'sol-b', 'B', makeSpot({ combo_index: 99 }), 0);
		expect(recentExcludePairs([b, a], 'sol-a')).toEqual([[4, 123]]);
		expect(summarizeDrillLine(spot)).toBe('OOP X');
		expect(summarizeDrillLine(makeSpot({ path: [] }))).toBe('Root decision');
		expect(availableStreetsForStart('turn')).toEqual(['turn', 'river']);
		expect(availableStreetsForStart('river')).toEqual(['river']);
	});
});
