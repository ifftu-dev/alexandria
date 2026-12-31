// Copyright 2025 N0, INC
// Modified by Pratyush Pundir <pratyush@alexandria.ifftu.dev> — see crates/VENDORING.md
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Room actor: gossip-based peer presence + per-broadcast MoQ subscriptions.
//!
//! A room is a single [`iroh_gossip`] topic. Each peer floods a [`PeerAnnounce`]
//! listing the broadcasts it publishes; on hearing a new broadcast a peer opens a
//! MoQ subscription for it (with exponential-backoff retry and periodic
//! reconciliation). MoQ sessions are shared bidirectionally (a peer both
//! publishes to and subscribes from the same session), so subscription repair
//! never closes the underlying session. Each subscription attempt is numbered
//! so a superseded one's result or close is ignored.
//!
//! Media rides the room's own call: its [`RoomTicket`] carries the secret both
//! ends of every MoQ connection prove they hold, and leaving the room closes
//! those connections.
//!
//! Derived from n0-computer's `iroh-live` room layer (Apache-2.0/MIT), ported to
//! iroh 1.0 and trimmed to the surface this app uses.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use iroh_gossip::{Event, Gossip, GossipReceiver, GossipSender};
use iroh_moq::MoqSession;
use moq_lite::BroadcastProducer;
use moq_media::subscribe::SubscribeBroadcast;
use n0_error::{Result, StdResultExt, anyerr};
use n0_future::FuturesUnordered;
use n0_future::{StreamExt, task::AbortOnDropHandle};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{self, error::TryRecvError};
use tracing::{Instrument, debug, error_span, info, warn};

use crate::Live;
use crate::live::Call;

pub use self::ticket::RoomTicket;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + Sync + 'static>>;

/// A joined room: an event stream plus a cloneable command [`RoomHandle`].
pub struct Room {
    handle: RoomHandle,
    events: mpsc::Receiver<RoomEvent>,
}

/// The receiver half of a split [`Room`].
pub type RoomEvents = mpsc::Receiver<RoomEvent>;

/// Cloneable command handle to a room's actor. Dropping the last clone (and the
/// owning [`Room`]) aborts the actor task.
#[derive(Clone)]
pub struct RoomHandle {
    me: EndpointId,
    ticket: RoomTicket,
    tx: mpsc::Sender<ApiMessage>,
    call: Call,
    _actor_handle: Arc<AbortOnDropHandle<()>>,
}

impl RoomHandle {
    /// Whether the room actor has stopped accepting work.
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Observe transport/runtime termination without keeping a separate lease.
    pub async fn closed(&self) {
        self.tx.closed().await;
    }

    /// Leave the room now: close its media connections and stop its actor,
    /// whatever other handles still exist.
    pub fn leave(&self) {
        self.call.end();
    }

    /// A ticket that points joiners at this endpoint as the bootstrap peer.
    pub fn ticket(&self) -> RoomTicket {
        let mut ticket = self.ticket.clone();
        ticket.bootstrap = vec![self.me];
        ticket
    }

    /// Publish a broadcast into the room under `name`.
    pub async fn publish(&self, name: impl ToString, producer: BroadcastProducer) -> Result<()> {
        self.tx
            .send(ApiMessage::Publish {
                name: name.to_string(),
                producer,
            })
            .await
            .map_err(|_| anyerr!("room actor died"))
    }

    /// Force the room actor to drop a broadcast from active subscriptions and
    /// reconnect. Call this when a subscription is known dead (e.g. the frame
    /// bridge ended) but `broadcast.closed()` has not fired.
    pub async fn force_resubscribe(&self, remote: EndpointId, name: impl ToString) -> Result<()> {
        self.tx
            .send(ApiMessage::ForceResubscribe {
                remote,
                name: name.to_string(),
            })
            .await
            .map_err(|_| anyerr!("room actor died"))
    }
}

