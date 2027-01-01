//! Files a release publishes by hash: the fetcher, and the per-device store
//! of built-in plugin screen files.
//!
//! A course plugin's screen files are listed by hash in the binary's
//! [`screen_index`](crate::plugins::screen_index). Each file is stored once
//! per device in [`DeviceStore`] (`<app data>/plugin-files/<BLAKE3>`), shared
//! by every profile; a profile's installed plugin directory holds hard links
//! to those files (a copy where the file system refuses links).
//!
//! [`fetch_files`] fills the store. For each file it tries, in order: the
//! plugin source tree on disk (debug builds only), the content resolver (this
//! profile's store, then peers), then the network profile's
//! `release_file_origins`. Every candidate is checked against the indexed hash
//! and size, and a mismatch is refused. A file already in the store is
//! skipped, and a partial download from an interrupted run is discarded and
//! started again. A few files download at once, and a peer that is slow to
//! answer is raced against the origins rather than waited for. When the device
//! lacks room the fetch reports how many more bytes it needs; nothing is ever
//! evicted to make room.
//!
//! [`fetch_bytes`] gets one file the same way for a caller that keeps it
//! elsewhere ([`demo_videos`](crate::demo_videos)).

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Weak};
use std::time::Duration;

use futures::stream::{FuturesUnordered, StreamExt};
use thiserror::Error;

use crate::content_store::http::OnBytes;
use crate::content_store::resolver::ContentResolver;
use crate::plugins::screen_index::{self, ScreenFile};

/// Directory under the app data directory that holds the device store.
pub const DEVICE_STORE_DIRNAME: &str = "plugin-files";

const PARTIAL_SUFFIX: &str = ".part";

/// Files downloaded at the same time.
const PARALLEL_FILES: usize = 4;

/// How long peers have to deliver a file before the origins are asked too.
/// Peer hints outlive the devices that sent them, and dialling one that has
/// gone away takes half a minute to fail.
const PEER_HEAD_START: Duration = Duration::from_millis(1500);

/// Free bytes on the volume holding a path, or `None` when unknown.
pub type SpaceProbe = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

#[derive(Error, Debug, PartialEq, Eq)]
pub enum FilesError {
    /// The device needs this many more free bytes before the files fit.
    #[error("not enough space: {needed} more bytes needed")]
    NeedSpace { needed: u64 },
    /// No source served bytes matching the indexed hash.
    #[error("file {path} ({blake3}) is unavailable")]
    Unavailable { path: String, blake3: String },
    #[error("plugin file store: {0}")]
    Io(String),
}

impl From<io::Error> for FilesError {
    fn from(error: io::Error) -> Self {
        FilesError::Io(error.to_string())
    }
}

/// Where one candidate copy of a file comes from, in the order tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The source tree on disk. Debug builds only.
    Disk(PathBuf),
    /// The content resolver: this profile's store, then peers.
    Peers,
    /// One web origin's address for the file.
    Origin(String),
}

/// A file this release publishes as an asset named by its hash.
pub trait ReleaseFile: Sync {
    /// What logs and errors call it.
    fn name(&self) -> &str;
    /// Lowercase hex BLAKE3 of its bytes.
    fn blake3(&self) -> &str;
    /// Size in bytes.
    fn size(&self) -> u64;
    /// Where it is in the source tree, from the repository root.
    fn source_path(&self) -> PathBuf;
}

impl ReleaseFile for ScreenFile {
    fn name(&self) -> &str {
        &self.path
    }
    fn blake3(&self) -> &str {
        &self.blake3
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn source_path(&self) -> PathBuf {
        Path::new("plugins/builtin")
            .join(&self.slug)
            .join(&self.path)
    }
}

/// Where a release file's bytes come from. [`ResolverSources`] is the app's;
/// tests use a fake.
pub trait ReleaseFileSources {
    /// Candidate sources for `file`, in the order to try them.
    fn candidates(&self, file: &dyn ReleaseFile) -> Vec<Source>;

    /// The bytes `source` holds for `file`, at most its size of them.
    /// `on_bytes` hears how many have arrived, where the source can tell.
    fn get(
        &self,
        source: &Source,
        file: &dyn ReleaseFile,
        on_bytes: OnBytes<'_>,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

/// What a [`fetch_files`] call did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FetchReport {
    /// Files downloaded into the store.
    pub fetched: usize,
    /// Files the store already held.
    pub skipped: usize,
    /// Bytes downloaded.
    pub bytes: u64,
}

/// The per-device plugin file store, shared by every profile.
#[derive(Clone)]
pub struct DeviceStore {
    root: PathBuf,
    space: SpaceProbe,
}

impl DeviceStore {
    /// The store under `app_data_dir`, created if missing.
    pub fn open(app_data_dir: &Path) -> io::Result<Self> {
        Self::open_with_space_probe(app_data_dir, Arc::new(available_bytes))
    }

    /// As [`Self::open`], with a given free-space probe.
    pub fn open_with_space_probe(app_data_dir: &Path, space: SpaceProbe) -> io::Result<Self> {
        let root = app_data_dir.join(DEVICE_STORE_DIRNAME);
        std::fs::create_dir_all(&root)?;
        Ok(Self { root, space })
    }

