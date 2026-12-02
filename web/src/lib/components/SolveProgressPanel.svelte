<script lang="ts">
	import type { JobView, ProgressView } from '#lib/solver/api-types.ts';
	import {
		formatBytes,
		formatDurationMs,
		formatEvShort,
		formatNumber,
		formatUnitSuffix,
		streetLabel
	} from '#lib/solver/grid.ts';

	interface Props {
		job: JobView;
		cancelling: boolean;
		targetPct: number | null;
		onCancel: () => void;
		onOpenSolution: (solutionId: string) => void;
		onDismiss?: () => void;
	}

	let { job, cancelling, targetPct, onCancel, onOpenSolution, onDismiss }: Props = $props();

	const isActive = $derived(job.status === 'queued' || job.status === 'running');
	const metricLabel = $derived(job.metric === 'nashconv' ? 'NashConv' : 'Exploitability');
	const unit = $derived(formatUnitSuffix(job.payoff_unit));

	const points = $derived<readonly ProgressView[]>(job.progress);

	interface CurveGeometry {
		polyline: string;
		areaPath: string;
		targetY: number | null;
		maxIter: number;
		maxPct: number;
		dots: Array<{ cx: number; cy: number; iter: number; pct: number }>;
	}

	const curve = $derived.by<CurveGeometry>(() => {
		const W = 520;
		const H = 160;
		const padL = 44;
		const padR = 14;
		const padT = 14;
		const padB = 26;
		const plotW = W - padL - padR;
		const plotH = H - padT - padB;

		if (points.length === 0) {
			return { polyline: '', areaPath: '', targetY: null, maxIter: 1, maxPct: 1, dots: [] };
		}

		const maxIter = Math.max(points[points.length - 1]?.iteration ?? 1, 1);
		let maxPct = targetPct ?? 0.5;
		for (const p of points) {
			if (Number.isFinite(p.exploitability_pct_of_pot)) {
				maxPct = Math.max(maxPct, p.exploitability_pct_of_pot);
			}
		}
		maxPct = Math.max(maxPct * 1.12, 0.05);

		const toX = (iter: number) => padL + (iter / maxIter) * plotW;
		const toY = (pct: number) => padT + plotH - (Math.max(0, pct) / maxPct) * plotH;

		const coords = points.map((p) => ({
			cx: toX(p.iteration),
			cy: toY(p.exploitability_pct_of_pot),
			iter: p.iteration,
			pct: p.exploitability_pct_of_pot
		}));

		const polyline = coords.map((c) => `${c.cx.toFixed(1)},${c.cy.toFixed(1)}`).join(' ');
		const first = coords[0]!;
		const last = coords[coords.length - 1]!;
		const baseY = padT + plotH;
		const areaPath = `M ${first.cx.toFixed(1)} ${baseY} L ${coords
			.map((c) => `${c.cx.toFixed(1)} ${c.cy.toFixed(1)}`)
			.join(' L ')} L ${last.cx.toFixed(1)} ${baseY} Z`;

		const targetY =
			targetPct !== null && targetPct > 0 && targetPct <= maxPct ? toY(targetPct) : null;

		return { polyline, areaPath, targetY, maxIter, maxPct, dots: coords };
	});

	const currentIter = $derived(job.result?.iterations ?? job.latest?.iteration ?? 0);
	const currentPct = $derived(
		job.result?.exploitability_pct_of_pot ?? job.latest?.exploitability_pct_of_pot ?? null
	);
	const currentOopEv = $derived(job.result?.root_evs[0] ?? job.latest?.root_evs[0] ?? null);
	const currentIpEv = $derived(job.result?.root_evs[1] ?? job.latest?.root_evs[1] ?? null);
	const elapsedMs = $derived(
		job.result?.wall_seconds !== null && job.result?.wall_seconds !== undefined
			? job.result.wall_seconds * 1000
			: (job.latest?.elapsed_ms ?? 0)
	);
</script>

