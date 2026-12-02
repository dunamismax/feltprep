<script lang="ts">
	import type {
		ActionView,
		NodeAnalysisView,
		NodeSnapshot,
		PayoffUnit,
		Player
	} from '#lib/solver/api-types.ts';
	import {
		buildAlignedCategoryRows,
		formatSignedPct,
		type ActiveCategoryFilter,
		type AlignedCategoryRow
	} from '#lib/solver/analytics.ts';
	import {
		actionVisual,
		formatEqr,
		formatEvShort,
		formatPct,
		formatUnitSuffix,
		HEATMAP_STOPS,
		playerLabel
	} from '#lib/solver/grid.ts';

	interface Props {
		snapshot: NodeSnapshot;
		oopAnalysis: NodeAnalysisView | null;
		ipAnalysis: NodeAnalysisView | null;
		viewedPlayer: Player;
		payoffUnit: PayoffUnit;
		activeFilter: ActiveCategoryFilter | null;
		onToggleFilter: (filter: ActiveCategoryFilter) => void;
		onClearFilter: () => void;
		onSelectPlayer: (player: Player) => void;
	}

	let {
		snapshot,
		oopAnalysis,
		ipAnalysis,
		viewedPlayer,
		payoffUnit,
		activeFilter,
		onToggleFilter,
		onClearFilter,
		onSelectPlayer
	}: Props = $props();

	const actions = $derived<readonly ActionView[]>(snapshot.node.actions ?? []);
	const actionColors = $derived(actions.map((a) => actionVisual(a, actions)));
	const actingPlayer = $derived<Player | null>(
		snapshot.node.kind === 'decision' ? (snapshot.node.player ?? 0) : null
	);
	const unit = $derived(formatUnitSuffix(payoffUnit));

	const madeRows = $derived(
		buildAlignedCategoryRows(oopAnalysis, ipAnalysis, viewedPlayer, 'made')
	);
	const drawRows = $derived(
		buildAlignedCategoryRows(oopAnalysis, ipAnalysis, viewedPlayer, 'draw')
	);

	interface BarSegment {
		x: number;
		w: number;
		fill: string;
	}

	function buildActionSegments(freqs: readonly number[] | null | undefined): BarSegment[] {
		if (!freqs || freqs.length === 0) return [];
		const segs: BarSegment[] = [];
		let cursor = 0;
		for (let i = 0; i < freqs.length; i += 1) {
			const f = freqs[i] ?? 0;
			if (f <= 0) continue;
			const w = Math.max(0, Math.min(100 - cursor, f * 100));
			segs.push({ x: cursor, w, fill: actionColors[i]?.bg ?? HEATMAP_STOPS.neutral });
			cursor += w;
		}
		return segs;
	}

	function shareBarWidth(pct: number | null | undefined): number {
		if (pct === null || pct === undefined || !Number.isFinite(pct) || pct <= 0) return 0;
		return Math.min(100, Math.max(1.5, pct * 100));
	}

	function handleRowClick(row: AlignedCategoryRow): void {
		onToggleFilter({ kind: row.kind, key: row.key, label: row.label });
	}
</script>

