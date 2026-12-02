/**
 * Pure node-locking math, linked frequency slider balancing, combo subset filtering,
 * local instant frequency-spread previews, and strict spot-fingerprint provenance.
 *
 * Provenance invariant (`reference/postflop-docs/ERRORS.md` #3): every captured lock
 * records the normalized spot fingerprint (board, ranges, pot, effective stack, sizings,
 * all-in threshold, raise cap, rake, and tournament block). Editing any of those
 * parameters changes the fingerprint so stale locks are flagged and never silently
 * applied to a modified tree.
 */

import type {
	BetSizings,
	ComboAnalysisEntry,
	DrawFlags,
	GridCellStrategy,
	LockSpreadMode,
	NodeAnalysisView,
	NodeLockConfig,
	NodeSnapshot,
	Player,
	Sizings,
	SolveConfig,
	StreetSizings
} from './api-types.ts';
import { comboToGridLabel, gridLabel, splitComboCards } from './grid.ts';

export type LockSelectionScope = 'all' | 'cells' | 'category';
export type LockSuitFilter = 'any' | 's' | 'h' | 'd' | 'c' | 'suited' | 'offsuit' | 'pair';

export interface LockSelectionFilter {
	scope: LockSelectionScope;
	cells: readonly string[];
	categoryKey: string | null;
	suitFilter: LockSuitFilter;
	pinnedComboIndex: number | null;
}

export interface PendingNodeLock {
	node: number;
	line: string;
	player: Player;
	strategy: number[];
	rangeFreqs: number[];
	mode: LockSpreadMode;
	summary: string;
	spotFingerprint: string;
}

function normalizeNumber(v: number | undefined, fallback: number): number {
	if (v === undefined || !Number.isFinite(v)) return fallback;
	return Number(v.toFixed(6));
}

function normalizeSizings(s: Sizings | undefined): { p: number[]; a: boolean } {
	if (!s) return { p: [], a: false };
	const p = (s.percents ?? [])
		.filter((x) => Number.isFinite(x) && x > 0)
		.map((x) => Number(x.toFixed(4)));
	return { p, a: Boolean(s.allin) };
}

function normalizeStreetSizings(st: StreetSizings | undefined) {
	return {
		b: normalizeSizings(st?.bet),
		r: normalizeSizings(st?.raise),
		d: normalizeSizings(st?.donk)
	};
}

function normalizeBetSizings(sz: BetSizings | undefined) {
	return {
		oop: {
			f: normalizeStreetSizings(sz?.oop?.flop),
			t: normalizeStreetSizings(sz?.oop?.turn),
			r: normalizeStreetSizings(sz?.oop?.river)
		},
		ip: {
			f: normalizeStreetSizings(sz?.ip?.flop),
			t: normalizeStreetSizings(sz?.ip?.turn),
			r: normalizeStreetSizings(sz?.ip?.river)
		}
	};
}

function normalizeBoardString(board: string): string {
	return board
		.trim()
		.split(/\s+/)
		.filter(Boolean)
		.map((c) => c.toLowerCase())
		.join(' ');
}

function normalizeRangeString(raw: string): string {
	return raw.trim().replace(/\s+/g, '');
}

/**
 * Computes a deterministic canonical fingerprint of a spot's game-tree & range geometry.
 *
 * Deliberately excludes solver convergence settings (`max_iterations`,
 * `target_exploitability`, DCFR params) and `locks` themselves so adjusting iteration
 * budget does not invalidate locks, while any change to board, ranges, pot, effective
 * stack, sizings, all-in threshold, raise cap, rake, or tournament ICM changes the
 * fingerprint immediately.
 */
export function computeSpotFingerprint(config: SolveConfig): string {
	const rake =
		config.rake && config.rake.percent > 0
			? {
					percent: normalizeNumber(config.rake.percent, 0),
					cap: normalizeNumber(config.rake.cap, 0)
				}
			: null;

	const tournament = config.tournament
		? {
				stacks: config.tournament.stacks.map((x) => normalizeNumber(x, 0)),
				payouts: config.tournament.payouts.map((x) => normalizeNumber(x, 0)),
				seats: [config.tournament.seats[0], config.tournament.seats[1]]
			}
		: null;

	const canonical = {
		board: normalizeBoardString(config.board),
		oop: normalizeRangeString(config.oop_range),
		ip: normalizeRangeString(config.ip_range),
		pot: normalizeNumber(config.starting_pot, 0),
		stack: normalizeNumber(config.effective_stack, 0),
		allin_threshold: normalizeNumber(config.allin_threshold, 67),
		raise_cap: Math.max(0, Math.round(config.raise_cap ?? 4)),
		sizings: normalizeBetSizings(config.sizings),
		rake,
		tournament
	};
	return JSON.stringify(canonical);
}

