//! Local Plutus Phase-2 script evaluation using Aiken's `uplc` evaluator.
//!
//! Evaluation is a pure function over `(tx_cbor, resolved_inputs, cost_models,
//! slot_config)` backed by `uplc::tx::eval_phase_two` (or
//! `eval_phase_two_with_protocol` when protocol major version is known). Cost
//! models always come from chain [`ProtocolParameters`] rather than a bundled
//! constant, and any evaluation failure returns an error — builders never fall
//! back to hand-estimated execution units.

use std::collections::{BTreeMap, HashMap, HashSet};

use pallas_addresses::Address as PallasAddress;
use pallas_codec::utils::{Bytes, CborWrap, NonEmptyKeyValuePairs, PositiveCoin};
use pallas_crypto::hash::Hash;
use pallas_primitives::conway::{
    AssetName, CostModels, DatumOption, Multiasset, PlutusData, PolicyId,
    PostAlonzoTransactionOutput, RedeemerTag, TransactionInput, TransactionOutput, Value,
};
use pallas_primitives::Fragment;
use pallas_traverse::{Era, MultiEraTx};
use thiserror::Error;
pub use uplc::machine::cost_model::ExBudget;
pub use uplc::tx::{ResolvedInput, SlotConfig};

use super::cost_models::{self, CostModelError};
use super::ledger::Ledger;
use super::tx_builder::parse_tx_hash;
use super::types::{ProtocolParameters, UTxO};

/// Cardano preprod Shelley transition: slot 86,400 started at
/// 2022-06-21T00:00:00Z (`1_655_769_600` POSIX seconds) with 1 s slots.
pub const PREPROD_ZERO_SLOT: u64 = 86_400;
pub const PREPROD_ZERO_TIME_MS: u64 = 1_655_769_600_000;
pub const SLOT_LENGTH_MS: u32 = 1_000;

/// Cardano mainnet Shelley transition: slot 4,492,800 started at
/// 2020-07-29T21:44:51Z (`1_596_059_091` POSIX seconds) with 1 s slots.
pub const MAINNET_ZERO_SLOT: u64 = 4_492_800;
pub const MAINNET_ZERO_TIME_MS: u64 = 1_596_059_091_000;

/// Canonical slot configuration for Cardano Preprod.
pub fn preprod_slot_config() -> SlotConfig {
    SlotConfig {
        slot_length: SLOT_LENGTH_MS,
        zero_slot: PREPROD_ZERO_SLOT,
        zero_time: PREPROD_ZERO_TIME_MS,
    }
}

/// Canonical slot configuration for Cardano Mainnet.
pub fn mainnet_slot_config() -> SlotConfig {
    SlotConfig {
        slot_length: SLOT_LENGTH_MS,
        zero_slot: MAINNET_ZERO_SLOT,
        zero_time: MAINNET_ZERO_TIME_MS,
    }
}

/// Build a [`SlotConfig`] matching a network profile's `slot_offset_secs`
/// (`posix_seconds = slot + slot_offset_secs`, 1 s slots).
pub fn slot_config_from_offset_secs(slot_offset_secs: u64) -> SlotConfig {
    if slot_offset_secs == (PREPROD_ZERO_TIME_MS / 1_000) - PREPROD_ZERO_SLOT {
        return preprod_slot_config();
    }
    if slot_offset_secs == (MAINNET_ZERO_TIME_MS / 1_000) - MAINNET_ZERO_SLOT {
        return mainnet_slot_config();
    }
    SlotConfig {
        slot_length: SLOT_LENGTH_MS,
        zero_slot: 0,
        zero_time: slot_offset_secs.saturating_mul(1_000),
    }
}

/// Execution budget from chain protocol parameters, defaulting to `uplc`'s
/// transaction budget when the parameters omit `max_tx_ex_mem` or
/// `max_tx_ex_steps`.
pub fn ex_budget_from_params(params: &ProtocolParameters) -> ExBudget {
    let default = ExBudget::default();
    let mem = params
        .max_tx_ex_mem_units()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(default.mem);
    let cpu = params
        .max_tx_ex_steps_units()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(default.cpu);
    ExBudget { mem, cpu }
}

