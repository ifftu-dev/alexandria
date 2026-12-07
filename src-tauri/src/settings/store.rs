//! Read/write layer over `app_settings`.
//!
//! All paths go through this module so that the typed registry is
//! the only source of truth for valid keys + scopes.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use super::registry::{self, Scope, SettingEntry, SettingKey, SettingValue};

#[derive(Error, Debug)]
pub enum SettingsError {
    #[error("this setting is managed by the profile")]
    ProfileManaged,
    #[error("unknown setting key: {0}")]
    UnknownKey(String),
    #[error("invalid value for {key} ({kind}): {value}")]
    InvalidValue {
        key: String,
        kind: &'static str,
        value: String,
    },
    #[error("Turn off search history after the assessment or interview check ends.")]
    SearchHistoryPaused,
    #[error("could not check whether search history is paused: {0}")]
    SearchHistoryGate(alexandria_studio::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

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
                    value,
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
        if key == registry::keys::IDENTITY_LOCAL_DID.key {
            return Err(SettingsError::ProfileManaged);
        }
        let meta =
            registry::lookup(key).ok_or_else(|| SettingsError::UnknownKey(key.to_string()))?;

        // Best-effort type validation so the frontend learns of bad
        // values now rather than after the next get().
        if !accepts(meta, value) {
            return Err(SettingsError::InvalidValue {
                key: key.to_string(),
                kind: meta.kind,
                value: value.to_string(),
            });
        }
        write_setting(conn, key, value, meta.scope)
    }

    /// Delete the override for a key, restoring the registry default.
    pub fn reset(conn: &Connection, key: &str) -> Result<(), SettingsError> {
        if key == registry::keys::IDENTITY_LOCAL_DID.key {
            return Err(SettingsError::ProfileManaged);
        }
        if registry::lookup_meta(key).is_none() {
            return Err(SettingsError::UnknownKey(key.to_string()));
        }
        conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Walk the registry and return every setting with its current
    /// value and metadata. Used by the settings panel.
    pub fn list_all(conn: &Connection) -> Result<Vec<SettingEntry>, SettingsError> {
        let overrides = read_overrides(conn)?;
        Ok(registry::all_entries(&overrides))
    }

    /// All key/value pairs the sync layer should replicate
    /// (rows where `scope = 'sync'`). The values are returned as
    /// strings; the sync layer carries them verbatim.
    pub fn list_syncable(
        conn: &Connection,
    ) -> Result<Vec<(String, String, String)>, SettingsError> {
        let mut stmt = conn.prepare(
            "SELECT key, value, updated_at
               FROM app_settings
              WHERE scope = 'sync'
              ORDER BY key",
        )?;
        let rows = stmt
            .query_map([], |row| {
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
        if !accepts(meta, value) {
            log::warn!("settings: ignoring synced {key} with invalid value `{value}`");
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

fn upsert_setting(
    conn: &Connection,
    key: &str,
    value: &str,
    scope: Scope,
) -> Result<(), SettingsError> {
    conn.execute(
        "INSERT INTO app_settings (key, value, scope, updated_at)
         VALUES (?1, ?2, ?3, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             value      = excluded.value,
             scope      = excluded.scope,
             updated_at = excluded.updated_at",
        params![key, value, scope.as_str()],
    )?;
    Ok(())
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
        upsert_setting(conn, key, value, scope)
    }
}

/// Whether `value` is valid for the key: it parses as the key's
/// kind, and a key with a closed value set holds it. The actual parse
/// round-trips through SettingValue impls.
fn accepts(meta: registry::KeyMeta, value: &str) -> bool {
    match meta.kind {
        "bool" => bool::from_setting_string(value).is_some(),
        "int" => i64::from_setting_string(value).is_some(),
        "float" => f64::from_setting_string(value).is_some(),
        "string" => meta
            .allowed_values
            .is_none_or(|allowed| allowed.contains(&value)),
        "json" => registry::JsonSetting::from_setting_string(value).is_some(),
        _ => true,
    }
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
}
