//! IPC commands for guardian links (cross-device parental oversight).
//!
//! Child (ward) side: generate an invite while gated, push activity to
//! linked guardians, revoke once adult.
//! Parent (guardian) side: accept an invite (issues the guardianship
//! RoleCredential and dials the child), pull/receive activity, revoke.

use crate::credentials::Issuer;
use crate::profile::scope::ProfileState as State;
use rusqlite::OptionalExtension;
use serde::Serialize;

use crate::commands::pairing::NodeHandle;
use crate::crypto::guardian as invite_codec;
use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::vc::{Claim, CredentialType, RoleClaim};
use crate::p2p::guardian::{
    self as proto, GuardianActivityPayload, GuardianRequest, GuardianResponse,
};
use crate::AppState;

/// Guardian invites stay valid for a week — the parent may be remote
/// and offline; the code waits, not a connection.
const INVITE_TTL_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Serialize)]
pub struct GuardianLinkInfo {
    pub id: String,
    pub side: String,
    pub peer_did: String,
    pub peer_display_name: Option<String>,
    pub status: String,
    pub child_birthdate: Option<String>,
    pub created_at: String,
    pub last_sync_at: Option<String>,
    pub linked_from: Option<String>,
    pub paused_at: Option<String>,
    pub resume_from: Option<String>,
    pub link_label: String,
}

/// List this profile's guardian links (both sides).
#[tauri::command]
pub async fn guardian_list_links(
    state: State<'_, AppState>,
) -> Result<Vec<GuardianLinkInfo>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.links.list",
            move |db| list_links(db.conn()),
        )
        .await
}

fn list_links(conn: &rusqlite::Connection) -> Result<Vec<GuardianLinkInfo>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, side, peer_did, peer_display_name, status, child_birthdate, \
             created_at, last_sync_at, linked_from, paused_at, resume_from, link_label \
             FROM guardian_links ORDER BY created_at ASC",
        )
        .map_err(|error| error.to_string())?;
    let links = stmt
        .query_map([], row_to_link)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(links)
}

fn row_to_link(row: &rusqlite::Row<'_>) -> rusqlite::Result<GuardianLinkInfo> {
    Ok(GuardianLinkInfo {
        id: row.get(0)?,
        side: row.get(1)?,
        peer_did: row.get(2)?,
        peer_display_name: row.get(3)?,
        status: row.get(4)?,
        child_birthdate: row.get(5)?,
        created_at: row.get(6)?,
        last_sync_at: row.get(7)?,
        linked_from: row.get(8)?,
        paused_at: row.get(9)?,
        resume_from: row.get(10)?,
        link_label: row.get(11)?,
    })
}

/// Child side: generate a one-time guardian invite code. Shown on the
/// gate screen (and in settings for adding another guardian later).
#[tauri::command]
pub async fn guardian_create_invite(state: State<'_, AppState>) -> Result<String, String> {
    // Live dial info from the running node (same approach as pairing).
    let status = {
        let node = state.p2p_node.lock().await;
        let node = node
            .as_ref()
            .ok_or("the network is still starting — try again in a moment")?;
        node.status().await.map_err(|e| e.to_string())?
    };
    let child_peer_id = status
        .peer_id
        .ok_or("P2P node has no PeerId yet — try again in a moment")?;
    // Reservations are recorded relay-relative; the adult's device may not be
    // connected to that relay, so carry each relay's full circuit address.
    let mut addresses: Vec<String> = status
        .relay_addresses
        .into_iter()
        .map(|a| match a.parse() {
            Ok(addr) => crate::p2p::discovery::dialable_circuit_addr(addr).to_string(),
            Err(_) => a,
        })
        .chain(status.listening_addresses)
        .filter(|a| !a.contains("/127.0.0.1/") && !a.contains("/::1/"))
        .collect();
    addresses.dedup();

    let shared_key = crate::crypto::pairing::generate_shared_key();

    let (child_did, child_stake_address, display_name) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.invite.identity",
            move |db| {
                let conn = db.conn();
                let did: String = conn
                    .query_row(
                        "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
                        [],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?
                    .unwrap_or_default();
                let (stake, name): (String, Option<String>) = conn
                    .query_row(
                        "SELECT stake_address, display_name FROM local_identity WHERE id = 1",
                        [],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(|error| format!("no identity: {error}"))?;
                Ok((did, stake, name))
            },
        )
        .await?;

    let invite = invite_codec::GuardianInvite {
        child_did,
        child_stake_address,
        child_peer_id,
        addresses,
        shared_key,
        display_name,
    };
    let code = invite_codec::encode(&invite)?;

    let code_hash = invite_codec::code_hash(&code);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.invite.persist",
            move |db| {
                proto::record_pending_invite(db.conn(), &code_hash, &shared_key, INVITE_TTL_SECS)
            },
        )
        .await?;
    Ok(code)
}

#[derive(Serialize)]
pub struct GuardianOfferState {
    has_invite: bool,
    offers: Vec<proto::GuardianOffer>,
}

#[tauri::command]
pub async fn guardian_pending_offers(
    state: State<'_, AppState>,
) -> Result<GuardianOfferState, String> {
    super::with_conn(&state, "guardian.offers", |conn| {
        let has_invite = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM guardian_pending_invites WHERE expires_at >= datetime('now'))",
            [], |r| r.get(0)
        ).map_err(|e| e.to_string())?;
        Ok(GuardianOfferState { has_invite, offers: proto::pending_offers(conn)? })
    }).await
}

