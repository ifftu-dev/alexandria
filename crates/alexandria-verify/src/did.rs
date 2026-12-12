//! `did:peer:4` four-key identities for the post-quantum hybrid credential model.
//!
//! Implements DIF `did:peer` numalgo 4
//! (<https://identity.foundation/peer-did-method-spec/#method-4-short-form-and-long-form>):
//!
//! ```text
//! encoded_doc = "z" + base58btc([0x80, 0x04] || compact_json_utf8)
//! hash        = "z" + base58btc([0x12, 0x20] || SHA2-256(encoded_doc.as_bytes()))
//! short_did   = "did:peer:4" + hash                       // 57 chars: did:peer:4zQm...
//! long_did    = "did:peer:4" + hash + ":" + encoded_doc
//! ```
//!
//! Every Alexandria identity commits to four `Multikey` verification methods in
//! its canonical Input Document:
//!
//! 1. `#key-ed25519` (`authentication`, `assertionMethod`):
//!    multicodec `0xed` (`[0xed, 0x01]`), 32 B, multibase `z` (base58btc).
//! 2. `#key-mldsa65` (`assertionMethod`):
//!    multicodec `0x1211` (`[0x91, 0x24]`), 1,952 B, multibase `u` (base64url-nopad).
//! 3. `#key-slhdsa192s` (`verificationMethod` ONLY — reserve key, signs nothing day-to-day):
//!    multicodec `0x1224` (`[0xa4, 0x24]`), 48 B, multibase `u` (base64url-nopad).
//! 4. `#key-xwing` (`keyAgreement`):
//!    multicodec `0x120e` (`[0x8e, 0x24]`), 1,216 B, multibase `u` (base64url-nopad).
//!
//! A `did:peer:4` identity never rotates: the short form is the SHA2-256
//! multihash commitment over the exact encoded key document, so any verifier
//! receiving the long-form document verifies the hash before trusting any key.
//! Legacy `did:key` identifiers are rejected outright.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::vc::canonicalize::canonicalize;

/// A decentralized identifier. Always a `did:peer:4` (short or long form).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Did(pub String);

impl Did {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Reference to a specific verification method inside a DID document
/// (e.g. `did:peer:4zQm...#key-ed25519`). Used by VC `proof.verificationMethod`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationMethodRef(pub String);

/// The `did:peer:4` scheme + numalgo prefix.
pub const DID_PEER_4_PREFIX: &str = "did:peer:4";

/// W3C DID Core v1 context URI.
pub const DID_CORE_CONTEXT: &str = "https://www.w3.org/ns/did/v1";

/// W3C Multikey v1 context URI.
pub const MULTIKEY_CONTEXT: &str = "https://w3id.org/security/multikey/v1";

/// Canonical relative verification method IDs inside an Alexandria `did:peer:4` document.
pub const KEY_ID_ED25519: &str = "#key-ed25519";
pub const KEY_ID_MLDSA65: &str = "#key-mldsa65";
pub const KEY_ID_SLHDSA192S: &str = "#key-slhdsa192s";
pub const KEY_ID_XWING: &str = "#key-xwing";

/// Fragment names (without leading `#`).
pub const KEY_FRAGMENT_ED25519: &str = "key-ed25519";
pub const KEY_FRAGMENT_MLDSA65: &str = "key-mldsa65";
pub const KEY_FRAGMENT_SLHDSA192S: &str = "key-slhdsa192s";
pub const KEY_FRAGMENT_XWING: &str = "key-xwing";

/// Multicodec varint for `json` (`0x0200` -> unsigned LEB128 `[0x80, 0x04]`).
pub const MULTICODEC_JSON: [u8; 2] = [0x80, 0x04];

/// Multihash header for `sha2-256` (`0x12`) with 32-byte digest (`0x20`).
pub const MULTIHASH_SHA2_256: [u8; 2] = [0x12, 0x20];

/// Ed25519 public-key multicodec varint: `0xed` (`ed25519-pub`) -> `[0xed, 0x01]`.
pub const ED25519_MULTICODEC: [u8; 2] = [0xed, 0x01];

/// Raw Ed25519 public key length in bytes.
pub const ED25519_PUBLIC_KEY_LEN: usize = 32;

/// ML-DSA-65 public-key multicodec varint: `0x1211` (`mldsa-65-pub`) -> `[0x91, 0x24]`.
pub const MLDSA65_MULTICODEC: [u8; 2] = [0x91, 0x24];

/// Raw FIPS 204 ML-DSA-65 public key length in bytes.
pub const MLDSA65_PUBLIC_KEY_LEN: usize = 1952;

/// Raw FIPS 204 ML-DSA-65 signature length in bytes.
pub const MLDSA65_SIGNATURE_LEN: usize = 3309;

/// SLH-DSA-SHA2-192s public-key multicodec varint: `0x1224` (`slhdsa-sha2-192s-pub`) -> `[0xa4, 0x24]`.
pub const SLHDSA192S_MULTICODEC: [u8; 2] = [0xa4, 0x24];

/// Raw FIPS 205 SLH-DSA-SHA2-192s public key length in bytes (`2 * n`, `n = 24`).
pub const SLHDSA192S_PUBLIC_KEY_LEN: usize = 48;

/// X-Wing public-key multicodec varint: `0x120e` (`mlkem-768-x25519-pub`) -> `[0x8e, 0x24]`.
pub const XWING_MULTICODEC: [u8; 2] = [0x8e, 0x24];

/// Raw X-Wing encapsulation key length in bytes (`1184 B` ML-KEM-768 || `32 B` X25519).
pub const XWING_PUBLIC_KEY_LEN: usize = 1216;

/// Multibase base58btc prefix (lowercase `'z'`).
const MULTIBASE_BASE58BTC: char = 'z';

/// Multibase unpadded base64url prefix (lowercase `'u'`).
const MULTIBASE_BASE64URL: char = 'u';

/// Exact character length of a short-form `did:peer:4zQm...` identifier:
/// `"did:peer:4"` (10) + `"zQm"` (3) + 44 base58btc chars = 57.
pub const SHORT_PEER_DID_4_LEN: usize = 57;

/// Maximum byte size accepted for a decoded `did:peer:4` JSON document.
const MAX_PEER_DID_4_DOC_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DidError {
    #[error("invalid did:peer:4 format: {0}")]
    InvalidFormat(String),
    #[error("did:peer:4 document hash does not match identifier")]
    HashMismatch,
    #[error("unsupported DID method (only did:peer:4 is accepted)")]
    UnsupportedMethod,
}

/// The four public keys committed to by an Alexandria `did:peer:4` identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityPublicKeys {
    pub ed25519: VerifyingKey,
    pub mldsa65: Box<[u8; MLDSA65_PUBLIC_KEY_LEN]>,
    pub slhdsa192s: [u8; SLHDSA192S_PUBLIC_KEY_LEN],
    pub xwing: Box<[u8; XWING_PUBLIC_KEY_LEN]>,
}

