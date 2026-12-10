//! Offline verification of signed Cardano anchor transactions (CBOR).
//!
//! Decodes Shelley through Conway Cardano transactions using pure-Rust
//! `minicbor` with zero I/O or chain dependencies:
//!
//! 1. Slices the exact on-wire CBOR bytes of `transaction_body` (element 0)
//!    and computes `Blake2b-256(body_bytes)` == `tx_hash`.
//! 2. Checks `is_valid == true` (Alonzo/Babbage/Conway 4-element form).
//! 3. Verifies every Ed25519 `vkeywitness` in `transaction_witness_set[0]`
//!    against `tx_hash` and derives its Blake2b-224 key hash.
//! 4. Checks `transaction_body[7]` (`auxiliary_data_hash`) ==
//!    `Blake2b-256(auxiliary_data_bytes)` so metadata cannot be swapped
//!    without changing `tx_hash`.
//! 5. Parses label-1697 version-2 anchor metadata (`root`, `leaf_count`,
//!    `issuer_did`, optional `anchored_from`), requires `issuer_did` to be a
//!    valid `did:peer:4` identifier (rejecting legacy `did:key`), cross-checks
//!    `network` against `transaction_body[15]` (`network_id`) when present, and
//!    checks that the issuer's `#key-ed25519` key hash appears in both
//!    `required_signers` (`transaction_body[14]`) and `verified_signers`.

use ed25519_dalek::{Signature, VerifyingKey};
use minicbor::data::Type;
use minicbor::Decoder;
use serde::{Deserialize, Serialize};

use crate::hash::{blake2b_224, blake2b_256};

/// Metadata label reserved for Alexandria credential integrity anchors.
pub const CARDANO_ANCHOR_LABEL: u64 = 1697;

/// Label-1697 metadata schema version.
pub const CARDANO_ANCHOR_METADATA_VERSION: i64 = 2;

/// Upper bound on CBOR transaction size accepted by the offline decoder
/// (Cardano mainnet/preprod max tx size is 16 KiB; 128 KiB gives ample margin).
pub const MAX_CARDANO_TX_BYTES: usize = 128 * 1024;

const CBOR_TAG_SET: u64 = 258;
const CBOR_TAG_ALONZO_AUX_DATA: u64 = 259;

/// Label-1697 anchor metadata decoded from a Cardano transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardanoAnchorMetadata {
    pub v: i64,
    pub root: String,
    pub leaf_count: u64,
    pub issuer_did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchored_from: Option<String>,
}

/// Structural summary of any decoded Cardano transaction CBOR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardanoTxSummary {
    pub tx_hash: [u8; 32],
    pub is_valid: bool,
    pub network_id: Option<u64>,
    pub auxiliary_data_hash: Option<[u8; 32]>,
    pub computed_auxiliary_data_hash: Option<[u8; 32]>,
    pub required_signers: Vec<[u8; 28]>,
    pub verified_signers: Vec<[u8; 28]>,
    pub anchor_metadata: Option<CardanoAnchorMetadata>,
}

/// Verified label-1697 anchor data extracted offline from signed Cardano tx CBOR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedCardanoAnchorTx {
    pub tx_hash: String,
    pub network_id: Option<u64>,
    pub root: String,
    pub leaf_count: u64,
    pub issuer_did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchored_from: Option<String>,
    pub required_signers: Vec<String>,
    pub verified_signers: Vec<String>,
}

/// Why a Cardano transaction CBOR failed offline parsing or verification.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CardanoTxError {
    #[error("cardano transaction exceeds maximum allowed size ({0} bytes)")]
    TooLarge(usize),
    #[error("malformed CBOR in cardano transaction: {0}")]
    MalformedCbor(String),
    #[error("trailing bytes after cardano transaction CBOR")]
    TrailingBytes,
    #[error("invalid Ed25519 witness signature in cardano transaction")]
    InvalidWitnessSignature,
    #[error("cardano transaction has is_valid = false")]
    ScriptValidationFailed,
    #[error("cardano network {network:?} conflicts with transaction network_id {tx_network_id:?}")]
    NetworkMismatch {
        network: String,
        tx_network_id: Option<u64>,
    },
    #[error("cardano tx_hash mismatch: expected {expected}, computed {computed}")]
    TxHashMismatch { expected: String, computed: String },
    #[error("cardano transaction auxiliary_data_hash does not match auxiliary_data bytes")]
    AuxiliaryDataHashMismatch,
    #[error("cardano transaction carries no label-1697 anchor metadata")]
    MissingAnchorMetadata,
    #[error("unsupported label-1697 anchor metadata version {0}")]
    UnsupportedMetadataVersion(i64),
    #[error("invalid label-1697 anchor metadata: {0}")]
    InvalidMetadata(&'static str),
    #[error("issuer DID cannot be mapped to a Cardano Ed25519 key hash")]
    UnsupportedIssuerDid,
    #[error("issuer key hash is not in transaction required_signers")]
    IssuerNotRequiredSigner,
    #[error("issuer Ed25519 witness signature is missing from transaction_witness_set")]
    IssuerWitnessMissing,
}

