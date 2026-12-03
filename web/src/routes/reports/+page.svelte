<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import BestSizeSweepView from '#lib/components/BestSizeSweepView.svelte';
	import ReportCompareView from '#lib/components/ReportCompareView.svelte';
	import ReportHandGrid from '#lib/components/ReportHandGrid.svelte';
	import ReportStrategyBar from '#lib/components/ReportStrategyBar.svelte';
	import StudioRangeEditor from '#lib/components/StudioRangeEditor.svelte';
	import {
		ApiClientError,
		cancelReport,
		deleteReport,
		getReport,
		getReportAggregate,
		getReportSubsets,
		listReports,
		patchReport,
		pauseReport,
		postReport,
		postReportPreflight,
		resumeReport,
		subscribeReportEvents
	} from '#lib/solver/api.ts';
	import type {
		AggregateFlopRow,
		AggregateReportView,
		BetSizings,
		Connectedness,
		PairingTexture,
		ReportDetail,
		ReportEvent,
		ReportPreflightResponse,
		ReportStatus,
		ReportSubsetId,
		ReportSummary,
		SizingPreset,
		SolveConfig,
		StorageMode,
		StreetSizings,
		SubsetMeta,
		SuitTexture,
		TournamentConfig
	} from '#lib/solver/api-types.ts';
	import {
		cardRank,
		cardSuit,
		formatBytes,
		formatDateShort,
		formatEqr,
		formatEvShort,
		formatPct,
		formatUnitSuffix,
		playerLabel,
		suitCssClass,
		suitSymbol
	} from '#lib/solver/grid.ts';
	import { validateTournamentConfig } from '#lib/solver/icm.ts';
	import type { PreflopPreset } from '#lib/solver/presets.ts';
	import { parseRangePreview } from '#lib/solver/range.ts';
	import {
		buildSweepReportPlans,
		filterFlopRows,
		filterHandClassRows,
		formatDurationSeconds,
		formatReportLineLabel,
		parseSweepCandidateSizes,
		reportStatusMeta,
		sortFlopRows,
		sortGroupRows,
		sortHandClassRows,
		splitBoardCards,
		type FlopSortKey,
		type GroupSortKey,
		type HandClassCategoryFilter,
		type HandClassSortKey,
		type SortDir,
		type SweepTargetPlayer
	} from '#lib/solver/reports.ts';
	import { appSession } from '#lib/solver/session.svelte.ts';

	type StudioTab = 'explore' | 'create' | 'compare' | 'sweep';
	type GroupTab = 'flop' | 'high_card' | 'texture' | 'hand_class';

	const pricingHref = resolve('/pricing');

	function clonePlain<T>(val: T): T {
		return JSON.parse(JSON.stringify($state.snapshot(val))) as T;
	}

	function defaultSizings(): BetSizings {
		const mk = (bet: number[], raise: number[], allin: boolean): StreetSizings => ({
			bet: { percents: [...bet], allin },
			raise: { percents: [...raise], allin },
			donk: { percents: [], allin: false }
		});
		const p = {
			flop: mk([33, 75], [60], false),
			turn: mk([75], [60], false),
			river: mk([75], [60], true)
		};
		return { oop: clonePlain(p), ip: clonePlain(p) };
	}

	// Top-level studio mode
	let activeTab = $state<StudioTab>('explore');

	// Public canonical subset catalog
	let subsets = $state<SubsetMeta[]>([]);
	let loadingSubsets = $state(true);

	// Saved reports & selection
	let reports = $state<ReportSummary[]>([]);
	let loadingReports = $state(false);
	let statusFilter = $state<ReportStatus | ''>('');
	let selectedReportId = $state<string | null>(null);
	let selectedDetail = $state<ReportDetail | null>(null);
	let selectedLine = $state<string>('');
	let aggregate = $state<AggregateReportView | null>(null);
	let loadingAggregate = $state(false);
	let aggregateError = $state<string | null>(null);
	let reportActionBusy = $state(false);
	let reportActionMsg = $state<string | null>(null);

	// Inline title editing
	let editingTitle = $state(false);
	let titleDraft = $state('');

	// Explorer grouping, filters & sorting
	let groupTab = $state<GroupTab>('flop');
	let flopSearch = $state('');
	let highCardFilter = $state('all');
	let suitFilter = $state<SuitTexture | 'all'>('all');
	let pairingFilter = $state<PairingTexture | 'all'>('all');
	let connFilter = $state<Connectedness | 'all'>('all');
	let flopSortKey = $state<FlopSortKey>('weight');
	let flopSortDir = $state<SortDir>('desc');

	let groupSortKey = $state<GroupSortKey>('default');
	let groupSortDir = $state<SortDir>('desc');

	let selectedHandCell = $state(0);
	let handCategoryFilter = $state<HandClassCategoryFilter>('all');
	let handSearch = $state('');
	let handSortKey = $state<HandClassSortKey>('ev');
	let handSortDir = $state<SortDir>('desc');

	// Compare & Sweep deep-selection state
	let compareInitialA = $state('');
	let compareInitialB = $state('');
	let sweepInitialId = $state('');

	// SSE lifecycle
	let closeSse: (() => void) | null = null;
	let sseReportId: string | null = null;
	let detailAbort: AbortController | null = null;
	let aggAbort: AbortController | null = null;

	// =========================================================================
	// New Report / Best-Size Sweep Builder state
	// =========================================================================
	let launchMode = $state<'single' | 'sweep'>('single');
	let selectedSubset = $state<ReportSubsetId>('47');
	let customFlopsText = $state('As Kd 7h\n9h 8h 7h\n7s 7d 2c');
	let reportTitle = $state('');
	let reportNotes = $state('');

	let oopRange = $state('AA,KK,QQ,JJ,TT,99,AKs,AQs,AJs,KQs,AKo,AQo');
	let ipRange = $state('AA,KK,QQ,JJ,TT,99,88,AKs,AQs,AJs,ATs,KQs,KJs,QJs,AKo,AQo,KQo');
	let showRangeEditor = $state(false);
	let startingPot = $state(6.0);
	let effectiveStack = $state(97.0);
	let selectedSizingId = $state('standard');
	let sizings = $state<BetSizings>(defaultSizings());
	let flopBetOopText = $state('33, 75');
	let flopBetIpText = $state('33, 75');

	// Sweep-specific parameters
	let sweepSizesText = $state('25, 33, 50, 75, 100');
	let sweepTargetPlayer = $state<SweepTargetPlayer>('oop');
	let sweepIncludeBaseline = $state(true);

	// Optional Rake / ICM
	let rakeEnabled = $state(false);
	let rakePercent = $state(5.0);
	let rakeCap = $state(3.0);
	let icmEnabled = $state(false);
	let icmStacksText = $state('3000, 1500, 1500, 900, 600, 1100');
	let icmPayoutsText = $state('50, 30, 20');
	let icmOopSeat = $state(1);
	let icmIpSeat = $state(3);

	// Solver accuracy & storage
	let storageMode = $state<StorageMode>('i16');
	let targetExploitability = $state(0.5);
	let maxIterations = $state(200);
	let saveSolutions = $state(false);

	// Preflight & submit state
	let preflight = $state<ReportPreflightResponse | null>(null);
	let preflightLoading = $state(false);
	let preflightError = $state<string | null>(null);
	let submitting = $state(false);
	let submitError = $state<string | null>(null);
	let preflightTimer: ReturnType<typeof setTimeout> | null = null;
	let preflightAbort: AbortController | null = null;

	const selectedReport = $derived<ReportSummary | null>(
		reports.find((r) => r.id === selectedReportId) ?? null
	);

	const filteredReports = $derived(
		statusFilter ? reports.filter((r) => r.status === statusFilter) : reports
	);

	const oopPreview = $derived(parseRangePreview(oopRange, []));
	const ipPreview = $derived(parseRangePreview(ipRange, []));

	const parsedCustomFlops = $derived.by(() =>
		customFlopsText
			.split(/[\n,;]+/)
			.map((s) => s.trim())
			.filter(Boolean)
	);

	const sweepSizesParsed = $derived(parseSweepCandidateSizes(sweepSizesText));

	function parseNumberList(raw: string): number[] | null {
		const parts = raw
			.split(',')
			.map((s) => s.trim())
			.filter(Boolean);
		if (parts.length === 0) return [];
		const nums: number[] = [];
		for (const p of parts) {
			const n = Number(p);
			if (!Number.isFinite(n)) return null;
			nums.push(n);
		}
		return nums;
	}

	const tournamentParse = $derived.by<{ config: TournamentConfig | null; error: string | null }>(
		() => {
			if (!icmEnabled) return { config: null, error: null };
			const stacks = parseNumberList(icmStacksText);
			const payouts = parseNumberList(icmPayoutsText);
			if (stacks === null) return { config: null, error: 'Tournament stacks must be numbers.' };
			if (payouts === null) return { config: null, error: 'Tournament payouts must be numbers.' };
			const t: TournamentConfig = { stacks, payouts, seats: [icmOopSeat, icmIpSeat] };
			const res = validateTournamentConfig(t, effectiveStack, rakeEnabled ? rakePercent : 0);
			return { config: res.ok ? t : null, error: res.error };
		}
	);

	const builderValidationError = $derived.by<string | null>(() => {
		if (selectedSubset === 'custom' && parsedCustomFlops.length === 0) {
			return 'Enter at least one 3-card flop (e.g. As Kd 7h) for Custom Flops.';
		}
		if (!oopPreview.ok) return `OOP range: ${oopPreview.error}`;
		if (!ipPreview.ok) return `IP range: ${ipPreview.error}`;
		if (!Number.isFinite(startingPot) || startingPot <= 0) return 'Starting pot must be positive.';
		if (!Number.isFinite(effectiveStack) || effectiveStack <= 0) {
			return 'Effective stack must be positive.';
		}
		if (rakeEnabled && icmEnabled) {
			return 'Tournament ICM pots cannot be raked; disable either Rake or ICM.';
		}
		if (icmEnabled && tournamentParse.error) return tournamentParse.error;
		if (launchMode === 'sweep' && sweepSizesParsed.error) return sweepSizesParsed.error;
		return null;
	});

	function buildBaseConfig(): SolveConfig {
		const sCopy = clonePlain(sizings);
		if (launchMode === 'single') {
			const oopFlop = parseNumberList(flopBetOopText);
			const ipFlop = parseNumberList(flopBetIpText);
			if (oopFlop && oopFlop.length > 0) sCopy.oop.flop.bet.percents = oopFlop;
			if (ipFlop && ipFlop.length > 0) sCopy.ip.flop.bet.percents = ipFlop;
		} else if (sweepSizesParsed.sizes.length >= 2) {
			const repSizes = sweepIncludeBaseline
				? [...sweepSizesParsed.sizes]
				: [sweepSizesParsed.sizes[0]!];
			if (sweepTargetPlayer === 'oop' || sweepTargetPlayer === 'both') {
				sCopy.oop.flop.bet.percents = [...repSizes];
			}
			if (sweepTargetPlayer === 'ip' || sweepTargetPlayer === 'both') {
				sCopy.ip.flop.bet.percents = [...repSizes];
			}
		}

		const cfg: SolveConfig = {
			board: selectedSubset === 'custom' ? (parsedCustomFlops[0] ?? 'As Kd 7h') : 'As Kd 7h',
			oop_range: oopRange.trim(),
			ip_range: ipRange.trim(),
			starting_pot: Number(startingPot),
			effective_stack: Number(effectiveStack),
			allin_threshold: 67,
			raise_cap: 3,
			target_exploitability: Number(targetExploitability),
			max_iterations: Math.max(10, Math.round(Number(maxIterations))),
			sizings: sCopy
		};
		if (rakeEnabled && rakePercent > 0) {
			cfg.rake = { percent: Number(rakePercent), cap: Math.max(0, Number(rakeCap)) };
		}
		if (icmEnabled && tournamentParse.config) {
			cfg.tournament = tournamentParse.config;
		}
		return cfg;
	}

	function applySizingPreset(preset: SizingPreset): void {
		selectedSizingId = preset.id;
		sizings = clonePlain(preset.sizings);
		flopBetOopText = preset.sizings.oop.flop.bet.percents.join(', ');
		flopBetIpText = preset.sizings.ip.flop.bet.percents.join(', ');
	}

	function applyPreflopPreset(preset: PreflopPreset): void {
		oopRange = preset.oopRange;
		ipRange = preset.ipRange;
		startingPot = preset.startingPot;
		effectiveStack = preset.effectiveStack;
	}

	const plannedReportCount = $derived(
		launchMode === 'single' ? 1 : sweepSizesParsed.sizes.length + (sweepIncludeBaseline ? 1 : 0)
	);

	// =========================================================================
	// Data Loading & SSE Live Monitoring
	// =========================================================================
	async function refreshReports(keepSelection = true): Promise<void> {
		if (!appSession.canSolve) return;
		loadingReports = true;
		try {
			const res = await listReports({ limit: 60 });
			reports = res.items;
			if (
				!keepSelection ||
				!selectedReportId ||
				!res.items.some((r) => r.id === selectedReportId)
			) {
				selectedReportId = res.items[0]?.id ?? null;
			}
		} catch (err) {
			if (err instanceof ApiClientError && (err.status === 401 || err.status === 402)) {
				reports = [];
				selectedReportId = null;
			}
		} finally {
			loadingReports = false;
		}
	}

	async function loadSelectedDetail(id: string): Promise<void> {
		detailAbort?.abort();
		const ctrl = new AbortController();
		detailAbort = ctrl;
		try {
			const det = await getReport(id, ctrl.signal);
			if (ctrl.signal.aborted) return;
			selectedDetail = det;
			if (!det.lines.includes(selectedLine)) {
				selectedLine = det.lines[0] ?? '';
			}
			// Sync summary fields into reports list
			reports = reports.map((r) => (r.id === det.id ? { ...r, ...det } : r));
		} catch (err) {
			if (!ctrl.signal.aborted) {
				aggregateError = err instanceof Error ? err.message : 'Unable to load report details.';
			}
		}
	}

	async function loadSelectedAggregate(id: string, line: string): Promise<void> {
		aggAbort?.abort();
		const ctrl = new AbortController();
		aggAbort = ctrl;
		loadingAggregate = true;
		aggregateError = null;
		try {
			const view = await getReportAggregate(id, line, ctrl.signal);
			if (ctrl.signal.aborted) return;
			aggregate = view;
		} catch (err) {
			if (ctrl.signal.aborted) return;
			if (err instanceof ApiClientError && err.code === 'no_completed_flops') {
				aggregate = null;
				aggregateError = null;
			} else {
				aggregate = null;
				aggregateError =
					err instanceof ApiClientError
						? err.message
						: err instanceof Error
							? err.message
							: 'Unable to load aggregate metrics.';
			}
		} finally {
			if (!ctrl.signal.aborted) loadingAggregate = false;
		}
	}

	function stopSse(): void {
		closeSse?.();
		closeSse = null;
		sseReportId = null;
	}

	function handleReportEvent(id: string, ev: ReportEvent): void {
		const patchSummary = (fn: (r: ReportSummary) => ReportSummary) => {
			reports = reports.map((r) => (r.id === id ? fn(r) : r));
			if (selectedDetail && selectedDetail.id === id) {
				selectedDetail = { ...selectedDetail, ...fn(selectedDetail) };
			}
		};

		switch (ev.type) {
			case 'snapshot':
				patchSummary((r) => ({
					...r,
					status: ev.status,
					completed_flops: ev.completed_flops,
					failed_flops: ev.failed_flops,
					total_flops: ev.total_flops,
					elapsed_ms: ev.elapsed_ms,
					live: ev.live
				}));
				break;
			case 'started':
				patchSummary((r) => ({ ...r, status: 'running', started_at: ev.started_at }));
				break;
			case 'flop_started':
				patchSummary((r) => ({
					...r,
					status: 'running',
					completed_flops: ev.completed_flops,
					eta_seconds: ev.eta_seconds,
					live: {
						flop_index: ev.flop_index,
						board: ev.board,
						iteration: 0,
						exploitability_pct_of_pot: null,
						completed_flops: ev.completed_flops,
						failed_flops: r.failed_flops,
						total_flops: ev.total_flops,
						eta_seconds: ev.eta_seconds,
						summary: ev.summary
					}
				}));
				break;
			case 'flop_progress':
				patchSummary((r) => ({
					...r,
					status: 'running',
					completed_flops: ev.completed_flops,
					eta_seconds: ev.eta_seconds,
					live: {
						flop_index: ev.flop_index,
						board: ev.board,
						iteration: ev.iteration,
						exploitability_pct_of_pot: ev.exploitability_pct_of_pot,
						completed_flops: ev.completed_flops,
						failed_flops: r.failed_flops,
						total_flops: ev.total_flops,
						eta_seconds: ev.eta_seconds,
						summary: ev.summary
					}
				}));
				break;
			case 'flop_completed':
				patchSummary((r) => ({
					...r,
					status: 'running',
					completed_flops: ev.completed_flops,
					eta_seconds: ev.eta_seconds,
					live: {
						flop_index: ev.flop_index,
						board: ev.board,
						iteration: ev.iterations,
						exploitability_pct_of_pot: ev.exploitability_pct_of_pot,
						completed_flops: ev.completed_flops,
						failed_flops: r.failed_flops,
						total_flops: ev.total_flops,
						eta_seconds: ev.eta_seconds,
						summary: ev.summary
					}
				}));
				if (selectedReportId === id) {
					void loadSelectedDetail(id);
					void loadSelectedAggregate(id, selectedLine);
				}
				break;
			case 'flop_failed':
				patchSummary((r) => ({
					...r,
					completed_flops: ev.completed_flops,
					failed_flops: ev.failed_flops
				}));
				break;
			case 'paused':
				patchSummary((r) => ({
					...r,
					status: 'paused',
					paused_at: ev.paused_at,
					completed_flops: ev.completed_flops,
					live: null
				}));
				break;
			case 'resumed':
				patchSummary((r) => ({ ...r, status: 'queued', paused_at: null }));
				break;
			case 'completed':
				patchSummary((r) => ({
					...r,
					status: 'completed',
					completed_flops: ev.completed_flops,
					failed_flops: ev.failed_flops,
					elapsed_ms: ev.elapsed_ms,
					finished_at: ev.finished_at,
					eta_seconds: 0,
					live: null
				}));
				stopSse();
				if (selectedReportId === id) {
					void loadSelectedDetail(id);
					void loadSelectedAggregate(id, selectedLine);
				}
				void refreshReports(true);
				break;
			case 'cancelled':
				patchSummary((r) => ({
					...r,
					status: 'cancelled',
					completed_flops: ev.completed_flops,
					finished_at: ev.finished_at,
					live: null
				}));
				stopSse();
				if (selectedReportId === id) {
					void loadSelectedDetail(id);
					if (ev.completed_flops > 0) void loadSelectedAggregate(id, selectedLine);
				}
				break;
			case 'failed':
				patchSummary((r) => ({
					...r,
					status: 'failed',
					error: ev.error,
					finished_at: ev.finished_at,
					live: null
				}));
				stopSse();
				break;
		}
	}

	// Automatically subscribe SSE for active selected report
	$effect(() => {
		const rep = selectedReport;
		if (!rep || !appSession.canSolve) {
			stopSse();
			return;
		}
		const active = rep.status === 'queued' || rep.status === 'running';
		if (active && sseReportId !== rep.id) {
			stopSse();
			sseReportId = rep.id;
			closeSse = subscribeReportEvents(rep.events_url, {
				onEvent: (ev) => handleReportEvent(rep.id, ev)
			});
		} else if (!active && sseReportId === rep.id) {
			stopSse();
		}
	});

	// Load detail + aggregate when selection changes
	$effect(() => {
		const id = selectedReportId;
		if (!id || !appSession.canSolve) {
			selectedDetail = null;
			aggregate = null;
			return;
		}
		void loadSelectedDetail(id);
	});

	$effect(() => {
		const id = selectedReportId;
		const line = selectedLine;
		const rep = selectedReport;
		if (!id || !appSession.canSolve) return;
		if (rep && rep.completed_flops > 0) {
			void loadSelectedAggregate(id, line);
		} else {
			aggregate = null;
		}
	});

	// Debounced preflight while on New Report tab
	const preflightKey = $derived(
		activeTab === 'create' && appSession.canSolve && !builderValidationError
			? JSON.stringify({
					cfg: buildBaseConfig(),
					subset: selectedSubset,
					custom: selectedSubset === 'custom' ? parsedCustomFlops : null,
					storage: storageMode,
					save: saveSolutions
				})
			: null
	);

	$effect(() => {
		const key = preflightKey;
		if (preflightTimer) {
			clearTimeout(preflightTimer);
			preflightTimer = null;
		}
		if (!key) {
			preflight = null;
			preflightError = null;
			preflightLoading = false;
			return;
		}
		preflightLoading = true;
		preflightTimer = setTimeout(() => {
			void runPreflight();
		}, 240);
	});

	async function runPreflight(): Promise<void> {
		preflightAbort?.abort();
		const ctrl = new AbortController();
		preflightAbort = ctrl;
		preflightLoading = true;
		preflightError = null;
		try {
			const res = await postReportPreflight(
				{
					config: buildBaseConfig(),
					subset: selectedSubset,
					custom_flops: selectedSubset === 'custom' ? parsedCustomFlops : undefined,
					storage: storageMode,
					save_solutions: saveSolutions
				},
				ctrl.signal
			);
			if (!ctrl.signal.aborted) {
				preflight = res;
			}
		} catch (err) {
			if (ctrl.signal.aborted) return;
			preflight = null;
			preflightError =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Preflight failed.';
		} finally {
			if (!ctrl.signal.aborted) preflightLoading = false;
		}
	}

	async function handleLaunchReport(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (builderValidationError || submitting) return;
		submitError = null;
		submitting = true;
		try {
			if (launchMode === 'single') {
				const created = await postReport({
					config: buildBaseConfig(),
					subset: selectedSubset,
					custom_flops: selectedSubset === 'custom' ? parsedCustomFlops : undefined,
					storage: storageMode,
					save_solutions: saveSolutions,
					title: reportTitle.trim() || undefined,
					notes: reportNotes.trim() || undefined
				});
				reports = [created, ...reports.filter((r) => r.id !== created.id)];
				selectedReportId = created.id;
				selectedLine = '';
				activeTab = 'explore';
				reportActionMsg = `Queued "${created.title}" (${created.total_flops} flops).`;
			} else {
				const sweepId = `sw${Date.now().toString(36)}`;
				const plans = buildSweepReportPlans({
					baseConfig: buildBaseConfig(),
					baseTitle: reportTitle.trim() || 'Best-Size Sweep',
					baseNotes: reportNotes.trim(),
					sweepId,
					sizes: sweepSizesParsed.sizes,
					targetPlayer: sweepTargetPlayer,
					includeBaseline: sweepIncludeBaseline
				});
				const createdList: ReportSummary[] = [];
				for (const plan of plans) {
					const created = await postReport({
						config: plan.config,
						subset: selectedSubset,
						custom_flops: selectedSubset === 'custom' ? parsedCustomFlops : undefined,
						storage: storageMode,
						save_solutions: saveSolutions,
						title: plan.title,
						notes: plan.notes
					});
					createdList.push(created);
				}
				reports = [...createdList.reverse(), ...reports];
				selectedReportId = createdList[0]?.id ?? null;
				sweepInitialId = sweepId;
				selectedLine = '';
				activeTab = 'explore';
				reportActionMsg = `Queued Best-Size Sweep (${createdList.length} reports). Open the Best-Size Sweep tab once flops complete.`;
			}
		} catch (err) {
			submitError =
				err instanceof ApiClientError
					? err.message
					: err instanceof Error
						? err.message
						: 'Unable to start report.';
		} finally {
			submitting = false;
		}
	}

	async function handlePause(): Promise<void> {
		if (!selectedReport || reportActionBusy) return;
		reportActionBusy = true;
		reportActionMsg = null;
		try {
			const updated = await pauseReport(selectedReport.id);
			reports = reports.map((r) => (r.id === updated.id ? updated : r));
			if (selectedDetail?.id === updated.id) selectedDetail = { ...selectedDetail, ...updated };
			reportActionMsg = 'Report paused; completed flops are preserved.';
		} catch (err) {
			reportActionMsg = err instanceof Error ? err.message : 'Unable to pause report.';
		} finally {
			reportActionBusy = false;
		}
	}

	async function handleResume(): Promise<void> {
		if (!selectedReport || reportActionBusy) return;
		reportActionBusy = true;
		reportActionMsg = null;
		try {
			const updated = await resumeReport(selectedReport.id);
			reports = reports.map((r) => (r.id === updated.id ? updated : r));
			if (selectedDetail?.id === updated.id) selectedDetail = { ...selectedDetail, ...updated };
			reportActionMsg = 'Report resumed from the next pending flop.';
		} catch (err) {
			reportActionMsg = err instanceof Error ? err.message : 'Unable to resume report.';
		} finally {
			reportActionBusy = false;
		}
	}

	async function handleCancel(): Promise<void> {
		if (!selectedReport || reportActionBusy) return;
		reportActionBusy = true;
		reportActionMsg = null;
		try {
			const updated = await cancelReport(selectedReport.id);
			reports = reports.map((r) => (r.id === updated.id ? updated : r));
			if (selectedDetail?.id === updated.id) selectedDetail = { ...selectedDetail, ...updated };
			reportActionMsg = 'Report cancelled; completed flops remain readable.';
		} catch (err) {
			reportActionMsg = err instanceof Error ? err.message : 'Unable to cancel report.';
		} finally {
			reportActionBusy = false;
		}
	}

	async function handleSaveTitle(): Promise<void> {
		if (!selectedReport || !titleDraft.trim() || reportActionBusy) return;
		reportActionBusy = true;
		try {
			const updated = await patchReport(selectedReport.id, { title: titleDraft.trim() });
			reports = reports.map((r) => (r.id === updated.id ? updated : r));
			if (selectedDetail?.id === updated.id) selectedDetail = { ...selectedDetail, ...updated };
			editingTitle = false;
		} catch (err) {
			reportActionMsg = err instanceof Error ? err.message : 'Unable to rename report.';
		} finally {
			reportActionBusy = false;
		}
	}

	async function handleDeleteReport(): Promise<void> {
		if (!selectedReport || reportActionBusy) return;
		const doomedId = selectedReport.id;
		reportActionBusy = true;
		try {
			stopSse();
			await deleteReport(doomedId);
			reports = reports.filter((r) => r.id !== doomedId);
			selectedReportId = reports[0]?.id ?? null;
			selectedDetail = null;
			aggregate = null;
			reportActionMsg = 'Report deleted.';
		} catch (err) {
			reportActionMsg = err instanceof Error ? err.message : 'Unable to delete report.';
		} finally {
			reportActionBusy = false;
		}
	}

	function openFlopInSetup(row: AggregateFlopRow): void {
		if (!selectedDetail) return;
		const cfg = clonePlain(selectedDetail.config);
		cfg.board = row.board;
		appSession.stageSetupDraft({
			config: cfg,
			storage: selectedDetail.storage,
			sourceTitle: `${selectedDetail.title} · ${row.board}`
		});
		void goto(resolve('/setup'));
	}

	function workbenchDrillUrl(solutionId: string, nodeId: number): string {
		return `${resolve('/')}?sol=${encodeURIComponent(solutionId)}&node=${nodeId}`;
	}

	function toggleFlopSort(key: FlopSortKey): void {
		if (flopSortKey === key) {
			flopSortDir = flopSortDir === 'desc' ? 'asc' : 'desc';
		} else {
			flopSortKey = key;
			flopSortDir = key === 'board' ? 'asc' : 'desc';
		}
	}

	function toggleGroupSort(key: GroupSortKey): void {
		if (groupSortKey === key) {
			groupSortDir = groupSortDir === 'desc' ? 'asc' : 'desc';
		} else {
			groupSortKey = key;
			groupSortDir = 'desc';
		}
	}

	function toggleHandSort(key: HandClassSortKey): void {
		if (handSortKey === key) {
			handSortDir = handSortDir === 'desc' ? 'asc' : 'desc';
		} else {
			handSortKey = key;
			handSortDir = key === 'cell' ? 'asc' : 'desc';
		}
	}

	// Derived table rows
	const availableHighCards = $derived.by(() => {
		if (!aggregate) return [];
		return aggregate.by_high_card.map((g) => g.key);
	});

	const visibleFlops = $derived.by(() => {
		if (!aggregate) return [];
		const filtered = filterFlopRows(aggregate.flops, {
			search: flopSearch,
			highCard: highCardFilter,
			suitTexture: suitFilter,
			pairing: pairingFilter,
			connectedness: connFilter
		});
		return sortFlopRows(filtered, flopSortKey, flopSortDir);
	});

	const sortedHighCards = $derived(
		aggregate ? sortGroupRows(aggregate.by_high_card, groupSortKey, groupSortDir) : []
	);
	const sortedSuits = $derived(
		aggregate ? sortGroupRows(aggregate.by_suit_texture, groupSortKey, groupSortDir) : []
	);
	const sortedPairing = $derived(
		aggregate ? sortGroupRows(aggregate.by_pairing, groupSortKey, groupSortDir) : []
	);
	const sortedConnectedness = $derived(
		aggregate ? sortGroupRows(aggregate.by_connectedness, groupSortKey, groupSortDir) : []
	);
	const visibleHandClasses = $derived.by(() => {
		if (!aggregate) return [];
		const filtered = filterHandClassRows(aggregate.by_hand_class, handCategoryFilter, handSearch);
		return sortHandClassRows(filtered, handSortKey, handSortDir);
	});

	const unitSuffix = $derived(aggregate ? formatUnitSuffix(aggregate.payoff_unit) : 'bb');

	const progressPct = $derived.by(() => {
		if (!selectedReport || selectedReport.total_flops <= 0) return 0;
		return Math.min(100, (100 * selectedReport.completed_flops) / selectedReport.total_flops);
	});

	onMount(async () => {
		await appSession.ensureLoaded();
		try {
			const subRes = await getReportSubsets();
			subsets = subRes.subsets;
		} catch {
			subsets = [];
		} finally {
			loadingSubsets = false;
		}

		if (appSession.config?.presets?.sizings?.length) {
			const std =
				appSession.config.presets.sizings.find((p) => p.id === 'standard') ??
				appSession.config.presets.sizings[0]!;
			applySizingPreset(std);
		}

		if (appSession.canSolve) {
			await refreshReports(false);
		}
	});

	onDestroy(() => {
		stopSse();
		detailAbort?.abort();
		aggAbort?.abort();
		preflightAbort?.abort();
		if (preflightTimer) clearTimeout(preflightTimer);
	});
