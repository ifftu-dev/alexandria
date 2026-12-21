//! Read/write layer over `app_settings`.
//!
//! All paths go through this module so that the typed registry is
//! the only source of truth for valid keys + scopes.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::policy::{self, RawEditorPolicy, ResetPolicy};
use super::registry::{self, Scope, SettingEntry, SettingKey, SettingValue};

#[derive(Error, Debug)]
pub enum SettingsError {
    #[error("this setting is managed by the profile")]
    ProfileManaged,
    #[error("setting `{0}` is managed internally and cannot be modified or reset via generic settings IPC")]
    ForbiddenKey(String),
    #[error("setting `{0}` must be changed in its dedicated Settings panel")]
    RawEditorBlocked(String),
    #[error("explicit confirmation is required before relaxing restrictions on: {}", .0.join(", "))]
    ConfirmationRequired(Vec<String>),
    #[error("bulk reset undo belongs to a different profile")]
    ProfileMismatch,
    #[error("unknown setting key: {0}")]
    UnknownKey(String),
    #[error("invalid value for {key} ({kind}): {value}")]
    InvalidValue {
        key: String,
        kind: &'static str,
        /// Safe display value formatted via `policy::format_value_for_log`.
        value: String,
    },
    #[error("Turn off search history after the assessment or interview check ends.")]
    SearchHistoryPaused,
    #[error("could not check whether search history is paused: {0}")]
    SearchHistoryGate(alexandria_studio::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

/// Snapshot entry recorded before a transactional bulk reset so undo can
/// verify freshness and restore exact prior values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkResetSnapshotItem {
    pub key: String,
    pub previous_value: String,
    pub previous_updated_at: Option<String>,
    /// For a reset that writes a default row, identifies that exact write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_updated_at: Option<String>,
}

/// Result of a transactional, profile-scoped bulk settings reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkResetOutcome {
    pub profile_id: String,
    pub reset_keys: Vec<String>,
    pub skipped_protected: Vec<String>,
    pub skipped_forbidden: Vec<String>,
    pub undo_snapshot: Vec<BulkResetSnapshotItem>,
}

/// Result of a transactional, profile-scoped bulk reset undo with stale checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkUndoOutcome {
    pub applied: bool,
    pub restored_keys: Vec<String>,
    pub stale_keys: Vec<String>,
}

// Existing navigation rows keep their saved value and timestamp when promoted to sync.
const FORMER_DEVICE_LAYOUTS: [&str; 3] = [
    registry::keys::NAV_MOBILE_TABS.key,
    registry::keys::NAV_DESKTOP_LAYOUT.key,
    registry::keys::NAV_TOPBAR_PINNED.key,
];

pub struct SettingsStore;

