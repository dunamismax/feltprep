<script lang="ts">
	import type { AggregateActionSummary } from '#lib/solver/api-types.ts';
	import { formatPct } from '#lib/solver/grid.ts';
	import { buildStackedSegments } from '#lib/solver/reports.ts';

	interface Props {
		actions: readonly AggregateActionSummary[];
		compact?: boolean;
		showLegend?: boolean;
		label?: string;
	}

	let {
		actions,
		compact = false,
		showLegend = false,
		label = 'Weighted aggregate action distribution'
	}: Props = $props();

	const segments = $derived(buildStackedSegments(actions));
	const ariaSummary = $derived(
		segments.length > 0
			? `${label}: ${segments.map((s) => `${s.label} ${formatPct(s.frequency)}`).join(', ')}`
			: `${label}: no data`
	);
</script>

<div class="fp-rep-bar-wrap {compact ? 'fp-rep-bar-compact' : ''}">
	<svg
		class="fp-rep-bar-svg {compact ? 'fp-rep-bar-svg-compact' : ''}"
		viewBox="0 0 100 10"
		preserveAspectRatio="none"
		role="img"
		aria-label={ariaSummary}
	>
		<rect x="0" y="0" width="100" height="10" fill="#10141b" />
		{#each segments as seg (seg.code + seg.label)}
			<rect x={seg.x} y="0" width={seg.width} height="10" fill={seg.bg}>
				<title>{seg.label}: {formatPct(seg.frequency)}</title>
			</rect>
		{/each}
	</svg>

	{#if showLegend && segments.length > 0}
		<div class="fp-rep-bar-legend">
			{#each segments as seg (seg.code + seg.label)}
				<span class="fp-rep-legend-item">
					<span class="fp-pill {seg.pillClass}">{seg.label}</span>
					<span class="num fp-rep-legend-val">{formatPct(seg.frequency)}</span>
				</span>
			{/each}
		</div>
	{/if}
</div>