/// Check whether `network` is a recognised Cardano network name and agrees
/// with an explicit `network_id` field (`0` = testnet/preprod/preview,
/// `1` = mainnet) when the transaction body includes key `15`.
pub fn cardano_network_matches(network: &str, tx_network_id: Option<u64>) -> bool {
    let expected = match network {
        "mainnet" | "cardano-mainnet" => 1,
        "preprod" | "cardano-preprod" | "preview" | "cardano-preview" | "testnet" => 0,
        _ => return false,
    };
    tx_network_id.is_none_or(|id| id == expected)
}

/// Decode a Cardano transaction CBOR (Shelley through Conway) and verify all
/// Ed25519 VKey witnesses against `Blake2b-256(transaction_body)`.
pub fn parse_cardano_tx_summary(cbor: &[u8]) -> Result<CardanoTxSummary, CardanoTxError> {
    if cbor.len() > MAX_CARDANO_TX_BYTES {
        return Err(CardanoTxError::TooLarge(cbor.len()));
    }
    let mut d = Decoder::new(cbor);
    let array_len = d
        .array()
        .map_err(|e| CardanoTxError::MalformedCbor(e.to_string()))?;
    let expected_elements = match array_len {
        Some(3) => 3usize,
        Some(4) => 4usize,
        other => {
            return Err(CardanoTxError::MalformedCbor(format!(
                "expected 3- or 4-element tx array, got {other:?}"
            )));
        }
    };

    // Element 0: transaction_body — capture exact on-wire bytes for Blake2b-256.
    let body_start = d.position();
    let body = parse_tx_body(&mut d)?;
    let body_end = d.position();
    let tx_hash = blake2b_256(&cbor[body_start..body_end]);

    // Element 1: transaction_witness_set — verify every Ed25519 VKeyWitness.
    let verified_signers = parse_and_verify_witness_set(&mut d, &tx_hash)?;

    // Element 2 (4-element Alonzo/Babbage/Conway form): is_valid bool.
    let is_valid = if expected_elements == 4 {
        d.bool()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("is_valid: {e}")))?
    } else {
        true
    };

    // Element 3 (or 2): auxiliary_data (null or Shelley/ShelleyMA/Alonzo).
    let (computed_auxiliary_data_hash, anchor_metadata) = match d
        .datatype()
        .map_err(|e| CardanoTxError::MalformedCbor(format!("auxiliary_data type: {e}")))?
    {
        Type::Null => {
            d.null()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("auxiliary_data null: {e}")))?;
            (None, None)
        }
        _ => {
            let aux_start = d.position();
            let meta = parse_auxiliary_data(&mut d)?;
            let aux_end = d.position();
            let hash = blake2b_256(&cbor[aux_start..aux_end]);
            (Some(hash), meta)
        }
    };

    if d.position() != cbor.len() {
        return Err(CardanoTxError::TrailingBytes);
    }

    Ok(CardanoTxSummary {
        tx_hash,
        is_valid,
        network_id: body.network_id,
        auxiliary_data_hash: body.auxiliary_data_hash,
        computed_auxiliary_data_hash,
        required_signers: body.required_signers,
        verified_signers,
        anchor_metadata,
    })
}

