/**
 * Pure aggregate flop report analytics, formatting, sorting, two-report comparison,
 * and Best-Size Sweep math (`P4.2`).
 *
 * Every EV / equity / frequency average respects canonical flop weights and preserves
 * `null` for undefined values (never turning missing values into `0.0`).
 */

import type {
	AggregateActionSummary,
	AggregateFlopRow,
	AggregateGroupRow,
	AggregateHandClassRow,
	AggregateReportView,
	BetSizings,
	Connectedness,
	PairingTexture,
	Player,
	ReportDetail,
	ReportStatus,
	ReportSummary,
	SolveConfig,
	SuitTexture
} from './api-types.ts';
import { ACTION_COLORS, type ActionVisual } from './grid.ts';

export interface StackedBarSegment {
	code: string;
	label: string;
	kind: string;
	frequency: number;
	x: number;
	width: number;
	bg: string;
	ink: string;
	pillClass: string;
}

export function splitBoardCards(board: string): string[] {
	const trimmed = board.trim();
	if (!trimmed) return [];
	if (trimmed.includes(' ')) {
		return trimmed.split(/\s+/).filter(Boolean);
	}
	const out: string[] = [];
	for (let i = 0; i + 1 < trimmed.length; i += 2) {
		out.push(trimmed.slice(i, i + 2));
	}
	return out;
}

export function formatDurationSeconds(seconds: number | null | undefined): string {
	if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
		return '—';
	}
	const total = Math.round(seconds);
	if (total < 60) return `${total}s`;
	if (total < 3600) {
		const m = Math.floor(total / 60);
		const s = total % 60;
		return `${m}m ${String(s).padStart(2, '0')}s`;
	}
	const h = Math.floor(total / 3600);
	const m = Math.floor((total % 3600) / 60);
	return `${h}h ${String(m).padStart(2, '0')}m`;
}

export function formatReportLineLabel(line: string): string {
	const trimmed = line.trim();
	if (!trimmed) return 'Root (Flop OOP)';
	return trimmed
		.split(',')
		.map((raw) => {
			const tok = raw.trim().toLowerCase();
			if (tok === 'check') return 'Check';
			if (tok === 'call') return 'Call';
			if (tok === 'fold') return 'Fold';
			if (tok === 'allin') return 'All-in';
			if (tok.startsWith('bet:')) return `Bet ${tok.slice(4)}%`;
			if (tok.startsWith('raise:')) return `Raise ${tok.slice(6)}%`;
			return raw.trim();
		})
		.join(' → ');
}

export function reportStatusMeta(status: ReportStatus): { label: string; badgeClass: string } {
	switch (status) {
		case 'queued':
			return { label: 'Queued', badgeClass: 'fp-status-queued' };
		case 'running':
			return { label: 'Running', badgeClass: 'fp-status-running' };
		case 'paused':
			return { label: 'Paused', badgeClass: 'fp-status-paused' };
		case 'completed':
			return { label: 'Completed', badgeClass: 'fp-status-completed' };
		case 'cancelled':
			return { label: 'Cancelled', badgeClass: 'fp-status-cancelled' };
		case 'failed':
			return { label: 'Failed', badgeClass: 'fp-status-failed' };
	}
}

export function suitTextureLabel(t: SuitTexture): string {
	switch (t) {
		case 'monotone':
			return 'Monotone';
		case 'two_tone':
			return 'Two-Tone';
		case 'rainbow':
			return 'Rainbow';
	}
}

export function pairingLabel(p: PairingTexture): string {
	switch (p) {
		case 'unpaired':
			return 'Unpaired';
		case 'paired':
			return 'Paired';
		case 'trips':
			return 'Trips';
	}
}

export function connectednessLabel(c: Connectedness): string {
	return c === 'connected' ? 'Connected' : 'Disconnected';
}

export function reportActionVisual(
	action: AggregateActionSummary,
	allActions: readonly AggregateActionSummary[]
): ActionVisual {
	switch (action.kind) {
		case 'fold':
			return ACTION_COLORS.fold;
		case 'check':
			return ACTION_COLORS.check;
		case 'call':
			return ACTION_COLORS.call;
		case 'raise':
			return ACTION_COLORS.raise;
		case 'allin':
			return ACTION_COLORS.allin;
		case 'bet': {
			const bets = allActions.filter((a) => a.kind === 'bet');
			if (bets.length <= 1) {
				const pct = action.percent ?? 0;
				return pct >= 60 ? ACTION_COLORS.bet2 : ACTION_COLORS.bet1;
			}
			const idx = bets.findIndex((b) => b.code === action.code && b.label === action.label);
			return idx >= Math.ceil(bets.length / 2) ? ACTION_COLORS.bet2 : ACTION_COLORS.bet1;
		}
		default:
			return ACTION_COLORS.bet1;
	}
}

export function buildStackedSegments(
	actions: readonly AggregateActionSummary[]
): StackedBarSegment[] {
	const total = actions.reduce((acc, a) => acc + Math.max(0, a.frequency), 0);
	if (total <= 0) return [];
	let x = 0;
	const segments: StackedBarSegment[] = [];
	for (const a of actions) {
		const f = Math.max(0, a.frequency);
		if (f <= 1e-6) continue;
		const width = (100 * f) / total;
		const vis = reportActionVisual(a, actions);
		segments.push({
			code: a.code,
			label: a.label,
			kind: a.kind,
			frequency: f / total,
			x,
			width,
			bg: vis.bg,
			ink: vis.ink,
			pillClass: vis.pillClass
		});
		x += width;
	}
	return segments;
}

export function aggressiveFrequency(actions: readonly AggregateActionSummary[]): number {
	return actions
		.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin')
		.reduce((acc, a) => acc + Math.max(0, a.frequency), 0);
}

export function passiveFrequency(actions: readonly AggregateActionSummary[]): number {
	return actions
		.filter((a) => a.kind === 'check' || a.kind === 'call')
		.reduce((acc, a) => acc + Math.max(0, a.frequency), 0);
}

export function foldFrequency(actions: readonly AggregateActionSummary[]): number {
	return actions
		.filter((a) => a.kind === 'fold')
		.reduce((acc, a) => acc + Math.max(0, a.frequency), 0);
}

// =============================================================================
// Filtering & Sorting (Flop / Group / Hand Class)
// =============================================================================