    /// Where the file with this hash lives in the store.
    pub fn path_of(&self, blake3: &str) -> PathBuf {
        self.root.join(blake3)
    }

    /// Whether the store holds `file` complete, judged by its size. Cheap
    /// enough to ask often; [`Self::has_intact`] also reads the content.
    pub fn has(&self, file: &ScreenFile) -> bool {
        std::fs::metadata(self.path_of(&file.blake3))
            .is_ok_and(|meta| meta.is_file() && meta.len() == file.size)
    }

    /// Whether the store holds `file` with the content its hash names. A file
    /// damaged since it was stored is deleted, so it is downloaded again.
    fn has_intact(&self, file: &ScreenFile) -> io::Result<bool> {
        if !self.has(file) {
            return Ok(false);
        }
        let stored = self.path_of(&file.blake3);
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(std::fs::File::open(&stored)?)?;
        if hasher.finalize().to_hex().as_str() == file.blake3 {
            return Ok(true);
        }
        log::warn!("plugin files: stored {} is damaged; deleting it", file.path);
        std::fs::remove_file(&stored)?;
        Ok(false)
    }

    /// Store verified bytes under their hash: written beside the final name,
    /// then renamed, so an interrupted write leaves only a partial file.
    fn put(&self, blake3: &str, bytes: &[u8]) -> io::Result<()> {
        let partial = self.partial_path(blake3);
        std::fs::write(&partial, bytes)?;
        set_read_only(&partial)?;
        std::fs::rename(&partial, self.path_of(blake3))
    }

    fn partial_path(&self, blake3: &str) -> PathBuf {
        self.root.join(format!("{blake3}{PARTIAL_SUFFIX}"))
    }

    /// Delete every stored file no profile links any more and that is older
    /// than `grace`. Partial downloads are left to the fetch that owns them.
    /// Returns how many files were deleted. Profiles hold hard links to
    /// stored files, so a file whose link count is one is used by nobody;
    /// a profile holding a copy (where links were refused) does not need it.
    /// Unix and Windows expose link counts; elsewhere nothing is deleted.
    /// A file that cannot be inspected or deleted is left for the next run.
    pub fn collect_garbage(&self, grace: std::time::Duration) -> io::Result<usize> {
        let mut deleted = 0;
        for entry in std::fs::read_dir(&self.root)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(PARTIAL_SUFFIX) {
                continue;
            }
            let meta = entry.metadata()?;
            if !meta.is_file() || !unlinked(&entry.path(), &meta) {
                continue;
            }
            let age = meta
                .modified()
                .ok()
                .and_then(|m| m.elapsed().ok())
                .unwrap_or_default();
            if age < grace {
                continue;
            }
            match std::fs::remove_file(entry.path()) {
                Ok(()) => deleted += 1,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                // Windows refuses to delete a file another process holds
                // open; the next run tries again.
                Err(e) => log::debug!("plugin files: kept {name}: {e}"),
            }
        }
        Ok(deleted)
    }

    /// Place every one of `files` at `dest_dir/<path>`, pointing at the
    /// stored copy. Each file must already be in the store, intact; otherwise
    /// `dest_dir` is left as it was.
    pub fn link_into(&self, files: &[&ScreenFile], dest_dir: &Path) -> Result<(), FilesError> {
        for file in files {
            if file.path.starts_with('/') || file.path.split('/').any(|part| part == "..") {
                return Err(FilesError::Io(format!("invalid file path '{}'", file.path)));
            }
            if !self.has_intact(file)? {
                return Err(FilesError::Unavailable {
                    path: file.path.clone(),
                    blake3: file.blake3.clone(),
                });
            }
        }
        for file in files {
            let stored = self.path_of(&file.blake3);
            let dest = dest_dir.join(&file.path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match std::fs::remove_file(&dest) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            if let Err(e) = std::fs::hard_link(&stored, &dest) {
                log::debug!(
                    "plugin files: hard link refused ({e}); copying {}",
                    file.path
                );
                std::fs::copy(&stored, &dest)?;
            }
        }
        Ok(())
    }
}

/// Whether no profile links this stored file.
#[cfg(unix)]
fn unlinked(_path: &Path, meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.nlink() == 1
}

/// Whether no profile links this stored file. The standard library's link
/// count is unstable on Windows, so this asks the file system directly.
#[cfg(target_os = "windows")]
fn unlinked(path: &Path, _meta: &std::fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is an open handle for the call's duration and `info` is
    // a writable struct the call fills in; it is read only on success.
    let read = unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) };
    read.is_ok() && info.nNumberOfLinks == 1
}

#[cfg(not(any(unix, target_os = "windows")))]
fn unlinked(_path: &Path, _meta: &std::fs::Metadata) -> bool {
    false
}

/// Stored files are read-only: profiles hold hard links to them, so a write
/// through a profile's copy would otherwise change every profile's file.
/// Unix only; on Windows a read-only file also refuses deletion.
#[cfg(unix)]
fn set_read_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444))
}

