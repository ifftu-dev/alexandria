//! Bitstring Status List v1.0: the status list a credential names.
//!
//! A status list is a bitstring. Bit *n* is the status of the credential entry
//! whose `credentialStatus.statusListIndex` is *n*; it lives in byte `n / 8` at bit
//! position `n % 8` counted from the most significant bit — the list reads
//! left to right, which is the order the specification defines and the one
//! that interoperates with every other implementation.
//!
//! The list is published as a credential of its own (`BitstringStatusListCredential`)
//! whose subject carries the bitstring GZIP-compressed and multibase
//! base64url encoded (`u…`). A list is at least 131,072 bits so that the
//! position of any one credential in it reveals nothing about how many were
//! issued.
//!
//! # One list, both purposes
//!
//! `credentialSubject.statusPurpose` may be one string or several. An issuer
//! keeps one list serving [`ISSUER_STATUS_PURPOSES`], revocation and
//! suspension, and each credential it issues takes two bits in it: its
//! revocation entry names an even index and its suspension entry the next
//! one. Every bit still means one purpose, the one its entry states, so a
//! revocation never reads as a suspension. A verifier reads the bit at the
//! entry's index once the list declares the entry's purpose among its own
//! ([`verify_fetched_list`]).
//!
//! # Where a list lives
//!
//! `credentialStatus.statusListCredential` is a URL a verifier can fetch
//! (§14.11.2). A host serves issuer *i*'s list number *n* at
//! `{origin}/status-lists/{i}/{n}` — see [`list_url`] and [`parse_list_url`] —
//! and the document it returns is the signed `BitstringStatusListCredential`
//! whose `id` is that same URL. [`verify_fetched_list`] is the check a verifier
//! runs on what came back: the fetched document must be the list the
//! credential named, signed by the credential's issuer, before a bit in it
//! means anything. An issuer with no host names a `urn:` instead and the list
//! travels in the §20.4 bundle.

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use std::io::{Read, Write};

use super::{
    sign::{sign_credential, HybridSigningKey, UnsignedCredential},
    suite::{builtin_suite, DEFAULT_REQUIRED_SUITES},
    verify::resolve_proof_key,
    CredentialSubject, Proof, VcError, VerifiableCredential, BITSTRING_STATUS_LIST,
    BITSTRING_STATUS_LIST_CREDENTIAL, DATA_INTEGRITY_PROOF,
};
use crate::did::{did_matches, parse_short_did, Did, IdentityPublicKeys};

/// The specification's minimum list size, in bits.
pub const MIN_BITS: usize = 131_072;
/// The largest decoded list this crate will accept: 1 MiB, or 8,388,608
/// entries. A compressed list is small; the decoded one must be bounded.
pub const MAX_DECODED_BYTES: usize = 1 << 20;

/// Read bit `index`, most significant bit first within each byte.
pub fn get_bit(bits: &[u8], index: usize) -> Option<bool> {
    let byte = bits.get(index / 8)?;
    Some((byte >> (7 - (index % 8))) & 1 == 1)
}

/// Set bit `index`, most significant bit first within each byte.
pub fn set_bit(bits: &mut [u8], index: usize, value: bool) -> Result<(), VcError> {
    let byte = bits
        .get_mut(index / 8)
        .ok_or_else(|| VcError::InvalidCredential(format!("status index {index} out of range")))?;
    let mask = 1u8 << (7 - (index % 8));
    if value {
        *byte |= mask;
    } else {
        *byte &= !mask;
    }
    Ok(())
}

/// `u` + base64url (no padding) of the GZIP-compressed bitstring.
pub fn encode_list(bits: &[u8]) -> Result<String, VcError> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bits)
        .and_then(|_| encoder.finish())
        .map(|compressed| format!("u{}", super::sign::b64url(&compressed)))
        .map_err(|e| VcError::InvalidCredential(format!("gzip: {e}")))
}

