<script lang="ts">
	import { resolve } from '$app/paths';

	const workbenchHref = resolve('/');
	const selfHostHref = resolve('/self-host');
</script>

<svelte:head>
	<title>Methodology — FeltPrep</title>
	<meta
		name="description"
		content="What [measured] means in FeltPrep: independent best-response exploitability, Tournament ICM NashConv, combo_ev_weights, suit isomorphism, and GTOpen cross-checks."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<div class="flex flex-wrap items-center gap-2">
			<p class="fp-kicker m-0">Solver Methodology</p>
			<span class="fp-badge-measured">Measured</span>
		</div>
		<h1 class="fp-h1 mt-1">Measured, never asserted</h1>
		<p class="fp-lead">
			When FeltPrep displays a convergence number alongside a solution, it is computed by a separate
			exact best-response traversal over the full game tree (<code>engine::br</code>) — never
			estimated from internal CFR regret sums or truncated sampling.
		</p>
	</section>

	<section class="fp-doc-grid" aria-label="Core mathematical invariants">
		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">ChipEV Exploitability vs Tournament ICM NashConv</h2>
			<div class="fp-prose">
				<p>
					In a heads-up <strong>ChipEV</strong> spot (zero-sum, or constant-sum with rake),
					<strong>exploitability</strong> is the sum of both players’ best-response gains against
					the average strategy (<code>BR_0 + BR_1</code>), reported both in chips and as a
					percentage of the starting pot.
				</p>
				<p>
					Under <strong>Malmuth-Harville Tournament ICM</strong> (<code>cste</code>, chip-scaled
					tournament equity), chips won or lost leak equity to or from the frozen third-party stacks
					at the table, making the subgame <strong>general-sum</strong>. FeltPrep therefore reports
					<strong>NashConv</strong> (<code>gain[0] + gain[1]</code>) alongside each player’s
					unilateral deviation gain and never mislabels ICM convergence as zero-sum exploitability.
				</p>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">Exact Card Removal &amp; <code>combo_ev_weights</code></h2>
			<div class="fp-prose">
				<p>
					Every 13×13 cell averages EV, equity, and regret across its live suit combos weighted by
					<code>reach[i] × compatible_opponent_mass[i]</code> — never by bare reach alone. On paired or
					flush-heavy boards, combos in the same hand class block different fractions of villain’s range;
					bare reach would distort cell EVs and best actions.
				</p>
				<p>
					When a combo faces zero compatible opponent combos at a node, its EV is mathematically
					undefined (<code>NaN</code>, serialized as <code>null</code>) and displayed blank — never
					<code>0.0</code>, which would falsely claim break-even.
				</p>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">Conditional Chance Weights &amp; Suit Isomorphism</h2>
			<div class="fp-prose">
				<p>
					Each compatible hand pair occupies 4 non-board cards, so chance runouts weight each dealt
					card by <code>1 / (unseen − 4)</code>. Every compatible pair sums to exactly 1.0 unit of
					runout mass at every chance depth.
				</p>
				<p>
					Inside multi-street flop and turn trees, FeltPrep collapses strategically equivalent board
					runouts via exact suit isomorphism during CFR and unmaps them cleanly for per-suit
					inspection, while keeping parallel traversals deterministic (parallel-map,
					sequential-reduce in ascending card order) across thread counts.
				</p>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">
				Algorithms, <code>f32</code> vs <code>i16</code>, &amp; Cross-Checks
			</h2>
			<div class="fp-prose">
				<p>
					FeltPrep defaults to <strong>Discounted CFR (DCFR)</strong> and also supports
					<strong>CFR+</strong> and <strong>PCFR+</strong>. Memory-heavy flop spots can run in
					quantized <strong><code>i16</code></strong> storage (cutting regret and strategy RAM roughly
					in half with deterministic stochastic rounding); quantized solves are always explicitly badged
					in the UI.
				</p>
				<p>
					Unimplemented approximations (such as turn chance sampling) are refused loudly instead of
					silently approximating. Engine outputs are pinned by deterministic fingerprint tests and
					cross-checked automatically against the independent Apache-2.0
					<code>GTOpen</code> solver across river, turn, and flop benchmarks.
				</p>
			</div>
		</article>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Node locking and aggregate reports">
		<h2 class="fp-h2 mb-0">Node Locking &amp; Canonical Flop Subsets</h2>
		<div class="fp-prose">
			<ul>
				<li>
					<strong>Node Locking provenance:</strong> Every lock stores a normalized fingerprint of the
					spot configuration so changing board, ranges, stacks, or sizings flags stale locks instead of
					silently freezing a mismatched node. Instant Max-Exploit previews run a full best-response traversal
					against your locked nodes before you commit to a full re-solve.
				</li>
				<li>
					<strong>Aggregate Flop Reports:</strong> Batch reports run across canonical weighted flop subsets
					(25, 47, 95, 184, or all 1,755 strategically distinct flops) using exact subset weights to compute
					aggregate action frequencies, EV, equity, and EQR grouped by flop, high card, board texture,
					or 13×13 hand class.
				</li>
			</ul>
		</div>
		<div class="fp-btn-row mt-2">
			<a class="fp-btn fp-btn-primary" href={workbenchHref}>Inspect a Live Solution</a>
			<a class="fp-btn fp-btn-secondary" href={selfHostHref}>Run Benchmarks Locally</a>
		</div>
	</section>
</div>
