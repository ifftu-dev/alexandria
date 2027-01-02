//! IPC commands for cross-device sync.
//!
//! Exposes the sync system to the frontend:
//!   - Device management (register, list, rename, remove)
//!   - Sync status and history
//!   - Manual sync trigger
//!   - Auto-sync toggle

use crate::profile::scope::ProfileState as State;

use crate::db::executor::DatabaseWorkload;
use crate::domain::sync::{
    BackupExportResult, BackupInspectResult, BackupRestoreResult, DeviceInfo,
    RestoredHoldReleaseApproval, RestoredLocalHoldEntry, SyncCategoryId, SyncCategoryPolicy,
    SyncConflict, SyncConflictChoice, SyncConflictStrategy, SyncHistoryEntry, SyncPeerOutcome,
    SyncResult, SyncStatus,
};
use crate::p2p::device_sync::SyncRequest;
use crate::p2p::sync;
use crate::p2p::sync::backup;
use crate::profile::scope::ProfileLease;
use crate::AppState;
use tauri::{AppHandle, Manager};

/// Get information about the local device.
///
/// Returns the device record for this node. Creates one if it
/// doesn't exist yet (auto-registers on first call).
#[tauri::command]
pub async fn sync_get_device_info(state: State<'_, AppState>) -> Result<DeviceInfo, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.device-info",
            move |db| {
                let device_id = sync::get_or_create_local_device(db.conn(), std::env::consts::OS)?;
                sync::get_device(db.conn(), &device_id)
            },
        )
        .await
}

/// Set a user-friendly name for the local device.
#[tauri::command]
pub async fn sync_set_device_name(state: State<'_, AppState>, name: String) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.device-name.set",
            move |db| {
                let device_id = db
                    .conn()
                    .query_row("SELECT id FROM devices WHERE is_local = 1", [], |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(|e| format!("no local device registered: {e}"))?;
                db.conn()
                    .execute(
                        "UPDATE devices SET device_name = ?1 WHERE id = ?2",
                        rusqlite::params![name, device_id],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(())
            },
        )
        .await
}

/// List all known devices (local + remote).
#[tauri::command]
pub async fn sync_list_devices(state: State<'_, AppState>) -> Result<Vec<DeviceInfo>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.devices.list",
            move |db| sync::list_devices(db.conn()),
        )
        .await
}

/// Remove a remote device and its sync state.
///
/// Cannot remove the local device.
#[tauri::command]
pub async fn sync_remove_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.device.remove",
            move |db| sync::remove_device(db.conn(), &device_id),
        )
        .await
}

/// Get the current sync status.
///
/// Returns device count, queue length, last sync time, and
/// per-device sync summaries.
#[tauri::command]
pub async fn sync_status(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    let connected = match state.p2p_node.lock().await.as_ref() {
        Some(node) => node.connected_peers().await.unwrap_or_default(),
        None => Vec::new(),
    };
    let connected = connected.into_iter().collect();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.status",
            move |db| sync::get_sync_status(db.conn(), &connected),
        )
        .await
}