#[cfg(not(unix))]
fn set_read_only(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Make sure the store holds every one of `files`, fetching what is missing.
pub async fn fetch_files<S: ReleaseFileSources + Sync>(
    store: &DeviceStore,
    files: &[&ScreenFile],
    sources: &S,
) -> Result<FetchReport, FilesError> {
    fetch_files_with_progress(store, files, sources, |_, _| {}).await
}

/// One lock per file being downloaded, by hash, so a second fetch of the same
/// file (an activity reopened while its plugin downloads) waits for the first
/// and finds the file stored.
static DOWNLOADS: LazyLock<std::sync::Mutex<BTreeMap<String, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

fn download_lock(blake3: &str) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(lock) = locks.get(blake3).and_then(Weak::upgrade) {
        return lock;
    }
    locks.retain(|_, lock| lock.strong_count() > 0);
    let lock = Arc::default();
    locks.insert(blake3.to_string(), Arc::downgrade(&lock));
    lock
}

/// The bytes received across every file of one fetch. Counts only grow and
/// are reported at each whole percent, so a chatty connection does not flood
/// the UI with events.
struct Received<'a> {
    files: Vec<AtomicU64>,
    total: u64,
    reported: std::sync::Mutex<u64>,
    on_progress: &'a (dyn Fn(u64, u64) + Send + Sync),
}

impl Received<'_> {
    /// `file` holds `bytes` so far; `done` reports it whatever its size.
    fn set(&self, file: usize, bytes: u64, done: bool) {
        self.files[file].fetch_max(bytes, Ordering::Relaxed);
        let mut reported = self.reported.lock().unwrap_or_else(|e| e.into_inner());
        let sum = self.files.iter().map(|f| f.load(Ordering::Relaxed)).sum();
        if done || sum >= *reported + (self.total / 100).max(1) {
            *reported = sum;
            (self.on_progress)(sum, self.total);
        }
    }
}

/// [`fetch_files`], calling `on_progress(downloaded, total)` with the bytes
/// to download before the first file, as they arrive, and after each file.
pub async fn fetch_files_with_progress<S: ReleaseFileSources + Sync>(
    store: &DeviceStore,
    files: &[&ScreenFile],
    sources: &S,
    on_progress: impl Fn(u64, u64) + Send + Sync,
) -> Result<FetchReport, FilesError> {
    // One entry per hash: two paths with the same bytes are one stored file.
    let mut unique: BTreeMap<&str, &ScreenFile> = BTreeMap::new();
    for file in files {
        unique.entry(file.blake3.as_str()).or_insert(file);
    }

    let mut report = FetchReport::default();
    let mut missing = Vec::new();
    for file in unique.into_values() {
        if store.has_intact(file)? {
            report.skipped += 1;
        } else {
            missing.push(file);
        }
    }

    let needed: u64 = missing.iter().map(|f| f.size).sum();
    if let Some(free) = (store.space)(&store.root) {
        if free < needed {
            return Err(FilesError::NeedSpace {
                needed: needed - free,
            });
        }
    }
    if missing.is_empty() {
        return Ok(report);
    }

    // The largest file decides how long the whole fetch takes: start it first.
    missing.sort_by_key(|file| std::cmp::Reverse(file.size));
    on_progress(0, needed);
    let received = Received {
        files: missing.iter().map(|_| AtomicU64::new(0)).collect(),
        total: needed,
        reported: std::sync::Mutex::new(0),
        on_progress: &on_progress,
    };
    let peers_slow = AtomicBool::new(false);
    let mut fetches = Vec::new();
    for (index, &file) in missing.iter().enumerate() {
        fetches.push(fetch_into_store(
            store,
            file,
            index,
            sources,
            &peers_slow,
            &received,
        ));
    }
    let mut stored = futures::stream::iter(fetches).buffer_unordered(PARALLEL_FILES);
    let mut remaining = needed;
    while let Some(outcome) = stored.next().await {
        match outcome {
            Ok((file, true)) => {
                report.fetched += 1;
                report.bytes += file.size;
                remaining -= file.size;
            }
            Ok((file, false)) => {
                report.skipped += 1;
                remaining -= file.size;
            }
            Err(FilesError::NeedSpace { .. }) => {
                let free = (store.space)(&store.root).unwrap_or(0);
                return Err(FilesError::NeedSpace {
                    needed: remaining.saturating_sub(free).max(1),
                });
            }
            Err(e) => return Err(e),
        }
    }
    Ok(report)
}

/// Download one file into the store. Returns whether this call downloaded it,
/// rather than another fetch that was already doing so.
async fn fetch_into_store<'a, S: ReleaseFileSources + Sync>(
    store: &DeviceStore,
    file: &'a ScreenFile,
    index: usize,
    sources: &S,
    peers_slow: &AtomicBool,
    received: &Received<'_>,
) -> Result<(&'a ScreenFile, bool), FilesError> {
    let lock = download_lock(&file.blake3);
    let _downloading = lock.lock().await;
    if store.has_intact(file)? {
        received.set(index, file.size, true);
        return Ok((file, false));
    }
    // A partial file from an interrupted run is never resumed mid-file.
    let partial = store.partial_path(&file.blake3);
    match std::fs::remove_file(&partial) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let on_bytes = |bytes: u64| received.set(index, bytes.min(file.size), false);
    let bytes = fetch_one(file, sources, peers_slow, &on_bytes).await?;
    if let Err(e) = store.put(&file.blake3, &bytes) {
        let _ = std::fs::remove_file(&partial);
        if e.kind() == io::ErrorKind::StorageFull {
            return Err(FilesError::NeedSpace { needed: file.size });
        }
        return Err(e.into());
    }
    received.set(index, file.size, true);
    Ok((file, true))
}

