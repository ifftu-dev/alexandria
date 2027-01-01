//! The videos the example courses play.
//!
//! `build.rs` indexes every clip (id, extension, BLAKE3, size) and this
//! module embeds that index; no clip is in the binary. Opening a lesson
//! fetches its clip by hash through [`files`](crate::plugins::files): from
//! the source tree (debug builds), peers, then the release assets. The bytes
//! are stored in the profile's content store under that hash, so the player,
//! publishing and peers use them like any other lesson content.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use alexandria_plugin_screens::VideoFile;

use crate::content_store::content;
use crate::content_store::node::ContentNode;
use crate::plugins::files::{self, FilesError, ReleaseFile, ReleaseFileSources};

const INDEX_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/demo-video-index.json"));

static INDEX: LazyLock<Vec<VideoFile>> =
    LazyLock::new(|| serde_json::from_str(INDEX_JSON).expect("build.rs writes a valid index"));

impl ReleaseFile for VideoFile {
    fn name(&self) -> &str {
        &self.id
    }
    fn blake3(&self) -> &str {
        &self.blake3
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn source_path(&self) -> PathBuf {
        Path::new("demo-world/content/videos").join(format!("{}.{}", self.id, self.extension))
    }
}

/// The clip with this id.
pub fn by_id(id: &str) -> Result<&'static VideoFile, String> {
    INDEX
        .iter()
        .find(|file| file.id == id)
        .ok_or_else(|| format!("missing demo video: {id}"))
}

/// The clip with this BLAKE3 hash, if it is one of this release's.
pub fn by_hash(blake3: &str) -> Option<&'static VideoFile> {
    INDEX.iter().find(|file| file.blake3 == blake3)
}

/// The clip's bytes from the source tree, where this build has one. Debug
/// builds on a phone and release builds have none.
pub fn source_bytes(file: &VideoFile) -> Option<Vec<u8>> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::read(root.join(file.source_path())).ok()
}

