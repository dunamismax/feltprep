#!/usr/bin/env node
/**
 * Code-drawn SVG generator for FeltPrep's 4-color playing card deck and studio icons.
 * Run via `pnpm art`. Never edit generated SVGs under `web/static/art/` by hand.
 */

import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(__dirname, '../..');
const CARDS_DIR = resolve(WEB_ROOT, 'static/art/cards');
const ICONS_DIR = resolve(WEB_ROOT, 'static/art/icons');
const MANIFEST_PATH = resolve(WEB_ROOT, 'src/lib/art/manifest.ts');
const FAVICON_PATH = resolve(WEB_ROOT, 'static/favicon.svg');

const CARD_FACE = '#fffdf7';
const CARD_BORDER = '#d6cfc2';

const RANKS = ['A', 'K', 'Q', 'J', 'T', '9', '8', '7', '6', '5', '4', '3', '2'];

const SUITS = [
	{ code: 's', name: 'spades', color: '#1a1d22' },
	{ code: 'h', name: 'hearts', color: '#b4231b' },
	{ code: 'd', name: 'diamonds', color: '#1a58ad' },
	{ code: 'c', name: 'clubs', color: '#19703a' }
];

function suitPipPath(suitCode) {
	switch (suitCode) {
		case 's':
			// Classic geometric spade centered around (0, 0) in a 24x24 box (-12..12)
			return 'M0 -10.5 C3.5 -5.8 9.2 -2.0 9.2 2.4 C9.2 5.7 6.7 7.8 3.8 7.8 C2.2 7.8 1.0 7.1 0.4 6.2 L1.8 10.5 L-1.8 10.5 L-0.4 6.2 C-1.0 7.1 -2.2 7.8 -3.8 7.8 C-6.7 7.8 -9.2 5.7 -9.2 2.4 C-9.2 -2.0 -3.5 -5.8 0 -10.5 Z';
		case 'h':
			// Crisp geometric heart
			return 'M0 10.2 C-4.8 6.0 -9.6 2.2 -9.6 -2.6 C-9.6 -6.2 -7.0 -8.8 -3.9 -8.8 C-1.9 -8.8 -0.6 -7.7 0 -6.3 C0.6 -7.7 1.9 -8.8 3.9 -8.8 C7.0 -8.8 9.6 -6.2 9.6 -2.6 C9.6 2.2 4.8 6.0 0 10.2 Z';
		case 'd':
			// Sharp studio diamond
			return 'M0 -10.6 L8.6 0 L0 10.6 L-8.6 0 Z';
		case 'c':
			// Balanced 3-lobe club
			return 'M0 -9.6 C2.7 -9.6 4.8 -7.5 4.8 -4.8 C4.8 -3.6 4.3 -2.5 3.6 -1.7 C4.2 -1.9 4.8 -2.0 5.4 -2.0 C8.0 -2.0 10.0 0.1 10.0 2.6 C10.0 5.2 8.0 7.2 5.4 7.2 C3.4 7.2 1.7 6.0 1.0 4.3 L2.1 10.4 L-2.1 10.4 L-1.0 4.3 C-1.7 6.0 -3.4 7.2 -5.4 7.2 C-8.0 7.2 -10.0 5.2 -10.0 2.6 C-10.0 0.1 -8.0 -2.0 -5.4 -2.0 C-4.8 -2.0 -4.2 -1.9 -3.6 -1.7 C-4.3 -2.5 -4.8 -3.6 -4.8 -4.8 C-4.8 -7.5 -2.7 -9.6 0 -9.6 Z';
		default:
			throw new Error(`Unknown suit ${suitCode}`);
	}
}

function rankDisplay(rank) {
	return rank === 'T' ? '10' : rank;
}

function renderCardSvg(rank, suit) {
	const label = rankDisplay(rank);
	const pip = suitPipPath(suit.code);
	const fontSize = label === '10' ? 16 : 19;
	const labelX = label === '10' ? 13 : 12;

	return [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 90" width="64" height="90" role="img" aria-label="${label} of ${suit.name}">`,
		`  <rect x="1" y="1" width="62" height="88" rx="7" fill="${CARD_FACE}" stroke="${CARD_BORDER}" stroke-width="1.5"/>`,
		`  <text x="${labelX}" y="21" text-anchor="middle" font-family="ui-sans-serif, system-ui, -apple-system, sans-serif" font-size="${fontSize}" font-weight="800" letter-spacing="-0.6" fill="${suit.color}">${label}</text>`,
		`  <g transform="translate(12 31) scale(0.55)">`,
		`    <path d="${pip}" fill="${suit.color}"/>`,
		`  </g>`,
		`  <g transform="translate(36 56) scale(1.65)">`,
		`    <path d="${pip}" fill="${suit.color}"/>`,
		`  </g>`,
		`</svg>`,
		''
	].join('\n');
}

