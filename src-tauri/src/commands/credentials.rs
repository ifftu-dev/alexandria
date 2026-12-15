//! IPC commands for Verifiable Credentials.
//!
//! The handlers are thin adapters over [`crate::credentials`]: they read
//! the profile's [`Issuer`] from the keystore where one is needed, run the
//! credential operation on the profile database, and publish status lists
//! and sync organisations afterwards.

use crate::clock::now_rfc3339;
use crate::profile::scope::ProfileState as State;

use crate::cardano::anchor_queue;
use crate::credentials::{
    self, bundle, disclosure, lifecycle, share, status_list, store, IssueCredentialRequest, Issuer,
};
use crate::db::executor::DatabaseWorkload;
use crate::domain::credential_anchor::CredentialAnchorState;
use crate::domain::credential_share::CredentialShare;
use crate::domain::vc::{VerifiableCredential, VerificationResult};
use crate::AppState;

/// Best-effort publication after a command that touched a list, with the
/// issuer that command already read from the keystore. The command's own
/// result is already decided; a host that is down is a warning here and a
/// pending list for the next pass. `after` names the flow in the log
/// ("after grading").
pub(crate) async fn publish_status_lists_quietly(
    state: &State<'_, AppState>,
    issuer: &Issuer,
    after: &str,
) {
    match publish_and_gossip(state, issuer).await {
        Ok(report) if report.errors.is_empty() => {}
        Ok(report) => log::warn!("status list publication {after}: {:?}", report.errors),
        Err(e) => log::warn!("status list publication {after}: {e}"),
    }
}

/// Sign every changed list, gossip the signed documents and push pending
/// ones to their host.
async fn publish_and_gossip(
    state: &State<'_, AppState>,
    issuer: &Issuer,
) -> Result<status_list::StatusPublishReport, String> {
    let publication = status_list::publish(&state.db_executor, &state.profile_lease(), issuer)
        .await
        .map_err(|e| e.to_string())?;
    if !publication.signed.is_empty() {
        gossip_status_lists(state, &publication.signed).await;
    }
    Ok(publication.report)
}

/// Gossip signed status list documents, when the vault is unlocked and the
/// node is running. A list not gossiped now still travels by its host or in
/// an exported bundle.
async fn gossip_status_lists(state: &State<'_, AppState>, documents: &[VerifiableCredential]) {
    let wallet = {
        let guard = state.keystore.lock().await;
        let Some(keystore) = guard.as_ref() else {
            return;
        };
        match keystore.retrieve_mnemonic() {
            Ok(mnemonic) => crate::crypto::wallet::wallet_from_mnemonic(&mnemonic),
            Err(e) => {
                log::debug!("status lists not gossiped: {e}");
                return;
            }
        }
    };
    let wallet = match wallet {
        Ok(wallet) => wallet,
        Err(e) => {
            log::debug!("status lists not gossiped: {e}");
            return;
        }
    };
    if let Some(node) = state.p2p_node.lock().await.as_ref() {
        crate::p2p::vc_status::publish_documents(node, &wallet, documents).await;
    }
}

// --- tauri command handlers ----------------------------------------------

#[tauri::command]
pub async fn issue_credential(
    state: State<'_, AppState>,
    req: IssueCredentialRequest,
) -> Result<VerifiableCredential, String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let signer = issuer.clone();
    let now = now_rfc3339();
    let issued = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "credentials.issue",
            move |db| credentials::issue(db.conn(), &signer, &req, &now).map_err(|e| e.to_string()),
        )
        .await?;
    publish_status_lists_quietly(&state, &issuer, "after issue").await;
    super::organisations::sync_quietly(&state).await;
    Ok(issued)
}

#[tauri::command]
pub async fn list_credentials(
    state: State<'_, AppState>,
    subject: Option<String>,
    skill_id: Option<String>,
    active_only: Option<bool>,
) -> Result<Vec<VerifiableCredential>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.list",
            move |db| {
                store::list_filtered(
                    db.conn(),
                    subject.as_deref(),
                    skill_id.as_deref(),
                    active_only.unwrap_or(false),
                )
                .map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn get_credential(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<Option<VerifiableCredential>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.get",
            move |db| store::get(db.conn(), &credential_id).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn revoke_credential(
    state: State<'_, AppState>,
    credential_id: String,
    reason: String,
) -> Result<(), String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let issuer_did = issuer.did().clone();
    let now = now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "credentials.revoke",
            move |db| {
                lifecycle::revoke(db.conn(), &issuer_did, &credential_id, &reason, &now)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    publish_status_lists_quietly(&state, &issuer, "after revoke").await;
    // A revoked credential stops counting, so what a synced grant shows changes.
    super::organisations::sync_quietly(&state).await;
    Ok(())
}

/// Push every status list that is ahead of what its host serves.
#[tauri::command]
pub async fn publish_status_lists(
    state: State<'_, AppState>,
) -> Result<status_list::StatusPublishReport, String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    publish_and_gossip(&state, &issuer).await
}

#[tauri::command]
pub async fn suspend_credential(
    state: State<'_, AppState>,
    credential_id: String,
    until: Option<String>,
    reason: Option<String>,
) -> Result<(), String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let issuer_did = issuer.did().clone();
    let now = now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "credentials.suspend",
            move |db| {
                lifecycle::suspend(
                    db.conn(),
                    &issuer_did,
                    &credential_id,
                    until.as_deref(),
                    reason.as_deref(),
                    &now,
                )
                .map_err(|e| e.to_string())
            },
        )
        .await?;
    // Suspension is a bit in the published suspension list.
    publish_status_lists_quietly(&state, &issuer, "after suspend").await;
    Ok(())
}

