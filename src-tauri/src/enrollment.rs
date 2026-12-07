//! Enrolment: a learner taking a course.
//!
//! Enrolling freezes the exact verified course document the learner signed
//! up for (its CID, version and completion policy), so later edits to the
//! course never change what an existing enrolment is measured against. An
//! enrolment also holds the learner's progress on each element and their
//! recorded answers to built-in assessment elements. The enrolment
//! commands, and chat when the learner allows an `enroll` proposal, go
//! through here.

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::crypto::hash::entity_id;
use crate::domain::course_document::{CourseCompletionPolicy, COURSE_DOCUMENT_VERSION};
use crate::domain::enrollment::{ElementProgress, Enrollment, UpdateProgressRequest};
use crate::learning_records;

/// Why an enrolment operation failed. Its display is the text the commands
/// return.
#[derive(Debug, thiserror::Error)]
pub enum EnrollmentError {
    #[error("{0}")]
    Audience(String),
    #[error("no identity found — generate a wallet first: {0}")]
    NoIdentity(#[source] rusqlite::Error),
    #[error("course has no verified document to enroll in; publish or hydrate it first")]
    NoVerifiedDocument,
    #[error("already enrolled in this course")]
    AlreadyEnrolled,
    #[error("this upload records progress when evidence is saved or a grade is released")]
    ReviewProgress,
    #[error("no such enrolment")]
    NotEnrolled,
    #[error("that lesson is not in this enrolment's course")]
    NotInCourse,
    #[error("reading position is only recorded for text lessons")]
    NotTextLesson,
    #[error("reading position must be a finite non-negative offset")]
    InvalidReadingPosition,
    #[error("only a completed or left course can be restarted")]
    NotFinished,
    #[error("verified course document CID must be canonical lowercase 32-byte hex")]
    NonCanonicalCid,
    #[error("invalid verified course document version")]
    InvalidVersion,
    #[error("unsupported verified course document version: {0}")]
    UnsupportedVersion(u32),
    /// The stored completion policy does not parse or validate.
    #[error("invalid completion policy projection: {0}")]
    InvalidPolicy(String),
    #[error("canonicalize completion policy: {0}")]
    CanonicalizePolicy(String),
    #[error("completion policy projection is not canonical JSON")]
    NonCanonicalPolicy,
    #[error("failed to record element submission: {0}")]
    RecordSubmission(#[source] rusqlite::Error),
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}

// Order by most recent learner activity so the dashboard "pick up where
// you left off" card surfaces the course/tutorial the user last
// viewed/progressed. Activity is the latest element_progress.updated_at
// (written whenever an element is opened or completed); enrollments with
// no progress yet fall back to enrolled_at.
const LAST_ACTIVITY: &str = "COALESCE(\
    (SELECT MAX(ep.updated_at) FROM element_progress ep \
     WHERE ep.enrollment_id = enrollments.id), enrolled_at)";

/// The learner's enrolments, optionally with one status, most recently
/// active first.
pub fn list(
    db: &crate::db::Database,
    status: Option<String>,
) -> Result<Vec<Enrollment>, EnrollmentError> {
    let (sql, param_values): (String, Vec<Box<dyn rusqlite::types::ToSql>>) = if let Some(ref s) =
        status
    {
        (
                format!(
                    "SELECT {ENROLLMENT_COLUMNS} FROM enrollments WHERE status = ?1 ORDER BY {LAST_ACTIVITY} DESC"
                ),
                vec![Box::new(s.clone())],
            )
    } else {
        (
            format!("SELECT {ENROLLMENT_COLUMNS} FROM enrollments ORDER BY {LAST_ACTIVITY} DESC"),
            vec![],
        )
    };

    let params_ref: Vec<&dyn rusqlite::types::ToSql> =
        param_values.iter().map(|v| v.as_ref()).collect();

    let mut stmt = db.conn().prepare(&sql)?;

    let enrollments = stmt
        .query_map(params_ref.as_slice(), enrollment_from_row)?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(enrollments)
}

/// Enrols the learner in a course, freezing its verified document. Refused
/// for a course with no verified document and when already enrolled.
pub fn enroll(db: &crate::db::Database, course_id: &str) -> Result<Enrollment, EnrollmentError> {
    // Get the local user's stake address for deterministic ID
    let stake_address: String = db
        .conn()
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .map_err(EnrollmentError::NoIdentity)?;

    // Read only the projection written by verified publication/hydration.
    let course_binding: Option<(Option<String>, Option<i64>, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT content_cid, course_document_version, completion_policy_json \
             FROM courses WHERE id = ?1",
            params![course_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((Some(course_document_cid), Some(course_document_version), completion_policy_json)) =
        course_binding
    else {
        return Err(EnrollmentError::NoVerifiedDocument);
    };
    validate_course_binding(
        &course_document_cid,
        course_document_version,
        completion_policy_json.as_deref(),
    )?;

    // Check for existing active enrollment
    let already_enrolled: bool = db.conn().query_row(
        "SELECT COUNT(*) > 0 FROM enrollments WHERE course_id = ?1 AND status = 'active'",
        params![course_id],
        |row| row.get(0),
    )?;

    if already_enrolled {
        return Err(EnrollmentError::AlreadyEnrolled);
    }

    let id = entity_id(&[&stake_address, course_id, &course_document_cid]);

    db.conn().execute(
        "INSERT INTO enrollments \
             (id, course_id, course_document_cid, course_document_version, completion_policy_json) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            course_id,
            course_document_cid,
            course_document_version,
            completion_policy_json,
        ],
    )?;

    let enrollment = get(db, &id)?.ok_or(EnrollmentError::NotEnrolled)?;
    learning_records::log_unwritten(learning_records::record_enrolment(db.conn(), &enrollment));
    Ok(enrollment)
}

/// One enrolment by id.
fn get(db: &crate::db::Database, id: &str) -> Result<Option<Enrollment>, EnrollmentError> {
    Ok(db
        .conn()
        .query_row(
            &format!("SELECT {ENROLLMENT_COLUMNS} FROM enrollments WHERE id = ?1"),
            params![id],
            enrollment_from_row,
        )
        .optional()?)
}

/// The columns [`enrollment_from_row`] reads, in its order.
const ENROLLMENT_COLUMNS: &str = "id, course_id, course_document_cid, course_document_version, \
     completion_policy_json, enrolled_at, completed_at, status, updated_at, \
     (SELECT b.element_id FROM enrollment_bookmarks b WHERE b.id = enrollments.id)";

fn enrollment_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Enrollment> {
    Ok(Enrollment {
        id: row.get(0)?,
        course_id: row.get(1)?,
        course_document_cid: row.get(2)?,
        course_document_version: row.get(3)?,
        completion_policy_json: row.get(4)?,
        enrolled_at: row.get(5)?,
        completed_at: row.get(6)?,
        status: row.get(7)?,
        updated_at: row.get(8)?,
        last_element_id: row.get(9)?,
    })
}

/// Leaves a course: the enrolment becomes `dropped`. Its progress, recorded
/// answers and credentials stay. The caller then releases the plugins no
/// other course keeps (see [`crate::plugins::lifecycle`]).
pub fn leave(db: &crate::db::Database, enrollment_id: &str) -> Result<Enrollment, EnrollmentError> {
    let changed = db.conn().execute(
        "UPDATE enrollments SET status = 'dropped', updated_at = datetime('now') WHERE id = ?1",
        params![enrollment_id],
    )?;
    if changed == 0 {
        return Err(EnrollmentError::NotEnrolled);
    }
    get(db, enrollment_id)?.ok_or(EnrollmentError::NotEnrolled)
}

/// Starts a completed or left course again, against the same course
/// document: the enrolment becomes `active` with no progress and no last
/// lesson, so the player opens the first lesson. Recorded
/// answers and credentials stay, as evidence of the earlier run. Refused
/// while another enrolment in the course is active.
pub fn restart(
    db: &crate::db::Database,
    enrollment_id: &str,
) -> Result<Enrollment, EnrollmentError> {
    let current = get(db, enrollment_id)?.ok_or(EnrollmentError::NotEnrolled)?;
    if current.status == "active" {
        return Err(EnrollmentError::NotFinished);
    }
    let other_active: bool = db.conn().query_row(
        "SELECT COUNT(*) > 0 FROM enrollments WHERE course_id = ?1 AND status = 'active'",
        params![current.course_id],
        |row| row.get(0),
    )?;
    if other_active {
        return Err(EnrollmentError::AlreadyEnrolled);
    }
    let tx = db.conn().unchecked_transaction()?;
    tx.execute(
        "DELETE FROM element_progress WHERE enrollment_id = ?1",
        params![enrollment_id],
    )?;
    tx.execute(
        "DELETE FROM plugin_element_state WHERE element_id IN ( \
             SELECT e.id FROM course_elements e JOIN course_chapters c ON c.id = e.chapter_id \
             WHERE c.course_id = ?1)",
        params![current.course_id],
    )?;
    tx.execute(
        "DELETE FROM reading_positions WHERE course_id = ?1",
        params![current.course_id],
    )?;
    tx.execute(
        "UPDATE enrollments SET status = 'active', completed_at = NULL, last_element_id = NULL, \
             enrolled_at = datetime('now'), updated_at = datetime('now') WHERE id = ?1",
        params![enrollment_id],
    )?;
    write_bookmark(&tx, enrollment_id, None)?;
    tx.commit()?;
    get(db, enrollment_id)?.ok_or(EnrollmentError::NotEnrolled)
}

/// Where the player opens a course: a lesson and its chapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResumeLesson {
    pub chapter_id: String,
    pub element_id: String,
}

/// The lesson the player opens in a course, in order of preference: the
/// lesson the URL names (`requested`), the last lesson opened in the
/// course's enrolment, its first incomplete lesson, the first lesson. A
/// lesson no longer in the course falls through to the next rule. `None`
/// only for a course with no lessons. Home's continue action opens the
/// player without a lesson, so it lands on the same one.
pub fn resume_lesson(
    db: &crate::db::Database,
    course_id: &str,
    requested: Option<&str>,
) -> Result<Option<ResumeLesson>, EnrollmentError> {
    let lessons = course_lessons(db, course_id)?;
    // The course's first enrolment in `list` order, which is the one the
    // player shows and records into.
    let enrollment: Option<(String, Option<String>)> = db
        .conn()
        .query_row(
            &format!(
                "SELECT id, (SELECT b.element_id FROM enrollment_bookmarks b WHERE b.id = enrollments.id) FROM enrollments WHERE course_id = ?1 \
                 ORDER BY {LAST_ACTIVITY} DESC LIMIT 1"
            ),
            params![course_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (enrollment_id, last) = enrollment.unzip();
    let completed: std::collections::HashSet<String> = match &enrollment_id {
        Some(id) => db
            .conn()
            .prepare(
                "SELECT element_id FROM element_progress \
                 WHERE enrollment_id = ?1 AND status = 'completed'",
            )?
            .query_map(params![id], |row| row.get(0))?
            .collect::<Result<_, _>>()?,
        None => Default::default(),
    };
    let named = |id: Option<&str>| id.and_then(|id| lessons.iter().find(|l| l.element_id == id));
    Ok(named(requested)
        .or_else(|| named(last.flatten().as_deref()))
        .or_else(|| lessons.iter().find(|l| !completed.contains(&l.element_id)))
        .or_else(|| lessons.first())
        .cloned())
}

/// Every lesson in a course, in course order.
fn course_lessons(
    db: &crate::db::Database,
    course_id: &str,
) -> Result<Vec<ResumeLesson>, EnrollmentError> {
    let mut stmt = db.conn().prepare(
        "SELECT e.chapter_id, e.id FROM course_elements e \
         JOIN course_chapters c ON c.id = e.chapter_id \
         WHERE c.course_id = ?1 ORDER BY c.position, e.position",
    )?;
    let lessons = stmt
        .query_map(params![course_id], |row| {
            Ok(ResumeLesson {
                chapter_id: row.get(0)?,
                element_id: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(lessons)
}

/// Records the lesson the learner opened as the enrolment's last lesson.
/// The bookmark has its own sync timestamp. Refused for a
/// lesson outside the enrolment's course.
pub fn record_last_lesson(
    db: &crate::db::Database,
    enrollment_id: &str,
    element_id: &str,
) -> Result<(), EnrollmentError> {
    let course_id: String = db
        .conn()
        .query_row(
            "SELECT course_id FROM enrollments WHERE id = ?1",
            params![enrollment_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(EnrollmentError::NotEnrolled)?;
    if !course_lessons(db, &course_id)?
        .iter()
        .any(|lesson| lesson.element_id == element_id)
    {
        return Err(EnrollmentError::NotInCourse);
    }
    write_bookmark(db.conn(), enrollment_id, Some(element_id))?;
    Ok(())
}

fn write_bookmark(
    conn: &rusqlite::Connection,
    enrollment_id: &str,
    element_id: Option<&str>,
) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO enrollment_bookmarks(id, element_id, updated_at)
         VALUES (?1, ?2, strftime('%Y-%m-%d %H:%M:%f','now'))
         ON CONFLICT(id) DO UPDATE SET element_id=excluded.element_id,
             updated_at=max(excluded.updated_at, strftime('%Y-%m-%d %H:%M:%f', enrollment_bookmarks.updated_at, '+0.001 seconds'))
         WHERE element_id IS NOT excluded.element_id",
        params![enrollment_id, element_id],
    )
}

/// Saves how far down a text lesson the learner has read on this device.
/// Stored in a device-only, per-profile table outside `SYNCABLE_TABLES`,
/// settings sync and the guardian snapshot. Refused for lessons outside the
/// course, non-text lessons, and negative or non-finite offsets.
pub fn save_reading_position(
    db: &crate::db::Database,
    course_id: &str,
    element_id: &str,
    scroll_top: f64,
) -> Result<(), EnrollmentError> {
    if !scroll_top.is_finite() || scroll_top < 0.0 {
        return Err(EnrollmentError::InvalidReadingPosition);
    }
    let element_type: String = db
        .conn()
        .query_row(
            "SELECT e.element_type FROM course_elements e \
             JOIN course_chapters c ON c.id = e.chapter_id \
             WHERE c.course_id = ?1 AND e.id = ?2",
            params![course_id, element_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(EnrollmentError::NotInCourse)?;
    if element_type != "text" {
        return Err(EnrollmentError::NotTextLesson);
    }
    db.conn().execute(
        &format!(
            "INSERT INTO reading_positions (course_id, element_id, scroll_top)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                 SELECT 1 FROM element_progress
                 WHERE element_id = ?2 AND status = 'completed' AND enrollment_id = (
                     SELECT id FROM enrollments WHERE course_id = ?1
                     ORDER BY {LAST_ACTIVITY} DESC LIMIT 1
                 )
             )
             ON CONFLICT(course_id, element_id) DO UPDATE SET
                 scroll_top = excluded.scroll_top, updated_at = datetime('now')"
        ),
        params![course_id, element_id, scroll_top],
    )?;
    Ok(())
}

/// Returns the saved scroll offset for a text lesson on this device, or `None`
/// if none has been saved (or it was cleared on completion).
pub fn get_reading_position(
    db: &crate::db::Database,
    course_id: &str,
    element_id: &str,
) -> Result<Option<f64>, EnrollmentError> {
    Ok(db
        .conn()
        .query_row(
            "SELECT scroll_top FROM reading_positions \
             WHERE course_id = ?1 AND element_id = ?2",
            params![course_id, element_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Clears the saved reading position for a lesson on this device (for example
/// once the learner completes it). Idempotent when nothing is saved.
pub fn clear_reading_position(
    db: &crate::db::Database,
    course_id: &str,
    element_id: &str,
) -> Result<(), EnrollmentError> {
    db.conn().execute(
        "DELETE FROM reading_positions WHERE course_id = ?1 AND element_id = ?2",
        params![course_id, element_id],
    )?;
    Ok(())
}

fn validate_course_binding(
    course_document_cid: &str,
    course_document_version: i64,
    completion_policy_json: Option<&str>,
) -> Result<(), EnrollmentError> {
    if course_document_cid.len() != 64
        || !course_document_cid
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(EnrollmentError::NonCanonicalCid);
    }
    let version =
        u32::try_from(course_document_version).map_err(|_| EnrollmentError::InvalidVersion)?;
    match version {
        COURSE_DOCUMENT_VERSION => {}
        _ => return Err(EnrollmentError::UnsupportedVersion(version)),
    }
    if let Some(json) = completion_policy_json {
        let policy: CourseCompletionPolicy = serde_json::from_str(json)
            .map_err(|error| EnrollmentError::InvalidPolicy(error.to_string()))?;
        policy
            .validate()
            .map_err(|error| EnrollmentError::InvalidPolicy(error.to_string()))?;
        let canonical = serde_json_canonicalizer::to_string(&policy)
            .map_err(|error| EnrollmentError::CanonicalizePolicy(error.to_string()))?;
        if canonical != json {
            return Err(EnrollmentError::NonCanonicalPolicy);
        }
    }
    Ok(())
}

/// Records progress on an element, creating or updating its row, and
/// returns it as stored.
pub fn update_progress(
    db: &crate::db::Database,
    enrollment_id: String,
    req: UpdateProgressRequest,
) -> Result<ElementProgress, EnrollmentError> {
    let reviewed: bool = db.conn().query_row(
        "SELECT EXISTS(SELECT 1 FROM course_elements WHERE id=?1 AND plugin_id=?2)",
        params![
            req.element_id,
            crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID
        ],
        |row| row.get(0),
    )?;
    if reviewed {
        if req.status != "in_progress" || req.score.is_some() {
            return Err(EnrollmentError::ReviewProgress);
        }
        if let Some(existing) = progress(db, &enrollment_id)?
            .into_iter()
            .find(|p| p.element_id == req.element_id)
        {
            return Ok(existing);
        }
    }
    persist_progress(db, enrollment_id, req)
}

pub(crate) fn persist_progress(
    db: &crate::db::Database,
    enrollment_id: String,
    req: UpdateProgressRequest,
) -> Result<ElementProgress, EnrollmentError> {
    let id = entity_id(&[&enrollment_id, &req.element_id]);
    let prior = db
        .conn()
        .query_row(
            "SELECT status, score FROM element_progress WHERE enrollment_id = ?1 AND element_id = ?2",
            params![enrollment_id, req.element_id],
            |row| {
                Ok(crate::learning_records::PriorProgress {
                    status: row.get(0)?,
                    score: row.get(1)?,
                })
            },
        )
        .optional()?;

    // Upsert: insert or update
    db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent, completed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, 0), CASE WHEN ?4='completed' THEN datetime('now') END)
                 ON CONFLICT(enrollment_id, element_id) DO UPDATE SET
                    status = ?4,
                    score = COALESCE(?5, score),
                    time_spent = COALESCE(?6, time_spent),
                    completed_at = CASE WHEN ?4 = 'completed' THEN datetime('now') ELSE completed_at END,
                    updated_at = datetime('now')",
                params![
                    id,
                    enrollment_id,
                    req.element_id,
                    req.status,
                    req.score,
                    req.time_spent,
                ],
            )?;

    // Read back the progress
    let progress: ElementProgress = db
            .conn()
            .query_row(
                "SELECT id, enrollment_id, element_id, status, score, time_spent, completed_at, updated_at \
                 FROM element_progress WHERE enrollment_id = ?1 AND element_id = ?2",
                params![enrollment_id, req.element_id],
                |row| {
                    Ok(ElementProgress {
                        id: row.get(0)?,
                        enrollment_id: row.get(1)?,
                        element_id: row.get(2)?,
                        status: row.get(3)?,
                        score: row.get(4)?,
                        time_spent: row.get(5)?,
                        completed_at: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )?;

    learning_records::log_unwritten(learning_records::record_progress(
        db.conn(),
        prior.as_ref(),
        &progress,
    ));

    // Post-migration 040: completion no longer triggers evidence
    // creation or aggregation. In the VC-first model, element
    // completion is expected to produce a Cardano completion-witness
    // tx; the Blockfrost observer (Session 2) auto-issues a signed
    // VC referencing that tx and writes it to `credentials`. That
    // wiring lands in a follow-up session; for now progress tracking
    // alone is preserved so learners still see their course state
    // move forward locally.
    Ok(progress)
}

/// All progress for an enrollment, by element.
pub fn progress(
    db: &crate::db::Database,
    enrollment_id: &str,
) -> Result<Vec<ElementProgress>, EnrollmentError> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, enrollment_id, element_id, status, score, time_spent, completed_at, updated_at \
             FROM element_progress WHERE enrollment_id = ?1 ORDER BY element_id",
        )?;

    let progress = stmt
        .query_map(params![enrollment_id], |row| {
            Ok(ElementProgress {
                id: row.get(0)?,
                enrollment_id: row.get(1)?,
                element_id: row.get(2)?,
                status: row.get(3)?,
                score: row.get(4)?,
                time_spent: row.get(5)?,
                completed_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(progress)
}

/// A learner's stored response to a built-in assessment element.
#[derive(Debug, Clone, Serialize)]
pub struct ElementSubmissionRecord {
    pub element_id: String,
    /// Raw, component-defined answer payload (selected option indices,
    /// short-answer text, essay body, per-question result). `None` for
    /// plugin submissions, whose inputs live in the iroh bundle.
    pub answers_json: Option<String>,
    pub score: f64,
    pub created_at: String,
}

/// Record a built-in assessment response (raw answers + score) to
/// `element_submissions`.
///
/// Quiz/MCQ/essay/assessment elements are graded entirely in the UI. This
/// persists the result so (a) it survives reload and can be reviewed when
/// the learner revisits the element, and (b) the completion-witness
/// assembler — which reads `element_submissions` — counts the element
/// toward course completion (it previously never saw built-in answers).
///
/// `answers_json` is the component-defined raw response payload. The row id
/// is deterministic from (element, enrollment, answers hash): resubmitting
/// identical answers is idempotent, while a changed answer records a new
/// attempt. Completion uses the best score; revisit shows the latest.
pub fn record_submission(
    db: &crate::db::Database,
    enrollment_id: String,
    element_id: String,
    element_type: String,
    answers_json: String,
    score: f64,
) -> Result<(), EnrollmentError> {
    record_quiz_submission(
        db,
        enrollment_id,
        element_id,
        element_type,
        answers_json,
        score,
        None,
    )
}

pub fn record_quiz_submission(
    db: &crate::db::Database,
    enrollment_id: String,
    element_id: String,
    element_type: String,
    answers_json: String,
    score: f64,
    attempt_id: Option<String>,
) -> Result<(), EnrollmentError> {
    let conn = db.conn();

    let score = score.clamp(0.0, 1.0);

    // Learner identifier — the local node's stake address. The completion
    // assembler doesn't read this column for built-ins, but the schema
    // requires it NOT NULL and it ties the row to the local learner.
    let learner_did: String = conn
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| "local-learner".to_string());

    // Reproducibility-bundle fields. Built-in assessments have no wasm
    // grader, so the grader id is a stable synthetic marker per element type
    // and the submission cid is the BLAKE3 of the raw answers.
    let submission_cid = blake3::hash(answers_json.as_bytes()).to_hex().to_string();
    let grader_cid = format!("builtin:{element_type}");
    let grader_version = "builtin-1";

    // Content the grader saw: the element's stored content cid, else a hash
    // of its inline content, else empty (the column is NOT NULL).
    let (content_cid, content_inline): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT content_cid, content_inline FROM course_elements WHERE id = ?1",
            params![element_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((None, None));
    let content_cid = content_cid
        .filter(|c| !c.is_empty())
        .or_else(|| content_inline.map(|c| blake3::hash(c.as_bytes()).to_hex().to_string()))
        .unwrap_or_default();

    let id = if let Some(attempt_id) = attempt_id {
        let binding = serde_json::json!([enrollment_id, element_id]);
        let nonce = attempt_id.strip_prefix(&format!("quiz:{binding}/"));
        if nonce.and_then(|n| uuid::Uuid::parse_str(n).ok()).is_none() {
            return Err(EnrollmentError::Audience("invalid quiz attempt".into()));
        }
        attempt_id
    } else {
        entity_id(&[&element_id, &enrollment_id, &submission_cid])
    };

    crate::db::with_typed_transaction(conn, || {
        if id.starts_with("quiz:") {
            let locked: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM guardian_attempt_audiences WHERE attempt_id = ?1)",
                [&id],
                |r| r.get(0),
            )?;
            if !locked {
                return Err(EnrollmentError::Audience(
                    "preview this quiz audience first".into(),
                ));
            }
            let existing: Option<String> = conn
                .query_row(
                    "SELECT submission_cid FROM element_submissions WHERE id = ?1",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(cid) = existing {
                return if cid == submission_cid {
                    Ok(())
                } else {
                    Err(EnrollmentError::Audience(
                        "quiz attempt already submitted".into(),
                    ))
                };
            }
            let shared_retry: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM element_submissions WHERE enrollment_id = ?1 AND element_id = ?2)
                AND EXISTS(SELECT 1 FROM guardian_assessment_disclosures WHERE attempt_id = ?3 AND disclosure_scope != 'none')",
            params![enrollment_id, element_id, id], |r| r.get(0))?;
            if shared_retry {
                return Err(EnrollmentError::Audience("start a private retry".into()));
            }
        }

        conn.execute(
            "INSERT INTO element_submissions \
         (id, element_id, enrollment_id, submission_cid, grader_cid, content_cid, \
          score, answers_json, learner_did, grader_version, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, datetime('now')) \
         ON CONFLICT(id) DO UPDATE SET \
            score = ?7, answers_json = ?8, created_at = datetime('now')",
            params![
                id,
                element_id,
                enrollment_id,
                submission_cid,
                grader_cid,
                content_cid,
                score,
                answers_json,
                learner_did,
                grader_version,
            ],
        )
        .map_err(EnrollmentError::RecordSubmission)?;

        // Only the opted-in recipient rows retain the quiz grader's aggregate.
        // The guardian projection never opens the local answer document.
        if element_type == "quiz" {
            #[derive(serde::Deserialize)]
            struct QuizGrade {
                result: GradedAnswers,
            }
            #[derive(serde::Deserialize)]
            struct GradedAnswers {
                answers: Vec<ItemGrade>,
            }
            #[derive(serde::Deserialize)]
            struct ItemGrade {
                correct: bool,
            }
            if let Ok(grade) = serde_json::from_str::<QuizGrade>(&answers_json) {
                let items = grade.result.answers;
                if !items.is_empty() {
                    conn.execute(
                        "UPDATE guardian_assessment_disclosures SET graded_items=?,full_credit_items=?
                         WHERE attempt_id=? AND disclosure_scope='outcome_and_evidence'
                         AND share_breakdown=1 AND is_practice=0",
                        params![items.len() as i64, items.iter().filter(|item| item.correct).count() as i64, id],
                    )?;
                }
            }
        }
        Ok(())
    })
}

/// Return the learner's latest recorded response for an element so the
/// player can restore and display it on revisit. `None` if never submitted.
pub fn latest_submission(
    db: &crate::db::Database,
    enrollment_id: &str,
    element_id: &str,
) -> Result<Option<ElementSubmissionRecord>, EnrollmentError> {
    let row = db
        .conn()
        .query_row(
            "SELECT element_id, answers_json, score, created_at FROM element_submissions \
             WHERE enrollment_id = ?1 AND element_id = ?2 \
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            params![enrollment_id, element_id],
            |row| {
                Ok(ElementSubmissionRecord {
                    element_id: row.get(0)?,
                    answers_json: row.get(1)?,
                    score: row.get(2)?,
                    created_at: row.get(3)?,
                })
            },
        )
        .optional()?;

    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::{
        clear_reading_position, enroll, get_reading_position, leave, list, record_last_lesson,
        restart, resume_lesson, save_reading_position, update_progress, EnrollmentError,
    };
    use crate::crypto::hash::entity_id;
    use crate::db::Database;
    use crate::domain::enrollment::UpdateProgressRequest;
    use alexandria_verify::course::{
        AuthorizedAttestor, CourseCompletionPolicy, EvidenceRequirement,
        COMPLETION_POLICY_FORMAT_VERSION,
    };
    use alexandria_verify::did::did_from_verifying_key;
    use ed25519_dalek::SigningKey;
    use rusqlite::params;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn setup_identity(db: &Database) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1u', 'addr_test1q')",
                [],
            )
            .unwrap();
    }

    fn policy_json(seed: u8) -> String {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let policy = CourseCompletionPolicy {
            format_version: COMPLETION_POLICY_FORMAT_VERSION,
            required_attestors: 1,
            authorized_attestors: vec![AuthorizedAttestor {
                did: did_from_verifying_key(&key.verifying_key()),
                public_key_hex: hex::encode(key.verifying_key().as_bytes()),
            }],
            evidence_requirements: vec![EvidenceRequirement {
                kind: "completion-root".into(),
                format_version: 1,
            }],
        };
        serde_json_canonicalizer::to_string(&policy).unwrap()
    }

    #[test]
    fn enroll_requires_a_verified_course_document_projection() {
        let db = test_db();
        setup_identity(&db);
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Draft', 'author')",
                [],
            )
            .unwrap();

        let error = enroll(&db, "c1").unwrap_err();
        assert!(
            matches!(error, EnrollmentError::NoVerifiedDocument),
            "got: {error:?}"
        );
    }

    #[test]
    fn enrollment_freezes_exact_cid_version_and_policy() {
        let db = test_db();
        setup_identity(&db);
        let first_cid = "11".repeat(32);
        let second_cid = "22".repeat(32);
        let first_policy = policy_json(1);
        let second_policy = policy_json(2);
        db.conn()
            .execute(
                "INSERT INTO courses \
                 (id, title, author_address, content_cid, course_document_version, completion_policy_json) \
                 VALUES ('c1', 'Course', 'author', ?1, 2, ?2)",
                params![first_cid, first_policy],
            )
            .unwrap();

        let enrolled = enroll(&db, "c1").unwrap();
        assert_eq!(
            enrolled.course_document_cid.as_deref(),
            Some(first_cid.as_str())
        );
        assert_eq!(enrolled.course_document_version, Some(2));
        assert_eq!(
            enrolled.completion_policy_json.as_deref(),
            Some(first_policy.as_str())
        );
        assert!(matches!(
            enroll(&db, "c1"),
            Err(EnrollmentError::AlreadyEnrolled)
        ));

        db.conn()
            .execute(
                "UPDATE courses SET content_cid = ?1, completion_policy_json = ?2 WHERE id = 'c1'",
                params![second_cid, second_policy],
            )
            .unwrap();
        let rows = list(&db, None).unwrap();
        assert_eq!(
            rows[0].course_document_cid.as_deref(),
            Some(first_cid.as_str())
        );
        assert_eq!(
            rows[0].completion_policy_json.as_deref(),
            Some(first_policy.as_str())
        );
    }

    #[test]
    fn malformed_policy_projection_is_not_enrolled() {
        let db = test_db();
        setup_identity(&db);
        db.conn()
            .execute(
                "INSERT INTO courses \
                 (id, title, author_address, content_cid, course_document_version, completion_policy_json) \
                 VALUES ('c1', 'Course', 'author', ?1, 2, '{\"required_attestors\":0}')",
                ["11".repeat(32)],
            )
            .unwrap();

        let error = enroll(&db, "c1").unwrap_err();
        assert!(
            matches!(error, EnrollmentError::InvalidPolicy(_)),
            "got: {error:?}"
        );
    }

    /// Version 2 is the only accepted course document format, and signing and
    /// verification already refuse version 1. A course row stored before that
    /// change still carries version 1, and enrolment reads it straight from
    /// the row -- so that is the path that has to refuse, and it had no test.
    #[test]
    fn a_stored_version_one_document_is_not_enrolled() {
        let db = test_db();
        setup_identity(&db);
        db.conn()
            .execute(
                "INSERT INTO courses \
                 (id, title, author_address, content_cid, course_document_version) \
                 VALUES ('c1', 'Course', 'author', ?1, 1)",
                ["11".repeat(32)],
            )
            .unwrap();

        let error = enroll(&db, "c1").unwrap_err();
        assert!(
            matches!(error, EnrollmentError::UnsupportedVersion(1)),
            "got: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            "unsupported verified course document version: 1",
            "the text the course page shows is unchanged"
        );
        let enrolled: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM enrollments", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            enrolled, 0,
            "a refused document must not leave an enrollment"
        );
    }

    fn setup_enrollment(db: &Database) -> (String, String) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1u', 'addr_test1q')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Course', 'stake_test1u')",
                [],
            )
            .unwrap();
        let enrollment_id = entity_id(&["stake_test1u", "c1"]);
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id) VALUES (?1, 'c1')",
                params![enrollment_id],
            )
            .unwrap();
        (enrollment_id, "c1".into())
    }

    #[test]
    fn leaving_keeps_progress_and_restarting_starts_over() {
        let db = test_db();
        let (enrollment_id, _) = setup_enrollment(&db);
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Ch', 0)",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
                 VALUES ('el1', 'ch1', 'Lesson', 'text', 0)",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status) \
                 VALUES ('p1', ?1, 'el1', 'completed')",
                params![enrollment_id],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO plugin_element_state (element_id, plugin_id, state_json) VALUES ('el1', 'x', '{}')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE enrollments SET status = 'completed', completed_at = datetime('now') WHERE id = ?1",
                params![enrollment_id],
            )
            .unwrap();
        let count = |sql: &str| -> i64 { db.conn().query_row(sql, [], |r| r.get(0)).unwrap() };

        let left = leave(&db, &enrollment_id).unwrap();
        assert_eq!(left.status, "dropped");
        assert_eq!(count("SELECT COUNT(*) FROM element_progress"), 1);
        assert!(matches!(
            leave(&db, "missing"),
            Err(EnrollmentError::NotEnrolled)
        ));

        let again = restart(&db, &enrollment_id).unwrap();
        // Progress and plugin state are cleared; an active run cannot be
        // restarted again.
        assert_eq!(again.status, "active");
        assert!(again.completed_at.is_none());
        assert_eq!(count("SELECT COUNT(*) FROM element_progress"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM plugin_element_state"), 0);
        assert!(matches!(
            restart(&db, &enrollment_id),
            Err(EnrollmentError::NotFinished)
        ));
    }

    #[test]
    fn restarting_is_refused_while_another_run_of_the_course_is_active() {
        let db = test_db();
        let (enrollment_id, _) = setup_enrollment(&db);
        leave(&db, &enrollment_id).unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id) VALUES ('newer', 'c1')",
                [],
            )
            .unwrap();
        assert!(matches!(
            restart(&db, &enrollment_id),
            Err(EnrollmentError::AlreadyEnrolled)
        ));
    }

    #[test]
    fn enrollment_insert_and_read() {
        let db = test_db();
        let (enrollment_id, _) = setup_enrollment(&db);

        let (id, status): (String, String) = db
            .conn()
            .query_row(
                "SELECT id, status FROM enrollments WHERE id = ?1",
                params![enrollment_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(id, enrollment_id);
        assert_eq!(status, "active");
    }

    #[test]
    fn enrollment_duplicate_prevention() {
        let db = test_db();
        let (_, _) = setup_enrollment(&db);

        let already: bool = db
            .conn()
            .query_row(
                "SELECT COUNT(*) > 0 FROM enrollments WHERE course_id = 'c1' AND status = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(already);
    }

    #[test]
    fn enrollment_course_must_exist() {
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1u', 'addr_test1q')",
                [],
            )
            .unwrap();

        let exists: bool = db
            .conn()
            .query_row(
                "SELECT COUNT(*) > 0 FROM courses WHERE id = 'nonexistent'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!exists);
    }

    #[test]
    fn element_progress_upsert() {
        let db = test_db();
        let (enrollment_id, _) = setup_enrollment(&db);

        // Setup chapter + element
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Ch', 0)",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
                 VALUES ('el1', 'ch1', 'Video', 'video', 0)",
                [],
            )
            .unwrap();

        let progress_id = entity_id(&[&enrollment_id, "el1"]);

        // Insert progress
        db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent) \
                 VALUES (?1, ?2, 'el1', 'in_progress', NULL, 60)",
                params![progress_id, enrollment_id],
            )
            .unwrap();

        let (status, score): (String, Option<f64>) = db
            .conn()
            .query_row(
                "SELECT status, score FROM element_progress WHERE id = ?1",
                params![progress_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "in_progress");
        assert!(score.is_none());

        // Update via ON CONFLICT (upsert)
        db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent)
                 VALUES (?1, ?2, 'el1', 'completed', 0.95, 120)
                 ON CONFLICT(enrollment_id, element_id) DO UPDATE SET
                    status = excluded.status,
                    score = excluded.score,
                    time_spent = excluded.time_spent,
                    updated_at = datetime('now')",
                params![progress_id, enrollment_id],
            )
            .unwrap();

        let (status2, score2, time2): (String, Option<f64>, i64) = db
            .conn()
            .query_row(
                "SELECT status, score, time_spent FROM element_progress WHERE id = ?1",
                params![progress_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(status2, "completed");
        assert_eq!(score2, Some(0.95));
        assert_eq!(time2, 120);
    }

    /// Course `c1` with an enrolment and three lessons over two chapters, in
    /// course order: `l1`, `l2` (chapter one), `l3` (chapter two). Chapters
    /// and lessons are inserted out of order so position, not insertion,
    /// decides the order.
    fn course_with_three_lessons(db: &Database) -> String {
        let (enrollment_id, _) = setup_enrollment(db);
        db.conn()
            .execute_batch(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch2', 'c1', 'Two', 1);
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l3', 'ch2', 'Three', 'text', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l2', 'ch1', 'Two', 'text', 1);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l1', 'ch1', 'One', 'text', 0);",
            )
            .unwrap();
        enrollment_id
    }

    fn complete(db: &Database, enrollment_id: &str, element_id: &str) {
        db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status) \
                 VALUES (?1, ?2, ?3, 'completed')",
                params![format!("p-{element_id}"), enrollment_id, element_id],
            )
            .unwrap();
    }

