//! What a call is for.
//!
//! Every call rides the same engine, but a tutoring session, a classroom
//! call and an interview are different things to the people in them: who may
//! join, whether there is an invite to share, where leaving takes you. The
//! kind is recorded with the call when it is created or joined, and the rest
//! of the app reads it from there.
//!
//! What this does NOT do is keep anyone out. A ticket is still a bearer pass:
//! a device that has never seen the call can join it as plain tutoring. The
//! check below only stops a device from re-entering a call it already knows
//! under a different kind. Admission — publishers refusing peers that are not
//! entitled to the call — is separate work.
use crate::domain::people;
use live::rooms::RoomTicket;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    /// A standalone tutoring session; anyone with the ticket may join.
    Tutoring,
    /// A call inside a classroom, for its members.
    Classroom,
    /// A panelist's seat in an interview held in Alexandria.
    InterviewPanel,
    /// The candidate's side of an interview held in Alexandria.
    InterviewCandidate,
    /// The in-person interview assistant on a single device.
    InterviewAssistant,
    /// A live experience hosted by a plugin.
    Plugin,
}

impl CallKind {
    pub const ALL: [CallKind; 6] = [
        CallKind::Tutoring,
        CallKind::Classroom,
        CallKind::InterviewPanel,
        CallKind::InterviewCandidate,
        CallKind::InterviewAssistant,
        CallKind::Plugin,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CallKind::Tutoring => "tutoring",
            CallKind::Classroom => "classroom",
            CallKind::InterviewPanel => "interview_panel",
            CallKind::InterviewCandidate => "interview_candidate",
            CallKind::InterviewAssistant => "interview_assistant",
            CallKind::Plugin => "plugin",
        }
    }

    /// The kind a command was asked for. Absent means tutoring, which is what
    /// every call was before kinds existed.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            None => Ok(CallKind::Tutoring),
            Some(v) => CallKind::ALL
                .into_iter()
                .find(|k| k.as_str() == v)
                .ok_or_else(|| format!("unknown call kind: {v}")),
        }
    }

    /// Whether the call offers an invite link or QR code to share. Only open
    /// tutoring does: every other kind decides who joins somewhere else.
    pub fn shares_invites(self) -> bool {
        self == CallKind::Tutoring
    }
}

/// The room a ticket opens, as stored in `tutoring_sessions.room_id`.
pub(crate) fn room_of(ticket: &str) -> Result<String, String> {
    let parsed: RoomTicket = ticket
        .parse()
        .map_err(|e| format!("invalid room ticket: {e}"))?;
    Ok(hex::encode(parsed.topic_id.as_bytes()))
}

