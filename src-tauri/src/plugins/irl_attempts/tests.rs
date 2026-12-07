use super::*;
use crate::db::Database;
use crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID;
use rusqlite::params;
use tempfile::TempDir;

const TERMS: &str = r#"{"prompt":"Explain the circuit.","accept":".txt","rubric":[{"id":"flow","title":"Signal flow","description":"Trace every connection.","weight":1,"levels":[{"id":"pass","label":"Clear","score":1}]}],"due_at":"2026-12-01T17:00:00Z","cutoff_at":"2026-12-02T17:00:00Z","max_attempts":1}"#;
fn seed(db: &Database) {
    db.run_migrations().unwrap();
    let cid = "ab".repeat(32);
    db.conn().execute("INSERT INTO courses (id,title,author_address,content_cid,version) VALUES ('course','Circuit','author',?1,4)", [&cid]).unwrap();
    db.conn()
        .execute(
            "INSERT INTO course_chapters(id,course_id,title) VALUES ('chapter','course','Part 1')",
            [],
        )
        .unwrap();
    db.conn().execute("INSERT INTO enrollments(id,course_id,course_document_cid,course_document_version) VALUES ('en','course',?1,2)", [&cid]).unwrap();
    db.conn().execute("INSERT INTO course_elements(id,chapter_id,title,element_type,plugin_id,plugin_min_version,plugin_config_cid) VALUES ('activity','chapter','Upload','plugin',?1,'0.1.0',?2)", params![IRL_REVIEW_PLUGIN_ID,blake3::hash(TERMS.as_bytes()).to_hex().as_str()]).unwrap();
    db.conn().execute("INSERT INTO plugin_installed(plugin_cid,plugin_id,name,version,author_did,source,install_path,manifest_json) VALUES ('bundle',?1,'IRL Review','0.1.0','author','builtin','bundle','{}')",[IRL_REVIEW_PLUGIN_ID]).unwrap();
}
fn clock(s: &str) -> chrono::DateTime<chrono::Utc> {
    s.parse().unwrap()
}

#[allow(clippy::too_many_arguments)]
fn start(
    db: &Database,
    learner: &str,
    enrollment: &str,
    element: &str,
    number: u32,
    raw: Option<&str>,
    plugin: &str,
    now: DateTime<Utc>,
) -> Result<Attempt> {
    super::start(
        db,
        learner,
        enrollment,
        element,
        number,
        &activity(db, enrollment, element)?,
        raw,
        plugin,
        now,
    )
}

#[test]
fn starting_offline_restores_the_same_terms_after_a_release_change_and_restart() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("profile.db");
    let db = Database::open_encrypted(&path, &[7; 32]).unwrap();
    seed(&db);
    let at = clock("2026-12-01T16:58:00Z");
    let attempt = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    db.conn()
        .execute(
            "UPDATE courses SET content_cid = ?1, version = 5",
            ["cd".repeat(32)],
        )
        .unwrap();
    drop(db);
    let db = Database::open_encrypted(&path, &[7; 32]).unwrap();
    let again = start(&db, "learner", "en", "activity", 1, None, "bundle", at).unwrap();
    assert_eq!(again.id, attempt.id);
    assert_eq!(again.course_version, Some(4));
    assert_eq!(
        again.course_document_cid.as_deref(),
        Some("ab".repeat(32).as_str())
    );
    assert_eq!(again.config.rubric[0].title, "Signal flow");
    assert_eq!(again.config.due_at.as_deref(), Some("2026-12-01T17:00:00Z"));
    assert_eq!(again.plugin_version, "0.1.0");
    assert!(again.submitted_at.is_none());
}

fn upload(text_b64: &str) -> Evidence {
    serde_json::from_value(serde_json::json!({"files":[{"name":"wiring.txt","mime":"text/plain","data_b64":text_b64}],"comment":"Measured in the lab","skills":["wiring"]})).unwrap()
}

#[test]
fn offline_submit_reopens_original_evidence_and_one_pending_delivery_after_a_lost_reply() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("profile.db");
    let db = Database::open_encrypted(&path, &[9; 32]).unwrap();
    seed(&db);
    let at = clock("2026-12-01T16:59:00Z");
    let a = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    let saved = save(&db, "learner", &a.id, 1, &upload("aGVsbG8="), false, at).unwrap();
    assert_eq!(saved.progress.status, "submitted");
    assert_eq!(saved.progress.score, None);
    drop(db);
    let db = Database::open_encrypted(&path, &[9; 32]).unwrap();
    let retry = save(
        &db,
        "learner",
        &a.id,
        1,
        &upload("aGVsbG8="),
        false,
        clock("2026-12-03T14:00:00Z"),
    )
    .unwrap();
    assert_eq!(retry.attempt.submitted_at, Some(at.to_rfc3339()));
    let attempts = history(&db, "learner", "en", "activity").unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].revisions.len(), 1);
    assert_eq!(attempts[0].revisions[0].receipt, "saved_local");
    assert!(attempts[0].revisions[0].received_at.is_none());
    let pending = pending(db.conn()).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!((&pending[0].attempt_id, pending[0].revision), (&a.id, 1));
    assert_eq!(
        attachment(db.conn(), "learner", &a.id, 1, 0).unwrap(),
        b"hello"
    );
    assert!(attachment(db.conn(), "other", &a.id, 1, 0).is_err());
    assert!(start(
        &db,
        "learner",
        "en",
        "activity",
        2,
        Some(TERMS),
        "bundle",
        at
    )
    .is_err());
}