export interface FlopFilter {
	search: string;
	highCard: string;
	suitTexture: SuitTexture | 'all';
	pairing: PairingTexture | 'all';
	connectedness: Connectedness | 'all';
}

export type FlopSortKey =
	| 'weight'
	| 'board'
	| 'reach'
	| 'agg'
	| 'oop_ev'
	| 'ip_ev'
	| 'oop_eq'
	| 'ip_eq'
	| 'oop_eqr'
	| 'ip_eqr'
	| 'expl'
	| `action:${number}`;

export type SortDir = 'asc' | 'desc';

export function filterFlopRows(
	rows: readonly AggregateFlopRow[],
	filter: FlopFilter
): AggregateFlopRow[] {
	const needle = filter.search.trim().toLowerCase();
	return rows.filter((r) => {
		if (filter.highCard !== 'all' && r.texture.high_card !== filter.highCard) return false;
		if (filter.suitTexture !== 'all' && r.texture.suit_texture !== filter.suitTexture) return false;
		if (filter.pairing !== 'all' && r.texture.pairing !== filter.pairing) return false;
		if (filter.connectedness !== 'all' && r.texture.connectedness !== filter.connectedness) {
			return false;
		}
		if (needle) {
			const hay =
				`${r.board} ${r.board.replaceAll(' ', '')} ${r.texture.high_card_group}`.toLowerCase();
			if (!hay.includes(needle)) return false;
		}
		return true;
	});
}

function cmpNullableNum(a: number | null, b: number | null, dir: SortDir): number {
	const aOk = a !== null && Number.isFinite(a);
	const bOk = b !== null && Number.isFinite(b);
	if (!aOk && !bOk) return 0;
	if (!aOk) return 1;
	if (!bOk) return -1;
	return dir === 'asc' ? a - b : b - a;
}

export function sortFlopRows(
	rows: readonly AggregateFlopRow[],
	key: FlopSortKey,
	dir: SortDir
): AggregateFlopRow[] {
	const copy = [...rows];
	copy.sort((a, b) => {
		let c = 0;
		if (key === 'board') {
			c = a.board.localeCompare(b.board);
			if (dir === 'desc') c = -c;
		} else if (key === 'weight') {
			c = cmpNullableNum(a.normalized_weight, b.normalized_weight, dir);
		} else if (key === 'reach') {
			c = cmpNullableNum(a.reach_fraction, b.reach_fraction, dir);
		} else if (key === 'agg') {
			c = cmpNullableNum(aggressiveFrequency(a.actions), aggressiveFrequency(b.actions), dir);
		} else if (key === 'oop_ev') {
			c = cmpNullableNum(a.oop_ev, b.oop_ev, dir);
		} else if (key === 'ip_ev') {
			c = cmpNullableNum(a.ip_ev, b.ip_ev, dir);
		} else if (key === 'oop_eq') {
			c = cmpNullableNum(a.oop_equity, b.oop_equity, dir);
		} else if (key === 'ip_eq') {
			c = cmpNullableNum(a.ip_equity, b.ip_equity, dir);
		} else if (key === 'oop_eqr') {
			c = cmpNullableNum(a.oop_eqr, b.oop_eqr, dir);
		} else if (key === 'ip_eqr') {
			c = cmpNullableNum(a.ip_eqr, b.ip_eqr, dir);
		} else if (key === 'expl') {
			c = cmpNullableNum(a.exploitability_pct_of_pot, b.exploitability_pct_of_pot, dir);
		} else if (key.startsWith('action:')) {
			const idx = Number(key.slice(7));
			c = cmpNullableNum(a.actions[idx]?.frequency ?? null, b.actions[idx]?.frequency ?? null, dir);
		}
		return c !== 0 ? c : a.flop_index - b.flop_index;
	});
	return copy;
}

export type GroupSortKey =
	| 'default'
	| 'flops'
	| 'weight'
	| 'agg'
	| 'oop_ev'
	| 'ip_ev'
	| 'oop_eq'
	| 'ip_eq'
	| 'oop_eqr'
	| 'ip_eqr'
	| `action:${number}`;

export function sortGroupRows(
	rows: readonly AggregateGroupRow[],
	key: GroupSortKey,
	dir: SortDir
): AggregateGroupRow[] {
	if (key === 'default') return [...rows];
	const copy = [...rows];
	copy.sort((a, b) => {
		if (key === 'flops') return cmpNullableNum(a.flop_count, b.flop_count, dir);
		if (key === 'weight') return cmpNullableNum(a.weight_share, b.weight_share, dir);
		if (key === 'agg') {
			return cmpNullableNum(aggressiveFrequency(a.actions), aggressiveFrequency(b.actions), dir);
		}
		if (key === 'oop_ev') return cmpNullableNum(a.oop_ev, b.oop_ev, dir);
		if (key === 'ip_ev') return cmpNullableNum(a.ip_ev, b.ip_ev, dir);
		if (key === 'oop_eq') return cmpNullableNum(a.oop_equity, b.oop_equity, dir);
		if (key === 'ip_eq') return cmpNullableNum(a.ip_equity, b.ip_equity, dir);
		if (key === 'oop_eqr') return cmpNullableNum(a.oop_eqr, b.oop_eqr, dir);
		if (key === 'ip_eqr') return cmpNullableNum(a.ip_eqr, b.ip_eqr, dir);
		if (key.startsWith('action:')) {
			const idx = Number(key.slice(7));
			return cmpNullableNum(
				a.actions[idx]?.frequency ?? null,
				b.actions[idx]?.frequency ?? null,
				dir
			);
		}
		return 0;
	});
	return copy;
}

export type HandClassCategoryFilter = 'all' | 'pairs' | 'suited' | 'offsuit';
export type HandClassSortKey = 'cell' | 'flops' | 'ev' | 'equity' | 'eqr' | `action:${number}`;

export function filterHandClassRows(
	rows: readonly AggregateHandClassRow[],
	category: HandClassCategoryFilter,
	search: string
): AggregateHandClassRow[] {
	const needle = search.trim().toLowerCase();
	return rows.filter((r) => {
		if (category === 'pairs' && r.row !== r.col) return false;
		if (category === 'suited' && !(r.row < r.col)) return false;
		if (category === 'offsuit' && !(r.row > r.col)) return false;
		if (needle && !r.label.toLowerCase().includes(needle)) return false;
		return true;
	});
}

