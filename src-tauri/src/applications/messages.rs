//! What Cloud says about an application after it was sent: stage changes,
//! change notices, offered interviews, the feedback duty and the feedback.
//!
//! Each discovery pass (and each refresh of the application page) reads the
//! portal timeline, schedule and feedback with the application's token,
//! derives messages from them and keeps every one on the device, once per
//! event. A message that is new and worth telling about also becomes an inbox
//! row, with generic copy and a dedupe key, so polling and a later push for
//! the same event make one row.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use uuid::Uuid;

use super::portal::{FeedbackCriterionWire, FeedbackReply, RoundWire, TimelineEvent};
use crate::domain::application::{
    CriterionResult, FeedbackCriterion, FeedbackState, HiringMessage, HiringMessageKind,
    InterviewFeedback, InterviewRound, LearningPlan, LearningProposal, NoShowState, ProposalAction,
    SignatureState,
};
use crate::domain::notification::NotificationKind;

type Result<T> = std::result::Result<T, String>;

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

const MAX_TITLE_CHARS: usize = 300;
const MAX_BODY_CHARS: usize = 4000;
const MAX_EVIDENCE_CHARS: usize = 300;
const MAX_CRITERIA: usize = 32;
const MAX_LEVEL: u8 = 5;

/// Cloud's fixed labels for the learner's own steps, with the code the page
/// words them by.
const OWN_STEPS: &[(&str, &str)] = &[
    ("Application started", "started"),
    ("Application submitted", "submitted"),
    ("Details corrected", "corrected"),
    ("Application withdrawn", "withdrawn"),
];
/// Cloud's fixed labels for public stages.
const STAGES: &[(&str, &str)] = &[
    ("Under review", "review"),
    ("Assessment", "assessment"),
    ("Interview", "interview"),
    ("Final decision", "decision"),
];
const CLOSED_LABEL: &str = "Application closed";

/// A message as derived from Cloud's answers, before this device keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    /// One event, one key: the same event read again is not kept twice.
    pub key: String,
    pub kind: HiringMessageKind,
    pub code: Option<String>,
    pub title: String,
    pub body: String,
    pub at: String,
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Messages from the portal timeline. `status` is the application's public
/// status; a closed application gets one closing message even when the
/// timeline no longer lists the stage that closed it.
pub fn from_timeline(events: &[TimelineEvent], status: &str, now: &str) -> Vec<NewMessage> {
    let mut out: Vec<NewMessage> = Vec::new();
    for event in events {
        let label = clip(&event.label, MAX_TITLE_CHARS);
        if label.is_empty() || parse_time(&event.at).is_none() {
            continue;
        }
        let body = clip(event.detail.as_deref().unwrap_or_default(), MAX_BODY_CHARS);
        let message = if event.kind == "notice" {
            NewMessage {
                key: format!("notice:{}:{label}", event.at),
                kind: HiringMessageKind::Notice,
                code: event.category.as_deref().map(|c| clip(c, 40)),
                title: label,
                body,
                at: event.at.clone(),
            }
        } else if label == CLOSED_LABEL {
            NewMessage {
                key: "closed".into(),
                kind: HiringMessageKind::Closed,
                code: None,
                title: label,
                body,
                at: event.at.clone(),
            }
        } else if let Some((_, code)) = STAGES.iter().find(|(l, _)| *l == label) {
            NewMessage {
                key: format!("stage:{code}:{}", event.at),
                kind: HiringMessageKind::StageChanged,
                code: Some((*code).into()),
                title: label,
                body,
                at: event.at.clone(),
            }
        } else {
            let code = OWN_STEPS
                .iter()
                .find(|(l, _)| *l == label)
                .map(|(_, c)| (*c).to_string());
            NewMessage {
                key: format!("milestone:{label}:{}", event.at),
                kind: HiringMessageKind::Milestone,
                code,
                title: label,
                body,
                at: event.at.clone(),
            }
        };
        if !out.iter().any(|m| m.key == message.key) {
            out.push(message);
        }
    }
    if status == "closed" && !out.iter().any(|m| m.key == "closed") {
        out.push(NewMessage {
            key: "closed".into(),
            kind: HiringMessageKind::Closed,
            code: None,
            title: CLOSED_LABEL.into(),
            body: String::new(),
            at: now.into(),
        });
    }
    out
}

/// One message per round the employer offered times for.
pub fn from_rounds(rounds: &[RoundWire], now: &str) -> Vec<NewMessage> {
    rounds
        .iter()
        .filter(|r| r.status == "offered")
        .map(|r| NewMessage {
            key: format!("offered:{}", r.id),
            kind: HiringMessageKind::InterviewOffered,
            code: None,
            title: clip(&r.title, MAX_TITLE_CHARS),
            body: String::new(),
            at: now.into(),
        })
        .collect()
}

