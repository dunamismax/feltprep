<script lang="ts">
	import type { SolutionDetail } from '#lib/solver/api-types.ts';
	import {
		formatBf,
		requiredEquityFromBf,
		riskPremiumFromBf,
		type ActionAlignmentResult
	} from '#lib/solver/compare.ts';
	import { formatEvShort, formatNumber, formatPct, formatSigned } from '#lib/solver/grid.ts';

	interface Props {
		icmDetail: SolutionDetail;
		chipDetail?: SolutionDetail | null;
		alignment?: ActionAlignmentResult | null;
		icmIsSideB?: boolean;
		solvingCompanion?: boolean;
		companionMatchId?: string | null;
		onSolveCompanion?: () => void;
		onOpenCompanionCompare?: (chipId: string, icmId: string) => void;
	}

	let {
		icmDetail,
		chipDetail = null,
		alignment = null,
		icmIsSideB = true,
		solvingCompanion = false,
		companionMatchId = null,
		onSolveCompanion,
		onOpenCompanionCompare
	}: Props = $props();

	const tournament = $derived(icmDetail.meta.tournament);
	const oopSeat = $derived(tournament?.seats[0] ?? 0);
	const ipSeat = $derived(tournament?.seats[1] ?? 1);

	const bfOopVsIp = $derived(tournament?.bubble_factors[oopSeat]?.[ipSeat] ?? null);
	const bfIpVsOop = $derived(tournament?.bubble_factors[ipSeat]?.[oopSeat] ?? null);

	const reqOop = $derived(requiredEquityFromBf(bfOopVsIp));
	const reqIp = $derived(requiredEquityFromBf(bfIpVsOop));
	const rpOop = $derived(riskPremiumFromBf(bfOopVsIp));
	const rpIp = $derived(riskPremiumFromBf(bfIpVsOop));

	const seatRows = $derived.by(() => {
		if (!tournament) return [];
		return tournament.stacks.map((stack, idx) => ({
			seat: idx,
			stack,
			equity: tournament.seat_equities?.[idx] ?? null,
			role: idx === oopSeat ? 'OOP' : idx === ipSeat ? 'IP' : null,
			factors: tournament.bubble_factors[idx] ?? []
		}));
	});

	function fmtTrim(v: number): string {
		return Number.isInteger(v) ? String(v) : v.toFixed(1);
	}

	function fmtRp(rp: number | null): string {
		if (rp === null || !Number.isFinite(rp)) return '—';
		const pts = rp * 100;
		return `${pts >= 0 ? '+' : ''}${pts.toFixed(1)}%`;
	}

	const biggestIcmMove = $derived.by(() => {
		if (!alignment?.biggestShift || alignment.biggestShift.delta === null) return null;
		// Always show ICM minus ChipEV sign clearly
		const d = icmIsSideB ? alignment.biggestShift.delta : -alignment.biggestShift.delta;
		return {
			label: alignment.biggestShift.label,
			shortCode: alignment.biggestShift.shortCode,
			deltaPts: d * 100
		};
	});
</script>