export function sortHandClassRows(
	rows: readonly AggregateHandClassRow[],
	key: HandClassSortKey,
	dir: SortDir
): AggregateHandClassRow[] {
	const copy = [...rows];
	copy.sort((a, b) => {
		let c = 0;
		if (key === 'cell') {
			c = dir === 'asc' ? a.cell - b.cell : b.cell - a.cell;
		} else if (key === 'flops') {
			c = cmpNullableNum(a.flop_count, b.flop_count, dir);
		} else if (key === 'ev') {
			c = cmpNullableNum(a.ev, b.ev, dir);
		} else if (key === 'equity') {
			c = cmpNullableNum(a.equity, b.equity, dir);
		} else if (key === 'eqr') {
			c = cmpNullableNum(a.eqr, b.eqr, dir);
		} else if (key.startsWith('action:')) {
			const idx = Number(key.slice(7));
			c = cmpNullableNum(a.action_freqs[idx] ?? null, b.action_freqs[idx] ?? null, dir);
		}
		return c !== 0 ? c : a.cell - b.cell;
	});
	return copy;
}

// =============================================================================
// Compare Two Reports (Side-by-Side & Matched-Flop Delta)
// =============================================================================

export interface ReportConfigDiffItem {
	field: string;
	a: string;
	b: string;
}

export interface AlignedReportActionDelta {
	key: string;
	label: string;
	kind: string;
	freqA: number | null;
	freqB: number | null;
	delta: number;
}

export interface ComparedFlopRow {
	board: string;
	texture: AggregateFlopRow['texture'];
	weight: number;
	normalizedWeight: number;
	solutionIdA: string | null;
	solutionIdB: string | null;
	nodeIdA: number;
	nodeIdB: number;
	aggA: number;
	aggB: number;
	aggDelta: number;
	passiveA: number;
	passiveB: number;
	passiveDelta: number;
	oopEvA: number | null;
	oopEvB: number | null;
	oopEvDelta: number | null;
	ipEvA: number | null;
	ipEvB: number | null;
	ipEvDelta: number | null;
	oopEqA: number | null;
	oopEqB: number | null;
	oopEqDelta: number | null;
	ipEqA: number | null;
	ipEqB: number | null;
	ipEqDelta: number | null;
}

export interface ComparedGroupRow {
	key: string;
	label: string;
	flopCount: number;
	weightShare: number;
	aggA: number;
	aggB: number;
	aggDelta: number;
	oopEvA: number | null;
	oopEvB: number | null;
	oopEvDelta: number | null;
	ipEvA: number | null;
	ipEvB: number | null;
	ipEvDelta: number | null;
}

export interface ComparedHandClassRow {
	cell: number;
	row: number;
	col: number;
	label: string;
	evA: number | null;
	evB: number | null;
	evDelta: number | null;
	equityA: number | null;
	equityB: number | null;
	equityDelta: number | null;
	aggA: number;
	aggB: number;
	aggDelta: number;
}

export interface ReportComparisonResult {
	line: string;
	player: Player;
	pot: number;
	payoffUnitMatch: boolean;
	matchedFlopCount: number;
	onlyACount: number;
	onlyBCount: number;
	configDiffs: ReportConfigDiffItem[];
	overall: {
		aggA: number;
		aggB: number;
		aggDelta: number;
		passiveA: number;
		passiveB: number;
		passiveDelta: number;
		oopEvA: number | null;
		oopEvB: number | null;
		oopEvDelta: number | null;
		ipEvA: number | null;
		ipEvB: number | null;
		ipEvDelta: number | null;
		oopEqA: number | null;
		oopEqB: number | null;
		oopEqDelta: number | null;
		ipEqA: number | null;
		ipEqB: number | null;
		ipEqDelta: number | null;
		oopEqrA: number | null;
		oopEqrB: number | null;
		ipEqrA: number | null;
		ipEqrB: number | null;
		matchedOopEvDelta: number | null;
		matchedIpEvDelta: number | null;
	};
	actionDeltas: AlignedReportActionDelta[];
	flops: ComparedFlopRow[];
	byHighCard: ComparedGroupRow[];
	bySuitTexture: ComparedGroupRow[];
	byPairing: ComparedGroupRow[];
	byConnectedness: ComparedGroupRow[];
	byHandClass: ComparedHandClassRow[];
}

function subOpt(b: number | null, a: number | null): number | null {
	if (a === null || b === null || !Number.isFinite(a) || !Number.isFinite(b)) return null;
	return b - a;
}

function formatSizingList(s: BetSizings | undefined): string {
	if (!s) return 'Default';
	const fmt = (p: number[], allin: boolean) =>
		[...p.map((n) => `${n}%`), ...(allin ? ['AI'] : [])].join('/') || '—';
	return `OOP Flop ${fmt(s.oop.flop.bet.percents, s.oop.flop.bet.allin)} · IP Flop ${fmt(s.ip.flop.bet.percents, s.ip.flop.bet.allin)}`;
}

export function summarizeReportConfigDiff(
	a: ReportDetail,
	b: ReportDetail
): ReportConfigDiffItem[] {
	const diffs: ReportConfigDiffItem[] = [];
	if (a.subset_id !== b.subset_id || a.total_flops !== b.total_flops) {
		diffs.push({
			field: 'Flop Subset',
			a: `${a.subset_id} (${a.total_flops} flops)`,
			b: `${b.subset_id} (${b.total_flops} flops)`
		});
	}
	const sA = formatSizingList(a.config.sizings);
	const sB = formatSizingList(b.config.sizings);
	if (sA !== sB) {
		diffs.push({ field: 'Flop Bet Sizings', a: sA, b: sB });
	}
	const rA = a.config.rake ? `${a.config.rake.percent}% (cap ${a.config.rake.cap})` : 'Rake-free';
	const rB = b.config.rake ? `${b.config.rake.percent}% (cap ${b.config.rake.cap})` : 'Rake-free';
	if (rA !== rB) {
		diffs.push({ field: 'Rake', a: rA, b: rB });
	}
	const icmA = a.config.tournament ? 'Tournament ICM (cste)' : 'ChipEV (chips)';
	const icmB = b.config.tournament ? 'Tournament ICM (cste)' : 'ChipEV (chips)';
	if (icmA !== icmB) {
		diffs.push({ field: 'Payoff Model', a: icmA, b: icmB });
	}
	if (
		a.config.starting_pot !== b.config.starting_pot ||
		a.config.effective_stack !== b.config.effective_stack
	) {
		diffs.push({
			field: 'Pot / Stack',
			a: `${a.config.starting_pot} / ${a.config.effective_stack}`,
			b: `${b.config.starting_pot} / ${b.config.effective_stack}`
		});
	}
	if (a.config.oop_range.trim() !== b.config.oop_range.trim()) {
		diffs.push({ field: 'OOP Range', a: 'Range A', b: 'Range B (differs)' });
	}
	if (a.config.ip_range.trim() !== b.config.ip_range.trim()) {
		diffs.push({ field: 'IP Range', a: 'Range A', b: 'Range B (differs)' });
	}
	return diffs;
}

