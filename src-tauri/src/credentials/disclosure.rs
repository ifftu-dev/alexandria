// SPDX-License-Identifier: AGPL-3.0-or-later
//! Profile privacy, credential disclosure controls, disclosure history, and
//! per-credential stop-future-sharing enforcement.
//!
//! Standalone `SettingKey` definitions live in [`settings`] so the shared
//! settings track can register them in `settings::registry`. All enforcement
//! reads and writes the active profile's `app_settings` table directly via
//! [`SettingsStore`], preserving existing credentials and prior disclosure
//! history whenever sharing is paused or stopped.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::CredentialError;
use crate::domain::profile::ProfilePayload;
use crate::settings::{
    registry::{JsonSetting, Scope, SettingKey},
    SettingsStore,
};

/// Maximum number of disclosure history entries retained per profile.
pub const MAX_HISTORY_ENTRIES: usize = 200;

/// Standalone Track 11 profile privacy & credential disclosure setting keys
/// for shared registry integration.
pub mod settings {
    use super::{JsonSetting, Scope, SettingKey};

    pub const PRIVACY_PROFILE_DISCOVERABLE: SettingKey<bool> = SettingKey {
        key: "privacy.profile_discoverable",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Allow public profile publishing",
        description: "Allow publishing your public profile to the network. Turning this off stops future public snapshots while preserving existing records.",
        default: || true,
    };

    pub const PRIVACY_PROFILE_SHOW_BIO: SettingKey<bool> = SettingKey {
        key: "privacy.profile_show_bio",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Include bio in published profile",
        description: "Include your profile bio when publishing your public profile.",
        default: || true,
    };

    pub const PRIVACY_PROFILE_SHOW_AVATAR: SettingKey<bool> = SettingKey {
        key: "privacy.profile_show_avatar",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Include avatar in published profile",
        description: "Include your profile avatar when publishing your public profile.",
        default: || true,
    };

    pub const PRIVACY_CREDENTIAL_SHARING_ENABLED: SettingKey<bool> = SettingKey {
        key: "privacy.credential_sharing_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Allow future credential sharing",
        description: "Allow creating new credential share files, links, and selective presentations. Turning this off stops future sharing while preserving existing credentials and disclosure history.",
        default: || true,
    };

    pub const PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED: SettingKey<bool> = SettingKey {
        key: "privacy.credential_share_links_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Allow credential share links",
        description: "Allow generating verification links when sharing a credential. When off, only local share files are offered.",
        default: || true,
    };

    pub const PRIVACY_CREDENTIAL_SELECTIVE_ONLY: SettingKey<bool> = SettingKey {
        key: "privacy.credential_selective_only",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Require selective disclosure",
        description: "Block full credential bundle shares and require redacted selective-disclosure presentations instead.",
        default: || false,
    };

    /// Array of credential IDs for which future sharing has been stopped while
    /// preserving the credential itself and prior disclosure history.
    pub const PRIVACY_CREDENTIAL_STOPPED_IDS: SettingKey<JsonSetting> = SettingKey {
        key: "privacy.credential_stopped_ids",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Credentials with future sharing stopped",
        description:
            "Credential identifiers blocked from future sharing while preserving existing records.",
        default: || JsonSetting(serde_json::json!([])),
    };

    /// Append-only history of credential disclosures made from this profile.
    /// Device-scoped so local audit history is excluded from cross-device sync
    /// and backup replication.
    pub const PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY: SettingKey<JsonSetting> = SettingKey {
        key: "privacy.credential_disclosure_history",
        scope: Scope::Device,
        allowed_values: None,
        category: "Privacy",
        label: "Credential disclosure history",
        description:
            "Record of credential shares and selective presentations created from this profile.",
        default: || JsonSetting(serde_json::json!([])),
    };
}

/// How a credential was disclosed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisclosureKind {
    ShareFile,
    ShareLink,
    SelectivePresentation,
}

/// One recorded disclosure event in the profile's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisclosureHistoryEntry {
    pub id: String,
    pub credential_id: String,
    pub kind: DisclosureKind,
    pub audience: Option<String>,
    pub revealed_fields: Vec<String>,
    pub shared_at: String,
}

/// Return all credential IDs currently blocked from future sharing.
pub fn list_stopped_ids(conn: &Connection) -> Vec<String> {
    let raw = SettingsStore::get(conn, settings::PRIVACY_CREDENTIAL_STOPPED_IDS);
    serde_json::from_value::<Vec<String>>(raw.0).unwrap_or_default()
}

