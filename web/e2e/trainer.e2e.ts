import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Practice / Trainer Drill Mode (P3.5)', () => {
	test('deals reach-weighted hands, grades exact EVs, tracks scoreboard & keyboard shortcuts, and passes WCAG 2.2 AA', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		await page.goto('/train', { waitUntil: 'networkidle' });

		// Initial reach-weighted hand deals automatically on featured turn spot
		await expect(page.getByRole('heading', { name: 'Practice Trainer' })).toBeVisible();
		await expect(page.getByTestId('drill-hero-cards').locator('img')).toHaveCount(2);
		await expect(page.getByTestId('drill-hand-class')).toBeVisible();

		const actionBtns = page
			.getByRole('group', { name: 'Available poker actions' })
			.locator('button');
		expect(await actionBtns.count()).toBeGreaterThanOrEqual(2);

		// Pre-reveal accessibility check
		const axePre = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axePre.violations).toEqual([]);

		// Pick the first legal action by click -> instant exact-EV grading & full breakdown
		await actionBtns.first().click();

		const feedback = page.getByTestId('drill-feedback');
		await expect(feedback).toBeVisible();
		await expect(page.getByTestId('drill-grade-badge')).toHaveText(
			/^(Best|Good|Inaccuracy|Mistake|Blunder)$/
		);

		const breakdownTable = page.getByRole('table', {
			name: /Exact action frequencies and EVs for dealt combo/i
		});
		await expect(breakdownTable).toBeVisible();
		expect(await breakdownTable.locator('tbody tr').count()).toBeGreaterThanOrEqual(2);

		// Scoreboard & reviewed history update immediately
		await expect(page.getByTestId('scoreboard-hands')).toHaveText('1');
		await expect(page.getByTestId('drill-history-row')).toHaveCount(1);

		// Post-reveal accessibility check (covers grade badges, breakdown table, history)
		const axePost = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axePost.violations).toEqual([]);

		// Keyboard workflow: Space deals next hand, key "1" submits action
		await page.keyboard.press('Space');
		await expect(feedback).toHaveCount(0);
		await expect(actionBtns.first()).toBeEnabled();

		await page.keyboard.press('1');
		await expect(feedback).toBeVisible();
		await expect(page.getByTestId('scoreboard-hands')).toHaveText('2');
		await expect(page.getByTestId('drill-history-row')).toHaveCount(2);

		// Click Reset on scoreboard clears session stats cleanly
		await page.getByTestId('drill-scoreboard').getByRole('button', { name: 'Reset' }).click();
		await expect(page.getByTestId('scoreboard-hands')).toHaveText('0');
		await expect(page.getByTestId('drill-history-row')).toHaveCount(0);

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});

	test('filters by Hero seat, Close decisions, Specific Node, Pinned Combo, and opens reviewed hand in Workbench', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		await page.goto('/train', { waitUntil: 'networkidle' });
		await expect(page.getByTestId('drill-hero-cards').locator('img')).toHaveCount(2);

		// 1. Hero seat filter = IP
		const heroGroup = page.getByRole('group', { name: 'Hero seat filter' });
		await heroGroup.getByRole('button', { name: 'IP', exact: true }).click();
		await expect(page.getByTestId('drill-hero-seat')).toContainText('Hero: IP');

		// 2. Close decisions only filter
		const closeToggle = page.getByRole('button', { name: /Close Decisions Only/i });
		await closeToggle.click();
		await expect(closeToggle).toHaveAttribute('aria-pressed', 'true');
		await expect(page.getByTestId('drill-hero-cards').locator('img')).toHaveCount(2);
		// Turn close_only off before pinning an exact combo
		await closeToggle.click();
		await expect(closeToggle).toHaveAttribute('aria-pressed', 'false');

		// 3. Switch to Specific Node (#0, OOP root) and pin exact combo AhKd
		await page
			.getByRole('group', { name: 'Drill scope mode' })
			.getByRole('button', { name: /Specific Node/i })
			.click();
		await expect(page.getByTestId('drill-hero-seat')).toContainText('Hero: OOP');

		await page.locator('#train-combo-input').fill('ahkd');
		await page.getByRole('button', { name: 'Pin', exact: true }).click();
		await expect(page.getByTestId('drill-hand-class')).toHaveText('AKo');
		const dealtAlts = await page
			.getByTestId('drill-hero-cards')
			.locator('img')
			.evaluateAll((imgs) => imgs.map((el) => el.getAttribute('alt')));
		expect(dealtAlts.sort()).toEqual(['Ah', 'Kd']);

		// 4. Grade the pinned hand and click 1-click "Open in Workbench"
		await page
			.getByRole('group', { name: 'Available poker actions' })
			.locator('button')
			.first()
			.click();
		await expect(page.getByTestId('drill-feedback')).toBeVisible();

		await page.getByTestId('open-in-workbench-link').click();
		await page.waitForURL((url) => url.pathname === '/' && url.searchParams.get('hand') === 'AKo');
		await expect(page.locator('.fp-mcell')).toHaveCount(169);
		await expect(page.locator('button.fp-mcell[data-hand="AKo"]')).toHaveAttribute(
			'aria-pressed',
			'true'
		);
		// Exact combo AhKd is pre-selected in the Combo Inspector
		await expect(page.locator('.fp-combo-row-selected')).toHaveCount(1);

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});
});
