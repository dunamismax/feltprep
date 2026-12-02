<script lang="ts">
	import {
		filterPreflopPresets,
		FORMAT_LABELS,
		POT_TYPE_LABELS,
		PREFLOP_PRESETS,
		type PreflopPreset,
		type PresetFormat,
		type PresetPotType
	} from '#lib/solver/presets.ts';
	import { parseRangePreview } from '#lib/solver/range.ts';

	interface Props {
		boardCards: readonly string[];
		onApplyBoth: (preset: PreflopPreset) => void;
		onApplySingle: (player: 'oop' | 'ip', range: string, label: string) => void;
	}

	let { boardCards, onApplyBoth, onApplySingle }: Props = $props();

	let searchQuery = $state('');
	let selectedFormat = $state<PresetFormat | 'all'>('all');
	let selectedStackBand = $state<'all' | '20-40' | '50-60' | '100' | '200'>('all');
	let selectedPotType = $state<PresetPotType | 'all'>('all');

	const formatOptions: ReadonlyArray<{ id: PresetFormat | 'all'; label: string }> = [
		{ id: 'all', label: 'All Formats' },
		{ id: '6max-cash', label: '6-Max Cash' },
		{ id: 'hu-cash', label: 'HU Cash' },
		{ id: 'mtt', label: 'MTT' }
	];

	const stackOptions: ReadonlyArray<{
		id: 'all' | '20-40' | '50-60' | '100' | '200';
		label: string;
	}> = [
		{ id: 'all', label: 'All Depths' },
		{ id: '20-40', label: '20–40bb' },
		{ id: '50-60', label: '50–60bb' },
		{ id: '100', label: '100bb' },
		{ id: '200', label: '200bb' }
	];

	const potOptions: ReadonlyArray<{ id: PresetPotType | 'all'; label: string }> = [
		{ id: 'all', label: 'All Pots' },
		{ id: 'srp', label: 'SRP' },
		{ id: '3bp', label: '3-Bet' },
		{ id: '4bp', label: '4-Bet' },
		{ id: 'bvb', label: 'BvB' },
		{ id: 'limp', label: 'Limped' }
	];

	const filtered = $derived<PreflopPreset[]>(
		filterPreflopPresets(PREFLOP_PRESETS, {
			query: searchQuery,
			format: selectedFormat,
			stackBand: selectedStackBand,
			potType: selectedPotType
		})
	);

	const enrichedPresets = $derived(
		filtered.map((preset) => {
			const oop = parseRangePreview(preset.oopRange, boardCards);
			const ip = parseRangePreview(preset.ipRange, boardCards);
			return {
				preset,
				oopPct: oop.ok ? oop.totalPctOf1326 : 0,
				ipPct: ip.ok ? ip.totalPctOf1326 : 0
			};
		})
	);

	function resetFilters(): void {
		searchQuery = '';
		selectedFormat = 'all';
		selectedStackBand = 'all';
		selectedPotType = 'all';
	}

	const hasActiveFilters = $derived(
		searchQuery.trim().length > 0 ||
			selectedFormat !== 'all' ||
			selectedStackBand !== 'all' ||
			selectedPotType !== 'all'
	);
</script>

<div class="fp-preset-library" data-testid="range-preset-library">
	<div class="fp-preset-controls">
		<div class="fp-preset-search-row">
			<label class="fp-sr-only" for="preset-search-input">Search preflop range presets</label>
			<input
				id="preset-search-input"
				type="search"
				class="fp-input"
				bind:value={searchQuery}
				placeholder="Search presets (e.g. BTN, UTG, 3-bet, 200bb, HU, MTT)…"
			/>
			{#if hasActiveFilters}
				<button type="button" class="fp-btn fp-btn-ghost fp-btn-sm" onclick={resetFilters}>
					Reset
				</button>
			{/if}
		</div>

		<div class="fp-preset-filter-rows">
			<div class="fp-pill-row" role="group" aria-label="Filter presets by game format">
				{#each formatOptions as opt (opt.id)}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-sm"
						aria-pressed={selectedFormat === opt.id}
						onclick={() => {
							selectedFormat = opt.id;
						}}
					>
						{opt.label}
					</button>
				{/each}
			</div>

			<div class="fp-pill-row" role="group" aria-label="Filter presets by stack depth">
				{#each stackOptions as opt (opt.id)}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-sm"
						aria-pressed={selectedStackBand === opt.id}
						onclick={() => {
							selectedStackBand = opt.id;
						}}
					>
						{opt.label}
					</button>
				{/each}
			</div>

			<div class="fp-pill-row" role="group" aria-label="Filter presets by pot type">
				{#each potOptions as opt (opt.id)}
					<button
						type="button"
						class="fp-tab-pill fp-tab-pill-sm"
						aria-pressed={selectedPotType === opt.id}
						onclick={() => {
							selectedPotType = opt.id;
						}}
					>
						{opt.label}
					</button>
				{/each}
			</div>
		</div>
	</div>

	<div class="fp-preset-meta-bar">
		<span class="fp-help num">
			Showing <strong>{enrichedPresets.length}</strong> of {PREFLOP_PRESETS.length} study matchups
		</span>
		<span class="fp-help">Approximate starting ranges · edit any cell freely after loading</span>
	</div>

	{#if enrichedPresets.length === 0}
		<div class="fp-alert" role="status">
			No preflop presets match your filter. Try clearing the search or switching format/depth.
		</div>
	{:else}
		<div class="fp-preset-grid">
			{#each enrichedPresets as item (item.preset.id)}
				{@const p = item.preset}
				<article class="fp-preset-card" data-preset-id={p.id}>
					<div class="fp-preset-card-head">
						<h4 class="fp-preset-title">{p.label}</h4>
						<div class="fp-tag-list">
							<span class="fp-tag">{FORMAT_LABELS[p.format]}</span>
							<span class="fp-tag num">{p.stackBb}bb</span>
							<span class="fp-tag">{POT_TYPE_LABELS[p.potType]}</span>
						</div>
					</div>

					<p class="fp-preset-desc">{p.description}</p>

					<div class="fp-preset-stats num">
						<span>OOP ({p.oopPosition}): <strong>{item.oopPct.toFixed(1)}%</strong></span>
						<span>IP ({p.ipPosition}): <strong>{item.ipPct.toFixed(1)}%</strong></span>
						<span>Pot {p.startingPot} · Eff {p.effectiveStack}bb</span>
					</div>

					<div class="fp-btn-row">
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() => onApplyBoth(p)}
						>
							Load Both
						</button>
						<button
							type="button"
							class="fp-btn fp-btn-secondary fp-btn-sm"
							onclick={() => onApplySingle('oop', p.oopRange, `${p.label} (OOP)`)}
						>
							OOP Only
						</button>
						<button
							type="button"
							class="fp-btn fp-btn-secondary fp-btn-sm"
							onclick={() => onApplySingle('ip', p.ipRange, `${p.label} (IP)`)}
						>
							IP Only
						</button>
					</div>
				</article>
			{/each}
		</div>
	{/if}
</div>
