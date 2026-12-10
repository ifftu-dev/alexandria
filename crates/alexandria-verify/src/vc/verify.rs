//! Verify a signed VC per spec §13.2 and §22.1.
//!
//! Procedure:
//! 1. Recompute the `eddsa-jcs-2022` hash data: SHA-256 of the JCS proof
//!    configuration and SHA-256 of the JCS document without its proof.
//! 2. Resolve the issuer DID. A `did:key` resolves to the key in its
//!    identifier, always; only a DID that is not self-resolving is looked
//!    up in the caller's key registry.
//! 3. Verify the Ed25519 `proofValue` over that hash data.
//! 4. Check subject binding (subject.id is a well-formed DID).
//! 5. Check expiration against `verification_time`.
//! 6. Resolve each referenced status list (revocation and suspension) and
//!    local supersession state.
//! 7. Check a caller-observed integrity anchor against the recomputed hash.
//! 8. Check device attestation evidence against the caller's trust inputs
//!    (`crate::attestation`); invalid evidence rejects.
//! 9. Check that a coverage statement named by `relatedResource` is the one
//!    the integrity assertion names by digest.
//! 10. Check answer custody (`crate::custody`): a self-issued credential
//!     cannot state `issuer` custody or carry a hosted attempt entry, and a
//!     hosted attempt entry must be well formed beside `issuer` custody.
//! 11. Emit an accepted, pending, or rejected `VerificationResult`.
//!
//! Missing or unavailable issuer/status evidence produces a typed pending
//! result. A malformed reference or a failed cryptographic/policy check is a
//! rejection.

use std::collections::HashSet;

use super::suite::{
    builtin_suite, Cryptosuite, SuitePublicKey, SuiteRegistry, EDDSA_JCS_2022, MLDSA65_JCS_2024,
};
use super::{
    AcceptanceDecision, Proof, VerifiableCredential, VerificationPendingReason, VerificationPolicy,
    VerificationResult, DATA_INTEGRITY_PROOF,
};
use crate::attestation::{AttestationOutcome, AttestationTrust, VerifiedAssuranceLevel};
use crate::did::{
    is_long_peer_did_4, parse_did, parse_short_did, IdentityPublicKeys, KEY_FRAGMENT_ED25519,
    KEY_FRAGMENT_MLDSA65,
};
use crate::time::rfc3339_to_unix;
use crate::{StoreLookup, VerificationStore};

/// Verification algorithm per spec §13.2, steps 1–11, with no attestation
/// trust inputs: attestation evidence the credential carries is reported as
/// `unverifiable` (or `invalid` when it fails a check that needs no trust
/// input). Use [`verify_credential_with_attestation`] to check it.
pub fn verify_credential(
    db: &dyn VerificationStore,
    credential: &VerifiableCredential,
    verification_time: &str,
    policy: &VerificationPolicy,
) -> VerificationResult {
    verify_credential_with_attestation(
        db,
        credential,
        verification_time,
        policy,
        &AttestationTrust::default(),
    )
}

/// [`verify_credential`], checking the credential's device attestation
/// evidence against `trust`. The result's `attestation` and
/// `verifiedAssuranceLevel` report what the evidence proved; invalid
/// evidence rejects. A credential without evidence verifies exactly as it
/// would without trust inputs.
pub fn verify_credential_with_attestation(
    db: &dyn VerificationStore,
    credential: &VerifiableCredential,
    verification_time: &str,
    policy: &VerificationPolicy,
    trust: &AttestationTrust,
) -> VerificationResult {
    verify_credential_inner(db, credential, verification_time, policy, trust, None)
}

/// [`verify_credential_with_attestation`], resolving cryptosuites through a
/// caller-supplied [`SuiteRegistry`].
pub fn verify_credential_with_registry(
    db: &dyn VerificationStore,
    credential: &VerifiableCredential,
    verification_time: &str,
    policy: &VerificationPolicy,
    trust: &AttestationTrust,
    registry: &SuiteRegistry,
) -> VerificationResult {
    verify_credential_inner(
        db,
        credential,
        verification_time,
        policy,
        trust,
        Some(registry),
    )
}

