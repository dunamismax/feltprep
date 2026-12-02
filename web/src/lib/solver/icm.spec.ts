import { describe, expect, it } from 'vitest';
import { icmWorkEstimate, validateTournamentConfig } from './icm.ts';

describe('Client-side Tournament ICM validation', () => {
	it('accepts a valid 6-seat SNG spot matching effective_stack', () => {
		const res = validateTournamentConfig(
			{
				stacks: [3000, 1500, 1500, 900, 600, 1100],
				payouts: [500, 300, 200],
				seats: [1, 3]
			},
			900,
			0
		);
		expect(res.ok).toBe(true);
		expect(res.error).toBeNull();
		expect(res.workEstimate).toBeGreaterThan(0);
	});

	it('rejects mismatched shorter seat, rake + ICM, non-monotonic payouts, and work-budget overflow', () => {
		expect(
			validateTournamentConfig(
				{ stacks: [1500, 900, 600], payouts: [65, 35], seats: [0, 1] },
				1000,
				0
			).ok
		).toBe(false);

		expect(
			validateTournamentConfig(
				{ stacks: [1500, 900, 600], payouts: [65, 35], seats: [0, 1] },
				900,
				5
			).ok
		).toBe(false);

		expect(
			validateTournamentConfig(
				{ stacks: [1500, 900, 600], payouts: [35, 65], seats: [0, 1] },
				900,
				0
			).ok
		).toBe(false);

		// 16 seats paying 6 exceeds ICM_WORK_BUDGET (1e7)
		const stacks16 = Array.from({ length: 16 }, () => 1000);
		const payouts6 = [35, 25, 18, 12, 6, 4];
		expect(icmWorkEstimate(16, 16, 6)).toBeGreaterThan(1e7);
		const over = validateTournamentConfig(
			{ stacks: stacks16, payouts: payouts6, seats: [0, 1] },
			1000,
			0
		);
		expect(over.ok).toBe(false);
		expect(over.error).toContain('budget');
	});
});
