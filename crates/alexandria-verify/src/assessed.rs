//! The evidence entry naming the credential a role credential was issued on.
//!
//! An organisation (through its hosted service, or a sponsor on their own
//! device) issues a role credential on a candidate's assessment credential.
//! The candidate's device attestation evidence cannot travel with it: its
//! binding digest covers the assessment credential's own subject and claim,
//! so on the role credential it would verify as `binding_mismatch`. The role
//! credential instead carries one [`AssessedCredentialEvidence`] entry naming
//! the assessed credential by id and integrity hash, with the attestation
//! outcome and verified assurance level the issuer established when it
//! verified that credential. The issuer's signature is what vouches for it.
//!
//! The entry also states the score the assessed credential's skill claim
//! carries, so the issuer states the score it judged against the role's pass
//! mark and any verifier can check it.
//!
//! The issuance policy rule judges a role credential's assurance and score
//! from this entry ([`crate::policy::evaluate_assessed`]).

use serde::{Deserialize, Serialize};

use crate::attestation::{AttestationOutcome, VerifiedAssuranceLevel};
use crate::vc::{EvidenceEntry, SkillClaim, VcError, VerifiableCredential};

/// The `type` of an [`AssessedCredentialEvidence`] entry.
pub const ASSESSED_CREDENTIAL_EVIDENCE_TYPE: &str = "AssessedCredentialEvidence";

/// What an issuer established about the credential a role credential was
/// issued on. On the wire, one member of the credential's `evidence`:
///
/// ```json
/// {
///   "type": "AssessedCredentialEvidence",
///   "credentialId": "urn:uuid:…",
///   "integrityHash": "<hex BLAKE3 of the JCS-canonical credential without proofValue>",
///   "attestation": { "outcome": "verified_credential_bound", "platform": "ios" },
///   "verifiedAssuranceLevel": "device_attested",
///   "score": 0.85
/// }
/// ```
///
/// `score` is omitted when the assessed credential carries no skill claim,
/// and on entries issued before the field existed. Verifiers before 0.10.0
/// ignore it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssessedCredentialEvidence {
    /// Always [`ASSESSED_CREDENTIAL_EVIDENCE_TYPE`].
    #[serde(rename = "type")]
    pub type_: String,
    /// The assessed credential's envelope `id`; `null` when it has none.
    pub credential_id: Option<String>,
    /// The assessed credential's [`crate::vc::anchor::integrity_hash`].
    pub integrity_hash: String,
    /// What the issuer's verification established about the assessed
    /// credential's attestation evidence.
    pub attestation: AttestationOutcome,
    /// The verified assurance level that outcome establishes.
    pub verified_assurance_level: VerifiedAssuranceLevel,
    /// The assessed credential's skill-claim score, a fraction in `[0,1]`:
    /// the score the issuer judged against the role's pass mark. A score
    /// outside `[0,1]` makes the entry malformed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_score"
    )]
    pub score: Option<f64>,
}

/// A stated score is a finite fraction in `[0,1]`, or the entry does not
/// parse.
fn deserialize_score<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let score = Option::<f64>::deserialize(deserializer)?;
    match score {
        Some(s) if !(s.is_finite() && (0.0..=1.0).contains(&s)) => Err(serde::de::Error::custom(
            format!("score {s} is not a fraction from 0 to 1"),
        )),
        _ => Ok(score),
    }
}

/// Why a credential's [`AssessedCredentialEvidence`] cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssessedEvidenceError {
    #[error("more than one AssessedCredentialEvidence entry")]
    Duplicate,
    #[error("the AssessedCredentialEvidence entry does not parse: {0}")]
    Malformed(String),
}

impl AssessedCredentialEvidence {
    /// The entry naming `assessed`, with the `attestation` outcome the issuer
    /// established for it, the level that outcome verifies and the score its
    /// skill claim states (none without a skill claim). Refuses a skill-claim
    /// score outside `[0,1]`, which would make the entry malformed.
    pub fn new(
        assessed: &VerifiableCredential,
        attestation: AttestationOutcome,
    ) -> Result<Self, VcError> {
        let score = SkillClaim::extract(&assessed.credential_subject).map(|claim| claim.score);
        if let Some(s) = score.filter(|s| !(s.is_finite() && (0.0..=1.0).contains(s))) {
            return Err(VcError::InvalidCredential(format!(
                "skill claim score {s} is not a fraction from 0 to 1"
            )));
        }
        Ok(Self {
            type_: ASSESSED_CREDENTIAL_EVIDENCE_TYPE.into(),
            credential_id: assessed.id.clone(),
            integrity_hash: crate::vc::anchor::integrity_hash(assessed)?,
            verified_assurance_level: attestation.verified_assurance_level(),
            attestation,
            score,
        })
    }

