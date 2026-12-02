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
import {
	createHash,
	createHmac,
	generateKeyPairSync,
	randomBytes,
	sign as cryptoSign
} from 'node:crypto';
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
const STRIPE_SECRET_KEY = 'sk_test_feltprep_e2e';
const STRIPE_WEBHOOK_SECRET = 'whsec_feltprep_e2e_signing_secret';
const STRIPE_PRICE_MONTHLY = 'price_e2e_monthly';
const STRIPE_PRICE_ANNUAL = 'price_e2e_annual';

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

// -----------------------------------------------------------------------------
// In-process Mock Stripe API + Checkout/Portal UI + HMAC-SHA256 Webhook Sender
// -----------------------------------------------------------------------------
let stripeSeq = 0;
const stripeCustomers = new Map();
const stripeCheckoutSessions = new Map();
const stripePortalSessions = new Map();
const stripeSubscriptionsByCustomer = new Map();

function signStripeWebhook(payloadStr) {
	const ts = Math.floor(Date.now() / 1000);
	const sig = createHmac('sha256', STRIPE_WEBHOOK_SECRET)
		.update(`${ts}.${payloadStr}`)
		.digest('hex');
	return `t=${ts},v1=${sig}`;
}

async function deliverStripeWebhook(eventType, object) {
	const event = {
		id: `evt_e2e_${++stripeSeq}_${randomBytes(6).toString('hex')}`,
		type: eventType,
		data: { object }
	};
	const payload = JSON.stringify(event);
	const resp = await fetch(`http://${HOST}:${PORT}/api/v1/billing/webhook`, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			'stripe-signature': signStripeWebhook(payload),
			origin: 'https://stripe.com'
		},
		body: payload
	});
	if (!resp.ok) {
		const text = await resp.text();
		throw new Error(`Webhook ${eventType} failed (${resp.status}): ${text}`);
	}
}

