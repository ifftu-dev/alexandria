//! Shared Cardano transaction-builder primitives.
//!
//! Post-migration 040 this module no longer holds the legacy
//! SkillProof-NFT or course-registration minters — those were the
//! only users of CIP-25 metadata in-app. What remains is the generic
//! substrate used by the VC integrity-anchor flow (`anchor_tx`), the
//! soulbound reputation minter, and the remaining Plutus builders:
//!
//! * `TxBuildError`
//! * `MIN_UTXO_LOVELACE`, `MIN_NFT_LOVELACE`, `TTL_OFFSET`
//! * `inject_metadata`, `estimate_fee`
//! * `parse_tx_hash`, `sign_raw_tx`, `compute_tx_hash`

use pallas_codec::utils::KeyValuePairs;
use pallas_crypto::hash::Hash;
use pallas_crypto::key::ed25519::SecretKeyExtended;
use pallas_primitives::conway::{AuxiliaryData, Tx};
use pallas_primitives::{Fragment, Metadatum, MetadatumLabel};
use pallas_traverse::ComputeHash;
use pallas_wallet::PrivateKey;
use thiserror::Error;

use super::types::{ProtocolParameters, UTxO};

#[derive(Error, Debug)]
pub enum TxBuildError {
    #[error("insufficient funds: need {needed} lovelace, have {available}")]
    InsufficientFunds { needed: u64, available: u64 },
    #[error("no UTxOs available at address")]
    NoUtxos,
    #[error("address parsing failed: {0}")]
    AddressParse(String),
    #[error("transaction builder error: {0}")]
    Builder(String),
    #[error("CBOR encoding error: {0}")]
    Cbor(String),
    #[error("transaction decoding failed: {0}")]
    TxDecode(String),
    /// A [`Ledger`](super::ledger::Ledger) read failed.
    #[error("ledger error: {0}")]
    Ledger(String),
    /// Local Plutus script evaluation failed.
    #[error("script evaluation failed: {0}")]
    ScriptEvaluation(String),
    /// Only UTxOs this node's in-flight transactions spend would do.
    #[error(transparent)]
    WalletBusy(#[from] super::reservations::WalletBusy),
}

/// Minimum ADA to send with an NFT output (2 ADA).
///
/// Used by `completion_tx_builder` for the completion token output.
pub const MIN_NFT_LOVELACE: u64 = 2_000_000;

/// Minimum ADA required in a UTxO for coin selection (5 ADA).
pub const MIN_UTXO_LOVELACE: u64 = 5_000_000;

/// TTL offset from current slot (1 hour = 3600 slots on preprod).
pub const TTL_OFFSET: u64 = 3600;

/// Estimated fee floor for initial transaction sizing (300k lovelace, ~0.3 ADA).
/// The calculated linear fee is used when it exceeds this floor.
pub(crate) const ESTIMATED_FEE: u64 = 300_000;

/// Validate and reconstruct a Pallas extended private key from wallet bytes.
///
/// The checked constructor verifies the BIP32-Ed25519 scalar bit invariants;
/// corrupted key material fails closed before any transaction is signed.
pub(crate) fn extended_private_key(
    bytes: &[u8; SecretKeyExtended::SIZE],
) -> Result<PrivateKey, TxBuildError> {
    SecretKeyExtended::from_bytes(*bytes)
        .map(PrivateKey::Extended)
        .map_err(|_| {
            TxBuildError::Builder("extended payment key failed structural validation".into())
        })
}

/// Inject a metadata map into a pre-built transaction's auxiliary data.
///
/// The pallas-txbuilder doesn't support auxiliary data yet, so we:
/// 1. Decode the built tx bytes as `conway::Tx`
/// 2. Set `auxiliary_data` to `AuxiliaryData::Shelley(metadata)`
/// 3. Recompute `auxiliary_data_hash` in the transaction body
/// 4. Re-encode and recalculate the tx hash
pub fn inject_metadata(
    tx_bytes: &[u8],
    metadata: KeyValuePairs<MetadatumLabel, Metadatum>,
) -> Result<(Vec<u8>, [u8; 32]), TxBuildError> {
    let mut tx =
        Tx::decode_fragment(tx_bytes).map_err(|e| TxBuildError::TxDecode(e.to_string()))?;

    let aux_data = AuxiliaryData::Shelley(metadata);
    let aux_data_hash = aux_data.compute_hash();
    tx.auxiliary_data = pallas_primitives::Nullable::Some(aux_data);
    tx.transaction_body.auxiliary_data_hash = Some(aux_data_hash.to_vec().into());

    let new_tx_bytes = tx
        .encode_fragment()
        .map_err(|e| TxBuildError::Cbor(e.to_string()))?;

    let new_tx_hash = *tx.transaction_body.compute_hash();

    Ok((new_tx_bytes, new_tx_hash))
}

/// Estimate the minimum fee for a small metadata-only transaction.
///
/// Uses the linear fee formula: `min_fee_a * estimated_size + min_fee_b`,
/// clamped up to an `ESTIMATED_FEE` floor.
pub fn estimate_fee(params: &ProtocolParameters, _num_witnesses: u32) -> u64 {
    let estimated_size: u64 = 600;
    let calculated = params.calculate_min_fee(estimated_size);
    calculated.max(ESTIMATED_FEE)
}

/// Parse a hex-encoded 32-byte transaction hash into a pallas Hash.
pub fn parse_tx_hash(hex_str: &str) -> Result<Hash<32>, TxBuildError> {
    let bytes = hex::decode(hex_str)
        .map_err(|e| TxBuildError::TxDecode(format!("invalid tx hash hex: {e}")))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| TxBuildError::TxDecode("tx hash must be 32 bytes".into()))?;
    Ok(Hash::from(arr))
}