/// Feedback received, or the deadline passed without it. Each at most once.
pub fn from_feedback(reply: &FeedbackReply, now: &str) -> Vec<NewMessage> {
    if reply.sent {
        let at = reply.sent_at.clone().unwrap_or_else(|| now.to_string());
        return vec![NewMessage {
            key: "feedback_sent".into(),
            kind: HiringMessageKind::FeedbackSent,
            code: None,
            title: String::new(),
            body: String::new(),
            at,
        }];
    }
    match (reply.due_at.as_deref(), parse_time(now)) {
        (Some(due), Some(now)) if parse_time(due).is_some_and(|d| d < now) => vec![NewMessage {
            key: "feedback_overdue".into(),
            kind: HiringMessageKind::FeedbackOverdue,
            code: None,
            title: String::new(),
            body: String::new(),
            at: due.to_string(),
        }],
        _ => Vec::new(),
    }
}

/// The inbox kind a new message is told with; `None` for messages that only
/// live on the application page.
pub fn notification_kind(kind: HiringMessageKind) -> Option<NotificationKind> {
    match kind {
        HiringMessageKind::StageChanged => Some(NotificationKind::ApplicationStageChanged),
        HiringMessageKind::Notice => Some(NotificationKind::ApplicationNotice),
        HiringMessageKind::Closed => Some(NotificationKind::ApplicationClosed),
        HiringMessageKind::InterviewOffered => Some(NotificationKind::ApplicationInterviewOffered),
        HiringMessageKind::FeedbackSent => Some(NotificationKind::InterviewFeedbackSent),
        HiringMessageKind::FeedbackOverdue => Some(NotificationKind::InterviewFeedbackOverdue),
        HiringMessageKind::Milestone | HiringMessageKind::NoShowReported => None,
    }
}

/// Where an application's inbox rows lead.
pub fn application_route(id: &str) -> String {
    format!("/applications/{id}")
}

// ── Storage ──────────────────────────────────────────────────────────

/// Keep the messages this device has not seen; answer the new ones with
/// their event keys.
pub fn record(
    conn: &Connection,
    application_id: &str,
    messages: &[NewMessage],
    now: &str,
) -> Result<Vec<(String, HiringMessage)>> {
    let mut fresh = Vec::new();
    for m in messages {
        let id = Uuid::new_v4().to_string();
        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO hiring_messages \
                     (id, application_id, event_key, kind, code, title, body, at, received_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    application_id,
                    m.key,
                    m.kind.as_str(),
                    m.code,
                    m.title,
                    m.body,
                    m.at,
                    now
                ],
            )
            .map_err(db)?;
        if inserted == 1 {
            fresh.push((
                m.key.clone(),
                HiringMessage {
                    id,
                    application_id: application_id.into(),
                    kind: m.kind,
                    code: m.code.clone(),
                    title: m.title.clone(),
                    body: m.body.clone(),
                    at: m.at.clone(),
                    received_at: now.into(),
                    read_at: None,
                },
            ));
        }
    }
    Ok(fresh)
}

/// Newest first.
pub fn list(conn: &Connection, application_id: &str) -> Result<Vec<HiringMessage>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, application_id, kind, code, title, body, at, received_at, read_at \
             FROM hiring_messages WHERE application_id = ?1 \
             ORDER BY julianday(at) DESC, received_at DESC, id",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([application_id], |r| {
            let kind: String = r.get(2)?;
            Ok(HiringMessage {
                id: r.get(0)?,
                application_id: r.get(1)?,
                kind: HiringMessageKind::parse(&kind).unwrap_or(HiringMessageKind::Milestone),
                code: r.get(3)?,
                title: r.get(4)?,
                body: r.get(5)?,
                at: r.get(6)?,
                received_at: r.get(7)?,
                read_at: r.get(8)?,
            })
        })
        .map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

pub fn mark_read(conn: &Connection, application_id: &str, now: &str) -> Result<()> {
    conn.execute(
        "UPDATE hiring_messages SET read_at = ?2 WHERE application_id = ?1 AND read_at IS NULL",
        params![application_id, now],
    )
    .map_err(db)?;
    Ok(())
}

fn level(value: Option<u8>) -> Option<u8> {
    value.filter(|l| *l <= MAX_LEVEL)
}

