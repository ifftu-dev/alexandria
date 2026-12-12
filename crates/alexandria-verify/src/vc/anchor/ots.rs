//! Pure-Rust OpenTimestamps v1 (`.ots`) verifier and Bitcoin block header checker.
//!
//! Hash-only timestamping: an OpenTimestamps proof commits a 32-byte digest
//! through a Merkle/operation tree (`SHA256`, `Append`, `Prepend`, `Reverse`,
//! `Hexlify`, `Fork`) up to one or more Bitcoin block header Merkle roots (or
//! pending calendar attestations). Because it depends only on SHA-256 and
//! Bitcoin proof-of-work headers, a credential timestamped before an
//! asymmetric signature break stays provable afterward.
//!
//! # Security bounds
//!
//! Untrusted `.ots` proofs are parsed with strict bounds on total size,
//! recursion depth, step count, varuint width, operand length, and
//! intermediate message size. Legacy 160-bit hashes (`SHA1`, `RIPEMD160`) are
//! rejected as unsupported.

use serde::{Deserialize, Serialize};

use crate::hash::sha256;

/// OpenTimestamps v1 detached proof header magic (31 bytes).
pub const OTS_HEADER_MAGIC: &[u8; 31] =
    b"\x00OpenTimestamps\x00\x00Proof\x00\xbf\x89\xe2\xe8\x84\xe8\x92\x94";

/// Supported OpenTimestamps major format version.
pub const OTS_VERSION: u64 = 1;

const OP_SHA256: u8 = 0x08;
const OP_APPEND: u8 = 0xf0;
const OP_PREPEND: u8 = 0xf1;
const OP_REVERSE: u8 = 0xf2;
const OP_HEXLIFY: u8 = 0xf3;
const TAG_ATTESTATION: u8 = 0x00;
const TAG_FORK: u8 = 0xff;

const ATTESTATION_TAG_BITCOIN: [u8; 8] = [0x05, 0x88, 0x96, 0x0d, 0x73, 0xd7, 0x19, 0x01];
const ATTESTATION_TAG_PENDING: [u8; 8] = [0x83, 0xdf, 0xe3, 0x0d, 0x2e, 0xf9, 0x0c, 0x8e];

/// Maximum `.ots` proof payload size accepted (64 KiB).
pub const MAX_OTS_BYTES: usize = 64 * 1024;
const MAX_RECURSION_DEPTH: usize = 256;
const MAX_STEPS: usize = 4096;
const MAX_OP_ARG_LEN: usize = 4096;
const MAX_MSG_LEN: usize = 8192;
const MAX_URI_LEN: usize = 1000;

/// How an `.ots` proof commits to an Alexandria batch Merkle root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtsCommitmentMode {
    /// The `.ots` start digest equals the 32-byte batch Merkle root directly.
    DirectRoot,
    /// The `.ots` start digest equals `SHA-256(root_bytes)`.
    Sha256OfRoot,
}

/// High-level attestation state of a parsed `.ots` proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtsStatus {
    /// At least one branch reaches a Bitcoin block header attestation.
    BitcoinAttested,
    /// Only pending calendar server attestations exist (not yet confirmed in Bitcoin).
    Pending,
    /// No Bitcoin or pending attestations were present (e.g. only unknown tags).
    Unattested,
}

/// One Bitcoin block header attestation reached by evaluating the `.ots` tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitcoinAttestation {
    pub block_height: u64,
    /// Expected 32-byte Bitcoin block Merkle root in internal byte order, lower-case hex.
    pub merkle_root: String,
}

/// Result of verifying an `.ots` proof offline against a batch Merkle root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtsVerification {
    pub commitment_mode: OtsCommitmentMode,
    pub status: OtsStatus,
    pub bitcoin_attestations: Vec<BitcoinAttestation>,
    pub pending_uris: Vec<String>,
}

/// Verified match between an `.ots` Bitcoin attestation and a supplied 80-byte
/// Bitcoin block header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitcoinHeaderMatch {
    pub block_height: u64,
    /// Bitcoin block hash in standard display (big-endian) lower-case hex.
    pub block_hash: String,
    /// Block Merkle root in internal byte order, lower-case hex.
    pub merkle_root: String,
    /// Block header timestamp (Unix seconds).
    pub block_time_unix: u32,
}