fn verify_credential_inner(
    db: &dyn VerificationStore,
    credential: &VerifiableCredential,
    verification_time: &str,
    policy: &VerificationPolicy,
    trust: &AttestationTrust,
    registry: Option<&SuiteRegistry>,
) -> VerificationResult {
    // Default: all flags negative; promote to true as checks pass.
    // VC envelope `id` is optional in W3C VC v2 §4.3 — fall back to
    // empty string for the result echo when absent.
    let credential_id = credential.id.clone().unwrap_or_default();
    let mut result = VerificationResult {
        credential_id: credential_id.clone(),
        valid_signature: false,
        missing_required_suites: Vec::new(),
        issuer_resolved: false,
        revoked: false,
        status_valid: true,
        expired: false,
        subject_bound: false,
        integrity_anchored: false,
        suspended: false,
        superseded: false,
        coverage_statement_mismatch: false,
        custody_defects: Vec::new(),
        verification_time: verification_time.to_string(),
        status_valid_from: None,
        pending_reasons: Vec::new(),
        attestation: AttestationOutcome::NotSupplied,
        verified_assurance_level: VerifiedAssuranceLevel::Local,
        acceptance_decision: AcceptanceDecision::Reject,
    };

    // -- device attestation evidence ----------------------------------------
    // Judged on the credential's own content and the caller's trust inputs.
    // Only invalid evidence affects the decision (in `finalize`).
    result.attestation = crate::attestation::verify_evidence(credential, trust);
    result.verified_assurance_level = result.attestation.verified_assurance_level();

    // -- subject binding ----------------------------------------------------
    // Subject MUST have a valid `did:peer:4` identifier. §10: semantic
    // non-transferability. Legacy `did:key` subjects are rejected outright.
    result.subject_bound = parse_did(credential.credential_subject.id.as_str()).is_ok();

    // -- expiration ---------------------------------------------------------
    // String comparison on ISO 8601 is well-defined (strings sort lexically
    // the same way the times sort chronologically when all are UTC 'Z').
    if let Some(exp) = &credential.valid_until {
        if exp.as_str() < verification_time {
            result.expired = true;
        }
    }

    // -- status entries: revocation and suspension (§11.2, §11.3) ----------
    // A status-bearing credential is conclusive only when the supplied store
    // can read each referenced bit. Missing/unavailable evidence is a pending
    // result, while malformed or out-of-range indices are invalid. Each
    // purpose reads its own list, so a revocation bit never reads as a
    // suspension or the reverse. Entries of other purposes are not ours to
    // interpret and are skipped.
    let mut earliest_status_at: Option<i64> = None;
    for status in credential.status_entries() {
        let (flag, missing, unavailable) = match status.status_purpose.as_str() {
            super::STATUS_PURPOSE_REVOCATION => (
                &mut result.revoked,
                VerificationPendingReason::StatusListMissing,
                VerificationPendingReason::StatusListUnavailable,
            ),
            super::STATUS_PURPOSE_SUSPENSION => (
                &mut result.suspended,
                VerificationPendingReason::SuspensionListMissing,
                VerificationPendingReason::SuspensionListUnavailable,
            ),
            _ => continue,
        };
        let pending = match status.status_list_index.parse::<usize>() {
            Ok(idx) => match db.status_list(status, credential.issuer.id()) {
                // Bitstring Status List: most significant bit first.
                StoreLookup::Found(list) => {
                    match super::status::get_bit(&list.bits, idx) {
                        Some(set) => *flag |= set,
                        None => result.status_valid = false,
                    }
                    // Ordered by instant; a date that is not a time is not
                    // one the status can be said to be as of.
                    if let Some(signed) = list.valid_from {
                        if let Some(at) = rfc3339_to_unix(&signed) {
                            if earliest_status_at.is_none_or(|earliest| at < earliest) {
                                earliest_status_at = Some(at);
                                result.status_valid_from = Some(signed);
                            }
                        }
                    }
                    None
                }
                StoreLookup::Missing => Some(missing),
                StoreLookup::Unavailable => Some(unavailable),
            },
            Err(_) => {
                result.status_valid = false;
                None
            }
        };
        if let Some(reason) = pending.filter(|r| !result.pending_reasons.contains(r)) {
            result.pending_reasons.push(reason);
        }
    }

    // Supersession is local state keyed by id; an id-less VC can't have any.
    if !credential_id.is_empty() {
        // -- supersession (§11.4) -------------------------------------------
        // A newer credential in the local store pointing to this one via
        // `supersedes` marks it as superseded. The match is on id only — the
        // stricter same-subject/same-claim/same-issuer invariant is enforced
        // at the INSERT site (see `supersede_credential_impl`).
        match db.is_superseded(&credential_id) {
            StoreLookup::Found(superseded) => result.superseded = superseded,
            StoreLookup::Missing => {}
            StoreLookup::Unavailable => result
                .pending_reasons
                .push(VerificationPendingReason::SupersessionStateUnavailable),
        }
    }

    // -- coverage statement -------------------------------------------------
    // A credential that names its coverage statement twice must name one
    // statement. Comparing digests needs no registry lookup.
    result.coverage_statement_mismatch = crate::coverage::names_mismatched_statement(credential);

    // -- answer custody -----------------------------------------------------
    // Judged on the credential's own content: who signed it, what its
    // assertion states and what its hosted attempt entry says.
    result.custody_defects = crate::custody::custody_defects(credential);

    // -- required suites check ----------------------------------------------
    // Detect missing required suites up front so single-proof credentials
    // always fail with a distinct reason rather than a generic signature
    // mismatch or pending issuer lookup.
    for required in &policy.required_suites {
        if !credential.proof.iter().any(|p| p.cryptosuite == *required)
            && !result.missing_required_suites.contains(required)
        {
            result.missing_required_suites.push(required.clone());
        }
    }

    // -- issuer resolution --------------------------------------------------
    let issuer_keys = match resolve_issuer_identity(db, credential) {
        IssuerKeyResolution::Found(keys) => {
            result.issuer_resolved = true;
            Some(keys)
        }
        IssuerKeyResolution::Missing => {
            result
                .pending_reasons
                .push(VerificationPendingReason::IssuerKeyMissing);
            None
        }
        IssuerKeyResolution::Unavailable => {
            result
                .pending_reasons
                .push(VerificationPendingReason::IssuerKeyUnavailable);
            None
        }
        IssuerKeyResolution::Invalid => None,
    };

    // -- integrity anchor (§11.3.1) ------------------------------------------
    // The store supplies what the caller saw on the ledger; the hash is
    // recomputed here, so an anchor of different content or by a different
    // issuer is not this credential's anchor. A failed lookup only matters
    // when the policy requires an anchor.
    if let Ok(credential_hash) = super::anchor::integrity_hash(credential) {
        match db.integrity_anchor(&credential_hash) {
            StoreLookup::Found(anchor) => {
                if let Some(ref keys) = issuer_keys {
                    result.integrity_anchored = super::anchor::anchor_matches(
                        &anchor,
                        credential,
                        &credential_hash,
                        &keys.ed25519,
                    );
                }
            }
            StoreLookup::Missing => {}
            StoreLookup::Unavailable if policy.require_integrity_anchor => result
                .pending_reasons
                .push(VerificationPendingReason::IntegrityAnchorUnavailable),
            StoreLookup::Unavailable => {}
        }
    }

    let Some(issuer_keys) = issuer_keys else {
        return finalize(result, credential, policy);
    };

    // -- signature verification --------------------------------------------
    if result.missing_required_suites.is_empty() {
        result.valid_signature =
            verify_proof_set(&issuer_keys, credential, policy, registry).unwrap_or(false);
    }

    finalize(result, credential, policy)
}

/// How an issuer `did:peer:4` resolved to its four committed public keys.
enum IssuerKeyResolution {
    Found(Box<IdentityPublicKeys>),
    Missing,
    Unavailable,
    Invalid,
}

/// Resolve an issuer `did:peer:4` to its four hash-verified public keys.
///
/// Resolution order:
/// 1. Long-form `did:peer:4` in `credential.issuer`: self-resolves directly
///    (hash checked; if `issuerDidDocument` is also present it must match).
/// 2. Short-form `did:peer:4` with `credential.issuerDidDocument` attached:
///    verifies that the attached long-form document hashes to `issuer` and
///    decodes all four keys. A tampered attached document rejects immediately
///    without falling back to the store.
/// 3. Short-form `did:peer:4` without an attached document: consults
///    `db.did_document(issuer)` and verifies the returned long-form document's
///    SHA2-256 multihash against `issuer`.
///
/// Legacy `did:key` and all non-`did:peer:4` identifiers are rejected outright.
fn resolve_issuer_identity(
    db: &dyn VerificationStore,
    credential: &VerifiableCredential,
) -> IssuerKeyResolution {
    let issuer = credential.issuer.id();
    if is_long_peer_did_4(issuer.as_str()) {
        return IdentityPublicKeys::resolve_from_did_or_doc(
            issuer,
            credential.issuer_did_document.as_deref(),
        )
        .map(|k| IssuerKeyResolution::Found(Box::new(k)))
        .unwrap_or(IssuerKeyResolution::Invalid);
    }
    let Ok(short_issuer) = parse_short_did(issuer.as_str()) else {
        return IssuerKeyResolution::Invalid;
    };
    if let Some(ref attached_doc) = credential.issuer_did_document {
        return IdentityPublicKeys::from_long_did_matching_short(&short_issuer, attached_doc)
            .map(|k| IssuerKeyResolution::Found(Box::new(k)))
            .unwrap_or(IssuerKeyResolution::Invalid);
    }
    match db.did_document(&short_issuer) {
        StoreLookup::Found(long_did) => {
            IdentityPublicKeys::from_long_did_matching_short(&short_issuer, &long_did)
                .map(|k| IssuerKeyResolution::Found(Box::new(k)))
                .unwrap_or(IssuerKeyResolution::Invalid)
        }
        StoreLookup::Missing => IssuerKeyResolution::Missing,
        StoreLookup::Unavailable => IssuerKeyResolution::Unavailable,
    }
}

