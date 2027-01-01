//! Sending this device's status and taking other people's.
//!
//! The app reports whether Alexandria is on screen ([`Runtime::set_on_screen`]).
//! [`spawn`] runs one loop for the app's lifetime: it sends at once when the
//! screen state or a choice changes, repeats "Open now" while on screen, and
//! repeats the last seen now and then while the app runs in the background.
//!
//! Where a status goes depends on the sender's [`Reach`]:
//!
//! | Reach        | Classrooms (group key) | Guardian links (link key) | Presence topic |
//! |--------------|------------------------|---------------------------|----------------|
//! | `Everyone`   |                        | yes                       | yes            |
//! | `Shared`     | yes                    | yes                       |                |
//! | `Guardians`  |                        | the learner's guardians   |                |
//! | `Nobody`     |                        |                           |                |
//!
//! A channel that stops being reached gets one [`withdrawal`], so the people
//! on it forget the status instead of keeping it until it ages out.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

use super::{
    effective_policy, status_now, store, withdrawal, Audience, ChildRules, LastSeen, OwnChoices,
    Policy, Reach, Status, MAX_STATUS_BYTES,
};
use crate::db::executor::DatabaseWorkload;
use crate::jobs::{spawn_app_job, AppJob};
use crate::outbound::{self, Purpose};
use crate::p2p::guardian::{self as proto, GuardianRequest, GuardianResponse};
use crate::p2p::types::SignedGossipMessage;
use crate::settings::{registry::keys, SettingsStore};

/// Emitted to the webview when what someone may see of another person changed.
pub const EVENT_CHANGED: &str = "presence:changed";

const STATUS_PURPOSE: &str = "guardian-online-status";
const RULES_PURPOSE: &str = "guardian-presence-rules";
/// One guardian exchange gives up after this long.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);
/// How often undelivered guardian rules are tried again.
const RULES_RETRY_SECS: i64 = 30;
/// How often old statuses are forgotten.
const PRUNE_SECS: i64 = 3_600;

/// Bumped when a guardian's rules arrive, so the learner's next status
/// follows them at once.
static RULES_GENERATION: AtomicU64 = AtomicU64::new(0);

pub(crate) fn rules_arrived() {
    RULES_GENERATION.fetch_add(1, Ordering::Relaxed);
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// This device's zone at `at`, in seconds east of UTC: where its "today"
/// and "this week" end.
fn utc_offset(at: i64) -> i64 {
    use chrono::{Offset, TimeZone};
    chrono::Local
        .timestamp_opt(at, 0)
        .single()
        .map_or(0, |time| i64::from(time.offset().fix().local_minus_utc()))
}

// ── The app's screen state ─────────────────────────────────────────

#[derive(Default)]
struct Screen {
    /// The app has said at least once whether it is on screen.
    reported: bool,
    on_screen: bool,
    left_at: i64,
    /// Something changed that the people reached should hear now.
    dirty: bool,
}

/// Whether Alexandria is on screen, and whether a status is due now.
#[derive(Default)]
pub struct Runtime {
    screen: Mutex<Screen>,
    wake: tokio::sync::Notify,
}

impl Runtime {
    fn with<T>(&self, f: impl FnOnce(&mut Screen) -> T) -> T {
        let mut screen = self.screen.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut screen)
    }

    /// The app came on screen or left it. Leaving is sent at once, so the
    /// people who see the dot turn it amber within seconds.
    pub fn set_on_screen(&self, on_screen: bool, now: i64) {
        let changed = self.with(|screen| {
            let changed = !screen.reported || screen.on_screen != on_screen;
            if screen.on_screen && !on_screen {
                screen.left_at = now;
            }
            if !screen.reported && !on_screen {
                screen.left_at = now;
            }
            screen.reported = true;
            screen.on_screen = on_screen;
            screen.dirty |= changed;
            changed
        });
        if changed {
            self.wake.notify_one();
        }
    }

    /// A choice changed: send under the new one now.
    pub fn poke(&self) {
        self.with(|screen| screen.dirty = true);
        self.wake.notify_one();
    }

    fn take(&self) -> (bool, bool, i64, bool) {
        self.with(|screen| {
            let dirty = std::mem::take(&mut screen.dirty);
            (screen.reported, screen.on_screen, screen.left_at, dirty)
        })
    }

    async fn wait(&self, at_most: Duration) {
        let _ = tokio::time::timeout(at_most, self.wake.notified()).await;
    }
}

