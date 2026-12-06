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
use crate::domain::irl_review_config::{IrlReviewConfig, PreviewReceipt};
use crate::domain::plugin::{IrlSubmission, ReviewQueueItem, ReviewReason};

#[derive(serde::Deserialize)]
pub struct SubmissionContext {
    pub prompt: Option<String>,
    pub plugin_version: String,
}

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
    context: Option<&SubmissionContext>,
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
              skills_json, status, created_at, reviewer_did, frozen_prompt, plugin_version) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9, ?10, ?11, ?12)",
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
            context.and_then(|c| c.prompt.as_deref()),
            context.map(|c| &c.plugin_version),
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
         created_at, reviewed_at, course_id, frozen_prompt, plugin_version \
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
    course_queue(conn, actor_did, None, plugin_id).map_err(|e| e.to_string())
}

pub fn course_queue(
    conn: &Connection,
    actor_did: &str,
    course: Option<&str>,
    plugin_id: Option<&str>,
) -> anyhow::Result<Vec<ReviewQueueItem>> {
    let tx = conn.unchecked_transaction()?;
    if let Some(course) = course {
        crate::course_staff::verify_staff_action(&tx, course, actor_did, StaffAction::ListQueue)?;
    }
    let memberships = crate::course_staff::list_courses_for_staff(&tx, actor_did)?;
    let scoped: Vec<_> = memberships
        .iter()
        .filter(|m| m.capabilities.can_review && course.is_none_or(|id| m.course_id == id))
        .collect();
    let courses: Vec<_> = scoped.iter().map(|m| &m.course_id).collect();
    let supervised: Vec<_> = scoped
        .iter()
        .filter(|m| m.capabilities.can_manage_staff)
        .map(|m| &m.course_id)
        .collect();
    let supervised = serde_json::to_string(&supervised)?;
    let courses = serde_json::to_string(&courses)?;
    let mut stmt = tx
        .prepare(
            "SELECT s.id, COALESCE(el.title, s.plugin_id), s.created_at, NULL AS review_course_id, s.plugin_id, s.reviewer_did, s.course_id, NULL
         FROM plugin_irl_submissions s
         LEFT JOIN (course_elements el JOIN course_chapters ch ON ch.id = el.chapter_id)
           ON el.id = s.element_id AND ch.course_id = s.course_id
         WHERE s.status = 'pending' AND s.course_id IN (SELECT value FROM json_each(?1))
           AND (?2 IS NULL OR s.plugin_id = ?2)
           AND (s.reviewer_did IS NULL OR s.reviewer_did=?4 OR s.course_id IN (SELECT value FROM json_each(?5)))
         UNION ALL
         SELECT a.id, el.title, MIN(r.received_at), a.course_id,
              'IRL Review', a.reviewer_did, a.course_id, CASE WHEN a.conflicted THEN 'conflict'
                   WHEN a.review_state='recommended' THEN 'recommended'
                   WHEN (SELECT json_extract(d.request_json,'$.decision.kind')
                         FROM irl_staff_decisions d WHERE d.attempt_id=a.id AND d.applied_version IS NOT NULL
                         ORDER BY d.applied_version DESC LIMIT 1)='escalate' THEN 'escalated'
                   END
           FROM irl_attempts a JOIN irl_evidence_revisions r ON r.attempt_id=a.id
           LEFT JOIN enrollments en ON en.id=a.enrollment_id AND en.course_id=a.course_id
           JOIN course_elements el ON el.id=a.element_id
           JOIN course_chapters ch ON ch.id=el.chapter_id AND ch.course_id=a.course_id
           WHERE (a.remote OR en.id IS NOT NULL) AND a.course_id IN (SELECT value FROM json_each(?1))
             AND (?2 IS NULL OR ?2=?3) AND r.receipt='received_by_staff'
             AND (a.reviewer_did IS NULL OR a.reviewer_did=?4 OR a.course_id IN (SELECT value FROM json_each(?5)))
             AND (a.conflicted OR COALESCE(a.review_state,'') NOT IN ('released','revision_requested'))
           GROUP BY a.id
         ORDER BY 3, 1",
        )?;
    let rows = stmt.query_map(
        params![
            courses,
            plugin_id,
            crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID,
            actor_did,
            supervised
        ],
        |row| {
            Ok(ReviewQueueItem {
                review_course_id: row.get(3)?,
                review_type: row.get(4)?,
                review_reason: match row.get::<_, Option<String>>(7)?.as_deref() {
                    Some("conflict") => Some(ReviewReason::Conflict),
                    Some("recommended") => Some(ReviewReason::Recommended),
                    Some("escalated") => Some(ReviewReason::Escalated),
                    _ => None,
                },
                reviewer_did: row.get(5)?,
                course_id: row.get(6)?,
                id: row.get(0)?,
                activity_title: row.get(1)?,
                created_at: row.get(2)?,
            })
        },
    )?;
    let mut items = rows.collect::<Result<Vec<_>, _>>()?;
    if plugin_id.is_none_or(|p| p == crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID) {
        for entry in scoped {
            if entry.owner_did == actor_did {
                continue;
            }
            if let Some(raw) = tx
                .query_row(
                    "SELECT rows_json FROM irl_remote_queue WHERE course=?1",
                    [&entry.course_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                let remote: Vec<ReviewQueueItem> = serde_json::from_str(&raw)?;
                for mut item in remote {
                    // Older profile caches stored the queue reason in the subtitle.
                    if item.review_reason.is_none() && item.review_course_id.is_some() {
                        item.review_reason = match item.review_type.as_str() {
                            "Decision conflict" => Some(ReviewReason::Conflict),
                            "Grade recommendation" => Some(ReviewReason::Recommended),
                            "Escalated review" => Some(ReviewReason::Escalated),
                            _ => None,
                        };
                    }
                    items.push(item);
                }
            }
        }
        items.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    }
    Ok(items)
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

pub fn reassign_submission(
    db: &Database,
    actor: &str,
    id: &str,
    reviewer: &str,
) -> Result<(), String> {
    let tx = db
        .conn()
        .unchecked_transaction()
        .map_err(|e| e.to_string())?;
    let access = submission_access(&tx, id)?.ok_or("submission unavailable")?;
    let course = access.course.as_deref().ok_or("submission unavailable")?;
    let caps =
        crate::course_staff::verify_staff_action(&tx, course, actor, StaffAction::ReadEvidence)
            .map_err(|e| e.to_string())?;
    if !access.pending {
        return Err("review already closed".into());
    }
    if !caps.can_manage_staff {
        let owner = crate::course_staff::resolve_course_owner_did(&tx, course)
            .map_err(|e| e.to_string())?;
        if access.reviewer.as_deref() != Some(actor) || owner.as_str() != reviewer {
            return Err(
                "only the assigned reviewer may hand the review back to the course author".into(),
            );
        }
    }
    crate::course_staff::verify_staff_action(&tx, course, reviewer, StaffAction::ClaimAttempt)
        .map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE plugin_irl_submissions SET reviewer_did=?2 WHERE id=?1",
        params![id, reviewer],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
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
             created_at, reviewed_at, course_id, frozen_prompt, plugin_version \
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
        frozen_prompt: row.get(15)?,
        plugin_version: row.get(16)?,
    })
}

