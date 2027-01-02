//! Commands for the learner's notes. The notes themselves live in
//! [`crate::notes`].

use std::io::Write;

use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FsExt, OpenOptions};

use super::with_conn;
use crate::notes::{
    self, ConflictChoice, CreateNoteRequest, Note, NotesOverview, NotesPage, NotesRequest,
};
use crate::profile::scope::ProfileState as State;
use crate::video_signals::{self, VideoSignalPayload};
use crate::AppState;

#[tauri::command]
pub async fn notes_page(
    state: State<'_, AppState>,
    req: NotesRequest,
) -> Result<NotesPage, String> {
    with_conn(&state, "notes.page", move |conn| notes::page(conn, &req)).await
}

#[tauri::command]
pub async fn notes_overview(state: State<'_, AppState>) -> Result<NotesOverview, String> {
    with_conn(&state, "notes.overview", notes::overview).await
}

/// The notes written in a course or filed there, with their text.
#[tauri::command]
pub async fn notes_for_course(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Vec<Note>, String> {
    with_conn(&state, "notes.for-course", move |conn| {
        notes::for_course(conn, &course_id)
    })
    .await
}

#[tauri::command]
pub async fn note_get(state: State<'_, AppState>, note_id: String) -> Result<Note, String> {
    with_conn(&state, "notes.get", move |conn| notes::get(conn, &note_id)).await
}

#[tauri::command]
pub async fn note_create(
    state: State<'_, AppState>,
    req: CreateNoteRequest,
) -> Result<Note, String> {
    with_conn(&state, "notes.create", move |conn| {
        let note = notes::create(conn, &req)?;
        let n = &note.summary;
        if let (Some(course), Some(element), Some(at), Some(duration)) = (
            &n.source_course_id,
            &n.element_id,
            n.video_timestamp_seconds,
            req.video_duration_seconds,
        ) {
            if let Some(bucket) = video_signals::bucket_for_timestamp(at as f64, duration) {
                let payload = VideoSignalPayload {
                    course_id: course.clone(),
                    element_id: element.clone(),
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
pub async fn note_update(
    state: State<'_, AppState>,
    note_id: String,
    title: Option<String>,
    body: String,
    base: String,
) -> Result<Note, String> {
    with_conn(&state, "notes.update", move |conn| {
        notes::update(conn, &note_id, title.as_deref(), &body, Some(&base))
    })
    .await
}

/// Files a note in a course; no course is the Inbox.
#[tauri::command]
pub async fn note_file(
    state: State<'_, AppState>,
    note_id: String,
    course_id: Option<String>,
) -> Result<Note, String> {
    with_conn(&state, "notes.file", move |conn| {
        notes::file(conn, &note_id, course_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn note_pin(
    state: State<'_, AppState>,
    note_id: String,
    pinned: bool,
) -> Result<Note, String> {
    with_conn(&state, "notes.pin", move |conn| {
        notes::pin(conn, &note_id, pinned)
    })
    .await
}

#[tauri::command]
pub async fn note_trash(state: State<'_, AppState>, note_id: String) -> Result<(), String> {
    with_conn(&state, "notes.trash", move |conn| {
        notes::trash(conn, &note_id)
    })
    .await
}

#[tauri::command]
pub async fn note_restore(state: State<'_, AppState>, note_id: String) -> Result<Note, String> {
    with_conn(&state, "notes.restore", move |conn| {
        notes::restore(conn, &note_id)
    })
    .await
}

#[tauri::command]
pub async fn note_delete_forever(
    state: State<'_, AppState>,
    note_id: String,
) -> Result<(), String> {
    with_conn(&state, "notes.delete-forever", move |conn| {
        notes::delete_forever(conn, Some(&note_id)).map(drop)
    })
    .await
}

#[tauri::command]
pub async fn notes_empty_trash(state: State<'_, AppState>) -> Result<(), String> {
    with_conn(&state, "notes.empty-trash", |conn| {
        notes::delete_forever(conn, None).map(drop)
    })
    .await
}

#[tauri::command]
pub async fn note_resolve(
    state: State<'_, AppState>,
    note_id: String,
    choice: ConflictChoice,
) -> Result<Note, String> {
    with_conn(&state, "notes.resolve", move |conn| {
        notes::resolve(conn, &note_id, choice)
    })
    .await
}

/// Saves one note as Markdown, or all of them as a zip, where the learner
/// chooses. Returns false when they close the picker.
#[tauri::command]
pub async fn notes_export(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    note_id: Option<String>,
) -> Result<bool, String> {
    let file = with_conn(&state, "notes.export", move |conn| {
        notes::export(conn, note_id.as_deref())
    })
    .await?;
    let (chosen, choice) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(&file.name)
        .save_file(move |path| {
            let _ = chosen.send(path);
        });
    let Some(path) = choice.await.map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    // Through the plugin, because a phone hands back a document, not a path.
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    app.fs()
        .open(path, options)
        .and_then(|mut out| out.write_all(&file.bytes))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// Keeps a saved chat note in the notebook.
#[tauri::command]
pub async fn chat_note_to_notebook(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<Note, String> {
    with_conn(&state, "notes.save-from-chat", move |conn| {
        notes::save_from_chat(conn, &artifact_id)
    })
    .await
}
