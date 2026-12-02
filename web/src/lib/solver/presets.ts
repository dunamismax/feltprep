/**
 * Curated Preflop Range Preset Library for the FeltPrep Studio Range Editor (P3.1).
 *
 * Covers 6-Max Cash (50bb / 100bb / 200bb), Heads-Up Cash (50bb / 100bb / 200bb),
 * and MTT (20bb / 40bb / 60bb) matchups organized by format, stack depth, position,
 * and pot type. Every range uses canonical PioSOLVER / Equilab syntax validated
 * against `parseRangePreview` in `presets.spec.ts`.
 *
 * These are transparent study starting-range approximations, not claimed solutions
 * of a full multi-way preflop game.
 */

export type PresetFormat = '6max-cash' | 'hu-cash' | 'mtt';
export type PresetPotType = 'srp' | '3bp' | '4bp' | 'bvb' | 'limp';

export interface PreflopPreset {
	id: string;
	label: string;
	format: PresetFormat;
	stackBb: number;
	potType: PresetPotType;
	oopPosition: string;
	ipPosition: string;
	startingPot: number;
	effectiveStack: number;
	description: string;
	oopRange: string;
	ipRange: string;
	tags: readonly string[];
}

export const FORMAT_LABELS: Record<PresetFormat, string> = {
	'6max-cash': '6-Max Cash',
	'hu-cash': 'HU Cash',
	mtt: 'MTT'
};

export const POT_TYPE_LABELS: Record<PresetPotType, string> = {
	srp: 'SRP',
	'3bp': '3-Bet Pot',
	'4bp': '4-Bet Pot',
	bvb: 'Blind vs Blind',
	limp: 'Limped'
};