impl Room {
    /// Join the room described by `ticket`, spawning its actor on the shared
    /// `endpoint` / `gossip` / `live` handles.
    pub async fn new(
        endpoint: &Endpoint,
        gossip: Gossip,
        live: Live,
        ticket: RoomTicket,
    ) -> Result<Self> {
        let endpoint_id = endpoint.id();
        let (actor_tx, actor_rx) = mpsc::channel(16);
        let (event_tx, event_rx) = mpsc::channel(16);

        let call = live.join(ticket.secret.clone());
        let actor = Actor::new(
            endpoint.secret_key(),
            endpoint.clone(),
            call.clone(),
            event_tx,
            gossip,
            ticket.clone(),
        )
        .await?;
        let actor_task = tokio::task::spawn(
            async move { actor.run(actor_rx).await }
                .instrument(error_span!("RoomActor", id = ticket.topic_id.fmt_short())),
        );

        Ok(Self {
            handle: RoomHandle {
                ticket,
                me: endpoint_id,
                tx: actor_tx,
                call,
                _actor_handle: Arc::new(AbortOnDropHandle::new(actor_task)),
            },
            events: event_rx,
        })
    }

    /// Await the next room event.
    pub async fn recv(&mut self) -> Result<RoomEvent> {
        self.events.recv().await.std_context("sender stopped")
    }

    /// Non-blocking poll for the next room event.
    pub fn try_recv(&mut self) -> Result<RoomEvent, TryRecvError> {
        self.events.try_recv()
    }

    /// A ticket that points joiners at this endpoint.
    pub fn ticket(&self) -> RoomTicket {
        self.handle.ticket()
    }

    /// Split into the event receiver and a cloneable command handle.
    pub fn split(self) -> (RoomEvents, RoomHandle) {
        (self.events, self.handle)
    }

    /// Publish a broadcast into the room under `name`.
    pub async fn publish(&self, name: impl ToString, producer: BroadcastProducer) -> Result<()> {
        self.handle.publish(name, producer).await
    }
}

enum ApiMessage {
    Publish {
        name: String,
        producer: BroadcastProducer,
    },
    ForceResubscribe {
        remote: EndpointId,
        name: String,
    },
}

/// Events surfaced to the app as the room's peer/broadcast set changes.
pub enum RoomEvent {
    /// A peer announced (or re-announced) the set of broadcasts it publishes.
    RemoteAnnounced {
        remote: EndpointId,
        broadcasts: Vec<String>,
    },
    /// A MoQ session to a peer was established.
    RemoteConnected { session: MoqSession },
    /// A broadcast subscription became active.
    BroadcastSubscribed {
        session: MoqSession,
        broadcast: SubscribeBroadcast,
    },
}

/// Presence announcement flooded over the room's gossip topic.
///
/// `from` is the announcing endpoint; presence is keyed on it. Trust is bounded
/// without a signature: acting on a forged announcement only triggers a
/// [`MoqSession`] connect, which authenticates the real remote endpoint id — a
/// lie just yields a failed connect. (Signing presence is a possible hardening
/// follow-up.)
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PeerAnnounce {
    from: EndpointId,
    broadcasts: Vec<String>,
}

/// How often each peer re-announces its presence (also refreshes liveness so
/// entries do not expire while the peer is still here).
const PRESENCE_INTERVAL: Duration = Duration::from_secs(15);

/// Presence not refreshed within this window is pruned (peer assumed gone).
const PRESENCE_HORIZON: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, derive_more::Display)]
#[display("{}:{}", _0.fmt_short(), _1)]
struct BroadcastId(EndpointId, String);

/// The current attempt per key, so work started for an older attempt (a
/// connect still in flight, a subscription's close, a retry timer) is
/// recognised and ignored once a newer attempt has replaced it.
#[derive(Debug)]
struct Attempts<K> {
    current: HashMap<K, u64>,
    next: u64,
}

impl<K> Default for Attempts<K> {
    fn default() -> Self {
        Self {
            current: HashMap::new(),
            next: 0,
        }
    }
}

impl<K: std::hash::Hash + Eq> Attempts<K> {
    /// Start a new attempt for `key`; earlier ones become stale.
    fn begin(&mut self, key: K) -> u64 {
        self.next += 1;
        self.current.insert(key, self.next);
        self.next
    }

    fn is_current(&self, key: &K, attempt: u64) -> bool {
        self.current.get(key) == Some(&attempt)
    }

    /// Forget `key` if `attempt` is still its current one.
    fn end(&mut self, key: &K, attempt: u64) -> bool {
        if self.is_current(key, attempt) {
            self.current.remove(key);
            true
        } else {
            false
        }
    }
}

