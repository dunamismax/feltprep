<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import BoardPicker from '#lib/components/BoardPicker.svelte';
	import SolveProgressPanel from '#lib/components/SolveProgressPanel.svelte';
	import StudioRangeEditor from '#lib/components/StudioRangeEditor.svelte';
	import type { PreflopPreset } from '#lib/solver/presets.ts';
	import {
		ApiClientError,
		cancelSolveJob,
		getSolveJob,
		postPreflight,
		postSolve,
		subscribeJobEvents
	} from '#lib/solver/api.ts';
	import type {
		BetSizings,
		JobEvent,
		JobView,
		NodeLockConfig,
		PreflightResponse,
		SizingPreset,
		SolveConfig,
		StorageMode,
		StreetSizings,
		TournamentConfig
	} from '#lib/solver/api-types.ts';
	import { formatBytes, playerLabel, streetLabel } from '#lib/solver/grid.ts';
	import { buildChipEvCompanionConfig } from '#lib/solver/compare.ts';
	import { validateTournamentConfig } from '#lib/solver/icm.ts';
	import { computeSpotFingerprint } from '#lib/solver/locks.ts';
	import { parseRangePreview } from '#lib/solver/range.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	function clonePlain<T>(val: T): T {
		return JSON.parse(JSON.stringify($state.snapshot(val))) as T;
	}

	function defaultSizings(): BetSizings {
		const mk = (bet: number[], raise: number[], allin: boolean): StreetSizings => ({
			bet: { percents: [...bet], allin },
			raise: { percents: [...raise], allin },
			donk: { percents: [], allin: false }
		});
		const p = {
			flop: mk([33, 75], [60], false),
			turn: mk([75], [60], false),
			river: mk([75], [60], true)
		};
		return { oop: clonePlain(p), ip: clonePlain(p) };
	}

	let boardCards = $state<string[]>(['Qs', 'Jh', '2h', '8c']);
	let oopRange = $state('22+,A2s+,K4s+,Q5s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A8o+,K9o+,QTo+,J9o+');
	let ipRange = $state(
		'22+,A2s+,K2s+,Q2s+,J2s+,T3s+,95s+,85s+,74s+,64s+,53s+,43s,A5o+,K8o+,Q9o+,J9o+,T9o,98o'
	);
	let startingPot = $state(5.5);
	let effectiveStack = $state(97.5);
	let selectedSizingId = $state('standard');
	let sizings = $state<BetSizings>(defaultSizings());

	// Optional Rake
	let rakeEnabled = $state(false);
	let rakePercent = $state(5.0);
	let rakeCap = $state(3.0);

	// Optional Tournament ICM
	let icmEnabled = $state(false);
	let icmStacksText = $state('3000, 1500, 1500, 900, 600, 1100');
	let icmPayoutsText = $state('50, 30, 20');
	let icmOopSeat = $state(1);
	let icmIpSeat = $state(3);
	let autoChipEvCompanion = $state(true);

	// Advanced tree & solver parameters
	let allinThreshold = $state(67);
	let raiseCap = $state(4);
	let storageMode = $state<StorageMode>('f32');
	let targetExploitability = $state(0.25);
	let maxIterations = $state(300);
	let reportEvery = $state(10);

	// Preflight state
	let preflight = $state<PreflightResponse | null>(null);
	let preflightLoading = $state(false);
	let preflightError = $state<string | null>(null);
	let preflightTimer: ReturnType<typeof setTimeout> | null = null;
	let preflightAbort: AbortController | null = null;

	// Live solve runner state
	let activeJob = $state<JobView | null>(null);
	let submitting = $state(false);
	let cancelling = $state(false);
	let submitError = $state<string | null>(null);
	let draftNotice = $state<string | null>(null);
	let stagedLocks = $state<NodeLockConfig[]>([]);
	let locksOriginFingerprint = $state<string | null>(null);
	let parentSolutionId = $state<string | null>(null);
	let compareWithSolutionId = $state<string | null>(null);
	let compareSourceTitle = $state<string | null>(null);
	let companionPhase = $state<'idle' | 'solving-icm' | 'solving-chipev'>('idle');
	let completedIcmSolutionId = $state<string | null>(null);
	let pendingChipCompanionConfig: SolveConfig | null = null;
	let lastHandledJobId: string | null = null;
	let closeSse: (() => void) | null = null;
	let cancelPollTimer: ReturnType<typeof setInterval> | null = null;

	function stopCancelPoll(): void {
		if (cancelPollTimer) {
			clearInterval(cancelPollTimer);
			cancelPollTimer = null;
		}
	}

	const oopPreview = $derived(parseRangePreview(oopRange, boardCards));
	const ipPreview = $derived(parseRangePreview(ipRange, boardCards));

	function parseNumberList(raw: string): number[] | null {
		const parts = raw
			.split(',')
			.map((s) => s.trim())
			.filter(Boolean);
		if (parts.length === 0) return [];
		const nums: number[] = [];
		for (const p of parts) {
			const n = Number(p);
			if (!Number.isFinite(n)) return null;
			nums.push(n);
		}
		return nums;
	}

	const tournamentParse = $derived.by<{
		config: TournamentConfig | null;
		error: string | null;
	}>(() => {
		if (!icmEnabled) return { config: null, error: null };
		const stacks = parseNumberList(icmStacksText);
		const payouts = parseNumberList(icmPayoutsText);
		if (stacks === null)
			return { config: null, error: 'Tournament stacks must be comma-separated numbers.' };
		if (payouts === null)
			return { config: null, error: 'Tournament payouts must be comma-separated numbers.' };
		const t: TournamentConfig = {
			stacks,
			payouts,
			seats: [icmOopSeat, icmIpSeat]
		};
		const res = validateTournamentConfig(t, effectiveStack, rakeEnabled ? rakePercent : 0);
		return { config: res.ok ? t : null, error: res.error };
	});

	const clientValidationError = $derived.by<string | null>(() => {
		if (boardCards.length < 3 || boardCards.length > 5) {
			return 'Select 3 (Flop), 4 (Turn), or 5 (River) board cards.';
		}
		if (!oopPreview.ok) return `OOP range: ${oopPreview.error}`;
		if (!ipPreview.ok) return `IP range: ${ipPreview.error}`;
		if (!Number.isFinite(startingPot) || startingPot <= 0) {
			return 'Starting pot must be positive.';
		}
		if (!Number.isFinite(effectiveStack) || effectiveStack <= 0) {
			return 'Effective stack must be positive.';
		}
		if (rakeEnabled && icmEnabled) {
			return 'Tournament ICM pots cannot be raked; disable either Rake or ICM.';
		}
		if (rakeEnabled && (!Number.isFinite(rakePercent) || rakePercent < 0 || rakePercent > 100)) {
			return 'Rake percent must be between 0 and 100.';
		}
		if (icmEnabled && tournamentParse.error) {
			return tournamentParse.error;
		}
		return null;
	});

	function buildBaseSolveConfig(): SolveConfig {
		const cfg: SolveConfig = {
			board: boardCards.join(' '),
			oop_range: oopRange.trim(),
			ip_range: ipRange.trim(),
			starting_pot: Number(startingPot),
			effective_stack: Number(effectiveStack),
			allin_threshold: Number(allinThreshold),
			raise_cap: Math.max(0, Math.round(Number(raiseCap))),
			target_exploitability: Number(targetExploitability),
			max_iterations: Math.max(1, Math.round(Number(maxIterations))),
			sizings: clonePlain(sizings)
		};
		if (rakeEnabled && rakePercent > 0) {
			cfg.rake = { percent: Number(rakePercent), cap: Math.max(0, Number(rakeCap)) };
		}
		if (icmEnabled && tournamentParse.config) {
			cfg.tournament = tournamentParse.config;
		}
		return cfg;
	}

	const currentSpotFingerprint = $derived(computeSpotFingerprint(buildBaseSolveConfig()));
	const locksStale = $derived(
		stagedLocks.length > 0 &&
			locksOriginFingerprint !== null &&
			currentSpotFingerprint !== locksOriginFingerprint
	);

	function buildSolveConfig(): SolveConfig {
		const cfg = buildBaseSolveConfig();
		// Strict spot-fingerprint provenance (`ERRORS.md` #3): never silently apply stale locks.
		if (stagedLocks.length > 0 && !locksStale) {
			cfg.locks = clonePlain(stagedLocks);
		}
		return cfg;
	}

	const preflightKey = $derived(
		clientValidationError
			? null
			: JSON.stringify({
					config: buildSolveConfig(),
					storage: storageMode
				})
	);

	// Debounced server preflight whenever config is valid and caller can compute
	$effect(() => {
		const key = preflightKey;
		const canRun = appSession.canSolve;
		if (preflightTimer) clearTimeout(preflightTimer);
		preflightAbort?.abort();

		if (!key || !canRun) {
			preflight = null;
			preflightError = null;
			preflightLoading = false;
			return;
		}

		preflightLoading = true;
		preflightTimer = setTimeout(() => {
			const ac = new AbortController();
			preflightAbort = ac;
			const payload = JSON.parse(key) as { config: SolveConfig; storage: StorageMode };
			void postPreflight(payload, ac.signal)
				.then((res) => {
					if (ac.signal.aborted) return;
					preflight = res;
					preflightError = null;
					preflightLoading = false;
				})
				.catch((err) => {
					if (ac.signal.aborted) return;
					preflight = null;
					preflightLoading = false;
					if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
						preflightError = null;
					} else {
						preflightError = err instanceof Error ? err.message : 'Preflight failed.';
					}
				});
		}, 260);
	});

	function applyPreflopPreset(preset: PreflopPreset): void {
		oopRange = preset.oopRange;
		ipRange = preset.ipRange;
		startingPot = preset.startingPot;
		effectiveStack = preset.effectiveStack;
	}

	function applySizingPreset(preset: SizingPreset): void {
		selectedSizingId = preset.id;
		sizings = clonePlain(preset.sizings);
	}

	function syncIcmEffectiveStack(): void {
		const stacks = parseNumberList(icmStacksText);
		if (!stacks || stacks.length < 2) return;
		const s0 = stacks[icmOopSeat];
		const s1 = stacks[icmIpSeat];
		if (s0 !== undefined && s1 !== undefined && s0 > 0 && s1 > 0) {
			effectiveStack = Math.min(s0, s1);
		}
	}

	function updateStreetPercents(
		player: 'oop' | 'ip',
		street: 'flop' | 'turn' | 'river',
		kind: 'bet' | 'raise' | 'donk',
		raw: string
	): void {
		const nums = parseNumberList(raw);
		if (nums === null) return;
		selectedSizingId = 'custom';
		const next = clonePlain(sizings);
		next[player][street][kind].percents = nums.filter((n) => n > 0);
		sizings = next;
	}

	function updateStreetAllin(
		player: 'oop' | 'ip',
		street: 'flop' | 'turn' | 'river',
		kind: 'bet' | 'raise' | 'donk',
		checked: boolean
	): void {
		selectedSizingId = 'custom';
		const next = clonePlain(sizings);
		next[player][street][kind].allin = checked;
		sizings = next;
	}

	function openWorkbenchSolution(solutionId: string): void {
		const target = `${resolve('/')}?sol=${encodeURIComponent(solutionId)}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function openCompareSolutions(idA: string, idB: string): void {
		const target = `${resolve('/compare')}?a=${encodeURIComponent(idA)}&b=${encodeURIComponent(idB)}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function isTerminalStatus(status: JobView['status']): boolean {
		return status === 'completed' || status === 'cancelled' || status === 'failed';
	}

	async function handleJobCompleted(jobId: string, solutionId: string): Promise<void> {
		if (lastHandledJobId === jobId) return;
		lastHandledJobId = jobId;

		// Phase 1/2 -> Phase 2/2: ICM spot finished, now automatically solve the ChipEV twin!
		if (companionPhase === 'solving-icm' && pendingChipCompanionConfig) {
			completedIcmSolutionId = solutionId;
			const chipCfg = pendingChipCompanionConfig;
			pendingChipCompanionConfig = null;
			companionPhase = 'solving-chipev';
			closeSse?.();
			try {
				const chipJob = await postSolve({
					config: chipCfg,
					storage: storageMode,
					report_every: Math.max(1, Math.round(Number(reportEvery))),
					parent_solution_id: solutionId,
					title: `${chipCfg.board} · ChipEV Companion`
				});
				activeJob = chipJob;
				subscribeActiveJob(chipJob);
			} catch (err) {
				companionPhase = 'idle';
				submitError =
					err instanceof Error
						? `ICM solve saved, but ChipEV companion could not start: ${err.message}`
						: 'ICM solve saved, but ChipEV companion could not start.';
			}
			return;
		}

		// Phase 2/2 completed: land directly in ChipEV (A) vs ICM (B) Compare mode!
		if (companionPhase === 'solving-chipev' && completedIcmSolutionId) {
			const icmId = completedIcmSolutionId;
			companionPhase = 'idle';
			openCompareSolutions(solutionId, icmId);
			return;
		}

		// Compare Variant mode: land directly in Side-by-Side Compare (Original A vs Variant B)!
		if (compareWithSolutionId) {
			openCompareSolutions(compareWithSolutionId, solutionId);
			return;
		}

		openWorkbenchSolution(solutionId);
	}

	function subscribeActiveJob(job: JobView): void {
		closeSse?.();
		closeSse = subscribeJobEvents(job.events_url, {
			onSnapshot: (snapJob) => {
				const alreadyTerminal = activeJob && isTerminalStatus(activeJob.status);
				const incomingTerminal = isTerminalStatus(snapJob.status);
				if (alreadyTerminal && !incomingTerminal) return;
				activeJob = snapJob;
				if (incomingTerminal) cancelling = false;
				if (snapJob.status === 'completed' && snapJob.result?.solution_id) {
					void handleJobCompleted(snapJob.id, snapJob.result.solution_id);
				}
			},
			onEvent: applyJobEvent
		});
	}

	function applyJobEvent(ev: JobEvent): void {
		if (!activeJob) return;
		if (
			isTerminalStatus(activeJob.status) &&
			(ev.type === 'queued' || ev.type === 'started' || ev.type === 'progress')
		) {
			return;
		}
		if (ev.type === 'queued') {
			activeJob = { ...activeJob, status: 'queued', queue_position: ev.position };
		} else if (ev.type === 'started') {
			activeJob = {
				...activeJob,
				status: 'running',
				started_at: ev.started_at,
				queue_position: null
			};
		} else if (ev.type === 'progress') {
			const pt = {
				iteration: ev.iteration,
				elapsed_ms: ev.elapsed_ms,
				exploitability_chips: ev.exploitability_chips,
				exploitability_pct_of_pot: ev.exploitability_pct_of_pot,
				gain: ev.gain,
				root_evs: ev.root_evs
			};
			activeJob = {
				...activeJob,
				status: 'running',
				latest: pt,
				progress: [...activeJob.progress, pt]
			};
		} else if (ev.type === 'completed') {
			const jid = activeJob.id;
			activeJob = { ...activeJob, status: 'completed', result: ev.result };
			cancelling = false;
			stopCancelPoll();
			void handleJobCompleted(jid, ev.result.solution_id);
		} else if (ev.type === 'cancelled') {
			activeJob = { ...activeJob, status: 'cancelled', result: ev.result };
			cancelling = false;
			stopCancelPoll();
			if (companionPhase === 'solving-icm') {
				companionPhase = 'idle';
				pendingChipCompanionConfig = null;
			}
		} else if (ev.type === 'failed') {
			activeJob = { ...activeJob, status: 'failed', error: ev.error };
			cancelling = false;
			stopCancelPoll();
			companionPhase = 'idle';
			pendingChipCompanionConfig = null;
		}
	}

	async function handleStartSolve(): Promise<void> {
		submitError = null;
		if (clientValidationError) {
			submitError = clientValidationError;
			return;
		}
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to solve custom spots on feltprep.com.'
			);
			return;
		}
		if (preflight && !preflight.fits) {
			submitError = preflight.message;
			return;
		}

		submitting = true;
		cancelling = false;
		lastHandledJobId = null;
		completedIcmSolutionId = null;
		closeSse?.();
		try {
			const cfg = buildSolveConfig();
			const wantsIcmCompanion =
				Boolean(cfg.tournament) && autoChipEvCompanion && !compareWithSolutionId;
			if (wantsIcmCompanion) {
				companionPhase = 'solving-icm';
				pendingChipCompanionConfig = buildChipEvCompanionConfig(cfg);
			} else {
				companionPhase = 'idle';
				pendingChipCompanionConfig = null;
			}

			const linkedParent =
				compareWithSolutionId ?? (stagedLocks.length > 0 && !locksStale ? parentSolutionId : null);
			const customTitle =
				compareWithSolutionId && compareSourceTitle
					? `${compareSourceTitle.replace(/\s*\(Variant\)\s*$/i, '').trim()} (Variant)`
					: undefined;

			const job = await postSolve({
				config: cfg,
				storage: storageMode,
				report_every: Math.max(1, Math.round(Number(reportEvery))),
				parent_solution_id: linkedParent,
				title: customTitle
			});
			activeJob = job;
			subscribeActiveJob(job);
		} catch (err) {
			companionPhase = 'idle';
			pendingChipCompanionConfig = null;
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				submitError = err instanceof Error ? err.message : 'Unable to submit solve.';
			}
		} finally {
			submitting = false;
		}
	}

	async function handleCancelSolve(): Promise<void> {
		if (!activeJob) return;
		const jobId = activeJob.id;
		cancelling = true;
		submitError = null;
		try {
			const updated = await cancelSolveJob(jobId);
			activeJob = updated;
			if (isTerminalStatus(updated.status)) {
				cancelling = false;
				stopCancelPoll();
				closeSse?.();
			} else {
				stopCancelPoll();
				cancelPollTimer = setInterval(() => {
					void getSolveJob(jobId)
						.then((polled) => {
							if (isTerminalStatus(polled.status)) {
								activeJob = polled;
								cancelling = false;
								stopCancelPoll();
								closeSse?.();
							}
						})
						.catch(() => {});
				}, 500);
			}
		} catch (err) {
			cancelling = false;
			stopCancelPoll();
			submitError = err instanceof Error ? err.message : 'Unable to cancel solve.';
		}
	}

	onMount(() => {
		void appSession.ensureLoaded().then(() => {
			const draft = appSession.consumeSetupDraft();
			if (draft) {
				const c = draft.config;
				boardCards = c.board.trim().split(/\s+/).filter(Boolean);
				oopRange = c.oop_range;
				ipRange = c.ip_range;
				startingPot = c.starting_pot;
				effectiveStack = c.effective_stack;
				if (c.allin_threshold !== undefined) allinThreshold = c.allin_threshold;
				if (c.raise_cap !== undefined) raiseCap = c.raise_cap;
				if (c.target_exploitability !== undefined) targetExploitability = c.target_exploitability;
				if (c.max_iterations !== undefined) maxIterations = c.max_iterations;
				if (c.sizings) {
					sizings = clonePlain(c.sizings);
					selectedSizingId = 'custom';
				}
				if (c.rake && c.rake.percent > 0) {
					rakeEnabled = true;
					rakePercent = c.rake.percent;
					rakeCap = c.rake.cap;
				}
				if (c.tournament) {
					icmEnabled = true;
					icmStacksText = c.tournament.stacks.join(', ');
					icmPayoutsText = c.tournament.payouts.join(', ');
					icmOopSeat = c.tournament.seats[0];
					icmIpSeat = c.tournament.seats[1];
				}
				if (draft.storage) storageMode = draft.storage;
				if (c.locks && c.locks.length > 0) {
					stagedLocks = clonePlain(c.locks);
					locksOriginFingerprint = draft.originSpotFingerprint ?? computeSpotFingerprint(c);
				} else {
					stagedLocks = [];
					locksOriginFingerprint = null;
				}
				parentSolutionId = draft.parentSolutionId ?? null;
				compareWithSolutionId = draft.compareWithSolutionId ?? null;
				compareSourceTitle = draft.sourceTitle ?? null;
				if (draft.compareWithSolutionId && draft.sourceTitle) {
					draftNotice = `Compare Variant mode: tweaking "${draft.sourceTitle}". Edit OOP/IP ranges, bet sizings, rake, locks, or ICM — solving will land directly in Side-by-Side Compare.`;
				} else if (draft.sourceTitle) {
					draftNotice =
						stagedLocks.length > 0
							? `Loaded spot setup with ${stagedLocks.length} node lock(s) from "${draft.sourceTitle}". Editing board, ranges, pot, stacks, or sizings flags locks stale so they are never silently misapplied.`
							: `Loaded spot setup from "${draft.sourceTitle}". Edit any parameter and solve.`;
				}
			} else if (appSession.config?.presets.sizings.length) {
				const std =
					appSession.config.presets.sizings.find((p) => p.id === 'standard') ??
					appSession.config.presets.sizings[0];
				if (std) applySizingPreset(std);
			}
		});
	});

	onDestroy(() => {
		if (preflightTimer) clearTimeout(preflightTimer);
		preflightAbort?.abort();
		stopCancelPoll();
		closeSse?.();
	});

	const sizingPresets = $derived(appSession.config?.presets.sizings ?? []);
	const payoutPresets = $derived(appSession.config?.presets.payouts ?? []);
	const maxItersLimit = $derived(appSession.config?.limits.max_iterations ?? 5000);

	const playersMeta = [
		{ id: 'oop' as const, label: 'OOP' },
		{ id: 'ip' as const, label: 'IP' }
	];
	const streetsMeta = ['flop', 'turn', 'river'] as const;
