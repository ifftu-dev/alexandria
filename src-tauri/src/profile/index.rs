//! Public sidecar `profiles_index.json` — read by the picker before any
//! vault is unlocked. Only safe-to-disclose fields live here.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::manager::ProfileId;

/// Current schema version. Bump when adding non-backward-compatible fields.
pub const INDEX_VERSION: u32 = 2;

/// Filename of the public sidecar.
pub const INDEX_FILENAME: &str = "profiles_index.json";

/// Avatar representation. Kept small + serializable to keep the index lean.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Avatar {
    /// Procedural Prismatic Folio artwork generated from a CSPRNG hex seed.
    /// Default for newly-created profiles.
    Folio { seed: String },
    /// A single emoji character (e.g. "🦊").
    Emoji(String),
    /// Reference to a local image at `<profile_dir>/avatar.png`. The string
    /// is a content hash (blake3-hex) so picker can invalidate cache when
    /// the file changes; the bytes themselves are not in the index.
    Image { hash: String },
    /// Deterministic identicon derived from the profile id. No bytes stored.
    Identicon,
}

impl Avatar {
    /// Generate a fresh CSPRNG seed for a procedural Prismatic Folio avatar.
    pub fn random_folio() -> Self {
        let hex = uuid::Uuid::new_v4().simple().to_string();
        Avatar::Folio {
            seed: format!("ax-{}", &hex[..16]),
        }
    }
}

impl Default for Avatar {
    fn default() -> Self {
        Avatar::random_folio()
    }
}

#[derive(Debug, Copy, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManagementMode {
    #[default]
    SelfManaged,
    AdultManaged,
}

#[derive(Debug, Copy, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnlockMode {
    #[default]
    Password,
    AgeAppropriatePin,
    AdultAssisted,
}

/// Public summary of a single profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileSummary {
    pub id: ProfileId,
    #[serde(default)]
    pub management_mode: ManagementMode,
    #[serde(default)]
    pub unlock_mode: UnlockMode,
    #[serde(default)]
    pub local_child: bool,
    pub network_id: String,
    pub display_name: String,
    #[serde(default)]
    pub avatar: Avatar,
    /// Hex CSS color, e.g. "#7c3aed". Used as accent on the picker tile.
    #[serde(default = "default_color")]
    pub color: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub last_unlocked_at: Option<DateTime<Utc>>,
}

fn default_color() -> String {
    "#7c3aed".to_string()
}

/// Top-level sidecar contents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileIndex {
    pub version: u32,
    pub profiles: Vec<ProfileSummary>,
}

impl Default for ProfileIndex {
    fn default() -> Self {
        Self {
            version: INDEX_VERSION,
            profiles: Vec::new(),
        }
    }
}

#[derive(Error, Debug)]
pub enum IndexError {
    #[error("IO error reading profiles index: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid profiles index JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("profiles index version {found} is incompatible with required version {expected}")]
    IncompatibleVersion { found: u32, expected: u32 },
}

