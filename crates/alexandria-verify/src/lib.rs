//! Alexandria credential verification.
//!
//! Everything needed to decide whether an Alexandria credential is genuine:
//! the VC envelope types, JCS canonicalization, the Data Integrity proof set
//! (`DataIntegrityProof`, cryptosuites `eddsa-jcs-2022` and `mldsa65-jcs-2024`),
//! `did:peer:4` four-key resolution, and Bitstring Status List revocation and
//! suspension. Around them sit the checks a reader makes of what a credential
//! says: device attestation evidence ([`attestation`]), organisation backing
//! ([`org`]), the coverage statement registry ([`coverage`]), the issuance
//! policy rule an issuer and a hosted service share ([`policy`]), the evidence
//! entry naming the credential a role credential was issued on
//! ([`assessed`]), and answer custody with the evidence entry naming a hosted
//! attempt ([`custody`]).
//!
//! The crate performs no I/O. Verification needs to consult persistent state
//! in four places — the long-form `did:peer:4` document for an issuer whose
//! short-form DID is referenced without an attached document, a status list's
//! bits (revocation and suspension alike), whether something supersedes the
//! credential, and an observed ledger anchor of its hash — and each of those
//! arrives through [`VerificationStore`] rather than a database handle or a
//! chain client. Callers implement the trait over whatever they have:
//! SQLite in the app, a credential bundle in the CLI, Postgres on a server.
//!
//! That indirection is the point. A verifier should link a signature checker,
//! not an application.

pub mod access;
pub mod assessed;
pub mod attestation;
pub mod bundle;
pub mod course;
pub mod course_staff;
pub mod coverage;
pub mod custody;
pub mod did;
pub mod exchange;
pub mod governance;
pub mod hash;
pub mod integrity;
pub mod json;
pub mod org;
pub mod policy;
pub mod qualification;
pub mod record_export;
pub mod share_link;
pub mod talent;
pub mod trust;
pub mod vc;

pub(crate) mod time;

pub use did::{Did, DidError, IdentityPublicKeys, VerificationMethodRef};

/// Persistent state that verification consults.
///
/// Every method distinguishes a known value, a confirmed missing value, and an
/// unavailable lookup. Verification must never turn missing status evidence or
/// a storage failure into a clean active credential.
pub trait VerificationStore {
    /// The long-form `did:peer:4` (`did:peer:4zQm...:z...`) document for a
    /// short-form `did:peer:4zQm...`, if the store holds one.
    ///
    /// The verifier always recomputes the SHA2-256 multihash of the returned
    /// document against `did`, so a tampered store entry can never substitute
    /// different keys.
    fn did_document(&self, did: &Did) -> StoreLookup<String>;

    /// Raw bits of a known status list, whatever its purposes. Suspension is
    /// read from here too: a credential's suspension entry names a list that
    /// serves `suspension`, and the bit at that entry's index is the only
    /// suspension state verification reads.
    fn status_list_bits(&self, list_id: &str) -> StoreLookup<Vec<u8>>;

    /// The list a credential's status `entry` names, as evidence about a
    /// credential `issuer` issued: its bits and, when the store knows it, the
    /// `validFrom` its issuer signed.
    ///
    /// This is what verification reads. Stores that hold lists by id alone
    /// keep the default, which is [`Self::status_list_bits`] with no date. A
    /// store whose lists came from an untrusted party overrides it to count a
    /// list only for the credentials whose issuer signed it, as
    /// [`bundle::BundleStore`] does.
    fn status_list(
        &self,
        entry: &vc::CredentialStatus,
        _issuer: &Did,
    ) -> StoreLookup<StatusListEvidence> {
        match self.status_list_bits(&entry.status_list_credential) {
            StoreLookup::Found(bits) => StoreLookup::Found(StatusListEvidence {
                bits,
                valid_from: None,
            }),
            StoreLookup::Missing => StoreLookup::Missing,
            StoreLookup::Unavailable => StoreLookup::Unavailable,
        }
    }

    /// Whether a locally-held credential supersedes this one.
    fn is_superseded(&self, credential_id: &str) -> StoreLookup<bool>;

    /// The anchor receipt for `credential_hash` and the caller's ledger
    /// observation of the transaction it names (spec §11.3.1), if both are
    /// known. The verifier folds the receipt from the recomputed hash and
    /// checks root, transaction, issuer and required signer before trusting
    /// it.
    ///
    /// Stores that know nothing about anchors keep the default: `Missing`, so
    /// `integrityAnchored` is false.
    fn integrity_anchor(&self, _credential_hash: &str) -> StoreLookup<vc::anchor::AnchorEvidence> {
        StoreLookup::Missing
    }
}

/// Result of consulting verification state supplied by a caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreLookup<T> {
    Found(T),
    Missing,
    Unavailable,
}

/// A status list as verification reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusListEvidence {
    /// The decoded bitstring, most significant bit first.
    pub bits: Vec<u8>,
    /// The `validFrom` of the signed list document the bits came from, when
    /// the store holds one: the time its issuer stood behind this status.
    pub valid_from: Option<String>,
}

/// A store that knows nothing.
///
/// Use it to verify a credential purely on its own contents — the signatures,
/// the expiry, and its attached or long-form `did:peer:4` document. A
/// credential that references a status list or omits its issuer document
/// remains pending because this store cannot supply them.
pub struct NullStore;

impl VerificationStore for NullStore {
    fn did_document(&self, _did: &Did) -> StoreLookup<String> {
        StoreLookup::Missing
    }
    fn status_list_bits(&self, _list_id: &str) -> StoreLookup<Vec<u8>> {
        StoreLookup::Missing
    }
    fn is_superseded(&self, _credential_id: &str) -> StoreLookup<bool> {
        StoreLookup::Missing
    }
}
