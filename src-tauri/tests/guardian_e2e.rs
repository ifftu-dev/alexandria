//! Guardian-link end-to-end tests.
//!
//! Models real people on separate devices — a minor learner ("child") and
//! one or two independently linked adults ("adult_a", "adult_b") — with REAL
//! cryptography end to end: freshly generated wallets, real `did:key`
//! derivation, real Ed25519-signed guardianship `RoleCredential`s issued
//! through the production `credentials::issue` pipeline, and real signature
//! verification inside the child's `handle_guardian_request`.
//!
//! Drives the production `/alexandria/guardian/1.0` protocol handler directly
//! (transport is a transparent carrier for these sealed payloads):
//!
//!   1. Single-adult lifecycle: gated minor → invite → link (no backfill) →
//!      activation → sanitized push → pull → replayed invite refused → revoke
//!      re-gates minor (leaves adult ward active).
//!   2. Tampered guardianship VC never activates the child.
//!   3. Two-adult privacy & lifecycle scenario:
//!      - Pre-link history never backfilled on `Link` or `ActivityPull`.
//!      - Distinguishable private answers, notes, goals, retries, practice
//!        attempts, and saved questions absent from both sealed payloads and
//!        recipient stores.
//!      - Per-attempt assessment disclosure locked per recipient before first
//!        answer (immutable after lock).
//!      - Selective one-time `ShareItem` delivered to `adult_a` only with zero
//!        trace on `adult_b`.
//!      - Offline queue authorization recheck: hold while uncertain, idempotent
//!        retry yields one visible item, offline revocation of one adult
//!        discards their pending copy while preserving the other's delivery.
//!      - Per-recipient pause (reason stays strictly private, pull blocked for
//!        paused adult only) and resume (never backfills paused interval).
//!      - Legacy full-row `guardian_activity_rows` filtered on read.

use app_lib::credentials::{self, IssueCredentialRequest};
use app_lib::crypto::guardian as invite_codec;
use app_lib::crypto::wallet;
use app_lib::db::Database;
use app_lib::domain::vc::{Claim, CredentialType, RoleClaim};
use app_lib::p2p::guardian::{
    apply_activity_payload, build_recipient_payload, confirm_outbox_auth_authorized,
    create_one_time_share_at, enqueue_recipient_activity, evaluate_outbox_delivery_auth,
    handle_guardian_request, list_activity_items, list_outbox, list_shares,
    lock_assessment_disclosure, mark_outbox_auth_uncertain, open, pause_link_at,
    pending_outbox_ids_for_link, prepare_confirmed_delivery, prepare_outbox_request,
    preview_pause_notice, read_sanitized_child_activity, record_invite,
    record_outbox_delivery_result, record_outbox_transport_error, resume_link_at,
    revoke_local_link, seal, AssessmentDisclosureInput, DeliveryAuthCheck, GuardianActivityPayload,
    GuardianRequest, GuardianResponse, OneTimeShareInput, RecipientAccessCheck,
};

use ed25519_dalek::SigningKey;
use rusqlite::Connection;

const PARENT_PEER: &str = "12D3KooWParentDevice";
const ADULT_A_PEER: &str = "12D3KooWAdultADevice";
const ADULT_B_PEER: &str = "12D3KooWAdultBDevice";
const CHILD_PEER: &str = "12D3KooWChildDevice";

struct Person {
    db: Database,
    wallet: wallet::Wallet,
    signing_key: SigningKey,
    hybrid_key: alexandria_verify::vc::sign::HybridSigningKey,
    did: String,
    stake: String,
}

/// Stand up one person's device: fresh wallet, migrated DB, identity
/// row, cached DID — the state `create_profile` + unlock leave behind.
fn person(role: &str, name: &str, birthdate: Option<&str>, activation: &str) -> Person {
    let w = wallet::generate_wallet().expect("generate wallet");
    let signing_key = SigningKey::from_bytes(&w.signing_key.to_bytes());
    let hybrid_key = w.hybrid_signing_key();
    let did = w.did.as_str().to_string();

    let db = Database::open_in_memory().expect("in-memory db");
    db.run_migrations().expect("migrations");
    app_lib::crypto::key_registry::store_did_document(db.conn(), w.did_long.as_str())
        .expect("store did document");
    db.conn()
        .execute(
            "INSERT INTO local_identity \
             (id, stake_address, payment_address, display_name, account_roles, birthdate, activation_state) \
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                w.stake_address,
                w.payment_address,
                name,
                if role == "learner" {
                    "[\"learner\"]".to_string()
                } else {
                    format!("[\"learner\",\"{role}\"]")
                },
                birthdate,
                activation
            ],
        )
        .expect("seed identity");
    db.conn()
        .execute(
            "INSERT INTO app_settings (key, value, scope, updated_at) \
             VALUES ('identity.local_did', ?1, 'device', datetime('now'))",
            rusqlite::params![did],
        )
        .expect("cache DID");

    Person {
        db,
        stake: w.stake_address.clone(),
        wallet: w,
        signing_key,
        hybrid_key,
        did,
    }
}

fn activation_state(conn: &Connection) -> String {
    conn.query_row(
        "SELECT activation_state FROM local_identity WHERE id = 1",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// Child generates an invite exactly as `guardian_create_invite` does:
/// fresh shared key, encoded code, hash recorded as pending.
fn child_makes_invite(child: &Person) -> (String, invite_codec::GuardianInvite) {
    let shared_key = app_lib::crypto::pairing::generate_shared_key();
    let invite = invite_codec::GuardianInvite {
        child_did: child.did.clone(),
        child_stake_address: child.stake.clone(),
        child_peer_id: CHILD_PEER.into(),
        addresses: vec!["/ip4/192.168.1.10/tcp/4001".into()],
        shared_key,
        display_name: Some("learner-person".into()),
    };
    let code = invite_codec::encode(&invite).expect("encode invite");
    record_invite(child.db.conn(), &code, &shared_key, 3600).expect("record pending invite");
    (code, invite)
}

/// Parent-side accept: issue the real guardianship VC and build the
/// `Link` request `guardian_accept_invite` would send.
fn parent_builds_link(
    parent: &Person,
    display_name: &str,
    invite: &invite_codec::GuardianInvite,
    code: &str,
    link_id: &str,
) -> GuardianRequest {
    let parent_did = app_lib::credentials::Issuer::from_wallet(&parent.wallet);
    let req = IssueCredentialRequest {
        credential_type: CredentialType::RoleCredential,
        subject: app_lib::crypto::did::Did(invite.child_did.clone()),
        claim: Claim::Role(RoleClaim {
            role: "guardian".into(),
            scope: Some(parent.did.clone()),
        }),
        evidence_refs: vec![],
        expiration_date: None,
        supersedes: None,
        integrity_session_id: None,
        integrity_policy: None,
    };
    let now = chrono::Utc::now().to_rfc3339();
    let vc = credentials::issue(parent.db.conn(), &parent_did, &req, &now)
        .expect("parent issues guardianship VC");
    let vc_json = serde_json::to_string(&vc).expect("serialize VC");

    parent
        .db
        .conn()
        .execute(
            "INSERT INTO guardian_links \
             (id, side, peer_did, peer_stake_address, peer_peer_id, shared_key, status, \
              invite_code_hash, peer_display_name) \
             VALUES (?1, 'guardian', ?2, ?3, ?4, ?5, 'pending', ?6, ?7)",
            rusqlite::params![
                link_id,
                invite.child_did,
                invite.child_stake_address,
                CHILD_PEER,
                &invite.shared_key[..],
                invite_codec::code_hash(code),
                invite.display_name
            ],
        )
        .expect("parent stores pending link");

    GuardianRequest::Link {
        code_hash: invite_codec::code_hash(code),
        link_id: link_id.into(),
        guardian_did: parent.did.clone(),
        guardian_stake_address: parent.stake.clone(),
        guardian_display_name: Some(display_name.into()),
        guardian_vc_json: vc_json,
    }
}

/// Link one adult to an existing child using real Ed25519 credentials.
fn link_adult_to_child(
    child: &Person,
    adult: &Person,
    adult_name: &str,
    adult_peer: &str,
    link_id: &str,
    expected_birthdate: &str,
) -> [u8; 32] {
    let (code, invite) = child_makes_invite(child);
    let link_req = parent_builds_link(adult, adult_name, &invite, &code, link_id);

    let resp = handle_guardian_request(child.db.conn(), adult_peer, &link_req);
    assert!(
        matches!(resp, GuardianResponse::Acknowledged { .. }),
        "adult offer must wait for the learner"
    );
    let pull = GuardianRequest::ActivityPull {
        link_id: link_id.into(),
        sealed_marker: seal(&invite.shared_key, &format!("pull:{link_id}")).unwrap(),
    };
    assert!(matches!(
        handle_guardian_request(child.db.conn(), adult_peer, &pull),
        GuardianResponse::Unauthorized
    ));
    let offers = app_lib::p2p::guardian::pending_offers(child.db.conn()).unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].adult_name, adult_name);
    assert_eq!(offers[0].adult_did, adult.did);
    app_lib::p2p::guardian::decide_offer(child.db.conn(), &offers[0].id, true).unwrap();
    let resp = handle_guardian_request(child.db.conn(), adult_peer, &link_req);
    let wire = serde_json::to_value(&resp).expect("wire response");
    assert!(
        !wire.to_string().contains("notification"),
        "the inbox stays device-local"
    );
    let GuardianResponse::Linked {
        sealed_snapshot,
        notification,
    } = resp
    else {
        panic!("expected Linked, got {resp:?}");
    };
    assert!(notification.is_some());

    let snapshot: GuardianActivityPayload =
        open(&invite.shared_key, &sealed_snapshot).expect("adult opens initial payload");
    assert_eq!(snapshot.child_did, child.did);
    assert_eq!(snapshot.birthdate.as_deref(), Some(expected_birthdate));
    assert!(
        snapshot.items.is_empty(),
        "initial Link response must never backfill historical records"
    );

    adult
        .db
        .conn()
        .execute(
            "UPDATE guardian_links SET status = 'active' WHERE id = ?1",
            rusqlite::params![link_id],
        )
        .unwrap();
    apply_activity_payload(adult.db.conn(), link_id, &snapshot)
        .expect("adult applies initial metadata");

    invite.shared_key
}

