//! Embedded iroh node lifecycle.
//!
//! Manages the iroh QUIC endpoint, blob store, and protocol router.
//! The node starts at app launch and provides content-addressed storage
//! via BLAKE3 hashing. Content is persisted to disk via `FsStore`.
//!
//! The router also registers gossip and MoQ (Media over QUIC) ALPNs
//! so the same QUIC endpoint can be shared with live tutoring.
//!
//! Architecture:
//!   Endpoint (QUIC + relay) → BlobsProtocol (iroh-blobs)
//!                            → Gossip (iroh-gossip, for room peer discovery)
//!                            → MoQ (iroh-moq, for media streaming)
//!                            → Sentinel companion (paired phone)
//!                            → Router (accept loop)
//!                                    ↕
//!                              FsStore (redb on disk)

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::QuicTransportConfig;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, SecretKey};
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::BlobsProtocol;
use iroh_gossip::Gossip;
use live::Live;
use thiserror::Error;
use tokio::sync::Mutex;
use zeroize::Zeroize;

/// Name of the file where the node's Ed25519 secret key is persisted.
const SECRET_KEY_FILE: &str = "node_secret.key";

#[derive(Error, Debug)]
pub enum NodeError {
    #[error("failed to create blob store: {0}")]
    StoreInit(String),
    #[error("failed to bind endpoint: {0}")]
    EndpointBind(String),
    #[error("node is not running")]
    NotRunning,
    #[error("node is already running")]
    AlreadyRunning,
    #[error("shutdown failed: {0}")]
    Shutdown(String),
    #[error("key persistence failed: {0}")]
    KeyPersistence(String),
}

/// Handle to the running iroh node.
///
/// Wraps the router (which owns the endpoint), the blob store,
/// and the gossip + live instances needed for tutoring.
struct RunningNode {
    router: Router,
    store: FsStore,
    gossip: Gossip,
    live: Live,
    closing: bool,
    store_shutdown: ShutdownStatus,
    /// Test seam: make every retried store close fail.
    #[cfg(test)]
    fail_close_retry: bool,
}

type ShutdownStatus = Arc<std::sync::Mutex<Option<Result<(), String>>>>;

/// Blob-protocol events that ask `gate` about every get request, refusing a
/// request for any hash it turns down. Nothing else is intercepted.
fn serve_events(gate: ServeGate) -> iroh_blobs::provider::events::EventSender {
    use iroh_blobs::provider::events::{
        AbortReason, EventMask, EventSender, ProviderMessage, RequestMode,
    };
    let mask = EventMask {
        get: RequestMode::Intercept,
        get_many: RequestMode::Intercept,
        ..EventMask::DEFAULT
    };
    let (events, mut rx) = EventSender::channel(32, mask);
    tokio::spawn(async move {
        let decide = |allowed: bool| {
            if allowed {
                Ok(())
            } else {
                Err(AbortReason::Permission)
            }
        };
        while let Some(message) = rx.recv().await {
            match message {
                ProviderMessage::GetRequestReceived(msg) => {
                    let allowed = gate(&msg.request.hash);
                    msg.tx.send(decide(allowed)).await.ok();
                }
                ProviderMessage::GetManyRequestReceived(msg) => {
                    let allowed = msg.request.hashes.iter().all(|hash| gate(hash));
                    msg.tx.send(decide(allowed)).await.ok();
                }
                _ => {}
            }
        }
    });
    events
}

#[derive(Debug)]
struct TrackedBlobsProtocol {
    blobs: BlobsProtocol,
    shutdown_status: ShutdownStatus,
}

impl ProtocolHandler for TrackedBlobsProtocol {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        self.blobs.accept(connection).await
    }

    async fn shutdown(&self) {
        // The stock handler logs and discards this result. Keep evidence of
        // the store shutdown requested by the router so the node can tell a
        // confirmed close from one that has to be retried.
        let result = store_close_result(self.blobs.store().shutdown().await);
        *self
            .shutdown_status
            .lock()
            .expect("shutdown status poisoned") = Some(result);
    }
}

