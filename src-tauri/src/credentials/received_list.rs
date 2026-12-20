//! Status lists this device receives from the network, by gossip or by fetch.
//!
//! Both paths hand the issuer's signed `BitstringStatusListCredential` to
//! [`apply`], which checks it the way a verifier checks a fetched list
//! ([`status::verify_fetched_list`]) and keeps the document verbatim beside
//! its decoded bits, so the device has something signed to export.
//!
//! Copies of a list are ordered by their own signed `validFrom` and nothing
//! else. A list held under another issuer is never replaced, and neither is a
//! list this device issues: its own bits are the source of truth for it.

use rusqlite::{params, Connection, OptionalExtension};

use super::CredentialError;
use crate::crypto::did::Did;
use crate::domain::vc::{
    status, VerifiableCredential, STATUS_PURPOSE_REVOCATION, STATUS_PURPOSE_SUSPENSION,
};

/// Ceiling on a decoded status bitmap: the verification library's.
///
/// 1 MiB is 8.4 million credentials in one list, far past any real issuer,
/// and the list arrives from the network with nothing else bounding it.
pub(crate) const MAX_BITS_BYTES: usize = status::MAX_DECODED_BYTES;

/// What the list is supposed to be: the list a credential's status entry
/// names, or, for a gossiped list with no credential behind it, what the
/// document claims for itself.
#[derive(Debug, Clone, Copy)]
pub struct ListReference<'a> {
    pub list_id: &'a str,
    pub issuer: &'a Did,
    pub status_purpose: &'a str,
}

/// What [`apply`] did with one list document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusIngest {
    Applied,
    /// The copy already held was signed at the same time or later.
    IgnoredNotNewer,
    /// The list id does not name the issuer, or the list is held under
    /// another issuer. A signer speaks only for its own lists.
    IgnoredForeignList,
    /// This device issues the list.
    IgnoredIssuedHere,
    /// The document fails the check a fetched list gets: not signed by the
    /// issuer, altered, not the list referenced, a purpose this device does
    /// not recognise, or over the size cap.
    IgnoredUnverified(String),
}

/// Check `document` against `reference` and, if it is the issuer's and newer
/// than the copy held, store it.
///
/// Applied only when all of these hold: the list id names the issuer (URL
/// or URN form), the issuer is not this profile, the document is that list,
/// issued and signed by that issuer, declaring the referenced purpose among
/// its own, which is one this device recognises, its bitmap is within [`MAX_BITS_BYTES`], and its
/// `validFrom` is later than the copy held. The ordering and ownership
/// checks run before the signature, so a replayed old document costs
/// nothing.
///
/// `local` is this profile's DID when the caller knows it. Without it, an
/// issuer this device issues any list under is taken as this profile.
pub fn apply(
    conn: &Connection,
    reference: ListReference<'_>,
    document: &VerifiableCredential,
    local: Option<&Did>,
    now: &str,
) -> Result<StatusIngest, CredentialError> {
    let ListReference {
        list_id,
        issuer,
        status_purpose,
    } = reference;
    if ![STATUS_PURPOSE_REVOCATION, STATUS_PURPOSE_SUSPENSION].contains(&status_purpose) {
        return Ok(StatusIngest::IgnoredUnverified(format!(
            "status purpose {status_purpose:?} is not one a status list may carry"
        )));
    }
    if !status::list_names_issuer(list_id, issuer) {
        return Ok(StatusIngest::IgnoredForeignList);
    }
    if is_local(conn, issuer, local)? {
        return Ok(StatusIngest::IgnoredIssuedHere);
    }
    let Ok(valid_from) = chrono::DateTime::parse_from_rfc3339(&document.valid_from) else {
        return Ok(StatusIngest::IgnoredUnverified(
            "validFrom is not a date".into(),
        ));
    };
    let valid_from = valid_from.timestamp();

    let held: Option<(String, bool, Option<i64>)> = conn
        .query_row(
            "SELECT issuer_did, issued_here, valid_from FROM credential_status_lists \
             WHERE list_id = ?1",
            params![list_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((holder, issued_here, held_from)) = held {
        if holder != issuer.as_str() {
            return Ok(StatusIngest::IgnoredForeignList);
        }
        if issued_here {
            return Ok(StatusIngest::IgnoredIssuedHere);
        }
        if held_from.is_some_and(|held_from| valid_from <= held_from) {
            return Ok(StatusIngest::IgnoredNotNewer);
        }
    }

    let bits = match status::verify_fetched_list(document, list_id, issuer, status_purpose) {
        Ok(bits) => bits,
        Err(error) => return Ok(StatusIngest::IgnoredUnverified(error.to_string())),
    };
    if bits.len() > MAX_BITS_BYTES {
        return Ok(StatusIngest::IgnoredUnverified(format!(
            "status list bitmap is {} bytes, over the {MAX_BITS_BYTES}-byte cap",
            bits.len()
        )));
    }
    // Kept as checked: the stored text is the document whose proof verified.
    let stored = serde_json::to_string(document)?;
    let written = conn.execute(
        "INSERT INTO credential_status_lists \
         (list_id, issuer_did, version, bits, bit_length, updated_at, \
          valid_from, document, issued_here) \
         VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, 0) \
         ON CONFLICT(list_id) DO UPDATE SET \
            bits = excluded.bits, \
            bit_length = excluded.bit_length, \
            updated_at = excluded.updated_at, \
            valid_from = excluded.valid_from, \
            document = excluded.document \
         WHERE credential_status_lists.issuer_did = excluded.issuer_did \
           AND credential_status_lists.issued_here = 0 \
           AND (credential_status_lists.valid_from IS NULL \
                OR excluded.valid_from > credential_status_lists.valid_from)",
        params![
            list_id,
            issuer.as_str(),
            bits,
            (bits.len() as i64) * 8,
            now,
            valid_from,
            stored,
        ],
    )?;
    Ok(if written == 0 {
        StatusIngest::IgnoredNotNewer
    } else {
        StatusIngest::Applied
    })
}

/// Whether `issuer` is this profile: the DID the caller knows as its own, or
/// one this device issues a list under. A genuine older copy of its own list
/// could otherwise be replayed over a later revocation.
fn is_local(conn: &Connection, issuer: &Did, local: Option<&Did>) -> Result<bool, CredentialError> {
    if local == Some(issuer) {
        return Ok(true);
    }
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM credential_status_lists \
         WHERE issuer_did = ?1 AND issued_here = 1)",
        params![issuer.as_str()],
        |r| r.get(0),
    )?)
}
