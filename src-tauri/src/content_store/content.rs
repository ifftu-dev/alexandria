//! Content-addressed blob operations.
//!
//! Provides high-level functions for adding, fetching, and managing
//! content in the embedded iroh node. Content is addressed by BLAKE3
//! hash (32 bytes, typically represented as 64-char hex strings).
//!
//! Pin tracking is stored in SQLite (`pins` table) to survive restarts
//! and support storage management (LRU eviction under pressure).

use iroh_blobs::api::blobs::BlobStatus;
use iroh_blobs::Hash;
use thiserror::Error;

use super::node::ContentNode;

#[derive(Error, Debug)]
pub enum ContentError {
    #[error("node not running")]
    NodeNotRunning,
    #[error("content not found: {0}")]
    NotFound(String),
    #[error("store error: {0}")]
    Store(String),
    #[error("invalid hash: {0}")]
    InvalidHash(String),
    #[error("content is {size} bytes, exceeding the {max_bytes}-byte limit")]
    TooLarge { size: u64, max_bytes: usize },
}

/// Result of adding content to the store.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AddResult {
    /// The BLAKE3 hash of the content (64-char hex string).
    pub hash: String,
    /// Size of the content in bytes.
    pub size: u64,
}

/// Information about stored content.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ContentInfo {
    /// The BLAKE3 hash (hex).
    pub hash: String,
    /// Whether the content is available locally.
    pub is_local: bool,
}

/// Add raw bytes to the content store.
///
/// Returns the BLAKE3 hash of the content. The content is stored
/// persistently and will survive app restarts.
///
/// If a content encryption key is set on the node, the data is encrypted
/// with AES-256-GCM before storage. The BLAKE3 hash is of the ciphertext.
///
/// Uses a named tag (the BLAKE3 hex hash) so the tag can be found
/// and deleted during eviction.
pub async fn add_bytes(node: &ContentNode, data: &[u8]) -> Result<AddResult, ContentError> {
    let store = node
        .store()
        .await
        .map_err(|_| ContentError::NodeNotRunning)?;
    let size = data.len() as u64;

    // Encrypt content if a content key is available
    let to_store = if let Some(key) = node.content_key().await {
        crate::crypto::content_crypto::encrypt(&key, data)
            .map_err(|e| ContentError::Store(e.to_string()))?
    } else {
        data.to_vec()
    };

    // Use a temp tag first to get the hash, then promote to named tag
    let temp = store
        .add_slice(&to_store)
        .temp_tag()
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;

    let hash_hex = temp.hash().to_hex().to_string();

    // Create a named tag using the BLAKE3 hex as the name (predictable for eviction)
    store
        .tags()
        .set(&hash_hex, temp.hash_and_format())
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;

    log::debug!("added {} bytes, hash: {}", size, hash_hex);

    Ok(AddResult {
        hash: hash_hex,
        size,
    })
}

/// Add raw bytes to the content store **without encryption**, regardless of
/// whether a content key is set on the node.
///
/// [`add_bytes`] encrypts when a content key is present, so the stored blob's
/// hash is of the ciphertext and only a holder of the device-local key can
/// read it back — durable and locally reproducible, but not verifiable by a
/// third party. Published evidence is the opposite case: the whole point is
/// that anyone can fetch the exact bytes a grader saw and re-derive the score.
/// So this stores plaintext, and the returned BLAKE3 hash is of the plaintext
/// — which means content pinned here is addressable at the same
/// `content_cid` / `submission_cid` recorded on the submission.
///
/// Publishing a submission this way makes it world-readable; it must only be
/// called on an explicit, per-submission opt-in.
pub async fn add_bytes_unencrypted(
    node: &ContentNode,
    data: &[u8],
) -> Result<AddResult, ContentError> {
    let store = node
        .store()
        .await
        .map_err(|_| ContentError::NodeNotRunning)?;
    let size = data.len() as u64;

    let temp = store
        .add_slice(data)
        .temp_tag()
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;
    let hash_hex = temp.hash().to_hex().to_string();

    store
        .tags()
        .set(&hash_hex, temp.hash_and_format())
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;

    Ok(AddResult {
        hash: hash_hex,
        size,
    })
}