/// The first candidate whose bytes match the indexed hash and size.
///
/// Candidates start in order, each when the one before it fails. Peers are
/// the exception: once they have had [`PEER_HEAD_START`] (or at once, when
/// `peers_slow` says an earlier file already waited that long) the next
/// candidate runs beside them and the first verified copy is used.
async fn fetch_one<S: ReleaseFileSources + Sync>(
    file: &dyn ReleaseFile,
    sources: &S,
    peers_slow: &AtomicBool,
    on_bytes: OnBytes<'_>,
) -> Result<Vec<u8>, FilesError> {
    let mut candidates = sources.candidates(file).into_iter();
    let mut running = FuturesUnordered::new();
    let mut latest = None;
    let mut start_next = true;
    loop {
        if start_next {
            if let Some(source) = candidates.next() {
                latest = Some(source.clone());
                running.push(async move {
                    let got = sources.get(&source, file, on_bytes).await;
                    (source, got)
                });
            }
        }
        let settled = if latest == Some(Source::Peers) && candidates.len() > 0 {
            let head_start = if peers_slow.load(Ordering::Relaxed) {
                Duration::ZERO
            } else {
                PEER_HEAD_START
            };
            match tokio::time::timeout(head_start, running.next()).await {
                Ok(settled) => settled,
                Err(_) => {
                    peers_slow.store(true, Ordering::Relaxed);
                    start_next = true;
                    continue;
                }
            }
        } else {
            running.next().await
        };
        let Some((source, got)) = settled else {
            return Err(FilesError::Unavailable {
                path: file.name().to_string(),
                blake3: file.blake3().to_string(),
            });
        };
        match got {
            Ok(bytes) if matches(file, &bytes) => return Ok(bytes),
            Ok(bytes) => log::warn!(
                "release files: {source:?} served {} bytes for {} that do not match {}",
                bytes.len(),
                file.name(),
                file.blake3()
            ),
            Err(e) => log::debug!("release files: {source:?} has no {}: {e}", file.name()),
        }
        // Peers failing while an origin is already downloading start nothing.
        start_next = latest.as_ref() == Some(&source);
    }
}

fn matches(file: &dyn ReleaseFile, bytes: &[u8]) -> bool {
    bytes.len() as u64 == file.size() && blake3::hash(bytes).to_hex().as_str() == file.blake3()
}

/// Wait for a turn to download the file with this hash. Whoever waited looks
/// in its own store again before downloading.
pub async fn download_turn(blake3: &str) -> tokio::sync::OwnedMutexGuard<()> {
    download_lock(blake3).lock_owned().await
}

