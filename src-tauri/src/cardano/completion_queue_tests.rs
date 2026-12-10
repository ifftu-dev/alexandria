use pallas_traverse::{MultiEraInput, MultiEraTx};

use super::*;
use crate::cardano::chain_http::ChainHttpClient;
use crate::cardano::fake_ledger::{ada, FakeLedger};
use crate::cardano::test_chain::TestProfile;
use crate::cardano::tx_builder::TTL_OFFSET;
use crate::db::Database;

const TIP: u64 = 120_000_000;

fn outpoints(inputs: Vec<MultiEraInput<'_>>) -> Vec<String> {
    inputs
        .iter()
        .map(|input| format!("{}#{}", input.hash(), input.index()))
        .collect()
}

fn wallet() -> Wallet {
    crate::crypto::wallet::wallet_from_mnemonic(
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
    ).unwrap()
}

fn context() -> CompletionContext {
    let wallet = wallet();
    CompletionContext {
        version: 1,
        policy_id: super::super::script_refs::COMPLETION_MINTING_SCRIPT_HASH.to_owned(),
        course_id: "course".into(),
        subject_pubkey: *wallet.signing_key.verifying_key().as_bytes(),
        payment_key_hash: wallet.payment_key_hash,
        leaves: vec![[9; 32]],
        root: [9; 32],
        mean_score: 0.8,
        timestamp_ms: 1_714_000_000_000,
    }
}

fn claim(conn: &Connection, id: &str) {
    conn.execute("INSERT INTO completion_claims (id, subject_did, course_id, completion_root, credential_ids_json)
        VALUES (?1, 'subject', 'course', ?1, '[]')", [id]).unwrap();
}

fn test_db() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    db
}

fn checkpoint(conn: &Connection, context: &CompletionContext, status: SubmissionStatus) {
    let slot = matches!(
        status,
        SubmissionStatus::Confirmed | SubmissionStatus::FailedOnChain
    )
    .then_some(42);
    conn.execute(
        "INSERT INTO chain_submissions (network, operation_kind, operation_id, tx_hash, signed_cbor, invalid_from_slot, context_json, status, confirmed_slot)
         VALUES ('cardano-preprod', ?1, ?2, ?3, X'00', 0, ?4, ?5, ?6)",
        params![KIND, context.operation_id(), "a".repeat(64), serde_json::to_string(context).unwrap(),
            serde_json::to_value(status).unwrap().as_str().unwrap(), slot],
    ).unwrap();
}

#[test]
fn unsigned_request_survives_reopen_and_freezes_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("completion.db");
    let db = Database::open(&path).unwrap();
    db.run_migrations().unwrap();
    let original = context();
    claim(db.conn(), "first");
    enqueue(db.conn(), "first", &original).unwrap();
    assert_eq!(
        state(db.conn(), "first").unwrap().status,
        WitnessStatus::Pending
    );
    assert!(state(db.conn(), "first").unwrap().tx_hash.is_none());
    drop(db);
    let db = Database::open(&path).unwrap();
    db.run_migrations().unwrap();
    let mut retry = original.clone();
    retry.timestamp_ms += 1234;
    enqueue(db.conn(), "first", &retry).unwrap();
    let (id, json) = next_request(db.conn()).unwrap().unwrap();
    assert_eq!(id, original.operation_id());
    assert_eq!(
        serde_json::from_str::<CompletionContext>(&json).unwrap(),
        original
    );
    let mut different = original.clone();
    different.root = [10; 32];
    different.leaves = vec![[10; 32]];
    claim(db.conn(), "changed-evidence");
    enqueue(db.conn(), "changed-evidence", &different).unwrap();
    let status = state(db.conn(), "changed-evidence").unwrap();
    assert_eq!(status.status, WitnessStatus::Unavailable);
    assert!(status.tx_hash.is_none());
    assert_eq!(next_request(db.conn()).unwrap().unwrap().1, json);
}

