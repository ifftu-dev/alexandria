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
    RestoredLocalHoldEntry, SyncCategoryId, SyncCategoryPolicy, SyncConflict, SyncConflictChoice,
    SyncConflictStrategy,
};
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

/// Consent, external sharing, and sync-policy keys that must never be
/// automatically re-enabled or altered by restoring a backup.
const CONSENT_SHARING_AND_SYNC_POLICY_KEYS: &[&str] = &[
    "talent_index.consent",
    "talent_index.sync",
    "organisations.enabled",
    "credentials.status_host",
    "sync.categories",
    "sync.auto",
    "sync.auto_enabled",
    "sync.conflict_strategy",
    "sync.pending_conflicts",
    "sync.restored_local_hold",
    // AI safeguards & memory consent must never be weakened or granted via backup restore.
    "ai.local_only",
    "ai.memory_enabled",
    "ai.memory_proposals_enabled",
    // Privacy, public profile publishing, credential sharing, and stop lists must
    // never be re-enabled or cleared by restoring an older backup.
    "privacy.profile_discoverable",
    "privacy.profile_show_bio",
    "privacy.profile_show_avatar",
    "privacy.credential_sharing_enabled",
    "privacy.credential_share_links_enabled",
    "privacy.credential_selective_only",
    "privacy.credential_stopped_ids",
];

/// Keys that represent per-device layout/chrome state and must never be
/// carried into portable preference backups.
const DEVICE_LAYOUT_KEYS: &[&str] = &[
    "ui.window_geometry",
    "ui.sidebar_collapsed",
    "ui.sidebar_sections",
    "ui.active_mode",
    "nav.mobile_tabs",
    "nav.desktop_layout",
    "nav.topbar_pinned",
    "nav.landing_page",
    "workspaces.active_id",
    "classrooms.member_panel_default",
    "settings.view_tier",
    "learning.focus_mode",
    "learning.focus_auto_hide_chrome",
];

/// Substrings that indicate secrets or credential/access material.
const SECRET_KEY_FRAGMENTS: &[&str] = &[
    "api_key",
    "secret",
    "password",
    "mnemonic",
    "token",
    "private_key",
    "shared_key",
    "passphrase",
    "vault",
];

/// Substrings that indicate access grants, permissions, or link authority.
const GRANT_OR_PERMISSION_FRAGMENTS: &[&str] = &[
    "grant",
    "permission",
    "capability",
    "approval",
    "guardian_link",
    "mcp",
];

/// Substrings that indicate sensitive local history or evidence logs.
const SENSITIVE_HISTORY_FRAGMENTS: &[&str] = &[
    "search_history",
    "search.remember_recent",
    "recent_search",
    "chat_history",
    "session_history",
    "integrity_evidence",
    "audit_log",
    "disclosure_history",
];

/// Explicit UI display toggles whose names contain a blocked fragment
/// (e.g. `grant`) but hold only a benign view filter, not actual grant state.
const BENIGN_DISPLAY_TOGGLE_KEYS: &[&str] = &["organisations.show_revoked_grants"];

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

