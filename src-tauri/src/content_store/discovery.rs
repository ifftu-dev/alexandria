//! Content provider discovery over iroh-gossip.
//!
//! Answers "I have a BLAKE3 hash — which endpoints can serve it?" by producing
//! a set of candidate [`EndpointAddr`]s for [`super::fetch`] to try.
//!
//! Mechanism: a single well-known gossip topic. A node that holds content
//! broadcasts an [`Announce`] — "endpoint E holds hashes [H…]" — and every
//! subscriber folds it into a TTL'd provider table. Announcements are *hints*,
//! not authority: the fetch is BLAKE3-verified, so a lying announcer simply
//! fails to serve and is skipped. No signature is required at this layer.
//!
//! The table is also directly seedable ([`ContentDiscovery::seed`]). That is
//! how the PinBoard layer injects known pinners for a subject, and how tests
//! inject providers deterministically without depending on gossip
//! swarm-formation timing.
//!
//! Scope note: one global topic is fine at current scale but means every
//! subscriber sees every announcement. Sharding the topic by content namespace
//! (e.g. by subject DID) is the natural next step and is intentionally left as
//! future work.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::{Endpoint, EndpointAddr};
use iroh_blobs::Hash;
use iroh_gossip::{Event, Gossip, GossipSender, TopicId};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

/// How long a learned provider entry stays valid before it must be re-announced.
const PROVIDER_TTL: Duration = Duration::from_secs(15 * 60);

/// A wire announcement: the sender endpoint holds these hashes.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Announce {
    addr: EndpointAddr,
    /// Hashes the provider is offering to serve.
    hashes: Vec<Hash>,
}

/// One known provider for a hash, with its expiry.
#[derive(Debug, Clone)]
struct ProviderEntry {
    addr: EndpointAddr,
    expires_at: Instant,
}

/// Provider table plus the gossip plumbing that keeps it fed.
///
/// Cheap to clone-wrap in an `Arc`; the resolver holds one `Arc<ContentDiscovery>`.
#[derive(Clone)]
pub struct ContentDiscovery {
    table: Arc<Mutex<HashMap<Hash, Vec<ProviderEntry>>>>,
    running: Arc<Mutex<Option<RunningDiscovery>>>,
}

#[derive(Clone)]
pub struct ContentLink {
    pub(crate) local: (iroh::EndpointId, u16),
    pub(crate) peers: tokio::sync::mpsc::Sender<EndpointAddr>,
}

struct RunningDiscovery {
    link: Option<ContentLink>,
    offers: Offers,
    sender: Option<GossipSender>,
    task: Option<JoinHandle<()>>,
}

type Offers = Arc<Mutex<Option<(iroh::EndpointId, std::collections::BTreeSet<Hash>)>>>;

async fn send_offers(
    sender: &GossipSender,
    id: iroh::EndpointId,
    hashes: &[Hash],
) -> Result<(), String> {
    for chunk in hashes.chunks(64) {
        let announce = Announce {
            addr: id.into(),
            hashes: chunk.to_vec(),
        };
        let bytes = postcard::to_stdvec(&announce).map_err(|e| format!("encode announce: {e}"))?;
        sender
            .broadcast(bytes.into())
            .await
            .map_err(|e| format!("broadcast announce: {e}"))?;
    }
    Ok(())
}

impl Drop for RunningDiscovery {
    fn drop(&mut self) {
        if let Some(task) = self.task.as_ref() {
            task.abort();
        }
    }
}

impl Default for ContentDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentDiscovery {
    pub fn new() -> Self {
        Self {
            table: Arc::new(Mutex::new(HashMap::new())),
            running: Arc::new(Mutex::new(None)),
        }
    }

    /// The network-scoped discovery topic id (BLAKE3 of `{protocol_namespace}/content-discovery/v1`).
    fn topic_id() -> TopicId {
        let seed = &crate::p2p::protocols::WireProtocols::active().content_discovery_seed;
        let hash = blake3::hash(seed.as_bytes());
        TopicId::from_bytes(*hash.as_bytes())
    }