/// Manually trigger a sync with every paired device.
///
/// Dials each paired peer over `/alexandria/sync/1.0`, exchanges sealed
/// payloads, and merges what comes back (LWW). Returns an aggregate
/// [`SyncResult`] across all peers. Peers that are offline or
/// unreachable are skipped (logged), not fatal.
#[tauri::command]
pub async fn sync_now(app: AppHandle, state: State<'_, AppState>) -> Result<SyncResult, String> {
    let started = std::time::Instant::now();

    // Snapshot the paired peers up front, then release the DB lock
    // before any network I/O.
    let targets = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.targets",
            move |db| {
                backup::ensure_sync_policy_readable(db.conn())?;
                sync::prune_delivered_queue(db.conn()).ok();
                sync_targets(db.conn())
            },
        )
        .await?;

    let mut total = SyncResult {
        rows_sent: 0,
        rows_received: 0,
        rows_merged: 0,
        table_stats: vec![],
        duration_ms: 0,
        peer_outcomes: vec![],
        conflicts_detected: 0,
    };

    for target in targets {
        match sync_one_peer(
            &app,
            state.profile_lease(),
            DatabaseWorkload::Learner,
            &state.p2p_node,
            &target.peer_id,
            &target.shared_key,
            &target.addresses,
        )
        .await
        {
            Ok(r) => {
                total.rows_sent += r.rows_sent;
                total.rows_received += r.rows_received;
                total.rows_merged += r.rows_merged;
                total.conflicts_detected += r.conflicts_detected;
                total.peer_outcomes.push(SyncPeerOutcome {
                    device_id: target.device_id,
                    device_name: target.device_name,
                    peer_id: target.peer_id,
                    status: "synced".to_string(),
                    rows_sent: r.rows_sent,
                    rows_received: r.rows_received,
                    rows_merged: r.rows_merged,
                    conflicts_detected: r.conflicts_detected,
                    error: None,
                });
            }
            Err(e) => {
                log::warn!("sync: peer {} skipped: {e}", target.peer_id);
                let is_offline = e.contains("not running")
                    || e.contains("DialFailure")
                    || e.contains("ConnectionClosed")
                    || e.contains("timeout")
                    || e.contains("Timeout")
                    || e.contains("unreachable");
                total.peer_outcomes.push(SyncPeerOutcome {
                    device_id: target.device_id,
                    device_name: target.device_name,
                    peer_id: target.peer_id,
                    status: if is_offline { "offline" } else { "error" }.to_string(),
                    rows_sent: 0,
                    rows_received: 0,
                    rows_merged: 0,
                    conflicts_detected: 0,
                    error: Some(e),
                });
            }
        }
    }

    total.duration_ms = started.elapsed().as_millis() as i64;
    Ok(total)
}

/// A paired peer worth syncing.
struct SyncTarget {
    device_id: String,
    device_name: Option<String>,
    peer_id: String,
    shared_key: [u8; 32],
    addresses: Vec<String>,
}