/**
 * Filters pending locks strictly against `currentFingerprint`, separating valid locks
 * from stale ones so stale locks can never be silently submitted on an edited spot.
 */
export function partitionLocksByProvenance(
	pending: readonly PendingNodeLock[],
	currentFingerprint: string
): { valid: PendingNodeLock[]; stale: PendingNodeLock[] } {
	const valid: PendingNodeLock[] = [];
	const stale: PendingNodeLock[] = [];
	for (const lock of pending) {
		if (lock.spotFingerprint === currentFingerprint) {
			valid.push(lock);
		} else {
			stale.push(lock);
		}
	}
	return { valid, stale };
}

/**
 * Builds canonical `[[locks]]` payloads for `SolveConfig.locks`, refusing any lock whose
 * `spotFingerprint` does not match `currentFingerprint`.
 */
export function buildNodeLocksForSolve(
	pending: readonly PendingNodeLock[],
	currentFingerprint: string
): { locks: NodeLockConfig[]; staleCount: number } {
	const { valid, stale } = partitionLocksByProvenance(pending, currentFingerprint);
	return {
		locks: valid.map((item) => ({
			line: item.line,
			player: item.player,
			strategy: item.strategy.map((v) => Number(v.toFixed(6)))
		})),
		staleCount: stale.length
	};
}

/**
 * Linked action-frequency slider balancer: sets `freqs[changedIndex]` to `nextValue`
 * (clamped within `[0, 1 - sum(otherPinned)]`) and redistributes the remaining mass
 * across unpinned actions proportionally so the result always sums to `1.0`.
 */
export function balanceActionFreqs(
	freqs: readonly number[],
	changedIndex: number,
	nextValue: number,
	pinned?: readonly boolean[]
): number[] {
	const n = freqs.length;
	if (n === 0) return [];
	if (n === 1) return [1];

	const clampedIdx = Math.max(0, Math.min(n - 1, changedIndex));
	const out = freqs.map((v) => (Number.isFinite(v) ? Math.max(0, v) : 0));

	let otherPinnedSum = 0;
	const freeIndices: number[] = [];
	for (let i = 0; i < n; i += 1) {
		if (i === clampedIdx) continue;
		if (pinned?.[i]) {
			otherPinnedSum += out[i]!;
		} else {
			freeIndices.push(i);
		}
	}

	const maxForChanged = Math.max(0, 1 - otherPinnedSum);
	const v = Math.max(0, Math.min(maxForChanged, Number.isFinite(nextValue) ? nextValue : 0));
	out[clampedIdx] = v;

	const remaining = Math.max(0, 1 - otherPinnedSum - v);
	if (freeIndices.length === 0) {
		// All other actions are pinned; clamp changedIndex to exact remainder.
		out[clampedIdx] = Math.max(0, 1 - otherPinnedSum);
		return normalizeVector(out);
	}

	let freeSum = 0;
	for (const idx of freeIndices) {
		freeSum += out[idx]!;
	}
	if (freeSum > 1e-9) {
		const scale = remaining / freeSum;
		for (const idx of freeIndices) {
			out[idx] = out[idx]! * scale;
		}
	} else {
		const each = remaining / freeIndices.length;
		for (const idx of freeIndices) {
			out[idx] = each;
		}
	}
	return normalizeVector(out);
}

function normalizeVector(vals: number[]): number[] {
	const sum = vals.reduce((acc, x) => acc + Math.max(0, x), 0);
	if (sum <= 1e-12) {
		return vals.map(() => 1 / vals.length);
	}
	return vals.map((x) => Math.max(0, x) / sum);
}

/**
 * Checks whether a two-card combo (`"AhKh"`) matches a suit filter.
 */
export function comboMatchesSuitFilter(cards: string, filter: LockSuitFilter): boolean {
	if (filter === 'any') return true;
	const [c1, c2] = splitComboCards(cards);
	const r1 = (c1[0] ?? '').toUpperCase();
	const r2 = (c2[0] ?? '').toUpperCase();
	const s1 = (c1[1] ?? '').toLowerCase();
	const s2 = (c2[1] ?? '').toLowerCase();
	if (filter === 'pair') return r1 === r2;
	if (filter === 'suited') return r1 !== r2 && s1 === s2;
	if (filter === 'offsuit') return r1 !== r2 && s1 !== s2;
	return s1 === filter || s2 === filter;
}