/// Interpret the blob store's reply to a shutdown request.
///
/// The store's metadata actor drops its redb database before acknowledging a
/// shutdown, and drops it on every other exit path too. A request that can no
/// longer reach the store's actors therefore proves the database is closed,
/// just as an acknowledgement does. Any other failure leaves the close
/// unconfirmed.
fn store_close_result(result: irpc::Result<()>) -> Result<(), String> {
    match result {
        Ok(())
        | Err(irpc::Error::Send {
            source: irpc::channel::SendError::ReceiverClosed { .. },
            ..
        })
        | Err(irpc::Error::OneshotRecv {
            source: irpc::channel::oneshot::RecvError::SenderClosed { .. },
            ..
        }) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// The embedded iroh content node.
///
/// Manages the lifecycle of the iroh QUIC endpoint and blob store.
/// Thread-safe via `Arc<Mutex<>>` — intended to be stored in `AppState`
/// as a per-device singleton. The blob-store directory is swappable
/// (see [`Self::set_data_dir`]) so the same node instance can be
/// repointed at a new directory when the active user profile changes.
pub struct ContentNode {
    inner: Arc<Mutex<Option<RunningNode>>>,
    data_dir: Arc<Mutex<PathBuf>>,
    /// AES-256-GCM key for transparent content encryption.
    /// Set after vault unlock via `set_content_key()`.
    content_key: Arc<Mutex<Option<[u8; 32]>>>,
    /// Paired-phone protocol state; its handler is on the router.
    companion: crate::sentinel::companion::transport::CompanionHub,
    /// Decides, per requested hash, whether this node serves a blob to a
    /// peer. Set before [`Self::start`]; read when the blobs protocol is
    /// built.
    serve_gate: Arc<std::sync::Mutex<ServeGate>>,
}

/// Whether to serve the blob with this hash to a peer that asks for it.
pub type ServeGate = Arc<dyn Fn(&iroh_blobs::Hash) -> bool + Send + Sync>;

impl ContentNode {
    /// Create a new content node that will store data in `data_dir`.
    ///
    /// Does NOT start the node — call `start()` to begin.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            data_dir: Arc::new(Mutex::new(data_dir.to_path_buf())),
            content_key: Arc::new(Mutex::new(None)),
            companion: Default::default(),
            serve_gate: Arc::new(std::sync::Mutex::new(Arc::new(
                crate::plugins::sharing::may_serve,
            ))),
        }
    }

    /// Replace the per-hash serving decision. Takes effect at the next
    /// [`Self::start`]. The default is [`crate::plugins::sharing::may_serve`].
    pub fn set_serve_gate(&self, gate: ServeGate) {
        *self.serve_gate.lock().unwrap_or_else(|e| e.into_inner()) = gate;
    }

    /// Both ends of the Sentinel companion protocol (paired phone).
    pub fn companion(&self) -> crate::sentinel::companion::transport::CompanionHub {
        self.companion.clone()
    }

    /// Replace the blob-store directory for the next `start()`.
    ///
    /// MUST be called while the node is not running (i.e. after
    /// `shutdown()`). Used to reroute the singleton ContentNode at a
    /// freshly-unlocked profile's blob directory. A close that failed at lock
    /// time is retried first, and the directory changes only once it succeeds.
    pub async fn set_data_dir(&self, new_dir: PathBuf) -> Result<(), NodeError> {
        let mut inner = self.inner.lock().await;
        Self::finish_pending_close(&mut inner).await?;
        *self.data_dir.lock().await = new_dir;
        Ok(())
    }

    /// Refuse to replace a live node, but retry a close that failed or went
    /// unconfirmed earlier. Only a confirmed close frees the slot.
    async fn finish_pending_close(inner: &mut Option<RunningNode>) -> Result<(), NodeError> {
        match inner.as_mut() {
            None => Ok(()),
            Some(node) if !node.closing => Err(NodeError::AlreadyRunning),
            Some(node) => {
                Self::close(node).await?;
                *inner = None;
                log::info!("iroh node shut down after retrying cleanup");
                Ok(())
            }
        }
    }

    /// Clear the in-memory content key (called when the active profile
    /// is locked). Subsequent encrypt calls will fail until a new key
    /// is supplied via [`Self::set_content_key`].
    pub async fn clear_content_key(&self) {
        self.content_key.lock().await.zeroize();
    }

    /// Set the content encryption key (derived from vault password).
    pub async fn set_content_key(&self, key: [u8; 32]) {
        *self.content_key.lock().await = Some(key);
    }

    /// Get the content encryption key, if set.
    pub async fn content_key(&self) -> Option<[u8; 32]> {
        *self.content_key.lock().await
    }

    /// Start the iroh node.
    ///
    /// Creates the FsStore, binds the QUIC endpoint with a persistent
    /// identity key, registers the blobs protocol, and starts the
    /// accept loop.
    ///
    /// If `node_enc_key` is provided, the node's Ed25519 secret key is
    /// persisted encrypted at rest using AES-256-GCM. Without one the node
    /// runs under an ephemeral identity that is never written to disk.
    pub async fn start(&self, node_enc_key: Option<&[u8; 32]>) -> Result<(), NodeError> {
        // Create QUIC endpoint with persistent identity.
        // iroh 1.0 requires a preset on `builder`; `presets::N0` preserves the
        // prior default (n0 relays + DNS discovery).
        let builder = Endpoint::builder(iroh::endpoint::presets::N0);
        // iOS: the default `DnsResolver` reads the system DNS configuration via
        // CoreFoundation, which returns NULL and panics on iOS / the simulator
        // (same class of bug as the `if-watch` SCDynamicStore patch). Use an
        // explicit public nameserver there instead; desktop keeps system DNS.
        //
        // Android reads system DNS through `ndk_context`; rather than override
        // the resolver here (which iroh's internal `DnsResolver::new()` calls in
        // net_report / the relay actor would bypass anyway), `JNI_OnLoad` in
        // lib.rs initializes `ndk_context` up front so the real system read
        // works everywhere. So Android keeps system DNS like desktop.
        #[cfg(target_os = "ios")]
        let builder = builder.dns_resolver(iroh::dns::DnsResolver::with_nameserver(
            ([1, 1, 1, 1], 53).into(),
        ));
        self.start_with_builder(node_enc_key, builder).await
    }

    pub async fn start_on_loopback_for_test(&self) -> Result<(), NodeError> {
        let builder = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .expect("valid loopback address");
        self.start_with_builder(None, builder).await
    }

    async fn start_with_builder(
        &self,
        node_enc_key: Option<&[u8; 32]>,
        builder: iroh::endpoint::Builder,
    ) -> Result<(), NodeError> {
        let mut inner = self.inner.lock().await;
        Self::finish_pending_close(&mut inner).await?;

        let data_dir = self.data_dir.lock().await.clone();
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| NodeError::KeyPersistence(format!("create node directory: {e}")))?;
        // Validate the key before opening a store actor that would otherwise
        // survive a key error. Profile startup runs as an owned operation.
        let secret_key = load_or_generate_secret_key(&data_dir, node_enc_key)?;

        // QUIC transport: aggressive timeouts for real-time media.
        // keep_alive=2s ensures the connection stays active during audio DTX gaps.
        // idle_timeout=10s forces fast teardown of zombie connections — critical
        // because a 120s timeout causes the mobile's MoQ publisher to deadlock on
        // socket backpressure, preventing it from serving new subscriptions.
        let transport_config = QuicTransportConfig::builder()
            .keep_alive_interval(Duration::from_secs(2))
            .max_idle_timeout(Some(
                Duration::from_secs(10)
                    .try_into()
                    .expect("10s fits IdleTimeout"),
            ))
            .build();

        crate::diag::log("node.start: Endpoint::bind()...");
        let endpoint = builder
            .secret_key(secret_key)
            .transport_config(transport_config)
            .bind()
            .await
            .map_err(|e| NodeError::EndpointBind(e.to_string()))?;

        let node_id = endpoint.id();
        crate::diag::log(&format!(
            "node.start: endpoint bound, node_id={}",
            &node_id.to_string()[..12]
        ));
        log::info!("iroh endpoint bound, node ID: {node_id}");

        // Binding can fail too. Open the store only once the key and endpoint
        // are ready, and close the endpoint if loading the store fails.
        let store = match FsStore::load(&data_dir).await {
            Ok(store) => store,
            Err(error) => {
                endpoint.close().await;
                return Err(NodeError::StoreInit(error.to_string()));
            }
        };

        // Register protocols on the shared router.
        // All platforms: blobs + gossip (room peer discovery) + MoQ (media streaming)
        // Desktop: full video + audio via the live crate with ffmpeg
        // Mobile: audio-only via the live crate without ffmpeg (pure Opus codec)
        let store_shutdown = Arc::new(std::sync::Mutex::new(None));
        let blobs = TrackedBlobsProtocol {
            blobs: BlobsProtocol::new(
                &store,
                Some(serve_events(
                    self.serve_gate
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone(),
                )),
            ),
            shutdown_status: store_shutdown.clone(),
        };
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let live = Live::new(endpoint.clone());

        crate::diag::log("node.start: Router::builder().spawn()...");
        let router = Router::builder(endpoint)
            .accept(iroh_blobs::ALPN, blobs)
            .accept(iroh_gossip::ALPN, gossip.clone())
            .accept(live::ALPN, live.protocol_handler())
            .accept(
                crate::sentinel::companion::alpn(),
                self.companion.protocol(),
            )
            .spawn();
        crate::diag::log("node.start: router spawned OK");

        log::info!("iroh router started, accepting blobs + gossip + moq + companion connections");

        *inner = Some(RunningNode {
            router,
            store,
            gossip,
            live,
            closing: false,
            store_shutdown,
            #[cfg(test)]
            fail_close_retry: false,
        });
        Ok(())
    }

    /// Shut down the iroh node gracefully.
    ///
    /// Stops the accept loop, closes connections, terminates the blob
    /// store actor, and releases the redb file lock so a subsequent
    /// `start()` on the same data directory within this process
    /// (e.g. after a profile switch) succeeds.
    ///
    /// The router's blobs handler requests store shutdown and records its
    /// result. Failed or unconfirmed cleanup retains the handles, refuses
    /// content operations, and prevents restart or directory changes. The
    /// next call here, `set_data_dir`, or `start` retries the close, and only
    /// a confirmed close lets it continue.
    pub async fn shutdown(&self) -> Result<(), NodeError> {
        let mut inner = self.inner.lock().await;
        let node = inner.as_mut().ok_or(NodeError::NotRunning)?;

        crate::diag::log("node.shutdown: router.shutdown()...");
        log::info!("shutting down iroh node...");
        Self::close(node).await?;
        *inner = None;

        crate::diag::log("node.shutdown: complete");
        log::info!("iroh node shut down");
        Ok(())
    }

    async fn close(node: &mut RunningNode) -> Result<(), NodeError> {
        let retry = node.closing;
        node.closing = true;

        // Idempotent: a router that has already shut down returns Ok without
        // running its protocol handlers a second time.
        node.router
            .shutdown()
            .await
            .map_err(|e| NodeError::Shutdown(e.to_string()))?;

        let recorded = node
            .store_shutdown
            .lock()
            .expect("shutdown status poisoned")
            .clone();
        let result = match recorded {
            Some(Ok(())) => Ok(()),
            // The router's handler asks the store to stop only once, so a
            // retry sends the request itself rather than repeating the
            // recorded failure.
            _ if retry => {
                #[cfg(test)]
                let result = if node.fail_close_retry {
                    Err("store close retry fixture".to_string())
                } else {
                    store_close_result(node.store.shutdown().await)
                };
                #[cfg(not(test))]
                let result = store_close_result(node.store.shutdown().await);
                *node
                    .store_shutdown
                    .lock()
                    .expect("shutdown status poisoned") = Some(result.clone());
                result
            }
            Some(Err(error)) => Err(error),
            None => Err("store shutdown was not confirmed".to_string()),
        };
        result.map_err(NodeError::Shutdown)
    }

    /// Check if the node is currently running.
    pub async fn is_running(&self) -> bool {
        let inner = self.inner.lock().await;
        inner.as_ref().is_some_and(|node| !node.closing)
    }

    /// Get the node's public key (peer ID) as a hex string.
    ///
    /// Returns `None` if the node is not running.
    pub async fn node_id(&self) -> Option<String> {
        let inner = self.inner.lock().await;
        inner
            .as_ref()
            .filter(|n| !n.closing)
            .map(|n| n.router.endpoint().id().to_string())
    }

    /// Get this node's dialable address (endpoint id + relay + direct addrs).
    ///
    /// Used to hand a peer a `BlobTicket`/provider address so it can fetch our
    /// content over iroh. Returns `None` if the node is not running.
    pub async fn endpoint_addr(&self) -> Option<iroh::EndpointAddr> {
        let inner = self.inner.lock().await;
        inner
            .as_ref()
            .filter(|n| !n.closing)
            .map(|n| n.router.endpoint().addr())
    }

    /// Get a clone of the running Endpoint for use by other protocols.
    ///
    /// Returns `None` if the node is not running.
    pub async fn endpoint(&self) -> Option<Endpoint> {
        let inner = self.inner.lock().await;
        inner
            .as_ref()
            .filter(|n| !n.closing)
            .map(|n| n.router.endpoint().clone())
    }

    /// Get a clone of the Gossip instance for tutoring room peer discovery.
    ///
    /// Returns `None` if the node is not running.
    /// Get a clone of the Gossip instance for room peer discovery.
    ///
    /// Returns `None` if the node is not running.
    pub async fn gossip(&self) -> Option<Gossip> {
        let inner = self.inner.lock().await;
        inner
            .as_ref()
            .filter(|n| !n.closing)
            .map(|n| n.gossip.clone())
    }

    /// Get a clone of the Live instance for MoQ media streaming.
    ///
    /// Returns `None` if the node is not running.
    /// Desktop: full video + audio; Mobile: audio-only (no ffmpeg).
    pub async fn live(&self) -> Option<Live> {
        let inner = self.inner.lock().await;
        inner
            .as_ref()
            .filter(|n| !n.closing)
            .map(|n| n.live.clone())
    }

    /// Access the blob store for content operations.
    ///
    /// The returned guard holds the mutex — drop it promptly.
    /// For content operations, prefer using the methods in `content.rs`
    /// which handle locking internally.
    pub(crate) async fn store(
        &self,
    ) -> Result<impl std::ops::Deref<Target = FsStore> + '_, NodeError> {
        let guard = self.inner.lock().await;
        if guard.as_ref().is_none_or(|node| node.closing) {
            return Err(NodeError::NotRunning);
        }
        Ok(StoreGuard(guard))
    }
}

