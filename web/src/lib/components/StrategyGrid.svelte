<script lang="ts">
	import type {
		ActionView,
		GridCellAnalysis,
		GridCellStrategy,
		NodeAnalysisView,
		NodeSnapshot,
		PayoffUnit,
		Player
	} from '#lib/solver/api-types.ts';
	import {
		actionVisual,
		eqrHeatFill,
		equityHeatFill,
		evHeatFill,
		formatEqr,
		formatEvShort,
		formatNumber,
		formatPct,
		formatUnitSuffix,
		HEATMAP_STOPS,
		OVERLAY_TABS,
		playerLabel,
		regretHeatFill,
		type GridOverlay
	} from '#lib/solver/grid.ts';

	interface Props {
		snapshot: NodeSnapshot;
		analysis: NodeAnalysisView | null;
		overlay: GridOverlay;
		viewedPlayer: Player;
		selectedHand: string;
		payoffUnit: PayoffUnit;
		overrideGrid?: readonly GridCellStrategy[] | null;
		overrideRangeFreqs?: readonly number[] | null;
		overrideActions?: readonly ActionView[] | null;
		overrideBanner?: string | null;
		onDismissOverride?: () => void;
		lockCellSelectionMode?: boolean;
		selectedLockCells?: ReadonlySet<string>;
		onToggleLockCell?: (label: string) => void;
		filteredHandLabels?: ReadonlySet<string> | null;
		categoryFilterLabel?: string | null;
		categoryFilterSummary?: string | null;
		onClearCategoryFilter?: () => void;
		onSelectHand: (label: string) => void;
		onSelectOverlay: (overlay: GridOverlay) => void;
		onSelectPlayer: (player: Player) => void;
	}

	let {
		snapshot,
		analysis,
		overlay,
		viewedPlayer,
		selectedHand,
		payoffUnit,
		overrideGrid = null,
		overrideRangeFreqs = null,
		overrideActions = null,
		overrideBanner = null,
		onDismissOverride,
		lockCellSelectionMode = false,
		selectedLockCells,
		onToggleLockCell,
		filteredHandLabels = null,
		categoryFilterLabel = null,
		categoryFilterSummary = null,
		onClearCategoryFilter,
		onSelectHand,
		onSelectOverlay,
		onSelectPlayer
	}: Props = $props();

	let hoveredHand = $state<string | null>(null);

	const actions = $derived<readonly ActionView[]>(overrideActions ?? snapshot.node.actions ?? []);
	const actionColors = $derived(actions.map((a) => actionVisual(a, actions)));
	const activeGrid = $derived<readonly GridCellStrategy[]>(overrideGrid ?? snapshot.grid);
	const activeRangeFreqs = $derived<readonly number[] | null>(
		overrideRangeFreqs ?? snapshot.range_action_freqs
	);

	const analysisByLabel = $derived.by(() => {
		const map: Record<string, GridCellAnalysis> = {};
		if (analysis) {
			for (const cell of analysis.grid) {
				map[cell.label] = cell;
			}
		}
		return map;
	});

	const maxAbsEv = $derived.by(() => {
		let m = 0.01;
		if (analysis) {
			for (const c of analysis.grid) {
				if (c.ev !== null && Number.isFinite(c.ev)) {
					m = Math.max(m, Math.abs(c.ev));
				}
			}
		}
		return m;
	});

	interface CellDisplay {
		strat: GridCellStrategy;
		anal: GridCellAnalysis | null;
		muted: boolean;
		segments: Array<{ x: number; w: number; fill: string }>;
		heatFill: string;
		metricText: string;
	}

	const cells = $derived<CellDisplay[]>(
		activeGrid.map((strat) => {
			const anal = analysisByLabel[strat.label] ?? null;
			const muted = strat.reach <= 0;
			const segments: Array<{ x: number; w: number; fill: string }> = [];

			if (overlay === 'strategy' && !muted && strat.action_freqs) {
				let cursor = 0;
				for (let i = 0; i < strat.action_freqs.length; i += 1) {
					const f = strat.action_freqs[i] ?? 0;
					if (f <= 0) continue;
					const w = Math.max(0, Math.min(100 - cursor, f * 100));
					segments.push({
						x: cursor,
						w,
						fill: actionColors[i]?.bg ?? HEATMAP_STOPS.neutral
					});
					cursor += w;
				}
			}

			let heatFill: string = HEATMAP_STOPS.empty;
			let metricText = '';

			if (!muted) {
				if (overlay === 'strategy') {
					if (strat.action_freqs && strat.action_freqs.length > 0) {
						let bestIdx = 0;
						for (let i = 1; i < strat.action_freqs.length; i += 1) {
							if ((strat.action_freqs[i] ?? 0) > (strat.action_freqs[bestIdx] ?? 0)) {
								bestIdx = i;
							}
						}
						const topFreq = strat.action_freqs[bestIdx] ?? 0;
						metricText = `${Math.round(topFreq * 100)}%`;
					} else {
						heatFill = HEATMAP_STOPS.neutral;
						metricText = `${strat.reach.toFixed(1)}`;
					}
				} else if (overlay === 'ev') {
					heatFill = evHeatFill(anal?.ev ?? null, maxAbsEv);
					metricText = formatEvShort(anal?.ev ?? null);
				} else if (overlay === 'regret') {
					heatFill = regretHeatFill(anal?.ev_regret ?? null, snapshot.node.pot);
					metricText =
						anal?.ev_regret !== null && anal?.ev_regret !== undefined
							? formatNumber(anal.ev_regret, 2)
							: '—';
				} else if (overlay === 'equity') {
					heatFill = equityHeatFill(anal?.equity ?? null);
					metricText =
						anal?.equity !== null && anal?.equity !== undefined
							? `${Math.round(anal.equity * 100)}%`
							: '—';
				} else if (overlay === 'eqr') {
					heatFill = eqrHeatFill(anal?.eqr ?? null);
					metricText = formatEqr(anal?.eqr ?? null);
				}
			}

			return {
				strat,
				anal,
				muted,
				segments,
				heatFill,
				metricText
			};
		})
	);

	const activeHandLabel = $derived(hoveredHand ?? selectedHand);
	const activeCell = $derived(cells.find((c) => c.strat.label === activeHandLabel) ?? null);
	const actingPlayer = $derived(
		snapshot.node.kind === 'decision' ? (snapshot.node.player ?? 0) : null
	);
	const unit = $derived(formatUnitSuffix(payoffUnit));
