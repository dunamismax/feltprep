<script lang="ts">
	import { resolve } from '$app/paths';

	const termsHref = resolve('/terms');
	const selfHostHref = resolve('/self-host');
</script>

<svelte:head>
	<title>Privacy — FeltPrep</title>
	<meta
		name="description"
		content="FeltPrep privacy policy: zero third-party analytics, zero ads, minimal Google sign-in account data, and Stripe-hosted billing."
	/>
</svelte:head>

<div class="fp-section-stack gap-6">
	<section class="fp-panel">
		<p class="fp-kicker">Privacy Policy</p>
		<h1 class="fp-h1">Zero trackers, zero ads, minimal account data</h1>
		<p class="fp-lead">
			FeltPrep is built to be studied without surveillance. There are no analytics scripts, no ad
			networks, no third-party font or script CDNs, and no behavioral tracking anywhere in the app.
		</p>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="What FeltPrep collects">
		<h2 class="fp-h2 mb-0">1. Browsing without signing in</h2>
		<div class="fp-prose">
			<p>
				Opening <strong>feltprep.com</strong> to explore curated pre-solved examples requires no
				account and sets no tracking cookies. Your browser talks exclusively to
				<code>feltprep.com</code>.
			</p>
			<p>
				For abuse prevention and rate limiting, the Rust server hashes each client IPv4 address (or
				IPv6 <code>/64</code> prefix) in memory with a random per-process salt that is discarded on restart.
				Raw client IP addresses are never written to application logs or PostgreSQL.
			</p>
		</div>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Account and subscription data">
		<h2 class="fp-h2 mb-0">2. Hosted account &amp; billing data</h2>
		<div class="fp-prose">
			<ul>
				<li>
					<strong>Sign in with Google:</strong> Hosted accounts authenticate exclusively via Google OAuth
					2.0 / OIDC. FeltPrep stores your verified email address, Google subject identifier, and display
					name in PostgreSQL 18 strictly to identify your account and isolate your saved solutions.
				</li>
				<li>
					<strong>Sessions:</strong> Session tokens are stored only as SHA-256 digests in PostgreSQL
					and delivered in an <code>HttpOnly</code>, <code>SameSite=Lax</code>, <code>Secure</code>
					cookie (<code>fp_session</code>). Signing out revokes the session immediately.
				</li>
				<li>
					<strong>Stripe billing:</strong> Payment card numbers and billing details are handled exclusively
					by Stripe Checkout and Stripe Customer Portal — they never touch FeltPrep servers. FeltPrep
					stores only opaque Stripe customer/subscription/price IDs and subscription status so access
					grants and revokes immediately.
				</li>
				<li>
					<strong>Saved solutions &amp; reports:</strong> Your custom solves, <code>.fpsol</code>
					archives, notes, tags, and aggregate flop reports are strictly private to your account and can
					be exported or deleted by you at any time.
				</li>
			</ul>
		</div>
	</section>

	<section class="fp-panel fp-section-stack gap-3" aria-label="Self-hosted instances">
		<h2 class="fp-h2 mb-0">3. Self-hosted instances</h2>
		<div class="fp-prose">
			<p>
				When you <a href={selfHostHref}>self-host FeltPrep</a> in <code>selfhost</code> mode, the server
				makes zero outbound network calls and sends zero telemetry anywhere. All spots and databases stay
				entirely on your own machine.
			</p>
			<p>
				For questions or account deletion requests on hosted <strong>feltprep.com</strong>, see the
				contact details in our <a href={termsHref}>Terms</a> or open an issue on GitHub.
			</p>
		</div>
	</section>
</div>
