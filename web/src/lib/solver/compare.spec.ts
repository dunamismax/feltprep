import { describe, expect, it } from 'vitest';
import type { ActionView, NodeAnalysisView, NodeSnapshot, SolveConfig } from './api-types.ts';
import {
	alignNodeActions,
	buildChipEvCompanionConfig,
	computeComboDeltas,
	computeDeltaGrid,
	DELTA_ACTION_AGGRESSIVE,
	DELTA_ACTION_MAX_ABS,
	deltaHeatFill,
	isChipEvCompanionConfig,
	requiredEquityFromBf,
	riskPremiumFromBf,
	summarizeConfigDiff
} from './compare.ts';
import { gridLabel, HEATMAP_STOPS } from './grid.ts';

function makeActions(
	specs: Array<{ label: ActionView['label']; pct?: number; child: number }>
): ActionView[] {
	return specs.map((s) => ({
		label: s.label,
		text: s.pct ? `${s.label} to ${(s.pct / 10).toFixed(2)}` : s.label,
		short_code:
			s.label === 'check'
				? 'X'
				: s.label === 'fold'
					? 'F'
					: s.label === 'call'
						? 'C'
						: s.label === 'allin'
							? 'A'
							: `${s.label === 'bet' ? 'B' : 'R'}${s.pct ?? 0}`,
		amount_to: s.pct ? s.pct / 10 : null,
		percent_of_pot: s.pct ?? null,
		child: s.child
	}));
}

function makeGrid(overrides: Record<string, { reach: number; freqs: number[] | null }>) {
	const grid = [];
	for (let r = 0; r < 13; r += 1) {
		for (let c = 0; c < 13; c += 1) {
			const label = gridLabel(r, c);
			const ov = overrides[label];
			grid.push({
				row: r,
				col: c,
				label,
				combo_count: ov && ov.reach > 0 ? 2 : 0,
				reach: ov?.reach ?? 0,
				action_freqs: ov?.freqs ?? null
			});
		}
	}
	return grid;
}

function makeAnalysisGrid(overrides: Record<string, { ev: number | null; equity: number | null }>) {
	const grid = [];
	for (let r = 0; r < 13; r += 1) {
		for (let c = 0; c < 13; c += 1) {
			const label = gridLabel(r, c);
			const ov = overrides[label];
			grid.push({
				row: r,
				col: c,
				label,
				combo_count: ov ? 2 : 0,
				reach: ov ? 2 : 0,
				ev_weight: ov ? 10 : 0,
				ev: ov?.ev ?? null,
				ev_regret: null,
				equity: ov?.equity ?? null,
				eqr: null
			});
		}
	}
	return grid;
}

function makeSnapshot(
	actions: ActionView[],
	rangeFreqs: number[],
	gridOverrides: Record<string, { reach: number; freqs: number[] | null }>,
	combos: Array<{ index: number; cards: string; weight: number }> = [],
	strategy: number[] | null = null
): NodeSnapshot {
	return {
		node: {
			id: 0,
			line: '',
			kind: 'decision',
			street: 'river',
			board: ['Qs', 'Jh', '2h', '8c', '4d'],
			pot: 10,
			stacks: [20, 20],
			player: 0,
			locked: false,
			actions
		},
		path: [],
		player: 0,
		combos,
		strategy,
		range_action_freqs: rangeFreqs,
		grid: makeGrid(gridOverrides)
	};
}

function makeAnalysis(
	unit: 'chips' | 'cste',
	gridOverrides: Record<string, { ev: number | null; equity: number | null }>,
	rangeEv: number | null,
	combos: NodeAnalysisView['combos'] = []
): NodeAnalysisView {
	return {
		node: 0,
		player: 0,
		payoff_unit: unit,
		metric: unit === 'cste' ? 'nashconv' : 'exploitability',
		range_summary: {
			total_reach: 10,
			total_ev_weight: 50,
			ev: rangeEv,
			ev_regret: 0.01,
			equity: 0.5,
			eqr: 1.0
		},
		grid: makeAnalysisGrid(gridOverrides),
		hand_categories: { made: [], draws: [] },
		combos
	};
}

