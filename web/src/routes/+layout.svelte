<script lang="ts">
	import { onMount, type Snippet } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { iconAssetPath } from '#lib/art/manifest.ts';
	import SignInSheet from '#lib/components/SignInSheet.svelte';
	import { appSession } from '#lib/solver/session.svelte.ts';
	import '../styles/theme.css';
	import '../styles/kit.css';

	let { children }: { children: Snippet } = $props();

	const homeHref = resolve('/');
	const setupHref = resolve('/setup');
	const compareHref = resolve('/compare');
	const reportsHref = resolve('/reports');
	const trainHref = resolve('/train');
	const libraryHref = resolve('/library');
	const pricingHref = resolve('/pricing');
	const styleHref = resolve('/style');
	const aboutHref = resolve('/about');
	const methodologyHref = resolve('/methodology');
	const selfHostHref = resolve('/self-host');
	const privacyHref = resolve('/privacy');
	const termsHref = resolve('/terms');
	const logoSrc = iconAssetPath('logo');

	onMount(() => {
		void appSession.ensureLoaded();
	});

	const isWideRoute = $derived(
		page.url.pathname === '/' ||
			page.url.pathname.startsWith('/setup') ||
			page.url.pathname.startsWith('/compare') ||
			page.url.pathname.startsWith('/reports') ||
			page.url.pathname.startsWith('/train')
	);
	const pillStatus = $derived.by(() => {
		if (appSession.isOwner) return { label: 'Super Admin', cls: '' };
		const st = appSession.auth?.subscription?.status;
		if (st === 'active') return { label: 'Pro', cls: '' };
		if (st === 'trialing') return { label: 'Trial', cls: '' };
		if (st === 'past_due') return { label: 'Past Due', cls: 'fp-tier-badge-danger' };
		if (st === 'canceled') return { label: 'Canceled', cls: 'fp-tier-badge-warn' };
		return { label: 'Free', cls: 'fp-tier-badge-warn' };
	});
</script>

<a class="fp-skip-link" href="#main-content">Skip to main content</a>

<header class="fp-header">
	<a class="fp-brand" href={homeHref}>
		<img src={logoSrc} alt="" width="28" height="28" />
		<span>FeltPrep</span>
	</a>

	<div class="fp-header-right">
		<nav class="fp-nav" aria-label="Primary navigation">
			<a
				class="fp-nav-link"
				href={homeHref}
				aria-current={page.url.pathname === '/' ? 'page' : undefined}
			>
				Workbench
			</a>
			<a
				class="fp-nav-link"
				href={setupHref}
				aria-current={page.url.pathname.startsWith('/setup') ? 'page' : undefined}
			>
				New Spot
			</a>
			<a
				class="fp-nav-link"
				href={compareHref}
				aria-current={page.url.pathname.startsWith('/compare') ? 'page' : undefined}
			>
				Compare
			</a>
			<a
				class="fp-nav-link"
				href={reportsHref}
				aria-current={page.url.pathname.startsWith('/reports') ? 'page' : undefined}
			>
				Reports
			</a>
			<a
				class="fp-nav-link"
				href={trainHref}
				aria-current={page.url.pathname.startsWith('/train') ? 'page' : undefined}
			>
				Train
			</a>
			<a
				class="fp-nav-link"
				href={libraryHref}
				aria-current={page.url.pathname.startsWith('/library') ? 'page' : undefined}
			>
				Library
			</a>
			<a
				class="fp-nav-link"
				href={pricingHref}
				aria-current={page.url.pathname.startsWith('/pricing') ? 'page' : undefined}
			>
				Pricing
			</a>
			<a
				class="fp-nav-link"
				href={styleHref}
				aria-current={page.url.pathname.startsWith('/style') ? 'page' : undefined}
			>
				Design Kit
			</a>
		</nav>

		{#if appSession.isHosted}
			{#if appSession.auth?.authenticated && appSession.auth.user}
				<button
					type="button"
					class="fp-account-pill"
					data-testid="account-pill"
					onclick={() => appSession.openSignIn()}
					title="Open account and subscription status"
				>
					<span>{appSession.auth.user.email}</span>
					<span
						class="fp-tier-badge {pillStatus.cls}"
						title={appSession.isOwner ? 'Super Admin — full site access' : undefined}
					>
						{pillStatus.label}
					</span>
				</button>
			{:else}
				<button
					type="button"
					class="fp-btn fp-btn-primary fp-btn-sm"
					onclick={() => appSession.openSignIn()}
				>
					Sign In
				</button>
			{/if}
		{:else if appSession.loaded}
			<span class="fp-badge-subtle" title="Self-hosted MIT mode — zero subscription wall">
				Self-Host
			</span>
		{/if}
	</div>
</header>

<main id="main-content" class={isWideRoute ? 'fp-container-wide' : 'fp-container'}>
	{@render children()}
</main>

<footer class="fp-footer">
	<div class="fp-footer-inner">
		<p class="fp-footer-brand">
			FeltPrep · MIT open-source postflop GTO solver · Measured best-response exploitability · Zero
			trackers
		</p>
		<nav class="fp-footer-nav" aria-label="Footer navigation">
			<a
				class="fp-footer-link"
				href={aboutHref}
				aria-current={page.url.pathname.startsWith('/about') ? 'page' : undefined}
			>
				About
			</a>
			<a
				class="fp-footer-link"
				href={methodologyHref}
				aria-current={page.url.pathname.startsWith('/methodology') ? 'page' : undefined}
			>
				Methodology
			</a>
			<a
				class="fp-footer-link"
				href={selfHostHref}
				aria-current={page.url.pathname.startsWith('/self-host') ? 'page' : undefined}
			>
				Self-Host
			</a>
			<a
				class="fp-footer-link"
				href={pricingHref}
				aria-current={page.url.pathname.startsWith('/pricing') ? 'page' : undefined}
			>
				Pricing
			</a>
			<a
				class="fp-footer-link"
				href={privacyHref}
				aria-current={page.url.pathname.startsWith('/privacy') ? 'page' : undefined}
			>
				Privacy
			</a>
			<a
				class="fp-footer-link"
				href={termsHref}
				aria-current={page.url.pathname.startsWith('/terms') ? 'page' : undefined}
			>
				Terms
			</a>
			<!-- eslint-disable svelte/no-navigation-without-resolve -->
			<a class="fp-footer-link" href="/third-party-notices.txt" rel="external">
				Third-Party Notices
			</a>
			<!-- eslint-enable svelte/no-navigation-without-resolve -->
			<a
				class="fp-footer-link"
				href="https://github.com/dunamismax/feltprep"
				rel="noopener noreferrer"
				target="_blank"
			>
				GitHub
			</a>
		</nav>
	</div>
</footer>

<SignInSheet />
