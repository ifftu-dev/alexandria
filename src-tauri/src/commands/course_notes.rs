//! Commands for course notes. The notes themselves live in
//! [`crate::course_notes`].

use super::with_conn;
use crate::course_notes::{self, CourseNote, CreateCourseNoteRequest};
use crate::profile::scope::ProfileState as State;
use crate::video_signals::{self, VideoSignalPayload};
use crate::AppState;

#[tauri::command]
pub async fn course_notes_list(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Vec<CourseNote>, String> {
    with_conn(&state, "course-notes.list", move |conn| {
        course_notes::list(conn, &course_id)
    })
    .await
}

#[tauri::command]
pub async fn course_notes_list_all(state: State<'_, AppState>) -> Result<Vec<CourseNote>, String> {
    with_conn(&state, "course-notes.list-all", course_notes::list_all).await
}

#[tauri::command]
pub async fn course_note_create(
    state: State<'_, AppState>,
    req: CreateCourseNoteRequest,
) -> Result<CourseNote, String> {
    let duration = req.video_duration_seconds;
    with_conn(&state, "course-notes.create", move |conn| {
        let note = course_notes::create_note(conn, &req)?;
        if let (Some(el_id), Some(ts), Some(dur)) = (
            note.element_id.as_ref(),
            note.video_timestamp_seconds,
            duration,
        ) {
            if let Some(bucket) = video_signals::bucket_for_timestamp(ts as f64, dur) {
                let payload = VideoSignalPayload {
                    course_id: note.course_id.clone(),
                    element_id: el_id.clone(),
                    signal_kind: "note".to_string(),
                    bucket,
                };
                let _ = video_signals::record_bucket(conn, &payload, "local", true);
            }
        }
        Ok(note)
    })
    .await
}

#[tauri::command]
pub async fn course_note_update(
    state: State<'_, AppState>,
    note_id: String,
    title: Option<String>,
    body: String,
) -> Result<CourseNote, String> {
    with_conn(&state, "course-notes.update", move |conn| {
        course_notes::update_note(conn, &note_id, title.as_deref(), &body)
    })
    .await
}

#[tauri::command]
pub async fn course_note_delete(state: State<'_, AppState>, note_id: String) -> Result<(), String> {
    with_conn(&state, "course-notes.delete", move |conn| {
        course_notes::delete(conn, &note_id)
    })
    .await
}

#[tauri::command]
pub async fn chat_save_course_note(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<CourseNote, String> {
    with_conn(&state, "course-notes.save-from-chat", move |conn| {
        course_notes::save_from_chat(conn, &artifact_id)
    })
    .await
}