/// Criteria as kept: levels in range, the result derived from the levels
/// (never taken from the wire), evidence as written and bounded.
pub fn criteria(wire: &[FeedbackCriterionWire]) -> Vec<FeedbackCriterion> {
    wire.iter()
        .take(MAX_CRITERIA)
        .filter(|c| !c.skill_id.trim().is_empty())
        .map(|c| {
            let (asked, shown) = (level(c.asked_level), level(c.shown_level));
            FeedbackCriterion {
                skill_id: clip(&c.skill_id, 200),
                asked_level: asked,
                shown_level: shown,
                result: CriterionResult::derive(shown, asked),
                evidence: clip(&c.evidence, MAX_EVIDENCE_CHARS),
            }
        })
        .collect()
}

/// Keep the latest feedback read. A signature already checked over the same
/// record keeps its result; a new or changed record waits to be checked.
pub fn set_feedback(
    conn: &Connection,
    application_id: &str,
    reply: &FeedbackReply,
    now: &str,
) -> Result<()> {
    let criteria_json =
        serde_json::to_string(&criteria(&reply.criteria)).map_err(|e| e.to_string())?;
    let (record, proof) = match &reply.signature {
        Some(s) => (Some(s.record.to_string()), Some(s.proof.to_string())),
        None => (None, None),
    };
    let previous: Option<(Option<String>, Option<String>, String)> = conn
        .query_row(
            "SELECT record_json, proof_json, signature_state FROM interview_feedback \
             WHERE application_id = ?1",
            [application_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db)?;
    let keep = previous
        .as_ref()
        .is_some_and(|(r, p, _)| *r == record && *p == proof);
    let state = match (&record, keep, previous) {
        (None, _, _) => SignatureState::None,
        (Some(_), true, Some((_, _, state))) => SignatureState::parse(&state),
        (Some(_), _, _) => SignatureState::Unchecked,
    };
    // A verified record's own criteria stay what the page shows; anything
    // else takes the criteria this read gives.
    let take_criteria = state != SignatureState::Verified;
    let reset = !keep;
    conn.execute(
        "INSERT INTO interview_feedback (application_id, sent, sent_at, due_at, working_days, \
             country, criteria_json, record_json, proof_json, signature_state, fetched_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
         ON CONFLICT (application_id) DO UPDATE SET sent = excluded.sent, \
             sent_at = excluded.sent_at, due_at = excluded.due_at, \
             working_days = excluded.working_days, country = excluded.country, \
             criteria_json = CASE WHEN ?13 THEN excluded.criteria_json ELSE criteria_json END, \
             record_json = excluded.record_json, proof_json = excluded.proof_json, \
             signature_state = excluded.signature_state, \
             signed_by = CASE WHEN ?12 THEN NULL ELSE signed_by END, \
             signed_domain = CASE WHEN ?12 THEN NULL ELSE signed_domain END, \
             fetched_at = excluded.fetched_at",
        params![
            application_id,
            reply.sent,
            reply.sent_at,
            reply.due_at,
            reply.working_days.min(60),
            reply
                .country
                .as_deref()
                .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()))
                .map(str::to_ascii_uppercase),
            criteria_json,
            record,
            proof,
            state.as_str(),
            now,
            reset,
            take_criteria,
        ],
    )
    .map_err(db)?;
    Ok(())
}

/// The signed record and proof still waiting for this device's check, or
/// whose signer is not confirmed yet (the opening's DID may arrive later).
pub fn unchecked_signature(
    conn: &Connection,
    application_id: &str,
) -> Result<Option<(Value, Value)>> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT record_json, proof_json FROM interview_feedback \
             WHERE application_id = ?1 AND signature_state IN ('unchecked', 'unconfirmed')",
            [application_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    Ok(match row {
        Some((Some(record), Some(proof))) => Some((
            serde_json::from_str(&record).map_err(|e| e.to_string())?,
            serde_json::from_str(&proof).map_err(|e| e.to_string())?,
        )),
        _ => None,
    })
}

/// The outcome of checking the organisation's signature.
pub enum Checked {
    /// The record's own criteria are what the page shows from now on.
    Verified {
        name: String,
        domain: String,
        criteria: Vec<FeedbackCriterion>,
    },
    /// The signature holds under a key the domain lists, but not the DID the
    /// listing named for the organisation.
    Unconfirmed,
    Failed,
}

