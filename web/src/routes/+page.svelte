<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { afterNavigate, goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';
	import ActionBreadcrumb from '#lib/components/ActionBreadcrumb.svelte';
	import BlockerInspectorPanel from '#lib/components/BlockerInspectorPanel.svelte';
	import ComboInspector from '#lib/components/ComboInspector.svelte';
	import EquityDistributionPanel from '#lib/components/EquityDistributionPanel.svelte';
	import HandCategoryPanel from '#lib/components/HandCategoryPanel.svelte';
	import IcmComparisonPanel from '#lib/components/IcmComparisonPanel.svelte';
	import NodeLockStudio from '#lib/components/NodeLockStudio.svelte';
	import RunoutExplorer from '#lib/components/RunoutExplorer.svelte';
	import SolveProgressPanel from '#lib/components/SolveProgressPanel.svelte';
	import StrategyGrid from '#lib/components/StrategyGrid.svelte';
	import {
		ApiClientError,
		cancelSolveJob,
		exportSolutionUrl,
		getFeaturedSolutions,
		getNodeAnalysis,
		getNodeBlockers,
		getNodeRunouts,
		getNodeSnapshot,
		getSolution,
		listSolutions,
		patchSolution,
		postSolutionExploit,
		postSolve,
		resumeSolution,
		subscribeJobEvents
	} from '#lib/solver/api.ts';
	import type {
		BlockerImpactView,
		ExploitResponse,
		JobEvent,
		JobView,
		NodeAnalysisView,
		NodeLockConfig,
		NodeSnapshot,
		Player,
		RunoutMatrix,
		SolutionDetail,
		SolutionSummary,
		SolveConfig
	} from '#lib/solver/api-types.ts';
	import { buildCategoryGridFilter, type ActiveCategoryFilter } from '#lib/solver/analytics.ts';
	import {
		comboToGridLabel,
		formatEvShort,
		formatNumber,
		formatPct,
		formatUnitSuffix,
		playerLabel,
		streetLabel,
		type GridOverlay
	} from '#lib/solver/grid.ts';
	import {
		buildGridFromFlatStrategy,
		buildNodeLocksForSolve,
		computeSpotFingerprint,
		type LockSelectionScope,
		type PendingNodeLock
	} from '#lib/solver/locks.ts';
	import { buildChipEvCompanionConfig } from '#lib/solver/compare.ts';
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
	let pendingComboFromUrl: string | null = null;
	let filterRunoutsByCombo = $state(false);

	let snapshot = $state<NodeSnapshot | null>(null);
	let analysis = $state<NodeAnalysisView | null>(null);
	let oopAnalysis = $state<NodeAnalysisView | null>(null);
	let ipAnalysis = $state<NodeAnalysisView | null>(null);
	let blockerImpact = $state<BlockerImpactView | null>(null);
	let loadingBlockers = $state(false);
	let activeAnalyticsTab = $state<'categories' | 'equity' | 'blockers'>('categories');
	let activeCategoryFilter = $state<ActiveCategoryFilter | null>(null);
	let runouts = $state<RunoutMatrix | null>(null);
	let runoutChanceNode = $state<number | null>(null);
	let runoutContextLabel = $state<string>('52-Card Runouts');
	let activeRunoutCard = $state<string | null>(null);

	let loadingSolution = $state(true);
	let loadingNode = $state(false);
	let loadingRunouts = $state(false);
	let errorMessage = $state<string | null>(null);

	// Solve Deeper (resume), Re-solve with Locks, & ICM ChipEV Companion live job state
	let resumeJob = $state<JobView | null>(null);
	let resumeCancelling = $state(false);
	let resumeError = $state<string | null>(null);
	let solvingLocked = $state(false);
	let solvingIcmCompanion = $state(false);
	let icmCompanionMatchId = $state<string | null>(null);
	let closeResumeSse: (() => void) | null = null;

	// Interactive Node Lock Studio & Instant Max-Exploit state (P3.2)
	let lockStudioOpen = $state(false);
	let pendingLocks = $state<PendingNodeLock[]>([]);
	let lockUndoStack = $state<PendingNodeLock[][]>([]);
	let lockRedoStack = $state<PendingNodeLock[][]>([]);
	let lockScope = $state<LockSelectionScope>('all');
	let selectedLockCells = $state<string[]>([]);
	let exploitReport = $state<ExploitResponse | null>(null);
	let exploitLoading = $state(false);
	let exploitError = $state<string | null>(null);
	let viewingExploitGrid = $state(false);
	let exploitAbort: AbortController | null = null;

	// Quick inline metadata editor for user-owned solutions
	let editingMeta = $state(false);
	let editTitle = $state('');
	let editTags = $state('');
	let editNotes = $state('');
	let savingMeta = $state(false);
	let metaFeedback = $state<string | null>(null);

	let nodeAbort: AbortController | null = null;
	let runoutAbort: AbortController | null = null;
	let blockerAbort: AbortController | null = null;
	let lastSyncedQuery = '';
	let initialized = $state(false);

	const setupHref = resolve('/setup');
	const compareHref = resolve('/compare');
	const trainHref = resolve('/train');
	const libraryHref = resolve('/library');

	function handleOpenTrainer(): void {
		if (!detail) return;
		const pairs = [`sol=${encodeURIComponent(detail.slug ?? detail.id)}`];
		if (snapshot?.node.kind === 'decision') {
			pairs.push(`node=${snapshot.node.id}`);
		}
		const target = `${trainHref}?${pairs.join('&')}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function matchComboQuery(
		combos: readonly { index: number; cards: string }[],
		raw: string
	): { index: number; cards: string } | null {
		const clean = raw.replace(/\s+/g, '');
		if (/^\d+$/.test(clean)) {
			const idx = Number.parseInt(clean, 10);
			return combos.find((c) => c.index === idx) ?? null;
		}
		if (clean.length !== 4) return null;
		const fwd = clean.toLowerCase();
		const rev = `${clean.slice(2, 4)}${clean.slice(0, 2)}`.toLowerCase();
		return (
			combos.find((c) => {
				const cc = c.cards.toLowerCase();
				return cc === fwd || cc === rev;
			}) ?? null
		);
	}

	function openComparePair(idA: string, idB: string, line = ''): void {
		const pairs = [`a=${encodeURIComponent(idA)}`, `b=${encodeURIComponent(idB)}`];
		if (line) pairs.push(`line=${encodeURIComponent(line)}`);
		if (selectedHand) pairs.push(`hand=${encodeURIComponent(selectedHand)}`);
		const target = `${compareHref}?${pairs.join('&')}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function parseUrlParams(search: string) {
		const sp = new URLSearchParams(search);
		const sol = sp.get('sol')?.trim() || null;
		const nodeRaw = sp.get('node');
		const node = nodeRaw !== null && /^\d+$/.test(nodeRaw) ? Number.parseInt(nodeRaw, 10) : 0;
		const hand = sp.get('hand')?.trim() || null;
		const combo = sp.get('combo')?.trim() || null;
		const viewRaw = sp.get('view')?.trim().toLowerCase() ?? '';
		const view: GridOverlay = VALID_OVERLAYS.includes(viewRaw as GridOverlay)
			? (viewRaw as GridOverlay)
			: 'strategy';
		const playerRaw = sp.get('player');
		const player: Player | null = playerRaw === '0' ? 0 : playerRaw === '1' ? 1 : null;
		return { sol, node, hand, combo, view, player };
	}

	function buildQueryString(
		sol: string | null,
		node: number,
		hand: string,
		combo: string | null,
		view: GridOverlay,
		player: Player | null
	): string {
		const pairs: string[] = [];
		if (sol) pairs.push(`sol=${encodeURIComponent(sol)}`);
		pairs.push(`node=${node}`);
		if (hand) pairs.push(`hand=${encodeURIComponent(hand)}`);
		if (combo) pairs.push(`combo=${encodeURIComponent(combo)}`);
		pairs.push(`view=${encodeURIComponent(view)}`);
		if (player !== null) pairs.push(`player=${player}`);
		return `?${pairs.join('&')}`;
	}

	async function syncUrl(replace: boolean): Promise<void> {
		if (typeof window === 'undefined' || !activeSolutionId) return;
		const activeComboCards =
			selectedComboIndex !== null
				? (snapshot?.combos.find((c) => c.index === selectedComboIndex)?.cards ?? null)
				: null;
		const query = buildQueryString(
			detail?.slug ?? activeSolutionId,
			currentNodeId,
			selectedHand,
			activeComboCards,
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
			pendingComboFromUrl = parsed.combo;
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
				preserveHand: Boolean(parsed.hand || parsed.combo),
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
		activeCategoryFilter = null;
		oopAnalysis = null;
		ipAnalysis = null;
		blockerImpact = null;
		try {
			const loaded = await getSolution(idOrSlug);
			const prevFp = detail ? computeSpotFingerprint($state.snapshot(detail.config)) : null;
			const nextFp = computeSpotFingerprint(loaded.config);
			if (loaded.id !== detail?.id || prevFp !== nextFp) {
				pendingLocks = [];
				lockUndoStack = [];
				lockRedoStack = [];
				selectedLockCells = [];
				exploitAbort?.abort();
				exploitReport = null;
				exploitError = null;
				viewingExploitGrid = false;
			}
			detail = loaded;
			activeSolutionId = loaded.id;
			currentNodeId = Math.max(0, Math.min(nodeId, Math.max(0, loaded.node_count - 1)));
			editTitle = loaded.title;
			editTags = loaded.tags.join(', ');
			editNotes = loaded.notes;
			icmCompanionMatchId = null;
			loadingSolution = false;

			if (loaded.payoff_unit === 'cste') {
				void listSolutions({ board: loaded.board, payoff_unit: 'chips', limit: 25 })
					.then((res) => {
						if (detail?.id !== loaded.id) return;
						const linked =
							res.items.find((s) => s.parent_solution_id === loaded.id) ??
							(loaded.parent_solution_id
								? res.items.find((s) => s.id === loaded.parent_solution_id)
								: undefined);
						icmCompanionMatchId = linked?.id ?? null;
					})
					.catch(() => {});
			}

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
			if (snap.player === 0) {
				oopAnalysis = anal;
			} else {
				ipAnalysis = anal;
			}
			if (snap.node.street === 'river' && activeCategoryFilter?.kind === 'draw') {
				activeCategoryFilter = null;
			}

			// Fetch opponent analysis (for OOP vs IP categories & equity curve) and blocker impact in parallel
			const oppPlayer: Player = snap.player === 0 ? 1 : 0;
			blockerAbort?.abort();
			const bac = new AbortController();
			blockerAbort = bac;
			loadingBlockers = true;
			void Promise.all([
				getNodeAnalysis(solId, nodeId, oppPlayer, bac.signal)
					.then((oppAnal) => {
						if (bac.signal.aborted) return;
						if (oppPlayer === 0) oopAnalysis = oppAnal;
						else ipAnalysis = oppAnal;
					})
					.catch(() => {}),
				getNodeBlockers(solId, nodeId, { player: snap.player }, bac.signal)
					.then((imp) => {
						if (bac.signal.aborted) return;
						blockerImpact = imp;
					})
					.catch((err) => {
						if ((err as Error).name !== 'AbortError') {
							blockerImpact = null;
						}
					})
					.finally(() => {
						if (!bac.signal.aborted) loadingBlockers = false;
					})
			]);

			// Resolve optional ?combo= deep-link (e.g. from Practice Trainer "Open in Workbench")
			if (pendingComboFromUrl) {
				const matchedCombo = matchComboQuery(snap.combos, pendingComboFromUrl);
				pendingComboFromUrl = null;
				if (matchedCombo) {
					selectedHand = comboToGridLabel(matchedCombo.cards);
					selectedComboIndex = matchedCombo.index;
				}
			}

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

	function handleSelectHandAndCombo(label: string, comboIdx: number): void {
		selectedHand = label;
		selectedComboIndex = comboIdx;
		void syncUrl(true);
		if (activeSolutionId && runoutChanceNode !== null) {
			void refreshRunouts(activeSolutionId, runoutChanceNode, viewedPlayer, comboIdx);
		}
	}

	function handleToggleCategoryFilter(next: ActiveCategoryFilter): void {
		if (
			activeCategoryFilter &&
			activeCategoryFilter.kind === next.kind &&
			activeCategoryFilter.key === next.key
		) {
			activeCategoryFilter = null;
		} else {
			activeCategoryFilter = next;
		}
	}

	async function handleSelectBlockerTarget(targetNode: number): Promise<void> {
		if (!activeSolutionId) return;
		blockerAbort?.abort();
		const bac = new AbortController();
		blockerAbort = bac;
		loadingBlockers = true;
		try {
			const imp = await getNodeBlockers(
				activeSolutionId,
				currentNodeId,
				{ player: viewedPlayer, targetNode },
				bac.signal
			);
			if (bac.signal.aborted) return;
			blockerImpact = imp;
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				blockerImpact = null;
			}
		} finally {
			if (!bac.signal.aborted) loadingBlockers = false;
		}
	}

	const categoryFilterResult = $derived(buildCategoryGridFilter(analysis, activeCategoryFilter));

	function handleSelectCombo(comboIdx: number | null): void {
		selectedComboIndex = comboIdx;
		if (comboIdx === null) {
			filterRunoutsByCombo = false;
		}
		void syncUrl(true);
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
		const cfgCopy = JSON.parse(JSON.stringify($state.snapshot(detail.config))) as SolveConfig;
		appSession.stageSetupDraft({
			config: cfgCopy,
			storage: detail.storage_mode,
			sourceTitle: detail.title,
			originSpotFingerprint: computeSpotFingerprint(cfgCopy),
			parentSolutionId: detail.id
		});
		void goto(setupHref);
	}

	function handleCompareVariant(): void {
		if (!detail) return;
		const cfgCopy = JSON.parse(JSON.stringify($state.snapshot(detail.config))) as SolveConfig;
		appSession.stageSetupDraft({
			config: cfgCopy,
			storage: detail.storage_mode,
			sourceTitle: detail.title,
			originSpotFingerprint: computeSpotFingerprint(cfgCopy),
			parentSolutionId: detail.id,
			compareWithSolutionId: detail.id
		});
		void goto(setupHref);
	}

	async function handleSolveChipEvCompanion(): Promise<void> {
		if (!detail || detail.payoff_unit !== 'cste') return;
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to solve a ChipEV companion on feltprep.com.'
			);
			return;
		}
		const icmId = detail.id;
		const activeLine = snapshot?.node.line ?? '';
		resumeError = null;
		resumeCancelling = false;
		solvingIcmCompanion = true;
		closeResumeSse?.();
		try {
			const chipCfg = buildChipEvCompanionConfig($state.snapshot(detail.config));
			const cleanTitle = detail.title.replace(/\s*\(ICM\)\s*$/i, '').trim();
			const job = await postSolve({
				config: chipCfg,
				storage: detail.storage_mode,
				parent_solution_id: icmId,
				title: `${cleanTitle} (ChipEV companion)`
			});
			resumeJob = job;
			closeResumeSse = subscribeJobEvents(job.events_url, {
				onSnapshot: (snapJob) => {
					const alreadyTerminal = resumeJob && isTerminalStatus(resumeJob.status);
					const incomingTerminal = isTerminalStatus(snapJob.status);
					if (alreadyTerminal && !incomingTerminal) return;
					resumeJob = snapJob;
					if (incomingTerminal) {
						resumeCancelling = false;
						solvingIcmCompanion = false;
					}
					if (snapJob.status === 'completed' && snapJob.result?.solution_id) {
						icmCompanionMatchId = snapJob.result.solution_id;
						openComparePair(snapJob.result.solution_id, icmId, activeLine);
					}
				},
				onEvent: (ev) => {
					if (ev.type === 'completed') {
						solvingIcmCompanion = false;
						resumeJob = resumeJob ? { ...resumeJob, status: 'completed', result: ev.result } : null;
						icmCompanionMatchId = ev.result.solution_id;
						openComparePair(ev.result.solution_id, icmId, activeLine);
						return;
					}
					if (ev.type === 'cancelled' || ev.type === 'failed') {
						solvingIcmCompanion = false;
					}
					applyResumeEvent(ev);
				}
			});
		} catch (err) {
			solvingIcmCompanion = false;
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				resumeError =
					err instanceof Error ? err.message : 'Unable to start ChipEV companion solve.';
			}
		}
	}

	const spotFingerprint = $derived(
		detail ? computeSpotFingerprint($state.snapshot(detail.config)) : ''
	);

	const lockedNodeIds = $derived(new Set((detail?.meta.locks ?? []).map((l) => l.node)));
	const pendingLockNodeIds = $derived(new Set(pendingLocks.map((l) => l.node)));
	const selectedLockCellSet = $derived(new Set(selectedLockCells));

	function clonePendingList(list: readonly PendingNodeLock[]): PendingNodeLock[] {
		return list.map((item) => ({
			...item,
			strategy: [...item.strategy],
			rangeFreqs: [...item.rangeFreqs]
		}));
	}

	function pushLockHistory(next: PendingNodeLock[]): void {
		const prev = clonePendingList(pendingLocks);
		lockUndoStack = [...lockUndoStack.slice(-39), prev];
		lockRedoStack = [];
		pendingLocks = next;
		exploitReport = null;
		exploitError = null;
		viewingExploitGrid = false;
	}

	function handleStageNodeLock(lock: PendingNodeLock): void {
		const existingIdx = pendingLocks.findIndex((l) => l.node === lock.node);
		const next =
			existingIdx >= 0
				? pendingLocks.map((l, i) => (i === existingIdx ? lock : l))
				: [...pendingLocks, lock];
		pushLockHistory(next);
	}

	function handleRemovePendingLock(nodeId: number): void {
		if (!pendingLocks.some((l) => l.node === nodeId)) return;
		pushLockHistory(pendingLocks.filter((l) => l.node !== nodeId));
	}

	function handleClearAllLocks(): void {
		if (pendingLocks.length === 0) return;
		pushLockHistory([]);
	}

	function handleUndoLock(): void {
		if (lockUndoStack.length === 0) return;
		const prev = lockUndoStack[lockUndoStack.length - 1]!;
		lockUndoStack = lockUndoStack.slice(0, -1);
		lockRedoStack = [...lockRedoStack.slice(-39), clonePendingList(pendingLocks)];
		pendingLocks = prev;
		exploitReport = null;
		viewingExploitGrid = false;
	}

	function handleRedoLock(): void {
		if (lockRedoStack.length === 0) return;
		const next = lockRedoStack[lockRedoStack.length - 1]!;
		lockRedoStack = lockRedoStack.slice(0, -1);
		lockUndoStack = [...lockUndoStack.slice(-39), clonePendingList(pendingLocks)];
		pendingLocks = next;
		exploitReport = null;
		viewingExploitGrid = false;
	}

	function handleToggleLockCell(label: string): void {
		if (selectedLockCells.includes(label)) {
			selectedLockCells = selectedLockCells.filter((c) => c !== label);
		} else {
			selectedLockCells = [...selectedLockCells, label];
		}
	}

	function handleAddCurrentHandCell(): void {
		if (!selectedHand || selectedLockCells.includes(selectedHand)) return;
		selectedLockCells = [...selectedLockCells, selectedHand];
	}

	async function handlePreviewExploit(hero?: Player, inspectNode?: number): Promise<void> {
		if (!detail) return;
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to preview Max-Exploit Best Response on feltprep.com.'
			);
			return;
		}
		exploitAbort?.abort();
		const ac = new AbortController();
		exploitAbort = ac;
		exploitLoading = true;
		exploitError = null;
		try {
			const overrides = pendingLocks
				.filter((l) => l.spotFingerprint === spotFingerprint)
				.map((l) => ({
					node: l.node,
					player: l.player,
					strategy: l.strategy
				}));
			const res = await postSolutionExploit(
				detail.id,
				{
					hero,
					locks: overrides,
					inspect_node: inspectNode
				},
				ac.signal
			);
			if (ac.signal.aborted) return;
			exploitReport = res;
			if (inspectNode !== undefined && res.inspected) {
				viewingExploitGrid = true;
				overlay = 'strategy';
			}
		} catch (err) {
			if ((err as Error).name === 'AbortError') return;
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				exploitError = err instanceof Error ? err.message : 'Unable to compute Max-Exploit.';
			}
		} finally {
			if (!ac.signal.aborted) {
				exploitLoading = false;
			}
		}
	}

	function mergedLockedConfigForSolve(): { config: SolveConfig; staleCount: number } | null {
		if (!detail) return null;
		const baseCfg = JSON.parse(JSON.stringify($state.snapshot(detail.config))) as SolveConfig;
		const { locks: newLocks, staleCount } = buildNodeLocksForSolve(pendingLocks, spotFingerprint);
		const byLine: Record<string, NodeLockConfig> = {};
		for (const existing of baseCfg.locks ?? []) {
			byLine[`${existing.player}:${existing.line}`] = existing;
		}
		for (const fresh of newLocks) {
			byLine[`${fresh.player}:${fresh.line}`] = fresh;
		}
		baseCfg.locks = Object.values(byLine);
		return { config: baseCfg, staleCount };
	}

	async function handleResolveWithLocks(): Promise<void> {
		if (!detail || pendingLocks.length === 0) return;
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to re-solve with node locks on feltprep.com.'
			);
			return;
		}
		const built = mergedLockedConfigForSolve();
		if (!built || !built.config.locks || built.config.locks.length === 0) {
			resumeError = 'No valid node locks are staged for the current spot.';
			return;
		}
		if (built.staleCount > 0) {
			resumeError = `${built.staleCount} stale lock(s) did not match the current spot and were excluded.`;
		} else {
			resumeError = null;
		}
		solvingLocked = true;
		resumeCancelling = false;
		closeResumeSse?.();
		try {
			const cleanBaseTitle = detail.title.replace(/\s*\(locked\)\s*$/i, '').trim();
			const job = await postSolve({
				config: built.config,
				storage: detail.storage_mode,
				parent_solution_id: detail.id,
				title: `${cleanBaseTitle} (locked)`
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
					if (incomingTerminal) {
						resumeCancelling = false;
						solvingLocked = false;
					}
					if (snapJob.status === 'completed' && snapJob.result?.solution_id) {
						lockStudioOpen = false;
						void openSolution(snapJob.result.solution_id, currentNodeId, {
							preserveHand: true,
							replaceUrl: false
						});
					}
				},
				onEvent: (ev) => {
					if (ev.type === 'completed' || ev.type === 'cancelled' || ev.type === 'failed') {
						solvingLocked = false;
					}
					if (ev.type === 'completed') {
						lockStudioOpen = false;
					}
					applyResumeEvent(ev);
				}
			});
		} catch (err) {
			solvingLocked = false;
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				resumeError = err instanceof Error ? err.message : 'Unable to start locked re-solve.';
			}
		}
	}

	function handleOpenInSetupWithLocks(): void {
		if (!detail) return;
		const built = mergedLockedConfigForSolve();
		if (!built) return;
		appSession.stageSetupDraft({
			config: built.config,
			storage: detail.storage_mode,
			sourceTitle: detail.title,
			originSpotFingerprint: spotFingerprint,
			parentSolutionId: detail.id
		});
		void goto(setupHref);
	}

	const activePendingLockHere = $derived.by(() => {
		const nodeId = snapshot?.node.id;
		if (nodeId === undefined) return null;
		return pendingLocks.find((l) => l.node === nodeId) ?? null;
	});

	const pendingLockPreviewGrid = $derived.by(() => {
		if (
			!snapshot ||
			!activePendingLockHere ||
			snapshot.node.kind !== 'decision' ||
			viewedPlayer !== snapshot.node.player
		) {
			return null;
		}
		return buildGridFromFlatStrategy(
			snapshot,
			activePendingLockHere.strategy,
			snapshot.node.actions?.length ?? 0
		);
	});

	const gridOverride = $derived.by(() => {
		if (viewingExploitGrid && exploitReport?.inspected) {
			const ins = exploitReport.inspected;
			return {
				grid: ins.grid,
				rangeFreqs: ins.br_freqs,
				actions: ins.actions,
				banner: `Viewing ${playerLabel(ins.player)} Max-Exploit Best Response at ${ins.line || 'root'} (Max Δ ${(ins.max_freq_delta * 100).toFixed(1)}%)`,
				dismissible: true
			};
		}
		if (pendingLockPreviewGrid && activePendingLockHere) {
			return {
				grid: pendingLockPreviewGrid,
				rangeFreqs: activePendingLockHere.rangeFreqs,
				actions: null,
				banner: `Previewing pending lock (${activePendingLockHere.summary}) — click Preview Max-Exploit or Re-solve with Locks`,
				dismissible: false
			};
		}
		return null;
	});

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
		pendingComboFromUrl = parsed.combo;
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
		} else if (parsed.combo && snapshot) {
			const matchedCombo = matchComboQuery(snapshot.combos, parsed.combo);
			pendingComboFromUrl = null;
			if (matchedCombo) {
				selectedHand = comboToGridLabel(matchedCombo.cards);
				selectedComboIndex = matchedCombo.index;
			}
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
		blockerAbort?.abort();
		exploitAbort?.abort();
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
							{#if detail.meta.locks.length > 0}
								<span class="fp-badge-lock-pending">
									{detail.meta.locks.length} Locked {detail.meta.locks.length === 1
										? 'Node'
										: 'Nodes'}
								</span>
							{/if}
							{#if detail.parent_solution_id}
								<button
									type="button"
									class="fp-badge-link"
									onclick={() => {
										if (detail?.parent_solution_id) {
											void openSolution(detail.parent_solution_id, 0);
										}
									}}
								>
									← Parent Spot
								</button>
								<button
									type="button"
									class="fp-badge-link"
									onclick={() => {
										if (detail?.parent_solution_id) {
											openComparePair(
												detail.parent_solution_id,
												detail.id,
												snapshot?.node.line ?? ''
											);
										}
									}}
								>
									Compare vs Parent
								</button>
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
						onclick={handleOpenTrainer}
					>
						Train Spot
					</button>
					<button
						type="button"
						class="fp-btn fp-btn-secondary fp-btn-sm"
						onclick={handleCompareVariant}
					>
						Compare Variant
					</button>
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

		{#if detail && detail.meta.locks.length > 0}
			<div
				class="fp-pill-row items-center"
				role="group"
				aria-label="Persisted node locks in this solution"
			>
				<span class="fp-help">Locked nodes:</span>
				{#each detail.meta.locks as savedLock (savedLock.node)}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-xs"
						aria-pressed={currentNodeId === savedLock.node}
						onclick={() => handleSelectNode(savedLock.node)}
					>
						{playerLabel(savedLock.player)} · {savedLock.line ? savedLock.line : 'root'}
					</button>
				{/each}
			</div>
		{/if}

		{#if snapshot}
			<ActionBreadcrumb
				{snapshot}
				{lockedNodeIds}
				{pendingLockNodeIds}
				{lockStudioOpen}
				onSelectNode={handleSelectNode}
				onToggleLockStudio={() => {
					lockStudioOpen = !lockStudioOpen;
					if (!lockStudioOpen) {
						viewingExploitGrid = false;
					} else if (snapshot?.node.kind === 'decision' && snapshot.node.player !== undefined) {
						if (viewedPlayer !== snapshot.node.player) {
							handleSelectPlayer(snapshot.node.player);
						}
					}
				}}
			/>
		{/if}
	</section>

	{#if lockStudioOpen && snapshot && detail}
		<NodeLockStudio
			solutionId={detail.id}
			{snapshot}
			{analysis}
			payoffUnit={detail.payoff_unit}
			{selectedHand}
			{selectedComboIndex}
			{pendingLocks}
			savedLocks={detail.meta.locks}
			{spotFingerprint}
			canUndo={lockUndoStack.length > 0}
			canRedo={lockRedoStack.length > 0}
			{lockScope}
			{selectedLockCells}
			{exploitReport}
			{exploitLoading}
			{exploitError}
			{viewingExploitGrid}
			{solvingLocked}
			onScopeChange={(s) => {
				lockScope = s;
			}}
			onClearSelectedCells={() => {
				selectedLockCells = [];
			}}
			onAddCurrentHandCell={handleAddCurrentHandCell}
			onStageNodeLock={handleStageNodeLock}
			onRemovePendingLock={handleRemovePendingLock}
			onClearAllLocks={handleClearAllLocks}
			onUndo={handleUndoLock}
			onRedo={handleRedoLock}
			onJumpNode={handleSelectNode}
			onPreviewExploit={(h, nid) => void handlePreviewExploit(h, nid)}
			onToggleViewExploitGrid={(enabled) => {
				viewingExploitGrid = enabled;
				if (enabled) overlay = 'strategy';
			}}
			onResolveWithLocks={() => void handleResolveWithLocks()}
			onOpenInSetupWithLocks={handleOpenInSetupWithLocks}
			onClose={() => {
				lockStudioOpen = false;
				viewingExploitGrid = false;
			}}
		/>
	{/if}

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
		{#if detail.payoff_unit === 'cste' && detail.meta.tournament}
			<IcmComparisonPanel
				icmDetail={detail}
				companionMatchId={icmCompanionMatchId}
				solvingCompanion={solvingIcmCompanion}
				onSolveCompanion={() => void handleSolveChipEvCompanion()}
				onOpenCompanionCompare={(chipId, icmId) =>
					openComparePair(chipId, icmId, snapshot?.node.line ?? '')}
			/>
		{/if}

		<div class="fp-studio-grid">
			<StrategyGrid
				{snapshot}
				{analysis}
				{overlay}
				{viewedPlayer}
				{selectedHand}
				payoffUnit={detail.payoff_unit}
				overrideGrid={gridOverride?.grid ?? null}
				overrideRangeFreqs={gridOverride?.rangeFreqs ?? null}
				overrideActions={gridOverride?.actions ?? null}
				overrideBanner={gridOverride?.banner ?? null}
				onDismissOverride={gridOverride?.dismissible
					? () => {
							viewingExploitGrid = false;
						}
					: undefined}
				lockCellSelectionMode={lockStudioOpen && lockScope === 'cells'}
				selectedLockCells={selectedLockCellSet}
				onToggleLockCell={handleToggleLockCell}
				filteredHandLabels={categoryFilterResult?.handLabels ?? null}
				categoryFilterLabel={activeCategoryFilter?.label ?? null}
				categoryFilterSummary={categoryFilterResult
					? `${categoryFilterResult.handLabels.size} cells · ${formatPct(categoryFilterResult.rangePct, 1)} range`
					: null}
				onClearCategoryFilter={() => {
					activeCategoryFilter = null;
				}}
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

		<!-- Study Analytics Studio: Hand Categories, Equity & EQR, Blocker Impact (P3.4) -->
		<section class="fp-panel fp-analytics-studio" aria-label="Range analytics studio">
			<div class="fp-analytics-tabs-bar">
				<div>
					<p class="fp-kicker mb-0">Range Analytics Studio</p>
					<h2 class="fp-h2 mb-0">Categories, Equity Distribution &amp; Blockers</h2>
				</div>
				<div class="fp-matrix-tabs" role="tablist" aria-label="Study analytics view">
					<button
						type="button"
						role="tab"
						class="fp-tab-pill"
						aria-selected={activeAnalyticsTab === 'categories'}
						onclick={() => {
							activeAnalyticsTab = 'categories';
						}}
					>
						Hand Categories
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill"
						aria-selected={activeAnalyticsTab === 'equity'}
						onclick={() => {
							activeAnalyticsTab = 'equity';
						}}
					>
						Equity &amp; EQR
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill"
						aria-selected={activeAnalyticsTab === 'blockers'}
						onclick={() => {
							activeAnalyticsTab = 'blockers';
						}}
					>
						Blocker Impact
					</button>
				</div>
			</div>

			{#if activeAnalyticsTab === 'categories'}
				<HandCategoryPanel
					{snapshot}
					{oopAnalysis}
					{ipAnalysis}
					{viewedPlayer}
					payoffUnit={detail.payoff_unit}
					activeFilter={activeCategoryFilter}
					onToggleFilter={handleToggleCategoryFilter}
					onClearFilter={() => {
						activeCategoryFilter = null;
					}}
					onSelectPlayer={handleSelectPlayer}
				/>
			{:else if activeAnalyticsTab === 'equity'}
				<EquityDistributionPanel
					{oopAnalysis}
					{ipAnalysis}
					{viewedPlayer}
					{selectedHand}
					payoffUnit={detail.payoff_unit}
					onSelectHand={handleSelectHand}
					onSelectPlayer={handleSelectPlayer}
				/>
			{:else}
				<BlockerInspectorPanel
					impact={blockerImpact}
					loading={loadingBlockers}
					{viewedPlayer}
					{selectedHand}
					{selectedComboIndex}
					onSelectTargetNode={(tn) => void handleSelectBlockerTarget(tn)}
					onSelectHandAndCombo={handleSelectHandAndCombo}
				/>
			{/if}
		</section>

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
