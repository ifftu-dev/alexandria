//! DID primitives.
//!
//! The pure ones — `did:peer:4` four-key encoding, decoding, and hash-verified
//! resolution — live in `alexandria-verify` so that anything verifying a
//! credential can use them without linking this application. The local SQLite
//! cache of verified long-form `did:peer:4` documents stays here, in
//! [`key_registry`](super::key_registry).
//!
//! This module re-exports both halves so callers see one coherent surface.

pub use alexandria_verify::did::*;

pub use super::key_registry::{
    did_document, find_did_by_ed25519, resolve_ed25519, resolve_ed25519_with_doc, resolve_identity,
    store_did_document, KeyRegistryError,
};

#[cfg(test)]
pub(crate) fn test_hybrid(
    key: &ed25519_dalek::SigningKey,
) -> alexandria_verify::vc::sign::HybridSigningKey {
    alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(key.clone())
}

#[cfg(test)]
pub(crate) fn test_did(key: &ed25519_dalek::SigningKey) -> Did {
    test_hybrid(key).short_did().clone()
}

/// Deterministic test identity with a real X-Wing decapsulation key committed
/// in its `did:peer:4` document (`#key-xwing`). Use this in tests that exercise
/// X-Wing hybrid sealing rather than [`test_hybrid`] (which uses synthetic
/// placeholder X-Wing bytes for fast non-sealing tests).
#[cfg(test)]
pub(crate) fn test_sealing_identity(
    seed: u8,
) -> (
    alexandria_verify::vc::sign::HybridSigningKey,
    x_wing::DecapsulationKey,
) {
    use alexandria_verify::vc::sign::{HybridSigningKey, MlDsa65SigningKey};
    use hkdf::Hkdf;
    use sha2::Sha256;
    use x_wing::{Decapsulator as _, KeyExport as _};

    let hk = Hkdf::<Sha256>::new(Some(b"alexandria-test-sealing-v1"), &[seed; 32]);
    let mut ed_seed = [0u8; 32];
    hk.expand(b"ed25519", &mut ed_seed).expect("hkdf");
    let mut ml_seed = [0u8; 32];
    hk.expand(b"mldsa65", &mut ml_seed).expect("hkdf");
    let mut slh_pk = [0u8; SLHDSA192S_PUBLIC_KEY_LEN];
    hk.expand(b"slhdsa192s-pk", &mut slh_pk).expect("hkdf");
    let mut xw_seed = [0u8; 32];
    hk.expand(b"xwing", &mut xw_seed).expect("hkdf");

    let xwing_sk = x_wing::DecapsulationKey::from(xw_seed);
    let mut xwing_pk = [0u8; XWING_PUBLIC_KEY_LEN];
    xwing_pk.copy_from_slice(xwing_sk.encapsulation_key().to_bytes().as_slice());

    let hybrid = HybridSigningKey::new_with_identity(
        ed25519_dalek::SigningKey::from_bytes(&ed_seed),
        MlDsa65SigningKey::from_seed(&ml_seed),
        slh_pk,
        xwing_pk,
    );
    (hybrid, xwing_sk)
}
