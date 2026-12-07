//! Extractions under way: at most one per package directory in this process,
//! shared by every caller that needs the package's files.
//!
//! - **The launch file first.** The archive's directory is read before
//!   anything is written, so the full file list is known from the start. The
//!   launching lesson's file is written first, then the rest of its folder,
//!   then everything else ([`Extractor::put_first`]). A launch opens as soon as
//!   its file has landed, and the extraction carries on behind it.
//! - **Whole files only.** Each file lands under a scratch name and is
//!   renamed into place. The scheme handler waits for a file that is in the
//!   archive but not yet written ([`Extraction::wait_for_file`]).
//! - **Complete means marked.** The package directory counts as extracted
//!   only once the last file has landed and the completion mark is written
//!   ([`super::cache`]). A directory without the mark, left by a stop or a
//!   crash, is cleared and extracted again.
//! - **Stopping.** [`stop_under`] stops every extraction under a profile's
//!   package cache between two chunks, as the profile stops; what was written
//!   is removed.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::Duration;

use alexandria_studio::package::{ExtractError, ExtractProgress, Extractor, Refusal};
use tokio::sync::watch;

use super::{cache, PackageError, LIMITS};
use crate::domain::package::PackageExtractProgress;

/// Extractions under way, by the package directory they write.
static UNDER_WAY: LazyLock<Mutex<HashMap<PathBuf, Arc<Extraction>>>> =
    LazyLock::new(Default::default);

type Subscriber = Box<dyn FnMut(PackageExtractProgress) + Send>;

/// One extraction of one package into its cache directory.
pub(crate) struct Extraction {
    hash: String,
    root: PathBuf,
    files_total: u64,
    bytes_total: u64,
    /// Every file in the archive, lower-cased; set once the archive's
    /// directory has been read.
    files: OnceLock<HashSet<String>>,
    /// Files already at their own path, lower-cased.
    landed: Mutex<HashSet<String>>,
    stop: Arc<AtomicBool>,
    state: watch::Sender<State>,
    subscribers: Mutex<Vec<Subscriber>>,
    /// The latest progress reported, repeated with the reason if it fails.
    last: Mutex<Option<PackageExtractProgress>>,
    #[cfg(test)]
    pace: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

#[derive(Debug, Clone)]
enum State {
    /// Bumped whenever a file lands or the file list becomes known.
    Running(u64),
    Done,
    Failed(Failure),
}

#[derive(Debug, Clone)]
enum Failure {
    Refused(Refusal),
    Stopped,
    Other(String),
}

impl From<Failure> for PackageError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(refusal) => PackageError::Refused(refusal),
            Failure::Stopped => {
                PackageError::Io(std::io::Error::other("the package extraction was stopped"))
            }
            Failure::Other(detail) => PackageError::Io(std::io::Error::other(detail)),
        }
    }
}

impl From<&PackageError> for Failure {
    fn from(error: &PackageError) -> Self {
        match error {
            PackageError::Refused(refusal) => Failure::Refused(refusal.clone()),
            other => Failure::Other(other.to_string()),
        }
    }
}

/// What [`begin`] found.
pub(super) enum Begun {
    /// The package directory is whole.
    Complete,
    /// Another caller's extraction is under way.
    Joined(Arc<Extraction>),
    /// This caller must start the extraction ([`Extraction::run`]), or
    /// [`Extraction::abandon`] it.
    Started(Arc<Extraction>),
}

/// Joins the extraction of `hash` under way in `cache`, or registers a new
/// one for the caller to start, unless the package is already extracted.
pub(super) fn begin(cache: &Path, hash: &str, files_total: u64, bytes_total: u64) -> Begun {
    let root = cache::extracted_path(cache, hash);
    let mut under_way = UNDER_WAY.lock().expect("extraction registry lock poisoned");
    if let Some(extraction) = under_way.get(&root) {
        return Begun::Joined(extraction.clone());
    }
    // Checked under the lock: a finishing extraction writes the mark before
    // it leaves the registry, so one of the two is always seen.
    if cache::is_extracted(cache, hash) {
        return Begun::Complete;
    }
    let (state, _) = watch::channel(State::Running(0));
    let extraction = Arc::new(Extraction {
        hash: hash.to_string(),
        root: root.clone(),
        files_total,
        bytes_total,
        files: OnceLock::new(),
        landed: Mutex::default(),
        stop: Arc::default(),
        state,
        subscribers: Mutex::default(),
        last: Mutex::default(),
        #[cfg(test)]
        pace: Mutex::new(test_hooks::take_pace(&root)),
    });
    #[cfg(test)]
    test_hooks::count_start(&root);
    under_way.insert(root, extraction.clone());
    Begun::Started(extraction)
}

/// Whether an extraction of `hash` is under way in `cache`.
pub(super) fn is_under_way(cache: &Path, hash: &str) -> bool {
    UNDER_WAY
        .lock()
        .expect("extraction registry lock poisoned")
        .contains_key(&cache::extracted_path(cache, hash))
}

