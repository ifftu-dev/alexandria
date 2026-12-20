//! Survivability: credential bundle export and offline verification
//! (§20.4).
//!
//! The export bundle is a single JSON document carrying everything a
//! third-party verifier needs to re-check the credentials without any
//! Alexandria infrastructure: the signed VCs themselves and the issuer's
//! signed list document for each revocation and suspension list they name.
//! Each issuer's long-form `did:peer:4` document travels once, in
//! `did_documents`; what the issuer signed refers to it by short DID.
//!
//! Opening a bundle is the verification library's job
//! ([`alexandria_verify::bundle`]): it counts a list for a credential only
//! when that credential's issuer signed it, so a list the presenter wrote
//! leaves the credential pending rather than accepted.
//!
//! Determinism comes from JCS canonicalization — same inputs and time ⇒
//! byte-identical bundle, which is what the survivability tests assert
//! and what archival storage relies on for content-addressing.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension};

use super::{store, CredentialError, Issuer};
use crate::domain::credential_trust::CredentialTrustView;
use crate::domain::vc::{VerifiableCredential, VerificationPendingReason, VerificationResult};

pub use alexandria_verify::bundle::{CredentialBundle, FORMAT_VERSION};

/// "Export all": [`export`] of every credential this device holds.
pub fn export_all(
    conn: &Connection,
    signer: &Issuer,
    now: &str,
) -> Result<String, CredentialError> {
    export(conn, &all_credential_ids(conn)?, signer, now)
}

/// Every credential this device holds, in id order.
fn all_credential_ids(conn: &Connection) -> Result<Vec<String>, CredentialError> {
    let mut stmt = conn.prepare("SELECT id FROM credentials ORDER BY id")?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

/// Build a JCS-canonical bundle of the credentials `credential_ids` names.
///
/// It carries the signed list document of every status list those
/// credentials name and this device holds. A list `signer` issues here is
/// signed again as of `now`, so the copy carries the export date; any other
/// list goes as the document its issuer signed, kept verbatim when it
/// arrived. A list held without its document, or not held at all, is left
/// out, never synthesised: a verifier then reports the credential pending.
pub fn export(
    conn: &Connection,
    credential_ids: &[String],
    signer: &Issuer,
    now: &str,
) -> Result<String, CredentialError> {
    // In id order, each once, so the caller's ordering doesn't leak in.
    let ids: BTreeSet<&str> = credential_ids.iter().map(String::as_str).collect();
    let mut credentials: Vec<VerifiableCredential> = Vec::with_capacity(ids.len());
    for id in ids {
        let json: String = conn
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| CredentialError::NotFound(id.to_string()))?;
        credentials.push(serde_json::from_str(&json)?);
    }
    // Each credential's best receipt: this node's own, else a verified one.
    let mut anchor_receipts = Vec::new();
    for credential in &credentials {
        if let Some(receipt) = crate::cardano::anchor_queue::receipt_for(conn, credential)
            .map_err(CredentialError::AnchorReceipt)?
        {
            anchor_receipts.push(receipt);
        }
    }

    let named: BTreeSet<&str> = credentials
        .iter()
        .flat_map(VerifiableCredential::status_entries)
        .map(|entry| entry.status_list_credential.as_str())
        .collect();
    let mut status_list_credentials = Vec::with_capacity(named.len());
    for list_id in named {
        if let Some(document) = list_document(conn, list_id, signer, now)? {
            status_list_credentials.push(document);
        }
    }

    // Each named statement once, in digest order; a digest this build does
    // not carry (another statement version) is left to the verifier.
    let digests: BTreeSet<&str> = credentials
        .iter()
        .filter_map(|c| c.integrity.as_ref()?.coverage_statement_digest.as_deref())
        .collect();
    let coverage_statements = digests
        .into_iter()
        .filter_map(crate::sentinel::scoring::resolve_coverage_statement)
        .collect();

    // The long-form did:peer:4 document of an issuer whose credential or list
    // carries none, from this device's registry, so the bundle verifies
    // offline without one. Documents attached to what is carried are moved
    // into `did_documents` below.
    let mut did_documents: BTreeSet<String> = BTreeSet::new();
    for vc in credentials.iter().chain(status_list_credentials.iter()) {
        if vc.issuer_did_document.is_some() {
            continue;
        }
        if alexandria_verify::did::is_long_peer_did_4(vc.issuer.id().as_str()) {
            did_documents.insert(vc.issuer.id().as_str().to_string());
        } else if let Ok(Some(doc)) = crate::crypto::did::did_document(conn, vc.issuer.id()) {
            did_documents.insert(doc);
        }
    }

    let mut bundle = CredentialBundle {
        format_version: FORMAT_VERSION.into(),
        credentials,
        status_list_credentials,
        anchor_receipts,
        coverage_statements,
        did_documents: did_documents.into_iter().collect(),
    };
    // Each issuer's document once: what is carried refers to it.
    bundle.carry_documents_once();
    serde_json_canonicalizer::to_string(&bundle).map_err(CredentialError::Canonicalize)
}

/// The signed document of `list_id` to export, if this device has one: its
/// own list signed for the export
/// ([`super::status_list::export_document`]), else the document its issuer
/// signed, kept verbatim when it arrived.
fn list_document(
    conn: &Connection,
    list_id: &str,
    signer: &Issuer,
    now: &str,
) -> Result<Option<VerifiableCredential>, CredentialError> {
    if let Some(document) = super::status_list::export_document(conn, signer, list_id, now)? {
        return Ok(Some(document));
    }
    let kept: Option<String> = conn
        .query_row(
            "SELECT document FROM credential_status_lists \
             WHERE list_id = ?1 AND document IS NOT NULL",
            [list_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(kept
        .map(|document| serde_json::from_str(&document))
        .transpose()?)
}

fn bounded_credentials(
    entries: &[serde_json::Value],
) -> Result<Vec<VerifiableCredential>, CredentialError> {
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            store::credential_entry(entry).map_err(|source| CredentialError::CredentialEntry {
                index: Some(index),
                source,
            })
        })
        .collect()
}

