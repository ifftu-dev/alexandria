//! IPC commands for the unified per-profile settings store.
//!
//! The frontend mirrors the registry via [`list_settings`] at
//! mount and listens for the `settings-changed` event on every
//! write so multiple windows stay in sync.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::executor::DatabaseWorkload;
use crate::notifications;
use crate::profile::scope::ProfileLease;
use crate::profile::scope::ProfileState as State;
use crate::settings::plugin_automation_keys::PLUGINS_SAFE_MODE;
use crate::settings::{
    policy::{self, ResetPolicy},
    registry::SettingEntry,
    store::{BulkResetOutcome, BulkResetSnapshotItem, BulkUndoOutcome, SettingsError},
    SettingsStore,
};
use crate::AppState;

#[derive(Clone, Serialize)]
struct SettingsChangedEvent<'a> {
    /// Single key that changed, or `null` if a full refresh is needed.
    key: Option<&'a str>,
}

pub(super) fn emit_changed(app: &AppHandle, key: Option<&str>) {
    // Safe mode decides which plugins may hold a grant. Before the event, so
    // a host that may keep its grant records it again after this.
    if key == Some(PLUGINS_SAFE_MODE.key) {
        crate::media_grants::revoke();
    }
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
    if keys.iter().any(|key| key.starts_with("presence.")) {
        if let Some(runtime) = app.try_state::<crate::presence::service::Runtime>() {
            runtime.poke();
        }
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

fn ensure_ipc_mutable(key: &str) -> Result<(), String> {
    let key_policy = policy::policy_for_key(key);
    if !key_policy.ipc_mutable {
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
    from_raw_editor: Option<bool>,
    confirmed_relaxation: Option<bool>,
) -> Result<(), String> {
    ensure_ipc_mutable(&key)?;
    let changed_key = key.clone();
    let lease = state.profile_lease();
    let raw_editor = from_raw_editor.unwrap_or(false);
    let confirmed = confirmed_relaxation.unwrap_or(!raw_editor);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.set",
            move |db| {
                crate::profile::scope::setting_allowed(db.conn(), &key)?;
                SettingsStore::set_raw_checked(db.conn(), &key, &value, raw_editor, confirmed)
                    .map_err(map_settings_error)
            },
        )
        .await?;
    emit_changed(&app, Some(&changed_key));
    after_change(&app, lease, vec![changed_key]);
    Ok(())
}

/// Restore the registry default and report whether the reset syncs as a default row.
#[tauri::command]
pub async fn reset_setting(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    from_raw_editor: Option<bool>,
    confirmed_relaxation: Option<bool>,
) -> Result<bool, String> {
    ensure_ipc_mutable(&key)?;
    if policy::policy_for_key(&key).reset_policy == ResetPolicy::Forbidden {
        return Err(format!(
            "setting `{key}` is managed internally and cannot be reset via generic settings IPC"
        ));
    }
    let changed_key = key.clone();
    let lease = state.profile_lease();
    let raw_editor = from_raw_editor.unwrap_or(false);
    let confirmed = confirmed_relaxation.unwrap_or(false);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.reset",
            move |db| {
                SettingsStore::reset_checked(db.conn(), &key, raw_editor, confirmed)
                    .map_err(map_settings_error)
            },
        )
        .await?;
    emit_changed(&app, Some(&changed_key));
    let synced_default = crate::settings::keeps_synced_default(&changed_key);
    after_change(&app, lease, vec![changed_key]);
    Ok(synced_default)
}

/// Transactionally reset a batch of settings for the active profile session.
///
/// Generic bulk reset (`include_protected = false`) skips all protected
/// privacy, security, plugin, AI, sharing, integrity, and skill-graph keys.
/// Relaxing any restriction requires `confirmed_relaxation = true`.
#[tauri::command]
pub async fn reset_settings_bulk(
    app: AppHandle,
    state: State<'_, AppState>,
    keys: Vec<String>,
    include_protected: Option<bool>,
    confirmed_relaxation: Option<bool>,
) -> Result<BulkResetOutcome, String> {
    let lease = state.profile_lease();
    let session_id = lease.session_id().as_str().to_string();
    let include_prot = include_protected.unwrap_or(false);
    let confirmed = confirmed_relaxation.unwrap_or(false);
    let outcome = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.bulk_reset",
            move |db| {
                SettingsStore::bulk_reset(db.conn(), &session_id, &keys, include_prot, confirmed)
                    .map_err(map_settings_error)
            },
        )
        .await?;
    if !outcome.reset_keys.is_empty() {
        emit_changed(&app, None);
        after_change(&app, lease, outcome.reset_keys.clone());
    }
    Ok(outcome)
}

/// Transactionally undo a prior bulk settings reset for the active profile
/// session, aborting atomically if any key was modified since the reset.
#[tauri::command]
pub async fn undo_settings_bulk_reset(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    snapshot: Vec<BulkResetSnapshotItem>,
) -> Result<BulkUndoOutcome, String> {
    let lease = state.profile_lease();
    let active_session_id = lease.session_id().as_str().to_string();
    let outcome = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "settings.bulk_undo",
            move |db| {
                SettingsStore::bulk_undo(db.conn(), &active_session_id, &profile_id, &snapshot)
                    .map_err(map_settings_error)
            },
        )
        .await?;
    if outcome.applied && !outcome.restored_keys.is_empty() {
        emit_changed(&app, None);
        after_change(&app, lease, outcome.restored_keys.clone());
    }
    Ok(outcome)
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
            "automation.reminders",
            "automation.review_queue",
            "automation.consumed_keys",
            "identity.local_did",
            "p2p.relay_registry_cache",
            "unknown.unclassified_key",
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
            "automation.rules",
        ] {
            assert!(
                ensure_ipc_mutable(key).is_ok(),
                "expected generic settings IPC to allow {key}"
            );
        }
    }
}