fn lookup_suite<'a>(
    name: &str,
    registry: Option<&'a SuiteRegistry>,
) -> Option<&'a dyn Cryptosuite> {
    match registry {
        Some(reg) => reg.get(name),
        None => builtin_suite(name),
    }
}

/// Resolve the cryptosuite-specific public key for `proof`, verifying that
/// `proof.verification_method` names the exact `assertionMethod` key committed
/// in `issuer_keys` (`#key-ed25519` or `#key-mldsa65`) under `issuer_did`.
///
/// References to `#key-slhdsa192s` (reserve key), `#key-xwing` (sealing key),
/// unknown fragments, or keys outside the `did:peer:4` document return `None`.
pub(crate) fn resolve_proof_key(
    issuer_keys: &IdentityPublicKeys,
    issuer_did: &str,
    proof: &Proof,
) -> Option<SuitePublicKey> {
    let method = proof.verification_method.0.as_str();
    let (controller, fragment) = method.split_once('#')?;
    if controller != issuer_did {
        return None;
    }
    match proof.cryptosuite.as_str() {
        EDDSA_JCS_2022 if fragment == KEY_FRAGMENT_ED25519 => {
            Some(SuitePublicKey::Ed25519(issuer_keys.ed25519))
        }
        MLDSA65_JCS_2024 if fragment == KEY_FRAGMENT_MLDSA65 => {
            Some(SuitePublicKey::MlDsa65(issuer_keys.mldsa65.clone()))
        }
        _ => None,
    }
}

/// Verify the credential's Data Integrity proof set against `policy.required_suites`.
///
/// Every required suite must be present once and verify cleanly, no duplicate
/// cryptosuite entries are permitted, and every recognized suite present in
/// the proof set must verify (a tampered extra proof never silently passes).
fn verify_proof_set(
    issuer_keys: &IdentityPublicKeys,
    credential: &VerifiableCredential,
    policy: &VerificationPolicy,
    registry: Option<&SuiteRegistry>,
) -> Result<bool, String> {
    if credential.proof.is_empty() {
        return Ok(false);
    }

    let mut seen_suites = HashSet::with_capacity(credential.proof.len());
    for proof in &credential.proof {
        if proof.cryptosuite.is_empty() || !seen_suites.insert(proof.cryptosuite.as_str()) {
            return Ok(false);
        }
    }

    let mut doc = serde_json::to_value(credential).map_err(|e| format!("serialize vc: {e}"))?;
    let proofs_val = doc
        .as_object_mut()
        .and_then(|o| o.remove("proof"))
        .ok_or_else(|| "credential has no proof".to_string())?;
    let proof_values = proofs_val
        .as_array()
        .ok_or_else(|| "credential proof is not a proof set array".to_string())?;
    if proof_values.len() != credential.proof.len() {
        return Ok(false);
    }

    let canonical_doc =
        super::canonicalize::canonicalize(&doc).map_err(|e| format!("canonicalize vc: {e}"))?;
    let issuer_did = credential.issuer.as_str();
    let mut verified_count = 0usize;

    for (proof, proof_json) in credential.proof.iter().zip(proof_values.iter()) {
        let is_required = policy
            .required_suites
            .iter()
            .any(|r| r == &proof.cryptosuite);
        let Some(suite) = lookup_suite(&proof.cryptosuite, registry) else {
            if is_required {
                return Ok(false);
            }
            continue;
        };

        if proof.type_ != DATA_INTEGRITY_PROOF || proof.proof_purpose != "assertionMethod" {
            return Ok(false);
        }
        let Some(key) = resolve_proof_key(issuer_keys, issuer_did, proof) else {
            return Ok(false);
        };
        let ok = suite
            .verify_proof_with_canonical_doc(&doc, &canonical_doc, proof_json, &key)
            .map_err(|e| format!("verify {}: {e}", proof.cryptosuite))?;
        if !ok {
            return Ok(false);
        }
        verified_count += 1;
    }

    Ok(verified_count > 0)
}

/// Whether `credential`'s `type` array names a class this policy accepts.
///
/// An empty `allowed_types` means "no type constraint" rather than "accept
/// nothing" — some callers verify a credential whose class they already know
/// from context and have no filtering to do.
///
/// The credential's `type` array always carries `"VerifiableCredential"` plus
/// its class, so this looks for *any* member that is an allowed class. A
/// credential naming several classes is accepted if any one is allowed, which
/// is the same permissive reading the rest of the type handling uses.
pub(crate) fn type_allowed(credential: &VerifiableCredential, policy: &VerificationPolicy) -> bool {
    if policy.allowed_types.is_empty() {
        return true;
    }
    credential
        .type_
        .iter()
        .any(|t| policy.allowed_types.iter().any(|a| a.as_str() == t))
}

