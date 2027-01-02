//! Baseline schema invariants.
//!
//! The tests these replace each asserted that one migration transformed rows
//! correctly: 072's backfill, 073's bloom normalisation, 083 and 084's
//! rebuilds, 088's snapshot columns, 091's course binding. They died with the
//! chain they tested, and they could only ever describe a journey between two
//! schemas.
//!
//! What matters about a baseline is different: which objects it creates, which
//! ones it must never create again, and that it refuses to adopt a database
//! written by the old chain instead of silently treating it as current.

use rusqlite::Connection;

use super::schema::MIGRATIONS;
use super::Database;

fn migrated() -> Database {
    let db = Database::open_in_memory().expect("open database");
    db.run_migrations().expect("apply baseline");
    db
}

fn names(conn: &Connection, kind: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = ?1 AND name NOT LIKE 'sqlite_%'")
        .expect("prepare");
    stmt.query_map([kind], |row| row.get::<_, String>(0))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("read names")
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get::<_, i64>(0),
    )
    .expect("count")
        > 0
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .expect("prepare");
    stmt.query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("read columns")
}

/// Tables the baseline must never create. Each lost the code that gave it
/// authority in D01 or D02, and a schema is the last place such a thing can
/// hide: the rows outlive the feature unless the table goes too.
const FORBIDDEN_TABLES: [&str; 19] = [
    "credential_challenges",
    "credential_challenge_votes",
    "plugin_attestations",
    "plugin_advisories",
    "sentinel_kill_switch",
    "sentinel_weights_blocklist",
    "sentinel_priors",
    "integrity_attestations",
    "onchain_governance_queue",
    "governance_daos",
    "governance_dao_members",
    "governance_proposals",
    "governance_elections",
    "governance_election_nominees",
    "governance_election_votes",
    "governance_proposal_votes",
    "bank_questions",
    "question_bank_versions",
    // Recorded a DAO committee signature withdrawing an opinion. Its signing
    // authority went with local governance, and its foreign key pointed at a
    // table the baseline no longer creates.
    "opinion_withdrawals",
];

/// The baseline is migration 1 and later schema changes append to it in
/// strictly increasing version order. Gaps between version numbers are
/// allowed when parallel streams reserve numbers; names and versions may
/// never be reused.
#[test]
fn the_baseline_comes_first_and_migrations_only_increase() {
    let (version, name, _) = MIGRATIONS[0];
    assert_eq!(version, 1);
    assert_eq!(
        name, "baseline",
        "the baseline must not reuse the old chain's name for version 1"
    );
    // Numbers are allocated per stream of work, so a branch may skip the
    // numbers other streams hold; they still only go up.
    let mut names = std::collections::HashSet::new();
    let mut previous = 0;
    for (version, name, _) in MIGRATIONS {
        assert!(*version > previous, "migration {version} is out of order");
        previous = *version;
        assert!(names.insert(*name), "migration name {name} is reused");
    }
}

/// A migration is never edited once a release has applied it: a database that
/// recorded it keeps the shape it produced, and the change never reaches that
/// database. Change the schema by appending a migration instead. This digest
/// changes only if the baseline text does.
#[test]
fn the_baseline_is_never_edited_in_place() {
    use sha2::{Digest, Sha256};
    let (_, _, baseline) = MIGRATIONS[0];
    assert_eq!(
        hex::encode(Sha256::digest(baseline.as_bytes())),
        "ac6cbae0875b47f1ff7829e4873f474dd51295d23a80b08cb19484cc61b40dd7",
        "the baseline changed: put the change in a new migration at the end of MIGRATIONS"
    );
}

