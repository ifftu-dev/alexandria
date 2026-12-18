//! Tauri commands for live calls, on every platform.
//!
//! All commands operate through the `TutoringManager` in `AppState`. Room
//! creation/joining requires the iroh content node to be running (it
//! provides the shared QUIC endpoint, gossip, and live instances). What a
//! platform cannot do (share a screen, switch cameras, change the audio
//! route mid-call) the manager refuses with a message for the learner.

use crate::profile::scope::ProfileState as State;
use crate::tutoring::call_kind::CallKind;
pub use crate::tutoring::manager::{DeviceCheckResult, DeviceList};
use crate::tutoring::manager::{Network, RoomRequest};
use crate::tutoring::media::DeviceSelection;
use crate::tutoring::records::ProfileRecords;
use rusqlite::params;
use serde::Serialize;

use crate::db::executor::DatabaseWorkload;
use crate::AppState;

/// Summary of a tutoring session from the database.
#[derive(Debug, Clone, Serialize)]
pub struct TutoringSessionInfo {
    pub id: String,
    pub title: String,
    pub ticket: Option<String>,
    pub status: String,
    pub created_at: String,
    pub ended_at: Option<String>,
    /// What the call is for; see [`CallKind`].
    pub kind: CallKind,
    /// The classroom, interview or plugin element the call belongs to.
    pub context_id: Option<String>,
    /// Who opened the room: this profile when it hosted (with its DID), else
    /// the name the host announced in the call, once heard.
    #[serde(default)]
    pub host: Option<crate::domain::people::PersonRef>,
    /// Other names announced in the call, without the host.
    #[serde(default)]
    pub participants: Vec<crate::domain::people::PersonRef>,
}

/// The unlocked profile's database, for a call's session rows.
pub(crate) fn records(state: &State<'_, AppState>) -> ProfileRecords {
    ProfileRecords {
        executor: state.db_executor.clone(),
        profiles: state.profile_operations.clone(),
        session: state.profile_lease().session_id().clone(),
    }
}

/// The iroh node a call rides on.
pub(crate) async fn network(state: &State<'_, AppState>) -> Result<Network, String> {
    let content_node = &state.content_node;
    let endpoint = content_node
        .endpoint()
        .await
        .ok_or("iroh node not running")?;
    let gossip = content_node.gossip().await.ok_or("gossip not available")?;
    let live = content_node.live().await.ok_or("live not available")?;
    Ok(Network {
        endpoint,
        gossip,
        live,
    })
}

#[derive(serde::Deserialize, Default)]
pub struct InitialMedia {
    camera: bool,
    microphone: bool,
}

/// Create a new tutoring room (host).
///
/// Starts with both capture devices off, creates a gossip topic, and returns
/// a serialized room ticket that others can use to join.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn tutoring_create_room(
    title: String,
    display_name: Option<String>,
    camera_id: Option<String>,
    mic_id: Option<String>,
    speaker_id: Option<String>,
    media: Option<InitialMedia>,
    kind: Option<String>,
    context_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<TutoringSessionInfo, String> {
    let kind = CallKind::parse(kind.as_deref())?;
    // Same gate as join: the host opens the same devices.
    let media = media.unwrap_or_default();
    crate::av_permissions::ensure(media.camera, media.microphone).await?;
    log::info!("[cmd] tutoring_create_room: start");
    let network = network(&state).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    let request = RoomRequest {
        session_id: session_id.clone(),
        title: title.clone(),
        display_name: call_name(&state, display_name)
            .await
            .unwrap_or_else(|| title.clone()),
        kind,
        context_id: context_id.clone(),
        devices: DeviceSelection {
            start_camera_off: !media.camera,
            start_microphone_off: !media.microphone,
            camera_index: camera_id,
            mic_device_id: mic_id,
            speaker_device_id: speaker_id,
        },
        classroom_call: None,
    };
    let ticket = state
        .tutoring
        .create_room(request, network, &records(&state))
        .await?;
    log::info!("[cmd] tutoring_create_room: done, returning to frontend");
    Ok(TutoringSessionInfo {
        id: session_id,
        title,
        ticket: Some(ticket),
        status: "active".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        ended_at: None,
        kind,
        context_id,
        host: None,
        participants: Vec::new(),
    })
}

