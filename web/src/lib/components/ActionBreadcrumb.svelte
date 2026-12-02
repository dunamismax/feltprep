<script lang="ts">
	import type { ActionView, NodeSnapshot } from '#lib/solver/api-types.ts';
	import {
		actionVisual,
		cardRank,
		cardSuit,
		formatActionText,
		formatNumber,
		formatPct,
		playerLabel,
		streetLabel,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';

	interface Props {
		snapshot: NodeSnapshot;
		onSelectNode: (nodeId: number) => void;
		lockedNodeIds?: ReadonlySet<number>;
		pendingLockNodeIds?: ReadonlySet<number>;
		lockStudioOpen?: boolean;
		onToggleLockStudio?: () => void;
	}

	let {
		snapshot,
		onSelectNode,
		lockedNodeIds,
		pendingLockNodeIds,
		lockStudioOpen = false,
		onToggleLockStudio
	}: Props = $props();

	const actions = $derived<readonly ActionView[]>(snapshot.node.actions ?? []);
	const rangeFreqs = $derived<readonly number[] | null>(snapshot.range_action_freqs);

	const rootLocked = $derived(Boolean(lockedNodeIds?.has(0)));
	const rootPending = $derived(Boolean(pendingLockNodeIds?.has(0)));
	const currentPending = $derived(Boolean(pendingLockNodeIds?.has(snapshot.node.id)));
	const currentLocked = $derived(
		Boolean(snapshot.node.locked || lockedNodeIds?.has(snapshot.node.id))
	);

	const actionButtons = $derived(
		actions.map((act, idx) => {
			const vis = actionVisual(act, actions);
			const freq = rangeFreqs && idx < rangeFreqs.length ? rangeFreqs[idx] : null;
			return {
				act,
				idx,
				pillClass: vis.pillClass,
				freq,
				childLocked: Boolean(lockedNodeIds?.has(act.child)),
				childPending: Boolean(pendingLockNodeIds?.has(act.child))
			};
		})
	);

	const parentNodeId = $derived(
		snapshot.path.length > 0 ? (snapshot.path[snapshot.path.length - 1]?.node ?? 0) : null
	);
</script>

<div class="fp-section-stack gap-2">
	<nav class="fp-breadcrumb-row" aria-label="Action history breadcrumb">
		<button
			type="button"
			class="fp-crumb-btn {snapshot.node.id === 0 ? 'fp-crumb-btn-active' : ''}"
			onclick={() => onSelectNode(0)}
			aria-current={snapshot.node.id === 0 ? 'step' : undefined}
		>
			<span>Root ({streetLabel(snapshot.path[0]?.street ?? snapshot.node.street)})</span>
			{#if rootPending}
				<span class="fp-lock-dot fp-lock-dot-pending" title="Pending lock at root">Lock*</span>
			{:else if rootLocked}
				<span class="fp-lock-dot" title="Locked root node">Locked</span>
			{/if}
		</button>

		{#each snapshot.path as step, idx (`${step.node}-${step.child}`)}
			{@const isLast = idx === snapshot.path.length - 1}
			{@const stepPending = Boolean(pendingLockNodeIds?.has(step.child))}
			{@const stepLocked = Boolean(lockedNodeIds?.has(step.child))}
			<span class="fp-crumb-sep" aria-hidden="true">/</span>
			{#if step.kind === 'chance' && step.card}
				{@const suit = cardSuit(step.card)}
				<button
					type="button"
					class="fp-crumb-btn {isLast ? 'fp-crumb-btn-active' : ''}"
					title={`Change dealt ${step.street} card ${step.card}`}
					onclick={() => onSelectNode(step.node)}
				>
					<span>{streetLabel(step.street)}</span>
					<span class="fp-suit-chip {suitCssClass(suit)}">
						{cardRank(step.card)}{suitSymbol(suit)}
					</span>
				</button>
			{:else if step.action}
				<button
					type="button"
					class="fp-crumb-btn {isLast ? 'fp-crumb-btn-active' : ''}"
					onclick={() => onSelectNode(step.child)}
					aria-current={isLast ? 'step' : undefined}
				>
					<span>{playerLabel(step.player ?? 0)}</span>
					<span>{formatActionText(step.action.text)}</span>
					{#if stepPending}
						<span class="fp-lock-dot fp-lock-dot-pending" title="Pending node lock">Lock*</span>
					{:else if stepLocked}
						<span class="fp-lock-dot" title="Persisted node lock">Locked</span>
					{/if}
				</button>
			{/if}
		{/each}

		{#if parentNodeId !== null}
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm ml-auto"
				onclick={() => onSelectNode(parentNodeId)}
				title="Step back one node (Backspace or Escape)"
			>
				← Back
			</button>
		{/if}
	</nav>

	{#if snapshot.node.kind === 'decision'}
		<div class="fp-pill-row items-center" role="group" aria-label="Legal actions at current node">
			<span class="fp-badge-subtle">
				{playerLabel(snapshot.node.player ?? 0)} to act
			</span>
			{#if currentPending}
				<span class="fp-badge-lock-pending">Pending Lock</span>
			{:else if currentLocked}
				<span class="fp-badge-i16">Locked Node</span>
			{/if}
			{#each actionButtons as item (item.act.child)}
				<button
					type="button"
					class="fp-action-btn {item.pillClass}"
					onclick={() => onSelectNode(item.act.child)}
					title={`Shortcut ${item.idx + 1}: ${formatActionText(item.act.text)}`}
				>
					<span class="fp-action-key num" aria-hidden="true">{item.idx + 1}</span>
					<span>{formatActionText(item.act.text)}</span>
					{#if item.freq !== null}
						<span class="num">{formatPct(item.freq)}</span>
					{/if}
					{#if item.childPending}
						<span class="fp-lock-dot fp-lock-dot-pending" aria-label="Child node has pending lock">
							Lock*
						</span>
					{:else if item.childLocked}
						<span class="fp-lock-dot" aria-label="Child node is locked">Locked</span>
					{/if}
				</button>
			{/each}
			{#if onToggleLockStudio}
				<button
					type="button"
					class="fp-btn fp-btn-sm ml-auto {lockStudioOpen ? 'fp-btn-primary' : 'fp-btn-secondary'}"
					aria-pressed={lockStudioOpen}
					onclick={onToggleLockStudio}
				>
					{lockStudioOpen ? 'Close Lock Studio' : 'Lock Node'}
				</button>
			{/if}
		</div>
	{:else if snapshot.node.kind === 'chance'}
		<div class="fp-pill-row" role="group" aria-label="Chance node prompt">
			<span class="fp-badge-measured">
				Deal next card ({snapshot.node.valid_cards?.length ?? 0} live runouts)
			</span>
			<span class="fp-help">
				Pick any live card in the 52-Card Runout Explorer or press ← / → to step through runouts.
			</span>
		</div>
	{:else if snapshot.node.kind === 'terminal' && snapshot.node.terminal}
		<div class="fp-pill-row" role="group" aria-label="Terminal node outcome">
			{#if snapshot.node.terminal.kind === 'fold'}
				<span class="fp-pill fp-pill-fold">
					{playerLabel(snapshot.node.terminal.folder)} folds · {playerLabel(
						snapshot.node.terminal.folder === 0 ? 1 : 0
					)} wins <span class="num">{formatNumber(snapshot.node.terminal.pot)}</span> pot
				</span>
			{:else}
				<span class="fp-pill fp-pill-call">
					Showdown · <span class="num">{formatNumber(snapshot.node.terminal.pot)}</span> pot
				</span>
			{/if}
		</div>
	{/if}
</div>