/// Verify a signed Cardano anchor transaction CBOR offline against an expected
/// `tx_hash` and `network`, checking metadata hash binding, label-1697 schema,
/// `did:peer:4` issuer validity, required signers, and Ed25519 witness
/// signatures.
///
/// When `expected_issuer_ed25519` is supplied (resolved from the issuer's
/// `did:peer:4` document `#key-ed25519` key), its Blake2b-224 key hash must
/// appear in both `required_signers` and `verified_signers`. When `None` and
/// `issuer_did` is short-form `did:peer:4`, the transaction must still carry at
/// least one `required_signer` and every `required_signer` must have a verified
/// Ed25519 witness; callers pairing the transaction with a credential must then
/// bind the issuer's resolved `#key-ed25519` key hash against `required_signers`
/// and `verified_signers`.
pub fn verify_cardano_tx_bytes(
    cbor: &[u8],
    expected_tx_hash: &str,
    expected_network: &str,
    expected_issuer_ed25519: Option<&VerifyingKey>,
) -> Result<ParsedCardanoAnchorTx, CardanoTxError> {
    let summary = parse_cardano_tx_summary(cbor)?;
    if !summary.is_valid {
        return Err(CardanoTxError::ScriptValidationFailed);
    }
    if !cardano_network_matches(expected_network, summary.network_id) {
        return Err(CardanoTxError::NetworkMismatch {
            network: expected_network.to_string(),
            tx_network_id: summary.network_id,
        });
    }
    let computed_hash = hex::encode(summary.tx_hash);
    if !computed_hash.eq_ignore_ascii_case(expected_tx_hash) {
        return Err(CardanoTxError::TxHashMismatch {
            expected: expected_tx_hash.to_ascii_lowercase(),
            computed: computed_hash,
        });
    }
    match (
        summary.auxiliary_data_hash,
        summary.computed_auxiliary_data_hash,
    ) {
        (Some(declared), Some(computed)) if declared == computed => {}
        _ => return Err(CardanoTxError::AuxiliaryDataHashMismatch),
    }
    let meta = summary
        .anchor_metadata
        .ok_or(CardanoTxError::MissingAnchorMetadata)?;
    if meta.v != CARDANO_ANCHOR_METADATA_VERSION {
        return Err(CardanoTxError::UnsupportedMetadataVersion(meta.v));
    }
    if meta.leaf_count == 0 {
        return Err(CardanoTxError::InvalidMetadata("leaf_count must be > 0"));
    }
    if !is_hex32(&meta.root) {
        return Err(CardanoTxError::InvalidMetadata("root must be 32-byte hex"));
    }

    // Legacy `did:key` and non-`did:peer:4` issuers are rejected outright.
    crate::did::parse_did(&meta.issuer_did).map_err(|_| CardanoTxError::UnsupportedIssuerDid)?;

    let resolved_issuer_hash: Option<[u8; 28]> = if crate::did::is_long_peer_did_4(&meta.issuer_did)
    {
        let keys = crate::did::IdentityPublicKeys::from_long_did(&crate::did::Did(
            meta.issuer_did.clone(),
        ))
        .map_err(|_| CardanoTxError::UnsupportedIssuerDid)?;
        if let Some(expected_vk) = expected_issuer_ed25519 {
            if keys.ed25519 != *expected_vk {
                return Err(CardanoTxError::UnsupportedIssuerDid);
            }
        }
        Some(blake2b_224(keys.ed25519.as_bytes()))
    } else {
        expected_issuer_ed25519.map(|vk| blake2b_224(vk.as_bytes()))
    };

    match resolved_issuer_hash {
        Some(issuer_hash) => {
            if !summary.required_signers.contains(&issuer_hash) {
                return Err(CardanoTxError::IssuerNotRequiredSigner);
            }
            if !summary.verified_signers.contains(&issuer_hash) {
                return Err(CardanoTxError::IssuerWitnessMissing);
            }
        }
        None => {
            if summary.required_signers.is_empty() {
                return Err(CardanoTxError::IssuerNotRequiredSigner);
            }
            if !summary
                .required_signers
                .iter()
                .all(|signer| summary.verified_signers.contains(signer))
            {
                return Err(CardanoTxError::IssuerWitnessMissing);
            }
        }
    }

    Ok(ParsedCardanoAnchorTx {
        tx_hash: computed_hash,
        network_id: summary.network_id,
        root: meta.root.to_ascii_lowercase(),
        leaf_count: meta.leaf_count,
        issuer_did: meta.issuer_did,
        anchored_from: meta.anchored_from,
        required_signers: summary.required_signers.iter().map(hex::encode).collect(),
        verified_signers: summary.verified_signers.iter().map(hex::encode).collect(),
    })
}

