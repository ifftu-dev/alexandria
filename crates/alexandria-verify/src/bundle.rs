//! Credential bundles (§20.4): opening one, and what a verifier may believe
//! from it.
//!
//! A bundle carries credentials and the status lists they name, so they can
//! be checked with nothing else to hand. It comes from the person presenting
//! the credentials, who is the party with a motive to hide a revocation. So a
//! status list in a bundle counts for a credential only when it is a signed
//! `BitstringStatusListCredential` and all of these hold:
//!
//! - its proof verifies against the key committed in its issuer's `did:peer:4` document;
//! - its issuer is the credential's issuer;
//! - its `id` is the list the credential's status entry names;
//! - its `statusPurpose` includes the entry's purpose.
//!
//! A list document that is present but fails any of these is left out, and a
//! credential naming it is pending with the `*_unavailable` reason for that
//! purpose. A list that is absent, including one carried only as an unsigned
//! row in a format 1.0 bundle, leaves the credential pending with the
//! `*_missing` reason. Neither is an error: one bad list must not hide the
//! results of the credentials that do not depend on it.
//!
//! Each issuer's `did:peer:4` document travels once, in `did_documents`. A
//! credential or list document signed with its issuer's document attached
//! carries, in a bundle, its issuer's short DID in `issuerDidDocument`
//! instead: a reference to that one copy
//! ([`CredentialBundle::carry_documents_once`]). Opening a bundle puts the
//! document back, so every credential and list is verified as the exact
//! document its issuer signed. A reference whose document the bundle does
//! not carry leaves the issuer's key missing.
//!
//! A bundle is refused as a whole only when it is not a bundle, exceeds
//! [`BUNDLE_JSON_LIMITS`] or the per-credential limits, declares a format
//! version this crate does not know, or has a `credentials` entry that is not
//! a credential. An optional field of the wrong shape is read as absent, and
//! an entry in one that does not decode is skipped.
//!
//! Like the rest of the crate this performs no I/O: callers hand over bytes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attestation::AttestationTrust;
use crate::coverage::CoverageStatement;
use crate::did::{did_matches, is_short_peer_did_4, long_to_short, Did};
use crate::json::{parse_untrusted, JsonLimits, UntrustedJsonError};
use crate::time::rfc3339_to_unix;
use crate::vc::anchor::{receipt_is_structurally_valid_with_doc, AnchorEvidence, AnchorReceipt};
use crate::vc::status::{status_purposes, verify_fetched_list_with_doc, MAX_DECODED_BYTES};
use crate::vc::verify::verify_credential_with_attestation;
use crate::vc::{
    decode_credential, CredentialStatus, VerifiableCredential, VerificationPolicy,
    VerificationResult,
};
use crate::{StatusListEvidence, StoreLookup, VerificationStore};

/// The format this crate writes: credentials beside the signed list
/// documents they name, with no unsigned rows.
pub const FORMAT_VERSION: &str = "alexandria-credential-bundle/2.0";

/// The earlier format. It still opens, and its credentials still verify, but
/// its unsigned `status_lists` rows are never read: a list it carries only as
/// a row is absent. Signed list documents in it count like any other.
pub const LEGACY_FORMAT_VERSION: &str = "alexandria-credential-bundle/1.0";

/// Structural limits for a whole bundle, applied before anything is decoded.
/// Each credential in it must also fit
/// [`crate::vc::CREDENTIAL_JSON_LIMITS`], so a bundle cannot carry a
/// credential that would be refused on its own. A list document is bounded
/// here instead: its `encodedList` may be as long as a GZIP-compressed list of
/// [`MAX_DECODED_BYTES`] that did not compress at all.
pub const BUNDLE_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: 16 * 1024 * 1024,
    max_depth: 32,
    max_array_len: 4096,
    max_object_entries: 256,
    max_string_bytes: 1 + 4 * (MAX_DECODED_BYTES + 1024).div_ceil(3),
};

