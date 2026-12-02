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

test.describe('Interactive Node Locking & Instant Max-Exploit Best Response (P3.2)', () => {
	test('locks combos by cells/category/range, runs all spread modes, previews Max-Exploit, and verifies WCAG 2.2 AA', async ({
		page
	}) => {
		const consoleErrors: string[] = [];
		page.on('console', (msg) => {
			if (msg.type() === 'error') consoleErrors.push(msg.text());
		});

		await page.goto('/', { waitUntil: 'networkidle' });

		// Switch to curated River example for crisp fast lock-fit & max-exploit responses
		await page.getByRole('button', { name: /River · Qs Jh 2h 8c 4d/i }).click();
		await expect(page.getByRole('heading', { name: /BTN vs BB · River SRP/i })).toBeVisible();

		// Open inline Lock Node studio (local editing works immediately, server compute gated behind Google sign-in under hosted mode)
		await page.getByRole('button', { name: 'Lock Node' }).click();
		const studio = page.locator('section[aria-label="Interactive node locking studio"]');
		await expect(studio).toBeVisible();

		// Verify zero WCAG 2.2 AA axe violations with Lock Studio open
		const axe = await new AxeBuilder({ page })
			.withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
			.analyze();
		expect(axe.violations).toEqual([]);

		// Unauthenticated Preview Max-Exploit prompts Sign-in sheet cleanly (D-5 / D-14)
		await studio.getByRole('button', { name: /100% X/i }).click();
		await studio.getByRole('button', { name: 'Preview Max-Exploit' }).click();
		const signInDialog = page.getByRole('dialog');
		await expect(signInDialog).toBeVisible();
		await signInDialog.getByRole('button', { name: 'Close' }).click();

		// Sign in as super-admin owner to unlock server-side Least Exploitable, Max-Exploit, and Re-solve
		await signInAsOwner(page);
		await page.getByRole('button', { name: /River · Qs Jh 2h 8c 4d/i }).click();
		await expect(page.getByRole('heading', { name: /BTN vs BB · River SRP/i })).toBeVisible();
		await page.getByRole('button', { name: 'Lock Node' }).click();
		await expect(studio).toBeVisible();

		// Select target combos by clicking 13x13 cells in Selected Cells scope
		await studio.getByRole('button', { name: /Selected Cells/i }).click();
		await page.locator('button.fp-mcell[data-hand="AA"]').click();
		await page.locator('button.fp-mcell[data-hand="KK"]').click();
		await expect(studio.getByRole('button', { name: /Selected Cells \(2\)/i })).toBeVisible();
		await expect(page.locator('button.fp-mcell[data-hand="AA"]')).toHaveClass(
			/fp-mcell-lock-target/
		);

		// Filter by Hand Category and Suit
		await studio.getByRole('button', { name: 'Hand Category' }).click();
		await expect(studio.locator('#lock-category-select')).toBeVisible();
		await studio.getByRole('button', { name: '♥' }).click();
		await studio.getByRole('button', { name: 'Any', exact: true }).click();

		// Switch back to Entire Range and test Proportional + Undo/Redo
		await studio.getByRole('button', { name: 'Entire Range' }).click();
		await studio.getByRole('button', { name: 'Proportional' }).click();

		// Apply 100% Check preset -> stages pending lock, updates breadcrumb badge & preview banner
		await studio.getByRole('button', { name: /100% X/i }).click();
		await expect(page.locator('.fp-badge-lock-pending').first()).toBeVisible();
		await expect(page.locator('.fp-lock-preview-banner')).toContainText('Previewing pending lock');

		// Verify Undo & Redo
		const undoBtn = studio.getByRole('button', { name: 'Undo' });
		const redoBtn = studio.getByRole('button', { name: 'Redo' });
		await expect(undoBtn).toBeEnabled();
		await undoBtn.click();
		await expect(page.locator('.fp-lock-preview-banner')).toHaveCount(0);
		await expect(redoBtn).toBeEnabled();
		await redoBtn.click();
		await expect(page.locator('.fp-lock-preview-banner')).toBeVisible();

		// Test Least EV Loss spread via linked numeric input (50% Check)
		await studio.getByRole('button', { name: 'Least EV Loss' }).click();
		const firstPctInput = studio.locator('input.fp-lock-pct-input').first();
		await firstPctInput.fill('50');
		await firstPctInput.dispatchEvent('change');
		await expect(studio.getByText(/Staged Locks \(1\)/i)).toBeVisible();

		// Test server-side Least Exploitable fit
		await studio.getByRole('button', { name: 'Least Exploitable' }).click();
		await studio.getByRole('button', { name: 'Compute Least Exploitable' }).click();
		await expect(studio.getByText(/Least Exploitable fit applied/i)).toBeVisible({
			timeout: 15000
		});

		// Lock OOP to 100% Check and run Instant Max-Exploit Best Response
		await studio.getByRole('button', { name: 'Direct Set' }).click();
		await studio.getByRole('button', { name: /100% X/i }).click();
		await studio.getByRole('button', { name: 'Preview Max-Exploit' }).click();

		const exploitPanel = studio.locator('.fp-exploit-panel');
		await expect(exploitPanel).toBeVisible({ timeout: 15000 });
		await expect(exploitPanel).toContainText(/Max-Exploit Best Response/i);
		await expect(exploitPanel).toContainText(/Exploit Gain/i);

		// Click first shifted counter-adjustment node -> renders Max-Exploit grid on main 13x13 matrix
		const firstShift = exploitPanel.locator('button.fp-shift-row').first();
		await expect(firstShift).toBeVisible();
		await firstShift.click();
		await expect(page.locator('.fp-lock-preview-banner')).toContainText(
			/Viewing .* Max-Exploit Best Response/i
		);
		await page.getByRole('button', { name: 'Exit Preview' }).click();
		await expect(page.locator('.fp-lock-preview-banner')).toContainText('Previewing pending lock');

		expect(consoleErrors).toEqual([]);
	});

	test('enforces strict spot-fingerprint provenance in Setup and completes Re-solve with Locks', async ({
		page
	}) => {
		test.setTimeout(90_000);

		await page.goto('/setup', { waitUntil: 'networkidle' });
		await signInAsOwner(page);

		// Pick 5-card river board: Qs Jh 2h 8c + 4d
		await page.locator('button.fp-card-pick-btn[data-card="4d"]').click();
		// Narrow ranges to tiny polarized river for ultra-fast E2E solve
		const oopText = page.getByLabel('OOP Range (Out of Position)', { exact: true });
		await oopText.fill('KK,A4s,A5s');
		const ipText = page.getByLabel('IP Range (In Position)', { exact: true });
		await ipText.fill('TT,JJ');

		// Open Advanced controls to set 100 max iterations for fast solve
		await page.locator('summary.fp-details-summary').click();
		await page.locator('#setup-iters').fill('100');
		await page.locator('#setup-report').fill('50');

		await page.getByRole('button', { name: /Solve Spot/i }).click();
		await expect(page).toHaveURL(/\/\?sol=/, { timeout: 30_000 });

		// Open Lock Node Studio, lock OOP to 100% Check, and test Open in Setup provenance guard
		await page.getByRole('button', { name: 'Lock Node' }).click();
		const studio = page.locator('section[aria-label="Interactive node locking studio"]');
		await studio.getByRole('button', { name: /100% X/i }).click();
		await studio.getByRole('button', { name: 'Open in Setup with Locks' }).click();

		await expect(page).toHaveURL(/\/setup/);
		const locksSection = page.locator(
			'section[aria-label="Staged node locks and spot provenance"]'
		);
		await expect(locksSection).toBeVisible();
		await expect(locksSection).toContainText('Spot provenance verified');

		// Edit Starting Pot -> lock must immediately flag STALE and be excluded (ERRORS.md #3)
		const potInput = page.locator('#setup-pot');
		const origPot = await potInput.inputValue();
		await potInput.fill(String(Number(origPot) + 5));
		await expect(locksSection).toContainText('Stale · Excluded');
		await expect(locksSection).toContainText(
			/Spot parameters changed since these locks were captured/i
		);

		// Revert Pot -> provenance becomes verified again!
		await potInput.fill(origPot);
		await expect(locksSection).toContainText('Spot provenance verified');

		// Navigate back to our solved river spot and run 1-click Re-solve with Locks
		await page.goBack({ waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'Lock Node' }).click();
		await page
			.locator('section[aria-label="Interactive node locking studio"]')
			.getByRole('button', { name: /100% X/i })
			.click();
		await page
			.locator('section[aria-label="Interactive node locking studio"]')
			.getByRole('button', { name: 'Re-solve with Locks' })
			.click();

		// Wait for child locked solution to open automatically with persisted Lock badges + Parent link
		await expect(page.getByText('1 Locked Node')).toBeVisible({ timeout: 30_000 });
		await expect(page.getByRole('button', { name: /← Parent Spot/i })).toBeVisible();
		await expect(page.locator('.fp-badge-i16', { hasText: 'Locked Node' })).toBeVisible();
	});
});
