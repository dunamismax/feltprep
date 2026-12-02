<script lang="ts">
	import type { NodeAnalysisView, PayoffUnit, Player } from '#lib/solver/api-types.ts';
	import {
		buildEqrScatter,
		buildEquityDistribution,
		formatSignedPct,
		type EqrScatterPoint
	} from '#lib/solver/analytics.ts';
	import {
		formatEqr,
		formatEvShort,
		formatPct,
		formatUnitSuffix,
		playerLabel
	} from '#lib/solver/grid.ts';

	interface Props {
		oopAnalysis: NodeAnalysisView | null;
		ipAnalysis: NodeAnalysisView | null;
		viewedPlayer: Player;
		selectedHand: string;
		payoffUnit: PayoffUnit;
		onSelectHand: (label: string) => void;
		onSelectPlayer: (player: Player) => void;
	}

	let {
		oopAnalysis,
		ipAnalysis,
		viewedPlayer,
		selectedHand,
		payoffUnit,
		onSelectHand,
		onSelectPlayer
	}: Props = $props();

	let hoveredDot = $state<EqrScatterPoint | null>(null);
	let hoveredPercentileIdx = $state<number | null>(null);

	const oopDist = $derived(buildEquityDistribution(oopAnalysis, 50));
	const ipDist = $derived(buildEquityDistribution(ipAnalysis, 50));
	const activeAnalysis = $derived(viewedPlayer === 0 ? oopAnalysis : ipAnalysis);
	const scatter = $derived(buildEqrScatter(activeAnalysis, 2.0));
	const unit = $derived(formatUnitSuffix(payoffUnit));

	// Chart geometry for Range-vs-Range Equity Distribution SVG
	const EQ_W = 540;
	const EQ_H = 220;
	const EQ_PAD_L = 44;
	const EQ_PAD_R = 16;
	const EQ_PAD_T = 16;
	const EQ_PAD_B = 30;
	const EQ_PLOT_W = EQ_W - EQ_PAD_L - EQ_PAD_R;
	const EQ_PLOT_H = EQ_H - EQ_PAD_T - EQ_PAD_B;

	function eqX(percentile: number): number {
		return EQ_PAD_L + percentile * EQ_PLOT_W;
	}

	function eqY(equity: number): number {
		return EQ_PAD_T + (1 - equity) * EQ_PLOT_H;
	}

	const oopPolyline = $derived(
		oopDist.points
			.map((pt) => `${eqX(pt.percentile).toFixed(1)},${eqY(pt.equity).toFixed(1)}`)
			.join(' ')
	);
	const ipPolyline = $derived(
		ipDist.points
			.map((pt) => `${eqX(pt.percentile).toFixed(1)},${eqY(pt.equity).toFixed(1)}`)
			.join(' ')
	);

	const oopAreaPath = $derived.by(() => {
		if (oopDist.points.length < 2) return '';
		const first = oopDist.points[0]!;
		const last = oopDist.points[oopDist.points.length - 1]!;
		const base = eqY(0).toFixed(1);
		const segs = oopDist.points
			.map((pt) => `L ${eqX(pt.percentile).toFixed(1)} ${eqY(pt.equity).toFixed(1)}`)
			.join(' ');
		return `M ${eqX(first.percentile).toFixed(1)} ${base} ${segs} L ${eqX(last.percentile).toFixed(1)} ${base} Z`;
	});

	const inspectPercentiles = $derived([10, 25, 38, 45, 50]);
	const activeSlice = $derived.by(() => {
		const idx = hoveredPercentileIdx ?? 45; // Default to 90th percentile (Nut zone)
		const oopPt = oopDist.points[idx] ?? null;
		const ipPt = ipDist.points[idx] ?? null;
		if (!oopPt && !ipPt) return null;
		const pct = oopPt?.percentile ?? ipPt?.percentile ?? 0;
		return {
			percentile: pct,
			oop: oopPt,
			ip: ipPt,
			delta: oopPt && ipPt ? oopPt.equity - ipPt.equity : null
		};
	});

	const nutEdge = $derived(oopDist.nutShare80 - ipDist.nutShare80);
	const eqEdge = $derived(
		oopDist.meanEquity !== null && ipDist.meanEquity !== null
			? oopDist.meanEquity - ipDist.meanEquity
			: null
	);

	// Scatter geometry for Equity vs EQR SVG
	const SC_W = 540;
	const SC_H = 230;
	const SC_PAD_L = 48;
	const SC_PAD_R = 16;
	const SC_PAD_T = 16;
	const SC_PAD_B = 30;
	const SC_PLOT_W = SC_W - SC_PAD_L - SC_PAD_R;
	const SC_PLOT_H = SC_H - SC_PAD_T - SC_PAD_B;

	function scX(equity: number): number {
		return SC_PAD_L + equity * SC_PLOT_W;
	}

	function scY(eqrClamped: number): number {
		return SC_PAD_T + (1 - eqrClamped / scatter.maxEqrPlot) * SC_PLOT_H;
	}

	function dotRadius(reach: number): number {
		return Math.max(3.2, Math.min(7.5, 3 + Math.sqrt(Math.max(0, reach)) * 1.4));
	}

	function dotFill(tier: EqrScatterPoint['tier'], isSelected: boolean): string {
		if (isSelected) return '#f3f5f8';
		if (tier === 'over') return '#34d399';
		if (tier === 'under') return '#f87171';
		return '#94a3b8';
	}

	const activeScatterPoint = $derived(
		hoveredDot ?? scatter.points.find((p) => p.label === selectedHand) ?? scatter.points[0] ?? null
	);

	const Y_TICKS_EQ = [0, 0.25, 0.5, 0.75, 1.0] as const;
	const X_TICKS_EQ = [0, 0.25, 0.5, 0.75, 1.0] as const;
	const Y_TICKS_EQR = [0, 0.5, 1.0, 1.5, 2.0] as const;