/// Open a parsed payload as a §20.4 bundle through the verification library,
/// which counts a status list for a credential only when that credential's
/// issuer signed it. `None` means the payload is not a bundle; an unsupported
/// format version, a malformed bundle or an over-limit credential entry is an
/// error.
pub(super) fn open_bundle(
    value: &serde_json::Value,
) -> Result<Option<alexandria_verify::bundle::OpenedBundle>, CredentialError> {
    use alexandria_verify::bundle::{open_value, BundleError};
    match open_value(value) {
        Ok(opened) => Ok(Some(opened)),
        Err(BundleError::NotABundle) => Ok(None),
        Err(BundleError::UnsupportedVersion(version)) => {
            Err(CredentialError::UnsupportedBundleVersion(version))
        }
        Err(BundleError::Credential { index, source }) => Err(CredentialError::CredentialEntry {
            index: Some(index),
            source,
        }),
        Err(BundleError::Json(source)) => Err(CredentialError::InvalidPayload(source)),
        Err(BundleError::Malformed(reason)) => Err(CredentialError::MalformedBundle(reason)),
    }
}

/// What a piece of JSON handed to the offline verifier turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OfflineSource {
    /// A §20.4 survivability bundle, carrying its own keys and status lists.
    Bundle,
    /// One bare credential.
    Credential,
    /// A JSON array of bare credentials.
    Credentials,
}

/// Outcome of verifying whatever was handed in.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineVerification {
    pub source: OfflineSource,
    pub total: u32,
    pub accepted: u32,
    /// Per-credential detail, so a rejection can say which check failed
    /// instead of only that the count came up short.
    pub results: Vec<VerificationResult>,
    /// True when verification had no revocation context: a bare credential
    /// carries no status list, so "not revoked" means "not known to be
    /// revoked". A bundle carries its own lists, so this is false for one,
    /// but it is still not conclusive: a credential whose list is absent or
    /// does not count is pending, and a signed list proves the status only
    /// as of its `validFrom` (each result's `status_valid_from`).
    pub revocation_unknown: bool,
    /// What the bundle view states about each credential, in the order of
    /// `results`: provenance, suspension and coverage statement
    /// ([`super::trust::trust_view`]). Offline there is no completion
    /// endorsement evidence and no organisation descriptor, so an
    /// organisation-named issuer reads as not checked.
    pub trust: Vec<CredentialTrustView>,
}

/// Why a credential was rejected, in terms a reader can act on.
///
/// Order matters. When the issuer cannot be resolved, `verify_credential`
/// returns before the signature is ever checked, so `valid_signature` is false
/// because nothing was verified — not because a signature failed. Listing both
/// would report two independent failures where only one thing happened, and
/// would send the reader looking at the signature when the problem is the DID.
pub fn rejection_reasons(result: &VerificationResult) -> Vec<&'static str> {
    if result.acceptance_decision == crate::domain::vc::AcceptanceDecision::Pending {
        return result
            .pending_reasons
            .iter()
            .map(|reason| match reason {
                VerificationPendingReason::IssuerKeyMissing => "issuer key is missing",
                VerificationPendingReason::IssuerKeyUnavailable => {
                    "issuer key lookup is unavailable"
                }
                VerificationPendingReason::StatusListMissing => "status list is missing",
                VerificationPendingReason::StatusListUnavailable => {
                    "status list lookup is unavailable"
                }
                VerificationPendingReason::SuspensionListMissing => "suspension list is missing",
                VerificationPendingReason::SuspensionListUnavailable => {
                    "suspension list lookup is unavailable"
                }
                VerificationPendingReason::SupersessionStateUnavailable => {
                    "supersession lookup is unavailable"
                }
                VerificationPendingReason::IntegrityAnchorUnavailable => {
                    "integrity anchor lookup is unavailable"
                }
            })
            .collect();
    }
    if !result.missing_required_suites.is_empty() {
        return vec!["credential is missing a required signature suite"];
    }
    if !result.issuer_resolved {
        return vec!["issuer DID could not be resolved — signature not checked"];
    }

    let mut reasons = Vec::new();
    if !result.valid_signature {
        reasons.push("signature does not match the issuer key");
    }
    if !result.subject_bound {
        reasons.push("subject is not a DID");
    }
    if result.expired {
        reasons.push("expired");
    }
    if result.revoked {
        reasons.push("revoked");
    }
    if !result.status_valid {
        reasons.push("invalid status reference");
    }
    if result.suspended {
        reasons.push("suspended");
    }
    if result.superseded {
        reasons.push("superseded");
    }
    if result.coverage_statement_mismatch {
        reasons.push("coverage statement does not match the integrity assertion");
    }
    if let alexandria_verify::attestation::AttestationOutcome::Invalid { reason } =
        result.attestation
    {
        reasons.push(invalid_attestation_reason(reason));
    }
    reasons
}

/// The rejection line for invalid attestation evidence, carrying the
/// library's stable reason code so a reader can look it up.
fn invalid_attestation_reason(
    reason: alexandria_verify::attestation::InvalidReason,
) -> &'static str {
    use alexandria_verify::attestation::InvalidReason as R;
    macro_rules! line {
        ($code:literal) => {
            concat!("device attestation evidence is invalid (", $code, ")")
        };
    }
    let line = match reason {
        R::MalformedEvidence => line!("malformed_evidence"),
        R::DuplicateEvidence => line!("duplicate_evidence"),
        R::MissingIntegrityAssertion => line!("missing_integrity_assertion"),
        R::UntrustedChain => line!("untrusted_chain"),
        R::WrongNonce => line!("wrong_nonce"),
        R::WrongAppId => line!("wrong_app_id"),
        R::KeyMismatch => line!("key_mismatch"),
        R::Counter => line!("counter"),
        R::EnvironmentNotAccepted => line!("environment_not_accepted"),
        R::InvalidSignature => line!("invalid_signature"),
        R::DeviceIntegrity => line!("device_integrity"),
        R::BindingMismatch => line!("binding_mismatch"),
        R::CompanionMismatch => line!("companion_mismatch"),
    };
    debug_assert!(line.contains(reason.as_str()));
    line
}

/// This build's attestation trust inputs, so offline verification checks a
/// credential's device evidence exactly as the app does everywhere else.
pub(super) fn attestation_trust() -> &'static alexandria_verify::attestation::AttestationTrust {
    crate::sentinel::attestation::profile_trust_inputs()
}

/// The network the embedded profile names, for trust classification.
pub(super) fn network_id() -> String {
    crate::network_profile::embedded_preprod()
        .map(|profile| profile.network_id.clone())
        .unwrap_or_default()
}

