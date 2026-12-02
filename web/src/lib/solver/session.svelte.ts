/**
 * Shared Svelte 5 reactive app session store: server config, authentication / entitlement
 * status, Sign-in modal visibility, and pending SolveConfig draft for "Edit & Re-solve".
 */

import { getAuthMe, getConfig, logout } from './api.ts';
import type { AuthMeResponse, ConfigResponse, SolveConfig, StorageMode } from './api-types.ts';

export interface SetupDraft {
	config: SolveConfig;
	storage?: StorageMode;
	sourceTitle?: string;
	originSpotFingerprint?: string;
	parentSolutionId?: string;
	compareWithSolutionId?: string;
}

class AppSessionStore {
	config = $state<ConfigResponse | null>(null);
	auth = $state<AuthMeResponse | null>(null);
	loaded = $state(false);
	loading = $state(false);
	loadError = $state<string | null>(null);
	signInOpen = $state(false);
	signInReason = $state<string | null>(null);
	setupDraft = $state<SetupDraft | null>(null);

	private inflight: Promise<void> | null = null;

	get isHosted(): boolean {
		return (this.auth?.mode ?? this.config?.mode) === 'hosted';
	}

	get isOwner(): boolean {
		return Boolean(this.auth?.is_owner || this.auth?.user?.role === 'owner');
	}

	get canSolve(): boolean {
		if (!this.auth) {
			return this.config ? !this.config.auth.required_for_solve : true;
		}
		return this.auth.can_solve;
	}

	get billingEnabled(): boolean {
		return Boolean(this.config?.billing?.enabled);
	}

	get hasBillingPortal(): boolean {
		return Boolean(this.auth?.subscription?.has_billing_portal);
	}

	async ensureLoaded(): Promise<void> {
		if (this.loaded) return;
		return this.refresh();
	}

	async refresh(): Promise<void> {
		if (this.inflight) return this.inflight;
		this.loading = true;
		this.loadError = null;
		this.inflight = (async () => {
			try {
				const [cfg, me] = await Promise.all([getConfig(), getAuthMe()]);
				this.config = cfg;
				this.auth = me;
				this.loaded = true;
			} catch (err) {
				this.loadError = err instanceof Error ? err.message : 'Unable to reach FeltPrep server';
			} finally {
				this.loading = false;
				this.inflight = null;
			}
		})();
		return this.inflight;
	}

	setAuth(me: AuthMeResponse): void {
		this.auth = me;
		this.loaded = true;
	}

	openSignIn(reason?: string): void {
		this.signInReason = reason ?? null;
		this.signInOpen = true;
	}

	closeSignIn(): void {
		this.signInOpen = false;
		this.signInReason = null;
	}

	async signOut(): Promise<void> {
		await logout();
		await this.refresh();
	}

	stageSetupDraft(draft: SetupDraft): void {
		this.setupDraft = draft;
	}

	consumeSetupDraft(): SetupDraft | null {
		const d = this.setupDraft;
		this.setupDraft = null;
		return d;
	}
}

export const appSession = new AppSessionStore();