struct ParsedTxBody {
    auxiliary_data_hash: Option<[u8; 32]>,
    required_signers: Vec<[u8; 28]>,
    network_id: Option<u64>,
}

fn parse_tx_body(d: &mut Decoder<'_>) -> Result<ParsedTxBody, CardanoTxError> {
    let mut auxiliary_data_hash = None;
    let mut required_signers = None;
    let mut network_id = None;

    for_each_map_entry(d, "transaction_body", |d| {
        let key = d
            .u64()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("tx body key: {e}")))?;
        match key {
            7 => {
                if auxiliary_data_hash.is_some() {
                    return Err(CardanoTxError::MalformedCbor(
                        "duplicate auxiliary_data_hash".into(),
                    ));
                }
                let bytes = d.bytes().map_err(|e| {
                    CardanoTxError::MalformedCbor(format!("auxiliary_data_hash: {e}"))
                })?;
                let hash: [u8; 32] = bytes.try_into().map_err(|_| {
                    CardanoTxError::MalformedCbor("auxiliary_data_hash must be 32 bytes".into())
                })?;
                auxiliary_data_hash = Some(hash);
            }
            14 => {
                if required_signers.is_some() {
                    return Err(CardanoTxError::MalformedCbor(
                        "duplicate required_signers".into(),
                    ));
                }
                let mut signers = Vec::new();
                for_each_set_or_array_item(d, "required_signers", |d| {
                    let bytes = d.bytes().map_err(|e| {
                        CardanoTxError::MalformedCbor(format!("required_signer: {e}"))
                    })?;
                    let hash: [u8; 28] = bytes.try_into().map_err(|_| {
                        CardanoTxError::MalformedCbor("required_signer must be 28 bytes".into())
                    })?;
                    signers.push(hash);
                    Ok(())
                })?;
                required_signers = Some(signers);
            }
            15 => {
                if network_id.is_some() {
                    return Err(CardanoTxError::MalformedCbor("duplicate network_id".into()));
                }
                let id = d
                    .u64()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("network_id: {e}")))?;
                network_id = Some(id);
            }
            _ => {
                d.skip()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("tx body skip: {e}")))?;
            }
        }
        Ok(())
    })?;

    Ok(ParsedTxBody {
        auxiliary_data_hash,
        required_signers: required_signers.unwrap_or_default(),
        network_id,
    })
}

fn parse_and_verify_witness_set(
    d: &mut Decoder<'_>,
    tx_hash: &[u8; 32],
) -> Result<Vec<[u8; 28]>, CardanoTxError> {
    let mut verified_signers = Vec::new();
    let mut saw_vkeywitnesses = false;

    for_each_map_entry(d, "transaction_witness_set", |d| {
        let key = d
            .u64()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("witness set key: {e}")))?;
        if key == 0 {
            if saw_vkeywitnesses {
                return Err(CardanoTxError::MalformedCbor(
                    "duplicate vkeywitnesses".into(),
                ));
            }
            saw_vkeywitnesses = true;
            for_each_set_or_array_item(d, "vkeywitnesses", |d| {
                let len = d
                    .array()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("vkeywitness: {e}")))?;
                if len != Some(2) {
                    return Err(CardanoTxError::MalformedCbor(
                        "vkeywitness must be a 2-element array".into(),
                    ));
                }
                let vkey_bytes = d
                    .bytes()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("vkey: {e}")))?;
                let sig_bytes = d
                    .bytes()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("signature: {e}")))?;
                let vkey_arr: [u8; 32] = vkey_bytes
                    .try_into()
                    .map_err(|_| CardanoTxError::InvalidWitnessSignature)?;
                let sig_arr: [u8; 64] = sig_bytes
                    .try_into()
                    .map_err(|_| CardanoTxError::InvalidWitnessSignature)?;
                let vk = VerifyingKey::from_bytes(&vkey_arr)
                    .map_err(|_| CardanoTxError::InvalidWitnessSignature)?;
                let sig = Signature::from_bytes(&sig_arr);
                vk.verify_strict(tx_hash, &sig)
                    .map_err(|_| CardanoTxError::InvalidWitnessSignature)?;
                verified_signers.push(blake2b_224(&vkey_arr));
                Ok(())
            })?;
        } else {
            d.skip()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("witness skip: {e}")))?;
        }
        Ok(())
    })?;

    Ok(verified_signers)
}