const stripeServer = createServer(async (req, res) => {
	const url = new URL(req.url || '/', `http://${HOST}`);
	const stripeBase = `http://${HOST}:${stripeServer.address().port}`;

	if (req.method === 'POST' && url.pathname === '/v1/customers') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const id = `cus_e2e_${++stripeSeq}`;
		stripeCustomers.set(id, {
			id,
			email: params.get('email') || '',
			userId: params.get('metadata[user_id]') || ''
		});
		res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
		res.end(JSON.stringify({ id }));
		return;
	}

	if (req.method === 'POST' && url.pathname === '/v1/checkout/sessions') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const id = `cs_e2e_${++stripeSeq}`;
		const session = {
			id,
			customer: params.get('customer') || '',
			priceId: params.get('line_items[0][price]') || STRIPE_PRICE_MONTHLY,
			userId: params.get('client_reference_id') || params.get('metadata[user_id]') || '',
			successUrl: params.get('success_url') || `http://${HOST}:${PORT}/pricing?checkout=success`,
			cancelUrl: params.get('cancel_url') || `http://${HOST}:${PORT}/pricing?checkout=cancel`
		};
		stripeCheckoutSessions.set(id, session);
		res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
		res.end(
			JSON.stringify({
				id,
				url: `${stripeBase}/mock-checkout?session=${encodeURIComponent(id)}`
			})
		);
		return;
	}

	if (req.method === 'POST' && url.pathname === '/v1/billing_portal/sessions') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const id = `bps_e2e_${++stripeSeq}`;
		const portal = {
			id,
			customer: params.get('customer') || '',
			returnUrl: params.get('return_url') || `http://${HOST}:${PORT}/pricing?portal=return`
		};
		stripePortalSessions.set(id, portal);
		res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
		res.end(
			JSON.stringify({
				url: `${stripeBase}/mock-portal?id=${encodeURIComponent(id)}`
			})
		);
		return;
	}

	if (req.method === 'GET' && url.pathname === '/mock-checkout') {
		const id = url.searchParams.get('session') || '';
		const session = stripeCheckoutSessions.get(id);
		if (!session) {
			res.writeHead(404, { 'content-type': 'text/plain' });
			res.end('unknown checkout session');
			return;
		}
		const planLabel = session.priceId === STRIPE_PRICE_ANNUAL ? 'Annual' : 'Monthly';
		const html = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Mock Stripe Checkout</title></head>
<body>
  <main>
    <h1>Stripe Checkout (E2E Mock)</h1>
    <p>Plan: <strong>${escapeHtml(planLabel)}</strong> (${escapeHtml(session.priceId)})</p>
    <form method="POST" action="/mock-checkout/complete">
      <input type="hidden" name="session" value="${escapeHtml(id)}" />
      <button type="submit" data-testid="mock-stripe-pay">Complete Subscription Payment</button>
    </form>
    <p><a data-testid="mock-stripe-cancel" href="${escapeHtml(session.cancelUrl)}">Cancel Checkout</a></p>
  </main>
</body>
</html>`;
		res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
		res.end(html);
		return;
	}

	if (req.method === 'POST' && url.pathname === '/mock-checkout/complete') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const id = params.get('session') || '';
		const session = stripeCheckoutSessions.get(id);
		if (!session) {
			res.writeHead(404, { 'content-type': 'text/plain' });
			res.end('unknown checkout session');
			return;
		}
		const subId = `sub_e2e_${++stripeSeq}`;
		const periodEnd = Math.floor(Date.now() / 1000) + 86_400 * 30;
		stripeSubscriptionsByCustomer.set(session.customer, {
			id: subId,
			customer: session.customer,
			userId: session.userId,
			priceId: session.priceId,
			periodEnd
		});
		try {
			await deliverStripeWebhook('checkout.session.completed', {
				id: session.id,
				mode: 'subscription',
				customer: session.customer,
				subscription: subId,
				client_reference_id: session.userId,
				payment_status: 'paid'
			});
			await deliverStripeWebhook('customer.subscription.created', {
				id: subId,
				customer: session.customer,
				status: 'active',
				current_period_end: periodEnd,
				cancel_at_period_end: false,
				metadata: { user_id: session.userId },
				items: { data: [{ price: { id: session.priceId } }] }
			});
		} catch (err) {
			res.writeHead(500, { 'content-type': 'text/plain' });
			res.end(String(err));
			return;
		}
		res.writeHead(302, { location: session.successUrl, 'cache-control': 'no-store' });
		res.end();
		return;
	}

	if (req.method === 'GET' && url.pathname === '/mock-portal') {
		const id = url.searchParams.get('id') || '';
		const portal = stripePortalSessions.get(id);
		if (!portal) {
			res.writeHead(404, { 'content-type': 'text/plain' });
			res.end('unknown portal session');
			return;
		}
		const html = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Mock Stripe Customer Portal</title></head>
<body>
  <main>
    <h1>Stripe Customer Portal (E2E Mock)</h1>
    <form method="POST" action="/mock-portal/action">
      <input type="hidden" name="id" value="${escapeHtml(id)}" />
      <button type="submit" name="action" value="payment_failed" data-testid="mock-portal-payment-failed">Simulate Payment Failed</button>
      <button type="submit" name="action" value="restore_active" data-testid="mock-portal-restore">Restore Active Subscription</button>
      <button type="submit" name="action" value="cancel_sub" data-testid="mock-portal-cancel-sub">Cancel Subscription</button>
    </form>
    <p><a data-testid="mock-portal-return" href="${escapeHtml(portal.returnUrl)}">Return to FeltPrep</a></p>
  </main>
</body>
</html>`;
		res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
		res.end(html);
		return;
	}

	if (req.method === 'POST' && url.pathname === '/mock-portal/action') {
		const raw = await readBody(req);
		const params = new URLSearchParams(raw);
		const id = params.get('id') || '';
		const action = params.get('action') || '';
		const portal = stripePortalSessions.get(id);
		if (!portal) {
			res.writeHead(404, { 'content-type': 'text/plain' });
			res.end('unknown portal session');
			return;
		}
		const sub = stripeSubscriptionsByCustomer.get(portal.customer);
		try {
			if (action === 'payment_failed') {
				await deliverStripeWebhook('invoice.payment_failed', {
					id: `in_e2e_${++stripeSeq}`,
					customer: portal.customer,
					subscription: sub?.id || null
				});
			} else if (action === 'restore_active') {
				await deliverStripeWebhook('customer.subscription.updated', {
					id: sub?.id || `sub_e2e_${++stripeSeq}`,
					customer: portal.customer,
					status: 'active',
					current_period_end: sub?.periodEnd || Math.floor(Date.now() / 1000) + 86_400 * 30,
					cancel_at_period_end: false,
					metadata: sub?.userId ? { user_id: sub.userId } : {},
					items: { data: [{ price: { id: sub?.priceId || STRIPE_PRICE_MONTHLY } }] }
				});
			} else if (action === 'cancel_sub') {
				await deliverStripeWebhook('customer.subscription.deleted', {
					id: sub?.id || `sub_e2e_${++stripeSeq}`,
					customer: portal.customer,
					status: 'canceled',
					metadata: sub?.userId ? { user_id: sub.userId } : {}
				});
			}
		} catch (err) {
			res.writeHead(500, { 'content-type': 'text/plain' });
			res.end(String(err));
			return;
		}
		res.writeHead(302, { location: portal.returnUrl, 'cache-control': 'no-store' });
		res.end();
		return;
	}

	res.writeHead(404, { 'content-type': 'text/plain' });
	res.end('not found');
});

await new Promise((resolveListen, rejectListen) => {
	stripeServer.once('error', rejectListen);
	stripeServer.listen(0, HOST, resolveListen);
});
const stripePort = stripeServer.address().port;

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
	STRIPE_SECRET_KEY,
	STRIPE_WEBHOOK_SECRET,
	STRIPE_PRICE_ID_MONTHLY: STRIPE_PRICE_MONTHLY,
	STRIPE_PRICE_ID_ANNUAL: STRIPE_PRICE_ANNUAL,
	STRIPE_API_BASE: `http://${HOST}:${stripePort}`,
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
	stripeServer.close();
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
	stripeServer.close();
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