/// Sign raw transaction CBOR bytes with a private key.
///
/// Decodes the tx, computes the body hash, signs it, adds the
/// VKeyWitness to the witness set, and re-encodes.
pub fn sign_raw_tx(tx_bytes: &[u8], private_key: &PrivateKey) -> Result<Vec<u8>, TxBuildError> {
    sign_raw_tx_many(tx_bytes, &[private_key])
}

/// Sign raw transaction CBOR bytes with several private keys — one
/// VKeyWitness per key. Used for two-party txs, e.g. the treasury pays
/// the fee/collateral while the learner satisfies the validator's
/// signer check.
pub fn sign_raw_tx_many(tx_bytes: &[u8], keys: &[&PrivateKey]) -> Result<Vec<u8>, TxBuildError> {
    let mut tx =
        Tx::decode_fragment(tx_bytes).map_err(|e| TxBuildError::TxDecode(e.to_string()))?;

    let tx_hash = tx.transaction_body.compute_hash();

    let mut witnesses = tx
        .transaction_witness_set
        .vkeywitness
        .map(|set| set.to_vec())
        .unwrap_or_default();
    for private_key in keys {
        let signature = private_key.sign(*tx_hash);
        let pub_key = private_key.public_key();
        witnesses.push(pallas_primitives::conway::VKeyWitness {
            vkey: pub_key.as_ref().to_vec().into(),
            signature: signature.as_ref().to_vec().into(),
        });
    }

    tx.transaction_witness_set.vkeywitness = pallas_primitives::NonEmptySet::from_vec(witnesses);

    tx.encode_fragment()
        .map_err(|e| TxBuildError::Cbor(e.to_string()))
}

/// Select the first UTxO with at least `min_lovelace` from the list.
///
/// This is a simple linear-scan coin selection matching v1 behavior.
/// Returns `None` if no UTxO meets the threshold. UTxOs carrying a
/// reference script are skipped — consuming one would destroy a
/// deployed validator's reference script and add the Conway
/// reference-script fee.
pub fn select_utxo(utxos: &[UTxO], min_lovelace: u64) -> Option<&UTxO> {
    utxos
        .iter()
        .find(|u| u.lovelace() >= min_lovelace && !u.has_reference_script())
}

