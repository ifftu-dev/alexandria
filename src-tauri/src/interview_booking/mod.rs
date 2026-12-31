//! An application's interview rounds: the agenda and the schedule, read and
//! changed through the organisation's Cloud portal with the application's
//! private token.
//!
//! Wire contract: Alexandria Cloud's `POST /api/portal/schedule` (read, book,
//! alternatives, cancel) and `POST /api/portal/interview-agenda`. The token
//! travels only in the request body, to the Cloud origin the application was
//! made with, and never leaves this module.

pub mod calendar;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::domain::interview_booking::{
    AgendaItem, AgendaItemKind, InterviewAgenda, InterviewRoundLink, InterviewSchedule,
    ScheduleChange, ScheduleChangeOutcome, ScheduleChangeResult, ScheduleRound, ScheduleSlot,
    SlotState,
};
use crate::outbound::{self, Permit, Purpose};

const MAX_ROUNDS: usize = 20;
const MAX_SLOTS: usize = 50;
const MAX_ITEMS: usize = 12;
const MAX_TITLE_CHARS: usize = 120;
const MAX_NOTE_CHARS: usize = 1000;

/// What the portal needs to act for one application. Never serialised.
pub struct PortalKey {
    permit: Permit,
    pub application_id: String,
    pub cloud_origin: String,
    pub org_id: String,
    pub organisation: String,
    token: String,
}

impl std::fmt::Debug for PortalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalKey")
            .field("application_id", &self.application_id)
            .field("cloud_origin", &self.cloud_origin)
            .finish_non_exhaustive()
    }
}

