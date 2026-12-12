//! Hybrid post-quantum public-key sealing built on X-Wing (ML-KEM-768 + X25519)
//! and AES-256-GCM.
//!
//! Wire format (`AXW1`):
//! ```text
//! magic(4 B)          = b"AXW1"
//! kem_ciphertext(1120 B) = ML-KEM-768 ciphertext(1088 B) || X25519 ephemeral pk(32 B)
//! nonce(12 B)         = random 96-bit AES-256-GCM nonce
//! aead_ciphertext(N + 16 B) = AES-256-GCM(aead_key, nonce, plaintext, full_aad)
//! ```
//!
//! Each call to [`seal`] draws fresh ephemeral randomness from `OsRng` for both
//! the X-Wing KEM encapsulation (64 B) and the AES-256-GCM nonce (12 B). The
//! 32-byte X-Wing shared secret is expanded with HKDF-SHA256 using the 1,120-byte
//! KEM ciphertext as salt and the caller's per-purpose `domain` string as info.
//! Both `domain` and caller `aad` are authenticated in the AES-256-GCM tag.
//!
//! Decapsulation uses [`x_wing::DecapsulationKeyRejectNonContrib`] so
//! non-contributory X25519 points (RFC 7748) are rejected.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use alexandria_verify::did::IdentityPublicKeys;
use hkdf::Hkdf;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sha2::Sha256;
use thiserror::Error;
use x_wing::{
    Ciphertext, DecapsulationKey, DecapsulationKeyRejectNonContrib, EncapsulationKey,
    TryDecapsulate as _, CIPHERTEXT_SIZE, DECAPSULATION_KEY_SIZE, ENCAPSULATION_KEY_SIZE,
    ENCAPSULATION_RANDOMNESS_SIZE,
};
use zeroize::Zeroizing;

/// Versioned 4-byte envelope header identifying Alexandria X-Wing sealing v1.
pub const SEAL_MAGIC: [u8; 4] = *b"AXW1";
/// Length in bytes of an X-Wing encapsulation (public) key (`1184 B` ML-KEM-768 || `32 B` X25519).
pub const XWING_ENCAPSULATION_KEY_LEN: usize = ENCAPSULATION_KEY_SIZE;
/// Length in bytes of an X-Wing decapsulation (private) key seed.
pub const XWING_DECAPSULATION_KEY_LEN: usize = DECAPSULATION_KEY_SIZE;
/// Length in bytes of an X-Wing KEM ciphertext (`1088 B` ML-KEM-768 || `32 B` X25519).
pub const XWING_CIPHERTEXT_LEN: usize = CIPHERTEXT_SIZE;
/// AES-256-GCM nonce size in bytes.
const NONCE_LEN: usize = 12;
/// AES-256-GCM authentication tag size in bytes.
const TAG_LEN: usize = 16;
/// Fixed framing overhead in bytes: `magic(4) + kem_ct(1120) + nonce(12) + tag(16) = 1152`.
pub const SEAL_OVERHEAD: usize = SEAL_MAGIC.len() + XWING_CIPHERTEXT_LEN + NONCE_LEN + TAG_LEN;

#[derive(Error, Debug)]
pub enum SealError {
    #[error("invalid X-Wing public key: {0}")]
    InvalidPublicKey(String),
    #[error("invalid X-Wing secret key: {0}")]
    InvalidSecretKey(String),
    #[error("invalid sealed envelope: {0}")]
    InvalidEnvelope(String),
    #[error("unsupported sealed envelope version")]
    UnsupportedVersion,
    #[error("key derivation failed")]
    KeyDerivation,
    #[error("encryption failed")]
    EncryptionFailed,
    #[error("decryption failed")]
    DecryptionFailed,
    #[error("serialization failed: {0}")]
    Serialization(String),
}

/// Parse and validate a 1,216-byte X-Wing encapsulation key.
pub fn parse_encapsulation_key(bytes: &[u8]) -> Result<EncapsulationKey, SealError> {
    if bytes.len() != XWING_ENCAPSULATION_KEY_LEN {
        return Err(SealError::InvalidPublicKey(format!(
            "expected {} bytes, got {}",
            XWING_ENCAPSULATION_KEY_LEN,
            bytes.len()
        )));
    }
    EncapsulationKey::try_from(bytes)
        .map_err(|_| SealError::InvalidPublicKey("malformed ML-KEM-768 / X25519 key".into()))
}

