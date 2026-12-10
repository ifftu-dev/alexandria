//! Recorded provider responses for known preprod objects, replayed through
//! the chain client's own parsers. The fixtures come from
//! `scripts/capture-chain-fixtures.sh` and are public chain data.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::chain_http::ChainHttpClient;
use super::ledger::Ledger;
use super::test_chain::{FakeChain, Reply, SHORT_LIMITS};
use crate::db::Database;

const SPONSOR_ADDRESS: &str = "addr_test1wzmyvly2cqyggq34wh7y9gp83v4maql3294kplrmmefenhga9qkh0";
const REGISTRY_GOV_ADDRESS: &str =
    "addr_test1vzdrft6lj8p2ca7t0ru0wc3tsjtgcws2cyhaa3zemw7hgechm5qry";
const ANCHOR_TX: &str = "762ad4e6068dccb07a7467597db138e344205b230a60f3dfedc1f31ca37ea141";
const MINT_TX: &str = "c943e10421f08bb8af5b8f48aa51cc4cdc63d704e95ebf5511375fcba2783b83";
const REGISTRY_TX: &str = "ddc5cc765cdbdeab8c4a0d89e7527668b7009d8153110077fbb5ab900afad137";
const POLICY_ID: &str = "6380450179a6933acdf76213732f8626e1486b9ed5cc7fe7f46c98e0";
const MINT_UNIT: &str = "6380450179a6933acdf76213732f8626e1486b9ed5cc7fe7f46c98e088bd4aa8b651f442efb7566ed41ced051a9eb657190057ef9d9a86a929e72ced";
const REGISTRY_LABEL: u64 = 1699;