pub fn get_preview_receipt(
    db: &Database,
    element_id: &str,
    config_json: &str,
) -> Result<PreviewReceipt, String> {
    let element_id = element_id.trim();
    if element_id.is_empty() {
        return Err("element_id cannot be empty".into());
    }
    if config_json.trim().is_empty() {
        return Ok(PreviewReceipt {
            element_id: element_id.to_string(),
            config_hash: String::new(),
            learner_previewed_at: None,
            reviewer_previewed_at: None,
            verified: false,
        });
    }
    let config = IrlReviewConfig::parse_json(config_json)?;
    let config_hash = config.config_hash()?;
    query_preview_receipt(db.conn(), element_id, &config_hash)
}

pub fn record_preview_step(
    db: &Database,
    element_id: &str,
    config_json: &str,
    role: &str,
) -> Result<PreviewReceipt, String> {
    let element_id = element_id.trim();
    if element_id.is_empty() {
        return Err("element_id cannot be empty".into());
    }
    let config = IrlReviewConfig::parse_json(config_json)?;
    config.validate()?;
    let config_hash = config.config_hash()?;
    let now = chrono::Utc::now().to_rfc3339();

    match role {
        "learner" => {
            db.conn()
                .execute(
                    "INSERT INTO plugin_irl_preview_receipts \
                     (element_id, config_hash, learner_previewed_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?3) \
                     ON CONFLICT(element_id, config_hash) DO UPDATE SET \
                       learner_previewed_at = excluded.learner_previewed_at, \
                       updated_at = excluded.updated_at",
                    params![element_id, config_hash, now],
                )
                .map_err(|e| format!("failed to record learner preview: {e}"))?;
        }
        "reviewer" => {
            let existing = query_preview_receipt(db.conn(), element_id, &config_hash)?;
            if existing.learner_previewed_at.is_none() {
                return Err("complete learner preview before reviewer preview".into());
            }
            db.conn()
                .execute(
                    "UPDATE plugin_irl_preview_receipts \
                     SET reviewer_previewed_at = ?3, updated_at = ?3 \
                     WHERE element_id = ?1 AND config_hash = ?2",
                    params![element_id, config_hash, now],
                )
                .map_err(|e| format!("failed to record reviewer preview: {e}"))?;
        }
        other => {
            return Err(format!(
                "invalid preview role '{other}'; expected 'learner' or 'reviewer'"
            ));
        }
    }

    query_preview_receipt(db.conn(), element_id, &config_hash)
}

pub fn is_preview_verified(
    conn: &rusqlite::Connection,
    element_id: &str,
    config_hash: &str,
) -> Result<bool, String> {
    Ok(query_preview_receipt(conn, element_id, config_hash)?.verified)
}