impl IdentityPublicKeys {
    pub fn new(
        ed25519: VerifyingKey,
        mldsa65: [u8; MLDSA65_PUBLIC_KEY_LEN],
        slhdsa192s: [u8; SLHDSA192S_PUBLIC_KEY_LEN],
        xwing: [u8; XWING_PUBLIC_KEY_LEN],
    ) -> Self {
        Self {
            ed25519,
            mldsa65: Box::new(mldsa65),
            slhdsa192s,
            xwing: Box::new(xwing),
        }
    }

    /// Build the canonical DIF `did:peer:4` Input Document committing to all four keys.
    pub fn to_input_document(&self) -> Value {
        json!({
            "@context": [DID_CORE_CONTEXT, MULTIKEY_CONTEXT],
            "verificationMethod": [
                {
                    "id": KEY_ID_ED25519,
                    "type": "Multikey",
                    "publicKeyMultibase": encode_ed25519_multibase(&self.ed25519),
                },
                {
                    "id": KEY_ID_MLDSA65,
                    "type": "Multikey",
                    "publicKeyMultibase": encode_mldsa65_multibase(&self.mldsa65),
                },
                {
                    "id": KEY_ID_SLHDSA192S,
                    "type": "Multikey",
                    "publicKeyMultibase": encode_slhdsa192s_multibase(&self.slhdsa192s),
                },
                {
                    "id": KEY_ID_XWING,
                    "type": "Multikey",
                    "publicKeyMultibase": encode_xwing_multibase(&self.xwing),
                },
            ],
            "authentication": [KEY_ID_ED25519],
            "assertionMethod": [KEY_ID_ED25519, KEY_ID_MLDSA65],
            "keyAgreement": [KEY_ID_XWING],
        })
    }

    /// Encode the canonical 4-key document as a long-form `did:peer:4zQm...:z...`.
    pub fn to_long_did(&self) -> Did {
        encode_peer_did_4(&self.to_input_document())
            .expect("canonical IdentityPublicKeys document is always valid did:peer:4")
    }

    /// Derive the 57-character short-form `did:peer:4zQm...` commitment.
    pub fn to_short_did(&self) -> Did {
        let long = self.to_long_did();
        long_to_short_unchecked(long.as_str())
    }

    /// Encode both the short-form (`did:peer:4zQm...`) and long-form
    /// (`did:peer:4zQm...:z...`) identifiers in a single pass so callers that
    /// need both do not base58-encode the document twice.
    pub fn to_did_pair(&self) -> (Did, Did) {
        let long = self.to_long_did();
        let short = long_to_short_unchecked(long.as_str());
        (short, long)
    }

    /// Decode and verify a long-form `did:peer:4zQm...:z...` into its four
    /// Alexandria identity public keys.
    pub fn from_long_did(did: &Did) -> Result<Self, DidError> {
        let doc = decode_peer_did_4(did.as_str())?;
        Self::from_input_document(&doc)
    }

    /// Verify that `long_did` hashes to `short_did` and decode its four keys.
    pub fn from_long_did_matching_short(short_did: &Did, long_did: &str) -> Result<Self, DidError> {
        let expected_short = parse_short_did(short_did.as_str())?;
        let derived_short = long_to_short(long_did)?;
        if derived_short != expected_short {
            return Err(DidError::HashMismatch);
        }
        Self::from_long_did(&Did(long_did.to_string()))
    }

    /// Resolve keys from `did` (if long-form) or `attached_long_did` (verified
    /// against `did` when `did` is short-form). If `did` is long-form AND
    /// `attached_long_did` is supplied, both must match identically.
    pub fn resolve_from_did_or_doc(
        did: &Did,
        attached_long_did: Option<&str>,
    ) -> Result<Self, DidError> {
        if is_long_peer_did_4(did.as_str()) {
            if let Some(doc) = attached_long_did {
                if doc != did.as_str() {
                    return Err(DidError::HashMismatch);
                }
            }
            return Self::from_long_did(did);
        }
        let short = parse_short_did(did.as_str())?;
        let long_did = attached_long_did.ok_or_else(|| {
            DidError::InvalidFormat("short-form did:peer:4 requires its long-form document".into())
        })?;
        Self::from_long_did_matching_short(&short, long_did)
    }

