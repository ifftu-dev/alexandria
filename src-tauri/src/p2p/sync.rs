//! Cross-device sync protocol.
//!
//! Implements private device-to-device synchronization over the P2P
//! network. Unlike gossip (which is public), a sync exchange runs over
//! the `/alexandria/sync/1.0` request-response protocol between two
//! **explicitly paired** devices (see [`crate::crypto::pairing`]).
//!
//! Pairing model: the user pairs a new device by transferring a
//! one-time pairing code (shown on-screen / scanned) out of band. The
//! code carries a fresh 32-byte `shared_key`; both devices persist it
//! against the peer in the `devices` table. Every sync payload is then
//! sealed with AES-256-GCM under that key (on top of the libp2p TLS
//! transport), so a peer that has not completed pairing — even one
//! presenting the same stake address — cannot read or inject rows.
//!
//! Merge strategies:
//!   - **LWW** (last-writer-wins by `updated_at`): the tables in
//!     [`SYNCABLE_TABLES`] (enrollments, element_progress).
//!   - **Notes**: merged by [`crate::notes`], which keeps both texts when a
//!     note was edited on two devices at once.
//!   - **Settings**: per-key LWW over the `sync`-scoped `app_settings`
//!     rows (see `settings_outbound_snapshot` / `settings_apply_inbound`).
//!   - **Derived** (not synced, recomputed locally): reputation_assertions.

#[path = "sync_backup.rs"]
pub mod backup;

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};

use crate::crypto::hash::{blake2b_256, entity_id};
use crate::domain::sync::{
    DeviceInfo, DeviceSyncSummary, SyncCategoryId, SyncHistoryEntry, SyncQueueItem, SyncRow,
    SyncStatus, SyncTableState, SYNCABLE_TABLES,
};

/// The one table in [`SYNCABLE_TABLES`] with a merge of its own.
const NOTES: &str = "notes";

/// HKDF salt for deriving the sync encryption key.
pub const SYNC_KEY_SALT: &str = "alexandria-cross-device-sync-v1";

/// Derive the 32-byte sync encryption key from a wallet signing key.
///
/// Uses HKDF-SHA256 (simplified as HMAC-SHA256 with a fixed salt)
/// to derive a deterministic key from the wallet's Ed25519 private
/// key bytes. Both devices with the same mnemonic will derive the
/// same key.
pub fn derive_sync_key(signing_key_bytes: &[u8]) -> [u8; 32] {
    // HKDF-extract: PRK = HMAC-SHA256(salt, IKM)
    // Simplified: we use blake2b with key material + salt concatenated
    let mut material = Vec::with_capacity(signing_key_bytes.len() + SYNC_KEY_SALT.len());
    material.extend_from_slice(signing_key_bytes);
    material.extend_from_slice(SYNC_KEY_SALT.as_bytes());
    blake2b_256(&material)
}

/// Register the local device in the database.
///
/// Called on first launch or when identity is created. Creates a
/// device record with `is_local = 1` and stores the device_id
/// in `local_identity`.
pub fn register_local_device(
    conn: &Connection,
    device_name: Option<&str>,
    platform: &str,
) -> Result<String, String> {
    let device_id = uuid::Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO devices (id, device_name, platform, is_local) \
         VALUES (?1, ?2, ?3, 1)",
        params![device_id, device_name, platform],
    )
    .map_err(|e| format!("failed to register device: {e}"))?;

    // Update local_identity with our device_id
    conn.execute(
        "UPDATE local_identity SET device_id = ?1 WHERE id = 1",
        params![device_id],
    )
    .map_err(|e| format!("failed to update local_identity device_id: {e}"))?;

    Ok(device_id)
}

/// Get the local device ID, registering if needed.
pub fn get_or_create_local_device(conn: &Connection, platform: &str) -> Result<String, String> {
    // Check if we already have a local device
    let existing: Option<String> = conn
        .query_row("SELECT id FROM devices WHERE is_local = 1", [], |row| {
            row.get(0)
        })
        .ok();

    if let Some(id) = existing {
        return Ok(id);
    }

    register_local_device(conn, None, platform)
}

/// Register a remote device discovered during sync.
pub fn register_remote_device(
    conn: &Connection,
    device_id: &str,
    device_name: Option<&str>,
    platform: Option<&str>,
    peer_id: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO devices (id, device_name, platform, is_local, peer_id) \
         VALUES (?1, ?2, ?3, 0, ?4) \
         ON CONFLICT(id) DO UPDATE SET \
         device_name = COALESCE(?2, devices.device_name), \
         platform = COALESCE(?3, devices.platform), \
         peer_id = COALESCE(?4, devices.peer_id), \
         last_synced = datetime('now')",
        params![device_id, device_name, platform, peer_id],
    )
    .map_err(|e| format!("failed to register remote device: {e}"))?;

    Ok(())
}

/// Get device info by ID.
pub fn get_device(conn: &Connection, device_id: &str) -> Result<DeviceInfo, String> {
    conn.query_row(
        "SELECT id, device_name, platform, first_seen, last_synced, is_local, peer_id \
         FROM devices WHERE id = ?1",
        params![device_id],
        |row| {
            Ok(DeviceInfo {
                id: row.get(0)?,
                device_name: row.get(1)?,
                platform: row.get(2)?,
                first_seen: row.get(3)?,
                last_synced: row.get(4)?,
                is_local: row.get::<_, i64>(5)? == 1,
                peer_id: row.get(6)?,
            })
        },
    )
    .map_err(|e| format!("device not found: {e}"))
}

