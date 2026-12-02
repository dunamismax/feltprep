import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Studio Range Editor (P3.1)', () => {
	test('supports drag painting, weight brush, toggle-to-erase, suit-level combo popover, dead-card graying, undo/redo, swap, clear, and searchable preflop preset library', async ({
		page
	}) => {
		const pageErrors: string[] = [];
		page.on('pageerror', (err) => pageErrors.push(err.message));

		await page.goto('/setup', { waitUntil: 'networkidle' });

		const grid = page.getByTestId('range-editor-grid');
		await expect(grid).toBeVisible();
		await expect(grid.locator('button[data-cell]')).toHaveCount(169);

		const oopTextarea = page.getByLabel('OOP Range (Out of Position)', { exact: true });
		const ipTextarea = page.getByLabel('IP Range (In Position)', { exact: true });

		// 1. Clear active OOP range -> 0 live combos, empty textarea
		await page.getByRole('button', { name: 'Clear', exact: true }).click();
		await expect(oopTextarea).toHaveValue('');
		await expect(page.getByTestId('range-tab-oop')).toContainText('0.0 (0.0%)');

		// 2. Select 75% brush weight via quick button and drag-paint horizontally across AKs -> AQs -> AJs
		await page.getByRole('button', { name: '75%', exact: true }).click();
		await expect(page.getByTestId('brush-weight-readout')).toHaveText('75%');

		const aaCell = grid.locator('button[data-cell="AA"]');
		const aksCell = grid.locator('button[data-cell="AKs"]');
		const aqsCell = grid.locator('button[data-cell="AQs"]');
		const ajsCell = grid.locator('button[data-cell="AJs"]');

		const aksBox = (await aksCell.boundingBox())!;
		const ajsBox = (await ajsCell.boundingBox())!;

		await page.mouse.move(aksBox.x + aksBox.width / 2, aksBox.y + aksBox.height / 2);
		await page.mouse.down();
		await page.mouse.move(ajsBox.x + ajsBox.width / 2, ajsBox.y + ajsBox.height / 2, { steps: 6 });
		await page.mouse.up();

		// Compact canonical serialization collapses AKs,AQs,AJs at 75% into AJs+:0.75
		await expect(oopTextarea).toHaveValue('AJs+:0.75');
		await expect(aksCell).toHaveAttribute('data-weight', '75');
		await expect(aqsCell).toHaveAttribute('data-weight', '75');
		await expect(ajsCell).toHaveAttribute('data-weight', '75');

		// 3. Toggle-to-erase: clicking AQs when already at 75% erases AQs to 0%
		await aqsCell.click();
		await expect(aqsCell).toHaveAttribute('data-weight', '0');
		await expect(oopTextarea).toHaveValue('AKs:0.75,AJs:0.75');

		// 4. Undo restores AQs, Redo removes AQs again
		await page.getByRole('button', { name: 'Undo', exact: true }).click();
		await expect(oopTextarea).toHaveValue('AJs+:0.75');
		await expect(aqsCell).toHaveAttribute('data-weight', '75');

		await page.getByRole('button', { name: 'Redo', exact: true }).click();
		await expect(oopTextarea).toHaveValue('AKs:0.75,AJs:0.75');

		// 5. Suit-level combo popover on AKs via right-click
		await aksCell.click({ button: 'right' });

		const popover = page.getByTestId('suit-combo-popover');
		await expect(popover).toBeVisible();

		// Clear AKs first, then set AhKh to 100% and AdKd to 50%
		await popover.getByRole('button', { name: 'Clear AKs' }).click();
		await popover.getByLabel('Weight for AhKh').fill('100');
		await popover.getByLabel('Weight for AhKh').dispatchEvent('input');
		await popover.getByLabel('Weight for AdKd').fill('50');
		await popover.getByLabel('Weight for AdKd').dispatchEvent('input');

		// Audit open Suit-Level Combo Popover for WCAG 2.2 AA
		const popoverAxe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(popoverAxe.violations, JSON.stringify(popoverAxe.violations, null, 2)).toEqual([]);

		await popover.getByRole('button', { name: 'Done' }).click();
		await expect(popover).toHaveCount(0);

		// Verify suit-split partial-fill indicator and canonical explicit notation
		await expect(aksCell).toHaveAttribute('data-suit-split', 'true');
		await expect(oopTextarea).toHaveValue('AhKh,AdKd:0.5,AJs:0.75');

		// 6. Bidirectional sync from textarea -> matrix updates live
		await oopTextarea.fill('TT+, AKs:0.5');
		await expect(grid.locator('button[data-cell="TT"]')).toHaveAttribute('data-weight', '100');
		await expect(aksCell).toHaveAttribute('data-weight', '50');
		await expect(aksCell).toHaveAttribute('data-suit-split', 'false');

		// 7. Board dead-card graying: 3 Aces on board completely blocks AA
		await page.getByRole('button', { name: 'Clear Board' }).click();
		await page.locator('button.fp-card-pick-btn[data-card="As"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="Ad"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="Ac"]').click();

		await expect(aaCell).toHaveAttribute('data-blocked', 'full');
		await expect(aksCell).toHaveAttribute('data-blocked', 'partial');

		// 8. Swap OOP <-> IP
		const beforeOop = await oopTextarea.inputValue();
		const beforeIp = await ipTextarea.inputValue();
		await page.getByRole('button', { name: 'Swap OOP ↔ IP' }).click();
		await expect(oopTextarea).toHaveValue(beforeIp);
		await expect(ipTextarea).toHaveValue(beforeOop);

		// 9. Searchable Preflop Range Preset Library (6-max, HU cash, MTT)
		await page.getByTestId('toggle-preset-library').click();
		const lib = page.getByTestId('range-preset-library');
		await expect(lib).toBeVisible();

		// Audit open Preset Library for WCAG 2.2 AA
		const libAxe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(libAxe.violations, JSON.stringify(libAxe.violations, null, 2)).toEqual([]);

		// Search for 200bb HU matchup and load both ranges + pot/stack
		await lib.getByLabel('Search preflop range presets').fill('200bb');
		await lib.getByRole('button', { name: 'HU Cash', exact: true }).click();
		const huCard = lib.locator('article[data-preset-id="hu-200bb-btn-bb-srp"]');
		await expect(huCard).toBeVisible();
		await huCard.getByRole('button', { name: 'Load Both' }).click();

		await expect(lib).toHaveCount(0);
		await expect(page.getByLabel('Starting Pot')).toHaveValue('5');
		await expect(page.getByLabel('Effective Stack')).toHaveValue('197.5');

		expect(pageErrors).toEqual([]);
	});
});
