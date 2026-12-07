//! Portable keystore — encrypted mnemonic storage without IOTA Stronghold.
//!
//! Uses AES-256-GCM for authenticated encryption with a key derived from
//! the user's password via Argon2id (same parameters as the desktop keystore).
//! This compiles on all platforms including iOS and Android.
//!
//! File format (vault.bin):
//!   bytes  0..12  : AES-GCM nonce (96 bits)
//!   bytes 12..end : AES-GCM ciphertext + 16-byte auth tag
//!
//! The plaintext is the raw UTF-8 mnemonic phrase.

use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

/// Encrypted vault filename.
const VAULT_FILENAME: &str = "vault.bin";
/// Random salt filename (generated once per vault).
const SALT_FILENAME: &str = "vault_salt.bin";
/// Salt length in bytes.
const SALT_LEN: usize = 32;
/// AES-GCM nonce length (96 bits).
const NONCE_LEN: usize = 12;

#[derive(Error, Debug)]
pub enum KeystoreError {
    #[error("vault already exists at {0}")]
    VaultAlreadyExists(PathBuf),
    #[error("vault not found at {0}")]
    VaultNotFound(PathBuf),
    #[error("incorrect password")]
    IncorrectPassword,
    #[error("vault is locked")]
    VaultLocked,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("mnemonic not found in vault")]
    MnemonicNotFound,
}

/// Portable keystore backed by AES-256-GCM + Argon2id.
///
/// Stores the BIP-39 mnemonic phrase in an encrypted file.
/// Same threat model as the Stronghold-based desktop keystore:
/// - At rest: AES-256-GCM authenticated encryption
/// - Password: Argon2id with 64 MB memory, 3 iterations, 4 lanes
pub struct Keystore {
    vault_dir: PathBuf,
    /// Decrypted mnemonic — held in memory while unlocked.
    mnemonic: Option<Zeroizing<String>>,
    /// Argon2id(password, salt), computed once when the vault is created or
    /// opened. It is the vault key and the root every subkey is expanded
    /// from, so unlocking runs the memory-hard KDF once, not once per key.
    master: Zeroizing<[u8; 32]>,
    /// Password — kept for `check_password`.
    password: Zeroizing<String>,
}

