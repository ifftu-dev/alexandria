//! Participant choices stored on the interviewing device.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterviewParticipant {
    pub id: String,
    pub session_id: String,
    pub peer_id: Option<String>,
    pub display_name: String,
    pub role: String,
    pub pseudonym: String,
    pub consent_transcription: bool,
    pub consent_audio_recording: bool,
    pub consent_video_recording: bool,
    pub consent_sentinel: bool,
    pub consent_camera: bool,
    /// Voice checks in the participant's integrity check.
    pub consent_voice: bool,
    pub consented_at: Option<String>,
    pub revoked_at: Option<String>,
    /// Where the recorded choices were given: `own_device` or `hand_over`
    /// (on the interviewer's device, for someone with no device in the
    /// call). `None` until they answer.
    pub consent_source: Option<String>,
    /// The organisation's id for a panel member, shared by every device on
    /// the panel; `None` for the candidate and in a local interview.
    pub member_id: Option<String>,
    /// The participant this device answers for itself.
    pub this_device: bool,
}

#[derive(Debug, Deserialize)]
pub struct InterviewConsentRequest {
    pub consent_transcription: bool,
    pub consent_audio_recording: bool,
    pub consent_video_recording: bool,
    pub consent_sentinel: bool,
    pub consent_camera: bool,
    #[serde(default)]
    pub consent_voice: bool,
}

const PARTICIPANT_COLUMNS: &str = "id, session_id, peer_id, display_name, role, pseudonym,
     consent_transcription, consent_audio_recording, consent_video_recording,
     consent_sentinel, consent_camera, consent_voice, consented_at, revoked_at,
     consent_source, member_id, this_device";

fn map_participant(row: &Row<'_>) -> rusqlite::Result<InterviewParticipant> {
    Ok(InterviewParticipant {
        id: row.get(0)?,
        session_id: row.get(1)?,
        peer_id: row.get(2)?,
        display_name: row.get(3)?,
        role: row.get(4)?,
        pseudonym: row.get(5)?,
        consent_transcription: row.get(6)?,
        consent_audio_recording: row.get(7)?,
        consent_video_recording: row.get(8)?,
        consent_sentinel: row.get(9)?,
        consent_camera: row.get(10)?,
        consent_voice: row.get(11)?,
        consented_at: row.get(12)?,
        revoked_at: row.get(13)?,
        consent_source: row.get(14)?,
        member_id: row.get(15)?,
        this_device: row.get(16)?,
    })
}

pub(crate) fn participant(conn: &Connection, id: &str) -> Result<InterviewParticipant, String> {
    conn.query_row(
        &format!("SELECT {PARTICIPANT_COLUMNS} FROM interview_participants WHERE id = ?1"),
        params![id],
        map_participant,
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "interview participant not found".into())
}