fn fixture(name: &str) -> String {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "chain",
        name,
    ]
    .iter()
    .collect();
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn fixture_json(name: &str) -> serde_json::Value {
    serde_json::from_str(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A loopback provider that answers each client route with its recording.
async fn recorded_chain() -> FakeChain {
    let routes: Vec<(String, String)> = vec![
        (
            format!("/addresses/{SPONSOR_ADDRESS}/utxos"),
            fixture("addresses-utxos.json"),
        ),
        (
            "/epochs/latest/parameters".into(),
            fixture("epochs-latest-parameters.json"),
        ),
        ("/blocks/latest".into(), fixture("blocks-latest.json")),
        (
            format!("/metadata/txs/labels/{REGISTRY_LABEL}"),
            fixture("metadata-label-1699.json"),
        ),
        (
            format!("/assets/policy/{POLICY_ID}"),
            fixture("assets-policy.json"),
        ),
        (
            format!("/assets/{MINT_UNIT}/txs"),
            fixture("asset-txs.json"),
        ),
        (format!("/txs/{ANCHOR_TX}"), fixture("tx-anchor.json")),
        (
            format!("/txs/{ANCHOR_TX}/cbor"),
            fixture("tx-anchor-cbor.json"),
        ),
        (
            format!("/txs/{ANCHOR_TX}/utxos"),
            fixture("tx-anchor-utxos.json"),
        ),
        (format!("/txs/{MINT_TX}"), fixture("tx-mint.json")),
        (format!("/txs/{MINT_TX}/cbor"), fixture("tx-mint-cbor.json")),
        (
            format!("/txs/{MINT_TX}/utxos"),
            fixture("tx-mint-utxos.json"),
        ),
        (
            format!("/txs/{REGISTRY_TX}/utxos"),
            fixture("tx-registry-utxos.json"),
        ),
    ];
    FakeChain::start(move |_, path, _| {
        let route = path.split('?').next().unwrap_or(path);
        match routes.iter().find(|(known, _)| known == route) {
            Some((_, body)) => Reply::Json(200, body.clone()),
            None => Reply::Json(404, r#"{"status_code":404}"#.into()),
        }
    })
    .await
}

async fn client() -> (FakeChain, ChainHttpClient) {
    let chain = recorded_chain().await;
    let client = chain.client(SHORT_LIMITS);
    (chain, client)
}

#[tokio::test]
async fn sponsor_address_utxos_parse() {
    let (_chain, client) = client().await;
    let utxos = client.get_utxos(SPONSOR_ADDRESS).await.unwrap();
    assert!(!utxos.is_empty());
    for utxo in &utxos {
        assert_eq!(utxo.tx_hash.len(), 64);
        assert!(utxo.lovelace() > 0);
        assert!(
            utxo.inline_datum.is_some(),
            "sponsor state lives in the datum"
        );
    }
}

#[tokio::test]
async fn protocol_parameters_and_tip_parse() {
    let (_chain, client) = client().await;
    let params = client.get_protocol_params().await.unwrap();
    assert!(params.min_fee_a > 0 && params.min_fee_b > 0 && params.max_tx_size > 0);
    assert!(params.coins_per_utxo_size.is_some());
    assert!(client.get_tip_slot().await.unwrap() > 0);
}

#[tokio::test]
async fn confirmed_transactions_parse_as_receipts_and_cbor() {
    let (_chain, client) = client().await;
    for (hash, cbor_fixture) in [
        (ANCHOR_TX, "tx-anchor-cbor.json"),
        (MINT_TX, "tx-mint-cbor.json"),
    ] {
        let receipt = client.get_transaction_receipt(hash).await.unwrap().unwrap();
        assert_eq!(receipt.hash, hash);
        assert!(receipt.valid_contract);
        assert!(receipt.slot > 0 && receipt.block_time.is_some());

        let bytes = client.get_tx_cbor(hash).await.unwrap();
        assert_eq!(
            hex::encode(&bytes),
            fixture_json(cbor_fixture)["cbor"].as_str().unwrap()
        );
        pallas_traverse::MultiEraTx::decode(&bytes)
            .expect("recorded bytes decode as a transaction");
    }
}

#[tokio::test]
async fn tx_utxos_parse_with_inputs_and_inline_datum() {
    let (_chain, client) = client().await;
    let anchor = client.tx_outputs(ANCHOR_TX).await.unwrap().unwrap();
    assert!(anchor
        .inputs
        .iter()
        .any(|i| i.address == SPONSOR_ADDRESS && !i.collateral));
    assert!(anchor.inputs.iter().any(|i| i.collateral));

    let mint = client.tx_outputs(MINT_TX).await.unwrap().unwrap();
    let witness = mint
        .outputs
        .iter()
        .find(|o| o.amount.iter().any(|a| a.unit == MINT_UNIT))
        .expect("the witness output carries the minted unit");
    assert!(witness.inline_datum.is_some());

    let registry = client.tx_outputs(REGISTRY_TX).await.unwrap().unwrap();
    assert!(registry.inputs.iter().any(|i| !i.collateral));

    // Unknown transaction maps 404 to None on the Ledger port.
    assert!(client.tx_outputs(&"00".repeat(32)).await.unwrap().is_none());
}

#[tokio::test]
async fn registry_label_metadata_parses_into_an_issuer_set() {
    let (_chain, client) = client().await;
    let txs = client.latest_tx_by_label(REGISTRY_LABEL).await.unwrap();
    assert_eq!(txs[0].tx_hash, REGISTRY_TX);
    let (seq, peers) =
        crate::cardano::relay_registry_chain::parse_registry_metadata(&txs[0].json_metadata)
            .expect("recorded registry metadata parses");
    assert!(seq >= 1);
    assert!(!peers.is_empty());

    // End-to-end relay-registry read through the Ledger port (latest_tx_by_label + tx_outputs).
    let (fetched_seq, fetched_peers) =
        crate::cardano::relay_registry_chain::fetch_authorized_issuers_for(
            &client,
            REGISTRY_GOV_ADDRESS,
        )
        .await
        .expect("recorded governance registry resolves end-to-end");
    assert_eq!(fetched_seq, seq);
    assert_eq!(fetched_peers, peers);

    // Unknown label maps 404 to an empty list on the Ledger port.
    assert!(client.latest_tx_by_label(9_999).await.unwrap().is_empty());
}

#[tokio::test]
async fn policy_assets_and_mint_tx_parse() {
    let (chain, client) = client().await;
    let assets = client.policy_assets(POLICY_ID).await.unwrap();
    assert!(assets
        .iter()
        .any(|a| a.asset == MINT_UNIT && a.quantity == "1"));
    let mint_tx = client.asset_mint_tx(MINT_UNIT).await.unwrap().unwrap();
    assert_eq!(mint_tx, MINT_TX);

    // Unknown policy / asset map 404 cleanly on the Ledger port.
    assert!(client
        .policy_assets(&"00".repeat(28))
        .await
        .unwrap()
        .is_empty());
    assert!(client
        .asset_mint_tx(&"00".repeat(32))
        .await
        .unwrap()
        .is_none());

    // Confirm /assets/{unit}/txs was queried and /history was never called.
    let seen = chain.requests();
    assert!(seen
        .iter()
        .any(|r| r == &format!("GET /assets/{MINT_UNIT}/txs")));
    assert!(!seen.iter().any(|r| r.contains("/history")));
}

#[tokio::test]
async fn completion_observer_reads_the_recorded_mint_end_to_end() {
    let (_chain, client) = client().await;
    let database = Database::open_in_memory().unwrap();
    database.run_migrations().unwrap();
    let db = Arc::new(Mutex::new(Some(database)));
    // The second recorded asset has no history fixture, so the observer
    // skips it and persists the one recorded mint.
    let added = crate::cardano::completion::tick(&db, &client, POLICY_ID)
        .await
        .unwrap();
    assert_eq!(added, 1);
}

/// What the provider's evaluator returned for an already-confirmed
/// transaction, set against the units the transaction itself declares.
fn evaluator_units(case: &str) -> Vec<(String, u64, u64)> {
    let response = fixture_json(&format!("{case}/response.json"));
    let mut units: Vec<(String, u64, u64)> = response["result"]["EvaluationResult"]
        .as_object()
        .expect("recorded evaluation succeeded")
        .iter()
        .map(|(key, v)| {
            (
                key.clone(),
                v["memory"].as_u64().unwrap(),
                v["steps"].as_u64().unwrap(),
            )
        })
        .collect();
    units.sort();
    units
}

#[test]
fn evaluation_cases_match_the_units_declared_in_the_transactions() {
    for (case, cbor_fixture) in [
        ("evaluate-anchor", "tx-anchor-cbor.json"),
        ("evaluate-mint", "tx-mint-cbor.json"),
    ] {
        let request = fixture_json(&format!("{case}/request.json"));
        assert_eq!(request["cbor"], fixture_json(cbor_fixture)["cbor"]);
        assert!(!request["additionalUtxoSet"].as_array().unwrap().is_empty());

        let declared: Vec<(String, u64, u64)> = {
            let mut rows: Vec<_> = fixture_json(&format!("{case}/declared-units.json"))
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        format!("{}:{}", r["purpose"].as_str().unwrap(), r["tx_index"]),
                        r["unit_mem"].as_str().unwrap().parse().unwrap(),
                        r["unit_steps"].as_str().unwrap().parse().unwrap(),
                    )
                })
                .collect();
            rows.sort();
            rows
        };
        assert_eq!(evaluator_units(case), declared, "{case}");

        // The same units sit in the transaction's own redeemers.
        let bytes = hex::decode(request["cbor"].as_str().unwrap()).unwrap();
        let tx = pallas_traverse::MultiEraTx::decode(&bytes).unwrap();
        let mut in_tx: Vec<(u64, u64)> = tx
            .redeemers()
            .iter()
            .map(|r| (r.ex_units().mem, r.ex_units().steps))
            .collect();
        in_tx.sort();
        let mut expected: Vec<(u64, u64)> = declared.iter().map(|(_, m, s)| (*m, *s)).collect();
        expected.sort();
        assert_eq!(in_tx, expected, "{case}");
    }
}

