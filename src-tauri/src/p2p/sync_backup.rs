//! Per-profile sync category policy, conflict handling, and encrypted
//! preference backup / selective restore.
//!
//! ## Scope & security boundary
//! - Preference backups ONLY carry registered `Scope::Sync` user preferences.
//! - Grants (organisation grants, MCP assistant grants, guardian links),
//!   secrets (mnemonics, vault passwords, API keys, pairing keys), and device
//!   layouts (`ui.window_geometry`, `ui.sidebar_collapsed`,
//!   `ui.sidebar_sections`, `ui.active_mode`) are strictly excluded at both
//!   export and restore time.
//! - Account recovery (24-word BIP-39 recovery phrase) is completely separate
//!   and never mixed into preference backups.
//! - Encryption uses the same established primitives as Alexandria's keystore:
//!   Argon2id (v0x13, 64 MiB, 3 iterations, 4 lanes, 32-byte CSPRNG salt) ->
//!   HKDF-SHA256 domain separation -> AES-256-GCM (96-bit CSPRNG nonce) with
//!   authenticated header AAD and an inner SHA-256 integrity digest.

use std::collections::{BTreeMap, HashMap, HashSet};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use hkdf::Hkdf;
use rand::rngs::OsRng;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::domain::sync::{
    BackupCategorySummary, BackupDiffStatus, BackupExportResult, BackupInspectResult,
    BackupKdfParams, BackupRestoreResult, BackupSettingDiff, EncryptedBackupEnvelope,
    RestoredHoldReleaseApproval, RestoredLocalHoldEntry, SyncCategoryId, SyncCategoryPolicy,
    SyncConflict, SyncConflictChoice, SyncConflictStrategy,
};
pub use crate::settings::policy::{backup_category_for_key, sync_category_for_key};
use crate::settings::registry::{self, JsonSetting, Scope, SettingEntry, SettingKey};
use crate::settings::SettingsStore;

// ===================================================================
// Setting key definitions supplied separately for `settings/registry.rs`
// ===================================================================

/// Setting key definitions owned by Track 16.
///
/// Shared wiring: add these keys to `src-tauri/src/settings/registry.rs`
/// (`keys`, `all_entries()`, and `lookup_meta()`). Until registered there,
/// this module persists and validates them directly in `app_settings`.
pub mod setting_keys {
    use super::*;

    pub const SYNC_CATEGORIES: SettingKey<JsonSetting> = SettingKey {
        key: "sync.categories",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Sync",
        label: "Synced categories",
        description: "Per-profile category toggles controlling which preferences and learning data sync across paired devices.",
        default: || {
            JsonSetting(
                serde_json::to_value(SyncCategoryPolicy::default())
                    .unwrap_or_else(|_| serde_json::json!({})),
            )
        },
    };

    pub const SYNC_CONFLICT_STRATEGY: SettingKey<String> = SettingKey {
        key: "sync.conflict_strategy",
        scope: Scope::Device,
        allowed_values: Some(&["lww", "keep_local", "keep_remote", "manual"]),
        category: "Sync",
        label: "Sync conflict handling",
        description: "How this device resolves conflicting preference edits from paired devices.",
        default: || "lww".to_string(),
    };

    pub const SYNC_PENDING_CONFLICTS: SettingKey<JsonSetting> = SettingKey {
        key: "sync.pending_conflicts",
        scope: Scope::Device,
        allowed_values: None,
        category: "Sync",
        label: "Pending sync conflicts",
        description: "Unresolved cross-device setting conflicts awaiting review on this device.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const SYNC_RESTORED_LOCAL_HOLD: SettingKey<JsonSetting> = SettingKey {
        key: "sync.restored_local_hold",
        scope: Scope::Device,
        allowed_values: None,
        category: "Sync",
        label: "Restored preferences held locally",
        description: "Preferences restored from an encrypted backup that remain local until explicitly reviewed and released for sync.",
        default: || JsonSetting(serde_json::json!([])),
    };
}

// ===================================================================
// Backup wire constants & errors
// ===================================================================

pub const BACKUP_FORMAT: &str = "alexandria-preference-backup";
pub const BACKUP_VERSION: u32 = 1;
pub const BACKUP_CIPHER: &str = "aes-256-gcm";
pub const BACKUP_KDF_ALGO: &str = "argon2id";
pub const BACKUP_KDF_VERSION: u32 = 19; // Argon2 v0x13
pub const BACKUP_ARGON2_MEMORY_KIB: u32 = 64 * 1024;
pub const BACKUP_ARGON2_ITERATIONS: u32 = 3;
pub const BACKUP_ARGON2_PARALLELISM: u32 = 4;
const BACKUP_SALT_LEN: usize = 32;
const BACKUP_NONCE_LEN: usize = 12;
const BACKUP_HKDF_INFO: &[u8] = b"alexandria:preference-backup:v1";
const MIN_PASSPHRASE_LEN: usize = 8;

/// Explicit classes that preference backups never carry.
pub const EXCLUDED_BACKUP_CLASSES: &[&str] = &[
    "grants",
    "secrets",
    "device_layouts",
    "consent_and_sharing",
    "sync_policy",
];

#[derive(Error, Debug)]
pub enum BackupError {
    #[error("passphrase must be at least {MIN_PASSPHRASE_LEN} characters")]
    WeakPassphrase,
    #[error("no eligible preference categories selected")]
    NoCategoriesSelected,
    #[error("invalid backup bundle: {0}")]
    InvalidBundle(String),
    #[error("unsupported backup format or version")]
    UnsupportedVersion,
    #[error("decryption failed — wrong passphrase or tampered backup")]
    DecryptionFailed,
    #[error("backup integrity verification failed")]
    IntegrityMismatch,
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("database error: {0}")]
    Db(String),
}

// ===================================================================
// Category classification & exclusion policy
// ===================================================================
//
// `sync_category_for_key` and `backup_category_for_key` are re-exported from
// `crate::settings::policy` so sync and backup share one authoritative registry.

/// Check whether a key should be replicated given the active profile's policy.
///
/// Preserves the sync-policy exemption (`sync.categories` and `sync.auto`) so
/// turning off a category still replicates the policy change across devices.
pub fn is_key_allowed_by_policy(key: &str, policy: &SyncCategoryPolicy) -> bool {
    if key == setting_keys::SYNC_CATEGORIES.key || key == registry::keys::SYNC_AUTO.key {
        return true;
    }
    match sync_category_for_key(key) {
        Some(category) => policy.is_enabled(category),
        None => false,
    }
}

// ===================================================================
// Per-profile sync policy & conflict persistence
// ===================================================================

/// Strictly parse a serialized [`SyncCategoryPolicy`] JSON object.
///
/// Rejects invalid JSON, non-object payloads, unknown category keys, missing
/// category keys, and non-boolean values so malformed policy state never
/// silently falls back to permissive defaults.
pub fn parse_category_policy(raw: &str) -> Result<SyncCategoryPolicy, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("corrupt sync category policy: {e}"))?;
    let Some(map) = value.as_object() else {
        return Err("corrupt sync category policy: expected JSON object".to_string());
    };
    for key in map.keys() {
        if SyncCategoryId::parse(key).is_none() {
            return Err(format!(
                "corrupt sync category policy: unknown category '{key}'"
            ));
        }
    }
    fn required_bool(
        map: &serde_json::Map<String, serde_json::Value>,
        field: &str,
    ) -> Result<bool, String> {
        match map.get(field) {
            Some(serde_json::Value::Bool(v)) => Ok(*v),
            Some(_) => Err(format!(
                "corrupt sync category policy: '{field}' must be a boolean"
            )),
            None => Err(format!(
                "corrupt sync category policy: missing category '{field}'"
            )),
        }
    }
    Ok(SyncCategoryPolicy {
        appearance: required_bool(map, "appearance")?,
        input: required_bool(map, "input")?,
        learning: required_bool(map, "learning")?,
        notifications: required_bool(map, "notifications")?,
        chat: required_bool(map, "chat")?,
        guardian: required_bool(map, "guardian")?,
        integrity: required_bool(map, "integrity")?,
        privacy: required_bool(map, "privacy")?,
    })
}

/// Read the active profile's category sync policy.
///
/// Distinguishes a genuinely absent row (`Ok(SyncCategoryPolicy::default())`)
/// from unreadable DB state or malformed policy JSON (`Err`), so replication
/// suspends rather than silently falling back to defaults.
pub fn get_category_policy(conn: &Connection) -> Result<SyncCategoryPolicy, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![setting_keys::SYNC_CATEGORIES.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to read sync category policy: {e}"))?;

    match raw {
        None => Ok(SyncCategoryPolicy::default()),
        Some(s) => parse_category_policy(&s),
    }
}

/// Persist the active profile's category sync policy.
pub fn set_category_policy(
    conn: &Connection,
    policy: &SyncCategoryPolicy,
) -> Result<SyncCategoryPolicy, String> {
    let encoded = serde_json::to_string(policy).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, 'sync', datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             scope = 'sync',
             updated_at = datetime('now')",
        params![setting_keys::SYNC_CATEGORIES.key, encoded],
    )
    .map_err(|e| e.to_string())?;
    Ok(policy.clone())
}

/// Read this device's conflict handling strategy.
///
/// Distinguishes a genuinely absent row (`Ok(SyncConflictStrategy::default())`)
/// from unreadable DB state or an unknown/malformed strategy value (`Err`),
/// avoiding any silent fallback to LWW.
pub fn get_conflict_strategy(conn: &Connection) -> Result<SyncConflictStrategy, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![setting_keys::SYNC_CONFLICT_STRATEGY.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to read sync conflict strategy: {e}"))?;

    match raw {
        None => Ok(SyncConflictStrategy::default()),
        Some(s) => SyncConflictStrategy::parse(&s)
            .ok_or_else(|| format!("corrupt sync conflict strategy: '{s}'")),
    }
}

/// Verify that category policy, conflict strategy, restored holds, and conflict
/// state are all readable and valid before allowing inbound or outbound sync.
pub fn ensure_sync_policy_readable(
    conn: &Connection,
) -> Result<(SyncCategoryPolicy, SyncConflictStrategy), String> {
    let policy = get_category_policy(conn)?;
    let strategy = get_conflict_strategy(conn)?;
    let _ = list_restored_holds(conn)?;
    let _ = list_conflicts(conn)?;
    Ok((policy, strategy))
}