</script>

<svelte:head>
	<title>New Spot Setup — FeltPrep</title>
</svelte:head>

<div class="fp-section-stack">
	<section class="fp-panel" aria-label="Custom spot setup header">
		<p class="fp-kicker">One-Screen Spot Builder · Server-Native Rust Engine</p>
		<h1 class="fp-h1">Custom Spot Setup</h1>
		<p class="fp-lead">
			Pick a flop, turn, or river board, configure ranges and bet sizings, verify exact memory
			preflight, and stream live measured exploitability from <code>feltprep-api</code>.
		</p>
		{#if draftNotice}
			<div
				class="fp-alert fp-alert-ok mt-3 flex flex-wrap items-center justify-between gap-2"
				role="status"
			>
				<span>{draftNotice}</span>
				{#if compareWithSolutionId}
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-sm"
						onclick={() => {
							compareWithSolutionId = null;
							compareSourceTitle = null;
							draftNotice = null;
						}}
					>
						Exit Compare Variant Mode
					</button>
				{/if}
			</div>
		{/if}
	</section>

	{#if stagedLocks.length > 0}
		<section
			class="fp-panel fp-section-stack gap-3"
			aria-label="Staged node locks and spot provenance"
		>
			<div class="flex flex-wrap items-center justify-between gap-2">
				<div class="flex flex-wrap items-center gap-2">
					<h2 class="fp-h2 mb-0">Staged Node Locks ({stagedLocks.length})</h2>
					{#if locksStale}
						<span class="fp-badge-lock-stale">Stale · Excluded</span>
					{:else}
						<span class="fp-badge-measured">Spot provenance verified</span>
					{/if}
				</div>
				<button
					type="button"
					class="fp-btn fp-btn-ghost fp-btn-sm"
					onclick={() => {
						stagedLocks = [];
						locksOriginFingerprint = null;
					}}
				>
					{locksStale ? 'Clear Stale Locks' : 'Clear All Locks'}
				</button>
			</div>

			{#if locksStale}
				<div class="fp-alert fp-alert-warn" role="alert">
					Spot parameters changed since these locks were captured. Stale locks are automatically
					excluded from solving so they cannot silently freeze the wrong strategy on a modified
					tree. Clear them or revert your spot edits to re-enable.
				</div>
			{/if}

			<div class="fp-pill-row">
				{#each stagedLocks as lock, lIdx (`${lock.line}-${lock.player}-${lIdx}`)}
					<div class="fp-lock-chip {locksStale ? 'fp-lock-chip-stale' : ''}">
						<span class="fp-lock-chip-jump">
							<strong>{playerLabel(lock.player)}</strong>
							<span class="fp-mono">{lock.line ? lock.line : 'root'}</span>
							{#if lock.freqs}
								<span class="fp-help num">
									· [{lock.freqs.map((f) => `${Math.round(f * 100)}%`).join(' / ')}]
								</span>
							{:else if lock.strategy}
								<span class="fp-help num">· per-combo lock ({lock.strategy.length} entries)</span>
							{/if}
						</span>
						<button
							type="button"
							class="fp-lock-chip-remove"
							aria-label={`Remove lock on ${lock.line || 'root'}`}
							onclick={() => {
								stagedLocks = stagedLocks.filter((_, i) => i !== lIdx);
								if (stagedLocks.length === 0) locksOriginFingerprint = null;
							}}
						>
							×
						</button>
					</div>
				{/each}
			</div>
		</section>
	{/if}

	{#if companionPhase !== 'idle' || completedIcmSolutionId}
		<div
			class="fp-alert fp-alert-ok flex flex-wrap items-center justify-between gap-2"
			role="status"
		>
			<span>
				{#if companionPhase === 'solving-icm'}
					<strong>Step 1 of 2 · Solving Tournament ICM equilibrium</strong> — ChipEV companion will run
					automatically next and open Side-by-Side Compare.
				{:else if companionPhase === 'solving-chipev'}
					<strong>Step 2 of 2 · Solving ChipEV companion</strong> — ICM solve complete; opening ChipEV
					vs ICM Compare automatically when finished.
				{:else if completedIcmSolutionId}
					<strong>ICM solve saved</strong> — open it directly in Workbench or retry the ChipEV companion.
				{/if}
			</span>
			{#if completedIcmSolutionId}
				<button
					type="button"
					class="fp-btn fp-btn-secondary fp-btn-sm"
					onclick={() => {
						if (completedIcmSolutionId) openWorkbenchSolution(completedIcmSolutionId);
					}}
				>
					Open ICM Spot Now
				</button>
			{/if}
		</div>
	{/if}

	{#if activeJob}
		<SolveProgressPanel
			job={activeJob}
			{cancelling}
			targetPct={targetExploitability}
			onCancel={handleCancelSolve}
			onOpenSolution={openWorkbenchSolution}
			onDismiss={() => {
				closeSse?.();
				activeJob = null;
			}}
		/>
	{/if}

	<div class="fp-setup-layout">
		<!-- Left column: Board, Ranges, Pot/Stack/Rake/ICM, Sizings -->
		<div class="fp-section-stack">
			<section class="fp-panel" aria-label="Board selection">
				<h2 class="fp-h2">1. Board Cards</h2>
				<BoardPicker
					selectedCards={boardCards}
					onChange={(cards) => {
						boardCards = cards;
						if (cards.length === 3 && reportEvery < 20) reportEvery = 25;
						if (cards.length >= 4 && reportEvery === 25) reportEvery = 10;
					}}
				/>
			</section>

			<section class="fp-panel fp-section-stack gap-3" aria-label="OOP and IP ranges">
				<h2 class="fp-h2 mb-0">2. OOP &amp; IP Ranges</h2>

				<StudioRangeEditor
					{oopRange}
					{ipRange}
					{boardCards}
					onOopChange={(v) => {
						oopRange = v;
					}}
					onIpChange={(v) => {
						ipRange = v;
					}}
					onApplyPresetMatchup={applyPreflopPreset}
				/>
			</section>

			<section class="fp-panel fp-section-stack gap-3" aria-label="Pot, stacks, rake, and ICM">
				<h2 class="fp-h2 mb-0">3. Pot, Stacks, Rake &amp; Tournament ICM</h2>

				<div class="fp-field-grid">
					<div class="fp-field">
						<label class="fp-label" for="setup-pot">Starting Pot</label>
						<input
							id="setup-pot"
							type="number"
							step="0.5"
							min="0.1"
							class="fp-input num"
							bind:value={startingPot}
						/>
					</div>
					<div class="fp-field">
						<label class="fp-label" for="setup-stack">Effective Stack</label>
						<input
							id="setup-stack"
							type="number"
							step="0.5"
							min="0.1"
							class="fp-input num"
							bind:value={effectiveStack}
						/>
					</div>
				</div>

				<div class="fp-pill-row">
					<label class="fp-tab-pill">
						<input
							type="checkbox"
							checked={rakeEnabled}
							onchange={(e) => {
								rakeEnabled = (e.currentTarget as HTMLInputElement).checked;
								if (rakeEnabled) icmEnabled = false;
							}}
						/>
						<span>Enable Rake</span>
					</label>
					<label class="fp-tab-pill">
						<input
							type="checkbox"
							checked={icmEnabled}
							onchange={(e) => {
								icmEnabled = (e.currentTarget as HTMLInputElement).checked;
								if (icmEnabled) {
									rakeEnabled = false;
									syncIcmEffectiveStack();
								}
							}}
						/>
						<span>Enable Tournament ICM (NashConv)</span>
					</label>
				</div>

				{#if rakeEnabled}
					<div class="fp-subpanel fp-field-grid">
						<div class="fp-field">
							<label class="fp-label" for="setup-rake-pct">Rake %</label>
							<input
								id="setup-rake-pct"
								type="number"
								step="0.5"
								min="0"
								max="100"
								class="fp-input num"
								bind:value={rakePercent}
							/>
						</div>
						<div class="fp-field">
							<label class="fp-label" for="setup-rake-cap">Rake Cap (0 = uncapped)</label>
							<input
								id="setup-rake-cap"
								type="number"
								step="0.5"
								min="0"
								class="fp-input num"
								bind:value={rakeCap}
							/>
						</div>
					</div>
				{/if}

				{#if icmEnabled}
					<div class="fp-subpanel fp-section-stack gap-3">
						{#if payoutPresets.length > 0}
							<div class="fp-pill-row" role="group" aria-label="Tournament payout presets">
								{#each payoutPresets as pp (pp.id)}
									<button
										type="button"
										class="fp-tab-pill"
										onclick={() => {
											icmPayoutsText = pp.payouts.join(', ');
										}}
									>
										{pp.label}
									</button>
								{/each}
							</div>
						{/if}

						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="setup-icm-stacks">Seat Stacks (chips behind)</label>
								<input id="setup-icm-stacks" class="fp-input fp-mono" bind:value={icmStacksText} />
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-icm-payouts">Payout Ladder (1st, 2nd, …)</label>
								<input
									id="setup-icm-payouts"
									class="fp-input fp-mono"
									bind:value={icmPayoutsText}
								/>
							</div>
						</div>

						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="setup-icm-oop">OOP Seat Index (0-based)</label>
								<input
									id="setup-icm-oop"
									type="number"
									min="0"
									class="fp-input num"
									bind:value={icmOopSeat}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-icm-ip">IP Seat Index (0-based)</label>
								<input
									id="setup-icm-ip"
									type="number"
									min="0"
									class="fp-input num"
									bind:value={icmIpSeat}
								/>
							</div>
						</div>

						<div class="fp-btn-row">
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={syncIcmEffectiveStack}
							>
								Match Effective Stack to Shorter Seat
							</button>
						</div>

						{#if !compareWithSolutionId}
							<label class="fp-help flex items-center gap-2">
								<input type="checkbox" bind:checked={autoChipEvCompanion} />
								<span>
									<strong>Auto-solve ChipEV companion</strong> (same tree &amp; iterations,
									tournament stripped) and open <strong>ChipEV vs ICM Compare</strong> automatically
								</span>
							</label>
						{/if}

						{#if tournamentParse.error}
							<div class="fp-alert fp-alert-error" role="alert">{tournamentParse.error}</div>
						{/if}
					</div>
				{/if}
			</section>

			<section class="fp-panel fp-section-stack gap-3" aria-label="Bet sizings and advanced tree">
				<h2 class="fp-h2 mb-0">4. Bet Sizes &amp; Tree Controls</h2>

				{#if sizingPresets.length > 0}
					<div class="fp-pill-row" role="group" aria-label="Bet sizing presets">
						{#each sizingPresets as preset (preset.id)}
							<button
								type="button"
								class="fp-tab-pill"
								aria-pressed={selectedSizingId === preset.id}
								onclick={() => applySizingPreset(preset)}
								title={preset.description}
							>
								{preset.label}
							</button>
						{/each}
					</div>
				{/if}

				<details class="fp-details">
					<summary class="fp-details-summary">
						Advanced Tree &amp; Solver Controls (per-street sizings, storage, iterations)
					</summary>
					<div class="fp-section-stack gap-4 mt-3">
						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="setup-storage">Storage Precision</label>
								<select id="setup-storage" class="fp-select" bind:value={storageMode}>
									<option value="f32">f32 (full float precision)</option>
									<option value="i16">i16 (half RAM, quantized)</option>
								</select>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-target">Target Exploitability (% pot)</label>
								<input
									id="setup-target"
									type="number"
									step="0.05"
									min="0.01"
									max="5"
									class="fp-input num"
									bind:value={targetExploitability}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-iters">Max Iterations (≤ {maxItersLimit})</label>
								<input
									id="setup-iters"
									type="number"
									min="10"
									max={maxItersLimit}
									step="50"
									class="fp-input num"
									bind:value={maxIterations}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-report">Report Every N Iters</label>
								<input
									id="setup-report"
									type="number"
									min="1"
									max="200"
									class="fp-input num"
									bind:value={reportEvery}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-allin-thresh">All-in Threshold (%)</label>
								<input
									id="setup-allin-thresh"
									type="number"
									min="0"
									max="100"
									class="fp-input num"
									bind:value={allinThreshold}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="setup-raise-cap">Raise Cap / Street</label>
								<input
									id="setup-raise-cap"
									type="number"
									min="0"
									max="8"
									class="fp-input num"
									bind:value={raiseCap}
								/>
							</div>
						</div>

						{#each playersMeta as pm (pm.id)}
							<div class="fp-section-stack gap-2">
								<p class="fp-kicker">{pm.label} Street Sizings (% of pot, comma-separated)</p>
								<div class="fp-field-grid">
									{#each streetsMeta as st (st)}
										<div class="fp-panel p-3 fp-section-stack gap-2">
											<strong class="text-sm">{streetLabel(st)}</strong>
											<div class="fp-field">
												<label class="fp-label" for={`sz-${pm.id}-${st}-bet`}>Bet %</label>
												<input
													id={`sz-${pm.id}-${st}-bet`}
													class="fp-input fp-mono"
													value={sizings[pm.id][st].bet.percents.join(', ')}
													onchange={(e) =>
														updateStreetPercents(
															pm.id,
															st,
															'bet',
															(e.currentTarget as HTMLInputElement).value
														)}
												/>
											</div>
											<div class="fp-field">
												<label class="fp-label" for={`sz-${pm.id}-${st}-raise`}>Raise %</label>
												<input
													id={`sz-${pm.id}-${st}-raise`}
													class="fp-input fp-mono"
													value={sizings[pm.id][st].raise.percents.join(', ')}
													onchange={(e) =>
														updateStreetPercents(
															pm.id,
															st,
															'raise',
															(e.currentTarget as HTMLInputElement).value
														)}
												/>
											</div>
											<div class="fp-field">
												<label class="fp-label" for={`sz-${pm.id}-${st}-donk`}>Donk %</label>
												<input
													id={`sz-${pm.id}-${st}-donk`}
													class="fp-input fp-mono"
													value={sizings[pm.id][st].donk.percents.join(', ')}
													onchange={(e) =>
														updateStreetPercents(
															pm.id,
															st,
															'donk',
															(e.currentTarget as HTMLInputElement).value
														)}
												/>
											</div>
											<label class="fp-help flex items-center gap-2">
												<input
													type="checkbox"
													checked={sizings[pm.id][st].bet.allin}
													onchange={(e) => {
														const checked = (e.currentTarget as HTMLInputElement).checked;
														updateStreetAllin(pm.id, st, 'bet', checked);
														updateStreetAllin(pm.id, st, 'raise', checked);
													}}
												/>
												<span>Explicit all-in option</span>
											</label>
										</div>
									{/each}
								</div>
							</div>
						{/each}
					</div>
				</details>
			</section>
		</div>

		<!-- Right column: Memory Preflight & Solve Submit -->
		<aside class="fp-panel fp-section-stack gap-3" aria-label="Memory preflight and solve launch">
			<div>
				<p class="fp-kicker">Exact Tree Geometry</p>
				<h2 class="fp-h2 mb-0">Memory &amp; Tree Preflight</h2>
			</div>

			{#if appSession.isHosted && !appSession.canSolve}
				<div class="fp-alert fp-alert-warn fp-section-stack gap-2" role="status">
					<strong>Hosted solve access required</strong>
					<p class="m-0 text-sm">
						Sign in &amp; subscribe to solve custom spots on feltprep.com — or clone and self-host
						free under the MIT License.
					</p>
					<div class="fp-btn-row">
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() =>
								appSession.openSignIn('Sign in with Google to solve custom spots on feltprep.com.')}
						>
							{appSession.auth?.authenticated ? 'Check Account Status' : 'Sign In with Google'}
						</button>
					</div>
				</div>
			{:else if clientValidationError}
				<div class="fp-alert fp-alert-error" role="alert">{clientValidationError}</div>
			{:else if preflightLoading}
				<p class="fp-help">Building deterministic tree for exact memory estimate…</p>
			{:else if preflightError}
				<div class="fp-alert fp-alert-error" role="alert">{preflightError}</div>
			{:else if preflight}
				<div
					class="fp-alert {preflight.fits
						? 'fp-alert-ok'
						: preflight.verdict === 'fits_i16_only'
							? 'fp-alert-warn'
							: 'fp-alert-error'}"
					role="status"
				>
					<strong>{preflight.message}</strong>
					{#if preflight.verdict === 'fits_i16_only' && storageMode !== 'i16'}
						<div class="mt-2">
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => {
									storageMode = 'i16';
								}}
							>
								Switch to i16 Storage ({formatBytes(preflight.admission_bytes_i16)})
							</button>
						</div>
					{/if}
				</div>

				<div class="fp-stat-strip-compact">
					<div class="fp-stat-compact">
						<span class="fp-stat-label">Total Nodes</span>
						<span class="fp-stat-value num">{preflight.stats.nodes.total.toLocaleString()}</span>
					</div>
					<div class="fp-stat-compact">
						<span class="fp-stat-label">Decision Nodes</span>
						<span class="fp-stat-value num">{preflight.stats.nodes.decision.toLocaleString()}</span>
					</div>
					<div class="fp-stat-compact">
						<span class="fp-stat-label">Live Root Combos</span>
						<span class="fp-stat-value num">
							{preflight.stats.root_combos[0]} / {preflight.stats.root_combos[1]}
						</span>
					</div>
					<div class="fp-stat-compact">
						<span class="fp-stat-label">Boards / Metric</span>
						<span class="fp-stat-value num">
							{preflight.stats.boards} · {preflight.metric === 'nashconv' ? 'NashConv' : 'ChipEV'}
						</span>
					</div>
					<div class="fp-stat-compact">
						<span class="fp-stat-label">RAM (f32 / i16)</span>
						<span class="fp-stat-value num">
							{formatBytes(preflight.admission_bytes_f32)} / {formatBytes(
								preflight.admission_bytes_i16
							)}
						</span>
					</div>
					<div class="fp-stat-compact">
						<span class="fp-stat-label">Server Budget</span>
						<span class="fp-stat-value num">{formatBytes(preflight.memory_budget_bytes)}</span>
					</div>
				</div>
			{/if}

			{#if submitError}
				<div class="fp-alert fp-alert-error" role="alert">{submitError}</div>
			{/if}

			<div class="fp-btn-row">
				<button
					type="button"
					class="fp-btn fp-btn-primary w-full"
					disabled={submitting ||
						Boolean(clientValidationError) ||
						Boolean(preflight && !preflight.fits) ||
						Boolean(activeJob && (activeJob.status === 'queued' || activeJob.status === 'running'))}
					onclick={handleStartSolve}
				>
					{#if submitting}
						Submitting Solve…
					{:else if appSession.isHosted && !appSession.canSolve}
						Sign In &amp; Subscribe to Solve
					{:else if compareWithSolutionId}
						Solve Variant &amp; Compare ({storageMode})
					{:else if icmEnabled && autoChipEvCompanion}
						Solve ICM + ChipEV Companion ({storageMode})
					{:else}
						Solve Spot ({storageMode})
					{/if}
				</button>
			</div>

			<p class="fp-help m-0">
				Target: <span class="num">{targetExploitability}%</span> pot · Max
				<span class="num">{maxIterations}</span> iterations · Reports every
				<span class="num">{reportEvery}</span> iters.
			</p>
		</aside>
	</div>
</div>