{#if tournament}
	<section
		class="fp-panel fp-icm-panel fp-section-stack gap-4"
		aria-label="Tournament ICM and Bubble Factor Analysis"
		data-testid="icm-comparison-panel"
	>
		<div class="flex flex-wrap items-start justify-between gap-3">
			<div>
				<p class="fp-kicker">Exact Malmuth-Harville ICM · General-Sum Equilibrium</p>
				<h2 class="fp-h2 mb-1">
					{#if chipDetail}
						ChipEV vs Tournament ICM · Bubble Factors &amp; NashConv
					{:else}
						Tournament ICM · Pairwise Bubble Factors &amp; NashConv
					{/if}
				</h2>
				<p class="fp-help m-0 num">
					{tournament.stacks.length} seats · {tournament.payouts.length} paid · Payouts:
					<strong>{tournament.payouts.map(fmtTrim).join(' / ')}</strong>
					· OOP Seat {oopSeat} ({fmtTrim(tournament.stacks[oopSeat] ?? 0)}) vs IP Seat {ipSeat}
					({fmtTrim(tournament.stacks[ipSeat] ?? 0)})
				</p>
			</div>

			{#if !chipDetail}
				<div class="fp-btn-row">
					{#if companionMatchId && onOpenCompanionCompare}
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() => onOpenCompanionCompare(companionMatchId, icmDetail.id)}
						>
							Compare vs ChipEV Companion
						</button>
					{:else if onSolveCompanion}
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							disabled={solvingCompanion}
							onclick={onSolveCompanion}
						>
							{solvingCompanion ? 'Solving ChipEV Companion…' : 'Solve ChipEV Companion & Compare'}
						</button>
					{/if}
				</div>
			{/if}
		</div>

		<!-- Asymmetric Head-to-Head ICM Pressure & NashConv vs ChipEV Equilibrium -->
		<div class="fp-icm-cards">
			<div class="fp-subpanel fp-section-stack gap-1">
				<span class="fp-stat-label">OOP (Seat {oopSeat}) vs IP (Seat {ipSeat})</span>
				<div class="fp-stat-value num">
					BF {formatBf(bfOopVsIp)}
					<span class="fp-help text-xs font-normal">
						· Needs {formatPct(reqOop, 1)} eq ({fmtRp(rpOop)} vs 50% ChipEV)
					</span>
				</div>
				{#if tournament.seat_equities?.[oopSeat] !== undefined}
					<span class="fp-help num text-xs">
						Root Seat Equity: <strong>${formatNumber(tournament.seat_equities[oopSeat], 2)}</strong>
						· CSTE Root EV {formatEvShort(icmDetail.meta.root_evs.zero_sum[0])} cste
					</span>
				{/if}
			</div>

			<div class="fp-subpanel fp-section-stack gap-1">
				<span class="fp-stat-label">IP (Seat {ipSeat}) vs OOP (Seat {oopSeat})</span>
				<div class="fp-stat-value num">
					BF {formatBf(bfIpVsOop)}
					<span class="fp-help text-xs font-normal">
						· Needs {formatPct(reqIp, 1)} eq ({fmtRp(rpIp)} vs 50% ChipEV)
					</span>
				</div>
				{#if tournament.seat_equities?.[ipSeat] !== undefined}
					<span class="fp-help num text-xs">
						Root Seat Equity: <strong>${formatNumber(tournament.seat_equities[ipSeat], 2)}</strong>
						· CSTE Root EV {formatEvShort(icmDetail.meta.root_evs.zero_sum[1])} cste
					</span>
				{/if}
			</div>

			<div class="fp-subpanel fp-section-stack gap-1">
				<span class="fp-stat-label">ICM NashConv (General-Sum)</span>
				<div class="fp-stat-value num">
					{formatNumber(icmDetail.meta.exploitability_pct_of_pot, 4)}%
					<span class="fp-badge-measured">measured</span>
				</div>
				<span class="fp-help num text-xs">
					{formatNumber(icmDetail.meta.exploitability_chips, 4)} cste · Unilateral gain OOP
					{formatNumber(icmDetail.meta.gain[0], 4)} / IP {formatNumber(icmDetail.meta.gain[1], 4)}
				</span>
			</div>

			{#if chipDetail}
				<div class="fp-subpanel fp-section-stack gap-1">
					<span class="fp-stat-label">ChipEV Equilibrium (Zero-Sum)</span>
					<div class="fp-stat-value num">
						{formatNumber(chipDetail.meta.exploitability_pct_of_pot, 4)}%
						<span class="fp-badge-measured">measured</span>
					</div>
					<span class="fp-help num text-xs">
						{formatNumber(chipDetail.meta.exploitability_chips, 4)} bb · Root EV OOP
						{formatEvShort(chipDetail.meta.root_evs.zero_sum[0])} / IP
						{formatEvShort(chipDetail.meta.root_evs.zero_sum[1])} bb
					</span>
					{#if biggestIcmMove}
						<span class="fp-help num text-xs">
							Biggest node shift (ICM − ChipEV):
							<strong>
								{biggestIcmMove.label}
								{formatSigned(biggestIcmMove.deltaPts, 1)} pts
							</strong>
						</span>
					{/if}
				</div>
			{/if}
		</div>

		<p class="fp-help m-0 text-xs">
			Under Malmuth-Harville ICM the game is <strong>general-sum</strong>: chips won hurt the loser
			more than they help the winner, leaking equity to the frozen field. NashConv measures each
			player's unilateral best-response gain (`gain_OOP + gain_IP`); zero NashConv does not certify
			a minimum EV. Bubble factor `BF` scales calling thresholds (`BF / (BF + 1)` required equity on
			a symmetric all-in flip vs 50.0% in ChipEV).
		</p>

		<!-- Full Pairwise Bubble-Factor Matrix -->
		<div class="fp-section-stack gap-2">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<h3 class="fp-kicker m-0">
					Pairwise Bubble-Factor Matrix (Row = Hero facing Column = Villain · BF / Req Eq)
				</h3>
				<span class="fp-help text-xs">Asymmetric: covering seat ≠ covered seat</span>
			</div>

			<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
			<div
				class="fp-table-wrap"
				role="region"
				tabindex="0"
				aria-label="Scrollable pairwise ICM bubble factor matrix"
			>
				<table class="fp-bf-table num" aria-label="Pairwise ICM bubble factor matrix">
					<thead>
						<tr>
							<th scope="col">Hero \ Villain</th>
							{#each seatRows as col (col.seat)}
								<th scope="col" class={col.role ? 'fp-bf-in-hand-head' : ''}>
									S{col.seat}{#if col.role}
										({col.role}){/if}
									<span class="block fp-help font-normal text-[11px]">{fmtTrim(col.stack)}</span>
								</th>
							{/each}
						</tr>
					</thead>
					<tbody>
						{#each seatRows as row (row.seat)}
							<tr>
								<th scope="row" class={row.role ? 'fp-bf-in-hand-head' : ''}>
									S{row.seat}{#if row.role}
										({row.role}){/if}
									<span class="block fp-help font-normal text-[11px]">
										{fmtTrim(row.stack)}{row.equity !== null ? ` · $${row.equity.toFixed(1)}` : ''}
									</span>
								</th>
								{#each seatRows as col (col.seat)}
									{@const val = row.factors[col.seat] ?? null}
									{@const isDiag = row.seat === col.seat}
									{@const isMatchup =
										(row.seat === oopSeat && col.seat === ipSeat) ||
										(row.seat === ipSeat && col.seat === oopSeat)}
									{@const req = isDiag ? 0.5 : requiredEquityFromBf(val)}
									{@const rp = isDiag ? 0 : riskPremiumFromBf(val)}
									<td
										class="{isDiag ? 'fp-bf-diag' : ''} {isMatchup ? 'fp-bf-matchup' : ''}"
										title={isDiag
											? 'Self (no chips move)'
											: `Seat ${row.seat} vs Seat ${col.seat}: BF ${formatBf(val)}, req equity ${formatPct(req, 1)} (${fmtRp(rp)} vs ChipEV)`}
									>
										{#if isDiag}
											<span class="fp-help">—</span>
										{:else}
											<strong class="block">{formatBf(val)}</strong>
											<span class="fp-help text-[11px]">
												{formatPct(req, 1)} ({fmtRp(rp)})
											</span>
										{/if}
									</td>
								{/each}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</div>
	</section>
{/if}
