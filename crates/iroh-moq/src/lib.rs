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

use std::{
    collections::{HashMap, hash_map},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId,
    endpoint::{Connection, ConnectionError},
    protocol::ProtocolHandler,
};
use moq_lite::{
    BroadcastConsumer, BroadcastProducer, Client, Origin, OriginConsumer, OriginProducer, Server,
};
use n0_error::{AnyError, Result, StdResultExt, anyerr, e, stack_error};
use n0_future::{
    FuturesUnordered, StreamExt,
    boxed::BoxFuture,
    task::{AbortOnDropHandle, JoinSet},
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error_span, info};
use web_transport_iroh::SessionError;

mod membership;

use membership::{ActiveCall, ActiveCalls, ProvenConnection};
pub use membership::{CallSecret, MAX_UNPROVEN, PROOF_TIMEOUT};

// moq-lite/moq-net "lite" ALPN. In moq-net 0.17 the per-version ALPN constants
// are crate-private (`ALPN_LITE = "moql"`); both ends here are our own app, so
// we pin the lite ALPN directly for the QUIC handshake and let moq-net's SETUP
// negotiate the exact version once both ends have proven they share a call
// (see `membership`).
pub const ALPN: &[u8] = b"moql";

#[stack_error(derive, add_meta, from_sources)]
#[allow(private_interfaces)]
pub enum Error {
    #[error(transparent)]
    Connect(iroh::endpoint::ConnectError),
    #[error(transparent)]
    Moq(#[error(source, std_err)] moq_lite::Error),
    #[error(transparent)]
    Server(#[error(source, std_err)] web_transport_iroh::ServerError),
    #[error("internal consistency error")]
    InternalConsistencyError(#[error(source)] LiveActorDiedError),
    #[error("failed to perform request")]
    Request(#[error(source, std_err)] iroh::endpoint::WriteError),
    #[error("the two ends of the connection are not in the same call")]
    NotAMember,
}

#[stack_error(derive, add_meta, from_sources)]
#[allow(private_interfaces)]
pub enum SubscribeError {
    #[error("track was not announced")]
    NotAnnounced,
    #[error("track was closed")]
    Closed,
    #[error("session was closed")]
    SessionClosed(#[error(source, std_err)] SessionError),
}

#[stack_error(derive)]
#[error("live actor died")]
struct LiveActorDiedError;

impl From<mpsc::error::SendError<ActorMessage>> for LiveActorDiedError {
    fn from(_value: mpsc::error::SendError<ActorMessage>) -> Self {
        Self
    }
}

/// Media sessions on one endpoint. Media only ever moves inside a call: join
/// one with [`Self::join`] to publish or subscribe.
#[derive(Debug, Clone)]
pub struct Moq {
    endpoint: Endpoint,
    calls: ActiveCalls,
    next_call_id: Arc<AtomicU64>,
}

impl Moq {
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            calls: ActiveCalls::new(endpoint.id()),
            endpoint,
            next_call_id: Default::default(),
        }
    }

    /// Enter the call `secret` belongs to. Until the returned handle ends the
    /// call, incoming connections that prove they hold the same secret get a
    /// session in it; every other incoming connection is closed.
    pub fn join(&self, secret: CallSecret) -> MoqCall {
        let id = self.next_call_id.fetch_add(1, Ordering::Relaxed);
        let ended = CancellationToken::new();
        let (tx, rx) = mpsc::channel(16);
        let actor = Actor::new(self.endpoint.clone(), secret.clone());
        let task = n0_future::task::spawn(
            {
                let ended = ended.clone();
                async move {
                    ended.run_until_cancelled(actor.run(rx)).await;
                }
            }
            .instrument(error_span!("LiveActor")),
        );
        self.calls.add(ActiveCall {
            id,
            secret,
            sessions: tx.clone(),
            ended: ended.clone(),
        });
        MoqCall {
            tx,
            publish_generation: Default::default(),
            membership: Arc::new(Membership {
                id,
                calls: self.calls.clone(),
                ended,
                _actor: AbortOnDropHandle::new(task),
            }),
        }
    }

    pub fn protocol_handler(&self) -> MoqProtocolHandler {
        MoqProtocolHandler {
            calls: self.calls.clone(),
        }
    }
}

/// This endpoint's place in one call. Dropping it ends the call here.
#[derive(Debug)]
struct Membership {
    id: u64,
    calls: ActiveCalls,
    ended: CancellationToken,
    _actor: AbortOnDropHandle<()>,
}

impl Membership {
    fn end(&self) {
        self.calls.remove(self.id);
        self.ended.cancel();
    }
}

impl Drop for Membership {
    fn drop(&mut self) {
        self.end();
    }
}

/// A call this endpoint is in. Everything published here reaches only the
/// call's own sessions. The call ends here on [`Self::end`], or when the last
/// clone drops.
#[derive(Debug, Clone)]
pub struct MoqCall {
    tx: mpsc::Sender<ActorMessage>,
    /// Hands out publish generations, so an unpublish names exactly the
    /// broadcast it withdraws and never a newer one under the same name.
    publish_generation: Arc<AtomicU64>,
    membership: Arc<Membership>,
}

impl MoqCall {
    /// Leave the call: stop admitting connections to it and close every
    /// session it has.
    pub fn end(&self) {
        self.membership.end();
    }

    /// Wait until the call has ended here.
    pub async fn ended(&self) {
        self.membership.ended.cancelled().await;
    }

    /// Offer `producer` to every current and future session of this call
    /// under `name`.
    ///
    /// Returns the publish generation; pass it to [`Self::try_unpublish`] to
    /// withdraw this broadcast without touching a newer one of the same name.
    /// The actor keeps only a consumer, so the broadcast also ends on its own
    /// when the caller drops its last producer.
    pub async fn publish(&self, name: impl ToString, producer: BroadcastProducer) -> Result<u64> {
        let generation = self.publish_generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.tx
            .send(ActorMessage::PublishBroadcast {
                broadcast_name: name.to_string(),
                producer,
                generation,
            })
            .await
            .std_context("live actor died")?;
        Ok(generation)
    }

    /// Stop offering the broadcast published as `generation` under `name` to
    /// new sessions, without waiting. Sessions already serving it stop when
    /// its producers drop. Gives up if the actor's queue is full or gone.
    pub fn try_unpublish(&self, name: impl ToString, generation: u64) {
        self.tx
            .try_send(ActorMessage::Unpublish {
                broadcast_name: name.to_string(),
                generation,
            })
            .ok();
    }

    pub async fn published_broadcasts(&self) -> Vec<String> {
        let (reply, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorMessage::GetPublished { reply })
            .await
            .is_err()
        {
            return vec![];
        }
        reply_rx.await.unwrap_or_default()
    }

    /// Open (or reuse) a session to `remote`, which must be in this call.
    pub async fn connect(&self, remote: impl Into<EndpointAddr>) -> Result<MoqSession, AnyError> {
        let (reply, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorMessage::Connect {
                remote: remote.into(),
                reply,
            })
            .await
            .map_err(|_| LiveActorDiedError)?;
        reply_rx
            .await
            .map_err(|_| LiveActorDiedError)?
            .map_err(|err| anyerr!(err))
    }
}

#[derive(Debug, Clone)]
pub struct MoqProtocolHandler {
    calls: ActiveCalls,
}

impl MoqProtocolHandler {
    async fn handle_connection(&self, connection: Connection) -> Result<(), Error> {
        let (proven, call) = self.calls.admit(connection).await?;
        // The call can end while the session is still being set up.
        let session = call
            .ended
            .run_until_cancelled(MoqSession::accept(&proven))
            .await
            .ok_or_else(|| e!(Error::NotAMember))??;
        info!(remote = %session.remote_id().fmt_short(), "accepted");
        call.sessions
            .send(ActorMessage::HandleSession { session, proven })
            .await
            .map_err(LiveActorDiedError::from)?;
        Ok(())
    }
}

impl ProtocolHandler for MoqProtocolHandler {
    async fn accept(&self, connection: Connection) -> Result<(), iroh::protocol::AcceptError> {
        let remote = connection.remote_id();
        if let Err(err) = self.handle_connection(connection).await {
            debug!(remote = %remote.fmt_short(), "refused: {err:#}");
        }
        Ok(())
    }
}

// TODO: resubscribing session?
// struct MoqSession2 {
//     session: MoqSession,
//     tx: mpsc::Sender<ActorMessage>,
//     remote: EndpointAddr,
// }

// impl MoqSession2 {
//     pub async fn subscribe(&mut self, name: &str) -> Result<BroadcastConsumer> {
//         match self.session.subscribe(name).await {
//             Ok(consumer) => return Ok(consumer),
//             Err(err) => {
//                 warn!("first attempt to subscribe failed, retrying. reason: {err:#}");
//                 let (reply, reply_rx) = oneshot::channel();
//                 self.tx
//                     .send(ActorMessage::Connect {
//                         remote: self.remote.clone(),
//                         reply,
//                     })
//                     .await
//                     .map_err(|_| LiveActorDiedError)?;
//                 self.session = reply_rx
//                     .await
//                     .map_err(|_| LiveActorDiedError)?
//                     .map_err(|err| anyerr!(err))?;
//                 self.session.subscribe(name).await.map_err(Into::into)
//             }
//         }
//     }
// }

/// A media session with a member of the same call.
#[derive(Clone)]
pub struct MoqSession {
    wt_session: web_transport_iroh::Session,
    /// Broadcasts we serve to the peer. We hold the producer; the moq client/
    /// server was handed `publish.consume()` and forwards what we publish here.
    publish: OriginProducer,
    /// Broadcasts the peer announces to us. The moq client/server writes into
    /// the paired producer; this consumer reads the announcements.
    subscribe: OriginConsumer,
    /// The moq-net session. Kept alive: in moq-net 0.17 it is `Arc`-backed and
    /// drives the connection pump, so dropping it would tear the session down.
    _moq: moq_lite::Session,
}

impl MoqSession {
    async fn connect(proven: &ProvenConnection) -> Result<Self, Error> {
        let wt_session = web_transport_iroh::Session::raw(proven.connection().clone());
        let publish = Origin::random().produce();
        let subscribe = Origin::random().produce();
        let subscribe_consumer = subscribe.consume();
        // moq-net's Client reads broadcasts from the publish consumer and writes
        // the peer's announcements into the subscribe producer (moved in).
        let moq = Client::new()
            .with_publish(publish.consume())
            .with_consume(subscribe)
            .connect(wt_session.clone())
            .await?;
        Ok(Self {
            publish,
            subscribe: subscribe_consumer,
            wt_session,
            _moq: moq,
        })
    }

    async fn accept(proven: &ProvenConnection) -> Result<Self, Error> {
        let wt_session = web_transport_iroh::Session::raw(proven.connection().clone());
        let publish = Origin::random().produce();
        let subscribe = Origin::random().produce();
        let subscribe_consumer = subscribe.consume();
        let moq = Server::new()
            .with_publish(publish.consume())
            .with_consume(subscribe)
            .accept(wt_session.clone())
            .await?;
        Ok(Self {
            publish,
            subscribe: subscribe_consumer,
            wt_session,
            _moq: moq,
        })
    }

    pub fn remote_id(&self) -> EndpointId {
        self.wt_session.conn().remote_id()
    }

    pub fn conn(&self) -> &iroh::endpoint::Connection {
        self.wt_session.conn()
    }

    pub async fn subscribe(&mut self, name: &str) -> Result<BroadcastConsumer, SubscribeError> {
        if self.wt_session.close_reason().is_some() {
            return Err(e!(SubscribeError::Closed));
        }
        // `announced_broadcast` blocks until the exact path is announced (or the
        // consumer closes), racing the session close so a dead peer errors out.
        tokio::select! {
            broadcast = self.subscribe.announced_broadcast(name) => {
                broadcast.ok_or_else(|| e!(SubscribeError::NotAnnounced))
            }
            reason = self.wt_session.closed() => Err(reason.into()),
        }
    }

    pub fn publish(&self, name: String, broadcast: BroadcastConsumer) {
        self.publish.publish_broadcast(name, broadcast);
    }

    pub fn close(&self, error_code: u32, reason: &[u8]) {
        self.wt_session.close(error_code, reason);
    }

    pub async fn closed(&self) -> web_transport_iroh::SessionError {
        self.wt_session.closed().await
    }
}

#[allow(clippy::large_enum_variant)]
enum ActorMessage {
    HandleSession {
        session: MoqSession,
        proven: ProvenConnection,
    },
    PublishBroadcast {
        broadcast_name: BroadcastName,
        producer: BroadcastProducer,
        generation: u64,
    },
    Unpublish {
        broadcast_name: BroadcastName,
        generation: u64,
    },
    Connect {
        remote: EndpointAddr,
        reply: oneshot::Sender<Result<MoqSession, Arc<AnyError>>>,
    },
    GetPublished {
        reply: oneshot::Sender<Vec<BroadcastName>>,
    },
}

type BroadcastName = String;

/// Runs one call. Dropping it closes every connection the call has, because
/// the tasks it owns hold them.
#[allow(clippy::type_complexity)]
struct Actor {
    endpoint: Endpoint,
    secret: CallSecret,
    /// What this endpoint offers, by name, with the generation that put it
    /// there. Publishing a name again replaces the entry; the generation lets
    /// the replaced broadcast's close leave the new one alone.
    ///
    /// Only a consumer is kept: holding a producer here would keep a broadcast
    /// alive, and announced to every peer, after its owner had dropped it.
    publishing: HashMap<BroadcastName, (u64, BroadcastConsumer)>,
    publishing_closed_futs: FuturesUnordered<BoxFuture<(BroadcastName, u64)>>,
    /// One session per peer, tagged with the id it was registered under, so
    /// an old session closing never evicts a newer one for the same peer.
    sessions: HashMap<EndpointId, (u64, MoqSession)>,
    next_session_id: u64,
    session_tasks: JoinSet<(
        EndpointId,
        u64,
        Result<(), web_transport_iroh::SessionError>,
    )>,
    pending_connects: HashMap<EndpointId, Vec<oneshot::Sender<Result<MoqSession, Arc<AnyError>>>>>,
    pending_connect_tasks: JoinSet<(EndpointId, Result<(MoqSession, ProvenConnection), AnyError>)>,
}

impl Actor {
    pub fn new(endpoint: Endpoint, secret: CallSecret) -> Self {
        Self {
            endpoint,
            secret,
            publishing: Default::default(),
            publishing_closed_futs: Default::default(),
            sessions: Default::default(),
            next_session_id: 0,
            session_tasks: Default::default(),
            pending_connects: Default::default(),
            pending_connect_tasks: Default::default(),
        }
    }

    pub async fn run(mut self, mut inbox: mpsc::Receiver<ActorMessage>) {
        loop {
            tokio::select! {
                msg = inbox.recv() => {
                    match msg {
                        None => break,
                        Some(msg) => self.handle_message(msg)
                    }
                }
                Some(res) = self.session_tasks.join_next(), if !self.session_tasks.is_empty() => {
                    let (endpoint_id, session_id, res) = res.expect("session task panicked");
                    info!(remote=%endpoint_id.fmt_short(), "session closed: {res:?}");
                    remove_if_current(&mut self.sessions, &endpoint_id, session_id);
                }
                Some((name, generation)) = self.publishing_closed_futs.next(), if !self.publishing_closed_futs.is_empty() => {
                    // Only forget the broadcast that closed. A newer one may
                    // have taken its name since (a room restarted), and
                    // removing that would leave every later session without it.
                    remove_if_current(&mut self.publishing, &name, generation);
                }
                Some(res) = self.pending_connect_tasks.join_next(), if !self.pending_connect_tasks.is_empty() => {
                    let (endpoint_id, res) = res.expect("connect task panicked");
                    match res {
                        Ok((session, proven)) => {
                            info!(remote=%endpoint_id.fmt_short(), "connected");
                            self.handle_incoming_session(session, proven);
                        }
                        Err(err) => {
                            info!(remote=%endpoint_id.fmt_short(), "connect failed: {err:#}");
                            let replies = self.pending_connects.remove(&endpoint_id).into_iter().flatten();
                            let err = Arc::new(err);
                            for reply in replies {
                                reply.send(Err(err.clone())).ok();
                            }

                        }
                    }
                }
            }
        }
    }

    fn handle_message(&mut self, msg: ActorMessage) {
        match msg {
            ActorMessage::HandleSession { session, proven } => {
                self.handle_incoming_session(session, proven)
            }
            ActorMessage::PublishBroadcast {
                broadcast_name: name,
                producer,
                generation,
            } => self.handle_publish_broadcast(name, producer, generation),
            ActorMessage::Unpublish {
                broadcast_name,
                generation,
            } => {
                if remove_if_current(&mut self.publishing, &broadcast_name, generation) {
                    info!(name = %broadcast_name, generation, "unpublished");
                }
            }
            ActorMessage::Connect { remote, reply } => self.handle_connect(remote, reply),
            ActorMessage::GetPublished { reply } => {
                let names = self.publishing.keys().cloned().collect();
                reply.send(names).ok();
            }
        }
    }

    fn handle_incoming_session(&mut self, session: MoqSession, proven: ProvenConnection) {
        tracing::info!("handle new incoming session");
        let remote = session.remote_id();
        for (name, (_, broadcast)) in self.publishing.iter() {
            session.publish(name.to_string(), broadcast.clone());
        }
        self.next_session_id += 1;
        let session_id = self.next_session_id;
        self.sessions.insert(remote, (session_id, session.clone()));
        for reply in self.pending_connects.remove(&remote).into_iter().flatten() {
            reply.send(Ok(session.clone())).ok();
        }

        self.session_tasks.spawn(async move {
            let _proven = proven;
            let res = match session.closed().await {
                SessionError::ConnectionError(ConnectionError::LocallyClosed) => Ok(()),
                err => Err(err),
            };
            (remote, session_id, res)
        });
    }

    fn handle_publish_broadcast(
        &mut self,
        name: BroadcastName,
        producer: BroadcastProducer,
        generation: u64,
    ) {
        for (_, session) in self.sessions.values_mut() {
            session
                .publish
                .publish_broadcast(name.clone(), producer.consume());
        }
        // Hold the consumer inside the future: moq-net's `closed()` borrows
        // `&self`, so the consumer must outlive the await.
        let closed_consumer = producer.consume();
        self.publishing
            .insert(name.clone(), (generation, producer.consume()));
        // `producer` drops at the end of this call: the caller's own handle
        // decides the broadcast's lifetime, not this actor.
        self.publishing_closed_futs.push(Box::pin(async move {
            closed_consumer.closed().await;
            (name, generation)
        }));
    }

    fn handle_connect(
        &mut self,
        remote: EndpointAddr,
        reply: oneshot::Sender<Result<MoqSession, Arc<AnyError>>>,
    ) {
        let remote_id = remote.id;
        if let Some((_, session)) = self.sessions.get(&remote_id) {
            // Check if the cached session's QUIC connection is still alive.
            // A connection can die (path failure, idle timeout) without the
            // session_tasks future having fired yet. Reusing a dead session
            // causes "Broadcast closed before receiving catalog" errors.
            if session.conn().close_reason().is_none() {
                reply.send(Ok(session.clone())).ok();
                return;
            }
            // Connection is dead — evict and establish a new one.
            info!(remote=%remote_id.fmt_short(), "cached session has dead connection, evicting and reconnecting");
            self.sessions.remove(&remote_id);
        }
        match self.pending_connects.entry(remote_id) {
            hash_map::Entry::Occupied(mut entry) => {
                entry.get_mut().push(reply);
            }
            hash_map::Entry::Vacant(entry) => {
                let endpoint = self.endpoint.clone();
                let secret = self.secret.clone();
                self.pending_connect_tasks.spawn(async move {
                    let connect = async {
                        let proven = ProvenConnection::dial(&endpoint, remote, &secret).await?;
                        let session = MoqSession::connect(&proven).await?;
                        Ok::<_, Error>((session, proven))
                    };
                    (remote_id, connect.await.map_err(Into::into))
                });
                entry.insert(Default::default()).push(reply);
            }
        }
    }
}

/// Remove `key` only if its entry still carries `tag`, the id or generation
/// that was current when the caller learned of it. Returns whether it did.
///
/// Sessions and published broadcasts are both replaced in place when a peer
/// reconnects or a room restarts; the old one's close must not take the new
/// one with it.
fn remove_if_current<K: std::hash::Hash + Eq, V>(
    map: &mut HashMap<K, (u64, V)>,
    key: &K,
    tag: u64,
) -> bool {
    if map.get(key).is_some_and(|(current, _)| *current == tag) {
        map.remove(key);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_close_leaves_the_newer_entry_alone() {
        let mut map: HashMap<&str, (u64, &str)> = HashMap::new();
        map.insert("cam", (1, "first room"));
        map.insert("cam", (2, "restarted room"));
        assert!(!remove_if_current(&mut map, &"cam", 1));
        assert_eq!(map.get("cam"), Some(&(2, "restarted room")));
        assert!(remove_if_current(&mut map, &"cam", 2));
        assert!(map.is_empty());
    }

    #[test]
    fn removing_a_missing_key_is_a_no_op() {
        let mut map: HashMap<&str, (u64, ())> = HashMap::new();
        assert!(!remove_if_current(&mut map, &"cam", 7));
    }
}