impl SettingsStore {
    /// Read a typed setting, falling back to the registry default.
    /// Never errors — corrupt rows yield the default + a log line.
    pub fn get<T: SettingValue + 'static>(conn: &Connection, key: SettingKey<T>) -> T {
        Self::try_get(conn, &key).unwrap_or_else(|err| {
            log::warn!("settings: failed to read {}: {err}", key.key);
            (key.default)()
        })
    }

    /// Use the registry default only for an absent override. Callers making
    /// disclosure decisions must be able to refuse an unreadable setting.
    pub fn try_get<T: SettingValue + 'static>(
        conn: &Connection,
        key: &SettingKey<T>,
    ) -> Result<T, SettingsError> {
        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key.key],
                |row| row.get(0),
            )
            .optional()?;
        match stored {
            None => Ok((key.default)()),
            Some(value) => {
                T::from_setting_string(&value).ok_or_else(|| SettingsError::InvalidValue {
                    key: key.key.to_string(),
                    kind: T::kind(),
                    value: policy::format_value_for_log(key.key, &value),
                })
            }
        }
    }

    /// Persist a typed setting. The registry-declared scope is
    /// always used — callers cannot lie about scope.
    pub fn set<T: SettingValue + 'static>(
        conn: &Connection,
        key: SettingKey<T>,
        value: T,
    ) -> Result<(), SettingsError> {
        let encoded = value.to_setting_string();
        write_setting(conn, key.key, &encoded, key.scope)
    }

    /// Persist a setting by string key (used by IPC). Validates the
    /// key against the registry and rejects unknown keys; that's the
    /// only protection against a stale frontend smuggling arbitrary
    /// rows into `app_settings`.
    pub fn set_raw(conn: &Connection, key: &str, value: &str) -> Result<(), SettingsError> {
        Self::set_raw_checked(conn, key, value, false, true)
    }

    /// Persist a setting by string key with policy enforcement for raw-editor
    /// access and restriction-relaxation confirmation.
    pub fn set_raw_checked(
        conn: &Connection,
        key: &str,
        value: &str,
        from_raw_editor: bool,
        confirmed_relaxation: bool,
    ) -> Result<(), SettingsError> {
        if key == registry::keys::IDENTITY_LOCAL_DID.key {
            return Err(SettingsError::ProfileManaged);
        }
        let meta =
            registry::lookup(key).ok_or_else(|| SettingsError::UnknownKey(key.to_string()))?;
        let key_policy = policy::policy_for_key(key);
        if !key_policy.ipc_mutable {
            return Err(SettingsError::ForbiddenKey(key.to_string()));
        }
        if from_raw_editor && key_policy.raw_editor != RawEditorPolicy::Editable {
            return Err(SettingsError::RawEditorBlocked(key.to_string()));
        }

        // Validate against both registry type/closed set and central typed validation policy.
        if !policy::validate_value(key, meta, value) {
            return Err(SettingsError::InvalidValue {
                key: key.to_string(),
                kind: meta.kind,
                value: policy::format_value_for_log(key, value),
            });
        }

        if from_raw_editor && !confirmed_relaxation {
            let current = current_effective_value(conn, key)?;
            if policy::is_relaxing_restriction(key, &current, value) {
                return Err(SettingsError::ConfirmationRequired(vec![key.to_string()]));
            }
        }

        write_setting(conn, key, value, meta.scope)
    }

    /// Restore the registry default for a key.
    pub fn reset(conn: &Connection, key: &str) -> Result<(), SettingsError> {
        Self::reset_checked(conn, key, false, true)
    }

    /// Restore the registry default with policy checks for forbidden keys,
    /// raw editor bypass, and restriction-relaxation confirmation.
    pub fn reset_checked(
        conn: &Connection,
        key: &str,
        from_raw_editor: bool,
        confirmed_relaxation: bool,
    ) -> Result<(), SettingsError> {
        if key == registry::keys::IDENTITY_LOCAL_DID.key {
            return Err(SettingsError::ProfileManaged);
        }
        if registry::lookup_meta(key).is_none() {
            return Err(SettingsError::UnknownKey(key.to_string()));
        }
        let key_policy = policy::policy_for_key(key);
        if !key_policy.ipc_mutable || key_policy.reset_policy == ResetPolicy::Forbidden {
            return Err(SettingsError::ForbiddenKey(key.to_string()));
        }
        if from_raw_editor && key_policy.raw_editor != RawEditorPolicy::Editable {
            return Err(SettingsError::RawEditorBlocked(key.to_string()));
        }
        if !confirmed_relaxation {
            let current = current_effective_value(conn, key)?;
            if let Some(default_val) = registry::default_value_for_key(key) {
                if policy::is_relaxing_restriction(key, &current, &default_val) {
                    return Err(SettingsError::ConfirmationRequired(vec![key.to_string()]));
                }
            }
        }
        reset_override(conn, key)?;
        Ok(())
    }

    /// Transactionally reset a batch of settings for `profile_id` inside a
    /// SQLite savepoint, returning a profile-scoped undo snapshot.
    ///
    /// - Unknown, internal, and `ResetPolicy::Forbidden` keys are never reset
    ///   (reported in `skipped_forbidden`).
    /// - `ResetPolicy::Protected` keys (privacy, security, plugin, AI,
    ///   sharing, integrity, skill graph, sync policy, secrets) are protected
    ///   from generic bulk reset (`include_protected = false`) and reported in
    ///   `skipped_protected`.
    /// - When `include_protected = true`, any reset that relaxes a restriction
    ///   requires `confirmed_relaxation = true`; otherwise the savepoint rolls
    ///   back and returns `SettingsError::ConfirmationRequired`.
    pub fn bulk_reset(
        conn: &Connection,
        profile_id: &str,
        keys: &[String],
        include_protected: bool,
        confirmed_relaxation: bool,
    ) -> Result<BulkResetOutcome, SettingsError> {
        conn.execute_batch("SAVEPOINT settings_bulk_reset")?;
        let res = (|| -> Result<BulkResetOutcome, SettingsError> {
            let mut seen = HashSet::new();
            let mut reset_keys = Vec::new();
            let mut skipped_protected = Vec::new();
            let mut skipped_forbidden = Vec::new();
            let mut undo_snapshot = Vec::new();
            let mut needs_confirmation = Vec::new();
            let mut eligible_rows: Vec<(String, String, Option<String>)> = Vec::new();

            for key in keys {
                if !seen.insert(key.as_str()) {
                    continue;
                }
                if registry::lookup_meta(key).is_none() {
                    skipped_forbidden.push(key.clone());
                    continue;
                }
                let key_policy = policy::policy_for_key(key);
                if !key_policy.ipc_mutable || key_policy.reset_policy == ResetPolicy::Forbidden {
                    skipped_forbidden.push(key.clone());
                    continue;
                }
                if key_policy.reset_policy == ResetPolicy::Protected && !include_protected {
                    skipped_protected.push(key.clone());
                    continue;
                }

                let existing: Option<(String, Option<String>)> = conn
                    .query_row(
                        "SELECT value, updated_at FROM app_settings WHERE key = ?1",
                        params![key],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                    )
                    .optional()?;

                let Some((previous_value, previous_updated_at)) = existing else {
                    continue;
                };

                if !confirmed_relaxation {
                    if let Some(default_val) = registry::default_value_for_key(key) {
                        if policy::is_relaxing_restriction(key, &previous_value, &default_val) {
                            needs_confirmation.push(key.clone());
                        }
                    }
                }

                eligible_rows.push((key.clone(), previous_value, previous_updated_at));
            }

            if !needs_confirmation.is_empty() {
                return Err(SettingsError::ConfirmationRequired(needs_confirmation));
            }

            for (key, previous_value, previous_updated_at) in eligible_rows {
                let reset_updated_at = reset_override(conn, &key)?;
                reset_keys.push(key.clone());
                undo_snapshot.push(BulkResetSnapshotItem {
                    key,
                    previous_value,
                    previous_updated_at,
                    reset_updated_at,
                });
            }

            Ok(BulkResetOutcome {
                profile_id: profile_id.to_string(),
                reset_keys,
                skipped_protected,
                skipped_forbidden,
                undo_snapshot,
            })
        })();

        match res {
            Ok(outcome) => {
                conn.execute_batch("RELEASE SAVEPOINT settings_bulk_reset")?;
                Ok(outcome)
            }
            Err(err) => {
                let _ = conn.execute_batch(
                    "ROLLBACK TO SAVEPOINT settings_bulk_reset; RELEASE SAVEPOINT settings_bulk_reset",
                );
                Err(err)
            }
        }
    }

    /// Transactionally undo a prior [`bulk_reset`] for the active profile,
    /// checking that no key in `snapshot` was modified since the reset.
    ///
    /// If `active_profile_id != expected_profile_id`, returns
    /// [`SettingsError::ProfileMismatch`]. If any key in `snapshot` already
    /// has a newer override row in `app_settings`, the entire undo rolls back
    /// and returns `applied: false` with the conflicting `stale_keys`.
    pub fn bulk_undo(
        conn: &Connection,
        active_profile_id: &str,
        expected_profile_id: &str,
        snapshot: &[BulkResetSnapshotItem],
    ) -> Result<BulkUndoOutcome, SettingsError> {
        if active_profile_id != expected_profile_id {
            return Err(SettingsError::ProfileMismatch);
        }
        if snapshot.is_empty() {
            return Ok(BulkUndoOutcome {
                applied: true,
                restored_keys: Vec::new(),
                stale_keys: Vec::new(),
            });
        }

        conn.execute_batch("SAVEPOINT settings_bulk_undo")?;
        let res = (|| -> Result<BulkUndoOutcome, SettingsError> {
            let mut stale_keys = Vec::new();
            let mut validated_items: Vec<(&BulkResetSnapshotItem, Scope)> = Vec::new();

            for item in snapshot {
                let meta = registry::lookup(&item.key)
                    .ok_or_else(|| SettingsError::UnknownKey(item.key.clone()))?;
                let key_policy = policy::policy_for_key(&item.key);
                if !key_policy.ipc_mutable || key_policy.reset_policy == ResetPolicy::Forbidden {
                    return Err(SettingsError::ForbiddenKey(item.key.clone()));
                }
                if !policy::validate_value(&item.key, meta, &item.previous_value) {
                    return Err(SettingsError::InvalidValue {
                        key: item.key.clone(),
                        kind: meta.kind,
                        value: policy::format_value_for_log(&item.key, &item.previous_value),
                    });
                }

                // Accept only the reset row or absence left by this operation.
                let existing: Option<(String, String)> = conn
                    .query_row(
                        "SELECT value, updated_at FROM app_settings WHERE key = ?1",
                        params![item.key],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let unchanged = match (existing, &item.reset_updated_at) {
                    (None, None) => true,
                    (Some((value, updated_at)), Some(reset_at))
                        if keeps_synced_default(&item.key) =>
                    {
                        updated_at == *reset_at
                            && registry::default_value_for_key(&item.key).as_ref() == Some(&value)
                    }
                    _ => false,
                };
                if !unchanged {
                    stale_keys.push(item.key.clone());
                } else {
                    validated_items.push((item, meta.scope));
                }
            }

            if !stale_keys.is_empty() {
                return Ok(BulkUndoOutcome {
                    applied: false,
                    restored_keys: Vec::new(),
                    stale_keys,
                });
            }

            let mut restored_keys = Vec::with_capacity(validated_items.len());
            for (item, scope) in validated_items {
                write_setting(conn, &item.key, &item.previous_value, scope)?;
                restored_keys.push(item.key.clone());
            }

            Ok(BulkUndoOutcome {
                applied: true,
                restored_keys,
                stale_keys: Vec::new(),
            })
        })();

        match res {
            Ok(outcome) if outcome.applied => {
                conn.execute_batch("RELEASE SAVEPOINT settings_bulk_undo")?;
                Ok(outcome)
            }
            Ok(stale_outcome) => {
                let _ = conn.execute_batch(
                    "ROLLBACK TO SAVEPOINT settings_bulk_undo; RELEASE SAVEPOINT settings_bulk_undo",
                );
                Ok(stale_outcome)
            }
            Err(err) => {
                let _ = conn.execute_batch(
                    "ROLLBACK TO SAVEPOINT settings_bulk_undo; RELEASE SAVEPOINT settings_bulk_undo",
                );
                Err(err)
            }
        }
    }

    /// Walk the registry and return every setting with its current
    /// value and metadata. Used by the settings panel.
    pub fn list_all(conn: &Connection) -> Result<Vec<SettingEntry>, SettingsError> {
        let mut overrides = read_overrides(conn)?;
        for key in FORMER_DEVICE_LAYOUTS {
            if let Some((_, scope)) = overrides.get_mut(key) {
                *scope = Scope::Sync;
            }
        }
        Ok(registry::all_entries(&overrides))
    }

    /// All key/value pairs the sync layer should replicate, including legacy
    /// navigation rows saved before their keys became synced.
    pub fn list_syncable(
        conn: &Connection,
    ) -> Result<Vec<(String, String, String)>, SettingsError> {
        let mut stmt = conn.prepare(
            "SELECT key, value, updated_at
               FROM app_settings
              WHERE scope = 'sync' OR key IN (?1, ?2, ?3)
              ORDER BY key",
        )?;
        let rows = stmt
            .query_map(FORMER_DEVICE_LAYOUTS, |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter(|(key, _, _)| matches!(registry::lookup_meta(key), Some((Scope::Sync, _))))
            .collect())
    }

    /// Apply an incoming syncable row using last-write-wins on
    /// `updated_at`. Used by the sync receiver. Rows a local write
    /// would refuse (a wrong type, or a value outside the key's closed
    /// set) are ignored, so the local value stands.
    pub fn apply_sync_row(
        conn: &Connection,
        key: &str,
        value: &str,
        remote_updated_at: &str,
    ) -> Result<bool, SettingsError> {
        let meta = match registry::lookup(key) {
            Some(m) => m,
            None => return Ok(false), // forward-compat: ignore unknown keys
        };
        if meta.scope != Scope::Sync {
            return Ok(false);
        }
        if !policy::validate_value(key, meta, value) {
            let safe_val = policy::format_value_for_log(key, value);
            log::warn!("settings: ignoring synced {key} with invalid value `{safe_val}`");
            return Ok(false);
        }

        let local_updated_at: Option<String> = conn
            .query_row(
                "SELECT updated_at FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(local) = local_updated_at {
            if local.as_str() >= remote_updated_at {
                return Ok(false);
            }
        }

        conn.execute(
            "INSERT INTO app_settings (key, value, scope, updated_at)
             VALUES (?1, ?2, 'sync', ?3)
             ON CONFLICT(key) DO UPDATE SET
                 value      = excluded.value,
                 scope      = 'sync',
                 updated_at = excluded.updated_at",
            params![key, value, remote_updated_at],
        )?;
        Ok(true)
    }
}

