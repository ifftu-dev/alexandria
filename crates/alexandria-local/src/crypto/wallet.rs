use alexandria_verify::did::{
    Did, IdentityPublicKeys, SLHDSA192S_PUBLIC_KEY_LEN, XWING_PUBLIC_KEY_LEN,
};
use alexandria_verify::vc::sign::{HybridSigningKey, MlDsa65SigningKey};
use bip39::{Language, Mnemonic};
use ed25519_dalek::SigningKey;
use hkdf::Hkdf;
use pallas_addresses::{
    Address, Network, ShelleyAddress, ShelleyDelegationPart, ShelleyPaymentPart, StakeAddress,
};
use pallas_crypto::hash::Hasher;
use pallas_crypto::key::ed25519::SecretKeyExtended;
use pallas_wallet::hd::Bip32PrivateKey;
use sha2::Sha256;
use slh_dsa::signature::Keypair as SlhKeypair;
use slh_dsa::{Sha2_192s, SigningKey as SlhDsa192sSigningKey};
use thiserror::Error;
use x_wing::{DecapsulationKey as XWingDecapsulationKey, Decapsulator as _, KeyExport as _};
use zeroize::{Zeroize, Zeroizing};

#[derive(Error, Debug)]
pub enum WalletError {
    #[error("invalid mnemonic phrase: {0}")]
    InvalidMnemonic(String),
    #[error("key derivation failed: {0}")]
    DerivationFailed(String),
}

/// A Cardano wallet derived from a BIP-39 mnemonic.
///
/// Key derivation follows CIP-1852 (purpose=1852, coin_type=1815):
///   m / 1852' / 1815' / 0' / role / index
///
/// We derive:
///   - Payment key: m/1852'/1815'/0'/0/0 (for receiving NFTs)
///   - Stake key:   m/1852'/1815'/0'/2/0 (persistent identity)
///   - Signing key: m/1852'/1815'/0'/0/0 (for Ed25519 signatures)
///
/// Uses pallas for proper Icarus-style BIP32-Ed25519 derivation and
/// bech32 address encoding (addr_test1... / stake_test1... for preprod).
/// Note: `Clone` intentionally not derived — prevents accidental duplication
/// of secret key material in memory. `Drop` zeros all sensitive fields.
pub struct Wallet {
    /// The BIP-39 mnemonic phrase (24 words).
    pub mnemonic: String,
    /// Ed25519 identity/credential signing key (`#key-ed25519`), derived from
    /// the BIP-39 seed via domain-separated HKDF-SHA256 (separate from Cardano
    /// chain keys and P2P transport keys per RFC 10073).
    pub signing_key: SigningKey,
    /// Post-quantum ML-DSA-65 (FIPS 204) credential signing key (`#key-mldsa65`)
    /// derived from the BIP-39 seed via domain-separated HKDF-SHA256.
    /// Wiped on drop via `ZeroizeOnDrop`.
    pub credential_mldsa65_key: MlDsa65SigningKey,
    /// Post-quantum SLH-DSA-SHA2-192s (FIPS 205) hash-based reserve key
    /// (`#key-slhdsa192s`), derived from the BIP-39 seed via domain-separated
    /// HKDF-SHA256. Signs nothing day-to-day; wiped on drop via `ZeroizeOnDrop`.
    pub reserve_slhdsa192s_key: Box<SlhDsa192sSigningKey<Sha2_192s>>,
    /// Post-quantum hybrid X-Wing (ML-KEM-768 + X25519) sealing decapsulation
    /// key (`#key-xwing`), derived from the BIP-39 seed via domain-separated
    /// HKDF-SHA256. Wiped on drop via `ZeroizeOnDrop`.
    pub sealing_xwing_key: Box<XWingDecapsulationKey>,
    /// The four public keys committed to by this identity's `did:peer:4` document.
    pub identity_keys: Box<IdentityPublicKeys>,
    /// Short-form `did:peer:4zQm...` identifier (57 chars) committing to all 4 keys.
    pub did: Did,
    /// Long-form `did:peer:4zQm...:z...` identifier carrying the encoded key document.
    pub did_long: Did,
    /// Raw BIP32-Ed25519 extended payment key (64 bytes: 32-byte scalar + 32-byte extension).
    /// Needed by pallas-txbuilder for Cardano transaction signing (uses `PrivateKey::Extended`).
    pub payment_key_extended: [u8; 64],
    /// Raw BIP32-Ed25519 extended stake key (64 bytes: 32-byte scalar + 32-byte extension).
    /// Required to additionally sign txs (e.g. stake-pubkey registration) that
    /// must carry a vkey witness over the stake credential, not just the
    /// payment credential.
    pub stake_key_extended: [u8; 64],
    /// The Cardano stake address (bech32, starts with "stake_test1..." on preprod).
    /// Derived from the stake key at m/1852'/1815'/0'/2/0.
    pub stake_address: String,
    /// The Cardano payment address (bech32, starts with "addr_test1..." on preprod).
    pub payment_address: String,
    /// Blake2b-224 hash of the payment public key (28 bytes).
    /// Used for NativeScript policy creation and disclosed signers.
    pub payment_key_hash: [u8; 28],
    /// Blake2b-224 hash of the stake public key (28 bytes). Used by
    /// stake-pubkey registration as the on-chain identifier and to
    /// populate `required_signers` on registration txs.
    pub stake_key_hash: [u8; 28],
}

