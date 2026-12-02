<script lang="ts">
	import type {
		ActionView,
		ComboAnalysisEntry,
		NodeAnalysisView,
		NodeSnapshot,
		PayoffUnit
	} from '#lib/solver/api-types.ts';
	import {
		actionVisual,
		cardRank,
		cardSuit,
		comboToGridLabel,
		drawTagList,
		formatEqr,
		formatEvShort,
		formatNumber,
		formatPct,
		formatUnitSuffix,
		HEATMAP_STOPS,
		madeCategoryLabel,
		splitComboCards,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';

	interface Props {
		snapshot: NodeSnapshot;
		analysis: NodeAnalysisView | null;
		selectedHand: string;
		selectedComboIndex: number | null;
		payoffUnit: PayoffUnit;
		onSelectCombo: (comboIndex: number | null) => void;
	}

	let { snapshot, analysis, selectedHand, selectedComboIndex, payoffUnit, onSelectCombo }: Props =
		$props();

	const actions = $derived<readonly ActionView[]>(snapshot.node.actions ?? []);
	const actionColors = $derived(actions.map((a) => actionVisual(a, actions)));
	const unit = $derived(formatUnitSuffix(payoffUnit));

	const analysisByIndex = $derived.by(() => {
		const map: Record<number, ComboAnalysisEntry> = {};
		if (analysis) {
			for (const entry of analysis.combos) {
				map[entry.index] = entry;
			}
		}
		return map;
	});

	interface ComboRow {
		index: number;
		cards: string;
		c1: string;
		c2: string;
		reach: number;
		freqs: number[] | null;
		segments: Array<{ x: number; w: number; fill: string }>;
		anal: ComboAnalysisEntry | null;
		bestActionEv: number | null;
	}

	const handCombos = $derived.by<ComboRow[]>(() => {
		const numCombos = snapshot.combos.length;
		const strat = snapshot.strategy;
		const rows: ComboRow[] = [];

		for (let i = 0; i < numCombos; i += 1) {
			const entry = snapshot.combos[i]!;
			if (comboToGridLabel(entry.cards) !== selectedHand) continue;

			let freqs: number[] | null = null;
			const segments: Array<{ x: number; w: number; fill: string }> = [];
			if (strat && actions.length > 0) {
				freqs = actions.map((_, aIdx) => strat[aIdx * numCombos + i] ?? 0);
				let cursor = 0;
				for (let aIdx = 0; aIdx < freqs.length; aIdx += 1) {
					const f = freqs[aIdx] ?? 0;
					if (f <= 0) continue;
					const w = Math.max(0, Math.min(100 - cursor, f * 100));
					segments.push({
						x: cursor,
						w,
						fill: actionColors[aIdx]?.bg ?? HEATMAP_STOPS.neutral
					});
					cursor += w;
				}
			}

			const anal = analysisByIndex[entry.index] ?? null;
			let bestActionEv: number | null = null;
			if (anal?.action_evs) {
				for (const aEv of anal.action_evs) {
					if (aEv !== null && Number.isFinite(aEv)) {
						bestActionEv = bestActionEv === null ? aEv : Math.max(bestActionEv, aEv);
					}
				}
			}

			const [c1, c2] = splitComboCards(entry.cards);
			rows.push({
				index: entry.index,
				cards: entry.cards,
				c1,
				c2,
				reach: entry.weight,
				freqs,
				segments,
				anal,
				bestActionEv
			});
		}

		rows.sort((a, b) => b.reach - a.reach || a.index - b.index);
		return rows;
	});
</script>

<section class="fp-panel" aria-label="Individual suit combo inspector">
	<div class="flex flex-wrap items-center justify-between gap-2 mb-3">
		<div>
			<p class="fp-kicker">Combo Inspector · ↑ / ↓</p>
			<h2 class="fp-h2 mb-0">
				<span class="fp-mono">{selectedHand}</span>
				<span class="fp-help font-normal num ml-1">({handCombos.length} live)</span>
			</h2>
		</div>
		{#if selectedComboIndex !== null}
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm"
				onclick={() => onSelectCombo(null)}
			>
				Clear combo filter
			</button>
		{/if}
	</div>

	{#if handCombos.length === 0}
		<p class="fp-help">
			No live suit combos for <strong class="fp-mono">{selectedHand}</strong> on this board (all combos
			are blocked or outside the active range).
		</p>
	{:else}
		<div class="fp-combo-list" role="group" aria-label={`Live suit combos for ${selectedHand}`}>
			{#each handCombos as row (row.index)}
				{@const s1 = cardSuit(row.c1)}
				{@const s2 = cardSuit(row.c2)}
				{@const isSelected = selectedComboIndex === row.index}
				{@const draws = row.anal ? drawTagList(row.anal.category.draws) : []}
				<button
					type="button"
					aria-pressed={isSelected}
					class="fp-combo-row {isSelected ? 'fp-combo-row-selected' : ''}"
					onclick={() => onSelectCombo(isSelected ? null : row.index)}
				>
					<div class="fp-combo-head">
						<span class="fp-combo-cards">
							<span class="fp-suit-chip {suitCssClass(s1)}">
								{cardRank(row.c1)}{suitSymbol(s1)}
							</span>
							<span class="fp-suit-chip {suitCssClass(s2)}">
								{cardRank(row.c2)}{suitSymbol(s2)}
							</span>
							{#if row.anal}
								<span class="fp-tag">{madeCategoryLabel(row.anal.category.made)}</span>
								{#each draws as dTag (dTag)}
									<span class="fp-tag">{dTag}</span>
								{/each}
							{/if}
						</span>
						<span class="fp-help num">Reach {formatPct(row.reach, 0)}</span>
					</div>

					{#if row.segments.length > 0}
						<svg
							class="fp-combo-bar-svg"
							viewBox="0 0 100 8"
							preserveAspectRatio="none"
							aria-hidden="true"
						>
							<rect x="0" y="0" width="100" height="8" fill={HEATMAP_STOPS.empty} />
							{#each row.segments as seg, sIdx (`${row.index}-${sIdx}`)}
								<rect x={seg.x} y="0" width={seg.w} height="8" fill={seg.fill} />
							{/each}
						</svg>
					{/if}

					{#if actions.length > 0 && (row.freqs || row.anal?.action_evs)}
						<div class="fp-action-breakdown num">
							{#each actions as act, aIdx (act.child)}
								{@const freq = row.freqs ? (row.freqs[aIdx] ?? 0) : null}
								{@const aEv = row.anal?.action_evs ? (row.anal.action_evs[aIdx] ?? null) : null}
								{@const diff =
									aEv !== null && row.bestActionEv !== null ? aEv - row.bestActionEv : null}
								<span class="fp-action-kv">
									<svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true">
										<rect
											x="0"
											y="0"
											width="8"
											height="8"
											rx="1.5"
											fill={actionColors[aIdx]?.bg ?? '#334e6e'}
										/>
									</svg>
									<span>{act.short_code}</span>
									{#if freq !== null}
										<strong>{formatPct(freq)}</strong>
									{/if}
									{#if aEv !== null}
										<span>
											({formatEvShort(aEv)}{diff !== null && diff < -0.004
												? ` Δ${formatNumber(diff, 2)}`
												: ''})
										</span>
									{/if}
								</span>
							{/each}
						</div>
					{/if}

					<div class="fp-combo-metrics num">
						<span>
							EV: <strong>{formatEvShort(row.anal?.ev ?? null)}</strong>
							{row.anal?.ev !== null && row.anal?.ev !== undefined ? unit : ''}
						</span>
						<span>Eq: <strong>{formatPct(row.anal?.equity ?? null)}</strong></span>
						<span>EQR: <strong>{formatEqr(row.anal?.eqr ?? null)}</strong></span>
						{#if row.anal}
							<span title="Net value-vs-bluff blocker score">
								Blockers: {formatPct(row.anal.blocker.blocked_range_pct, 1)}
							</span>
						{/if}
					</div>
				</button>
			{/each}
		</div>
	{/if}
</section>
