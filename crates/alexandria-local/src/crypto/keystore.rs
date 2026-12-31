use std::path::{Path, PathBuf};

use argon2::Argon2;
use iota_stronghold::{KeyProvider, SnapshotPath, Stronghold};
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

/// Store record key for the mnemonic.
const MNEMONIC_KEY: &[u8] = b"mnemonic";
/// Stronghold client path.
const CLIENT_PATH: &[u8] = b"alexandria_client";

/// Stronghold snapshot filename.
const SNAPSHOT_FILENAME: &str = "alexandria.stronghold";

#[derive(Error, Debug)]
pub enum KeystoreError {
    #[error("vault already exists at {0}")]
    VaultAlreadyExists(PathBuf),
    #[error("vault not found at {0}")]
    VaultNotFound(PathBuf),
    #[error("incorrect password")]
    IncorrectPassword,
    /// The vault's files are not what any password could open. The reason is
    /// for logs.
    #[error("this profile's vault is damaged and cannot be opened")]
    Damaged(String),
    #[error("vault is locked")]
    VaultLocked,
    #[error("stronghold error: {0}")]
    Stronghold(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("memory error: {0}")]
    Memory(String),
    #[error("mnemonic not found in vault")]
    MnemonicNotFound,
}

impl From<super::UnlockError> for KeystoreError {
    fn from(error: super::UnlockError) -> Self {
        match error {
            super::UnlockError::IncorrectPassword => Self::IncorrectPassword,
            super::UnlockError::Damaged(reason) => Self::Damaged(reason),
            super::UnlockError::Io(error) => Self::Io(error),
        }
    }
}

/// Secure keystore backed by IOTA Stronghold.
///
/// Stores the BIP-39 mnemonic phrase in an encrypted vault file.
/// The vault is encrypted with a key derived from the user's password
/// combined with a random per-device salt.
///
/// Threat model:
/// - At rest: vault file is encrypted via Stronghold's snapshot mechanism
/// - In memory: Stronghold uses memory guards and fragmented storage
/// - Password: combined with a random salt via Argon2id (memory-hard KDF)
///   with 64 MB memory cost, 3 iterations, 4 lanes — resistant to GPU/ASIC
///   brute-force attacks
/// - Verification: a password is right only if the key derived from it
///   decrypts the snapshot; nothing else on disk depends on the password
///
/// Future: biometric / OS keychain unlock will replace password entry.
pub struct Keystore {
    stronghold: Stronghold,
    snapshot_path: SnapshotPath,
    vault_dir: PathBuf,
    /// Argon2id(password, salt), computed once when the vault is created or
    /// opened. It is the snapshot key and the root every subkey is expanded
    /// from, so unlocking runs the memory-hard KDF once, not once per key.
    /// Cleared on lock().
    master: Zeroizing<[u8; 32]>,
    /// The password — kept for `check_password`. Cleared on lock().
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
    /// Check whether a Stronghold vault file exists in the given directory.
    pub fn exists(vault_dir: &Path) -> bool {
        vault_dir.join(SNAPSHOT_FILENAME).exists()
    }

    /// Create a new vault with the given password.
    ///
    /// Generates a random salt, derives the encryption key, creates the
    /// Stronghold snapshot file, and returns an unlocked Keystore.
    ///
    /// Fails if a vault already exists in `vault_dir`.
    pub fn create(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let snapshot_file = vault_dir.join(SNAPSHOT_FILENAME);
        if snapshot_file.exists() {
            return Err(KeystoreError::VaultAlreadyExists(snapshot_file));
        }

        // Ensure directory exists
        crate::private_files::create_dir(vault_dir)?;

        let salt = super::vault_salt::create(vault_dir)?;

        // Derive encryption key from password + salt
        let master = derive_key(password, &salt)?;
        let key_provider = key_provider(&master)?;

        // Create Stronghold and client
        let stronghold = Stronghold::default();
        let snapshot_path = SnapshotPath::from_path(&snapshot_file);

        stronghold
            .create_client(CLIENT_PATH)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        // Persist the empty vault to disk (establishes the snapshot file)
        stronghold
            .commit_with_keyprovider(&snapshot_path, &key_provider)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;
        crate::private_files::restrict(&snapshot_file);

        log::info!("Keystore created at {}", snapshot_file.display());

        Ok(Self {
            stronghold,
            snapshot_path,
            vault_dir: vault_dir.to_path_buf(),
            master,
            password: Zeroizing::new(password.to_string()),
        })
    }

