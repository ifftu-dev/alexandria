use super::calendar::{busy_windows, slot_ics, SlotFile};
use super::*;
use crate::domain::interview_booking::BusyWindow;
use chrono::{DateTime, Utc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ORG: &str = "0f6f2c9e-4b1a-4c3e-9d2a-1a2b3c4d5e6f";
const ROUND: &str = "6e0a7d6c-1111-4c3e-9d2a-1a2b3c4d5e6f";
const SLOT_A: &str = "6e0a7d6c-2222-4c3e-9d2a-1a2b3c4d5e6f";
const SLOT_B: &str = "6e0a7d6c-3333-4c3e-9d2a-1a2b3c4d5e6f";
const INTERVIEW: &str = "6e0a7d6c-4444-4c3e-9d2a-1a2b3c4d5e6f";

fn key(origin: &str) -> PortalKey {
    PortalKey {
        application_id: "app-1".into(),
        cloud_origin: origin.into(),
        org_id: ORG.into(),
        organisation: "Kestrel".into(),
        token: "T".repeat(43),
        permit: crate::outbound::Permit::for_test(),
    }
}

fn schedule_wire() -> Value {
    json!({
        "rounds": [{
            "id": ROUND, "revision": 4, "title": "Skills interview", "zone": "Asia/Kolkata",
            "durationMinutes": 60, "bufferMinutes": 10, "status": "booked",
            "slots": [
                { "id": SLOT_B, "startsAt": "2026-12-22T05:30:00Z", "expiresAt": "2026-12-21T00:00:00Z" },
                { "id": SLOT_A, "startsAt": "2026-12-19T05:00:00Z", "expiresAt": "2026-12-18T00:00:00Z" },
                { "id": "not-a-uuid", "startsAt": "2026-12-19T05:00:00Z" }
            ],
            "bookedSlotId": SLOT_A, "meetingUrl": null, "note": null,
            "interviewId": INTERVIEW
        }, { "id": "bad", "revision": 1, "durationMinutes": 30 }],
        "canManage": false
    })
}

fn agenda_wire() -> Value {
    json!({
        "roundId": ROUND, "durationMinutes": 60,
        "items": [
            { "title": "Introductions", "minutes": 5, "skillId": null },
            { "title": "Rust systems programming", "minutes": 20, "skillId": "sk_rust" },
            { "title": "Retired skill", "minutes": 10, "skillId": "sk_gone" }
        ],
        "candidateQuestionMinutes": 10,
        "skills": [{ "skillId": "sk_rust", "name": "Rust", "askedBloom": 3 }]
    })
}

#[test]
fn the_schedule_keeps_well_formed_rounds_and_slots_in_time_order() {
    let schedule = schedule_from_wire(&schedule_wire(), &key("https://c.example"));
    assert_eq!(
        schedule.rounds.len(),
        1,
        "a round without an id is left out"
    );
    let round = &schedule.rounds[0];
    assert_eq!(round.interview_id.as_deref(), Some(INTERVIEW));
    assert_eq!(round.slots.len(), 2, "a slot without an id is left out");
    assert_eq!(round.slots[0].slot_id, SLOT_A);
    assert_eq!(round.slots[0].state, SlotState::Booked);
    assert_eq!(round.slots[0].ends_at, "2026-12-19T06:00:00Z");
    assert_eq!(round.slots[1].state, SlotState::Offered);
    assert_eq!(schedule.organisation, "Kestrel");
}

#[test]
fn a_round_without_its_linked_interview_reads_as_none() {
    let mut wire = schedule_wire();
    wire["rounds"][0]
        .as_object_mut()
        .unwrap()
        .remove("interviewId");
    let schedule = schedule_from_wire(&wire, &key("https://c.example"));
    assert_eq!(schedule.rounds[0].interview_id, None);
    assert_eq!(round_for_interview(&[schedule], INTERVIEW), None);
}

#[test]
fn the_agenda_ends_with_the_candidates_questions_and_names_probe_levels() {
    let agenda = agenda_from_wire(&agenda_wire(), ROUND).unwrap();
    assert_eq!(agenda.total_minutes, 60);
    assert_eq!(agenda.candidate_minutes, Some(10));
    let kinds: Vec<_> = agenda.items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [
            AgendaItemKind::Other,
            AgendaItemKind::Criterion,
            AgendaItemKind::Criterion,
            AgendaItemKind::CandidateQuestions
        ]
    );
    assert_eq!(agenda.items[1].probe_bloom, Some(3));
    assert_eq!(
        agenda.items[2].probe_bloom, None,
        "a skill the opening no longer asks for has no probe level"
    );
    assert!(agenda.items[3].title.is_empty());
}

#[test]
fn an_agenda_not_set_yet_has_no_items_and_another_rounds_is_refused() {
    let unset = json!({ "roundId": ROUND, "durationMinutes": 45, "items": [], "candidateQuestionMinutes": null, "skills": [] });
    let agenda = agenda_from_wire(&unset, ROUND).unwrap();
    assert_eq!(agenda.candidate_minutes, None);
    assert!(agenda.items.is_empty());
    assert!(agenda_from_wire(&agenda_wire(), SLOT_A).is_err());
}

