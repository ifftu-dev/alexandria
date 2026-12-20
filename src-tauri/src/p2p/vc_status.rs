//! `TOPIC_VC_STATUS` handler: issuers gossip their signed status lists,
//! revocation and suspension.
//!
//! A status list decides whether every credential an issuer ever signed reads
//! as revoked (or suspended, by the list's purpose), so the only thing that may
//! write one is the issuer. The payload is the issuer's signed
//! `BitstringStatusListCredential` itself: the same dated document a status
//! host serves and a bundle carries. A receiving device checks it exactly as
//! it checks a fetched list ([`received_list::apply`]) and keeps it verbatim,
//! so the proof survives for export. An unsigned, wrongly-signed, foreign or
//! older document is dropped.

use crate::credentials::received_list::{self, ListReference};
use crate::db::Database;
use crate::domain::vc::VerifiableCredential;
use crate::p2p::types::SignedGossipMessage;

pub use crate::credentials::received_list::StatusIngest;

pub fn handle_status_message(
    db: &Database,
    message: &SignedGossipMessage,
) -> Result<StatusIngest, String> {
    let document: VerifiableCredential = match serde_json::from_slice(&message.payload) {
        Ok(document) => document,
        Err(_) => {
            return Ok(StatusIngest::IgnoredUnverified(
                "not a status list credential".into(),
            ))
        }
    };
    // A gossiped list has no credential behind it naming what it should be,
    // so the reference is what the document claims for itself; the check
    // then holds it to the issuer it names.
    let Some(list_id) = document.id.as_deref() else {
        return Ok(StatusIngest::IgnoredUnverified(
            "status list has no id".into(),
        ));
    };
    // Any purpose the list declares that a status list may carry will do:
    // the check holds the list to it, and the bits are read later through
    // each credential's own entry.
    let Some(status_purpose) = alexandria_verify::vc::status::status_purposes(&document)
        .into_iter()
        .find(|purpose| alexandria_verify::vc::status::ISSUER_STATUS_PURPOSES.contains(purpose))
    else {
        return Ok(StatusIngest::IgnoredUnverified(
            "status list declares no purpose a status list may carry".into(),
        ));
    };
    let reference = ListReference {
        list_id,
        issuer: document.issuer.id(),
        status_purpose,
    };
    let outcome = received_list::apply(
        db.conn(),
        reference,
        &document,
        None,
        &crate::clock::now_rfc3339(),
    )
    .map_err(|e| e.to_string())?;
    if let StatusIngest::IgnoredUnverified(why) = &outcome {
        log::debug!("vc-status: status list {list_id} dropped: {why}");
    }
    Ok(outcome)
}

/// Gossip the signed list documents this device just signed
/// ([`crate::credentials::status_list::sign_changed`]).
///
/// Best effort: a document that does not go out now is still kept, and its
/// list still reaches holders through its host or an exported bundle.
pub async fn publish_documents(
    node: &crate::p2p::network::P2pNode,
    wallet: &crate::crypto::wallet::Wallet,
    documents: &[VerifiableCredential],
) {
    for document in documents {
        let payload = match serde_json::to_vec(document) {
            Ok(payload) => payload,
            Err(e) => {
                log::warn!("vc-status: serialise status list: {e}");
                continue;
            }
        };
        if let Err(e) = node
            .publish_vc_status(payload, &wallet.signing_key, &wallet.stake_address)
            .await
        {
            log::debug!(
                "vc-status: status list {} not gossiped: {e}",
                document.id.as_deref().unwrap_or_default()
            );
        }
    }
}