/// Join an existing tutoring room using a ticket.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn tutoring_join_room(
    ticket: String,
    title: Option<String>,
    display_name: Option<String>,
    camera_id: Option<String>,
    mic_id: Option<String>,
    speaker_id: Option<String>,
    media: Option<InitialMedia>,
    kind: Option<String>,
    context_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<TutoringSessionInfo, String> {
    let kind = CallKind::parse(kind.as_deref())?;
    let records = records(&state);
    state
        .tutoring
        .check_join_kind(&records, &ticket, kind)
        .await?;
    crate::tutoring::presence::check_join(&state, &ticket).await?;
    log::info!("[cmd] tutoring_join_room: start");
    // First consumption of the camera and microphone on this path: ask now,
    // not at app launch, and refuse cleanly rather than abort inside cpal.
    let media = media.unwrap_or_default();
    crate::av_permissions::ensure(media.camera, media.microphone).await?;
    let network = network(&state).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    let title = title.unwrap_or_else(|| "Joined session".into());
    let request = RoomRequest {
        session_id: session_id.clone(),
        title: title.clone(),
        display_name: call_name(&state, display_name)
            .await
            .unwrap_or_else(|| title.clone()),
        kind,
        context_id: context_id.clone(),
        devices: DeviceSelection {
            start_camera_off: !media.camera,
            start_microphone_off: !media.microphone,
            camera_index: camera_id,
            mic_device_id: mic_id,
            speaker_device_id: speaker_id,
        },
        classroom_call: None,
    };
    let resolved_ticket = state
        .tutoring
        .join_room(request, &ticket, network, &records)
        .await?;
    log::info!("[cmd] tutoring_join_room: done, returning to frontend");
    Ok(TutoringSessionInfo {
        id: session_id,
        title,
        ticket: Some(resolved_ticket),
        status: "active".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        ended_at: None,
        kind,
        context_id,
        host: None,
        participants: Vec::new(),
    })
}

/// Leave the current tutoring room.
#[tauri::command]
pub async fn tutoring_leave_room(state: State<'_, AppState>) -> Result<(), String> {
    state.tutoring.leave_room(&records(&state)).await
}

/// Toggle camera on/off.
#[tauri::command]
pub async fn tutoring_toggle_video(
    enable: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    if enable {
        crate::av_permissions::ensure(true, false).await?;
    }
    state.tutoring.toggle_video(enable).await
}

/// Toggle microphone on/off.
#[tauri::command]
pub async fn tutoring_toggle_audio(
    enable: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    if enable {
        crate::av_permissions::ensure(false, true).await?;
    }
    state.tutoring.toggle_audio(enable).await
}

/// Use a different camera for the rest of the session, switching now if
/// the camera is on. Returns the name of the camera in use.
#[tauri::command]
pub async fn tutoring_set_camera(
    camera_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    state.tutoring.set_camera(camera_id).await
}

/// Move the call's audio to other devices, where the platform allows it
/// mid-call.
#[tauri::command]
pub async fn tutoring_set_audio_devices(
    mic_id: Option<String>,
    speaker_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.tutoring.set_audio_devices(mic_id, speaker_id).await
}

/// Toggle screen sharing on/off.
#[tauri::command]
pub async fn tutoring_toggle_screen_share(
    enable: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.tutoring.toggle_screen_share(enable).await
}

/// Send a chat message to all peers in the current room.
#[tauri::command]
pub async fn tutoring_send_chat(text: String, state: State<'_, AppState>) -> Result<(), String> {
    state.tutoring.send_chat(text).await
}

/// Share a participant-controlled on-device transcript segment with the room.
#[tauri::command]
pub async fn tutoring_send_transcript(
    text: String,
    confidence: Option<f64>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.tutoring.send_transcript(text, confidence).await
}

/// Broadcast an interview signal to the call: the panel's question marker,
/// or the candidate's answer timing or second voice.
#[tauri::command]
pub async fn tutoring_send_interview_signal(
    signal: crate::tutoring::interview_signal::InterviewSignal,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.tutoring.send_interview_signal(signal).await
}