</script>

<div class="fp-analytics-two-col" aria-label="Equity distribution and equity realization analytics">
	<!-- Left: Range-vs-Range Equity Distribution -->
	<div class="fp-analytics-card">
		<div class="fp-analytics-head">
			<div>
				<p class="fp-kicker">Range-vs-Range Equity Distribution</p>
				<h3 class="fp-h3 mb-0">OOP vs IP Nut Advantage &amp; Polarity</h3>
			</div>
			<div class="fp-legend-row" aria-label="Equity curve legend">
				<span class="fp-legend-item">
					<svg width="16" height="8" viewBox="0 0 16 8" aria-hidden="true">
						<line x1="0" y1="4" x2="16" y2="4" stroke="#34d399" stroke-width="2.5" />
					</svg>
					<span>OOP ({formatPct(oopDist.meanEquity, 1)})</span>
				</span>
				<span class="fp-legend-item">
					<svg width="16" height="8" viewBox="0 0 16 8" aria-hidden="true">
						<line
							x1="0"
							y1="4"
							x2="16"
							y2="4"
							stroke="#fbbf24"
							stroke-width="2.5"
							stroke-dasharray="4 2"
						/>
					</svg>
					<span>IP ({formatPct(ipDist.meanEquity, 1)})</span>
				</span>
			</div>
		</div>

		<div class="fp-stat-strip-compact mb-3">
			<div class="fp-stat-compact">
				<span class="fp-stat-label">Range Advantage</span>
				<span class="fp-stat-value num">
					{#if eqEdge !== null}
						{eqEdge >= 0 ? 'OOP' : 'IP'} {formatSignedPct(Math.abs(eqEdge), 1)}
					{:else}
						—
					{/if}
				</span>
			</div>
			<div class="fp-stat-compact">
				<span class="fp-stat-label">Nuts (≥80% Eq)</span>
				<span class="fp-stat-value num">
					OOP {formatPct(oopDist.nutShare80, 1)} · IP {formatPct(ipDist.nutShare80, 1)}
				</span>
			</div>
			<div class="fp-stat-compact">
				<span class="fp-stat-label">Nut Edge (OOP−IP)</span>
				<span
					class="fp-stat-value num {nutEdge > 0.005
						? 'fp-ev-pos'
						: nutEdge < -0.005
							? 'fp-ev-neg'
							: ''}"
				>
					{formatSignedPct(nutEdge, 1)}
				</span>
			</div>
			<div class="fp-stat-compact">
				<span class="fp-stat-label">Polarity (Extremes)</span>
				<span class="fp-stat-value num">
					OOP {formatPct(oopDist.polarityShare, 0)} · IP {formatPct(ipDist.polarityShare, 0)}
				</span>
			</div>
		</div>

		{#if oopDist.points.length > 1 || ipDist.points.length > 1}
			<div class="fp-svg-chart-wrap">
				<svg
					class="fp-svg-chart"
					viewBox={`0 0 ${EQ_W} ${EQ_H}`}
					role="img"
					aria-label="Sorted cumulative equity distribution comparing OOP and IP from 0 percent weakest to 100 percent nuts"
				>
					<!-- Shaded Nut Zone (top 20% of range: 80th to 100th percentile) -->
					<rect
						x={eqX(0.8)}
						y={EQ_PAD_T}
						width={EQ_PLOT_W * 0.2}
						height={EQ_PLOT_H}
						fill="#132620"
					/>
					<text x={eqX(0.9)} y={EQ_PAD_T + 13} text-anchor="middle" fill="#8a9ab0" font-size="10">
						Nut Zone
					</text>

					<!-- Horizontal gridlines -->
					{#each Y_TICKS_EQ as tick (tick)}
						<line
							x1={EQ_PAD_L}
							y1={eqY(tick)}
							x2={EQ_W - EQ_PAD_R}
							y2={eqY(tick)}
							stroke={tick === 0.5 ? '#4e617a' : '#263140'}
							stroke-width={tick === 0.5 ? '1.2' : '1'}
							stroke-dasharray={tick === 0.5 ? '4 3' : undefined}
						/>
						<text
							x={EQ_PAD_L - 6}
							y={eqY(tick) + 3.5}
							text-anchor="end"
							fill="#b6c2d2"
							font-size="10"
						>
							{Math.round(tick * 100)}%
						</text>
					{/each}

					<!-- Vertical percentile ticks -->
					{#each X_TICKS_EQ as tick (tick)}
						<line
							x1={eqX(tick)}
							y1={EQ_PAD_T}
							x2={eqX(tick)}
							y2={EQ_H - EQ_PAD_B}
							stroke="#263140"
							stroke-width="1"
						/>
						<text x={eqX(tick)} y={EQ_H - 10} text-anchor="middle" fill="#b6c2d2" font-size="10">
							{Math.round(tick * 100)}%
						</text>
					{/each}

					{#if oopAreaPath}
						<path d={oopAreaPath} fill="#10b981" fill-opacity="0.12" />
					{/if}
					{#if oopPolyline}
						<polyline
							points={oopPolyline}
							fill="none"
							stroke="#34d399"
							stroke-width="2.4"
							stroke-linejoin="round"
						/>
					{/if}
					{#if ipPolyline}
						<polyline
							points={ipPolyline}
							fill="none"
							stroke="#fbbf24"
							stroke-width="2.4"
							stroke-dasharray="6 3"
							stroke-linejoin="round"
						/>
					{/if}

					{#if activeSlice}
						<line
							x1={eqX(activeSlice.percentile)}
							y1={EQ_PAD_T}
							x2={eqX(activeSlice.percentile)}
							y2={EQ_H - EQ_PAD_B}
							stroke="#6ee7b7"
							stroke-width="1.2"
							stroke-dasharray="2 2"
						/>
						{#if activeSlice.oop}
							<circle
								cx={eqX(activeSlice.percentile)}
								cy={eqY(activeSlice.oop.equity)}
								r="4"
								fill="#34d399"
								stroke="#0b0e12"
								stroke-width="1.5"
							/>
						{/if}
						{#if activeSlice.ip}
							<circle
								cx={eqX(activeSlice.percentile)}
								cy={eqY(activeSlice.ip.equity)}
								r="4"
								fill="#fbbf24"
								stroke="#0b0e12"
								stroke-width="1.5"
							/>
						{/if}
					{/if}
				</svg>
			</div>

			<div class="fp-percentile-strip" role="group" aria-label="Inspect equity curve percentiles">
				<div class="fp-pill-row">
					{#each inspectPercentiles as pIdx (pIdx)}
						{@const pLabel = Math.round((pIdx / 50) * 100)}
						<button
							type="button"
							class="fp-tab-pill fp-tab-pill-xs"
							aria-pressed={(hoveredPercentileIdx ?? 45) === pIdx}
							onclick={() => {
								hoveredPercentileIdx = pIdx;
							}}
						>
							P{pLabel}
						</button>
					{/each}
				</div>
				{#if activeSlice}
					<div class="fp-help num">
						<strong>P{Math.round(activeSlice.percentile * 100)}</strong>: OOP
						<strong class="fp-ev-pos">{formatPct(activeSlice.oop?.equity ?? null, 1)}</strong>
						{#if activeSlice.oop}({activeSlice.oop.sampleCards}){/if}
						· IP
						<strong>{formatPct(activeSlice.ip?.equity ?? null, 1)}</strong>
						{#if activeSlice.ip}({activeSlice.ip.sampleCards}){/if}
						{#if activeSlice.delta !== null}
							· Δ {formatSignedPct(activeSlice.delta, 1)}
						{/if}
					</div>
				{/if}
			</div>
		{:else}
			<p class="fp-help">Loading OOP and IP range equities…</p>
		{/if}
	</div>

	<!-- Right: Equity vs EQR Scatter & Over/Under-Realizers -->
	<div class="fp-analytics-card">
		<div class="fp-analytics-head">
			<div>
				<p class="fp-kicker">Equity vs Realization (EQR)</p>
				<h3 class="fp-h3 mb-0">{playerLabel(viewedPlayer)} Hand-Class Realization</h3>
			</div>
			<div class="fp-matrix-tabs" role="group" aria-label="EQR scatter seat">
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-xs"
					aria-pressed={viewedPlayer === 0}
					onclick={() => onSelectPlayer(0)}
				>
					OOP
				</button>
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-xs"
					aria-pressed={viewedPlayer === 1}
					onclick={() => onSelectPlayer(1)}
				>
					IP
				</button>
			</div>
		</div>

		{#if payoffUnit === 'cste'}
			<div class="fp-subpanel">
				<p class="fp-help mb-0">
					<strong>Tournament ICM spot (CSTE):</strong> Chip pot-ratio EQR is undefined under general-sum
					ICM because equity leaks to or drains from the frozen field. Use the Equity Distribution curve
					on the left and EV overlays on the 13×13 grid to evaluate range strength.
				</p>
			</div>
		{:else if scatter.points.length === 0}
			<p class="fp-help">No finite EQR hand classes available at this node.</p>
		{:else}
			<div class="fp-stat-strip-compact mb-3">
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Range EQR</span>
					<span class="fp-stat-value num">
						{formatEqr(activeAnalysis?.range_summary.eqr ?? null)}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Over-Realize (≥110%)</span>
					<span class="fp-stat-value num fp-ev-pos">{scatter.overCount} classes</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Near Par (90–110%)</span>
					<span class="fp-stat-value num">{scatter.parCount} classes</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Under-Realize (≤90%)</span>
					<span class="fp-stat-value num fp-ev-neg">{scatter.underCount} classes</span>
				</div>
			</div>

			<div class="fp-svg-chart-wrap">
				<svg
					class="fp-svg-chart"
					viewBox={`0 0 ${SC_W} ${SC_H}`}
					role="group"
					aria-label="Equity versus Equity Realization scatter plot by 13 by 13 hand class"
				>
					<!-- 100% EQR Par reference band (90% to 110%) -->
					<rect
						x={SC_PAD_L}
						y={scY(1.1)}
						width={SC_PLOT_W}
						height={scY(0.9) - scY(1.1)}
						fill="#19212c"
					/>

					{#each Y_TICKS_EQR as tick (tick)}
						<line
							x1={SC_PAD_L}
							y1={scY(tick)}
							x2={SC_W - SC_PAD_R}
							y2={scY(tick)}
							stroke={tick === 1.0 ? '#6ee7b7' : '#263140'}
							stroke-width={tick === 1.0 ? '1.4' : '1'}
							stroke-dasharray={tick === 1.0 ? '5 3' : undefined}
						/>
						<text
							x={SC_PAD_L - 6}
							y={scY(tick) + 3.5}
							text-anchor="end"
							fill="#b6c2d2"
							font-size="10"
						>
							{Math.round(tick * 100)}%
						</text>
					{/each}

					{#each X_TICKS_EQ as tick (tick)}
						<line
							x1={scX(tick)}
							y1={SC_PAD_T}
							x2={scX(tick)}
							y2={SC_H - SC_PAD_B}
							stroke="#263140"
							stroke-width="1"
						/>
						<text x={scX(tick)} y={SC_H - 10} text-anchor="middle" fill="#b6c2d2" font-size="10">
							{Math.round(tick * 100)}%
						</text>
					{/each}

					{#each scatter.points as pt (pt.label)}
						{@const isSelected = pt.label === selectedHand}
						<circle
							cx={scX(pt.equity)}
							cy={scY(pt.eqrClamped)}
							r={dotRadius(pt.reach)}
							fill={dotFill(pt.tier, isSelected)}
							fill-opacity={isSelected ? '1' : '0.82'}
							stroke={isSelected ? '#10b981' : '#0b0e12'}
							stroke-width={isSelected ? '2.2' : '1'}
							class="fp-scatter-dot"
							role="button"
							tabindex="0"
							aria-label={`${pt.label} (${pt.dominantMade}): equity ${formatPct(pt.equity, 1)}, EQR ${formatEqr(pt.eqr)}`}
							onmouseenter={() => {
								hoveredDot = pt;
							}}
							onmouseleave={() => {
								hoveredDot = null;
							}}
							onfocus={() => {
								hoveredDot = pt;
							}}
							onblur={() => {
								hoveredDot = null;
							}}
							onclick={() => onSelectHand(pt.label)}
							onkeydown={(ev) => {
								if (ev.key === 'Enter' || ev.key === ' ') {
									ev.preventDefault();
									onSelectHand(pt.label);
								}
							}}
						>
							<title>
								{pt.label} ({pt.dominantMade}) · Eq {formatPct(pt.equity, 1)} · EQR {formatEqr(
									pt.eqr
								)} · EV {formatEvShort(pt.ev)}
								{unit}
							</title>
						</circle>
					{/each}
				</svg>
			</div>

			{#if activeScatterPoint}
				<div class="fp-hover-strip-compact num" aria-live="polite">
					<strong class="fp-mono">{activeScatterPoint.label}</strong>
					<span class="fp-tag">{activeScatterPoint.dominantMade}</span>
					<span>Eq {formatPct(activeScatterPoint.equity, 1)}</span>
					<span
						class={activeScatterPoint.tier === 'over'
							? 'fp-ev-pos'
							: activeScatterPoint.tier === 'under'
								? 'fp-ev-neg'
								: ''}
					>
						EQR {formatEqr(activeScatterPoint.eqr)}{activeScatterPoint.clampedHigh
							? ' (clamped)'
							: ''}
					</span>
					<span>EV {formatEvShort(activeScatterPoint.ev)} {unit}</span>
				</div>
			{/if}

			<div class="fp-eqr-lists">
				<div>
					<p class="fp-kicker mb-1">Top Over-Realizers (≥110%)</p>
					<div class="fp-pill-row">
						{#if scatter.overRealizers.length === 0}
							<span class="fp-help">None</span>
						{:else}
							{#each scatter.overRealizers as item (item.label)}
								<button
									type="button"
									class="fp-tab-pill fp-tab-pill-xs num"
									aria-pressed={item.label === selectedHand}
									onclick={() => onSelectHand(item.label)}
								>
									<span class="fp-mono">{item.label}</span>
									<span class={item.label === selectedHand ? '' : 'fp-ev-pos'}>
										{formatEqr(item.eqr)}
									</span>
								</button>
							{/each}
						{/if}
					</div>
				</div>
				<div>
					<p class="fp-kicker mb-1">Top Under-Realizers (≤90%)</p>
					<div class="fp-pill-row">
						{#if scatter.underRealizers.length === 0}
							<span class="fp-help">None</span>
						{:else}
							{#each scatter.underRealizers as item (item.label)}
								<button
									type="button"
									class="fp-tab-pill fp-tab-pill-xs num"
									aria-pressed={item.label === selectedHand}
									onclick={() => onSelectHand(item.label)}
								>
									<span class="fp-mono">{item.label}</span>
									<span class={item.label === selectedHand ? '' : 'fp-ev-neg'}>
										{formatEqr(item.eqr)}
									</span>
								</button>
							{/each}
						{/if}
					</div>
				</div>
			</div>
		{/if}
	</div>
</div>