#[test]
fn pending_and_confirmed_decisions_survive_reopen_and_a_lost_completion_reply() {
    use app_lib::p2p::guardian::{decide_offer, pending_offers};
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let adult = person("parent", "Sam", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let offer = parent_builds_link(&adult, "Sam", &invite, &code, "restart");
    let exchange = |db: &Database| handle_guardian_request(db.conn(), ADULT_A_PEER, &offer);
    assert!(matches!(
        exchange(&child.db),
        GuardianResponse::Acknowledged { .. }
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("learner.db");
    child
        .db
        .conn()
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    {
        let db = Database::open(&path).unwrap();
        db.run_migrations().unwrap();
        let offers = pending_offers(db.conn()).unwrap();
        assert_eq!(offers[0].adult_name, "Sam");
        decide_offer(db.conn(), &offers[0].id, true).unwrap();
        assert_eq!(activation_state(db.conn()), "pending_guardian");
    }
    let db = Database::open(&path).unwrap();
    assert!(matches!(exchange(&db), GuardianResponse::Linked { .. }));
    let boundary = || {
        db.conn()
            .query_row(
                "SELECT linked_from,boundary_items FROM guardian_links WHERE id='restart'",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .unwrap()
    };
    let original = boundary();
    assert!(matches!(
        exchange(&db),
        GuardianResponse::Linked {
            notification: None,
            ..
        }
    ));
    assert_eq!(boundary(), original);
    assert_eq!(activation_state(db.conn()), "active");
}

#[test]
fn denied_and_expired_named_offers_cannot_activate_the_learner() {
    let child = person("learner", "Child", Some("2014-08-20"), "pending_guardian");
    let adult = person("parent", "Adult", Some("1990-01-01"), "active");
    for (link_id, expire) in [("denied", false), ("expired", true)] {
        let (code, invite) = child_makes_invite(&child);
        let request = parent_builds_link(&adult, "Adult", &invite, &code, link_id);
        let exchange = || handle_guardian_request(child.db.conn(), "adult-peer", &request);
        assert!(matches!(exchange(), GuardianResponse::Acknowledged { .. }));
        let offer = app_lib::p2p::guardian::pending_offers(child.db.conn())
            .unwrap()
            .remove(0);
        assert!(matches!(exchange(), GuardianResponse::Acknowledged { .. }));
        if expire {
            child
                .db
                .conn()
                .execute(
                    "UPDATE guardian_pending_invites SET expires_at=datetime('now','-1 second')",
                    [],
                )
                .unwrap();
            assert!(
                app_lib::p2p::guardian::decide_offer(child.db.conn(), &offer.id, true).is_err()
            );
        } else {
            app_lib::p2p::guardian::decide_offer(child.db.conn(), &offer.id, false).unwrap();
        }
        assert!(matches!(exchange(), GuardianResponse::Unauthorized));
        assert!(app_lib::p2p::guardian::pending_offers(child.db.conn())
            .unwrap()
            .is_empty());
        let state: String = child
            .db
            .conn()
            .query_row("SELECT activation_state FROM local_identity", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(state, "pending_guardian");
    }
}

/// The full happy path both single-adult tests build on. Returns the linked
/// pair plus the shared key.
fn establish_link(birthdate: &str) -> (Person, Person, [u8; 32], String) {
    let child = person(
        "learner",
        "learner-person",
        Some(birthdate),
        "pending_guardian",
    );
    let parent = person("parent", "parent-person", Some("1990-01-01"), "active");
    let link_id = "link-e2e-1".to_string();

    let key = link_adult_to_child(
        &child,
        &parent,
        "parent-person",
        PARENT_PEER,
        &link_id,
        birthdate,
    );
    let inbox = app_lib::notifications::list(child.db.conn(), None, false).unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].route.as_deref(), Some("/settings/guardian"));

    (child, parent, key, link_id)
}

#[test]
fn full_guardian_lifecycle_with_real_crypto() {
    // ── 1–4: gated minor → invite → link → activation ────────────
    let (child, parent, key, link_id) = establish_link("2012-03-15");

    assert_eq!(
        activation_state(child.db.conn()),
        "active",
        "child must activate the moment the guardian VC verifies"
    );

    let (issuer, ctype): (String, String) = child
        .db
        .conn()
        .query_row(
            "SELECT issuer_did, credential_type FROM credentials WHERE subject_did = ?1",
            rusqlite::params![child.did],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("guardianship VC stored on child");
    assert_eq!(issuer, parent.did);
    assert_eq!(ctype, "RoleCredential");

    let (side, status): (String, String) = child
        .db
        .conn()
        .query_row(
            "SELECT side, status FROM guardian_links WHERE id = ?1",
            rusqlite::params![link_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((side.as_str(), status.as_str()), ("ward", "active"));

    // ── 5: child learns; sanitized activity pushes to the parent ─
    child
        .db
        .conn()
        .execute(
            "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Algebra I', 'stake_teacher')",
            [],
        )
        .unwrap();
    child
        .db
        .conn()
        .execute(
            "INSERT INTO enrollments (id, course_id, status) VALUES ('en1', 'c1', 'active')",
            [],
        )
        .unwrap();
    child
        .db
        .conn()
        .execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Ch', 0)",
            [],
        )
        .unwrap();
    child
        .db
        .conn()
        .execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
             VALUES ('el1', 'ch1', 'Lesson 1', 'text', 0)",
            [],
        )
        .unwrap();
    child
        .db
        .conn()
        .execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent) \
             VALUES ('p1', 'en1', 'el1', 'completed', 0.9, 300)",
            [],
        )
        .unwrap();

    let push = GuardianRequest::ActivityPush {
        link_id: link_id.clone(),
        sealed: seal(
            &key,
            &build_recipient_payload(child.db.conn(), &link_id).expect("child builds payload"),
        )
        .expect("child seals"),
    };
    let resp = handle_guardian_request(parent.db.conn(), CHILD_PEER, &push);
    let GuardianResponse::Merged { rows } = resp else {
        panic!("expected Merged, got {resp:?}");
    };
    assert!(
        rows >= 3,
        "enrollment + progress + course items merged, got {rows}"
    );

    let progress = read_sanitized_child_activity(parent.db.conn(), &link_id, "element_progress")
        .expect("progress read");
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0]["status"], "completed");
    assert_eq!(progress[0]["score"], 0.9);

    let courses =
        read_sanitized_child_activity(parent.db.conn(), &link_id, "courses").expect("courses read");
    assert_eq!(courses.len(), 1);
    assert_eq!(courses[0]["title"], "Algebra I");

    // ── 6: parent pulls on demand; child serves a sealed payload ─
    let pull = GuardianRequest::ActivityPull {
        link_id: link_id.clone(),
        sealed_marker: seal(&key, &format!("pull:{link_id}")).unwrap(),
    };
    let resp = handle_guardian_request(child.db.conn(), PARENT_PEER, &pull);
    let GuardianResponse::Sealed { sealed } = resp else {
        panic!("expected Sealed, got {resp:?}");
    };
    let pulled: GuardianActivityPayload = open(&key, &sealed).expect("parent opens pull");
    let progress_count = pulled
        .items
        .iter()
        .filter(|i| i.item_kind == "progress")
        .count();
    assert_eq!(progress_count, 1, "pull carries the child's progress");

    // ── 7: a second guardian replaying the same invite is refused ─
    let mallory = person("parent", "mallory", Some("1990-01-01"), "active");
    let replay_invite = invite_codec::GuardianInvite {
        child_did: child.did.clone(),
        child_stake_address: child.stake.clone(),
        child_peer_id: CHILD_PEER.into(),
        addresses: vec![],
        shared_key: key,
        display_name: None,
    };
    let replay_code = invite_codec::encode(&replay_invite).unwrap();
    let replay = parent_builds_link(
        &mallory,
        "mallory",
        &replay_invite,
        &replay_code,
        "link-mallory",
    );
    let resp = handle_guardian_request(child.db.conn(), "12D3KooWMallory", &replay);
    assert!(
        matches!(resp, GuardianResponse::Unauthorized),
        "replayed/unknown invite must be refused, got {resp:?}"
    );

    // ── 8: guardian revokes → still-minor child re-gates ─────────
    let revoke = GuardianRequest::Revoke {
        link_id: link_id.clone(),
        sealed_marker: seal(&key, &format!("revoke:{link_id}")).unwrap(),
    };
    let resp = handle_guardian_request(child.db.conn(), PARENT_PEER, &revoke);
    assert!(matches!(resp, GuardianResponse::Merged { .. }));
    assert_eq!(
        activation_state(child.db.conn()),
        "pending_guardian",
        "revoking a still-minor ward must re-gate the profile"
    );
}

