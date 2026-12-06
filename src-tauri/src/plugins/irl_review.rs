//! Plugin review submission inbox.
//!
//! Local-only instructor-review flow. Originally backed only the `irl-review`
//! builtin, but it is now the shared store for any plugin holding the
//! `instructor_review` capability: a learner submits work through the plugin
//! protocol, the host queues a `plugin_irl_submissions` row, and instructor
//! mode lists pending rows and posts a review back — optionally rendered by the
//! submitting plugin's own review UI (`mode: "review"`).
//!
//! Rows carry a `course_id` (when resolvable) so the inbox can be scoped to the
//! courses an instructor owns. No network — everything stays in this node's
//! SQLite. Federation / cross-device review routing is a later phase.

use rusqlite::{params, Connection, OptionalExtension};

use crate::course_staff::{resolve_unclaimed_owner, StaffAuthError};
use crate::crypto::hash::entity_id;
use crate::db::Database;
use crate::domain::course_staff::{CourseStaffRole, StaffAction, UnclaimedRouting};
use crate::domain::plugin::{IrlSubmission, ReviewQueueItem};

/// Insert a new review submission. Returns the row id. `course_id` scopes the
/// row to a course for the instructor inbox; pass `None` when it can't be
/// resolved (only the learner may read an unscoped submission).
#[allow(clippy::too_many_arguments)]
pub fn submit(
    db: &Database,
    plugin_id: &str,
    element_id: Option<&str>,
    enrollment_id: Option<&str>,
    course_id: Option<&str>,
    learner_did: &str,
    submission_json: &str,
    skills_json: &str,
) -> Result<String, String> {
    let created_at = chrono::Utc::now().to_rfc3339();
    let id = entity_id(&[plugin_id, learner_did, submission_json, &created_at]);

    let tx = db
        .conn()
        .unchecked_transaction()
        .map_err(|e| e.to_string())?;
    let reviewer = match course_id
        .map(|id| resolve_unclaimed_owner(&tx, id))
        .transpose()
    {
        Ok(Some(UnclaimedRouting::CourseOwner { owner_did })) => Some(owner_did),
        Ok(_) | Err(StaffAuthError::CourseOwnerUnknown(_)) => None,
        Err(err) => return Err(err.to_string()),
    };
    tx.execute(
        "INSERT INTO plugin_irl_submissions \
             (id, plugin_id, element_id, enrollment_id, course_id, learner_did, submission_json, \
              skills_json, status, created_at, reviewer_did) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9, ?10)",
        params![
            id,
            plugin_id,
            element_id,
            enrollment_id,
            course_id,
            learner_did,
            submission_json,
            skills_json,
            created_at,
            reviewer,
        ],
    )
    .map_err(|e| format!("failed to insert review submission: {e}"))?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}