// ── What this device sends ─────────────────────────────────────────

/// The people a status reached last time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Channels {
    public: bool,
    classrooms: BTreeSet<String>,
    links: BTreeSet<String>,
}

/// A guardian link to send to.
struct LinkTarget {
    link_id: String,
    peer: String,
    key: [u8; 32],
}

/// Everything one round sends.
struct Outgoing {
    public: Vec<Vec<u8>>,
    classrooms: Vec<(String, Vec<u8>)>,
    links: Vec<(LinkTarget, Status)>,
    channels: Channels,
}

/// This device's own identity, as its statuses carry it.
#[derive(Clone)]
struct Identity {
    did: String,
    did_long: String,
    signing_key: SigningKey,
}

/// The status as the presence topic carries it: with the sender's long-form
/// DID, so anyone can check the envelope key belongs to `status.did`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicStatus {
    status: Status,
    did_document: String,
}

/// The sender's own choices, from settings.
pub(crate) fn own_choices(conn: &Connection) -> OwnChoices {
    OwnChoices {
        audience: Audience::parse(&SettingsStore::get(conn, keys::PRESENCE_AUDIENCE)),
        last_seen: LastSeen::parse(&SettingsStore::get(conn, keys::PRESENCE_LAST_SEEN))
            .unwrap_or(LastSeen::Roughly),
        hide_last_seen: SettingsStore::get(conn, keys::PRESENCE_HIDE_LAST_SEEN),
    }
}

/// Whether this account is supervised: a minor by birthdate, or looked after
/// through an active guardian link.
pub(crate) fn supervised(conn: &Connection) -> bool {
    crate::guardian_approval::supervised(conn).unwrap_or(true)
}

/// The policy this device sends under now.
pub(crate) fn policy(conn: &Connection) -> Result<Policy, String> {
    let supervised = supervised(conn);
    let rules: Vec<ChildRules> = if supervised {
        store::guardian_rules(conn)?
    } else {
        Vec::new()
    };
    Ok(effective_policy(own_choices(conn), supervised, &rules))
}

/// Classrooms this device is a member of and holds a key for.
fn member_classrooms(conn: &Connection, did: &str) -> Result<BTreeSet<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT c.id FROM classrooms c \
             JOIN classroom_members m ON m.classroom_id = c.id AND m.did = ?1 \
             JOIN classroom_group_keys k ON k.classroom_id = c.id \
             WHERE c.owner_key IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map(params![did], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<BTreeSet<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

/// Active guardian links with a known device; `guardians_only` keeps the
/// links to this learner's own guardians.
fn links(conn: &Connection, guardians_only: bool) -> Result<Vec<LinkTarget>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, peer_peer_id, shared_key FROM guardian_links \
             WHERE status = 'active' AND peer_peer_id IS NOT NULL \
               AND (?1 = 0 OR side = 'ward')",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![guardians_only], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .filter_map(|(link_id, peer, key)| {
            Some(LinkTarget {
                link_id,
                peer,
                key: key.try_into().ok()?,
            })
        })
        .collect())
}

