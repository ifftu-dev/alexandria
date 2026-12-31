//! A local child's vault uses a random internal password. Only its password
//! envelope changes at handover, so the wallet, SQLCipher and blob keys stay
//! stable. The old and new unlock never coexist at the published path.
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::{rngs::OsRng, RngCore};
use zeroize::Zeroizing;

use super::{content_crypto, UnlockError};
use crate::profile::UnlockMode;

const FILENAME: &str = "family_unlock_v1";
const SALT_LEN: usize = 32;

pub(super) fn exists(dir: &Path) -> std::io::Result<bool> {
    dir.join(FILENAME).try_exists()
}

pub fn random_vault_password() -> Zeroizing<String> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(bytes.as_mut());
    Zeroizing::new(hex::encode(bytes.as_slice()))
}

fn mode_byte(mode: UnlockMode) -> u8 {
    match mode {
        UnlockMode::AdultAssisted => 1,
        UnlockMode::Password => 2,
        UnlockMode::AgeAppropriatePin => 3,
    }
}

// The discriminator is part of the KDF salt and is authenticated by decryption.
fn wrapping_key(password: &str, header: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(64 * 1024, 3, 4, Some(32)).map_err(|e| anyhow!("{e}"))?;
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), header, key.as_mut())
        .map_err(|e| anyhow!("{e}"))?;
    Ok(key)
}

fn decode_mode(byte: u8) -> Result<UnlockMode> {
    Ok(match byte {
        1 => UnlockMode::AdultAssisted,
        2 => UnlockMode::Password,
        3 => UnlockMode::AgeAppropriatePin,
        _ => bail!("unsupported family unlock"),
    })
}

pub fn picker_mode(dir: &Path) -> Result<UnlockMode> {
    use std::io::Read;
    let mut byte = [0];
    std::fs::File::open(dir.join(FILENAME))?.read_exact(&mut byte)?;
    decode_mode(byte[0])
}

pub fn read(
    dir: &Path,
    password: &str,
) -> Result<Option<(UnlockMode, Zeroizing<String>)>, UnlockError> {
    let damaged = |reason: String| UnlockError::Damaged(format!("family unlock record: {reason}"));
    let bytes = match std::fs::read(dir.join(FILENAME)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if bytes.len() != 1 + SALT_LEN + 1 + 12 + 64 + 16 {
        return Err(damaged(format!("{} bytes", bytes.len())));
    }
    let (header, ciphertext) = bytes.split_at(1 + SALT_LEN);
    let mode = decode_mode(header[0]).map_err(|e| damaged(e.to_string()))?;
    let key = wrapping_key(password, header).map_err(std::io::Error::other)?;
    let plaintext = content_crypto::decrypt(&key, ciphertext)
        .map_err(|_| UnlockError::IncorrectPassword)?
        .ok_or_else(|| damaged("unknown version".into()))?;
    let inner = String::from_utf8(plaintext).map_err(|e| damaged(e.to_string()))?;
    Ok(Some((mode, Zeroizing::new(inner))))
}

pub struct PreparedUnlock {
    file: tempfile::NamedTempFile,
    destination: PathBuf,
}

impl PreparedUnlock {
    pub fn commit(self) -> Result<()> {
        self.file.persist(self.destination)?;
        Ok(())
    }
}

fn prepare(dir: &Path, mode: UnlockMode, password: &str, inner: &str) -> Result<PreparedUnlock> {
    let mut header = [0; 1 + SALT_LEN];
    header[0] = mode_byte(mode);
    OsRng.fill_bytes(&mut header[1..]);
    let key = wrapping_key(password, &header)?;
    let encrypted = content_crypto::encrypt(&key, inner.as_bytes())?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&header)?;
    file.write_all(&encrypted)?;
    file.as_file().sync_all()?;
    Ok(PreparedUnlock {
        file,
        destination: dir.join(FILENAME),
    })
}

pub fn install(dir: &Path, mode: UnlockMode, password: &str, inner: &str) -> Result<()> {
    prepare(dir, mode, password, inner)?.commit()
}

pub fn prepare_handover(
    dir: &Path,
    current: &str,
    mode: UnlockMode,
    password: &str,
) -> Result<PreparedUnlock> {
    if mode == UnlockMode::AdultAssisted || password == current {
        bail!("Choose a different personal unlock.");
    }
    let Some((UnlockMode::AdultAssisted, inner)) = read(dir, current)? else {
        bail!("This notebook is not adult-managed.");
    };
    prepare(dir, mode, password, &inner)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::keystore::Keystore;
    use crate::profile::UnlockMode;

    #[test]
    fn replacing_assisted_unlock_preserves_the_vault_and_rejects_the_previous_secret() {
        let dir = tempfile::tempdir().unwrap();
        let inner = random_vault_password();
        #[allow(unused_mut)]
        let mut vault = Keystore::create(dir.path(), &inner).unwrap();
        vault.store_mnemonic("kept inside the notebook").unwrap();
        let keys = (
            vault.derive_db_key(),
            vault.derive_node_key(),
            vault.derive_content_key(),
        );
        install(
            dir.path(),
            UnlockMode::AdultAssisted,
            "assisted password",
            &inner,
        )
        .unwrap();
        drop(vault);
        let assisted = Keystore::open(dir.path(), "assisted password").unwrap();
        let change = prepare_handover(
            dir.path(),
            "assisted password",
            UnlockMode::AgeAppropriatePin,
            "247139",
        )
        .unwrap();
        change.commit().unwrap();
        assert!(assisted.check_password("assisted password").is_err());
        assert!(Keystore::open(dir.path(), "assisted password").is_err());
        let child = Keystore::open(dir.path(), "247139").unwrap();
        assert_eq!(
            keys,
            (
                child.derive_db_key(),
                child.derive_node_key(),
                child.derive_content_key()
            )
        );
        assert_eq!(
            child.retrieve_mnemonic().unwrap(),
            "kept inside the notebook"
        );
        assert!(
            prepare_handover(dir.path(), "247139", UnlockMode::Password, "other unlock").is_err()
        );
    }
}