/// A profile from before status lists carried their signed documents gains
/// the columns, and the lists it already held are marked as received until
/// issuing adopts the issuer's own.
#[test]
fn status_lists_from_an_earlier_release_gain_document_and_issued_here() {
    let db = Database::open_in_memory().expect("open database");
    let before = MIGRATIONS
        .iter()
        .position(|(_, name, _)| *name == "status_list_documents")
        .expect("status_list_documents migration");
    db.run_migrations_from(&MIGRATIONS[..before])
        .expect("apply earlier migrations");
    db.conn()
        .execute(
            "INSERT INTO credential_status_lists (list_id, issuer_did, bits, signature) \
             VALUES ('urn:list:1', 'did:key:z6Mk', x'00', 'sig')",
            [],
        )
        .unwrap();

    db.run_migrations().expect("apply the rest");

    let cols = columns(db.conn(), "credential_status_lists");
    assert!(cols.contains(&"document".to_string()));
    assert!(cols.contains(&"issued_here".to_string()));
    assert!(!cols.contains(&"signature".to_string()));
    let held: i64 = db
        .conn()
        .query_row(
            "SELECT issued_here FROM credential_status_lists WHERE list_id = 'urn:list:1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held, 0);
    db.conn()
        .execute(
            "INSERT INTO credential_status_lists (list_id, issuer_did, bits) \
             VALUES ('urn:list:2', 'did:key:z6Mk', x'00')",
            [],
        )
        .unwrap();
    let new: i64 = db
        .conn()
        .query_row(
            "SELECT issued_here FROM credential_status_lists WHERE list_id = 'urn:list:2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(new, 1);
}

#[test]
fn forbidden_tables_are_absent() {
    let db = migrated();
    for table in FORBIDDEN_TABLES {
        assert!(
            !table_exists(db.conn(), table),
            "{table} is retired and must not be created by the baseline"
        );
    }
}

#[test]
fn retired_columns_are_absent() {
    let db = migrated();
    let identity = columns(db.conn(), "local_identity");
    assert!(
        !identity.iter().any(|c| c == "account_role"),
        "the single-valued account_role is superseded by account_roles"
    );
    assert!(identity.iter().any(|c| c == "account_roles"));

    let snapshots = columns(db.conn(), "reputation_snapshots");
    for retired in [
        "policy_id",
        "ref_asset_name",
        "user_asset_name",
        "snapshot_format",
        "snapshot_scope",
    ] {
        assert!(
            !snapshots.iter().any(|c| c == retired),
            "{retired} belongs to the deleted CIP-68 mint"
        );
    }
    assert!(snapshots.iter().any(|c| c == "credential_id"));
}

#[test]
fn the_schema_keeps_what_the_runtime_reads() {
    let db = migrated();
    // A sample of tables and the reputation view that surviving code queries. The
    // bundled seed defect was exactly this shape -- code reading a table the
    // schema no longer served -- so the view is asserted by name.
    for table in [
        "credentials",
        "assessment_items",
        "assessment_item_skills",
        "question_banks",
        "reputation_assertions",
        "reputation_snapshots",
        "reputation_snapshot_inputs",
        "governance_genesis_trust_anchors",
        "chain_submissions",
        "completion_claims",
    ] {
        assert!(table_exists(db.conn(), table), "{table} is missing");
    }
    assert!(names(db.conn(), "view")
        .iter()
        .any(|v| v == "current_reputation_assertions"));
}

/// Asserting that a wanted object is present cannot catch an unwanted one
/// coming back. The retired scoring view would pass every other test in this
/// file, so the view set is pinned exactly.
#[test]
fn the_view_set_is_exact() {
    let db = migrated();
    let mut views = names(db.conn(), "view");
    views.sort();
    assert_eq!(
        views,
        [
            "council_stopped_courses",
            "current_reputation_assertions",
            "meaning_documents"
        ]
    );
}

/// The scalar function the old chain registered on every open. Nothing in the
/// baseline references it, and a database that still resolved it would mean
/// the registration had crept back.
#[test]
fn the_retired_course_authority_function_is_not_registered() {
    let db = migrated();
    let resolved = db
        .conn()
        .query_row("SELECT legacy_course_authority_did('addr')", [], |row| {
            row.get::<_, String>(0)
        });
    assert!(
        resolved.is_err(),
        "legacy_course_authority_did resolved; the retired registration is back"
    );
}

/// Every foreign key must point at a table this schema creates.
///
/// `pragma_foreign_key_check` cannot catch this: it inspects existing rows, so
/// a table that is always empty keeps a dangling reference indefinitely. That
/// is exactly what happened when the baseline dropped the governance tables
/// and left `opinion_withdrawals` pointing at one of them — the table applied
/// cleanly, passed the row-level check, and would have failed on first insert
/// with "no such table". Removing a table has to account for what points AT
/// it, not only what it points at.
#[test]
fn no_foreign_key_points_at_a_missing_table() {
    let db = migrated();
    let tables: Vec<String> = names(db.conn(), "table");
    let mut dangling = Vec::new();
    for table in &tables {
        let mut stmt = db
            .conn()
            .prepare(&format!("PRAGMA foreign_key_list({table})"))
            .expect("prepare");
        let targets: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(2))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("read targets");
        for target in targets {
            if !tables.iter().any(|t| t == &target) {
                dangling.push(format!("{table} -> {target}"));
            }
        }
    }
    assert!(dangling.is_empty(), "dangling foreign keys: {dangling:?}");
}

#[test]
fn foreign_keys_are_valid_after_bundled_seed() {
    let db = migrated();
    let seeded = crate::db::bundled::install_bundled_data(db.conn()).expect("install bundled data");
    assert!(seeded > 0, "bundled seed must populate rows to check");
    let violations: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })
        .expect("foreign key check");
    assert_eq!(violations, 0);
}

#[test]
fn initialising_twice_changes_nothing() {
    let db = migrated();
    let before = names(db.conn(), "table");
    db.run_migrations().expect("second run");
    let after = names(db.conn(), "table");
    assert_eq!(before, after);
    let applied: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM _migrations", [], |row| row.get(0))
        .expect("count applied");
    assert_eq!(applied, MIGRATIONS.len() as i64);
}

#[test]
fn a_database_from_the_old_chain_is_refused() {
    // Both an old database at version 1 and a fully migrated one record
    // `initial_schema`, which is not this schema family. Neither may be
    // treated as already satisfying the baseline.
    for history in [vec![(1_i64, "initial_schema")], {
        let mut rows = vec![(1_i64, "initial_schema")];
        rows.extend((2..=94).map(|v| (v as i64, "later")));
        rows
    }] {
        let db = Database::open_in_memory().expect("open database");
        db.conn()
            .execute_batch(
                "CREATE TABLE _migrations (
                     version INTEGER PRIMARY KEY,
                     name TEXT NOT NULL,
                     applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
            )
            .expect("create history");
        for (version, name) in &history {
            db.conn()
                .execute(
                    "INSERT INTO _migrations (version, name) VALUES (?1, ?2)",
                    rusqlite::params![version, name],
                )
                .expect("record history");
        }

        let error = db
            .run_migrations()
            .expect_err("an old-chain database must not be adopted");
        let message = error.to_string();
        assert!(
            message.contains("unsupported profile database"),
            "refusal should name the schema family, got: {message}"
        );
        assert!(
            !table_exists(db.conn(), "credentials"),
            "a refused database must not be written to"
        );
    }
}

/// Schema-family identity.
///
/// The prefix check on `_migrations` can only compare a version number and a
/// name recorded *inside* the database. These assert the stronger property:
/// the family is stamped in the SQLite file header, so a foreign or future
/// database is identified before a table is read, and is refused rather than
/// migrated or deleted.
#[cfg(test)]
mod identity {
    use super::*;
    use crate::db::{SCHEMA_APPLICATION_ID, SCHEMA_EPOCH, SCHEMA_FAMILY};