/// RAII guard that provides access to the FsStore through the mutex.
struct StoreGuard<'a>(tokio::sync::MutexGuard<'a, Option<RunningNode>>);

impl std::ops::Deref for StoreGuard<'_> {
    type Target = FsStore;

    fn deref(&self) -> &Self::Target {
        // Safe: we only construct StoreGuard when inner.is_some()
        &self.0.as_ref().unwrap().store
    }
}

/// File format version bytes.
const KEY_VERSION_AES_GCM: u8 = 0x01;

/// Load the node's secret key from disk, or generate a new one.
///
/// The key is only ever persisted encrypted, as
/// `version(1) || nonce(12) || ciphertext(32 + 16 auth tag)`. Without an
/// encryption key the generated identity stays in memory and no file is
/// written, so a secret key never lands on disk in the clear.
///
/// A pre-encryption 32-byte plaintext key file is refused rather than read
/// or converted: it is unsupported data, and the operator decides whether to
/// keep or remove it.
fn load_or_generate_secret_key(
    data_dir: &Path,
    enc_key: Option<&[u8; 32]>,
) -> Result<SecretKey, NodeError> {
    let key_path = data_dir.join(SECRET_KEY_FILE);

    if key_path.exists() {
        let bytes = std::fs::read(&key_path)
            .map_err(|e| NodeError::KeyPersistence(format!("read key: {e}")))?;

        let key_bytes =
            if bytes.first() == Some(&KEY_VERSION_AES_GCM) && bytes.len() == 1 + 12 + 32 + 16 {
                // Encrypted format: version(1) || nonce(12) || ciphertext(48)
                let ek = enc_key.ok_or_else(|| {
                    NodeError::KeyPersistence(
                        "node key is encrypted but no decryption key provided".into(),
                    )
                })?;
                decrypt_node_key(&bytes[1..], ek)?
            } else {
                return Err(NodeError::KeyPersistence(format!(
                    "unsupported node key file: {} bytes; expected an encrypted key of {} bytes",
                    bytes.len(),
                    1 + 12 + 32 + 16
                )));
            };

        let key = SecretKey::from_bytes(&key_bytes);
        log::info!("loaded existing encrypted iroh node key");
        Ok(key)
    } else {
        // Generate 32 random bytes for the Ed25519 secret key.
        use rand::RngCore;
        let mut key_bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut key_bytes);
        let key = SecretKey::from_bytes(&key_bytes);

        // Persist only when the key can be encrypted. Without an encryption
        // key the identity stays in memory for this run.
        if let Some(ek) = enc_key {
            let encrypted = encrypt_node_key(&key_bytes, ek)?;
            std::fs::write(&key_path, &encrypted)
                .map_err(|e| NodeError::KeyPersistence(format!("write key: {e}")))?;
        } else {
            log::debug!("no node encryption key: using an ephemeral node identity");
        }

        log::info!(
            "generated new iroh node key, saved to {}",
            key_path.display()
        );
        Ok(key)
    }
}