/// Announce this device's own interview choices to the call, now and again
/// while it runs. Each host records them against the participant they name,
/// and only from this device.
#[tauri::command]
pub async fn tutoring_send_interview_consent(
    subject: crate::tutoring::interview_consent::ConsentSubject,
    choices: crate::tutoring::interview_consent::ConsentChoices,
    opening_id: Option<uuid::Uuid>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let holder = if matches!(
        subject,
        crate::tutoring::interview_consent::ConsentSubject::Candidate
    ) {
        Some(
            crate::credentials::Issuer::from_keystore(&state.keystore)
                .await
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    state
        .tutoring
        .send_interview_consent(subject, choices, opening_id, holder.as_ref())
        .await
}

/// Turn on voice checks for the candidate's interview integrity check: the
/// call's microphone stream is listened to for voice onsets, never recorded
/// or transcribed. Refused unless the check is an interview's, still running,
/// and its microphone consent is recorded.
#[tauri::command]
pub async fn sentinel_voice_listen(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sentinel.voice-listen",
            move |db| crate::sentinel::voice_activity::may_listen(db.conn(), &session_id),
        )
        .await?;
    state.tutoring.set_voice_listening(true).await
}

/// Turn voice checks off.
#[tauri::command]
pub async fn sentinel_voice_stop(state: State<'_, AppState>) -> Result<(), String> {
    state.tutoring.set_voice_listening(false).await
}

/// Get the current session status (or null if not in a session).
#[tauri::command]
pub async fn tutoring_status(
    state: State<'_, AppState>,
) -> Result<Option<crate::tutoring::manager::SessionStatus>, String> {
    Ok(state.tutoring.status().await)
}

/// Get peers in the current room.
#[tauri::command]
pub async fn tutoring_peers(
    state: State<'_, AppState>,
) -> Result<Vec<crate::tutoring::manager::TutoringPeer>, String> {
    Ok(state.tutoring.peers().await)
}

/// List all tutoring sessions from the database.
#[tauri::command]
pub async fn tutoring_list_sessions(
    state: State<'_, AppState>,
) -> Result<Vec<TutoringSessionInfo>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "tutoring.list-sessions",
            |db| {
                let mut stmt = db
                    .conn()
                    .prepare(
                        "SELECT id, title, ticket, status, created_at, ended_at, kind, context_id,
                             host_did, host_display_name, participant_names_json
                         FROM tutoring_sessions
                         ORDER BY created_at DESC
                         LIMIT 50",
                    )
                    .map_err(|e| e.to_string())?;

                let sessions = stmt
                    .query_map(params![], |row| {
                        Ok(TutoringSessionInfo {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            ticket: row.get(2)?,
                            status: row.get(3)?,
                            created_at: row.get(4)?,
                            ended_at: row.get(5)?,
                            kind: CallKind::parse(row.get::<_, Option<String>>(6)?.as_deref())
                                .unwrap_or(CallKind::Tutoring),
                            context_id: row.get(7)?,
                            host: session_host(row.get(8)?, row.get(9)?),
                            participants: row
                                .get::<_, Option<String>>(10)?
                                .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
                                .unwrap_or_default()
                                .into_iter()
                                .map(|name| crate::domain::people::PersonRef {
                                    display_name: Some(name),
                                    ..Default::default()
                                })
                                .collect(),
                        })
                    })
                    .map_err(|e| e.to_string())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                Ok(sessions)
            },
        )
        .await
}

/// The name this device announces in a call: the one typed for it, else the
/// profile's display name, else its `@username` (never for a private
/// profile, which publishes no username).
pub(crate) async fn call_name(
    state: &State<'_, AppState>,
    typed: Option<String>,
) -> Option<String> {
    if let Some(name) = typed.filter(|name| !name.trim().is_empty()) {
        return Some(name);
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "tutoring.call-name",
            |db| {
                let own = crate::domain::people::own_snapshot(db.conn());
                Ok(own
                    .display_name
                    .or_else(|| own.username.map(|username| format!("@{username}"))))
            },
        )
        .await
        .ok()
        .flatten()
}

fn session_host(
    did: Option<String>,
    display_name: Option<String>,
) -> Option<crate::domain::people::PersonRef> {
    (did.is_some() || display_name.is_some()).then_some(crate::domain::people::PersonRef {
        did,
        display_name,
        username: None,
    })
}

/// Check device availability (camera + audio) before joining a session.
///
/// Uses lightweight enumeration only — does NOT start audio streams or
/// camera capture.
#[tauri::command]
pub async fn tutoring_check_devices(
    state: tauri::State<'_, AppState>,
) -> Result<DeviceCheckResult, String> {
    Ok(state.tutoring.check_devices().await)
}

/// Test the selected speaker from the lobby without entering a call.
#[tauri::command]
pub async fn tutoring_test_speaker(
    speaker_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.tutoring.test_speaker(speaker_id).await
}

#[tauri::command]
pub async fn tutoring_open_media_settings(
    camera: bool,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    crate::av_permissions::open_settings(camera)
}

/// List all available audio and camera devices.
#[tauri::command]
pub async fn tutoring_list_devices(
    state: tauri::State<'_, AppState>,
) -> Result<DeviceList, String> {
    Ok(state.tutoring.list_devices().await)
}

/// Get current mic audio level (0.0–1.0) for the VU meter.
///
/// This is a poll-based alternative to the `tutoring:audio-level` Tauri event.
/// The frontend can use either mechanism.
#[tauri::command]
pub async fn tutoring_get_audio_level(state: State<'_, AppState>) -> Result<f32, String> {
    Ok(state.tutoring.get_mic_level().await)
}

/// Get diagnostic info about the current A/V pipeline state for debugging.
#[tauri::command]
pub async fn tutoring_diagnostics(
    state: State<'_, AppState>,
) -> Result<Option<crate::tutoring::manager::SessionDiagnostics>, String> {
    Ok(state.tutoring.diagnostics().await)
}

#[tauri::command]
pub async fn tutoring_host_invitation(
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let endpoint = state
        .content_node
        .endpoint()
        .await
        .ok_or("network unavailable")?
        .id();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "tutoring.host.invitation",
            move |db| {
                crate::tutoring::safety::planned_host_ticket(db.conn(), endpoint)
                    .map_err(|e| e.to_string())
            },
        )
        .await
}