#[tauri::command]
pub async fn guardian_decide_offer(
    state: State<'_, AppState>,
    id: String,
    accept: bool,
) -> Result<(), String> {
    super::with_conn(&state, "guardian.offer.decide", move |conn| {
        proto::decide_offer(conn, &id, accept)
    })
    .await
}

/// Record the adult's confirmation and send a named offer to the learner.
/// The adult-side link stays pending while the learner decides or either
/// device is offline. Sync retries the offer. After the learner confirms,
/// a matching request completes the ward link and returns sealed identity
/// metadata. Opening that reply activates the adult side.
#[tauri::command]
pub async fn guardian_accept_invite(
    state: State<'_, AppState>,
    code: String,
) -> Result<GuardianLinkInfo, String> {
    let invite = invite_codec::decode(&code)?;
    let code_hash = invite_codec::code_hash(&code);
    if invite.child_did.is_empty() {
        return Err("invite carries no child DID".to_string());
    }

    // Issue the guardianship credential (RoleCredential role=guardian,
    // subject = child DID) with our signing key.
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let (link_id, pending) = super::with_conn(&state, "guardian.invite.accept", move |conn| {
        record_adult_offer(
            conn,
            &issuer,
            &invite,
            &code_hash,
            &crate::clock::now_rfc3339(),
        )
    })
    .await?;

    if !pending {
        return get_link(&state.db_executor, state.profile_lease(), &link_id).await;
    }
    let result = retry_pending_link(
        &state.db_executor,
        &state.profile_lease(),
        DatabaseWorkload::Learner,
        &state.p2p_node,
        &link_id,
    )
    .await;

    if let Err(e) = result {
        log::info!("guardian: link exchange deferred ({e}); child likely offline");
    }

    get_link(&state.db_executor, state.profile_lease(), &link_id).await
}

fn record_adult_offer(
    conn: &rusqlite::Connection,
    issuer: &Issuer,
    invite: &invite_codec::GuardianInvite,
    code_hash: &str,
    now: &str,
) -> Result<(String, bool), String> {
    crate::db::with_transaction(conn, || {
        let existing: Option<(String, bool)> = conn.query_row(
                   "SELECT id,status='pending' FROM guardian_links
                    WHERE side='guardian' AND invite_code_hash=? AND peer_did=? ORDER BY rowid LIMIT 1",
                   rusqlite::params![code_hash, invite.child_did],
                   |row| Ok((row.get(0)?, row.get(1)?))
               ).optional().map_err(|e| e.to_string())?;
        if let Some(saved) = existing {
            return Ok(saved);
        }
        let req = crate::credentials::IssueCredentialRequest {
            credential_type: CredentialType::RoleCredential,
            subject: crate::crypto::did::Did(invite.child_did.clone()),
            claim: Claim::Role(RoleClaim {
                role: "guardian".to_string(),
                scope: Some(issuer.did().as_str().to_string()),
            }),
            evidence_refs: vec![],
            expiration_date: None,
            supersedes: None,
            integrity_session_id: None,
            integrity_policy: None,
        };
        let vc = crate::credentials::issue(conn, issuer, &req, now).map_err(|e| e.to_string())?;
        let vc_id = vc.id.clone().unwrap_or_default();

        let link_id =
            crate::crypto::hash::entity_id(&[issuer.did().as_str(), &invite.child_did, code_hash]);
        conn.execute(
                   "INSERT INTO guardian_links \
        (id, side, peer_did, peer_stake_address, peer_peer_id, peer_display_name, \
         shared_key, status, guardian_vc_id, invite_code_hash, offer_adult_name) \
        VALUES (?1, 'guardian', ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?8, (SELECT display_name FROM local_identity WHERE id=1))",
                   rusqlite::params![
                       link_id,
                       invite.child_did,
                       invite.child_stake_address,
                       invite.child_peer_id,
                       invite.display_name,
                       &invite.shared_key[..],
                       vc_id,
                       code_hash
                   ],
               )
               .map_err(|e| e.to_string())?;

        // Remember the child's dial addresses for later retries/pulls.
        if !invite.addresses.is_empty() {
            let addrs_json = serde_json::to_string(&invite.addresses)
                .map_err(|error| format!("serialize guardian peer addresses: {error}"))?;
            conn.execute(
                "INSERT INTO peers (peer_id, addresses, last_seen) \
            VALUES (?1, ?2, datetime('now')) \
            ON CONFLICT(peer_id) DO UPDATE SET addresses = ?2, last_seen = datetime('now')",
                rusqlite::params![invite.child_peer_id, addrs_json],
            )
            .map_err(|e| e.to_string())?;
        }

        Ok((link_id, true))
    })
}