/// Encrypt a 32-byte node key using AES-256-GCM.
/// Returns: `version(1) || nonce(12) || ciphertext(48)`
fn encrypt_node_key(key_bytes: &[u8; 32], enc_key: &[u8; 32]) -> Result<Vec<u8>, NodeError> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use rand::RngCore;

    let cipher = Aes256Gcm::new(enc_key.into());
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, key_bytes.as_ref())
        .map_err(|e| NodeError::KeyPersistence(format!("encrypt key: {e}")))?;

    let mut out = Vec::with_capacity(1 + 12 + ciphertext.len());
    out.push(KEY_VERSION_AES_GCM);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt a node key from `nonce(12) || ciphertext(48)`.
fn decrypt_node_key(data: &[u8], enc_key: &[u8; 32]) -> Result<[u8; 32], NodeError> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};

    if data.len() != 12 + 32 + 16 {
        return Err(NodeError::KeyPersistence(format!(
            "encrypted key has wrong length: {}",
            data.len()
        )));
    }

    let nonce = Nonce::from_slice(&data[..12]);
    let cipher = Aes256Gcm::new(enc_key.into());

    let plaintext = cipher
        .decrypt(nonce, &data[12..])
        .map_err(|_| NodeError::KeyPersistence("decryption failed (wrong password?)".into()))?;

    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(&plaintext);
    Ok(key_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn node_lifecycle() {
        let tmp = TempDir::new().expect("create temp dir");
        let node = ContentNode::new(tmp.path());

        // Not running initially
        assert!(!node.is_running().await);
        assert!(node.node_id().await.is_none());

        // Start
        node.start(None).await.expect("start failed");
        assert!(node.is_running().await);
        assert!(node.node_id().await.is_some());

        // Can't start twice
        assert!(matches!(
            node.start(None).await,
            Err(NodeError::AlreadyRunning)
        ));

        // Shutdown
        node.shutdown().await.expect("shutdown failed");
        assert!(!node.is_running().await);

        // Can't shutdown twice
        assert!(matches!(node.shutdown().await, Err(NodeError::NotRunning)));
    }

    #[tokio::test]
    async fn node_id_is_stable_across_restart() {
        let tmp = TempDir::new().expect("create temp dir");
        let node = ContentNode::new(tmp.path());
        let enc_key = [7u8; 32];

        // With an encryption key the secret key is persisted encrypted, so
        // the node ID is stable across restarts from the same directory.
        node.start(Some(&enc_key)).await.expect("start failed");
        let id1 = node.node_id().await.unwrap();
        node.shutdown().await.expect("shutdown failed");

        node.start(Some(&enc_key)).await.expect("restart failed");
        let id2 = node.node_id().await.unwrap();
        node.shutdown().await.expect("shutdown failed");

        assert_eq!(id1, id2, "node ID should be stable across restarts");
    }

    #[tokio::test]
    async fn invalid_key_does_not_open_a_blob_store() {
        let directory = TempDir::new().expect("temporary content directory");
        std::fs::write(directory.path().join(SECRET_KEY_FILE), b"invalid")
            .expect("write invalid key fixture");
        let node = ContentNode::new(directory.path());
        assert!(matches!(
            node.start(None).await,
            Err(NodeError::KeyPersistence(_))
        ));
        assert!(!node.is_running().await);
        assert!(!directory.path().join("blobs.db").exists());
    }

    /// Start a node, stop its router (which really closes the store), then
    /// record a failed close so the node looks stranded by a transient error.
    async fn node_with_failed_close(
        directory: &Path,
        fail_retry: bool,
    ) -> (ContentNode, ShutdownStatus) {
        let node = ContentNode::new(directory);
        node.start(None).await.expect("start node");
        let status = {
            let mut inner = node.inner.lock().await;
            let running = inner.as_mut().expect("running node");
            running
                .router
                .shutdown()
                .await
                .expect("shutdown fixture router");
            running.fail_close_retry = fail_retry;
            running.store_shutdown.clone()
        };
        assert!(matches!(*status.lock().expect("status"), Some(Ok(()))));
        *status.lock().expect("status") = Some(Err("store failure fixture".to_string()));
        assert!(matches!(node.shutdown().await, Err(NodeError::Shutdown(_))));
        assert!(!node.is_running().await);
        assert!(node.endpoint().await.is_none());
        assert!(node.store().await.is_err());
        assert!(node.inner.lock().await.is_some());
        (node, status)
    }

    #[tokio::test]
    async fn a_close_that_keeps_failing_refuses_reuse() {
        let directory = TempDir::new().expect("temporary content directory");
        let next_directory = TempDir::new().expect("next content directory");
        let (node, _status) = node_with_failed_close(directory.path(), true).await;

        assert!(matches!(node.shutdown().await, Err(NodeError::Shutdown(_))));
        assert!(matches!(
            node.start(None).await,
            Err(NodeError::Shutdown(_))
        ));
        assert!(matches!(
            node.set_data_dir(next_directory.path().to_path_buf()).await,
            Err(NodeError::Shutdown(_))
        ));
        assert!(!node.is_running().await);
        assert!(node.inner.lock().await.is_some());
    }

    #[tokio::test]
    async fn unlock_retries_a_failed_close_and_continues_once_confirmed() {
        let directory = TempDir::new().expect("temporary content directory");
        let next_directory = TempDir::new().expect("next content directory");
        let (node, status) = node_with_failed_close(directory.path(), false).await;

        node.set_data_dir(next_directory.path().to_path_buf())
            .await
            .expect("the retried close is confirmed");
        assert!(node.inner.lock().await.is_none());
        assert!(matches!(*status.lock().expect("status"), Some(Ok(()))));

        node.start(None).await.expect("start in the next directory");
        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn lock_retry_confirms_the_close_and_releases_the_store() {
        let directory = TempDir::new().expect("temporary content directory");
        let (node, _status) = node_with_failed_close(directory.path(), false).await;

        node.shutdown()
            .await
            .expect("the retried close is confirmed");
        assert!(matches!(node.shutdown().await, Err(NodeError::NotRunning)));
        // Reopening the same directory proves the store released its files.
        node.start(None)
            .await
            .expect("restart in the same directory");
        node.shutdown().await.expect("shutdown");
    }

    #[test]
    fn secret_key_persists_only_when_it_can_be_encrypted() {
        let tmp = TempDir::new().expect("create temp dir");
        let enc_key = [7u8; 32];

        let key1 = load_or_generate_secret_key(tmp.path(), Some(&enc_key)).expect("gen key");
        let key2 = load_or_generate_secret_key(tmp.path(), Some(&enc_key)).expect("load key");

        assert_eq!(
            key1.to_bytes(),
            key2.to_bytes(),
            "key should persist across loads"
        );
        assert!(tmp.path().join(SECRET_KEY_FILE).exists());
    }

    #[test]
    fn without_an_encryption_key_nothing_is_written_to_disk() {
        let tmp = TempDir::new().expect("create temp dir");

        let key1 = load_or_generate_secret_key(tmp.path(), None).expect("gen key");
        let key2 = load_or_generate_secret_key(tmp.path(), None).expect("gen key again");

        assert!(
            !tmp.path().join(SECRET_KEY_FILE).exists(),
            "a secret key must never be written in the clear"
        );
        assert_ne!(
            key1.to_bytes(),
            key2.to_bytes(),
            "each run gets its own ephemeral identity"
        );
    }

    #[test]
    fn secret_key_encrypted_roundtrip() {
        let tmp = TempDir::new().expect("create temp dir");
        let enc_key = [42u8; 32];

        // Generate with encryption
        let key1 = load_or_generate_secret_key(tmp.path(), Some(&enc_key)).expect("gen key");

        // File should be encrypted (61 bytes: 1 + 12 + 32 + 16)
        let file = std::fs::read(tmp.path().join(SECRET_KEY_FILE)).expect("read file");
        assert_eq!(file.len(), 61, "encrypted key file should be 61 bytes");
        assert_eq!(file[0], KEY_VERSION_AES_GCM);

        // Load with same key
        let key2 = load_or_generate_secret_key(tmp.path(), Some(&enc_key)).expect("load key");
        assert_eq!(key1.to_bytes(), key2.to_bytes());

        // Load with wrong key should fail
        let wrong_key = [99u8; 32];
        assert!(load_or_generate_secret_key(tmp.path(), Some(&wrong_key)).is_err());
    }

    #[test]
    fn plaintext_key_file_is_refused_and_left_untouched() {
        let tmp = TempDir::new().expect("create temp dir");
        let key_path = tmp.path().join(SECRET_KEY_FILE);
        std::fs::write(&key_path, [3u8; 32]).expect("write plaintext key");
        let enc_key = [42u8; 32];

        let error = load_or_generate_secret_key(tmp.path(), Some(&enc_key))
            .expect_err("a plaintext key file must be refused");

        assert!(
            format!("{error}").contains("unsupported node key file"),
            "{error}"
        );
        assert_eq!(
            std::fs::read(&key_path).expect("key file still readable"),
            [3u8; 32],
            "the refused file must be left as it was"
        );
    }
}
