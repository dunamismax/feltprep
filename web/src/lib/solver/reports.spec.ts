import { describe, expect, it } from 'vitest';
import type {
	AggregateFlopRow,
	AggregateReportView,
	ReportDetail,
	ReportSummary
} from './api-types.ts';
import {
	buildStackedSegments,
	buildSweepReportPlans,
	compareAggregateReports,
	computeBestSizeSweep,
	detectSweepGroups,
	encodeSweepTag,
	filterFlopRows,
	formatDurationSeconds,
	formatReportLineLabel,
	parseSweepCandidateSizes,
	parseSweepTag,
	sortFlopRows
} from './reports.ts';

function makeFlopRow(
	idx: number,
	board: string,
	weight: number,
	opts: {
		highCardRank?: number;
		highCard?: string;
		suit?: 'monotone' | 'two_tone' | 'rainbow';
		pairing?: 'unpaired' | 'paired' | 'trips';
		conn?: 'connected' | 'disconnected';
		checkFreq: number;
		betFreq: number;
		betLabel?: string;
		betCode?: string;
		oopEv: number | null;
		ipEv: number | null;
	}
): AggregateFlopRow {
	const highCard = opts.highCard ?? board[0]!;
	return {
		flop_index: idx,
		board,
		weight,
		normalized_weight: weight / 100,
		reach_fraction: 1,
		effective_weight: weight,
		texture: {
			high_card_rank: opts.highCardRank ?? 12,
			high_card: highCard,
			high_card_group: `${highCard}-high`,
			suit_texture: opts.suit ?? 'rainbow',
			pairing: opts.pairing ?? 'unpaired',
			connectedness: opts.conn ?? 'disconnected'
		},
		node_id: 0,
		solution_id: `sol-${idx}`,
		iterations: 200,
		exploitability_pct_of_pot: 0.25,
		wall_seconds: 1.5,
		actions: [
			{ code: 'X', label: 'Check', kind: 'check', percent: null, frequency: opts.checkFreq },
			{
				code: opts.betCode ?? 'B33',
				label: opts.betLabel ?? 'Bet 33%',
				kind: 'bet',
				percent: opts.betCode === 'B75' ? 75 : 33,
				frequency: opts.betFreq
			}
		],
		oop_ev: opts.oopEv,
		ip_ev: opts.ipEv,
		oop_equity: 0.48,
		ip_equity: 0.52,
		oop_eqr: 0.95,
		ip_eqr: 1.05
	};
}

function makeAgg(
	flops: AggregateFlopRow[],
	betCode: string,
	betLabel: string,
	betPct: number,
	oopEv: number,
	ipEv: number
): AggregateReportView {
	const totalW = flops.reduce((a, f) => a + f.weight, 0);
	const avgBet = flops.reduce((a, f) => a + f.weight * (f.actions[1]?.frequency ?? 0), 0) / totalW;
	return {
		line: '',
		player: 0,
		payoff_unit: 'chips',
		pot: 10,
		completed_flops: flops.length,
		completed_weight: totalW,
		total_subset_weight: totalW,
		coverage_pct: 100,
		avg_exploitability_pct_of_pot: 0.25,
		actions: [
			{ code: 'X', label: 'Check', kind: 'check', percent: null, frequency: 1 - avgBet },
			{ code: betCode, label: betLabel, kind: 'bet', percent: betPct, frequency: avgBet }
		],
		oop_ev: oopEv,
		ip_ev: ipEv,
		oop_equity: 0.48,
		ip_equity: 0.52,
		oop_eqr: 0.96,
		ip_eqr: 1.04,
		flops,
		by_high_card: [],
		by_suit_texture: [],
		by_pairing: [],
		by_connectedness: [],
		by_hand_class: [
			{
				cell: 0,
				row: 0,
				col: 0,
				label: 'AA',
				flop_count: flops.length,
				weight_mass: 10,
				ev: oopEv + 2,
				equity: 0.82,
				eqr: 1.1,
				action_freqs: [1 - avgBet, avgBet]
			}
		]
	};
}

