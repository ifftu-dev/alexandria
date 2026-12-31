use super::*;
use crate::crypto::did::test_did as derive_did_key;
use crate::p2p::network::{derive_libp2p_keypair, start_review_loopback_node};
use ed25519_dalek::SigningKey;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn signed_terms(owner: &SigningKey, terms: &str, minimum: &str) -> (String, String) {
    use crate::content_store::course::sign_course_document;
    let hybrid = crate::crypto::did::test_hybrid(owner);
    let payload = serde_json::from_value(serde_json::json!({
        "version": crate::domain::course_document::COURSE_DOCUMENT_VERSION,
        "course_id": "course", "author_address": "author",
        "author_did": hybrid.short_did().as_str(),
        "author_did_document": hybrid.long_did().as_str(),
        "title": "Circuit", "tags": [], "skill_ids": [], "created_at": 1, "updated_at": 2,
        "chapters": [{"id":"chapter","position":0,"title":"Lab","elements":[{
            "id":"activity","position":0,"title":"Upload","element_type":"plugin",
            "plugin":PluginRef::new(IRL_REVIEW_PLUGIN_ID,minimum),
            "plugin_config_cid":blake3::hash(terms.as_bytes()).to_hex().as_str()
        }]}]
    }))
    .unwrap();
    let proof = serde_json::to_string(&sign_course_document(&payload, owner).unwrap()).unwrap();
    (blake3::hash(proof.as_bytes()).to_hex().to_string(), proof)
}