    /// Validate an already-decoded `did:peer:4` Input Document as an Alexandria
    /// 4-key identity document and extract all four public keys.
    pub fn from_input_document(doc: &Value) -> Result<Self, DidError> {
        let obj = doc
            .as_object()
            .ok_or_else(|| DidError::InvalidFormat("input document must be an object".into()))?;

        // Context must declare DID Core + Multikey.
        let ctx = obj
            .get("@context")
            .and_then(Value::as_array)
            .ok_or_else(|| DidError::InvalidFormat("missing @context array".into()))?;
        let has_did_ctx = ctx.iter().any(|v| v.as_str() == Some(DID_CORE_CONTEXT));
        let has_mk_ctx = ctx.iter().any(|v| v.as_str() == Some(MULTIKEY_CONTEXT));
        if !has_did_ctx || !has_mk_ctx {
            return Err(DidError::InvalidFormat(
                "document @context must include DID Core v1 and Multikey v1".into(),
            ));
        }

        let vms = obj
            .get("verificationMethod")
            .and_then(Value::as_array)
            .ok_or_else(|| DidError::InvalidFormat("missing verificationMethod array".into()))?;
        if vms.len() != 4 {
            return Err(DidError::InvalidFormat(format!(
                "expected 4 verification methods, got {}",
                vms.len()
            )));
        }

        let mut ed25519: Option<VerifyingKey> = None;
        let mut mldsa65: Option<Box<[u8; MLDSA65_PUBLIC_KEY_LEN]>> = None;
        let mut slhdsa192s: Option<[u8; SLHDSA192S_PUBLIC_KEY_LEN]> = None;
        let mut xwing: Option<Box<[u8; XWING_PUBLIC_KEY_LEN]>> = None;

        for vm in vms {
            let vm_obj = vm.as_object().ok_or_else(|| {
                DidError::InvalidFormat("verificationMethod entry must be an object".into())
            })?;
            if vm_obj.contains_key("controller") {
                return Err(DidError::InvalidFormat(
                    "self-controlled verificationMethod must omit controller in input document"
                        .into(),
                ));
            }
            if vm_obj.get("type").and_then(Value::as_str) != Some("Multikey") {
                return Err(DidError::InvalidFormat(
                    "verificationMethod type must be Multikey".into(),
                ));
            }
            let id = vm_obj
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| DidError::InvalidFormat("verificationMethod missing id".into()))?;
            let mb = vm_obj
                .get("publicKeyMultibase")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    DidError::InvalidFormat(format!("{id}: missing publicKeyMultibase"))
                })?;

            match id {
                KEY_ID_ED25519 => {
                    if ed25519.is_some() {
                        return Err(DidError::InvalidFormat("duplicate #key-ed25519".into()));
                    }
                    ed25519 = Some(decode_ed25519_multibase(mb)?);
                }
                KEY_ID_MLDSA65 => {
                    if mldsa65.is_some() {
                        return Err(DidError::InvalidFormat("duplicate #key-mldsa65".into()));
                    }
                    mldsa65 = Some(Box::new(decode_mldsa65_multibase(mb)?));
                }
                KEY_ID_SLHDSA192S => {
                    if slhdsa192s.is_some() {
                        return Err(DidError::InvalidFormat("duplicate #key-slhdsa192s".into()));
                    }
                    slhdsa192s = Some(decode_slhdsa192s_multibase(mb)?);
                }
                KEY_ID_XWING => {
                    if xwing.is_some() {
                        return Err(DidError::InvalidFormat("duplicate #key-xwing".into()));
                    }
                    xwing = Some(Box::new(decode_xwing_multibase(mb)?));
                }
                other => {
                    return Err(DidError::InvalidFormat(format!(
                        "unexpected verificationMethod id '{other}'"
                    )));
                }
            }
        }

        // Verify relationships:
        // - authentication: ["#key-ed25519"]
        // - assertionMethod: ["#key-ed25519", "#key-mldsa65"] (exact set)
        // - keyAgreement: ["#key-xwing"]
        // - capabilityInvocation / capabilityDelegation: absent or empty
        // Crucially, `#key-slhdsa192s` MUST NOT appear in any day-to-day relationship.
        require_exact_refs(obj, "authentication", &[KEY_ID_ED25519])?;
        require_exact_refs(obj, "assertionMethod", &[KEY_ID_ED25519, KEY_ID_MLDSA65])?;
        require_exact_refs(obj, "keyAgreement", &[KEY_ID_XWING])?;
        for unused in ["capabilityInvocation", "capabilityDelegation"] {
            if let Some(val) = obj.get(unused) {
                let arr = val
                    .as_array()
                    .ok_or_else(|| DidError::InvalidFormat(format!("{unused} must be an array")))?;
                if !arr.is_empty() {
                    return Err(DidError::InvalidFormat(format!(
                        "{unused} must be empty in an Alexandria identity document"
                    )));
                }
            }
        }

        Ok(Self {
            ed25519: ed25519
                .ok_or_else(|| DidError::InvalidFormat("missing #key-ed25519".into()))?,
            mldsa65: mldsa65
                .ok_or_else(|| DidError::InvalidFormat("missing #key-mldsa65".into()))?,
            slhdsa192s: slhdsa192s
                .ok_or_else(|| DidError::InvalidFormat("missing #key-slhdsa192s".into()))?,
            xwing: xwing.ok_or_else(|| DidError::InvalidFormat("missing #key-xwing".into()))?,
        })
    }
}