#[test]
fn changes_name_the_round_revision_and_a_fresh_request_key() {
    let request = uuid::Uuid::new_v4();
    let book = change_body(
        ROUND,
        4,
        &ScheduleChange::Book {
            slot_id: SLOT_B.into(),
        },
        request,
    )
    .unwrap();
    assert_eq!(book["action"], "book");
    assert_eq!(book["slotId"], SLOT_B);
    assert_eq!(book["expectedRevision"], 4);
    assert_eq!(book["requestKey"], request.to_string());
    assert!(
        book.get("token").is_none(),
        "the key is added only when sent"
    );

    let note = change_body(
        ROUND,
        4,
        &ScheduleChange::Alternatives {
            note: "  Mornings work  ".into(),
        },
        request,
    )
    .unwrap();
    assert_eq!(note["note"], "Mornings work");
    assert!(note.get("slotId").is_none());
    assert_eq!(
        change_body(ROUND, 4, &ScheduleChange::Cancel, request).unwrap()["action"],
        "cancel"
    );
    assert!(change_body("x", 4, &ScheduleChange::Cancel, request).is_err());
    let long = ScheduleChange::Alternatives {
        note: "a".repeat(1001),
    };
    assert!(change_body(ROUND, 4, &long, request).is_err());
}

#[test]
fn conflicts_come_back_as_outcomes_and_other_refusals_as_errors() {
    let done = change_result(200, &json!({ "id": ROUND, "revision": 5 })).unwrap();
    assert_eq!(done.outcome, ScheduleChangeOutcome::Done);
    assert_eq!(done.revision, Some(5));
    let taken = change_result(
        409,
        &json!({ "code": "slot_unavailable", "alternatives": [] }),
    )
    .unwrap();
    assert_eq!(taken.outcome, ScheduleChangeOutcome::SlotUnavailable);
    let moved = change_result(
        409,
        &json!({ "code": "revision_conflict", "currentRevision": 6 }),
    )
    .unwrap();
    assert_eq!(moved.outcome, ScheduleChangeOutcome::Changed);
    assert_eq!(moved.revision, Some(6));
    assert!(change_result(409, &json!({ "error": "closed" })).is_err());
    assert!(change_result(404, &Value::Null)
        .unwrap_err()
        .starts_with("not_available"));
}

/// The application tables as the apply flow keeps them.
fn applications_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE applications (id TEXT PRIMARY KEY, cloud_origin TEXT NOT NULL, org_id TEXT NOT NULL,
            organisation TEXT NOT NULL, state TEXT NOT NULL, created_at TEXT NOT NULL, submitted_at TEXT);
         CREATE TABLE application_tokens (application_id TEXT PRIMARY KEY, token TEXT NOT NULL);
         CREATE TABLE local_identity (id INTEGER PRIMARY KEY, activation_state TEXT, birthdate TEXT);
         INSERT INTO local_identity VALUES (1, 'active', '1990-01-01');",
    )
    .unwrap();
    for (id, origin, state, at) in [
        ("a-old", "https://c.example", "submitted", "2026-12-01"),
        ("a-new", "https://c.example/", "submitted", "2026-12-10"),
        ("a-draft", "https://c.example", "draft", "2026-12-12"),
        ("a-other", "https://d.example", "submitted", "2026-12-12"),
    ] {
        conn.execute(
            "INSERT INTO applications VALUES (?1, ?2, ?3, 'Kestrel', ?4, ?5, ?5)",
            params![id, origin, ORG, state, at],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO application_tokens VALUES (?1, 'secret')",
            params![id],
        )
        .unwrap();
    }
    conn
}

#[test]
fn only_submitted_applications_at_the_same_cloud_are_used() {
    let conn = applications_db();
    assert_eq!(
        applications_at(&conn, "https://c.example").unwrap(),
        ["a-new", "a-old"]
    );
    assert!(portal_key(&conn, "a-draft").is_err());
    let key = portal_key(&conn, "a-new").unwrap();
    assert!(
        !format!("{key:?}").contains("secret"),
        "the token never shows in debug output"
    );
}