/// A bundle in the current format, as written.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialBundle {
    pub format_version: String,
    pub credentials: Vec<VerifiableCredential>,
    /// The signed list document of every status list the credentials name
    /// and the exporter holds. A list it does not hold is left out, never
    /// synthesised.
    #[serde(default)]
    pub status_list_credentials: Vec<VerifiableCredential>,
    /// Anchor receipts for the credentials, where the exporter holds one. A
    /// receipt proves a credential is a leaf of an anchored batch once its
    /// transaction is looked up on the ledger, which a bundle cannot do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchor_receipts: Vec<AnchorReceipt>,
    /// The coverage statements the credentials' integrity assertions name by
    /// digest. A statement's digest is over its own bytes, so it checks
    /// itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coverage_statements: Vec<CoverageStatement>,
    /// Long-form `did:peer:4zQm...:z...` documents carried for issuers in this
    /// bundle so offline verifiers can check short-form issuer DIDs without a
    /// database or network lookup. Each issuer's document is here once, and
    /// each entry is hash-verified on open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub did_documents: Vec<String>,
}

impl CredentialBundle {
    /// Carry each issuer's `did:peer:4` document once, in
    /// [`Self::did_documents`].
    ///
    /// A credential or list document whose `issuerDidDocument` is the
    /// document of its short-form issuer gives that document up to
    /// `did_documents` and keeps the issuer's short DID in its place, which
    /// [`open_value`] reads back as a reference to it. The issuer signed the
    /// document with the long form attached, and opening restores exactly
    /// that, so every signature still verifies. An attached document that is
    /// not its issuer's is left where it is, for verification to refuse.
    /// `did_documents` ends sorted, each document once.
    pub fn carry_documents_once(&mut self) {
        let mut documents: BTreeSet<String> = self.did_documents.drain(..).collect();
        for vc in self
            .credentials
            .iter_mut()
            .chain(self.status_list_credentials.iter_mut())
        {
            let issuer = vc.issuer.id().as_str();
            let Some(document) = vc.issuer_did_document.as_deref() else {
                continue;
            };
            if !is_short_peer_did_4(issuer)
                || !long_to_short(document).is_ok_and(|short| short.as_str() == issuer)
            {
                continue;
            }
            let reference = issuer.to_string();
            if let Some(document) = vc.issuer_did_document.replace(reference) {
                documents.insert(document);
            }
        }
        self.did_documents = documents.into_iter().collect();
    }
}

/// Put back the document a bundle entry refers to: an `issuerDidDocument`
/// that is the entry's own short-form issuer names the copy in
/// `did_documents`. Without that copy the entry carries no document, and its
/// issuer's key is missing.
fn attach_document(vc: &mut VerifiableCredential, documents: &BTreeMap<String, String>) {
    let issuer = vc.issuer.id().as_str();
    if is_short_peer_did_4(issuer) && vc.issuer_did_document.as_deref() == Some(issuer) {
        vc.issuer_did_document = documents.get(issuer).cloned();
    }
}

/// Why a bundle could not be opened at all.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BundleError {
    /// Not JSON, or JSON over [`BUNDLE_JSON_LIMITS`].
    #[error("bundle is not acceptable JSON: {0}")]
    Json(#[source] UntrustedJsonError),
    /// No `format_version`: whatever this is, it is not a bundle.
    #[error("not a credential bundle")]
    NotABundle,
    #[error("unsupported bundle format version {0:?}")]
    UnsupportedVersion(String),
    /// A known version whose fields do not have the shape it defines.
    #[error("malformed bundle: {0}")]
    Malformed(String),
    /// A credential over the single-credential limits, or not a credential.
    #[error("bundle credential {index}: {source}")]
    Credential {
        index: usize,
        #[source]
        source: UntrustedJsonError,
    },
}

/// An opened bundle: its credentials, and the store to verify them against.
#[derive(Debug, Clone)]
pub struct OpenedBundle {
    /// The version the bundle declared, [`FORMAT_VERSION`] or
    /// [`LEGACY_FORMAT_VERSION`].
    pub format_version: String,
    pub credentials: Vec<VerifiableCredential>,
    pub coverage_statements: Vec<CoverageStatement>,
    pub store: BundleStore,
}

impl OpenedBundle {
    /// Verify every credential against the bundle's own store, in bundle
    /// order, with no attestation trust inputs.
    pub fn verify(&self, time: &str, policy: &VerificationPolicy) -> Vec<VerificationResult> {
        self.verify_with_attestation(time, policy, &AttestationTrust::default())
    }