/// Snapshot the paired peers worth syncing.
fn sync_targets(conn: &rusqlite::Connection) -> Result<Vec<SyncTarget>, String> {
    let mut out = Vec::new();
    for (device_id, peer_id) in sync::list_paired_peers(conn)? {
        let Some(shared_key) = sync::get_pair_key(conn, &peer_id)? else {
            continue;
        };
        let device_name: Option<String> = conn
            .query_row(
                "SELECT device_name FROM devices WHERE id = ?1",
                rusqlite::params![device_id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let addresses: Vec<String> = conn
            .query_row(
                "SELECT addresses FROM peers WHERE peer_id = ?1",
                rusqlite::params![peer_id],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        out.push(SyncTarget {
            device_id,
            device_name,
            peer_id,
            shared_key,
            addresses,
        });
    }
    Ok(out)
}

/// Background auto-sync driver: if the device-local auto-sync toggle is
/// on, run one sync exchange with every paired peer. Invoked from the
/// app's periodic queue loop. Returns rows merged across all peers.
pub(crate) async fn auto_sync_all(
    app: &AppHandle,
    lease: &ProfileLease,
    node: &crate::commands::pairing::NodeHandle,
) -> usize {
    let targets = match app
        .state::<AppState>()
        .db_executor
        .execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "sync.auto-targets",
            move |db| {
                if sync::is_auto_sync_enabled(db.conn()) {
                    backup::ensure_sync_policy_readable(db.conn())?;
                    sync_targets(db.conn())
                } else {
                    Ok(Vec::new())
                }
            },
        )
        .await
    {
        Ok(targets) => targets,
        Err(e) => {
            log::debug!("auto-sync: target query failed: {e}");
            return 0;
        }
    };

    let mut merged = 0usize;
    for target in targets {
        match sync_one_peer(
            app,
            lease.clone(),
            DatabaseWorkload::Background,
            node,
            &target.peer_id,
            &target.shared_key,
            &target.addresses,
        )
        .await
        {
            Ok(r) => merged += r.rows_merged.max(0) as usize,
            Err(e) => log::debug!("auto-sync: peer {} skipped: {e}", target.peer_id),
        }
    }
    merged
}

/// Run a single already-paired sync exchange (no pairing handshake).
async fn sync_one_peer(
    app: &AppHandle,
    lease: ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &crate::commands::pairing::NodeHandle,
    peer_id: &str,
    key: &[u8; 32],
    addrs: &[String],
) -> Result<SyncResult, String> {
    let started = std::time::Instant::now();

    let key_for_payload = *key;
    let (device_id, stake_address, sealed) = app
        .state::<AppState>()
        .db_executor
        .execute(workload, lease.clone(), "sync.payload.build", move |db| {
            let device_id = sync::get_or_create_local_device(db.conn(), std::env::consts::OS)?;
            let stake = sync::local_stake_address(db.conn())?.ok_or("no local identity")?;
            let payload = sync::build_sync_payload(db.conn())?;
            Ok((
                device_id,
                stake,
                sync::seal_payload(&key_for_payload, &payload)?,
            ))
        })
        .await?;

    let peer: libp2p::PeerId = peer_id.parse().map_err(|e| format!("bad peer id: {e}"))?;
    let multiaddrs: Vec<libp2p::Multiaddr> = addrs.iter().filter_map(|a| a.parse().ok()).collect();
    let request = SyncRequest {
        device_id,
        stake_address,
        sealed,
        pairing: None,
    };

    let response = crate::commands::pairing::exchange(node_handle, peer, multiaddrs, request)
        .await
        .map_err(|e| e.to_string())?;

    crate::commands::pairing::finish_exchange(app, lease, workload, peer_id, key, response, started)
        .await
}

/// Toggle automatic background sync.
///
/// When enabled, the node will periodically sync with all known
/// remote devices (every 60 seconds when peers are online).
#[tauri::command]
pub async fn sync_set_auto(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.auto.set",
            move |db| sync::set_auto_sync(db.conn(), enabled),
        )
        .await?;
    log::info!("sync: auto-sync set to {enabled}");
    Ok(())
}

/// Get sync history (recent sync events).
#[tauri::command]
pub async fn sync_history(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Vec<SyncHistoryEntry>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.history",
            move |db| sync::get_sync_history(db.conn(), limit.unwrap_or(50)),
        )
        .await
}

/// Read the active profile's per-category sync controls.
#[tauri::command]
pub async fn sync_get_category_policy(
    state: State<'_, AppState>,
) -> Result<SyncCategoryPolicy, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.category-policy.get",
            move |db| backup::get_category_policy(db.conn()),
        )
        .await
}

/// Update the active profile's per-category sync controls.
#[tauri::command]
pub async fn sync_set_category_policy(
    app: AppHandle,
    state: State<'_, AppState>,
    policy: SyncCategoryPolicy,
) -> Result<SyncCategoryPolicy, String> {
    let saved = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.category-policy.set",
            move |db| backup::set_category_policy(db.conn(), &policy),
        )
        .await?;
    crate::commands::settings::emit_changed(&app, Some(backup::setting_keys::SYNC_CATEGORIES.key));
    Ok(saved)
}

/// Read this device's conflict handling strategy.
#[tauri::command]
pub async fn sync_get_conflict_strategy(
    state: State<'_, AppState>,
) -> Result<SyncConflictStrategy, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.conflict-strategy.get",
            move |db| backup::get_conflict_strategy(db.conn()),
        )
        .await
}

/// Update this device's conflict handling strategy.
#[tauri::command]
pub async fn sync_set_conflict_strategy(
    app: AppHandle,
    state: State<'_, AppState>,
    strategy: SyncConflictStrategy,
) -> Result<SyncConflictStrategy, String> {
    let saved = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.conflict-strategy.set",
            move |db| backup::set_conflict_strategy(db.conn(), strategy),
        )
        .await?;
    crate::commands::settings::emit_changed(
        &app,
        Some(backup::setting_keys::SYNC_CONFLICT_STRATEGY.key),
    );
    Ok(saved)
}

