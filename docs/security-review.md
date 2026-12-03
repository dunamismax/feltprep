# FeltPrep Security Review (`P6.3`)

Audit date: **2026-12-03** · Audited target: `main` (`feltprep-api` Rust server, `engine` `.fpsol`/JSON loaders, `web/` static SvelteKit 3 studio, `deploy/feltprep-api.service`, `deploy/feltprep.com.caddy`, live `https://feltprep.com` on `ubuntu-vm`).

---

## 1. Dependency vulnerability audits

### Rust (`cargo audit`)

- **Command:** `cargo audit` (against RustSec `advisory-db`, 1,597 advisories, 323 crates in `Cargo.lock`).
- **Vulnerabilities:** **0**.
- **Warnings found & disposition:**
  1. **`pin-project-lite 0.2.17` (yanked) — FIXED.** Updated in `Cargo.lock` to `0.2.19` via `cargo update -p pin-project-lite`.
  2. **`chrono 0.4.45` (`RUSTSEC-2026-0543`, unmaintained notice, not a security vulnerability) — DOCUMENTED.** Pulled in transitively by `sqlx 0.9.1`'s `chrono` feature and used for UTC timestamps in PostgreSQL rows. No memory-safety or security flaw exists; migration to `jiff`/`time` will follow upstream `sqlx` support post-1.0.

### Web (`pnpm audit`)

- **Command:** `cd web && pnpm audit`.
- **Vulnerabilities:** **0** (`No known vulnerabilities found`).
- **Supply-chain posture:** All dependencies in `web/package.json` are build/test-time `devDependencies` pinned exact (`saveExact: true`, `engineStrict: true`, `pnpm-lock.yaml` with `--frozen-lockfile`). Zero Node runtime runs in production (`@sveltejs/adapter-static`). `pnpm notices` (`web/scripts/third-party.js`) verifies every shipped browser package and version on every `pnpm build` and emits `licenses/browser-packages.txt` + `/third-party-notices.txt`.

---

## 2. Host & systemd sandboxing (`ubuntu-vm`)

- **Command:** `ssh root@ubuntu-vm "systemd-analyze security feltprep-api"`
- **Overall exposure score:** **`1.6 OK :-)`** (well below systemd's 2.0 safe threshold).
- **Hardening active in [`deploy/feltprep-api.service`](../deploy/feltprep-api.service):**
  - `DynamicUser=yes`, `User=feltprep-api`, `Group=feltprep-api`, `UMask=0077`, `CapabilityBoundingSet=` (empty), `NoNewPrivileges=true`.
  - `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`, `PrivateDevices=true`, `ProtectKernelTunables=true`, `ProtectKernelModules=true`, `ProtectKernelLogs=true`, `ProtectControlGroups=true`, `ProtectClock=true`, `ProtectHostname=true`.
  - `RestrictNamespaces=true`, `RestrictRealtime=true`, `RestrictSUIDSGID=true`, `LockPersonality=true`, `MemoryDenyWriteExecute=true`, `SystemCallArchitectures=native`, `SystemCallFilter=@system-service`, `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`.
  - Resource guardrails (`D-8`): `MemoryHigh=5G`, `MemoryMax=6G`, `Nice=10`, `CPUWeight=50`, `TasksMax=128`, `StateDirectory=feltprep` (`0700`), `RuntimeDirectory=feltprep-api` (`0750`).
  - Secrets stored strictly in root-only `0600` `/etc/web-apps/feltprep/{api,migration,test}.env`; PostgreSQL runs under least-privilege `feltprep_api` role (no DDL privileges).
- **Remaining non-zero systemd exposure items (all expected and justified):**
  - `PrivateNetwork` (`0.5`), `RestrictAddressFamilies=~AF_(INET|INET6)` (`0.3`), `IPAddressDeny` (`0.2`): `feltprep-api` binds `127.0.0.1:4326`, connects to local PostgreSQL, and makes outbound HTTPS calls to Google OIDC (`oauth2.googleapis.com`, `www.googleapis.com`) and Stripe (`api.stripe.com`).
  - `RestrictAddressFamilies=~AF_UNIX` (`0.1`): required for the local read-only `/run/feltprep-api/admin.sock` operational counts socket (`P6.2`).
  - `SystemCallFilter=~@resources` (`0.2`), `SystemCallFilter=~@privileged` (`0.2`): included in `@system-service`; neutralized in practice by `CapabilityBoundingSet=` (empty) and `NoNewPrivileges=true`.
  - `RootDirectory=/RootImage=` (`0.1`), `ProtectProc=` (`0.2`), `ProcSubset=` (`0.1`), `PrivateUsers=` (`0.2`), `DeviceAllow=` (`0.1`): standard baseline for host-integrated dynamic-user services on Ubuntu.

---

## 3. HTTP headers, CSP, CORS / Origin, and rate limiting

### Verified live headers (`https://feltprep.com` and `https://feltprep.com/api/v1/config`)

| Header | Value | Verification |
| --- | --- | --- |
| `Strict-Transport-Security` | `max-age=31536000` | Present on HTML and API responses |
| `Content-Security-Policy` | `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'` | Zero `'unsafe-inline'`, zero `'unsafe-eval'`, zero external hosts; identical across `200`, `304`, Caddy, and `--static-dir`; enforced at build time by `web/scripts/check-inline-code.js` |
| `X-Frame-Options` | `DENY` | Present on all responses |
| `X-Content-Type-Options` | `nosniff` | Present on all responses |
| `Referrer-Policy` | `strict-origin-when-cross-origin` | Present on all responses |
| `Permissions-Policy` | `camera=(), microphone=(), geolocation=()` | Present on all responses |
| `Server` | *(stripped via `-Server`)* | Not exposed |

### Origin & CSRF protection (`server/src/security.rs`)

- Every unsafe HTTP method (`POST`, `PUT`, `PATCH`, `DELETE`) is checked by `origin_guard`, refusing foreign `Origin` headers and `Origin: null` with `403 forbidden_origin`.
- Requests omitting `Origin` (non-browser CLI/cURL) are refused if `Sec-Fetch-Site: cross-site` is present.
- Only `POST /api/v1/billing/webhook` is exempt from `Origin` checking; it is authenticated by Stripe's `Stripe-Signature` HMAC-SHA256 over raw request bytes.
- No wildcard CORS headers are emitted.

### Rate limiting (edge Caddy + in-process Rust)

- **Edge (`deploy/feltprep.com.caddy`):** `feltprep_auth` (30 req/min), `feltprep_compute` (40 req/min), `feltprep_api` (600 req/min).
  - **Finding & fix:** Caddy's `feltprep_compute` zone previously omitted `POST /api/v1/solutions/*/exploit` and `POST /api/v1/solutions/*/lock-fit` (which Rust's `Class::Compute` already limited). Added both paths to `deploy/feltprep.com.caddy` so edge and application limits match 100%.