/// The verified bytes of one file the caller stores itself. `free` is the
/// room on the volume it will be written to, where known. Progress is
/// `(downloaded, total)` bytes.
pub async fn fetch_bytes<S: ReleaseFileSources + Sync>(
    file: &dyn ReleaseFile,
    sources: &S,
    free: Option<u64>,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<Vec<u8>, FilesError> {
    let size = file.size();
    if let Some(free) = free.filter(|free| *free < size) {
        return Err(FilesError::NeedSpace {
            needed: size - free,
        });
    }
    on_progress(0, size);
    let received = Received {
        files: vec![AtomicU64::new(0)],
        total: size,
        reported: std::sync::Mutex::new(0),
        on_progress,
    };
    let on_bytes = |bytes: u64| received.set(0, bytes.min(size), false);
    let bytes = fetch_one(file, sources, &AtomicBool::new(false), &on_bytes).await?;
    received.set(0, size, true);
    Ok(bytes)
}

/// The app's sources: the source tree (debug builds), the content resolver,
/// then the network profile's origins for this release.
pub struct ResolverSources {
    resolver: Option<ContentResolver>,
    origins: Vec<String>,
    release_tag: String,
    source_root: Option<PathBuf>,
}

impl ResolverSources {
    /// Sources for this build. `resolver` is `None` before the content node
    /// runs; origins (and, in debug builds, the source tree) still serve.
    pub fn new(resolver: Option<ContentResolver>) -> Self {
        let origins = crate::network_profile::embedded_preprod()
            .map(|p| p.release_file_origins.clone())
            .unwrap_or_default();
        let source_root = cfg!(debug_assertions)
            .then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
            .filter(|root| root.join("plugins/builtin").is_dir());
        Self {
            resolver,
            origins,
            release_tag: screen_index::release_tag(),
            source_root,
        }
    }
}

impl ReleaseFileSources for ResolverSources {
    fn candidates(&self, file: &dyn ReleaseFile) -> Vec<Source> {
        let mut out = Vec::new();
        if let Some(root) = &self.source_root {
            out.push(Source::Disk(root.join(file.source_path())));
        }
        if self.resolver.is_some() {
            out.push(Source::Peers);
        }
        out.extend(self.origins.iter().map(|origin| {
            Source::Origin(format!("{origin}/{}/{}", self.release_tag, file.blake3()))
        }));
        out
    }

    async fn get(
        &self,
        source: &Source,
        file: &dyn ReleaseFile,
        on_bytes: OnBytes<'_>,
    ) -> Result<Vec<u8>, String> {
        let max = usize::try_from(file.size()).map_err(|e| e.to_string())?;
        match source {
            Source::Disk(path) => crate::plugins::registry::read_file_with_limit(path, file.size()),
            Source::Peers => {
                let resolver = self.resolver.as_ref().ok_or("no content resolver")?;
                resolver
                    .resolve_preview_bounded(file.blake3(), max)
                    .await
                    .map(|r| r.bytes)
                    .map_err(|e| e.to_string())
            }
            Source::Origin(url) => {
                let resolver = self.resolver.as_ref();
                match resolver {
                    Some(r) => r
                        .fetch_origin_bounded(url, max, on_bytes)
                        .await
                        .map_err(|e| e.to_string()),
                    None => crate::content_store::http::HttpClient::with_defaults()
                        .map_err(|e| e.to_string())?
                        .download_with_limit(url, max, on_bytes)
                        .await
                        .map_err(|e| e.to_string()),
                }
            }
        }
    }
}

/// Free bytes on the volume holding `path`.
#[cfg(unix)]
pub fn available_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `c_path` is a valid NUL-terminated string and `stat` is a
    // writable `statvfs` the call fills in; it is read only on success.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `statvfs` returned 0, so it initialised `stat`.
    let stat = unsafe { stat.assume_init() };
    #[allow(clippy::unnecessary_cast)] // field widths differ by platform
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

/// Free bytes on the volume holding `path`.
#[cfg(target_os = "windows")]
pub fn available_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call,
    // and `free` is a writable u64 it fills in; it is read only on success.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Free bytes on the volume holding `path`: unknown on this platform, so the
/// fetch checks space only when a write fails.
#[cfg(not(any(unix, target_os = "windows")))]
pub fn available_bytes(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
impl DeviceStore {
    /// Copy `files` into the store from `plugins/builtin/`. Copied, never
    /// linked: a test that writes into an installed file must not reach the
    /// source tree.
    pub fn fill_from_source(&self, files: &[&ScreenFile]) {
        // On a device the build machine's source tree is not there: the
        // Android test runner pushes `plugins/builtin/` and names it here.
        let builtin = std::env::var_os("ALEXANDRIA_PLUGIN_SOURCE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/builtin"));
        for file in files {
            let dest = self.path_of(&file.blake3);
            if dest.exists() {
                continue;
            }
            std::fs::copy(builtin.join(&file.slug).join(&file.path), &dest)
                .expect("copy screen file into store");
            // A copy can keep the source file's date (macOS does). A downloaded
            // file is new, and garbage collection goes by age.
            std::fs::File::options()
                .write(true)
                .open(&dest)
                .and_then(|copy| copy.set_modified(std::time::SystemTime::now()))
                .expect("date the store file now");
            set_read_only(&dest).expect("store files are read-only");
        }
    }
}

/// A device store for tests holding every indexed screen file of this
/// build, copied from `plugins/builtin/`. Shared by the whole
/// test binary.
#[cfg(test)]
pub fn test_store() -> &'static DeviceStore {
    static STORE: std::sync::LazyLock<DeviceStore> = std::sync::LazyLock::new(|| {
        let dir = tempfile::TempDir::new().expect("temp dir").keep();
        let store = DeviceStore::open(&dir).expect("open test store");
        let all: Vec<&ScreenFile> = screen_index::all().iter().collect();
        store.fill_from_source(&all);
        store
    });
    &STORE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::manager::{ProfileId, ProfilePaths};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tempfile::TempDir;

    fn screen(path: &str, bytes: &[u8]) -> ScreenFile {
        ScreenFile {
            plugin_id: "did:key:z6MkTest#demo".into(),
            version: "1.0.0".into(),
            slug: "demo".into(),
            path: path.into(),
            blake3: blake3::hash(bytes).to_hex().to_string(),
            size: bytes.len() as u64,
        }
    }

    /// A fake: each source serves fixed bytes per hash; every request is
    /// recorded in order.
    #[derive(Default)]
    struct Fake {
        peers: HashMap<String, Vec<u8>>,
        origins: Vec<(String, HashMap<String, Vec<u8>>)>,
        tried: Mutex<Vec<(String, Source)>>,
    }

    impl Fake {
        fn tried(&self) -> Vec<(String, Source)> {
            self.tried.lock().unwrap().clone()
        }
    }

    impl ReleaseFileSources for Fake {
        fn candidates(&self, file: &dyn ReleaseFile) -> Vec<Source> {
            let mut out = vec![Source::Peers];
            out.extend(
                self.origins
                    .iter()
                    .map(|(origin, _)| Source::Origin(format!("{origin}/{}", file.blake3()))),
            );
            out
        }

        async fn get(
            &self,
            source: &Source,
            file: &dyn ReleaseFile,
            _on_bytes: OnBytes<'_>,
        ) -> Result<Vec<u8>, String> {
            self.tried
                .lock()
                .unwrap()
                .push((file.name().to_string(), source.clone()));
            let held = match source {
                Source::Peers => self.peers.get(file.blake3()),
                Source::Origin(url) => self
                    .origins
                    .iter()
                    .find(|(origin, _)| url.starts_with(origin.as_str()))
                    .and_then(|(_, files)| files.get(file.blake3())),
                Source::Disk(_) => None,
            };
            held.cloned().ok_or_else(|| "not held".into())
        }
    }

    fn store(dir: &TempDir) -> DeviceStore {
        DeviceStore::open_with_space_probe(dir.path(), Arc::new(|_: &Path| None)).unwrap()
    }

    #[tokio::test]
    async fn progress_counts_the_bytes_downloaded_out_of_those_missing() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let held = screen("ui/held.js", b"held");
        let a = screen("ui/a.js", b"aaa");
        let b = screen("ui/b.js", b"bbbbb");
        store.put(&held.blake3, b"held").unwrap();
        let fake = Fake {
            peers: HashMap::from([
                (a.blake3.clone(), b"aaa".to_vec()),
                (b.blake3.clone(), b"bbbbb".to_vec()),
            ]),
            ..Fake::default()
        };
        let seen = Mutex::new(Vec::new());

        fetch_files_with_progress(&store, &[&held, &a, &b], &fake, |done, total| {
            seen.lock().unwrap().push((done, total))
        })
        .await
        .unwrap();

        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.first(), Some(&(0, 8)));
        assert_eq!(seen.last(), Some(&(8, 8)));
        assert_eq!(seen.len(), 3);
    }

    #[tokio::test]
    async fn a_peer_is_tried_before_the_origin() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let file = screen("ui/app.js", b"app");
        let fake = Fake {
            peers: HashMap::from([(file.blake3.clone(), b"app".to_vec())]),
            origins: vec![(
                "https://origin.example".into(),
                HashMap::from([(file.blake3.clone(), b"app".to_vec())]),
            )],
            ..Fake::default()
        };

        let report = fetch_files(&store, &[&file], &fake).await.unwrap();

        assert_eq!(report.fetched, 1);
        assert_eq!(fake.tried(), vec![("ui/app.js".into(), Source::Peers)]);
        assert_eq!(std::fs::read(store.path_of(&file.blake3)).unwrap(), b"app");
    }

    #[tokio::test]
    async fn origins_are_tried_in_order_when_peers_lack_the_file() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let file = screen("ui/app.js", b"app");
        let fake = Fake {
            origins: vec![
                ("https://first.example".into(), HashMap::new()),
                (
                    "https://second.example".into(),
                    HashMap::from([(file.blake3.clone(), b"app".to_vec())]),
                ),
            ],
            ..Fake::default()
        };

        fetch_files(&store, &[&file], &fake).await.unwrap();

        let sources: Vec<Source> = fake.tried().into_iter().map(|(_, s)| s).collect();
        assert_eq!(
            sources,
            vec![
                Source::Peers,
                Source::Origin(format!("https://first.example/{}", file.blake3)),
                Source::Origin(format!("https://second.example/{}", file.blake3)),
            ]
        );
        assert!(store.has(&file));
    }

    #[tokio::test]
    async fn bytes_that_do_not_match_the_hash_are_refused() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let file = screen("ui/app.js", b"app");
        // A peer serves tampered bytes of the same length; the origin serves
        // the real file.
        let fake = Fake {
            peers: HashMap::from([(file.blake3.clone(), b"apq".to_vec())]),
            origins: vec![(
                "https://origin.example".into(),
                HashMap::from([(file.blake3.clone(), b"app".to_vec())]),
            )],
            ..Fake::default()
        };
        fetch_files(&store, &[&file], &fake).await.unwrap();
        assert_eq!(std::fs::read(store.path_of(&file.blake3)).unwrap(), b"app");

        // Nobody serves the real bytes: refused, nothing stored.
        let other = screen("ui/other.js", b"other");
        let liars = Fake {
            peers: HashMap::from([(other.blake3.clone(), b"0ther".to_vec())]),
            ..Fake::default()
        };
        let error = fetch_files(&store, &[&other], &liars).await.unwrap_err();
        assert_eq!(
            error,
            FilesError::Unavailable {
                path: "ui/other.js".into(),
                blake3: other.blake3.clone(),
            }
        );
        assert!(!store.path_of(&other.blake3).exists());
        assert!(!store.partial_path(&other.blake3).exists());
    }

    #[tokio::test]
    async fn a_resumed_fetch_skips_present_files_and_restarts_partial_ones() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let done = screen("ui/done.js", b"done");
        let partial = screen("ui/partial.js", b"partial file");
        std::fs::write(store.path_of(&done.blake3), b"done").unwrap();
        std::fs::write(store.partial_path(&partial.blake3), b"partial").unwrap();
        let fake = Fake {
            peers: HashMap::from([
                (done.blake3.clone(), b"done".to_vec()),
                (partial.blake3.clone(), b"partial file".to_vec()),
            ]),
            ..Fake::default()
        };

        let report = fetch_files(&store, &[&done, &partial], &fake)
            .await
            .unwrap();

        assert_eq!(
            report,
            FetchReport {
                fetched: 1,
                skipped: 1,
                bytes: partial.size,
            }
        );
        assert_eq!(fake.tried(), vec![("ui/partial.js".into(), Source::Peers)]);
        assert_eq!(
            std::fs::read(store.path_of(&partial.blake3)).unwrap(),
            b"partial file"
        );
        assert!(!store.partial_path(&partial.blake3).exists());
    }

    #[tokio::test]
    async fn two_profiles_installing_the_same_plugin_store_its_files_once() {
        let app = TempDir::new().unwrap();
        let store = store(&app);
        let files = [
            screen("ui/index.html", b"<html>"),
            screen("ui/app.js", b"app"),
        ];
        let refs: Vec<&ScreenFile> = files.iter().collect();
        let fake = Fake {
            peers: HashMap::from([
                (files[0].blake3.clone(), b"<html>".to_vec()),
                (files[1].blake3.clone(), b"app".to_vec()),
            ]),
            ..Fake::default()
        };

        let mut plugin_dirs = Vec::new();
        for _ in 0..2 {
            let paths = ProfilePaths::for_id(app.path(), &ProfileId::new());
            paths.ensure_dirs().unwrap();
            let dest = paths.plugins_dir.join("cid");
            fetch_files(&store, &refs, &fake).await.unwrap();
            store.link_into(&refs, &dest).unwrap();
            plugin_dirs.push(dest);
        }

        // Fetched once: the second profile found both files in the store.
        assert_eq!(fake.tried().len(), 2);
        let stored: Vec<_> = std::fs::read_dir(app.path().join(DEVICE_STORE_DIRNAME))
            .unwrap()
            .collect();
        assert_eq!(stored.len(), 2);
        for dest in &plugin_dirs {
            assert_eq!(
                std::fs::read(dest.join("ui/index.html")).unwrap(),
                b"<html>"
            );
            assert_eq!(std::fs::read(dest.join("ui/app.js")).unwrap(), b"app");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let inode = |p: PathBuf| std::fs::metadata(p).unwrap().ino();
            let stored = inode(store.path_of(&files[1].blake3));
            for dest in &plugin_dirs {
                assert_eq!(inode(dest.join("ui/app.js")), stored);
            }
        }
    }

    #[tokio::test]
    async fn short_of_space_reports_the_extra_bytes_needed_and_fetches_nothing() {
        let dir = TempDir::new().unwrap();
        let store =
            DeviceStore::open_with_space_probe(dir.path(), Arc::new(|_: &Path| Some(10))).unwrap();
        let present = screen("ui/present.js", b"already here, not counted");
        std::fs::write(store.path_of(&present.blake3), b"already here, not counted").unwrap();
        let a = screen("ui/a.js", b"0123456789");
        let b = screen("ui/b.js", b"abcdefgh");
        let fake = Fake::default();

        let error = fetch_files(&store, &[&present, &a, &b], &fake)
            .await
            .unwrap_err();

        assert_eq!(error, FilesError::NeedSpace { needed: 8 });
        assert!(fake.tried().is_empty());
    }

    /// Peers that never answer (hints from devices that have gone away) and an
    /// origin that takes `origin_delay` a file, counting concurrent downloads.
    struct SlowPeers {
        origin: HashMap<String, Vec<u8>>,
        origin_delay: Duration,
        active: std::sync::atomic::AtomicUsize,
        most_active: std::sync::atomic::AtomicUsize,
    }

    impl ReleaseFileSources for SlowPeers {
        fn candidates(&self, file: &dyn ReleaseFile) -> Vec<Source> {
            vec![Source::Peers, Source::Origin(file.blake3().to_string())]
        }

        async fn get(
            &self,
            source: &Source,
            file: &dyn ReleaseFile,
            on_bytes: OnBytes<'_>,
        ) -> Result<Vec<u8>, String> {
            if *source == Source::Peers {
                std::future::pending::<()>().await;
            }
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.most_active.fetch_max(active, Ordering::SeqCst);
            on_bytes(file.size() / 2);
            tokio::time::sleep(self.origin_delay).await;
            self.active.fetch_sub(1, Ordering::SeqCst);
            self.origin
                .get(file.blake3())
                .cloned()
                .ok_or_else(|| "not held".into())
        }
    }

    fn slow_peers(files: &[(ScreenFile, Vec<u8>)]) -> SlowPeers {
        SlowPeers {
            origin: files
                .iter()
                .map(|(file, bytes)| (file.blake3.clone(), bytes.clone()))
                .collect(),
            origin_delay: Duration::from_millis(100),
            active: Default::default(),
            most_active: Default::default(),
        }
    }

    fn many_files(ids: std::ops::Range<u8>) -> Vec<(ScreenFile, Vec<u8>)> {
        ids.map(|i| {
            let bytes = vec![i; 100];
            (screen(&format!("ui/{i}.js"), &bytes), bytes)
        })
        .collect()
    }

    #[tokio::test]
    async fn silent_peers_cost_one_head_start_not_one_wait_per_file() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let files = many_files(0..12);
        let refs: Vec<&ScreenFile> = files.iter().map(|(file, _)| file).collect();
        let sources = slow_peers(&files);
        let started = std::time::Instant::now();

        let report = fetch_files(&store, &refs, &sources).await.unwrap();

        assert_eq!(report.fetched, 12);
        assert!(
            started.elapsed() < PEER_HEAD_START * 2,
            "took {:?}",
            started.elapsed()
        );
        let most = sources.most_active.load(Ordering::SeqCst);
        assert!((2..=PARALLEL_FILES).contains(&most), "{most} at once");
    }

    #[tokio::test]
    async fn progress_moves_while_a_file_is_still_arriving_and_never_back() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        // The download locks are process-wide and keyed by file hash.
        let files = many_files(12..15);
        let refs: Vec<&ScreenFile> = files.iter().map(|(file, _)| file).collect();
        let seen = Mutex::new(Vec::new());

        fetch_files_with_progress(&store, &refs, &slow_peers(&files), |done, total| {
            seen.lock().unwrap().push((done, total))
        })
        .await
        .unwrap();

        let seen = seen.into_inner().unwrap();
        assert!(seen.contains(&(50, 300)), "{seen:?}");
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
        assert_eq!(seen.last(), Some(&(300, 300)));
    }

    #[tokio::test]
    async fn an_activity_reopened_mid_download_does_not_download_twice() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let file = screen("ui/reopened.js", b"reopened");
        let fake = Fake {
            peers: HashMap::from([(file.blake3.clone(), b"reopened".to_vec())]),
            ..Fake::default()
        };
        // Another fetch holds the file; this one must wait for it.
        let lock = download_lock(&file.blake3);
        let held = lock.lock().await;
        let refs = [&file];
        let mut second = Box::pin(fetch_files(&store, &refs, &fake));
        assert!(futures::poll!(&mut second).is_pending());
        store.put(&file.blake3, b"reopened").unwrap();
        drop(held);

        let report = second.await.unwrap();

        assert_eq!((report.fetched, report.skipped), (0, 1));
        assert!(fake.tried().is_empty());
    }

    /// Put bytes of the right size but the wrong content where `file` belongs.
    fn store_damaged(store: &DeviceStore, file: &ScreenFile) {
        let bytes = vec![b'?'; usize::try_from(file.size).unwrap()];
        std::fs::write(store.path_of(&file.blake3), bytes).unwrap();
        assert!(store.has(file), "the size alone does not show the damage");
    }

    #[tokio::test]
    async fn a_damaged_stored_file_is_downloaded_again() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let file = screen("ui/app.js", b"app");
        store_damaged(&store, &file);
        let fake = Fake {
            peers: HashMap::from([(file.blake3.clone(), b"app".to_vec())]),
            ..Fake::default()
        };

        let report = fetch_files(&store, &[&file], &fake).await.unwrap();

        assert_eq!((report.fetched, report.skipped), (1, 0));
        let dest = dir.path().join("cid");
        store.link_into(&[&file], &dest).unwrap();
        assert_eq!(std::fs::read(dest.join("ui/app.js")).unwrap(), b"app");
    }

    #[test]
    fn link_into_keeps_the_installed_screen_when_a_stored_file_is_damaged() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let index = screen("ui/index.html", b"<new>");
        let app = screen("ui/app.js", b"new");
        store.put(&index.blake3, b"<new>").unwrap();
        store_damaged(&store, &app);
        let dest = dir.path().join("cid");
        std::fs::create_dir_all(dest.join("ui")).unwrap();
        std::fs::write(dest.join("ui/index.html"), b"<old>").unwrap();

        let error = store.link_into(&[&index, &app], &dest).unwrap_err();

        assert!(matches!(error, FilesError::Unavailable { path, .. } if path == "ui/app.js"));
        assert_eq!(std::fs::read(dest.join("ui/index.html")).unwrap(), b"<old>");
        assert!(!store.has(&app), "the next fetch downloads it again");
    }

    #[test]
    fn link_into_refuses_paths_outside_the_plugin_dir() {
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let mut file = screen("ui/app.js", b"app");
        std::fs::write(store.path_of(&file.blake3), b"app").unwrap();
        file.path = "../escape.js".into();
        assert!(store.link_into(&[&file], &dir.path().join("cid")).is_err());
    }

    #[test]
    fn debug_builds_read_the_source_tree_first() {
        let sources = ResolverSources::new(None);
        let file = screen_index::all().first().expect("the index lists files");
        let candidates = sources.candidates(file);
        if cfg!(debug_assertions) {
            assert!(matches!(&candidates[0], Source::Disk(_)));
        }
        let origins = &crate::network_profile::embedded_preprod()
            .unwrap()
            .release_file_origins;
        assert_eq!(
            candidates.last(),
            Some(&Source::Origin(format!(
                "{}/{}/{}",
                origins.last().unwrap(),
                screen_index::release_tag(),
                file.blake3
            )))
        );
    }

    #[tokio::test]
    async fn the_source_tree_serves_every_indexed_file_in_debug_builds() {
        if !cfg!(debug_assertions) {
            return;
        }
        let dir = TempDir::new().unwrap();
        let store = store(&dir);
        let files: Vec<&ScreenFile> = screen_index::all().iter().take(3).collect();
        let report = fetch_files(&store, &files, &ResolverSources::new(None))
            .await
            .unwrap();
        assert_eq!(report.fetched + report.skipped, files.len());
        assert!(files.iter().all(|f| store.has(f)));
    }

    #[test]
    fn the_space_probe_reads_the_volume() {
        let dir = TempDir::new().unwrap();
        if cfg!(any(unix, windows)) {
            assert!(available_bytes(dir.path()).is_some_and(|free| free > 0));
        }
    }
}
