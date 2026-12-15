// SPDX-License-Identifier: AGPL-3.0-or-later
//! Profile privacy, credential disclosure controls, disclosure history, and
//! per-credential stop-future-sharing enforcement.
//!
//! Standalone `SettingKey` definitions live in [`settings`] so the shared
//! settings track can register them in `settings::registry`. All enforcement
//! reads and writes the active profile's `app_settings` table directly via
//! [`SettingsStore`], preserving existing credentials and prior disclosure
//! history whenever sharing is paused or stopped.
//!
//! Defaults are private-by-default: profile publishing, bio/avatar inclusion,
//! and public credential share links are all `false` until the learner
//! explicitly opts in. Unreadable or malformed restriction/history rows fail
//! closed and are never silently overwritten.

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
        description: "Allow publishing your public profile to the network. Off by default; turning this off stops future public snapshots while preserving existing records.",
        default: || false,
    };

    pub const PRIVACY_PROFILE_SHOW_BIO: SettingKey<bool> = SettingKey {
        key: "privacy.profile_show_bio",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Include bio in published profile",
        description:
            "Include your profile bio when publishing your public profile. Off by default.",
        default: || false,
    };

    pub const PRIVACY_PROFILE_SHOW_AVATAR: SettingKey<bool> = SettingKey {
        key: "privacy.profile_show_avatar",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Include avatar in published profile",
        description:
            "Include your profile avatar when publishing your public profile. Off by default.",
        default: || false,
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
        description: "Allow generating verification links when sharing a credential. Off by default; when off, only local share files are offered.",
        default: || false,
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

/// How a credential disclosure was delivered (or, for legacy records, prepared).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisclosureKind {
    /// Confirmed clipboard copy of a credential share link.
    ShareLinkCopied,
    /// Credential share file export/download initiated.
    ShareFileExported,
    /// Credential handed off to the platform share sheet.
    ShareSheetHandoff,
    /// Confirmed clipboard copy of a selective-disclosure presentation.
    SelectivePresentationCopied,
    /// Legacy record written at share-file preparation time before delivery tracking.
    ShareFile,
    /// Legacy record written at share-link preparation time before delivery tracking.
    ShareLink,
    /// Legacy record written at presentation preparation time before delivery tracking.
    SelectivePresentation,
}

impl DisclosureKind {
    /// Legacy kinds were recorded at preparation/preview time before actual
    /// delivery channels were tracked separately.
    pub const fn is_legacy(self) -> bool {
        matches!(
            self,
            Self::ShareFile | Self::ShareLink | Self::SelectivePresentation
        )
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ShareLinkCopied => "share_link_copied",
            Self::ShareFileExported => "share_file_exported",
            Self::ShareSheetHandoff => "share_sheet_handoff",
            Self::SelectivePresentationCopied => "selective_presentation_copied",
            Self::ShareFile => "share_file",
            Self::ShareLink => "share_link",
            Self::SelectivePresentation => "selective_presentation",
        }
    }
}

/// Request to verify whether a specific credential delivery action is currently
/// allowed under the active profile's privacy restrictions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckDisclosureRequest {
    pub credential_ids: Vec<String>,
    pub kind: DisclosureKind,
    /// True when a share-sheet handoff includes a verification link.
    #[serde(default)]
    pub includes_link: bool,
}

/// Request to record a confirmed credential delivery action in the active
/// profile's disclosure history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordDisclosureRequest {
    pub credential_ids: Vec<String>,
    pub kind: DisclosureKind,
    #[serde(default)]
    pub audience: Option<String>,
    #[serde(default)]
    pub revealed_fields: Vec<String>,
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
/// Fail-closed: returns an error if the stored setting is unreadable or
/// malformed rather than defaulting to an empty restriction list.
pub fn list_stopped_ids(conn: &Connection) -> Result<Vec<String>, CredentialError> {
    let raw = SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_STOPPED_IDS)
        .map_err(|e| CredentialError::Profile(format!("stopped sharing list unreadable: {e}")))?;
    serde_json::from_value::<Vec<String>>(raw.0)
        .map_err(|e| CredentialError::Profile(format!("stopped sharing list malformed: {e}")))
}

