import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			adapter: adapter({
				pages: 'build',
				assets: 'build',
				fallback: '200.html',
				precompress: false,
				strict: true
			}),
			inlineStyleThreshold: 0
		})
	],
	server: {
		proxy: {
			'/api': 'http://127.0.0.1:4326',
			'/healthz': 'http://127.0.0.1:4326'
		}
	},
	test: {
		include: ['src/**/*.spec.ts']
	}
});