/// Persist the device's conflict handling strategy (`scope = 'device'`).
pub fn set_conflict_strategy(
    conn: &Connection,
    strategy: SyncConflictStrategy,
) -> Result<SyncConflictStrategy, String> {
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, 'device', datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             scope = 'device',
             updated_at = datetime('now')",
        params![setting_keys::SYNC_CONFLICT_STRATEGY.key, strategy.as_str()],
    )
    .map_err(|e| e.to_string())?;
    Ok(strategy)
}

fn conflict_review_revision(c: &SyncConflict) -> String {
    let mut hasher = Sha256::new();
    for part in [
        c.key.as_str(),
        c.local_value.as_str(),
        c.local_updated_at.as_str(),
        c.remote_value.as_str(),
        c.remote_updated_at.as_str(),
        c.peer_id.as_str(),
        c.detected_at.as_str(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"\x1f");
    }
    hex::encode(hasher.finalize())
}

/// List pending setting conflicts on this device.
///
/// Distinguishes a genuinely absent row (`Ok(vec![])`) from unreadable DB state
/// or malformed JSON (`Err`).
pub fn list_conflicts(conn: &Connection) -> Result<Vec<SyncConflict>, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![setting_keys::SYNC_PENDING_CONFLICTS.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to read sync conflict state: {e}"))?;

    match raw {
        None => Ok(Vec::new()),
        Some(s) => {
            let mut conflicts = serde_json::from_str::<Vec<SyncConflict>>(&s)
                .map_err(|e| format!("corrupt sync conflict state: {e}"))?;
            for conflict in &mut conflicts {
                conflict.review_revision = conflict_review_revision(conflict);
                conflict.relaxes_restriction = is_relaxing_sync_change(
                    &conflict.key,
                    &conflict.local_value,
                    &conflict.remote_value,
                );
            }
            Ok(conflicts)
        }
    }
}

fn save_conflicts(conn: &Connection, conflicts: &[SyncConflict]) -> Result<(), String> {
    let encoded = serde_json::to_string(conflicts).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, 'device', datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             scope = 'device',
             updated_at = datetime('now')",
        params![setting_keys::SYNC_PENDING_CONFLICTS.key, encoded],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Upsert a pending conflict for a setting key (one pending entry per key).
pub fn record_conflict(conn: &Connection, mut conflict: SyncConflict) -> Result<(), String> {
    let mut conflicts = list_conflicts(conn)?;
    conflict.review_revision = conflict_review_revision(&conflict);
    conflict.relaxes_restriction =
        is_relaxing_sync_change(&conflict.key, &conflict.local_value, &conflict.remote_value);
    conflicts.retain(|c| c.key != conflict.key);
    conflicts.push(conflict);
    save_conflicts(conn, &conflicts)
}

/// Resolve a pending conflict by keeping the local value or applying the
/// remote value. Returns `Ok(Some(key))` when the local setting value changed.
///
/// Runs atomically, refuses stale review data if either the local setting or
/// the remote conflict changed since the user reviewed it, and never implicitly
/// drops any restored local hold.
pub fn resolve_conflict(
    conn: &Connection,
    key: &str,
    choice: SyncConflictChoice,
    expected_local_value: &str,
    expected_remote_value: &str,
    expected_revision: &str,
) -> Result<Option<String>, String> {
    crate::db::with_transaction(conn, || {
        // Fail closed if restored hold state is corrupt or unreadable; resolving
        // a conflict must never proceed over broken hold state or drop holds.
        let _ = read_stored_restored_holds(conn)?;

        let mut conflicts = list_conflicts(conn)?;
        let Some(pos) = conflicts.iter().position(|c| c.key == key) else {
            return Err(format!(
                "stale conflict review for '{key}': conflict is no longer pending"
            ));
        };
        let conflict = conflicts.remove(pos);

        // Guard against stale remote conflict replacement or concurrent changes.
        if conflict.remote_value != expected_remote_value
            || conflict.local_value != expected_local_value
            || conflict.review_revision != expected_revision
        {
            return Err(format!(
                "stale conflict review for '{}': conflict changed since you reviewed it; refresh and re-review",
                conflict.key
            ));
        }

        // Guard against stale local state: verify the current local value and
        // row revision still match what the user reviewed.
        let local_row = current_setting_row(conn, &conflict.key)?;
        let current_local = match &local_row {
            Some((v, _)) => v.clone(),
            None => setting_default_value(conn, &conflict.key)?,
        };
        if current_local != conflict.local_value {
            return Err(format!(
                "stale conflict review for '{}': local value changed since conflict was recorded",
                conflict.key
            ));
        }
        if let Some((_, current_ts)) = &local_row {
            if current_ts != &conflict.local_updated_at {
                return Err(format!(
                    "stale conflict review for '{}': local revision changed since conflict was recorded",
                    conflict.key
                ));
            }
        }

        let changed = match choice {
            SyncConflictChoice::KeepLocal => {
                // Touch updated_at if an override row exists so the local
                // decision wins future LWW syncs.
                conn.execute(
                    "UPDATE app_settings SET updated_at = datetime('now') WHERE key = ?1",
                    params![conflict.key],
                )
                .map_err(|e| e.to_string())?;
                None
            }
            SyncConflictChoice::ApplyRemote => {
                if !is_valid_setting_value(&conflict.key, &conflict.remote_value) {
                    return Err(format!(
                        "invalid remote value for setting '{}'",
                        conflict.key
                    ));
                }
                SettingsStore::set_raw(conn, &conflict.key, &conflict.remote_value)
                    .map_err(|e| e.to_string())?;
                Some(conflict.key)
            }
        };

        save_conflicts(conn, &conflicts)?;
        Ok(changed)
    })
}

/// Persisted form of a restored local hold stored in `sync.restored_local_hold`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredRestoredHold {
    key: String,
    category: SyncCategoryId,
    label: String,
    restored_value: String,
    held_at: String,
    #[serde(default)]
    hold_revision: String,
}

fn read_stored_restored_holds(conn: &Connection) -> Result<Vec<StoredRestoredHold>, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![setting_keys::SYNC_RESTORED_LOCAL_HOLD.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("failed to read restored local hold state: {e}"))?;

    match raw {
        None => Ok(Vec::new()),
        Some(s) => serde_json::from_str::<Vec<StoredRestoredHold>>(&s)
            .map_err(|e| format!("corrupt restored local hold state: {e}")),
    }
}

fn hold_review_revision(
    stored: &StoredRestoredHold,
    current_value: &str,
    is_default: bool,
    current_updated_at: Option<&str>,
    conflict: Option<&SyncConflict>,
) -> String {
    let hold_rev = if stored.hold_revision.is_empty() {
        stored.held_at.as_str()
    } else {
        stored.hold_revision.as_str()
    };
    let mut hasher = Sha256::new();
    for part in [
        stored.key.as_str(),
        hold_rev,
        stored.held_at.as_str(),
        stored.restored_value.as_str(),
        current_value,
        if is_default { "default" } else { "override" },
        current_updated_at.unwrap_or(""),
        conflict.map(|c| c.review_revision.as_str()).unwrap_or(""),
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"\x1f");
    }
    hex::encode(hasher.finalize())
}

/// List restored preferences currently held locally pending explicit sync review.
///
/// Hydrates each entry with the live effective value and a `review_revision`
/// binding approval to the current value, local row revision, hold revision,
/// and any pending conflict on that key.
///
/// Distinguishes a genuinely absent row (`Ok(vec![])`) from unreadable DB state
/// or malformed JSON (`Err`), so callers fail closed rather than silently
/// treating corrupt hold state as empty.
pub fn list_restored_holds(conn: &Connection) -> Result<Vec<RestoredLocalHoldEntry>, String> {
    let stored = read_stored_restored_holds(conn)?;
    if stored.is_empty() {
        return Ok(Vec::new());
    }
    let conflicts = list_conflicts(conn)?;
    let conflict_by_key: HashMap<&str, &SyncConflict> =
        conflicts.iter().map(|c| (c.key.as_str(), c)).collect();

    let mut out = Vec::with_capacity(stored.len());
    for entry in stored {
        let row = current_setting_row(conn, &entry.key)?;
        let (current_value, is_default, current_updated_at) = match row {
            Some((v, ts)) => (v, false, Some(ts)),
            None => (setting_default_value(conn, &entry.key)?, true, None),
        };
        let conflict = conflict_by_key.get(entry.key.as_str()).copied();
        let review_revision = hold_review_revision(
            &entry,
            &current_value,
            is_default,
            current_updated_at.as_deref(),
            conflict,
        );
        let hold_revision = if entry.hold_revision.is_empty() {
            entry.held_at.clone()
        } else {
            entry.hold_revision
        };
        out.push(RestoredLocalHoldEntry {
            key: entry.key,
            category: entry.category,
            label: entry.label,
            restored_value: entry.restored_value,
            held_at: entry.held_at,
            hold_revision,
            current_value,
            is_default,
            review_revision,
        });
    }
    Ok(out)
}

/// Set of setting keys currently held locally after a backup restore.
///
/// Propagates DB and JSON parse errors so sync/restore/release fail closed.
pub fn held_restored_keys(conn: &Connection) -> Result<HashSet<String>, String> {
    Ok(read_stored_restored_holds(conn)?
        .into_iter()
        .map(|entry| entry.key)
        .collect())
}