/// Refuse to join a room this device already knows under another kind, so a
/// classroom or interview ticket cannot be reopened as plain tutoring here.
pub(crate) fn check_join_kind(
    conn: &Connection,
    ticket: &str,
    kind: CallKind,
) -> Result<(), String> {
    let room = room_of(ticket)?;
    let known: Option<String> = conn
        .query_row(
            "SELECT kind FROM tutoring_sessions WHERE room_id = ?1 AND kind <> ?2
             ORDER BY created_at DESC LIMIT 1",
            params![room, kind.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(other) = known {
        return Err(refusal(&other));
    }
    if kind != CallKind::Classroom {
        let mut stmt = conn
            .prepare("SELECT ticket FROM classroom_calls WHERE ticket IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let tickets = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for classroom_ticket in tickets {
            let classroom_ticket = classroom_ticket.map_err(|e| e.to_string())?;
            if room_of(&classroom_ticket).ok().as_deref() == Some(room.as_str()) {
                return Err(refusal(CallKind::Classroom.as_str()));
            }
        }
    }
    Ok(())
}

fn refusal(kind: &str) -> String {
    let what = match kind {
        "classroom" => "a classroom call; join it from the classroom",
        "interview_panel" | "interview_candidate" | "interview_assistant" => {
            "an interview; join it from the interview"
        }
        "plugin" => "a call inside a course element; join it from there",
        _ => "a different kind of call",
    };
    format!("CALL_KIND_MISMATCH: This room is {what}.")
}

/// Record a call this device created or joined. A device that opens the
/// room records itself as host, with the name its profile publishes.
pub(crate) fn record_session(
    conn: &Connection,
    id: &str,
    title: &str,
    ticket: &str,
    kind: CallKind,
    context_id: Option<&str>,
    hosting: bool,
) -> Result<(), String> {
    let (host_did, host_name) = if hosting {
        (
            people::own_did(conn),
            people::own_snapshot(conn).display_name,
        )
    } else {
        (None, None)
    };
    // Rejoining keeps the same id (a classroom call is recorded under its
    // call id), so a second join reopens the row rather than failing.
    conn.execute(
        "INSERT INTO tutoring_sessions (id, title, ticket, status, kind, context_id, host_did, host_display_name)
         VALUES (?1, ?2, ?3, 'active', ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET title = excluded.title, ticket = excluded.ticket,
             status = 'active', ended_at = NULL, kind = excluded.kind,
             context_id = excluded.context_id,
             host_did = COALESCE(excluded.host_did, tutoring_sessions.host_did),
             host_display_name = COALESCE(excluded.host_display_name, tutoring_sessions.host_display_name)",
        params![id, title, ticket, kind.as_str(), context_id, host_did, host_name],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Most names a past-session row keeps besides its host.
pub(crate) const MAX_PARTICIPANT_NAMES: usize = 8;

/// Note a name announced in a call. The host's name fills an empty host
/// slot once (a device that hosted keeps its own); anyone else joins the
/// participant list, without repeats and up to [`MAX_PARTICIPANT_NAMES`].
pub(crate) fn record_participant_name(
    conn: &Connection,
    session_id: &str,
    name: &str,
    host: bool,
) -> Result<(), String> {
    let Some(name) = people::clean_display_name(name) else {
        return Ok(());
    };
    if host {
        conn.execute(
            "UPDATE tutoring_sessions SET host_display_name = ?2
             WHERE id = ?1 AND host_did IS NULL AND host_display_name IS NULL",
            params![session_id, name],
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    conn.execute(
        "UPDATE tutoring_sessions SET participant_names_json = json_insert(
             COALESCE(participant_names_json, '[]'), '$[#]', ?2)
         WHERE id = ?1
           AND json_array_length(COALESCE(participant_names_json, '[]')) < ?3
           AND NOT EXISTS (SELECT 1 FROM json_each(COALESCE(participant_names_json, '[]')) WHERE value = ?2)
           AND ?2 IS NOT host_display_name",
        params![session_id, name, MAX_PARTICIPANT_NAMES as i64],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The classroom side of a classroom call being started.
#[derive(Debug, Clone)]
pub struct ClassroomCallRow {
    pub channel_id: Option<String>,
    /// Stake address of the member starting the call.
    pub started_by: String,
}

/// Write a classroom's `classroom_calls` row for a call it is starting. The
/// classroom is the call's context.
pub(crate) fn record_classroom_call(
    conn: &Connection,
    call_id: &str,
    classroom_id: Option<&str>,
    title: &str,
    ticket: &str,
    row: &ClassroomCallRow,
) -> Result<(), String> {
    let classroom_id = classroom_id.ok_or("a classroom call needs its classroom")?;
    conn.execute(
        "INSERT INTO classroom_calls \
         (id, classroom_id, channel_id, title, ticket, started_by, status, started_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', datetime('now'))",
        params![
            call_id,
            classroom_id,
            row.channel_id,
            title,
            ticket,
            row.started_by
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_and_default_to_tutoring() {
        for kind in CallKind::ALL {
            assert_eq!(CallKind::parse(Some(kind.as_str())).unwrap(), kind);
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
        }
        assert_eq!(CallKind::parse(None).unwrap(), CallKind::Tutoring);
        assert_eq!(CallKind::parse(Some("  ")).unwrap(), CallKind::Tutoring);
        assert!(CallKind::parse(Some("party")).is_err());
    }

    #[test]
    fn only_tutoring_shares_invites() {
        for kind in CallKind::ALL {
            assert_eq!(
                kind.shares_invites(),
                kind == CallKind::Tutoring,
                "{kind:?}"
            );
        }
    }

    fn db() -> crate::db::Database {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    #[test]
    fn a_session_records_its_host_and_who_came() {
        let db = db();
        let conn = db.conn();
        conn.execute(
            "INSERT INTO local_identity (id, stake_address, payment_address, display_name, username)
             VALUES (1, 'stake_me', 'addr_me', 'Asha Rao', 'asha')",
            [],
        )
        .unwrap();
        crate::settings::SettingsStore::set(
            conn,
            crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            "did:peer:4zQmHost".to_string(),
        )
        .unwrap();
        let ticket = RoomTicket::generate().to_string();
        let host = |id: &str| -> (Option<String>, Option<String>, Option<String>) {
            conn.query_row(
                "SELECT host_did, host_display_name, participant_names_json FROM tutoring_sessions WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
        };

        // Hosting: this profile is the host, and a peer's claim cannot replace it.
        record_session(
            conn,
            "hosted",
            "Algebra",
            &ticket,
            CallKind::Tutoring,
            None,
            true,
        )
        .unwrap();
        record_participant_name(conn, "hosted", "Mallory", true).unwrap();
        for name in ["Tom Lee", "Tom Lee", " ", "Kim"] {
            record_participant_name(conn, "hosted", name, false).unwrap();
        }
        assert_eq!(
            host("hosted"),
            (
                Some("did:peer:4zQmHost".into()),
                Some("Asha Rao".into()),
                Some(r#"["Tom Lee","Kim"]"#.into())
            )
        );

        // Joining: the host is whoever announced as host first.
        record_session(
            conn,
            "joined",
            "Algebra",
            &ticket,
            CallKind::Tutoring,
            None,
            false,
        )
        .unwrap();
        record_participant_name(conn, "joined", "Tom Lee", true).unwrap();
        record_participant_name(conn, "joined", "Mallory", true).unwrap();
        record_participant_name(conn, "joined", "Tom Lee", false).unwrap();
        assert_eq!(host("joined"), (None, Some("Tom Lee".into()), None));

        // Rejoining keeps what the row already knows.
        record_session(
            conn,
            "joined",
            "Algebra",
            &ticket,
            CallKind::Tutoring,
            None,
            false,
        )
        .unwrap();
        assert_eq!(host("joined").1.as_deref(), Some("Tom Lee"));

        for n in 0..(MAX_PARTICIPANT_NAMES + 3) {
            record_participant_name(conn, "joined", &format!("Learner {n}"), false).unwrap();
        }
        let names: Vec<String> = serde_json::from_str(&host("joined").2.unwrap()).unwrap();
        assert_eq!(names.len(), MAX_PARTICIPANT_NAMES);
    }

    #[test]
    fn a_known_room_cannot_be_rejoined_as_another_kind() {
        let db = db();
        let conn = db.conn();
        let ticket = RoomTicket::generate().to_string();
        record_session(
            conn,
            "s1",
            "Interview",
            &ticket,
            CallKind::InterviewCandidate,
            Some("int-1"),
            false,
        )
        .unwrap();
        conn.execute(
            "UPDATE tutoring_sessions SET room_id = ?2 WHERE id = ?1",
            params!["s1", room_of(&ticket).unwrap()],
        )
        .unwrap();

        let refused = check_join_kind(conn, &ticket, CallKind::Tutoring).unwrap_err();
        assert!(refused.starts_with("CALL_KIND_MISMATCH"), "{refused}");
        assert!(refused.contains("interview"), "{refused}");
        // The same kind may rejoin its own room.
        check_join_kind(conn, &ticket, CallKind::InterviewCandidate).unwrap();
        // An unknown room is not this check's business.
        check_join_kind(
            conn,
            &RoomTicket::generate().to_string(),
            CallKind::Tutoring,
        )
        .unwrap();
    }

    #[test]
    fn a_classroom_ticket_cannot_be_joined_as_tutoring() {
        let db = db();
        let conn = db.conn();
        conn.execute(
            "INSERT INTO classrooms (id, name, owner_address) VALUES ('c1', 'Algebra', 'addr')",
            [],
        )
        .unwrap();
        let ticket = RoomTicket::generate().to_string();
        conn.execute(
            "INSERT INTO classroom_calls (id, classroom_id, title, ticket, started_by)
             VALUES ('k1', 'c1', 'Call', ?1, 'addr')",
            params![ticket],
        )
        .unwrap();
        let refused = check_join_kind(conn, &ticket, CallKind::Tutoring).unwrap_err();
        assert!(refused.contains("classroom"), "{refused}");
        check_join_kind(conn, &ticket, CallKind::Classroom).unwrap();
    }

    #[test]
    fn migration_backfills_interview_rows_recorded_before_kinds() {
        // The backfill runs inside migration 18; replay its statements on a
        // row shaped like one recorded before the migration.
        let db = db();
        let conn = db.conn();
        conn.execute_batch(
            "INSERT INTO tutoring_sessions (id, title, status) VALUES ('old', 'Interview · X', 'ended');
             INSERT INTO interview_sessions (id, title, expires_at, tutoring_session_id, cloud_interview_id)
                 VALUES ('int-9', 'X', '2099-01-01', 'old', 'cloud-1');
             UPDATE tutoring_sessions SET kind = 'tutoring', context_id = NULL WHERE id = 'old';",
        )
        .unwrap();
        let backfill = crate::db::schema::MIGRATION_018_CALL_KINDS
            .split("-- Calls made before kinds existed")
            .nth(1)
            .unwrap();
        conn.execute_batch(backfill.split_once('\n').unwrap().1)
            .unwrap();
        let (kind, ctx): (String, Option<String>) = conn
            .query_row(
                "SELECT kind, context_id FROM tutoring_sessions WHERE id = 'old'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kind, "interview_panel");
        assert_eq!(ctx.as_deref(), Some("int-9"));
    }
}