impl std::fmt::Debug for Keystore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keystore")
            .field("state", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl Keystore {
    /// Check whether a vault file exists in the given directory.
    pub fn exists(vault_dir: &Path) -> bool {
        vault_dir.join(VAULT_FILENAME).exists()
    }

    /// Create a new vault with the given password.
    ///
    /// Generates a random salt, creates an empty vault file, and returns
    /// an unlocked Keystore. The mnemonic must be stored separately via
    /// `store_mnemonic()`.
    pub fn create(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let vault_file = vault_dir.join(VAULT_FILENAME);
        if vault_file.exists() {
            return Err(KeystoreError::VaultAlreadyExists(vault_file));
        }

        std::fs::create_dir_all(vault_dir)?;

        let salt = generate_salt();
        write_salt_with_hmac(vault_dir, &salt, password)?;
        let master = derive_key(password, &salt)?;

        log::info!("portable keystore created");

        Ok(Self {
            vault_dir: vault_dir.to_path_buf(),
            mnemonic: None,
            master,
            password: Zeroizing::new(password.to_string()),
        })
    }

    /// Open an existing vault with the given password.
    ///
    /// Decrypts the vault file and loads the mnemonic into memory.
    pub fn open(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let family = super::family_unlock::read(vault_dir, password)
            .map_err(|_| KeystoreError::IncorrectPassword)?;
        let vault_password = family
            .as_ref()
            .map_or(password, |(_, inner)| inner.as_str());
        let mut opened = Self::open_vault(vault_dir, vault_password)?;
        opened.password = Zeroizing::new(password.to_string());
        Ok(opened)
    }

    fn open_vault(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let vault_file = vault_dir.join(VAULT_FILENAME);
        if !vault_file.exists() {
            return Err(KeystoreError::VaultNotFound(vault_file));
        }

        let salt = read_and_verify_salt(vault_dir, password)?;

        let master = derive_key(password, &salt)?;
        let ciphertext = std::fs::read(&vault_file)?;

        if ciphertext.len() < NONCE_LEN {
            return Err(KeystoreError::Crypto("vault file too short".into()));
        }

        let nonce = Nonce::from_slice(&ciphertext[..NONCE_LEN]);
        let cipher = Aes256Gcm::new_from_slice(master.as_slice())
            .map_err(|e| KeystoreError::Crypto(format!("cipher init: {e}")))?;

        let plaintext = cipher
            .decrypt(nonce, &ciphertext[NONCE_LEN..])
            .map_err(|_| KeystoreError::IncorrectPassword)?;

        let mnemonic = String::from_utf8(plaintext)
            .map_err(|e| KeystoreError::Crypto(format!("invalid UTF-8: {e}")))?;

        log::info!("portable keystore unlocked");

        Ok(Self {
            vault_dir: vault_dir.to_path_buf(),
            mnemonic: Some(Zeroizing::new(mnemonic)),
            master,
            password: Zeroizing::new(password.to_string()),
        })
    }

    /// Store a mnemonic phrase in the vault.
    pub fn store_mnemonic(&mut self, mnemonic: &str) -> Result<(), KeystoreError> {
        self.mnemonic = Some(Zeroizing::new(mnemonic.to_string()));
        self.save()?;
        log::info!("Mnemonic stored in portable vault");
        Ok(())
    }

    /// Retrieve the mnemonic phrase from the vault.
    pub fn retrieve_mnemonic(&self) -> Result<String, KeystoreError> {
        self.mnemonic
            .as_ref()
            .map(|m| m.as_str().to_string())
            .ok_or(KeystoreError::MnemonicNotFound)
    }

    /// Save the current mnemonic to disk (encrypt and write).
    fn save(&self) -> Result<(), KeystoreError> {
        let mnemonic = self
            .mnemonic
            .as_ref()
            .ok_or(KeystoreError::MnemonicNotFound)?;

        let cipher = Aes256Gcm::new_from_slice(self.master.as_slice())
            .map_err(|e| KeystoreError::Crypto(format!("cipher init: {e}")))?;

        let nonce_bytes = generate_nonce();
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, mnemonic.as_bytes())
            .map_err(|e| KeystoreError::Crypto(format!("encrypt: {e}")))?;

        // Write nonce || ciphertext
        let mut output = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        output.extend_from_slice(&nonce_bytes);
        output.extend_from_slice(&ciphertext);

        std::fs::write(self.vault_dir.join(VAULT_FILENAME), &output)?;
        Ok(())
    }

    /// Verify a password candidate against the stored password.
    ///
    /// Uses constant-time comparison to prevent timing side-channels.
    pub fn check_password(&self, candidate: &str) -> Result<(), KeystoreError> {
        if super::family_unlock::read(&self.vault_dir, candidate)
            .map_err(|_| KeystoreError::IncorrectPassword)?
            .is_some()
        {
            return Ok(());
        }
        use subtle::ConstantTimeEq;
        let stored = self.password.as_bytes();
        let given = candidate.as_bytes();
        if stored.len() != given.len() || stored.ct_eq(given).unwrap_u8() != 1 {
            return Err(KeystoreError::IncorrectPassword);
        }
        Ok(())
    }

    /// Lock the vault, clearing in-memory secrets.
    pub fn lock(mut self) -> Result<(), KeystoreError> {
        self.clear_secrets()?;
        // password is Zeroizing — dropped and zeroed here
        log::info!("Portable keystore locked");
        Ok(())
    }

    pub(crate) fn clear_secrets(&mut self) -> Result<(), KeystoreError> {
        self.mnemonic = None;
        self.password.zeroize();
        self.master.zeroize();
        Ok(())
    }

    /// Get the vault directory path.
    pub fn vault_dir(&self) -> &Path {
        &self.vault_dir
    }

    /// Derive a 32-byte database encryption key.
    pub fn derive_db_key(&self) -> [u8; 32] {
        derive_subkey(&self.master, b"alexandria-db-key")
    }

    /// Derive a 32-byte key for iroh node secret encryption.
    pub fn derive_node_key(&self) -> [u8; 32] {
        derive_subkey(&self.master, b"alexandria-iroh-node-key")
    }

    /// Derive a 32-byte key for content blob encryption.
    pub fn derive_content_key(&self) -> [u8; 32] {
        derive_subkey(&self.master, b"alexandria-content-key")
    }
}

/// Derive the 32-byte master key from password + salt using Argon2id.
///
/// Same parameters as the desktop Stronghold keystore: 64 MB memory,
/// 3 iterations, 4 lanes. The result is the vault's AES key.
fn derive_key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, KeystoreError> {
    let params = argon2::Params::new(64 * 1024, 3, 4, Some(32))
        .map_err(|e| KeystoreError::Crypto(format!("Argon2 params: {e}")))?;

    let argon2 = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);

    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|e| KeystoreError::Crypto(format!("Argon2 hash: {e}")))?;

    Ok(key)
}

