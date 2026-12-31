//! Writing who a profile belongs to into its own database.

use rusqlite::{params, Connection};

use crate::crypto::wallet;
use crate::domain::vc::{Claim, CredentialType, CustomClaim};

/// Record who a new or restored profile belongs to.
pub(crate) fn store_identity(
    conn: &Connection,
    wallet: &wallet::Wallet,
    username: &str,
    display_name: &str,
    account_roles: &str,
    birthdate: Option<&str>,
    activation_state: &str,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address, username, display_name, visibility, account_roles, birthdate, activation_state) \
         VALUES (1, ?1, ?2, ?3, ?4, 'public', ?5, ?6, ?7)",
        params![
            wallet.stake_address,
            wallet.payment_address,
            username,
            display_name,
            account_roles,
            birthdate,
            activation_state
        ],
    )
    .map_err(|e| e.to_string())?;

    // Cache the local did:peer:4 short DID + verified 4-key document.
    cache_local_did(conn, wallet)?;

    // The birthdate doubles as a self-asserted record in the credentials
    // store (VC-first). Local-only — never gossiped.
    if let Some(birthdate) = birthdate {
        issue_birthdate_vc(
            conn,
            &crate::credentials::Issuer::from_wallet(wallet),
            birthdate,
        )?;
    }
    Ok(())
}

pub(crate) fn cache_local_did(conn: &Connection, w: &wallet::Wallet) -> Result<(), String> {
    crate::settings::SettingsStore::set(
        conn,
        crate::settings::registry::keys::IDENTITY_LOCAL_DID,
        w.did.as_str().to_string(),
    )
    .map_err(|e| e.to_string())?;
    crate::crypto::did::store_did_document(conn, w.did_long.as_str()).map_err(|e| e.to_string())?;
    Ok(())
}

/// Record the self-asserted birthdate as a `SelfAssertion` VC (subject =
/// own DID). The credentials table is the canonical local record store;
/// this VC is local-only and must never be announced or exported publicly.
pub(crate) fn issue_birthdate_vc(
    conn: &Connection,
    issuer: &crate::credentials::Issuer,
    birthdate: &str,
) -> Result<(), String> {
    let did = issuer.did();
    let mut properties = serde_json::Map::new();
    properties.insert("birthdate".to_string(), birthdate.into());
    let req = crate::credentials::IssueCredentialRequest {
        credential_type: CredentialType::SelfAssertion,
        subject: did.clone(),
        claim: Claim::Custom(CustomClaim { properties }),
        evidence_refs: vec![],
        expiration_date: None,
        supersedes: None,
        integrity_session_id: None,
        integrity_policy: None,
    };
    let now = crate::clock::now_rfc3339();
    crate::credentials::issue(conn, issuer, &req, &now).map_err(|e| e.to_string())?;
    Ok(())
}
