/**
 * Client-side PioSOLVER / Equilab range parser mirroring `engine/src/range.rs`.
 *
 * Produces exact 1,326-combo weights, live dead-card filtered combo counts against a
 * board, and a 169-cell 13x13 preview grid for the Spot Setup view.
 */

import { RANKS } from '#lib/art/manifest.ts';

export const NUM_COMBOS = 1326;
const NUM_CARDS = 52;
const ENGINE_RANKS = ['2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A'] as const;
const ENGINE_SUITS = ['c', 'd', 'h', 's'] as const;

export function makeCard(rank: number, suit: number): number {
	return rank * 4 + suit;
}

export function parseCardCode(tok: string): number | null {
	const t = tok.trim();
	if (t.length !== 2) return null;
	const r = ENGINE_RANKS.indexOf(t[0]!.toUpperCase() as (typeof ENGINE_RANKS)[number]);
	const s = ENGINE_SUITS.indexOf(t[1]!.toLowerCase() as (typeof ENGINE_SUITS)[number]);
	if (r < 0 || s < 0) return null;
	return makeCard(r, s);
}

function rowStart(lo: number): number {
	const n1 = NUM_CARDS - 1;
	return lo * n1 - ((lo * lo - lo) >> 1);
}

export function comboIndex(a: number, b: number): number {
	const lo = a < b ? a : b;
	const hi = a < b ? b : a;
	return rowStart(lo) + (hi - lo - 1);
}

export function comboCards(idx: number): [number, number] {
	let lo = 0;
	while (lo + 1 < NUM_CARDS && rowStart(lo + 1) <= idx) {
		lo += 1;
	}
	const hi = idx - rowStart(lo) + lo + 1;
	return [lo, hi];
}

function parseRank(ch: string): number | null {
	const idx = ENGINE_RANKS.indexOf(ch.toUpperCase() as (typeof ENGINE_RANKS)[number]);
	return idx >= 0 ? idx : null;
}

type BaseShape =
	| { kind: 'pair'; r: number }
	| { kind: 'suited'; hi: number; lo: number }
	| { kind: 'offsuit'; hi: number; lo: number }
	| { kind: 'both'; hi: number; lo: number }
	| { kind: 'explicit'; a: number; b: number };

function parseBase(raw: string): BaseShape {
	const t = raw.trim();
	if (t.length === 4) {
		const c1 = parseCardCode(t.slice(0, 2));
		const c2 = parseCardCode(t.slice(2, 4));
		if (c1 !== null && c2 !== null) {
			if (c1 === c2) {
				throw new Error(`"${raw}": explicit combo repeats the same card`);
			}
			return { kind: 'explicit', a: c1, b: c2 };
		}
	}
	if (t.length === 2) {
		const r1 = parseRank(t[0]!);
		const r2 = parseRank(t[1]!);
		if (r1 === null || r2 === null) {
			throw new Error(`"${raw}": unknown rank`);
		}
		if (r1 === r2) return { kind: 'pair', r: r1 };
		return { kind: 'both', hi: Math.max(r1, r2), lo: Math.min(r1, r2) };
	}
	if (t.length === 3) {
		const r1 = parseRank(t[0]!);
		const r2 = parseRank(t[1]!);
		if (r1 === null || r2 === null) {
			throw new Error(`"${raw}": unknown rank`);
		}
		if (r1 === r2) {
			throw new Error(`"${raw}": a pair cannot take an s/o suffix`);
		}
		const hi = Math.max(r1, r2);
		const lo = Math.min(r1, r2);
		const suffix = t[2]!.toLowerCase();
		if (suffix === 's') return { kind: 'suited', hi, lo };
		if (suffix === 'o') return { kind: 'offsuit', hi, lo };
		throw new Error(`"${raw}": expected suffix 's' or 'o', found "${t[2]}"`);
	}
	throw new Error(`"${raw}": unrecognized range token`);
}