/// Extract and validate the `#key-xwing` encapsulation key from a hash-verified
/// `did:peer:4` [`IdentityPublicKeys`] record.
pub fn encapsulation_key_from_identity(
    identity: &IdentityPublicKeys,
) -> Result<EncapsulationKey, SealError> {
    parse_encapsulation_key(identity.xwing.as_slice())
}

/// Parse a 32-byte X-Wing decapsulation key seed.
pub fn parse_decapsulation_key(bytes: &[u8]) -> Result<DecapsulationKey, SealError> {
    let seed: [u8; XWING_DECAPSULATION_KEY_LEN] = bytes.try_into().map_err(|_| {
        SealError::InvalidSecretKey(format!(
            "expected {} bytes, got {}",
            XWING_DECAPSULATION_KEY_LEN,
            bytes.len()
        ))
    })?;
    Ok(DecapsulationKey::from(seed))
}

/// Build the full AEAD associated data binding the wire magic, domain string,
/// and caller context without ambiguity (`magic || u32_be(domain.len) || domain || aad`).
fn build_aad(domain: &[u8], aad: &[u8]) -> Result<Vec<u8>, SealError> {
    let domain_len = u32::try_from(domain.len())
        .map_err(|_| SealError::InvalidEnvelope("domain label too long".into()))?;
    let mut out = Vec::with_capacity(SEAL_MAGIC.len() + 4 + domain.len() + aad.len());
    out.extend_from_slice(&SEAL_MAGIC);
    out.extend_from_slice(&domain_len.to_be_bytes());
    out.extend_from_slice(domain);
    out.extend_from_slice(aad);
    Ok(out)
}

fn derive_aead_key(
    kem_ct: &[u8],
    shared_secret: &[u8],
    domain: &[u8],
) -> Result<Zeroizing<[u8; 32]>, SealError> {
    let mut key = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(kem_ct), shared_secret)
        .expand(domain, key.as_mut())
        .map_err(|_| SealError::KeyDerivation)?;
    Ok(key)
}

/// Validate envelope framing (magic version + minimum size) without decrypting.
pub fn validate_envelope_header(sealed: &[u8]) -> Result<(), SealError> {
    if sealed.len() < SEAL_OVERHEAD {
        return Err(SealError::InvalidEnvelope(format!(
            "envelope too short: expected at least {SEAL_OVERHEAD} bytes, got {}",
            sealed.len()
        )));
    }
    if sealed[..SEAL_MAGIC.len()] != SEAL_MAGIC {
        return Err(SealError::UnsupportedVersion);
    }
    Ok(())
}

/// Seal `plaintext` to `recipient_pk` using fresh ephemeral X-Wing randomness,
/// HKDF-SHA256 domain separation (`domain`), and AES-256-GCM with `aad`.
pub fn seal(
    recipient_pk: &EncapsulationKey,
    domain: &[u8],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, SealError> {
    let mut randomness = Zeroizing::new([0u8; ENCAPSULATION_RANDOMNESS_SIZE]);
    OsRng.fill_bytes(randomness.as_mut());
    let (kem_ct, shared_secret) = recipient_pk.encapsulate_deterministic((&*randomness).into());
    let shared_secret = Zeroizing::new(shared_secret);

    let aead_key = derive_aead_key(kem_ct.as_slice(), shared_secret.as_slice(), domain)?;
    let cipher = Aes256Gcm::new_from_slice(&*aead_key).map_err(|_| SealError::EncryptionFailed)?;

    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let full_aad = build_aad(domain, aad)?;

    let aead_ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: &full_aad,
            },
        )
        .map_err(|_| SealError::EncryptionFailed)?;

    let mut out =
        Vec::with_capacity(SEAL_MAGIC.len() + XWING_CIPHERTEXT_LEN + NONCE_LEN + aead_ct.len());
    out.extend_from_slice(&SEAL_MAGIC);
    out.extend_from_slice(kem_ct.as_slice());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&aead_ct);
    Ok(out)
}

