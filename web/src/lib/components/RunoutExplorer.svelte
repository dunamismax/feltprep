<script lang="ts">
	import { RANKS, type SuitCode } from '#lib/art/manifest.ts';
	import type { PayoffUnit, RunoutCardCell, RunoutMatrix } from '#lib/solver/api-types.ts';
	import {
		cardRank,
		cardSuit,
		formatEvShort,
		formatUnitSuffix,
		HEATMAP_STOPS,
		runoutShiftFill,
		suitSymbol
	} from '#lib/solver/grid.ts';

	interface Props {
		runouts: RunoutMatrix | null;
		loading: boolean;
		contextLabel: string;
		activeRunoutCard: string | null;
		selectedComboLabel: string | null;
		filterByCombo: boolean;
		payoffUnit: PayoffUnit;
		onToggleComboFilter: (enabled: boolean) => void;
		onSelectRunoutNode: (childNodeId: number) => void;
	}

	let {
		runouts,
		loading,
		contextLabel,
		activeRunoutCard,
		selectedComboLabel,
		filterByCombo,
		payoffUnit,
		onToggleComboFilter,
		onSelectRunoutNode
	}: Props = $props();

	const SUIT_ROWS: readonly SuitCode[] = ['s', 'h', 'd', 'c'];
	let hoveredCard = $state<string | null>(null);

	const cardMap = $derived.by(() => {
		const map: Record<string, RunoutCardCell> = {};
		if (runouts) {
			for (const c of runouts.cards) {
				map[c.card] = c;
			}
		}
		return map;
	});

	const maxAbsDelta = $derived.by(() => {
		let m = 0.01;
		if (runouts) {
			for (const c of runouts.cards) {
				if (c.live && c.ev_delta !== null && Number.isFinite(c.ev_delta)) {
					m = Math.max(m, Math.abs(c.ev_delta));
				}
			}
		}
		return m;
	});

	interface GridCardRow {
		code: string;
		rank: string;
		suit: SuitCode;
		cell: RunoutCardCell | null;
		fill: string;
	}

	const orderedCells = $derived.by<GridCardRow[]>(() => {
		const out: GridCardRow[] = [];
		for (const suit of SUIT_ROWS) {
			for (const rank of RANKS) {
				const code = `${rank}${suit}`;
				const cell = cardMap[code] ?? null;
				const fill =
					cell && cell.live ? runoutShiftFill(cell.ev_delta, maxAbsDelta) : HEATMAP_STOPS.empty;
				out.push({ code, rank, suit, cell, fill });
			}
		}
		return out;
	});

	const inspectedCell = $derived(
		hoveredCard
			? (cardMap[hoveredCard] ?? null)
			: activeRunoutCard
				? (cardMap[activeRunoutCard] ?? null)
				: null
	);

	const unit = $derived(formatUnitSuffix(payoffUnit));
</script>

<section class="fp-panel" aria-label="52-card runout explorer">
	<div class="flex flex-wrap items-center justify-between gap-2 mb-2">
		<div>
			<p class="fp-kicker">52-Card Runout Explorer · ← / →</p>
			<h2 class="fp-h2 mb-0">{contextLabel}</h2>
		</div>

		{#if selectedComboLabel}
			<div class="fp-matrix-tabs" role="group" aria-label="Runout scope">
				<button
					type="button"
					class="fp-tab-pill"
					aria-pressed={!filterByCombo}
					onclick={() => onToggleComboFilter(false)}
				>
					Full Range
				</button>
				<button
					type="button"
					class="fp-tab-pill"
					aria-pressed={filterByCombo}
					onclick={() => onToggleComboFilter(true)}
				>
					{selectedComboLabel}
				</button>
			</div>
		{/if}
	</div>

	{#if loading && !runouts}
		<p class="fp-help">Loading 52-card runout EV shifts…</p>
	{:else if !runouts}
		<p class="fp-help">
			River is complete (all 5 board cards dealt). Select a Flop or Turn spot to inspect next-street
			runout shifts.
		</p>
	{:else}
		<div class="fp-hover-strip mb-2" aria-live="polite" aria-label="Selected runout summary">
			<span class="fp-help num">
				Mean runout EV: <strong>{formatEvShort(runouts.mean_ev)} {unit}</strong>
			</span>
			{#if inspectedCell}
				<span class="num">
					<strong>{cardRank(inspectedCell.card)}{suitSymbol(cardSuit(inspectedCell.card))}</strong>
					{#if inspectedCell.live}
						· EV {formatEvShort(inspectedCell.ev)} · Δ {formatEvShort(inspectedCell.ev_delta)}
						{unit}
					{:else}
						· Dead card
					{/if}
				</span>
			{:else}
				<span class="fp-help">Click any live card to step directly into that runout.</span>
			{/if}
		</div>

		<div class="fp-runout-grid" role="group" aria-label="52-card runout EV shift matrix">
			{#each orderedCells as item (item.code)}
				{@const live = Boolean(item.cell?.live && item.cell.child !== null)}
				{@const isActive = activeRunoutCard === item.code}
				<button
					type="button"
					class="fp-rcell {isActive ? 'fp-rcell-active' : ''}"
					disabled={!live}
					aria-pressed={isActive}
					data-card={item.code}
					title={`Runout ${item.code}${live ? ` · EV delta ${formatEvShort(item.cell?.ev_delta ?? null)}` : ' · dead card'}`}
					onmouseenter={() => {
						hoveredCard = item.code;
					}}
					onmouseleave={() => {
						hoveredCard = null;
					}}
					onclick={() => {
						if (item.cell?.child !== null && item.cell?.child !== undefined) {
							onSelectRunoutNode(item.cell.child);
						}
					}}
				>
					<svg
						class="fp-mcell-bg"
						viewBox="0 0 40 40"
						preserveAspectRatio="none"
						aria-hidden="true"
					>
						<rect x="0" y="0" width="40" height="40" fill={item.fill} />
					</svg>
					<span class="fp-rcell-card">
						{item.rank}{suitSymbol(item.suit)}
					</span>
					{#if live && item.cell?.ev_delta !== null && item.cell?.ev_delta !== undefined}
						<span class="fp-rcell-delta num">{formatEvShort(item.cell.ev_delta)}</span>
					{/if}
				</button>
			{/each}
		</div>
	{/if}
</section>