/// Stops every extraction under `cache_dir` and waits until each has stopped
/// and removed what it wrote. Scoping to the stopping profile's cache keeps
/// parallel tests (and any concurrent profile teardown) from cancelling another
/// profile's extractions.
pub async fn stop_under(cache_dir: &Path) {
    let under_way: Vec<Arc<Extraction>> = UNDER_WAY
        .lock()
        .expect("extraction registry lock poisoned")
        .iter()
        .filter(|(root, _)| root.starts_with(cache_dir))
        .map(|(_, extraction)| Arc::clone(extraction))
        .collect();
    for extraction in &under_way {
        extraction.stop();
    }
    for extraction in under_way {
        let _ = extraction.wait_done().await;
    }
}

impl Extraction {
    /// Adds a progress callback, called on the extraction's thread after
    /// each file and about once per MiB inside a large one.
    pub(super) fn subscribe(&self, progress: impl FnMut(PackageExtractProgress) + Send + 'static) {
        self.subscribers
            .lock()
            .expect("extraction subscribers lock poisoned")
            .push(Box::new(progress));
    }

    /// Writes the package from `archive`, `first` first, and deletes the
    /// archive afterwards when it is a `scratch` copy. Blocking: run it on a
    /// blocking thread. Leaves the registry when done, either way.
    pub(super) fn run(&self, cache: &Path, archive: &Path, scratch: bool, first: Option<&str>) {
        // A panic while writing (or in a subscriber) still ends the
        // extraction: left running, it would hold every later launch of the
        // package and the profile's stop for ever.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.write(cache, archive, first)
        }))
        .unwrap_or_else(|_| {
            Err(PackageError::Io(std::io::Error::other(
                "the package extraction failed unexpectedly",
            )))
        });
        if scratch {
            let _ = std::fs::remove_file(archive);
        }
        let outcome = match outcome {
            Ok(()) => cache::mark_complete(cache, &self.hash).map_err(PackageError::from),
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => self.finish(State::Done),
            Err(error) => {
                if let Err(clear) =
                    cache::retire(cache, &self.hash).and_then(|_| cache::empty_trash(cache))
                {
                    log::warn!("could not clear a stopped package extraction: {clear}");
                }
                let failure = if self.stop.load(Ordering::Relaxed) {
                    Failure::Stopped
                } else {
                    Failure::from(&error)
                };
                self.finish(State::Failed(failure));
            }
        }
    }

    /// Gives up an extraction that never started, such as one whose archive
    /// could not be copied out of the store.
    pub(super) fn abandon(&self, error: &PackageError) {
        self.finish(State::Failed(Failure::from(error)));
    }

    fn write(&self, cache: &Path, archive: &Path, first: Option<&str>) -> Result<(), PackageError> {
        // A directory without the completion mark is what a stopped or
        // crashed extraction left; it is never served as it is.
        if self.root.exists() {
            cache::retire(cache, &self.hash)?;
            cache::empty_trash(cache)?;
        }
        let file = File::open(archive)?;
        let mut extractor = Extractor::open(file, &self.root, &LIMITS).map_err(from_extract)?;
        if let Some(first) = first {
            extractor.put_first(first);
        }
        extractor.stop_when(self.stop.clone());
        let files = extractor.pending().map(str::to_lowercase).collect();
        let _ = self.files.set(files);
        self.state.send_modify(bump);

        let mut written = 0u64;
        loop {
            if written > 0 {
                #[cfg(test)]
                self.wait_for_pace();
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err(from_extract(ExtractError::Stopped));
            }
            let next = extractor
                .write_next(&mut |step| self.report(step))
                .map_err(from_extract)?;
            let Some(path) = next else {
                return Ok(());
            };
            self.landed
                .lock()
                .expect("extraction landed lock poisoned")
                .insert(path.to_lowercase());
            self.state.send_modify(bump);
            written += 1;
        }
    }

    fn report(&self, step: &ExtractProgress<'_>) {
        let report = PackageExtractProgress {
            hash: self.hash.clone(),
            files_done: step.files_done,
            files_total: self.files_total,
            bytes_done: step.bytes_done,
            bytes_total: self.bytes_total,
            failed: None,
        };
        *self.last.lock().expect("extraction progress lock poisoned") = Some(report.clone());
        for subscriber in self
            .subscribers
            .lock()
            .expect("extraction subscribers lock poisoned")
            .iter_mut()
        {
            subscriber(report.clone());
        }
    }

    fn finish(&self, state: State) {
        let mut under_way = UNDER_WAY.lock().expect("extraction registry lock poisoned");
        if under_way
            .get(&self.root)
            .is_some_and(|extraction| std::ptr::eq(Arc::as_ptr(extraction), self))
        {
            under_way.remove(&self.root);
        }
        drop(under_way);
        let failed = match &state {
            State::Failed(Failure::Stopped) | State::Running(_) | State::Done => None,
            State::Failed(failure) => Some(PackageError::from(failure.clone()).to_string()),
        };
        self.state.send_replace(state);
        // Poisoned only by a subscriber that panicked, which `run` caught.
        let subscribers = std::mem::take(
            &mut *self
                .subscribers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        // A failure is the last report: a launch that opened before it
        // tells the learner the package stopped unpacking.
        if let Some(failed) = failed {
            let last = self
                .last
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let report = PackageExtractProgress {
                failed: Some(failed),
                ..last.unwrap_or(PackageExtractProgress {
                    hash: self.hash.clone(),
                    files_done: 0,
                    files_total: self.files_total,
                    bytes_done: 0,
                    bytes_total: self.bytes_total,
                    failed: None,
                })
            };
            for mut subscriber in subscribers {
                let report = report.clone();
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    subscriber(report)
                }));
            }
        }
    }

    /// Asks the extraction to stop between two chunks; what it wrote is
    /// removed.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether the extraction is still writing.
    pub(crate) fn is_running(&self) -> bool {
        matches!(*self.state.borrow(), State::Running(_))
    }

    /// Waits until the whole package has landed.
    pub(crate) async fn wait_done(&self) -> Result<(), PackageError> {
        let mut state = self.state.subscribe();
        loop {
            let now = state.borrow_and_update().clone();
            match now {
                State::Done => return Ok(()),
                State::Failed(failure) => return Err(failure.into()),
                State::Running(_) => {}
            }
            if state.changed().await.is_err() {
                return Err(Failure::Stopped.into());
            }
        }
    }

    /// Waits until the file at `path` (a request path inside the package)
    /// has landed and returns true, or returns false: at once when the
    /// archive holds no such file, when the extraction fails, or once
    /// `limit` has passed. Case is ignored, as the archive's own check of
    /// its names ignores it.
    pub(crate) async fn wait_for_file(&self, path: &str, limit: Option<Duration>) -> bool {
        let Some(key) = archive_key(path) else {
            return false;
        };
        let mut state = self.state.subscribe();
        let wait = async {
            loop {
                let now = state.borrow_and_update().clone();
                match now {
                    State::Done => return true,
                    State::Failed(_) => return false,
                    State::Running(_) => {}
                }
                if let Some(files) = self.files.get() {
                    if !files.contains(&key) {
                        return false;
                    }
                    if self
                        .landed
                        .lock()
                        .expect("extraction landed lock poisoned")
                        .contains(&key)
                    {
                        return true;
                    }
                }
                if state.changed().await.is_err() {
                    return false;
                }
            }
        };
        match limit {
            Some(limit) => tokio::time::timeout(limit, wait).await.unwrap_or(false),
            None => wait.await,
        }
    }

    #[cfg(test)]
    fn wait_for_pace(&self) {
        let mut pace = self.pace.lock().expect("extraction pace lock poisoned");
        if let Some(receiver) = pace.as_ref() {
            if receiver.recv().is_err() {
                *pace = None;
            }
        }
    }
}