fn require_exact_refs(
    obj: &Map<String, Value>,
    field: &str,
    expected: &[&str],
) -> Result<(), DidError> {
    let arr = obj
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| DidError::InvalidFormat(format!("missing {field} array")))?;
    if arr.len() != expected.len() {
        return Err(DidError::InvalidFormat(format!(
            "{field} must list exactly {:?}",
            expected
        )));
    }
    for exp in expected {
        if !arr.iter().any(|v| v.as_str() == Some(*exp)) {
            return Err(DidError::InvalidFormat(format!(
                "{field} missing required reference {exp}"
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Multikey publicKeyMultibase encoders & decoders for the 4 key types.
// ---------------------------------------------------------------------------

/// Encode an Ed25519 verifying key as `'z'` + base58btc(`[0xed, 0x01] || pk`).
pub fn encode_ed25519_multibase(vk: &VerifyingKey) -> String {
    let mut payload = Vec::with_capacity(ED25519_MULTICODEC.len() + ED25519_PUBLIC_KEY_LEN);
    payload.extend_from_slice(&ED25519_MULTICODEC);
    payload.extend_from_slice(vk.as_bytes());
    format!(
        "{MULTIBASE_BASE58BTC}{}",
        bs58::encode(&payload).into_string()
    )
}

/// Decode `'z'` + base58btc(`[0xed, 0x01] || 32B pk`) into an Ed25519 `VerifyingKey`.
pub fn decode_ed25519_multibase(multibase: &str) -> Result<VerifyingKey, DidError> {
    let body = multibase.strip_prefix(MULTIBASE_BASE58BTC).ok_or_else(|| {
        DidError::InvalidFormat("Ed25519 multikey must use base58btc multibase prefix 'z'".into())
    })?;
    let bytes = bs58::decode(body)
        .into_vec()
        .map_err(|e| DidError::InvalidFormat(format!("ed25519 bs58 decode failed: {e}")))?;
    let expected = ED25519_MULTICODEC.len() + ED25519_PUBLIC_KEY_LEN;
    if bytes.len() != expected {
        return Err(DidError::InvalidFormat(format!(
            "expected {expected} decoded Ed25519 key bytes, got {}",
            bytes.len()
        )));
    }
    if bytes[..ED25519_MULTICODEC.len()] != ED25519_MULTICODEC {
        return Err(DidError::InvalidFormat(
            "multicodec header is not ed25519-pub (0xed 0x01)".into(),
        ));
    }
    let pk: [u8; ED25519_PUBLIC_KEY_LEN] = bytes[ED25519_MULTICODEC.len()..]
        .try_into()
        .expect("length checked above");
    VerifyingKey::from_bytes(&pk)
        .map_err(|e| DidError::InvalidFormat(format!("bad ed25519 public key: {e}")))
}

/// Encode a raw 1,952-byte FIPS 204 ML-DSA-65 public key as `'u'` + base64url-nopad
/// of `[0x91, 0x24] || pk`.
pub fn encode_mldsa65_multibase(pk: &[u8; MLDSA65_PUBLIC_KEY_LEN]) -> String {
    encode_u_multikey(&MLDSA65_MULTICODEC, pk)
}

/// Decode `'u'` + base64url-nopad(`[0x91, 0x24] || 1952B pk`).
pub fn decode_mldsa65_multibase(multibase: &str) -> Result<[u8; MLDSA65_PUBLIC_KEY_LEN], DidError> {
    decode_u_multikey(multibase, &MLDSA65_MULTICODEC, "mldsa-65-pub (0x91 0x24)")
}

/// Encode a raw 48-byte FIPS 205 SLH-DSA-SHA2-192s public key as `'u'` + base64url-nopad
/// of `[0xa4, 0x24] || pk`.
pub fn encode_slhdsa192s_multibase(pk: &[u8; SLHDSA192S_PUBLIC_KEY_LEN]) -> String {
    encode_u_multikey(&SLHDSA192S_MULTICODEC, pk)
}

/// Decode `'u'` + base64url-nopad(`[0xa4, 0x24] || 48B pk`).
pub fn decode_slhdsa192s_multibase(
    multibase: &str,
) -> Result<[u8; SLHDSA192S_PUBLIC_KEY_LEN], DidError> {
    decode_u_multikey(
        multibase,
        &SLHDSA192S_MULTICODEC,
        "slhdsa-sha2-192s-pub (0xa4 0x24)",
    )
}

/// Encode a raw 1,216-byte X-Wing encapsulation key as `'u'` + base64url-nopad
/// of `[0x8e, 0x24] || pk`.
pub fn encode_xwing_multibase(pk: &[u8; XWING_PUBLIC_KEY_LEN]) -> String {
    encode_u_multikey(&XWING_MULTICODEC, pk)
}

/// Decode `'u'` + base64url-nopad(`[0x8e, 0x24] || 1216B pk`).
pub fn decode_xwing_multibase(multibase: &str) -> Result<[u8; XWING_PUBLIC_KEY_LEN], DidError> {
    decode_u_multikey(
        multibase,
        &XWING_MULTICODEC,
        "mlkem-768-x25519-pub (0x8e 0x24)",
    )
}

fn encode_u_multikey(codec: &[u8; 2], pk: &[u8]) -> String {
    let mut payload = Vec::with_capacity(codec.len() + pk.len());
    payload.extend_from_slice(codec);
    payload.extend_from_slice(pk);
    format!("{MULTIBASE_BASE64URL}{}", URL_SAFE_NO_PAD.encode(&payload))
}

fn decode_u_multikey<const N: usize>(
    multibase: &str,
    codec: &[u8; 2],
    label: &str,
) -> Result<[u8; N], DidError> {
    let body = multibase.strip_prefix(MULTIBASE_BASE64URL).ok_or_else(|| {
        DidError::InvalidFormat(format!(
            "{label} multikey must use base64url-nopad multibase prefix 'u'"
        ))
    })?;
    let bytes = URL_SAFE_NO_PAD
        .decode(body.as_bytes())
        .map_err(|e| DidError::InvalidFormat(format!("base64url decode failed: {e}")))?;
    let expected = codec.len() + N;
    if bytes.len() != expected {
        return Err(DidError::InvalidFormat(format!(
            "expected {expected} decoded {label} key bytes, got {}",
            bytes.len()
        )));
    }
    if bytes[..codec.len()] != *codec {
        return Err(DidError::InvalidFormat(format!(
            "multicodec header is not {label}"
        )));
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes[codec.len()..]);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Generic DIF `did:peer:4` encoder, decoder, validator & resolver.
// ---------------------------------------------------------------------------

/// Validate a DIF `did:peer:4` Input Document per the DIF specification and
/// reference `did_peer_4/valid.py` rules.
pub fn validate_peer_did_4_input_document(doc: &Value) -> Result<(), DidError> {
    let obj = doc
        .as_object()
        .ok_or_else(|| DidError::InvalidFormat("input document must be a JSON object".into()))?;
    if obj.is_empty() {
        return Err(DidError::InvalidFormat(
            "input document must not be empty".into(),
        ));
    }
    if obj.contains_key("id") {
        return Err(DidError::InvalidFormat(
            "input document must not contain root 'id'".into(),
        ));
    }
    if let Some(aka) = obj.get("alsoKnownAs") {
        if !aka.is_array() {
            return Err(DidError::InvalidFormat(
                "alsoKnownAs must be an array".into(),
            ));
        }
    }

    for section in [
        "verificationMethod",
        "authentication",
        "assertionMethod",
        "keyAgreement",
        "capabilityDelegation",
        "capabilityInvocation",
        "service",
    ] {
        let Some(val) = obj.get(section) else {
            continue;
        };
        let arr = val
            .as_array()
            .ok_or_else(|| DidError::InvalidFormat(format!("{section} must be an array")))?;
        for (idx, item) in arr.iter().enumerate() {
            let Some(resource) = item.as_object() else {
                continue;
            };
            let id = resource.get("id").and_then(Value::as_str).ok_or_else(|| {
                DidError::InvalidFormat(format!("{section}[{idx}]: resource must have string id"))
            })?;
            if !id.starts_with('#') || id.len() < 2 {
                return Err(DidError::InvalidFormat(format!(
                    "{section}[{idx}]: resource id must be relative (#...)"
                )));
            }
            if !resource.contains_key("type") {
                return Err(DidError::InvalidFormat(format!(
                    "{section}[{idx}]: resource must have a type"
                )));
            }
        }
    }
    Ok(())
}

/// Encode a validated Input Document as a long-form `did:peer:4zQm...:z...`,
/// using JCS (RFC 8785) for deterministic compact JSON serialization.
pub fn encode_peer_did_4(input_doc: &Value) -> Result<Did, DidError> {
    validate_peer_did_4_input_document(input_doc)?;
    let compact_json = canonicalize(input_doc)
        .map_err(|e| DidError::InvalidFormat(format!("canonicalize input document: {e}")))?;
    encode_peer_did_4_compact_json_bytes(&compact_json)
}

/// Encode pre-serialized compact UTF-8 JSON bytes into a long-form `did:peer:4`.
///
/// Exposed so tests can verify official DIF vectors whose JSON key order is
/// non-alphabetical.
pub fn encode_peer_did_4_compact_json_bytes(compact_json: &[u8]) -> Result<Did, DidError> {
    let mut codec_payload = Vec::with_capacity(MULTICODEC_JSON.len() + compact_json.len());
    codec_payload.extend_from_slice(&MULTICODEC_JSON);
    codec_payload.extend_from_slice(compact_json);

    let encoded_doc = format!(
        "{MULTIBASE_BASE58BTC}{}",
        bs58::encode(&codec_payload).into_string()
    );
    let hash = hash_encoded_doc(&encoded_doc);
    Ok(Did(format!("{DID_PEER_4_PREFIX}{hash}:{encoded_doc}")))
}

/// Compute the DIF `did:peer:4` SHA2-256 multihash over the UTF-8 bytes of the
/// multibase-encoded document string (`"z..."`).
fn hash_encoded_doc(encoded_doc: &str) -> String {
    let digest = Sha256::digest(encoded_doc.as_bytes());
    let mut multihash = [0u8; 34];
    multihash[..2].copy_from_slice(&MULTIHASH_SHA2_256);
    multihash[2..].copy_from_slice(&digest);
    format!(
        "{MULTIBASE_BASE58BTC}{}",
        bs58::encode(multihash).into_string()
    )
}

/// Decode a long-form `did:peer:4zQm...:z...` back to its Input Document JSON,
/// verifying the SHA2-256 multihash, multibase `'z'`, multicodec `0x0200`
/// (`[0x80, 0x04]`), UTF-8 JSON, and DIF Input Document validity.
pub fn decode_peer_did_4(did: &str) -> Result<Value, DidError> {
    let (hash_part, encoded_doc) = split_long_peer_did_4(did)?;
    verify_short_hash_format(hash_part)?;
    if hash_encoded_doc(encoded_doc) != hash_part {
        return Err(DidError::HashMismatch);
    }

    let b58_body = encoded_doc
        .strip_prefix(MULTIBASE_BASE58BTC)
        .ok_or_else(|| {
            DidError::InvalidFormat("encoded document must use multibase prefix 'z'".into())
        })?;
    if b58_body.len() < 6 {
        return Err(DidError::InvalidFormat("encoded document too short".into()));
    }
    let decoded_bytes = bs58::decode(b58_body)
        .into_vec()
        .map_err(|e| DidError::InvalidFormat(format!("encoded document bs58 decode: {e}")))?;
    if decoded_bytes.len() < MULTICODEC_JSON.len() + 2 {
        return Err(DidError::InvalidFormat(
            "decoded document payload too short".into(),
        ));
    }
    if decoded_bytes[..MULTICODEC_JSON.len()] != MULTICODEC_JSON {
        return Err(DidError::InvalidFormat(
            "unsupported multicodec for did:peer:4 document (expected json 0x0200)".into(),
        ));
    }
    let json_bytes = &decoded_bytes[MULTICODEC_JSON.len()..];
    if json_bytes.len() > MAX_PEER_DID_4_DOC_BYTES {
        return Err(DidError::InvalidFormat(
            "decoded did:peer:4 document exceeds size limit".into(),
        ));
    }
    let doc: Value = serde_json::from_slice(json_bytes)
        .map_err(|e| DidError::InvalidFormat(format!("did:peer:4 JSON parse failed: {e}")))?;
    validate_peer_did_4_input_document(&doc)?;
    Ok(doc)
}

/// Resolve a long-form `did:peer:4` into a contextualized W3C DID Document.
pub fn resolve_peer_did_4(long_did: &str) -> Result<Value, DidError> {
    let doc = decode_peer_did_4(long_did)?;
    let short_did = long_to_short_unchecked(long_did);
    Ok(contextualize_document(long_did, short_did.as_str(), doc))
}

/// Resolve the short-form W3C DID Document variant from a long-form `did:peer:4`.
pub fn resolve_peer_did_4_short(long_did: &str) -> Result<Value, DidError> {
    let doc = decode_peer_did_4(long_did)?;
    let short_did = long_to_short_unchecked(long_did);
    Ok(contextualize_document(short_did.as_str(), long_did, doc))
}

fn contextualize_document(id: &str, also_known_as: &str, mut doc: Value) -> Value {
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("id".into(), Value::String(id.to_string()));
        let aka = obj
            .entry("alsoKnownAs")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = aka.as_array_mut() {
            arr.push(Value::String(also_known_as.to_string()));
        }
        for section in [
            "verificationMethod",
            "authentication",
            "assertionMethod",
            "keyAgreement",
            "capabilityInvocation",
            "capabilityDelegation",
        ] {
            if let Some(arr) = obj.get_mut(section).and_then(Value::as_array_mut) {
                for item in arr {
                    if let Some(vm) = item.as_object_mut() {
                        vm.entry("controller")
                            .or_insert_with(|| Value::String(id.to_string()));
                    }
                }
            }
        }
    }
    doc
}

/// Extract the short form (`did:peer:4zQm...`) from a long-form `did:peer:4`,
/// verifying the SHA2-256 multihash and syntax first.
pub fn long_to_short(long_did: &str) -> Result<Did, DidError> {
    let (hash_part, encoded_doc) = split_long_peer_did_4(long_did)?;
    verify_short_hash_format(hash_part)?;
    if hash_encoded_doc(encoded_doc) != hash_part {
        return Err(DidError::HashMismatch);
    }
    Ok(Did(format!("{DID_PEER_4_PREFIX}{hash_part}")))
}

fn long_to_short_unchecked(long_did: &str) -> Did {
    let idx = long_did
        .rfind(':')
        .expect("long-form did:peer:4 contains ':'");
    Did(long_did[..idx].to_string())
}

/// Return the short form of a valid `did:peer:4` (whether already short or long).
pub fn to_short_did(did: &str) -> Result<Did, DidError> {
    if is_long_peer_did_4(did) {
        long_to_short(did)
    } else {
        parse_short_did(did)
    }
}

/// Parse a `did:peer:4` identifier (either short form or long form).
///
/// Rejects `did:key`, `did:web`, and all other DID methods with
/// [`DidError::UnsupportedMethod`]. For long-form DIDs, verifies the SHA2-256
/// multihash and full 4-key Alexandria document structure.
pub fn parse_did(s: &str) -> Result<Did, DidError> {
    let rest = s
        .strip_prefix("did:")
        .ok_or_else(|| DidError::InvalidFormat(format!("not a DID: {s}")))?;
    let (method, msi) = rest
        .split_once(':')
        .ok_or_else(|| DidError::InvalidFormat(format!("no method identifier in {s}")))?;
    if method != "peer" {
        return Err(DidError::UnsupportedMethod);
    }
    if !msi.starts_with('4') {
        return Err(DidError::UnsupportedMethod);
    }
    let body = &msi[1..];
    if body.contains(':') {
        let _ = IdentityPublicKeys::from_long_did(&Did(s.to_string()))?;
    } else {
        verify_short_hash_format(body)?;
    }
    Ok(Did(s.to_string()))
}

/// Parse a short-form `did:peer:4zQm...` identifier.
pub fn parse_short_did(s: &str) -> Result<Did, DidError> {
    let rest = s
        .strip_prefix("did:")
        .ok_or_else(|| DidError::InvalidFormat(format!("not a DID: {s}")))?;
    let (method, msi) = rest
        .split_once(':')
        .ok_or_else(|| DidError::InvalidFormat(format!("no method identifier in {s}")))?;
    if method != "peer" || !msi.starts_with('4') {
        return Err(DidError::UnsupportedMethod);
    }
    let body = &msi[1..];
    if body.contains(':') {
        return Err(DidError::InvalidFormat(
            "expected short-form did:peer:4 without encoded document".into(),
        ));
    }
    verify_short_hash_format(body)?;
    Ok(Did(s.to_string()))
}

/// Parse a long-form `did:peer:4zQm...:z...` identifier, verifying hash and all 4 keys.
pub fn parse_long_did(s: &str) -> Result<Did, DidError> {
    let _ = IdentityPublicKeys::from_long_did(&Did(s.to_string()))?;
    Ok(Did(s.to_string()))
}

/// Whether `s` has valid short-form `did:peer:4zQm...` syntax.
pub fn is_short_peer_did_4(s: &str) -> bool {
    parse_short_did(s).is_ok()
}

/// Whether `s` begins with `did:peer:4` and carries a `:z...` encoded document segment.
pub fn is_long_peer_did_4(s: &str) -> bool {
    split_long_peer_did_4(s).is_ok()
}

/// Whether two `did:peer:4` strings identify the same identity (matching
/// short-to-short, long-to-long, or short-to-long with verified hash).
pub fn did_matches(a: &str, b: &str) -> bool {
    let Ok(short_a) = to_short_did(a) else {
        return false;
    };
    let Ok(short_b) = to_short_did(b) else {
        return false;
    };
    short_a == short_b
}

fn split_long_peer_did_4(s: &str) -> Result<(&str, &str), DidError> {
    let rest = s
        .strip_prefix("did:")
        .ok_or_else(|| DidError::InvalidFormat(format!("not a DID: {s}")))?;
    let (method, msi) = rest
        .split_once(':')
        .ok_or_else(|| DidError::InvalidFormat(format!("no method identifier in {s}")))?;
    if method != "peer" || !msi.starts_with('4') {
        return Err(DidError::UnsupportedMethod);
    }
    let body = &msi[1..];
    let (hash_part, encoded_doc) = body
        .split_once(':')
        .ok_or_else(|| DidError::InvalidFormat("not a long-form did:peer:4".into()))?;
    if encoded_doc.contains(':') {
        return Err(DidError::InvalidFormat(
            "unexpected ':' inside did:peer:4 encoded document".into(),
        ));
    }
    Ok((hash_part, encoded_doc))
}

fn verify_short_hash_format(hash_part: &str) -> Result<(), DidError> {
    let b58_body = hash_part.strip_prefix(MULTIBASE_BASE58BTC).ok_or_else(|| {
        DidError::InvalidFormat("did:peer:4 hash must use base58btc prefix 'z'".into())
    })?;
    if b58_body.len() != 46 || !b58_body.starts_with("Qm") {
        return Err(DidError::InvalidFormat(format!(
            "did:peer:4 hash must be 47-char zQm... SHA2-256 multihash, got len {}",
            hash_part.len()
        )));
    }
    let bytes = bs58::decode(b58_body)
        .into_vec()
        .map_err(|e| DidError::InvalidFormat(format!("did:peer:4 hash bs58 decode: {e}")))?;
    if bytes.len() != 34 || bytes[..2] != MULTIHASH_SHA2_256 {
        return Err(DidError::InvalidFormat(
            "did:peer:4 hash is not a 32-byte SHA2-256 multihash (0x12 0x20)".into(),
        ));
    }
    Ok(())
}

/// Deterministic 4-key `IdentityPublicKeys` derived from an Ed25519 signing key
/// for test fixtures and offline unit tests inside `alexandria-verify` (which
/// intentionally does not link `slh-dsa` or `x-wing`).
///
/// Production wallets NEVER call this — they derive all four keys independently
/// from the BIP-39 recovery phrase via domain-separated HKDF-SHA256 using the
/// real `ed25519-dalek`, `fips204`, `slh-dsa`, and `x-wing` crates.
pub fn synthetic_identity_from_ed25519(
    signing_key: &ed25519_dalek::SigningKey,
) -> IdentityPublicKeys {
    use crate::vc::sign::HybridSigningKey;
    HybridSigningKey::from_ed25519_derived(signing_key.clone())
        .identity_keys()
        .clone()
}

/// Expand arbitrary-length bytes via RFC 5869 HKDF-SHA256 (pure `sha2`, no extra deps).
pub(crate) fn hkdf_sha256_expand(ikm: &[u8], salt: &[u8], info: &[u8], out: &mut [u8]) {
    let prk = hmac_sha256(salt, ikm);
    let mut prev = [0u8; 32];
    let mut offset = 0usize;
    let mut counter: u8 = 1;
    while offset < out.len() {
        let mut input = Vec::with_capacity(32 + info.len() + 1);
        if counter > 1 {
            input.extend_from_slice(&prev);
        }
        input.extend_from_slice(info);
        input.push(counter);
        prev = hmac_sha256(&prk, &input);
        let take = (out.len() - offset).min(32);
        out[offset..offset + take].copy_from_slice(&prev[..take]);
        offset += take;
        counter = counter
            .checked_add(1)
            .expect("HKDF output length fits in 255 blocks");
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let out: [u8; 32] = outer.finalize().into();
    key_block.fill(0);
    ipad.fill(0);
    opad.fill(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn sample_identity(seed_byte: u8) -> IdentityPublicKeys {
        let ed = SigningKey::from_bytes(&[seed_byte; 32]).verifying_key();
        let mut mldsa = [0u8; MLDSA65_PUBLIC_KEY_LEN];
        for (i, b) in mldsa.iter_mut().enumerate() {
            *b = seed_byte.wrapping_add((i % 251) as u8);
        }
        let mut slh = [0u8; SLHDSA192S_PUBLIC_KEY_LEN];
        for (i, b) in slh.iter_mut().enumerate() {
            *b = seed_byte.wrapping_mul(3).wrapping_add(i as u8);
        }
        let mut xwing = [0u8; XWING_PUBLIC_KEY_LEN];
        for (i, b) in xwing.iter_mut().enumerate() {
            *b = seed_byte.wrapping_mul(7).wrapping_add((i % 251) as u8);
        }
        IdentityPublicKeys::new(ed, mldsa, slh, xwing)
    }

    #[test]
    fn official_dif_did_peer_4_test_vector_matches_byte_for_byte() {
        // Exact compact JSON from DIF peer-did-method-spec `spec/core.md` §Method 4
        // and `decentralized-identity/did-peer-4/tests/test_did_peer_4.py`.
        let compact_json = concat!(
            r##"{"@context":["https://www.w3.org/ns/did/v1","https://w3id.org/security/suites/x25519-2020/v1","https://w3id.org/security/suites/ed25519-2020/v1"],"##,
            r##""verificationMethod":[{"id":"#6LSqPZfn","type":"X25519KeyAgreementKey2020","publicKeyMultibase":"z6LSqPZfn9krvgXma2icTMKf2uVcYhKXsudCmPoUzqGYW24U"},"##,
            r##"{"id":"#6MkrCD1c","type":"Ed25519VerificationKey2020","publicKeyMultibase":"z6MkrCD1csqtgdj8sjrsu8jxcbeyP6m7LiK87NzhfWqio5yr"}],"##,
            r##""authentication":["#6MkrCD1c"],"assertionMethod":["#6MkrCD1c"],"keyAgreement":["#6LSqPZfn"],"##,
            r##""capabilityInvocation":["#6MkrCD1c"],"capabilityDelegation":["#6MkrCD1c"],"##,
            r##""service":[{"id":"#didcommmessaging-0","type":"DIDCommMessaging","serviceEndpoint":{"uri":"didcomm:transport/queue","accept":["didcomm/v2"],"routingKeys":[]}}]}"##
        );
        let expected_short = "did:peer:4zQmd8CpeFPci817KDsbSAKWcXAE2mjvCQSasRewvbSF54Bd";
        let expected_enc = "z2M1k7h4psgp4CmJcnQn2Ljp7Pz7ktsd7oBhMU3dWY5s4fhFNj17qcRTQ427C7QHNT6cQ7T3XfRh35Q2GhaNFZmWHVFq4vL7F8nm36PA9Y96DvdrUiRUaiCuXnBFrn1o7mxFZAx14JL4t8vUWpuDPwQuddVo1T8myRiVH7wdxuoYbsva5x6idEpCQydJdFjiHGCpNc2UtjzPQ8awSXkctGCnBmgkhrj5gto3D4i3EREXYq4Z8r2cWGBr2UzbSmnxW2BuYddFo9Yfm6mKjtJyLpF74ytqrF5xtf84MnGFg1hMBmh1xVx1JwjZ2BeMJs7mNS8DTZhKC7KH38EgqDtUZzfjhpjmmUfkXg2KFEA3EGbbVm1DPqQXayPYKAsYPS9AyKkcQ3fzWafLPP93UfNhtUPL8JW5pMcSV3P8v6j3vPXqnnGknNyBprD6YGUVtgLiAqDBDUF3LSxFQJCVYYtghMTv8WuSw9h1a1SRFrDQLGHE4UrkgoRvwaGWr64aM87T1eVGkP5Dt4L1AbboeK2ceLArPScrdYGTpi3BpTkLwZCdjdiFSfTy9okL1YNRARqUf2wm8DvkVGUU7u5nQA3ZMaXWJAewk6k1YUxKd7LvofGUK4YEDtoxN5vb6r1Q2godrGqaPkjfL3RoYPpDYymf9XhcgG8Kx3DZaA6cyTs24t45KxYAfeCw4wqUpCH9HbpD78TbEUr9PPAsJgXBvBj2VVsxnr7FKbK4KykGcg1W8M1JPz21Z4Y72LWgGQCmixovrkHktcTX1uNHjAvKBqVD5C7XmVfHgXCHj7djCh3vzLNuVLtEED8J1hhqsB1oCBGiuh3xXr7fZ9wUjJCQ1HYHqxLJKdYKtoCiPmgKM7etVftXkmTFETZmpM19aRyih3bao76LdpQtbw636r7a3qt8v4WfxsXJetSL8c7t24SqQBcAY89FBsbEnFNrQCMK3JEseKHVaU388ctvRD45uQfe5GndFxthj4iSDomk4uRFd1uRbywoP1tRuabHTDX42UxPjz";
        let expected_long = format!("{expected_short}:{expected_enc}");

        let encoded = encode_peer_did_4_compact_json_bytes(compact_json.as_bytes()).unwrap();
        assert_eq!(encoded.as_str(), expected_long);
        assert_eq!(
            long_to_short(encoded.as_str()).unwrap().as_str(),
            expected_short
        );

        let decoded = decode_peer_did_4(&expected_long).unwrap();
        assert_eq!(
            decoded,
            serde_json::from_str::<Value>(compact_json).unwrap()
        );

        let resolved_long = resolve_peer_did_4(&expected_long).unwrap();
        assert_eq!(resolved_long["id"], expected_long);
        assert_eq!(resolved_long["alsoKnownAs"], json!([expected_short]));
        assert_eq!(
            resolved_long["verificationMethod"][0]["controller"],
            expected_long
        );

        let resolved_short = resolve_peer_did_4_short(&expected_long).unwrap();
        assert_eq!(resolved_short["id"], expected_short);
        assert_eq!(resolved_short["alsoKnownAs"], json!([expected_long]));
        assert_eq!(
            resolved_short["verificationMethod"][0]["controller"],
            expected_short
        );
    }

    #[test]
    fn four_key_identity_round_trips_deterministically() {
        let id = sample_identity(0x42);
        let long = id.to_long_did();
        let short = id.to_short_did();

        assert_eq!(short.as_str().len(), SHORT_PEER_DID_4_LEN);
        assert!(short.as_str().starts_with("did:peer:4zQm"));
        assert!(long.as_str().starts_with(&format!("{}:z", short.as_str())));
        assert_eq!(parse_did(short.as_str()).unwrap(), short);
        assert_eq!(parse_did(long.as_str()).unwrap(), long);
        assert!(did_matches(short.as_str(), long.as_str()));

        let decoded = IdentityPublicKeys::from_long_did(&long).unwrap();
        assert_eq!(decoded, id);

        let matched =
            IdentityPublicKeys::from_long_did_matching_short(&short, long.as_str()).unwrap();
        assert_eq!(matched, id);
    }

    #[test]
    fn swapped_key_in_document_fails_hash_check() {
        let id = sample_identity(0x11);
        let short = id.to_short_did();

        // Swap just 1 byte in SLH-DSA reserve key -> new long DID does not match original short DID.
        let mut altered = id.clone();
        altered.slhdsa192s[0] ^= 0x01;
        let altered_long = altered.to_long_did();
        assert_ne!(altered.to_short_did(), short);
        assert_eq!(
            IdentityPublicKeys::from_long_did_matching_short(&short, altered_long.as_str()),
            Err(DidError::HashMismatch)
        );

        // Splice altered encoded_doc onto original short hash -> fails decode hash check.
        let (_, altered_enc) = split_long_peer_did_4(altered_long.as_str()).unwrap();
        let forged_long = Did(format!("{}:{altered_enc}", short.as_str()));
        assert_eq!(
            IdentityPublicKeys::from_long_did(&forged_long),
            Err(DidError::HashMismatch)
        );
    }

    #[test]
    fn reserve_slhdsa_key_rejected_if_placed_in_assertion_method() {
        let id = sample_identity(0x22);
        let mut doc = id.to_input_document();
        doc["assertionMethod"]
            .as_array_mut()
            .unwrap()
            .push(Value::String(KEY_ID_SLHDSA192S.into()));
        let long = encode_peer_did_4(&doc).unwrap();
        assert!(matches!(
            IdentityPublicKeys::from_long_did(&long),
            Err(DidError::InvalidFormat(_))
        ));
    }

    #[test]
    fn legacy_did_key_and_other_methods_are_rejected() {
        for legacy in [
            "did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT",
            "did:key:ukSR1234",
            "did:web:issuer.example",
            "did:peer:0z6MkpTHR8VNsBxYAAWHut2Geadd9jSwuBV8xRoAnwWsdvktH",
            "did:peer:2.Vz6Mkj3PUd1WjvaDhNZhhhXQdz5UnZXmS7ehtx8bsPpD47kKc",
        ] {
            assert_eq!(
                parse_did(legacy),
                Err(DidError::UnsupportedMethod),
                "{legacy}"
            );
            assert_eq!(
                parse_short_did(legacy),
                Err(DidError::UnsupportedMethod),
                "{legacy}"
            );
        }
        assert!(matches!(
            parse_did("not-a-did"),
            Err(DidError::InvalidFormat(_))
        ));
    }

    #[test]
    fn multikey_round_trips_and_rejects_wrong_headers() {
        let id = sample_identity(0x55);
        assert_eq!(
            decode_ed25519_multibase(&encode_ed25519_multibase(&id.ed25519)).unwrap(),
            id.ed25519
        );
        assert_eq!(
            decode_mldsa65_multibase(&encode_mldsa65_multibase(&id.mldsa65)).unwrap(),
            *id.mldsa65
        );
        assert_eq!(
            decode_slhdsa192s_multibase(&encode_slhdsa192s_multibase(&id.slhdsa192s)).unwrap(),
            id.slhdsa192s
        );
        assert_eq!(
            decode_xwing_multibase(&encode_xwing_multibase(&id.xwing)).unwrap(),
            *id.xwing
        );

        // Wrong multicodec header rejected for each PQ key type.
        let mldsa_mb = encode_mldsa65_multibase(&id.mldsa65);
        assert!(matches!(
            decode_slhdsa192s_multibase(&mldsa_mb),
            Err(DidError::InvalidFormat(_))
        ));
        assert!(matches!(
            decode_xwing_multibase(&mldsa_mb),
            Err(DidError::InvalidFormat(_))
        ));
    }
}