    fn pragma(db: &Database, name: &str) -> i32 {
        db.conn()
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
            .expect("read pragma")
    }

    #[test]
    fn a_fresh_database_is_stamped_with_the_family() {
        let db = migrated();
        assert_eq!(pragma(&db, "application_id"), SCHEMA_APPLICATION_ID);
        assert_eq!(pragma(&db, "user_version"), SCHEMA_EPOCH);
        let (family, epoch): (String, i32) = db
            .conn()
            .query_row("SELECT family, epoch FROM _schema_identity", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .expect("identity row");
        assert_eq!(family, SCHEMA_FAMILY);
        assert_eq!(epoch, SCHEMA_EPOCH);
    }

    #[test]
    fn a_foreign_application_id_is_refused() {
        let db = Database::open_in_memory().expect("open database");
        db.conn()
            .pragma_update(None, "application_id", 0x0BAD_F00D_u32 as i32)
            .expect("stamp foreign id");

        let message = db
            .run_migrations()
            .expect_err("a foreign database must be refused")
            .to_string();
        assert!(
            message.contains("not an Alexandria profile database"),
            "got: {message}"
        );
        assert!(!table_exists(db.conn(), "credentials"));
    }

    #[test]
    fn a_newer_schema_epoch_is_refused() {
        let db = Database::open_in_memory().expect("open database");
        db.conn()
            .pragma_update(None, "application_id", SCHEMA_APPLICATION_ID)
            .expect("stamp id");
        db.conn()
            .pragma_update(None, "user_version", SCHEMA_EPOCH + 1)
            .expect("stamp future epoch");

        let message = db
            .run_migrations()
            .expect_err("a future schema must be refused")
            .to_string();
        assert!(
            message.contains("newer Alexandria"),
            "a future database should say so plainly, got: {message}"
        );
    }

    #[test]
    fn a_header_that_disagrees_with_the_contents_is_refused() {
        let db = migrated();
        db.conn()
            .execute("UPDATE _schema_identity SET family = 'someone.else'", [])
            .expect("tamper");

        let message = db
            .run_migrations()
            .expect_err("a disagreeing identity must be refused")
            .to_string();
        assert!(
            message.contains("header and contents disagree"),
            "got: {message}"
        );
    }

    /// The branch that refuses a database from an older family. Until a second
    /// epoch exists there is no upgrade path, and an untested refusal branch is
    /// indistinguishable from one that silently accepts.
    #[test]
    fn an_earlier_schema_epoch_is_refused() {
        let db = Database::open_in_memory().expect("open database");
        db.conn()
            .pragma_update(None, "application_id", SCHEMA_APPLICATION_ID)
            .expect("stamp id");
        db.conn()
            .pragma_update(None, "user_version", SCHEMA_EPOCH - 1)
            .expect("stamp earlier epoch");

        let message = db
            .run_migrations()
            .expect_err("an earlier family must be refused")
            .to_string();
        assert!(message.contains("earlier schema family"), "got: {message}");
        assert!(!table_exists(db.conn(), "credentials"));
    }

    #[test]
    fn every_refusal_offers_a_non_destructive_remedy() {
        let db = Database::open_in_memory().expect("open database");
        db.conn()
            .pragma_update(None, "application_id", 0x0BAD_F00D_u32 as i32)
            .expect("stamp foreign id");

        let message = db.run_migrations().expect_err("refused").to_string();
        assert!(
            message.contains("Nothing has been changed or deleted"),
            "a refusal must not imply the file was touched, got: {message}"
        );
        assert!(
            !message.contains("delete the database") && !message.contains("will be removed"),
            "a refusal must never direct destruction of an unexamined file: {message}"
        );
    }
}

#[test]
fn a_failed_baseline_leaves_no_schema_and_can_retry() {
    let db = Database::open_in_memory().expect("open database");
    db.conn()
        .execute_batch(
            "CREATE TABLE _migrations (
                 version INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (datetime('now')));
             CREATE TEMP TRIGGER fail_record BEFORE INSERT ON _migrations
             BEGIN SELECT RAISE(ABORT, 'injected record failure'); END;",
        )
        .expect("install fault");

    assert!(db.run_migrations().is_err());
    assert!(
        !table_exists(db.conn(), "credentials"),
        "the baseline and its marker commit together, so a failed marker \
         must take the whole schema with it"
    );

    db.conn()
        .execute_batch("DROP TRIGGER fail_record")
        .expect("remove fault");
    db.run_migrations()
        .expect("retry after the fault is cleared");
    assert!(table_exists(db.conn(), "credentials"));
}

// Frozen SQL from the provisional notification branch, before main assigned
// version 18 to call kinds. Keep this fixture independent of migration 28.
const PROVISIONAL_NOTIFICATIONS: &str = r#"
CREATE TABLE notifications (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    route TEXT,
    source TEXT NOT NULL DEFAULT 'local' CHECK (source IN ('local','push')),
    dedupe_key TEXT UNIQUE,
    payload_json TEXT CHECK (payload_json IS NULL OR json_valid(payload_json)),
    created_at TEXT NOT NULL,
    read_at TEXT
);
CREATE INDEX idx_notifications_unread ON notifications(created_at) WHERE read_at IS NULL;
CREATE TABLE notification_dedupe (
    dedupe_key TEXT PRIMARY KEY,
    seen_at TEXT NOT NULL
);
CREATE TABLE push_registrations (
    cloud_origin TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    platform TEXT NOT NULL,
    token TEXT NOT NULL,
    registered_at TEXT NOT NULL
);
"#;

fn provisional_notification_database() -> Database {
    with_provisional_notifications(Database::open_in_memory().unwrap())
}

