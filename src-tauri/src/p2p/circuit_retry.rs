//! Keep cached addresses from repeatedly opening the same rejected relay circuit.
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Instant;

use futures::future::BoxFuture;
use futures::FutureExt;
use libp2p::core::transport::{DialOpts, ListenerId, TransportError, TransportEvent};
use libp2p::multiaddr::Protocol;
use libp2p::{relay, Multiaddr, PeerId, Transport};
use lru::LruCache;

type Route = (PeerId, PeerId);

fn route(addr: &Multiaddr) -> Option<Route> {
    let mut parts = addr.iter();
    let relay = parts
        .by_ref()
        .take_while(|part| *part != Protocol::P2pCircuit)
        .filter_map(peer_component)
        .last()?;
    Some((relay, parts.find_map(peer_component)?))
}

fn peer_component(component: Protocol<'_>) -> Option<PeerId> {
    match component {
        Protocol::P2p(peer) => Some(peer),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attempt {
    Started(Instant),
    NoReservation,
}

#[derive(Clone)]
pub(super) struct CircuitRetries(Arc<Mutex<LruCache<Route, Attempt>>>);

impl Default for CircuitRetries {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(LruCache::new(
            NonZeroUsize::new(4096).expect("positive capacity"),
        ))))
    }
}

impl CircuitRetries {
    fn begin(&self, key: Route, now: Instant) -> bool {
        let mut attempts = self.0.lock().expect("circuit retry cache");
        match attempts.get(&key) {
            Some(Attempt::NoReservation) => return false,
            Some(Attempt::Started(at))
                if now.duration_since(*at) < super::peer_exchange::REDIAL_COOLDOWN =>
            {
                return false
            }
            _ => {}
        }
        attempts.put(key, Attempt::Started(now));
        true
    }

    fn finish<T>(
        &self,
        key: Route,
        started: Instant,
        result: Result<&T, &relay::client::transport::Error>,
    ) {
        let mut attempts = self.0.lock().expect("circuit retry cache");
        if attempts.peek(&key) == Some(&Attempt::Started(started)) {
            match result {
                Ok(_) => {
                    attempts.pop(&key);
                }
                Err(relay::client::transport::Error::Connect(
                    relay::outbound::hop::ConnectError::NoReservation,
                )) => {
                    attempts.put(key, Attempt::NoReservation);
                }
                Err(_) => {}
            }
        }
    }

    // A signed announcement or an explicit connection request supplies fresh
    // evidence for this particular route. Leave an in-flight attempt alone.
    pub(super) fn advertised(&self, addr: &Multiaddr, peer: PeerId) {
        if let Some(key) = route(addr) {
            let mut attempts = self.0.lock().expect("circuit retry cache");
            if key.1 == peer && attempts.peek(&key) == Some(&Attempt::NoReservation) {
                attempts.pop(&key);
            }
        }
    }
}

pub(super) struct CircuitTransport {
    pub inner: relay::client::Transport,
    pub retries: CircuitRetries,
}

type Inner = relay::client::Transport;

impl Transport for CircuitTransport {
    type Output = <Inner as Transport>::Output;
    type Error = <Inner as Transport>::Error;
    type ListenerUpgrade = <Inner as Transport>::ListenerUpgrade;
    type Dial = BoxFuture<'static, Result<Self::Output, Self::Error>>;

    fn listen_on(
        &mut self,
        id: ListenerId,
        addr: Multiaddr,
    ) -> Result<(), TransportError<Self::Error>> {
        self.inner.listen_on(id, addr)
    }
    fn remove_listener(&mut self, id: ListenerId) -> bool {
        self.inner.remove_listener(id)
    }

    fn dial(
        &mut self,
        addr: Multiaddr,
        opts: DialOpts,
    ) -> Result<Self::Dial, TransportError<Self::Error>> {
        let dial = self.inner.dial(addr.clone(), opts)?;
        let key =
            route(&addr).ok_or_else(|| TransportError::MultiaddrNotSupported(addr.clone()))?;
        let started = Instant::now();
        if !self.retries.begin(key, started) {
            return Err(TransportError::MultiaddrNotSupported(addr));
        }
        let retries = self.retries.clone();
        Ok(async move {
            let result = dial.await;
            retries.finish(key, started, result.as_ref());
            result
        }
        .boxed())
    }

    fn poll(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<TransportEvent<Self::ListenerUpgrade, Self::Error>> {
        Pin::new(&mut self.inner).poll(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_attempts_expire_and_success_allows_reconnect() {
        let retries = CircuitRetries::default();
        let key = (PeerId::random(), PeerId::random());
        let now = Instant::now();
        assert!(retries.begin(key, now));
        let later = now + super::super::peer_exchange::REDIAL_COOLDOWN;
        assert!(retries.begin(key, later));
        retries.finish(key, now, Ok(&()));
        assert!(!retries.begin(key, later));
        retries.finish(key, later, Ok(&()));
        assert!(retries.begin(key, later));
    }

    #[test]
    fn missing_reservation_requires_fresh_evidence_for_the_same_route() {
        let retries = CircuitRetries::default();
        let key = (PeerId::random(), PeerId::random());
        let addr: Multiaddr = format!(
            "/ip4/127.0.0.1/tcp/4001/p2p/{}/p2p-circuit/p2p/{}",
            key.0, key.1
        )
        .parse()
        .unwrap();
        let now = Instant::now();
        assert!(retries.begin(key, now));
        assert!(!retries.begin(key, now));
        let error = relay::client::transport::Error::Connect(
            relay::outbound::hop::ConnectError::NoReservation,
        );
        retries.finish::<()>(key, now, Err(&error));
        assert!(retries.begin((PeerId::random(), key.1), now));
        retries.advertised(&addr, PeerId::random());
        assert!(!retries.begin(key, now + super::super::peer_exchange::REDIAL_COOLDOWN));
        retries.advertised(&addr, key.1);
        assert!(retries.begin(key, now));
    }
}
