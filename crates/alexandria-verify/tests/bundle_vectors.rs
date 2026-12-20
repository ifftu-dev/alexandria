//! Bundle conformance vectors.
//!
//! A credential bundle comes from the person presenting it, so a verifier may
//! believe a status list in it only when the credential's issuer signed it.
//! `tests/vectors/bundles/*.json` is the authority for that rule: each file is
//! a complete bundle, a verification time, a policy, and the result expected
//! for each credential in it, in bundle order. The expected results are
//! written by hand here, not computed, so the vectors say what the spec says.
//!
//! # Regenerating
//!
//! ```sh
//! ALEXANDRIA_REGENERATE_VECTORS=1 cargo test -p alexandria-verify --test bundle_vectors
//! ```
//!
//! Keys derive from fixed byte patterns, so regeneration is byte-identical.

use std::fs;
use std::path::PathBuf;

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use alexandria_verify::bundle;
use alexandria_verify::did::Did;
use alexandria_verify::json::UntrustedJsonError;
use alexandria_verify::vc::sign::{sign_credential, HybridSigningKey, UnsignedCredential};
use alexandria_verify::vc::status::{
    encode_list, set_bit, status_list_credential, ISSUER_STATUS_PURPOSES, MIN_BITS,
};
use alexandria_verify::vc::{
    AcceptanceDecision, CredentialStatus, CredentialSubject, Proof, VerifiableCredential,
    VerificationPendingReason, VerificationPolicy, VerificationResult,
};

// ---------------------------------------------------------------------------
// Vector format
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundleVector {
    /// What the case is for, written for an implementer with a failing test.
    description: String,
    verification_time: String,
    policy: VerificationPolicy,
    /// The bundle exactly as a presenter would hand it over.
    bundle: serde_json::Value,
    /// One entry per credential in the bundle, in bundle order.
    expect: Vec<Expected>,
}

/// The part of a result a bundle decides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    credential_id: String,
    acceptance_decision: AcceptanceDecision,
    pending_reasons: Vec<VerificationPendingReason>,
    revoked: bool,
    suspended: bool,
    /// The earliest `validFrom` among the status lists read for the
    /// credential; absent when none was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status_valid_from: Option<String>,
}

