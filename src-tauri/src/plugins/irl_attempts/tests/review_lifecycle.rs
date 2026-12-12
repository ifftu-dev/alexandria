use super::*;

fn staff(db: &Database) -> (ed25519_dalek::SigningKey, String, String) {
    use crate::crypto::did::test_did as derive_did_key;
    use ed25519_dalek::SigningKey;
    let owner = SigningKey::from_bytes(&[12; 32]);
    let owner_did = derive_did_key(&owner).as_str().to_owned();
    let ta = derive_did_key(&SigningKey::from_bytes(&[13; 32]))
        .as_str()
        .to_owned();
    db.conn()
        .execute(
            "UPDATE courses SET creator_did=?1 WHERE id='course'",
            [&owner_did],
        )
        .unwrap();
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&owner),
        "course",
        &ta,
        crate::domain::course_staff::CourseStaffRole::TeachingAssistant,
        false,
    )
    .unwrap();
    (owner, owner_did, ta)
}

fn submitted(db: &Database) -> Attempt {
    let at = clock("2026-12-01T16:59:00Z");
    let a = start(
        db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    save(db, "learner", &a.id, 1, &upload("aGVsbG8="), false, at)
        .unwrap()
        .attempt
}

#[test]
fn staff_queue_only_lists_complete_received_attempts_without_disclosing_evidence() {
    use crate::plugins::irl_review::pending_queue;
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (_, _, ta) = staff(&db);
    let a = submitted(&db);
    assert!(pending_queue(db.conn(), &ta, None).unwrap().is_empty());
    let job = pending(db.conn()).unwrap().remove(0);
    record_staff_receipt(db.conn(), &job, clock("2026-12-01T17:15:00Z")).unwrap();
    let queue = pending_queue(db.conn(), &ta, None).unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].id, a.id);
    assert_eq!(queue[0].activity_title, "Upload");
    let json = serde_json::to_string(&queue).unwrap();
    assert!(!json.contains("learner") && !json.contains("wiring") && !json.contains("Measured"));
}

#[test]
fn staff_claim_limits_evidence_to_received_revisions_and_tracks_reassignment_and_revocation() {
    use super::review::{self, StaffAction as Action};
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (key, owner, ta) = staff(&db);
    let a = submitted(&db);
    let act = |actor: &str, action| review::act(&db, actor, "course", &a.id, action);
    assert!(act(&ta, Action::Claim).is_err());
    let job = pending(db.conn()).unwrap().remove(0);
    record_staff_receipt(db.conn(), &job, clock("2026-12-01T17:15:00Z")).unwrap();
    assert!(act(&ta, Action::Open).is_err());
    assert!(review::act(&db, &ta, "another-course", &a.id, Action::Claim).is_err());
    let result = act(&ta, Action::Claim).unwrap();
    assert_eq!(result.reviewer_did.as_deref(), Some(ta.as_str()));
    assert_eq!(result.attempt.config.prompt, "Explain the circuit.");
    assert_eq!(
        result.attempt.revisions[0].received_at,
        Some(clock("2026-12-01T17:15:00Z").to_rfc3339())
    );
    assert_eq!(
        review::read_attachment(&db, &ta, "course", &a.id, 1, 0).unwrap(),
        b"hello"
    );
    assert!(act(
        &ta,
        Action::Assign {
            reviewer_did: owner.clone()
        }
    )
    .is_err());
    act(
        &owner,
        Action::Assign {
            reviewer_did: owner.clone(),
        },
    )
    .unwrap();
    assert!(review::read_attachment(&db, &ta, "course", &a.id, 1, 0).is_err());
    act(
        &owner,
        Action::Assign {
            reviewer_did: ta.clone(),
        },
    )
    .unwrap();
    let (_, changes) = crate::course_staff::remove_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
    )
    .unwrap();
    assert_eq!(changes[0].attempt_id.as_ref(), Some(&a.id));
    assert_eq!(
        act(&owner, Action::Open).unwrap().reviewer_did.as_deref(),
        Some(owner.as_str())
    );
    assert!(act(&ta, Action::Open).is_err());
}

