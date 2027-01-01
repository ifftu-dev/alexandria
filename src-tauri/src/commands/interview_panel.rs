// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sitting on an organisation's interview panel, from inside Alexandria.
//!
//! An organisation schedules the interview in Alexandria Cloud and gives each
//! panelist a join link. Opening it here makes an ordinary local interview
//! session — the same consent gate, attributed transcript, criteria coverage,
//! follow-up suggestions, private notes and review the interview assistant
//! already has — linked to the Cloud interview. The call itself runs on a
//! tutoring room: the first panelist in creates it and hands Cloud the ticket,
//! everyone else (the candidate included) joins it.
//!
//! What goes back to the organisation is the scorecard the panelist chooses to
//! submit from the review. The transcript and notes stay on this device.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::interview::{
    create_interview_impl, CreateInterviewParticipant, CreateInterviewRequest, InterviewBundle,
};
use crate::clock::now_rfc3339;
use crate::db::executor::DatabaseWorkload;
use crate::interview_panel::{panel_request, parse_panel_link, PanelLink};
use crate::outbound::{self, Permit, Purpose};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelMember {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelCandidate {
    pub did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did_document: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelRoom {
    pub ticket: Option<String>,
    pub opened_at: Option<String>,
    pub opening_id: Option<String>,
    pub event_id: Option<String>,
    pub expires_at: Option<String>,
    pub live: bool,
}

/// The interview as Cloud shows it to one panelist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelInterview {
    pub interview_id: String,
    pub organization: String,
    pub org_domain: Option<String>,
    pub role_label: String,
    pub status: String,
    pub chosen_slot: Option<i64>,
    pub candidate: PanelCandidate,
    pub criteria: Vec<String>,
    pub me: PanelMember,
    pub panel: Vec<PanelMember>,
    pub room: PanelRoom,
    #[serde(default)]
    pub candidate_evidence: Vec<Value>,
    /// Whether the organisation asked the candidate to run the integrity
    /// check, and each result the candidate's app sent. Passed through as
    /// Cloud shows it.
    #[serde(default)]
    pub integrity: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelSession {
    /// The local interview session this panel seat is attached to.
    pub session_id: String,
    pub interview: PanelInterview,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    pub criterion: String,
    /// 1–4, or none when the panelist did not score it.
    pub rating: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoredCriterion {
    pub criterion: String,
    pub rating: Option<u8>,
    pub coverage: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScorecardBody {
    pub ratings: Vec<ScoredCriterion>,
    pub recommendation: String,
    pub notes: String,
}

/// A receipt for the scorecard accepted by the organisation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentScorecard {
    #[serde(flatten)]
    pub body: ScorecardBody,
    pub sent_at: String,
}

/// Local panel-seat metadata returned with an interview session when the
/// session is linked to an organisation's panel in Cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewPanelSeat {
    pub organization: String,
    pub sent_scorecard: Option<SentScorecard>,
}

/// Panel-seat metadata stored on the local interview session, if this session
/// is linked to an organisation's panel.
pub(crate) fn panel_seat(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<InterviewPanelSeat>, String> {
    let row = conn
        .query_row(
            "SELECT cloud_org, sent_scorecard_json, sent_scorecard_at
               FROM interview_sessions WHERE id = ?1 AND cloud_interview_id IS NOT NULL",
            params![session_id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((cloud_org, sent_json, sent_at)) = row else {
        return Ok(None);
    };
    let sent_scorecard = match (sent_json, sent_at) {
        (Some(json), Some(sent_at)) => Some(SentScorecard {
            body: serde_json::from_str(&json).map_err(|e| e.to_string())?,
            sent_at,
        }),
        _ => None,
    };
    Ok(Some(InterviewPanelSeat {
        organization: cloud_org.unwrap_or_default(),
        sent_scorecard,
    }))
}

/// A panel seat held on this device, as the candidate's Interviews page lists
/// it: enough to name it and open its lobby, read from the local session
/// without contacting Cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldPanelSeat {
    pub session_id: String,
    pub organization: String,
    pub title: String,
    pub status: String,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub scorecard_sent_at: Option<String>,
}

/// Every unexpired local session that carries a panel link, newest first.
pub(crate) fn held_seats(conn: &Connection) -> Result<Vec<HeldPanelSeat>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, cloud_org, title, status, created_at, ended_at, sent_scorecard_at
               FROM interview_sessions
              WHERE cloud_interview_id IS NOT NULL
                AND julianday(expires_at) > julianday('now')
              ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(HeldPanelSeat {
                session_id: r.get(0)?,
                organization: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                title: r.get(2)?,
                status: r.get(3)?,
                created_at: r.get(4)?,
                ended_at: r.get(5)?,
                scorecard_sent_at: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// The panel seats held on this device, for the candidate's Interviews page.
#[tauri::command]
pub async fn interview_panel_seats(
    state: State<'_, AppState>,
) -> Result<Vec<HeldPanelSeat>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.seats",
            move |db| held_seats(db.conn()),
        )
        .await
}

async fn fetch(permit: &Permit, link: &PanelLink) -> Result<PanelInterview, String> {
    let value = panel_request(permit, link, reqwest::Method::GET, "", None).await?;
    let interview: PanelInterview = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if interview.interview_id != link.interview_id || interview.me.id != link.panelist_id {
        return Err("Cloud answered for a different interview".into());
    }
    Ok(interview)
}

fn stored_link(conn: &Connection, session_id: &str) -> Result<PanelLink, String> {
    conn.query_row(
        "SELECT cloud_url, cloud_interview_id, cloud_panelist_id, cloud_panel_token
           FROM interview_sessions WHERE id = ?1",
        params![session_id],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| e.to_string())?
    .and_then(|row| match row {
        (Some(cloud), Some(interview_id), Some(panelist_id), Some(token)) => Some(PanelLink {
            cloud,
            interview_id,
            panelist_id,
            token,
        }),
        _ => None,
    })
    .ok_or_else(|| "this interview is not linked to an organisation's panel".to_string())
}

/// The local session for this panel seat, creating it the first time.
pub fn attach_session(
    conn: &Connection,
    link: &PanelLink,
    interview: &PanelInterview,
    now: &str,
) -> Result<String, String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM interview_sessions WHERE cloud_interview_id = ?1 AND cloud_panelist_id = ?2",
            params![link.interview_id, link.panelist_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(id) = existing {
        // A link reopened later may carry a fresh token after a reissue.
        conn.execute(
            "UPDATE interview_sessions SET cloud_panel_token = ?2, cloud_url = ?3 WHERE id = ?1",
            params![id, link.token, link.cloud],
        )
        .map_err(|e| e.to_string())?;
        return Ok(id);
    }

    let candidate = interview
        .candidate
        .display_name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Candidate".to_string());
    let mut participants = vec![CreateInterviewParticipant {
        display_name: interview.me.name.clone(),
        role: "interviewer".into(),
        peer_id: None,
        member_id: Some(interview.me.id.clone()),
        this_device: true,
    }];
    participants.extend(
        interview
            .panel
            .iter()
            .filter(|p| p.id != interview.me.id)
            .map(|p| CreateInterviewParticipant {
                display_name: p.name.clone(),
                role: "interviewer".into(),
                peer_id: None,
                member_id: Some(p.id.clone()),
                this_device: false,
            }),
    );
    participants.push(CreateInterviewParticipant {
        display_name: candidate.clone(),
        role: "candidate".into(),
        peer_id: None,
        member_id: None,
        this_device: false,
    });
    let bundle: InterviewBundle = create_interview_impl(
        conn,
        &CreateInterviewRequest {
            title: format!("{} · {candidate}", interview.role_label),
            objective: Some(format!("{} interview", interview.organization)),
            role_assessment_id: None,
            tutoring_session_id: None,
            duration_minutes: 45,
            retention_days: 30,
            record_audio: false,
            record_video: false,
            // Integrity monitoring belongs on the candidate's device, not a
            // panelist's; the panel seat never starts it.
            sentinel_enabled: false,
            participants,
            criteria: interview.criteria.iter().cloned().map(Into::into).collect(),
        },
        now,
    )?;
    conn.execute(
        "UPDATE interview_sessions
            SET cloud_url = ?2, cloud_interview_id = ?3, cloud_panelist_id = ?4,
                cloud_panel_token = ?5, cloud_org = ?6
          WHERE id = ?1",
        params![
            bundle.session.id,
            link.cloud,
            link.interview_id,
            link.panelist_id,
            link.token,
            interview.organization,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(bundle.session.id)
}

/// Coverage per criterion label, from the local session.
fn coverage(conn: &Connection, session_id: &str) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT label, status FROM interview_criteria WHERE session_id = ?1 ORDER BY position",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// The scorecard body Cloud expects, built from the local coverage and the
/// panelist's ratings.
pub fn scorecard_body(
    coverage: &[(String, String)],
    ratings: &[Rating],
    recommendation: &str,
    notes: &str,
) -> Result<Value, String> {
    if !matches!(recommendation, "strong_yes" | "yes" | "no" | "strong_no") {
        return Err("choose a recommendation".into());
    }
    if notes.chars().count() > 4000 {
        return Err("notes are limited to 4000 characters".into());
    }
    let mut out = Vec::new();
    for (label, status) in coverage {
        let rating = ratings
            .iter()
            .find(|r| &r.criterion == label)
            .and_then(|r| r.rating);
        if rating.is_some_and(|r| !(1..=4).contains(&r)) {
            return Err("ratings run from 1 to 4".into());
        }
        out.push(serde_json::json!({
            "criterion": label,
            "rating": rating,
            "coverage": status,
        }));
    }
    Ok(serde_json::json!({
        "ratings": out,
        "recommendation": recommendation,
        "notes": notes.trim(),
    }))
}

async fn link_for(state: &State<'_, AppState>, session_id: &str) -> Result<PanelLink, String> {
    let id = session_id.to_string();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.link",
            move |db| stored_link(db.conn(), &id),
        )
        .await
}

/// What a join link names, read without contacting its server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelLinkCheck {
    /// The host (and port, when one is given) opening the link would contact.
    pub host: String,
    /// The local session already attached to this seat on this server.
    pub session_id: Option<String>,
}

/// The host a link's server is reached at, and any local session for the
/// same seat on the same server.
pub fn check_link(conn: &Connection, link: &PanelLink) -> Result<PanelLinkCheck, String> {
    let url = reqwest::Url::parse(&link.cloud).map_err(|_| "not an interview link".to_string())?;
    let host = url
        .host_str()
        .ok_or_else(|| "not an interview link".to_string())?;
    let host = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    let session_id = conn
        .query_row(
            "SELECT id FROM interview_sessions
              WHERE cloud_interview_id = ?1 AND cloud_panelist_id = ?2 AND cloud_url = ?3",
            params![link.interview_id, link.panelist_id, link.cloud],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(PanelLinkCheck { host, session_id })
}

/// Read a join link without contacting its server: the host it names and
/// whether this device already holds that panel seat. The deep-link handler
/// asks before opening a link whose seat is not here yet.
#[tauri::command]
pub async fn interview_panel_check_link(
    state: State<'_, AppState>,
    link: String,
) -> Result<PanelLinkCheck, String> {
    let link = parse_panel_link(&link)?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.check_link",
            move |db| check_link(db.conn(), &link),
        )
        .await
}

/// Open a panelist's join link: fetch the interview and attach a local session.
#[tauri::command]
pub async fn interview_panel_open(
    state: State<'_, AppState>,
    link: String,
) -> Result<PanelSession, String> {
    let link = parse_panel_link(&link)?;
    let permit = outbound::permit_for(&state, Purpose::Account).await?;
    let interview = fetch(&permit, &link).await?;
    let (stored, panel) = (link.clone(), interview.clone());
    let session_id = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.open",
            move |db| attach_session(db.conn(), &stored, &panel, &now_rfc3339()),
        )
        .await?;
    Ok(PanelSession {
        session_id,
        interview,
    })
}

/// The panel interview behind a local session, fresh from Cloud.
#[tauri::command]
pub async fn interview_panel_status(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<PanelInterview, String> {
    let permit = outbound::permit_for(&state, Purpose::Account).await?;
    fetch(&permit, &link_for(&state, &session_id).await?).await
}

/// Hand Cloud the room ticket so the rest of the panel and the candidate can join.
#[tauri::command]
pub async fn interview_panel_set_room(
    state: State<'_, AppState>,
    session_id: String,
    ticket: String,
    room_session_id: String,
    opening_id: Option<String>,
    previous_opening_id: Option<String>,
) -> Result<PanelInterview, String> {
    if ticket.trim().is_empty() || ticket.len() > 4096 {
        return Err("not a room ticket".into());
    }
    for id in [&opening_id, &previous_opening_id].into_iter().flatten() {
        let parsed = uuid::Uuid::parse_str(id).map_err(|_| "invalid opening ID")?;
        if parsed.is_nil() || parsed.to_string() != *id {
            return Err("invalid opening ID".into());
        }
    }
    let permit = outbound::permit_for(&state, Purpose::Account).await?;
    let link = link_for(&state, &session_id).await?;
    let room_id = room_session_id.clone();
    let interview_id = session_id.clone();
    state.db_executor.execute(DatabaseWorkload::Instructor, state.profile_lease(), "interview.panel.runtime", move |db| {
        let matches: bool = db.conn().query_row("SELECT EXISTS(SELECT 1 FROM tutoring_sessions WHERE id=?1 AND context_id=?2 AND kind='interview_panel' AND status='active')", params![room_id, interview_id], |row| row.get(0)).map_err(|e| e.to_string())?;
        if matches { Ok(()) } else { Err("this runtime does not belong to the panel seat".into()) }
    }).await?;
    let endpoint = state
        .content_node
        .endpoint()
        .await
        .ok_or("room transport is unavailable")?;
    let node = endpoint.id();
    let value = state
        .tutoring
        .attach_panel_presence(
            &room_session_id,
            permit.clone(),
            link.clone(),
            crate::tutoring::panel_presence::Publication {
                ticket,
                opening_id,
                previous_opening_id,
            },
            state.profile_lease(),
            endpoint,
        )
        .await?;
    let panel: PanelInterview = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if panel.interview_id != link.interview_id || panel.me.id != link.panelist_id {
        return Err("Cloud answered for a different interview".into());
    }
    use crate::tutoring::interview_consent::{commitment, PanelReceipt, SeatAuthority};
    let opening = panel
        .room
        .opening_id
        .as_deref()
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .ok_or("missing room opening")?;
    let digest = commitment(opening, node.as_bytes());
    let receipt: PanelReceipt = serde_json::from_value(
        panel_request(
            &permit,
            &link,
            reqwest::Method::POST,
            &format!("/room/{opening}/seat"),
            Some(&serde_json::json!({"commitment":hex::encode(digest)})),
        )
        .await?,
    )
    .map_err(|e| e.to_string())?;
    if receipt.opening != opening || receipt.member.to_string() != panel.me.id {
        return Err("the panel seat changed during admission".into());
    }
    let key: [u8; 32] = hex::decode(receipt.verifier)
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "invalid opening key")?;
    let candidate_did = crate::crypto::did::Did(panel.candidate.did.clone());
    let candidate_doc = panel.candidate.did_document.clone();
    let candidate_key = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.candidate-key",
            move |db| {
                crate::crypto::did::resolve_ed25519_with_doc(
                    db.conn(),
                    &candidate_did,
                    candidate_doc.as_deref(),
                )
                .map_err(|e| e.to_string())
            },
        )
        .await?;
    let authority = SeatAuthority {
        opening,
        member: receipt.member,
        panel_key: ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|e| e.to_string())?,
        candidate_key,
        panel_receipt: hex::decode(receipt.signature).map_err(|e| e.to_string())?,
    };
    let runtime = room_session_id.clone();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "interview.panel.consent-opening",
            move |db| {
                crate::interview_choices::bind_consent_opening(
                    db.conn(),
                    &session_id,
                    &runtime,
                    opening,
                )
            },
        )
        .await?;
    state
        .tutoring
        .set_seat_authority(&room_session_id, authority)
        .await?;
    Ok(panel)
}

