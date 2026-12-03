/**
 * Typed HTTP and Server-Sent Events contract for `feltprep-api` (`/api/v1/*`).
 *
 * Mirrors the Rust DTOs in `engine/src/query.rs`, `engine/src/config.rs`, and
 * `server/src/{jobs,store,routes/*}.rs`. Undefined floating-point values (such as
 * EVs or equities for combos with zero compatible opponent mass) arrive as `null`,
 * never `0`.
 */

export type ServerMode = 'selfhost' | 'hosted';
export type StorageMode = 'f32' | 'i16';
export type Street = 'flop' | 'turn' | 'river';
export type PayoffUnit = 'chips' | 'cste';
export type ConvergenceMetric = 'exploitability' | 'nashconv';
export type Player = 0 | 1;

export interface ApiErrorBody {
	code: string;
	message: string;
	needed_bytes?: number;
	budget_bytes?: number;
	used_bytes?: number;
	quota_bytes?: number;
	max_queue_len?: number;
}

export interface ApiErrorResponse {
	error: ApiErrorBody;
}

export interface HealthzResponse {
	status: 'ok' | 'degraded';
	revision: string;
	engine_version: string;
	database: 'ok' | 'error';
	schema: 'ok' | 'pending' | 'error' | 'unknown';
	mode: ServerMode;
	candidate: boolean;
	accepting_solves: boolean;
	active_solves: number;
	queued_solves: number;
	memory_budget_mb: number;
	memory_reserved_mb: number;
	cache_entries: number;
	cache_used_mb: number;
	cache_budget_mb: number;
	threads: number;
	uptime_seconds: number;
}

export interface Sizings {
	percents: number[];
	allin: boolean;
}

export interface StreetSizings {
	bet: Sizings;
	raise: Sizings;
	donk: Sizings;
}

export interface PlayerSizings {
	flop: StreetSizings;
	turn: StreetSizings;
	river: StreetSizings;
}

export interface BetSizings {
	oop: PlayerSizings;
	ip: PlayerSizings;
}

export interface RakeConfig {
	percent: number;
	cap: number;
}

export interface NodeLockConfig {
	line: string;
	player: Player;
	freqs?: number[] | null;
	strategy?: number[] | null;
}

export interface TournamentConfig {
	stacks: number[];
	payouts: number[];
	seats: [number, number];
}

export interface SolveConfig {
	board: string;
	oop_range: string;
	ip_range: string;
	effective_stack: number;
	starting_pot: number;
	allin_threshold?: number;
	raise_cap?: number;
	target_exploitability?: number;
	max_iterations?: number;
	alpha?: number;
	beta?: number;
	gamma?: number;
	regret_floor?: number;
	rake?: RakeConfig | null;
	sizings?: BetSizings;
	locks?: NodeLockConfig[];
	tournament?: TournamentConfig | null;
	turn_chance_sampling?: boolean;
}

export interface SizingPreset {
	id: string;
	label: string;
	description: string;
	sizings: BetSizings;
}

export interface RangePreset {
	id: string;
	label: string;
	description: string;
	oop_range: string;
	ip_range: string;
	starting_pot: number;
	effective_stack: number;
}

export interface PayoutPreset {
	id: string;
	label: string;
	payouts: number[];
}

export interface ConfigResponse {
	api_version: 'v1';
	engine_version: string;
	revision: string;
	mode: ServerMode;
	auth: {
		required_for_solve: boolean;
		providers: string[];
	};
	billing: {
		enabled: boolean;
		plans: {
			monthly: boolean;
			annual: boolean;
		};
	};
	limits: {
		memory_budget_mb: number;
		cache_mem_mb: number;
		user_storage_mb: number;
		checkpoint_ttl_secs: number;
		max_concurrent_solves: number;
		max_queue_len: number;
		max_iterations: number;
		max_body_bytes: number;
		max_import_bytes: number;
		threads: number;
	};
	storage_modes: StorageMode[];
	presets: {
		sizings: SizingPreset[];
		ranges: RangePreset[];
		payouts: PayoutPreset[];
	};
}

