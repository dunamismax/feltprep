<script lang="ts">
	import { resolve } from '$app/paths';

	const workbenchHref = resolve('/');
	const methodologyHref = resolve('/methodology');
	const selfHostHref = resolve('/self-host');
	const pricingHref = resolve('/pricing');
</script>

<svelte:head>
	<title>About — FeltPrep</title>
	<meta
		name="description"
		content="How FeltPrep pairs a native multi-threaded Rust postflop GTO solver with a fast Svelte 5 studio and measured best-response exploitability."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<p class="fp-kicker">About FeltPrep</p>
		<h1 class="fp-h1">A native Rust postflop GTO solver and study studio — open to self-host</h1>
		<p class="fp-lead">
			FeltPrep pairs a multi-threaded Rust heads-up no-limit hold’em engine with a tactile,
			keyboard-first Svelte 5 web studio. Every exploitability and tournament NashConv number is
			measured by an independent best-response calculator rather than guessed from internal regret.
		</p>
		<div class="fp-btn-row mt-4">
			<a class="fp-btn fp-btn-primary" href={workbenchHref}>Open Workbench</a>
			<a class="fp-btn fp-btn-secondary" href={methodologyHref}>Read Methodology</a>
			<a class="fp-btn fp-btn-ghost" href={selfHostHref}>Self-Host Free (MIT)</a>
		</div>
	</section>

	<section class="fp-doc-grid" aria-label="Architecture pillars">
		<article class="fp-panel fp-section-stack gap-2">
			<p class="fp-kicker">Engine</p>
			<h2 class="fp-h2 mb-0">Server-native multi-threaded Rust</h2>
			<div class="fp-prose">
				<p>
					Tree construction, exact RAM preflight, Discounted CFR / CFR+ / PCFR+ iterations, suit
					isomorphism, best-response exploitability, and EV/blocker/runout queries all execute in
					native compiled Rust on the server rather than single-threaded browser WASM.
				</p>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<p class="fp-kicker">Storage</p>
			<h2 class="fp-h2 mb-0">Instant `.fpsol` archives + JSON compatibility</h2>
			<div class="fp-prose">
				<p>
					Saved solutions write zstd-compressed, byte-shuffled, SHA-256-verified
					<code>.fpsol</code> binary archives indexed in PostgreSQL 18 so reopening any spot takes
					milliseconds. Import and export stay bit-compatible with <code>ucsandman/postflop</code> JSON
					v1, v2, and v3.
				</p>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<p class="fp-kicker">Study Studio</p>
			<h2 class="fp-h2 mb-0">Built for deep postflop study</h2>
			<div class="fp-prose">
				<p>
					Explore a 13×13 strategy grid with 4-color code-drawn cards, exact combo EV/equity/EQR
					breakdowns, blocker impact, 52-card runout matrices, interactive node locking with instant
					max-exploit best response, side-by-side ChipEV vs ICM comparisons, practice drills, and
					canonical aggregate flop reports.
				</p>
			</div>
		</article>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Open-source lineage and licensing">
		<h2 class="fp-h2 mb-0">Open-source lineage &amp; licensing</h2>
		<div class="fp-prose">
			<p>
				FeltPrep is released under the <strong>MIT License</strong> — anyone can clone the
				repository, inspect every line of poker math, modify it, and self-host it freely on their
				own hardware with zero subscription wall. On <strong>feltprep.com</strong>, curated
				pre-solved examples are open to everyone without signing in, and
				<a href={pricingHref}>FeltPrep Hosted Pro</a> funds managed server compute and private cloud storage.
			</p>
			<ul>
				<li>
					<strong>Primary solver seed — <code>ucsandman/postflop</code> (MIT):</strong> FeltPrep
					starts from commit <code>5fc7ee3</code> (Copyright © 2026 Wes Sander), preserving its audited
					Rust engine invariants, CLI format compatibility, and MIT license.
				</li>
				<li>
					<strong>
						Independent cross-check oracle — <code>MatthewPDingle/GTOpen</code> (Apache-2.0):
					</strong>
					Included under <code>reference/gtopen/</code> (commit <code>5983432</code>) to cross-check
					root EVs, action frequencies, and convergence across river, turn, and flop spots.
				</li>
				<li>
					<strong>Third-party notices:</strong> Every Rust crate and shipped browser package is
					audited for permissive licensing. Read the complete manifest in
					<!-- eslint-disable svelte/no-navigation-without-resolve -->
					<a href="/third-party-notices.txt" rel="external">/third-party-notices.txt</a>.
					<!-- eslint-enable svelte/no-navigation-without-resolve -->
				</li>
			</ul>
		</div>
	</section>
</div>
