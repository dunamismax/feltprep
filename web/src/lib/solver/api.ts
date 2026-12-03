/**
 * Typed HTTP and Server-Sent Events client for `feltprep-api` (`/api/v1/*`).
 */

import type {
	ActionView,
	AdminOverviewResponse,
	AdminUserRow,
	AggregateReportView,
	ApiErrorBody,
	ApiErrorResponse,
	AuthMeResponse,
	BillingInterval,
	BlockerImpactView,
	CheckoutResponse,
	ConfigResponse,
	CreateReportRequest,
	DrillSpotView,
	ExploitRequest,
	ExploitResponse,
	FeaturedSolutionsResponse,
	HealthzResponse,
	JobEvent,
	JobView,
	LockFitRequest,
	LockFitResponse,
	NodeAnalysisView,
	NodeSnapshot,
	PatchReportRequest,
	PatchSolutionRequest,
	Player,
	PortalResponse,
	PreflightRequest,
	PreflightResponse,
	ReportDetail,
	ReportEvent,
	ReportListResponse,
	ReportPreflightRequest,
	ReportPreflightResponse,
	ReportStatus,
	ReportSummary,
	ResolvedLineView,
	ResumeRequest,
	RunoutMatrix,
	SolutionDetail,
	SolutionListResponse,
	SolutionSummary,
	SolveRequest,
	Street,
	SubsetsResponse,
	UpdateUserAccessRequest
} from './api-types.ts';

export class ApiClientError extends Error {
	readonly status: number;
	readonly code: string;
	readonly body: ApiErrorBody;

	constructor(status: number, body: ApiErrorBody) {
		super(body.message || `API error (${status})`);
		this.name = 'ApiClientError';
		this.status = status;
		this.code = body.code || 'unknown';
		this.body = body;
	}
}

async function parseJsonOrThrow<T>(res: Response): Promise<T> {
	const ct = res.headers.get('content-type') ?? '';
	if (!res.ok) {
		if (ct.includes('application/json')) {
			try {
				const parsed = (await res.json()) as Partial<ApiErrorResponse>;
				if (parsed.error) {
					throw new ApiClientError(res.status, parsed.error);
				}
			} catch (err) {
				if (err instanceof ApiClientError) throw err;
			}
		}
		throw new ApiClientError(res.status, {
			code: res.status === 404 ? 'not_found' : 'http_error',
			message: `Request failed with HTTP ${res.status}`
		});
	}
	if (res.status === 204) {
		return undefined as T;
	}
	if (!ct.includes('application/json')) {
		throw new ApiClientError(res.status, {
			code: 'unexpected_content_type',
			message: `Expected JSON response from API, received ${ct || 'unknown content type'}`
		});
	}
	return (await res.json()) as T;
}

async function apiGet<T>(path: string, signal?: AbortSignal): Promise<T> {
	const res = await fetch(path, {
		method: 'GET',
		credentials: 'same-origin',
		headers: { accept: 'application/json' },
		signal
	});
	return parseJsonOrThrow<T>(res);
}

async function apiSend<T>(
	method: 'POST' | 'PATCH' | 'DELETE',
	path: string,
	body?: unknown,
	signal?: AbortSignal
): Promise<T> {
	const headers: Record<string, string> = { accept: 'application/json' };
	const init: RequestInit = {
		method,
		credentials: 'same-origin',
		headers,
		signal
	};
	if (body !== undefined) {
		headers['content-type'] = 'application/json';
		init.body = JSON.stringify(body);
	}
	const res = await fetch(path, init);
	return parseJsonOrThrow<T>(res);
}

export function getHealthz(signal?: AbortSignal): Promise<HealthzResponse> {
	return apiGet<HealthzResponse>('/healthz', signal);
}

export function getConfig(signal?: AbortSignal): Promise<ConfigResponse> {
	return apiGet<ConfigResponse>('/api/v1/config', signal);
}

export function getAuthMe(signal?: AbortSignal): Promise<AuthMeResponse> {
	return apiGet<AuthMeResponse>('/api/v1/auth/me', signal);
}

