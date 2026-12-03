# Self-hosting FeltPrep

FeltPrep is licensed under the **MIT License** ([`LICENSE`](../LICENSE)). Anyone can clone this repository and run the full multi-threaded Rust solver and Svelte 5 study studio on their own laptop, workstation, home server, or VPS with zero paywall and zero third-party tracking.

This guide covers two deployment paths:

1. **Docker Compose** (fastest: ~5 minutes, bundles PostgreSQL 18, `feltprep-api`, the static Svelte studio, and Caddy with automatic HTTPS).
2. **Bare-metal Linux** (systemd + Caddy + PostgreSQL 18, matching how `https://feltprep.com` runs in production).

---

## Deployment modes (`FELTPREP_MODE`)

`feltprep-api` supports two explicit modes:

| Mode | Intended use | Auth & billing | Migrations on boot |
| --- | --- | --- | --- |
| `selfhost` *(default)* | Personal workstations, homelabs, private team servers | Open to the operator — zero login wall, zero subscription check, Stripe endpoints disabled (`404`) | Automatic (`FELTPREP_AUTO_MIGRATE=true`) |
| `hosted` | Multi-user public instances such as `feltprep.com` | Zero unauthenticated solves; Sign in with Google OAuth 2.0 / OIDC + paid Stripe subscription or `FELTPREP_OWNER_EMAILS` super-admin role | Explicit (`feltprep-api migrate` via separate migration role) |

All self-hosting configurations in this guide default to `FELTPREP_MODE=selfhost`.

---

## Option 1: Docker Compose (5-minute setup)

### Prerequisites

- Docker Engine `24+` with Docker Compose v2 (`docker compose version`)
- `4 GiB+` free RAM (`8–16 GiB` recommended for deep flop trees) and `4+` CPU threads

### 1. Clone and configure `.env`

```sh
git clone https://github.com/dunamismax/feltprep.git
cd feltprep/deploy/docker
cp .env.example .env
```

Edit `deploy/docker/.env` and set a strong `POSTGRES_PASSWORD`:

```sh
# Example: generate a 48-character hex password
openssl rand -hex 24
```

For **local / LAN HTTP** (`http://localhost:8080`), the defaults in `.env.example` work immediately:

```env
POSTGRES_PASSWORD=<your-generated-password>
FELTPREP_SITE_ADDRESS=:80
FELTPREP_HTTP_PORT=8080
FELTPREP_PUBLIC_URL=http://localhost:8080
```

For a **public domain with automatic Let's Encrypt HTTPS**, point your domain's `A`/`AAAA` DNS record at the server, open TCP ports `80` and `443`, and set:

```env
POSTGRES_PASSWORD=<your-generated-password>
FELTPREP_SITE_ADDRESS=solver.example.com
FELTPREP_HTTP_PORT=80
FELTPREP_HTTPS_PORT=443
FELTPREP_PUBLIC_URL=https://solver.example.com
```

> **Security note for public servers:** `FELTPREP_MODE=selfhost` has no login wall. If you expose a `selfhost` instance on the public internet, put it behind a private network (such as Tailscale or WireGuard), Caddy basic authentication, or an access proxy — or configure `FELTPREP_MODE=hosted` with Google OAuth and `FELTPREP_OWNER_EMAILS`.

### 2. Build and start

```sh
cd deploy/docker
docker compose up -d --build
```

The first build compiles the native Rust `feltprep-api` release binary (`rust:1.99.1-slim-trixie`) and the static SvelteKit studio (`node:26.13.1-slim`) into a slim unprivileged Debian runtime image (`feltprep`, UID `10001`), runs PostgreSQL 18 migrations automatically, and seeds the bundled curated river/turn/flop example spots.

### 3. Verify

```sh
docker compose ps
curl -s http://localhost:8080/healthz
```

Expected response:

```json
{"status":"ok","mode":"selfhost","db":"ok","schema":"ok","revision":"selfhost","active_solves":0,"queued_solves":0}
```

Open `http://localhost:8080` (or `https://solver.example.com`) in your browser. You can inspect the curated examples immediately, run custom river/turn/flop solves with live measured exploitability, lock nodes, run aggregate flop reports, and save/reopen solutions in your library.

### Updating a Docker deployment

```sh
git pull origin main
cd deploy/docker
docker compose up -d --build
```

`feltprep-api` handles `SIGTERM` gracefully (`stop_grace_period: 65s`): running solves and aggregate reports flush checkpoints cleanly before shutdown, and active aggregate reports resume automatically on boot.

### Customizing Caddy

`compose.yaml` mounts `deploy/docker/Caddyfile.example` by default. To customize headers, basic auth, or rate limits:

```sh
cp deploy/docker/Caddyfile.example deploy/docker/Caddyfile
# Edit deploy/docker/Caddyfile, then set FELTPREP_CADDYFILE=./Caddyfile in .env
docker compose up -d caddy
```

---

## Option 2: Bare-metal Linux (systemd + Caddy + PostgreSQL 18)

For maximum performance on a dedicated Linux server (or a shared host alongside other sites), run `feltprep-api` as a sandboxed `systemd` service while Caddy serves the static SvelteKit bundle directly.