    /// [`Self::verify`], checking device attestation evidence against
    /// `trust`.
    pub fn verify_with_attestation(
        &self,
        time: &str,
        policy: &VerificationPolicy,
        trust: &AttestationTrust,
    ) -> Vec<VerificationResult> {
        self.credentials
            .iter()
            .map(|vc| verify_credential_with_attestation(&self.store, vc, time, policy, trust))
            .collect()
    }
}

/// Parse `bytes` under [`BUNDLE_JSON_LIMITS`] and open them as a bundle.
pub fn open(bytes: &[u8]) -> Result<OpenedBundle, BundleError> {
    let value = parse_untrusted(bytes, &BUNDLE_JSON_LIMITS).map_err(BundleError::Json)?;
    open_value(&value)
}

/// Open an already parsed bundle. `value` must have been parsed with
/// [`parse_untrusted`] under [`BUNDLE_JSON_LIMITS`] or tighter limits; this is
/// for a caller that parses once and then decides which shape it was handed.
pub fn open_value(value: &Value) -> Result<OpenedBundle, BundleError> {
    let version = value
        .get("format_version")
        .and_then(Value::as_str)
        .ok_or(BundleError::NotABundle)?;
    if version != FORMAT_VERSION && version != LEGACY_FORMAT_VERSION {
        return Err(BundleError::UnsupportedVersion(version.to_string()));
    }
    // An optional field that is not a list is read as absent.
    let optional = |name: &str| match value.get(name) {
        Some(Value::Array(entries)) => entries.as_slice(),
        _ => &[][..],
    };
    let Some(Value::Array(credentials)) = value.get("credentials") else {
        return Err(BundleError::Malformed("credentials is not a list".into()));
    };

    let mut credentials = credentials
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            serde_json::to_vec(entry)
                .map_err(|e| UntrustedJsonError::Invalid(e.to_string()))
                .and_then(|bytes| decode_credential(&bytes))
                .map_err(|source| BundleError::Credential { index, source })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let anchor_receipts: Vec<AnchorReceipt> = decodable(optional("anchor_receipts"));
    let coverage_statements: Vec<CoverageStatement> = decodable(optional("coverage_statements"));
    let mut did_documents: BTreeMap<String, String> = BTreeMap::new();
    for entry in optional("did_documents") {
        if let Some(long_did) = entry.as_str() {
            if let Ok(short) = long_to_short(long_did) {
                did_documents.insert(short.0, long_did.to_string());
            }
        }
    }
    for vc in &credentials {
        if let Some(ref long_did) = vc.issuer_did_document {
            if let Ok(short) = long_to_short(long_did) {
                did_documents
                    .entry(short.0)
                    .or_insert_with(|| long_did.clone());
            }
        }
    }
    for vc in &mut credentials {
        attach_document(vc, &did_documents);
    }
    let lists = optional("status_list_credentials")
        .iter()
        .map(|entry| SignedList::check(entry, &did_documents))
        .collect();

    Ok(OpenedBundle {
        format_version: version.to_string(),
        credentials,
        coverage_statements,
        store: BundleStore {
            lists,
            anchor_receipts,
            did_documents,
        },
    })
}

/// The entries that decode as `T`; the rest are skipped.
fn decodable<T: serde::de::DeserializeOwned>(entries: &[Value]) -> Vec<T> {
    entries
        .iter()
        .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
        .collect()
}

/// One entry of `status_list_credentials`, checked once on opening.
#[derive(Debug, Clone)]
enum SignedList {
    /// The document is a status list its own issuer signed. Whether it counts
    /// for a credential is decided per credential.
    Verified {
        id: String,
        issuer: Did,
        /// Every purpose the list declares; an entry may read it for any.
        purposes: Vec<String>,
        bits: Vec<u8>,
        valid_from: String,
        /// `valid_from` in seconds since the epoch: copies are ordered by
        /// the instant, never by the text.
        signed_at: i64,
    },
    /// Present under this id but not a verifiable status list, or one whose
    /// `validFrom` is not a time and so cannot be ordered against another
    /// copy.
    Bad { id: String },
    /// Not even an id to file it under.
    Anonymous,
}