fn parse_auxiliary_data(
    d: &mut Decoder<'_>,
) -> Result<Option<CardanoAnchorMetadata>, CardanoTxError> {
    let dtype = d
        .datatype()
        .map_err(|e| CardanoTxError::MalformedCbor(format!("auxiliary_data: {e}")))?;
    match dtype {
        // Shelley: directly the metadata map `{ label => metadatum }`.
        Type::Map | Type::MapIndef => parse_metadata_map(d),
        // ShelleyMA: `[metadata_map, auxiliary_scripts]`.
        Type::Array | Type::ArrayIndef => {
            let mut result = None;
            let mut idx = 0usize;
            for_each_array_item(d, "shelley_ma_aux_data", |d| {
                if idx == 0 {
                    result = parse_metadata_map(d)?;
                } else {
                    d.skip()
                        .map_err(|e| CardanoTxError::MalformedCbor(format!("aux skip: {e}")))?;
                }
                idx += 1;
                Ok(())
            })?;
            Ok(result)
        }
        // Alonzo/Babbage/Conway: `#6.259({ ? 0 : metadata, ... })`.
        Type::Tag => {
            let tag = d
                .tag()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("aux tag: {e}")))?;
            if tag.as_u64() != CBOR_TAG_ALONZO_AUX_DATA {
                return Err(CardanoTxError::MalformedCbor(format!(
                    "unexpected auxiliary_data tag {}",
                    tag.as_u64()
                )));
            }
            let mut result = None;
            for_each_map_entry(d, "alonzo_aux_data", |d| {
                let key = d
                    .u64()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("alonzo aux key: {e}")))?;
                if key == 0 {
                    result = parse_metadata_map(d)?;
                } else {
                    d.skip().map_err(|e| {
                        CardanoTxError::MalformedCbor(format!("alonzo aux skip: {e}"))
                    })?;
                }
                Ok(())
            })?;
            Ok(result)
        }
        other => Err(CardanoTxError::MalformedCbor(format!(
            "unexpected auxiliary_data CBOR type {other:?}"
        ))),
    }
}

fn parse_metadata_map(
    d: &mut Decoder<'_>,
) -> Result<Option<CardanoAnchorMetadata>, CardanoTxError> {
    let mut found = None;
    for_each_map_entry(d, "metadata_map", |d| {
        let label = d
            .u64()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("metadata label: {e}")))?;
        if label == CARDANO_ANCHOR_LABEL {
            found = Some(parse_anchor_metadata_entry(d)?);
        } else {
            d.skip()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("metadata skip: {e}")))?;
        }
        Ok(())
    })?;
    Ok(found)
}

fn parse_anchor_metadata_entry(
    d: &mut Decoder<'_>,
) -> Result<CardanoAnchorMetadata, CardanoTxError> {
    let mut v: Option<i64> = None;
    let mut root: Option<String> = None;
    let mut leaf_count: Option<u64> = None;
    let mut issuer_did: Option<String> = None;
    let mut anchored_from: Option<String> = None;

    for_each_map_entry(d, "anchor_metadata_1697", |d| {
        let dtype = d
            .datatype()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 key type: {e}")))?;
        if dtype != Type::String {
            d.skip()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 key skip: {e}")))?;
            d.skip()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 val skip: {e}")))?;
            return Ok(());
        }
        let key = d
            .str()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 key: {e}")))?;
        match key {
            "v" => {
                let int = d
                    .int()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 v: {e}")))?;
                v = Some(
                    i64::try_from(int)
                        .map_err(|_| CardanoTxError::InvalidMetadata("v out of i64 range"))?,
                );
            }
            "root" => {
                root = Some(
                    d.str()
                        .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 root: {e}")))?
                        .to_string(),
                );
            }
            "leaf_count" => {
                let int = d
                    .int()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 leaf_count: {e}")))?;
                let raw = i64::try_from(int)
                    .map_err(|_| CardanoTxError::InvalidMetadata("leaf_count out of range"))?;
                leaf_count = Some(
                    u64::try_from(raw)
                        .map_err(|_| CardanoTxError::InvalidMetadata("leaf_count negative"))?,
                );
            }
            "issuer_did" => {
                issuer_did = Some(
                    d.str()
                        .map_err(|e| {
                            CardanoTxError::MalformedCbor(format!("1697 issuer_did: {e}"))
                        })?
                        .to_string(),
                );
            }
            "anchored_from" => {
                anchored_from = Some(
                    d.str()
                        .map_err(|e| {
                            CardanoTxError::MalformedCbor(format!("1697 anchored_from: {e}"))
                        })?
                        .to_string(),
                );
            }
            _ => {
                d.skip()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("1697 extra skip: {e}")))?;
            }
        }
        Ok(())
    })?;

    Ok(CardanoAnchorMetadata {
        v: v.ok_or(CardanoTxError::InvalidMetadata("missing v"))?,
        root: root.ok_or(CardanoTxError::InvalidMetadata("missing root"))?,
        leaf_count: leaf_count.ok_or(CardanoTxError::InvalidMetadata("missing leaf_count"))?,
        issuer_did: issuer_did.ok_or(CardanoTxError::InvalidMetadata("missing issuer_did"))?,
        anchored_from,
    })
}

