import { describe, expect, it } from 'vitest';
import { filterPreflopPresets, PREFLOP_PRESETS } from './presets.ts';
import {
	parseRangePreview,
	parseRangeWeights,
	serializeRangeWeights,
	weightsEqual
} from './range.ts';

describe('Preflop Range Preset Library (P3.1)', () => {
	it('validates every bundled preset range parses cleanly and round-trips through canonical serializer', () => {
		expect(PREFLOP_PRESETS.length).toBeGreaterThanOrEqual(20);
		const seenIds = new Set<string>();

		for (const preset of PREFLOP_PRESETS) {
			expect(seenIds.has(preset.id), `duplicate preset id: ${preset.id}`).toBe(false);
			seenIds.add(preset.id);

			expect(preset.startingPot).toBeGreaterThan(0);
			expect(preset.effectiveStack).toBeGreaterThan(0);

			const oop = parseRangePreview(preset.oopRange, []);
			expect(oop.ok, `${preset.id} OOP range failed: ${oop.ok ? '' : oop.error}`).toBe(true);
			if (oop.ok) {
				expect(oop.totalCombos).toBeGreaterThan(10);
				const compact = serializeRangeWeights(oop.weights);
				const reparsed = parseRangeWeights(compact);
				expect(reparsed.ok).toBe(true);
				if (reparsed.ok) {
					expect(weightsEqual(oop.weights, reparsed.weights)).toBe(true);
				}
			}

			const ip = parseRangePreview(preset.ipRange, []);
			expect(ip.ok, `${preset.id} IP range failed: ${ip.ok ? '' : ip.error}`).toBe(true);
			if (ip.ok) {
				expect(ip.totalCombos).toBeGreaterThan(10);
				const compact = serializeRangeWeights(ip.weights);
				const reparsed = parseRangeWeights(compact);
				expect(reparsed.ok).toBe(true);
				if (reparsed.ok) {
					expect(weightsEqual(ip.weights, reparsed.weights)).toBe(true);
				}
			}
		}
	});

	it('covers 6-max cash (50/100/200bb), HU cash (50/100/200bb), and MTT stack depths', () => {
		const sixMaxDepths = new Set(
			PREFLOP_PRESETS.filter((p) => p.format === '6max-cash').map((p) => p.stackBb)
		);
		expect([...sixMaxDepths].sort((a, b) => a - b)).toEqual([50, 100, 200]);

		const huDepths = new Set(
			PREFLOP_PRESETS.filter((p) => p.format === 'hu-cash').map((p) => p.stackBb)
		);
		expect([...huDepths].sort((a, b) => a - b)).toEqual([50, 100, 200]);

		const mttDepths = new Set(
			PREFLOP_PRESETS.filter((p) => p.format === 'mtt').map((p) => p.stackBb)
		);
		expect(mttDepths.size).toBeGreaterThanOrEqual(3);
	});

	it('filters presets accurately by search query, format, stack depth, and pot type', () => {
		const huDeep = filterPreflopPresets(PREFLOP_PRESETS, {
			format: 'hu-cash',
			stackBand: '200'
		});
		expect(huDeep.length).toBeGreaterThanOrEqual(1);
		expect(huDeep.every((p) => p.format === 'hu-cash' && p.stackBb === 200)).toBe(true);

		const threeBets = filterPreflopPresets(PREFLOP_PRESETS, {
			query: 'btn 3-bet',
			potType: '3bp'
		});
		expect(threeBets.length).toBeGreaterThanOrEqual(3);
		expect(threeBets.every((p) => p.potType === '3bp')).toBe(true);

		const mttShort = filterPreflopPresets(PREFLOP_PRESETS, {
			format: 'mtt',
			stackBand: '20-40'
		});
		expect(mttShort.length).toBeGreaterThanOrEqual(3);
		expect(mttShort.every((p) => p.format === 'mtt' && p.stackBb <= 40)).toBe(true);
	});
});