fn save_restored_holds(conn: &Connection, holds: &[StoredRestoredHold]) -> Result<(), String> {
    let encoded = serde_json::to_string(holds).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, 'device', datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             scope = 'device',
             updated_at = datetime('now')",
        params![setting_keys::SYNC_RESTORED_LOCAL_HOLD.key, encoded],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn upsert_restored_holds(
    conn: &Connection,
    additions: &[StoredRestoredHold],
) -> Result<(), String> {
    let mut holds = read_stored_restored_holds(conn)?;
    if additions.is_empty() {
        return Ok(());
    }
    for entry in additions {
        holds.retain(|existing| existing.key != entry.key);
        holds.push(entry.clone());
    }
    holds.sort_by(|a, b| a.key.cmp(&b.key));
    save_restored_holds(conn, &holds)
}

/// Explicitly release the specified held keys so they participate in
/// cross-device sync again.
///
/// Atomically verifies every approval against the current effective value and
/// `review_revision` (catching post-preview edits, resets, re-restores,
/// conflict changes, and concurrent window releases). If any item is stale,
/// no holds are released. Fails closed on corrupt/unreadable hold or conflict
/// state.
///
/// Returns `(released_keys, remaining_holds)`.
pub fn release_restored_holds(
    conn: &Connection,
    approvals: &[RestoredHoldReleaseApproval],
) -> Result<(Vec<String>, Vec<RestoredLocalHoldEntry>), String> {
    if approvals.is_empty() {
        return Ok((Vec::new(), list_restored_holds(conn)?));
    }

    crate::db::with_transaction(conn, || {
        let mut seen = HashSet::with_capacity(approvals.len());
        for approval in approvals {
            if !seen.insert(approval.key.as_str()) {
                return Err(format!(
                    "stale hold release: duplicate approval for '{}'",
                    approval.key
                ));
            }
        }

        let current = list_restored_holds(conn)?;
        let current_by_key: HashMap<&str, &RestoredLocalHoldEntry> =
            current.iter().map(|e| (e.key.as_str(), e)).collect();

        for approval in approvals {
            let Some(entry) = current_by_key.get(approval.key.as_str()) else {
                return Err(format!(
                    "stale hold release: '{}' is no longer held locally",
                    approval.key
                ));
            };
            if entry.current_value != approval.expected_value {
                return Err(format!(
                    "stale hold release: '{}' value changed since you reviewed it; refresh and re-review before releasing",
                    approval.key
                ));
            }
            if entry.review_revision != approval.expected_revision {
                return Err(format!(
                    "stale hold release: '{}' changed since you reviewed it; refresh and re-review before releasing",
                    approval.key
                ));
            }
        }

        let stored = read_stored_restored_holds(conn)?;
        let mut released = Vec::with_capacity(approvals.len());
        let mut remaining_stored = Vec::new();

        for entry in stored {
            if seen.contains(entry.key.as_str()) {
                let is_default = current_by_key
                    .get(entry.key.as_str())
                    .is_some_and(|hydrated| hydrated.is_default);
                if !is_default {
                    // Refresh updated_at so the explicitly approved local value
                    // can propagate cleanly on the next sync.
                    conn.execute(
                        "UPDATE app_settings SET updated_at = datetime('now') WHERE key = ?1",
                        params![entry.key],
                    )
                    .map_err(|e| e.to_string())?;
                }
                released.push(entry.key);
            } else {
                remaining_stored.push(entry);
            }
        }

        save_restored_holds(conn, &remaining_stored)?;
        let remaining = list_restored_holds(conn)?;
        Ok((released, remaining))
    })
}

/// Whether transitioning `key` from `current_value` to `target_value` via sync
/// relaxes a privacy, security, safeguard, graph visibility, or sync-category
/// restriction and therefore requires explicit user conflict review.
fn is_relaxing_sync_change(key: &str, current_value: &str, target_value: &str) -> bool {
    if crate::settings::policy::is_relaxing_restriction(key, current_value, target_value) {
        return true;
    }
    if key == setting_keys::SYNC_CATEGORIES.key {
        if let (Ok(cur), Ok(tgt)) = (
            parse_category_policy(current_value),
            parse_category_policy(target_value),
        ) {
            return SyncCategoryId::ALL
                .iter()
                .any(|&cat| !cur.is_enabled(cat) && tgt.is_enabled(cat));
        }
    }
    false
}

/// Apply one inbound synced setting row respecting the profile's category
/// policy, restored local holds, restriction-relaxation safeguards, and
/// conflict handling strategy.
///
/// Validates malformed incoming `sync.categories` policies and typed policy
/// constraints before persistence, blocks silent relaxation of sensitive
/// policies (including `instructor.graph_prefs` and category re-enablement)
/// across LWW, KeepRemote, and absent local rows by requiring explicit conflict
/// review, propagates DB/parse errors from hold or conflict state so inbound
/// sync fails closed, and protects held keys even when their `app_settings`
/// override row was deleted by a local reset.
///
/// Returns `(applied, conflict_recorded)`.
pub fn apply_inbound_setting_with_policy(
    conn: &Connection,
    key: &str,
    value: &str,
    remote_updated_at: &str,
    peer_id: &str,
    policy: &SyncCategoryPolicy,
    strategy: SyncConflictStrategy,
) -> Result<(bool, bool), String> {
    if !is_key_allowed_by_policy(key, policy) {
        return Ok((false, false));
    }

    let Some(meta) = registry::lookup(key) else {
        return Ok((false, false));
    };
    if meta.scope != Scope::Sync {
        return Ok((false, false));
    }

    // Validate malformed incoming sync.categories policy and typed setting
    // policy constraints before any persistence or conflict recording so a peer
    // can never poison sync policy or bypass validation via apply_sync_row/set_raw.
    if !is_valid_setting_value(key, value) {
        if key == setting_keys::SYNC_CATEGORIES.key {
            log::warn!("sync: ignoring malformed inbound sync.categories policy");
        }
        return Ok((false, false));
    }

    // Restored preferences on local hold must NOT be overwritten or silently
    // released by inbound sync until the user explicitly reviews them — even
    // if the local `app_settings` row was deleted by a reset to default.
    let holds = read_stored_restored_holds(conn)?;
    let held_entry = holds.iter().find(|entry| entry.key == key);

    let local_row = current_setting_row(conn, key)?;
    let (effective_local_val, effective_local_ts) = match &local_row {
        Some((v, ts)) => (v.clone(), ts.clone()),
        None => (
            setting_default_value(conn, key)?,
            held_entry.map(|h| h.held_at.clone()).unwrap_or_default(),
        ),
    };

    if effective_local_val == value {
        // A replicated reset still supersedes a legacy fallback. Keep its
        // revision even when both devices already have the same value, so
        // an older customization cannot resurface from another peer.
        if held_entry.is_none() && crate::settings::keeps_synced_default(key) {
            let applied = SettingsStore::apply_sync_row(conn, key, value, remote_updated_at)
                .map_err(|e| e.to_string())?;
            return Ok((applied && local_row.is_none(), false));
        }
        return Ok((false, false));
    }

    let category = sync_category_for_key(key).unwrap_or(SyncCategoryId::Privacy);
    let relaxes = is_relaxing_sync_change(key, &effective_local_val, value);

    if held_entry.is_some() {
        let label = setting_label(conn, key);
        record_conflict(
            conn,
            SyncConflict {
                key: key.to_string(),
                category,
                label,
                local_value: effective_local_val,
                local_updated_at: effective_local_ts,
                remote_value: value.to_string(),
                remote_updated_at: remote_updated_at.to_string(),
                peer_id: peer_id.to_string(),
                detected_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                review_revision: String::new(),
                relaxes_restriction: relaxes,
            },
        )?;
        return Ok((false, true));
    }

    // Never silently relax a sensitive privacy, security, safeguard, graph
    // visibility, or sync-category restriction via LWW, KeepRemote, or an
    // absent local row — always require explicit conflict review.
    if relaxes {
        if strategy == SyncConflictStrategy::Lww
            && local_row
                .as_ref()
                .is_some_and(|(_, ts)| ts.as_str() >= remote_updated_at)
        {
            return Ok((false, false));
        }
        let label = setting_label(conn, key);
        record_conflict(
            conn,
            SyncConflict {
                key: key.to_string(),
                category,
                label,
                local_value: effective_local_val,
                local_updated_at: effective_local_ts,
                remote_value: value.to_string(),
                remote_updated_at: remote_updated_at.to_string(),
                peer_id: peer_id.to_string(),
                detected_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                review_revision: String::new(),
                relaxes_restriction: true,
            },
        )?;
        return Ok((false, true));
    }

    if let Some((local_val, local_ts)) = local_row {
        match strategy {
            SyncConflictStrategy::Lww => {
                let applied = SettingsStore::apply_sync_row(conn, key, value, remote_updated_at)
                    .map_err(|e| e.to_string())?;
                return Ok((applied, false));
            }
            SyncConflictStrategy::KeepRemote => {
                SettingsStore::set_raw(conn, key, value).map_err(|e| e.to_string())?;
                return Ok((true, false));
            }
            SyncConflictStrategy::KeepLocal | SyncConflictStrategy::Manual => {
                let label = setting_label(conn, key);
                record_conflict(
                    conn,
                    SyncConflict {
                        key: key.to_string(),
                        category,
                        label,
                        local_value: local_val,
                        local_updated_at: local_ts,
                        remote_value: value.to_string(),
                        remote_updated_at: remote_updated_at.to_string(),
                        peer_id: peer_id.to_string(),
                        detected_at: chrono::Utc::now()
                            .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                        review_revision: String::new(),
                        relaxes_restriction: false,
                    },
                )?;
                return Ok((false, true));
            }
        }
    }

    let applied = SettingsStore::apply_sync_row(conn, key, value, remote_updated_at)
        .map_err(|e| e.to_string())?;
    Ok((applied, false))
}

fn is_valid_setting_value(key: &str, value: &str) -> bool {
    if key == setting_keys::SYNC_CATEGORIES.key {
        return parse_category_policy(value).is_ok();
    }
    let Some(meta) = registry::lookup(key) else {
        return false;
    };
    crate::settings::policy::validate_value(key, meta, value)
}

fn setting_label(conn: &Connection, key: &str) -> String {
    SettingsStore::list_all(conn)
        .ok()
        .and_then(|entries| {
            entries
                .into_iter()
                .find(|e| e.key == key)
                .map(|e| e.label.to_string())
        })
        .unwrap_or_else(|| key.to_string())
}

fn setting_default_value(conn: &Connection, key: &str) -> Result<String, String> {
    let entries = SettingsStore::list_all(conn).map_err(|e| e.to_string())?;
    entries
        .into_iter()
        .find(|e| e.key == key)
        .map(|e| e.default_value)
        .ok_or_else(|| format!("unknown setting key '{key}'"))
}

fn current_setting_row(conn: &Connection, key: &str) -> Result<Option<(String, String)>, String> {
    conn.query_row(
        "SELECT value, updated_at FROM app_settings WHERE key = ?1",
        params![key],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(|e| e.to_string())
}

// ===================================================================
// Encrypted preference backup & selective restore
// ===================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupPayloadEntry {
    key: String,
    category: SyncCategoryId,
    value: String,
    is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupPlaintextPayload {
    format: String,
    version: u32,
    created_at: String,
    excluded_classes: Vec<String>,
    entries: Vec<BackupPayloadEntry>,
    payload_sha256: String,
}

fn canonical_entries_digest(entries: &[BackupPayloadEntry]) -> String {
    let mut hasher = Sha256::new();
    let mut sorted: Vec<&BackupPayloadEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.key.cmp(&b.key));
    for entry in sorted {
        hasher.update(entry.key.as_bytes());
        hasher.update(b"\x1f");
        hasher.update(entry.category.as_str().as_bytes());
        hasher.update(b"\x1f");
        hasher.update(entry.value.as_bytes());
        hasher.update(b"\x1e");
    }
    hex::encode(hasher.finalize())
}

fn build_backup_aad(
    format: &str,
    version: u32,
    created_at: &str,
    kdf: &BackupKdfParams,
    cipher: &str,
) -> Vec<u8> {
    format!(
        "{format}|v{version}|{created_at}|{}|{}|{}|{}|{}|{}|{cipher}",
        kdf.algorithm, kdf.version, kdf.memory_kib, kdf.iterations, kdf.parallelism, kdf.salt_b64
    )
    .into_bytes()
}

fn derive_backup_key(
    passphrase: &str,
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<Zeroizing<[u8; 32]>, BackupError> {
    let params = argon2::Params::new(memory_kib, iterations, parallelism, Some(32))
        .map_err(|e| BackupError::Crypto(format!("invalid Argon2id params: {e}")))?;
    let argon2 = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);

    let mut master = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, master.as_mut_slice())
        .map_err(|e| BackupError::Crypto(format!("Argon2id key derivation failed: {e}")))?;

    let hk = Hkdf::<Sha256>::new(Some(salt), master.as_slice());
    let mut key = Zeroizing::new([0u8; 32]);
    hk.expand(BACKUP_HKDF_INFO, key.as_mut_slice())
        .map_err(|_| BackupError::Crypto("HKDF expansion failed".into()))?;
    Ok(key)
}