/// List unresolved setting conflicts recorded on this device.
#[tauri::command]
pub async fn sync_list_conflicts(state: State<'_, AppState>) -> Result<Vec<SyncConflict>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.conflicts.list",
            move |db| backup::list_conflicts(db.conn()),
        )
        .await
}

/// Resolve a pending setting conflict by keeping local or applying remote.
///
/// Refuses stale resolutions if either the local value/revision or the
/// remote conflict changed after review.
#[tauri::command]
pub async fn sync_resolve_conflict(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    choice: SyncConflictChoice,
    expected_local_value: String,
    expected_remote_value: String,
    expected_revision: String,
) -> Result<Vec<SyncConflict>, String> {
    let lease = state.profile_lease();
    let (changed, remaining) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "sync.conflicts.resolve",
            move |db| {
                let changed = backup::resolve_conflict(
                    db.conn(),
                    &key,
                    choice,
                    &expected_local_value,
                    &expected_remote_value,
                    &expected_revision,
                )?;
                let remaining = backup::list_conflicts(db.conn())?;
                Ok((changed, remaining))
            },
        )
        .await?;
    if let Some(changed_key) = changed {
        crate::commands::settings::emit_changed(&app, Some(&changed_key));
        crate::commands::settings::after_change(&app, lease, vec![changed_key]);
    }
    Ok(remaining)
}

/// Export an encrypted preference backup for the active profile.
///
/// Uses Argon2id + HKDF-SHA256 + AES-256-GCM. Never includes grants, secrets,
/// or device layouts.
#[tauri::command]
pub async fn sync_export_preference_backup(
    state: State<'_, AppState>,
    passphrase: String,
    categories: Option<Vec<SyncCategoryId>>,
) -> Result<BackupExportResult, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.backup.export",
            move |db| {
                backup::export_preference_backup(db.conn(), &passphrase, categories.as_deref())
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Decrypt, verify, and diff an encrypted preference backup against the active
/// profile's current settings without modifying anything.
#[tauri::command]
pub async fn sync_inspect_preference_backup(
    state: State<'_, AppState>,
    bundle_json: String,
    passphrase: String,
) -> Result<BackupInspectResult, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.backup.inspect",
            move |db| {
                backup::inspect_preference_backup(db.conn(), &bundle_json, &passphrase)
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Selectively restore verified preferences from an encrypted backup bundle.
#[tauri::command]
pub async fn sync_restore_preference_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    bundle_json: String,
    passphrase: String,
    selected_keys: Vec<String>,
) -> Result<BackupRestoreResult, String> {
    let lease = state.profile_lease();
    let result = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "sync.backup.restore",
            move |db| {
                backup::restore_preference_backup(
                    db.conn(),
                    &bundle_json,
                    &passphrase,
                    &selected_keys,
                )
                .map_err(|e| e.to_string())
            },
        )
        .await?;
    if !result.applied_keys.is_empty() {
        crate::commands::settings::emit_changed(&app, None);
        crate::commands::settings::after_change(&app, lease, result.applied_keys.clone());
    }
    Ok(result)
}

/// List restored preferences currently held locally pending explicit sync review.
#[tauri::command]
pub async fn sync_list_restored_holds(
    state: State<'_, AppState>,
) -> Result<Vec<RestoredLocalHoldEntry>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.restored-holds.list",
            move |db| backup::list_restored_holds(db.conn()),
        )
        .await
}

/// Explicitly release selected restored preferences from local hold so they
/// participate in cross-device sync. Each approval is bound to the reviewed
/// effective value and revision; if any item is stale, no holds are released.
#[tauri::command]
pub async fn sync_release_restored_holds(
    app: AppHandle,
    state: State<'_, AppState>,
    approvals: Vec<RestoredHoldReleaseApproval>,
) -> Result<Vec<RestoredLocalHoldEntry>, String> {
    let (released, remaining) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sync.restored-holds.release",
            move |db| backup::release_restored_holds(db.conn(), &approvals),
        )
        .await?;
    if !released.is_empty() {
        crate::commands::settings::emit_changed(
            &app,
            Some(backup::setting_keys::SYNC_RESTORED_LOCAL_HOLD.key),
        );
    }
    Ok(remaining)
}
