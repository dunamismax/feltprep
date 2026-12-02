/**
 * Client-side Tournament ICM validation mirroring `engine/src/config.rs::Tournament::validate`
 * and `engine/src/icm.rs::work_estimate`.
 */

import type { TournamentConfig } from './api-types.ts';

export const MAX_ICM_SEATS = 32;
export const ICM_WORK_BUDGET = 1e7;
const STACK_EPS = 1e-9;

export function icmWorkEstimate(seats: number, alive: number, places: number): number {
	let states = 0;
	let binom = 1;
	const limit = Math.min(places, alive + 1);
	for (let k = 0; k < limit; k += 1) {
		states += binom;
		binom = (binom * (alive - k)) / (k + 1);
	}
	return states * seats * (2 * seats * seats + 1);
}

export interface TournamentValidationResult {
	ok: boolean;
	error: string | null;
	workEstimate: number;
}

export function validateTournamentConfig(
	t: TournamentConfig,
	effectiveStack: number,
	rakePercent: number
): TournamentValidationResult {
	const n = t.stacks.length;
	if (n < 2 || n > MAX_ICM_SEATS) {
		return {
			ok: false,
			error: `Tournament stacks must list 2 to ${MAX_ICM_SEATS} seats (got ${n}).`,
			workEstimate: 0
		};
	}
	for (let i = 0; i < n; i += 1) {
		const s = t.stacks[i]!;
		if (!Number.isFinite(s) || s < 0) {
			return {
				ok: false,
				error: `Seat ${i} stack must be finite and non-negative.`,
				workEstimate: 0
			};
		}
	}
	const alive = t.stacks.filter((s) => s > 0).length;
	if (alive < 2) {
		return {
			ok: false,
			error: `At least two seats must have positive chip stacks (got ${alive}).`,
			workEstimate: 0
		};
	}
	if (t.payouts.length === 0) {
		return {
			ok: false,
			error: 'List at least first prize in tournament payouts.',
			workEstimate: 0
		};
	}
	if (t.payouts.length > alive) {
		return {
			ok: false,
			error: `Payouts list ${t.payouts.length} places, but only ${alive} seats still have chips.`,
			workEstimate: 0
		};
	}
	let pool = 0;
	for (let i = 0; i < t.payouts.length; i += 1) {
		const p = t.payouts[i]!;
		if (!Number.isFinite(p) || p < 0) {
			return {
				ok: false,
				error: `Payout #${i + 1} must be finite and non-negative.`,
				workEstimate: 0
			};
		}
		if (i > 0 && p > t.payouts[i - 1]!) {
			return {
				ok: false,
				error: `Payouts must be non-increasing down the ladder (place ${i + 1} exceeds place ${i}).`,
				workEstimate: 0
			};
		}
		pool += p;
	}
	if (pool <= 0) {
		return {
			ok: false,
			error: 'Tournament prize pool must sum to a positive number.',
			workEstimate: 0
		};
	}
	const [oopSeat, ipSeat] = t.seats;
	if (
		!Number.isInteger(oopSeat) ||
		!Number.isInteger(ipSeat) ||
		oopSeat < 0 ||
		oopSeat >= n ||
		ipSeat < 0 ||
		ipSeat >= n
	) {
		return {
			ok: false,
			error: `OOP and IP seat indices must be between 0 and ${n - 1}.`,
			workEstimate: 0
		};
	}
	if (oopSeat === ipSeat) {
		return {
			ok: false,
			error: 'OOP and IP seat indices must refer to two different seats.',
			workEstimate: 0
		};
	}
	const oopStack = t.stacks[oopSeat]!;
	const ipStack = t.stacks[ipSeat]!;
	if (oopStack < effectiveStack - STACK_EPS || ipStack < effectiveStack - STACK_EPS) {
		return {
			ok: false,
			error: `Neither in-hand seat (${oopStack}, ${ipStack}) may be shorter than effective stack (${effectiveStack}).`,
			workEstimate: 0
		};
	}
	const shorter = Math.min(oopStack, ipStack);
	if (Math.abs(shorter - effectiveStack) > STACK_EPS) {
		return {
			ok: false,
			error: `The shorter in-hand seat (${shorter}) must equal effective stack (${effectiveStack}).`,
			workEstimate: 0
		};
	}
	if (rakePercent !== 0) {
		return {
			ok: false,
			error: 'Tournament ICM pots are not raked; disable rake to enable ICM.',
			workEstimate: 0
		};
	}
	const work = icmWorkEstimate(n, alive, t.payouts.length);
	if (work > ICM_WORK_BUDGET) {
		return {
			ok: false,
			error: `ICM DP cost (${work.toExponential(2)} ops) exceeds the ${ICM_WORK_BUDGET.toExponential(0)} budget. Reduce seats or paid places.`,
			workEstimate: work
		};
	}
	return { ok: true, error: null, workEstimate: work };
}
