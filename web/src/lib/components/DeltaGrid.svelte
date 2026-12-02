<script lang="ts">
	import type { PayoffUnit, Player } from '#lib/solver/api-types.ts';
	import {
		DELTA_ACTION_AGGRESSIVE,
		DELTA_ACTION_MAX_ABS,
		type ActionAlignmentResult,
		type DeltaGridResult,
		type DeltaMetric
	} from '#lib/solver/compare.ts';
	import {
		formatEvShort,
		formatPct,
		formatSigned,
		formatUnitSuffix,
		HEATMAP_STOPS
	} from '#lib/solver/grid.ts';

	interface Props {
		deltaGrid: DeltaGridResult;
		alignment: ActionAlignmentResult;
		metric: DeltaMetric;
		actionKey: string;
		viewedPlayer: Player;
		actingPlayer: Player | null;
		selectedHand: string;
		labelA: string;
		labelB: string;
		unitA: PayoffUnit;
		unitB: PayoffUnit;
		onSelectHand: (label: string) => void;
		onSelectMetric: (metric: DeltaMetric) => void;
		onSelectActionKey: (key: string) => void;
		onSelectPlayer: (player: Player) => void;
	}

	let {
		deltaGrid,
		alignment,
		metric,
		actionKey,
		viewedPlayer,
		actingPlayer,
		selectedHand,
		labelA,
		labelB,
		unitA,
		unitB,
		onSelectHand,
		onSelectMetric,
		onSelectActionKey,
		onSelectPlayer
	}: Props = $props();

	let hoveredHand = $state<string | null>(null);

	const metricTabs = $derived<ReadonlyArray<{ id: DeltaMetric; label: string; disabled: boolean }>>(
		[
			{ id: 'freq', label: 'Δ Freq (%)', disabled: false },
			{ id: 'ev', label: `Δ EV (${formatUnitSuffix(unitA)})`, disabled: !deltaGrid.evComparable },
			{ id: 'ev_pct', label: 'Δ EV (% pot)', disabled: !deltaGrid.evComparable },
			{ id: 'equity', label: 'Δ Equity (%)', disabled: false }
		]
	);

	const actionOptions = $derived.by(() => {
		const opts: Array<{ key: string; label: string }> = [
			{ key: DELTA_ACTION_MAX_ABS, label: 'Max |Δ|' }
		];
		if (alignment.aggA !== null && alignment.aggB !== null) {
			opts.push({ key: DELTA_ACTION_AGGRESSIVE, label: 'Total Bet/Raise' });
		}
		for (const item of alignment.aligned) {
			if (item.idxA !== null && item.idxB !== null) {
				opts.push({ key: item.key, label: `${item.shortCode} · ${item.label}` });
			}
		}
		return opts;
	});

	const activeHandLabel = $derived(hoveredHand ?? selectedHand);
	const activeCell = $derived(deltaGrid.cells.find((c) => c.label === activeHandLabel) ?? null);
	const unit = $derived(formatUnitSuffix(unitA));
	const unitBLbl = $derived(formatUnitSuffix(unitB));

	function fmtSignedPts(val: number | null): string {
		if (val === null || !Number.isFinite(val)) return '—';
		const pts = val * 100;
		return `${pts > 0 ? '+' : ''}${pts.toFixed(1)}%`;
	}
</script>