impl ProfileIndex {
    /// Load the index from `<app_data>/profiles_index.json`. Returns an
    /// empty index if the file does not exist.
    pub fn load(app_data_dir: &Path) -> Result<Self, IndexError> {
        let path = app_data_dir.join(INDEX_FILENAME);
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = std::fs::read(&path)?;
        let header: serde_json::Value = serde_json::from_slice(&bytes)?;
        let version = header
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                serde_json::Error::io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "profiles index is missing an integer version",
                ))
            })?;
        if version != INDEX_VERSION {
            return Err(IndexError::IncompatibleVersion {
                found: version,
                expected: INDEX_VERSION,
            });
        }
        serde_json::from_slice(&bytes).map_err(IndexError::Parse)
    }

    /// Atomically persist the index. Writes to a temp file then renames,
    /// so a crash mid-write cannot corrupt the existing index.
    pub fn save(&self, app_data_dir: &Path) -> Result<(), IndexError> {
        std::fs::create_dir_all(app_data_dir)?;
        let path = app_data_dir.join(INDEX_FILENAME);
        let tmp = app_data_dir.join(format!("{INDEX_FILENAME}.tmp"));

        let bytes = serde_json::to_vec_pretty(self)?;
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Find a profile by id.
    pub fn get(&self, id: &ProfileId) -> Option<&ProfileSummary> {
        self.profiles.iter().find(|p| &p.id == id)
    }

    /// Find a mutable reference by id.
    pub fn get_mut(&mut self, id: &ProfileId) -> Option<&mut ProfileSummary> {
        self.profiles.iter_mut().find(|p| &p.id == id)
    }

    /// Remove a profile entry. Returns the removed entry if it existed.
    pub fn remove(&mut self, id: &ProfileId) -> Option<ProfileSummary> {
        let pos = self.profiles.iter().position(|p| &p.id == id)?;
        Some(self.profiles.remove(pos))
    }

    /// Insert or update a profile entry.
    pub fn upsert(&mut self, summary: ProfileSummary) {
        if let Some(existing) = self.get_mut(&summary.id) {
            *existing = summary;
        } else {
            self.profiles.push(summary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::manager::ProfileId;
    use tempfile::TempDir;

    fn sample(id: ProfileId, name: &str) -> ProfileSummary {
        ProfileSummary {
            id,
            management_mode: ManagementMode::default(),
            unlock_mode: UnlockMode::default(),
            local_child: false,
            network_id: "preprod".to_string(),
            display_name: name.to_string(),
            avatar: Avatar::default(),
            color: default_color(),
            created_at: Utc::now(),
            last_unlocked_at: None,
        }
    }

    #[test]
    fn load_missing_index_returns_empty() {
        let tmp = TempDir::new().unwrap();
        let index = ProfileIndex::load(tmp.path()).unwrap();
        assert_eq!(index.version, INDEX_VERSION);
        assert!(index.profiles.is_empty());
    }

    #[test]
    fn existing_version_two_profiles_keep_their_password_unlock() {
        let tmp = TempDir::new().unwrap();
        let mut legacy = serde_json::to_value(sample(ProfileId::new(), "Original")).unwrap();
        legacy.as_object_mut().unwrap().remove("management_mode");
        legacy.as_object_mut().unwrap().remove("unlock_mode");
        legacy.as_object_mut().unwrap().remove("local_child");
        std::fs::write(
            tmp.path().join(INDEX_FILENAME),
            serde_json::json!({"version": 2, "profiles": [legacy]}).to_string(),
        )
        .unwrap();
        let loaded = ProfileIndex::load(tmp.path()).unwrap();
        let profile = serde_json::to_value(&loaded.profiles[0]).unwrap();
        assert_eq!(profile["management_mode"], "self_managed");
        assert_eq!(profile["unlock_mode"], "password");
    }

    #[test]
    fn save_then_load_round_trip() {
        let tmp = TempDir::new().unwrap();
        let id = ProfileId::new();
        let mut index = ProfileIndex::default();
        index.upsert(sample(id.clone(), "Pratyush"));
        index.save(tmp.path()).unwrap();

        let loaded = ProfileIndex::load(tmp.path()).unwrap();
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].display_name, "Pratyush");
        assert_eq!(loaded.profiles[0].id, id);
    }

    #[test]
    fn upsert_replaces_existing_entry() {
        let id = ProfileId::new();
        let mut index = ProfileIndex::default();
        index.upsert(sample(id.clone(), "Alice"));
        index.upsert(sample(id.clone(), "Alice (renamed)"));
        assert_eq!(index.profiles.len(), 1);
        assert_eq!(index.profiles[0].display_name, "Alice (renamed)");
    }

    #[test]
    fn remove_returns_entry_when_present() {
        let id = ProfileId::new();
        let mut index = ProfileIndex::default();
        index.upsert(sample(id.clone(), "Bob"));
        let removed = index.remove(&id).expect("entry present");
        assert_eq!(removed.display_name, "Bob");
        assert!(index.profiles.is_empty());
    }

    #[test]
    fn rejects_future_version() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(INDEX_FILENAME);
        std::fs::write(&path, r#"{"version":999,"profiles":[]}"#).unwrap();
        let err = ProfileIndex::load(tmp.path()).unwrap_err();
        assert!(matches!(
            err,
            IndexError::IncompatibleVersion {
                found: 999,
                expected: INDEX_VERSION
            }
        ));
    }

    #[test]
    fn rejects_legacy_index_without_network_identity() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(INDEX_FILENAME);
        std::fs::write(&path, r#"{"version":1,"profiles":[]}"#).unwrap();
        let err = ProfileIndex::load(tmp.path()).unwrap_err();
        assert!(matches!(
            err,
            IndexError::IncompatibleVersion {
                found: 1,
                expected: INDEX_VERSION
            }
        ));
    }

    #[test]
    fn default_avatar_is_truly_random_folio_and_round_trips() {
        let a = Avatar::default();
        let b = Avatar::default();
        assert!(matches!(a, Avatar::Folio { .. }));
        assert_ne!(a, b);
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.contains("\"kind\":\"folio\""));
        let back: Avatar = serde_json::from_str(&json).unwrap();
        assert_eq!(back, a);
    }

    #[test]
    fn save_is_atomic_via_tempfile() {
        let tmp = TempDir::new().unwrap();
        let index = ProfileIndex::default();
        index.save(tmp.path()).unwrap();
        // The .tmp file must not survive the rename.
        assert!(!tmp.path().join(format!("{INDEX_FILENAME}.tmp")).exists());
        assert!(tmp.path().join(INDEX_FILENAME).exists());
    }
}