/// Exact execution units computed for one redeemer in a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedRedeemer {
    pub tag: RedeemerTag,
    pub index: u32,
    pub mem: u64,
    pub steps: u64,
}

impl EvaluatedRedeemer {
    /// Canonical `<purpose>:<index>` key matching Cardano evaluation
    /// responses (`spend:0`, `mint:0`, etc.).
    pub fn key(&self) -> String {
        format!(
            "{}:{}",
            uplc::tx::redeemer_tag_to_string(&self.tag).to_ascii_lowercase(),
            self.index
        )
    }
}

#[derive(Debug, Error)]
pub enum EvaluateError {
    #[error("cost models unavailable: {0}")]
    CostModels(#[from] CostModelError),
    #[error("failed to decode transaction CBOR: {0}")]
    TxDecode(String),
    #[error("failed to resolve input {tx_hash}#{index}: {reason}")]
    ResolveInput {
        tx_hash: String,
        index: u64,
        reason: String,
    },
    #[error("Plutus phase-2 evaluation failed: {0}")]
    Eval(String),
}

/// Pure Plutus phase-2 evaluation over a Conway transaction and its resolved
/// inputs, using cost models from chain protocol parameters and the network's
/// slot configuration.
pub fn evaluate_tx(
    tx_cbor: &[u8],
    resolved_inputs: &[ResolvedInput],
    cost_models: &CostModels,
    slot_config: &SlotConfig,
    initial_budget: Option<&ExBudget>,
    protocol_major_version: Option<u16>,
) -> Result<Vec<EvaluatedRedeemer>, EvaluateError> {
    let multi = MultiEraTx::decode_for_era(Era::Conway, tx_cbor)
        .map_err(|e| EvaluateError::TxDecode(e.to_string()))?;
    let MultiEraTx::Conway(tx) = multi else {
        return Err(EvaluateError::TxDecode(
            "expected a Conway-era transaction".into(),
        ));
    };

    let evaluated = match protocol_major_version {
        Some(ver) => uplc::tx::eval_phase_two_with_protocol(
            &tx,
            resolved_inputs,
            Some(cost_models),
            initial_budget,
            slot_config,
            ver,
            true,
            |_| {},
        ),
        None => uplc::tx::eval_phase_two(
            &tx,
            resolved_inputs,
            Some(cost_models),
            initial_budget,
            slot_config,
            true,
            |_| {},
        ),
    }
    .map_err(|e| EvaluateError::Eval(e.to_string()))?;

    Ok(evaluated
        .into_iter()
        .map(|(redeemer, _)| EvaluatedRedeemer {
            tag: redeemer.tag,
            index: redeemer.index,
            mem: redeemer.ex_units.mem,
            steps: redeemer.ex_units.steps,
        })
        .collect())
}

/// Convert a plain (non-reference-script) [`UTxO`] and its bech32 address into
/// a [`ResolvedInput`]. Reference-script UTxOs must be resolved from their
/// producing transaction's CBOR via [`output_from_tx_cbor`] so the script bytes
/// are preserved.
pub fn utxo_to_resolved_input(address: &str, utxo: &UTxO) -> Result<ResolvedInput, EvaluateError> {
    let err = |reason: String| EvaluateError::ResolveInput {
        tx_hash: utxo.tx_hash.clone(),
        index: utxo.tx_index,
        reason,
    };
    if utxo.has_reference_script() {
        return Err(err(
            "UTxO carries a reference script; resolve it from producing tx CBOR".into(),
        ));
    }
    let tx_hash = parse_tx_hash(&utxo.tx_hash).map_err(|e| err(e.to_string()))?;
    let addr_bytes = PallasAddress::from_bech32(address)
        .map_err(|e| err(format!("bad bech32 address {address}: {e}")))?
        .to_vec();

    let mut coin: u64 = 0;
    let mut by_policy: BTreeMap<[u8; 28], BTreeMap<Vec<u8>, u64>> = BTreeMap::new();
    for entry in &utxo.amount {
        let qty = entry
            .quantity
            .parse::<u64>()
            .map_err(|e| err(format!("bad asset quantity {:?}: {e}", entry.quantity)))?;
        if entry.unit == "lovelace" {
            coin = coin.saturating_add(qty);
        } else {
            if entry.unit.len() < 56 {
                return Err(err(format!("malformed asset unit {:?}", entry.unit)));
            }
            let policy_bytes: [u8; 28] = hex::decode(&entry.unit[..56])
                .map_err(|e| err(format!("bad policy hex: {e}")))?
                .try_into()
                .map_err(|_| err("policy id must be 28 bytes".into()))?;
            let asset_name = hex::decode(&entry.unit[56..])
                .map_err(|e| err(format!("bad asset name hex: {e}")))?;
            if qty > 0 {
                *by_policy
                    .entry(policy_bytes)
                    .or_default()
                    .entry(asset_name)
                    .or_insert(0) += qty;
            }
        }
    }

    let value = if by_policy.is_empty() {
        Value::Coin(coin)
    } else {
        let mut policies: Vec<(PolicyId, NonEmptyKeyValuePairs<AssetName, PositiveCoin>)> =
            Vec::with_capacity(by_policy.len());
        for (policy, assets) in by_policy {
            let mut pairs: Vec<(AssetName, PositiveCoin)> = Vec::with_capacity(assets.len());
            for (name, qty) in assets {
                let pos = PositiveCoin::try_from(qty)
                    .map_err(|e| err(format!("non-positive asset quantity: {e}")))?;
                pairs.push((Bytes::from(name), pos));
            }
            if let Some(non_empty) = NonEmptyKeyValuePairs::from_vec(pairs) {
                policies.push((Hash::from(policy), non_empty));
            }
        }
        match Multiasset::from_vec(policies) {
            Some(ma) => Value::Multiasset(coin, ma),
            None => Value::Coin(coin),
        }
    };

    let datum_option = match utxo.inline_datum.as_deref() {
        Some(hex_datum) => {
            let raw =
                hex::decode(hex_datum).map_err(|e| err(format!("bad inline datum hex: {e}")))?;
            let data = PlutusData::decode_fragment(&raw)
                .map_err(|e| err(format!("bad inline datum CBOR: {e}")))?;
            Some(DatumOption::Data(CborWrap(data)))
        }
        None => None,
    };

    Ok(ResolvedInput {
        input: TransactionInput {
            transaction_id: tx_hash,
            index: utxo.tx_index,
        },
        output: TransactionOutput::PostAlonzo(PostAlonzoTransactionOutput {
            address: Bytes::from(addr_bytes),
            value,
            datum_option,
            script_ref: None,
        }),
    })
}

/// Extract output `index` of a producing transaction from its raw CBOR into a
/// [`ResolvedInput`], preserving address, multi-assets, datum, and any CIP-33
/// `script_ref`.
pub fn output_from_tx_cbor(
    tx_cbor: &[u8],
    tx_hash: &str,
    index: u64,
) -> Result<ResolvedInput, EvaluateError> {
    let err = |reason: String| EvaluateError::ResolveInput {
        tx_hash: tx_hash.to_owned(),
        index,
        reason,
    };
    let hash = parse_tx_hash(tx_hash).map_err(|e| err(e.to_string()))?;
    let tx = MultiEraTx::decode(tx_cbor).map_err(|e| err(format!("decode tx CBOR: {e}")))?;
    let out_idx = usize::try_from(index).map_err(|_| err("output index overflow".into()))?;
    let output = tx
        .outputs()
        .get(out_idx)
        .ok_or_else(|| err(format!("output index {index} out of bounds")))?
        .clone();
    let encoded = output.encode();
    let conway_output = TransactionOutput::decode_fragment(&encoded)
        .map_err(|e| err(format!("re-encode output as Conway: {e}")))?;
    Ok(ResolvedInput {
        input: TransactionInput {
            transaction_id: hash,
            index,
        },
        output: conway_output,
    })
}

/// Resolve all spend and reference inputs of `tx_cbor` (reusing `known_inputs`
/// and fetching any missing producing transactions via [`Ledger::tx_cbor`]),
/// then evaluate the transaction locally with `uplc`.
pub async fn evaluate_tx_with_ledger<L: Ledger>(
    ledger: &L,
    tx_cbor: &[u8],
    known_inputs: &[ResolvedInput],
    params: &ProtocolParameters,
    slot_config: &SlotConfig,
) -> Result<Vec<EvaluatedRedeemer>, EvaluateError> {
    let tx = MultiEraTx::decode_for_era(Era::Conway, tx_cbor)
        .map_err(|e| EvaluateError::TxDecode(e.to_string()))?;

    let mut resolved = known_inputs.to_vec();
    let mut have: HashSet<(Hash<32>, u64)> = known_inputs
        .iter()
        .map(|r| (r.input.transaction_id, r.input.index))
        .collect();

    // Collect every required spend input and reference input not yet resolved,
    // grouped by producing tx hash so each transaction CBOR is fetched once.
    let mut missing_by_tx: HashMap<String, Vec<u64>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for input in tx.inputs().into_iter().chain(tx.reference_inputs()) {
        let key = (*input.hash(), input.index());
        if have.insert(key) {
            let hash_hex = input.hash().to_string();
            let indices = missing_by_tx.entry(hash_hex.clone()).or_insert_with(|| {
                order.push(hash_hex);
                Vec::new()
            });
            indices.push(input.index());
        }
    }

    for hash_hex in order {
        let indices = &missing_by_tx[&hash_hex];
        let cbor = ledger
            .tx_cbor(&hash_hex)
            .await
            .map_err(|e| EvaluateError::ResolveInput {
                tx_hash: hash_hex.clone(),
                index: indices[0],
                reason: format!("ledger tx_cbor failed: {e}"),
            })?
            .ok_or_else(|| EvaluateError::ResolveInput {
                tx_hash: hash_hex.clone(),
                index: indices[0],
                reason: "producing transaction not found on ledger".into(),
            })?;
        for &index in indices {
            resolved.push(output_from_tx_cbor(&cbor, &hash_hex, index)?);
        }
    }

    let cost_models = cost_models::from_protocol_params(params)?;
    let budget = ex_budget_from_params(params);
    evaluate_tx(
        tx_cbor,
        &resolved,
        &cost_models,
        slot_config,
        Some(&budget),
        params.protocol_major_ver,
    )
}

#[cfg(test)]
pub(crate) mod test_support {
    use pallas_addresses::Address as PallasAddress;
    use pallas_codec::utils::{Bytes, CborWrap, Set};
    use pallas_crypto::hash::Hash;
    use pallas_primitives::conway::{
        PlutusScript, PostAlonzoTransactionOutput, PseudoScript, TransactionBody, TransactionInput,
        TransactionOutput, Tx, Value, WitnessSet,
    };
    use pallas_primitives::Fragment;
    use serde::Deserialize;