/// List the caller's own submissions (any status). Optionally filtered to
/// a single plugin.
pub fn list_for_learner(
    db: &Database,
    learner_did: &str,
    plugin_id: Option<&str>,
) -> Result<Vec<IrlSubmission>, String> {
    let mut sql = String::from(
        "SELECT id, plugin_id, element_id, enrollment_id, learner_did, submission_json, \
         skills_json, status, reviewer_did, score, feedback, skill_ratings_json, \
         created_at, reviewed_at, course_id \
         FROM plugin_irl_submissions WHERE learner_did = ?1",
    );
    if plugin_id.is_some() {
        sql.push_str(" AND plugin_id = ?2");
    }
    sql.push_str(" ORDER BY created_at DESC");

    let conn = db.conn();
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = if let Some(id) = plugin_id {
        stmt.query_map(params![learner_did, id], row_to_submission)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
    } else {
        stmt.query_map(params![learner_did], row_to_submission)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
    }
    .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn pending_queue(
    conn: &Connection,
    actor_did: &str,
    plugin_id: Option<&str>,
) -> Result<Vec<ReviewQueueItem>, String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let courses = crate::course_staff::authorized_review_course_ids(&tx, actor_did)
        .map_err(|e| e.to_string())?;
    let courses = serde_json::to_string(&courses).map_err(|e| e.to_string())?;
    let mut stmt = tx
        .prepare(
            "SELECT s.id, COALESCE(el.title, s.plugin_id), s.created_at
         FROM plugin_irl_submissions s
         LEFT JOIN (course_elements el JOIN course_chapters ch ON ch.id = el.chapter_id)
           ON el.id = s.element_id AND ch.course_id = s.course_id
         WHERE s.status = 'pending' AND s.course_id IN (SELECT value FROM json_each(?1))
           AND (?2 IS NULL OR s.plugin_id = ?2)
         ORDER BY s.created_at, s.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![courses, plugin_id], |row| {
            Ok(ReviewQueueItem {
                id: row.get(0)?,
                activity_title: row.get(1)?,
                created_at: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

struct SubmissionAccess {
    learner: String,
    course: Option<String>,
    reviewer: Option<String>,
    pending: bool,
}

fn submission_access(conn: &Connection, id: &str) -> Result<Option<SubmissionAccess>, String> {
    conn.query_row(
        "SELECT learner_did, course_id, reviewer_did, status = 'pending'
         FROM plugin_irl_submissions WHERE id = ?1",
        [id],
        |row| {
            Ok(SubmissionAccess {
                learner: row.get(0)?,
                course: row.get(1)?,
                reviewer: row.get(2)?,
                pending: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn read_submission(
    db: &Database,
    actor: &str,
    submission_id: &str,
    claim_if_unassigned: bool,
) -> Result<Option<IrlSubmission>, String> {
    let tx = db
        .conn()
        .unchecked_transaction()
        .map_err(|e| e.to_string())?;
    let Some(mut access) = submission_access(&tx, submission_id)? else {
        return Ok(None);
    };
    if !claim_if_unassigned && access.learner == actor {
        return get(&tx, submission_id);
    }
    let course = access.course.as_deref().ok_or("submission has no course")?;
    let action = if claim_if_unassigned {
        StaffAction::ClaimAttempt
    } else {
        StaffAction::ReadEvidence
    };
    let caps = crate::course_staff::verify_staff_action(&tx, course, actor, action)
        .map_err(|_| "submission unavailable".to_string())?;
    if claim_if_unassigned && access.pending && access.reviewer.is_none() {
        let changed = tx
            .execute(
                "UPDATE plugin_irl_submissions SET reviewer_did = ?1
             WHERE id = ?2 AND reviewer_did IS NULL AND status = 'pending'",
                params![actor, submission_id],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("review claim changed".into());
        }
        access.reviewer = Some(actor.to_owned());
    }
    if caps.role == Some(CourseStaffRole::TeachingAssistant)
        && access.reviewer.as_deref() != Some(actor)
    {
        return Err("only the assigned TA may open this evidence".into());
    }
    let submission = get(&tx, submission_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(submission)
}

pub fn release_grade(
    db: &Database,
    actor_did: &str,
    submission_id: &str,
    score: f64,
    feedback: &str,
    skill_ratings_json: &str,
) -> Result<(), String> {
    let tx = db
        .conn()
        .unchecked_transaction()
        .map_err(|e| e.to_string())?;
    let access = submission_access(&tx, submission_id)?.ok_or("submission not found")?;
    let course_id = access
        .course
        .as_deref()
        .ok_or_else(|| "unauthorized: submission is not scoped to a course".to_string())?;
    let caps = crate::course_staff::recheck_queued_staff_decision(&tx, course_id, actor_did, true)
        .map_err(|_| "not authorized to release this grade".to_string())?;
    if caps.role == Some(CourseStaffRole::TeachingAssistant)
        && access.reviewer.as_deref() != Some(actor_did)
    {
        return Err("only the assigned TA may release this grade".into());
    }
    post_review(
        &tx,
        submission_id,
        actor_did,
        score,
        feedback,
        skill_ratings_json,
    )?;
    tx.commit().map_err(|e| e.to_string())
}

/// Fetch one submission by id. Returns `None` if no row matches.
fn get(conn: &Connection, submission_id: &str) -> Result<Option<IrlSubmission>, String> {
    conn.query_row(
        "SELECT id, plugin_id, element_id, enrollment_id, learner_did, submission_json, \
             skills_json, status, reviewer_did, score, feedback, skill_ratings_json, \
             created_at, reviewed_at, course_id \
             FROM plugin_irl_submissions WHERE id = ?1",
        params![submission_id],
        row_to_submission,
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Post a review for a pending submission. `score` must be in 0..=1.
fn post_review(
    conn: &Connection,
    submission_id: &str,
    reviewer_did: &str,
    score: f64,
    feedback: &str,
    skill_ratings_json: &str,
) -> Result<(), String> {
    if !(0.0..=1.0).contains(&score) {
        return Err(format!("score {score} out of range [0,1]"));
    }
    let reviewed_at = chrono::Utc::now().to_rfc3339();
    let rows = conn
        .execute(
            "UPDATE plugin_irl_submissions \
             SET status = 'reviewed', reviewer_did = ?1, score = ?2, feedback = ?3, \
                 skill_ratings_json = ?4, reviewed_at = ?5 \
             WHERE id = ?6 AND status = 'pending'",
            params![
                reviewer_did,
                score,
                feedback,
                skill_ratings_json,
                reviewed_at,
                submission_id,
            ],
        )
        .map_err(|e| e.to_string())?;
    if rows == 0 {
        return Err("submission not pending or not found".into());
    }
    Ok(())
}

fn row_to_submission(row: &rusqlite::Row<'_>) -> rusqlite::Result<IrlSubmission> {
    Ok(IrlSubmission {
        id: row.get(0)?,
        plugin_id: row.get(1)?,
        element_id: row.get(2)?,
        enrollment_id: row.get(3)?,
        learner_did: row.get(4)?,
        submission_json: row.get(5)?,
        skills_json: row.get(6)?,
        status: row.get(7)?,
        reviewer_did: row.get(8)?,
        score: row.get(9)?,
        feedback: row.get(10)?,
        skill_ratings_json: row.get(11)?,
        created_at: row.get(12)?,
        reviewed_at: row.get(13)?,
        course_id: row.get(14)?,
    })
}
