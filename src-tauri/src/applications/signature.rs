//! The organisation's signature on received interview feedback.
//!
//! An organisation proof (`alexandria_verify::org`) is a detached JWS over
//! the record, bound to a domain and the short-form `did:peer:4` that signed
//! (ADR 0010). It counts as the organisation's only when that domain's
//! `_alexandria` record lists the DID, the signature verifies under it, and it
//! is the DID the listing named for the organisation (`organisationIdentity`).

use alexandria_verify::org::{self, OrgDescriptor, OrgProof};
use serde_json::Value;

/// The format of the interview record an organisation signs.
pub const RECORD_FORMAT: &str = "alexandria-interview-feedback-v1";

/// What the record and proof say before the organisation's domain is asked.
#[derive(Debug, PartialEq)]
pub enum Precheck {
    /// Not the organisation's record: unreadable, another format, another
    /// organisation's domain, or a signer that is not a short-form
    /// `did:peer:4`.
    Failed,
    /// Ask `domain` whether it lists the signer, then [`conclude`].
    AskDomain { proof: OrgProof, domain: String },
}

/// Check the record and its proof without the network. `expected_domain` is
/// the domain of the opening the application was made to, when known.
pub fn precheck(record: &Value, proof: Value, expected_domain: Option<&str>) -> Precheck {
    let Ok(proof) = serde_json::from_value::<OrgProof>(proof) else {
        return Precheck::Failed;
    };
    let Ok(domain) = org::normalise_domain(&proof.domain) else {
        return Precheck::Failed;
    };
    if record.get("format").and_then(Value::as_str) != Some(RECORD_FORMAT)
        || expected_domain.is_some_and(|e| e != domain)
        || record.get("audience").and_then(Value::as_str) != Some(&org::audience(&domain))
        || !alexandria_verify::did::is_short_peer_did_4(&proof.verification_method)
    {
        return Precheck::Failed;
    }
    Precheck::AskDomain { proof, domain }
}

/// What the domain's answer makes of the record.
#[derive(Debug, PartialEq, Eq)]
pub enum Concluded {
    /// Signed by the DID the listing named, which the domain lists.
    Verified,
    /// The signature holds under a key the domain lists, but not the one the
    /// listing named for the organisation (or the listing named none).
    Unconfirmed,
    Failed,
}

/// Judge `record` against the `descriptor` its proof's domain publishes.
/// `org_did` is the organisation's DID bound from the listing.
pub fn conclude(
    record: &Value,
    proof: &OrgProof,
    descriptor: &OrgDescriptor,
    org_did: Option<&str>,
) -> Concluded {
    if org::verify(record, proof, descriptor).is_err() {
        return Concluded::Failed;
    }
    if org_did.is_some_and(|did| did == proof.verification_method) {
        Concluded::Verified
    } else {
        Concluded::Unconfirmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An interview record and proof made by the Cloud's signing path for
    /// its hosted organisation `cloud-org.example` (the cross-repo vector),
    /// with the TXT record that domain publishes.
    fn cloud_signed() -> (Value, Value, OrgDescriptor) {
        let signed: Value =
            serde_json::from_str(include_str!("testdata/cloud_signed_feedback.json")).unwrap();
        let domain = signed["domain"].as_str().unwrap();
        let descriptor = crate::org_trust::descriptor_from_records(
            domain,
            &[signed["txt"].as_str().unwrap().to_string()],
        )
        .unwrap();
        (
            signed["record"].clone(),
            signed["proof"].clone(),
            descriptor,
        )
    }

    const CLOUD_DID: &str = "did:peer:4zQmWCc88EWhEY3HLoDuZyfMt9j3NJKdEZ8E62dsik5Jafz1";

    fn ask(record: &Value, proof: Value, expected: Option<&str>) -> OrgProof {
        match precheck(record, proof, expected) {
            Precheck::AskDomain { proof, domain } => {
                assert_eq!(domain, "cloud-org.example");
                proof
            }
            Precheck::Failed => panic!("the Cloud's record should ask its domain"),
        }
    }

    #[test]
    fn a_cloud_signed_record_is_the_organisations_when_the_listing_named_its_did() {
        let (record, proof, descriptor) = cloud_signed();
        let proof = ask(&record, proof, Some("cloud-org.example"));
        assert_eq!(proof.verification_method, CLOUD_DID);
        assert_eq!(
            conclude(&record, &proof, &descriptor, Some(CLOUD_DID)),
            Concluded::Verified
        );
    }

    #[test]
    fn a_cloud_signed_record_for_another_named_did_is_not_confirmed() {
        let (record, proof, descriptor) = cloud_signed();
        let proof = ask(&record, proof, None);
        let other =
            crate::credentials::Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(&[8; 32]));
        assert_eq!(
            conclude(&record, &proof, &descriptor, Some(other.did().as_str())),
            Concluded::Unconfirmed
        );
        assert_eq!(
            conclude(&record, &proof, &descriptor, None),
            Concluded::Unconfirmed,
            "a listing that named no DID confirms nobody"
        );
    }

    #[test]
    fn a_changed_cloud_signed_record_fails() {
        let (mut record, proof, descriptor) = cloud_signed();
        record["criteria"][0]["shownLevel"] = json!(5);
        let proof = ask(&record, proof, None);
        assert_eq!(
            conclude(&record, &proof, &descriptor, Some(CLOUD_DID)),
            Concluded::Failed
        );
    }

    #[test]
    fn a_signer_its_domain_does_not_list_fails() {
        let (record, proof, mut descriptor) = cloud_signed();
        let proof = ask(&record, proof, None);
        descriptor.keys =
            vec![
                crate::credentials::Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(
                    &[8; 32],
                ))
                .did()
                .as_str()
                .to_string(),
            ];
        assert_eq!(
            conclude(&record, &proof, &descriptor, Some(CLOUD_DID)),
            Concluded::Failed
        );
    }

    #[test]
    fn a_cloud_signed_record_for_another_opening_fails() {
        let (record, proof, _) = cloud_signed();
        assert_eq!(
            precheck(&record, proof, Some("other.example")),
            Precheck::Failed
        );
    }

    #[test]
    fn a_proof_moved_to_another_domain_fails() {
        let (mut record, mut proof, _) = cloud_signed();
        proof["domain"] = json!("other.example");
        record["audience"] = json!(org::audience("other.example"));
        let Precheck::AskDomain { proof, .. } = precheck(&record, proof, None) else {
            panic!("the record names the moved domain, so that domain is asked");
        };
        let descriptor = OrgDescriptor {
            format: org::DESCRIPTOR_FORMAT.into(),
            domain: "other.example".into(),
            name: "Cloud Vector Organisation".into(),
            keys: vec![CLOUD_DID.into()],
        };
        assert_eq!(
            conclude(&record, &proof, &descriptor, Some(CLOUD_DID)),
            Concluded::Failed
        );
    }

    #[test]
    fn a_signer_that_is_not_a_short_did_peer_4_fails_before_any_lookup() {
        let (record, mut proof, _) = cloud_signed();
        let long_form = proof["didDocument"].as_str().unwrap().to_string();
        for signer in [
            "did:key:z6MkvDqGT54cXesYGvABpF1UapVNwjCqRcafi4Px6Thv5T3Z",
            long_form.as_str(),
        ] {
            proof["verificationMethod"] = json!(signer);
            assert_eq!(
                precheck(&record, proof.clone(), None),
                Precheck::Failed,
                "{}",
                &signer[..20]
            );
        }
    }
}