<div class="fp-analytics-block" aria-label="Hand category breakdown">
	<div class="fp-analytics-head">
		<div>
			<p class="fp-kicker">Hand Category Breakdown · OOP vs IP</p>
			<h3 class="fp-h3 mb-0">
				Made Hands &amp; Draws ({playerLabel(viewedPlayer)} strategy detail)
			</h3>
		</div>
		<div class="fp-btn-row">
			<div class="fp-matrix-tabs" role="group" aria-label="Breakdown focus seat">
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-xs"
					aria-pressed={viewedPlayer === 0}
					onclick={() => onSelectPlayer(0)}
				>
					OOP{actingPlayer === 0 ? ' · Acting' : ''}
				</button>
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-xs"
					aria-pressed={viewedPlayer === 1}
					onclick={() => onSelectPlayer(1)}
				>
					IP{actingPlayer === 1 ? ' · Acting' : ''}
				</button>
			</div>
			{#if activeFilter}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={onClearFilter}>
					Clear grid filter ({activeFilter.label})
				</button>
			{/if}
		</div>
	</div>

	<p class="fp-help mb-3">
		Click any Made Hand or Draw row to filter and highlight matching hand classes on the 13×13 grid.
		OOP and IP range shares compare composition side by side; stacked action bars show
		{#if actingPlayer === viewedPlayer}
			{playerLabel(viewedPlayer)}’s reach-weighted strategy at this node.
		{:else if actingPlayer !== null}
			{playerLabel(actingPlayer)}’s strategy when you switch to {playerLabel(actingPlayer)}.
		{:else}
			node range composition.
		{/if}
	</p>

	{#if actions.length > 0 && actingPlayer === viewedPlayer}
		<div class="fp-legend-row mb-3" aria-label="Category action bar legend">
			{#each actions as act, idx (act.child)}
				<span class="fp-legend-item num">
					<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
						<rect
							x="0"
							y="0"
							width="10"
							height="10"
							rx="2"
							fill={actionColors[idx]?.bg ?? HEATMAP_STOPS.neutral}
						/>
					</svg>
					<span>{act.short_code} · {act.text}</span>
				</span>
			{/each}
		</div>
	{/if}

	<div class="fp-cat-sections">
		<div class="fp-cat-group">
			<div class="fp-cat-group-title">
				<span>Made Hands</span>
				<span class="fp-help num">{madeRows.length} buckets</span>
			</div>

			{#if madeRows.length === 0}
				<p class="fp-help">Loading made-hand breakdown…</p>
			{:else}
				<div class="fp-table-wrap">
					<table class="fp-cat-table" aria-label="Made hand category breakdown for OOP and IP">
						<thead>
							<tr>
								<th scope="col">Category</th>
								<th scope="col">OOP %</th>
								<th scope="col">IP %</th>
								<th scope="col">Δ Share</th>
								<th scope="col">{playerLabel(viewedPlayer)} Action Mix</th>
								<th scope="col">EV ({unit})</th>
								<th scope="col">Eq</th>
								<th scope="col">EQR</th>
							</tr>
						</thead>
						<tbody>
							{#each madeRows as row (row.key)}
								{@const isSelected = activeFilter?.kind === 'made' && activeFilter.key === row.key}
								{@const segs = buildActionSegments(row.viewed?.action_freqs)}
								<tr class={isSelected ? 'fp-cat-row-active' : ''}>
									<td>
										<button
											type="button"
											class="fp-cat-filter-btn {isSelected ? 'fp-cat-filter-btn-active' : ''}"
											aria-pressed={isSelected}
											data-category-filter={`made:${row.key}`}
											onclick={() => handleRowClick(row)}
										>
											<span>{row.label}</span>
											<span class="fp-help num">
												({row.viewed?.combo_count ?? 0})
											</span>
										</button>
									</td>
									<td class="num">
										<div class="fp-share-cell">
											<span>{formatPct(row.oop?.range_pct ?? 0, 1)}</span>
											<svg
												class="fp-mini-share-svg"
												viewBox="0 0 100 6"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect x="0" y="0" width="100" height="6" rx="2" fill="#19212c" />
												<rect
													x="0"
													y="0"
													width={shareBarWidth(row.oop?.range_pct)}
													height="6"
													rx="2"
													fill="#10b981"
												/>
											</svg>
										</div>
									</td>
									<td class="num">
										<div class="fp-share-cell">
											<span>{formatPct(row.ip?.range_pct ?? 0, 1)}</span>
											<svg
												class="fp-mini-share-svg"
												viewBox="0 0 100 6"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect x="0" y="0" width="100" height="6" rx="2" fill="#19212c" />
												<rect
													x="0"
													y="0"
													width={shareBarWidth(row.ip?.range_pct)}
													height="6"
													rx="2"
													fill="#f59e0b"
												/>
											</svg>
										</div>
									</td>
									<td
										class="num {row.shareDelta > 0.005
											? 'fp-ev-pos'
											: row.shareDelta < -0.005
												? 'fp-ev-neg'
												: 'fp-help'}"
									>
										{formatSignedPct(row.shareDelta, 1)}
									</td>
									<td class="fp-cat-bar-cell">
										{#if segs.length > 0 && row.viewed?.action_freqs}
											<svg
												class="fp-cat-bar-svg"
												viewBox="0 0 100 10"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect
													x="0"
													y="0"
													width="100"
													height="10"
													rx="2"
													fill={HEATMAP_STOPS.empty}
												/>
												{#each segs as seg, sIdx (`${row.key}-${sIdx}`)}
													<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
												{/each}
											</svg>
											<div class="fp-cat-bar-meta num">
												{#each actions as act, aIdx (act.child)}
													{@const f = row.viewed.action_freqs[aIdx] ?? 0}
													{#if f >= 0.01}
														<span>{act.short_code} {Math.round(f * 100)}%</span>
													{/if}
												{/each}
											</div>
										{:else}
											<span class="fp-help">
												{actingPlayer === viewedPlayer ? '0 reach' : 'Non-acting'}
											</span>
										{/if}
									</td>
									<td class="num">{formatEvShort(row.viewed?.ev ?? null)}</td>
									<td class="num">{formatPct(row.viewed?.equity ?? null, 1)}</td>
									<td class="num">{formatEqr(row.viewed?.eqr ?? null)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</div>

		<div class="fp-cat-group">
			<div class="fp-cat-group-title">
				<span>Draws</span>
				<span class="fp-help num">
					{#if snapshot.node.street === 'river'}
						River (no draws remain)
					{:else}
						{drawRows.length} active draw buckets
					{/if}
				</span>
			</div>

			{#if snapshot.node.street === 'river'}
				<p class="fp-help">
					All five board cards are dealt on the river, so flush and straight draw buckets do not
					apply.
				</p>
			{:else if drawRows.length === 0}
				<p class="fp-help">No live draws present in either range on this board.</p>
			{:else}
				<div class="fp-table-wrap">
					<table class="fp-cat-table" aria-label="Draw category breakdown for OOP and IP">
						<thead>
							<tr>
								<th scope="col">Draw</th>
								<th scope="col">OOP %</th>
								<th scope="col">IP %</th>
								<th scope="col">Δ Share</th>
								<th scope="col">{playerLabel(viewedPlayer)} Action Mix</th>
								<th scope="col">EV ({unit})</th>
								<th scope="col">Eq</th>
								<th scope="col">EQR</th>
							</tr>
						</thead>
						<tbody>
							{#each drawRows as row (row.key)}
								{@const isSelected = activeFilter?.kind === 'draw' && activeFilter.key === row.key}
								{@const segs = buildActionSegments(row.viewed?.action_freqs)}
								<tr class={isSelected ? 'fp-cat-row-active' : ''}>
									<td>
										<button
											type="button"
											class="fp-cat-filter-btn {isSelected ? 'fp-cat-filter-btn-active' : ''}"
											aria-pressed={isSelected}
											data-category-filter={`draw:${row.key}`}
											onclick={() => handleRowClick(row)}
										>
											<span>{row.label}</span>
											<span class="fp-help num">({row.viewed?.combo_count ?? 0})</span>
										</button>
									</td>
									<td class="num">
										<div class="fp-share-cell">
											<span>{formatPct(row.oop?.range_pct ?? 0, 1)}</span>
											<svg
												class="fp-mini-share-svg"
												viewBox="0 0 100 6"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect x="0" y="0" width="100" height="6" rx="2" fill="#19212c" />
												<rect
													x="0"
													y="0"
													width={shareBarWidth(row.oop?.range_pct)}
													height="6"
													rx="2"
													fill="#10b981"
												/>
											</svg>
										</div>
									</td>
									<td class="num">
										<div class="fp-share-cell">
											<span>{formatPct(row.ip?.range_pct ?? 0, 1)}</span>
											<svg
												class="fp-mini-share-svg"
												viewBox="0 0 100 6"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect x="0" y="0" width="100" height="6" rx="2" fill="#19212c" />
												<rect
													x="0"
													y="0"
													width={shareBarWidth(row.ip?.range_pct)}
													height="6"
													rx="2"
													fill="#f59e0b"
												/>
											</svg>
										</div>
									</td>
									<td
										class="num {row.shareDelta > 0.005
											? 'fp-ev-pos'
											: row.shareDelta < -0.005
												? 'fp-ev-neg'
												: 'fp-help'}"
									>
										{formatSignedPct(row.shareDelta, 1)}
									</td>
									<td class="fp-cat-bar-cell">
										{#if segs.length > 0 && row.viewed?.action_freqs}
											<svg
												class="fp-cat-bar-svg"
												viewBox="0 0 100 10"
												preserveAspectRatio="none"
												aria-hidden="true"
											>
												<rect
													x="0"
													y="0"
													width="100"
													height="10"
													rx="2"
													fill={HEATMAP_STOPS.empty}
												/>
												{#each segs as seg, sIdx (`${row.key}-${sIdx}`)}
													<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
												{/each}
											</svg>
											<div class="fp-cat-bar-meta num">
												{#each actions as act, aIdx (act.child)}
													{@const f = row.viewed.action_freqs[aIdx] ?? 0}
													{#if f >= 0.01}
														<span>{act.short_code} {Math.round(f * 100)}%</span>
													{/if}
												{/each}
											</div>
										{:else}
											<span class="fp-help">
												{actingPlayer === viewedPlayer ? '0 reach' : 'Non-acting'}
											</span>
										{/if}
									</td>
									<td class="num">{formatEvShort(row.viewed?.ev ?? null)}</td>
									<td class="num">{formatPct(row.viewed?.equity ?? null, 1)}</td>
									<td class="num">{formatEqr(row.viewed?.eqr ?? null)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</div>
	</div>
</div>
