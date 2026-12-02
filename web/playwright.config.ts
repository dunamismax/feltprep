import { defineConfig, devices } from '@playwright/test';

const liveUrl = process.env.LIVE_URL?.trim();

export default defineConfig({
	testDir: './e2e',
	testMatch: liveUrl ? /.*\.live\.ts$/ : /.*\.e2e\.ts$/,
	fullyParallel: false,
	forbidOnly: Boolean(process.env.CI),
	retries: process.env.CI ? 1 : 0,
	workers: process.env.CI ? 2 : 2,
	timeout: 60_000,
	reporter: process.env.CI ? 'list' : 'line',
	use: {
		baseURL: liveUrl || 'http://127.0.0.1:4173',
		trace: 'on-first-retry'
	},
	webServer: liveUrl
		? undefined
		: {
				command: 'node scripts/e2e-server.mjs',
				url: 'http://127.0.0.1:4173/healthz',
				reuseExistingServer: !process.env.CI,
				timeout: 60_000
			},
	projects: [
		{
			name: 'chromium',
			use: { ...devices['Desktop Chrome'] }
		},
		{
			name: 'chromium-phone',
			use: { ...devices['Pixel 7'] }
		},
		{
			name: 'firefox',
			use: { ...devices['Desktop Firefox'] }
		},
		{
			name: 'webkit',
			use: { ...devices['Desktop Safari'] }
		},
		{
			name: 'webkit-phone',
			use: { ...devices['iPhone 14'] }
		}
	]
});