function alignReportActions(
	actionsA: readonly AggregateActionSummary[],
	actionsB: readonly AggregateActionSummary[]
): AlignedReportActionDelta[] {
	const out: AlignedReportActionDelta[] = [];
	const usedB = new Set<number>();

	for (const a of actionsA) {
		const bIdx = actionsB.findIndex(
			(b, i) => !usedB.has(i) && b.kind === a.kind && b.code === a.code
		);
		if (bIdx >= 0) {
			usedB.add(bIdx);
			const b = actionsB[bIdx]!;
			out.push({
				key: `${a.kind}:${a.code}`,
				label: a.label,
				kind: a.kind,
				freqA: a.frequency,
				freqB: b.frequency,
				delta: b.frequency - a.frequency
			});
		} else {
			out.push({
				key: `a:${a.kind}:${a.code}`,
				label: `${a.label} (A only)`,
				kind: a.kind,
				freqA: a.frequency,
				freqB: null,
				delta: -a.frequency
			});
		}
	}

	actionsB.forEach((b, i) => {
		if (!usedB.has(i)) {
			out.push({
				key: `b:${b.kind}:${b.code}`,
				label: `${b.label} (B only)`,
				kind: b.kind,
				freqA: null,
				freqB: b.frequency,
				delta: b.frequency
			});
		}
	});

	return out;
}

function compareGroupBuckets(
	matched: readonly ComparedFlopRow[],
	totalWeight: number,
	keyFn: (r: ComparedFlopRow) => { key: string; label: string; order: number }
): ComparedGroupRow[] {
	interface Acc {
		key: string;
		label: string;
		order: number;
		count: number;
		weight: number;
		aggANum: number;
		aggBNum: number;
		oopANum: number;
		oopADen: number;
		oopBNum: number;
		oopBDen: number;
		ipANum: number;
		ipADen: number;
		ipBNum: number;
		ipBDen: number;
	}
	const map = new Map<string, Acc>();
	for (const r of matched) {
		const meta = keyFn(r);
		let acc = map.get(meta.key);
		if (!acc) {
			acc = {
				key: meta.key,
				label: meta.label,
				order: meta.order,
				count: 0,
				weight: 0,
				aggANum: 0,
				aggBNum: 0,
				oopANum: 0,
				oopADen: 0,
				oopBNum: 0,
				oopBDen: 0,
				ipANum: 0,
				ipADen: 0,
				ipBNum: 0,
				ipBDen: 0
			};
			map.set(meta.key, acc);
		}
		const w = r.weight;
		acc.count += 1;
		acc.weight += w;
		acc.aggANum += w * r.aggA;
		acc.aggBNum += w * r.aggB;
		if (r.oopEvA !== null) {
			acc.oopANum += w * r.oopEvA;
			acc.oopADen += w;
		}
		if (r.oopEvB !== null) {
			acc.oopBNum += w * r.oopEvB;
			acc.oopBDen += w;
		}
		if (r.ipEvA !== null) {
			acc.ipANum += w * r.ipEvA;
			acc.ipADen += w;
		}
		if (r.ipEvB !== null) {
			acc.ipBNum += w * r.ipEvB;
			acc.ipBDen += w;
		}
	}

	return [...map.values()]
		.sort((x, y) => x.order - y.order)
		.map((acc) => {
			const aggA = acc.weight > 0 ? acc.aggANum / acc.weight : 0;
			const aggB = acc.weight > 0 ? acc.aggBNum / acc.weight : 0;
			const oopEvA = acc.oopADen > 0 ? acc.oopANum / acc.oopADen : null;
			const oopEvB = acc.oopBDen > 0 ? acc.oopBNum / acc.oopBDen : null;
			const ipEvA = acc.ipADen > 0 ? acc.ipANum / acc.ipADen : null;
			const ipEvB = acc.ipBDen > 0 ? acc.ipBNum / acc.ipBDen : null;
			return {
				key: acc.key,
				label: acc.label,
				flopCount: acc.count,
				weightShare: totalWeight > 0 ? acc.weight / totalWeight : 0,
				aggA,
				aggB,
				aggDelta: aggB - aggA,
				oopEvA,
				oopEvB,
				oopEvDelta: subOpt(oopEvB, oopEvA),
				ipEvA,
				ipEvB,
				ipEvDelta: subOpt(ipEvB, ipEvA)
			};
		});
}

function aggFreqForHand(
	row: AggregateHandClassRow,
	actions: readonly AggregateActionSummary[]
): number {
	let sum = 0;
	for (let i = 0; i < actions.length; i += 1) {
		const k = actions[i]?.kind;
		if (k === 'bet' || k === 'raise' || k === 'allin') {
			sum += row.action_freqs[i] ?? 0;
		}
	}
	return sum;
}