### Prerequisites

- Linux (`x86_64` or `aarch64`) with `systemd`
- Rust `1.99.1` (`rust-toolchain.toml`), Node.js `26.13.1`, pnpm `12.18.0`
- PostgreSQL `18`
- Caddy `2.x`

### 1. Build the release binary and static web bundle

```sh
git clone https://github.com/dunamismax/feltprep.git
cd feltprep

cargo build --release --locked --bin feltprep-api
(cd web && pnpm install --frozen-lockfile && pnpm build)
```

### 2. Provision PostgreSQL 18 and storage

Create a database and role (or adapt [`deploy/setup-database.sh`](../deploy/setup-database.sh) for a 4-role least-privilege setup with separate `owner`, `migration`, and `api` roles):

```sh
sudo -u postgres psql <<'SQL'
CREATE ROLE feltprep LOGIN PASSWORD 'replace-with-strong-password';
CREATE DATABASE feltprep OWNER feltprep TEMPLATE template0 ENCODING 'UTF8';
SQL
```

Install the release artifacts into `/srv/feltprep/current`:

```sh
sudo install -d -m 0755 /srv/feltprep/current/bin /srv/feltprep/current/web /srv/feltprep/current/solutions/examples
sudo install -m 0755 target/release/feltprep-api /srv/feltprep/current/bin/feltprep-api
sudo cp -a web/build/. /srv/feltprep/current/web/
sudo cp -a solutions/examples/. /srv/feltprep/current/solutions/examples/
```

Create a root-only environment file `/etc/feltprep/api.env` (`chmod 0600`):

```env
DATABASE_URL=postgresql://feltprep:replace-with-strong-password@127.0.0.1:5432/feltprep
FELTPREP_MODE=selfhost
FELTPREP_BIND=127.0.0.1:4326
FELTPREP_DATA_DIR=/var/lib/feltprep
FELTPREP_EXAMPLES_DIR=/srv/feltprep/current/solutions/examples
FELTPREP_PUBLIC_URL=https://solver.example.com
FELTPREP_ALLOWED_ORIGINS=https://solver.example.com
FELTPREP_TRUST_PROXY=1
FELTPREP_THREADS=4
FELTPREP_MAX_SOLVE_MEM_MB=4096
FELTPREP_MAX_CONCURRENT_SOLVES=1
FELTPREP_MAX_QUEUE_LEN=4
FELTPREP_CACHE_MEM_MB=512
```

### 3. Install the systemd unit and Caddy site

Start from [`deploy/feltprep-api.service`](../deploy/feltprep-api.service) and [`deploy/feltprep.com.caddy`](../deploy/feltprep.com.caddy):

- Point `WorkingDirectory`, `ExecStart`, and `EnvironmentFile` at `/srv/feltprep/current` and `/etc/feltprep/api.env`.
- Keep `DynamicUser=yes`, `StateDirectory=feltprep`, `ProtectSystem=strict`, `TimeoutStopSec=65`, and explicit `MemoryHigh`/`MemoryMax` limits.
- In Caddy, point `root * /srv/feltprep/current/web`, keep `flush_interval -1` on `/api/v1/solves/*/events` and `/api/v1/reports/*/events` so live exploitability SSE streams never buffer, and keep `max_size 64MB` on `/api/v1/solutions/import`.

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now feltprep-api.service
sudo systemctl reload caddy
curl -s http://127.0.0.1:4326/healthz
```

For zero-disruption releases (including candidate health checks on `4400–4499` and skipping `feltprep-api` restarts on UI-only changes), see [`deploy/update.sh`](../deploy/update.sh) and [`deploy/smoke.sh`](../deploy/smoke.sh).

---

## Memory and CPU sizing

FeltPrep enforces an exact memory preflight (`POST /api/v1/preflight`) before allocating any solver tree. Requests exceeding `FELTPREP_MAX_SOLVE_MEM_MB` fail cleanly with HTTP `422` and a byte-level breakdown instead of triggering the OS OOM killer.

### Recommended settings by host size

| Host RAM | `FELTPREP_MAX_SOLVE_MEM_MB` | `FELTPREP_CACHE_MEM_MB` | `FELTPREP_THREADS` | Typical workload |
| --- | --- | --- | --- | --- |
| 4 GiB | `2048` | `256` | `2–4` | Rivers, turns, small/medium flops (`i16` storage) |
| 8 GiB | `4096` | `512` | `4–6` | Full SRP/3BP flops with 2–3 bet sizes per street |
| 16 GiB | `8192` | `1024` | `6–12` | Deep wide-range flops and 47–184 flop aggregate reports |
| 32 GiB+ | `16384+` | `2048` | `cores - 2` | Multi-size deep-stack flops (`f32` or `i16`) |

### Tuning notes

- **`FELTPREP_THREADS`** controls the dedicated Rayon solver pool. Setting it to your physical core count (or `cores - 2` on shared servers) keeps HTTP/SSE inspection responsive while a solve runs.
- **`FELTPREP_MAX_CONCURRENT_SOLVES`** should usually remain `1`: one solve using all `FELTPREP_THREADS` finishes faster and uses half the peak RAM of two concurrent solves splitting threads.
- **Storage layout:** Saved `.fpsol` archives are compact zstd-compressed binary files (typically `50 KiB` for rivers, `1–4 MiB` for turns, `3–15 MiB` for flops). Warm-start `.fpckpt` checkpoints (used by **Solve Deeper**) are automatically pruned by `FELTPREP_CHECKPOINT_TTL_SECS` (default 24 hours) and `FELTPREP_MAX_CHECKPOINT_DISK_MB` (default `2048 MiB`).
- **Key environment variables reference:** see [`server/src/config.rs`](../server/src/config.rs) and [`docs/api.md`](api.md).

---

## Backup and restore

FeltPrep stores all persistent state in two places that must be backed up together:

1. **PostgreSQL 18 database (`feltprep`)** — solution metadata, spot configs, solve history, aggregate report tables, and (in `hosted` mode) users/subscriptions.
2. **Data directory (`FELTPREP_DATA_DIR`, `/var/lib/feltprep`)** — zstd-compressed `.fpsol` solution archives (`solutions/`) and optional warm-start checkpoints (`checkpoints/`).

### Docker Compose backup

```sh
cd deploy/docker
BACKUP_DIR="./backups/$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$BACKUP_DIR"

