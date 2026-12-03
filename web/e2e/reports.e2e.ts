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

test.describe('Aggregate Flop Reports Studio (P4.2)', () => {
	test('renders canonical subset catalog publicly with zero console errors, blocks anon POST (401), and passes WCAG 2.2 AA', async ({
		page,
		request
	}) => {
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		const anonCreate = await request.post('/api/v1/reports', {
			data: { subset: '25', config: {} }
		});
		expect(anonCreate.status()).toBe(401);

		await page.goto('/reports', { waitUntil: 'networkidle' });
		await expect(page.getByRole('heading', { name: 'Aggregate Flop Reports' })).toBeVisible();
		await expect(page.getByTestId('public-subset-catalog')).toBeVisible();
		await expect(page.getByText('47 Flops (Standard)')).toBeVisible();
		await expect(page.getByText('1,755 Flops (Full Canonical)')).toBeVisible();

		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations).toEqual([]);

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});

	test('runs live multi-flop report, groups by Flop/High Card/Texture/Hand Class, compares two reports, analyzes Best-Size Sweep, and drills down into Workbench', async ({
		page
	}, testInfo) => {
		test.setTimeout(120_000);
		const tag = `${testInfo.project.name}-${Date.now()}`;

		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		await page.goto('/reports', { waitUntil: 'networkidle' });
		await signInAsOwner(page);

		// 1. Configure a fast 3-flop custom report with `.fpsol` drill-down saving enabled
		await page.getByRole('tab', { name: /\+ New Report/i }).click();
		await expect(page.getByTestId('report-builder-form')).toBeVisible();

		await page.getByRole('button', { name: /Custom Flops/i }).click();
		await page.locator('#rep-custom-flops').fill('As Kd 7h\n9h 8h 7h\n7s 7d 2c');
		await page.locator('#rep-title').fill(`Drill Report ${tag}`);
		await page.locator('#rep-oop-range').fill('AA,KK,QQ');
		await page.locator('#rep-ip-range').fill('AA,KK,JJ');
		await page.locator('#rep-pot').fill('10');
		await page.locator('#rep-stack').fill('20');
		await page.locator('#rep-oop-flop-bets').fill('33');
		await page.locator('#rep-ip-flop-bets').fill('33');
		await page.locator('#rep-target-expl').fill('1.0');
		await page.locator('#rep-max-iters').fill('25');
		await page.getByTestId('save-solutions-checkbox').check();

		await expect(page.getByTestId('report-preflight-verdict')).toContainText(/fits:/i, {
			timeout: 15_000
		});
		await page.getByTestId('launch-report-btn').click();

		// Wait for live SSE completion of all 3 flops
		await expect(page.getByTestId('selected-report-title')).toContainText(`Drill Report ${tag}`);
		await expect(page.getByTestId('selected-report-status')).toHaveText('Completed', {
			timeout: 45_000
		});
		await expect(page.getByTestId('agg-coverage')).toContainText('3/3');
		await expect(page.getByTestId('report-flop-row')).toHaveCount(3);

		// Filter flops by Pairing -> Paired leaves only 7s 7d 2c
		await page.locator('#rep-pair-filter').selectOption('paired');
		await expect(page.getByTestId('report-flop-row')).toHaveCount(1);
		await page.locator('#rep-pair-filter').selectOption('all');
		await expect(page.getByTestId('report-flop-row')).toHaveCount(3);

		// High Card grouping tab
		await page.getByRole('tab', { name: /High Card/i }).click();
		await expect(page.getByRole('cell', { name: 'A-high', exact: true })).toBeVisible();
		await expect(page.getByRole('cell', { name: '9-high', exact: true })).toBeVisible();
		await expect(page.getByRole('cell', { name: '7-high', exact: true })).toBeVisible();

		// Texture grouping tab (Suit, Pairing, Connectedness)
		await page.getByRole('tab', { name: 'Texture', exact: true }).click();
		await expect(page.getByTestId('report-texture-view')).toBeVisible();
		await expect(page.getByRole('cell', { name: 'Monotone', exact: true })).toBeVisible();
		await expect(page.getByRole('cell', { name: 'Rainbow', exact: true })).toBeVisible();
		await expect(page.getByRole('cell', { name: 'Paired', exact: true })).toBeVisible();
		await expect(page.getByRole('cell', { name: 'Connected', exact: true })).toBeVisible();

		// Hand Class (169) grouping tab
		await page.getByRole('tab', { name: /Hand Class/i }).click();
		await expect(page.locator('.fp-mcell')).toHaveCount(169);
		await page.locator('button.fp-mcell[data-hand="AA"]').click();
		await expect(page.getByTestId('report-hand-detail')).toContainText('AA');

		const axeExplore = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeExplore.violations).toEqual([]);

		// 2. Launch a Best-Size Sweep (33%, 75% + multi-size baseline) on the same 3 flops
		await page.getByRole('tab', { name: /\+ New Report/i }).click();
		await page.getByRole('button', { name: 'Best-Size Sweep', exact: true }).click();
		await page.getByRole('button', { name: /Custom Flops/i }).click();
		await page.locator('#rep-custom-flops').fill('As Kd 7h\n9h 8h 7h\n7s 7d 2c');
		await page.locator('#rep-title').fill(`Sweep ${tag}`);
		await page.locator('#rep-oop-range').fill('AA,KK,QQ');
		await page.locator('#rep-ip-range').fill('AA,KK,JJ');
		await page.locator('#rep-pot').fill('10');
		await page.locator('#rep-stack').fill('20');
		await page.locator('#rep-sweep-sizes').fill('33, 75');
		await page.locator('#rep-target-expl').fill('1.0');
		await page.locator('#rep-max-iters').fill('25');
		await page.getByTestId('save-solutions-checkbox').uncheck();

		await expect(page.getByTestId('report-preflight-verdict')).toContainText(/fits:/i, {
			timeout: 15_000
		});
		await page.getByTestId('launch-report-btn').click();

		// Wait until all 3 queued sweep reports complete (poll list via API cleanly)
		await expect
			.poll(
				async () => {
					return page.evaluate(async (prefix) => {
						const res = await fetch('/api/v1/reports?limit=50');
						const data = (await res.json()) as {
							items: Array<{ title: string; status: string }>;
						};
						const mine = data.items.filter((r) => r.title.startsWith(prefix));
						return mine.length === 3 && mine.every((r) => r.status === 'completed');
					}, `Sweep ${tag}`);
				},
				{ timeout: 60_000, intervals: [400, 800, 1200] }
			)
			.toBe(true);

		// Reload reports page cleanly so Compare and Best-Size Sweep pick up all completed reports
		await page.reload({ waitUntil: 'networkidle' });

		// 3. Compare Two Reports side by side
		await page.getByRole('tab', { name: 'Compare Two Reports' }).click();
		await expect(page.getByTestId('report-compare-view')).toBeVisible();
		await expect(page.getByTestId('compare-oop-ev-delta')).toBeVisible({ timeout: 15_000 });
		await page.getByRole('tab', { name: /Texture & High-Card Shifts/i }).click();
		await expect(page.getByRole('heading', { name: 'Suit Texture' })).toBeVisible();
		await page.getByRole('tab', { name: /13×13 Hand-Class Δ/i }).click();
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		const axeCompare = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeCompare.violations).toEqual([]);

		// 4. Best-Size Sweep Analyzer
		await page.getByRole('tab', { name: 'Best-Size Sweep' }).click();
		await expect(page.getByTestId('best-size-sweep-view')).toBeVisible();
		await expect(page.getByTestId('sweep-best-single')).toBeVisible({ timeout: 15_000 });
		await expect(page.getByRole('columnheader', { name: 'Cost vs Oracle' })).toBeVisible();
		await expect(page.getByRole('columnheader', { name: 'Cost vs Multi-Size' })).toBeVisible();

		const axeSweep = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axeSweep.violations).toEqual([]);

		// 5. 1-click Workbench drill-down from saved `.fpsol` flop row
		await page.getByRole('tab', { name: /Explore/i }).click();
		await page.getByRole('button', { name: new RegExp(`Drill Report ${tag}`) }).click();
		await expect(page.getByTestId('flop-workbench-drill').first()).toBeVisible({ timeout: 15_000 });
		await page.getByTestId('flop-workbench-drill').first().click();

		await page.waitForURL((url) => url.pathname === '/' && Boolean(url.searchParams.get('sol')));
		await expect(page.locator('.fp-mcell')).toHaveCount(169, { timeout: 15_000 });

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});
});