impl Wallet {
    /// Construct the hybrid credential signing keypair paired with this wallet's
    /// full four-key `did:peer:4` identity document.
    pub fn hybrid_signing_key(&self) -> HybridSigningKey {
        HybridSigningKey::new_with_identity(
            SigningKey::from_bytes(&self.signing_key.to_bytes()),
            self.credential_mldsa65_key.clone(),
            self.identity_keys.slhdsa192s,
            *self.identity_keys.xwing,
        )
    }
}

impl std::fmt::Debug for Wallet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Wallet values are routinely carried through async/background error
        // paths. Keep Debug safe for contextual logging: even the public
        // addresses and key hashes identify the learner and do not belong in
        // an automatic diagnostic dump.
        f.debug_struct("Wallet")
            .field("secret_material", &"<redacted>")
            .field("public_identity", &"<redacted>")
            .finish()
    }
}

impl Drop for Wallet {
    fn drop(&mut self) {
        self.mnemonic.zeroize();
        // `SigningKey` has `ZeroizeOnDrop` enabled through its default
        // features. Rust drops fields after this method returns, so its own
        // implementation clears the secret without raw-pointer replacement.
        self.payment_key_extended.zeroize();
        self.stake_key_extended.zeroize();
        self.payment_key_hash.zeroize();
        self.stake_key_hash.zeroize();
    }
}

/// The Cardano network to use for address generation.
/// Preprod testnet for development, mainnet for production.
const CARDANO_NETWORK: Network = Network::Testnet;

/// CIP-1852 derivation path constants.
const PURPOSE: u32 = 1852;
const COIN_TYPE: u32 = 1815;
const ACCOUNT: u32 = 0;
const PAYMENT_ROLE: u32 = 0;
const STAKE_ROLE: u32 = 2;
const ADDRESS_INDEX: u32 = 0;
/// Pallas encodes an HD private key as a 64-byte extended Ed25519 secret
/// followed by a 32-byte chain code.
const BIP32_PRIVATE_KEY_SIZE: usize = SecretKeyExtended::SIZE + 32;
/// HKDF-SHA256 salt for post-quantum 4-key identity derivation.
const PQC_KDF_SALT: &[u8] = b"alexandria-pqc-kdf-v1";
/// HKDF-SHA256 domain info for the Ed25519 identity/credential signing key (`#key-ed25519`).
const IDENTITY_ED25519_INFO: &[u8] = b"alexandria:identity-signing:ed25519:v1";
/// HKDF-SHA256 domain info for the ML-DSA-65 credential signing key (`#key-mldsa65`).
const CREDENTIAL_MLDSA65_INFO: &[u8] = b"alexandria:credential-signing:ml-dsa-65:v1";
/// HKDF-SHA256 domain info for the SLH-DSA-SHA2-192s reserve key (`#key-slhdsa192s`).
const RESERVE_SLHDSA192S_INFO: &[u8] = b"alexandria:identity-reserve:slh-dsa-sha2-192s:v1";
/// HKDF-SHA256 domain info for the X-Wing sealing key (`#key-xwing`).
const SEALING_XWING_INFO: &[u8] = b"alexandria:identity-sealing:x-wing:v1";

/// Generate a new wallet with a fresh 24-word mnemonic.
pub fn generate_wallet() -> Result<Wallet, WalletError> {
    let mnemonic = Mnemonic::generate_in(Language::English, 24)
        .map_err(|e| WalletError::InvalidMnemonic(e.to_string()))?;
    wallet_from_mnemonic(&mnemonic.to_string())
}