/// The portal key of a submitted application kept on this device.
pub fn portal_key(conn: &Connection, application_id: &str) -> Result<PortalKey, String> {
    let permit = outbound::permit(conn, &Purpose::Opportunities)?;
    conn.query_row(
        "SELECT a.cloud_origin, a.org_id, a.organisation, t.token \
         FROM applications a JOIN application_tokens t ON t.application_id = a.id \
         WHERE a.id = ?1 AND a.state = 'submitted'",
        params![application_id],
        |row| {
            Ok(PortalKey {
                permit: permit.clone(),
                application_id: application_id.to_string(),
                cloud_origin: row.get(0)?,
                org_id: row.get(1)?,
                organisation: row.get(2)?,
                token: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "not_available: no submitted application on this device".to_string())
}

/// The submitted applications made with `cloud_origin`, newest first.
pub fn applications_at(conn: &Connection, cloud_origin: &str) -> Result<Vec<String>, String> {
    let origin = cloud_origin.trim_end_matches('/');
    let mut stmt = conn
        .prepare(
            "SELECT id FROM applications \
             WHERE rtrim(cloud_origin, '/') = ?1 AND state = 'submitted' \
             ORDER BY COALESCE(submitted_at, created_at) DESC",
        )
        .map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map(params![origin], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

// ── Wire ─────────────────────────────────────────────────────────────

fn text(value: Option<&Value>, max: usize) -> String {
    let raw = value.and_then(Value::as_str).unwrap_or_default().trim();
    if raw.chars().any(char::is_control) {
        return String::new();
    }
    raw.chars().take(max).collect()
}

fn uuid(value: Option<&Value>) -> Option<String> {
    let raw = value.and_then(Value::as_str)?;
    uuid::Uuid::parse_str(raw).ok().map(|id| id.to_string())
}

fn instant(value: Option<&Value>) -> Option<chrono::DateTime<chrono::Utc>> {
    let raw = value.and_then(Value::as_str)?;
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|t| t.with_timezone(&chrono::Utc))
}

fn rfc3339(t: chrono::DateTime<chrono::Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn minutes(value: Option<&Value>) -> Option<i32> {
    value
        .and_then(Value::as_i64)
        .and_then(|m| i32::try_from(m).ok())
        .filter(|m| (1..=24 * 60).contains(m))
}

/// The candidate's schedule read. Slots and rounds Cloud states badly are
/// left out rather than guessed.
pub fn schedule_from_wire(value: &Value, key: &PortalKey) -> InterviewSchedule {
    let rounds = value
        .get("rounds")
        .and_then(Value::as_array)
        .map(|rounds| {
            rounds
                .iter()
                .take(MAX_ROUNDS)
                .filter_map(round_from_wire)
                .collect()
        })
        .unwrap_or_default();
    InterviewSchedule {
        application_id: key.application_id.clone(),
        cloud_origin: key.cloud_origin.clone(),
        organisation: key.organisation.clone(),
        rounds,
    }
}

fn round_from_wire(round: &Value) -> Option<ScheduleRound> {
    let round_id = uuid(round.get("id"))?;
    let duration = minutes(round.get("durationMinutes"))?;
    let zone = text(round.get("zone"), 64);
    let booked = uuid(round.get("bookedSlotId"));
    let slots = round
        .get("slots")
        .and_then(Value::as_array)
        .map(|slots| {
            slots
                .iter()
                .take(MAX_SLOTS)
                .filter_map(|slot| {
                    let slot_id = uuid(slot.get("id"))?;
                    let starts = instant(slot.get("startsAt"))?;
                    let ends = starts + chrono::Duration::minutes(i64::from(duration));
                    Some(ScheduleSlot {
                        round_id: round_id.clone(),
                        state: if booked.as_deref() == Some(slot_id.as_str()) {
                            SlotState::Booked
                        } else {
                            SlotState::Offered
                        },
                        slot_id,
                        starts_at: rfc3339(starts),
                        ends_at: rfc3339(ends),
                        zone: zone.clone(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut slots = slots;
    slots.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    Some(ScheduleRound {
        revision: round.get("revision").and_then(Value::as_i64)?,
        title: text(round.get("title"), MAX_TITLE_CHARS),
        zone,
        duration_minutes: duration,
        status: text(round.get("status"), 32),
        slots,
        booked_slot_id: booked,
        interview_id: uuid(round.get("interviewId")),
        round_id,
    })
}

/// The candidate's agenda read: the items in order, then the candidate's
/// own question time. An item naming a skill the opening asks for carries
/// the level the panel probes.
pub fn agenda_from_wire(value: &Value, round_id: &str) -> Result<InterviewAgenda, String> {
    if uuid(value.get("roundId")).as_deref() != Some(round_id) {
        return Err("the agenda Cloud sent is for another round".into());
    }
    let total = minutes(value.get("durationMinutes")).unwrap_or(0);
    let candidate = value
        .get("candidateQuestionMinutes")
        .and_then(Value::as_i64)
        .and_then(|m| i32::try_from(m).ok())
        .filter(|m| *m > 0);
    let probes: Vec<(String, u8)> = value
        .get("skills")
        .and_then(Value::as_array)
        .map(|skills| {
            skills
                .iter()
                .filter_map(|s| {
                    let id = text(s.get("skillId"), 200);
                    let bloom = s.get("askedBloom").and_then(Value::as_u64)?;
                    (!id.is_empty()).then(|| (id, bloom.min(5) as u8))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut items: Vec<AgendaItem> = match candidate {
        None => Vec::new(),
        Some(_) => value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .take(MAX_ITEMS)
                    .filter_map(|item| {
                        let minutes = minutes(item.get("minutes"))?;
                        let skill_id =
                            Some(text(item.get("skillId"), 200)).filter(|id| !id.is_empty());
                        let probe_bloom = skill_id
                            .as_ref()
                            .and_then(|id| probes.iter().find(|(s, _)| s == id).map(|(_, b)| *b));
                        Some(AgendaItem {
                            title: text(item.get("title"), MAX_TITLE_CHARS),
                            minutes,
                            kind: if skill_id.is_some() {
                                AgendaItemKind::Criterion
                            } else {
                                AgendaItemKind::Other
                            },
                            skill_id,
                            probe_bloom,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    if let Some(minutes) = candidate {
        items.push(AgendaItem {
            title: String::new(),
            minutes,
            kind: AgendaItemKind::CandidateQuestions,
            skill_id: None,
            probe_bloom: None,
        });
    }
    Ok(InterviewAgenda {
        round_id: round_id.to_string(),
        total_minutes: total,
        candidate_minutes: candidate,
        items,
    })
}

// ── Portal ───────────────────────────────────────────────────────────

/// A portal answer: the status and its JSON body (`null` when unreadable).
async fn post(key: &PortalKey, path: &str, mut body: Value) -> Result<(u16, Value), String> {
    body["orgId"] = json!(key.org_id);
    body["token"] = json!(key.token);
    let client = crate::cloud::client(&key.permit)?;
    let response = client
        .post(format!("{}{path}", key.cloud_origin.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("unreachable: {e}"))?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("Cloud's answer is too large".into());
    }
    Ok((
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    ))
}

fn refusal(status: u16, body: &Value) -> String {
    if status == 404 || status == 410 {
        return "not_available: the application is closed or no longer held".into();
    }
    let said = body
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("no reason given");
    format!("refused: Cloud answered {status}: {said}")
}

pub async fn read_schedule(key: &PortalKey) -> Result<InterviewSchedule, String> {
    let (status, body) = post(key, "/api/portal/schedule", json!({ "action": "read" })).await?;
    if status != 200 {
        return Err(refusal(status, &body));
    }
    Ok(schedule_from_wire(&body, key))
}

pub async fn read_agenda(key: &PortalKey, round_id: &str) -> Result<InterviewAgenda, String> {
    let round = uuid::Uuid::parse_str(round_id).map_err(|_| "not a round id".to_string())?;
    let (status, body) = post(
        key,
        "/api/portal/interview-agenda",
        json!({ "roundId": round.to_string() }),
    )
    .await?;
    if status != 200 {
        return Err(refusal(status, &body));
    }
    agenda_from_wire(&body, &round.to_string())
}

/// The portal body for one change, without the key.
pub fn change_body(
    round_id: &str,
    expected_revision: i64,
    change: &ScheduleChange,
    request_key: uuid::Uuid,
) -> Result<Value, String> {
    let round = uuid::Uuid::parse_str(round_id).map_err(|_| "not a round id".to_string())?;
    let mut body = json!({
        "roundId": round.to_string(),
        "expectedRevision": expected_revision,
        "requestKey": request_key.to_string(),
    });
    match change {
        ScheduleChange::Book { slot_id } => {
            let slot = uuid::Uuid::parse_str(slot_id).map_err(|_| "not a slot id".to_string())?;
            body["action"] = json!("book");
            body["slotId"] = json!(slot.to_string());
        }
        ScheduleChange::Alternatives { note } => {
            let note = note.trim();
            if note.chars().count() > MAX_NOTE_CHARS {
                return Err(format!("a note has at most {MAX_NOTE_CHARS} characters"));
            }
            body["action"] = json!("alternatives");
            body["note"] = json!(note);
        }
        ScheduleChange::Cancel => body["action"] = json!("cancel"),
    }
    Ok(body)
}

/// A change's answer: done with the round's new revision, or a conflict the
/// candidate resolves by reading the schedule again.
pub fn change_result(status: u16, body: &Value) -> Result<ScheduleChangeResult, String> {
    match status {
        200 => Ok(ScheduleChangeResult {
            outcome: ScheduleChangeOutcome::Done,
            revision: body.get("revision").and_then(Value::as_i64),
        }),
        409 => match body.get("code").and_then(Value::as_str) {
            Some("slot_unavailable") => Ok(ScheduleChangeResult {
                outcome: ScheduleChangeOutcome::SlotUnavailable,
                revision: None,
            }),
            Some("revision_conflict") => Ok(ScheduleChangeResult {
                outcome: ScheduleChangeOutcome::Changed,
                revision: body.get("currentRevision").and_then(Value::as_i64),
            }),
            _ => Err(refusal(status, body)),
        },
        _ => Err(refusal(status, body)),
    }
}

pub async fn change_schedule(
    key: &PortalKey,
    round_id: &str,
    expected_revision: i64,
    change: &ScheduleChange,
) -> Result<ScheduleChangeResult, String> {
    let body = change_body(round_id, expected_revision, change, uuid::Uuid::new_v4())?;
    let (status, reply) = post(key, "/api/portal/schedule", body).await?;
    change_result(status, &reply)
}

/// The round among `schedules` whose call is `interview_id`.
pub fn round_for_interview(
    schedules: &[InterviewSchedule],
    interview_id: &str,
) -> Option<InterviewRoundLink> {
    let wanted = uuid::Uuid::parse_str(interview_id).ok()?.to_string();
    schedules.iter().find_map(|schedule| {
        schedule
            .rounds
            .iter()
            .find(|round| round.interview_id.as_deref() == Some(wanted.as_str()))
            .map(|round| InterviewRoundLink {
                application_id: schedule.application_id.clone(),
                round_id: round.round_id.clone(),
            })
    })
}

#[cfg(test)]
mod tests;