/// Errors returned when parsing or verifying an OpenTimestamps proof or
/// Bitcoin block header.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OtsError {
    #[error("OpenTimestamps proof exceeds maximum size ({0} bytes)")]
    TooLarge(usize),
    #[error("unexpected end of OpenTimestamps proof")]
    UnexpectedEof,
    #[error("invalid OpenTimestamps header magic")]
    BadMagic,
    #[error("unsupported OpenTimestamps version {0}")]
    UnsupportedVersion(u64),
    #[error("unsupported OpenTimestamps operation tag 0x{0:02x}")]
    UnsupportedOp(u8),
    #[error("OpenTimestamps varuint overflow")]
    VarUintOverflow,
    #[error("OpenTimestamps length {len} outside allowed range {min}..={max}")]
    BadLength { min: usize, max: usize, len: usize },
    #[error("OpenTimestamps intermediate message exceeded maximum length")]
    MessageTooLarge,
    #[error("OpenTimestamps proof exceeded maximum recursion depth")]
    RecursionLimitExceeded,
    #[error("OpenTimestamps proof exceeded maximum operation count")]
    StepLimitExceeded,
    #[error("invalid OpenTimestamps pending calendar URI")]
    InvalidPendingUri,
    #[error("malformed OpenTimestamps attestation payload")]
    MalformedAttestation,
    #[error("Bitcoin attestation commitment must be 32 bytes, got {0}")]
    InvalidBitcoinDigestLength(usize),
    #[error("trailing bytes after OpenTimestamps proof")]
    TrailingBytes,
    #[error("OpenTimestamps start digest does not commit to expected Merkle root")]
    DigestMismatch,
    #[error("unrecognised OpenTimestamps network {0:?}")]
    UnsupportedNetwork(String),
    #[error("OpenTimestamps proof has no Bitcoin block header attestation")]
    NoBitcoinAttestation,
    #[error("Bitcoin block header proof-of-work target check failed")]
    InvalidBitcoinProofOfWork,
    #[error(
        "Bitcoin block header at height {height} does not match any OpenTimestamps attestation"
    )]
    BitcoinHeaderMismatch { height: u64 },
}

/// Check whether `network` names a recognised Bitcoin network for OpenTimestamps.
pub fn ots_network_valid(network: &str) -> bool {
    matches!(
        network,
        "bitcoin-mainnet" | "bitcoin-testnet" | "bitcoin-signet" | "bitcoin-regtest"
    )
}

/// Parse and evaluate an OpenTimestamps v1 `.ots` proof against a 32-byte
/// batch Merkle `root`.
///
/// Accepts proofs whose SHA-256 start digest equals either `root` directly
/// (calendar `/digest` stamping) or `SHA-256(root)` (file hashing of the
/// 32-byte root).
pub fn verify_ots_proof(ots_bytes: &[u8], root: &[u8; 32]) -> Result<OtsVerification, OtsError> {
    if ots_bytes.len() > MAX_OTS_BYTES {
        return Err(OtsError::TooLarge(ots_bytes.len()));
    }
    let mut r = Reader::new(ots_bytes);

    let magic = r.read_exact(OTS_HEADER_MAGIC.len())?;
    if magic != OTS_HEADER_MAGIC {
        return Err(OtsError::BadMagic);
    }

    let version = r.read_varuint()?;
    if version != OTS_VERSION {
        return Err(OtsError::UnsupportedVersion(version));
    }

    let file_hash_op = r.read_byte()?;
    if file_hash_op != OP_SHA256 {
        return Err(OtsError::UnsupportedOp(file_hash_op));
    }

    let start_digest = r.read_exact(32)?;
    let root_sha256 = sha256(root);
    let commitment_mode = if start_digest == root {
        OtsCommitmentMode::DirectRoot
    } else if start_digest == root_sha256 {
        OtsCommitmentMode::Sha256OfRoot
    } else {
        return Err(OtsError::DigestMismatch);
    };

    let mut ctx = EvalContext {
        steps: 0,
        bitcoin_attestations: Vec::new(),
        pending_uris: Vec::new(),
    };
    eval_step(&mut r, start_digest, None, MAX_RECURSION_DEPTH, &mut ctx)?;

    if !r.is_eof() {
        return Err(OtsError::TrailingBytes);
    }

    let status = if !ctx.bitcoin_attestations.is_empty() {
        OtsStatus::BitcoinAttested
    } else if !ctx.pending_uris.is_empty() {
        OtsStatus::Pending
    } else {
        OtsStatus::Unattested
    };

    Ok(OtsVerification {
        commitment_mode,
        status,
        bitcoin_attestations: ctx.bitcoin_attestations,
        pending_uris: ctx.pending_uris,
    })
}