#[test]
fn local_evaluator_matches_recorded_evaluation_units_exactly() {
    use super::cost_models;
    use super::evaluate::{
        self,
        test_support::{fixture_to_resolved_input, FixtureResolvedInput},
    };
    use super::types::ProtocolParameters;

    let params: ProtocolParameters =
        serde_json::from_str(&fixture("epochs-latest-parameters.json")).unwrap();
    let models = cost_models::from_protocol_params(&params).unwrap();
    let budget = evaluate::ex_budget_from_params(&params);
    let slot_config = evaluate::preprod_slot_config();

    for case in ["evaluate-anchor", "evaluate-mint"] {
        let request = fixture_json(&format!("{case}/request.json"));
        let bytes = hex::decode(request["cbor"].as_str().unwrap()).unwrap();
        let resolved_entries: Vec<FixtureResolvedInput> =
            serde_json::from_str(&fixture(&format!("{case}/resolved-inputs.json"))).unwrap();
        let resolved: Vec<_> = resolved_entries
            .iter()
            .map(fixture_to_resolved_input)
            .collect();

        let mut units: Vec<(String, u64, u64)> = evaluate::evaluate_tx(
            &bytes,
            &resolved,
            &models,
            &slot_config,
            Some(&budget),
            params.protocol_major_ver,
        )
        .unwrap_or_else(|e| panic!("{case}: local eval failed: {e}"))
        .into_iter()
        .map(|r| (r.key(), r.mem, r.steps))
        .collect();
        units.sort();
        assert_eq!(units, evaluator_units(case), "{case}");
    }
}