export function logout(): Promise<{ ok: boolean }> {
	return apiSend<{ ok: boolean }>('POST', '/api/v1/auth/logout');
}

export function googleAuthStartUrl(nextPath = '/'): string {
	const params = new URLSearchParams();
	if (nextPath && nextPath.startsWith('/')) {
		params.set('next', nextPath);
	}
	const qs = params.toString();
	return qs ? `/api/v1/auth/google/start?${qs}` : '/api/v1/auth/google/start';
}

export function getAdminOverview(signal?: AbortSignal): Promise<AdminOverviewResponse> {
	return apiGet<AdminOverviewResponse>('/api/v1/admin/overview', signal);
}

export function updateAdminUserAccess(
	userId: string,
	req: UpdateUserAccessRequest
): Promise<AdminUserRow> {
	return apiSend<AdminUserRow>(
		'PATCH',
		`/api/v1/admin/users/${encodeURIComponent(userId)}/access`,
		req
	);
}

export function createBillingCheckout(interval: BillingInterval): Promise<CheckoutResponse> {
	return apiSend<CheckoutResponse>('POST', '/api/v1/billing/checkout', { interval });
}

export function createBillingPortal(): Promise<PortalResponse> {
	return apiSend<PortalResponse>('POST', '/api/v1/billing/portal', {});
}

export function getFeaturedSolutions(signal?: AbortSignal): Promise<FeaturedSolutionsResponse> {
	return apiGet<FeaturedSolutionsResponse>('/api/v1/solutions/featured', signal);
}

export interface ListSolutionsParams {
	street?: Street | '';
	board?: string;
	tag?: string;
	q?: string;
	payoff_unit?: 'chips' | 'cste' | '';
	featured?: boolean;
	limit?: number;
	offset?: number;
}

export function listSolutions(
	params: ListSolutionsParams = {},
	signal?: AbortSignal
): Promise<SolutionListResponse> {
	const qs = new URLSearchParams();
	if (params.street) qs.set('street', params.street);
	if (params.board?.trim()) qs.set('board', params.board.trim());
	if (params.tag?.trim()) qs.set('tag', params.tag.trim());
	if (params.q?.trim()) qs.set('q', params.q.trim());
	if (params.payoff_unit) qs.set('payoff_unit', params.payoff_unit);
	if (params.featured !== undefined) qs.set('featured', String(params.featured));
	if (params.limit !== undefined) qs.set('limit', String(params.limit));
	if (params.offset !== undefined) qs.set('offset', String(params.offset));
	const query = qs.toString();
	return apiGet<SolutionListResponse>(
		query ? `/api/v1/solutions?${query}` : '/api/v1/solutions',
		signal
	);
}

export function getSolution(idOrSlug: string, signal?: AbortSignal): Promise<SolutionDetail> {
	return apiGet<SolutionDetail>(`/api/v1/solutions/${encodeURIComponent(idOrSlug)}`, signal);
}

export function patchSolution(id: string, req: PatchSolutionRequest): Promise<SolutionSummary> {
	return apiSend<SolutionSummary>('PATCH', `/api/v1/solutions/${encodeURIComponent(id)}`, req);
}

export function deleteSolution(id: string): Promise<void> {
	return apiSend<void>('DELETE', `/api/v1/solutions/${encodeURIComponent(id)}`);
}

export function exportSolutionUrl(id: string, format: 'fpsol' | 'json'): string {
	return `/api/v1/solutions/${encodeURIComponent(id)}/export?format=${format}`;
}

export async function importSolution(
	file: File,
	opts: { title?: string; notes?: string; tags?: string[] } = {}
): Promise<SolutionSummary> {
	const qs = new URLSearchParams();
	if (opts.title?.trim()) qs.set('title', opts.title.trim());
	if (opts.notes?.trim()) qs.set('notes', opts.notes.trim());
	if (opts.tags && opts.tags.length > 0) qs.set('tags', opts.tags.join(','));
	const lower = file.name.toLowerCase();
	const isJson = lower.endsWith('.json') || file.type === 'application/json';
	const contentType = isJson ? 'application/json' : 'application/octet-stream';
	const bytes = await file.arrayBuffer();
	const url = qs.toString()
		? `/api/v1/solutions/import?${qs.toString()}`
		: '/api/v1/solutions/import';
	const res = await fetch(url, {
		method: 'POST',
		credentials: 'same-origin',
		headers: {
			accept: 'application/json',
			'content-type': contentType
		},
		body: bytes
	});
	return parseJsonOrThrow<SolutionSummary>(res);
}