    /// Directly record that `addr` can serve `hash` (fresh TTL).
    ///
    /// Used by the PinBoard layer to inject known pinners, and by tests to seed
    /// providers without waiting on a gossip swarm.
    pub async fn seed(&self, hash: Hash, addr: EndpointAddr) {
        let mut table = self.table.lock().await;
        insert_entry(&mut table, hash, addr);
    }

    /// Return the currently-known, unexpired providers for `hash`.
    ///
    /// Prunes expired entries as a side effect.
    pub async fn find_providers(&self, hash: Hash) -> Vec<EndpointAddr> {
        let now = Instant::now();
        let mut table = self.table.lock().await;
        let Some(entries) = table.get_mut(&hash) else {
            return Vec::new();
        };
        entries.retain(|e| e.expires_at > now);
        if entries.is_empty() {
            table.remove(&hash);
            return Vec::new();
        }
        entries.iter().map(|e| e.addr.clone()).collect()
    }

    /// Subscribe to the discovery topic and spawn the ingest loop.
    ///
    /// Inbound [`Announce`] messages are folded into the provider table. Call
    /// once when the node starts. `bootstrap` are endpoints already known to be
    /// on the topic (e.g. relays / registry peers); an empty list still works
    /// once neighbors are learned by other means.
    pub async fn start(
        &self,
        gossip: &Gossip,
        bootstrap: Vec<iroh::EndpointId>,
    ) -> Result<(), String> {
        self.subscribe(gossip, bootstrap, None).await
    }

    pub(crate) async fn start_for_endpoint(
        &self,
        gossip: &Gossip,
        endpoint: &Endpoint,
    ) -> Result<(), String> {
        self.subscribe(gossip, Vec::new(), Some(endpoint)).await
    }

    pub(crate) async fn link(&self) -> Option<ContentLink> {
        self.running.lock().await.as_ref()?.link.clone()
    }

