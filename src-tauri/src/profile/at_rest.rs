//! How profile data sits on the device: private to its owner, outside phone
//! backups, and with nothing but the salt beside each vault.
//!
//! The scope is the whole app data folder, not a list of files. Everything in
//! it is either secret (vaults, salts, databases, content keys), tied to this
//! device (its sync id, notification routing) or downloaded again on demand
//! (plugin files, speech and search models), and a rule on the folder also
//! covers whatever is created or replaced in it later.
//!
//! Android's half is declared in `AndroidManifest.xml` and
//! `res/xml/data_extraction_rules.xml`.

use std::path::{Path, PathBuf};

use alexandria_local::crypto::vault_salt;
use alexandria_local::private_files;

use super::manager::{INCOMPATIBLE_DATA_PREFIX, PROFILES_DIRNAME};

/// Create the app data folder if needed and apply the rules above to it and
/// to every profile already in it, opened or not. Runs at each start, before
/// any other file is written.
///
/// Only a folder that cannot be created is an error. A profile that cannot be
/// brought in line is logged, so it does not keep the others from opening.
pub fn prepare(app_data_dir: &Path) -> std::io::Result<()> {
    private_files::create_dir(app_data_dir)?;
    #[cfg(target_os = "ios")]
    if let Err(error) = exclude_from_backup(app_data_dir) {
        log::error!("could not exclude app data from backups: {error}");
    }
    for root in profile_roots(app_data_dir) {
        restrict_entries(&root);
    }
    for vault in vault_dirs(app_data_dir) {
        restrict_entries(&vault);
        if let Err(error) = vault_salt::keep_only_salt(&vault) {
            log::error!("salt file in {}: {error}", vault.display());
        }
    }
    Ok(())
}

/// Every profile folder, including those moved aside as incompatible.
fn profile_roots(app_data_dir: &Path) -> Vec<PathBuf> {
    let aside = subfolders(app_data_dir).into_iter().filter(|dir| {
        dir.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(INCOMPATIBLE_DATA_PREFIX))
    });
    std::iter::once(app_data_dir.to_path_buf())
        .chain(aside)
        .flat_map(|dir| subfolders(&dir.join(PROFILES_DIRNAME)))
        .collect()
}

/// Every vault folder, including the two names the pre-profile layout used.
fn vault_dirs(app_data_dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = profile_roots(app_data_dir)
        .iter()
        .map(|root| root.join("vault"))
        .collect();
    dirs.extend(["vault", "stronghold"].map(|name| app_data_dir.join(name)));
    dirs.retain(|dir| dir.is_dir());
    dirs
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    entries(dir).filter(|path| path.is_dir()).collect()
}

/// Restrict a folder and what is directly in it. Deeper files are behind
/// folders restricted here.
fn restrict_entries(dir: &Path) {
    private_files::restrict(dir);
    entries(dir).for_each(|path| private_files::restrict(&path));
}

/// Files and folders directly in `dir`. Links are left out, so nothing outside
/// the app data folder is changed.
fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_symlink()))
        .map(|entry| entry.path())
}

