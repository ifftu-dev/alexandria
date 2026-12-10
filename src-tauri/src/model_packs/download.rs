use super::registry::ModelFile;
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio_util::sync::CancellationToken;

const PROGRESS_STEP: u64 = 512 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("download failed for {file}: {reason}")]
    Download { file: String, reason: String },
    #[error("pack storage: {0}")]
    Io(#[from] std::io::Error),
    #[error("cancelled")]
    Cancelled,
}

pub(crate) fn file_len(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.len())
}

/// SHA-256 of a file on disk, streamed.
pub(crate) fn file_sha256(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// HTTP client for pack downloads: no overall deadline (packs are large),
/// but a stalled connection fails.
pub fn download_client() -> Result<reqwest::Client, Error> {
    crate::install_tls_provider();
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(60))
        .https_only(true)
        .build()
        .map_err(|e| Error::Download {
            file: "client".into(),
            reason: e.to_string(),
        })
}

/// Stream `file` into `dir`, verifying size and SHA-256 before it takes its
/// final name. Fails closed: on any mismatch nothing is left behind.
pub(crate) async fn download_file(
    client: &reqwest::Client,
    file: &ModelFile,
    dir: &Path,
    progress: &mut (dyn FnMut(u64) + Send),
    cancel: &CancellationToken,
) -> Result<(), Error> {
    let tmp = dir.join(format!(".{}.{}.part", file.name, uuid::Uuid::new_v4()));
    let result = fetch_to(client, file, &tmp, progress, cancel).await;
    match result {
        Ok(()) => {
            tokio::fs::rename(&tmp, dir.join(file.name)).await?;
            Ok(())
        }
        Err(error) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            Err(error)
        }
    }
}

async fn fetch_to(
    client: &reqwest::Client,
    file: &ModelFile,
    tmp: &Path,
    progress: &mut (dyn FnMut(u64) + Send),
    cancel: &CancellationToken,
) -> Result<(), Error> {
    use tokio::io::AsyncWriteExt;
    let fail = |reason: String| Error::Download {
        file: file.name.to_string(),
        reason,
    };
    let mut response = cancel
        .run_until_cancelled(client.get(file.url).send())
        .await
        .ok_or(Error::Cancelled)?
        .map_err(|e| fail(describe(&e)))?;
    if !response.status().is_success() {
        return Err(fail(format!("HTTP {}", response.status())));
    }
    if let Some(length) = response.content_length() {
        if length != file.size {
            return Err(fail(format!(
                "expected {} bytes, server offers {length}",
                file.size
            )));
        }
    }
    let mut out = tokio::fs::File::create(tmp).await?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let mut reported = 0u64;
    while let Some(chunk) = cancel
        .run_until_cancelled(response.chunk())
        .await
        .ok_or(Error::Cancelled)?
        .map_err(|e| fail(describe(&e)))?
    {
        received += chunk.len() as u64;
        if received > file.size {
            return Err(fail(format!("more than the expected {} bytes", file.size)));
        }
        hasher.update(&chunk);
        out.write_all(&chunk).await?;
        if received - reported >= PROGRESS_STEP {
            reported = received;
            progress(received);
        }
    }
    out.flush().await?;
    out.sync_all().await?;
    drop(out);
    verify(file, received, &hex::encode(hasher.finalize())).map_err(fail)?;
    progress(received);
    Ok(())
}

/// A reqwest error with its causes ("error sending request: … dns error …").
fn describe(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Size and digest check for a finished download.
pub(crate) fn verify(file: &ModelFile, received: u64, sha256: &str) -> Result<(), String> {
    if received != file.size {
        return Err(format!("expected {} bytes, received {received}", file.size));
    }
    if sha256 != file.sha256 {
        return Err(format!("SHA-256 mismatch (got {sha256})"));
    }
    Ok(())
}