struct Actor {
    me: EndpointId,
    endpoint: Endpoint,
    _gossip: Gossip,
    call: Call,
    active_subscribe: HashSet<BroadcastId>,
    active_publish: HashSet<String>,
    /// What this room published, with the generation the MoQ actor gave it,
    /// so a replaced broadcast's close leaves the newer one announced.
    published: Attempts<String>,
    known_remote_broadcasts: HashMap<EndpointId, Vec<String>>,
    active_sessions: HashMap<BroadcastId, MoqSession>,
    peer_addrs: HashMap<EndpointId, EndpointAddr>,
    retry_counts: HashMap<BroadcastId, u32>,
    /// The current subscription attempt per broadcast.
    attempts: Attempts<BroadcastId>,
    connecting:
        FuturesUnordered<BoxFuture<(BroadcastId, u64, Result<(MoqSession, SubscribeBroadcast)>)>>,
    subscribe_closed: FuturesUnordered<BoxFuture<(BroadcastId, u64)>>,
    retry_timers: FuturesUnordered<BoxFuture<(BroadcastId, u64)>>,
    publish_closed: FuturesUnordered<BoxFuture<(String, u64)>>,
    event_tx: mpsc::Sender<RoomEvent>,
    /// Sender for our own presence announcements on the room gossip topic.
    gossip_tx: GossipSender,
    /// Receiver for peers' announcements. Taken out in `run`.
    gossip_rx: Option<GossipReceiver>,
    /// Last time we heard a presence announcement from each peer, for expiry.
    peer_last_seen: HashMap<EndpointId, Instant>,
}

impl Actor {
    async fn new(
        me: &SecretKey,
        endpoint: Endpoint,
        call: Call,
        event_tx: mpsc::Sender<RoomEvent>,
        gossip: Gossip,
        ticket: RoomTicket,
    ) -> Result<Self> {
        // Presence rides the raw gossip topic directly.
        let topic = gossip
            .subscribe(ticket.topic_id, ticket.bootstrap.clone())
            .await?;
        let (gossip_tx, gossip_rx) = topic.split();
        Ok(Self {
            me: me.public(),
            endpoint,
            call,
            _gossip: gossip,
            active_subscribe: Default::default(),
            active_publish: Default::default(),
            published: Default::default(),
            known_remote_broadcasts: Default::default(),
            active_sessions: Default::default(),
            peer_addrs: Default::default(),
            retry_counts: Default::default(),
            attempts: Default::default(),
            connecting: Default::default(),
            subscribe_closed: Default::default(),
            retry_timers: Default::default(),
            publish_closed: Default::default(),
            event_tx,
            gossip_tx,
            gossip_rx: Some(gossip_rx),
            peer_last_seen: Default::default(),
        })
    }

