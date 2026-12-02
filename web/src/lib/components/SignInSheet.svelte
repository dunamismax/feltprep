<script lang="ts">
	import { page } from '$app/state';
	import {
		ApiClientError,
		googleAuthStartUrl,
		startEmailLogin,
		verifyEmailLogin
	} from '#lib/solver/api.ts';
	import { formatBytes } from '#lib/solver/grid.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	let email = $state('');
	let code = $state('');
	let step = $state<'email' | 'code'>('email');
	let busy = $state(false);
	let errorMsg = $state<string | null>(null);
	let infoMsg = $state<string | null>(null);

	const googleEnabled = $derived(Boolean(appSession.config?.auth.providers.includes('google')));
	const currentPath = $derived(page.url.pathname + page.url.search);
	const auth = $derived(appSession.auth);
	const storagePct = $derived.by(() => {
		const s = auth?.storage;
		if (!s || s.quota_bytes <= 0) return 0;
		return Math.min(100, (s.total_bytes / s.quota_bytes) * 100);
	});

	function resetForm(): void {
		step = 'email';
		code = '';
		errorMsg = null;
		infoMsg = null;
	}

	function handleClose(): void {
		resetForm();
		appSession.closeSignIn();
	}

	async function handleSendCode(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		errorMsg = null;
		infoMsg = null;
		busy = true;
		try {
			const res = await startEmailLogin({ email: email.trim(), next: currentPath || '/' });
			infoMsg = res.message;
			step = 'code';
		} catch (err) {
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Could not send sign-in code.';
		} finally {
			busy = false;
		}
	}

	async function handleVerifyCode(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		errorMsg = null;
		busy = true;
		try {
			const me = await verifyEmailLogin({ email: email.trim(), code: code.trim() });
			appSession.setAuth(me);
			resetForm();
			appSession.closeSignIn();
		} catch (err) {
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Invalid or expired code.';
		} finally {
			busy = false;
		}
	}

	async function handleSignOut(): Promise<void> {
		busy = true;
		errorMsg = null;
		try {
			await appSession.signOut();
			handleClose();
		} catch (err) {
			errorMsg = err instanceof Error ? err.message : 'Sign-out failed.';
		} finally {
			busy = false;
		}
	}

	function handleKeydown(ev: KeyboardEvent): void {
		if (appSession.signInOpen && ev.key === 'Escape') {
			ev.preventDefault();
			handleClose();
		}
	}
</script>

<svelte:window onkeydown={handleKeydown} />