#[test]
fn replacement_warns_before_committing_late_and_records_a_request_after_cutoff_or_claim() {
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let on_time = clock("2026-12-01T16:59:00Z");
    let late = clock("2026-12-01T17:01:00Z");
    let closed = clock("2026-12-02T18:00:00Z");
    let a = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        on_time,
    )
    .unwrap();
    save(&db, "learner", &a.id, 1, &upload("YQ=="), false, on_time).unwrap();
    assert!(save(&db, "learner", &a.id, 2, &upload("Yg=="), false, late).is_err());
    let result = save(&db, "learner", &a.id, 2, &upload("Yg=="), true, late).unwrap();
    assert!(!result.attempt.revisions[0].late);
    assert!(result.attempt.revisions[1].late);
    assert_eq!(attachment(db.conn(), "learner", &a.id, 1, 0).unwrap(), b"a");
    assert_eq!(attachment(db.conn(), "learner", &a.id, 2, 0).unwrap(), b"b");
    assert_eq!(result.attempt.submitted_at, Some(on_time.to_rfc3339()));
    assert!(save(&db, "learner", &a.id, 3, &upload("Yw=="), true, closed).is_err());
    let request = request_replacement(&db, "learner", &a.id, closed).unwrap();
    assert_eq!(request.replacement_requested_at, Some(closed.to_rfc3339()));
    // A verified inbound staff claim will be persisted by the delivery consumer.
    db.conn()
        .execute(
            "UPDATE irl_attempts SET review_state='claimed' WHERE id=?1",
            [&a.id],
        )
        .unwrap();
    assert!(save(&db, "learner", &a.id, 3, &upload("Yw=="), true, late).is_err());
    assert_eq!(
        request_replacement(&db, "learner", &a.id, late)
            .unwrap()
            .revisions
            .len(),
        2
    );
}

#[test]
fn submission_completion_records_no_score_and_rejected_evidence_leaves_the_draft_open() {
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let raw = r#"{"prompt":"Attach a note","accept":".txt","completion_rule":"submission","max_file_bytes":5}"#;
    db.conn()
        .execute(
            "UPDATE course_elements SET plugin_config_cid=?1 WHERE id='activity'",
            [blake3::hash(raw.as_bytes()).to_hex().as_str()],
        )
        .unwrap();
    let now = clock("2026-12-01T13:00:00Z");
    let a = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(raw),
        "bundle",
        now,
    )
    .unwrap();
    let mut invalid = upload("aGVsbG8=");
    invalid.files.push(InputFile {
        name: "other.txt".into(),
        mime: "text/plain".into(),
        data_b64: "bm90IHZhbGlk".into(),
    });
    assert!(save(&db, "learner", &a.id, 1, &invalid, false, now).is_err());
    assert!(pending(db.conn()).unwrap().is_empty());
    let draft = history(&db, "learner", "en", "activity")
        .unwrap()
        .pop()
        .unwrap();
    assert!(draft.submitted_at.is_none() && draft.revisions.is_empty());
    let saved = save(&db, "learner", &a.id, 1, &upload("aGVsbG8="), false, now).unwrap();
    assert_eq!(saved.progress.status, "completed");
    assert_eq!(saved.progress.score, None);
}

#[test]
fn reopening_an_upload_preserves_pending_progress_and_other_lessons_remain_available() {
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    db.conn().execute("INSERT INTO course_elements(id,chapter_id,title,element_type) VALUES ('lesson','chapter','Next lesson','text')",[]).unwrap();
    let at = clock("2026-12-01T15:00:00Z");
    let a = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    save(&db, "learner", &a.id, 1, &upload("YQ=="), false, at).unwrap();
    let progress = |element: &str, status: &str| {
        crate::enrollment::update_progress(
            &db,
            "en".into(),
            UpdateProgressRequest {
                element_id: element.into(),
                status: status.into(),
                score: None,
                time_spent: None,
                integrity_session_id: None,
                integrity_score: None,
            },
        )
    };
    assert_eq!(
        progress("activity", "in_progress").unwrap().status,
        "submitted"
    );
    assert!(progress("activity", "completed").is_err());
    assert_eq!(progress("lesson", "completed").unwrap().status, "completed");
}

#[test]
fn interrupted_delivery_stays_queued_until_the_matching_staff_receipt_arrives() {
    let db = Database::open_in_memory().unwrap();
    seed(&db);
    let at = clock("2026-12-01T16:59:00Z");
    let a = start(
        &db,
        "learner",
        "en",
        "activity",
        1,
        Some(TERMS),
        "bundle",
        at,
    )
    .unwrap();
    save(&db, "learner", &a.id, 1, &upload("YQ=="), false, at).unwrap();
    let job = pending(db.conn()).unwrap().pop().unwrap();
    begin_transfer(db.conn(), &job).unwrap();
    assert_eq!(pending(db.conn()).unwrap(), vec![job.clone()]);
    let offered = history(&db, "learner", "en", "activity").unwrap();
    assert_eq!(offered[0].revisions[0].receipt, "transferring");
    assert!(offered[0].revisions[0].received_at.is_none());
    let received = clock("2026-12-01T17:10:00Z");
    let wrong = DeliveryJob {
        evidence_hash: "different".into(),
        ..job.clone()
    };
    assert!(record_staff_receipt(db.conn(), &wrong, received).is_err());
    record_staff_receipt(db.conn(), &job, received).unwrap();
    record_staff_receipt(db.conn(), &job, clock("2026-12-01T17:11:00Z")).unwrap();
    begin_transfer(db.conn(), &job).unwrap();
    let done = history(&db, "learner", "en", "activity").unwrap();
    assert_eq!(
        done[0].revisions[0].received_at,
        Some(received.to_rfc3339())
    );
    assert!(!done[0].revisions[0].late);
    assert_eq!(done[0].revisions[0].receipt, "received_by_staff");
    assert!(pending(db.conn()).unwrap().is_empty());
}

mod review_lifecycle;

mod private_delivery;