/// Restore a wallet from an existing mnemonic phrase.
pub fn wallet_from_mnemonic(phrase: &str) -> Result<Wallet, WalletError> {
    let mnemonic = Mnemonic::parse_in(Language::English, phrase)
        .map_err(|e| WalletError::InvalidMnemonic(e.to_string()))?;

    let mnemonic_str = mnemonic.to_string();

    // Derive master key using Icarus-style derivation (PBKDF2-HMAC-SHA512).
    // pallas-wallet handles this correctly via from_bip39_mnenomic.
    let master = Bip32PrivateKey::from_bip39_mnenomic(mnemonic_str.clone(), String::new())
        .map_err(|e| WalletError::DerivationFailed(format!("master key derivation: {e}")))?;

    // CIP-1852 account key: m/1852'/1815'/0'
    let account = master
        .derive(harden(PURPOSE))
        .derive(harden(COIN_TYPE))
        .derive(harden(ACCOUNT));

    // Payment key: m/1852'/1815'/0'/0/0
    let payment_bip32 = account.derive(PAYMENT_ROLE).derive(ADDRESS_INDEX);

    // Stake key: m/1852'/1815'/0'/2/0
    let stake_bip32 = account.derive(STAKE_ROLE).derive(ADDRESS_INDEX);

    // Extract Ed25519 public keys and compute Blake2b-224 key hashes
    let payment_pub = payment_bip32.to_public().to_ed25519_pubkey();
    let stake_pub = stake_bip32.to_public().to_ed25519_pubkey();

    let payment_key_hash = Hasher::<224>::hash(payment_pub.as_ref());
    let stake_key_hash = Hasher::<224>::hash(stake_pub.as_ref());

    // Construct Shelley-era base address (payment + stake delegation)
    let shelley_addr = ShelleyAddress::new(
        CARDANO_NETWORK,
        ShelleyPaymentPart::key_hash(payment_key_hash),
        ShelleyDelegationPart::key_hash(stake_key_hash),
    );
    let payment_address = Address::from(shelley_addr.clone())
        .to_bech32()
        .map_err(|e| WalletError::DerivationFailed(format!("payment address bech32: {e}")))?;

    // Construct stake address via TryFrom<ShelleyAddress>
    let stake_addr: StakeAddress = shelley_addr
        .try_into()
        .map_err(|e| WalletError::DerivationFailed(format!("stake address conversion: {e}")))?;
    let stake_address = stake_addr
        .to_bech32()
        .map_err(|e| WalletError::DerivationFailed(format!("stake address bech32: {e}")))?;

    // Extract the raw extended key bytes (64 bytes) for pallas-txbuilder signing.
    let payment_key_extended = extract_extended_key_bytes(&payment_bip32)?;
    let stake_key_extended = extract_extended_key_bytes(&stake_bip32)?;

    // Derive all four `did:peer:4` identity keys independently from the BIP-39
    // recovery seed via domain-separated HKDF-SHA256 so identity/credential
    // keys never share secret material with Cardano chain keys or P2P
    // transport keys (RFC 10073 key separation).
    let bip39_seed = Zeroizing::new(mnemonic.to_seed(""));
    let hk = Hkdf::<Sha256>::new(Some(PQC_KDF_SALT), &*bip39_seed);

    let mut ed25519_seed = Zeroizing::new([0u8; 32]);
    hk.expand(IDENTITY_ED25519_INFO, &mut *ed25519_seed)
        .map_err(|_| WalletError::DerivationFailed("Ed25519 HKDF expand failed".into()))?;
    let signing_key = SigningKey::from_bytes(&ed25519_seed);

    let mut mldsa65_seed = Zeroizing::new([0u8; 32]);
    hk.expand(CREDENTIAL_MLDSA65_INFO, &mut *mldsa65_seed)
        .map_err(|_| WalletError::DerivationFailed("ML-DSA-65 HKDF expand failed".into()))?;
    let credential_mldsa65_key = MlDsa65SigningKey::from_seed(&mldsa65_seed);

    // FIPS 205 SLH-DSA-SHA2-192s takes 3 * n = 72 bytes (sk_seed || sk_prf || pk_seed, n = 24).
    let mut slhdsa_seed = Zeroizing::new([0u8; 72]);
    hk.expand(RESERVE_SLHDSA192S_INFO, &mut *slhdsa_seed)
        .map_err(|_| WalletError::DerivationFailed("SLH-DSA-192s HKDF expand failed".into()))?;
    let reserve_slhdsa192s_key = SlhDsa192sSigningKey::<Sha2_192s>::slh_keygen_internal(
        &slhdsa_seed[0..24],
        &slhdsa_seed[24..48],
        &slhdsa_seed[48..72],
    );
    let mut slhdsa192s_pk = [0u8; SLHDSA192S_PUBLIC_KEY_LEN];
    slhdsa192s_pk.copy_from_slice(reserve_slhdsa192s_key.verifying_key().to_bytes().as_slice());

    let mut xwing_seed = Zeroizing::new([0u8; 32]);
    hk.expand(SEALING_XWING_INFO, &mut *xwing_seed)
        .map_err(|_| WalletError::DerivationFailed("X-Wing HKDF expand failed".into()))?;
    let sealing_xwing_key = XWingDecapsulationKey::from(*xwing_seed);
    let mut xwing_pk = [0u8; XWING_PUBLIC_KEY_LEN];
    xwing_pk.copy_from_slice(sealing_xwing_key.encapsulation_key().to_bytes().as_slice());

    let identity_keys = IdentityPublicKeys::new(
        signing_key.verifying_key(),
        *credential_mldsa65_key.public_key_bytes(),
        slhdsa192s_pk,
        xwing_pk,
    );
    let (did, did_long) = identity_keys.to_did_pair();

    // Store the payment key hash (28 bytes) for policy/signer use.
    let payment_key_hash_pallas = payment_key_hash;
    let mut pkh_bytes = [0u8; 28];
    pkh_bytes.copy_from_slice(payment_key_hash_pallas.as_ref());
    let mut skh_bytes = [0u8; 28];
    skh_bytes.copy_from_slice(stake_key_hash.as_ref());

    Ok(Wallet {
        mnemonic: mnemonic_str,
        signing_key,
        credential_mldsa65_key,
        reserve_slhdsa192s_key: Box::new(reserve_slhdsa192s_key),
        sealing_xwing_key: Box::new(sealing_xwing_key),
        identity_keys: Box::new(identity_keys),
        did,
        did_long,
        payment_key_extended,
        stake_key_extended,
        stake_address,
        payment_address,
        payment_key_hash: pkh_bytes,
        stake_key_hash: skh_bytes,
    })
}

