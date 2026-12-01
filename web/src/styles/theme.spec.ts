import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const __dirname = dirname(fileURLToPath(import.meta.url));
const themeCss = readFileSync(resolve(__dirname, 'theme.css'), 'utf8');

function parseTokens(css: string): Record<string, string> {
	const tokens: Record<string, string> = {};
	const re = /(--color-[a-z0-9-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;/g;
	for (const match of css.matchAll(re)) {
		const name = match[1];
		const value = match[2];
		if (name && value) {
			tokens[name] = value.toLowerCase();
		}
	}
	return tokens;
}

function relativeLuminance(hex: string): number {
	const r = parseInt(hex.slice(1, 3), 16) / 255;
	const g = parseInt(hex.slice(3, 5), 16) / 255;
	const b = parseInt(hex.slice(5, 7), 16) / 255;
	const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
	return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

function contrastRatio(fgHex: string, bgHex: string): number {
	const l1 = relativeLuminance(fgHex);
	const l2 = relativeLuminance(bgHex);
	const lighter = Math.max(l1, l2);
	const darker = Math.min(l1, l2);
	return (lighter + 0.05) / (darker + 0.05);
}

describe('FeltPrep WCAG 2.2 AA contrast proof (theme.css)', () => {
	const tokens = parseTokens(themeCss);

	const token = (name: string): string => {
		const val = tokens[name];
		expect(val, `missing token ${name} in theme.css`).toBeDefined();
		return val as string;
	};

	it('satisfies WCAG 2.2 AA (>= 4.5:1) for all studio ink tokens on every dark surface', () => {
		const surfaces = [
			'--color-canvas',
			'--color-surface',
			'--color-elevated',
			'--color-grid-empty'
		];
		const inks = [
			'--color-ink-primary',
			'--color-ink-secondary',
			'--color-ink-muted',
			'--color-border-focus',
			'--color-ev-positive',
			'--color-ev-negative',
			'--color-warn'
		];

		for (const bg of surfaces) {
			for (const fg of inks) {
				const ratio = contrastRatio(token(fg), token(bg));
				expect(
					ratio,
					`${fg} (${token(fg)}) on ${bg} (${token(bg)}) contrast ${ratio.toFixed(2)}:1 < 4.5:1`
				).toBeGreaterThanOrEqual(4.5);
			}
		}
	});

	it('satisfies WCAG 2.2 AA (>= 4.5:1) for every action pill ink/background pair and accent buttons', () => {
		const pairs: Array<[string, string]> = [
			['--color-action-fold-ink', '--color-action-fold'],
			['--color-action-check-ink', '--color-action-check'],
			['--color-action-call-ink', '--color-action-call'],
			['--color-action-bet-1-ink', '--color-action-bet-1'],
			['--color-action-bet-2-ink', '--color-action-bet-2'],
			['--color-action-raise-ink', '--color-action-raise'],
			['--color-action-allin-ink', '--color-action-allin'],
			['--color-accent-ink', '--color-accent'],
			['--color-accent-ink', '--color-accent-hover']
		];

		for (const [fg, bg] of pairs) {
			const ratio = contrastRatio(token(fg), token(bg));
			expect(
				ratio,
				`${fg} (${token(fg)}) on ${bg} (${token(bg)}) contrast ${ratio.toFixed(2)}:1 < 4.5:1`
			).toBeGreaterThanOrEqual(4.5);
		}
	});

	it('satisfies WCAG 2.2 AA (>= 4.5:1) for all four FeltPrep 4-color card suits on warm ivory face', () => {
		const face = token('--color-card-face');
		expect(face).toBe('#fffdf7');
		const suits: Array<[string, string]> = [
			['--color-suit-clubs', '#19703a'],
			['--color-suit-diamonds', '#1a58ad'],
			['--color-suit-hearts', '#b4231b'],
			['--color-suit-spades', '#1a1d22']
		];

		for (const [suitToken, expectedHex] of suits) {
			const actual = token(suitToken);
			expect(actual).toBe(expectedHex);
			const ratio = contrastRatio(actual, face);
			expect(
				ratio,
				`${suitToken} (${actual}) on ${face} contrast ${ratio.toFixed(2)}:1 < 4.5:1`
			).toBeGreaterThanOrEqual(4.5);
		}
	});

	it('satisfies WCAG 2.2 AA non-text UI contrast (>= 3.0:1) for strong borders and focus rings', () => {
		expect(
			contrastRatio(token('--color-border-strong'), token('--color-canvas'))
		).toBeGreaterThanOrEqual(3.0);
		expect(
			contrastRatio(token('--color-border-focus'), token('--color-surface'))
		).toBeGreaterThanOrEqual(3.0);
	});
});
