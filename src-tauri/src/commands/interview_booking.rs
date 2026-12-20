//! Interview agenda and booking for an application, and the calendar checks
//! that mark offered times on this device. See `crate::interview_booking`.

use chrono::{DateTime, Utc};

use crate::domain::interview_booking::{
    BusyImport, CalendarAccess, CalendarPermission, CalendarSupport, InterviewAgenda,
    InterviewRoundLink, InterviewSchedule, ScheduleChange, ScheduleChangeResult, SlotState,
};
use crate::interview_booking::{self as booking, calendar, PortalKey};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

async fn key(state: &State<'_, AppState>, application_id: String) -> Result<PortalKey, String> {
    super::with_conn(state, "interview_booking.key", move |conn| {
        booking::portal_key(conn, &application_id)
    })
    .await
}

/// The application's interview rounds, read from its Cloud.
#[tauri::command]
pub async fn interview_schedule(
    state: State<'_, AppState>,
    application_id: String,
) -> Result<InterviewSchedule, String> {
    let key = key(&state, application_id).await?;
    booking::read_schedule(&key).await
}

/// Book, reschedule, ask for other times or cancel one round.
#[tauri::command]
pub async fn interview_schedule_change(
    state: State<'_, AppState>,
    application_id: String,
    round_id: String,
    expected_revision: i64,
    change: ScheduleChange,
) -> Result<ScheduleChangeResult, String> {
    let key = key(&state, application_id).await?;
    booking::change_schedule(&key, &round_id, expected_revision, &change).await
}

/// A round's timed agenda.
#[tauri::command]
pub async fn interview_agenda(
    state: State<'_, AppState>,
    application_id: String,
    round_id: String,
) -> Result<InterviewAgenda, String> {
    let key = key(&state, application_id).await?;
    booking::read_agenda(&key, &round_id).await
}

/// The application round that holds an interview's call, looked for among
/// this device's submitted applications to the same Cloud. `None` when the
/// interview came without an application held here.
#[tauri::command]
pub async fn interview_round_for(
    state: State<'_, AppState>,
    cloud: String,
    interview_id: String,
) -> Result<Option<InterviewRoundLink>, String> {
    let origin = cloud.clone();
    let ids = super::with_conn(&state, "interview_booking.applications", move |conn| {
        booking::applications_at(conn, &origin)
    })
    .await?;
    let mut schedules = Vec::new();
    for id in ids {
        let key = key(&state, id).await?;
        // One application Cloud no longer serves does not hide the others.
        if let Ok(schedule) = booking::read_schedule(&key).await {
            schedules.push(schedule);
        }
    }
    Ok(booking::round_for_interview(&schedules, &interview_id))
}

/// The booked interview of a round as a calendar file, for the learner to
/// save. Read afresh, so the file holds the time Cloud has booked.
#[tauri::command]
pub async fn interview_slot_ics(
    state: State<'_, AppState>,
    application_id: String,
    round_id: String,
    summary: String,
    description: String,
) -> Result<String, String> {
    let key = key(&state, application_id).await?;
    let schedule = booking::read_schedule(&key).await?;
    let slot = schedule
        .rounds
        .iter()
        .find(|round| round.round_id == round_id)
        .and_then(|round| round.slots.iter().find(|s| s.state == SlotState::Booked))
        .ok_or_else(|| "not_booked: this interview has no booked time".to_string())?;
    let parse = |raw: &str| {
        DateTime::parse_from_rfc3339(raw)
            .map(|t| t.with_timezone(&Utc))
            .map_err(|e| e.to_string())
    };
    let uid = format!("{}@interview.alexandria", slot.slot_id);
    Ok(calendar::slot_ics(&calendar::SlotFile {
        uid: &uid,
        summary: summary.trim(),
        description: description.trim(),
        starts_at: parse(&slot.starts_at)?,
        ends_at: parse(&slot.ends_at)?,
        stamped_at: Utc::now(),
    }))
}

/// Whether this device has a calendar store the app can read. None is read
/// natively yet: every platform offers a calendar file instead.
#[tauri::command]
pub fn device_calendar_access() -> CalendarAccess {
    CalendarAccess {
        platform_support: CalendarSupport::FileOnly,
        permission: CalendarPermission::NotAsked,
    }
}

/// Ask the platform for calendar access. Where only a file can be read,
/// nothing is asked and the answer is the same as `device_calendar_access`.
#[tauri::command]
pub fn device_calendar_request() -> CalendarAccess {
    device_calendar_access()
}

/// Busy times from the device's own calendars. No platform reads them
/// natively yet; the sheet offers a calendar file instead.
#[tauri::command]
pub fn device_calendar_busy(from: String, to: String) -> Result<BusyImport, String> {
    let _ = (from, to);
    Err("file_only: this device's calendars cannot be read; import a calendar file".into())
}

/// Busy times in a calendar file the learner picked, within `from`..`to`.
/// The text is read here and dropped; nothing is kept.
#[tauri::command]
pub async fn device_calendar_import_file(
    contents: String,
    from: String,
    to: String,
) -> Result<BusyImport, String> {
    let parse = |raw: &str| {
        DateTime::parse_from_rfc3339(raw)
            .map(|t| t.with_timezone(&Utc))
            .map_err(|_| "the window of offered times is not usable".to_string())
    };
    let (from, to) = (parse(&from)?, parse(&to)?);
    tauri::async_runtime::spawn_blocking(move || calendar::busy_windows(&contents, from, to))
        .await
        .map_err(|e| e.to_string())?
}