/// Verify a bundle, a single credential, or an array of credentials.
///
/// Callers should not have to know which shape they were sent. A bare
/// credential still verifies meaningfully offline — the signature checks
/// against the issuer's `did:key`, which embeds the public key, and expiry and
/// subject binding are properties of the document — so refusing it merely
/// because it is not wrapped in a bundle would be an artificial limitation.
///
/// What a bare credential cannot tell you is revocation, suspension, or
/// supersession: those are facts held elsewhere. [`NullStore`] reports them as
/// "not known", and `revocation_unknown` says so rather than letting a caller
/// read the result as a clean bill of health.
pub fn verify_offline(json: &str, now: &str) -> Result<OfflineVerification, CredentialError> {
    use crate::domain::vc::{
        verify, AcceptanceDecision, NullStore, VerificationPolicy, VerificationStore,
    };

    let policy = VerificationPolicy::default();
    let network_id = network_id();
    let view = |store: &dyn VerificationStore, vc: &VerifiableCredential| {
        super::trust::trust_view(store, attestation_trust(), vc, now, &network_id, None, None)
    };
    let tally = |results: Vec<VerificationResult>,
                 trust: Vec<CredentialTrustView>,
                 source,
                 revocation_unknown| {
        let total = results.len() as u32;
        let accepted = results
            .iter()
            .filter(|r| r.acceptance_decision == AcceptanceDecision::Accept)
            .count() as u32;
        OfflineVerification {
            source,
            total,
            accepted,
            results,
            revocation_unknown,
            trust,
        }
    };

    // Structural limits, duplicate keys and unsafe numbers are checked once,
    // before any shape is tried.
    let value = store::parse_credential_payload(json)?;

    // A bundle is the most specific shape, so it is tried first: it has a
    // `format_version` that neither of the others carries.
    if let Some(opened) = open_bundle(&value)? {
        let results = opened.verify_with_attestation(now, &policy, attestation_trust());
        let trust = opened
            .credentials
            .iter()
            .map(|vc| view(&opened.store, vc))
            .collect();
        return Ok(tally(results, trust, OfflineSource::Bundle, false));
    }

    if serde_json::from_value::<VerifiableCredential>(value.clone()).is_ok() {
        let vc =
            store::credential_entry(&value).map_err(|source| CredentialError::CredentialEntry {
                index: None,
                source,
            })?;
        let results = vec![verify::verify_credential_with_attestation(
            &NullStore,
            &vc,
            now,
            &policy,
            attestation_trust(),
        )];
        let trust = vec![view(&NullStore, &vc)];
        return Ok(tally(results, trust, OfflineSource::Credential, true));
    }

    if let Some(entries) = value
        .as_array()
        .filter(|_| serde_json::from_value::<Vec<VerifiableCredential>>(value.clone()).is_ok())
    {
        let list = bounded_credentials(entries)?;
        let results = list
            .iter()
            .map(|vc| {
                verify::verify_credential_with_attestation(
                    &NullStore,
                    vc,
                    now,
                    &policy,
                    attestation_trust(),
                )
            })
            .collect();
        let trust = list.iter().map(|vc| view(&NullStore, vc)).collect();
        return Ok(tally(results, trust, OfflineSource::Credentials, true));
    }

    // Say what was expected rather than echoing whichever parse failed last —
    // the bundle error ("missing field `format_version`") is confusing when
    // the caller handed over a perfectly good credential.
    Err(CredentialError::Unrecognised)
}

