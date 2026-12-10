//! Ed25519 signature verification + content-addressed plugin IDs.
//!
//! The signature is over the raw manifest bytes (not a canonical form —
//! the on-disk file *is* the canonical form). The plugin's identity is
//! `BLAKE3(manifest_bytes)` hex-encoded, making it a stable
//! content-addressed handle a course can pin forever.

use ed25519_dalek::Signature;

use crate::crypto::did::{Did, IdentityPublicKeys};

/// Expected length of a raw Ed25519 signature.
pub const SIGNATURE_LEN: usize = 64;

/// Compute the content-addressed plugin CID from the raw manifest bytes.
///
/// The resulting hex-encoded BLAKE3 hash is what the `plugin_installed.plugin_cid`
/// column stores and what courses reference.
pub fn compute_plugin_cid(manifest_bytes: &[u8]) -> String {
    blake3::hash(manifest_bytes).to_hex().to_string()
}

/// Verify a detached Ed25519 signature on the manifest.
///
/// `sig_bytes` is the raw 64-byte signature (the on-disk `manifest.sig`).
/// The verifying key is resolved from the author's hash-verified `did:peer:4`
/// document (either `author_did` if long-form or `author_did_document` matched
/// against short-form `author_did`).
pub fn verify_manifest_signature(
    manifest_bytes: &[u8],
    sig_bytes: &[u8],
    author_did: &str,
    author_did_document: Option<&str>,
) -> Result<(), String> {
    if sig_bytes.len() != SIGNATURE_LEN {
        return Err(format!(
            "manifest signature must be {SIGNATURE_LEN} bytes, got {}",
            sig_bytes.len()
        ));
    }

    let sig_array: [u8; SIGNATURE_LEN] = sig_bytes
        .try_into()
        .map_err(|_| "manifest signature length check passed but conversion failed".to_string())?;
    let signature = Signature::from_bytes(&sig_array);

    let identity = IdentityPublicKeys::resolve_from_did_or_doc(
        &Did(author_did.to_string()),
        author_did_document,
    )
    .map_err(|e| format!("cannot resolve author DID: {e}"))?;

    identity
        .ed25519
        .verify_strict(manifest_bytes, &signature)
        .map_err(|e| format!("manifest signature verification failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alexandria_verify::vc::sign::HybridSigningKey;
    use ed25519_dalek::{Signer, SigningKey};
    use rand::rngs::OsRng;

    #[test]
    fn cid_is_stable() {
        let a = compute_plugin_cid(b"hello");
        let b = compute_plugin_cid(b"hello");
        assert_eq!(a, b);
        assert_ne!(a, compute_plugin_cid(b"hello!"));
        assert_eq!(a.len(), 64); // blake3 hex
    }

    #[test]
    fn roundtrip_sign_verify() {
        let sk = SigningKey::generate(&mut OsRng);
        let hybrid = HybridSigningKey::from_ed25519_derived(sk.clone());

        let manifest = br#"{"name":"test","author_did":"..."}"#;
        let sig = sk.sign(manifest);
        let sig_bytes = sig.to_bytes();

        verify_manifest_signature(
            manifest,
            &sig_bytes,
            hybrid.short_did().as_str(),
            Some(hybrid.long_did().as_str()),
        )
        .expect("should verify");
    }

    #[test]
    fn rejects_tampered_manifest() {
        let sk = SigningKey::generate(&mut OsRng);
        let hybrid = HybridSigningKey::from_ed25519_derived(sk.clone());

        let manifest = br#"{"name":"test"}"#;
        let tampered = br#"{"name":"evil"}"#;
        let sig = sk.sign(manifest);

        assert!(verify_manifest_signature(
            tampered,
            &sig.to_bytes(),
            hybrid.short_did().as_str(),
            Some(hybrid.long_did().as_str()),
        )
        .is_err());
    }

    #[test]
    fn rejects_wrong_signer() {
        let author_sk = SigningKey::generate(&mut OsRng);
        let attacker_sk = SigningKey::generate(&mut OsRng);
        let author = HybridSigningKey::from_ed25519_derived(author_sk);

        let manifest = br#"{"name":"test"}"#;
        let attacker_sig = attacker_sk.sign(manifest);

        assert!(verify_manifest_signature(
            manifest,
            &attacker_sig.to_bytes(),
            author.short_did().as_str(),
            Some(author.long_did().as_str()),
        )
        .is_err());
    }

    #[test]
    fn rejects_wrong_signature_length() {
        let sk = SigningKey::generate(&mut OsRng);
        let author = HybridSigningKey::from_ed25519_derived(sk);
        assert!(verify_manifest_signature(
            b"x",
            &[0u8; 32],
            author.short_did().as_str(),
            Some(author.long_did().as_str()),
        )
        .is_err());
        assert!(verify_manifest_signature(
            b"x",
            &[0u8; 128],
            author.short_did().as_str(),
            Some(author.long_did().as_str()),
        )
        .is_err());
    }
}
