<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { ApiClientError, verifyEmailLogin } from '#lib/solver/api.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	let phase = $state<'verifying' | 'ok' | 'error'>('verifying');
	let errorMessage = $state<string | null>(null);

	const homeHref = resolve('/');

	function safeNext(raw: string | null): string {
		if (!raw) return homeHref;
		const trimmed = raw.trim();
		if (trimmed.startsWith('/') && !trimmed.startsWith('//') && !trimmed.includes('\\')) {
			return trimmed;
		}
		return homeHref;
	}

	onMount(() => {
		const sp = new URLSearchParams(window.location.search);
		const token = sp.get('token')?.trim();
		const nextPath = safeNext(sp.get('next'));
		if (!token) {
			phase = 'error';
			errorMessage = 'Sign-in link is missing its token. Request a fresh email sign-in link.';
			return;
		}

		void verifyEmailLogin({ token })
			.then((me) => {
				appSession.setAuth(me);
				phase = 'ok';
				// eslint-disable-next-line svelte/no-navigation-without-resolve
				void goto(nextPath, { replace: true });
			})
			.catch((err) => {
				phase = 'error';
				errorMessage =
					err instanceof ApiClientError
						? err.message
						: err instanceof Error
							? err.message
							: 'Sign-in link is invalid or expired.';
			});
	});
</script>

<svelte:head>
	<title>Verify Sign-In — FeltPrep</title>
</svelte:head>

<section class="fp-panel max-w-lg mx-auto" aria-label="Email magic-link verification">
	<p class="fp-kicker">Passwordless Sign-In</p>
	{#if phase === 'verifying'}
		<h1 class="fp-h1">Verifying sign-in link…</h1>
		<p class="fp-lead">Confirming your single-use sign-in token with FeltPrep.</p>
	{:else if phase === 'ok'}
		<h1 class="fp-h1">Signed in</h1>
		<p class="fp-lead">Redirecting you back to the studio…</p>
	{:else}
		<h1 class="fp-h1">Sign-in link expired</h1>
		<p class="fp-lead">{errorMessage}</p>
		<div class="fp-btn-row mt-4">
			<button type="button" class="fp-btn fp-btn-primary" onclick={() => appSession.openSignIn()}>
				Request a New Code
			</button>
			<a class="fp-btn fp-btn-secondary" href={homeHref}>Back to Workbench</a>
		</div>
	{/if}
</section>