/**
 * Checks whether a combo's analysis entry matches a made-hand or draw category key.
 */
export function comboMatchesCategoryKey(
	entry: Pick<ComboAnalysisEntry, 'category'>,
	key: string
): boolean {
	if (entry.category.made === key) return true;
	const draws: DrawFlags = entry.category.draws;
	switch (key) {
		case 'flush_draw':
			return draws.flush_draw;
		case 'backdoor_flush_draw':
			return draws.backdoor_flush_draw;
		case 'oesd':
			return draws.oesd;
		case 'gutshot':
			return draws.gutshot;
		case 'combo_draw':
			return draws.combo_draw;
		default:
			return false;
	}
}

/**
 * Resolves the live combo slot indices (`0..snapshot.combos.length`) targeted by `filter`.
 */
export function filterComboSlots(
	snapshot: NodeSnapshot,
	analysis: NodeAnalysisView | null,
	filter: LockSelectionFilter
): number[] {
	const combos = snapshot.combos;
	if (filter.pinnedComboIndex !== null) {
		const slot = combos.findIndex((c) => c.index === filter.pinnedComboIndex);
		return slot >= 0 ? [slot] : [];
	}

	const cellSet = filter.scope === 'cells' ? new Set(filter.cells) : null;
	const analysisByIndex =
		filter.scope === 'category' && analysis
			? new Map(analysis.combos.map((c) => [c.index, c]))
			: null;

	const slots: number[] = [];
	for (let i = 0; i < combos.length; i += 1) {
		const combo = combos[i]!;
		if (!comboMatchesSuitFilter(combo.cards, filter.suitFilter)) continue;

		if (filter.scope === 'cells' && cellSet) {
			if (!cellSet.has(comboToGridLabel(combo.cards))) continue;
		} else if (filter.scope === 'category' && filter.categoryKey) {
			const entry = analysisByIndex?.get(combo.index);
			if (!entry || !comboMatchesCategoryKey(entry, filter.categoryKey)) continue;
		}
		slots.push(i);
	}
	return slots;
}

/**
 * Computes reach-weighted aggregate action frequencies over `slots` (or all combos if omitted).
 */
export function aggregateStrategyFreqs(
	strategy: readonly number[],
	numActions: number,
	combos: readonly { weight: number }[],
	slots?: readonly number[]
): number[] {
	const nh = combos.length;
	if (numActions <= 0 || nh === 0) return [];
	const indices = slots ?? Array.from({ length: nh }, (_, i) => i);
	if (indices.length === 0) return new Array(numActions).fill(0);

	let total = 0;
	for (const i of indices) {
		total += Math.max(0, combos[i]?.weight ?? 0);
	}
	const uniform = total <= 1e-12;
	const denom = uniform ? indices.length : total;

	const out = new Array<number>(numActions).fill(0);
	for (let a = 0; a < numActions; a += 1) {
		let sum = 0;
		const base = a * nh;
		for (const i of indices) {
			const w = uniform ? 1 : Math.max(0, combos[i]?.weight ?? 0);
			sum += w * (strategy[base + i] ?? 0);
		}
		out[a] = sum / denom;
	}
	return out;
}

/**
 * Local IPF (Proportional scale) over `selectedSlots` for instant 60fps UI slider previews.
 */