#[tokio::test]
async fn sponsor_spend_builds_with_zero_http_evaluate_requests() {
    use super::anchor_tx::{self, AnchorRecord, Funding};
    use super::evaluate::test_support::{synthetic_ref_script_tx_cbor, FixtureResolvedInput};
    use super::reservations::ReservedOutpoints;
    use super::types::{AmountEntry, UTxO};

    let profile = crate::network_profile::embedded_preprod()
        .unwrap()
        .anchor_sponsor
        .clone()
        .expect("preprod anchor_sponsor");
    let (ref_tx_hash, ref_index) = profile.reference().unwrap();
    let resolved_entries: Vec<FixtureResolvedInput> =
        serde_json::from_str(&fixture("evaluate-anchor/resolved-inputs.json")).unwrap();
    let ref_entry = resolved_entries
        .iter()
        .find(|e| e.tx_hash == ref_tx_hash && e.output_index == ref_index)
        .expect("sponsor reference script in fixture");
    let ref_script = ref_entry.reference_script.as_ref().unwrap();
    let ref_tx_cbor = synthetic_ref_script_tx_cbor(
        ref_index as usize,
        &ref_entry.address,
        10_000_000,
        &ref_script.cbor,
    );
    let ref_cbor_json = serde_json::json!({ "cbor": hex::encode(ref_tx_cbor) }).to_string();

    let wallet = super::test_chain::wallet();
    let wallet_utxos_json = serde_json::json!([{
        "tx_hash": "11".repeat(32),
        "tx_index": 0,
        "output_index": 0,
        "amount": [{ "unit": "lovelace", "quantity": "20000000" }],
        "reference_script_hash": null,
        "inline_datum": null
    }])
    .to_string();
    let params_json = fixture("epochs-latest-parameters.json");
    let wallet_path = format!("/addresses/{}/utxos", wallet.payment_address);
    let ref_cbor_path = format!("/txs/{ref_tx_hash}/cbor");

    let chain = FakeChain::start(move |method, path, _| {
        assert_ne!(
            path, "/utils/txs/evaluate",
            "no HTTP evaluate request may be sent"
        );
        let route = path.split('?').next().unwrap_or(path);
        match (method, route) {
            ("GET", p) if p == wallet_path => Reply::Json(200, wallet_utxos_json.clone()),
            ("GET", "/epochs/latest/parameters") => Reply::Json(200, params_json.clone()),
            ("GET", p) if p == ref_cbor_path => Reply::Json(200, ref_cbor_json.clone()),
            _ => Reply::Json(404, r#"{"status_code":404}"#.into()),
        }
    })
    .await;

    let client = chain.client(SHORT_LIMITS);
    let tip_slot = 138_646_292;
    let datum = super::plutus_data::encode_sponsor_datum(0).unwrap();
    let sponsor_utxo = UTxO {
        tx_hash: "22".repeat(32),
        tx_index: 0,
        amount: vec![AmountEntry {
            unit: "lovelace".into(),
            quantity: "25000000".into(),
        }],
        reference_script_hash: None,
        inline_datum: Some(hex::encode(datum)),
    };
    let record = AnchorRecord {
        root: "aa".repeat(32),
        leaf_count: 1,
        issuer_did: wallet.did.clone(),
        anchored_from: "2026-11-10T00:00:00Z".into(),
    };

    let built = anchor_tx::build_anchor_tx(
        &record,
        Funding::Sponsor {
            profile: &profile,
            utxo: &sponsor_utxo,
        },
        &wallet,
        &client,
        tip_slot,
        &ReservedOutpoints::default(),
    )
    .await
    .expect("sponsored anchor builds with local Plutus evaluation");

    let tx = pallas_traverse::MultiEraTx::decode(&built.signed_cbor).unwrap();
    assert_eq!(tx.redeemers().len(), 1);
    let ex = tx.redeemers()[0].ex_units();
    assert!(ex.mem > 0 && ex.mem < super::plutus_spend::EST_MEM);
    assert!(ex.steps > 0 && ex.steps < super::plutus_spend::EST_STEPS);

    let requests = chain.requests();
    assert!(
        !requests.iter().any(|r| r.contains("evaluate")),
        "expected zero evaluate HTTP requests, saw: {requests:?}"
    );
    assert!(
        requests
            .iter()
            .any(|r| r == &format!("GET /txs/{ref_tx_hash}/cbor")),
        "expected reference script fetch via tx_cbor, saw: {requests:?}"
    );

    // Offline verification of the real Conway sponsored anchor tx CBOR with
    // zero chain API: verify_cardano_tx_bytes succeeds for preprod against the
    // wallet's `#key-ed25519` key and rejects wrong keys, tampered bytes, wrong
    // network, and wrong tx_hash.
    let issuer_vk = wallet.signing_key.verifying_key();
    let parsed = alexandria_verify::vc::anchor::verify_cardano_tx_bytes(
        &built.signed_cbor,
        &built.tx_hash,
        "preprod",
        Some(&issuer_vk),
    )
    .expect("real Conway sponsored anchor tx verifies offline without chain API");
    assert_eq!(parsed.root, record.root);
    assert_eq!(parsed.leaf_count, 1);
    assert_eq!(parsed.issuer_did, record.issuer_did.as_str());
    assert_eq!(parsed.network_id, Some(0));

    let wrong_vk = ed25519_dalek::SigningKey::from_bytes(&[0x42; 32]).verifying_key();
    assert!(
        alexandria_verify::vc::anchor::verify_cardano_tx_bytes(
            &built.signed_cbor,
            &built.tx_hash,
            "preprod",
            Some(&wrong_vk),
        )
        .is_err(),
        "wrong issuer Ed25519 key must fail offline verification"
    );

    assert!(
        alexandria_verify::vc::anchor::verify_cardano_tx_bytes(
            &built.signed_cbor,
            &built.tx_hash,
            "mainnet",
            Some(&issuer_vk),
        )
        .is_err(),
        "preprod tx (network_id=0) must fail mainnet verification"
    );

    let mut tampered = built.signed_cbor.clone();
    let last = tampered.len() - 4;
    tampered[last] ^= 0x01;
    assert!(
        alexandria_verify::vc::anchor::verify_cardano_tx_bytes(
            &tampered,
            &built.tx_hash,
            "preprod",
            Some(&issuer_vk),
        )
        .is_err(),
        "tampered tx CBOR must fail offline verification"
    );
}

#[test]
fn recorded_preprod_tx_anchor_cbor_decodes_offline_with_pure_rust_cbor_verifier() {
    let cbor_json = fixture_json("tx-anchor-cbor.json");
    let raw_hex = cbor_json["cbor"].as_str().expect("cbor hex in fixture");
    let raw_bytes = hex::decode(raw_hex).expect("valid hex");
    let tx_json = fixture_json("tx-anchor.json");
    assert_eq!(tx_json["hash"].as_str(), Some(ANCHOR_TX));
    assert_eq!(tx_json["block_height"].as_u64(), Some(5_396_285));

    let summary = alexandria_verify::vc::anchor::parse_cardano_tx_summary(&raw_bytes)
        .expect("real preprod Conway tx decodes and Ed25519 witnesses verify offline");
    assert_eq!(hex::encode(summary.tx_hash), ANCHOR_TX);
    assert!(summary.is_valid);
    assert_eq!(summary.network_id, Some(0));
    assert_eq!(summary.required_signers.len(), 1);
    assert_eq!(summary.verified_signers.len(), 1);
    assert_eq!(summary.required_signers[0], summary.verified_signers[0]);
    assert!(
        summary.anchor_metadata.is_none(),
        "sponsor spend fixture carries no label-1697 metadata"
    );
    // Rejects as an anchor record because it has no label-1697 auxiliary data.
    assert!(alexandria_verify::vc::anchor::verify_cardano_tx_bytes(
        &raw_bytes, ANCHOR_TX, "preprod", None
    )
    .is_err());
}