    pub async fn run(mut self, mut inbox: mpsc::Receiver<ApiMessage>) {
        // Presence updates arrive as raw gossip messages on the room topic.
        let mut updates = self.gossip_rx.take().expect("run called once");

        // Periodic reconciliation: every 15s, reconnect any known remote
        // broadcasts missing from active_subscribe; also prune expired peers.
        let mut reconcile_interval = tokio::time::interval(Duration::from_secs(15));
        reconcile_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        // Re-announce our own presence periodically so new joiners learn our
        // broadcasts and existing peers refresh our liveness.
        let mut presence_interval = tokio::time::interval(PRESENCE_INTERVAL);
        presence_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.update_kv().await;

        let call = self.call.clone();
        loop {
            tokio::select! {
                _ = call.ended() => break,
                Some(event) = updates.next() => {
                    match event {
                        Ok(Event::Received(msg)) => {
                            match postcard::from_bytes::<PeerAnnounce>(&msg.content) {
                                Ok(ann) => self.handle_gossip_update(ann).await,
                                Err(err) => debug!("undecodable presence announce: {err:#}"),
                            }
                        }
                        Ok(_) => {} // NeighborUp/Down/Lagged — not presence
                        Err(err) => warn!("gossip presence stream error: {err:#}"),
                    }
                }
                _ = presence_interval.tick() => {
                    self.update_kv().await;
                }
                msg = inbox.recv() => {
                    match msg {
                        None => break,
                        Some(msg) => self.handle_api_message(msg).await
                    }
                }
                Some((id, attempt, res)) = self.connecting.next(), if !self.connecting.is_empty() => {
                    if !self.attempts.is_current(&id, attempt) {
                        // A newer attempt replaced this one (forced
                        // resubscribe, reconcile). Its result, success or
                        // failure, must not touch the newer attempt's state.
                        debug!("ignoring result of superseded attempt for {id}");
                        continue;
                    }
                    match res {
                        Ok((session, broadcast)) => {
                            let peer_id = session.remote_id();
                            let mut peer_addr = EndpointAddr::from(peer_id);
                            let our_addr = self.endpoint.addr();
                            for a in &our_addr.addrs {
                                if a.is_relay() {
                                    peer_addr.addrs.insert(a.clone());
                                }
                            }
                            self.peer_addrs.insert(peer_id, peer_addr);
                            self.active_sessions.insert(id.clone(), session.clone());
                            self.retry_counts.remove(&id);
                            let closed_fut = broadcast.closed();
                            self.event_tx.send(RoomEvent::BroadcastSubscribed { session, broadcast }).await.ok();
                            self.subscribe_closed.push(Box::pin(async move {
                                closed_fut.await;
                                (id, attempt)
                            }))
                        }
                        Err(err) => {
                            self.active_subscribe.remove(&id);
                            warn!("Subscribing to broadcast {id} failed: {err:#}");
                            self.schedule_retry(id, attempt);
                        }
                    }
                }
                Some((id, attempt)) = self.subscribe_closed.next(), if !self.subscribe_closed.is_empty() => {
                    if !self.attempts.is_current(&id, attempt) {
                        // The old subscription a forced resubscribe replaced
                        // has closed; the new one is unaffected.
                        continue;
                    }
                    self.active_subscribe.remove(&id);
                    // Keep the MoQ session alive across subscription repair.
                    // The session is shared bidirectionally (pub + sub), so
                    // dropping it here can kill the reverse publishing tracks
                    // and collapse the whole tutoring connection.
                    self.schedule_retry(id, attempt);
                }
                Some((id, attempt)) = self.retry_timers.next(), if !self.retry_timers.is_empty() => {
                    self.handle_retry(id, attempt);
                }
                _ = reconcile_interval.tick() => {
                    self.prune_expired_peers();
                    self.reconcile_subscriptions();
                }
                Some((name, generation)) = self.publish_closed.next(), if !self.publish_closed.is_empty() => {
                    // A broadcast replaced under the same name closing must
                    // not stop us announcing the one that replaced it.
                    if self.published.end(&name, generation) {
                        self.active_publish.remove(&name);
                        self.update_kv().await;
                    }
                }
            }
        }
    }

    async fn handle_api_message(&mut self, msg: ApiMessage) {
        match msg {
            ApiMessage::Publish { name, producer } => {
                // Hold the consumer inside the future: moq's `closed()` borrows
                // `&self`, so it must outlive the await.
                let closed_consumer = producer.consume();
                let generation = match self.call.publish(name.clone(), producer).await {
                    Ok(generation) => generation,
                    Err(err) => {
                        warn!("failed to publish {name}: {err:#}");
                        return;
                    }
                };
                if let Some(&replaced) = self.published.current.get(&name) {
                    self.call.try_unpublish(&name, replaced);
                }
                self.published.current.insert(name.clone(), generation);
                self.active_publish.insert(name.clone());
                self.publish_closed.push(Box::pin(async move {
                    closed_consumer.closed().await;
                    (name, generation)
                }));
                self.update_kv().await;
            }
            ApiMessage::ForceResubscribe { remote, name } => {
                let id = BroadcastId(remote, name.clone());
                info!("force_resubscribe: {id} — removing from active and reconnecting");
                self.active_subscribe.remove(&id);
                self.retry_counts.remove(&id);
                // Don't close the session — it's shared bidirectionally.
                // start_connect_and_subscribe will create a new one.
                self.active_sessions.remove(&id);
                let still_known = self
                    .known_remote_broadcasts
                    .get(&remote)
                    .map(|names| names.contains(&name))
                    .unwrap_or(false);
                if still_known {
                    self.active_subscribe.insert(id.clone());
                    self.start_connect_and_subscribe(id, remote, name);
                } else {
                    info!(
                        "force_resubscribe: {id} — peer no longer in known_remote_broadcasts, skipping"
                    );
                }
            }
        }
    }

    async fn handle_gossip_update(&mut self, ann: PeerAnnounce) {
        let PeerAnnounce {
            from: remote,
            broadcasts,
        } = ann;
        if remote == self.me {
            return;
        }
        // Refresh liveness for expiry.
        self.peer_last_seen.insert(remote, Instant::now());
        // Track known remote broadcasts for reconciliation.
        self.known_remote_broadcasts
            .insert(remote, broadcasts.clone());
        for name in broadcasts.clone() {
            let id = BroadcastId(remote, name.clone());
            if !self.active_subscribe.insert(id.clone()) {
                continue;
            }
            self.start_connect_and_subscribe(id, remote, name);
        }
        self.event_tx
            .send(RoomEvent::RemoteAnnounced { remote, broadcasts })
            .await
            .ok();
    }

