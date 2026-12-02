<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { afterNavigate, goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';
	import ActionBreadcrumb from '#lib/components/ActionBreadcrumb.svelte';
	import ComboInspector from '#lib/components/ComboInspector.svelte';
	import RunoutExplorer from '#lib/components/RunoutExplorer.svelte';
	import SolveProgressPanel from '#lib/components/SolveProgressPanel.svelte';
	import StrategyGrid from '#lib/components/StrategyGrid.svelte';
	import {
		ApiClientError,
		cancelSolveJob,
		exportSolutionUrl,
		getFeaturedSolutions,
		getNodeAnalysis,
		getNodeRunouts,
		getNodeSnapshot,
		getSolution,
		patchSolution,
		resumeSolution,
		subscribeJobEvents
	} from '#lib/solver/api.ts';
	import type {
		JobEvent,
		JobView,
		NodeAnalysisView,
		NodeSnapshot,
		Player,
		RunoutMatrix,
		SolutionDetail,
		SolutionSummary
	} from '#lib/solver/api-types.ts';
	import {
		comboToGridLabel,
		formatEvShort,
		formatNumber,
		formatUnitSuffix,
		streetLabel,
		type GridOverlay
	} from '#lib/solver/grid.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	const VALID_OVERLAYS: readonly GridOverlay[] = ['strategy', 'ev', 'regret', 'equity', 'eqr'];

	let featuredList = $state<SolutionSummary[]>([]);
	let activeSolutionId = $state<string | null>(null);
	let detail = $state<SolutionDetail | null>(null);
	let currentNodeId = $state<number>(0);
	let viewedPlayer = $state<Player>(0);
	let playerPinnedByUser = $state(false);
	let overlay = $state<GridOverlay>('strategy');
	let selectedHand = $state<string>('AKs');
	let selectedComboIndex = $state<number | null>(null);
	let filterRunoutsByCombo = $state(false);

	let snapshot = $state<NodeSnapshot | null>(null);
	let analysis = $state<NodeAnalysisView | null>(null);
	let runouts = $state<RunoutMatrix | null>(null);
	let runoutChanceNode = $state<number | null>(null);
	let runoutContextLabel = $state<string>('52-Card Runouts');
	let activeRunoutCard = $state<string | null>(null);

	let loadingSolution = $state(true);
	let loadingNode = $state(false);
	let loadingRunouts = $state(false);
	let errorMessage = $state<string | null>(null);

	// Solve Deeper (resume) live job state
	let resumeJob = $state<JobView | null>(null);
	let resumeCancelling = $state(false);
	let resumeError = $state<string | null>(null);
	let closeResumeSse: (() => void) | null = null;

	// Quick inline metadata editor for user-owned solutions
	let editingMeta = $state(false);
	let editTitle = $state('');
	let editTags = $state('');
	let editNotes = $state('');
	let savingMeta = $state(false);
	let metaFeedback = $state<string | null>(null);

	let nodeAbort: AbortController | null = null;
	let runoutAbort: AbortController | null = null;
	let lastSyncedQuery = '';
	let initialized = $state(false);

	const setupHref = resolve('/setup');
	const libraryHref = resolve('/library');

	function parseUrlParams(search: string) {
		const sp = new URLSearchParams(search);
		const sol = sp.get('sol')?.trim() || null;
		const nodeRaw = sp.get('node');
		const node = nodeRaw !== null && /^\d+$/.test(nodeRaw) ? Number.parseInt(nodeRaw, 10) : 0;
		const hand = sp.get('hand')?.trim() || null;
		const viewRaw = sp.get('view')?.trim().toLowerCase() ?? '';
		const view: GridOverlay = VALID_OVERLAYS.includes(viewRaw as GridOverlay)
			? (viewRaw as GridOverlay)
			: 'strategy';
		const playerRaw = sp.get('player');
		const player: Player | null = playerRaw === '0' ? 0 : playerRaw === '1' ? 1 : null;
		return { sol, node, hand, view, player };
	}

	function buildQueryString(
		sol: string | null,
		node: number,
		hand: string,
		view: GridOverlay,
		player: Player | null
	): string {
		const pairs: string[] = [];
		if (sol) pairs.push(`sol=${encodeURIComponent(sol)}`);
		pairs.push(`node=${node}`);
		if (hand) pairs.push(`hand=${encodeURIComponent(hand)}`);
		pairs.push(`view=${encodeURIComponent(view)}`);
		if (player !== null) pairs.push(`player=${player}`);
		return `?${pairs.join('&')}`;
	}

	async function syncUrl(replace: boolean): Promise<void> {
		if (typeof window === 'undefined' || !activeSolutionId) return;
		const query = buildQueryString(
			detail?.slug ?? activeSolutionId,
			currentNodeId,
			selectedHand,
			overlay,
			playerPinnedByUser ? viewedPlayer : null
		);
		if (query === window.location.search) {
			lastSyncedQuery = query;
			return;
		}
		lastSyncedQuery = query;
		const target = `${resolve('/')}${query}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		await goto(target, { replace, shallow: true, reset: false });
	}

	async function loadFeaturedAndInit(): Promise<void> {
		loadingSolution = true;
		errorMessage = null;
		try {
			const [feat] = await Promise.all([getFeaturedSolutions(), appSession.ensureLoaded()]);
			featuredList = feat.items;

			const parsed = parseUrlParams(window.location.search);
			overlay = parsed.view;
			if (parsed.hand) selectedHand = parsed.hand;
			if (parsed.player !== null) {
				viewedPlayer = parsed.player;
				playerPinnedByUser = true;
			}
			lastSyncedQuery = window.location.search;

			const initialSol = parsed.sol ?? feat.default?.slug ?? feat.default?.id ?? null;
			if (!initialSol) {
				errorMessage =
					'No featured pre-solved example is available yet. Open New Spot to run your first solve.';
				loadingSolution = false;
				return;
			}

			await openSolution(initialSol, parsed.node, {
				preserveHand: Boolean(parsed.hand),
				replaceUrl: true
			});
			initialized = true;
		} catch (err) {
			errorMessage =
				err instanceof Error ? err.message : 'Could not load featured spot from feltprep-api.';
			loadingSolution = false;
		}
	}

	async function openSolution(
		idOrSlug: string,
		nodeId = 0,
		opts: { preserveHand?: boolean; replaceUrl?: boolean } = {}
	): Promise<void> {
		loadingSolution = true;
		errorMessage = null;
		editingMeta = false;
		metaFeedback = null;
		selectedComboIndex = null;
		filterRunoutsByCombo = false;
		try {
			const loaded = await getSolution(idOrSlug);
			detail = loaded;
			activeSolutionId = loaded.id;
			currentNodeId = Math.max(0, Math.min(nodeId, Math.max(0, loaded.node_count - 1)));
			editTitle = loaded.title;
			editTags = loaded.tags.join(', ');
			editNotes = loaded.notes;
			loadingSolution = false;

			await loadNode(currentNodeId, {
				preserveHand: opts.preserveHand ?? false,
				syncHistory: opts.replaceUrl ? 'replace' : 'push'
			});
		} catch (err) {
			loadingSolution = false;
			errorMessage =
				err instanceof ApiClientError
					? `${err.message} (${err.code})`
					: err instanceof Error
						? err.message
						: 'Failed to load solution.';
		}
	}

	async function findUpcomingChanceNode(
		solId: string,
		startSnap: NodeSnapshot,
		signal: AbortSignal
	): Promise<{ chanceNode: number; lineLabel: string } | null> {
		if (startSnap.node.street === 'river') return null;
		let cursor = startSnap;
		const steps: string[] = [];
		for (let depth = 0; depth < 3; depth += 1) {
			if (cursor.node.kind === 'chance') {
				return {
					chanceNode: cursor.node.id,
					lineLabel:
						steps.length > 0
							? `Next street runouts (after ${steps.join(' → ')})`
							: 'Deal next card (52 runouts)'
				};
			}
			if (cursor.node.kind !== 'decision' || !cursor.node.actions?.length) return null;
			const passive =
				cursor.node.actions.find((a) => a.label === 'check') ??
				cursor.node.actions.find((a) => a.label === 'call');
			if (!passive) return null;
			steps.push(passive.text);
			cursor = await getNodeSnapshot(solId, passive.child, undefined, signal);
			if (signal.aborted) return null;
		}
		if (cursor.node.kind === 'chance') {
			return {
				chanceNode: cursor.node.id,
				lineLabel: `Next street runouts (after ${steps.join(' → ')})`
			};
		}
		return null;
	}

	async function refreshRunouts(
		solId: string,
		chanceId: number | null,
		player: Player,
		comboIdx: number | null
	): Promise<void> {
		runoutAbort?.abort();
		if (chanceId === null) {
			runouts = null;
			loadingRunouts = false;
			return;
		}
		const ac = new AbortController();
		runoutAbort = ac;
		loadingRunouts = true;
		try {
			const mat = await getNodeRunouts(
				solId,
				chanceId,
				{ player, comboIndex: filterRunoutsByCombo ? comboIdx : null },
				ac.signal
			);
			if (ac.signal.aborted) return;
			runouts = mat;
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				runouts = null;
			}
		} finally {
			if (!ac.signal.aborted) {
				loadingRunouts = false;
			}
		}
	}

	async function loadNode(
		nodeId: number,
		opts: { preserveHand?: boolean; syncHistory?: 'push' | 'replace' | 'none' } = {}
	): Promise<void> {
		if (!activeSolutionId) return;
		const solId = activeSolutionId;
		nodeAbort?.abort();
		const ac = new AbortController();
		nodeAbort = ac;
		loadingNode = true;
		errorMessage = null;

		try {
			const reqPlayer = playerPinnedByUser ? viewedPlayer : undefined;
			const [snap, anal] = await Promise.all([
				getNodeSnapshot(solId, nodeId, reqPlayer, ac.signal),
				getNodeAnalysis(solId, nodeId, reqPlayer, ac.signal)
			]);
			if (ac.signal.aborted) return;

			currentNodeId = snap.node.id;
			viewedPlayer = snap.player;
			snapshot = snap;
			analysis = anal;

			// Pick a sensible live hand class if the current selection has zero live combos on this board
			const currentCell = snap.grid.find((g) => g.label === selectedHand);
			if (!opts.preserveHand || !currentCell || currentCell.combo_count === 0) {
				const bestCell = snap.grid.reduce(
					(best, cell) => (cell.reach > best.reach ? cell : best),
					snap.grid[0]!
				);
				if (!currentCell || currentCell.combo_count === 0) {
					selectedHand = bestCell?.label ?? 'AKs';
				}
			}

			// Clear selected combo if no longer in pinned hand class on this board
			if (selectedComboIndex !== null) {
				const stillPresent = snap.combos.some(
					(c) => c.index === selectedComboIndex && comboToGridLabel(c.cards) === selectedHand
				);
				if (!stillPresent) {
					selectedComboIndex = null;
					filterRunoutsByCombo = false;
				}
			}

			// Determine chance node for the 52-Card Runout Explorer
			let nextChance: number | null = null;
			let nextLabel = '52-Card Runouts';
			let dealtCard: string | null = null;

			if (snap.node.kind === 'chance') {
				nextChance = snap.node.id;
				nextLabel = `Deal ${snap.node.street === 'flop' ? 'Turn' : 'River'} card (52 runouts)`;
			} else {
				const lastChance = [...snap.path].reverse().find((s) => s.kind === 'chance');
				if (lastChance) {
					nextChance = lastChance.node;
					dealtCard = lastChance.card ?? null;
					nextLabel = dealtCard ? `Sibling runouts (dealt ${dealtCard})` : 'Sibling runouts';
				} else if (snap.node.street !== 'river') {
					const upcoming = await findUpcomingChanceNode(solId, snap, ac.signal);
					if (ac.signal.aborted) return;
					if (upcoming) {
						nextChance = upcoming.chanceNode;
						nextLabel = upcoming.lineLabel;
					}
				}
			}

			runoutChanceNode = nextChance;
			runoutContextLabel = nextLabel;
			activeRunoutCard = dealtCard;
			loadingNode = false;

			if (opts.syncHistory === 'push') {
				await syncUrl(false);
			} else if (opts.syncHistory === 'replace') {
				await syncUrl(true);
			}

			await refreshRunouts(solId, nextChance, snap.player, selectedComboIndex);
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				loadingNode = false;
				errorMessage = err instanceof Error ? err.message : 'Failed to inspect node.';
			}
		}
	}

	function handleSelectNode(nodeId: number): void {
		playerPinnedByUser = false;
		void loadNode(nodeId, { preserveHand: true, syncHistory: 'push' });
	}

	function handleSelectPlayer(player: Player): void {
		playerPinnedByUser = true;
		viewedPlayer = player;
		void loadNode(currentNodeId, { preserveHand: true, syncHistory: 'replace' });
	}

	function handleSelectOverlay(next: GridOverlay): void {
		overlay = next;
		void syncUrl(false);
	}

	function handleSelectHand(label: string): void {
		selectedHand = label;
		selectedComboIndex = null;
		filterRunoutsByCombo = false;
		void syncUrl(true);
		if (activeSolutionId && runoutChanceNode !== null) {
			void refreshRunouts(activeSolutionId, runoutChanceNode, viewedPlayer, null);
		}
	}

	function handleSelectCombo(comboIdx: number | null): void {
		selectedComboIndex = comboIdx;
		if (comboIdx === null) {
			filterRunoutsByCombo = false;
		}
		if (activeSolutionId && runoutChanceNode !== null) {
			void refreshRunouts(activeSolutionId, runoutChanceNode, viewedPlayer, comboIdx);
		}
	}

	function handleToggleComboRunoutFilter(enabled: boolean): void {
		filterRunoutsByCombo = enabled;
		if (activeSolutionId && runoutChanceNode !== null) {
			void refreshRunouts(activeSolutionId, runoutChanceNode, viewedPlayer, selectedComboIndex);
		}
	}

	const pinnedCombos = $derived.by(() => {
		if (!snapshot) return [];
		return snapshot.combos
			.filter((c) => comboToGridLabel(c.cards) === selectedHand)
			.sort((a, b) => b.weight - a.weight || a.index - b.index);
	});

	const selectedComboLabel = $derived.by(() => {
		if (selectedComboIndex === null || !snapshot) return null;
		return snapshot.combos.find((c) => c.index === selectedComboIndex)?.cards ?? null;
	});

	function stepCombo(delta: -1 | 1): void {
		if (pinnedCombos.length === 0) return;
		if (selectedComboIndex === null) {
			handleSelectCombo(pinnedCombos[0]!.index);
			return;
		}
		const idx = pinnedCombos.findIndex((c) => c.index === selectedComboIndex);
		const nextIdx = (idx + delta + pinnedCombos.length) % pinnedCombos.length;
		handleSelectCombo(pinnedCombos[nextIdx]!.index);
	}

	function stepRunout(delta: -1 | 1): void {
		if (!runouts) return;
		const live = runouts.cards.filter((c) => c.live && c.child !== null);
		if (live.length === 0) return;
		const curIdx = activeRunoutCard ? live.findIndex((c) => c.card === activeRunoutCard) : -1;
		const nextIdx =
			curIdx < 0 ? (delta > 0 ? 0 : live.length - 1) : (curIdx + delta + live.length) % live.length;
		const target = live[nextIdx];
		if (target && target.child !== null) {
			handleSelectNode(target.child);
		}
	}

	function handleKeydown(ev: KeyboardEvent): void {
		if (appSession.signInOpen || editingMeta) return;
		const tag = (ev.target as HTMLElement | null)?.tagName ?? '';
		if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
		if (ev.metaKey || ev.ctrlKey || ev.altKey) return;

		const key = ev.key;
		if (key >= '1' && key <= '9' && snapshot?.node.kind === 'decision' && snapshot.node.actions) {
			const idx = Number.parseInt(key, 10) - 1;
			const act = snapshot.node.actions[idx];
			if (act) {
				ev.preventDefault();
				handleSelectNode(act.child);
			}
			return;
		}
		if (key === 'Backspace' || key === 'Escape') {
			if (snapshot && snapshot.path.length > 0) {
				const parent = snapshot.path[snapshot.path.length - 1]?.node;
				if (parent !== undefined) {
					ev.preventDefault();
					handleSelectNode(parent);
				}
			}
			return;
		}
		if (key === 'ArrowLeft') {
			ev.preventDefault();
			stepRunout(-1);
			return;
		}
		if (key === 'ArrowRight') {
			ev.preventDefault();
			stepRunout(1);
			return;
		}
		if (key === 'ArrowUp') {
			ev.preventDefault();
			stepCombo(-1);
			return;
		}
		if (key === 'ArrowDown') {
			ev.preventDefault();
			stepCombo(1);
			return;
		}
		if (key === ' ') {
			ev.preventDefault();
			handleSelectPlayer(viewedPlayer === 0 ? 1 : 0);
			return;
		}
		const lower = key.toLowerCase();
		if (lower === 's') handleSelectOverlay('strategy');
		else if (lower === 'e') handleSelectOverlay('ev');
		else if (lower === 'r') handleSelectOverlay('regret');
		else if (lower === 'q') handleSelectOverlay('equity');
		else if (lower === 'w') handleSelectOverlay('eqr');
	}

	function isTerminalStatus(status: JobView['status']): boolean {
		return status === 'completed' || status === 'cancelled' || status === 'failed';
	}

	function applyResumeEvent(ev: JobEvent): void {
		if (!resumeJob) return;
		if (
			isTerminalStatus(resumeJob.status) &&
			(ev.type === 'queued' || ev.type === 'started' || ev.type === 'progress')
		) {
			return;
		}
		if (ev.type === 'queued') {
			resumeJob = { ...resumeJob, status: 'queued', queue_position: ev.position };
		} else if (ev.type === 'started') {
			resumeJob = {
				...resumeJob,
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
			resumeJob = {
				...resumeJob,
				status: 'running',
				latest: pt,
				progress: [...resumeJob.progress, pt]
			};
		} else if (ev.type === 'completed') {
			resumeJob = { ...resumeJob, status: 'completed', result: ev.result };
			void openSolution(ev.result.solution_id, currentNodeId, {
				preserveHand: true,
				replaceUrl: false
			});
		} else if (ev.type === 'cancelled') {
			resumeJob = { ...resumeJob, status: 'cancelled', result: ev.result };
			resumeCancelling = false;
		} else if (ev.type === 'failed') {
			resumeJob = { ...resumeJob, status: 'failed', error: ev.error };
			resumeCancelling = false;
		}
	}

	async function handleSolveDeeper(): Promise<void> {
		if (!detail) return;
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to run Solve Deeper on feltprep.com.'
			);
			return;
		}
		resumeError = null;
		resumeCancelling = false;
		closeResumeSse?.();
		try {
			const job = await resumeSolution(detail.id, {
				additional_iterations: 200,
				target_exploitability: Math.max(0.05, Number((detail.exploitability_pct * 0.5).toFixed(3)))
			});
			resumeJob = job;
			closeResumeSse = subscribeJobEvents(job.events_url, {
				onSnapshot: (snapJob) => {
					const alreadyTerminal =
						resumeJob &&
						(resumeJob.status === 'completed' ||
							resumeJob.status === 'cancelled' ||
							resumeJob.status === 'failed');
					const incomingTerminal =
						snapJob.status === 'completed' ||
						snapJob.status === 'cancelled' ||
						snapJob.status === 'failed';
					if (alreadyTerminal && !incomingTerminal) return;
					resumeJob = snapJob;
					if (incomingTerminal) resumeCancelling = false;
				},
				onEvent: applyResumeEvent
			});
		} catch (err) {
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				resumeError = err instanceof Error ? err.message : 'Unable to start Solve Deeper.';
			}
		}
	}

	async function handleCancelResume(): Promise<void> {
		if (!resumeJob) return;
		resumeCancelling = true;
		try {
			const updated = await cancelSolveJob(resumeJob.id);
			resumeJob = updated;
			if (isTerminalStatus(updated.status)) {
				resumeCancelling = false;
				closeResumeSse?.();
			}
		} catch {
			resumeCancelling = false;
		}
	}

	function handleDuplicateToSetup(): void {
		if (!detail) return;
		appSession.stageSetupDraft({
			config: JSON.parse(JSON.stringify($state.snapshot(detail.config))),
			storage: detail.storage_mode,
			sourceTitle: detail.title
		});
		void goto(setupHref);
	}

	async function handleSaveMeta(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		if (!detail) return;
		savingMeta = true;
		metaFeedback = null;
		try {
			const tags = editTags
				.split(',')
				.map((t) => t.trim())
				.filter(Boolean);
			const updated = await patchSolution(detail.id, {
				title: editTitle.trim(),
				notes: editNotes,
				tags
			});
			detail = { ...detail, ...updated };
			editingMeta = false;
			metaFeedback = 'Saved title, tags, and notes.';
		} catch (err) {
			metaFeedback = err instanceof Error ? err.message : 'Could not update solution metadata.';
		} finally {
			savingMeta = false;
		}
	}

	function applySearchFromUrl(search: string): void {
		if (!initialized || search === lastSyncedQuery) return;
		lastSyncedQuery = search;
		const parsed = parseUrlParams(search);
		overlay = parsed.view;
		if (parsed.hand) selectedHand = parsed.hand;
		if (parsed.player !== null) {
			viewedPlayer = parsed.player;
			playerPinnedByUser = true;
		} else {
			playerPinnedByUser = false;
		}
		const targetSol = parsed.sol ?? featuredList[0]?.slug ?? featuredList[0]?.id ?? null;
		if (targetSol && detail && targetSol !== detail.id && targetSol !== detail.slug) {
			void openSolution(targetSol, parsed.node, { preserveHand: true, replaceUrl: true });
		} else if (parsed.node !== currentNodeId) {
			void loadNode(parsed.node, { preserveHand: true, syncHistory: 'none' });
		}
	}

	// Sync browser Back / Forward or link URL changes back into Workbench state (never racing our own goto calls)
	afterNavigate((nav) => {
		if (typeof window === 'undefined' || !initialized) return;
		if (nav.type === 'popstate' || nav.type === 'link') {
			applySearchFromUrl(window.location.search);
		}
	});

	function handlePopState(): void {
		if (typeof window === 'undefined') return;
		applySearchFromUrl(window.location.search);
	}

	onMount(() => {
		void loadFeaturedAndInit();
	});

	onDestroy(() => {
		nodeAbort?.abort();
		runoutAbort?.abort();
		closeResumeSse?.();
	});

	const boardCards = $derived<readonly string[]>(
		snapshot?.node.board ??
			(detail?.board ? detail.board.trim().split(/\s+/).filter(Boolean) : ['Qs', 'Jh', '2h', '8c'])
	);

	const activePot = $derived(snapshot?.node.pot ?? detail?.pot ?? 0);
	const effectiveRemaining = $derived(
		snapshot
			? Math.min(snapshot.node.stacks[0], snapshot.node.stacks[1])
			: (detail?.effective_stack ?? 0)
	);
	const spr = $derived(activePot > 0 ? effectiveRemaining / activePot : 0);
	const metricLabel = $derived(detail?.metric === 'nashconv' ? 'NashConv' : 'Exploitability');
	const unit = $derived(formatUnitSuffix(detail?.payoff_unit ?? 'chips'));
</script>

<svelte:window onkeydown={handleKeydown} onpopstate={handlePopState} />

<svelte:head>
	<title
		>{detail ? `${detail.board} · ${detail.title} — FeltPrep` : 'FeltPrep — Study Workbench'}</title
	>
</svelte:head>

<div class="fp-workbench">
	{#if resumeError}
		<div class="fp-alert fp-alert-error" role="alert">{resumeError}</div>
	{/if}

	{#if resumeJob}
		<SolveProgressPanel
			job={resumeJob}
			cancelling={resumeCancelling}
			targetPct={detail ? Math.max(0.05, detail.exploitability_pct * 0.5) : null}
			onCancel={handleCancelResume}
			onOpenSolution={(solId) => {
				closeResumeSse?.();
				resumeJob = null;
				void openSolution(solId, currentNodeId, { preserveHand: true });
			}}
			onDismiss={() => {
				closeResumeSse?.();
				resumeJob = null;
			}}
		/>
	{/if}

	<!-- Top Context Bar -->
	<section class="fp-context-bar" aria-label="Study spot context and navigation">
		<div class="fp-context-top">
			<div class="fp-board-group">
				<div class="fp-card-row" role="group" aria-label="Active board cards">
					{#each boardCards as card (card)}
						<img
							class="fp-playing-card fp-playing-card-md"
							src={cardAssetPath(card)}
							alt={card}
							width="50"
							height="70"
						/>
					{/each}
				</div>

				<div class="fp-spot-title-block">
					<h1 class="fp-spot-title">
						{#if detail}
							{detail.title}
						{:else if loadingSolution}
							Loading featured study spot…
						{:else}
							FeltPrep Study Workbench
						{/if}
					</h1>
					<div class="fp-spot-meta-row">
						{#if detail}
							<span class="fp-badge-subtle">{streetLabel(detail.street)} start</span>
							{#if detail.is_featured}
								<span class="fp-badge-subtle">Curated Example</span>
							{/if}
							{#if detail.storage_mode === 'i16'}
								<span class="fp-badge-i16" title="16-bit quantized solver storage">
									i16 precision
								</span>
							{/if}
							{#if detail.payoff_unit === 'cste'}
								<span class="fp-badge-i16">Tournament ICM (general-sum)</span>
							{/if}
							<span class="fp-help num">
								{detail.iterations} iters · {detail.node_count.toLocaleString()} nodes
							</span>
						{/if}
					</div>
				</div>
			</div>

			<div class="fp-btn-row">
				{#if featuredList.length > 1}
					<div class="fp-example-switcher" role="group" aria-label="Curated example spots">
						{#each featuredList as ex (ex.id)}
							<button
								type="button"
								class="fp-tab-pill"
								aria-pressed={detail?.id === ex.id}
								onclick={() => void openSolution(ex.slug ?? ex.id, 0)}
							>
								{streetLabel(ex.street)} · {ex.board}
							</button>
						{/each}
					</div>
				{/if}

				{#if detail}
					{#if detail.has_checkpoint}
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={handleSolveDeeper}
						>
							Solve Deeper
						</button>
					{/if}
					<button
						type="button"
						class="fp-btn fp-btn-secondary fp-btn-sm"
						onclick={handleDuplicateToSetup}
					>
						Edit &amp; Re-solve
					</button>
					{#if !detail.is_featured}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							onclick={() => {
								editingMeta = !editingMeta;
							}}
						>
							{editingMeta ? 'Close Info' : 'Rename / Notes'}
						</button>
					{/if}
					<!-- eslint-disable svelte/no-navigation-without-resolve -->
					<a
						class="fp-btn fp-btn-ghost fp-btn-sm"
						rel="external"
						data-sveltekit-reload
						href={exportSolutionUrl(detail.id, 'json')}
						download={`${detail.slug ?? detail.id}.json`}
					>
						Export JSON
					</a>
					<!-- eslint-enable svelte/no-navigation-without-resolve -->
				{/if}
				<a class="fp-btn fp-btn-ghost fp-btn-sm" href={libraryHref}>Library</a>
			</div>
		</div>

		{#if metaFeedback}
			<div class="fp-alert fp-alert-ok" role="status">{metaFeedback}</div>
		{/if}

		{#if editingMeta && detail}
			<form class="fp-subpanel fp-section-stack gap-3" onsubmit={handleSaveMeta}>
				<div class="fp-field-grid">
					<div class="fp-field">
						<label class="fp-label" for="wb-title">Title</label>
						<input id="wb-title" class="fp-input" bind:value={editTitle} required maxlength="200" />
					</div>
					<div class="fp-field">
						<label class="fp-label" for="wb-tags">Tags (comma-separated)</label>
						<input
							id="wb-tags"
							class="fp-input"
							bind:value={editTags}
							placeholder="srp, btn-vs-bb, study"
						/>
					</div>
				</div>
				<div class="fp-field">
					<label class="fp-label" for="wb-notes">Study notes</label>
					<textarea id="wb-notes" class="fp-textarea" bind:value={editNotes} rows="2"></textarea>
				</div>
				<div class="fp-btn-row">
					<button type="submit" class="fp-btn fp-btn-primary fp-btn-sm" disabled={savingMeta}>
						{savingMeta ? 'Saving…' : 'Save Changes'}
					</button>
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-sm"
						onclick={() => {
							editingMeta = false;
						}}
					>
						Cancel
					</button>
				</div>
			</form>
		{/if}

		{#if detail}
			<div class="fp-stat-strip-compact" aria-label="Spot metrics and measured convergence">
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Pot / SPR</span>
					<span class="fp-stat-value num">
						{formatNumber(activePot)}
						{unit} · SPR {formatNumber(spr, 2)}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Effective Stack</span>
					<span class="fp-stat-value num">{formatNumber(effectiveRemaining)} {unit}</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">OOP Root EV</span>
					<span
						class="fp-stat-value num {detail.meta.root_evs.zero_sum[0] >= 0
							? 'fp-ev-pos'
							: 'fp-ev-neg'}"
					>
						{formatEvShort(detail.meta.root_evs.zero_sum[0])}
						{unit}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">IP Root EV</span>
					<span
						class="fp-stat-value num {detail.meta.root_evs.zero_sum[1] >= 0
							? 'fp-ev-pos'
							: 'fp-ev-neg'}"
					>
						{formatEvShort(detail.meta.root_evs.zero_sum[1])}
						{unit}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">{metricLabel}</span>
					<span class="fp-stat-value num">
						{formatNumber(detail.meta.exploitability_pct_of_pot, 4)}%
						<span class="fp-badge-measured">measured</span>
					</span>
				</div>
			</div>
		{/if}

		{#if snapshot}
			<ActionBreadcrumb {snapshot} onSelectNode={handleSelectNode} />
		{/if}
	</section>

	{#if errorMessage}
		<section class="fp-panel fp-alert-error" role="alert">
			<h2 class="fp-h2">Unable to load study spot</h2>
			<p class="fp-lead">{errorMessage}</p>
			<div class="fp-btn-row mt-4">
				<button
					type="button"
					class="fp-btn fp-btn-primary"
					onclick={() => void loadFeaturedAndInit()}
				>
					Retry
				</button>
				<a class="fp-btn fp-btn-secondary" href={setupHref}>Configure Custom Spot</a>
			</div>
		</section>
	{:else if snapshot && detail}
		<div class="fp-studio-grid">
			<StrategyGrid
				{snapshot}
				{analysis}
				{overlay}
				{viewedPlayer}
				{selectedHand}
				payoffUnit={detail.payoff_unit}
				onSelectHand={handleSelectHand}
				onSelectOverlay={handleSelectOverlay}
				onSelectPlayer={handleSelectPlayer}
			/>

			<div class="fp-inspector-stack">
				<ComboInspector
					{snapshot}
					{analysis}
					{selectedHand}
					{selectedComboIndex}
					payoffUnit={detail.payoff_unit}
					onSelectCombo={handleSelectCombo}
				/>

				<RunoutExplorer
					{runouts}
					loading={loadingRunouts}
					contextLabel={runoutContextLabel}
					{activeRunoutCard}
					{selectedComboLabel}
					filterByCombo={filterRunoutsByCombo}
					payoffUnit={detail.payoff_unit}
					onToggleComboFilter={handleToggleComboRunoutFilter}
					onSelectRunoutNode={handleSelectNode}
				/>
			</div>
		</div>

		<div class="fp-shortcuts-bar" aria-label="Keyboard shortcuts">
			<span><kbd class="fp-kbd">1</kbd>–<kbd class="fp-kbd">9</kbd> Action</span>
			<span><kbd class="fp-kbd">Esc</kbd> Step back</span>
			<span><kbd class="fp-kbd">Space</kbd> OOP / IP</span>
			<span>
				<kbd class="fp-kbd">S</kbd>/<kbd class="fp-kbd">E</kbd>/<kbd class="fp-kbd">R</kbd>/<kbd
					class="fp-kbd"
				>
					Q
				</kbd>/<kbd class="fp-kbd">W</kbd> Overlays
			</span>
			<span><kbd class="fp-kbd">↑</kbd><kbd class="fp-kbd">↓</kbd> Combos</span>
			<span><kbd class="fp-kbd">←</kbd><kbd class="fp-kbd">→</kbd> Runouts</span>
			{#if loadingNode}
				<span class="ml-auto fp-help">Updating node…</span>
			{/if}
		</div>
	{:else if loadingSolution}
		<section class="fp-panel" aria-label="Loading workbench">
			<p class="fp-lead">Loading pre-solved strategy tree and EV analytics…</p>
		</section>
	{/if}
</div>