</script>

<section class="fp-panel" aria-label="13 by 13 strategy matrix">
	<div class="fp-matrix-toolbar">
		<div class="fp-matrix-tabs" role="group" aria-label="Viewed range seat">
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

		<div class="fp-matrix-tabs" role="tablist" aria-label="Grid overlay mode">
			{#each OVERLAY_TABS as tab (tab.id)}
				<button
					type="button"
					role="tab"
					class="fp-tab-pill"
					aria-selected={overlay === tab.id}
					onclick={() => onSelectOverlay(tab.id)}
					title={`${tab.label} overlay (Shortcut: ${tab.shortcut})`}
				>
					<span>{tab.label}</span>
				</button>
			{/each}
		</div>
	</div>

	{#if overrideBanner}
		<div class="fp-lock-preview-banner" role="status">
			<span>{overrideBanner}</span>
			{#if onDismissOverride}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={onDismissOverride}>
					Exit Preview
				</button>
			{/if}
		</div>
	{/if}

	{#if categoryFilterLabel && filteredHandLabels}
		<div class="fp-cat-filter-banner" role="status">
			<span>
				Category filter: <strong>{categoryFilterLabel}</strong>
				{#if categoryFilterSummary}
					<span class="fp-help num ml-1">({categoryFilterSummary})</span>
				{/if}
			</span>
			{#if onClearCategoryFilter}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={onClearCategoryFilter}>
					Clear Filter
				</button>
			{/if}
		</div>
	{/if}

	<div class="fp-hover-strip" aria-live="polite" aria-label="Active hand class summary">
		{#if activeCell}
			<div class="flex flex-wrap items-center gap-3">
				<strong class="fp-mono">{activeCell.strat.label}</strong>
				<span class="fp-help num">
					{activeCell.strat.combo_count} live · reach {activeCell.strat.reach.toFixed(2)}
				</span>
				{#if activeCell.strat.action_freqs && actions.length > 0}
					<div class="fp-action-breakdown">
						{#each actions as act, idx (act.child)}
							{@const freq = activeCell.strat.action_freqs[idx] ?? 0}
							{#if freq >= 0.005}
								<span class="fp-action-kv num">
									<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
										<rect
											x="0"
											y="0"
											width="10"
											height="10"
											rx="2"
											fill={actionColors[idx]?.bg ?? '#334e6e'}
										/>
									</svg>
									<span>{act.short_code} {formatPct(freq)}</span>
								</span>
							{/if}
						{/each}
					</div>
				{:else if snapshot.node.kind === 'decision' && actingPlayer !== viewedPlayer}
					<span class="fp-help">
						Viewing non-acting {playerLabel(viewedPlayer)} range (switch seat or overlay for EV/Equity)
					</span>
				{/if}
			</div>
			{#if activeCell.anal}
				<div class="fp-combo-metrics num">
					<span>EV {formatEvShort(activeCell.anal.ev)} {unit}</span>
					<span>Eq {formatPct(activeCell.anal.equity)}</span>
					<span>EQR {formatEqr(activeCell.anal.eqr)}</span>
					{#if activeCell.anal.ev_regret !== null}
						<span>Loss {formatNumber(activeCell.anal.ev_regret, 3)}</span>
					{/if}
				</div>
			{/if}
		{:else}
			<span class="fp-help">
				Hover or click any hand class in the 13×13 grid to inspect combos.
			</span>
		{/if}
	</div>

	<div class="fp-matrix-13" role="group" aria-label="13 by 13 hand class strategy grid">
		{#each cells as cell (cell.strat.label)}
			{@const isSelected = cell.strat.label === selectedHand}
			{@const isLockTarget = Boolean(
				lockCellSelectionMode && selectedLockCells?.has(cell.strat.label)
			)}
			{@const isFilterActive = filteredHandLabels !== null}
			{@const isFilterMatch = isFilterActive && filteredHandLabels.has(cell.strat.label)}
			{@const isFilteredOut = isFilterActive && !isFilterMatch}
			<button
				type="button"
				class="fp-mcell {isSelected ? 'fp-mcell-selected' : ''} {isLockTarget
					? 'fp-mcell-lock-target'
					: ''} {isFilterMatch ? 'fp-mcell-filter-match' : ''} {isFilteredOut
					? 'fp-mcell-filtered-out'
					: ''} {cell.muted ? 'fp-mcell-muted' : ''}"
				data-hand={cell.strat.label}
				data-filter-match={isFilterActive ? (isFilterMatch ? 'true' : 'false') : undefined}
				aria-pressed={lockCellSelectionMode ? isLockTarget : isSelected}
				title={`${cell.strat.label}${cell.muted ? ' (zero reach)' : ` · ${cell.metricText}`}${isFilterMatch && categoryFilterLabel ? ` · Matches ${categoryFilterLabel}` : ''}${lockCellSelectionMode ? ' · Click to toggle lock target' : ''}`}
				onmouseenter={() => {
					hoveredHand = cell.strat.label;
				}}
				onmouseleave={() => {
					hoveredHand = null;
				}}
				onfocus={() => {
					hoveredHand = cell.strat.label;
				}}
				onclick={() => {
					if (lockCellSelectionMode && onToggleLockCell) {
						onToggleLockCell(cell.strat.label);
					} else {
						onSelectHand(cell.strat.label);
					}
				}}
			>
				<svg
					class="fp-mcell-bg"
					viewBox="0 0 100 100"
					preserveAspectRatio="none"
					aria-hidden="true"
				>
					{#if isFilteredOut}
						<rect x="0" y="0" width="100" height="100" fill={HEATMAP_STOPS.empty} />
					{:else if overlay === 'strategy' && cell.segments.length > 0}
						<rect x="0" y="0" width="100" height="100" fill={HEATMAP_STOPS.empty} />
						{#each cell.segments as seg, sIdx (`${cell.strat.label}-${sIdx}`)}
							<rect x={seg.x} y="0" width={seg.w} height="100" fill={seg.fill} />
						{/each}
					{:else}
						<rect x="0" y="0" width="100" height="100" fill={cell.heatFill} />
					{/if}
				</svg>
				<span class="fp-mcell-label fp-grid-label">{cell.strat.label}</span>
				{#if cell.metricText}
					<span class="fp-mcell-metric num">{cell.metricText}</span>
				{/if}
			</button>
		{/each}
	</div>

	<div class="fp-legend-row" aria-label="Matrix legend">
		{#if overlay === 'strategy' && actions.length > 0 && (overrideGrid !== null || actingPlayer === viewedPlayer)}
			{#each actions as act, idx (act.child)}
				<span class="fp-legend-item num">
					<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
						<rect
							x="0"
							y="0"
							width="12"
							height="12"
							rx="2"
							fill={actionColors[idx]?.bg ?? '#334e6e'}
						/>
					</svg>
					<span>
						{act.text}
						{#if activeRangeFreqs && activeRangeFreqs[idx] !== undefined}
							({formatPct(activeRangeFreqs[idx])})
						{/if}
					</span>
				</span>
			{/each}
		{:else if overlay === 'ev'}
			<span>Weighted strictly by combo EV mass (reach × compatible villain combos)</span>
			{#if analysis?.range_summary}
				<span class="num">
					Range EV: <strong>{formatEvShort(analysis.range_summary.ev)} {unit}</strong>
				</span>
			{/if}
		{:else if overlay === 'regret'}
			<span>EV loss vs best pure action (lower = closer to equilibrium)</span>
			{#if analysis?.range_summary}
				<span class="num">
					Avg EV Loss: <strong>{formatNumber(analysis.range_summary.ev_regret, 4)} {unit}</strong>
				</span>
			{/if}
		{:else if overlay === 'equity'}
			<span>Exact card-removal showdown equity vs opponent reaching range</span>
			{#if analysis?.range_summary}
				<span class="num">
					Range Equity: <strong>{formatPct(analysis.range_summary.equity)}</strong>
				</span>
			{/if}
		{:else if overlay === 'eqr'}
			<span>Equity realization (pot-share EV ÷ raw showdown equity)</span>
			{#if analysis?.range_summary}
				<span class="num">
					Range EQR: <strong>{formatEqr(analysis.range_summary.eqr)}</strong>
				</span>
			{/if}
		{/if}
	</div>
</section>
