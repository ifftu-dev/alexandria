//! Peer-to-peer blob fetch over iroh.
//!
//! This is the piece that turns the iroh store from a *local cache* into a
//! *P2P storage layer*: content the local node does not have is pulled from
//! another iroh endpoint over the BLAKE3 blobs protocol, then tagged so it is
//! retained and re-servable. The blob stays BLAKE3-addressed end to end — no
//! external origin involved.
//!
//! Two entry points, each with an `_unretained` sibling that skips the tag:
//!   - [`fetch_from_peer`] — fetch from one known provider ([`EndpointAddr`]).
//!     Used when we already know who holds the content: a PinBoard pinner, a
//!     `BlobTicket`, or a device in our own account.
//!   - [`fetch_from_any`] — try a list of candidate providers in order until
//!     one serves the blob. The list comes from discovery
//!     (`super::discovery`) or from PinBoard commitments.
//!
//! Every fetch takes a byte limit ([`peer_fetch_limit`]). A transfer that
//! crosses it stops, nothing from it is tagged, and the next provider is
//! tried.
//!
//! We connect directly and drive the fetch with `store.remote().fetch(..)`
//! rather than `iroh_blobs`' `Downloader`. The `Downloader` resolves providers
//! by `EndpointId` and needs the endpoint's address-lookup table primed with
//! each provider's addr; since discovery already hands us full
//! [`EndpointAddr`]s, a direct connect is simpler and lets us control fallback
//! order. Racing/among-provider range-splitting via `Downloader` is a possible
//! future optimization once discovery is a live address source.

use std::time::Duration;

use futures::StreamExt;
use iroh::{Endpoint, EndpointAddr};
use iroh_blobs::api::blobs::BlobStatus;
use iroh_blobs::api::remote::GetProgressItem;
use iroh_blobs::protocol::{ChunkRanges, ChunkRangesExt, GetRequest};
use iroh_blobs::store::fs::FsStore;
use iroh_blobs::{Hash, HashAndFormat};
use thiserror::Error;

use super::node::ContentNode;

/// How long a single connect+fetch attempt may run before giving up.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Error, Debug)]
pub enum FetchError {
    #[error("node not running")]
    NodeNotRunning,
    #[error("invalid hash: {0}")]
    InvalidHash(String),
    #[error("connect to provider failed: {0}")]
    Connect(String),
    #[error("blob fetch failed: {0}")]
    Fetch(String),
    #[error("fetch timed out")]
    Timeout,
    #[error("no provider served the blob (tried {tried})")]
    NoProvider { tried: usize },
    #[error("blob still missing locally after fetch: {0}")]
    MissingAfterFetch(String),
    #[error("blob is at least {size} bytes, exceeding the {max_bytes}-byte limit")]
    TooLarge { size: u64, max_bytes: usize },
}

/// The byte limit for a peer fetch whose size nothing states: the ceiling an
/// imported course package is held to (1 GiB).
pub const UNSTATED_SIZE_MAX_BYTES: usize = crate::packages::LIMITS.max_uncompressed_bytes as usize;

/// The byte limit for one peer fetch: the size the course states for the
/// content, or [`UNSTATED_SIZE_MAX_BYTES`] when it states none.
pub fn peer_fetch_limit(stated_size: Option<u64>) -> usize {
    match stated_size {
        Some(size) => usize::try_from(size).unwrap_or(usize::MAX),
        None => UNSTATED_SIZE_MAX_BYTES,
    }
}

/// Fetch at most `max_bytes` of a blob from a single known provider, then tag
/// it locally.
///
/// On success the blob is present in the local `FsStore` under a named tag
/// (the hex hash), exactly as if it had been added locally — so it survives
/// restart, counts toward the store, and can be served to other peers. A blob
/// over the limit stops the transfer with [`FetchError::TooLarge`] and is not
/// tagged, so nothing from the stopped fetch is retained.
pub async fn fetch_from_peer(
    node: &ContentNode,
    provider: EndpointAddr,
    hash: Hash,
    max_bytes: usize,
) -> Result<(), FetchError> {
    let store = fetch_bounded(node, provider, hash, max_bytes).await?;
    tag_retained(&store, hash).await
}