export interface NodeCountsView {
	decision: number;
	chance: number;
	fold: number;
	showdown: number;
	total: number;
}

export interface TreeStats {
	nodes: NodeCountsView;
	boards: number;
	locks: number;
	root_combos: [number, number];
	strategy_entries: number;
	f32_storage_bytes: number;
	i16_storage_bytes: number;
	solution_strategy_bytes: number;
	chance_map_bytes: number;
	f32_total_bytes: number;
	i16_total_bytes: number;
}

export interface PreflightRequest {
	config: SolveConfig;
	storage?: StorageMode;
}

export interface PreflightResponse {
	street: Street;
	metric: ConvergenceMetric;
	payoff_unit: PayoffUnit;
	storage: StorageMode;
	stats: TreeStats;
	admission_bytes: number;
	admission_bytes_f32: number;
	admission_bytes_i16: number;
	memory_budget_bytes: number;
	fits: boolean;
	verdict: 'fits' | 'fits_i16_only' | 'too_large';
	message: string;
}

export interface SolveRequest {
	config: SolveConfig;
	storage?: StorageMode;
	report_every?: number;
	parent_solution_id?: string | null;
	title?: string | null;
}

export interface ResumeRequest {
	additional_iterations?: number;
	target_exploitability?: number;
	report_every?: number;
}

export type JobStatus = 'queued' | 'running' | 'completed' | 'cancelled' | 'failed';

export interface ProgressView {
	iteration: number;
	elapsed_ms: number;
	exploitability_chips: number;
	exploitability_pct_of_pot: number;
	gain: [number, number];
	root_evs: [number, number];
}

export interface ResultView {
	solution_id: string;
	iterations: number;
	exploitability_chips: number | null;
	exploitability_pct_of_pot: number | null;
	gain: [number | null, number | null];
	root_evs: [number | null, number | null];
	wall_seconds: number | null;
	reached_target: boolean;
	file_bytes: number;
}

export interface JobView {
	id: string;
	kind: 'solve' | 'resume';
	status: JobStatus;
	street: Street | 'unknown';
	board: string;
	storage: StorageMode;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	estimated_bytes: number;
	queue_position: number | null;
	parent_solution_id: string | null;
	created_at: string;
	started_at: string | null;
	finished_at: string | null;
	latest: ProgressView | null;
	progress: ProgressView[];
	result: ResultView | null;
	error: string | null;
	events_url: string;
}

export type JobEvent =
	| { type: 'queued'; position: number }
	| { type: 'started'; started_at: string }
	| ({ type: 'progress' } & ProgressView)
	| { type: 'completed'; result: ResultView }
	| { type: 'cancelled'; result: ResultView | null }
	| { type: 'failed'; error: string };

export interface SolutionSummary {
	id: string;
	slug: string | null;
	title: string;
	notes: string;
	tags: string[];
	street: Street;
	board: string;
	pot: number;
	effective_stack: number;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	iterations: number;
	exploitability_chips: number;
	exploitability_pct: number;
	root_evs: [number, number];
	node_count: number;
	has_locks: boolean;
	storage_mode: StorageMode;
	file_bytes: number;
	checkpoint_bytes: number;
	has_checkpoint: boolean;
	parent_solution_id: string | null;
	is_featured: boolean;
	created_at: string;
	updated_at: string;
}

export interface SolutionListResponse {
	items: SolutionSummary[];
	total: number;
	limit: number;
	offset: number;
}

export interface FeaturedSolutionsResponse {
	items: SolutionSummary[];
	default: SolutionSummary | null;
}

export interface RootEvs {
	zero_sum: [number, number];
	pot_share: [number, number];
}

export interface LockSummaryView {
	node: number;
	player: Player;
	line: string;
}