/// Return the profile's recorded credential disclosure history (newest first).
/// Fail-closed: returns an error if the stored history is unreadable or
/// malformed so callers never silently overwrite existing records.
pub fn list_history(conn: &Connection) -> Result<Vec<DisclosureHistoryEntry>, CredentialError> {
    let raw = SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY)
        .map_err(|e| CredentialError::Profile(format!("disclosure history unreadable: {e}")))?;
    serde_json::from_value::<Vec<DisclosureHistoryEntry>>(raw.0)
        .map_err(|e| CredentialError::Profile(format!("disclosure history malformed: {e}")))
}

/// Stop future sharing for `credential_id` while preserving the credential and
/// all prior disclosure history records. Refuses to mutate if existing
/// restrictions cannot be read.
pub fn stop_future_sharing(conn: &Connection, credential_id: &str) -> Result<(), CredentialError> {
    let mut ids = list_stopped_ids(conn)?;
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

/// Re-enable future sharing for `credential_id`. Refuses to mutate if existing
/// restrictions cannot be read.
pub fn resume_future_sharing(
    conn: &Connection,
    credential_id: &str,
) -> Result<(), CredentialError> {
    let mut ids = list_stopped_ids(conn)?;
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
    if list_stopped_ids(conn)?.iter().any(|id| id == credential_id) {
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
    let stopped = list_stopped_ids(conn)?;
    for credential_id in credential_ids {
        if stopped.iter().any(|id| id == credential_id) {
            return Err(CredentialError::CredentialSharingStopped(
                credential_id.clone(),
            ));
        }
    }
    Ok(())
}

/// Whether share links are allowed (fail-closed on unreadable setting).
pub fn share_links_allowed(conn: &Connection) -> Result<bool, CredentialError> {
    SettingsStore::try_get(conn, &settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED)
        .map_err(|e| CredentialError::Profile(e.to_string()))
}

/// Enforce the active profile's latest privacy restrictions right before a
/// delivery action (copy, file export/download, share-sheet handoff) runs.
pub fn ensure_can_deliver(
    conn: &Connection,
    req: &CheckDisclosureRequest,
) -> Result<(), CredentialError> {
    if req.kind.is_legacy() {
        return Err(CredentialError::LegacyDisclosureKind(
            req.kind.as_str().to_string(),
        ));
    }
    if req.credential_ids.is_empty() {
        return Err(CredentialError::EmptyDisclosureCredentials);
    }
    match req.kind {
        DisclosureKind::ShareLinkCopied => {
            for cid in &req.credential_ids {
                ensure_can_share_full(conn, cid)?;
            }
            if !share_links_allowed(conn)? {
                return Err(CredentialError::ShareLinksDisabled);
            }
        }
        DisclosureKind::ShareFileExported => {
            for cid in &req.credential_ids {
                ensure_can_share_full(conn, cid)?;
            }
        }
        DisclosureKind::ShareSheetHandoff => {
            for cid in &req.credential_ids {
                ensure_can_share_full(conn, cid)?;
            }
            if req.includes_link && !share_links_allowed(conn)? {
                return Err(CredentialError::ShareLinksDisabled);
            }
        }
        DisclosureKind::SelectivePresentationCopied => {
            ensure_can_present_selective(conn, &req.credential_ids)?;
        }
        DisclosureKind::ShareFile
        | DisclosureKind::ShareLink
        | DisclosureKind::SelectivePresentation => {
            return Err(CredentialError::LegacyDisclosureKind(
                req.kind.as_str().to_string(),
            ));
        }
    }
    Ok(())
}

/// Append a disclosure entry to the profile's history (newest first, capped at
/// [`MAX_HISTORY_ENTRIES`]). Refuses to overwrite if the existing history row
/// is unreadable or malformed.
pub fn record_disclosure(
    conn: &Connection,
    credential_id: &str,
    kind: DisclosureKind,
    audience: Option<String>,
    revealed_fields: Vec<String>,
    shared_at: &str,
) -> Result<DisclosureHistoryEntry, CredentialError> {
    let mut history = list_history(conn)?;
    let entry = DisclosureHistoryEntry {
        id: Uuid::new_v4().to_string(),
        credential_id: credential_id.to_string(),
        kind,
        audience,
        revealed_fields,
        shared_at: shared_at.to_string(),
    };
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

/// Record a confirmed delivery action for one or more stored credentials in
/// the active profile's disclosure history. Rejects legacy preparation kinds,
/// empty credential lists, unknown credentials, and corrupt history rows
/// without overwriting existing records or storing sensitive payloads.
pub fn record_confirmed_disclosure(
    conn: &Connection,
    req: &RecordDisclosureRequest,
    shared_at: &str,
) -> Result<Vec<DisclosureHistoryEntry>, CredentialError> {
    if req.kind.is_legacy() {
        return Err(CredentialError::LegacyDisclosureKind(
            req.kind.as_str().to_string(),
        ));
    }
    if req.credential_ids.is_empty() {
        return Err(CredentialError::EmptyDisclosureCredentials);
    }
    for cid in &req.credential_ids {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM credentials WHERE id = ?1)",
                [cid],
                |r| r.get(0),
            )
            .map_err(CredentialError::Database)?;
        if !exists {
            return Err(CredentialError::NotFound(cid.clone()));
        }
    }
    let mut history = list_history(conn)?;
    let mut added = Vec::with_capacity(req.credential_ids.len());
    for cid in &req.credential_ids {
        let entry = DisclosureHistoryEntry {
            id: Uuid::new_v4().to_string(),
            credential_id: cid.clone(),
            kind: req.kind,
            audience: req.audience.clone(),
            revealed_fields: req.revealed_fields.clone(),
            shared_at: shared_at.to_string(),
        };
        history.insert(0, entry.clone());
        added.push(entry);
    }
    history.truncate(MAX_HISTORY_ENTRIES);
    let json = serde_json::to_value(&history)?;
    SettingsStore::set(
        conn,
        settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY,
        JsonSetting(json),
    )
    .map_err(|e| CredentialError::Profile(e.to_string()))?;
    Ok(added)
}

/// Apply profile privacy preferences to a `ProfilePayload` before signing and
/// publishing. Refuses publication unless `privacy.profile_discoverable` is
/// explicitly enabled, and omits bio / avatar unless explicitly opted in.
pub fn apply_profile_privacy(
    conn: &Connection,
    payload: &mut ProfilePayload,
) -> Result<(), String> {
    let discoverable = SettingsStore::try_get(conn, &settings::PRIVACY_PROFILE_DISCOVERABLE)
        .map_err(|e| e.to_string())?;
    if !discoverable {
        return Err(
            "public profile publishing is off in privacy settings; opt in to publish".into(),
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

    fn sample_payload() -> ProfilePayload {
        ProfilePayload {
            version: 1,
            stake_address: "stake_test1".into(),
            name: Some("Ada".into()),
            bio: Some("Learner".into()),
            avatar_hash: Some("hash123".into()),
            created_at: 1,
            updated_at: 2,
        }
    }

    #[test]
    fn new_profile_defaults_are_private_and_require_explicit_opt_in() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        // Profile publishing is private by default.
        let mut payload = sample_payload();
        assert!(apply_profile_privacy(db.conn(), &mut payload).is_err());

        // Opting into discoverable alone still omits bio and avatar by default.
        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_DISCOVERABLE, true).unwrap();
        let mut payload = sample_payload();
        apply_profile_privacy(db.conn(), &mut payload).unwrap();
        assert_eq!(payload.name.as_deref(), Some("Ada"));
        assert_eq!(payload.bio, None);
        assert_eq!(payload.avatar_hash, None);

        // Explicit opt-in includes bio and avatar.
        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_SHOW_BIO, true).unwrap();
        SettingsStore::set(db.conn(), settings::PRIVACY_PROFILE_SHOW_AVATAR, true).unwrap();
        let mut payload = sample_payload();
        apply_profile_privacy(db.conn(), &mut payload).unwrap();
        assert_eq!(payload.bio.as_deref(), Some("Learner"));
        assert_eq!(payload.avatar_hash.as_deref(), Some("hash123"));

        // Credential sharing defaults to no public link disclosure until opted in,
        // and preparing a preview never records a delivery in disclosure history.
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
        assert!(list_history(db.conn()).unwrap().is_empty());

        // Pre-delivery checks enforce link opt-in while allowing file export.
        assert!(matches!(
            ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind: DisclosureKind::ShareLinkCopied,
                    includes_link: false,
                },
            ),
            Err(CredentialError::ShareLinksDisabled)
        ));
        assert!(ensure_can_deliver(
            db.conn(),
            &CheckDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareFileExported,
                includes_link: false,
            },
        )
        .is_ok());
        record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareFileExported,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .unwrap();
        let history = list_history(db.conn()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].kind, DisclosureKind::ShareFileExported);
    }

    #[test]
    fn stop_future_sharing_blocks_new_shares_and_preserves_credential_and_history() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        // Explicit opt-in for share links.
        SettingsStore::set(
            db.conn(),
            settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED,
            true,
        )
        .unwrap();

        // Preparing a share succeeds without recording history (device-scoped, excluded from sync).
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
        assert!(list_history(db.conn()).unwrap().is_empty());

        // Confirming link copy records history.
        record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareLinkCopied,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .unwrap();
        let history = list_history(db.conn()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].credential_id, cid);
        assert_eq!(history[0].kind, DisclosureKind::ShareLinkCopied);

        // Stop future sharing for this credential: blocks both preparation and pre-delivery checks.
        stop_future_sharing(db.conn(), cid).unwrap();
        let err = share::share(db.conn(), cid, &key, NOW, None, None).unwrap_err();
        assert!(matches!(err, CredentialError::CredentialSharingStopped(_)));
        for kind in [
            DisclosureKind::ShareLinkCopied,
            DisclosureKind::ShareFileExported,
            DisclosureKind::ShareSheetHandoff,
            DisclosureKind::SelectivePresentationCopied,
        ] {
            let deliver_err = ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind,
                    includes_link: false,
                },
            )
            .unwrap_err();
            assert!(matches!(
                deliver_err,
                CredentialError::CredentialSharingStopped(_)
            ));
        }

        // Credential record and prior disclosure history are preserved.
        assert!(store::get(db.conn(), cid).unwrap().is_some());
        assert_eq!(list_history(db.conn()).unwrap().len(), 1);

        // Resuming allows future sharing and confirmed recording again.
        resume_future_sharing(db.conn(), cid).unwrap();
        let resumed = share::share(db.conn(), cid, &key, NOW, None, None).unwrap();
        assert!(resumed.link.is_none());
        assert_eq!(list_history(db.conn()).unwrap().len(), 1);
        record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareFileExported,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .unwrap();
        assert_eq!(list_history(db.conn()).unwrap().len(), 2);
    }

    #[test]
    fn master_sharing_off_and_selective_only_and_links_off_are_enforced() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        // Share links off by default -> file preview succeeds, link is withheld, no history yet.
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
        assert!(list_history(db.conn()).unwrap().is_empty());

        // Share-sheet handoff with a link is blocked when share links are disabled,
        // while file-only share-sheet handoff is allowed.
        assert!(matches!(
            ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind: DisclosureKind::ShareSheetHandoff,
                    includes_link: true,
                },
            ),
            Err(CredentialError::ShareLinksDisabled)
        ));
        assert!(ensure_can_deliver(
            db.conn(),
            &CheckDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareSheetHandoff,
                includes_link: false,
            },
        )
        .is_ok());

        record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareFileExported,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .unwrap();

        // Selective-only blocks full bundle share & delivery checks but allows selective presentation.
        SettingsStore::set(db.conn(), settings::PRIVACY_CREDENTIAL_SELECTIVE_ONLY, true).unwrap();
        assert!(matches!(
            share::share(db.conn(), cid, &key, NOW, None, None),
            Err(CredentialError::SelectiveDisclosureRequired)
        ));
        for kind in [
            DisclosureKind::ShareLinkCopied,
            DisclosureKind::ShareFileExported,
            DisclosureKind::ShareSheetHandoff,
        ] {
            assert!(matches!(
                ensure_can_deliver(
                    db.conn(),
                    &CheckDisclosureRequest {
                        credential_ids: vec![cid.to_string()],
                        kind,
                        includes_link: false,
                    },
                ),
                Err(CredentialError::SelectiveDisclosureRequired)
            ));
        }
        assert!(ensure_can_deliver(
            db.conn(),
            &CheckDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::SelectivePresentationCopied,
                includes_link: false,
            },
        )
        .is_ok());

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
            ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind: DisclosureKind::SelectivePresentationCopied,
                    includes_link: false,
                },
            ),
            Err(CredentialError::SharingDisabled)
        ));
        assert!(store::get(db.conn(), cid).unwrap().is_some());
        assert_eq!(list_history(db.conn()).unwrap().len(), 1);
    }

    #[test]
    fn confirmed_delivery_channels_record_distinct_kinds_and_reject_legacy_or_unknown() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        for legacy in [
            DisclosureKind::ShareFile,
            DisclosureKind::ShareLink,
            DisclosureKind::SelectivePresentation,
        ] {
            assert!(matches!(
                ensure_can_deliver(
                    db.conn(),
                    &CheckDisclosureRequest {
                        credential_ids: vec![cid.to_string()],
                        kind: legacy,
                        includes_link: false,
                    },
                ),
                Err(CredentialError::LegacyDisclosureKind(_))
            ));
            assert!(matches!(
                record_confirmed_disclosure(
                    db.conn(),
                    &RecordDisclosureRequest {
                        credential_ids: vec![cid.to_string()],
                        kind: legacy,
                        audience: None,
                        revealed_fields: Vec::new(),
                    },
                    NOW,
                ),
                Err(CredentialError::LegacyDisclosureKind(_))
            ));
        }

        // Empty credential_ids and unknown credentials (e.g. another profile) are rejected.
        assert!(matches!(
            ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: Vec::new(),
                    kind: DisclosureKind::ShareFileExported,
                    includes_link: false,
                },
            ),
            Err(CredentialError::EmptyDisclosureCredentials)
        ));
        assert!(matches!(
            record_confirmed_disclosure(
                db.conn(),
                &RecordDisclosureRequest {
                    credential_ids: vec!["urn:uuid:other-profile-cred".into()],
                    kind: DisclosureKind::ShareFileExported,
                    audience: None,
                    revealed_fields: Vec::new(),
                },
                NOW,
            ),
            Err(CredentialError::NotFound(_))
        ));
        assert!(list_history(db.conn()).unwrap().is_empty());

        // Each distinct confirmed channel is recorded accurately.
        for (kind, audience, revealed) in [
            (DisclosureKind::ShareLinkCopied, None, vec![]),
            (DisclosureKind::ShareFileExported, None, vec![]),
            (DisclosureKind::ShareSheetHandoff, None, vec![]),
            (
                DisclosureKind::SelectivePresentationCopied,
                Some("did:web:verifier.example".to_string()),
                vec!["credentialSubject.level".to_string()],
            ),
        ] {
            record_confirmed_disclosure(
                db.conn(),
                &RecordDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind,
                    audience,
                    revealed_fields: revealed,
                },
                NOW,
            )
            .unwrap();
        }

        let history = list_history(db.conn()).unwrap();
        let kinds: Vec<DisclosureKind> = history.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                DisclosureKind::SelectivePresentationCopied,
                DisclosureKind::ShareSheetHandoff,
                DisclosureKind::ShareFileExported,
                DisclosureKind::ShareLinkCopied,
            ]
        );
        assert_eq!(
            history[0].audience.as_deref(),
            Some("did:web:verifier.example")
        );
        assert_eq!(history[0].revealed_fields, vec!["credentialSubject.level"]);
    }

    #[test]
    fn legacy_disclosure_history_entries_coexist_with_confirmed_entries() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        let legacy_json = serde_json::json!([
            {
                "id": "legacy-1",
                "credential_id": cid,
                "kind": "share_file",
                "audience": null,
                "revealed_fields": [],
                "shared_at": NOW
            },
            {
                "id": "legacy-2",
                "credential_id": cid,
                "kind": "share_link",
                "audience": null,
                "revealed_fields": [],
                "shared_at": NOW
            },
            {
                "id": "legacy-3",
                "credential_id": cid,
                "kind": "selective_presentation",
                "audience": "did:web:old.example",
                "revealed_fields": ["credentialSubject.level"],
                "shared_at": NOW
            }
        ]);
        SettingsStore::set(
            db.conn(),
            settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY,
            JsonSetting(legacy_json),
        )
        .unwrap();

        let before = list_history(db.conn()).unwrap();
        assert_eq!(before.len(), 3);
        assert!(before.iter().all(|e| e.kind.is_legacy()));

        record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareLinkCopied,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .unwrap();

        let after = list_history(db.conn()).unwrap();
        assert_eq!(after.len(), 4);
        assert_eq!(after[0].kind, DisclosureKind::ShareLinkCopied);
        assert!(!after[0].kind.is_legacy());
        assert!(after[1..].iter().all(|e| e.kind.is_legacy()));
    }

    #[test]
    fn corrupt_stopped_ids_refuses_sharing_and_mutations_without_overwriting() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        for bad_raw in ["not-json", r#"{"wrong":"shape"}"#] {
            db.conn()
                .execute(
                    "INSERT INTO app_settings (key, value, scope, updated_at)
                     VALUES (?1, ?2, 'sync', datetime('now'))
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    rusqlite::params![settings::PRIVACY_CREDENTIAL_STOPPED_IDS.key, bad_raw],
                )
                .unwrap();

            assert!(list_stopped_ids(db.conn()).is_err());
            assert!(ensure_can_share_full(db.conn(), cid).is_err());
            assert!(ensure_can_present_selective(db.conn(), &[cid.to_string()]).is_err());
            assert!(ensure_can_deliver(
                db.conn(),
                &CheckDisclosureRequest {
                    credential_ids: vec![cid.to_string()],
                    kind: DisclosureKind::ShareFileExported,
                    includes_link: false,
                },
            )
            .is_err());
            assert!(share::share(db.conn(), cid, &key, NOW, None, None).is_err());
            assert!(stop_future_sharing(db.conn(), cid).is_err());
            assert!(resume_future_sharing(db.conn(), cid).is_err());

            let stored: String = db
                .conn()
                .query_row(
                    "SELECT value FROM app_settings WHERE key = ?1",
                    [settings::PRIVACY_CREDENTIAL_STOPPED_IDS.key],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(stored, bad_raw, "corrupt row must not be overwritten");
        }
    }

    #[test]
    fn corrupt_disclosure_history_refuses_silent_overwrite_and_preserves_raw_record() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let cid = vc.id.as_deref().unwrap();

        let bad_raw = r#"{"corrupt":true}"#;
        db.conn()
            .execute(
                "INSERT INTO app_settings (key, value, scope, updated_at)
                 VALUES (?1, ?2, 'device', datetime('now'))
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                rusqlite::params![settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY.key, bad_raw],
            )
            .unwrap();

        assert!(list_history(db.conn()).is_err());
        assert!(record_disclosure(
            db.conn(),
            cid,
            DisclosureKind::ShareFileExported,
            None,
            Vec::new(),
            NOW
        )
        .is_err());
        assert!(record_confirmed_disclosure(
            db.conn(),
            &RecordDisclosureRequest {
                credential_ids: vec![cid.to_string()],
                kind: DisclosureKind::ShareFileExported,
                audience: None,
                revealed_fields: Vec::new(),
            },
            NOW,
        )
        .is_err());

        let stored: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                [settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY.key],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, bad_raw, "corrupt history must not be overwritten");
    }
}
