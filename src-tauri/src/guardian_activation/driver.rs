//! Runs the [`Pacer`](super::Pacer): the adult's device sends its link
//! request again, and the learner's device tells the adult's it is open
//! (and whether it said yes), whenever the pacer says so.

use std::time::Duration;

use chrono::Utc;
use tauri::{Emitter, Manager};

use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::jobs::{spawn_app_job, AppJob};
use crate::p2p::guardian::{self as proto, GuardianResponse};
use crate::profile::scope::{ProfileLease, ProfileSession};

use super::link::{retry_pending_link, LinkOutcome};
use super::Pacer;
use crate::p2p::network::NodeHandle;

/// Emitted to the webview whenever a tracker entry may have changed.
pub const EVENT_CHANGED: &str = "guardian-activation:changed";

/// One exchange gives up after this long.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(15);

/// Pacer entries for the learner's side are keyed apart from link ids.
const OFFER_KEY: &str = "offer:";

/// Tell the webview the tracker changed under `session`, unless a lock or
/// profile switch came in between.
pub fn announce_changed<R: tauri::Runtime>(app: &tauri::AppHandle<R>, session: &ProfileSession) {
    let Some(state) = app.try_state::<crate::AppState>() else {
        return;
    };
    let Some(announcement) = crate::notifications::announcement(&state, session) else {
        return;
    };
    if let Err(error) = app.emit(
        EVENT_CHANGED,
        serde_json::json!({ "session": announcement.session }),
    ) {
        log::debug!("guardian activation: emit failed: {error}");
    }
}

/// What the learner's device needs to tell the adult's it is open.
struct OfferTarget {
    link_id: String,
    peer: String,
    key: [u8; 32],
    answered: bool,
}

/// Send a presence marker for one learner-side offer, found by `column`
/// (`offer_id` or `code_hash`), and record the answer.
async fn ping(
    db_executor: &DatabaseExecutor,
    lease: &ProfileLease,
    workload: DatabaseWorkload,
    node: &NodeHandle,
    column: &'static str,
    value: &str,
) -> Result<(), String> {
    let lookup = value.to_string();
    let target: OfferTarget = db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.activation.offer",
            move |db| {
                let sql = format!(
                    "SELECT offer_link_id, offer_peer_id, shared_key, confirmed \
                 FROM guardian_pending_invites WHERE {column} = ?1 \
                 AND offer_link_id IS NOT NULL AND offer_peer_id IS NOT NULL \
                 AND expires_at >= datetime('now')"
                );
                let (link_id, peer, key, answered): (String, String, Vec<u8>, bool) = db
                    .conn()
                    .query_row(&sql, [&lookup], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })
                    .map_err(|e| format!("offer unavailable: {e}"))?;
                let key: [u8; 32] = key
                    .try_into()
                    .map_err(|_| "stored key malformed".to_string())?;
                Ok(OfferTarget {
                    link_id,
                    peer,
                    key,
                    answered,
                })
            },
        )
        .await?;
    let request = proto::presence_request(
        &target.key,
        &target.link_id,
        target.answered,
        Utc::now().timestamp(),
    )?;
    let peer: libp2p::PeerId = target.peer.parse().map_err(|e| format!("bad peer: {e}"))?;
    let response = exchange(node, peer, request).await?;
    if !matches!(response, GuardianResponse::Present { .. }) {
        return Err(format!("not heard: {response:?}"));
    }
    let link_id = target.link_id;
    db_executor
        .execute(
            workload,
            lease.clone(),
            "guardian.activation.seen",
            move |db| {
                db.conn()
                    .execute(
                        "UPDATE guardian_pending_invites SET peer_seen_at = ?2, offer_seen = 1 \
                     WHERE offer_link_id = ?1",
                        rusqlite::params![link_id, proto::now_utc_rfc3339()],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(())
            },
        )
        .await
}

