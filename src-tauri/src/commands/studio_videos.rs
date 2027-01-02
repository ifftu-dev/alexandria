//! Lesson videos made in Studio (`alexandria_studio::videos`).
//!
//! The page draws, voices and encodes the video, then hands the file over in
//! one raw body. Keeping it is a second call, made once the instructor has
//! watched it.

use alexandria_studio::captions::{self, Track};
use alexandria_studio::credit::MadeWith;
use alexandria_studio::videos::{self, Chapter, Finished, VideoProject};
use serde::Deserialize;
use tauri::ipc::{InvokeBody, Request};

use crate::content_store::{content, storage};
use crate::db::executor::DatabaseWorkload;
use crate::model_packs::voice::MODEL_NAME;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// A video of the longest plan is about 200 MB.
const MAX_FILE: usize = 400 * 1024 * 1024;

#[tauri::command]
pub async fn studio_video_load(
    state: State<'_, AppState>,
    course_id: String,
    element_id: String,
) -> Result<Option<VideoProject>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.video.load",
            move |db| videos::load(db.conn(), &course_id, &element_id).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn studio_video_save(
    state: State<'_, AppState>,
    course_id: String,
    element_id: String,
    revision: i64,
    plan: serde_json::Value,
) -> Result<VideoProject, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.video.save",
            move |db| {
                let conn = db.conn();
                let (saved, dropped) = videos::save(conn, &course_id, &element_id, revision, &plan)
                    .map_err(|e| e.to_string())?;
                // A recording cannot be made again, so a plan holds on to its
                // own. One it stopped using goes when space runs short.
                let used = videos::recordings(&saved.plan).map_err(|e| e.to_string())?;
                for (cid, evictable) in used
                    .iter()
                    .map(|cid| (cid, false))
                    .chain(dropped.iter().map(|cid| (cid, true)))
                {
                    conn.execute(
                        "UPDATE pins SET auto_unpin = ?1 WHERE cid = ?2",
                        rusqlite::params![evictable, cid],
                    )
                    .map_err(|e| e.to_string())?;
                }
                Ok(saved)
            },
        )
        .await
}

/// What the finished video will say AI did. Drawn on its last screen.
#[tauri::command]
pub async fn studio_video_credit(
    state: State<'_, AppState>,
    course_id: String,
    element_id: String,
) -> Result<Vec<MadeWith>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.video.credit",
            move |db| {
                let project = videos::load(db.conn(), &course_id, &element_id)
                    .map_err(|e| e.to_string())?
                    .ok_or("This lesson has no video plan")?;
                videos::credit(db.conn(), &project, MODEL_NAME).map_err(|e| e.to_string())
            },
        )
        .await
}

/// Stores a recording or a finished video sent as a raw body, encrypted in
/// the profile. It goes when space runs short unless a plan or lesson claims it.
#[tauri::command]
pub async fn studio_file_add(
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<content::AddResult, String> {
    let bytes = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        // Android's message channel carries bytes as a list of numbers.
        InvokeBody::Json(list) => {
            serde_json::from_value(list.clone()).map_err(|e| e.to_string())?
        }
    };
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return Err("This file is empty or too large".into());
    }
    let added = content::add_bytes(&state.content_node, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    let (hash, size) = (added.hash.clone(), added.size);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.file.pin",
            move |db| storage::upsert_pin(db.conn(), &hash, "cache", size, true),
        )
        .await?;
    Ok(added)
}

#[derive(Debug, Deserialize)]
pub struct KeepVideo {
    pub course_id: String,
    pub element_id: String,
    pub revision: i64,
    pub video: String,
    pub seconds: i64,
    pub language: String,
    /// WebVTT, from the words that were spoken.
    pub captions: String,
    pub chapters: Vec<Chapter>,
}

/// Puts a reviewed video in the course draft. Returns the video lesson's id.
#[tauri::command]
pub async fn studio_video_keep(
    state: State<'_, AppState>,
    video: KeepVideo,
) -> Result<String, String> {
    let cues = captions::parse(&video.captions).map_err(|e| e.to_string())?;
    let file = captions::to_webvtt(&cues);
    let file = content::add_bytes(&state.content_node, file.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.video.keep",
            move |db| {
                let conn = db.conn();
                let project = videos::load(conn, &video.course_id, &video.element_id)
                    .map_err(|e| e.to_string())?
                    .ok_or("This lesson has no video plan")?;
                let here: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM pins WHERE cid = ?1)",
                        [&video.video],
                        |row| row.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                if !here {
                    return Err("The finished video is no longer on this device".into());
                }
                let credit =
                    videos::credit(conn, &project, MODEL_NAME).map_err(|e| e.to_string())?;
                let kept = videos::keep(
                    conn,
                    &video.course_id,
                    &video.element_id,
                    video.revision,
                    &Finished {
                        video: &video.video,
                        captions: Some(Track {
                            lang: video.language,
                            cid: file.hash.clone(),
                        }),
                        chapters: &video.chapters,
                        seconds: video.seconds,
                        credit: &credit,
                    },
                )
                .map_err(|e| e.to_string())?;
                conn.execute(
                    "UPDATE pins SET pin_type = 'course', auto_unpin = 0 WHERE cid = ?1",
                    [&video.video],
                )
                .map_err(|e| e.to_string())?;
                storage::upsert_pin(conn, &file.hash, "course", file.size, false)?;
                Ok(kept)
            },
        )
        .await
}