#[derive(Debug)]
struct SealedBackup {
    bundle_json: String,
    created_at: String,
    excluded_classes: Vec<String>,
}

/// Encrypt entries already chosen for export into a backup bundle.
fn seal_backup_entries(
    passphrase: &str,
    entries: Vec<BackupPayloadEntry>,
) -> Result<SealedBackup, BackupError> {
    let created_at = chrono::Utc::now().to_rfc3339();
    let excluded_classes: Vec<String> = EXCLUDED_BACKUP_CLASSES
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let payload_sha256 = canonical_entries_digest(&entries);

    let payload = BackupPlaintextPayload {
        format: BACKUP_FORMAT.to_string(),
        version: BACKUP_VERSION,
        created_at: created_at.clone(),
        excluded_classes: excluded_classes.clone(),
        entries,
        payload_sha256,
    };

    let plaintext = Zeroizing::new(
        serde_json::to_vec(&payload)
            .map_err(|e| BackupError::Crypto(format!("serialize payload: {e}")))?,
    );

    let mut salt = [0u8; BACKUP_SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let mut nonce_bytes = [0u8; BACKUP_NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);

    let kdf = BackupKdfParams {
        algorithm: BACKUP_KDF_ALGO.to_string(),
        version: BACKUP_KDF_VERSION,
        memory_kib: BACKUP_ARGON2_MEMORY_KIB,
        iterations: BACKUP_ARGON2_ITERATIONS,
        parallelism: BACKUP_ARGON2_PARALLELISM,
        salt_b64: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(salt),
    };

    let key = derive_backup_key(
        passphrase,
        &salt,
        kdf.memory_kib,
        kdf.iterations,
        kdf.parallelism,
    )?;

    let aad = build_backup_aad(
        BACKUP_FORMAT,
        BACKUP_VERSION,
        &created_at,
        &kdf,
        BACKUP_CIPHER,
    );
    let cipher = Aes256Gcm::new_from_slice(key.as_slice())
        .map_err(|e| BackupError::Crypto(format!("cipher init: {e}")))?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext.as_slice(),
                aad: aad.as_slice(),
            },
        )
        .map_err(|_| BackupError::Crypto("AES-256-GCM encryption failed".into()))?;

    let envelope = EncryptedBackupEnvelope {
        format: BACKUP_FORMAT.to_string(),
        version: BACKUP_VERSION,
        created_at: created_at.clone(),
        kdf,
        cipher: BACKUP_CIPHER.to_string(),
        nonce_b64: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(nonce_bytes),
        ciphertext_b64: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ciphertext),
    };

    let bundle_json = serde_json::to_string_pretty(&envelope)
        .map_err(|e| BackupError::Crypto(format!("serialize envelope: {e}")))?;

    Ok(SealedBackup {
        bundle_json,
        created_at,
        excluded_classes,
    })
}

/// Export an encrypted preference backup for the active profile.
///
/// Only includes eligible `Scope::Sync` preferences matching `categories`
/// (or all eligible categories if `categories` is `None`). Never includes
/// grants, secrets, or device layouts.
pub fn export_preference_backup(
    conn: &Connection,
    passphrase: &str,
    categories: Option<&[SyncCategoryId]>,
) -> Result<BackupExportResult, BackupError> {
    if passphrase.chars().count() < MIN_PASSPHRASE_LEN {
        return Err(BackupError::WeakPassphrase);
    }

    let allowed_categories: HashSet<SyncCategoryId> = match categories {
        Some(list) => {
            if list.is_empty() {
                return Err(BackupError::NoCategoriesSelected);
            }
            list.iter().copied().collect()
        }
        None => SyncCategoryId::ALL.iter().copied().collect(),
    };

    let all = SettingsStore::list_all(conn).map_err(|e| BackupError::Db(e.to_string()))?;
    let mut entries = Vec::new();
    let mut included_set = HashSet::new();

    for entry in all {
        let Ok(category) = backup_category_for_key(entry.key) else {
            continue;
        };
        if !allowed_categories.contains(&category) {
            continue;
        }
        included_set.insert(category);
        entries.push(BackupPayloadEntry {
            key: entry.key.to_string(),
            category,
            value: entry.current_value,
            is_default: entry.is_default,
        });
    }

    entries.sort_by(|a, b| a.key.cmp(&b.key));
    let setting_count = entries.len();
    let SealedBackup {
        bundle_json,
        created_at,
        excluded_classes,
    } = seal_backup_entries(passphrase, entries)?;

    let included_categories: Vec<SyncCategoryId> = SyncCategoryId::ALL
        .iter()
        .copied()
        .filter(|c| included_set.contains(c))
        .collect();

    Ok(BackupExportResult {
        bundle_json,
        created_at,
        included_categories,
        setting_count,
        excluded_classes,
        cipher: BACKUP_CIPHER.to_string(),
        kdf: BACKUP_KDF_ALGO.to_string(),
    })
}

fn decrypt_and_verify_backup(
    bundle_json: &str,
    passphrase: &str,
) -> Result<(EncryptedBackupEnvelope, BackupPlaintextPayload), BackupError> {
    if passphrase.is_empty() {
        return Err(BackupError::DecryptionFailed);
    }

    let envelope: EncryptedBackupEnvelope = serde_json::from_str(bundle_json.trim())
        .map_err(|e| BackupError::InvalidBundle(e.to_string()))?;

    if envelope.format != BACKUP_FORMAT || envelope.version != BACKUP_VERSION {
        return Err(BackupError::UnsupportedVersion);
    }
    if envelope.cipher != BACKUP_CIPHER {
        return Err(BackupError::UnsupportedVersion);
    }
    if envelope.kdf.algorithm != BACKUP_KDF_ALGO || envelope.kdf.version != BACKUP_KDF_VERSION {
        return Err(BackupError::UnsupportedVersion);
    }
    // Bound KDF cost so a crafted file cannot DoS memory/CPU.
    if envelope.kdf.memory_kib < 8 * 1024
        || envelope.kdf.memory_kib > 256 * 1024
        || envelope.kdf.iterations == 0
        || envelope.kdf.iterations > 10
        || envelope.kdf.parallelism == 0
        || envelope.kdf.parallelism > 8
    {
        return Err(BackupError::InvalidBundle(
            "KDF parameters out of safe bounds".into(),
        ));
    }

    let salt = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&envelope.kdf.salt_b64)
        .map_err(|e| BackupError::InvalidBundle(format!("invalid salt: {e}")))?;
    if salt.len() != BACKUP_SALT_LEN {
        return Err(BackupError::InvalidBundle("invalid salt length".into()));
    }

    let nonce_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&envelope.nonce_b64)
        .map_err(|e| BackupError::InvalidBundle(format!("invalid nonce: {e}")))?;
    if nonce_bytes.len() != BACKUP_NONCE_LEN {
        return Err(BackupError::InvalidBundle("invalid nonce length".into()));
    }

    let ciphertext = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&envelope.ciphertext_b64)
        .map_err(|e| BackupError::InvalidBundle(format!("invalid ciphertext: {e}")))?;

    let key = derive_backup_key(
        passphrase,
        &salt,
        envelope.kdf.memory_kib,
        envelope.kdf.iterations,
        envelope.kdf.parallelism,
    )?;

    let aad = build_backup_aad(
        &envelope.format,
        envelope.version,
        &envelope.created_at,
        &envelope.kdf,
        &envelope.cipher,
    );
    let cipher = Aes256Gcm::new_from_slice(key.as_slice())
        .map_err(|e| BackupError::Crypto(format!("cipher init: {e}")))?;
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: ciphertext.as_slice(),
                    aad: aad.as_slice(),
                },
            )
            .map_err(|_| BackupError::DecryptionFailed)?,
    );

    let payload: BackupPlaintextPayload = serde_json::from_slice(&plaintext)
        .map_err(|e| BackupError::InvalidBundle(format!("invalid decrypted payload: {e}")))?;

    if payload.format != BACKUP_FORMAT || payload.version != BACKUP_VERSION {
        return Err(BackupError::UnsupportedVersion);
    }

    let expected_digest = canonical_entries_digest(&payload.entries);
    if payload.payload_sha256 != expected_digest {
        return Err(BackupError::IntegrityMismatch);
    }

    Ok((envelope, payload))
}

