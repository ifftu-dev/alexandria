use super::*;
use crate::db::Database;

const MIRA: &str = "did:key:mira";
const THEO: &str = "did:key:theo";

fn family_db() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    db.conn().execute_batch("INSERT INTO local_identity (id,stake_address,payment_address,account_roles,birthdate)
        VALUES (1,'adult','addr','[\"learner\",\"parent\"]','1984-06-10');
        INSERT INTO guardian_child_identities(child_key,local_profile_id,display_name,accent_color,chart_pattern)
        VALUES ('did:key:mira','mira-local','Mira','copper','solid'),('did:key:theo','theo-local','Theo','copper','striped')").unwrap();
    db
}

#[test]
fn offline_children_work_before_any_guardian_link_exists() {
    let db = family_db();
    let members = list_children(db.conn()).unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(
        (&*members[0].display_name, &*members[0].cover.chart_pattern),
        ("Mira", "solid")
    );
    assert_eq!(
        (&*members[1].display_name, &*members[1].cover.chart_pattern),
        ("Theo", "striped")
    );
}

fn plan(conn: &Connection) {
    apply(
        conn,
        PlannerEdit::Plan {
            title: "Count buttons".into(),
            scheduled_day: "2026-12-07".parse().unwrap(),
            duration_minutes: 15,
            materials: vec!["buttons".into()],
            roles: vec![
                RoleInput {
                    child_key: MIRA.into(),
                    role_title: "Sort".into(),
                    role_prompt: "Find pairs".into(),
                },
                RoleInput {
                    child_key: THEO.into(),
                    role_title: "Count".into(),
                    role_prompt: "Count pairs".into(),
                },
            ],
        },
    )
    .unwrap();
}

fn week(conn: &Connection) -> PlannerWeek {
    read_week(conn, "2026-12-07".parse().unwrap()).unwrap()
}

#[test]
fn siblings_share_one_calendar_entry_and_one_duration_even_after_pairing() {
    let db = family_db();
    plan(db.conn());
    db.conn()
        .execute_batch(
            "INSERT INTO guardian_links(id,side,peer_did,peer_display_name,shared_key,status)
    VALUES('new-link','guardian','did:key:mira','Other name',X'00','active'),
          ('remote','guardian','did:key:kai','Kai',X'00','active'),
          ('pending','guardian','did:key:pending','Pending',X'00','pending'),
          ('paused','guardian','did:key:paused','Paused',X'00','paused'),
          ('revoked','guardian','did:key:revoked','Revoked',X'00','revoked'),
          ('other-adult','ward','did:key:adult','Adult',X'00','active')",
        )
        .unwrap();
    let w = week(db.conn());
    assert_eq!(w.children.len(), 3);
    assert_eq!(w.activities.len(), 1);
    assert_eq!(w.duration_minutes, 15);
    assert_eq!(w.activities[0].materials, ["buttons"]);
    assert_eq!(w.activities[0].participants.len(), 2);
    assert_eq!(w.activities[0].participants[0].child_key, MIRA);
    assert_eq!(
        w.children
            .iter()
            .find(|c| c.child_key == MIRA)
            .unwrap()
            .display_name,
        "Mira"
    );
}

