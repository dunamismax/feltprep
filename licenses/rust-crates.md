# Rust Crate Dependencies Added by FeltPrep

Third-party Rust crates added on top of the upstream `ucsandman/postflop` baseline (pinned exact in root `Cargo.lock`).

| Crate | Pinned version | License | Used in | Purpose |
| --- | --- | --- | --- | --- |
| `sha2` | `0.10.9` | MIT OR Apache-2.0 | `engine` (`binary` feature) | SHA-256 integrity checksum for `.fpsol` binary archives |
| `zstd` (`zstd-safe` `7.4.2`, `zstd-sys` `2.2.0+zstd.1.6.0`) | `0.13.6` | MIT (libzstd: BSD-3-Clause OR GPL-2.0, used under BSD-3-Clause) | `engine` (`binary` feature) | Fast lossless compression for `.fpsol` binary archives |

## `feltprep-server` (`feltprep-api`, P1.1–P1.2)

Direct dependencies of the API server crate. Their transitive dependencies are pinned in `Cargo.lock`; all **319** external crates across the Rust workspace were re-audited via `cargo metadata --locked` and `cargo audit` on **2026-12-03** (`0` vulnerabilities; `pin-project-lite` updated from yanked `0.2.17` to `0.2.19`; `chrono 0.4.45` carries only unmaintained notice `RUSTSEC-2026-0543` via `sqlx 0.9.1`). Every crate uses an approved permissive license (`MIT`, `Apache-2.0`, `BSD-2/3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `Unlicense`, `BSL-1.0`, `CC0-1.0`, `CDLA-Permissive-2.0`).

| Crate | Pinned version | License | Kind | Purpose |
| --- | --- | --- | --- | --- |
| `axum` | `0.8.9` | MIT | normal | HTTP routing, extractors, Server-Sent Events |
| `chrono` | `0.4.45` | MIT OR Apache-2.0 | normal | UTC timestamps in job rows and API responses |
| `clap` | `4.6.6` | MIT OR Apache-2.0 | normal | `feltprep-api` command line (`serve`, `migrate`) |
| `futures-util` | `0.3.34` | MIT OR Apache-2.0 | normal | SSE event stream construction |
| `rayon` | `1.12.0` | MIT OR Apache-2.0 | normal | Dedicated bounded solver thread pool |
| `serde` / `serde_json` | `1.0.229` / `1.0.151` | MIT OR Apache-2.0 | normal | JSON request and response bodies |
| `sha2` | `0.11.3` | MIT OR Apache-2.0 | normal | Salted IP hashing, session token digests, PKCE `S256` |
| `sqlx` | `0.9.1` | MIT OR Apache-2.0 | normal | PostgreSQL 18 pool and embedded migrations |
| `tokio` | `1.54.1` | MIT | normal | Async runtime, signals, blocking-task bridge |
| `tower` / `tower-http` | `0.5.3` / `0.7.1` | MIT | normal | Middleware plumbing and request tracing |
| `tracing` / `tracing-subscriber` | `0.1.44` / `0.3.23` | MIT | normal | Structured logs (never client IPs or secrets) |
| `uuid` | `1.29.3` | Apache-2.0 OR MIT | normal | Opaque job and solution IDs, per-process limiter salt |
| `base64` | `0.22.1` | MIT OR Apache-2.0 | normal | Base64url encoding for session cookies, PKCE `S256`, and signed OAuth state (`P1.4`) |
| `hmac` | `0.13.0` | MIT OR Apache-2.0 | normal | HMAC-SHA256 signing for OAuth `state`/`nonce`/PKCE cookies (`P1.4`) |
| `jsonwebtoken` | `12.0.0` | MIT | normal | Google OIDC `id_token` JWKS cryptographic verification (`P1.4`) |
| `rand` | `0.10.4` | MIT OR Apache-2.0 | normal | OS CSPRNG for session tokens, OAuth state/nonce, and PKCE verifiers (`P1.4`) |
| `reqwest` | `0.13.5` | MIT OR Apache-2.0 | normal | Async rustls HTTP client for Google OIDC token exchange and JWKS fetch (`P1.4`) |
| `subtle` | `2.6.1` | BSD-3-Clause | normal | Constant-time comparisons for nonces, state tokens, and HMAC tags (`P1.4`) |
| `url` | `2.5.9` | MIT OR Apache-2.0 | normal | Safe URL construction for OAuth redirects and public-origin checks (`P1.4`) |
| `http-body-util` | `0.1.5` | MIT | dev | Reading response and SSE bodies in integration tests |
| `tempfile` | `3.27.0` | MIT OR Apache-2.0 | dev | Throwaway data and static directories in tests |
