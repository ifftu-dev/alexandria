use super::*;
use crate::domain::enrollment::UpdateProgressRequest;
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DecisionKind {
    Recommend { score: f64 },
    Escalate { reason: String },
    Revision { new_due_at: Option<String> },
    Release { score: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub operation_id: String,
    pub draft: Draft,
    pub decision: DecisionKind,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StaffDecision {
    pub applied_version: Option<u32>,
    pub reviewer_did: String,
    pub request: Decision,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    RevisionRequested,
    Released,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearnerOutcome {
    pub operation_id: String,
    pub version: u32,
    pub revision: u32,
    pub kind: OutcomeKind,
    pub score: Option<f64>,
    pub marks: BTreeMap<String, String>,
    pub feedback: String,
    pub new_due_at: Option<String>,
    pub correction_reason: Option<String>,
    pub created_at: String,
}

pub(super) fn decisions(conn: &Connection, id: &str) -> Result<Vec<StaffDecision>> {
    let mut stmt = conn.prepare(
        "SELECT reviewer_did,request_json,created_at,applied_version FROM irl_staff_decisions
             WHERE attempt_id=?1 ORDER BY rowid",
    )?;
    let mut rows = stmt.query([id])?;
    let mut decisions = Vec::new();
    while let Some(row) = rows.next()? {
        decisions.push(StaffDecision {
            applied_version: row.get(3)?,
            reviewer_did: row.get(0)?,
            request: serde_json::from_str(&row.get::<_, String>(1)?)?,
            created_at: row.get(2)?,
        });
    }
    Ok(decisions)
}

pub(in crate::plugins::irl_attempts) fn outcomes(
    conn: &Connection,
    id: &str,
) -> Result<Vec<LearnerOutcome>> {
    let mut stmt = conn.prepare(
        "SELECT outcome_json FROM irl_learner_outcomes WHERE attempt_id=?1 ORDER BY version",
    )?;
    let mut rows = stmt.query([id])?;
    let mut outcomes = Vec::new();
    while let Some(row) = rows.next()? {
        outcomes.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(outcomes)
}

fn validate(
    request: &Decision,
    a: &Attempt,
    application_time: Option<DateTime<Utc>>,
) -> Result<()> {
    ensure!(
        !request.operation_id.trim().is_empty(),
        "decision identifier required"
    );
    let rubric = &a.config.rubric;
    for (criterion, level) in &request.draft.marks {
        ensure!(
            rubric
                .iter()
                .any(|c| c.id == *criterion && c.levels.iter().any(|l| l.id == *level)),
            "mark does not belong to the frozen rubric"
        );
    }
    match &request.decision {
        DecisionKind::Escalate { reason } => {
            ensure!(!reason.trim().is_empty(), "escalation requires a reason")
        }
        DecisionKind::Revision { new_due_at } => {
            ensure!(
                !request.draft.feedback.trim().is_empty(),
                "revision requires actionable learner feedback"
            );
            if let Some(due) = new_due_at {
                let due = DateTime::parse_from_rfc3339(due)?;
                ensure!(
                    application_time.is_none_or(|now| due > now),
                    "select a future deadline"
                );
            } else if let Some(now) = application_time {
                ensure!(
                    !super::super::past(a.config.cutoff_at.as_deref(), now)?,
                    "a new deadline is required after cut-off"
                );
            }
        }
        DecisionKind::Release { score } | DecisionKind::Recommend { score } => {
            ensure!((0.0..=1.0).contains(score), "score out of range");
            ensure!(
                rubric
                    .iter()
                    .all(|c| request.draft.marks.contains_key(&c.id)),
                "mark each rubric criterion"
            );
        }
    }
    Ok(())
}

fn apply(
    db: &Database,
    a: &Attempt,
    request: &Decision,
    version: u32,
    actor: &str,
    now: DateTime<Utc>,
    correction: Option<&str>,
) -> Result<()> {
    let conn = db.conn();
    let owner = course_staff::resolve_course_owner_did(conn, &a.course_id)?;
    let (state, reviewer) = match &request.decision {
        DecisionKind::Escalate { .. } => ("claimed", Some(owner.as_str())),
        DecisionKind::Revision { .. } => ("revision_requested", None),
        DecisionKind::Recommend { .. } => ("recommended", Some(owner.as_str())),
        DecisionKind::Release { .. } => ("released", Some(actor)),
    };
    conn.execute(
        "UPDATE irl_attempts SET decision_version=?2,review_state=?3,reviewer_did=?4 WHERE id=?1",
        params![a.id, version, state, reviewer],
    )?;
    let (kind, score, new_due_at) = match &request.decision {
        DecisionKind::Release { score } => (OutcomeKind::Released, Some(*score), None),
        DecisionKind::Revision { new_due_at } => {
            (OutcomeKind::RevisionRequested, None, new_due_at.clone())
        }
        _ => return Ok(()),
    };
    let outcome = LearnerOutcome {
        operation_id: request.operation_id.clone(),
        version,
        revision: request.draft.revision,
        kind,
        score,
        marks: request.draft.marks.clone(),
        feedback: request.draft.feedback.clone(),
        new_due_at,
        correction_reason: correction.map(str::to_owned),
        created_at: now.to_rfc3339(),
    };
    conn.execute(
        "INSERT INTO irl_learner_outcomes(attempt_id,version,outcome_json) VALUES (?1,?2,?3)",
        params![a.id, version, serde_json::to_string(&outcome)?],
    )?;
    if conn.query_row(
        "SELECT remote FROM irl_attempts WHERE id=?1",
        [&a.id],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    apply_learner_progress(db, a, &outcome)
}

pub(in crate::plugins::irl_attempts) fn apply_learner_progress(
    db: &Database,
    a: &Attempt,
    outcome: &LearnerOutcome,
) -> Result<()> {
    let conn = db.conn();
    if let Some(due) = outcome.new_due_at.clone() {
        // A learner may already have started their next attempt before the
        // review arrived. Extend its terms while the evidence is still mutable.
        let pending: Option<(String, String)> = conn
            .query_row(
                "SELECT id,config_json FROM irl_attempts
             WHERE enrollment_id=?1 AND element_id=?2 AND submitted_at IS NULL
               AND learner_did=(SELECT learner_did FROM irl_attempts WHERE id=?3)
               AND revision_of_attempt_id IS NULL AND NOT EXISTS (
                    SELECT 1 FROM irl_attempts WHERE revision_of_attempt_id=?3)",
                params![a.enrollment_id, a.element_id, a.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((draft, raw)) = pending {
            let mut config: crate::domain::irl_review_config::IrlReviewConfig =
                serde_json::from_str(&raw)?;
            config.max_attempts = config.max_attempts.map(|n| n.saturating_add(1));
            super::super::extend_revision_deadline(&mut config, due)?;
            conn.execute(
                "UPDATE irl_attempts SET config_json=?2,revision_of_attempt_id=?3 WHERE id=?1",
                params![draft, serde_json::to_string(&config)?, a.id],
            )?;
        }
    }
    update_completion(db, conn, a)
}

fn update_completion(db: &Database, conn: &Connection, a: &Attempt) -> Result<()> {
    // A correction supersedes the result for this attempt only. Another attempt
    // that met its own frozen rule still counts toward the element.
    let (completed, score): (bool, Option<f64>) = conn.query_row(
        "WITH results AS (SELECT config_json,(SELECT json_extract(outcome_json,'$.score')
            FROM irl_learner_outcomes WHERE attempt_id=t.id
             ORDER BY version DESC LIMIT 1) score
            FROM irl_attempts t WHERE enrollment_id=?1 AND element_id=?2
             AND submitted_at IS NOT NULL)
         SELECT COALESCE(MAX(json_extract(config_json,'$.completion_rule')='submission'
            OR score>=json_extract(config_json,'$.pass_score')),0),MAX(score)
             FROM results",
        params![a.enrollment_id, a.element_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !completed || score.is_none() {
        conn.execute(
            "UPDATE element_progress SET completed_at=CASE WHEN ?3 THEN completed_at END,
            score=?4 WHERE enrollment_id=?1 AND element_id=?2",
            params![a.enrollment_id, a.element_id, completed, score],
        )?;
    }
    crate::enrollment::persist_progress(
        db,
        a.enrollment_id.clone(),
        UpdateProgressRequest {
            element_id: a.element_id.clone(),
            status: if completed { "completed" } else { "submitted" }.into(),
            score,
            time_spent: None,
            integrity_session_id: None,
            integrity_score: None,
        },
    )?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DecisionReceipt {
    pub delivery: String,
    pub version: u32,
    pub conflicted: bool,
}

pub fn decide(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    request: &Decision,
    now: DateTime<Utc>,
) -> Result<DecisionReceipt> {
    let tx = db.conn().unchecked_transaction()?;
    let access = access(&tx, actor, course, id)?;
    course_staff::recheck_queued_staff_decision(
        &tx,
        course,
        actor,
        matches!(request.decision, DecisionKind::Release { .. }),
    )?;
    let stored: Option<(String, String)> = tx
        .query_row(
            "SELECT reviewer_did,request_json FROM irl_staff_decisions WHERE attempt_id=?1
             AND operation_id=?2",
            params![id, request.operation_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((author, raw)) = stored {
        ensure!(
            author == actor && serde_json::from_str::<Decision>(&raw)? == *request,
            "decision identifier reused"
        );
        // A repeated operation also asks for the learner's acknowledgement.
        // A feedback message contains all retained learner outcomes through its version.
        let delivered: bool = tx.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM irl_staff_decisions d
                JOIN irl_learner_outcomes o ON o.attempt_id=d.attempt_id AND o.version=d.applied_version
                JOIN irl_feedback_delivery f ON f.attempt_id=d.attempt_id
                WHERE d.attempt_id=?1 AND d.operation_id=?2
                AND CAST(f.receipt AS INTEGER)>=o.version)",
            params![id, request.operation_id], |r| r.get(0),
        )?;
        return Ok(DecisionReceipt {
            delivery: if access.conflicted {
                "conflict"
            } else if delivered {
                "delivered"
            } else {
                "saved"
            }
            .into(),
            version: access.version,
            conflicted: access.conflicted,
        });
    }
    let current_owner = access.require_evidence(actor).is_ok();
    let observed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_review_observations
        WHERE attempt_id=?1 AND reviewer_did=?2 AND base_version=?3 AND revision=?4)",
        params![
            id,
            actor,
            request.draft.base_version,
            request.draft.revision
        ],
        |r| r.get(0),
    )?;
    ensure!(
        observed,
        "decision does not refer to an authorized review of this evidence"
    );
    ensure_received(&tx, id, request.draft.revision)?;
    let a = read_attempt(&tx, &access.learner, id)?;
    let competing =
        request.draft.base_version < access.version || access.conflicted || !current_owner;
    ensure!(
        request.draft.base_version <= access.version,
        "unknown review version"
    );
    validate(request, &a, (!competing).then_some(now))?;
    if !competing {
        ensure!(
            !matches!(
                access.state.as_deref(),
                Some("released" | "revision_requested")
            ),
            "review already closed"
        );
    }
    let version = access.version + 1;
    tx.execute(
        "INSERT INTO irl_staff_decisions(attempt_id,operation_id,reviewer_did,request_json,created_at)
             VALUES(?1,?2,?3,?4,?5)",
        params![id,request.operation_id,actor,serde_json::to_string(request)?,now.to_rfc3339()])?;
    if competing {
        let owner = course_staff::resolve_course_owner_did(&tx, course)?;
        tx.execute(
            "UPDATE irl_staff_decisions SET candidate=1 WHERE attempt_id=?1 AND
            (operation_id=?2 OR applied_version=(SELECT MAX(applied_version)
             FROM irl_staff_decisions WHERE attempt_id=?1))",
            params![id, request.operation_id],
        )?;
        tx.execute(
            "UPDATE irl_attempts SET decision_version=?2,conflicted=1,reviewer_did=?3 WHERE id=?1",
            params![id, version, owner.as_str()],
        )?;
    } else {
        apply(db, &a, request, version, actor, now, None)?;
        tx.execute(
            "UPDATE irl_staff_decisions SET applied_version=?3 WHERE attempt_id=?1
             AND operation_id=?2",
            params![id, request.operation_id, version],
        )?;
    }
    tx.commit()?;
    Ok(DecisionReceipt {
        delivery: if competing { "conflict" } else { "saved" }.into(),
        version,
        conflicted: competing,
    })
}

pub(super) fn resolve(
    db: &Database,
    access: &Access,
    actor: &str,
    id: &str,
    choice: &str,
    version: u32,
    reason: &str,
) -> Result<()> {
    let conn = db.conn();
    ensure!(!reason.trim().is_empty(), "record a resolution reason");
    let prior: Option<(String, String, String)> = conn
        .query_row(
            "SELECT reviewer_did,selected_id,reason FROM irl_review_resolutions WHERE attempt_id=?1
             AND base_version=?2",
            params![id, version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((reviewer, selected, old_reason)) = prior {
        ensure!(
            reviewer == actor && selected == choice && old_reason == reason,
            "conflict was already resolved"
        );
        return Ok(());
    }
    ensure!(
        access.conflicted && version == access.version,
        "conflict changed; reopen the review"
    );
    let (raw, applied): (String, Option<u32>) = conn.query_row(
        "SELECT request_json,applied_version FROM irl_staff_decisions WHERE attempt_id=?1
             AND candidate=1 AND operation_id=?2",
        params![id, choice],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let selected: Decision = serde_json::from_str(&raw)?;
    let a = read_attempt(conn, &access.learner, id)?;
    let now = Utc::now();
    // The original applied outcome remains visible. Only a changed choice publishes a correction.
    if applied.is_none() {
        validate(&selected, &a, Some(now))?;
        apply(db, &a, &selected, version + 1, actor, now, Some(reason))?;
    }
    conn.execute(
        "UPDATE irl_attempts SET conflicted=0,decision_version=?2 WHERE id=?1",
        params![id, version + 1],
    )?;
    conn.execute(
        "UPDATE irl_staff_decisions SET candidate=0,applied_version=CASE WHEN operation_id=?2 THEN ?3
             ELSE applied_version END WHERE attempt_id=?1",
        params![id,choice,version+1])?;
    conn.execute(
        "INSERT INTO irl_review_resolutions(attempt_id,base_version,reviewer_did,selected_id,reason,created_at)
        VALUES(?1,?2,?3,?4,?5,?6)",
        params![id,version,actor,choice,reason,now.to_rfc3339()])?;
    Ok(())
}
