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

use rusqlite::{params, OptionalExtension};

use crate::crypto::hash::entity_id;
use crate::db::Database;
use crate::domain::irl_review_config::{IrlReviewConfig, PreviewReceipt};
use crate::domain::plugin::IrlSubmission;

/// Insert a new review submission. Returns the row id. `course_id` scopes the
/// row to a course for the instructor inbox; pass `None` when it can't be
/// resolved (the row then stays globally visible, the pre-scope behaviour).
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
    db.conn()
        .execute(
            "INSERT INTO plugin_irl_submissions \
             (id, plugin_id, element_id, enrollment_id, course_id, learner_did, submission_json, \
              skills_json, status, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9)",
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
            ],
        )
        .map_err(|e| format!("failed to insert review submission: {e}"))?;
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

/// List submissions awaiting an instructor review. Optionally filtered to a
/// single plugin, and optionally scoped to a set of course ids (the courses the
/// instructor owns). When `course_ids` is `Some`, rows are limited to those
/// courses plus legacy rows with no `course_id`; `Some(&[])` shows only the
/// legacy unscoped rows; `None` disables course scoping entirely.
pub fn list_pending(
    db: &Database,
    plugin_id: Option<&str>,
    course_ids: Option<&[String]>,
) -> Result<Vec<IrlSubmission>, String> {
    let mut sql = String::from(
        "SELECT id, plugin_id, element_id, enrollment_id, learner_did, submission_json, \
         skills_json, status, reviewer_did, score, feedback, skill_ratings_json, \
         created_at, reviewed_at, course_id \
         FROM plugin_irl_submissions WHERE status = 'pending'",
    );
    let mut binds: Vec<&dyn rusqlite::ToSql> = Vec::new();
    if let Some(id) = plugin_id.as_ref() {
        sql.push_str(" AND plugin_id = ?");
        binds.push(id);
    }
    if let Some(courses) = course_ids {
        if courses.is_empty() {
            sql.push_str(" AND course_id IS NULL");
        } else {
            sql.push_str(" AND (course_id IS NULL OR course_id IN (");
            for (i, _) in courses.iter().enumerate() {
                if i > 0 {
                    sql.push(',');
                }
                sql.push('?');
            }
            sql.push_str("))");
            for c in courses {
                binds.push(c);
            }
        }
    }
    sql.push_str(" ORDER BY created_at ASC");

    let conn = db.conn();
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds), row_to_submission)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Fetch one submission by id. Returns `None` if no row matches.
pub fn get(db: &Database, submission_id: &str) -> Result<Option<IrlSubmission>, String> {
    db.conn()
        .query_row(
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
pub fn post_review(
    db: &Database,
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
    let rows = db
        .conn()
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