export interface TournamentMetaView {
	stacks: number[];
	payouts: number[];
	seats: [number, number];
	seat_equities?: number[];
	bubble_factors: (number | null)[][];
}

export interface ResolvedLineView {
	requested_line: string;
	resolved_line: string;
	node: number;
	matched: boolean;
	matched_steps: number;
	total_steps: number;
	mismatch_step: number | null;
	mismatch_token: string | null;
	mismatch_reason: string | null;
}

export interface SolutionMetaView {
	format_version: number;
	engine_version: string;
	iterations: number;
	wall_seconds: number;
	exploitability_chips: number;
	exploitability_pct_of_pot: number;
	payoff_unit: PayoffUnit;
	gain: [number, number];
	tournament: TournamentMetaView | null;
	root_evs: RootEvs;
	node_count: number;
	board: string;
	street: Street;
	starting_pot: number;
	effective_stack: number;
	oop_range: string;
	ip_range: string;
	root_combos: [number, number];
	locks: LockSummaryView[];
}

export interface SolutionDetail extends SolutionSummary {
	meta: SolutionMetaView;
	config: SolveConfig;
}

export interface PatchSolutionRequest {
	title?: string;
	notes?: string;
	tags?: string[];
}

export interface ActionView {
	label: 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin';
	text: string;
	short_code: string;
	amount_to: number | null;
	percent_of_pot: number | null;
	child: number;
}

export interface ChanceCardView {
	card: string;
	child: number;
}

export type TerminalView =
	{ kind: 'fold'; folder: Player; pot: number } | { kind: 'showdown'; pot: number };

export interface NodeView {
	id: number;
	line?: string;
	kind: 'decision' | 'chance' | 'terminal';
	street: Street;
	board: string[];
	pot: number;
	stacks: [number, number];
	player?: Player;
	locked?: boolean;
	actions?: ActionView[];
	valid_cards?: ChanceCardView[];
	terminal?: TerminalView;
}

export interface BreadcrumbStep {
	node: number;
	street: Street;
	kind: 'action' | 'chance';
	player?: Player;
	action?: ActionView;
	card?: string;
	child: number;
}

export interface ComboEntry {
	index: number;
	cards: string;
	weight: number;
}

export interface GridCellStrategy {
	row: number;
	col: number;
	label: string;
	combo_count: number;
	reach: number;
	action_freqs: number[] | null;
}

export interface NodeSnapshot {
	node: NodeView;
	path: BreadcrumbStep[];
	player: Player;
	combos: ComboEntry[];
	strategy: number[] | null;
	range_action_freqs: number[] | null;
	grid: GridCellStrategy[];
}

export type MadeHandCategory =
	| 'straight_flush'
	| 'quads'
	| 'full_house'
	| 'flush'
	| 'straight'
	| 'set'
	| 'trips'
	| 'two_pair'
	| 'overpair'
	| 'top_pair'
	| 'second_pair'
	| 'weak_pair'
	| 'ace_high'
	| 'high_card';

export interface DrawFlags {
	flush_draw: boolean;
	backdoor_flush_draw: boolean;
	oesd: boolean;
	gutshot: boolean;
	combo_draw: boolean;
}

export interface HandClassification {
	made: MadeHandCategory;
	draws: DrawFlags;
}

export interface BlockerScore {
	index: number;
	cards: string;
	blocked_range_pct: number;
	blocked_value_pct: number;
	blocked_bluff_pct: number;
	blocker_score: number;
}

export interface ComboAnalysisEntry {
	index: number;
	cards: string;
	reach: number;
	ev_weight: number;
	ev: number | null;
	action_evs: (number | null)[] | null;
	ev_regret: number | null;
	equity: number | null;
	eqr: number | null;
	category: HandClassification;
	blocker: BlockerScore;
}

export interface GridCellAnalysis {
	row: number;
	col: number;
	label: string;
	combo_count: number;
	reach: number;
	ev_weight: number;
	ev: number | null;
	ev_regret: number | null;
	equity: number | null;
	eqr: number | null;
}