    async fn subscribe(
        &self,
        gossip: &Gossip,
        bootstrap: Vec<iroh::EndpointId>,
        endpoint: Option<&Endpoint>,
    ) -> Result<(), String> {
        let mut running = self.running.lock().await;
        if running.is_some() {
            return Err("content discovery is already started; stop it first".to_string());
        }
        let topic = gossip
            .subscribe(Self::topic_id(), bootstrap)
            .await
            .map_err(|e| format!("subscribe discovery topic: {e}"))?;
        let (sender, mut receiver) = topic.split();
        let table = self.table.clone();
        let (peers, mut incoming) = tokio::sync::mpsc::channel::<EndpointAddr>(64);
        let lookup = iroh::address_lookup::memory::MemoryLookup::new();
        let link = if let Some(ep) = endpoint {
            ep.address_lookup()
                .map_err(|e| e.to_string())?
                .add(lookup.clone());
            let port = ep
                .bound_sockets()
                .into_iter()
                .find(|s| s.is_ipv4())
                .map_or(0, |s| s.port());
            Some(ContentLink {
                local: (ep.id(), port),
                peers,
            })
        } else {
            None
        };
        let offers = Offers::default();
        let local = offers.clone();
        let tx = sender.clone();
        let task = tokio::spawn(async move {
            use futures::StreamExt;
            let mut recent =
                lru::LruCache::new(std::num::NonZeroUsize::new(128).expect("positive limit"));
            let mut refresh = tokio::time::interval(PROVIDER_TTL / 2);
            refresh.tick().await;
            let mut scheduled = false;
            refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let event = tokio::select! {
                    Some(addr) = incoming.recv() => {
                        let id = addr.id;
                        if let Some((old,_)) = recent.push(id, ()).filter(|(old, _)| *old != id) {
                            lookup.remove_endpoint_info(old);
                        }
                        if !addr.addrs.is_empty() {
                            lookup.set_endpoint_info(addr);
                        }
                        let _ = tx.join_peers(vec![id]).await;
                        continue;
                    }
                    item = receiver.next() => match item {
                        Some(Ok(e)) => Some(e),
                        _ => break,
                    },
                    _ = refresh.tick() => None,
                };
                let msg = match event {
                    Some(Event::Received(msg)) => msg,
                    Some(Event::NeighborUp(_)) => {
                        if !scheduled {
                            refresh.reset_after(Duration::from_millis(250));
                            scheduled = true;
                        }
                        continue;
                    }
                    None => {
                        scheduled = false;
                        table.lock().await.retain(|_, entries| {
                            entries.retain(|entry| entry.expires_at > Instant::now());
                            !entries.is_empty()
                        });
                        let snapshot = local.lock().await.clone();
                        if let Some((id, hashes)) = snapshot {
                            let allowed: Vec<_> = hashes
                                .into_iter()
                                .filter(crate::plugins::sharing::may_serve)
                                .collect();
                            let _ = send_offers(&tx, id, &allowed).await;
                        }
                        continue;
                    }
                    _ => continue,
                };
                match postcard::from_bytes::<Announce>(&msg.content) {
                    Ok(announce) => {
                        let mut table = table.lock().await;
                        for hash in announce.hashes {
                            if table.len() < 32768 || table.contains_key(&hash) {
                                insert_entry(&mut table, hash, announce.addr.id.into());
                            }
                        }
                    }
                    Err(e) => {
                        log::warn!("discovery: undecodable announce: {e}");
                    }
                }
            }
            log::info!("discovery: ingest loop ended");
        });
        *running = Some(RunningDiscovery {
            link,
            offers,
            sender: Some(sender),
            task: Some(task),
        });
        Ok(())
    }

    pub async fn stop(&self) {
        let mut running = self.running.lock().await;
        if let Some(session) = running.as_mut() {
            session.sender = None;
            // Retain the handle until joined: cancellation of this stop call
            // must not let a subsequent start overtake unfinished cleanup.
            if let Some(task) = session.task.as_mut() {
                task.abort();
                if let Err(e) = task.await {
                    if !e.is_cancelled() {
                        log::warn!("discovery: ingest task failed: {e}");
                    }
                }
                session.task = None;
            }
        }
        // The ingest task can no longer repopulate the old profile's cache.
        // Keep the lifecycle lock through this await so start cannot race it.
        self.table.lock().await.clear();
        *running = None;
    }

    /// Broadcast that `my_addr` holds `hashes` so other subscribers can fetch
    /// from us. No-op if [`start`](Self::start) has not run yet.
    pub async fn announce(&self, hashes: Vec<Hash>, my_addr: EndpointAddr) -> Result<(), String> {
        if hashes.is_empty() {
            return Ok(());
        }
        let guard = self.running.lock().await;
        let Some(session) = guard.as_ref() else {
            return Ok(());
        };
        let Some(sender) = session.sender.as_ref() else {
            return Ok(());
        };
        {
            let mut cache = session.offers.lock().await;
            let (_, known) = cache.get_or_insert_with(|| (my_addr.id, Default::default()));
            known.extend(hashes.iter().copied());
        }
        send_offers(sender, my_addr.id, &hashes).await
    }

    /// Convenience: announce a single hash using the node's current address.
    pub async fn announce_have(&self, hash: Hash, endpoint: &Endpoint) -> Result<(), String> {
        self.announce(vec![hash], endpoint.addr()).await
    }
}

