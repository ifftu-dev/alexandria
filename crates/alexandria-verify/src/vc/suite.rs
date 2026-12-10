//! W3C Data Integrity cryptosuite registry (`eddsa-jcs-2022` and `mldsa65-jcs-2024`).
//!
//! Each cryptosuite maps its W3C `proof.cryptosuite` identifier to its
//! canonicalization, hashing, multibase encoding, and signature verification
//! algorithms:
//!
//! - **`eddsa-jcs-2022`** (VC-DI-EdDSA 1.0 §3.3): JCS (RFC 8785), SHA-256
//!   (64-byte `hashData`), Ed25519 signature, multibase `z` (base58btc).
//! - **`mldsa65-jcs-2024`** (W3C Quantum-Resistant Cryptosuites Editor's
//!   Draft): JCS (RFC 8785) with `injectContext = true` / `hoistContext = true`,
//!   SHA-384 (96-byte `hashData`), pure FIPS 204 ML-DSA-65 signature with empty
//!   context string (`ctx = b""`), multibase `u` (unpadded base64url).

use ed25519_dalek::{Signature as Ed25519Signature, VerifyingKey as Ed25519VerifyingKey};
use fips204::ml_dsa_65::PublicKey as MlDsa65PublicKey;
use fips204::traits::{SerDes as _, Verifier as _};
use serde_json::Value;
use sha2::{Digest, Sha256, Sha384};

use super::canonicalize::canonicalize;
use super::sign::{multibase_base58btc_decode, multibase_base64url_decode};
use super::VcError;
use crate::did::{MLDSA65_PUBLIC_KEY_LEN, MLDSA65_SIGNATURE_LEN};

/// Classical cryptosuite: Ed25519 over SHA-256 of JCS-canonical JSON (VC-DI-EdDSA §3.3).
pub const EDDSA_JCS_2022: &str = "eddsa-jcs-2022";

/// Post-quantum cryptosuite: FIPS 204 ML-DSA-65 over SHA-384 of JCS-canonical JSON
/// (W3C Quantum-Resistant Cryptosuites Editor's Draft).
pub const MLDSA65_JCS_2024: &str = "mldsa65-jcs-2024";

/// Cryptosuites required on every Alexandria-issued credential by default:
/// both a classical Ed25519 proof and a post-quantum ML-DSA-65 proof.
pub const DEFAULT_REQUIRED_SUITES: &[&str] = &[EDDSA_JCS_2022, MLDSA65_JCS_2024];

/// Public key material handed to a [`Cryptosuite`] verifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuitePublicKey {
    Ed25519(Ed25519VerifyingKey),
    MlDsa65(Box<[u8; MLDSA65_PUBLIC_KEY_LEN]>),
}

/// A W3C Data Integrity cryptosuite implementation.
pub trait Cryptosuite: Send + Sync {
    /// W3C `proof.cryptosuite` identifier.
    fn name(&self) -> &'static str;

    /// Compute the cryptosuite's signing/verification hash data for `proof`
    /// over `document_without_proof` (the secured document with its `proof`
    /// property removed).
    fn hash_data(&self, document_without_proof: &Value, proof: &Value) -> Result<Vec<u8>, VcError>;