#[test]
fn claimed_reviewer_recovers_rubric_and_evidence_position_without_exposing_staff_work() {
    use review::{act, StaffAction::*};
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("profile.db");
    let db = Database::open_encrypted(&path, &[7; 32]).unwrap();
    seed(&db);
    let (_, owner, ta) = staff(&db);
    let a = submitted(&db);
    let job = pending(db.conn()).unwrap().remove(0);
    record_staff_receipt(db.conn(), &job, clock("2026-12-01T17:15:00Z")).unwrap();
    act(&db, &ta, "course", &a.id, Claim).unwrap();
    let draft: review::Draft = serde_json::from_value(serde_json::json!({
        "revision":1,"base_version":0,"viewport":{"file":0,"offset":200},"criterion":"flow",
        "marks":{"flow":"pass"},"feedback":"Unsent praise","private_note":"Private reminder"
    }))
    .unwrap();
    act(
        &db,
        &ta,
        "course",
        &a.id,
        SaveDraft {
            draft: draft.clone(),
        },
    )
    .unwrap();
    act(
        &db,
        &ta,
        "course",
        &a.id,
        Note {
            text: "Second opinion needed".into(),
        },
    )
    .unwrap();
    act(
        &db,
        &ta,
        "course",
        &a.id,
        FlagTimestamp {
            revision: 1,
            clock: review::TimestampField::SubmittedAt,
            reason: "Clock was inaccurate".into(),
        },
    )
    .unwrap();
    drop(db);
    let db = Database::open_encrypted(&path, &[7; 32]).unwrap();
    assert_eq!(
        act(&db, &ta, "course", &a.id, Open).unwrap().draft,
        Some(draft)
    );
    let author = act(&db, &owner, "course", &a.id, Open).unwrap();
    assert!(author.draft.is_none());
    assert_eq!(author.notes[0].text, "Second opinion needed");
    assert_eq!(author.notes[1].revision, Some(1));
    assert_eq!(author.notes[1].disputed_at, a.submitted_at);
    let learner =
        serde_json::to_string(&history(&db, "learner", "en", "activity").unwrap()).unwrap();
    for hidden in [
        "Second opinion",
        "Unsent praise",
        "Private reminder",
        "Clock was inaccurate",
        "viewport",
    ] {
        assert!(!learner.contains(hidden));
    }
}

fn request(id: &str, base: u32, decision: review::DecisionKind) -> review::Decision {
    review::Decision {
        operation_id: id.into(),
        decision,
        draft: review::Draft {
            revision: 1,
            base_version: base,
            viewport: serde_json::json!({"position":9}),
            manual_score: None,
            criterion: Some("flow".into()),
            marks: [("flow".into(), "pass".into())].into(),
            feedback: format!("Feedback {id}"),
            private_note: "Private working note".into(),
        },
    }
}

#[test]
fn recommendation_requires_separate_authorized_release_and_updates_frozen_completion() {
    use review::{act, decide, DecisionKind::*, StaffAction::*};
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (key, owner, ta) = staff(&db);
    let a = submitted(&db);
    let at = clock("2026-12-03T13:00:00Z");
    let job = pending(db.conn()).unwrap().remove(0);
    record_staff_receipt(db.conn(), &job, at).unwrap();
    act(&db, &ta, "course", &a.id, Claim).unwrap();
    let dispatch = |actor: &str, d: &review::Decision| decide(&db, actor, "course", &a.id, d, at);
    let release = request("grade", 0, Release { score: 1.0 });
    assert!(dispatch(&ta, &release).is_err());
    let rec = request("recommend", 0, Recommend { score: 1.0 });
    dispatch(&ta, &rec).unwrap();
    dispatch(&ta, &rec).unwrap();
    let author = act(&db, &owner, "course", &a.id, Open).unwrap();
    assert_eq!(author.reviewer_did.as_deref(), Some(owner.as_str()));
    assert_eq!(
        author.decisions[0].request.draft.private_note,
        "Private working note"
    );
    let learner = read_attempt(db.conn(), "learner", &a.id).unwrap();
    assert!(learner.outcomes.is_empty());
    assert!(!serde_json::to_string(&learner)
        .unwrap()
        .contains("Feedback recommend"));
    assert_eq!(
        crate::enrollment::progress(&db, "en").unwrap()[0].score,
        None
    );
    // An explicit release grant still requires an assignment, and is checked on arrival.
    use crate::domain::course_staff::CourseStaffRole::TeachingAssistant;
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
        TeachingAssistant,
        true,
    )
    .unwrap();
    act(
        &db,
        &owner,
        "course",
        &a.id,
        Assign {
            reviewer_did: ta.clone(),
        },
    )
    .unwrap();
    act(&db, &ta, "course", &a.id, Open).unwrap();
    let release = request("grade", 1, Release { score: 1.0 });
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
        TeachingAssistant,
        false,
    )
    .unwrap();
    assert!(dispatch(&ta, &release).is_err());
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
        TeachingAssistant,
        true,
    )
    .unwrap();
    dispatch(&ta, &release).unwrap();
    dispatch(&ta, &release).unwrap();
    let result = read_attempt(db.conn(), "learner", &a.id).unwrap();
    assert_eq!(result.outcomes.len(), 1);
    assert_eq!(result.outcomes[0].score, Some(1.0));
    assert_eq!(result.outcomes[0].revision, 1);
    assert_eq!(result.outcomes[0].feedback, "Feedback grade");
    assert!(!serde_json::to_string(&result)
        .unwrap()
        .contains("Private working note"));
    let progress = crate::enrollment::progress(&db, "en").unwrap();
    assert_eq!(
        (&*progress[0].status, progress[0].score),
        ("completed", Some(1.0))
    );
}

