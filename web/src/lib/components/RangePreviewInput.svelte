<script lang="ts">
	import { parseRangePreview, type RangeParseResult } from '#lib/solver/range.ts';

	interface Props {
		id: string;
		label: string;
		value: string;
		boardCards: readonly string[];
		onChange: (next: string) => void;
	}

	let { id, label, value, boardCards, onChange }: Props = $props();

	const parsed = $derived<RangeParseResult>(parseRangePreview(value, boardCards));

	function cellFill(avgWeight: number, liveCombos: number): string {
		if (liveCombos <= 0) return '#0b0e12';
		if (avgWeight <= 0) return '#10141b';
		if (avgWeight < 0.35) return '#15493a';
		if (avgWeight < 0.7) return '#126b44';
		return '#0f7a49';
	}
</script>

<div class="fp-subpanel fp-section-stack gap-2">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<label class="fp-label" for={id}>{label}</label>
		{#if parsed.ok}
			<span class="fp-help num">
				<strong>{parsed.liveCombos.toFixed(1)}</strong> live ({parsed.livePctOf1326.toFixed(1)}% of
				1,326){parsed.blockedCombos > 0 ? ` · ${parsed.blockedCombos.toFixed(1)} blocked` : ''}
			</span>
		{/if}
	</div>

	<textarea
		{id}
		class="fp-textarea"
		{value}
		oninput={(e) => onChange((e.currentTarget as HTMLTextAreaElement).value)}
		placeholder="22+,A2s+,K7s+,Q8s+,J8s+,T8s+,A9o+,KTo+,QJo"
		rows="3"></textarea>

	{#if !parsed.ok}
		<div class="fp-alert fp-alert-error" role="alert">
			{parsed.error}
		</div>
	{:else}
		<div class="fp-mini-grid-13" role="img" aria-label={`${label} 13 by 13 preview grid`}>
			{#each parsed.grid as cell (cell.label)}
				<div
					class="fp-mini-cell {cell.avgWeight <= 0 || cell.liveCombos <= 0
						? 'fp-mini-cell-muted'
						: ''}"
					title={`${cell.label}: ${cell.weightedLiveCombos.toFixed(1)}/${cell.liveCombos} live combos${cell.blockedCount > 0 ? ` (${cell.blockedCount} blocked)` : ''}`}
				>
					<svg
						class="fp-mcell-bg"
						viewBox="0 0 20 20"
						preserveAspectRatio="none"
						aria-hidden="true"
					>
						<rect
							x="0"
							y="0"
							width="20"
							height="20"
							fill={cellFill(cell.avgWeight, cell.liveCombos)}
						/>
					</svg>
					<span class="fp-mini-cell-label">{cell.label}</span>
				</div>
			{/each}
		</div>
	{/if}
</div>
