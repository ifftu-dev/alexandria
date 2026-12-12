//! The `key_registry` table: cached long-form `did:peer:4` documents keyed by
//! their short-form `did:peer:4zQm...` identifier.
//!
//! Because a short-form `did:peer:4` is the SHA2-256 multihash of its encoded
//! key document, storing a document here never introduces trust-on-first-use:
//! writes verify the hash before storing and readers re-verify the hash before
//! using any key.

use alexandria_verify::did::{long_to_short, Did, DidError, IdentityPublicKeys};
use ed25519_dalek::VerifyingKey;
use rusqlite::OptionalExtension;

/// Failures reading or storing `did:peer:4` documents.
#[derive(Debug, thiserror::Error)]
pub enum KeyRegistryError {
    #[error("db error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("invalid did:peer:4 document: {0}")]
    InvalidDid(#[from] DidError),
}

/// The long-form `did:peer:4` stored for `did`, if known. `Ok(None)` when absent.
pub fn did_document(
    db: &rusqlite::Connection,
    did: &Did,
) -> Result<Option<String>, KeyRegistryError> {
    let row = db
        .query_row(
            "SELECT long_did FROM key_registry WHERE did = ?1",
            rusqlite::params![did.as_str()],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(row)
}

/// Validate `long_did` (SHA2-256 multihash + all 4 Multikey entries) and store
/// it under its short-form `did:peer:4zQm...` identifier. Idempotent.
pub fn store_did_document(
    db: &rusqlite::Connection,
    long_did: &str,
) -> Result<Did, KeyRegistryError> {
    let long = Did(long_did.to_string());
    let _ = IdentityPublicKeys::from_long_did(&long)?;
    let short = long_to_short(long_did)?;
    db.execute(
        "INSERT OR IGNORE INTO key_registry (did, long_did) VALUES (?1, ?2)",
        rusqlite::params![short.as_str(), long_did],
    )?;
    Ok(short)
}

/// Resolve all four hash-verified public keys for `did` (either long-form
/// directly, or short-form via the local `key_registry` cache).
pub fn resolve_identity(
    db: &rusqlite::Connection,
    did: &Did,
) -> Result<Option<IdentityPublicKeys>, KeyRegistryError> {
    if alexandria_verify::did::is_long_peer_did_4(did.as_str()) {
        return Ok(Some(IdentityPublicKeys::from_long_did(did)?));
    }
    let Some(long_did) = did_document(db, did)? else {
        return Ok(None);
    };
    Ok(Some(IdentityPublicKeys::from_long_did_matching_short(
        did, &long_did,
    )?))
}

/// Resolve the `#key-ed25519` verifying key for `did` from the local cache
/// (or directly when `did` is long-form).
pub fn resolve_ed25519(
    db: &rusqlite::Connection,
    did: &Did,
) -> Result<Option<VerifyingKey>, KeyRegistryError> {
    Ok(resolve_identity(db, did)?.map(|keys| keys.ed25519))
}

/// Resolve the `#key-ed25519` verifying key for `did` from an attached long-form
/// document (verified against `did`), a long-form `did`, or the local `key_registry`.
pub fn resolve_ed25519_with_doc(
    db: &rusqlite::Connection,
    did: &Did,
    attached_long_did: Option<&str>,
) -> Result<VerifyingKey, KeyRegistryError> {
    if attached_long_did.is_some() || alexandria_verify::did::is_long_peer_did_4(did.as_str()) {
        return Ok(IdentityPublicKeys::resolve_from_did_or_doc(did, attached_long_did)?.ed25519);
    }
    resolve_ed25519(db, did)?.ok_or_else(|| {
        KeyRegistryError::InvalidDid(alexandria_verify::did::DidError::InvalidFormat(format!(
            "no verified did:peer:4 document cached for {}",
            did.as_str()
        )))
    })
}

/// Find a cached short `did:peer:4` whose hash-verified `key_registry` document
/// commits to `verifying_key`.
pub fn find_did_by_ed25519(
    db: &rusqlite::Connection,
    verifying_key: &VerifyingKey,
) -> Result<Option<Did>, KeyRegistryError> {
    let mut stmt = db.prepare("SELECT did, long_did FROM key_registry")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (short_did, long_did) = row?;
        let short = Did(short_did);
        if let Ok(identity) = IdentityPublicKeys::from_long_did_matching_short(&short, &long_did) {
            if identity.ed25519 == *verifying_key {
                return Ok(Some(short));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use alexandria_verify::vc::sign::HybridSigningKey;
    use ed25519_dalek::SigningKey;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("open db");
        db.run_migrations().expect("migrate");
        db
    }

    #[test]
    fn a_stored_did_peer_4_document_round_trips_and_resolves() {
        let db = test_db();
        let key = HybridSigningKey::from_ed25519_derived(SigningKey::from_bytes(&[7; 32]));
        let short = store_did_document(db.conn(), key.long_did().as_str()).unwrap();
        assert_eq!(&short, key.short_did());
        assert_eq!(
            did_document(db.conn(), &short).unwrap().as_deref(),
            Some(key.long_did().as_str())
        );
        let resolved = resolve_identity(db.conn(), &short)
            .unwrap()
            .expect("resolved");
        assert_eq!(resolved, *key.identity_keys());
    }

    #[test]
    fn an_unknown_did_has_no_stored_document() {
        let db = test_db();
        let missing = HybridSigningKey::from_ed25519_derived(SigningKey::from_bytes(&[9; 32]))
            .short_did()
            .clone();
        assert!(did_document(db.conn(), &missing).unwrap().is_none());
    }

    #[test]
    fn a_malformed_or_legacy_did_cannot_be_written() {
        let db = test_db();
        for bad in [
            "",
            "did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT",
            "did:peer:4zQmInvalid",
        ] {
            assert!(store_did_document(db.conn(), bad).is_err());
            let sql_refused = db.conn().execute(
                "INSERT INTO key_registry (did, long_did) VALUES ('did:peer:4zQmTest', ?1)",
                [bad],
            );
            assert!(
                sql_refused.is_err(),
                "row with long_did {bad:?} was written"
            );
        }
    }
}
