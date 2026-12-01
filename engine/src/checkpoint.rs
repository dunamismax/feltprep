//! Compact on-disk codec for [`SolverCheckpoint`] (`.fpckpt`), used by the API server
//! to persist warm-start state so "Solve Deeper" can resume a finished or cancelled
//! solve without restarting its regret and strategy accumulators.
//!
//! # Wire layout (all integers little-endian)
//!
//! Fixed 64-byte header:
//! - `[0..6]`   Magic bytes: `b"FPCKP\0"`
//! - `[6..8]`   `version: u16` (`1`)
//! - `[8]`      `mode: u8` (`0` = `f32`, `1` = `i16`)
//! - `[9..16]`  reserved (zero)
//! - `[16..24]` `iteration: u64`
//! - `[24..32]` `uncompressed_len: u64`
//! - `[32..64]` `sha256: [u8; 32]` of the compressed payload
//!
//! Zstd-compressed payload: the `regrets` array followed by the `strat_sum` array,
//! each as `kind: u8` (`0` = `f32`, `1` = `i16`), `len: u64`, the raw little-endian
//! values, and (for `i16` only) `scales_len: u64` plus the raw `f32` scales.
//!
//! The codec is lossless: decoding returns bit-identical arrays, so a resumed solve is
//! bit-identical to one that never stopped ([`crate::cfr::Solver::from_checkpoint`]).

use std::io::{Read, Write};

use sha2::{Digest, Sha256};

use crate::cfr::{CheckpointArray, CheckpointArrayRef, Solver, SolverCheckpoint, StorageMode};
use crate::game::Game;

/// Six-byte magic prefix identifying a FeltPrep checkpoint.
pub const FPCKPT_MAGIC: [u8; 6] = *b"FPCKP\0";
/// Current checkpoint container version.
pub const FPCKPT_VERSION: u16 = 1;
/// Fixed header byte size.
pub const FPCKPT_HEADER_LEN: usize = 64;
/// Fast zstd level: checkpoints are written on every finished solve, so encode speed
/// matters more than ratio.
const ZSTD_LEVEL: i32 = 1;

/// Exact payload byte length of one encoded array.
fn array_payload_len(a: CheckpointArrayRef<'_>) -> u64 {
    match a {
        CheckpointArrayRef::F32(v) => 1 + 8 + 4 * v.len() as u64,
        CheckpointArrayRef::I16 { data, scales } => 1 + 8 + 2 * data.len() as u64 + 8 + 4 * scales.len() as u64,
    }
}

/// Streams one array into `w` in fixed-size chunks so no full uncompressed copy of the
/// payload is ever materialized.
fn write_array<W: Write>(w: &mut W, a: CheckpointArrayRef<'_>) -> std::io::Result<()> {
    const CHUNK: usize = 16 * 1024;
    let mut buf = Vec::with_capacity(CHUNK * 4);
    match a {
        CheckpointArrayRef::F32(v) => {
            w.write_all(&[0])?;
            w.write_all(&(v.len() as u64).to_le_bytes())?;
            for chunk in v.chunks(CHUNK) {
                buf.clear();
                chunk.iter().for_each(|x| buf.extend_from_slice(&x.to_le_bytes()));
                w.write_all(&buf)?;
            }
        }
        CheckpointArrayRef::I16 { data, scales } => {
            w.write_all(&[1])?;
            w.write_all(&(data.len() as u64).to_le_bytes())?;
            for chunk in data.chunks(CHUNK) {
                buf.clear();
                chunk.iter().for_each(|x| buf.extend_from_slice(&x.to_le_bytes()));
                w.write_all(&buf)?;
            }
            w.write_all(&(scales.len() as u64).to_le_bytes())?;
            for chunk in scales.chunks(CHUNK) {
                buf.clear();
                chunk.iter().for_each(|x| buf.extend_from_slice(&x.to_le_bytes()));
                w.write_all(&buf)?;
            }
        }
    }
    Ok(())
}