impl Expected {
    fn of(result: &VerificationResult) -> Self {
        Expected {
            credential_id: result.credential_id.clone(),
            acceptance_decision: result.acceptance_decision,
            pending_reasons: result.pending_reasons.clone(),
            revoked: result.revoked,
            suspended: result.suspended,
            status_valid_from: result.status_valid_from.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic material
// ---------------------------------------------------------------------------

fn key(label: &str) -> SigningKey {
    let mut bytes = [0u8; 32];
    let b = label.as_bytes();
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = b[i % b.len().max(1)];
    }
    SigningKey::from_bytes(&bytes)
}

const NOW: &str = "2026-06-01T00:00:00Z";
/// The issuer's one list, serving both purposes.
const STATUS_LIST: &str = "urn:uuid:bundle-status-list";
const LIST_SIGNED: &str = "2026-05-15T00:00:00Z";
/// Single-purpose lists, a layout the specification also allows.
const REVOCATION_LIST: &str = "urn:uuid:bundle-revocation-list";
const SUSPENSION_LIST: &str = "urn:uuid:bundle-suspension-list";
const REVOCATION_SIGNED: &str = "2026-05-20T00:00:00Z";
const SUSPENSION_SIGNED: &str = "2026-05-10T00:00:00Z";

struct Material {
    issuer_key: SigningKey,
    issuer: Did,
    subject: Did,
}

impl Material {
    fn new() -> Self {
        let issuer_key = key("vector-issuer");
        let issuer = HybridSigningKey::from_ed25519_derived(issuer_key.clone())
            .short_did()
            .clone();
        Material {
            issuer_key,
            issuer,
            subject: HybridSigningKey::from_ed25519_derived(key("vector-subject"))
                .short_did()
                .clone(),
        }
    }

    fn entry(purpose: &str, list: &str, index: usize) -> CredentialStatus {
        CredentialStatus {
            id: format!("{list}#{purpose}-{index}"),
            type_: "BitstringStatusListEntry".into(),
            status_purpose: purpose.into(),
            status_list_index: index.to_string(),
            status_list_credential: list.into(),
        }
    }

    /// A credential signed by the issuer, naming `entries`.
    fn credential(&self, id: &str, entries: Vec<CredentialStatus>) -> VerifiableCredential {
        let credential = VerifiableCredential {
            context: vec!["https://www.w3.org/ns/credentials/v2".into()],
            id: Some(id.into()),
            type_: vec!["VerifiableCredential".into(), "FormalCredential".into()],
            issuer: self.issuer.clone().into(),
            issuer_did_document: None,
            valid_from: "2026-01-01T00:00:00Z".into(),
            valid_until: None,
            credential_subject: CredentialSubject {
                id: self.subject.clone(),
                properties: serde_json::from_value(serde_json::json!({
                    "skillId": "skill_vector",
                    "level": 3,
                    "score": 0.9,
                    "evidenceRefs": []
                }))
                .expect("subject properties"),
            },
            credential_status: Some(entries.into()),
            terms_of_use: None,
            witness: None,
            integrity: None,
            evidence: Vec::new(),
            related_resource: Vec::new(),
            proof: Proof::unsigned_set("2026-01-01T00:00:00Z"),
        };
        let hybrid = HybridSigningKey::from_ed25519_derived(self.issuer_key.clone());
        sign_credential(UnsignedCredential { credential }, &hybrid, &self.issuer)
            .expect("sign credential")
    }

    fn bits(set: &[usize]) -> Vec<u8> {
        let mut bits = vec![0u8; MIN_BITS / 8];
        for &index in set {
            set_bit(&mut bits, index, true).expect("index in range");
        }
        bits
    }

    /// A list document with `set` bits set, signed by `key` as `issuer`.
    fn list_by(
        key: &SigningKey,
        issuer: &Did,
        id: &str,
        purposes: &[&str],
        set: &[usize],
        signed: &str,
    ) -> VerifiableCredential {
        let hybrid = HybridSigningKey::from_ed25519_derived(key.clone());
        status_list_credential(id, issuer, purposes, &Self::bits(set), signed, &hybrid)
            .expect("sign list")
    }

    /// A list document signed by the credential issuer.
    fn list(
        &self,
        id: &str,
        purposes: &[&str],
        set: &[usize],
        signed: &str,
    ) -> VerifiableCredential {
        Self::list_by(&self.issuer_key, &self.issuer, id, purposes, set, signed)
    }

    /// The issuer's one list, serving both purposes, as issuers write it.
    fn status_list(&self, set: &[usize], signed: &str) -> VerifiableCredential {
        self.list(STATUS_LIST, &ISSUER_STATUS_PURPOSES, set, signed)
    }
}

/// A format 2.0 bundle as a writer makes it: each issuer's document once, in
/// `did_documents`, and referred to from what that issuer signed.
fn bundle_v2(
    credentials: &[VerifiableCredential],
    lists: &[VerifiableCredential],
) -> serde_json::Value {
    let mut written = bundle::CredentialBundle {
        format_version: bundle::FORMAT_VERSION.into(),
        credentials: credentials.to_vec(),
        status_list_credentials: lists.to_vec(),
        anchor_receipts: Vec::new(),
        coverage_statements: Vec::new(),
        did_documents: Vec::new(),
    };
    written.carry_documents_once();
    serde_json::to_value(written).expect("bundle serialises")
}

/// A format 1.0 bundle: `rows` are its unsigned `status_lists` rows.
fn bundle_v1(
    credentials: &[VerifiableCredential],
    rows: serde_json::Value,
    lists: &[VerifiableCredential],
) -> serde_json::Value {
    serde_json::json!({
        "format_version": bundle::LEGACY_FORMAT_VERSION,
        "credentials": credentials,
        "status_lists": rows,
        "status_list_credentials": lists,
    })
}

/// A format 1.0 row stating that nothing on `list` is set: two zero bytes.
fn clear_row(m: &Material, list: &str, purpose: &str) -> serde_json::Value {
    serde_json::json!({
        "list_id": list,
        "issuer_did": m.issuer.as_str(),
        "version": 2,
        "status_purpose": purpose,
        "bits_b64": "AAA=",
        "bit_length": 16
    })
}

/// `list` with its bitstring replaced after signing by one with `set` set.
fn rewritten_after_signing(mut list: VerifiableCredential, set: &[usize]) -> VerifiableCredential {
    list.credential_subject.properties.insert(
        "encodedList".into(),
        encode_list(&Material::bits(set)).expect("encode").into(),
    );
    list
}

fn vector(description: &str, bundle: serde_json::Value, expect: Vec<Expected>) -> BundleVector {
    BundleVector {
        description: description.into(),
        verification_time: NOW.into(),
        policy: VerificationPolicy::default(),
        bundle,
        expect,
    }
}

fn expected(
    credential_id: &str,
    acceptance_decision: AcceptanceDecision,
    pending_reasons: Vec<VerificationPendingReason>,
    revoked: bool,
    status_valid_from: Option<&str>,
) -> Expected {
    Expected {
        credential_id: credential_id.into(),
        acceptance_decision,
        pending_reasons,
        revoked,
        suspended: false,
        status_valid_from: status_valid_from.map(str::to_string),
    }
}

// ---------------------------------------------------------------------------
// The vectors
// ---------------------------------------------------------------------------

fn build_all() -> Vec<(&'static str, BundleVector)> {
    let m = Material::new();
    // As issuers write it: a revocation entry at `index` and a suspension
    // entry at the next index, both in the issuer's one list.
    let one_list = |index: usize| {
        vec![
            Material::entry("revocation", STATUS_LIST, index),
            Material::entry("suspension", STATUS_LIST, index + 1),
        ]
    };
    // A revocation list and a separate suspension list, the same index in each.
    let two_lists = |index: usize| {
        vec![
            Material::entry("revocation", REVOCATION_LIST, index),
            Material::entry("suspension", SUSPENSION_LIST, index),
        ]
    };
    let mut out = Vec::new();

    {
        let id = "urn:uuid:bundle-credential-clear";
        let credential = m.credential(id, one_list(6));
        out.push((
            "01-signed-list-clear",
            vector(
                "The credential's revocation entry (index 6) and suspension entry (index 7) \
                 name the issuer's one list, signed as serving both purposes, and neither bit \
                 is set. The credential is accepted, and the result carries the list's \
                 validFrom as the date its status was read from.",
                bundle_v2(&[credential], &[m.status_list(&[], LIST_SIGNED)]),
                vec![expected(
                    id,
                    AcceptanceDecision::Accept,
                    vec![],
                    false,
                    Some(LIST_SIGNED),
                )],
            ),
        ));
    }

    let revocation_only = |id: &str, list: &str, index: usize| {
        m.credential(id, vec![Material::entry("revocation", list, index)])
    };

    {
        let id = "urn:uuid:bundle-credential-revoked";
        out.push((
            "02-signed-revocation-set",
            vector(
                "The issuer signed its one list and the bit of the credential's revocation \
                 entry (index 8) is set. The credential is rejected as revoked; the \
                 suspension entry's bit (index 9) is clear, so it is not suspended.",
                bundle_v2(
                    &[m.credential(id, one_list(8))],
                    &[m.status_list(&[8], LIST_SIGNED)],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Reject,
                    vec![],
                    true,
                    Some(LIST_SIGNED),
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-legacy-row";
        out.push((
            "03-legacy-unsigned-row",
            vector(
                "A format 1.0 bundle carries the revocation list only as an unsigned row whose \
                 bits are all clear. The issuer revoked this credential; the presenter wrote \
                 the row. An unsigned row is never read, so the list is absent and the \
                 credential is pending, not accepted.",
                bundle_v1(
                    &[revocation_only(id, REVOCATION_LIST, 9)],
                    serde_json::json!([clear_row(&m, REVOCATION_LIST, "revocation")]),
                    &[],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![VerificationPendingReason::StatusListMissing],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-altered";
        let list = m.status_list(&[9], LIST_SIGNED);
        out.push((
            "04-altered-bits",
            vector(
                "The issuer signed its list with the credential's revocation bit set, and its \
                 encodedList was then replaced by an empty one. The proof no longer verifies, \
                 so the list does not count and the credential is pending with \
                 status_list_unavailable.",
                bundle_v2(
                    &[revocation_only(id, STATUS_LIST, 9)],
                    &[rewritten_after_signing(list, &[])],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![VerificationPendingReason::StatusListUnavailable],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-other-issuer";
        let other_key = key("vector-other-issuer");
        let other = HybridSigningKey::from_ed25519_derived(other_key.clone())
            .short_did()
            .clone();
        out.push((
            "05-list-from-another-issuer",
            vector(
                "The list document under the credential's list id is genuinely signed, but by \
                 another issuer under its own DID. Only the credential's issuer can speak to \
                 its status, so the list does not count and the credential is pending with \
                 status_list_unavailable.",
                bundle_v2(
                    &[revocation_only(id, STATUS_LIST, 9)],
                    &[Material::list_by(
                        &other_key,
                        &other,
                        STATUS_LIST,
                        &ISSUER_STATUS_PURPOSES,
                        &[],
                        LIST_SIGNED,
                    )],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![VerificationPendingReason::StatusListUnavailable],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-wrong-purpose";
        out.push((
            "06-list-of-the-wrong-purpose",
            vector(
                "The issuer signed the list the credential names, but as serving suspension \
                 only. A list that does not declare revocation cannot clear one, so it does not \
                 count for the revocation entry and the credential is pending with \
                 status_list_unavailable.",
                bundle_v2(
                    &[revocation_only(id, STATUS_LIST, 9)],
                    &[m.list(STATUS_LIST, &["suspension"], &[], LIST_SIGNED)],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![VerificationPendingReason::StatusListUnavailable],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-revoked-bad-suspension";
        let suspension = m.list(SUSPENSION_LIST, &["suspension"], &[], SUSPENSION_SIGNED);
        out.push((
            "07-revoked-with-bad-suspension-list",
            vector(
                "The credential names a revocation list and a separate suspension list, a \
                 layout the specification allows. The issuer's signed revocation list has the \
                 credential's bit set; the suspension list document was altered after signing. A conclusive revocation \
                 outranks the unknown suspension state: the credential is rejected, and still \
                 reports suspension_list_unavailable.",
                bundle_v2(
                    &[m.credential(id, two_lists(5))],
                    &[
                        m.list(REVOCATION_LIST, &["revocation"], &[5], REVOCATION_SIGNED),
                        rewritten_after_signing(suspension, &[5]),
                    ],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Reject,
                    vec![VerificationPendingReason::SuspensionListUnavailable],
                    true,
                    Some(REVOCATION_SIGNED),
                )],
            ),
        ));
    }

    {
        let other_list = "urn:uuid:bundle-status-list-2";
        let first = "urn:uuid:bundle-credential-first";
        let second = "urn:uuid:bundle-credential-second";
        let third = "urn:uuid:bundle-credential-third";
        let bad = m.list(other_list, &ISSUER_STATUS_PURPOSES, &[2], LIST_SIGNED);
        out.push((
            "08-one-bad-list-among-several",
            vector(
                "Three credentials. The first and third name a good signed list on which \
                 neither is set; the second names a list whose document was altered. Only the \
                 second is pending: one bad list does not hide the other results.",
                bundle_v2(
                    &[
                        revocation_only(first, STATUS_LIST, 1),
                        revocation_only(second, other_list, 2),
                        revocation_only(third, STATUS_LIST, 4),
                    ],
                    &[
                        m.status_list(&[], LIST_SIGNED),
                        rewritten_after_signing(bad, &[]),
                    ],
                ),
                vec![
                    expected(
                        first,
                        AcceptanceDecision::Accept,
                        vec![],
                        false,
                        Some(LIST_SIGNED),
                    ),
                    expected(
                        second,
                        AcceptanceDecision::Pending,
                        vec![VerificationPendingReason::StatusListUnavailable],
                        false,
                        None,
                    ),
                    expected(
                        third,
                        AcceptanceDecision::Accept,
                        vec![],
                        false,
                        Some(LIST_SIGNED),
                    ),
                ],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-impostor-signed";
        out.push((
            "09-list-signed-by-another-key",
            vector(
                "The list document names the credential's issuer but was signed with another \
                 key. The issuer's did:key resolves to its own key, the proof does not verify \
                 against it, and the credential is pending with status_list_unavailable.",
                bundle_v2(
                    &[revocation_only(id, STATUS_LIST, 9)],
                    &[Material::list_by(
                        &key("vector-impostor"),
                        &m.issuer,
                        STATUS_LIST,
                        &ISSUER_STATUS_PURPOSES,
                        &[],
                        LIST_SIGNED,
                    )],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![VerificationPendingReason::StatusListUnavailable],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-legacy-signed";
        out.push((
            "10-legacy-signed-document",
            vector(
                "A format 1.0 bundle carries both an unsigned row clearing the list and the \
                 issuer's signed document with the credential's bit set. An old bundle still \
                 opens; its signed document counts like any other and its row is not read, so \
                 the credential is rejected as revoked.",
                bundle_v1(
                    &[revocation_only(id, REVOCATION_LIST, 9)],
                    serde_json::json!([clear_row(&m, REVOCATION_LIST, "revocation")]),
                    &[m.list(REVOCATION_LIST, &["revocation"], &[9], REVOCATION_SIGNED)],
                ),
                vec![expected(
                    id,
                    AcceptanceDecision::Reject,
                    vec![],
                    true,
                    Some(REVOCATION_SIGNED),
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-document-not-carried";
        let mut value = bundle_v2(
            &[m.credential(id, one_list(4))],
            &[m.status_list(&[], LIST_SIGNED)],
        );
        value
            .as_object_mut()
            .expect("bundle object")
            .remove("did_documents");
        out.push((
            "11-issuer-document-not-carried",
            vector(
                "The credential and its list refer to their issuer's did:peer:4 document by \
                 short DID, as a writer leaves them, but the bundle's did_documents does not \
                 carry it. Nothing can be checked against the issuer's keys: the list does not \
                 count, so both entries read it as unavailable, and the credential is pending \
                 with issuer_key_missing as well, never accepted.",
                value,
                vec![expected(
                    id,
                    AcceptanceDecision::Pending,
                    vec![
                        VerificationPendingReason::StatusListUnavailable,
                        VerificationPendingReason::SuspensionListUnavailable,
                        VerificationPendingReason::IssuerKeyMissing,
                    ],
                    false,
                    None,
                )],
            ),
        ));
    }

    {
        let id = "urn:uuid:bundle-credential-suspended";
        let mut suspended = expected(
            id,
            AcceptanceDecision::Reject,
            vec![],
            false,
            Some(LIST_SIGNED),
        );
        suspended.suspended = true;
        out.push((
            "12-one-list-suspended-not-revoked",
            vector(
                "The credential's revocation entry (index 10) and suspension entry (index 11) \
                 name the issuer's one list, and only bit 11 is set. The credential is \
                 rejected as suspended and is not revoked: each bit means only the purpose of \
                 the entry that names it.",
                bundle_v2(
                    &[m.credential(id, one_list(10))],
                    &[m.status_list(&[11], LIST_SIGNED)],
                ),
                vec![suspended],
            ),
        ));
    }

    out
}

// ---------------------------------------------------------------------------
// Running them
// ---------------------------------------------------------------------------

fn vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/bundles")
}

fn regenerate() {
    let dir = vectors_dir();
    fs::create_dir_all(&dir).expect("create bundle vectors dir");
    for entry in fs::read_dir(&dir).expect("read dir").flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|x| x == "json") {
            fs::remove_file(path).expect("remove stale vector");
        }
    }
    for (name, v) in build_all() {
        let path = dir.join(format!("{name}.json"));
        let json = serde_json::to_string_pretty(&v).expect("serialise vector");
        fs::write(&path, json + "\n").expect("write vector");
    }
}

fn verify(v: &BundleVector) -> Vec<Expected> {
    let bytes = serde_json::to_vec(&v.bundle).expect("bundle bytes");
    let opened = bundle::open(&bytes).expect("vector bundles open");
    opened
        .verify(&v.verification_time, &v.policy)
        .iter()
        .map(Expected::of)
        .collect()
}

#[test]
fn bundle_vectors_match_this_implementation() {
    if std::env::var("ALEXANDRIA_REGENERATE_VECTORS").is_ok() {
        regenerate();
        return;
    }
    let mut files: Vec<_> = fs::read_dir(vectors_dir())
        .expect("read bundle vectors; regenerate with ALEXANDRIA_REGENERATE_VECTORS=1")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    assert_eq!(
        files.len(),
        build_all().len(),
        "the files on disk are the generated set"
    );
    for path in files {
        let raw = fs::read_to_string(&path).expect("read vector");
        let v: BundleVector =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(verify(&v), v.expect, "{}", path.display());
    }
}

// ---------------------------------------------------------------------------
// What refuses a whole bundle, and what never does
// ---------------------------------------------------------------------------

fn open_json(value: &serde_json::Value) -> Result<bundle::OpenedBundle, bundle::BundleError> {
    bundle::open(&serde_json::to_vec(value).expect("bytes"))
}

#[test]
fn an_unknown_format_version_is_refused() {
    let mut value = bundle_v2(&[], &[]);
    value["format_version"] = "alexandria-credential-bundle/9.0".into();
    assert_eq!(
        open_json(&value).unwrap_err(),
        bundle::BundleError::UnsupportedVersion("alexandria-credential-bundle/9.0".into())
    );
}

#[test]
fn a_credential_is_not_a_bundle() {
    let m = Material::new();
    let credential = m.credential("urn:uuid:bare", vec![]);
    assert_eq!(
        open_json(&serde_json::to_value(credential).unwrap()).unwrap_err(),
        bundle::BundleError::NotABundle
    );
    assert!(matches!(
        bundle::open(b"not json").unwrap_err(),
        bundle::BundleError::Json(_)
    ));
}

#[test]
fn an_over_limit_bundle_is_refused() {
    let oversized = vec![b' '; bundle::BUNDLE_JSON_LIMITS.max_bytes + 1];
    assert!(matches!(
        bundle::open(&oversized).unwrap_err(),
        bundle::BundleError::Json(UntrustedJsonError::TooLarge { .. })
    ));

    let mut value = bundle_v2(&[], &[]);
    value["credentials"] =
        vec![serde_json::Value::Null; bundle::BUNDLE_JSON_LIMITS.max_array_len + 1].into();
    assert!(matches!(
        open_json(&value).unwrap_err(),
        bundle::BundleError::Json(UntrustedJsonError::TooManyElements { .. })
    ));

    // Each credential must also fit the single-credential limits.
    let m = Material::new();
    let mut credential =
        serde_json::to_value(m.credential("urn:uuid:padded", vec![])).expect("credential");
    credential["credentialSubject"]["padding"] = "x".repeat(300 * 1024).into();
    let value = serde_json::json!({
        "format_version": bundle::FORMAT_VERSION,
        "credentials": [credential],
    });
    assert!(matches!(
        open_json(&value).unwrap_err(),
        bundle::BundleError::Credential { index: 0, .. }
    ));
}

#[test]
fn a_list_entry_that_is_not_a_list_is_pending_never_an_error() {
    let m = Material::new();
    let named = "urn:uuid:bundle-credential-garbage-list";
    let anonymous = "urn:uuid:bundle-credential-anonymous-list";
    let mut value = bundle_v2(
        &[
            m.credential(
                named,
                vec![Material::entry("revocation", REVOCATION_LIST, 1)],
            ),
            m.credential(
                anonymous,
                vec![Material::entry("revocation", SUSPENSION_LIST, 1)],
            ),
        ],
        &[],
    );
    value["status_list_credentials"] =
        serde_json::json!([{ "id": REVOCATION_LIST, "type": "not a list" }, 42]);
    let results = open_json(&value)
        .expect("a bad list does not refuse the bundle")
        .verify(NOW, &VerificationPolicy::default());
    let reasons: Vec<_> = results.iter().map(|r| r.pending_reasons.clone()).collect();
    assert_eq!(
        reasons,
        vec![
            vec![VerificationPendingReason::StatusListUnavailable],
            vec![VerificationPendingReason::StatusListMissing],
        ],
        "a document under the named id is present but bad; one with no id names nothing"
    );
}

/// An optional field of the wrong shape is read as absent, so the bundle
/// still opens and its credentials still verify.
#[test]
fn a_wrong_shaped_optional_field_is_absent_never_an_error() {
    let m = Material::new();
    let id = "urn:uuid:bundle-credential-odd-fields";
    let credential = m.credential(id, vec![Material::entry("revocation", REVOCATION_LIST, 1)]);
    let list = m.list(REVOCATION_LIST, &["revocation"], &[], REVOCATION_SIGNED);
    let decide = |value: &serde_json::Value| {
        let results = open_json(value)
            .expect("a wrong-shaped optional field does not refuse the bundle")
            .verify(NOW, &VerificationPolicy::default());
        (
            results[0].acceptance_decision,
            results[0].pending_reasons.clone(),
        )
    };

    let mut value = bundle_v2(std::slice::from_ref(&credential), &[list]);
    value["anchor_receipts"] = "not a list".into();
    value["coverage_statements"] = serde_json::json!({ "not": "a list" });
    assert_eq!(decide(&value), (AcceptanceDecision::Accept, vec![]));
    value["anchor_receipts"] = serde_json::json!([42]);
    value["coverage_statements"] = serde_json::json!([42]);
    assert_eq!(decide(&value), (AcceptanceDecision::Accept, vec![]));

    let mut value = bundle_v2(&[credential], &[]);
    value["status_list_credentials"] = "not a list".into();
    assert_eq!(
        decide(&value),
        (
            AcceptanceDecision::Pending,
            vec![VerificationPendingReason::StatusListMissing]
        )
    );
}

/// Copies are ordered by the instants their `validFrom` names, not by the
/// text: an offset time can sort before a `Z` time it follows.
#[test]
fn copies_are_ordered_by_instant_not_by_text() {
    let m = Material::new();
    let id = "urn:uuid:bundle-credential-offset-times";
    // 23:00 at -02:00 the day before is 01:00Z, after the revoked copy's 00:00Z,
    // though its text sorts first.
    let later_clear = "2026-05-19T23:00:00-02:00";
    let value = bundle_v2(
        &[m.credential(id, vec![Material::entry("revocation", REVOCATION_LIST, 4)])],
        &[
            m.list(REVOCATION_LIST, &["revocation"], &[4], REVOCATION_SIGNED),
            m.list(REVOCATION_LIST, &["revocation"], &[], later_clear),
        ],
    );
    let results = open_json(&value)
        .expect("opens")
        .verify(NOW, &VerificationPolicy::default());
    assert_eq!(
        Expected::of(&results[0]),
        expected(
            id,
            AcceptanceDecision::Accept,
            vec![],
            false,
            Some(later_clear)
        )
    );

    // The status is as current as the earliest list read, by instant: 01:00
    // at +05:00 is 20:00Z the day before, earlier than the revocation list.
    let id = "urn:uuid:bundle-credential-earliest-offset";
    let suspension_signed = "2026-05-20T01:00:00+05:00";
    let value = bundle_v2(
        &[m.credential(
            id,
            vec![
                Material::entry("revocation", REVOCATION_LIST, 3),
                Material::entry("suspension", SUSPENSION_LIST, 3),
            ],
        )],
        &[
            m.list(REVOCATION_LIST, &["revocation"], &[], REVOCATION_SIGNED),
            m.list(SUSPENSION_LIST, &["suspension"], &[], suspension_signed),
        ],
    );
    let results = open_json(&value)
        .expect("opens")
        .verify(NOW, &VerificationPolicy::default());
    assert_eq!(
        results[0].status_valid_from.as_deref(),
        Some(suspension_signed)
    );
}

/// A list whose `validFrom` is not a time cannot be ordered against another
/// copy, so it does not count.
#[test]
fn a_list_whose_valid_from_is_not_a_time_does_not_count() {
    let m = Material::new();
    let id = "urn:uuid:bundle-credential-undated-list";
    let value = bundle_v2(
        &[m.credential(id, vec![Material::entry("revocation", REVOCATION_LIST, 1)])],
        &[m.list(REVOCATION_LIST, &["revocation"], &[], "yesterday")],
    );
    let results = open_json(&value)
        .expect("opens")
        .verify(NOW, &VerificationPolicy::default());
    assert_eq!(
        results[0].pending_reasons,
        vec![VerificationPendingReason::StatusListUnavailable]
    );
}

/// The files on disk are byte for byte what the generator writes, so a hand
/// edit to a vector cannot drift from the cases stated above.
#[test]
fn the_files_are_the_generated_vectors() {
    if std::env::var("ALEXANDRIA_REGENERATE_VECTORS").is_ok() {
        return;
    }
    for (name, v) in build_all() {
        let path = vectors_dir().join(format!("{name}.json"));
        let on_disk = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}. Regenerate the vectors", path.display()));
        let generated = serde_json::to_string_pretty(&v).expect("serialise vector") + "\n";
        assert!(
            on_disk == generated,
            "{name} differs from what the generator writes; regenerate the vectors"
        );
    }
}

// ---------------------------------------------------------------------------
// Each issuer's document once
// ---------------------------------------------------------------------------

/// A bundle carries its issuer's long-form document once, however many
/// credentials and lists that issuer signed, and opening it gives back the
/// exact credential the issuer signed.
#[test]
fn each_issuers_document_travels_once_and_opens_as_signed() {
    let m = Material::new();
    let id = "urn:uuid:bundle-credential-document-once";
    let credential = m.credential(
        id,
        vec![
            Material::entry("revocation", REVOCATION_LIST, 2),
            Material::entry("suspension", SUSPENSION_LIST, 2),
        ],
    );
    let document = credential
        .issuer_did_document
        .clone()
        .expect("signing attaches the issuer's document");
    let value = bundle_v2(
        std::slice::from_ref(&credential),
        &[
            m.list(REVOCATION_LIST, &["revocation"], &[], REVOCATION_SIGNED),
            m.list(SUSPENSION_LIST, &["suspension"], &[], SUSPENSION_SIGNED),
        ],
    );

    let text = serde_json::to_string(&value).expect("bundle text");
    assert_eq!(text.matches(document.as_str()).count(), 1);
    assert_eq!(value["did_documents"], serde_json::json!([document]));
    assert_eq!(
        value["credentials"][0]["issuerDidDocument"],
        m.issuer.as_str()
    );
    for list in value["status_list_credentials"].as_array().expect("lists") {
        assert_eq!(list["issuerDidDocument"], m.issuer.as_str());
    }

    let opened = open_json(&value).expect("opens");
    assert_eq!(
        serde_json::to_value(&opened.credentials[0]).expect("credential"),
        serde_json::to_value(&credential).expect("credential"),
    );
    let results = opened.verify(NOW, &VerificationPolicy::default());
    assert_eq!(results[0].acceptance_decision, AcceptanceDecision::Accept);
    assert_eq!(
        results[0].status_valid_from.as_deref(),
        Some(SUSPENSION_SIGNED)
    );
}

/// Only a credential's own issuer DID refers to a carried document: one
/// naming another DID is not looked up, and the credential is refused.
#[test]
fn a_reference_to_another_dids_document_is_not_followed() {
    let m = Material::new();
    let id = "urn:uuid:bundle-credential-other-reference";
    let other = HybridSigningKey::from_ed25519_derived(key("vector-other-issuer"));
    let mut value = bundle_v2(&[m.credential(id, Vec::new())], &[]);
    value["credentials"][0]["issuerDidDocument"] = other.short_did().as_str().into();
    value["did_documents"]
        .as_array_mut()
        .expect("documents")
        .push(other.long_did().as_str().into());

    let results = open_json(&value)
        .expect("opens")
        .verify(NOW, &VerificationPolicy::default());
    assert_eq!(results[0].acceptance_decision, AcceptanceDecision::Reject);
}