export interface RangeAnalysisSummary {
	total_reach: number;
	total_ev_weight: number;
	ev: number | null;
	ev_regret: number | null;
	equity: number | null;
	eqr: number | null;
}

export interface CategoryBucketView {
	key: string;
	label: string;
	combo_count: number;
	reach: number;
	range_pct: number;
	ev: number | null;
	equity: number | null;
	eqr?: number | null;
	action_freqs: number[] | null;
}

export interface BlockerTargetOption {
	node: number;
	line: string;
	label: string;
	player: Player;
	actions: ActionView[];
}

export interface CardBlockerImpact {
	card: string;
	live: boolean;
	blocked_range_pct: number;
	blocked_value_pct: number;
	blocked_bluff_pct: number;
	blocker_score: number;
	action_freqs: number[] | null;
	action_freq_deltas: number[] | null;
}

export interface ComboBlockerImpact {
	index: number;
	cards: string;
	reach: number;
	blocked_range_pct: number;
	blocked_value_pct: number;
	blocked_bluff_pct: number;
	blocker_score: number;
	action_freqs: number[] | null;
	action_freq_deltas: number[] | null;
}

export interface BlockerImpactView {
	node: number;
	hero: Player;
	opponent: Player;
	target_options: BlockerTargetOption[];
	target_node: number | null;
	target_line: string | null;
	target_actions: ActionView[];
	baseline_action_freqs: number[] | null;
	cards: CardBlockerImpact[];
	combos: ComboBlockerImpact[];
}

export interface HandCategoryBreakdown {
	made: CategoryBucketView[];
	draws: CategoryBucketView[];
}

export interface NodeAnalysisView {
	node: number;
	player: Player;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	range_summary: RangeAnalysisSummary;
	grid: GridCellAnalysis[];
	hand_categories: HandCategoryBreakdown;
	combos: ComboAnalysisEntry[];
}

export interface RunoutCardCell {
	card: string;
	live: boolean;
	child: number | null;
	ev: number | null;
	ev_delta: number | null;
	action_freqs: number[] | null;
}

export interface RunoutMatrix {
	chance_node: number;
	player: Player;
	combo_index: number | null;
	mean_ev: number | null;
	cards: RunoutCardCell[];
}

export type UserRole = 'member' | 'owner';
export type SubscriptionStatus = 'none' | 'trialing' | 'active' | 'past_due' | 'canceled';

export interface UserView {
	id: string;
	email: string;
	display_name: string;
	role: UserRole;
	created_at: string;
}

export type BillingInterval = 'monthly' | 'annual';

export interface SubscriptionView {
	status: SubscriptionStatus;
	current_period_end: string | null;
	cancel_at_period_end: boolean;
	has_billing_portal: boolean;
	plan: BillingInterval | null;
}

export interface CheckoutResponse {
	url: string;
	session_id: string;
}

export interface PortalResponse {
	url: string;
}

export interface StorageUsage {
	solution_bytes: number;
	checkpoint_bytes: number;
	total_bytes: number;
	quota_bytes: number;
	unlimited: boolean;
}

export interface AuthMeResponse {
	mode: ServerMode;
	authenticated: boolean;
	is_owner: boolean;
	can_solve: boolean;
	user: UserView | null;
	subscription: SubscriptionView | null;
	storage: StorageUsage | null;
}

export interface AdminUserRow {
	id: string;
	email: string;
	display_name: string;
	role: UserRole;
	subscription_status: SubscriptionStatus;
	can_solve: boolean;
	solution_count: number;
	storage_bytes: number;
	created_at: string;
}

export interface AdminOverviewResponse {
	total_users: number;
	owner_users: number;
	active_subscriptions: number;
	private_solutions: number;
	featured_solutions: number;
	total_solution_bytes: number;
	total_checkpoint_bytes: number;
	total_jobs: number;
	active_solves: number;
	queued_solves: number;
	users: AdminUserRow[];
}