/// Encodes a checkpoint from borrowed arrays (see [`Solver::checkpoint_view`]).
pub fn encode_checkpoint_parts(
    mode: StorageMode,
    iteration: u64,
    regrets: CheckpointArrayRef<'_>,
    strat_sum: CheckpointArrayRef<'_>,
) -> Result<Vec<u8>, String> {
    let uncompressed_len = array_payload_len(regrets) + array_payload_len(strat_sum);
    let mut out = Vec::with_capacity(FPCKPT_HEADER_LEN + 4096);
    out.extend_from_slice(&FPCKPT_MAGIC);
    out.extend_from_slice(&FPCKPT_VERSION.to_le_bytes());
    out.push(match mode {
        StorageMode::F32 => 0,
        StorageMode::I16 => 1,
    });
    out.extend_from_slice(&[0u8; 7]);
    out.extend_from_slice(&iteration.to_le_bytes());
    out.extend_from_slice(&uncompressed_len.to_le_bytes());
    out.extend_from_slice(&[0u8; 32]); // digest, patched below
    debug_assert_eq!(out.len(), FPCKPT_HEADER_LEN);

    let io = |e: std::io::Error| format!("checkpoint zstd compression failed: {e}");
    let mut enc = zstd::stream::write::Encoder::new(out, ZSTD_LEVEL).map_err(io)?;
    write_array(&mut enc, regrets).map_err(io)?;
    write_array(&mut enc, strat_sum).map_err(io)?;
    let mut out = enc.finish().map_err(io)?;

    let digest: [u8; 32] = Sha256::digest(&out[FPCKPT_HEADER_LEN..]).into();
    out[32..64].copy_from_slice(&digest);
    Ok(out)
}

/// Encodes `ckpt` into a zstd-compressed, SHA-256-checked byte buffer.
pub fn encode_checkpoint(ckpt: &SolverCheckpoint) -> Result<Vec<u8>, String> {
    encode_checkpoint_parts(ckpt.mode, ckpt.iteration, ckpt.regrets.as_ref(), ckpt.strat_sum.as_ref())
}