/// Map a registered setting key to its [`SyncCategoryId`], if it is eligible
/// for cross-device sync. Returns `None` for device-scoped, unknown, or
/// meta/internal keys.
pub fn sync_category_for_key(key: &str) -> Option<SyncCategoryId> {
    // Sync policy itself always replicates as part of sync config (or stays
    // independent of category toggles so turning off a category still syncs).
    if key == setting_keys::SYNC_CATEGORIES.key || key == registry::keys::SYNC_AUTO.key {
        return None;
    }

    let meta = registry::lookup(key)?;
    if meta.scope != Scope::Sync {
        return None;
    }

    match key {
        "ui.theme"
        | "ui.sidebar_collapsed"
        | "ui.sidebar_sections"
        | "ui.skill_graph_view"
        | "ui.skill_graph_expanded_view"
        | "user.language"
        | "video.default_volume"
        | "video.default_muted" => Some(SyncCategoryId::Appearance),
        "input.keyboard_shortcuts" => Some(SyncCategoryId::Input),
        "learner.targets" | "instructor.graph_prefs" => Some(SyncCategoryId::Learning),
        "notifications.enabled" => Some(SyncCategoryId::Notifications),
        "chat.review_before_send" | "chat.auto_titles" => Some(SyncCategoryId::Chat),
        "guardian.start_screen" => Some(SyncCategoryId::Guardian),
        "sentinel.ai_scoring_enabled"
        | "sentinel.paste_classifier_enabled"
        | "sentinel.camera_enabled"
        | "sentinel.keyboard_enabled" => Some(SyncCategoryId::Integrity),
        "talent_index.consent"
        | "talent_index.sync"
        | "credentials.status_host"
        | "organisations.enabled" => Some(SyncCategoryId::Privacy),
        _ => {
            // Fallback by key prefix for forward-compatible sync-scoped keys
            // (including the personalization, learning, classroom, workspace,
            // and dashboard keys introduced in 1b543b64).
            if key.starts_with("ui.")
                || key.starts_with("user.")
                || key.starts_with("video.")
                || key.starts_with("settings.")
                || key.starts_with("home.")
                || key.starts_with("dashboard.")
                || key.starts_with("workspaces.")
            {
                Some(SyncCategoryId::Appearance)
            } else if key.starts_with("input.") {
                Some(SyncCategoryId::Input)
            } else if key.starts_with("learner.")
                || key.starts_with("learning.")
                || key.starts_with("instructor.")
                || key.starts_with("classrooms.")
                || key.starts_with("automation.")
            {
                Some(SyncCategoryId::Learning)
            } else if key.starts_with("notifications.") {
                Some(SyncCategoryId::Notifications)
            } else if key.starts_with("chat.") || key.starts_with("ai.") {
                Some(SyncCategoryId::Chat)
            } else if key.starts_with("guardian.") {
                Some(SyncCategoryId::Guardian)
            } else if key.starts_with("sentinel.") {
                Some(SyncCategoryId::Integrity)
            } else if key.starts_with("talent_index.")
                || key.starts_with("credentials.")
                || key.starts_with("organisations.")
                || key.starts_with("privacy.")
                || key.starts_with("plugins.")
            {
                Some(SyncCategoryId::Privacy)
            } else {
                None
            }
        }
    }
}

/// Check whether a key is eligible for encrypted preference backup & restore.
///
/// Explicitly rejects secrets, grants, permissions, device layouts, sensitive
/// history, device-scoped keys, internal keys, and unknown keys.
pub fn backup_category_for_key(key: &str) -> Result<SyncCategoryId, &'static str> {
    let lower = key.to_ascii_lowercase();
    if SECRET_KEY_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return Err("secrets are excluded from preference backups");
    }
    if !BENIGN_DISPLAY_TOGGLE_KEYS.contains(&key)
        && GRANT_OR_PERMISSION_FRAGMENTS
            .iter()
            .any(|f| lower.contains(f))
    {
        return Err("grants and permissions are excluded from preference backups");
    }
    if SENSITIVE_HISTORY_FRAGMENTS
        .iter()
        .any(|f| lower.contains(f))
    {
        return Err("sensitive history is excluded from preference backups");
    }
    if DEVICE_LAYOUT_KEYS.contains(&key) {
        return Err("device layout settings are excluded from preference backups");
    }
    if CONSENT_SHARING_AND_SYNC_POLICY_KEYS.contains(&key) {
        return Err("consent, sharing, and sync policy settings cannot be restored from backups");
    }
    if key == registry::keys::IDENTITY_LOCAL_DID.key
        || key == setting_keys::SYNC_PENDING_CONFLICTS.key
        || key == setting_keys::SYNC_CONFLICT_STRATEGY.key
        || key == setting_keys::SYNC_RESTORED_LOCAL_HOLD.key
    {
        return Err("device-internal setting is excluded from preference backups");
    }

    let Some(meta) = registry::lookup(key) else {
        return Err("unknown setting key");
    };
    if meta.scope != Scope::Sync {
        return Err("device-scoped settings are excluded from preference backups");
    }

    sync_category_for_key(key).ok_or("setting is not eligible for preference backup")
}