export function resolveSolutionLine(
	solutionId: string,
	line: string,
	signal?: AbortSignal
): Promise<ResolvedLineView> {
	const qs = line ? `?line=${encodeURIComponent(line)}` : '';
	return apiGet<ResolvedLineView>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/resolve${qs}`,
		signal
	);
}

export interface DrillSpotParams {
	hero?: Player | null;
	street?: Street | '' | null;
	node?: number | null;
	closeOnly?: boolean;
	combo?: string | null;
	exclude?: ReadonlyArray<readonly [number, number]>;
	seed?: number | null;
}

export function getDrillSpot(
	solutionId: string,
	params: DrillSpotParams = {},
	signal?: AbortSignal
): Promise<DrillSpotView> {
	const qs = new URLSearchParams();
	if (params.hero === 0 || params.hero === 1) qs.set('hero', String(params.hero));
	if (params.street) qs.set('street', params.street);
	if (params.node !== undefined && params.node !== null) qs.set('node', String(params.node));
	if (params.closeOnly) qs.set('close_only', 'true');
	const trimmedCombo = params.combo?.trim();
	if (trimmedCombo) qs.set('combo', trimmedCombo);
	if (params.exclude && params.exclude.length > 0) {
		const encoded = params.exclude
			.slice(-64)
			.map(([n, c]) => `${n}:${c}`)
			.join(',');
		if (encoded) qs.set('exclude', encoded);
	}
	if (params.seed !== undefined && params.seed !== null) qs.set('seed', String(params.seed));
	const query = qs.toString();
	return apiGet<DrillSpotView>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/drill${query ? `?${query}` : ''}`,
		signal
	);
}

export function getNodeSnapshot(
	solutionId: string,
	nodeId: number,
	player?: Player,
	signal?: AbortSignal
): Promise<NodeSnapshot> {
	const qs = player !== undefined ? `?player=${player}` : '';
	return apiGet<NodeSnapshot>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/nodes/${nodeId}${qs}`,
		signal
	);
}

export function getNodeAnalysis(
	solutionId: string,
	nodeId: number,
	player?: Player,
	signal?: AbortSignal
): Promise<NodeAnalysisView> {
	const qs = player !== undefined ? `?player=${player}` : '';
	return apiGet<NodeAnalysisView>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/nodes/${nodeId}/analysis${qs}`,
		signal
	);
}

export function getNodeBlockers(
	solutionId: string,
	nodeId: number,
	opts: { player?: Player; targetNode?: number | null } = {},
	signal?: AbortSignal
): Promise<BlockerImpactView> {
	const qs = new URLSearchParams();
	if (opts.player !== undefined) qs.set('player', String(opts.player));
	if (opts.targetNode !== undefined && opts.targetNode !== null) {
		qs.set('target_node', String(opts.targetNode));
	}
	const query = qs.toString();
	return apiGet<BlockerImpactView>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/nodes/${nodeId}/blockers${query ? `?${query}` : ''}`,
		signal
	);
}

export function getNodeRunouts(
	solutionId: string,
	nodeId: number,
	opts: { player?: Player; comboIndex?: number | null; combo?: string | null } = {},
	signal?: AbortSignal
): Promise<RunoutMatrix> {
	const qs = new URLSearchParams();
	if (opts.player !== undefined) qs.set('player', String(opts.player));
	if (opts.comboIndex !== undefined && opts.comboIndex !== null) {
		qs.set('combo_index', String(opts.comboIndex));
	} else if (opts.combo) {
		qs.set('combo', opts.combo);
	}
	const query = qs.toString();
	return apiGet<RunoutMatrix>(
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/nodes/${nodeId}/runouts${query ? `?${query}` : ''}`,
		signal
	);
}