/// Verify an `.ots` verification result against a supplied 80-byte Bitcoin
/// block header at `block_height`.
///
/// Checks:
/// 1. The proof contains at least one Bitcoin attestation.
/// 2. The 80-byte header satisfies its own compact proof-of-work target (`nBits`).
/// 3. An attestation at `block_height` has a 32-byte Merkle root matching
///    bytes `36..68` of `header`.
pub fn verify_bitcoin_header(
    verification: &OtsVerification,
    block_height: u64,
    header: &[u8; 80],
) -> Result<BitcoinHeaderMatch, OtsError> {
    if verification.bitcoin_attestations.is_empty() {
        return Err(OtsError::NoBitcoinAttestation);
    }

    let header_merkle_root = &header[36..68];
    let block_time_unix = u32::from_le_bytes([header[68], header[69], header[70], header[71]]);
    let bits = u32::from_le_bytes([header[72], header[73], header[74], header[75]]);
    let block_hash_internal = sha256(&sha256(header));

    if !check_bitcoin_pow(&block_hash_internal, bits) {
        return Err(OtsError::InvalidBitcoinProofOfWork);
    }

    let merkle_root_hex = hex::encode(header_merkle_root);
    let matched = verification.bitcoin_attestations.iter().any(|att| {
        att.block_height == block_height && att.merkle_root.eq_ignore_ascii_case(&merkle_root_hex)
    });
    if !matched {
        return Err(OtsError::BitcoinHeaderMismatch {
            height: block_height,
        });
    }

    let mut display_hash = block_hash_internal;
    display_hash.reverse();

    Ok(BitcoinHeaderMatch {
        block_height,
        block_hash: hex::encode(display_hash),
        merkle_root: merkle_root_hex,
        block_time_unix,
    })
}

/// Check Bitcoin compact proof-of-work target: `block_hash_be <= target(nBits)`.
fn check_bitcoin_pow(block_hash_internal: &[u8; 32], bits: u32) -> bool {
    let exponent = (bits >> 24) as usize;
    let mantissa = bits & 0x007f_ffff;
    // Reject negative sign bit, zero target, or exponent > 32 bytes.
    if (bits & 0x0080_0000) != 0 || mantissa == 0 || exponent == 0 || exponent > 32 {
        return false;
    }

    let mut target_be = [0u8; 32];
    let m_bytes = [
        ((mantissa >> 16) & 0xff) as u8,
        ((mantissa >> 8) & 0xff) as u8,
        (mantissa & 0xff) as u8,
    ];
    if exponent <= 3 {
        let shift = 3 - exponent;
        for (i, b) in m_bytes[..exponent].iter().enumerate() {
            target_be[32 - exponent + i] = *b >> (8 * shift);
        }
    } else {
        let start = 32 - exponent;
        target_be[start] = m_bytes[0];
        target_be[start + 1] = m_bytes[1];
        target_be[start + 2] = m_bytes[2];
    }

    let mut hash_be = *block_hash_internal;
    hash_be.reverse();
    hash_be <= target_be
}

struct EvalContext {
    steps: usize,
    bitcoin_attestations: Vec<BitcoinAttestation>,
    pending_uris: Vec<String>,
}

fn eval_step(
    r: &mut Reader<'_>,
    msg: &[u8],
    preset_tag: Option<u8>,
    depth: usize,
    ctx: &mut EvalContext,
) -> Result<(), OtsError> {
    if depth == 0 {
        return Err(OtsError::RecursionLimitExceeded);
    }
    ctx.steps += 1;
    if ctx.steps > MAX_STEPS {
        return Err(OtsError::StepLimitExceeded);
    }

    let tag = match preset_tag {
        Some(t) => t,
        None => r.read_byte()?,
    };

    match tag {
        TAG_ATTESTATION => parse_attestation(r, msg, ctx),
        TAG_FORK => {
            let mut next_tag = TAG_FORK;
            while next_tag == TAG_FORK {
                eval_step(r, msg, None, depth - 1, ctx)?;
                next_tag = r.read_byte()?;
            }
            eval_step(r, msg, Some(next_tag), depth - 1, ctx)
        }
        OP_SHA256 => {
            let next = sha256(msg);
            eval_step(r, &next, None, depth - 1, ctx)
        }
        OP_APPEND => {
            let arg = r.read_varbytes(1, MAX_OP_ARG_LEN)?;
            if msg.len() + arg.len() > MAX_MSG_LEN {
                return Err(OtsError::MessageTooLarge);
            }
            let mut next = Vec::with_capacity(msg.len() + arg.len());
            next.extend_from_slice(msg);
            next.extend_from_slice(arg);
            eval_step(r, &next, None, depth - 1, ctx)
        }
        OP_PREPEND => {
            let arg = r.read_varbytes(1, MAX_OP_ARG_LEN)?;
            if arg.len() + msg.len() > MAX_MSG_LEN {
                return Err(OtsError::MessageTooLarge);
            }
            let mut next = Vec::with_capacity(arg.len() + msg.len());
            next.extend_from_slice(arg);
            next.extend_from_slice(msg);
            eval_step(r, &next, None, depth - 1, ctx)
        }
        OP_REVERSE => {
            if msg.is_empty() {
                return Err(OtsError::BadLength {
                    min: 1,
                    max: MAX_MSG_LEN,
                    len: 0,
                });
            }
            let next: Vec<u8> = msg.iter().copied().rev().collect();
            eval_step(r, &next, None, depth - 1, ctx)
        }
        OP_HEXLIFY => {
            if msg.is_empty() {
                return Err(OtsError::BadLength {
                    min: 1,
                    max: MAX_MSG_LEN,
                    len: 0,
                });
            }
            if msg.len() * 2 > MAX_MSG_LEN {
                return Err(OtsError::MessageTooLarge);
            }
            let next = hex::encode(msg).into_bytes();
            eval_step(r, &next, None, depth - 1, ctx)
        }
        other => Err(OtsError::UnsupportedOp(other)),
    }
}