/// Verify and decrypt an encrypted preference backup and compute a per-key
/// diff against the active profile's current settings.
pub fn inspect_preference_backup(
    conn: &Connection,
    bundle_json: &str,
    passphrase: &str,
) -> Result<BackupInspectResult, BackupError> {
    let (envelope, payload) = decrypt_and_verify_backup(bundle_json, passphrase)?;
    let current_entries =
        SettingsStore::list_all(conn).map_err(|e| BackupError::Db(e.to_string()))?;
    let current_by_key: HashMap<&str, &SettingEntry> =
        current_entries.iter().map(|e| (e.key, e)).collect();

    let mut diffs = Vec::with_capacity(payload.entries.len());
    let mut cat_counts: BTreeMap<&'static str, BackupCategorySummary> = BTreeMap::new();
    let mut changed_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut rejected_count = 0usize;

    for entry in &payload.entries {
        let (category_opt, status, reject_reason, label, current_value, default_value) =
            match backup_category_for_key(&entry.key) {
                Err(reason) => {
                    rejected_count += 1;
                    (
                        None,
                        BackupDiffStatus::Rejected,
                        Some(reason.to_string()),
                        entry.key.clone(),
                        String::new(),
                        String::new(),
                    )
                }
                Ok(category) => {
                    if !is_valid_setting_value(&entry.key, &entry.value) {
                        rejected_count += 1;
                        let current = current_by_key.get(entry.key.as_str());
                        (
                            Some(category),
                            BackupDiffStatus::Rejected,
                            Some("value does not match key schema or allowed values".to_string()),
                            current
                                .map(|c| c.label.to_string())
                                .unwrap_or_else(|| entry.key.clone()),
                            current.map(|c| c.current_value.clone()).unwrap_or_default(),
                            current.map(|c| c.default_value.clone()).unwrap_or_default(),
                        )
                    } else if let Some(current) = current_by_key.get(entry.key.as_str()) {
                        let status = if current.current_value == entry.value {
                            unchanged_count += 1;
                            BackupDiffStatus::Unchanged
                        } else if current.is_default {
                            changed_count += 1;
                            BackupDiffStatus::Added
                        } else {
                            changed_count += 1;
                            BackupDiffStatus::Changed
                        };
                        (
                            Some(category),
                            status,
                            None,
                            current.label.to_string(),
                            current.current_value.clone(),
                            current.default_value.clone(),
                        )
                    } else {
                        rejected_count += 1;
                        (
                            Some(category),
                            BackupDiffStatus::Rejected,
                            Some("setting is not registered in this build".to_string()),
                            entry.key.clone(),
                            String::new(),
                            String::new(),
                        )
                    }
                }
            };

        if let Some(cat) = category_opt {
            let summary = cat_counts
                .entry(cat.as_str())
                .or_insert_with(|| BackupCategorySummary {
                    category: cat,
                    total: 0,
                    changed: 0,
                    unchanged: 0,
                    rejected: 0,
                });
            summary.total += 1;
            match status {
                BackupDiffStatus::Changed | BackupDiffStatus::Added => summary.changed += 1,
                BackupDiffStatus::Unchanged => summary.unchanged += 1,
                BackupDiffStatus::Rejected => summary.rejected += 1,
            }
        }

        diffs.push(BackupSettingDiff {
            key: entry.key.clone(),
            category: category_opt,
            label,
            current_value,
            backup_value: entry.value.clone(),
            default_value,
            status,
            reject_reason,
        });
    }

    let categories = SyncCategoryId::ALL
        .iter()
        .filter_map(|c| cat_counts.remove(c.as_str()))
        .collect();

    Ok(BackupInspectResult {
        verified: true,
        format_version: envelope.version,
        created_at: payload.created_at,
        cipher: envelope.cipher,
        kdf: envelope.kdf.algorithm,
        excluded_classes: EXCLUDED_BACKUP_CLASSES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        categories,
        diffs,
        changed_count,
        unchanged_count,
        rejected_count,
    })
}

