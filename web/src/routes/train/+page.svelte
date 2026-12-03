<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';
	import ActionBreadcrumb from '#lib/components/ActionBreadcrumb.svelte';
	import {
		ApiClientError,
		getDrillSpot,
		getFeaturedSolutions,
		getNodeSnapshot,
		getSolution,
		listSolutions
	} from '#lib/solver/api.ts';
	import type {
		ActionView,
		DrillSpotView,
		NodeSnapshot,
		Player,
		SolutionDetail,
		SolutionSummary,
		Street
	} from '#lib/solver/api-types.ts';
	import {
		actionVisual,
		cardRank,
		cardSuit,
		drawTagList,
		formatActionText,
		formatEqr,
		formatEvShort,
		formatNumber,
		formatPct,
		formatSigned,
		formatUnitSuffix,
		madeCategoryLabel,
		playerLabel,
		splitComboCards,
		streetLabel,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';
	import {
		availableStreetsForStart,
		buildWorkbenchQueryForDrill,
		computeSessionStats,
		createHistoryEntry,
		DRILL_GRADE_META,
		DRILL_GRADE_ORDER,
		normalizePinnedCombo,
		recentExcludePairs,
		summarizeDrillLine,
		type DrillHistoryEntry
	} from '#lib/solver/trainer.ts';

	const workbenchHref = resolve('/');
	const libraryHref = resolve('/library');

	// Available solutions & active solution
	let solutions = $state<SolutionSummary[]>([]);
	let activeSolutionKey = $state<string | null>(null);
	let detail = $state<SolutionDetail | null>(null);
	let loadingSolutions = $state(true);

	// Drill filters
	let scopeMode = $state<'tree' | 'node'>('tree');
	let heroFilter = $state<'any' | '0' | '1'>('any');
	let streetFilter = $state<Street | ''>('');
	let closeOnly = $state(false);
	let pinnedComboInput = $state('');
	let activePinnedCombo = $state<string | null>(null);
	let comboInputError = $state<string | null>(null);

	// Specific-node explorer state
	let pickerNodeId = $state<number>(0);
	let pickerSnapshot = $state<NodeSnapshot | null>(null);
	let pickerLoading = $state(false);
	let nodePickerExpanded = $state(false);

	// Active drill hand & reveal state
	let activeSpot = $state<DrillSpotView | null>(null);
	let chosenActionIndex = $state<number | null>(null);
	let viewingHistoryEntry = $state<DrillHistoryEntry | null>(null);
	let dealing = $state(false);
	let dealError = $state<string | null>(null);

	// Session history (newest first)
	let history = $state<DrillHistoryEntry[]>([]);
	let nextHistoryId = 1;

	let dealAbort: AbortController | null = null;
	let pickerAbort: AbortController | null = null;

	const displayedSpot = $derived<DrillSpotView | null>(
		viewingHistoryEntry ? viewingHistoryEntry.spot : activeSpot
	);
	const displayedChoice = $derived<number | null>(
		viewingHistoryEntry ? viewingHistoryEntry.chosenIndex : chosenActionIndex
	);
	const isRevealed = $derived(displayedSpot !== null && displayedChoice !== null);

	const sessionStats = $derived(computeSessionStats(history));

	const gradeBarSegments = $derived.by(() => {
		const total = sessionStats.hands;
		if (total === 0) return [];
		let x = 0;
		const segs: Array<{
			grade: (typeof DRILL_GRADE_ORDER)[number];
			x: number;
			width: number;
			fill: string;
			count: number;
		}> = [];
		for (const grade of DRILL_GRADE_ORDER) {
			const count = sessionStats.gradeCounts[grade];
			if (count <= 0) continue;
			const width = (100 * count) / total;
			segs.push({ grade, x, width, fill: DRILL_GRADE_META[grade].barFill, count });
			x += width;
		}
		return segs;
	});

	const availableStreets = $derived<Street[]>(
		detail ? availableStreetsForStart(detail.street) : ['turn', 'river']
	);

	const heroCards = $derived<[string, string] | null>(
		displayedSpot ? splitComboCards(displayedSpot.cards) : null
	);

	const actionViews = $derived<readonly ActionView[]>(
		displayedSpot ? displayedSpot.actions.map((a) => a.action) : []
	);

	const actionRows = $derived.by(() => {
		if (!displayedSpot) return [];
		return displayedSpot.actions.map((opt) => {
			const vis = actionVisual(opt.action, actionViews);
			const rangeFreq =
				opt.index < displayedSpot.range_action_freqs.length
					? (displayedSpot.range_action_freqs[opt.index] ?? null)
					: null;
			return {
				opt,
				vis,
				rangeFreq,
				isBest: opt.index === displayedSpot.best_action_index,
				isChosen: displayedChoice === opt.index,
				gradeMeta: DRILL_GRADE_META[opt.grade]
			};
		});
	});

	const chosenOption = $derived(
		displayedSpot && displayedChoice !== null
			? (displayedSpot.actions[displayedChoice] ?? null)
			: null
	);

	const bestOption = $derived(
		displayedSpot ? (displayedSpot.actions[displayedSpot.best_action_index] ?? null) : null
	);

	const displayedDrawTags = $derived(
		displayedSpot ? drawTagList(displayedSpot.category.draws) : []
	);

	const displayedUnit = $derived(
		displayedSpot
			? formatUnitSuffix(displayedSpot.payoff_unit)
			: detail
				? formatUnitSuffix(detail.payoff_unit)
				: 'bb'
	);

	const activeWorkbenchUrl = $derived.by(() => {
		if (displayedSpot && activeSolutionKey) {
			const solKey = viewingHistoryEntry?.solutionKey ?? activeSolutionKey;
			return `${workbenchHref}${buildWorkbenchQueryForDrill(solKey, displayedSpot)}`;
		}
		if (activeSolutionKey) {
			return `${workbenchHref}?sol=${encodeURIComponent(activeSolutionKey)}`;
		}
		return workbenchHref;
	});

	const spr = $derived.by(() => {
		if (!displayedSpot) return 0;
		const eff = Math.min(displayedSpot.node.stacks[0], displayedSpot.node.stacks[1]);
		return displayedSpot.node.pot > 0 ? eff / displayedSpot.node.pot : 0;
	});

	const effectiveRemaining = $derived(
		displayedSpot ? Math.min(displayedSpot.node.stacks[0], displayedSpot.node.stacks[1]) : 0
	);

	function parseTrainerUrlParams(search: string) {
		const sp = new URLSearchParams(search);
		const sol = sp.get('sol')?.trim() || null;
		const nodeRaw = sp.get('node');
		const node = nodeRaw !== null && /^\d+$/.test(nodeRaw) ? Number.parseInt(nodeRaw, 10) : null;
		const comboRaw = sp.get('combo')?.trim() || null;
		const combo = comboRaw ? normalizePinnedCombo(comboRaw) : null;
		const heroRaw = sp.get('hero');
		const hero: 'any' | '0' | '1' = heroRaw === '0' ? '0' : heroRaw === '1' ? '1' : 'any';
		const close = sp.get('close_only') === 'true' || sp.get('close_only') === '1';
		return { sol, node, combo, hero, close };
	}

	async function loadPickerNode(solKey: string, nodeId: number): Promise<void> {
		pickerAbort?.abort();
		const ac = new AbortController();
		pickerAbort = ac;
		pickerLoading = true;
		try {
			const snap = await getNodeSnapshot(solKey, nodeId, undefined, ac.signal);
			if (ac.signal.aborted) return;
			pickerSnapshot = snap;
			pickerNodeId = snap.node.id;
			if (snap.node.kind === 'decision' && snap.node.player !== undefined) {
				heroFilter = String(snap.node.player) as '0' | '1';
			}
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				pickerSnapshot = null;
			}
		} finally {
			if (!ac.signal.aborted) pickerLoading = false;
		}
	}

	async function selectSolution(
		solKey: string,
		opts: { initialNode?: number | null; autoDeal?: boolean } = {}
	): Promise<void> {
		activeSolutionKey = solKey;
		dealError = null;
		viewingHistoryEntry = null;
		try {
			const loaded = await getSolution(solKey);
			detail = loaded;
			const streets = availableStreetsForStart(loaded.street);
			if (streetFilter && !streets.includes(streetFilter)) {
				streetFilter = '';
			}
			const startNode =
				opts.initialNode !== undefined && opts.initialNode !== null
					? Math.max(0, Math.min(opts.initialNode, Math.max(0, loaded.node_count - 1)))
					: 0;
			pickerNodeId = startNode;
			await loadPickerNode(solKey, startNode);
			if (opts.autoDeal !== false) {
				await dealNextHand();
			}
		} catch (err) {
			dealError =
				err instanceof ApiClientError
					? `${err.message} (${err.code})`
					: err instanceof Error
						? err.message
						: 'Unable to load solution for training.';
		}
	}

	async function dealNextHand(): Promise<void> {
		if (!activeSolutionKey) return;
		if (scopeMode === 'node' && pickerSnapshot && pickerSnapshot.node.kind !== 'decision') {
			dealError =
				'The selected tree node is not a decision node. Step to a decision node (or switch to Whole Tree) to deal a hand.';
			return;
		}
		dealAbort?.abort();
		const ac = new AbortController();
		dealAbort = ac;
		dealing = true;
		dealError = null;
		viewingHistoryEntry = null;
		chosenActionIndex = null;

		try {
			const heroParam: Player | null =
				scopeMode === 'node' ? null : heroFilter === '0' ? 0 : heroFilter === '1' ? 1 : null;

			const spot = await getDrillSpot(
				activeSolutionKey,
				{
					hero: heroParam,
					street: scopeMode === 'tree' ? streetFilter : null,
					node: scopeMode === 'node' ? pickerNodeId : null,
					closeOnly,
					combo: activePinnedCombo,
					exclude: activePinnedCombo ? [] : recentExcludePairs(history, activeSolutionKey, 24)
				},
				ac.signal
			);
			if (ac.signal.aborted) return;
			activeSpot = spot;
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				activeSpot = null;
				dealError =
					err instanceof ApiClientError
						? err.message
						: err instanceof Error
							? err.message
							: 'Could not deal a practice hand.';
			}
		} finally {
			if (!ac.signal.aborted) dealing = false;
		}
	}

	function handleChooseAction(actionIdx: number): void {
		if (!activeSpot || chosenActionIndex !== null || viewingHistoryEntry !== null) return;
		if (actionIdx < 0 || actionIdx >= activeSpot.actions.length) return;
		chosenActionIndex = actionIdx;
		const solKey = activeSolutionKey ?? detail?.slug ?? detail?.id ?? '';
		const solTitle = detail?.title ?? solKey;
		const entry = createHistoryEntry(nextHistoryId++, solKey, solTitle, activeSpot, actionIdx);
		history = [entry, ...history];
	}

	function handleApplyPinnedCombo(ev?: SubmitEvent): void {
		ev?.preventDefault();
		comboInputError = null;
		const trimmed = pinnedComboInput.trim();
		if (!trimmed) {
			activePinnedCombo = null;
			void dealNextHand();
			return;
		}
		const normalized = normalizePinnedCombo(trimmed);
		if (!normalized) {
			comboInputError = 'Enter two distinct cards like AhKd or Ts9s.';
			return;
		}
		pinnedComboInput = normalized;
		activePinnedCombo = normalized;
		void dealNextHand();
	}

	function handleClearPinnedCombo(): void {
		pinnedComboInput = '';
		activePinnedCombo = null;
		comboInputError = null;
		void dealNextHand();
	}

	function handleScopeChange(nextScope: 'tree' | 'node'): void {
		if (scopeMode === nextScope) return;
		scopeMode = nextScope;
		if (nextScope === 'node') {
			nodePickerExpanded = true;
			if (pickerSnapshot?.node.kind === 'decision' && pickerSnapshot.node.player !== undefined) {
				heroFilter = String(pickerSnapshot.node.player) as '0' | '1';
			}
		} else {
			heroFilter = 'any';
		}
		void dealNextHand();
	}

	async function handlePickerSelectNode(nodeId: number): Promise<void> {
		if (!activeSolutionKey) return;
		await loadPickerNode(activeSolutionKey, nodeId);
		if (scopeMode === 'node' && pickerSnapshot?.node.kind === 'decision') {
			await dealNextHand();
		}
	}

	function handleResetSession(): void {
		history = [];
		viewingHistoryEntry = null;
	}

	function handleKeydown(ev: KeyboardEvent): void {
		if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
		const target = ev.target as HTMLElement | null;
		if (
			target &&
			(target.tagName === 'INPUT' ||
				target.tagName === 'TEXTAREA' ||
				target.tagName === 'SELECT' ||
				target.isContentEditable)
		) {
			return;
		}

		// Number keys 1..9 choose an action while a fresh spot awaits a decision
		if (activeSpot && chosenActionIndex === null && viewingHistoryEntry === null && !dealing) {
			if (/^[1-9]$/.test(ev.key)) {
				const idx = Number.parseInt(ev.key, 10) - 1;
				if (idx < activeSpot.actions.length) {
					ev.preventDefault();
					handleChooseAction(idx);
					return;
				}
			}
		}

		// Space or N deals next hand once revealed (or returns from reviewing history)
		if ((ev.key === ' ' || ev.key === 'n' || ev.key === 'N') && !dealing) {
			if (isRevealed || viewingHistoryEntry !== null) {
				ev.preventDefault();
				void dealNextHand();
			}
		}
	}

	async function initTrainer(): Promise<void> {
		loadingSolutions = true;
		dealError = null;
		try {
			const [listRes, featRes] = await Promise.all([
				listSolutions({ limit: 100 }),
				getFeaturedSolutions(),
				appSession.ensureLoaded()
			]);
			const seenIds: Record<string, true> = {};
			const merged: SolutionSummary[] = [];
			for (const item of [...listRes.items, ...featRes.items]) {
				if (seenIds[item.id]) continue;
				seenIds[item.id] = true;
				merged.push(item);
			}
			solutions = merged;

			const parsed = parseTrainerUrlParams(window.location.search);
			if (parsed.node !== null) {
				scopeMode = 'node';
				nodePickerExpanded = true;
			}
			if (parsed.hero !== 'any') heroFilter = parsed.hero;
			if (parsed.close) closeOnly = true;
			if (parsed.combo) {
				pinnedComboInput = parsed.combo;
				activePinnedCombo = parsed.combo;
			}

			const initialKey =
				parsed.sol ??
				featRes.default?.slug ??
				featRes.default?.id ??
				merged[0]?.slug ??
				merged[0]?.id ??
				null;

			loadingSolutions = false;
			if (!initialKey) {
				dealError = 'No solved spots are available to train yet.';
				return;
			}
			await selectSolution(initialKey, { initialNode: parsed.node, autoDeal: true });
		} catch (err) {
			loadingSolutions = false;
			dealError = err instanceof Error ? err.message : 'Unable to initialize Practice Trainer.';
		}
	}

	onMount(() => {
		void initTrainer();
	});

	onDestroy(() => {
		dealAbort?.abort();
		pickerAbort?.abort();
	});