    /// Verify `proof` against `public_key` over `document_without_proof`.
    ///
    /// Returns `Ok(true)` iff the proof configuration, context binding,
    /// multibase `proofValue` encoding, and signature all verify. Any
    /// cryptographic or syntactic mismatch yields `Ok(false)`.
    fn verify_proof(
        &self,
        document_without_proof: &Value,
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError>;

    /// Verify `proof` using pre-computed JCS bytes of `document_without_proof`
    /// to avoid re-canonicalizing the document once per proof in a proof set.
    fn verify_proof_with_canonical_doc(
        &self,
        document_without_proof: &Value,
        _canonical_doc: &[u8],
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        self.verify_proof(document_without_proof, proof, public_key)
    }
}

/// Check `hoistContext` compatibility (VC Data Integrity 1.1) and return the
/// canonical JCS bytes of `proof_config`.
///
/// Returns `Ok(None)` when `proof` carries an `@context` that is inconsistent
/// with `document_without_proof["@context"]` (signalling verification failure
/// rather than a canonicalization error).
fn canonical_proof_config(
    document_without_proof: &Value,
    proof: &Value,
) -> Result<Option<Vec<u8>>, VcError> {
    let Some(doc_obj) = document_without_proof.as_object() else {
        return Err(VcError::InvalidCredential(
            "document is not an object".into(),
        ));
    };
    let Some(proof_obj) = proof.as_object() else {
        return Err(VcError::InvalidCredential("proof is not an object".into()));
    };

    let mut config = proof_obj.clone();
    config.remove("proofValue");

    let doc_ctx = doc_obj.get("@context");
    match config.get("@context") {
        Some(proof_ctx) => {
            if !context_hoist_matches(doc_ctx, proof_ctx) {
                return Ok(None);
            }
        }
        None => {
            config.insert("@context".into(), doc_ctx.cloned().unwrap_or(Value::Null));
        }
    }

    Ok(Some(canonicalize(&Value::Object(config))?))
}

/// Per VC Data Integrity 1.1 `hoistContext`: if `proof.@context` is present,
/// the document's `@context` must match or start with it.
fn context_hoist_matches(doc_ctx: Option<&Value>, proof_ctx: &Value) -> bool {
    let Some(doc_ctx) = doc_ctx else {
        return false;
    };
    if doc_ctx == proof_ctx {
        return true;
    }
    match (doc_ctx.as_array(), proof_ctx.as_array()) {
        (Some(doc_arr), Some(proof_arr)) => {
            doc_arr.len() >= proof_arr.len() && doc_arr[..proof_arr.len()] == proof_arr[..]
        }
        _ => false,
    }
}

/// `eddsa-jcs-2022` cryptosuite (VC-DI-EdDSA 1.0 §3.3).
#[derive(Debug, Default, Clone, Copy)]
pub struct EddsaJcs2022Suite;

impl EddsaJcs2022Suite {
    /// Compute the 64-byte `eddsa-jcs-2022` hash data:
    /// `SHA-256(JCS(proofConfig)) || SHA-256(JCS(document_without_proof))`.
    pub fn hash_data_64(
        document_without_proof: &Value,
        proof: &Value,
    ) -> Result<Option<[u8; 64]>, VcError> {
        let Some(cfg_bytes) = canonical_proof_config(document_without_proof, proof)? else {
            return Ok(None);
        };
        let doc_bytes = canonicalize(document_without_proof)?;
        Ok(Some(Self::hash_from_canonical(&cfg_bytes, &doc_bytes)))
    }

    fn hash_from_canonical(cfg_bytes: &[u8], doc_bytes: &[u8]) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&Sha256::digest(cfg_bytes));
        out[32..].copy_from_slice(&Sha256::digest(doc_bytes));
        out
    }

    fn verify_with_hash(
        hash: &[u8; 64],
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let SuitePublicKey::Ed25519(vk) = public_key else {
            return Ok(false);
        };
        let Some(proof_value) = proof.get("proofValue").and_then(Value::as_str) else {
            return Ok(false);
        };
        let Some(sig_bytes) = multibase_base58btc_decode(proof_value) else {
            return Ok(false);
        };
        let Ok(sig) = Ed25519Signature::from_slice(&sig_bytes) else {
            return Ok(false);
        };
        Ok(vk.verify_strict(hash, &sig).is_ok())
    }
}

impl Cryptosuite for EddsaJcs2022Suite {
    fn name(&self) -> &'static str {
        EDDSA_JCS_2022
    }

    fn hash_data(&self, document_without_proof: &Value, proof: &Value) -> Result<Vec<u8>, VcError> {
        let Some(hash) = Self::hash_data_64(document_without_proof, proof)? else {
            return Err(VcError::InvalidCredential(
                "proof @context does not match document @context".into(),
            ));
        };
        Ok(hash.to_vec())
    }

    fn verify_proof(
        &self,
        document_without_proof: &Value,
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let Some(hash) = Self::hash_data_64(document_without_proof, proof)? else {
            return Ok(false);
        };
        Self::verify_with_hash(&hash, proof, public_key)
    }

    fn verify_proof_with_canonical_doc(
        &self,
        document_without_proof: &Value,
        canonical_doc: &[u8],
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let Some(cfg_bytes) = canonical_proof_config(document_without_proof, proof)? else {
            return Ok(false);
        };
        let hash = Self::hash_from_canonical(&cfg_bytes, canonical_doc);
        Self::verify_with_hash(&hash, proof, public_key)
    }
}

/// `mldsa65-jcs-2024` cryptosuite (W3C Quantum-Resistant Cryptosuites Editor's Draft).
#[derive(Debug, Default, Clone, Copy)]
pub struct MlDsa65Jcs2024Suite;

impl MlDsa65Jcs2024Suite {
    /// Compute the 96-byte `mldsa65-jcs-2024` hash data:
    /// `SHA-384(JCS(proofConfig)) || SHA-384(JCS(document_without_proof))`.
    pub fn hash_data_96(
        document_without_proof: &Value,
        proof: &Value,
    ) -> Result<Option<[u8; 96]>, VcError> {
        let Some(cfg_bytes) = canonical_proof_config(document_without_proof, proof)? else {
            return Ok(None);
        };
        let doc_bytes = canonicalize(document_without_proof)?;
        Ok(Some(Self::hash_from_canonical(&cfg_bytes, &doc_bytes)))
    }

    fn hash_from_canonical(cfg_bytes: &[u8], doc_bytes: &[u8]) -> [u8; 96] {
        let mut out = [0u8; 96];
        out[..48].copy_from_slice(&Sha384::digest(cfg_bytes));
        out[48..].copy_from_slice(&Sha384::digest(doc_bytes));
        out
    }