#[test]
fn tampered_guardian_vc_never_activates_the_child() {
    let child = person("learner", "child", Some("2012-03-15"), "pending_guardian");
    let parent = person("parent", "parent", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let link_req = parent_builds_link(&parent, "parent", &invite, &code, "link-tampered");

    let GuardianRequest::Link {
        code_hash,
        link_id,
        guardian_did,
        guardian_stake_address,
        guardian_display_name,
        guardian_vc_json,
    } = link_req
    else {
        unreachable!()
    };
    let tampered_json = guardian_vc_json.replace(&child.did, "did:key:zMalloryKid");
    assert_ne!(tampered_json, guardian_vc_json, "tamper must change bytes");
    let tampered = GuardianRequest::Link {
        code_hash,
        link_id,
        guardian_did,
        guardian_stake_address,
        guardian_display_name,
        guardian_vc_json: tampered_json,
    };

    let resp = handle_guardian_request(child.db.conn(), PARENT_PEER, &tampered);
    assert!(
        matches!(resp, GuardianResponse::Error(_)),
        "tampered VC must be rejected, got {resp:?}"
    );
    assert_eq!(
        activation_state(child.db.conn()),
        "pending_guardian",
        "child must stay gated after a tampered link attempt"
    );
}

#[test]
fn adult_ward_survives_guardian_revoke() {
    let (child, _parent, key, link_id) = establish_link("2000-01-01");
    assert_eq!(activation_state(child.db.conn()), "active");

    let revoke = GuardianRequest::Revoke {
        link_id: link_id.clone(),
        sealed_marker: seal(&key, &format!("revoke:{link_id}")).unwrap(),
    };
    let resp = handle_guardian_request(child.db.conn(), PARENT_PEER, &revoke);
    assert!(matches!(resp, GuardianResponse::Merged { .. }));
    assert_eq!(
        activation_state(child.db.conn()),
        "active",
        "an adult ward keeps their active profile after unlink"
    );
}

#[test]
fn two_adult_privacy_lifecycle_push_pull_queue_retry_pause_resume_and_selective_share() {
    let child = person("learner", "Mira", Some("2016-05-10"), "pending_guardian");
    let adult_a = person("parent", "Adult A", Some("1990-01-01"), "active");
    let adult_b = person("parent", "Adult B", Some("1990-01-01"), "active");

    // ── Pre-link history (must NEVER be backfilled to either adult) ──
    child
        .db
        .conn()
        .execute_batch(
            "INSERT INTO courses (id, title, author_address, updated_at)
             VALUES ('c-pre', 'PRE_LINK_SECRET_HISTORY', 'stake_t', '2025-01-01T00:00:00Z');
             INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at)
             VALUES ('en-pre', 'c-pre', 'active', '2025-01-01T00:00:00Z', '2025-01-01T00:00:00Z');
             INSERT INTO course_chapters (id, course_id, title, position)
             VALUES ('ch-pre', 'c-pre', 'Pre Ch', 0);
             INSERT INTO course_elements (id, chapter_id, title, element_type, position)
             VALUES ('el-pre', 'ch-pre', 'PRE_LINK_LESSON', 'text', 0);
             INSERT INTO element_progress (id, enrollment_id, element_id, status, score, completed_at, updated_at)
             VALUES ('p-pre', 'en-pre', 'el-pre', 'completed', 0.9, '2025-01-01T00:05:00Z', '2025-01-01T00:05:00Z');",
        )
        .unwrap();

    // Independently link Adult A and Adult B with real Ed25519 credentials.
    let key_a = link_adult_to_child(
        &child,
        &adult_a,
        "Adult A",
        ADULT_A_PEER,
        "link-adult-a",
        "2016-05-10",
    );
    let key_b = link_adult_to_child(
        &child,
        &adult_b,
        "Adult B",
        ADULT_B_PEER,
        "link-adult-b",
        "2016-05-10",
    );
    assert_eq!(activation_state(child.db.conn()), "active");

    // Pin deterministic linked_from watermarks for timeline assertions.
    child
        .db
        .conn()
        .execute(
            "UPDATE guardian_links SET linked_from = '2026-06-01T00:00:00Z' \
             WHERE id IN ('link-adult-a', 'link-adult-b')",
            [],
        )
        .unwrap();

    // Immediate ActivityPull right after linking must NOT backfill pre-link history.
    for (link_id, key, peer) in [
        ("link-adult-a", key_a, ADULT_A_PEER),
        ("link-adult-b", key_b, ADULT_B_PEER),
    ] {
        let resp = handle_guardian_request(
            child.db.conn(),
            peer,
            &GuardianRequest::ActivityPull {
                link_id: link_id.into(),
                sealed_marker: seal(&key, &format!("pull:{link_id}")).unwrap(),
            },
        );
        let GuardianResponse::Sealed { sealed } = resp else {
            panic!("expected Sealed, got {resp:?}");
        };
        let pulled: GuardianActivityPayload = open(&key, &sealed).unwrap();
        assert!(
            pulled.items.is_empty(),
            "ActivityPull for {link_id} must not backfill pre-link history"
        );
    }

    // ── Seed post-link learning + distinguishable private records ────
    child
        .db
        .conn()
        .execute_batch(
            "INSERT INTO courses (id, title, author_address, updated_at)
             VALUES ('c-frac', 'Everyday Fractions', 'stake_t', '2026-06-02T09:00:00Z');
             INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at)
             VALUES ('en-frac', 'c-frac', 'active', '2026-06-02T09:00:00Z', '2026-06-02T09:00:00Z');
             INSERT INTO course_chapters (id, course_id, title, position)
             VALUES ('ch-frac', 'c-frac', 'Halves and Thirds', 0);
             INSERT INTO course_elements (id, chapter_id, title, element_type, position)
             VALUES ('el-halves', 'ch-frac', 'Comparing Halves', 'quiz', 0),
                    ('el-retry', 'ch-frac', 'PRIVATE_RETRY_ELEMENT', 'quiz', 1),
                    ('el-paused', 'ch-frac', 'PAUSED_INTERVAL_LESSON', 'text', 2),
                    ('el-after', 'ch-frac', 'POST_RESUME_LESSON', 'text', 3);
             INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent, completed_at, updated_at)
             VALUES ('p-retry', 'en-frac', 'el-retry', 'in_progress', 0.25, 60, NULL, '2026-06-02T09:20:00Z');
             INSERT INTO notes (id, source_course_id, element_id, body, heading, versions, filed_at, created_at, updated_at)
             VALUES ('note-priv', 'c-frac', 'el-halves', 'PRIVATE_LESSON_NOTE_991', '', '{}', '2026', '2026', '2026-06-02T09:25:00Z');
             INSERT INTO family_goals (id, child_key, title, authorship, proposed_by, learner_accepted, guardian_accepted, is_private)
             VALUES ('goal-priv', 'self', 'PRIVATE_PERSONAL_GOAL_992', 'learner_personal', 'learner', 1, 0, 1);
             INSERT INTO learner_saved_questions (id, question_text, lesson_ref)
             VALUES ('sq-priv', 'PRIVATE_SAVED_QUESTION_993', 'el-halves');
             INSERT INTO question_banks (id, skill_id, label)
             VALUES ('bank-frac', 'fractions-compare', 'Fractions Comparison');",
        )
        .unwrap();

    // Lock per-attempt disclosures BEFORE first answers:
    // - `att-shared`: Adult A gets outcome_and_feedback; Adult B gets outcome_only.
    // - `att-practice`: practice attempt forced private (`none`).
    // - `sub-a-only`: disclosed ONLY to Adult A (`outcome_only`), not Adult B.
    lock_assessment_disclosure(
        child.db.conn(),
        "att-shared",
        false,
        &[
            AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-adult-a".into(),
                disclosure_scope: "outcome_and_feedback".into(),
                preview_summary: "Strong with halves; comparing thirds next".into(),
            },
            AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-adult-b".into(),
                disclosure_scope: "outcome_only".into(),
                preview_summary: "Score 3 of 5".into(),
            },
        ],
    )
    .unwrap();
    lock_assessment_disclosure(
        child.db.conn(),
        "att-practice",
        true,
        &[
            AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-adult-a".into(),
                disclosure_scope: "outcome_and_evidence".into(),
                preview_summary: "Must stay private".into(),
            },
            AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-adult-b".into(),
                disclosure_scope: "outcome_and_evidence".into(),
                preview_summary: "Must stay private".into(),
            },
        ],
    )
    .unwrap();
    // The course player locks a fresh attempt ID before the first answer.
    let quiz_answers = r#"{"answers":{"q1":"PRIVATE_SUB_ANS_998"},"result":{"detail":"PRIVATE_SUB_DETAIL_997","answers":[{"correct":true},{"correct":true},{"correct":true},{"correct":true},{"correct":false}]}}"#;
    let quiz_attempt = format!(r#"quiz:["en-frac","el-halves"]/{}"#, uuid::Uuid::new_v4());
    lock_assessment_disclosure(
        child.db.conn(),
        &quiz_attempt,
        false,
        &[AssessmentDisclosureInput {
            share_breakdown: true,
            link_id: "link-adult-a".into(),
            disclosure_scope: "outcome_and_evidence".into(),
            preview_summary: String::new(),
        }],
    )
    .unwrap();

    // Seed graded attempts & submissions containing distinguishable secret answers.
    child
        .db
        .conn()
        .execute_batch(
            "INSERT INTO assessment_attempts \
             (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, score, passed, \
              graded_at, draft_answers_json, submitted_answers_json) \
             VALUES ('att-shared', 'did:key:child', 'bank-frac', 'fractions-compare', 's1', '[\"q1\"]', '{}', 0.6, 0, \
                     '2026-06-02T10:00:00Z', '{\"q1\":\"PRIVATE_DRAFT_ANS_994\"}', '{\"q1\":\"PRIVATE_SUBMITTED_ANS_995\"}'), \
                    ('att-practice', 'did:key:child', 'bank-frac', 'fractions-compare', 's2', '[\"q2\"]', '{}', 0.4, 0, \
                     '2026-06-02T10:05:00Z', '{\"q2\":\"PRIVATE_PRACTICE_ANS_996\"}', '{\"q2\":\"PRIVATE_PRACTICE_ANS_996\"}');",
        )
        .unwrap();

    app_lib::enrollment::record_quiz_submission(
        &child.db,
        "en-frac".into(),
        "el-halves".into(),
        "quiz".into(),
        quiz_answers.into(),
        0.8,
        Some(quiz_attempt.clone()),
    )
    .unwrap();
    let retry = format!(r#"quiz:["en-frac","el-halves"]/{}"#, uuid::Uuid::new_v4());
    lock_assessment_disclosure(child.db.conn(), &retry, true, &[]).unwrap();
    // The course player persists the quiz response and then records completed progress.
    app_lib::enrollment::record_quiz_submission(
        &child.db,
        "en-frac".into(),
        "el-halves".into(),
        "quiz".into(),
        r#"{"answer":"PRIVATE_QUIZ_RETRY"}"#.into(),
        0.375,
        Some(retry),
    )
    .unwrap();
    let quiz_progress = app_lib::enrollment::update_progress(
        &child.db,
        "en-frac".into(),
        app_lib::domain::enrollment::UpdateProgressRequest {
            element_id: "el-halves".into(),
            status: "completed".into(),
            score: Some(0.375),
            time_spent: Some(42),
            integrity_session_id: None,
            integrity_score: None,
        },
    )
    .unwrap();

    // The learner's six-by-six drawing travels as the sealed summary.
    let fern_drawing = ["□□■□□□", "□■■□□□", "□□■■□□", "□□■□□□", "□□■□□□", "□□■□□□"].join("\n");
    // Selective one-time drawing share addressed ONLY to Adult A.
    let shares = create_one_time_share_at(
        child.db.conn(),
        &OneTimeShareInput {
            recipient_link_ids: vec!["link-adult-a".into()],
            item_kind: "drawing".into(),
            source_id: Some("draw-oak-leaf".into()),
            title: "Oak Leaf Drawing".into(),
            summary: fern_drawing.clone(),
            learner_words: Some("Let me try labelling the veins first".into()),
            help_style: Some("let_me_try_first".into()),
            attachment_cid: None,
        },
        "2026-06-02T10:15:00Z",
    )
    .unwrap();
    assert_eq!(shares.len(), 1);
    assert!(list_shares(child.db.conn(), Some("link-adult-b"))
        .unwrap()
        .is_empty());

    let lesson = app_lib::learner_notebook::work(child.db.conn(), Some(child.did.clone()))
        .unwrap()
        .into_iter()
        .find(|item| item.kind == "lesson" && item.id == "el-halves")
        .unwrap();
    let response = OneTimeShareInput {
        recipient_link_ids: vec!["link-adult-a".into()],
        item_kind: "activity_response".into(),
        source_id: Some(lesson.id),
        title: lesson.title,
        summary: "Come back later".into(),
        learner_words: Some("Tomorrow after lunch".into()),
        help_style: None,
        attachment_cid: None,
    };
    let preview =
        app_lib::p2p::guardian::preview_one_time_share(child.db.conn(), &response).unwrap();
    assert_eq!(preview.recipients.len(), 1);
    assert_eq!(preview.recipients[0].link_id, "link-adult-a");
    create_one_time_share_at(child.db.conn(), &response, "2026-06-02T10:16:00Z").unwrap();

    // ── Offline queue, uncertain hold, idempotent retry, and delivery ─
    enqueue_recipient_activity(child.db.conn(), "link-adult-a").unwrap();
    enqueue_recipient_activity(child.db.conn(), "link-adult-b").unwrap();

    // Hold Adult A while authorization is uncertain; nothing leaves for Adult A.
    mark_outbox_auth_uncertain(child.db.conn(), "link-adult-a").unwrap();
    let pending_a = pending_outbox_ids_for_link(child.db.conn(), "link-adult-a").unwrap();
    assert!(!pending_a.is_empty());
    for id in &pending_a {
        assert_eq!(
            evaluate_outbox_delivery_auth(child.db.conn(), id).unwrap(),
            DeliveryAuthCheck::HoldUncertain
        );
        assert!(prepare_outbox_request(child.db.conn(), id)
            .unwrap()
            .is_none());
    }

    // Confirm Adult A authorized, deliver every queued item, and retry the first item twice.
    confirm_outbox_auth_authorized(child.db.conn(), "link-adult-a").unwrap();
    let mut sealed_payloads_a = Vec::new();
    for (idx, id) in pending_a.iter().enumerate() {
        let (_, req) = prepare_outbox_request(child.db.conn(), id)
            .unwrap()
            .expect("Adult A item authorized");
        if let GuardianRequest::ActivityPush { sealed, .. } = &req {
            let opened: GuardianActivityPayload = open(&key_a, sealed).unwrap();
            sealed_payloads_a.push(serde_json::to_string(&opened).unwrap());
        }
        let resp = handle_guardian_request(adult_a.db.conn(), CHILD_PEER, &req);
        assert!(matches!(resp, GuardianResponse::Merged { .. }), "{resp:?}");
        if idx == 0 {
            // Simulate lost ack + retry: recipient must keep exactly one visible item.
            record_outbox_transport_error(child.db.conn(), id, "timeout").unwrap();
            let (_, retry_req) = prepare_outbox_request(child.db.conn(), id)
                .unwrap()
                .unwrap();
            let retry_resp = handle_guardian_request(adult_a.db.conn(), CHILD_PEER, &retry_req);
            assert!(
                matches!(retry_resp, GuardianResponse::Merged { rows: 0 }),
                "retry must deduplicate cleanly, got {retry_resp:?}"
            );
            record_outbox_delivery_result(child.db.conn(), id, &retry_resp).unwrap();
        } else {
            record_outbox_delivery_result(child.db.conn(), id, &resp).unwrap();
        }
    }

    // Deliver all queued items to Adult B and inspect every sealed payload.
    let pending_b = pending_outbox_ids_for_link(child.db.conn(), "link-adult-b").unwrap();
    let mut sealed_payloads_b = Vec::new();
    for id in &pending_b {
        let (_, req) = prepare_outbox_request(child.db.conn(), id)
            .unwrap()
            .expect("Adult B item authorized");
        if let GuardianRequest::ActivityPush { sealed, .. } = &req {
            let opened: GuardianActivityPayload = open(&key_b, sealed).unwrap();
            sealed_payloads_b.push(serde_json::to_string(&opened).unwrap());
        }
        let resp = handle_guardian_request(adult_b.db.conn(), CHILD_PEER, &req);
        assert!(matches!(resp, GuardianResponse::Merged { .. }), "{resp:?}");
        record_outbox_delivery_result(child.db.conn(), id, &resp).unwrap();
    }

    // Verify exact allowed content and absence of ALL private text on BOTH adults.
    let items_a = list_activity_items(adult_a.db.conn(), "link-adult-a").unwrap();
    let items_b = list_activity_items(adult_b.db.conn(), "link-adult-b").unwrap();
    let store_json_a = serde_json::to_string(&items_a).unwrap();
    let store_json_b = serde_json::to_string(&items_b).unwrap();
    let all_a = format!("{store_json_a} {}", sealed_payloads_a.join(" "));
    let all_b = format!("{store_json_b} {}", sealed_payloads_b.join(" "));

    let universal_secrets = [
        "PRE_LINK_SECRET_HISTORY",
        "PRE_LINK_LESSON",
        "PRIVATE_RETRY_ELEMENT",
        "p-retry",
        "PRIVATE_LESSON_NOTE_991",
        "PRIVATE_PERSONAL_GOAL_992",
        "PRIVATE_SAVED_QUESTION_993",
        "PRIVATE_DRAFT_ANS_994",
        "PRIVATE_SUBMITTED_ANS_995",
        "PRIVATE_PRACTICE_ANS_996",
        "att-practice",
        &quiz_progress.id,
        "PRIVATE_QUIZ_RETRY",
        "0.375",
        "PRIVATE_SUB_DETAIL_997",
        "PRIVATE_SUB_ANS_998",
        "answers_json",
        "submission_json",
        "draft_answers_json",
        "submitted_answers_json",
    ];
    for secret in universal_secrets {
        assert!(
            !all_a.contains(secret),
            "Adult A must never see private secret `{secret}`"
        );
        assert!(
            !all_b.contains(secret),
            "Adult B must never see private secret `{secret}`"
        );
    }

    // Adult A received their selective share, feedback-level assessment, and disclosed submission.
    assert!(items_a.iter().any(|i| i.item_kind == "share_item"
        && i.title == "Oak Leaf Drawing"
        && i.summary == fern_drawing
        && i.data["help_style"] == "let_me_try_first"
        && i.data["attachment_cid"].is_null()));
    assert!(items_a.iter().any(|i| i.item_kind == "assessment_outcome"
        && i.source_entity_id == "att-shared"
        && i.evidence_level == "feedback"));
    assert!(items_a.iter().any(|i| i.item_kind == "submission_outcome"
        && i.source_entity_id == quiz_attempt
        && i.data["graded_items"] == 5
        && i.data["full_credit_items"] == 4
        && i.data["score"] == 0.8));

    assert!(items_a.iter().any(|item| item.summary == "Come back later"
        && item.data["learner_words"] == "Tomorrow after lunch"
        && item.data["item_kind"] == "activity_response"));

    // Adult B received score-only assessment and ZERO trace of Adult A's share or submission.
    assert!(items_b.iter().any(|i| i.item_kind == "assessment_outcome"
        && i.source_entity_id == "att-shared"
        && i.evidence_level == "score_only"));
    for adult_a_only in [
        "Tomorrow after lunch",
        "Come back later",
        "Oak Leaf Drawing",
        "draw-oak-leaf",
        "□■■□□□",
        "Let me try labelling",
        quiz_attempt.as_str(),
        "Comparing Halves",
        "el-halves",
        "Strong with halves",
        "let_me_try_first",
    ] {
        assert!(
            !all_b.contains(adult_a_only),
            "Adult B must see zero trace of Adult A's exclusive item `{adult_a_only}`"
        );
    }

    // ── Pause Adult A (private reason never leaves) + paused interval + resume ──
    let preview = preview_pause_notice(child.db.conn(), "link-adult-a").unwrap();
    assert_eq!(preview.recipient_name, "Adult A");
    assert!(preview.reason_stays_private);

    pause_link_at(
        child.db.conn(),
        "link-adult-a",
        Some("PRIVATE_PAUSE_REASON_999"),
        "2026-06-05T10:00:00Z",
    )
    .unwrap();

    // Deliver neutral pause notice to Adult A.
    let notice_id = pending_outbox_ids_for_link(child.db.conn(), "link-adult-a")
        .unwrap()
        .into_iter()
        .next()
        .expect("pause notice queued");
    let (_, notice_req) = prepare_outbox_request(child.db.conn(), &notice_id)
        .unwrap()
        .unwrap();
    let notice_resp = handle_guardian_request(adult_a.db.conn(), CHILD_PEER, &notice_req);
    assert!(matches!(notice_resp, GuardianResponse::Acknowledged { .. }));
    record_outbox_delivery_result(child.db.conn(), &notice_id, &notice_resp).unwrap();

    let items_a_after_pause = list_activity_items(adult_a.db.conn(), "link-adult-a").unwrap();
    let pause_json = serde_json::to_string(&items_a_after_pause).unwrap();
    assert!(items_a_after_pause
        .iter()
        .any(|i| i.item_kind == "pause_notice"));
    assert!(
        !pause_json.contains("PRIVATE_PAUSE_REASON_999"),
        "private pause reason must stay strictly on the learner's device"
    );

    // Paused Adult A cannot pull; active Adult B can still pull.
    let pull_a_paused = handle_guardian_request(
        child.db.conn(),
        ADULT_A_PEER,
        &GuardianRequest::ActivityPull {
            link_id: "link-adult-a".into(),
            sealed_marker: seal(&key_a, &"pull:link-adult-a".to_string()).unwrap(),
        },
    );
    assert!(matches!(pull_a_paused, GuardianResponse::Unauthorized));

    let pull_b_active = handle_guardian_request(
        child.db.conn(),
        ADULT_B_PEER,
        &GuardianRequest::ActivityPull {
            link_id: "link-adult-b".into(),
            sealed_marker: seal(&key_b, &"pull:link-adult-b".to_string()).unwrap(),
        },
    );
    assert!(matches!(pull_b_active, GuardianResponse::Sealed { .. }));

    // Work done during Adult A's paused interval.
    child
        .db
        .conn()
        .execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, completed_at, updated_at) \
             VALUES ('p-paused', 'en-frac', 'el-paused', 'completed', 0.75, '2026-06-05T12:00:00Z', '2026-06-05T12:00:00Z')",
            [],
        )
        .unwrap();

    // Resume Adult A and do new work after resume.
    resume_link_at(child.db.conn(), "link-adult-a", "2026-06-05T12:00:00Z").unwrap();
    child
        .db
        .conn()
        .execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, completed_at, updated_at) \
             VALUES ('p-after', 'en-frac', 'el-after', 'completed', 0.95, '2026-06-05T12:00:00Z', '2026-06-05T12:00:00Z')",
            [],
        )
        .unwrap();

    // Pull as Adult A after resume: must include post-resume work and NEVER backfill paused interval.
    let pull_a_resumed = handle_guardian_request(
        child.db.conn(),
        ADULT_A_PEER,
        &GuardianRequest::ActivityPull {
            link_id: "link-adult-a".into(),
            sealed_marker: seal(&key_a, &"pull:link-adult-a".to_string()).unwrap(),
        },
    );
    let GuardianResponse::Sealed { sealed } = pull_a_resumed else {
        panic!("expected Sealed after resume, got {pull_a_resumed:?}");
    };
    let resumed_payload: GuardianActivityPayload = open(&key_a, &sealed).unwrap();
    let resumed_json = serde_json::to_string(&resumed_payload).unwrap();
    assert!(
        resumed_payload
            .items
            .iter()
            .any(|i| i.source_entity_id == "p-after"),
        "post-resume work must reach Adult A"
    );
    assert!(
        !resumed_json.contains("p-paused") && !resumed_json.contains("PAUSED_INTERVAL_LESSON"),
        "resume must NEVER backfill the paused interval: {resumed_json}"
    );

    enqueue_recipient_activity(child.db.conn(), "link-adult-a").unwrap();
    for id in pending_outbox_ids_for_link(child.db.conn(), "link-adult-a").unwrap() {
        let (_, req) = prepare_outbox_request(child.db.conn(), &id)
            .unwrap()
            .unwrap();
        let response = handle_guardian_request(adult_a.db.conn(), CHILD_PEER, &req);
        assert!(matches!(
            response,
            GuardianResponse::Acknowledged { .. } | GuardianResponse::Merged { .. }
        ));
        record_outbox_delivery_result(child.db.conn(), &id, &response).unwrap();
    }
    let resumed_items = list_activity_items(adult_a.db.conn(), "link-adult-a").unwrap();
    assert!(resumed_items
        .iter()
        .any(|item| item.title == "POST_RESUME_LESSON"));
    assert!(!resumed_items
        .iter()
        .any(|item| item.title == "PAUSED_INTERVAL_LESSON"));

    // ── Legacy full-row `guardian_activity_rows` filtered on read ────
    adult_b
        .db
        .conn()
        .execute(
            "INSERT INTO guardian_activity_rows (link_id, table_name, entity_id, payload_json, updated_at) \
             VALUES ('link-adult-b', 'element_submissions', 'legacy-sub', ?1, '2026-04-01T00:00:00Z'), \
                    ('link-adult-b', 'element_progress', 'legacy-retry', ?2, '2026-04-01T00:00:00Z')",
            rusqlite::params![
                r#"{"id":"legacy-sub","element_id":"el1","enrollment_id":"en1","score":0.7,"answers_json":"{\"q1\":\"LEGACY_RAW_ANSWER_999\"}","score_details_json":"{\"raw\":\"LEGACY_DETAIL\"}","created_at":"2026-04-01T00:00:00Z"}"#,
                r#"{"id":"legacy-retry","enrollment_id":"en1","element_id":"el2","status":"in_progress","score":0.1,"updated_at":"2026-04-01T00:00:00Z"}"#,
            ],
        )
        .unwrap();

    let legacy_subs =
        read_sanitized_child_activity(adult_b.db.conn(), "link-adult-b", "element_submissions")
            .unwrap();
    let legacy_subs_json = serde_json::to_string(&legacy_subs).unwrap();
    assert!(legacy_subs.is_empty(), "legacy scores have no audience");
    assert!(!legacy_subs_json.contains("LEGACY_RAW_ANSWER_999"));
    assert!(!legacy_subs_json.contains("LEGACY_DETAIL"));

    let legacy_prog =
        read_sanitized_child_activity(adult_b.db.conn(), "link-adult-b", "element_progress")
            .unwrap();
    assert!(
        !serde_json::to_string(&legacy_prog)
            .unwrap()
            .contains("legacy-retry"),
        "legacy in-progress retry must stay out of sanitized reads"
    );
}