/// These preferences replicate resets as fresh writes of the default value.
pub(crate) fn keeps_synced_default(key: &str) -> bool {
    FORMER_DEVICE_LAYOUTS.contains(&key)
        || matches!(
            key,
            "home.section_order_desktop"
                | "home.section_order_mobile"
                | "dashboard.widget_config_desktop"
                | "dashboard.widget_config_mobile"
                | "nav.landing_page_desktop"
                | "nav.landing_page_mobile"
                | "ui.home_card_layout_mobile"
                | "ui.home_card_layout_desktop"
        )
}

fn reset_override(conn: &Connection, key: &str) -> Result<Option<String>, SettingsError> {
    if keeps_synced_default(key) {
        let default = registry::default_value_for_key(key)
            .ok_or_else(|| SettingsError::UnknownKey(key.to_owned()))?;
        return upsert_setting(conn, key, &default, Scope::Sync).map(Some);
    }
    conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
    Ok(None)
}

fn upsert_setting(
    conn: &Connection,
    key: &str,
    value: &str,
    scope: Scope,
) -> Result<String, SettingsError> {
    let now = keeps_synced_default(key).then(|| {
        chrono::Utc::now()
            .format("%Y-%m-%d %H:%M:%S%.9f")
            .to_string()
    });
    let updated_at = conn.query_row(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, ?3, COALESCE(?4, datetime('now')))
         ON CONFLICT(key) DO UPDATE SET
             value      = excluded.value,
             scope      = excluded.scope,
             updated_at = excluded.updated_at
         RETURNING updated_at",
        params![key, value, scope.as_str(), now],
        |row| row.get(0),
    )?;
    Ok(updated_at)
}