/// A status-topic gossip envelope around `payload`, for tests. The handler
/// reads only the payload: the envelope's signature is the transport's.
#[cfg(test)]
pub(crate) fn stub_msg(payload: &[u8]) -> SignedGossipMessage {
    SignedGossipMessage {
        topic: crate::p2p::types::topic_vc_status().into(),
        payload: payload.to_vec(),
        signature: vec![0u8; 64],
        public_key: vec![0u8; 32],
        stake_address: "stake_test1...".into(),
        timestamp: 1_712_880_000,
        encrypted: false,
        key_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alexandria_verify::vc::status;
    use ed25519_dalek::SigningKey;

    const SIGNED_AT: &str = "2026-11-16T10:00:00Z";

    fn issuer_key() -> SigningKey {
        SigningKey::from_bytes(&[3u8; 32])
    }

    fn urn(sk: &SigningKey, number: u32) -> String {
        let did = crate::crypto::did::test_did(sk);
        format!("urn:alexandria:status-list:{}:{number}", did.as_str())
    }

    /// The signed list document an issuer gossips: list `list_id` serving
    /// `purpose` (several separated by spaces), with bit `revoked` set if given, signed by `sk` at
    /// `valid_from`.
    fn document(
        sk: &SigningKey,
        list_id: &str,
        purpose: &str,
        revoked: Option<usize>,
        valid_from: &str,
    ) -> serde_json::Value {
        let mut bits = vec![0u8; status::MIN_BITS / 8];
        if let Some(index) = revoked {
            status::set_bit(&mut bits, index, true).unwrap();
        }
        let did = crate::crypto::did::test_did(sk);
        let hybrid =
            alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(sk.clone());
        let purposes: Vec<&str> = purpose.split(' ').collect();
        let vc =
            status::status_list_credential(list_id, &did, &purposes, &bits, valid_from, &hybrid)
                .unwrap();
        serde_json::to_value(vc).unwrap()
    }

    fn gossip(db: &Database, document: &serde_json::Value) -> StatusIngest {
        handle_status_message(db, &stub_msg(&serde_json::to_vec(document).unwrap())).unwrap()
    }

    fn fresh_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    /// The row held under `list_id`: its issuer, whether bit 7 is set, and
    /// the stored document.
    fn held(db: &Database, list_id: &str) -> Option<(String, bool, Option<serde_json::Value>)> {
        db.conn()
            .query_row(
                "SELECT issuer_did, bits, document FROM credential_status_lists WHERE list_id = ?1",
                rusqlite::params![list_id],
                |r| {
                    let bits: Vec<u8> = r.get(1)?;
                    let document: Option<String> = r.get(2)?;
                    Ok((
                        r.get(0)?,
                        status::get_bit(&bits, 7) == Some(true),
                        document.map(|d| serde_json::from_str(&d).unwrap()),
                    ))
                },
            )
            .ok()
    }

    #[test]
    fn a_list_document_the_issuer_signed_is_applied_and_kept() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let doc = document(&sk, &list_id, "revocation", Some(7), SIGNED_AT);

        assert_eq!(gossip(&db, &doc), StatusIngest::Applied);

        let did = crate::crypto::did::test_did(&sk);
        assert_eq!(
            held(&db, &list_id),
            Some((did.as_str().to_string(), true, Some(doc)))
        );
    }

    fn unverified(outcome: StatusIngest) -> bool {
        matches!(outcome, StatusIngest::IgnoredUnverified(_))
    }

    /// Any peer could otherwise publish any issuer's status list. Zeroing
    /// the bits is the worse direction: a revoked credential silently
    /// returns to accepted.
    #[test]
    fn a_list_document_nobody_signed_is_dropped() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let mut doc = document(&sk, &list_id, "revocation", Some(7), SIGNED_AT);
        doc["proof"][0]["proofValue"] = serde_json::json!("");
        assert!(unverified(gossip(&db, &doc)));
        doc.as_object_mut().unwrap().remove("proof");
        assert!(unverified(gossip(&db, &doc)));
        assert_eq!(held(&db, &list_id), None);
    }

    /// Signed by a key, just not the key of the issuer it names.
    #[test]
    fn a_list_document_signed_by_another_key_is_dropped() {
        let real = issuer_key();
        let impostor = SigningKey::from_bytes(&[9u8; 32]);
        let db = fresh_db();
        let list_id = urn(&real, 1);
        let mut bits = vec![0u8; status::MIN_BITS / 8];
        status::set_bit(&mut bits, 7, true).unwrap();
        let impostor_hybrid =
            alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(impostor.clone());
        let forged = status::status_list_credential(
            &list_id,
            &crate::crypto::did::test_did(&real),
            &["revocation"],
            &bits,
            SIGNED_AT,
            &impostor_hybrid,
        )
        .unwrap();
        assert!(unverified(gossip(
            &db,
            &serde_json::to_value(forged).unwrap()
        )));
        assert_eq!(held(&db, &list_id), None);
    }

    /// The proof covers the bits, the purpose and the date, so none of them
    /// can be edited in flight.
    #[test]
    fn an_altered_list_document_is_dropped() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let doc = document(&sk, &list_id, "revocation", Some(7), SIGNED_AT);
        let cleared = document(&sk, &list_id, "revocation", None, SIGNED_AT);

        let mut bits_swapped = doc.clone();
        bits_swapped["credentialSubject"]["encodedList"] =
            cleared["credentialSubject"]["encodedList"].clone();
        let mut relabelled = doc.clone();
        relabelled["credentialSubject"]["statusPurpose"] = serde_json::json!("suspension");
        let mut redated = doc.clone();
        redated["validFrom"] = serde_json::json!("2030-01-01T00:00:00Z");

        for altered in [bits_swapped, relabelled, redated] {
            assert!(unverified(gossip(&db, &altered)), "{altered}");
        }
        assert_eq!(held(&db, &list_id), None);
    }

    /// Copies are ordered by their signed `validFrom`: a replayed older
    /// copy, or one signed at the same moment, cannot undo a revocation.
    #[test]
    fn a_list_document_no_newer_than_the_copy_held_is_dropped() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let revoked = document(&sk, &list_id, "revocation", Some(7), SIGNED_AT);
        assert_eq!(gossip(&db, &revoked), StatusIngest::Applied);

        for valid_from in ["2026-11-16T09:59:59Z", SIGNED_AT] {
            let cleared = document(&sk, &list_id, "revocation", None, valid_from);
            assert_eq!(gossip(&db, &cleared), StatusIngest::IgnoredNotNewer);
        }
        assert!(held(&db, &list_id).unwrap().1, "still revoked");

        let later = document(&sk, &list_id, "revocation", None, "2026-11-16T10:00:01Z");
        assert_eq!(gossip(&db, &later), StatusIngest::Applied);
        assert!(!held(&db, &list_id).unwrap().1, "the later copy cleared it");
    }

    #[test]
    fn a_list_document_over_the_size_cap_is_dropped() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let sk_hybrid =
            alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(sk.clone());
        let huge = status::status_list_credential(
            &list_id,
            &crate::crypto::did::test_did(&sk),
            &["revocation"],
            &vec![0u8; received_list::MAX_BITS_BYTES + 1],
            SIGNED_AT,
            &sk_hybrid,
        )
        .unwrap();
        let payload = serde_json::to_vec(&huge).unwrap();
        assert!(
            payload.len() < crate::p2p::types::MAX_GOSSIP_MESSAGE_BYTES,
            "the zeros compress, so only the cap stops it"
        );
        assert!(unverified(
            handle_status_message(&db, &stub_msg(&payload)).unwrap()
        ));
        assert_eq!(held(&db, &list_id), None);
    }

    #[test]
    fn a_payload_that_is_not_a_list_document_is_dropped() {
        let db = fresh_db();
        for payload in [
            &b"not json"[..],
            br#"{"issuer":"did:key:zUnknown","version":1,"bits":"AQ"}"#,
        ] {
            assert!(unverified(
                handle_status_message(&db, &stub_msg(payload)).unwrap()
            ));
        }
    }

    /// A peer signing honestly for its own DID still cannot name another
    /// issuer's list: the list id must name the signer, in either form.
    #[test]
    fn a_peer_cannot_write_another_issuers_list() {
        let victim = issuer_key();
        let attacker = SigningKey::from_bytes(&[9u8; 32]);
        let victim_did = crate::crypto::did::test_did(&victim);
        for list_id in [
            urn(&victim, 1),
            format!(
                "https://status.example.org/status-lists/{}/1",
                victim_did.as_str()
            ),
        ] {
            let db = fresh_db();
            let doc = document(&attacker, &list_id, "revocation", None, SIGNED_AT);
            assert_eq!(
                gossip(&db, &doc),
                StatusIngest::IgnoredForeignList,
                "{list_id}"
            );
            assert_eq!(held(&db, &list_id), None);
        }
    }

    /// Hold `list_id` with bit 7 set under `issuer_did`, as local issuance
    /// writes it (`issued_here` = 1) or as a received list (0).
    fn hold(db: &Database, list_id: &str, issuer_did: &str, issued_here: bool) {
        let mut bits = vec![0u8; 16];
        status::set_bit(&mut bits, 7, true).unwrap();
        db.conn()
            .execute(
                "INSERT INTO credential_status_lists \
                 (list_id, issuer_did, bits, bit_length, issued_here) \
                 VALUES (?1, ?2, ?3, 128, ?4)",
                rusqlite::params![list_id, issuer_did, bits, issued_here],
            )
            .unwrap();
    }

    /// A row already held under another issuer is never relabelled, even
    /// when its id is one the signer's own list could carry.
    #[test]
    fn a_list_held_under_another_issuer_is_never_replaced() {
        let signer = issuer_key();
        let db = fresh_db();
        let list_id = urn(&signer, 1);
        let other = "did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK";
        hold(&db, &list_id, other, false);

        let doc = document(&signer, &list_id, "revocation", None, SIGNED_AT);
        assert_eq!(gossip(&db, &doc), StatusIngest::IgnoredForeignList);
        assert_eq!(held(&db, &list_id), Some((other.to_string(), true, None)));
    }

    /// A list this device issues is never replaced from the network, even by
    /// a document its own key signed: its local bits are the source of truth.
    #[test]
    fn a_list_issued_here_is_never_replaced() {
        let local = SigningKey::from_bytes(&[5u8; 32]);
        let local_did = crate::crypto::did::test_did(&local);
        let db = fresh_db();
        let list_id = urn(&local, 1);
        hold(&db, &list_id, local_did.as_str(), true);

        let doc = document(&local, &list_id, "revocation", None, SIGNED_AT);
        assert_eq!(gossip(&db, &doc), StatusIngest::IgnoredIssuedHere);
        assert_eq!(
            held(&db, &list_id),
            Some((local_did.as_str().to_string(), true, None))
        );
    }

    /// A list under this profile's own DID is refused from the network even
    /// before the device holds a row for it: the device is known to issue
    /// lists under that DID.
    #[test]
    fn a_list_of_the_local_issuer_not_yet_held_is_refused() {
        let local = SigningKey::from_bytes(&[5u8; 32]);
        let local_did = crate::crypto::did::test_did(&local);
        let db = fresh_db();
        hold(&db, &urn(&local, 1), local_did.as_str(), true);

        let not_held = urn(&local, 2);
        let doc = document(&local, &not_held, "suspension", None, SIGNED_AT);
        assert_eq!(gossip(&db, &doc), StatusIngest::IgnoredIssuedHere);
        assert_eq!(held(&db, &not_held), None);
    }

    /// An issuer's one list, serving revocation and suspension, lands as
    /// signed under the issuer's hosted URL.
    #[test]
    fn an_issuers_hosted_list_of_both_purposes_is_applied() {
        let sk = issuer_key();
        let did = crate::crypto::did::test_did(&sk);
        let db = fresh_db();
        let list_id = format!("https://status.example.org/status-lists/{}/1", did.as_str());
        let doc = document(&sk, &list_id, "revocation suspension", Some(7), SIGNED_AT);
        assert_eq!(gossip(&db, &doc), StatusIngest::Applied);
        let (_, set, stored) = held(&db, &list_id).expect("held");
        assert!(set);
        assert_eq!(
            stored.expect("document")["credentialSubject"]["statusPurpose"],
            serde_json::json!(["revocation", "suspension"])
        );
    }

    #[test]
    fn a_purpose_no_status_list_carries_is_dropped() {
        let sk = issuer_key();
        let db = fresh_db();
        let list_id = urn(&sk, 1);
        let doc = document(&sk, &list_id, "refresh", Some(7), SIGNED_AT);
        assert!(unverified(gossip(&db, &doc)));
        assert_eq!(held(&db, &list_id), None);
    }
}
