//! Symmetric group keys.
//!
//! A classroom's owner generates a 32-byte group key and hands it to each
//! member inside the classroom copy sealed to that member (see
//! `crate::classroom::sync`). Every message and member-facing event on the
//! classroom's topics is encrypted with it as AES-256-GCM, with associated
//! data naming the classroom, the topic and the key version.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use rand::rngs::OsRng;
use rand::RngCore;
use thiserror::Error;

/// Nonce size for AES-256-GCM (96 bits).
const NONCE_SIZE: usize = 12;

#[derive(Error, Debug)]
pub enum GroupKeyError {
    #[error("encryption failed: {0}")]
    EncryptionFailed(String),

    #[error("decryption failed: {0}")]
    DecryptionFailed(String),

    #[error("invalid data: {0}")]
    InvalidData(String),
}

/// Generate a random 32-byte group key.
pub fn generate_group_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    key
}

/// Encrypt with the group key (AES-256-GCM, fresh random nonce), binding
/// `aad` as associated data.
///
/// Returns `nonce(12) || ciphertext`.
pub fn encrypt_with_aad(
    key: &[u8; 32],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, GroupKeyError> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| GroupKeyError::EncryptionFailed(e.to_string()))?;

    let mut nonce_bytes = [0u8; NONCE_SIZE];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|e| GroupKeyError::EncryptionFailed(e.to_string()))?;

    let mut result = Vec::with_capacity(NONCE_SIZE + ciphertext.len());
    result.extend_from_slice(&nonce_bytes);
    result.extend_from_slice(&ciphertext);
    Ok(result)
}

/// Decrypt `nonce(12) || ciphertext` made by [`encrypt_with_aad`] with the
/// same `aad`.
pub fn decrypt_with_aad(key: &[u8; 32], aad: &[u8], data: &[u8]) -> Result<Vec<u8>, GroupKeyError> {
    if data.len() < NONCE_SIZE {
        return Err(GroupKeyError::InvalidData(format!(
            "data too short: expected at least {} bytes, got {}",
            NONCE_SIZE,
            data.len()
        )));
    }

    let (nonce_bytes, ciphertext) = data.split_at(NONCE_SIZE);
    let nonce = Nonce::from_slice(nonce_bytes);

    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| GroupKeyError::DecryptionFailed(e.to_string()))?;

    cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|e| GroupKeyError::DecryptionFailed(e.to_string()))
}

/// Encrypt a message with the group key and no associated data.
///
/// Returns `nonce(12) || ciphertext`.
pub fn encrypt_message(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, GroupKeyError> {
    encrypt_with_aad(key, &[], plaintext)
}

/// Decrypt a message encrypted with [`encrypt_message`].
pub fn decrypt_message(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, GroupKeyError> {
    decrypt_with_aad(key, &[], data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_message_roundtrip() {
        let key = generate_group_key();
        let plaintext = b"Hello, classroom!";

        let encrypted = encrypt_message(&key, plaintext).expect("encryption should succeed");
        let decrypted = decrypt_message(&key, &encrypted).expect("decryption should succeed");

        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn encrypt_decrypt_empty_message() {
        let key = generate_group_key();
        let encrypted = encrypt_message(&key, b"").expect("encryption should succeed");
        let decrypted = decrypt_message(&key, &encrypted).expect("decryption should succeed");
        assert!(decrypted.is_empty());
    }

    #[test]
    fn wrong_key_fails_decryption() {
        let key1 = generate_group_key();
        let key2 = generate_group_key();
        let encrypted = encrypt_message(&key1, b"secret message").unwrap();
        assert!(decrypt_message(&key2, &encrypted).is_err());
    }

    #[test]
    fn different_messages_produce_different_ciphertext() {
        let key = generate_group_key();
        let encrypted1 = encrypt_message(&key, b"same message").unwrap();
        let encrypted2 = encrypt_message(&key, b"same message").unwrap();
        assert_ne!(encrypted1, encrypted2);
    }

    #[test]
    fn data_too_short_for_decryption() {
        let key = generate_group_key();
        assert!(decrypt_message(&key, &[0u8; 5]).is_err());
    }

    #[test]
    fn associated_data_must_match_to_decrypt() {
        let key = generate_group_key();
        let sealed = encrypt_with_aad(&key, b"classroom-1\nmeta\n2", b"hello").unwrap();
        assert_eq!(
            decrypt_with_aad(&key, b"classroom-1\nmeta\n2", &sealed).unwrap(),
            b"hello"
        );
        for other in [
            &b"classroom-2\nmeta\n2"[..],
            b"classroom-1\nmessage\n2",
            b"classroom-1\nmeta\n1",
            b"",
        ] {
            assert!(decrypt_with_aad(&key, other, &sealed).is_err());
        }
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(decrypt_with_aad(&key, b"classroom-1\nmeta\n2", &tampered).is_err());
    }
}