/// Decode an `encodedList` back to its bitstring, refusing anything that
/// is not multibase base64url or that would decompress past the limit.
pub fn decode_list(encoded: &str) -> Result<Vec<u8>, VcError> {
    let body = encoded.strip_prefix('u').ok_or_else(|| {
        VcError::InvalidCredential("encodedList is not multibase base64url".into())
    })?;
    let compressed = super::sign::b64url_decode(body)
        .ok_or_else(|| VcError::InvalidCredential("encodedList is not base64url".into()))?;
    let mut out = Vec::new();
    GzDecoder::new(compressed.as_slice())
        .take(MAX_DECODED_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| VcError::InvalidCredential(format!("gunzip: {e}")))?;
    if out.len() > MAX_DECODED_BYTES {
        return Err(VcError::InvalidCredential(
            "status list is larger than 1 MiB".into(),
        ));
    }
    Ok(out)
}

/// Path prefix under which a host serves status lists.
pub const STATUS_LIST_PATH: &str = "/status-lists";

/// Where a host serves one issuer's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListLocation {
    /// Scheme and authority, no trailing slash.
    pub origin: String,
    pub issuer: Did,
    pub number: u32,
}

/// The URL `origin` serves issuer `issuer`'s list `number` at.
///
/// `origin` is a scheme and authority (`https://cloud.example`); a trailing
/// slash is dropped so the same host never names one list two ways.
pub fn list_url(origin: &str, issuer: &Did, number: u32) -> String {
    format!(
        "{}{STATUS_LIST_PATH}/{}/{number}",
        origin.trim_end_matches('/'),
        issuer.as_str()
    )
}

/// Read `origin`, issuer and list number back out of a list URL.
///
/// `None` for anything that is not exactly the shape [`list_url`] produces:
/// a `urn:` id, a different path, a non-`did:key` issuer, or a number that is
/// not a positive integer. The scheme must be `https`, or `http` on loopback
/// for development.
pub fn parse_list_url(url: &str) -> Option<ListLocation> {
    let (scheme, rest) = url.split_once("://")?;
    let (authority, path) = rest.split_once('/')?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = authority.rsplit_once(':').map_or(authority, |(h, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() {
            h
        } else {
            authority
        }
    });
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    if !(scheme == "https" || (scheme == "http" && loopback)) {
        return None;
    }
    let mut segments = path.split('/');
    if segments.next()? != &STATUS_LIST_PATH[1..] {
        return None;
    }
    let issuer = parse_short_did(segments.next()?).ok()?;
    let number_text = segments.next()?;
    if segments.next().is_some()
        || number_text.is_empty()
        || number_text.starts_with('0')
        || number_text.len() > 9
        || !number_text.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let number: u32 = number_text.parse().ok()?;
    Some(ListLocation {
        origin: format!("{scheme}://{authority}"),
        issuer,
        number,
    })
}

/// Prefix of the id of a list named by no host: `{prefix}{issuer}:{n}`.
pub const STATUS_LIST_URN_PREFIX: &str = "urn:alexandria:status-list:";

/// The id of issuer `issuer`'s list `number` when no host serves it.
pub fn list_urn(issuer: &Did, number: u32) -> String {
    format!("{STATUS_LIST_URN_PREFIX}{}:{number}", issuer.as_str())
}

/// Whether `list_id` names `issuer`'s own list: the hosted URL form
/// ([`list_url`]) or the URN form ([`list_urn`]).
///
/// A signature only proves who wrote a document; this is what stops a signer
/// speaking for its own DID from writing its bits over someone else's list.
pub fn list_names_issuer(list_id: &str, issuer: &Did) -> bool {
    if let Some(location) = parse_list_url(list_id) {
        return &location.issuer == issuer;
    }
    list_id
        .strip_prefix(STATUS_LIST_URN_PREFIX)
        .and_then(|rest| rest.rsplit_once(':'))
        .is_some_and(|(named, number)| {
            named == issuer.as_str()
                && !number.is_empty()
                && !number.starts_with('0')
                && number.len() <= 9
                && number.chars().all(|c| c.is_ascii_digit())
        })
}

/// The combined list uses a distinct number from the earlier single-purpose lists.
pub const ISSUER_STATUS_LIST_NUMBER: u32 = 3;

/// The purposes an issuer's one status list serves: a credential's
/// revocation entry and its suspension entry both name it, at adjacent
/// indexes.
pub const ISSUER_STATUS_PURPOSES: [&str; 2] = [
    super::STATUS_PURPOSE_REVOCATION,
    super::STATUS_PURPOSE_SUSPENSION,
];