export function compareAggregateReports(
	detailA: ReportDetail,
	aggA: AggregateReportView,
	detailB: ReportDetail,
	aggB: AggregateReportView
): ReportComparisonResult {
	const mapB = new Map<string, AggregateFlopRow>();
	for (const f of aggB.flops) {
		mapB.set(f.board, f);
	}

	const matchedRaw: Array<{ a: AggregateFlopRow; b: AggregateFlopRow }> = [];
	for (const fa of aggA.flops) {
		const fb = mapB.get(fa.board);
		if (fb) matchedRaw.push({ a: fa, b: fb });
	}
	const totalMatchedWeight = matchedRaw.reduce((acc, p) => acc + p.a.weight, 0);

	let matchedOopNum = 0;
	let matchedOopDen = 0;
	let matchedIpNum = 0;
	let matchedIpDen = 0;

	const flops: ComparedFlopRow[] = matchedRaw.map(({ a, b }) => {
		const aggFA = aggressiveFrequency(a.actions);
		const aggFB = aggressiveFrequency(b.actions);
		const passFA = passiveFrequency(a.actions);
		const passFB = passiveFrequency(b.actions);
		const oopEvDelta = subOpt(b.oop_ev, a.oop_ev);
		const ipEvDelta = subOpt(b.ip_ev, a.ip_ev);
		if (oopEvDelta !== null) {
			matchedOopNum += a.weight * oopEvDelta;
			matchedOopDen += a.weight;
		}
		if (ipEvDelta !== null) {
			matchedIpNum += a.weight * ipEvDelta;
			matchedIpDen += a.weight;
		}
		return {
			board: a.board,
			texture: a.texture,
			weight: a.weight,
			normalizedWeight: totalMatchedWeight > 0 ? a.weight / totalMatchedWeight : 0,
			solutionIdA: a.solution_id,
			solutionIdB: b.solution_id,
			nodeIdA: a.node_id,
			nodeIdB: b.node_id,
			aggA: aggFA,
			aggB: aggFB,
			aggDelta: aggFB - aggFA,
			passiveA: passFA,
			passiveB: passFB,
			passiveDelta: passFB - passFA,
			oopEvA: a.oop_ev,
			oopEvB: b.oop_ev,
			oopEvDelta,
			ipEvA: a.ip_ev,
			ipEvB: b.ip_ev,
			ipEvDelta,
			oopEqA: a.oop_equity,
			oopEqB: b.oop_equity,
			oopEqDelta: subOpt(b.oop_equity, a.oop_equity),
			ipEqA: a.ip_equity,
			ipEqB: b.ip_equity,
			ipEqDelta: subOpt(b.ip_equity, a.ip_equity)
		};
	});

	const suitOrder: Record<SuitTexture, number> = { monotone: 0, two_tone: 1, rainbow: 2 };
	const pairOrder: Record<PairingTexture, number> = { unpaired: 0, paired: 1, trips: 2 };
	const connOrder: Record<Connectedness, number> = { connected: 0, disconnected: 1 };

	const byHighCard = compareGroupBuckets(flops, totalMatchedWeight, (r) => ({
		key: r.texture.high_card,
		label: r.texture.high_card_group,
		order: 12 - r.texture.high_card_rank
	}));
	const bySuitTexture = compareGroupBuckets(flops, totalMatchedWeight, (r) => ({
		key: r.texture.suit_texture,
		label: suitTextureLabel(r.texture.suit_texture),
		order: suitOrder[r.texture.suit_texture]
	}));
	const byPairing = compareGroupBuckets(flops, totalMatchedWeight, (r) => ({
		key: r.texture.pairing,
		label: pairingLabel(r.texture.pairing),
		order: pairOrder[r.texture.pairing]
	}));
	const byConnectedness = compareGroupBuckets(flops, totalMatchedWeight, (r) => ({
		key: r.texture.connectedness,
		label: connectednessLabel(r.texture.connectedness),
		order: connOrder[r.texture.connectedness]
	}));

	const handBMap = new Map<number, AggregateHandClassRow>();
	for (const h of aggB.by_hand_class) handBMap.set(h.cell, h);

	const byHandClass: ComparedHandClassRow[] = aggA.by_hand_class.map((ha) => {
		const hb = handBMap.get(ha.cell);
		const aggHA = aggFreqForHand(ha, aggA.actions);
		const aggHB = hb ? aggFreqForHand(hb, aggB.actions) : 0;
		return {
			cell: ha.cell,
			row: ha.row,
			col: ha.col,
			label: ha.label,
			evA: ha.ev,
			evB: hb?.ev ?? null,
			evDelta: subOpt(hb?.ev ?? null, ha.ev),
			equityA: ha.equity,
			equityB: hb?.equity ?? null,
			equityDelta: subOpt(hb?.equity ?? null, ha.equity),
			aggA: aggHA,
			aggB: aggHB,
			aggDelta: aggHB - aggHA
		};
	});

	const overallAggA = aggressiveFrequency(aggA.actions);
	const overallAggB = aggressiveFrequency(aggB.actions);
	const overallPassA = passiveFrequency(aggA.actions);
	const overallPassB = passiveFrequency(aggB.actions);

	return {
		line: aggA.line,
		player: aggA.player,
		pot: aggA.pot,
		payoffUnitMatch: aggA.payoff_unit === aggB.payoff_unit,
		matchedFlopCount: flops.length,
		onlyACount: Math.max(0, aggA.flops.length - flops.length),
		onlyBCount: Math.max(0, aggB.flops.length - flops.length),
		configDiffs: summarizeReportConfigDiff(detailA, detailB),
		overall: {
			aggA: overallAggA,
			aggB: overallAggB,
			aggDelta: overallAggB - overallAggA,
			passiveA: overallPassA,
			passiveB: overallPassB,
			passiveDelta: overallPassB - overallPassA,
			oopEvA: aggA.oop_ev,
			oopEvB: aggB.oop_ev,
			oopEvDelta: subOpt(aggB.oop_ev, aggA.oop_ev),
			ipEvA: aggA.ip_ev,
			ipEvB: aggB.ip_ev,
			ipEvDelta: subOpt(aggB.ip_ev, aggA.ip_ev),
			oopEqA: aggA.oop_equity,
			oopEqB: aggB.oop_equity,
			oopEqDelta: subOpt(aggB.oop_equity, aggA.oop_equity),
			ipEqA: aggA.ip_equity,
			ipEqB: aggB.ip_equity,
			ipEqDelta: subOpt(aggB.ip_equity, aggA.ip_equity),
			oopEqrA: aggA.oop_eqr,
			oopEqrB: aggB.oop_eqr,
			ipEqrA: aggA.ip_eqr,
			ipEqrB: aggB.ip_eqr,
			matchedOopEvDelta: matchedOopDen > 0 ? matchedOopNum / matchedOopDen : null,
			matchedIpEvDelta: matchedIpDen > 0 ? matchedIpNum / matchedIpDen : null
		},
		actionDeltas: alignReportActions(aggA.actions, aggB.actions),
		flops,
		byHighCard,
		bySuitTexture,
		byPairing,
		byConnectedness,
		byHandClass
	};
}