<section class="fp-panel" aria-label="Live solve progress">
	<div class="flex flex-wrap items-center justify-between gap-2 mb-3">
		<div>
			<p class="fp-kicker">
				{job.kind === 'resume' ? 'Solve Deeper' : 'Native Rust Solver'} · {streetLabel(job.street)}
				· {job.board}
			</p>
			<h2 class="fp-h2 mb-0">
				{#if job.status === 'queued'}
					Queued{job.queue_position !== null ? ` (#${job.queue_position + 1})` : ''}
				{:else if job.status === 'running'}
					Solving on server…
				{:else if job.status === 'completed'}
					Solve complete
				{:else if job.status === 'cancelled'}
					Solve cancelled
				{:else}
					Solve failed
				{/if}
			</h2>
		</div>

		<div class="fp-btn-row">
			{#if isActive}
				<button
					type="button"
					class="fp-btn fp-btn-danger fp-btn-sm"
					disabled={cancelling}
					onclick={onCancel}
				>
					{cancelling ? 'Cancelling…' : 'Cancel Solve'}
				</button>
			{/if}

			{#if job.result?.solution_id}
				<button
					type="button"
					class="fp-btn fp-btn-primary fp-btn-sm"
					onclick={() => onOpenSolution(job.result!.solution_id)}
				>
					{job.status === 'cancelled' ? 'Inspect Partial Snapshot' : 'Open in Study Workbench'}
				</button>
			{/if}

			{#if !isActive && onDismiss}
				<button type="button" class="fp-btn fp-btn-secondary fp-btn-sm" onclick={onDismiss}>
					Back to Setup
				</button>
			{/if}
		</div>
	</div>

	{#if job.error}
		<div class="fp-alert fp-alert-error mb-3" role="alert">
			<strong>Solve error:</strong>
			{job.error}
		</div>
	{/if}

	<div class="fp-stat-strip-compact mb-3">
		<div class="fp-stat-compact">
			<span class="fp-stat-label">Iterations</span>
			<span class="fp-stat-value num">{currentIter}</span>
		</div>
		<div class="fp-stat-compact">
			<span class="fp-stat-label">{metricLabel}</span>
			<span class="fp-stat-value num">
				{currentPct !== null ? `${formatNumber(currentPct, 3)}%` : '—'}
				<span class="fp-badge-measured">measured</span>
			</span>
		</div>
		<div class="fp-stat-compact">
			<span class="fp-stat-label">OOP / IP Root EV</span>
			<span class="fp-stat-value num">
				{formatEvShort(currentOopEv)} / {formatEvShort(currentIpEv)}
				{unit}
			</span>
		</div>
		<div class="fp-stat-compact">
			<span class="fp-stat-label">Elapsed / Memory</span>
			<span class="fp-stat-value num">
				{formatDurationMs(elapsedMs)} · {formatBytes(job.estimated_bytes)}
			</span>
		</div>
	</div>

	<div>
		<p class="fp-kicker mb-1">Measured {metricLabel} Convergence Curve (% of pot)</p>
		<svg
			class="fp-curve-svg"
			viewBox="0 0 520 160"
			role="img"
			aria-label={`Measured ${metricLabel} curve across ${points.length} reported iterations`}
		>
			<!-- Horizontal grid lines -->
			<line x1="44" y1="14" x2="506" y2="14" stroke="#263140" stroke-width="1" />
			<line x1="44" y1="74" x2="506" y2="74" stroke="#263140" stroke-width="1" />
			<line x1="44" y1="134" x2="506" y2="134" stroke="#4e617a" stroke-width="1" />
			<line x1="44" y1="14" x2="44" y2="134" stroke="#4e617a" stroke-width="1" />

			<!-- Y-axis labels -->
			<text x="40" y="18" text-anchor="end" fill="#8a9ab0" font-size="10" font-family="monospace">
				{curve.maxPct.toFixed(2)}%
			</text>
			<text x="40" y="78" text-anchor="end" fill="#8a9ab0" font-size="10" font-family="monospace">
				{(curve.maxPct / 2).toFixed(2)}%
			</text>
			<text x="40" y="137" text-anchor="end" fill="#8a9ab0" font-size="10" font-family="monospace">
				0%
			</text>

			<!-- X-axis labels -->
			<text
				x="44"
				y="150"
				text-anchor="start"
				fill="#8a9ab0"
				font-size="10"
				font-family="monospace"
			>
				0
			</text>
			<text x="506" y="150" text-anchor="end" fill="#8a9ab0" font-size="10" font-family="monospace">
				iter {curve.maxIter}
			</text>

			{#if curve.targetY !== null}
				<line
					x1="44"
					y1={curve.targetY}
					x2="506"
					y2={curve.targetY}
					stroke="#fbbf24"
					stroke-width="1.2"
					stroke-dasharray="4 3"
				/>
			{/if}

			{#if curve.polyline}
				<path d={curve.areaPath} fill="#10b981" fill-opacity="0.14" />
				<polyline
					fill="none"
					stroke="#34d399"
					stroke-width="2.2"
					stroke-linejoin="round"
					stroke-linecap="round"
					points={curve.polyline}
				/>
				{#each curve.dots as dot (dot.iter)}
					<circle cx={dot.cx} cy={dot.cy} r="2.6" fill="#6ee7b7" />
				{/each}
			{:else}
				<text
					x="275"
					y="80"
					text-anchor="middle"
					fill="#8a9ab0"
					font-size="12"
					font-family="sans-serif"
				>
					Waiting for first measured best-response report…
				</text>
			{/if}
		</svg>
	</div>
</section>