/// A status list document's `credentialSubject.statusPurpose`: one string, or
/// an array of them. Empty when the document states none, or states something
/// that is neither.
pub fn status_purposes(document: &VerifiableCredential) -> Vec<&str> {
    match document.credential_subject.properties.get("statusPurpose") {
        Some(serde_json::Value::String(purpose)) => vec![purpose.as_str()],
        Some(serde_json::Value::Array(purposes)) => purposes
            .iter()
            .map(serde_json::Value::as_str)
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Check a status list document a verifier fetched against the reference that
/// led to it, and return its bitstring.
///
/// The document must be the list the credential named (`id == url`), must be
/// issued by the credential's issuer and signed by both `assertionMethod` keys
/// committed in the issuer's `did:peer:4` document, and must declare the status
/// purpose the credential uses it for among its own. A list that fails any of these says
/// nothing about the credential — it is somebody else's list, or nobody's.
pub fn verify_fetched_list(
    document: &VerifiableCredential,
    url: &str,
    issuer: &Did,
    status_purpose: &str,
) -> Result<Vec<u8>, VcError> {
    verify_fetched_list_with_doc(document, url, issuer, status_purpose, None)
}

/// Like [`verify_fetched_list`], using `fallback_long_did` when the status list
/// document omits `issuerDidDocument` (for example, inside a bundle that
/// deduplicates issuer documents).
pub fn verify_fetched_list_with_doc(
    document: &VerifiableCredential,
    url: &str,
    issuer: &Did,
    status_purpose: &str,
    fallback_long_did: Option<&str>,
) -> Result<Vec<u8>, VcError> {
    if document.id.as_deref() != Some(url) {
        return Err(VcError::InvalidCredential(format!(
            "status list id {:?} is not the list the credential named",
            document.id
        )));
    }
    if !did_matches(document.issuer.as_str(), issuer.as_str()) {
        return Err(VcError::InvalidCredential(
            "status list is not issued by the credential issuer".into(),
        ));
    }
    let long_doc = document
        .issuer_did_document
        .as_deref()
        .or(fallback_long_did);
    let keys = IdentityPublicKeys::resolve_from_did_or_doc(document.issuer.id(), long_doc)
        .map_err(|e| VcError::InvalidCredential(format!("status list issuer: {e}")))?;
    let bits = verify_status_list_credential(document, &keys)?;
    let purposes = status_purposes(document);
    if !purposes.contains(&status_purpose) {
        return Err(VcError::InvalidCredential(format!(
            "status list purposes {purposes:?} do not include {status_purpose:?}"
        )));
    }
    Ok(bits)
}

/// Build and sign the `BitstringStatusListCredential` for `bits`.
///
/// `list_id` is the URL the issued credentials name in
/// `credentialStatus.statusListCredential`; the subject is `{list_id}#list`.
/// One purpose is written as a string, several as an array.
pub fn status_list_credential(
    list_id: &str,
    issuer: &Did,
    status_purposes: &[&str],
    bits: &[u8],
    created: &str,
    key: &HybridSigningKey,
) -> Result<VerifiableCredential, VcError> {
    // Lists shorter than the specification's minimum are zero-padded: the
    // padding adds unset entries and changes no existing bit.
    let mut padded = bits.to_vec();
    if padded.len() * 8 < MIN_BITS {
        padded.resize(MIN_BITS / 8, 0);
    }
    let bits = padded.as_slice();
    let purpose = match status_purposes {
        [] => {
            return Err(VcError::InvalidCredential(
                "a status list serves at least one purpose".into(),
            ))
        }
        [one] => serde_json::Value::from(*one),
        several => serde_json::Value::from(several.to_vec()),
    };
    let mut properties = serde_json::Map::new();
    properties.insert("type".into(), BITSTRING_STATUS_LIST.into());
    properties.insert("statusPurpose".into(), purpose);
    properties.insert("encodedList".into(), encode_list(bits)?.into());
    let credential = VerifiableCredential {
        context: vec![super::context::W3C_VC_V2.into()],
        id: Some(list_id.to_string()),
        type_: vec![
            "VerifiableCredential".into(),
            BITSTRING_STATUS_LIST_CREDENTIAL.into(),
        ],
        issuer: issuer.clone().into(),
        issuer_did_document: None,
        valid_from: created.to_string(),
        valid_until: None,
        credential_subject: CredentialSubject {
            id: Did(format!("{list_id}#list")),
            properties,
        },
        credential_status: None,
        terms_of_use: None,
        witness: None,
        integrity: None,
        evidence: Vec::new(),
        related_resource: Vec::new(),
        proof: Proof::unsigned_set(created),
    };
    sign_credential(UnsignedCredential { credential }, key, issuer)
}

/// Check a status list credential's shape and hybrid proof set
/// (`eddsa-jcs-2022` + `mldsa65-jcs-2024`) against the issuer's verified
/// `did:peer:4` keys, and return its bitstring.
pub fn verify_status_list_credential(
    credential: &VerifiableCredential,
    keys: &IdentityPublicKeys,
) -> Result<Vec<u8>, VcError> {
    if !credential
        .type_
        .iter()
        .any(|t| t == BITSTRING_STATUS_LIST_CREDENTIAL)
    {
        return Err(VcError::InvalidCredential(
            "not a BitstringStatusListCredential".into(),
        ));
    }
    for required in DEFAULT_REQUIRED_SUITES {
        if !credential.proof.iter().any(|p| p.cryptosuite == *required) {
            return Err(VcError::MissingRequiredSuite((*required).to_string()));
        }
    }
    let mut seen = std::collections::HashSet::with_capacity(credential.proof.len());
    for p in &credential.proof {
        if p.cryptosuite.is_empty() || !seen.insert(p.cryptosuite.as_str()) {
            return Err(VcError::InvalidCredential(
                "duplicate or empty cryptosuite".into(),
            ));
        }
    }
    let mut doc = serde_json::to_value(credential)?;
    let proofs_val = doc
        .as_object_mut()
        .and_then(|o| o.remove("proof"))
        .ok_or_else(|| VcError::InvalidCredential("status list has no proof".into()))?;
    let proof_values = proofs_val
        .as_array()
        .ok_or_else(|| VcError::InvalidCredential("status list proof is not a proof set".into()))?;

    let issuer_did = credential.issuer.as_str();
    for (proof, proof_json) in credential.proof.iter().zip(proof_values.iter()) {
        let Some(suite) = builtin_suite(&proof.cryptosuite) else {
            continue;
        };
        if proof.type_ != DATA_INTEGRITY_PROOF || proof.proof_purpose != "assertionMethod" {
            return Err(VcError::InvalidCredential("unsupported proof".into()));
        }
        let proof_key = resolve_proof_key(keys, issuer_did, proof)
            .ok_or_else(|| VcError::Signature("status list proof key invalid".into()))?;
        if !suite.verify_proof(&doc, proof_json, &proof_key)? {
            return Err(VcError::Signature(format!(
                "status list {} signature does not verify",
                proof.cryptosuite
            )));
        }
    }
    let subject = &credential.credential_subject.properties;
    if subject.get("type").and_then(|t| t.as_str()) != Some(BITSTRING_STATUS_LIST) {
        return Err(VcError::InvalidCredential(
            "subject is not a BitstringStatusList".into(),
        ));
    }
    let encoded = subject
        .get("encodedList")
        .and_then(|e| e.as_str())
        .ok_or_else(|| VcError::InvalidCredential("subject has no encodedList".into()))?;
    decode_list(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn hybrid(seed: u8) -> HybridSigningKey {
        HybridSigningKey::from_ed25519_derived(SigningKey::from_bytes(&[seed; 32]))
    }

    #[test]
    fn bits_are_most_significant_first() {
        let mut bits = vec![0u8; 2];
        set_bit(&mut bits, 0, true).unwrap();
        set_bit(&mut bits, 9, true).unwrap();
        assert_eq!(
            bits,
            [0x80, 0x40],
            "index 0 → 0x80, index 9 → byte 1 bit 6 → 0x40"
        );
        assert_eq!(get_bit(&bits, 0), Some(true));
        assert_eq!(get_bit(&bits, 1), Some(false));
        assert_eq!(get_bit(&bits, 9), Some(true));
        assert_eq!(get_bit(&bits, 16), None);
        set_bit(&mut bits, 9, false).unwrap();
        assert_eq!(bits, [0x80, 0x00]);
        assert!(set_bit(&mut bits, 16, true).is_err());
    }

    #[test]
    fn encoded_lists_round_trip_and_are_bounded() {
        let mut bits = vec![0u8; MIN_BITS / 8];
        set_bit(&mut bits, 131_071, true).unwrap();
        let encoded = encode_list(&bits).unwrap();
        assert!(encoded.starts_with('u'));
        assert!(
            encoded.len() < 200,
            "16 KiB of zeros compresses to almost nothing"
        );
        assert_eq!(decode_list(&encoded).unwrap(), bits);
        assert!(decode_list("zNotBase64url").is_err());
        assert!(decode_list("u!!!").is_err());
        let huge = vec![0u8; MAX_DECODED_BYTES + 1];
        assert!(decode_list(&encode_list(&huge).unwrap()).is_err());
    }

    #[test]
    fn a_status_list_credential_is_signed_and_reads_back() {
        let key = hybrid(5);
        let issuer = key.short_did().clone();
        let mut bits = vec![0u8; MIN_BITS / 8];
        set_bit(&mut bits, 42, true).unwrap();
        let vc = status_list_credential(
            "urn:uuid:list-1",
            &issuer,
            &["revocation"],
            &bits,
            "2026-10-09T00:00:00Z",
            &key,
        )
        .unwrap();
        let json = serde_json::to_value(&vc).unwrap();
        assert_eq!(json["type"][1], "BitstringStatusListCredential");
        assert_eq!(json["credentialSubject"]["type"], "BitstringStatusList");
        assert_eq!(json["credentialSubject"]["id"], "urn:uuid:list-1#list");
        assert_eq!(json["credentialSubject"]["statusPurpose"], "revocation");
        let decoded = verify_status_list_credential(&vc, key.identity_keys()).unwrap();
        assert_eq!(get_bit(&decoded, 42), Some(true));
        assert_eq!(get_bit(&decoded, 41), Some(false));
        let other = hybrid(6);
        assert!(verify_status_list_credential(&vc, other.identity_keys()).is_err());
        let mut short = vec![0u8; 8];
        set_bit(&mut short, 9, true).unwrap();
        let padded = status_list_credential(
            "urn:uuid:short",
            &issuer,
            &["revocation"],
            &short,
            "2026-10-09T00:00:00Z",
            &key,
        )
        .unwrap();
        let decoded = verify_status_list_credential(&padded, key.identity_keys()).unwrap();
        assert_eq!(
            decoded.len() * 8,
            MIN_BITS,
            "short lists are padded to the minimum"
        );
        assert_eq!(get_bit(&decoded, 9), Some(true));
    }

    #[test]
    fn list_urls_round_trip_and_reject_other_shapes() {
        let issuer = hybrid(7).short_did().clone();
        let url = list_url("https://cloud.example/", &issuer, 1);
        assert_eq!(
            url,
            format!("https://cloud.example/status-lists/{}/1", issuer.as_str())
        );
        let location = parse_list_url(&url).unwrap();
        assert_eq!(location.origin, "https://cloud.example");
        assert_eq!(location.issuer, issuer);
        assert_eq!(location.number, 1);
        let local = parse_list_url(&list_url("http://127.0.0.1:8080", &issuer, 12)).unwrap();
        assert_eq!(local.origin, "http://127.0.0.1:8080");
        assert_eq!(local.number, 12);
        for bad in [
            list_urn(&issuer, 1),
            format!("http://cloud.example/status-lists/{}/1", issuer.as_str()),
            format!("https://cloud.example/lists/{}/1", issuer.as_str()),
            format!("https://cloud.example/status-lists/{}/0", issuer.as_str()),
            format!("https://cloud.example/status-lists/{}/01", issuer.as_str()),
            format!(
                "https://cloud.example/status-lists/{}/1/extra",
                issuer.as_str()
            ),
            format!("https://cloud.example/status-lists/{}/", issuer.as_str()),
            format!(
                "https://user@cloud.example/status-lists/{}/1",
                issuer.as_str()
            ),
            "https://cloud.example/status-lists/did:web:x/1".into(),
        ] {
            assert!(parse_list_url(&bad).is_none(), "{bad} should not parse");
        }
    }

    #[test]
    fn a_list_id_names_its_issuer_in_url_or_urn_form_only() {
        let issuer = hybrid(7).short_did().clone();
        let other = hybrid(9).short_did().clone();
        assert!(list_names_issuer(&list_urn(&issuer, 1), &issuer));
        assert!(list_names_issuer(
            &list_url("https://cloud.example", &issuer, 2),
            &issuer
        ));
        for not_named in [
            list_urn(&other, 1),
            list_url("https://cloud.example", &other, 1),
            format!("{STATUS_LIST_URN_PREFIX}{}:0", issuer.as_str()),
            format!("{STATUS_LIST_URN_PREFIX}{}:01", issuer.as_str()),
            format!("{STATUS_LIST_URN_PREFIX}{}:", issuer.as_str()),
            format!("urn:uuid:{}", issuer.as_str()),
        ] {
            assert!(!list_names_issuer(&not_named, &issuer), "{not_named}");
        }
    }

    #[test]
    fn a_fetched_list_must_be_the_one_named_by_the_issuer() {
        let key = hybrid(8);
        let issuer = key.short_did().clone();
        let url = list_url("https://cloud.example", &issuer, 1);
        let mut bits = vec![0u8; MIN_BITS / 8];
        set_bit(&mut bits, 3, true).unwrap();
        let vc = status_list_credential(
            &url,
            &issuer,
            &["revocation"],
            &bits,
            "2026-10-09T00:00:00Z",
            &key,
        )
        .unwrap();
        let decoded = verify_fetched_list(&vc, &url, &issuer, "revocation").unwrap();
        assert_eq!(get_bit(&decoded, 3), Some(true));

        let other_url = list_url("https://cloud.example", &issuer, 2);
        assert!(verify_fetched_list(&vc, &other_url, &issuer, "revocation").is_err());
        assert!(verify_fetched_list(&vc, &url, &issuer, "suspension").is_err());
        let other = hybrid(9).short_did().clone();
        assert!(verify_fetched_list(&vc, &url, &other, "revocation").is_err());

        let mut tampered = vc.clone();
        tampered.credential_subject.properties.insert(
            "encodedList".into(),
            encode_list(&vec![0u8; MIN_BITS / 8]).unwrap().into(),
        );
        assert!(verify_fetched_list(&tampered, &url, &issuer, "revocation").is_err());
    }

    #[test]
    fn one_list_serves_both_purposes_at_their_own_indexes() {
        let key = hybrid(10);
        let issuer = key.short_did().clone();
        let url = list_url("https://cloud.example", &issuer, 1);
        let mut bits = vec![0u8; MIN_BITS / 8];
        // Slot 2: revocation at 4, suspension at 5. Only the suspension is set.
        set_bit(&mut bits, 5, true).unwrap();
        let vc = status_list_credential(
            &url,
            &issuer,
            &ISSUER_STATUS_PURPOSES,
            &bits,
            "2026-10-09T00:00:00Z",
            &key,
        )
        .unwrap();
        let json = serde_json::to_value(&vc).unwrap();
        assert_eq!(
            json["credentialSubject"]["statusPurpose"],
            serde_json::json!(["revocation", "suspension"])
        );
        assert_eq!(status_purposes(&vc), ISSUER_STATUS_PURPOSES);
        let revocation = verify_fetched_list(&vc, &url, &issuer, "revocation").unwrap();
        let suspension = verify_fetched_list(&vc, &url, &issuer, "suspension").unwrap();
        assert_eq!(get_bit(&revocation, 4), Some(false));
        assert_eq!(get_bit(&suspension, 5), Some(true));
        assert!(verify_fetched_list(&vc, &url, &issuer, "refresh").is_err());
        assert!(
            status_list_credential(&url, &issuer, &[], &bits, "2026-10-09T00:00:00Z", &key)
                .is_err()
        );
    }

    #[test]
    fn a_purpose_that_is_neither_string_nor_strings_is_none() {
        let key = hybrid(11);
        let issuer = key.short_did().clone();
        let mut vc = status_list_credential(
            "urn:uuid:list-2",
            &issuer,
            &["revocation"],
            &[0u8; 8],
            "2026-10-09T00:00:00Z",
            &key,
        )
        .unwrap();
        for bad in [
            serde_json::json!(["revocation", 1]),
            serde_json::json!(7),
            serde_json::json!({ "purpose": "revocation" }),
        ] {
            vc.credential_subject
                .properties
                .insert("statusPurpose".into(), bad.clone());
            assert!(status_purposes(&vc).is_empty(), "{bad}");
        }
    }
}