fn for_each_map_entry<F>(d: &mut Decoder<'_>, context: &str, mut f: F) -> Result<(), CardanoTxError>
where
    F: FnMut(&mut Decoder<'_>) -> Result<(), CardanoTxError>,
{
    match d
        .map()
        .map_err(|e| CardanoTxError::MalformedCbor(format!("{context}: {e}")))?
    {
        Some(len) => {
            for _ in 0..len {
                f(d)?;
            }
        }
        None => loop {
            if d.datatype()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} break: {e}")))?
                == Type::Break
            {
                d.skip()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} break: {e}")))?;
                break;
            }
            f(d)?;
        },
    }
    Ok(())
}

fn for_each_array_item<F>(
    d: &mut Decoder<'_>,
    context: &str,
    mut f: F,
) -> Result<(), CardanoTxError>
where
    F: FnMut(&mut Decoder<'_>) -> Result<(), CardanoTxError>,
{
    match d
        .array()
        .map_err(|e| CardanoTxError::MalformedCbor(format!("{context}: {e}")))?
    {
        Some(len) => {
            for _ in 0..len {
                f(d)?;
            }
        }
        None => loop {
            if d.datatype()
                .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} break: {e}")))?
                == Type::Break
            {
                d.skip()
                    .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} break: {e}")))?;
                break;
            }
            f(d)?;
        },
    }
    Ok(())
}

fn for_each_set_or_array_item<F>(
    d: &mut Decoder<'_>,
    context: &str,
    f: F,
) -> Result<(), CardanoTxError>
where
    F: FnMut(&mut Decoder<'_>) -> Result<(), CardanoTxError>,
{
    if d.datatype()
        .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} type: {e}")))?
        == Type::Tag
    {
        let tag = d
            .tag()
            .map_err(|e| CardanoTxError::MalformedCbor(format!("{context} tag: {e}")))?;
        if tag.as_u64() != CBOR_TAG_SET {
            return Err(CardanoTxError::MalformedCbor(format!(
                "{context}: unexpected tag {}",
                tag.as_u64()
            )));
        }
    }
    for_each_array_item(d, context, f)
}