/// Insert-or-refresh a provider entry for `hash` with a fresh TTL.
fn insert_entry(table: &mut HashMap<Hash, Vec<ProviderEntry>>, hash: Hash, addr: EndpointAddr) {
    let entries = table.entry(hash).or_default();
    let expires_at = Instant::now() + PROVIDER_TTL;
    if let Some(existing) = entries.iter_mut().find(|e| e.addr.id == addr.id) {
        existing.addr = addr;
        existing.expires_at = expires_at;
    } else {
        entries.retain(|entry| entry.expires_at > Instant::now());
        if entries.len() < 16 {
            entries.push(ProviderEntry { addr, expires_at });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_hash(b: u8) -> Hash {
        Hash::from_bytes([b; 32])
    }

    fn test_addr() -> EndpointAddr {
        // A bare EndpointAddr (id only) is enough for table bookkeeping tests;
        // dialing is exercised in the e2e transfer tests.
        let secret = iroh::SecretKey::from_bytes(&[7u8; 32]);
        EndpointAddr::from(secret.public())
    }

    #[tokio::test]
    async fn seed_then_find_returns_provider() {
        let d = ContentDiscovery::new();
        let h = test_hash(1);
        d.seed(h, test_addr()).await;
        let found = d.find_providers(h).await;
        assert_eq!(found.len(), 1, "seeded provider must be discoverable");
    }

    #[tokio::test]
    async fn find_unknown_hash_is_empty() {
        let d = ContentDiscovery::new();
        assert!(d.find_providers(test_hash(2)).await.is_empty());
    }

    #[tokio::test]
    async fn seeding_same_provider_twice_dedupes() {
        let d = ContentDiscovery::new();
        let h = test_hash(3);
        d.seed(h, test_addr()).await;
        d.seed(h, test_addr()).await;
        assert_eq!(
            d.find_providers(h).await.len(),
            1,
            "same endpoint id must not create duplicate entries"
        );
    }

    #[tokio::test]
    async fn stop_joins_ingest_and_clears_shared_provider_cache() {
        let d = ContentDiscovery::new();
        let clone = d.clone();
        let hash = test_hash(4);
        d.seed(hash, test_addr()).await;
        let (dropped, mut received) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            // Dropping the receiver's sender proves the future was destroyed,
            // rather than merely having cancellation requested.
            let _dropped = dropped;
            std::future::pending::<()>().await;
        });
        *d.running.lock().await = Some(RunningDiscovery {
            link: None,
            offers: Default::default(),
            sender: None,
            task: Some(task),
        });

        clone.stop().await;

        assert!(matches!(
            received.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        ));
        assert!(d.running.lock().await.is_none());
        assert!(d.find_providers(hash).await.is_empty());
        d.stop().await;
    }

    #[tokio::test]
    async fn cancelled_stop_before_join_retains_ingest_handle() {
        let d = ContentDiscovery::new();
        let task = tokio::spawn(std::future::pending::<()>());
        *d.running.lock().await = Some(RunningDiscovery {
            link: None,
            offers: Default::default(),
            sender: None,
            task: Some(task),
        });
        {
            // No scheduler yield has occurred on this current-thread runtime,
            // so cancellation is requested but the spawned task is not joined.
            let mut stop = Box::pin(d.stop());
            assert!(futures::poll!(&mut stop).is_pending());
        }
        {
            let running = d.running.lock().await;
            let session = running.as_ref().expect("cleanup remains pending");
            assert!(session.task.is_some(), "unjoined task must remain owned");
        }

        d.stop().await;

        assert!(d.running.lock().await.is_none());
    }

    #[tokio::test]
    async fn cancelled_stop_after_join_can_resume_cache_cleanup() {
        let d = ContentDiscovery::new();
        let hash = test_hash(5);
        d.seed(hash, test_addr()).await;
        let task = tokio::spawn(async {});
        tokio::time::timeout(Duration::from_secs(1), async {
            while !task.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("fixture task must finish");
        *d.running.lock().await = Some(RunningDiscovery {
            link: None,
            offers: Default::default(),
            sender: None,
            task: Some(task),
        });
        let table = d.table.lock().await;
        {
            let mut stop = Box::pin(d.stop());
            assert!(futures::poll!(&mut stop).is_pending());
        }
        {
            let running = d.running.lock().await;
            let session = running.as_ref().expect("cleanup remains pending");
            assert!(
                session.task.is_none(),
                "joined task must not be polled again"
            );
        }
        drop(table);

        d.stop().await;

        assert!(d.running.lock().await.is_none());
        assert!(d.find_providers(hash).await.is_empty());
    }

    #[tokio::test]
    async fn stop_clears_seeded_cache_without_gossip_start() {
        let d = ContentDiscovery::new();
        let hash = test_hash(6);
        d.seed(hash, test_addr()).await;
        d.stop().await;
        assert!(d.find_providers(hash).await.is_empty());
    }

    #[tokio::test]
    async fn gossip_ingest_requires_stop_before_restart() {
        let directory = tempfile::TempDir::new().expect("temporary content store");
        let node = crate::content_store::node::ContentNode::new(directory.path());
        node.start(None).await.expect("start content node");
        let gossip = node.gossip().await.expect("gossip available");
        let d = ContentDiscovery::new();

        d.start(&gossip, vec![]).await.expect("start discovery");
        assert!(d.clone().start(&gossip, vec![]).await.is_err());
        d.seed(test_hash(7), test_addr()).await;
        d.stop().await;
        assert!(d.find_providers(test_hash(7)).await.is_empty());
        d.start(&gossip, vec![]).await.expect("restart discovery");
        d.stop().await;

        node.shutdown().await.expect("stop content node");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn late_catalog_peer_discovers_and_fetches_public_bytes() {
        check_late_peer(false).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "contacts the configured network and offers a synthetic lesson"]
    async fn configured_relay_discovers_content_without_peer_hints() {
        check_late_peer(true).await;
    }

    async fn check_late_peer(live: bool) {
        use crate::content_store::{content, fetch, node::ContentNode};
        use crate::p2p::{discovery::relay_peer_ids, network};

        let dir = tempfile::tempdir().unwrap();
        let a = ContentNode::new(&dir.path().join("author"));
        let b = ContentNode::new(&dir.path().join("learner"));
        let da = ContentDiscovery::new();
        let db = ContentDiscovery::new();
        for (node, discovery) in [(&a, &da), (&b, &db)] {
            if live {
                node.start(None).await.unwrap();
            } else {
                node.start_on_loopback_for_test().await.unwrap();
            }
            discovery
                .start_for_endpoint(
                    &node.gossip().await.unwrap(),
                    &node.endpoint().await.unwrap(),
                )
                .await
                .unwrap();
        }
        let payload = format!("Synthetic lesson {}", uuid::Uuid::new_v4());
        let bytes = payload.as_bytes();
        let added = content::add_bytes_unencrypted(&a, bytes).await.unwrap();
        let hash = content::parse_hash(&added.hash).unwrap();
        da.announce_have(hash, &a.endpoint().await.unwrap())
            .await
            .unwrap();
        assert!(!content::has(&b, &added.hash).await.unwrap());

        let start = || async {
            let (tx, mut events) = tokio::sync::mpsc::channel(64);
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            let key = libp2p::identity::Keypair::generate_ed25519();
            if live {
                network::start_node_with_db(key, tx, vec![], None, false, None)
                    .await
                    .unwrap()
            } else {
                network::start_loopback_node_with_db(key, tx, None)
                    .await
                    .unwrap()
            }
        };
        let mut publisher = start().await;
        publisher.enable_content(da.link().await.unwrap()).await;
        let mut learner = start().await;
        learner.enable_content(db.link().await.unwrap()).await;
        let timeout = Duration::from_secs(if live { 150 } else { 20 });
        let providers = tokio::time::timeout(timeout, async {
            if live {
                let relays = relay_peer_ids();
                assert!(!relays.is_empty());
                for peer in [&publisher, &learner] {
                    loop {
                        let connected = peer.connected_peers().await.unwrap();
                        if relays.iter().any(|id| connected.contains(&id.to_string())) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
            } else {
                let addr = loop {
                    if let Some(addr) = publisher
                        .status()
                        .await
                        .unwrap()
                        .listening_addresses
                        .first()
                    {
                        break addr.parse().unwrap();
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                };
                learner
                    .connect_peer(*publisher.peer_id(), vec![addr])
                    .await
                    .unwrap();
            }
            loop {
                let peers = db.find_providers(hash).await;
                if !peers.is_empty() {
                    break peers;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("only the catalog connection should be needed");
        fetch::fetch_from_any(&b, &providers, hash, bytes.len())
            .await
            .unwrap();
        assert_eq!(content::get_bytes(&b, &added.hash).await.unwrap(), bytes);
        publisher.shutdown().await;
        learner.shutdown().await;
        da.stop().await;
        db.stop().await;
        a.shutdown().await.unwrap();
        b.shutdown().await.unwrap();
    }
}