/// Open an envelope produced by [`seal`] using `recipient_sk`.
///
/// Rejects unknown/legacy versions, truncated envelopes, non-contributory
/// X25519 points, tampered KEM ciphertexts, wrong `domain` or `aad`, and
/// tampered AEAD tags.
pub fn open(
    recipient_sk: &DecapsulationKey,
    domain: &[u8],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, SealError> {
    validate_envelope_header(sealed)?;

    let ct_start = SEAL_MAGIC.len();
    let nonce_start = ct_start + XWING_CIPHERTEXT_LEN;
    let body_start = nonce_start + NONCE_LEN;

    let mut kem_ct = Ciphertext::default();
    kem_ct
        .as_mut_slice()
        .copy_from_slice(&sealed[ct_start..nonce_start]);
    let nonce = Nonce::from_slice(&sealed[nonce_start..body_start]);
    let aead_ct = &sealed[body_start..];

    let strict_sk = DecapsulationKeyRejectNonContrib::from(*recipient_sk.as_bytes());
    let shared_secret = Zeroizing::new(
        strict_sk
            .try_decapsulate(&kem_ct)
            .map_err(|_| SealError::DecryptionFailed)?,
    );

    let aead_key = derive_aead_key(kem_ct.as_slice(), shared_secret.as_slice(), domain)?;
    let cipher = Aes256Gcm::new_from_slice(&*aead_key).map_err(|_| SealError::DecryptionFailed)?;
    let full_aad = build_aad(domain, aad)?;

    cipher
        .decrypt(
            nonce,
            Payload {
                msg: aead_ct,
                aad: &full_aad,
            },
        )
        .map_err(|_| SealError::DecryptionFailed)
}

/// Serialize `value` as JSON and seal it with [`seal`].
pub fn seal_json<T: Serialize>(
    recipient_pk: &EncapsulationKey,
    domain: &[u8],
    aad: &[u8],
    value: &T,
) -> Result<Vec<u8>, SealError> {
    let plaintext = Zeroizing::new(
        serde_json::to_vec(value).map_err(|e| SealError::Serialization(e.to_string()))?,
    );
    seal(recipient_pk, domain, aad, &plaintext)
}

/// Open an envelope produced by [`seal_json`] and deserialize the JSON payload.
pub fn open_json<T: DeserializeOwned>(
    recipient_sk: &DecapsulationKey,
    domain: &[u8],
    aad: &[u8],
    sealed: &[u8],
) -> Result<T, SealError> {
    let plaintext = Zeroizing::new(open(recipient_sk, domain, aad, sealed)?);
    serde_json::from_slice(&plaintext).map_err(|e| SealError::Serialization(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::wallet::generate_wallet;
    use x_wing::Decapsulator as _;

    const TEST_DOMAIN: &[u8] = b"alexandria:seal:test:v1";

    fn keypair(seed: u8) -> (DecapsulationKey, EncapsulationKey) {
        let sk = DecapsulationKey::from([seed; DECAPSULATION_KEY_SIZE]);
        let pk = sk.encapsulation_key().clone();
        (sk, pk)
    }

    #[test]
    fn roundtrip_seals_to_wallet_did_peer_4_xwing_key() {
        let recipient = generate_wallet().expect("wallet");
        let resolved = IdentityPublicKeys::from_long_did_matching_short(
            &recipient.did,
            recipient.did_long.as_str(),
        )
        .expect("hash-verified did:peer:4");
        let recipient_pk = encapsulation_key_from_identity(&resolved).expect("valid x-wing pk");

        let msg = b"hybrid post-quantum sealed payload";
        let aad = b"sender:did-a|recipient:did-b";
        let sealed = seal(&recipient_pk, TEST_DOMAIN, aad, msg).expect("seal");
        assert_eq!(sealed.len(), SEAL_OVERHEAD + msg.len());
        assert_eq!(&sealed[..4], &SEAL_MAGIC);

        let opened = open(&recipient.sealing_xwing_key, TEST_DOMAIN, aad, &sealed).expect("open");
        assert_eq!(opened, msg);
    }

    #[test]
    fn fresh_ephemeral_randomness_produces_distinct_ciphertexts() {
        let (sk, pk) = keypair(7);
        let msg = b"identical plaintext";

        let c1 = seal(&pk, TEST_DOMAIN, b"ctx", msg).expect("seal 1");
        let c2 = seal(&pk, TEST_DOMAIN, b"ctx", msg).expect("seal 2");
        assert_ne!(c1, c2, "two seal calls must use fresh ephemeral randomness");
        assert_ne!(
            &c1[4..4 + XWING_CIPHERTEXT_LEN],
            &c2[4..4 + XWING_CIPHERTEXT_LEN],
            "X-Wing KEM ciphertexts must differ per call"
        );
        assert_eq!(open(&sk, TEST_DOMAIN, b"ctx", &c1).unwrap(), msg);
        assert_eq!(open(&sk, TEST_DOMAIN, b"ctx", &c2).unwrap(), msg);
    }

    #[test]
    fn rejects_wrong_recipient_key_wrong_domain_and_wrong_aad() {
        let (_alice_sk, alice_pk) = keypair(1);
        let (bob_sk, _bob_pk) = keypair(2);
        let (alice_sk, _) = keypair(1);

        let sealed = seal(&alice_pk, TEST_DOMAIN, b"aad-1", b"secret").expect("seal");

        assert!(matches!(
            open(&bob_sk, TEST_DOMAIN, b"aad-1", &sealed),
            Err(SealError::DecryptionFailed)
        ));
        assert!(matches!(
            open(&alice_sk, b"alexandria:seal:other:v1", b"aad-1", &sealed),
            Err(SealError::DecryptionFailed)
        ));
        assert!(matches!(
            open(&alice_sk, TEST_DOMAIN, b"aad-2", &sealed),
            Err(SealError::DecryptionFailed)
        ));
    }

    #[test]
    fn rejects_tampered_kem_ciphertext_nonce_and_aead_tag() {
        let (sk, pk) = keypair(3);
        let sealed = seal(&pk, TEST_DOMAIN, b"aad", b"payload").expect("seal");

        // Flip a byte inside the ML-KEM-768 portion of the X-Wing ciphertext.
        let mut tampered_mlkem = sealed.clone();
        tampered_mlkem[10] ^= 0x01;
        assert!(open(&sk, TEST_DOMAIN, b"aad", &tampered_mlkem).is_err());

        // Flip a byte inside the X25519 portion of the X-Wing ciphertext.
        let mut tampered_x25519 = sealed.clone();
        tampered_x25519[4 + 1088 + 5] ^= 0x01;
        assert!(open(&sk, TEST_DOMAIN, b"aad", &tampered_x25519).is_err());

        // Zero out the X25519 ephemeral point (non-contributory point).
        let mut non_contrib = sealed.clone();
        non_contrib[4 + 1088..4 + 1120].fill(0);
        assert!(open(&sk, TEST_DOMAIN, b"aad", &non_contrib).is_err());

        // Flip a byte in the AES-GCM authentication tag.
        let mut tampered_tag = sealed.clone();
        let last = tampered_tag.len() - 1;
        tampered_tag[last] ^= 0x80;
        assert!(open(&sk, TEST_DOMAIN, b"aad", &tampered_tag).is_err());
    }

    #[test]
    fn rejects_legacy_and_wrong_version_envelopes() {
        let (sk, pk) = keypair(4);

        // Legacy 60-byte X25519 + AES-GCM ciphertext (nonce(12) || ct(32) || tag(16)).
        let legacy_short = vec![0x42u8; 60];
        assert!(matches!(
            open(&sk, TEST_DOMAIN, b"", &legacy_short),
            Err(SealError::InvalidEnvelope(_))
        ));

        // Wrong version header with full length.
        let mut wrong_version = seal(&pk, TEST_DOMAIN, b"", b"data").expect("seal");
        wrong_version[3] = b'0';
        assert!(matches!(
            open(&sk, TEST_DOMAIN, b"", &wrong_version),
            Err(SealError::UnsupportedVersion)
        ));
    }

    #[test]
    fn ed25519_identity_key_bytes_cannot_open_sealed_traffic() {
        let recipient = generate_wallet().expect("wallet");
        let recipient_pk =
            encapsulation_key_from_identity(&recipient.identity_keys).expect("x-wing pk");
        let sealed = seal(&recipient_pk, TEST_DOMAIN, b"ctx", b"confidential").expect("seal");

        // Trying to treat the recipient's Ed25519 key bytes as a decapsulation key fails.
        let ed_as_sk = DecapsulationKey::from(recipient.signing_key.to_bytes());
        assert!(open(&ed_as_sk, TEST_DOMAIN, b"ctx", &sealed).is_err());
    }
}