#[test]
fn revision_after_cutoff_reopens_exactly_one_attempt_with_a_fresh_deadline() {
    use review::{act, decide, DecisionKind::*, StaffAction::*};
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (_, owner, ta) = staff(&db);
    let a = submitted(&db);
    let received = clock("2026-12-03T13:00:00Z");
    record_staff_receipt(db.conn(), &pending(db.conn()).unwrap()[0], received).unwrap();
    act(&db, &ta, "course", &a.id, Claim).unwrap();
    let dispatch =
        |actor: &str, d: &review::Decision| decide(&db, actor, "course", &a.id, d, received);
    let due = "2026-12-05T12:00:00Z".to_owned();
    let escalation = request(
        "ask",
        0,
        Escalate {
            reason: "Please check the chart scale".into(),
        },
    );
    dispatch(&ta, &escalation).unwrap();
    let author = act(&db, &owner, "course", &a.id, Open).unwrap();
    assert_eq!(author.reviewer_did.as_ref(), Some(&owner));
    assert!(
        !serde_json::to_string(&read_attempt(db.conn(), "learner", &a.id).unwrap())
            .unwrap()
            .contains("chart scale")
    );
    act(
        &db,
        &owner,
        "course",
        &a.id,
        Assign {
            reviewer_did: ta.clone(),
        },
    )
    .unwrap();
    act(&db, &ta, "course", &a.id, Open).unwrap();
    let insufficient = request("revise", 1, Revision { new_due_at: None });
    assert!(dispatch(&ta, &insufficient).is_err());
    let revision = request(
        "revise",
        1,
        Revision {
            new_due_at: Some(due.clone()),
        },
    );
    dispatch(&ta, &revision).unwrap();
    dispatch(&ta, &revision).unwrap();
    let revised = start(
        &db,
        "learner",
        "en",
        "activity",
        2,
        Some(TERMS),
        "bundle",
        received,
    )
    .unwrap();
    assert_eq!(revised.config.max_attempts, Some(2));
    assert_eq!(revised.config.due_at, Some(due.clone()));
    assert_eq!(revised.config.cutoff_at, Some(due));
    save(
        &db,
        "learner",
        &revised.id,
        1,
        &upload("Zml4ZWQ="),
        false,
        received,
    )
    .unwrap();
    assert!(start(
        &db,
        "learner",
        "en",
        "activity",
        3,
        Some(TERMS),
        "bundle",
        received
    )
    .is_err());
    let attempts = history(&db, "learner", "en", "activity").unwrap();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[1].outcomes.len(), 1);
    assert_eq!(attempts[1].outcomes[0].feedback, "Feedback revise");
    assert_eq!(
        attachment(db.conn(), "learner", &a.id, 1, 0).unwrap(),
        b"hello"
    );
    assert_eq!(
        attachment(db.conn(), "learner", &revised.id, 1, 0).unwrap(),
        b"fixed"
    );
}

