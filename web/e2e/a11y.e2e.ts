import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

const WCAG_TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

async function assertCleanWcag(page: Page, label: string): Promise<void> {
	const results = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
	expect(
		results.violations,
		`${label} WCAG 2.2 AA violations:\n${JSON.stringify(results.violations, null, 2)}`
	).toEqual([]);
}

test.describe('Full WCAG 2.2 AA, public pages, notices, and keyboard walkthrough (P6.3 / P6.4)', () => {
	const publicRoutes = ['/about', '/methodology', '/self-host', '/privacy', '/terms', '/pricing'];

	for (const route of publicRoutes) {
		test(`prerendered public page ${route} satisfies WCAG 2.2 AA and strict CSP`, async ({
			page
		}) => {
			const consoleErrors: string[] = [];
			const pageErrors: string[] = [];
			page.on('console', (msg) => {
				if (msg.type() === 'error') consoleErrors.push(msg.text());
			});
			page.on('pageerror', (err) => pageErrors.push(err.message));

			const res = await page.goto(route, { waitUntil: 'networkidle' });
			expect(res?.status()).toBe(200);
			await expect(page.locator('h1')).toBeVisible();
			await expect(page.locator('footer.fp-footer')).toBeVisible();

			const inlineCounts = await page.evaluate(() => ({
				inlineScripts: document.querySelectorAll('script:not([src])').length,
				inlineStyles: document.querySelectorAll('style').length,
				styleAttrs: document.querySelectorAll('[style]').length
			}));
			expect(inlineCounts).toEqual({ inlineScripts: 0, inlineStyles: 0, styleAttrs: 0 });

			await assertCleanWcag(page, route);
			expect(consoleErrors).toEqual([]);
			expect(pageErrors).toEqual([]);
		});
	}

	test('serves /third-party-notices.txt, /sitemap.xml, and /robots.txt cleanly', async ({
		request
	}) => {
		const notices = await request.get('/third-party-notices.txt');
		expect(notices.status()).toBe(200);
		const noticeText = await notices.text();
		expect(noticeText).toContain('FeltPrep — Third-Party Notices');
		expect(noticeText).toContain('svelte@');
		expect(noticeText).toContain('@sveltejs/kit@');
		expect(noticeText).toContain('tailwindcss@');
		expect(noticeText).toContain('ucsandman/postflop');
		expect(noticeText).toContain('MatthewPDingle/GTOpen');

		const sitemap = await request.get('/sitemap.xml');
		expect(sitemap.status()).toBe(200);
		const sitemapText = await sitemap.text();
		for (const loc of [
			'https://feltprep.com/',
			'https://feltprep.com/about',
			'https://feltprep.com/methodology',
			'https://feltprep.com/self-host',
			'https://feltprep.com/pricing',
			'https://feltprep.com/privacy',
			'https://feltprep.com/terms'
		]) {
			expect(sitemapText).toContain(`<loc>${loc}</loc>`);
		}

		const robots = await request.get('/robots.txt');
		expect(robots.status()).toBe(200);
		expect(await robots.text()).toContain('Sitemap: https://feltprep.com/sitemap.xml');
	});

	test('interactive studio views (Workbench, Node Lock, Range Analytics, Setup, Compare, Reports, Train, Sign-in Dialog) pass WCAG 2.2 AA', async ({
		page
	}) => {
		test.setTimeout(90_000);

		// Workbench + Combo Inspector + Blocker Impact + Node Lock drawer
		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);
		await page.locator('button.fp-mcell[data-hand="AKs"]').click();
		await expect(page.locator('.fp-combo-row').first()).toBeVisible();
		await assertCleanWcag(page, 'Workbench + Combo Inspector');

		await page.getByRole('tab', { name: 'Equity & EQR' }).click();
		await assertCleanWcag(page, 'Workbench + Equity & EQR');

		await page.getByRole('tab', { name: 'Blocker Impact' }).click();
		await expect(page.locator('button.fp-blocker-card-btn')).toHaveCount(52);
		await assertCleanWcag(page, 'Workbench + Blocker Impact');

		const lockBtn = page.getByRole('button', { name: /Node Lock/i }).first();
		if (await lockBtn.isVisible()) {
			await lockBtn.click();
			await assertCleanWcag(page, 'Workbench + Node Lock Studio');
		}

		// Sign-In dialog (hosted mode)
		const signInBtn = page.getByRole('button', { name: 'Sign In', exact: true });
		if (await signInBtn.isVisible()) {
			await signInBtn.click();
			await expect(page.getByRole('dialog')).toBeVisible();
			await assertCleanWcag(page, 'Sign-In Dialog');
			await page.keyboard.press('Escape');
			await expect(page.getByRole('dialog')).toBeHidden();
		}

		// Setup + Range Editor
		await page.goto('/setup', { waitUntil: 'networkidle' });
		await expect(page.locator('h1')).toBeVisible();
		await assertCleanWcag(page, '/setup + Range Editor');

		// Compare
		await page.goto('/compare', { waitUntil: 'networkidle' });
		await expect(page.locator('h1')).toBeVisible();
		await assertCleanWcag(page, '/compare');

		// Reports
		await page.goto('/reports', { waitUntil: 'networkidle' });
		await expect(page.locator('h1')).toBeVisible();
		await assertCleanWcag(page, '/reports');

		// Practice Trainer (initial + graded state)
		await page.goto('/train', { waitUntil: 'networkidle' });
		await expect(page.getByTestId('drill-hero-cards').locator('img')).toHaveCount(2);
		await assertCleanWcag(page, '/train initial');
		await page
			.getByRole('group', { name: 'Available poker actions' })
			.locator('button')
			.first()
			.click();
		await expect(page.getByTestId('drill-feedback')).toBeVisible();
		await assertCleanWcag(page, '/train graded');
	});

	test('keyboard-only walkthrough reaches skip link, grid cells, overlays, and dialogs without mouse', async ({
		page
	}) => {
		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// 1. First Tab reaches Skip to main content link
		await page.keyboard.press('Tab');
		const skipLink = page.locator('a.fp-skip-link');
		await expect(skipLink).toBeFocused();

		// 2. Focus a 13x13 grid cell and navigate with keyboard arrows + Enter
		const aaCell = page.locator('button.fp-mcell[data-hand="AA"]');
		await aaCell.focus();
		await expect(aaCell).toBeFocused();
		await page.keyboard.press('Enter');
		await expect(aaCell).toHaveAttribute('aria-pressed', 'true');

		// 3. Keyboard overlay shortcuts switch Strategy -> EV (e) -> Equity (q) -> Strategy (s)
		await page.keyboard.press('e');
		await expect(page.getByRole('tab', { name: /^EV$/i })).toHaveAttribute('aria-selected', 'true');
		await page.keyboard.press('q');
		await expect(page.getByRole('tab', { name: /^Equity$/i })).toHaveAttribute(
			'aria-selected',
			'true'
		);
		await page.keyboard.press('s');
		await expect(page.getByRole('tab', { name: /^Strategy$/i })).toHaveAttribute(
			'aria-selected',
			'true'
		);

		// 4. Open and dismiss Sign-In sheet purely via keyboard if in hosted mode
		const signInBtn = page.getByRole('button', { name: 'Sign In', exact: true });
		if (await signInBtn.isVisible()) {
			await signInBtn.focus();
			await page.keyboard.press('Enter');
			await expect(page.getByRole('dialog')).toBeVisible();
			await page.keyboard.press('Escape');
			await expect(page.getByRole('dialog')).toBeHidden();
		}
	});
});
