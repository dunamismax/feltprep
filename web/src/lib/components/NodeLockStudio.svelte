<script lang="ts">
	import { ApiClientError, postSolutionLockFit } from '#lib/solver/api.ts';
	import type {
		ActionView,
		ExploitResponse,
		LockSpreadMode,
		LockSummaryView,
		NodeAnalysisView,
		NodeSnapshot,
		PayoffUnit,
		Player
	} from '#lib/solver/api-types.ts';
	import {
		actionVisual,
		formatActionText,
		formatEvShort,
		formatNumber,
		formatPct,
		formatUnitSuffix,
		HEATMAP_STOPS,
		playerLabel,
		streetLabel
	} from '#lib/solver/grid.ts';
	import {
		aggregateStrategyFreqs,
		applyLocalLockSpread,
		balanceActionFreqs,
		filterComboSlots,
		spreadModeLabel,
		type LockSelectionScope,
		type LockSuitFilter,
		type PendingNodeLock
	} from '#lib/solver/locks.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	interface Props {
		solutionId: string;
		snapshot: NodeSnapshot;
		analysis: NodeAnalysisView | null;
		payoffUnit: PayoffUnit;
		selectedHand: string;
		selectedComboIndex: number | null;
		pendingLocks: readonly PendingNodeLock[];
		savedLocks: readonly LockSummaryView[];
		spotFingerprint: string;
		canUndo: boolean;
		canRedo: boolean;
		lockScope: LockSelectionScope;
		selectedLockCells: readonly string[];
		exploitReport: ExploitResponse | null;
		exploitLoading: boolean;
		exploitError: string | null;
		viewingExploitGrid: boolean;
		solvingLocked: boolean;
		onScopeChange: (scope: LockSelectionScope) => void;
		onClearSelectedCells: () => void;
		onAddCurrentHandCell: () => void;
		onStageNodeLock: (lock: PendingNodeLock) => void;
		onRemovePendingLock: (nodeId: number) => void;
		onClearAllLocks: () => void;
		onUndo: () => void;
		onRedo: () => void;
		onJumpNode: (nodeId: number) => void;
		onPreviewExploit: (hero?: Player, inspectNode?: number) => void;
		onToggleViewExploitGrid: (enabled: boolean) => void;
		onResolveWithLocks: () => void;
		onOpenInSetupWithLocks: () => void;
		onClose: () => void;
	}

	let {
		solutionId,
		snapshot,
		analysis,
		payoffUnit,
		selectedHand,
		selectedComboIndex,
		pendingLocks,
		savedLocks,
		spotFingerprint,
		canUndo,
		canRedo,
		lockScope,
		selectedLockCells,
		exploitReport,
		exploitLoading,
		exploitError,
		viewingExploitGrid,
		solvingLocked,
		onScopeChange,
		onClearSelectedCells,
		onAddCurrentHandCell,
		onStageNodeLock,
		onRemovePendingLock,
		onClearAllLocks,
		onUndo,
		onRedo,
		onJumpNode,
		onPreviewExploit,
		onToggleViewExploitGrid,
		onResolveWithLocks,
		onOpenInSetupWithLocks,
		onClose
	}: Props = $props();

	const SPREAD_MODES: ReadonlyArray<{
		id: LockSpreadMode;
		label: string;
		hint: string;
	}> = [
		{ id: 'direct', label: 'Direct Set', hint: 'Assign exact frequencies to every selected combo' },
		{
			id: 'proportional',
			label: 'Proportional',
			hint: 'Scale solved combo mixes proportionally to hit aggregate target'
		},
		{
			id: 'least_ev_loss',
			label: 'Least EV Loss',
			hint: 'Shift combos that lose the least immediate EV first'
		},
		{
			id: 'least_exploitable',
			label: 'Least Exploitable',
			hint: 'Minimize opponent Max-Exploit Best Response gain (server fit)'
		}
	];

	const SUIT_FILTERS: ReadonlyArray<{ id: LockSuitFilter; label: string; cls: string }> = [
		{ id: 'any', label: 'Any', cls: '' },
		{ id: 's', label: '♠', cls: 'fp-suit-s' },
		{ id: 'h', label: '♥', cls: 'fp-suit-h' },
		{ id: 'd', label: '♦', cls: 'fp-suit-d' },
		{ id: 'c', label: '♣', cls: 'fp-suit-c' },
		{ id: 'suited', label: 'Suited', cls: '' },
		{ id: 'offsuit', label: 'Offsuit', cls: '' },
		{ id: 'pair', label: 'Pairs', cls: '' }
	];

	let spreadMode = $state<LockSpreadMode>('proportional');
	let suitFilter = $state<LockSuitFilter>('any');
	let selectedCategoryKey = $state<string | null>(null);
	let targetSingleCombo = $state(false);
	let targetFreqs = $state<number[]>([]);
	let pinnedActions = $state<boolean[]>([]);
	let lastNodeKey = $state<string>('');

	let serverFitLoading = $state(false);
	let serverFitError = $state<string | null>(null);
	let serverFitNote = $state<string | null>(null);

	const actions = $derived<readonly ActionView[]>(snapshot.node.actions ?? []);
	const actionColors = $derived(actions.map((a) => actionVisual(a, actions)));
	const actingPlayer = $derived<Player>(snapshot.node.player ?? 0);
	const isDecisionNode = $derived(snapshot.node.kind === 'decision' && actions.length > 0);
	const unit = $derived(formatUnitSuffix(payoffUnit));

	const existingPendingHere = $derived(
		pendingLocks.find((l) => l.node === snapshot.node.id) ?? null
	);

	// The base strategy we edit from: existing pending lock for this node if present, else solved strategy.
	const activeNodeStrategy = $derived<readonly number[] | null>(
		existingPendingHere?.strategy ?? snapshot.strategy
	);

	const categoryOptions = $derived.by(() => {
		const list: Array<{ key: string; label: string; group: 'Made' | 'Draw'; count: number }> = [];
		if (analysis) {
			for (const m of analysis.hand_categories.made) {
				list.push({ key: m.key, label: m.label, group: 'Made', count: m.combo_count });
			}
			for (const d of analysis.hand_categories.draws) {
				list.push({ key: d.key, label: d.label, group: 'Draw', count: d.combo_count });
			}
		}
		return list;
	});

	const effectiveCategoryKey = $derived(
		selectedCategoryKey && categoryOptions.some((c) => c.key === selectedCategoryKey)
			? selectedCategoryKey
			: (categoryOptions[0]?.key ?? null)
	);

	const targetSlots = $derived.by(() => {
		if (!isDecisionNode) return [];
		return filterComboSlots(snapshot, analysis, {
			scope: lockScope,
			cells: selectedLockCells,
			categoryKey: lockScope === 'category' ? effectiveCategoryKey : null,
			suitFilter,
			pinnedComboIndex: targetSingleCombo ? selectedComboIndex : null
		});
	});

	const totalRangeReach = $derived(
		snapshot.combos.reduce((acc, c) => acc + Math.max(0, c.weight), 0)
	);
	const targetReach = $derived(
		targetSlots.reduce((acc, slot) => acc + Math.max(0, snapshot.combos[slot]?.weight ?? 0), 0)
	);
	const targetReachShare = $derived(totalRangeReach > 0 ? targetReach / totalRangeReach : 0);

	// Current aggregate frequencies of the selected target combos under the active strategy.
	const currentSubsetFreqs = $derived.by(() => {
		if (!activeNodeStrategy || actions.length === 0) return [];
		if (targetSlots.length === 0) {
			return snapshot.range_action_freqs ?? actions.map(() => 1 / actions.length);
		}
		return aggregateStrategyFreqs(activeNodeStrategy, actions.length, snapshot.combos, targetSlots);
	});

	// Original GTO aggregate frequencies for the entire node (for visual comparison).
	const gtoRangeFreqs = $derived<readonly number[]>(
		snapshot.range_action_freqs ?? actions.map(() => (actions.length > 0 ? 1 / actions.length : 0))
	);

	const activeRangeFreqs = $derived<readonly number[]>(
		existingPendingHere?.rangeFreqs ?? gtoRangeFreqs
	);

	// Sync sliders whenever node, scope, or selection changes.
	$effect(() => {
		const nodeKey = `${solutionId}:${snapshot.node.id}:${lockScope}:${selectedLockCells.join(',')}:${effectiveCategoryKey ?? ''}:${suitFilter}:${targetSingleCombo ? (selectedComboIndex ?? '') : ''}`;
		if (nodeKey !== lastNodeKey && isDecisionNode && actions.length > 0) {
			lastNodeKey = nodeKey;
			const seed =
				currentSubsetFreqs.length === actions.length
					? [...currentSubsetFreqs]
					: actions.map(() => 1 / actions.length);
			targetFreqs = seed;
			pinnedActions = actions.map(() => false);
			serverFitError = null;
			serverFitNote = null;
		}
	});

	// Disable single-combo targeting if user cleared combo selection.
	$effect(() => {
		if (selectedComboIndex === null && targetSingleCombo) {
			targetSingleCombo = false;
		}
	});

	function buildBarSegments(freqs: readonly number[]) {
		const segs: Array<{ x: number; w: number; fill: string }> = [];
		let cursor = 0;
		for (let i = 0; i < freqs.length; i += 1) {
			const f = freqs[i] ?? 0;
			if (f <= 0.001) continue;
			const w = Math.max(0, Math.min(100 - cursor, f * 100));
			segs.push({ x: cursor, w, fill: actionColors[i]?.bg ?? HEATMAP_STOPS.neutral });
			cursor += w;
		}
		return segs;
	}

	const gtoBarSegments = $derived(buildBarSegments(gtoRangeFreqs));
	const activeBarSegments = $derived(buildBarSegments(activeRangeFreqs));

	function selectionSummaryLabel(): string {
		if (targetSingleCombo && selectedComboIndex !== null) {
			const c = snapshot.combos.find((x) => x.index === selectedComboIndex);
			return c ? c.cards : '1 combo';
		}
		const suitSuffix = suitFilter === 'any' ? '' : ` · ${suitFilter}`;
		if (lockScope === 'all') return `Entire Range${suitSuffix}`;
		if (lockScope === 'cells') {
			return selectedLockCells.length <= 3
				? `${selectedLockCells.join(', ')}${suitSuffix}`
				: `${selectedLockCells.length} cells${suitSuffix}`;
		}
		const cat = categoryOptions.find((c) => c.key === effectiveCategoryKey);
		return `${cat?.label ?? 'Category'}${suitSuffix}`;
	}

	function applyFrequenciesLocally(nextFreqs: number[], modeOverride?: LockSpreadMode): void {
		if (!isDecisionNode || !snapshot.strategy || targetSlots.length === 0) return;
		const useMode = modeOverride ?? spreadMode;
		// For `direct` or subset edits, build on current activeNodeStrategy so editing cell A then cell B composes cleanly;
		// for range-wide proportional/EV-loss fitting across the full range, build from the original GTO strategy so repeated slider drags don't compound drift!
		const sourceStrat =
			lockScope === 'all' && suitFilter === 'any' && !targetSingleCombo && useMode !== 'direct'
				? snapshot.strategy
				: (activeNodeStrategy ?? snapshot.strategy);

		const fitted = applyLocalLockSpread(
			sourceStrat,
			snapshot,
			analysis,
			targetSlots,
			nextFreqs,
			useMode === 'least_exploitable' ? 'least_ev_loss' : useMode
		);
		const rangeFreqs = aggregateStrategyFreqs(fitted, actions.length, snapshot.combos);
		onStageNodeLock({
			node: snapshot.node.id,
			line: snapshot.node.line ?? '',
			player: actingPlayer,
			strategy: fitted,
			rangeFreqs,
			mode: useMode,
			summary: `${spreadModeLabel(useMode)} · ${selectionSummaryLabel()}`,
			spotFingerprint
		});
	}

	function handleSliderChange(idx: number, pctVal: number): void {
		const next = balanceActionFreqs(targetFreqs, idx, pctVal / 100, pinnedActions);
		targetFreqs = next;
		serverFitNote = null;
		applyFrequenciesLocally(next);
	}

	function handleTogglePin(idx: number): void {
		const next = [...pinnedActions];
		next[idx] = !next[idx];
		// Never allow pinning all actions at once.
		if (next.every(Boolean)) return;
		pinnedActions = next;
	}

	function handlePurePreset(actionIdx: number): void {
		const next = actions.map((_, i) => (i === actionIdx ? 1 : 0));
		targetFreqs = next;
		pinnedActions = actions.map(() => false);
		serverFitNote = null;
		applyFrequenciesLocally(next, lockScope === 'cells' ? 'direct' : spreadMode);
	}

	function handleEqualSplitPreset(): void {
		if (actions.length === 0) return;
		const next = actions.map(() => 1 / actions.length);
		targetFreqs = next;
		pinnedActions = actions.map(() => false);
		serverFitNote = null;
		applyFrequenciesLocally(next);
	}

	function handleResetNodeToGto(): void {
		serverFitError = null;
		serverFitNote = null;
		onRemovePendingLock(snapshot.node.id);
		if (snapshot.strategy && targetSlots.length > 0) {
			targetFreqs = aggregateStrategyFreqs(
				snapshot.strategy,
				actions.length,
				snapshot.combos,
				targetSlots
			);
		} else {
			targetFreqs = [...gtoRangeFreqs];
		}
		pinnedActions = actions.map(() => false);
	}

	async function handleRunServerFit(mode: LockSpreadMode): Promise<void> {
		if (!isDecisionNode || targetSlots.length === 0) return;
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to run server-side Least-Exploitable fitting on feltprep.com.'
			);
			return;
		}
		serverFitLoading = true;
		serverFitError = null;
		serverFitNote = null;
		try {
			const comboIndices =
				targetSlots.length === snapshot.combos.length
					? undefined
					: targetSlots.map((slot) => snapshot.combos[slot]!.index);
			const otherLocks = pendingLocks
				.filter((l) => l.node !== snapshot.node.id)
				.map((l) => ({ node: l.node, player: l.player, strategy: l.strategy }));

			const res = await postSolutionLockFit(solutionId, {
				node: snapshot.node.id,
				mode,
				target_freqs: targetFreqs,
				combo_indices: comboIndices,
				locks: otherLocks
			});

			onStageNodeLock({
				node: res.node,
				line: res.line,
				player: res.player,
				strategy: res.strategy,
				rangeFreqs: res.range_action_freqs,
				mode: res.mode,
				summary: `${spreadModeLabel(res.mode)} · ${selectionSummaryLabel()}`,
				spotFingerprint
			});

			const parts: string[] = [`${spreadModeLabel(res.mode)} fit applied in ${res.elapsed_ms} ms`];
			if (res.immediate_ev_delta !== null) {
				parts.push(`Node EV Δ ${formatEvShort(res.immediate_ev_delta)} ${unit}`);
			}
			if (res.opp_exploit_gain_chips !== null) {
				parts.push(`Opp BR gain ${formatEvShort(res.opp_exploit_gain_chips)} ${unit}`);
			}
			serverFitNote = parts.join(' · ');
		} catch (err) {
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				serverFitError = err instanceof Error ? err.message : 'Unable to fit node lock.';
			}
		} finally {
			serverFitLoading = false;
		}
	}

	const currentComboLabel = $derived(
		selectedComboIndex !== null
			? (snapshot.combos.find((c) => c.index === selectedComboIndex)?.cards ?? null)
			: null
	);

	const defaultExploitHero = $derived<Player>(
		pendingLocks.length > 0 ? (pendingLocks[0]!.player === 0 ? 1 : 0) : actingPlayer === 0 ? 1 : 0
	);

	const totalLocksCount = $derived(pendingLocks.length);
	const canRunExploitOrSolve = $derived(pendingLocks.length > 0 || savedLocks.length > 0);
