#!/usr/bin/env node
/**
 * Playwright E2E server harness (`P2.4`):
 * 1. Starts a local in-process mock Google OIDC + JWKS provider (ES256 JWTs + real
 *    PKCE S256 verification + account chooser for `stephenvsawyer@gmail.com` Super Admin
 *    and custom free accounts).
 * 2. Boots the real compiled `feltprep-api` binary in `hosted` mode against a disposable
 *    PostgreSQL 18 test schema, serving `web/build` with strict CSP, seeding all curated
 *    examples (`solutions/examples/*.fpsol`), and configuring
 *    `FELTPREP_OWNER_EMAILS=stephenvsawyer@gmail.com`.
 */

import { spawn, spawnSync } from 'node:child_process';
import { createHash, generateKeyPairSync, randomBytes, sign as cryptoSign } from 'node:crypto';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(__dirname, '..');
const REPO_ROOT = resolve(WEB_ROOT, '..');
const BUILD_DIR = join(WEB_ROOT, 'build');
const EXAMPLES_DIR = join(REPO_ROOT, 'solutions/examples');
const PORT = Number(process.env.PORT ?? '4173');
const HOST = '127.0.0.1';
const OAUTH_CLIENT_ID = 'feltprep-e2e-google-client';
const OAUTH_CLIENT_SECRET = 'feltprep-e2e-google-secret';
const OAUTH_ISSUER = 'https://accounts.google.com';
const OAUTH_KID = 'e2e-es256-1';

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

// -----------------------------------------------------------------------------
// In-process Mock Google OIDC + ES256 JWKS provider (real PKCE S256 verification)
// -----------------------------------------------------------------------------
const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const exportedJwk = publicKey.export({ format: 'jwk' });
const jwksBody = JSON.stringify({
	keys: [
		{
			kty: 'EC',
			crv: 'P-256',
			use: 'sig',
			alg: 'ES256',
			kid: OAUTH_KID,
			x: exportedJwk.x,
			y: exportedJwk.y
		}
	]
});

function b64url(input) {
	return Buffer.from(input).toString('base64url');
}

function signEs256Jwt(claims) {
	const header = b64url(JSON.stringify({ alg: 'ES256', typ: 'JWT', kid: OAUTH_KID }));
	const payload = b64url(JSON.stringify(claims));
	const signingInput = `${header}.${payload}`;
	const sig = cryptoSign('sha256', Buffer.from(signingInput), {
		key: privateKey,
		dsaEncoding: 'ieee-p1363'
	});
	return `${signingInput}.${sig.toString('base64url')}`;
}

function escapeHtml(s) {
	return String(s)
		.replaceAll('&', '&amp;')
		.replaceAll('<', '&lt;')
		.replaceAll('>', '&gt;')
		.replaceAll('"', '&quot;');
}

const pendingAuth = new Map();
const issuedCodes = new Map();

function readBody(req) {
	return new Promise((resolveBody, rejectBody) => {
		const chunks = [];
		req.on('data', (c) => chunks.push(c));
		req.on('end', () => resolveBody(Buffer.concat(chunks).toString('utf8')));
		req.on('error', rejectBody);
	});
}

