//! FeltPrep `.fpsol` versioned binary solution archive format.
//!
//! Compact, integrity-checked binary storage for [`Solution`] that round-trips
//! bit-identically with `postflop` JSON v1/v2/v3 while achieving ≥5× size reduction
//! and fast load times.
//!
//! # Wire layout (all integers little-endian)
//!
//! Fixed 64-byte header:
//! - `[0..6]`   Magic bytes: `b"FPSOL\0"`
//! - `[6..8]`   `archive_version: u16` (`1`)
//! - `[8..12]`  `flags: u32` (`FLAG_ZSTD = 1`)
//! - `[12..16]` `header_len: u32` (`64`)
//! - `[16..24]` `uncompressed_len: u64`
//! - `[24..32]` `compressed_len: u64`
//! - `[32..64]` `sha256: [u8; 32]` (SHA-256 digest of the compressed payload bytes)
//!
//! Zstd-compressed payload (`uncompressed_len` bytes when decoded):
//! - `meta_json_len: u32` + compact JSON of [`FpsolMetadata`]
//! - `num_decision_nodes: u32`
//! - Node offset index table (`num_decision_nodes` × 20 bytes):
//!   `(node_id: u32, player: u8, num_actions: u8, reserved: u16, combo_count: u32, strategy_offset_floats: u64)`
//! - `total_strategy_floats: u64`
//! - Flat little-endian IEEE-754 `f32` strategy table (`total_strategy_floats * 4` bytes)
//!
//! Action labels are deterministically rebuilt from `GameTree::build(&config, &board)`
//! and every loaded archive runs [`Solution::validate_structure`] before returning.

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::SolveConfig;
use crate::solution::{NodeStrategy, RootCombo, Solution, SolveMeta, FORMAT_VERSION};
use crate::tree::{GameTree, NodeKind};

/// Six-byte magic prefix identifying a FeltPrep `.fpsol` binary archive.
pub const FPSOL_MAGIC: [u8; 6] = *b"FPSOL\0";
/// Current `.fpsol` container version.
pub const FPSOL_ARCHIVE_VERSION: u16 = 1;
/// Fixed header byte size.
pub const FPSOL_HEADER_LEN: usize = 64;
/// Flag indicating the payload is zstd-compressed.
pub const FLAG_ZSTD: u32 = 1;
/// Flag indicating the flat IEEE-754 `f32` strategy table is 4-lane byte-shuffled
/// (all byte-0s, byte-1s, byte-2s, byte-3s grouped contiguously) before zstd compression
/// for significantly better lossless compression of probability floats.
pub const FLAG_F32_SHUFFLE: u32 = 1 << 1;
/// Default flags written by [`encode_fpsol`].
pub const DEFAULT_FLAGS: u32 = FLAG_ZSTD | FLAG_F32_SHUFFLE;
/// Default zstd compression level (fast encode/decode with strong ratio on float arrays).
pub const DEFAULT_ZSTD_LEVEL: i32 = 6;
/// Default cap on decompressed payload size (512 MiB) to defend against zip bombs.
pub const DEFAULT_MAX_UNCOMPRESSED_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
struct FpsolMetadata {
    format_version: u32,
    config: SolveConfig,
    meta: SolveMeta,
    node_count: u32,
    root_combos: [Vec<RootCombo>; 2],
}

/// Returns `true` if `prefix` begins with the `.fpsol` magic bytes (`"FPSOL\0"`).
pub fn is_fpsol_magic(prefix: &[u8]) -> bool {
    prefix.len() >= FPSOL_MAGIC.len() && prefix[..FPSOL_MAGIC.len()] == FPSOL_MAGIC
}

/// Encodes `sol` into a versioned zstd-compressed `.fpsol` byte buffer with SHA-256 checksum.
pub fn encode_fpsol(sol: &Solution) -> Result<Vec<u8>, String> {
    encode_fpsol_with_level(sol, DEFAULT_ZSTD_LEVEL)
}