function renderCardBackSvg() {
	return [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 90" width="64" height="90" role="img" aria-label="Playing card back">`,
		`  <rect x="1" y="1" width="62" height="88" rx="7" fill="#12171f" stroke="#3b4b61" stroke-width="1.5"/>`,
		`  <rect x="6" y="6" width="52" height="78" rx="4" fill="#19212c" stroke="#10b981" stroke-width="1"/>`,
		`  <path d="M32 22 L46 45 L32 68 L18 45 Z" fill="none" stroke="#10b981" stroke-width="1.5"/>`,
		`  <path d="M32 32 L40 45 L32 58 L24 45 Z" fill="#10b981" fill-opacity="0.22" stroke="#6ee7b7" stroke-width="1"/>`,
		`</svg>`,
		''
	].join('\n');
}

const ICONS = {
	logo: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32" fill="none">`,
		`  <rect x="1.5" y="1.5" width="29" height="29" rx="7" fill="#12171f" stroke="#10b981" stroke-width="2"/>`,
		`  <path d="M16 6.5 L24 16 L16 25.5 L8 16 Z" fill="#10b981" fill-opacity="0.2" stroke="#6ee7b7" stroke-width="1.8"/>`,
		`  <circle cx="16" cy="16" r="2.6" fill="#f3f5f8"/>`,
		`</svg>`
	].join('\n'),
	lock: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <rect x="4" y="11" width="16" height="10" rx="2"/>`,
		`  <path d="M8 11 V7 a4 4 0 0 1 8 0 v4"/>`,
		`</svg>`
	].join('\n'),
	unlock: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <rect x="4" y="11" width="16" height="10" rx="2"/>`,
		`  <path d="M8 11 V7 a4 4 0 0 1 7.6 -1.6"/>`,
		`</svg>`
	].join('\n'),
	play: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="#f3f5f8">`,
		`  <path d="M7 5 L19 12 L7 19 Z"/>`,
		`</svg>`
	].join('\n'),
	stop: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="#f3f5f8">`,
		`  <rect x="6" y="6" width="12" height="12" rx="2"/>`,
		`</svg>`
	].join('\n'),
	compare: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <rect x="3" y="4" width="7" height="16" rx="1.5"/>`,
		`  <rect x="14" y="4" width="7" height="16" rx="1.5"/>`,
		`</svg>`
	].join('\n'),
	chart: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <path d="M4 19 H20"/>`,
		`  <path d="M6 15 L10 10 L14 13 L19 6"/>`,
		`</svg>`
	].join('\n'),
	trainer: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <circle cx="12" cy="12" r="9"/>`,
		`  <circle cx="12" cy="12" r="4"/>`,
		`  <circle cx="12" cy="12" r="1.2" fill="#f3f5f8"/>`,
		`</svg>`
	].join('\n'),
	download: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <path d="M12 4 V15"/>`,
		`  <path d="M7 11 L12 16 L17 11"/>`,
		`  <path d="M5 19 H19"/>`,
		`</svg>`
	].join('\n'),
	upload: [
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#f3f5f8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">`,
		`  <path d="M12 16 V5"/>`,
		`  <path d="M7 9 L12 4 L17 9"/>`,
		`  <path d="M5 19 H19"/>`,
		`</svg>`
	].join('\n')
};

mkdirSync(CARDS_DIR, { recursive: true });
mkdirSync(ICONS_DIR, { recursive: true });
mkdirSync(dirname(MANIFEST_PATH), { recursive: true });

const allCards = [];
for (const rank of RANKS) {
	for (const suit of SUITS) {
		const code = `${rank}${suit.code}`;
		allCards.push(code);
		writeFileSync(resolve(CARDS_DIR, `${code}.svg`), renderCardSvg(rank, suit), 'utf8');
	}
}
writeFileSync(resolve(CARDS_DIR, 'back.svg'), renderCardBackSvg(), 'utf8');

const iconNames = Object.keys(ICONS).sort();
for (const name of iconNames) {
	writeFileSync(resolve(ICONS_DIR, `${name}.svg`), `${ICONS[name]}\n`, 'utf8');
}
writeFileSync(FAVICON_PATH, `${ICONS.logo}\n`, 'utf8');

const manifestSource = `// Auto-generated by web/scripts/art/generate.mjs (\`pnpm art\`). Do not edit by hand.

export const CARD_FACE_COLOR = '${CARD_FACE}' as const;
export const CARD_BORDER_COLOR = '${CARD_BORDER}' as const;

export const SUIT_COLORS = {
	c: '#19703a',
	d: '#1a58ad',
	h: '#b4231b',
	s: '#1a1d22'
} as const;

export type SuitCode = keyof typeof SUIT_COLORS;

export const RANKS = ${JSON.stringify(RANKS)} as const;
export type RankCode = (typeof RANKS)[number];

export const ALL_CARDS = ${JSON.stringify(allCards)} as const;
export type CardCode = (typeof ALL_CARDS)[number];

export const STUDIO_ICONS = ${JSON.stringify(iconNames)} as const;
export type StudioIconName = (typeof STUDIO_ICONS)[number];

export function cardAssetPath(card: string): string {
	return \`/art/cards/\${card}.svg\`;
}

export function iconAssetPath(icon: StudioIconName): string {
	return \`/art/icons/\${icon}.svg\`;
}
`;

writeFileSync(MANIFEST_PATH, manifestSource, 'utf8');
console.log(
	`Generated ${allCards.length} playing cards, 1 card back, ${iconNames.length} studio icons, and favicon.`
);