function makeDetail(id: string, title: string, flopBetPercents: number[]): ReportDetail {
	return {
		id,
		title,
		notes: '',
		status: 'completed',
		subset_id: 'custom',
		storage: 'f32',
		payoff_unit: 'chips',
		metric: 'exploitability',
		save_solutions: false,
		lines: [''],
		total_flops: 2,
		completed_flops: 2,
		failed_flops: 0,
		estimated_flop_bytes: 1024,
		estimated_total_seconds: 5,
		elapsed_ms: 3000,
		eta_seconds: null,
		live: null,
		error: null,
		created_at: '2026-12-02T00:00:00Z',
		started_at: '2026-12-02T00:00:01Z',
		paused_at: null,
		finished_at: '2026-12-02T00:00:04Z',
		updated_at: '2026-12-02T00:00:04Z',
		events_url: `/api/v1/reports/${id}/events`,
		config: {
			board: 'As Kd 7h',
			oop_range: 'AA,KK,QQ',
			ip_range: 'AA,KK,JJ',
			starting_pot: 10,
			effective_stack: 50,
			sizings: {
				oop: {
					flop: {
						bet: { percents: flopBetPercents, allin: false },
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
						bet: { percents: flopBetPercents, allin: false },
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
			}
		},
		flops: []
	};
}

describe('reports pure analytics (P4.2)', () => {
	it('formats lines, durations, and stacked SVG bar segments cleanly', () => {
		expect(formatReportLineLabel('')).toBe('Root (Flop OOP)');
		expect(formatReportLineLabel('check,bet:33,raise:75')).toBe('Check → Bet 33% → Raise 75%');
		expect(formatDurationSeconds(42)).toBe('42s');
		expect(formatDurationSeconds(252)).toBe('4m 12s');
		expect(formatDurationSeconds(4320)).toBe('1h 12m');
		expect(formatDurationSeconds(null)).toBe('—');

		const segs = buildStackedSegments([
			{ code: 'X', label: 'Check', kind: 'check', percent: null, frequency: 0.4 },
			{ code: 'B33', label: 'Bet 33%', kind: 'bet', percent: 33, frequency: 0.6 }
		]);
		expect(segs).toHaveLength(2);
		expect(segs[0]!.x).toBeCloseTo(0, 6);
		expect(segs[0]!.width).toBeCloseTo(40, 6);
		expect(segs[1]!.x).toBeCloseTo(40, 6);
		expect(segs[1]!.width).toBeCloseTo(60, 6);
	});

	it('filters and sorts flops while keeping null EVs last', () => {
		const f1 = makeFlopRow(0, 'As Kd 7h', 60, {
			highCardRank: 12,
			suit: 'rainbow',
			checkFreq: 0.4,
			betFreq: 0.6,
			oopEv: 4.5,
			ipEv: 5.5
		});
		const f2 = makeFlopRow(1, '7s 7d 2c', 40, {
			highCardRank: 5,
			highCard: '7',
			suit: 'rainbow',
			pairing: 'paired',
			checkFreq: 0.2,
			betFreq: 0.8,
			oopEv: null,
			ipEv: 5.0
		});

		const filtered = filterFlopRows([f1, f2], {
			search: '',
			highCard: 'all',
			suitTexture: 'all',
			pairing: 'paired',
			connectedness: 'all'
		});
		expect(filtered.map((f) => f.board)).toEqual(['7s 7d 2c']);

		const sortedByEv = sortFlopRows([f2, f1], 'oop_ev', 'desc');
		expect(sortedByEv.map((f) => f.board)).toEqual(['As Kd 7h', '7s 7d 2c']);
	});

	it('compares two reports across matched flops, textures, and hand classes', () => {
		const aFlops = [
			makeFlopRow(0, 'As Kd 7h', 70, {
				suit: 'rainbow',
				checkFreq: 0.3,
				betFreq: 0.7,
				betCode: 'B33',
				betLabel: 'Bet 33%',
				oopEv: 4.8,
				ipEv: 5.2
			}),
			makeFlopRow(1, '9h 8h 7h', 30, {
				highCardRank: 7,
				highCard: '9',
				suit: 'monotone',
				conn: 'connected',
				checkFreq: 0.6,
				betFreq: 0.4,
				betCode: 'B33',
				betLabel: 'Bet 33%',
				oopEv: 4.2,
				ipEv: 5.8
			})
		];
		const bFlops = [
			makeFlopRow(0, 'As Kd 7h', 70, {
				suit: 'rainbow',
				checkFreq: 0.5,
				betFreq: 0.5,
				betCode: 'B75',
				betLabel: 'Bet 75%',
				oopEv: 5.1,
				ipEv: 4.9
			}),
			makeFlopRow(1, '9h 8h 7h', 30, {
				highCardRank: 7,
				highCard: '9',
				suit: 'monotone',
				conn: 'connected',
				checkFreq: 0.75,
				betFreq: 0.25,
				betCode: 'B75',
				betLabel: 'Bet 75%',
				oopEv: 4.0,
				ipEv: 6.0
			})
		];

		const dA = makeDetail('a', '33% C-Bet', [33]);
		const dB = makeDetail('b', '75% C-Bet', [75]);
		const aggA = makeAgg(aFlops, 'B33', 'Bet 33%', 33, 4.62, 5.38);
		const aggB = makeAgg(bFlops, 'B75', 'Bet 75%', 75, 4.77, 5.23);

		const cmp = compareAggregateReports(dA, aggA, dB, aggB);
		expect(cmp.matchedFlopCount).toBe(2);
		expect(cmp.configDiffs.some((d) => d.field === 'Flop Bet Sizings')).toBe(true);
		// Weighted matched OOP EV delta: 0.7*(+0.3) + 0.3*(-0.2) = +0.15
		expect(cmp.overall.matchedOopEvDelta).toBeCloseTo(0.15, 6);
		expect(cmp.overall.aggDelta).toBeLessThan(0);
		expect(cmp.bySuitTexture.map((r) => r.key)).toEqual(['monotone', 'rainbow']);
		expect(cmp.byHandClass[0]!.evDelta).toBeCloseTo(0.15, 6);
	});

	it('parses sweep sizes, plans tagged reports, and computes exact Best-Size Sweep simplification costs', () => {
		const parsed = parseSweepCandidateSizes('75, 33%, 50, 33');
		expect(parsed.error).toBeNull();
		expect(parsed.sizes).toEqual([33, 50, 75]);

		const tag = encodeSweepTag({
			sweepId: 'sw1',
			role: 'size',
			sizePct: 33,
			targetPlayer: 'oop'
		});
		expect(parseSweepTag(`note\n${tag}`)).toEqual({
			sweepId: 'sw1',
			role: 'size',
			sizePct: 33,
			targetPlayer: 'oop'
		});

		const detail = makeDetail('base', 'BTN vs BB', [33, 75]);
		const plans = buildSweepReportPlans({
			baseConfig: detail.config,
			baseTitle: 'BTN vs BB Sweep',
			baseNotes: 'test',
			sweepId: 'sw42',
			sizes: [33, 75],
			targetPlayer: 'oop',
			includeBaseline: true
		});
		expect(plans).toHaveLength(3);
		expect(plans[0]!.config.sizings!.oop.flop.bet.percents).toEqual([33]);
		expect(plans[1]!.config.sizings!.oop.flop.bet.percents).toEqual([75]);
		expect(plans[2]!.config.sizings!.oop.flop.bet.percents).toEqual([33, 75]);

		const summaries: ReportSummary[] = plans.map((p, i) => ({
			...detail,
			id: `r${i}`,
			title: p.title,
			notes: p.notes
		}));
		const detected = detectSweepGroups(summaries);
		expect(detected).toHaveLength(1);
		expect(detected[0]!.candidateIds).toEqual(['r0', 'r1']);
		expect(detected[0]!.baselineId).toBe('r2');

		// Sweep math: Flop 1 (weight 60): 33% wins (5.0 vs 4.8); Flop 2 (weight 40): 75% wins (4.7 vs 4.2).
		// Multi-size baseline achieves 5.05 on Flop 1 and 4.75 on Flop 2.
		const agg33 = makeAgg(
			[
				makeFlopRow(0, 'As Kd 7h', 60, {
					suit: 'rainbow',
					checkFreq: 0.3,
					betFreq: 0.7,
					oopEv: 5.0,
					ipEv: 5.0
				}),
				makeFlopRow(1, '9h 8h 7h', 40, {
					suit: 'monotone',
					checkFreq: 0.5,
					betFreq: 0.5,
					oopEv: 4.2,
					ipEv: 5.8
				})
			],
			'B33',
			'Bet 33%',
			33,
			4.68,
			5.32
		);
		const agg75 = makeAgg(
			[
				makeFlopRow(0, 'As Kd 7h', 60, {
					suit: 'rainbow',
					checkFreq: 0.5,
					betFreq: 0.5,
					betCode: 'B75',
					betLabel: 'Bet 75%',
					oopEv: 4.8,
					ipEv: 5.2
				}),
				makeFlopRow(1, '9h 8h 7h', 40, {
					suit: 'monotone',
					checkFreq: 0.4,
					betFreq: 0.6,
					betCode: 'B75',
					betLabel: 'Bet 75%',
					oopEv: 4.7,
					ipEv: 5.3
				})
			],
			'B75',
			'Bet 75%',
			75,
			4.76,
			5.24
		);
		const aggBase = makeAgg(
			[
				makeFlopRow(0, 'As Kd 7h', 60, {
					suit: 'rainbow',
					checkFreq: 0.35,
					betFreq: 0.65,
					oopEv: 5.05,
					ipEv: 4.95
				}),
				makeFlopRow(1, '9h 8h 7h', 40, {
					suit: 'monotone',
					checkFreq: 0.45,
					betFreq: 0.55,
					oopEv: 4.75,
					ipEv: 5.25
				})
			],
			'B33',
			'Bet 33%',
			33,
			4.93,
			5.07
		);

		const sweep = computeBestSizeSweep(
			[
				{ id: 'r0', label: '33% pot', sizePct: 33, aggregate: agg33 },
				{ id: 'r1', label: '75% pot', sizePct: 75, aggregate: agg75 }
			],
			0,
			aggBase
		);
		expect(sweep).not.toBeNull();
		// Oracle EV = 0.6 * 5.0 + 0.4 * 4.7 = 4.88
		expect(sweep!.oracleEv).toBeCloseTo(4.88, 6);
		// Baseline EV = 0.6 * 5.05 + 0.4 * 4.75 = 4.93
		expect(sweep!.baselineEv).toBeCloseTo(4.93, 6);
		// Single best fixed sizing overall = 75% (4.76 > 4.68)
		expect(sweep!.bestSingleId).toBe('r1');
		const c33 = sweep!.candidates.find((c) => c.id === 'r0')!;
		const c75 = sweep!.candidates.find((c) => c.id === 'r1')!;
		expect(c33.winsCount).toBe(1);
		expect(c33.winsWeightShare).toBeCloseTo(0.6, 6);
		expect(c33.costVsOracleChips).toBeCloseTo(4.68 - 4.88, 6);
		expect(c33.costVsBaselineChips).toBeCloseTo(4.68 - 4.93, 6);
		expect(c75.winsCount).toBe(1);
		expect(c75.winsWeightShare).toBeCloseTo(0.4, 6);
		expect(c75.costVsBaselineChips).toBeCloseTo(4.76 - 4.93, 6);
		expect(c75.costVsBaselinePctPot).toBeCloseTo(((4.76 - 4.93) / 10) * 100, 6);
		// Texture winners: Rainbow -> 33%, Monotone -> 75%
		expect(sweep!.bySuitTexture.find((t) => t.key === 'rainbow')!.bestCandidateId).toBe('r0');
		expect(sweep!.bySuitTexture.find((t) => t.key === 'monotone')!.bestCandidateId).toBe('r1');
	});
});
