<script lang="ts">
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import {
		ApiClientError,
		createBillingCheckout,
		createBillingPortal,
		googleAuthStartUrl
	} from '#lib/solver/api.ts';
	import type { BillingInterval } from '#lib/solver/api-types.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	const workbenchHref = resolve('/');
	const setupHref = resolve('/setup');
	const selfHostHref = resolve('/self-host');

	// Owner-approved hosted pricing (Q-6). Must match the Stripe prices that
	// STRIPE_PRICE_ID_MONTHLY / STRIPE_PRICE_ID_ANNUAL point at on feltprep.com.
	const MONTHLY_USD = 19;
	const ANNUAL_USD = 180;
	const ANNUAL_PER_MONTH_USD = ANNUAL_USD / 12;
	const ANNUAL_SAVINGS_PCT = Math.round((1 - ANNUAL_USD / (MONTHLY_USD * 12)) * 100);

	let selectedInterval = $state<BillingInterval>('monthly');
	let busyAction = $state<'checkout' | 'portal' | null>(null);
	let errorMsg = $state<string | null>(null);
	let checkoutStatus = $state<string | null>(null);
	let portalStatus = $state<string | null>(null);

	const auth = $derived(appSession.auth);
	const isHosted = $derived(appSession.isHosted);
	const isOwner = $derived(appSession.isOwner);
	const subscription = $derived(auth?.subscription ?? null);
	const googleEnabled = $derived(Boolean(appSession.config?.auth.providers.includes('google')));
	const billingEnabled = $derived(appSession.billingEnabled);
	const hasMonthly = $derived(Boolean(appSession.config?.billing?.plans.monthly));
	const hasAnnual = $derived(Boolean(appSession.config?.billing?.plans.annual));

	const statusBadge = $derived.by(() => {
		if (isOwner) return { label: 'Super Admin · Full Access', cls: '' };
		const st = subscription?.status;
		if (st === 'active') return { label: 'Active', cls: '' };
		if (st === 'trialing') return { label: 'Trial', cls: '' };
		if (st === 'past_due') return { label: 'Past Due', cls: 'fp-tier-badge-danger' };
		if (st === 'canceled') return { label: 'Canceled', cls: 'fp-tier-badge-warn' };
		return { label: 'Free', cls: 'fp-tier-badge-warn' };
	});

	const displayPrice = $derived(
		selectedInterval === 'annual'
			? {
					amount: `$${ANNUAL_USD}`,
					period: '/ year',
					note: `$${ANNUAL_PER_MONTH_USD} per month effective · save ${ANNUAL_SAVINGS_PCT}% vs monthly`
				}
			: {
					amount: `$${MONTHLY_USD}`,
					period: '/ month',
					note: `or $${ANNUAL_USD} per year — save ${ANNUAL_SAVINGS_PCT}%`
				}
	);

	const periodEndText = $derived.by(() => {
		const raw = subscription?.current_period_end;
		if (!raw) return null;
		const dt = new Date(raw);
		if (Number.isNaN(dt.getTime())) return null;
		return dt.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
	});

	$effect(() => {
		if (selectedInterval === 'monthly' && !hasMonthly && hasAnnual) {
			selectedInterval = 'annual';
		} else if (selectedInterval === 'annual' && !hasAnnual && hasMonthly) {
			selectedInterval = 'monthly';
		}
	});

	onMount(() => {
		const params = new URLSearchParams(window.location.search);
		checkoutStatus = params.get('checkout');
		portalStatus = params.get('portal');
		void appSession.refresh();
	});

	async function handleCheckout(): Promise<void> {
		busyAction = 'checkout';
		errorMsg = null;
		try {
			const res = await createBillingCheckout(selectedInterval);
			window.location.assign(res.url);
		} catch (err) {
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to start Stripe checkout.';
			busyAction = null;
		}
	}

	async function handlePortal(): Promise<void> {
		busyAction = 'portal';
		errorMsg = null;
		try {
			const res = await createBillingPortal();
			window.location.assign(res.url);
		} catch (err) {
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to open Stripe Customer Portal.';
			busyAction = null;
		}
	}