impl SignedList {
    fn check(entry: &Value, did_documents: &BTreeMap<String, String>) -> Self {
        let Some(id) = entry.get("id").and_then(Value::as_str) else {
            return Self::Anonymous;
        };
        let bad = || Self::Bad { id: id.to_string() };
        let Ok(mut document) = serde_json::from_value::<VerifiableCredential>(entry.clone()) else {
            return bad();
        };
        attach_document(&mut document, did_documents);
        let purposes: Vec<String> = status_purposes(&document)
            .into_iter()
            .map(str::to_string)
            .collect();
        let Some(purpose) = purposes.first() else {
            return bad();
        };
        let Some(signed_at) = rfc3339_to_unix(&document.valid_from) else {
            return bad();
        };
        let fallback_doc = did_documents
            .get(document.issuer.as_str())
            .map(String::as_str);
        // The fetched-list check against the document's own claims verifies
        // its proof, shape and encoding. Issuer and purpose are compared with
        // the naming credential's at lookup.
        match verify_fetched_list_with_doc(
            &document,
            id,
            document.issuer.id(),
            purpose,
            fallback_doc,
        ) {
            Ok(bits) => Self::Verified {
                id: id.to_string(),
                issuer: document.issuer.id().clone(),
                purposes,
                bits,
                valid_from: document.valid_from.clone(),
                signed_at,
            },
            Err(_) => bad(),
        }
    }

    fn id(&self) -> Option<&str> {
        match self {
            Self::Verified { id, .. } | Self::Bad { id } => Some(id),
            Self::Anonymous => None,
        }
    }
}

/// A [`VerificationStore`] over a bundle's own contents.
///
/// It answers status for a credential through
/// [`VerificationStore::status_list`], which applies the four checks. Asked
/// for a list by id alone it cannot tell whose credential the list is for, so
/// [`VerificationStore::status_list_bits`] is always unavailable. Issuer keys
/// come from hash-verified `did:peer:4` documents carried on credentials or in
/// `did_documents`. Supersession is a fact about a local collection, which a
/// bundle is not, so it is never known.
#[derive(Debug, Clone)]
pub struct BundleStore {
    lists: Vec<SignedList>,
    anchor_receipts: Vec<AnchorReceipt>,
    did_documents: BTreeMap<String, String>,
}

impl VerificationStore for BundleStore {
    fn did_document(&self, did: &Did) -> StoreLookup<String> {
        match self.did_documents.get(did.as_str()) {
            Some(long_did) => StoreLookup::Found(long_did.clone()),
            None => StoreLookup::Missing,
        }
    }

    fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
        StoreLookup::Unavailable
    }

    fn status_list(
        &self,
        entry: &CredentialStatus,
        issuer: &Did,
    ) -> StoreLookup<StatusListEvidence> {
        let named = &entry.status_list_credential;
        let mut present = false;
        let mut best: Option<(i64, StatusListEvidence)> = None;
        for list in self.lists.iter().filter(|l| l.id() == Some(named.as_str())) {
            present = true;
            let SignedList::Verified {
                issuer: signer,
                purposes,
                bits,
                valid_from,
                signed_at,
                ..
            } = list
            else {
                continue;
            };
            if !did_matches(signer.as_str(), issuer.as_str())
                || !purposes.contains(&entry.status_purpose)
            {
                continue;
            }
            // Two good copies of one list: the later signing is the more
            // current status.
            if best.as_ref().is_none_or(|(at, _)| at < signed_at) {
                best = Some((
                    *signed_at,
                    StatusListEvidence {
                        bits: bits.clone(),
                        valid_from: Some(valid_from.clone()),
                    },
                ));
            }
        }
        match best {
            Some((_, list)) => StoreLookup::Found(list),
            None if present => StoreLookup::Unavailable,
            None => StoreLookup::Missing,
        }
    }

    fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
        StoreLookup::Missing
    }

    /// A bundle can carry a credential's receipt but not the ledger's word on
    /// the transaction it names, so an anchor with a receipt is unavailable
    /// here rather than confirmed.
    fn integrity_anchor(&self, credential_hash: &str) -> StoreLookup<AnchorEvidence> {
        let holds_receipt = self.anchor_receipts.iter().any(|receipt| {
            let issuer_doc = self
                .did_documents
                .get(&receipt.issuer_did)
                .map(String::as_str);
            receipt_is_structurally_valid_with_doc(credential_hash, receipt, issuer_doc)
        });
        if holds_receipt {
            StoreLookup::Unavailable
        } else {
            StoreLookup::Missing
        }
    }
}