    use super::*;
    use crate::cardano::types::AmountEntry;

    #[derive(Deserialize)]
    pub(crate) struct FixtureRefScript {
        #[serde(rename = "type")]
        pub kind: String,
        pub cbor: String,
    }

    #[derive(Deserialize)]
    pub(crate) struct FixtureResolvedInput {
        pub tx_hash: String,
        pub output_index: u64,
        pub address: String,
        pub amount: Vec<AmountEntry>,
        pub inline_datum: Option<String>,
        pub data_hash: Option<String>,
        pub reference_script: Option<FixtureRefScript>,
    }

    /// Decode a BF-0 `resolved-inputs.json` entry into a [`ResolvedInput`].
    pub(crate) fn fixture_to_resolved_input(entry: &FixtureResolvedInput) -> ResolvedInput {
        let tx_hash = parse_tx_hash(&entry.tx_hash).unwrap();
        let addr_bytes = PallasAddress::from_bech32(&entry.address).unwrap().to_vec();

        // Reuse the production UTxO asset/datum parser for non-script fields.
        let synthetic_utxo = UTxO {
            tx_hash: entry.tx_hash.clone(),
            tx_index: entry.output_index,
            amount: entry.amount.clone(),
            reference_script_hash: None,
            inline_datum: entry.inline_datum.clone(),
        };
        let mut resolved = utxo_to_resolved_input(&entry.address, &synthetic_utxo).unwrap();

        if let TransactionOutput::PostAlonzo(ref mut post) = resolved.output {
            post.address = Bytes::from(addr_bytes);
            if post.datum_option.is_none() {
                if let Some(ref dh) = entry.data_hash {
                    let bytes: [u8; 32] = hex::decode(dh).unwrap().try_into().unwrap();
                    post.datum_option = Some(DatumOption::Hash(Hash::from(bytes)));
                }
            }
            if let Some(ref script) = entry.reference_script {
                let script_bytes = Bytes::from(hex::decode(&script.cbor).unwrap());
                let pseudo = match script.kind.as_str() {
                    "plutusV1" => PseudoScript::PlutusV1Script(PlutusScript::<1>(script_bytes)),
                    "plutusV2" => PseudoScript::PlutusV2Script(PlutusScript::<2>(script_bytes)),
                    "plutusV3" => PseudoScript::PlutusV3Script(PlutusScript::<3>(script_bytes)),
                    other => panic!("unsupported fixture script kind: {other}"),
                };
                post.script_ref = Some(CborWrap(pseudo));
            }
        }
        resolved.input = TransactionInput {
            transaction_id: tx_hash,
            index: entry.output_index,
        };
        resolved
    }

