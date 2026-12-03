<script lang="ts">
	import { resolve } from '$app/paths';

	const pricingHref = resolve('/pricing');
	const privacyHref = resolve('/privacy');
	const selfHostHref = resolve('/self-host');
</script>

<svelte:head>
	<title>Terms — FeltPrep</title>
	<meta
		name="description"
		content="Terms of service for hosted feltprep.com subscriptions and MIT open-source license terms for self-hosting FeltPrep."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<p class="fp-kicker">Terms of Service</p>
		<h1 class="fp-h1">Plain terms for hosted feltprep.com &amp; open-source self-hosting</h1>
		<p class="fp-lead">
			FeltPrep’s source code is MIT-licensed and free to self-host. These terms cover use of the
			hosted service at <strong>feltprep.com</strong>.
		</p>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Hosted subscriptions">
		<h2 class="fp-h2 mb-0">1. Hosted subscriptions &amp; cancellation</h2>
		<div class="fp-prose">
			<ul>
				<li>
					<strong>Curated examples are free:</strong> Public pre-solved examples on
					<code>feltprep.com</code> are open to browse without an account or fee.
				</li>
				<li>
					<strong>FeltPrep Hosted Pro:</strong> Server-side custom solving, node-lock exploits,
					aggregate flop reports, and private cloud storage on <code>feltprep.com</code> require a
					paid
					<a href={pricingHref}>Hosted Pro</a> subscription billed via Stripe (monthly or annual).
				</li>
				<li>
					<strong>Self-serve cancellation:</strong> You may switch billing intervals or cancel at
					any time in Stripe Customer Portal from your account panel or
					<a href={pricingHref}>/pricing</a>. Cancellations take effect at the end of your current
					paid billing period, with no hidden cancellation hurdles.
				</li>
			</ul>
		</div>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Fair use and study-only purpose">
		<h2 class="fp-h2 mb-0">2. Study-only use &amp; fair compute limits</h2>
		<div class="fp-prose">
			<p>
				FeltPrep is an <strong>offline study and analysis tool</strong>. Do not use FeltPrep for
				real-time assistance (RTA) during live play on any poker site or table.
			</p>
			<p>
				Hosted compute is shared across subscribers with explicit per-tree RAM preflight, queue
				depth, and private storage quotas. Automated scraping, account sharing, or deliberate
				resource exhaustion may be rate-limited or suspended. If you want unlimited dedicated cores
				or custom RAM ceilings, <a href={selfHostHref}>self-host FeltPrep freely under MIT</a>.
			</p>
		</div>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="License and disclaimer">
		<h2 class="fp-h2 mb-0">3. Open-source license &amp; warranty disclaimer</h2>
		<div class="fp-prose">
			<p>
				FeltPrep is provided “as is” under the <strong>MIT License</strong>, without warranty of any
				kind. While every convergence figure is measured by an independent best-response calculator
				and cross-checked against reference solvers, poker study decisions and bankroll outcomes
				remain solely your responsibility.
			</p>
			<p>
				See our <a href={privacyHref}>Privacy Policy</a> and complete
				<!-- eslint-disable svelte/no-navigation-without-resolve -->
				<a href="/third-party-notices.txt" rel="external">Third-Party Notices</a>.
				<!-- eslint-enable svelte/no-navigation-without-resolve -->
			</p>
		</div>
	</section>
</div>