    /// Attempt to connect and subscribe to a broadcast. Starts a new attempt;
    /// anything still running for an earlier one is ignored when it lands.
    fn start_connect_and_subscribe(&mut self, id: BroadcastId, remote: EndpointId, name: String) {
        let attempt = self.attempts.begin(id.clone());
        let call = self.call.clone();
        let addr = self.peer_addrs.get(&remote).cloned().unwrap_or_else(|| {
            let mut addr = EndpointAddr::from(remote);
            let our_addr = self.endpoint.addr();
            for a in &our_addr.addrs {
                if a.is_relay() {
                    addr.addrs.insert(a.clone());
                }
            }
            addr
        });
        self.connecting.push(Box::pin(async move {
            info!(
                remote = %remote.fmt_short(),
                name = %name,
                addrs = addr.addrs.len(),
                "room: starting connect_and_subscribe"
            );
            let result = tokio::time::timeout(
                Duration::from_secs(10),
                call.connect_and_subscribe(addr, &name),
            )
            .await;
            let session = match result {
                Ok(inner) => {
                    match &inner {
                        Ok(_) => info!(
                            remote = %remote.fmt_short(),
                            name = %name,
                            "room: connect_and_subscribe succeeded"
                        ),
                        Err(e) => warn!(
                            remote = %remote.fmt_short(),
                            name = %name,
                            error = %e,
                            "room: connect_and_subscribe failed"
                        ),
                    }
                    inner
                }
                Err(_) => {
                    warn!(
                        remote = %remote.fmt_short(),
                        name = %name,
                        "room: connect_and_subscribe timed out after 10s"
                    );
                    Err(n0_error::anyerr!(
                        "connect_and_subscribe timed out after 10s"
                    ))
                }
            };
            (id, attempt, session)
        }));
    }

    fn schedule_retry(&mut self, id: BroadcastId, attempt: u64) {
        let count = self.retry_counts.entry(id.clone()).or_insert(0);
        *count += 1;
        // 2s, 4s, 8s, 16s, 30s cap
        let delay_secs = std::cmp::min(2u64.saturating_pow(*count), 30);
        info!("scheduling retry #{} for {id} in {delay_secs}s", *count);
        let retry_id = id;
        self.retry_timers.push(Box::pin(async move {
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            (retry_id, attempt)
        }));
    }

    fn handle_retry(&mut self, id: BroadcastId, attempt: u64) {
        if !self.attempts.is_current(&id, attempt) {
            debug!("retry: {id} — superseded by a newer attempt, skipping");
            return;
        }
        let still_known = self
            .known_remote_broadcasts
            .get(&id.0)
            .map(|names| names.contains(&id.1))
            .unwrap_or(false);

        if !still_known {
            info!("retry: {id} — peer no longer broadcasting, skipping");
            self.retry_counts.remove(&id);
            return;
        }

        if self.active_subscribe.contains(&id) {
            debug!("retry: {id} — already active, skipping");
            return;
        }

        let attempt = self.retry_counts.get(&id).copied().unwrap_or(0);
        info!("retry: {id} — attempt #{attempt}, reconnecting");
        self.active_subscribe.insert(id.clone());
        let remote = id.0;
        let name = id.1.clone();
        self.start_connect_and_subscribe(id, remote, name);
    }

    /// Periodic reconciliation: reconnect any known broadcasts that are not
    /// actively subscribed.
    fn reconcile_subscriptions(&mut self) {
        // Collect missing subscriptions first to avoid borrow conflict.
        let active = &self.active_subscribe;
        let mut missing = Vec::new();
        for (remote, names) in &self.known_remote_broadcasts {
            for name in names {
                let id = BroadcastId(*remote, name.clone());
                if !active.contains(&id) {
                    missing.push((*remote, name.clone()));
                }
            }
        }

        for (remote, name) in missing {
            let id = BroadcastId(remote, name.clone());
            info!("reconcile: {id} — not active, reconnecting");
            self.active_subscribe.insert(id.clone());
            self.start_connect_and_subscribe(id, remote, name);
        }
    }

