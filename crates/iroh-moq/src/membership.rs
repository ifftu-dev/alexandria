// Copyright 2026 Pratyush Pundir <pratyush@alexandria.ifftu.dev>
// Licensed under the Apache License, Version 2.0 — see LICENSE-APACHE.
//
// Original Alexandria work, not derived from n0-computer/iroh-live.
// See crates/VENDORING.md.

//! Who may hold a media session.
//!
//! Every call has a [`CallSecret`] that only its members hold. Before any MoQ
//! traffic, both ends of a connection prove they hold it, on the connection's
//! first stream:
//!
//! 1. dialer → acceptor: 32 random bytes
//! 2. acceptor → dialer: 32 random bytes
//! 3. dialer → acceptor: BLAKE3 keyed with the secret over the label, the
//!    dialer's role, both endpoint ids and both random values
//! 4. acceptor → dialer: the same under the acceptor's role
//!
//! The endpoint ids are the ones the QUIC handshake authenticated, so a proof
//! holds only between those two endpoints, and the random values tie it to
//! that one connection. The call is never named on the wire: the acceptor
//! finds it by which active secret the proof matches.
//!
//! [`ProvenConnection`] is the only thing a MoQ session can be built from, and
//! only this module makes one. Dropping it closes the connection.

use std::{
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

use iroh::{Endpoint, EndpointAddr, EndpointId, endpoint::Connection};
use n0_error::e;
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

use crate::{ALPN, ActorMessage, Error};

/// How long a connection may take to prove its membership.
pub const PROOF_TIMEOUT: Duration = Duration::from_secs(5);

/// How many incoming connections may be proving membership at once.
pub const MAX_UNPROVEN: usize = 16;

const LABEL: &[u8] = b"alexandria-call-media-v1";
const REFUSED: u32 = 1;

/// The random value that makes its holder a member of one call.
#[derive(Clone, Serialize, Deserialize)]
pub struct CallSecret([u8; 32]);

impl CallSecret {
    pub fn generate() -> Self {
        Self(rand::random())
    }

    fn proof(
        &self,
        role: Role,
        dialer: EndpointId,
        acceptor: EndpointId,
        dialer_random: &[u8; 32],
        acceptor_random: &[u8; 32],
    ) -> blake3::Hash {
        // Every field has a fixed length, so the message has one reading.
        blake3::Hasher::new_keyed(&self.0)
            .update(LABEL)
            .update(&[role as u8])
            .update(dialer.as_bytes())
            .update(acceptor.as_bytes())
            .update(dialer_random)
            .update(acceptor_random)
            .finalize()
    }
}

impl fmt::Debug for CallSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CallSecret(..)")
    }
}

#[derive(Clone, Copy)]
enum Role {
    Dialer = 1,
    Acceptor = 2,
}

/// A connection whose two ends have proven they are in the same call.
/// Dropping it closes the connection.
#[derive(Debug)]
pub(crate) struct ProvenConnection(Connection);

impl ProvenConnection {
    pub(crate) fn connection(&self) -> &Connection {
        &self.0
    }

    /// Connect to `remote`, prove membership of the call `secret` belongs to,
    /// and check that `remote` is in it too.
    pub(crate) async fn dial(
        endpoint: &Endpoint,
        remote: EndpointAddr,
        secret: &CallSecret,
    ) -> Result<Self, Error> {
        let connection = endpoint.connect(remote, ALPN).await?;
        let prove = prove_as_dialer(endpoint.id(), &connection, secret);
        let proven = tokio::time::timeout(PROOF_TIMEOUT, prove)
            .await
            .unwrap_or(None);
        match proven {
            Some(()) => Ok(Self(connection)),
            None => Err(refuse(&connection)),
        }
    }
}

impl Drop for ProvenConnection {
    fn drop(&mut self) {
        self.0.close(0u32.into(), b"call session ended");
    }
}

fn refuse(connection: &Connection) -> Error {
    connection.close(REFUSED.into(), b"not in this call");
    e!(Error::NotAMember)
}

async fn prove_as_dialer(
    me: EndpointId,
    connection: &Connection,
    secret: &CallSecret,
) -> Option<()> {
    let remote = connection.remote_id();
    let (mut send, mut recv) = connection.open_bi().await.ok()?;
    let ours: [u8; 32] = rand::random();
    send.write_all(&ours).await.ok()?;
    let mut theirs = [0; 32];
    recv.read_exact(&mut theirs).await.ok()?;
    let proof = secret.proof(Role::Dialer, me, remote, &ours, &theirs);
    send.write_all(proof.as_bytes()).await.ok()?;
    let mut answer = [0; 32];
    recv.read_exact(&mut answer).await.ok()?;
    // `blake3::Hash` compares in constant time.
    (secret.proof(Role::Acceptor, me, remote, &ours, &theirs) == answer).then_some(())
}

