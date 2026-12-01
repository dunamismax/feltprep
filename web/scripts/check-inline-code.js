#!/usr/bin/env node
/**
 * Strict CSP build guard (`D-4`, AGENTS.md §8):
 * Fails if any built HTML in `web/build/` contains:
 *   - inline <script> without `src=`
 *   - inline <style> tags
 *   - inline `style="..."` or `style='...'` attributes
 *   - inline `on<event>=` DOM handler attributes
 * Also scans `web/src/**\/*.svelte` templates for forbidden `style=` attributes.
 */

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(__dirname, '..');
const BUILD_DIR = join(WEB_ROOT, 'build');
const SRC_DIR = join(WEB_ROOT, 'src');

function walk(dir, ext) {
	const out = [];
	for (const entry of readdirSync(dir)) {
		const full = join(dir, entry);
		const st = statSync(full);
		if (st.isDirectory()) {
			out.push(...walk(full, ext));
		} else if (entry.endsWith(ext)) {
			out.push(full);
		}
	}
	return out;
}

const violations = [];

// 1. Check every built HTML file
for (const file of walk(BUILD_DIR, '.html')) {
	const rel = relative(WEB_ROOT, file);
	const html = readFileSync(file, 'utf8');

	if (/<script(?![^>]*\bsrc=)[^>]*>/i.test(html)) {
		violations.push(`${rel}: inline <script> without src attribute`);
	}
	if (/<style\b/i.test(html)) {
		violations.push(`${rel}: inline <style> tag`);
	}
	if (/\sstyle\s*=\s*["']/i.test(html)) {
		violations.push(`${rel}: inline style="..." attribute`);
	}
	if (/\son[a-z]+\s*=\s*["']/i.test(html)) {
		violations.push(`${rel}: inline DOM event handler attribute`);
	}
}

// 2. Check every Svelte template for `style=` attributes (outside <script> / <style> blocks)
for (const file of walk(SRC_DIR, '.svelte')) {
	const rel = relative(WEB_ROOT, file);
	const src = readFileSync(file, 'utf8')
		.replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '')
		.replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, '');

	if (/\sstyle\s*=\s*["'{]/i.test(src) || /\sstyle:[a-z0-9_-]+/i.test(src)) {
		violations.push(`${rel}: inline style attribute or style: directive in Svelte markup`);
	}
}

if (violations.length > 0) {
	console.error('Strict CSP inline-code check FAILED:');
	for (const v of violations) {
		console.error(`  - ${v}`);
	}
	process.exit(1);
}

console.log(
	'Strict CSP check passed: zero inline scripts, zero inline styles, zero style attributes.'
);
