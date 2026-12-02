import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

async function signInFromPricing(page: Page, email: string): Promise<void> {
	await page.getByRole('link', { name: /Continue with Google to Subscribe/i }).click();
	await expect(page.getByRole('heading', { name: /Choose a Google Account/i })).toBeVisible({
		timeout: 10_000
	});
	await page.getByLabel('Custom Google Account Email').fill(email);
	await page.getByRole('button', { name: 'Continue as Google User' }).click();
	await expect(page.getByTestId('account-pill')).toContainText(email, { timeout: 15_000 });
}

test.describe('Pricing, Stripe Checkout, Customer Portal, and Webhook Entitlements (P2.6)', () => {
	test('completes Google account creation -> Stripe checkout -> immediate solve access -> portal Past Due & Canceled revocation', async ({
		page
	}, testInfo) => {
		test.setTimeout(90_000);
		const memberEmail = `subscriber-${testInfo.project.name}-${Date.now()}@feltprep.test`;
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		// 1. Public /pricing page compares Self-Host Free (MIT) vs Hosted Pro and passes WCAG 2.2 AA
		await page.goto('/pricing', { waitUntil: 'networkidle' });
		await expect(page.getByRole('heading', { name: /Self-Host Free \(MIT\)/i })).toBeVisible();
		await expect(page.getByRole('heading', { name: /FeltPrep Hosted Pro/i })).toBeVisible();

		const publicAxe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(publicAxe.violations, JSON.stringify(publicAxe.violations, null, 2)).toEqual([]);

		// 2. Sign in with Google from /pricing -> lands back on /pricing as Free member
		await signInFromPricing(page, memberEmail);
		await expect(page.getByTestId('pricing-status-badge')).toContainText('Free');

		// Confirm solves are blocked with 402 before subscribing
		const preflightPayload = {
			config: {
				board: 'Qs Jh 2h 8c 4d',
				oop_range: 'AA,KK',
				ip_range: 'QQ,JJ',
				starting_pot: 10,
				effective_stack: 20
			}
		};
		const preSubRes = await page.request.post('/api/v1/preflight', { data: preflightPayload });
		expect(preSubRes.status()).toBe(402);

		// Hosted Pro shows the owner-approved Q-6 prices and follows the interval toggle.
		await expect(page.getByTestId('hosted-pro-price')).toHaveText(/\$19\s*\/ month/);
		await expect(page.getByTestId('hosted-pro-price-note')).toContainText(
			'$180 per year — save 21%'
		);

		// 3. Select Annual plan and complete mock Stripe Checkout (fires signed webhooks)
		await page.getByRole('button', { name: 'Annual', exact: true }).click();
		await expect(page.getByTestId('hosted-pro-price')).toHaveText(/\$180\s*\/ year/);
		await expect(page.getByTestId('hosted-pro-price-note')).toContainText(
			'$15 per month effective · save 21% vs monthly'
		);
		await page.getByTestId('pricing-upgrade-btn').click();
		await expect(page.getByRole('heading', { name: /Stripe Checkout \(E2E Mock\)/i })).toBeVisible({
			timeout: 10_000
		});
		await expect(page.getByText(/Annual/i)).toBeVisible();
		await page.getByTestId('mock-stripe-pay').click();

		// Returns to /pricing?checkout=success with Active badge immediately unlocked
		await expect(page.getByTestId('checkout-success-banner')).toBeVisible({ timeout: 15_000 });
		await expect(page.getByTestId('pricing-status-badge')).toContainText('Active');
		await expect(page.getByTestId('account-pill')).toContainText('Pro');

		// 4. Verify immediate server-side solve access works end-to-end
		const postSubRes = await page.request.post('/api/v1/preflight', { data: preflightPayload });
		expect(postSubRes.status()).toBe(200);

		// 5. Open Account Billing modal -> verify Active badge + Manage Billing button -> Portal Past Due
		await page.getByTestId('account-pill').click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByTestId('account-status-badge')).toContainText('Active');
		await expect(dialog.getByTestId('account-manage-billing')).toBeVisible();
		await dialog.getByTestId('account-manage-billing').click();

		await expect(
			page.getByRole('heading', { name: /Stripe Customer Portal \(E2E Mock\)/i })
		).toBeVisible({ timeout: 10_000 });
		await page.getByTestId('mock-portal-payment-failed').click();

		// Immediately marked Past Due and solve access revoked (402)
		await expect(page.getByTestId('portal-return-banner')).toBeVisible({ timeout: 15_000 });
		await expect(page.getByTestId('pricing-status-badge')).toContainText('Past Due');
		await expect(page.getByTestId('account-pill')).toContainText('Past Due');

		const pastDueRes = await page.request.post('/api/v1/preflight', { data: preflightPayload });
		expect(pastDueRes.status()).toBe(402);

		// 6. Open Portal again -> Cancel Subscription -> immediately marked Canceled with Upgrade offered
		await page.getByTestId('pricing-manage-billing').click();
		await expect(
			page.getByRole('heading', { name: /Stripe Customer Portal \(E2E Mock\)/i })
		).toBeVisible({ timeout: 10_000 });
		await page.getByTestId('mock-portal-cancel-sub').click();

		await expect(page.getByTestId('pricing-status-badge')).toContainText('Canceled', {
			timeout: 15_000
		});
		await expect(page.getByTestId('account-pill')).toContainText('Canceled');
		await expect(page.getByTestId('pricing-upgrade-btn')).toBeVisible();

		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);
	});
});