/// Store the plaintext of content this device holds, so others can read it.
///
/// For publishing what [`add_bytes`] encrypted for the author alone. Content
/// already stored in the clear keeps its hash.
pub async fn publish_copy(node: &ContentNode, hash_hex: &str) -> Result<AddResult, ContentError> {
    let bytes = get_bytes(node, hash_hex).await?;
    add_bytes_unencrypted(node, &bytes).await
}

/// Fetch content from the local store by BLAKE3 hash.
///
/// Returns the raw bytes. Returns `ContentError::NotFound` if the
/// content is not available locally.
///
/// Content stored with a version byte prefix is decrypted transparently.
/// Content stored without one was published in the clear on purpose (see
/// [`add_bytes_unencrypted`]) and is returned as stored. A decryption that
/// fails is an error: the bytes are not silently returned undecrypted.
pub async fn get_bytes(node: &ContentNode, hash_hex: &str) -> Result<Vec<u8>, ContentError> {
    get_bytes_inner(node, hash_hex, None).await
}

/// Fetch content from the local store without allocating it when its stored
/// representation exceeds `max_bytes`.
pub async fn get_bytes_bounded(
    node: &ContentNode,
    hash_hex: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, ContentError> {
    get_bytes_inner(node, hash_hex, Some(max_bytes)).await
}

async fn get_bytes_inner(
    node: &ContentNode,
    hash_hex: &str,
    max_bytes: Option<usize>,
) -> Result<Vec<u8>, ContentError> {
    let store = node
        .store()
        .await
        .map_err(|_| ContentError::NodeNotRunning)?;
    let hash = parse_hash(hash_hex)?;

    let status = store
        .status(hash)
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;
    let size = match status {
        BlobStatus::Complete { size } => size,
        BlobStatus::NotFound | BlobStatus::Partial { .. } => {
            return Err(ContentError::NotFound(hash_hex.to_string()));
        }
    };
    if max_bytes.is_some_and(|limit| size > limit as u64) {
        return Err(ContentError::TooLarge {
            size,
            max_bytes: max_bytes.expect("checked as some"),
        });
    }

    let bytes = store
        .get_bytes(hash)
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;

    let raw = bytes.to_vec();
    if max_bytes.is_some_and(|limit| raw.len() > limit) {
        return Err(ContentError::TooLarge {
            size: raw.len() as u64,
            max_bytes: max_bytes.expect("checked as some"),
        });
    }

    // Attempt decryption if a content key is available
    if let Some(key) = node.content_key().await {
        match crate::crypto::content_crypto::decrypt(&key, &raw) {
            Ok(Some(plaintext)) => return Ok(plaintext),
            Ok(None) => {
                // Stored unencrypted on purpose (published evidence).
                return Ok(raw);
            }
            Err(e) => {
                return Err(ContentError::Store(format!(
                    "content decryption failed for {hash_hex}: {e}"
                )));
            }
        }
    }

    Ok(raw)
}

/// Check if content exists in the local store.
pub async fn has(node: &ContentNode, hash_hex: &str) -> Result<bool, ContentError> {
    let store = node
        .store()
        .await
        .map_err(|_| ContentError::NodeNotRunning)?;
    let hash = parse_hash(hash_hex)?;

    store
        .has(hash)
        .await
        .map_err(|e| ContentError::Store(e.to_string()))
}

/// Get information about content in the local store.
pub async fn info(node: &ContentNode, hash_hex: &str) -> Result<ContentInfo, ContentError> {
    let store = node
        .store()
        .await
        .map_err(|_| ContentError::NodeNotRunning)?;
    let hash = parse_hash(hash_hex)?;

    let is_local = store
        .has(hash)
        .await
        .map_err(|e| ContentError::Store(e.to_string()))?;

    Ok(ContentInfo {
        hash: hash_hex.to_string(),
        is_local,
    })
}

/// Parse a hex string into an iroh Hash.
pub fn parse_hash(hex_str: &str) -> Result<Hash, ContentError> {
    let hex_str = hex_str.trim();
    if hex_str.len() != 64 {
        return Err(ContentError::InvalidHash(format!(
            "expected 64-char hex string, got {} chars",
            hex_str.len()
        )));
    }

    let bytes: [u8; 32] = hex::decode(hex_str)
        .map_err(|e| ContentError::InvalidHash(e.to_string()))?
        .try_into()
        .map_err(|_| ContentError::InvalidHash("decoded to wrong length".into()))?;

    Ok(Hash::from_bytes(bytes))
}

/// Format an iroh Hash as a hex string.
pub fn hash_to_hex(hash: &Hash) -> String {
    hash.to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_store::node::ContentNode;
    use tempfile::TempDir;

    async fn make_node() -> (ContentNode, TempDir) {
        let tmp = TempDir::new().expect("create temp dir");
        let node = ContentNode::new(tmp.path());
        node.start(None).await.expect("start node");
        (node, tmp)
    }

    #[tokio::test]
    async fn add_and_get_roundtrip() {
        let (node, _tmp) = make_node().await;

        let data = b"Hello, Alexandria!";
        let result = add_bytes(&node, data).await.expect("add failed");

        assert_eq!(result.size, data.len() as u64);
        assert_eq!(result.hash.len(), 64); // hex-encoded BLAKE3

        let retrieved = get_bytes(&node, &result.hash).await.expect("get failed");
        assert_eq!(retrieved, data);

        node.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn get_nonexistent_returns_not_found() {
        let (node, _tmp) = make_node().await;

        let fake_hash = "0".repeat(64);
        let result = get_bytes(&node, &fake_hash).await;
        assert!(matches!(result, Err(ContentError::NotFound(_))));

        node.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn bounded_get_rejects_from_metadata_before_returning_bytes() {
        let (node, _tmp) = make_node().await;
        let data = b"seventeen bytes!!";
        let result = add_bytes(&node, data).await.expect("add failed");

        assert!(matches!(
            get_bytes_bounded(&node, &result.hash, data.len() - 1).await,
            Err(ContentError::TooLarge { size, max_bytes })
                if size == data.len() as u64 && max_bytes == data.len() - 1
        ));
        assert_eq!(
            get_bytes_bounded(&node, &result.hash, data.len())
                .await
                .expect("exact limit should pass"),
            data
        );

        node.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn has_returns_correct_status() {
        let (node, _tmp) = make_node().await;

        let data = b"test content";
        let result = add_bytes(&node, data).await.expect("add failed");

        assert!(has(&node, &result.hash).await.expect("has failed"));

        let fake_hash = "0".repeat(64);
        assert!(!has(&node, &fake_hash).await.expect("has failed"));

        node.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn content_survives_restart() {
        let tmp = TempDir::new().expect("create temp dir");

        // Add content, shut down
        let node = ContentNode::new(tmp.path());
        node.start(None).await.expect("start");
        let data = b"persistent content";
        let result = add_bytes(&node, data).await.expect("add");
        let hash = result.hash.clone();
        node.shutdown().await.expect("shutdown");

        // Restart and verify content is still there
        let node2 = ContentNode::new(tmp.path());
        node2.start(None).await.expect("restart");
        let retrieved = get_bytes(&node2, &hash).await.expect("get after restart");
        assert_eq!(retrieved, data);
        node2.shutdown().await.expect("shutdown 2");
    }

    #[tokio::test]
    async fn same_content_produces_same_hash() {
        let (node, _tmp) = make_node().await;

        let data = b"deterministic hashing";
        let r1 = add_bytes(&node, data).await.expect("add 1");
        let r2 = add_bytes(&node, data).await.expect("add 2");
        assert_eq!(r1.hash, r2.hash);

        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn different_content_produces_different_hash() {
        let (node, _tmp) = make_node().await;

        let r1 = add_bytes(&node, b"content A").await.expect("add 1");
        let r2 = add_bytes(&node, b"content B").await.expect("add 2");
        assert_ne!(r1.hash, r2.hash);

        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn parse_hash_validates_format() {
        // Valid
        let valid = "a".repeat(64);
        assert!(parse_hash(&valid).is_ok());

        // Too short
        assert!(matches!(
            parse_hash("abcd"),
            Err(ContentError::InvalidHash(_))
        ));

        // Invalid hex chars
        assert!(matches!(
            parse_hash(&"g".repeat(64)),
            Err(ContentError::InvalidHash(_))
        ));
    }

    #[tokio::test]
    async fn info_returns_correct_status() {
        let (node, _tmp) = make_node().await;

        let data = b"info test";
        let result = add_bytes(&node, data).await.expect("add");

        let content_info = info(&node, &result.hash).await.expect("info");
        assert!(content_info.is_local);
        assert_eq!(content_info.hash, result.hash);

        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn unencrypted_evidence_is_addressable_at_its_plaintext_cid() {
        // The property Phase 3 re-derivation depends on: even with a content
        // key set (so ordinary content is encrypted), published evidence is
        // stored plaintext and addressable at blake3(plaintext) — the same
        // content_cid recorded on the submission.
        let (node, _tmp) = make_node().await;
        node.set_content_key([42u8; 32]).await;

        let evidence = br#"{"content":{"kind":"single"},"submission":{"x":1}}"#;
        let expected_cid = blake3::hash(evidence).to_hex().to_string();

        let result = add_bytes_unencrypted(&node, evidence).await.expect("add");
        assert_eq!(
            result.hash, expected_cid,
            "unencrypted pin must be addressable at the plaintext CID"
        );

        // And it reads back as plaintext for anyone — get_bytes returns the
        // raw bytes since there is no version prefix to decrypt.
        let fetched = get_bytes(&node, &result.hash).await.expect("get");
        assert_eq!(
            fetched, evidence,
            "published evidence must be readable as-is"
        );

        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn a_read_with_the_wrong_key_fails_rather_than_returning_ciphertext() {
        // Fail-closed was previously asserted only against the low-level
        // `decrypt` primitive. What matters is the public read: a key mismatch
        // must surface as an error, never as ciphertext handed to a caller that
        // will treat it as the document it asked for.
        let (node, _tmp) = make_node().await;
        node.set_content_key([1u8; 32]).await;
        let data = b"a private learner document";
        let stored = add_bytes(&node, data).await.expect("add");

        // Control: the right key still reads, so the failure below is the key
        // mismatch and not a read path that is broken for everything.
        assert_eq!(get_bytes(&node, &stored.hash).await.expect("read"), data);

        node.set_content_key([2u8; 32]).await;
        match get_bytes(&node, &stored.hash).await {
            Err(ContentError::Store(message)) => {
                assert!(message.contains("decryption failed"), "{message}")
            }
            Err(other) => panic!("expected a decryption failure, got {other:?}"),
            Ok(bytes) => panic!(
                "a wrong-key read returned {} bytes instead of failing",
                bytes.len()
            ),
        }

        node.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn encrypted_add_hides_the_plaintext_cid() {
        // Contrast: the ordinary encrypted path stores ciphertext, so its hash
        // is NOT the plaintext CID — which is exactly why it cannot be
        // re-derived by a third party.
        let (node, _tmp) = make_node().await;
        node.set_content_key([42u8; 32]).await;

        let data = b"a learner submission";
        let plaintext_cid = blake3::hash(data).to_hex().to_string();
        let encrypted = add_bytes(&node, data).await.expect("add");
        assert_ne!(
            encrypted.hash, plaintext_cid,
            "encrypted storage must not expose the plaintext CID"
        );

        node.shutdown().await.expect("shutdown");
    }
}