</script>

<svelte:head>
	<title>Pricing — FeltPrep</title>
	<meta
		name="description"
		content="Compare FeltPrep Self-Host Free (MIT) and FeltPrep Hosted Pro subscriptions."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<p class="fp-kicker">Open-Source MIT or Managed Compute</p>
		<h1 class="fp-h1">Self-host free forever, or let FeltPrep run the Rust solver for you</h1>
		<p class="fp-help m-0 mt-2 max-w-3xl">
			Browsing curated pre-solved spots on feltprep.com is always open with zero login wall. Run
			unlimited custom solves on your own hardware under the MIT License, or subscribe to FeltPrep
			Hosted Pro to fund multi-threaded server compute and private cloud storage.
		</p>
	</section>

	{#if checkoutStatus === 'success'}
		<div class="fp-alert fp-alert-ok" role="status" data-testid="checkout-success-banner">
			<strong>Checkout complete.</strong>
			{#if appSession.canSolve}
				Your FeltPrep Hosted Pro access is active — you can start solving custom spots right now.
			{:else}
				Confirming your subscription status with Stripe…
			{/if}
		</div>
	{:else if checkoutStatus === 'cancel'}
		<div class="fp-alert fp-alert-warn" role="status">
			Checkout was cancelled. No charge was made, and curated example spots remain open to study.
		</div>
	{:else if portalStatus === 'return'}
		<div class="fp-alert" role="status" data-testid="portal-return-banner">
			Returned from Stripe Customer Portal. Your subscription status reflects the latest changes.
		</div>
	{/if}

	{#if errorMsg}
		<div class="fp-alert fp-alert-error" role="alert">{errorMsg}</div>
	{/if}

	<section class="fp-pricing-grid" aria-label="Plan comparison cards">
		<article class="fp-pricing-card">
			<div class="fp-section-stack gap-3">
				<div class="flex items-center justify-between gap-2">
					<div>
						<p class="fp-kicker">Open Source</p>
						<h2 class="fp-h2 mb-0">Self-Host Free (MIT)</h2>
					</div>
					<span class="fp-badge-subtle">MIT License</span>
				</div>

				<div class="fp-pricing-price num">$0</div>
				<p class="fp-help m-0">
					Clone the repository and run the full Rust solver engine, PostgreSQL 18 storage, and
					Svelte 5 studio on your own machine or server in <code>selfhost</code> mode.
				</p>

				<ul class="fp-pricing-list">
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Unlimited river, turn, and flop custom solves using all of your CPU cores</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Exact best-response exploitability &amp; Malmuth-Harville Tournament ICM</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>
							Compact <code>.fpsol</code> binary archive library + CLI JSON v1/v2/v3 export
						</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Zero sign-in wall, zero paywall, zero telemetry</span>
					</li>
				</ul>
			</div>

			<div class="fp-btn-row">
				<a class="fp-btn fp-btn-secondary" href={selfHostHref}>Self-Hosting Guide</a>
				<a class="fp-btn fp-btn-ghost" href={workbenchHref}>Explore Curated Examples</a>
				<a
					class="fp-btn fp-btn-ghost"
					href="https://github.com/dunamismax/feltprep"
					rel="noopener noreferrer"
					target="_blank"
				>
					Source on GitHub
				</a>
			</div>
		</article>

		<article class="fp-pricing-card fp-pricing-card-featured" data-testid="hosted-pro-card">
			<div class="fp-section-stack gap-3">
				<div class="flex items-center justify-between gap-2">
					<div>
						<p class="fp-kicker">Managed on feltprep.com</p>
						<h2 class="fp-h2 mb-0">FeltPrep Hosted Pro</h2>
					</div>
					{#if isHosted && auth?.authenticated}
						<span class="fp-tier-badge {statusBadge.cls}" data-testid="pricing-status-badge">
							{statusBadge.label}
						</span>
					{:else}
						<span class="fp-tier-badge">Hosted Rust API</span>
					{/if}
				</div>

				<div class="fp-section-stack gap-2">
					<div class="fp-pricing-price num" data-testid="hosted-pro-price">
						{displayPrice.amount}<span class="fp-pricing-period">{displayPrice.period}</span>
					</div>
					<p class="fp-help m-0 num" data-testid="hosted-pro-price-note">{displayPrice.note}</p>
					<p class="fp-help m-0">
						One-click Sign in with Google, multi-threaded server solving with live measured
						exploitability streaming, and private encrypted-at-rest saved libraries.
					</p>
				</div>

				{#if isHosted && billingEnabled && (hasMonthly || hasAnnual) && !isOwner && !appSession.canSolve}
					<div class="fp-btn-row" role="group" aria-label="Billing interval">
						{#if hasMonthly}
							<button
								type="button"
								class="fp-btn fp-btn-sm {selectedInterval === 'monthly'
									? 'fp-btn-primary'
									: 'fp-btn-secondary'}"
								aria-pressed={selectedInterval === 'monthly'}
								onclick={() => (selectedInterval = 'monthly')}
							>
								Monthly
							</button>
						{/if}
						{#if hasAnnual}
							<button
								type="button"
								class="fp-btn fp-btn-sm {selectedInterval === 'annual'
									? 'fp-btn-primary'
									: 'fp-btn-secondary'}"
								aria-pressed={selectedInterval === 'annual'}
								onclick={() => (selectedInterval = 'annual')}
							>
								Annual
							</button>
						{/if}
					</div>
				{/if}

				<ul class="fp-pricing-list">
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Multi-threaded server solves on feltprep.com with live exploitability SSE</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Solve Deeper warm-start checkpoints &amp; instant Cancel</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>
							Private PostgreSQL + <code>.fpsol</code> library ({appSession.config?.limits
								.user_storage_mb ?? 1024} MiB quota)
						</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Self-serve Stripe Customer Portal — switch plans or cancel anytime</span>
					</li>
					<li>
						<span class="fp-pricing-check" aria-hidden="true">✓</span>
						<span>Zero ads, zero analytics, zero third-party scripts on study pages</span>
					</li>
				</ul>

				{#if isHosted && auth?.authenticated && !isOwner && subscription}
					<div class="fp-subpanel fp-section-stack gap-1" data-testid="pricing-account-summary">
						<div class="flex items-center justify-between gap-2">
							<span class="fp-label">Signed in as</span>
							<span class="fp-mono text-xs">{auth.user?.email}</span>
						</div>
						{#if subscription.plan || periodEndText}
							<div class="flex items-center justify-between gap-2">
								<span class="fp-label">Current Plan</span>
								<span class="fp-help num">
									{#if subscription.plan}
										{subscription.plan === 'annual' ? 'Annual' : 'Monthly'}
									{/if}
									{#if periodEndText}
										{subscription.plan ? ' · ' : ''}{subscription.cancel_at_period_end
											? `Cancels ${periodEndText}`
											: `Renews ${periodEndText}`}
									{/if}
								</span>
							</div>
						{/if}
						{#if subscription.status === 'past_due'}
							<p class="fp-help m-0 mt-1">
								Your most recent invoice payment failed. Update your payment method in Stripe
								Customer Portal to restore server-side solving immediately.
							</p>
						{/if}
					</div>
				{/if}
			</div>

			<div class="fp-section-stack gap-2">
				{#if !isHosted && appSession.loaded}
					<div class="fp-alert fp-alert-ok" role="status">
						This instance is running in <strong>selfhost</strong> mode — full solver access is already
						unlocked with no subscription required.
					</div>
				{:else if !auth?.authenticated}
					{#if googleEnabled}
						<!-- eslint-disable svelte/no-navigation-without-resolve -->
						<a
							class="fp-btn fp-btn-primary w-full"
							rel="external"
							data-sveltekit-reload
							href={googleAuthStartUrl('/pricing')}
						>
							Continue with Google to Subscribe
						</a>
						<!-- eslint-enable svelte/no-navigation-without-resolve -->
					{:else}
						<button
							type="button"
							class="fp-btn fp-btn-secondary w-full"
							onclick={() => appSession.openSignIn()}
						>
							Sign In
						</button>
					{/if}
				{:else if isOwner}
					<div class="fp-btn-row">
						<a class="fp-btn fp-btn-primary" href={setupHref}>Open Custom Spot Setup</a>
						<span class="fp-help">Super Admin accounts bypass subscriptions automatically.</span>
					</div>
				{:else if appSession.canSolve}
					<div class="fp-btn-row">
						<a class="fp-btn fp-btn-primary" href={setupHref}>Solve a Custom Spot</a>
						{#if subscription?.has_billing_portal}
							<button
								type="button"
								class="fp-btn fp-btn-secondary"
								data-testid="pricing-manage-billing"
								disabled={busyAction !== null}
								onclick={handlePortal}
							>
								{busyAction === 'portal' ? 'Opening Portal…' : 'Manage Billing'}
							</button>
						{/if}
					</div>
				{:else}
					<div class="fp-btn-row">
						{#if billingEnabled && (hasMonthly || hasAnnual)}
							<button
								type="button"
								class="fp-btn fp-btn-primary"
								data-testid="pricing-upgrade-btn"
								disabled={busyAction !== null}
								onclick={handleCheckout}
							>
								{busyAction === 'checkout'
									? 'Redirecting to Stripe…'
									: `Upgrade (${selectedInterval === 'annual' ? 'Annual' : 'Monthly'})`}
							</button>
						{:else}
							<div class="fp-alert fp-alert-warn w-full" role="status">
								Stripe checkout is not activated on this server yet. Live subscription checkout will
								open once billing plans are enabled.
							</div>
						{/if}
						{#if subscription?.has_billing_portal}
							<button
								type="button"
								class="fp-btn fp-btn-secondary"
								data-testid="pricing-manage-billing"
								disabled={busyAction !== null}
								onclick={handlePortal}
							>
								{busyAction === 'portal' ? 'Opening Portal…' : 'Manage Billing'}
							</button>
						{/if}
					</div>
				{/if}
			</div>
		</article>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Detailed feature comparison">
		<h2 class="fp-h2 mb-0">Feature Comparison</h2>
		<div class="overflow-x-auto">
			<table class="fp-compare-table">
				<thead>
					<tr>
						<th scope="col">Capability</th>
						<th scope="col">Self-Host Free (MIT)</th>
						<th scope="col">FeltPrep Hosted Pro</th>
					</tr>
				</thead>
				<tbody>
					<tr>
						<td>Curated pre-solved examples (River, Turn, Flop)</td>
						<td>Included</td>
						<td>Public — no login needed</td>
					</tr>
					<tr>
						<td>Custom heads-up postflop solving + Tournament ICM</td>
						<td>Unlimited on your hardware</td>
						<td>Included on feltprep.com</td>
					</tr>
					<tr>
						<td>Convergence verification</td>
						<td>Measured best-response (chipEV / NashConv)</td>
						<td>Measured best-response (chipEV / NashConv)</td>
					</tr>
					<tr>
						<td>Saved solution library (<code>.fpsol</code> + JSON v1/v2/v3)</td>
						<td>Local PostgreSQL 18 + disk</td>
						<td>Private cloud library ({appSession.config?.limits.user_storage_mb ?? 1024} MiB)</td>
					</tr>
					<tr>
						<td>Sign-in method</td>
						<td>None required (<code>selfhost</code>)</td>
						<td>Sign in with Google only</td>
					</tr>
					<tr>
						<td>Ads, trackers, third-party CDNs</td>
						<td>Zero</td>
						<td>Zero</td>
					</tr>
				</tbody>
			</table>
		</div>
	</section>
</div>