/// Verify a §20.4 bundle, and only a bundle, returning `(accepted, total)`.
pub fn verify_bundle_offline(
    bundle_json: &str,
    verification_time: &str,
) -> Result<(u32, u32), CredentialError> {
    use crate::domain::vc::{AcceptanceDecision, VerificationPolicy};

    let value = store::parse_credential_payload(bundle_json)?;
    let opened = open_bundle(&value)?.ok_or(CredentialError::NotABundle)?;
    let results = opened.verify_with_attestation(
        verification_time,
        &VerificationPolicy::default(),
        attestation_trust(),
    );
    let accepted = results
        .iter()
        .filter(|r| r.acceptance_decision == AcceptanceDecision::Accept)
        .count() as u32;
    Ok((accepted, results.len() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fixtures::{gossip_to, holder_of, sample_request, setup, NOW};
    use crate::credentials::{self, lifecycle, CredentialError};
    use crate::domain::vc::AcceptanceDecision;
    use alexandria_verify::json::UntrustedJsonError;

    /// The spec's round trip: an issuer revokes, the signed list reaches a
    /// holder by gossip, the holder exports, and the export opens as
    /// rejected with the date the issuer signed the revocation.
    #[test]
    fn a_revocation_gossiped_to_a_holder_travels_in_the_holders_export() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let holder = holder_of(&db, &key, &vc);
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        let revoked_at = "2026-04-13T00:05:00Z";
        for document in
            crate::credentials::status_list::sign_changed(db.conn(), &key, revoked_at).unwrap()
        {
            gossip_to(&holder, &document);
        }

        let holder_key = Issuer::from_key(crate::credentials::fixtures::test_key("holder"));
        let json = export_all(holder.conn(), &holder_key, NOW).unwrap();
        let report = verify_offline(&json, NOW).unwrap();
        assert_eq!((report.accepted, report.total), (0, 1));
        assert!(report.results[0].revoked);
        assert_eq!(
            report.results[0].acceptance_decision,
            AcceptanceDecision::Reject
        );
        // The earlier of the two lists read: the suspension list, signed
        // when the credential was issued.
        assert_eq!(
            report.results[0].status_valid_from.as_deref(),
            Some("2026-04-13T00:00:00Z")
        );
    }

    /// The `validFrom` of the exported document of `list_id`.
    fn exported_valid_from(json: &str, list_id: &str) -> String {
        let bundle: CredentialBundle = serde_json::from_str(json).unwrap();
        bundle
            .status_list_credentials
            .into_iter()
            .find(|list| list.id.as_deref() == Some(list_id))
            .unwrap()
            .valid_from
    }

    /// A revocation exported in the same second its list was last signed is
    /// dated after that signing, so a verifier holding both copies takes the
    /// revoked one.
    #[test]
    fn an_export_signs_a_changed_list_after_its_last_signing() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        crate::credentials::status_list::sign_changed(db.conn(), &key, NOW).unwrap();
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();

        let json = export_all(db.conn(), &key, NOW).unwrap();
        let list_id = &vc
            .status_entry("revocation")
            .unwrap()
            .status_list_credential;
        assert_eq!(exported_valid_from(&json, list_id), "2026-04-13T00:00:01Z");
    }

    /// The export's signing becomes the stored copy, so the next signing of
    /// the list is dated after the exported one.
    #[test]
    fn a_signing_after_an_export_is_dated_after_the_exported_copy() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        crate::credentials::status_list::sign_changed(db.conn(), &key, NOW).unwrap();
        let later = "2026-04-13T00:05:00Z";
        export_all(db.conn(), &key, later).unwrap();

        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", later).unwrap();
        let signed = crate::credentials::status_list::sign_changed(db.conn(), &key, later).unwrap();
        assert_eq!(signed.len(), 1);
        assert_eq!(signed[0].valid_from, "2026-04-13T00:05:01Z");
    }

    /// A holder that never received a credential's lists exports it
    /// without them, and a verifier reports it pending, not accepted.
    #[test]
    fn a_list_the_device_does_not_hold_is_left_out() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let holder = holder_of(&db, &key, &vc);
        holder
            .conn()
            .execute("DELETE FROM credential_status_lists", [])
            .unwrap();

        let holder_key = Issuer::from_key(crate::credentials::fixtures::test_key("holder"));
        let json = export_all(holder.conn(), &holder_key, NOW).unwrap();
        let bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        assert!(bundle.status_list_credentials.is_empty());
        let report = verify_offline(&json, NOW).unwrap();
        assert_eq!(
            report.results[0].pending_reasons,
            vec![
                VerificationPendingReason::StatusListMissing,
                VerificationPendingReason::SuspensionListMissing
            ]
        );
    }

    /// An export carries the credentials it was handed and the lists they
    /// name, and nothing else; a credential the device does not hold is an
    /// error, not a silent omission.
    #[test]
    fn an_export_of_some_credentials_carries_only_them_and_their_lists() {
        let (db, key, _, subject) = setup();
        let mine =
            credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        let other = Issuer::from_key(crate::credentials::fixtures::test_key("other issuer"));
        credentials::issue(db.conn(), &other, &sample_request(subject), NOW).unwrap();
        let id = mine.id.clone().unwrap();

        let json = export(db.conn(), std::slice::from_ref(&id), &key, NOW).unwrap();
        let bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(bundle.format_version, FORMAT_VERSION);
        assert_eq!(bundle.credentials.len(), 1);
        assert_eq!(bundle.credentials[0].id.as_deref(), Some(id.as_str()));
        let mut carried: Vec<_> = bundle
            .status_list_credentials
            .iter()
            .map(|list| list.id.clone().unwrap())
            .collect();
        carried.sort();
        let mut named: Vec<_> = mine
            .status_entries()
            .iter()
            .map(|entry| entry.status_list_credential.clone())
            .collect();
        named.sort();
        assert_eq!(carried, named);
        assert_eq!(verify_bundle_offline(&json, NOW).unwrap(), (1, 1));

        let error = export(db.conn(), &["urn:uuid:not-held".into()], &key, NOW).unwrap_err();
        assert!(matches!(error, CredentialError::NotFound(_)), "{error:?}");
    }

    /// The defect this format change closes: a format 1.0 bundle whose
    /// unsigned row clears a revoked credential's bit. The row is the
    /// presenter's word, so the credential is pending, never accepted.
    #[test]
    fn an_old_bundle_whose_unsigned_row_clears_a_revocation_is_pending() {
        use base64::Engine;
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        let cleared = base64::engine::general_purpose::STANDARD.encode(vec![
            0u8;
            alexandria_verify::vc::status::MIN_BITS
                / 8
        ]);
        let row = |purpose: &str| {
            serde_json::json!({
                "list_id": vc.status_entry(purpose).unwrap().status_list_credential,
                "issuer_did": issuer.as_str(),
                "version": 9,
                "status_purpose": purpose,
                "bits_b64": cleared,
                "bit_length": alexandria_verify::vc::status::MIN_BITS,
            })
        };
        let forged = serde_json::json!({
            "format_version": "alexandria-credential-bundle/1.0",
            "credentials": [vc],
            "status_lists": [row("revocation"), row("suspension")],
        });

        let report = verify_offline(&forged.to_string(), NOW).unwrap();
        assert_eq!(report.source, OfflineSource::Bundle);
        assert_eq!((report.accepted, report.total), (0, 1));
        assert_eq!(
            report.results[0].acceptance_decision,
            AcceptanceDecision::Pending
        );
        assert_eq!(
            report.results[0].pending_reasons,
            vec![
                VerificationPendingReason::StatusListMissing,
                VerificationPendingReason::SuspensionListMissing
            ]
        );
    }

    // ---- Shape-agnostic offline verification ---------------------------

    #[test]
    fn verify_offline_marks_a_status_bearing_bare_credential_pending() {
        // Reported as a bug: pasting a single credential into offline verify
        // failed with "missing field `format_version`", because only the
        // bundle shape was accepted. A credential signed by a `did:key` issuer
        // is verifiable on its own — the DID embeds the public key.
        let (db, issuer_key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();

        let json = serde_json::to_string(&vc).unwrap();
        let report = verify_offline(&json, NOW).unwrap();

        assert_eq!(report.source, OfflineSource::Credential);
        assert_eq!((report.accepted, report.total), (0, 1));
        assert!(report.results[0].valid_signature);
        assert!(report.results[0].issuer_resolved, "did:key self-resolution");
        assert_eq!(
            report.results[0].acceptance_decision,
            AcceptanceDecision::Pending
        );
        assert_eq!(
            report.results[0].pending_reasons,
            vec![
                VerificationPendingReason::StatusListMissing,
                VerificationPendingReason::SuspensionListMissing
            ]
        );
        // A bare credential carries no status list, so this must not read as
        // a clean bill of health.
        assert!(report.revocation_unknown);
    }

    #[test]
    fn credential_payloads_are_bounded_before_verification() {
        let (db, issuer_key, _, subject) = setup();
        credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();
        let bundle = export_all(db.conn(), &issuer_key, NOW).unwrap();

        let max = store::CREDENTIAL_PAYLOAD_JSON_LIMITS.max_bytes;
        let mut exact = bundle.clone();
        exact.push_str(&" ".repeat(max - bundle.len()));
        assert_eq!(verify_bundle_offline(&exact, NOW).unwrap(), (1, 1));
        exact.push(' ');
        let error = verify_bundle_offline(&exact, NOW).unwrap_err();
        assert!(
            matches!(
                error,
                CredentialError::InvalidPayload(UntrustedJsonError::TooLarge { max: limit }) if limit == max
            ),
            "{error:?}"
        );

        let duplicated = format!("{{\"format_version\":\"forged\",{}", &bundle[1..]);
        let error = verify_offline(&duplicated, NOW).unwrap_err();
        assert!(
            matches!(
                &error,
                CredentialError::InvalidPayload(UntrustedJsonError::DuplicateKey(key)) if key == "format_version"
            ),
            "{error:?}"
        );

        // The bundle fits, but one credential in it exceeds what a direct
        // import of that credential would accept.
        let mut value: serde_json::Value = serde_json::from_str(&bundle).unwrap();
        value["credentials"][0]["credentialSubject"]["note"] = serde_json::Value::String(
            "a".repeat(alexandria_verify::vc::CREDENTIAL_JSON_LIMITS.max_string_bytes + 1),
        );
        let error = verify_offline(&value.to_string(), NOW).unwrap_err();
        assert!(
            matches!(
                error,
                CredentialError::CredentialEntry {
                    index: Some(0),
                    source: UntrustedJsonError::StringTooLong { .. }
                }
            ),
            "{error:?}"
        );
        assert!(error.to_string().starts_with("credential 0: "), "{error}");
    }

    #[test]
    fn verify_offline_still_accepts_a_bundle_and_knows_the_difference() {
        let (db, issuer_key, _, subject) = setup();
        credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();
        let bundle = export_all(db.conn(), &issuer_key, NOW).unwrap();

        let report = verify_offline(&bundle, NOW).unwrap();
        assert_eq!(report.source, OfflineSource::Bundle);
        assert_eq!((report.accepted, report.total), (1, 1));
        // A bundle carries its own status lists, so revocation is conclusive.
        assert!(!report.revocation_unknown);
    }

    #[test]
    fn verify_offline_marks_status_bearing_credential_arrays_pending() {
        let (db, issuer_key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();

        let json = serde_json::to_string(&vec![vc.clone(), vc]).unwrap();
        let report = verify_offline(&json, NOW).unwrap();
        assert_eq!(report.source, OfflineSource::Credentials);
        assert_eq!((report.accepted, report.total), (0, 2));
        assert!(report
            .results
            .iter()
            .all(|result| result.acceptance_decision == AcceptanceDecision::Pending));
    }

    #[test]
    fn verify_offline_detects_a_tampered_credential() {
        // The point of the whole exercise: a modified claim must fail the
        // signature check rather than being waved through.
        let (db, issuer_key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();

        let mut doc: serde_json::Value = serde_json::to_value(&vc).unwrap();
        doc["credentialSubject"]["level"] = serde_json::json!(99);
        let report = verify_offline(&doc.to_string(), NOW).unwrap();

        assert_eq!(report.accepted, 0, "a tampered credential must not verify");
        assert!(!report.results[0].valid_signature);
    }

    #[test]
    fn verify_offline_explains_unrecognised_json() {
        // The old message leaked the bundle parser's complaint about
        // `format_version`, which made no sense to someone holding a
        // credential.
        let err = verify_offline(r#"{"hello":"world"}"#, NOW).unwrap_err();
        assert!(matches!(err, CredentialError::Unrecognised), "{err:?}");
        assert_eq!(
            err.to_string(),
            "not recognised as a credential, a list of credentials, or a §20.4 bundle"
        );
    }

    #[test]
    fn an_unresolvable_issuer_is_not_reported_as_a_bad_signature() {
        // Seed/demo credentials carry a placeholder issuer DID and a
        // placeholder JWS. verify_credential returns before checking the
        // signature, so saying "bad signature" would describe a check that
        // never ran and point the reader at the wrong field.
        let placeholder = r#"{
            "@context":["https://www.w3.org/ns/credentials/v2"],
            "id":"urn:uuid:demo",
            "type":["VerifiableCredential","AssessmentCredential"],
            "issuer":"did:key:z6MkSeedAuthor5CivicsInstructorXXXXXXXXXXXXXXX",
            "validFrom":"2026-04-08T11:15:00Z",
            "credentialSubject":{"id":"did:key:z6MkDemoLearnerPlaceholderXXXXXXXXXXXXXXXXXXXX"},
            "proof":[
                {"type": "DataIntegrityProof", "cryptosuite": "eddsa-jcs-2022","created":"2026-04-08T11:15:00Z",
                 "verificationMethod":"did:key:z6MkSeedAuthor5CivicsInstructorXXXXXXXXXXXXXXX#key-1",
                 "proofPurpose":"assertionMethod","proofValue": "zseed..signature"},
                {"type": "DataIntegrityProof", "cryptosuite": "mldsa65-jcs-2024","created":"2026-04-08T11:15:00Z",
                 "verificationMethod":"did:key:z6MkSeedAuthor5CivicsInstructorXXXXXXXXXXXXXXX#ukSRplaceholder",
                 "proofPurpose":"assertionMethod","proofValue": "useed..signature"}
            ]
        }"#;

        let report = verify_offline(placeholder, NOW).unwrap();
        assert_eq!(
            report.accepted, 0,
            "a placeholder credential must not verify"
        );

        let reasons = rejection_reasons(&report.results[0]);
        assert_eq!(
            reasons.len(),
            1,
            "one failure happened, not two: {reasons:?}"
        );
        assert!(reasons[0].contains("issuer DID"), "got: {reasons:?}");
        assert!(
            !reasons
                .iter()
                .any(|r| r.contains("signature does not match")),
            "the signature was never checked: {reasons:?}"
        );
    }

    /// Every check that rejects is named: a coverage statement the credential
    /// misnames, and attestation evidence that fails, with the reason code a
    /// reader can look up.
    #[test]
    fn rejections_name_a_mismatched_statement_and_invalid_attestation() {
        use alexandria_verify::attestation::{AttestationOutcome, InvalidReason};
        let (db, issuer_key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();
        let json = serde_json::to_string(&vc).unwrap();
        // A bare credential's lists travel without it, so its decision may
        // wait on them; the rejection reasons are read from a decided result.
        let mut accepted = verify_offline(&json, NOW).unwrap().results[0].clone();
        accepted.pending_reasons.clear();
        accepted.acceptance_decision = AcceptanceDecision::Accept;
        assert!(rejection_reasons(&accepted).is_empty());

        let mut mismatched = accepted.clone();
        mismatched.coverage_statement_mismatch = true;
        mismatched.acceptance_decision = AcceptanceDecision::Reject;
        assert_eq!(
            rejection_reasons(&mismatched),
            vec!["coverage statement does not match the integrity assertion"]
        );

        let mut forged = accepted;
        forged.attestation = AttestationOutcome::Invalid {
            reason: InvalidReason::BindingMismatch,
        };
        forged.acceptance_decision = AcceptanceDecision::Reject;
        assert_eq!(
            rejection_reasons(&forged),
            vec!["device attestation evidence is invalid (binding_mismatch)"]
        );
    }

    #[test]
    fn a_resolvable_issuer_with_a_broken_signature_says_so() {
        // The other side of the same coin: when the DID does resolve, a
        // signature failure is a real finding and must be named.
        let (db, issuer_key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &issuer_key, &sample_request(subject), NOW).unwrap();
        let mut doc: serde_json::Value = serde_json::to_value(&vc).unwrap();
        doc["credentialSubject"]["level"] = serde_json::json!(99);

        let report = verify_offline(&doc.to_string(), NOW).unwrap();
        let reasons = rejection_reasons(&report.results[0]);
        assert!(report.results[0].issuer_resolved);
        assert!(
            reasons
                .iter()
                .any(|r| r.contains("signature does not match")),
            "got: {reasons:?}"
        );
    }

    /// Writes `scripts/demo/fixtures/status-list-bundle.json`: a signed export
    /// whose list is URL-addressed, with one revoked and one active
    /// credential. The stdlib verifier's fetch test serves it over HTTP.
    ///
    ///   ALEXANDRIA_REGENERATE_FIXTURES=1 cargo test --lib status_list_fixture
    #[test]
    fn status_list_fixture_is_current() {
        use crate::settings::{registry::keys, SettingsStore};
        let (db, key, issuer, subject) = setup();
        SettingsStore::set(
            db.conn(),
            keys::CREDENTIAL_STATUS_HOST,
            "https://cloud.example".to_string(),
        )
        .unwrap();
        let first =
            credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::revoke(
            db.conn(),
            &issuer,
            first.id.as_deref().unwrap(),
            "fixture",
            NOW,
        )
        .unwrap();
        let bundle = export_all(db.conn(), &key, NOW).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&bundle).unwrap();
        value["origin"] = serde_json::Value::String("https://cloud.example".into());
        let pretty = serde_json::to_string_pretty(&value).unwrap() + "\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../scripts/demo/fixtures/status-list-bundle.json");
        if std::env::var("ALEXANDRIA_REGENERATE_FIXTURES").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &pretty).unwrap();
        }
        // The list credential is signed as of export time, so the file is not
        // byte-stable; what must hold is that the fixture on disk is a bundle
        // this code still produces and still verifies: the same credentials,
        // referencing a URL-addressed list that is signed by their issuer and
        // marks exactly the first one revoked.
        let on_disk = std::fs::read_to_string(&path).expect("fixture exists; regenerate it");
        let on_disk: CredentialBundle = serde_json::from_str(&on_disk).unwrap();
        let fresh: CredentialBundle = serde_json::from_value(value).unwrap();
        assert_eq!(
            on_disk.format_version, FORMAT_VERSION,
            "fixture is stale: ALEXANDRIA_REGENERATE_FIXTURES=1 cargo test --lib status_list_fixture"
        );
        assert_eq!(
            serde_json::to_value(&on_disk.credentials).unwrap(),
            serde_json::to_value(&fresh.credentials).unwrap(),
            "fixture is stale: ALEXANDRIA_REGENERATE_FIXTURES=1 cargo test --lib status_list_fixture"
        );
        // Each list refers to the issuer's one document in the bundle; with
        // that put back it is the document the issuer signed.
        let signed = |list: &VerifiableCredential| {
            assert_eq!(list.issuer_did_document.as_deref(), Some(issuer.as_str()));
            let mut list = list.clone();
            list.issuer_did_document = Some(on_disk.did_documents[0].clone());
            list
        };
        let list = &signed(&on_disk.status_list_credentials[0]);
        let list_id = list.id.clone().unwrap();
        assert_eq!(
            list_id,
            alexandria_verify::vc::status::list_url("https://cloud.example", &issuer, 1)
        );
        let bits = alexandria_verify::vc::status::verify_fetched_list(
            list,
            &list_id,
            &issuer,
            "revocation",
        )
        .unwrap();
        assert_eq!(alexandria_verify::vc::status::get_bit(&bits, 0), Some(true));
        assert_eq!(
            alexandria_verify::vc::status::get_bit(&bits, 1),
            Some(false)
        );
        let suspension = &signed(&on_disk.status_list_credentials[1]);
        let suspension_id = suspension.id.clone().unwrap();
        assert_eq!(
            suspension_id,
            alexandria_verify::vc::status::list_url("https://cloud.example", &issuer, 2)
        );
        alexandria_verify::vc::status::verify_fetched_list(
            suspension,
            &suspension_id,
            &issuer,
            "suspension",
        )
        .unwrap();
        for credential in &on_disk.credentials {
            let named = |purpose| {
                credential
                    .status_entry(purpose)
                    .map(|s| s.status_list_credential.as_str())
            };
            assert_eq!(named("revocation"), Some(list_id.as_str()));
            assert_eq!(named("suspension"), Some(suspension_id.as_str()));
        }
    }

    #[test]
    fn a_signed_export_carries_the_status_list_as_a_bitstring_credential() {
        // The bundle a learner exports must verify with nothing from this
        // node: the list it names is inside it, as a credential signed by
        // the list's issuer, and a revocation set here reads as revoked
        // from that document alone.
        let (db, key, issuer, subject) = setup();
        let vc =
            credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        // Both of the issuer's lists: revocation and suspension.
        assert_eq!(bundle.status_list_credentials.len(), 2);
        let list = &bundle.status_list_credentials[0];
        assert_eq!(
            list.id.as_deref(),
            vc.status_entry("revocation")
                .map(|s| s.status_list_credential.as_str())
        );
        assert!(list
            .type_
            .iter()
            .any(|t| t == "BitstringStatusListCredential"));
        assert_eq!(list.proof.len(), 2);
        assert_eq!(list.proof[0].cryptosuite, "eddsa-jcs-2022");
        assert_eq!(list.proof[1].cryptosuite, "mldsa65-jcs-2024");
        // The list refers to its issuer's one document in the bundle; with
        // that put back it is the document the issuer signed.
        assert_eq!(list.issuer_did_document.as_deref(), Some(issuer.as_str()));
        assert_eq!(bundle.did_documents.len(), 1);
        let mut signed = list.clone();
        signed.issuer_did_document = Some(bundle.did_documents[0].clone());
        let bits = alexandria_verify::vc::status::verify_status_list_credential(
            &signed,
            key.signing_keys().identity_keys(),
        )
        .unwrap();
        assert_eq!(bits.len() * 8, alexandria_verify::vc::status::MIN_BITS);
        // Signed again at export time: the copy carries the export date.
        assert_eq!(list.valid_from, NOW);
        assert!(!json.contains("\"status_lists\""), "no unsigned rows");

        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let (accepted, total) = verify_bundle_offline(&json, NOW).unwrap();
        assert_eq!(
            accepted, 0,
            "a revoked credential must not verify from the signed list"
        );
        assert_eq!(total, 1);
    }

    #[test]
    fn a_suspension_travels_in_the_signed_export_and_reads_from_the_list_alone() {
        // A receiver of the bundle has no issuer database: the suspension
        // reaches them as a bit in the signed suspension list.
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::suspend(
            db.conn(),
            &issuer,
            vc.id.as_deref().unwrap(),
            None,
            None,
            NOW,
        )
        .unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let mut bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        let report = verify_offline(&json, NOW).unwrap();
        assert!(report.results[0].suspended);
        assert!(!report.results[0].revoked);
        assert_eq!(report.accepted, 0);

        // Without the suspension list the receiver cannot say "not
        // suspended": the decision waits.
        let suspension_list = vc
            .status_entry("suspension")
            .unwrap()
            .status_list_credential
            .clone();
        bundle
            .status_list_credentials
            .retain(|list| list.id.as_deref() != Some(suspension_list.as_str()));
        let json = serde_json_canonicalizer::to_string(&bundle).unwrap();
        let report = verify_offline(&json, NOW).unwrap();
        assert_eq!(
            report.results[0].pending_reasons,
            vec![VerificationPendingReason::SuspensionListMissing]
        );
        assert_eq!(
            rejection_reasons(&report.results[0]),
            vec!["suspension list is missing"]
        );
    }

    #[test]
    fn the_bundle_view_states_each_credentials_provenance_and_suspension() {
        use crate::domain::credential_trust::{Provenance, SuspensionState};
        use alexandria_verify::attestation::AttestationOutcome;
        let (db, key, issuer, subject) = setup();
        let kept =
            credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        let suspended = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::suspend(
            db.conn(),
            &issuer,
            suspended.id.as_deref().unwrap(),
            None,
            None,
            NOW,
        )
        .unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();

        let report = verify_offline(&json, NOW).unwrap();
        assert_eq!(report.trust.len(), 2, "one view per credential");
        let view_of = |id: Option<&str>| {
            let index = report
                .results
                .iter()
                .position(|result| Some(result.credential_id.as_str()) == id)
                .unwrap();
            &report.trust[index]
        };
        let signed_by_issuer = Some(Provenance::SelfReported {
            attestation: AttestationOutcome::NotSupplied,
        });
        let kept = view_of(kept.id.as_deref());
        assert_eq!(kept.provenance, signed_by_issuer);
        assert_eq!(kept.issuer.as_ref(), Some(&issuer));
        assert_eq!(kept.suspension, SuspensionState::NotSuspended);
        let suspended = view_of(suspended.id.as_deref());
        assert_eq!(suspended.provenance, signed_by_issuer);
        assert_eq!(suspended.suspension, SuspensionState::Suspended);
    }

    #[test]
    fn anchor_receipts_travel_with_the_bundle_without_changing_acceptance() {
        use crate::domain::vc::VerificationStore;
        use alexandria_verify::vc::anchor::{
            merkle_root, AnchorReceipt, AnchorRecord, CardanoAnchorRecord, RECEIPT_VERSION,
        };

        let (db, key, _issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        assert!(
            !export_all(db.conn(), &key, NOW)
                .unwrap()
                .contains("anchor_receipts"),
            "no receipt, no field: older bundles keep their bytes"
        );

        let hash = crate::domain::vc::integrity_hash_of(&vc).unwrap();
        let leaf: [u8; 32] = hex::decode(&hash).unwrap().try_into().unwrap();
        let root = hex::encode(merkle_root(&[leaf]));
        let anchor_tx = crate::cardano::anchor_tx::test_signed_anchor_tx(
            key.key(),
            &crate::cardano::anchor_tx::AnchorRecord {
                root: root.clone(),
                leaf_count: 1,
                issuer_did: vc.issuer.id().clone(),
                anchored_from: NOW.into(),
            },
            1,
        );
        let receipt = AnchorReceipt {
            v: RECEIPT_VERSION,
            leaf_index: 0,
            leaf_count: 1,
            path: vec![],
            root,
            issuer_did: vc.issuer.as_str().to_string(),
            anchor: AnchorRecord::Cardano(CardanoAnchorRecord {
                network: "preprod".into(),
                tx_hash: anchor_tx.tx_hash,
                signed_tx_cbor: hex::encode(&anchor_tx.signed_cbor),
                anchored_at: Some(NOW.into()),
                block_height: None,
                slot: None,
            }),
        };
        crate::cardano::anchor_queue::import_receipt(db.conn(), &vc, &receipt).unwrap();

        let json = export_all(db.conn(), &key, NOW).unwrap();
        let bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(bundle.anchor_receipts, vec![receipt.clone()]);
        let offline = verify_offline(&json, NOW).unwrap();
        assert_eq!(offline.accepted, 1, "an anchor is never a gate");
        assert!(
            !offline.results[0].integrity_anchored,
            "a bundle cannot show the ledger, so it never claims an anchor"
        );

        // The bundle holds this credential's receipt, so the anchor is
        // unknown rather than absent; a receipt for other content is absent.
        let opened = |bundle: &CredentialBundle| {
            alexandria_verify::bundle::open(&serde_json::to_vec(bundle).unwrap()).unwrap()
        };
        assert_eq!(
            opened(&bundle).store.integrity_anchor(&hash),
            crate::domain::vc::StoreLookup::Unavailable
        );
        let mut tampered = bundle.clone();
        tampered.anchor_receipts[0].root = "00".repeat(32);
        let store = opened(&tampered).store;
        assert_eq!(
            store.integrity_anchor(&hash),
            crate::domain::vc::StoreLookup::Missing
        );
    }

    #[test]
    fn revoked_credential_fails_verification() {
        // End-to-end within this test: issue → verify (accept) →
        // revoke → verify (reject) under default policy. This is what
        // PR 5.3 wires into verify_credential; locking it in here lets
        // verify.rs's test module stay focused on sign/verify only.
        use crate::domain::vc::verify_credential_db;
        use crate::domain::vc::{AcceptanceDecision, VerificationPolicy};

        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();

        let accepted = verify_credential_db(db.conn(), &vc, NOW, &VerificationPolicy::default());
        assert_eq!(accepted.acceptance_decision, AcceptanceDecision::Accept);
        assert!(!accepted.revoked);

        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();

        let rejected = verify_credential_db(db.conn(), &vc, NOW, &VerificationPolicy::default());
        assert!(rejected.revoked, "revocation bit must propagate to verify");
        assert_eq!(rejected.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn export_bundle_is_deterministic_for_same_inputs() {
        // §20.4: same credential set + same fixed clock + same key
        // ⇒ byte-identical bundle. This is what lets the bundle
        // round-trip through content-addressed archival.
        let (db, key, _, subject) = setup();
        credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let a = export_all(db.conn(), &key, NOW).unwrap();
        let b = export_all(db.conn(), &key, NOW).unwrap();
        assert_eq!(a, b, "bundle MUST be byte-identical");
        let mut reversed = all_credential_ids(db.conn()).unwrap();
        reversed.reverse();
        assert_eq!(
            export(db.conn(), &reversed, &key, NOW).unwrap(),
            a,
            "the order a set is handed over in does not leak into the bundle"
        );
    }

    #[test]
    fn export_bundle_includes_credentials_and_status_lists() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let bundle: CredentialBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(bundle.format_version, FORMAT_VERSION);
        assert_eq!(bundle.credentials.len(), 1);
        assert_eq!(bundle.credentials[0].id, vc.id);
        assert_eq!(
            bundle.status_list_credentials.len(),
            2,
            "revocation and suspension"
        );
        assert!(bundle
            .status_list_credentials
            .iter()
            .all(|list| list.issuer.id() == &issuer));
        let purposes: Vec<_> = bundle
            .status_list_credentials
            .iter()
            .filter_map(alexandria_verify::vc::status::status_purpose)
            .collect();
        assert_eq!(purposes, ["revocation", "suspension"]);
        // No integrity assertion, no coverage statement.
        assert!(bundle.coverage_statements.is_empty());
        assert!(!json.contains("coverage_statements"));
    }

    #[test]
    fn an_exported_bundle_carries_the_coverage_statement_its_credentials_name() {
        let (db, key, _, subject) = setup();
        db.conn()
            .execute(
                "INSERT INTO integrity_sessions (id, status, trust_profile, started_at, ended_at)
                 VALUES ('s', 'completed', 'core', ?1, ?1)",
                rusqlite::params![NOW],
            )
            .unwrap();
        let mut req = sample_request(subject);
        req.integrity_session_id = Some("s".into());
        let vc = credentials::issue(db.conn(), &key, &req, NOW).unwrap();
        let digest = vc
            .integrity
            .and_then(|a| a.coverage_statement_digest)
            .expect("coverage digest");

        let bundle: CredentialBundle =
            serde_json::from_str(&export_all(db.conn(), &key, NOW).unwrap()).unwrap();
        assert_eq!(bundle.coverage_statements.len(), 1);
        let statement = &bundle.coverage_statements[0];
        assert_eq!(statement.digest(), digest);
        assert!(statement
            .not_checked
            .iter()
            .any(|line| line.contains("second person")));
    }

    #[test]
    fn offline_verifier_accepts_a_well_signed_bundle() {
        // §20: bundle survives Alexandria shutdown — verify uses an
        // ephemeral DB with no shared state.
        let (db, key, _, subject) = setup();
        let _ = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let (accepted, total) = verify_bundle_offline(&json, NOW).unwrap();
        assert_eq!(total, 1);
        assert_eq!(accepted, 1, "round-tripped credential must verify");
    }

    /// A `did:key` is its key, so a bundle has no key history to carry.
    #[test]
    fn an_exported_bundle_carries_no_key_registry() {
        let (db, key, _, subject) = setup();
        credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let bundle: serde_json::Value =
            serde_json::from_str(&export_all(db.conn(), &key, NOW).unwrap()).unwrap();
        assert!(bundle.get("key_registry").is_none(), "{bundle}");
    }

    /// A bundle written while rotation existed may still carry registry rows.
    /// Import ignores them: a row naming another key for the issuer's
    /// `did:key` changes nothing.
    #[test]
    fn a_bundle_carrying_rotation_history_verifies_under_the_embedded_key() {
        let (db, key, issuer, subject) = setup();
        credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let mut bundle: serde_json::Value =
            serde_json::from_str(&export_all(db.conn(), &key, NOW).unwrap()).unwrap();
        let other = ed25519_dalek::SigningKey::from_bytes(&[42u8; 32]);
        bundle["key_registry"] = serde_json::json!([{
            "did": issuer.as_str(),
            "key_id": "key-2",
            "public_key_hex": hex::encode(other.verifying_key().as_bytes()),
            "valid_from": "1970-01-01T00:00:00Z",
            "valid_until": null,
            "rotated_by": null,
        }]);
        let (accepted, total) = verify_bundle_offline(&bundle.to_string(), NOW).unwrap();
        assert_eq!((accepted, total), (1, 1));
    }

    #[test]
    fn offline_verifier_rejects_revoked_credential_in_bundle() {
        // The status list inside the bundle carries the revocation
        // bit, so the offline verifier sees the same Reject as the
        // local one.
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        let json = export_all(db.conn(), &key, NOW).unwrap();
        let (accepted, total) = verify_bundle_offline(&json, NOW).unwrap();
        assert_eq!(total, 1);
        assert_eq!(accepted, 0, "revoked VC must not be accepted offline");
    }

    #[test]
    fn offline_verifier_rejects_unsupported_format_version() {
        let bundle = serde_json::json!({
            "format_version": "alexandria-credential-bundle/0.0",
            "credentials": [],
            "key_registry": [],
            "status_lists": []
        });
        assert!(
            matches!(
                verify_bundle_offline(&bundle.to_string(), NOW),
                Err(CredentialError::UnsupportedBundleVersion(version))
                    if version == "alexandria-credential-bundle/0.0"
            ),
            "must reject unknown format_version"
        );
    }

    #[test]
    fn the_bundle_verifier_refuses_what_is_not_a_bundle() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let json = serde_json::to_string(&vc).unwrap();
        assert!(matches!(
            verify_bundle_offline(&json, NOW),
            Err(CredentialError::NotABundle)
        ));
        // The shape-agnostic verifier takes the same credential.
        assert_eq!(
            verify_offline(&json, NOW).unwrap().source,
            OfflineSource::Credential
        );
    }
}
