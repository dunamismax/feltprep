<script lang="ts">
	import RangePresetLibrary from '#lib/components/RangePresetLibrary.svelte';
	import SuitComboPopover from '#lib/components/SuitComboPopover.svelte';
	import type { PreflopPreset } from '#lib/solver/presets.ts';
	import {
		buildRangePreviewFromWeights,
		cellCombos,
		clampWeight,
		NUM_COMBOS,
		parseRangeWeights,
		serializeRangeWeights,
		setCellWeight,
		setComboWeight,
		shouldEraseCellOnClick,
		weightsEqual,
		type ParsedRangePreview,
		type RangePreviewCell
	} from '#lib/solver/range.ts';

	interface Props {
		oopRange: string;
		ipRange: string;
		boardCards: readonly string[];
		onOopChange: (next: string) => void;
		onIpChange: (next: string) => void;
		onApplyPresetMatchup: (preset: PreflopPreset) => void;
	}

	let { oopRange, ipRange, boardCards, onOopChange, onIpChange, onApplyPresetMatchup }: Props =
		$props();

	type PlayerSide = 'oop' | 'ip';

	interface HistoryEntry {
		oop: string;
		ip: string;
	}

	const MAX_HISTORY = 60;
	const QUICK_WEIGHTS = [100, 75, 50, 25, 0] as const;

	let activePlayer = $state<PlayerSide>('oop');
	let brushPct = $state(100);
	let editorMode = $state<'paint' | 'suits'>('paint');
	let showPresetLibrary = $state(false);
	let statusNotice = $state<string | null>(null);

	// Hovered / focused cell for live inspector strip
	let focusedCellPos = $state<{ row: number; col: number }>({ row: 0, col: 0 });
	// Open suit-level combo popover target
	let suitPopoverTarget = $state<{ row: number; col: number } | null>(null);

	// Drag-painting ephemeral state (committed cleanly on pointerup)
	let isDragging = $state(false);
	let dragPlayer = $state<PlayerSide>('oop');
	let dragStrokeWeight = $state(1.0);
	let dragWeights = $state<Float32Array | null>(null);
	let dragPreText = $state<HistoryEntry | null>(null);
	let dragStartWeights = $state<Float32Array | null>(null);
	let lastPaintedCellKey = $state<string | null>(null);

	// Unified Undo / Redo stacks across OOP & IP ranges
	let undoStack = $state<HistoryEntry[]>([]);
	let redoStack = $state<HistoryEntry[]>([]);
	let lastPopoverComboKey = $state<string | null>(null);

	let gridContainerEl = $state<HTMLDivElement | null>(null);

	const brushWeight = $derived(clampWeight(brushPct / 100));

	// Parse external range strings (allowEmpty so Clear renders cleanly as 0 combos)
	const oopParsedWeights = $derived(parseRangeWeights(oopRange, { allowEmpty: true }));
	const ipParsedWeights = $derived(parseRangeWeights(ipRange, { allowEmpty: true }));

	// Keep last valid weights so typing an incomplete token in textarea doesn't blank the grid
	let lastValidOopWeights = $state<Float32Array>(new Float32Array(NUM_COMBOS));
	let lastValidIpWeights = $state<Float32Array>(new Float32Array(NUM_COMBOS));

	$effect(() => {
		if (oopParsedWeights.ok) {
			lastValidOopWeights = oopParsedWeights.weights;
		}
	});

	$effect(() => {
		if (ipParsedWeights.ok) {
			lastValidIpWeights = ipParsedWeights.weights;
		}
	});

	const effectiveOopWeights = $derived(
		isDragging && dragPlayer === 'oop' && dragWeights
			? dragWeights
			: oopParsedWeights.ok
				? oopParsedWeights.weights
				: lastValidOopWeights
	);

	const effectiveIpWeights = $derived(
		isDragging && dragPlayer === 'ip' && dragWeights
			? dragWeights
			: ipParsedWeights.ok
				? ipParsedWeights.weights
				: lastValidIpWeights
	);

	const oopPreview = $derived<ParsedRangePreview>(
		buildRangePreviewFromWeights(effectiveOopWeights, boardCards)
	);
	const ipPreview = $derived<ParsedRangePreview>(
		buildRangePreviewFromWeights(effectiveIpWeights, boardCards)
	);

	const activePreview = $derived(activePlayer === 'oop' ? oopPreview : ipPreview);
	const activeWeights = $derived(activePlayer === 'oop' ? effectiveOopWeights : effectiveIpWeights);
	const activePlayerLabel = $derived(
		activePlayer === 'oop' ? 'OOP (Out of Position)' : 'IP (In Position)'
	);

	const focusedCell = $derived<RangePreviewCell>(
		activePreview.grid[focusedCellPos.row * 13 + focusedCellPos.col] ?? activePreview.grid[0]!
	);

	const oopTextError = $derived(
		!oopParsedWeights.ok
			? oopParsedWeights.error
			: oopPreview.liveCombos <= 0
				? oopPreview.totalCombos > 0
					? 'Every OOP combo is blocked by the board cards.'
					: 'OOP range is empty — paint cells or load a preset.'
				: null
	);

	const ipTextError = $derived(
		!ipParsedWeights.ok
			? ipParsedWeights.error
			: ipPreview.liveCombos <= 0
				? ipPreview.totalCombos > 0
					? 'Every IP combo is blocked by the board cards.'
					: 'IP range is empty — paint cells or load a preset.'
				: null
	);

	function pushUndo(entry: HistoryEntry): void {
		const next = [...undoStack, entry];
		undoStack = next.length > MAX_HISTORY ? next.slice(next.length - MAX_HISTORY) : next;
		redoStack = [];
	}

	function currentSnapshot(): HistoryEntry {
		return { oop: oopRange, ip: ipRange };
	}

	function emitForPlayer(player: PlayerSide, nextText: string): void {
		if (player === 'oop') {
			onOopChange(nextText);
		} else {
			onIpChange(nextText);
		}
	}

	function commitWeightsForPlayer(
		player: PlayerSide,
		nextWeights: Float32Array,
		recordUndo = true
	): void {
		const prevWeights = player === 'oop' ? effectiveOopWeights : effectiveIpWeights;
		if (weightsEqual(prevWeights, nextWeights)) return;
		if (recordUndo) {
			pushUndo(currentSnapshot());
		}
		emitForPlayer(player, serializeRangeWeights(nextWeights));
	}

	function handleUndo(): void {
		if (undoStack.length === 0) return;
		const prev = undoStack[undoStack.length - 1]!;
		undoStack = undoStack.slice(0, -1);
		redoStack = [...redoStack, currentSnapshot()];
		lastPopoverComboKey = null;
		onOopChange(prev.oop);
		onIpChange(prev.ip);
		statusNotice = 'Undid last range edit.';
	}

	function handleRedo(): void {
		if (redoStack.length === 0) return;
		const next = redoStack[redoStack.length - 1]!;
		redoStack = redoStack.slice(0, -1);
		undoStack = [...undoStack, currentSnapshot()];
		lastPopoverComboKey = null;
		onOopChange(next.oop);
		onIpChange(next.ip);
		statusNotice = 'Redid range edit.';
	}

	function handleSwap(): void {
		pushUndo(currentSnapshot());
		lastPopoverComboKey = null;
		const prevOop = oopRange;
		const prevIp = ipRange;
		onOopChange(prevIp);
		onIpChange(prevOop);
		statusNotice = 'Swapped OOP and IP ranges.';
	}

	function handleClearActive(): void {
		const zeros = new Float32Array(NUM_COMBOS);
		if (
			weightsEqual(activeWeights, zeros) &&
			(activePlayer === 'oop' ? oopRange : ipRange) === ''
		) {
			return;
		}
		pushUndo(currentSnapshot());
		lastPopoverComboKey = null;
		emitForPlayer(activePlayer, '');
		statusNotice = `Cleared ${activePlayer.toUpperCase()} range.`;
	}

	function handleFillAllActive(): void {
		const ones = new Float32Array(NUM_COMBOS);
		ones.fill(1.0);
		if (weightsEqual(activeWeights, ones)) return;
		pushUndo(currentSnapshot());
		lastPopoverComboKey = null;
		emitForPlayer(activePlayer, 'random');
		statusNotice = `Filled ${activePlayer.toUpperCase()} range to 100% (random).`;
	}

	function handleFormatCompact(player: PlayerSide): void {
		const w = player === 'oop' ? effectiveOopWeights : effectiveIpWeights;
		const compact = serializeRangeWeights(w);
		const cur = player === 'oop' ? oopRange : ipRange;
		if (compact === cur) return;
		pushUndo(currentSnapshot());
		emitForPlayer(player, compact);
		statusNotice = `Formatted ${player.toUpperCase()} range into compact notation.`;
	}

	function openSuitPopover(row: number, col: number): void {
		focusedCellPos = { row, col };
		suitPopoverTarget = { row, col };
		lastPopoverComboKey = null;
	}

	function closeSuitPopover(): void {
		suitPopoverTarget = null;
		lastPopoverComboKey = null;
	}

	function applyDragCell(row: number, col: number): void {
		if (!dragWeights) return;
		const key = `${row},${col}`;
		if (lastPaintedCellKey === key) return;
		lastPaintedCellKey = key;
		dragWeights = setCellWeight(dragWeights, row, col, dragStrokeWeight);
	}

	function handleCellPointerDown(e: PointerEvent, cell: RangePreviewCell): void {
		if (e.button !== 0) return;
		focusedCellPos = { row: cell.row, col: cell.col };
		statusNotice = null;

		if (editorMode === 'suits' || e.shiftKey) {
			e.preventDefault();
			openSuitPopover(cell.row, cell.col);
			return;
		}

		e.preventDefault();
		const baseWeights = new Float32Array(activeWeights);
		const erase = shouldEraseCellOnClick(baseWeights, cell.row, cell.col, brushWeight, boardCards);
		dragPlayer = activePlayer;
		dragStrokeWeight = erase ? 0 : brushWeight;
		dragStartWeights = baseWeights;
		dragPreText = currentSnapshot();
		dragWeights = setCellWeight(baseWeights, cell.row, cell.col, dragStrokeWeight);
		lastPaintedCellKey = `${cell.row},${cell.col}`;
		isDragging = true;
	}

	function handleCellPointerEnter(cell: RangePreviewCell): void {
		focusedCellPos = { row: cell.row, col: cell.col };
		if (!isDragging) return;
		applyDragCell(cell.row, cell.col);
	}

	function handleGridPointerMove(e: PointerEvent): void {
		if (!isDragging || e.pointerType === 'mouse') return;
		const hit = document.elementFromPoint(e.clientX, e.clientY);
		const btn = hit?.closest('button[data-row][data-col]') as HTMLElement | null;
		if (!btn) return;
		const row = Number(btn.dataset.row);
		const col = Number(btn.dataset.col);
		if (Number.isInteger(row) && Number.isInteger(col)) {
			focusedCellPos = { row, col };
			applyDragCell(row, col);
		}
	}

	function finishDragStroke(): void {
		if (!isDragging) return;
		const finalWeights = dragWeights;
		const startWeights = dragStartWeights;
		const preText = dragPreText;
		const targetPlayer = dragPlayer;

		isDragging = false;
		dragWeights = null;
		dragStartWeights = null;
		dragPreText = null;
		lastPaintedCellKey = null;

		if (finalWeights && startWeights && preText && !weightsEqual(startWeights, finalWeights)) {
			pushUndo(preText);
			lastPopoverComboKey = null;
			emitForPlayer(targetPlayer, serializeRangeWeights(finalWeights));
		}
	}

	function handleCellKeydown(e: KeyboardEvent, cell: RangePreviewCell): void {
		let nextRow = cell.row;
		let nextCol = cell.col;
		if (e.key === 'ArrowRight') nextCol = Math.min(12, cell.col + 1);
		else if (e.key === 'ArrowLeft') nextCol = Math.max(0, cell.col - 1);
		else if (e.key === 'ArrowDown') nextRow = Math.min(12, cell.row + 1);
		else if (e.key === 'ArrowUp') nextRow = Math.max(0, cell.row - 1);
		else if (e.key === ' ') {
			e.preventDefault();
			const erase = shouldEraseCellOnClick(
				activeWeights,
				cell.row,
				cell.col,
				brushWeight,
				boardCards
			);
			const nextW = setCellWeight(activeWeights, cell.row, cell.col, erase ? 0 : brushWeight);
			commitWeightsForPlayer(activePlayer, nextW, true);
			return;
		} else if (e.key === 'Enter' || e.key === 's' || e.key === 'S') {
			e.preventDefault();
			openSuitPopover(cell.row, cell.col);
			return;
		} else {
			return;
		}

		e.preventDefault();
		focusedCellPos = { row: nextRow, col: nextCol };
		const nextBtn = gridContainerEl?.querySelector(
			`button[data-row="${nextRow}"][data-col="${nextCol}"]`
		) as HTMLButtonElement | null;
		nextBtn?.focus();
	}

	function handleEditorKeydown(e: KeyboardEvent): void {
		const target = e.target as HTMLElement | null;
		if (target && (target.tagName === 'TEXTAREA' || target.tagName === 'INPUT')) {
			return;
		}
		const mod = e.metaKey || e.ctrlKey;
		if (!mod) return;
		if (e.key.toLowerCase() === 'z') {
			e.preventDefault();
			if (e.shiftKey) handleRedo();
			else handleUndo();
		} else if (e.key.toLowerCase() === 'y') {
			e.preventDefault();
			handleRedo();
		}
	}

	function handlePopoverSetCombo(comboIdx: number, weight: number): void {
		const key = `${activePlayer}:${comboIdx}`;
		const shouldPush = lastPopoverComboKey !== key;
		lastPopoverComboKey = key;
		const nextW = setComboWeight(activeWeights, comboIdx, weight);
		commitWeightsForPlayer(activePlayer, nextW, shouldPush);
	}

	function handlePopoverSetBatch(updates: ReadonlyArray<{ index: number; weight: number }>): void {
		const nextW = new Float32Array(activeWeights);
		for (const u of updates) {
			nextW[u.index] = clampWeight(u.weight);
		}
		lastPopoverComboKey = null;
		commitWeightsForPlayer(activePlayer, nextW, true);
	}

	function handleApplyBothPreset(preset: PreflopPreset): void {
		pushUndo(currentSnapshot());
		lastPopoverComboKey = null;
		onApplyPresetMatchup(preset);
		statusNotice = `Loaded "${preset.label}" (OOP + IP + pot ${preset.startingPot} / stack ${preset.effectiveStack}bb).`;
		showPresetLibrary = false;
	}

	function handleApplySinglePreset(player: PlayerSide, range: string, label: string): void {
		pushUndo(currentSnapshot());
		lastPopoverComboKey = null;
		activePlayer = player;
		emitForPlayer(player, range);
		statusNotice = `Loaded "${label}" into ${player.toUpperCase()}.`;
	}

	function handleTextareaInput(player: PlayerSide, nextVal: string): void {
		activePlayer = player;
		lastPopoverComboKey = null;
		emitForPlayer(player, nextVal);
	}

	function cellFillColor(player: PlayerSide, weight: number): string {
		if (player === 'oop') {
			if (weight < 0.35) return '#15493a';
			if (weight < 0.7) return '#126b44';
			return '#0f7a49';
		}
		if (weight < 0.35) return '#163d54';
		if (weight < 0.7) return '#144f69';
		return '#155e75';
	}

	function cellSubText(cell: RangePreviewCell): string {
		if (cell.fullyBlocked) return 'Dead';
		if (cell.hasSuitSplit) {
			return `${cell.weightedLiveCombos.toFixed(1)}/${cell.liveCombos}`;
		}
		if (cell.avgWeight > 0 && cell.avgWeight < 0.999) {
			return `${Math.round(cell.avgWeight * 100)}%`;
		}
		if (cell.partiallyBlocked && cell.avgWeight > 0) {
			return `${cell.liveCombos}/${cell.maxCombos}`;
		}
		return '';
	}

	function cellAriaLabel(cell: RangePreviewCell): string {
		if (cell.fullyBlocked) {
			return `${cell.label}, fully blocked by board cards`;
		}
		const pct = Math.round(cell.avgWeight * 100);
		const split = cell.hasSuitSplit ? ', suit-level weights' : '';
		const blocked = cell.blockedCount > 0 ? `, ${cell.blockedCount} blocked by board` : '';
		return `${cell.label}, ${pct}% average weight, ${cell.weightedLiveCombos.toFixed(1)} of ${cell.liveCombos} live combos${split}${blocked}`;
	}

	const activeSuitComboCount = $derived(cellCombos(focusedCell.row, focusedCell.col).length);