/// A stand-in for Cloud's portal: answers each path once, in order, and
/// hands back the bodies it was sent.
async fn stub(
    replies: Vec<(&'static str, u16, Value)>,
) -> (String, tokio::sync::mpsc::UnboundedReceiver<Value>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        for (path, status, body) in replies {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buf = vec![0u8; 16 * 1024];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            assert_eq!(request.split_whitespace().nth(1), Some(path));
            let json = request.split("\r\n\r\n").nth(1).unwrap_or("{}");
            let _ = sent.send(serde_json::from_str(json).unwrap_or(Value::Null));
            let body = body.to_string();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    (origin, received)
}

#[tokio::test]
async fn reads_and_a_booking_carry_the_key_only_in_the_body() {
    let (origin, mut sent) = stub(vec![
        ("/api/portal/schedule", 200, schedule_wire()),
        ("/api/portal/interview-agenda", 200, agenda_wire()),
        (
            "/api/portal/schedule",
            409,
            json!({ "code": "slot_unavailable", "alternatives": [] }),
        ),
    ])
    .await;
    let key = key(&origin);
    let schedule = read_schedule(&key).await.unwrap();
    let read = sent.recv().await.unwrap();
    assert_eq!(
        read,
        json!({ "action": "read", "orgId": ORG, "token": "T".repeat(43) })
    );
    let link = round_for_interview(&[schedule], INTERVIEW).unwrap();
    assert_eq!(link.round_id, ROUND);

    let agenda = read_agenda(&key, ROUND).await.unwrap();
    assert_eq!(agenda.items.len(), 4);
    assert_eq!(sent.recv().await.unwrap()["roundId"], ROUND);

    let result = change_schedule(
        &key,
        ROUND,
        4,
        &ScheduleChange::Book {
            slot_id: SLOT_B.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.outcome, ScheduleChangeOutcome::SlotUnavailable);
    let book = sent.recv().await.unwrap();
    assert_eq!(book["slotId"], SLOT_B);
    assert_eq!(book["orgId"], ORG);
}

// ── Calendar files ───────────────────────────────────────────────────

fn at(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

fn window(start: &str, end: &str) -> BusyWindow {
    BusyWindow {
        starts_at: start.into(),
        ends_at: end.into(),
    }
}

const CALENDAR: &str = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//Test//EN\r
BEGIN:VEVENT\r
UID:standup\r
SUMMARY:Private standup\r
DTSTART;TZID=Asia/Kolkata:20261214T093000\r
DTEND;TZID=Asia/Kolkata:20261214T100000\r
RRULE:FREQ=DAILY;COUNT=30\r
EXDATE;TZID=Asia/Kolkata:20261222T093000\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:standup\r
RECURRENCE-ID;TZID=Asia/Kolkata:20261219T093000\r
DTSTART;TZID=Asia/Kolkata:20261219T140000\r
DTEND;TZID=Asia/Kolkata:20261219T143000\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:dentist\r
DTSTART:20261222T110000Z\r
DURATION:PT1H30M\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:holiday\r
DTSTART;VALUE=DATE:20261223\r
DTEND;VALUE=DATE:20261224\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:free\r
DTSTART:20261223T050000Z\r
DTEND:20261223T060000Z\r
TRANSP:TRANSPARENT\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:cancelled\r
DTSTART:20261223T070000Z\r
DTEND:20261223T080000Z\r
STATUS:CANCELLED\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:windows-zone\r
DTSTART;TZID=India Standard Time:20261223T100000\r
DTEND;TZID=India Standard Time:20261223T110000\r
END:VEVENT\r
END:VCALENDAR\r
";

#[test]
fn busy_times_expand_rules_apply_exceptions_and_skip_free_time() {
    let busy = busy_windows(
        CALENDAR,
        at("2026-12-19T00:00:00Z"),
        at("2026-12-24T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(
        busy.windows,
        [
            // 19 Dec: the standup moved to the afternoon.
            window("2026-12-19T08:30:00Z", "2026-12-19T09:00:00Z"),
            window("2026-12-20T04:00:00Z", "2026-12-20T04:30:00Z"),
            window("2026-12-21T04:00:00Z", "2026-12-21T04:30:00Z"),
            // 22 Dec: no standup (EXDATE), the dentist by DURATION.
            window("2026-12-22T11:00:00Z", "2026-12-22T12:30:00Z"),
            window("2026-12-23T04:00:00Z", "2026-12-23T04:30:00Z"),
        ]
    );
    assert_eq!(busy.skipped, 1, "the event in an unknown zone is counted");
}

#[test]
fn files_that_are_not_calendars_or_windows_that_are_unusable_are_refused() {
    let from = at("2026-12-19T00:00:00Z");
    assert!(busy_windows("hello", from, at("2026-12-20T00:00:00Z"))
        .unwrap_err()
        .starts_with("not_a_calendar"));
    assert!(busy_windows(CALENDAR, from, from).is_err());
    assert!(busy_windows(CALENDAR, from, at("2027-06-01T00:00:00Z")).is_err());
}

#[test]
fn a_saved_interview_reads_back_as_the_same_busy_time() {
    let file = slot_ics(&SlotFile {
        uid: "slot@interview.alexandria",
        summary: "Interview: Skills interview, Kestrel",
        description: "Join in the Alexandria app.",
        starts_at: at("2026-12-19T05:00:00Z"),
        ends_at: at("2026-12-19T06:00:00Z"),
        stamped_at: at("2026-12-18T00:00:00Z"),
    });
    assert!(file.contains("SUMMARY:Interview: Skills interview\\, Kestrel"));
    assert!(file.contains("DTSTART:20261219T050000Z"));
    let busy = busy_windows(
        &file,
        at("2026-12-19T00:00:00Z"),
        at("2026-12-20T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(
        busy.windows,
        [window("2026-12-19T05:00:00Z", "2026-12-19T06:00:00Z")]
    );
}