    fn verify_with_hash(
        hash: &[u8; 96],
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let SuitePublicKey::MlDsa65(pk_bytes) = public_key else {
            return Ok(false);
        };
        let Some(proof_value) = proof.get("proofValue").and_then(Value::as_str) else {
            return Ok(false);
        };
        let Some(sig_bytes) = multibase_base64url_decode(proof_value) else {
            return Ok(false);
        };
        let Ok(sig_arr): Result<[u8; MLDSA65_SIGNATURE_LEN], _> = sig_bytes.try_into() else {
            return Ok(false);
        };
        let Ok(vk) = MlDsa65PublicKey::try_from_bytes(**pk_bytes) else {
            return Ok(false);
        };
        // W3C Quantum-Resistant Cryptosuites specifies pure FIPS 204 ML-DSA-65
        // with an empty context string (`ctx = b""`).
        Ok(vk.verify(hash, &sig_arr, &[]))
    }
}

impl Cryptosuite for MlDsa65Jcs2024Suite {
    fn name(&self) -> &'static str {
        MLDSA65_JCS_2024
    }

    fn hash_data(&self, document_without_proof: &Value, proof: &Value) -> Result<Vec<u8>, VcError> {
        let Some(hash) = Self::hash_data_96(document_without_proof, proof)? else {
            return Err(VcError::InvalidCredential(
                "proof @context does not match document @context".into(),
            ));
        };
        Ok(hash.to_vec())
    }

    fn verify_proof(
        &self,
        document_without_proof: &Value,
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let Some(hash) = Self::hash_data_96(document_without_proof, proof)? else {
            return Ok(false);
        };
        Self::verify_with_hash(&hash, proof, public_key)
    }

    fn verify_proof_with_canonical_doc(
        &self,
        document_without_proof: &Value,
        canonical_doc: &[u8],
        proof: &Value,
        public_key: &SuitePublicKey,
    ) -> Result<bool, VcError> {
        let Some(cfg_bytes) = canonical_proof_config(document_without_proof, proof)? else {
            return Ok(false);
        };
        let hash = Self::hash_from_canonical(&cfg_bytes, canonical_doc);
        Self::verify_with_hash(&hash, proof, public_key)
    }
}

static EDDSA_SUITE: EddsaJcs2022Suite = EddsaJcs2022Suite;
static MLDSA65_SUITE: MlDsa65Jcs2024Suite = MlDsa65Jcs2024Suite;

/// Zero-allocation lookup for the built-in cryptosuites.
pub fn builtin_suite(name: &str) -> Option<&'static dyn Cryptosuite> {
    match name {
        EDDSA_JCS_2022 => Some(&EDDSA_SUITE),
        MLDSA65_JCS_2024 => Some(&MLDSA65_SUITE),
        _ => None,
    }
}

/// Extensible registry mapping `proof.cryptosuite` names to [`Cryptosuite`]
/// verifiers.
pub struct SuiteRegistry {
    suites: Vec<Box<dyn Cryptosuite>>,
}

impl SuiteRegistry {
    /// Empty registry with no suites.
    pub fn new() -> Self {
        Self { suites: Vec::new() }
    }

    /// Standard registry pre-populated with `eddsa-jcs-2022` and
    /// `mldsa65-jcs-2024`.
    pub fn default_registry() -> Self {
        let mut reg = Self::new();
        reg.register(Box::new(EddsaJcs2022Suite));
        reg.register(Box::new(MlDsa65Jcs2024Suite));
        reg
    }

    /// Register a cryptosuite, replacing any previous entry with the same name.
    pub fn register(&mut self, suite: Box<dyn Cryptosuite>) {
        if let Some(slot) = self.suites.iter_mut().find(|s| s.name() == suite.name()) {
            *slot = suite;
        } else {
            self.suites.push(suite);
        }
    }

    /// Look up a cryptosuite by its W3C `cryptosuite` identifier.
    pub fn get(&self, name: &str) -> Option<&dyn Cryptosuite> {
        self.suites
            .iter()
            .find(|s| s.name() == name)
            .map(AsRef::as_ref)
    }

    /// Names of all registered suites, in registration order.
    pub fn names(&self) -> Vec<&'static str> {
        self.suites.iter().map(|s| s.name()).collect()
    }
}

impl Default for SuiteRegistry {
    fn default() -> Self {
        Self::default_registry()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registry_contains_both_suites() {
        let reg = SuiteRegistry::default();
        assert!(reg.get(EDDSA_JCS_2022).is_some());
        assert!(reg.get(MLDSA65_JCS_2024).is_some());
        assert!(reg.get("unknown-suite").is_none());
        assert_eq!(reg.names(), vec![EDDSA_JCS_2022, MLDSA65_JCS_2024]);
    }
}