// =============================================================================
// Best-Size Sweep Mode
// =============================================================================

export type SweepTargetPlayer = 'oop' | 'ip' | 'both';

export interface SweepTagMeta {
	sweepId: string;
	role: 'size' | 'baseline';
	sizePct: number | null;
	targetPlayer: SweepTargetPlayer;
}

export function parseSweepCandidateSizes(raw: string): { sizes: number[]; error: string | null } {
	const parts = raw
		.split(/[\s,;/]+/)
		.map((s) => s.trim().replace(/%$/, ''))
		.filter(Boolean);
	if (parts.length < 2) {
		return { sizes: [], error: 'Enter at least 2 candidate bet sizes (e.g. 25, 33, 50, 75, 100).' };
	}
	const seen = new Set<number>();
	const sizes: number[] = [];
	for (const p of parts) {
		const n = Number(p);
		if (!Number.isFinite(n) || n < 5 || n > 500) {
			return { sizes: [], error: `Invalid bet size "${p}" (must be between 5% and 500% pot).` };
		}
		const rounded = Math.round(n * 10) / 10;
		if (!seen.has(rounded)) {
			seen.add(rounded);
			sizes.push(rounded);
		}
	}
	if (sizes.length < 2) {
		return { sizes: [], error: 'Enter at least 2 distinct candidate bet sizes.' };
	}
	if (sizes.length > 8) {
		return { sizes: [], error: 'At most 8 candidate bet sizes per sweep.' };
	}
	sizes.sort((a, b) => a - b);
	return { sizes, error: null };
}

export function encodeSweepTag(meta: SweepTagMeta): string {
	const sizePart = meta.sizePct !== null ? `:size=${meta.sizePct}` : '';
	return `[feltprep-sweep:${meta.sweepId}:role=${meta.role}${sizePart}:player=${meta.targetPlayer}]`;
}

export function parseSweepTag(notes: string): SweepTagMeta | null {
	const m = notes.match(
		/\[feltprep-sweep:([a-zA-Z0-9_-]+):role=(size|baseline)(?::size=([0-9.]+))?:player=(oop|ip|both)\]/
	);
	if (!m) return null;
	return {
		sweepId: m[1]!,
		role: m[2] as 'size' | 'baseline',
		sizePct: m[3] ? Number(m[3]) : null,
		targetPlayer: m[4] as SweepTargetPlayer
	};
}

export interface SweepReportPlanItem {
	title: string;
	notes: string;
	role: 'size' | 'baseline';
	sizePct: number | null;
	config: SolveConfig;
}

export function buildSweepReportPlans(params: {
	baseConfig: SolveConfig;
	baseTitle: string;
	baseNotes: string;
	sweepId: string;
	sizes: readonly number[];
	targetPlayer: SweepTargetPlayer;
	includeBaseline: boolean;
}): SweepReportPlanItem[] {
	const { baseConfig, baseTitle, baseNotes, sweepId, sizes, targetPlayer, includeBaseline } =
		params;
	const prefix = baseTitle.trim() || 'Best-Size Sweep';
	const cleanNotes = baseNotes.trim();

	const withFlopBetSizes = (betPercents: number[]): SolveConfig => {
		const copy = JSON.parse(JSON.stringify(baseConfig)) as SolveConfig;
		if (!copy.sizings) {
			copy.sizings = {
				oop: {
					flop: {
						bet: { percents: [50], allin: false },
						raise: { percents: [60], allin: false },
						donk: { percents: [], allin: false }
					},
					turn: {
						bet: { percents: [75], allin: false },
						raise: { percents: [60], allin: false },
						donk: { percents: [], allin: false }
					},
					river: {
						bet: { percents: [75], allin: true },
						raise: { percents: [60], allin: true },
						donk: { percents: [], allin: false }
					}
				},
				ip: {
					flop: {
						bet: { percents: [50], allin: false },
						raise: { percents: [60], allin: false },
						donk: { percents: [], allin: false }
					},
					turn: {
						bet: { percents: [75], allin: false },
						raise: { percents: [60], allin: false },
						donk: { percents: [], allin: false }
					},
					river: {
						bet: { percents: [75], allin: true },
						raise: { percents: [60], allin: true },
						donk: { percents: [], allin: false }
					}
				}
			};
		}
		if (targetPlayer === 'oop' || targetPlayer === 'both') {
			copy.sizings.oop.flop.bet.percents = [...betPercents];
		}
		if (targetPlayer === 'ip' || targetPlayer === 'both') {
			copy.sizings.ip.flop.bet.percents = [...betPercents];
		}
		return copy;
	};

	const items: SweepReportPlanItem[] = sizes.map((sz) => {
		const tag = encodeSweepTag({ sweepId, role: 'size', sizePct: sz, targetPlayer });
		return {
			title: `${prefix} · ${sz}% pot`,
			notes: cleanNotes ? `${cleanNotes}\n${tag}` : tag,
			role: 'size',
			sizePct: sz,
			config: withFlopBetSizes([sz])
		};
	});

	if (includeBaseline) {
		const tag = encodeSweepTag({ sweepId, role: 'baseline', sizePct: null, targetPlayer });
		items.push({
			title: `${prefix} · Multi-Size (${sizes.join('/')}% pot)`,
			notes: cleanNotes ? `${cleanNotes}\n${tag}` : tag,
			role: 'baseline',
			sizePct: null,
			config: withFlopBetSizes([...sizes])
		});
	}

	return items;
}

export interface SweepGroupSummary {
	sweepId: string;
	label: string;
	targetPlayer: SweepTargetPlayer;
	candidateIds: string[];
	baselineId: string | null;
}