/// One call this endpoint is in, as incoming connections see it.
#[derive(Debug, Clone)]
pub(crate) struct ActiveCall {
    pub(crate) id: u64,
    pub(crate) secret: CallSecret,
    pub(crate) sessions: mpsc::Sender<ActorMessage>,
    pub(crate) ended: CancellationToken,
}

/// The calls this endpoint is in now. A connection that proves none of them
/// is refused.
#[derive(Debug, Clone)]
pub(crate) struct ActiveCalls {
    me: EndpointId,
    calls: Arc<Mutex<Vec<ActiveCall>>>,
    unproven: Arc<Semaphore>,
}

impl ActiveCalls {
    pub(crate) fn new(me: EndpointId) -> Self {
        Self {
            me,
            calls: Default::default(),
            unproven: Arc::new(Semaphore::new(MAX_UNPROVEN)),
        }
    }

    pub(crate) fn add(&self, call: ActiveCall) {
        self.calls.lock().expect("poisoned").push(call);
    }

    pub(crate) fn remove(&self, id: u64) {
        self.calls
            .lock()
            .expect("poisoned")
            .retain(|call| call.id != id);
    }

    fn is_empty(&self) -> bool {
        self.calls.lock().expect("poisoned").is_empty()
    }

    /// The call `matches` picks. The newest wins, so a call being left never
    /// takes a session meant for the same room opened again.
    fn find(&self, matches: impl Fn(&ActiveCall) -> bool) -> Option<ActiveCall> {
        let calls = self.calls.lock().expect("poisoned");
        calls.iter().rev().find(|call| matches(call)).cloned()
    }

    /// Admit an incoming connection to the call it proves membership of, or
    /// close it.
    pub(crate) async fn admit(
        &self,
        connection: Connection,
    ) -> Result<(ProvenConnection, ActiveCall), Error> {
        if self.is_empty() {
            return Err(refuse(&connection));
        }
        let Ok(_unproven) = self.unproven.try_acquire() else {
            return Err(refuse(&connection));
        };
        let proven = tokio::time::timeout(PROOF_TIMEOUT, self.check_dialer(&connection))
            .await
            .unwrap_or(None);
        match proven {
            Some(call) => Ok((ProvenConnection(connection), call)),
            None => Err(refuse(&connection)),
        }
    }

    async fn check_dialer(&self, connection: &Connection) -> Option<ActiveCall> {
        let (me, remote) = (self.me, connection.remote_id());
        let (mut send, mut recv) = connection.accept_bi().await.ok()?;
        let mut theirs = [0; 32];
        recv.read_exact(&mut theirs).await.ok()?;
        let ours: [u8; 32] = rand::random();
        send.write_all(&ours).await.ok()?;
        let mut proof = [0; 32];
        recv.read_exact(&mut proof).await.ok()?;
        let call =
            self.find(|call| call.secret.proof(Role::Dialer, remote, me, &theirs, &ours) == proof)?;
        let answer = call
            .secret
            .proof(Role::Acceptor, remote, me, &theirs, &ours);
        send.write_all(answer.as_bytes()).await.ok()?;
        send.finish().ok()?;
        Some(call)
    }
}

#[cfg(test)]
mod tests {
    use iroh::{RelayMode, TransportAddr};

    use super::*;

    async fn endpoint() -> Endpoint {
        Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .alpns(vec![ALPN.to_vec()])
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap()
    }

    fn addr(endpoint: &Endpoint) -> EndpointAddr {
        let sockets = endpoint.bound_sockets();
        let socket = sockets.into_iter().find(|s| s.is_ipv4()).unwrap();
        EndpointAddr::from_parts(endpoint.id(), [TransportAddr::Ip(socket)])
    }

    /// An endpoint in the call `secret` belongs to that admits every incoming
    /// connection through [`ActiveCalls::admit`] and keeps the ones it admits.
    async fn host(secret: &CallSecret) -> (Endpoint, ActiveCalls) {
        let endpoint = endpoint().await;
        let calls = ActiveCalls::new(endpoint.id());
        calls.add(ActiveCall {
            id: 0,
            secret: secret.clone(),
            sessions: mpsc::channel(1).0,
            ended: CancellationToken::new(),
        });
        let (accepting, admitting) = (endpoint.clone(), calls.clone());
        tokio::spawn(async move {
            while let Some(incoming) = accepting.accept().await {
                let calls = admitting.clone();
                tokio::spawn(async move {
                    let connection = incoming.await.unwrap();
                    if let Ok((proven, _)) = calls.admit(connection).await {
                        proven.connection().closed().await;
                    }
                });
            }
        });
        (endpoint, calls)
    }