/// Selectively restore verified preferences from an encrypted backup bundle.
///
/// Re-verifies the envelope, applies ONLY keys in `selected_keys` that pass
/// backup eligibility and `SettingsStore` validation, and places every applied
/// key onto a durable per-profile local hold inside the same SQLite transaction
/// so restored values stay local until explicit sync review.
pub fn restore_preference_backup(
    conn: &Connection,
    bundle_json: &str,
    passphrase: &str,
    selected_keys: &[String],
) -> Result<BackupRestoreResult, BackupError> {
    let (_envelope, payload) = decrypt_and_verify_backup(bundle_json, passphrase)?;
    let selected: HashSet<&str> = selected_keys.iter().map(String::as_str).collect();

    let mut applied_keys = Vec::new();
    let mut skipped_keys = Vec::new();
    let mut rejected_keys = Vec::new();
    let mut held_keys = Vec::new();

    crate::db::with_transaction(conn, || {
        // Fail closed up front if existing hold state is corrupt or unreadable.
        let _ = read_stored_restored_holds(conn)?;
        let mut new_holds = Vec::new();
        let held_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
        for entry in &payload.entries {
            if !selected.contains(entry.key.as_str()) {
                skipped_keys.push(entry.key.clone());
                continue;
            }
            let Ok(category) = backup_category_for_key(&entry.key) else {
                rejected_keys.push(entry.key.clone());
                continue;
            };
            if !is_valid_setting_value(&entry.key, &entry.value) {
                rejected_keys.push(entry.key.clone());
                continue;
            }
            match SettingsStore::set_raw(conn, &entry.key, &entry.value) {
                Ok(()) => {
                    applied_keys.push(entry.key.clone());
                    held_keys.push(entry.key.clone());
                    new_holds.push(StoredRestoredHold {
                        key: entry.key.clone(),
                        category,
                        label: setting_label(conn, &entry.key),
                        restored_value: entry.value.clone(),
                        held_at: held_at.clone(),
                        hold_revision: uuid::Uuid::new_v4().to_string(),
                    });
                }
                Err(_) => rejected_keys.push(entry.key.clone()),
            }
        }
        upsert_restored_holds(conn, &new_holds)?;
        Ok(())
    })
    .map_err(BackupError::Db)?;

    Ok(BackupRestoreResult {
        applied_keys,
        skipped_keys,
        rejected_keys,
        held_keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::settings::registry::keys;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn approval_for(entry: &RestoredLocalHoldEntry) -> RestoredHoldReleaseApproval {
        RestoredHoldReleaseApproval {
            key: entry.key.clone(),
            expected_value: entry.current_value.clone(),
            expected_revision: entry.review_revision.clone(),
        }
    }

    #[test]
    fn backup_excludes_secrets_grants_device_layouts_and_device_scope() {
        // Secrets
        assert!(backup_category_for_key(keys::CARDANO_CHAIN_API_KEY.key).is_err());
        assert!(backup_category_for_key("vault.mnemonic").is_err());
        assert!(backup_category_for_key("auth.secret_token").is_err());

        // Grants & permissions
        assert!(backup_category_for_key("org.grant_permissions").is_err());
        assert!(backup_category_for_key("mcp.assistant_grants").is_err());
        assert!(backup_category_for_key("plugin.permissions").is_err());
        assert!(backup_category_for_key("plugin.capability_overrides").is_err());

        // Sensitive history
        assert!(backup_category_for_key("search_history.entries").is_err());
        assert!(backup_category_for_key("chat_history.archive").is_err());

        // Device layouts (including 1b543b64 navigation/focus layout keys)
        assert!(backup_category_for_key(keys::WINDOW_GEOMETRY.key).is_err());
        assert!(backup_category_for_key(keys::UI_SIDEBAR_COLLAPSED.key).is_err());
        assert!(backup_category_for_key(keys::UI_SIDEBAR_SECTIONS.key).is_err());
        assert!(backup_category_for_key(keys::UI_ACTIVE_MODE.key).is_err());
        assert!(backup_category_for_key("nav.mobile_tabs").is_err());
        assert!(backup_category_for_key("nav.desktop_layout").is_err());
        assert!(backup_category_for_key("nav.topbar_pinned").is_err());
        assert!(backup_category_for_key("nav.landing_page").is_err());
        assert!(backup_category_for_key("classrooms.member_panel_default").is_err());
        assert!(backup_category_for_key("settings.view_tier").is_err());
        assert!(backup_category_for_key("learning.focus_mode").is_err());
        assert!(backup_category_for_key("learning.focus_auto_hide_chrome").is_err());

        // Device-scoped keys
        assert!(backup_category_for_key(keys::DEVICE_LABEL.key).is_err());
        assert!(backup_category_for_key(keys::STORAGE_QUOTA_BYTES.key).is_err());
        assert!(backup_category_for_key(keys::SEARCH_REMEMBER_RECENT.key).is_err());
        assert!(backup_category_for_key(keys::IDENTITY_LOCAL_DID.key).is_err());

        // Consent, sharing, and sync policy keys must never auto-re-enable from backups.
        assert!(backup_category_for_key(keys::ORGANISATIONS_ENABLED.key).is_err());
        assert!(backup_category_for_key(keys::TALENT_INDEX_CONSENT.key).is_err());
        assert!(backup_category_for_key(keys::TALENT_INDEX_SYNC.key).is_err());
        assert!(backup_category_for_key(keys::CREDENTIAL_STATUS_HOST.key).is_err());
        assert!(backup_category_for_key(keys::SYNC_AUTO.key).is_err());
        assert!(backup_category_for_key(setting_keys::SYNC_CATEGORIES.key).is_err());

        // Safeguard chat.review_before_send is excluded from preference backups.
        assert!(backup_category_for_key(keys::CHAT_REVIEW_BEFORE_SEND.key).is_err());

        // Eligible sync preferences
        assert_eq!(
            backup_category_for_key(keys::UI_THEME.key),
            Ok(SyncCategoryId::Appearance)
        );
        assert_eq!(
            backup_category_for_key(keys::NOTIFICATIONS_ENABLED.key),
            Ok(SyncCategoryId::Notifications)
        );
        assert_eq!(
            backup_category_for_key(keys::CHAT_AUTO_TITLES.key),
            Ok(SyncCategoryId::Chat)
        );
    }

    #[test]
    fn export_inspect_and_selective_restore_roundtrip() {
        let source = test_db();
        SettingsStore::set(source.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        SettingsStore::set(source.conn(), keys::CHAT_AUTO_TITLES, false).unwrap();
        SettingsStore::set(source.conn(), keys::CHAT_REVIEW_BEFORE_SEND, true).unwrap();
        SettingsStore::set(
            source.conn(),
            keys::CARDANO_CHAIN_API_KEY,
            "super-secret-api-key".to_string(),
        )
        .unwrap();
        SettingsStore::set(source.conn(), keys::UI_SIDEBAR_COLLAPSED, true).unwrap();

        let exported = export_preference_backup(
            source.conn(),
            "correct-horse-battery-staple",
            Some(&[SyncCategoryId::Appearance, SyncCategoryId::Chat]),
        )
        .expect("export backup");

        assert_eq!(exported.cipher, BACKUP_CIPHER);
        assert_eq!(exported.kdf, BACKUP_KDF_ALGO);
        assert!(!exported.bundle_json.contains("super-secret-api-key"));
        assert!(!exported.bundle_json.contains("ui.theme"));

        // Target profile starts with defaults.
        let target = test_db();
        let inspected = inspect_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "correct-horse-battery-staple",
        )
        .expect("inspect backup");

        assert!(inspected.verified);
        assert_eq!(inspected.rejected_count, 0);
        assert!(inspected.changed_count >= 2);
        // Secret, layout, and safeguard keys must never appear in exported diffs.
        assert!(!inspected
            .diffs
            .iter()
            .any(|d| d.key == keys::CARDANO_CHAIN_API_KEY.key));
        assert!(!inspected
            .diffs
            .iter()
            .any(|d| d.key == keys::UI_SIDEBAR_COLLAPSED.key));
        assert!(!inspected
            .diffs
            .iter()
            .any(|d| d.key == keys::CHAT_REVIEW_BEFORE_SEND.key));

        // Selectively restore ONLY `ui.theme`, leaving `chat.auto_titles` untouched.
        let restored = restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "correct-horse-battery-staple",
            &[keys::UI_THEME.key.to_string()],
        )
        .expect("selective restore");

        assert_eq!(restored.applied_keys, vec![keys::UI_THEME.key.to_string()]);
        assert_eq!(restored.held_keys, vec![keys::UI_THEME.key.to_string()]);
        assert!(restored
            .skipped_keys
            .contains(&keys::CHAT_AUTO_TITLES.key.to_string()));
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "dark");
        assert!(SettingsStore::get(target.conn(), keys::CHAT_AUTO_TITLES));

        // Restored key is durably held locally: excluded from outbound sync
        // and protected from inbound overwrite until explicitly released.
        let holds = list_restored_holds(target.conn()).unwrap();
        assert_eq!(holds.len(), 1);
        assert_eq!(holds[0].key, keys::UI_THEME.key);

        let outbound = crate::p2p::sync::settings_outbound_snapshot(target.conn()).unwrap();
        assert!(!outbound.iter().any(|r| r.key == keys::UI_THEME.key));

        let (applied, conflict) = apply_inbound_setting_with_policy(
            target.conn(),
            keys::UI_THEME.key,
            "light",
            "2099-01-01T00:00:00Z",
            "peer-1",
            &SyncCategoryPolicy::default(),
            SyncConflictStrategy::Lww,
        )
        .unwrap();
        assert!(!applied);
        assert!(conflict);
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "dark");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 1);

        // Explicit release allows outbound sync again (using fresh review snapshot after conflict).
        let holds_after_conflict = list_restored_holds(target.conn()).unwrap();
        assert_eq!(holds_after_conflict.len(), 1);
        let (released, remaining) =
            release_restored_holds(target.conn(), &[approval_for(&holds_after_conflict[0])])
                .unwrap();
        assert_eq!(released, vec![keys::UI_THEME.key.to_string()]);
        assert!(remaining.is_empty());
        let outbound_after = crate::p2p::sync::settings_outbound_snapshot(target.conn()).unwrap();
        assert!(outbound_after.iter().any(|r| r.key == keys::UI_THEME.key));
    }

    /// Settings this build no longer knows stay out of the way: a profile that
    /// stores them opens, a peer's row is ignored, and a backup restores around them.
    #[test]
    fn retired_settings_are_ignored_by_profiles_sync_and_restore() {
        const RETIRED: &str = "private_views.list";
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, '[]', datetime('now'))",
                [RETIRED],
            )
            .unwrap();
        let listed = SettingsStore::list_all(db.conn()).expect("list settings");
        assert!(listed.iter().all(|entry| entry.key != RETIRED));
        assert!(
            !SettingsStore::apply_sync_row(db.conn(), RETIRED, "[]", "2999-01-01T00:00:00")
                .unwrap()
        );

        let entry = |key: &str, category, value: &str| BackupPayloadEntry {
            key: key.to_string(),
            category,
            value: value.to_string(),
            is_default: false,
        };
        let passphrase = "correct-horse-battery-staple";
        let bundle = seal_backup_entries(
            passphrase,
            vec![
                entry(RETIRED, SyncCategoryId::Learning, "[]"),
                entry(keys::UI_THEME.key, SyncCategoryId::Appearance, "dark"),
            ],
        )
        .unwrap()
        .bundle_json;
        let inspected = inspect_preference_backup(db.conn(), &bundle, passphrase).unwrap();
        assert_eq!(inspected.rejected_count, 1);
        let restored = restore_preference_backup(
            db.conn(),
            &bundle,
            passphrase,
            &[RETIRED.to_string(), keys::UI_THEME.key.to_string()],
        )
        .expect("the rest of the backup restores");
        assert_eq!(restored.applied_keys, [keys::UI_THEME.key]);
        assert_eq!(restored.rejected_keys, [RETIRED]);
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");
    }

    #[test]
    fn backup_rejects_weak_passphrase_wrong_passphrase_and_tampering() {
        let db = test_db();
        let weak = export_preference_backup(db.conn(), "short", None);
        assert!(matches!(weak, Err(BackupError::WeakPassphrase)));

        let exported =
            export_preference_backup(db.conn(), "strong-passphrase-123", None).expect("export");

        // Wrong passphrase must fail decryption.
        let wrong = inspect_preference_backup(db.conn(), &exported.bundle_json, "wrong-passphrase");
        assert!(matches!(wrong, Err(BackupError::DecryptionFailed)));

        // Tampering with header created_at breaks AAD authentication.
        let mut envelope: EncryptedBackupEnvelope =
            serde_json::from_str(&exported.bundle_json).unwrap();
        envelope.created_at = "2099-01-01T00:00:00Z".into();
        let tampered_json = serde_json::to_string(&envelope).unwrap();
        let tampered =
            inspect_preference_backup(db.conn(), &tampered_json, "strong-passphrase-123");
        assert!(matches!(tampered, Err(BackupError::DecryptionFailed)));
    }

    #[test]
    fn category_policy_and_manual_conflict_resolution_work_end_to_end() {
        let db = test_db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();

        // Disable appearance sync -> inbound appearance update is ignored.
        let policy = SyncCategoryPolicy {
            appearance: false,
            ..SyncCategoryPolicy::default()
        };
        set_category_policy(db.conn(), &policy).unwrap();
        let (applied, conflict) = apply_inbound_setting_with_policy(
            db.conn(),
            keys::UI_THEME.key,
            "light",
            "2099-01-01T00:00:00Z",
            "peer-1",
            &get_category_policy(db.conn()).unwrap(),
            SyncConflictStrategy::Lww,
        )
        .unwrap();
        assert!(!applied);
        assert!(!conflict);
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");

        // Re-enable appearance sync with Manual conflict strategy -> records conflict.
        set_category_policy(db.conn(), &SyncCategoryPolicy::default()).unwrap();
        set_conflict_strategy(db.conn(), SyncConflictStrategy::Manual).unwrap();

        let (applied, conflict) = apply_inbound_setting_with_policy(
            db.conn(),
            keys::UI_THEME.key,
            "light",
            "2099-01-01T00:00:00Z",
            "peer-1",
            &get_category_policy(db.conn()).unwrap(),
            get_conflict_strategy(db.conn()).unwrap(),
        )
        .unwrap();
        assert!(!applied);
        assert!(conflict);
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");

        let conflicts = list_conflicts(db.conn()).unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].key, keys::UI_THEME.key);
        assert_eq!(conflicts[0].local_value, "dark");
        assert_eq!(conflicts[0].remote_value, "light");

        // Resolve by applying remote value.
        let changed = resolve_conflict(
            db.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::ApplyRemote,
            &conflicts[0].local_value,
            &conflicts[0].remote_value,
            &conflicts[0].review_revision,
        )
        .unwrap();
        assert_eq!(changed.as_deref(), Some(keys::UI_THEME.key));
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "light");
        assert!(list_conflicts(db.conn()).unwrap().is_empty());
    }

    #[test]
    fn malformed_and_unreadable_hold_state_fails_closed_everywhere() {
        let db = test_db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        let exported =
            export_preference_backup(db.conn(), "strong-passphrase-123", None).expect("export");

        // Corrupt the stored restored hold JSON.
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings (key, value, scope, updated_at)
                 VALUES (?1, '{not-valid-json', 'device', datetime('now'))",
                params![setting_keys::SYNC_RESTORED_LOCAL_HOLD.key],
            )
            .unwrap();

        assert!(list_restored_holds(db.conn())
            .unwrap_err()
            .contains("corrupt restored local hold state"));
        assert!(held_restored_keys(db.conn()).is_err());
        assert!(crate::p2p::sync::settings_outbound_snapshot(db.conn()).is_err());
        assert!(crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .is_err());
        assert!(restore_preference_backup(
            db.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[keys::UI_THEME.key.to_string()],
        )
        .is_err());
        assert!(release_restored_holds(
            db.conn(),
            &[RestoredHoldReleaseApproval {
                key: keys::UI_THEME.key.to_string(),
                expected_value: "dark".to_string(),
                expected_revision: "rev".to_string(),
            }],
        )
        .is_err());
        assert!(resolve_conflict(
            db.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::KeepLocal,
            "dark",
            "light",
            "rev",
        )
        .is_err());

        // Unreadable DB (missing app_settings table) also propagates an error.
        let bare = Connection::open_in_memory().unwrap();
        assert!(list_restored_holds(&bare).is_err());
        assert!(held_restored_keys(&bare).is_err());
        assert!(crate::p2p::sync::settings_outbound_snapshot(&bare).is_err());
    }

    #[test]
    fn held_key_stays_protected_even_when_local_row_is_absent_after_reset() {
        let source = test_db();
        SettingsStore::set(source.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        let exported =
            export_preference_backup(source.conn(), "strong-passphrase-123", None).expect("export");

        let target = test_db();
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[keys::UI_THEME.key.to_string()],
        )
        .expect("restore");

        // User resets the restored key back to default, deleting its app_settings row
        // while the key is still held locally pending review.
        SettingsStore::reset(target.conn(), keys::UI_THEME.key).unwrap();
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "system");

        // Inbound sync attempting to write "light" must STILL be blocked by the hold
        // and recorded as a conflict against the effective default ("system").
        let (applied, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
            target.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        assert!(applied.is_empty());
        assert_eq!(conflicts, 1);
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "system");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 1);

        let pending = list_conflicts(target.conn()).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].local_value, "system");
        assert_eq!(pending[0].remote_value, "light");
    }

    #[test]
    fn concurrent_review_rejects_stale_conflict_and_preserves_other_holds() {
        let source = test_db();
        SettingsStore::set(source.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        SettingsStore::set(source.conn(), keys::CHAT_AUTO_TITLES, false).unwrap();
        let exported =
            export_preference_backup(source.conn(), "strong-passphrase-123", None).expect("export");

        let target = test_db();
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[
                keys::UI_THEME.key.to_string(),
                keys::CHAT_AUTO_TITLES.key.to_string(),
            ],
        )
        .expect("restore two keys");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 2);

        // Inbound sync hits held ui.theme and records a conflict (local="dark", remote="light").
        let (_, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
            target.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        assert_eq!(conflicts, 1);

        let recorded_conflicts = list_conflicts(target.conn()).unwrap();
        assert_eq!(recorded_conflicts.len(), 1);

        // Concurrent local edit changes ui.theme to "system" before conflict review completes.
        SettingsStore::set(target.conn(), keys::UI_THEME, "system".to_string()).unwrap();

        // Stale conflict review must fail and NOT overwrite "system" or drop either hold.
        let stale_err = resolve_conflict(
            target.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::ApplyRemote,
            &recorded_conflicts[0].local_value,
            &recorded_conflicts[0].remote_value,
            &recorded_conflicts[0].review_revision,
        )
        .unwrap_err();
        assert!(stale_err.contains("stale conflict review"), "{stale_err}");
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "system");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 2);

        // Explicitly releasing ONLY ui.theme (with refreshed approval) keeps chat.auto_titles held.
        let refreshed_holds = list_restored_holds(target.conn()).unwrap();
        let theme_hold = refreshed_holds
            .iter()
            .find(|h| h.key == keys::UI_THEME.key)
            .unwrap();
        assert_eq!(theme_hold.current_value, "system");
        let theme_approval = approval_for(theme_hold);

        let (released, remaining) =
            release_restored_holds(target.conn(), std::slice::from_ref(&theme_approval)).unwrap();
        assert_eq!(released, vec![keys::UI_THEME.key.to_string()]);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].key, keys::CHAT_AUTO_TITLES.key);

        // Releasing ui.theme again (stale release) fails and does NOT drop the remaining hold.
        let stale_release = release_restored_holds(target.conn(), &[theme_approval]).unwrap_err();
        assert!(
            stale_release.contains("stale hold release"),
            "{stale_release}"
        );
        let still_held = list_restored_holds(target.conn()).unwrap();
        assert_eq!(still_held.len(), 1);
        assert_eq!(still_held[0].key, keys::CHAT_AUTO_TITLES.key);
    }

    #[test]
    fn every_registered_sync_key_has_category_and_device_keys_are_excluded() {
        let entries = registry::all_entries(&HashMap::new());
        for entry in entries {
            if entry.scope == Scope::Device {
                assert_eq!(
                    sync_category_for_key(entry.key),
                    None,
                    "device-scoped key `{}` must not map to a sync category",
                    entry.key
                );
                assert!(
                    backup_category_for_key(entry.key).is_err(),
                    "device-scoped key `{}` must be excluded from backup",
                    entry.key
                );
            } else if entry.key != setting_keys::SYNC_CATEGORIES.key
                && entry.key != registry::keys::SYNC_AUTO.key
            {
                assert!(
                    sync_category_for_key(entry.key).is_some(),
                    "sync-scoped key `{}` must not be silently skipped by sync_category_for_key",
                    entry.key
                );
            }
        }
    }

    #[test]
    fn combined_registry_backup_eligibility_preserves_safeguards_and_restrictions() {
        // Portable preferences are eligible for backup/restore.
        for (key, expected_cat) in [
            ("dashboard.widget_config", SyncCategoryId::Appearance),
            ("learning.reader_font_scale", SyncCategoryId::Learning),
            ("notifications.availability", SyncCategoryId::Notifications),
            (
                "notifications.quiet_hours_enabled",
                SyncCategoryId::Notifications,
            ),
            (
                "notifications.comm_classroom",
                SyncCategoryId::Notifications,
            ),
            ("automation.rules", SyncCategoryId::Learning),
        ] {
            assert_eq!(
                sync_category_for_key(key),
                Some(expected_cat),
                "expected `{key}` to sync in {expected_cat:?}"
            );
            assert_eq!(
                backup_category_for_key(key),
                Ok(expected_cat),
                "expected `{key}` to be backup-eligible in {expected_cat:?}"
            );
        }

        // Safeguards, consent, stop lists, disclosure history, internal sync state,
        // instructor graph layout prefs, and plugin grant policies must NEVER be
        // overwritten by backup restore.
        for excluded_key in [
            "instructor.graph_prefs",
            "ai.local_only",
            "ai.memory_enabled",
            "ai.memory_proposals_enabled",
            "privacy.profile_discoverable",
            "privacy.profile_show_bio",
            "privacy.profile_show_avatar",
            "privacy.credential_sharing_enabled",
            "privacy.credential_share_links_enabled",
            "privacy.credential_selective_only",
            "privacy.credential_stopped_ids",
            "privacy.credential_disclosure_history",
            "sync.restored_local_hold",
            "sync.pending_conflicts",
            "sync.conflict_strategy",
            "sync.categories",
            "plugins.safe_mode",
            "plugins.allow_persistent_grants",
            "automation.reminders",
            "automation.review_queue",
            "automation.consumed_keys",
        ] {
            assert!(
                backup_category_for_key(excluded_key).is_err(),
                "expected `{excluded_key}` to be excluded from preference backups"
            );
        }
    }

    #[test]
    fn unreadable_or_malformed_policy_and_strategy_suspend_replication_without_silent_fallback() {
        // Absent rows cleanly return defaults.
        let fresh = test_db();
        assert_eq!(
            get_category_policy(fresh.conn()).unwrap(),
            SyncCategoryPolicy::default()
        );
        assert_eq!(
            get_conflict_strategy(fresh.conn()).unwrap(),
            SyncConflictStrategy::Lww
        );

        // Corrupt category policy (invalid JSON, partial object, unknown key, wrong type)
        // must fail closed on both outbound and inbound replication.
        for bad_policy in [
            "{not-json",
            "{}",
            r#"{"appearance":true}"#,
            r#"{"appearance":"yes","input":true,"learning":true,"notifications":true,"chat":true,"guardian":true,"integrity":true,"privacy":true}"#,
            r#"{"appearance":true,"input":true,"learning":true,"notifications":true,"chat":true,"guardian":true,"integrity":true,"privacy":true,"extra":true}"#,
        ] {
            let db = test_db();
            SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
            db.conn()
                .execute(
                    "INSERT OR REPLACE INTO app_settings (key, value, scope, updated_at)
                     VALUES (?1, ?2, 'sync', datetime('now'))",
                    params![setting_keys::SYNC_CATEGORIES.key, bad_policy],
                )
                .unwrap();

            assert!(
                get_category_policy(db.conn()).is_err(),
                "bad policy: {bad_policy}"
            );
            assert!(crate::p2p::sync::settings_outbound_snapshot(db.conn()).is_err());
            assert!(crate::p2p::sync::build_sync_payload(db.conn()).is_err());
            assert!(crate::p2p::sync::settings_apply_inbound_with_peer(
                db.conn(),
                &[crate::p2p::sync::SettingsSyncRow {
                    key: keys::UI_THEME.key.to_string(),
                    value: "light".to_string(),
                    updated_at: "2099-01-01T00:00:00Z".to_string(),
                }],
                "peer-1",
            )
            .is_err());
            assert!(crate::p2p::sync::apply_sync_payload_with_peer(
                db.conn(),
                &crate::p2p::sync::SyncPayload::default(),
                "peer-1",
            )
            .is_err());
            // Existing local value untouched (no silent LWW overwrite).
            assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");
        }

        // Corrupt conflict strategy must suspend BOTH inbound and outbound replication
        // rather than silently falling back to LWW.
        let db = test_db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings (key, value, scope, updated_at)
                 VALUES (?1, 'unknown_strategy', 'device', datetime('now'))",
                params![setting_keys::SYNC_CONFLICT_STRATEGY.key],
            )
            .unwrap();

        assert!(get_conflict_strategy(db.conn()).is_err());
        assert!(crate::p2p::sync::settings_outbound_snapshot(db.conn()).is_err());
        assert!(crate::p2p::sync::build_sync_payload(db.conn()).is_err());
        assert!(crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .is_err());
        assert!(crate::p2p::sync::apply_sync_payload_with_peer(
            db.conn(),
            &crate::p2p::sync::SyncPayload::default(),
            "peer-1",
        )
        .is_err());
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");

        // Unreadable DB (missing app_settings table) fails closed.
        let bare = Connection::open_in_memory().unwrap();
        assert!(get_category_policy(&bare).is_err());
        assert!(get_conflict_strategy(&bare).is_err());
    }

    #[test]
    fn inbound_sync_policy_exemption_validates_malformed_policy_before_persist() {
        let db = test_db();
        // Start with only learning enabled; turning it OFF must still replicate
        // under the sync-policy exemption, while malformed policy payloads are
        // rejected before persistence, and re-enabling a disabled category
        // requires explicit conflict review.
        let learning_only = SyncCategoryPolicy {
            appearance: false,
            input: false,
            learning: true,
            notifications: false,
            chat: false,
            guardian: false,
            integrity: false,
            privacy: false,
        };
        set_category_policy(db.conn(), &learning_only).unwrap();
        assert!(is_key_allowed_by_policy(
            setting_keys::SYNC_CATEGORIES.key,
            &learning_only
        ));

        // Malformed incoming sync.categories must be rejected and never persisted.
        let (applied, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: setting_keys::SYNC_CATEGORIES.key.to_string(),
                value: r#"{"appearance":"invalid"}"#.to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        assert!(applied.is_empty());
        assert_eq!(conflicts, 0);
        assert_eq!(get_category_policy(db.conn()).unwrap(), learning_only);

        // Tightening (disabling learning) auto-applies under the sync-policy exemption.
        let all_off = SyncCategoryPolicy {
            learning: false,
            ..learning_only.clone()
        };
        let encoded_off = serde_json::to_string(&all_off).unwrap();
        let (applied, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: setting_keys::SYNC_CATEGORIES.key.to_string(),
                value: encoded_off,
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        assert_eq!(applied, vec![setting_keys::SYNC_CATEGORIES.key.to_string()]);
        assert_eq!(conflicts, 0);
        assert_eq!(get_category_policy(db.conn()).unwrap(), all_off);

        // Re-enabling a disabled category relaxes sync privacy and MUST require
        // explicit conflict review rather than silently auto-applying.
        let re_enabled = SyncCategoryPolicy {
            learning: true,
            ..all_off.clone()
        };
        let encoded_re = serde_json::to_string(&re_enabled).unwrap();
        let (applied, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: setting_keys::SYNC_CATEGORIES.key.to_string(),
                value: encoded_re,
                updated_at: "2099-01-02T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        assert!(applied.is_empty());
        assert_eq!(conflicts, 1);
        assert_eq!(get_category_policy(db.conn()).unwrap(), all_off);

        let pending = list_conflicts(db.conn()).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].key, setting_keys::SYNC_CATEGORIES.key);
        assert!(pending[0].relaxes_restriction);

        // Explicit user approval applies the reviewed policy change.
        resolve_conflict(
            db.conn(),
            setting_keys::SYNC_CATEGORIES.key,
            SyncConflictChoice::ApplyRemote,
            &pending[0].local_value,
            &pending[0].remote_value,
            &pending[0].review_revision,
        )
        .unwrap();
        assert_eq!(get_category_policy(db.conn()).unwrap(), re_enabled);
    }

    #[test]
    fn inbound_sync_blocks_silent_relaxation_across_lww_keep_remote_and_absent_local_row() {
        for strategy in [SyncConflictStrategy::Lww, SyncConflictStrategy::KeepRemote] {
            let db = test_db();
            set_conflict_strategy(db.conn(), strategy).unwrap();

            // 1. Absent local rows (restrictive defaults): privacy.profile_discoverable
            //    defaults to false, privacy.credential_share_links_enabled defaults to false,
            //    and instructor.graph_prefs defaults to "{}". None may relax silently.
            let (applied, conflicts) = crate::p2p::sync::settings_apply_inbound_with_peer(
                db.conn(),
                &[
                    crate::p2p::sync::SettingsSyncRow {
                        key: "privacy.profile_discoverable".to_string(),
                        value: "true".to_string(),
                        updated_at: "2099-01-01T00:00:00Z".to_string(),
                    },
                    crate::p2p::sync::SettingsSyncRow {
                        key: "privacy.credential_share_links_enabled".to_string(),
                        value: "true".to_string(),
                        updated_at: "2099-01-01T00:00:00Z".to_string(),
                    },
                    crate::p2p::sync::SettingsSyncRow {
                        key: "instructor.graph_prefs".to_string(),
                        value: r#"{"skill-1":{"public":true}}"#.to_string(),
                        updated_at: "2099-01-01T00:00:00Z".to_string(),
                    },
                ],
                "peer-1",
            )
            .unwrap();
            assert!(
                applied.is_empty(),
                "strategy {strategy:?} must not auto-relax absent rows"
            );
            assert_eq!(
                conflicts, 3,
                "strategy {strategy:?} must record 3 conflicts for absent restrictive defaults"
            );

            let pending = list_conflicts(db.conn()).unwrap();
            assert_eq!(pending.len(), 3);
            assert!(pending.iter().all(|c| c.relaxes_restriction));

            // 2. Explicit protective local overrides: turning off ai.local_only, removing a
            //    stopped credential ID, re-enabling persistent plugin grants, or re-enabling
            //    sync.auto must all require explicit conflict review.
            SettingsStore::set_raw(db.conn(), "ai.local_only", "true").unwrap();
            SettingsStore::set_raw(db.conn(), "privacy.credential_stopped_ids", r#"["cred-1"]"#)
                .unwrap();
            SettingsStore::set_raw(db.conn(), "plugins.allow_persistent_grants", "false").unwrap();
            SettingsStore::set_raw(db.conn(), "sync.auto", "false").unwrap();
            let (applied2, conflicts2) = crate::p2p::sync::settings_apply_inbound_with_peer(
                db.conn(),
                &[
                    crate::p2p::sync::SettingsSyncRow {
                        key: "ai.local_only".to_string(),
                        value: "false".to_string(),
                        updated_at: "2099-01-02T00:00:00Z".to_string(),
                    },
                    crate::p2p::sync::SettingsSyncRow {
                        key: "privacy.credential_stopped_ids".to_string(),
                        value: "[]".to_string(),
                        updated_at: "2099-01-02T00:00:00Z".to_string(),
                    },
                    crate::p2p::sync::SettingsSyncRow {
                        key: "plugins.allow_persistent_grants".to_string(),
                        value: "true".to_string(),
                        updated_at: "2099-01-02T00:00:00Z".to_string(),
                    },
                    crate::p2p::sync::SettingsSyncRow {
                        key: "sync.auto".to_string(),
                        value: "true".to_string(),
                        updated_at: "2099-01-02T00:00:00Z".to_string(),
                    },
                ],
                "peer-1",
            )
            .unwrap();
            assert!(
                applied2.is_empty(),
                "strategy {strategy:?} must not relax explicit protective overrides"
            );
            assert_eq!(conflicts2, 4);
            assert_eq!(list_conflicts(db.conn()).unwrap().len(), 7);
            assert!(list_conflicts(db.conn())
                .unwrap()
                .iter()
                .all(|c| c.relaxes_restriction));

            // 3. Explicit conflict review applies instructor.graph_prefs once approved.
            let graph_conflict = list_conflicts(db.conn())
                .unwrap()
                .into_iter()
                .find(|c| c.key == "instructor.graph_prefs")
                .expect("instructor.graph_prefs conflict");
            resolve_conflict(
                db.conn(),
                "instructor.graph_prefs",
                SyncConflictChoice::ApplyRemote,
                &graph_conflict.local_value,
                &graph_conflict.remote_value,
                &graph_conflict.review_revision,
            )
            .unwrap();
            let stored_graph: String = db
                .conn()
                .query_row(
                    "SELECT value FROM app_settings WHERE key = 'instructor.graph_prefs'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(stored_graph, r#"{"skill-1":{"public":true}}"#);
        }
    }

    #[test]
    fn hold_release_binding_atomically_refuses_edits_resets_rerestores_and_conflict_changes() {
        let source = test_db();
        SettingsStore::set(source.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        SettingsStore::set(source.conn(), keys::CHAT_AUTO_TITLES, false).unwrap();
        let exported =
            export_preference_backup(source.conn(), "strong-passphrase-123", None).expect("export");

        let target = test_db();
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[
                keys::UI_THEME.key.to_string(),
                keys::CHAT_AUTO_TITLES.key.to_string(),
            ],
        )
        .expect("restore");

        // 1. Changed after preview -> atomic refusal of entire batch (neither key released).
        let preview1 = list_restored_holds(target.conn()).unwrap();
        let approvals1: Vec<_> = preview1.iter().map(approval_for).collect();
        SettingsStore::set(target.conn(), keys::UI_THEME, "light".to_string()).unwrap();
        let err = release_restored_holds(target.conn(), &approvals1).unwrap_err();
        assert!(err.contains("stale hold release"), "{err}");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 2);

        // 2. Reset after preview -> atomic refusal.
        let preview2 = list_restored_holds(target.conn()).unwrap();
        let theme2 = preview2
            .iter()
            .find(|h| h.key == keys::UI_THEME.key)
            .unwrap();
        assert_eq!(theme2.current_value, "light");
        assert!(!theme2.is_default);
        SettingsStore::reset(target.conn(), keys::UI_THEME.key).unwrap();
        let err = release_restored_holds(target.conn(), &[approval_for(theme2)]).unwrap_err();
        assert!(err.contains("stale hold release"), "{err}");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 2);

        // 3. Re-restore (even restoring the exact same value) -> new hold_revision -> atomic refusal.
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[keys::UI_THEME.key.to_string()],
        )
        .expect("re-restore 1");
        let preview3 = list_restored_holds(target.conn()).unwrap();
        let theme3 = preview3
            .iter()
            .find(|h| h.key == keys::UI_THEME.key)
            .unwrap();
        assert_eq!(theme3.current_value, "dark");
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[keys::UI_THEME.key.to_string()],
        )
        .expect("re-restore 2 same value");
        let err = release_restored_holds(target.conn(), &[approval_for(theme3)]).unwrap_err();
        assert!(err.contains("stale hold release"), "{err}");

        // 4. Conflict change after preview -> atomic refusal.
        let preview4 = list_restored_holds(target.conn()).unwrap();
        let theme4 = preview4
            .iter()
            .find(|h| h.key == keys::UI_THEME.key)
            .unwrap();
        crate::p2p::sync::settings_apply_inbound_with_peer(
            target.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        let err = release_restored_holds(target.conn(), &[approval_for(theme4)]).unwrap_err();
        assert!(err.contains("stale hold release"), "{err}");

        // 5. Refresh & re-review succeeds cleanly.
        let refreshed = list_restored_holds(target.conn()).unwrap();
        let theme5 = refreshed
            .iter()
            .find(|h| h.key == keys::UI_THEME.key)
            .unwrap();
        let (released, remaining) =
            release_restored_holds(target.conn(), &[approval_for(theme5)]).unwrap();
        assert_eq!(released, vec![keys::UI_THEME.key.to_string()]);
        assert_eq!(remaining.len(), 1);
    }

    #[test]
    fn resolve_conflict_refuses_stale_remote_replacement() {
        let db = test_db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        set_conflict_strategy(db.conn(), SyncConflictStrategy::Manual).unwrap();

        // Peer 1 sends "light" -> conflict recorded.
        crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "light".to_string(),
                updated_at: "2099-01-01T00:00:00Z".to_string(),
            }],
            "peer-1",
        )
        .unwrap();
        let reviewed = list_conflicts(db.conn()).unwrap();
        assert_eq!(reviewed.len(), 1);
        assert_eq!(reviewed[0].remote_value, "light");

        // Before user confirms, peer 2 replaces the pending conflict with "system".
        crate::p2p::sync::settings_apply_inbound_with_peer(
            db.conn(),
            &[crate::p2p::sync::SettingsSyncRow {
                key: keys::UI_THEME.key.to_string(),
                value: "system".to_string(),
                updated_at: "2099-01-02T00:00:00Z".to_string(),
            }],
            "peer-2",
        )
        .unwrap();

        // Stale resolution for "light" must be refused and NOT apply "system".
        let err = resolve_conflict(
            db.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::ApplyRemote,
            &reviewed[0].local_value,
            &reviewed[0].remote_value,
            &reviewed[0].review_revision,
        )
        .unwrap_err();
        assert!(err.contains("stale conflict review"), "{err}");
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");
        assert_eq!(list_conflicts(db.conn()).unwrap().len(), 1);

        // After refreshing and re-reviewing, resolution succeeds.
        let latest = list_conflicts(db.conn()).unwrap();
        assert_eq!(latest[0].remote_value, "system");
        resolve_conflict(
            db.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::ApplyRemote,
            &latest[0].local_value,
            &latest[0].remote_value,
            &latest[0].review_revision,
        )
        .unwrap();
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "system");
        assert!(list_conflicts(db.conn()).unwrap().is_empty());
    }
}