export interface UpdateUserAccessRequest {
	subscription_status: 'active' | 'trialing' | 'none';
}

export type LockSpreadMode = 'direct' | 'proportional' | 'least_ev_loss' | 'least_exploitable';

export interface LockOverrideInput {
	node?: number;
	line?: string;
	player?: Player;
	freqs?: number[];
	strategy?: number[];
}

export interface ExploitRequest {
	hero?: Player;
	locks: LockOverrideInput[];
	inspect_node?: number;
}

export interface ExploitNodeShift {
	node: number;
	line: string;
	street: Street;
	board: string[];
	pot: number;
	player: Player;
	actions: ActionView[];
	reach_mass: number;
	base_freqs: number[];
	br_freqs: number[];
	max_freq_delta: number;
}

export interface ExploitComboEntry {
	index: number;
	cards: string;
	reach: number;
	base_strategy: number[];
	br_strategy: number[];
}

export interface ExploitNodeDetail {
	node: number;
	line: string;
	street: Street;
	board: string[];
	pot: number;
	stacks: [number, number];
	player: Player;
	actions: ActionView[];
	base_freqs: number[];
	br_freqs: number[];
	max_freq_delta: number;
	combos: ExploitComboEntry[];
	grid: GridCellStrategy[];
	base_grid: GridCellStrategy[];
}

export interface ExploitResponse {
	hero: Player;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	equilibrium_ev: number;
	base_ev: number;
	br_ev: number;
	exploit_gain: number;
	exploit_gain_pct_of_pot: number;
	total_gain_vs_eq: number;
	total_gain_vs_eq_pct_of_pot: number;
	locked_nodes: number[];
	top_shifts: ExploitNodeShift[];
	inspected: ExploitNodeDetail | null;
	elapsed_ms: number;
}

export interface LockFitRequest {
	node: number;
	mode: LockSpreadMode;
	target_freqs: number[];
	combo_indices?: number[];
	locks?: LockOverrideInput[];
}

export interface LockFitResponse {
	node: number;
	line: string;
	player: Player;
	mode: LockSpreadMode;
	target_freqs: number[];
	achieved_freqs: number[];
	range_action_freqs: number[];
	strategy: number[];
	grid: GridCellStrategy[];
	immediate_ev_delta: number | null;
	opp_exploit_gain_chips: number | null;
	elapsed_ms: number;
}

export type DrillGrade = 'best' | 'good' | 'inaccuracy' | 'mistake' | 'blunder';

export interface DrillActionOption {
	index: number;
	action: ActionView;
	frequency: number;
	ev: number;
	ev_loss: number;
	ev_loss_pct_of_pot: number;
	grade: DrillGrade;
}

export interface DrillSpotView {
	node: NodeView;
	path: BreadcrumbStep[];
	hero: Player;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	combo_index: number;
	cards: string;
	hand_class: string;
	reach: number;
	ev_weight: number;
	ev: number;
	best_ev: number;
	best_action_index: number;
	ev_gap_pct_of_pot: number;
	is_close: boolean;
	equity: number | null;
	eqr: number | null;
	category: HandClassification;
	blocker: BlockerScore;
	range_action_freqs: number[];
	actions: DrillActionOption[];
	eligible_combos: number;
	seed: number;
}

// =============================================================================
// Aggregate Flop Reports (`P4.1` / `P4.2`)
// =============================================================================

export type ReportSubsetId = '25' | '47' | '95' | '184' | '1755' | 'custom';
export type SuitTexture = 'monotone' | 'two_tone' | 'rainbow';
export type PairingTexture = 'unpaired' | 'paired' | 'trips';
export type Connectedness = 'connected' | 'disconnected';
export type ReportStatus = 'queued' | 'running' | 'paused' | 'completed' | 'cancelled' | 'failed';
export type ReportFlopStatus = 'pending' | 'running' | 'completed' | 'failed';