/// Write a setting row, and when turning `search.remember_recent` off, clear
/// `search_history` in the same savepoint so "off" always means nothing is kept.
fn write_setting(
    conn: &Connection,
    key: &str,
    value: &str,
    scope: Scope,
) -> Result<(), SettingsError> {
    let wipe_search = key == registry::keys::SEARCH_REMEMBER_RECENT.key
        && bool::from_setting_string(value) == Some(false);
    if wipe_search {
        conn.execute_batch("SAVEPOINT settings_write")?;
        let res = (|| -> Result<(), SettingsError> {
            if alexandria_studio::gate::assessment_in_progress(conn)
                .map_err(SettingsError::SearchHistoryGate)?
            {
                return Err(SettingsError::SearchHistoryPaused);
            }
            upsert_setting(conn, key, value, scope)?;
            crate::search_history::wipe(conn)?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                conn.execute_batch("RELEASE SAVEPOINT settings_write")?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute_batch(
                    "ROLLBACK TO SAVEPOINT settings_write; RELEASE SAVEPOINT settings_write",
                );
                Err(e)
            }
        }
    } else {
        upsert_setting(conn, key, value, scope).map(|_| ())
    }
}

fn current_effective_value(conn: &Connection, key: &str) -> Result<String, SettingsError> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    Ok(stored.unwrap_or_else(|| registry::default_value_for_key(key).unwrap_or_default()))
}

