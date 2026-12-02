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
	}

	let { snapshot, onSelectNode }: Props = $props();

	const actions = $derived<readonly ActionView[]>(snapshot.node.actions ?? []);
	const rangeFreqs = $derived<readonly number[] | null>(snapshot.range_action_freqs);

	const actionButtons = $derived(
		actions.map((act, idx) => {
			const vis = actionVisual(act, actions);
			const freq = rangeFreqs && idx < rangeFreqs.length ? rangeFreqs[idx] : null;
			return {
				act,
				idx,
				pillClass: vis.pillClass,
				freq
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
			Root ({streetLabel(snapshot.path[0]?.street ?? snapshot.node.street)})
		</button>

		{#each snapshot.path as step, idx (`${step.node}-${step.child}`)}
			{@const isLast = idx === snapshot.path.length - 1}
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
		<div class="fp-pill-row" role="group" aria-label="Legal actions at current node">
			<span class="fp-badge-subtle">
				{playerLabel(snapshot.node.player ?? 0)} to act
			</span>
			{#if snapshot.node.locked}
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
				</button>
			{/each}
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
