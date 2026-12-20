//! Sharing one credential (§14.20.5): the share file, the share link and
//! the preview.
//!
//! The share file is [`bundle::export`] of the one credential, so a list the
//! device issues is signed as the share is made and any other list goes as
//! its issuer signed it. The share carries no signature by the holder: it
//! shows that a credential is genuine and what its status was, not who holds
//! it.
//!
//! The preview opens that exact file the way a checker's tool does, through
//! the verification library's bundle module, so the learner sees the verdict
//! the checker will get.

use alexandria_verify::org::OrgDescriptor;
use alexandria_verify::share_link;
use rusqlite::Connection;

use super::{bundle, disclosure, store, trust, CredentialError, Issuer};
use crate::domain::credential_share::{CredentialShare, LinkWithheld, SharePreview};
use crate::domain::vc::verify::verify_credential_with_attestation;
use crate::domain::vc::{
    AcceptanceDecision, VerificationPendingReason, VerificationPolicy, VerificationResult,
};

/// The longest share link offered, in characters.
///
/// Sized so a hybrid-signed credential (`eddsa-jcs-2022` + `mldsa65-jcs-2024`)
/// together with its two signed status lists and device attestation evidence
/// still fits inside a browser URL `#fragment` (which is never sent over HTTP).
/// The share file remains the fallback for oversized bundles or mail/chat
/// clients that truncate long URLs.
pub const MAX_LINK_CHARS: usize = 32_000;

/// Prepare a share for the credential `credential_id` names, as of `now`.
///
/// `signer` signs the device's own status lists for the share file.
/// `verify_page` is the network profile's verify page address; without one
/// no link is offered. `descriptor` is the organisation descriptor of the
/// domain the issuer names, when the caller resolved it, so the preview
/// states organisation backing as a checker that looks the domain up would.
///
/// Preparation enforces current disclosure restrictions but never records a
/// disclosure history entry; history is only recorded after a confirmed
/// delivery action (copy, export/download initiation, or share-sheet handoff).
pub fn share(
    conn: &Connection,
    credential_id: &str,
    signer: &Issuer,
    now: &str,
    verify_page: Option<&str>,
    descriptor: Option<&OrgDescriptor>,
) -> Result<CredentialShare, CredentialError> {
    disclosure::ensure_can_share_full(conn, credential_id)?;
    let share_file = bundle::export(conn, &[credential_id.to_string()], signer, now)?;
    let preview = preview(&share_file, now, descriptor)?;
    let effective_verify_page = if disclosure::share_links_allowed(conn)? {
        verify_page
    } else {
        None
    };
    let (link, link_withheld) = match offer_link(effective_verify_page, &share_file) {
        Ok(link) => (Some(link), None),
        Err(withheld) => (None, Some(withheld)),
    };
    Ok(CredentialShare {
        share_file,
        link,
        link_withheld,
        preview,
    })
}

/// The share file opened and verified as a checker's tool would.
fn preview(
    share_file: &str,
    now: &str,
    descriptor: Option<&OrgDescriptor>,
) -> Result<SharePreview, CredentialError> {
    let value = store::parse_credential_payload(share_file)?;
    let opened = bundle::open_bundle(&value)?.ok_or(CredentialError::NotABundle)?;
    let [credential] = opened.credentials.as_slice() else {
        return Err(CredentialError::MalformedBundle(
            "a share file holds exactly one credential".into(),
        ));
    };
    let result = verify_credential_with_attestation(
        &opened.store,
        credential,
        now,
        &VerificationPolicy::default(),
        bundle::attestation_trust(),
    );
    let trust = trust::trust_view(
        &opened.store,
        bundle::attestation_trust(),
        credential,
        now,
        &bundle::network_id(),
        None,
        descriptor,
    );
    Ok(SharePreview {
        issuer_status_missing: issuer_status_missing(&result),
        result,
        trust,
    })
}

/// Pending only because the device has not received the issuer's signed
/// status: every pending reason is a missing list. The export leaves out a
/// list the device does not hold, so a missing list in the share is one the
/// device lacks, and sharing again once it arrives settles the result. Any
/// other reason would still be pending then.
fn issuer_status_missing(result: &VerificationResult) -> bool {
    result.acceptance_decision == AcceptanceDecision::Pending
        && !result.pending_reasons.is_empty()
        && result.pending_reasons.iter().all(|reason| {
            matches!(
                reason,
                VerificationPendingReason::StatusListMissing
                    | VerificationPendingReason::SuspensionListMissing
            )
        })
}

