<script lang="ts">
	import { resolve } from '$app/paths';

	const pricingHref = resolve('/pricing');
	const methodologyHref = resolve('/methodology');
</script>

<svelte:head>
	<title>Self-Host — FeltPrep</title>
	<meta
		name="description"
		content="Run FeltPrep freely on your own hardware under the MIT License using Docker Compose or bare-metal Linux with PostgreSQL 18 and Caddy."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<p class="fp-kicker">MIT Open-Source Self-Hosting</p>
		<h1 class="fp-h1">Run FeltPrep freely on your own machine or server</h1>
		<p class="fp-lead">
			The entire FeltPrep codebase — Rust solver engine, <code>feltprep-api</code> server,
			PostgreSQL 18 persistence, and Svelte 5 studio — is MIT-licensed. In
			<code>FELTPREP_MODE=selfhost</code>
			(the default), every solving, node-locking, library, trainer, and aggregate-report feature runs
			with zero sign-in wall and zero subscription.
		</p>
		<div class="fp-btn-row mt-4">
			<a
				class="fp-btn fp-btn-primary"
				href="https://github.com/dunamismax/feltprep"
				rel="noopener noreferrer"
				target="_blank"
			>
				Clone on GitHub
			</a>
			<a class="fp-btn fp-btn-secondary" href={pricingHref}>Compare Self-Host vs Hosted Pro</a>
			<a class="fp-btn fp-btn-ghost" href={methodologyHref}>Solver Methodology</a>
		</div>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Docker Compose quick start">
		<h2 class="fp-h2 mb-0">Quick start with Docker Compose</h2>
		<div class="fp-prose">
			<p>
				The bundled kit under <code>deploy/docker/</code> builds a slim unprivileged Debian image (<code>
					feltprep-api
				</code> + static Svelte bundle, zero Node runtime in the container) paired with PostgreSQL 18
				and Caddy:
			</p>
		</div>
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<pre
			class="fp-code-block"
			tabindex="0"
			aria-label="Docker Compose quick-start commands">git clone https://github.com/dunamismax/feltprep.git
cd feltprep/deploy/docker
cp .env.example .env
# Set a strong POSTGRES_PASSWORD and tune FELTPREP_THREADS / FELTPREP_MAX_SOLVE_MEM_MB
docker compose up -d --build
# Open http://localhost:8080</pre>
		<div class="fp-prose">
			<p>
				On first boot in <code>selfhost</code> mode, <code>feltprep-api</code> applies PostgreSQL 18
				migrations automatically and seeds the bundled river, turn, and flop example
				<code>.fpsol</code> archives.
			</p>
		</div>
	</section>

	<section class="fp-doc-grid" aria-label="Hardware sizing and bare-metal operations">
		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">Hardware &amp; RAM sizing</h2>
			<div class="fp-prose">
				<ul>
					<li>
						<strong>River &amp; Turn spots:</strong> Run comfortably on 2–4 CPU cores and
						<code>FELTPREP_MAX_SOLVE_MEM_MB=1024</code>.
					</li>
					<li>
						<strong>Full-tree Flop spots:</strong> Recommend 4+ cores and
						<code>FELTPREP_MAX_SOLVE_MEM_MB=4096</code> (or higher for multi-size 100bb trees;
						enable
						<code>i16</code> storage in Spot Setup to cut tree RAM roughly in half).
					</li>
					<li>
						<strong>Shared hosts:</strong> Bound <code>FELTPREP_THREADS</code>,
						<code>FELTPREP_MAX_CONCURRENT_SOLVES=1</code>, and <code>FELTPREP_CACHE_MEM_MB</code> so heavy
						trees never starve other services.
					</li>
				</ul>
			</div>
		</article>

		<article class="fp-panel fp-section-stack gap-2">
			<h2 class="fp-h2 mb-0">Bare-metal Linux &amp; backups</h2>
			<div class="fp-prose">
				<p>
					Production bare-metal deployment uses a hardened <code>DynamicUser=yes</code> systemd unit
					(<code>deploy/feltprep-api.service</code>) behind Caddy serving static assets directly
					from disk (<code>deploy/feltprep.com.caddy</code>).
				</p>
				<p>
					Back up your instance cleanly with <code>pg_dump -Fc</code> for the PostgreSQL 18 metadata
					database plus an archive of <code>FELTPREP_DATA_DIR/solutions/</code> (<code>.fpsol</code>
					files). Full step-by-step instructions live in <code>docs/self-hosting.md</code> in the repository.
				</p>
			</div>
		</article>
	</section>
</div>