/// Check whether a key should be replicated given the active profile's policy.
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

/// Read the active profile's category sync policy (defaults to all enabled).
pub fn get_category_policy(conn: &Connection) -> SyncCategoryPolicy {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = ?1",
        params![setting_keys::SYNC_CATEGORIES.key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|raw| serde_json::from_str::<SyncCategoryPolicy>(&raw).ok())
    .unwrap_or_default()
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

/// Read the device's conflict handling strategy (defaults to LWW).
pub fn get_conflict_strategy(conn: &Connection) -> SyncConflictStrategy {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = ?1",
        params![setting_keys::SYNC_CONFLICT_STRATEGY.key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|raw| SyncConflictStrategy::parse(&raw))
    .unwrap_or_default()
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
        Some(s) => serde_json::from_str::<Vec<SyncConflict>>(&s)
            .map_err(|e| format!("corrupt sync conflict state: {e}")),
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
pub fn record_conflict(conn: &Connection, conflict: SyncConflict) -> Result<(), String> {
    let mut conflicts = list_conflicts(conn)?;
    conflicts.retain(|c| c.key != conflict.key);
    conflicts.push(conflict);
    save_conflicts(conn, &conflicts)
}

/// Resolve a pending conflict by keeping the local value or applying the
/// remote value. Returns `Ok(Some(key))` when the local setting value changed.
///
/// Runs atomically, refuses stale review data if the local setting changed
/// after the conflict was recorded, and never implicitly drops any restored
/// local hold.
pub fn resolve_conflict(
    conn: &Connection,
    key: &str,
    choice: SyncConflictChoice,
) -> Result<Option<String>, String> {
    crate::db::with_transaction(conn, || {
        // Fail closed if restored hold state is corrupt or unreadable; resolving
        // a conflict must never proceed over broken hold state or drop holds.
        let _ = list_restored_holds(conn)?;

        let mut conflicts = list_conflicts(conn)?;
        let Some(pos) = conflicts.iter().position(|c| c.key == key) else {
            return Err(format!("no pending conflict for setting '{key}'"));
        };
        let conflict = conflicts.remove(pos);

        // Guard against stale review data: verify the current local value still
        // matches what the user reviewed when the conflict was recorded.
        let current_local = current_effective_setting_value(conn, &conflict.key)?;
        if current_local != conflict.local_value {
            return Err(format!(
                "stale conflict review for '{}': local value changed since conflict was recorded",
                conflict.key
            ));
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
                SettingsStore::set_raw(conn, &conflict.key, &conflict.remote_value)
                    .map_err(|e| e.to_string())?;
                Some(conflict.key)
            }
        };

        save_conflicts(conn, &conflicts)?;
        Ok(changed)
    })
}

/// List restored preferences currently held locally pending explicit sync review.
///
/// Distinguishes a genuinely absent row (`Ok(vec![])`) from unreadable DB state
/// or malformed JSON (`Err`), so callers fail closed rather than silently
/// treating corrupt hold state as empty.
pub fn list_restored_holds(conn: &Connection) -> Result<Vec<RestoredLocalHoldEntry>, String> {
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
        Some(s) => serde_json::from_str::<Vec<RestoredLocalHoldEntry>>(&s)
            .map_err(|e| format!("corrupt restored local hold state: {e}")),
    }
}

/// Set of setting keys currently held locally after a backup restore.
///
/// Propagates DB and JSON parse errors so sync/restore/release fail closed.
pub fn held_restored_keys(conn: &Connection) -> Result<HashSet<String>, String> {
    Ok(list_restored_holds(conn)?
        .into_iter()
        .map(|entry| entry.key)
        .collect())
}

