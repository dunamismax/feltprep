#!/usr/bin/env node
/**
 * Minimal static file server for `web/build/` used by Playwright E2E tests.
 * Sends FeltPrep's strict production CSP and security headers so browser E2E
 * verifies zero CSP violations in Chromium, Firefox, and WebKit.
 */

import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const BUILD_DIR = resolve(__dirname, '../build');
const HOST = '127.0.0.1';
const PORT = Number(process.env.PORT ?? '4173');

const MIME = {
	'.html': 'text/html; charset=utf-8',
	'.js': 'text/javascript; charset=utf-8',
	'.css': 'text/css; charset=utf-8',
	'.svg': 'image/svg+xml',
	'.json': 'application/json; charset=utf-8',
	'.png': 'image/png',
	'.wasm': 'application/wasm'
};

const STRICT_CSP =
	"default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; frame-ancestors 'none'";

function resolvePath(urlPath) {
	const clean = normalize(decodeURIComponent(urlPath.split('?')[0] ?? '/')).replace(/^\/+/, '');
	const candidate = resolve(BUILD_DIR, clean);
	if (!candidate.startsWith(BUILD_DIR)) {
		return null;
	}
	if (existsSync(candidate) && statSync(candidate).isFile()) {
		return candidate;
	}
	const htmlCandidate = `${candidate}.html`;
	if (existsSync(htmlCandidate) && statSync(htmlCandidate).isFile()) {
		return htmlCandidate;
	}
	const indexCandidate = join(candidate, 'index.html');
	if (existsSync(indexCandidate) && statSync(indexCandidate).isFile()) {
		return indexCandidate;
	}
	const fallback = join(BUILD_DIR, '200.html');
	return existsSync(fallback) ? fallback : null;
}

const server = createServer((req, res) => {
	const file = resolvePath(req.url ?? '/');
	if (!file) {
		res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
		res.end('Not found');
		return;
	}
	const ext = extname(file);
	const body = readFileSync(file);
	res.writeHead(200, {
		'content-type': MIME[ext] ?? 'application/octet-stream',
		'content-security-policy': STRICT_CSP,
		'x-content-type-options': 'nosniff',
		'x-frame-options': 'DENY'
	});
	res.end(body);
});

server.listen(PORT, HOST, () => {
	console.log(`Serving web/build with strict CSP at http://${HOST}:${PORT}`);
});