/// Make sure the content store holds `file`, fetching it if not. Returns
/// whether this call fetched it. Two calls for one clip download it once.
pub async fn ensure<S: ReleaseFileSources + Sync>(
    node: &ContentNode,
    file: &VideoFile,
    sources: &S,
    free: Option<u64>,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<bool, FilesError> {
    let io = |e: content::ContentError| FilesError::Io(e.to_string());
    if content::has(node, &file.blake3).await.map_err(io)? {
        return Ok(false);
    }
    let _turn = files::download_turn(&file.blake3).await;
    if content::has(node, &file.blake3).await.map_err(io)? {
        return Ok(false);
    }
    let bytes = files::fetch_bytes(file, sources, free, on_progress).await?;
    // A public clip with no profile data in it: stored as it is, so its
    // address is the hash the index names.
    content::add_bytes_unencrypted(node, &bytes)
        .await
        .map_err(io)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_store::http::OnBytes;
    use crate::plugins::files::Source;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    /// Origins that answer with fixed bytes, or never until released.
    #[derive(Default)]
    struct Origins {
        answers: Vec<Vec<u8>>,
        asked: AtomicUsize,
        hold: Option<tokio::sync::Semaphore>,
    }

    impl ReleaseFileSources for Origins {
        fn candidates(&self, _file: &dyn ReleaseFile) -> Vec<Source> {
            (0..self.answers.len())
                .map(|n| Source::Origin(n.to_string()))
                .collect()
        }

        async fn get(
            &self,
            source: &Source,
            _file: &dyn ReleaseFile,
            _on_bytes: OnBytes<'_>,
        ) -> Result<Vec<u8>, String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if let Some(hold) = &self.hold {
                let _ = hold.acquire().await;
            }
            let Source::Origin(n) = source else {
                return Err("not an origin".into());
            };
            Ok(self.answers[n.parse::<usize>().unwrap()].clone())
        }
    }

    fn clip(bytes: &[u8]) -> VideoFile {
        VideoFile {
            id: "clip".into(),
            extension: "mp4".into(),
            blake3: blake3::hash(bytes).to_hex().to_string(),
            size: bytes.len() as u64,
        }
    }

    async fn node(directory: &tempfile::TempDir) -> ContentNode {
        let node = ContentNode::new(directory.path());
        node.start_on_loopback_for_test().await.unwrap();
        node
    }

    #[test]
    fn the_index_lists_the_clips_in_the_source_tree() {
        assert!(INDEX.len() > 50);
        for file in INDEX.iter() {
            let bytes = source_bytes(file).expect("the clip is in the source tree");
            assert_eq!(bytes.len() as u64, file.size, "{}", file.id);
            assert_eq!(blake3::hash(&bytes).to_hex().as_str(), file.blake3);
            assert_eq!(by_hash(&file.blake3), Some(file));
            assert_eq!(by_id(&file.id).unwrap(), file);
        }
        assert!(by_id("no-such-clip").is_err());
    }

    #[tokio::test]
    async fn a_clip_is_fetched_once_and_kept_under_its_hash() {
        let directory = tempfile::tempdir().unwrap();
        let node = node(&directory).await;
        let file = clip(b"a clip");
        let origins = Origins {
            answers: vec![b"a clip".to_vec()],
            ..Default::default()
        };
        let progress = Mutex::new(Vec::new());
        let report = |done, total| progress.lock().unwrap().push((done, total));
        assert!(ensure(&node, &file, &origins, None, &report).await.unwrap());
        assert!(!ensure(&node, &file, &origins, None, &report).await.unwrap());
        assert_eq!(origins.asked.load(Ordering::SeqCst), 1);
        assert_eq!(*progress.lock().unwrap(), [(0, 6), (6, 6)]);
        assert_eq!(
            content::get_bytes(&node, &file.blake3).await.unwrap(),
            b"a clip"
        );
        let _ = node.shutdown().await;
    }

    #[tokio::test]
    async fn a_wrong_hash_or_size_is_refused_and_the_next_source_tried() {
        let directory = tempfile::tempdir().unwrap();
        let node = node(&directory).await;
        let file = clip(b"a clip");
        let wrong = vec![b"B clip".to_vec(), b"short".to_vec()];
        let origins = Origins {
            answers: wrong.clone(),
            ..Default::default()
        };
        let refused = ensure(&node, &file, &origins, None, &|_, _| {}).await;
        assert!(matches!(refused, Err(FilesError::Unavailable { .. })));
        assert!(!content::has(&node, &file.blake3).await.unwrap());

        let origins = Origins {
            answers: [wrong, vec![b"a clip".to_vec()]].concat(),
            ..Default::default()
        };
        assert!(ensure(&node, &file, &origins, None, &|_, _| {})
            .await
            .unwrap());
        assert_eq!(origins.asked.load(Ordering::SeqCst), 3);
        let _ = node.shutdown().await;
    }

    #[tokio::test]
    async fn a_lesson_that_closes_leaves_the_clip_to_the_lesson_still_open() {
        let directory = tempfile::tempdir().unwrap();
        let node = node(&directory).await;
        let file = clip(b"a clip");
        let origins = Origins {
            answers: vec![b"a clip".to_vec()],
            hold: Some(tokio::sync::Semaphore::new(0)),
            ..Default::default()
        };
        let quiet = |_, _| {};
        let mut closed = Box::pin(ensure(&node, &file, &origins, None, &quiet));
        while origins.asked.load(Ordering::SeqCst) == 0 {
            assert!(futures::poll!(&mut closed).is_pending());
            tokio::task::yield_now().await;
        }
        let mut open = Box::pin(ensure(&node, &file, &origins, None, &quiet));
        for _ in 0..50 {
            assert!(futures::poll!(&mut open).is_pending());
            tokio::task::yield_now().await;
        }
        assert_eq!(origins.asked.load(Ordering::SeqCst), 1, "one at a time");
        drop(closed);
        origins.hold.as_ref().unwrap().add_permits(10);
        assert!(open.await.unwrap());
        assert!(content::has(&node, &file.blake3).await.unwrap());
        let _ = node.shutdown().await;
    }

    #[tokio::test]
    async fn short_of_space_asks_for_the_missing_room_and_downloads_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let node = node(&directory).await;
        let origins = Origins::default();
        let refused = ensure(&node, &clip(b"a clip"), &origins, Some(2), &|_, _| {}).await;
        assert_eq!(refused, Err(FilesError::NeedSpace { needed: 4 }));
        assert_eq!(origins.asked.load(Ordering::SeqCst), 0);
        let _ = node.shutdown().await;
    }
}