#[allow(clippy::too_many_arguments)]
async fn send_link_request(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    invite: &invite_codec::GuardianInvite,
    code_hash: &str,
    guardian_did: &str,
    guardian_stake: String,
    guardian_name: Option<String>,
    guardian_vc_json: &str,
) -> Result<(), String> {
    let peer: libp2p::PeerId = invite
        .child_peer_id
        .parse()
        .map_err(|e| format!("bad peer id in invite: {e}"))?;
    // Codes made before invites carried full circuit addresses hold
    // relay-relative ones, which cannot be dialed; repair them here.
    let addrs: Vec<libp2p::Multiaddr> = invite
        .addresses
        .iter()
        .filter_map(|a| a.parse().ok())
        .map(crate::p2p::discovery::dialable_circuit_addr)
        .collect();

    let request = GuardianRequest::Link {
        code_hash: code_hash.to_string(),
        link_id: link_id.to_string(),
        guardian_did: guardian_did.to_string(),
        guardian_stake_address: guardian_stake,
        guardian_display_name: guardian_name,
        guardian_vc_json: guardian_vc_json.to_string(),
    };

    let response = {
        let node = node_handle.lock().await;
        let node = node.as_ref().ok_or("P2P node not running")?;
        node.guardian_request_at(peer, addrs, request)
            .await
            .map_err(|e| e.to_string())?
    };

    match response {
        GuardianResponse::Linked {
            sealed_snapshot, ..
        } => {
            let payload: GuardianActivityPayload =
                proto::open(&invite.shared_key, &sealed_snapshot)?;
            let link_id = link_id.to_string();
            db_executor
                .execute(
                    workload,
                    lease.clone(),
                    "guardian.link.activate",
                    move |db| {
                        crate::db::with_transaction(db.conn(), || {
                            let activated = db
                                .conn()
                                .execute(
                                    "UPDATE guardian_links \
                                     SET status = 'active', updated_at = datetime('now') \
                                     WHERE id = ?1 AND status = 'pending' AND side = 'guardian'",
                                    rusqlite::params![link_id],
                                )
                                .map_err(|error| error.to_string())?;
                            if activated != 1 {
                                return Err("link changed during pairing".into());
                            }
                            proto::apply_activity_payload(db.conn(), &link_id, &payload)?;
                            Ok(())
                        })
                    },
                )
                .await
        }
        GuardianResponse::Acknowledged { .. } => Ok(()),
        GuardianResponse::Unauthorized => {
            let id = link_id.to_string();
            db_executor.execute(workload,lease.clone(),"guardian.offer.closed",move |db| {
                db.conn().execute("UPDATE guardian_links SET status='revoked' WHERE id=?1 AND status='pending' AND side='guardian'",[id]).map_err(|e| e.to_string())?;
                Ok(())
            }).await?;
            Err("the child's device rejected the invite (expired or already used)".to_string())
        }
        GuardianResponse::Error(e) => Err(format!("child device error: {e}")),
        other => Err(format!("unexpected response: {other:?}")),
    }
}

/// One syncable link row: `(id, side, status, shared_key, peer_id, code_hash)`.
type SyncableLink = (
    String,
    String,
    String,
    Vec<u8>,
    Option<String>,
    Option<String>,
);

/// Push (ward) / pull (guardian) activity across every active link.
/// Also retries pending Link exchanges on the guardian side. Returns
/// rows merged locally (guardian side) or pushed (ward side).
#[tauri::command]
pub async fn guardian_sync_now(state: State<'_, AppState>) -> Result<i64, String> {
    guardian_sync_all(
        &state.db_executor,
        &state.profile_lease(),
        DatabaseWorkload::Learner,
        &state.p2p_node,
    )
    .await
}

/// Background driver: run one guardian exchange across every link.
/// Called from the app's periodic queue loop (fire-and-forget) and by
/// the manual [`guardian_sync_now`] command. No-op without links.
pub(crate) async fn guardian_sync_all(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
) -> Result<i64, String> {
    let links: Vec<SyncableLink> = db_executor
        .execute(workload, lease.clone(), "guardian.sync.links", move |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT id, side, status, shared_key, peer_peer_id, invite_code_hash \
                         FROM guardian_links WHERE status IN ('active','pending','paused') OR revoke_pending = 1",
                )
                .map_err(|error| error.to_string())?;
            let links = stmt
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get::<_, Vec<u8>>(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })
                .map_err(|error| error.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            Ok(links)
        })
        .await?;

    let mut enqueue_error = None;
    let mut total = 0i64;
    for (link_id, side, link_status, key_blob, peer_id, _code_hash) in links {
        if key_blob.len() != 32 {
            continue;
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&key_blob);
        let Some(peer_str) = peer_id else { continue };

        match (side.as_str(), link_status.as_str()) {
            ("ward", "active") => {
                if let Err(e) = send_approval_requests(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &key,
                    &peer_str,
                )
                .await
                {
                    log::debug!("guardian: approval requests not delivered on {link_id}: {e}");
                }
                let link_for_enqueue = link_id.clone();
                if let Err(error) = db_executor
                    .execute(
                        workload,
                        lease.clone(),
                        "guardian.outbox.enqueue",
                        move |db| proto::enqueue_recipient_activity(db.conn(), &link_for_enqueue),
                    )
                    .await
                {
                    enqueue_error.get_or_insert(error);
                }
                if let Ok(rows) = drain_outbox_for_link(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &peer_str,
                )
                .await
                {
                    total += rows;
                }
            }
            ("ward", "paused") => {
                // Paused links never enqueue routine activity, but still deliver
                // pause notices and explicit one-time shares (after auth recheck).
                if let Ok(rows) = drain_outbox_for_link(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &peer_str,
                )
                .await
                {
                    total += rows;
                }
            }
            ("guardian", "active") => {
                if let Err(e) = deliver_approval_decisions(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &key,
                    &peer_str,
                )
                .await
                {
                    log::debug!("guardian: approval decisions not delivered on {link_id}: {e}");
                }
                if let Ok(rows) = pull_from_ward(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &key,
                    &peer_str,
                )
                .await
                {
                    total += rows;
                }
            }
            (_, "revoked") => {
                let _ = deliver_revocation(
                    db_executor,
                    lease,
                    workload,
                    node_handle,
                    &link_id,
                    &key,
                    &peer_str,
                )
                .await;
            }
            // Pending guardian-side links get retried by re-running the
            // full accept exchange from the stored state.
            ("guardian", "pending") => {
                if let Err(e) =
                    retry_pending_link(db_executor, lease, workload, node_handle, &link_id).await
                {
                    log::debug!("guardian: pending link {link_id} retry skipped: {e}");
                }
            }
            _ => {}
        }
    }
    enqueue_error.map_or(Ok(total), Err)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn send_active_request(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    peer: libp2p::PeerId,
    link_id: &str,
    request: GuardianRequest,
    side: &'static str,
) -> Result<GuardianResponse, String> {
    let dispatch = {
        let node = node_handle.lock().await;
        node.as_ref()
            .ok_or("P2P node not running")?
            .reserve_guardian_request(peer)
            .await
            .map_err(|e| e.to_string())?
    };
    let link = link_id.to_owned();
    let reply = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.active.dispatch",
            move |db| {
                proto::get_link_key(db.conn(), &link, side)?.ok_or("guardian access changed")?;
                Ok(dispatch(request))
            },
        )
        .await?;
    reply
        .await
        .map_err(|_| "guardian exchange closed".to_string())?
        .map_err(|e| e.to_string())
}

