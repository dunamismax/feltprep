<script lang="ts">
	import { cardAssetPath, RANKS, type SuitCode } from '#lib/art/manifest.ts';
	import { suitCssClass, suitSymbol } from '#lib/solver/grid.ts';

	interface Props {
		selectedCards: readonly string[];
		onChange: (cards: string[]) => void;
	}

	let { selectedCards, onChange }: Props = $props();

	const SUITS: readonly SuitCode[] = ['s', 'h', 'd', 'c'];

	const selectedSet = $derived(new Set(selectedCards));

	const streetName = $derived.by(() => {
		if (selectedCards.length === 3) return 'Flop (3 cards)';
		if (selectedCards.length === 4) return 'Turn (4 cards)';
		if (selectedCards.length === 5) return 'River (5 cards)';
		return `Select 3, 4, or 5 board cards (${selectedCards.length} chosen)`;
	});

	const deckRows = $derived(
		SUITS.map((suit) => ({
			suit,
			cards: RANKS.map((rank) => `${rank}${suit}`)
		}))
	);

	function toggleCard(code: string): void {
		if (selectedSet.has(code)) {
			onChange(selectedCards.filter((c) => c !== code));
		} else if (selectedCards.length < 5) {
			onChange([...selectedCards, code]);
		}
	}
</script>

<div class="fp-section-stack gap-3">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<div class="flex flex-wrap items-center gap-3">
			<div class="fp-card-row" role="group" aria-label="Selected board cards">
				{#if selectedCards.length === 0}
					<span class="fp-help">No board cards selected</span>
				{:else}
					{#each selectedCards as card (card)}
						<button
							type="button"
							class="fp-btn fp-btn-ghost p-0 border-0"
							onclick={() => toggleCard(card)}
							title={`Remove ${card} from board`}
							aria-label={`Remove board card ${card}`}
						>
							<img
								class="fp-playing-card fp-playing-card-sm"
								src={cardAssetPath(card)}
								alt={card}
								width="38"
								height="53"
							/>
						</button>
					{/each}
				{/if}
			</div>
			<span class={selectedCards.length >= 3 ? 'fp-badge-measured' : 'fp-badge-i16'}>
				{streetName}
			</span>
		</div>

		{#if selectedCards.length > 0}
			<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={() => onChange([])}>
				Clear Board
			</button>
		{/if}
	</div>

	<div class="fp-board-picker-grid" role="group" aria-label="52-card interactive board picker">
		{#each deckRows as row (row.suit)}
			{#each row.cards as code (code)}
				{@const chosen = selectedSet.has(code)}
				{@const disabled = !chosen && selectedCards.length >= 5}
				<button
					type="button"
					class="fp-card-pick-btn {chosen ? 'fp-card-pick-selected' : ''}"
					{disabled}
					aria-pressed={chosen}
					data-card={code}
					title={`Board card ${code}${chosen ? ' (selected)' : ''}`}
					onclick={() => toggleCard(code)}
				>
					<span class={chosen ? suitCssClass(row.suit) : ''}>
						{code[0]}{suitSymbol(row.suit)}
					</span>
				</button>
			{/each}
		{/each}
	</div>
</div>
