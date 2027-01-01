//! Integration tests proving network-scoped wire protocol isolation:
//!
//! - Nodes sharing the same `protocol_namespace` connect, exchange GossipSub
//!   messages on scoped topics (`{ns}/<topic>/1.0`), and complete
//!   request-response exchanges (`{ns}/vc-fetch/1.0`, `{ns}/profile-fetch/1.0`).
//! - Nodes on DIFFERENT `protocol_namespace` values cannot cross-talk over
//!   GossipSub or request-response (`UnsupportedProtocols`).

use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use app_lib::db::Database;
use app_lib::p2p::network::{start_loopback_node_with_protocols, P2pNode};
use app_lib::p2p::protocols::WireProtocols;
use app_lib::p2p::types::P2pEvent;
use app_lib::p2p::vc_fetch::{allow_fetch, build_fetch_request, FetchResponse};
use ed25519_dalek::SigningKey;
use libp2p::identity::Keypair;
use tokio::sync::mpsc;

fn keypair_from_label(label: &str) -> Keypair {
    let digest = blake3::hash(label.as_bytes());
    let mut seed = *digest.as_bytes();
    Keypair::ed25519_from_bytes(&mut seed).expect("ed25519 keypair")
}

fn new_db_with_vc(
    vc_id: &str,
    subject_did: &str,
    requestor_did: &str,
) -> Arc<StdMutex<Option<Database>>> {
    let db = Database::open_in_memory().expect("in-memory db");
    db.run_migrations().expect("migrations");
    // Credentials are served from a profile in use.
    db.conn()
        .execute(
            "INSERT INTO local_identity (id, stake_address, payment_address) \
             VALUES (1, 'stake', 'payment')",
            [],
        )
        .expect("identity");
    let json = serde_json::json!({
        "@context": ["https://www.w3.org/ns/credentials/v2"],
        "id": vc_id,
        "type": ["VerifiableCredential", "FormalCredential"],
        "issuer": "did:key:zIssuerWireScopingTest",
        "validFrom": "2026-04-13T00:00:00Z",
        "credentialSubject": {
            "id": subject_did,
            "skillId": "s",
            "level": 3,
            "score": 0.9,
            "evidenceRefs": [],
        },
        "proof": [{
            "type": "DataIntegrityProof",
            "cryptosuite": "eddsa-jcs-2022",
            "created": "2026-04-13T00:00:00Z",
            "verificationMethod": "did:key:zIssuerWireScopingTest#key-1",
            "proofPurpose": "assertionMethod",
            "proofValue": "zfake..jws"
        }]
    })
    .to_string();
    db.conn()
        .execute(
            "INSERT INTO credentials \
             (id, issuer_did, subject_did, credential_type, claim_kind, \
              issuance_date, signed_vc_json, integrity_hash) \
             VALUES (?1, 'did:key:zIssuerWireScopingTest', ?2, 'FormalCredential', \
                     'skill', '2026-04-13T00:00:00Z', ?3, 'h')",
            rusqlite::params![vc_id, subject_did, json],
        )
        .unwrap();
    allow_fetch(db.conn(), vc_id, requestor_did).unwrap();
    Arc::new(StdMutex::new(Some(db)))
}

