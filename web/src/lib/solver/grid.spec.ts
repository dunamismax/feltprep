import { describe, expect, it } from 'vitest';
import type { ActionView, ComboAnalysisEntry } from './api-types.ts';
import {
	actionVisual,
	aggregateCellByEvWeight,
	comboToGridLabel,
	formatBytes,
	formatDurationMs,
	formatEvShort,
	formatPct,
	gridLabel,
	HEATMAP_STOPS
} from './grid.ts';

function relativeLuminance(hex: string): number {
	const r = parseInt(hex.slice(1, 3), 16) / 255;
	const g = parseInt(hex.slice(3, 5), 16) / 255;
	const b = parseInt(hex.slice(5, 7), 16) / 255;
	const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
	return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

function contrastRatio(fgHex: string, bgHex: string): number {
	const l1 = relativeLuminance(fgHex);
	const l2 = relativeLuminance(bgHex);
	return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function makeCombo(
	cards: string,
	reach: number,
	evWeight: number,
	ev: number | null,
	regret: number | null,
	equity: number | null,
	eqr: number | null
): ComboAnalysisEntry {
	return {
		index: 0,
		cards,
		reach,
		ev_weight: evWeight,
		ev,
		action_evs: ev !== null ? [ev] : [null],
		ev_regret: regret,
		equity,
		eqr,
		category: {
			made: 'ace_high',
			draws: {
				flush_draw: false,
				backdoor_flush_draw: false,
				oesd: false,
				gutshot: false,
				combo_draw: false
			}
		},
		blocker: {
			index: 0,
			cards,
			blocked_range_pct: 0.05,
			blocked_value_pct: 0.06,
			blocked_bluff_pct: 0.04,
			blocker_score: 0.02
		}
	};
}

describe('13x13 grid math and combo_ev_weights aggregation', () => {
	it('aggregates cell EV, regret, equity, and EQR strictly by combo_ev_weights, never bare reach', () => {
		// Two AKs combos with EQUAL reach (1.0 each) but DIFFERENT compatible opponent mass:
		// AhKh blocks villain's hearts (ev_weight = 0.25), AsKs is unblocked (ev_weight = 0.75).
		// Bare-reach average of EV (4.0 and 0.0) would falsely produce 2.00;
		// exact combo_ev_weights average is (0.25*4.0 + 0.75*0.0) / 1.0 = 1.00.
		const combos: ComboAnalysisEntry[] = [
			makeCombo('AhKh', 1.0, 0.25, 4.0, 0.4, 0.8, 1.4),
			makeCombo('AsKs', 1.0, 0.75, 0.0, 0.0, 0.4, 0.6),
			// Unrelated cell should be ignored
			makeCombo('AdKc', 1.0, 2.0, 99.0, 9.0, 1.0, 2.0)
		];

		const agg = aggregateCellByEvWeight(combos, 'AKs');
		expect(agg.comboCount).toBe(2);
		expect(agg.totalReach).toBeCloseTo(2.0, 8);
		expect(agg.totalEvWeight).toBeCloseTo(1.0, 8);
		expect(agg.ev).toBeCloseTo(1.0, 8);
		expect(agg.ev).not.toBeCloseTo(2.0, 2);
		expect(agg.evRegret).toBeCloseTo(0.1, 8);
		expect(agg.equity).toBeCloseTo(0.5, 8);
		expect(agg.eqr).toBeCloseTo(0.8, 8);
	});

	it('returns null (never 0.0) when compatible opponent mass is zero', () => {
		const combos: ComboAnalysisEntry[] = [
			makeCombo('AhKh', 1.0, 0.0, null, null, null, null),
			makeCombo('AsKs', 0.5, 0.0, null, null, null, null)
		];
		const agg = aggregateCellByEvWeight(combos, 'AKs');
		expect(agg.comboCount).toBe(2);
		expect(agg.totalReach).toBeCloseTo(1.5, 8);
		expect(agg.totalEvWeight).toBe(0);
		expect(agg.ev).toBeNull();
		expect(agg.evRegret).toBeNull();
		expect(agg.equity).toBeNull();
		expect(agg.eqr).toBeNull();
	});

	it('maps canonical grid coordinates and combos accurately', () => {
		expect(gridLabel(0, 0)).toBe('AA');
		expect(gridLabel(0, 1)).toBe('AKs');
		expect(gridLabel(1, 0)).toBe('AKo');
		expect(gridLabel(12, 12)).toBe('22');
		expect(comboToGridLabel('KhAh')).toBe('AKs');
		expect(comboToGridLabel('AhKs')).toBe('AKo');
		expect(comboToGridLabel('QhQd')).toBe('QQ');
	});

	it('keeps every heatmap background stop >= 4.5:1 WCAG 2.2 AA contrast against primary ink (#f3f5f8)', () => {
		const ink = '#f3f5f8';
		const allFills = [
			HEATMAP_STOPS.empty,
			HEATMAP_STOPS.neutral,
			...HEATMAP_STOPS.evPos,
			...HEATMAP_STOPS.evNeg,
			...HEATMAP_STOPS.regret,
			...HEATMAP_STOPS.equity,
			...HEATMAP_STOPS.eqr
		];
		for (const bg of allFills) {
			const ratio = contrastRatio(ink, bg);
			expect(
				ratio,
				`${ink} on ${bg} contrast ${ratio.toFixed(2)}:1 < 4.5:1`
			).toBeGreaterThanOrEqual(4.5);
		}
	});

	it('assigns distinct action visuals when multiple bet sizes exist at one node', () => {
		const actions: ActionView[] = [
			{
				label: 'check',
				text: 'Check',
				short_code: 'x',
				amount_to: null,
				percent_of_pot: null,
				child: 1
			},
			{
				label: 'bet',
				text: 'Bet 33%',
				short_code: 'b33',
				amount_to: 1.8,
				percent_of_pot: 33,
				child: 2
			},
			{
				label: 'bet',
				text: 'Bet 75%',
				short_code: 'b75',
				amount_to: 4.1,
				percent_of_pot: 75,
				child: 3
			},
			{
				label: 'allin',
				text: 'All-in',
				short_code: 'a',
				amount_to: 97.5,
				percent_of_pot: 1772,
				child: 4
			}
		];
		expect(actionVisual(actions[0]!, actions).pillClass).toBe('fp-pill-check');
		expect(actionVisual(actions[1]!, actions).pillClass).toBe('fp-pill-bet-1');
		expect(actionVisual(actions[2]!, actions).pillClass).toBe('fp-pill-bet-2');
		expect(actionVisual(actions[3]!, actions).pillClass).toBe('fp-pill-allin');
	});

	it('formats percentages, EVs, bytes, and durations cleanly', () => {
		expect(formatPct(0.5123)).toBe('51.2%');
		expect(formatPct(null)).toBe('—');
		expect(formatEvShort(2.345)).toBe('+2.35');
		expect(formatEvShort(-0.42)).toBe('-0.42');
		expect(formatEvShort(null)).toBe('—');
		expect(formatBytes(2_903_040)).toBe('2.8 MiB');
		expect(formatDurationMs(3774)).toBe('3.8s');
	});
});
