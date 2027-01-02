//! Device-wide model downloads used for on-device search and speech.
pub(crate) mod directory;
pub mod download;
pub(crate) mod meaning;
pub mod registry;
pub mod voice;

use registry::{ModelFile, PackSpec};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackState {
    Absent,
    Downloading,
    Ready,
    Damaged,
    WrongRevision,
}

#[derive(Debug, Serialize)]
pub struct PackStatus {
    pub state: PackState,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallOutcome {
    Installed,
    NeedsConsent,
    UnknownCost,
    Cancelled,
}

/// One downloadable pack: its pinned files, and what is on disk.
pub struct PackStore {
    directory: directory::PackDirectory,
    operation: tokio::sync::Mutex<()>,
    active: Mutex<Option<CancellationToken>>,
    revision: &'static str,
    files: Vec<ModelFile>,
    license: &'static [u8],
}

/// The pack that lets search work by meaning, and its loaded model.
pub struct SearchPackStore {
    memory: meaning::Memory,
    files: PackStore,
    pack: PackSpec<'static, 2>,
}

impl SearchPackStore {
    pub fn new(root: PathBuf, pack: PackSpec<'static, 2>) -> Self {
        Self {
            memory: Default::default(),
            files: PackStore::new(
                &root,
                pack.id,
                pack.revision,
                pack.files.map(|file| *file).to_vec(),
                include_bytes!("E5-LICENSE"),
            ),
            pack,
        }
    }

    pub(crate) fn offer_size_if_absent(&self) -> io::Result<Option<u64>> {
        self.files.offer_size_if_absent()
    }

    pub async fn status(&self) -> io::Result<PackStatus> {
        self.files.status().await
    }

    pub async fn install(
        &self,
        client: &reqwest::Client,
        allow_metered: bool,
        metered: impl FnOnce() -> Option<bool> + Send + 'static,
    ) -> anyhow::Result<InstallOutcome> {
        self.files
            .install(client, allow_metered, metered, &mut |_| {})
            .await
    }

    pub async fn cancel(&self) {
        self.files.cancel().await;
    }

    pub async fn remove(&self) -> io::Result<()> {
        self.files.remove().await?;
        self.unload_encoder();
        Ok(())
    }
}

impl PackStore {
    pub fn new(
        root: &Path,
        id: &str,
        revision: &'static str,
        files: Vec<ModelFile>,
        license: &'static [u8],
    ) -> Self {
        Self {
            directory: directory::PackDirectory::new(root, id),
            operation: Default::default(),
            active: Default::default(),
            revision,
            files,
            license,
        }
    }

    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Whether the pack is there to use. [`Self::status`] also checks every
    /// byte, which takes too long to ask before each use.
    pub fn installed(&self) -> bool {
        self.directory.live.join("revision").is_file()
    }

    /// Where an installed pack's files are.
    pub fn path(&self) -> &Path {
        &self.directory.live
    }

    // Opening the palette must never hash an installed graph or wait for a transfer.
    fn offer_size_if_absent(&self) -> io::Result<Option<u64>> {
        let Ok(_operation) = self.operation.try_lock() else {
            return Ok(None);
        };
        if self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
        {
            return Ok(None);
        }
        Ok((!self.directory.has_installation()?).then(|| self.size_bytes()))
    }

    async fn disk_state(&self) -> io::Result<PackState> {
        let dir = self.directory.live.clone();
        let (revision, files) = (self.revision, self.files.clone());
        tokio::task::spawn_blocking(move || inspect(&dir, revision, &files)).await?
    }

    pub async fn status(&self) -> io::Result<PackStatus> {
        let downloading = self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some();
        let state = if downloading {
            PackState::Downloading
        } else {
            let _operation = self.operation.lock().await;
            self.directory.recover()?;
            self.disk_state().await?
        };
        Ok(PackStatus {
            state,
            size_bytes: self.size_bytes(),
        })
    }

    pub async fn install(
        &self,
        client: &reqwest::Client,
        allow_metered: bool,
        metered: impl FnOnce() -> Option<bool> + Send + 'static,
        progress: &mut (dyn FnMut(u64) + Send),
    ) -> anyhow::Result<InstallOutcome> {
        let cancel = CancellationToken::new();
        let registration = {
            let mut active = self.active.lock().unwrap_or_else(|p| p.into_inner());
            anyhow::ensure!(active.is_none(), "this download is already in progress");
            *active = Some(cancel.clone());
            Transfer(self)
        };
        let _operation = self.operation.lock().await;
        let _registration = registration;
        self.directory.recover()?;
        if self.disk_state().await? == PackState::Ready {
            return Ok(InstallOutcome::Installed);
        }
        if cancel.is_cancelled() {
            return Ok(InstallOutcome::Cancelled);
        }
        if !allow_metered {
            match tokio::task::spawn_blocking(metered).await? {
                Some(false) => {}
                Some(true) => return Ok(InstallOutcome::NeedsConsent),
                None => return Ok(InstallOutcome::UnknownCost),
            }
        }
        let stage = self.directory.stage()?;
        let mut done = 0;
        for file in &self.files {
            let mut received = |bytes| progress(done + bytes);
            match download::download_file(client, file, stage.path(), &mut received, &cancel).await
            {
                Ok(()) => done += file.size,
                Err(download::Error::Cancelled) => return Ok(InstallOutcome::Cancelled),
                Err(err) => return Err(err.into()),
            }
        }
        fs::write(stage.path().join("revision"), self.revision)?;
        fs::write(stage.path().join("LICENSE"), self.license)?;
        if cancel.is_cancelled() {
            return Ok(InstallOutcome::Cancelled);
        }
        stage.publish()?;
        Ok(InstallOutcome::Installed)
    }

    fn request_cancel(&self) {
        if let Some(token) = self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            token.cancel();
        }
    }

    pub async fn cancel(&self) {
        self.request_cancel();
        let _finished = self.operation.lock().await;
    }

    pub async fn remove(&self) -> io::Result<()> {
        self.request_cancel();
        let _operation = self.operation.lock().await;
        self.directory.remove()
    }
}

struct Transfer<'a>(&'a PackStore);

impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        *self.0.active.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

fn inspect(dir: &Path, revision: &str, files: &[ModelFile]) -> io::Result<PackState> {
    if !dir.try_exists()? {
        return Ok(PackState::Absent);
    }
    match std::fs::read_to_string(dir.join("revision")) {
        Ok(rev) if rev != revision => return Ok(PackState::WrongRevision),
        Err(_) => return Ok(PackState::Damaged),
        _ => {}
    }
    for file in files {
        let path = dir.join(file.name);
        if download::file_len(&path) != Some(file.size)
            || !download::file_sha256(&path).is_ok_and(|digest| digest == file.sha256)
        {
            return Ok(PackState::Damaged);
        }
    }
    Ok(PackState::Ready)
}

#[cfg(test)]
pub(crate) mod tests;
