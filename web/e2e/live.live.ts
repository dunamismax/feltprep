import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Live production checks (feltprep.com)', () => {
	test('featured example loads publicly on first paint with strict CSP, interactive grid, and zero console errors', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		const resp = await page.goto('/', { waitUntil: 'networkidle' });
		expect(resp).not.toBeNull();
		expect(resp!.status()).toBe(200);

		const headers = resp!.headers();
		expect(headers['content-security-policy']).toContain("script-src 'self'");
		expect(headers['content-security-policy']).toContain("style-src 'self'");
		expect(headers['x-content-type-options']).toBe('nosniff');
		expect(headers['x-frame-options']).toBe('DENY');

		// Instant study with zero sign-in wall
		await expect(page.getByRole('heading', { name: /BTN vs BB · Turn SRP/i })).toBeVisible();
		await expect(page.locator('.fp-badge-measured').first()).toContainText('measured');
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// Click AKs cell and inspect live suit combos
		await page.locator('button.fp-mcell[data-hand="AKs"]').click();
		await expect(page.locator('.fp-combo-row').first()).toBeVisible();

		// Verify Range Analytics Studio (Hand Categories, Equity & EQR, Blocker Impact) renders publicly
		await expect(
			page.getByRole('table', { name: /Made hand category breakdown for OOP and IP/i })
		).toBeVisible();
		await page.getByRole('tab', { name: 'Blocker Impact' }).click();
		await expect(page.locator('button.fp-blocker-card-btn')).toHaveCount(52);

		// Switch to curated Flop example and confirm i16 badge + runouts work live
		await page.getByRole('button', { name: /Flop · Qs Jh 2h/i }).click();
		await expect(page.getByRole('heading', { name: /Flop Study · Qs Jh 2h/i })).toBeVisible();
		await expect(page.locator('.fp-badge-i16', { hasText: 'i16 precision' })).toBeVisible();

		// Cached reload must also satisfy strict CSP (guards against Caddy 304 header trap)
		await page.reload({ waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});

	test('blocks unauthenticated server solves (401) and serves setup, library, and style cleanly', async ({
		page,
		request,
		baseURL
	}) => {
		const health = await request.get('/healthz');
		expect(health.status()).toBe(200);
		const healthJson = await health.json();
		expect(healthJson.status).toBe('ok');
		expect(healthJson.database).toBe('ok');
		expect(healthJson.schema).toBe('ok');
		expect(healthJson.mode).toBe('hosted');

		// Hosted mode strictly forbids unauthenticated server solves & reports (D-14)
		const solveResp = await request.post('/api/v1/solves', {
			headers: { Origin: new URL(baseURL || 'https://feltprep.com').origin },
			data: { config: {} }
		});
		expect(solveResp.status()).toBe(401);

		const reportResp = await request.post('/api/v1/reports', {
			headers: { Origin: new URL(baseURL || 'https://feltprep.com').origin },
			data: { subset: '25', config: {} }
		});
		expect(reportResp.status()).toBe(401);

		// Google OAuth start redirects cleanly to Google with PKCE S256
		const oauthResp = await request.get('/api/v1/auth/google/start', { maxRedirects: 0 });
		expect(oauthResp.status()).toBe(302);
		const oauthLocation = oauthResp.headers()['location'] || '';
		expect(oauthLocation).toContain('https://accounts.google.com/o/oauth2/v2/auth');
		expect(oauthLocation).toContain('code_challenge_method=S256');

		for (const route of [
			'/setup',
			'/compare',
			'/reports',
			'/train',
			'/library',
			'/pricing',
			'/about',
			'/methodology',
			'/self-host',
			'/privacy',
			'/terms',
			'/style'
		]) {
			const res = await page.goto(route, { waitUntil: 'networkidle' });
			expect(res?.status(), `${route} status`).toBe(200);
		}

		// Public notices & sitemap served cleanly with 200
		const noticesResp = await request.get('/third-party-notices.txt');
		expect(noticesResp.status()).toBe(200);
		expect(await noticesResp.text()).toContain('FeltPrep — Third-Party Notices');
		const sitemapResp = await request.get('/sitemap.xml');
		expect(sitemapResp.status()).toBe(200);
		expect(await sitemapResp.text()).toContain('https://feltprep.com/methodology');

		// Reports page serves public canonical subset catalog cleanly without auth
		await page.goto('/reports', { waitUntil: 'networkidle' });
		await expect(page.getByTestId('public-subset-catalog')).toBeVisible();
		await expect(page.getByText('47 Flops (Standard)')).toBeVisible();

		// Practice Trainer deals & grades a real hand publicly on featured turn spot
		await page.goto('/train', { waitUntil: 'networkidle' });
		await expect(page.getByTestId('drill-hero-cards').locator('img')).toHaveCount(2);
		await page
			.getByRole('group', { name: 'Available poker actions' })
			.locator('button')
			.first()
			.click();
		await expect(page.getByTestId('drill-feedback')).toBeVisible();
		await expect(page.getByTestId('scoreboard-hands')).toHaveText('1');
	});

	test('passes WCAG 2.2 AA accessibility with zero serious or critical violations', async ({
		page
	}) => {
		await page.goto('/', { waitUntil: 'networkidle' });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		const blocking = axe.violations.filter(
			(v) => v.impact === 'serious' || v.impact === 'critical'
		);
		expect(blocking).toEqual([]);
	});
});
