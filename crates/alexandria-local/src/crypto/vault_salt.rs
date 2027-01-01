//! The vault's random salt, the one input to Argon2id kept beside the vault.
//!
//! The file holds the salt and nothing else. Whether a password is right is
//! decided only by decrypting the vault with the key Argon2id derives from it.

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use rand::{rngs::OsRng, RngCore};

use super::UnlockError;

const FILENAME: &str = "vault_salt.bin";
const SALT_LEN: usize = 32;
/// Length of the earlier file, which carried 32 more bytes after the salt.
const EARLIER_LEN: usize = 64;

/// Generate the salt for a new vault and store it.
pub(super) fn create(vault_dir: &Path) -> std::io::Result<[u8; SALT_LEN]> {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    crate::private_files::write(&vault_dir.join(FILENAME), &salt)?;
    Ok(salt)
}

/// Read the salt of an existing vault.
pub(super) fn read(vault_dir: &Path) -> Result<[u8; SALT_LEN], UnlockError> {
    keep_only_salt(vault_dir)?;
    let bytes = match std::fs::read(vault_dir.join(FILENAME)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(UnlockError::Damaged("the salt file is missing".into()));
        }
        result => result?,
    };
    bytes.as_slice().try_into().map_err(|_| {
        UnlockError::Damaged(format!(
            "the salt file has {} bytes, expected {SALT_LEN}",
            bytes.len()
        ))
    })
}

/// Cut an earlier salt file down to the salt. Needs no password, and leaves
/// any other file, or a missing one, alone.
///
/// The file is shortened in place: the salt bytes are never rewritten, so an
/// interruption cannot lose them, and no copy of the rest is left behind.
pub fn keep_only_salt(vault_dir: &Path) -> std::io::Result<()> {
    let path = vault_dir.join(FILENAME);
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(metadata) if metadata.len() != EARLIER_LEN as u64 => return Ok(()),
        Ok(_) => {}
    }
    let mut file = std::fs::OpenOptions::new().write(true).open(&path)?;
    file.seek(SeekFrom::Start(SALT_LEN as u64))?;
    file.write_all(&[0u8; EARLIER_LEN - SALT_LEN])?;
    file.sync_all()?;
    file.set_len(SALT_LEN as u64)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_holds_the_random_salt_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let salt = create(dir.path()).unwrap();
        assert_eq!(std::fs::read(dir.path().join(FILENAME)).unwrap(), salt);
        assert_eq!(read(dir.path()).unwrap(), salt);
        assert_ne!(create(dir.path()).unwrap(), salt);
    }

    #[test]
    fn an_earlier_file_is_cut_to_its_salt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILENAME);
        let mut earlier = vec![7u8; SALT_LEN];
        earlier.extend([9u8; SALT_LEN]);
        std::fs::write(&path, &earlier).unwrap();

        keep_only_salt(dir.path()).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), [7u8; SALT_LEN]);
        keep_only_salt(dir.path()).unwrap();
        assert_eq!(read(dir.path()).unwrap(), [7u8; SALT_LEN]);
    }

    #[test]
    fn a_missing_or_misshapen_file_is_damage() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(read(dir.path()), Err(UnlockError::Damaged(_))));
        std::fs::write(dir.path().join(FILENAME), [1u8; 31]).unwrap();
        assert!(matches!(read(dir.path()), Err(UnlockError::Damaged(_))));
        assert_eq!(std::fs::read(dir.path().join(FILENAME)).unwrap().len(), 31);
    }
}