fn bump(state: &mut State) {
    if let State::Running(count) = state {
        *count += 1;
    }
}

fn from_extract(error: ExtractError) -> PackageError {
    match error {
        ExtractError::Refused(refusal) => PackageError::Refused(refusal),
        ExtractError::Io(error) => PackageError::Io(error),
        ExtractError::TargetNotEmpty => PackageError::Io(std::io::Error::other(
            "the directory to extract into is not empty",
        )),
        ExtractError::Stopped => {
            PackageError::Io(std::io::Error::other("the package extraction was stopped"))
        }
    }
}

/// A request path as the archive's file list keys it: `/`-separated plain
/// names, lower-cased. `None` for a path that climbs out.
fn archive_key(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part),
        }
    }
    Some(parts.join("/").to_lowercase())
}

#[cfg(test)]
pub(crate) mod test_hooks {
    //! Lets a test hold an extraction after its first file and count how
    //! many extractions of a package directory started.

    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{LazyLock, Mutex};

    static PACES: LazyLock<Mutex<HashMap<PathBuf, Receiver<()>>>> = LazyLock::new(Default::default);
    static STARTS: LazyLock<Mutex<HashMap<PathBuf, usize>>> = LazyLock::new(Default::default);

    /// The next extraction of `hash` in `cache` writes its first file, then
    /// one more file for each message sent, until the sender is dropped.
    pub(crate) fn pace(cache: &Path, hash: &str) -> Sender<()> {
        let (sender, receiver) = channel();
        PACES
            .lock()
            .unwrap()
            .insert(super::cache::extracted_path(cache, hash), receiver);
        sender
    }

    /// How many extractions of `hash` in `cache` have started.
    pub(crate) fn starts(cache: &Path, hash: &str) -> usize {
        STARTS
            .lock()
            .unwrap()
            .get(&super::cache::extracted_path(cache, hash))
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn take_pace(root: &Path) -> Option<Receiver<()>> {
        PACES.lock().unwrap().remove(root)
    }

    pub(super) fn count_start(root: &Path) {
        *STARTS
            .lock()
            .unwrap()
            .entry(root.to_path_buf())
            .or_default() += 1;
    }
}
