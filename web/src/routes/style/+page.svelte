<script lang="ts">
	import { cardAssetPath, iconAssetPath, STUDIO_ICONS } from '#lib/art/manifest.ts';

	interface Swatch {
		name: string;
		token: string;
		hex: string;
	}

	const paletteSwatches: readonly Swatch[] = [
		{ name: 'Canvas', token: '--color-canvas', hex: '#0b0e12' },
		{ name: 'Surface', token: '--color-surface', hex: '#12171f' },
		{ name: 'Elevated', token: '--color-elevated', hex: '#19212c' },
		{ name: 'Ink Primary', token: '--color-ink-primary', hex: '#f3f5f8' },
		{ name: 'Ink Secondary', token: '--color-ink-secondary', hex: '#b6c2d2' },
		{ name: 'Ink Muted', token: '--color-ink-muted', hex: '#8a9ab0' },
		{ name: 'Studio Accent', token: '--color-accent', hex: '#10b981' },
		{ name: 'Focus Mint', token: '--color-border-focus', hex: '#6ee7b7' },
		{ name: 'EV Positive', token: '--color-ev-positive', hex: '#4ade80' },
		{ name: 'EV Negative', token: '--color-ev-negative', hex: '#f87171' }
	];

	const featuredBoard = ['Qs', 'Jh', '2h', '8c', '4d'] as const;
	const fourColorAces = ['As', 'Ah', 'Ad', 'Ac'] as const;

	interface SampleCell {
		hand: string;
		reachPct: number;
		ev: string;
		bars: ReadonlyArray<{ label: string; pct: number; fill: string }>;
	}

	const sampleCells: readonly SampleCell[] = [
		{
			hand: 'AA',
			reachPct: 100,
			ev: '+4.82',
			bars: [
				{ label: 'Bet 75%', pct: 74, fill: '#b41d1d' },
				{ label: 'Bet 33%', pct: 18, fill: '#9c4a08' },
				{ label: 'Check', pct: 8, fill: '#196b42' }
			]
		},
		{
			hand: 'AKs',
			reachPct: 86,
			ev: '+1.64',
			bars: [
				{ label: 'Bet 75%', pct: 46, fill: '#b41d1d' },
				{ label: 'Check', pct: 54, fill: '#196b42' }
			]
		},
		{
			hand: 'QJs',
			reachPct: 100,
			ev: '+6.15',
			bars: [
				{ label: 'Bet 75%', pct: 88, fill: '#b41d1d' },
				{ label: 'Check', pct: 12, fill: '#196b42' }
			]
		},
		{
			hand: 'KhTh',
			reachPct: 92,
			ev: '+2.31',
			bars: [
				{ label: 'Bet 75%', pct: 62, fill: '#b41d1d' },
				{ label: 'Bet 33%', pct: 23, fill: '#9c4a08' },
				{ label: 'Check', pct: 15, fill: '#196b42' }
			]
		},
		{
			hand: 'JJ',
			reachPct: 100,
			ev: '+7.04',
			bars: [
				{ label: 'Bet 75%', pct: 52, fill: '#b41d1d' },
				{ label: 'Check', pct: 48, fill: '#196b42' }
			]
		},
		{
			hand: '98s',
			reachPct: 44,
			ev: '-0.38',
			bars: [
				{ label: 'Check', pct: 65, fill: '#196b42' },
				{ label: 'Fold', pct: 35, fill: '#334e6e' }
			]
		}
	];

	let samplePot = $state('5.5');
	let sampleStack = $state('97.5');
	let sampleRange = $state('22+,A2s+,K7s+,Q8s+,J8s+,T8s+');
	let storageChoice = $state<'f32' | 'i16'>('f32');

	const cellRects = $derived(
		sampleCells.map((cell) => {
			let cursor = 0;
			const segments = cell.bars.map((bar) => {
				const x = cursor;
				cursor += bar.pct;
				return { ...bar, x };
			});
			return { ...cell, segments };
		})
	);
</script>