    /// Build a minimal Conway transaction CBOR whose output at `output_index`
    /// carries `script_cbor_hex` as a PlutusV3 `script_ref`. Used to seed
    /// in-memory test ledgers with real compiled validators.
    pub(crate) fn synthetic_ref_script_tx_cbor(
        output_index: usize,
        holder_address: &str,
        lovelace: u64,
        plutus_v3_cbor_hex: &str,
    ) -> Vec<u8> {
        let addr_bytes = PallasAddress::from_bech32(holder_address).unwrap().to_vec();
        let script_bytes = Bytes::from(hex::decode(plutus_v3_cbor_hex).unwrap());
        let mut outputs = Vec::with_capacity(output_index + 1);
        for i in 0..=output_index {
            let script_ref = (i == output_index).then(|| {
                CborWrap(PseudoScript::PlutusV3Script(PlutusScript::<3>(
                    script_bytes.clone(),
                )))
            });
            outputs.push(TransactionOutput::PostAlonzo(PostAlonzoTransactionOutput {
                address: Bytes::from(addr_bytes.clone()),
                value: Value::Coin(lovelace),
                datum_option: None,
                script_ref,
            }));
        }
        let tx = Tx {
            transaction_body: TransactionBody {
                inputs: Set::from(vec![TransactionInput {
                    transaction_id: Hash::from([0x01; 32]),
                    index: 0,
                }]),
                outputs,
                fee: 200_000,
                ttl: None,
                certificates: None,
                withdrawals: None,
                auxiliary_data_hash: None,
                validity_interval_start: None,
                mint: None,
                script_data_hash: None,
                collateral: None,
                required_signers: None,
                network_id: None,
                collateral_return: None,
                total_collateral: None,
                reference_inputs: None,
                voting_procedures: None,
                proposal_procedures: None,
                treasury_value: None,
                donation: None,
            },
            transaction_witness_set: WitnessSet {
                vkeywitness: None,
                native_script: None,
                bootstrap_witness: None,
                plutus_v1_script: None,
                plutus_data: None,
                redeemer: None,
                plutus_v2_script: None,
                plutus_v3_script: None,
            },
            success: true,
            auxiliary_data: pallas_codec::utils::Nullable::Null,
        };
        tx.encode_fragment().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::test_support::{fixture_to_resolved_input, FixtureResolvedInput};
    use super::*;

    fn fixture_str(rel: &str) -> String {
        let path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "tests",
            "fixtures",
            "chain",
            rel,
        ]
        .iter()
        .collect();
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn recorded_params() -> ProtocolParameters {
        serde_json::from_str(&fixture_str("epochs-latest-parameters.json")).unwrap()
    }

    type EvaluatedUnits = Vec<(String, u64, u64)>;

    fn eval_fixture_case(case: &str) -> (EvaluatedUnits, EvaluatedUnits) {
        let params = recorded_params();
        let cost_models = cost_models::from_protocol_params(&params).unwrap();
        let budget = ex_budget_from_params(&params);
        let slot_config = preprod_slot_config();

        let request: serde_json::Value =
            serde_json::from_str(&fixture_str(&format!("{case}/request.json"))).unwrap();
        let tx_cbor = hex::decode(request["cbor"].as_str().unwrap()).unwrap();

        let resolved_entries: Vec<FixtureResolvedInput> =
            serde_json::from_str(&fixture_str(&format!("{case}/resolved-inputs.json"))).unwrap();
        let resolved: Vec<ResolvedInput> = resolved_entries
            .iter()
            .map(fixture_to_resolved_input)
            .collect();

        let mut local: Vec<(String, u64, u64)> = evaluate_tx(
            &tx_cbor,
            &resolved,
            &cost_models,
            &slot_config,
            Some(&budget),
            params.protocol_major_ver,
        )
        .unwrap_or_else(|e| panic!("{case}: local eval failed: {e}"))
        .into_iter()
        .map(|r| (r.key(), r.mem, r.steps))
        .collect();
        local.sort();

        let response: serde_json::Value =
            serde_json::from_str(&fixture_str(&format!("{case}/response.json"))).unwrap();
        let mut recorded: Vec<(String, u64, u64)> = response["result"]["EvaluationResult"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v["memory"].as_u64().unwrap(),
                    v["steps"].as_u64().unwrap(),
                )
            })
            .collect();
        recorded.sort();

