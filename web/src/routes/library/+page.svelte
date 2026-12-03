<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { cardAssetPath } from '#lib/art/manifest.ts';
	import {
		ApiClientError,
		deleteSolution,
		exportSolutionUrl,
		getSolution,
		importSolution,
		listSolutions,
		patchSolution
	} from '#lib/solver/api.ts';
	import type { SolutionSummary, Street } from '#lib/solver/api-types.ts';
	import {
		formatBytes,
		formatDateShort,
		formatNumber,
		formatUnitSuffix,
		streetLabel
	} from '#lib/solver/grid.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';
	import { computeSpotFingerprint } from '#lib/solver/locks.ts';

	let items = $state<SolutionSummary[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let loadError = $state<string | null>(null);

	// Filters
	let streetFilter = $state<Street | ''>('');
	let payoffFilter = $state<'chips' | 'cste' | ''>('');
	let boardFilter = $state('');
	let tagFilter = $state('');
	let queryFilter = $state('');
	let scopeFilter = $state<'all' | 'featured' | 'mine'>('all');

	// Import upload state
	let importTitle = $state('');
	let importTags = $state('');
	let importFile = $state<File | null>(null);
	let importing = $state(false);
	let importError = $state<string | null>(null);
	let importSuccess = $state<string | null>(null);

	// Inline rename / notes editor per card
	let editingId = $state<string | null>(null);
	let editTitle = $state('');
	let editTags = $state('');
	let editNotes = $state('');
	let savingId = $state<string | null>(null);

	// Inline delete confirmation per card
	let confirmDeleteId = $state<string | null>(null);
	let deletingId = $state<string | null>(null);
	let actionError = $state<string | null>(null);

	// Quick 2-spot compare selection
	let compareAnchor = $state<SolutionSummary | null>(null);

	let filterTimer: ReturnType<typeof setTimeout> | null = null;
	let listAbort: AbortController | null = null;

	const setupHref = resolve('/setup');
	const compareHref = resolve('/compare');
	const trainHref = resolve('/train');

	function openCompare(idA: string, idB: string): void {
		const target = `${compareHref}?a=${encodeURIComponent(idA)}&b=${encodeURIComponent(idB)}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function openInTrainer(sol: SolutionSummary): void {
		const target = `${trainHref}?sol=${encodeURIComponent(sol.slug ?? sol.id)}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	function handlePickCompare(sol: SolutionSummary): void {
		if (!compareAnchor) {
			compareAnchor = sol;
			return;
		}
		if (compareAnchor.id === sol.id) {
			compareAnchor = null;
			return;
		}
		const a = compareAnchor.slug ?? compareAnchor.id;
		const b = sol.slug ?? sol.id;
		compareAnchor = null;
		openCompare(a, b);
	}

	async function fetchLibrary(): Promise<void> {
		listAbort?.abort();
		const ac = new AbortController();
		listAbort = ac;
		loading = true;
		loadError = null;
		try {
			const res = await listSolutions(
				{
					street: streetFilter,
					payoff_unit: payoffFilter,
					board: boardFilter,
					tag: tagFilter,
					q: queryFilter,
					featured: scopeFilter === 'featured' ? true : scopeFilter === 'mine' ? false : undefined,
					limit: 50
				},
				ac.signal
			);
			if (ac.signal.aborted) return;
			items = res.items;
			total = res.total;
		} catch (err) {
			if ((err as Error).name !== 'AbortError') {
				loadError = err instanceof Error ? err.message : 'Unable to load solution library.';
			}
		} finally {
			if (!ac.signal.aborted) {
				loading = false;
			}
		}
	}

	function scheduleRefresh(): void {
		if (filterTimer) clearTimeout(filterTimer);
		filterTimer = setTimeout(() => {
			void fetchLibrary();
		}, 180);
	}

	function openInWorkbench(sol: SolutionSummary): void {
		const target = `${resolve('/')}?sol=${encodeURIComponent(sol.slug ?? sol.id)}`;
		// eslint-disable-next-line svelte/no-navigation-without-resolve
		void goto(target);
	}

	async function handleDuplicateToSetup(sol: SolutionSummary): Promise<void> {
		actionError = null;
		try {
			const full = await getSolution(sol.slug ?? sol.id);
			const cfgCopy = JSON.parse(JSON.stringify(full.config)) as typeof full.config;
			appSession.stageSetupDraft({
				config: cfgCopy,
				storage: full.storage_mode,
				sourceTitle: full.title,
				originSpotFingerprint: computeSpotFingerprint(cfgCopy),
				parentSolutionId: full.id
			});
			await goto(setupHref);
		} catch (err) {
			actionError = err instanceof Error ? err.message : 'Unable to duplicate spot to setup.';
		}
	}

	function startEdit(sol: SolutionSummary): void {
		editingId = sol.id;
		editTitle = sol.title;
		editTags = sol.tags.join(', ');
		editNotes = sol.notes;
		actionError = null;
	}

	async function handleSaveEdit(ev: SubmitEvent, id: string): Promise<void> {
		ev.preventDefault();
		savingId = id;
		actionError = null;
		try {
			const tags = editTags
				.split(',')
				.map((t) => t.trim())
				.filter(Boolean);
			const updated = await patchSolution(id, {
				title: editTitle.trim(),
				notes: editNotes,
				tags
			});
			items = items.map((it) => (it.id === id ? updated : it));
			editingId = null;
		} catch (err) {
			actionError = err instanceof Error ? err.message : 'Failed to update solution.';
		} finally {
			savingId = null;
		}
	}

	async function handleConfirmDelete(id: string): Promise<void> {
		deletingId = id;
		actionError = null;
		try {
			await deleteSolution(id);
			items = items.filter((it) => it.id !== id);
			total = Math.max(0, total - 1);
			confirmDeleteId = null;
		} catch (err) {
			actionError = err instanceof Error ? err.message : 'Failed to delete solution.';
		} finally {
			deletingId = null;
		}
	}

	async function handleImportSubmit(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		importError = null;
		importSuccess = null;
		if (!importFile) {
			importError = 'Choose a .fpsol or solver-CLI .json file to import.';
			return;
		}
		if (appSession.isHosted && !appSession.canSolve) {
			appSession.openSignIn(
				'Sign in with Google and hold an active subscription to import private solutions on feltprep.com.'
			);
			return;
		}
		importing = true;
		try {
			const tags = importTags
				.split(',')
				.map((t) => t.trim())
				.filter(Boolean);
			const created = await importSolution(importFile, {
				title: importTitle.trim() || undefined,
				tags
			});
			importSuccess = `Imported "${created.title}" (${created.board}) cleanly after passing structure validation.`;
			importFile = null;
			importTitle = '';
			importTags = '';
			await fetchLibrary();
		} catch (err) {
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				appSession.openSignIn(err.message);
			} else {
				importError =
					err instanceof ApiClientError
						? `${err.message} (${err.code})`
						: err instanceof Error
							? err.message
							: 'Import failed structure validation.';
			}
		} finally {
			importing = false;
		}
	}

	onMount(() => {
		void appSession.ensureLoaded().then(() => fetchLibrary());
	});

	onDestroy(() => {
		if (filterTimer) clearTimeout(filterTimer);
		listAbort?.abort();
	});
</script>

<svelte:head>
	<title>Solution Library — FeltPrep</title>
</svelte:head>

<div class="fp-section-stack">
	<section class="fp-panel" aria-label="Solution library overview">
		<div class="flex flex-wrap items-center justify-between gap-3">
			<div>
				<p class="fp-kicker">PostgreSQL 18 + .fpsol Binary Archives</p>
				<h1 class="fp-h1">Solution Library</h1>
				<p class="fp-lead">
					Reopen curated examples and saved solutions instantaneously from compact binary archives,
					export CLI-compatible JSON, or import spots solved with the <code>solver</code> CLI.
				</p>
			</div>
			<a class="fp-btn fp-btn-primary" href={setupHref}>+ New Custom Spot</a>
		</div>
	</section>

	<!-- Filter Bar -->
	<section class="fp-panel" aria-label="Filter solutions">
		<div class="fp-field-grid">
			<div class="fp-field">
				<label class="fp-label" for="lib-q">Search (title, board, notes, tags)</label>
				<input
					id="lib-q"
					class="fp-input"
					bind:value={queryFilter}
					oninput={scheduleRefresh}
					placeholder="e.g. Qs Jh or BTN"
				/>
			</div>
			<div class="fp-field">
				<label class="fp-label" for="lib-street">Starting Street</label>
				<select
					id="lib-street"
					class="fp-select"
					bind:value={streetFilter}
					onchange={() => void fetchLibrary()}
				>
					<option value="">All streets</option>
					<option value="flop">Flop</option>
					<option value="turn">Turn</option>
					<option value="river">River</option>
				</select>
			</div>
			<div class="fp-field">
				<label class="fp-label" for="lib-payoff">Payoff Model</label>
				<select
					id="lib-payoff"
					class="fp-select"
					bind:value={payoffFilter}
					onchange={() => void fetchLibrary()}
				>
					<option value="">ChipEV &amp; ICM</option>
					<option value="chips">ChipEV (zero-sum)</option>
					<option value="cste">Tournament ICM (NashConv)</option>
				</select>
			</div>
			<div class="fp-field">
				<label class="fp-label" for="lib-tag">Tag</label>
				<input
					id="lib-tag"
					class="fp-input"
					bind:value={tagFilter}
					oninput={scheduleRefresh}
					placeholder="e.g. featured"
				/>
			</div>
			<div class="fp-field">
				<label class="fp-label" for="lib-board">Board Filter</label>
				<input
					id="lib-board"
					class="fp-input fp-mono"
					bind:value={boardFilter}
					oninput={scheduleRefresh}
					placeholder="Qs Jh"
				/>
			</div>
			<div class="fp-field">
				<label class="fp-label" for="lib-scope">Collection</label>
				<select
					id="lib-scope"
					class="fp-select"
					bind:value={scopeFilter}
					onchange={() => void fetchLibrary()}
				>
					<option value="all">Curated + Saved</option>
					<option value="featured">Curated Examples Only</option>
					<option value="mine">My Saved Solutions</option>
				</select>
			</div>
		</div>
	</section>

	<!-- Import Solution Panel -->
	<section class="fp-panel" aria-label="Import solution file">
		<h2 class="fp-h2">Import `.fpsol` or CLI `.json` Solution</h2>
		{#if appSession.isHosted && !appSession.canSolve}
			<div class="fp-alert fp-alert-warn flex flex-wrap items-center justify-between gap-3">
				<span>
					Sign in &amp; subscribe to save and import private solutions on feltprep.com — or clone
					and self-host free under MIT.
				</span>
				<button
					type="button"
					class="fp-btn fp-btn-primary fp-btn-sm"
					onclick={() =>
						appSession.openSignIn('Sign in with Google to save or import private solutions.')}
				>
					Sign In with Google
				</button>
			</div>
		{:else}
			<form class="fp-section-stack gap-3" onsubmit={handleImportSubmit}>
				<div class="fp-field-grid">
					<div class="fp-field">
						<label class="fp-label" for="import-file">Solution File (.fpsol or .json)</label>
						<input
							id="import-file"
							type="file"
							accept=".fpsol,.json,application/json,application/octet-stream"
							class="fp-input"
							onchange={(e) => {
								const files = (e.currentTarget as HTMLInputElement).files;
								importFile = files && files.length > 0 ? (files[0] ?? null) : null;
							}}
						/>
					</div>
					<div class="fp-field">
						<label class="fp-label" for="import-title">Optional Title</label>
						<input
							id="import-title"
							class="fp-input"
							bind:value={importTitle}
							placeholder="Defaults to board & street"
						/>
					</div>
					<div class="fp-field">
						<label class="fp-label" for="import-tags">Optional Tags (comma-separated)</label>
						<input
							id="import-tags"
							class="fp-input"
							bind:value={importTags}
							placeholder="cli-import, river"
						/>
					</div>
				</div>

				{#if importError}
					<div class="fp-alert fp-alert-error" role="alert">{importError}</div>
				{/if}
				{#if importSuccess}
					<div class="fp-alert fp-alert-ok" role="status">{importSuccess}</div>
				{/if}

				<div class="fp-btn-row">
					<button
						type="submit"
						class="fp-btn fp-btn-secondary fp-btn-sm"
						disabled={importing || !importFile}
					>
						{importing ? 'Validating & Importing…' : 'Upload & Validate Solution'}
					</button>
				</div>
			</form>
		{/if}
	</section>

	{#if actionError}
		<div class="fp-alert fp-alert-error" role="alert">{actionError}</div>
	{/if}

	{#if compareAnchor}
		<div
			class="fp-alert fp-alert-ok flex flex-wrap items-center justify-between gap-2"
			role="status"
		>
			<span>
				Compare Slot A selected: <strong>{compareAnchor.title}</strong> ({compareAnchor.board}) —
				click <strong>Compare as B</strong> on any second solution.
			</span>
			<button
				type="button"
				class="fp-btn fp-btn-ghost fp-btn-sm"
				onclick={() => {
					compareAnchor = null;
				}}
			>
				Clear Selection
			</button>
		</div>
	{/if}

	<!-- Solutions List -->
	<section aria-label="Saved and curated solutions">
		<div class="flex items-center justify-between gap-2 mb-3">
			<h2 class="fp-h2 mb-0">
				Solutions <span class="fp-help font-normal num">({total} matching)</span>
			</h2>
		</div>

		{#if loading}
			<div class="fp-panel">
				<p class="fp-help">Loading solution library…</p>
			</div>
		{:else if loadError}
			<div class="fp-panel fp-alert-error" role="alert">{loadError}</div>
		{:else if items.length === 0}
			<div class="fp-panel">
				<p class="fp-lead">No solutions match your current filter.</p>
			</div>
		{:else}
			<div class="fp-solution-list">
				{#each items as sol (sol.id)}
					{@const cards = sol.board.trim().split(/\s+/).filter(Boolean)}
					{@const unit = formatUnitSuffix(sol.payoff_unit)}
					<article class="fp-solution-card" data-solution-id={sol.id} aria-label={sol.title}>
						<div class="flex flex-wrap items-start justify-between gap-2">
							<div class="fp-card-row" role="group" aria-label={`Board ${sol.board}`}>
								{#each cards as card (card)}
									<img
										class="fp-playing-card fp-playing-card-sm"
										src={cardAssetPath(card)}
										alt={card}
										width="38"
										height="53"
									/>
								{/each}
							</div>
							<div class="flex flex-wrap gap-1">
								<span class="fp-badge-subtle">{streetLabel(sol.street)}</span>
								{#if sol.is_featured}
									<span class="fp-badge-subtle">Curated</span>
								{/if}
								{#if sol.storage_mode === 'i16'}
									<span class="fp-badge-i16">i16</span>
								{/if}
								{#if sol.payoff_unit === 'cste'}
									<span class="fp-badge-i16">ICM</span>
								{/if}
								{#if sol.has_locks}
									<span class="fp-badge-lock-pending">Locked</span>
								{/if}
							</div>
						</div>

						<div>
							<h3 class="fp-spot-title">{sol.title}</h3>
							<p class="fp-help num m-0 mt-1">
								Pot {formatNumber(sol.pot, 1)} · Stack {formatNumber(sol.effective_stack, 1)}
								{unit} ·
								{sol.metric === 'nashconv' ? 'NashConv' : 'Exploitability'}
								<strong>{formatNumber(sol.exploitability_pct, 3)}%</strong>
								<span class="fp-badge-measured">measured</span>
							</p>
							<p class="fp-help num m-0 mt-1">
								{sol.iterations} iters · {formatBytes(sol.file_bytes)} · {formatDateShort(
									sol.created_at
								)}
							</p>
						</div>

						{#if sol.notes}
							<p class="fp-help m-0">{sol.notes}</p>
						{/if}

						{#if sol.tags.length > 0}
							<div class="fp-tag-list">
								{#each sol.tags as tag (tag)}
									<span class="fp-tag">#{tag}</span>
								{/each}
							</div>
						{/if}

						{#if editingId === sol.id}
							<form
								class="fp-subpanel fp-section-stack gap-2"
								onsubmit={(e) => handleSaveEdit(e, sol.id)}
							>
								<div class="fp-field">
									<label class="fp-label" for={`edit-title-${sol.id}`}>Title</label>
									<input
										id={`edit-title-${sol.id}`}
										class="fp-input"
										bind:value={editTitle}
										required
									/>
								</div>
								<div class="fp-field">
									<label class="fp-label" for={`edit-tags-${sol.id}`}>Tags</label>
									<input id={`edit-tags-${sol.id}`} class="fp-input" bind:value={editTags} />
								</div>
								<div class="fp-field">
									<label class="fp-label" for={`edit-notes-${sol.id}`}>Notes</label>
									<textarea
										id={`edit-notes-${sol.id}`}
										class="fp-textarea"
										bind:value={editNotes}
										rows="2"></textarea>
								</div>
								<div class="fp-btn-row">
									<button
										type="submit"
										class="fp-btn fp-btn-primary fp-btn-sm"
										disabled={savingId === sol.id}
									>
										{savingId === sol.id ? 'Saving…' : 'Save'}
									</button>
									<button
										type="button"
										class="fp-btn fp-btn-ghost fp-btn-sm"
										onclick={() => {
											editingId = null;
										}}
									>
										Cancel
									</button>
								</div>
							</form>
						{/if}

						<div class="fp-btn-row mt-auto pt-1">
							<button
								type="button"
								class="fp-btn fp-btn-primary fp-btn-sm"
								onclick={() => openInWorkbench(sol)}
							>
								Open Study
							</button>
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => openInTrainer(sol)}
							>
								Train
							</button>
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => handlePickCompare(sol)}
							>
								{#if compareAnchor?.id === sol.id}
									Selected (A)
								{:else if compareAnchor}
									Compare as B
								{:else}
									Compare
								{/if}
							</button>
							{#if sol.parent_solution_id}
								<button
									type="button"
									class="fp-btn fp-btn-secondary fp-btn-sm"
									onclick={() => openCompare(sol.parent_solution_id!, sol.id)}
								>
									Compare vs Parent
								</button>
							{/if}
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => void handleDuplicateToSetup(sol)}
							>
								Edit &amp; Re-solve
							</button>
							<!-- eslint-disable svelte/no-navigation-without-resolve -->
							<a
								class="fp-btn fp-btn-ghost fp-btn-sm"
								rel="external"
								data-sveltekit-reload
								href={exportSolutionUrl(sol.id, 'fpsol')}
								download={`${sol.slug ?? sol.id}.fpsol`}
							>
								.fpsol
							</a>
							<a
								class="fp-btn fp-btn-ghost fp-btn-sm"
								rel="external"
								data-sveltekit-reload
								href={exportSolutionUrl(sol.id, 'json')}
								download={`${sol.slug ?? sol.id}.json`}
							>
								.json
							</a>
							<!-- eslint-enable svelte/no-navigation-without-resolve -->

							{#if !sol.is_featured}
								<button
									type="button"
									class="fp-btn fp-btn-ghost fp-btn-sm"
									onclick={() => startEdit(sol)}
								>
									Rename / Notes
								</button>

								{#if confirmDeleteId === sol.id}
									<button
										type="button"
										class="fp-btn fp-btn-danger fp-btn-sm"
										disabled={deletingId === sol.id}
										onclick={() => void handleConfirmDelete(sol.id)}
									>
										{deletingId === sol.id ? 'Deleting…' : 'Confirm Delete'}
									</button>
									<button
										type="button"
										class="fp-btn fp-btn-ghost fp-btn-sm"
										onclick={() => {
											confirmDeleteId = null;
										}}
									>
										Cancel
									</button>
								{:else}
									<button
										type="button"
										class="fp-btn fp-btn-ghost fp-btn-sm"
										onclick={() => {
											confirmDeleteId = sol.id;
										}}
									>
										Delete
									</button>
								{/if}
							{/if}
						</div>
					</article>
				{/each}
			</div>
		{/if}
	</section>
</div>