/// Expand a purpose-specific 32-byte subkey from the master key with
/// HKDF-SHA256 (same construction as the desktop keystore).
fn derive_subkey(master: &[u8; 32], info: &[u8]) -> [u8; 32] {
    use hkdf::Hkdf;
    use sha2::Sha256;

    let hk = Hkdf::<Sha256>::new(None, master);
    let mut subkey = [0u8; 32];
    hk.expand(info, &mut subkey).expect("hkdf expand");
    subkey
}

/// Generate a cryptographically random 32-byte salt.
fn generate_salt() -> [u8; SALT_LEN] {
    use rand::rngs::OsRng;
    use rand::RngCore;
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

/// Generate a cryptographically random 12-byte nonce.
fn generate_nonce() -> [u8; NONCE_LEN] {
    use rand::rngs::OsRng;
    use rand::RngCore;
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    nonce
}

/// HMAC-SHA256 tag length for salt integrity verification.
const HMAC_LEN: usize = 32;

/// Compute HMAC-SHA256 of the salt, keyed by the password.
fn compute_salt_hmac(password: &str, salt: &[u8]) -> [u8; HMAC_LEN] {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(password.as_bytes())
        .expect("HMAC can take key of any size");
    mac.update(salt);
    let result = mac.finalize();
    let mut out = [0u8; HMAC_LEN];
    out.copy_from_slice(&result.into_bytes());
    out
}

/// Write salt + HMAC tag to the salt file.
fn write_salt_with_hmac(
    vault_dir: &Path,
    salt: &[u8],
    password: &str,
) -> Result<(), KeystoreError> {
    let tag = compute_salt_hmac(password, salt);
    let mut data = Vec::with_capacity(SALT_LEN + HMAC_LEN);
    data.extend_from_slice(salt);
    data.extend_from_slice(&tag);
    std::fs::write(vault_dir.join(SALT_FILENAME), &data)?;
    Ok(())
}

/// Read the salt file and verify its integrity HMAC.
///
/// The file is salt + HMAC, 64 bytes. The pre-HMAC 32-byte format is not
/// supported: it is refused rather than accepted without verification.
fn read_and_verify_salt(vault_dir: &Path, password: &str) -> Result<Vec<u8>, KeystoreError> {
    let salt_path = vault_dir.join(SALT_FILENAME);
    let data = std::fs::read(&salt_path).map_err(|_| {
        KeystoreError::Crypto(format!("salt file missing at {}", salt_path.display()))
    })?;

    if data.len() == SALT_LEN + HMAC_LEN {
        let (salt, stored_tag) = data.split_at(SALT_LEN);
        let expected_tag = compute_salt_hmac(password, salt);
        if stored_tag != expected_tag {
            // The HMAC is keyed by the entered password, so a mismatch is
            // indistinguishable from an incorrect password at unlock time.
            // Report it as a wrong password rather than claim tampering.
            return Err(KeystoreError::IncorrectPassword);
        }
        Ok(salt.to_vec())
    } else {
        Err(KeystoreError::Crypto(format!(
            "unsupported salt file: {} bytes, expected {} (salt + integrity HMAC)",
            data.len(),
            SALT_LEN + HMAC_LEN
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn clear_secrets_erases_password_and_vault_memory_and_is_repeatable() {
        let directory = tempfile::TempDir::new().expect("temporary vault");
        let mut keystore =
            Keystore::create(directory.path(), "testpassword").expect("create vault");
        keystore
            .store_mnemonic("test mnemonic")
            .expect("store mnemonic");
        keystore.clear_secrets().expect("clear secrets");
        assert!(keystore.password.is_empty());
        assert_eq!(*keystore.master, [0u8; 32], "the master key is wiped too");
        assert!(keystore.retrieve_mnemonic().is_err());
        keystore.clear_secrets().expect("repeat cleanup");
    }

    /// Subkeys are expanded from one cached Argon2id result. They must stay
    /// exactly what re-running Argon2id per key produced before, or every
    /// existing database, node key, and content blob would stop opening.
    #[test]
    fn subkeys_match_a_fresh_argon2_run_and_survive_reopening() {
        use hkdf::Hkdf;
        use sha2::Sha256;

        let directory = tempfile::TempDir::new().expect("temporary vault");
        let mut created = Keystore::create(directory.path(), "testpassword").expect("create vault");
        created
            .store_mnemonic("test mnemonic")
            .expect("store mnemonic");
        let keys = (
            created.derive_db_key(),
            created.derive_node_key(),
            created.derive_content_key(),
        );

        let salt = read_and_verify_salt(directory.path(), "testpassword").expect("salt");
        let params = argon2::Params::new(64 * 1024, 3, 4, Some(32)).unwrap();
        let mut master = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(b"testpassword", &salt, &mut master)
            .unwrap();
        let expand = |info: &[u8]| {
            let mut out = [0u8; 32];
            Hkdf::<Sha256>::new(None, &master)
                .expand(info, &mut out)
                .unwrap();
            out
        };
        assert_eq!(keys.0, expand(b"alexandria-db-key"));
        assert_eq!(keys.1, expand(b"alexandria-iroh-node-key"));
        assert_eq!(keys.2, expand(b"alexandria-content-key"));
        assert_ne!(keys.0, keys.1);

        drop(created);
        let reopened = Keystore::open(directory.path(), "testpassword").expect("reopen");
        assert_eq!(reopened.derive_db_key(), keys.0);
        assert_eq!(reopened.derive_node_key(), keys.1);
        assert_eq!(reopened.derive_content_key(), keys.2);
        assert_eq!(reopened.retrieve_mnemonic().unwrap(), "test mnemonic");
    }

    fn temp_vault_dir() -> PathBuf {
        let dir = std::env::temp_dir()
            .join("alexandria_test_portable_vault")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn vault_exists_returns_false_when_no_vault() {
        let dir = temp_vault_dir();
        assert!(!Keystore::exists(&dir));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn create_vault_and_check_exists() {
        let dir = temp_vault_dir();
        let mut ks = Keystore::create(&dir, "testpassword").expect("create failed");
        ks.store_mnemonic("test mnemonic").expect("store failed");
        assert!(Keystore::exists(&dir));
        let debug = format!("{ks:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(dir.to_string_lossy().as_ref()));
        assert!(!debug.contains("testpassword"));
        assert!(!debug.contains("test mnemonic"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn store_and_retrieve_mnemonic() {
        let dir = temp_vault_dir();
        let mut ks = Keystore::create(&dir, "testpassword").expect("create failed");

        let mnemonic = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        ks.store_mnemonic(mnemonic).expect("store failed");

        let retrieved = ks.retrieve_mnemonic().expect("retrieve failed");
        assert_eq!(mnemonic, retrieved);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_with_correct_password() {
        let dir = temp_vault_dir();
        let mut ks = Keystore::create(&dir, "correctpassword").expect("create failed");

        let mnemonic = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong";
        ks.store_mnemonic(mnemonic).expect("store failed");
        ks.lock().expect("lock failed");

        let ks2 = Keystore::open(&dir, "correctpassword").expect("open failed");
        let retrieved = ks2.retrieve_mnemonic().expect("retrieve failed");
        assert_eq!(mnemonic, retrieved);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_with_wrong_password_fails() {
        let dir = temp_vault_dir();
        let mut ks = Keystore::create(&dir, "correctpassword").expect("create failed");
        ks.store_mnemonic("test").expect("store failed");
        ks.lock().expect("lock failed");

        let result = Keystore::open(&dir, "wrongpassword");
        // The variant is the point. An HMAC mismatch is what a wrong password
        // produces, and reporting it as corruption or tampering would send a
        // user who mistyped towards believing their vault was attacked.
        assert!(
            matches!(result, Err(KeystoreError::IncorrectPassword)),
            "expected IncorrectPassword"
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unsupported_legacy_salt_file_is_refused() {
        let dir = tempfile::TempDir::new().expect("temporary vault");
        // `create` alone does not write the vault file; storing and locking
        // does. Without this, `open` fails on the missing vault before it ever
        // reads the salt, and the refusal below is never reached. That is how
        // this test stayed wrong: it was compiled only for mobile targets, so
        // nothing ever ran it.
        let mut keystore = Keystore::create(dir.path(), "testpassword").expect("create failed");
        keystore.store_mnemonic("test").expect("store failed");
        keystore.lock().expect("lock failed");
        assert!(
            dir.path().join(VAULT_FILENAME).exists(),
            "setup must produce a vault, or the salt check is never exercised"
        );
        let salt_path = dir.path().join(SALT_FILENAME);
        let current = fs::read(&salt_path).expect("read salt");
        fs::write(&salt_path, &current[..SALT_LEN]).expect("write pre-HMAC salt");

        let error = Keystore::open(dir.path(), "testpassword").expect_err("must refuse");

        assert!(
            format!("{error}").contains("unsupported salt file"),
            "{error}"
        );
        assert_eq!(
            fs::read(&salt_path).expect("salt still readable").len(),
            SALT_LEN,
            "the refused file must be left as it was"
        );
    }

    #[test]
    fn open_nonexistent_vault_fails() {
        let dir = temp_vault_dir();
        let result = Keystore::open(&dir, "anypassword");
        assert!(result.is_err());
        fs::remove_dir_all(&dir).ok();
    }
}
