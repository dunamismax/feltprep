<script lang="ts">
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';

	const styleHref = resolve('/style');
	const sampleBoard = ['Qs', 'Jh', '2h', '8c'] as const;
</script>

<svelte:head>
	<title>FeltPrep — Postflop GTO Poker Solver</title>
</svelte:head>

<div class="fp-section-stack">
	<section class="fp-panel" aria-label="FeltPrep studio overview">
		<p class="fp-kicker">Server-Native Rust GTO Solver</p>
		<h1 class="fp-h1">FeltPrep Study Studio</h1>
		<p class="fp-lead">
			Measured exploitability and NashConv from an independent best-response engine. Every strategy,
			EV, equity, and runout view is computed natively in Rust.
		</p>

		<div class="fp-card-row mt-5" role="group" aria-label="Featured turn board">
			{#each sampleBoard as card (card)}
				<img
					class="fp-playing-card fp-playing-card-lg"
					src={cardAssetPath(card)}
					alt={card}
					width="60"
					height="84"
				/>
			{/each}
		</div>

		<div class="fp-btn-row mt-6">
			<a class="fp-btn fp-btn-primary" href={styleHref}>Explore Visual Design Kit</a>
		</div>
	</section>

	<section class="fp-stat-strip" aria-label="Engine baseline highlights">
		<div class="fp-stat">
			<span class="fp-stat-label">Convergence proof</span>
			<span class="fp-stat-value num">0.0974% pot</span>
		</div>
		<div class="fp-stat">
			<span class="fp-stat-label">Turn archive load</span>
			<span class="fp-stat-value num">7.18 ms</span>
		</div>
		<div class="fp-stat">
			<span class="fp-stat-label">7-card evaluator</span>
			<span class="fp-stat-value num">59.0 M/s</span>
		</div>
		<div class="fp-stat">
			<span class="fp-stat-label">CSP &amp; Accessibility</span>
			<span class="fp-stat-value">WCAG 2.2 AA</span>
		</div>
	</section>
</div>
