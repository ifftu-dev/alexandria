//! Active-profile safety controls. Only the holder of an authorised
//! organisation key can issue or replace an independent appointment.
use crate::profile::scope::ProfileState as State;
use anyhow::{ensure, Result as Fallible};
use futures::StreamExt;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    commands::pairing::NodeHandle,
    crypto::wallet,
    db::executor::{DatabaseExecutor, DatabaseWorkload},
    domain::safety::{
        self,
        appointment::{self, Document, Endpoint},
        Action, Envelope, Exchange, Receipt,
    },
    p2p::guardian::{GuardianRequest, GuardianResponse},
    profile::scope::ProfileLease,
    AppState,
};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

async fn local<T: Send + 'static>(
    state: &State<'_, AppState>,
    work: impl FnOnce(&Connection) -> Fallible<T> + Send + 'static,
) -> Result<T, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "safety.local",
            move |db| work(db.conn()).map_err(|e| e.to_string()),
        )
        .await
}

async fn exchange(
    node: &NodeHandle,
    executor: &DatabaseExecutor,
    lease: &ProfileLease,
    peer: &str,
    addresses: Vec<libp2p::Multiaddr>,
    packet: Envelope,
    verify: impl FnOnce(&Connection) -> Fallible<()> + Send + 'static,
) -> Result<GuardianResponse, String> {
    let peer = peer.parse().map_err(|_| "invalid destination")?;
    let send = node
        .lock()
        .await
        .as_ref()
        .ok_or("network unavailable")?
        .reserve_guardian_request_at(peer, addresses)
        .await
        .map_err(|e| e.to_string())?;
    let reply = executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "safety.dispatch",
            move |db| {
                verify(db.conn()).map_err(|e| e.to_string())?;
                Ok(send(GuardianRequest::Safety(packet)))
            },
        )
        .await?;
    reply
        .await
        .map_err(|_| "network unavailable")?
        .map_err(|e| e.to_string())
}

async fn deliver(
    node: &NodeHandle,
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    route: &str,
    action: Action,
    profile: &crate::network_profile::NetworkProfile,
) -> Result<Receipt, String> {
    let id = route.to_owned();
    let transfer = db
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "safety.prepare",
            move |db| {
                safety::destination(db.conn(), &id, now())
                    .and_then(|d| Exchange::new(d, action))
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    let transfer = std::sync::Arc::new(transfer);
    if let Some((domain, signer)) = &transfer.signer {
        if !profile.safety_organisation_domains.contains(domain) {
            return Ok(Receipt::Unavailable);
        }
        let lookup = domain.clone();
        let cached = db
            .execute(
                DatabaseWorkload::Learner,
                lease.clone(),
                "safety.signer",
                move |db| crate::org_trust::cached(db.conn(), &lookup),
            )
            .await?;
        let active = match cached {
            Some((desc, fetched))
                if (0..crate::org_trust::DESCRIPTOR_TTL_SECS).contains(&(now() - fetched)) =>
            {
                desc
            }
            _ => {
                let desc = crate::org_trust::fetch_descriptor(domain).await?;
                let save = desc.clone();
                db.execute(
                    DatabaseWorkload::Learner,
                    lease.clone(),
                    "safety.signer-refresh",
                    move |db| crate::org_trust::store(db.conn(), &save, now()),
                )
                .await?;
                desc
            }
        };
        if !active.keys.contains(signer) {
            return Ok(Receipt::Unavailable);
        }
    }
    let check = || {
        let transfer = transfer.clone();
        move |conn: &Connection| transfer.check_destination(conn, now())
    };
    let permission = match transfer.challenge().map_err(|e| e.to_string())? {
        Some((peer, c)) => Some(
            exchange(
                node,
                db,
                lease,
                &peer,
                transfer.addresses(&peer),
                c,
                check(),
            )
            .await?,
        ),
        None => None,
    };
    // A live refusal from the addressed authority makes a previously tested route unavailable.
    if matches!(permission, Some(GuardianResponse::Unauthorized)) {
        return Ok(Receipt::Unavailable);
    }
    let packet = transfer.packet(permission).map_err(|e| e.to_string())?;
    let reply = exchange(
        node,
        db,
        lease,
        &transfer.peer,
        transfer.addresses(&transfer.peer),
        packet,
        check(),
    )
    .await?;
    if matches!(reply, GuardianResponse::Unauthorized) {
        return Ok(Receipt::Unavailable);
    }
    transfer.finish(reply).map_err(|e| e.to_string())
}

async fn background_available(
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
) -> Result<bool, String> {
    if node.lock().await.is_none() {
        return Ok(false);
    }
    db.execute(
        DatabaseWorkload::Background,
        lease.clone(),
        "safety.background-permission",
        |db| {
            db.conn()
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_identity WHERE activation_state='active')",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())
        },
    )
    .await
}

