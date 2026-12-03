<script lang="ts">
	import { ApiClientError, getReportAggregate } from '#lib/solver/api.ts';
	import type { AggregateReportView, Player, ReportSummary } from '#lib/solver/api-types.ts';
	import {
		cardRank,
		cardSuit,
		formatEvShort,
		formatPct,
		formatSigned,
		formatUnitSuffix,
		playerLabel,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';
	import {
		computeBestSizeSweep,
		detectSweepGroups,
		formatReportLineLabel,
		parseSweepTag,
		splitBoardCards,
		type BestSizeSweepResult,
		type SweepCandidateInput,
		type SweepGroupSummary
	} from '#lib/solver/reports.ts';

	interface Props {
		reports: readonly ReportSummary[];
		initialSweepId?: string;
		onOpenLauncher?: () => void;
	}

	let { reports, initialSweepId = '', onOpenLauncher }: Props = $props();

	const eligibleReports = $derived(reports.filter((r) => r.completed_flops > 0));
	const detectedSweeps = $derived<SweepGroupSummary[]>(detectSweepGroups(eligibleReports));

	let selectedCandidateIds = $state<string[]>([]);
	let baselineId = $state<string>('');
	let hero = $state<Player>(0);
	let selectedLine = $state<string>('');
	let flopSort = $state<'gap' | 'weight' | 'winner_ev' | 'board'>('gap');

	let loadedAggs = $state<Record<string, AggregateReportView>>({});
	let loading = $state(false);
	let errorMsg = $state<string | null>(null);
	let initializedSweep = false;
	let activeAbort: AbortController | null = null;

	const SWEEP_PALETTE = [
		'#196b42',
		'#9c4a08',
		'#b41d1d',
		'#7e1c87',
		'#1d6f5c',
		'#334e6e',
		'#981539',
		'#4c3a14'
	] as const;

	function applySweepGroup(group: SweepGroupSummary): void {
		selectedCandidateIds = [...group.candidateIds];
		baselineId = group.baselineId ?? '';
		if (group.targetPlayer === 'ip') {
			hero = 1;
		} else {
			hero = 0;
		}
	}

	$effect(() => {
		if (initializedSweep || eligibleReports.length < 2) return;
		if (initialSweepId) {
			const match = detectedSweeps.find((g) => g.sweepId === initialSweepId);
			if (match) {
				applySweepGroup(match);
				initializedSweep = true;
				return;
			}
		}
		if (detectedSweeps.length > 0) {
			applySweepGroup(detectedSweeps[0]!);
			initializedSweep = true;
			return;
		}
		selectedCandidateIds = eligibleReports
			.slice(0, Math.min(3, eligibleReports.length))
			.map((r) => r.id);
		initializedSweep = true;
	});

	function toggleCandidate(id: string): void {
		if (selectedCandidateIds.includes(id)) {
			selectedCandidateIds = selectedCandidateIds.filter((x) => x !== id);
		} else {
			selectedCandidateIds = [...selectedCandidateIds, id];
			if (baselineId === id) baselineId = '';
		}
	}

	function shortCandidateLabel(r: ReportSummary): { label: string; sizePct: number | null } {
		const meta = parseSweepTag(r.notes);
		if (meta?.sizePct !== null && meta?.sizePct !== undefined) {
			return { label: `${meta.sizePct}% pot`, sizePct: meta.sizePct };
		}
		const parts = r.title.split('·');
		const tail = parts.length > 1 ? parts[parts.length - 1]!.trim() : r.title;
		return { label: tail, sizePct: null };
	}

	const commonLines = $derived.by(() => {
		const chosen = eligibleReports.filter((r) => selectedCandidateIds.includes(r.id));
		if (chosen.length === 0) return [''];
		let shared = [...chosen[0]!.lines];
		for (let i = 1; i < chosen.length; i += 1) {
			const set = new Set(chosen[i]!.lines);
			shared = shared.filter((l) => set.has(l));
		}
		return shared.length > 0 ? shared : [''];
	});

	async function loadSweepAggregates(ids: string[], baseId: string, line: string): Promise<void> {
		const unique = [...new Set([...ids, ...(baseId ? [baseId] : [])])];
		if (ids.length < 2) {
			loadedAggs = {};
			return;
		}
		activeAbort?.abort();
		const ctrl = new AbortController();
		activeAbort = ctrl;
		loading = true;
		errorMsg = null;
		try {
			const entries = await Promise.all(
				unique.map(async (id) => [id, await getReportAggregate(id, line, ctrl.signal)] as const)
			);
			if (ctrl.signal.aborted) return;
			loadedAggs = Object.fromEntries(entries);
		} catch (err) {
			if (ctrl.signal.aborted) return;
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to load reports for Best-Size Sweep.';
			loadedAggs = {};
		} finally {
			if (!ctrl.signal.aborted) loading = false;
		}
	}

	$effect(() => {
		const ids = [...selectedCandidateIds];
		const base = baselineId;
		const line = selectedLine;
		void loadSweepAggregates(ids, base, line);
	});

	const sweepResult = $derived.by<BestSizeSweepResult | null>(() => {
		const inputs: SweepCandidateInput[] = [];
		for (const id of selectedCandidateIds) {
			const rep = eligibleReports.find((r) => r.id === id);
			const agg = loadedAggs[id];
			if (!rep || !agg) return null;
			const meta = shortCandidateLabel(rep);
			inputs.push({ id, label: meta.label, sizePct: meta.sizePct, aggregate: agg });
		}
		if (inputs.length < 2) return null;
		const baseAgg = baselineId ? (loadedAggs[baselineId] ?? null) : null;
		return computeBestSizeSweep(inputs, hero, baseAgg);
	});

	const colorByCandidateId = $derived.by(() => {
		const m: Record<string, string> = {};
		selectedCandidateIds.forEach((id, idx) => {
			m[id] = SWEEP_PALETTE[idx % SWEEP_PALETTE.length]!;
		});
		return m;
	});

	const winShareSegments = $derived.by(() => {
		if (!sweepResult) return [];
		let x = 0;
		const segs: Array<{
			id: string;
			label: string;
			share: number;
			x: number;
			width: number;
			fill: string;
		}> = [];
		for (const c of sweepResult.candidates) {
			if (c.winsWeightShare <= 1e-6) continue;
			const width = c.winsWeightShare * 100;
			segs.push({
				id: c.id,
				label: c.label,
				share: c.winsWeightShare,
				x,
				width,
				fill: colorByCandidateId[c.id] ?? '#196b42'
			});
			x += width;
		}
		return segs;
	});

	const sortedFlops = $derived.by(() => {
		if (!sweepResult) return [];
		const copy = [...sweepResult.flops];
		copy.sort((a, b) => {
			if (flopSort === 'board') return a.board.localeCompare(b.board);
			if (flopSort === 'weight') return b.weight - a.weight;
			if (flopSort === 'winner_ev') return b.winnerEv - a.winnerEv;
			return b.runnerUpGapChips - a.runnerUpGapChips;
		});
		return copy;
	});

	const unitSuffix = $derived(sweepResult ? formatUnitSuffix(sweepResult.payoffUnit) : 'bb');
</script>

<div class="fp-section-stack gap-4" data-testid="best-size-sweep-view">
	<section class="fp-panel fp-section-stack gap-3" aria-label="Best-Size Sweep configuration">
		<div class="fp-rep-bar-title">
			<div>
				<h2 class="fp-h2 mb-0">Best-Size Sweep Analyzer</h2>
				<p class="fp-help">
					Measure which single bet sizing maximizes EV on each flop and the exact aggregate EV cost
					of simplifying to one sizing.
				</p>
			</div>
			{#if onOpenLauncher}
				<button type="button" class="fp-btn fp-btn-primary fp-btn-sm" onclick={onOpenLauncher}>
					Launch New Size Sweep
				</button>
			{/if}
		</div>

		{#if detectedSweeps.length > 0}
			<div class="fp-pill-row" role="group" aria-label="Detected sweep groups">
				<span class="fp-help">Saved Sweeps:</span>
				{#each detectedSweeps as grp (grp.sweepId)}
					<button type="button" class="fp-tab-pill" onclick={() => applySweepGroup(grp)}>
						{grp.label} ({grp.candidateIds.length} sizes{grp.baselineId ? ' + baseline' : ''})
					</button>
				{/each}
			</div>
		{/if}

		{#if eligibleReports.length < 2}
			<p class="fp-help">
				At least two completed reports on overlapping flops are required. Use
				<strong>Launch New Size Sweep</strong> to queue single-size reports (plus an optional multi-size
				baseline) automatically.
			</p>
		{:else}
			<div class="fp-rep-sweep-controls">
				<div class="fp-field">
					<span class="fp-label">Candidate Single-Size Reports (pick 2+)</span>
					<div class="fp-pill-row" role="group" aria-label="Candidate sizing reports">
						{#each eligibleReports as rep (rep.id)}
							{@const active = selectedCandidateIds.includes(rep.id)}
							<button
								type="button"
								class="fp-tab-pill {active ? 'fp-tab-pill-active' : ''}"
								aria-pressed={active}
								onclick={() => toggleCandidate(rep.id)}
							>
								{rep.title} ({rep.completed_flops})
							</button>
						{/each}
					</div>
				</div>

				<div class="fp-rep-compare-pickers">
					<div class="fp-field">
						<label class="fp-label" for="sweep-baseline-select">
							Multi-Size Baseline (optional)
						</label>
						<select id="sweep-baseline-select" class="fp-select" bind:value={baselineId}>
							<option value="">None (compare vs per-flop best single size)</option>
							{#each eligibleReports.filter((r) => !selectedCandidateIds.includes(r.id)) as rep (rep.id)}
								<option value={rep.id}>{rep.title}</option>
							{/each}
						</select>
					</div>

					<div class="fp-field">
						<label class="fp-label" for="sweep-line-select">Shared Line</label>
						<select id="sweep-line-select" class="fp-select" bind:value={selectedLine}>
							{#each commonLines as line (line || '__root__')}
								<option value={line}>{formatReportLineLabel(line)}</option>
							{/each}
						</select>
					</div>

					<div class="fp-field">
						<span class="fp-label">EV Perspective</span>
						<div class="fp-pill-row" role="group" aria-label="Sweep hero perspective">
							<button
								type="button"
								class="fp-tab-pill {hero === 0 ? 'fp-tab-pill-active' : ''}"
								aria-pressed={hero === 0}
								onclick={() => (hero = 0)}
							>
								OOP
							</button>
							<button
								type="button"
								class="fp-tab-pill {hero === 1 ? 'fp-tab-pill-active' : ''}"
								aria-pressed={hero === 1}
								onclick={() => (hero = 1)}
							>
								IP
							</button>
						</div>
					</div>
				</div>
			</div>
		{/if}
	</section>

	{#if errorMsg}
		<div class="fp-alert fp-alert-err" role="alert">{errorMsg}</div>
	{:else if loading}
		<div class="fp-panel">
			<p class="fp-help">Computing Best-Size Sweep across matched flops…</p>
		</div>
	{:else if sweepResult}
		{@const bestSingle = sweepResult.candidates.find((c) => c.id === sweepResult.bestSingleId)!}
		<section class="fp-panel fp-section-stack gap-3" aria-label="Best-Size Sweep summary">
			<div class="fp-rep-kpi-grid">
				<div class="fp-rep-kpi-card">
					<span class="fp-help">Best Fixed Single Size ({playerLabel(sweepResult.hero)})</span>
					<strong class="fp-rep-kpi-val" data-testid="sweep-best-single">
						{bestSingle.label}
					</strong>
					<span class="fp-help num">
						Fixed EV: {formatEvShort(bestSingle.fixedEv)}
						{unitSuffix} · Wins {formatPct(bestSingle.winsWeightShare)} weight
					</span>
				</div>
				<div class="fp-rep-kpi-card">
					<span class="fp-help">Per-Flop Optimal Single (Oracle)</span>
					<strong class="num fp-rep-kpi-val">
						{formatEvShort(sweepResult.oracleEv)}
						{unitSuffix}
					</strong>
					<span class="fp-help num">
						Best single loses {formatSigned(bestSingle.costVsOraclePctPot, 2)}% pot vs oracle
					</span>
				</div>
				<div class="fp-rep-kpi-card">
					<span class="fp-help">Multi-Size Baseline EV</span>
					<strong class="num fp-rep-kpi-val">
						{sweepResult.baselineEv !== null
							? `${formatEvShort(sweepResult.baselineEv)} ${unitSuffix}`
							: 'Not selected'}
					</strong>
					<span class="fp-help num">
						{#if bestSingle.costVsBaselinePctPot !== null}
							Best single cost: {formatSigned(bestSingle.costVsBaselinePctPot, 2)}% pot
						{:else}
							Select a multi-size report to measure full simplification cost
						{/if}
					</span>
				</div>
				<div class="fp-rep-kpi-card">
					<span class="fp-help">Matched Flops</span>
					<strong class="num fp-rep-kpi-val">{sweepResult.matchedFlopCount}</strong>
					<span class="fp-help num">Pot: {sweepResult.pot.toFixed(1)} {unitSuffix}</span>
				</div>
			</div>

			<div class="fp-subpanel fp-section-stack gap-2">
				<span class="fp-label">Weighted Flop Win Share by Sizing</span>
				<svg
					class="fp-rep-bar-svg"
					viewBox="0 0 100 10"
					preserveAspectRatio="none"
					role="img"
					aria-label={`Weighted flop win share: ${winShareSegments.map((s) => `${s.label} ${formatPct(s.share)}`).join(', ')}`}
				>
					<rect x="0" y="0" width="100" height="10" fill="#10141b" />
					{#each winShareSegments as seg (seg.id)}
						<rect x={seg.x} y="0" width={seg.width} height="10" fill={seg.fill}>
							<title>{seg.label}: {formatPct(seg.share)}</title>
						</rect>
					{/each}
				</svg>
				<div class="fp-rep-bar-legend">
					{#each sweepResult.candidates as cand (cand.id)}
						<span class="fp-rep-legend-item">
							<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
								<rect
									x="0"
									y="0"
									width="12"
									height="12"
									rx="3"
									fill={colorByCandidateId[cand.id] ?? '#196b42'}
								/>
							</svg>
							<strong>{cand.label}</strong>
							<span class="num fp-help">
								{cand.winsCount} flops ({formatPct(cand.winsWeightShare)})
							</span>
						</span>
					{/each}
				</div>
			</div>

			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div
				class="fp-table-scroll"
				role="region"
				tabindex="0"
				aria-label="Aggregate simplification EV cost table"
			>
				<table class="fp-table" aria-label="Aggregate simplification EV cost by candidate sizing">
					<thead>
						<tr>
							<th>Candidate Sizing</th>
							<th class="num">Flops Won</th>
							<th class="num">Win Share</th>
							<th class="num">Weighted EV</th>
							<th class="num">Cost vs Oracle</th>
							{#if sweepResult.baselineEv !== null}
								<th class="num">Cost vs Multi-Size</th>
							{/if}
							<th class="num">Avg Agg %</th>
						</tr>
					</thead>
					<tbody>
						{#each sweepResult.candidates as cand (cand.id)}
							<tr class={cand.id === sweepResult.bestSingleId ? 'fp-rep-winner-row' : ''}>
								<td>
									<strong>{cand.label}</strong>
									{#if cand.id === sweepResult.bestSingleId}
										<span class="fp-badge-subtle">Best Single</span>
									{/if}
								</td>
								<td class="num">{cand.winsCount}</td>
								<td class="num">{formatPct(cand.winsWeightShare)}</td>
								<td class="num"><strong>{formatEvShort(cand.fixedEv)}</strong></td>
								<td class="num {cand.costVsOracleChips < -1e-4 ? 'fp-ev-neg' : ''}">
									{formatSigned(cand.costVsOracleChips, 3)} ({formatSigned(
										cand.costVsOraclePctPot,
										2
									)}% pot)
								</td>
								{#if sweepResult.baselineEv !== null}
									<td class="num {(cand.costVsBaselineChips ?? 0) < -1e-4 ? 'fp-ev-neg' : ''}">
										{formatSigned(cand.costVsBaselineChips, 3)} ({formatSigned(
											cand.costVsBaselinePctPot,
											2
										)}% pot)
									</td>
								{/if}
								<td class="num">{formatPct(cand.avgAggFreq)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>

		<div class="fp-rep-texture-grid">
			{#each [{ title: 'Winning Size by Suit Texture', rows: sweepResult.bySuitTexture }, { title: 'Winning Size by Pairing', rows: sweepResult.byPairing }, { title: 'Winning Size by Connectedness', rows: sweepResult.byConnectedness }, { title: 'Winning Size by High Card', rows: sweepResult.byHighCard }] as bucket (bucket.title)}
				<section class="fp-panel fp-section-stack gap-2" aria-label={bucket.title}>
					<h3 class="fp-h3">{bucket.title}</h3>
					<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
					<div
						class="fp-table-scroll"
						role="region"
						tabindex="0"
						aria-label={`${bucket.title} table`}
					>
						<table class="fp-table" aria-label={bucket.title}>
							<thead>
								<tr>
									<th>Texture</th>
									<th class="num">Flops</th>
									<th>Best Size</th>
									<th class="num">Best EV</th>
									<th class="num">vs Oracle</th>
								</tr>
							</thead>
							<tbody>
								{#each bucket.rows as grp (grp.key)}
									<tr>
										<td><strong>{grp.label}</strong></td>
										<td class="num">{grp.flopCount}</td>
										<td><span class="fp-badge-subtle">{grp.bestCandidateLabel}</span></td>
										<td class="num">{formatEvShort(grp.bestCandidateEv)}</td>
										<td class="num {grp.costVsOracleChips < -1e-4 ? 'fp-ev-neg' : ''}">
											{formatSigned(grp.costVsOracleChips, 3)}
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				</section>
			{/each}
		</div>

		<section class="fp-panel fp-section-stack gap-3" aria-label="Per-flop winning bet size">
			<div class="fp-rep-table-controls">
				<h3 class="fp-h3 mb-0">Per-Flop Winning Sizing ({sortedFlops.length} flops)</h3>
				<div class="fp-pill-row" role="group" aria-label="Sort per-flop sweep winners">
					<button
						type="button"
						class="fp-tab-pill {flopSort === 'gap' ? 'fp-tab-pill-active' : ''}"
						onclick={() => (flopSort = 'gap')}
					>
						Biggest EV Edge
					</button>
					<button
						type="button"
						class="fp-tab-pill {flopSort === 'weight' ? 'fp-tab-pill-active' : ''}"
						onclick={() => (flopSort = 'weight')}
					>
						Weight
					</button>
					<button
						type="button"
						class="fp-tab-pill {flopSort === 'winner_ev' ? 'fp-tab-pill-active' : ''}"
						onclick={() => (flopSort = 'winner_ev')}
					>
						Winner EV
					</button>
					<button
						type="button"
						class="fp-tab-pill {flopSort === 'board' ? 'fp-tab-pill-active' : ''}"
						onclick={() => (flopSort = 'board')}
					>
						Flop
					</button>
				</div>
			</div>

			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div
				class="fp-table-scroll"
				role="region"
				tabindex="0"
				aria-label="Per-flop winning bet size table"
			>
				<table class="fp-table" aria-label="Per-flop Best-Size Sweep table">
					<thead>
						<tr>
							<th>Flop</th>
							<th class="num">Weight</th>
							<th>Best Size</th>
							<th class="num">Edge vs 2nd</th>
							{#each sweepResult.candidates as cand (cand.id)}
								<th class="num">{cand.label} EV</th>
							{/each}
							{#if sweepResult.baselineEv !== null}
								<th class="num">Multi-Size EV</th>
							{/if}
						</tr>
					</thead>
					<tbody>
						{#each sortedFlops as row (row.board)}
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
								<td><span class="fp-badge-subtle">{row.winnerLabel}</span></td>
								<td class="num fp-ev-pos">
									+{row.runnerUpGapChips.toFixed(3)} ({row.runnerUpGapPctPot.toFixed(2)}% pot)
								</td>
								{#each sweepResult.candidates as cand (cand.id)}
									{@const ev = row.candidateEvs[cand.id]}
									<td class="num {cand.id === row.winnerId ? 'fp-ev-pos' : ''}">
										{#if cand.id === row.winnerId}
											<strong>{formatEvShort(ev)}</strong>
										{:else}
											{formatEvShort(ev)}
										{/if}
									</td>
								{/each}
								{#if sweepResult.baselineEv !== null}
									<td class="num">{formatEvShort(row.baselineEv)}</td>
								{/if}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{:else if selectedCandidateIds.length >= 2}
		<div class="fp-panel">
			<p class="fp-help">
				Selected reports have no overlapping completed flops at this line. Pick reports solved on
				the same flop subset.
			</p>
		</div>
	{/if}
</div>