export function applyLocalProportionalSpread(
	baseStrategy: readonly number[],
	combos: readonly { weight: number }[],
	selectedSlots: readonly number[],
	targetFreqs: readonly number[],
	numActions: number
): number[] {
	const nh = combos.length;
	const out = [...baseStrategy];
	const k = selectedSlots.length;
	if (k === 0 || numActions === 0 || nh === 0) return out;

	const target = normalizeVector([...targetFreqs]);
	const sub = new Float64Array(numActions * k);
	const weights = new Float64Array(k);
	let totalW = 0;
	for (let j = 0; j < k; j += 1) {
		const slot = selectedSlots[j]!;
		const w = Math.max(0, combos[slot]?.weight ?? 0);
		weights[j] = w;
		totalW += w;
		let activeMass = 0;
		for (let a = 0; a < numActions; a += 1) {
			const p = Math.max(0, baseStrategy[a * nh + slot] ?? 0);
			sub[a * k + j] = p;
			if (target[a]! > 1e-9) activeMass += p;
		}
		if (activeMass <= 1e-12) {
			for (let a = 0; a < numActions; a += 1) {
				sub[a * k + j] = target[a]!;
			}
		}
	}
	const uniform = totalW <= 1e-12;

	// Lift zero-mass targeted actions with a tiny floor.
	for (let a = 0; a < numActions; a += 1) {
		if (target[a]! <= 1e-9) continue;
		let aMass = 0;
		for (let j = 0; j < k; j += 1) {
			const w = uniform ? 1 : weights[j]!;
			aMass += w * sub[a * k + j]!;
		}
		if (aMass <= 1e-12) {
			for (let j = 0; j < k; j += 1) {
				let s = 0;
				for (let b = 0; b < numActions; b += 1) {
					const v = target[b]! > 1e-9 ? 0.98 * sub[b * k + j]! + 0.02 * target[b]! : 0;
					sub[b * k + j] = v;
					s += v;
				}
				if (s > 1e-12) {
					for (let b = 0; b < numActions; b += 1) {
						sub[b * k + j] = sub[b * k + j]! / s;
					}
				}
			}
		}
	}

	const m = new Float64Array(numActions);
	for (let a = 0; a < numActions; a += 1) {
		m[a] = target[a]! > 1e-9 ? 1 : 0;
	}
	const agg = new Float64Array(numActions);

	for (let iter = 0; iter < 250; iter += 1) {
		agg.fill(0);
		let tot = 0;
		for (let j = 0; j < k; j += 1) {
			const w = uniform ? 1 : weights[j]!;
			if (w <= 0) continue;
			let denom = 0;
			for (let a = 0; a < numActions; a += 1) {
				denom += m[a]! * sub[a * k + j]!;
			}
			if (denom <= 1e-12) continue;
			tot += w;
			for (let a = 0; a < numActions; a += 1) {
				agg[a] = agg[a]! + (w * m[a]! * sub[a * k + j]!) / denom;
			}
		}
		if (tot <= 1e-12) break;
		let maxErr = 0;
		for (let a = 0; a < numActions; a += 1) {
			if (target[a]! <= 1e-9) continue;
			const f = agg[a]! / tot;
			maxErr = Math.max(maxErr, Math.abs(f - target[a]!));
			if (f > 1e-9) {
				m[a] = m[a]! * (target[a]! / f);
			}
		}
		let mSum = 0;
		for (let a = 0; a < numActions; a += 1) mSum += m[a]!;
		if (mSum > 1e-12) {
			const sc = numActions / mSum;
			for (let a = 0; a < numActions; a += 1) m[a] = m[a]! * sc;
		}
		if (maxErr < 1e-4) break;
	}

	for (let j = 0; j < k; j += 1) {
		const slot = selectedSlots[j]!;
		let s = 0;
		for (let a = 0; a < numActions; a += 1) {
			const v = m[a]! * sub[a * k + j]!;
			sub[a * k + j] = v;
			s += v;
		}
		for (let a = 0; a < numActions; a += 1) {
			out[a * nh + slot] = s > 1e-12 ? sub[a * k + j]! / s : target[a]!;
		}
	}
	return out;
}

/**
 * Local KL-regularized Least-EV-Loss spread over `selectedSlots` using per-action EVs
 * from `NodeAnalysisView`, matching `engine::fit::fit_least_loss`.
 */