fn read_overrides(conn: &Connection) -> Result<HashMap<String, (String, Scope)>, SettingsError> {
    let mut stmt = conn.prepare("SELECT key, value, scope FROM app_settings")?;
    let mut out = HashMap::new();
    for row in stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })? {
        let (k, v, s) = row?;
        out.insert(k, (v, Scope::parse(&s)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::registry::keys;
    use super::*;
    use crate::db::Database;

    fn db() -> Database {
        let db = Database::open_in_memory().expect("open in-memory");
        db.run_migrations().expect("migrate");
        db
    }

    #[test]
    fn get_returns_default_when_unset() {
        let db = db();
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "system");
        assert!(SettingsStore::get(db.conn(), keys::SENTINEL_AI_SCORING));
    }

    #[test]
    fn set_then_get_round_trip() {
        let db = db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");

        SettingsStore::set(db.conn(), keys::SENTINEL_AI_SCORING, false).unwrap();
        assert!(!SettingsStore::get(db.conn(), keys::SENTINEL_AI_SCORING));
    }

    #[test]
    fn desktop_customizations_round_trip_through_the_ipc_store() {
        let db = db();
        let conn = db.conn();
        let pins = keys::NAV_TOPBAR_PINNED.key;
        let layouts = [
            (
                keys::NAV_DESKTOP_LAYOUT.key,
                r#"{"learner":{"order":["goals","home"],"hidden":["skills"],"sections":["classrooms","tutoring","skill_graph"],"hiddenSections":["tutoring"]}}"#,
            ),
            (
                pins,
                r#"{"learner":["goals","skills"],"instructor":["instructor-inbox"],"guardian":[]}"#,
            ),
            (keys::NAV_LANDING_PAGE.key, "/goals"),
            (keys::UI_DENSITY.key, "compact"),
            (keys::UI_ACCENT.key, "violet"),
            (
                keys::DASHBOARD_WIDGET_CONFIG.key,
                r#"{"continue-learning":{"enabled":true,"order":1}}"#,
            ),
        ];
        SettingsStore::set_raw_checked(conn, pins, r#"["goals"]"#, false, false).unwrap();
        for (key, value) in layouts {
            SettingsStore::set_raw_checked(conn, key, value, false, false).unwrap();
        }
        for bad in [
            r#"{"learner":"home"}"#,
            r#"{"guardian":[null]}"#,
            r#"{"invalid":[]}"#,
            r#"{"learner":["a","b","c","d","e"]}"#,
        ] {
            assert!(SettingsStore::set_raw_checked(conn, pins, bad, false, false).is_err());
        }
        let entries = SettingsStore::list_all(conn).unwrap();
        for (key, value) in layouts {
            let row = entries.iter().find(|row| row.key == key).unwrap();
            assert_eq!(row.current_value, value);
            assert!(!row.is_default);
        }
        SettingsStore::reset(conn, pins).unwrap();
        assert_eq!(
            SettingsStore::get(conn, keys::NAV_TOPBAR_PINNED).0,
            serde_json::json!({})
        );
    }

    #[test]
    fn set_raw_rejects_unknown_keys() {
        let db = db();
        let err = SettingsStore::set_raw(db.conn(), "totally.bogus", "x").unwrap_err();
        assert!(matches!(err, SettingsError::UnknownKey(_)));
    }

    #[test]
    fn settings_cannot_change_the_profile_identity() {
        let db = db();
        let key = keys::IDENTITY_LOCAL_DID;
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, "profile".to_owned()).unwrap();
        assert!(SettingsStore::set_raw(db.conn(), key.key, "other").is_err());
        assert!(SettingsStore::reset(db.conn(), key.key).is_err());
        assert_eq!(SettingsStore::get(db.conn(), key), "profile");
    }

    #[test]
    fn set_raw_rejects_invalid_type() {
        let db = db();
        let err =
            SettingsStore::set_raw(db.conn(), "sentinel.ai_scoring_enabled", "maybe").unwrap_err();
        assert!(matches!(err, SettingsError::InvalidValue { .. }));
    }

    #[test]
    fn home_card_progress_and_chat_entry_settings_hold_to_their_choices() {
        let db = db();
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_HOME_CARD_LAYOUT),
            "row"
        );
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_COVER_PROGRESS_COLOR),
            "gold"
        );
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_CHAT_ENTRY), "tab");
        for (key, bad, good) in [
            ("ui.home_card_layout", "grid", "stacked"),
            ("ui.cover_progress_color", "red", "accent"),
            ("ui.chat_entry", "sidebar", "hidden"),
        ] {
            let err = SettingsStore::set_raw(db.conn(), key, bad).unwrap_err();
            assert!(matches!(err, SettingsError::InvalidValue { .. }));
            SettingsStore::set_raw(db.conn(), key, good).unwrap();
        }
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_HOME_CARD_LAYOUT),
            "stacked"
        );
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_COVER_PROGRESS_COLOR),
            "accent"
        );
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_CHAT_ENTRY), "hidden");
    }

    #[test]
    fn set_raw_holds_skill_graph_view_to_simple_or_detailed() {
        let db = db();
        // "web" was a third view once; Simple is that view now.
        for value in ["fancy", "web"] {
            let err = SettingsStore::set_raw(db.conn(), "ui.skill_graph_view", value).unwrap_err();
            assert!(matches!(err, SettingsError::InvalidValue { .. }));
        }
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_VIEW),
            "simple"
        );

        for value in ["detailed", "simple"] {
            SettingsStore::set_raw(db.conn(), "ui.skill_graph_view", value).unwrap();
            assert_eq!(
                SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_VIEW),
                value
            );
        }
    }

    #[test]
    fn set_raw_holds_skill_graph_expanded_view_to_simple_or_detailed() {
        let db = db();
        for value in ["fancy", "web"] {
            let err = SettingsStore::set_raw(db.conn(), "ui.skill_graph_expanded_view", value)
                .unwrap_err();
            assert!(matches!(err, SettingsError::InvalidValue { .. }));
        }
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
            "simple"
        );

        for value in ["detailed", "simple"] {
            SettingsStore::set_raw(db.conn(), "ui.skill_graph_expanded_view", value).unwrap();
            assert_eq!(
                SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
                value
            );
        }
    }

    /// The page and expanded-graph views are separate preferences:
    /// writing one leaves the other on its own default.
    #[test]
    fn skill_graph_page_and_expanded_views_are_stored_apart() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ui.skill_graph_view", "detailed").unwrap();
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
            "simple"
        );

        SettingsStore::set_raw(db.conn(), "ui.skill_graph_expanded_view", "detailed").unwrap();
        SettingsStore::set_raw(db.conn(), "ui.skill_graph_view", "simple").unwrap();
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
            "detailed"
        );
    }

    #[test]
    fn reset_clears_override() {
        let db = db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        SettingsStore::reset(db.conn(), keys::UI_THEME.key).unwrap();
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "system");
    }

    #[test]
    fn list_all_marks_default_vs_overridden() {
        let db = db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        let entries = SettingsStore::list_all(db.conn()).unwrap();
        let theme = entries.iter().find(|e| e.key == "ui.theme").unwrap();
        assert_eq!(theme.current_value, "dark");
        assert!(!theme.is_default);

        let lang = entries.iter().find(|e| e.key == "user.language").unwrap();
        assert_eq!(lang.current_value, "system");
        assert!(lang.is_default);
    }

    #[test]
    fn list_syncable_excludes_device_scope() {
        let db = db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        SettingsStore::set(db.conn(), keys::DEVICE_LABEL, "laptop".to_string()).unwrap();

        let sync = SettingsStore::list_syncable(db.conn()).unwrap();
        let keys: Vec<_> = sync.iter().map(|(k, _, _)| k.as_str()).collect();
        assert!(keys.contains(&"ui.theme"));
        assert!(!keys.contains(&"device.label"));
    }

    #[test]
    fn bulk_customization_reset_syncs_the_default_and_undo_checks_its_revision() {
        let db = db();
        let conn = db.conn();
        let key = keys::HOME_SECTION_ORDER_DESKTOP.key;
        let order = r#"["goals","courses"]"#;
        SettingsStore::set_raw(conn, key, order).unwrap();

        let reset =
            || SettingsStore::bulk_reset(conn, "profile", &[key.to_owned()], false, false).unwrap();
        let undo =
            |snapshot| SettingsStore::bulk_undo(conn, "profile", "profile", snapshot).unwrap();

        let outcome = reset();
        assert!(SettingsStore::list_syncable(conn)
            .unwrap()
            .iter()
            .any(|(saved_key, value, _)| saved_key == key && value == "[]"));
        assert!(undo(&outcome.undo_snapshot).applied);
        assert_eq!(
            SettingsStore::get(conn, keys::HOME_SECTION_ORDER_DESKTOP).0,
            serde_json::json!(["goals", "courses"])
        );

        let outcome = reset();
        SettingsStore::set_raw(conn, key, r#"["courses","goals"]"#).unwrap();
        assert_eq!(undo(&outcome.undo_snapshot).stale_keys, [key]);
    }

    #[test]
    fn apply_sync_row_lww_keeps_newer_local_value() {
        let db = db();
        // Local write — gets `datetime('now')`.
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        // Remote tries with an earlier timestamp — should lose.
        let applied =
            SettingsStore::apply_sync_row(db.conn(), "ui.theme", "light", "1999-01-01T00:00:00")
                .unwrap();
        assert!(!applied);
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");
    }

    #[test]
    fn apply_sync_row_lww_overwrites_with_newer_remote() {
        let db = db();
        SettingsStore::set(db.conn(), keys::UI_THEME, "dark".to_string()).unwrap();
        let applied =
            SettingsStore::apply_sync_row(db.conn(), "ui.theme", "light", "2999-01-01T00:00:00")
                .unwrap();
        assert!(applied);
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "light");
    }

    #[test]
    fn apply_sync_row_refuses_device_scoped_keys() {
        let db = db();
        let applied = SettingsStore::apply_sync_row(
            db.conn(),
            "device.label",
            "stolen",
            "2999-01-01T00:00:00",
        )
        .unwrap();
        assert!(!applied);
    }

    /// A paired device cannot push a value outside a key's closed set:
    /// the row is refused and the local value stands.
    #[test]
    fn apply_sync_row_refuses_a_value_outside_the_closed_set() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ui.skill_graph_view", "detailed").unwrap();
        let applied = SettingsStore::apply_sync_row(
            db.conn(),
            "ui.skill_graph_view",
            "fancy",
            "2999-01-01T00:00:00",
        )
        .unwrap();
        assert!(!applied);
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_VIEW),
            "detailed"
        );

        let applied = SettingsStore::apply_sync_row(
            db.conn(),
            "ui.skill_graph_view",
            "simple",
            "2999-01-01T00:00:00",
        )
        .unwrap();
        assert!(applied);
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_VIEW),
            "simple"
        );
    }

    #[test]
    fn apply_sync_row_holds_skill_graph_expanded_view_to_its_closed_set() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ui.skill_graph_expanded_view", "simple").unwrap();
        let applied = SettingsStore::apply_sync_row(
            db.conn(),
            "ui.skill_graph_expanded_view",
            "fancy",
            "2999-01-01T00:00:00",
        )
        .unwrap();
        assert!(!applied);
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
            "simple"
        );

        let applied = SettingsStore::apply_sync_row(
            db.conn(),
            "ui.skill_graph_expanded_view",
            "detailed",
            "2999-01-01T00:00:00",
        )
        .unwrap();
        assert!(applied);
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_SKILL_GRAPH_EXPANDED_VIEW),
            "detailed"
        );
    }

    #[test]
    fn apply_sync_row_ignores_unknown_keys() {
        let db = db();
        let applied =
            SettingsStore::apply_sync_row(db.conn(), "totally.bogus", "x", "2999-01-01T00:00:00")
                .unwrap();
        assert!(!applied);
    }

    #[test]
    fn generic_bulk_reset_protects_sensitive_keys_and_resets_standard_keys_atomically() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ui.theme", "dark").unwrap();
        SettingsStore::set_raw(db.conn(), "ui.density", "compact").unwrap();
        SettingsStore::set_raw(db.conn(), "ai.local_only", "true").unwrap();
        SettingsStore::set_raw(db.conn(), "plugins.safe_mode", "true").unwrap();
        SettingsStore::set_raw(db.conn(), "privacy.credential_stopped_ids", "[\"cred-1\"]")
            .unwrap();
        SettingsStore::set_raw(db.conn(), "sentinel.camera_enabled", "false").unwrap();
        SettingsStore::set_raw(
            db.conn(),
            "instructor.graph_prefs",
            "{\"skill-1\":{\"public\":false}}",
        )
        .unwrap();

        let keys: Vec<String> = [
            "ui.theme",
            "ui.density",
            "ai.local_only",
            "plugins.safe_mode",
            "privacy.credential_stopped_ids",
            "sentinel.camera_enabled",
            "instructor.graph_prefs",
            "sync.pending_conflicts",
            "unknown.key",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let outcome = SettingsStore::bulk_reset(db.conn(), "prof-1", &keys, false, false).unwrap();
        assert_eq!(outcome.profile_id, "prof-1");
        assert_eq!(outcome.reset_keys, vec!["ui.theme", "ui.density"]);
        assert_eq!(
            outcome.skipped_protected,
            vec![
                "ai.local_only",
                "plugins.safe_mode",
                "privacy.credential_stopped_ids",
                "sentinel.camera_enabled",
                "instructor.graph_prefs",
            ]
        );
        assert_eq!(
            outcome.skipped_forbidden,
            vec!["sync.pending_conflicts", "unknown.key"]
        );

        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "system");
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_DENSITY),
            "comfortable"
        );
        assert!(SettingsStore::get(db.conn(), keys::AI_LOCAL_ONLY));
        assert!(SettingsStore::get(db.conn(), keys::PLUGINS_SAFE_MODE));

        // Undo restores standard keys on matching profile.
        let undo = SettingsStore::bulk_undo(db.conn(), "prof-1", "prof-1", &outcome.undo_snapshot)
            .unwrap();
        assert!(undo.applied);
        assert!(undo.stale_keys.is_empty());
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "dark");
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_DENSITY), "compact");
    }

    #[test]
    fn bulk_undo_rejects_cross_profile_and_stale_modifications_atomically() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ui.theme", "dark").unwrap();
        SettingsStore::set_raw(db.conn(), "ui.density", "compact").unwrap();

        let outcome = SettingsStore::bulk_reset(
            db.conn(),
            "prof-a",
            &["ui.theme".to_string(), "ui.density".to_string()],
            false,
            false,
        )
        .unwrap();

        // Cross-profile undo is refused.
        let err = SettingsStore::bulk_undo(db.conn(), "prof-b", "prof-a", &outcome.undo_snapshot)
            .unwrap_err();
        assert!(matches!(err, SettingsError::ProfileMismatch));

        // Modify one key after reset -> undo detects staleness and restores 0 keys.
        SettingsStore::set_raw(db.conn(), "ui.theme", "light").unwrap();
        let undo = SettingsStore::bulk_undo(db.conn(), "prof-a", "prof-a", &outcome.undo_snapshot)
            .unwrap();
        assert!(!undo.applied);
        assert_eq!(undo.stale_keys, vec!["ui.theme"]);
        assert!(undo.restored_keys.is_empty());
        // Neither key was clobbered by the failed undo.
        assert_eq!(SettingsStore::get(db.conn(), keys::UI_THEME), "light");
        assert_eq!(
            SettingsStore::get(db.conn(), keys::UI_DENSITY),
            "comfortable"
        );
    }

    #[test]
    fn raw_editor_cannot_bypass_protected_panels_and_relaxing_requires_confirmation() {
        let db = db();
        SettingsStore::set_raw(db.conn(), "ai.local_only", "true").unwrap();

        // Raw editor cannot write or reset dedicated-panel-only settings.
        let write_err =
            SettingsStore::set_raw_checked(db.conn(), "ai.local_only", "false", true, true)
                .unwrap_err();
        assert!(matches!(write_err, SettingsError::RawEditorBlocked(_)));

        let reset_err =
            SettingsStore::reset_checked(db.conn(), "ai.local_only", true, true).unwrap_err();
        assert!(matches!(reset_err, SettingsError::RawEditorBlocked(_)));

        // Protected bulk reset relaxing a restriction requires explicit confirmation.
        let confirm_err = SettingsStore::bulk_reset(
            db.conn(),
            "prof-1",
            &["ai.local_only".to_string()],
            true,
            false,
        )
        .unwrap_err();
        assert!(matches!(
            confirm_err,
            SettingsError::ConfirmationRequired(_)
        ));
        assert!(SettingsStore::get(db.conn(), keys::AI_LOCAL_ONLY));

        // With explicit confirmation, protected reset succeeds.
        let ok = SettingsStore::bulk_reset(
            db.conn(),
            "prof-1",
            &["ai.local_only".to_string()],
            true,
            true,
        )
        .unwrap();
        assert_eq!(ok.reset_keys, vec!["ai.local_only"]);
        assert!(!SettingsStore::get(db.conn(), keys::AI_LOCAL_ONLY));
    }

    #[test]
    fn secret_values_never_leak_into_invalid_value_errors() {
        let db = db();
        // Force a corrupt value for an unclassified/secret-named check via try_get
        // or invalid JSON/int; verify format_value_for_log redacts secrets.
        let secret_val = "sk_live_super_secret_12345";
        let formatted = policy::format_value_for_log("cardano.chain_api_key", secret_val);
        assert_eq!(formatted, "[REDACTED]");
        assert!(!formatted.contains(secret_val));

        // Invalid range for video.default_volume is rejected by central validation.
        let err = SettingsStore::set_raw(db.conn(), "video.default_volume", "2.5").unwrap_err();
        assert!(matches!(err, SettingsError::InvalidValue { .. }));
    }

    #[test]
    fn generic_ipc_blocks_internal_automation_state_but_allows_rules_and_typed_store() {
        let db = db();

        // Native Rust typed SettingsStore::set / get still works for internal automation keys.
        SettingsStore::set(
            db.conn(),
            keys::AUTOMATION_REMINDERS,
            registry::JsonSetting(serde_json::json!([{"id": "rem-1"}])),
        )
        .unwrap();
        SettingsStore::set(
            db.conn(),
            keys::AUTOMATION_REVIEW_QUEUE,
            registry::JsonSetting(serde_json::json!([{"id": "rev-1"}])),
        )
        .unwrap();
        SettingsStore::set(
            db.conn(),
            keys::AUTOMATION_CONSUMED_KEYS,
            registry::JsonSetting(serde_json::json!(["slot-1"])),
        )
        .unwrap();
        assert_eq!(
            SettingsStore::get(db.conn(), keys::AUTOMATION_REMINDERS).0,
            serde_json::json!([{"id": "rem-1"}])
        );

        // Generic set/reset/bulk/undo all block internal automation state keys.
        for key in [
            "automation.reminders",
            "automation.review_queue",
            "automation.consumed_keys",
        ] {
            assert!(matches!(
                SettingsStore::set_raw_checked(db.conn(), key, "[]", false, true),
                Err(SettingsError::ForbiddenKey(_))
            ));
            assert!(matches!(
                SettingsStore::reset_checked(db.conn(), key, false, true),
                Err(SettingsError::ForbiddenKey(_))
            ));
            let bulk =
                SettingsStore::bulk_reset(db.conn(), "prof-1", &[key.to_string()], true, true)
                    .unwrap();
            assert!(bulk.reset_keys.is_empty());
            assert_eq!(bulk.skipped_forbidden, vec![key]);
            assert!(matches!(
                SettingsStore::bulk_undo(
                    db.conn(),
                    "prof-1",
                    "prof-1",
                    &[BulkResetSnapshotItem {
                        key: key.to_string(),
                        previous_value: "[]".to_string(),
                        previous_updated_at: None,
                        reset_updated_at: None,
                    }],
                ),
                Err(SettingsError::ForbiddenKey(_))
            ));
        }

        // automation.rules remains writable through dedicated panel (from_raw_editor = false),
        // while blocked from raw editor bypass and protected from generic bulk reset.
        SettingsStore::set_raw_checked(
            db.conn(),
            "automation.rules",
            "[{\"id\":\"rule-1\"}]",
            false,
            true,
        )
        .unwrap();
        assert!(matches!(
            SettingsStore::set_raw_checked(db.conn(), "automation.rules", "[]", true, true),
            Err(SettingsError::RawEditorBlocked(_))
        ));
    }
}
