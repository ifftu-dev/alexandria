//! Studio's voice pack and the sentences it speaks.
//!
//! The pack is device-wide, so its commands take no profile lease. Spoken
//! sentences are lesson text, so they stay in the profile, encrypted like any
//! other private file.
use crate::content_store::{content, storage};
use crate::db::executor::DatabaseWorkload;
use crate::model_packs::voice::{self, Speaker, VoicePack};
use crate::model_packs::{download, InstallOutcome, PackState};
use crate::profile::scope::ProfileState as State;
use crate::AppState;
use rusqlite::OptionalExtension;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Serialize)]
pub struct VoiceStatus {
    /// False on phones, which record instead.
    pub offered: bool,
    pub state: PackState,
    pub size_bytes: u64,
    /// How the voice is named in a credit.
    pub model: &'static str,
    pub speakers: &'static [Speaker],
}

#[tauri::command]
pub async fn studio_voice_status(pack: tauri::State<'_, VoicePack>) -> Result<VoiceStatus, String> {
    let status = pack.files.status().await.map_err(|e| e.to_string())?;
    Ok(VoiceStatus {
        offered: cfg!(desktop),
        state: status.state,
        size_bytes: status.size_bytes,
        model: voice::MODEL_NAME,
        speakers: &voice::SPEAKERS,
    })
}

#[tauri::command]
pub async fn studio_voice_install(
    app: AppHandle,
    pack: tauri::State<'_, VoicePack>,
    allow_metered: bool,
) -> Result<InstallOutcome, String> {
    if !cfg!(desktop) {
        return Err("Studio's voices work on computers only".into());
    }
    let client = download::download_client().map_err(|e| e.to_string())?;
    pack.files
        .install(
            &client,
            allow_metered,
            crate::net::search_pack_metered,
            &mut |received| {
                let _ = app.emit(voice::PROGRESS_EVENT, received);
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn studio_voice_cancel(pack: tauri::State<'_, VoicePack>) -> Result<(), String> {
    pack.files.cancel().await;
    Ok(())
}

#[tauri::command]
pub async fn studio_voice_remove(pack: tauri::State<'_, VoicePack>) -> Result<(), String> {
    pack.remove().await.map_err(|e| e.to_string())
}

/// Says one sentence and returns it as a WAV file. A sentence said before by
/// the same speaker comes back without computing it again.
#[tauri::command]
pub async fn studio_speak(
    app: AppHandle,
    state: State<'_, AppState>,
    speaker: String,
    text: String,
) -> Result<tauri::ipc::Response, String> {
    let speaker = voice::speaker(&speaker).ok_or("unknown voice")?;
    let text = text.trim().to_string();
    if text.is_empty() || text.chars().count() > voice::MAX_TEXT {
        return Err("a sentence needs 1 to 1200 characters".into());
    }
    let key = voice::key(speaker, &text);
    let lookup = key.clone();
    let known = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.sound.find",
            move |db| {
                db.conn()
                    .query_row(
                        "SELECT cid FROM studio_sounds WHERE key=?1",
                        [lookup],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    if let Some(cid) = known {
        if let Ok(sound) = content::get_bytes(&state.content_node, &cid).await {
            return Ok(tauri::ipc::Response::new(sound));
        }
    }
    let sound = say(&app, speaker, text).await?;
    let stored = content::add_bytes(&state.content_node, &sound)
        .await
        .map_err(|e| e.to_string())?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "studio.sound.keep",
            move |db| {
                // Losing one under storage pressure only means saying it again.
                storage::upsert_pin(db.conn(), &stored.hash, "cache", stored.size, true)?;
                db.conn()
                    .execute(
                        "INSERT OR REPLACE INTO studio_sounds(key,cid) VALUES(?1,?2)",
                        [&key, &stored.hash],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(())
            },
        )
        .await?;
    storage::maybe_evict(&state.content_node, &state.db).await;
    Ok(tauri::ipc::Response::new(sound))
}

#[cfg(desktop)]
async fn say(app: &AppHandle, speaker: &'static Speaker, text: String) -> Result<Vec<u8>, String> {
    use tauri::Manager;
    if !app.state::<VoicePack>().files.installed() {
        return Err("the voice is not installed".into());
    }
    let worker = app.clone();
    let sound = tauri::async_runtime::spawn_blocking(move || {
        worker.state::<VoicePack>().speak(speaker, &text)
    })
    .await
    .map_err(|e| e.to_string())??;
    let idle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(voice::IDLE).await;
        idle.state::<VoicePack>().close_if_idle();
    });
    Ok(sound)
}

#[cfg(mobile)]
async fn say(_: &AppHandle, _: &'static Speaker, _: String) -> Result<Vec<u8>, String> {
    Err("Studio's voices work on computers only".into())
}