fn with_provisional_notifications(db: Database) -> Database {
    let mut history = MIGRATIONS[..17].to_vec();
    history.push((18, "notifications", PROVISIONAL_NOTIFICATIONS));
    db.run_migrations_from(&history).unwrap();
    db.conn()
        .execute_batch(
            r#"INSERT INTO notifications
            (id, kind, title, body, route, source, dedupe_key, payload_json, created_at, read_at)
         VALUES ('saved', 'interview', 'Invitation', 'Saved body', '/interviews', 'push',
                 'interview:saved', '{"ref":"saved"}', '2026-10-25', '2026-10-26');
         INSERT INTO notification_dedupe VALUES ('interview:saved', '2026-10-25');
         INSERT INTO notification_dedupe VALUES ('offer:cleared', '2026-10-24');
         INSERT INTO push_registrations VALUES
            ('https://cloud.example', 'device-saved', 'fcm', 'test-token', '2026-10-25');
         INSERT INTO tutoring_sessions (id, title) VALUES ('old-call', 'Saved call');
         INSERT INTO interview_sessions
            (id, title, tutoring_session_id, expires_at, cloud_interview_id)
         VALUES ('old-interview', 'Saved interview', 'old-call', '2026-10-28', 'cloud-interview');
         UPDATE _migrations SET applied_at = '2026-10-25' WHERE version = 18;"#,
        )
        .unwrap();
    db
}

#[test]
fn provisional_notifications_upgrade_preserves_data_and_backfills_call_kinds() {
    let db = provisional_notification_database();
    assert_eq!(
        super::run_migrations_on_connection(db.conn()).unwrap(),
        MIGRATIONS.len() - 18
    );
    assert_eq!(super::run_migrations_on_connection(db.conn()).unwrap(), 0);
    let saved: (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    ) = db
        .conn()
        .query_row(
            "SELECT kind, title, body, route, source, dedupe_key, payload_json, created_at, read_at
         FROM notifications WHERE id = 'saved'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        saved,
        (
            "interview".into(),
            "Invitation".into(),
            "Saved body".into(),
            "/interviews".into(),
            "push".into(),
            "interview:saved".into(),
            r#"{"ref":"saved"}"#.into(),
            "2026-10-25".into(),
            "2026-10-26".into()
        )
    );
    let dedupe: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM notification_dedupe WHERE
         (dedupe_key = 'interview:saved' AND seen_at = '2026-10-25') OR
         (dedupe_key = 'offer:cleared' AND seen_at = '2026-10-24')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dedupe, 2);
    let registration: (String, String, String, String) = db
        .conn()
        .query_row(
            "SELECT device_id, platform, token, registered_at FROM push_registrations
         WHERE cloud_origin = 'https://cloud.example'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        registration,
        (
            "device-saved".into(),
            "fcm".into(),
            "test-token".into(),
            "2026-10-25".into()
        )
    );
    let call: (String, String, String) = db
        .conn()
        .query_row(
            "SELECT title, kind, context_id FROM tutoring_sessions WHERE id = 'old-call'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        call,
        (
            "Saved call".into(),
            "interview_panel".into(),
            "old-interview".into()
        )
    );
    let history: Vec<(i64, String)> = db
        .conn()
        .prepare("SELECT version, name FROM _migrations WHERE version >= 18 ORDER BY version")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        history,
        vec![
            (18, "call_kinds".into()),
            (19, "ai_chat".into()),
            (20, "ai_chat_practice".into()),
            (21, "learning_memory".into()),
            (22, "ai_connection_approvals".into()),
            (23, "ai_chat_search".into()),
            (24, "ai_chat_goal_bindings".into()),
            (25, "ai_chat_artifacts".into()),
            (26, "course_notes_body".into()),
            (27, "ai_chat_actions".into()),
            (28, "notifications".into()),
            (29, "notification_recipient_lifecycle".into()),
            (30, "notification_mutation_body".into()),
            (31, "push_error_codes".into()),
            (32, "subject_field_atlas_slot".into()),
            (33, "anchor_batches".into()),
            (34, "probe_contract".into()),
            (35, "integrity_response_items".into()),
            (36, "trust_profiles".into()),
            (37, "interview_criterion_followups".into()),
            (38, "llm_probes".into()),
            (39, "integrity_observed_items".into()),
            (40, "integrity_pending_flags".into()),
            (41, "key_registry_lookup_only".into()),
            (42, "status_list_valid_from".into()),
            (43, "exchange_requests".into()),
            (44, "packages".into()),
            (45, "package_attempts".into()),
            (46, "learning_records".into()),
            (47, "record_sending".into()),
            (48, "cmi5_sessions".into()),
            (49, "plugin_identity".into()),
            (50, "attempt_item_manifest".into()),
            (51, "hosted_attempt_keys".into()),
            (52, "learning_record_tombstones".into()),
            (53, "guardian_approvals".into()),
            (54, "guardian_approval_subjects".into()),
            (55, "unit_statement_outbox".into()),
            (56, "status_list_documents".into()),
            (57, "interview_panel_sent_scorecard".into()),
            (58, "search_history".into()),
            (59, "enrollment_last_lesson".into()),
            (60, "interview_consent_provenance".into()),
            (61, "chat_message_cached_input".into()),
            (62, "chat_title_origin".into()),
            (63, "reading_positions".into()),
            (64, "ranked_keyword_search".into()),
            (65, "meaning_search_vectors".into()),
            (66, "enrollment_bookmarks".into()),
            (67, "authenticated_interview_choices".into()),
            (68, "guardian_family_learning".into()),
            (69, "guardian_notebook_covers".into()),
            (70, "safety_delivery".into()),
            (71, "guardian_link_offers".into()),
            (72, "guardian_assessment_breakdown".into()),
            (73, "family_planner_receipts".into()),
            (74, "guardian_offer_identity".into()),
            (75, "course_staff_lists".into()),
            (76, "irl_preview_receipts".into()),
            (77, "irl_attempts".into()),
            (78, "irl_reviews".into()),
            (79, "irl_delivery".into()),
            (80, "submission_review_context".into()),
            (81, "irl_replacement_receipt".into()),
            (82, "content_names".into()),
            (83, "classroom_sync".into()),
            (84, "guardian_activation".into()),
            (85, "classroom_identity".into()),
            (86, "demo_governance".into()),
            (87, "opportunities".into()),
            (88, "applications".into()),
            (89, "hiring_messages".into()),
            (90, "hiring_followups".into()),
            (91, "presence".into()),
            (92, "status_list_purposes".into()),
            (93, "notebook_anchors_and_video_signals".into()),
            (94, "councils".into()),
            (95, "council_cases".into()),
            (96, "application_guardian_approval".into()),
            (97, "course_credit".into()),
            (98, "course_overlap".into()),
            (99, "course_overlap_whole".into()),
            (100, "lesson_made_with".into()),
            (101, "practice_lessons".into()),
            (102, "lesson_captions".into()),
            (103, "studio_videos".into()),
        ]
    );
    let applied_at: String = db
        .conn()
        .query_row(
            "SELECT applied_at FROM _migrations WHERE version = 28",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(applied_at, "2026-10-25");
}

