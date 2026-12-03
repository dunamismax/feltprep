<script lang="ts">
	import type {
		ActionView,
		BlockerImpactView,
		CardBlockerImpact,
		ComboBlockerImpact,
		Player
	} from '#lib/solver/api-types.ts';
	import {
		blockerShiftFill,
		formatSignedPct,
		organizeBlockerDeck,
		rankBlockerCombos,
		type BlockerRankMetric
	} from '#lib/solver/analytics.ts';
	import {
		actionVisual,
		cardRank,
		cardSuit,
		comboToGridLabel,
		formatPct,
		HEATMAP_STOPS,
		playerLabel,
		splitComboCards,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';

	interface Props {
		impact: BlockerImpactView | null;
		loading: boolean;
		viewedPlayer: Player;
		selectedHand: string;
		selectedComboIndex: number | null;
		onSelectTargetNode: (targetNode: number) => void;
		onSelectHandAndCombo: (handLabel: string, comboIndex: number) => void;
	}

	let {
		impact,
		loading,
		viewedPlayer,
		selectedHand,
		selectedComboIndex,
		onSelectTargetNode,
		onSelectHandAndCombo
	}: Props = $props();

	let selectedSingleCard = $state<string | null>(null);
	let rankMetricChoice = $state<string>('action:0');

	const actions = $derived<readonly ActionView[]>(impact?.target_actions ?? []);
	const actionColors = $derived(actions.map((a) => actionVisual(a, actions)));

	// Default rank metric cleanly whenever target actions change (prefer Fold if present, else Bet/Raise, else action 0)
	$effect(() => {
		if (!impact || impact.target_actions.length === 0) {
			rankMetricChoice = 'score';
			return;
		}
		if (rankMetricChoice.startsWith('action:')) {
			const idx = Number.parseInt(rankMetricChoice.slice(7), 10);
			if (!Number.isNaN(idx) && idx >= 0 && idx < impact.target_actions.length) {
				return;
			}
		} else if (rankMetricChoice === 'score') {
			return;
		}
		const foldIdx = impact.target_actions.findIndex((a) => a.label === 'fold');
		rankMetricChoice = `action:${foldIdx >= 0 ? foldIdx : 0}`;
	});

	const rankMetric = $derived.by<BlockerRankMetric>(() => {
		if (rankMetricChoice === 'score' || actions.length === 0) {
			return { kind: 'score' };
		}
		const idx = Number.parseInt(rankMetricChoice.slice(7), 10);
		if (Number.isNaN(idx) || idx < 0 || idx >= actions.length) {
			return { kind: 'action', actionIndex: 0 };
		}
		return { kind: 'action', actionIndex: idx };
	});

	const deckRows = $derived(organizeBlockerDeck(impact?.cards ?? []));

	const activeCardImpact = $derived.by<CardBlockerImpact | null>(() => {
		if (!selectedSingleCard || !impact) return null;
		const hit = impact.cards.find(
			(c) => c.live && c.card.toLowerCase() === selectedSingleCard?.toLowerCase()
		);
		return hit ?? null;
	});

	const activeComboImpact = $derived.by<ComboBlockerImpact | null>(() => {
		if (!impact || impact.combos.length === 0) return null;
		if (selectedComboIndex !== null) {
			const exact = impact.combos.find((c) => c.index === selectedComboIndex);
			if (exact) return exact;
		}
		// Fall back to highest-reach combo in selectedHand, or top-reach hero combo
		const inHand = impact.combos
			.filter((c) => comboToGridLabel(c.cards) === selectedHand && c.reach > 0)
			.sort((a, b) => b.reach - a.reach || a.index - b.index);
		if (inHand.length > 0) return inHand[0]!;
		const anyLive = impact.combos
			.filter((c) => c.reach > 0)
			.sort((a, b) => b.reach - a.reach || a.index - b.index);
		return anyLive[0] ?? impact.combos[0] ?? null;
	});

	const inspectedSource = $derived.by(() => {
		if (activeCardImpact) {
			return {
				mode: 'card' as const,
				label: activeCardImpact.card,
				blockedRange: activeCardImpact.blocked_range_pct,
				blockedValue: activeCardImpact.blocked_value_pct,
				blockedBluff: activeCardImpact.blocked_bluff_pct,
				score: activeCardImpact.blocker_score,
				freqs: activeCardImpact.action_freqs,
				deltas: activeCardImpact.action_freq_deltas
			};
		}
		if (activeComboImpact) {
			return {
				mode: 'combo' as const,
				label: activeComboImpact.cards,
				blockedRange: activeComboImpact.blocked_range_pct,
				blockedValue: activeComboImpact.blocked_value_pct,
				blockedBluff: activeComboImpact.blocked_bluff_pct,
				score: activeComboImpact.blocker_score,
				freqs: activeComboImpact.action_freqs,
				deltas: activeComboImpact.action_freq_deltas
			};
		}
		return null;
	});

	const ranking = $derived(rankBlockerCombos(impact, rankMetric, 8));

	const deckMaxAbs = $derived.by(() => {
		let max = 0.015;
		for (const row of deckRows) {
			for (const c of row.cards) {
				if (!c.live) continue;
				const v =
					rankMetric.kind === 'score'
						? c.blocker_score
						: (c.action_freq_deltas?.[rankMetric.actionIndex] ?? null);
				if (v !== null && Number.isFinite(v)) {
					max = Math.max(max, Math.abs(v));
				}
			}
		}
		return max;
	});

	function cardMetricValue(c: CardBlockerImpact): number | null {
		if (!c.live) return null;
		if (rankMetric.kind === 'score') return c.blocker_score;
		return c.action_freq_deltas?.[rankMetric.actionIndex] ?? null;
	}

	function buildSegments(freqs: readonly number[] | null | undefined) {
		if (!freqs || freqs.length === 0) return [];
		const out: Array<{ x: number; w: number; fill: string }> = [];
		let cursor = 0;
		for (let i = 0; i < freqs.length; i += 1) {
			const f = freqs[i] ?? 0;
			if (f <= 0) continue;
			const w = Math.max(0, Math.min(100 - cursor, f * 100));
			out.push({ x: cursor, w, fill: actionColors[i]?.bg ?? HEATMAP_STOPS.neutral });
			cursor += w;
		}
		return out;
	}

	const baselineSegments = $derived(buildSegments(impact?.baseline_action_freqs));
	const conditionedSegments = $derived(buildSegments(inspectedSource?.freqs));

	const rankMetricLabel = $derived.by(() => {
		if (rankMetric.kind === 'score') return 'Value − Bluff Score';
		const act = actions[rankMetric.actionIndex];
		return act ? `Δ ${act.text} (${act.short_code})` : 'Action Shift';
	});
</script>

<div class="fp-analytics-block" aria-label="Blocker impact inspector">
	<div class="fp-analytics-head">
		<div>
			<p class="fp-kicker">Blocker Impact Inspector · Exact Card Removal</p>
			<h3 class="fp-h3 mb-0">
				How {playerLabel(viewedPlayer)}’s Cards Shift
				{playerLabel(viewedPlayer === 0 ? 1 : 0)}’s Frequencies
			</h3>
		</div>

		{#if impact && impact.target_options.length > 1}
			<div class="fp-matrix-tabs" role="group" aria-label="Opponent response decision node">
				{#each impact.target_options as opt (opt.node)}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-xs"
						aria-pressed={impact.target_node === opt.node}
						onclick={() => onSelectTargetNode(opt.node)}
					>
						{opt.label}
					</button>
				{/each}
			</div>
		{:else if impact && impact.target_options.length === 1}
			<span class="fp-badge-subtle">{impact.target_options[0]!.label}</span>
		{/if}
	</div>

	{#if loading && !impact}
		<p class="fp-help">Computing exact card-removal blocker impacts…</p>
	{:else if !impact}
		<p class="fp-help">Blocker impact data is unavailable for this node.</p>
	{:else}
		<div class="fp-blocker-layout">
			<!-- Left column: Active Combo / Single Card Shift + 52-Card Deck Picker -->
			<div class="fp-analytics-card">
				<div class="flex flex-wrap items-center justify-between gap-2 mb-3">
					<div class="flex flex-wrap items-center gap-2">
						<span class="fp-kicker mb-0">Inspecting</span>
						{#if inspectedSource}
							{#if inspectedSource.mode === 'card'}
								{@const cs = cardSuit(inspectedSource.label)}
								<span class="fp-suit-chip {suitCssClass(cs)}">
									{cardRank(inspectedSource.label)}{suitSymbol(cs)}
								</span>
								<span class="fp-help">Single deck card</span>
							{:else}
								{@const [c1, c2] = splitComboCards(inspectedSource.label)}
								<span class="fp-combo-cards">
									<span class="fp-suit-chip {suitCssClass(cardSuit(c1))}">
										{cardRank(c1)}{suitSymbol(cardSuit(c1))}
									</span>
									<span class="fp-suit-chip {suitCssClass(cardSuit(c2))}">
										{cardRank(c2)}{suitSymbol(cardSuit(c2))}
									</span>
								</span>
								<span class="fp-help">
									Selected {selectedComboIndex !== null ? 'suit combo' : `${selectedHand} combo`}
								</span>
							{/if}
						{/if}
					</div>
					{#if selectedSingleCard}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							onclick={() => {
								selectedSingleCard = null;
							}}
						>
							Back to Selected Combo
						</button>
					{/if}
				</div>

				{#if inspectedSource}
					<div class="fp-stat-strip-compact mb-3">
						<div class="fp-stat-compact">
							<span class="fp-stat-label">Range Removed</span>
							<span class="fp-stat-value num">{formatPct(inspectedSource.blockedRange, 1)}</span>
						</div>
						<div class="fp-stat-compact">
							<span class="fp-stat-label">Value (Top 25%)</span>
							<span class="fp-stat-value num">{formatPct(inspectedSource.blockedValue, 1)}</span>
						</div>
						<div class="fp-stat-compact">
							<span class="fp-stat-label">Bluffs (Bot 25%)</span>
							<span class="fp-stat-value num">{formatPct(inspectedSource.blockedBluff, 1)}</span>
						</div>
						<div class="fp-stat-compact">
							<span class="fp-stat-label">Net Value−Bluff</span>
							<span
								class="fp-stat-value num {inspectedSource.score > 0.005
									? 'fp-ev-pos'
									: inspectedSource.score < -0.005
										? 'fp-ev-neg'
										: ''}"
							>
								{formatSignedPct(inspectedSource.score, 1)}
							</span>
						</div>
					</div>

					{#if impact.baseline_action_freqs && actions.length > 0}
						<div class="fp-blocker-bars mb-3">
							<div class="fp-blocker-bar-row">
								<span class="fp-help">Baseline {playerLabel(impact.opponent)}</span>
								<svg
									class="fp-cat-bar-svg"
									viewBox="0 0 100 10"
									preserveAspectRatio="none"
									aria-hidden="true"
								>
									<rect x="0" y="0" width="100" height="10" rx="2" fill={HEATMAP_STOPS.empty} />
									{#each baselineSegments as seg, sIdx (`base-${sIdx}`)}
										<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
									{/each}
								</svg>
							</div>
							<div class="fp-blocker-bar-row">
								<span class="fp-help">Holding {inspectedSource.label}</span>
								{#if conditionedSegments.length > 0}
									<svg
										class="fp-cat-bar-svg"
										viewBox="0 0 100 10"
										preserveAspectRatio="none"
										aria-hidden="true"
									>
										<rect x="0" y="0" width="100" height="10" rx="2" fill={HEATMAP_STOPS.empty} />
										{#each conditionedSegments as seg, sIdx (`cond-${sIdx}`)}
											<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
										{/each}
									</svg>
								{:else}
									<span class="fp-help">Zero compatible opponent combos</span>
								{/if}
							</div>
						</div>

						<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
						<div
							class="fp-table-wrap mb-4"
							role="region"
							tabindex="0"
							aria-label="Opponent action frequency shift table"
						>
							<table
								class="fp-action-shift-table"
								aria-label="Opponent action frequency shift when holding selected card or combo"
							>
								<thead>
									<tr>
										<th scope="col">{playerLabel(impact.opponent)} Action</th>
										<th scope="col">Baseline</th>
										<th scope="col">With {inspectedSource.label}</th>
										<th scope="col">Shift (Δ)</th>
									</tr>
								</thead>
								<tbody>
									{#each actions as act, aIdx (act.child)}
										{@const baseFreq = impact.baseline_action_freqs[aIdx] ?? 0}
										{@const condFreq = inspectedSource.freqs?.[aIdx] ?? null}
										{@const delta = inspectedSource.deltas?.[aIdx] ?? null}
										<tr>
											<td>
												<span class="fp-action-kv">
													<svg width="8" height="8" viewBox="0 0 8 8" aria-hidden="true">
														<rect
															x="0"
															y="0"
															width="8"
															height="8"
															rx="1.5"
															fill={actionColors[aIdx]?.bg ?? HEATMAP_STOPS.neutral}
														/>
													</svg>
													<span>{act.text}</span>
												</span>
											</td>
											<td class="num">{formatPct(baseFreq, 1)}</td>
											<td class="num">{formatPct(condFreq, 1)}</td>
											<td
												class="num {delta !== null && delta > 0.002
													? 'fp-ev-pos'
													: delta !== null && delta < -0.002
														? 'fp-ev-neg'
														: 'fp-help'}"
											>
												{formatSignedPct(delta, 1)}
											</td>
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					{:else}
						<p class="fp-help mb-3">
							No opponent decision node is directly reachable from this terminal/chance node —
							showing exact range, value-quartile, and bluff-quartile removal.
						</p>
					{/if}
				{/if}

				<!-- 52-Card Single-Card Deck Blocker Matrix -->
				<div class="flex flex-wrap items-center justify-between gap-2 mb-2">
					<p class="fp-kicker mb-0">Single-Card Deck Blocker Matrix (click any live card)</p>
					<span class="fp-help">Shaded by {rankMetricLabel}</span>
				</div>
				<div
					class="fp-blocker-deck"
					role="group"
					aria-label="52 card single-card blocker impact matrix"
				>
					{#each deckRows as suitRow (suitRow.suit)}
						<div class="fp-blocker-deck-row">
							{#each suitRow.cards as cardCell (cardCell.card)}
								{@const val = cardMetricValue(cardCell)}
								{@const isPicked =
									selectedSingleCard?.toLowerCase() === cardCell.card.toLowerCase()}
								{@const cs = cardSuit(cardCell.card)}
								<button
									type="button"
									class="fp-blocker-card-btn {cardCell.live ? '' : 'fp-blocker-card-dead'} {isPicked
										? 'fp-blocker-card-selected'
										: ''}"
									disabled={!cardCell.live}
									aria-pressed={isPicked}
									data-blocker-card={cardCell.card}
									title={cardCell.live
										? `${cardCell.card} · removes ${formatPct(cardCell.blocked_range_pct, 1)} range · ${rankMetricLabel} ${formatSignedPct(val, 1)}`
										: `${cardCell.card} (on board)`}
									onclick={() => {
										selectedSingleCard = isPicked ? null : cardCell.card;
									}}
								>
									<svg
										class="fp-mcell-bg"
										viewBox="0 0 100 100"
										preserveAspectRatio="none"
										aria-hidden="true"
									>
										<rect
											x="0"
											y="0"
											width="100"
											height="100"
											fill={cardCell.live ? blockerShiftFill(val, deckMaxAbs) : HEATMAP_STOPS.empty}
										/>
									</svg>
									<span class="fp-blocker-card-label">
										{cardRank(cardCell.card)}{suitSymbol(cs)}
									</span>
									{#if cardCell.live && val !== null}
										<span class="fp-blocker-card-delta num">
											{val > 0.0005 ? '+' : ''}{(val * 100).toFixed(1)}
										</span>
									{/if}
								</button>
							{/each}
						</div>
					{/each}
				</div>
			</div>

			<!-- Right column: Ranked Top Blockers & Top Unblockers -->
			<div class="fp-analytics-card">
				<div class="flex flex-wrap items-center justify-between gap-2 mb-3">
					<div>
						<p class="fp-kicker mb-0">Hero Range Ranking ({ranking.totalRanked} live combos)</p>
						<h4 class="fp-h3 mb-0">Top Blockers &amp; Unblockers</h4>
					</div>
				</div>

				<div class="fp-pill-row mb-3" role="group" aria-label="Rank hero blockers by metric">
					{#each actions as act, aIdx (act.child)}
						<button
							type="button"
							class="fp-tab-pill fp-tab-pill-xs"
							aria-pressed={rankMetricChoice === `action:${aIdx}`}
							onclick={() => {
								rankMetricChoice = `action:${aIdx}`;
							}}
						>
							Δ {act.short_code} ({act.text})
						</button>
					{/each}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-xs"
						aria-pressed={rankMetricChoice === 'score'}
						onclick={() => {
							rankMetricChoice = 'score';
						}}
					>
						Value − Bluff Score
					</button>
				</div>

				<div class="fp-blocker-rank-cols">
					<div>
						<p class="fp-kicker mb-2">Top Blockers (+{rankMetricLabel})</p>
						<div class="fp-blocker-rank-list" role="group" aria-label="Top blocker combos">
							{#each ranking.topBlockers as item (item.combo.index)}
								{@const [c1, c2] = splitComboCards(item.combo.cards)}
								{@const isPicked =
									!selectedSingleCard && activeComboImpact?.index === item.combo.index}
								<button
									type="button"
									class="fp-blocker-rank-row {isPicked ? 'fp-blocker-rank-row-active' : ''}"
									onclick={() => {
										selectedSingleCard = null;
										onSelectHandAndCombo(item.handLabel, item.combo.index);
									}}
								>
									<span class="fp-combo-cards">
										<span class="fp-suit-chip {suitCssClass(cardSuit(c1))}">
											{cardRank(c1)}{suitSymbol(cardSuit(c1))}
										</span>
										<span class="fp-suit-chip {suitCssClass(cardSuit(c2))}">
											{cardRank(c2)}{suitSymbol(cardSuit(c2))}
										</span>
									</span>
									<span class="fp-help num">
										Rem {formatPct(item.combo.blocked_range_pct, 1)}
									</span>
									<strong class="num fp-ev-pos ml-auto">
										{formatSignedPct(item.metricValue, 1)}
									</strong>
								</button>
							{/each}
						</div>
					</div>

					<div>
						<p class="fp-kicker mb-2">Top Unblockers (−{rankMetricLabel})</p>
						<div class="fp-blocker-rank-list" role="group" aria-label="Top unblocker combos">
							{#each ranking.topUnblockers as item (item.combo.index)}
								{@const [c1, c2] = splitComboCards(item.combo.cards)}
								{@const isPicked =
									!selectedSingleCard && activeComboImpact?.index === item.combo.index}
								<button
									type="button"
									class="fp-blocker-rank-row {isPicked ? 'fp-blocker-rank-row-active' : ''}"
									onclick={() => {
										selectedSingleCard = null;
										onSelectHandAndCombo(item.handLabel, item.combo.index);
									}}
								>
									<span class="fp-combo-cards">
										<span class="fp-suit-chip {suitCssClass(cardSuit(c1))}">
											{cardRank(c1)}{suitSymbol(cardSuit(c1))}
										</span>
										<span class="fp-suit-chip {suitCssClass(cardSuit(c2))}">
											{cardRank(c2)}{suitSymbol(cardSuit(c2))}
										</span>
									</span>
									<span class="fp-help num">
										Rem {formatPct(item.combo.blocked_range_pct, 1)}
									</span>
									<strong class="num fp-ev-neg ml-auto">
										{formatSignedPct(item.metricValue, 1)}
									</strong>
								</button>
							{/each}
						</div>
					</div>
				</div>
			</div>
		</div>
	{/if}
</div>
