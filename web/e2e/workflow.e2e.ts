import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

const OWNER_EMAIL = 'stephenvsawyer@gmail.com';

async function signInWithGoogle(page: Page, email: string): Promise<void> {
	await page.getByRole('button', { name: 'Sign In', exact: true }).click();
	const dialog = page.getByRole('dialog');
	await expect(dialog).toBeVisible();

	// Strictly Google OAuth only — zero email input fields in the sign-in dialog.
	await expect(dialog.getByLabel(/Email Address/i)).toHaveCount(0);
	const googleLink = dialog.getByRole('link', { name: /Continue with Google/i });
	await expect(googleLink).toBeVisible();

	await googleLink.click();
	await expect(page.getByRole('heading', { name: /Choose a Google Account/i })).toBeVisible({
		timeout: 10_000
	});

	if (email.toLowerCase() === OWNER_EMAIL) {
		await page.getByTestId('mock-google-owner').click();
	} else {
		await page.getByLabel('Custom Google Account Email').fill(email);
		await page.getByRole('button', { name: 'Continue as Google User' }).click();
	}

	await expect(page.getByTestId('account-pill')).toContainText(email, { timeout: 15_000 });
}

test.describe('Hosted Google Auth, Super Admin, Custom Solves, Cancel, Save/Reopen & Export/Import (P2.2–P2.4)', () => {
	test('blocks unauthenticated solves (401), non-subscriber solves (402), and non-owner admin access (403) with Google-only sign-in', async ({
		page,
		request
	}, testInfo) => {
		const freeEmail = `free-${testInfo.project.name}-${testInfo.repeatEachIndex}-${Date.now()}@feltprep.test`;

		// Direct API verification: zero public visitor solves and zero email auth endpoints under FELTPREP_MODE=hosted (D-14)
		const anonSolve = await request.post('/api/v1/solves', {
			data: {
				config: {
					board: 'Qs Jh 2h 8c 4d',
					oop_range: 'AA,KK',
					ip_range: 'QQ,JJ',
					starting_pot: 10,
					effective_stack: 20
				}
			}
		});
		expect(anonSolve.status()).toBe(401);

		const emailAuthGone = await request.post('/api/v1/auth/email/start', {
			data: { email: freeEmail }
		});
		expect(emailAuthGone.status()).toBe(404);

		// Setup page shows honest callout when signed out instead of failing opaquely
		await page.goto('/setup', { waitUntil: 'networkidle' });
		await expect(
			page.getByText(/Sign in & subscribe to solve custom spots on feltprep\.com/i)
		).toBeVisible();

		// Sign in via real Google OAuth + PKCE + JWKS callback as a non-subscribed member -> receives 402 on solve & 403 on admin
		await signInWithGoogle(page, freeEmail);
		await expect(page.getByTestId('account-pill')).toContainText('Free');

		const apiStatuses = await page.evaluate(async () => {
			const solveRes = await fetch('/api/v1/solves', {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({
					config: {
						board: 'Qs Jh 2h 8c 4d',
						oop_range: 'AA,KK',
						ip_range: 'QQ,JJ',
						starting_pot: 10,
						effective_stack: 20
					}
				})
			});
			const adminRes = await fetch('/api/v1/admin/overview');
			return { solve: solveRes.status, admin: adminRes.status };
		});
		expect(apiStatuses.solve).toBe(402);
		expect(apiStatuses.admin).toBe(403);

		// Audit open Account modal for WCAG 2.2 AA before signing out
		await page.getByTestId('account-pill').click();
		const dialog = page.getByRole('dialog');
		await expect(dialog).toBeVisible();
		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations, JSON.stringify(axe.violations, null, 2)).toEqual([]);

		await dialog.getByRole('button', { name: 'Sign Out' }).click();
		await expect(page.getByRole('button', { name: 'Sign In', exact: true })).toBeVisible();
	});

	test('runs full super-admin workflow for stephenvsawyer@gmail.com: Google OAuth, admin overview, preflight refusal, river & turn SSE solves, flop cancel, rename/reload/reopen, and JSON export/import round-trip', async ({
		page
	}, testInfo) => {
		test.setTimeout(120_000);
		const tagSuffix = `${testInfo.project.name}-${Date.now()}`;
		const consoleErrors: string[] = [];
		const pageErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});
		page.on('pageerror', (err) => pageErrors.push(err.message));

		await page.goto('/setup', { waitUntil: 'networkidle' });
		await signInWithGoogle(page, OWNER_EMAIL);
		await expect(page.getByTestId('account-pill')).toContainText('Super Admin');

		// Verify Super Admin account sheet & live Site Overview pass WCAG 2.2 AA
		await page.getByTestId('account-pill').click();
		const adminDialog = page.getByRole('dialog');
		await expect(adminDialog.getByText(/Super Admin · Full Access/i)).toBeVisible();
		await expect(adminDialog.getByText(/Unlimited/i)).toBeVisible();
		await expect(adminDialog.getByTestId('admin-overview')).toBeVisible();
		const adminAxe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(adminAxe.violations, JSON.stringify(adminAxe.violations, null, 2)).toEqual([]);
		await adminDialog.getByRole('button', { name: 'Close' }).click();

		// 1. Memory preflight refusal on oversized flop tree (512 MiB test budget)
		await page.getByRole('button', { name: 'Clear Board' }).click();
		await page.locator('button.fp-card-pick-btn[data-card="Qs"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="Jh"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="2h"]').click();
		await page.getByLabel('OOP Range (Out of Position)', { exact: true }).fill('random');
		await page.getByLabel('IP Range (In Position)', { exact: true }).fill('random');
		await page.getByRole('button', { name: 'Deep' }).click();

		await expect(page.getByText(/too large|budget|exceeds/i).first()).toBeVisible({
			timeout: 15_000
		});
		await expect(page.getByRole('button', { name: /^Solve Spot/i })).toBeDisabled();

		// 2. Custom River solve with live SSE exploitability -> opens straight in Study Workbench
		await page.locator('button.fp-card-pick-btn[data-card="8c"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="4d"]').click();
		await page.getByLabel('OOP Range (Out of Position)', { exact: true }).fill('AA,KK,QQ,AKs');
		await page.getByLabel('IP Range (In Position)', { exact: true }).fill('JJ,TT,AQs,KQs');
		await page.getByRole('button', { name: 'Simple' }).click();

		// Open Advanced controls to set crisp fast iteration/report cadence
		await page.locator('summary.fp-details-summary').click();
		await page.getByLabel(/Max Iterations/i).fill('40');
		await page.getByLabel(/Report Every/i).fill('10');

		await expect(page.getByText(/fits:/i)).toBeVisible({ timeout: 10_000 });
		await expect(page.getByRole('button', { name: /^Solve Spot/i })).toBeEnabled();
		await page.getByRole('button', { name: /^Solve Spot/i }).click();

		// Converges & navigates straight into Study Workbench for the new river solution
		await expect(page).toHaveURL(/\/\?sol=/, { timeout: 25_000 });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);
		await expect(page.getByRole('button', { name: 'Solve Deeper' })).toBeVisible();
		const riverSolId = new URL(page.url()).searchParams.get('sol')!;
		expect(riverSolId).toBeTruthy();

		// 3. Custom Turn solve with live SSE exploitability
		await page.goto('/setup', { waitUntil: 'networkidle' });
		await page.getByLabel('OOP Range (Out of Position)', { exact: true }).fill('AA,KK,QQ');
		await page.getByLabel('IP Range (In Position)', { exact: true }).fill('JJ,TT,AQs');
		await page.getByRole('button', { name: 'Simple' }).click();
		await page.locator('summary.fp-details-summary').click();
		await page.getByLabel(/Max Iterations/i).fill('30');
		await page.getByLabel(/Report Every/i).fill('10');
		await expect(page.getByText(/fits:/i)).toBeVisible({ timeout: 10_000 });
		await page.getByRole('button', { name: /^Solve Spot/i }).click();

		await expect(page).toHaveURL(/\/\?sol=/, { timeout: 30_000 });
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// 4. Mid-run cancel of a Flop solve
		await page.goto('/setup', { waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'Clear Board' }).click();
		await page.locator('button.fp-card-pick-btn[data-card="Qs"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="Jh"]').click();
		await page.locator('button.fp-card-pick-btn[data-card="2h"]').click();
		await page
			.getByLabel('OOP Range (Out of Position)', { exact: true })
			.fill('77+,ATs+,KJs+,QJs,AQo+');
		await page.getByLabel('IP Range (In Position)', { exact: true }).fill('88+,ATs+,KQs,AQo+');
		await page.getByRole('button', { name: 'Simple' }).click();
		await page.locator('summary.fp-details-summary').click();
		await page.getByLabel('Raise Cap / Street').fill('0');
		await page.getByLabel('Storage Precision').selectOption('i16');
		await page.getByLabel(/Target Exploitability/i).fill('0.01');
		await page.getByLabel(/Max Iterations/i).fill('2000');
		await page.getByLabel(/Report Every/i).fill('10');

		await expect(page.getByText(/fits:/i)).toBeVisible({ timeout: 15_000 });
		await page.getByRole('button', { name: /^Solve Spot/i }).click();

		const cancelBtn = page.getByRole('button', { name: 'Cancel Solve' });
		await expect(cancelBtn).toBeVisible({ timeout: 10_000 });
		await cancelBtn.click();
		await expect(page.getByRole('heading', { name: 'Solve cancelled' })).toBeVisible({
			timeout: 25_000
		});

		// 5. Save/Rename/Tag/Notes in Library -> page reload -> instant reopen
		await page.goto('/library', { waitUntil: 'networkidle' });
		await page.getByLabel('Collection').selectOption('mine');
		await page.getByLabel('Starting Street').selectOption('river');
		const riverCard = page.locator(`article.fp-solution-card[data-solution-id="${riverSolId}"]`);
		await expect(riverCard).toBeVisible();

		const customTitle = `Custom River Study ${tagSuffix}`;
		await riverCard.getByRole('button', { name: 'Rename / Notes' }).click();
		await riverCard.getByLabel('Title').fill(customTitle);
		await riverCard.getByLabel('Tags').fill(`e2e, river-check`);
		await riverCard.getByLabel('Notes').fill('Verified live SSE solve and rename');
		await riverCard.getByRole('button', { name: 'Save', exact: true }).click();
		await expect(page.getByRole('heading', { name: customTitle })).toBeVisible();

		// Reload library and reopen instantaneously into Study Workbench
		await page.reload({ waitUntil: 'networkidle' });
		await page.getByLabel(/Search/i).fill(customTitle);
		const reopenedCard = page.locator('article.fp-solution-card', { hasText: customTitle });
		await expect(reopenedCard).toBeVisible();
		await reopenedCard.getByRole('button', { name: 'Open Study' }).click();
		await expect(page.getByRole('heading', { name: customTitle })).toBeVisible();
		await expect(page.locator('.fp-mcell')).toHaveCount(169);

		// 6. CLI-compatible JSON export -> upload/import round-trip + tampered structure-guard rejection
		const exportedJson = await page.evaluate(async (id) => {
			const res = await fetch(`/api/v1/solutions/${encodeURIComponent(id)}/export?format=json`);
			if (!res.ok) throw new Error(`export failed: ${res.status}`);
			return res.text();
		}, riverSolId);

		await page.goto('/library', { waitUntil: 'networkidle' });
		const importedTitle = `Imported JSON ${tagSuffix}`;
		await page.locator('#import-file').setInputFiles({
			name: 'river-export.json',
			mimeType: 'application/json',
			buffer: Buffer.from(exportedJson, 'utf8')
		});
		await page.getByLabel('Optional Title').fill(importedTitle);
		await page.getByLabel(/Optional Tags/i).fill('cli-import, roundtrip');
		await page.getByRole('button', { name: 'Upload & Validate Solution' }).click();
		await expect(page.getByText(/passing structure validation/i)).toBeVisible({ timeout: 15_000 });
		await expect(page.getByRole('heading', { name: importedTitle })).toBeVisible();

		// Zero unexpected console/page errors across the entire positive workflow
		expect(consoleErrors).toEqual([]);
		expect(pageErrors).toEqual([]);

		// Tampered JSON triggers structure guard error clearly (expected HTTP 422)
		const tampered = JSON.parse(exportedJson) as { nodes?: unknown[] };
		tampered.nodes = [];
		await page.locator('#import-file').setInputFiles({
			name: 'tampered.json',
			mimeType: 'application/json',
			buffer: Buffer.from(JSON.stringify(tampered), 'utf8')
		});
		await page.getByRole('button', { name: 'Upload & Validate Solution' }).click();
		await expect(page.locator('.fp-alert-error')).toBeVisible({ timeout: 10_000 });

		// Clean WCAG 2.2 AA audit on /library and /setup
		for (const route of ['/library', '/setup']) {
			await page.goto(route, { waitUntil: 'networkidle' });
			const axe = await new AxeBuilder({ page })
				.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
				.analyze();
			expect(axe.violations, `${route}: ${JSON.stringify(axe.violations, null, 2)}`).toEqual([]);
		}

		expect(pageErrors).toEqual([]);
	});
});