fn save_restored_holds(conn: &Connection, holds: &[RestoredLocalHoldEntry]) -> Result<(), String> {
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
    additions: &[RestoredLocalHoldEntry],
) -> Result<(), String> {
    if additions.is_empty() {
        return Ok(());
    }
    let mut holds = list_restored_holds(conn)?;
    for entry in additions {
        holds.retain(|existing| existing.key != entry.key);
        holds.push(entry.clone());
    }
    holds.sort_by(|a, b| a.key.cmp(&b.key));
    save_restored_holds(conn, &holds)
}

/// Explicitly release the specified held keys so they participate in
/// cross-device sync again. Never releases keys not listed in `keys`, refuses
/// stale release requests naming keys that are no longer held, and fails closed
/// on corrupt/unreadable hold state.
/// Returns `(released_keys, remaining_holds)`.
pub fn release_restored_holds(
    conn: &Connection,
    keys: &[String],
) -> Result<(Vec<String>, Vec<RestoredLocalHoldEntry>), String> {
    let to_release: HashSet<&str> = keys.iter().map(String::as_str).collect();
    if to_release.is_empty() {
        return Ok((Vec::new(), list_restored_holds(conn)?));
    }

    crate::db::with_transaction(conn, || {
        let current = list_restored_holds(conn)?;
        let current_keys: HashSet<&str> = current.iter().map(|e| e.key.as_str()).collect();
        for requested in keys {
            if !current_keys.contains(requested.as_str()) {
                return Err(format!(
                    "stale hold release: '{requested}' is no longer held locally"
                ));
            }
        }

        let mut released = Vec::new();
        let mut remaining = Vec::new();

        for entry in current {
            if to_release.contains(entry.key.as_str()) {
                // Refresh updated_at so the explicitly approved local value
                // can propagate cleanly on the next sync.
                conn.execute(
                    "UPDATE app_settings SET updated_at = datetime('now') WHERE key = ?1",
                    params![entry.key],
                )
                .map_err(|e| e.to_string())?;
                released.push(entry.key);
            } else {
                remaining.push(entry);
            }
        }

        save_restored_holds(conn, &remaining)?;
        Ok((released, remaining))
    })
}