</script>

<svelte:window onkeydown={handleKeydown} />

<svelte:head>
	<title
		>{detail
			? `Train · ${detail.board} (${detail.title}) — FeltPrep`
			: 'Practice Trainer — FeltPrep'}</title
	>
</svelte:head>

<div class="fp-train-page">
	<!-- Top Controls & Filter Bar -->
	<section class="fp-panel fp-train-controls" aria-label="Trainer spot and drill filters">
		<div class="fp-train-header-row">
			<div>
				<p class="fp-kicker">Exact Engine EV Grading</p>
				<h1 class="fp-h1 mb-0">Practice Trainer</h1>
			</div>
			<div class="fp-btn-row">
				<!-- eslint-disable svelte/no-navigation-without-resolve -->
				<a class="fp-btn fp-btn-secondary fp-btn-sm" href={activeWorkbenchUrl}>
					Open in Workbench ↗
				</a>
				<!-- eslint-enable svelte/no-navigation-without-resolve -->
				<a class="fp-btn fp-btn-ghost fp-btn-sm" href={libraryHref}>Library</a>
			</div>
		</div>

		<div class="fp-train-filter-grid">
			<!-- Spot Selector -->
			<div class="fp-field">
				<label class="fp-label" for="train-solution">Solved Spot</label>
				<select
					id="train-solution"
					class="fp-select"
					disabled={loadingSolutions || solutions.length === 0}
					value={activeSolutionKey ?? ''}
					onchange={(e) => {
						const val = (e.currentTarget as HTMLSelectElement).value;
						if (val) {
							scopeMode = 'tree';
							nodePickerExpanded = false;
							void selectSolution(val, { initialNode: 0, autoDeal: true });
						}
					}}
				>
					{#each solutions as sol (sol.id)}
						<option value={sol.slug ?? sol.id}>
							{sol.title} ({sol.board} · {streetLabel(sol.street)}{sol.is_featured
								? ' · Curated'
								: ''})
						</option>
					{/each}
				</select>
			</div>

			<!-- Scope: Whole Tree vs Specific Node -->
			<div class="fp-field">
				<span class="fp-label">Deal Scope</span>
				<div class="fp-segmented" role="group" aria-label="Drill scope mode">
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={scopeMode === 'tree'}
						onclick={() => handleScopeChange('tree')}
					>
						Whole Tree
					</button>
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={scopeMode === 'node'}
						onclick={() => handleScopeChange('node')}
					>
						Specific Node {scopeMode === 'node' ? `(#${pickerNodeId})` : ''}
					</button>
				</div>
			</div>

			<!-- Hero Seat Filter -->
			<div class="fp-field">
				<span class="fp-label">Hero Seat</span>
				<div class="fp-segmented" role="group" aria-label="Hero seat filter">
					<button
						type="button"
						class="fp-tab-pill"
						disabled={scopeMode === 'node'}
						aria-pressed={heroFilter === 'any' && scopeMode === 'tree'}
						onclick={() => {
							heroFilter = 'any';
							void dealNextHand();
						}}
					>
						Either
					</button>
					<button
						type="button"
						class="fp-tab-pill"
						disabled={scopeMode === 'node'}
						aria-pressed={heroFilter === '0'}
						onclick={() => {
							heroFilter = '0';
							void dealNextHand();
						}}
					>
						OOP
					</button>
					<button
						type="button"
						class="fp-tab-pill"
						disabled={scopeMode === 'node'}
						aria-pressed={heroFilter === '1'}
						onclick={() => {
							heroFilter = '1';
							void dealNextHand();
						}}
					>
						IP
					</button>
				</div>
			</div>

			<!-- Street Filter (Whole Tree mode) -->
			<div class="fp-field">
				<label class="fp-label" for="train-street">Street</label>
				<select
					id="train-street"
					class="fp-select"
					disabled={scopeMode === 'node'}
					value={streetFilter}
					onchange={(e) => {
						streetFilter = (e.currentTarget as HTMLSelectElement).value as Street | '';
						void dealNextHand();
					}}
				>
					<option value="">Any street</option>
					{#each availableStreets as st (st)}
						<option value={st}>{streetLabel(st)}</option>
					{/each}
				</select>
			</div>

			<!-- Close Decisions Toggle -->
			<div class="fp-field">
				<span class="fp-label">Difficulty</span>
				<button
					type="button"
					class="fp-tab-pill fp-train-close-toggle"
					aria-pressed={closeOnly}
					onclick={() => {
						closeOnly = !closeOnly;
						void dealNextHand();
					}}
					title="Restrict to spots where the EV gap is ≤ 3% pot or max equilibrium frequency is ≤ 85%"
				>
					{closeOnly ? 'Close Decisions Only: ON' : 'Close Decisions Only'}
				</button>
			</div>

			<!-- Pinned Exact Combo Form -->
			<form class="fp-field fp-train-combo-form" onsubmit={handleApplyPinnedCombo}>
				<label class="fp-label" for="train-combo-input">Pin Exact Combo (optional)</label>
				<div class="fp-train-combo-row">
					<input
						id="train-combo-input"
						class="fp-input fp-mono fp-train-combo-input"
						placeholder="e.g. AhKd"
						maxlength="5"
						bind:value={pinnedComboInput}
					/>
					<button type="submit" class="fp-btn fp-btn-secondary fp-btn-sm">Pin</button>
					{#if activePinnedCombo}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							onclick={handleClearPinnedCombo}
						>
							Clear
						</button>
					{/if}
				</div>
				{#if comboInputError}
					<p class="fp-train-inline-err" role="alert">{comboInputError}</p>
				{/if}
			</form>
		</div>

		{#if scopeMode === 'node'}
			<div class="fp-subpanel fp-train-node-picker" aria-label="Specific node selector">
				<div class="flex flex-wrap items-center justify-between gap-2 mb-2">
					<div class="flex flex-wrap items-center gap-2">
						<span class="fp-kicker m-0">Pinned Decision Node</span>
						<span class="fp-badge-subtle num">Node #{pickerNodeId}</span>
						{#if pickerSnapshot?.node.kind === 'decision'}
							<span class="fp-badge-subtle">
								{playerLabel(pickerSnapshot.node.player ?? 0)} to act ·
								{streetLabel(pickerSnapshot.node.street)}
							</span>
						{:else if pickerSnapshot}
							<span class="fp-badge-i16">
								{pickerSnapshot.node.kind === 'chance'
									? 'Chance node — pick a runout card below'
									: 'Terminal node — step back to a decision node'}
							</span>
						{/if}
					</div>
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-sm"
						onclick={() => {
							nodePickerExpanded = !nodePickerExpanded;
						}}
					>
						{nodePickerExpanded ? 'Hide Tree Nav' : 'Change Node'}
					</button>
				</div>

				{#if nodePickerExpanded && pickerSnapshot}
					<ActionBreadcrumb
						snapshot={pickerSnapshot}
						onSelectNode={(nid) => void handlePickerSelectNode(nid)}
					/>
					{#if pickerSnapshot.node.kind === 'chance' && pickerSnapshot.node.valid_cards}
						<div class="fp-train-chance-strip" role="group" aria-label="Select runout card">
							{#each pickerSnapshot.node.valid_cards as vc (vc.card)}
								{@const suit = cardSuit(vc.card)}
								<button
									type="button"
									class="fp-crumb-btn"
									onclick={() => void handlePickerSelectNode(vc.child)}
								>
									<span class="fp-suit-chip {suitCssClass(suit)}">
										{cardRank(vc.card)}{suitSymbol(suit)}
									</span>
								</button>
							{/each}
						</div>
					{/if}
				{:else if pickerLoading}
					<p class="fp-help m-0">Loading decision tree node…</p>
				{/if}
			</div>
		{/if}
	</section>

	{#if dealError}
		<div
			class="fp-alert fp-alert-error flex flex-wrap items-center justify-between gap-2"
			role="alert"
		>
			<span>{dealError}</span>
			<button
				type="button"
				class="fp-btn fp-btn-secondary fp-btn-sm"
				onclick={() => void dealNextHand()}
			>
				Retry Deal
			</button>
		</div>
	{/if}

	<!-- Main Two-Column Trainer Layout -->
	<div class="fp-train-layout">
		<!-- Left Column: Felt Decision Stage + Instant Exact-EV Reveal -->
		<div class="fp-section-stack">
			<section class="fp-panel fp-train-stage" aria-label="Active practice hand">
				{#if viewingHistoryEntry}
					<div class="fp-alert fp-alert-ok flex flex-wrap items-center justify-between gap-2 mb-3">
						<span>
							Reviewing Hand <strong>#{viewingHistoryEntry.id}</strong> ({viewingHistoryEntry.spot
								.cards} · {DRILL_GRADE_META[viewingHistoryEntry.grade].label})
						</span>
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() => {
								viewingHistoryEntry = null;
							}}
						>
							Return to Live Hand
						</button>
					</div>
				{/if}

				{#if dealing && !displayedSpot}
					<div class="fp-train-empty">
						<p class="fp-lead">Dealing reach-weighted hand…</p>
					</div>
				{:else if displayedSpot && heroCards}
					<!-- Spot Context Strip -->
					<div class="fp-train-spot-bar">
						<div class="flex flex-wrap items-center gap-2">
							<span class="fp-badge-subtle fp-train-seat-badge" data-testid="drill-hero-seat">
								Hero: {playerLabel(displayedSpot.hero)}
							</span>
							<span class="fp-badge-subtle">{streetLabel(displayedSpot.node.street)}</span>
							{#if displayedSpot.payoff_unit === 'cste'}
								<span class="fp-badge-i16">Tournament ICM</span>
							{/if}
							{#if displayedSpot.node.locked}
								<span class="fp-badge-lock-pending">Locked Node</span>
							{/if}
							{#if activePinnedCombo}
								<span class="fp-badge-measured">Pinned: {activePinnedCombo}</span>
							{/if}
						</div>

						<div class="fp-train-pot-strip num">
							<span>
								Pot <strong>{formatNumber(displayedSpot.node.pot, 2)}</strong>
								{displayedUnit}
							</span>
							<span aria-hidden="true">·</span>
							<span>
								Eff. Stack <strong>{formatNumber(effectiveRemaining, 2)}</strong>
								{displayedUnit}
							</span>
							<span aria-hidden="true">·</span>
							<span>SPR <strong>{formatNumber(spr, 2)}</strong></span>
						</div>
					</div>

					<!-- Action Line History -->
					<div class="fp-train-line-bar" aria-label="Hand action history">
						<span class="fp-train-line-label">Line</span>
						{#if displayedSpot.path.length === 0}
							<span class="fp-help">
								Root decision — first to act on {streetLabel(displayedSpot.node.street)}
							</span>
						{:else}
							<div class="fp-breadcrumb-row">
								{#each displayedSpot.path as step, idx (`${step.node}-${step.child}`)}
									{#if idx > 0}
										<span class="fp-crumb-sep" aria-hidden="true">→</span>
									{/if}
									{#if step.kind === 'chance' && step.card}
										{@const suit = cardSuit(step.card)}
										<span class="fp-badge-subtle">
											{streetLabel(step.street)}
											<span class="fp-suit-chip {suitCssClass(suit)}">
												{cardRank(step.card)}{suitSymbol(suit)}
											</span>
										</span>
									{:else if step.action}
										<span class="fp-badge-subtle">
											{playerLabel(step.player ?? 0)}
											{formatActionText(step.action.text)}
										</span>
									{/if}
								{/each}
							</div>
						{/if}
					</div>

					<!-- Poker Table Felt: Board + Hero Hole Cards -->
					<div class="fp-train-felt">
						<div class="fp-train-felt-group">
							<span class="fp-kicker mb-1">Board ({streetLabel(displayedSpot.node.street)})</span>
							<div class="fp-card-row" role="group" aria-label="Board cards">
								{#each displayedSpot.node.board as card (card)}
									<img
										class="fp-playing-card fp-playing-card-lg"
										src={cardAssetPath(card)}
										alt={card}
										width="64"
										height="90"
									/>
								{/each}
							</div>
						</div>

						<div class="fp-train-felt-divider" aria-hidden="true"></div>

						<div class="fp-train-felt-group">
							<div class="flex items-center gap-2 mb-1">
								<span class="fp-kicker m-0">Your Hand ({playerLabel(displayedSpot.hero)})</span>
								<span class="fp-badge-subtle fp-mono" data-testid="drill-hand-class">
									{displayedSpot.hand_class}
								</span>
							</div>
							<div
								class="fp-card-row"
								role="group"
								aria-label={`Hero hole cards ${displayedSpot.cards}`}
								data-testid="drill-hero-cards"
							>
								{#each heroCards as hcard (hcard)}
									<img
										class="fp-playing-card fp-playing-card-lg"
										src={cardAssetPath(hcard)}
										alt={hcard}
										width="64"
										height="90"
									/>
								{/each}
							</div>
						</div>
					</div>

					<!-- Decision Action Buttons -->
					<div class="fp-train-actions-section">
						<div class="flex flex-wrap items-center justify-between gap-2 mb-2">
							<span class="fp-label m-0">
								{#if isRevealed}
									Decision Graded — Press <kbd class="fp-kbd">Space</kbd> for next hand
								{:else}
									Choose Hero’s Action (keys <kbd class="fp-kbd">1</kbd>–<kbd class="fp-kbd">
										{displayedSpot.actions.length}
									</kbd>)
								{/if}
							</span>
							<button
								type="button"
								class="fp-btn fp-btn-ghost fp-btn-sm"
								disabled={dealing}
								onclick={() => void dealNextHand()}
							>
								{dealing ? 'Dealing…' : 'New Hand'}
							</button>
						</div>

						<div class="fp-train-action-grid" role="group" aria-label="Available poker actions">
							{#each actionRows as row (row.opt.index)}
								<button
									type="button"
									class="fp-action-btn fp-train-action-btn {row.vis.pillClass} {isRevealed &&
									row.isChosen
										? 'fp-train-action-chosen'
										: ''} {isRevealed && row.isBest ? 'fp-train-action-best' : ''}"
									disabled={isRevealed || dealing}
									data-action-index={row.opt.index}
									onclick={() => handleChooseAction(row.opt.index)}
								>
									<span class="fp-action-key num" aria-hidden="true">{row.opt.index + 1}</span>
									<span class="fp-train-action-text">{formatActionText(row.opt.action.text)}</span>
									{#if isRevealed}
										<span class="fp-train-action-freq num">{formatPct(row.opt.frequency, 0)}</span>
									{/if}
								</button>
							{/each}
						</div>
					</div>
				{:else}
					<div class="fp-train-empty">
						<p class="fp-lead">Click New Hand to deal a practice decision.</p>
						<button type="button" class="fp-btn fp-btn-primary" onclick={() => void dealNextHand()}>
							Deal Hand
						</button>
					</div>
				{/if}
			</section>

			<!-- Instant Feedback & Exact EV Breakdown -->
			{#if isRevealed && displayedSpot && chosenOption && bestOption}
				{@const chosenMeta = DRILL_GRADE_META[chosenOption.grade]}
				<section
					class="fp-panel fp-train-feedback"
					aria-label="Decision grade and exact EV breakdown"
					data-testid="drill-feedback"
				>
					<div class="fp-train-grade-banner">
						<div class="flex flex-wrap items-center gap-3">
							<span
								class="fp-grade-badge fp-grade-badge-lg {chosenMeta.badgeClass}"
								data-testid="drill-grade-badge"
							>
								{chosenMeta.label}
							</span>
							<div>
								<h2 class="fp-h2 mb-0">
									You chose <strong>{formatActionText(chosenOption.action.text)}</strong>
									{#if chosenOption.index !== bestOption.index}
										· Best EV: <strong>{formatActionText(bestOption.action.text)}</strong>
									{/if}
								</h2>
								<p class="fp-help num m-0 mt-1">
									EV Loss:
									<strong
										class={chosenOption.ev_loss_pct_of_pot <= 0.25 ? 'fp-ev-pos' : 'fp-ev-neg'}
									>
										{chosenOption.ev_loss <= 1e-5
											? `0.00 ${displayedUnit}`
											: `-${formatNumber(chosenOption.ev_loss, 2)} ${displayedUnit}`}
										({formatNumber(chosenOption.ev_loss_pct_of_pot, 2)}% pot)
									</strong>
									· Equilibrium freq for your pick:
									<strong>{formatPct(chosenOption.frequency, 1)}</strong>
									{#if displayedSpot.is_close}
										· <span class="fp-badge-subtle">Close / Mixed Spot</span>
									{/if}
								</p>
							</div>
						</div>

						<div class="fp-btn-row">
							<!-- eslint-disable svelte/no-navigation-without-resolve -->
							<a
								class="fp-btn fp-btn-secondary fp-btn-sm"
								href={activeWorkbenchUrl}
								data-testid="open-in-workbench-link"
							>
								Open in Workbench ↗
							</a>
							<!-- eslint-enable svelte/no-navigation-without-resolve -->
							<button
								type="button"
								class="fp-btn fp-btn-primary fp-btn-sm"
								disabled={dealing}
								onclick={() => void dealNextHand()}
							>
								Next Hand (Space) →
							</button>
						</div>
					</div>

					<!-- Per-Action Exact Frequencies & EVs Table -->
					<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
					<div
						class="fp-table-wrap"
						role="region"
						tabindex="0"
						aria-label="Exact action frequencies and EVs table"
					>
						<table
							class="fp-table fp-train-breakdown-table"
							aria-label="Exact action frequencies and EVs for dealt combo"
						>
							<thead>
								<tr>
									<th>Action</th>
									<th>Combo Freq</th>
									<th>Range Freq</th>
									<th>Exact EV ({displayedUnit})</th>
									<th>EV Loss</th>
									<th>Grade</th>
								</tr>
							</thead>
							<tbody>
								{#each actionRows as row (row.opt.index)}
									<tr class={row.isChosen ? 'fp-train-row-chosen' : ''}>
										<td>
											<div class="flex flex-wrap items-center gap-1.5">
												<span class="fp-pill {row.vis.pillClass}">
													{formatActionText(row.opt.action.text)}
												</span>
												{#if row.isChosen}
													<span class="fp-badge-subtle">Your pick</span>
												{/if}
												{#if row.isBest}
													<span class="fp-badge-measured">Best EV</span>
												{/if}
											</div>
										</td>
										<td>
											<div class="fp-train-freq-cell">
												<svg
													class="fp-train-freq-svg"
													viewBox="0 0 100 10"
													preserveAspectRatio="none"
													aria-hidden="true"
												>
													<rect x="0" y="0" width="100" height="10" rx="2" fill="#19212c" />
													<rect
														x="0"
														y="0"
														width={Math.max(0, Math.min(100, row.opt.frequency * 100))}
														height="10"
														rx="2"
														fill={row.vis.bg}
													/>
												</svg>
												<span class="num">{formatPct(row.opt.frequency, 1)}</span>
											</div>
										</td>
										<td class="num fp-help">
											{row.rangeFreq !== null ? formatPct(row.rangeFreq, 1) : '—'}
										</td>
										<td class="num {row.opt.ev >= 0 ? 'fp-ev-pos' : 'fp-ev-neg'}">
											{formatEvShort(row.opt.ev)}
										</td>
										<td class="num">
											{#if row.opt.ev_loss <= 1e-5}
												<span class="fp-ev-pos">0.00 (0.0%)</span>
											{:else}
												<span class="fp-ev-neg">
													-{formatNumber(row.opt.ev_loss, 2)} ({formatNumber(
														row.opt.ev_loss_pct_of_pot,
														2
													)}%)
												</span>
											{/if}
										</td>
										<td>
											<span class="fp-grade-badge {row.gradeMeta.badgeClass}">
												{row.gradeMeta.label}
											</span>
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>

					<!-- Exact Combo Context Readout -->
					<div class="fp-train-context-grid">
						<div class="fp-subpanel">
							<span class="fp-label">Hand Strength</span>
							<div class="flex flex-wrap items-center gap-1.5 mt-1">
								<span class="fp-badge-subtle">
									{madeCategoryLabel(displayedSpot.category.made)}
								</span>
								{#each displayedDrawTags as tag (tag)}
									<span class="fp-badge-i16">{tag}</span>
								{/each}
							</div>
							<p class="fp-help num m-0 mt-2">
								Reach <strong>{formatPct(displayedSpot.reach, 1)}</strong> · Eligible pool
								<strong>{displayedSpot.eligible_combos}</strong> combos
							</p>
						</div>

						<div class="fp-subpanel">
							<span class="fp-label">Equity &amp; Realization</span>
							<p class="fp-train-stat-val num m-0 mt-1">
								{displayedSpot.equity !== null ? formatPct(displayedSpot.equity, 1) : '—'}
								<span class="fp-help font-normal">
									eq · EQR
									{displayedSpot.eqr !== null
										? formatEqr(displayedSpot.eqr)
										: displayedSpot.payoff_unit === 'cste'
											? '— (ICM)'
											: '—'}
								</span>
							</p>
							<p class="fp-help num m-0 mt-1">
								Mixed EV <strong>{formatEvShort(displayedSpot.ev)}</strong> · Best EV
								<strong>{formatEvShort(displayedSpot.best_ev)}</strong>
								{displayedUnit}
							</p>
						</div>

						<div class="fp-subpanel">
							<span class="fp-label">Card Removal (Blockers)</span>
							<p class="fp-help num m-0 mt-1">
								Blocks range <strong>
									{formatPct(displayedSpot.blocker.blocked_range_pct, 1)}
								</strong>
								· Value <strong>{formatPct(displayedSpot.blocker.blocked_value_pct, 1)}</strong>
								· Bluff <strong>{formatPct(displayedSpot.blocker.blocked_bluff_pct, 1)}</strong>
							</p>
							<p class="fp-help num m-0 mt-1">
								Blocker score:
								<strong
									class={displayedSpot.blocker.blocker_score >= 0 ? 'fp-ev-pos' : 'fp-ev-neg'}
								>
									{formatSigned(displayedSpot.blocker.blocker_score * 100, 1)} pp
								</strong>
							</p>
						</div>
					</div>
				</section>
			{/if}
		</div>

		<!-- Right Column: Session Scoreboard & Reviewed History -->
		<aside class="fp-section-stack" aria-label="Trainer session scoreboard and hand history">
			<section
				class="fp-panel"
				aria-label="Session performance scoreboard"
				data-testid="drill-scoreboard"
			>
				<div class="flex items-center justify-between gap-2 mb-3">
					<h2 class="fp-h2 mb-0">Session Scoreboard</h2>
					{#if sessionStats.hands > 0}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							onclick={handleResetSession}
						>
							Reset
						</button>
					{/if}
				</div>

				<div class="fp-train-kpi-grid num">
					<div class="fp-subpanel fp-train-kpi">
						<span class="fp-label">Hands</span>
						<strong class="fp-train-kpi-num" data-testid="scoreboard-hands">
							{sessionStats.hands}
						</strong>
					</div>
					<div class="fp-subpanel fp-train-kpi">
						<span class="fp-label">Accuracy</span>
						<strong class="fp-train-kpi-num fp-ev-pos" data-testid="scoreboard-accuracy">
							{sessionStats.hands > 0 ? `${formatNumber(sessionStats.accuracyPct, 0)}%` : '—'}
						</strong>
					</div>
					<div class="fp-subpanel fp-train-kpi">
						<span class="fp-label">Avg Loss</span>
						<strong class="fp-train-kpi-num" data-testid="scoreboard-avg-loss">
							{sessionStats.hands > 0 ? `${formatNumber(sessionStats.avgEvLossPctOfPot, 2)}%` : '—'}
						</strong>
					</div>
					<div class="fp-subpanel fp-train-kpi">
						<span class="fp-label">Streak</span>
						<strong class="fp-train-kpi-num" data-testid="scoreboard-streak">
							{sessionStats.currentStreak}
						</strong>
					</div>
				</div>

				<p class="fp-help num m-0 mt-2">
					Total EV loss:
					<strong>{formatNumber(sessionStats.totalEvLoss, 2)} {displayedUnit}</strong> · Best
					streak: <strong>{sessionStats.longestStreak}</strong>
				</p>

				<!-- Grade Distribution SVG Bar -->
				<div class="mt-3">
					<svg
						class="fp-train-dist-svg"
						viewBox="0 0 100 10"
						preserveAspectRatio="none"
						role="img"
						aria-label={`Session grade distribution across ${sessionStats.hands} hands`}
					>
						<rect x="0" y="0" width="100" height="10" rx="2" fill="#19212c" />
						{#each gradeBarSegments as seg (seg.grade)}
							<rect x={seg.x} y="0" width={seg.width} height="10" fill={seg.fill} />
						{/each}
					</svg>

					<div class="fp-train-grade-legend num">
						{#each DRILL_GRADE_ORDER as grade (grade)}
							{@const meta = DRILL_GRADE_META[grade]}
							<div class="fp-train-grade-pill">
								<span class="fp-grade-badge {meta.badgeClass}">{meta.shortLabel}</span>
								<span>{sessionStats.gradeCounts[grade]}</span>
							</div>
						{/each}
					</div>
				</div>

				<p class="fp-help m-0 mt-3">
					Tiers by exact EV loss (% of pot): Best ≤ 0.25% · Good ≤ 1.0% · Inaccuracy ≤ 2.5% ·
					Mistake ≤ 5.0% · Blunder &gt; 5.0%.
				</p>
			</section>

			<!-- Reviewed Hand History -->
			<section class="fp-panel" aria-label="Reviewed hand history" data-testid="drill-history">
				<div class="flex items-center justify-between gap-2 mb-2">
					<h2 class="fp-h2 mb-0">
						Reviewed Hands <span class="fp-help font-normal num">({history.length})</span>
					</h2>
				</div>

				{#if history.length === 0}
					<p class="fp-help m-0">
						Grade your first decision to start tracking EV loss and open any hand directly in the
						Study Workbench.
					</p>
				{:else}
					<div class="fp-train-history-list">
						{#each history as entry (entry.id)}
							{@const meta = DRILL_GRADE_META[entry.grade]}
							{@const cards = splitComboCards(entry.spot.cards)}
							{@const wbHref = `${workbenchHref}${buildWorkbenchQueryForDrill(entry.solutionKey, entry.spot)}`}
							{@const isSelected = viewingHistoryEntry?.id === entry.id}
							<div
								class="fp-train-history-item {isSelected ? 'fp-train-history-item-active' : ''}"
								data-testid="drill-history-row"
							>
								<button
									type="button"
									class="fp-train-history-main"
									onclick={() => {
										viewingHistoryEntry = isSelected ? null : entry;
									}}
									aria-pressed={isSelected}
								>
									<span class="fp-train-history-cards fp-mono">
										{#each cards as c (c)}
											{@const s = cardSuit(c)}
											<span class="fp-suit-chip {suitCssClass(s)}">
												{cardRank(c)}{suitSymbol(s)}
											</span>
										{/each}
									</span>
									<span class="fp-train-history-meta">
										<span class="fp-train-history-top">
											<strong>{formatActionText(entry.chosen.action.text)}</strong>
											<span class="fp-help">
												· {playerLabel(entry.spot.hero)}
												{streetLabel(entry.spot.node.street)}
											</span>
										</span>
										<span class="fp-help fp-train-history-line">
											{summarizeDrillLine(entry.spot)}
										</span>
									</span>
									<span class="fp-train-history-score num">
										<span class="fp-grade-badge {meta.badgeClass}">{meta.shortLabel}</span>
										<span class="fp-help">
											{entry.evLossPctOfPot <= 0.005
												? '0.0%'
												: `-${formatNumber(entry.evLossPctOfPot, 1)}%`}
										</span>
									</span>
								</button>
								<!-- eslint-disable svelte/no-navigation-without-resolve -->
								<a
									class="fp-btn fp-btn-ghost fp-btn-sm fp-train-history-wb"
									href={wbHref}
									title={`Open ${entry.spot.cards} at node #${entry.spot.node.id} in Study Workbench`}
								>
									Workbench ↗
								</a>
								<!-- eslint-enable svelte/no-navigation-without-resolve -->
							</div>
						{/each}
					</div>
				{/if}
			</section>
		</aside>
	</div>
</div>