/// Keep `dir` and everything ever put in it out of iCloud and computer
/// backups. The mark is on the folder itself, so replacing files inside it
/// does not lose it.
#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
fn exclude_from_backup(dir: &Path) -> std::io::Result<()> {
    use objc2_foundation::{NSNumber, NSString, NSURLIsExcludedFromBackupKey, NSURL};

    let path = NSString::from_str(&dir.to_string_lossy());
    let url = NSURL::fileURLWithPath_isDirectory(&path, true);
    let excluded = NSNumber::new_bool(true);
    // SAFETY: the key is documented to take a boolean NSNumber.
    unsafe { url.setResourceValue_forKey_error(Some(&excluded), NSURLIsExcludedFromBackupKey) }
        .map_err(|error| std::io::Error::other(error.localizedDescription().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::keystore::Keystore;
    use crate::profile::{Avatar, ProfileManager};

    const SALT_FILENAME: &str = "vault_salt.bin";

    #[test]
    fn every_vault_on_the_device_keeps_only_its_salt() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let vaults = [
            "profiles/a/vault",
            "profiles/b/vault",
            "incompatible-profile-data-20260101T000000.000Z/profiles/c/vault",
            "stronghold",
            "vault",
        ]
        .map(|vault| app.join(vault));
        for vault in &vaults {
            std::fs::create_dir_all(vault).unwrap();
            std::fs::write(vault.join(SALT_FILENAME), [[1u8; 32], [2u8; 32]].concat()).unwrap();
        }

        prepare(app).unwrap();

        for vault in &vaults {
            let salt = std::fs::read(vault.join(SALT_FILENAME)).unwrap();
            assert_eq!(salt, [1u8; 32], "{}", vault.display());
        }
    }

    #[test]
    fn a_profile_still_opens_after_preparing() {
        let dir = tempfile::tempdir().unwrap();
        prepare(dir.path()).unwrap();
        let manager = ProfileManager::open_for_app(dir.path()).unwrap();
        let paths = manager.create("Asha", Avatar::default()).unwrap();
        #[allow(unused_mut)]
        let mut vault = Keystore::create(&paths.vault_dir, "test-password-123").unwrap();
        vault.store_mnemonic("test mnemonic").unwrap();
        let key = vault.derive_db_key();
        drop(vault);
        let salt_path = paths.vault_dir.join(SALT_FILENAME);
        let salt = std::fs::read(&salt_path).unwrap();
        std::fs::write(&salt_path, [salt.as_slice(), &[3u8; 32]].concat()).unwrap();

        prepare(dir.path()).unwrap();

        assert_eq!(std::fs::read(&salt_path).unwrap(), salt);
        let reopened = Keystore::open(&paths.vault_dir, "test-password-123").unwrap();
        assert_eq!(reopened.derive_db_key(), key);
    }

    #[cfg(unix)]
    #[test]
    fn profile_files_are_readable_by_the_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");

        prepare(&app).unwrap();
        let manager = ProfileManager::open_for_app(&app).unwrap();
        let paths = manager.create("Asha", Avatar::default()).unwrap();
        let db = crate::db::Database::open_encrypted(&paths.db_path, &[7; 32]).unwrap();
        db.conn().execute("CREATE TABLE t (x)", []).unwrap();
        let wal = paths.root.join("alexandria.db-wal");
        for folder in [
            &app,
            &app.join(PROFILES_DIRNAME),
            &paths.root,
            &paths.vault_dir,
            &paths.iroh_dir,
        ] {
            assert_eq!(mode(folder), 0o700, "{}", folder.display());
        }
        for file in [&paths.db_path, &wal] {
            assert_eq!(mode(file), 0o600, "{}", file.display());
        }

        // A folder from an earlier version is brought in line at the next start.
        for (path, open) in [(&app, 0o755), (&paths.root, 0o755), (&paths.db_path, 0o644)] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(open)).unwrap();
        }
        prepare(&app).unwrap();
        assert_eq!(mode(&app), 0o700);
        assert_eq!(mode(&paths.root), 0o700);
        assert_eq!(mode(&paths.db_path), 0o600);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_app_data_folder_can_be_marked_as_left_out_of_backups() {
        use objc2_foundation::{NSNumber, NSString, NSURLIsExcludedFromBackupKey, NSURL};
        let excluded = |path: &Path| {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            let mut value = None;
            unsafe { url.getResourceValue_forKey_error(&mut value, NSURLIsExcludedFromBackupKey) }
                .unwrap();
            value.is_some_and(|v| v.downcast::<NSNumber>().unwrap().as_bool())
        };
        let dir = tempfile::tempdir().unwrap();
        assert!(!excluded(dir.path()));

        exclude_from_backup(dir.path()).unwrap();
        // Replacing files inside the folder does not clear the folder's mark.
        std::fs::write(dir.path().join("new"), b"1").unwrap();
        std::fs::rename(dir.path().join("new"), dir.path().join("file")).unwrap();

        assert!(excluded(dir.path()));
    }

    /// Android reads its rules from the manifest, for cloud backup and for a
    /// move to another device alike.
    #[test]
    fn android_backs_up_and_transfers_nothing() {
        let main = Path::new(env!("CARGO_MANIFEST_DIR")).join("gen/android/app/src/main");
        let manifest = std::fs::read_to_string(main.join("AndroidManifest.xml")).unwrap();
        assert!(manifest.contains(r#"android:allowBackup="false""#));
        assert!(manifest.contains(r#"android:dataExtractionRules="@xml/data_extraction_rules""#));

        // A plugin's manifest declares rules of its own; the app's must win.
        assert!(manifest.contains(r#"android:fullBackupContent="false""#));
        assert!(manifest
            .contains(r#"tools:replace="android:fullBackupContent,android:dataExtractionRules""#));

        let rules =
            std::fs::read_to_string(main.join("res/xml/data_extraction_rules.xml")).unwrap();
        assert!(!rules.contains("<include"));
        for section in ["cloud-backup", "device-transfer"] {
            let body = rules
                .split_once(&format!("<{section}>"))
                .and_then(|(_, rest)| rest.split_once(&format!("</{section}>")))
                .unwrap_or_else(|| panic!("no {section} section"))
                .0;
            for domain in [
                "root",
                "file",
                "database",
                "sharedpref",
                "external",
                "device_root",
                "device_file",
                "device_database",
                "device_sharedpref",
            ] {
                let rule = format!(r#"<exclude domain="{domain}" path="." />"#);
                assert!(body.contains(&rule), "{section}: {domain}");
            }
        }
    }
}
