/**
 * Client-side PioSOLVER / Equilab range parser, compact canonical serializer,
 * suit-level combo inspector, and dead-card-aware 13x13 matrix builder
 * mirroring `engine/src/range.rs`.
 */

import { RANKS } from '#lib/art/manifest.ts';

export const NUM_COMBOS = 1326;
const NUM_CARDS = 52;
const ENGINE_RANKS = ['2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A'] as const;
const ENGINE_SUITS = ['c', 'd', 'h', 's'] as const;
/** Display suit order: spades, hearts, diamonds, clubs (matching FeltPrep 4-color convention). */
const DISPLAY_SUIT_ORDER = [3, 2, 1, 0] as const;

const WEIGHT_EPS = 5e-4;

export function makeCard(rank: number, suit: number): number {
	return rank * 4 + suit;
}

export function cardRank(card: number): number {
	return card >> 2;
}

export function cardSuit(card: number): number {
	return card & 3;
}

export function cardToString(card: number): string {
	return `${ENGINE_RANKS[cardRank(card)]!}${ENGINE_SUITS[cardSuit(card)]!}`;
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

/** Canonical display order for a two-card combo: higher rank first, then higher suit (s>h>d>c). */
export function orderedComboCards(a: number, b: number): [number, number] {
	const ra = cardRank(a);
	const rb = cardRank(b);
	if (ra > rb) return [a, b];
	if (rb > ra) return [b, a];
	return cardSuit(a) >= cardSuit(b) ? [a, b] : [b, a];
}

export function comboToString(a: number, b: number): string {
	const [first, second] = orderedComboCards(a, b);
	return `${cardToString(first)}${cardToString(second)}`;
}

export function cellLabel(row: number, col: number): string {
	const r1 = RANKS[row]!;
	const r2 = RANKS[col]!;
	if (row === col) return `${r1}${r2}`;
	if (row < col) return `${r1}${r2}s`;
	return `${r2}${r1}o`;
}

export interface CellComboSpec {
	index: number;
	a: number;
	b: number;
	cardA: string;
	cardB: string;
	label: string;
}

export interface CellComboDetail extends CellComboSpec {
	weight: number;
	blocked: boolean;
}

/** Returns every concrete suit combo in a 13x13 cell in crisp display order (s, h, d, c). */
export function cellCombos(row: number, col: number): CellComboSpec[] {
	const out: CellComboSpec[] = [];
	if (row === col) {
		const r = 12 - row;
		for (let i = 0; i < DISPLAY_SUIT_ORDER.length; i += 1) {
			for (let j = i + 1; j < DISPLAY_SUIT_ORDER.length; j += 1) {
				const a = makeCard(r, DISPLAY_SUIT_ORDER[i]!);
				const b = makeCard(r, DISPLAY_SUIT_ORDER[j]!);
				const cardA = cardToString(a);
				const cardB = cardToString(b);
				out.push({ index: comboIndex(a, b), a, b, cardA, cardB, label: `${cardA}${cardB}` });
			}
		}
		return out;
	}
	if (row < col) {
		const hi = 12 - row;
		const lo = 12 - col;
		for (const s of DISPLAY_SUIT_ORDER) {
			const a = makeCard(hi, s);
			const b = makeCard(lo, s);
			const cardA = cardToString(a);
			const cardB = cardToString(b);
			out.push({ index: comboIndex(a, b), a, b, cardA, cardB, label: `${cardA}${cardB}` });
		}
		return out;
	}
	const hi = 12 - col;
	const lo = 12 - row;
	for (const s1 of DISPLAY_SUIT_ORDER) {
		for (const s2 of DISPLAY_SUIT_ORDER) {
			if (s1 === s2) continue;
			const a = makeCard(hi, s1);
			const b = makeCard(lo, s2);
			const cardA = cardToString(a);
			const cardB = cardToString(b);
			out.push({ index: comboIndex(a, b), a, b, cardA, cardB, label: `${cardA}${cardB}` });
		}
	}
	return out;
}

export function getCellComboDetails(
	weights: Float32Array,
	row: number,
	col: number,
	boardCards: readonly string[] = []
): CellComboDetail[] {
	const deadSet = buildDeadSet(boardCards);
	return cellCombos(row, col).map((spec) => ({
		...spec,
		weight: clampWeight(weights[spec.index] ?? 0),
		blocked: deadSet.has(spec.a) || deadSet.has(spec.b)
	}));
}

export function clampWeight(w: number): number {
	if (!Number.isFinite(w) || w <= 0) return 0;
	if (w >= 1) return 1;
	return w;
}

function buildDeadSet(boardCards: readonly string[]): Set<number> {
	const deadSet = new Set<number>();
	for (const code of boardCards) {
		const id = parseCardCode(code);
		if (id !== null) deadSet.add(id);
	}
	return deadSet;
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

export type ParseWeightsResult = { ok: true; weights: Float32Array } | { ok: false; error: string };

/**
 * Parses a PioSOLVER / Equilab range string (or `"random"`) into a 1,326-combo
 * weight array. When `allowEmpty` is true, an empty string returns an all-zero
 * array (used by the interactive Range Editor after Clear).
 */
export function parseRangeWeights(
	input: string,
	options?: { allowEmpty?: boolean }
): ParseWeightsResult {
	const trimmed = input.trim();
	const weights = new Float32Array(NUM_COMBOS);

	if (trimmed.length === 0) {
		if (options?.allowEmpty) {
			return { ok: true, weights };
		}
		return { ok: false, error: 'Range is empty. Enter hands like "AA,KK,AKs" or "random".' };
	}

	if (trimmed.toLowerCase() === 'random') {
		weights.fill(1.0);
		return { ok: true, weights };
	}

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
		return { ok: true, weights };
	} catch (err) {
		return {
			ok: false,
			error: err instanceof Error ? err.message : 'Invalid range syntax'
		};
	}
}

export interface RangePreviewCell {
	row: number;
	col: number;
	label: string;
	liveCombos: number;
	maxCombos: number;
	weightedLiveCombos: number;
	avgWeight: number;
	allWeightAvg: number;
	maxWeight: number;
	minWeight: number;
	blockedCount: number;
	fullyBlocked: boolean;
	partiallyBlocked: boolean;
	hasSuitSplit: boolean;
	/** Per-combo weights in display order (s>h>d>c) with blocked flag, for SVG partial-fill bars. */
	comboBars: Array<{ weight: number; blocked: boolean }>;
}

export interface ParsedRangePreview {
	ok: true;
	weights: Float32Array;
	totalCombos: number;
	liveCombos: number;
	maxLiveCombos: number;
	totalPctOf1326: number;
	livePctOf1326: number;
	livePctOfUnblocked: number;
	blockedCombos: number;
	grid: RangePreviewCell[];
}

export interface RangeParseFailure {
	ok: false;
	error: string;
}

export type RangeParseResult = ParsedRangePreview | RangeParseFailure;

/**
 * Builds the dead-card-aware 13x13 matrix preview directly from a 1,326-combo
 * weight array. Always succeeds (even when all weights are zero), making it
 * ideal for the interactive Range Editor.
 */
export function buildRangePreviewFromWeights(
	weights: Float32Array,
	boardCards: readonly string[] = []
): ParsedRangePreview {
	const deadSet = buildDeadSet(boardCards);

	let totalCombos = 0;
	let liveCombos = 0;
	let maxLiveCombos = 0;
	let blockedCombos = 0;

	const grid: RangePreviewCell[] = [];
	for (let row = 0; row < 13; row += 1) {
		for (let col = 0; col < 13; col += 1) {
			const specs = cellCombos(row, col);
			let liveCount = 0;
			let blockedCount = 0;
			let weightedLive = 0;
			let weightedAll = 0;
			let liveMin = 1;
			let liveMax = 0;
			let allMin = 1;
			let allMax = 0;
			const comboBars: Array<{ weight: number; blocked: boolean }> = [];

			for (const spec of specs) {
				const w = clampWeight(weights[spec.index] ?? 0);
				const blocked = deadSet.has(spec.a) || deadSet.has(spec.b);
				weightedAll += w;
				totalCombos += w;
				if (w < allMin) allMin = w;
				if (w > allMax) allMax = w;
				if (blocked) {
					blockedCount += 1;
					if (w > 0) blockedCombos += w;
				} else {
					liveCount += 1;
					maxLiveCombos += 1;
					weightedLive += w;
					liveCombos += w;
					if (w < liveMin) liveMin = w;
					if (w > liveMax) liveMax = w;
				}
				comboBars.push({ weight: w, blocked });
			}

			const maxCombos = specs.length;
			const fullyBlocked = liveCount === 0;
			const partiallyBlocked = blockedCount > 0 && liveCount > 0;
			const effMin = liveCount > 0 ? liveMin : allMin;
			const effMax = liveCount > 0 ? liveMax : allMax;
			const hasSuitSplit = allMax - allMin > WEIGHT_EPS;

			grid.push({
				row,
				col,
				label: cellLabel(row, col),
				liveCombos: liveCount,
				maxCombos,
				weightedLiveCombos: weightedLive,
				avgWeight: liveCount > 0 ? weightedLive / liveCount : 0,
				allWeightAvg: maxCombos > 0 ? weightedAll / maxCombos : 0,
				maxWeight: effMax,
				minWeight: effMin,
				blockedCount,
				fullyBlocked,
				partiallyBlocked,
				hasSuitSplit,
				comboBars
			});
		}
	}

	return {
		ok: true,
		weights,
		totalCombos,
		liveCombos,
		maxLiveCombos,
		totalPctOf1326: (totalCombos / NUM_COMBOS) * 100,
		livePctOf1326: (liveCombos / NUM_COMBOS) * 100,
		livePctOfUnblocked: maxLiveCombos > 0 ? (liveCombos / maxLiveCombos) * 100 : 0,
		blockedCombos,
		grid
	};
}

/**
 * Parses a PioSOLVER / Equilab range string (or `"random"`) and computes exact combo
 * totals and a 169-cell 13x13 preview grid aware of dead `boardCards`.
 * Rejects empty or completely board-blocked ranges for SolveConfig validation.
 */
export function parseRangePreview(
	input: string,
	boardCards: readonly string[] = []
): RangeParseResult {
	const parsed = parseRangeWeights(input, { allowEmpty: false });
	if (!parsed.ok) return parsed;

	const preview = buildRangePreviewFromWeights(parsed.weights, boardCards);
	if (preview.liveCombos <= 0) {
		return {
			ok: false,
			error:
				preview.totalCombos > 0
					? 'Every combo in this range is blocked by the board cards.'
					: 'Range contains zero active combos.'
		};
	}
	return preview;
}

function quantizeWeight(w: number): number {
	const c = clampWeight(w);
	if (c <= WEIGHT_EPS) return 0;
	if (c >= 1 - WEIGHT_EPS) return 1;
	return Math.round(c * 1000) / 1000;
}

function formatWeightToken(base: string, qWeight: number): string {
	if (qWeight >= 1 - WEIGHT_EPS) return base;
	return `${base}:${Number(qWeight.toFixed(3)).toString()}`;
}

interface UniformCellInfo {
	uniform: boolean;
	weight: number;
	combos: Array<{ label: string; weight: number }>;
}

function inspectCellForSerialize(weights: Float32Array, row: number, col: number): UniformCellInfo {
	const specs = cellCombos(row, col);
	const combos = specs.map((s) => ({
		label: s.label,
		weight: quantizeWeight(weights[s.index] ?? 0)
	}));
	const first = combos[0]?.weight ?? 0;
	const uniform = combos.every((c) => Math.abs(c.weight - first) <= WEIGHT_EPS);
	return { uniform, weight: first, combos };
}

/**
 * Serializes a 1,326-combo weight array into compact, canonical PioSOLVER / Equilab
 * range notation accepted verbatim by `engine/src/range.rs` (`Range::parse`).
 *
 * - All 1,326 combos at weight 1 -> `"random"`
 * - All 1,326 combos at weight 0 -> `""`
 * - Consecutive uniform pairs collapse into `TT+` or `99-66` (with `:w` if < 1)
 * - Consecutive uniform suited/offsuit hands per high rank collapse into `ATs+` or `A5s-A2s`
 * - Non-uniform suit-split cells emit explicit suit combos (`AsKs,AhKh:0.5`)
 */
export function serializeRangeWeights(weights: Float32Array): string {
	let allOne = true;
	let anyPositive = false;
	for (let i = 0; i < NUM_COMBOS; i += 1) {
		const q = quantizeWeight(weights[i] ?? 0);
		if (q > 0) anyPositive = true;
		if (q < 1) allOne = false;
	}
	if (!anyPositive) return '';
	if (allOne) return 'random';

	const tokens: string[] = [];

	// 1. Pocket pairs: row 0 (AA) down to row 12 (22)
	const pairCells: UniformCellInfo[] = [];
	for (let i = 0; i < 13; i += 1) {
		pairCells.push(inspectCellForSerialize(weights, i, i));
	}
	let pIdx = 0;
	while (pIdx < 13) {
		const info = pairCells[pIdx]!;
		if (info.uniform && info.weight > 0) {
			const start = pIdx;
			const w = info.weight;
			while (
				pIdx + 1 < 13 &&
				pairCells[pIdx + 1]!.uniform &&
				Math.abs(pairCells[pIdx + 1]!.weight - w) <= WEIGHT_EPS
			) {
				pIdx += 1;
			}
			const end = pIdx;
			const startLabel = cellLabel(start, start);
			const endLabel = cellLabel(end, end);
			let base: string;
			if (start === end) {
				base = startLabel;
			} else if (start === 0) {
				base = `${endLabel}+`;
			} else {
				base = `${startLabel}-${endLabel}`;
			}
			tokens.push(formatWeightToken(base, w));
		} else if (!info.uniform) {
			for (const c of info.combos) {
				if (c.weight > 0) tokens.push(formatWeightToken(c.label, c.weight));
			}
		}
		pIdx += 1;
	}

	// 2. Suited hands: row hi (0=A..11=3), col lo (row+1..12)
	for (let row = 0; row < 12; row += 1) {
		const infos: Array<{ col: number; info: UniformCellInfo }> = [];
		for (let col = row + 1; col < 13; col += 1) {
			infos.push({ col, info: inspectCellForSerialize(weights, row, col) });
		}
		let k = 0;
		while (k < infos.length) {
			const cur = infos[k]!;
			if (cur.info.uniform && cur.info.weight > 0) {
				const startK = k;
				const w = cur.info.weight;
				while (
					k + 1 < infos.length &&
					infos[k + 1]!.info.uniform &&
					Math.abs(infos[k + 1]!.info.weight - w) <= WEIGHT_EPS
				) {
					k += 1;
				}
				const endK = k;
				const startLabel = cellLabel(row, infos[startK]!.col);
				const endLabel = cellLabel(row, infos[endK]!.col);
				let base: string;
				if (startK === endK) {
					base = startLabel;
				} else if (startK === 0) {
					base = `${endLabel}+`;
				} else {
					base = `${startLabel}-${endLabel}`;
				}
				tokens.push(formatWeightToken(base, w));
			} else if (!cur.info.uniform) {
				for (const c of cur.info.combos) {
					if (c.weight > 0) tokens.push(formatWeightToken(c.label, c.weight));
				}
			}
			k += 1;
		}
	}

	// 3. Offsuit hands: col hi (0=A..11=3), row lo (col+1..12)
	for (let col = 0; col < 12; col += 1) {
		const infos: Array<{ row: number; info: UniformCellInfo }> = [];
		for (let row = col + 1; row < 13; row += 1) {
			infos.push({ row, info: inspectCellForSerialize(weights, row, col) });
		}
		let k = 0;
		while (k < infos.length) {
			const cur = infos[k]!;
			if (cur.info.uniform && cur.info.weight > 0) {
				const startK = k;
				const w = cur.info.weight;
				while (
					k + 1 < infos.length &&
					infos[k + 1]!.info.uniform &&
					Math.abs(infos[k + 1]!.info.weight - w) <= WEIGHT_EPS
				) {
					k += 1;
				}
				const endK = k;
				const startLabel = cellLabel(infos[startK]!.row, col);
				const endLabel = cellLabel(infos[endK]!.row, col);
				let base: string;
				if (startK === endK) {
					base = startLabel;
				} else if (startK === 0) {
					base = `${endLabel}+`;
				} else {
					base = `${startLabel}-${endLabel}`;
				}
				tokens.push(formatWeightToken(base, w));
			} else if (!cur.info.uniform) {
				for (const c of cur.info.combos) {
					if (c.weight > 0) tokens.push(formatWeightToken(c.label, c.weight));
				}
			}
			k += 1;
		}
	}

	return tokens.join(',');
}

/** Mutates a copy of `weights` setting every combo in `(row, col)` to `weight`. */
export function setCellWeight(
	weights: Float32Array,
	row: number,
	col: number,
	weight: number
): Float32Array {
	const next = new Float32Array(weights);
	const w = clampWeight(weight);
	for (const spec of cellCombos(row, col)) {
		next[spec.index] = w;
	}
	return next;
}

/** Mutates a copy of `weights` setting one explicit combo index to `weight`. */
export function setComboWeight(
	weights: Float32Array,
	comboIdx: number,
	weight: number
): Float32Array {
	const next = new Float32Array(weights);
	next[comboIdx] = clampWeight(weight);
	return next;
}

/**
 * Computes whether clicking `(row, col)` with `brushWeight` should toggle to erase (0):
 * true when every combo (or every live combo) in the cell is already at `brushWeight` > 0.
 */
export function shouldEraseCellOnClick(
	weights: Float32Array,
	row: number,
	col: number,
	brushWeight: number,
	boardCards: readonly string[] = []
): boolean {
	if (brushWeight <= WEIGHT_EPS) return true;
	const deadSet = buildDeadSet(boardCards);
	const specs = cellCombos(row, col);
	const liveSpecs = specs.filter((s) => !deadSet.has(s.a) && !deadSet.has(s.b));
	const targetSpecs = liveSpecs.length > 0 ? liveSpecs : specs;
	return targetSpecs.every((s) => Math.abs((weights[s.index] ?? 0) - brushWeight) < 0.005);
}

/** Checks if two 1,326-combo weight arrays are identical within epsilon. */
export function weightsEqual(a: Float32Array, b: Float32Array): boolean {
	if (a.length !== b.length) return false;
	for (let i = 0; i < a.length; i += 1) {
		if (Math.abs((a[i] ?? 0) - (b[i] ?? 0)) > WEIGHT_EPS) return false;
	}
	return true;
}