/// Encodes `sol` into `.fpsol` bytes using an explicit zstd compression `level`.
pub fn encode_fpsol_with_level(sol: &Solution, level: i32) -> Result<Vec<u8>, String> {
    let meta_doc = FpsolMetadata {
        format_version: sol.format_version,
        config: sol.config.clone(),
        meta: sol.meta.clone(),
        node_count: sol.node_count,
        root_combos: sol.root_combos.clone(),
    };
    let meta_json = serde_json::to_vec(&meta_doc).map_err(|e| format!("fpsol metadata encode failed: {e}"))?;
    let meta_json_len = u32::try_from(meta_json.len()).map_err(|_| "fpsol metadata exceeds u32 length".to_string())?;
    let num_nodes = u32::try_from(sol.nodes.len()).map_err(|_| "fpsol decision node count exceeds u32".to_string())?;

    let total_floats: usize = sol.nodes.iter().map(|n| n.strategy.len()).sum();
    let payload_capacity = 4 + meta_json.len() + 4 + sol.nodes.len() * 20 + 8 + total_floats * 4;
    let mut payload = Vec::with_capacity(payload_capacity);

    payload.extend_from_slice(&meta_json_len.to_le_bytes());
    payload.extend_from_slice(&meta_json);
    payload.extend_from_slice(&num_nodes.to_le_bytes());

    let mut offset_floats = 0u64;
    for ns in &sol.nodes {
        let num_actions = u8::try_from(ns.actions.len()).map_err(|_| format!("node {} has >255 actions", ns.node))?;
        payload.extend_from_slice(&ns.node.to_le_bytes());
        payload.push(ns.player);
        payload.push(num_actions);
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&ns.combo_count.to_le_bytes());
        payload.extend_from_slice(&offset_floats.to_le_bytes());
        offset_floats = offset_floats
            .checked_add(ns.strategy.len() as u64)
            .ok_or_else(|| "fpsol strategy offset overflow".to_string())?;
    }

    payload.extend_from_slice(&offset_floats.to_le_bytes());
    let table_start = payload.len();
    let total = offset_floats as usize;
    payload.resize(table_start + total * 4, 0);
    let table = &mut payload[table_start..];
    let mut k = 0usize;
    for ns in &sol.nodes {
        for &v in &ns.strategy {
            let b = v.to_le_bytes();
            table[k] = b[0];
            table[total + k] = b[1];
            table[2 * total + k] = b[2];
            table[3 * total + k] = b[3];
            k += 1;
        }
    }

    let compressed =
        zstd::bulk::compress(&payload, level).map_err(|e| format!("fpsol zstd compression failed: {e}"))?;
    let digest: [u8; 32] = Sha256::digest(&compressed).into();

    let mut out = Vec::with_capacity(FPSOL_HEADER_LEN + compressed.len());
    out.extend_from_slice(&FPSOL_MAGIC);
    out.extend_from_slice(&FPSOL_ARCHIVE_VERSION.to_le_bytes());
    out.extend_from_slice(&DEFAULT_FLAGS.to_le_bytes());
    out.extend_from_slice(&(FPSOL_HEADER_LEN as u32).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    out.extend_from_slice(&digest);
    debug_assert_eq!(out.len(), FPSOL_HEADER_LEN);
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Decodes and fully validates an `.fpsol` archive with the default decompression cap.
pub fn decode_fpsol(bytes: &[u8]) -> Result<Solution, String> {
    decode_fpsol_with_limit(bytes, DEFAULT_MAX_UNCOMPRESSED_BYTES)
}

/// Decodes and validates an `.fpsol` archive while enforcing a hard cap on decompressed
/// bytes (`max_uncompressed_bytes`).
pub fn decode_fpsol_with_limit(bytes: &[u8], max_uncompressed_bytes: usize) -> Result<Solution, String> {
    if bytes.len() < FPSOL_HEADER_LEN {
        return Err(format!("fpsol archive truncated: {} bytes (minimum header is {FPSOL_HEADER_LEN})", bytes.len()));
    }
    if !is_fpsol_magic(bytes) {
        return Err("invalid fpsol magic bytes".to_string());
    }
    let version = u16::from_le_bytes([bytes[6], bytes[7]]);
    if version != FPSOL_ARCHIVE_VERSION {
        return Err(format!("unsupported fpsol archive version {version} (expected {FPSOL_ARCHIVE_VERSION})"));
    }
    let flags = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    if (flags & FLAG_ZSTD) == 0 || (flags & !(FLAG_ZSTD | FLAG_F32_SHUFFLE)) != 0 {
        return Err(format!("unsupported fpsol flags 0x{flags:08x}"));
    }
    let shuffled = (flags & FLAG_F32_SHUFFLE) != 0;
    let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    if header_len != FPSOL_HEADER_LEN {
        return Err(format!("unexpected fpsol header_len {header_len}"));
    }
    let uncompressed_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    let compressed_len = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    let expected_sha = &bytes[32..64];

    if uncompressed_len > max_uncompressed_bytes as u64 {
        return Err(format!(
            "fpsol uncompressed payload ({uncompressed_len} B) exceeds limit ({max_uncompressed_bytes} B)"
        ));
    }
    let payload_compressed = &bytes[FPSOL_HEADER_LEN..];
    if payload_compressed.len() as u64 != compressed_len {
        return Err(format!(
            "fpsol compressed length mismatch: header claims {compressed_len} B, found {} B",
            payload_compressed.len()
        ));
    }

    let actual_sha: [u8; 32] = Sha256::digest(payload_compressed).into();
    if actual_sha.as_slice() != expected_sha {
        return Err("fpsol SHA-256 integrity check failed: archive is corrupted or tampered".into());
    }

    // Stream-decompress with a strict cap so a crafted stream cannot exceed the limit.
    // Cap the initial Vec allocation against the compressed input size so a tiny upload
    // with a spoofed `uncompressed_len` header cannot pre-allocate hundreds of megabytes.
    let decoder = zstd::stream::read::Decoder::new(payload_compressed)
        .map_err(|e| format!("fpsol zstd decoder init failed: {e}"))?;
    let mut limited = decoder.take(max_uncompressed_bytes as u64 + 1);
    let init_cap =
        (uncompressed_len as usize).min(payload_compressed.len().saturating_mul(16).max(4096)).min(16 * 1024 * 1024);
    let mut payload = Vec::with_capacity(init_cap);
    limited.read_to_end(&mut payload).map_err(|e| format!("fpsol zstd decompression failed: {e}"))?;
    if payload.len() > max_uncompressed_bytes {
        return Err(format!("fpsol decompressed stream exceeded cap of {max_uncompressed_bytes} B"));
    }
    if payload.len() as u64 != uncompressed_len {
        return Err(format!(
            "fpsol decompressed length mismatch: header claims {uncompressed_len} B, decoded {} B",
            payload.len()
        ));
    }

    parse_payload(&payload, shuffled)
}

fn read_u32(buf: &[u8], cur: &mut usize) -> Result<u32, String> {
    if *cur + 4 > buf.len() {
        return Err("fpsol payload truncated reading u32".into());
    }
    let v = u32::from_le_bytes(buf[*cur..*cur + 4].try_into().unwrap());
    *cur += 4;
    Ok(v)
}

fn read_u64(buf: &[u8], cur: &mut usize) -> Result<u64, String> {
    if *cur + 8 > buf.len() {
        return Err("fpsol payload truncated reading u64".into());
    }
    let v = u64::from_le_bytes(buf[*cur..*cur + 8].try_into().unwrap());
    *cur += 8;
    Ok(v)
}

fn parse_payload(payload: &[u8], shuffled: bool) -> Result<Solution, String> {
    let mut cur = 0usize;
    let meta_len = read_u32(payload, &mut cur)? as usize;
    if cur + meta_len > payload.len() {
        return Err("fpsol payload truncated reading metadata JSON".into());
    }
    let meta_doc: FpsolMetadata = serde_json::from_slice(&payload[cur..cur + meta_len])
        .map_err(|e| format!("fpsol metadata JSON parse failed: {e}"))?;
    cur += meta_len;

    if meta_doc.format_version > FORMAT_VERSION {
        return Err(format!(
            "fpsol format_version {} is newer than supported {FORMAT_VERSION}",
            meta_doc.format_version
        ));
    }

    let board = meta_doc.config.board_cards().map_err(|e| format!("fpsol config board: {e}"))?;
    let tree =
        GameTree::build(&meta_doc.config, &board).map_err(|e| format!("fpsol config does not build a tree: {e}"))?;

    let num_nodes = read_u32(payload, &mut cur)? as usize;
    let index_bytes = num_nodes.checked_mul(20).ok_or_else(|| "fpsol node index table size overflow".to_string())?;
    if cur + index_bytes > payload.len() {
        return Err("fpsol payload truncated reading node offset index".into());
    }

    struct IndexEntry {
        node: u32,
        player: u8,
        num_actions: u8,
        combo_count: u32,
        offset_floats: u64,
    }

    let mut entries = Vec::with_capacity(num_nodes);
    for _ in 0..num_nodes {
        let node = read_u32(payload, &mut cur)?;
        let player = payload[cur];
        let num_actions = payload[cur + 1];
        cur += 4; // player + num_actions + reserved u16
        let combo_count = read_u32(payload, &mut cur)?;
        let offset_floats = read_u64(payload, &mut cur)?;
        entries.push(IndexEntry { node, player, num_actions, combo_count, offset_floats });
    }

    let total_floats = read_u64(payload, &mut cur)? as usize;
    let table_bytes =
        total_floats.checked_mul(4).ok_or_else(|| "fpsol strategy table byte size overflow".to_string())?;
    if cur + table_bytes != payload.len() {
        return Err(format!(
            "fpsol strategy table length mismatch: expected {table_bytes} B remaining, found {} B",
            payload.len() - cur
        ));
    }
    let float_bytes = &payload[cur..];

    let mut nodes = Vec::with_capacity(num_nodes);
    for e in entries {
        if e.node as usize >= tree.len() {
            return Err(format!("fpsol structure guard failed: node {} out of range ({} nodes)", e.node, tree.len()));
        }
        let actions = match &tree.node(e.node).kind {
            NodeKind::Decision { actions, .. } => {
                if actions.len() != e.num_actions as usize {
                    return Err(format!(
                        "fpsol structure guard failed: node {} action count mismatch (archive {}, tree {})",
                        e.node,
                        e.num_actions,
                        actions.len()
                    ));
                }
                actions.iter().map(|a| a.label.into()).collect()
            }
            other => {
                return Err(format!(
                    "fpsol structure guard failed: node {} is decision in archive but {other:?} in tree",
                    e.node
                ));
            }
        };

        let len_floats = (e.num_actions as usize)
            .checked_mul(e.combo_count as usize)
            .ok_or_else(|| "fpsol strategy slice overflow".to_string())?;
        let start = usize::try_from(e.offset_floats).map_err(|_| "fpsol offset exceeds usize".to_string())?;
        let end = start.checked_add(len_floats).ok_or_else(|| "fpsol offset end overflow".to_string())?;
        if end > total_floats {
            return Err(format!("fpsol node {} slice [{start}..{end}) exceeds total_floats ({total_floats})", e.node));
        }

        let mut strategy = Vec::with_capacity(len_floats);
        if shuffled {
            let p0 = &float_bytes[start..end];
            let p1 = &float_bytes[total_floats + start..total_floats + end];
            let p2 = &float_bytes[2 * total_floats + start..2 * total_floats + end];
            let p3 = &float_bytes[3 * total_floats + start..3 * total_floats + end];
            for idx in 0..len_floats {
                strategy.push(f32::from_le_bytes([p0[idx], p1[idx], p2[idx], p3[idx]]));
            }
        } else {
            for &chunk in float_bytes[start * 4..end * 4].as_chunks::<4>().0 {
                strategy.push(f32::from_le_bytes(chunk));
            }
        }

        nodes.push(NodeStrategy { node: e.node, player: e.player, actions, combo_count: e.combo_count, strategy });
    }

    let sol = Solution {
        format_version: meta_doc.format_version,
        config: meta_doc.config,
        meta: meta_doc.meta,
        node_count: meta_doc.node_count,
        nodes,
        root_combos: meta_doc.root_combos,
    };
    sol.validate_structure()?;
    Ok(sol)
}

impl Solution {
    /// Encodes this solution into a compact `.fpsol` binary archive byte buffer.
    pub fn to_fpsol_bytes(&self) -> Result<Vec<u8>, String> {
        encode_fpsol(self)
    }

    /// Saves this solution as a versioned `.fpsol` binary archive at `path`.
    pub fn save_fpsol(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let bytes = self.to_fpsol_bytes()?;
        let mut file = File::create(path).map_err(|e| format!("cannot create {path:?}: {e}"))?;
        file.write_all(&bytes).map_err(|e| format!("cannot write {path:?}: {e}"))?;
        Ok(())
    }

    /// Loads and validates a solution from an `.fpsol` binary archive buffer.
    pub fn from_fpsol_bytes(bytes: &[u8]) -> Result<Solution, String> {
        decode_fpsol(bytes)
    }

    /// Loads and validates a solution from an `.fpsol` archive buffer with a custom
    /// uncompressed-byte limit.
    pub fn from_fpsol_bytes_with_limit(bytes: &[u8], max_uncompressed_bytes: usize) -> Result<Solution, String> {
        decode_fpsol_with_limit(bytes, max_uncompressed_bytes)
    }

    /// Loads and validates an `.fpsol` binary archive from `path`.
    pub fn load_fpsol(path: impl AsRef<Path>) -> Result<Solution, String> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path:?}: {e}"))?;
        decode_fpsol(&bytes)
    }

    /// Auto-detects `.fpsol` binary archives (`"FPSOL\0"` magic) vs JSON v1/v2/v3 files
    /// and loads + validates either format seamlessly.
    pub fn load_auto(path: impl AsRef<Path>) -> Result<Solution, String> {
        let path = path.as_ref();
        let mut file = File::open(path).map_err(|e| format!("cannot open {path:?}: {e}"))?;
        let mut prefix = [0u8; FPSOL_MAGIC.len()];
        let n = file.read(&mut prefix).map_err(|e| format!("cannot read {path:?}: {e}"))?;
        if is_fpsol_magic(&prefix[..n]) {
            drop(file);
            Self::load_fpsol(path)
        } else {
            drop(file);
            let file = File::open(path).map_err(|e| format!("cannot open {path:?}: {e}"))?;
            Self::from_reader(BufReader::new(file))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfr::{DcfrParams, Solver};
    use crate::config::{NodeLock, Sizings, Tournament};
    use crate::nlhe::NlheGame;

    fn sample_river_solution(with_lock: bool, with_icm: bool) -> Solution {
        let mut cfg = SolveConfig {
            board: "Ks 7d 2c 8h 3d".to_string(),
            oop_range: "KK,A4s,A5s".to_string(),
            ip_range: "TT,JJ".to_string(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[100.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[100.0], false);
        if with_lock {
            cfg.locks.push(NodeLock { line: "".to_string(), player: 0, freqs: Some(vec![0.5, 0.5]), strategy: None });
        }
        if with_icm {
            cfg.tournament =
                Some(Tournament { stacks: vec![10.0, 30.0, 40.0], payouts: vec![0.65, 0.35], seats: [0, 1] });
        }
        let game = NlheGame::new(&cfg).unwrap();
        let mut solver = Solver::new(game);
        solver.run(100, &DcfrParams::default(), 0, |_, _, _| {});
        Solution::from_solver(&solver, 0.042)
    }

    #[test]
    fn fpsol_round_trip_is_bit_identical_for_v1_v2_v3() {
        for (with_lock, with_icm, expected_ver) in [(false, false, 1u32), (true, false, 2u32), (false, true, 3u32)] {
            let sol = sample_river_solution(with_lock, with_icm);
            assert_eq!(sol.format_version, expected_ver);

            let bytes = sol.to_fpsol_bytes().expect("encode fpsol");
            assert!(is_fpsol_magic(&bytes));
            let decoded = Solution::from_fpsol_bytes(&bytes).expect("decode fpsol");
            assert_eq!(decoded, sol, "v{expected_ver} fpsol round-trip must be bit-identical");

            // Also round-trip through JSON -> fpsol -> JSON
            let mut json_buf = Vec::new();
            decoded.to_writer(&mut json_buf).unwrap();
            let from_json = Solution::from_reader(json_buf.as_slice()).unwrap();
            assert_eq!(from_json, sol);
        }
    }

    #[test]
    fn fpsol_rejects_corrupted_payload_and_zip_bomb_cap() {
        let sol = sample_river_solution(false, false);
        let mut bytes = sol.to_fpsol_bytes().unwrap();

        // Flip one byte in the compressed payload -> SHA-256 check fails immediately.
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        let err = Solution::from_fpsol_bytes(&bytes).unwrap_err();
        assert!(err.contains("SHA-256"), "expected SHA-256 error, got: {err}");

        // Restore byte and enforce tiny decompression cap -> rejected cleanly.
        bytes[last] ^= 0x01;
        let cap_err = Solution::from_fpsol_bytes_with_limit(&bytes, 16).unwrap_err();
        assert!(cap_err.contains("exceeds limit"), "expected cap error, got: {cap_err}");

        // Spoofed header claiming 512 MiB uncompressed length for a tiny payload must
        // fail cleanly with a length mismatch without pre-allocating 512 MiB.
        let tiny_compressed = zstd::bulk::compress(b"tiny", 3).unwrap();
        let tiny_sha: [u8; 32] = Sha256::digest(&tiny_compressed).into();
        let mut spoofed = Vec::with_capacity(FPSOL_HEADER_LEN + tiny_compressed.len());
        spoofed.extend_from_slice(&FPSOL_MAGIC);
        spoofed.extend_from_slice(&FPSOL_ARCHIVE_VERSION.to_le_bytes());
        spoofed.extend_from_slice(&DEFAULT_FLAGS.to_le_bytes());
        spoofed.extend_from_slice(&(FPSOL_HEADER_LEN as u32).to_le_bytes());
        spoofed.extend_from_slice(&(DEFAULT_MAX_UNCOMPRESSED_BYTES as u64).to_le_bytes());
        spoofed.extend_from_slice(&(tiny_compressed.len() as u64).to_le_bytes());
        spoofed.extend_from_slice(&tiny_sha);
        spoofed.extend_from_slice(&tiny_compressed);
        let spoof_err = Solution::from_fpsol_bytes(&spoofed).unwrap_err();
        assert!(spoof_err.contains("length mismatch"), "expected mismatch, got: {spoof_err}");

        // Stream bomb: header lies and claims small uncompressed_len, actual zstd stream
        // expands beyond max_uncompressed_bytes -> caught by Take cap.
        let zeros = vec![0u8; 64 * 1024];
        let bomb_compressed = zstd::bulk::compress(&zeros, 3).unwrap();
        let bomb_sha: [u8; 32] = Sha256::digest(&bomb_compressed).into();
        let mut bomb = Vec::with_capacity(FPSOL_HEADER_LEN + bomb_compressed.len());
        bomb.extend_from_slice(&FPSOL_MAGIC);
        bomb.extend_from_slice(&FPSOL_ARCHIVE_VERSION.to_le_bytes());
        bomb.extend_from_slice(&DEFAULT_FLAGS.to_le_bytes());
        bomb.extend_from_slice(&(FPSOL_HEADER_LEN as u32).to_le_bytes());
        bomb.extend_from_slice(&128u64.to_le_bytes());
        bomb.extend_from_slice(&(bomb_compressed.len() as u64).to_le_bytes());
        bomb.extend_from_slice(&bomb_sha);
        bomb.extend_from_slice(&bomb_compressed);
        let bomb_err = Solution::from_fpsol_bytes_with_limit(&bomb, 1024).unwrap_err();
        assert!(bomb_err.contains("exceeded cap"), "expected cap error, got: {bomb_err}");
    }

    #[test]
    fn load_auto_reads_both_json_and_fpsol() {
        let sol = sample_river_solution(false, false);
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let json_path = dir.join(format!("feltprep_auto_{pid}.json"));
        let fpsol_path = dir.join(format!("feltprep_auto_{pid}.fpsol"));

        sol.save(&json_path).unwrap();
        sol.save_fpsol(&fpsol_path).unwrap();

        let from_json = Solution::load_auto(&json_path).unwrap();
        let from_fpsol = Solution::load_auto(&fpsol_path).unwrap();
        std::fs::remove_file(&json_path).ok();
        std::fs::remove_file(&fpsol_path).ok();

        assert_eq!(from_json, sol);
        assert_eq!(from_fpsol, sol);
    }
}