</script>

<svelte:window onpointerup={finishDragStroke} onpointercancel={finishDragStroke} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fp-range-studio" onkeydown={handleEditorKeydown}>
	<!-- Top Player Switcher + Primary Actions -->
	<div class="fp-range-studio-head">
		<div class="fp-pill-row" role="group" aria-label="Select range player to paint">
			<button
				type="button"
				class="fp-tab-pill fp-player-tab-oop"
				aria-pressed={activePlayer === 'oop'}
				onclick={() => {
					activePlayer = 'oop';
				}}
				data-testid="range-tab-oop"
			>
				<span>OOP Range</span>
				<span class="fp-tab-count num">
					{oopPreview.liveCombos.toFixed(1)} ({oopPreview.livePctOf1326.toFixed(1)}%)
				</span>
			</button>
			<button
				type="button"
				class="fp-tab-pill fp-player-tab-ip"
				aria-pressed={activePlayer === 'ip'}
				onclick={() => {
					activePlayer = 'ip';
				}}
				data-testid="range-tab-ip"
			>
				<span>IP Range</span>
				<span class="fp-tab-count num">
					{ipPreview.liveCombos.toFixed(1)} ({ipPreview.livePctOf1326.toFixed(1)}%)
				</span>
			</button>
		</div>

		<div class="fp-btn-row">
			<button
				type="button"
				class="fp-btn fp-btn-secondary fp-btn-sm"
				aria-expanded={showPresetLibrary}
				onclick={() => {
					showPresetLibrary = !showPresetLibrary;
				}}
				data-testid="toggle-preset-library"
			>
				{showPresetLibrary ? 'Hide Preset Library' : 'Preflop Preset Library'}
			</button>
			<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={handleSwap}>
				Swap OOP ↔ IP
			</button>
		</div>
	</div>

	{#if showPresetLibrary}
		<RangePresetLibrary
			{boardCards}
			onApplyBoth={handleApplyBothPreset}
			onApplySingle={handleApplySinglePreset}
		/>
	{/if}

	<!-- Brush & History Toolbar -->
	<div class="fp-range-toolbar" role="toolbar" aria-label="Range brush controls">
		<div class="fp-brush-slider-group">
			<label class="fp-label mb-0" for="range-brush-slider"> Brush Weight </label>
			<input
				id="range-brush-slider"
				type="range"
				min="0"
				max="100"
				step="1"
				class="fp-range-slider fp-brush-slider"
				bind:value={brushPct}
			/>
			<span class="fp-brush-readout num" data-testid="brush-weight-readout">{brushPct}%</span>
		</div>

		<div class="fp-pill-row" role="group" aria-label="Quick brush weights">
			{#each QUICK_WEIGHTS as pct (pct)}
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-sm num"
					aria-pressed={brushPct === pct}
					onclick={() => {
						brushPct = pct;
					}}
				>
					{pct}%
				</button>
			{/each}
		</div>

		<div class="fp-range-toolbar-right">
			<div class="fp-pill-row" role="group" aria-label="Grid click mode">
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-sm"
					aria-pressed={editorMode === 'paint'}
					onclick={() => {
						editorMode = 'paint';
					}}
				>
					Paint
				</button>
				<button
					type="button"
					class="fp-tab-pill fp-tab-pill-sm"
					aria-pressed={editorMode === 'suits'}
					onclick={() => {
						editorMode = 'suits';
					}}
				>
					Suits
				</button>
			</div>

			<div class="fp-btn-row">
				<button
					type="button"
					class="fp-btn fp-btn-ghost fp-btn-sm"
					disabled={undoStack.length === 0}
					onclick={handleUndo}
					title="Undo last range change (Ctrl/Cmd+Z)"
				>
					Undo
				</button>
				<button
					type="button"
					class="fp-btn fp-btn-ghost fp-btn-sm"
					disabled={redoStack.length === 0}
					onclick={handleRedo}
					title="Redo range change (Ctrl/Cmd+Shift+Z)"
				>
					Redo
				</button>
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={handleFillAllActive}>
					All 100%
				</button>
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={handleClearActive}>
					Clear
				</button>
			</div>
		</div>
	</div>

	<!-- Focused / Hovered Cell Inspector Strip -->
	<div class="fp-hover-strip" data-testid="range-cell-strip">
		<div class="flex flex-wrap items-center gap-2">
			<strong class="num">{focusedCell.label}</strong>
			<span class="fp-help num">
				{#if focusedCell.fullyBlocked}
					0 / {activeSuitComboCount} live (all blocked by board)
				{:else}
					<strong>{focusedCell.weightedLiveCombos.toFixed(2)}</strong> / {focusedCell.liveCombos}
					live ({Math.round(focusedCell.avgWeight * 100)}%)
					{#if focusedCell.blockedCount > 0}
						· {focusedCell.blockedCount} blocked
					{/if}
					{#if focusedCell.hasSuitSplit}
						· Suit-weighted
					{/if}
				{/if}
			</span>
		</div>

		<div class="flex flex-wrap items-center gap-2">
			<span class="fp-help">Drag to paint · Right-click or Enter for suit combos</span>
			<button
				type="button"
				class="fp-btn fp-btn-secondary fp-btn-sm"
				onclick={() => openSuitPopover(focusedCell.row, focusedCell.col)}
				data-testid="edit-focused-suits-btn"
			>
				Edit {focusedCell.label} Suits
			</button>
		</div>
	</div>

	<!-- Interactive 13x13 Studio Matrix -->
	<div
		class="fp-range-grid-13"
		role="group"
		aria-label={`${activePlayerLabel} interactive 13 by 13 range editor`}
		bind:this={gridContainerEl}
		onpointermove={handleGridPointerMove}
		data-testid="range-editor-grid"
	>
		{#each activePreview.grid as cell (cell.label)}
			{@const isFocused = focusedCellPos.row === cell.row && focusedCellPos.col === cell.col}
			{@const sub = cellSubText(cell)}
			{@const fillH = Math.max(0, Math.min(100, cell.avgWeight * 100))}
			{@const barCount = cell.comboBars.length}
			{@const barWidth = barCount > 0 ? 100 / barCount : 100}
			<button
				type="button"
				class={`fp-rc-cell ${cell.fullyBlocked ? 'fp-rc-cell-dead' : ''} ${!cell.fullyBlocked && cell.avgWeight <= 0 && !cell.hasSuitSplit ? 'fp-rc-cell-empty' : ''} ${isFocused ? 'fp-rc-cell-focused' : ''}`}
				data-cell={cell.label}
				data-row={cell.row}
				data-col={cell.col}
				data-weight={Math.round(cell.avgWeight * 100)}
				data-suit-split={cell.hasSuitSplit ? 'true' : 'false'}
				data-blocked={cell.fullyBlocked ? 'full' : cell.partiallyBlocked ? 'partial' : 'none'}
				title={cellAriaLabel(cell)}
				onpointerdown={(e) => handleCellPointerDown(e, cell)}
				onpointerenter={() => handleCellPointerEnter(cell)}
				onfocus={() => {
					focusedCellPos = { row: cell.row, col: cell.col };
				}}
				oncontextmenu={(e) => {
					e.preventDefault();
					openSuitPopover(cell.row, cell.col);
				}}
				onkeydown={(e) => handleCellKeydown(e, cell)}
			>
				<svg
					class="fp-mcell-bg"
					viewBox="0 0 100 100"
					preserveAspectRatio="none"
					aria-hidden="true"
				>
					<rect
						x="0"
						y="0"
						width="100"
						height="100"
						fill={cell.fullyBlocked ? '#0b0e12' : '#10141b'}
					/>
					{#if cell.fullyBlocked}
						<line x1="0" y1="100" x2="100" y2="0" stroke="#263140" stroke-width="5" />
					{:else if cell.hasSuitSplit}
						{#each cell.comboBars as bar, k (k)}
							{@const bx = k * barWidth}
							{@const bh = Math.max(0, Math.min(100, bar.weight * 100))}
							{#if bar.blocked}
								<rect x={bx} y="0" width={barWidth} height="100" fill="#0b0e12" />
							{:else if bh > 0}
								<rect
									x={bx}
									y={100 - bh}
									width={barWidth}
									height={bh}
									fill={cellFillColor(activePlayer, bar.weight)}
								/>
							{/if}
						{/each}
						<polygon points="78,0 100,0 100,22" fill="#fbbf24" />
					{:else if fillH > 0}
						<rect
							x="0"
							y={100 - fillH}
							width="100"
							height={fillH}
							fill={cellFillColor(activePlayer, cell.avgWeight)}
						/>
					{/if}
					{#if cell.partiallyBlocked && !cell.fullyBlocked && !cell.hasSuitSplit}
						<polygon points="82,0 100,0 100,18" fill="#4e617a" />
					{/if}
				</svg>
				<span class="fp-rc-label">{cell.label}</span>
				{#if sub}
					<span class="fp-rc-sub num">{sub}</span>
				{/if}
			</button>
		{/each}
	</div>

	<!-- Legend & Status -->
	<div class="fp-range-legend">
		<span class="fp-help num">
			Active ({activePlayer.toUpperCase()}):
			<strong>{activePreview.liveCombos.toFixed(1)}</strong> / {activePreview.maxLiveCombos} live ({activePreview.livePctOf1326.toFixed(
				1
			)}% of 1,326 ·
			{activePreview.livePctOfUnblocked.toFixed(1)}% of live deck){activePreview.blockedCombos > 0
				? ` · ${activePreview.blockedCombos.toFixed(1)} blocked by board`
				: ''}
		</span>
		{#if statusNotice}
			<span class="fp-help" role="status">{statusNotice}</span>
		{/if}
	</div>

	<!-- Live Bidirectional PioSOLVER / Equilab Text Inputs (both players always accessible) -->
	<div class="fp-field-grid">
		<div
			class={`fp-subpanel fp-section-stack gap-2 ${activePlayer === 'oop' ? 'fp-range-box-active' : ''}`}
		>
			<div class="flex flex-wrap items-center justify-between gap-2">
				<label class="fp-label mb-0" for="setup-oop-range">OOP Range (Out of Position)</label>
				<div class="flex items-center gap-2">
					<span class="fp-help num">
						<strong>{oopPreview.liveCombos.toFixed(1)}</strong> live ({oopPreview.livePctOf1326.toFixed(
							1
						)}%){oopPreview.blockedCombos > 0
							? ` · ${oopPreview.blockedCombos.toFixed(1)} dead`
							: ''}
					</span>
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-xs"
						disabled={!oopParsedWeights.ok || oopPreview.totalCombos <= 0}
						onclick={() => handleFormatCompact('oop')}
					>
						Compact
					</button>
				</div>
			</div>
			<textarea
				id="setup-oop-range"
				class="fp-textarea"
				value={oopRange}
				onfocus={() => {
					activePlayer = 'oop';
				}}
				oninput={(e) => handleTextareaInput('oop', (e.currentTarget as HTMLTextAreaElement).value)}
				placeholder="22+,A2s+,K7s+,Q8s+,J8s+,T8s+,A9o+,KTo+,QJo"
				rows="3"></textarea>
			{#if oopTextError}
				<div class="fp-alert fp-alert-error" role="alert">{oopTextError}</div>
			{/if}
		</div>

		<div
			class={`fp-subpanel fp-section-stack gap-2 ${activePlayer === 'ip' ? 'fp-range-box-active' : ''}`}
		>
			<div class="flex flex-wrap items-center justify-between gap-2">
				<label class="fp-label mb-0" for="setup-ip-range">IP Range (In Position)</label>
				<div class="flex items-center gap-2">
					<span class="fp-help num">
						<strong>{ipPreview.liveCombos.toFixed(1)}</strong> live ({ipPreview.livePctOf1326.toFixed(
							1
						)}%){ipPreview.blockedCombos > 0 ? ` · ${ipPreview.blockedCombos.toFixed(1)} dead` : ''}
					</span>
					<button
						type="button"
						class="fp-btn fp-btn-ghost fp-btn-xs"
						disabled={!ipParsedWeights.ok || ipPreview.totalCombos <= 0}
						onclick={() => handleFormatCompact('ip')}
					>
						Compact
					</button>
				</div>
			</div>
			<textarea
				id="setup-ip-range"
				class="fp-textarea"
				value={ipRange}
				onfocus={() => {
					activePlayer = 'ip';
				}}
				oninput={(e) => handleTextareaInput('ip', (e.currentTarget as HTMLTextAreaElement).value)}
				placeholder="22+,A2s+,K2s+,Q2s+,J2s+,T3s+,A5o+,K8o+,Q9o+"
				rows="3"></textarea>
			{#if ipTextError}
				<div class="fp-alert fp-alert-error" role="alert">{ipTextError}</div>
			{/if}
		</div>
	</div>
</div>

{#if suitPopoverTarget}
	<SuitComboPopover
		row={suitPopoverTarget.row}
		col={suitPopoverTarget.col}
		weights={activeWeights}
		{boardCards}
		{brushWeight}
		playerLabel={activePlayerLabel}
		onSetCombo={handlePopoverSetCombo}
		onSetCombosBatch={handlePopoverSetBatch}
		onClose={closeSuitPopover}
	/>
{/if}