    /// Broadcast our current set of published broadcasts as a presence
    /// announcement on the room gossip topic.
    async fn update_kv(&self) {
        let ann = PeerAnnounce {
            from: self.me,
            broadcasts: self.active_publish.iter().cloned().collect(),
        };
        let bytes = match postcard::to_stdvec(&ann) {
            Ok(b) => b,
            Err(err) => {
                warn!("failed to encode presence announce: {err:#}");
                return;
            }
        };
        if let Err(err) = self.gossip_tx.broadcast(bytes.into()).await {
            warn!("failed to broadcast presence announce: {err:#}");
        }
    }

    /// Drop peers whose presence has not been refreshed within the horizon.
    fn prune_expired_peers(&mut self) {
        let now = Instant::now();
        let expired: Vec<EndpointId> = self
            .peer_last_seen
            .iter()
            .filter(|(_, seen)| now.duration_since(**seen) > PRESENCE_HORIZON)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.peer_last_seen.remove(&id);
            self.known_remote_broadcasts.remove(&id);
        }
    }
}

impl Drop for Actor {
    /// The room actor ending for any reason, including being aborted when the
    /// last [`RoomHandle`] drops, ends the call: a left room keeps no session.
    fn drop(&mut self) {
        self.call.end();
    }
}

#[cfg(test)]
mod attempt_tests {
    use super::Attempts;

    #[test]
    fn a_newer_attempt_makes_the_older_one_stale() {
        let mut attempts = Attempts::default();
        let first = attempts.begin("peer:cam");
        let second = attempts.begin("peer:cam");
        assert!(!attempts.is_current(&"peer:cam", first));
        assert!(attempts.is_current(&"peer:cam", second));
    }

    #[test]
    fn a_stale_close_does_not_end_the_current_attempt() {
        let mut attempts = Attempts::default();
        let first = attempts.begin("peer:cam");
        let second = attempts.begin("peer:cam");
        assert!(!attempts.end(&"peer:cam", first));
        assert!(attempts.is_current(&"peer:cam", second));
        assert!(attempts.end(&"peer:cam", second));
        assert!(!attempts.is_current(&"peer:cam", second));
    }

    #[test]
    fn attempts_for_different_keys_are_independent() {
        let mut attempts = Attempts::default();
        let cam = attempts.begin("peer:cam");
        let screen = attempts.begin("peer:screen");
        assert!(attempts.is_current(&"peer:cam", cam));
        assert!(attempts.is_current(&"peer:screen", screen));
    }
}

mod ticket {
    use std::str::FromStr;

    use iroh::EndpointId;
    use iroh_gossip::TopicId;
    use iroh_moq::CallSecret;
    use serde::{Deserialize, Serialize};

    /// A shareable room join token: the gossip topic, bootstrap peers and the
    /// secret that makes its holder a member of the call.
    ///
    /// The topic names the room: gossip sends it to every peer it dials, and
    /// the app stores and announces it as the room's id. Only `secret` admits
    /// anyone to the media, and it never leaves the ticket.
    ///
    /// Encodes to the canonical `iroh-tickets` string form (KIND prefix +
    /// base32) via [`Display`]; parses back via [`FromStr`].
    #[derive(Debug, Serialize, Deserialize, Clone, derive_more::Display)]
    #[display("{}", iroh_tickets::Ticket::encode_string(self))]
    pub struct RoomTicket {
        pub bootstrap: Vec<EndpointId>,
        pub topic_id: TopicId,
        pub secret: CallSecret,
    }

    impl RoomTicket {
        /// Generate a fresh room with a random topic and secret and no bootstrap peers.
        pub fn generate() -> Self {
            Self {
                bootstrap: vec![],
                topic_id: TopicId::from_bytes(rand::random()),
                secret: CallSecret::generate(),
            }
        }
    }

    impl FromStr for RoomTicket {
        type Err = iroh_tickets::ParseError;

        fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
            iroh_tickets::Ticket::decode_string(s)
        }
    }

    impl iroh_tickets::Ticket for RoomTicket {
        const KIND: &'static str = "room";

        // iroh-tickets 1.0 exposes byte hooks encode_bytes/decode_bytes; the
        // canonical string form (KIND prefix + base32) is built on these.
        fn encode_bytes(&self) -> Vec<u8> {
            postcard::to_stdvec(self).unwrap()
        }

        fn decode_bytes(bytes: &[u8]) -> Result<Self, iroh_tickets::ParseError> {
            let ticket = postcard::from_bytes(bytes)?;
            Ok(ticket)
        }
    }
}