/// Compute the transaction hash from signed CBOR bytes.
pub fn compute_tx_hash(signed_tx_bytes: &[u8]) -> Result<String, TxBuildError> {
    let tx =
        Tx::decode_fragment(signed_tx_bytes).map_err(|e| TxBuildError::TxDecode(e.to_string()))?;
    let hash = tx.transaction_body.compute_hash();
    Ok(hex::encode(hash.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pallas_addresses::Address as PallasAddress;
    use pallas_txbuilder::{BuildConway, Input, Output, StagingTransaction};

    #[test]
    fn parse_tx_hash_valid() {
        let hex = "a".repeat(64);
        let hash = parse_tx_hash(&hex);
        assert!(hash.is_ok());
        assert_eq!(hash.unwrap().as_ref(), &[0xAA; 32]);
    }

    #[test]
    fn parse_tx_hash_invalid_length() {
        let result = parse_tx_hash("aabb");
        assert!(result.is_err());
    }

    #[test]
    fn parse_tx_hash_invalid_hex() {
        let result = parse_tx_hash(&"zz".repeat(32));
        assert!(result.is_err());
    }

    #[test]
    fn extended_private_key_checks_required_scalar_bits() {
        let invalid = [0u8; SecretKeyExtended::SIZE];
        assert!(extended_private_key(&invalid).is_err());

        let mut valid = invalid;
        valid[31] = 0b0100_0000;
        assert!(extended_private_key(&valid).is_ok());
    }

    #[test]
    fn estimate_fee_reasonable() {
        let params = ProtocolParameters {
            min_fee_a: 44,
            min_fee_b: 155381,
            max_tx_size: 16384,
            coins_per_utxo_size: Some("4310".into()),
            coins_per_utxo_word: None,
            key_deposit: None,
            protocol_major_ver: None,
            max_tx_ex_mem: None,
            max_tx_ex_steps: None,
            cost_models_raw: None,
        };
        let fee = estimate_fee(&params, 1);
        // 44 * 600 + 155381 = 181781, less than the 300_000 floor.
        assert_eq!(fee, 300_000);
    }

    #[test]
    fn inject_metadata_into_simple_tx() {
        let staging = StagingTransaction::new()
            .input(Input::new(Hash::from([0x42u8; 32]), 0))
            .output(Output::new(
                PallasAddress::from_bech32(
                    "addr_test1qz2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzer3jcu5d8ps7zex2k2xt3uqxgjqnnj83ws8lhrn648jjxtwq2ytjqp"
                ).unwrap(),
                2_000_000,
            ))
            .fee(200_000)
            .network_id(0);

        let built = staging.build_conway_raw().expect("build should succeed");

        let metadata = KeyValuePairs::from(vec![(721u64, Metadatum::Text("test".into()))]);

        let (new_bytes, new_hash) =
            inject_metadata(&built.tx_bytes.0, metadata).expect("inject should succeed");

        let decoded = Tx::decode_fragment(&new_bytes).expect("should decode");

        assert!(
            matches!(decoded.auxiliary_data, pallas_primitives::Nullable::Some(_)),
            "auxiliary_data should be set after injection"
        );

        assert!(
            decoded.transaction_body.auxiliary_data_hash.is_some(),
            "auxiliary_data_hash should be set"
        );

        assert_ne!(
            new_hash, built.tx_hash.0,
            "tx hash should change after metadata injection"
        );
    }

    #[test]
    fn select_utxo_finds_adequate() {
        use super::super::types::AmountEntry;
        let utxos = vec![
            UTxO {
                tx_hash: "aaa".into(),
                tx_index: 0,
                amount: vec![AmountEntry {
                    unit: "lovelace".into(),
                    quantity: "2000000".into(),
                }],
                reference_script_hash: None,
                inline_datum: None,
            },
            UTxO {
                tx_hash: "bbb".into(),
                tx_index: 1,
                amount: vec![AmountEntry {
                    unit: "lovelace".into(),
                    quantity: "10000000".into(),
                }],
                reference_script_hash: None,
                inline_datum: None,
            },
        ];
        let selected = select_utxo(&utxos, 5_000_000);
        assert!(selected.is_some());
        assert_eq!(selected.unwrap().tx_hash, "bbb");
    }

    #[test]
    fn select_utxo_none_when_insufficient() {
        use super::super::types::AmountEntry;
        let utxos = vec![UTxO {
            tx_hash: "aaa".into(),
            tx_index: 0,
            amount: vec![AmountEntry {
                unit: "lovelace".into(),
                quantity: "1000000".into(),
            }],
            reference_script_hash: None,
            inline_datum: None,
        }];
        let selected = select_utxo(&utxos, 5_000_000);
        assert!(selected.is_none());
    }
}
