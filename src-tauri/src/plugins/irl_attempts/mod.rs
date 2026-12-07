use anyhow::{anyhow, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::crypto::hash::entity_id;
use crate::db::Database;
use crate::domain::enrollment::{ElementProgress, UpdateProgressRequest};
use crate::domain::irl_review_config::{IrlCompletionRule, IrlReviewConfig, IRL_REVIEW_PLUGIN_ID};
use crate::plugins::{identity::PluginRef, registry};

#[derive(Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub revision_of_attempt_id: Option<String>,
    pub id: String,
    pub number: u32,
    pub enrollment_id: String,
    pub element_id: String,
    pub revisions: Vec<Revision>,
    pub outcomes: Vec<review::LearnerOutcome>,
    pub course_id: String,
    pub course_document_cid: Option<String>,
    pub course_version: Option<i64>,
    pub course_document_version: Option<i64>,
    pub activity_version: String,
    pub plugin_cid: String,
    pub plugin_version: String,
    pub config: IrlReviewConfig,
    pub started_at: String,
    pub submitted_at: Option<String>,
    pub review_state: Option<String>,
    pub replacement_requested_at: Option<String>,
}

pub fn read_attempt(conn: &Connection, learner: &str, id: &str) -> Result<Attempt> {
    let mut attempt = conn
        .query_row(
            "SELECT number, course_id, course_document_cid, course_version, activity_version,
                plugin_cid, plugin_version, config_json, started_at, submitted_at, review_state,
                replacement_requested_at, enrollment_id, element_id, course_document_version, revision_of_attempt_id
           FROM irl_attempts WHERE id = ?1 AND learner_did = ?2",
            params![id, learner],
            |row| {
                let json: String = row.get(7)?;
                let config = serde_json::from_str(&json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        7,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?;
                Ok(Attempt {
                    id: id.into(),
                    number: row.get(0)?,
                    course_id: row.get(1)?,
                    course_document_cid: row.get(2)?,
                    course_version: row.get(3)?,
                    activity_version: row.get(4)?,
                    plugin_cid: row.get(5)?,
                    plugin_version: row.get(6)?,
                    config,
                    started_at: row.get(8)?,
                    submitted_at: row.get(9)?,
                    review_state: row.get(10)?,
                    replacement_requested_at: row.get(11)?,
                    enrollment_id: row.get(12)?,
                    element_id: row.get(13)?,
                    course_document_version: row.get(14)?,
                    revision_of_attempt_id: row.get(15)?,
                    revisions: Vec::new(),
                    outcomes: Vec::new(),
                })
            },
        )
        .context("attempt unavailable")?;
    attempt.revisions = revisions(conn, id)?;
    attempt.outcomes = review::outcomes(conn, id)?;
    if attempt.review_state.as_deref() == Some("recommended") {
        attempt.review_state = Some("claimed".into());
    }
    Ok(attempt)
}

fn past(deadline: Option<&str>, now: DateTime<Utc>) -> Result<bool> {
    Ok(deadline
        .filter(|s| !s.trim().is_empty())
        .map(DateTime::parse_from_rfc3339)
        .transpose()?
        .is_some_and(|limit| now > limit))
}

fn extend_revision_deadline(config: &mut IrlReviewConfig, due: String) -> Result<()> {
    if past(
        config.cutoff_at.as_deref(),
        DateTime::parse_from_rfc3339(&due)?.into(),
    )? {
        config.cutoff_at = Some(due.clone());
    }
    config.due_at = Some(due);
    Ok(())
}

pub struct Activity {
    verified_document: Option<String>,
    pub course_id: String,
    pub release: Option<String>,
    pub document_version: Option<i64>,
    pub course_version: Option<i64>,
    pub config_cid: Option<String>,
    pub inline: Option<String>,
    pub min_version: String,
}

pub fn activity(db: &Database, enrollment: &str, element: &str) -> Result<Activity> {
    db.conn().query_row(
        "SELECT c.id, en.course_document_cid, en.course_document_version,
                CASE WHEN en.course_document_cid IS NULL OR en.course_document_cid=c.content_cid THEN c.version END,
                el.plugin_config_cid, el.content_inline, el.plugin_min_version
         FROM enrollments en JOIN courses c ON c.id=en.course_id JOIN course_chapters ch ON ch.course_id=c.id
         JOIN course_elements el ON el.chapter_id=ch.id
         WHERE en.id=?1 AND el.id=?2 AND el.element_type='plugin' AND el.plugin_id=?3",
        params![enrollment,element,IRL_REVIEW_PLUGIN_ID], |row| Ok(Activity {
            verified_document: None,
            course_id: row.get(0)?,
            release: row.get(1)?,
            document_version: row.get(2)?,
            course_version: row.get(3)?,
            config_cid: row.get(4)?,
            inline: row.get(5)?,
            min_version: row.get(6)?,
        }),
    ).context("activity unavailable for this enrollment")
}

impl Activity {
    pub fn bind_document(
        &mut self,
        doc: &crate::domain::course_document::SignedCourseDocument,
        element: &str,
    ) -> Result<()> {
        ensure!(
            doc.course_id == self.course_id
                && Some(i64::from(doc.version)) == self.document_version,
            "course document does not match enrollment"
        );
        let item = doc
            .chapters
            .iter()
            .flat_map(|ch| &ch.elements)
            .find(|item| item.id == element && item.element_type == "plugin")
            .context("activity not in enrolled release")?;
        let plugin = item
            .plugin
            .as_ref()
            .filter(|plugin| plugin.plugin_id == IRL_REVIEW_PLUGIN_ID)
            .context("enrolled activity does not use IRL Review")?;
        self.verified_document = Some(serde_json::to_string(doc)?);
        self.config_cid.clone_from(&item.plugin_config_cid);
        self.min_version.clone_from(&plugin.min_version);
        if self.config_cid.is_some() || self.course_version.is_none() {
            self.inline = None;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn start(
    db: &Database,
    learner: &str,
    enrollment: &str,
    element: &str,
    number: u32,
    source: &Activity,
    published: Option<&str>,
    mounted_cid: &str,
    now: DateTime<Utc>,
) -> Result<Attempt> {
    let tx = db.conn().unchecked_transaction()?;
    if let Some(document) = &source.verified_document {
        tx.execute(
            "INSERT OR IGNORE INTO irl_release_proofs VALUES(?1,?2)",
            params![source.release, document],
        )?;
    }
    let id = entity_id(&[
        "irl-attempt",
        learner,
        enrollment,
        element,
        &number.to_string(),
    ]);
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_attempts WHERE id=?1)",
        [&id],
        |r| r.get::<_, bool>(0),
    )? {
        let attempt = read_attempt(&tx, learner, &id)?;
        tx.commit()?;
        return Ok(attempt);
    }
    let active: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM enrollments WHERE id=?1 AND course_id=?2
         AND course_document_cid IS ?3 AND status='active')",
        params![enrollment, source.course_id, source.release],
        |row| row.get(0),
    )?;
    ensure!(active, "enrollment is no longer active for this release");
    let raw = if let Some(expected) = &source.config_cid {
        let raw = published.context("published assessment terms unavailable")?;
        ensure!(
            blake3::hash(raw.as_bytes()).to_hex().as_str() == expected.as_str(),
            "assessment configuration changed; reload the activity"
        );
        raw
    } else {
        source.inline.as_deref().unwrap_or("{}")
    };
    let mut config = IrlReviewConfig::parse_json(raw).map_err(|e| anyhow!(e))?;
    // Early bundled lessons omitted a prompt and completed on submission.
    if source.config_cid.is_none() {
        let legacy: serde_json::Value = serde_json::from_str(raw)?;
        if config.prompt.trim().is_empty() {
            config.prompt = "Submit your work for review.".into();
        }
        if legacy.get("completion_rule").is_none() {
            config.completion_rule =
                crate::domain::irl_review_config::IrlCompletionRule::Submission;
        }
    }
    let published_config_hash = config.config_hash().map_err(|e| anyhow!(e))?;
    let (grants, revision_of, new_due): (u32, Option<String>, Option<String>) = tx.query_row(
        "WITH grants AS (
            SELECT a.id, o.created_at, o.due_at, o.version
            FROM irl_attempts a JOIN (
                SELECT attempt_id, version, json_extract(outcome_json,'$.created_at') created_at,
                       json_extract(outcome_json,'$.new_due_at') due_at
                FROM irl_learner_outcomes WHERE json_extract(outcome_json,'$.kind')='revision_requested'
            ) o ON o.attempt_id=a.id
            WHERE a.learner_did=?1 AND a.enrollment_id=?2 AND a.element_id=?3
         ), available AS (
            SELECT id,due_at FROM grants g WHERE NOT EXISTS (
                SELECT 1 FROM irl_attempts used WHERE used.revision_of_attempt_id=g.id
            ) AND version=(SELECT MAX(version) FROM grants newer WHERE newer.id=g.id)
            ORDER BY julianday(created_at) DESC, id LIMIT 1
         )
         SELECT COUNT(DISTINCT id),(SELECT id FROM available),(SELECT due_at FROM available) FROM grants",
        params![learner,enrollment,element],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    config.max_attempts = config
        .max_attempts
        .map(|limit| limit.saturating_add(grants));
    if let Some(due) = new_due {
        extend_revision_deadline(&mut config, due)?;
    }
    config.validate().map_err(|e| anyhow!(e))?;
    ensure!(
        !past(config.cutoff_at.as_deref(), now)?,
        "submission cut-off has passed"
    );
    let submitted: u32 = tx.query_row(
        "SELECT COUNT(*) FROM irl_attempts WHERE learner_did=?1 AND enrollment_id=?2
         AND element_id=?3 AND submitted_at IS NOT NULL",
        params![learner, enrollment, element],
        |row| row.get(0),
    )?;
    ensure!(
        number == submitted + 1 && config.max_attempts.is_none_or(|max| number <= max),
        "attempt allowance unavailable"
    );
    let plugin = registry::resolve(
        db,
        &PluginRef::new(IRL_REVIEW_PLUGIN_ID, &source.min_version),
    )
    .map_err(|e| anyhow!(e))?
    .context("install IRL Review first")?;
    ensure!(
        plugin.enabled && plugin.plugin_cid == mounted_cid,
        "plugin version changed; reload the activity"
    );
    let activity_version = entity_id(&[element, &published_config_hash, mounted_cid]);
    tx.execute(
        "INSERT INTO irl_attempts(id, learner_did, enrollment_id, element_id, number, course_id,
            course_document_cid, course_document_version, course_version, activity_version, plugin_cid, plugin_version,
            config_json, started_at, revision_of_attempt_id,published_config) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![id,learner,enrollment,element,number,source.course_id,source.release,source.document_version,
            source.course_version,activity_version,mounted_cid,plugin.version,serde_json::to_string(&config)?,now.to_rfc3339(),revision_of,raw],
    )?;
    let attempt = read_attempt(&tx, learner, &id)?;
    tx.commit()?;
    Ok(attempt)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Revision {
    pub evidence_hash: String,
    pub number: u32,
    pub submitted_at: String,
    pub late: bool,
    pub receipt: String,
    pub received_at: Option<String>,
    pub comment: String,
    pub skills: Vec<String>,
    pub files: Vec<FileInfo>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FileInfo {
    pub name: String,
    pub mime: String,
    pub size: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Evidence {
    pub files: Vec<InputFile>,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub skills: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct InputFile {
    pub name: String,
    pub mime: String,
    pub data_b64: String,
}

fn revisions(conn: &Connection, id: &str) -> Result<Vec<Revision>> {
    let mut revisions = conn.prepare(
        "SELECT number, submitted_at, late,
            CASE WHEN replacement_blocked THEN 'replacement_needs_reopen' ELSE receipt END,
            received_at, comment, skills_json, evidence_hash
         FROM irl_evidence_revisions WHERE attempt_id=?1 ORDER BY number",
    )?;
    let mut files = conn.prepare(
        "SELECT name, mime, length(bytes) FROM irl_private_files
         WHERE attempt_id=?1 AND revision=?2 ORDER BY position",
    )?;
    let mut rows = revisions.query([id])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let number = row.get(0)?;
        let files = files
            .query_map(params![id, number], |r| {
                Ok(FileInfo {
                    name: r.get(0)?,
                    mime: r.get(1)?,
                    size: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.push(Revision {
            evidence_hash: row.get(7)?,
            number,
            submitted_at: row.get(1)?,
            late: row.get(2)?,
            receipt: row.get(3)?,
            received_at: row.get(4)?,
            comment: row.get(5)?,
            skills: serde_json::from_str(&row.get::<_, String>(6)?)?,
            files,
        });
    }
    Ok(out)
}

pub fn history(
    db: &Database,
    learner: &str,
    enrollment: &str,
    element: &str,
) -> Result<Vec<Attempt>> {
    let mut stmt = db.conn().prepare(
        "SELECT id FROM irl_attempts WHERE learner_did=?1 AND enrollment_id=?2
         AND element_id=?3 ORDER BY number DESC",
    )?;
    let ids = stmt.query_map(params![learner, enrollment, element], |r| {
        r.get::<_, String>(0)
    })?;
    ids.map(|id| read_attempt(db.conn(), learner, &id?))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryJob {
    pub attempt_id: String,
    pub revision: u32,
    pub evidence_hash: String,
    pub learner_did: String,
}

pub fn pending(conn: &Connection) -> Result<Vec<DeliveryJob>> {
    let mut stmt = conn.prepare(
        "SELECT r.attempt_id, r.number, r.evidence_hash, a.learner_did
         FROM irl_evidence_revisions r JOIN irl_attempts a ON a.id=r.attempt_id
         WHERE NOT r.replacement_blocked AND r.receipt IN ('saved_local','transferring')
         ORDER BY r.submitted_at, r.attempt_id, r.number",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(DeliveryJob {
            attempt_id: row.get(0)?,
            revision: row.get(1)?,
            evidence_hash: row.get(2)?,
            learner_did: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn record_blocked_replacement(conn: &Connection, job: &DeliveryJob) -> Result<()> {
    ensure!(job.revision > 1, "invalid replacement receipt");
    conn.execute(
        "UPDATE irl_evidence_revisions SET replacement_blocked=1, receipt='saved_local'
         WHERE attempt_id=?1 AND number=?2 AND evidence_hash=?3 AND received_at IS NULL
         AND EXISTS(SELECT 1 FROM irl_attempts WHERE id=?1 AND learner_did=?4 AND NOT remote)",
        params![
            job.attempt_id,
            job.revision,
            job.evidence_hash,
            job.learner_did
        ],
    )?;
    Ok(())
}

pub fn begin_transfer(conn: &Connection, job: &DeliveryJob) -> Result<()> {
    conn.execute(
        "UPDATE irl_evidence_revisions SET receipt='transferring'
         WHERE attempt_id=?1 AND number=?2 AND evidence_hash=?3 AND receipt='saved_local'",
        params![job.attempt_id, job.revision, job.evidence_hash],
    )?;
    Ok(())
}

// The transport supplies an authenticated complete-evidence acknowledgement.
// This mutation is intentionally absent from learner IPC.
pub fn record_staff_receipt(
    conn: &Connection,
    job: &DeliveryJob,
    received: DateTime<Utc>,
) -> Result<()> {
    let rows = conn.execute(
        "UPDATE irl_evidence_revisions SET receipt='received_by_staff', replacement_blocked=0, received_at=COALESCE(received_at,?4)
         WHERE attempt_id=?1 AND number=?2 AND evidence_hash=?3",
        params![job.attempt_id,job.revision,job.evidence_hash,received.to_rfc3339()],
    )?;
    ensure!(
        rows == 1,
        "receipt does not identify this evidence revision"
    );
    Ok(())
}

pub fn attachment(
    conn: &Connection,
    learner: &str,
    id: &str,
    revision: u32,
    position: u32,
) -> Result<Vec<u8>> {
    Ok(conn.query_row(
        "SELECT f.bytes FROM irl_private_files f JOIN irl_attempts a ON a.id=f.attempt_id
         WHERE a.learner_did=?1 AND a.id=?2 AND f.revision=?3 AND f.position=?4",
        params![learner, id, revision, position],
        |row| row.get(0),
    )?)
}

fn accepts(rules: &str, name: &str, mime: &str) -> bool {
    let name = name.to_lowercase();
    let mime = mime.to_lowercase();
    rules
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .any(|rule| {
            rule == "*/*"
                || rule == mime
                || (rule.starts_with('.') && name.ends_with(&rule))
                || rule
                    .strip_suffix("/*")
                    .is_some_and(|kind| mime.split_once('/').is_some_and(|(top, _)| top == kind))
        })
}

#[derive(Debug, Serialize)]
pub struct SaveResult {
    pub attempt: Attempt,
    pub progress: ElementProgress,
}

pub fn save(
    db: &Database,
    learner: &str,
    id: &str,
    number: u32,
    evidence: &Evidence,
    confirm_late: bool,
    now: DateTime<Utc>,
) -> Result<SaveResult> {
    let tx = db.conn().unchecked_transaction()?;
    let a = read_attempt(&tx, learner, id)?;
    let config = &a.config;
    ensure!(
        !evidence.files.is_empty() && evidence.files.len() <= config.max_files as usize,
        "select between 1 and {} files",
        config.max_files
    );
    let mut hasher = blake3::Hasher::new();
    serde_json::to_writer(&mut hasher, evidence)?;
    let hash = hasher.finalize().to_hex().to_string();
    if let Some(previous) = tx
        .query_row(
            "SELECT evidence_hash FROM irl_evidence_revisions WHERE attempt_id=?1 AND number=?2",
            params![id, number],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        ensure!(
            previous == hash,
            "this revision already contains different evidence; refresh the history"
        );
    } else {
        ensure!(
            number as usize == a.revisions.len() + 1,
            "evidence revision changed; refresh the history"
        );
        ensure!(
            a.review_state.is_none()
                && !a
                    .revisions
                    .iter()
                    .any(|r| r.receipt == "replacement_needs_reopen"),
            "staff claim recorded; request a replacement"
        );
        ensure!(
            !past(config.cutoff_at.as_deref(), now)?,
            "submission cut-off passed; request reopening"
        );
        let late = past(config.due_at.as_deref(), now)?;
        ensure!(
            number == 1 || !late || confirm_late,
            "confirm the late replacement; earlier evidence keeps its submission time"
        );
        tx.execute(
            "INSERT INTO irl_evidence_revisions(attempt_id, number, submitted_at, late, evidence_hash,
               comment, skills_json) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![id,number,now.to_rfc3339(),late,hash,evidence.comment,serde_json::to_string(&evidence.skills)?],
        )?;
        for (position, file) in evidence.files.iter().enumerate() {
            ensure!(
                !file.name.trim().is_empty() && accepts(&config.accept, &file.name, &file.mime),
                "file format is not accepted for this activity"
            );
            ensure!(
                file.data_b64.len() as u64 <= config.max_file_bytes.div_ceil(3) * 4,
                "file exceeds the size limit"
            );
            let bytes = STANDARD
                .decode(&file.data_b64)
                .context("invalid attachment encoding")?;
            ensure!(
                bytes.len() as u64 <= config.max_file_bytes,
                "file exceeds the size limit"
            );
            tx.execute(
                "INSERT INTO irl_private_files(attempt_id, revision, position, name, mime, bytes)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![id, number, position as u32, file.name, file.mime, bytes],
            )?;
        }
        tx.execute(
            "UPDATE irl_attempts SET submitted_at=COALESCE(submitted_at,?2) WHERE id=?1",
            params![id, now.to_rfc3339()],
        )?;
    }
    let prior = crate::enrollment::progress(db, &a.enrollment_id)?
        .into_iter()
        .find(|p| p.element_id == a.element_id);
    let status = match config.completion_rule {
        IrlCompletionRule::Submission => "completed",
        IrlCompletionRule::ReleasedPassing => "submitted",
    };
    let progress = match prior {
        Some(p) if p.status == "completed" || p.status == status => p,
        _ => crate::enrollment::persist_progress(
            db,
            a.enrollment_id.clone(),
            UpdateProgressRequest {
                element_id: a.element_id.clone(),
                status: status.into(),
                score: None,
                time_spent: None,
                integrity_session_id: None,
                integrity_score: None,
            },
        )?,
    };
    let attempt = read_attempt(&tx, learner, id)?;
    tx.commit()?;
    Ok(SaveResult { attempt, progress })
}

pub fn request_replacement(
    db: &Database,
    learner: &str,
    id: &str,
    now: DateTime<Utc>,
) -> Result<Attempt> {
    let tx = db.conn().unchecked_transaction()?;
    let attempt = read_attempt(&tx, learner, id)?;
    ensure!(
        attempt.submitted_at.is_some(),
        "submit original evidence first"
    );
    ensure!(
        attempt.review_state.is_some()
            || attempt
                .revisions
                .iter()
                .any(|r| r.receipt == "replacement_needs_reopen")
            || past(attempt.config.cutoff_at.as_deref(), now)?,
        "the current file can still be replaced directly"
    );
    tx.execute(
        "UPDATE irl_attempts SET replacement_requested_at=COALESCE(replacement_requested_at,?2) WHERE id=?1",
        params![id,now.to_rfc3339()],
    )?;
    let updated = read_attempt(&tx, learner, id)?;
    tx.commit()?;
    Ok(updated)
}

pub mod review;

#[cfg(test)]
mod tests;

pub(crate) mod delivery;