export function detectSweepGroups(reports: readonly ReportSummary[]): SweepGroupSummary[] {
	const groups = new Map<string, SweepGroupSummary & { sizeOrder: Map<string, number> }>();
	for (const r of reports) {
		const meta = parseSweepTag(r.notes);
		if (!meta) continue;
		let g = groups.get(meta.sweepId);
		if (!g) {
			const baseLabel = r.title.split('·')[0]?.trim() || `Sweep ${meta.sweepId}`;
			g = {
				sweepId: meta.sweepId,
				label: baseLabel,
				targetPlayer: meta.targetPlayer,
				candidateIds: [],
				baselineId: null,
				sizeOrder: new Map()
			};
			groups.set(meta.sweepId, g);
		}
		if (meta.role === 'baseline') {
			g.baselineId = r.id;
		} else {
			g.candidateIds.push(r.id);
			g.sizeOrder.set(r.id, meta.sizePct ?? 9999);
		}
	}

	return [...groups.values()]
		.filter((g) => g.candidateIds.length >= 2)
		.map((g) => {
			g.candidateIds.sort((a, b) => (g.sizeOrder.get(a) ?? 0) - (g.sizeOrder.get(b) ?? 0));
			return {
				sweepId: g.sweepId,
				label: g.label,
				targetPlayer: g.targetPlayer,
				candidateIds: g.candidateIds,
				baselineId: g.baselineId
			};
		});
}

export interface SweepCandidateInput {
	id: string;
	label: string;
	sizePct: number | null;
	aggregate: AggregateReportView;
}

export interface SweepCandidateResult {
	id: string;
	label: string;
	sizePct: number | null;
	fixedEv: number;
	costVsOracleChips: number;
	costVsOraclePctPot: number;
	costVsBaselineChips: number | null;
	costVsBaselinePctPot: number | null;
	winsCount: number;
	winsWeightShare: number;
	avgAggFreq: number;
}

export interface SweepFlopWinnerRow {
	board: string;
	texture: AggregateFlopRow['texture'];
	weight: number;
	normalizedWeight: number;
	winnerId: string;
	winnerLabel: string;
	winnerEv: number;
	runnerUpGapChips: number;
	runnerUpGapPctPot: number;
	baselineEv: number | null;
	costVsBaselineChips: number | null;
	candidateEvs: Record<string, number>;
	candidateAggFreqs: Record<string, number>;
}

export interface SweepTextureWinnerRow {
	key: string;
	label: string;
	flopCount: number;
	weightShare: number;
	bestCandidateId: string;
	bestCandidateLabel: string;
	bestCandidateEv: number;
	oracleEv: number;
	costVsOracleChips: number;
	candidateEvs: Record<string, number>;
}

export interface BestSizeSweepResult {
	hero: Player;
	pot: number;
	payoffUnit: 'chips' | 'cste';
	matchedFlopCount: number;
	oracleEv: number;
	baselineEv: number | null;
	oracleCostVsBaselineChips: number | null;
	oracleCostVsBaselinePctPot: number | null;
	bestSingleId: string;
	bestSingleLabel: string;
	candidates: SweepCandidateResult[];
	flops: SweepFlopWinnerRow[];
	bySuitTexture: SweepTextureWinnerRow[];
	byPairing: SweepTextureWinnerRow[];
	byConnectedness: SweepTextureWinnerRow[];
	byHighCard: SweepTextureWinnerRow[];
}

function heroEvOf(row: AggregateFlopRow, hero: Player): number | null {
	return hero === 0 ? row.oop_ev : row.ip_ev;
}

function summarizeSweepTextures(
	flops: readonly SweepFlopWinnerRow[],
	candidates: readonly SweepCandidateInput[],
	totalWeight: number,
	keyFn: (r: SweepFlopWinnerRow) => { key: string; label: string; order: number }
): SweepTextureWinnerRow[] {
	interface Acc {
		key: string;
		label: string;
		order: number;
		count: number;
		weight: number;
		oracleNum: number;
		candNum: Record<string, number>;
	}
	const map = new Map<string, Acc>();
	for (const f of flops) {
		const meta = keyFn(f);
		let acc = map.get(meta.key);
		if (!acc) {
			acc = {
				key: meta.key,
				label: meta.label,
				order: meta.order,
				count: 0,
				weight: 0,
				oracleNum: 0,
				candNum: Object.fromEntries(candidates.map((c) => [c.id, 0]))
			};
			map.set(meta.key, acc);
		}
		acc.count += 1;
		acc.weight += f.weight;
		acc.oracleNum += f.weight * f.winnerEv;
		for (const c of candidates) {
			acc.candNum[c.id] = (acc.candNum[c.id] ?? 0) + f.weight * (f.candidateEvs[c.id] ?? 0);
		}
	}

	return [...map.values()]
		.sort((a, b) => a.order - b.order)
		.map((acc) => {
			const oracleEv = acc.weight > 0 ? acc.oracleNum / acc.weight : 0;
			const candidateEvs: Record<string, number> = {};
			let bestId = candidates[0]!.id;
			let bestLabel = candidates[0]!.label;
			let bestEv = -Infinity;
			for (const c of candidates) {
				const ev = acc.weight > 0 ? (acc.candNum[c.id] ?? 0) / acc.weight : 0;
				candidateEvs[c.id] = ev;
				if (ev > bestEv) {
					bestEv = ev;
					bestId = c.id;
					bestLabel = c.label;
				}
			}
			return {
				key: acc.key,
				label: acc.label,
				flopCount: acc.count,
				weightShare: totalWeight > 0 ? acc.weight / totalWeight : 0,
				bestCandidateId: bestId,
				bestCandidateLabel: bestLabel,
				bestCandidateEv: bestEv,
				oracleEv,
				costVsOracleChips: bestEv - oracleEv,
				candidateEvs
			};
		});
}

/**
 * Evaluates which single bet sizing maximizes hero's EV on each matched flop,
 * and computes the weighted aggregate EV cost of simplifying to any single fixed sizing
 * (relative to both per-flop optimal single sizing and an optional multi-size baseline).
 */
