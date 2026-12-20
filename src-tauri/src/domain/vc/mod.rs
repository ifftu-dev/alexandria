//! Verifiable Credentials.
//!
//! The credential types, canonicalization, signing and verification all live
//! in the `alexandria-verify` crate, which is deliberately I/O-free so that a
//! server — or a third party writing their own verifier — can link it without
//! linking this application. This module re-exports that surface so call sites
//! here are unchanged, and supplies the piece the crate cannot: an
//! implementation of [`VerificationStore`] over the app's SQLite database.

pub use alexandria_verify::vc::*;
pub use alexandria_verify::{NullStore, StoreLookup, VerificationStore};

use alexandria_verify::did::Did;
use rusqlite::{Connection, OptionalExtension};

/// [`VerificationStore`] backed by the local encrypted database.
///
/// Missing rows and failed reads remain distinct. The shared verifier can then
/// return a pending decision instead of treating unavailable status as clean.
pub struct SqliteVerificationStore<'a>(pub &'a Connection);

impl VerificationStore for SqliteVerificationStore<'_> {
    fn did_document(&self, did: &Did) -> StoreLookup<String> {
        match crate::crypto::key_registry::did_document(self.0, did) {
            Ok(Some(long_did)) => StoreLookup::Found(long_did),
            Ok(None) => StoreLookup::Missing,
            Err(_) => StoreLookup::Unavailable,
        }
    }

    /// Any list held locally: this node's own, or one received by gossip
    /// or in a bundle. Suspension is read from here too; the issuer's
    /// `credentials.suspended` bookkeeping is never consulted.
    fn status_list_bits(&self, list_id: &str) -> StoreLookup<Vec<u8>> {
        match self
            .0
            .query_row(
                "SELECT bits FROM credential_status_lists WHERE list_id = ?1",
                rusqlite::params![list_id],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
        {
            Ok(Some(bits)) => StoreLookup::Found(bits),
            Ok(None) => StoreLookup::Missing,
            Err(_) => StoreLookup::Unavailable,
        }
    }

    /// The list `entry` names, counted only when it is held under the
    /// credential's `issuer`: a list held under anyone else says nothing
    /// about this credential. The date is the stored signed document's
    /// `validFrom` (kept as the row's `valid_from`), when a document covers
    /// the bits held; a list this device issues has none between a change
    /// and its next signing.
    fn status_list(
        &self,
        entry: &CredentialStatus,
        issuer: &Did,
    ) -> StoreLookup<alexandria_verify::StatusListEvidence> {
        type Held = (String, Vec<u8>, Option<i64>);
        let row = self
            .0
            .query_row(
                "SELECT issuer_did, bits, \
                        CASE WHEN document IS NOT NULL THEN valid_from END \
                 FROM credential_status_lists WHERE list_id = ?1",
                rusqlite::params![entry.status_list_credential],
                |r| Ok::<Held, _>((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional();
        match row {
            Ok(Some((holder, bits, signed))) if holder == issuer.as_str() => {
                let valid_from = signed
                    .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
                    .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
                StoreLookup::Found(alexandria_verify::StatusListEvidence { bits, valid_from })
            }
            Ok(_) => StoreLookup::Missing,
            Err(_) => StoreLookup::Unavailable,
        }
    }

    fn is_superseded(&self, credential_id: &str) -> StoreLookup<bool> {
        match self.0.query_row(
            "SELECT COUNT(*) FROM credentials WHERE supersedes = ?1",
            rusqlite::params![credential_id],
            |r| r.get::<_, i64>(0),
        ) {
            Ok(count) => StoreLookup::Found(count > 0),
            Err(_) => StoreLookup::Unavailable,
        }
    }

    /// A stored receipt for `credential_hash` (this node's own once its batch
    /// confirmed, or one imported with a bundle) together with the observed
    /// ledger anchor of the transaction it names.
    fn integrity_anchor(&self, credential_hash: &str) -> StoreLookup<anchor::AnchorEvidence> {
        crate::cardano::anchor_queue::evidence(self.0, credential_hash)
    }
}

/// Verify a credential against the local database, checking its device
/// attestation evidence against this build's trust inputs (Apple's root and
/// the network profile's Play Integrity keys).
///
/// Thin convenience over
/// [`alexandria_verify::vc::verify::verify_credential_with_attestation`] for
/// the many call sites that already hold a `&Connection`.
pub fn verify_credential_db(
    db: &Connection,
    credential: &VerifiableCredential,
    verification_time: &str,
    policy: &VerificationPolicy,
) -> VerificationResult {
    verify::verify_credential_with_attestation(
        &SqliteVerificationStore(db),
        credential,
        verification_time,
        policy,
        crate::sentinel::attestation::profile_trust_inputs(),
    )
}

/// The hash stored with a credential and recorded by its anchor:
/// [`anchor::integrity_hash`], BLAKE3 over its JCS-canonical JSON with the
/// proof value cleared.
pub fn integrity_hash_of(vc: &VerifiableCredential) -> Result<String, String> {
    anchor::integrity_hash(vc).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_store_distinguishes_missing_rows_from_failed_queries() {
        let did = Did("did:peer:4zQmMissing00000000000000000000000000000000000000".into());
        let unavailable = Connection::open_in_memory().unwrap();
        let unavailable = SqliteVerificationStore(&unavailable);
        assert!(matches!(
            unavailable.did_document(&did),
            StoreLookup::Unavailable
        ));
        assert_eq!(
            unavailable.status_list_bits("missing"),
            StoreLookup::Unavailable
        );
        assert_eq!(
            unavailable.is_superseded("missing"),
            StoreLookup::Unavailable
        );

        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let available = SqliteVerificationStore(db.conn());
        assert!(matches!(available.did_document(&did), StoreLookup::Missing));
        assert_eq!(available.status_list_bits("missing"), StoreLookup::Missing);
        assert_eq!(
            available.is_superseded("missing"),
            StoreLookup::Found(false)
        );
    }

    /// Verification reports the signed `validFrom` of the stored list that
    /// covers the credential's revocation and suspension bits.
    #[test]
    fn local_verification_carries_the_date_its_status_was_signed() {
        use crate::credentials::fixtures::{sample_request, setup, NOW};
        use crate::credentials::{self, lifecycle, status_list};
        let (db, key, issuer, subject) = setup();
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let policy = VerificationPolicy::default();
        // Not yet signed: the bits are known, the date is not.
        let unsigned = verify_credential_db(db.conn(), &vc, NOW, &policy);
        assert_eq!(unsigned.acceptance_decision, AcceptanceDecision::Accept);
        assert_eq!(unsigned.status_valid_from, None);

        status_list::sign_changed(db.conn(), &key, NOW).unwrap();
        let issued = verify_credential_db(db.conn(), &vc, NOW, &policy);
        assert_eq!(issued.status_valid_from.as_deref(), Some(NOW));

        let revoked_at = "2026-04-13T01:00:00Z";
        lifecycle::revoke(
            db.conn(),
            &issuer,
            vc.id.as_deref().unwrap(),
            "t",
            revoked_at,
        )
        .unwrap();
        status_list::sign_changed(db.conn(), &key, revoked_at).unwrap();
        let result = verify_credential_db(db.conn(), &vc, revoked_at, &policy);
        assert!(result.revoked);
        assert_eq!(result.status_valid_from.as_deref(), Some(revoked_at));
    }

    /// A list held under another issuer says nothing about this
    /// credential, so its bits are not read for it.
    #[test]
    fn a_list_held_under_another_issuer_does_not_count() {
        use crate::credentials::fixtures::{sample_request, setup, NOW};
        let (db, key, _, subject) = setup();
        let vc = crate::credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        db.conn()
            .execute(
                "UPDATE credential_status_lists SET issuer_did = 'did:peer:4zQmOther0000000000000000000000000000000000000000'",
                [],
            )
            .unwrap();
        let result = verify_credential_db(db.conn(), &vc, NOW, &VerificationPolicy::default());
        assert_eq!(result.acceptance_decision, AcceptanceDecision::Pending);
        assert_eq!(
            result.pending_reasons,
            vec![
                VerificationPendingReason::StatusListMissing,
                VerificationPendingReason::SuspensionListMissing
            ]
        );
    }
}