pub(crate) fn list_participants(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<InterviewParticipant>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {PARTICIPANT_COLUMNS} FROM interview_participants
             WHERE session_id = ?1 ORDER BY created_at, id"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![session_id], map_participant)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// Record the choices a participant's own device announced in the call.
///
/// The room receiver has checked the seat proof and node signature before
/// this write. Keep that binding for subsequent choices in the opening.
/// After that, an answer for them from any other node is refused, as is an
/// answer from their node for anyone else, or for this device's own seat.
pub(crate) fn record_remote_consent_impl(
    conn: &Connection,
    session_id: &str,
    message: &crate::tutoring::interview_consent::ConsentMessage,
    timestamp: &str,
) -> Result<InterviewParticipant, String> {
    use crate::tutoring::interview_consent::ConsentSubject;
    message.choices.validate()?;
    let people = list_participants(conn, session_id)?;
    let mut named = people.iter().filter(|p| match &message.subject {
        ConsentSubject::Candidate => p.role == "candidate",
        ConsentSubject::Panelist { member_id } => p.member_id.as_deref() == Some(member_id),
    });
    let target = match (named.next(), named.next()) {
        (Some(target), None) => target,
        (None, _) => return Err("no participant in this interview matches those choices".into()),
        (Some(_), Some(_)) => return Err("those choices match more than one participant".into()),
    };
    if target.this_device {
        return Err("this device gives its own seat's choices".into());
    }
    if target
        .peer_id
        .as_deref()
        .is_some_and(|bound| bound != message.sender)
    {
        return Err(format!(
            "{}'s choices come from another device",
            target.display_name
        ));
    }
    if people
        .iter()
        .any(|p| p.id != target.id && p.peer_id.as_deref() == Some(message.sender.as_str()))
    {
        return Err("that device answers for another participant".into());
    }
    let choices = message.choices;
    let consent = InterviewConsentRequest {
        consent_transcription: choices.transcript,
        consent_audio_recording: false,
        consent_video_recording: false,
        consent_sentinel: choices.integrity,
        consent_camera: choices.camera,
        consent_voice: choices.voice,
    };
    store_consent(
        conn,
        &target.id,
        &consent,
        "own_device",
        Some(&message.sender),
        timestamp,
    )?;
    participant(conn, &target.id)
}

pub(crate) fn store_consent(
    conn: &Connection,
    participant_id: &str,
    consent: &InterviewConsentRequest,
    source: &str,
    peer_id: Option<&str>,
    timestamp: &str,
) -> Result<(), String> {
    let all_revoked = !consent.consent_transcription
        && !consent.consent_audio_recording
        && !consent.consent_video_recording
        && !consent.consent_sentinel
        && !consent.consent_camera
        && !consent.consent_voice;
    conn.execute(
        "UPDATE interview_participants SET
             consent_transcription = ?2, consent_audio_recording = ?3,
             consent_video_recording = ?4, consent_sentinel = ?5, consent_camera = ?6,
             consent_voice = ?7, consented_at = ?9, consent_source = ?10,
             peer_id = COALESCE(?11, peer_id),
             revoked_at = CASE WHEN ?8 = 1 THEN ?9 ELSE NULL END
             WHERE id = ?1",
        params![
            participant_id,
            consent.consent_transcription,
            consent.consent_audio_recording,
            consent.consent_video_recording,
            consent.consent_sentinel,
            consent.consent_camera,
            consent.consent_voice,
            all_revoked,
            timestamp,
            source,
            peer_id,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// A fresh opening requires fresh choices. Rejoining the same opening keeps
/// its withdrawal watermark across host process restarts.
pub(crate) fn bind_consent_opening(
    conn: &Connection,
    interview: &str,
    room: &str,
    opening: uuid::Uuid,
) -> Result<(), String> {
    let opening = opening.to_string();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM tutoring_sessions t JOIN interview_sessions i ON i.id=t.context_id WHERE t.id=?1 AND i.id=?2 AND t.kind='interview_panel' AND t.status='active' AND i.status<>'completed')",
        params![room, interview], |r| r.get(0)).map_err(|e| e.to_string())?;
    if !valid {
        return Err("the panel runtime changed".into());
    }
    tx.execute("UPDATE interview_participants SET peer_id=NULL, consented_at=NULL, consent_source=NULL, revoked_at=NULL,
        consent_transcription=0, consent_audio_recording=0, consent_video_recording=0, consent_camera=0,
        consent_sentinel=0, consent_voice=0, consent_message_ms=NULL
        WHERE session_id=?1 AND this_device=0 AND EXISTS (SELECT 1 FROM interview_sessions WHERE id=?1 AND consent_opening IS NOT ?2)",
        params![interview, opening]).map_err(|e| e.to_string())?;
    tx.execute("UPDATE interview_sessions SET consent_opening=?2, tutoring_session_id=?3 WHERE id=?1 AND status<>'completed'",
        params![interview, opening, room]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn persist_room_choice(
    conn: &Connection,
    room: &str,
    opening: uuid::Uuid,
    message: &crate::tutoring::interview_consent::ConsentMessage,
) -> Result<bool, String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let Some(interview): Option<String> = tx
        .query_row(
            "SELECT id FROM interview_sessions
        WHERE tutoring_session_id=?1 AND consent_opening=?2 AND status<>'completed'",
            params![room, opening.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    let last: Option<i64> = tx
        .query_row(
            "SELECT consent_message_ms FROM interview_participants
        WHERE session_id=?1 AND peer_id=?2",
            params![interview, message.sender],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    let ms = i64::try_from(message.timestamp).map_err(|_| "invalid consent timestamp")?;
    if last.is_some_and(|last| last >= ms) {
        return Ok(false);
    }
    let participant =
        record_remote_consent_impl(&tx, &interview, message, &chrono::Utc::now().to_rfc3339())?;
    tx.execute(
        "UPDATE interview_participants SET consent_message_ms=?2 WHERE id=?1",
        params![participant.id, ms],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}