#[test]
fn provisional_notifications_with_missing_storage_are_not_marked_upgraded() {
    for table in ["notifications", "notification_dedupe", "push_registrations"] {
        let db = provisional_notification_database();
        db.conn()
            .execute_batch(&format!("DROP TABLE {table}"))
            .unwrap();
        assert!(db.run_migrations().is_err(), "accepted missing {table}");
        let marker: String = db
            .conn()
            .query_row("SELECT name FROM _migrations WHERE version = 18", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(marker, "notifications");
        assert!(!columns(db.conn(), "tutoring_sessions").contains(&"kind".to_string()));
    }
}

#[test]
fn existing_thread_names_survive_the_title_origin_upgrade() {
    let db = Database::open_in_memory().unwrap();
    let previous = MIGRATIONS.partition_point(|(version, _, _)| *version < 62);
    db.run_migrations_from(&MIGRATIONS[..previous]).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO chat_threads(id, title, created_at, updated_at)
         VALUES ('named', 'My notes', 'now', 'now'), ('empty', '', 'now', 'now');",
        )
        .unwrap();
    db.run_migrations().unwrap();

    use crate::ai_chat::store::{set_automatic_title, thread};
    assert!(
        set_automatic_title(db.conn(), "named", "Another name", "later")
            .unwrap()
            .is_none()
    );
    assert_eq!(thread(db.conn(), "named").unwrap().title, "My notes");
    assert_eq!(
        thread(db.conn(), "empty").unwrap().title_origin,
        "placeholder"
    );
}