    /// Open an existing vault with the given password.
    ///
    /// Loads the snapshot file, decrypts with the derived key, and
    /// returns an unlocked Keystore.
    pub fn open(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        Self::open_with_family(vault_dir, password).inspect_err(|error| {
            if let KeystoreError::Damaged(reason) = error {
                log::error!("vault at {} is damaged: {reason}", vault_dir.display());
            }
        })
    }

    fn open_with_family(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let Some((_, inner)) = super::family_unlock::read(vault_dir, password)? else {
            return Self::open_vault(vault_dir, password);
        };
        let mut opened = Self::open_vault(vault_dir, &inner).map_err(|error| match error {
            // The unlock record accepted the password, so the vault is at fault.
            KeystoreError::IncorrectPassword => {
                KeystoreError::Damaged("the vault does not match its unlock record".into())
            }
            other => other,
        })?;
        opened.password = Zeroizing::new(password.to_string());
        Ok(opened)
    }

    fn open_vault(vault_dir: &Path, password: &str) -> Result<Self, KeystoreError> {
        let snapshot_file = vault_dir.join(SNAPSHOT_FILENAME);
        if !snapshot_file.exists() {
            return Err(KeystoreError::VaultNotFound(snapshot_file));
        }

        // An unreadable snapshot is an IO error, not a damaged one.
        std::fs::File::open(&snapshot_file)?;
        let salt = super::vault_salt::read(vault_dir)?;

        let master = derive_key(password, &salt)?;
        let key_provider = key_provider(&master)?;

        // Load snapshot
        let stronghold = Stronghold::default();
        let snapshot_path = SnapshotPath::from_path(&snapshot_file);

        stronghold
            .load_client_from_snapshot(CLIENT_PATH, &key_provider, &snapshot_path)
            .map_err(|e| {
                let msg = format!("{e:?}");
                // The snapshot wraps a random file key with the derived key.
                // Failing to unwrap it is what a wrong password does; every
                // other failure is in the file itself.
                if msg.contains("BadFileKey") {
                    KeystoreError::IncorrectPassword
                } else {
                    KeystoreError::Damaged(msg)
                }
            })?;

        log::info!("Keystore unlocked from {}", snapshot_file.display());

        Ok(Self {
            stronghold,
            snapshot_path,
            vault_dir: vault_dir.to_path_buf(),
            master,
            password: Zeroizing::new(password.to_string()),
        })
    }

    /// Store a mnemonic phrase in the vault's encrypted store.
    ///
    /// Uses the client store (key-value, readable back) rather than the
    /// vault (write-only, procedure-only). Both are encrypted at rest
    /// in the snapshot file.
    pub fn store_mnemonic(&self, mnemonic: &str) -> Result<(), KeystoreError> {
        let client = self
            .stronghold
            .get_client(CLIENT_PATH)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        client
            .store()
            .insert(MNEMONIC_KEY.to_vec(), mnemonic.as_bytes().to_vec(), None)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        // Write client state into snapshot data
        self.stronghold
            .write_client(CLIENT_PATH)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        // Persist to disk
        self.save()?;

        log::info!("Mnemonic stored in vault");
        Ok(())
    }

    /// Retrieve the mnemonic phrase from the vault.
    ///
    /// Returns the plaintext mnemonic. The caller is responsible for
    /// handling it securely (display briefly, then discard).
    pub fn retrieve_mnemonic(&self) -> Result<String, KeystoreError> {
        let client = self
            .stronghold
            .get_client(CLIENT_PATH)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        let data = client
            .store()
            .get(MNEMONIC_KEY)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;

        match data {
            Some(bytes) => {
                let mnemonic = String::from_utf8(bytes)
                    .map_err(|e| KeystoreError::Stronghold(format!("invalid UTF-8: {e}")))?;
                Ok(mnemonic)
            }
            None => Err(KeystoreError::MnemonicNotFound),
        }
    }