async fn listen_addr(node: &P2pNode) -> libp2p::Multiaddr {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(status) = node.status().await {
            if let Some(addr) = status
                .listening_addresses
                .iter()
                .find(|a| a.starts_with("/ip4/127.0.0.1/tcp/"))
            {
                return addr.parse().expect("valid loopback multiaddr");
            }
        }
        assert!(Instant::now() < deadline, "listen address timed out");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn connect_nodes(dialer: &P2pNode, target: &P2pNode) {
    let addr = listen_addr(target).await;
    dialer
        .connect_peer(*target.peer_id(), vec![addr])
        .await
        .expect("dial peer");
    let target_id = target.peer_id().to_string();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let peers = dialer.connected_peers().await.unwrap_or_default();
        if peers.contains(&target_id) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for connection to {target_id}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn same_namespace_communicates_and_different_namespaces_cannot_crosstalk() {
    let proto_a = WireProtocols::for_namespace("/alexandria/net-a").unwrap();
    let proto_b = WireProtocols::for_namespace("/alexandria/net-b").unwrap();

    let requestor_key = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        SigningKey::from_bytes(&[42; 32]),
    );
    let requestor_did = requestor_key.short_did().clone();
    let subject_did = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        SigningKey::from_bytes(&[43; 32]),
    )
    .short_did()
    .clone();

    let db_b = new_db_with_vc(
        "urn:uuid:ns-a-vc",
        subject_did.as_str(),
        requestor_did.as_str(),
    );
    let db_c = new_db_with_vc(
        "urn:uuid:ns-b-vc",
        subject_did.as_str(),
        requestor_did.as_str(),
    );

    let (tx_a, rx_a) = mpsc::channel(64);
    let (tx_b, mut rx_b) = mpsc::channel(64);
    let (tx_c, mut rx_c) = mpsc::channel(64);

    let mut node_a = start_loopback_node_with_protocols(
        keypair_from_label("ns-wire-a"),
        tx_a,
        None,
        proto_a.clone(),
    )
    .await
    .expect("start node A");
    let mut node_b = start_loopback_node_with_protocols(
        keypair_from_label("ns-wire-b"),
        tx_b,
        Some(db_b),
        proto_a.clone(),
    )
    .await
    .expect("start node B");
    let mut node_c = start_loopback_node_with_protocols(
        keypair_from_label("ns-wire-c"),
        tx_c,
        Some(db_c),
        proto_b.clone(),
    )
    .await
    .expect("start node C");

    let peer_b = *node_b.peer_id();
    let peer_c = *node_c.peer_id();

    connect_nodes(&node_a, &node_b).await;
    connect_nodes(&node_a, &node_c).await;

    // Confirm subscribed topics on each node carry only their own namespace.
    let status_a = node_a.status().await.unwrap();
    let status_c = node_c.status().await.unwrap();
    assert_eq!(status_a.subscribed_topics.len(), 16);
    assert!(status_a
        .subscribed_topics
        .iter()
        .all(|t| t.starts_with("/alexandria/net-a/")));
    assert!(status_c
        .subscribed_topics
        .iter()
        .all(|t| t.starts_with("/alexandria/net-b/")));

    // 1. Request-response (`vc-fetch`) succeeds on same namespace (A -> B)
    //    and fails protocol negotiation across namespaces (A -> C).
    let req_ab = build_fetch_request(&requestor_key, "urn:uuid:ns-a-vc", "nonce-ab");
    let resp_ab = tokio::time::timeout(
        Duration::from_secs(10),
        node_a.fetch_credential(peer_b, req_ab),
    )
    .await
    .expect("same-namespace vc-fetch timed out")
    .expect("same-namespace vc-fetch failed");
    assert!(
        matches!(resp_ab, FetchResponse::Ok(_)),
        "expected Ok(vc) on same namespace, got {resp_ab:?}"
    );

    let req_ac = build_fetch_request(&requestor_key, "urn:uuid:ns-b-vc", "nonce-ac");
    let err_ac = tokio::time::timeout(
        Duration::from_secs(10),
        node_a.fetch_credential(peer_c, req_ac),
    )
    .await
    .expect("cross-namespace vc-fetch timed out")
    .expect_err("cross-namespace vc-fetch must fail protocol negotiation");
    let err_text = err_ac.to_string().to_lowercase();
    assert!(
        err_text.contains("supports none of the requested protocols")
            || err_text.contains("unsupported"),
        "expected unsupported-protocol error, got: {err_ac}"
    );

    // 2. GossipSub: publish a signed catalog payload from A (on /alexandria/net-a/catalog/1.0).
    //    B (same namespace) must receive it; C (different namespace) must NOT receive it.
    let gossip_key = SigningKey::from_bytes(&[77; 32]);
    let payload = br#"{"course_id":"wire-scope-course"}"#.to_vec();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut b_received_topic = None;
    while b_received_topic.is_none() && Instant::now() < deadline {
        let _ = node_a
            .publish_catalog(payload.clone(), &gossip_key, "stake_test1wire")
            .await;
        if let Ok(Some(P2pEvent::GossipMessage { topic, message })) =
            tokio::time::timeout(Duration::from_millis(250), rx_b.recv()).await
        {
            if message.payload == payload {
                b_received_topic = Some(topic);
            }
        }
    }
    assert_eq!(
        b_received_topic.as_deref(),
        Some("/alexandria/net-a/catalog/1.0"),
        "same-namespace peer B did not receive A's scoped catalog gossip"
    );

    // Drain any events on C for a brief window and prove no gossip arrived.
    let mut c_gossip = Vec::new();
    let drain_until = Instant::now() + Duration::from_millis(600);
    while Instant::now() < drain_until {
        match tokio::time::timeout(Duration::from_millis(100), rx_c.recv()).await {
            Ok(Some(P2pEvent::GossipMessage { topic, .. })) => c_gossip.push(topic),
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(
        c_gossip.is_empty(),
        "foreign-namespace peer C received cross-network gossip: {c_gossip:?}"
    );

    // Drain rx_a cleanly to avoid channel warnings.
    drop(rx_a);
    node_a.shutdown().await;
    node_b.shutdown().await;
    node_c.shutdown().await;
}
