import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Study Workbench (P2.1 & P2.4)', () => {
	test('loads featured Turn spot immediately with 13x13 grid, overlays, combo drill-down, and deep-link Back/Forward', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });

		// Instant load on first paint with zero sign-in wall
		await expect(page.getByRole('heading', { name: /BTN vs BB · Turn SRP/i })).toBeVisible();
		await expect(page.locator('.fp-badge-measured').first()).toContainText('measured');
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// Click AKs in 13x13 grid and inspect live suit combos with 4-color chips + action EVs
		const aksCell = page.locator('button.fp-mcell[data-hand="AKs"]');
		await aksCell.click();
		const comboRows = page.locator('.fp-combo-row');
		await expect(comboRows.first()).toBeVisible();
		const comboCount = await comboRows.count();
		expect(comboCount).toBeGreaterThanOrEqual(2);

		// Keyboard ↑ / ↓ steps cleanly across combos in the pinned hand class
		await page.keyboard.press('ArrowDown');
		await expect(page.locator('.fp-combo-row-selected')).toHaveCount(1);

		// Switch 13x13 overlays (EV, EV Loss, Equity, EQR, back to Strategy)
		await page.getByRole('tab', { name: 'EV', exact: true }).click();
		await expect(page).toHaveURL(/view=ev/);
		await page.getByRole('tab', { name: 'EV Loss', exact: true }).click();
		await expect(page).toHaveURL(/view=regret/);
		await page.getByRole('tab', { name: 'Equity', exact: true }).click();
		await expect(page).toHaveURL(/view=equity/);
		await page.getByRole('tab', { name: 'EQR', exact: true }).click();
		await expect(page).toHaveURL(/view=eqr/);
		await page.getByRole('tab', { name: 'Strategy', exact: true }).click();
		await expect(page).toHaveURL(/view=strategy/);

		// Toggle OOP <-> IP viewer seat
		const ipBtn = page.getByRole('button', { name: /^IP/ }).first();
		await ipBtn.click();
		await expect(ipBtn).toHaveAttribute('aria-pressed', 'true');

		// Step forward in action tree (OOP Check -> IP Check -> River chance node)
		const checkBtn = page.locator('button.fp-action-btn', { hasText: 'Check' }).first();
		await checkBtn.click();
		await expect(page).toHaveURL(/node=[1-9]\d*/);
		const afterFirstCheckUrl = page.url();

		// Switch to EV overlay and reload to confirm deep-link URL state survives reload
		await page.getByRole('tab', { name: 'EV', exact: true }).click();
		await expect(page).toHaveURL(/view=ev/);
		const deepLinkUrl = page.url();
		await page.reload({ waitUntil: 'networkidle' });
		expect(page.url()).toBe(deepLinkUrl);
		await expect(page.getByRole('tab', { name: 'EV', exact: true })).toHaveAttribute(
			'aria-selected',
			'true'
		);

		// Browser Back / Forward restores previous view cleanly
		await page.goBack({ waitUntil: 'networkidle' });
		expect(page.url()).toBe(afterFirstCheckUrl);
		await expect(page.getByRole('tab', { name: 'Strategy', exact: true })).toHaveAttribute(
			'aria-selected',
			'true'
		);

		await page.goForward({ waitUntil: 'networkidle' });
		expect(page.url()).toBe(deepLinkUrl);
		await expect(page.getByRole('tab', { name: 'EV', exact: true })).toHaveAttribute(
			'aria-selected',
			'true'
		);

		expect(consoleErrors).toEqual([]);
	});

	test('navigates curated Flop (i16 badge) -> Turn (49 runouts) -> River (48 runouts) and River example', async ({
		page
	}) => {
		await page.goto('/', { waitUntil: 'networkidle' });

		// Switch to curated Flop example (i16) via quick-switcher
		const flopBtn = page.getByRole('button', { name: /Flop · Qs Jh 2h/i });
		await expect(flopBtn).toBeVisible();
		await flopBtn.click();

		await expect(page.getByRole('heading', { name: /Flop Study · Qs Jh 2h/i })).toBeVisible();
		await expect(page.locator('.fp-badge-i16', { hasText: 'i16 precision' })).toBeVisible();

		// Step Check -> Check on Flop to reach Turn chance node (49 live runouts)
		await expect(page.getByText('OOP to act')).toBeVisible();
		await page.locator('button.fp-action-btn', { hasText: /Check/i }).first().click();
		await expect(page.getByText('IP to act')).toBeVisible();
		await page.locator('button.fp-action-btn', { hasText: /Check/i }).first().click();
		await expect(page.getByText(/49 live runouts/i)).toBeVisible();

		// Verify 49 enabled runout buttons in the 52-card Runout Explorer
		await expect(page.locator('button.fp-rcell:not([disabled])')).toHaveCount(49);

		// Click first live turn runout card to enter Turn
		await page.locator('button.fp-rcell:not([disabled])').first().click();
		await expect(page.locator('img.fp-playing-card')).toHaveCount(4);

		// Step Check -> Check on Turn to reach River chance node (48 live runouts)
		await expect(page.getByText('OOP to act')).toBeVisible();
		await page.locator('button.fp-action-btn', { hasText: /Check/i }).first().click();
		await expect(page.getByText('IP to act')).toBeVisible();
		await page.locator('button.fp-action-btn', { hasText: /Check/i }).first().click();
		await expect(page.getByText(/48 live runouts/i)).toBeVisible();
		await expect(page.locator('button.fp-rcell:not([disabled])')).toHaveCount(48);

		// Click first live river card to land on 5-card River board
		await page.locator('button.fp-rcell:not([disabled])').first().click();
		await expect(page.locator('img.fp-playing-card')).toHaveCount(5);

		// Keyboard → steps smoothly to the next sibling river runout
		const beforeCard = await page.locator('button.fp-rcell-active').textContent();
		await page.keyboard.press('ArrowRight');
		await expect(page.locator('button.fp-rcell-active')).not.toHaveText(beforeCard ?? '');

		// Switch to curated River example and confirm 5-card board with zero splash
		await page.getByRole('button', { name: /River · Qs Jh 2h 8c 4d/i }).click();
		await expect(page.getByRole('heading', { name: /BTN vs BB · River SRP/i })).toBeVisible();
		await expect(page.locator('img.fp-playing-card')).toHaveCount(5);
	});

	test('maintains clean responsive layout at 1440x900, 1024x768, and 390x844 with zero axe violations', async ({
		page
	}, testInfo) => {
		test.skip(
			testInfo.project.name.includes('phone'),
			'Desktop viewport sweep runs on desktop projects'
		);

		for (const vp of [
			{ width: 1440, height: 900 },
			{ width: 1024, height: 768 },
			{ width: 390, height: 844 }
		]) {
			await page.setViewportSize(vp);
			await page.goto('/', { waitUntil: 'networkidle' });
			await expect(page.locator('.fp-mcell')).toHaveCount(169);

			const overflow = await page.evaluate(
				() => document.documentElement.scrollWidth - document.documentElement.clientWidth
			);
			expect(overflow, `Horizontal overflow at ${vp.width}x${vp.height}`).toBeLessThanOrEqual(2);

			const axe = await new AxeBuilder({ page })
				.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
				.analyze();
			expect(axe.violations, `Axe violations at ${vp.width}x${vp.height}`).toEqual([]);
		}
	});
});