#[tauri::command]
pub async fn reinstate_credential(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<(), String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let issuer_did = issuer.did().clone();
    let now = now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "credentials.reinstate",
            move |db| {
                lifecycle::reinstate(db.conn(), &issuer_did, &credential_id, &now)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    publish_status_lists_quietly(&state, &issuer, "after reinstate").await;
    Ok(())
}

/// Add a (credential_id, requestor_did) entry to the per-credential
/// vc-fetch allowlist. Pass the literal string `"public"` to mark
/// the credential as world-fetchable.
#[tauri::command]
pub async fn allow_credential_fetch(
    state: State<'_, AppState>,
    credential_id: String,
    requestor_did: String,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.allow_fetch",
            move |db| crate::p2p::vc_fetch::allow_fetch(db.conn(), &credential_id, &requestor_did),
        )
        .await
}

/// Remove a (credential_id, requestor_did) entry from the
/// allowlist. Idempotent.
#[tauri::command]
pub async fn disallow_credential_fetch(
    state: State<'_, AppState>,
    credential_id: String,
    requestor_did: String,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.disallow_fetch",
            move |db| {
                crate::p2p::vc_fetch::disallow_fetch(db.conn(), &credential_id, &requestor_did)
            },
        )
        .await
}

#[tauri::command]
pub async fn verify_credential_cmd(
    state: State<'_, AppState>,
    credential: VerifiableCredential,
) -> Result<VerificationResult, String> {
    let now = now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.verify",
            move |db| {
                Ok(crate::domain::vc::verify_credential_db(
                    db.conn(),
                    &credential,
                    &now,
                    &crate::domain::vc::VerificationPolicy::default(),
                ))
            },
        )
        .await
}

/// Anchor state for every credential this node queued, and for received
/// credentials whose imported receipt verifies.
#[tauri::command]
pub async fn list_credential_anchors(
    state: State<'_, AppState>,
) -> Result<Vec<CredentialAnchorState>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.anchors",
            |db| anchor_queue::list_states(db.conn()),
        )
        .await
}

/// One credential's anchor state; `None` when this node never queued it and
/// holds no verified receipt for it.
#[tauri::command]
pub async fn get_credential_anchor(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<Option<CredentialAnchorState>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.anchor",
            move |db| anchor_queue::state(db.conn(), &credential_id),
        )
        .await
}

/// Queue a failed anchor for another attempt. Only a credential this node
/// already queued can be retried: anchoring is the issuer's act, so a
/// credential received from elsewhere is never queued here. A failure whose
/// signed transaction is journaled is reconciled, never rebuilt.
#[tauri::command]
pub async fn retry_credential_anchor(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<Option<CredentialAnchorState>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.anchor-retry",
            move |db| {
                if !anchor_queue::is_queued(db.conn(), &credential_id)? {
                    return Ok(None);
                }
                anchor_queue::enqueue_or_retry(db.conn(), &credential_id)?;
                anchor_queue::state(db.conn(), &credential_id)
            },
        )
        .await
}

/// "Export all": a bundle of every credential this device holds.
#[tauri::command]
pub async fn export_credentials_bundle(state: State<'_, AppState>) -> Result<String, String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let now = now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.export-bundle",
            move |db| bundle::export_all(db.conn(), &issuer, &now).map_err(|e| e.to_string()),
        )
        .await
}

/// Share one credential: its share file, the share link when the network
/// profile names a verify page and the link fits, and the share file
/// verified as a checker would ([`share::share`]). When the issuer names a
/// domain, its descriptor is refreshed first so the preview states
/// organisation backing as a checker that looks the domain up would.
#[tauri::command]
pub async fn share_credential(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<CredentialShare, String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let verify_page = crate::network_profile::embedded_preprod()
        .map_err(|e| e.to_string())?
        .verify_page_https_url
        .clone();
    let domain = crate::org_trust::refresh_issuer_descriptor(&state, &credential_id).await?;
    let now = now_rfc3339();
    let unix_now = chrono::Utc::now().timestamp();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.share",
            move |db| {
                let conn = db.conn();
                let descriptor = match &domain {
                    Some(domain) => crate::org_trust::fresh_descriptor(conn, domain, unix_now)?,
                    None => None,
                };
                share::share(
                    conn,
                    &credential_id,
                    &issuer,
                    &now,
                    verify_page.as_deref(),
                    descriptor.as_ref(),
                )
                .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Verify that the active profile's latest privacy restrictions allow a
/// specific credential delivery action right before it runs.
#[tauri::command]
pub async fn check_credential_disclosure(
    state: State<'_, AppState>,
    req: disclosure::CheckDisclosureRequest,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.check-disclosure",
            move |db| disclosure::ensure_can_deliver(db.conn(), &req).map_err(|e| e.to_string()),
        )
        .await
}

/// Record a confirmed credential delivery action in the active profile's
/// disclosure history and notify settings listeners.
#[tauri::command]
pub async fn record_credential_disclosure(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    req: disclosure::RecordDisclosureRequest,
) -> Result<Vec<disclosure::DisclosureHistoryEntry>, String> {
    let now = now_rfc3339();
    let entries = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "credentials.record-disclosure",
            move |db| {
                disclosure::record_confirmed_disclosure(db.conn(), &req, &now)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    crate::commands::settings::emit_changed(
        &app,
        Some(disclosure::settings::PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY.key),
    );
    Ok(entries)
}