/// The channels `policy` reaches.
fn reached(
    conn: &Connection,
    policy: Policy,
    did: &str,
) -> Result<(Channels, Vec<LinkTarget>), String> {
    let (public, classrooms, link_targets) = match policy.reach {
        Reach::Everyone => (true, BTreeSet::new(), links(conn, false)?),
        Reach::Shared => (false, member_classrooms(conn, did)?, links(conn, false)?),
        Reach::Guardians => (false, BTreeSet::new(), links(conn, true)?),
        Reach::Nobody => (false, BTreeSet::new(), Vec::new()),
    };
    let channels = Channels {
        public,
        classrooms,
        links: link_targets.iter().map(|l| l.link_id.clone()).collect(),
    };
    Ok((channels, link_targets))
}

fn public_payload(identity: &Identity, status: Status) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&PublicStatus {
        status,
        did_document: identity.did_long.clone(),
    })
    .map_err(|e| e.to_string())
}

fn classroom_wire(conn: &Connection, classroom_id: &str, status: Status) -> Option<Vec<u8>> {
    let event = crate::classroom::types::ClassroomMetaEvent::OnlineStatus {
        classroom_id: classroom_id.to_string(),
        status,
    };
    crate::classroom::keys::meta_wire(conn, &event)
        .map_err(|e| log::debug!("[presence] {classroom_id}: {e}"))
        .ok()
}

/// Plan one round: the status now to the channels reached, and a goodbye
/// to the channels reached last time but not now. `previous` is `None` on
/// the first round, when every channel this device could reach is told.
fn plan(
    conn: &Connection,
    identity: &Identity,
    on_screen: bool,
    left_at: i64,
    previous: Option<&Channels>,
    now: i64,
) -> Result<Outgoing, String> {
    // Nothing is told about a profile that waits for its guardian.
    outbound::permit(conn, &Purpose::Account)?;
    let policy = policy(conn)?;
    let (channels, link_targets) = reached(conn, policy, &identity.did)?;
    let before = match previous {
        Some(previous) => previous.clone(),
        None => {
            let everyone = links(conn, false)?;
            Channels {
                public: true,
                classrooms: member_classrooms(conn, &identity.did)?,
                links: everyone.iter().map(|l| l.link_id.clone()).collect(),
            }
        }
    };
    let mut out = Outgoing {
        public: Vec::new(),
        classrooms: Vec::new(),
        links: Vec::new(),
        channels: channels.clone(),
    };
    let goodbye = withdrawal(&identity.did, now);
    if before.public && !channels.public {
        out.public.push(public_payload(identity, goodbye.clone())?);
    }
    for classroom_id in before.classrooms.difference(&channels.classrooms) {
        if let Some(wire) = classroom_wire(conn, classroom_id, goodbye.clone()) {
            out.classrooms.push((classroom_id.clone(), wire));
        }
    }
    let gone: BTreeSet<&String> = before.links.difference(&channels.links).collect();
    for target in links(conn, false)? {
        if gone.contains(&target.link_id) {
            out.links.push((target, goodbye.clone()));
        }
    }

    let Some(status) = status_now(
        policy,
        &identity.did,
        now,
        utc_offset(now),
        on_screen,
        left_at,
    ) else {
        return Ok(out);
    };
    if channels.public {
        out.public.push(public_payload(identity, status.clone())?);
    }
    for classroom_id in &channels.classrooms {
        if let Some(wire) = classroom_wire(conn, classroom_id, status.clone()) {
            out.classrooms.push((classroom_id.clone(), wire));
        }
    }
    for target in link_targets {
        out.links.push((target, status.clone()));
    }
    Ok(out)
}

// ── Receiving ──────────────────────────────────────────────────────

