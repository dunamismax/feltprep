import { describe, expect, it } from 'vitest';
import { NUM_COMBOS, parseRangePreview } from './range.ts';

describe('PioSOLVER / Equilab range parser', () => {
	it('parses random with full 1,326 combos and filters dead board cards accurately', () => {
		const full = parseRangePreview('random', []);
		expect(full.ok).toBe(true);
		if (!full.ok) return;
		expect(full.totalCombos).toBe(NUM_COMBOS);
		expect(full.liveCombos).toBe(NUM_COMBOS);
		expect(full.livePctOf1326).toBeCloseTo(100, 6);

		// 4-card turn board leaves C(48, 2) = 1,128 live combos
		const onTurn = parseRangePreview('random', ['Qs', 'Jh', '2h', '8c']);
		expect(onTurn.ok).toBe(true);
		if (!onTurn.ok) return;
		expect(onTurn.liveCombos).toBe(1128);
		expect(onTurn.blockedCombos).toBe(198);
	});

	it('parses pairs, plus ranges, dash ranges, suited/offsuit/unpaired, explicit combos, and weights', () => {
		// TT+ = 5 pairs * 6 = 30 combos; AKs:0.5 = 4 * 0.5 = 2 combos; 76s-54s = 3*4 = 12 combos
		const res = parseRangePreview('TT+, AKs:0.5, 76s-54s', []);
		expect(res.ok).toBe(true);
		if (!res.ok) return;
		expect(res.totalCombos).toBeCloseTo(44, 6);
		const aks = res.grid.find((c) => c.label === 'AKs');
		expect(aks?.avgWeight).toBeCloseTo(0.5, 6);
		const s65 = res.grid.find((c) => c.label === '65s');
		expect(s65?.avgWeight).toBeCloseTo(1.0, 6);

		// Later token overrides earlier token
		const override = parseRangePreview('AA, AhAs:0.25', []);
		expect(override.ok).toBe(true);
		if (!override.ok) return;
		expect(override.totalCombos).toBeCloseTo(5.25, 6);
	});

	it('rejects malformed tokens, out-of-range weights, and fully blocked ranges', () => {
		expect(parseRangePreview('', []).ok).toBe(false);
		expect(parseRangePreview('ZZ', []).ok).toBe(false);
		expect(parseRangePreview('AA:1.5', []).ok).toBe(false);
		expect(parseRangePreview('AAs', []).ok).toBe(false);
		expect(parseRangePreview('AhAh', []).ok).toBe(false);
		expect(parseRangePreview('QsJh', ['Qs', 'Jh', '2h']).ok).toBe(false);
	});
});