async fn node(
    db: Database,
    key: SigningKey,
) -> (crate::p2p::network::P2pNode, Arc<Mutex<Option<Database>>>) {
    let hybrid = crate::crypto::did::test_hybrid(&key);
    crate::outbound::tests::holder_aged(db.conn(), 30);
    db.conn()
        .execute(
            "INSERT OR REPLACE INTO app_settings(key,value) VALUES('identity.local_did',?1)",
            [hybrid.short_did().as_str()],
        )
        .unwrap();
    crate::crypto::key_registry::store_did_document(db.conn(), hybrid.long_did().as_str()).unwrap();
    let db = Arc::new(Mutex::new(Some(db)));
    let kp = derive_libp2p_keypair(&key.to_bytes(), &[3; 32]).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    tokio::spawn(async move { while rx.recv().await.is_some() {} });
    let node = start_review_loopback_node(kp, tx, db.clone(), hybrid)
        .await
        .unwrap();
    (node, db)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_delivery_resumes_after_restart_and_returns_the_original() {
    let key = SigningKey::from_bytes(&[1; 32]);
    let learner = derive_did_key(&key);
    let owner_key = SigningKey::from_bytes(&[2; 32]);
    let owner = derive_did_key(&owner_key);
    let dir = TempDir::new().unwrap();
    use crate::content_store::{content, discovery::ContentDiscovery, node::ContentNode};
    let public_content = ContentNode::new(dir.path());
    public_content.start_on_loopback_for_test().await.unwrap();
    let discovery = ContentDiscovery::new();
    discovery
        .start(&public_content.gossip().await.unwrap(), vec![])
        .await
        .unwrap();
    use crate::content_store::course::{
        publish_course_document, resolve_course_document, sign_course_document,
    };
    let config = content::add_bytes_unencrypted(&public_content, TERMS.as_bytes())
        .await
        .unwrap();
    let owner_doc = crate::crypto::did::test_hybrid(&owner_key)
        .long_did()
        .0
        .clone();
    let payload = serde_json::from_value(serde_json::json!({
        "version": crate::domain::course_document::COURSE_DOCUMENT_VERSION,
        "course_id":"course", "author_address":"author", "author_did":owner,
        "author_did_document": owner_doc,
        "title":"Circuit", "tags":[], "skill_ids":[], "created_at":1, "updated_at":2,
        "chapters":[{"id":"chapter","position":0,"title":"Lab","elements":[{
            "id":"activity","position":0,"title":"Upload","element_type":"plugin",
            "plugin":PluginRef::new(IRL_REVIEW_PLUGIN_ID,"0.1.0"),
            "plugin_config_cid":config.hash
        }]}]
    }))
    .unwrap();
    let signed = sign_course_document(&payload, &owner_key).unwrap();
    let release = publish_course_document(&public_content, &signed)
        .await
        .unwrap()
        .content_hash;
    let enrolled = resolve_course_document(&public_content, &release)
        .await
        .unwrap();

    let path = dir.path().join("learner.db");
    let db = Database::open_encrypted(&path, &[3; 32]).unwrap();
    let staff = Database::open_in_memory().unwrap();
    for profile in [&db, &staff] {
        seed(profile);
        profile
            .conn()
            .execute("UPDATE enrollments SET course_document_cid=?1", [&release])
            .unwrap();
        profile
            .conn()
            .execute(
                "UPDATE courses SET creator_did=?1,content_cid=?2",
                params![owner.as_str(), release],
            )
            .unwrap();
    }
    staff.conn().execute("DELETE FROM enrollments", []).unwrap();
    let at = clock("2026-12-01T16:59:00Z");
    let mut activity = activity(&db, "en", "activity").unwrap();
    activity.bind_document(&enrolled, "activity").unwrap();
    let a = super::super::start(
        &db,
        learner.as_str(),
        "en",
        "activity",
        1,
        &activity,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    let bytes = b"my original circuit diagram".repeat(6000);
    save(
        &db,
        learner.as_str(),
        &a.id,
        1,
        &upload(&STANDARD.encode(&bytes)),
        false,
        at,
    )
    .unwrap();
    drop(db);
    let (mut sender, local) = node(Database::open_encrypted(&path, &[3; 32]).unwrap(), key).await;
    let (mut receiver, remote) = node(staff, owner_key).await;
    let (events, mut received_events) = tokio::sync::mpsc::channel(64);
    tokio::spawn(async move { while received_events.recv().await.is_some() {} });
    let relay_key = derive_libp2p_keypair(&[42; 32], &[6; 32]).unwrap();
    let mut relay = crate::p2p::network::start_loopback_review_relay(relay_key, events)
        .await
        .unwrap();
    dial(&receiver, &relay).await;
    dial(&sender, &relay).await;
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            if pending(local.lock().unwrap().as_ref().unwrap().conn())
                .unwrap()
                .is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    {
        let guard = remote.lock().unwrap();
        let db = guard.as_ref().unwrap();
        assert_eq!(
            crate::plugins::irl_review::pending_queue(db.conn(), owner.as_str(), None)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            review::read_attachment(db, owner.as_str(), "course", &a.id, 1, 0).unwrap(),
            bytes
        );
        assert!(crate::enrollment::list(db, None).unwrap().is_empty());
    }
    read(&remote, |db| {
        review::act(
            db,
            owner.as_str(),
            "course",
            &a.id,
            review::StaffAction::Claim,
        )
        .unwrap();
        review::decide(
            db,
            owner.as_str(),
            "course",
            &a.id,
            &decision("grade", review::DecisionKind::Release { score: 1.0 }),
            Utc::now(),
        )
        .unwrap();
        assert_eq!(
            crate::content_store::storage::total_pinned_bytes(db.conn()),
            0
        );
    });
    wait_for("two-node grade", || {
        read(&local, |db| {
            read_attempt(db.conn(), learner.as_str(), &a.id)
                .unwrap()
                .outcomes
                .len()
                == 1
        })
    })
    .await;
    let history = read(&local, |db| {
        read_attempt(db.conn(), learner.as_str(), &a.id).unwrap()
    });
    assert_eq!(history.outcomes[0].score, Some(1.0));
    assert!(!serde_json::to_string(&history)
        .unwrap()
        .contains("Only the teaching team"));
    let file_hash = blake3::hash(&bytes).to_hex().to_string();
    let public = content::add_bytes_unencrypted(&public_content, b"published lesson")
        .await
        .unwrap();
    assert!(content::has(&public_content, &public.hash).await.unwrap());
    assert!(!content::has(&public_content, &file_hash).await.unwrap());
    assert!(discovery
        .find_providers(content::parse_hash(&file_hash).unwrap())
        .await
        .is_empty());
    discovery.stop().await;
    public_content.shutdown().await.unwrap();
    sender.shutdown().await;
    receiver.shutdown().await;
    relay.shutdown().await;
}

use crate::p2p::network::P2pNode;
use crate::p2p::review_delivery::{Reply, Request};

async fn wait_for(label: &str, mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(60), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{label} did not arrive"));
}
async fn dial(a: &P2pNode, b: &P2pNode) {
    tokio::time::timeout(Duration::from_secs(20), async {
        let addr = loop {
            if let Some(addr) = b.status().await.unwrap().listening_addresses.first() {
                break addr.parse().unwrap();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        a.connect_peer(*b.peer_id(), vec![addr]).await.unwrap();
        while !a
            .connected_peers()
            .await
            .unwrap()
            .contains(&b.peer_id().to_string())
        {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("loopback connection");
}
type Store = Arc<Mutex<Option<Database>>>;
fn read<T>(store: &Store, f: impl FnOnce(&Database) -> T) -> T {
    f(store.lock().unwrap().as_ref().unwrap())
}
fn profile(owner_key: &SigningKey, local_enrollment: bool, terms: &str) -> Database {
    let db = Database::open_in_memory().unwrap();
    seed_profile(&db, owner_key, local_enrollment, terms);
    db
}

fn seed_profile(db: &Database, owner_key: &SigningKey, local_enrollment: bool, terms: &str) {
    seed(db);
    let owner = derive_did_key(owner_key);
    let (release, proof) = signed_terms(owner_key, terms, "0.1.0");
    db.conn()
        .execute("UPDATE enrollments SET course_document_cid=?1", [&release])
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO irl_release_proofs VALUES(?1, ?2)",
            params![release, proof],
        )
        .unwrap();
    db.conn()
        .execute(
            "UPDATE course_elements SET plugin_config_cid=?1 WHERE id='activity'",
            [blake3::hash(terms.as_bytes()).to_hex().as_str()],
        )
        .unwrap();
    db.conn()
        .execute("UPDATE courses SET creator_did=?1", [owner.as_str()])
        .unwrap();
    if !local_enrollment {
        db.conn().execute("DELETE FROM enrollments", []).unwrap();
    }
}
async fn rpc(node: &P2pNode, owner: &str, request: Request) -> Reply {
    node.review_client
        .as_ref()
        .unwrap()
        .request(owner, request)
        .await
        .unwrap()
}
fn file(id: &str) -> Request {
    Request::File {
        course: "course".into(),
        id: id.into(),
        revision: 1,
        position: 0,
        offset: 0,
    }
}
fn action(id: &str, action: review::StaffAction) -> Request {
    Request::Act {
        course: "course".into(),
        id: id.into(),
        action,
    }
}
fn decision(operation: &str, kind: review::DecisionKind) -> review::Decision {
    review::Decision {
        operation_id: operation.into(),
        decision: kind,
        draft: review::Draft {
            revision: 1,
            base_version: 0,
            viewport: serde_json::Value::Null,
            criterion: Some("flow".into()),
            marks: [("flow".into(), "pass".into())].into(),
            manual_score: Some(1.0),
            feedback: "Explain the switch.".into(),
            private_note: "Only the teaching team sees this note.".into(),
        },
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_delivery_lost_ack_partial_chunks_and_staff_handoffs() {
    use delivery::{Manifest, Transfer, CHUNK};
    let lk = SigningKey::from_bytes(&[21; 32]);
    let learner = derive_did_key(&lk).0;
    let ak = SigningKey::from_bytes(&[22; 32]);
    let author = derive_did_key(&ak).0;
    let tk = SigningKey::from_bytes(&[23; 32]);
    let ta = derive_did_key(&tk).0;
    let due = Utc::now() - chrono::Duration::days(2);
    let cutoff = due + chrono::Duration::days(1);
    let at = due - chrono::Duration::minutes(1);
    let mut terms = IrlReviewConfig::parse_json(TERMS).unwrap();
    terms.due_at = Some(due.to_rfc3339());
    terms.cutoff_at = Some(cutoff.to_rfc3339());
    let terms = serde_json::to_string(&terms).unwrap();
    let staff = profile(&ak, false, &terms);
    crate::course_staff::set_staff_member(
        staff.conn(),
        &crate::crypto::did::test_hybrid(&ak),
        "course",
        &ta,
        crate::domain::course_staff::CourseStaffRole::TeachingAssistant,
        false,
    )
    .unwrap();
    staff.conn().execute("INSERT INTO courses(id,title,author_address,creator_did) VALUES('other','Other','other-address',?1)",[&author]).unwrap();
    crate::course_staff::set_staff_member(
        staff.conn(),
        &crate::crypto::did::test_hybrid(&ak),
        "other",
        &learner,
        crate::domain::course_staff::CourseStaffRole::TeachingAssistant,
        false,
    )
    .unwrap();
    let (mut inbox, staff) = node(staff, ak.clone()).await;
    let ldb = profile(&ak, true, &terms);
    let a = start(
        &ldb,
        &learner,
        "en",
        "activity",
        1,
        Some(&terms),
        "bundle",
        at,
    )
    .unwrap();
    let bytes = b"abc".repeat(CHUNK / 3 + 3);
    save(
        &ldb,
        &learner,
        &a.id,
        1,
        &upload(&STANDARD.encode(&bytes)),
        false,
        at,
    )
    .unwrap();
    let job = pending(ldb.conn()).unwrap().remove(0);
    let (mut source, local) = node(ldb, lk).await;
    source.pause_review_retries().await;
    let (mut teaching, tdb) = node(profile(&ak, false, &terms), tk).await;
    dial(&source, &inbox).await;
    dial(&teaching, &inbox).await;
    let offer = || {
        Request::Offer(Box::new(read(&local, |db| {
            Manifest::from_job(db, &learner, &job).unwrap()
        })))
    };
    assert!(matches!(
        rpc(&source, &author, offer()).await,
        Reply::Transfer(Transfer::Next { offset: 0, .. })
    ));
    let block = |offset| {
        Request::Chunk(read(&local, |db| {
            delivery::outgoing_chunk(db, &learner, &job, 0, offset).unwrap()
        }))
    };
    let Request::Chunk(mut damaged) = block(0) else {
        unreachable!()
    };
    damaged.bytes[0] ^= 1;
    assert!(matches!(
        rpc(&source, &author, Request::Chunk(damaged)).await,
        Reply::Transfer(Transfer::Next { .. })
    ));
    assert!(matches!(
        rpc(&source, &author, block(CHUNK as u32)).await,
        Reply::Denied
    ));
    assert!(read(&staff, |db| review::read_attachment(
        db, &author, "course", &a.id, 1, 0
    )
    .is_err()));
    assert!(matches!(
        rpc(&source, &author, offer()).await,
        Reply::Transfer(Transfer::Next { offset: 0, .. })
    ));
    assert!(matches!(
        rpc(&source, &author, block(0)).await,
        Reply::Transfer(Transfer::Next { .. })
    ));
    assert!(
        matches!(rpc(&source,&author,offer()).await,Reply::Transfer(Transfer::Next{offset,..}) if offset==CHUNK as u32)
    );
    assert!(matches!(
        rpc(
            &teaching,
            &author,
            action(&a.id, review::StaffAction::Claim)
        )
        .await,
        Reply::Denied
    ));
    assert!(matches!(
        rpc(&teaching, &author, file(&a.id)).await,
        Reply::Denied
    ));
    assert!(read(&staff, |db| crate::plugins::irl_review::pending_queue(
        db.conn(),
        &ta,
        None
    )
    .unwrap())
    .is_empty());
    assert!(matches!(
        rpc(&teaching, &author, block(CHUNK as u32)).await,
        Reply::Denied
    ));
    // Lose the first acknowledgement. Retransmit the last chunk and the offer.
    let _ = rpc(&source, &author, block(CHUNK as u32)).await;
    let Reply::Transfer(Transfer::Received { at: received }) =
        rpc(&source, &author, block(CHUNK as u32)).await
    else {
        panic!("missing completion receipt")
    };
    assert!(
        matches!(rpc(&source,&author,offer()).await,Reply::Transfer(Transfer::Received{at}) if at==received)
    );
    assert!(received > cutoff);
    read(&local, |db| {
        record_staff_receipt(db.conn(), &job, received).unwrap();
        let original = read_attempt(db.conn(), &learner, &a.id).unwrap();
        let receipt = &original.revisions[0];
        assert!(!receipt.late);
        assert_eq!(receipt.submitted_at, at.to_rfc3339());
        assert_eq!(
            receipt.received_at.as_deref(),
            Some(received.to_rfc3339().as_str())
        );
    });
    assert_eq!(
        read(&local, |db| history(db, &learner, "en", "activity")
            .unwrap())
        .len(),
        1
    );
    assert!(matches!(
        rpc(
            &source,
            &author,
            Request::Queue {
                cached: vec![],
                course: "course".into()
            }
        )
        .await,
        Reply::Denied
    ));
    assert!(matches!(
        rpc(&source, &author, file(&a.id)).await,
        Reply::Denied
    ));
    wait_for("staff queue", || {
        read(&tdb, |db| {
            crate::plugins::irl_review::pending_queue(db.conn(), &ta, None)
                .unwrap()
                .len()
                == 1
        })
    })
    .await;
    assert!(matches!(
        rpc(&teaching, &author, file(&a.id)).await,
        Reply::Denied
    ));
    let Reply::Review(view) = rpc(
        &teaching,
        &author,
        action(&a.id, review::StaffAction::Claim),
    )
    .await
    else {
        panic!("claim failed")
    };
    assert_eq!(view.reviewer_did.as_deref(), Some(ta.as_str()));
    read(&tdb, |db| {
        delivery::staff::remember(db, &ta, *view).unwrap()
    });
    let cached = delivery::staff::File {
        course: "course".into(),
        attempt: a.id.clone(),
        revision: 1,
        position: 0,
    };
    let Reply::Bytes(part) = rpc(&teaching, &author, file(&a.id)).await else {
        panic!("claimed evidence unavailable")
    };
    assert_eq!(part.data, bytes[..CHUNK]);
    read(&tdb, |db| {
        cached.append(db, &ta, 0, part).unwrap();
        assert!(cached.read(db, &ta).is_err());
    });
    let (offset, false) = read(&tdb, |db| cached.cursor(db, &ta).unwrap()) else {
        panic!("partial file marked complete")
    };
    let Reply::Bytes(part) = rpc(
        &teaching,
        &author,
        Request::File {
            course: "course".into(),
            id: a.id.clone(),
            revision: 1,
            position: 0,
            offset,
        },
    )
    .await
    else {
        panic!("remainder unavailable")
    };
    read(&tdb, |db| {
        cached.append(db, &ta, offset, part).unwrap();
        assert_eq!(cached.read(db, &ta).unwrap(), bytes);
    });
    // An incomplete course inbox cannot withdraw a grant or expire a cached file.
    read(&staff, |db| {
        db.conn()
            .execute_batch("ALTER TABLE plugin_irl_submissions RENAME TO paused_submissions")
            .unwrap()
    });
    let queue = Request::Queue {
        course: "course".into(),
        cached: vec![a.id.clone()],
    };
    assert!(teaching
        .review_client
        .as_ref()
        .unwrap()
        .request(&author, queue)
        .await
        .is_err());
    assert_eq!(read(&tdb, |db| cached.read(db, &ta).unwrap()), bytes);
    read(&staff, |db| {
        db.conn()
            .execute_batch("ALTER TABLE paused_submissions RENAME TO plugin_irl_submissions")
            .unwrap()
    });
    wait_for("learner claim receipt", || {
        read(&local, |db| {
            read_attempt(db.conn(), &learner, &a.id)
                .unwrap()
                .review_state
                .as_deref()
                == Some("claimed")
        })
    })
    .await;
    let request = read(&local, |db| {
        request_replacement(db, &learner, &a.id, Utc::now())
            .unwrap()
            .replacement_requested_at
    });
    source.resume_review_retries();
    wait_for("learner replacement request", || {
        read(&staff, |db| {
            read_attempt(db.conn(), &learner, &a.id)
                .unwrap()
                .replacement_requested_at
                == request
        })
    })
    .await;
    let edit = decision(
        "revise",
        review::DecisionKind::Revision {
            new_due_at: Some((Utc::now() + chrono::Duration::days(10)).to_rfc3339()),
        },
    );
    read(&tdb, |db| {
        assert_eq!(
            delivery::staff::enqueue(db, &ta, "course", &a.id, &edit)
                .unwrap()
                .delivery,
            "queued"
        );
    });
    wait_for("learner revision", || {
        read(&local, |db| {
            !read_attempt(db.conn(), &learner, &a.id)
                .unwrap()
                .outcomes
                .is_empty()
        })
    })
    .await;
    wait_for("reviewer feedback delivery receipt", || {
        read(&tdb, |db| {
            db.conn().query_row(
                "SELECT status='delivered' FROM irl_pending_decisions WHERE course='course' AND attempt=?1 AND operation='revise'",
                [&a.id], |row| row.get(0),
            ).unwrap()
        })
    }).await;
    let original = read(&local, |db| {
        read_attempt(db.conn(), &learner, &a.id).unwrap()
    });
    assert_eq!(original.outcomes.len(), 1);
    assert_eq!(original.outcomes[0].feedback, "Explain the switch.");
    assert!(!serde_json::to_string(&original)
        .unwrap()
        .contains("Only the teaching team"));
    let revised = read(&local, |db| {
        let a = start(
            db,
            &learner,
            "en",
            "activity",
            2,
            Some(&terms),
            "bundle",
            Utc::now(),
        )
        .unwrap();
        save(
            db,
            &learner,
            &a.id,
            1,
            &upload("Y29ycmVjdGVk"),
            false,
            Utc::now(),
        )
        .unwrap()
        .attempt
    });
    assert_eq!(
        revised.revision_of_attempt_id.as_deref(),
        Some(a.id.as_str())
    );
    source.resume_review_retries();
    wait_for("assigned resubmission", || {
        read(&staff, |db| {
            review::read_attachment(db, &ta, "course", &revised.id, 1, 0).is_ok()
        })
    })
    .await;
    // Both had observed the revised evidence before either submitted a decision.
    read(&staff, |db| {
        review::act(
            db,
            &author,
            "course",
            &revised.id,
            review::StaffAction::Open,
        )
        .unwrap()
    });
    let Reply::Review(view) = rpc(
        &teaching,
        &author,
        action(&revised.id, review::StaffAction::Open),
    )
    .await
    else {
        panic!("assigned revision unavailable")
    };
    read(&tdb, |db| {
        delivery::staff::remember(db, &ta, *view).unwrap()
    });
    teaching.pause_review_retries().await;
    let removed = decision(
        "decision-after-removal",
        review::DecisionKind::Recommend { score: 0.6 },
    );
    read(&tdb, |db| {
        delivery::staff::enqueue(db, &ta, "course", &revised.id, &removed).unwrap()
    });
    let release = decision("release", review::DecisionKind::Release { score: 1.0 });
    read(&staff, |db| {
        review::decide(db, &author, "course", &revised.id, &release, Utc::now()).unwrap()
    });
    wait_for("learner grade", || {
        read(&local, |db| {
            read_attempt(db.conn(), &learner, &revised.id)
                .unwrap()
                .outcomes
                .iter()
                .any(|o| o.score == Some(1.0))
        })
    })
    .await;
    let late = decision(
        "offline-ta",
        review::DecisionKind::Recommend { score: 0.75 },
    );
    let req = || Request::Decide {
        course: "course".into(),
        id: revised.id.clone(),
        decision: late.clone(),
    };
    assert!(matches!(rpc(&teaching,&author,req()).await,Reply::Decision(r) if r.conflicted));
    assert!(matches!(rpc(&teaching,&author,req()).await,Reply::Decision(r) if r.conflicted));
    read(&staff, |db| {
        let view = review::act(
            db,
            &author,
            "course",
            &revised.id,
            review::StaffAction::Open,
        )
        .unwrap();
        assert_eq!(view.conflict_ids.len(), 2);
        crate::course_staff::remove_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&ak),
            "course",
            &ta,
        )
        .unwrap();
    });
    assert!(matches!(
        rpc(&teaching, &author, req()).await,
        Reply::Denied
    ));
    assert!(matches!(
        rpc(&teaching, &author, file(&revised.id)).await,
        Reply::Denied
    ));
    assert!(matches!(
        rpc(
            &teaching,
            &author,
            Request::Queue {
                cached: vec![],
                course: "course".into()
            }
        )
        .await,
        Reply::Denied
    ));
    assert!(matches!(
        rpc(
            &teaching,
            &author,
            Request::Decide {
                course: "course".into(),
                id: revised.id.clone(),
                decision: removed
            }
        )
        .await,
        Reply::Denied
    ));
    read(&tdb, |db| {
        db.conn().execute("INSERT INTO irl_remote_drafts(course,attempt,reviewer,snapshot) VALUES('course',?1,?2,'{}')",
            params![revised.id, author]).unwrap();
    });
    teaching.resume_review_retries();
    wait_for("grant withdrawal", || {
        read(&tdb, |db| {
            crate::course_staff::verify_staff_action(
                db.conn(),
                "course",
                &ta,
                crate::domain::course_staff::StaffAction::ReadEvidence,
            )
            .is_err()
        })
    })
    .await;
    assert!(read(&tdb, |db| cached.read(db, &ta).is_err()));
    read(&tdb, |db| {
        let remaining: Vec<String> = db
            .conn()
            .prepare("SELECT reviewer FROM irl_remote_drafts WHERE course='course'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(remaining.as_slice(), std::slice::from_ref(&author));
    });
    read(&staff, |db| {
        let v = review::act(
            db,
            &author,
            "course",
            &revised.id,
            review::StaffAction::Open,
        )
        .unwrap();
        assert!(v.conflicted);
        assert_eq!(v.reviewer_did.as_deref(), Some(author.as_str()));
        assert!(v.decisions.iter().any(|entry| entry.request == late));
        assert!(v.decisions.iter().any(|entry| entry.request == release));
        let settled = review::act(
            db,
            &author,
            "course",
            &revised.id,
            review::StaffAction::Resolve {
                operation_id: release.operation_id.clone(),
                version: v.decision_version,
                reason: "The revised evidence includes units.".into(),
            },
        )
        .unwrap();
        assert!(!settled.conflicted);
        assert_eq!(settled.decisions.len(), v.decisions.len());
        assert!(v
            .decisions
            .iter()
            .all(|d| d.request.operation_id != "decision-after-removal"));
    });
    wait_for("delivered result after conflict", || {
        read(&local, |db| {
            read_attempt(db.conn(), &learner, &revised.id)
                .unwrap()
                .outcomes
                .iter()
                .any(|o| o.score == Some(1.0))
        })
    })
    .await;
    assert_eq!(
        read(&local, |db| crate::enrollment::progress(db, "en").unwrap()
            [0]
        .status
        .clone()),
        "completed"
    );
    let notices = |store: &Store| {
        read(store, |db| {
            crate::notifications::list(db.conn(), None, false).unwrap()
        })
    };
    assert!(notices(&local)
        .iter()
        .all(|n| n.route.as_deref() == Some("/learn/course?element=activity")));
    assert!(notices(&local).iter().any(|n| n
        .payload
        .as_ref()
        .is_some_and(|v| v["review_action"] == "Grade released")));
    assert!(notices(&staff)
        .iter()
        .all(|n| n.route.as_deref() == Some("/instructor/inbox")));
    assert!(notices(&tdb)
        .iter()
        .all(|n| n.route.as_deref() == Some("/instructor/inbox")));
    assert!(read(
        &staff,
        |db| crate::content_store::storage::total_pinned_bytes(db.conn()) == 0
    ));
    source.shutdown().await;
    inbox.shutdown().await;
    teaching.shutdown().await;
}

#[test]
fn archived_release_enforces_the_signed_plugin_minimum_and_requires_provenance() {
    let owner = SigningKey::from_bytes(&[82; 32]);
    let learner = derive_did_key(&SigningKey::from_bytes(&[83; 32])).0;
    let local = profile(&owner, true, TERMS);
    let staff = profile(&owner, false, TERMS);
    let at = clock("2026-12-01T16:00:00Z");
    let a = start(
        &local,
        &learner,
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    save(&local, &learner, &a.id, 1, &upload("YQ=="), false, at).unwrap();
    let job = pending(local.conn()).unwrap().remove(0);
    let mut manifest = delivery::Manifest::from_job(&local, &learner, &job).unwrap();
    let (release, proof) = signed_terms(&owner, TERMS, "0.2.0");
    manifest.attempt.course_document_cid = Some(release.clone());
    manifest.release_proof = Some(proof);
    staff
        .conn()
        .execute(
            "INSERT INTO irl_published_terms VALUES('course',?1,'activity',2,?2)",
            params![
                release,
                IrlReviewConfig::parse_json(TERMS)
                    .unwrap()
                    .config_hash()
                    .unwrap()
            ],
        )
        .unwrap();
    let offer = |m: &delivery::Manifest| {
        delivery::offer(&staff, derive_did_key(&owner).as_str(), &learner, m)
    };
    assert!(offer(&manifest).is_err());
    manifest.release_proof = None;
    assert!(offer(&manifest).is_err());
    manifest.attempt.course_document_cid = a.course_document_cid;
    assert!(offer(&manifest).is_ok());
}

#[test]
fn a_later_revision_grant_keeps_the_existing_second_attempt_eligible() {
    let key = SigningKey::from_bytes(&[87; 32]);
    let owner = derive_did_key(&key).0;
    let learner = derive_did_key(&SigningKey::from_bytes(&[89; 32])).0;
    let terms = TERMS.replace(r#""max_attempts":1"#, r#""max_attempts":2"#);
    let local = profile(&key, true, &terms);
    let staff = profile(&key, false, &terms);
    let at = clock("2026-12-01T16:00:00Z");
    let submit = |n| {
        let a = start(
            &local,
            &learner,
            "en",
            "activity",
            n,
            Some(&terms),
            "bundle",
            at,
        )
        .unwrap();
        save(&local, &learner, &a.id, 1, &upload("YQ=="), false, at).unwrap();
        let job = pending(local.conn())
            .unwrap()
            .into_iter()
            .find(|j| j.attempt_id == a.id)
            .unwrap();
        (
            delivery::Manifest::from_job(&local, &learner, &job).unwrap(),
            job,
        )
    };
    let (first, job) = submit(1);
    delivery::offer(&staff, &owner, &learner, &first).unwrap();
    delivery::chunk(
        &staff,
        &owner,
        &learner,
        delivery::outgoing_chunk(&local, &learner, &job, 0, 0).unwrap(),
    )
    .unwrap();
    let (mut second, _) = submit(2);
    review::act(
        &staff,
        &owner,
        "course",
        &first.attempt.id,
        review::StaffAction::Claim,
    )
    .unwrap();
    review::decide(
        &staff,
        &owner,
        "course",
        &first.attempt.id,
        &decision(
            "revision",
            review::DecisionKind::Revision { new_due_at: None },
        ),
        at + chrono::Duration::minutes(5),
    )
    .unwrap();
    second.attempt.config.max_attempts = Some(3);
    assert!(delivery::offer(&staff, &owner, &learner, &second).is_err());
    second.attempt.config.max_attempts = Some(2);
    assert!(delivery::offer(&staff, &owner, &learner, &second).is_ok());
}

#[test]
fn replacement_losing_to_claim_returns_a_repeatable_reopen_response() {
    let key = SigningKey::from_bytes(&[90; 32]);
    let owner = derive_did_key(&key).0;
    let learner = derive_did_key(&SigningKey::from_bytes(&[91; 32])).0;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("learner.db");
    let local = Database::open_encrypted(&path, &[41; 32]).unwrap();
    seed_profile(&local, &key, true, TERMS);
    let staff = profile(&key, false, TERMS);
    let at = clock("2026-12-01T16:00:00Z");
    let attempt = start(
        &local,
        &learner,
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    let job = |revision| {
        pending(local.conn())
            .unwrap()
            .into_iter()
            .find(|j| j.revision == revision)
            .unwrap()
    };
    let offer = |job: &DeliveryJob| {
        delivery::offer(
            &staff,
            &owner,
            &learner,
            &delivery::Manifest::from_job(&local, &learner, job).unwrap(),
        )
    };
    let chunk = |job: &DeliveryJob| {
        delivery::chunk(
            &staff,
            &owner,
            &learner,
            delivery::outgoing_chunk(&local, &learner, job, 0, 0).unwrap(),
        )
    };
    save(&local, &learner, &attempt.id, 1, &upload("YQ=="), false, at).unwrap();
    let original = job(1);
    offer(&original).unwrap();
    let delivery::Transfer::Received { at: received } = chunk(&original).unwrap() else {
        panic!("missing receipt")
    };
    record_staff_receipt(local.conn(), &original, received).unwrap();
    save(&local, &learner, &attempt.id, 2, &upload("Yg=="), false, at).unwrap();
    let replacement = job(2);
    offer(&replacement).unwrap();

    // A claim after the final chunk must keep the winning replacement and its receipt.
    let other_inbox = profile(&key, false, TERMS);
    for job in [&original, &replacement] {
        let manifest = delivery::Manifest::from_job(&local, &learner, job).unwrap();
        delivery::offer(&other_inbox, &owner, &learner, &manifest).unwrap();
        let bytes = delivery::outgoing_chunk(&local, &learner, job, 0, 0).unwrap();
        assert!(matches!(
            delivery::chunk(&other_inbox, &owner, &learner, bytes).unwrap(),
            delivery::Transfer::Received { .. }
        ));
    }
    review::act(
        &other_inbox,
        &owner,
        "course",
        &attempt.id,
        review::StaffAction::Claim,
    )
    .unwrap();
    let replay = delivery::outgoing_chunk(&local, &learner, &replacement, 0, 0).unwrap();
    assert!(matches!(
        delivery::chunk(&other_inbox, &owner, &learner, replay).unwrap(),
        delivery::Transfer::Received { .. }
    ));
    assert_eq!(
        review::read_attachment(&other_inbox, &owner, "course", &attempt.id, 2, 0).unwrap(),
        b"b"
    );

    review::act(
        &staff,
        &owner,
        "course",
        &attempt.id,
        review::StaffAction::Claim,
    )
    .unwrap();
    let blocked = chunk(&replacement).unwrap();
    assert_eq!(
        serde_json::to_value(&blocked).unwrap(),
        "ReplacementNeedsReopen"
    );
    assert_eq!(
        serde_json::to_value(offer(&replacement).unwrap()).unwrap(),
        "ReplacementNeedsReopen"
    );
    record_blocked_replacement(local.conn(), &replacement).unwrap();
    record_blocked_replacement(local.conn(), &replacement).unwrap();
    assert!(matches!(
        offer(&original).unwrap(),
        delivery::Transfer::Received { .. }
    ));
    assert_eq!(
        review::read_attachment(&staff, &owner, "course", &attempt.id, 1, 0).unwrap(),
        b"a"
    );
    drop(local);
    let local = Database::open_encrypted(&path, &[41; 32]).unwrap();
    assert!(pending(local.conn()).unwrap().is_empty());
    let requested = request_replacement(&local, &learner, &attempt.id, at).unwrap();
    assert_eq!(requested.revisions.len(), 2);
    assert_eq!(requested.revisions[1].receipt, "replacement_needs_reopen");
    assert_eq!(requested.revisions[0].submitted_at, at.to_rfc3339());
    assert_eq!(
        attachment(local.conn(), &learner, &attempt.id, 2, 0).unwrap(),
        b"b"
    );
    assert_eq!(
        history(&local, &learner, "en", "activity").unwrap().len(),
        1
    );
    delivery::replacement(&staff, &owner, &learner, "course", &attempt.id, at).unwrap();
    delivery::replacement(&staff, &owner, &learner, "course", &attempt.id, at).unwrap();
}

#[tokio::test]
async fn queued_work_requests_swarm_discovery_without_connected_peers() {
    use crate::p2p::{inbound::InboundDatabase, network::SwarmCommand, review_delivery::Client};
    use tokio::sync::mpsc;

    let key = SigningKey::from_bytes(&[34; 32]);
    let local = derive_did_key(&key).0;
    let db = profile(&SigningKey::from_bytes(&[35; 32]), true, TERMS);
    crate::outbound::tests::holder_aged(db.conn(), 30);
    db.conn()
        .execute(
            "INSERT OR REPLACE INTO app_settings(key,value) VALUES('identity.local_did',?1)",
            [&local],
        )
        .unwrap();
    let at = clock("2026-12-01T16:00:00Z");
    let attempt = start(&db, &local, "en", "activity", 1, Some(TERMS), "bundle", at).unwrap();
    save(&db, &local, &attempt.id, 1, &upload("YQ=="), false, at).unwrap();
    let db = InboundDatabase::detached(Arc::new(Mutex::new(Some(db))))
        .await
        .unwrap();
    let (tx, mut commands) = mpsc::channel(8);
    let (events, _rx) = mpsc::channel(8);
    let worker = tokio::spawn(
        Client::new(
            tx,
            libp2p::PeerId::random(),
            Arc::new(crate::crypto::did::test_hybrid(&key)),
            db,
            events,
        )
        .drive(),
    );
    let discovery = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(command) = commands.recv().await {
            match command {
                SwarmCommand::Peers { reply } => reply.send(vec![]).await.unwrap(),
                SwarmCommand::DiscoverPeers { .. } => return true,
                _ => (),
            }
        }
        false
    })
    .await;
    worker.abort();
    assert_eq!(discovery.ok(), Some(true));
}