export function postPreflight(
	req: PreflightRequest,
	signal?: AbortSignal
): Promise<PreflightResponse> {
	return apiSend<PreflightResponse>('POST', '/api/v1/preflight', req, signal);
}

export function postSolve(req: SolveRequest): Promise<JobView> {
	return apiSend<JobView>('POST', '/api/v1/solves', req);
}

export function getSolveJob(id: string, signal?: AbortSignal): Promise<JobView> {
	return apiGet<JobView>(`/api/v1/solves/${encodeURIComponent(id)}`, signal);
}

export function listSolveJobs(limit = 20, signal?: AbortSignal): Promise<{ items: JobView[] }> {
	return apiGet<{ items: JobView[] }>(`/api/v1/solves?limit=${limit}`, signal);
}

export function cancelSolveJob(id: string): Promise<JobView> {
	return apiSend<JobView>('POST', `/api/v1/solves/${encodeURIComponent(id)}/cancel`);
}

export function resumeSolution(solutionId: string, req: ResumeRequest = {}): Promise<JobView> {
	return apiSend<JobView>(
		'POST',
		`/api/v1/solutions/${encodeURIComponent(solutionId)}/resume`,
		req
	);
}

export function postSolutionExploit(
	idOrSlug: string,
	req: ExploitRequest,
	signal?: AbortSignal
): Promise<ExploitResponse> {
	return apiSend<ExploitResponse>(
		'POST',
		`/api/v1/solutions/${encodeURIComponent(idOrSlug)}/exploit`,
		req,
		signal
	);
}

export function postSolutionLockFit(
	idOrSlug: string,
	req: LockFitRequest,
	signal?: AbortSignal
): Promise<LockFitResponse> {
	return apiSend<LockFitResponse>(
		'POST',
		`/api/v1/solutions/${encodeURIComponent(idOrSlug)}/lock-fit`,
		req,
		signal
	);
}

export interface JobEventHandlers {
	onSnapshot: (job: JobView) => void;
	onEvent: (event: JobEvent) => void;
	onError?: (err: Event) => void;
}

/**
 * Opens an EventSource for `/api/v1/solves/:id/events`, dispatches typed `snapshot`
 * and live lifecycle events, closes automatically on terminal states, and returns an
 * idempotent teardown callback.
 */
export function subscribeJobEvents(eventsUrl: string, handlers: JobEventHandlers): () => void {
	const es = new EventSource(eventsUrl, { withCredentials: true });
	let closed = false;

	const close = () => {
		if (!closed) {
			closed = true;
			es.close();
		}
	};

	const parseData = <T>(ev: MessageEvent<string>): T | null => {
		try {
			return JSON.parse(ev.data) as T;
		} catch {
			return null;
		}
	};

	es.addEventListener('snapshot', (ev) => {
		const job = parseData<JobView>(ev as MessageEvent<string>);
		if (!job) return;
		handlers.onSnapshot(job);
		if (job.status === 'completed' || job.status === 'cancelled' || job.status === 'failed') {
			close();
		}
	});

	for (const kind of [
		'queued',
		'started',
		'progress',
		'completed',
		'cancelled',
		'failed'
	] as const) {
		es.addEventListener(kind, (ev) => {
			const payload = parseData<JobEvent>(ev as MessageEvent<string>);
			if (!payload) return;
			handlers.onEvent(payload);
			if (kind === 'completed' || kind === 'cancelled' || kind === 'failed') {
				close();
			}
		});
	}

	es.onerror = (err) => {
		if (!closed && handlers.onError) {
			handlers.onError(err);
		}
	};

	return close;
}

// =============================================================================
// Aggregate Flop Reports API (`P4.1` / `P4.2`)
// =============================================================================

export function getReportSubsets(signal?: AbortSignal): Promise<SubsetsResponse> {
	return apiGet<SubsetsResponse>('/api/v1/reports/subsets', signal);
}

export function postReportPreflight(
	req: ReportPreflightRequest,
	signal?: AbortSignal
): Promise<ReportPreflightResponse> {
	return apiSend<ReportPreflightResponse>('POST', '/api/v1/reports/preflight', req, signal);
}

