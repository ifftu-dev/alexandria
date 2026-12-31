use super::*;
use crate::db::Database;
use crate::p2p::network::{P2pNode, SwarmCommand};
use crate::profile::scope::{Admission, ProfileLease};
use std::sync::{Arc, Mutex};

fn family_db() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO local_identity (id, stake_address, payment_address)
        VALUES (1,'stake-family','addr-family')",
        )
        .unwrap();
    db
}

fn link(db: &Database, id: &str, side: &str, peer: libp2p::PeerId, key: u8) {
    db.conn().execute("INSERT INTO guardian_links (id, side, peer_did, peer_peer_id, shared_key, status, linked_from)
        VALUES (?1,?2,'did:key:family',?3,?4,'active','2025-01-01T00:00:00Z')",
        rusqlite::params![id, side, peer.to_string(), [key;32].as_slice()]).unwrap();
}

fn executor(db: Database) -> (DatabaseExecutor, ProfileLease) {
    let admission = Admission::default();
    let ticket = admission.begin_start(&admission.revision()).unwrap();
    assert!(admission.open(&ticket));
    (
        DatabaseExecutor::new(Arc::new(Mutex::new(Some(db)))),
        admission.admit(&ticket).unwrap(),
    )
}

fn invite() -> invite_codec::GuardianInvite {
    let learner = Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(&[12; 32]));
    invite_codec::GuardianInvite {
        child_did: learner.did().as_str().to_owned(),
        child_stake_address: "child-stake".into(),
        child_peer_id: libp2p::PeerId::random().to_string(),
        addresses: vec![],
        shared_key: [8; 32],
        display_name: Some("River".into()),
    }
}

#[test]
fn an_invitation_is_accepted_on_an_active_adult_parents_profile_only() {
    let db = family_db();
    let conn = db.conn();
    let issuer = Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(&[11; 32]));
    let this_year = chrono::Utc::now().format("%Y").to_string();
    let minor = format!("{}-01-01", this_year.parse::<i32>().unwrap() - 15);
    let parent = r#"["learner","parent"]"#;
    let accept = |birthdate: Option<&str>, roles: &str, activation: &str| {
        conn.execute(
            "UPDATE local_identity SET birthdate = ?1, account_roles = ?2, activation_state = ?3",
            rusqlite::params![birthdate, roles, activation],
        )
        .unwrap();
        record_adult_offer(conn, &issuer, &invite(), "code", "2026-06-01T12:00:00Z")
    };
    for refused in [
        accept(Some(&minor), parent, "active"),
        accept(Some("1985-04-02"), parent, "pending_guardian"),
        accept(Some("1985-04-02"), r#"["learner"]"#, "active"),
        accept(None, parent, "active"),
        accept(Some("unknown"), parent, "active"),
    ] {
        assert!(refused.is_err());
    }
    let recorded: i64 = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM guardian_links) + (SELECT COUNT(*) FROM credentials)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 0);
    assert!(accept(Some("1985-04-02"), parent, "active").is_ok());
}

#[test]
fn reentering_the_same_code_reuses_the_adults_original_named_offer() {
    use ed25519_dalek::SigningKey;
    let db = family_db();
    let conn = db.conn();
    conn.execute(
        "UPDATE local_identity SET display_name='Sam', birthdate='1985-04-02', \
         account_roles='[\"learner\",\"parent\"]'",
        [],
    )
    .unwrap();
    let issuer = Issuer::from_key(SigningKey::from_bytes(&[11; 32]));
    let invite = invite();
    let first =
        record_adult_offer(conn, &issuer, &invite, "test-code", "2026-06-01T12:00:00Z").unwrap();
    conn.execute("UPDATE local_identity SET display_name='Renamed'", [])
        .unwrap();
    assert_eq!(
        first,
        record_adult_offer(conn, &issuer, &invite, "test-code", "2026-06-02T12:00:00Z").unwrap()
    );
    let (name,count): (String,i64) = conn.query_row("SELECT offer_adult_name,(SELECT COUNT(*) FROM credentials) FROM guardian_links WHERE id=?", [first.0], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
    assert_eq!((name.as_str(), count), ("Sam", 1));
}

#[tokio::test]
async fn enqueue_failure_is_reported_after_the_other_adult_is_processed() {
    let ward = family_db();
    for id in ["A", "B"] {
        link(&ward, id, "ward", libp2p::PeerId::random(), 1);
    }
    ward.conn()
        .execute_batch(
            "INSERT INTO courses(id,title,author_address) VALUES('course','A new course','stake');
      INSERT INTO enrollments(id,course_id) VALUES ('en','course');
      CREATE TRIGGER no_a BEFORE INSERT ON guardian_outbox WHEN NEW.link_id='A'
      BEGIN SELECT RAISE(ABORT,'fixture enqueue failure'); END;",
        )
        .unwrap();
    let (db, lease) = executor(ward);
    let offline = Arc::new(tokio::sync::Mutex::new(None));
    let error = guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &offline)
        .await
        .unwrap_err();
    assert!(error.contains("fixture enqueue failure"));
    let queued = db
        .execute(DatabaseWorkload::Learner, lease, "test.queue", |db| {
            proto::list_outbox(db.conn(), Some("B"))
        })
        .await
        .unwrap();
    assert!(!queued.is_empty());
}