/// Apply the acceptance predicate (§13.3) and return the result.
///
/// `allowed_types` is enforced here rather than as its own
/// [`VerificationResult`] field: a disallowed class is a policy refusal, not a
/// defect in the credential, and every per-check flag on the result stays
/// truthfully positive. The caller learns the outcome from
/// `acceptance_decision`.
fn finalize(
    mut result: VerificationResult,
    credential: &VerifiableCredential,
    policy: &VerificationPolicy,
) -> VerificationResult {
    let issuer_evidence_pending = result.pending_reasons.iter().any(|reason| {
        matches!(
            reason,
            VerificationPendingReason::IssuerKeyMissing
                | VerificationPendingReason::IssuerKeyUnavailable
        )
    });
    let anchor_pending = result
        .pending_reasons
        .contains(&VerificationPendingReason::IntegrityAnchorUnavailable);
    let valid_or_pending = (result.valid_signature && result.issuer_resolved)
        || (!result.issuer_resolved && issuer_evidence_pending);
    let accept = valid_or_pending
        && result.missing_required_suites.is_empty()
        && result.status_valid
        && result.subject_bound
        && type_allowed(credential, policy)
        && !result.revoked
        && !result.attestation.rejects()
        && (!policy.require_integrity_anchor || result.integrity_anchored || anchor_pending)
        && !(policy.reject_expired && result.expired)
        && !(policy.reject_suspended && result.suspended)
        && !(policy.reject_superseded && result.superseded)
        && !result.coverage_statement_mismatch
        && result.custody_defects.is_empty();
    result.acceptance_decision = if !accept {
        AcceptanceDecision::Reject
    } else if result.pending_reasons.is_empty() {
        AcceptanceDecision::Accept
    } else {
        AcceptanceDecision::Pending
    };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::did::Did;
    use crate::vc::sign::{
        sign_credential, sign_credential_eddsa_only, sign_credential_mldsa65_only,
        HybridSigningKey, UnsignedCredential,
    };
    use crate::vc::{
        Claim, CredentialStatus, CredentialType, Proof, SkillClaim, VerifiableCredential,
    };
    use crate::{NullStore, StoreLookup};

    const NOW: &str = "2026-04-13T00:00:00Z";
    use ed25519_dalek::SigningKey;

    fn test_signing_key(role: &str) -> SigningKey {
        let mut bytes = [0u8; 32];
        let b = role.as_bytes();
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = b[i % b.len().max(1)];
        }
        SigningKey::from_bytes(&bytes)
    }

    fn test_hybrid_key(role: &str) -> HybridSigningKey {
        HybridSigningKey::from_ed25519_derived(test_signing_key(role))
    }

    fn skeleton(issuer: Did, subject: Did, expiration: Option<String>) -> VerifiableCredential {
        let claim = Claim::Skill(SkillClaim {
            skill_id: "skill_x".into(),
            level: 3,
            score: 0.65,
            evidence_refs: vec![],
            rubric_version: None,
            assessment_method: None,
            provenance: None,
        });
        VerifiableCredential {
            context: vec!["https://www.w3.org/ns/credentials/v2".into()],
            id: Some("urn:uuid:verify-unit-test".into()),
            type_: vec!["VerifiableCredential".into(), "FormalCredential".into()],
            issuer: issuer.into(),
            issuer_did_document: None,
            valid_from: "2026-01-01T00:00:00Z".into(),
            valid_until: expiration,
            credential_subject: claim.into_subject(subject),
            credential_status: None,
            terms_of_use: None,
            witness: None,
            integrity: None,
            evidence: Vec::new(),
            related_resource: Vec::new(),
            proof: Proof::unsigned_set("2026-01-01T00:00:00Z"),
        }
    }

    fn signed(expiration: Option<String>) -> (NullStore, VerifiableCredential) {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let vc = sign_credential(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), subject, expiration),
            },
            &key,
            &issuer,
        )
        .unwrap();
        (NullStore, vc)
    }

    struct UnavailableStore;

    impl VerificationStore for UnavailableStore {
        fn did_document(&self, _did: &Did) -> StoreLookup<String> {
            StoreLookup::Unavailable
        }

        fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
            StoreLookup::Unavailable
        }

        fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
            StoreLookup::Unavailable
        }
    }

    /// The default policy omits `EntitlementCredential` on purpose — a
    /// commercial artifact must not pass a capability-credential check. That
    /// only holds if `allowed_types` is actually enforced, so assert it on a
    /// credential that is otherwise perfectly valid.
    #[test]
    fn entitlement_credential_is_refused_by_the_default_policy() {
        let (db, mut vc) = signed(None);
        vc.type_ = vec![
            "VerifiableCredential".into(),
            CredentialType::EntitlementCredential.as_str().to_string(),
        ];
        // Re-sign so the only thing standing between this VC and acceptance
        // is the policy's type list.
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let vc = sign_credential(UnsignedCredential { credential: vc }, &key, &issuer).unwrap();

        let result = verify_credential(&db, &vc, NOW, &VerificationPolicy::default());
        assert!(result.valid_signature, "signature must still be good");
        assert!(result.issuer_resolved);
        assert!(result.subject_bound);
        assert!(!result.revoked && !result.expired);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn required_integrity_anchor_is_enforced() {
        let (db, vc) = signed(None);
        let policy = VerificationPolicy {
            require_integrity_anchor: true,
            ..VerificationPolicy::default()
        };
        let result = verify_credential(&db, &vc, NOW, &policy);
        assert!(result.valid_signature);
        assert!(!result.integrity_anchored);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    /// The same credential is accepted when the caller explicitly asks for
    /// entitlements — enforcement is a policy choice, not a blanket ban.
    #[test]
    fn entitlement_credential_is_accepted_under_an_entitlement_policy() {
        let (db, mut vc) = signed(None);
        vc.type_ = vec![
            "VerifiableCredential".into(),
            CredentialType::EntitlementCredential.as_str().to_string(),
        ];
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let vc = sign_credential(UnsignedCredential { credential: vc }, &key, &issuer).unwrap();

        let policy = VerificationPolicy {
            allowed_types: vec![CredentialType::EntitlementCredential],
            ..VerificationPolicy::default()
        };
        let result = verify_credential(&db, &vc, NOW, &policy);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    /// An empty list means "no type constraint", not "accept nothing" —
    /// callers that already know the class from context rely on this.
    #[test]
    fn empty_allowed_types_imposes_no_type_constraint() {
        let (db, vc) = signed(None);
        let policy = VerificationPolicy {
            allowed_types: vec![],
            ..VerificationPolicy::default()
        };
        let result = verify_credential(&db, &vc, NOW, &policy);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn result_echoes_credential_id_and_verification_time() {
        let (db, vc) = signed(None);
        let result = verify_credential(
            &db,
            &vc,
            "2026-04-13T00:00:00Z",
            &VerificationPolicy::default(),
        );
        assert_eq!(Some(result.credential_id), vc.id);
        assert_eq!(result.verification_time, "2026-04-13T00:00:00Z");
    }

    #[test]
    fn well_signed_credential_is_accepted() {
        // Round-trip: sign → verify under default policy → Accept.
        let (db, vc) = signed(None);
        let result = verify_credential(
            &db,
            &vc,
            "2026-04-13T00:00:00Z",
            &VerificationPolicy::default(),
        );
        assert!(result.valid_signature, "sig must verify");
        assert!(result.issuer_resolved);
        assert!(result.subject_bound);
        assert!(!result.expired);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn missing_status_list_is_pending_not_active() {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut credential = skeleton(issuer.clone(), subject, None);
        credential.credential_status = Some(
            CredentialStatus {
                id: "urn:uuid:entry".into(),
                type_: "BitstringStatusListEntry".into(),
                status_purpose: "revocation".into(),
                status_list_index: "0".into(),
                status_list_credential: "urn:uuid:missing-list".into(),
            }
            .into(),
        );
        let credential = sign_credential(UnsignedCredential { credential }, &key, &issuer).unwrap();

        let result = verify_credential(&NullStore, &credential, NOW, &Default::default());
        assert!(result.valid_signature);
        assert!(!result.revoked);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(
            result.pending_reasons,
            vec![VerificationPendingReason::StatusListMissing]
        );
    }

    #[test]
    fn unavailable_store_is_pending_even_when_did_key_signature_verifies() {
        let (_, credential) = signed(None);
        let result = verify_credential(
            &UnavailableStore,
            &credential,
            NOW,
            &VerificationPolicy::default(),
        );
        assert!(result.valid_signature);
        assert!(result.issuer_resolved);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        // A did:key never asks the store for its key, so an unavailable
        // registry is not a reason the issuer is unresolved.
        assert!(!result
            .pending_reasons
            .contains(&VerificationPendingReason::IssuerKeyUnavailable));
        assert!(result
            .pending_reasons
            .contains(&VerificationPendingReason::SupersessionStateUnavailable));
    }

    #[test]
    fn unavailable_external_issuer_lookup_is_distinct_from_a_missing_key() {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut credential = sign_credential(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), subject, None),
            },
            &key,
            &issuer,
        )
        .unwrap();
        credential.issuer_did_document = None;

        let result = verify_credential(
            &UnavailableStore,
            &credential,
            NOW,
            &VerificationPolicy::default(),
        );
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        assert!(result
            .pending_reasons
            .contains(&VerificationPendingReason::IssuerKeyUnavailable));
        assert!(!result
            .pending_reasons
            .contains(&VerificationPendingReason::IssuerKeyMissing));
    }

    const REVOCATION_LIST: &str = "urn:uuid:revocation-list";
    const SUSPENSION_LIST: &str = "urn:uuid:suspension-list";

    fn entry(purpose: &str, list: &str, index: usize) -> CredentialStatus {
        CredentialStatus {
            id: format!("{list}#{index}"),
            type_: "BitstringStatusListEntry".into(),
            status_purpose: purpose.into(),
            status_list_index: index.to_string(),
            status_list_credential: list.into(),
        }
    }

    /// A credential carrying both entries at index 3, as issuance writes it.
    fn with_both_entries() -> VerifiableCredential {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut credential = skeleton(issuer.clone(), subject, None);
        credential.credential_status = Some(
            vec![
                entry("revocation", REVOCATION_LIST, 3),
                entry("suspension", SUSPENSION_LIST, 3),
            ]
            .into(),
        );
        sign_credential(UnsignedCredential { credential }, &key, &issuer).unwrap()
    }

    /// Lists by id; a list not named is missing.
    struct Lists(Vec<(&'static str, Vec<u8>)>);

    impl VerificationStore for Lists {
        fn did_document(&self, _did: &Did) -> StoreLookup<String> {
            StoreLookup::Missing
        }
        fn status_list_bits(&self, list_id: &str) -> StoreLookup<Vec<u8>> {
            self.0
                .iter()
                .find(|(id, _)| *id == list_id)
                .map(|(_, bits)| StoreLookup::Found(bits.clone()))
                .unwrap_or(StoreLookup::Missing)
        }
        fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
            StoreLookup::Found(false)
        }
    }

    /// Bit 3 of a one-byte list, most significant first: mask 0x10.
    const BIT_3: u8 = 0x10;

    #[test]
    fn suspension_is_read_from_the_suspension_list_bit() {
        let credential = with_both_entries();
        let suspended = Lists(vec![
            (REVOCATION_LIST, vec![0]),
            (SUSPENSION_LIST, vec![BIT_3]),
        ]);
        let result = verify_credential(&suspended, &credential, NOW, &Default::default());
        assert!(result.valid_signature);
        assert!(result.suspended);
        assert!(!result.revoked, "suspension is not revocation");
        assert!(result.pending_reasons.is_empty());
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);

        let cleared = Lists(vec![(REVOCATION_LIST, vec![0]), (SUSPENSION_LIST, vec![0])]);
        let result = verify_credential(&cleared, &credential, NOW, &Default::default());
        assert!(!result.suspended);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn a_revocation_bit_never_reads_as_suspension_nor_the_reverse() {
        let credential = with_both_entries();
        let revoked = Lists(vec![
            (REVOCATION_LIST, vec![BIT_3]),
            (SUSPENSION_LIST, vec![0]),
        ]);
        let result = verify_credential(&revoked, &credential, NOW, &Default::default());
        assert!(result.revoked);
        assert!(!result.suspended);
    }

    #[test]
    fn a_missing_or_unreachable_suspension_list_is_pending_with_its_own_reason() {
        let credential = with_both_entries();
        let missing = Lists(vec![(REVOCATION_LIST, vec![0])]);
        let result = verify_credential(&missing, &credential, NOW, &Default::default());
        assert!(!result.suspended);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(
            result.pending_reasons,
            vec![VerificationPendingReason::SuspensionListMissing]
        );

        let result = verify_credential(&UnavailableStore, &credential, NOW, &Default::default());
        assert!(result
            .pending_reasons
            .contains(&VerificationPendingReason::SuspensionListUnavailable));
        assert!(result
            .pending_reasons
            .contains(&VerificationPendingReason::StatusListUnavailable));
    }

    #[test]
    fn a_single_object_credential_status_round_trips_and_verifies() {
        // VC 2.0 allows `credentialStatus` to be one object or a list. A
        // credential signed with the single-object form must keep it on
        // re-serialisation, or its signature would no longer cover it.
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut credential = skeleton(issuer.clone(), subject, None);
        credential.credential_status = Some(entry("revocation", REVOCATION_LIST, 3).into());
        let signed = sign_credential(UnsignedCredential { credential }, &key, &issuer).unwrap();
        let json = serde_json::to_value(&signed).unwrap();
        assert!(json["credentialStatus"].is_object(), "{json}");
        let parsed: VerifiableCredential = serde_json::from_value(json).unwrap();
        let store = Lists(vec![(REVOCATION_LIST, vec![0])]);
        let result = verify_credential(&store, &parsed, NOW, &Default::default());
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);

        let json = serde_json::to_value(with_both_entries()).unwrap();
        assert!(json["credentialStatus"].is_array(), "{json}");
    }

    #[test]
    fn malformed_or_out_of_range_status_reference_is_rejected() {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut credential = skeleton(issuer.clone(), subject, None);
        credential.credential_status = Some(
            CredentialStatus {
                id: "urn:uuid:entry".into(),
                type_: "BitstringStatusListEntry".into(),
                status_purpose: "revocation".into(),
                status_list_index: "9".into(),
                status_list_credential: "urn:uuid:short-list".into(),
            }
            .into(),
        );
        let credential = sign_credential(UnsignedCredential { credential }, &key, &issuer).unwrap();
        struct ShortList;
        impl VerificationStore for ShortList {
            fn did_document(&self, _did: &Did) -> StoreLookup<String> {
                StoreLookup::Missing
            }
            fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
                StoreLookup::Found(vec![0])
            }
            fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
                StoreLookup::Found(false)
            }
        }
        let result = verify_credential(&ShortList, &credential, NOW, &Default::default());
        assert!(!result.status_valid);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn bad_signature_short_circuits_to_reject() {
        // Acceptance predicate (§13.3): S(c)=0 ⇒ Accept=0.
        let (db, mut vc) = signed(None);
        vc.proof[0].proof_value = "zNotASignature".into();
        let result = verify_credential(
            &db,
            &vc,
            "2026-04-13T00:00:00Z",
            &VerificationPolicy::default(),
        );
        assert!(!result.valid_signature);
        assert!(result.missing_required_suites.is_empty());
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn tampered_payload_breaks_signature() {
        // Altering a claim property after signing must invalidate the
        // signature — the whole point of canonical signing is that any
        // change to non-proof fields breaks verification. The skill
        // claim is stored as inline subject properties, so tamper
        // there directly.
        let (db, mut vc) = signed(None);
        vc.credential_subject
            .properties
            .insert("score".into(), serde_json::json!(1.0));
        let result = verify_credential(
            &db,
            &vc,
            "2026-04-13T00:00:00Z",
            &VerificationPolicy::default(),
        );
        assert!(!result.valid_signature);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn expired_credential_under_strict_policy_is_rejected() {
        let (db, vc) = signed(Some("2026-01-02T00:00:00Z".into()));
        let strict = VerificationPolicy {
            reject_expired: true,
            ..Default::default()
        };
        let result = verify_credential(&db, &vc, "2026-04-13T00:00:00Z", &strict);
        assert!(result.expired);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn expired_credential_under_permissive_policy_may_accept() {
        // reject_expired=false: expired flag still set, but signature
        // verifies and decision is Accept.
        let (db, vc) = signed(Some("2026-01-02T00:00:00Z".into()));
        let permissive = VerificationPolicy {
            reject_expired: false,
            ..Default::default()
        };
        let result = verify_credential(&db, &vc, "2026-04-13T00:00:00Z", &permissive);
        assert!(result.expired);
        assert!(result.valid_signature);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn non_did_subject_is_not_subject_bound() {
        // §10: presenter identity must equal subject identity. A bare
        // string id that isn't a DID cannot be bound.
        let db = NullStore;
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let bogus_subject = Did("not-a-did".into());
        let vc = sign_credential(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), bogus_subject, None),
            },
            &key,
            &issuer,
        )
        .unwrap();
        let result = verify_credential(
            &db,
            &vc,
            "2026-04-13T00:00:00Z",
            &VerificationPolicy::default(),
        );
        assert!(!result.subject_bound);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    use crate::vc::anchor::{
        AnchorEvidence, AnchorReceipt, AnchorRecord, CardanoAnchorRecord, IntegrityAnchor,
        OpenTimestampsAnchorRecord, RECEIPT_VERSION,
    };

    /// A store that knows nothing except one answer about anchors.
    struct AnchorStore(StoreLookup<AnchorEvidence>);

    impl VerificationStore for AnchorStore {
        fn did_document(&self, _did: &Did) -> StoreLookup<String> {
            StoreLookup::Missing
        }
        fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
            StoreLookup::Missing
        }
        fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
            StoreLookup::Missing
        }
        // Answers for whatever hash is asked, so a mismatch is the verifier's
        // finding and not the store's.
        fn integrity_anchor(&self, _hash: &str) -> StoreLookup<AnchorEvidence> {
            self.0.clone()
        }
    }

    /// A three-credential batch holding `vc` at index 1, anchored on Cardano
    /// preprod by its issuer (`test_signing_key("issuer")`): the evidence an
    /// honest store hands over.
    fn evidence_for(vc: &VerifiableCredential) -> AnchorEvidence {
        let issuer_key = test_signing_key("issuer");
        let own: [u8; 32] = hex::decode(crate::vc::anchor::integrity_hash(vc).unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let leaves = [[1u8; 32], own, [3u8; 32]];
        let root = hex::encode(crate::vc::anchor::merkle_root(&leaves));
        let issuer = vc.issuer.as_str().to_string();
        let (signed_cbor, tx_hash) = crate::vc::anchor::cardano::test_cbor::build_signed_anchor_tx(
            &issuer_key,
            &issuer,
            &root,
            3,
            NOW,
            0,
        );
        let signed_tx_cbor = hex::encode(&signed_cbor);
        AnchorEvidence {
            receipt: AnchorReceipt {
                v: RECEIPT_VERSION,
                leaf_index: 1,
                leaf_count: 3,
                path: crate::vc::anchor::merkle_path(&leaves, 1)
                    .iter()
                    .map(hex::encode)
                    .collect(),
                root: root.clone(),
                issuer_did: issuer.clone(),
                anchor: AnchorRecord::Cardano(CardanoAnchorRecord {
                    network: "preprod".into(),
                    tx_hash: tx_hash.clone(),
                    signed_tx_cbor: signed_tx_cbor.clone(),
                    anchored_at: Some(NOW.into()),
                    block_height: Some(5_396_285),
                    slot: Some(138_642_728),
                }),
            },
            observed: IntegrityAnchor::Cardano {
                network: "preprod".into(),
                root,
                leaf_count: 3,
                required_signers: vec![crate::vc::anchor::issuer_key_hash(
                    vc.issuer_did_document.as_deref().unwrap_or(&issuer),
                )
                .unwrap()],
                issuer_did: issuer,
                tx_hash,
                signed_tx_cbor,
                anchored_at: Some(NOW.into()),
                block_height: Some(5_396_285),
                slot: Some(138_642_728),
            },
        }
    }

    fn requiring_anchor() -> VerificationPolicy {
        VerificationPolicy {
            require_integrity_anchor: true,
            ..VerificationPolicy::default()
        }
    }

    #[test]
    fn integrity_hash_names_the_content_not_the_signature() {
        let (_, vc) = signed(None);
        let mut resigned = vc.clone();
        resigned.proof[0].proof_value = "zDifferentSignature".into();
        resigned.proof[1].proof_value = "uDifferentSignature".into();
        let hash = crate::vc::anchor::integrity_hash(&vc).unwrap();
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, crate::vc::anchor::integrity_hash(&resigned).unwrap());
        let mut changed = vc.clone();
        changed.valid_from = "2026-01-02T00:00:00Z".into();
        assert_ne!(hash, crate::vc::anchor::integrity_hash(&changed).unwrap());
    }

    #[test]
    fn a_receipt_that_folds_to_the_issuers_anchored_root_marks_the_credential_anchored() {
        let (_, vc) = signed(None);
        let store = AnchorStore(StoreLookup::Found(evidence_for(&vc)));
        let result = verify_credential(&store, &vc, NOW, &requiring_anchor());
        assert!(result.integrity_anchored);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn a_forged_or_borrowed_receipt_leaves_the_credential_unanchored() {
        let (_, vc) = signed(None);
        let honest = evidence_for(&vc);
        let someone_key = test_hybrid_key("someone");
        let someone = someone_key.short_did().as_str().to_string();
        let someone_long = someone_key.long_did().as_str().to_string();
        let mut cases = Vec::new();
        // Another credential's receipt: the path no longer reaches the root.
        let mut e = honest.clone();
        e.receipt.leaf_index = 0;
        cases.push(e);
        let mut e = honest.clone();
        e.receipt.path[0] = "00".repeat(32);
        cases.push(e);
        // A root the ledger never recorded.
        let mut e = honest.clone();
        if let IntegrityAnchor::Cardano { root, .. } = &mut e.observed {
            *root = "11".repeat(32);
        }
        cases.push(e);
        // A receipt naming another transaction.
        let mut e = honest.clone();
        if let AnchorRecord::Cardano(c) = &mut e.receipt.anchor {
            c.tx_hash = "cd".repeat(32);
        }
        cases.push(e);
        // Tampered signed CBOR bytes inside the receipt.
        let mut e = honest.clone();
        if let AnchorRecord::Cardano(c) = &mut e.receipt.anchor {
            let mut bytes = hex::decode(&c.signed_tx_cbor).unwrap();
            let last = bytes.len() - 4;
            bytes[last] ^= 0x01;
            c.signed_tx_cbor = hex::encode(bytes);
        }
        cases.push(e);
        // Network mismatch ("mainnet" vs preprod tx network_id = 0).
        let mut e = honest.clone();
        if let AnchorRecord::Cardano(c) = &mut e.receipt.anchor {
            c.network = "mainnet".into();
        }
        if let IntegrityAnchor::Cardano { network, .. } = &mut e.observed {
            *network = "mainnet".into();
        }
        cases.push(e);
        // Anchored under another issuer's name.
        let mut e = honest.clone();
        if let IntegrityAnchor::Cardano { issuer_did, .. } = &mut e.observed {
            *issuer_did = someone.clone();
        }
        cases.push(e);
        // The metadata names the issuer, but the issuer never signed.
        let mut e = honest.clone();
        if let IntegrityAnchor::Cardano {
            required_signers, ..
        } = &mut e.observed
        {
            *required_signers = vec![crate::vc::anchor::issuer_key_hash(&someone_long).unwrap()];
        }
        cases.push(e);
        for evidence in cases {
            let store = AnchorStore(StoreLookup::Found(evidence));
            let result = verify_credential(&store, &vc, NOW, &requiring_anchor());
            assert!(!result.integrity_anchored);
            assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
            // Without the requirement the credential still stands on its
            // signature.
            let result = verify_credential(&store, &vc, NOW, &VerificationPolicy::default());
            assert!(!result.integrity_anchored);
            assert_eq!(result.acceptance_decision, AcceptanceDecision::Accept);
        }
    }

    #[test]
    fn opentimestamps_anchor_with_valid_bitcoin_header_marks_credential_anchored() {
        let (_, vc) = signed(None);
        let own: [u8; 32] = hex::decode(crate::vc::anchor::integrity_hash(&vc).unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let leaves = [[1u8; 32], own, [3u8; 32]];
        let root_bytes = crate::vc::anchor::merkle_root(&leaves);
        let root = hex::encode(root_bytes);
        let issuer = vc.issuer.as_str().to_string();

        let (ots_bytes, btc_merkle_root) =
            crate::vc::anchor::ots::test_ots::build_bitcoin_attested_proof(
                &crate::hash::sha256(&root_bytes),
                b"ots-batch-nonce",
                &[0xbb; 32],
                890_000,
                Some("https://alice.btc.calendar.opentimestamps.org"),
            );
        let header =
            crate::vc::anchor::ots::test_ots::mine_regtest_header(&btc_merkle_root, 1_765_000_000);

        let evidence = AnchorEvidence {
            receipt: AnchorReceipt {
                v: RECEIPT_VERSION,
                leaf_index: 1,
                leaf_count: 3,
                path: crate::vc::anchor::merkle_path(&leaves, 1)
                    .iter()
                    .map(hex::encode)
                    .collect(),
                root,
                issuer_did: issuer,
                anchor: AnchorRecord::Opentimestamps(OpenTimestampsAnchorRecord {
                    network: "bitcoin-regtest".into(),
                    ots_proof: hex::encode(&ots_bytes),
                    bitcoin_block_height: Some(890_000),
                    anchored_at: Some(NOW.into()),
                }),
            },
            observed: IntegrityAnchor::Opentimestamps {
                network: "bitcoin-regtest".into(),
                bitcoin_block_height: 890_000,
                block_header_hex: hex::encode(header),
                anchored_at: Some(NOW.into()),
            },
        };

        let store = AnchorStore(StoreLookup::Found(evidence.clone()));
        let ok = verify_credential(&store, &vc, NOW, &requiring_anchor());
        assert!(ok.integrity_anchored);
        assert_eq!(ok.acceptance_decision, AcceptanceDecision::Accept);

        // Wrong Bitcoin header rejects anchor.
        let mut wrong_header = evidence.clone();
        let other =
            crate::vc::anchor::ots::test_ots::mine_regtest_header(&[0x00; 32], 1_765_000_000);
        if let IntegrityAnchor::Opentimestamps {
            block_header_hex, ..
        } = &mut wrong_header.observed
        {
            *block_header_hex = hex::encode(other);
        }
        let bad = verify_credential(
            &AnchorStore(StoreLookup::Found(wrong_header)),
            &vc,
            NOW,
            &requiring_anchor(),
        );
        assert!(!bad.integrity_anchored);
        assert_eq!(bad.acceptance_decision, AcceptanceDecision::Reject);

        // Pending-only OTS proof is not Bitcoin-confirmed yet -> unanchored.
        let mut pending = evidence;
        let pending_bytes = crate::vc::anchor::ots::test_ots::build_pending_proof(
            &root_bytes,
            b"nonce",
            "https://alice.btc.calendar.opentimestamps.org",
            "https://bob.btc.calendar.opentimestamps.org",
        );
        if let AnchorRecord::Opentimestamps(o) = &mut pending.receipt.anchor {
            o.ots_proof = hex::encode(pending_bytes);
        }
        let not_confirmed = verify_credential(
            &AnchorStore(StoreLookup::Found(pending)),
            &vc,
            NOW,
            &requiring_anchor(),
        );
        assert!(!not_confirmed.integrity_anchored);
        assert_eq!(
            not_confirmed.acceptance_decision,
            AcceptanceDecision::Reject
        );
    }

    #[test]
    fn a_failed_anchor_lookup_is_pending_only_when_the_policy_requires_an_anchor() {
        let (_, vc) = signed(None);
        let store = AnchorStore(StoreLookup::Unavailable);
        let required = verify_credential(&store, &vc, NOW, &requiring_anchor());
        assert_eq!(required.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(
            required.pending_reasons,
            vec![VerificationPendingReason::IntegrityAnchorUnavailable]
        );
        let optional = verify_credential(&store, &vc, NOW, &VerificationPolicy::default());
        assert_eq!(optional.acceptance_decision, AcceptanceDecision::Accept);
        assert!(optional.pending_reasons.is_empty());

        let missing = verify_credential(&NullStore, &vc, NOW, &requiring_anchor());
        assert!(!missing.integrity_anchored);
        assert_eq!(missing.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn tampered_second_mldsa65_proof_is_rejected() {
        let (db, mut vc) = signed(None);
        let pq_proof = vc
            .proof
            .iter_mut()
            .find(|p| p.cryptosuite == MLDSA65_JCS_2024)
            .expect("mldsa65 proof present");
        let mut bytes = crate::vc::sign::multibase_base64url_decode(&pq_proof.proof_value).unwrap();
        *bytes.last_mut().unwrap() ^= 0x01;
        pq_proof.proof_value = crate::vc::sign::multibase_base64url(&bytes);

        let result = verify_credential(&db, &vc, NOW, &VerificationPolicy::default());
        assert!(result.missing_required_suites.is_empty());
        assert!(!result.valid_signature);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn single_proof_credential_is_rejected_with_distinct_missing_suite_reason() {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();
        let mut base = skeleton(issuer.clone(), subject.clone(), None);
        base.issuer_did_document = Some(key.long_did().0.clone());
        let eddsa_only = sign_credential_eddsa_only(
            UnsignedCredential {
                credential: base.clone(),
            },
            key.ed25519(),
            &issuer,
        )
        .unwrap();

        let result =
            verify_credential(&NullStore, &eddsa_only, NOW, &VerificationPolicy::default());
        assert!(!result.valid_signature);
        assert_eq!(
            result.missing_required_suites,
            vec![MLDSA65_JCS_2024.to_string()]
        );
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);

        // Configurable verifier policy accepts external single-suite credentials.
        let eddsa_policy = VerificationPolicy {
            required_suites: vec![EDDSA_JCS_2022.into()],
            ..VerificationPolicy::default()
        };
        let accepted = verify_credential(&NullStore, &eddsa_only, NOW, &eddsa_policy);
        assert!(accepted.missing_required_suites.is_empty());
        assert!(accepted.valid_signature);
        assert_eq!(accepted.acceptance_decision, AcceptanceDecision::Accept);

        // ML-DSA-65-only proof over a did:peer:4 issuer works when policy requires mldsa65-jcs-2024.
        let pq_only = sign_credential_mldsa65_only(
            UnsignedCredential { credential: base },
            key.mldsa65(),
            &issuer,
        )
        .unwrap();
        let default_res =
            verify_credential(&NullStore, &pq_only, NOW, &VerificationPolicy::default());
        assert_eq!(
            default_res.missing_required_suites,
            vec![EDDSA_JCS_2022.to_string()]
        );
        assert_eq!(default_res.acceptance_decision, AcceptanceDecision::Reject);

        let pq_policy = VerificationPolicy {
            required_suites: vec![MLDSA65_JCS_2024.into()],
            ..VerificationPolicy::default()
        };
        let pq_accepted = verify_credential(&NullStore, &pq_only, NOW, &pq_policy);
        assert!(pq_accepted.missing_required_suites.is_empty());
        assert!(pq_accepted.valid_signature);
        assert_eq!(pq_accepted.acceptance_decision, AcceptanceDecision::Accept);
    }

    #[test]
    fn duplicate_cryptosuites_in_proof_set_are_rejected() {
        let (db, mut vc) = signed(None);
        let dup = vc.proof[0].clone();
        vc.proof.push(dup);
        let result = verify_credential(&db, &vc, NOW, &VerificationPolicy::default());
        assert!(!result.valid_signature);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn proof_made_with_key_outside_document_or_tampered_document_is_rejected() {
        let issuer_key = test_hybrid_key("issuer");
        let outsider_key = test_hybrid_key("outsider");
        let issuer = issuer_key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();

        // 1. Credential signed with outsider's keys but claiming issuer's DID + document.
        let mut forged = skeleton(issuer.clone(), subject.clone(), None);
        forged.issuer_did_document = Some(issuer_key.long_did().0.clone());
        let forged = sign_credential(
            UnsignedCredential { credential: forged },
            &outsider_key,
            &issuer,
        )
        .unwrap();
        let res = verify_credential(&NullStore, &forged, NOW, &VerificationPolicy::default());
        assert!(!res.valid_signature);
        assert_eq!(res.acceptance_decision, AcceptanceDecision::Reject);

        // 2. Credential whose attached issuerDidDocument has one key swapped (outsider's).
        let mut swapped = sign_credential(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), subject.clone(), None),
            },
            &issuer_key,
            &issuer,
        )
        .unwrap();
        swapped.issuer_did_document = Some(outsider_key.long_did().0.clone());
        let res = verify_credential(&NullStore, &swapped, NOW, &VerificationPolicy::default());
        assert!(!res.issuer_resolved);
        assert!(!res.valid_signature);
        assert_eq!(res.acceptance_decision, AcceptanceDecision::Reject);

        // 3. Proof naming reserve key (#key-slhdsa192s) or sealing key (#key-xwing) fails.
        let (_, mut bad_vm) = signed(None);
        bad_vm.proof[0].verification_method =
            crate::did::VerificationMethodRef(format!("{}#key-slhdsa192s", issuer.as_str()));
        let res = verify_credential(&NullStore, &bad_vm, NOW, &VerificationPolicy::default());
        assert!(!res.valid_signature);
        assert_eq!(res.acceptance_decision, AcceptanceDecision::Reject);

        // 4. Legacy did:key issuer and did:key subject are rejected outright.
        let (_, mut legacy_issuer) = signed(None);
        legacy_issuer.issuer =
            Did("did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT".into()).into();
        let res = verify_credential(
            &NullStore,
            &legacy_issuer,
            NOW,
            &VerificationPolicy::default(),
        );
        assert!(!res.issuer_resolved);
        assert_eq!(res.acceptance_decision, AcceptanceDecision::Reject);

        let (_, mut legacy_subject) = signed(None);
        legacy_subject.credential_subject.id =
            Did("did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT".into());
        let res = verify_credential(
            &NullStore,
            &legacy_subject,
            NOW,
            &VerificationPolicy::default(),
        );
        assert!(!res.subject_bound);
        assert_eq!(res.acceptance_decision, AcceptanceDecision::Reject);
    }

    #[test]
    fn short_form_issuer_without_attached_document_resolves_via_store_and_verifies_hash() {
        let key = test_hybrid_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_hybrid_key("subject").short_did().clone();

        let ed = sign_credential_eddsa_only(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), subject.clone(), None),
            },
            key.ed25519(),
            &issuer,
        )
        .unwrap();
        let pq = sign_credential_mldsa65_only(
            UnsignedCredential {
                credential: skeleton(issuer.clone(), subject, None),
            },
            key.mldsa65(),
            &issuer,
        )
        .unwrap();
        let mut stripped = ed;
        stripped.proof.push(pq.proof[0].clone());
        assert!(stripped.issuer_did_document.is_none());

        // Missing in NullStore -> Pending(IssuerKeyMissing).
        let pending = verify_credential(&NullStore, &stripped, NOW, &VerificationPolicy::default());
        assert!(!pending.issuer_resolved);
        assert_eq!(pending.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(
            pending.pending_reasons,
            vec![VerificationPendingReason::IssuerKeyMissing]
        );

        // Present and valid in store -> Accepted!
        struct DocStore(String);
        impl VerificationStore for DocStore {
            fn did_document(&self, _did: &Did) -> StoreLookup<String> {
                StoreLookup::Found(self.0.clone())
            }
            fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
                StoreLookup::Missing
            }
            fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
                StoreLookup::Found(false)
            }
        }
        let ok = verify_credential(
            &DocStore(key.long_did().0.clone()),
            &stripped,
            NOW,
            &VerificationPolicy::default(),
        );
        assert!(ok.issuer_resolved);
        assert!(ok.valid_signature);
        assert_eq!(ok.acceptance_decision, AcceptanceDecision::Accept);

        // Poisoned store returning another identity's long-form DID -> Rejected!
        let bad = verify_credential(
            &DocStore(test_hybrid_key("impostor").long_did().0.clone()),
            &stripped,
            NOW,
            &VerificationPolicy::default(),
        );
        assert!(!bad.issuer_resolved);
        assert_eq!(bad.acceptance_decision, AcceptanceDecision::Reject);
    }
}