pub fn set_signature(conn: &Connection, application_id: &str, checked: &Checked) -> Result<()> {
    match checked {
        Checked::Verified {
            name,
            domain,
            criteria,
        } => conn.execute(
            "UPDATE interview_feedback SET signature_state = 'verified', signed_by = ?2, \
                 signed_domain = ?3, criteria_json = ?4 WHERE application_id = ?1",
            params![
                application_id,
                name,
                domain,
                serde_json::to_string(criteria).map_err(|e| e.to_string())?
            ],
        ),
        Checked::Unconfirmed => conn.execute(
            "UPDATE interview_feedback SET signature_state = 'unconfirmed', signed_by = NULL, \
                 signed_domain = NULL WHERE application_id = ?1",
            [application_id],
        ),
        Checked::Failed => conn.execute(
            "UPDATE interview_feedback SET signature_state = 'failed', signed_by = NULL, \
                 signed_domain = NULL WHERE application_id = ?1",
            [application_id],
        ),
    }
    .map_err(db)?;
    Ok(())
}

pub fn feedback(
    conn: &Connection,
    application_id: &str,
    now: &str,
) -> Result<Option<InterviewFeedback>> {
    conn.query_row(
        "SELECT sent, sent_at, due_at, working_days, country, criteria_json, signature_state, \
                signed_by, signed_domain, plan_made_at \
         FROM interview_feedback WHERE application_id = ?1",
        [application_id],
        |r| {
            let sent: bool = r.get(0)?;
            let due_at: Option<String> = r.get(2)?;
            let criteria: String = r.get(5)?;
            let signature: String = r.get(6)?;
            let overdue = match (due_at.as_deref().and_then(parse_time), parse_time(now)) {
                (Some(due), Some(now)) => due < now,
                _ => false,
            };
            let state = if sent {
                FeedbackState::Sent
            } else if due_at.is_none() {
                FeedbackState::NotOwed
            } else if overdue {
                FeedbackState::Overdue
            } else {
                FeedbackState::Due
            };
            let signature = SignatureState::parse(&signature);
            Ok(InterviewFeedback {
                application_id: application_id.into(),
                state,
                sent_at: r.get(1)?,
                due_at,
                working_days: r.get(3)?,
                country: r.get(4)?,
                criteria: if sent {
                    serde_json::from_str(&criteria).unwrap_or_default()
                } else {
                    Vec::new()
                },
                signature,
                signed_by: if signature == SignatureState::Verified {
                    r.get(7)?
                } else {
                    None
                },
                signed_domain: if signature == SignatureState::Verified {
                    r.get(8)?
                } else {
                    None
                },
                plan_made_at: r.get(9)?,
            })
        },
    )
    .optional()
    .map_err(db)
}

/// Keep the rounds the schedule lists. A start this read does not name
/// keeps the one read before.
pub fn set_rounds(
    conn: &Connection,
    application_id: &str,
    rounds: &[RoundWire],
    now: &str,
) -> Result<()> {
    for r in rounds {
        conn.execute(
            "INSERT INTO application_rounds (application_id, round_id, title, status, starts_at, \
                 duration_minutes, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (application_id, round_id) DO UPDATE SET title = excluded.title, \
                 status = excluded.status, \
                 starts_at = COALESCE(excluded.starts_at, starts_at), \
                 duration_minutes = excluded.duration_minutes, updated_at = excluded.updated_at",
            params![
                application_id,
                r.id.to_string(),
                clip(&r.title, MAX_TITLE_CHARS),
                clip(&r.status, 40),
                r.booked_start().filter(|s| parse_time(s).is_some()),
                r.duration_minutes.clamp(0, 24 * 60),
                now
            ],
        )
        .map_err(db)?;
    }
    Ok(())
}