        (local, recorded)
    }

    #[test]
    fn local_eval_matches_recorded_anchor_units_exactly() {
        let (local, recorded) = eval_fixture_case("evaluate-anchor");
        assert_eq!(
            local, recorded,
            "evaluate-anchor mem/steps must match exactly"
        );
    }

    #[test]
    fn local_eval_matches_recorded_mint_units_exactly() {
        let (local, recorded) = eval_fixture_case("evaluate-mint");
        assert_eq!(
            local, recorded,
            "evaluate-mint mem/steps must match exactly"
        );
    }

    #[test]
    fn confirmed_transactions_stay_within_declared_budget() {
        let params = recorded_params();
        let cost_models = cost_models::from_protocol_params(&params).unwrap();
        let budget = ex_budget_from_params(&params);
        let slot_config = preprod_slot_config();

        for (case, cbor_fixture) in [
            ("evaluate-anchor", "tx-anchor-cbor.json"),
            ("evaluate-mint", "tx-mint-cbor.json"),
        ] {
            let cbor_json: serde_json::Value =
                serde_json::from_str(&fixture_str(cbor_fixture)).unwrap();
            let tx_cbor = hex::decode(cbor_json["cbor"].as_str().unwrap()).unwrap();
            let resolved_entries: Vec<FixtureResolvedInput> =
                serde_json::from_str(&fixture_str(&format!("{case}/resolved-inputs.json")))
                    .unwrap();
            let resolved: Vec<ResolvedInput> = resolved_entries
                .iter()
                .map(fixture_to_resolved_input)
                .collect();

            let evaluated = evaluate_tx(
                &tx_cbor,
                &resolved,
                &cost_models,
                &slot_config,
                Some(&budget),
                params.protocol_major_ver,
            )
            .unwrap_or_else(|e| panic!("{case}: {e}"));

            let tx = MultiEraTx::decode(&tx_cbor).unwrap();
            let declared: Vec<(u64, u64)> = tx
                .redeemers()
                .iter()
                .map(|r| (r.ex_units().mem, r.ex_units().steps))
                .collect();
            assert_eq!(evaluated.len(), declared.len(), "{case}");
            for (local, (decl_mem, decl_steps)) in evaluated.iter().zip(declared.iter()) {
                assert!(
                    local.mem <= *decl_mem && local.steps <= *decl_steps,
                    "{case}: local ({}, {}) exceeded declared ({decl_mem}, {decl_steps})",
                    local.mem,
                    local.steps
                );
            }
        }
    }