#[tokio::test]
async fn every_signed_status_is_excluded_from_building_or_resubmission() {
    let client = ChainHttpClient::with_endpoint("http://127.0.0.1:1".into(), None).unwrap();
    for (saved_status, expected) in [
        (
            SubmissionStatus::OutcomeUnknown,
            WitnessStatus::OutcomeUnknown,
        ),
        (SubmissionStatus::Submitted, WitnessStatus::Submitted),
        (SubmissionStatus::Confirmed, WitnessStatus::Confirmed),
        (
            SubmissionStatus::FailedOnChain,
            WitnessStatus::FailedOnChain,
        ),
    ] {
        let db = test_db();
        let context = context();
        claim(db.conn(), "claim");
        checkpoint(db.conn(), &context, saved_status);
        enqueue(db.conn(), "claim", &context).unwrap();
        assert!(next_request(db.conn()).unwrap().is_none());
        assert_eq!(state(db.conn(), "claim").unwrap().status, expected);
        let profile = TestProfile::new(db);
        tick(&profile.background(), &client, &wallet())
            .await
            .unwrap();
        submission::with_database(&profile.db, |conn| {
            let attempts: i64 = conn
                .query_row(
                    "SELECT attempts FROM completion_witness_requests",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(
                attempts, 0,
                "no build or provider call for a signed operation"
            );
            Ok(())
        })
        .unwrap();
    }
}

#[tokio::test]
async fn wrong_wallet_request_is_blocked_before_io() {
    let db = test_db();
    claim(db.conn(), "claim");
    let mut context = context();
    context.subject_pubkey = [3; 32];
    enqueue(db.conn(), "claim", &context).unwrap();
    let profile = TestProfile::new(db);
    let client = ChainHttpClient::with_endpoint("http://127.0.0.1:1".into(), None).unwrap();
    tick(&profile.background(), &client, &wallet())
        .await
        .unwrap();
    submission::with_database(&profile.db, |conn| {
        assert_eq!(
            state(conn, "claim").unwrap().status,
            WitnessStatus::Unavailable
        );
        assert!(next_request(conn)?.is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn old_signed_evidence_cannot_be_attached_to_different_local_claim() {
    let db = test_db();
    let original = context();
    checkpoint(db.conn(), &original, SubmissionStatus::Submitted);
    claim(db.conn(), "claim");
    let mut different = original.clone();
    different.root = [11; 32];
    different.leaves = vec![[11; 32]];
    enqueue(db.conn(), "claim", &different).unwrap();
    assert_eq!(
        state(db.conn(), "claim").unwrap().status,
        WitnessStatus::Unavailable
    );
    assert!(state(db.conn(), "claim").unwrap().tx_hash.is_none());
    assert!(next_request(db.conn()).unwrap().is_none());
}

#[test]
fn configuration_alone_does_not_request_witnesses_for_local_claims() {
    let db = test_db();
    claim(db.conn(), "local");
    assert_eq!(
        state(db.conn(), "local").unwrap().status,
        WitnessStatus::NotRequested
    );
    assert!(next_request(db.conn()).unwrap().is_none());
    assert!(state(db.conn(), "missing").is_err());
}

#[test]
fn journal_handoff_atomically_removes_intent_from_dispatch_index() {
    let db = test_db();
    let context = context();
    claim(db.conn(), "claim");
    enqueue(db.conn(), "claim", &context).unwrap();
    db.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
    checkpoint(db.conn(), &context, SubmissionStatus::OutcomeUnknown);
    assert!(next_request(db.conn()).unwrap().is_none());
    let blocked: bool = db
        .conn()
        .query_row(
            "SELECT blocked FROM completion_witness_requests",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(blocked);
    db.conn().execute_batch("ROLLBACK").unwrap();
    assert!(next_request(db.conn()).unwrap().is_some());
    checkpoint(db.conn(), &context, SubmissionStatus::OutcomeUnknown);
    assert!(next_request(db.conn()).unwrap().is_none());
    assert_eq!(
        state(db.conn(), "claim").unwrap().status,
        WitnessStatus::OutcomeUnknown
    );
}

#[tokio::test]
async fn cancelled_unsigned_build_preserves_intent_and_restart_backoff() {
    use tokio::io::AsyncReadExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = [0; 1024];
        assert!(socket.read(&mut bytes).await.unwrap() > 0);
        started_tx.send(()).unwrap();
        // Keep this provider request unresolved until the test aborts it.
        std::future::pending::<()>().await;
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cancelled-completion.db");
    let db = Database::open(&path).unwrap();
    db.run_migrations().unwrap();
    let context = context();
    claim(db.conn(), "claim");
    enqueue(db.conn(), "claim", &context).unwrap();
    let shared = TestProfile::new(db);
    let journal = shared.background();
    let job = tokio::spawn(async move {
        let client = ChainHttpClient::with_endpoint(format!("http://{address}"), None).unwrap();
        tick(&journal, &client, &wallet()).await
    });
    let started = tokio::time::timeout(std::time::Duration::from_secs(5), started_rx).await;
    job.abort();
    server.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    assert!(server.await.unwrap_err().is_cancelled());
    started.expect("worker did not reach the provider").unwrap();
    drop(shared);
    let db = Database::open(&path).unwrap();
    db.run_migrations().unwrap();
    assert_eq!(
        state(db.conn(), "claim").unwrap().status,
        WitnessStatus::Pending
    );
    assert!(
        next_request(db.conn()).unwrap().is_none(),
        "restart must respect backoff"
    );
    let saved: String = db
        .conn()
        .query_row(
            "SELECT context_json FROM completion_witness_requests",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<CompletionContext>(&saved).unwrap(),
        context
    );
    assert!(submission::lookup(
        db.conn(),
        Operation {
            kind: KIND,
            id: &context.operation_id()
        }
    )
    .unwrap()
    .is_none());
    db.conn()
        .execute(
            "UPDATE completion_witness_requests SET next_attempt_at = 0",
            [],
        )
        .unwrap();
    assert!(
        next_request(db.conn()).unwrap().is_some(),
        "unsigned intent may resume"
    );
}

#[tokio::test]
async fn tick_mints_through_the_ledger_port_with_largest_input_and_separate_collateral() {
    let db = test_db();
    let context = context();
    claim(db.conn(), "claim");
    enqueue(db.conn(), "claim", &context).unwrap();
    let profile = TestProfile::new(db);
    let wallet = wallet();
    let ledger = FakeLedger::at_tip(TIP);
    ledger.set_utxos(
        &wallet.payment_address,
        vec![ada(0x22, 0, 6_000_000), ada(0x11, 1, 20_000_000)],
    );

    tick(&profile.background(), &ledger, &wallet).await.unwrap();

    let submissions = ledger.submissions();
    assert_eq!(submissions.len(), 1);
    let (tx_hash, bytes) = &submissions[0];
    let tx = MultiEraTx::decode(bytes).unwrap();
    assert_eq!(
        outpoints(tx.inputs()),
        vec![format!("{}#1", "11".repeat(32))]
    );
    assert_eq!(
        outpoints(tx.collateral()),
        vec![format!("{}#0", "22".repeat(32))]
    );
    let witness = profile.with_conn(|conn| state(conn, "claim").unwrap());
    assert_eq!(witness.status, WitnessStatus::Submitted);
    assert_eq!(witness.tx_hash.as_deref(), Some(tx_hash.as_str()));
}

fn context_for(course: &str) -> CompletionContext {
    CompletionContext {
        course_id: course.into(),
        ..context()
    }
}

fn outpoint(byte: u8, index: u64) -> String {
    format!("{}#{index}", format!("{byte:02x}").repeat(32))
}

/// `(inputs, collateral)` the signed bytes spend.
fn spent_by(bytes: &[u8]) -> (Vec<String>, Vec<String>) {
    let tx = MultiEraTx::decode(bytes).unwrap();
    (outpoints(tx.inputs()), outpoints(tx.collateral()))
}

#[tokio::test]
async fn mints_built_in_one_pass_behind_a_lagging_index_spend_different_utxos() {
    let db = test_db();
    for (claim_id, course) in [("first", "course-a"), ("second", "course-b")] {
        claim(db.conn(), claim_id);
        enqueue(db.conn(), claim_id, &context_for(course)).unwrap();
    }
    let profile = TestProfile::new(db);
    let wallet = wallet();
    let ledger = FakeLedger::at_tip(TIP);
    ledger.set_utxos(
        &wallet.payment_address,
        vec![
            ada(0x11, 0, 40_000_000),
            ada(0x22, 0, 30_000_000),
            ada(0x33, 0, 20_000_000),
            ada(0x44, 0, 10_000_000),
        ],
    );

    // One background pass: the index still lists everything the first mint
    // spent when the second is built.
    tick(&profile.background(), &ledger, &wallet).await.unwrap();
    tick(&profile.background(), &ledger, &wallet).await.unwrap();

    let submissions = ledger.submissions();
    assert_eq!(submissions.len(), 2);
    assert_eq!(
        spent_by(&submissions[0].1),
        (vec![outpoint(0x11, 0)], vec![outpoint(0x22, 0)])
    );
    assert_eq!(
        spent_by(&submissions[1].1),
        (vec![outpoint(0x33, 0)], vec![outpoint(0x44, 0)])
    );
    for claim_id in ["first", "second"] {
        let witness = profile.with_conn(|conn| state(conn, claim_id).unwrap());
        assert_eq!(witness.status, WitnessStatus::Submitted, "{claim_id}");
    }
}

fn last_error(profile: &TestProfile, claim_id: &str) -> Option<String> {
    profile.with_conn(|conn| {
        conn.query_row(
            "SELECT last_error FROM completion_witness_requests WHERE claim_id = ?1",
            [claim_id],
            |row| row.get(0),
        )
        .unwrap()
    })
}

#[tokio::test]
async fn mint_waits_while_every_eligible_utxo_is_reserved_then_submits_after_the_window() {
    let db = test_db();
    for (claim_id, course) in [("first", "course-a"), ("second", "course-b")] {
        claim(db.conn(), claim_id);
        enqueue(db.conn(), claim_id, &context_for(course)).unwrap();
    }
    let profile = TestProfile::new(db);
    let journal = profile.background();
    let wallet = wallet();
    let ledger = FakeLedger::at_tip(TIP);
    ledger.set_utxos(
        &wallet.payment_address,
        vec![ada(0x11, 0, 40_000_000), ada(0x22, 0, 30_000_000)],
    );
    tick(&journal, &ledger, &wallet).await.unwrap();
    let (first_hash, _) = ledger.submissions().pop().unwrap();

    // The first mint's input and collateral are the only eligible UTxOs.
    tick(&journal, &ledger, &wallet).await.unwrap();
    assert_eq!(
        ledger.submissions().len(),
        1,
        "nothing known to fail is sent"
    );
    let waiting = profile.with_conn(|conn| state(conn, "second").unwrap());
    assert_eq!(waiting.status, WitnessStatus::Pending);
    assert!(waiting.tx_hash.is_none());
    assert_eq!(
        last_error(&profile, "second").as_deref(),
        Some("wallet busy: inputs reserved by in-flight transactions")
    );

    // The first mint lands; its collateral stays reserved until its window
    // ends, so the wallet is free only once the tip is past it.
    ledger.include(&first_hash, TIP + 10);
    ledger.catch_up();
    ledger.set_tip(TIP + TTL_OFFSET + submission::EXPIRY_MARGIN_SLOTS + 1);
    profile.with_conn(|conn| {
        conn.execute(
            "UPDATE completion_witness_requests SET next_attempt_at = 0",
            [],
        )
        .unwrap()
    });
    tick(&journal, &ledger, &wallet).await.unwrap();
    let submissions = ledger.submissions();
    assert_eq!(submissions.len(), 2);
    let (second_hash, second_bytes) = &submissions[1];
    assert_eq!(
        spent_by(second_bytes),
        (vec![format!("{first_hash}#1")], vec![outpoint(0x22, 0)])
    );
    let witness = profile.with_conn(|conn| state(conn, "second").unwrap());
    assert_eq!(witness.status, WitnessStatus::Submitted);
    assert_eq!(witness.tx_hash.as_deref(), Some(second_hash.as_str()));
}