/// Prepare the panel link and validated scorecard payload from the local session.
fn prepare_scorecard(
    conn: &Connection,
    session_id: &str,
    ratings: &[Rating],
    recommendation: &str,
    notes: &str,
) -> Result<(PanelLink, Value), String> {
    let link = stored_link(conn, session_id)?;
    let covered = coverage(conn, session_id)?;
    let body = scorecard_body(&covered, ratings, recommendation, notes)?;
    Ok((link, body))
}

/// Persist the last scorecard accepted by Cloud against this panel seat's
/// local session.
fn record_sent_scorecard(
    conn: &Connection,
    session_id: &str,
    body: &Value,
    sent_at: &str,
) -> Result<SentScorecard, String> {
    let sent = SentScorecard {
        body: serde_json::from_value(body.clone()).map_err(|e| e.to_string())?,
        sent_at: sent_at.to_owned(),
    };
    let encoded = serde_json::to_string(body).map_err(|e| e.to_string())?;
    let updated = conn
        .execute(
            "UPDATE interview_sessions
                SET sent_scorecard_json = ?2, sent_scorecard_at = ?3
              WHERE id = ?1 AND cloud_interview_id IS NOT NULL",
            params![session_id, encoded, sent_at],
        )
        .map_err(|e| e.to_string())?;
    if updated == 0 {
        return Err("this interview is not linked to an organisation's panel".into());
    }
    Ok(sent)
}