{#if appSession.signInOpen}
	<div class="fp-modal-backdrop" role="presentation">
		<div
			class="fp-modal"
			role="dialog"
			aria-modal="true"
			aria-label={auth?.authenticated ? 'Account and subscription status' : 'Sign in to FeltPrep'}
		>
			<div class="fp-modal-head">
				<div>
					<p class="fp-kicker">
						{auth?.authenticated ? 'FeltPrep Account' : 'Passwordless Sign-In'}
					</p>
					<h2 class="fp-h2 mb-0">
						{auth?.authenticated
							? auth.user?.display_name || auth.user?.email
							: 'Sign in to FeltPrep'}
					</h2>
				</div>
				<button
					type="button"
					class="fp-btn fp-btn-ghost fp-btn-sm"
					onclick={handleClose}
					aria-label="Close account dialog"
				>
					Close
				</button>
			</div>

			{#if appSession.signInReason}
				<div class="fp-alert fp-alert-warn mb-3" role="status">{appSession.signInReason}</div>
			{/if}

			{#if errorMsg}
				<div class="fp-alert fp-alert-error mb-3" role="alert">{errorMsg}</div>
			{/if}

			{#if infoMsg}
				<div class="fp-alert fp-alert-ok mb-3" role="status">{infoMsg}</div>
			{/if}

			{#if auth?.authenticated && auth.user}
				<div class="fp-section-stack gap-3">
					<div class="fp-subpanel fp-section-stack gap-2">
						<div class="flex items-center justify-between gap-2">
							<span class="fp-label">Email</span>
							<span class="fp-mono text-sm">{auth.user.email}</span>
						</div>
						<div class="flex items-center justify-between gap-2">
							<span class="fp-label">Access Tier</span>
							<span class="fp-tier-badge {auth.can_solve ? '' : 'fp-tier-badge-warn'}">
								{#if auth.user.role === 'owner'}
									Owner · Full Access
								{:else if auth.subscription?.status === 'active'}
									Subscribed · Active
								{:else if auth.subscription?.status === 'trialing'}
									Subscribed · Trial
								{:else}
									Free · Read Examples Only
								{/if}
							</span>
						</div>
						{#if auth.storage}
							<div class="fp-section-stack gap-1">
								<div class="flex items-center justify-between gap-2">
									<span class="fp-label">Private Library Storage</span>
									<span class="fp-help num">
										{formatBytes(auth.storage.total_bytes)} / {formatBytes(
											auth.storage.quota_bytes
										)}
									</span>
								</div>
								<svg
									class="fp-combo-bar-svg"
									viewBox="0 0 100 8"
									preserveAspectRatio="none"
									role="img"
									aria-label={`Storage used ${storagePct.toFixed(0)} percent`}
								>
									<rect x="0" y="0" width="100" height="8" fill="#10141b" />
									<rect x="0" y="0" width={storagePct} height="8" fill="#10b981" />
								</svg>
							</div>
						{/if}
					</div>

					{#if !auth.can_solve}
						<div class="fp-alert fp-alert-warn">
							<strong>Subscription required for hosted solves.</strong>
							<p class="m-0 mt-1 text-sm">
								Browsing curated examples is always open. Paid subscriptions unlock server-side
								solving and private libraries on feltprep.com — or clone and self-host free under
								the MIT License.
							</p>
						</div>
					{/if}

					<div class="fp-btn-row justify-end">
						<button
							type="button"
							class="fp-btn fp-btn-danger fp-btn-sm"
							disabled={busy}
							onclick={handleSignOut}
						>
							{busy ? 'Signing out…' : 'Sign Out'}
						</button>
					</div>
				</div>
			{:else}
				<div class="fp-section-stack gap-3">
					{#if googleEnabled}
						<!-- eslint-disable svelte/no-navigation-without-resolve -->
						<a
							class="fp-btn fp-btn-secondary w-full"
							rel="external"
							data-sveltekit-reload
							href={googleAuthStartUrl(currentPath || '/')}
						>
							Continue with Google
						</a>
						<!-- eslint-enable svelte/no-navigation-without-resolve -->
						<div class="fp-divider">or continue with email</div>
					{/if}

					{#if step === 'email'}
						<form class="fp-section-stack gap-3" onsubmit={handleSendCode}>
							<div class="fp-field">
								<label class="fp-label" for="signin-email">Email Address</label>
								<input
									id="signin-email"
									type="email"
									class="fp-input"
									bind:value={email}
									placeholder="you@example.com"
									autocomplete="email"
									required
								/>
								<span class="fp-help">
									We send a 6-digit one-time code and a one-click sign-in link (expires in 10 min).
								</span>
							</div>
							<button type="submit" class="fp-btn fp-btn-primary w-full" disabled={busy}>
								{busy ? 'Sending code…' : 'Continue with Email'}
							</button>
						</form>
					{:else}
						<form class="fp-section-stack gap-3" onsubmit={handleVerifyCode}>
							<div class="fp-field">
								<label class="fp-label" for="signin-otp">6-Digit Sign-In Code for {email}</label>
								<input
									id="signin-otp"
									type="text"
									inputmode="numeric"
									pattern={'[0-9]{6}'}
									maxlength="6"
									class="fp-input fp-mono num"
									bind:value={code}
									placeholder="123456"
									autocomplete="one-time-code"
									required
								/>
							</div>
							<div class="fp-btn-row">
								<button type="submit" class="fp-btn fp-btn-primary flex-1" disabled={busy}>
									{busy ? 'Verifying…' : 'Verify Code & Sign In'}
								</button>
								<button
									type="button"
									class="fp-btn fp-btn-ghost fp-btn-sm"
									disabled={busy}
									onclick={() => {
										step = 'email';
										code = '';
										errorMsg = null;
									}}
								>
									Change Email
								</button>
							</div>
						</form>
					{/if}

					<p class="fp-help m-0">
						Prefer self-hosting? FeltPrep is MIT-licensed and runs freely on your own hardware in
						<code>selfhost</code> mode.
					</p>
				</div>
			{/if}
		</div>
	</div>
{/if}
