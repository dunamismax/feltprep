import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

for (const route of ['/', '/setup', '/library', '/style']) {
	test(`${route} renders cleanly with zero axe WCAG 2.2 AA violations and zero inline code`, async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		const cspViolations: string[] = [];

		await page.addInitScript(() => {
			document.addEventListener('securitypolicyviolation', (e) => {
				console.error(`CSP_VIOLATION:${e.violatedDirective}`);
			});
		});

		page.on('console', (msg) => {
			if (msg.type() === 'error') {
				const text = msg.text();
				if (text.startsWith('CSP_VIOLATION:')) {
					cspViolations.push(text);
				} else {
					consoleErrors.push(text);
				}
			}
		});
		page.on('pageerror', (err) => {
			pageErrors.push(err.message);
		});

		const response = await page.goto(route, { waitUntil: 'networkidle' });
		expect(response?.status()).toBe(200);

		await expect(page.locator('h1')).toBeVisible();

		if (route === '/') {
			await expect(page.getByRole('heading', { name: /BTN vs BB · Turn SRP/i })).toBeVisible();
			await expect(page.locator('.fp-mcell')).toHaveCount(169);
		}

		if (route === '/' || route === '/style' || route === '/library') {
			const cardImgs = page.locator('img.fp-playing-card');
			const cardCount = await cardImgs.count();
			expect(cardCount).toBeGreaterThan(0);
			for (let i = 0; i < cardCount; i += 1) {
				const naturalWidth = await cardImgs
					.nth(i)
					.evaluate((el: HTMLImageElement) => el.naturalWidth);
				expect(naturalWidth, `card image #${i} failed to load`).toBeGreaterThan(0);
			}
		}

		// Verify strict CSP DOM invariants: zero inline <script>, zero inline <style>,
		// zero style="" attributes anywhere in the live hydrated DOM.
		const inlineCounts = await page.evaluate(() => ({
			inlineScripts: document.querySelectorAll('script:not([src])').length,
			inlineStyles: document.querySelectorAll('style').length,
			styleAttrs: document.querySelectorAll('[style]').length
		}));
		expect(inlineCounts).toEqual({ inlineScripts: 0, inlineStyles: 0, styleAttrs: 0 });
		expect(cspViolations).toEqual([]);

		// Run WCAG 2.2 AA accessibility audit
		const results = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(results.violations, JSON.stringify(results.violations, null, 2)).toEqual([]);

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});
}

test('/style interactive controls and strategy cells render properly', async ({ page }) => {
	await page.goto('/style', { waitUntil: 'networkidle' });

	await expect(
		page.getByRole('heading', { name: 'FeltPrep Dark-Studio Design Kit' })
	).toBeVisible();
	await expect(page.locator('.fp-cell-card')).toHaveCount(6);

	const potInput = page.getByLabel('Starting Pot (bb)');
	await potInput.fill('14.0');
	await expect(potInput).toHaveValue('14.0');

	const storageSelect = page.getByLabel('Storage Precision');
	await storageSelect.selectOption('i16');
	await expect(storageSelect).toHaveValue('i16');
});