/// Return the profile's recorded credential disclosure history (newest first).
pub fn list_history(conn: &Connection) -> Vec<DisclosureHistoryEntry> {
    let raw = SettingsStore::get(conn, settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY);
    serde_json::from_value::<Vec<DisclosureHistoryEntry>>(raw.0).unwrap_or_default()
}

/// Stop future sharing for `credential_id` while preserving the credential and
/// all prior disclosure history records.
pub fn stop_future_sharing(conn: &Connection, credential_id: &str) -> Result<(), CredentialError> {
    let mut ids = list_stopped_ids(conn);
    if !ids.iter().any(|id| id == credential_id) {
        ids.push(credential_id.to_string());
        let json = serde_json::to_value(&ids)?;
        SettingsStore::set(
            conn,
            settings::PRIVACY_CREDENTIAL_STOPPED_IDS,
            JsonSetting(json),
        )
        .map_err(|e| CredentialError::Profile(e.to_string()))?;
    }
    Ok(())
}

/// Re-enable future sharing for `credential_id`.
pub fn resume_future_sharing(
    conn: &Connection,
    credential_id: &str,
) -> Result<(), CredentialError> {
    let mut ids = list_stopped_ids(conn);
    let before = ids.len();
    ids.retain(|id| id != credential_id);
    if ids.len() != before {
        let json = serde_json::to_value(&ids)?;
        SettingsStore::set(
            conn,
            settings::PRIVACY_CREDENTIAL_STOPPED_IDS,
            JsonSetting(json),
        )
        .map_err(|e| CredentialError::Profile(e.to_string()))?;
    }
    Ok(())
}

/// Enforce disclosure rules before creating a full credential share (link/file).
pub fn ensure_can_share_full(
    conn: &Connection,
    credential_id: &str,
) -> Result<(), CredentialError> {
    let sharing_enabled =
        SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_SHARING_ENABLED)
            .map_err(|e| CredentialError::Profile(e.to_string()))?;
    if !sharing_enabled {
        return Err(CredentialError::SharingDisabled);
    }
    let selective_only = SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_SELECTIVE_ONLY)
        .map_err(|e| CredentialError::Profile(e.to_string()))?;
    if selective_only {
        return Err(CredentialError::SelectiveDisclosureRequired);
    }
    if list_stopped_ids(conn).iter().any(|id| id == credential_id) {
        return Err(CredentialError::CredentialSharingStopped(
            credential_id.to_string(),
        ));
    }
    Ok(())
}

/// Enforce disclosure rules before creating a selective-disclosure presentation.
pub fn ensure_can_present_selective(
    conn: &Connection,
    credential_ids: &[String],
) -> Result<(), CredentialError> {
    let sharing_enabled =
        SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_SHARING_ENABLED)
            .map_err(|e| CredentialError::Profile(e.to_string()))?;
    if !sharing_enabled {
        return Err(CredentialError::SharingDisabled);
    }
    let stopped = list_stopped_ids(conn);
    for credential_id in credential_ids {
        if stopped.iter().any(|id| id == credential_id) {
            return Err(CredentialError::CredentialSharingStopped(
                credential_id.clone(),
            ));
        }
    }
    Ok(())
}

/// Whether share links are allowed (fail-closed if unreadable).
pub fn share_links_allowed(conn: &Connection) -> bool {
    SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED).unwrap_or(false)
}

/// Append a disclosure entry to the profile's history (newest first, capped at
/// [`MAX_HISTORY_ENTRIES`]).
pub fn record_disclosure(
    conn: &Connection,
    credential_id: &str,
    kind: DisclosureKind,
    audience: Option<String>,
    revealed_fields: Vec<String>,
    shared_at: &str,
) -> Result<DisclosureHistoryEntry, CredentialError> {
    let entry = DisclosureHistoryEntry {
        id: Uuid::new_v4().to_string(),
        credential_id: credential_id.to_string(),
        kind,
        audience,
        revealed_fields,
        shared_at: shared_at.to_string(),
    };
    let mut history = list_history(conn);
    history.insert(0, entry.clone());
    history.truncate(MAX_HISTORY_ENTRIES);
    let json = serde_json::to_value(&history)?;
    SettingsStore::set(
        conn,
        settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY,
        JsonSetting(json),
    )
    .map_err(|e| CredentialError::Profile(e.to_string()))?;
    Ok(entry)
}

