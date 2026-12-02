#!/usr/bin/env node
/**
 * Playwright E2E server harness (`P2.4`):
 * Boots the real compiled `feltprep-api` binary in `hosted` mode against a disposable
 * PostgreSQL 18 test database, serving `web/build` with strict CSP, seeding all curated
 * examples (`solutions/examples/*.fpsol`), and recording dev-transport login OTPs /
 * magic links into `artifacts/e2e-mailbox.json` for browser E2E authentication tests.
 */

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(__dirname, '..');
const REPO_ROOT = resolve(WEB_ROOT, '..');
const BUILD_DIR = join(WEB_ROOT, 'build');
const EXAMPLES_DIR = join(REPO_ROOT, 'solutions/examples');
const ARTIFACTS_DIR = join(REPO_ROOT, 'artifacts');
const MAILBOX_PATH = process.env.FELTPREP_E2E_MAILBOX || join(ARTIFACTS_DIR, 'e2e-mailbox.json');
const PORT = Number(process.env.PORT ?? '4173');
const HOST = '127.0.0.1';

const apiBin = process.env.FELTPREP_API_BIN || join(REPO_ROOT, 'target/release/feltprep-api');

if (!existsSync(apiBin)) {
	console.error(
		`Missing feltprep-api binary at ${apiBin}. Build it first with:\n  cargo build --release -p feltprep-server --locked`
	);
	process.exit(1);
}

const rawDbUrl =
	process.env.FELTPREP_E2E_DATABASE_URL ||
	process.env.FELTPREP_TEST_DATABASE_URL ||
	process.env.DATABASE_URL ||
	'postgres://localhost/feltprep_test';

// Safety guard: refuse to touch any database whose name does not contain "test".
let parsedDb;
try {
	parsedDb = new URL(rawDbUrl);
} catch {
	console.error('Invalid E2E database URL.');
	process.exit(1);
}
const dbName = parsedDb.pathname.replace(/^\/+/, '');
if (!dbName.toLowerCase().includes('test')) {
	console.error(`Refusing to run E2E against non-test database "${dbName}".`);
	process.exit(1);
}

// Isolate E2E tables in a clean PostgreSQL schema when `psql` is available.
const schemaName = 'e2e_pw';
let effectiveDbUrl = rawDbUrl;
const psqlCheck = spawnSync(
	'psql',
	[
		rawDbUrl,
		'-v',
		'ON_ERROR_STOP=1',
		'-c',
		`DROP SCHEMA IF EXISTS ${schemaName} CASCADE; CREATE SCHEMA ${schemaName};`
	],
	{ stdio: 'pipe', encoding: 'utf8' }
);
if (psqlCheck.status === 0) {
	const u = new URL(rawDbUrl);
	u.searchParams.set('options', `-c search_path=${schemaName}`);
	effectiveDbUrl = u.toString();
} else if (psqlCheck.error && psqlCheck.error.code !== 'ENOENT') {
	console.error(`psql schema setup failed: ${psqlCheck.stderr || psqlCheck.error.message}`);
	process.exit(1);
}

const dataDir = mkdtempSync(join(tmpdir(), 'feltprep-e2e-'));
mkdirSync(ARTIFACTS_DIR, { recursive: true });
const mailbox = [];
function flushMailbox() {
	writeFileSync(MAILBOX_PATH, `${JSON.stringify(mailbox, null, 2)}\n`, 'utf8');
}
flushMailbox();

const env = {
	...process.env,
	DATABASE_URL: effectiveDbUrl,
	FELTPREP_MODE: 'hosted',
	FELTPREP_AUTO_MIGRATE: '1',
	FELTPREP_BIND: `${HOST}:${PORT}`,
	FELTPREP_PUBLIC_URL: `http://${HOST}:${PORT}`,
	FELTPREP_STATIC_DIR: BUILD_DIR,
	FELTPREP_DATA_DIR: dataDir,
	FELTPREP_EXAMPLES_DIR: EXAMPLES_DIR,
	FELTPREP_OWNER_EMAILS:
		'owner@feltprep.test,owner-chromium@feltprep.test,owner-chromium-phone@feltprep.test,owner-firefox@feltprep.test,owner-webkit@feltprep.test,owner-webkit-phone@feltprep.test',
	FELTPREP_MAX_SOLVE_MEM_MB: '512',
	FELTPREP_CACHE_MEM_MB: '256',
	FELTPREP_MAX_CONCURRENT_SOLVES: '1',
	FELTPREP_MAX_QUEUE_LEN: '8',
	FELTPREP_RATE_LIMIT_PER_MIN: '60000',
	FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN: '6000',
	FELTPREP_AUTH_RATE_LIMIT_PER_MIN: '6000',
	FELTPREP_LOG: process.env.FELTPREP_LOG || 'info,sqlx=warn,tower_http=warn'
};

const child = spawn(apiBin, ['serve'], {
	env,
	stdio: ['ignore', 'pipe', 'pipe']
});

const EMAIL_RE = /recipient=(\S+)\s+otp=(\d{6})\s+magic_link=(\S+)/;
let stderrBuf = '';

function processLogChunk(chunk, stream) {
	const text = chunk.toString('utf8');
	stream.write(text);
	stderrBuf += text;
	const lines = stderrBuf.split(/\r?\n/);
	stderrBuf = lines.pop() ?? '';
	for (const line of lines) {
		const m = EMAIL_RE.exec(line);
		if (m) {
			mailbox.push({
				recipient: m[1],
				otp: m[2],
				magic_link: m[3],
				at: new Date().toISOString()
			});
			flushMailbox();
		}
	}
}

child.stdout.on('data', (chunk) => process.stdout.write(chunk));
child.stderr.on('data', (chunk) => processLogChunk(chunk, process.stderr));

let shuttingDown = false;
function cleanup(signal) {
	if (shuttingDown) return;
	shuttingDown = true;
	if (!child.killed) {
		child.kill(signal || 'SIGTERM');
	}
	try {
		rmSync(dataDir, { recursive: true, force: true });
	} catch {
		// best effort
	}
}

process.on('SIGINT', () => cleanup('SIGINT'));
process.on('SIGTERM', () => cleanup('SIGTERM'));

child.on('exit', (code, signal) => {
	try {
		rmSync(dataDir, { recursive: true, force: true });
	} catch {
		// best effort
	}
	if (signal) {
		process.exit(0);
	}
	process.exit(code ?? 1);
});