</script>

<section class="fp-panel fp-lock-studio" aria-label="Interactive node locking studio">
	<div class="fp-lock-studio-head">
		<div>
			<p class="fp-kicker">
				Node Lock Studio · {playerLabel(actingPlayer)} · {snapshot.node.line
					? snapshot.node.line
					: 'Root'}
			</p>
			<h2 class="fp-h2 mb-0">
				Lock {playerLabel(actingPlayer)} Strategy &amp; Preview Max-Exploit
			</h2>
		</div>
		<div class="fp-btn-row">
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm"
				disabled={!canUndo}
				onclick={onUndo}
				title="Undo lock edit"
			>
				Undo
			</button>
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm"
				disabled={!canRedo}
				onclick={onRedo}
				title="Redo lock edit"
			>
				Redo
			</button>
			{#if existingPendingHere}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={handleResetNodeToGto}>
					Reset Node
				</button>
			{/if}
			{#if totalLocksCount > 0}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={onClearAllLocks}>
					Clear All ({totalLocksCount})
				</button>
			{/if}
			<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={onClose}> Close </button>
		</div>
	</div>

	{#if !isDecisionNode}
		<p class="fp-help">
			Navigate to any decision node (OOP or IP to act) to lock action frequencies. You can still
			preview Max-Exploit or Re-solve with your staged locks below.
		</p>
	{:else}
		<!-- Target combo selector -->
		<div class="fp-lock-section">
			<div class="fp-lock-section-head">
				<span class="fp-label">1. Target Combos</span>
				<span class="fp-help num">
					Targeting <strong>{targetSlots.length}</strong> / {snapshot.combos.length} live combos ({formatPct(
						targetReachShare,
						1
					)} of reaching range)
				</span>
			</div>

			<div class="fp-pill-row" role="group" aria-label="Lock target scope">
				<button
					type="button"
					class="fp-tab-pill"
					aria-pressed={!targetSingleCombo && lockScope === 'all'}
					onclick={() => {
						targetSingleCombo = false;
						onScopeChange('all');
					}}
				>
					Entire Range
				</button>
				<button
					type="button"
					class="fp-tab-pill"
					aria-pressed={!targetSingleCombo && lockScope === 'cells'}
					onclick={() => {
						targetSingleCombo = false;
						onScopeChange('cells');
					}}
				>
					Selected Cells ({selectedLockCells.length})
				</button>
				<button
					type="button"
					class="fp-tab-pill"
					aria-pressed={!targetSingleCombo && lockScope === 'category'}
					disabled={categoryOptions.length === 0}
					onclick={() => {
						targetSingleCombo = false;
						onScopeChange('category');
					}}
				>
					Hand Category
				</button>
				{#if currentComboLabel}
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={targetSingleCombo}
						onclick={() => {
							targetSingleCombo = !targetSingleCombo;
						}}
					>
						Single Combo ({currentComboLabel})
					</button>
				{/if}
			</div>

			{#if !targetSingleCombo && lockScope === 'cells'}
				<div class="fp-lock-subbar">
					<span class="fp-help">
						Click cells on the 13×13 grid to toggle them in this lock target.
					</span>
					<div class="fp-btn-row">
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							onclick={onAddCurrentHandCell}
						>
							+ {selectedHand}
						</button>
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							disabled={selectedLockCells.length === 0}
							onclick={onClearSelectedCells}
						>
							Clear cells
						</button>
					</div>
				</div>
				<div class="fp-pill-row fp-lock-cells-tray" aria-label="Selected hand class cells">
					{#if selectedLockCells.length > 0}
						{#each selectedLockCells as cellLbl (cellLbl)}
							<span class="fp-tag fp-mono">{cellLbl}</span>
						{/each}
					{:else}
						<span class="fp-help">
							No cells selected yet — click cells on the 13×13 grid below.
						</span>
					{/if}
				</div>
			{:else if !targetSingleCombo && lockScope === 'category'}
				<div class="fp-field">
					<label class="fp-label" for="lock-category-select">Made hand or draw bucket</label>
					<select
						id="lock-category-select"
						class="fp-select"
						value={effectiveCategoryKey ?? ''}
						onchange={(e) => {
							selectedCategoryKey = (e.currentTarget as HTMLSelectElement).value || null;
						}}
					>
						{#each categoryOptions as opt (opt.key)}
							<option value={opt.key}>
								{opt.group}: {opt.label} ({opt.count} live combos)
							</option>
						{/each}
					</select>
				</div>
			{/if}

			{#if !targetSingleCombo}
				<div class="fp-pill-row items-center" role="group" aria-label="Suit filter">
					<span class="fp-help">Suit filter:</span>
					{#each SUIT_FILTERS as sf (sf.id)}
						<button
							type="button"
							class="fp-tab-pill fp-tab-pill-xs"
							aria-pressed={suitFilter === sf.id}
							onclick={() => {
								suitFilter = sf.id;
							}}
						>
							<span class={sf.cls}>{sf.label}</span>
						</button>
					{/each}
				</div>
			{/if}
		</div>

		<!-- Spread mode -->
		<div class="fp-lock-section">
			<div class="fp-lock-section-head">
				<span class="fp-label">2. Frequency Spread Mode</span>
				<span class="fp-help">
					{SPREAD_MODES.find((m) => m.id === spreadMode)?.hint ?? ''}
				</span>
			</div>
			<div class="fp-pill-row" role="group" aria-label="Frequency spread mode">
				{#each SPREAD_MODES as m (m.id)}
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={spreadMode === m.id}
						onclick={() => {
							spreadMode = m.id;
							serverFitNote = null;
							serverFitError = null;
							if (
								m.id !== 'least_exploitable' &&
								existingPendingHere &&
								targetSlots.length > 0 &&
								targetFreqs.length === actions.length
							) {
								applyFrequenciesLocally(targetFreqs, m.id);
							}
						}}
					>
						{m.label}
					</button>
				{/each}
				{#if spreadMode === 'least_exploitable'}
					<button
						type="button"
						class="fp-btn fp-btn-primary fp-btn-sm"
						disabled={serverFitLoading || targetSlots.length === 0}
						onclick={() => void handleRunServerFit('least_exploitable')}
					>
						{serverFitLoading ? 'Fitting…' : 'Compute Least Exploitable'}
					</button>
				{/if}
			</div>
			{#if serverFitError}
				<div class="fp-alert fp-alert-error" role="alert">{serverFitError}</div>
			{/if}
			{#if serverFitNote}
				<div class="fp-alert fp-alert-ok num" role="status">{serverFitNote}</div>
			{/if}
		</div>

		<!-- Linked action sliders -->
		<div class="fp-lock-section">
			<div class="fp-lock-section-head">
				<span class="fp-label">3. Action Frequencies (linked · sums to 100%)</span>
				<div class="fp-btn-row">
					{#each actions as act, idx (act.child)}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							disabled={targetSlots.length === 0}
							onclick={() => handlePurePreset(idx)}
						>
							100% {act.short_code}
						</button>
					{/each}
					{#if actions.length === 2}
						<button
							type="button"
							class="fp-btn fp-btn-ghost fp-btn-sm"
							disabled={targetSlots.length === 0}
							onclick={handleEqualSplitPreset}
						>
							50 / 50
						</button>
					{/if}
				</div>
			</div>

			<div class="fp-lock-sliders" role="group" aria-label="Linked action frequency sliders">
				{#each actions as act, idx (act.child)}
					{@const pct = Math.round((targetFreqs[idx] ?? 0) * 100)}
					{@const gtoVal = currentSubsetFreqs[idx] ?? gtoRangeFreqs[idx] ?? 0}
					{@const color = actionColors[idx]?.bg ?? HEATMAP_STOPS.neutral}
					<div class="fp-lock-slider-row">
						<div class="fp-lock-slider-label">
							<svg width="11" height="11" viewBox="0 0 11 11" aria-hidden="true">
								<rect x="0" y="0" width="11" height="11" rx="2" fill={color} />
							</svg>
							<label for={`lock-slider-${idx}`} class="fp-lock-action-name">
								{formatActionText(act.text)}
							</label>
							<span class="fp-help num">
								(current {formatPct(gtoVal, 1)})
							</span>
						</div>

						<div class="fp-lock-slider-controls">
							<input
								id={`lock-slider-${idx}`}
								type="range"
								min="0"
								max="100"
								step="1"
								class="fp-range-slider"
								value={pct}
								disabled={targetSlots.length === 0 || pinnedActions[idx]}
								oninput={(e) =>
									handleSliderChange(idx, Number((e.currentTarget as HTMLInputElement).value))}
							/>
							<input
								type="number"
								min="0"
								max="100"
								step="1"
								aria-label={`${formatActionText(act.text)} percentage`}
								class="fp-input fp-lock-pct-input num"
								value={pct}
								disabled={targetSlots.length === 0 || pinnedActions[idx]}
								onchange={(e) =>
									handleSliderChange(idx, Number((e.currentTarget as HTMLInputElement).value))}
							/>
							<span class="fp-help">%</span>
							{#if actions.length >= 3}
								<button
									type="button"
									class="fp-tab-pill fp-tab-pill-xs"
									aria-pressed={Boolean(pinnedActions[idx])}
									onclick={() => handleTogglePin(idx)}
									title="Pin this action while adjusting others"
								>
									{pinnedActions[idx] ? 'Pinned' : 'Pin'}
								</button>
							{/if}
						</div>
					</div>
				{/each}
			</div>

			<!-- Live GTO vs Locked aggregate distribution bar -->
			<div class="fp-lock-compare-bars" aria-label="GTO versus locked range frequency bar">
				<div class="fp-lock-bar-row">
					<span class="fp-help">GTO</span>
					<svg
						class="fp-combo-bar-svg"
						viewBox="0 0 100 10"
						preserveAspectRatio="none"
						aria-hidden="true"
					>
						<rect x="0" y="0" width="100" height="10" fill={HEATMAP_STOPS.empty} />
						{#each gtoBarSegments as seg, sIdx (`gto-${sIdx}`)}
							<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
						{/each}
					</svg>
				</div>
				<div class="fp-lock-bar-row">
					<span class="fp-help">Lock</span>
					<svg
						class="fp-combo-bar-svg"
						viewBox="0 0 100 10"
						preserveAspectRatio="none"
						aria-hidden="true"
					>
						<rect x="0" y="0" width="100" height="10" fill={HEATMAP_STOPS.empty} />
						{#each activeBarSegments as seg, sIdx (`lock-${sIdx}`)}
							<rect x={seg.x} y="0" width={seg.w} height="10" fill={seg.fill} />
						{/each}
					</svg>
				</div>
			</div>
		</div>
	{/if}

	<!-- Staged / Pending locks queue -->
	{#if pendingLocks.length > 0}
		<div class="fp-lock-queue" aria-label="Staged node locks">
			<div class="fp-lock-section-head">
				<span class="fp-label">Staged Locks ({pendingLocks.length})</span>
				<span class="fp-badge-measured">Spot provenance verified</span>
			</div>
			<div class="fp-pill-row">
				{#each pendingLocks as item (item.node)}
					<div class="fp-lock-chip {item.node === snapshot.node.id ? 'fp-lock-chip-active' : ''}">
						<button type="button" class="fp-lock-chip-jump" onclick={() => onJumpNode(item.node)}>
							<strong>{playerLabel(item.player)}</strong>
							<span class="fp-mono">{item.line ? item.line : 'root'}</span>
							<span class="fp-help">· {item.summary}</span>
						</button>
						<button
							type="button"
							class="fp-lock-chip-remove"
							aria-label={`Remove pending lock on node ${item.node}`}
							onclick={() => onRemovePendingLock(item.node)}
						>
							×
						</button>
					</div>
				{/each}
			</div>
		</div>
	{/if}

	<!-- Primary actions: Instant Max-Exploit & Re-solve with Locks -->
	<div class="fp-lock-actions">
		<button
			type="button"
			class="fp-btn fp-btn-secondary"
			disabled={exploitLoading || !canRunExploitOrSolve}
			onclick={() => onPreviewExploit(defaultExploitHero)}
		>
			{exploitLoading ? 'Computing Max-Exploit…' : 'Preview Max-Exploit'}
		</button>
		<button
			type="button"
			class="fp-btn fp-btn-primary"
			disabled={solvingLocked || pendingLocks.length === 0}
			onclick={onResolveWithLocks}
		>
			{solvingLocked ? 'Starting Locked Solve…' : 'Re-solve with Locks'}
		</button>
		<button
			type="button"
			class="fp-btn fp-btn-ghost fp-btn-sm"
			disabled={pendingLocks.length === 0}
			onclick={onOpenInSetupWithLocks}
		>
			Open in Setup with Locks
		</button>
	</div>

	{#if exploitError}
		<div class="fp-alert fp-alert-error" role="alert">{exploitError}</div>
	{/if}

	<!-- Instant Max-Exploit Best Response report -->
	{#if exploitReport}
		<div class="fp-exploit-panel" aria-label="Max-Exploit Best Response report">
			<div class="fp-lock-section-head">
				<div>
					<p class="fp-kicker">
						Instant Max-Exploit Best Response · {exploitReport.elapsed_ms} ms
					</p>
					<h3 class="fp-h2 mb-0">
						{playerLabel(exploitReport.hero)} Max-Exploit vs Locked {playerLabel(
							exploitReport.hero === 0 ? 1 : 0
						)}
					</h3>
				</div>
				<div class="fp-btn-row">
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={exploitReport.hero === 0}
						onclick={() => onPreviewExploit(0)}
					>
						OOP Exploit
					</button>
					<button
						type="button"
						class="fp-tab-pill"
						aria-pressed={exploitReport.hero === 1}
						onclick={() => onPreviewExploit(1)}
					>
						IP Exploit
					</button>
					{#if exploitReport.inspected}
						<button
							type="button"
							class="fp-btn fp-btn-sm {viewingExploitGrid ? 'fp-btn-primary' : 'fp-btn-secondary'}"
							aria-pressed={viewingExploitGrid}
							onclick={() => onToggleViewExploitGrid(!viewingExploitGrid)}
						>
							{viewingExploitGrid ? 'Hide Max-Exploit Grid' : 'Show Max-Exploit on 13×13 Grid'}
						</button>
					{/if}
				</div>
			</div>

			<div class="fp-stat-strip-compact">
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Equilibrium EV ({playerLabel(exploitReport.hero)})</span>
					<span class="fp-stat-value num">
						{formatEvShort(exploitReport.equilibrium_ev)}
						{unit}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">GTO vs Lock EV</span>
					<span class="fp-stat-value num">
						{formatEvShort(exploitReport.base_ev)}
						{unit}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Max-Exploit BR EV</span>
					<span class="fp-stat-value num fp-ev-pos">
						{formatEvShort(exploitReport.br_ev)}
						{unit}
					</span>
				</div>
				<div class="fp-stat-compact">
					<span class="fp-stat-label">Exploit Gain (BR − GTO)</span>
					<span class="fp-stat-value num fp-ev-pos">
						+{formatNumber(Math.max(0, exploitReport.exploit_gain), 3)}
						{unit}
						<span class="fp-badge-measured">
							+{formatNumber(Math.max(0, exploitReport.exploit_gain_pct_of_pot), 2)}% pot
						</span>
					</span>
				</div>
			</div>

			{#if exploitReport.top_shifts.length > 0}
				<div class="fp-section-stack gap-2">
					<span class="fp-label">
						Highest-Impact Counter-Adjustments (click a node to inspect its 13×13 Max-Exploit grid)
					</span>
					<div class="fp-shift-list" role="group" aria-label="Max-exploit counter-adjustment nodes">
						{#each exploitReport.top_shifts.slice(0, 6) as shift (shift.node)}
							{@const isInspected = exploitReport.inspected?.node === shift.node}
							<button
								type="button"
								class="fp-shift-row {isInspected ? 'fp-shift-row-active' : ''}"
								onclick={() => onPreviewExploit(exploitReport.hero, shift.node)}
							>
								<div class="fp-shift-head">
									<span class="fp-mono">
										{streetLabel(shift.street)} · {shift.line ? shift.line : 'root'}
									</span>
									<span class="fp-badge-subtle num">
										Max Δ {formatPct(shift.max_freq_delta, 1)}
									</span>
								</div>
								<div class="fp-shift-freqs num">
									{#each shift.actions as act, aIdx (act.child)}
										<span>
											{act.short_code}: {formatPct(shift.base_freqs[aIdx] ?? 0, 0)} →
											<strong>{formatPct(shift.br_freqs[aIdx] ?? 0, 0)}</strong>
										</span>
									{/each}
								</div>
							</button>
						{/each}
					</div>
				</div>
			{/if}
		</div>
	{/if}
</section>
