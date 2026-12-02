import { describe, expect, it } from 'vitest';
import {
	buildRangePreviewFromWeights,
	cellCombos,
	getCellComboDetails,
	NUM_COMBOS,
	parseRangePreview,
	parseRangeWeights,
	serializeRangeWeights,
	setCellWeight,
	setComboWeight,
	shouldEraseCellOnClick,
	weightsEqual
} from './range.ts';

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
		expect(onTurn.maxLiveCombos).toBe(1128);
		expect(onTurn.livePctOfUnblocked).toBeCloseTo(100, 6);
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
		expect(aks?.hasSuitSplit).toBe(false);
		const s65 = res.grid.find((c) => c.label === '65s');
		expect(s65?.avgWeight).toBeCloseTo(1.0, 6);

		// Later token overrides earlier token
		const override = parseRangePreview('AA, AhAs:0.25', []);
		expect(override.ok).toBe(true);
		if (!override.ok) return;
		expect(override.totalCombos).toBeCloseTo(5.25, 6);
		const aa = override.grid.find((c) => c.label === 'AA');
		expect(aa?.hasSuitSplit).toBe(true);
	});

	it('rejects malformed tokens, out-of-range weights, and fully blocked ranges', () => {
		expect(parseRangePreview('', []).ok).toBe(false);
		expect(parseRangePreview('ZZ', []).ok).toBe(false);
		expect(parseRangePreview('AA:1.5', []).ok).toBe(false);
		expect(parseRangePreview('AAs', []).ok).toBe(false);
		expect(parseRangePreview('AhAh', []).ok).toBe(false);
		expect(parseRangePreview('QsJh', ['Qs', 'Jh', '2h']).ok).toBe(false);
	});

	it('flags partially and fully board-blocked cells accurately', () => {
		const res = parseRangePreview('AA,QQ,QJs', ['As', 'Ad', 'Ac']);
		expect(res.ok).toBe(true);
		if (!res.ok) return;
		// Three aces on board block all 6 combos of AA!
		const aa = res.grid.find((c) => c.label === 'AA')!;
		expect(aa.liveCombos).toBe(0);
		expect(aa.blockedCount).toBe(6);
		expect(aa.fullyBlocked).toBe(true);
		expect(aa.partiallyBlocked).toBe(false);

		const onBoard = parseRangePreview('QQ,QJs', ['Qs', 'Jh', '2h']);
		expect(onBoard.ok).toBe(true);
		if (!onBoard.ok) return;
		const qq = onBoard.grid.find((c) => c.label === 'QQ')!;
		expect(qq.liveCombos).toBe(3);
		expect(qq.blockedCount).toBe(3);
		expect(qq.partiallyBlocked).toBe(true);
		const qjs = onBoard.grid.find((c) => c.label === 'QJs')!;
		expect(qjs.liveCombos).toBe(2);
		expect(qjs.blockedCount).toBe(2);
	});
});

describe('Compact canonical serializer & suit-level editor helpers (P3.1)', () => {
	it('serializes empty, random, plus runs, dash runs, and weighted runs compactly', () => {
		expect(serializeRangeWeights(new Float32Array(NUM_COMBOS))).toBe('');

		const allOnes = new Float32Array(NUM_COMBOS);
		allOnes.fill(1.0);
		expect(serializeRangeWeights(allOnes)).toBe('random');

		const parsed = parseRangeWeights(
			'AA,KK,QQ,JJ,TT,99:0.5,88:0.5,77:0.5,AKs,AQs,AJs,A5s,A4s,A3s,AKo:0.75,AQo:0.75'
		);
		expect(parsed.ok).toBe(true);
		if (!parsed.ok) return;

		const compact = serializeRangeWeights(parsed.weights);
		expect(compact).toBe('TT+,99-77:0.5,AJs+,A5s-A3s,AQo+:0.75');

		const reparsed = parseRangeWeights(compact);
		expect(reparsed.ok).toBe(true);
		if (!reparsed.ok) return;
		expect(weightsEqual(parsed.weights, reparsed.weights)).toBe(true);
	});

	it('round-trips suit-level combo weights losslessly', () => {
		let w: Float32Array = new Float32Array(NUM_COMBOS);
		const aksCombos = cellCombos(0, 1); // AKs: AsKs, AhKh, AdKd, AcKc
		expect(aksCombos.map((c) => c.label)).toEqual(['AsKs', 'AhKh', 'AdKd', 'AcKc']);
		w = setComboWeight(w, aksCombos[1]!.index, 1.0); // AhKh
		w = setComboWeight(w, aksCombos[2]!.index, 0.5); // AdKd

		const text = serializeRangeWeights(w);
		expect(text).toBe('AhKh,AdKd:0.5');

		const reparsed = parseRangeWeights(text);
		expect(reparsed.ok).toBe(true);
		if (!reparsed.ok) return;
		expect(weightsEqual(w, reparsed.weights)).toBe(true);

		const preview = buildRangePreviewFromWeights(reparsed.weights, ['Qs', 'Jh', '2h']);
		const aks = preview.grid.find((c) => c.label === 'AKs')!;
		expect(aks.hasSuitSplit).toBe(true);
		expect(aks.weightedLiveCombos).toBeCloseTo(1.5, 5);
		expect(aks.avgWeight).toBeCloseTo(1.5 / 4, 5);
	});

	it('toggles erase mode when clicking a cell already at brush weight', () => {
		let w: Float32Array = new Float32Array(NUM_COMBOS);
		expect(shouldEraseCellOnClick(w, 0, 0, 0.75)).toBe(false);

		w = setCellWeight(w, 0, 0, 0.75);
		expect(shouldEraseCellOnClick(w, 0, 0, 0.75)).toBe(true);
		expect(shouldEraseCellOnClick(w, 0, 0, 1.0)).toBe(false);

		// Suit combo details mark board cards blocked
		const details = getCellComboDetails(w, 0, 0, ['As', 'Kh', '2c']);
		expect(details).toHaveLength(6);
		expect(details.filter((d) => d.blocked)).toHaveLength(3);
		expect(details.filter((d) => !d.blocked)).toHaveLength(3);
	});
});
