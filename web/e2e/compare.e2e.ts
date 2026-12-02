import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

const OWNER_EMAIL = 'stephenvsawyer@gmail.com';

async function signInAsOwner(page: Page): Promise<void> {
	await page.getByRole('button', { name: 'Sign In', exact: true }).click();
	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();
	await dialog.getByRole('link', { name: /Continue with Google/i }).click();
	await expect(page.getByRole('heading', { name: /Choose a Google Account/i })).toBeVisible({
		timeout: 10_000
	});
	await page.getByTestId('mock-google-owner').click();
	await expect(page.getByTestId('account-pill')).toContainText(OWNER_EMAIL, { timeout: 15_000 });
}

test.describe('Side-by-Side Comparison Workspace & ChipEV vs ICM (P3.3)', () => {
	test('runs 1-click Compare Variant from Workbench, synchronizes breadcrumbs, inspects Delta Grid & per-combo shifts, and passes WCAG 2.2 AA', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });
		await signInAsOwner(page);

		// Switch to curated River example for a crisp fast variant solve
		await page.getByRole('button', { name: /River · Qs Jh 2h 8c 4d/i }).click();
		await expect(page.getByRole('heading', { name: /BTN vs BB · River SRP/i })).toBeVisible();

		// 1-click "Compare Variant" -> lands on /setup in Compare Variant mode
		await page.getByRole('button', { name: 'Compare Variant', exact: true }).click();
		await expect(page).toHaveURL(/\/setup/);
		await expect(page.getByText(/Compare Variant mode:/i)).toBeVisible();

		// Tweak rake + keep iteration budget fast for E2E
		await page.getByRole('checkbox', { name: 'Enable Rake' }).check();
		await page.locator('summary.fp-details-summary').click();
		await page.locator('#setup-iters').fill('80');
		await page.locator('#setup-report').fill('40');

		// Wait for preflight to finish, then Solve Variant & Compare
		await expect(page.getByText(/fits:/i)).toBeVisible({ timeout: 10_000 });
		await page.getByRole('button', { name: /Solve Variant & Compare/i }).click();

		// Lands directly in /compare?a=...&b=... once solved
		await expect(page).toHaveURL(/\/compare\?a=.*&b=/, { timeout: 25_000 });
		await expect(
			page.getByRole('heading', { name: /Compare Solutions \(A vs B\)/i })
		).toBeVisible();

		// Config diff badge reflects Rake difference; both solutions are synced
		await expect(page.getByText(/Rake:/i)).toBeVisible();
		await expect(page.locator('.fp-mcell')).toHaveCount(338);
		await expect(
			page.getByRole('table', { name: 'Action frequency comparison table' })
		).toBeVisible();

		// Verify WCAG 2.2 AA in Side-by-Side mode
		const axeSide = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeSide.violations).toEqual([]);

		// Synchronized breadcrumb navigation: click Check -> both A and B advance to line=check
		const checkBtn = page.locator('button.fp-action-btn', { hasText: /Check/i }).first();
		await checkBtn.click();
		await expect(page).toHaveURL(/line=check/);
		await expect(page.getByText('Line: check')).toHaveCount(2);

		// Switch to Delta Grid (B - A) mode
		await page.getByRole('tab', { name: /Delta Grid/i }).click();
		await expect(page).toHaveURL(/mode=delta/);
		await expect(page.locator('button.fp-mcell[data-delta-hand]')).toHaveCount(169);

		// Switch delta metrics: Δ EV (bb), Δ EV (% pot), Δ Equity (%), back to Δ Freq (%)
		await page.getByRole('tab', { name: /Δ EV \(bb\)/i }).click();
		await expect(page).toHaveURL(/metric=ev/);
		await page.getByRole('tab', { name: /Δ EV \(% pot\)/i }).click();
		await expect(page).toHaveURL(/metric=ev_pct/);
		await page.getByRole('tab', { name: /Δ Equity/i }).click();
		await expect(page).toHaveURL(/metric=equity/);
		await page.getByRole('tab', { name: /Δ Freq/i }).click();
		await expect(page).toHaveURL(/metric=freq/);

		// Select a hand class in the Delta Grid and confirm Per-Combo Shift rows render
		await page.locator('button.fp-mcell[data-delta-hand="AKs"]').click();
		await expect(page.locator('.fp-compare-combo-row').first()).toBeVisible();

		// Swap A <-> B cleanly
		await page.getByRole('button', { name: /Swap A ↔ B/i }).click();
		await expect(page.locator('button.fp-mcell[data-delta-hand]')).toHaveCount(169);

		// Verify WCAG 2.2 AA in Delta Grid mode
		const axeDelta = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeDelta.violations).toEqual([]);

		expect(consoleErrors).toEqual([]);
	});

	test('auto-solves ChipEV companion for a Tournament ICM spot and renders pairwise bubble-factor matrix + NashConv', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/setup', { waitUntil: 'networkidle' });
		await signInAsOwner(page);
		await page.goto('/setup', { waitUntil: 'networkidle' });

		// Add 5th card (4d) for fast river solve & narrow ranges
		await page.locator('button[data-card="4d"]').click();
		await page.locator('#setup-oop-range').fill('AA,KK,QQ,JJ,AKs');
		await page.locator('#setup-oop-range').dispatchEvent('input');
		await page.locator('#setup-ip-range').fill('AA,KK,QQ,JJ,TT,AKs');
		await page.locator('#setup-ip-range').dispatchEvent('input');
		await page.locator('#setup-pot').fill('10');

		// Enable Tournament ICM with asymmetric covering/covered stacks (45 vs 15)
		await page.getByRole('checkbox', { name: /Tournament ICM/i }).check();
		await page.locator('#setup-icm-stacks').fill('45, 15, 15, 15');
		await page.locator('#setup-icm-payouts').fill('50, 30, 20');
		await page.locator('#setup-icm-oop').fill('0');
		await page.locator('#setup-icm-ip').fill('1');
		await page.getByRole('button', { name: /Match Effective Stack to Shorter Seat/i }).click();

		// Confirm Auto-solve ChipEV companion is enabled by default
		await expect(page.getByText(/Auto-solve ChipEV companion/i)).toBeVisible();

		// Fast iteration budget
		await page.locator('summary.fp-details-summary').click();
		await page.locator('#setup-iters').fill('80');
		await page.locator('#setup-report').fill('40');

		await expect(page.getByText(/fits:/i)).toBeVisible({ timeout: 10_000 });
		await page.getByRole('button', { name: /Solve ICM \+ ChipEV Companion/i }).click();

		// Automatically completes ICM (step 1) -> ChipEV companion (step 2) -> lands in /compare
		await expect(page).toHaveURL(/\/compare\?a=.*&b=/, { timeout: 30_000 });
		await expect(page.getByText(/ChipEV vs ICM:/i)).toBeVisible();

		// Verify IcmComparisonPanel displays Bubble Factors, Required Equity shifts, NashConv, and 4x4 matrix
		const icmPanel = page.getByTestId('icm-comparison-panel');
		await expect(icmPanel).toBeVisible();
		await expect(icmPanel).toContainText(/ICM NashConv/i);
		await expect(icmPanel).toContainText(/ChipEV Equilibrium/i);
		await expect(icmPanel).toContainText(/vs 50% ChipEV/i);
		const bfTable = icmPanel.getByRole('table', { name: 'Pairwise ICM bubble factor matrix' });
		await expect(bfTable).toBeVisible();
		await expect(bfTable.locator('tbody tr')).toHaveCount(4);

		// Switch to Delta Grid: incompatible bb vs cste EV tabs are disabled with honest notice
		await page.getByRole('tab', { name: /Delta Grid/i }).click();
		await expect(
			page.getByText(/use different payoff units|displayed side-by-side in their own units/i)
		).toBeVisible();
		await expect(page.getByRole('tab', { name: /Δ EV \(% pot\)/i })).toBeDisabled();
		await expect(page.locator('button.fp-mcell[data-delta-hand]')).toHaveCount(169);

		// Verify WCAG 2.2 AA with full ICM Bubble-Factor Matrix + Delta Grid visible
		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations).toEqual([]);

		expect(consoleErrors).toEqual([]);
	});
});