#[tokio::test]
async fn sync_on_reconnect_learns_offline_revocation_before_sending_any_activity() {
    let ward = family_db();
    let a = family_db();
    let b = family_db();
    let peer_a = libp2p::PeerId::random();
    let peer_b = libp2p::PeerId::random();
    let child_peer = libp2p::PeerId::random();
    link(&ward, "A", "ward", peer_a, 1);
    link(&ward, "B", "ward", peer_b, 2);
    link(&a, "A", "guardian", child_peer, 1);
    link(&b, "B", "guardian", child_peer, 2);
    ward.conn().execute_batch("INSERT INTO courses (id,title,author_address) VALUES ('course','New lesson','stake-author');
        INSERT INTO enrollments (id,course_id) VALUES ('enrollment','course')").unwrap();
    for id in ["A", "B"] {
        proto::enqueue_recipient_activity(ward.conn(), id).unwrap();
    }
    proto::revoke_local_link(a.conn(), "A").unwrap();

    let (db, lease) = executor(ward);
    let (node, mut wire) = P2pNode::test_transport();
    let handle = Arc::new(tokio::sync::Mutex::new(Some(node)));
    let sync = guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle);
    let receiver = async {
        while let Some(SwarmCommand::SendGuardianRequest {
            peer,
            request,
            reply,
            ..
        }) = wire.recv().await
        {
            let adult = if peer == peer_a {
                assert!(!matches!(
                    request,
                    GuardianRequest::ActivityPush { .. } | GuardianRequest::ShareItem { .. }
                ));
                &a
            } else {
                assert_eq!(peer, peer_b);
                &b
            };
            reply
                .send(Ok(proto::handle_guardian_request(
                    adult.conn(),
                    &child_peer.to_string(),
                    &request,
                )))
                .unwrap();
        }
    };
    tokio::pin!(receiver);
    tokio::select! {
        result = sync => { assert_eq!(result.unwrap(), 2); }
        () = &mut receiver => panic!("transport closed"),
    }
    assert!(proto::list_activity_items(a.conn(), "A")
        .unwrap()
        .is_empty());
    assert_eq!(proto::list_activity_items(b.conn(), "B").unwrap().len(), 2);
    db.execute(DatabaseWorkload::Learner, lease, "test.outbox", |db| {
        assert!(proto::list_outbox(db.conn(), Some("A"))?
            .iter()
            .all(|item| item.status == "discarded"));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn in_flight_pull_is_dropped_after_pause_revoke_or_pause_and_resume() {
    for transition in ["pause", "revoke", "resume"] {
        let adult = family_db();
        let child = family_db();
        let peer = libp2p::PeerId::random();
        link(&adult, "A", "guardian", peer, 1);
        link(&child, "A", "ward", libp2p::PeerId::random(), 1);
        child.conn().execute_batch("INSERT INTO courses (id,title,author_address) VALUES ('course','Before the change','stake-author');
            INSERT INTO enrollments (id,course_id) VALUES ('enrollment','course')").unwrap();
        let (db, lease) = executor(adult);
        let (node, mut wire) = P2pNode::test_transport();
        let handle = Arc::new(tokio::sync::Mutex::new(Some(node)));
        let peer_str = peer.to_string();
        let pull = pull_from_ward(
            &db,
            &lease,
            DatabaseWorkload::Learner,
            &handle,
            "A",
            &[1; 32],
            &peer_str,
        );
        let transport = async {
            while let Some(SwarmCommand::SendGuardianRequest { request, reply, .. }) =
                wire.recv().await
            {
                let response = proto::handle_guardian_request(child.conn(), "adult", &request);
                if matches!(request, GuardianRequest::ActivityPull { .. }) {
                    db.execute(
                        DatabaseWorkload::Learner,
                        lease.clone(),
                        "test.change",
                        move |db| {
                            if transition == "revoke" {
                                proto::revoke_local_link(db.conn(), "A")?;
                            } else {
                                for action in ["paused", "resumed"]
                                    .iter()
                                    .take(if transition == "resume" { 2 } else { 1 })
                                {
                                    let notice = proto::LinkAccessNotice {
                                        idempotency_key: action.to_string(),
                                        action: action.to_string(),
                                        effective_at: proto::now_utc_rfc3339(),
                                        notice_text: action.to_string(),
                                    };
                                    let response = proto::handle_guardian_request(
                                        db.conn(),
                                        "child",
                                        &GuardianRequest::AccessNotice {
                                            link_id: "A".into(),
                                            sealed: proto::seal(&[1; 32], &notice)?,
                                        },
                                    );
                                    assert!(matches!(
                                        response,
                                        GuardianResponse::Acknowledged { .. }
                                    ));
                                }
                            }
                            Ok(())
                        },
                    )
                    .await
                    .unwrap();
                    reply.send(Ok(response)).unwrap();
                    return;
                }
                reply.send(Ok(response)).unwrap();
            }
        };
        let _ = tokio::join!(pull, transport);
        db.execute(DatabaseWorkload::Learner, lease, "test.store", move |db| {
            assert!(
                !proto::list_activity_items(db.conn(), "A")?
                    .iter()
                    .any(|item| item.title == "Before the change"),
                "{transition}"
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn waiting_push_rechecks_local_access_when_transport_becomes_available() {
    for transition in ["pause", "revoke", "resume"] {
        let ward = family_db();
        let adult = family_db();
        let peer = libp2p::PeerId::random();
        link(&ward, "A", "ward", peer, 1);
        link(&adult, "A", "guardian", libp2p::PeerId::random(), 1);
        ward.conn()
            .execute_batch(
                "INSERT INTO courses(id,title,author_address) VALUES ('c','Queued lesson','stake');
            INSERT INTO enrollments(id,course_id) VALUES ('en','c')",
            )
            .unwrap();
        proto::enqueue_recipient_activity(ward.conn(), "A").unwrap();
        let (db, lease) = executor(ward);
        let (node, mut wire) = P2pNode::test_transport();
        let handle = Arc::new(tokio::sync::Mutex::new(Some(node)));
        let peer_str = peer.to_string();
        let drain = drain_outbox_for_link(
            &db,
            &lease,
            DatabaseWorkload::Learner,
            &handle,
            "A",
            &peer_str,
        );
        let transport = async {
            let Some(SwarmCommand::SendGuardianRequest { request, reply, .. }) = wire.recv().await
            else {
                panic!("missing access check")
            };
            assert!(matches!(request, GuardianRequest::CheckAccess { .. }));
            // Queue for the node while the request holds it. Tokio's FIFO mutex gives us
            // the transport before the worker can dispatch any of the pending activity.
            let wait = handle.lock();
            tokio::pin!(wait);
            assert!(futures::poll!(&mut wait).is_pending());
            reply
                .send(Ok(proto::handle_guardian_request(
                    adult.conn(),
                    "child",
                    &request,
                )))
                .unwrap();
            let guard = wait.await;
            db.execute(
                DatabaseWorkload::Learner,
                lease.clone(),
                "test.transition",
                move |db| {
                    match transition {
                        "revoke" => {
                            proto::revoke_local_link(db.conn(), "A")?;
                        }
                        "pause" => proto::pause_link(db.conn(), "A", None)?,
                        _ => {
                            proto::pause_link(db.conn(), "A", None)?;
                            proto::resume_link(db.conn(), "A")?;
                        }
                    }
                    Ok(())
                },
            )
            .await
            .unwrap();
            drop(guard);
            if let Some(SwarmCommand::SendGuardianRequest { request, .. }) = wire.recv().await {
                panic!("unexpected delivery after {transition}: {request:?}");
            }
        };
        tokio::pin!(transport);
        tokio::select! {
            r = drain => assert_eq!(r.unwrap(), 0),
            () = &mut transport => panic!("transport closed"),
        }
    }
}

#[tokio::test]
async fn revoked_link_retries_after_lost_ack_and_stops_once_acknowledged() {
    let adult = family_db();
    let ward = family_db();
    let peer = libp2p::PeerId::random();
    link(&adult, "A", "guardian", peer, 1);
    link(&ward, "A", "ward", libp2p::PeerId::random(), 1);
    proto::revoke_local_link(adult.conn(), "A").unwrap();
    let (db, lease) = executor(adult);
    let handle = Arc::new(tokio::sync::Mutex::new(None));
    // Both the immediate notification and the offline sync may fail.
    guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle)
        .await
        .unwrap();
    let (node, mut wire) = P2pNode::test_transport();
    *handle.lock().await = Some(node);
    for lose_ack in [true, false] {
        let receive = async {
            let Some(SwarmCommand::SendGuardianRequest { request, reply, .. }) = wire.recv().await
            else {
                panic!("expected revoke")
            };
            assert!(matches!(request, GuardianRequest::Revoke { .. }));
            let ack = proto::handle_guardian_request(ward.conn(), "adult", &request);
            assert!(matches!(ack, GuardianResponse::Merged { .. }));
            if !lose_ack {
                reply.send(Ok(ack)).unwrap();
            }
        };
        let (result, ()) = tokio::join!(
            guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle),
            receive
        );
        result.unwrap();
    }
    tokio::select! {
        result = guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle) => { result.unwrap(); }
        request = wire.recv() => panic!("acknowledged revoke sent again: {}", request.is_some())
    }
}

#[tokio::test]
async fn link_and_pull_send_no_data_request_when_negotiation_fails() {
    for request in [
        GuardianRequest::Link {
            code_hash: "fixture".into(),
            link_id: "A".into(),
            guardian_did: "adult".into(),
            guardian_stake_address: "stake".into(),
            guardian_display_name: None,
            guardian_vc_json: "{}".into(),
        },
        GuardianRequest::ActivityPull {
            link_id: "A".into(),
            sealed_marker: vec![],
        },
    ] {
        let (node, mut wire) = P2pNode::test_transport();
        let receiver = async {
            let Some(SwarmCommand::SendGuardianRequest { request, reply, .. }) = wire.recv().await
            else {
                panic!("missing negotiation")
            };
            assert!(matches!(request, GuardianRequest::SanitizedProtocol));
            reply
                .send(Ok(GuardianResponse::Error("unsupported".into())))
                .unwrap();
        };
        let (result, ()) = tokio::join!(
            node.guardian_request(libp2p::PeerId::random(), request),
            receiver
        );
        assert!(result.is_err());
        assert!(wire.try_recv().is_err());
    }
}

#[tokio::test]
async fn resumed_adult_receives_only_new_work_through_notice_and_sync() {
    let ward = family_db();
    let adult = family_db();
    let peer = libp2p::PeerId::random();
    link(&ward, "A", "ward", peer, 1);
    link(&adult, "A", "guardian", libp2p::PeerId::random(), 1);
    proto::pause_link_at(ward.conn(), "A", Some("private"), "2026-05-10T09:59:00Z").unwrap();
    let (db, lease) = executor(ward);
    let (node, mut wire) = P2pNode::test_transport();
    let handle = Arc::new(tokio::sync::Mutex::new(Some(node)));
    let deliver = async {
        while let Some(SwarmCommand::SendGuardianRequest { request, reply, .. }) = wire.recv().await
        {
            if let GuardianRequest::ActivityPush { sealed, .. } = &request {
                let payload: GuardianActivityPayload = proto::open(&[1; 32], sealed).unwrap();
                assert!(payload
                    .items
                    .iter()
                    .all(|item| item.source_entity_id != "during"));
            }
            reply
                .send(Ok(proto::handle_guardian_request(
                    adult.conn(),
                    "child",
                    &request,
                )))
                .unwrap();
        }
    };
    let exercise = async {
        guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle)
            .await
            .unwrap();
        assert!(proto::list_activity_items(adult.conn(), "A")
            .unwrap()
            .iter()
            .any(|item| item.item_kind == "pause_notice"));
        db.execute(DatabaseWorkload::Learner, lease.clone(), "test.resume", |db| {
            let conn = db.conn();
            conn.execute_batch("INSERT INTO courses (id,title,author_address) VALUES ('one','Paused lesson','stake'),('two','New lesson','stake');
                INSERT INTO enrollments(id, course_id, enrolled_at, updated_at) VALUES ('during','one','2026-05-10 10:00:00','2026-05-10 10:00:00')").unwrap();
            proto::resume_link_at(conn, "A","2026-05-10T10:00:00.432100Z")?;
            conn.execute_batch("INSERT INTO enrollments(id,course_id,enrolled_at,updated_at) VALUES ('after','two','2026-05-10 10:00:00','2026-05-10 10:00:00')").unwrap();
            Ok(())
        }).await.unwrap();
        guardian_sync_all(&db, &lease, DatabaseWorkload::Learner, &handle)
            .await
            .unwrap();
        let items = proto::list_activity_items(adult.conn(), "A").unwrap();
        assert!(items.iter().any(|item| item.item_kind == "resume_notice"));
        assert!(items.iter().any(|item| item.title == "New lesson"));
        assert!(!items
            .iter()
            .any(|item| item.title == "Paused lesson" || item.source_entity_id == "during"));
    };
    tokio::select! {
        () = exercise => {}
        () = deliver => panic!("transport closed"),
    }
}

#[test]
fn guardian_notebook_cover_follows_the_confirmed_link_across_updates() {
    use crate::domain::guardian::NotebookCover;
    use crate::guardian_notebooks as books;
    let ward = family_db();
    let adult = family_db();
    link(&ward, "A", "ward", libp2p::PeerId::random(), 1);

    ward.conn()
        .execute(
            "INSERT INTO app_settings(key,value) VALUES ('identity.local_did','did:key:family')",
            [],
        )
        .unwrap();
    adult.conn().execute("INSERT INTO guardian_child_identities(child_key,local_profile_id,display_name) VALUES ('did:key:family','local-id','Ada')", []).unwrap();
    adult.conn().execute_batch("UPDATE guardian_child_identities SET cover_preset='stars';
        INSERT INTO family_activities(id,title,scheduled_day) VALUES ('plan','Leaf study','2026-02-02');
        INSERT INTO family_activity_participants(activity_id,child_key,role_title) VALUES ('plan','did:key:family','Draw a leaf')").unwrap();
    adult
        .conn()
        .execute(
            "UPDATE local_identity SET account_roles=?1, birthdate='1990-01-01' WHERE id=1",
            [r#"["learner","parent"]"#],
        )
        .unwrap();
    let local = books::local_notebooks(adult.conn()).unwrap();
    assert_eq!(local.len(), 1);
    assert_eq!(local[0].child_key, "did:key:family");
    assert_eq!(local[0].cover.cover_preset, "stars");
    link(&adult, "A", "guardian", libp2p::PeerId::random(), 1);
    let pairing = proto::build_initial_link_payload(ward.conn()).unwrap();
    proto::apply_activity_payload(adult.conn(), "A", &pairing).unwrap();
    assert!(books::local_notebooks(adult.conn()).unwrap().is_empty());
    assert_eq!(
        books::notebook(adult.conn(), "A")
            .unwrap()
            .display_name
            .as_deref(),
        Some("Ada")
    );
    assert_eq!(
        books::notebook(adult.conn(), "A")
            .unwrap()
            .cover
            .cover_preset,
        "stars"
    );
    let week =
        crate::domain::family_planner::read_week(adult.conn(), "2026-02-02".parse().unwrap())
            .unwrap();
    let week = serde_json::to_value(week).unwrap();
    assert_eq!(week["children"].as_array().unwrap().len(), 1);
    assert_eq!(week["children"][0]["child_key"], "did:key:family");
    let role = &week["activities"][0]["participants"][0];
    assert_eq!(role["child_key"], "did:key:family");
    assert_eq!(role["role_title"], "Draw a leaf");
    let mut cover = NotebookCover {
        cover_preset: "garden".into(),
        cover_story: "My seeds".into(),
        accent_color: "teal".into(),
        chart_pattern: "dotted".into(),
        cover_image: None,
    };
    books::save_own_cover(ward.conn(), &cover).unwrap();
    let first = proto::build_recipient_payload(ward.conn(), "A").unwrap();
    proto::apply_activity_payload(adult.conn(), "A", &first).unwrap();
    cover.chart_pattern = "striped".into();
    books::save_own_cover(ward.conn(), &cover).unwrap();
    let newer = proto::build_recipient_payload(ward.conn(), "A").unwrap();
    proto::apply_activity_payload(adult.conn(), "A", &newer).unwrap();
    proto::apply_activity_payload(adult.conn(), "A", &first).unwrap();
    assert_eq!(books::notebook(adult.conn(), "A").unwrap().cover, cover);
    assert_eq!(books::own_cover(ward.conn()).unwrap(), cover);
    let profile: String = adult.conn().query_row("SELECT local_profile_id FROM guardian_child_identities WHERE child_key='did:key:family' AND link_id='A'", [], |r| r.get(0)).unwrap();
    assert_eq!(profile, "local-id");
}

#[test]
fn guardian_notebook_uses_only_this_recipients_received_evidence() {
    use crate::guardian_notebooks::notebook;
    let db = family_db();
    for id in ["A", "B"] {
        link(&db, id, "guardian", libp2p::PeerId::random(), 1);
    }
    db.conn().execute_batch("INSERT INTO learner_saved_questions(id,question_text) VALUES ('private','Compare thirds and sixths');
        INSERT INTO guardian_activity_items(id,link_id,idempotency_key,item_kind,source_entity_id,title,summary,evidence_level,payload_json,occurred_at)
        VALUES ('score','A','one','assessment_outcome','1','Fractions','3 of 5','score_only','{\"score\":0.6}','2026-02-01'),
               ('detail','B','two','assessment_outcome','1','Fractions','3 of 5','evidence','{\"feedback\":\"Compared halves and quarters. Try comparing thirds and sixths.\"}','2026-02-02')").unwrap();
    let a = notebook(db.conn(), "A").unwrap().recommendation.unwrap();
    assert_eq!(a.evidence.id, "score");
    assert_eq!(a.evidence.summary, "3 of 5");
    assert_eq!(a.activity, "review_together");
    let b = notebook(db.conn(), "B").unwrap().recommendation.unwrap();
    assert_eq!(b.activity, "paper_strips");
    assert_eq!(b.evidence.id, "detail");
    db.conn()
        .execute(
            "UPDATE guardian_activity_items SET payload_json=?1 WHERE id='detail'",
            [r#"{"feedback":"Next month the class will cover thirds and sixths."}"#],
        )
        .unwrap();
    assert_eq!(
        notebook(db.conn(), "B")
            .unwrap()
            .recommendation
            .unwrap()
            .activity,
        "review_together"
    );
}

#[test]
fn guardian_notebook_keeps_the_requested_help_first_and_dates_real_receipts() {
    use crate::guardian_notebooks::notebook;
    let db = family_db();
    for id in ["A", "B"] {
        link(&db, id, "guardian", libp2p::PeerId::random(), 1);
    }
    db.conn().execute_batch(
        "UPDATE guardian_links SET last_sync_at='2026-06-10 10:00:00';
         INSERT INTO guardian_activity_items
         (id,link_id,idempotency_key,item_kind,source_entity_id,title,summary,evidence_level,payload_json,occurred_at,received_at) VALUES
         ('drawing','A','leaf','share_item','leaf','Leaf sketch','','shared_item','{}','2026-06-04','2026-06-05 12:30:00'),
         ('help','A','help','help_request','h','','Please check in','help_request','{}','2026-06-01','2026-06-02 09:00:00'),
         ('other','B','urgent','help_request','h','','For another adult','help_request','{}','2026-06-09','2026-06-09 08:00:00');",
    ).unwrap();
    let received = notebook(db.conn(), "A").unwrap();
    assert_eq!(received.highlight.unwrap().id, "help");
    assert_eq!(
        received.last_received_at.as_deref(),
        Some("2026-06-05 12:30:00")
    );
    db.conn()
        .execute(
            "UPDATE guardian_activity_items SET seen_at='2026-06-05' WHERE id='help'",
            [],
        )
        .unwrap();
    assert_eq!(
        notebook(db.conn(), "A").unwrap().highlight.unwrap().id,
        "drawing"
    );
}