    #[test]
    fn slot_config_preprod_matches_profile_offset() {
        let profile = crate::network_profile::embedded_preprod()
            .unwrap()
            .anchor_sponsor
            .as_ref()
            .unwrap();
        let sc = slot_config_from_offset_secs(profile.slot_offset_secs);
        assert_eq!(sc.zero_slot, PREPROD_ZERO_SLOT);
        assert_eq!(sc.zero_time, PREPROD_ZERO_TIME_MS);
        assert_eq!(sc.slot_length, SLOT_LENGTH_MS);
    }

    #[tokio::test]
    async fn completion_mint_fails_closed_when_script_rejects_or_cost_models_missing() {
        use crate::cardano::completion_tx_builder::build_completion_mint_tx;
        use crate::cardano::fake_ledger::{ada, FakeLedger};
        use crate::cardano::reservations::ReservedOutpoints;
        use crate::cardano::test_chain;
        use crate::cardano::tx_builder::TxBuildError;

        let wallet = test_chain::wallet();
        let ledger = FakeLedger::at_tip(120_000_000);
        ledger.set_utxos(
            &wallet.payment_address,
            vec![ada(0x11, 0, 20_000_000), ada(0x22, 0, 10_000_000)],
        );
        let subject_pubkey = *wallet.signing_key.verifying_key().as_bytes();

        // Wrong completion root (does not match merkle_root(leaves)): validator
        // rejects and builder MUST return ScriptEvaluation, never an estimate.
        let err = build_completion_mint_tx(
            &ledger,
            &wallet.payment_address,
            &wallet.payment_key_hash,
            &wallet.payment_key_extended,
            &subject_pubkey,
            b"course",
            &[[9u8; 32]],
            &[0xAAu8; 32],
            1_714_000_000_000,
            120_000_000,
            &ReservedOutpoints::default(),
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, TxBuildError::ScriptEvaluation(_)),
            "expected ScriptEvaluation error, got: {err:?}"
        );