const oidcServer = createServer(async (req, res) => {
	const url = new URL(req.url || '/', `http://${HOST}`);
	if (req.method === 'GET' && url.pathname === '/jwks') {
		res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
		res.end(jwksBody);
		return;
	}

	if (req.method === 'GET' && url.pathname === '/auth') {
		const clientId = url.searchParams.get('client_id') || '';
		const redirectUri = url.searchParams.get('redirect_uri') || '';
		const state = url.searchParams.get('state') || '';
		const nonce = url.searchParams.get('nonce') || '';
		const codeChallenge = url.searchParams.get('code_challenge') || '';
		const codeChallengeMethod = url.searchParams.get('code_challenge_method') || '';
		if (clientId !== OAUTH_CLIENT_ID || !redirectUri || !state || codeChallengeMethod !== 'S256') {
			res.writeHead(400, { 'content-type': 'text/plain' });
			res.end('invalid oauth request');
			return;
		}
		const reqId = randomBytes(16).toString('base64url');
		pendingAuth.set(reqId, { redirectUri, state, nonce, codeChallenge, at: Date.now() });

		const ownerApprove = `/approve?req=${encodeURIComponent(reqId)}&email=${encodeURIComponent('stephenvsawyer@gmail.com')}&name=${encodeURIComponent('Stephen Sawyer')}`;
		const html = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Mock Google Sign-In</title></head>
<body>
  <main>
    <h1>Choose a Google Account (E2E Mock OIDC)</h1>
    <p><a data-testid="mock-google-owner" href="${ownerApprove}">stephenvsawyer@gmail.com (Super Admin)</a></p>
    <form method="GET" action="/approve">
      <input type="hidden" name="req" value="${escapeHtml(reqId)}" />
      <label for="mock-email">Custom Google Account Email</label>
      <input id="mock-email" name="email" type="email" required />
      <label for="mock-name">Display Name</label>
      <input id="mock-name" name="name" type="text" value="Test Member" />
      <button type="submit">Continue as Google User</button>
    </form>
  </main>
</body>
</html>`;
		res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
		res.end(html);
		return;
	}

	if (req.method === 'GET' && url.pathname === '/approve') {
		const reqId = url.searchParams.get('req') || '';
		const email = (url.searchParams.get('email') || '').trim();
		const name = (url.searchParams.get('name') || 'Google User').trim();
		const pending = pendingAuth.get(reqId);
		if (!pending || !email) {
			res.writeHead(400, { 'content-type': 'text/plain' });
			res.end('expired or invalid auth request');
			return;
		}
		pendingAuth.delete(reqId);
		const code = randomBytes(24).toString('base64url');
		issuedCodes.set(code, {
			...pending,
			email,
			name,
			sub: `mock-google-${email.toLowerCase()}`
		});
		const cb = new URL(pending.redirectUri);
		cb.searchParams.set('code', code);
		cb.searchParams.set('state', pending.state);
		res.writeHead(302, { location: cb.toString(), 'cache-control': 'no-store' });
		res.end();
		return;
	}

	if (req.method === 'POST' && url.pathname === '/token') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const code = params.get('code') || '';
		const clientId = params.get('client_id') || '';
		const clientSecret = params.get('client_secret') || '';
		const redirectUri = params.get('redirect_uri') || '';
		const codeVerifier = params.get('code_verifier') || '';
		const entry = issuedCodes.get(code);
		issuedCodes.delete(code);

		if (
			!entry ||
			clientId !== OAUTH_CLIENT_ID ||
			clientSecret !== OAUTH_CLIENT_SECRET ||
			redirectUri !== entry.redirectUri
		) {
			res.writeHead(400, { 'content-type': 'application/json' });
			res.end(JSON.stringify({ error: 'invalid_grant' }));
			return;
		}
		const computedChallenge = createHash('sha256').update(codeVerifier).digest('base64url');
		if (computedChallenge !== entry.codeChallenge) {
			res.writeHead(400, { 'content-type': 'application/json' });
			res.end(JSON.stringify({ error: 'invalid_grant', error_description: 'PKCE mismatch' }));
			return;
		}
		const now = Math.floor(Date.now() / 1000);
		const idToken = signEs256Jwt({
			iss: OAUTH_ISSUER,
			aud: OAUTH_CLIENT_ID,
			iat: now,
			exp: now + 300,
			sub: entry.sub,
			email: entry.email,
			email_verified: true,
			name: entry.name,
			nonce: entry.nonce
		});
		res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
		res.end(
			JSON.stringify({
				id_token: idToken,
				access_token: 'mock-google-access-token',
				token_type: 'Bearer',
				expires_in: 300
			})
		);
		return;
	}

	res.writeHead(404, { 'content-type': 'text/plain' });
	res.end('not found');
});

await new Promise((resolveListen, rejectListen) => {
	oidcServer.once('error', rejectListen);
	oidcServer.listen(0, HOST, resolveListen);
});
const oidcPort = oidcServer.address().port;

const dataDir = mkdtempSync(join(tmpdir(), 'feltprep-e2e-'));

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
	FELTPREP_OWNER_EMAILS: 'stephenvsawyer@gmail.com',
	FELTPREP_GOOGLE_CLIENT_ID: OAUTH_CLIENT_ID,
	FELTPREP_GOOGLE_CLIENT_SECRET: OAUTH_CLIENT_SECRET,
	FELTPREP_GOOGLE_AUTH_URL: `http://${HOST}:${oidcPort}/auth`,
	FELTPREP_GOOGLE_TOKEN_URL: `http://${HOST}:${oidcPort}/token`,
	FELTPREP_GOOGLE_JWKS_URL: `http://${HOST}:${oidcPort}/jwks`,
	FELTPREP_GOOGLE_ISSUERS: OAUTH_ISSUER,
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

child.stdout.on('data', (chunk) => process.stdout.write(chunk));
child.stderr.on('data', (chunk) => process.stderr.write(chunk));

let shuttingDown = false;
function cleanup(signal) {
	if (shuttingDown) return;
	shuttingDown = true;
	oidcServer.close();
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
	oidcServer.close();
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