fn is_hex32(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Minimal CBOR encoder for constructing valid signed Cardano anchor
/// transactions in unit tests without depending on `pallas`.
#[cfg(test)]
pub(crate) mod test_cbor {
    use ed25519_dalek::{Signer, SigningKey};

    use super::{CARDANO_ANCHOR_LABEL, CARDANO_ANCHOR_METADATA_VERSION};
    use crate::hash::{blake2b_224, blake2b_256};

    fn write_major(out: &mut Vec<u8>, major: u8, val: u64) {
        let prefix = major << 5;
        if val < 24 {
            out.push(prefix | (val as u8));
        } else if val <= u8::MAX as u64 {
            out.push(prefix | 24);
            out.push(val as u8);
        } else if val <= u16::MAX as u64 {
            out.push(prefix | 25);
            out.extend_from_slice(&(val as u16).to_be_bytes());
        } else if val <= u32::MAX as u64 {
            out.push(prefix | 26);
            out.extend_from_slice(&(val as u32).to_be_bytes());
        } else {
            out.push(prefix | 27);
            out.extend_from_slice(&val.to_be_bytes());
        }
    }

    pub(crate) fn cbor_uint(out: &mut Vec<u8>, val: u64) {
        write_major(out, 0, val);
    }

    pub(crate) fn cbor_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
        write_major(out, 2, bytes.len() as u64);
        out.extend_from_slice(bytes);
    }

    pub(crate) fn cbor_text(out: &mut Vec<u8>, s: &str) {
        write_major(out, 3, s.len() as u64);
        out.extend_from_slice(s.as_bytes());
    }

    pub(crate) fn cbor_array(out: &mut Vec<u8>, len: u64) {
        write_major(out, 4, len);
    }

    pub(crate) fn cbor_map(out: &mut Vec<u8>, len: u64) {
        write_major(out, 5, len);
    }

    pub(crate) fn cbor_tag(out: &mut Vec<u8>, tag: u64) {
        write_major(out, 6, tag);
    }

    /// Build a Conway-shaped signed Cardano anchor transaction CBOR carrying
    /// label-1697 version-2 metadata, signed by `issuer_key`.
    pub(crate) fn build_signed_anchor_tx(
        issuer_key: &SigningKey,
        issuer_did: &str,
        root_hex: &str,
        leaf_count: u64,
        anchored_from: &str,
        network_id: u64,
    ) -> (Vec<u8>, String) {
        // Shelley-style auxiliary_data: `{ 1697: { "root": ..., "leaf_count": ..., "issuer_did": ..., "anchored_from": ..., "v": 2 } }`
        let mut aux = Vec::new();
        cbor_map(&mut aux, 1);
        cbor_uint(&mut aux, CARDANO_ANCHOR_LABEL);
        cbor_map(&mut aux, 5);
        cbor_text(&mut aux, "root");
        cbor_text(&mut aux, root_hex);
        cbor_text(&mut aux, "leaf_count");
        cbor_uint(&mut aux, leaf_count);
        cbor_text(&mut aux, "issuer_did");
        cbor_text(&mut aux, issuer_did);
        cbor_text(&mut aux, "anchored_from");
        cbor_text(&mut aux, anchored_from);
        cbor_text(&mut aux, "v");
        cbor_uint(&mut aux, CARDANO_ANCHOR_METADATA_VERSION as u64);
        let aux_hash = blake2b_256(&aux);

        let issuer_vkey = issuer_key.verifying_key().to_bytes();
        let issuer_hash = blake2b_224(&issuer_vkey);

        // transaction_body: keys 0 (inputs), 1 (outputs), 2 (fee), 7 (aux_hash), 14 (required_signers), 15 (network_id)
        let mut body = Vec::new();
        cbor_map(&mut body, 6);
        // 0: inputs = #6.258([[tx_id, 0]])
        cbor_uint(&mut body, 0);
        cbor_tag(&mut body, 258);
        cbor_array(&mut body, 1);
        cbor_array(&mut body, 2);
        cbor_bytes(&mut body, &[0x11; 32]);
        cbor_uint(&mut body, 0);
        // 1: outputs = []
        cbor_uint(&mut body, 1);
        cbor_array(&mut body, 0);
        // 2: fee = 200_000
        cbor_uint(&mut body, 2);
        cbor_uint(&mut body, 200_000);
        // 7: auxiliary_data_hash
        cbor_uint(&mut body, 7);
        cbor_bytes(&mut body, &aux_hash);
        // 14: required_signers = #6.258([issuer_hash])
        cbor_uint(&mut body, 14);
        cbor_tag(&mut body, 258);
        cbor_array(&mut body, 1);
        cbor_bytes(&mut body, &issuer_hash);
        // 15: network_id
        cbor_uint(&mut body, 15);
        cbor_uint(&mut body, network_id);

        let tx_hash = blake2b_256(&body);
        let sig = issuer_key.sign(&tx_hash);

        // transaction_witness_set: { 0: #6.258([[vkey, sig]]) }
        let mut witnesses = Vec::new();
        cbor_map(&mut witnesses, 1);
        cbor_uint(&mut witnesses, 0);
        cbor_tag(&mut witnesses, 258);
        cbor_array(&mut witnesses, 1);
        cbor_array(&mut witnesses, 2);
        cbor_bytes(&mut witnesses, &issuer_vkey);
        cbor_bytes(&mut witnesses, &sig.to_bytes());

        // Top-level Conway 4-element tx array: [body, witnesses, true, aux]
        let mut tx = Vec::new();
        cbor_array(&mut tx, 4);
        tx.extend_from_slice(&body);
        tx.extend_from_slice(&witnesses);
        tx.push(0xf5); // CBOR true
        tx.extend_from_slice(&aux);

        (tx, hex::encode(tx_hash))
    }
}