/// Encodes `solver`'s warm-start state straight from its live arrays, without the
/// full-array copy [`Solver::checkpoint`] makes.
pub fn encode_solver_checkpoint<G: Game>(solver: &Solver<G>) -> Result<Vec<u8>, String> {
    let (regrets, strat_sum) = solver.checkpoint_view();
    encode_checkpoint_parts(solver.storage_mode(), solver.iterations(), regrets, strat_sum)
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or("checkpoint length overflow")?;
        if end > self.buf.len() {
            return Err("checkpoint payload truncated".to_string());
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn len(&mut self, elem: usize) -> Result<usize, String> {
        let n = self.u64()?;
        let n = usize::try_from(n).map_err(|_| "checkpoint array too large".to_string())?;
        // Reject lengths the remaining payload cannot possibly hold before allocating.
        if n.saturating_mul(elem) > self.buf.len() - self.pos {
            return Err("checkpoint array length exceeds payload".to_string());
        }
        Ok(n)
    }
    fn f32s(&mut self, n: usize) -> Result<Vec<f32>, String> {
        Ok(self.take(n * 4)?.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
    }
    fn i16s(&mut self, n: usize) -> Result<Vec<i16>, String> {
        Ok(self.take(n * 2)?.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect())
    }
    fn array(&mut self) -> Result<CheckpointArray, String> {
        match self.u8()? {
            0 => {
                let n = self.len(4)?;
                Ok(CheckpointArray::F32(self.f32s(n)?))
            }
            1 => {
                let n = self.len(2)?;
                let data = self.i16s(n)?;
                let s = self.len(4)?;
                let scales = self.f32s(s)?;
                Ok(CheckpointArray::I16 { data, scales })
            }
            k => Err(format!("unknown checkpoint array kind {k}")),
        }
    }
}

/// Decodes a checkpoint produced by [`encode_checkpoint`], enforcing a hard cap on
/// decompressed bytes. Shapes are validated against the game later, by
/// [`crate::cfr::Solver::from_checkpoint`].
pub fn decode_checkpoint(bytes: &[u8], max_uncompressed_bytes: usize) -> Result<SolverCheckpoint, String> {
    if bytes.len() < FPCKPT_HEADER_LEN || bytes[..6] != FPCKPT_MAGIC {
        return Err("not a FeltPrep checkpoint (bad magic or truncated header)".to_string());
    }
    let version = u16::from_le_bytes([bytes[6], bytes[7]]);
    if version != FPCKPT_VERSION {
        return Err(format!("unsupported checkpoint version {version}"));
    }
    let mode = match bytes[8] {
        0 => StorageMode::F32,
        1 => StorageMode::I16,
        m => return Err(format!("unknown checkpoint storage mode {m}")),
    };
    let iteration = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    let uncompressed_len = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    if uncompressed_len > max_uncompressed_bytes as u64 {
        return Err(format!("checkpoint payload ({uncompressed_len} B) exceeds limit ({max_uncompressed_bytes} B)"));
    }
    let compressed = &bytes[FPCKPT_HEADER_LEN..];
    let actual: [u8; 32] = Sha256::digest(compressed).into();
    if actual.as_slice() != &bytes[32..64] {
        return Err("checkpoint SHA-256 integrity check failed".to_string());
    }
    let decoder = zstd::stream::read::Decoder::new(compressed).map_err(|e| format!("checkpoint zstd init: {e}"))?;
    let mut payload = Vec::with_capacity(uncompressed_len as usize);
    decoder
        .take(max_uncompressed_bytes as u64 + 1)
        .read_to_end(&mut payload)
        .map_err(|e| format!("checkpoint zstd decode: {e}"))?;
    if payload.len() as u64 != uncompressed_len {
        return Err("checkpoint decompressed length mismatch".to_string());
    }
    let mut cur = Cursor { buf: &payload, pos: 0 };
    let regrets = cur.array()?;
    let strat_sum = cur.array()?;
    if cur.pos != payload.len() {
        return Err("checkpoint has trailing bytes".to_string());
    }
    Ok(SolverCheckpoint { mode, iteration, regrets, strat_sum })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfr::{DcfrParams, Solver};
    use crate::config::{Sizings, SolveConfig};
    use crate::nlhe::NlheGame;
    use std::sync::atomic::AtomicBool;

    fn river_cfg() -> SolveConfig {
        let mut cfg = SolveConfig {
            board: "Ks 7d 2c 8h 3d".to_string(),
            oop_range: "KK,A4s,A5s,QQ".to_string(),
            ip_range: "TT,JJ,AK".to_string(),
            effective_stack: 20.0,
            starting_pot: 10.0,
            raise_cap: 1,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[50.0], true);
        cfg.sizings.ip.river.bet = Sizings::new(&[50.0], true);
        cfg.sizings.ip.river.raise = Sizings::new(&[100.0], true);
        cfg
    }

    fn roundtrip_resume_matches_continuous(mode: StorageMode) {
        let cfg = river_cfg();
        let params = DcfrParams::from_config(&cfg);
        let never = AtomicBool::new(false);

        let mut straight = Solver::new_with_storage(NlheGame::new(&cfg).unwrap(), mode);
        straight.run_with_cancel(40, &params, 0, None, &never, |_| {});

        let mut first = Solver::new_with_storage(NlheGame::new(&cfg).unwrap(), mode);
        first.run_with_cancel(15, &params, 0, None, &never, |_| {});
        let bytes = encode_checkpoint(&first.checkpoint()).unwrap();
        assert_eq!(bytes, encode_solver_checkpoint(&first).unwrap(), "borrowed and owned encodings agree");
        let ckpt = decode_checkpoint(&bytes, 64 << 20).unwrap();
        assert_eq!(ckpt, first.checkpoint());
        let mut resumed = Solver::from_checkpoint(NlheGame::new(&cfg).unwrap(), ckpt).unwrap();
        resumed.continue_solve(25, &params, 0, None, &never, |_| {});

        assert_eq!(resumed.iterations(), 40);
        assert_eq!(resumed.checkpoint(), straight.checkpoint(), "resume must be bit-identical");
    }

    #[test]
    fn f32_checkpoint_roundtrip_resumes_bit_identically() {
        roundtrip_resume_matches_continuous(StorageMode::F32);
    }

    #[test]
    fn i16_checkpoint_roundtrip_resumes_bit_identically() {
        roundtrip_resume_matches_continuous(StorageMode::I16);
    }

    #[test]
    fn tampered_or_oversized_checkpoints_are_refused() {
        let cfg = river_cfg();
        let solver = Solver::new(NlheGame::new(&cfg).unwrap());
        let mut bytes = encode_checkpoint(&solver.checkpoint()).unwrap();
        assert!(decode_checkpoint(&bytes, 16).unwrap_err().contains("exceeds limit"));
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        assert!(decode_checkpoint(&bytes, 64 << 20).unwrap_err().contains("integrity"));
        assert!(decode_checkpoint(b"nope", 64 << 20).is_err());
    }
}
