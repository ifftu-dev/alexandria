//! IPC commands for the unified per-profile settings store.
//!
//! The frontend mirrors the registry via [`list_settings`] at
//! mount and listens for the `settings-changed` event on every
//! write so multiple windows stay in sync.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::db::executor::DatabaseWorkload;
use crate::notifications;
use crate::profile::scope::ProfileLease;
use crate::profile::scope::ProfileState as State;
use crate::settings::{registry::SettingEntry, store::SettingsError, SettingsStore};
use crate::AppState;

#[derive(Clone, Serialize)]
struct SettingsChangedEvent<'a> {
    /// Single key that changed, or `null` if a full refresh is needed.
    key: Option<&'a str>,
}

pub(super) fn emit_changed(app: &AppHandle, key: Option<&str>) {
    let _ = app.emit("settings-changed", SettingsChangedEvent { key });
}

/// Some settings reach outside the store. Push eligibility follows the
/// organisations switch, and the Android notification channel follows the
/// profile language. Both run in the background so the write returns at
/// once; an offline push removal stays pending and retries. Runs after a
/// local write and after settings sync applied rows from another device.
pub(crate) fn after_change(app: &AppHandle, lease: ProfileLease, keys: Vec<String>) {
    if keys.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = notifications::follow_settings(&app, lease, &keys).await {
            log::warn!("push reconcile after {keys:?} changed failed: {e}");
        }
    });
}

fn map_settings_error(e: SettingsError) -> String {
    e.to_string()
}

/// Internal state keys managed exclusively by dedicated domain commands
/// (`commands::sync`, `credentials::disclosure`). Generic `set_setting` and
/// `reset_setting` IPC calls must never overwrite or clear them.
const IPC_PROTECTED_KEYS: &[&str] = &[
    crate::p2p::sync::backup::setting_keys::SYNC_RESTORED_LOCAL_HOLD.key,
    crate::p2p::sync::backup::setting_keys::SYNC_PENDING_CONFLICTS.key,
    crate::credentials::disclosure::settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY.key,
];

fn ensure_ipc_mutable(key: &str) -> Result<(), String> {
    if IPC_PROTECTED_KEYS.contains(&key) {
        return Err(format!(
            "setting `{key}` is managed internally and cannot be modified or reset via generic settings IPC"
        ));
    }
    Ok(())
}

/// Return every registered setting with its current value, default
/// value, and metadata. Refused while no profile is unlocked.
#[tauri::command]
pub async fn list_settings(state: State<'_, AppState>) -> Result<Vec<SettingEntry>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "settings.list",
            |db| SettingsStore::list_all(db.conn()).map_err(map_settings_error),
        )
        .await
}

/// Persist a single setting. The key MUST be one declared in
/// `settings::registry::keys`; unknown keys are rejected. Emits
/// `settings-changed` so every window updates.
#[tauri::command]
pub async fn set_setting(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    ensure_ipc_mutable(&key)?;
    let changed_key = key.clone();
    let lease = state.profile_lease();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.set",
            move |db| SettingsStore::set_raw(db.conn(), &key, &value).map_err(map_settings_error),
        )
        .await?;
    emit_changed(&app, Some(&changed_key));
    after_change(&app, lease, vec![changed_key]);
    Ok(())
}

/// Delete the override for a key, restoring the registry default.
#[tauri::command]
pub async fn reset_setting(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    ensure_ipc_mutable(&key)?;
    let changed_key = key.clone();
    let lease = state.profile_lease();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.reset",
            move |db| SettingsStore::reset(db.conn(), &key).map_err(map_settings_error),
        )
        .await?;
    emit_changed(&app, Some(&changed_key));
    after_change(&app, lease, vec![changed_key]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_settings_ipc_rejects_internal_sync_and_disclosure_keys() {
        for key in [
            "sync.restored_local_hold",
            "sync.pending_conflicts",
            "privacy.credential_disclosure_history",
        ] {
            let err = ensure_ipc_mutable(key)
                .expect_err(&format!("expected generic settings IPC to reject {key}"));
            assert!(
                err.contains(key),
                "error should mention rejected key `{key}`: {err}"
            );
        }
    }

    #[test]
    fn generic_settings_ipc_allows_user_editable_keys() {
        for key in [
            "ui.theme",
            "ai.local_only",
            "notifications.quiet_hours_enabled",
            "privacy.credential_stopped_ids",
            "dashboard.widget_config",
        ] {
            assert!(
                ensure_ipc_mutable(key).is_ok(),
                "expected generic settings IPC to allow {key}"
            );
        }
    }
}