pub fn rounds(conn: &Connection, application_id: &str) -> Result<Vec<InterviewRound>> {
    let mut stmt = conn
        .prepare(
            "SELECT r.round_id, r.title, r.status, r.starts_at, r.duration_minutes, n.reported_at, \
                    n.state \
             FROM application_rounds r LEFT JOIN no_show_reports n \
               ON n.application_id = r.application_id AND n.round_id = r.round_id \
             WHERE r.application_id = ?1 ORDER BY r.starts_at IS NULL, r.starts_at, r.round_id",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([application_id], |r| {
            Ok(InterviewRound {
                round_id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                starts_at: r.get(3)?,
                duration_minutes: r.get(4)?,
                no_show_reported_at: r.get(5)?,
                no_show: r
                    .get::<_, Option<String>>(6)?
                    .as_deref()
                    .and_then(NoShowState::parse),
            })
        })
        .map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

/// Whether this device may report a no-show for the round: booked, its
/// start has passed, and no report made yet (sent or waiting).
pub fn no_show_reportable(
    conn: &Connection,
    application_id: &str,
    round_id: &str,
    now: &str,
) -> bool {
    rounds(conn, application_id).is_ok_and(|rounds| {
        rounds.iter().any(|r| {
            r.round_id == round_id
                && r.status == "booked"
                && r.no_show.is_none()
                && match (r.starts_at.as_deref().and_then(parse_time), parse_time(now)) {
                    (Some(start), Some(now)) => start <= now,
                    _ => false,
                }
        })
    })
}

/// Keep a no-show report before it is sent, so it survives a restart and
/// is retried until Cloud answers.
pub fn mark_no_show_pending(
    conn: &Connection,
    application_id: &str,
    round_id: &str,
    now: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO no_show_reports (application_id, round_id, state, requested_at) \
         VALUES (?1, ?2, 'pending', ?3)",
        params![application_id, round_id, now],
    )
    .map_err(db)?;
    Ok(())
}

/// Every no-show report still waiting for Cloud, as (application, round).
pub fn pending_no_shows(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn
        .prepare(
            "SELECT application_id, round_id FROM no_show_reports WHERE state = 'pending' \
             ORDER BY requested_at",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

/// Drop a waiting report Cloud refused: the interview cannot take one, so
/// there is nothing left to wait for.
pub fn drop_no_show(conn: &Connection, application_id: &str, round_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM no_show_reports WHERE application_id = ?1 AND round_id = ?2 \
         AND state = 'pending'",
        params![application_id, round_id],
    )
    .map_err(db)?;
    Ok(())
}

/// Cloud answered that the interview already has a no-show recorded.
pub fn mark_no_show_already_recorded(
    conn: &Connection,
    application_id: &str,
    round_id: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE no_show_reports SET state = 'already_recorded' \
         WHERE application_id = ?1 AND round_id = ?2 AND state = 'pending'",
        params![application_id, round_id],
    )
    .map_err(db)?;
    Ok(())
}

/// Cloud recorded the report.
pub fn record_no_show(
    conn: &Connection,
    application_id: &str,
    round_id: &str,
    title: &str,
    at: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO no_show_reports (application_id, round_id, state, requested_at, reported_at) \
         VALUES (?1, ?2, 'reported', ?3, ?3) \
         ON CONFLICT (application_id, round_id) DO UPDATE SET state = 'reported', \
             reported_at = excluded.reported_at WHERE no_show_reports.state = 'pending'",
        params![application_id, round_id, at],
    )
    .map_err(db)?;
    record(
        conn,
        application_id,
        &[NewMessage {
            key: format!("no_show:{round_id}"),
            kind: HiringMessageKind::NoShowReported,
            code: None,
            title: title.into(),
            body: String::new(),
            at: at.into(),
        }],
        at,
    )
    .map(drop)
}

/// The learning plan from received feedback: partly and not-shown criteria
/// are proposed to learn, met ones are strengths and propose nothing.
pub fn plan(conn: &Connection, application_id: &str, now: &str) -> Result<LearningPlan> {
    let feedback = feedback(conn, application_id, now)?
        .filter(|f| f.state == FeedbackState::Sent)
        .ok_or_else(|| super::errors::WRONG_STATE.to_string())?;
    let opportunity_id: Option<String> = conn
        .query_row(
            "SELECT opportunity_id FROM applications WHERE id = ?1",
            [application_id],
            |r| r.get(0),
        )
        .map_err(db)?;
    Ok(LearningPlan {
        application_id: application_id.into(),
        opportunity_id,
        proposals: feedback
            .criteria
            .iter()
            .map(|c| LearningProposal {
                skill_id: c.skill_id.clone(),
                result: c.result,
                asked_level: c.asked_level,
                shown_level: c.shown_level,
                action: if c.result == CriterionResult::Met {
                    ProposalAction::Strength
                } else {
                    ProposalAction::Learn
                },
            })
            .collect(),
        plan_made_at: feedback.plan_made_at,
    })
}

pub fn mark_plan_made(conn: &Connection, application_id: &str, now: &str) -> Result<()> {
    conn.execute(
        "UPDATE interview_feedback SET plan_made_at = COALESCE(plan_made_at, ?2) \
         WHERE application_id = ?1 AND sent = 1",
        params![application_id, now],
    )
    .map_err(db)?;
    Ok(())
}

/// Ids of applications whose news is still worth reading: sent and not
/// withdrawn, until their feedback has arrived.
pub fn followed(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id FROM applications a \
             LEFT JOIN interview_feedback f ON f.application_id = a.id \
             WHERE a.state IN ('submitted', 'closed') AND a.submitted_at IS NOT NULL \
               AND NOT (a.state = 'closed' AND COALESCE(f.sent, 0) = 1) \
             ORDER BY a.created_at",
        )
        .map_err(db)?;
    let rows = stmt.query_map([], |r| r.get(0)).map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}
