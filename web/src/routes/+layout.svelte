<script lang="ts">
	import type { Snippet } from 'svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { iconAssetPath } from '#lib/art/manifest.ts';
	import '../styles/theme.css';
	import '../styles/kit.css';

	let { children }: { children: Snippet } = $props();

	const homeHref = resolve('/');
	const styleHref = resolve('/style');
	const logoSrc = iconAssetPath('logo');
</script>

<header class="fp-header">
	<a class="fp-brand" href={homeHref}>
		<img src={logoSrc} alt="" width="28" height="28" />
		<span>FeltPrep</span>
	</a>
	<nav class="fp-nav" aria-label="Primary navigation">
		<a
			class="fp-nav-link"
			href={homeHref}
			aria-current={page.url.pathname === '/' ? 'page' : undefined}
		>
			Workbench
		</a>
		<a
			class="fp-nav-link"
			href={styleHref}
			aria-current={page.url.pathname.startsWith('/style') ? 'page' : undefined}
		>
			Design Kit
		</a>
	</nav>
</header>

<main class="fp-container">
	{@render children()}
</main>
