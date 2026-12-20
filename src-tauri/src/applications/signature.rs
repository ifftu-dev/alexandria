//! The organisation's signature on received interview feedback, as far as
//! the record and its proof alone can settle it.
//!
//! An organisation proof (`alexandria_verify::org`) is a detached JWS over
//! the record, bound to a domain and the key that signed. It counts as the
//! organisation's only when that domain's `_alexandria` record lists the key;
//! domains list `did:peer:4` keys (ADR 0010). A proof made with a `did:key`
//! can still be checked under its own key, which shows the record is the one
//! that key signed, but no domain record can list that key, so the signer is
//! never confirmed as the organisation.

use alexandria_verify::org::{self, OrgProof};
use ed25519_dalek::Verifier as _;
use serde_json::Value;

/// The format of the interview record an organisation signs.
pub const RECORD_FORMAT: &str = "alexandria-interview-feedback-v1";

/// The JWS header every organisation proof carries.
const JWS_HEADER_JSON: &str = r#"{"alg":"EdDSA","b64":false,"crit":["b64"]}"#;

/// What the record and proof say before the organisation's domain is asked.
#[derive(Debug, PartialEq)]
pub enum Precheck {
    /// Not the organisation's record: unreadable, another format, another
    /// organisation's domain, or a signature that does not verify.
    Failed,
    /// The signature verifies under the `did:key` it names. It is the
    /// organisation's only if that is the DID the Cloud names for the
    /// opening's organisation and `domain`'s record lists it ([`bound`]).
    SignerUnconfirmed { signer: String, domain: String },
    /// A `did:peer:4` proof: ask `domain` whether it lists the key.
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
    {
        return Precheck::Failed;
    }
    if alexandria_verify::did::is_short_peer_did_4(&proof.verification_method) {
        return Precheck::AskDomain { proof, domain };
    }
    if did_key_signature_holds(record, &proof) {
        Precheck::SignerUnconfirmed {
            signer: proof.verification_method,
            domain,
        }
    } else {
        Precheck::Failed
    }
}

/// Whether a `did:key` signer is the organisation's: the DID the Cloud named
/// for the opening's organisation (`expected`), and listed by the
/// organisation's own domain record. The Cloud's word alone is not enough,
/// and neither is a key the domain lists for some other signer.
pub(crate) fn bound(
    signer: &str,
    expected: Option<&str>,
    record: Option<&crate::org_trust::DomainRecord>,
) -> bool {
    expected == Some(signer) && record.is_some_and(|r| r.lists(signer))
}

/// Whether `proof` is a valid organisation proof over `record` under the
/// Ed25519 key its `did:key` verification method encodes.
fn did_key_signature_holds(record: &Value, proof: &OrgProof) -> bool {
    let Some(multibase) = proof.verification_method.strip_prefix("did:key:") else {
        return false;
    };
    let Ok(key) = alexandria_verify::did::decode_ed25519_multibase(multibase) else {
        return false;
    };
    let Some((header_b64, sig_b64)) = proof.jws.split_once("..") else {
        return false;
    };
    if alexandria_verify::vc::sign::b64url_decode(header_b64).as_deref()
        != Some(JWS_HEADER_JSON.as_bytes())
    {
        return false;
    }
    let Some(sig) = alexandria_verify::vc::sign::b64url_decode(sig_b64)
        .and_then(|b| <[u8; 64]>::try_from(b).ok())
    else {
        return false;
    };
    // The same bytes `org::sign` signs: the header, a dot, and the JCS form
    // of the payload bound to its domain, key and time.
    let bound = serde_json::json!({
        "created": proof.created,
        "domain": proof.domain,
        "payload": record,
        "verificationMethod": proof.verification_method,
    });
    let Ok(canonical) = alexandria_verify::vc::canonicalize::canonicalize(&bound) else {
        return false;
    };
    let mut input = Vec::with_capacity(header_b64.len() + 1 + canonical.len());
    input.extend_from_slice(header_b64.as_bytes());
    input.push(b'.');
    input.extend_from_slice(&canonical);
    key.verify(&input, &ed25519_dalek::Signature::from_bytes(&sig))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An interview record and proof made by Cloud's signing path
    /// (`org_identity::OrgSigner::sign`, which calls `org::sign` of the
    /// Cloud's `alexandria-verify` with the organisation's hosted `did:key`),
    /// for the organisation `acme.example`.
    fn cloud_signed() -> (Value, Value) {
        let signed: Value =
            serde_json::from_str(include_str!("testdata/cloud_signed_feedback.json")).unwrap();
        (signed["record"].clone(), signed["proof"].clone())
    }

    const CLOUD_DID: &str = "did:key:z6MkvDqGT54cXesYGvABpF1UapVNwjCqRcafi4Px6Thv5T3Z";

    fn unconfirmed() -> Precheck {
        Precheck::SignerUnconfirmed {
            signer: CLOUD_DID.into(),
            domain: "acme.example".into(),
        }
    }

    #[test]
    fn a_cloud_signer_is_the_organisation_only_when_named_and_listed_by_its_domain() {
        let listed = crate::org_trust::DomainRecord {
            keys: vec![CLOUD_DID.into()],
        };
        let other = crate::org_trust::DomainRecord {
            keys: vec!["did:key:z6MkOther".into()],
        };
        assert!(bound(CLOUD_DID, Some(CLOUD_DID), Some(&listed)));
        assert!(!bound(CLOUD_DID, None, Some(&listed)), "named by the Cloud");
        assert!(!bound(CLOUD_DID, Some("did:key:z6MkOther"), Some(&listed)));
        assert!(
            !bound(CLOUD_DID, Some(CLOUD_DID), Some(&other)),
            "listed by the domain"
        );
        assert!(!bound(CLOUD_DID, Some(CLOUD_DID), None));
    }

    #[test]
    fn a_cloud_signed_record_holds_but_its_signer_is_not_confirmed() {
        let (record, proof) = cloud_signed();
        assert_eq!(
            precheck(&record, proof.clone(), Some("acme.example")),
            unconfirmed()
        );
        assert_eq!(precheck(&record, proof, None), unconfirmed());
    }

    #[test]
    fn a_changed_cloud_signed_record_fails() {
        let (mut record, proof) = cloud_signed();
        record["criteria"][0]["shownLevel"] = json!(5);
        assert_eq!(precheck(&record, proof, None), Precheck::Failed);
    }

    #[test]
    fn a_cloud_signed_record_for_another_opening_fails() {
        let (record, proof) = cloud_signed();
        assert_eq!(
            precheck(&record, proof, Some("other.example")),
            Precheck::Failed
        );
    }

    #[test]
    fn a_proof_moved_to_another_domain_fails() {
        let (mut record, mut proof) = cloud_signed();
        proof["domain"] = json!("other.example");
        record["audience"] = json!(org::audience("other.example"));
        assert_eq!(precheck(&record, proof, None), Precheck::Failed);
    }

    #[test]
    fn a_did_peer_4_proof_asks_the_domain() {
        let key = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
            ed25519_dalek::SigningKey::from_bytes(&[3; 32]),
        );
        let record = json!({"format": RECORD_FORMAT, "audience": org::audience("acme.example"),
                            "organization": "Acme Robotics", "criteria": []});
        let proof = org::sign(&record, "acme.example", &key, "2026-12-22T10:00:00Z").unwrap();
        let checked = precheck(&record, serde_json::to_value(&proof).unwrap(), None);
        assert_eq!(
            checked,
            Precheck::AskDomain {
                proof,
                domain: "acme.example".into()
            }
        );
    }
}
