//! Per-profile identifiers and the on-disk layout under
//! `<app_data>/profiles/<uuid>/`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Root directory for all per-profile data (relative to app_data_dir).
pub const PROFILES_DIRNAME: &str = "profiles";

/// A string that is not a UUID, refused as a profile id.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
#[error("invalid profile id: {0}")]
pub struct InvalidProfileId(pub String);

/// Stable opaque identifier for a profile. Wraps a UUIDv4 string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileId(String);

impl ProfileId {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parse from a string. Validates that it is a UUID to keep the
    /// disk layout predictable and prevent path traversal via crafted ids.
    pub fn parse(s: &str) -> Result<Self, InvalidProfileId> {
        uuid::Uuid::parse_str(s).map_err(|_| InvalidProfileId(s.to_string()))?;
        Ok(Self(s.to_string()))
    }
}

impl Default for ProfileId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for ProfileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Resolved on-disk paths for a single profile. Cheap to recompute from
/// the profile id — held here so callers can stop juggling joins.
#[derive(Debug, Clone)]
pub struct ProfilePaths {
    pub id: ProfileId,
    pub root: PathBuf,
    pub vault_dir: PathBuf,
    pub db_path: PathBuf,
    pub iroh_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub video_cache_dir: PathBuf,
    /// Draft package archives, kept outside the content store the node
    /// serves from. See the app's `packages` module.
    pub packages_dir: PathBuf,
    /// Extracted package files, a cache keyed by package hash and rebuilt
    /// from the archive on demand. Not the video cache: that one is wiped on
    /// every lock and reachable through the asset protocol.
    pub package_cache_dir: PathBuf,
}

impl ProfilePaths {
    pub fn for_id(app_data_dir: &Path, id: &ProfileId) -> Self {
        let root = app_data_dir.join(PROFILES_DIRNAME).join(id.as_str());
        Self {
            id: id.clone(),
            vault_dir: root.join("vault"),
            db_path: root.join("alexandria.db"),
            iroh_dir: root.join("iroh"),
            plugins_dir: root.join("plugins"),
            video_cache_dir: root.join("videocache"),
            packages_dir: root.join("packages"),
            package_cache_dir: root.join("packagecache"),
            root,
        }
    }

    /// Create the profile folder and its subfolders, readable by the owner
    /// only. Idempotent.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.root,
            &self.vault_dir,
            &self.iroh_dir,
            &self.plugins_dir,
            &self.video_cache_dir,
            &self.packages_dir,
            &self.package_cache_dir,
        ] {
            crate::private_files::create_dir(dir)?;
        }
        Ok(())
    }

    /// Remove transient plaintext media while retaining the cache directory.
    ///
    /// Directory symlinks are unlinked rather than followed. This matters
    /// because the directory is reachable through Tauri's asset protocol and
    /// must not expose a locked profile's materialized content.
    pub fn clear_video_cache(&self) -> std::io::Result<()> {
        let entries = match std::fs::read_dir(&self.video_cache_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return std::fs::create_dir_all(&self.video_cache_dir);
            }
            Err(error) => return Err(error),
        };

        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() && !file_type.is_symlink() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}