<section class="fp-panel" aria-label="13 by 13 comparison delta grid">
	<div class="fp-matrix-toolbar">
		<div class="fp-matrix-tabs" role="group" aria-label="Delta grid seat">
			<button
				type="button"
				class="fp-tab-pill"
				aria-pressed={viewedPlayer === 0}
				onclick={() => onSelectPlayer(0)}
			>
				OOP{actingPlayer === 0 ? ' · Acting' : ''}
			</button>
			<button
				type="button"
				class="fp-tab-pill"
				aria-pressed={viewedPlayer === 1}
				onclick={() => onSelectPlayer(1)}
			>
				IP{actingPlayer === 1 ? ' · Acting' : ''}
			</button>
		</div>

		<div class="fp-matrix-tabs" role="tablist" aria-label="Delta metric mode">
			{#each metricTabs as tab (tab.id)}
				<button
					type="button"
					role="tab"
					class="fp-tab-pill"
					aria-selected={metric === tab.id}
					disabled={tab.disabled}
					title={tab.disabled
						? 'ChipEV (bb) and Tournament ICM (cste) use different payoff units and cannot be subtracted directly'
						: tab.label}
					onclick={() => onSelectMetric(tab.id)}
				>
					{tab.label}
				</button>
			{/each}
		</div>
	</div>

	{#if metric === 'freq'}
		<div class="fp-pill-row mb-2" role="group" aria-label="Delta frequency action selector">
			<span class="fp-help self-center">Action shift (B − A):</span>
			{#each actionOptions as opt (opt.key)}
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-xs"
					aria-pressed={actionKey === opt.key}
					onclick={() => onSelectActionKey(opt.key)}
				>
					{opt.label}
				</button>
			{/each}
		</div>
	{/if}

	{#if !deltaGrid.evComparable}
		<div class="fp-alert fp-alert-warn mb-2 text-xs" role="status">
			Comparing <strong>{unit.toUpperCase()}</strong> vs <strong>{unitBLbl.toUpperCase()}</strong>:
			strategy frequencies (<code>Δ Freq</code>) and showdown equity (<code>Δ Equity</code>) are
			directly comparable; EVs are displayed side-by-side in their own units rather than subtracted.
		</div>
	{/if}

	<div class="fp-hover-strip" aria-live="polite" aria-label="Active delta cell summary">
		{#if activeCell}
			<div class="flex flex-wrap items-center gap-3">
				<strong class="fp-mono">{activeCell.label}</strong>
				{#if activeCell.presence === 'both'}
					<span class="fp-help num">
						Reach {activeCell.reachA.toFixed(2)} → {activeCell.reachB.toFixed(2)}
					</span>
					{#if actionKey === DELTA_ACTION_MAX_ABS}
						<span class="num text-xs">
							Max |Δ Freq|: <strong>{formatPct(activeCell.maxAbsFreqDelta)}</strong>
						</span>
					{:else if activeCell.freqA !== null && activeCell.freqB !== null}
						<span class="num text-xs">
							Freq: {formatPct(activeCell.freqA)} → {formatPct(activeCell.freqB)}
							<strong
								class={(activeCell.freqDelta ?? 0) > 0.005
									? 'fp-ev-pos'
									: (activeCell.freqDelta ?? 0) < -0.005
										? 'fp-ev-neg'
										: ''}
							>
								({fmtSignedPts(activeCell.freqDelta)})
							</strong>
						</span>
					{/if}
				{:else if activeCell.presence === 'only_a'}
					<span class="fp-badge-subtle">
						In {labelA} only (reach {activeCell.reachA.toFixed(2)})
					</span>
				{:else if activeCell.presence === 'only_b'}
					<span class="fp-badge-subtle">
						In {labelB} only (reach {activeCell.reachB.toFixed(2)})
					</span>
				{:else}
					<span class="fp-help">Zero reach in both solutions</span>
				{/if}
			</div>

			<div class="fp-combo-metrics num">
				{#if deltaGrid.evComparable}
					<span>
						EV: {formatEvShort(activeCell.evA)} → {formatEvShort(activeCell.evB)}
						{unit}
						{#if activeCell.evDelta !== null}
							<strong
								class={activeCell.evDelta > 0.005
									? 'fp-ev-pos'
									: activeCell.evDelta < -0.005
										? 'fp-ev-neg'
										: ''}
							>
								({formatSigned(activeCell.evDelta, 2)}{activeCell.evDeltaPctPot !== null
									? ` / ${formatSigned(activeCell.evDeltaPctPot, 1)}% pot`
									: ''})
							</strong>
						{/if}
					</span>
				{:else}
					<span>
						EV A {formatEvShort(activeCell.evA)}
						{unit} · EV B {formatEvShort(activeCell.evB)}
						{unitBLbl}
					</span>
				{/if}
				{#if activeCell.equityDelta !== null}
					<span>
						Eq: {formatPct(activeCell.equityA)} → {formatPct(activeCell.equityB)} ({fmtSignedPts(
							activeCell.equityDelta
						)})
					</span>
				{/if}
			</div>
		{:else}
			<span class="fp-help">Hover or click any hand class to inspect per-combo B − A shifts.</span>
		{/if}
	</div>

	<div class="fp-matrix-13" role="group" aria-label="13 by 13 comparison delta matrix">
		{#each deltaGrid.cells as cell (cell.label)}
			{@const isSelected = cell.label === selectedHand}
			{@const isMuted = cell.presence === 'empty'}
			<button
				type="button"
				class="fp-mcell {isSelected ? 'fp-mcell-selected' : ''} {isMuted ? 'fp-mcell-muted' : ''}"
				data-delta-hand={cell.label}
				aria-pressed={isSelected}
				title={`${cell.label}${cell.metricText ? ` · ${cell.metricText}` : ' · empty'}`}
				onmouseenter={() => {
					hoveredHand = cell.label;
				}}
				onmouseleave={() => {
					hoveredHand = null;
				}}
				onfocus={() => {
					hoveredHand = cell.label;
				}}
				onclick={() => onSelectHand(cell.label)}
			>
				<svg
					class="fp-mcell-bg"
					viewBox="0 0 100 100"
					preserveAspectRatio="none"
					aria-hidden="true"
				>
					<rect x="0" y="0" width="100" height="100" fill={cell.fill} />
				</svg>
				<span class="fp-mcell-label fp-grid-label">{cell.label}</span>
				{#if cell.metricText}
					<span class="fp-mcell-metric num">{cell.metricText}</span>
				{/if}
			</button>
		{/each}
	</div>

	<div class="fp-legend-row" aria-label="Delta matrix legend">
		<span class="fp-legend-item">
			<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
				<rect x="0" y="0" width="12" height="12" rx="2" fill={HEATMAP_STOPS.evPos[2]} />
			</svg>
			<span>Higher in B (+Δ)</span>
		</span>
		<span class="fp-legend-item">
			<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
				<rect x="0" y="0" width="12" height="12" rx="2" fill={HEATMAP_STOPS.neutral} />
			</svg>
			<span>Unchanged / Single-range</span>
		</span>
		<span class="fp-legend-item">
			<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
				<rect x="0" y="0" width="12" height="12" rx="2" fill={HEATMAP_STOPS.evNeg[2]} />
			</svg>
			<span>Lower in B (−Δ)</span>
		</span>
		<span class="fp-help num ml-auto">
			{#if metric === 'freq' && deltaGrid.rangeFreqDelta !== null}
				Range Δ: <strong>{fmtSignedPts(deltaGrid.rangeFreqDelta)}</strong>
			{:else if metric === 'ev' && deltaGrid.rangeEvDelta !== null}
				Range Δ EV: <strong>{formatSigned(deltaGrid.rangeEvDelta, 3)} {unit}</strong>
			{:else if metric === 'ev_pct' && deltaGrid.rangeEvDeltaPctPot !== null}
				Range Δ EV: <strong>{formatSigned(deltaGrid.rangeEvDeltaPctPot, 2)}% pot</strong>
			{:else if metric === 'equity' && deltaGrid.rangeEquityDelta !== null}
				Range Δ Eq: <strong>{fmtSignedPts(deltaGrid.rangeEquityDelta)}</strong>
			{/if}
		</span>
	</div>
</section>
