# Rust Crate Dependencies Added by FeltPrep

Third-party Rust crates added on top of the upstream `ucsandman/postflop` baseline (pinned exact in root `Cargo.lock`).

| Crate | Pinned version | License | Used in | Purpose |
| --- | --- | --- | --- | --- |
| `sha2` | `0.10.9` | MIT OR Apache-2.0 | `engine` (`binary` feature) | SHA-256 integrity checksum for `.fpsol` binary archives |
| `zstd` (`zstd-safe` `7.4.2`, `zstd-sys` `2.2.0+zstd.1.6.0`) | `0.13.6` | MIT (libzstd: BSD-3-Clause OR GPL-2.0, used under BSD-3-Clause) | `engine` (`binary` feature) | Fast lossless compression for `.fpsol` binary archives |