/// The share link for `share_file`, or why none is offered.
fn offer_link(verify_page: Option<&str>, share_file: &str) -> Result<String, LinkWithheld> {
    let page = verify_page.ok_or(LinkWithheld::NoVerifyPage)?;
    let link = share_link::link(page, share_file.as_bytes());
    if link.len() > MAX_LINK_CHARS {
        return Err(LinkWithheld::TooLong {
            length: link.len(),
            limit: MAX_LINK_CHARS,
        });
    }
    Ok(link)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fixtures::{
        gossip_to, holder_of, sample_request, setup, test_key, NOW,
    };
    use crate::credentials::{self, lifecycle, status_list};
    use crate::domain::credential_share::LinkWithheld;
    use crate::domain::vc::{
        AcceptanceDecision, VerifiableCredential, VerificationPendingReason, VerificationPolicy,
        VerificationResult,
    };
    use alexandria_verify::bundle::CredentialBundle;

    const PAGE: &str = "https://verify.example/check";

    /// What a checker's tool makes of a share file: the library opens it and
    /// verifies its one credential.
    fn checked(share: &CredentialShare) -> VerificationResult {
        let opened = alexandria_verify::bundle::open(share.share_file.as_bytes()).unwrap();
        assert_eq!(opened.credentials.len(), 1);
        opened.verify(NOW, &VerificationPolicy::default()).remove(0)
    }

    fn carried(share: &CredentialShare) -> CredentialBundle {
        serde_json::from_str(&share.share_file).unwrap()
    }

    fn id(vc: &VerifiableCredential) -> &str {
        vc.id.as_deref().unwrap()
    }

    #[test]
    fn an_issued_credential_shared_and_opened_by_the_library_is_accepted() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, None, None).unwrap();

        assert_eq!(
            checked(&share).acceptance_decision,
            AcceptanceDecision::Accept
        );
        // The issuer's document once, not again in the credential and in
        // each of its two lists.
        let document = vc.issuer_did_document.as_deref().unwrap();
        assert_eq!(share.share_file.matches(document).count(), 1);
        let preview = &share.preview;
        assert_eq!(
            preview.result.acceptance_decision,
            AcceptanceDecision::Accept
        );
        assert_eq!(preview.result.credential_id, id(&vc));
        // The device's own lists are signed as the share is made.
        assert_eq!(preview.result.status_valid_from.as_deref(), Some(NOW));
        assert_eq!(preview.trust.issuer.as_ref(), Some(&issuer));
        assert!(!preview.issuer_status_missing);
    }

    #[test]
    fn a_revoked_credential_shared_is_rejected() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::revoke(db.conn(), &issuer, id(&vc), "test", NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, None, None).unwrap();

        let result = checked(&share);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Reject);
        assert!(result.revoked);
        assert_eq!(
            share.preview.result.acceptance_decision,
            AcceptanceDecision::Reject
        );
        assert!(!share.preview.issuer_status_missing);
    }

    #[test]
    fn a_credential_whose_list_the_device_lacks_is_pending_and_the_preview_says_why() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let holder = holder_of(&db, &key, &vc);
        holder
            .conn()
            .execute("DELETE FROM credential_status_lists", [])
            .unwrap();

        let holder_key = Issuer::from_key(test_key("holder"));
        let share = share(holder.conn(), id(&vc), &holder_key, NOW, None, None).unwrap();

        let missing = vec![
            VerificationPendingReason::StatusListMissing,
            VerificationPendingReason::SuspensionListMissing,
        ];
        let result = checked(&share);
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(result.pending_reasons, missing);
        let preview = &share.preview;
        assert_eq!(
            preview.result.acceptance_decision,
            AcceptanceDecision::Pending
        );
        assert_eq!(preview.result.pending_reasons, missing);
        assert!(preview.issuer_status_missing);
    }

    /// The preview blames the missing issuer status only when nothing else
    /// is pending: a share that would still be pending once the lists arrive
    /// must not promise that sharing again fixes it.
    #[test]
    fn issuer_status_is_missing_only_when_every_pending_reason_is_a_missing_list() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let holder = holder_of(&db, &key, &vc);
        holder
            .conn()
            .execute("DELETE FROM credential_status_lists", [])
            .unwrap();
        let holder_key = Issuer::from_key(test_key("holder"));
        let mut result = share(holder.conn(), id(&vc), &holder_key, NOW, None, None)
            .unwrap()
            .preview
            .result;
        assert!(issuer_status_missing(&result));

        result
            .pending_reasons
            .push(VerificationPendingReason::IssuerKeyMissing);
        assert!(!issuer_status_missing(&result));

        result.pending_reasons = vec![
            VerificationPendingReason::StatusListMissing,
            VerificationPendingReason::SuspensionListUnavailable,
        ];
        assert!(!issuer_status_missing(&result));

        result.pending_reasons.clear();
        assert!(!issuer_status_missing(&result));
    }

    /// A holder shares what the issuer signed, byte for byte, and nothing of
    /// its own.
    #[test]
    fn a_credential_from_another_issuer_carries_that_issuers_signed_lists_only() {
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let signed = status_list::sign_changed(db.conn(), &key, NOW).unwrap();
        let holder = crate::db::Database::open_in_memory().unwrap();
        holder.run_migrations().unwrap();
        for document in &signed {
            gossip_to(&holder, document);
        }
        credentials::receive::receive(holder.conn(), &vc, NOW).unwrap();
        // The holder issues its own credential, so it has lists of its own.
        let holder_key = Issuer::from_key(test_key("holder"));
        let own = credentials::issue(
            holder.conn(),
            &holder_key,
            &sample_request(holder_key.did().clone()),
            NOW,
        )
        .unwrap();
        status_list::sign_changed(holder.conn(), &holder_key, NOW).unwrap();

        let share = share(holder.conn(), id(&vc), &holder_key, NOW, None, None).unwrap();

        let canonical = |documents: &[VerifiableCredential]| {
            let mut texts: Vec<String> = documents
                .iter()
                .map(|d| serde_json_canonicalizer::to_string(d).unwrap())
                .collect();
            texts.sort();
            texts
        };
        let bundle = carried(&share);
        // Each list refers to its issuer's one document in the file.
        assert_eq!(bundle.did_documents.len(), 1);
        let lists: Vec<VerifiableCredential> = bundle
            .status_list_credentials
            .into_iter()
            .map(|mut list| {
                assert_eq!(list.issuer_did_document.as_deref(), Some(issuer.as_str()));
                list.issuer_did_document = Some(bundle.did_documents[0].clone());
                list
            })
            .collect();
        assert_eq!(canonical(&lists), canonical(&signed));
        assert!(lists.iter().all(|list| list.issuer.id() == &issuer));
        assert!(!share.share_file.contains(holder_key.did().as_str()));
        assert!(!share.share_file.contains(id(&own)));
        assert_eq!(
            checked(&share).acceptance_decision,
            AcceptanceDecision::Accept
        );
    }

    /// Writes the share files other repositories' tests read into the
    /// directory `ALEXANDRIA_WRITE_SHARE_FILES` names, as this device writes
    /// them: one credential with only its revocation list held, one with both
    /// lists, and one from an assessment, which carries a coverage statement.
    #[test]
    #[ignore = "writes fixtures for another repository"]
    fn write_share_file_fixtures() {
        let Ok(dir) = std::env::var("ALEXANDRIA_WRITE_SHARE_FILES") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let write = |name: &str, share_file: &str| {
            std::fs::write(dir.join(format!("{name}.json")), format!("{share_file}\n")).unwrap();
        };

        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        write(
            "two-lists",
            &share(db.conn(), id(&vc), &key, NOW, None, None)
                .unwrap()
                .share_file,
        );

        let holder = holder_of(&db, &key, &vc);
        let suspension = vc
            .status_entries()
            .iter()
            .find(|entry| entry.status_purpose == "suspension")
            .map(|entry| entry.status_list_credential.clone())
            .unwrap();
        holder
            .conn()
            .execute(
                "DELETE FROM credential_status_lists WHERE list_id = ?1",
                [&suspension],
            )
            .unwrap();
        let holder_key = Issuer::from_key(test_key("holder"));
        write(
            "one-list",
            &share(holder.conn(), id(&vc), &holder_key, NOW, None, None)
                .unwrap()
                .share_file,
        );

        let (db, key, _, subject) = setup();
        crate::credentials::fixtures::assessed(db.conn(), "seen", false, 3, 3);
        let mut request = sample_request(subject);
        request.integrity_session_id = Some("seen".into());
        let vc = credentials::issue(db.conn(), &key, &request, NOW).unwrap();
        write(
            "assessed-two-lists",
            &share(db.conn(), id(&vc), &key, NOW, None, None)
                .unwrap()
                .share_file,
        );
    }

    #[test]
    fn a_device_holding_several_credentials_shares_only_the_chosen_one_and_its_lists() {
        let (db, key, _, subject) = setup();
        let chosen =
            credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        credentials::issue(db.conn(), &key, &sample_request(subject.clone()), NOW).unwrap();
        let other = Issuer::from_key(test_key("other issuer"));
        let elsewhere =
            credentials::issue(db.conn(), &other, &sample_request(subject), NOW).unwrap();

        let share = share(db.conn(), id(&chosen), &key, NOW, None, None).unwrap();

        let bundle = carried(&share);
        let ids: Vec<_> = bundle.credentials.iter().map(|vc| vc.id.clone()).collect();
        assert_eq!(ids, vec![chosen.id.clone()]);
        let mut lists: Vec<_> = bundle
            .status_list_credentials
            .iter()
            .map(|list| list.id.clone().unwrap())
            .collect();
        lists.sort();
        let mut named: Vec<_> = chosen
            .status_entries()
            .iter()
            .map(|entry| entry.status_list_credential.clone())
            .collect();
        named.sort();
        assert_eq!(lists, named);
        for entry in elsewhere.status_entries() {
            assert!(!share.share_file.contains(&entry.status_list_credential));
        }
    }

    #[test]
    fn default_profile_withholds_public_share_link_until_opted_in() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, Some(PAGE), None).unwrap();

        assert_eq!(share.link, None);
        assert_eq!(share.link_withheld, Some(LinkWithheld::NoVerifyPage));
        assert_eq!(
            checked(&share).acceptance_decision,
            AcceptanceDecision::Accept
        );
    }

    #[test]
    fn the_link_decodes_to_the_exact_share_file() {
        let (db, key, _, subject) = setup();
        crate::settings::SettingsStore::set(
            db.conn(),
            disclosure::settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED,
            true,
        )
        .unwrap();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, Some(PAGE), None).unwrap();

        let link = share.link.as_deref().expect("a link");
        assert!(link.starts_with(&format!("{PAGE}#")), "{link}");
        assert!(link.len() <= MAX_LINK_CHARS);
        assert_eq!(
            alexandria_verify::share_link::decode_link(link).unwrap(),
            share.share_file.as_bytes()
        );
        assert_eq!(share.link_withheld, None);
    }

    /// A credential too large for a link is still shared, as the file.
    #[test]
    fn a_share_file_over_the_limit_gets_no_link() {
        let (db, key, _, subject) = setup();
        crate::settings::SettingsStore::set(
            db.conn(),
            disclosure::settings::PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED,
            true,
        )
        .unwrap();
        let mut request = sample_request(subject);
        // Hex digests, which compress about half, so the link outgrows the
        // limit.
        request.evidence_refs = (0u32..1200)
            .map(|i| format!("urn:x:{}", blake3::hash(&i.to_le_bytes()).to_hex()))
            .collect();
        let vc = credentials::issue(db.conn(), &key, &request, NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, Some(PAGE), None).unwrap();

        assert_eq!(share.link, None);
        let Some(LinkWithheld::TooLong { length, limit }) = share.link_withheld else {
            panic!("{:?}", share.link_withheld);
        };
        assert_eq!(limit, MAX_LINK_CHARS);
        assert!(length > limit);
        assert_eq!(
            length,
            alexandria_verify::share_link::link(PAGE, share.share_file.as_bytes()).len()
        );
        assert_eq!(
            checked(&share).acceptance_decision,
            AcceptanceDecision::Accept
        );
    }

    #[test]
    fn no_link_is_offered_when_the_profile_names_no_verify_page() {
        let (db, key, _, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();

        let share = share(db.conn(), id(&vc), &key, NOW, None, None).unwrap();

        assert_eq!(share.link, None);
        assert_eq!(share.link_withheld, Some(LinkWithheld::NoVerifyPage));
    }
}