export function applyLocalLeastEvLossSpread(
	baseStrategy: readonly number[],
	snapshot: NodeSnapshot,
	analysis: NodeAnalysisView | null,
	selectedSlots: readonly number[],
	targetFreqs: readonly number[],
	numActions: number
): number[] {
	const nh = snapshot.combos.length;
	const k = selectedSlots.length;
	const out = [...baseStrategy];
	if (k === 0 || numActions === 0 || nh === 0) return out;
	if (!analysis) {
		return applyLocalProportionalSpread(
			baseStrategy,
			snapshot.combos,
			selectedSlots,
			targetFreqs,
			numActions
		);
	}

	const target = normalizeVector([...targetFreqs]);
	const active = target.map((t) => t > 1e-9);
	const nActive = Math.max(1, active.filter(Boolean).length);
	const tau = Math.max(1e-6, 0.0025 * Math.max(snapshot.node.pot, 1));
	const analysisByIndex = new Map(analysis.combos.map((c) => [c.index, c]));

	const reach = new Float64Array(k);
	const valid = new Float64Array(k);
	let rsum = 0;
	for (let j = 0; j < k; j += 1) {
		const combo = snapshot.combos[selectedSlots[j]!]!;
		const r = Math.max(0, combo.weight);
		reach[j] = r;
		rsum += r;
		const entry = analysisByIndex.get(combo.index);
		valid[j] = entry && r > 1e-12 ? Math.max(0, entry.ev_weight / r) : 1;
	}
	if (rsum <= 1e-12) {
		reach.fill(1);
		rsum = k;
	}

	let wn = 0;
	let wd = 0;
	for (let j = 0; j < k; j += 1) {
		if (valid[j]! > 0) {
			wn += reach[j]! * valid[j]!;
			wd += reach[j]!;
		}
	}
	const wbar = wd > 0 && wn > 0 ? wn / wd : 1;
	const w = new Float64Array(k);
	for (let j = 0; j < k; j += 1) {
		w[j] = Math.max(1e-6, valid[j]! / wbar);
	}

	const lb = new Float64Array(numActions * k);
	lb.fill(Number.NEGATIVE_INFINITY);
	for (let j = 0; j < k; j += 1) {
		const slot = selectedSlots[j]!;
		const combo = snapshot.combos[slot]!;
		const aevs = analysisByIndex.get(combo.index)?.action_evs ?? null;
		let best = Number.NEGATIVE_INFINITY;
		if (aevs) {
			for (let a = 0; a < numActions; a += 1) {
				const v = aevs[a];
				if (active[a] && v !== null && v !== undefined && Number.isFinite(v)) {
					best = Math.max(best, v);
				}
			}
		}
		let psum = 0;
		for (let a = 0; a < numActions; a += 1) {
			if (active[a]) psum += Math.max(0, baseStrategy[a * nh + slot] ?? 0);
		}
		for (let a = 0; a < numActions; a += 1) {
			if (!active[a]) continue;
			const pRaw =
				psum > 1e-12 ? Math.max(0, baseStrategy[a * nh + slot] ?? 0) / psum : 1 / nActive;
			const p = 0.98 * pRaw + 0.02 / nActive;
			const v = aevs?.[a];
			const gap =
				v !== null && v !== undefined && Number.isFinite(v) && Number.isFinite(best) ? v - best : 0;
			lb[a * k + j] = Math.log(p) + gap / tau;
		}
	}

	const buf = new Float64Array(numActions * k);
	const evalStrat = (lam: Float64Array) => {
		for (let j = 0; j < k; j += 1) {
			const inv = 1 / (w[j]! * tau);
			let m = Number.NEGATIVE_INFINITY;
			for (let a = 0; a < numActions; a += 1) {
				if (active[a]) m = Math.max(m, lb[a * k + j]! + lam[a]! * inv);
			}
			let s = 0;
			for (let a = 0; a < numActions; a += 1) {
				const v = active[a] ? Math.exp(lb[a * k + j]! + lam[a]! * inv - m) : 0;
				buf[a * k + j] = v;
				s += v;
			}
			for (let a = 0; a < numActions; a += 1) {
				buf[a * k + j] = buf[a * k + j]! / s;
			}
		}
	};

	const freqOf = (lam: Float64Array, a: number): number => {
		evalStrat(lam);
		let f = 0;
		for (let j = 0; j < k; j += 1) {
			f += reach[j]! * buf[a * k + j]!;
		}
		return f / rsum;
	};

	const lam = new Float64Array(numActions);
	if (nActive > 1) {
		const first = active.findIndex(Boolean);
		const others: number[] = [];
		for (let a = 0; a < numActions; a += 1) {
			if (active[a] && a !== first) others.push(a);
		}
		const probe = new Float64Array(numActions);
		for (let cycle = 0; cycle < 45; cycle += 1) {
			for (const a of others) {
				const t = target[a]!;
				let lo = lam[a]! - tau;
				let hi = lam[a]! + tau;
				probe.set(lam);
				for (let b = 0; b < 60; b += 1) {
					probe[a] = lo;
					if (freqOf(probe, a) <= t) break;
					lo -= (hi - lo) * 2;
				}
				for (let b = 0; b < 60; b += 1) {
					probe[a] = hi;
					if (freqOf(probe, a) >= t) break;
					hi += (hi - lo) * 2;
				}
				for (let b = 0; b < 50; b += 1) {
					const mid = 0.5 * (lo + hi);
					probe[a] = mid;
					if (freqOf(probe, a) < t) lo = mid;
					else hi = mid;
				}
				lam[a] = 0.5 * (lo + hi);
			}
			evalStrat(lam);
			let err = 0;
			for (const a of others) {
				let f = 0;
				for (let j = 0; j < k; j += 1) f += reach[j]! * buf[a * k + j]!;
				err = Math.max(err, Math.abs(f / rsum - target[a]!));
			}
			if (err < 1e-6 || others.length === 1) break;
		}
	}

	evalStrat(lam);
	for (let j = 0; j < k; j += 1) {
		const slot = selectedSlots[j]!;
		for (let a = 0; a < numActions; a += 1) {
			out[a * nh + slot] = buf[a * k + j]!;
		}
	}
	return applyLocalProportionalSpread(out, snapshot.combos, selectedSlots, target, numActions);
}