#[test]
fn offline_revocation_of_one_adult_discards_their_queue_and_preserves_other_adults_delivery() {
    let child = person("learner", "Theo", Some("2014-08-20"), "pending_guardian");
    let adult_a = person("parent", "Adult A", Some("1990-01-01"), "active");
    let adult_b = person("parent", "Adult B", Some("1990-01-01"), "active");

    link_adult_to_child(
        &child,
        &adult_a,
        "Adult A",
        ADULT_A_PEER,
        "link-a",
        "2014-08-20",
    );
    link_adult_to_child(
        &child,
        &adult_b,
        "Adult B",
        ADULT_B_PEER,
        "link-b",
        "2014-08-20",
    );

    child
        .db
        .conn()
        .execute(
            "UPDATE guardian_links SET linked_from = '2026-06-01T00:00:00Z' \
             WHERE id IN ('link-a', 'link-b')",
            [],
        )
        .unwrap();

    // Child completes work while offline and queues updates for BOTH adults.
    child
        .db
        .conn()
        .execute_batch(
            "INSERT INTO courses (id, title, author_address, updated_at)
             VALUES ('c1', 'Plants in Motion', 'stake_t', '2026-06-02T10:00:00Z');
             INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at)
             VALUES ('en1', 'c1', 'active', '2026-06-02T10:00:00Z', '2026-06-02T10:00:00Z');",
        )
        .unwrap();
    enqueue_recipient_activity(child.db.conn(), "link-a").unwrap();
    enqueue_recipient_activity(child.db.conn(), "link-b").unwrap();

    // A revokes on their own device. The ward reconnects before the revoke notice arrives.
    revoke_local_link(adult_a.db.conn(), "link-a").unwrap();
    let (check, request) = RecipientAccessCheck::begin(child.db.conn(), "link-a").unwrap();
    let response = handle_guardian_request(adult_a.db.conn(), CHILD_PEER, &request);
    assert!(check.confirm(child.db.conn(), response).is_err());

    // Child stays active because Adult B is still an active guardian.
    assert_eq!(activation_state(child.db.conn()), "active");

    // Adult A's queued items are discarded and never sent.
    let outbox_a = list_outbox(child.db.conn(), Some("link-a")).unwrap();
    assert!(!outbox_a.is_empty());
    assert!(
        outbox_a
            .iter()
            .all(|r| r.status == "discarded" && r.auth_state == "revoked"),
        "revoked adult's pending outbox must be discarded"
    );
    assert!(list_activity_items(adult_a.db.conn(), "link-a")
        .unwrap()
        .is_empty());

    // Adult B's queued authorized items still deliver cleanly on reconnection!
    let (check, request) = RecipientAccessCheck::begin(child.db.conn(), "link-b").unwrap();
    let response = handle_guardian_request(adult_b.db.conn(), CHILD_PEER, &request);
    let active = check.confirm(child.db.conn(), response).unwrap();
    assert!(active);
    let pending_b = pending_outbox_ids_for_link(child.db.conn(), "link-b").unwrap();
    assert!(pending_b.len() >= 2);
    for id in pending_b {
        let (_, req_b) = prepare_confirmed_delivery(child.db.conn(), &id, active)
            .unwrap()
            .expect("Adult B remains authorized");
        let resp_b = handle_guardian_request(adult_b.db.conn(), CHILD_PEER, &req_b);
        assert!(matches!(resp_b, GuardianResponse::Merged { .. }));
        record_outbox_delivery_result(child.db.conn(), &id, &resp_b).unwrap();
    }
    let items_b = list_activity_items(adult_b.db.conn(), "link-b").unwrap();
    assert!(items_b.iter().any(|i| i.source_entity_id == "en1"));
    assert!(items_b.iter().any(|i| i.title == "Plants in Motion"));
}