fn query_preview_receipt(
    conn: &rusqlite::Connection,
    element_id: &str,
    config_hash: &str,
) -> Result<PreviewReceipt, String> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT learner_previewed_at, reviewer_previewed_at \
             FROM plugin_irl_preview_receipts \
             WHERE element_id = ?1 AND config_hash = ?2",
            params![element_id, config_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let (learner_previewed_at, reviewer_previewed_at) = row.unwrap_or((None, None));
    let verified = learner_previewed_at.is_some() && reviewer_previewed_at.is_some();
    Ok(PreviewReceipt {
        element_id: element_id.to_string(),
        config_hash: config_hash.to_string(),
        learner_previewed_at,
        reviewer_previewed_at,
        verified,
    })
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use crate::domain::irl_review_config::{IrlCompletionRule, IrlRubricCriterion, IrlRubricLevel};

    fn fresh_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn sample_config() -> IrlReviewConfig {
        IrlReviewConfig {
            format_version: 1,
            prompt: "Submit a clear photo of your handmade bread loaf crumb.".into(),
            accept: "image/*".into(),
            max_file_bytes: 5 * 1024 * 1024,
            max_files: 2,
            rubric: vec![IrlRubricCriterion {
                id: "crumb".into(),
                title: "Crumb structure".into(),
                description: "Even fermentation without gummy streaks.".into(),
                weight: 1.0,
                levels: vec![
                    IrlRubricLevel {
                        id: "excellent".into(),
                        label: "Excellent".into(),
                        description: "Open, even crumb.".into(),
                        score: 1.0,
                    },
                    IrlRubricLevel {
                        id: "developing".into(),
                        label: "Developing".into(),
                        description: "Dense pockets remain.".into(),
                        score: 0.5,
                    },
                ],
            }],
            completion_rule: IrlCompletionRule::ReleasedPassing,
            pass_score: 0.6,
            due_at: Some("2026-12-20T17:00:00Z".into()),
            cutoff_at: None,
            max_attempts: Some(3),
            default_skills: vec!["baking".into()],
        }
    }

    fn count_rows(db: &Database, table: &str) -> i64 {
        db.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn dual_preview_verifies_current_config_without_production_side_effects_and_invalidates_on_edit(
    ) {
        let db = fresh_db();
        let cfg = sample_config();
        let cfg_json = serde_json::to_string(&cfg).unwrap();

        let initial = get_preview_receipt(&db, "el-bread", &cfg_json).unwrap();
        assert!(!initial.verified);
        assert!(initial.learner_previewed_at.is_none());
        assert!(initial.reviewer_previewed_at.is_none());

        // Reviewer preview cannot precede learner preview.
        assert!(record_preview_step(&db, "el-bread", &cfg_json, "reviewer").is_err());

        // Step 1: learner preview.
        let after_learner = record_preview_step(&db, "el-bread", &cfg_json, "learner").unwrap();
        assert!(after_learner.learner_previewed_at.is_some());
        assert!(after_learner.reviewer_previewed_at.is_none());
        assert!(!after_learner.verified);

        // Step 2: reviewer preview completes verification.
        let after_reviewer = record_preview_step(&db, "el-bread", &cfg_json, "reviewer").unwrap();
        assert!(after_reviewer.learner_previewed_at.is_some());
        assert!(after_reviewer.reviewer_previewed_at.is_some());
        assert!(after_reviewer.verified);
        assert!(is_preview_verified(db.conn(), "el-bread", &after_reviewer.config_hash).unwrap());

        // Zero production side effects across enrollments, submissions, progress, and credentials.
        assert_eq!(count_rows(&db, "enrollments"), 0);
        assert_eq!(count_rows(&db, "plugin_irl_submissions"), 0);
        assert_eq!(count_rows(&db, "element_progress"), 0);
        assert_eq!(count_rows(&db, "credentials"), 0);

        // Changing prompt, accepted formats, rubric, or completion rule invalidates verification.
        let mut edited_prompt = cfg.clone();
        edited_prompt.prompt.push_str(" Include crust photo.");
        assert!(
            !get_preview_receipt(
                &db,
                "el-bread",
                &serde_json::to_string(&edited_prompt).unwrap()
            )
            .unwrap()
            .verified
        );

        let mut edited_accept = cfg.clone();
        edited_accept.accept = "image/jpeg".into();
        assert!(
            !get_preview_receipt(
                &db,
                "el-bread",
                &serde_json::to_string(&edited_accept).unwrap()
            )
            .unwrap()
            .verified
        );

        let mut edited_rubric = cfg.clone();
        edited_rubric.rubric[0].title = "Crumb & crust".into();
        assert!(
            !get_preview_receipt(
                &db,
                "el-bread",
                &serde_json::to_string(&edited_rubric).unwrap()
            )
            .unwrap()
            .verified
        );

        let mut edited_rule = cfg.clone();
        edited_rule.completion_rule = IrlCompletionRule::Submission;
        assert!(
            !get_preview_receipt(
                &db,
                "el-bread",
                &serde_json::to_string(&edited_rule).unwrap()
            )
            .unwrap()
            .verified
        );
    }
}
