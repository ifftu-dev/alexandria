//! IPC commands for the guardian activation tracker. See
//! [`crate::guardian_activation`].

use chrono::Utc;

use crate::guardian_activation::{self as activation, GuardianActivation, Pacer};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Every guardian link being made on this device, with whose turn it is.
/// `guardian-activation:changed` says when to ask again.
#[tauri::command]
pub async fn guardian_activation_list(
    state: State<'_, AppState>,
    pacer: tauri::State<'_, Pacer>,
) -> Result<Vec<GuardianActivation>, String> {
    let mut entries = super::with_conn(&state, "guardian.activation.list", |conn| {
        activation::read(conn, Utc::now())
    })
    .await?;
    activation::apply_pace(&mut entries, Utc::now(), pacer.inner());
    Ok(entries)
}

/// The tracker is on screen (`visible`) or not. Sent again every few
/// seconds while it stays on screen.
#[tauri::command]
pub async fn guardian_activation_watch(
    _state: State<'_, AppState>,
    pacer: tauri::State<'_, Pacer>,
    visible: bool,
) -> Result<(), String> {
    pacer.watch(Utc::now(), visible);
    Ok(())
}

/// "Try now" on the adult's side of a pending link.
#[tauri::command]
pub async fn guardian_activation_retry(
    _state: State<'_, AppState>,
    pacer: tauri::State<'_, Pacer>,
    id: String,
) -> Result<(), String> {
    pacer.try_now(&id, Utc::now());
    Ok(())
}
