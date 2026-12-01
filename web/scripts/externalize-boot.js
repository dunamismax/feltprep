#!/usr/bin/env node
/**
 * Externalizes SvelteKit's emitted inline hydration bootstrap <script> in `build/*.html`
 * into content-hashed external JS modules under `build/_app/immutable/boot-<hash>.js`
 * so the static site satisfies strict `script-src 'self'` CSP with zero inline scripts.
 */

import { createHash } from 'node:crypto';
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const BUILD_DIR = resolve(__dirname, '../build');
const IMMUTABLE_DIR = join(BUILD_DIR, '_app/immutable');

function walkHtml(dir) {
	const files = [];
	for (const entry of readdirSync(dir)) {
		const full = join(dir, entry);
		const st = statSync(full);
		if (st.isDirectory()) {
			files.push(...walkHtml(full));
		} else if (entry.endsWith('.html')) {
			files.push(full);
		}
	}
	return files;
}

const INLINE_SCRIPT_RE = /<script(?![^>]*\bsrc=)([^>]*)>([\s\S]*?)<\/script>/gi;

mkdirSync(IMMUTABLE_DIR, { recursive: true });

let count = 0;
for (const htmlPath of walkHtml(BUILD_DIR)) {
	const original = readFileSync(htmlPath, 'utf8');
	let changed = false;
	const updated = original.replace(INLINE_SCRIPT_RE, (_match, _attrs, body) => {
		const trimmed = body.trim();
		if (!trimmed) return '';
		// Classic `document.currentScript.parentElement` is null inside deferred/module scripts;
		// bind to `#fp-app` from `src/app.html`, normalize relative `./_app/` or `../_app/`
		// dynamic import specifiers to root-absolute `/_app/`, and assign `__sveltekit_*` on
		// `globalThis` so ES module strict mode hydrates cleanly at any route depth.
		const rewritten = trimmed
			.replaceAll('document.currentScript.parentElement', "document.getElementById('fp-app')")
			.replace(/\b(__sveltekit_[a-z0-9_]+)\s*=/g, 'globalThis.$1 =')
			.replace(/import\((['"])(?:\.\.?\/)+_app\//g, 'import($1/_app/');
		const hash = createHash('sha256').update(rewritten).digest('hex').slice(0, 12);
		const fileName = `boot-${hash}.js`;
		writeFileSync(join(IMMUTABLE_DIR, fileName), `${rewritten}\n`, 'utf8');
		changed = true;
		count += 1;
		return `<script type="module" src="/_app/immutable/${fileName}"></script>`;
	});
	if (changed) {
		writeFileSync(htmlPath, updated, 'utf8');
	}
}

console.log(`Externalized ${count} SvelteKit boot script(s) for strict CSP.`);

// Strip SvelteKit's hardcoded inline style="..." on `#svelte-announcer` in built JS chunks;
// the identical visually-hidden CSS lives in `src/styles/kit.css` so `style-src 'self'` is 100% strict.
const ANNOUNCER_STYLE_RE =
	/(<div id="svelte-announcer" aria-live="assertive" aria-atomic="true")\s+style="[^"]*"/g;
const CHUNKS_DIR = join(IMMUTABLE_DIR, 'chunks');
let patchedChunks = 0;
for (const entry of readdirSync(CHUNKS_DIR)) {
	if (!entry.endsWith('.js')) continue;
	const full = join(CHUNKS_DIR, entry);
	const src = readFileSync(full, 'utf8');
	const next = src.replace(ANNOUNCER_STYLE_RE, '$1');
	if (next !== src) {
		writeFileSync(full, next, 'utf8');
		patchedChunks += 1;
	}
}
console.log(`Stripped inline style from #svelte-announcer in ${patchedChunks} chunk(s).`);