/// Restore a wallet from the active profile's unlocked keystore.
///
/// Releases the keystore lock before running BIP-39 / HKDF derivation so
/// callers never hold the mutex across key generation.
pub async fn from_keystore(
    keystore: &tokio::sync::Mutex<Option<crate::crypto::keystore::Keystore>>,
) -> Result<Wallet, WalletError> {
    let ks_guard = keystore.lock().await;
    let ks = ks_guard
        .as_ref()
        .ok_or_else(|| WalletError::DerivationFailed("vault is locked — unlock first".into()))?;
    let mnemonic = ks
        .retrieve_mnemonic()
        .map_err(|e| WalletError::DerivationFailed(e.to_string()))?;
    drop(ks_guard);
    wallet_from_mnemonic(&mnemonic)
}

/// Apply hardened derivation offset to an index.
fn harden(index: u32) -> u32 {
    0x8000_0000 + index
}

/// Extract the raw 64-byte extended key from a pallas Bip32PrivateKey.
///
/// pallas stores an extended BIP32-Ed25519 key (64 bytes: 32-byte scalar + 32-byte extension).
/// Both halves are needed for pallas-txbuilder's `PrivateKey::Extended` signing.
/// The first 32 bytes alone serve as the Ed25519 scalar for ed25519-dalek.
fn extract_extended_key_bytes(bip32_key: &Bip32PrivateKey) -> Result<[u8; 64], WalletError> {
    // `as_bytes` is Pallas's safe serialization boundary. Keep its temporary
    // allocation zeroizing because it contains both the signing key and chain
    // code; only the signing portion moves into the Wallet's zeroized field.
    let encoded = Zeroizing::new(bip32_key.as_bytes());
    if encoded.len() != BIP32_PRIVATE_KEY_SIZE {
        return Err(WalletError::DerivationFailed(format!(
            "unexpected BIP32 private key length: expected {BIP32_PRIVATE_KEY_SIZE}, got {}",
            encoded.len()
        )));
    }
    encoded[..SecretKeyExtended::SIZE]
        .try_into()
        .map_err(|_| WalletError::DerivationFailed("extended signing key extraction failed".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_wallet_produces_valid_wallet() {
        let wallet = generate_wallet().expect("wallet generation failed");
        assert_eq!(wallet.mnemonic.split_whitespace().count(), 24);
        // Preprod testnet addresses
        assert!(
            wallet.stake_address.starts_with("stake_test1"),
            "stake address should start with stake_test1, got: {}",
            wallet.stake_address
        );
        assert!(
            wallet.payment_address.starts_with("addr_test1"),
            "payment address should start with addr_test1, got: {}",
            wallet.payment_address
        );
    }

    #[test]
    fn wallet_from_mnemonic_is_deterministic() {
        let wallet1 = generate_wallet().expect("wallet generation failed");
        let wallet2 = wallet_from_mnemonic(&wallet1.mnemonic).expect("wallet restoration failed");

        assert_eq!(wallet1.stake_address, wallet2.stake_address);
        assert_eq!(wallet1.payment_address, wallet2.payment_address);
        assert_eq!(
            wallet1.signing_key.to_bytes(),
            wallet2.signing_key.to_bytes()
        );
    }

    #[test]
    fn different_mnemonics_produce_different_wallets() {
        let wallet1 = generate_wallet().expect("wallet generation failed");
        let wallet2 = generate_wallet().expect("wallet generation failed");
        assert_ne!(wallet1.stake_address, wallet2.stake_address);
        assert_ne!(wallet1.payment_address, wallet2.payment_address);
    }

    #[test]
    fn mnemonic_roundtrip() {
        let wallet = generate_wallet().expect("wallet generation failed");
        let phrase = wallet.mnemonic.clone();

        // Verify the mnemonic is valid BIP-39
        let parsed = Mnemonic::parse_in(Language::English, &phrase);
        assert!(parsed.is_ok());
    }

    #[test]
    fn payment_address_is_valid_bech32() {
        let wallet = generate_wallet().expect("wallet generation failed");
        // addr_test1 prefix = Shelley testnet base address (type 0x00)
        assert!(wallet.payment_address.starts_with("addr_test1"));
        // Base addresses are typically 98+ chars in bech32
        assert!(
            wallet.payment_address.len() > 50,
            "payment address too short: {}",
            wallet.payment_address
        );
    }

    #[test]
    fn stake_address_is_valid_bech32() {
        let wallet = generate_wallet().expect("wallet generation failed");
        // stake_test1 prefix = Shelley testnet stake/reward address
        assert!(wallet.stake_address.starts_with("stake_test1"));
        assert!(
            wallet.stake_address.len() > 40,
            "stake address too short: {}",
            wallet.stake_address
        );
    }

    #[test]
    fn signing_key_is_32_bytes() {
        let wallet = generate_wallet().expect("wallet generation failed");
        assert_eq!(wallet.signing_key.to_bytes().len(), 32);
    }

    #[test]
    fn signing_key_can_sign_and_verify() {
        use ed25519_dalek::Signer;
        let wallet = generate_wallet().expect("wallet generation failed");
        let message = b"hello cardano";
        let signature = wallet.signing_key.sign(message);

        let verifying_key = wallet.signing_key.verifying_key();
        use ed25519_dalek::Verifier;
        assert!(verifying_key.verify(message, &signature).is_ok());
    }

    #[test]
    fn extracted_extended_keys_match_the_derived_address_credentials() {
        let wallet = generate_wallet().expect("wallet generation failed");
        let payment = SecretKeyExtended::from_bytes(wallet.payment_key_extended)
            .expect("derived payment key must be structurally valid");
        let stake = SecretKeyExtended::from_bytes(wallet.stake_key_extended)
            .expect("derived stake key must be structurally valid");

        assert_eq!(
            Hasher::<224>::hash(payment.public_key().as_ref()).as_ref(),
            wallet.payment_key_hash.as_slice()
        );
        assert_eq!(
            Hasher::<224>::hash(stake.public_key().as_ref()).as_ref(),
            wallet.stake_key_hash.as_slice()
        );
    }

    #[test]
    fn debug_output_redacts_secrets_and_public_identity() {
        let wallet = generate_wallet().expect("wallet generation failed");
        let debug = format!("{wallet:?}");

        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(&wallet.mnemonic));
        assert!(!debug.contains(&wallet.payment_address));
        assert!(!debug.contains(&wallet.stake_address));
        assert!(!debug.contains(&hex::encode(wallet.payment_key_extended)));
        assert!(!debug.contains(&hex::encode(wallet.stake_key_extended)));
    }

    #[test]
    fn payment_address_roundtrips_through_bech32_parsing() {
        let wallet = generate_wallet().expect("wallet generation failed");
        // Parse the bech32 address back and verify it's a valid Shelley address
        let parsed = Address::from_bech32(&wallet.payment_address)
            .expect("payment address should parse as bech32");
        assert!(
            matches!(parsed, Address::Shelley(_)),
            "payment address should be Shelley type"
        );
        // Re-encode and compare
        let re_encoded = parsed.to_bech32().expect("re-encoding should succeed");
        assert_eq!(wallet.payment_address, re_encoded);
    }

    #[test]
    fn stake_address_roundtrips_through_bech32_parsing() {
        let wallet = generate_wallet().expect("wallet generation failed");
        // Parse the bech32 address back and verify it's a valid Stake address
        let parsed = Address::from_bech32(&wallet.stake_address)
            .expect("stake address should parse as bech32");
        assert!(
            matches!(parsed, Address::Stake(_)),
            "stake address should be Stake type"
        );
        // Re-encode and compare
        let re_encoded = parsed.to_bech32().expect("re-encoding should succeed");
        assert_eq!(wallet.stake_address, re_encoded);
    }

    #[test]
    fn credential_mldsa65_key_is_deterministic_and_separated_from_ed25519_key() {
        let w1 = generate_wallet().expect("wallet 1");
        let w1_restored = wallet_from_mnemonic(&w1.mnemonic).expect("restore wallet 1");
        let w2 = generate_wallet().expect("wallet 2");

        assert_eq!(
            w1.credential_mldsa65_key.public_key_bytes(),
            w1_restored.credential_mldsa65_key.public_key_bytes(),
            "same mnemonic must derive the exact same ML-DSA-65 credential key"
        );
        assert_ne!(
            w1.credential_mldsa65_key.public_key_bytes(),
            w2.credential_mldsa65_key.public_key_bytes(),
            "distinct mnemonics must derive distinct ML-DSA-65 credential keys"
        );
        // Must differ from key derived from the Ed25519 scalar alone (key separation).
        let from_ed = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
            SigningKey::from_bytes(&w1.signing_key.to_bytes()),
        );
        assert_ne!(
            w1.credential_mldsa65_key.public_key_bytes(),
            from_ed.mldsa65().public_key_bytes(),
            "wallet ML-DSA-65 key must derive from BIP-39 seed, not from the Ed25519 payment key"
        );
        // Ed25519 identity key must also be separated from Cardano payment key (RFC 10073).
        assert_ne!(
            w1.signing_key.to_bytes(),
            w1.payment_key_extended[..32],
            "Ed25519 identity key must be domain-separated from Cardano payment key"
        );
    }

    #[test]
    fn fixed_recovery_phrase_derives_deterministic_did_peer_4_and_all_four_keys() {
        // Standard BIP-39 test vector (24x "abandon" .. "art")
        const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";
        let w1 = wallet_from_mnemonic(PHRASE).expect("derive wallet 1");
        let w2 = wallet_from_mnemonic(PHRASE).expect("derive wallet 2");

        assert_eq!(w1.did, w2.did);
        assert_eq!(w1.did_long, w2.did_long);
        assert_eq!(w1.identity_keys, w2.identity_keys);
        assert!(w1.did.as_str().starts_with("did:peer:4zQm"));
        assert_eq!(
            w1.did.as_str().len(),
            alexandria_verify::did::SHORT_PEER_DID_4_LEN
        );
        // Decoded long-form DID must match all four derived public keys exactly.
        let decoded =
            IdentityPublicKeys::from_long_did_matching_short(&w1.did, w1.did_long.as_str())
                .expect("long DID must hash-verify against short DID");
        assert_eq!(decoded, *w1.identity_keys);
        assert_eq!(decoded.ed25519, w1.signing_key.verifying_key());
        assert_eq!(
            *decoded.mldsa65,
            *w1.credential_mldsa65_key.public_key_bytes()
        );
        assert_eq!(
            decoded.slhdsa192s.as_slice(),
            w1.reserve_slhdsa192s_key
                .verifying_key()
                .to_bytes()
                .as_slice()
        );
        assert_eq!(
            decoded.xwing.as_slice(),
            w1.sealing_xwing_key
                .encapsulation_key()
                .to_bytes()
                .as_slice()
        );
    }
}