export const PREFLOP_PRESETS: readonly PreflopPreset[] = [
	// =========================================================================
	// 6-Max Cash · 100bb
	// =========================================================================
	{
		id: '6max-100bb-btn-bb-srp',
		label: 'BTN vs BB · SRP',
		format: '6max-cash',
		stackBb: 100,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.5,
		effectiveStack: 97.5,
		description: 'BTN opens 2.5bb, BB calls. Wide linear button vs capped big blind defense.',
		oopRange:
			'JJ-22,AQs-A2s,KQs-K2s,QJs-Q4s,JTs-J6s,T9s-T6s,98s-96s,87s-85s,76s-75s,65s-64s,54s,53s,43s,AQo-A7o,A5o-A4o,KQo-K9o,QJo-Q9o,JTo-J9o,T9o,98o',
		ipRange: '22+,A2s+,K2s+,Q2s+,J4s+,T6s+,96s+,85s+,75s+,64s+,54s,A3o+,K8o+,Q9o+,J9o+,T9o,98o',
		tags: ['btn', 'bb', 'srp', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-co-bb-srp',
		label: 'CO vs BB · SRP',
		format: '6max-cash',
		stackBb: 100,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'CO',
		startingPot: 5.5,
		effectiveStack: 97.5,
		description: 'CO opens 2.5bb, BB calls. Medium-wide cutoff open vs big blind flat.',
		oopRange:
			'JJ-22,AJs-A2s,KQs-K4s,QJs-Q6s,JTs-J7s,T9s-T7s,98s-96s,87s-86s,76s-75s,65s,54s,AJo-A9o,KQo-KTo,QJo-QTo,JTo,T9o',
		ipRange: '22+,A2s+,K5s+,Q7s+,J8s+,T8s+,97s+,87s,76s,65s,54s,A9o+,KTo+,QTo+,JTo',
		tags: ['co', 'bb', 'srp', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-hj-bb-srp',
		label: 'HJ vs BB · SRP',
		format: '6max-cash',
		stackBb: 100,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'HJ',
		startingPot: 5.5,
		effectiveStack: 97.5,
		description: 'HJ opens 2.5bb, BB calls. Tighter middle-position range vs BB defense.',
		oopRange:
			'TT-22,AJs-A2s,KQs-K5s,QJs-Q7s,JTs-J8s,T9s-T8s,98s-97s,87s-86s,76s,65s,54s,AJo-ATo,KQo-KTo,QJo,JTo',
		ipRange: '33+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,76s,65s,ATo+,KJo+,QJo',
		tags: ['hj', 'mp', 'bb', 'srp', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-utg-bb-srp',
		label: 'UTG vs BB · SRP',
		format: '6max-cash',
		stackBb: 100,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'UTG',
		startingPot: 5.5,
		effectiveStack: 97.5,
		description: 'UTG opens 2.5bb, BB defends. Strong tight under-the-gun range vs BB flat.',
		oopRange:
			'TT-22,AJs-A2s,KQs-K6s,QJs-Q8s,JTs-J8s,T9s-T8s,98s-97s,87s-86s,76s,65s,54s,AJo-ATo,KQo-KJo,QJo',
		ipRange: '55+,A2s+,K9s+,QTs+,JTs,T9s,98s,87s,76s,AJo+,KQo',
		tags: ['utg', 'lj', 'bb', 'srp', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-sb-bb-bvb',
		label: 'SB vs BB · Blind vs Blind',
		format: '6max-cash',
		stackBb: 100,
		potType: 'bvb',
		oopPosition: 'SB',
		ipPosition: 'BB',
		startingPot: 6.0,
		effectiveStack: 97.0,
		description: 'SB opens 3bb, BB calls in position. Wide blind-versus-blind confrontation.',
		oopRange: '22+,A2s+,K2s+,Q4s+,J6s+,T6s+,96s+,85s+,75s+,64s+,54s,A2o+,K7o+,Q9o+,J9o+,T9o,98o',
		ipRange:
			'99-22,AJs-A2s,KJs-K2s,Q2s+,J4s+,T5s+,95s+,85s+,74s+,63s+,53s+,43s,AJo-A2o,K8o+,Q9o+,J9o+,T8o+,98o,87o',
		tags: ['sb', 'bb', 'bvb', 'srp', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-co-btn-3bp',
		label: 'CO vs BTN · 3-Bet Pot',
		format: '6max-cash',
		stackBb: 100,
		potType: '3bp',
		oopPosition: 'CO',
		ipPosition: 'BTN',
		startingPot: 17.5,
		effectiveStack: 92.0,
		description: 'CO opens 2.5bb, BTN 3-bets to 8bb, CO calls out of position.',
		oopRange: 'JJ-66,AQs-ATs,KQs-KTs,QJs-QTs,JTs,T9s,98s,87s,AQo,KQo:0.5',
		ipRange: 'TT+,ATs+,A5s-A4s,KTs+,QTs+,JTs,T9s:0.5,98s:0.5,76s:0.5,65s:0.5,AQo+,AJo:0.5,KQo',
		tags: ['co', 'btn', '3bp', '3-bet', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-btn-bb-3bp',
		label: 'BB vs BTN · 3-Bet Pot',
		format: '6max-cash',
		stackBb: 100,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 22.5,
		effectiveStack: 89.0,
		description: 'BTN opens 2.5bb, BB 3-bets to 11bb, BTN calls in position.',
		oopRange: '88+,A9s+,A5s-A4s,K9s+,QTs+,J9s+,T9s,98s,87s:0.5,76s:0.5,65s:0.5,AJo+,KQo',
		ipRange: 'JJ-55,AQs-A2s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,AQo-ATo,KQo-KJo,QJo',
		tags: ['bb', 'btn', '3bp', '3-bet', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-sb-bb-3bp',
		label: 'SB vs BB · 3-Bet Pot',
		format: '6max-cash',
		stackBb: 100,
		potType: '3bp',
		oopPosition: 'SB',
		ipPosition: 'BB',
		startingPot: 20.0,
		effectiveStack: 90.0,
		description: 'SB opens 3bb, BB 3-bets to 10bb, SB calls out of position.',
		oopRange: 'JJ-55,AQs-A8s,A5s-A4s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-AJo,KQo',
		ipRange: '99+,ATs+,A5s-A2s,KTs+,QTs+,J9s+,T8s+,97s+,87s:0.5,76s:0.5,AJo+,KQo,KJo:0.5',
		tags: ['sb', 'bb', 'bvb', '3bp', '3-bet', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-utg-btn-3bp',
		label: 'UTG vs BTN · 3-Bet Pot',
		format: '6max-cash',
		stackBb: 100,
		potType: '3bp',
		oopPosition: 'UTG',
		ipPosition: 'BTN',
		startingPot: 17.5,
		effectiveStack: 92.0,
		description: 'UTG opens 2.5bb, BTN 3-bets to 8bb, UTG calls with a tight condensed range.',
		oopRange: 'QQ-77,AQs-ATs,KQs-KJs,QJs,JTs,T9s:0.5,AQo',
		ipRange: 'JJ+,AJs+,A5s-A4s,KQs-KJs,QJs,JTs:0.5,T9s:0.5,76s:0.5,AKo,AQo:0.5',
		tags: ['utg', 'btn', '3bp', '3-bet', '100bb', '6max', 'cash']
	},
	{
		id: '6max-100bb-co-btn-4bp',
		label: 'CO vs BTN · 4-Bet Pot',
		format: '6max-cash',
		stackBb: 100,
		potType: '4bp',
		oopPosition: 'CO',
		ipPosition: 'BTN',
		startingPot: 45.5,
		effectiveStack: 78.0,
		description: 'CO opens, BTN 3-bets, CO 4-bets to 22bb, BTN calls in position (low SPR).',
		oopRange: 'QQ+,AKs,AQs:0.5,A5s,A4s:0.5,KQs:0.5,AKo',
		ipRange: 'QQ-TT,AKs-AJs,KQs,QJs:0.5,JTs:0.5,AKo,AQo:0.5',
		tags: ['co', 'btn', '4bp', '4-bet', '100bb', '6max', 'cash']
	},

	// =========================================================================
	// 6-Max Cash · 50bb
	// =========================================================================
	{
		id: '6max-50bb-btn-bb-srp',
		label: 'BTN vs BB · 50bb SRP',
		format: '6max-cash',
		stackBb: 50,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.0,
		effectiveStack: 47.5,
		description: 'Short-stack 50bb cash: BTN min-opens 2.25bb, BB calls with higher SPR value.',
		oopRange:
			'TT-22,AJs-A2s,KQs-K3s,QJs-Q5s,JTs-J7s,T9s-T7s,98s-96s,87s-86s,76s,65s,54s,AJo-A7o,KQo-K9o,QJo-Q9o,JTo-J9o,T9o',
		ipRange: '22+,A2s+,K2s+,Q4s+,J6s+,T7s+,97s+,86s+,75s+,65s,54s,A5o+,K9o+,Q9o+,JTo,T9o',
		tags: ['btn', 'bb', 'srp', '50bb', '6max', 'cash']
	},
	{
		id: '6max-50bb-co-bb-srp',
		label: 'CO vs BB · 50bb SRP',
		format: '6max-cash',
		stackBb: 50,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'CO',
		startingPot: 5.0,
		effectiveStack: 47.5,
		description: '50bb cash: CO opens 2.25bb, BB defends tighter suited connectors & broadways.',
		oopRange:
			'TT-22,AJs-A2s,KQs-K5s,QJs-Q7s,JTs-J8s,T9s-T8s,98s-97s,87s,76s,65s,54s,AJo-A9o,KQo-KTo,QJo-QTo,JTo',
		ipRange: '33+,A2s+,K6s+,Q8s+,J8s+,T8s+,98s,87s,76s,65s,ATo+,KTo+,QJo,JTo',
		tags: ['co', 'bb', 'srp', '50bb', '6max', 'cash']
	},
	{
		id: '6max-50bb-btn-bb-3bp',
		label: 'BB vs BTN · 50bb 3-Bet Pot',
		format: '6max-cash',
		stackBb: 50,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 16.5,
		effectiveStack: 42.0,
		description: '50bb cash: BTN opens, BB 3-bets to 8bb, BTN calls with ~2.5 SPR.',
		oopRange: '88+,ATs+,A5s-A4s,KTs+,QTs+,JTs,T9s:0.5,AQo+,AJo:0.5,KQo',
		ipRange: 'JJ-66,AQs-A8s,A5s,KQs-KTs,QJs-QTs,JTs,T9s,98s,AQo-AJo,KQo',
		tags: ['bb', 'btn', '3bp', '3-bet', '50bb', '6max', 'cash']
	},

	// =========================================================================
	// 6-Max Cash · 200bb
	// =========================================================================
	{
		id: '6max-200bb-btn-bb-srp',
		label: 'BTN vs BB · 200bb Deep SRP',
		format: '6max-cash',
		stackBb: 200,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.5,
		effectiveStack: 197.5,
		description:
			'Deep 200bb cash: BTN opens 2.5bb, BB calls with stronger implied-odds suited hands.',
		oopRange:
			'JJ-22,AQs-A2s,KQs-K2s,QJs-Q2s,JTs-J5s,T9s-T5s,98s-95s,87s-85s,76s-74s,65s-64s,54s-53s,43s,AQo-A8o,KQo-K9o,QJo-QTo,JTo,T9o',
		ipRange:
			'22+,A2s+,K2s+,Q2s+,J3s+,T5s+,95s+,85s+,74s+,64s+,53s+,43s,A4o+,K8o+,Q9o+,J9o+,T9o,98o',
		tags: ['btn', 'bb', 'srp', '200bb', 'deep', '6max', 'cash']
	},
	{
		id: '6max-200bb-co-btn-3bp',
		label: 'CO vs BTN · 200bb Deep 3-Bet Pot',
		format: '6max-cash',
		stackBb: 200,
		potType: '3bp',
		oopPosition: 'CO',
		ipPosition: 'BTN',
		startingPot: 20.5,
		effectiveStack: 190.5,
		description:
			'Deep 200bb: CO opens 2.5bb, BTN 3-bets to 9.5bb, CO defends more suited connectors & pairs.',
		oopRange: 'QQ-44,AQs-A9s,A5s-A4s,KQs-KTs,QJs-QTs,JTs,T9s,98s,87s,76s,65s,AQo,KQo:0.5',
		ipRange: '99+,ATs+,A5s-A2s,KTs+,QTs+,J9s+,T9s,98s,87s,76s,65s,54s:0.5,AQo+,KQo',
		tags: ['co', 'btn', '3bp', '3-bet', '200bb', 'deep', '6max', 'cash']
	},
	{
		id: '6max-200bb-btn-bb-3bp',
		label: 'BB vs BTN · 200bb Deep 3-Bet Pot',
		format: '6max-cash',
		stackBb: 200,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 26.5,
		effectiveStack: 187.0,
		description:
			'Deep 200bb: BTN opens 2.5bb, BB 3-bets large to 13bb, BTN calls deep in position.',
		oopRange: '77+,A8s+,A5s-A2s,K9s+,Q9s+,J9s+,T8s+,98s,87s,76s,65s,54s:0.5,AJo+,KQo',
		ipRange:
			'QQ-22,AQs-A2s,KQs-K7s,QJs-Q8s,JTs-J8s,T9s-T8s,98s-97s,87s-86s,76s,65s,54s,AQo-ATo,KQo-KJo,QJo',
		tags: ['bb', 'btn', '3bp', '3-bet', '200bb', 'deep', '6max', 'cash']
	},

	// =========================================================================
	// Heads-Up Cash · 50bb / 100bb / 200bb
	// =========================================================================
	{
		id: 'hu-100bb-btn-bb-srp',
		label: 'HU BTN vs BB · 100bb SRP',
		format: 'hu-cash',
		stackBb: 100,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.0,
		effectiveStack: 97.5,
		description: 'Heads-up 100bb cash: BTN raises 2.5bb (~80% VPIP), BB defends wide.',
		oopRange:
			'88-22,A9s-A2s,KTs-K2s,Q2s+,J2s+,T2s+,94s+,84s+,73s+,63s+,52s+,42s+,32s,ATo-A2o,KTo-K2o,Q5o+,J7o+,T7o+,96o+,86o+,75o+,65o,54o',
		ipRange:
			'22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,83s+,73s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J4o+,T6o+,96o+,86o+,75o+,65o,54o',
		tags: ['hu', 'heads-up', 'btn', 'bb', 'srp', '100bb', 'cash']
	},
	{
		id: 'hu-100bb-btn-bb-3bp',
		label: 'HU BB vs BTN · 100bb 3-Bet Pot',
		format: 'hu-cash',
		stackBb: 100,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 20.0,
		effectiveStack: 90.0,
		description: 'Heads-up 100bb: BTN opens 2.5bb, BB 3-bets polarized to 10bb, BTN calls wide.',
		oopRange:
			'77+,A8s+,A5s-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,75s+,64s+,54s,ATo+,KJo+,QJo,A6o-A4o:0.5',
		ipRange:
			'TT-22,AJs-A2s,KQs-K4s,QJs-Q6s,JTs-J7s,T9s-T7s,98s-96s,87s-85s,76s-75s,65s,54s,AQo-A8o,KQo-K9o,QJo-Q9o,JTo-J9o,T9o,98o',
		tags: ['hu', 'heads-up', 'bb', 'btn', '3bp', '3-bet', '100bb', 'cash']
	},
	{
		id: 'hu-50bb-btn-bb-srp',
		label: 'HU BTN vs BB · 50bb SRP',
		format: 'hu-cash',
		stackBb: 50,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 4.0,
		effectiveStack: 48.0,
		description: 'Heads-up 50bb cash: BTN min-raises 2bb, BB calls wide.',
		oopRange:
			'77-22,A8s-A2s,K9s-K2s,Q2s+,J2s+,T3s+,94s+,84s+,74s+,63s+,53s+,43s,A9o-A2o,K9o-K2o,Q4o+,J6o+,T6o+,96o+,86o+,76o,65o',
		ipRange:
			'22+,A2s+,K2s+,Q2s+,J2s+,T2s+,93s+,84s+,73s+,63s+,52s+,43s,A2o+,K2o+,Q3o+,J5o+,T6o+,96o+,86o+,76o,65o',
		tags: ['hu', 'heads-up', 'btn', 'bb', 'srp', '50bb', 'cash']
	},
	{
		id: 'hu-200bb-btn-bb-srp',
		label: 'HU BTN vs BB · 200bb Deep SRP',
		format: 'hu-cash',
		stackBb: 200,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.0,
		effectiveStack: 197.5,
		description: 'Deep 200bb heads-up cash: ultra-wide BTN open vs deep-stacked BB defend.',
		oopRange:
			'88-22,A9s-A2s,KTs-K2s,Q2s+,J2s+,T2s+,92s+,83s+,73s+,62s+,52s+,42s+,32s,ATo-A2o,KTo-K2o,Q4o+,J6o+,T6o+,96o+,85o+,75o+,64o+,54o',
		ipRange:
			'22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J3o+,T5o+,95o+,85o+,75o+,64o+,54o',
		tags: ['hu', 'heads-up', 'btn', 'bb', 'srp', '200bb', 'deep', 'cash']
	},

	// =========================================================================
	// MTT · 20bb / 40bb / 60bb (with 1bb BB ante)
	// =========================================================================
	{
		id: 'mtt-20bb-btn-bb-srp',
		label: 'MTT 20bb · BTN vs BB SRP',
		format: 'mtt',
		stackBb: 20,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.5,
		effectiveStack: 18.0,
		description:
			'20bb MTT with 1bb ante: BTN min-raises 2bb, BB defends ultra-wide getting great odds.',
		oopRange:
			'77-22,A9s-A2s,KTs-K2s,Q2s+,J2s+,T2s+,93s+,83s+,73s+,62s+,52s+,42s+,32s,A9o-A2o,K9o-K2o,Q4o+,J6o+,T6o+,96o+,86o+,75o+,65o,54o',
		ipRange: '22+,A2s+,K2s+,Q2s+,J4s+,T6s+,96s+,86s+,75s+,65s,54s,A2o+,K7o+,Q8o+,J8o+,T8o+,98o',
		tags: ['mtt', 'tournament', '20bb', 'short', 'btn', 'bb', 'srp']
	},
	{
		id: 'mtt-20bb-sb-bb-limp',
		label: 'MTT 20bb · SB vs BB Limped Pot',
		format: 'mtt',
		stackBb: 20,
		potType: 'limp',
		oopPosition: 'SB',
		ipPosition: 'BB',
		startingPot: 3.0,
		effectiveStack: 19.0,
		description:
			'20bb MTT with ante: SB completes (limps) with trapped premiums + weak hands, BB checks back.',
		oopRange:
			'AA,KK:0.5,66-22,A6s-A2s,K8s-K2s,Q8s-Q2s,J8s-J2s,T7s-T2s,97s-92s,86s-82s,75s-72s,64s-62s,53s-52s,42s+,32s,A7o-A2o,K8o-K2o,Q8o-Q2o,J8o-J4o,T8o-T5o,97o-95o,87o-85o,76o-75o,65o,54o',
		ipRange:
			'55-22,A5s-A2s,K7s-K2s,Q7s-Q2s,J7s-J2s,T6s-T2s,96s-92s,85s-82s,74s-72s,63s-62s,52s+,42s+,32s,A7o-A2o,K8o-K2o,Q8o-Q2o,J8o-J2o,T8o-T2o,97o-92o,87o-82o,76o-72o,65o-62o,54o-52o,43o-42o,32o',
		tags: ['mtt', 'tournament', '20bb', 'sb', 'bb', 'bvb', 'limp']
	},
	{
		id: 'mtt-40bb-btn-bb-srp',
		label: 'MTT 40bb · BTN vs BB SRP',
		format: 'mtt',
		stackBb: 40,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 5.5,
		effectiveStack: 38.0,
		description:
			'40bb MTT with ante: BTN min-raises 2bb, BB defends wide with pairs, suited, and offsuit broadways.',
		oopRange:
			'99-22,ATs-A2s,KJs-K2s,Q2s+,J2s+,T3s+,94s+,84s+,74s+,63s+,53s+,43s,AJo-A2o,KQo-K4o,QJo-Q6o,JTo-J7o,T9o-T7o,98o-97o,87o,76o',
		ipRange: '22+,A2s+,K2s+,Q2s+,J3s+,T5s+,95s+,85s+,75s+,64s+,54s,A2o+,K6o+,Q8o+,J8o+,T8o+,98o',
		tags: ['mtt', 'tournament', '40bb', 'btn', 'bb', 'srp']
	},
	{
		id: 'mtt-40bb-co-bb-srp',
		label: 'MTT 40bb · CO vs BB SRP',
		format: 'mtt',
		stackBb: 40,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'CO',
		startingPot: 5.5,
		effectiveStack: 38.0,
		description: '40bb MTT with ante: CO min-opens 2bb, BB defends wide in ante pot.',
		oopRange:
			'99-22,AJs-A2s,KQs-K2s,QJs-Q3s,JTs-J5s,T9s-T6s,98s-95s,87s-85s,76s-74s,65s-64s,54s,53s,43s,AJo-A5o,KQo-K8o,QJo-Q8o,JTo-J8o,T9o-T8o,98o',
		ipRange: '22+,A2s+,K3s+,Q6s+,J7s+,T7s+,97s+,86s+,76s,65s,54s,A7o+,K9o+,QTo+,JTo',
		tags: ['mtt', 'tournament', '40bb', 'co', 'bb', 'srp']
	},
	{
		id: 'mtt-40bb-btn-bb-3bp',
		label: 'MTT 40bb · BB vs BTN 3-Bet Pot',
		format: 'mtt',
		stackBb: 40,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 15.5,
		effectiveStack: 33.0,
		description: '40bb MTT: BTN opens 2bb, BB 3-bets to 7bb, BTN calls with ~2.1 SPR.',
		oopRange: '88+,ATs+,A5s-A3s,K9s+,QTs+,JTs,T9s:0.5,98s:0.5,AJo+,KQo',
		ipRange: 'JJ-55,AQs-A4s,KQs-K8s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,65s,AQo-ATo,KQo-KJo,QJo',
		tags: ['mtt', 'tournament', '40bb', 'bb', 'btn', '3bp', '3-bet']
	},
	{
		id: 'mtt-60bb-hj-bb-srp',
		label: 'MTT 60bb · HJ vs BB SRP',
		format: 'mtt',
		stackBb: 60,
		potType: 'srp',
		oopPosition: 'BB',
		ipPosition: 'HJ',
		startingPot: 5.5,
		effectiveStack: 58.0,
		description: '60bb MTT with ante: HJ opens 2bb, BB defends wide vs small raise.',
		oopRange:
			'TT-22,AJs-A2s,KQs-K3s,QJs-Q5s,JTs-J7s,T9s-T7s,98s-96s,87s-85s,76s-75s,65s-64s,54s,AJo-A8o,KQo-K9o,QJo-Q9o,JTo-J9o,T9o',
		ipRange: '22+,A2s+,K6s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,54s,A9o+,KTo+,QJo,JTo',
		tags: ['mtt', 'tournament', '60bb', 'hj', 'bb', 'srp']
	},
	{
		id: 'mtt-60bb-btn-bb-3bp',
		label: 'MTT 60bb · BB vs BTN 3-Bet Pot',
		format: 'mtt',
		stackBb: 60,
		potType: '3bp',
		oopPosition: 'BB',
		ipPosition: 'BTN',
		startingPot: 19.5,
		effectiveStack: 51.0,
		description: '60bb MTT: BTN opens 2bb, BB 3-bets to 9bb, BTN defends in position.',
		oopRange: '88+,A9s+,A5s-A3s,K9s+,Q9s+,J9s+,T9s,98s,87s:0.5,76s:0.5,AJo+,KQo',
		ipRange:
			'JJ-44,AQs-A2s,KQs-K8s,QJs-Q8s,JTs-J8s,T9s-T8s,98s,87s,76s,65s,54s,AQo-ATo,KQo-KJo,QJo',
		tags: ['mtt', 'tournament', '60bb', 'bb', 'btn', '3bp', '3-bet']
	}
];

export interface PresetFilterOptions {
	query?: string;
	format?: PresetFormat | 'all';
	stackBand?: 'all' | '20-40' | '50-60' | '100' | '200';
	potType?: PresetPotType | 'all';
}

export function filterPreflopPresets(
	presets: readonly PreflopPreset[],
	opts: PresetFilterOptions
): PreflopPreset[] {
	const q = (opts.query ?? '').trim().toLowerCase();
	const tokens = q ? q.split(/\s+/).filter(Boolean) : [];

	return presets.filter((p) => {
		if (opts.format && opts.format !== 'all' && p.format !== opts.format) return false;
		if (opts.potType && opts.potType !== 'all' && p.potType !== opts.potType) return false;
		if (opts.stackBand && opts.stackBand !== 'all') {
			if (opts.stackBand === '20-40' && !(p.stackBb >= 20 && p.stackBb <= 40)) return false;
			if (opts.stackBand === '50-60' && !(p.stackBb >= 50 && p.stackBb <= 60)) return false;
			if (opts.stackBand === '100' && p.stackBb !== 100) return false;
			if (opts.stackBand === '200' && p.stackBb !== 200) return false;
		}
		if (tokens.length > 0) {
			const haystack = [
				p.label,
				p.description,
				FORMAT_LABELS[p.format],
				POT_TYPE_LABELS[p.potType],
				`${p.stackBb}bb`,
				p.oopPosition,
				p.ipPosition,
				...p.tags
			]
				.join(' ')
				.toLowerCase();
			for (const tok of tokens) {
				if (!haystack.includes(tok)) return false;
			}
		}
		return true;
	});
}