    /// Run the dialer's side by hand with the proof `prove` makes from the
    /// two random values. Returns the acceptor's answer, if it admits us.
    async fn dial_with(
        connection: &Connection,
        ours: [u8; 32],
        prove: impl FnOnce(&[u8; 32]) -> [u8; 32],
    ) -> Option<[u8; 32]> {
        let (mut send, mut recv) = connection.open_bi().await.unwrap();
        send.write_all(&ours).await.unwrap();
        let mut theirs = [0; 32];
        recv.read_exact(&mut theirs).await.unwrap();
        send.write_all(&prove(&theirs)).await.unwrap();
        let mut answer = [0; 32];
        recv.read_exact(&mut answer).await.ok()?;
        Some(answer)
    }

    #[tokio::test]
    async fn a_proof_holds_only_on_the_connection_it_was_made_for() {
        let secret = CallSecret::generate();
        let (host, _calls) = host(&secret).await;
        let member = endpoint().await;
        let ours = [7; 32];

        let first = member.connect(addr(&host), ALPN).await.unwrap();
        let mut used = [0; 32];
        let answer = dial_with(&first, ours, |theirs| {
            used = *secret
                .proof(Role::Dialer, member.id(), host.id(), &ours, theirs)
                .as_bytes();
            used
        })
        .await;
        assert!(answer.is_some());

        let second = member.connect(addr(&host), ALPN).await.unwrap();
        assert_eq!(dial_with(&second, ours, |_| used).await, None);
    }

    #[tokio::test]
    async fn a_proof_holds_only_for_the_peer_that_made_it() {
        let secret = CallSecret::generate();
        let (host, _calls) = host(&secret).await;
        let (member, other) = (endpoint().await, endpoint().await);
        let connection = other.connect(addr(&host), ALPN).await.unwrap();
        // Everything matches this connection except whose proof it is.
        let answer = dial_with(&connection, [7; 32], |theirs| {
            *secret
                .proof(Role::Dialer, member.id(), host.id(), &[7; 32], theirs)
                .as_bytes()
        })
        .await;
        assert_eq!(answer, None);
    }

    #[tokio::test]
    async fn a_dialer_accepts_no_answer_but_the_acceptors_own_proof() {
        let secret = CallSecret::generate();
        let (member, other) = (endpoint().await, endpoint().await);
        let accepting = other.clone();
        tokio::spawn(async move {
            let connection = accepting.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = connection.accept_bi().await.unwrap();
            let mut bytes = [0; 32];
            // Send back each value received, the proof included.
            while recv.read_exact(&mut bytes).await.is_ok() {
                send.write_all(&bytes).await.unwrap();
            }
        });
        let dialed = ProvenConnection::dial(&member, addr(&other), &secret).await;
        assert!(matches!(dialed, Err(Error::NotAMember { .. })));
    }

    #[tokio::test]
    async fn without_a_call_connections_are_closed_at_once() {
        let secret = CallSecret::generate();
        let (host, calls) = host(&secret).await;
        calls.remove(0);
        let member = endpoint().await;
        let connection = member.connect(addr(&host), ALPN).await.unwrap();
        tokio::time::timeout(PROOF_TIMEOUT / 2, connection.closed())
            .await
            .expect("closed without waiting for a proof");
    }

    #[tokio::test]
    async fn connections_without_a_proof_are_few_and_short_lived() {
        let secret = CallSecret::generate();
        let (host, _calls) = host(&secret).await;
        let silent = endpoint().await;
        let mut waiting = Vec::new();
        for _ in 0..MAX_UNPROVEN {
            waiting.push(silent.connect(addr(&host), ALPN).await.unwrap());
        }
        let extra = silent.connect(addr(&host), ALPN).await.unwrap();
        tokio::time::timeout(PROOF_TIMEOUT / 2, extra.closed())
            .await
            .expect("one over the limit is closed at once");
        for connection in &waiting {
            tokio::time::timeout(PROOF_TIMEOUT * 2, connection.closed())
                .await
                .expect("closed when the time to prove membership is up");
        }
        let member = endpoint().await;
        ProvenConnection::dial(&member, addr(&host), &secret)
            .await
            .expect("a member is admitted once there is room");
    }
}