#[test]
fn siblings_swap_roles_without_swapping_their_own_words() {
    let db = family_db();
    let conn = db.conn();
    plan(conn);
    let id = week(conn).activities.remove(0).id;
    apply(
        conn,
        PlannerEdit::Start {
            activity_id: id.clone(),
        },
    )
    .unwrap();
    receive_learner_choice(
        conn,
        MIRA,
        &LearnerRequest {
            id: Uuid::new_v4(),
            choice: LearnerChoice::Respond {
                activity_id: id.clone(),
                response: Response::AskForHelp,
                note: Some("Please count with me".into()),
            },
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::Swap {
            activity_id: id.clone(),
            first: MIRA.into(),
            second: THEO.into(),
        },
    )
    .unwrap();
    let activity = week(conn).activities.remove(0);
    assert_eq!(activity.status, "in_progress");
    assert_eq!(
        (
            &*activity.participants[0].child_key,
            &*activity.participants[0].role_title,
            &*activity.participants[0].role_prompt
        ),
        (MIRA, "Count", "Count pairs")
    );
    assert_eq!(activity.participants[1].role_title, "Sort");
    assert_eq!(
        activity.participants[0].learner_response.as_deref(),
        Some("ask_for_help")
    );
    assert_eq!(
        activity.participants[0].learner_note.as_deref(),
        Some("Please count with me")
    );
    assert_eq!(activity.participants[1].learner_note, None);
}

#[test]
fn one_end_leaves_quiet_roles_open_and_returning_next_week_adds_no_minutes() {
    let db = family_db();
    let conn = db.conn();
    plan(conn);
    let id = week(conn).activities.remove(0).id;
    apply(
        conn,
        PlannerEdit::Start {
            activity_id: id.clone(),
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::Finish {
            activity_id: id.clone(),
            child_key: MIRA.into(),
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::End {
            activity_id: id.clone(),
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::End {
            activity_id: id.clone(),
        },
    )
    .unwrap();
    let next = || read_week(conn, "2026-12-14".parse().unwrap()).unwrap();
    let waiting = next();
    assert_eq!(waiting.duration_minutes, 0);
    assert_eq!(waiting.carry_over.len(), 1);
    let sibling = &waiting.carry_over[0].participants[0];
    assert_eq!(
        (
            &*sibling.child_key,
            &*sibling.completion_state,
            &sibling.learner_response
        ),
        (THEO, "open", &None)
    );
    receive_learner_choice(
        conn,
        THEO,
        &LearnerRequest {
            id: Uuid::new_v4(),
            choice: LearnerChoice::Respond {
                activity_id: id.clone(),
                response: Response::ComeBackLater,
                note: None,
            },
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::Resume {
            activity_id: id.clone(),
            child_key: THEO.into(),
        },
    )
    .unwrap();
    receive_learner_choice(
        conn,
        THEO,
        &LearnerRequest {
            id: Uuid::new_v4(),
            choice: LearnerChoice::Respond {
                activity_id: id.clone(),
                response: Response::AskForHelp,
                note: Some("Count with me".into()),
            },
        },
    )
    .unwrap();
    let current = week(conn);
    assert_eq!(
        current.activities[0].participants[0].completion_state,
        "finished"
    );
    assert_eq!(
        current.activities[0].participants[1]
            .learner_response
            .as_deref(),
        Some("ask_for_help")
    );
    assert_eq!(current.activities[0].status, "ended");
    apply(
        conn,
        PlannerEdit::Finish {
            activity_id: id,
            child_key: THEO.into(),
        },
    )
    .unwrap();
    assert!(next().carry_over.is_empty());
    assert_eq!(week(conn).duration_minutes, 15);
}

#[test]
fn dated_observation_is_separate_from_the_childs_words_and_survives_pairing() {
    let db = family_db();
    let conn = db.conn();
    plan(conn);
    let id = week(conn).activities.remove(0).id;
    apply(
        conn,
        PlannerEdit::Start {
            activity_id: id.clone(),
        },
    )
    .unwrap();
    receive_learner_choice(
        conn,
        MIRA,
        &LearnerRequest {
            id: Uuid::new_v4(),
            choice: LearnerChoice::Respond {
                activity_id: id,
                response: Response::DoneForToday,
                note: Some("I made pairs".into()),
            },
        },
    )
    .unwrap();
    apply(
        conn,
        PlannerEdit::Observe {
            child_key: MIRA.into(),
            observed_on: "2026-12-08".parse().unwrap(),
            body: "Sorted by shape".into(),
        },
    )
    .unwrap();
    conn.execute_batch("INSERT INTO guardian_links(id,side,peer_did,shared_key,status) VALUES('new','guardian','did:key:mira',X'01','active')").unwrap();
    let w = week(conn);
    assert_eq!(w.children.len(), 2);
    assert_eq!(w.observations.len(), 1);
    let obs = &w.observations[0];
    assert_eq!(
        (&*obs.child_key, &*obs.observed_on, &*obs.body),
        (MIRA, "2026-12-08", "Sorted by shape")
    );
    assert_eq!(
        w.activities[0].participants[0].learner_note.as_deref(),
        Some("I made pairs")
    );
}

#[test]
fn proposals_need_the_other_person_and_keep_the_proposer_on_acceptance() {
    let db = family_db();
    let conn = db.conn();
    conn.execute_batch("INSERT INTO family_goals(id,child_key,title,authorship,proposed_by,is_private) VALUES('private','did:key:mira','Private notebook goal','learner_personal','learner',1)").unwrap();
    for (intent, title) in [
        (GoalIntent::AdultAssigned, "Adult work"),
        (GoalIntent::GuardianProposal, "Count shells"),
    ] {
        apply(
            conn,
            PlannerEdit::Goal {
                child_key: MIRA.into(),
                title: title.into(),
                intent,
            },
        )
        .unwrap();
    }
    assert!(apply(
        conn,
        PlannerEdit::Goal {
            child_key: MIRA.into(),
            title: "Forged".into(),
            intent: GoalIntent::LearnerPersonal
        }
    )
    .is_err());
    receive_learner_choice(
        conn,
        MIRA,
        &LearnerRequest {
            id: Uuid::new_v4(),
            choice: LearnerChoice::Propose {
                title: "Collect shells".into(),
            },
        },
    )
    .unwrap();
    let goals = week(conn).goals;
    assert_eq!(goals.len(), 3);
    for (title, by, kind) in [
        ("Collect shells", "learner", "learner_personal"),
        ("Adult work", "guardian", "adult_assigned"),
    ] {
        let g = goals.iter().find(|g| g.title == title).unwrap();
        assert_eq!((&*g.authorship, &*g.proposed_by), (kind, by));
    }
    for (title, proposer, other) in [
        ("Count shells", Actor::Guardian, Actor::Learner),
        ("Collect shells", Actor::Learner, Actor::Guardian),
    ] {
        let g = goals.iter().find(|g| g.title == title).unwrap();
        assert_eq!(g.status, "proposed");
        let agree = |actor| {
            apply(
                conn,
                PlannerEdit::AcceptGoal {
                    goal_id: g.id.clone(),
                    child_key: MIRA.into(),
                    actor,
                },
            )
        };
        assert!(agree(proposer).is_err());
        if matches!(other, Actor::Learner) {
            assert!(agree(other).is_err());
            receive_learner_choice(
                conn,
                MIRA,
                &LearnerRequest {
                    id: Uuid::new_v4(),
                    choice: LearnerChoice::Accept {
                        goal_id: g.id.clone(),
                    },
                },
            )
            .unwrap();
        } else {
            agree(other).unwrap();
        }
        let accepted = week(conn).goals.into_iter().find(|a| a.id == g.id).unwrap();
        assert_eq!(
            (&*accepted.status, &*accepted.authorship),
            ("active", "shared")
        );
        assert_eq!(accepted.proposed_by, g.proposed_by);
        assert!(accepted.learner_accepted && accepted.guardian_accepted);
    }
}

#[test]
fn unknown_children_roll_back_the_whole_plan_and_parent_permission_is_rechecked() {
    let db = family_db();
    let conn = db.conn();
    let edit: PlannerEdit = serde_json::from_value(serde_json::json!({
        "kind":"plan", "title":"Test", "scheduled_day":"2026-12-07", "duration_minutes":20,
        "materials":[], "roles":[
            {"child_key":MIRA,"role_title":"Sort","role_prompt":""},
            {"child_key":"absent","role_title":"Count","role_prompt":""}
        ]
    }))
    .unwrap();
    assert!(apply(conn, edit).is_err());
    assert!(week(conn).activities.is_empty());
    conn.execute(
        "UPDATE local_identity SET account_roles='[\"learner\"]'",
        [],
    )
    .unwrap();
    assert!(read_week(conn, "2026-12-07".parse().unwrap()).is_err());
    assert!(apply(
        conn,
        PlannerEdit::Observe {
            child_key: MIRA.into(),
            observed_on: "2026-12-07".parse().unwrap(),
            body: "No parent role".into()
        }
    )
    .is_err());
}

#[test]
fn local_goal_acceptance_crosses_two_unlocked_profiles_offline() {
    use crate::profile::ProfileManager;
    let dir = tempfile::tempdir().unwrap();
    let manager = ProfileManager::open(dir.path()).unwrap();
    let paths = manager.create_local_child("River", |_| Ok(())).unwrap();
    let (adult, adult_seal) = crate::crypto::did::test_sealing_identity(14);
    let (child, child_seal) = crate::crypto::did::test_sealing_identity(15);
    let (sibling, sibling_seal) = crate::crypto::did::test_sealing_identity(16);
    let child_did = child.short_did().clone();
    let adult_did = adult.short_did().clone();
    let parent = family_db();
    let conn = parent.conn();
    crate::crypto::key_registry::store_did_document(conn, child.long_did().as_str()).unwrap();
    crate::crypto::key_registry::store_did_document(conn, adult.long_did().as_str()).unwrap();
    crate::crypto::key_registry::store_did_document(conn, sibling.long_did().as_str()).unwrap();
    conn.execute("DELETE FROM guardian_child_identities", [])
        .unwrap();
    conn.execute("INSERT INTO guardian_child_identities(child_key,local_profile_id,display_name) VALUES(?,?,'River')",params![child_did.as_str(),paths.id.as_str()]).unwrap();
    apply(
        conn,
        PlannerEdit::Goal {
            child_key: child_did.0.clone(),
            title: "Plant beans".into(),
            intent: GoalIntent::GuardianProposal,
        },
    )
    .unwrap();
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    assert!(
        local::learner_exchange(&paths.root, &sibling, &sibling_seal, &adult_did, None).is_err()
    );
    let offer = local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None)
        .unwrap()
        .plan
        .goals
        .remove(0);
    assert!(offer.can_accept);
    let request = LearnerRequest {
        id: Uuid::new_v4(),
        choice: LearnerChoice::Accept { goal_id: offer.id },
    };
    // Even the adult who can decrypt this shared local exchange cannot supply
    // a learner signature when recording a response in the parent's planner.
    {
        let exchange = local::open_for_adult(
            &paths.root,
            &adult_seal,
            &adult_did,
            adult.long_did().as_str(),
            &child_did,
            child.identity_keys(),
            false,
        )
        .unwrap();
        exchange
            .conn()
            .execute(
                "INSERT INTO choices(id,data,signature) VALUES(?,?,zeroblob(64))",
                params![
                    request.id.to_string(),
                    serde_json::to_string(&request).unwrap()
                ],
            )
            .unwrap();
    }
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    assert!(!week(conn).goals[0].learner_accepted);
    let request = LearnerRequest {
        id: Uuid::new_v4(),
        ..request
    };
    assert_eq!(
        local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, Some(&request))
            .unwrap()
            .waiting,
        1
    );
    assert!(!week(conn).goals[0].learner_accepted);
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    assert!(week(conn).goals[0].learner_accepted);
    assert_eq!(week(conn).goals[0].authorship, "shared");
    assert_eq!(
        local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None)
            .unwrap()
            .waiting,
        0
    );
    let proposal = LearnerRequest {
        id: Uuid::new_v4(),
        choice: LearnerChoice::Propose {
            title: "Before the pause".into(),
        },
    };
    local::learner_exchange(
        &paths.root,
        &child,
        &child_seal,
        &adult_did,
        Some(&proposal),
    )
    .unwrap();
    conn.execute(
        "INSERT INTO guardian_links(id,side,peer_did,shared_key,status) VALUES('local-link','guardian',?,zeroblob(32),'paused')",
        [child_did.as_str()]
    ).unwrap();
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    assert!(local::owners(&paths.root, &child, &child_seal)
        .unwrap()
        .is_empty());
    conn.execute(
        "UPDATE guardian_links SET status='active' WHERE id='local-link'",
        [],
    )
    .unwrap();
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    assert!(week(conn)
        .goals
        .iter()
        .all(|g| g.title != "Before the pause"));
}

#[test]
fn local_planner_rejects_legacy_unsealed_db_wrong_version_and_tampered_key_envelope() {
    use crate::profile::ProfileManager;
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    let manager = ProfileManager::open(dir.path()).unwrap();
    let paths = manager.create_local_child("Legacy", |_| Ok(())).unwrap();
    let (adult, adult_seal) = crate::crypto::did::test_sealing_identity(21);
    let (child, child_seal) = crate::crypto::did::test_sealing_identity(22);
    let adult_did = adult.short_did().clone();
    let child_did = child.short_did().clone();
    let fp = adult_did.as_str().strip_prefix("did:peer:4").unwrap();
    let plans_dir = paths.root.join("family-plans");
    std::fs::create_dir_all(&plans_dir).unwrap();

    // 1. Legacy static-DH DB without a `.key` envelope must be refused by both sides.
    let db_path = plans_dir.join(fp).with_extension("db");
    let key_path = plans_dir.join(fp).with_extension("key");
    std::fs::write(&db_path, b"legacy-sqlcipher-bytes").unwrap();
    assert!(local::open_for_adult(
        &paths.root,
        &adult_seal,
        &adult_did,
        adult.long_did().as_str(),
        &child_did,
        child.identity_keys(),
        true,
    )
    .is_err());
    assert!(local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None).is_err());

    // 2. Fresh v2 creation succeeds; tampering with the envelope version or X-Wing bytes fails.
    std::fs::remove_file(&db_path).unwrap();
    let parent = family_db();
    let conn = parent.conn();
    crate::crypto::key_registry::store_did_document(conn, child.long_did().as_str()).unwrap();
    conn.execute("DELETE FROM guardian_child_identities", [])
        .unwrap();
    conn.execute(
        "INSERT INTO guardian_child_identities(child_key,local_profile_id,display_name) VALUES(?,?,'Legacy')",
        params![child_did.as_str(), paths.id.as_str()],
    )
    .unwrap();
    local::sync_parent(conn, &manager, &adult, &adult_seal).unwrap();
    let original_key_json = std::fs::read_to_string(&key_path).unwrap();

    // Wrong version (v1) rejected.
    let mut v1: serde_json::Value = serde_json::from_str(&original_key_json).unwrap();
    v1["version"] = serde_json::json!(1);
    std::fs::write(&key_path, serde_json::to_vec(&v1).unwrap()).unwrap();
    assert!(local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None).is_err());

    // Tampered X-Wing ciphertext rejected.
    let mut tampered: serde_json::Value = serde_json::from_str(&original_key_json).unwrap();
    let mut raw = base64::engine::general_purpose::STANDARD
        .decode(tampered["child_sealed_key"].as_str().unwrap())
        .unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 0xff;
    tampered["child_sealed_key"] =
        serde_json::json!(base64::engine::general_purpose::STANDARD.encode(raw));
    std::fs::write(&key_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    assert!(local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None).is_err());

    // Restore valid envelope: child opens, but wrong recipient key fails.
    std::fs::write(&key_path, &original_key_json).unwrap();
    assert!(local::learner_exchange(&paths.root, &child, &child_seal, &adult_did, None).is_ok());
    let wrong_seal = x_wing::DecapsulationKey::from([0x99u8; 32]);
    assert!(local::learner_exchange(&paths.root, &child, &wrong_seal, &adult_did, None).is_err());
    // Ed25519 identity key bytes cannot decapsulate the planner DB key either.
    let ed_as_seal = x_wing::DecapsulationKey::from(child.ed25519().to_bytes());
    assert!(local::learner_exchange(&paths.root, &child, &ed_as_seal, &adult_did, None).is_err());
}
