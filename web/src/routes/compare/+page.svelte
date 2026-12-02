<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { afterNavigate, goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';
	import ActionBreadcrumb from '#lib/components/ActionBreadcrumb.svelte';
	import ComboDeltaInspector from '#lib/components/ComboDeltaInspector.svelte';
	import DeltaGrid from '#lib/components/DeltaGrid.svelte';
	import IcmComparisonPanel from '#lib/components/IcmComparisonPanel.svelte';
	import RunoutExplorer from '#lib/components/RunoutExplorer.svelte';
	import SolveProgressPanel from '#lib/components/SolveProgressPanel.svelte';
	import StrategyGrid from '#lib/components/StrategyGrid.svelte';
	import {
		ApiClientError,
		cancelSolveJob,
		getNodeAnalysis,
		getNodeRunouts,
		getNodeSnapshot,
		getSolution,
		listSolutions,
		postSolve,
		resolveSolutionLine,
		subscribeJobEvents
	} from '#lib/solver/api.ts';
	import type {
		JobEvent,
		JobView,
		NodeAnalysisView,
		NodeSnapshot,
		Player,
		ResolvedLineView,
		RunoutMatrix,
		SolutionDetail,
		SolutionSummary,
		SolveConfig
	} from '#lib/solver/api-types.ts';
	import {
		alignNodeActions,
		buildChipEvCompanionConfig,
		computeComboDeltas,
		computeDeltaGrid,
		DELTA_ACTION_AGGRESSIVE,
		DELTA_ACTION_MAX_ABS,
		summarizeConfigDiff,
		type CompareViewMode,
		type DeltaMetric
	} from '#lib/solver/compare.ts';
	import {
		formatEvShort,
		formatNumber,
		formatPct,
		formatUnitSuffix,
		HEATMAP_STOPS,
		streetLabel,
		type GridOverlay
	} from '#lib/solver/grid.ts';
	import { computeSpotFingerprint } from '#lib/solver/locks.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	const VALID_MODES: readonly CompareViewMode[] = ['side-by-side', 'delta'];
	const VALID_METRICS: readonly DeltaMetric[] = ['freq', 'ev', 'ev_pct', 'equity'];
	const VALID_OVERLAYS: readonly GridOverlay[] = ['strategy', 'ev', 'regret', 'equity', 'eqr'];

	let catalog = $state<SolutionSummary[]>([]);
	let loadingCatalog = $state(true);

	let solAId = $state<string>('');
	let solBId = $state<string>('');
	let detailA = $state<SolutionDetail | null>(null);
	let detailB = $state<SolutionDetail | null>(null);
	let snapA = $state<NodeSnapshot | null>(null);
	let snapB = $state<NodeSnapshot | null>(null);
	let analA = $state<NodeAnalysisView | null>(null);
	let analB = $state<NodeAnalysisView | null>(null);
	let resolvedB = $state<ResolvedLineView | null>(null);

	let currentLine = $state<string>('');
	let nodeAId = $state<number>(0);
	let nodeBId = $state<number>(0);
	let viewedPlayer = $state<Player>(0);
	let playerPinnedByUser = $state(false);
	let viewMode = $state<CompareViewMode>('side-by-side');
	let overlay = $state<GridOverlay>('strategy');
	let deltaMetric = $state<DeltaMetric>('freq');
	let deltaActionKey = $state<string>(DELTA_ACTION_MAX_ABS);
	let selectedHand = $state<string>('AKs');

	// Synchronized runout explorer (driven by Solution A's chance node, synced to B by canonical line)
	let runoutsA = $state<RunoutMatrix | null>(null);
	let runoutChanceNodeA = $state<number | null>(null);
	let runoutContextLabel = $state<string>('Synchronized 52-Card Runouts');
	let activeRunoutCard = $state<string | null>(null);
	let loadingRunouts = $state(false);
	let showRunouts = $state(false);

	let loadingPair = $state(false);
	let loadingNodes = $state(false);
	let errorMessage = $state<string | null>(null);

	// Optional 1-click ChipEV companion solver right from Compare
	let companionJob = $state<JobView | null>(null);
	let companionCancelling = $state(false);
	let companionError = $state<string | null>(null);
	let closeCompanionSse: (() => void) | null = null;

	let pairAbort: AbortController | null = null;
	let nodeAbort: AbortController | null = null;
	let runoutAbort: AbortController | null = null;
	let initialized = $state(false);
	let lastSyncedQuery = '';

	const setupHref = resolve('/setup');

	function parseUrl(search: string) {
		const sp = new URLSearchParams(search);
		const a = sp.get('a')?.trim() || null;
		const b = sp.get('b')?.trim() || null;
		const line = sp.get('line')?.trim() ?? '';
		const hand = sp.get('hand')?.trim() || null;
		const modeRaw = sp.get('mode')?.trim().toLowerCase() ?? '';
		const mode: CompareViewMode = VALID_MODES.includes(modeRaw as CompareViewMode)
			? (modeRaw as CompareViewMode)
			: 'side-by-side';
		const metricRaw = sp.get('metric')?.trim().toLowerCase() ?? '';
		const metric: DeltaMetric = VALID_METRICS.includes(metricRaw as DeltaMetric)
			? (metricRaw as DeltaMetric)
			: 'freq';
		const action = sp.get('action')?.trim() || null;
		const viewRaw = sp.get('view')?.trim().toLowerCase() ?? '';
		const view: GridOverlay = VALID_OVERLAYS.includes(viewRaw as GridOverlay)
			? (viewRaw as GridOverlay)
			: 'strategy';
		const playerRaw = sp.get('player');
		const player: Player | null = playerRaw === '0' ? 0 : playerRaw === '1' ? 1 : null;
		return { a, b, line, hand, mode, metric, action, view, player };
	}

	function buildQueryString(): string {
		const pairs: string[] = [];
		const aKey = detailA?.slug ?? solAId;
		const bKey = detailB?.slug ?? solBId;
		if (aKey) pairs.push(`a=${encodeURIComponent(aKey)}`);
		if (bKey) pairs.push(`b=${encodeURIComponent(bKey)}`);
		if (currentLine) pairs.push(`line=${encodeURIComponent(currentLine)}`);
		if (selectedHand) pairs.push(`hand=${encodeURIComponent(selectedHand)}`);
		pairs.push(`mode=${encodeURIComponent(viewMode)}`);
		if (viewMode === 'delta') {
			pairs.push(`metric=${encodeURIComponent(deltaMetric)}`);
			if (deltaMetric === 'freq') {
				pairs.push(`action=${encodeURIComponent(deltaActionKey)}`);
			}
		} else {
			pairs.push(`view=${encodeURIComponent(overlay)}`);
		}
		if (playerPinnedByUser) pairs.push(`player=${viewedPlayer}`);
		return pairs.length > 0 ? `?${pairs.join('&')}` : '';
	}

	async function syncUrl(replace: boolean): Promise<void> {
		if (typeof window === 'undefined' || !solAId || !solBId) return;
		const query = buildQueryString();
		if (query === window.location.search) {
			lastSyncedQuery = query;
			return;
		}
		lastSyncedQuery = query;
		const target = `${resolve('/compare')}${query}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		await goto(target, { replace, shallow: true, reset: false });
	}

	function workbenchHrefFor(sol: SolutionDetail | null, nodeId: number): string {
		if (!sol) return resolve('/');
		return `${resolve('/')}?sol=${encodeURIComponent(sol.slug ?? sol.id)}&node=${nodeId}&hand=${encodeURIComponent(selectedHand)}`;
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
							? `Synchronized runouts (after ${steps.join(' → ')})`
							: 'Deal next card (52 synchronized runouts)'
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
				lineLabel: `Synchronized runouts (after ${steps.join(' → ')})`
			};
		}
		return null;
	}

	async function loadSyncedNodes(
		targetNodeA: number,
		opts: {
			explicitLine?: string;
			explicitNodeB?: number;
			preserveHand?: boolean;
			syncHistory?: 'push' | 'replace' | 'none';
		} = {}
	): Promise<void> {
		if (!detailA || !detailB) return;
		const idA = detailA.id;
		const idB = detailB.id;
		nodeAbort?.abort();
		runoutAbort?.abort();
		const ac = new AbortController();
		nodeAbort = ac;
		loadingNodes = true;
		errorMessage = null;

		try {
			let resolvedNodeA = targetNodeA;
			if (opts.explicitLine !== undefined) {
				const resA = await resolveSolutionLine(idA, opts.explicitLine, ac.signal);
				if (ac.signal.aborted) return;
				resolvedNodeA = resA.node;
			}

			const reqPlayer = playerPinnedByUser ? viewedPlayer : undefined;
			const [sA, aA] = await Promise.all([
				getNodeSnapshot(idA, resolvedNodeA, reqPlayer, ac.signal),
				getNodeAnalysis(idA, resolvedNodeA, reqPlayer, ac.signal)
			]);
			if (ac.signal.aborted) return;

			const canonicalLine = sA.node.line ?? '';
			let targetNodeB = opts.explicitNodeB;
			let resB: ResolvedLineView | null = null;
			if (targetNodeB === undefined) {
				resB = await resolveSolutionLine(idB, canonicalLine, ac.signal);
				if (ac.signal.aborted) return;
				targetNodeB = resB.node;
			}

			const targetPlayerB = sA.player;
			const [sB, aB] = await Promise.all([
				getNodeSnapshot(idB, targetNodeB, targetPlayerB, ac.signal),
				getNodeAnalysis(idB, targetNodeB, targetPlayerB, ac.signal)
			]);
			if (ac.signal.aborted) return;

			nodeAId = sA.node.id;
			nodeBId = sB.node.id;
			currentLine = canonicalLine;
			viewedPlayer = sA.player;
			snapA = sA;
			analA = aA;
			snapB = sB;
			analB = aB;
			resolvedB = resB;

			// Keep selected hand live if current selection is absent in both
			const cellA = sA.grid.find((g) => g.label === selectedHand);
			const cellB = sB.grid.find((g) => g.label === selectedHand);
			if (
				!opts.preserveHand ||
				((cellA?.combo_count ?? 0) === 0 && (cellB?.combo_count ?? 0) === 0)
			) {
				const best = sA.grid.reduce(
					(acc, cell) => (cell.reach > acc.reach ? cell : acc),
					sA.grid[0]!
				);
				if ((cellA?.combo_count ?? 0) === 0 && (cellB?.combo_count ?? 0) === 0 && best) {
					selectedHand = best.label;
				}
			}

			// Ensure deltaActionKey is valid for this node
			const nextAlign = alignNodeActions(sA, sB);
			const validKeys = new Set<string>([
				DELTA_ACTION_MAX_ABS,
				DELTA_ACTION_AGGRESSIVE,
				...nextAlign.sharedKeys
			]);
			if (!validKeys.has(deltaActionKey)) {
				deltaActionKey =
					nextAlign.biggestShift?.key ??
					nextAlign.sharedKeys[0] ??
					(nextAlign.aggA !== null && nextAlign.aggB !== null
						? DELTA_ACTION_AGGRESSIVE
						: DELTA_ACTION_MAX_ABS);
			}

			// If units differ (ChipEV vs ICM) and metric was EV, switch cleanly to Δ Freq
			if (
				detailA.payoff_unit !== detailB.payoff_unit &&
				(deltaMetric === 'ev' || deltaMetric === 'ev_pct')
			) {
				deltaMetric = 'freq';
			}

			// Resolve synchronized chance node for 52-card runout switcher
			let nextChance: number | null = null;
			let nextLabel = 'Synchronized 52-Card Runouts';
			let dealtCard: string | null = null;
			if (sA.node.kind === 'chance') {
				nextChance = sA.node.id;
				nextLabel = `Deal ${sA.node.street === 'flop' ? 'Turn' : 'River'} card (syncs both solutions)`;
				showRunouts = true;
			} else {
				const lastChance = [...sA.path].reverse().find((s) => s.kind === 'chance');
				if (lastChance) {
					nextChance = lastChance.node;
					dealtCard = lastChance.card ?? null;
					nextLabel = dealtCard
						? `Sibling runouts (dealt ${dealtCard} · syncs both)`
						: 'Sibling runouts (syncs both)';
				} else if (sA.node.street !== 'river') {
					const upcoming = await findUpcomingChanceNode(idA, sA, ac.signal);
					if (ac.signal.aborted) return;
					if (upcoming) {
						nextChance = upcoming.chanceNode;
						nextLabel = upcoming.lineLabel;
					}
				}
			}
			runoutChanceNodeA = nextChance;
			runoutContextLabel = nextLabel;
			activeRunoutCard = dealtCard;
			loadingNodes = false;

			if (opts.syncHistory === 'push') await syncUrl(false);
			else if (opts.syncHistory === 'replace') await syncUrl(true);

			if (nextChance !== null) {
				const rAc = new AbortController();
				runoutAbort = rAc;
				loadingRunouts = true;
				try {
					const rm = await getNodeRunouts(idA, nextChance, { player: sA.player }, rAc.signal);
					if (!rAc.signal.aborted) runoutsA = rm;
				} catch {
					if (!rAc.signal.aborted) runoutsA = null;
				} finally {
					if (!rAc.signal.aborted) loadingRunouts = false;
				}
			} else {
				runoutsA = null;
				loadingRunouts = false;
			}
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				loadingNodes = false;
				errorMessage = err instanceof Error ? err.message : 'Failed to load compared nodes.';
			}
		}
	}

	async function loadPair(
		idOrSlugA: string,
		idOrSlugB: string,
		opts: { line?: string; preserveHand?: boolean; replaceUrl?: boolean } = {}
	): Promise<void> {
		if (!idOrSlugA || !idOrSlugB) return;
		pairAbort?.abort();
		const ac = new AbortController();
		pairAbort = ac;
		loadingPair = true;
		errorMessage = null;
		try {
			const [dA, dB] = await Promise.all([
				getSolution(idOrSlugA, ac.signal),
				getSolution(idOrSlugB, ac.signal)
			]);
			if (ac.signal.aborted) return;
			detailA = dA;
			detailB = dB;
			solAId = dA.id;
			solBId = dB.id;
			loadingPair = false;

			// Ensure selected solutions are present in dropdown catalog
			const haveIds = new Set(catalog.map((c) => c.id));
			const extras: SolutionSummary[] = [];
			if (!haveIds.has(dA.id)) extras.push(dA);
			if (!haveIds.has(dB.id) && dB.id !== dA.id) extras.push(dB);
			if (extras.length > 0) {
				catalog = [...extras, ...catalog];
			}

			await loadSyncedNodes(0, {
				explicitLine: opts.line ?? '',
				preserveHand: opts.preserveHand ?? true,
				syncHistory: opts.replaceUrl ? 'replace' : 'push'
			});
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				loadingPair = false;
				errorMessage =
					err instanceof ApiClientError
						? `${err.message} (${err.code})`
						: err instanceof Error
							? err.message
							: 'Could not load solutions to compare.';
			}
		}
	}

	function pickDefaultPair(items: readonly SolutionSummary[]): [string, string] | null {
		if (items.length === 0) return null;
		// Prefer a child-parent pair (locked re-solve, variant, or ChipEV/ICM companion)
		for (const item of items) {
			if (item.parent_solution_id && items.some((p) => p.id === item.parent_solution_id)) {
				return [item.parent_solution_id, item.id];
			}
		}
		// Otherwise pick two distinct featured/saved solutions
		if (items.length >= 2) {
			return [items[0]!.slug ?? items[0]!.id, items[1]!.slug ?? items[1]!.id];
		}
		const only = items[0]!.slug ?? items[0]!.id;
		return [only, only];
	}

	async function initCompare(): Promise<void> {
		loadingCatalog = true;
		errorMessage = null;
		try {
			const [listRes] = await Promise.all([
				listSolutions({ limit: 100 }),
				appSession.ensureLoaded()
			]);
			catalog = listRes.items;
			loadingCatalog = false;

			const parsed = parseUrl(window.location.search);
			viewMode = parsed.mode;
			deltaMetric = parsed.metric;
			overlay = parsed.view;
			if (parsed.action) deltaActionKey = parsed.action;
			if (parsed.hand) selectedHand = parsed.hand;
			if (parsed.player !== null) {
				viewedPlayer = parsed.player;
				playerPinnedByUser = true;
			}
			lastSyncedQuery = window.location.search;

			const def = pickDefaultPair(catalog);
			const a = parsed.a ?? def?.[0] ?? null;
			const b = parsed.b ?? def?.[1] ?? a;
			if (!a || !b) {
				errorMessage = 'No solutions available yet. Run a solve in New Spot to compare.';
				return;
			}

			await loadPair(a, b, {
				line: parsed.line,
				preserveHand: Boolean(parsed.hand),
				replaceUrl: true
			});
			initialized = true;
		} catch (err) {
			loadingCatalog = false;
			errorMessage = err instanceof Error ? err.message : 'Unable to load solution list.';
		}
	}

	function handleSelectNodeA(nextNodeId: number): void {
		playerPinnedByUser = false;
		void loadSyncedNodes(nextNodeId, { preserveHand: true, syncHistory: 'push' });
	}

	function handleSelectNodeBOnly(nextNodeB: number): void {
		if (!detailB) return;
		void loadSyncedNodes(nodeAId, {
			explicitNodeB: nextNodeB,
			preserveHand: true,
			syncHistory: 'none'
		});
	}

	function handleSwap(): void {
		if (!detailA || !detailB) return;
		void loadPair(detailB.slug ?? detailB.id, detailA.slug ?? detailA.id, {
			line: currentLine,
			preserveHand: true,
			replaceUrl: false
		});
	}

	function handleCompareVariantOfA(): void {
		if (!detailA) return;
		const cfgCopy = JSON.parse(JSON.stringify($state.snapshot(detailA.config))) as SolveConfig;
		appSession.stageSetupDraft({
			config: cfgCopy,
			storage: detailA.storage_mode,
			sourceTitle: detailA.title,
			originSpotFingerprint: computeSpotFingerprint(cfgCopy),
			parentSolutionId: detailA.id,
			compareWithSolutionId: detailA.id
		});
		void goto(setupHref);
	}

	function handleSelectPlayer(player: Player): void {
		playerPinnedByUser = true;
		viewedPlayer = player;
		void loadSyncedNodes(nodeAId, { preserveHand: true, syncHistory: 'replace' });
	}

	function handleSelectHand(label: string): void {
		selectedHand = label;
		void syncUrl(true);
	}

	function handleSelectMode(mode: CompareViewMode): void {
		viewMode = mode;
		void syncUrl(false);
	}

	function handleSelectOverlay(next: GridOverlay): void {
		overlay = next;
		void syncUrl(false);
	}

	function handleSelectMetric(m: DeltaMetric): void {
		deltaMetric = m;
		void syncUrl(false);
	}

	function handleSelectActionKey(k: string): void {
		deltaActionKey = k;
		void syncUrl(true);
	}

	function isTerminalStatus(status: JobView['status']): boolean {
		return status === 'completed' || status === 'cancelled' || status === 'failed';
	}

	function applyCompanionEvent(ev: JobEvent, icmSolId: string): void {
		if (!companionJob) return;
		if (
			isTerminalStatus(companionJob.status) &&
			(ev.type === 'queued' || ev.type === 'started' || ev.type === 'progress')
		) {
			return;
		}
		if (ev.type === 'queued') {
			companionJob = { ...companionJob, status: 'queued', queue_position: ev.position };
		} else if (ev.type === 'started') {
			companionJob = {
				...companionJob,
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
			companionJob = {
				...companionJob,
				status: 'running',
				latest: pt,
				progress: [...companionJob.progress, pt]
			};
		} else if (ev.type === 'completed') {
			companionJob = { ...companionJob, status: 'completed', result: ev.result };
			companionCancelling = false;
			void loadPair(ev.result.solution_id, icmSolId, {
				line: currentLine,
				preserveHand: true,
				replaceUrl: false
			});
		} else if (ev.type === 'cancelled') {
			companionJob = { ...companionJob, status: 'cancelled', result: ev.result };
			companionCancelling = false;
		} else if (ev.type === 'failed') {
			companionJob = { ...companionJob, status: 'failed', error: ev.error };
			companionCancelling = false;
		}
	}

	async function handleSolveChipEvCompanion(icmDetail: SolutionDetail): Promise<void> {
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to solve a ChipEV companion on feltprep.com.'
			);
			return;
		}
		companionError = null;
		companionCancelling = false;
		closeCompanionSse?.();
		try {
			const chipCfg = buildChipEvCompanionConfig($state.snapshot(icmDetail.config));
			const baseTitle = icmDetail.title.replace(/\s*\(ICM\)\s*$/i, '').trim();
			const job = await postSolve({
				config: chipCfg,
				storage: icmDetail.storage_mode,
				parent_solution_id: icmDetail.id,
				title: `${baseTitle} (ChipEV companion)`
			});
			companionJob = job;
			closeCompanionSse = subscribeJobEvents(job.events_url, {
				onSnapshot: (snapJob) => {
					const alreadyTerm = companionJob && isTerminalStatus(companionJob.status);
					const incomingTerm = isTerminalStatus(snapJob.status);
					if (alreadyTerm && !incomingTerm) return;
					companionJob = snapJob;
					if (incomingTerm) companionCancelling = false;
					if (snapJob.status === 'completed' && snapJob.result?.solution_id) {
						void loadPair(snapJob.result.solution_id, icmDetail.id, {
							line: currentLine,
							preserveHand: true,
							replaceUrl: false
						});
					}
				},
				onEvent: (ev) => applyCompanionEvent(ev, icmDetail.id)
			});
		} catch (err) {
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				companionError =
					err instanceof Error ? err.message : 'Unable to start ChipEV companion solve.';
			}
		}
	}

	async function handleCancelCompanion(): Promise<void> {
		if (!companionJob) return;
		companionCancelling = true;
		try {
			const updated = await cancelSolveJob(companionJob.id);
			companionJob = updated;
			if (isTerminalStatus(updated.status)) {
				companionCancelling = false;
				closeCompanionSse?.();
			}
		} catch {
			companionCancelling = false;
		}
	}

	function applySearchFromUrl(search: string): void {
		if (!initialized || search === lastSyncedQuery) return;
		lastSyncedQuery = search;
		const parsed = parseUrl(search);
		viewMode = parsed.mode;
		deltaMetric = parsed.metric;
		overlay = parsed.view;
		if (parsed.action) deltaActionKey = parsed.action;
		if (parsed.hand) selectedHand = parsed.hand;
		if (parsed.player !== null) {
			viewedPlayer = parsed.player;
			playerPinnedByUser = true;
		} else {
			playerPinnedByUser = false;
		}
		if (
			parsed.a &&
			parsed.b &&
			((parsed.a !== detailA?.id && parsed.a !== detailA?.slug) ||
				(parsed.b !== detailB?.id && parsed.b !== detailB?.slug))
		) {
			void loadPair(parsed.a, parsed.b, {
				line: parsed.line,
				preserveHand: true,
				replaceUrl: true
			});
		} else if (parsed.line !== currentLine) {
			void loadSyncedNodes(0, {
				explicitLine: parsed.line,
				preserveHand: true,
				syncHistory: 'none'
			});
		}
	}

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
		void initCompare();
	});

	onDestroy(() => {
		pairAbort?.abort();
		nodeAbort?.abort();
		runoutAbort?.abort();
		closeCompanionSse?.();
	});

	const configDiffs = $derived(
		detailA && detailB ? summarizeConfigDiff(detailA.config, detailB.config) : []
	);

	const alignment = $derived(alignNodeActions(snapA, snapB));

	const deltaGrid = $derived(
		computeDeltaGrid({
			snapA,
			snapB,
			analA,
			analB,
			alignment,
			metric: deltaMetric,
			actionKey: deltaActionKey,
			unitA: detailA?.payoff_unit ?? 'chips',
			unitB: detailB?.payoff_unit ?? 'chips',
			potRef: snapA?.node.pot ?? detailA?.pot ?? 0
		})
	);

	const comboDeltaRows = $derived(
		computeComboDeltas({
			snapA,
			snapB,
			analA,
			analB,
			cellLabel: selectedHand,
			alignment,
			unitA: detailA?.payoff_unit ?? 'chips',
			unitB: detailB?.payoff_unit ?? 'chips',
			potRef: snapA?.node.pot ?? detailA?.pot ?? 0
		})
	);

	// Detect ICM / ChipEV pair automatically
	const icmPair = $derived.by(() => {
		if (detailA?.payoff_unit === 'cste' && detailB?.payoff_unit === 'chips') {
			return { icm: detailA, chip: detailB, icmIsSideB: false };
		}
		if (detailB?.payoff_unit === 'cste' && detailA?.payoff_unit === 'chips') {
			return { icm: detailB, chip: detailA, icmIsSideB: true };
		}
		if (detailB?.payoff_unit === 'cste') {
			return { icm: detailB, chip: null, icmIsSideB: true };
		}
		if (detailA?.payoff_unit === 'cste') {
			return { icm: detailA, chip: null, icmIsSideB: false };
		}
		return null;
	});

	const boardCardsA = $derived(
		snapA?.node.board ?? (detailA?.board ? detailA.board.trim().split(/\s+/).filter(Boolean) : [])
	);
	const actingPlayerA = $derived(snapA?.node.kind === 'decision' ? (snapA.node.player ?? 0) : null);
	const unitA = $derived(formatUnitSuffix(detailA?.payoff_unit ?? 'chips'));
	const unitB = $derived(formatUnitSuffix(detailB?.payoff_unit ?? 'chips'));
	const lockedNodeIdsA = $derived(new Set((detailA?.meta.locks ?? []).map((l) => l.node)));

	function fmtSignedPts(val: number | null): string {
		if (val === null || !Number.isFinite(val)) return '—';
		const pts = val * 100;
		return `${pts > 0 ? '+' : ''}${pts.toFixed(1)}%`;
	}
</script>

<svelte:window onpopstate={handlePopState} />

<svelte:head>
	<title>
		{detailA && detailB
			? `Compare: ${detailA.title} vs ${detailB.title} — FeltPrep`
			: 'Side-by-Side Compare — FeltPrep'}
	</title>
</svelte:head>

<div class="fp-workbench">
	{#if companionError}
		<div class="fp-alert fp-alert-error" role="alert">{companionError}</div>
	{/if}

	{#if companionJob}
		<SolveProgressPanel
			job={companionJob}
			cancelling={companionCancelling}
			targetPct={icmPair?.icm.config.target_exploitability ?? null}
			onCancel={handleCancelCompanion}
			onOpenSolution={(chipId) => {
				closeCompanionSse?.();
				companionJob = null;
				if (icmPair) {
					void loadPair(chipId, icmPair.icm.id, { line: currentLine, preserveHand: true });
				}
			}}
			onDismiss={() => {
				closeCompanionSse?.();
				companionJob = null;
			}}
		/>
	{/if}

	<!-- Compare Header & Pair Selector -->
	<section class="fp-context-bar" aria-label="Side-by-side comparison controls">
		<div class="flex flex-wrap items-start justify-between gap-3">
			<div>
				<p class="fp-kicker">Synchronized Side-by-Side Workspace</p>
				<h1 class="fp-spot-title">Compare Solutions (A vs B)</h1>
			</div>

			<div class="fp-btn-row">
				<div class="fp-matrix-tabs" role="tablist" aria-label="Comparison layout mode">
					<button
						type="button"
						role="tab"
						class="fp-tab-pill"
						aria-selected={viewMode === 'side-by-side'}
						onclick={() => handleSelectMode('side-by-side')}
					>
						Side-by-Side Grids
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill"
						aria-selected={viewMode === 'delta'}
						onclick={() => handleSelectMode('delta')}
					>
						Delta Grid (B − A)
					</button>
				</div>

				<button
					type="button"
					class="fp-btn fp-btn-secondary fp-btn-sm"
					disabled={!detailA || !detailB || loadingPair}
					onclick={handleSwap}
				>
					Swap A ↔ B
				</button>

				{#if detailA}
					<button
						type="button"
						class="fp-btn fp-btn-primary fp-btn-sm"
						onclick={handleCompareVariantOfA}
					>
						Compare Variant of A
					</button>
				{/if}
			</div>
		</div>

		<div class="fp-compare-pickers">
			<div class="fp-field">
				<label class="fp-label" for="compare-select-a">Solution A (Baseline)</label>
				<select
					id="compare-select-a"
					class="fp-select"
					value={solAId}
					disabled={loadingCatalog || catalog.length === 0}
					onchange={(e) => {
						const nextA = (e.currentTarget as HTMLSelectElement).value;
						if (nextA && solBId) {
							void loadPair(nextA, solBId, { line: currentLine, preserveHand: true });
						}
					}}
				>
					{#each catalog as item (item.id)}
						<option value={item.id}>
							{item.title} · {item.board} ({streetLabel(item.street)}{item.payoff_unit === 'cste'
								? ' · ICM'
								: ''}{item.has_locks ? ' · Locked' : ''})
						</option>
					{/each}
				</select>
			</div>

			<div class="fp-field">
				<label class="fp-label" for="compare-select-b">Solution B (Comparison)</label>
				<select
					id="compare-select-b"
					class="fp-select"
					value={solBId}
					disabled={loadingCatalog || catalog.length === 0}
					onchange={(e) => {
						const nextB = (e.currentTarget as HTMLSelectElement).value;
						if (solAId && nextB) {
							void loadPair(solAId, nextB, { line: currentLine, preserveHand: true });
						}
					}}
				>
					{#each catalog as item (item.id)}
						<option value={item.id}>
							{item.title} · {item.board} ({streetLabel(item.street)}{item.payoff_unit === 'cste'
								? ' · ICM'
								: ''}{item.has_locks ? ' · Locked' : ''})
						</option>
					{/each}
				</select>
			</div>
		</div>

		{#if detailA && detailB}
			<!-- What Changed Diff Strip -->
			<div class="flex flex-wrap items-center gap-2" aria-label="Configuration differences">
				<span class="fp-help text-xs">Differences:</span>
				{#if configDiffs.length === 0}
					<span class="fp-badge-subtle">Identical spot configuration</span>
				{:else}
					{#each configDiffs as diff (diff.kind)}
						<span
							class={diff.kind === 'icm'
								? 'fp-badge-i16'
								: diff.kind === 'locks'
									? 'fp-badge-lock-pending'
									: 'fp-badge-subtle'}
							title={diff.detail}
						>
							{diff.label}: {diff.detail}
						</span>
					{/each}
				{/if}

				<div class="ml-auto fp-btn-row">
					<!-- eslint-disable svelte/no-navigation-without-resolve -->
					<a class="fp-badge-link" href={workbenchHrefFor(detailA, nodeAId)}>Open A in Workbench</a>
					<a class="fp-badge-link" href={workbenchHrefFor(detailB, nodeBId)}>Open B in Workbench</a>
					<!-- eslint-enable svelte/no-navigation-without-resolve -->
				</div>
			</div>

			<!-- Headline Comparison Stats (A vs B) -->
			<div class="fp-compare-summary-grid" aria-label="Headline equilibrium metrics comparison">
				<div class="fp-subpanel fp-section-stack gap-2">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex items-center gap-2">
							<span class="fp-badge-subtle">A</span>
							<strong class="text-sm">{detailA.title}</strong>
						</div>
						<div class="fp-card-row" role="group" aria-label={`Board A ${detailA.board}`}>
							{#each boardCardsA as card (card)}
								<img
									class="fp-playing-card fp-playing-card-xs"
									src={cardAssetPath(card)}
									alt={card}
									width="28"
									height="39"
								/>
							{/each}
						</div>
					</div>
					<div class="fp-combo-metrics num">
						<span>
							Pot {formatNumber(snapA?.node.pot ?? detailA.pot)}
							{unitA} · Eff
							{formatNumber(detailA.effective_stack)}
						</span>
						<span>
							OOP {formatEvShort(detailA.meta.root_evs.zero_sum[0])} / IP
							{formatEvShort(detailA.meta.root_evs.zero_sum[1])}
							{unitA}
						</span>
						<span>
							{detailA.metric === 'nashconv' ? 'NashConv' : 'Exploitability'}
							<strong>{formatNumber(detailA.meta.exploitability_pct_of_pot, 4)}%</strong>
							<span class="fp-badge-measured">measured</span>
						</span>
						<span>{detailA.iterations} iters</span>
					</div>
				</div>

				<div class="fp-subpanel fp-section-stack gap-2">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="flex items-center gap-2">
							<span class="fp-badge-subtle">B</span>
							<strong class="text-sm">{detailB.title}</strong>
						</div>
						<div class="flex flex-wrap gap-1">
							{#if detailB.payoff_unit === 'cste'}
								<span class="fp-badge-i16">ICM</span>
							{/if}
							{#if detailB.meta.locks.length > 0}
								<span class="fp-badge-lock-pending">{detailB.meta.locks.length} Locked</span>
							{/if}
							{#if resolvedB && !resolvedB.matched}
								<span class="fp-badge-lock-stale">Tree diverged</span>
							{:else}
								<span class="fp-badge-measured">Synced</span>
							{/if}
						</div>
					</div>
					<div class="fp-combo-metrics num">
						<span>
							Pot {formatNumber(snapB?.node.pot ?? detailB.pot)}
							{unitB} · Eff
							{formatNumber(detailB.effective_stack)}
						</span>
						<span>
							OOP {formatEvShort(detailB.meta.root_evs.zero_sum[0])} / IP
							{formatEvShort(detailB.meta.root_evs.zero_sum[1])}
							{unitB}
						</span>
						<span>
							{detailB.metric === 'nashconv' ? 'NashConv' : 'Exploitability'}
							<strong>{formatNumber(detailB.meta.exploitability_pct_of_pot, 4)}%</strong>
							<span class="fp-badge-measured">measured</span>
						</span>
						<span>{detailB.iterations} iters</span>
					</div>
				</div>
			</div>

			<!-- Synchronized Breadcrumb Navigation -->
			{#if snapA}
				<ActionBreadcrumb
					snapshot={snapA}
					lockedNodeIds={lockedNodeIdsA}
					onSelectNode={handleSelectNodeA}
				/>
			{/if}

			{#if resolvedB && !resolvedB.matched}
				<div class="fp-alert fp-alert-warn fp-section-stack gap-2" role="status">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<span>
							<strong>Tree divergence at <code>{resolvedB.mismatch_token || 'step'}</code>:</strong>
							Solution B does not offer that exact branch; synced to deepest common node
							<code>{resolvedB.resolved_line || 'root'}</code>
							({resolvedB.matched_steps}/{resolvedB.total_steps} steps matched).
						</span>
					</div>
					{#if snapB?.node.kind === 'decision' && snapB.node.actions && snapB.node.actions.length > 0}
						<div class="fp-pill-row items-center">
							<span class="fp-help text-xs">Step Solution B independently:</span>
							{#each snapB.node.actions as actB (actB.child)}
								<button
									type="button"
									class="fp-tab-pill fp-tab-pill-xs"
									onclick={() => handleSelectNodeBOnly(actB.child)}
								>
									B: {actB.short_code} ({actB.text})
								</button>
							{/each}
						</div>
					{/if}
				</div>
			{/if}

			{#if runoutChanceNodeA !== null}
				<div class="flex flex-wrap items-center justify-between gap-2">
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-sm"
						aria-expanded={showRunouts}
						onclick={() => {
							showRunouts = !showRunouts;
						}}
					>
						{showRunouts
							? 'Hide Synchronized 52-Card Runouts'
							: 'Show Synchronized 52-Card Runouts'}
					</button>
					{#if activeRunoutCard}
						<span class="fp-help num text-xs">
							Active runout card: <strong>{activeRunoutCard}</strong>
						</span>
					{/if}
				</div>
			{/if}
		{/if}
	</section>

	{#if showRunouts && runoutChanceNodeA !== null && detailA}
		<RunoutExplorer
			runouts={runoutsA}
			loading={loadingRunouts}
			contextLabel={runoutContextLabel}
			{activeRunoutCard}
			selectedComboLabel={null}
			filterByCombo={false}
			payoffUnit={detailA.payoff_unit}
			onToggleComboFilter={() => {}}
			onSelectRunoutNode={handleSelectNodeA}
		/>
	{/if}

	{#if errorMessage}
		<section class="fp-panel fp-alert-error" role="alert">
			<h2 class="fp-h2">Unable to load comparison</h2>
			<p class="fp-lead">{errorMessage}</p>
		</section>
	{:else if loadingPair || loadingCatalog}
		<section class="fp-panel" aria-label="Loading comparison">
			<p class="fp-lead">Loading solutions and synchronizing game trees…</p>
		</section>
	{:else if detailA && detailB && snapA && snapB}
		<!-- Tournament ICM vs ChipEV Companion Panel (rendered automatically when either side is ICM) -->
		{#if icmPair}
			<IcmComparisonPanel
				icmDetail={icmPair.icm}
				chipDetail={icmPair.chip}
				{alignment}
				icmIsSideB={icmPair.icmIsSideB}
				solvingCompanion={Boolean(
					companionJob && (companionJob.status === 'queued' || companionJob.status === 'running')
				)}
				onSolveCompanion={() => void handleSolveChipEvCompanion(icmPair.icm)}
			/>
		{/if}

		<!-- Range-Wide Action Frequency Shift Table -->
		{#if alignment.aligned.length > 0 && snapA.node.kind === 'decision' && snapB.node.kind === 'decision'}
			<section
				class="fp-panel fp-section-stack gap-2"
				aria-label="Range action frequency comparison"
			>
				<div class="flex flex-wrap items-center justify-between gap-2">
					<div>
						<p class="fp-kicker">Node Aggregate Frequency Shift (B − A)</p>
						<h2 class="fp-h2 mb-0">
							Range Action Comparison
							{#if alignment.biggestShift && alignment.biggestShift.delta !== null}
								<span class="fp-help font-normal num ml-2 text-sm">
									Biggest move: <strong>{alignment.biggestShift.label}</strong>
									<span
										class={alignment.biggestShift.delta > 0.005
											? 'fp-ev-pos'
											: alignment.biggestShift.delta < -0.005
												? 'fp-ev-neg'
												: ''}
									>
										({fmtSignedPts(alignment.biggestShift.delta)})
									</span>
								</span>
							{/if}
						</h2>
					</div>
					{#if !alignment.exactActionMatch && alignment.aggA !== null && alignment.aggB !== null}
						<span class="fp-badge-subtle num">
							Total Bet/Raise: {formatPct(alignment.aggA)} → {formatPct(alignment.aggB)} ({fmtSignedPts(
								alignment.aggDelta
							)})
						</span>
					{/if}
				</div>

				<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
				<div
					class="fp-table-wrap"
					role="region"
					tabindex="0"
					aria-label="Scrollable action frequency comparison table"
				>
					<table class="fp-action-shift-table num" aria-label="Action frequency comparison table">
						<thead>
							<tr>
								<th scope="col">Action</th>
								<th scope="col">Solution A</th>
								<th scope="col">Solution B</th>
								<th scope="col">Δ (B − A)</th>
								<th scope="col">A vs B Bar</th>
							</tr>
						</thead>
						<tbody>
							{#each alignment.aligned as item (item.key)}
								{@const isBiggest = alignment.biggestShift?.key === item.key}
								<tr class={isBiggest ? 'fp-compare-row-highlight' : ''}>
									<td>
										<span class="fp-action-kv">
											<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
												<rect x="0" y="0" width="10" height="10" rx="2" fill={item.visual.bg} />
											</svg>
											<strong>{item.shortCode}</strong>
											<span class="fp-help">{item.label}</span>
										</span>
									</td>
									<td>{formatPct(item.freqA)}</td>
									<td>{formatPct(item.freqB)}</td>
									<td
										class={(item.delta ?? 0) > 0.005
											? 'fp-ev-pos font-bold'
											: (item.delta ?? 0) < -0.005
												? 'fp-ev-neg font-bold'
												: ''}
									>
										{fmtSignedPts(item.delta)}
									</td>
									<td class="fp-compare-bar-cell">
										<svg
											class="fp-compare-dual-bar"
											viewBox="0 0 100 14"
											preserveAspectRatio="none"
											aria-hidden="true"
										>
											<rect x="0" y="0" width="100" height="6" rx="1" fill={HEATMAP_STOPS.empty} />
											<rect
												x="0"
												y="0"
												width={Math.max(0, Math.min(100, (item.freqA ?? 0) * 100))}
												height="6"
												rx="1"
												fill={item.visual.bg}
											/>
											<rect x="0" y="8" width="100" height="6" rx="1" fill={HEATMAP_STOPS.empty} />
											<rect
												x="0"
												y="8"
												width={Math.max(0, Math.min(100, (item.freqB ?? 0) * 100))}
												height="6"
												rx="1"
												fill={item.visual.bg}
											/>
										</svg>
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</section>
		{/if}

		<!-- Primary Comparison Surface: Side-by-Side OR Delta Grid -->
		{#if viewMode === 'side-by-side'}
			<div class="fp-compare-grids">
				<div class="fp-section-stack gap-2">
					<div class="flex items-center justify-between gap-2 px-1">
						<h2 class="fp-kicker m-0">Solution A · {detailA.title}</h2>
						<span class="fp-help num text-xs">
							Line: <code>{snapA.node.line || 'root'}</code>
						</span>
					</div>
					<StrategyGrid
						snapshot={snapA}
						analysis={analA}
						{overlay}
						{viewedPlayer}
						{selectedHand}
						payoffUnit={detailA.payoff_unit}
						onSelectHand={handleSelectHand}
						onSelectOverlay={handleSelectOverlay}
						onSelectPlayer={handleSelectPlayer}
					/>
				</div>

				<div class="fp-section-stack gap-2">
					<div class="flex items-center justify-between gap-2 px-1">
						<h2 class="fp-kicker m-0">Solution B · {detailB.title}</h2>
						<span class="fp-help num text-xs">
							Line: <code>{snapB.node.line || 'root'}</code>
						</span>
					</div>
					<StrategyGrid
						snapshot={snapB}
						analysis={analB}
						{overlay}
						{viewedPlayer}
						{selectedHand}
						payoffUnit={detailB.payoff_unit}
						onSelectHand={handleSelectHand}
						onSelectOverlay={handleSelectOverlay}
						onSelectPlayer={handleSelectPlayer}
					/>
				</div>
			</div>

			<ComboDeltaInspector
				{selectedHand}
				rows={comboDeltaRows}
				actionsA={snapA.node.actions ?? []}
				actionsB={snapB.node.actions ?? []}
				labelA={detailA.title}
				labelB={detailB.title}
				unitA={detailA.payoff_unit}
				unitB={detailB.payoff_unit}
			/>
		{:else}
			<div class="fp-studio-grid">
				<DeltaGrid
					{deltaGrid}
					{alignment}
					metric={deltaMetric}
					actionKey={deltaActionKey}
					{viewedPlayer}
					actingPlayer={actingPlayerA}
					{selectedHand}
					labelA={detailA.title}
					labelB={detailB.title}
					unitA={detailA.payoff_unit}
					unitB={detailB.payoff_unit}
					onSelectHand={handleSelectHand}
					onSelectMetric={handleSelectMetric}
					onSelectActionKey={handleSelectActionKey}
					onSelectPlayer={handleSelectPlayer}
				/>

				<div class="fp-inspector-stack">
					<ComboDeltaInspector
						{selectedHand}
						rows={comboDeltaRows}
						actionsA={snapA.node.actions ?? []}
						actionsB={snapB.node.actions ?? []}
						labelA={detailA.title}
						labelB={detailB.title}
						unitA={detailA.payoff_unit}
						unitB={detailB.payoff_unit}
					/>
				</div>
			</div>
		{/if}

		{#if loadingNodes}
			<p class="fp-help text-right m-0">Synchronizing nodes…</p>
		{/if}
	{/if}
</div>