        // Missing cost_models_raw in protocol params also fails closed.
        let mut no_models = recorded_params();
        no_models.cost_models_raw = None;
        ledger.set_protocol_params(no_models);
        let err = build_completion_mint_tx(
            &ledger,
            &wallet.payment_address,
            &wallet.payment_key_hash,
            &wallet.payment_key_extended,
            &subject_pubkey,
            b"course",
            &[[9u8; 32]],
            &[9u8; 32],
            1_714_000_000_000,
            120_000_000,
            &ReservedOutpoints::default(),
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, TxBuildError::ScriptEvaluation(_)),
            "expected ScriptEvaluation error for missing cost models, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn plutus_spend_fails_closed_when_evaluation_fails() {
        use crate::cardano::fake_ledger::{ada, FakeLedger};
        use crate::cardano::gov_tx_builder;
        use crate::cardano::plutus_spend::{build_spend_unsigned, SpendScript};
        use crate::cardano::script_refs;
        use crate::cardano::test_chain;
        use crate::cardano::tx_builder::TxBuildError;

        let wallet = test_chain::wallet();
        let ledger = FakeLedger::at_tip(120_000_000);
        ledger.set_utxos(
            &wallet.payment_address,
            vec![ada(0x11, 0, 20_000_000), ada(0x22, 0, 10_000_000)],
        );

        let script_addr =
            gov_tx_builder::script_address(script_refs::ELECTION_SCRIPT_HASH).unwrap();
        let missing_tx = "ee".repeat(32);
        let ref_tx = "ff".repeat(32);
        let spec = SpendScript {
            payment_address: &wallet.payment_address,
            payment_key_extended: &wallet.payment_key_extended,
            required_signers: &[wallet.payment_key_hash],
            script_input: (&missing_tx, 0),
            script_input_lovelace: 5_000_000,
            spend_redeemer: vec![0xd8, 0x79, 0x80],
            continuing_address: script_addr,
            continuing_lovelace: 5_000_000,
            continuing_datum: vec![0xd8, 0x79, 0x80],
            continuing_assets: &[],
            reference_inputs: &[(&ref_tx, 0)],
            mint: None,
            invalid_from_slot: None,
            valid_from_slot: None,
        };