/**
 * Applies `direct`, `proportional`, or `least_ev_loss` locally for instant slider feedback.
 */
export function applyLocalLockSpread(
	baseStrategy: readonly number[],
	snapshot: NodeSnapshot,
	analysis: NodeAnalysisView | null,
	selectedSlots: readonly number[],
	targetFreqs: readonly number[],
	mode: LockSpreadMode
): number[] {
	const numActions = snapshot.node.actions?.length ?? 0;
	const nh = snapshot.combos.length;
	if (selectedSlots.length === 0 || numActions === 0 || nh === 0) return [...baseStrategy];

	if (mode === 'direct') {
		const target = normalizeVector([...targetFreqs]);
		const out = [...baseStrategy];
		for (const slot of selectedSlots) {
			for (let a = 0; a < numActions; a += 1) {
				out[a * nh + slot] = target[a]!;
			}
		}
		return out;
	}
	if (mode === 'proportional') {
		return applyLocalProportionalSpread(
			baseStrategy,
			snapshot.combos,
			selectedSlots,
			targetFreqs,
			numActions
		);
	}
	// Both `least_ev_loss` and instant preview fallback for `least_exploitable` start from EV-loss fit.
	return applyLocalLeastEvLossSpread(
		baseStrategy,
		snapshot,
		analysis,
		selectedSlots,
		targetFreqs,
		numActions
	);
}

/**
 * Rebuilds a 169-cell 13×13 `GridCellStrategy[]` from a flat action-major strategy
 * array so `StrategyGrid` previews pending lock edits live without waiting for a solve.
 */
export function buildGridFromFlatStrategy(
	snapshot: NodeSnapshot,
	strategy: readonly number[],
	numActions: number
): GridCellStrategy[] {
	const nh = snapshot.combos.length;
	const slotsByLabel = new Map<string, number[]>();
	for (let i = 0; i < nh; i += 1) {
		const lbl = comboToGridLabel(snapshot.combos[i]!.cards);
		const arr = slotsByLabel.get(lbl);
		if (arr) arr.push(i);
		else slotsByLabel.set(lbl, [i]);
	}

	const grid: GridCellStrategy[] = [];
	for (let row = 0; row < 13; row += 1) {
		for (let col = 0; col < 13; col += 1) {
			const label = gridLabel(row, col);
			const slots = slotsByLabel.get(label) ?? [];
			let reach = 0;
			for (const s of slots) {
				reach += Math.max(0, snapshot.combos[s]?.weight ?? 0);
			}
			let actionFreqs: number[] | null = null;
			if (reach > 0 && numActions > 0) {
				actionFreqs = [];
				for (let a = 0; a < numActions; a += 1) {
					let sum = 0;
					const base = a * nh;
					for (const s of slots) {
						sum += Math.max(0, snapshot.combos[s]?.weight ?? 0) * (strategy[base + s] ?? 0);
					}
					actionFreqs.push(sum / reach);
				}
			}
			grid.push({
				row,
				col,
				label,
				combo_count: slots.length,
				reach,
				action_freqs: actionFreqs
			});
		}
	}
	return grid;
}

export function spreadModeLabel(mode: LockSpreadMode): string {
	switch (mode) {
		case 'direct':
			return 'Direct Set';
		case 'proportional':
			return 'Proportional Scale';
		case 'least_ev_loss':
			return 'Least EV Loss';
		case 'least_exploitable':
			return 'Least Exploitable';
	}
}