/// Ward side: send this guardian every request it has not heard yet, and
/// how the ones it holds settled. The guardian stores each request once, so
/// re-sending until it acknowledges is safe.
async fn send_approval_requests(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    key: &[u8; 32],
    peer_str: &str,
) -> Result<(), String> {
    let owned_link = link_id.to_string();
    let outgoing: Vec<crate::guardian_approval::Outgoing> = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.approvals.outgoing",
            move |db| {
                crate::guardian_approval::outgoing(db.conn(), &owned_link)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    if outgoing.is_empty() {
        return Ok(());
    }
    let peer: libp2p::PeerId = peer_str.parse().map_err(|e| format!("bad peer id: {e}"))?;
    if !confirm_recipient_access(db_executor, lease, workload, node_handle, link_id, peer).await? {
        return Ok(());
    }
    for message in outgoing {
        let request = match &message {
            crate::guardian_approval::Outgoing::Request(request) => {
                GuardianRequest::ApprovalRequest {
                    link_id: link_id.to_string(),
                    sealed: proto::seal(key, request)?,
                }
            }
            crate::guardian_approval::Outgoing::Update(update) => GuardianRequest::ApprovalUpdate {
                link_id: link_id.to_string(),
                sealed: proto::seal(key, update)?,
            },
        };
        let response = send_active_request(
            db_executor,
            lease,
            workload,
            node_handle,
            peer,
            link_id,
            request,
            "ward",
        )
        .await?;
        match response {
            GuardianResponse::Acknowledged { .. } => {
                let link = link_id.to_string();
                db_executor
                    .execute(
                        workload,
                        lease.clone(),
                        "guardian.approvals.sent",
                        move |db| {
                            crate::guardian_approval::mark_sent(
                                db.conn(),
                                &link,
                                message.request_id(),
                                message.status(),
                            )
                            .map_err(|e| e.to_string())
                        },
                    )
                    .await?;
            }
            GuardianResponse::Unauthorized => {
                return Err("guardian no longer recognises this link".into())
            }
            GuardianResponse::Error(e) => return Err(e),
            other => return Err(format!("unexpected response: {other:?}")),
        }
    }
    Ok(())
}

/// Guardian side: deliver answers the ward has not acknowledged yet.
async fn deliver_approval_decisions(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    key: &[u8; 32],
    peer_str: &str,
) -> Result<(), String> {
    let owned_link = link_id.to_string();
    let undelivered = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.approvals.undelivered",
            move |db| {
                crate::guardian_approval::undelivered(db.conn(), &owned_link)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    if undelivered.is_empty() {
        return Ok(());
    }
    let peer: libp2p::PeerId = peer_str.parse().map_err(|e| format!("bad peer id: {e}"))?;
    for answer in undelivered {
        let sealed = proto::seal(key, &answer)?;
        let response = send_active_request(
            db_executor,
            lease,
            workload,
            node_handle,
            peer,
            link_id,
            GuardianRequest::ApprovalAnswer {
                link_id: link_id.into(),
                sealed,
            },
            "guardian",
        )
        .await?;
        match response {
            GuardianResponse::Acknowledged { .. } => {
                let link = link_id.to_string();
                db_executor
                    .execute(
                        workload,
                        lease.clone(),
                        "guardian.approvals.delivered",
                        move |db| {
                            // Only if the answer did not change while it was in flight.
                            crate::guardian_approval::mark_delivered(db.conn(), &link, &answer)
                                .map(|_| ())
                                .map_err(|e| e.to_string())
                        },
                    )
                    .await?;
            }
            GuardianResponse::Unauthorized => {
                return Err("ward no longer recognises this link".into())
            }
            GuardianResponse::Error(e) => log::debug!("guardian: answer not applied: {e}"),
            other => return Err(format!("unexpected response: {other:?}")),
        }
    }
    Ok(())
}

/// Guardian side: every request from the profile's wards, newest first.
#[tauri::command]
pub async fn guardian_list_requests(
    state: State<'_, AppState>,
) -> Result<Vec<crate::guardian_approval::GuardianWardRequest>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.requests",
            |db| crate::guardian_approval::ward_requests(db.conn()).map_err(|e| e.to_string()),
        )
        .await
}

