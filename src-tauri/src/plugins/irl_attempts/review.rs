mod decisions;
use anyhow::{ensure, Context, Result};
pub(super) use decisions::outcomes;
pub use decisions::{
    decide, Decision, DecisionKind, DecisionReceipt, LearnerOutcome, OutcomeKind, StaffDecision,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::{read_attempt, Attempt};
use crate::course_staff;
use crate::db::Database;
use crate::domain::course_staff::{
    CourseStaffRole, StaffAction as Permission, StaffCapabilities, UnclaimedRouting,
};

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StaffAction {
    Open,
    Resolve {
        operation_id: String,
        version: u32,
        reason: String,
    },
    SaveDraft {
        draft: Draft,
    },
    Note {
        text: String,
    },
    FlagTimestamp {
        revision: u32,
        clock: TimestampField,
        reason: String,
    },
    Claim,
    Assign {
        reviewer_did: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub revision: u32,
    pub base_version: u32,
    pub viewport: serde_json::Value,
    pub criterion: Option<String>,
    pub marks: BTreeMap<String, String>,
    pub manual_score: Option<f64>,
    pub feedback: String,
    pub private_note: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimestampField {
    SubmittedAt,
    ReceivedAt,
}

#[derive(Debug, Serialize)]
pub struct Note {
    pub clock: Option<String>,
    pub disputed_at: Option<String>,
    pub author_did: String,
    pub revision: Option<u32>,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub actor_did: String,
    pub learner_did: String,
    pub attempt: Attempt,
    pub draft: Option<Draft>,
    pub notes: Vec<Note>,
    pub decisions: Vec<StaffDecision>,
    pub decision_version: u32,
    pub conflicted: bool,
    pub conflict_ids: Vec<String>,
    pub reviewer_did: Option<String>,
    pub capabilities: StaffCapabilities,
}

struct Access {
    learner: String,
    reviewer: Option<String>,
    state: Option<String>,
    caps: StaffCapabilities,
    version: u32,
    conflicted: bool,
}

impl Access {
    fn require_evidence(&self, actor: &str) -> Result<()> {
        ensure!(
            self.caps.role != Some(CourseStaffRole::TeachingAssistant)
                || self.reviewer.as_deref() == Some(actor),
            "claim the attempt before opening evidence"
        );
        Ok(())
    }

    fn require_author(&self) -> Result<()> {
        ensure!(
            self.caps.can_manage_staff,
            "course author authority required"
        );
        Ok(())
    }
}

fn access(conn: &Connection, actor: &str, course: &str, id: &str) -> Result<Access> {
    let caps = course_staff::verify_staff_action(conn, course, actor, Permission::ReadEvidence)?;
    let (learner, mut reviewer, state, version, conflicted): (
        String,
        Option<String>,
        Option<String>,
        u32,
        bool,
    ) = conn
        .query_row(
            "SELECT learner_did, reviewer_did, review_state,decision_version,conflicted
             FROM irl_attempts a
         JOIN enrollments en ON en.id=a.enrollment_id AND en.course_id=a.course_id
         JOIN course_elements el ON el.id=a.element_id
         JOIN course_chapters ch ON ch.id=el.chapter_id AND ch.course_id=a.course_id
         WHERE a.id=?1 AND a.course_id=?2 AND EXISTS (
            SELECT 1 FROM irl_evidence_revisions WHERE attempt_id=a.id
             AND receipt='received_by_staff')",
            params![id, course],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .context("received attempt unavailable in this course")?;
    if reviewer.is_none() && !matches!(state.as_deref(), Some("revision_requested" | "released")) {
        if let UnclaimedRouting::CourseOwner { owner_did } =
            course_staff::resolve_unclaimed_owner(conn, course)?
        {
            reviewer = Some(owner_did);
        }
    }
    Ok(Access {
        learner,
        reviewer,
        state,
        caps,
        version,
        conflicted,
    })
}

fn assign(conn: &Connection, id: &str, reviewer: &str) -> Result<()> {
    conn.execute(
        "UPDATE irl_attempts SET reviewer_did=?1,review_state=COALESCE(review_state,'claimed')
             WHERE id=?2",
        params![reviewer, id],
    )?;
    Ok(())
}

pub fn act(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    action: StaffAction,
) -> Result<Review> {
    let tx = db.conn().unchecked_transaction()?;
    let mut access = access(&tx, actor, course, id)?;
    match action {
        StaffAction::Open => (),
        StaffAction::Resolve {
            operation_id,
            version,
            reason,
        } => {
            access.require_author()?;
            decisions::resolve(db, &access, actor, id, &operation_id, version, &reason)?;
            access = self::access(&tx, actor, course, id)?;
        }
        StaffAction::SaveDraft { draft } => {
            access.require_evidence(actor)?;
            ensure!(
                !matches!(
                    access.state.as_deref(),
                    Some("released" | "revision_requested")
                ),
                "review already closed"
            );
            ensure!(
                !access.conflicted && draft.base_version == access.version,
                "review has changed; reopen it"
            );
            ensure_received(&tx, id, draft.revision)?;
            tx.execute(
                "INSERT INTO irl_review_drafts(attempt_id,reviewer_did,draft_json) VALUES(?1,?2,?3)
              ON CONFLICT(attempt_id,reviewer_did) DO UPDATE
             SET draft_json=excluded.draft_json",
                params![id, actor, serde_json::to_string(&draft)?],
            )?;
        }
        StaffAction::Note { text } => {
            access.require_evidence(actor)?;
            record_note(&tx, id, actor, None, &text)?;
        }
        StaffAction::FlagTimestamp {
            revision,
            clock,
            reason,
        } => {
            access.require_evidence(actor)?;
            ensure_received(&tx, id, revision)?;
            let field = match clock {
                TimestampField::SubmittedAt => "submitted_at",
                TimestampField::ReceivedAt => "received_at",
            };
            let time: String = tx.query_row(
                "SELECT CASE ?3 WHEN 'submitted_at' THEN submitted_at ELSE received_at END
                FROM irl_evidence_revisions WHERE attempt_id=?1 AND number=?2",
                params![id, revision, field],
                |r| r.get(0),
            )?;
            record_note(&tx, id, actor, Some((revision, field, time)), &reason)?;
        }
        StaffAction::Claim => {
            if access.state.is_none()
                && (access.reviewer.is_none() || access.reviewer.as_deref() == Some(actor))
            {
                assign(&tx, id, actor)?;
                access.reviewer = Some(actor.into());
            }
        }
        StaffAction::Assign { reviewer_did } => {
            access.require_author()?;
            ensure!(!access.conflicted, "resolve the review conflict first");
            ensure!(
                !matches!(
                    access.state.as_deref(),
                    Some("released" | "revision_requested")
                ),
                "review already closed"
            );
            course_staff::verify_staff_action(
                &tx,
                course,
                &reviewer_did,
                Permission::ClaimAttempt,
            )?;
            assign(&tx, id, &reviewer_did)?;
            access.reviewer = Some(reviewer_did);
        }
    }
    access.require_evidence(actor)?;
    let mut attempt = read_attempt(&tx, &access.learner, id)?;
    attempt.revisions.retain(|r| r.received_at.is_some());
    let raw: Option<String> = tx
        .query_row(
            "SELECT draft_json FROM irl_review_drafts WHERE attempt_id=?1 AND reviewer_did=?2",
            params![id, actor],
            |r| r.get(0),
        )
        .optional()?;
    let draft = raw.map(|s| serde_json::from_str(&s)).transpose()?;
    let notes = tx
        .prepare(
            "SELECT author_did,revision,text,created_at,clock,disputed_at FROM irl_review_notes
             WHERE attempt_id=?1 ORDER BY id",
        )?
        .query_map([id], |r| {
            Ok(Note {
                clock: r.get(4)?,
                disputed_at: r.get(5)?,
                author_did: r.get(0)?,
                revision: r.get(1)?,
                text: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    if !access.conflicted
        && !matches!(
            access.state.as_deref(),
            Some("revision_requested" | "released")
        )
    {
        for rev in &attempt.revisions {
            tx.execute(
        "INSERT OR IGNORE INTO irl_review_observations(attempt_id,reviewer_did,base_version,revision)
                VALUES(?1,?2,?3,?4)",
        params![id,actor,access.version,rev.number])?;
        }
    }
    let conflict_ids = tx
        .prepare(
            "SELECT operation_id FROM irl_staff_decisions WHERE attempt_id=?1 AND candidate=1
             ORDER BY rowid",
        )?
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    let decisions = decisions::decisions(&tx, id)?;
    attempt.review_state = access.state.clone().or(attempt.review_state);
    tx.commit()?;
    Ok(Review {
        attempt,
        draft,
        notes,
        decisions,
        conflict_ids,
        decision_version: access.version,
        conflicted: access.conflicted,
        reviewer_did: access.reviewer,
        actor_did: actor.into(),
        learner_did: access.learner,
        capabilities: access.caps,
    })
}

pub fn read_attachment(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    revision: u32,
    position: u32,
) -> Result<Vec<u8>> {
    let tx = db.conn().unchecked_transaction()?;
    let access = access(&tx, actor, course, id)?;
    access.require_evidence(actor)?;
    ensure_received(&tx, id, revision)?;
    super::attachment(&tx, &access.learner, id, revision, position)
}

fn ensure_received(conn: &Connection, id: &str, revision: u32) -> Result<()> {
    let received: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_evidence_revisions WHERE attempt_id=?1 AND number=?2
             AND receipt='received_by_staff')",
        params![id, revision],
        |r| r.get(0),
    )?;
    ensure!(received, "evidence revision has not been received");
    Ok(())
}

fn record_note(
    conn: &Connection,
    id: &str,
    actor: &str,
    dispute: Option<(u32, &str, String)>,
    text: &str,
) -> Result<()> {
    ensure!(!text.trim().is_empty(), "enter a reason or note");
    let (revision, clock, disputed_at) = match dispute {
        Some((n, clock, time)) => (Some(n), Some(clock), Some(time)),
        None => (None, None, None),
    };
    conn.execute(
        "INSERT INTO irl_review_notes(attempt_id,author_did,revision,text,created_at,clock,disputed_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![id,actor,revision,text,chrono::Utc::now().to_rfc3339(),clock,disputed_at])?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ClaimSnapshot {
    pub version: u32,
    pub revision: u32,
    pub evidence_hash: String,
}

// Called after transport authentication. Two staff replicas may both have granted
// a claim before reconnecting. Keep the losing observation for reconciliation,
// without transferring ownership or returning evidence to the losing claimant.
pub fn receive_claim(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    snapshot: &ClaimSnapshot,
) -> Result<bool> {
    let tx = db.conn().unchecked_transaction()?;
    let access = access(&tx, actor, course, id)?;
    course_staff::verify_staff_action(&tx, course, actor, Permission::ClaimAttempt)?;
    let matching: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_evidence_revisions WHERE attempt_id=?1 AND number=?2
             AND receipt='received_by_staff' AND evidence_hash=?3)",
        params![id, snapshot.revision, snapshot.evidence_hash],
        |r| r.get(0),
    )?;
    ensure!(
        matching && snapshot.version <= access.version,
        "claim does not match a received review version"
    );
    let available = access.state.is_none()
        && !access.conflicted
        && access.reviewer.as_deref().is_none_or(|did| did == actor);
    if available {
        assign(&tx, id, actor)?;
    }
    let assigned = available || access.reviewer.as_deref() == Some(actor);
    tx.execute(
        "INSERT OR IGNORE INTO irl_review_observations(attempt_id,reviewer_did,base_version,revision)
        VALUES(?1,?2,?3,?4)",
        params![id,actor,snapshot.version,snapshot.revision])?;
    tx.commit()?;
    Ok(assigned)
}