/// Apply profile privacy preferences to a `ProfilePayload` before signing and
/// publishing. Refuses publication if `privacy.profile_discoverable` is off,
/// and strips bio / avatar when their toggles are off.
pub fn apply_profile_privacy(
    conn: &Connection,
    payload: &mut ProfilePayload,
) -> Result<(), String> {
    let discoverable = SettingsStore::try_get(conn, &settings::PRIVACY_PROFILE_DISCOVERABLE)
        .map_err(|e| e.to_string())?;
    if !discoverable {
        return Err(
            "public profile publishing is paused in privacy settings; existing records are preserved"
                .into(),
        );
    }
    let show_bio = SettingsStore::try_get(conn, &settings::PRIVACY_PROFILE_SHOW_BIO)
        .map_err(|e| e.to_string())?;
    if !show_bio {
        payload.bio = None;
    }
    let show_avatar = SettingsStore::try_get(conn, &settings::PRIVACY_PROFILE_SHOW_AVATAR)
        .map_err(|e| e.to_string())?;
    if !show_avatar {
        payload.avatar_hash = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fixtures::{sample_request, setup, NOW};
    use crate::credentials::{self, share, store};

    #[test]
    fn stop_future_sharing_blocks_new_shares_and_preserves_credential_and_history() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        // First share succeeds and records history (device-scoped, excluded from sync).
        assert_eq!(
            settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY.scope,
            Scope::Device
        );
        let first = share::share(
            db.conn(),
            cid,
            &key,
            NOW,
            Some("https://verify.example/check"),
            None,
        )
        .unwrap();
        assert!(first.link.is_some());
        let history = list_history(db.conn());
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].credential_id, cid);
        assert_eq!(history[0].kind, DisclosureKind::ShareLink);

        // Stop future sharing for this credential.
        stop_future_sharing(db.conn(), cid).unwrap();
        let err = share::share(db.conn(), cid, &key, NOW, None, None).unwrap_err();
        assert!(matches!(err, CredentialError::CredentialSharingStopped(_)));

        // Credential record and prior disclosure history are preserved.
        assert!(store::get(db.conn(), cid).unwrap().is_some());
        assert_eq!(list_history(db.conn()).len(), 1);

        // Resuming allows future sharing again.
        resume_future_sharing(db.conn(), cid).unwrap();
        let resumed = share::share(db.conn(), cid, &key, NOW, None, None).unwrap();
        assert!(resumed.link.is_none());
        assert_eq!(list_history(db.conn()).len(), 2);
    }

    #[test]
    fn master_sharing_off_and_selective_only_and_links_off_are_enforced() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        // Share links disabled -> file still succeeds, link is withheld.
        SettingsStore::set(
            db.conn(),
            settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED,
            false,
        )
        .unwrap();
        let file_only = share::share(
            db.conn(),
            cid,
            &key,
            NOW,
            Some("https://verify.example/check"),
            None,
        )
        .unwrap();
        assert!(file_only.link.is_none());
        assert_eq!(list_history(db.conn())[0].kind, DisclosureKind::ShareFile);

        // Selective-only blocks full bundle share but allows selective presentation check.
        SettingsStore::set(db.conn(), settings::PRIVACY_CREDENTIAL_SELECTIVE_ONLY, true).unwrap();
        assert!(matches!(
            share::share(db.conn(), cid, &key, NOW, None, None),
            Err(CredentialError::SelectiveDisclosureRequired)
        ));
        assert!(ensure_can_present_selective(db.conn(), &[cid.to_string()]).is_ok());

        // Master sharing switch off blocks both full and selective sharing while preserving records.
        SettingsStore::set(
            db.conn(),
            settings::PRIVACY_CREDENTIAL_SHARING_ENABLED,
            false,
        )
        .unwrap();
        assert!(matches!(
            share::share(db.conn(), cid, &key, NOW, None, None),
            Err(CredentialError::SharingDisabled)
        ));
        assert!(matches!(
            ensure_can_present_selective(db.conn(), &[cid.to_string()]),
            Err(CredentialError::SharingDisabled)
        ));
        assert!(store::get(db.conn(), cid).unwrap().is_some());
        assert_eq!(list_history(db.conn()).len(), 1);
    }

    #[test]
    fn profile_privacy_controls_discovery_bio_and_avatar() {
        let (db, _, _, _) = setup();
        let mut payload = ProfilePayload {
            version: 1,
            stake_address: "stake_test1".into(),
            name: Some("Ada".into()),
            bio: Some("Learner".into()),
            avatar_hash: Some("hash123".into()),
            created_at: 1,
            updated_at: 2,
        };

        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_SHOW_BIO, false).unwrap();
        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_SHOW_AVATAR, false).unwrap();
        apply_profile_privacy(db.conn(), &mut payload).unwrap();
        assert_eq!(payload.bio, None);
        assert_eq!(payload.avatar_hash, None);
        assert_eq!(payload.name.as_deref(), Some("Ada"));

        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_DISCOVERABLE, false).unwrap();
        assert!(apply_profile_privacy(db.conn(), &mut payload).is_err());
    }
}
