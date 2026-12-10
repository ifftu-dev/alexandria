//! Integrity anchors (spec §11.3.1, §14.12.3).
//!
//! An issuer's node anchors a batch of credentials at once: it builds an
//! RFC 6962 / RFC 9162 BLAKE3 Merkle tree over their integrity hashes `H(c)`
//! and commits the root to one or more external timestamping layers:
//!
//! - **Cardano** (`kind: "cardano"`): a confirmed Cardano transaction carrying
//!   label-1697 version-2 metadata. The anchor record embeds `network`,
//!   `tx_hash`, and the exact `signed_tx_cbor` bytes so any verifier can check
//!   transaction hash, metadata hash binding, batch root, network, required
//!   signers, and the issuer's Ed25519 witness signature completely offline
//!   with zero chain API.
//! - **OpenTimestamps** (`kind: "opentimestamps"`): a hash-only `.ots` v1
//!   proof committing the batch root up to one or more Bitcoin block header
//!   Merkle roots (or pending calendar attestations). Because it relies only
//!   on SHA-256 and Bitcoin headers, a credential timestamped before a
//!   signature break remains provable afterward.
//!
//! Each credential carries an [`AnchorReceipt`]: its position in the batch,
//! the sibling hashes up to the root, and the kind-specific [`AnchorRecord`].
//! A verifier checks the receipt offline and, when confirming ledger
//! inclusion, pairs it with the caller's observation ([`IntegrityAnchor`]) via
//! [`AnchorEvidence`].
//!
//! # Tree
//!
//! RFC 6962 / RFC 9162 Merkle tree with BLAKE3 and domain separation:
//!
//! ```text
//! leaf  = BLAKE3(0x00 || H(c))
//! node  = BLAKE3(0x01 || left || right)
//! MTH({d})  = leaf(d)
//! MTH(D[n]) = node(MTH(D[0:k]), MTH(D[k:n])), k = largest power of two < n
//! ```
//!
//! This crate performs no I/O and talks to no chain.

pub mod cardano;
pub mod ots;

use serde::{Deserialize, Serialize};

use super::{canonicalize::canonicalize, VcError, VerifiableCredential};

pub use cardano::{
    cardano_network_matches, parse_cardano_tx_summary, verify_cardano_tx_bytes,
    CardanoAnchorMetadata, CardanoTxError, CardanoTxSummary, ParsedCardanoAnchorTx,
    CARDANO_ANCHOR_LABEL, CARDANO_ANCHOR_METADATA_VERSION,
};
pub use ots::{
    ots_network_valid, verify_bitcoin_header, verify_ots_proof, BitcoinAttestation,
    BitcoinHeaderMatch, OtsCommitmentMode, OtsError, OtsStatus, OtsVerification,
};

/// Permanent anchor receipt format version.
pub const RECEIPT_VERSION: u32 = 2;

/// Anchor ledger / timestamping backend kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorKind {
    Cardano,
    Opentimestamps,
}

impl AnchorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cardano => "cardano",
            Self::Opentimestamps => "opentimestamps",
        }
    }
}

/// Cardano-specific fields of a permanent [`AnchorReceipt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardanoAnchorRecord {
    /// Cardano network name (e.g. `"preprod"`, `"mainnet"`, `"preview"`).
    pub network: String,
    /// Blake2b-256 hash of the transaction body, lower-case hex.
    pub tx_hash: String,
    /// Exact signed Cardano transaction CBOR bytes, lower-case hex.
    pub signed_tx_cbor: String,
    /// RFC 3339 UTC confirmation timestamp when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchored_at: Option<String>,
    /// Confirmed block height when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_height: Option<u64>,
    /// Confirmed absolute slot when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u64>,
}

/// OpenTimestamps-specific fields of a permanent [`AnchorReceipt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTimestampsAnchorRecord {
    /// Bitcoin network name (e.g. `"bitcoin-mainnet"`, `"bitcoin-testnet"`).
    pub network: String,
    /// OpenTimestamps v1 detached proof (`.ots`) bytes, lower-case hex.
    pub ots_proof: String,
    /// Attested Bitcoin block height once upgraded from pending, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitcoin_block_height: Option<u64>,
    /// RFC 3339 UTC block timestamp when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchored_at: Option<String>,
}

/// Kind-tagged anchor proof payload flattened into [`AnchorReceipt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnchorRecord {
    Cardano(CardanoAnchorRecord),
    Opentimestamps(OpenTimestampsAnchorRecord),
}

/// Proof that one credential's `H(c)` is a leaf of an anchored batch, together
/// with the self-contained proof bytes for its anchor kind. A sidecar to the
/// credential: never embedded in it, so the signature is unaffected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorReceipt {
    /// [`RECEIPT_VERSION`].
    pub v: u32,
    /// The leaf's position in the batch, from 0.
    pub leaf_index: u64,
    /// Number of leaves in the batch.
    pub leaf_count: u64,
    /// RFC 9162 audit path, leaf to root, lower-case hex.
    pub path: Vec<String>,
    /// The batch root, lower-case hex.
    pub root: String,
    /// The issuer that anchored the batch.
    pub issuer_did: String,
    /// Kind-specific network and self-contained proof bytes.
    #[serde(flatten)]
    pub anchor: AnchorRecord,
}

impl AnchorReceipt {
    pub fn kind(&self) -> AnchorKind {
        match &self.anchor {
            AnchorRecord::Cardano(_) => AnchorKind::Cardano,
            AnchorRecord::Opentimestamps(_) => AnchorKind::Opentimestamps,
        }
    }

    pub fn network(&self) -> &str {
        match &self.anchor {
            AnchorRecord::Cardano(c) => &c.network,
            AnchorRecord::Opentimestamps(o) => &o.network,
        }
    }

    pub fn cardano(&self) -> Option<&CardanoAnchorRecord> {
        match &self.anchor {
            AnchorRecord::Cardano(c) => Some(c),
            AnchorRecord::Opentimestamps(_) => None,
        }
    }

    pub fn opentimestamps(&self) -> Option<&OpenTimestampsAnchorRecord> {
        match &self.anchor {
            AnchorRecord::Opentimestamps(o) => Some(o),
            AnchorRecord::Cardano(_) => None,
        }
    }

    pub fn tx_hash(&self) -> Option<&str> {
        self.cardano().map(|c| c.tx_hash.as_str())
    }

    /// Stable 64-character lower-case hex identifier for indexing this receipt:
    /// `tx_hash` for Cardano, or `SHA-256(ots_proof_bytes)` for OpenTimestamps.
    /// Returns `None` if the underlying hex is malformed.
    pub fn reference_id(&self) -> Option<String> {
        match &self.anchor {
            AnchorRecord::Cardano(c) => {
                if is_hex32(&c.tx_hash) {
                    Some(c.tx_hash.to_ascii_lowercase())
                } else {
                    None
                }
            }
            AnchorRecord::Opentimestamps(o) => {
                let bytes = hex::decode(&o.ots_proof).ok()?;
                Some(hex::encode(crate::hash::sha256(&bytes)))
            }
        }
    }
}

/// What the caller observed on the external chain to confirm inclusion of an
/// anchor record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IntegrityAnchor {
    /// One confirmed Cardano label-1697 anchor transaction, as observed on the
    /// named network.
    Cardano {
        /// Cardano network name (e.g. `"preprod"`, `"mainnet"`).
        network: String,
        /// `root` from the metadata: hex Merkle root over the batch.
        root: String,
        /// `leaf_count` from the metadata.
        leaf_count: u64,
        /// `issuer_did` from the metadata.
        issuer_did: String,
        /// The transaction's required signers, as hex Ed25519 key hashes.
        required_signers: Vec<String>,
        /// The anchoring transaction hash.
        tx_hash: String,
        /// Signed Cardano transaction CBOR bytes, lower-case hex.
        signed_tx_cbor: String,
        /// When the ledger confirmed the transaction, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchored_at: Option<String>,
        /// Confirmed block height, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block_height: Option<u64>,
        /// Confirmed absolute slot, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<u64>,
    },
    /// A confirmed Bitcoin block header for an OpenTimestamps attestation.
    Opentimestamps {
        /// Bitcoin network name (e.g. `"bitcoin-mainnet"`).
        network: String,
        /// Attested Bitcoin block height.
        bitcoin_block_height: u64,
        /// Raw 80-byte Bitcoin block header, lower-case hex (160 hex chars).
        block_header_hex: String,
        /// Block timestamp in RFC 3339 UTC format, if known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchored_at: Option<String>,
    },
}