/// Deliver a prepared scorecard to Cloud and record it locally only after
/// Cloud accepts it.
async fn deliver_scorecard<P, R, RFut>(
    permit: &Permit,
    prepare: P,
    record: R,
) -> Result<SentScorecard, String>
where
    P: std::future::Future<Output = Result<(PanelLink, Value), String>>,
    R: FnOnce(Value) -> RFut,
    RFut: std::future::Future<Output = Result<SentScorecard, String>>,
{
    let (link, body) = prepare.await?;
    panel_request(
        permit,
        &link,
        reqwest::Method::POST,
        "/scorecard",
        Some(&body),
    )
    .await?;
    record(body).await
}

/// Send this panelist's scorecard to the organisation.
#[tauri::command]
pub async fn interview_panel_scorecard(
    state: State<'_, AppState>,
    session_id: String,
    ratings: Vec<Rating>,
    recommendation: String,
    notes: String,
) -> Result<SentScorecard, String> {
    let state_ref = &state;
    let prepare_id = session_id.clone();
    let record_id = session_id;
    let permit = outbound::permit_for(&state, Purpose::Account).await?;
    deliver_scorecard(
        &permit,
        async move {
            state_ref
                .db_executor
                .execute(
                    DatabaseWorkload::Instructor,
                    state_ref.profile_lease(),
                    "interview.panel.prepare_scorecard",
                    move |db| {
                        prepare_scorecard(db.conn(), &prepare_id, &ratings, &recommendation, &notes)
                    },
                )
                .await
        },
        move |body| async move {
            state_ref
                .db_executor
                .execute(
                    DatabaseWorkload::Instructor,
                    state_ref.profile_lease(),
                    "interview.panel.record_scorecard",
                    move |db| record_sent_scorecard(db.conn(), &record_id, &body, &now_rfc3339()),
                )
                .await
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    const TOKEN: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";
    const ID: &str = "6f1b2640-0000-4000-8000-000000000001";
    const PID: &str = "6f1b2640-0000-4000-8000-000000000002";

    fn link(cloud: &str) -> String {
        format!(
            "alexandria://interview/join?cloud={}&id={ID}&panelist={PID}&token={TOKEN}",
            urlencoding(cloud)
        )
    }

    fn urlencoding(s: &str) -> String {
        s.replace(':', "%3A").replace('/', "%2F")
    }

    fn interview() -> PanelInterview {
        PanelInterview {
            interview_id: ID.into(),
            organization: "IFFTU".into(),
            org_domain: Some("alexandria.ifftu.dev".into()),
            role_label: "Engineering Manager".into(),
            status: "accepted".into(),
            chosen_slot: Some(1_790_000_000),
            candidate: PanelCandidate {
                did_document: None,
                did: "did:key:z6Mk".into(),
                display_name: Some("Demo Learner".into()),
            },
            criteria: vec!["Communication".into(), "Technical depth".into()],
            me: PanelMember {
                id: PID.into(),
                name: "Asha".into(),
            },
            panel: vec![
                PanelMember {
                    id: PID.into(),
                    name: "Asha".into(),
                },
                PanelMember {
                    id: "6f1b2640-0000-4000-8000-000000000003".into(),
                    name: "Ben".into(),
                },
            ],
            room: PanelRoom {
                ticket: None,
                opened_at: None,
                opening_id: None,
                event_id: None,
                expires_at: None,
                live: false,
            },
            candidate_evidence: Vec::new(),
            integrity: None,
        }
    }

    #[test]
    fn join_links_are_parsed_and_held_to_https() {
        let parsed = parse_panel_link(&link("https://cloud.example")).unwrap();
        assert_eq!(parsed.cloud, "https://cloud.example");
        assert_eq!(parsed.interview_id, ID);
        assert_eq!(parsed.token, TOKEN);
        assert!(parse_panel_link(&link("http://127.0.0.1:8787")).is_ok());
        assert!(parse_panel_link(&link("http://cloud.example")).is_err());
        assert!(parse_panel_link("alexandria://course/x").is_err());
        assert!(parse_panel_link(&link("https://cloud.example").replace(TOKEN, "short")).is_err());
        assert!(
            parse_panel_link(&link("https://cloud.example").replace(ID, "not-a-uuid")).is_err()
        );
    }

    #[test]
    fn opening_a_link_twice_reuses_the_same_session() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let parsed = parse_panel_link(&link("https://cloud.example")).unwrap();
        let first =
            attach_session(db.conn(), &parsed, &interview(), "2026-10-12T00:00:00Z").unwrap();
        let again =
            attach_session(db.conn(), &parsed, &interview(), "2026-10-12T00:05:00Z").unwrap();
        assert_eq!(first, again);
        let bundle = super::super::interview::get_interview_impl(db.conn(), &first)
            .unwrap()
            .unwrap();
        assert_eq!(bundle.criteria.len(), 2);
        // Me, the other panelist, and the candidate.
        assert_eq!(bundle.participants.len(), 3);
        assert!(!bundle.session.sentinel_enabled);
        assert_eq!(stored_link(db.conn(), &first).unwrap(), parsed);
    }

    #[test]
    fn a_link_check_names_the_host_and_finds_only_the_same_seat() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let parsed = parse_panel_link(&link("https://cloud.example:8443")).unwrap();
        let fresh = check_link(db.conn(), &parsed).unwrap();
        assert_eq!(fresh.host, "cloud.example:8443");
        assert_eq!(fresh.session_id, None);

        let id = attach_session(db.conn(), &parsed, &interview(), "2026-10-12T00:00:00Z").unwrap();
        assert_eq!(check_link(db.conn(), &parsed).unwrap().session_id, Some(id));

        // The same seat named on another server is not the session this
        // device already opened.
        let other = parse_panel_link(&link("https://other.example")).unwrap();
        let elsewhere = check_link(db.conn(), &other).unwrap();
        assert_eq!(elsewhere.host, "other.example");
        assert_eq!(elsewhere.session_id, None);
    }

    /// A stand-in for Cloud's panel API: answers each request with the next
    /// status in `statuses` and hands back the bodies it was sent.
    async fn cloud_stub(
        statuses: Vec<u16>,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<Value>) {
        use bytes::Bytes;
        use http_body_util::{BodyExt, Full};
        use hyper::{body::Incoming, service::service_fn, Request, Response};
        use hyper_util::rt::TokioIo;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (send, receive) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for status in statuses {
                let (stream, _) = listener.accept().await.unwrap();
                let handler = service_fn(|request: Request<Incoming>| async {
                    let body = request.into_body().collect().await?.to_bytes();
                    let _ = send.send(serde_json::from_slice(&body).unwrap());
                    let response = Response::builder()
                        .status(status)
                        .body(Full::new(Bytes::from_static(br#"{"ok":true}"#)))
                        .unwrap();
                    Ok::<_, hyper::Error>(response)
                });
                hyper::server::conn::http1::Builder::new()
                    .keep_alive(false)
                    .serve_connection(TokioIo::new(stream), handler)
                    .await
                    .unwrap();
            }
        });
        (origin, receive)
    }

    async fn send(
        db: &Database,
        session_id: &str,
        rating: Option<u8>,
        recommendation: &str,
        notes: &str,
        sent_at: &str,
    ) -> Result<SentScorecard, String> {
        let ratings = vec![Rating {
            criterion: "Communication".into(),
            rating,
        }];
        deliver_scorecard(
            &Permit::for_test(),
            async { prepare_scorecard(db.conn(), session_id, &ratings, recommendation, notes) },
            |body| async move { record_sent_scorecard(db.conn(), session_id, &body, sent_at) },
        )
        .await
    }

    fn seat(db: &Database, id: &str) -> InterviewPanelSeat {
        super::super::interview::get_interview_impl(db.conn(), id)
            .unwrap()
            .unwrap()
            .panel_seat
            .expect("a panel seat")
    }

    #[tokio::test]
    async fn a_sent_scorecard_is_stored_with_its_time_and_returned_with_the_session() {
        let (cloud, mut received) = cloud_stub(vec![200, 200, 500]).await;
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let parsed = parse_panel_link(&link(&cloud)).unwrap();
        let id = attach_session(db.conn(), &parsed, &interview(), "2026-12-05T13:00:00Z").unwrap();

        let fresh = seat(&db, &id);
        assert_eq!(fresh.organization, "IFFTU");
        assert_eq!(fresh.sent_scorecard, None);

        let first = send(&db, &id, Some(4), "yes", " Clear. ", "2026-12-05T14:02:00Z")
            .await
            .unwrap();
        assert_eq!(first.sent_at, "2026-12-05T14:02:00Z");
        let posted = received.recv().await.unwrap();
        assert_eq!(posted["recommendation"], "yes");
        let stored = seat(&db, &id).sent_scorecard.expect("stored after a send");
        assert_eq!(stored, first);
        assert_eq!(
            serde_json::to_value(&stored.body.ratings).unwrap(),
            posted["ratings"]
        );
        assert_eq!(stored.body.recommendation, "yes");
        assert_eq!(stored.body.notes, "Clear.");
        assert_eq!(
            stored.body.ratings,
            vec![
                ScoredCriterion {
                    coverage: "not_covered".into(),
                    criterion: "Communication".into(),
                    rating: Some(4)
                },
                ScoredCriterion {
                    coverage: "not_covered".into(),
                    criterion: "Technical depth".into(),
                    rating: None
                },
            ]
        );

        // Sending again replaces the stored scorecard.
        let second = send(&db, &id, None, "strong_no", "", "2026-12-05T14:30:00Z")
            .await
            .unwrap();
        assert_eq!(
            received.recv().await.unwrap()["recommendation"],
            "strong_no"
        );
        assert_eq!(seat(&db, &id).sent_scorecard, Some(second.clone()));
        assert_eq!(second.body.ratings[0].rating, None);

        // A send Cloud refuses stores nothing: the last scorecard that
        // arrived stays the one shown.
        assert!(send(&db, &id, Some(1), "no", "", "2026-12-05T15:00:00Z")
            .await
            .is_err());
        assert_eq!(seat(&db, &id).sent_scorecard, Some(second));
    }

    #[tokio::test]
    async fn a_failed_first_send_stores_nothing() {
        let (cloud, _received) = cloud_stub(vec![503]).await;
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let parsed = parse_panel_link(&link(&cloud)).unwrap();
        let id = attach_session(db.conn(), &parsed, &interview(), "2026-12-05T13:00:00Z").unwrap();
        assert!(send(&db, &id, Some(3), "yes", "", "2026-12-05T14:02:00Z")
            .await
            .is_err());
        assert_eq!(seat(&db, &id).sent_scorecard, None);
    }

    #[test]
    fn held_panel_seats_are_listed_with_their_organisation_and_own_interviews_are_not() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        create_interview_impl(
            db.conn(),
            &CreateInterviewRequest {
                title: "Own".into(),
                objective: None,
                role_assessment_id: None,
                tutoring_session_id: None,
                duration_minutes: 30,
                retention_days: 30,
                record_audio: false,
                record_video: false,
                sentinel_enabled: false,
                participants: vec![
                    CreateInterviewParticipant {
                        display_name: "Me".into(),
                        role: "interviewer".into(),
                        peer_id: None,
                        member_id: None,
                        this_device: false,
                    },
                    CreateInterviewParticipant {
                        display_name: "Candidate".into(),
                        role: "candidate".into(),
                        peer_id: None,
                        member_id: None,
                        this_device: false,
                    },
                ],
                criteria: vec!["Communication".to_string().into()],
            },
            &now_rfc3339(),
        )
        .unwrap();
        let parsed = parse_panel_link(&link("https://cloud.example")).unwrap();
        // Opened now, so the seat has not expired whenever the test runs.
        let opened = now_rfc3339();
        let id = attach_session(db.conn(), &parsed, &interview(), &opened).unwrap();
        record_sent_scorecard(
            db.conn(),
            &id,
            &serde_json::json!({"ratings": [], "recommendation": "yes", "notes": ""}),
            "2026-12-05T14:02:00Z",
        )
        .unwrap();

        let seats = held_seats(db.conn()).unwrap();
        assert_eq!(
            seats,
            vec![HeldPanelSeat {
                session_id: id,
                organization: "IFFTU".into(),
                title: "Engineering Manager · Demo Learner".into(),
                status: "draft".into(),
                created_at: opened,
                ended_at: None,
                scorecard_sent_at: Some("2026-12-05T14:02:00Z".into()),
            }]
        );
    }

    #[test]
    fn an_own_interview_has_no_panel_seat() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let bundle = create_interview_impl(
            db.conn(),
            &CreateInterviewRequest {
                title: "Own".into(),
                objective: None,
                role_assessment_id: None,
                tutoring_session_id: None,
                duration_minutes: 30,
                retention_days: 30,
                record_audio: false,
                record_video: false,
                sentinel_enabled: false,
                participants: vec![
                    CreateInterviewParticipant {
                        display_name: "Me".into(),
                        role: "interviewer".into(),
                        peer_id: None,
                        member_id: None,
                        this_device: false,
                    },
                    CreateInterviewParticipant {
                        display_name: "Candidate".into(),
                        role: "candidate".into(),
                        peer_id: None,
                        member_id: None,
                        this_device: false,
                    },
                ],
                criteria: vec!["Communication".to_string().into()],
            },
            "2026-12-05T13:00:00Z",
        )
        .unwrap();
        assert!(bundle.panel_seat.is_none());
        assert!(record_sent_scorecard(
            db.conn(),
            &bundle.session.id,
            &serde_json::json!({"ratings": [], "recommendation": "yes", "notes": ""}),
            "2026-12-05T14:02:00Z"
        )
        .is_err());
    }

    #[test]
    fn a_scorecard_carries_local_coverage_and_checks_its_fields() {
        let coverage = vec![
            ("Communication".to_string(), "covered".to_string()),
            ("Technical depth".to_string(), "partial".to_string()),
        ];
        let ratings = vec![Rating {
            criterion: "Communication".into(),
            rating: Some(4),
        }];
        let body = scorecard_body(&coverage, &ratings, "yes", " Clear. ").unwrap();
        assert_eq!(body["ratings"][0]["rating"], 4);
        assert_eq!(body["ratings"][1]["rating"], Value::Null);
        assert_eq!(body["ratings"][1]["coverage"], "partial");
        assert_eq!(body["notes"], "Clear.");
        assert!(scorecard_body(&coverage, &ratings, "maybe", "").is_err());
        let wild = vec![Rating {
            criterion: "Communication".into(),
            rating: Some(9),
        }];
        assert!(scorecard_body(&coverage, &wild, "yes", "").is_err());
    }
}