#[test]
fn notifications_migrate_fresh_and_current_main_without_changing_existing_calls() {
    for prior_version in [0, 27] {
        let db = Database::open_in_memory().unwrap();
        if prior_version == 27 {
            db.run_migrations_from(&MIGRATIONS[..27]).unwrap();
            db.conn()
                .execute_batch(
                    "INSERT INTO tutoring_sessions (id, title, kind, context_id)
                 VALUES ('saved', 'Existing call', 'plugin', 'plugin-saved');",
                )
                .unwrap();
        }
        assert_eq!(
            super::run_migrations_on_connection(db.conn()).unwrap(),
            MIGRATIONS.len() - prior_version
        );
        assert_eq!(super::run_migrations_on_connection(db.conn()).unwrap(), 0);
        db.conn().execute_batch(
            "INSERT INTO notifications (id, kind, title, created_at)
             VALUES ('new', 'credential', 'New credential', '2026-10-27');
             INSERT INTO notification_dedupe VALUES ('credential:new', '2026-10-27');
             INSERT INTO push_registrations(cloud_origin,device_id,platform,token,registered_at) VALUES ('https://cloud.example', 'device', 'fcm', 'token', '2026-10-27');"
        ).unwrap();
        assert_eq!(crate::notifications::unread_count(db.conn()).unwrap(), 1);
        let kind_marker: String = db
            .conn()
            .query_row("SELECT name FROM _migrations WHERE version = 18", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kind_marker, "call_kinds");
        let notification_marker: String = db
            .conn()
            .query_row("SELECT name FROM _migrations WHERE version = 28", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(notification_marker, "notifications");
        if prior_version == 27 {
            let call: (String, String, String) = db
                .conn()
                .query_row(
                    "SELECT title, kind, context_id FROM tutoring_sessions WHERE id = 'saved'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(
                call,
                (
                    "Existing call".into(),
                    "plugin".into(),
                    "plugin-saved".into()
                )
            );
        }
    }
}

#[test]
fn provisional_notifications_failed_upgrade_reopens_and_retries_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("provisional.db");
    let key = [37; 32];
    {
        let db = with_provisional_notifications(Database::open_encrypted(&path, &key).unwrap());
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_upgrade BEFORE INSERT ON _migrations WHEN NEW.version = 25
             BEGIN SELECT RAISE(ABORT, 'injected upgrade failure'); END;",
            )
            .unwrap();
        let error = db.run_migrations().unwrap_err().to_string();
        assert!(error.contains("injected upgrade failure"), "{error}");
    }
    assert!(!Database::is_plaintext(&path));
    let db = Database::open_encrypted(&path, &key).unwrap();
    let marker: (String, String) = db
        .conn()
        .query_row(
            "SELECT name, applied_at FROM _migrations WHERE version = 18",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(marker, ("notifications".into(), "2026-10-25".into()));
    assert!(!columns(db.conn(), "tutoring_sessions").contains(&"kind".to_string()));
    assert!(!table_exists(db.conn(), "chat_threads"));
    let read_at: String = db
        .conn()
        .query_row(
            "SELECT read_at FROM notifications WHERE id = 'saved'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(read_at, "2026-10-26");
    db.conn()
        .execute_batch("DROP TRIGGER fail_upgrade")
        .unwrap();
    assert_eq!(
        super::run_migrations_on_connection(db.conn()).unwrap(),
        MIGRATIONS.len() - 18
    );
    assert_eq!(super::run_migrations_on_connection(db.conn()).unwrap(), 0);
}

#[test]
fn safety_delivery_upgrades_the_previous_schema_without_syncing_private_records() {
    let db = Database::open_in_memory().unwrap();
    let preceding = MIGRATIONS
        .iter()
        .position(|(_, name, _)| *name == "safety_delivery")
        .unwrap();
    db.run_migrations_from(&MIGRATIONS[..preceding]).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO safety_contacts (id,contact_kind,display_name,managed_by)
         VALUES ('fixture','verified_independent','Fixture contact','organisation');
         INSERT INTO safety_help_requests (id,contact_id,recipient_kind,message_text)
         VALUES ('outgoing','fixture','verified_independent','fixture words')",
        )
        .unwrap();
    db.run_migrations_from(&MIGRATIONS[..=preceding]).unwrap();
    for table in [
        "safety_host_plan",
        "safety_appointments",
        "safety_family_availability",
        "safety_inbox",
    ] {
        assert!(table_exists(db.conn(), table));
        assert!(!crate::domain::sync::SYNCABLE_TABLES.contains(&table));
    }
    let row: (String, Option<String>) = db
        .conn()
        .query_row(
            "SELECT delivery_status,stopped_at FROM safety_help_requests WHERE id='outgoing'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(row, ("waiting_for_connection".into(), None));
}

#[test]
fn guardian_family_learning_tables_columns_and_sync_isolation() {
    let db = migrated();
    let new_tables = [
        "guardian_outbox",
        "guardian_attempt_audiences",
        "guardian_assessment_disclosures",
        "guardian_shares",
        "guardian_activity_items",
        "guardian_child_identities",
        "family_activities",
        "family_activity_participants",
        "guardian_observations",
        "family_goals",
        "learner_saved_questions",
        "blocked_hosts",
        "tutor_room_approvals",
        "safety_contacts",
        "safety_help_requests",
    ];
    for table in new_tables {
        assert!(
            table_exists(db.conn(), table),
            "expected migration 68 table `{table}`"
        );
        assert!(
            !crate::domain::sync::SYNCABLE_TABLES.contains(&table),
            "family/guardian table `{table}` must never be device-synced"
        );
    }

    let link_cols = columns(db.conn(), "guardian_links");
    for col in [
        "linked_from",
        "boundary_items",
        "access_revision",
        "revoke_pending",
        "paused_at",
        "resume_from",
        "pause_reason_private",
        "link_label",
    ] {
        assert!(
            link_cols.iter().any(|c| c == col),
            "guardian_links missing column `{col}`"
        );
    }

    // `paused` must be accepted as a guardian_links status.
    db.conn()
        .execute(
            "INSERT INTO guardian_links (id, side, peer_did, shared_key, status) \
             VALUES ('l-paused', 'ward', 'did:key:zAdult', X'0102030405060708090a0b0c0d0e0f100102030405060708090a0b0c0d0e0f10', 'paused')",
            [],
        )
        .expect("paused status must be permitted by guardian_links CHECK constraint");
}

#[test]
fn guardian_family_learning_migration_preserves_existing_links_and_children() {
    use crate::guardian_approval::{self as approvals, ApprovalPayload, GuardianAnswer, Outgoing};

    let db = Database::open_in_memory().unwrap();
    db.run_migrations_from(&MIGRATIONS[..67]).unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO guardian_links (id, side, peer_did, shared_key, status, created_at)
         VALUES ('l-pre', 'guardian', 'did:key:zChild', zeroblob(32), 'active', '2026-10-01 12:00:00'),
                ('my-adult', 'ward', 'did:key:zParent', zeroblob(32), 'active', '2026-10-01 12:00:00');
         INSERT INTO guardian_activity_rows (link_id, table_name, entity_id, payload_json, updated_at)
         VALUES ('l-pre', 'enrollments', 'en1', '{}', '2026-10-01 12:05:00');",
    ).unwrap();
    let now = chrono::Utc::now();
    let request = approvals::ask(
        conn,
        "study-model",
        ApprovalPayload::AiConnection {
            connection_name: "Study model".into(),
            endpoint: "https://models.example/v1".into(),
            model: "study".into(),
        },
        None,
        now,
    )
    .unwrap();
    let Outgoing::Request(message) = approvals::outgoing(conn, "my-adult").unwrap().remove(0)
    else {
        panic!("missing pending request");
    };
    approvals::mark_sent(conn, "my-adult", &request.id, request.status).unwrap();
    approvals::receive_request(conn, "l-pre", &message).unwrap();
    assert!(approvals::answer(conn, "l-pre", &request.id, GuardianAnswer::Allow, now).unwrap());

    assert_eq!(
        super::run_migrations_on_connection(db.conn()).unwrap(),
        MIGRATIONS.len() - 67
    );

    let (status, linked_from, link_label): (String, Option<String>, String) = db
        .conn()
        .query_row(
            "SELECT status, linked_from, link_label FROM guardian_links WHERE id = 'l-pre'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(status, "active");
    assert_eq!(linked_from.as_deref(), Some("2026-10-01 12:00:00"));
    assert_eq!(link_label, "linked_adult");

    let row_count: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM guardian_activity_rows WHERE link_id = 'l-pre'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(row_count, 1);

    assert!(approvals::outgoing(conn, "my-adult").unwrap().is_empty());
    let answers = approvals::undelivered(conn, "l-pre").unwrap();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].request_id, request.id);
    assert_eq!(answers[0].answer, GuardianAnswer::Allow);
}