describe('Side-by-side comparison & ICM math (P3.3)', () => {
	it('aligns identical actions 1-to-1 and handles divergent bet sizings via aggregate aggression', () => {
		const snapA = makeSnapshot(
			makeActions([
				{ label: 'check', child: 1 },
				{ label: 'bet', pct: 33, child: 2 },
				{ label: 'bet', pct: 75, child: 3 }
			]),
			[0.5, 0.2, 0.3],
			{}
		);
		const snapB = makeSnapshot(
			makeActions([
				{ label: 'check', child: 1 },
				{ label: 'bet', pct: 50, child: 2 },
				{ label: 'bet', pct: 100, child: 3 }
			]),
			[0.35, 0.4, 0.25],
			{}
		);

		const res = alignNodeActions(snapA, snapB);
		expect(res.exactActionMatch).toBe(false);
		expect(res.sharedKeys).toEqual(['check']);
		expect(res.aligned.find((a) => a.key === 'check')?.delta).toBeCloseTo(-0.15, 6);
		// Total aggression shifts from 0.50 (0.20 + 0.30) to 0.65 (0.40 + 0.25) = +0.15
		expect(res.aggA).toBeCloseTo(0.5, 6);
		expect(res.aggB).toBeCloseTo(0.65, 6);
		expect(res.aggDelta).toBeCloseTo(0.15, 6);
	});

	it('computes Delta Grid frequency/EV/equity shifts and refuses to subtract incompatible ChipEV vs CSTE EVs', () => {
		const acts = makeActions([
			{ label: 'check', child: 1 },
			{ label: 'bet', pct: 75, child: 2 }
		]);
		const snapA = makeSnapshot(acts, [0.6, 0.4], {
			AA: { reach: 3, freqs: [0.2, 0.8] },
			KK: { reach: 3, freqs: [0.8, 0.2] },
			QQ: { reach: 1, freqs: [0.5, 0.5] }
		});
		const snapB = makeSnapshot(acts, [0.8, 0.2], {
			AA: { reach: 3, freqs: [0.5, 0.5] },
			KK: { reach: 3, freqs: [0.8, 0.2] },
			JJ: { reach: 1, freqs: [0.9, 0.1] }
		});
		const analA = makeAnalysis(
			'chips',
			{ AA: { ev: 4.5, equity: 0.85 }, KK: { ev: null, equity: 0.7 } },
			1.2
		);
		const analB = makeAnalysis(
			'chips',
			{ AA: { ev: 5.0, equity: 0.88 }, KK: { ev: 2.0, equity: 0.7 } },
			1.5
		);
		const alignment = alignNodeActions(snapA, snapB);

		// 1. Same-unit frequency delta on bet:75
		const freqGrid = computeDeltaGrid({
			snapA,
			snapB,
			analA,
			analB,
			alignment,
			metric: 'freq',
			actionKey: 'bet:75',
			unitA: 'chips',
			unitB: 'chips',
			potRef: 10
		});
		expect(freqGrid.evComparable).toBe(true);
		const aa = freqGrid.cells.find((c) => c.label === 'AA')!;
		expect(aa.freqDelta).toBeCloseTo(-0.3, 6);
		expect(aa.metricText).toBe('-30%');
		expect(aa.evDelta).toBeCloseTo(0.5, 6);
		expect(aa.evDeltaPctPot).toBeCloseTo(5.0, 6);
		// KK has null EV in A -> evDelta must remain null, NEVER 0
		const kk = freqGrid.cells.find((c) => c.label === 'KK')!;
		expect(kk.evDelta).toBeNull();
		// Range-exclusive cells labelled cleanly
		expect(freqGrid.cells.find((c) => c.label === 'QQ')?.presence).toBe('only_a');
		expect(freqGrid.cells.find((c) => c.label === 'JJ')?.presence).toBe('only_b');

		// 2. Max |Δ| & aggregate aggression modes
		const maxGrid = computeDeltaGrid({
			snapA,
			snapB,
			analA,
			analB,
			alignment,
			metric: 'freq',
			actionKey: DELTA_ACTION_MAX_ABS,
			unitA: 'chips',
			unitB: 'chips',
			potRef: 10
		});
		expect(maxGrid.cells.find((c) => c.label === 'AA')?.metricText).toBe('Δ30%');

		const aggGrid = computeDeltaGrid({
			snapA,
			snapB,
			analA,
			analB,
			alignment,
			metric: 'freq',
			actionKey: DELTA_ACTION_AGGRESSIVE,
			unitA: 'chips',
			unitB: 'chips',
			potRef: 10
		});
		expect(aggGrid.rangeFreqDelta).toBeCloseTo(-0.2, 6);

		// 3. ChipEV vs Tournament ICM: EVs are in different units (bb vs cste) and must NOT be subtracted
		const analIcm = makeAnalysis('cste', { AA: { ev: 3.1, equity: 0.85 } }, 0.4);
		const icmGrid = computeDeltaGrid({
			snapA,
			snapB,
			analA,
			analB: analIcm,
			alignment,
			metric: 'ev',
			actionKey: 'bet:75',
			unitA: 'chips',
			unitB: 'cste',
			potRef: 10
		});
		expect(icmGrid.evComparable).toBe(false);
		expect(icmGrid.rangeEvDelta).toBeNull();
		expect(icmGrid.cells.find((c) => c.label === 'AA')?.evDelta).toBeNull();
		expect(icmGrid.cells.find((c) => c.label === 'AA')?.freqDelta).toBeCloseTo(-0.3, 6);
	});

	it('joins per-combo suit deltas accurately and keeps undefined EVs null', () => {
		const acts = makeActions([
			{ label: 'check', child: 1 },
			{ label: 'bet', pct: 75, child: 2 }
		]);
		const snapA = makeSnapshot(
			acts,
			[0.5, 0.5],
			{ AKs: { reach: 2, freqs: [0.5, 0.5] } },
			[
				{ index: 1, cards: 'AhKh', weight: 1.0 },
				{ index: 2, cards: 'AsKs', weight: 1.0 }
			],
			// action-major: [check(AhKh), check(AsKs), bet(AhKh), bet(AsKs)]
			[0.2, 0.8, 0.8, 0.2]
		);
		const snapB = makeSnapshot(
			acts,
			[0.7, 0.3],
			{ AKs: { reach: 2, freqs: [0.7, 0.3] } },
			[
				{ index: 1, cards: 'AhKh', weight: 1.0 },
				{ index: 2, cards: 'AsKs', weight: 1.0 }
			],
			[0.7, 0.8, 0.3, 0.2]
		);
		const alignment = alignNodeActions(snapA, snapB);
		const rows = computeComboDeltas({
			snapA,
			snapB,
			analA: null,
			analB: null,
			cellLabel: 'AKs',
			alignment,
			unitA: 'chips',
			unitB: 'chips',
			potRef: 10
		});
		// AhKh shifted by 50 pts (sorts first), AsKs shifted by 0 pts
		expect(rows.map((r) => r.cards)).toEqual(['AhKh', 'AsKs']);
		expect(rows[0]!.alignedDeltas[0]!.delta).toBeCloseTo(0.5, 6);
		expect(rows[0]!.alignedDeltas[1]!.delta).toBeCloseTo(-0.5, 6);
		expect(rows[0]!.evDelta).toBeNull();
	});

	it('computes exact ICM required equity & risk premium from bubble factors and matches ChipEV companions', () => {
		// 10-man SNG bubble factor ~1.1842 -> req eq ~54.22%, risk premium ~+4.22%
		expect(requiredEquityFromBf(1.0)).toBeCloseTo(0.5, 6);
		expect(riskPremiumFromBf(1.0)).toBeCloseTo(0.0, 6);
		expect(requiredEquityFromBf(1.1842)).toBeCloseTo(0.542166, 4);
		expect(riskPremiumFromBf(1.1842)).toBeCloseTo(0.042166, 4);
		expect(requiredEquityFromBf(null)).toBeNull();
		expect(requiredEquityFromBf(Infinity)).toBeNull();

		const icmCfg: SolveConfig = {
			board: 'Qs Jh 2h 8c 4d',
			oop_range: 'AA,KK,QQ',
			ip_range: 'AA,KK,QQ,JJ',
			starting_pot: 10,
			effective_stack: 15,
			tournament: {
				stacks: [45, 15, 15, 15],
				payouts: [50, 30, 20],
				seats: [0, 1]
			}
		};
		const chipCfg = buildChipEvCompanionConfig(icmCfg);
		expect(chipCfg.tournament).toBeUndefined();
		expect(isChipEvCompanionConfig(icmCfg, chipCfg)).toBe(true);
		expect(isChipEvCompanionConfig(icmCfg, icmCfg)).toBe(false);

		const diffs = summarizeConfigDiff(chipCfg, icmCfg);
		expect(diffs.map((d) => d.kind)).toEqual(['icm']);
		expect(diffs[0]!.label).toBe('ChipEV vs ICM');

		// Diverging heatmap uses verified WCAG AA stops
		expect(HEATMAP_STOPS.evPos).toContain(deltaHeatFill(0.25, 0.3));
		expect(HEATMAP_STOPS.evNeg).toContain(deltaHeatFill(-0.25, 0.3));
		expect(deltaHeatFill(0.001, 0.3)).toBe(HEATMAP_STOPS.neutral);
		expect(deltaHeatFill(null, 0.3)).toBe(HEATMAP_STOPS.empty);
	});
});