/// A status on the presence topic. The envelope key must be the
/// `#key-ed25519` of the DID the status names, proven by the attached
/// long-form DID; this device's own statuses are ignored.
pub fn handle_public(conn: &Connection, message: &SignedGossipMessage) -> Result<(), String> {
    if message.payload.len() > MAX_STATUS_BYTES {
        return Err("status too large".into());
    }
    let public: PublicStatus =
        serde_json::from_slice(&message.payload).map_err(|e| format!("invalid status: {e}"))?;
    let did = alexandria_verify::did::parse_short_did(&public.status.did)
        .map_err(|e| format!("invalid status DID: {e}"))?;
    let key = crate::crypto::did::resolve_ed25519_with_doc(conn, &did, Some(&public.did_document))
        .map_err(|e| e.to_string())?;
    if key.as_bytes().as_slice() != message.public_key.as_slice() {
        return Err("status not signed by its DID".into());
    }
    if crate::classroom::sync::local_did(conn).as_deref() == Some(public.status.did.as_str()) {
        return Ok(());
    }
    store::receive(conn, &public.status.did, &public.status, now())
        .map(drop)
        .map_err(|refused| format!("status not kept: {refused:?}"))
}

fn link_for_peer(
    conn: &Connection,
    peer_id: &str,
    link_id: &str,
) -> Result<Option<(String, String, [u8; 32])>, String> {
    let row: Option<(String, String, Vec<u8>)> = conn
        .query_row(
            "SELECT side, peer_did, shared_key FROM guardian_links \
             WHERE id = ?1 AND peer_peer_id = ?2 AND status = 'active'",
            params![link_id, peer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(row.and_then(|(side, did, key)| Some((side, did, key.try_into().ok()?))))
}

/// A status from the device on the other end of an active guardian link.
/// Only that device (by transport peer id) holding the link key is heard,
/// and only about the person the link is with.
pub fn handle_guardian_status(
    conn: &Connection,
    peer_id: &str,
    link_id: &str,
    sealed: &[u8],
) -> GuardianResponse {
    let Ok(Some((_side, peer_did, key))) = link_for_peer(conn, peer_id, link_id) else {
        return GuardianResponse::Unauthorized;
    };
    let Ok((purpose, id, status)) = proto::open::<(String, String, Status)>(&key, sealed) else {
        return GuardianResponse::Unauthorized;
    };
    if purpose != STATUS_PURPOSE || id != link_id {
        return GuardianResponse::Unauthorized;
    }
    match store::receive(conn, &peer_did, &status, now()) {
        Ok(changed) => GuardianResponse::Merged {
            rows: i64::from(changed),
        },
        Err(refused) => GuardianResponse::Error(format!("status not kept: {refused:?}")),
    }
}

/// Rules from a guardian, on the learner's side of an active link.
pub fn handle_guardian_rules(
    conn: &Connection,
    peer_id: &str,
    link_id: &str,
    sealed: &[u8],
) -> GuardianResponse {
    let Ok(Some((side, _, key))) = link_for_peer(conn, peer_id, link_id) else {
        return GuardianResponse::Unauthorized;
    };
    if side != "ward" {
        return GuardianResponse::Unauthorized;
    }
    let Ok((purpose, id, rules, set_at)) =
        proto::open::<(String, String, ChildRules, i64)>(&key, sealed)
    else {
        return GuardianResponse::Unauthorized;
    };
    if purpose != RULES_PURPOSE || id != link_id {
        return GuardianResponse::Unauthorized;
    }
    match store::receive_rules(conn, link_id, rules, set_at) {
        Ok(changed) => {
            if changed {
                rules_arrived();
            }
            GuardianResponse::Merged {
                rows: i64::from(changed),
            }
        }
        Err(error) => GuardianResponse::Error(error),
    }
}

/// Seal a status for `link_id`.
fn status_request(link_id: &str, key: &[u8; 32], status: &Status) -> Option<GuardianRequest> {
    let sealed = proto::seal(key, &(STATUS_PURPOSE, link_id, status)).ok()?;
    Some(GuardianRequest::OnlineStatus {
        link_id: link_id.to_string(),
        sealed,
    })
}

/// Seal rules for `link_id`.
fn rules_request(
    link_id: &str,
    key: &[u8; 32],
    rules: ChildRules,
    set_at: i64,
) -> Option<GuardianRequest> {
    let sealed = proto::seal(key, &(RULES_PURPOSE, link_id, rules, set_at)).ok()?;
    Some(GuardianRequest::PresenceRules {
        link_id: link_id.to_string(),
        sealed,
    })
}

// ── The loop ───────────────────────────────────────────────────────

type Node = std::sync::Arc<tokio::sync::Mutex<Option<crate::p2p::network::P2pNode>>>;

async fn exchange(
    node: &Node,
    peer: &str,
    request: GuardianRequest,
) -> Result<GuardianResponse, String> {
    let peer: libp2p::PeerId = peer.parse().map_err(|e| format!("bad peer: {e}"))?;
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

async fn send(node: &Node, identity: &Identity, out: Outgoing) {
    {
        let guard = node.lock().await;
        let Some(node) = guard.as_ref() else { return };
        for payload in out.public {
            if let Err(error) = node.publish_presence(payload, &identity.signing_key).await {
                log::debug!("[presence] public status not sent: {error}");
            }
        }
        for (classroom_id, wire) in out.classrooms {
            let _ = crate::classroom::gossip::publish_meta(
                node,
                &classroom_id,
                wire,
                &identity.signing_key,
            )
            .await;
        }
    }
    for (target, status) in out.links {
        let Some(request) = status_request(&target.link_id, &target.key, &status) else {
            continue;
        };
        let node = node.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = exchange(&node, &target.peer, request).await {
                log::debug!(
                    "[presence] status to link {} not sent: {error}",
                    target.link_id
                );
            }
        });
    }
}

async fn identity(state: &crate::AppState) -> Option<Identity> {
    let mnemonic = {
        let guard = state.keystore.lock().await;
        guard.as_ref()?.retrieve_mnemonic().ok()?
    };
    let wallet = crate::crypto::wallet::wallet_from_mnemonic(&mnemonic).ok()?;
    Some(Identity {
        did: wallet.did.as_str().to_string(),
        did_long: wallet.did_long.as_str().to_string(),
        signing_key: wallet.signing_key.clone(),
    })
}

/// Deliver guardian rules the learner's device does not have yet.
async fn deliver_rules(
    state: &crate::AppState,
    lease: &crate::profile::scope::ProfileLease,
) -> Result<(), String> {
    let due = state
        .db_executor
        .execute(
            DatabaseWorkload::Background,
            lease.clone(),
            "presence.rules.due",
            |db| {
                outbound::permit(db.conn(), &Purpose::Account)?;
                store::undelivered_rules(db.conn())
            },
        )
        .await?;
    for delivery in due {
        let Some(request) = rules_request(
            &delivery.link_id,
            &delivery.key,
            delivery.rules,
            delivery.set_at,
        ) else {
            continue;
        };
        if !matches!(
            exchange(&state.p2p_node, &delivery.peer, request).await,
            Ok(GuardianResponse::Merged { .. })
        ) {
            continue;
        }
        let link_id = delivery.link_id.clone();
        let set_at = delivery.set_at;
        state
            .db_executor
            .execute(
                DatabaseWorkload::Background,
                lease.clone(),
                "presence.rules.delivered",
                move |db| store::mark_rules_delivered(db.conn(), &link_id, set_at),
            )
            .await?;
    }
    Ok(())
}

/// What the loop remembers between rounds, for one profile session.
struct Round {
    session: crate::profile::scope::ProfileSession,
    identity: Identity,
    channels: Option<Channels>,
    sent_at: i64,
    sent_open: bool,
    rules_generation: u64,
    rules_tried_at: i64,
    pruned_at: i64,
}

/// Run the presence loop for as long as the app runs.
pub fn spawn<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    spawn_app_job(AppJob::OnlinePresence, async move {
        let mut round: Option<Round> = None;
        let mut seen_generation = store::generation();
        loop {
            let Some(runtime) = app.try_state::<Runtime>() else {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            runtime.wait(Duration::from_secs(1)).await;

            let generation = store::generation();
            if generation != seen_generation {
                seen_generation = generation;
                let _ = app.emit(EVENT_CHANGED, ());
            }

            let Some(state) = app.try_state::<crate::AppState>() else {
                continue;
            };
            let Some(session) = state.profile_operations.session() else {
                round = None;
                continue;
            };
            let Ok(lease) = state.profile_operations.admit(&session) else {
                continue;
            };
            if round.as_ref().is_none_or(|r| r.session != session) {
                // Presence starts once a guardian has activated the profile.
                // It stops while the profile waits again: each round's plan
                // asks for a permit.
                if !crate::outbound::active_on(&state.db_executor, &lease).await {
                    continue;
                }
                let Some(identity) = identity(&state).await else {
                    continue;
                };
                round = Some(Round {
                    session: session.clone(),
                    identity,
                    channels: None,
                    sent_at: 0,
                    sent_open: false,
                    rules_generation: RULES_GENERATION.load(Ordering::Relaxed),
                    rules_tried_at: 0,
                    pruned_at: 0,
                });
            }
            let Some(current) = round.as_mut() else {
                continue;
            };
            let now = now();
            let (reported, on_screen, left_at, mut dirty) = runtime.take();

            if dirty || now - current.rules_tried_at >= RULES_RETRY_SECS {
                current.rules_tried_at = now;
                if let Err(error) = deliver_rules(&state, &lease).await {
                    log::debug!("[presence] rules not delivered: {error}");
                }
            }
            if now - current.pruned_at >= PRUNE_SECS {
                current.pruned_at = now;
                let _ = state
                    .db_executor
                    .execute(
                        DatabaseWorkload::Background,
                        lease.clone(),
                        "presence.prune",
                        move |db| store::prune(db.conn(), now),
                    )
                    .await;
            }

            if !reported || state.p2p_node.lock().await.is_none() {
                if dirty {
                    runtime.poke();
                }
                continue;
            }
            let rules_generation = RULES_GENERATION.load(Ordering::Relaxed);
            if rules_generation != current.rules_generation {
                current.rules_generation = rules_generation;
                dirty = true;
            }
            let repeat = if current.sent_open {
                super::HEARTBEAT_SECS
            } else {
                super::AWAY_REPEAT_SECS
            };
            let due = dirty || current.channels.is_none() || now - current.sent_at >= repeat;
            if !due {
                continue;
            }

            let identity = current.identity.clone();
            let previous = current.channels.clone();
            let planned = state
                .db_executor
                .execute(
                    DatabaseWorkload::Background,
                    lease.clone(),
                    "presence.plan",
                    move |db| {
                        plan(
                            db.conn(),
                            &identity,
                            on_screen,
                            left_at,
                            previous.as_ref(),
                            now,
                        )
                    },
                )
                .await;
            let out = match planned {
                Ok(out) => out,
                Err(error) => {
                    log::debug!("[presence] not planned: {error}");
                    continue;
                }
            };
            current.channels = Some(out.channels.clone());
            current.sent_at = now;
            current.sent_open = on_screen;
            let identity = current.identity.clone();
            let node = state.p2p_node.clone();
            lease
                .clone()
                .run_until_closed(send(&node, &identity, out))
                .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::presence::{ChildAudience, ChildLastSeen, State};

    const NOW: i64 = 1_800_000_000;

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn identity() -> Identity {
        let signing_key = SigningKey::from_bytes(&[9u8; 32]);
        let hybrid = crate::crypto::did::test_hybrid(&signing_key);
        Identity {
            did: hybrid.short_did().as_str().to_string(),
            did_long: hybrid.long_did().as_str().to_string(),
            signing_key,
        }
    }

    fn classroom(conn: &Connection, id: &str, did: &str) {
        conn.execute(
            "INSERT INTO classrooms (id, name, owner_did, owner_key) VALUES (?1, 'C', 'did:owner', 'k')",
            params![id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO classroom_members (classroom_id, did, role, signing_key) \
             VALUES (?1, ?2, 'member', 'k')",
            params![id, did],
        )
        .unwrap();
        crate::classroom::keys::create_first(conn, id).unwrap();
    }

    fn link(conn: &Connection, id: &str, side: &str) {
        conn.execute(
            "INSERT INTO guardian_links (id, side, peer_did, peer_peer_id, shared_key, status) \
             VALUES (?1, ?2, 'did:peer', 'peer', ?3, 'active')",
            params![id, side, vec![7u8; 32]],
        )
        .unwrap();
    }

    fn set(conn: &Connection, key: &str, value: &str) {
        SettingsStore::set_raw(conn, key, value).unwrap();
    }

    fn born(conn: &Connection, birthdate: &str) {
        conn.execute(
            "INSERT INTO local_identity (id, stake_address, payment_address, birthdate) \
             VALUES (1, 'stake', 'addr', ?1)",
            params![birthdate],
        )
        .unwrap();
    }

    fn adult(conn: &Connection) {
        born(conn, "1990-01-01");
    }

    #[test]
    fn shared_goes_to_classrooms_and_links_never_the_presence_topic() {
        let db = db();
        let conn = db.conn();
        adult(conn);
        let me = identity();
        classroom(conn, "c1", &me.did);
        link(conn, "l1", "guardian");
        let out = plan(conn, &me, true, NOW, Some(&Channels::default()), NOW).unwrap();
        assert!(out.public.is_empty());
        assert_eq!(out.classrooms.len(), 1);
        assert_eq!(out.links.len(), 1);
        assert!(!out.channels.public);
        // The classroom copy is sealed with the group key: no status in clear.
        assert!(!String::from_utf8_lossy(&out.classrooms[0].1).contains(&me.did));
    }

    #[test]
    fn nothing_is_planned_once_the_profile_waits_for_its_guardian_again() {
        let db = db();
        let conn = db.conn();
        adult(conn);
        let me = identity();
        classroom(conn, "c1", &me.did);
        let out = plan(conn, &me, true, NOW, Some(&Channels::default()), NOW).unwrap();
        assert_eq!(out.classrooms.len(), 1);
        conn.execute(
            "UPDATE local_identity SET activation_state = 'pending_guardian'",
            [],
        )
        .unwrap();
        assert!(plan(conn, &me, true, NOW, Some(&out.channels), NOW).is_err());
    }

    #[test]
    fn everyone_goes_to_the_topic_and_nobody_says_goodbye_once() {
        let db = db();
        let conn = db.conn();
        adult(conn);
        let me = identity();
        classroom(conn, "c1", &me.did);
        set(conn, "presence.audience", "everyone");
        let out = plan(conn, &me, true, NOW, Some(&Channels::default()), NOW).unwrap();
        assert_eq!(out.public.len(), 1);
        assert!(out.classrooms.is_empty());
        let sent: PublicStatus = serde_json::from_slice(&out.public[0]).unwrap();
        assert_eq!(sent.status.did, me.did);

        set(conn, "presence.audience", "nobody");
        let bye = plan(conn, &me, true, NOW + 60, Some(&out.channels), NOW + 60).unwrap();
        assert_eq!(bye.public.len(), 1);
        let sent: PublicStatus = serde_json::from_slice(&bye.public[0]).unwrap();
        assert_eq!(sent.status.state, State::Withdrawn);
        assert_eq!(bye.channels, Channels::default());
        let quiet = plan(conn, &me, true, NOW + 120, Some(&bye.channels), NOW + 120).unwrap();
        assert!(quiet.public.is_empty() && quiet.classrooms.is_empty() && quiet.links.is_empty());
    }

    #[test]
    fn a_learner_follows_their_guardian_not_their_own_choice() {
        let db = db();
        let conn = db.conn();
        born(conn, "2015-01-01");
        let me = identity();
        classroom(conn, "c1", &me.did);
        link(conn, "w1", "ward");
        set(conn, "presence.audience", "everyone");
        set(conn, "presence.last_seen", "exact");
        // Recommended rules until the guardian picks: the guardian only, no
        // classroom, never the presence topic, and no last seen.
        let out = plan(conn, &me, false, NOW - 600, Some(&Channels::default()), NOW).unwrap();
        assert!(out.public.is_empty() && out.classrooms.is_empty());
        assert_eq!(out.links[0].1.state, State::Away { seen: None });

        let shared = ChildRules {
            audience: ChildAudience::Shared,
            last_seen: ChildLastSeen::Hidden,
        };
        store::receive_rules(conn, "w1", shared, NOW - 60).unwrap();
        let out = plan(conn, &me, false, NOW - 600, Some(&out.channels), NOW).unwrap();
        assert!(out.public.is_empty());
        assert_eq!(out.classrooms.len(), 1);

        let only_guardian = ChildRules {
            audience: ChildAudience::Guardian,
            last_seen: ChildLastSeen::Recently,
        };
        store::receive_rules(conn, "w1", only_guardian, NOW).unwrap();
        let out = plan(conn, &me, false, NOW - 600, Some(&out.channels), NOW).unwrap();
        // The classroom is told goodbye; the guardian gets a coarse last seen.
        assert_eq!(out.classrooms.len(), 1);
        assert!(out.channels.classrooms.is_empty());
        let to_guardian = &out.links.last().unwrap().1;
        assert_eq!(
            to_guardian.state,
            State::Away {
                seen: Some(crate::presence::Seen::Recently)
            }
        );
    }

    #[test]
    fn guardian_channel_hears_only_its_peer_about_its_person() {
        let db = db();
        let conn = db.conn();
        link(conn, "l1", "guardian");
        let key = [7u8; 32];
        let status = |did: &str| Status {
            v: crate::presence::STATUS_VERSION,
            did: did.into(),
            sent_at: now(),
            state: State::Open { lapse: None },
        };
        let sealed = proto::seal(&key, &(STATUS_PURPOSE, "l1", status("did:peer"))).unwrap();
        assert!(matches!(
            handle_guardian_status(conn, "someone-else", "l1", &sealed),
            GuardianResponse::Unauthorized
        ));
        assert!(matches!(
            handle_guardian_status(conn, "peer", "l1", &sealed),
            GuardianResponse::Merged { rows: 1 }
        ));
        // A status about someone else on this link is not kept.
        let other = proto::seal(&key, &(STATUS_PURPOSE, "l1", status("did:other"))).unwrap();
        assert!(matches!(
            handle_guardian_status(conn, "peer", "l1", &other),
            GuardianResponse::Error(_)
        ));
        // Rules only land on the learner's side of a link.
        let rules = proto::seal(&key, &(RULES_PURPOSE, "l1", ChildRules::default(), NOW)).unwrap();
        assert!(matches!(
            handle_guardian_rules(conn, "peer", "l1", &rules),
            GuardianResponse::Unauthorized
        ));
    }

    #[test]
    fn the_presence_topic_takes_only_statuses_signed_by_their_did() {
        let db = db();
        let conn = db.conn();
        let me = identity();
        let topic = crate::p2p::protocols::WireProtocols::active()
            .topic(crate::p2p::protocols::TopicKind::Presence)
            .to_string();
        let status = Status {
            v: crate::presence::STATUS_VERSION,
            did: me.did.clone(),
            sent_at: now(),
            state: State::Open { lapse: None },
        };
        let payload = public_payload(&me, status).unwrap();
        let good =
            crate::p2p::signing::sign_gossip_message(&topic, payload.clone(), &me.signing_key, "");
        handle_public(conn, &good).unwrap();
        assert_eq!(store::list(conn, now(), false).unwrap().len(), 1);

        let stranger = SigningKey::from_bytes(&[3u8; 32]);
        let forged = crate::p2p::signing::sign_gossip_message(&topic, payload, &stranger, "");
        assert!(handle_public(conn, &forged).is_err());
    }
}
