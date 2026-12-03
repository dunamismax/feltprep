<script lang="ts">
	import { resolve } from '$app/paths';
	import ReportStrategyBar from './ReportStrategyBar.svelte';
	import { ApiClientError, getReport, getReportAggregate } from '#lib/solver/api.ts';
	import type { AggregateReportView, ReportDetail, ReportSummary } from '#lib/solver/api-types.ts';
	import {
		cardRank,
		cardSuit,
		formatEvShort,
		formatPct,
		formatSigned,
		formatUnitSuffix,
		gridLabel,
		playerLabel,
		runoutShiftFill,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';
	import {
		compareAggregateReports,
		formatReportLineLabel,
		splitBoardCards,
		type ComparedFlopRow,
		type ReportComparisonResult
	} from '#lib/solver/reports.ts';

	interface Props {
		reports: readonly ReportSummary[];
		initialReportA?: string;
		initialReportB?: string;
	}

	let { reports, initialReportA = '', initialReportB = '' }: Props = $props();

	const eligibleReports = $derived(reports.filter((r) => r.completed_flops > 0));

	let reportAId = $state('');
	let reportBId = $state('');
	let selectedLine = $state('');
	let compareTab = $state<'flops' | 'textures' | 'hands'>('flops');
	let flopSort = $state<'abs_oop_ev' | 'oop_ev' | 'ip_ev' | 'agg' | 'weight' | 'board'>(
		'abs_oop_ev'
	);
	let handDeltaMetric = $state<'ev' | 'agg'>('ev');

	let detailA = $state<ReportDetail | null>(null);
	let detailB = $state<ReportDetail | null>(null);
	let aggA = $state<AggregateReportView | null>(null);
	let aggB = $state<AggregateReportView | null>(null);
	let loading = $state(false);
	let errorMsg = $state<string | null>(null);

	let activeAbort: AbortController | null = null;

	// Sync initial defaults when eligibleReports load or props change
	$effect(() => {
		if (eligibleReports.length === 0) return;
		if (!reportAId || !eligibleReports.some((r) => r.id === reportAId)) {
			reportAId =
				initialReportA && eligibleReports.some((r) => r.id === initialReportA)
					? initialReportA
					: eligibleReports[0]!.id;
		}
		if (!reportBId || !eligibleReports.some((r) => r.id === reportBId)) {
			const fallback =
				eligibleReports.find((r) => r.id !== reportAId)?.id ?? eligibleReports[0]!.id;
			reportBId =
				initialReportB && eligibleReports.some((r) => r.id === initialReportB)
					? initialReportB
					: fallback;
		}
	});

	const commonLines = $derived.by(() => {
		if (!detailA || !detailB) return [''];
		const setB = new Set(detailB.lines);
		const shared = detailA.lines.filter((l) => setB.has(l));
		return shared.length > 0 ? shared : [''];
	});

	async function loadComparison(idA: string, idB: string, line: string): Promise<void> {
		if (!idA || !idB) return;
		activeAbort?.abort();
		const ctrl = new AbortController();
		activeAbort = ctrl;
		loading = true;
		errorMsg = null;
		try {
			const [dA, dB] = await Promise.all([
				getReport(idA, ctrl.signal),
				getReport(idB, ctrl.signal)
			]);
			if (ctrl.signal.aborted) return;
			detailA = dA;
			detailB = dB;
			const effLine = dA.lines.includes(line) && dB.lines.includes(line) ? line : '';
			if (effLine !== selectedLine) selectedLine = effLine;
			const [aA, aB] = await Promise.all([
				getReportAggregate(idA, effLine, ctrl.signal),
				getReportAggregate(idB, effLine, ctrl.signal)
			]);
			if (ctrl.signal.aborted) return;
			aggA = aA;
			aggB = aB;
		} catch (err) {
			if (ctrl.signal.aborted) return;
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to load reports for comparison.';
			aggA = null;
			aggB = null;
		} finally {
			if (!ctrl.signal.aborted) loading = false;
		}
	}

	$effect(() => {
		if (reportAId && reportBId) {
			void loadComparison(reportAId, reportBId, selectedLine);
		}
	});

	const comparison = $derived<ReportComparisonResult | null>(
		detailA && detailB && aggA && aggB
			? compareAggregateReports(detailA, aggA, detailB, aggB)
			: null
	);

	const sortedMatchedFlops = $derived.by<ComparedFlopRow[]>(() => {
		if (!comparison) return [];
		const copy = [...comparison.flops];
		copy.sort((a, b) => {
			if (flopSort === 'board') return a.board.localeCompare(b.board);
			if (flopSort === 'weight') return b.weight - a.weight;
			if (flopSort === 'agg') return Math.abs(b.aggDelta) - Math.abs(a.aggDelta);
			if (flopSort === 'oop_ev') return (b.oopEvDelta ?? -999) - (a.oopEvDelta ?? -999);
			if (flopSort === 'ip_ev') return (b.ipEvDelta ?? -999) - (a.ipEvDelta ?? -999);
			return Math.abs(b.oopEvDelta ?? 0) - Math.abs(a.oopEvDelta ?? 0);
		});
		return copy;
	});

	const handDeltaGrid = $derived.by(() => {
		if (!comparison) return [];
		const byCell = new Map(comparison.byHandClass.map((h) => [h.cell, h]));
		let maxAbs = 0.01;
		for (const h of comparison.byHandClass) {
			const val = handDeltaMetric === 'ev' ? h.evDelta : h.aggDelta;
			if (val !== null && Math.abs(val) > maxAbs) maxAbs = Math.abs(val);
		}
		const cells: Array<{
			index: number;
			label: string;
			fill: string;
			subtext: string;
			hasData: boolean;
		}> = [];
		for (let i = 0; i < 169; i += 1) {
			const r = Math.floor(i / 13);
			const c = i % 13;
			const label = gridLabel(r, c);
			const h = byCell.get(i);
			if (!h) {
				cells.push({ index: i, label, fill: '#10141b', subtext: '', hasData: false });
				continue;
			}
			const val = handDeltaMetric === 'ev' ? h.evDelta : h.aggDelta;
			const fill = runoutShiftFill(val, maxAbs);
			const subtext =
				val === null
					? ''
					: handDeltaMetric === 'ev'
						? formatEvShort(val)
						: `${val >= 0 ? '+' : ''}${Math.round(val * 100)}%`;
			cells.push({ index: i, label, fill, subtext, hasData: true });
		}
		return cells;
	});

	const unitSuffix = $derived(aggA ? formatUnitSuffix(aggA.payoff_unit) : 'bb');

	function deltaTone(v: number | null): string {
		if (v === null || Math.abs(v) < 1e-4) return '';
		return v > 0 ? 'fp-ev-pos' : 'fp-ev-neg';
	}

	function workbenchUrl(solId: string, nodeId: number): string {
		return `${resolve('/')}?sol=${encodeURIComponent(solId)}&node=${nodeId}`;
	}
</script>

<div class="fp-section-stack gap-4" data-testid="report-compare-view">
	{#if eligibleReports.length < 2}
		<div class="fp-panel">
			<h2 class="fp-h2">Compare Two Reports</h2>
			<p class="fp-help">
				Complete at least two aggregate flop reports (for example, a 33% c-bet sizing vs a 75% c-bet
				sizing, or raked vs rake-free on the same flop subset) to compare weighted strategies, EV
				deltas, texture shifts, and 169-hand-class differences side by side.
			</p>
		</div>
	{:else}
		<section class="fp-panel fp-section-stack gap-3" aria-label="Report comparison selector">
			<div class="fp-rep-compare-pickers">
				<div class="fp-field">
					<label class="fp-label" for="rep-cmp-a">Report A (Baseline)</label>
					<select id="rep-cmp-a" class="fp-select" bind:value={reportAId}>
						{#each eligibleReports as r (r.id)}
							<option value={r.id}>
								{r.title} ({r.completed_flops}/{r.total_flops} flops)
							</option>
						{/each}
					</select>
				</div>

				<button
					type="button"
					class="fp-btn fp-btn-secondary fp-btn-sm fp-rep-swap-btn"
					onclick={() => {
						const tmp = reportAId;
						reportAId = reportBId;
						reportBId = tmp;
					}}
				>
					Swap A ↔ B
				</button>

				<div class="fp-field">
					<label class="fp-label" for="rep-cmp-b">Report B (Variant)</label>
					<select id="rep-cmp-b" class="fp-select" bind:value={reportBId}>
						{#each eligibleReports as r (r.id)}
							<option value={r.id}>
								{r.title} ({r.completed_flops}/{r.total_flops} flops)
							</option>
						{/each}
					</select>
				</div>

				<div class="fp-field">
					<label class="fp-label" for="rep-cmp-line">Shared Line</label>
					<select id="rep-cmp-line" class="fp-select" bind:value={selectedLine}>
						{#each commonLines as line (line || '__root__')}
							<option value={line}>{formatReportLineLabel(line)}</option>
						{/each}
					</select>
				</div>
			</div>

			{#if comparison && comparison.configDiffs.length > 0}
				<div class="fp-pill-row" aria-label="Configuration differences">
					{#each comparison.configDiffs as d (d.field)}
						<span class="fp-badge-subtle">
							<strong>{d.field}:</strong>
							{d.a} → {d.b}
						</span>
					{/each}
				</div>
			{/if}
		</section>

		{#if errorMsg}
			<div class="fp-alert fp-alert-err" role="alert">{errorMsg}</div>
		{:else if loading || !comparison || !aggA || !aggB || !detailA || !detailB}
			<div class="fp-panel">
				<p class="fp-help">Computing weighted multi-flop comparison…</p>
			</div>
		{:else}
			{#if !comparison.payoffUnitMatch}
				<div class="fp-alert fp-alert-warn" role="status">
					Report A ({aggA.payoff_unit}) and Report B ({aggB.payoff_unit}) use different payoff
					units; compare frequencies directly and interpret EV deltas with unit awareness.
				</div>
			{/if}

			<section class="fp-panel fp-section-stack gap-3" aria-label="Headline report comparison">
				<div class="fp-rep-kpi-grid">
					<div class="fp-rep-kpi-card">
						<span class="fp-help">Matched Flops</span>
						<strong class="num fp-rep-kpi-val">{comparison.matchedFlopCount}</strong>
						<span class="fp-help num">
							A only: {comparison.onlyACount} · B only: {comparison.onlyBCount}
						</span>
					</div>
					<div class="fp-rep-kpi-card">
						<span class="fp-help">OOP EV Δ (B − A)</span>
						<strong
							class="num fp-rep-kpi-val {deltaTone(comparison.overall.matchedOopEvDelta)}"
							data-testid="compare-oop-ev-delta"
						>
							{formatSigned(comparison.overall.matchedOopEvDelta, 3)}
							{unitSuffix}
						</strong>
						<span class="fp-help num">
							A: {formatEvShort(comparison.overall.oopEvA)} · B: {formatEvShort(
								comparison.overall.oopEvB
							)}
						</span>
					</div>
					<div class="fp-rep-kpi-card">
						<span class="fp-help">IP EV Δ (B − A)</span>
						<strong class="num fp-rep-kpi-val {deltaTone(comparison.overall.matchedIpEvDelta)}">
							{formatSigned(comparison.overall.matchedIpEvDelta, 3)}
							{unitSuffix}
						</strong>
						<span class="fp-help num">
							A: {formatEvShort(comparison.overall.ipEvA)} · B: {formatEvShort(
								comparison.overall.ipEvB
							)}
						</span>
					</div>
					<div class="fp-rep-kpi-card">
						<span class="fp-help">Aggressive % Δ ({playerLabel(comparison.player)})</span>
						<strong class="num fp-rep-kpi-val {deltaTone(comparison.overall.aggDelta)}">
							{formatSigned(comparison.overall.aggDelta * 100, 1)} pp
						</strong>
						<span class="fp-help num">
							A: {formatPct(comparison.overall.aggA)} · B: {formatPct(comparison.overall.aggB)}
						</span>
					</div>
				</div>

				<div class="fp-rep-compare-bars">
					<div class="fp-subpanel fp-section-stack gap-2">
						<div class="fp-rep-bar-title">
							<strong>A · {detailA.title}</strong>
							<span class="fp-help num">
								{aggA.completed_flops} flops · {aggA.avg_exploitability_pct_of_pot.toFixed(2)}% pot
							</span>
						</div>
						<ReportStrategyBar
							actions={aggA.actions}
							showLegend
							label={`Report A ${detailA.title}`}
						/>
					</div>

					<div class="fp-subpanel fp-section-stack gap-2">
						<div class="fp-rep-bar-title">
							<strong>B · {detailB.title}</strong>
							<span class="fp-help num">
								{aggB.completed_flops} flops · {aggB.avg_exploitability_pct_of_pot.toFixed(2)}% pot
							</span>
						</div>
						<ReportStrategyBar
							actions={aggB.actions}
							showLegend
							label={`Report B ${detailB.title}`}
						/>
					</div>
				</div>

				<div class="fp-pill-row" aria-label="Aligned action frequency deltas">
					{#each comparison.actionDeltas as ad (ad.key)}
						<span class="fp-badge-subtle num">
							{ad.label}:
							{ad.freqA !== null ? formatPct(ad.freqA) : '—'} →
							{ad.freqB !== null ? formatPct(ad.freqB) : '—'}
							<strong class={deltaTone(ad.delta)}>
								({formatSigned(ad.delta * 100, 1)} pp)
							</strong>
						</span>
					{/each}
				</div>
			</section>

			<div class="fp-pill-row" role="tablist" aria-label="Comparison detail view">
				<button
					type="button"
					role="tab"
					class="fp-tab-pill {compareTab === 'flops' ? 'fp-tab-pill-active' : ''}"
					aria-selected={compareTab === 'flops'}
					onclick={() => (compareTab = 'flops')}
				>
					Matched Flops ({comparison.matchedFlopCount})
				</button>
				<button
					type="button"
					role="tab"
					class="fp-tab-pill {compareTab === 'textures' ? 'fp-tab-pill-active' : ''}"
					aria-selected={compareTab === 'textures'}
					onclick={() => (compareTab = 'textures')}
				>
					Texture &amp; High-Card Shifts
				</button>
				<button
					type="button"
					role="tab"
					class="fp-tab-pill {compareTab === 'hands' ? 'fp-tab-pill-active' : ''}"
					aria-selected={compareTab === 'hands'}
					onclick={() => (compareTab = 'hands')}
				>
					13×13 Hand-Class Δ
				</button>
			</div>

			{#if compareTab === 'flops'}
				<section class="fp-panel fp-section-stack gap-3" aria-label="Matched flops delta table">
					<div class="fp-rep-table-controls">
						<span class="fp-help">
							Showing {sortedMatchedFlops.length} matched flops (B − A).
						</span>
						<div class="fp-pill-row" role="group" aria-label="Sort matched flops">
							<button
								type="button"
								class="fp-tab-pill {flopSort === 'abs_oop_ev' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (flopSort = 'abs_oop_ev')}
							>
								Biggest |EV Δ|
							</button>
							<button
								type="button"
								class="fp-tab-pill {flopSort === 'oop_ev' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (flopSort = 'oop_ev')}
							>
								OOP EV Δ
							</button>
							<button
								type="button"
								class="fp-tab-pill {flopSort === 'ip_ev' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (flopSort = 'ip_ev')}
							>
								IP EV Δ
							</button>
							<button
								type="button"
								class="fp-tab-pill {flopSort === 'agg' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (flopSort = 'agg')}
							>
								Agg % Δ
							</button>
							<button
								type="button"
								class="fp-tab-pill {flopSort === 'weight' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (flopSort = 'weight')}
							>
								Weight
							</button>
						</div>
					</div>

					<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
					<div
						class="fp-table-scroll"
						role="region"
						tabindex="0"
						aria-label="Matched flop comparison table"
					>
						<table class="fp-table" aria-label="Matched flop comparison">
							<thead>
								<tr>
									<th>Flop</th>
									<th class="num">Weight</th>
									<th class="num">Agg A → B (Δ)</th>
									<th class="num">OOP EV A → B (Δ)</th>
									<th class="num">IP EV A → B (Δ)</th>
									<th>Study</th>
								</tr>
							</thead>
							<tbody>
								{#each sortedMatchedFlops as row (row.board)}
									<tr>
										<td>
											<span class="fp-rep-board-chips">
												{#each splitBoardCards(row.board) as card (card)}
													<span class="fp-card-chip {suitCssClass(cardSuit(card))}">
														{cardRank(card)}{suitSymbol(cardSuit(card))}
													</span>
												{/each}
											</span>
										</td>
										<td class="num">{formatPct(row.normalizedWeight, 2)}</td>
										<td class="num">
											{formatPct(row.aggA)} → {formatPct(row.aggB)}
											<strong class={deltaTone(row.aggDelta)}>
												({formatSigned(row.aggDelta * 100, 1)} pp)
											</strong>
										</td>
										<td class="num">
											{formatEvShort(row.oopEvA)} → {formatEvShort(row.oopEvB)}
											<strong class={deltaTone(row.oopEvDelta)}>
												({formatSigned(row.oopEvDelta, 3)})
											</strong>
										</td>
										<td class="num">
											{formatEvShort(row.ipEvA)} → {formatEvShort(row.ipEvB)}
											<strong class={deltaTone(row.ipEvDelta)}>
												({formatSigned(row.ipEvDelta, 3)})
											</strong>
										</td>
										<td>
											<div class="fp-pill-row">
												{#if row.solutionIdA}
													<!-- eslint-disable svelte/no-navigation-without-resolve -->
													<a
														class="fp-btn fp-btn-ghost fp-btn-sm"
														href={workbenchUrl(row.solutionIdA, row.nodeIdA)}
													>
														A ↗
													</a>
													<!-- eslint-enable svelte/no-navigation-without-resolve -->
												{/if}
												{#if row.solutionIdB}
													<!-- eslint-disable svelte/no-navigation-without-resolve -->
													<a
														class="fp-btn fp-btn-ghost fp-btn-sm"
														href={workbenchUrl(row.solutionIdB, row.nodeIdB)}
													>
														B ↗
													</a>
													<!-- eslint-enable svelte/no-navigation-without-resolve -->
												{/if}
												{#if !row.solutionIdA && !row.solutionIdB}
													<span class="fp-help">—</span>
												{/if}
											</div>
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				</section>
			{:else if compareTab === 'textures'}
				<div class="fp-rep-texture-grid">
					{#each [{ title: 'Suit Texture', rows: comparison.bySuitTexture }, { title: 'Board Pairing', rows: comparison.byPairing }, { title: 'Connectedness', rows: comparison.byConnectedness }, { title: 'High Card', rows: comparison.byHighCard }] as bucket (bucket.title)}
						<section
							class="fp-panel fp-section-stack gap-2"
							aria-label={`${bucket.title} comparison`}
						>
							<h3 class="fp-h3">{bucket.title}</h3>
							<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
							<div
								class="fp-table-scroll"
								role="region"
								tabindex="0"
								aria-label={`${bucket.title} deltas table`}
							>
								<table class="fp-table" aria-label={`${bucket.title} deltas`}>
									<thead>
										<tr>
											<th>Group</th>
											<th class="num">Flops</th>
											<th class="num">Agg Δ</th>
											<th class="num">OOP EV Δ</th>
											<th class="num">IP EV Δ</th>
										</tr>
									</thead>
									<tbody>
										{#each bucket.rows as grp (grp.key)}
											<tr>
												<td><strong>{grp.label}</strong></td>
												<td class="num">{grp.flopCount}</td>
												<td class="num {deltaTone(grp.aggDelta)}">
													{formatSigned(grp.aggDelta * 100, 1)} pp
												</td>
												<td class="num {deltaTone(grp.oopEvDelta)}">
													{formatSigned(grp.oopEvDelta, 3)}
												</td>
												<td class="num {deltaTone(grp.ipEvDelta)}">
													{formatSigned(grp.ipEvDelta, 3)}
												</td>
											</tr>
										{/each}
									</tbody>
								</table>
							</div>
						</section>
					{/each}
				</div>
			{:else}
				<section
					class="fp-panel fp-section-stack gap-3"
					aria-label="13 by 13 hand class delta grid"
				>
					<div class="fp-rep-table-controls">
						<span class="fp-help">
							Green cells favor Report B; red cells favor Report A ({playerLabel(
								comparison.player
							)}).
						</span>
						<div class="fp-pill-row" role="group" aria-label="Hand class delta metric">
							<button
								type="button"
								class="fp-tab-pill {handDeltaMetric === 'ev' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (handDeltaMetric = 'ev')}
							>
								EV Δ ({unitSuffix})
							</button>
							<button
								type="button"
								class="fp-tab-pill {handDeltaMetric === 'agg' ? 'fp-tab-pill-active' : ''}"
								onclick={() => (handDeltaMetric = 'agg')}
							>
								Aggressive % Δ
							</button>
						</div>
					</div>

					<div class="fp-matrix-13" role="group" aria-label="13 by 13 report delta hand class grid">
						{#each handDeltaGrid as cell (cell.index)}
							<div
								class="fp-mcell {cell.hasData ? '' : 'fp-mcell-empty'}"
								aria-label={`${cell.label} delta ${cell.subtext || 'none'}`}
							>
								<svg
									class="fp-mcell-bg"
									viewBox="0 0 100 100"
									preserveAspectRatio="none"
									aria-hidden="true"
								>
									<rect x="0" y="0" width="100" height="100" fill={cell.fill} />
								</svg>
								<span class="fp-mcell-label">{cell.label}</span>
								{#if cell.subtext}
									<span class="fp-mcell-sub num">{cell.subtext}</span>
								{/if}
							</div>
						{/each}
					</div>
				</section>
			{/if}
		{/if}
	{/if}
</div>
