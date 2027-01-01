//! Pull-based credential fetch — two-node network round-trip.
//!
//!   subject node B holds a credential, requestor node A fires
//!   `P2pNode::fetch_credential` over `/alexandria/vc-fetch/1.0`,
//!   B's swarm event loop synchronously consults its DB and replies,
//!   A's outbound future resolves with the deserialized response.

use super::common::{
    await_peers_connected, discard_events, new_test_db, start_test_node, start_test_node_with_db,
};
use app_lib::p2p::vc_fetch::{allow_fetch, build_fetch_request, FetchResponse};

/// Requests are signed now: `requestor` on its own proves nothing, because a
/// subject DID is public. These helpers give each actor a real key so the
/// tests exercise the same path a peer does.
fn requestor_key(seed: u8) -> alexandria_verify::vc::sign::HybridSigningKey {
    alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        ed25519_dalek::SigningKey::from_bytes(&[seed; 32]),
    )
}

fn requestor_did(seed: u8) -> app_lib::crypto::did::Did {
    requestor_key(seed).short_did().clone()
}

fn seed_credential(conn: &rusqlite::Connection, id: &str, subject: &str) {
    let json = serde_json::json!({
        "@context": ["https://www.w3.org/ns/credentials/v2"],
        "id": id,
        "type": ["VerifiableCredential", "FormalCredential"],
        "issuer": "did:key:zIssuerFetchTest",
        "validFrom": "2026-04-13T00:00:00Z",
        "credentialSubject": {
            "id": subject,
            "skillId": "s",
            "level": 3,
            "score": 0.7,
            "evidenceRefs": [],
        },
        "proof": [{
            "type": "DataIntegrityProof", "cryptosuite": "eddsa-jcs-2022",
            "created": "2026-04-13T00:00:00Z",
            "verificationMethod": "did:key:zIssuerFetchTest#key-1",
            "proofPurpose": "assertionMethod",
            "proofValue": "zfake..jws"
        }]
    })
    .to_string();
    conn.execute(
        "INSERT INTO credentials \
         (id, issuer_did, subject_did, credential_type, claim_kind, \
          issuance_date, signed_vc_json, integrity_hash) \
         VALUES (?1, 'did:key:zIssuerFetchTest', ?2, 'FormalCredential', \
                 'skill', '2026-04-13T00:00:00Z', ?3, 'h')",
        rusqlite::params![id, subject, json],
    )
    .unwrap();
}

#[tokio::test]
async fn two_node_round_trip_over_vc_fetch_protocol() {
    // Subject node B seeds + allowlists a credential. Requestor
    // node A connects and fires `P2pNode::fetch_credential` over
    // /alexandria/vc-fetch/1.0. The response must come back
    // deserialized as the same VC. Transport and timeout errors fail the test.

    // Spin up the subject node B with its DB pre-seeded.
    let db_b = new_test_db();
    // Credentials are served from a profile in use.
    db_b.conn()
        .execute(
            "INSERT INTO local_identity (id, stake_address, payment_address) \
             VALUES (1, 'stake', 'payment')",
            [],
        )
        .expect("identity");
    seed_credential(
        db_b.conn(),
        "urn:uuid:two-node-vc",
        requestor_did(101).as_str(),
    );
    allow_fetch(
        db_b.conn(),
        "urn:uuid:two-node-vc",
        requestor_did(106).as_str(),
    )
    .unwrap();
    // This fixture tests authenticated transport/access policy, not issuer
    // proof verification. Assert the entire stored payload survives the wire.
    let expected_json: String = db_b
        .conn()
        .query_row(
            "SELECT signed_vc_json FROM credentials WHERE id = ?1",
            ["urn:uuid:two-node-vc"],
            |row| row.get(0),
        )
        .unwrap();
    let expected: app_lib::domain::vc::VerifiableCredential =
        serde_json::from_str(&expected_json).unwrap();
    let (mut node_b, rx_b) = start_test_node_with_db("vc-fetch-b", 32, db_b).await;
    let _events_b = discard_events(rx_b);
    let peer_b = *node_b.peer_id();

    // Requestor node A doesn't need a DB for this flow.
    let (mut node_a, rx_a) = start_test_node("vc-fetch-a", 32).await;
    let _events_a = discard_events(rx_a);
    await_peers_connected(&node_a, &node_b, 10).await;

    let req = build_fetch_request(&requestor_key(106), "urn:uuid:two-node-vc", "n-two-node");
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        node_a.fetch_credential(peer_b, req),
    )
    .await
    .expect("credential fetch timed out")
    .expect("credential fetch transport failed");
    let FetchResponse::Ok(received) = outcome else {
        panic!("expected Ok(vc), got {outcome:?}");
    };
    assert_eq!(
        serde_json::to_value(received).unwrap(),
        serde_json::to_value(expected).unwrap(),
        "credential payload changed in transit"
    );

    node_a.shutdown().await;
    node_b.shutdown().await;
}