    /// The level a policy judges: the entry's stated level when its own
    /// outcome verifies it, else `local`. An entry stating `device_attested`
    /// beside an outcome that is not credential-bound, or beside a
    /// companion's credential-bound outcome, states more than its own outcome
    /// shows.
    pub fn assurance_level(&self) -> VerifiedAssuranceLevel {
        if self.verified_assurance_level == self.attestation.verified_assurance_level() {
            self.verified_assurance_level
        } else {
            VerifiedAssuranceLevel::Local
        }
    }

    /// This entry as a member of a credential's `evidence`.
    pub fn into_entry(self) -> EvidenceEntry {
        match serde_json::to_value(self).expect("assessed credential evidence serializes") {
            serde_json::Value::Object(map) => EvidenceEntry(map),
            _ => unreachable!("assessed credential evidence serializes to an object"),
        }
    }

    /// The credential's entry: `Ok(None)` when it has none.
    pub fn find(credential: &VerifiableCredential) -> Result<Option<Self>, AssessedEvidenceError> {
        let mut entries = credential
            .evidence
            .iter()
            .filter(|e| e.has_type(ASSESSED_CREDENTIAL_EVIDENCE_TYPE));
        let Some(entry) = entries.next() else {
            return Ok(None);
        };
        if entries.next().is_some() {
            return Err(AssessedEvidenceError::Duplicate);
        }
        serde_json::from_value(serde_json::Value::Object(entry.0.clone()))
            .map(Some)
            .map_err(|e| AssessedEvidenceError::Malformed(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attestation::Platform;
    use crate::vc::{CredentialSubject, Proof};

    fn assessed() -> VerifiableCredential {
        VerifiableCredential {
            context: vec![crate::vc::context::W3C_VC_V2.into()],
            id: Some("urn:uuid:11111111-1111-4111-8111-111111111111".into()),
            type_: vec!["VerifiableCredential".into(), "AssessmentCredential".into()],
            issuer: crate::vc::sign::HybridSigningKey::from_ed25519_derived(
                ed25519_dalek::SigningKey::from_bytes(&[1; 32]),
            )
            .short_did()
            .clone()
            .into(),
            issuer_did_document: None,
            valid_from: "2026-11-16T10:00:00Z".into(),
            valid_until: None,
            credential_subject: CredentialSubject {
                id: crate::vc::sign::HybridSigningKey::from_ed25519_derived(
                    ed25519_dalek::SigningKey::from_bytes(&[1; 32]),
                )
                .short_did()
                .clone(),
                properties: Default::default(),
            },
            credential_status: None,
            terms_of_use: None,
            witness: None,
            integrity: None,
            evidence: Vec::new(),
            related_resource: Vec::new(),
            proof: Proof::unsigned_set("2026-11-16T10:00:00Z"),
        }
    }

    /// The wire shape is the one Alexandria Cloud has always emitted, so a
    /// role credential it signed reads back unchanged.
    #[test]
    fn the_entry_has_the_shape_cloud_emits() {
        let credential = assessed();
        let entry = AssessedCredentialEvidence::new(
            &credential,
            AttestationOutcome::VerifiedCredentialBound {
                platform: Platform::Ios,
                companion: false,
            },
        )
        .unwrap()
        .into_entry();
        assert_eq!(
            serde_json::Value::Object(entry.0),
            serde_json::json!({
                "type": "AssessedCredentialEvidence",
                "credentialId": "urn:uuid:11111111-1111-4111-8111-111111111111",
                "integrityHash": crate::vc::anchor::integrity_hash(&credential).unwrap(),
                "attestation": { "outcome": "verified_credential_bound", "platform": "ios" },
                "verifiedAssuranceLevel": "device_attested",
            })
        );
    }

    /// The issuer states the assessed credential's skill-claim score, so a
    /// verifier can check the pass mark itself.
    #[test]
    fn the_entry_states_the_skill_claims_score() {
        let mut credential = assessed();
        credential.credential_subject.properties = crate::vc::SkillClaim {
            skill_id: "skill_rust".into(),
            level: 3,
            score: 0.85,
            evidence_refs: vec![],
            rubric_version: None,
            assessment_method: None,
            provenance: None,
        }
        .into_properties();
        let entry =
            AssessedCredentialEvidence::new(&credential, AttestationOutcome::NotSupplied).unwrap();
        assert_eq!(entry.score, Some(0.85));
        assert_eq!(entry.clone().into_entry().0["score"], 0.85);

        let mut role = assessed();
        role.evidence.push(entry.clone().into_entry());
        assert_eq!(AssessedCredentialEvidence::find(&role), Ok(Some(entry)));
    }

    /// A score outside `[0,1]` makes the entry malformed, and an assessed
    /// credential claiming one is refused an entry.
    #[test]
    fn a_score_outside_zero_to_one_is_malformed() {
        for bad in [1.5, -0.1] {
            let mut entry =
                AssessedCredentialEvidence::new(&assessed(), AttestationOutcome::NotSupplied)
                    .unwrap()
                    .into_entry();
            entry.0.insert("score".into(), serde_json::json!(bad));
            let mut role = assessed();
            role.evidence.push(entry);
            assert!(
                matches!(
                    AssessedCredentialEvidence::find(&role),
                    Err(AssessedEvidenceError::Malformed(_))
                ),
                "{bad}"
            );

            let mut credential = assessed();
            credential.credential_subject.properties = crate::vc::SkillClaim {
                skill_id: "skill_rust".into(),
                level: 3,
                score: bad,
                evidence_refs: vec![],
                rubric_version: None,
                assessment_method: None,
                provenance: None,
            }
            .into_properties();
            assert!(matches!(
                AssessedCredentialEvidence::new(&credential, AttestationOutcome::NotSupplied),
                Err(VcError::InvalidCredential(_))
            ));
        }
    }

    #[test]
    fn a_credential_without_an_id_is_named_by_null() {
        let mut credential = assessed();
        credential.id = None;
        let entry = AssessedCredentialEvidence::new(&credential, AttestationOutcome::NotSupplied)
            .unwrap()
            .into_entry();
        assert_eq!(entry.0["credentialId"], serde_json::Value::Null);
        assert_eq!(entry.0["verifiedAssuranceLevel"], "local");
        // No skill claim, no score.
        assert!(!entry.0.contains_key("score"));
    }

    #[test]
    fn find_reads_one_entry_and_refuses_two() {
        let mut role = assessed();
        assert_eq!(AssessedCredentialEvidence::find(&role), Ok(None));
        let entry =
            AssessedCredentialEvidence::new(&assessed(), AttestationOutcome::NotSupplied).unwrap();
        role.evidence.push(entry.clone().into_entry());
        assert_eq!(
            AssessedCredentialEvidence::find(&role),
            Ok(Some(entry.clone()))
        );
        role.evidence.push(entry.into_entry());
        assert_eq!(
            AssessedCredentialEvidence::find(&role),
            Err(AssessedEvidenceError::Duplicate)
        );
    }

    /// A stated level the entry's own outcome does not verify is judged
    /// `local`.
    #[test]
    fn a_level_its_outcome_does_not_verify_is_local() {
        let mut entry = AssessedCredentialEvidence::new(
            &assessed(),
            AttestationOutcome::VerifiedSessionBound {
                platform: Platform::Ios,
                companion: false,
            },
        )
        .unwrap();
        assert_eq!(entry.assurance_level(), VerifiedAssuranceLevel::Local);
        entry.verified_assurance_level = VerifiedAssuranceLevel::DeviceAttested;
        assert_eq!(entry.assurance_level(), VerifiedAssuranceLevel::Local);
    }

    /// A companion's credential-bound outcome verifies `companion_attested`
    /// and nothing higher.
    #[test]
    fn a_companion_outcome_verifies_companion_attested_only() {
        let mut entry = AssessedCredentialEvidence::new(
            &assessed(),
            AttestationOutcome::VerifiedCredentialBound {
                platform: Platform::Ios,
                companion: true,
            },
        )
        .unwrap();
        assert_eq!(
            entry.verified_assurance_level,
            VerifiedAssuranceLevel::CompanionAttested
        );
        assert_eq!(
            entry.assurance_level(),
            VerifiedAssuranceLevel::CompanionAttested
        );
        entry.verified_assurance_level = VerifiedAssuranceLevel::DeviceAttested;
        assert_eq!(entry.assurance_level(), VerifiedAssuranceLevel::Local);
    }
}