    /// Save the current vault state to disk.
    ///
    /// Builds a fresh `KeyProvider` from the master key each time, since
    /// `KeyProvider` is not `Clone`.
    fn save(&self) -> Result<(), KeystoreError> {
        let key_provider = key_provider(&self.master)?;
        self.stronghold
            .commit_with_keyprovider(&self.snapshot_path, &key_provider)
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))?;
        // Every commit replaces the snapshot with a new file.
        crate::private_files::restrict(self.snapshot_path.as_path());
        Ok(())
    }

    /// Verify a password candidate against the stored password.
    ///
    /// Uses constant-time comparison to prevent timing side-channels.
    pub fn check_password(&self, candidate: &str) -> Result<(), KeystoreError> {
        if super::family_unlock::read(&self.vault_dir, candidate)?.is_some() {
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

    /// Clear in-memory secrets (lock the vault).
    ///
    /// After this call, the Keystore is consumed. A new `open()` call
    /// is required to access secrets again.
    pub fn lock(mut self) -> Result<(), KeystoreError> {
        self.clear_secrets()?;
        // `self.password` is `Zeroizing<String>` — dropped and zeroed here.
        log::info!("Keystore locked");
        Ok(())
    }

    pub fn clear_secrets(&mut self) -> Result<(), KeystoreError> {
        // Zeroize first: a failed Stronghold clear leaves this keystore in
        // shared state, and it must not keep the password alive there.
        self.password.zeroize();
        self.master.zeroize();
        self.stronghold
            .clear()
            .map_err(|e| KeystoreError::Stronghold(format!("{e:?}")))
    }

    /// Get the vault directory path.
    pub fn vault_dir(&self) -> &Path {
        &self.vault_dir
    }

    /// Derive a 32-byte database encryption key.
    ///
    /// Uses HKDF-SHA256 over the Argon2id master key to produce a
    /// purpose-specific subkey.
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
/// Argon2id is a memory-hard KDF that resists GPU/ASIC brute-force attacks.
/// Parameters: 64 MB memory, 3 iterations, 4 lanes. The 32-byte output is
/// Stronghold's snapshot key and the input to every subkey.
fn derive_key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, KeystoreError> {
    let params = argon2::Params::new(
        64 * 1024, // m_cost: 64 MB memory
        3,         // t_cost: 3 iterations
        4,         // p_cost: 4 parallel lanes
        Some(32),  // output length: 32 bytes
    )
    .map_err(|e| KeystoreError::Memory(format!("Argon2 params error: {e}")))?;

    let argon2 = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);

    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|e| KeystoreError::Memory(format!("Argon2 hash failed: {e}")))?;
    Ok(key)
}

/// A Stronghold key provider for the master key.
fn key_provider(master: &[u8; 32]) -> Result<KeyProvider, KeystoreError> {
    KeyProvider::try_from(Zeroizing::new(master.to_vec()))
        .map_err(|e| KeystoreError::Memory(format!("{e:?}")))
}

