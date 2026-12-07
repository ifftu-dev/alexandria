//! JCS (RFC 8785) canonicalization for VC payloads prior to signing.
//!
//! Implemented on top of the `serde_json_canonicalizer` crate, which
//! produces UTF-8 output with keys sorted by UTF-16 code units and
//! numbers serialized per ECMA-262 — exactly the RFC 8785 contract
//! that lets issuer and verifier bit-for-bit agree on what was signed.

use super::VcError;
use serde_json::Value;

/// Canonicalize a JSON value to its JCS byte sequence. The output is
/// what the signature covers; verifiers re-canonicalize and compare.
pub fn canonicalize(value: &Value) -> Result<Vec<u8>, VcError> {
    serde_json_canonicalizer::to_vec(value)
        .map_err(|e| VcError::Canonicalize(format!("JCS encode failed: {e}")))
}