/// Guardian side: Allow, Don't allow, or Withdraw an allowed request. The
/// answer reaches the ward on the next guardian sync.
#[tauri::command]
pub async fn guardian_answer_request(
    state: State<'_, AppState>,
    request_id: String,
    link_id: String,
    answer: crate::guardian_approval::GuardianAnswer,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.requests.answer",
            move |db| {
                let recorded = crate::guardian_approval::answer(
                    db.conn(),
                    &link_id,
                    &request_id,
                    answer,
                    chrono::Utc::now(),
                )
                .map_err(|e| e.to_string())?;
                if !recorded {
                    return Err("not_found: this request is no longer available".into());
                }
                Ok(())
            },
        )
        .await
}

/// Ward side: every request this profile made, newest first.
#[tauri::command]
pub async fn guardian_my_requests(
    state: State<'_, AppState>,
) -> Result<Vec<crate::guardian_approval::WardApproval>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.my-requests",
            |db| {
                let conn = db.conn();
                crate::guardian_approval::expire_due(conn, chrono::Utc::now())
                    .map_err(|e| e.to_string())?;
                crate::guardian_approval::requests(conn).map_err(|e| e.to_string())
            },
        )
        .await
}

/// Ward side: take back a request nobody has answered. What was pending is
/// deleted; the guardians hear on the next sync.
#[tauri::command]
pub async fn guardian_cancel_request(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<crate::guardian_approval::WardApproval, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.my-requests.cancel",
            move |db| {
                crate::guardian_approval::cancel(db.conn(), &request_id, chrono::Utc::now())
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Ward side: dismiss the notice of how a request ended.
#[tauri::command]
pub async fn guardian_dismiss_request(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.my-requests.dismiss",
            move |db| {
                crate::guardian_approval::dismiss(db.conn(), &request_id).map_err(|e| e.to_string())
            },
        )
        .await
}

/// The transport authenticates the peer. The sealed nonce binds its answer to this
/// link and this exchange. Unknown, pending and unreachable peers leave deliveries held.
async fn confirm_recipient_access(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    peer: libp2p::PeerId,
) -> Result<bool, String> {
    let link = link_id.to_owned();
    let (check, request) = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.access.check",
            move |db| proto::RecipientAccessCheck::begin(db.conn(), &link),
        )
        .await?;
    let response = {
        let node = node_handle.lock().await;
        node.as_ref()
            .ok_or("P2P node not running")?
            .guardian_request(peer, request)
            .await
            .map_err(|e| e.to_string())?
    };
    db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.access.confirm",
            move |db| check.confirm(db.conn(), response),
        )
        .await
}

async fn drain_outbox_for_link(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    peer_str: &str,
) -> Result<i64, String> {
    let peer: libp2p::PeerId = peer_str.parse().map_err(|e| format!("bad peer id: {e}"))?;
    let link_for_list = link_id.to_string();
    let outbox_ids = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.outbox.pending",
            move |db| proto::pending_outbox_ids_for_link(db.conn(), &link_for_list),
        )
        .await?;

    if outbox_ids.is_empty() {
        return Ok(0);
    }
    let mut remote_active =
        confirm_recipient_access(db_executor, lease, workload, node_handle, link_id, peer).await?;
    let mut delivered = 0i64;
    for outbox_id in outbox_ids {
        let dispatch = {
            let node = node_handle.lock().await;
            node.as_ref()
                .ok_or("P2P node not running")?
                .reserve_guardian_request(peer)
                .await
                .map_err(|e| e.to_string())?
        };
        let id_for_prepare = outbox_id.clone();
        let sent = db_executor
            .execute(
                workload,
                lease.clone(),
                "guardian.outbox.dispatch",
                move |db| {
                    let Some((_, request)) = proto::prepare_confirmed_delivery(
                        db.conn(),
                        &id_for_prepare,
                        remote_active,
                    )?
                    else {
                        return Ok(None);
                    };
                    let notice = matches!(request, GuardianRequest::AccessNotice { .. });
                    Ok(Some((notice, dispatch(request))))
                },
            )
            .await?;
        let Some((notice, reply)) = sent else {
            continue;
        };
        let send_result = reply
            .await
            .map_err(|_| "guardian exchange closed".to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));

        match send_result {
            Ok(response) => {
                let id_for_record = outbox_id.clone();
                let resp_for_record = response.clone();
                db_executor
                    .execute(
                        workload,
                        lease.clone(),
                        "guardian.outbox.record",
                        move |db| {
                            proto::record_outbox_delivery_result(
                                db.conn(),
                                &id_for_record,
                                &resp_for_record,
                            )
                        },
                    )
                    .await?;
                if matches!(response, GuardianResponse::Unauthorized) {
                    break;
                }
                if notice {
                    if !matches!(response, GuardianResponse::Acknowledged { .. }) {
                        break;
                    }
                    remote_active = confirm_recipient_access(
                        db_executor,
                        lease,
                        workload,
                        node_handle,
                        link_id,
                        peer,
                    )
                    .await?;
                }
                if let GuardianResponse::Merged { rows } = response {
                    delivered += rows;
                } else if matches!(response, GuardianResponse::Acknowledged { .. }) {
                    delivered += 1;
                }
            }
            Err(err) => {
                let id_for_err = outbox_id.clone();
                let err_for_db = err.clone();
                let _ = db_executor
                    .execute(
                        workload,
                        lease.clone(),
                        "guardian.outbox.error",
                        move |db| {
                            proto::record_outbox_transport_error(
                                db.conn(),
                                &id_for_err,
                                &err_for_db,
                            )
                        },
                    )
                    .await;
                return Err(err);
            }
        }
    }
    Ok(delivered)
}

