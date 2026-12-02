<script lang="ts">
	import { page } from '$app/state';
	import {
		ApiClientError,
		getAdminOverview,
		googleAuthStartUrl,
		updateAdminUserAccess
	} from '#lib/solver/api.ts';
	import type { AdminOverviewResponse } from '#lib/solver/api-types.ts';
	import { formatBytes } from '#lib/solver/grid.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	let busy = $state(false);
	let errorMsg = $state<string | null>(null);
	let adminOverview = $state<AdminOverviewResponse | null>(null);
	let adminLoading = $state(false);
	let adminBusyUserId = $state<string | null>(null);

	const googleEnabled = $derived(Boolean(appSession.config?.auth.providers.includes('google')));
	const currentPath = $derived(page.url.pathname + page.url.search);
	const auth = $derived(appSession.auth);
	const isOwner = $derived(appSession.isOwner);
	const storagePct = $derived.by(() => {
		const s = auth?.storage;
		if (!s || s.unlimited || s.quota_bytes <= 0) return 0;
		return Math.min(100, (s.total_bytes / s.quota_bytes) * 100);
	});

	$effect(() => {
		if (appSession.signInOpen && auth?.authenticated && isOwner) {
			void loadAdminOverview();
		} else if (!appSession.signInOpen) {
			adminOverview = null;
			errorMsg = null;
		}
	});

	async function loadAdminOverview(): Promise<void> {
		adminLoading = true;
		try {
			adminOverview = await getAdminOverview();
		} catch (err) {
			errorMsg = err instanceof Error ? err.message : 'Unable to load super-admin overview.';
		} finally {
			adminLoading = false;
		}
	}

	async function handleToggleUserAccess(userId: string, currentlyActive: boolean): Promise<void> {
		adminBusyUserId = userId;
		errorMsg = null;
		try {
			const updated = await updateAdminUserAccess(userId, {
				subscription_status: currentlyActive ? 'none' : 'active'
			});
			if (adminOverview) {
				adminOverview = {
					...adminOverview,
					users: adminOverview.users.map((u) => (u.id === userId ? updated : u)),
					active_subscriptions: adminOverview.users.reduce((acc, u) => {
						const st = u.id === userId ? updated.subscription_status : u.subscription_status;
						return acc + (st === 'active' || st === 'trialing' ? 1 : 0);
					}, 0)
				};
			}
		} catch (err) {
			errorMsg =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to update user access.';
		} finally {
			adminBusyUserId = null;
		}
	}

	function handleClose(): void {
		errorMsg = null;
		appSession.closeSignIn();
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
			class="fp-modal {isOwner ? 'fp-modal-wide' : ''}"
			role="dialog"
			aria-modal="true"
			aria-label={auth?.authenticated ? 'Account and subscription status' : 'Sign in with Google'}
		>
			<div class="fp-modal-head">
				<div>
					<p class="fp-kicker">
						{auth?.authenticated
							? isOwner
								? 'FeltPrep Super Admin'
								: 'FeltPrep Account'
							: 'Sign in with Google'}
					</p>
					<h2 class="fp-h2 mb-0">
						{auth?.authenticated
							? auth.user?.display_name || auth.user?.email
							: 'Sign in to FeltPrep'}
					</h2>
				</div>
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={handleClose}>
					Close
				</button>
			</div>

			{#if appSession.signInReason}
				<div class="fp-alert fp-alert-warn mb-3" role="status">{appSession.signInReason}</div>
			{/if}

			{#if errorMsg}
				<div class="fp-alert fp-alert-error mb-3" role="alert">{errorMsg}</div>
			{/if}

			{#if auth?.authenticated && auth.user}
				<div class="fp-section-stack gap-3">
					<div class="fp-subpanel fp-section-stack gap-2">
						<div class="flex items-center justify-between gap-2">
							<span class="fp-label">Google Account</span>
							<span class="fp-mono text-sm">{auth.user.email}</span>
						</div>
						<div class="flex items-center justify-between gap-2">
							<span class="fp-label">Access Tier</span>
							<span class="fp-tier-badge {auth.can_solve ? '' : 'fp-tier-badge-warn'}">
								{#if isOwner}
									Super Admin · Full Access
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
										{#if auth.storage.unlimited}
											{formatBytes(auth.storage.total_bytes)} used · Unlimited
										{:else}
											{formatBytes(auth.storage.total_bytes)} / {formatBytes(
												auth.storage.quota_bytes
											)}
										{/if}
									</span>
								</div>
								{#if !auth.storage.unlimited}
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
								{/if}
							</div>
						{/if}
					</div>

					{#if isOwner}
						<div class="fp-subpanel fp-section-stack gap-2" data-testid="admin-overview">
							<div class="flex items-center justify-between gap-2">
								<span class="fp-label">Site Super-Admin Overview</span>
								<button
									type="button"
									class="fp-btn fp-btn-ghost fp-btn-sm"
									disabled={adminLoading}
									onclick={() => void loadAdminOverview()}
								>
									{adminLoading ? 'Refreshing…' : 'Refresh'}
								</button>
							</div>
							{#if adminOverview}
								<div class="fp-admin-stats">
									<div class="fp-admin-stat">
										<span class="fp-help">Accounts</span>
										<strong class="num">{adminOverview.total_users}</strong>
									</div>
									<div class="fp-admin-stat">
										<span class="fp-help">Active Subs</span>
										<strong class="num">{adminOverview.active_subscriptions}</strong>
									</div>
									<div class="fp-admin-stat">
										<span class="fp-help">Saved Spots</span>
										<strong class="num">{adminOverview.private_solutions}</strong>
									</div>
									<div class="fp-admin-stat">
										<span class="fp-help">Archive Disk</span>
										<strong class="num">
											{formatBytes(
												adminOverview.total_solution_bytes + adminOverview.total_checkpoint_bytes
											)}
										</strong>
									</div>
								</div>

								{#if adminOverview.users.length > 0}
									<div class="fp-admin-user-list">
										{#each adminOverview.users as u (u.id)}
											<div class="fp-admin-user-row">
												<div class="min-w-0">
													<div class="fp-mono text-xs truncate">{u.email}</div>
													<div class="fp-help num">
														{u.role === 'owner' ? 'Super Admin' : u.subscription_status} ·
														{u.solution_count} spots · {formatBytes(u.storage_bytes)}
													</div>
												</div>
												{#if u.role !== 'owner'}
													{@const hasAccess =
														u.subscription_status === 'active' ||
														u.subscription_status === 'trialing'}
													<button
														type="button"
														class="fp-btn fp-btn-secondary fp-btn-sm"
														disabled={adminBusyUserId === u.id}
														onclick={() => void handleToggleUserAccess(u.id, hasAccess)}
													>
														{hasAccess ? 'Revoke Access' : 'Grant Access'}
													</button>
												{/if}
											</div>
										{/each}
									</div>
								{/if}
							{:else if adminLoading}
								<p class="fp-help m-0">Loading live server metrics…</p>
							{/if}
						</div>
					{/if}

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
					<p class="fp-help m-0">
						Curated pre-solved examples are open to everyone. Sign in with your Google account to
						run custom server solves and save your private study library on feltprep.com.
					</p>

					{#if googleEnabled}
						<!-- eslint-disable svelte/no-navigation-without-resolve -->
						<a
							class="fp-btn fp-btn-primary fp-google-btn w-full"
							rel="external"
							data-sveltekit-reload
							href={googleAuthStartUrl(currentPath || '/')}
						>
							<svg
								class="fp-google-icon"
								viewBox="0 0 24 24"
								width="18"
								height="18"
								aria-hidden="true"
							>
								<path
									fill="#ffffff"
									d="M21.8 12.23c0-.72-.06-1.41-.18-2.08H12v3.94h5.49a4.7 4.7 0 0 1-2.04 3.08v2.56h3.3c1.93-1.78 3.05-4.4 3.05-7.5Z"
								/>
								<path
									fill="#d1fae5"
									d="M12 22c2.76 0 5.07-.91 6.75-2.47l-3.3-2.56c-.91.61-2.08.98-3.45.98-2.65 0-4.9-1.79-5.7-4.2H2.89v2.64A10.2 10.2 0 0 0 12 22Z"
								/>
								<path
									fill="#a7f3d0"
									d="M6.3 13.75a6.12 6.12 0 0 1 0-3.5V7.61H2.89a10.2 10.2 0 0 0 0 8.78l3.41-2.64Z"
								/>
								<path
									fill="#ffffff"
									d="M12 6.05c1.5 0 2.85.52 3.91 1.53l2.93-2.93C17.06 2.99 14.76 2 12 2A10.2 10.2 0 0 0 2.89 7.61l3.41 2.64c.8-2.41 3.05-4.2 5.7-4.2Z"
								/>
							</svg>
							<span>Continue with Google</span>
						</a>
						<!-- eslint-enable svelte/no-navigation-without-resolve -->
					{:else}
						<div class="fp-alert fp-alert-warn" role="status">
							Sign in with Google is not configured on this server yet. Set
							<code>FELTPREP_GOOGLE_CLIENT_ID</code> and <code>FELTPREP_GOOGLE_CLIENT_SECRET</code>
							in the server environment.
						</div>
					{/if}

					<p class="fp-help m-0">
						Prefer self-hosting? FeltPrep is MIT-licensed and runs freely on your own hardware in
						<code>selfhost</code> mode with zero sign-in wall.
					</p>
				</div>
			{/if}
		</div>
	</div>
{/if}