export interface FlopTexture {
	high_card_rank: number;
	high_card: string;
	high_card_group: string;
	suit_texture: SuitTexture;
	pairing: PairingTexture;
	connectedness: Connectedness;
}

export interface WeightedFlop {
	flop: [number, number, number];
	board: string;
	weight: number;
	probability: number;
	texture: FlopTexture;
}

export interface SubsetMeta {
	id: Exclude<ReportSubsetId, 'custom'>;
	label: string;
	description: string;
	count: number;
	total_weight: number;
	measured_max_holdout_equity_err_pp: number;
	measured_holdout_ev_err_pct_pot: number;
	suit_distribution_pct: [number, number, number];
	pairing_distribution_pct: [number, number, number];
	connected_pct: number;
}

export interface SubsetsResponse {
	subsets: SubsetMeta[];
}

export interface ReportPreflightRequest {
	config: SolveConfig;
	subset: ReportSubsetId;
	custom_flops?: string[];
	storage?: StorageMode;
	save_solutions?: boolean;
	lines?: string[];
}

export interface ReportPreflightResponse {
	subset: string;
	total_flops: number;
	total_weight: number;
	metric: ConvergenceMetric;
	payoff_unit: PayoffUnit;
	storage: StorageMode;
	save_solutions: boolean;
	stats: TreeStats;
	admission_bytes: number;
	admission_bytes_f32: number;
	admission_bytes_i16: number;
	memory_budget_bytes: number;
	fits: boolean;
	verdict: 'fits' | 'fits_i16_only' | 'too_large';
	message: string;
	estimated_seconds_per_flop: number;
	estimated_total_seconds: number;
	estimated_disk_bytes: number;
	available_lines: string[];
	lines: string[];
}

export interface CreateReportRequest {
	config: SolveConfig;
	subset: ReportSubsetId;
	custom_flops?: string[];
	storage?: StorageMode;
	save_solutions?: boolean;
	lines?: string[];
	title?: string | null;
	notes?: string | null;
}

export interface PatchReportRequest {
	title?: string;
	notes?: string;
}

export interface ReportLiveProgress {
	flop_index: number | null;
	board: string | null;
	iteration: number | null;
	exploitability_pct_of_pot: number | null;
	completed_flops: number;
	failed_flops: number;
	total_flops: number;
	eta_seconds: number | null;
	summary: string;
}

export interface ReportSummary {
	id: string;
	title: string;
	notes: string;
	status: ReportStatus;
	subset_id: string;
	storage: StorageMode;
	payoff_unit: PayoffUnit;
	metric: ConvergenceMetric;
	save_solutions: boolean;
	lines: string[];
	total_flops: number;
	completed_flops: number;
	failed_flops: number;
	estimated_flop_bytes: number;
	estimated_total_seconds: number;
	elapsed_ms: number;
	eta_seconds: number | null;
	live: ReportLiveProgress | null;
	error: string | null;
	created_at: string;
	started_at: string | null;
	paused_at: string | null;
	finished_at: string | null;
	updated_at: string;
	events_url: string;
}

export interface ReportListResponse {
	items: ReportSummary[];
	total: number;
	limit: number;
	offset: number;
}

export interface ReportFlopSummary {
	flop_index: number;
	board: string;
	weight: number;
	high_card: string;
	suit_texture: SuitTexture;
	pairing: PairingTexture;
	connectedness: Connectedness;
	status: ReportFlopStatus;
	iterations: number;
	exploitability_chips: number | null;
	exploitability_pct_of_pot: number | null;
	wall_seconds: number | null;
	solution_id: string | null;
	error: string | null;
}

export interface ReportDetail extends ReportSummary {
	config: SolveConfig;
	flops: ReportFlopSummary[];
}