/// Expand a purpose-specific 32-byte subkey from the master key with
/// HKDF-SHA256, so several independent keys (DB, node, content) come from
/// one Argon2id run.
fn derive_subkey(master: &[u8; 32], info: &[u8]) -> [u8; 32] {
    use hkdf::Hkdf;
    use sha2::Sha256;

    let hk = Hkdf::<Sha256>::new(None, master);
    let mut subkey = [0u8; 32];
    hk.expand(info, &mut subkey).expect("hkdf expand");
    subkey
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
        let created = Keystore::create(directory.path(), "testpassword").expect("create vault");
        created
            .store_mnemonic("test mnemonic")
            .expect("store mnemonic");
        let keys = (
            created.derive_db_key(),
            created.derive_node_key(),
            created.derive_content_key(),
        );

        let salt = fs::read(directory.path().join("vault_salt.bin")).expect("salt");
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
            .join("alexandria_test_vault")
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
        let ks = Keystore::create(&dir, "testpassword").expect("create failed");
        assert!(Keystore::exists(&dir));
        let debug = format!("{ks:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(dir.to_string_lossy().as_ref()));
        assert!(!debug.contains("testpassword"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn create_vault_twice_fails() {
        let dir = temp_vault_dir();
        let _ks = Keystore::create(&dir, "testpassword").expect("create failed");
        let err = Keystore::create(&dir, "testpassword");
        assert!(err.is_err());
        assert!(
            matches!(err.unwrap_err(), KeystoreError::VaultAlreadyExists(_)),
            "expected VaultAlreadyExists"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn store_and_retrieve_mnemonic() {
        let dir = temp_vault_dir();
        let ks = Keystore::create(&dir, "testpassword").expect("create failed");

        let mnemonic = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        ks.store_mnemonic(mnemonic).expect("store failed");

        let retrieved = ks.retrieve_mnemonic().expect("retrieve failed");
        assert_eq!(mnemonic, retrieved);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_with_correct_password() {
        let dir = temp_vault_dir();
        let ks = Keystore::create(&dir, "correctpassword").expect("create failed");

        let mnemonic = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong";
        ks.store_mnemonic(mnemonic).expect("store failed");

        // Lock and drop
        ks.lock().expect("lock failed");

        // Re-open with correct password
        let ks2 = Keystore::open(&dir, "correctpassword").expect("open failed");
        let retrieved = ks2.retrieve_mnemonic().expect("retrieve failed");
        assert_eq!(mnemonic, retrieved);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_with_wrong_password_fails() {
        let dir = temp_vault_dir();
        let ks = Keystore::create(&dir, "correctpassword").expect("create failed");
        ks.lock().expect("lock failed");

        let result = Keystore::open(&dir, "wrongpassword");
        assert!(result.is_err());
        assert!(
            matches!(result.unwrap_err(), KeystoreError::IncorrectPassword),
            "expected IncorrectPassword"
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_vault_with_an_earlier_salt_file_opens_and_keeps_only_the_salt() {
        let dir = tempfile::TempDir::new().expect("temporary vault");
        create_with_mnemonic(dir.path(), "testpassword");
        let salt_path = dir.path().join("vault_salt.bin");
        let salt = fs::read(&salt_path).expect("read salt");
        let earlier = [salt.as_slice(), &[5u8; 32]].concat();

        for password in ["wrongpassword", "testpassword"] {
            fs::write(&salt_path, &earlier).expect("write earlier salt file");
            let opened = Keystore::open(dir.path(), password);
            assert_eq!(opened.is_ok(), password == "testpassword");
            assert_eq!(fs::read(&salt_path).expect("read salt"), salt);
        }
    }

    #[test]
    fn a_damaged_vault_is_not_reported_as_a_wrong_password() {
        let dir = tempfile::TempDir::new().expect("temporary vault");
        create_with_mnemonic(dir.path(), "testpassword");
        let vault_path = dir.path().join(SNAPSHOT_FILENAME);
        let vault = fs::read(&vault_path).expect("read vault");

        let mut last_byte_changed = vault.clone();
        *last_byte_changed.last_mut().unwrap() ^= 1;
        fs::write(&vault_path, &last_byte_changed).expect("change vault");
        assert!(matches!(
            Keystore::open(dir.path(), "testpassword"),
            Err(KeystoreError::Damaged(_))
        ));

        fs::write(&vault_path, &vault[..10]).expect("truncate vault");
        assert!(matches!(
            Keystore::open(dir.path(), "testpassword"),
            Err(KeystoreError::Damaged(_))
        ));

        fs::write(&vault_path, &vault).expect("restore vault");
        fs::remove_file(dir.path().join("vault_salt.bin")).expect("remove salt");
        let error = Keystore::open(dir.path(), "testpassword").expect_err("no salt");
        assert!(matches!(error, KeystoreError::Damaged(_)));
        assert!(!error.to_string().contains("password"));
    }

    #[test]
    fn a_family_vault_that_does_not_match_its_unlock_record_is_damaged() {
        let dir = tempfile::TempDir::new().expect("temporary vault");
        create_with_mnemonic(dir.path(), "inner password");
        super::super::family_unlock::install(
            dir.path(),
            crate::profile::UnlockMode::AdultAssisted,
            "assisted password",
            &super::super::family_unlock::random_vault_password(),
        )
        .expect("install unlock record");

        assert!(matches!(
            Keystore::open(dir.path(), "wrongpassword"),
            Err(KeystoreError::IncorrectPassword)
        ));
        assert!(matches!(
            Keystore::open(dir.path(), "assisted password"),
            Err(KeystoreError::Damaged(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn vault_files_are_readable_by_the_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::TempDir::new().expect("temporary folder");
        let dir = root.path().join("vault");
        create_with_mnemonic(&dir, "testpassword");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(files.len(), 2, "{files:?}");
        for file in files {
            assert_eq!(mode(&file), 0o600, "{}", file.display());
        }
    }

    fn create_with_mnemonic(dir: &Path, password: &str) {
        #[allow(unused_mut)]
        let mut keystore = Keystore::create(dir, password).expect("create vault");
        keystore
            .store_mnemonic("test mnemonic")
            .expect("store mnemonic");
    }

    #[test]
    fn open_nonexistent_vault_fails() {
        let dir = temp_vault_dir();
        let result = Keystore::open(&dir, "anypassword");
        assert!(result.is_err());
        assert!(
            matches!(result.unwrap_err(), KeystoreError::VaultNotFound(_)),
            "expected VaultNotFound"
        );
        fs::remove_dir_all(&dir).ok();
    }
}