<svelte:head>
	<title>FeltPrep — Visual Design Kit</title>
</svelte:head>

<div class="fp-section-stack">
	<section class="fp-panel" aria-label="Design kit header">
		<p class="fp-kicker">Visual System &amp; Accessibility Reference</p>
		<h1 class="fp-h1">FeltPrep Dark-Studio Design Kit</h1>
		<p class="fp-lead">
			Pure CSS tokens, code-drawn 4-color SVG playing cards, WCAG 2.2 AA verified contrast, tabular
			numerals, and strict zero-inline-script/style CSP architecture.
		</p>
	</section>

	<section class="fp-panel" aria-label="Color palette tokens">
		<h2 class="fp-h2">Palette &amp; Surface Tokens</h2>
		<div class="fp-swatch-grid">
			{#each paletteSwatches as swatch (swatch.token)}
				<div class="fp-swatch">
					<svg
						class="fp-swatch-chip"
						viewBox="0 0 36 36"
						width="36"
						height="36"
						role="img"
						aria-label={`${swatch.name} color swatch ${swatch.hex}`}
					>
						<rect x="0" y="0" width="36" height="36" rx="5" fill={swatch.hex} />
					</svg>
					<div>
						<div class="fp-swatch-name">{swatch.name}</div>
						<div class="fp-swatch-hex fp-mono num">{swatch.hex}</div>
					</div>
				</div>
			{/each}
		</div>
	</section>

	<section class="fp-panel" aria-label="Typography and tabular numerals">
		<h2 class="fp-h2">Typography &amp; Measured Readouts</h2>
		<div class="fp-stat-strip">
			<div class="fp-stat">
				<span class="fp-stat-label">Starting pot</span>
				<span class="fp-stat-value num">5.50 bb</span>
			</div>
			<div class="fp-stat">
				<span class="fp-stat-label">OOP Root EV</span>
				<span class="fp-stat-value fp-ev-neg num">-0.2528</span>
			</div>
			<div class="fp-stat">
				<span class="fp-stat-label">IP Root EV</span>
				<span class="fp-stat-value fp-ev-pos num">+0.2528</span>
			</div>
			<div class="fp-stat">
				<span class="fp-stat-label">Exploitability</span>
				<span class="fp-stat-value num">
					0.0974% <span class="fp-badge-measured">measured</span>
				</span>
			</div>
		</div>
	</section>

	<section class="fp-panel" aria-label="4-color playing cards and studio icons">
		<h2 class="fp-h2">4-Color Code-Drawn Playing Cards &amp; Icons</h2>
		<div class="fp-section-stack">
			<div>
				<p class="fp-kicker">Board strip (Qs Jh 2h 8c 4d + back)</p>
				<div class="fp-card-row" role="group" aria-label="Sample 5-card board">
					{#each featuredBoard as card (card)}
						<img
							class="fp-playing-card fp-playing-card-lg"
							src={cardAssetPath(card)}
							alt={card}
							width="60"
							height="84"
						/>
					{/each}
					<img
						class="fp-playing-card fp-playing-card-lg"
						src={cardAssetPath('back')}
						alt="Card back"
						width="60"
						height="84"
					/>
				</div>
			</div>

			<div>
				<p class="fp-kicker">All four suits on warm ivory (#fffdf7)</p>
				<div class="fp-card-row" role="group" aria-label="Four-color aces">
					{#each fourColorAces as card (card)}
						<img
							class="fp-playing-card"
							src={cardAssetPath(card)}
							alt={card}
							width="48"
							height="68"
						/>
					{/each}
				</div>
			</div>

			<div>
				<p class="fp-kicker">Studio vector icons</p>
				<div class="fp-card-row" role="group" aria-label="Studio UI icons">
					{#each STUDIO_ICONS as icon (icon)}
						<div class="fp-subpanel">
							<img src={iconAssetPath(icon)} alt={icon} width="22" height="22" />
						</div>
					{/each}
				</div>
			</div>
		</div>
	</section>

	<section class="fp-panel" aria-label="Action pills">
		<h2 class="fp-h2">Action Pills</h2>
		<div class="fp-pill-row" role="group" aria-label="Poker action pills">
			<span class="fp-pill fp-pill-fold">Fold <span class="num">18.4%</span></span>
			<span class="fp-pill fp-pill-check">Check <span class="num">42.1%</span></span>
			<span class="fp-pill fp-pill-call">Call <span class="num">51.0%</span></span>
			<span class="fp-pill fp-pill-bet-1">Bet 33% <span class="num">19.6%</span></span>
			<span class="fp-pill fp-pill-bet-2">Bet 75% <span class="num">38.3%</span></span>
			<span class="fp-pill fp-pill-raise">Raise 60% <span class="num">12.7%</span></span>
			<span class="fp-pill fp-pill-allin">All-In <span class="num">6.2%</span></span>
		</div>
	</section>

	<section class="fp-panel" aria-label="Sample 13 by 13 strategy cells">
		<h2 class="fp-h2">Sample 13×13 Strategy Cells (Zero Inline Styles)</h2>
		<p class="fp-lead mb-4">
			Action-frequency proportions are drawn exclusively with SVG presentation geometry so strict <code>
				style-src 'self'
			</code> CSP holds without inline CSS attributes.
		</p>
		<div class="fp-cell-grid" role="group" aria-label="Strategy matrix sample cells">
			{#each cellRects as cell (cell.hand)}
				<div class="fp-cell-card">
					<svg
						class="fp-cell-svg"
						viewBox="0 0 100 56"
						preserveAspectRatio="none"
						role="img"
						aria-label={`${cell.hand} strategy mix, EV ${cell.ev}`}
					>
						<rect x="0" y="0" width="100" height="56" fill="#10141b" />
						{#each cell.segments as seg (seg.label)}
							<rect x={seg.x} y="0" width={seg.pct} height="56" fill={seg.fill} />
						{/each}
					</svg>
					<div class="fp-cell-meta">
						<span class="fp-cell-hand">{cell.hand}</span>
						<span class="num">{cell.ev}</span>
					</div>
				</div>
			{/each}
		</div>
	</section>

	<section class="fp-panel" aria-label="Studio form controls">
		<h2 class="fp-h2">Form Controls &amp; Actions</h2>
		<div class="fp-field-grid">
			<div class="fp-field">
				<label class="fp-label" for="style-pot">Starting Pot (bb)</label>
				<input id="style-pot" class="fp-input num" type="text" bind:value={samplePot} />
				<span class="fp-help">Net-chips zero-sum convention; pot-share adds pot / 2.</span>
			</div>

			<div class="fp-field">
				<label class="fp-label" for="style-stack">Effective Stack (bb)</label>
				<input id="style-stack" class="fp-input num" type="text" bind:value={sampleStack} />
				<span class="fp-help">Capped at shorter in-hand seat under ICM.</span>
			</div>

			<div class="fp-field">
				<label class="fp-label" for="style-storage">Storage Precision</label>
				<select id="style-storage" class="fp-select" bind:value={storageChoice}>
					<option value="f32">f32 — exact full precision</option>
					<option value="i16">i16 — compact (~50% RAM)</option>
				</select>
				<span class="fp-help">Preflight verifies exact byte budget before solving.</span>
			</div>

			<div class="fp-field">
				<label class="fp-label" for="style-range">OOP Range</label>
				<input id="style-range" class="fp-input fp-mono" type="text" bind:value={sampleRange} />
				<span class="fp-help">Standard PioSOLVER / Equilab range syntax.</span>
			</div>
		</div>

		<div class="fp-btn-row mt-5">
			<button type="button" class="fp-btn fp-btn-primary">Run Preflight &amp; Solve</button>
			<button type="button" class="fp-btn fp-btn-secondary">Inspect Solution</button>
			<button type="button" class="fp-btn fp-btn-danger">Cancel Solve</button>
		</div>
	</section>
</div>