/// Apply one inbound synced setting row respecting the profile's category
/// policy, restored local holds, and conflict handling strategy.
///
/// Propagates DB/parse errors from hold or conflict state so inbound sync fails
/// closed rather than applying changes without review. Protects held keys even
/// when their `app_settings` override row was deleted by a local reset.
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

    // Restored preferences on local hold must NOT be overwritten or silently
    // released by inbound sync until the user explicitly reviews them — even
    // if the local `app_settings` row was deleted by a reset to default.
    let holds = list_restored_holds(conn)?;
    let held_entry = holds.iter().find(|entry| entry.key == key);

    let local_row: Option<(String, String)> = conn
        .query_row(
            "SELECT value, updated_at FROM app_settings WHERE key = ?1",
            params![key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some(hold_entry) = held_entry {
        let (effective_local_val, effective_local_ts) = match local_row {
            Some((v, ts)) => (v, ts),
            None => (
                setting_default_value(conn, key)?,
                hold_entry.held_at.clone(),
            ),
        };
        if effective_local_val == value {
            return Ok((false, false));
        }
        if !is_valid_setting_value(key, value) {
            return Ok((false, false));
        }
        let category = sync_category_for_key(key).unwrap_or(SyncCategoryId::Appearance);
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
                detected_at: chrono::Utc::now().to_rfc3339(),
            },
        )?;
        return Ok((false, true));
    }

    if let Some((local_val, local_ts)) = local_row {
        if local_val == value {
            return Ok((false, false));
        }

        match strategy {
            SyncConflictStrategy::Lww => {
                let applied = SettingsStore::apply_sync_row(conn, key, value, remote_updated_at)
                    .map_err(|e| e.to_string())?;
                return Ok((applied, false));
            }
            SyncConflictStrategy::KeepRemote => {
                // Force apply if valid.
                SettingsStore::set_raw(conn, key, value).map_err(|e| e.to_string())?;
                return Ok((true, false));
            }
            SyncConflictStrategy::KeepLocal | SyncConflictStrategy::Manual => {
                // Verify the remote value is actually valid before recording a conflict.
                if !is_valid_setting_value(key, value) {
                    return Ok((false, false));
                }
                let category = sync_category_for_key(key).unwrap_or(SyncCategoryId::Appearance);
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
                        detected_at: chrono::Utc::now().to_rfc3339(),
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
    let Some(meta) = registry::lookup(key) else {
        return false;
    };
    match meta.kind {
        "bool" => matches!(value, "true" | "false" | "1" | "0"),
        "int" => value.parse::<i64>().is_ok(),
        "float" => value.parse::<f64>().is_ok(),
        "string" => meta
            .allowed_values
            .is_none_or(|allowed| allowed.contains(&value)),
        "json" => serde_json::from_str::<serde_json::Value>(value).is_ok(),
        _ => true,
    }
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

fn current_effective_setting_value(conn: &Connection, key: &str) -> Result<String, String> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match stored {
        Some(v) => Ok(v),
        None => setting_default_value(conn, key),
    }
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

    let included_categories: Vec<SyncCategoryId> = SyncCategoryId::ALL
        .iter()
        .copied()
        .filter(|c| included_set.contains(c))
        .collect();

    Ok(BackupExportResult {
        bundle_json,
        created_at,
        included_categories,
        setting_count: payload.entries.len(),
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
        let mut new_holds = Vec::new();
        let held_at = chrono::Utc::now().to_rfc3339();
        for entry in &payload.entries {
            if !selected.contains(entry.key.as_str()) {
                skipped_keys.push(entry.key.clone());
                continue;
            }
            let Ok(category) = backup_category_for_key(&entry.key) else {
                rejected_keys.push(entry.key.clone());
                continue;
            };
            match SettingsStore::set_raw(conn, &entry.key, &entry.value) {
                Ok(()) => {
                    applied_keys.push(entry.key.clone());
                    held_keys.push(entry.key.clone());
                    new_holds.push(RestoredLocalHoldEntry {
                        key: entry.key.clone(),
                        category,
                        label: setting_label(conn, &entry.key),
                        restored_value: entry.value.clone(),
                        held_at: held_at.clone(),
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
        assert!(backup_category_for_key("workspaces.active_id").is_err());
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
            backup_category_for_key(keys::CHAT_REVIEW_BEFORE_SEND.key),
            Ok(SyncCategoryId::Chat)
        );
    }

    #[test]
    fn export_inspect_and_selective_restore_roundtrip() {
        let source = test_db();
        SettingsStore::set(source.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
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
        // Secret and layout keys must never appear in exported diffs.
        assert!(!inspected
            .diffs
            .iter()
            .any(|d| d.key == keys::CARDANO_CHAIN_API_KEY.key));
        assert!(!inspected
            .diffs
            .iter()
            .any(|d| d.key == keys::UI_SIDEBAR_COLLAPSED.key));

        // Selectively restore ONLY `ui.theme`, leaving `chat.review_before_send` untouched.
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
            .contains(&keys::CHAT_REVIEW_BEFORE_SEND.key.to_string()));
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "dark");
        assert!(!SettingsStore::get(
            target.conn(),
            keys::CHAT_REVIEW_BEFORE_SEND
        ));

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

        // Explicit release allows outbound sync again.
        let (released, remaining) =
            release_restored_holds(target.conn(), &[keys::UI_THEME.key.to_string()]).unwrap();
        assert_eq!(released, vec![keys::UI_THEME.key.to_string()]);
        assert!(remaining.is_empty());
        let outbound_after = crate::p2p::sync::settings_outbound_snapshot(target.conn()).unwrap();
        assert!(outbound_after.iter().any(|r| r.key == keys::UI_THEME.key));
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
            &get_category_policy(db.conn()),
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
            &get_category_policy(db.conn()),
            get_conflict_strategy(db.conn()),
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
        assert!(release_restored_holds(db.conn(), &[keys::UI_THEME.key.to_string()]).is_err());
        assert!(
            resolve_conflict(db.conn(), keys::UI_THEME.key, SyncConflictChoice::KeepLocal,)
                .is_err()
        );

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
        SettingsStore::set(source.conn(), keys::CHAT_REVIEW_BEFORE_SEND, true).unwrap();
        let exported =
            export_preference_backup(source.conn(), "strong-passphrase-123", None).expect("export");

        let target = test_db();
        restore_preference_backup(
            target.conn(),
            &exported.bundle_json,
            "strong-passphrase-123",
            &[
                keys::UI_THEME.key.to_string(),
                keys::CHAT_REVIEW_BEFORE_SEND.key.to_string(),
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

        // Concurrent local edit changes ui.theme to "system" before conflict review completes.
        SettingsStore::set(target.conn(), keys::UI_THEME, "system".to_string()).unwrap();

        // Stale conflict review must fail and NOT overwrite "system" or drop either hold.
        let stale_err = resolve_conflict(
            target.conn(),
            keys::UI_THEME.key,
            SyncConflictChoice::ApplyRemote,
        )
        .unwrap_err();
        assert!(stale_err.contains("stale conflict review"), "{stale_err}");
        assert_eq!(SettingsStore::get(target.conn(), keys::UI_THEME), "system");
        assert_eq!(list_restored_holds(target.conn()).unwrap().len(), 2);

        // Explicitly releasing ONLY ui.theme keeps chat.review_before_send held.
        let (released, remaining) =
            release_restored_holds(target.conn(), &[keys::UI_THEME.key.to_string()]).unwrap();
        assert_eq!(released, vec![keys::UI_THEME.key.to_string()]);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].key, keys::CHAT_REVIEW_BEFORE_SEND.key);

        // Releasing ui.theme again (stale release) fails and does NOT drop the remaining hold.
        let stale_release =
            release_restored_holds(target.conn(), &[keys::UI_THEME.key.to_string()]).unwrap_err();
        assert!(
            stale_release.contains("stale hold release"),
            "{stale_release}"
        );
        let still_held = list_restored_holds(target.conn()).unwrap();
        assert_eq!(still_held.len(), 1);
        assert_eq!(still_held[0].key, keys::CHAT_REVIEW_BEFORE_SEND.key);
    }

    #[test]
    fn every_registered_sync_key_has_category_and_device_keys_are_excluded() {
        let entries = registry::all_entries(&HashMap::new());
        for entry in entries {
            if entry.scope == Scope::Device {
                assert_eq!(
                    sync_category_for_key(&entry.key),
                    None,
                    "device-scoped key `{}` must not map to a sync category",
                    entry.key
                );
                assert!(
                    backup_category_for_key(&entry.key).is_err(),
                    "device-scoped key `{}` must be excluded from backup",
                    entry.key
                );
            } else if entry.key != setting_keys::SYNC_CATEGORIES.key
                && entry.key != registry::keys::SYNC_AUTO.key
            {
                assert!(
                    sync_category_for_key(&entry.key).is_some(),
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
            ("workspaces.list", SyncCategoryId::Appearance),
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
                backup_category_for_key(key),
                Ok(expected_cat),
                "expected `{key}` to be backup-eligible in {expected_cat:?}"
            );
        }

        // Safeguards, consent, stop lists, disclosure history, internal sync state,
        // and plugin grant policies must NEVER be overwritten by backup restore.
        for excluded_key in [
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
}