use app_lib::domain::safety::appointment::Endpoint;
use app_lib::p2p::network::{derive_libp2p_keypair, start_loopback_node_with_db, P2pNode};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::timeout;
type Store = Arc<Mutex<Option<Database>>>;
fn with<T>(store: &Store, f: impl FnOnce(&rusqlite::Connection) -> T) -> T {
    let guard = store.lock().unwrap();
    f(guard.as_ref().unwrap().conn())
}
async fn node(
    person: Person,
) -> (
    P2pNode,
    Store,
    alexandria_verify::vc::sign::HybridSigningKey,
    x_wing::DecapsulationKey,
    Endpoint,
) {
    let transport = derive_libp2p_keypair(&person.signing_key.to_bytes(), &[7; 32]).unwrap();
    let sealing_key = (*person.wallet.sealing_xwing_key).clone();
    let store = Arc::new(Mutex::new(Some(person.db)));
    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let n = start_loopback_node_with_db(transport, tx, Some(store.clone()))
        .await
        .unwrap();
    let addresses = timeout(Duration::from_secs(8), async {
        loop {
            let addrs = n.status().await.unwrap().listening_addresses;
            if !addrs.is_empty() {
                break addrs;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let endpoint = Endpoint {
        did: person.did,
        did_document: Some(person.hybrid_key.long_did().0.clone()),
        peer: n.peer_id().to_string(),
        addresses,
    };
    (n, store, person.hybrid_key, sealing_key, endpoint)
}

#[tokio::test(flavor = "multi_thread")]
async fn independent_help_requires_a_current_org_appointment_and_real_recipient_receipts() {
    use alexandria_verify::org;
    use app_lib::domain::safety::{
        self,
        appointment::{self, Appointment, Document},
        Action, Exchange, Receipt,
    };
    async fn send(
        node: &P2pNode,
        x: &Exchange,
        peer: &str,
        env: safety::Envelope,
    ) -> GuardianResponse {
        let dispatch = node
            .reserve_guardian_request_at(peer.parse().unwrap(), x.addresses(peer))
            .await
            .unwrap();
        timeout(
            Duration::from_secs(10),
            dispatch(GuardianRequest::Safety(env)),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap()
    }
    let child = person("learner", "Learner", Some("2016-01-01"), "pending_guardian");
    let a = person("parent", "Adult A", Some("1990-01-01"), "active");
    let b = person("parent", "Adult B", Some("1990-01-01"), "active");
    link_adult_to_child(&child, &a, "Adult A", ADULT_A_PEER, "adult-a", "2016-01-01");
    link_adult_to_child(&child, &b, "Adult B", ADULT_B_PEER, "adult-b", "2016-01-01");
    let (mut ordinary, ward, wkey, wseal, w) = node(child).await;
    ordinary.shutdown().await;
    let child_key = derive_libp2p_keypair(&wkey.ed25519().to_bytes(), &[7; 32]).unwrap();
    let mut child = P2pNode::safety_sender(child_key).unwrap();
    assert_eq!(child.peer_id().to_string(), w.peer);
    let (mut org_node, issuer, ikey, iseal, o) = node(person(
        "instructor",
        "Organisation",
        Some("1990-01-01"),
        "active",
    ))
    .await;
    let (mut contact, recipient, rkey, rseal, r) = node(person(
        "instructor",
        "School contact",
        Some("1990-01-01"),
        "active",
    ))
    .await;
    let now = chrono::Utc::now().timestamp();
    let profile = app_lib::network_profile::embedded_preprod().unwrap();
    let descriptor = org::OrgDescriptor {
        format: org::DESCRIPTOR_FORMAT.into(),
        domain: "school.example".into(),
        name: "Fixture School".into(),
        keys: vec![o.did.clone()],
    };
    let mut network = profile.clone();
    network
        .safety_organisation_domains
        .push(descriptor.domain.clone());
    let mut appointment = Appointment {
        purpose: "alexandria-independent-help-v1".into(),
        network_id: network.network_id.clone(),
        authority: o.clone(),
        learner: w.clone(),
        recipient: r.clone(),
        recipient_name: "Independent listener".into(),
        organization: descriptor.name.clone(),
        revision: 1,
        expires: now + 3600,
        enabled: true,
    };
    let signed = |appointment: &Appointment,
                  key: &alexandria_verify::vc::sign::HybridSigningKey| {
        let proof = org::sign(
            &serde_json::to_value(appointment).unwrap(),
            &descriptor.domain,
            key,
            &chrono::Utc::now().to_rfc3339(),
        )
        .unwrap();
        Document {
            appointment: appointment.clone(),
            proof,
        }
    };
    let doc = signed(&appointment, &ikey);
    let route = doc.route();
    with(&ward, |db| {
        assert!(
            appointment::install(db, profile, &descriptor, &doc, &wkey, &wseal, &w.peer, now)
                .is_err()
        );
        assert!(appointment::install(
            db,
            &network,
            &descriptor,
            &signed(&appointment, &a.hybrid_key),
            &wkey,
            &wseal,
            &w.peer,
            now
        )
        .is_err());
        appointment::install(db, &network, &descriptor, &doc, &wkey, &wseal, &w.peer, now).unwrap();
        assert!(safety::view(db, now).unwrap().contacts.is_empty());
        assert!(safety::queue(db, &route, "before a test", now).is_err());
    });
    with(&issuer, |db| {
        appointment::install(db, &network, &descriptor, &doc, &ikey, &iseal, &o.peer, now)
    })
    .unwrap();
    with(&recipient, |db| {
        appointment::install(db, &network, &descriptor, &doc, &rkey, &rseal, &r.peer, now)
    })
    .unwrap();
    let transfer = |action| {
        with(&ward, |db| {
            Exchange::new(safety::destination(db, &route, now).unwrap(), action).unwrap()
        })
    };
    let exchange = async |x: Exchange| {
        let (authority, challenge) = x.challenge().unwrap().unwrap();
        let permit = send(&child, &x, &authority, challenge).await;
        let packet = x.packet(Some(permit)).unwrap();
        let ack = send(&child, &x, &x.peer, packet).await;
        x.finish(ack).unwrap()
    };
    let ready = exchange(transfer(Action::Probe)).await;
    assert_eq!(ready, Receipt::Ready);
    let words = "synthetic private words for the independent listener";
    let id = with(&ward, |db| {
        safety::note_probe(db, &route, ready, now).unwrap();
        assert_eq!(
            safety::view(db, now).unwrap().contacts[0].name,
            "Independent listener · Fixture School"
        );
        let id = safety::queue(db, &route, words, now).unwrap();
        assert_eq!(
            safety::view(db, now).unwrap().requests[0].status,
            "waiting_for_connection"
        );
        id
    });
    let deliver = || Action::Send {
        id: id.parse().unwrap(),
        words: words.into(),
    };
    for _ in 0..2 {
        let receipt = exchange(transfer(deliver())).await;
        assert_eq!(receipt, Receipt::Delivered);
        with(&ward, |db| safety::record_receipt(db, &id, &route, receipt)).unwrap();
    }
    with(&recipient, |db| {
        assert_eq!(safety::inbox(db, None).unwrap().len(), 1);
        assert!(!safety::inbox(db, None).unwrap()[0].seen);
        assert_eq!(safety::read(db, &route, &id).unwrap(), words);
    });
    let seen = exchange(transfer(Action::Receipt {
        id: id.parse().unwrap(),
    }))
    .await;
    assert_eq!(seen, Receipt::Seen);
    with(&ward, |db| {
        safety::record_receipt(db, &id, &route, seen).unwrap();
        assert_eq!(safety::view(db, now).unwrap().requests[0].status, "seen");
    });
    for (adult, link) in [(&a, "adult-a"), (&b, "adult-b")] {
        let payload = with(&ward, |db| build_recipient_payload(db, link)).unwrap();
        assert!(payload.items.is_empty());
        assert!(list_activity_items(adult.db.conn(), link)
            .unwrap()
            .is_empty());
        assert!(safety::inbox(adult.db.conn(), Some(link))
            .unwrap()
            .is_empty());
        assert_eq!(
            adult
                .db
                .conn()
                .query_row("SELECT count(*) FROM notifications", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let book = app_lib::guardian_notebooks::notebook(adult.db.conn(), link).unwrap();
        assert!(book.highlight.is_none());
        let week = app_lib::domain::family_planner::read_week(
            adult.db.conn(),
            chrono::Utc::now().date_naive(),
        )
        .unwrap();
        assert!(!serde_json::to_string(&week).unwrap().contains(words));
        assert!(safety::set_available(adult.db.conn(), &route, false).is_err());
    }
    let pending = with(&ward, |db| {
        safety::queue(db, &route, "only for first listener", now)
    })
    .unwrap();
    appointment.enabled = false;
    appointment.revision = 2;
    with(&issuer, |db| {
        appointment::install(
            db,
            &network,
            &descriptor,
            &signed(&appointment, &ikey),
            &ikey,
            &iseal,
            &o.peer,
            now,
        )
        .unwrap();
        assert!(
            appointment::install(db, &network, &descriptor, &doc, &ikey, &iseal, &o.peer, now)
                .is_err()
        );
    });
    let x = transfer(deliver());
    let (peer, challenge) = x.challenge().unwrap().unwrap();
    assert!(x
        .packet(Some(send(&child, &x, &peer, challenge).await))
        .is_err());
    let (mut replacement, new_store, replacement_key, replacement_seal, endpoint) = node(person(
        "instructor",
        "Other listener",
        Some("1990-01-01"),
        "active",
    ))
    .await;
    appointment.enabled = true;
    appointment.revision = 3;
    appointment.recipient = endpoint.clone();
    appointment.recipient_name = "Replacement listener".into();
    let new_doc = signed(&appointment, &ikey);
    for (store, key, seal, peer) in [
        (&ward, &wkey, &wseal, &w.peer),
        (&issuer, &ikey, &iseal, &o.peer),
        (
            &new_store,
            &replacement_key,
            &replacement_seal,
            &endpoint.peer,
        ),
    ] {
        with(store, |db| {
            appointment::install(db, &network, &descriptor, &new_doc, key, seal, peer, now)
        })
        .unwrap();
    }
    let new_route = new_doc.route();
    with(&ward, |db| {
        let view = safety::view(db, now).unwrap();
        assert!(view.contacts.is_empty());
        assert_eq!(
            view.requests
                .iter()
                .find(|r| r.id == pending)
                .unwrap()
                .status,
            "recipient_unavailable"
        );
        assert!(safety::destination(db, &route, now).is_err());
        assert!(safety::queue(db, &new_route, "untested", now).is_err());
    });
    let probe = with(&ward, |db| {
        Exchange::new(
            safety::destination(db, &new_route, now).unwrap(),
            Action::Probe,
        )
    })
    .unwrap();
    let ready = exchange(probe).await;
    assert_eq!(ready, Receipt::Ready);
    with(&ward, |db| {
        safety::note_probe(db, &new_route, ready, now).unwrap();
        assert!(safety::view(db, now).unwrap().contacts[0]
            .name
            .starts_with("Replacement listener"));
    });
    assert!(with(&new_store, |db| safety::inbox(db, None))
        .unwrap()
        .is_empty());
    replacement.shutdown().await;
    child.shutdown().await;
    contact.shutdown().await;
    org_node.shutdown().await;
}

#[test]
fn guardian_addressed_help_and_room_approvals_stay_on_the_named_link() {
    use app_lib::domain::safety::{self, Action, Exchange, Receipt};
    use app_lib::tutoring::safety as rooms;
    use live::rooms::RoomTicket;
    let child = person("learner", "Learner", Some("2016-01-01"), "pending_guardian");
    let a = person("parent", "Adult A", Some("1990-01-01"), "active");
    let b = person("parent", "Adult B", Some("1990-01-01"), "active");
    link_adult_to_child(&child, &a, "A", ADULT_A_PEER, "adult-a", "2016-01-01");
    link_adult_to_child(&child, &b, "B", ADULT_B_PEER, "adult-b", "2016-01-01");
    let (ward, adult) = (child.db.conn(), a.db.conn());
    let now = chrono::Utc::now().timestamp();
    let route = "family:adult-a";
    let roundtrip = |action| {
        let x = Exchange::new(safety::destination(ward, route, now).unwrap(), action).unwrap();
        assert!(x.challenge().unwrap().is_none());
        let packet = GuardianRequest::Safety(x.packet(None).unwrap());
        let response = handle_guardian_request(adult, CHILD_PEER, &packet);
        x.finish(response).unwrap()
    };
    assert_eq!(roundtrip(Action::Probe), Receipt::Unavailable);
    assert!(safety::queue(ward, route, "not ready", now).is_err());
    safety::set_available(adult, "adult-a", true).unwrap();
    safety::note_probe(ward, route, roundtrip(Action::Probe), now).unwrap();
    let id = safety::queue(ward, route, "a private fixture message", now).unwrap();
    let result = roundtrip(Action::Send {
        id: id.parse().unwrap(),
        words: "a private fixture message".into(),
    });
    assert_eq!(result, Receipt::Delivered);
    safety::record_receipt(ward, &id, route, result).unwrap();
    assert_eq!(
        list_activity_items(adult, "adult-a").unwrap()[0].item_kind,
        "help_request"
    );
    assert_eq!(safety::inbox(adult, Some("adult-a")).unwrap().len(), 1);
    assert!(safety::inbox(b.db.conn(), Some("adult-b"))
        .unwrap()
        .is_empty());
    assert!(list_activity_items(b.db.conn(), "adult-b")
        .unwrap()
        .is_empty());
    // The notebook and the family planner's urgent strip read this same
    // addressed highlight. The planner's shareable activities never copy it.
    let book = app_lib::guardian_notebooks::notebook(adult, "adult-a").unwrap();
    let item = book.highlight.unwrap();
    assert_eq!(item.source_entity_id, id);
    assert_eq!(item.evidence_level, "help_request");
    assert_eq!(item.summary, "a private fixture message");
    assert!(item.title.is_empty() && item.seen_at.is_none());
    assert!(
        app_lib::guardian_notebooks::notebook(b.db.conn(), "adult-b")
            .unwrap()
            .highlight
            .is_none()
    );
    for conn in [adult, b.db.conn()] {
        let week =
            app_lib::domain::family_planner::read_week(conn, chrono::Utc::now().date_naive())
                .unwrap();
        assert!(!serde_json::to_string(&week)
            .unwrap()
            .contains("a private fixture message"));
    }
    let (kind, body): (String, String) = adult
        .query_row("SELECT kind,body FROM notifications", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(kind, "guardian_safety_alert");
    assert!(!body.contains("private fixture"));
    safety::read(adult, route, &id).unwrap();
    assert_eq!(
        roundtrip(Action::Receipt {
            id: id.parse().unwrap()
        }),
        Receipt::Seen
    );

    let host = iroh::SecretKey::from_bytes(&[4; 32]).public();
    let mut ticket = RoomTicket::generate();
    ticket.bootstrap = vec![host];
    let ticket = ticket.to_string();
    assert!(rooms::check(ward, &ticket).is_err());
    let approval = safety::approve_room(adult, "adult-a", &ticket).unwrap();
    let message = GuardianRequest::Safety(approval.envelope.clone());
    assert!(matches!(
        handle_guardian_request(ward, ADULT_B_PEER, &message),
        GuardianResponse::Unauthorized
    ));
    let ack = handle_guardian_request(ward, ADULT_A_PEER, &message);
    approval.confirm(ack).unwrap();
    rooms::check(ward, &ticket).unwrap();
    rooms::block(ward, &ticket).unwrap();
    assert!(rooms::check(ward, &ticket).is_err());
    let mut another = RoomTicket::generate();
    another.bootstrap = vec![host];
    let another = another.to_string();
    let approval = safety::approve_room(adult, "adult-a", &another).unwrap();
    handle_guardian_request(
        ward,
        ADULT_A_PEER,
        &GuardianRequest::Safety(approval.envelope),
    );
    assert!(rooms::check(ward, &another).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_network_offers_and_a_learner_planner_choice_stay_with_their_named_peers() {
    use app_lib::domain::family_planner::{self, LearnerChoice, LearnerPlan, LearnerRequest};
    use app_lib::p2p::guardian::{decide_offer, pending_offers};
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let sam = person("parent", "Sam", Some("1990-01-01"), "active");
    let jo = person("parent", "Jo", Some("1990-01-01"), "active");
    let (sam_code, sam_invite) = child_makes_invite(&child);
    let (jo_code, jo_invite) = child_makes_invite(&child);
    let sam_request = parent_builds_link(&sam, "Sam", &sam_invite, &sam_code, "sam");
    let jo_request = parent_builds_link(&jo, "Jo", &jo_invite, &jo_code, "jo");
    let (mut ward, ward_store, _, _, ward_ep) = node(child).await;
    let (mut sam, sam_store, _, _, sam_ep) = node(sam).await;
    let (mut jo, jo_store, _, _, _) = node(jo).await;
    let peer = *ward.peer_id();
    for (adult, offer) in [(&sam, &sam_request), (&jo, &jo_request)] {
        adult
            .connect_peer(
                peer,
                ward_ep
                    .addresses
                    .iter()
                    .map(|a| a.parse().unwrap())
                    .collect(),
            )
            .await
            .unwrap();
        assert!(matches!(
            adult.guardian_request(peer, offer.clone()).await.unwrap(),
            GuardianResponse::Acknowledged { .. }
        ));
    }
    let offers = with(&ward_store, |c| pending_offers(c).unwrap());
    let choose = |name: &str, accept| {
        with(&ward_store, |c| {
            decide_offer(
                c,
                &offers.iter().find(|o| o.adult_name == name).unwrap().id,
                accept,
            )
            .unwrap()
        })
    };
    choose("Sam", true);
    choose("Jo", false);
    let response = sam
        .guardian_request(peer, sam_request.clone())
        .await
        .unwrap();
    let GuardianResponse::Linked {
        sealed_snapshot, ..
    } = response
    else {
        panic!("expected confirmed Sam link")
    };
    let payload: GuardianActivityPayload = open(&sam_invite.shared_key, &sealed_snapshot).unwrap();
    assert!(payload.items.is_empty());
    with(&sam_store, |c| {
        c.execute(
            "UPDATE guardian_links SET status='active',peer_peer_id=? WHERE id='sam'",
            [&ward_ep.peer],
        )
        .unwrap();
        apply_activity_payload(c, "sam", &payload).unwrap();
        family_planner::apply(c,serde_json::from_value(serde_json::json!({"kind":"goal","intent":"guardian_proposal","child_key":ward_ep.did,"title":"Plant beans"})).unwrap()).unwrap();
    });
    assert!(matches!(
        jo.guardian_request(peer, jo_request).await.unwrap(),
        GuardianResponse::Unauthorized
    ));
    // Only the adult whose offer the learner accepted may handle an approval.
    // The acknowledged request and answer survive the following planner exchange.
    use app_lib::guardian_approval::{
        self as approvals, ApprovalPayload, GuardianAnswer, GuardianRequestStatus, Outgoing,
    };
    let approval = with(&ward_store, |c| {
        approvals::ask(
            c,
            "study-model",
            ApprovalPayload::AiConnection {
                connection_name: "Study model".into(),
                endpoint: "https://models.example/v1".into(),
                model: "study".into(),
            },
            None,
            chrono::Utc::now(),
        )
        .unwrap()
    });
    let Outgoing::Request(outgoing) =
        with(&ward_store, |c| approvals::outgoing(c, "sam").unwrap()).remove(0)
    else {
        panic!("expected a pending approval")
    };
    let response = ward
        .guardian_request(
            *sam.peer_id(),
            GuardianRequest::ApprovalRequest {
                link_id: "sam".into(),
                sealed: seal(&sam_invite.shared_key, &outgoing).unwrap(),
            },
        )
        .await
        .unwrap();
    assert!(matches!(response, GuardianResponse::Acknowledged { .. }));
    with(&ward_store, |c| {
        approvals::mark_sent(c, "sam", &approval.id, GuardianRequestStatus::Pending).unwrap()
    });
    let answer = with(&sam_store, |c| {
        assert!(approvals::answer(
            c,
            "sam",
            &approval.id,
            GuardianAnswer::Allow,
            chrono::Utc::now()
        )
        .unwrap());
        approvals::undelivered(c, "sam").unwrap().remove(0)
    });
    let response = sam
        .guardian_request(
            peer,
            GuardianRequest::ApprovalAnswer {
                link_id: "sam".into(),
                sealed: seal(&sam_invite.shared_key, &answer).unwrap(),
            },
        )
        .await
        .unwrap();
    assert!(matches!(response, GuardianResponse::Acknowledged { .. }));
    with(&sam_store, |c| {
        approvals::mark_delivered(c, "sam", &answer).unwrap()
    });
    assert!(with(&jo_store, |c| approvals::ward_requests(c).unwrap()).is_empty());
    let request = |edit: Option<LearnerRequest>| {
        let nonce = uuid::Uuid::new_v4();
        (
            nonce,
            GuardianRequest::Planner {
                link_id: "sam".into(),
                sealed: seal(
                    &sam_invite.shared_key,
                    &("family-planner", "sam", nonce, edit),
                )
                .unwrap(),
            },
        )
    };
    let (nonce, read) = request(None);
    let GuardianResponse::Sealed { sealed } =
        ward.guardian_request(*sam.peer_id(), read).await.unwrap()
    else {
        panic!("missing planner")
    };
    let (_, link, echo, plan): (String, String, uuid::Uuid, LearnerPlan) =
        open(&sam_invite.shared_key, &sealed).unwrap();
    assert_eq!((link.as_str(), echo), ("sam", nonce));
    assert_eq!(plan.guardian_name, "Sam");
    assert_eq!(plan.goals[0].title, "Plant beans");
    assert!(plan.goals[0].can_accept);
    let (_, accept) = request(Some(LearnerRequest {
        id: uuid::Uuid::new_v4(),
        choice: LearnerChoice::Accept {
            goal_id: plan.goals[0].id.clone(),
        },
    }));
    for _ in 0..2 {
        assert!(matches!(
            ward.guardian_request(*sam.peer_id(), accept.clone())
                .await
                .unwrap(),
            GuardianResponse::Sealed { .. }
        ));
    }
    assert_eq!(
        with(&sam_store, |c| family_planner::learner_plan(
            c,
            &ward_ep.did
        )
        .unwrap())
        .goals[0]
            .authorship,
        "shared"
    );
    assert!(
        with(&jo_store, |c| family_planner::learner_plan(c, &ward_ep.did)
            .unwrap())
        .goals
        .is_empty()
    );
    let settled = with(&ward_store, |c| {
        approvals::request_by_id(c, &approval.id).unwrap().unwrap()
    });
    assert_eq!(settled.status, GuardianRequestStatus::Approved);
    assert_eq!(settled.decided_by_name.as_deref(), Some("Sam"));
    assert!(with(&sam_store, |c| approvals::undelivered(c, "sam").unwrap()).is_empty());
    assert_eq!(sam_ep.peer, sam.peer_id().to_string());
    ward.shutdown().await;
    sam.shutdown().await;
    jo.shutdown().await;
}

/// An invite carries every address the learner's device had, and some will be
/// dead from where the adult is. One that is refused at once must not sink the
/// offer while another still reaches the learner.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_invite_address_does_not_fail_the_offer() {
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let sam = person("parent", "Sam", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let request = parent_builds_link(&sam, "Sam", &invite, &code, "sam");
    let (ward, _ward_store, _, _, ward_ep) = node(child).await;
    let (sam, _sam_store, _, _, _) = node(sam).await;
    // Nothing listens on port 1, so this dial is refused immediately.
    let mut addresses: Vec<libp2p::Multiaddr> = vec!["/ip4/127.0.0.1/tcp/1".parse().unwrap()];
    addresses.extend(ward_ep.addresses.iter().map(|a| a.parse().unwrap()));
    let response = timeout(
        Duration::from_secs(15),
        sam.guardian_request_at(*ward.peer_id(), addresses, request),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(matches!(response, GuardianResponse::Acknowledged { .. }));
}

// ── activation tracker ──────────────────────────────────────────────

use app_lib::guardian_activation::{self as activation, Pacer, Presence, Step};
use app_lib::p2p::guardian::presence_request;
use app_lib::p2p::types::P2pEvent;

async fn node_with_events(
    person: Person,
) -> (
    P2pNode,
    Store,
    Vec<String>,
    tokio::sync::mpsc::Receiver<P2pEvent>,
) {
    let transport = derive_libp2p_keypair(&person.signing_key.to_bytes(), &[7; 32]).unwrap();
    let store = Arc::new(Mutex::new(Some(person.db)));
    let (tx, rx) = tokio::sync::mpsc::channel(128);
    let n = start_loopback_node_with_db(transport, tx, Some(store.clone()))
        .await
        .unwrap();
    let addresses = timeout(Duration::from_secs(8), async {
        loop {
            let addrs = n.status().await.unwrap().listening_addresses;
            if !addrs.is_empty() {
                break addrs;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    (n, store, addresses, rx)
}

fn entry(conn: &Connection, now: chrono::DateTime<chrono::Utc>) -> activation::GuardianActivation {
    activation::read(conn, now)
        .unwrap()
        .into_iter()
        .find(|e| e.step != Step::Code)
        .expect("a link being made")
}

/// The learner's yes reaches the adult's device straight away and the link
/// completes on the adult's next request, with no wait for the minute-long
/// background round.
#[tokio::test(flavor = "multi_thread")]
async fn a_learners_yes_completes_the_link_at_once() {
    use app_lib::p2p::guardian::{decide_offer, pending_offers};
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let sam = person("parent", "Sam", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let request = parent_builds_link(&sam, "Sam", &invite, &code, "sam");
    let (mut ward, ward_store, ward_addrs, _ward_events) = node_with_events(child).await;
    let (mut adult, adult_store, _, mut adult_events) = node_with_events(sam).await;
    let ward_peer = *ward.peer_id();
    with(&adult_store, |c| {
        c.execute(
            "UPDATE guardian_links SET peer_peer_id = ?1 WHERE id = 'sam'",
            [ward_peer.to_string()],
        )
        .unwrap()
    });
    adult
        .connect_peer(
            ward_peer,
            ward_addrs.iter().map(|a| a.parse().unwrap()).collect(),
        )
        .await
        .unwrap();
    assert!(matches!(
        adult
            .guardian_request(ward_peer, request.clone())
            .await
            .unwrap(),
        GuardianResponse::Acknowledged { .. }
    ));
    let (offer_link, offer_peer): (String, String) = with(&ward_store, |c| {
        c.query_row(
            "SELECT offer_link_id, offer_peer_id FROM guardian_pending_invites",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    });
    assert_eq!(offer_link, "sam");
    assert_eq!(offer_peer, adult.peer_id().to_string());

    let started = std::time::Instant::now();
    with(&ward_store, |c| {
        let offer = pending_offers(c).unwrap().remove(0);
        decide_offer(c, &offer.id, true).unwrap();
    });
    let notice = presence_request(
        &invite.shared_key,
        "sam",
        true,
        chrono::Utc::now().timestamp(),
    )
    .unwrap();
    assert!(matches!(
        ward.guardian_request(*adult.peer_id(), notice)
            .await
            .unwrap(),
        GuardianResponse::Present { .. }
    ));
    let nudged = timeout(Duration::from_secs(5), async {
        loop {
            match adult_events.recv().await {
                Some(P2pEvent::GuardianActivation {
                    nudge: Some(link), ..
                }) => break link,
                Some(_) => continue,
                None => panic!("adult events closed"),
            }
        }
    })
    .await
    .expect("the adult's device hears the yes");
    assert_eq!(nudged, "sam");
    // Off screen and outside any fast window, the yes still makes a try due.
    let pacer = Pacer::default();
    let now = chrono::Utc::now();
    assert!(pacer.nudge(&nudged, now));
    assert_eq!(
        pacer.due(now, &["sam".to_string()]),
        vec!["sam".to_string()]
    );
    let GuardianResponse::Linked {
        sealed_snapshot, ..
    } = adult.guardian_request(ward_peer, request).await.unwrap()
    else {
        panic!("the adult's next request completes the link");
    };
    assert!(open::<GuardianActivityPayload>(&invite.shared_key, &sealed_snapshot).is_ok());
    assert_eq!(with(&ward_store, activation_state), "active");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "linked in {:?}",
        started.elapsed()
    );
    let linked = with(&ward_store, |c| entry(c, chrono::Utc::now()));
    assert_eq!((linked.side, linked.step), ("child", Step::Linked));
    assert_eq!(linked.other_name.as_deref(), Some("Sam"));
    ward.shutdown().await;
    adult.shutdown().await;
}

/// A presence marker from anyone but the device on the other end, under the
/// wrong key, for another link or sent long ago is refused and records
/// nothing. The real learner's yes, sent again and again, only asks for
/// another try, which links nothing until the learner said yes.
#[test]
fn forged_or_replayed_notices_achieve_nothing() {
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let adult = person("parent", "Sam", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let link = parent_builds_link(&adult, "Sam", &invite, &code, "sam");
    assert!(matches!(
        handle_guardian_request(child.db.conn(), ADULT_A_PEER, &link),
        GuardianResponse::Acknowledged { .. }
    ));
    let now = chrono::Utc::now().timestamp();
    let key = invite.shared_key;
    let good = presence_request(&key, "sam", true, now).unwrap();
    let other_link = match presence_request(&key, "other", true, now).unwrap() {
        GuardianRequest::Presence { sealed, .. } => GuardianRequest::Presence {
            link_id: "sam".into(),
            sealed,
        },
        _ => unreachable!(),
    };
    for (peer, request) in [
        ("12D3KooWSomeoneElse", good.clone()),
        (
            CHILD_PEER,
            presence_request(&[9; 32], "sam", true, now).unwrap(),
        ),
        (CHILD_PEER, other_link),
        (
            CHILD_PEER,
            presence_request(&key, "sam", true, now - 3600).unwrap(),
        ),
    ] {
        assert!(matches!(
            handle_guardian_request(adult.db.conn(), peer, &request),
            GuardianResponse::Unauthorized
        ));
        assert!(matches!(
            handle_guardian_request(child.db.conn(), peer, &request),
            GuardianResponse::Unauthorized
        ));
    }
    let seen: Option<String> = adult
        .db
        .conn()
        .query_row(
            "SELECT peer_seen_at FROM guardian_links WHERE id = 'sam'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(seen.is_none(), "nothing was recorded");

    let pacer = Pacer::default();
    let start = chrono::Utc::now();
    let mut tries = 0;
    for n in 0..5 {
        assert!(matches!(
            handle_guardian_request(adult.db.conn(), CHILD_PEER, &good),
            GuardianResponse::Present { nudge: true }
        ));
        if pacer.nudge("sam", start + chrono::Duration::milliseconds(500 * n)) {
            tries += 1;
        }
    }
    assert_eq!(tries, 1, "five yeses in two seconds make one try");
    // The try it asks for: the learner never said yes, so nothing links.
    assert!(matches!(
        handle_guardian_request(child.db.conn(), ADULT_A_PEER, &link),
        GuardianResponse::Acknowledged { .. }
    ));
    assert_eq!(activation_state(child.db.conn()), "pending_guardian");
    let status: String = adult
        .db
        .conn()
        .query_row(
            "SELECT status FROM guardian_links WHERE id = 'sam'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "pending");
}

/// Each side sees the other as open right after an exchange and as seen a
/// while ago once it stops; both screens show the same pictures, and another
/// link shows different ones.
#[test]
fn presence_and_pictures_on_both_devices() {
    let child = person("learner", "River", Some("2015-05-05"), "pending_guardian");
    let sam = person("parent", "Sam", Some("1990-01-01"), "active");
    let jo = person("parent", "Jo", Some("1990-01-01"), "active");
    let (code, invite) = child_makes_invite(&child);
    let link = parent_builds_link(&sam, "Sam", &invite, &code, "sam");
    let now = chrono::Utc::now();
    let later = now + chrono::Duration::seconds(20);

    assert!(matches!(
        handle_guardian_request(child.db.conn(), ADULT_A_PEER, &link),
        GuardianResponse::Acknowledged { .. }
    ));
    let first = entry(child.db.conn(), now);
    assert_eq!(
        (first.step, first.presence),
        (Step::Reaching, Presence::Open)
    );
    assert_eq!(first.other_name.as_deref(), Some("Sam"));
    assert_eq!(
        (
            entry(sam.db.conn(), now).step,
            entry(sam.db.conn(), now).presence
        ),
        (Step::Reaching, Presence::Never)
    );

    // The adult's device comes back (its next try): the learner may answer.
    let back = presence_request(&invite.shared_key, "sam", false, now.timestamp()).unwrap();
    assert!(matches!(
        handle_guardian_request(child.db.conn(), ADULT_A_PEER, &back),
        GuardianResponse::Present { nudge: false }
    ));
    // The learner's device is open too.
    let open_here = presence_request(&invite.shared_key, "sam", false, now.timestamp()).unwrap();
    assert!(matches!(
        handle_guardian_request(sam.db.conn(), CHILD_PEER, &open_here),
        GuardianResponse::Present { nudge: false }
    ));
    let learner = entry(child.db.conn(), now);
    let adult = entry(sam.db.conn(), now);
    assert_eq!(
        (learner.step, learner.presence),
        (Step::Confirm, Presence::Open)
    );
    assert_eq!(
        (adult.step, adult.presence),
        (Step::Confirm, Presence::Open)
    );
    assert_eq!(adult.other_name.as_deref(), Some("learner-person"));
    assert_eq!(learner.pictures.len(), 3);
    assert_eq!(learner.pictures, adult.pictures, "both screens match");

    // One side stops: the other sees it as seen a while ago.
    let learner_later = entry(child.db.conn(), later);
    let adult_later = entry(sam.db.conn(), later);
    assert_eq!(
        (learner_later.step, learner_later.presence),
        (Step::Away, Presence::Seen)
    );
    assert_eq!(
        (adult_later.step, adult_later.presence),
        (Step::Away, Presence::Seen)
    );

    // A second adult on a second code gets other pictures.
    let (jo_code, jo_invite) = child_makes_invite(&child);
    let jo_link = parent_builds_link(&jo, "Jo", &jo_invite, &jo_code, "jo");
    assert!(matches!(
        handle_guardian_request(child.db.conn(), ADULT_B_PEER, &jo_link),
        GuardianResponse::Acknowledged { .. }
    ));
    let entries = activation::read(child.db.conn(), now).unwrap();
    let jo_entry = entries
        .iter()
        .find(|e| e.other_name.as_deref() == Some("Jo"))
        .unwrap();
    assert_ne!(jo_entry.pictures, learner.pictures);
}

/// Fast tries every five seconds while the tracker is on screen; none once it
/// is hidden; and back to the background round after ten minutes.
#[test]
fn fast_retries_stop_when_hidden_and_back_off() {
    let pacer = Pacer::default();
    let links = vec!["sam".to_string()];
    let t0 = chrono::Utc::now();
    let s = |n: i64| t0 + chrono::Duration::seconds(n);
    pacer.watch(s(0), true);
    assert_eq!(pacer.due(s(0), &links), links);
    pacer.finished("sam", s(0), false);
    assert!(pacer.due(s(4), &links).is_empty());
    assert_eq!(pacer.due(s(5), &links), links);
    pacer.finished("sam", s(5), false);
    pacer.watch(s(6), false);
    assert!(pacer.due(s(30), &links).is_empty(), "hidden: no fast tries");
    pacer.watch(s(40), true);
    let mut last = None;
    for n in 40..(40 + 15 * 60) {
        pacer.watch(s(n), true);
        for id in pacer.due(s(n), &links) {
            last = Some(n);
            pacer.finished(&id, s(n), false);
        }
    }
    assert!(
        last.unwrap() < 40 + 10 * 60,
        "no fast tries after ten minutes"
    );
}