pub(crate) async fn sync(
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
    identity: impl std::future::Future<Output = Result<libp2p::identity::Keypair, String>>,
    profile: &crate::network_profile::NetworkProfile,
) -> Result<(), String> {
    if background_available(db, lease, node).await? {
        return sync_selected(db, lease, node, None, profile).await;
    }
    // Pending learners can retry only a request they already addressed and sent.
    // Never probe the directory or start the normal profile network here.
    let routes = db.execute(DatabaseWorkload::Background,lease.clone(),"safety.waiting-routes",|db| {
        let mut stmt = db.conn().prepare("SELECT DISTINCT contact_id FROM safety_help_requests
          WHERE stopped_at IS NULL AND is_simulated_pilot=0 AND delivery_status IN ('waiting_for_connection','delivered')
          AND EXISTS (SELECT 1 FROM local_identity WHERE activation_state='pending_guardian')").map_err(|e|e.to_string())?;
        let rows=stmt.query_map([],|r|r.get::<_,String>(0)).map_err(|e|e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e|e.to_string())
    }).await?;
    if routes.is_empty() {
        return Ok(());
    }
    lease
        .clone()
        .run_until_closed(async {
            let client = crate::p2p::network::P2pNode::safety_sender(identity.await?)
                .map_err(|e| e.to_string())?;
            let transport = std::sync::Arc::new(tokio::sync::Mutex::new(Some(client)));
            for route in routes {
                sync_selected(db, lease, &transport, Some(route), profile).await?;
            }
            Ok(())
        })
        .await
        .ok_or("profile closed")?
}

async fn sync_selected(
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
    route: Option<String>,
    profile: &crate::network_profile::NetworkProfile,
) -> Result<(), String> {
    let rows = db
        .execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "safety.pending",
            move |db| {
                let mut statement = db.conn().prepare(
            "SELECT id,contact_id,message_text,delivery_status FROM safety_help_requests
             WHERE delivery_status!='seen' AND stopped_at IS NULL AND is_simulated_pilot=0 AND (?1 IS NULL OR contact_id=?1) ORDER BY created_at"
        ).map_err(|e| e.to_string())?;
                let rows = statement
                    .query_map([route], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    for (id, route, words, status) in rows {
        let request = id.parse::<Uuid>().map_err(|e| e.to_string())?;
        let action = if status == "delivered" {
            Action::Receipt { id: request }
        } else {
            Action::Send { id: request, words }
        };
        let Ok(receipt) = deliver(node, db, lease, &route, action, profile).await else {
            continue;
        };
        db.execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "safety.record-receipt",
            move |db| {
                safety::record_receipt(db.conn(), &id, &route, receipt)
                    .map_err(|e| e.to_string())?;
                Ok(())
            },
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn check_routes(
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
) -> Result<(), String> {
    if !background_available(db, lease, node).await? {
        return Ok(());
    }
    let routes = db
        .execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "safety.discover",
            |db| safety::candidates(db.conn(), now()).map_err(|e| e.to_string()),
        )
        .await?;
    let profile = network()?;
    futures::stream::iter(routes)
        .for_each_concurrent(4, |route| async move {
            if let Ok(receipt) = deliver(node, db, lease, &route, Action::Probe, profile).await {
                let _ = db
                    .execute(
                        DatabaseWorkload::Background,
                        lease.clone(),
                        "safety.probe-result",
                        move |db| {
                            safety::note_probe(db.conn(), &route, receipt, now())
                                .map_err(|e| e.to_string())
                        },
                    )
                    .await;
            }
        })
        .await;
    Ok(())
}

fn learner_endpoint(
    key: &alexandria_verify::vc::sign::HybridSigningKey,
    device_id: &[u8; 32],
) -> Result<Endpoint, String> {
    let peer = crate::p2p::network::derive_libp2p_keypair(&key.ed25519().to_bytes(), device_id)
        .map_err(|e| e.to_string())?
        .public()
        .to_peer_id();
    Ok(Endpoint {
        did: key.short_did().as_str().into(),
        did_document: Some(key.long_did().as_str().into()),
        peer: peer.to_string(),
        addresses: Vec::new(),
    })
}

async fn learner_identity(
    state: &State<'_, AppState>,
) -> Result<
    (
        alexandria_verify::vc::sign::HybridSigningKey,
        x_wing::DecapsulationKey,
        Endpoint,
    ),
    String,
> {
    let w = wallet::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let key = w.hybrid_signing_key();
    let sealing_key = (*w.sealing_xwing_key).clone();
    let device =
        crate::p2p::device_id::load_or_create(&state.app_data_dir).map_err(|e| e.to_string())?;
    let endpoint = learner_endpoint(&key, &device)?;
    Ok((key, sealing_key, endpoint))
}

#[tauri::command]
pub async fn safety_help_view(
    state: State<'_, AppState>,
    include_endpoint: Option<bool>,
) -> Result<safety::HelpView, String> {
    let mut view = local(&state, |conn| safety::view(conn, now())).await?;
    view.can_provision = !network()?.safety_organisation_domains.is_empty();
    if view.can_provision && include_endpoint == Some(true) {
        view.endpoint = Some(learner_identity(&state).await?.2);
    }
    Ok(view)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LearnerHelpAction {
    OpenHelpDirectory {},
    InstallLearnerAppointment { code: String },
}

// The same route-scoped entry point serves the ordinary and pre-handover page.
// The optional client exists only for this command and drops on profile close.
async fn refresh_selected(
    db: &DatabaseExecutor,
    lease: &ProfileLease,
    node: &NodeHandle,
    route: String,
    identity: impl std::future::Future<Output = Result<libp2p::identity::Keypair, String>>,
    profile: &crate::network_profile::NetworkProfile,
) -> Result<(), String> {
    let selected = route.clone();
    db.execute(
        DatabaseWorkload::Learner,
        lease.clone(),
        "safety.selected",
        move |db| {
            safety::destination(db.conn(), &selected, now())
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    )
    .await?;
    lease
        .clone()
        .run_until_closed(async {
            let temporary;
            let transport = if node.lock().await.is_some() {
                node
            } else {
                let client = crate::p2p::network::P2pNode::safety_sender(identity.await?)
                    .map_err(|e| e.to_string())?;
                temporary = std::sync::Arc::new(tokio::sync::Mutex::new(Some(client)));
                &temporary
            };
            let Ok(receipt) = deliver(transport, db, lease, &route, Action::Probe, profile).await
            else {
                // Losing the connection cannot establish whether an earlier packet arrived.
                return Ok(());
            };
            let ready = receipt == Receipt::Ready;
            let id = route.clone();
            db.execute(
                DatabaseWorkload::Learner,
                lease.clone(),
                "safety.selected-probe",
                move |db| {
                    safety::note_probe(db.conn(), &id, receipt, now()).map_err(|e| e.to_string())
                },
            )
            .await?;
            if !ready {
                return Ok(());
            }
            sync_selected(db, lease, transport, Some(route), profile).await
        })
        .await
        .ok_or_else(|| "profile closed".to_string())?
}

#[tauri::command]
pub async fn safety_help_refresh(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    route: Option<String>,
    action: Option<LearnerHelpAction>,
) -> Result<safety::HelpView, String> {
    if action.is_some() && route.is_some() {
        return Err("choose one safety action".into());
    }
    if let Some(LearnerHelpAction::OpenHelpDirectory {}) = action {
        // Only the fixed public directory is opened. No profile or request
        // information is passed to the external browser.
        crate::ai_auth::open_browser_on_main(&app, "https://childhelplineinternational.org/child-network-landing-page/find-a-child-helpline/".into())
            .await.map_err(|e|e.to_string())?;
    }
    if let Some(LearnerHelpAction::InstallLearnerAppointment { code }) = action {
        let document = parse_appointment(&code)?;
        let (key, sealing_key, endpoint) = learner_identity(&state).await?;
        if document.appointment.learner.did != endpoint.did
            || document.appointment.learner.peer != endpoint.peer
        {
            return Err("appointment belongs to another learner or device".into());
        }
        let profile = network()?;
        let desc = descriptor(&document.proof.domain).await?;
        local(&state, move |conn| {
            appointment::install_learner(
                conn,
                profile,
                &desc,
                &document,
                &key,
                &sealing_key,
                &endpoint.peer,
                now(),
            )?;
            crate::org_trust::store(conn, &desc, now()).map_err(anyhow::Error::msg)
        })
        .await?;
    }
    if let Some(route) = route {
        refresh_selected(
            &state.db_executor,
            &state.profile_lease(),
            &state.p2p_node,
            route,
            super::p2p::profile_transport_identity(&state),
            network()?,
        )
        .await?;
    }
    safety_help_view(state, None).await
}

#[tauri::command]
pub async fn safety_help_send(
    state: State<'_, AppState>,
    route: String,
    words: String,
) -> Result<String, String> {
    local(&state, move |conn| {
        safety::queue(conn, &route, &words, now())
    })
    .await
}

#[tauri::command]
pub async fn safety_inbox(
    state: State<'_, AppState>,
    link: Option<String>,
) -> Result<Vec<safety::InboxItem>, String> {
    local(&state, move |conn| safety::inbox(conn, link.as_deref())).await
}
#[tauri::command]
pub async fn safety_read(
    state: State<'_, AppState>,
    route: String,
    id: String,
) -> Result<String, String> {
    local(&state, move |conn| safety::read(conn, &route, &id)).await
}
#[tauri::command]
pub async fn safety_family_available(
    state: State<'_, AppState>,
    link: String,
) -> Result<bool, String> {
    local(&state, move |conn| safety::available(conn, &link)).await
}
#[tauri::command]
pub async fn safety_set_family_available(
    state: State<'_, AppState>,
    link: String,
    available: bool,
) -> Result<(), String> {
    local(&state, move |conn| {
        safety::set_available(conn, &link, available)
    })
    .await
}
#[tauri::command]
pub async fn safety_approve_room(
    state: State<'_, AppState>,
    link: String,
    ticket: String,
) -> Result<(), String> {
    let id = link.clone();
    let approval = local(&state, move |conn| safety::approve_room(conn, &id, &ticket)).await?;
    let reply = exchange(
        &state.p2p_node,
        &state.db_executor,
        &state.profile_lease(),
        &approval.peer,
        approval.addresses.clone(),
        approval.envelope.clone(),
        move |conn| {
            let active: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM guardian_links WHERE id=?1 AND side='guardian'
                 AND status='active' AND revoke_pending=0)",
                [link],
                |row| row.get(0),
            )?;
            ensure!(active, "link unavailable");
            Ok(())
        },
    )
    .await?;
    approval.confirm(reply).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn safety_block_invitation(
    state: State<'_, AppState>,
    ticket: String,
) -> Result<(), String> {
    local(&state, move |conn| {
        crate::tutoring::safety::block(conn, &ticket)
    })
    .await
}

#[derive(Serialize)]
pub struct Settings {
    pub endpoint: Endpoint,
    pub domains: Vec<String>,
}

async fn identity(
    state: &State<'_, AppState>,
) -> Result<
    (
        alexandria_verify::vc::sign::HybridSigningKey,
        x_wing::DecapsulationKey,
        Endpoint,
    ),
    String,
> {
    let w = wallet::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let key = w.hybrid_signing_key();
    let sealing_key = (*w.sealing_xwing_key).clone();
    let did = w.did.clone();
    let status = state
        .p2p_node
        .lock()
        .await
        .as_ref()
        .ok_or("network unavailable")?
        .status()
        .await
        .map_err(|e| e.to_string())?;
    let peer = status.peer_id.ok_or("network unavailable")?;
    // The ordinary swarm can use an existing circuit by relay ID alone. A
    // fresh sender also needs the relay's transport address. Publish only
    // the configured routes for reservations this device actually holds.
    let mut addresses = Vec::new();
    for reservation in status.relay_addresses {
        for relay in &network()?.relays {
            let circuit = format!("/p2p/{}/p2p-circuit", relay.peer_id);
            if reservation == circuit {
                for ip in &relay.fallback_ips {
                    let protocol = if ip.is_ipv4() { "ip4" } else { "ip6" };
                    addresses.push(format!(
                        "/{protocol}/{ip}/tcp/{}{circuit}/p2p/{peer}",
                        relay.port
                    ));
                }
            }
        }
    }
    addresses.extend(
        status
            .listening_addresses
            .into_iter()
            .filter(|s| !s.contains("/127.0.0.1/") && !s.contains("/::1/")),
    );
    addresses.dedup();
    addresses.truncate(16);
    let did_document = Some(key.long_did().as_str().into());
    Ok((
        key,
        sealing_key,
        Endpoint {
            did: did.as_str().into(),
            did_document,
            peer,
            addresses,
        },
    ))
}

fn network() -> Result<&'static crate::network_profile::NetworkProfile, String> {
    crate::network_profile::embedded_preprod().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn safety_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    Ok(Settings {
        endpoint: identity(&state).await?.2,
        domains: network()?.safety_organisation_domains.clone(),
    })
}

async fn descriptor(domain: &str) -> Result<alexandria_verify::org::OrgDescriptor, String> {
    if !network()?
        .safety_organisation_domains
        .iter()
        .any(|d| d == domain)
    {
        return Err("organisation has no safety appointment authority".into());
    }
    crate::org_trust::fetch_descriptor(domain).await
}

fn parse_appointment(code: &str) -> Result<Document, String> {
    if code.len() > 64_000 {
        return Err("appointment is too large".into());
    }
    serde_json::from_str(code).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn safety_install_appointment(
    state: State<'_, AppState>,
    code: String,
) -> Result<(), String> {
    let doc = parse_appointment(&code)?;
    let desc = descriptor(&doc.proof.domain).await?;
    let (key, sealing_key, endpoint) = identity(&state).await?;
    let profile = network()?;
    local(&state, move |conn| {
        crate::org_trust::store(conn, &desc, now()).map_err(anyhow::Error::msg)?;
        appointment::install(
            conn,
            profile,
            &desc,
            &doc,
            &key,
            &sealing_key,
            &endpoint.peer,
            now(),
        )
    })
    .await
}

#[tauri::command]
pub async fn safety_issue_appointment(
    state: State<'_, AppState>,
    domain: String,
    learner: Endpoint,
    recipient: Endpoint,
    recipient_name: String,
    enabled: bool,
) -> Result<String, String> {
    let desc = descriptor(&domain).await?;
    let (key, sealing_key, authority) = identity(&state).await?;
    let profile = network()?;
    local(&state, move |conn| {
        let doc = appointment::issue(
            conn,
            profile,
            &desc,
            &key,
            &sealing_key,
            authority,
            appointment::Decision {
                learner,
                recipient,
                recipient_name,
                enabled,
            },
            now(),
        )?;
        Ok(serde_json::to_string(&doc)?)
    })
    .await
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;
