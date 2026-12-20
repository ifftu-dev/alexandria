//! The identity that signs credentials: a classical Ed25519 signing key, its
//! post-quantum ML-DSA-65 credential signing key, and the four-key
//! `did:peer:4` that commits to them, carried as one value so a credential can
//! never be signed with one key and stamped with another DID.

use alexandria_verify::vc::sign::HybridSigningKey;
use ed25519_dalek::SigningKey;

use super::CredentialError;
use crate::crypto::did::Did;
use crate::crypto::keystore::Keystore;
use crate::crypto::wallet::{self, Wallet};

/// A hybrid signing keypair (Ed25519 + ML-DSA-65) and its committed 4-key
/// `did:peer:4` identity.
#[derive(Clone)]
pub struct Issuer {
    signing_keys: HybridSigningKey,
    did: Did,
}

impl Issuer {
    /// The issuer behind `key`; derives a deterministic 4-key `did:peer:4`
    /// identity (for tests and standalone key callers without a BIP-39 mnemonic).
    pub fn from_key(key: SigningKey) -> Self {
        let signing_keys = HybridSigningKey::from_ed25519_derived(key);
        let did = signing_keys.short_did().clone();
        Self { signing_keys, did }
    }

    /// The issuer behind an unlocked wallet, carrying all four recovery-phrase
    /// derived public keys in its `did:peer:4` document.
    pub fn from_wallet(wallet: &Wallet) -> Self {
        let signing_keys = wallet.hybrid_signing_key();
        let did = wallet.did.clone();
        Self { signing_keys, did }
    }

    /// The profile's issuer, read from its keystore. Refused while the
    /// vault is locked. The keystore lock is released before the wallet is
    /// derived.
    pub async fn from_keystore(
        keystore: &tokio::sync::Mutex<Option<Keystore>>,
    ) -> Result<Self, CredentialError> {
        let ks_guard = keystore.lock().await;
        let ks = ks_guard.as_ref().ok_or(CredentialError::VaultLocked)?;
        let mnemonic = ks
            .retrieve_mnemonic()
            .map_err(|e| CredentialError::Vault(e.to_string()))?;
        drop(ks_guard);
        let w = wallet::wallet_from_mnemonic(&mnemonic)
            .map_err(|e| CredentialError::Vault(e.to_string()))?;
        Ok(Self::from_wallet(&w))
    }

    /// The Ed25519 signing key (for presentations, directory proofs, etc.).
    pub fn key(&self) -> &SigningKey {
        self.signing_keys.ed25519()
    }

    /// Both credential signing keys (Ed25519 + ML-DSA-65).
    pub fn signing_keys(&self) -> &HybridSigningKey {
        &self.signing_keys
    }

    pub fn did(&self) -> &Did {
        &self.did
    }

    /// Long-form `did:peer:4zQm...:z...` carrying the 4-key identity document.
    pub fn long_did(&self) -> &Did {
        self.signing_keys.long_did()
    }

    /// The Ed25519 key and DID apart, for signing something other than a
    /// credential (a directory proof, an organisation response).
    pub fn into_parts(self) -> (SigningKey, Did) {
        (self.signing_keys.ed25519().clone(), self.did)
    }

    /// The full hybrid signing key (carrying all four `did:peer:4` public keys)
    /// and short DID apart.
    pub fn into_hybrid_parts(self) -> (HybridSigningKey, Did) {
        (self.signing_keys, self.did)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fixtures::test_key;
    use crate::credentials::CredentialError;

    #[tokio::test]
    async fn a_locked_vault_has_no_issuer() {
        let locked = tokio::sync::Mutex::new(None);
        let error = Issuer::from_keystore(&locked).await.err().unwrap();
        assert!(matches!(error, CredentialError::VaultLocked), "{error:?}");
        assert_eq!(error.to_string(), "vault is locked — unlock first");
    }

    #[test]
    fn the_did_is_the_keys_own() {
        let key = test_key("issuer");
        let issuer = Issuer::from_key(key.clone());
        let expected = HybridSigningKey::from_ed25519_derived(key.clone());
        assert_eq!(issuer.did(), expected.short_did());
        assert_eq!(issuer.long_did(), expected.long_did());
        assert_eq!(issuer.key().to_bytes(), key.to_bytes());
    }
}