function shapeCombos(shape: BaseShape): Array<[number, number]> {
	switch (shape.kind) {
		case 'pair': {
			const out: Array<[number, number]> = [];
			for (let s1 = 0; s1 < 4; s1 += 1) {
				for (let s2 = s1 + 1; s2 < 4; s2 += 1) {
					out.push([makeCard(shape.r, s1), makeCard(shape.r, s2)]);
				}
			}
			return out;
		}
		case 'suited':
			return [0, 1, 2, 3].map((s) => [makeCard(shape.hi, s), makeCard(shape.lo, s)]);
		case 'offsuit': {
			const out: Array<[number, number]> = [];
			for (let s1 = 0; s1 < 4; s1 += 1) {
				for (let s2 = 0; s2 < 4; s2 += 1) {
					if (s1 !== s2) {
						out.push([makeCard(shape.hi, s1), makeCard(shape.lo, s2)]);
					}
				}
			}
			return out;
		}
		case 'both':
			return [
				...shapeCombos({ kind: 'suited', hi: shape.hi, lo: shape.lo }),
				...shapeCombos({ kind: 'offsuit', hi: shape.hi, lo: shape.lo })
			];
		case 'explicit':
			return [[shape.a, shape.b]];
	}
}

function expandPlus(shape: BaseShape): BaseShape[] {
	const ACE = 12;
	switch (shape.kind) {
		case 'pair': {
			const out: BaseShape[] = [];
			for (let r = shape.r; r <= ACE; r += 1) out.push({ kind: 'pair', r });
			return out;
		}
		case 'suited':
		case 'offsuit':
		case 'both': {
			const out: BaseShape[] = [];
			for (let l = shape.lo; l < shape.hi; l += 1) {
				out.push({ kind: shape.kind, hi: shape.hi, lo: l });
			}
			return out;
		}
		case 'explicit':
			throw new Error("'+' is not valid on an explicit combo");
	}
}

function expandDash(s1: BaseShape, s2: BaseShape, raw: string): BaseShape[] {
	if (s1.kind !== s2.kind) {
		throw new Error(
			`"${raw}": dash-range endpoints must be the same kind (pair/suited/offsuit/unpaired)`
		);
	}
	if (s1.kind === 'explicit' || s2.kind === 'explicit') {
		throw new Error(`"${raw}": dash-range not supported on explicit combos`);
	}
	if (s1.kind === 'pair' && s2.kind === 'pair') {
		const from = Math.min(s1.r, s2.r);
		const to = Math.max(s1.r, s2.r);
		const out: BaseShape[] = [];
		for (let r = from; r <= to; r += 1) out.push({ kind: 'pair', r });
		return out;
	}
	if (s1.kind !== 'pair' && s2.kind !== 'pair') {
		const out: BaseShape[] = [];
		if (s1.hi === s2.hi) {
			const from = Math.min(s1.lo, s2.lo);
			const to = Math.max(s1.lo, s2.lo);
			for (let lo = from; lo <= to; lo += 1) {
				out.push({ kind: s1.kind, hi: s1.hi, lo });
			}
			return out;
		}
		if (s1.hi - s1.lo === s2.hi - s2.lo) {
			const gap = s1.hi - s1.lo;
			const from = Math.min(s1.hi, s2.hi);
			const to = Math.max(s1.hi, s2.hi);
			for (let hi = from; hi <= to; hi += 1) {
				out.push({ kind: s1.kind, hi, lo: hi - gap });
			}
			return out;
		}
	}
	throw new Error(`"${raw}": ambiguous dash-range, ranks don't align`);
}

function parseShapes(body: string): BaseShape[] {
	if (body.endsWith('+')) {
		return expandPlus(parseBase(body.slice(0, -1)));
	}
	const dashIdx = body.indexOf('-');
	if (dashIdx >= 0) {
		const left = body.slice(0, dashIdx);
		const right = body.slice(dashIdx + 1);
		return expandDash(parseBase(left), parseBase(right), body);
	}
	return [parseBase(body)];
}

export interface RangePreviewCell {
	row: number;
	col: number;
	label: string;
	liveCombos: number;
	maxCombos: number;
	weightedLiveCombos: number;
	avgWeight: number;
	blockedCount: number;
}

export interface ParsedRangePreview {
	ok: true;
	weights: Float32Array;
	totalCombos: number;
	liveCombos: number;
	totalPctOf1326: number;
	livePctOf1326: number;
	blockedCombos: number;
	grid: RangePreviewCell[];
}

export interface RangeParseFailure {
	ok: false;
	error: string;
}

export type RangeParseResult = ParsedRangePreview | RangeParseFailure;

/**
 * Parses a PioSOLVER / Equilab range string (or `"random"`) and computes exact combo
 * totals and a 169-cell 13x13 preview grid aware of dead `boardCards`.
 */