- **Application (`server/src/security.rs`):** Per-process randomly salted SHA-256 keys over client IPv4 or IPv6 `/64` prefix (`Class::Api`, `Class::Compute`, `Class::Auth`); client IPs are never logged or persisted. `X-Forwarded-For` rightmost hop is honored strictly when `FELTPREP_TRUST_PROXY=1` (behind Caddy).

---

## 4. Authentication, authorization, billing, and tenant isolation

- **Zero unauthenticated solves in `hosted` mode (`D-14`):** Verified via automated integration suite (`import_fuzzing_zip_bomb_path_traversal_and_hosted_boundaries`, `hosted_mode_refuses_every_unauthenticated_solve`, `hosted_google_oauth_super_admin_entitlements_and_cross_user_isolation`, `hosted_mode_gates_exploit_and_lock_fit_behind_entitlement`, `aggregate_reports_hosted_auth_entitlement_and_user_isolation`):
  - Every solve, preflight, resume, exploit preview, lock-fit, import, solution mutation, report CRUD/preflight/run, admin, and billing route rejects unauthenticated requests with `401` and unsubscribed authenticated members with `402`.
  - Unauthenticated hosted visitors may access only `/healthz`, `/api/v1/config`, public auth/pricing routes, and bundled `is_featured = true` examples (`D-5`).
- **Google OAuth 2.0 / OIDC (`server/src/routes/auth.rs`):**
  - Sole hosted sign-in provider (`D-14`; zero email OTP, zero SMTP).
  - Uses CSPRNG `state`, `nonce`, and PKCE `S256` (`code_verifier`) stored in an HMAC-SHA256-signed, `HttpOnly`, `SameSite=Lax`, `Secure` cookie (`fp_oauth`, scoped to `/api/v1/auth/google`, 10-minute TTL, cleared unconditionally on callback).
  - Verifies `id_token` algorithm (`RS256` / `ES256` only), signature via Google JWKS (with automatic key-rotation refresh), `aud`, `iss`, `exp`, constant-time `nonce`, and `email_verified == true`.
  - `safe_next_path` clamps open-redirect attempts (`https://evil.example`, `//evil.example`, `/\evil.example`) to `/` (verified in automated test).