/// Fetch at most `max_bytes` from one provider without creating a retention
/// tag. Used for preview and import flows where retrieval must not become an
/// implicit pin.
pub async fn fetch_from_peer_unretained(
    node: &ContentNode,
    provider: EndpointAddr,
    hash: Hash,
    max_bytes: usize,
) -> Result<(), FetchError> {
    fetch_bounded(node, provider, hash, max_bytes)
        .await
        .map(|_| ())
}

/// Try each candidate provider in order until one serves the blob within
/// `max_bytes`, and tag it locally (see [`fetch_from_peer`]).
///
/// Returns `Ok(EndpointAddr)` of the provider that succeeded. Errors from
/// individual providers are logged and swallowed; only if *every* candidate
/// fails do we return [`FetchError::NoProvider`].
pub async fn fetch_from_any(
    node: &ContentNode,
    providers: &[EndpointAddr],
    hash: Hash,
    max_bytes: usize,
) -> Result<EndpointAddr, FetchError> {
    try_providers(providers, hash, |provider| {
        fetch_from_peer(node, provider, hash, max_bytes)
    })
    .await
}

/// Try candidate providers without retaining the fetched blob, stopping each
/// attempt once `max_bytes` is crossed.
pub async fn fetch_from_any_unretained(
    node: &ContentNode,
    providers: &[EndpointAddr],
    hash: Hash,
    max_bytes: usize,
) -> Result<EndpointAddr, FetchError> {
    try_providers(providers, hash, |provider| {
        fetch_from_peer_unretained(node, provider, hash, max_bytes)
    })
    .await
}

async fn try_providers<F, Fut>(
    providers: &[EndpointAddr],
    hash: Hash,
    mut attempt: F,
) -> Result<EndpointAddr, FetchError>
where
    F: FnMut(EndpointAddr) -> Fut,
    Fut: std::future::Future<Output = Result<(), FetchError>>,
{
    if providers.is_empty() {
        return Err(FetchError::NoProvider { tried: 0 });
    }
    for provider in providers {
        match attempt(provider.clone()).await {
            Ok(()) => return Ok(provider.clone()),
            Err(FetchError::TooLarge { max_bytes, .. }) => {
                log::debug!(
                    "p2p fetch of {} stopped at the {max_bytes}-byte limit",
                    hash.to_hex()
                );
            }
            Err(e) => {
                log::warn!(
                    "p2p fetch of {} from {} failed: {e}",
                    hash.to_hex(),
                    provider.id.fmt_short()
                );
            }
        }
    }
    Err(FetchError::NoProvider {
        tried: providers.len(),
    })
}

/// Fetch at most `max_bytes` of `hash` from `provider` into the local store
/// without tagging it, and confirm the whole blob landed within the limit.
async fn fetch_bounded(
    node: &ContentNode,
    provider: EndpointAddr,
    hash: Hash,
    max_bytes: usize,
) -> Result<FsStore, FetchError> {
    let endpoint = node.endpoint().await.ok_or(FetchError::NodeNotRunning)?;
    // Clone the store handle out of the guard so we do not hold the node mutex
    // across the (potentially long) network fetch. `FsStore` is a cheap actor
    // handle.
    let store: FsStore = node
        .store()
        .await
        .map_err(|_| FetchError::NodeNotRunning)?
        .clone();

    if let BlobStatus::Complete { size } = status(&store, hash).await? {
        return within_limit(size, max_bytes).map(|()| store);
    }

    fetch_into(&endpoint, &store, provider, hash, max_bytes).await?;

    match status(&store, hash).await? {
        BlobStatus::Complete { size } => within_limit(size, max_bytes).map(|()| store),
        _ => Err(FetchError::MissingAfterFetch(hash.to_hex().to_string())),
    }
}