impl IntegrityAnchor {
    pub fn kind(&self) -> AnchorKind {
        match self {
            Self::Cardano { .. } => AnchorKind::Cardano,
            Self::Opentimestamps { .. } => AnchorKind::Opentimestamps,
        }
    }

    pub fn network(&self) -> &str {
        match self {
            Self::Cardano { network, .. } | Self::Opentimestamps { network, .. } => network,
        }
    }

    pub fn anchored_at(&self) -> Option<&str> {
        match self {
            Self::Cardano { anchored_at, .. } | Self::Opentimestamps { anchored_at, .. } => {
                anchored_at.as_deref()
            }
        }
    }
}

/// What a store hands the verifier: the credential's receipt and the ledger
/// observation confirming its inclusion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorEvidence {
    pub receipt: AnchorReceipt,
    pub observed: IntegrityAnchor,
}

/// Result of offline anchor record verification (without querying any chain).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OfflineAnchorVerification {
    Cardano(ParsedCardanoAnchorTx),
    Opentimestamps(OtsVerification),
}

/// Why an anchor receipt failed offline verification.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnchorVerifyError {
    #[error("unsupported anchor receipt version {0}")]
    UnsupportedReceiptVersion(u32),
    #[error("anchor receipt kind mismatch: expected {expected}, got {actual}")]
    WrongAnchorKind {
        expected: &'static str,
        actual: &'static str,
    },
    #[error("merkle inclusion proof failed to fold to receipt root")]
    MerkleProofMismatch,
    #[error("anchor receipt issuer_did does not match credential issuer")]
    IssuerMismatch,
    #[error("invalid hex encoding in anchor proof bytes")]
    InvalidHex,
    #[error("cardano anchor transaction verification failed: {0}")]
    Cardano(#[from] CardanoTxError),
    #[error("cardano transaction metadata does not match receipt fields")]
    CardanoReceiptMismatch,
    #[error("OpenTimestamps proof verification failed: {0}")]
    Opentimestamps(#[from] OtsError),
}

/// `H(c)`: BLAKE3 over the JCS-canonical credential with `proofValue` emptied,
/// lower-case hex. It names the signed content rather than one signature over
/// it, and it is the leaf value an anchor commits to.
pub fn integrity_hash(credential: &VerifiableCredential) -> Result<String, VcError> {
    let mut unsigned = credential.clone();
    for proof in &mut unsigned.proof {
        proof.proof_value.clear();
    }
    let value = serde_json::to_value(&unsigned)?;
    let bytes = canonicalize(&value)?;
    Ok(hex::encode(blake3::hash(&bytes).as_bytes()))
}

fn leaf_hash(leaf: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&[0x00]);
    hasher.update(leaf);
    *hasher.finalize().as_bytes()
}

fn node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&[0x01]);
    hasher.update(left);
    hasher.update(right);
    *hasher.finalize().as_bytes()
}

/// Largest power of two strictly less than `n` (`n >= 2`).
fn split(n: usize) -> usize {
    let mut k = 1;
    while k * 2 < n {
        k *= 2;
    }
    k
}

/// Merkle root over `leaves` (each an `H(c)`), in batch order.
///
/// # Panics
/// On an empty batch: there is nothing to anchor.
pub fn merkle_root(leaves: &[[u8; 32]]) -> [u8; 32] {
    assert!(!leaves.is_empty(), "an anchor batch has at least one leaf");
    if leaves.len() == 1 {
        return leaf_hash(&leaves[0]);
    }
    let k = split(leaves.len());
    node_hash(&merkle_root(&leaves[..k]), &merkle_root(&leaves[k..]))
}

/// RFC 9162 audit path for `leaves[index]`, ordered leaf to root.
///
/// # Panics
/// When `index` is out of range.
pub fn merkle_path(leaves: &[[u8; 32]], index: usize) -> Vec<[u8; 32]> {
    assert!(index < leaves.len(), "leaf index out of range");
    if leaves.len() == 1 {
        return Vec::new();
    }
    let k = split(leaves.len());
    let (mut path, sibling) = if index < k {
        (merkle_path(&leaves[..k], index), merkle_root(&leaves[k..]))
    } else {
        (
            merkle_path(&leaves[k..], index - k),
            merkle_root(&leaves[..k]),
        )
    };
    path.push(sibling);
    path
}

fn decode32(hex_str: &str) -> Option<[u8; 32]> {
    hex::decode(hex_str).ok()?.try_into().ok()
}