- **Sessions (`server/src/auth.rs`):**
  - 256-bit CSPRNG tokens stored solely as domain-separated SHA-256 digests (`feltprep:session:v1:`) in PostgreSQL `sessions`.
  - Cookie `fp_session` sets `HttpOnly; SameSite=Lax; Path=/` and `Secure` whenever `FELTPREP_PUBLIC_URL` is HTTPS (non-loopback).
  - `GET /api/v1/auth/me` and auth/billing/admin endpoints emit `Cache-Control: no-store`.
- **Super-admin boundaries (`server/src/routes/admin.rs`):**
  - `/api/v1/admin/overview` and `/api/v1/admin/users/{id}/access` require `RequireOwner` (`401` signed out, `403` for any non-owner).
- **Cross-user tenant isolation:**
  - Private solutions, solve jobs, SSE event streams, exports, and aggregate reports filter strictly by `user_id` and return `404` on cross-user access so UUIDs cannot be enumerated across accounts.
- **Stripe billing (`server/src/routes/billing.rs`):**
  - Active only when `FELTPREP_MODE=hosted` (`404` in `selfhost` mode).
  - `POST /api/v1/billing/webhook` verifies `Stripe-Signature` HMAC-SHA256 in constant time over raw bytes with replay-window enforcement (`±300s`, supports secret rotation with multiple `v1` signatures) before JSON parsing, and deduplicates events atomically inside a PostgreSQL transaction (`stripe_webhook_events`).

---

## 5. Upload fuzzing, memory preflight, and path-traversal hardening

### Findings fixed during this audit

1. **`.fpsol` header-spoofed pre-allocation (`engine/src/binary.rs`) — FIXED.**
   - *Before:* `decode_fpsol_with_limit` called `Vec::with_capacity(uncompressed_len as usize)` using the untrusted header field (up to `512 MiB`) before decompressing, allowing a tiny 100-byte upload with a valid SHA-256 over a tiny zstd payload to pre-allocate 512 MiB.
   - *Fix:* Clamped initial allocation capacity to `min(uncompressed_len, max(compressed_len * 16, 4096), 16 MiB)` while preserving the strict streaming `Take(max_uncompressed_bytes + 1)` decompression cap and exact decoded-length check. Covered by unit test `fpsol_rejects_corrupted_payload_and_zip_bomb_cap`.
2. **Concurrent import decoding & config validation (`server/src/routes/solutions.rs`) — FIXED.**
   - *Before:* `POST /api/v1/solutions/import` decoded uploaded `.fpsol`/JSON payloads without acquiring `state.preflight_gate()` or calling `sol.config.validate()`.
   - *Fix:* Acquired `state.preflight_gate()` around import decoding and enforced `sol.config.validate()` alongside range/lock/memory/quota caps.
3. **Pathological tree-fanout guard (`server/src/routes/solves.rs`) — FIXED.**
   - *Before:* `check_config` did not bound `raise_cap` or per-table sizing counts before calling `tree_stats`.
   - *Fix:* Enforced `raise_cap <= 8` and at most `10` sizings per street sizing table in `check_config` before building any tree.

### Verified defenses (`import_fuzzing_zip_bomb_path_traversal_and_hosted_boundaries`)

- **Body size limits:** Caddy (`64MB` on `/api/v1/solutions/import`, `1MB` on all other `/api/*`) and Axum (`DefaultBodyLimit` `64 MiB` / `1 MiB`).
- **Fuzzing & zip-bomb rejection:** Empty, truncated, bad-version, bad-flags, malformed JSON, NUL-filled, high-entropy, spoofed-header, and streaming zstd zip-bomb payloads are all rejected cleanly with `400`/`422` and zero panics or OOM.
- **Structure guard:** Every `.fpsol` and JSON import rebuilds the deterministic `GameTree` and runs `Solution::validate_structure()` before persisting.
- **Path traversal:**
  - Persisted `.fpsol` / `.fpckpt` filenames are strictly server-generated UUIDs (`<uuid>.fpsol`, `<uuid>.fpckpt`), never derived from client input.
  - Export `Content-Disposition` filenames sanitize slugs to ASCII alphanumeric + `-`.
  - Traversal probes on solution IDs/slugs (`/api/v1/solutions/..%2F..%2Fetc%2Fpasswd`, etc.) return `404`/`422`.
  - `--static-dir` (`server/src/routes/static_files.rs`) rejects `..`, `.`, `\`, and NUL components via `safe_relative`.

---

## 6. Candidate-mode & operational safety

- `FELTPREP_CANDIDATE=1` (used during `deploy/update.sh` pre-cutover verification and `deploy/restore-drill.sh`) is strictly read-only: skips migrations, skips job reconciliation, and rejects every write/auth/billing mutation with `503 not_accepting`.
- Operational counts socket (`/run/feltprep-api/admin.sock`, `0750`) exposes aggregate counts only (zero user emails, IPs, or session tokens).