export function parseRangePreview(
	input: string,
	boardCards: readonly string[] = []
): RangeParseResult {
	const trimmed = input.trim();
	const weights = new Float32Array(NUM_COMBOS);

	if (trimmed.length === 0) {
		return { ok: false, error: 'Range is empty. Enter hands like "AA,KK,AKs" or "random".' };
	}

	if (trimmed.toLowerCase() === 'random') {
		weights.fill(1.0);
	} else {
		try {
			for (const rawToken of trimmed.split(',')) {
				const tok = rawToken.trim();
				if (!tok) continue;
				const colon = tok.lastIndexOf(':');
				let shapePart = tok;
				let weight = 1.0;
				if (colon >= 0) {
					shapePart = tok.slice(0, colon).trim();
					const wStr = tok.slice(colon + 1).trim();
					const parsed = Number(wStr);
					if (!wStr || !Number.isFinite(parsed) || parsed < 0 || parsed > 1) {
						throw new Error(`"${tok}": weight must be a number in 0.0..=1.0`);
					}
					weight = parsed;
				}
				for (const shape of parseShapes(shapePart)) {
					for (const [a, b] of shapeCombos(shape)) {
						weights[comboIndex(a, b)] = weight;
					}
				}
			}
		} catch (err) {
			return {
				ok: false,
				error: err instanceof Error ? err.message : 'Invalid range syntax'
			};
		}
	}

	const deadSet = new Set<number>();
	for (const code of boardCards) {
		const id = parseCardCode(code);
		if (id !== null) deadSet.add(id);
	}

	const cellMax = new Int32Array(169);
	const cellLive = new Int32Array(169);
	const cellBlocked = new Int32Array(169);
	const cellWeightSum = new Float64Array(169);

	let totalCombos = 0;
	let liveCombos = 0;
	let blockedCombos = 0;

	for (let idx = 0; idx < NUM_COMBOS; idx += 1) {
		const [a, b] = comboCards(idx);
		const ra = a >> 2;
		const rb = b >> 2;
		const sa = a & 3;
		const sb = b & 3;
		const hi = Math.max(ra, rb);
		const lo = Math.min(ra, rb);
		let row: number;
		let col: number;
		if (hi === lo) {
			row = 12 - hi;
			col = 12 - hi;
		} else if (sa === sb) {
			row = 12 - hi;
			col = 12 - lo;
		} else {
			row = 12 - lo;
			col = 12 - hi;
		}
		const cell = row * 13 + col;
		const w = weights[idx] ?? 0;
		cellMax[cell] = (cellMax[cell] ?? 0) + 1;
		totalCombos += w;

		if (deadSet.has(a) || deadSet.has(b)) {
			cellBlocked[cell] = (cellBlocked[cell] ?? 0) + 1;
			if (w > 0) blockedCombos += w;
		} else {
			cellLive[cell] = (cellLive[cell] ?? 0) + 1;
			if (w > 0) {
				liveCombos += w;
				cellWeightSum[cell] = (cellWeightSum[cell] ?? 0) + w;
			}
		}
	}

	if (liveCombos <= 0) {
		return {
			ok: false,
			error:
				totalCombos > 0
					? 'Every combo in this range is blocked by the board cards.'
					: 'Range contains zero active combos.'
		};
	}

	const grid: RangePreviewCell[] = [];
	for (let row = 0; row < 13; row += 1) {
		for (let col = 0; col < 13; col += 1) {
			const cell = row * 13 + col;
			const r1 = RANKS[row]!;
			const r2 = RANKS[col]!;
			const label = row === col ? `${r1}${r2}` : row < col ? `${r1}${r2}s` : `${r2}${r1}o`;
			const live = cellLive[cell] ?? 0;
			const weighted = cellWeightSum[cell] ?? 0;
			grid.push({
				row,
				col,
				label,
				liveCombos: live,
				maxCombos: cellMax[cell] ?? 0,
				weightedLiveCombos: weighted,
				avgWeight: live > 0 ? weighted / live : 0,
				blockedCount: cellBlocked[cell] ?? 0
			});
		}
	}

	return {
		ok: true,
		weights,
		totalCombos,
		liveCombos,
		totalPctOf1326: (totalCombos / NUM_COMBOS) * 100,
		livePctOf1326: (liveCombos / NUM_COMBOS) * 100,
		blockedCombos,
		grid
	};
}
