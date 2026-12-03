<script lang="ts">
	import type {
		AggregateActionSummary,
		AggregateHandClassRow,
		PayoffUnit
	} from '#lib/solver/api-types.ts';
	import {
		eqrHeatFill,
		equityHeatFill,
		evHeatFill,
		formatEqr,
		formatEvShort,
		formatPct,
		formatUnitSuffix,
		gridLabel
	} from '#lib/solver/grid.ts';
	import { reportActionVisual } from '#lib/solver/reports.ts';

	type HandOverlay = 'strategy' | 'ev' | 'equity' | 'eqr';

	interface Props {
		actions: readonly AggregateActionSummary[];
		rows: readonly AggregateHandClassRow[];
		payoffUnit: PayoffUnit;
		selectedCell: number;
		onSelectCell: (cell: number) => void;
	}

	let { actions, rows, payoffUnit, selectedCell, onSelectCell }: Props = $props();

	let overlay = $state<HandOverlay>('strategy');

	const rowMap = $derived.by(() => {
		const m: Record<number, AggregateHandClassRow> = {};
		for (const r of rows) m[r.cell] = r;
		return m;
	});

	const actionColors = $derived(actions.map((a) => reportActionVisual(a, actions)));

	const maxAbsEv = $derived.by(() => {
		let maxAbs = 0.01;
		for (const r of rows) {
			if (r.ev !== null && Number.isFinite(r.ev)) {
				const a = Math.abs(r.ev);
				if (a > maxAbs) maxAbs = a;
			}
		}
		return maxAbs;
	});

	const gridCells = $derived.by(() => {
		const cells: Array<{
			index: number;
			label: string;
			row: AggregateHandClassRow | null;
			segments: Array<{ x: number; width: number; fill: string }>;
			heatFill: string;
			subtext: string;
		}> = [];

		for (let i = 0; i < 169; i += 1) {
			const rIdx = Math.floor(i / 13);
			const cIdx = i % 13;
			const label = gridLabel(rIdx, cIdx);
			const data = rowMap[i] ?? null;

			const segments: Array<{ x: number; width: number; fill: string }> = [];
			if (data && data.action_freqs.length > 0) {
				let x = 0;
				const sum = data.action_freqs.reduce((acc, v) => acc + Math.max(0, v), 0);
				if (sum > 0) {
					for (let a = 0; a < data.action_freqs.length; a += 1) {
						const f = Math.max(0, data.action_freqs[a] ?? 0);
						if (f <= 1e-6) continue;
						const w = (100 * f) / sum;
						segments.push({ x, width: w, fill: actionColors[a]?.bg ?? '#334e6e' });
						x += w;
					}
				}
			}

			let heatFill = '#10141b';
			let subtext = '';
			if (data) {
				if (overlay === 'ev') {
					if (data.ev !== null) {
						heatFill = evHeatFill(data.ev, maxAbsEv);
						subtext = formatEvShort(data.ev);
					}
				} else if (overlay === 'equity') {
					if (data.equity !== null) {
						heatFill = equityHeatFill(data.equity);
						subtext = `${Math.round(data.equity * 100)}%`;
					}
				} else if (overlay === 'eqr') {
					if (data.eqr !== null) {
						heatFill = eqrHeatFill(data.eqr);
						subtext = formatEqr(data.eqr);
					}
				}
			}

			cells.push({ index: i, label, row: data, segments, heatFill, subtext });
		}
		return cells;
	});

	const selectedRow = $derived(rowMap[selectedCell] ?? null);
	const unitSuffix = $derived(formatUnitSuffix(payoffUnit));
</script>

<div class="fp-section-stack gap-3">
	<div class="fp-rep-grid-toolbar">
		<div class="fp-pill-row" role="group" aria-label="Aggregate hand grid overlay">
			<button
				type="button"
				class="fp-tab-pill {overlay === 'strategy' ? 'fp-tab-pill-active' : ''}"
				aria-pressed={overlay === 'strategy'}
				onclick={() => (overlay = 'strategy')}
			>
				Strategy
			</button>
			<button
				type="button"
				class="fp-tab-pill {overlay === 'ev' ? 'fp-tab-pill-active' : ''}"
				aria-pressed={overlay === 'ev'}
				onclick={() => (overlay = 'ev')}
			>
				EV
			</button>
			<button
				type="button"
				class="fp-tab-pill {overlay === 'equity' ? 'fp-tab-pill-active' : ''}"
				aria-pressed={overlay === 'equity'}
				onclick={() => (overlay = 'equity')}
			>
				Equity
			</button>
			{#if payoffUnit !== 'cste'}
				<button
					type="button"
					class="fp-tab-pill {overlay === 'eqr' ? 'fp-tab-pill-active' : ''}"
					aria-pressed={overlay === 'eqr'}
					onclick={() => (overlay = 'eqr')}
				>
					EQR
				</button>
			{/if}
		</div>

		{#if selectedRow}
			<div class="fp-rep-hand-readout" data-testid="report-hand-detail">
				<strong class="fp-mono">{selectedRow.label}</strong>
				<span class="fp-help num">({selectedRow.flop_count} flops)</span>
				<span class="num">
					EV: <strong>{formatEvShort(selectedRow.ev)}</strong>{selectedRow.ev !== null
						? ` ${unitSuffix}`
						: ''}
				</span>
				<span class="num">
					Eq: <strong>{formatPct(selectedRow.equity)}</strong>
				</span>
				{#if payoffUnit !== 'cste'}
					<span class="num">
						EQR: <strong>{formatEqr(selectedRow.eqr)}</strong>
					</span>
				{/if}
				{#each actions as act, aIdx (act.code + aIdx)}
					<span class="fp-pill {actionColors[aIdx]?.pillClass ?? 'fp-pill-bet-1'} num">
						{act.code}
						{formatPct(selectedRow.action_freqs[aIdx] ?? 0)}
					</span>
				{/each}
			</div>
		{/if}
	</div>

	<div class="fp-matrix-13" role="group" aria-label="13 by 13 aggregate hand class grid">
		{#each gridCells as cell (cell.index)}
			<button
				type="button"
				class="fp-mcell {cell.row ? '' : 'fp-mcell-empty'} {selectedCell === cell.index
					? 'fp-mcell-selected'
					: ''}"
				data-hand={cell.label}
				aria-pressed={selectedCell === cell.index}
				aria-label={cell.row
					? `${cell.label}, averaged across ${cell.row.flop_count} flops, EV ${formatEvShort(cell.row.ev)}`
					: `${cell.label}, not in range`}
				onclick={() => onSelectCell(cell.index)}
			>
				<svg
					class="fp-mcell-bg"
					viewBox="0 0 100 100"
					preserveAspectRatio="none"
					aria-hidden="true"
				>
					<rect
						x="0"
						y="0"
						width="100"
						height="100"
						fill={overlay === 'strategy' ? '#10141b' : cell.heatFill}
					/>
					{#if overlay === 'strategy' && cell.segments.length > 0}
						{#each cell.segments as seg, sIdx (sIdx)}
							<rect x={seg.x} y="0" width={seg.width} height="100" fill={seg.fill} />
						{/each}
					{/if}
				</svg>
				<span class="fp-mcell-label">{cell.label}</span>
				{#if cell.subtext}
					<span class="fp-mcell-sub num">{cell.subtext}</span>
				{/if}
			</button>
		{/each}
	</div>
</div>