#[test]
fn concurrent_offline_decisions_freeze_both_snapshots_and_require_visible_author_correction() {
    use review::{act, decide, DecisionKind::*, StaffAction::*};
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (key, owner, ta) = staff(&db);
    let a = submitted(&db);
    let now = clock("2026-12-03T13:00:00Z");
    record_staff_receipt(db.conn(), &pending(db.conn()).unwrap()[0], now).unwrap();
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
        crate::domain::course_staff::CourseStaffRole::TeachingAssistant,
        true,
    )
    .unwrap();
    act(&db, &ta, "course", &a.id, Claim).unwrap();
    let old = request("first", 0, Release { score: 1.0 });
    let mut alternate = request(
        "second",
        0,
        Revision {
            new_due_at: Some("2099-12-05T12:00:00Z".into()),
        },
    );
    alternate.draft.private_note = "alternate private note".into();
    alternate.draft.viewport = serde_json::json!({"position":17});
    act(&db, &owner, "course", &a.id, Open).unwrap();
    decide(&db, &ta, "course", &a.id, &old, now).unwrap();
    let conflict = decide(&db, &owner, "course", &a.id, &alternate, now).unwrap();
    assert!(conflict.conflicted);
    let frozen = act(&db, &owner, "course", &a.id, Open).unwrap();
    assert_eq!(frozen.decisions.len(), 2);
    assert_eq!(frozen.decisions[0].request, old);
    assert_eq!(frozen.decisions[1].request, alternate);
    assert!(act(
        &db,
        &owner,
        "course",
        &a.id,
        SaveDraft {
            draft: alternate.draft.clone()
        }
    )
    .is_err());
    assert_eq!(
        read_attempt(db.conn(), "learner", &a.id)
            .unwrap()
            .outcomes
            .len(),
        1
    );
    let resolution = || Resolve {
        operation_id: "second".into(),
        version: conflict.version,
        reason: "Use the learner's original scale".into(),
    };
    assert!(act(&db, &ta, "course", &a.id, resolution()).is_err());
    let settled = act(&db, &owner, "course", &a.id, resolution()).unwrap();
    assert!(!settled.conflicted);
    let visible = read_attempt(db.conn(), "learner", &a.id).unwrap();
    assert_eq!(visible.outcomes.len(), 2);
    assert_eq!(visible.outcomes[0].score, Some(1.0));
    assert_eq!(visible.outcomes[1].feedback, "Feedback second");
    assert_eq!(
        visible.outcomes[1].correction_reason.as_deref(),
        Some("Use the learner's original scale")
    );
    assert!(!serde_json::to_string(&visible)
        .unwrap()
        .contains("private note"));
    let progress = crate::enrollment::progress(&db, "en").unwrap();
    assert_eq!(progress[0].score, None);
    assert_eq!(progress[0].status, "submitted");
    crate::course_staff::remove_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &ta,
    )
    .unwrap();
    let stale = request("removed", 0, Recommend { score: 0.2 });
    assert!(decide(&db, &ta, "course", &a.id, &stale, now).is_err());
}

#[test]
fn co_instructor_marks_the_selected_received_revision_under_its_original_completion_rule() {
    use crate::domain::course_staff::CourseStaffRole;
    use review::{act, decide, DecisionKind, StaffAction};
    for (rule, expected) in [
        ("released_passing", "submitted"),
        ("submission", "completed"),
    ] {
        let db = Database::open_in_memory().unwrap();
        seed(&db);
        let (key, _, co) = staff(&db);
        crate::course_staff::set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&key),
            "course",
            &co,
            CourseStaffRole::CoInstructor,
            false,
        )
        .unwrap();
        let at = clock("2026-12-01T16:00:00Z");
        let mut terms: serde_json::Value = serde_json::from_str(TERMS).unwrap();
        terms["completion_rule"] = rule.into();
        terms["rubric"][0]["levels"][0]["score"] = 0.2.into();
        let raw = terms.to_string();
        db.conn()
            .execute(
                "UPDATE course_elements SET plugin_config_cid=?1 WHERE id='activity'",
                [blake3::hash(raw.as_bytes()).to_hex().as_str()],
            )
            .unwrap();
        let a = start(
            &db,
            "learner",
            "en",
            "activity",
            1,
            Some(&raw),
            "bundle",
            at,
        )
        .unwrap();
        save(&db, "learner", &a.id, 1, &upload("aGVsbG8="), false, at).unwrap();
        save(&db, "learner", &a.id, 2, &upload("Zml4ZWQ="), false, at).unwrap();
        for job in pending(db.conn()).unwrap() {
            record_staff_receipt(db.conn(), &job, at).unwrap();
        }
        let view = act(&db, &co, "course", &a.id, StaffAction::Open).unwrap();
        assert_eq!(view.attempt.revisions.len(), 2);
        decide(
            &db,
            &co,
            "course",
            &a.id,
            &request("graded-original", 0, DecisionKind::Release { score: 0.2 }),
            at,
        )
        .unwrap();
        let result = read_attempt(db.conn(), "learner", &a.id).unwrap();
        assert_eq!(result.outcomes[0].revision, 1);
        let progress = crate::enrollment::progress(&db, "en").unwrap();
        assert_eq!(
            (&*progress[0].status, progress[0].score),
            (expected, Some(0.2))
        );
    }
}