/// One guardian exchange with `peer`, without holding the node while it waits.
async fn exchange(
    node: &NodeHandle,
    peer: libp2p::PeerId,
    request: proto::GuardianRequest,
) -> Result<GuardianResponse, String> {
    let dispatch = {
        let node = node.lock().await;
        node.as_ref()
            .ok_or("P2P node not running")?
            .reserve_guardian_request_at(peer, Vec::new())
            .await
            .map_err(|e| e.to_string())?
    };
    tokio::time::timeout(EXCHANGE_TIMEOUT, dispatch(request))
        .await
        .map_err(|_| "no answer".to_string())?
        .map_err(|_| "guardian exchange closed".to_string())?
        .map_err(|e| e.to_string())
}

/// Learner side: tell the adult's device behind `offer_id` that this device
/// is open, and whether the learner said yes.
pub(crate) async fn ping_offer(
    db_executor: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
    offer_id: &str,
) -> Result<(), String> {
    ping(
        db_executor,
        lease,
        DatabaseWorkload::Learner,
        node,
        "offer_id",
        offer_id,
    )
    .await
}

/// Everything the pacer may try: the adult's pending links, and the learner's
/// offers (keyed by invite hash).
async fn targets(
    db_executor: &DatabaseExecutor,
    lease: &ProfileLease,
) -> Result<Vec<String>, String> {
    db_executor
        .execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "guardian.activation.targets",
            |db| {
                let mut stmt = db
                    .conn()
                    .prepare(
                        "SELECT id FROM guardian_links WHERE side = 'guardian' AND status = 'pending' \
                         UNION ALL \
                         SELECT ?1 || code_hash FROM guardian_pending_invites \
                         WHERE offer_peer_id IS NOT NULL AND expires_at >= datetime('now')",
                    )
                    .map_err(|e| e.to_string())?;
                let ids = stmt
                    .query_map([OFFER_KEY], |r| r.get(0))
                    .map_err(|e| e.to_string())?
                    .collect::<rusqlite::Result<Vec<String>>>()
                    .map_err(|e| e.to_string())?;
                Ok(ids)
            },
        )
        .await
}

/// One try for one pacer entry. Returns whether to try again at once.
async fn attempt(
    db_executor: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
    id: &str,
) -> bool {
    if let Some(code_hash) = id.strip_prefix(OFFER_KEY) {
        let result = ping(
            db_executor,
            lease,
            DatabaseWorkload::Background,
            node,
            "code_hash",
            code_hash,
        )
        .await;
        if let Err(error) = result {
            log::debug!("guardian activation: offer ping: {error}");
        }
        return false;
    }
    match retry_pending_link(db_executor, lease, DatabaseWorkload::Background, node, id).await {
        // The learner's device holds the offer now; coming back at once lets
        // it show the pictures without waiting a round.
        Ok(LinkOutcome::Waiting { first }) => first,
        Ok(LinkOutcome::Linked) => false,
        Err(error) => {
            log::debug!("guardian activation: retry {id}: {error}");
            false
        }
    }
}

/// Run the pacer for as long as the app runs.
pub fn spawn<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    spawn_app_job(AppJob::GuardianPairing, async move {
        loop {
            let Some(pacer) = app.try_state::<Pacer>() else {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            pacer.wait(Duration::from_secs(1)).await;
            if !pacer.busy(Utc::now()) {
                continue;
            }
            let Some(state) = app.try_state::<crate::AppState>() else {
                continue;
            };
            let Some(lease) = state
                .profile_operations
                .session()
                .and_then(|session| state.profile_operations.admit(&session).ok())
            else {
                pacer.clear();
                continue;
            };
            let Ok(ids) = targets(&state.db_executor, &lease).await else {
                continue;
            };
            for id in pacer.due(Utc::now(), &ids) {
                let app = app.clone();
                let lease = lease.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app.state::<crate::AppState>();
                    let session = lease.session_id().clone();
                    let again = lease
                        .clone()
                        .run_until_closed(attempt(&state.db_executor, &lease, &state.p2p_node, &id))
                        .await
                        .unwrap_or(false);
                    drop(lease);
                    app.state::<Pacer>().finished(&id, Utc::now(), again);
                    announce_changed(&app, &session);
                });
            }
        }
    });
}
