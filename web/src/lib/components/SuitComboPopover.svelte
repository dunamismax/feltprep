<script lang="ts">
	import { onMount } from 'svelte';
	import {
		cardRank as cardCodeRank,
		cardSuit as cardCodeSuit,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';
	import { cellLabel, getCellComboDetails, type CellComboDetail } from '#lib/solver/range.ts';

	interface Props {
		row: number;
		col: number;
		weights: Float32Array;
		boardCards: readonly string[];
		brushWeight: number;
		playerLabel: string;
		onSetCombo: (comboIndex: number, weight: number) => void;
		onSetCombosBatch: (updates: ReadonlyArray<{ index: number; weight: number }>) => void;
		onClose: () => void;
	}

	let {
		row,
		col,
		weights,
		boardCards,
		brushWeight,
		playerLabel,
		onSetCombo,
		onSetCombosBatch,
		onClose
	}: Props = $props();

	let closeBtnEl = $state<HTMLButtonElement | null>(null);

	const label = $derived(cellLabel(row, col));
	const combos = $derived<CellComboDetail[]>(getCellComboDetails(weights, row, col, boardCards));

	const liveCount = $derived(combos.filter((c) => !c.blocked).length);
	const blockedCount = $derived(combos.length - liveCount);
	const weightedLive = $derived(combos.reduce((acc, c) => acc + (c.blocked ? 0 : c.weight), 0));
	const brushPct = $derived(Math.round(brushWeight * 100));

	const suitQuickButtons = [
		{ code: 's', symbol: '♠', name: 'Spades', cls: 'fp-suit-s' },
		{ code: 'h', symbol: '♥', name: 'Hearts', cls: 'fp-suit-h' },
		{ code: 'd', symbol: '♦', name: 'Diamonds', cls: 'fp-suit-d' },
		{ code: 'c', symbol: '♣', name: 'Clubs', cls: 'fp-suit-c' }
	] as const;

	function setAll(weight: number): void {
		onSetCombosBatch(combos.map((c) => ({ index: c.index, weight })));
	}

	function applySuitFilter(suitCode: string): void {
		const matching = combos.filter(
			(c) =>
				!c.blocked && (cardCodeSuit(c.cardA) === suitCode || cardCodeSuit(c.cardB) === suitCode)
		);
		if (matching.length === 0) return;
		const target = brushWeight > 0 ? brushWeight : 1.0;
		const allAtTarget = matching.every((c) => Math.abs(c.weight - target) < 0.005);
		const nextW = allAtTarget ? 0 : target;
		onSetCombosBatch(matching.map((c) => ({ index: c.index, weight: nextW })));
	}

	function toggleSingleCombo(combo: CellComboDetail): void {
		const target = brushWeight > 0 ? brushWeight : 1.0;
		const nextW = Math.abs(combo.weight - target) < 0.005 ? 0 : target;
		onSetCombo(combo.index, nextW);
	}

	function handleKeydown(e: KeyboardEvent): void {
		if (e.key === 'Escape') {
			e.preventDefault();
			onClose();
		}
	}

	onMount(() => {
		closeBtnEl?.focus();
	});
</script>

<svelte:window onkeydown={handleKeydown} />

<div
	class="fp-modal-backdrop"
	role="presentation"
	onclick={(e) => {
		if (e.target === e.currentTarget) onClose();
	}}
>
	<div
		class="fp-modal fp-modal-wide"
		role="dialog"
		aria-modal="true"
		aria-label={`Suit-level combo weights for ${label} (${playerLabel})`}
		data-testid="suit-combo-popover"
	>
		<div class="fp-modal-head">
			<div>
				<p class="fp-kicker mb-0">{playerLabel} · Suit-Level Combo Weights</p>
				<h3 class="fp-h2 mb-0">
					{label}
					<span class="fp-help num ml-2">
						<strong>{weightedLive.toFixed(2)}</strong> / {liveCount} live{blockedCount > 0
							? ` · ${blockedCount} blocked`
							: ''}
					</span>
				</h3>
			</div>
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm"
				bind:this={closeBtnEl}
				onclick={onClose}
			>
				Done
			</button>
		</div>

		<div class="fp-section-stack gap-3">
			<div class="fp-popover-actions">
				<div class="fp-btn-row" role="group" aria-label={`Quick actions for ${label}`}>
					<button
						type="button"
						class="fp-btn fp-btn-secondary fp-btn-sm"
						onclick={() => setAll(brushWeight)}
					>
						All to Brush ({brushPct}%)
					</button>
					<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={() => setAll(1)}>
						All 100%
					</button>
					<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={() => setAll(0.5)}>
						All 50%
					</button>
					<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={() => setAll(0)}>
						Clear {label}
					</button>
				</div>

				<div
					class="fp-suit-filter-row"
					role="group"
					aria-label={`Toggle combos containing suit for ${label}`}
				>
					<span class="fp-help">Toggle suit:</span>
					{#each suitQuickButtons as s (s.code)}
						<button
							type="button"
							class="fp-suit-filter-btn"
							title={`Toggle ${s.name} combos in ${label}`}
							onclick={() => applySuitFilter(s.code)}
						>
							<span class={`fp-suit-chip ${s.cls}`}>{s.symbol}</span>
							<span class="fp-sr-only">{s.name}</span>
						</button>
					{/each}
				</div>
			</div>

			<div class="fp-suit-combo-grid">
				{#each combos as combo (combo.index)}
					{@const pct = Math.round(combo.weight * 100)}
					<div
						class={`fp-suit-combo-item ${combo.blocked ? 'fp-suit-combo-blocked' : ''}`}
						data-combo={combo.label}
					>
						<div class="fp-suit-combo-top">
							<button
								type="button"
								class="fp-suit-combo-toggle"
								title={`Toggle ${combo.label} (${pct}%${combo.blocked ? ', blocked by board' : ''})`}
								onclick={() => toggleSingleCombo(combo)}
							>
								<span class="fp-combo-cards">
									<span class={`fp-suit-chip ${suitCssClass(cardCodeSuit(combo.cardA))}`}>
										{cardCodeRank(combo.cardA)}{suitSymbol(cardCodeSuit(combo.cardA))}
									</span>
									<span class={`fp-suit-chip ${suitCssClass(cardCodeSuit(combo.cardB))}`}>
										{cardCodeRank(combo.cardB)}{suitSymbol(cardCodeSuit(combo.cardB))}
									</span>
								</span>
								<span class="fp-sr-only">
									{combo.label} ({pct}%{combo.blocked ? ', blocked by board' : ''})
								</span>
							</button>

							<div class="fp-suit-combo-meta">
								{#if combo.blocked}
									<span class="fp-badge-subtle">Board</span>
								{/if}
								<span class="fp-suit-combo-pct num">{pct}%</span>
							</div>
						</div>

						<div class="fp-suit-slider-row">
							<input
								type="range"
								min="0"
								max="100"
								step="5"
								value={pct}
								class="fp-range-slider"
								aria-label={`Weight for ${combo.label}`}
								oninput={(e) => {
									const nextPct = Number((e.currentTarget as HTMLInputElement).value);
									onSetCombo(combo.index, nextPct / 100);
								}}
							/>
						</div>
					</div>
				{/each}
			</div>

			<p class="fp-help mb-0">
				Click any combo to toggle between {brushPct > 0 ? `${brushPct}%` : '100%'} and 0%, or drag its
				slider for exact suit-level weighting. Board-blocked combos stay muted and are excluded from live
				counts.
			</p>
		</div>
	</div>
</div>