/// Core connect + fetch, bounded by [`FETCH_TIMEOUT`] and `max_bytes`. Does
/// not tag.
///
/// The blob's verified size is learned first, from its last block, so a blob
/// over the limit is refused before any of its other content is requested.
/// What that first request stores is at most one block, untagged.
async fn fetch_into(
    endpoint: &Endpoint,
    store: &FsStore,
    provider: EndpointAddr,
    hash: Hash,
    max_bytes: usize,
) -> Result<(), FetchError> {
    let fut = async {
        let conn = endpoint
            .connect(provider, iroh_blobs::ALPN)
            .await
            .map_err(|e| FetchError::Connect(e.to_string()))?;

        if validated_size(store, hash).await?.is_none() {
            let size_proof = GetRequest::blob_ranges(hash, ChunkRanges::last_chunk());
            drive(
                store
                    .remote()
                    .execute_get(conn.clone(), size_proof)
                    .stream(),
                None,
            )
            .await?;
        }
        let size = validated_size(store, hash)
            .await?
            .ok_or_else(|| FetchError::Fetch("provider did not prove the blob size".into()))?;
        within_limit(size, max_bytes)?;

        // `Remote::fetch` takes the locally-available ranges into account and
        // downloads only what is missing, writing into the store. The progress
        // limit is a second stop in case a transfer runs past the proven size.
        drive(store.remote().fetch(conn, hash).stream(), Some(max_bytes)).await
    };
    match tokio::time::timeout(FETCH_TIMEOUT, fut).await {
        Ok(res) => res,
        Err(_) => Err(FetchError::Timeout),
    }
}

/// Run one transfer to completion, stopping it once more than `max_bytes`
/// have arrived. Dropping the stream cancels the transfer.
async fn drive(
    stream: impl futures::Stream<Item = GetProgressItem>,
    max_bytes: Option<usize>,
) -> Result<(), FetchError> {
    tokio::pin!(stream);
    while let Some(item) = stream.next().await {
        match item {
            GetProgressItem::Progress(size) => {
                if let Some(max_bytes) = max_bytes {
                    within_limit(size, max_bytes)?;
                }
            }
            GetProgressItem::Done(_) => return Ok(()),
            GetProgressItem::Error(error) => {
                return Err(FetchError::Fetch(error.to_string()));
            }
        }
    }
    Err(FetchError::Fetch(
        "provider closed the transfer without a result".to_string(),
    ))
}

fn within_limit(size: u64, max_bytes: usize) -> Result<(), FetchError> {
    if size > max_bytes as u64 {
        return Err(FetchError::TooLarge { size, max_bytes });
    }
    Ok(())
}

async fn status(store: &FsStore, hash: Hash) -> Result<BlobStatus, FetchError> {
    store
        .status(hash)
        .await
        .map_err(|error| FetchError::Fetch(error.to_string()))
}

/// The blob's size once the store holds a proof of it, else `None`.
async fn validated_size(store: &FsStore, hash: Hash) -> Result<Option<u64>, FetchError> {
    let stream = store
        .observe(hash)
        .stream()
        .await
        .map_err(|error| FetchError::Fetch(error.to_string()))?;
    tokio::pin!(stream);
    Ok(stream
        .next()
        .await
        .and_then(|bitfield| bitfield.validated_size()))
}

/// Set a named tag (hex hash) on a raw blob so the store retains it and the
/// eviction layer can find it — same tagging scheme as `content::add_bytes`.
async fn tag_retained(store: &FsStore, hash: Hash) -> Result<(), FetchError> {
    let hash_hex = hash.to_hex().to_string();
    store
        .tags()
        .set(&hash_hex, HashAndFormat::raw(hash))
        .await
        .map_err(|e| FetchError::Fetch(e.to_string()))?;
    Ok(())
}