#[test]
fn competing_staff_replica_claim_can_submit_its_snapshot_without_displacing_the_live_owner() {
    use review::{act, decide, DecisionKind::*, StaffAction::*};
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let (key, owner, ta) = staff(&db);
    let second = crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[15; 32]))
        .as_str()
        .to_owned();
    crate::course_staff::set_staff_member(
        db.conn(),
        &crate::crypto::did::test_hybrid(&key),
        "course",
        &second,
        crate::domain::course_staff::CourseStaffRole::TeachingAssistant,
        false,
    )
    .unwrap();
    let a = submitted(&db);
    let job = pending(db.conn()).unwrap().remove(0);
    let at = clock("2026-12-03T12:00:00Z");
    record_staff_receipt(db.conn(), &job, at).unwrap();
    act(&db, &ta, "course", &a.id, Claim).unwrap();
    let observed = review::ClaimSnapshot {
        version: 0,
        revision: 1,
        evidence_hash: job.evidence_hash,
    };
    assert!(!review::receive_claim(&db, &second, "course", &a.id, &observed).unwrap());
    assert!(act(&db, &second, "course", &a.id, Open).is_err());
    decide(
        &db,
        &ta,
        "course",
        &a.id,
        &request("ta-one", 0, Recommend { score: 1.0 }),
        at,
    )
    .unwrap();
    assert!(
        decide(
            &db,
            &second,
            "course",
            &a.id,
            &request(
                "ta-two",
                0,
                Escalate {
                    reason: "Verify the units".into()
                }
            ),
            at
        )
        .unwrap()
        .conflicted
    );
    let frozen = act(&db, &owner, "course", &a.id, Open).unwrap();
    assert_eq!(frozen.conflict_ids.len(), 2);
    let queue =
        crate::plugins::irl_review::course_queue(db.conn(), &owner, Some("course"), None).unwrap();
    assert!(matches!(
        queue[0].review_reason,
        Some(crate::domain::plugin::ReviewReason::Conflict)
    ));
    assert_eq!(frozen.reviewer_did.as_deref(), Some(owner.as_str()));
    assert!(read_attempt(db.conn(), "learner", &a.id)
        .unwrap()
        .outcomes
        .is_empty());
}

#[test]
fn later_course_work_keeps_the_revision_opportunity_for_the_next_unsubmitted_attempt() {
    use review::{act, decide, DecisionKind, StaffAction};
    for second_already_submitted in [false, true] {
        let db = Database::open_in_memory().unwrap();
        seed(&db);
        let (_, owner, _) = staff(&db);
        let raw = TERMS.replace("\"max_attempts\":1", "\"max_attempts\":2");
        db.conn()
            .execute(
                "UPDATE course_elements SET plugin_config_cid=?1 WHERE id='activity'",
                [blake3::hash(raw.as_bytes()).to_hex().as_str()],
            )
            .unwrap();
        let at = clock("2026-12-01T16:00:00Z");
        let begin = |number, now| {
            start(
                &db,
                "learner",
                "en",
                "activity",
                number,
                Some(&raw),
                "bundle",
                now,
            )
        };
        let first = begin(1, at).unwrap();
        save(&db, "learner", &first.id, 1, &upload("aGVsbG8="), false, at).unwrap();
        record_staff_receipt(db.conn(), &pending(db.conn()).unwrap()[0], at).unwrap();
        let second = begin(2, at).unwrap();
        if second_already_submitted {
            save(
                &db,
                "learner",
                &second.id,
                1,
                &upload("aGVsbG8="),
                false,
                at,
            )
            .unwrap();
        }
        let late = clock("2026-12-03T13:00:00Z");
        let due = "2026-12-05T17:00:00Z";
        act(&db, &owner, "course", &first.id, StaffAction::Claim).unwrap();
        decide(
            &db,
            &owner,
            "course",
            &first.id,
            &request(
                "return",
                0,
                DecisionKind::Revision {
                    new_due_at: Some(due.into()),
                },
            ),
            late,
        )
        .unwrap();
        let revised = begin(if second_already_submitted { 3 } else { 2 }, late).unwrap();
        assert_eq!(revised.revision_of_attempt_id.as_ref(), Some(&first.id));
        assert_eq!(revised.config.due_at.as_deref(), Some(due));
        assert_eq!(revised.config.max_attempts, Some(3));
        assert_eq!(revised.activity_version, first.activity_version);
        save(
            &db,
            "learner",
            &revised.id,
            1,
            &upload("Zml4ZWQ="),
            false,
            late,
        )
        .unwrap();
    }
}