# 1. Logical PostgreSQL 18 dump (custom format, compressed)
docker compose exec -T postgres pg_dump -U "${POSTGRES_USER:-feltprep}" -Fc "${POSTGRES_DB:-feltprep}" \
  > "$BACKUP_DIR/feltprep.pgdump"

# 2. Archive saved .fpsol solutions (checkpoints are ephemeral and optional)
docker compose exec -T feltprep tar -C /var/lib/feltprep -czf - solutions \
  > "$BACKUP_DIR/solutions.tar.gz"
```

### Docker Compose restore onto fresh volumes

```sh
cd deploy/docker
BACKUP_DIR="./backups/<timestamp>"

# 1. Start fresh Postgres only and wait until healthy
docker compose up -d postgres
until docker compose exec -T postgres pg_isready -U "${POSTGRES_USER:-feltprep}" -d "${POSTGRES_DB:-feltprep}" >/dev/null 2>&1; do
  sleep 1
done

# 2. Restore PostgreSQL dump
docker compose exec -T postgres pg_restore -U "${POSTGRES_USER:-feltprep}" -d "${POSTGRES_DB:-feltprep}" --clean --if-exists \
  < "$BACKUP_DIR/feltprep.pgdump"

# 3. Restore .fpsol archives into the fresh feltprep_data volume
docker compose run --rm -T --no-deps --entrypoint sh feltprep \
  -c 'mkdir -p /var/lib/feltprep/solutions /var/lib/feltprep/checkpoints && tar -C /var/lib/feltprep -xzf -' \
  < "$BACKUP_DIR/solutions.tar.gz"

# 4. Bring up the full stack and verify
docker compose up -d
curl -s http://localhost:8080/healthz
```

Every `.fpsol` archive includes a SHA-256 checksum and passes `Solution::validate_structure()` against the rebuilt deterministic `GameTree` on load, so corrupted or mismatched restores fail loudly rather than serving bad strategies.

### Bare-metal backup and restore

```sh
# Backup
sudo -u postgres pg_dump -Fc feltprep > /var/backups/feltprep.pgdump
sudo tar -C /var/lib/feltprep -czf /var/backups/feltprep-solutions.tar.gz solutions

# Restore
sudo -u postgres pg_restore -d feltprep --clean --if-exists /var/backups/feltprep.pgdump
sudo tar -C /var/lib/feltprep -xzf /var/backups/feltprep-solutions.tar.gz
sudo systemctl restart feltprep-api.service
```

---

## Running `FELTPREP_MODE=hosted`

If you want to run a multi-user instance with Google OAuth sign-in and optional Stripe subscriptions:

1. Set `FELTPREP_MODE=hosted`, `FELTPREP_PUBLIC_URL=https://your-domain.example`, and a 32+ byte random `FELTPREP_SESSION_SECRET`.
2. Set `FELTPREP_OWNER_EMAILS=you@example.com` for super-admin access (bypasses subscription checks and enables `/api/v1/admin/*`).
3. Create a Google Cloud OAuth 2.0 Web Client with authorized redirect URI `https://your-domain.example/api/v1/auth/google/callback` and set `FELTPREP_GOOGLE_CLIENT_ID` and `FELTPREP_GOOGLE_CLIENT_SECRET`.
4. *(Optional)* Configure `STRIPE_SECRET_KEY`, `STRIPE_WEBHOOK_SECRET`, `STRIPE_PRICE_ID_MONTHLY`, and `STRIPE_PRICE_ID_ANNUAL` pointing Stripe webhooks at `https://your-domain.example/api/v1/billing/webhook`.
5. In hosted mode `FELTPREP_AUTO_MIGRATE` defaults to `false`; run `feltprep-api migrate` (or `docker compose run --rm feltprep migrate`) before starting `feltprep-api serve`.