/// List all known devices.
pub fn list_devices(conn: &Connection) -> Result<Vec<DeviceInfo>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, device_name, platform, first_seen, last_synced, is_local, peer_id \
             FROM devices ORDER BY is_local DESC, first_seen ASC",
        )
        .map_err(|e| e.to_string())?;

    let devices = stmt
        .query_map([], |row| {
            Ok(DeviceInfo {
                id: row.get(0)?,
                device_name: row.get(1)?,
                platform: row.get(2)?,
                first_seen: row.get(3)?,
                last_synced: row.get(4)?,
                is_local: row.get::<_, i64>(5)? == 1,
                peer_id: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(devices)
}

/// Remove a remote device and its sync state.
pub fn remove_device(conn: &Connection, device_id: &str) -> Result<(), String> {
    // Don't allow removing the local device
    let is_local: bool = conn
        .query_row(
            "SELECT is_local FROM devices WHERE id = ?1",
            params![device_id],
            |row| Ok(row.get::<_, i64>(0)? == 1),
        )
        .map_err(|e| format!("device not found: {e}"))?;

    if is_local {
        return Err("cannot remove local device".into());
    }

    conn.execute(
        "DELETE FROM sync_state WHERE device_id = ?1",
        params![device_id],
    )
    .map_err(|e| e.to_string())?;

    conn.execute("DELETE FROM devices WHERE id = ?1", params![device_id])
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Get the sync vector (per-table timestamps) for a remote device.
pub fn get_sync_vector(conn: &Connection, device_id: &str) -> Result<Vec<SyncTableState>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT device_id, table_name, last_synced_at, row_count \
             FROM sync_state WHERE device_id = ?1",
        )
        .map_err(|e| e.to_string())?;

    let states = stmt
        .query_map(params![device_id], |row| {
            Ok(SyncTableState {
                device_id: row.get(0)?,
                table_name: row.get(1)?,
                last_synced_at: row.get(2)?,
                row_count: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(states)
}

/// Note a completed exchange with a paired device: when it happened, and the
/// tables its snapshot carried here. Both sides of an exchange record it.
pub fn record_exchange(
    conn: &Connection,
    peer_id: &str,
    payload: &SyncPayload,
) -> Result<(), String> {
    let now = crate::clock::now_rfc3339();
    let device_id: Option<String> = conn
        .query_row(
            "UPDATE devices SET last_synced = ?2 WHERE peer_id = ?1 AND is_local = 0 \
             RETURNING id",
            params![peer_id, now],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(device_id) = device_id else {
        return Ok(());
    };
    let (policy, _) = backup::ensure_sync_policy_readable(conn)?;
    if !policy.is_enabled(SyncCategoryId::Learning) {
        return Ok(());
    }
    for (table, rows) in &payload.tables {
        if !SYNCABLE_TABLES.contains(&table.as_str()) {
            continue;
        }
        conn.execute(
            "INSERT INTO sync_state (device_id, table_name, last_synced_at, row_count) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(device_id, table_name) DO UPDATE SET \
             last_synced_at = ?3, row_count = ?4",
            params![device_id, table, now, rows.len() as i64],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Enqueue a change for outbound sync.
pub fn enqueue_change(
    conn: &Connection,
    table_name: &str,
    row_id: &str,
    operation: &str,
    row_data: Option<&str>,
    updated_at: &str,
) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO sync_queue (table_name, row_id, operation, row_data, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![table_name, row_id, operation, row_data, updated_at],
    )
    .map_err(|e| e.to_string())?;

    let id = conn.last_insert_rowid();
    Ok(id)
}

/// Get pending sync queue items for a specific device.
///
/// Returns items that have not yet been delivered to the given device.
pub fn get_pending_queue_items(
    conn: &Connection,
    device_id: &str,
    limit: i64,
) -> Result<Vec<SyncQueueItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, table_name, row_id, operation, row_data, updated_at, \
             queued_at, delivered_to \
             FROM sync_queue \
             WHERE delivered_to NOT LIKE '%' || ?1 || '%' \
             ORDER BY queued_at ASC LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;

    let items = stmt
        .query_map(params![device_id, limit], |row| {
            let delivered_json: String = row.get(7)?;
            let delivered: Vec<String> = serde_json::from_str(&delivered_json).unwrap_or_default();
            Ok(SyncQueueItem {
                id: row.get(0)?,
                table_name: row.get(1)?,
                row_id: row.get(2)?,
                operation: row.get(3)?,
                row_data: row.get(4)?,
                updated_at: row.get(5)?,
                queued_at: row.get(6)?,
                delivered_to: delivered,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(items)
}

/// Mark queue items as delivered to a specific device.
pub fn mark_delivered(conn: &Connection, queue_ids: &[i64], device_id: &str) -> Result<(), String> {
    for id in queue_ids {
        // Load current delivered_to, append device_id
        let current_json: String = conn
            .query_row(
                "SELECT delivered_to FROM sync_queue WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;

        let mut delivered: Vec<String> = serde_json::from_str(&current_json).unwrap_or_default();

        if !delivered.contains(&device_id.to_string()) {
            delivered.push(device_id.to_string());
        }

        let new_json = serde_json::to_string(&delivered).unwrap_or_default();
        conn.execute(
            "UPDATE sync_queue SET delivered_to = ?1 WHERE id = ?2",
            params![new_json, id],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Prune sync queue items that have been delivered to all known devices.
pub fn prune_delivered_queue(conn: &Connection) -> Result<i64, String> {
    // Get all remote device IDs
    let mut stmt = conn
        .prepare("SELECT id FROM devices WHERE is_local = 0")
        .map_err(|e| e.to_string())?;

    let device_ids: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    if device_ids.is_empty() {
        return Ok(0);
    }

    // Delete items delivered to ALL devices.
    // Collect all queue IDs and their delivered_to in one pass, then
    // delete the fully-delivered ones in a second pass.
    let mut deleted = 0i64;

    let queue_entries: Vec<(i64, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, delivered_to FROM sync_queue")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };

    for (queue_id, delivered_json) in &queue_entries {
        let delivered: Vec<String> = serde_json::from_str(delivered_json).unwrap_or_default();

        let all_delivered = device_ids.iter().all(|did| delivered.contains(did));

        if all_delivered {
            conn.execute("DELETE FROM sync_queue WHERE id = ?1", params![queue_id])
                .map_err(|e| e.to_string())?;
            deleted += 1;
        }
    }

    Ok(deleted)
}

/// Merge incoming sync rows using LWW (last-writer-wins) strategy.
///
/// For each row:
///   1. Check if the row exists locally
///   2. If not, insert it (new row from remote)
///   3. If yes, compare `updated_at` timestamps
///   4. Remote wins if its `updated_at` is strictly newer
///
/// Returns the number of rows actually merged (inserted or updated).
pub fn merge_lww_rows(
    conn: &Connection,
    table_name: &str,
    rows: &[SyncRow],
) -> Result<i64, String> {
    // Validate table name is in the syncable list
    if !SYNCABLE_TABLES.contains(&table_name) {
        return Err(format!("table '{table_name}' is not syncable"));
    }

    let mut merged = 0i64;

    for row in rows {
        match row.operation.as_str() {
            "insert" | "update" => {
                let data = row
                    .data
                    .as_ref()
                    .ok_or_else(|| format!("missing data for {} on {}", row.row_id, table_name))?;

                // Check if row exists and get its updated_at
                let local_updated: Option<String> = conn
                    .query_row(
                        &format!(
                            "SELECT updated_at FROM {} WHERE id = ?1",
                            sanitize_table_name(table_name)?
                        ),
                        params![row.row_id],
                        |r| r.get(0),
                    )
                    .ok();

                match local_updated {
                    Some(local_ts) => {
                        // LWW: remote wins if strictly newer
                        let mut take_remote = row.updated_at > local_ts;
                        if table_name == "enrollments" {
                            // A pre-bookmark-clock peer also advanced updated_at for navigation.
                            // Only an explicit restart starts a later active enrolment.
                            if let (Some(status), Some(started)) =
                                (data["status"].as_str(), data["enrolled_at"].as_str())
                            {
                                let (local_status, local_start): (String, String) = conn
                                    .query_row(
                                        "SELECT status, enrolled_at FROM enrollments WHERE id=?1",
                                        [&row.row_id],
                                        |r| Ok((r.get(0)?, r.get(1)?)),
                                    )
                                    .map_err(|e| e.to_string())?;
                                if (status == "active") != (local_status == "active") {
                                    take_remote = started > local_start.as_str()
                                        || (started == local_start && status != "active");
                                }
                            }
                        }
                        if table_name == "enrollment_bookmarks" && row.updated_at == local_ts {
                            let local: Option<String> = conn
                                .query_row(
                                    "SELECT element_id FROM enrollment_bookmarks WHERE id=?1",
                                    [&row.row_id],
                                    |r| r.get(0),
                                )
                                .map_err(|e| e.to_string())?;
                            // A restart clears the bookmark. For simultaneous opens on two
                            // devices choose the same lesson whichever snapshot arrives first.
                            if let Some(local) = local {
                                take_remote = data["element_id"].is_null()
                                    || data["element_id"]
                                        .as_str()
                                        .is_some_and(|remote| remote > local.as_str());
                            }
                        }
                        if take_remote {
                            apply_row_update(conn, table_name, &row.row_id, data)?;
                            merged += 1;
                        }
                    }
                    None => {
                        // Row doesn't exist locally — insert
                        apply_row_insert(conn, table_name, &row.row_id, data)?;
                        merged += 1;
                    }
                }
            }
            "delete" => {
                let deleted = conn
                    .execute(
                        &format!(
                            "DELETE FROM {} WHERE id = ?1",
                            sanitize_table_name(table_name)?
                        ),
                        params![row.row_id],
                    )
                    .map_err(|e| e.to_string())?;
                if deleted > 0 {
                    merged += 1;
                }
            }
            op => {
                log::warn!("unknown sync operation '{}' for {}", op, row.row_id);
            }
        }
    }

    Ok(merged)
}

/// Merge incoming rows using append-only union strategy.
///
/// Insert if not exists (deduplicate by primary key); never update
/// or delete. No append-only tables ship in SYNCABLE_TABLES at the
/// moment — this function stays as a sync primitive for a future
/// append-only credentials-sync path.
pub fn merge_append_only(
    conn: &Connection,
    table_name: &str,
    rows: &[SyncRow],
) -> Result<i64, String> {
    let safe_table = sanitize_table_name(table_name)?;
    let mut merged = 0i64;

    for row in rows {
        if row.operation == "delete" {
            continue; // Never delete in append-only tables
        }

        let data = match &row.data {
            Some(d) => d,
            None => continue,
        };

        // Check if already exists
        let exists: bool = conn
            .query_row(
                &format!("SELECT COUNT(*) > 0 FROM {} WHERE id = ?1", safe_table),
                params![row.row_id],
                |r| r.get(0),
            )
            .unwrap_or(false);

        if !exists {
            apply_row_insert(conn, table_name, &row.row_id, data)?;
            merged += 1;
        }
    }

    Ok(merged)
}

/// Apply a row insert from sync data.
///
/// Parses the JSON data object and builds an INSERT statement
/// dynamically from the key-value pairs.
fn apply_row_insert(
    conn: &Connection,
    table_name: &str,
    row_id: &str,
    data: &serde_json::Value,
) -> Result<(), String> {
    let safe_table = sanitize_table_name(table_name)?;

    let obj = data
        .as_object()
        .ok_or_else(|| "sync data must be a JSON object".to_string())?;

    if obj.is_empty() {
        return Err("sync data object is empty".to_string());
    }

    let mut columns = Vec::new();
    let mut placeholders = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    let mut idx = 1;

    // Always include the id
    columns.push("id".to_string());
    placeholders.push(format!("?{idx}"));
    values.push(Box::new(row_id.to_string()));
    idx += 1;

    for (key, val) in obj {
        if key == "id" {
            continue; // Already handled
        }
        sanitize_column_name(key)?;
        columns.push(key.clone());
        placeholders.push(format!("?{idx}"));
        match val {
            serde_json::Value::String(s) => values.push(Box::new(s.clone())),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    values.push(Box::new(i));
                } else if let Some(f) = n.as_f64() {
                    values.push(Box::new(f));
                } else {
                    values.push(Box::new(n.to_string()));
                }
            }
            serde_json::Value::Bool(b) => values.push(Box::new(*b as i64)),
            serde_json::Value::Null => values.push(Box::new(rusqlite::types::Null)),
            _ => values.push(Box::new(val.to_string())),
        }
        idx += 1;
    }

    let sql = format!(
        "INSERT OR IGNORE INTO {} ({}) VALUES ({})",
        safe_table,
        columns.join(", "),
        placeholders.join(", ")
    );

    let params_ref: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();

    conn.execute(&sql, params_ref.as_slice())
        .map_err(|e| format!("sync insert into {table_name} failed: {e}"))?;

    Ok(())
}

/// Apply a row update from sync data.
///
/// Builds a dynamic UPDATE statement from the JSON key-value pairs.
fn apply_row_update(
    conn: &Connection,
    table_name: &str,
    row_id: &str,
    data: &serde_json::Value,
) -> Result<(), String> {
    let safe_table = sanitize_table_name(table_name)?;

    let obj = data
        .as_object()
        .ok_or_else(|| "sync data must be a JSON object".to_string())?;

    let mut set_clauses = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    let mut idx = 1;

    for (key, val) in obj {
        if key == "id" {
            continue;
        }
        let safe_col = sanitize_column_name(key)?;
        set_clauses.push(format!("{safe_col} = ?{idx}"));
        match val {
            serde_json::Value::String(s) => values.push(Box::new(s.clone())),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    values.push(Box::new(i));
                } else if let Some(f) = n.as_f64() {
                    values.push(Box::new(f));
                } else {
                    values.push(Box::new(n.to_string()));
                }
            }
            serde_json::Value::Bool(b) => values.push(Box::new(*b as i64)),
            serde_json::Value::Null => values.push(Box::new(rusqlite::types::Null)),
            _ => values.push(Box::new(val.to_string())),
        }
        idx += 1;
    }

    if set_clauses.is_empty() {
        return Ok(());
    }

    // Add row_id as the last parameter for WHERE
    values.push(Box::new(row_id.to_string()));

    let sql = format!(
        "UPDATE {} SET {} WHERE id = ?{idx}",
        safe_table,
        set_clauses.join(", ")
    );

    let params_ref: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();

    conn.execute(&sql, params_ref.as_slice())
        .map_err(|e| format!("sync update on {table_name} failed: {e}"))?;

    Ok(())
}

/// Sanitize a column name to prevent SQL injection via crafted JSON keys.
///
/// Only allows alphanumeric characters and underscores, must start with
/// a letter or underscore, and must be at most 64 characters.
fn sanitize_column_name(name: &str) -> Result<&str, String> {
    let first = name.as_bytes().first().copied().unwrap_or(0);
    if !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && (first.is_ascii_alphabetic() || first == b'_')
    {
        Ok(name)
    } else {
        Err(format!("invalid column name for sync: '{name}'"))
    }
}

/// Sanitize a table name to prevent SQL injection.
///
/// Only allows known syncable table names.
fn sanitize_table_name(name: &str) -> Result<&str, String> {
    // Extended list: syncable tables plus related tables that might
    // be referenced during sync operations
    const ALLOWED: &[&str] = &[
        "enrollments",
        "enrollment_bookmarks",
        "element_progress",
        "course_enrollments",
    ];

    if ALLOWED.contains(&name) {
        Ok(name)
    } else {
        Err(format!("table name '{name}' is not allowed for sync"))
    }
}

// ── App-settings sync ───────────────────────────────────────────────
//
// `app_settings` is keyed by `key` (not `id`), so it does NOT fit the
// `merge_lww_rows` path that powers `enrollments`, `element_progress`,
// and `enrollment_bookmarks`. Settings instead get their own thin pair of
// helpers built on top of `settings::SettingsStore`.
//
// The wire format is a flat list of `SettingsSyncRow`. Each row is
// independent and merged with LWW on `updated_at`. The store filters
// outbound to scope='sync' and refuses inbound writes to anything
// other than registered sync-scope keys, so a peer cannot smuggle
// device-only or unknown settings into our DB.

/// One settings entry on the sync wire.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SettingsSyncRow {
    pub key: String,
    pub value: String,
    pub updated_at: String,
}

/// Snapshot every syncable settings row for outbound delivery to a peer,
/// filtered by the active profile's per-category sync policy and excluding
/// any restored preferences currently on local hold pending sync review.
///
/// Propagates errors if category policy, conflict strategy, conflict state, or
/// restored hold state is corrupt or unreadable rather than replicating under
/// silent fallback defaults.
pub fn settings_outbound_snapshot(conn: &Connection) -> Result<Vec<SettingsSyncRow>, String> {
    let (policy, _strategy) = backup::ensure_sync_policy_readable(conn)?;
    let held = backup::held_restored_keys(conn)?;
    crate::settings::SettingsStore::list_syncable(conn)
        .map(|rows| {
            rows.into_iter()
                .filter(|(key, _, _)| {
                    !held.contains(key) && backup::is_key_allowed_by_policy(key, &policy)
                })
                .map(|(key, value, updated_at)| SettingsSyncRow {
                    key,
                    value,
                    updated_at,
                })
                .collect()
        })
        .map_err(|e| e.to_string())
}

/// Merge a batch of inbound settings rows from a peer. Returns the keys
/// of the rows that actually took effect (i.e. passed category policy,
/// conflict strategy, and registry validation), so the caller can react
/// to them as it would to a local write.
pub fn settings_apply_inbound(
    conn: &Connection,
    rows: &[SettingsSyncRow],
) -> Result<Vec<String>, String> {
    let (applied, _conflicts) = settings_apply_inbound_with_peer(conn, rows, "peer")?;
    Ok(applied)
}

/// Merge a batch of inbound settings rows from a specific `peer_id`,
/// respecting the profile's category policy, restored local holds, and
/// conflict strategy. Fails closed if policy, strategy, hold, or conflict state
/// is corrupt or unreadable. Returns `(applied_keys, conflicts_detected)`.
pub fn settings_apply_inbound_with_peer(
    conn: &Connection,
    rows: &[SettingsSyncRow],
    peer_id: &str,
) -> Result<(Vec<String>, i64), String> {
    // Fail closed up front even when `rows` is empty if policy, strategy,
    // conflict, or hold state is corrupt or unreadable.
    let (policy, strategy) = backup::ensure_sync_policy_readable(conn)?;
    let mut applied = Vec::new();
    let mut conflicts = 0i64;
    for row in rows {
        let (was_applied, was_conflict) = backup::apply_inbound_setting_with_policy(
            conn,
            &row.key,
            &row.value,
            &row.updated_at,
            peer_id,
            &policy,
            strategy,
        )?;
        if was_applied {
            applied.push(row.key.clone());
        } else if was_conflict {
            conflicts += 1;
        }
    }
    Ok((applied, conflicts))
}

/// Get overall sync status. A device counts as online while its peer id is in
/// `connected`.
pub fn get_sync_status(
    conn: &Connection,
    connected: &HashSet<String>,
) -> Result<SyncStatus, String> {
    let device_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM devices WHERE is_local = 0",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    let queue_length: i64 = conn
        .query_row("SELECT COUNT(*) FROM sync_queue", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;

    let last_sync: Option<String> = conn
        .query_row(
            "SELECT MAX(last_synced) FROM devices WHERE is_local = 0",
            [],
            |row| row.get(0),
        )
        .ok()
        .flatten();

    // Per-device summaries
    let mut stmt = conn
        .prepare(
            "SELECT d.id, d.device_name, d.last_synced, \
             (SELECT COUNT(*) FROM sync_state WHERE device_id = d.id), d.peer_id \
             FROM devices d WHERE d.is_local = 0 ORDER BY d.last_synced DESC",
        )
        .map_err(|e| e.to_string())?;

    let devices: Vec<DeviceSyncSummary> = stmt
        .query_map([], |row| {
            Ok(DeviceSyncSummary {
                device_id: row.get(0)?,
                device_name: row.get(1)?,
                last_synced: row.get(2)?,
                tables_synced: row.get(3)?,
                is_online: row
                    .get::<_, Option<String>>(4)?
                    .is_some_and(|peer_id| connected.contains(&peer_id)),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(SyncStatus {
        device_count,
        queue_length,
        auto_sync: is_auto_sync_enabled(conn),
        last_sync,
        devices,
    })
}

/// Record a sync event in the sync_log table.
pub fn record_sync_event(
    conn: &Connection,
    device_id: &str,
    direction: &str,
    rows_count: i64,
) -> Result<(), String> {
    let log_id = entity_id(&[device_id, direction, &chrono::Utc::now().to_rfc3339()]);

    conn.execute(
        "INSERT INTO sync_log (entity_type, entity_id, direction, peer_id, signature) \
         VALUES ('sync', ?1, ?2, ?3, ?4)",
        params![log_id, direction, device_id, rows_count.to_string()],
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

/// Get sync history entries from the sync_log.
pub fn get_sync_history(conn: &Connection, limit: i64) -> Result<Vec<SyncHistoryEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT sl.peer_id, d.device_name, sl.synced_at, \
             CAST(sl.signature AS INTEGER), sl.direction \
             FROM sync_log sl \
             LEFT JOIN devices d ON d.id = sl.peer_id \
             WHERE sl.entity_type = 'sync' \
             ORDER BY sl.synced_at DESC LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;

    let history = stmt
        .query_map(params![limit], |row| {
            Ok(SyncHistoryEntry {
                device_id: row.get(0)?,
                device_name: row.get(1)?,
                synced_at: row.get::<_, String>(2).unwrap_or_default(),
                rows_sent: 0,
                rows_received: row.get(3).unwrap_or(0),
                direction: row.get(4).unwrap_or_else(|_| "unknown".into()),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(history)
}

// ===================================================================
// Explicit device pairing + sealed sync payloads
// ===================================================================

use crate::crypto::pairing::PairingCode;
use serde::{Deserialize, Serialize};

/// The full set of rows one device offers another in a sync exchange.
/// Serialised, sealed with the pair's `shared_key`, and carried inside
/// a [`crate::p2p::device_sync::SyncRequest`] / `SyncResponse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncPayload {
    /// `sync`-scoped settings snapshot (per-key LWW on `updated_at`).
    pub settings: Vec<SettingsSyncRow>,
    /// Per-table full-state row snapshots, keyed by table name. Only
    /// tables in [`SYNCABLE_TABLES`] are honoured on apply.
    pub tables: Vec<(String, Vec<SyncRow>)>,
}

/// `app_settings` key holding the device-local auto-sync toggle.
pub const AUTO_SYNC_KEY: &str = "sync.auto_enabled";

/// Whether background auto-sync is enabled on this device: this device's own
/// choice, else the learner's `sync.auto` setting, else its registered default.
/// A setting that cannot be read counts as off.
pub fn is_auto_sync_enabled(conn: &Connection) -> bool {
    let chosen_here = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![AUTO_SYNC_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional();
    match chosen_here {
        Ok(Some(value)) => value == "true",
        Ok(None) => crate::settings::SettingsStore::try_get(
            conn,
            &crate::settings::registry::keys::SYNC_AUTO,
        )
        .unwrap_or(false),
        Err(_) => false,
    }
}

/// Persist the device-local auto-sync toggle (`scope = 'device'`) and keep the
/// registered `sync.auto` setting coherent.
pub fn set_auto_sync(conn: &Connection, enabled: bool) -> Result<(), String> {
    let val = if enabled { "true" } else { "false" };
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at) \
         VALUES (?1, ?2, 'device', datetime('now')) \
         ON CONFLICT(key) DO UPDATE SET value = ?2, updated_at = datetime('now')",
        params![AUTO_SYNC_KEY, val],
    )
    .map_err(|e| e.to_string())?;
    let _ = crate::settings::SettingsStore::set(
        conn,
        crate::settings::registry::keys::SYNC_AUTO,
        enabled,
    );
    Ok(())
}

/// Look up the local identity's stake address (the owning user).
pub fn local_stake_address(conn: &Connection) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT stake_address FROM local_identity WHERE id = 1",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Serialise every row of one syncable table into LWW `SyncRow`s.
/// Each row's JSON object carries all columns; `id` is the row key and
/// `updated_at` the LWW timestamp (empty string if the table has none).
fn table_rows_as_sync(conn: &Connection, table: &str) -> Result<Vec<SyncRow>, String> {
    use rusqlite::types::ValueRef;
    let safe = sanitize_table_name(table)?;
    // Older paired apps read the bookmark on the enrolment row. Its update
    // time still describes the enrolment alone.
    let projection = if safe == "enrollments" {
        "*, (SELECT b.element_id FROM enrollment_bookmarks b WHERE b.id=enrollments.id) AS last_element_id"
    } else {
        "*"
    };
    let mut stmt = conn
        .prepare(&format!("SELECT {projection} FROM {safe}"))
        .map_err(|e| e.to_string())?;
    let col_names: Vec<String> = stmt
        .column_names()
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    let rows = stmt
        .query_map([], |row| {
            let mut obj = serde_json::Map::new();
            for (i, name) in col_names.iter().enumerate() {
                let v = match row.get_ref(i)? {
                    ValueRef::Null => serde_json::Value::Null,
                    ValueRef::Integer(n) => serde_json::Value::from(n),
                    ValueRef::Real(f) => serde_json::Value::from(f),
                    ValueRef::Text(t) => {
                        serde_json::Value::from(String::from_utf8_lossy(t).to_string())
                    }
                    // No blob columns in the syncable tables; base64 keeps
                    // the snapshot lossless if one is ever added.
                    ValueRef::Blob(b) => {
                        use base64::Engine;
                        serde_json::Value::from(base64::engine::general_purpose::STANDARD.encode(b))
                    }
                };
                obj.insert(name.clone(), v);
            }
            let row_id = obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let updated_at = obj
                .get("updated_at")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            Ok(SyncRow {
                row_id,
                operation: "update".to_string(),
                data: Some(serde_json::Value::Object(obj)),
                updated_at,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Build this device's outbound sync payload: a category-filtered settings
/// snapshot plus a full-state snapshot of syncable learning tables when the
/// `learning` category is enabled. Idempotent under the receiver's LWW merge.
pub fn build_sync_payload(conn: &Connection) -> Result<SyncPayload, String> {
    let (policy, _strategy) = backup::ensure_sync_policy_readable(conn)?;
    let settings = settings_outbound_snapshot(conn)?;
    let mut tables = Vec::new();
    if policy.is_enabled(SyncCategoryId::Learning) {
        tables.reserve(SYNCABLE_TABLES.len());
        for table in SYNCABLE_TABLES {
            let rows = match *table {
                NOTES => crate::notes::sync_rows(conn)?,
                table => table_rows_as_sync(conn, table)?,
            };
            tables.push((table.to_string(), rows));
        }
    }
    Ok(SyncPayload { settings, tables })
}

/// What an inbound payload changed locally.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncApplied {
    /// Table rows merged.
    pub rows: i64,
    /// Keys of the settings rows that took effect. Settings that reach
    /// outside the store (push eligibility, the notification channel)
    /// follow these once the merge has committed.
    pub settings: Vec<String>,
    /// Number of setting conflicts recorded for review.
    pub conflicts: i64,
}

impl SyncApplied {
    /// Rows and settings merged, together.
    pub fn merged(&self) -> i64 {
        self.rows + self.settings.len() as i64
    }
}

/// Apply an inbound payload: per-key settings (policy + conflict strategy) and
/// per-table row LWW (when `learning` category is enabled).
pub fn apply_sync_payload(conn: &Connection, payload: &SyncPayload) -> Result<SyncApplied, String> {
    apply_sync_payload_with_peer(conn, payload, "peer")
}

/// Apply an inbound payload from `peer_id`. Unknown tables are skipped.
pub fn apply_sync_payload_with_peer(
    conn: &Connection,
    payload: &SyncPayload,
    peer_id: &str,
) -> Result<SyncApplied, String> {
    crate::db::with_transaction(conn, || {
        let (policy, _strategy) = backup::ensure_sync_policy_readable(conn)?;
        let (settings, conflicts) =
            settings_apply_inbound_with_peer(conn, &payload.settings, peer_id)?;
        let mut rows = 0i64;
        if policy.is_enabled(SyncCategoryId::Learning) {
            for (table, table_rows) in &payload.tables {
                if !SYNCABLE_TABLES.contains(&table.as_str()) {
                    log::warn!("sync: ignoring non-syncable table '{table}' from peer");
                    continue;
                }
                rows += match table.as_str() {
                    NOTES => crate::notes::apply_sync_rows(conn, table_rows)?,
                    table => merge_lww_rows(conn, table, table_rows)?,
                };
            }
            if !payload
                .tables
                .iter()
                .any(|(table, _)| table == "enrollment_bookmarks")
            {
                // A legacy sender carries the bookmark and its only clock on the enrolment.
                if let Some((_, enrollments)) = payload
                    .tables
                    .iter()
                    .find(|(table, _)| table == "enrollments")
                {
                    for row in enrollments {
                        if let Some(data) = &row.data {
                            let Some(started) = data["enrolled_at"].as_str() else {
                                continue;
                            };
                            let Some(element) = data.get("last_element_id") else {
                                continue;
                            };
                            // A legacy empty bookmark is meaningful on restart. Ordinary status
                            // changes on another device must leave separately saved progress alone.
                            let bookmark = element.as_str();
                            if bookmark.is_none()
                                && (!element.is_null()
                                    || data["status"] != "active"
                                    || started != row.updated_at)
                            {
                                continue;
                            }
                            rows += conn.execute(
                            "INSERT INTO enrollment_bookmarks(id, element_id, updated_at)
                             SELECT id, ?2, ?3 FROM enrollments WHERE id=?1 AND enrolled_at=?4
                             ON CONFLICT(id) DO UPDATE SET element_id=excluded.element_id, updated_at=excluded.updated_at
                             WHERE excluded.updated_at > enrollment_bookmarks.updated_at",
                            params![row.row_id, bookmark, row.updated_at, started],
                        ).map_err(|e| e.to_string())? as i64;
                        }
                    }
                }
            }
        }
        Ok(SyncApplied {
            rows,
            settings,
            conflicts,
        })
    })
}

/// Count of rows carried in a payload (settings + all table rows) —
/// used for the `rows_received` / `rows_sent` figures in `SyncResult`.
pub fn payload_row_count(payload: &SyncPayload) -> i64 {
    payload.settings.len() as i64
        + payload
            .tables
            .iter()
            .map(|(_, rows)| rows.len() as i64)
            .sum::<i64>()
}

/// Seal a payload with the pair's shared key (AES-256-GCM via
/// [`crate::crypto::content_crypto`]).
pub fn seal_payload(key: &[u8; 32], payload: &SyncPayload) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(payload).map_err(|e| format!("serialize payload: {e}"))?;
    crate::crypto::content_crypto::encrypt(key, &json).map_err(|e| format!("seal payload: {e}"))
}

/// Open a sealed payload produced by [`seal_payload`].
pub fn open_payload(key: &[u8; 32], sealed: &[u8]) -> Result<SyncPayload, String> {
    let plaintext = crate::crypto::content_crypto::decrypt(key, sealed)
        .map_err(|e| format!("open payload: {e}"))?
        .ok_or_else(|| "payload not encrypted / wrong key".to_string())?;
    serde_json::from_slice(&plaintext).map_err(|e| format!("parse payload: {e}"))
}

// ---- pairing persistence ----

/// Record a freshly generated pairing code (by hash) awaiting
/// acceptance, with a TTL. Old expired rows are swept first.
pub fn record_pending_pairing(
    conn: &Connection,
    code_hash: &str,
    shared_key: &[u8; 32],
    ttl_secs: i64,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM pending_pairings WHERE expires_at < datetime('now')",
        [],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO pending_pairings (code_hash, shared_key, expires_at) \
         VALUES (?1, ?2, datetime('now', ?3))",
        params![code_hash, &shared_key[..], format!("+{ttl_secs} seconds")],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Consume a still-valid pending pairing: return its shared key and
/// delete the row (single use). Returns `None` if absent or expired.
/// Called by the initiator when the acceptor makes first contact.
pub fn take_pending_pairing(
    conn: &Connection,
    code_hash: &str,
) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM pending_pairings \
             WHERE code_hash = ?1 AND expires_at >= datetime('now')",
            params![code_hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM pending_pairings WHERE code_hash = ?1",
        params![code_hash],
    )
    .map_err(|e| e.to_string())?;
    match blob {
        Some(b) if b.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&b);
            Ok(Some(key))
        }
        _ => Ok(None),
    }
}

/// Persist a completed pairing: upsert the remote device row with its
/// shared key, peer id, stake address, and `paired = 1`. Also records
/// the peer's dial addresses in `peers` so the swarm can reconnect.
pub fn complete_pairing(conn: &Connection, code: &PairingCode) -> Result<(), String> {
    conn.execute(
        "INSERT INTO devices \
         (id, device_name, platform, is_local, peer_id, stake_address, shared_key, paired) \
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, 1) \
         ON CONFLICT(id) DO UPDATE SET \
             device_name = COALESCE(?2, devices.device_name), \
             platform = COALESCE(?3, devices.platform), \
             peer_id = ?4, \
             stake_address = ?5, \
             shared_key = ?6, \
             paired = 1",
        params![
            code.device_id,
            code.device_name,
            code.platform,
            code.peer_id,
            code.stake_address,
            &code.shared_key[..],
        ],
    )
    .map_err(|e| format!("complete_pairing: {e}"))?;

    if !code.addresses.is_empty() {
        let addrs_json = serde_json::to_string(&code.addresses).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO peers (peer_id, addresses, last_seen) \
             VALUES (?1, ?2, datetime('now')) \
             ON CONFLICT(peer_id) DO UPDATE SET addresses = ?2, last_seen = datetime('now')",
            params![code.peer_id, addrs_json],
        )
        .map_err(|e| format!("complete_pairing peers: {e}"))?;
    }
    Ok(())
}

/// PeerIds of every paired remote device, for the swarm's connection-limit
/// exemptions.
pub fn paired_peer_ids(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT peer_id FROM devices \
             WHERE paired = 1 AND is_local = 0 AND peer_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// Fetch the shared sync key for a paired peer (by libp2p PeerId).
pub fn get_pair_key(conn: &Connection, peer_id: &str) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM devices WHERE peer_id = ?1 AND paired = 1",
            params![peer_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match blob {
        Some(b) if b.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&b);
            Ok(Some(key))
        }
        Some(_) => Err("stored shared_key is not 32 bytes".to_string()),
        None => Ok(None),
    }
}

/// List paired remote devices as `(device_id, peer_id)` for the sync
/// driver to dial. Skips rows missing a peer id.
pub fn list_paired_peers(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, peer_id FROM devices \
             WHERE paired = 1 AND is_local = 0 AND peer_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let out = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn setup_identity(db: &Database) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1ulearner', 'addr_test1q123')",
                [],
            )
            .unwrap();
    }

    #[test]
    fn paired_peer_ids_lists_only_paired_remote_devices() {
        let db = test_db();
        setup_identity(&db);
        super::register_local_device(db.conn(), Some("This Mac"), "macos").unwrap();
        super::register_remote_device(db.conn(), "seen-only", None, None, Some("12D3Unpaired"))
            .unwrap();
        let code = crate::crypto::pairing::PairingCode {
            peer_id: "12D3Paired".into(),
            addresses: vec![],
            shared_key: [7u8; 32],
            stake_address: "stake_test1ulearner".into(),
            device_id: "phone".into(),
            device_name: Some("Phone".into()),
            platform: "ios".into(),
            workspaces: vec![],
        };
        super::complete_pairing(db.conn(), &code).unwrap();

        assert_eq!(
            super::paired_peer_ids(db.conn()).unwrap(),
            vec!["12D3Paired".to_string()]
        );
    }

    #[test]
    fn register_local_device() {
        let db = test_db();
        setup_identity(&db);

        let device_id = super::register_local_device(db.conn(), Some("Test Mac"), "macos")
            .expect("register device");

        assert!(!device_id.is_empty());

        // Verify it's marked as local
        let is_local: bool = db
            .conn()
            .query_row(
                "SELECT is_local = 1 FROM devices WHERE id = ?1",
                params![device_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(is_local);

        // Verify device_id is on local_identity
        let stored_id: Option<String> = db
            .conn()
            .query_row(
                "SELECT device_id FROM local_identity WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored_id, Some(device_id));
    }

    #[test]
    fn register_remote_device_and_list() {
        let db = test_db();

        super::register_remote_device(
            db.conn(),
            "remote-uuid-1",
            Some("Linux Desktop"),
            Some("linux"),
            Some("12D3KooW..."),
        )
        .unwrap();

        let devices = super::list_devices(db.conn()).unwrap();
        assert_eq!(devices.len(), 1);
        assert!(!devices[0].is_local);
        assert_eq!(devices[0].device_name.as_deref(), Some("Linux Desktop"));
    }

    #[test]
    fn remove_remote_device() {
        let db = test_db();

        super::register_remote_device(db.conn(), "remote-1", Some("Old"), None, None).unwrap();
        assert_eq!(super::list_devices(db.conn()).unwrap().len(), 1);

        super::remove_device(db.conn(), "remote-1").unwrap();
        assert_eq!(super::list_devices(db.conn()).unwrap().len(), 0);
    }

    #[test]
    fn cannot_remove_local_device() {
        let db = test_db();
        setup_identity(&db);

        let device_id = super::register_local_device(db.conn(), Some("My Mac"), "macos").unwrap();

        let result = super::remove_device(db.conn(), &device_id);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("cannot remove local"));
    }

    #[test]
    fn sync_key_deterministic() {
        let key1 = derive_sync_key(b"test_signing_key_bytes");
        let key2 = derive_sync_key(b"test_signing_key_bytes");
        assert_eq!(key1, key2);
    }

    #[test]
    fn sync_key_differs_for_different_keys() {
        let key1 = derive_sync_key(b"key_one");
        let key2 = derive_sync_key(b"key_two");
        assert_ne!(key1, key2);
    }

    #[test]
    fn enqueue_and_retrieve_changes() {
        let db = test_db();

        // Need a device for pending items
        super::register_remote_device(db.conn(), "remote-1", None, None, None).unwrap();

        let id = super::enqueue_change(
            db.conn(),
            "enrollments",
            "enr_123",
            "insert",
            Some(r#"{"id":"enr_123","course_id":"c1","status":"active"}"#),
            "2025-01-01T00:00:00Z",
        )
        .unwrap();
        assert!(id > 0);

        let pending = super::get_pending_queue_items(db.conn(), "remote-1", 100).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].row_id, "enr_123");
        assert_eq!(pending[0].operation, "insert");
    }

    #[test]
    fn mark_delivered_removes_from_pending() {
        let db = test_db();

        super::register_remote_device(db.conn(), "remote-1", None, None, None).unwrap();

        let id = super::enqueue_change(
            db.conn(),
            "enrollments",
            "enr_1",
            "insert",
            Some("{}"),
            "2025-01-01T00:00:00Z",
        )
        .unwrap();

        super::mark_delivered(db.conn(), &[id], "remote-1").unwrap();

        let pending = super::get_pending_queue_items(db.conn(), "remote-1", 100).unwrap();
        assert!(pending.is_empty());
    }

    #[test]
    fn lww_merge_insert_new_row() {
        let db = test_db();

        // Create a course (enrollment FK target)
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Test', 'addr1')",
                [],
            )
            .unwrap();

        let rows = vec![SyncRow {
            row_id: "enr_new".into(),
            operation: "insert".into(),
            data: Some(serde_json::json!({
                "course_id": "c1",
                "status": "active",
                "updated_at": "2025-01-01T00:00:00Z"
            })),
            updated_at: "2025-01-01T00:00:00Z".into(),
        }];

        let merged = merge_lww_rows(db.conn(), "enrollments", &rows).unwrap();
        assert_eq!(merged, 1);

        // Verify it was inserted
        let count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM enrollments WHERE id = 'enr_new'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn lww_merge_remote_wins_newer_timestamp() {
        let db = test_db();

        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Test', 'addr1')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status, updated_at) \
                 VALUES ('enr_1', 'c1', 'active', '2025-01-01T00:00:00Z')",
                [],
            )
            .unwrap();

        // Remote has a newer timestamp with updated status
        let rows = vec![SyncRow {
            row_id: "enr_1".into(),
            operation: "update".into(),
            data: Some(serde_json::json!({
                "status": "completed",
                "updated_at": "2025-06-01T00:00:00Z"
            })),
            updated_at: "2025-06-01T00:00:00Z".into(),
        }];

        let merged = merge_lww_rows(db.conn(), "enrollments", &rows).unwrap();
        assert_eq!(merged, 1);

        // Verify status was updated
        let status: String = db
            .conn()
            .query_row(
                "SELECT status FROM enrollments WHERE id = 'enr_1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "completed");
    }

    #[test]
    fn lww_merge_local_wins_older_timestamp() {
        let db = test_db();

        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Test', 'addr1')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status, updated_at) \
                 VALUES ('enr_1', 'c1', 'completed', '2025-06-01T00:00:00Z')",
                [],
            )
            .unwrap();

        // Remote has an OLDER timestamp — local should win
        let rows = vec![SyncRow {
            row_id: "enr_1".into(),
            operation: "update".into(),
            data: Some(serde_json::json!({
                "status": "active",
                "updated_at": "2025-01-01T00:00:00Z"
            })),
            updated_at: "2025-01-01T00:00:00Z".into(),
        }];

        let merged = merge_lww_rows(db.conn(), "enrollments", &rows).unwrap();
        assert_eq!(merged, 0); // Nothing merged — local wins

        let status: String = db
            .conn()
            .query_row(
                "SELECT status FROM enrollments WHERE id = 'enr_1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "completed"); // Unchanged
    }

    // Post-migration 040: the `append_only_deduplicates` test exercised
    // merge_append_only against `evidence_records`, which is dropped.
    // With no append-only table remaining in SYNCABLE_TABLES, coverage
    // for `merge_append_only` returns when a credentials-sync append
    // path is wired up.

    #[test]
    fn sanitize_rejects_invalid_tables() {
        assert!(sanitize_table_name("enrollments").is_ok());
        assert!(sanitize_table_name("element_progress").is_ok());
        assert!(sanitize_table_name("element_progress").is_ok());
        assert!(sanitize_table_name("evidence_records").is_err());
        assert!(sanitize_table_name("users; DROP TABLE").is_err());
        assert!(sanitize_table_name("local_identity").is_err());
    }

    #[test]
    fn sync_status_empty() {
        let db = test_db();
        let status = get_sync_status(db.conn(), &HashSet::new()).unwrap();
        assert_eq!(status.device_count, 0);
        assert_eq!(status.queue_length, 0);
        assert!(status.devices.is_empty());
    }

    #[test]
    fn auto_sync_follows_the_registered_default_until_the_learner_chooses() {
        let db = test_db();
        assert!(is_auto_sync_enabled(db.conn()));

        set_auto_sync(db.conn(), false).unwrap();
        assert!(!is_auto_sync_enabled(db.conn()));
    }

    #[test]
    fn auto_sync_stays_off_when_its_setting_cannot_be_read() {
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO app_settings (key, value, scope) VALUES ('sync.auto', 'maybe', 'sync')",
                [],
            )
            .unwrap();
        assert!(!is_auto_sync_enabled(db.conn()));
    }

    #[test]
    fn recorded_exchange_dates_the_device_and_the_tables_it_received() {
        let db = test_db();
        super::register_remote_device(db.conn(), "remote-1", None, None, None).unwrap();
        db.conn()
            .execute(
                "UPDATE devices SET peer_id = 'peer-1' WHERE id = 'remote-1'",
                [],
            )
            .unwrap();
        let payload = |rows: usize| SyncPayload {
            settings: vec![],
            tables: vec![(
                "enrollments".into(),
                (0..rows)
                    .map(|n| SyncRow {
                        row_id: format!("enr_{n}"),
                        operation: "insert".into(),
                        data: None,
                        updated_at: "2026-09-15T00:00:00Z".into(),
                    })
                    .collect(),
            )],
        };

        record_exchange(db.conn(), "peer-1", &payload(5)).unwrap();
        record_exchange(db.conn(), "peer-1", &payload(2)).unwrap();
        record_exchange(db.conn(), "peer-unknown", &payload(1)).unwrap();

        let status = get_sync_status(db.conn(), &HashSet::new()).unwrap();
        let device = &status.devices[0];
        let synced = device.last_synced.as_deref().expect("last synced is set");
        assert!(chrono::DateTime::parse_from_rfc3339(synced).is_ok());
        assert_eq!(device.tables_synced, 1);
        let vector = get_sync_vector(db.conn(), "remote-1").unwrap();
        assert_eq!(vector.len(), 1);
        assert_eq!(vector[0].table_name, "enrollments");
        assert_eq!(vector[0].row_count, 2);
    }

    #[test]
    fn prune_delivered_queue_items() {
        let db = test_db();

        super::register_remote_device(db.conn(), "remote-1", None, None, None).unwrap();

        let id = super::enqueue_change(
            db.conn(),
            "enrollments",
            "enr_1",
            "insert",
            Some("{}"),
            "2025-01-01T00:00:00Z",
        )
        .unwrap();

        // Mark as delivered
        super::mark_delivered(db.conn(), &[id], "remote-1").unwrap();

        // Prune
        let pruned = prune_delivered_queue(db.conn()).unwrap();
        assert_eq!(pruned, 1);

        // Queue should be empty
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_queue", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    /// One of the learner's devices, holding course `c1` (lessons `l1`..`l3`)
    /// and its enrolment `enr_1`, last written at `updated_at`.
    fn device_with_enrolment(updated_at: &str) -> Database {
        let db = test_db();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Test', 'addr1');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l1', 'ch1', 'One', 'text', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l2', 'ch1', 'Two', 'text', 1);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES ('l3', 'ch1', 'Three', 'text', 2);",
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) VALUES ('enr_1', 'c1', 'active', '2026-11-30 00:00:00', ?1)",
                params![updated_at],
            )
            .unwrap();
        db
    }

    /// The device opens `lesson` at `at`: what the player records, with the
    /// write time pinned so the test decides which write is newer.
    fn open_lesson(db: &Database, lesson: &str, at: &str) {
        crate::enrollment::record_last_lesson(db, "enr_1", lesson).unwrap();
        db.conn()
            .execute(
                "UPDATE enrollment_bookmarks SET updated_at = ?1 WHERE id = 'enr_1'",
                params![at],
            )
            .unwrap();
    }

    fn resumes_at(db: &Database) -> String {
        crate::enrollment::resume_lesson(db, "c1", None)
            .unwrap()
            .unwrap()
            .element_id
    }

    fn sync(from: &Database, to: &Database) {
        let payload = build_sync_payload(from.conn()).unwrap();
        apply_sync_payload(to.conn(), &payload).unwrap();
    }

    #[test]
    fn the_last_lesson_travels_with_the_enrolment_and_the_newer_write_wins() {
        let phone = device_with_enrolment("2026-12-01 09:00:00");
        let laptop = device_with_enrolment("2026-12-01 09:00:00");

        // The phone opens lesson 3; the laptop hears it and resumes there.
        open_lesson(&phone, "l3", "2026-12-01 10:00:00");
        let sent = build_sync_payload(phone.conn()).unwrap();
        let (_, rows) = sent
            .tables
            .iter()
            .find(|(table, _)| table == "enrollment_bookmarks")
            .unwrap();
        assert_eq!(rows[0].data.as_ref().unwrap()["element_id"], "l3");
        sync(&phone, &laptop);
        assert_eq!(resumes_at(&laptop), "l3");

        // Later the laptop opens lesson 2: the phone takes the newer write.
        open_lesson(&laptop, "l2", "2026-12-01 11:00:00");
        sync(&laptop, &phone);
        assert_eq!(resumes_at(&phone), "l2");

        // An older write from either side does not win.
        open_lesson(&phone, "l1", "2026-12-01 12:00:00");
        open_lesson(&laptop, "l3", "2026-12-01 11:30:00");
        sync(&laptop, &phone);
        assert_eq!(resumes_at(&phone), "l1");
        sync(&phone, &laptop);
        assert_eq!(resumes_at(&laptop), "l1");
    }

    #[test]
    fn opening_a_lesson_offline_and_completing_elsewhere_preserves_both_in_either_order() {
        for bookmark_first in [true, false] {
            let phone = device_with_enrolment("2026-12-01 09:00:00");
            let laptop = device_with_enrolment("2026-12-01 09:00:00");
            open_lesson(&phone, "l3", "2026-12-01 11:00:00");
            laptop.conn().execute(
                "UPDATE enrollments SET status='completed', completed_at='2026-12-01 10:00:00', updated_at='2026-12-01 10:00:00' WHERE id='enr_1'", []
            ).unwrap();
            let bookmark = build_sync_payload(phone.conn()).unwrap();
            let completion = build_sync_payload(laptop.conn()).unwrap();
            if bookmark_first {
                apply_sync_payload(laptop.conn(), &bookmark).unwrap();
                apply_sync_payload(phone.conn(), &completion).unwrap();
            } else {
                apply_sync_payload(phone.conn(), &completion).unwrap();
                apply_sync_payload(laptop.conn(), &bookmark).unwrap();
            }
            for device in [&phone, &laptop] {
                assert_eq!(
                    device
                        .conn()
                        .query_row("SELECT status FROM enrollments", [], |r| r
                            .get::<_, String>(0))
                        .unwrap(),
                    "completed"
                );
                assert_eq!(resumes_at(device), "l3");
            }
        }
    }

    #[test]
    fn legacy_bookmark_arriving_after_completion_preserves_both_until_an_explicit_restart() {
        let old = device_with_enrolment("2026-12-01 11:00:00");
        let local = device_with_enrolment("2026-12-01 10:00:00");
        local
            .conn()
            .execute(
                "UPDATE enrollments SET status='completed', completed_at=updated_at",
                [],
            )
            .unwrap();
        let mut legacy = build_sync_payload(old.conn()).unwrap();
        legacy.tables.retain(|(table, _)| table == "enrollments");
        let data = legacy.tables[0].1[0].data.as_mut().unwrap();
        data["last_element_id"] = "l3".into();
        apply_sync_payload(local.conn(), &legacy).unwrap();
        let status = || {
            local
                .conn()
                .query_row("SELECT status FROM enrollments", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap()
        };
        assert_eq!(status(), "completed");
        assert_eq!(resumes_at(&local), "l3");
        let restart = "2026-12-02 12:00:00";
        let row = &mut legacy.tables[0].1[0];
        row.updated_at = restart.into();
        let data = row.data.as_mut().unwrap();
        data["updated_at"] = restart.into();
        data["enrolled_at"] = restart.into();
        data["last_element_id"] = serde_json::Value::Null;
        apply_sync_payload(local.conn(), &legacy).unwrap();
        assert_eq!(status(), "active");
        assert_eq!(resumes_at(&local), "l1");
    }

    #[test]
    fn reading_position_stays_on_this_device_and_never_enters_sync_or_guardian_snapshots() {
        let phone = device_with_enrolment("2026-12-01 09:00:00");
        let laptop = device_with_enrolment("2026-12-01 09:00:00");

        // Distinctive offset so any accidental leakage into a payload is unmistakable.
        let sentinel_offset = 4729.25;
        crate::enrollment::save_reading_position(&phone, "c1", "l2", sentinel_offset).unwrap();
        assert_eq!(
            crate::enrollment::get_reading_position(&phone, "c1", "l2").unwrap(),
            Some(sentinel_offset)
        );

        assert!(!SYNCABLE_TABLES.contains(&"reading_positions"));
        assert!(!crate::p2p::guardian::GUARDIAN_SYNC_TABLES.contains(&"reading_positions"));

        // Device sync payload (table snapshot + settings snapshot) contains nothing about it.
        let sync_payload = build_sync_payload(phone.conn()).unwrap();
        assert!(sync_payload
            .tables
            .iter()
            .all(|(table, _)| table != "reading_positions"));
        let settings_snapshot = settings_outbound_snapshot(phone.conn()).unwrap();
        let settings_json = serde_json::to_string(&settings_snapshot).unwrap();
        assert!(!settings_json.contains("reading_position"));
        assert!(!settings_json.contains("4729.25"));
        let sync_json = serde_json::to_string(&sync_payload).unwrap();
        assert!(!sync_json.contains("reading_positions"));
        assert!(!sync_json.contains("scroll_top"));
        assert!(!sync_json.contains("4729.25"));

        // Syncing to another device leaves that device with no reading position.
        apply_sync_payload(laptop.conn(), &sync_payload).unwrap();
        assert_eq!(
            crate::enrollment::get_reading_position(&laptop, "c1", "l2").unwrap(),
            None
        );

        // Even a crafted inbound payload naming `reading_positions` is ignored.
        let crafted = SyncPayload {
            settings: vec![],
            tables: vec![(
                "reading_positions".into(),
                vec![SyncRow {
                    row_id: "c1:l2".into(),
                    operation: "update".into(),
                    data: Some(serde_json::json!({
                        "course_id": "c1",
                        "element_id": "l2",
                        "scroll_top": sentinel_offset,
                        "updated_at": "2026-12-01 10:00:00",
                    })),
                    updated_at: "2026-12-01 10:00:00".into(),
                }],
            )],
        };
        apply_sync_payload(laptop.conn(), &crafted).unwrap();
        assert_eq!(
            crate::enrollment::get_reading_position(&laptop, "c1", "l2").unwrap(),
            None
        );

        // Guardian activity snapshot contains nothing about reading positions either.
        phone.conn().execute(
            "INSERT INTO guardian_links(id, side, peer_did, shared_key, status, linked_from)
             VALUES ('reading-test', 'ward', 'did:key:guardian', zeroblob(32), 'active', '2020-01-01 00:00:00')",
            [],
        ).unwrap();
        let guardian_snapshot =
            crate::p2p::guardian::build_recipient_payload(phone.conn(), "reading-test").unwrap();
        let guardian_json = serde_json::to_string(&guardian_snapshot).unwrap();
        assert!(!guardian_json.contains("reading_positions"));
        assert!(!guardian_json.contains("scroll_top"));
        assert!(!guardian_json.contains("4729.25"));

        // Completion travels with progress. Applying it also clears the
        // phone's local bookmark, even when the laptop completed the lesson.
        crate::enrollment::update_progress(
            &laptop,
            "enr_1".into(),
            crate::domain::enrollment::UpdateProgressRequest {
                element_id: "l2".into(),
                status: "completed".into(),
                score: None,
                time_spent: None,
                integrity_score: None,
                integrity_session_id: None,
            },
        )
        .unwrap();
        sync(&laptop, &phone);
        assert_eq!(
            crate::enrollment::get_reading_position(&phone, "c1", "l2").unwrap(),
            None
        );
    }
}
