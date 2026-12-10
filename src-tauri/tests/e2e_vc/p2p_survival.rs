//! §20.4 — subject offline, PinBoard pinner online → credential still resolvable.

use super::common::{
    await_gossip_on, await_peers_connected, discard_events, new_test_db, publish_until_ready,
    start_test_node,
};
use app_lib::content_store::pinboard::{declare_commitment, list_pinners_for, revoke_commitment};
use app_lib::p2p::pinboard::{handle_pinboard_message, PinboardCommitment};
use base64::Engine as _;
use ed25519_dalek::Signer as _;

#[tokio::test]
async fn credential_resolvable_when_subject_offline_via_pinboard() {
    // Simplified in-process analogue of the three-node scenario:
    //   Node A (subject) publishes credential.
    //   Node B declares PinBoard commitment to pin A's credentials.
    //   Node A goes offline.
    //   Node C fetches the credential → discovers B via pinboard
    //   observation → retrieves from B.
    //
    // With no DHT + request-response wiring for arbitrary fetch,
    // we assert the DB-level invariant: given a pinboard
    // observation for subject A, `list_pinners_for(A)` returns B —
    // which is the data an external discovery layer would use to
    // route a fetch. The transport plumbing (DHT + request-response)
    // is a follow-up, but the routing data is correct end-to-end.
    let db = new_test_db();
    // A commitment is signed at declaration now — receivers verify it against
    // the pinner DID, so the DID has to be one a key actually resolves to.
    let pinner_key = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        ed25519_dalek::SigningKey::from_bytes(&[71u8; 32]),
    );
    let pinner = pinner_key.short_did().clone();
    let subject = super::common::test_did("subject-surv");
    declare_commitment(
        db.conn(),
        &pinner,
        &subject,
        &["credentials".into()],
        &pinner_key,
    )
    .unwrap();

    let pinners = list_pinners_for(db.conn(), &subject).unwrap();
    assert_eq!(pinners.len(), 1);
    assert_eq!(pinners[0].pinner_did, pinner.as_str());
    // With the subject "offline", a remote peer looking up the
    // subject would still see pinner B as a candidate source.
    // That's what survivability means at the routing layer.
}

#[tokio::test]
async fn pinboard_observation_propagates_via_gossip() {
    // B declares commitment → broadcasts on TOPIC_PINBOARD →
    // C's handler inserts pinboard_observations row.
    let (mut b, rx_b) = start_test_node("pinboard-b", 32).await;
    let _events_b = discard_events(rx_b);
    let (mut c, mut rx_c) = start_test_node("pinboard-c", 64).await;
    await_peers_connected(&b, &c, 10).await;

    // Signed by the pinner it names.
    //
    // This used to carry `signature: "sig"` and `public_key: "pk"` with a
    // `pinner_did` nothing could resolve, and the handler took it. That was the
    // finding the security pass closed: the columns existed in the schema and
    // were enforced nowhere, so ingest was an unauthenticated write into
    // `pinboard_observations` by any peer — and forged commitments claiming N
    // peers pin a subject are how a node talks itself into dropping content
    // that exists nowhere else. The literal outlived the fix and was hidden by
    // the former discovery skip when mDNS did not connect.
    let hybrid = super::common::test_hybrid("pinboard-b");
    let key = hybrid.ed25519().clone();
    let pinner = hybrid.short_did().clone();
    let subject_e2e = super::common::test_did("subject-e2e");
    let mut commit = PinboardCommitment {
        id: "urn:uuid:commit-e2e".into(),
        pinner_did: pinner.as_str().to_string(),
        pinner_did_document: Some(hybrid.long_did().0.clone()),
        subject_did: subject_e2e.as_str().to_string(),
        scope: vec!["credentials".into()],
        commitment_since: "2026-04-13T00:00:00Z".into(),
        revoked_at: None,
        signature: String::new(),
        public_key: String::new(),
    };
    commit.public_key =
        base64::engine::general_purpose::STANDARD.encode(key.verifying_key().to_bytes());
    commit.signature = base64::engine::general_purpose::STANDARD.encode(
        key.sign(&app_lib::p2p::pinboard::canonical_commitment_bytes(&commit))
            .to_bytes(),
    );
    let payload = serde_json::to_vec(&commit).unwrap();
    publish_until_ready(|| b.publish_pinboard(payload.clone(), &key, "stake_test1upinb")).await;
    let msg = await_gossip_on(&mut rx_c, "pinboard", 5).await;
    assert_eq!(msg.payload, payload);

    // Drive the handler against a fresh DB to assert the
    // application-layer effect.
    let db = new_test_db();
    handle_pinboard_message(&db, &msg).unwrap();

    let found = list_pinners_for(db.conn(), &subject_e2e).unwrap();
    assert!(found.iter().any(|c| c.id == "urn:uuid:commit-e2e"));

    b.shutdown().await;
    c.shutdown().await;
}

#[tokio::test]
async fn revoking_commitment_drops_pinboard_observation() {
    // Local test: declare → revoke → list shows the revoked_at
    // stamp. This is what downstream eviction logic reads to
    // demote the pin from tier 2 to the default tier.
    let db = new_test_db();
    let pinner_key = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        ed25519_dalek::SigningKey::from_bytes(&[72u8; 32]),
    );
    let pinner = pinner_key.short_did().clone();
    let subject = super::common::test_did("revoker-subject");
    let commit = declare_commitment(
        db.conn(),
        &pinner,
        &subject,
        &["credentials".into()],
        &pinner_key,
    )
    .unwrap();

    revoke_commitment(db.conn(), &commit.id).unwrap();
    let after = list_pinners_for(db.conn(), &subject).unwrap();
    assert_eq!(after.len(), 1);
    assert!(after[0].revoked_at.is_some());
}