async fn pull_from_ward(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    key: &[u8; 32],
    peer_str: &str,
) -> Result<i64, String> {
    let peer: libp2p::PeerId = peer_str.parse().map_err(|e| format!("bad peer id: {e}"))?;
    let dispatch = {
        let node = node_handle.lock().await;
        let node = node.as_ref().ok_or("P2P node not running")?;
        node.require_sanitized_guardian(peer)
            .await
            .map_err(|e| e.to_string())?;
        node.reserve_guardian_request(peer)
            .await
            .map_err(|e| e.to_string())?
    };
    let link = link_id.to_owned();
    let marker = proto::seal(key, &format!("pull:{link_id}"))?;
    let (revision, reply) = db_executor.execute(workload, lease.clone(), "guardian.pull.dispatch", move |db| {
        let revision: i64 = db.conn().query_row(
            "SELECT access_revision FROM guardian_links WHERE id = ?1 AND side = 'guardian' AND status = 'active'",
            [&link], |r| r.get(0)).map_err(|e| e.to_string())?;
        Ok((revision, dispatch(GuardianRequest::ActivityPull {link_id: link, sealed_marker: marker})))
    }).await?;
    let response = reply
        .await
        .map_err(|_| "guardian exchange closed".to_string())?
        .map_err(|e| e.to_string())?;
    match response {
        GuardianResponse::Sealed { sealed } => {
            let payload: GuardianActivityPayload = proto::open(key, &sealed)?;
            let link_id = link_id.to_string();
            db_executor
                .execute(workload, lease.clone(), "guardian.sync.apply", move |db| {
                    crate::db::with_transaction(db.conn(), || {
                        let current: bool = db.conn().query_row(
                            "SELECT EXISTS(SELECT 1 FROM guardian_links WHERE id=?1 AND status='active' AND access_revision=?2)",
                            rusqlite::params![link_id, revision], |r| r.get(0)).map_err(|e| e.to_string())?;
                        if !current { return Ok(0); }
                        let merged = proto::apply_activity_payload(db.conn(), &link_id, &payload)?;
                        crate::notifications::guardian_learning_update(db.conn(), &link_id, merged)?;
                        Ok(merged)
                    })
                })
                .await
        }
        GuardianResponse::Unauthorized => Err("ward no longer recognises this link".into()),
        GuardianResponse::Error(e) => Err(e),
        other => Err(format!("unexpected response: {other:?}")),
    }
}

/// Stored guardian-side link fields needed to rebuild a Link request:
/// `(peer_did, peer_stake, peer_peer_id, peer_name, shared_key, vc_id, code_hash)`.
type PendingLinkRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Vec<u8>,
    Option<String>,
    Option<String>,
);

/// Re-send the Link request for a guardian-side pending link, rebuilding
/// it from the stored link row + issued credential.
async fn retry_pending_link(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
) -> Result<(), String> {
    let link_id_for_read = link_id.to_string();
    let (invite, code_hash, guardian_vc_json, guardian_did, guardian_stake, guardian_name) =
        db_executor
            .execute(
                workload,
                lease.clone(),
                "guardian.link.retry-load",
                move |db| {
                    let conn = db.conn();
                    let (
                        peer_did,
                        peer_stake,
                        peer_peer_id,
                        peer_name,
                        key_blob,
                        vc_id,
                        code_hash,
                    ): PendingLinkRow = conn
                        .query_row(
                            "SELECT peer_did, peer_stake_address, peer_peer_id, peer_display_name, \
                             shared_key, guardian_vc_id, invite_code_hash \
                             FROM guardian_links WHERE id = ?1 AND side = 'guardian'",
                            rusqlite::params![link_id_for_read],
                            |row| {
                                Ok((
                                    row.get(0)?,
                                    row.get(1)?,
                                    row.get(2)?,
                                    row.get(3)?,
                                    row.get(4)?,
                                    row.get(5)?,
                                    row.get(6)?,
                                ))
                            },
                        )
                        .map_err(|error| error.to_string())?;
                    let code_hash = code_hash.ok_or("link has no stored invite hash")?;
                    let peer_peer_id = peer_peer_id.ok_or("link has no peer id")?;
                    if key_blob.len() != 32 {
                        return Err("stored key malformed".into());
                    }
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&key_blob);

                    let vc_json: String = conn
                        .query_row(
                            "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                            rusqlite::params![vc_id.unwrap_or_default()],
                            |row| row.get(0),
                        )
                        .map_err(|error| format!("stored guardian VC missing: {error}"))?;
                    let guardian_did: String = conn
                        .query_row(
                            "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
                            [],
                            |row| row.get(0),
                        )
                        .optional()
                        .map_err(|error| error.to_string())?
                        .unwrap_or_default();
                    let (guardian_stake, guardian_name): (String, Option<String>) = conn
                        .query_row(
                            "SELECT i.stake_address, g.offer_adult_name FROM local_identity i JOIN guardian_links g ON g.id=?1 WHERE i.id=1",
                            [&link_id_for_read],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .map_err(|error| error.to_string())?;
                    let addrs: Vec<String> = conn
                        .query_row(
                            "SELECT addresses FROM peers WHERE peer_id = ?1",
                            rusqlite::params![peer_peer_id],
                            |row| row.get::<_, String>(0),
                        )
                        .ok()
                        .and_then(|json| serde_json::from_str(&json).ok())
                        .unwrap_or_default();

                    let invite = invite_codec::GuardianInvite {
                        child_did: peer_did,
                        child_stake_address: peer_stake.unwrap_or_default(),
                        child_peer_id: peer_peer_id,
                        addresses: addrs,
                        shared_key: key,
                        display_name: peer_name,
                    };
                    Ok((
                        invite,
                        code_hash,
                        vc_json,
                        guardian_did,
                        guardian_stake,
                        guardian_name,
                    ))
                },
            )
            .await?;

    send_link_request(
        db_executor,
        lease,
        workload,
        node_handle,
        link_id,
        &invite,
        &code_hash,
        &guardian_did,
        guardian_stake,
        guardian_name,
        &guardian_vc_json,
    )
    .await
}

