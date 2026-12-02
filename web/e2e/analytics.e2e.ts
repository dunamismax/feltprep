import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Range Analytics Studio — Categories, Equity/EQR & Blockers (P3.4)', () => {
	test('renders OOP vs IP Hand Category Breakdown with click-to-filter on the 13x13 grid', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// Hand Categories tab is active by default with Made Hands & Draws tables for OOP vs IP
		const madeTable = page.getByRole('table', {
			name: /Made hand category breakdown for OOP and IP/i
		});
		await expect(madeTable).toBeVisible();
		await expect(madeTable.getByRole('columnheader', { name: 'OOP %' })).toBeVisible();
		await expect(madeTable.getByRole('columnheader', { name: 'IP %' })).toBeVisible();

		const drawTable = page.getByRole('table', {
			name: /Draw category breakdown for OOP and IP/i
		});
		await expect(drawTable).toBeVisible();

		// Click Top Pair to filter the 13x13 grid
		const topPairBtn = page.locator('button[data-category-filter="made:top_pair"]');
		await expect(topPairBtn).toBeVisible();
		await topPairBtn.click();
		await expect(topPairBtn).toHaveAttribute('aria-pressed', 'true');

		const banner = page.locator('.fp-cat-filter-banner');
		await expect(banner).toBeVisible();
		await expect(banner).toContainText('Top Pair');

		const matchedCount = await page.locator('button.fp-mcell[data-filter-match="true"]').count();
		const dimmedCount = await page.locator('button.fp-mcell[data-filter-match="false"]').count();
		expect(matchedCount).toBeGreaterThan(0);
		expect(dimmedCount).toBeGreaterThan(0);
		expect(matchedCount + dimmedCount).toBe(169);

		// Axe WCAG 2.2 AA check while grid category filter is active (verifies dimmed cells pass contrast)
		const axeFiltered = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeFiltered.violations).toEqual([]);

		// Click Flush Draw to filter by draws
		const fdBtn = page.locator('button[data-category-filter="draw:flush_draw"]');
		await expect(fdBtn).toBeVisible();
		await fdBtn.click();
		await expect(banner).toContainText('Flush Draw');
		expect(await page.locator('button.fp-mcell[data-filter-match="true"]').count()).toBeGreaterThan(
			0
		);

		// Clear filter restores full 13x13 grid
		await banner.getByRole('button', { name: /Clear Filter/i }).click();
		await expect(banner).toHaveCount(0);
		await expect(page.locator('button.fp-mcell[data-filter-match]')).toHaveCount(0);

		expect(consoleErrors).toEqual([]);
	});

	test('renders Range-vs-Range Equity Distribution SVG and interactive Equity vs EQR scatter', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		await page.getByRole('tab', { name: 'Equity & EQR' }).click();

		// Equity distribution SVG with OOP + IP polylines
		const eqSvg = page.getByRole('img', {
			name: /Sorted cumulative equity distribution comparing OOP and IP/i
		});
		await expect(eqSvg).toBeVisible();
		await expect(eqSvg.locator('polyline')).toHaveCount(2);

		// Percentile selector updates comparison strip cleanly
		const p50Btn = page.getByRole('button', { name: 'P50', exact: true });
		await p50Btn.click();
		await expect(p50Btn).toHaveAttribute('aria-pressed', 'true');
		await expect(page.locator('.fp-percentile-strip')).toContainText('P50:');

		// Equity vs EQR scatter plot with clickable hand classes
		const scSvg = page.getByRole('group', {
			name: /Equity versus Equity Realization scatter plot/i
		});
		await expect(scSvg).toBeVisible();
		const dotCount = await scSvg.locator('circle.fp-scatter-dot').count();
		expect(dotCount).toBeGreaterThan(10);

		// Click an over-realizer or under-realizer jump pill and verify 13x13 grid selects it
		const eqrPill = page.locator('.fp-eqr-lists button.fp-tab-pill').first();
		await expect(eqrPill).toBeVisible();
		const handLabel = (await eqrPill.locator('.fp-mono').textContent())?.trim() ?? '';
		expect(handLabel.length).toBeGreaterThanOrEqual(2);
		await eqrPill.click();
		await expect(page.locator(`button.fp-mcell[data-hand="${handLabel}"]`)).toHaveAttribute(
			'aria-pressed',
			'true'
		);

		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations).toEqual([]);
		expect(consoleErrors).toEqual([]);
	});

	test('inspects single-card and combo Blocker Impacts, switches response target, and jumps from Top Blockers', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		await page.getByRole('tab', { name: 'Blocker Impact' }).click();

		// Action frequency shift table renders with baseline vs conditioned columns
		const shiftTable = page.getByRole('table', {
			name: /Opponent action frequency shift when holding selected card or combo/i
		});
		await expect(shiftTable).toBeVisible();

		// 52-card single-card blocker deck: 4 dead board cards disabled, 48 live cards enabled on turn
		await expect(page.locator('button.fp-blocker-card-btn')).toHaveCount(52);
		await expect(page.locator('button.fp-blocker-card-btn[disabled]')).toHaveCount(4);
		await expect(page.locator('button.fp-blocker-card-btn:not([disabled])')).toHaveCount(48);

		// Click Ace of Hearts (Ah) in the 52-card blocker matrix
		const ahBtn = page.locator('button[data-blocker-card="Ah"]');
		await expect(ahBtn).toBeEnabled();
		await ahBtn.click();
		await expect(ahBtn).toHaveAttribute('aria-pressed', 'true');
		await expect(shiftTable).toContainText('With Ah');

		// Switch opponent response target (e.g., Facing Check)
		const targetButtons = page
			.getByRole('group', { name: /Opponent response decision node/i })
			.getByRole('button');
		if ((await targetButtons.count()) >= 2) {
			await targetButtons.nth(0).click();
			await expect(targetButtons.nth(0)).toHaveAttribute('aria-pressed', 'true');
		}

		// Click first Top Blocker combo -> clears single-card override and selects that exact combo
		const topBlocker = page
			.getByRole('group', { name: /Top blocker combos/i })
			.locator('button')
			.first();
		await expect(topBlocker).toBeVisible();
		await topBlocker.click();
		await expect(page.locator('.fp-combo-row-selected')).toHaveCount(1);

		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations).toEqual([]);
		expect(consoleErrors).toEqual([]);
	});
});
