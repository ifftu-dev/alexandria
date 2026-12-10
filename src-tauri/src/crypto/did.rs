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