/// Revoke locally and retry the notice on sync until the peer acknowledges it.
#[tauri::command]
pub async fn guardian_revoke_link(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<(), String> {
    let link = link_id.clone();
    let lease = state.profile_lease();
    let (key, peer) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "guardian.link.revoke",
            move |db| proto::revoke_local_link(db.conn(), &link),
        )
        .await?;
    if let Some(peer) = peer {
        let _ = deliver_revocation(
            &state.db_executor,
            &lease,
            DatabaseWorkload::Learner,
            &state.p2p_node,
            &link_id,
            &key,
            &peer,
        )
        .await;
    }
    Ok(())
}

async fn deliver_revocation(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
    key: &[u8; 32],
    peer: &str,
) -> Result<(), String> {
    let peer = peer
        .parse()
        .map_err(|e| format!("bad guardian peer id: {e}"))?;
    let request = GuardianRequest::Revoke {
        link_id: link_id.into(),
        sealed_marker: proto::seal(key, &format!("revoke:{link_id}"))?,
    };
    let response = {
        let node = node_handle.lock().await;
        node.as_ref()
            .ok_or("P2P node not running")?
            .guardian_request(peer, request)
            .await
            .map_err(|e| e.to_string())?
    };
    if !matches!(response, GuardianResponse::Merged { .. }) {
        return Err("revocation not acknowledged".into());
    }
    let link = link_id.to_owned();
    db_executor.execute(workload, lease.clone(), "guardian.revoke.ack", move |db| {
        db.conn().execute("UPDATE guardian_links SET revoke_pending = 0 WHERE id = ?1 AND status = 'revoked'", [link]).map_err(|e| e.to_string())?;
        Ok(())
    }).await
}

/// Read one child's mirrored activity rows for a table (guardian side).
#[tauri::command]
pub async fn guardian_get_child_activity(
    state: State<'_, AppState>,
    link_id: String,
    table: String,
) -> Result<Vec<serde_json::Value>, String> {
    if !proto::GUARDIAN_SYNC_TABLES.contains(&table.as_str()) {
        return Err(format!("'{table}' is not a guardian-synced table"));
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.activity.list",
            move |db| proto::read_sanitized_child_activity(db.conn(), &link_id, &table),
        )
        .await
}

/// Preview the notice an adult will see before the learner pauses `link_id`.
#[tauri::command]
pub async fn guardian_preview_pause_link(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<proto::PauseNoticePreview, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.pause.preview",
            move |db| proto::preview_pause_notice(db.conn(), &link_id),
        )
        .await
}

/// Pause ongoing updates for one linked adult (`link_id`). The optional
/// `private_reason` stays strictly local and never leaves the learner's device.
#[tauri::command]
pub async fn guardian_pause_link(
    state: State<'_, AppState>,
    link_id: String,
    private_reason: Option<String>,
) -> Result<GuardianLinkInfo, String> {
    let link_for_pause = link_id.clone();
    let peer_id: Option<String> = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.pause.apply",
            move |db| {
                proto::pause_link(db.conn(), &link_for_pause, private_reason.as_deref())?;
                db.conn()
                    .query_row(
                        "SELECT peer_peer_id FROM guardian_links WHERE id = ?1",
                        rusqlite::params![link_for_pause],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())
                    .map(Option::flatten)
            },
        )
        .await?;

    // Best-effort prompt delivery of the neutral pause notice if peer is reachable.
    if let Some(peer_str) = peer_id {
        let _ = drain_outbox_for_link(
            &state.db_executor,
            &state.profile_lease(),
            DatabaseWorkload::Learner,
            &state.p2p_node,
            &link_id,
            &peer_str,
        )
        .await;
    }
    get_link(&state.db_executor, state.profile_lease(), &link_id).await
}

