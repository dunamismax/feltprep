import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { ALL_CARDS, CARD_FACE_COLOR, STUDIO_ICONS, SUIT_COLORS, type SuitCode } from './manifest';

const __dirname = dirname(fileURLToPath(import.meta.url));
const STATIC_ART = resolve(__dirname, '../../../static/art');

describe('FeltPrep generated 4-color SVG card deck & studio icons', () => {
	it('generates all 52 distinct cards with exact 4-color suit hex codes and zero inline styles/scripts', () => {
		expect(ALL_CARDS).toHaveLength(52);
		expect(new Set(ALL_CARDS).size).toBe(52);

		for (const card of ALL_CARDS) {
			const svgPath = resolve(STATIC_ART, 'cards', `${card}.svg`);
			expect(existsSync(svgPath), `missing card SVG ${svgPath}`).toBe(true);
			const svg = readFileSync(svgPath, 'utf8');
			const suit = card.slice(1) as SuitCode;
			expect(svg.startsWith('<svg ')).toBe(true);
			expect(svg).toContain(CARD_FACE_COLOR);
			expect(svg).toContain(SUIT_COLORS[suit]);
			expect(svg).not.toMatch(/<script/i);
			expect(svg).not.toMatch(/\sstyle\s*=/i);
		}

		const backPath = resolve(STATIC_ART, 'cards', 'back.svg');
		expect(existsSync(backPath)).toBe(true);
		const backSvg = readFileSync(backPath, 'utf8');
		expect(backSvg).toContain('<svg ');
		expect(backSvg).not.toMatch(/<script/i);
		expect(backSvg).not.toMatch(/\sstyle\s*=/i);
	});

	it('generates every declared studio icon cleanly without inline styles or scripts', () => {
		expect(STUDIO_ICONS.length).toBeGreaterThanOrEqual(8);
		for (const name of STUDIO_ICONS) {
			const iconPath = resolve(STATIC_ART, 'icons', `${name}.svg`);
			expect(existsSync(iconPath), `missing icon SVG ${iconPath}`).toBe(true);
			const svg = readFileSync(iconPath, 'utf8');
			expect(svg.startsWith('<svg ')).toBe(true);
			expect(svg).not.toMatch(/<script/i);
			expect(svg).not.toMatch(/\sstyle\s*=/i);
		}
	});
});