        let err = build_spend_unsigned(&ledger, &spec).await.unwrap_err();
        assert!(
            matches!(err, TxBuildError::ScriptEvaluation(_)),
            "expected ScriptEvaluation error (no fallback), got: {err:?}"
        );
    }

    #[tokio::test]
    async fn sponsor_anchor_fails_closed_when_cost_models_missing() {
        use crate::cardano::anchor_tx::{build_anchor_tx, AnchorBuildError, AnchorRecord, Funding};
        use crate::cardano::fake_ledger::{ada, FakeLedger};
        use crate::cardano::reservations::ReservedOutpoints;
        use crate::cardano::test_chain;

        let profile = crate::network_profile::embedded_preprod()
            .unwrap()
            .anchor_sponsor
            .clone()
            .unwrap();
        let wallet = test_chain::wallet();
        let ledger = FakeLedger::at_tip(120_000_000);
        ledger.set_utxos(&wallet.payment_address, vec![ada(0x11, 0, 20_000_000)]);
        let mut no_models = recorded_params();
        no_models.cost_models_raw = None;
        ledger.set_protocol_params(no_models);

        let mut sponsor_utxo = ada(0x22, 0, 25_000_000);
        sponsor_utxo.inline_datum = Some(hex::encode(
            crate::cardano::plutus_data::encode_sponsor_datum(0).unwrap(),
        ));
        let record = AnchorRecord {
            root: "aa".repeat(32),
            leaf_count: 1,
            issuer_did: crate::crypto::did::derive_did_key(&wallet.signing_key),
            anchored_from: "2026-11-10T00:00:00Z".into(),
        };

        let err = build_anchor_tx(
            &record,
            Funding::Sponsor {
                profile: &profile,
                utxo: &sponsor_utxo,
            },
            &wallet,
            &ledger,
            120_000_000,
            &ReservedOutpoints::default(),
        )
        .await
        .err()
        .expect("missing cost models must fail sponsor build");
        assert!(
            matches!(err, AnchorBuildError::Other(_)),
            "expected Other error, got: {err:?}"
        );
    }

    #[test]
    #[ignore]
    fn bench_local_eval_50_iters() {
        let params = recorded_params();
        let cost_models = cost_models::from_protocol_params(&params).unwrap();
        let budget = ex_budget_from_params(&params);
        let slot_config = preprod_slot_config();

        for case in ["evaluate-anchor", "evaluate-mint"] {
            let request: serde_json::Value =
                serde_json::from_str(&fixture_str(&format!("{case}/request.json"))).unwrap();
            let tx_cbor = hex::decode(request["cbor"].as_str().unwrap()).unwrap();
            let resolved_entries: Vec<FixtureResolvedInput> =
                serde_json::from_str(&fixture_str(&format!("{case}/resolved-inputs.json")))
                    .unwrap();
            let resolved: Vec<ResolvedInput> = resolved_entries
                .iter()
                .map(fixture_to_resolved_input)
                .collect();

            // Warmup
            let _ = evaluate_tx(
                &tx_cbor,
                &resolved,
                &cost_models,
                &slot_config,
                Some(&budget),
                params.protocol_major_ver,
            )
            .unwrap();

            let mut durations_us = Vec::with_capacity(50);
            for _ in 0..50 {
                let start = std::time::Instant::now();
                let res = evaluate_tx(
                    &tx_cbor,
                    &resolved,
                    &cost_models,
                    &slot_config,
                    Some(&budget),
                    params.protocol_major_ver,
                )
                .unwrap();
                std::hint::black_box(res);
                durations_us.push(start.elapsed().as_micros() as u64);
            }
            durations_us.sort();
            let mean_us = durations_us.iter().sum::<u64>() as f64 / durations_us.len() as f64;
            let p50_us = durations_us[durations_us.len() / 2];
            let p95_us = durations_us[((durations_us.len() as f64 * 0.95).ceil() as usize - 1)
                .min(durations_us.len() - 1)];
            let max_us = *durations_us.last().unwrap();
            println!(
                "BENCH {case}: n=50 mean={:.2}ms p50={:.2}ms p95={:.2}ms max={:.2}ms",
                mean_us / 1000.0,
                p50_us as f64 / 1000.0,
                p95_us as f64 / 1000.0,
                max_us as f64 / 1000.0,
            );
        }
    }
}