/// Shared by the fetch and resolver tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::super::content::parse_hash;
    use super::super::node::ContentNode;
    use iroh::EndpointAddr;
    use iroh_blobs::Hash;
    use tempfile::TempDir;

    /// The byte every [`provider_with_blob`] blob is filled with.
    pub(crate) const PROVIDER_BLOB_BYTE: u8 = 0x5a;

    /// A running provider holding one unencrypted blob of `len` bytes,
    /// reachable on loopback. Tests local transfer bounds, not discovery.
    pub(crate) async fn provider_with_blob(
        len: usize,
    ) -> (ContentNode, TempDir, EndpointAddr, Hash) {
        let dir = TempDir::new().expect("provider temp dir");
        let node = ContentNode::new(dir.path());
        node.start_on_loopback_for_test()
            .await
            .expect("start provider");
        let bytes = vec![PROVIDER_BLOB_BYTE; len];
        let added = super::super::content::add_bytes_unencrypted(&node, &bytes)
            .await
            .expect("add provider blob");
        let hash = parse_hash(&added.hash).expect("parse blob hash");
        let endpoint = node.endpoint().await.expect("provider endpoint");
        let socket = endpoint
            .bound_sockets()
            .into_iter()
            .find(|addr| addr.ip().is_loopback())
            .expect("bound loopback socket");
        let address = EndpointAddr::new(endpoint.id()).with_ip_addr(socket);
        (node, dir, address, hash)
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::provider_with_blob;
    use super::*;
    use tempfile::TempDir;

    async fn empty_receiver() -> (ContentNode, TempDir) {
        let dir = TempDir::new().expect("receiver temp dir");
        let node = ContentNode::new(dir.path());
        node.start_on_loopback_for_test()
            .await
            .expect("start receiver");
        (node, dir)
    }

    /// Whether the receiver kept anything it could read or serve for `hash`.
    async fn retained(node: &ContentNode, hash: Hash) -> bool {
        let store = node.store().await.expect("store").clone();
        let tagged = store
            .tags()
            .get(hash.to_hex().to_string())
            .await
            .expect("tag lookup")
            .is_some();
        let complete = matches!(
            store.status(hash).await.expect("status"),
            BlobStatus::Complete { .. }
        );
        tagged || complete
    }

    #[test]
    fn limit_is_the_stated_size_or_the_package_ceiling() {
        assert_eq!(peer_fetch_limit(Some(4_096)), 4_096);
        assert_eq!(peer_fetch_limit(Some(0)), 0);
        assert_eq!(peer_fetch_limit(None), 1_073_741_824);
    }

    #[tokio::test]
    async fn bounded_unretained_fetch_stops_oversized_peer_blob() {
        let (provider, _provider_dir, address, hash) = provider_with_blob(512 * 1024).await;
        let (receiver, _receiver_dir) = empty_receiver().await;

        let result = fetch_from_peer_unretained(&receiver, address, hash, 256 * 1024).await;
        assert!(
            matches!(result, Err(FetchError::TooLarge { .. })),
            "unexpected fetch result: {result:?}"
        );

        receiver.shutdown().await.expect("shutdown receiver");
        provider.shutdown().await.expect("shutdown provider");
    }

    #[tokio::test]
    async fn retained_fetch_stops_oversized_peer_blob_and_retains_nothing() {
        let (provider, _provider_dir, address, hash) = provider_with_blob(512 * 1024).await;
        let (receiver, _receiver_dir) = empty_receiver().await;

        let result = fetch_from_peer(&receiver, address, hash, 256 * 1024).await;
        assert!(
            matches!(result, Err(FetchError::TooLarge { .. })),
            "unexpected fetch result: {result:?}"
        );
        assert!(
            !retained(&receiver, hash).await,
            "a stopped fetch keeps nothing"
        );

        receiver.shutdown().await.expect("shutdown receiver");
        provider.shutdown().await.expect("shutdown provider");
    }

    #[tokio::test]
    async fn retained_fetch_at_exactly_the_limit_is_kept() {
        let len = 64 * 1024;
        let (provider, _provider_dir, address, hash) = provider_with_blob(len).await;
        let (receiver, _receiver_dir) = empty_receiver().await;

        fetch_from_peer(&receiver, address, hash, len)
            .await
            .expect("a blob at the limit is fetched");
        assert!(retained(&receiver, hash).await, "a completed fetch is kept");

        receiver.shutdown().await.expect("shutdown receiver");
        provider.shutdown().await.expect("shutdown provider");
    }

    #[tokio::test]
    async fn fetch_from_any_moves_past_an_oversized_blob_to_the_next_provider() {
        let len = 512 * 1024;
        let (first, _first_dir, first_address, hash) = provider_with_blob(len).await;
        let (second, _second_dir, second_address, same_hash) = provider_with_blob(len).await;
        assert_eq!(hash, same_hash);
        let (receiver, _receiver_dir) = empty_receiver().await;

        let result = fetch_from_any(
            &receiver,
            &[first_address, second_address],
            hash,
            256 * 1024,
        )
        .await;
        assert!(
            matches!(result, Err(FetchError::NoProvider { tried: 2 })),
            "unexpected fetch result: {result:?}"
        );
        assert!(
            !retained(&receiver, hash).await,
            "a stopped fetch keeps nothing"
        );

        receiver.shutdown().await.expect("shutdown receiver");
        first.shutdown().await.expect("shutdown first provider");
        second.shutdown().await.expect("shutdown second provider");
    }
}
