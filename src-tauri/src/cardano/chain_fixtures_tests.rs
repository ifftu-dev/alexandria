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

#[tokio::test]
async fn client_reads_the_recorded_evaluation_units() {
    for case in ["evaluate-anchor", "evaluate-mint"] {
        let body = fixture(&format!("{case}/response.json"));
        let chain = FakeChain::start(move |method, path, _| {
            assert_eq!((method, path), ("POST", "/utils/txs/evaluate"));
            Reply::Json(200, body.clone())
        })
        .await;
        let client = chain.client(SHORT_LIMITS);
        let request = fixture_json(&format!("{case}/request.json"));
        let bytes = hex::decode(request["cbor"].as_str().unwrap()).unwrap();
        let mut units = client.evaluate_tx(&bytes).await.unwrap();
        units.sort();
        let mut expected: Vec<(u64, u64)> = evaluator_units(case)
            .into_iter()
            .map(|(_, m, s)| (m, s))
            .collect();
        expected.sort();
        assert_eq!(units, expected, "{case}");
    }
}