/// Resume ongoing updates for a paused linked adult (`link_id`), starting fresh
/// with new work from this moment forward (zero paused-interval backfill).
#[tauri::command]
pub async fn guardian_resume_link(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<GuardianLinkInfo, String> {
    let link_for_resume = link_id.clone();
    let peer_id: Option<String> = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.resume.apply",
            move |db| {
                proto::resume_link(db.conn(), &link_for_resume)?;
                db.conn()
                    .query_row(
                        "SELECT peer_peer_id FROM guardian_links WHERE id = ?1",
                        rusqlite::params![link_for_resume],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())
                    .map(Option::flatten)
            },
        )
        .await?;

    if let Some(peer_str) = peer_id {
        let _ = drain_outbox_for_link(
            &state.db_executor,
            &state.profile_lease(),
            DatabaseWorkload::Learner,
            &state.p2p_node,
            &link_id,
            &peer_str,
        )
        .await;
    }
    get_link(&state.db_executor, state.profile_lease(), &link_id).await
}

/// Preview a selective one-time share showing selected and excluded linked adults.
#[tauri::command]
pub async fn guardian_preview_one_time_share(
    state: State<'_, AppState>,
    input: proto::OneTimeShareInput,
) -> Result<proto::OneTimeSharePreview, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.share.preview",
            move |db| proto::preview_one_time_share(db.conn(), &input),
        )
        .await
}

/// Create and queue an explicit one-time share for ONLY the selected adults,
/// attempting immediate delivery over each selected link.
#[tauri::command]
pub async fn guardian_send_one_time_share(
    state: State<'_, AppState>,
    input: proto::OneTimeShareInput,
) -> Result<Vec<proto::GuardianShareRecord>, String> {
    let (shares, peer_targets): (Vec<proto::GuardianShareRecord>, Vec<(String, String)>) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.share.create",
            move |db| {
                let shares = proto::create_one_time_share(db.conn(), &input)?;
                let mut targets = Vec::new();
                for share in &shares {
                    let peer: Option<String> = db
                        .conn()
                        .query_row(
                            "SELECT peer_peer_id FROM guardian_links WHERE id = ?1",
                            rusqlite::params![share.link_id],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|e| e.to_string())?
                        .flatten();
                    if let Some(peer_str) = peer {
                        targets.push((share.link_id.clone(), peer_str));
                    }
                }
                Ok((shares, targets))
            },
        )
        .await?;

    for (link_id, peer_str) in peer_targets {
        let _ = drain_outbox_for_link(
            &state.db_executor,
            &state.profile_lease(),
            DatabaseWorkload::Learner,
            &state.p2p_node,
            &link_id,
            &peer_str,
        )
        .await;
    }

    let share_ids: std::collections::HashSet<String> =
        shares.iter().map(|s| s.id.clone()).collect();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.share.refresh",
            move |db| {
                let all = proto::list_shares(db.conn(), None)?;
                Ok(all
                    .into_iter()
                    .filter(|s| share_ids.contains(&s.id))
                    .collect())
            },
        )
        .await
}

/// List ward-side one-time shares (optionally filtered to one `link_id`).
#[tauri::command]
pub async fn guardian_list_shares(
    state: State<'_, AppState>,
    link_id: Option<String>,
) -> Result<Vec<proto::GuardianShareRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.share.list",
            move |db| proto::list_shares(db.conn(), link_id.as_deref()),
        )
        .await
}

/// Preview what each named linked adult will see before the first answer of `attempt_id`.
#[tauri::command]
pub async fn guardian_preview_assessment_disclosure(
    state: State<'_, AppState>,
    attempt_id: String,
    is_practice: bool,
) -> Result<Vec<proto::AssessmentDisclosurePreview>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.disclosure.preview",
            move |db| proto::preview_assessment_disclosure(db.conn(), &attempt_id, is_practice),
        )
        .await
}

/// Lock per-attempt disclosure terms before the first answer.
#[tauri::command]
pub async fn guardian_lock_assessment_disclosure(
    state: State<'_, AppState>,
    attempt_id: String,
    is_practice: bool,
    entries: Vec<proto::AssessmentDisclosureInput>,
) -> Result<Vec<proto::AssessmentDisclosureRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.disclosure.lock",
            move |db| {
                proto::lock_assessment_disclosure(db.conn(), &attempt_id, is_practice, &entries)
            },
        )
        .await
}

/// List sanitized received activity items for one child link (guardian side).
#[tauri::command]
pub async fn guardian_list_activity_items(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<Vec<proto::GuardianActivityItemRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.activity.items",
            move |db| proto::list_activity_items(db.conn(), &link_id),
        )
        .await
}

/// List ward-side outbound queue records (optionally filtered to one `link_id`).
#[tauri::command]
pub async fn guardian_list_outbox(
    state: State<'_, AppState>,
    link_id: Option<String>,
) -> Result<Vec<proto::GuardianOutboxRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.outbox.list",
            move |db| proto::list_outbox(db.conn(), link_id.as_deref()),
        )
        .await
}

async fn get_link(
    db_executor: &DatabaseExecutor,
    lease: crate::profile::scope::ProfileLease,
    link_id: &str,
) -> Result<GuardianLinkInfo, String> {
    let link_id = link_id.to_string();
    db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease,
            "guardian.link.get",
            move |db| {
                db.conn()
                    .query_row(
                        "SELECT id, side, peer_did, peer_display_name, status, child_birthdate, \
                         created_at, last_sync_at, linked_from, paused_at, resume_from, link_label \
                         FROM guardian_links WHERE id = ?1",
                        rusqlite::params![link_id],
                        row_to_link,
                    )
                    .map_err(|error| error.to_string())
            },
        )
        .await
}

#[cfg(test)]
#[path = "guardian_tests.rs"]
mod tests;