    fn resumed(db: &Database, requested: Option<&str>) -> Option<(String, String)> {
        resume_lesson(db, "c1", requested)
            .unwrap()
            .map(|lesson| (lesson.chapter_id, lesson.element_id))
    }

    fn at(chapter: &str, element: &str) -> Option<(String, String)> {
        Some((chapter.into(), element.into()))
    }

    #[test]
    fn resume_opens_the_lesson_named_in_the_url_first() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        record_last_lesson(&db, &enrollment_id, "l3").unwrap();
        assert_eq!(resumed(&db, Some("l2")), at("ch1", "l2"));
    }

    #[test]
    fn resume_opens_the_last_lesson_opened_when_the_url_names_none() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        complete(&db, &enrollment_id, "l1");
        record_last_lesson(&db, &enrollment_id, "l3").unwrap();
        assert_eq!(resumed(&db, None), at("ch2", "l3"));
        // A URL lesson that is not in the course falls through as well.
        assert_eq!(resumed(&db, Some("elsewhere")), at("ch2", "l3"));
    }

    #[test]
    fn resume_opens_the_first_incomplete_lesson_with_no_last_lesson() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        complete(&db, &enrollment_id, "l1");
        assert_eq!(resumed(&db, None), at("ch1", "l2"));
    }

    #[test]
    fn resume_skips_a_last_lesson_no_longer_in_the_course() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        complete(&db, &enrollment_id, "l1");
        record_last_lesson(&db, &enrollment_id, "l2").unwrap();
        // The author removes that lesson; the first incomplete one is next.
        db.conn()
            .execute("DELETE FROM course_elements WHERE id = 'l2'", [])
            .unwrap();
        assert_eq!(resumed(&db, None), at("ch2", "l3"));
    }

    #[test]
    fn resume_opens_the_first_lesson_once_every_lesson_is_complete() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        for lesson in ["l1", "l2", "l3"] {
            complete(&db, &enrollment_id, lesson);
        }
        assert_eq!(resumed(&db, None), at("ch1", "l1"));
    }

    #[test]
    fn resume_opens_the_first_lesson_without_an_enrolment() {
        let db = test_db();
        course_with_three_lessons(&db);
        db.conn().execute("DELETE FROM enrollments", []).unwrap();
        assert_eq!(resumed(&db, None), at("ch1", "l1"));
        assert_eq!(resume_lesson(&db, "no-such-course", None).unwrap(), None);
    }

    #[test]
    fn recording_the_last_lesson_preserves_the_enrolment_clock() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        db.conn()
            .execute(
                "UPDATE enrollments SET updated_at = '2000-01-01 00:00:00' WHERE id = ?1",
                params![enrollment_id],
            )
            .unwrap();
        record_last_lesson(&db, &enrollment_id, "l2").unwrap();
        let row = list(&db, None).unwrap().remove(0);
        assert_eq!(row.last_element_id.as_deref(), Some("l2"));
        assert_eq!(row.updated_at, "2000-01-01 00:00:00");

        assert!(matches!(
            record_last_lesson(&db, &enrollment_id, "elsewhere"),
            Err(EnrollmentError::NotInCourse)
        ));
        assert!(matches!(
            record_last_lesson(&db, "missing", "l1"),
            Err(EnrollmentError::NotEnrolled)
        ));
    }

    #[test]
    fn restarting_forgets_the_last_lesson() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        record_last_lesson(&db, &enrollment_id, "l3").unwrap();
        save_reading_position(&db, "c1", "l3", 420.5).unwrap();
        leave(&db, &enrollment_id).unwrap();
        let again = restart(&db, &enrollment_id).unwrap();
        assert_eq!(again.last_element_id, None);
        assert_eq!(resumed(&db, None), at("ch1", "l1"));
        assert_eq!(get_reading_position(&db, "c1", "l3").unwrap(), None);
    }

    #[test]
    fn reading_position_saves_updates_and_clears_for_text_lessons_only() {
        let db = test_db();
        let enrollment_id = course_with_three_lessons(&db);
        db.conn()
            .execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
                 VALUES ('q1', 'ch1', 'Quiz', 'quiz', 2)",
                [],
            )
            .unwrap();

        assert_eq!(get_reading_position(&db, "c1", "l1").unwrap(), None);

        save_reading_position(&db, "c1", "l1", 312.5).unwrap();
        assert_eq!(get_reading_position(&db, "c1", "l1").unwrap(), Some(312.5));
        assert_eq!(get_reading_position(&db, "c1", "l2").unwrap(), None);

        // Overwriting replaces the stored offset.
        save_reading_position(&db, "c1", "l1", 640.0).unwrap();
        assert_eq!(get_reading_position(&db, "c1", "l1").unwrap(), Some(640.0));

        // Clearing removes only that lesson's offset and is idempotent.
        save_reading_position(&db, "c1", "l2", 180.0).unwrap();
        clear_reading_position(&db, "c1", "l1").unwrap();
        assert_eq!(get_reading_position(&db, "c1", "l1").unwrap(), None);
        assert_eq!(get_reading_position(&db, "c1", "l2").unwrap(), Some(180.0));
        clear_reading_position(&db, "c1", "l1").unwrap();

        // Completing a text lesson clears its reading position too.
        update_progress(
            &db,
            enrollment_id,
            UpdateProgressRequest {
                element_id: "l2".into(),
                status: "completed".into(),
                score: None,
                time_spent: None,
                integrity_score: None,
                integrity_session_id: None,
            },
        )
        .unwrap();
        assert_eq!(get_reading_position(&db, "c1", "l2").unwrap(), None);

        // A scroll write queued before completion may reach the command afterwards.
        save_reading_position(&db, "c1", "l2", 181.0).unwrap();
        assert_eq!(get_reading_position(&db, "c1", "l2").unwrap(), None);

        // Non-text lessons, lessons outside the course, and invalid offsets are refused.
        assert!(matches!(
            save_reading_position(&db, "c1", "q1", 100.0),
            Err(EnrollmentError::NotTextLesson)
        ));
        assert!(matches!(
            save_reading_position(&db, "c1", "elsewhere", 100.0),
            Err(EnrollmentError::NotInCourse)
        ));
        assert!(matches!(
            save_reading_position(&db, "c1", "l1", -1.0),
            Err(EnrollmentError::InvalidReadingPosition)
        ));
        assert!(matches!(
            save_reading_position(&db, "c1", "l1", f64::NAN),
            Err(EnrollmentError::InvalidReadingPosition)
        ));
    }

    #[test]
    fn enrollment_status_filter() {
        let db = test_db();
        let (_, _) = setup_enrollment(&db);

        // Add a completed enrollment for a second course
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c2', 'Course 2', 'stake_test1u')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status) VALUES ('e2', 'c2', 'completed')",
                [],
            )
            .unwrap();

        let active: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM enrollments WHERE status = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active, 1);

        let completed: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM enrollments WHERE status = 'completed'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(completed, 1);
    }
}