export function postReport(req: CreateReportRequest): Promise<ReportSummary> {
	return apiSend<ReportSummary>('POST', '/api/v1/reports', req);
}

export interface ListReportsParams {
	status?: ReportStatus | '';
	limit?: number;
	offset?: number;
}

export function listReports(
	params: ListReportsParams = {},
	signal?: AbortSignal
): Promise<ReportListResponse> {
	const qs = new URLSearchParams();
	if (params.status) qs.set('status', params.status);
	if (params.limit !== undefined) qs.set('limit', String(params.limit));
	if (params.offset !== undefined) qs.set('offset', String(params.offset));
	const query = qs.toString();
	return apiGet<ReportListResponse>(query ? `/api/v1/reports?${query}` : '/api/v1/reports', signal);
}

export function getReport(id: string, signal?: AbortSignal): Promise<ReportDetail> {
	return apiGet<ReportDetail>(`/api/v1/reports/${encodeURIComponent(id)}`, signal);
}

export function getReportAggregate(
	id: string,
	line = '',
	signal?: AbortSignal
): Promise<AggregateReportView> {
	const qs = line ? `?line=${encodeURIComponent(line)}` : '';
	return apiGet<AggregateReportView>(
		`/api/v1/reports/${encodeURIComponent(id)}/aggregate${qs}`,
		signal
	);
}

export function pauseReport(id: string): Promise<ReportSummary> {
	return apiSend<ReportSummary>('POST', `/api/v1/reports/${encodeURIComponent(id)}/pause`);
}

export function resumeReport(id: string): Promise<ReportSummary> {
	return apiSend<ReportSummary>('POST', `/api/v1/reports/${encodeURIComponent(id)}/resume`);
}

export function cancelReport(id: string): Promise<ReportSummary> {
	return apiSend<ReportSummary>('POST', `/api/v1/reports/${encodeURIComponent(id)}/cancel`);
}

export function patchReport(id: string, req: PatchReportRequest): Promise<ReportSummary> {
	return apiSend<ReportSummary>('PATCH', `/api/v1/reports/${encodeURIComponent(id)}`, req);
}

export function deleteReport(id: string): Promise<void> {
	return apiSend<void>('DELETE', `/api/v1/reports/${encodeURIComponent(id)}`);
}

export interface ReportEventHandlers {
	onEvent: (event: ReportEvent) => void;
	onError?: (err: Event) => void;
}

const REPORT_SSE_EVENTS = [
	'snapshot',
	'started',
	'flop_started',
	'flop_progress',
	'flop_completed',
	'flop_failed',
	'paused',
	'resumed',
	'completed',
	'cancelled',
	'failed'
] as const;

/**
 * Opens an EventSource for `/api/v1/reports/:id/events`, dispatches typed report
 * lifecycle and per-flop progress events, closes automatically on terminal states,
 * and returns an idempotent teardown callback.
 */
export function subscribeReportEvents(
	eventsUrl: string,
	handlers: ReportEventHandlers
): () => void {
	const es = new EventSource(eventsUrl, { withCredentials: true });
	let closed = false;

	const close = () => {
		if (!closed) {
			closed = true;
			es.close();
		}
	};

	const parseData = (ev: MessageEvent<string>): ReportEvent | null => {
		try {
			return JSON.parse(ev.data) as ReportEvent;
		} catch {
			return null;
		}
	};

	for (const kind of REPORT_SSE_EVENTS) {
		es.addEventListener(kind, (ev) => {
			const payload = parseData(ev as MessageEvent<string>);
			if (!payload) return;
			handlers.onEvent(payload);
			if (
				kind === 'completed' ||
				kind === 'cancelled' ||
				kind === 'failed' ||
				(payload.type === 'snapshot' &&
					(payload.status === 'completed' ||
						payload.status === 'cancelled' ||
						payload.status === 'failed'))
			) {
				close();
			}
		});
	}

	es.onerror = (err) => {
		if (!closed && handlers.onError) {
			handlers.onError(err);
		}
	};

	return close;
}

export type { ActionView };
