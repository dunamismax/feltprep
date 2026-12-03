# Multi-stage FeltPrep self-hosting image:
#   1. rust-builder: compiles native multi-threaded `feltprep-api` (Rust 1.99.1)
#   2. web-builder:  builds static SvelteKit 3 + Svelte 5 studio (Node 26.13.1, pnpm 12.18.0)
#   3. runtime:      slim unprivileged Debian image with zero Node/Rust toolchains
#
# Build from the repository root:
#   docker build -f deploy/docker/Dockerfile -t feltprep:local .
# Or via Docker Compose:
#   cd deploy/docker && docker compose up -d --build

FROM rust:1.99.1-slim-trixie AS rust-builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential cmake pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# Copy workspace manifests and source crates (excluding reference/, tools/, and
# rust-toolchain.toml so rustup does not download clippy/rustfmt on top of rust:1.99.1).
COPY Cargo.toml Cargo.lock ./
COPY engine ./engine
COPY cli ./cli
COPY server ./server
COPY wasm ./wasm

RUN cargo build --release --locked --bin feltprep-api \
    && strip /src/target/release/feltprep-api


FROM node:26.13.1-slim AS web-builder

WORKDIR /web

RUN npm install -g pnpm@12.18.0

COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml web/.node-version ./
RUN pnpm install --frozen-lockfile

COPY web ./
COPY LICENSE /LICENSE
COPY licenses /licenses
# `pnpm build` builds the static bundle, externalizes the SvelteKit boot script,
# verifies zero inline scripts/styles (strict CSP), and checks third-party notices.
RUN pnpm build


FROM debian:trixie-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 feltprep \
    && useradd --uid 10001 --gid 10001 --home-dir /app --shell /usr/sbin/nologin --create-home feltprep \
    && install -d -m 0700 -o feltprep -g feltprep /var/lib/feltprep /var/lib/feltprep/solutions /var/lib/feltprep/checkpoints

WORKDIR /app

COPY --from=rust-builder /src/target/release/feltprep-api /app/bin/feltprep-api
COPY --from=web-builder /web/build /app/web
COPY solutions/examples /app/solutions/examples

ARG FELTPREP_REVISION=docker
RUN printf '%s\n' "${FELTPREP_REVISION}" > /app/REVISION \
    && chown -R feltprep:feltprep /app

USER feltprep:feltprep

# Default to open MIT self-hosting (`FELTPREP_MODE=selfhost`: zero subscription wall,
# auto-migrates PostgreSQL 18 on boot, seeds bundled curated examples).
ENV FELTPREP_MODE=selfhost \
    FELTPREP_BIND=0.0.0.0:4326 \
    FELTPREP_DATA_DIR=/var/lib/feltprep \
    FELTPREP_STATIC_DIR=/app/web \
    FELTPREP_EXAMPLES_DIR=/app/solutions/examples \
    FELTPREP_TRUST_PROXY=1

EXPOSE 4326

HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=5 \
    CMD curl -fsS http://127.0.0.1:4326/healthz >/dev/null || exit 1

ENTRYPOINT ["/app/bin/feltprep-api"]
CMD ["serve"]