#[test]
fn provisional_notifications_unknown_histories_are_refused_without_rewriting_them() {
    for damage in [
        "UPDATE _migrations SET name = 'unknown_notifications' WHERE version = 18",
        "UPDATE _migrations SET name = 'other_baseline' WHERE version = 1",
        "DELETE FROM _migrations WHERE version = 5",
        "INSERT INTO _migrations (version, name) VALUES (19, 'unknown_extension')",
    ] {
        let db = provisional_notification_database();
        db.conn().execute_batch(damage).unwrap();
        let history = || {
            db.conn()
                .prepare("SELECT version, name, applied_at FROM _migrations ORDER BY version")
                .unwrap()
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = history();
        assert!(db.run_migrations().is_err());
        assert_eq!(history(), before);
        assert!(!columns(db.conn(), "tutoring_sessions").contains(&"kind".to_string()));
        assert_eq!(
            crate::notifications::list(db.conn(), None, false)
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn keyword_search_backfills_existing_course_metadata_on_upgrade() {
    let db = Database::open_in_memory().unwrap();
    let before = MIGRATIONS
        .iter()
        .position(|(version, _, _)| *version == 64)
        .unwrap();
    db.run_migrations_from(&MIGRATIONS[..before]).unwrap();
    db.conn()
        .execute(
            "INSERT INTO courses (id, title, author_address) VALUES ('c', 'Geometry', 'author')",
            [],
        )
        .unwrap();
    assert!(crate::keyword_search::search(db.conn(), "geom")
        .unwrap()
        .is_empty());
    db.run_migrations().unwrap();
    let hits = crate::keyword_search::search(db.conn(), "geom").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "c");
}

#[test]
fn review_context_preserves_custom_submissions_across_profile_reopens() {
    let directory = tempfile::tempdir().unwrap();
    let key = [0x37; 32];
    for previous in [None, Some(65), Some(74), Some(78), Some(79), Some(80)] {
        let path = directory
            .path()
            .join(format!("profile-{}.db", previous.unwrap_or(0)));
        {
            let db = Database::open_encrypted(&path, &key).unwrap();
            if let Some(previous) = previous {
                let count = MIGRATIONS.partition_point(|(version, _, _)| *version <= previous);
                db.run_migrations_from(&MIGRATIONS[..count]).unwrap();
                db.conn().execute(
                    "INSERT INTO plugin_irl_submissions(id,plugin_id,learner_did,submission_json,skills_json,status)
                     VALUES ('attempt','field-notes','learner','{\"comment\":\"Original field notes\"}','[]','pending')",
                    [],
                ).unwrap();
            } else {
                db.run_migrations().unwrap();
                crate::plugins::irl_review::submit(
                    &db,
                    "field-notes",
                    None,
                    None,
                    None,
                    "learner",
                    r#"{"comment":"Original field notes"}"#,
                    "[]",
                    Some(&crate::plugins::irl_review::SubmissionContext {
                        prompt: Some("Observe three roots".into()),
                        plugin_version: "2.7".into(),
                    }),
                )
                .unwrap();
            }
        }
        let mut first_history = None;
        for _ in 0..2 {
            let db = Database::open_encrypted(&path, &key).unwrap();
            db.run_migrations().unwrap();
            let rows = crate::plugins::irl_review::list_for_learner(&db, "learner", None).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(
                rows[0].submission_json,
                r#"{"comment":"Original field notes"}"#
            );
            assert_eq!(rows[0].status, "pending");
            assert_eq!(
                rows[0].frozen_prompt.as_deref(),
                previous.is_none().then_some("Observe three roots")
            );
            assert_eq!(
                rows[0].plugin_version.as_deref(),
                previous.is_none().then_some("2.7")
            );
            let history: Vec<(i64, String, String)> = db
                .conn()
                .prepare("SELECT version, name, applied_at FROM _migrations ORDER BY version")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(
                history
                    .iter()
                    .map(|(v, name, _)| (*v, name.as_str()))
                    .collect::<Vec<_>>(),
                MIGRATIONS
                    .iter()
                    .map(|(v, name, _)| (*v, *name))
                    .collect::<Vec<_>>()
            );
            if let Some(first) = &first_history {
                assert_eq!(&history, first);
            } else {
                first_history = Some(history);
            }
        }
    }
}

#[test]
fn application_approval_upgrade_keeps_applications_and_requests() {
    let db = Database::open_in_memory().unwrap();
    let previous = MIGRATIONS.partition_point(|(version, _, _)| *version < 96);
    db.run_migrations_from(&MIGRATIONS[..previous]).unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO applications (id, cloud_origin, org_id, listing_id, listing_revision, organisation, title, state, revision, created_at)
             VALUES ('app', 'https://c.example', 'org', 'listing', 1, 'Kestrel', 'Engineer', 'submitted', 3, 't');
         INSERT INTO application_tokens VALUES ('app', 'token');
         INSERT INTO application_shares (id, application_id, credential_id, phase, created_at)
             VALUES ('share', 'app', 'credential', 'shared', 't');
         INSERT INTO hiring_messages (id, application_id, event_key, kind, title, at, received_at)
             VALUES ('message', 'app', 'k', 'notice', 'Moved', 't', 't');
         INSERT INTO interview_feedback (application_id, fetched_at) VALUES ('app', 't');
         INSERT INTO application_rounds (application_id, round_id, title, status, updated_at)
             VALUES ('app', 'round', 'Interview', 'booked', 't');
         INSERT INTO no_show_reports (application_id, round_id, requested_at, reported_at)
             VALUES ('app', 'round', 't', 't');
         INSERT INTO guardian_links (id, side, peer_did, shared_key, status)
             VALUES ('link', 'guardian', 'did:key:z', zeroblob(32), 'active');
         INSERT INTO guardian_approval_requests (id, kind, subject, payload_json, binding, status, requested_at)
             VALUES ('request', 'org_grant', 'access', '{}', 'b', 'approved', 't');
         INSERT INTO org_grant_requests (request_id, change, choices_json, created_at)
             VALUES ('request', 'grant', '{}', 't');
         INSERT INTO guardian_ward_requests (id, link_id, kind, payload_json, binding, requested_at, status, received_at)
             VALUES ('ward', 'link', 'org_grant', '{}', 'b', 't', 'pending', 't');",
    )
    .unwrap();
    db.run_migrations().unwrap();
    let kept: (String, i64) = conn
        .query_row(
            "SELECT state, revision FROM applications WHERE id = 'app' AND submit_key IS NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, ("submitted".into(), 3));
    let rows = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    let of_the_application = [
        "application_tokens",
        "application_shares",
        "hiring_messages",
        "interview_feedback",
        "application_rounds",
        "no_show_reports",
    ];
    for table in of_the_application.iter().chain(&[
        "guardian_approval_requests",
        "org_grant_requests",
        "guardian_ward_requests",
    ]) {
        assert_eq!(rows(table), 1, "{table}");
    }
    assert!(!conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
    // Every table that refers to an application still does.
    let mut referring: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT m.name FROM sqlite_schema m, pragma_foreign_key_list(m.name) f \
             WHERE m.type = 'table' AND f.\"table\" = 'applications'",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    referring.sort();
    let mut expected = of_the_application.to_vec();
    expected.sort_unstable();
    assert_eq!(referring, expected);
    conn.execute("DELETE FROM applications", []).unwrap();
    for table in of_the_application {
        assert_eq!(rows(table), 0, "{table}");
    }
}

#[test]
fn private_delivery_upgrade_keeps_local_evidence_and_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.db");
    let key = [0x42; 32];
    let db = Database::open_encrypted(&path, &key).unwrap();
    let previous = MIGRATIONS.partition_point(|(version, _, _)| *version < 79);
    db.run_migrations_from(&MIGRATIONS[..previous]).unwrap();
    db.conn().execute_batch(
        "INSERT INTO courses(id,title,author_address) VALUES('course','Circuit','author');
         INSERT INTO course_chapters(id,course_id,title) VALUES('chapter','course','Lab');
         INSERT INTO course_elements(id,chapter_id,title,element_type)
             VALUES('activity','chapter','Upload','plugin');
         INSERT INTO enrollments(id,course_id) VALUES('en','course');
         INSERT INTO irl_attempts(id,learner_did,enrollment_id,element_id,number,course_id,
             activity_version,plugin_cid,plugin_version,config_json,started_at)
             VALUES('attempt','learner','en','activity',1,'course','v','bundle','1','{}','t');
         INSERT INTO irl_evidence_revisions(attempt_id,number,submitted_at,late,evidence_hash,comment,skills_json)
             VALUES('attempt',1,'t',0,'hash','comment','[]');
         INSERT INTO irl_private_files VALUES('attempt',1,0,'file.txt','text/plain',x'0102');
         INSERT INTO irl_review_drafts VALUES('attempt','ta','draft');
         ALTER TABLE irl_attempts RENAME COLUMN reviewer_did TO prior_reviewer;
         ALTER TABLE irl_attempts ADD COLUMN reviewer_did TEXT;
         UPDATE irl_attempts SET reviewer_did='ta';
         ALTER TABLE irl_attempts DROP COLUMN prior_reviewer;",
    ).unwrap();
    db.run_migrations().unwrap();
    drop(db);
    let db = Database::open_encrypted(&path, &key).unwrap();
    db.run_migrations().unwrap();
    let stored = db
        .conn()
        .query_row(
            "SELECT a.remote, r.receipt, f.bytes, d.draft_json, a.reviewer_did
         FROM irl_attempts a JOIN irl_evidence_revisions r ON r.attempt_id=a.id
         JOIN irl_private_files f ON f.attempt_id=a.id AND f.revision=r.number
         JOIN irl_review_drafts d ON d.attempt_id=a.id WHERE a.id='attempt'",
            [],
            |r| {
                Ok((
                    r.get::<_, bool>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        stored,
        (
            false,
            "saved_local".into(),
            vec![1, 2],
            "draft".into(),
            "ta".into()
        )
    );
    assert!(!db
        .conn()
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
    let insert_attempt =
        "INSERT INTO irl_attempts(id,learner_did,enrollment_id,element_id,number,course_id,
        activity_version,plugin_cid,plugin_version,config_json,started_at,remote)
        VALUES(?1,'peer',?2,'activity',1,'course','v','bundle','1','{}','t',?3)";
    assert!(db
        .conn()
        .execute(
            insert_attempt,
            rusqlite::params!["orphan", "missing", false]
        )
        .is_err());
    db.conn()
        .execute(insert_attempt, rusqlite::params!["remote", "en", true])
        .unwrap();
    db.conn()
        .execute("DELETE FROM enrollments WHERE id='en'", [])
        .unwrap();
    assert!(!db
        .conn()
        .prepare("SELECT 1 FROM irl_private_files")
        .unwrap()
        .exists([])
        .unwrap());
    assert!(db
        .conn()
        .prepare("SELECT 1 FROM irl_attempts WHERE id='remote' AND remote")
        .unwrap()
        .exists([])
        .unwrap());
}
