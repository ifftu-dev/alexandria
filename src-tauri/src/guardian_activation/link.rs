//! The adult's link request: rebuilt from the stored pending link and sent
//! to the learner's device. The tracker's pacer and the periodic sync both
//! send it through [`retry_pending_link`].

use rusqlite::OptionalExtension;

use crate::crypto::guardian as invite_codec;
use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::p2p::guardian::{
    self as proto, GuardianActivityPayload, GuardianRequest, GuardianResponse,
};
use crate::p2p::network::NodeHandle;

/// What one link request from the adult's device achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkOutcome {
    /// The learner's device completed the link; it is active here.
    Linked,
    /// The learner's device holds the offer and has not said yes yet.
    /// `first` is set the first time it said so.
    Waiting { first: bool },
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
) -> Result<LinkOutcome, String> {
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
                            let now = proto::now_utc_rfc3339();
                            let activated = db
                                .conn()
                                .execute(
                                    "UPDATE guardian_links \
                                     SET status = 'active', updated_at = datetime('now'), \
                                         activated_at = ?2, peer_seen_at = ?2, \
                                         offer_seen_at = COALESCE(offer_seen_at, ?2) \
                                     WHERE id = ?1 AND status = 'pending' AND side = 'guardian'",
                                    rusqlite::params![link_id, now],
                                )
                                .map_err(|error| error.to_string())?;
                            if activated != 1 {
                                return Err("link changed during pairing".into());
                            }
                            proto::apply_activity_payload(db.conn(), &link_id, &payload)?;
                            Ok(LinkOutcome::Linked)
                        })
                    },
                )
                .await
        }
        GuardianResponse::Acknowledged { .. } => {
            let link_id = link_id.to_string();
            db_executor
                .execute(
                    workload,
                    lease.clone(),
                    "guardian.link.waiting",
                    move |db| {
                        let now = proto::now_utc_rfc3339();
                        let first = db
                            .conn()
                            .execute(
                                "UPDATE guardian_links SET offer_seen_at = ?2 \
                             WHERE id = ?1 AND side = 'guardian' AND offer_seen_at IS NULL",
                                rusqlite::params![link_id, now],
                            )
                            .map_err(|error| error.to_string())?
                            == 1;
                        db.conn()
                            .execute(
                                "UPDATE guardian_links SET peer_seen_at = ?2 WHERE id = ?1",
                                rusqlite::params![link_id, now],
                            )
                            .map_err(|error| error.to_string())?;
                        Ok(LinkOutcome::Waiting { first })
                    },
                )
                .await
        }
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
pub(crate) async fn retry_pending_link(
    db_executor: &DatabaseExecutor,
    lease: &crate::profile::scope::ProfileLease,
    workload: DatabaseWorkload,
    node_handle: &NodeHandle,
    link_id: &str,
) -> Result<LinkOutcome, String> {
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