</script>

<svelte:head>
	<title>Aggregate Flop Reports · FeltPrep</title>
</svelte:head>

<div class="fp-section-stack gap-4">
	<section class="fp-panel fp-rep-hero" aria-label="Aggregate Flop Reports header">
		<div class="fp-rep-hero-top">
			<div>
				<h1 class="fp-h1 mb-0">Aggregate Flop Reports</h1>
				<p class="fp-help">
					Solve one postflop setup across canonical weighted flop subsets (25 / 47 / 95 / 184 /
					1,755 flops), group strategies by texture or hand class, compare two reports side by side,
					or run a Best-Size Sweep.
				</p>
			</div>

			{#if appSession.canSolve}
				<div class="fp-pill-row" role="tablist" aria-label="Reports studio mode">
					<button
						type="button"
						role="tab"
						class="fp-tab-pill {activeTab === 'explore' ? 'fp-tab-pill-active' : ''}"
						aria-selected={activeTab === 'explore'}
						onclick={() => (activeTab = 'explore')}
					>
						Explore ({reports.length})
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill {activeTab === 'create' ? 'fp-tab-pill-active' : ''}"
						aria-selected={activeTab === 'create'}
						onclick={() => (activeTab = 'create')}
					>
						+ New Report
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill {activeTab === 'compare' ? 'fp-tab-pill-active' : ''}"
						aria-selected={activeTab === 'compare'}
						onclick={() => (activeTab = 'compare')}
					>
						Compare Two Reports
					</button>
					<button
						type="button"
						role="tab"
						class="fp-tab-pill {activeTab === 'sweep' ? 'fp-tab-pill-active' : ''}"
						aria-selected={activeTab === 'sweep'}
						onclick={() => (activeTab = 'sweep')}
					>
						Best-Size Sweep
					</button>
				</div>
			{/if}
		</div>
	</section>

	{#if appSession.loaded && !appSession.canSolve}
		<section class="fp-panel fp-section-stack gap-4" aria-label="Hosted reports access">
			<div class="fp-alert fp-alert-warn fp-rep-gate-banner" role="status">
				<div>
					{#if appSession.auth?.authenticated}
						<strong>FeltPrep Hosted Pro subscription required.</strong>
						Running multi-flop aggregate reports and saving private report libraries on feltprep.com requires
						an active Pro subscription (or self-hosting free under MIT).
					{:else}
						<strong>Sign in with Google to run Aggregate Flop Reports.</strong>
						Multi-flop server solving runs natively on FeltPrep's Rust engine for signed-in Pro subscribers
						and owners. Zero unauthenticated solves run on feltprep.com.
					{/if}
				</div>
				<div class="fp-pill-row">
					{#if !appSession.auth?.authenticated}
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() => appSession.openSignIn('Sign in to run Aggregate Flop Reports')}
						>
							Sign in with Google
						</button>
					{/if}
					<a class="fp-btn fp-btn-secondary fp-btn-sm" href={pricingHref}>
						View Plans &amp; Self-Hosting
					</a>
				</div>
			</div>

			<div>
				<h2 class="fp-h2">Canonical Weighted Flop Subsets (MIT)</h2>
				<p class="fp-help">
					Every subset is a deterministic quadrature subset whose weights sum to 22,100 raw flops,
					verified against all 1,755 suit-isomorphic flops.
				</p>
			</div>

			{#if loadingSubsets}
				<p class="fp-help">Loading canonical subsets…</p>
			{:else}
				<div class="fp-rep-subset-grid" data-testid="public-subset-catalog">
					{#each subsets as sub (sub.id)}
						<article class="fp-subpanel fp-section-stack gap-2">
							<div class="fp-rep-bar-title">
								<strong>{sub.label}</strong>
								<span class="fp-badge-measured num">
									±{sub.measured_holdout_ev_err_pct_pot.toFixed(2)}% pot EV [measured]
								</span>
							</div>
							<p class="fp-help">{sub.description}</p>
							<div class="fp-pill-row">
								<span class="fp-badge-subtle num">
									Eq err ≤ {sub.measured_max_holdout_equity_err_pp.toFixed(3)} pp
								</span>
								<span class="fp-badge-subtle num">
									Rainbow {sub.suit_distribution_pct[2].toFixed(1)}% · Two-Tone {sub.suit_distribution_pct[1].toFixed(
										1
									)}% · Mono {sub.suit_distribution_pct[0].toFixed(1)}%
								</span>
							</div>
						</article>
					{/each}
				</div>
			{/if}
		</section>
	{:else if appSession.canSolve}
		{#if reportActionMsg}
			<div class="fp-alert fp-alert-ok fp-rep-bar-title" role="status">
				<span>{reportActionMsg}</span>
				<button
					type="button"
					class="fp-btn fp-btn-ghost fp-btn-sm"
					onclick={() => (reportActionMsg = null)}
				>
					Dismiss
				</button>
			</div>
		{/if}

		<!-- =================================================================== -->
		<!-- EXPLORE TAB                                                         -->
		<!-- =================================================================== -->
		{#if activeTab === 'explore'}
			<div class="fp-rep-layout">
				<aside class="fp-panel fp-section-stack gap-3" aria-label="Saved aggregate reports">
					<div class="fp-rep-bar-title">
						<h2 class="fp-h2 mb-0">Saved Reports</h2>
						<button
							type="button"
							class="fp-btn fp-btn-primary fp-btn-sm"
							onclick={() => (activeTab = 'create')}
						>
							+ New
						</button>
					</div>

					<div class="fp-field">
						<label class="fp-label" for="rep-status-filter">Filter by Status</label>
						<select id="rep-status-filter" class="fp-select" bind:value={statusFilter}>
							<option value="">All Reports ({reports.length})</option>
							<option value="running">Running</option>
							<option value="queued">Queued</option>
							<option value="paused">Paused</option>
							<option value="completed">Completed</option>
							<option value="cancelled">Cancelled</option>
							<option value="failed">Failed</option>
						</select>
					</div>

					{#if loadingReports && reports.length === 0}
						<p class="fp-help">Loading reports…</p>
					{:else if filteredReports.length === 0}
						<div class="fp-subpanel fp-section-stack gap-2">
							<p class="fp-help">
								{reports.length === 0
									? 'No aggregate reports yet. Create your first 25- or 47-flop report to study strategy trends across textures and hand classes.'
									: 'No reports match this status filter.'}
							</p>
							{#if reports.length === 0}
								<button
									type="button"
									class="fp-btn fp-btn-primary fp-btn-sm"
									onclick={() => (activeTab = 'create')}
								>
									Create First Report
								</button>
							{/if}
						</div>
					{:else}
						<div class="fp-rep-list" role="group" aria-label="Report history">
							{#each filteredReports as rep (rep.id)}
								{@const meta = reportStatusMeta(rep.status)}
								{@const pct =
									rep.total_flops > 0
										? Math.min(100, (100 * rep.completed_flops) / rep.total_flops)
										: 0}
								<button
									type="button"
									class="fp-rep-list-item {selectedReportId === rep.id
										? 'fp-rep-list-item-active'
										: ''}"
									data-testid="report-list-item"
									aria-current={selectedReportId === rep.id ? 'true' : undefined}
									onclick={() => {
										selectedReportId = rep.id;
										editingTitle = false;
									}}
								>
									<div class="fp-rep-list-top">
										<strong class="fp-rep-list-title">{rep.title}</strong>
										<span class="fp-badge-subtle {meta.badgeClass}">{meta.label}</span>
									</div>
									<div class="fp-rep-list-meta num">
										<span>{rep.completed_flops}/{rep.total_flops} flops ({rep.subset_id})</span>
										<span>{formatDateShort(rep.created_at)}</span>
									</div>
									<svg
										class="fp-rep-mini-progress"
										viewBox="0 0 100 4"
										preserveAspectRatio="none"
										aria-hidden="true"
									>
										<rect x="0" y="0" width="100" height="4" fill="#10141b" />
										<rect x="0" y="0" width={pct} height="4" fill="#10b981" />
									</svg>
								</button>
							{/each}
						</div>
					{/if}
				</aside>

				<div class="fp-section-stack gap-4">
					{#if !selectedReport}
						<section class="fp-panel fp-section-stack gap-3">
							<h2 class="fp-h2 mb-0">Select or Create an Aggregate Flop Report</h2>
							<p class="fp-help">
								Aggregate reports solve one spot setup across canonical weighted flop subsets
								sequentially inside the server's memory budget, persisting each completed flop
								immediately so reports survive restarts and can be paused/resumed anytime.
							</p>
							<div>
								<button
									type="button"
									class="fp-btn fp-btn-primary"
									onclick={() => (activeTab = 'create')}
								>
									Configure New Aggregate Report
								</button>
							</div>
						</section>
					{:else}
						{@const stMeta = reportStatusMeta(selectedReport.status)}
						<!-- Report Header & Live Batch Progress -->
						<section class="fp-panel fp-section-stack gap-3" aria-label="Selected report overview">
							<div class="fp-rep-header-row">
								<div class="fp-section-stack gap-1">
									{#if editingTitle}
										<div class="fp-pill-row">
											<label class="sr-only" for="rep-rename-input">Report title</label>
											<input
												id="rep-rename-input"
												type="text"
												class="fp-input"
												bind:value={titleDraft}
											/>
											<button
												type="button"
												class="fp-btn fp-btn-primary fp-btn-sm"
												disabled={reportActionBusy}
												onclick={handleSaveTitle}
											>
												Save
											</button>
											<button
												type="button"
												class="fp-btn fp-btn-ghost fp-btn-sm"
												onclick={() => (editingTitle = false)}
											>
												Cancel
											</button>
										</div>
									{:else}
										<div class="fp-pill-row">
											<h2 class="fp-h2 mb-0" data-testid="selected-report-title">
												{selectedReport.title}
											</h2>
											<span
												class="fp-badge-subtle {stMeta.badgeClass}"
												data-testid="selected-report-status"
											>
												{stMeta.label}
											</span>
											<span class="fp-badge-subtle num">
												Subset: {selectedReport.subset_id} ({selectedReport.total_flops} flops)
											</span>
											<span class="fp-badge-subtle num">{selectedReport.storage}</span>
											{#if selectedReport.save_solutions}
												<span class="fp-badge-subtle">.fpsol drill-down saved</span>
											{/if}
										</div>
									{/if}
								</div>

								<div class="fp-pill-row">
									{#if selectedReport.status === 'running' || selectedReport.status === 'queued'}
										<button
											type="button"
											class="fp-btn fp-btn-secondary fp-btn-sm"
											disabled={reportActionBusy}
											onclick={handlePause}
										>
											Pause
										</button>
										<button
											type="button"
											class="fp-btn fp-btn-danger fp-btn-sm"
											disabled={reportActionBusy}
											onclick={handleCancel}
										>
											Cancel
										</button>
									{:else if selectedReport.status === 'paused' || selectedReport.status === 'failed'}
										<button
											type="button"
											class="fp-btn fp-btn-primary fp-btn-sm"
											disabled={reportActionBusy}
											onclick={handleResume}
										>
											Resume
										</button>
										<button
											type="button"
											class="fp-btn fp-btn-danger fp-btn-sm"
											disabled={reportActionBusy}
											onclick={handleCancel}
										>
											Cancel
										</button>
									{/if}

									{#if selectedReport.completed_flops > 0 && reports.filter((r) => r.completed_flops > 0).length >= 2}
										<button
											type="button"
											class="fp-btn fp-btn-secondary fp-btn-sm"
											onclick={() => {
												compareInitialA = selectedReport.id;
												compareInitialB =
													reports.find((r) => r.id !== selectedReport.id && r.completed_flops > 0)
														?.id ?? '';
												activeTab = 'compare';
											}}
										>
											Compare…
										</button>
									{/if}

									<button
										type="button"
										class="fp-btn fp-btn-ghost fp-btn-sm"
										onclick={() => {
											titleDraft = selectedReport.title;
											editingTitle = true;
										}}
									>
										Rename
									</button>
									<button
										type="button"
										class="fp-btn fp-btn-ghost fp-btn-sm"
										disabled={reportActionBusy}
										onclick={handleDeleteReport}
									>
										Delete
									</button>
								</div>
							</div>

							<!-- Live Progress Readout -->
							{#if selectedReport.status === 'queued' || selectedReport.status === 'running' || selectedReport.status === 'paused'}
								<div class="fp-subpanel fp-section-stack gap-2" data-testid="report-live-progress">
									<div class="fp-rep-bar-title">
										<strong class="fp-mono num">
											{selectedReport.live?.summary ??
												`flop ${selectedReport.completed_flops}/${selectedReport.total_flops} · ${stMeta.label} · ETA ${formatDurationSeconds(selectedReport.eta_seconds)}`}
										</strong>
										<span class="fp-help num">
											{selectedReport.completed_flops}/{selectedReport.total_flops} done ({progressPct.toFixed(
												0
											)}%)
										</span>
									</div>
									<svg
										class="fp-rep-bar-svg"
										viewBox="0 0 100 8"
										preserveAspectRatio="none"
										role="img"
										aria-label={`Report progress: ${selectedReport.completed_flops} of ${selectedReport.total_flops} flops completed`}
									>
										<rect x="0" y="0" width="100" height="8" fill="#10141b" />
										<rect x="0" y="0" width={progressPct} height="8" fill="#10b981" />
									</svg>
								</div>
							{/if}

							{#if selectedReport.error}
								<div class="fp-alert fp-alert-err" role="alert">{selectedReport.error}</div>
							{/if}

							<!-- Shared Line Node Picker -->
							{#if selectedDetail && selectedDetail.lines.length > 0}
								<div class="fp-rep-line-bar">
									<label class="fp-label mb-0" for="rep-line-select">Shared Flop Line:</label>
									<select
										id="rep-line-select"
										class="fp-select fp-rep-line-select"
										bind:value={selectedLine}
									>
										{#each selectedDetail.lines as line (line || '__root__')}
											<option value={line}>{formatReportLineLabel(line)}</option>
										{/each}
									</select>
									{#if aggregate}
										<span class="fp-badge-subtle">
											Acting: <strong>{playerLabel(aggregate.player)}</strong>
										</span>
										<span class="fp-badge-subtle num">
											Pot: {aggregate.pot.toFixed(1)}
											{unitSuffix}
										</span>
										<span class="fp-badge-measured num">
											Avg {selectedReport.metric === 'nashconv' ? 'NashConv' : 'Exploitability'}:
											{aggregate.avg_exploitability_pct_of_pot.toFixed(2)}% pot [measured]
										</span>
									{/if}
								</div>
							{/if}
						</section>

						{#if aggregateError}
							<div class="fp-alert fp-alert-err" role="alert">{aggregateError}</div>
						{:else if loadingAggregate && !aggregate}
							<div class="fp-panel"><p class="fp-help">Computing weighted aggregate view…</p></div>
						{:else if !aggregate}
							<div class="fp-panel">
								<p class="fp-help">
									Waiting for the first flop to complete. Results stream in live as each flop
									finishes.
								</p>
							</div>
						{:else}
							<!-- Weighted Aggregate Summary -->
							<section
								class="fp-panel fp-section-stack gap-3"
								aria-label="Weighted aggregate summary"
							>
								<div class="fp-rep-kpi-grid">
									<div class="fp-rep-kpi-card">
										<span class="fp-help">Subset Coverage</span>
										<strong class="num fp-rep-kpi-val" data-testid="agg-coverage">
											{aggregate.completed_flops}/{selectedReport.total_flops}
										</strong>
										<span class="fp-help num">
											{aggregate.coverage_pct.toFixed(1)}% canonical weight
										</span>
									</div>
									<div class="fp-rep-kpi-card">
										<span class="fp-help">OOP Weighted EV / Eq / EQR</span>
										<strong class="num fp-rep-kpi-val">
											{formatEvShort(aggregate.oop_ev)}
											{unitSuffix}
										</strong>
										<span class="fp-help num">
											Eq {formatPct(aggregate.oop_equity)} · EQR {formatEqr(aggregate.oop_eqr)}
										</span>
									</div>
									<div class="fp-rep-kpi-card">
										<span class="fp-help">IP Weighted EV / Eq / EQR</span>
										<strong class="num fp-rep-kpi-val">
											{formatEvShort(aggregate.ip_ev)}
											{unitSuffix}
										</strong>
										<span class="fp-help num">
											Eq {formatPct(aggregate.ip_equity)} · EQR {formatEqr(aggregate.ip_eqr)}
										</span>
									</div>
									<div class="fp-rep-kpi-card">
										<span class="fp-help">
											{selectedReport.metric === 'nashconv'
												? 'Weighted NashConv'
												: 'Weighted Exploitability'}
										</span>
										<strong class="num fp-rep-kpi-val">
											{aggregate.avg_exploitability_pct_of_pot.toFixed(2)}% pot
										</strong>
										<span class="fp-help">Measured via independent BR</span>
									</div>
								</div>

								<ReportStrategyBar
									actions={aggregate.actions}
									showLegend
									label={`Weighted aggregate strategy at ${formatReportLineLabel(aggregate.line)}`}
								/>
							</section>

							<!-- Grouping Sub-Tabs -->
							<div class="fp-pill-row" role="tablist" aria-label="Aggregate report grouping">
								<button
									type="button"
									role="tab"
									class="fp-tab-pill {groupTab === 'flop' ? 'fp-tab-pill-active' : ''}"
									aria-selected={groupTab === 'flop'}
									onclick={() => (groupTab = 'flop')}
								>
									Flop ({aggregate.flops.length})
								</button>
								<button
									type="button"
									role="tab"
									class="fp-tab-pill {groupTab === 'high_card' ? 'fp-tab-pill-active' : ''}"
									aria-selected={groupTab === 'high_card'}
									onclick={() => (groupTab = 'high_card')}
								>
									High Card ({aggregate.by_high_card.length})
								</button>
								<button
									type="button"
									role="tab"
									class="fp-tab-pill {groupTab === 'texture' ? 'fp-tab-pill-active' : ''}"
									aria-selected={groupTab === 'texture'}
									onclick={() => (groupTab = 'texture')}
								>
									Texture
								</button>
								<button
									type="button"
									role="tab"
									class="fp-tab-pill {groupTab === 'hand_class' ? 'fp-tab-pill-active' : ''}"
									aria-selected={groupTab === 'hand_class'}
									onclick={() => (groupTab = 'hand_class')}
								>
									Hand Class (169)
								</button>
							</div>

							<!-- GROUP 1: BY FLOP -->
							{#if groupTab === 'flop'}
								<section
									class="fp-panel fp-section-stack gap-3"
									aria-label="Per-flop strategy breakdown"
								>
									<div class="fp-rep-filter-bar">
										<div class="fp-field">
											<label class="fp-label" for="rep-flop-search">Search Flop</label>
											<input
												id="rep-flop-search"
												type="text"
												class="fp-input"
												placeholder="e.g. As, Kd, 77"
												bind:value={flopSearch}
											/>
										</div>
										<div class="fp-field">
											<label class="fp-label" for="rep-hc-filter">High Card</label>
											<select id="rep-hc-filter" class="fp-select" bind:value={highCardFilter}>
												<option value="all">All</option>
												{#each availableHighCards as hc (hc)}
													<option value={hc}>{hc}-high</option>
												{/each}
											</select>
										</div>
										<div class="fp-field">
											<label class="fp-label" for="rep-suit-filter">Suits</label>
											<select id="rep-suit-filter" class="fp-select" bind:value={suitFilter}>
												<option value="all">All</option>
												<option value="monotone">Monotone</option>
												<option value="two_tone">Two-Tone</option>
												<option value="rainbow">Rainbow</option>
											</select>
										</div>
										<div class="fp-field">
											<label class="fp-label" for="rep-pair-filter">Pairing</label>
											<select id="rep-pair-filter" class="fp-select" bind:value={pairingFilter}>
												<option value="all">All</option>
												<option value="unpaired">Unpaired</option>
												<option value="paired">Paired</option>
												<option value="trips">Trips</option>
											</select>
										</div>
										<div class="fp-field">
											<label class="fp-label" for="rep-conn-filter">Connectedness</label>
											<select id="rep-conn-filter" class="fp-select" bind:value={connFilter}>
												<option value="all">All</option>
												<option value="connected">Connected</option>
												<option value="disconnected">Disconnected</option>
											</select>
										</div>
									</div>

									<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
									<div
										class="fp-table-scroll"
										role="region"
										tabindex="0"
										aria-label="Flop-by-flop aggregate report table"
									>
										<table class="fp-table" aria-label="Flop-by-flop aggregate report">
											<thead>
												<tr>
													<th>
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('board')}
														>
															Flop
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('weight')}
														>
															Weight
														</button>
													</th>
													<th>Strategy</th>
													{#each aggregate.actions as act, aIdx (act.code + aIdx)}
														<th class="num">
															<button
																type="button"
																class="fp-th-sort"
																onclick={() => toggleFlopSort(`action:${aIdx}`)}
															>
																{act.code}
															</button>
														</th>
													{/each}
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('oop_ev')}
														>
															OOP EV
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('ip_ev')}
														>
															IP EV
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('oop_eq')}
														>
															OOP Eq
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleFlopSort('oop_eqr')}
														>
															OOP EQR
														</button>
													</th>
													<th>Workbench</th>
												</tr>
											</thead>
											<tbody>
												{#each visibleFlops as row (row.board)}
													<tr data-testid="report-flop-row">
														<td>
															<span class="fp-rep-board-chips">
																{#each splitBoardCards(row.board) as card (card)}
																	<span class="fp-card-chip {suitCssClass(cardSuit(card))}">
																		{cardRank(card)}{suitSymbol(cardSuit(card))}
																	</span>
																{/each}
															</span>
														</td>
														<td class="num">{formatPct(row.normalized_weight, 2)}</td>
														<td class="fp-rep-bar-cell">
															<ReportStrategyBar
																actions={row.actions}
																compact
																label={`Strategy on ${row.board}`}
															/>
														</td>
														{#each aggregate.actions as act, aIdx (act.code + aIdx)}
															<td class="num">{formatPct(row.actions[aIdx]?.frequency ?? 0)}</td>
														{/each}
														<td class="num">{formatEvShort(row.oop_ev)}</td>
														<td class="num">{formatEvShort(row.ip_ev)}</td>
														<td class="num">{formatPct(row.oop_equity)}</td>
														<td class="num">{formatEqr(row.oop_eqr)}</td>
														<td>
															{#if row.solution_id}
																<!-- eslint-disable svelte/no-navigation-without-resolve -->
																<a
																	class="fp-btn fp-btn-secondary fp-btn-sm"
																	data-testid="flop-workbench-drill"
																	href={workbenchDrillUrl(row.solution_id, row.node_id)}
																>
																	Study ↗
																</a>
																<!-- eslint-enable svelte/no-navigation-without-resolve -->
															{:else}
																<button
																	type="button"
																	class="fp-btn fp-btn-ghost fp-btn-sm"
																	onclick={() => openFlopInSetup(row)}
																>
																	Solve in Setup ↗
																</button>
															{/if}
														</td>
													</tr>
												{/each}
											</tbody>
										</table>
									</div>
								</section>
							{:else if groupTab === 'high_card'}
								<!-- GROUP 2: BY HIGH CARD -->
								<section class="fp-panel fp-section-stack gap-3" aria-label="High card grouping">
									<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
									<div
										class="fp-table-scroll"
										role="region"
										tabindex="0"
										aria-label="Aggregate strategy by high card table"
									>
										<table class="fp-table" aria-label="Aggregate strategy by high card">
											<thead>
												<tr>
													<th>High Card</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('flops')}
														>
															Flops
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('weight')}
														>
															Share
														</button>
													</th>
													<th>Strategy</th>
													{#each aggregate.actions as act, aIdx (act.code + aIdx)}
														<th class="num">
															<button
																type="button"
																class="fp-th-sort"
																onclick={() => toggleGroupSort(`action:${aIdx}`)}
															>
																{act.code}
															</button>
														</th>
													{/each}
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('oop_ev')}
														>
															OOP EV
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('ip_ev')}
														>
															IP EV
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('oop_eq')}
														>
															OOP Eq
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleGroupSort('oop_eqr')}
														>
															OOP EQR
														</button>
													</th>
												</tr>
											</thead>
											<tbody>
												{#each sortedHighCards as grp (grp.key)}
													<tr>
														<td><strong>{grp.label}</strong></td>
														<td class="num">{grp.flop_count}</td>
														<td class="num">{formatPct(grp.weight_share)}</td>
														<td class="fp-rep-bar-cell">
															<ReportStrategyBar
																actions={grp.actions}
																compact
																label={`Strategy for ${grp.label}`}
															/>
														</td>
														{#each aggregate.actions as act, aIdx (act.code + aIdx)}
															<td class="num">{formatPct(grp.actions[aIdx]?.frequency ?? 0)}</td>
														{/each}
														<td class="num">{formatEvShort(grp.oop_ev)}</td>
														<td class="num">{formatEvShort(grp.ip_ev)}</td>
														<td class="num">{formatPct(grp.oop_equity)}</td>
														<td class="num">{formatEqr(grp.oop_eqr)}</td>
													</tr>
												{/each}
											</tbody>
										</table>
									</div>
								</section>
							{:else if groupTab === 'texture'}
								<!-- GROUP 3: BY TEXTURE -->
								<div class="fp-section-stack gap-4" data-testid="report-texture-view">
									{#each [{ title: 'Suit Texture (Monotone / Two-Tone / Rainbow)', rows: sortedSuits }, { title: 'Board Pairing (Unpaired / Paired / Trips)', rows: sortedPairing }, { title: 'Connectedness (Connected / Disconnected)', rows: sortedConnectedness }] as section (section.title)}
										<section class="fp-panel fp-section-stack gap-2" aria-label={section.title}>
											<h3 class="fp-h3 mb-0">{section.title}</h3>
											<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
											<div
												class="fp-table-scroll"
												role="region"
												tabindex="0"
												aria-label={`${section.title} table`}
											>
												<table class="fp-table" aria-label={section.title}>
													<thead>
														<tr>
															<th>Texture</th>
															<th class="num">Flops</th>
															<th class="num">Share</th>
															<th>Strategy</th>
															{#each aggregate.actions as act, aIdx (act.code + aIdx)}
																<th class="num">{act.code}</th>
															{/each}
															<th class="num">OOP EV</th>
															<th class="num">IP EV</th>
															<th class="num">OOP Eq</th>
															<th class="num">OOP EQR</th>
														</tr>
													</thead>
													<tbody>
														{#each section.rows as grp (grp.key)}
															<tr>
																<td><strong>{grp.label}</strong></td>
																<td class="num">{grp.flop_count}</td>
																<td class="num">{formatPct(grp.weight_share)}</td>
																<td class="fp-rep-bar-cell">
																	<ReportStrategyBar
																		actions={grp.actions}
																		compact
																		label={`${grp.label} strategy`}
																	/>
																</td>
																{#each aggregate.actions as act, aIdx (act.code + aIdx)}
																	<td class="num">
																		{formatPct(grp.actions[aIdx]?.frequency ?? 0)}
																	</td>
																{/each}
																<td class="num">{formatEvShort(grp.oop_ev)}</td>
																<td class="num">{formatEvShort(grp.ip_ev)}</td>
																<td class="num">{formatPct(grp.oop_equity)}</td>
																<td class="num">{formatEqr(grp.oop_eqr)}</td>
															</tr>
														{/each}
													</tbody>
												</table>
											</div>
										</section>
									{/each}
								</div>
							{:else}
								<!-- GROUP 4: BY HAND CLASS (AA-22) -->
								<section
									class="fp-panel fp-section-stack gap-4"
									aria-label="Hand class average across all flops"
								>
									<ReportHandGrid
										actions={aggregate.actions}
										rows={aggregate.by_hand_class}
										payoffUnit={aggregate.payoff_unit}
										selectedCell={selectedHandCell}
										onSelectCell={(c) => (selectedHandCell = c)}
									/>

									<div class="fp-rep-table-controls">
										<div class="fp-pill-row" role="group" aria-label="Hand class category filter">
											{#each [{ id: 'all', label: 'All (169)' }, { id: 'pairs', label: 'Pairs' }, { id: 'suited', label: 'Suited' }, { id: 'offsuit', label: 'Offsuit' }] as cat (cat.id)}
												<button
													type="button"
													class="fp-tab-pill {handCategoryFilter === cat.id
														? 'fp-tab-pill-active'
														: ''}"
													onclick={() => (handCategoryFilter = cat.id as HandClassCategoryFilter)}
												>
													{cat.label}
												</button>
											{/each}
										</div>
										<div class="fp-field">
											<label class="sr-only" for="rep-hand-search">Filter hand class</label>
											<input
												id="rep-hand-search"
												type="text"
												class="fp-input"
												placeholder="Search hand (AKs, 88…)"
												bind:value={handSearch}
											/>
										</div>
									</div>

									<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
									<div
										class="fp-table-scroll"
										role="region"
										tabindex="0"
										aria-label="Averaged hand classes table"
									>
										<table class="fp-table" aria-label="Averaged hand classes across all flops">
											<thead>
												<tr>
													<th>
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleHandSort('cell')}
														>
															Hand
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleHandSort('flops')}
														>
															Flops
														</button>
													</th>
													{#each aggregate.actions as act, aIdx (act.code + aIdx)}
														<th class="num">
															<button
																type="button"
																class="fp-th-sort"
																onclick={() => toggleHandSort(`action:${aIdx}`)}
															>
																{act.code}
															</button>
														</th>
													{/each}
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleHandSort('ev')}
														>
															Avg EV
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleHandSort('equity')}
														>
															Avg Eq
														</button>
													</th>
													<th class="num">
														<button
															type="button"
															class="fp-th-sort"
															onclick={() => toggleHandSort('eqr')}
														>
															Avg EQR
														</button>
													</th>
												</tr>
											</thead>
											<tbody>
												{#each visibleHandClasses as hc (hc.cell)}
													<tr
														class={selectedHandCell === hc.cell ? 'fp-rep-winner-row' : ''}
														onclick={() => (selectedHandCell = hc.cell)}
													>
														<td><strong class="fp-mono">{hc.label}</strong></td>
														<td class="num">{hc.flop_count}</td>
														{#each aggregate.actions as act, aIdx (act.code + aIdx)}
															<td class="num">{formatPct(hc.action_freqs[aIdx] ?? 0)}</td>
														{/each}
														<td class="num">{formatEvShort(hc.ev)}</td>
														<td class="num">{formatPct(hc.equity)}</td>
														<td class="num">{formatEqr(hc.eqr)}</td>
													</tr>
												{/each}
											</tbody>
										</table>
									</div>
								</section>
							{/if}
						{/if}
					{/if}
				</div>
			</div>
		{:else if activeTab === 'create'}
			<!-- =================================================================== -->
			<!-- NEW REPORT / BEST-SIZE SWEEP BUILDER                                -->
			<!-- =================================================================== -->
			<form class="fp-setup-layout" onsubmit={handleLaunchReport} data-testid="report-builder-form">
				<div class="fp-section-stack gap-4">
					<section class="fp-panel fp-section-stack gap-3" aria-label="Report mode and flop subset">
						<div class="fp-rep-bar-title">
							<h2 class="fp-h2 mb-0">1. Report Type &amp; Flop Subset</h2>
							<div class="fp-pill-row" role="group" aria-label="Report launch mode">
								<button
									type="button"
									class="fp-tab-pill {launchMode === 'single' ? 'fp-tab-pill-active' : ''}"
									aria-pressed={launchMode === 'single'}
									onclick={() => (launchMode = 'single')}
								>
									Single Aggregate Report
								</button>
								<button
									type="button"
									class="fp-tab-pill {launchMode === 'sweep' ? 'fp-tab-pill-active' : ''}"
									aria-pressed={launchMode === 'sweep'}
									onclick={() => (launchMode = 'sweep')}
								>
									Best-Size Sweep
								</button>
							</div>
						</div>

						<div class="fp-rep-subset-grid" role="group" aria-label="Flop subset selector">
							{#each subsets as sub (sub.id)}
								<button
									type="button"
									class="fp-rep-subset-card {selectedSubset === sub.id
										? 'fp-rep-subset-card-active'
										: ''}"
									aria-pressed={selectedSubset === sub.id}
									onclick={() => (selectedSubset = sub.id)}
								>
									<div class="fp-rep-bar-title">
										<strong>{sub.label}</strong>
										<span class="fp-badge-subtle num">
											±{sub.measured_holdout_ev_err_pct_pot.toFixed(2)}% pot
										</span>
									</div>
									<span class="fp-help">{sub.description}</span>
								</button>
							{/each}

							<button
								type="button"
								class="fp-rep-subset-card {selectedSubset === 'custom'
									? 'fp-rep-subset-card-active'
									: ''}"
								aria-pressed={selectedSubset === 'custom'}
								onclick={() => (selectedSubset = 'custom')}
							>
								<div class="fp-rep-bar-title">
									<strong>Custom Flops</strong>
									<span class="fp-badge-subtle num">{parsedCustomFlops.length} flops</span>
								</div>
								<span class="fp-help">
									Enter specific 3-card flops (canonicalized automatically with equal weights).
								</span>
							</button>
						</div>

						{#if selectedSubset === 'custom'}
							<div class="fp-field">
								<label class="fp-label" for="rep-custom-flops">
									Custom Flops (one per line or comma-separated)
								</label>
								<textarea
									id="rep-custom-flops"
									rows="3"
									class="fp-textarea fp-mono"
									bind:value={customFlopsText}></textarea>
							</div>
						{/if}

						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="rep-title">
									{launchMode === 'sweep' ? 'Sweep Prefix Title' : 'Report Title (optional)'}
								</label>
								<input
									id="rep-title"
									type="text"
									class="fp-input"
									placeholder={launchMode === 'sweep'
										? 'e.g. BTN vs BB SRP C-Bet Sweep'
										: 'e.g. BTN vs BB SRP · 33% / 75%'}
									bind:value={reportTitle}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="rep-notes">Notes (optional)</label>
								<input
									id="rep-notes"
									type="text"
									class="fp-input"
									placeholder="Study notes"
									bind:value={reportNotes}
								/>
							</div>
						</div>
					</section>

					<section class="fp-panel fp-section-stack gap-3" aria-label="Ranges and pot setup">
						<div class="fp-rep-bar-title">
							<h2 class="fp-h2 mb-0">2. OOP &amp; IP Ranges, Pot, Stacks</h2>
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => (showRangeEditor = !showRangeEditor)}
							>
								{showRangeEditor ? 'Hide Visual Range Editor' : 'Open Visual Range Editor'}
							</button>
						</div>

						{#if showRangeEditor}
							<StudioRangeEditor
								{oopRange}
								{ipRange}
								boardCards={[]}
								onOopChange={(v) => (oopRange = v)}
								onIpChange={(v) => (ipRange = v)}
								onApplyPresetMatchup={applyPreflopPreset}
							/>
						{:else}
							<div class="fp-field-grid">
								<div class="fp-field">
									<label class="fp-label" for="rep-oop-range">
										OOP Range ({oopPreview.ok
											? `${Math.round(oopPreview.totalCombos)} combos`
											: 'invalid'})
									</label>
									<textarea
										id="rep-oop-range"
										rows="2"
										class="fp-textarea fp-mono"
										bind:value={oopRange}></textarea>
								</div>
								<div class="fp-field">
									<label class="fp-label" for="rep-ip-range">
										IP Range ({ipPreview.ok
											? `${Math.round(ipPreview.totalCombos)} combos`
											: 'invalid'})
									</label>
									<textarea
										id="rep-ip-range"
										rows="2"
										class="fp-textarea fp-mono"
										bind:value={ipRange}></textarea>
								</div>
							</div>
						{/if}

						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="rep-pot">Starting Pot</label>
								<input
									id="rep-pot"
									type="number"
									step="any"
									min="0.1"
									class="fp-input num"
									bind:value={startingPot}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="rep-stack">Effective Stack</label>
								<input
									id="rep-stack"
									type="number"
									step="any"
									min="0.1"
									class="fp-input num"
									bind:value={effectiveStack}
								/>
							</div>
						</div>

						<div class="fp-pill-row">
							<label class="fp-tab-pill">
								<input
									type="checkbox"
									checked={rakeEnabled}
									onchange={(e) => {
										rakeEnabled = (e.currentTarget as HTMLInputElement).checked;
										if (rakeEnabled) icmEnabled = false;
									}}
								/>
								<span>Enable Rake</span>
							</label>
							<label class="fp-tab-pill">
								<input
									type="checkbox"
									checked={icmEnabled}
									onchange={(e) => {
										icmEnabled = (e.currentTarget as HTMLInputElement).checked;
										if (icmEnabled) rakeEnabled = false;
									}}
								/>
								<span>Enable Tournament ICM</span>
							</label>
						</div>

						{#if rakeEnabled}
							<div class="fp-subpanel fp-field-grid">
								<div class="fp-field">
									<label class="fp-label" for="rep-rake-pct">Rake %</label>
									<input
										id="rep-rake-pct"
										type="number"
										step="0.5"
										min="0"
										max="100"
										class="fp-input num"
										bind:value={rakePercent}
									/>
								</div>
								<div class="fp-field">
									<label class="fp-label" for="rep-rake-cap">Rake Cap</label>
									<input
										id="rep-rake-cap"
										type="number"
										step="0.5"
										min="0"
										class="fp-input num"
										bind:value={rakeCap}
									/>
								</div>
							</div>
						{/if}

						{#if icmEnabled}
							<div class="fp-subpanel fp-section-stack gap-2">
								<div class="fp-field-grid">
									<div class="fp-field">
										<label class="fp-label" for="rep-icm-stacks">Stacks</label>
										<input
											id="rep-icm-stacks"
											type="text"
											class="fp-input num"
											bind:value={icmStacksText}
										/>
									</div>
									<div class="fp-field">
										<label class="fp-label" for="rep-icm-payouts">Payouts</label>
										<input
											id="rep-icm-payouts"
											type="text"
											class="fp-input num"
											bind:value={icmPayoutsText}
										/>
									</div>
								</div>
								<div class="fp-field-grid">
									<div class="fp-field">
										<label class="fp-label" for="rep-icm-oop">OOP Seat Index</label>
										<input
											id="rep-icm-oop"
											type="number"
											min="0"
											class="fp-input num"
											bind:value={icmOopSeat}
										/>
									</div>
									<div class="fp-field">
										<label class="fp-label" for="rep-icm-ip">IP Seat Index</label>
										<input
											id="rep-icm-ip"
											type="number"
											min="0"
											class="fp-input num"
											bind:value={icmIpSeat}
										/>
									</div>
								</div>
							</div>
						{/if}
					</section>

					<section
						class="fp-panel fp-section-stack gap-3"
						aria-label="Bet sizings and solver settings"
					>
						<h2 class="fp-h2 mb-0">
							3. {launchMode === 'sweep' ? 'Candidate Sweep Sizings' : 'Bet Sizings'} &amp; Convergence
						</h2>

						{#if appSession.config?.presets?.sizings?.length}
							<div class="fp-pill-row" role="group" aria-label="Sizing presets">
								{#each appSession.config.presets.sizings as preset (preset.id)}
									<button
										type="button"
										class="fp-tab-pill {selectedSizingId === preset.id ? 'fp-tab-pill-active' : ''}"
										onclick={() => applySizingPreset(preset)}
									>
										{preset.label}
									</button>
								{/each}
							</div>
						{/if}

						{#if launchMode === 'single'}
							<div class="fp-field-grid">
								<div class="fp-field">
									<label class="fp-label" for="rep-oop-flop-bets">
										OOP Flop Bet % Pot (comma-separated)
									</label>
									<input
										id="rep-oop-flop-bets"
										type="text"
										class="fp-input num"
										bind:value={flopBetOopText}
									/>
								</div>
								<div class="fp-field">
									<label class="fp-label" for="rep-ip-flop-bets">
										IP Flop Bet % Pot (comma-separated)
									</label>
									<input
										id="rep-ip-flop-bets"
										type="text"
										class="fp-input num"
										bind:value={flopBetIpText}
									/>
								</div>
							</div>
						{:else}
							<div class="fp-subpanel fp-section-stack gap-3">
								<div class="fp-field">
									<label class="fp-label" for="rep-sweep-sizes">
										Candidate Single Flop Bet Sizes (% pot, comma-separated)
									</label>
									<input
										id="rep-sweep-sizes"
										type="text"
										class="fp-input num"
										bind:value={sweepSizesText}
									/>
									<span class="fp-help">
										Queues one single-size report per sizing ({sweepSizesParsed.sizes
											.map((s) => `${s}%`)
											.join(', ') || '—'}).
									</span>
								</div>

								<div class="fp-pill-row">
									<span class="fp-label mb-0">Apply Single Size To:</span>
									{#each [{ id: 'oop', label: 'OOP Flop Bet' }, { id: 'ip', label: 'IP Flop Bet' }, { id: 'both', label: 'Both OOP & IP' }] as tp (tp.id)}
										<button
											type="button"
											class="fp-tab-pill {sweepTargetPlayer === tp.id ? 'fp-tab-pill-active' : ''}"
											onclick={() => (sweepTargetPlayer = tp.id as SweepTargetPlayer)}
										>
											{tp.label}
										</button>
									{/each}
								</div>

								<label class="fp-tab-pill">
									<input type="checkbox" bind:checked={sweepIncludeBaseline} />
									<span>
										Also queue combined multi-size baseline ({sweepSizesParsed.sizes.join('/')}%
										pot) to measure exact simplification EV cost
									</span>
								</label>
							</div>
						{/if}

						<div class="fp-field-grid">
							<div class="fp-field">
								<label class="fp-label" for="rep-target-expl">Target Exploitability (% pot)</label>
								<input
									id="rep-target-expl"
									type="number"
									step="any"
									min="0.01"
									max="10"
									class="fp-input num"
									bind:value={targetExploitability}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="rep-max-iters">Max Iterations / Flop</label>
								<input
									id="rep-max-iters"
									type="number"
									step="1"
									min="10"
									max="2000"
									class="fp-input num"
									bind:value={maxIterations}
								/>
							</div>
							<div class="fp-field">
								<label class="fp-label" for="rep-storage">Precision</label>
								<select id="rep-storage" class="fp-select" bind:value={storageMode}>
									<option value="i16">i16 (half RAM, ideal for flop subsets)</option>
									<option value="f32">f32 (full precision)</option>
								</select>
							</div>
						</div>

						<label class="fp-tab-pill">
							<input
								type="checkbox"
								bind:checked={saveSolutions}
								data-testid="save-solutions-checkbox"
							/>
							<span>
								Save individual <code>.fpsol</code> solutions for 1-click Workbench drill-down
							</span>
						</label>
					</section>
				</div>

				<!-- Right sticky Preflight & Submit panel -->
				<aside
					class="fp-panel fp-section-stack gap-3 fp-setup-sticky"
					aria-label="Report preflight summary"
				>
					<h2 class="fp-h2 mb-0">Preflight &amp; Launch</h2>

					{#if builderValidationError}
						<div class="fp-alert fp-alert-warn" role="alert">{builderValidationError}</div>
					{:else if preflightLoading && !preflight}
						<p class="fp-help">Sampling worst-case flop memory &amp; timing…</p>
					{:else if preflightError}
						<div class="fp-alert fp-alert-err" role="alert">{preflightError}</div>
					{:else if preflight}
						<div
							class="fp-alert {preflight.fits ? 'fp-alert-ok' : 'fp-alert-err'}"
							data-testid="report-preflight-verdict"
						>
							{preflight.message}
						</div>

						<dl class="fp-kv-list num">
							<div>
								<dt>Reports Queued</dt>
								<dd>{plannedReportCount}</dd>
							</div>
							<div>
								<dt>Flops / Report</dt>
								<dd>{preflight.total_flops}</dd>
							</div>
							<div>
								<dt>Worst-Case RAM / Flop</dt>
								<dd>
									{formatBytes(preflight.admission_bytes)} / {formatBytes(
										preflight.memory_budget_bytes
									)}
								</dd>
							</div>
							<div>
								<dt>Est. Time / Flop</dt>
								<dd>{formatDurationSeconds(preflight.estimated_seconds_per_flop)}</dd>
							</div>
							<div>
								<dt>Est. Total Wall Time</dt>
								<dd>
									{formatDurationSeconds(preflight.estimated_total_seconds * plannedReportCount)}
								</dd>
							</div>
							{#if saveSolutions}
								<div>
									<dt>Est. Disk (.fpsol)</dt>
									<dd>{formatBytes(preflight.estimated_disk_bytes * plannedReportCount)}</dd>
								</div>
							{/if}
							<div>
								<dt>Tracked Shared Lines</dt>
								<dd>{preflight.lines.length}</dd>
							</div>
						</dl>

						{#if preflight.verdict === 'fits_i16_only' && storageMode !== 'i16'}
							<button
								type="button"
								class="fp-btn fp-btn-secondary fp-btn-sm"
								onclick={() => (storageMode = 'i16')}
							>
								Switch to i16 Storage
							</button>
						{/if}
					{/if}

					{#if submitError}
						<div class="fp-alert fp-alert-err" role="alert">{submitError}</div>
					{/if}

					<button
						type="submit"
						class="fp-btn fp-btn-primary"
						data-testid="launch-report-btn"
						disabled={Boolean(builderValidationError) ||
							submitting ||
							(preflight !== null && !preflight.fits)}
					>
						{#if submitting}
							Queueing…
						{:else if launchMode === 'sweep'}
							Launch Best-Size Sweep ({plannedReportCount} Reports)
						{:else}
							Run Aggregate Report ({preflight?.total_flops ??
								(selectedSubset === 'custom' ? parsedCustomFlops.length : selectedSubset)} Flops)
						{/if}
					</button>
				</aside>
			</form>
		{:else if activeTab === 'compare'}
			<ReportCompareView
				{reports}
				initialReportA={compareInitialA}
				initialReportB={compareInitialB}
			/>
		{:else}
			<BestSizeSweepView
				{reports}
				initialSweepId={sweepInitialId}
				onOpenLauncher={() => {
					launchMode = 'sweep';
					activeTab = 'create';
				}}
			/>
		{/if}
	{/if}
</div>
