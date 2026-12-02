<script lang="ts">
	import type { ActionView, PayoffUnit } from '#lib/solver/api-types.ts';
	import type { ComboDeltaRow } from '#lib/solver/compare.ts';
	import {
		actionVisual,
		cardRank,
		cardSuit,
		formatEvShort,
		formatPct,
		formatSigned,
		formatUnitSuffix,
		HEATMAP_STOPS,
		splitComboCards,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';

	interface Props {
		selectedHand: string;
		rows: readonly ComboDeltaRow[];
		actionsA: readonly ActionView[];
		actionsB: readonly ActionView[];
		labelA: string;
		labelB: string;
		unitA: PayoffUnit;
		unitB: PayoffUnit;
	}

	let { selectedHand, rows, actionsA, actionsB, labelA, labelB, unitA, unitB }: Props = $props();

	const colorsA = $derived(actionsA.map((a) => actionVisual(a, actionsA)));
	const colorsB = $derived(actionsB.map((a) => actionVisual(a, actionsB)));
	const evComparable = $derived(unitA === unitB);
	const unitALbl = $derived(formatUnitSuffix(unitA));
	const unitBLbl = $derived(formatUnitSuffix(unitB));

	function barSegments(
		freqs: readonly number[] | null,
		colors: readonly { bg: string }[]
	): Array<{ x: number; w: number; fill: string }> {
		if (!freqs || freqs.length === 0) return [];
		const segs: Array<{ x: number; w: number; fill: string }> = [];
		let cursor = 0;
		for (let i = 0; i < freqs.length; i += 1) {
			const f = freqs[i] ?? 0;
			if (f <= 0) continue;
			const w = Math.max(0, Math.min(100 - cursor, f * 100));
			segs.push({ x: cursor, w, fill: colors[i]?.bg ?? HEATMAP_STOPS.neutral });
			cursor += w;
		}
		return segs;
	}

	function fmtSignedPts(val: number | null): string {
		if (val === null || !Number.isFinite(val)) return '—';
		const pts = val * 100;
		return `${pts > 0 ? '+' : ''}${pts.toFixed(1)}%`;
	}
</script>

<section class="fp-panel" aria-label={`Per-combo comparison for ${selectedHand}`}>
	<div class="flex flex-wrap items-center justify-between gap-2 mb-3">
		<div>
			<p class="fp-kicker">Per-Combo Shift (B − A)</p>
			<h2 class="fp-h2 mb-0">
				<span class="fp-mono">{selectedHand}</span>
				<span class="fp-help font-normal num ml-1">
					({rows.length} suit {rows.length === 1 ? 'combo' : 'combos'})
				</span>
			</h2>
		</div>
		<span class="fp-help text-xs">Sorted by largest strategy shift</span>
	</div>

	{#if rows.length === 0}
		<p class="fp-help m-0">
			No live combos of <strong class="fp-mono">{selectedHand}</strong> exist in either solution at this
			node.
		</p>
	{:else}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div
			class="fp-combo-list"
			role="region"
			tabindex="0"
			aria-label={`Per-combo comparison list for ${selectedHand}`}
		>
			{#each rows as row (row.cards)}
				{@const [c1, c2] = splitComboCards(row.cards)}
				{@const s1 = cardSuit(c1)}
				{@const s2 = cardSuit(c2)}
				{@const segsA = barSegments(row.freqsA, colorsA)}
				{@const segsB = barSegments(row.freqsB, colorsB)}
				<div class="fp-compare-combo-row" data-compare-combo={row.cards}>
					<div class="fp-combo-head">
						<div class="fp-combo-cards">
							<span class="fp-suit-chip {suitCssClass(s1)}">
								{cardRank(c1)}{suitSymbol(s1)}
							</span>
							<span class="fp-suit-chip {suitCssClass(s2)}">
								{cardRank(c2)}{suitSymbol(s2)}
							</span>
							{#if row.presence === 'only_a'}
								<span class="fp-badge-subtle">A only</span>
							{:else if row.presence === 'only_b'}
								<span class="fp-badge-subtle">B only</span>
							{/if}
						</div>

						<div class="fp-combo-metrics num">
							{#if evComparable}
								<span>
									EV {formatEvShort(row.evA)} → {formatEvShort(row.evB)}
									{unitALbl}
									{#if row.evDelta !== null}
										<strong
											class={row.evDelta > 0.005
												? 'fp-ev-pos'
												: row.evDelta < -0.005
													? 'fp-ev-neg'
													: ''}
										>
											({formatSigned(row.evDelta, 2)}{row.evDeltaPctPot !== null
												? ` · ${formatSigned(row.evDeltaPctPot, 1)}% pot`
												: ''})
										</strong>
									{/if}
								</span>
							{:else}
								<span>
									A {formatEvShort(row.evA)}
									{unitALbl} · B {formatEvShort(row.evB)}
									{unitBLbl}
								</span>
							{/if}
							{#if row.equityDelta !== null}
								<span>
									Eq {formatPct(row.equityA)} → {formatPct(row.equityB)} ({fmtSignedPts(
										row.equityDelta
									)})
								</span>
							{/if}
						</div>
					</div>

					<div class="fp-lock-compare-bars">
						<div class="fp-lock-bar-row">
							<span class="fp-help text-xs truncate" title={labelA}>A</span>
							<svg
								class="fp-combo-bar-svg"
								viewBox="0 0 100 8"
								preserveAspectRatio="none"
								aria-hidden="true"
							>
								<rect x="0" y="0" width="100" height="8" fill={HEATMAP_STOPS.empty} />
								{#each segsA as seg, idx (`a-${row.cards}-${idx}`)}
									<rect x={seg.x} y="0" width={seg.w} height="8" fill={seg.fill} />
								{/each}
							</svg>
						</div>
						<div class="fp-lock-bar-row">
							<span class="fp-help text-xs truncate" title={labelB}>B</span>
							<svg
								class="fp-combo-bar-svg"
								viewBox="0 0 100 8"
								preserveAspectRatio="none"
								aria-hidden="true"
							>
								<rect x="0" y="0" width="100" height="8" fill={HEATMAP_STOPS.empty} />
								{#each segsB as seg, idx (`b-${row.cards}-${idx}`)}
									<rect x={seg.x} y="0" width={seg.w} height="8" fill={seg.fill} />
								{/each}
							</svg>
						</div>
					</div>

					{#if row.alignedDeltas.length > 0}
						<div class="fp-action-breakdown num">
							{#each row.alignedDeltas as item (item.key)}
								{#if (item.freqA ?? 0) >= 0.005 || (item.freqB ?? 0) >= 0.005}
									<span class="fp-action-kv">
										<svg width="9" height="9" viewBox="0 0 10 10" aria-hidden="true">
											<rect x="0" y="0" width="10" height="10" rx="2" fill={item.visual.bg} />
										</svg>
										<span>
											{item.shortCode}: {formatPct(item.freqA, 0)} → {formatPct(item.freqB, 0)}
											{#if item.delta !== null}
												<strong
													class={item.delta > 0.01
														? 'fp-ev-pos'
														: item.delta < -0.01
															? 'fp-ev-neg'
															: ''}
												>
													({fmtSignedPts(item.delta)})
												</strong>
											{/if}
										</span>
									</span>
								{/if}
							{/each}
						</div>
					{/if}
				</div>
			{/each}
		</div>
	{/if}
</section>