export function computeBestSizeSweep(
	candidates: readonly SweepCandidateInput[],
	hero: Player,
	baseline?: AggregateReportView | null
): BestSizeSweepResult | null {
	if (candidates.length < 2) return null;

	const maps = candidates.map((c) => {
		const m = new Map<string, AggregateFlopRow>();
		for (const f of c.aggregate.flops) m.set(f.board, f);
		return m;
	});
	const baseMap = new Map<string, AggregateFlopRow>();
	if (baseline) {
		for (const f of baseline.flops) baseMap.set(f.board, f);
	}

	const first = candidates[0]!.aggregate;
	const pot = first.pot > 0 ? first.pot : 1;
	const matchedBoards: string[] = [];
	for (const f of first.flops) {
		if (
			maps.every((m) => {
				const r = m.get(f.board);
				return r !== undefined && heroEvOf(r, hero) !== null;
			})
		) {
			if (!baseline || (baseMap.has(f.board) && heroEvOf(baseMap.get(f.board)!, hero) !== null)) {
				matchedBoards.push(f.board);
			}
		}
	}

	if (matchedBoards.length === 0) return null;

	const totalWeight = matchedBoards.reduce((acc, b) => acc + (maps[0]!.get(b)?.weight ?? 0), 0);
	if (totalWeight <= 0) return null;

	const fixedEvNums = new Map<string, number>(candidates.map((c) => [c.id, 0]));
	const aggFreqNums = new Map<string, number>(candidates.map((c) => [c.id, 0]));
	const winCounts = new Map<string, number>(candidates.map((c) => [c.id, 0]));
	const winWeights = new Map<string, number>(candidates.map((c) => [c.id, 0]));

	let oracleNum = 0;
	let baselineNum = 0;
	let baselineWeight = 0;

	const flops: SweepFlopWinnerRow[] = matchedBoards.map((board) => {
		const refRow = maps[0]!.get(board)!;
		const w = refRow.weight;
		const candidateEvs: Record<string, number> = {};
		const candidateAggFreqs: Record<string, number> = {};

		let bestId = candidates[0]!.id;
		let bestLabel = candidates[0]!.label;
		let bestEv = -Infinity;
		let secondEv = -Infinity;

		for (let i = 0; i < candidates.length; i += 1) {
			const c = candidates[i]!;
			const r = maps[i]!.get(board)!;
			const ev = heroEvOf(r, hero)!;
			const agg = aggressiveFrequency(r.actions);
			candidateEvs[c.id] = ev;
			candidateAggFreqs[c.id] = agg;

			fixedEvNums.set(c.id, (fixedEvNums.get(c.id) ?? 0) + w * ev);
			aggFreqNums.set(c.id, (aggFreqNums.get(c.id) ?? 0) + w * agg);

			if (ev > bestEv) {
				secondEv = bestEv;
				bestEv = ev;
				bestId = c.id;
				bestLabel = c.label;
			} else if (ev > secondEv) {
				secondEv = ev;
			}
		}

		winCounts.set(bestId, (winCounts.get(bestId) ?? 0) + 1);
		winWeights.set(bestId, (winWeights.get(bestId) ?? 0) + w);
		oracleNum += w * bestEv;

		const baseRow = baseline ? baseMap.get(board) : undefined;
		const baseEv = baseRow ? heroEvOf(baseRow, hero) : null;
		if (baseEv !== null) {
			baselineNum += w * baseEv;
			baselineWeight += w;
		}

		const gap = Number.isFinite(secondEv) ? bestEv - secondEv : 0;

		return {
			board,
			texture: refRow.texture,
			weight: w,
			normalizedWeight: w / totalWeight,
			winnerId: bestId,
			winnerLabel: bestLabel,
			winnerEv: bestEv,
			runnerUpGapChips: gap,
			runnerUpGapPctPot: (gap / pot) * 100,
			baselineEv: baseEv,
			costVsBaselineChips: baseEv !== null ? bestEv - baseEv : null,
			candidateEvs,
			candidateAggFreqs
		};
	});

	const oracleEv = oracleNum / totalWeight;
	const baselineEv = baseline && baselineWeight > 0 ? baselineNum / baselineWeight : null;

	const candidateResults: SweepCandidateResult[] = candidates.map((c) => {
		const fixedEv = (fixedEvNums.get(c.id) ?? 0) / totalWeight;
		const costVsOracleChips = fixedEv - oracleEv;
		const costVsBaselineChips = baselineEv !== null ? fixedEv - baselineEv : null;
		return {
			id: c.id,
			label: c.label,
			sizePct: c.sizePct,
			fixedEv,
			costVsOracleChips,
			costVsOraclePctPot: (costVsOracleChips / pot) * 100,
			costVsBaselineChips,
			costVsBaselinePctPot: costVsBaselineChips !== null ? (costVsBaselineChips / pot) * 100 : null,
			winsCount: winCounts.get(c.id) ?? 0,
			winsWeightShare: (winWeights.get(c.id) ?? 0) / totalWeight,
			avgAggFreq: (aggFreqNums.get(c.id) ?? 0) / totalWeight
		};
	});

	const bestSingle = candidateResults.reduce((best, cur) =>
		cur.fixedEv > best.fixedEv ? cur : best
	);

	const suitOrder: Record<SuitTexture, number> = { monotone: 0, two_tone: 1, rainbow: 2 };
	const pairOrder: Record<PairingTexture, number> = { unpaired: 0, paired: 1, trips: 2 };
	const connOrder: Record<Connectedness, number> = { connected: 0, disconnected: 1 };

	const bySuitTexture = summarizeSweepTextures(flops, candidates, totalWeight, (r) => ({
		key: r.texture.suit_texture,
		label: suitTextureLabel(r.texture.suit_texture),
		order: suitOrder[r.texture.suit_texture]
	}));
	const byPairing = summarizeSweepTextures(flops, candidates, totalWeight, (r) => ({
		key: r.texture.pairing,
		label: pairingLabel(r.texture.pairing),
		order: pairOrder[r.texture.pairing]
	}));
	const byConnectedness = summarizeSweepTextures(flops, candidates, totalWeight, (r) => ({
		key: r.texture.connectedness,
		label: connectednessLabel(r.texture.connectedness),
		order: connOrder[r.texture.connectedness]
	}));
	const byHighCard = summarizeSweepTextures(flops, candidates, totalWeight, (r) => ({
		key: r.texture.high_card,
		label: r.texture.high_card_group,
		order: 12 - r.texture.high_card_rank
	}));

	return {
		hero,
		pot,
		payoffUnit: first.payoff_unit,
		matchedFlopCount: flops.length,
		oracleEv,
		baselineEv,
		oracleCostVsBaselineChips: baselineEv !== null ? oracleEv - baselineEv : null,
		oracleCostVsBaselinePctPot: baselineEv !== null ? ((oracleEv - baselineEv) / pot) * 100 : null,
		bestSingleId: bestSingle.id,
		bestSingleLabel: bestSingle.label,
		candidates: candidateResults,
		flops,
		bySuitTexture,
		byPairing,
		byConnectedness,
		byHighCard
	};
}