export interface AggregateActionSummary {
	code: string;
	label: string;
	kind: 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin' | string;
	percent: number | null;
	frequency: number;
}

export interface AggregateFlopRow {
	flop_index: number;
	board: string;
	weight: number;
	normalized_weight: number;
	reach_fraction: number;
	effective_weight: number;
	texture: FlopTexture;
	node_id: number;
	solution_id: string | null;
	iterations: number;
	exploitability_pct_of_pot: number;
	wall_seconds: number | null;
	actions: AggregateActionSummary[];
	oop_ev: number | null;
	ip_ev: number | null;
	oop_equity: number | null;
	ip_equity: number | null;
	oop_eqr: number | null;
	ip_eqr: number | null;
}

export interface AggregateGroupRow {
	key: string;
	label: string;
	flop_count: number;
	total_weight: number;
	weight_share: number;
	actions: AggregateActionSummary[];
	oop_ev: number | null;
	ip_ev: number | null;
	oop_equity: number | null;
	ip_equity: number | null;
	oop_eqr: number | null;
	ip_eqr: number | null;
}

export interface AggregateHandClassRow {
	cell: number;
	row: number;
	col: number;
	label: string;
	flop_count: number;
	weight_mass: number;
	ev: number | null;
	equity: number | null;
	eqr: number | null;
	action_freqs: number[];
}

export interface AggregateReportView {
	line: string;
	player: Player;
	payoff_unit: PayoffUnit;
	pot: number;
	completed_flops: number;
	completed_weight: number;
	total_subset_weight: number;
	coverage_pct: number;
	avg_exploitability_pct_of_pot: number;
	actions: AggregateActionSummary[];
	oop_ev: number | null;
	ip_ev: number | null;
	oop_equity: number | null;
	ip_equity: number | null;
	oop_eqr: number | null;
	ip_eqr: number | null;
	flops: AggregateFlopRow[];
	by_high_card: AggregateGroupRow[];
	by_suit_texture: AggregateGroupRow[];
	by_pairing: AggregateGroupRow[];
	by_connectedness: AggregateGroupRow[];
	by_hand_class: AggregateHandClassRow[];
}

export type ReportEvent =
	| {
			type: 'snapshot';
			status: ReportStatus;
			completed_flops: number;
			failed_flops: number;
			total_flops: number;
			elapsed_ms: number;
			live: ReportLiveProgress | null;
	  }
	| {
			type: 'started';
			started_at: string;
	  }
	| {
			type: 'flop_started';
			flop_index: number;
			board: string;
			completed_flops: number;
			total_flops: number;
			eta_seconds: number | null;
			summary: string;
	  }
	| {
			type: 'flop_progress';
			flop_index: number;
			board: string;
			iteration: number;
			exploitability_pct_of_pot: number;
			completed_flops: number;
			total_flops: number;
			eta_seconds: number | null;
			summary: string;
	  }
	| {
			type: 'flop_completed';
			flop_index: number;
			board: string;
			completed_flops: number;
			total_flops: number;
			iterations: number;
			exploitability_pct_of_pot: number;
			wall_seconds: number;
			solution_id: string | null;
			eta_seconds: number | null;
			summary: string;
	  }
	| {
			type: 'flop_failed';
			flop_index: number;
			board: string;
			error: string;
			completed_flops: number;
			failed_flops: number;
			total_flops: number;
	  }
	| {
			type: 'paused';
			paused_at: string;
			completed_flops: number;
			total_flops: number;
	  }
	| {
			type: 'resumed';
			resumed_at: string;
			completed_flops: number;
			total_flops: number;
	  }
	| {
			type: 'completed';
			finished_at: string;
			completed_flops: number;
			failed_flops: number;
			total_flops: number;
			elapsed_ms: number;
	  }
	| {
			type: 'cancelled';
			finished_at: string;
			completed_flops: number;
			total_flops: number;
	  }
	| {
			type: 'failed';
			error: string;
			finished_at: string;
	  };