fn parse_attestation(
    r: &mut Reader<'_>,
    msg: &[u8],
    ctx: &mut EvalContext,
) -> Result<(), OtsError> {
    let tag = r.read_exact(8)?;
    let payload_len = usize::try_from(r.read_varuint()?).map_err(|_| OtsError::VarUintOverflow)?;
    if payload_len > MAX_OP_ARG_LEN {
        return Err(OtsError::BadLength {
            min: 0,
            max: MAX_OP_ARG_LEN,
            len: payload_len,
        });
    }
    let payload = r.read_exact(payload_len)?;
    let mut pr = Reader::new(payload);

    if tag == ATTESTATION_TAG_BITCOIN {
        let block_height = pr.read_varuint()?;
        if !pr.is_eof() {
            return Err(OtsError::MalformedAttestation);
        }
        if msg.len() != 32 {
            return Err(OtsError::InvalidBitcoinDigestLength(msg.len()));
        }
        ctx.bitcoin_attestations.push(BitcoinAttestation {
            block_height,
            merkle_root: hex::encode(msg),
        });
    } else if tag == ATTESTATION_TAG_PENDING {
        let uri_bytes = pr.read_varbytes(1, MAX_URI_LEN)?;
        if !pr.is_eof() {
            return Err(OtsError::MalformedAttestation);
        }
        let uri = std::str::from_utf8(uri_bytes).map_err(|_| OtsError::InvalidPendingUri)?;
        if !uri
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':'))
        {
            return Err(OtsError::InvalidPendingUri);
        }
        ctx.pending_uris.push(uri.to_string());
    }
    // Unknown attestation tags are permitted by OTS v1 and ignored.
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn is_eof(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn read_byte(&mut self) -> Result<u8, OtsError> {
        let b = *self.bytes.get(self.pos).ok_or(OtsError::UnexpectedEof)?;
        self.pos += 1;
        Ok(b)
    }

    fn read_exact(&mut self, n: usize) -> Result<&'a [u8], OtsError> {
        let end = self.pos.checked_add(n).ok_or(OtsError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(OtsError::UnexpectedEof);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_varuint(&mut self) -> Result<u64, OtsError> {
        let mut value: u64 = 0;
        let mut shift: u32 = 0;
        loop {
            let b = self.read_byte()?;
            let low = u64::from(b & 0x7f);
            if shift >= 64 || (shift == 63 && low > 1) {
                return Err(OtsError::VarUintOverflow);
            }
            value |= low << shift;
            if (b & 0x80) == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn read_varbytes(&mut self, min: usize, max: usize) -> Result<&'a [u8], OtsError> {
        let len = usize::try_from(self.read_varuint()?).map_err(|_| OtsError::VarUintOverflow)?;
        if len < min || len > max {
            return Err(OtsError::BadLength { min, max, len });
        }
        self.read_exact(len)
    }
}

/// Minimal OTS v1 proof encoder for deterministic test vectors.
#[cfg(test)]
pub(crate) mod test_ots {
    use super::{
        ATTESTATION_TAG_BITCOIN, ATTESTATION_TAG_PENDING, OP_APPEND, OP_PREPEND, OP_SHA256,
        OTS_HEADER_MAGIC, OTS_VERSION, TAG_ATTESTATION, TAG_FORK,
    };
    use crate::hash::sha256;

    pub(crate) fn write_varuint(out: &mut Vec<u8>, mut val: u64) {
        loop {
            let mut byte = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn write_varbytes(out: &mut Vec<u8>, data: &[u8]) {
        write_varuint(out, data.len() as u64);
        out.extend_from_slice(data);
    }

    fn write_header(out: &mut Vec<u8>, start_digest: &[u8; 32]) {
        out.extend_from_slice(OTS_HEADER_MAGIC);
        write_varuint(out, OTS_VERSION);
        out.push(OP_SHA256);
        out.extend_from_slice(start_digest);
    }

    fn write_bitcoin_attestation(out: &mut Vec<u8>, height: u64) {
        out.push(TAG_ATTESTATION);
        out.extend_from_slice(&ATTESTATION_TAG_BITCOIN);
        let mut payload = Vec::new();
        write_varuint(&mut payload, height);
        write_varbytes(out, &payload);
    }

    fn write_pending_attestation(out: &mut Vec<u8>, uri: &str) {
        out.push(TAG_ATTESTATION);
        out.extend_from_slice(&ATTESTATION_TAG_PENDING);
        let mut payload = Vec::new();
        write_varbytes(&mut payload, uri.as_bytes());
        write_varbytes(out, &payload);
    }

    /// Build a valid OTS v1 proof committing `start_digest` via `Append(nonce) -> SHA256 -> Prepend(sibling) -> SHA256 -> SHA256`
    /// to a Bitcoin attestation at `block_height`, plus a forked pending calendar branch.
    /// Returns `(ots_bytes, final_bitcoin_merkle_root)`.
    pub(crate) fn build_bitcoin_attested_proof(
        start_digest: &[u8; 32],
        nonce: &[u8],
        sibling: &[u8; 32],
        block_height: u64,
        pending_uri: Option<&str>,
    ) -> (Vec<u8>, [u8; 32]) {
        let mut buf = Vec::new();
        write_header(&mut buf, start_digest);

        let mut step1 = Vec::with_capacity(32 + nonce.len());
        step1.extend_from_slice(start_digest);
        step1.extend_from_slice(nonce);
        let h1 = sha256(&step1);

        buf.push(OP_APPEND);
        write_varbytes(&mut buf, nonce);
        buf.push(OP_SHA256);

        if let Some(uri) = pending_uri {
            buf.push(TAG_FORK);
            write_pending_attestation(&mut buf, uri);
        }

        let mut step2 = Vec::with_capacity(64);
        step2.extend_from_slice(sibling);
        step2.extend_from_slice(&h1);
        let merkle_root = sha256(&sha256(&step2));

        buf.push(OP_PREPEND);
        write_varbytes(&mut buf, sibling);
        buf.push(OP_SHA256);
        buf.push(OP_SHA256);
        write_bitcoin_attestation(&mut buf, block_height);

        (buf, merkle_root)
    }

    /// Build a valid OTS v1 pending-only proof with two calendar URIs.
    pub(crate) fn build_pending_proof(
        start_digest: &[u8; 32],
        nonce: &[u8],
        uri_a: &str,
        uri_b: &str,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        write_header(&mut buf, start_digest);
        buf.push(OP_APPEND);
        write_varbytes(&mut buf, nonce);
        buf.push(OP_SHA256);
        buf.push(TAG_FORK);
        write_pending_attestation(&mut buf, uri_a);
        write_pending_attestation(&mut buf, uri_b);
        buf
    }

    /// Mine a valid 80-byte Bitcoin header (regtest difficulty `0x207fffff`)
    /// with the given `merkle_root` and `timestamp`.
    pub(crate) fn mine_regtest_header(merkle_root: &[u8; 32], timestamp: u32) -> [u8; 80] {
        let mut header = [0u8; 80];
        // version = 0x20000000
        header[0..4].copy_from_slice(&0x2000_0000u32.to_le_bytes());
        // prev_block_hash = [0x42; 32]
        header[4..36].copy_from_slice(&[0x42; 32]);
        // merkle_root
        header[36..68].copy_from_slice(merkle_root);
        // time
        header[68..72].copy_from_slice(&timestamp.to_le_bytes());
        // bits = 0x207fffff (regtest max target)
        let bits = 0x207f_ffffu32;
        header[72..76].copy_from_slice(&bits.to_le_bytes());
        for nonce in 0..u32::MAX {
            header[76..80].copy_from_slice(&nonce.to_le_bytes());
            let hash = sha256(&sha256(&header));
            if super::check_bitcoin_pow(&hash, bits) {
                return header;
            }
        }
        unreachable!("regtest PoW always succeeds within a few nonces");
    }
}