fn is_hex32(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Fold `credential_hash` up `receipt.path` (RFC 9162 §2.1.3.2) and return the
/// root it reaches, lower-case hex. `None` when the receipt is malformed: an
/// index outside the batch, a path too long for its size, or bad hex.
pub fn receipt_root(credential_hash: &str, receipt: &AnchorReceipt) -> Option<String> {
    if receipt.leaf_index >= receipt.leaf_count {
        return None;
    }
    let mut fnode = receipt.leaf_index;
    let mut snode = receipt.leaf_count - 1;
    let mut r = leaf_hash(&decode32(credential_hash)?);
    for sibling in &receipt.path {
        let p = decode32(sibling)?;
        if snode == 0 {
            return None;
        }
        if fnode & 1 == 1 || fnode == snode {
            r = node_hash(&p, &r);
            while fnode & 1 == 0 && fnode != 0 {
                fnode >>= 1;
                snode >>= 1;
            }
        } else {
            r = node_hash(&r, &p);
        }
        fnode >>= 1;
        snode >>= 1;
    }
    (snode == 0).then(|| hex::encode(r))
}

/// The Cardano key hash of an issuer's Ed25519 verifying key: Blake2b-224
/// lower-case hex.
pub fn issuer_key_hash_from_verifying_key(vk: &ed25519_dalek::VerifyingKey) -> String {
    hex::encode(crate::hash::blake2b_224(vk.as_bytes()))
}

/// The Cardano key hash of a long-form `did:peer:4` issuer: Blake2b-224 of its
/// `#key-ed25519` public key, lower-case hex. `None` for anything that is not
/// a valid long-form `did:peer:4`.
pub fn issuer_key_hash(issuer_long_did: &str) -> Option<String> {
    let keys = crate::did::IdentityPublicKeys::from_long_did(&crate::did::Did(
        issuer_long_did.to_string(),
    ))
    .ok()?;
    Some(issuer_key_hash_from_verifying_key(&keys.ed25519))
}

/// Check the Merkle proof and self-contained offline proof bytes of `receipt`
/// for `credential_hash` (without needing the full credential or any chain API).
pub fn receipt_is_structurally_valid(credential_hash: &str, receipt: &AnchorReceipt) -> bool {
    receipt_is_structurally_valid_with_doc(credential_hash, receipt, None)
}

/// Like [`receipt_is_structurally_valid`], additionally binding a Cardano
/// receipt's witness signature to the `#key-ed25519` key committed in
/// `issuer_did_document` when supplied.
pub fn receipt_is_structurally_valid_with_doc(
    credential_hash: &str,
    receipt: &AnchorReceipt,
    issuer_did_document: Option<&str>,
) -> bool {
    if receipt.v != RECEIPT_VERSION {
        return false;
    }
    let Some(folded) = receipt_root(credential_hash, receipt) else {
        return false;
    };
    if !folded.eq_ignore_ascii_case(&receipt.root) {
        return false;
    }
    match &receipt.anchor {
        AnchorRecord::Cardano(c) => {
            let expected_vk = match issuer_did_document {
                Some(doc) => {
                    let Ok(keys) = crate::did::IdentityPublicKeys::resolve_from_did_or_doc(
                        &crate::did::Did(receipt.issuer_did.clone()),
                        Some(doc),
                    ) else {
                        return false;
                    };
                    Some(keys.ed25519)
                }
                None => None,
            };
            let Ok(cbor) = hex::decode(&c.signed_tx_cbor) else {
                return false;
            };
            let Ok(parsed) =
                verify_cardano_tx_bytes(&cbor, &c.tx_hash, &c.network, expected_vk.as_ref())
            else {
                return false;
            };
            parsed.root.eq_ignore_ascii_case(&receipt.root)
                && parsed.leaf_count == receipt.leaf_count
                && crate::did::did_matches(&parsed.issuer_did, &receipt.issuer_did)
        }
        AnchorRecord::Opentimestamps(o) => {
            if !ots_network_valid(&o.network) {
                return false;
            }
            if crate::did::parse_did(&receipt.issuer_did).is_err() {
                return false;
            }
            let Some(root_bytes) = decode32(&receipt.root) else {
                return false;
            };
            let Ok(ots_bytes) = hex::decode(&o.ots_proof) else {
                return false;
            };
            verify_ots_proof(&ots_bytes, &root_bytes).is_ok()
        }
    }
}

/// Verify a Cardano [`AnchorReceipt`] completely offline with zero chain API:
/// resolves `#key-ed25519` from `credential`'s `did:peer:4` identity (long-form
/// issuer or attached `issuerDidDocument`) and delegates to
/// [`verify_cardano_anchor_offline_with_key`].
pub fn verify_cardano_anchor_offline(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
) -> Result<ParsedCardanoAnchorTx, AnchorVerifyError> {
    let keys = crate::did::IdentityPublicKeys::resolve_from_did_or_doc(
        credential.issuer.id(),
        credential.issuer_did_document.as_deref(),
    )
    .map_err(|_| AnchorVerifyError::Cardano(CardanoTxError::UnsupportedIssuerDid))?;
    verify_cardano_anchor_offline_with_key(receipt, credential, credential_hash, &keys.ed25519)
}

/// Verify a Cardano [`AnchorReceipt`] completely offline against an already
/// resolved issuer `#key-ed25519` verifying key: checks receipt version, issuer
/// match, Merkle leaf inclusion proof, CBOR transaction hash, metadata hash
/// binding, label-1697 version-2 fields, network agreement, required signers,
/// and the issuer's Ed25519 witness signature.
pub fn verify_cardano_anchor_offline_with_key(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
    issuer_ed25519: &ed25519_dalek::VerifyingKey,
) -> Result<ParsedCardanoAnchorTx, AnchorVerifyError> {
    if receipt.v != RECEIPT_VERSION {
        return Err(AnchorVerifyError::UnsupportedReceiptVersion(receipt.v));
    }
    let AnchorRecord::Cardano(cardano) = &receipt.anchor else {
        return Err(AnchorVerifyError::WrongAnchorKind {
            expected: "cardano",
            actual: receipt.kind().as_str(),
        });
    };
    if !crate::did::did_matches(&receipt.issuer_did, credential.issuer.as_str()) {
        return Err(AnchorVerifyError::IssuerMismatch);
    }
    let folded =
        receipt_root(credential_hash, receipt).ok_or(AnchorVerifyError::MerkleProofMismatch)?;
    if !folded.eq_ignore_ascii_case(&receipt.root) {
        return Err(AnchorVerifyError::MerkleProofMismatch);
    }
    let cbor = hex::decode(&cardano.signed_tx_cbor).map_err(|_| AnchorVerifyError::InvalidHex)?;
    let parsed = verify_cardano_tx_bytes(
        &cbor,
        &cardano.tx_hash,
        &cardano.network,
        Some(issuer_ed25519),
    )?;
    if !parsed.root.eq_ignore_ascii_case(&receipt.root)
        || parsed.leaf_count != receipt.leaf_count
        || !crate::did::did_matches(&parsed.issuer_did, &receipt.issuer_did)
    {
        return Err(AnchorVerifyError::CardanoReceiptMismatch);
    }
    Ok(parsed)
}

/// Verify an OpenTimestamps [`AnchorReceipt`] completely offline: checks
/// receipt version, issuer match, Merkle leaf inclusion proof, network name,
/// and evaluates the `.ots` commitment chain from `receipt.root` up to all
/// Bitcoin block header and pending calendar attestations.
pub fn verify_ots_anchor_offline(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
) -> Result<OtsVerification, AnchorVerifyError> {
    if receipt.v != RECEIPT_VERSION {
        return Err(AnchorVerifyError::UnsupportedReceiptVersion(receipt.v));
    }
    let AnchorRecord::Opentimestamps(ots_rec) = &receipt.anchor else {
        return Err(AnchorVerifyError::WrongAnchorKind {
            expected: "opentimestamps",
            actual: receipt.kind().as_str(),
        });
    };
    if !crate::did::did_matches(&receipt.issuer_did, credential.issuer.as_str()) {
        return Err(AnchorVerifyError::IssuerMismatch);
    }
    if !ots_network_valid(&ots_rec.network) {
        return Err(AnchorVerifyError::Opentimestamps(
            OtsError::UnsupportedNetwork(ots_rec.network.clone()),
        ));
    }
    let folded =
        receipt_root(credential_hash, receipt).ok_or(AnchorVerifyError::MerkleProofMismatch)?;
    if !folded.eq_ignore_ascii_case(&receipt.root) {
        return Err(AnchorVerifyError::MerkleProofMismatch);
    }
    let root_bytes = decode32(&receipt.root).ok_or(AnchorVerifyError::MerkleProofMismatch)?;
    let ots_bytes = hex::decode(&ots_rec.ots_proof).map_err(|_| AnchorVerifyError::InvalidHex)?;
    let verification = verify_ots_proof(&ots_bytes, &root_bytes)?;
    Ok(verification)
}

/// Verify an OpenTimestamps [`AnchorReceipt`] offline and check it against a
/// supplied 80-byte Bitcoin block header at `block_height`.
pub fn verify_ots_anchor_with_header(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
    block_height: u64,
    block_header_80: &[u8; 80],
) -> Result<BitcoinHeaderMatch, AnchorVerifyError> {
    let verification = verify_ots_anchor_offline(receipt, credential, credential_hash)?;
    let matched = verify_bitcoin_header(&verification, block_height, block_header_80)?;
    Ok(matched)
}

/// Verify any [`AnchorReceipt`] offline according to its `kind`.
pub fn verify_anchor_offline(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
) -> Result<OfflineAnchorVerification, AnchorVerifyError> {
    verify_anchor_offline_with_key(receipt, credential, credential_hash, None)
}

/// Like [`verify_anchor_offline`], using a caller-resolved issuer `#key-ed25519`
/// key for Cardano receipts when available (e.g. when the credential carries
/// only a short-form `did:peer:4` and the document lives in a store).
pub fn verify_anchor_offline_with_key(
    receipt: &AnchorReceipt,
    credential: &VerifiableCredential,
    credential_hash: &str,
    issuer_ed25519: Option<&ed25519_dalek::VerifyingKey>,
) -> Result<OfflineAnchorVerification, AnchorVerifyError> {
    match &receipt.anchor {
        AnchorRecord::Cardano(_) => match issuer_ed25519 {
            Some(vk) => {
                verify_cardano_anchor_offline_with_key(receipt, credential, credential_hash, vk)
            }
            None => verify_cardano_anchor_offline(receipt, credential, credential_hash),
        }
        .map(OfflineAnchorVerification::Cardano),
        AnchorRecord::Opentimestamps(_) => {
            verify_ots_anchor_offline(receipt, credential, credential_hash)
                .map(OfflineAnchorVerification::Opentimestamps)
        }
    }
}

/// Whether `evidence` anchors this credential:
///
/// - For **Cardano**: `evidence.receipt` passes
///   [`verify_cardano_anchor_offline_with_key`] against `issuer_ed25519` and
///   `evidence.observed` confirms the same network, transaction hash, signed
///   CBOR bytes, root, leaf count, issuer DID, and required signer on chain.
/// - For **OpenTimestamps**: `evidence.receipt` passes
///   [`verify_ots_anchor_offline`] with a Bitcoin block header attestation
///   whose height and Merkle root match the 80-byte PoW-valid Bitcoin header
///   in `evidence.observed` on the same network.
///
/// Hex case is not significant.
pub fn anchor_matches(
    evidence: &AnchorEvidence,
    credential: &VerifiableCredential,
    credential_hash: &str,
    issuer_ed25519: &ed25519_dalek::VerifyingKey,
) -> bool {
    let receipt = &evidence.receipt;
    match (&receipt.anchor, &evidence.observed) {
        (
            AnchorRecord::Cardano(rec),
            IntegrityAnchor::Cardano {
                network,
                root,
                leaf_count,
                issuer_did,
                required_signers,
                tx_hash,
                signed_tx_cbor,
                ..
            },
        ) => {
            let Ok(parsed) = verify_cardano_anchor_offline_with_key(
                receipt,
                credential,
                credential_hash,
                issuer_ed25519,
            ) else {
                return false;
            };
            let key_hash = issuer_key_hash_from_verifying_key(issuer_ed25519);
            rec.network == *network
                && parsed.root.eq_ignore_ascii_case(root)
                && parsed.leaf_count == *leaf_count
                && parsed.tx_hash.eq_ignore_ascii_case(tx_hash)
                && crate::did::did_matches(&parsed.issuer_did, issuer_did)
                && rec.signed_tx_cbor.eq_ignore_ascii_case(signed_tx_cbor)
                && required_signers
                    .iter()
                    .any(|signer| signer.eq_ignore_ascii_case(&key_hash))
        }
        (
            AnchorRecord::Opentimestamps(rec),
            IntegrityAnchor::Opentimestamps {
                network,
                bitcoin_block_height,
                block_header_hex,
                ..
            },
        ) => {
            if rec.network != *network {
                return false;
            }
            if let Some(expected_height) = rec.bitcoin_block_height {
                if expected_height != *bitcoin_block_height {
                    return false;
                }
            }
            let Ok(header_vec) = hex::decode(block_header_hex) else {
                return false;
            };
            let Ok(header): Result<[u8; 80], _> = header_vec.try_into() else {
                return false;
            };
            verify_ots_anchor_with_header(
                receipt,
                credential,
                credential_hash,
                *bitcoin_block_height,
                &header,
            )
            .is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vc::anchor::cardano::test_cbor::build_signed_anchor_tx;
    use crate::vc::anchor::ots::test_ots::{
        build_bitcoin_attested_proof, build_pending_proof, mine_regtest_header,
    };

    fn leaf(n: u8) -> [u8; 32] {
        [n; 32]
    }

    // Worked examples straight from the spec's hashing rule, written out by
    // hand rather than through the tree code.
    fn h_leaf(l: [u8; 32]) -> [u8; 32] {
        let mut b = vec![0x00];
        b.extend_from_slice(&l);
        *blake3::hash(&b).as_bytes()
    }
    fn h_node(l: [u8; 32], r: [u8; 32]) -> [u8; 32] {
        let mut b = vec![0x01];
        b.extend_from_slice(&l);
        b.extend_from_slice(&r);
        *blake3::hash(&b).as_bytes()
    }

    #[test]
    fn tree_roots_follow_the_rfc6962_shape() {
        let (a, b, c, d, e) = (leaf(1), leaf(2), leaf(3), leaf(4), leaf(5));
        assert_eq!(merkle_root(&[a]), h_leaf(a));
        assert_eq!(merkle_root(&[a, b]), h_node(h_leaf(a), h_leaf(b)));
        assert_eq!(
            merkle_root(&[a, b, c]),
            h_node(h_node(h_leaf(a), h_leaf(b)), h_leaf(c))
        );
        let ab_cd = h_node(h_node(h_leaf(a), h_leaf(b)), h_node(h_leaf(c), h_leaf(d)));
        assert_eq!(merkle_root(&[a, b, c, d, e]), h_node(ab_cd, h_leaf(e)));
    }

    #[test]
    fn audit_path_of_the_last_odd_leaf_is_its_left_sibling_subtree() {
        let leaves = [leaf(1), leaf(2), leaf(3)];
        let ab = h_node(h_leaf(leaves[0]), h_leaf(leaves[1]));
        assert_eq!(merkle_path(&leaves, 2), vec![ab]);
        assert_eq!(
            merkle_path(&leaves, 0),
            vec![h_leaf(leaves[1]), h_leaf(leaves[2])]
        );
    }

    fn receipt_for(leaves: &[[u8; 32]], index: usize) -> AnchorReceipt {
        let key = crate::vc::sign::HybridSigningKey::from_ed25519_derived(
            ed25519_dalek::SigningKey::from_bytes(&[7; 32]),
        );
        let issuer_did = key.short_did().as_str().to_string();
        let root = hex::encode(merkle_root(leaves));
        let (cbor, tx_hash) = build_signed_anchor_tx(
            key.ed25519(),
            &issuer_did,
            &root,
            leaves.len() as u64,
            "2026-12-10T00:00:00Z",
            0,
        );
        AnchorReceipt {
            v: RECEIPT_VERSION,
            leaf_index: index as u64,
            leaf_count: leaves.len() as u64,
            path: merkle_path(leaves, index).iter().map(hex::encode).collect(),
            root,
            issuer_did,
            anchor: AnchorRecord::Cardano(CardanoAnchorRecord {
                network: "preprod".into(),
                tx_hash,
                signed_tx_cbor: hex::encode(cbor),
                anchored_at: Some("2026-12-10T00:01:00Z".into()),
                block_height: Some(5_396_285),
                slot: Some(138_642_728),
            }),
        }
    }

    #[test]
    fn every_leaf_of_a_256_leaf_batch_folds_to_the_root() {
        let leaves: Vec<[u8; 32]> = (0..=255u8).map(leaf).collect();
        let root = hex::encode(merkle_root(&leaves));
        for (i, l) in leaves.iter().enumerate() {
            let receipt = receipt_for(&leaves, i);
            assert_eq!(
                receipt_root(&hex::encode(l), &receipt).as_deref(),
                Some(root.as_str())
            );
            assert!(receipt_is_structurally_valid(&hex::encode(l), &receipt));
        }
    }

    #[test]
    fn a_receipt_folds_to_the_root_only_for_its_own_leaf_and_position() {
        let leaves: Vec<[u8; 32]> = (1..=5u8).map(leaf).collect();
        let root = hex::encode(merkle_root(&leaves));
        let receipt = receipt_for(&leaves, 3);
        assert_eq!(
            receipt_root(&hex::encode(leaves[3]), &receipt).unwrap(),
            root
        );
        assert_ne!(
            receipt_root(&hex::encode(leaves[2]), &receipt).unwrap(),
            root
        );
        let moved = AnchorReceipt {
            leaf_index: 2,
            ..receipt.clone()
        };
        assert_ne!(
            receipt_root(&hex::encode(leaves[3]), &moved),
            Some(root.clone())
        );
        let out_of_range = AnchorReceipt {
            leaf_index: 5,
            ..receipt.clone()
        };
        assert_eq!(receipt_root(&hex::encode(leaves[3]), &out_of_range), None);
        let mut short = receipt.clone();
        short.path.pop();
        assert_ne!(receipt_root(&hex::encode(leaves[3]), &short), Some(root));
        assert_eq!(receipt_root("not hex", &receipt), None);
    }

    #[test]
    fn the_issuer_key_hash_is_blake2b_224_of_the_did_peer_4_ed25519_key() {
        let key = crate::vc::sign::HybridSigningKey::from_ed25519_derived(
            ed25519_dalek::SigningKey::from_bytes(&[7; 32]),
        );
        let expected = hex::encode(crate::hash::blake2b_224(
            key.ed25519().verifying_key().as_bytes(),
        ));
        assert_eq!(
            issuer_key_hash(key.long_did().as_str()).as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(issuer_key_hash("did:web:example.org"), None);
        assert_eq!(
            issuer_key_hash("did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT"),
            None
        );
    }

    #[test]
    fn cardano_anchor_receipt_serializes_with_explicit_kind_and_network() {
        let leaves = [leaf(1), leaf(2)];
        let receipt = receipt_for(&leaves, 0);
        let val = serde_json::to_value(&receipt).unwrap();
        assert_eq!(val["v"], RECEIPT_VERSION);
        assert_eq!(val["kind"], "cardano");
        assert_eq!(val["network"], "preprod");
        assert!(val["signed_tx_cbor"].as_str().unwrap().len() > 100);
        let back: AnchorReceipt = serde_json::from_value(val).unwrap();
        assert_eq!(back, receipt);
    }

    #[test]
    fn cardano_offline_tx_verification_rejects_tampering_wrong_network_and_bad_witness() {
        let hybrid = crate::vc::sign::HybridSigningKey::from_ed25519_derived(
            ed25519_dalek::SigningKey::from_bytes(&[9; 32]),
        );
        let key = hybrid.ed25519();
        let vk = key.verifying_key();
        let other_vk = ed25519_dalek::SigningKey::from_bytes(&[10; 32]).verifying_key();
        let issuer_did = hybrid.short_did().as_str().to_string();
        let root = hex::encode(merkle_root(&[leaf(42)]));
        let (cbor, tx_hash) =
            build_signed_anchor_tx(key, &issuer_did, &root, 1, "2026-12-10T00:00:00Z", 0);

        // Honest preprod verification succeeds offline (both with explicit
        // `#key-ed25519` and during key-less ledger observation).
        let parsed = verify_cardano_tx_bytes(&cbor, &tx_hash, "preprod", Some(&vk)).unwrap();
        assert_eq!(parsed.tx_hash, tx_hash);
        assert_eq!(parsed.root, root);
        assert_eq!(parsed.leaf_count, 1);
        assert_eq!(parsed.issuer_did, issuer_did);
        assert_eq!(parsed.network_id, Some(0));
        assert_eq!(
            verify_cardano_tx_bytes(&cbor, &tx_hash, "preprod", None).unwrap(),
            parsed
        );

        // Wrong expected issuer verifying key is rejected.
        assert_eq!(
            verify_cardano_tx_bytes(&cbor, &tx_hash, "preprod", Some(&other_vk)),
            Err(CardanoTxError::IssuerNotRequiredSigner)
        );

        // Legacy did:key in label-1697 metadata is rejected outright.
        let (legacy_cbor, legacy_tx_hash) = build_signed_anchor_tx(
            key,
            "did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT",
            &root,
            1,
            "2026-12-10T00:00:00Z",
            0,
        );
        assert_eq!(
            verify_cardano_tx_bytes(&legacy_cbor, &legacy_tx_hash, "preprod", Some(&vk)),
            Err(CardanoTxError::UnsupportedIssuerDid)
        );
        assert_eq!(
            verify_cardano_tx_bytes(&legacy_cbor, &legacy_tx_hash, "preprod", None),
            Err(CardanoTxError::UnsupportedIssuerDid)
        );

        // Wrong network ("mainnet" expects network_id == 1, tx has 0).
        assert!(matches!(
            verify_cardano_tx_bytes(&cbor, &tx_hash, "mainnet", Some(&vk)),
            Err(CardanoTxError::NetworkMismatch { .. })
        ));

        // Wrong tx_hash.
        assert!(matches!(
            verify_cardano_tx_bytes(&cbor, &"00".repeat(32), "preprod", Some(&vk)),
            Err(CardanoTxError::TxHashMismatch { .. })
        ));

        // Tampered metadata byte breaks auxiliary_data_hash binding.
        let mut tampered_aux = cbor.clone();
        let last = tampered_aux.len() - 5;
        tampered_aux[last] ^= 0x01;
        assert!(verify_cardano_tx_bytes(&tampered_aux, &tx_hash, "preprod", Some(&vk)).is_err());

        // Trailing bytes rejected.
        let mut trailing = cbor.clone();
        trailing.push(0x00);
        assert_eq!(
            verify_cardano_tx_bytes(&trailing, &tx_hash, "preprod", Some(&vk)),
            Err(CardanoTxError::TrailingBytes)
        );

        // Flip a byte inside the Ed25519 signature -> InvalidWitnessSignature.
        let mut bad_sig = cbor.clone();
        // Find the 64-byte signature prefix (0x58 0x40) in witness set.
        let sig_marker = bad_sig
            .windows(2)
            .position(|w| w == [0x58, 0x40])
            .expect("64-byte signature bstr");
        bad_sig[sig_marker + 10] ^= 0xff;
        assert_eq!(
            verify_cardano_tx_bytes(&bad_sig, &tx_hash, "preprod", Some(&vk)),
            Err(CardanoTxError::InvalidWitnessSignature)
        );

        // Flip is_valid from true (0xf5) to false (0xf4).
        let mut invalid_script = cbor.clone();
        let is_valid_pos = invalid_script
            .iter()
            .position(|&b| b == 0xf5)
            .expect("is_valid true marker");
        invalid_script[is_valid_pos] = 0xf4;
        assert_eq!(
            verify_cardano_tx_bytes(&invalid_script, &tx_hash, "preprod", Some(&vk)),
            Err(CardanoTxError::ScriptValidationFailed)
        );
    }

    // Real OpenTimestamps v1 pending proof vector (bob & alice calendars).
    const OTS_REAL_PENDING_VECTOR: &[u8] = b"\
\x00\x4f\x70\x65\x6e\x54\x69\x6d\x65\x73\x74\x61\x6d\x70\x73\x00\x00\x50\x72\x6f\x6f\x66\x00\xbf\x89\xe2\xe8\x84\xe8\x92\
\x94\x01\x08\xa7\x0d\xfe\x69\xc5\xa0\xd6\x28\x16\x78\x1a\xbb\x6e\x17\x77\x85\x47\x18\x62\x4a\x0d\x19\x42\x31\xad\xb1\x4c\
\x32\xee\x54\x38\xa4\xf0\x10\x7a\x46\x05\xde\x0a\x5b\x37\xcb\x21\x17\x59\xc6\x81\x2b\xfe\x2e\x08\xff\xf0\x10\x24\x4b\x79\
\xd5\x78\xaa\x38\xe3\x4f\x42\x7b\x0f\x3e\xd2\x55\xa5\x08\xf1\x04\x58\xa4\xc2\x57\xf0\x08\xa1\xa9\x2c\x61\xd5\x41\x72\x06\
\x00\x83\xdf\xe3\x0d\x2e\xf9\x0c\x8e\x2c\x2b\x68\x74\x74\x70\x73\x3a\x2f\x2f\x62\x6f\x62\x2e\x62\x74\x63\x2e\x63\x61\x6c\
\x65\x6e\x64\x61\x72\x2e\x6f\x70\x65\x6e\x74\x69\x6d\x65\x73\x74\x61\x6d\x70\x73\x2e\x6f\x72\x67\xf0\x10\xe0\x27\x85\x91\
\xe2\x88\x68\x19\xba\x7b\x3d\xdd\x63\x2e\xd3\xfe\x08\xf1\x04\x58\xa4\xc2\x56\xf0\x08\x38\xf2\xc7\xf4\xba\xf4\xbc\xd7\x00\
\x83\xdf\xe3\x0d\x2e\xf9\x0c\x8e\x2e\x2d\x68\x74\x74\x70\x73\x3a\x2f\x2f\x61\x6c\x69\x63\x65\x2e\x62\x74\x63\x2e\x63\x61\
\x6c\x65\x6e\x64\x61\x72\x2e\x6f\x70\x65\x6e\x74\x69\x6d\x65\x73\x74\x61\x6d\x70\x73\x2e\x6f\x72\x67";

    // Real OpenTimestamps v1 Bitcoin-attested proof vector (blocks 449399 and 449397).
    const OTS_REAL_BITCOIN_VECTOR: &[u8] = b"\
\x00\x4f\x70\x65\x6e\x54\x69\x6d\x65\x73\x74\x61\x6d\x70\x73\x00\x00\x50\x72\x6f\x6f\x66\x00\xbf\x89\xe2\xe8\x84\xe8\x92\
\x94\x01\x08\x6f\xd9\xc1\xc4\xf0\x96\xb7\x7e\x6d\x44\x57\xba\xc1\xc7\xf5\x10\x10\xd3\x18\xdb\x48\x3f\x28\x68\xd3\x79\x58\
\x43\xf0\x98\xd3\x78\xf0\x10\xe2\xe2\x24\x43\x9e\x7f\x0f\xdd\x8c\x1e\xea\xc7\x3e\xa7\x39\xdb\x08\xf1\x20\xa5\x74\x44\x4a\
\xa5\x00\x02\xb6\xfe\x5a\xf2\x46\x26\x70\x0a\x4b\xfc\x95\x0d\x61\xf8\x13\x7c\xc3\x9d\xa8\x2d\x53\x27\x6c\x9d\x66\x08\xf0\
\x20\x02\xf3\x1f\xd5\xa2\xf0\xff\x08\xf7\xe0\x73\x38\x4b\x4f\xf5\x2b\xc5\xa0\x26\xf6\xfe\x42\x4a\x3b\x6c\x83\x58\x0e\x76\
\x9e\x59\xd2\x08\xf0\x20\xe0\xea\x0a\x32\x87\xcc\xb1\x0f\x39\x1c\x62\xf6\x8e\xb5\xa2\xde\x1d\x13\xbc\x24\xc5\xc0\xb4\x0f\
\x6a\x03\xe3\x6b\xbb\xa7\xaa\xb0\x08\xf0\x20\xd9\xc3\xfa\x8a\x65\xbb\x0c\xcf\xb3\x38\x5c\xc2\x03\x42\x05\x94\xe2\xe5\xa9\
\x34\x41\xbf\xf8\x5c\xcc\x53\xd1\x63\x9b\x0f\x2c\x85\x08\xf0\x20\x2f\xc4\x1f\x43\xb7\xab\xb0\x51\xf2\xe9\xee\x08\x39\xb8\
\x61\x9a\xd8\xc7\xb0\xc4\x04\xcd\xfc\xcd\xd5\xd0\x90\xbb\x3b\x42\xa8\x89\x08\xf0\x20\x0b\xae\x5b\x64\x92\x16\x89\xf7\xb3\
\xee\x1f\x86\xb1\xae\x79\xea\x7e\xd3\xd8\x22\x08\x4f\x3a\x2c\xed\xb3\x75\xd1\xc2\x36\x05\x93\x08\xf1\x20\xe9\x31\xb8\x22\
\x28\xdb\x72\xb4\x9e\x9c\x33\x9c\x3f\xd8\xa2\x48\x16\x26\x48\xc3\x0e\x3c\x03\x1d\xb5\x40\x20\x76\xf4\xe1\x9d\x48\x08\xf1\
\x20\x37\xe1\x51\xfe\x09\x9e\x20\x8f\x90\xfe\x51\x11\x65\x0f\x81\x38\xdf\xd3\x2f\xa8\x5f\x21\x30\xf1\x6c\xd5\xe9\x91\xb4\
\xf9\x48\x1c\x08\xff\xf0\x10\x2c\x2b\xd1\x10\x61\x89\x89\xd9\xa4\xc6\xbf\x60\xa8\xde\xec\x50\x08\xf1\x04\x58\x83\xf1\x71\
\xf0\x08\x6d\x45\x80\xfc\x64\xdf\xa9\x79\xff\x00\x83\xdf\xe3\x0d\x2e\xf9\x0c\x8e\x2c\x2b\x68\x74\x74\x70\x73\x3a\x2f\x2f\
\x62\x6f\x62\x2e\x62\x74\x63\x2e\x63\x61\x6c\x65\x6e\x64\x61\x72\x2e\x6f\x70\x65\x6e\x74\x69\x6d\x65\x73\x74\x61\x6d\x70\
\x73\x2e\x6f\x72\x67\x08\xf1\xae\x01\x01\x00\x00\x00\x01\x7e\x85\x5c\xd0\x5c\xb2\x31\x1f\xea\x5f\xed\xde\xea\x21\xbe\x34\
\xa5\x98\x2e\xb3\xfb\xa9\xbd\xca\x1d\x9e\xf9\x8a\x80\x05\xe1\x22\x00\x00\x00\x00\x48\x47\x30\x44\x02\x20\x3d\x4d\xec\x68\
\x13\xb7\xe2\x87\x0e\xc5\x38\xb3\x88\x2c\xd0\x5e\x5d\xb5\x71\xd7\x51\x1b\x6e\x31\x98\x69\x46\x2b\x02\x9f\xf2\x5a\x02\x20\
\x3e\xeb\x26\x3b\x36\x1a\x2b\x48\x20\xe9\x9c\xed\xce\xa1\x47\x1a\xcd\x4b\xee\x47\x3a\x23\xa8\x2f\xaf\xcf\xf1\xbe\x13\x15\
\xb3\x45\x01\xfd\xff\xff\xff\x02\xe3\x14\x13\x00\x00\x00\x00\x00\x23\x21\x02\x76\x18\xa4\x61\xfd\x2d\x26\xc4\xba\x77\xf1\
\xf7\xcd\x8a\xc5\x57\x7e\xea\x66\x5f\xfb\xc9\xa8\xde\x3c\x2e\x55\x91\x1c\xf0\x9f\x73\xac\x00\x00\x00\x00\x00\x00\x00\x00\
\x22\x6a\x20\xf0\x04\x73\xdb\x06\x00\x08\x08\xf0\x20\xa3\xb9\x56\xff\xca\xc2\x63\xfb\xd6\x6b\x33\x1e\x9c\x06\xa4\xb0\x96\
\x34\x2c\xff\xa7\x5a\xc8\x09\x90\x50\xd8\xda\x1c\x14\x94\x10\x08\x08\xf1\x20\x6c\x3c\x90\x80\x96\x2b\x36\x5f\xc4\x3e\x1f\
\xc6\x10\xe6\x91\x23\x7e\x33\x3e\x59\x98\xf8\xa8\x5d\xe3\xac\xf5\x79\x3c\x7d\x7d\x96\x08\x08\xf1\x20\x13\x88\x3d\x43\x52\
\xa3\x8a\x7f\x1b\xe2\xf4\x3a\xe3\x8d\xc3\x8f\xd4\x75\x39\xe4\xf1\xb1\x43\x90\xbe\x7d\x27\x0b\xb3\xf8\x1d\x4e\x08\x08\xf1\
\x20\x86\xe1\xb5\x77\xf7\xc7\xa1\xfd\x34\x52\x92\x81\xba\xcd\xec\x29\x3d\xa4\xd8\xac\xe8\x62\x2a\x6c\x04\xd9\x99\x05\x7d\
\x8b\x8e\x62\x08\x08\xf0\x20\xbf\x6b\x64\xf8\x33\x89\x98\x5d\x0a\xf4\xf7\xb4\x75\x3b\xb6\x8e\x57\x09\xff\xf1\x00\xa3\xdb\
\x0c\xb6\x1e\x6e\x44\xff\x8c\xf6\xae\x08\x08\xf1\x20\xfa\x8b\x54\x69\x92\xb6\x1c\xe2\xf1\xa9\x2f\x82\xde\x54\x5d\xae\x0d\
\xa7\x03\xef\x93\x2b\x6e\x4b\xda\x52\x3f\x2a\xec\x61\x7e\x5f\x08\x08\xf0\x20\x25\x61\xe8\xf4\xc2\x4d\x32\xc2\x14\x1c\x74\
\x64\x6d\xb0\x67\x30\x7f\x6c\x6e\x17\x05\xa4\xf5\x05\xb8\xab\x81\xaf\x1c\x16\x54\xc2\x08\x08\xf1\x20\x51\x7a\x29\xcb\x81\
\x52\x6f\x3b\x28\x71\x6f\xff\xb2\x4d\x5c\x8b\x6d\x6c\xcc\xd4\xb9\x8e\xec\xc9\xaa\xf0\x00\x37\x08\xb4\x25\x22\x08\x08\x00\
\x05\x88\x96\x0d\x73\xd7\x19\x01\x03\xf7\xb6\x1b\xf0\x10\x75\x85\xd6\x34\x8e\x2c\x8a\x1c\x7e\xd0\xa6\x97\x7a\xe4\xd2\xad\
\x08\xf1\x04\x58\x83\xf1\x71\xf0\x08\x5d\xeb\x89\x67\x36\x2e\x06\xb6\xff\x00\x83\xdf\xe3\x0d\x2e\xf9\x0c\x8e\x2e\x2d\x68\
\x74\x74\x70\x73\x3a\x2f\x2f\x61\x6c\x69\x63\x65\x2e\x62\x74\x63\x2e\x63\x61\x6c\x65\x6e\x64\x61\x72\x2e\x6f\x70\x65\x6e\
\x74\x69\x6d\x65\x73\x74\x61\x6d\x70\x73\x2e\x6f\x72\x67\x08\xf0\x20\x41\x41\x13\x62\xbc\xe1\x8d\x16\xff\x66\x0b\x43\x1a\
\x64\x4b\xb6\xc4\xa1\xf0\x65\x55\x62\x7a\xe0\x07\x8c\x7b\xb7\x21\x48\x0e\x4b\x08\xf0\x20\xd8\x68\x49\x86\xc4\x82\x11\x22\
\xca\x9f\x66\x6c\x55\x07\xb8\x9d\x89\x6b\x81\x2b\xbe\xc9\xc1\x84\x72\x09\x96\x4d\x0c\x4f\x2e\xc3\x08\xf1\x20\xb1\x07\xd6\
\x20\x2e\x7f\x79\xca\x83\x99\x17\xda\xdb\xeb\x20\x5b\x76\x16\x83\xb4\x9d\x16\x9d\xe2\x30\x25\x45\x2b\xf5\x79\x6a\xe2\x08\
\xf0\x20\x74\xc4\x8c\x02\x9d\x2f\x8f\x5f\xd7\x40\x9e\x8f\xcf\x68\x4e\x42\xbe\xb7\x2e\xbd\x99\xfe\x6c\xef\xff\x09\xe4\x47\
\x29\x49\x06\xa7\x08\xf0\x20\x62\x9e\xe2\x17\x44\x93\x5b\x51\x8c\x36\x14\x8a\xd3\x0f\xc7\xfc\x08\x87\x89\xc2\xb0\x00\xb4\
\x69\xcb\xb5\x0a\xe6\x1a\x34\xf3\x01\x08\xf1\xae\x01\x01\x00\x00\x00\x01\xa2\xc7\x0a\xd9\x76\x8b\x47\x6e\xb8\x2e\x07\x04\
\x75\x60\x3c\xdc\xb3\x01\x41\x4f\x62\xd5\x58\x10\x06\x13\x72\x41\x2d\x91\xe1\xbf\x00\x00\x00\x00\x48\x47\x30\x44\x02\x20\
\x52\x52\xd2\x89\x09\x05\x5e\xff\x8f\xb3\xab\x68\xf9\xcc\x11\x15\x03\x2b\x75\xe6\xcc\xfb\xf3\x84\x4b\xd9\x16\x14\xdd\x73\
\x7c\xd6\x02\x20\x21\xad\xd2\xd0\xab\x18\x8f\x4d\xb5\x55\x06\x6b\x0c\x38\x22\xd4\xba\xb0\x13\x43\x91\x98\x57\xdb\xaa\x11\
\x11\x5d\xc1\x4a\xd2\x21\x01\xfd\xff\xff\xff\x02\xb4\x4d\x44\x00\x00\x00\x00\x00\x23\x21\x03\x00\x9a\x9a\x91\x2d\x43\x76\
\x26\x8e\xc1\x37\x7c\x12\xd3\xd9\x9b\xd5\x1d\xa4\xf1\xed\xd8\x2c\x22\x74\xfd\x45\xde\xe1\xe3\xac\xd1\xac\x00\x00\x00\x00\
\x00\x00\x00\x00\x22\x6a\x20\xf0\x04\x74\xdb\x06\x00\x08\x08\xf1\x20\x5a\xbb\xb3\xdc\xd1\x24\x9e\xeb\x6d\x9b\xa9\x97\x2a\
\x94\x6e\xef\x2c\xdc\x3f\x32\x50\x38\xc1\x9d\x25\x3f\x5c\xa6\xd6\x93\x83\x7b\x08\x08\xf1\x20\xe9\x89\x14\x1b\xe1\x09\xac\
\xba\x19\x78\x20\xe1\x8a\xd9\xc2\x50\x64\x5c\xc0\x9d\xa5\x32\x89\x5e\xd9\x8d\x19\x1f\xf6\xf4\x24\xd6\x08\x08\xf0\x20\x48\
\xdc\xfc\x2f\xe8\x9e\x46\x4e\xd5\x28\x31\x90\x16\x56\xa1\x3b\x9f\x8d\x78\x37\xd6\xba\xe3\xfc\xa1\x8f\x14\x4a\xe0\x03\x73\
\x50\x08\x08\xf1\x20\xb2\x42\x65\xa8\x06\x99\xfd\x93\x01\xd5\x94\xfd\x90\x25\x9b\xd0\xed\x3b\x86\x8a\xf1\xcd\x36\x42\x08\
\x84\x7e\x64\x80\xb8\xab\x57\x08\x08\xf1\x20\xd0\xa7\x95\x39\xe4\x40\xf9\x9e\xe6\x0d\xba\xdd\x27\xa0\x71\x62\x25\x52\x37\
\x14\x0e\x91\x1b\xd0\x1d\xfc\x5c\xde\xc6\xdc\xaf\xec\x08\x08\xf1\x20\xd5\x6d\xf3\x0e\x00\xef\x52\xc8\xd4\xc2\x7e\x95\xe7\
\x7e\x28\xe4\x2e\x8d\xb9\xdb\xf4\x93\x3b\xd3\xc1\xfa\x80\x3c\x79\x2c\x68\xfa\x08\x08\xf1\x20\x91\xe3\x57\x66\xb6\xcf\x6d\
\x60\xd4\xeb\x6f\xa7\x28\xc6\x87\x6e\xca\xbf\x99\x92\x81\xc8\x2e\xd2\x00\xb0\x5a\xb1\x18\x78\xab\x49\x08\x08\xf0\x20\xad\
\x0c\xbb\x07\xe6\xa6\xa3\x59\xf8\x0f\x69\xa8\x7d\xcb\xc9\xbc\x78\x04\x79\xea\x73\xd2\xbe\xb6\xf7\x3c\xd3\xb9\x25\xa2\x89\
\x41\x08\x08\xf1\x20\x4b\x38\x70\x93\xad\xcd\xe0\xb6\x91\x58\xcf\x5d\x08\xdf\xf0\xf6\x2a\xa9\x4c\x77\x41\x52\xad\xa3\x9f\
\xed\x89\x57\x63\xf6\xad\xb3\x08\x08\xf1\x20\xe1\xc1\xae\xc4\x3e\x4c\xba\x0c\xc7\x6a\xed\xf0\x74\x33\xc2\x45\xaf\x3f\x8a\
\xe2\xc0\x56\x45\xa1\x9c\x09\x09\x36\x4c\x3f\x30\x6e\x08\x08\x00\x05\x88\x96\x0d\x73\xd7\x19\x01\x03\xf5\xb6\x1b";

    // Real Bitcoin mainnet 80-byte block headers for blocks 449397 and 449399.
    const BITCOIN_BLOCK_449397_HEADER_HEX: &str = "0000002003c0fc517c1aef657a9671783d736fa2d9f35477b3a9d40200000000000000007c17a8a0d6bc1da3604ecd442fc38869983290dcbc4876bdf0fcf133791ff218fbf2835879430318d3e4b283";
    const BITCOIN_BLOCK_449399_HEADER_HEX: &str = "00000020b0cbdf765350c1abb868c2f96ca57d0d5580ae65e450590200000000000000001a1da26714e8ef3b140c5f461ee52ea6fb5d8ca8e02d73370b5b416265eb1f5eacf38358794303189659f478";

    #[test]
    fn real_ots_bitcoin_vector_verifies_against_both_mainnet_block_headers() {
        let start_digest: [u8; 32] = OTS_REAL_BITCOIN_VECTOR[33..65].try_into().unwrap();
        let verified = verify_ots_proof(OTS_REAL_BITCOIN_VECTOR, &start_digest).unwrap();
        assert_eq!(verified.commitment_mode, OtsCommitmentMode::DirectRoot);
        assert_eq!(verified.status, OtsStatus::BitcoinAttested);
        assert_eq!(verified.bitcoin_attestations.len(), 2);
        assert_eq!(verified.pending_uris.len(), 2);

        let header_449397: [u8; 80] = hex::decode(BITCOIN_BLOCK_449397_HEADER_HEX)
            .unwrap()
            .try_into()
            .unwrap();
        let match_397 = verify_bitcoin_header(&verified, 449_397, &header_449397).unwrap();
        assert_eq!(
            match_397.block_hash,
            "00000000000000000022410b1522faa06b947dedb0bc9435d46b86d9326893cf"
        );
        assert_eq!(match_397.block_time_unix, 1_485_042_427);

        let header_449399: [u8; 80] = hex::decode(BITCOIN_BLOCK_449399_HEADER_HEX)
            .unwrap()
            .try_into()
            .unwrap();
        let match_399 = verify_bitcoin_header(&verified, 449_399, &header_449399).unwrap();
        assert_eq!(
            match_399.block_hash,
            "000000000000000002ffd151bb8169aca11f40efde81e757404aaf69561ab12a"
        );

        // Wrong block height for block 449397's header is rejected.
        assert_eq!(
            verify_bitcoin_header(&verified, 449_398, &header_449397),
            Err(OtsError::BitcoinHeaderMismatch { height: 449_398 })
        );

        // Tampered header nonce fails PoW check.
        let mut bad_header = header_449397;
        bad_header[79] ^= 0xff;
        assert_eq!(
            verify_bitcoin_header(&verified, 449_397, &bad_header),
            Err(OtsError::InvalidBitcoinProofOfWork)
        );
    }

    #[test]
    fn real_ots_pending_vector_reports_pending_and_refuses_header_match() {
        let start_digest: [u8; 32] = OTS_REAL_PENDING_VECTOR[33..65].try_into().unwrap();
        let verified = verify_ots_proof(OTS_REAL_PENDING_VECTOR, &start_digest).unwrap();
        assert_eq!(verified.status, OtsStatus::Pending);
        assert!(verified.bitcoin_attestations.is_empty());
        assert_eq!(
            verified.pending_uris,
            vec![
                "https://bob.btc.calendar.opentimestamps.org",
                "https://alice.btc.calendar.opentimestamps.org",
            ]
        );
        let header: [u8; 80] = hex::decode(BITCOIN_BLOCK_449397_HEADER_HEX)
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(
            verify_bitcoin_header(&verified, 449_397, &header),
            Err(OtsError::NoBitcoinAttestation)
        );
    }

    #[test]
    fn ots_verifier_supports_sha256_of_root_and_rejects_tampering() {
        let batch_root = merkle_root(&[leaf(1), leaf(2), leaf(3)]);
        let digest = crate::hash::sha256(&batch_root);
        let (ots_bytes, btc_root) = build_bitcoin_attested_proof(
            &digest,
            b"alexandria-batch-nonce",
            &[0xaa; 32],
            880_000,
            Some("https://alice.btc.calendar.opentimestamps.org"),
        );
        let verified = verify_ots_proof(&ots_bytes, &batch_root).unwrap();
        assert_eq!(verified.commitment_mode, OtsCommitmentMode::Sha256OfRoot);
        assert_eq!(verified.status, OtsStatus::BitcoinAttested);
        assert_eq!(verified.bitcoin_attestations.len(), 1);
        assert_eq!(verified.pending_uris.len(), 1);

        let header = mine_regtest_header(&btc_root, 1_765_000_000);
        let matched = verify_bitcoin_header(&verified, 880_000, &header).unwrap();
        assert_eq!(matched.block_height, 880_000);
        assert_eq!(matched.block_time_unix, 1_765_000_000);

        // Wrong batch root is rejected.
        assert_eq!(
            verify_ots_proof(&ots_bytes, &[0x99; 32]),
            Err(OtsError::DigestMismatch)
        );

        // Tampered OTS proof changes the derived Bitcoin Merkle root so header fails.
        let mut tampered_sibling = ots_bytes.clone();
        let pos = tampered_sibling
            .windows(4)
            .position(|w| w == [0xaa, 0xaa, 0xaa, 0xaa])
            .unwrap();
        tampered_sibling[pos] ^= 0x01;
        let tampered_v = verify_ots_proof(&tampered_sibling, &batch_root).unwrap();
        assert_eq!(
            verify_bitcoin_header(&tampered_v, 880_000, &header),
            Err(OtsError::BitcoinHeaderMismatch { height: 880_000 })
        );

        // Trailing bytes rejected.
        let mut trailing = ots_bytes.clone();
        trailing.push(0x00);
        assert_eq!(
            verify_ots_proof(&trailing, &batch_root),
            Err(OtsError::TrailingBytes)
        );

        // Bad magic rejected.
        let mut bad_magic = ots_bytes.clone();
        bad_magic[0] = 0xff;
        assert_eq!(
            verify_ots_proof(&bad_magic, &batch_root),
            Err(OtsError::BadMagic)
        );

        // Pending-only OTS receipt serializes cleanly with kind="opentimestamps".
        let pending_bytes = build_pending_proof(
            &batch_root,
            b"nonce",
            "https://alice.btc.calendar.opentimestamps.org",
            "https://bob.btc.calendar.opentimestamps.org",
        );
        let pending_issuer = crate::vc::sign::HybridSigningKey::from_ed25519_derived(
            ed25519_dalek::SigningKey::from_bytes(&[11; 32]),
        );
        let pending_receipt = AnchorReceipt {
            v: RECEIPT_VERSION,
            leaf_index: 0,
            leaf_count: 3,
            path: merkle_path(&[leaf(1), leaf(2), leaf(3)], 0)
                .iter()
                .map(hex::encode)
                .collect(),
            root: hex::encode(batch_root),
            issuer_did: pending_issuer.short_did().as_str().to_string(),
            anchor: AnchorRecord::Opentimestamps(OpenTimestampsAnchorRecord {
                network: "bitcoin-mainnet".into(),
                ots_proof: hex::encode(&pending_bytes),
                bitcoin_block_height: None,
                anchored_at: None,
            }),
        };
        let val = serde_json::to_value(&pending_receipt).unwrap();
        assert_eq!(val["kind"], "opentimestamps");
        assert_eq!(val["network"], "bitcoin-mainnet");
        let back: AnchorReceipt = serde_json::from_value(val).unwrap();
        assert_eq!(back, pending_receipt);
        assert!(receipt_is_structurally_valid(
            &hex::encode(leaf(1)),
            &pending_receipt
        ));
    }
}
