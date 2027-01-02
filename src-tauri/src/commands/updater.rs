//! Cross-platform update checks and hybrid-signed desktop update installation.
//!
//! Desktop updates require **three** signatures before installation:
//! 1. Tauri's built-in minisign (Ed25519) signature embedded in `latest.json`,
//!    verified by `tauri-plugin-updater` during [`tauri_plugin_updater::Update::download`].
//! 2. A detached `HashSLH-DSA-SHA2-192s` (FIPS 205) signature published
//!    alongside each update artifact at `<artifact_url>.slhdsa.sig`, fetched
//!    over HTTPS and verified over the exact downloaded bytes before
//!    [`tauri_plugin_updater::Update::install`] is ever invoked.
//! 3. A detached release signature by the same key at
//!    `<artifact_url>.release.slhdsa.sig`, over the version the updater offered,
//!    the updater platform this build was compiled for and the SHA-512 of the
//!    downloaded bytes.
//!
//! The updater plugin offers a version only when it is newer than the running
//! one, and the version shown to the user is the one checked here.
//!
//! Verification fails closed: an unconfigured pinned public key, a missing
//! signature file (HTTP 404), an HTTPS downgrade, invalid encoding, a wrong key,
//! tampered artifact bytes, or an artifact of another version or platform all
//! refuse installation with an error.
//!
//! On mobile (iOS/Android), app stores forbid self-updating binaries, so
//! [`fetch_update_manifest`] fetches `latest.json` via Rust (`reqwest`, since
//! the webview CSP blocks direct fetches to GitHub) to surface a manual-update
//! notice linking to the releases page.

use std::sync::Mutex;
use std::time::Duration;

#[cfg(desktop)]
use alexandria_update_sign::pinned_public_key;
use alexandria_update_sign::{
    verify_bytes, verify_release, UpdatePublicKey, UpdateRelease, DETACHED_SIG_SUFFIX,
    MAX_SIG_FILE_BYTES, RELEASE_SIG_SUFFIX,
};
use serde::Serialize;
#[cfg(desktop)]
use tauri::Emitter;
#[cfg(desktop)]
use tauri_plugin_updater::UpdaterExt;
use url::Url;

/// The published updater manifest URL (mirrors `tauri.conf.json` → updater
/// endpoints). GitHub resolves `releases/latest/download/...` to the current
/// non-prerelease "latest" release.
const MANIFEST_URL: &str =
    "https://github.com/ifftu-dev/alexandria/releases/latest/download/latest.json";

/// The human-facing releases page a mobile user is sent to (there is no
/// in-app install path on mobile).
const RELEASES_URL: &str = "https://github.com/ifftu-dev/alexandria/releases/latest";

/// Tauri event name emitted while downloading a desktop update.
#[cfg(desktop)]
const UPDATE_PROGRESS_EVENT: &str = "app-update-progress";

/// Timeout for fetching a detached signature file (~21.7 KiB).
const DETACHED_SIG_TIMEOUT: Duration = Duration::from_secs(30);

/// Holds the pending desktop update discovered by [`check_desktop_update`] so
/// [`install_desktop_update`] can download, verify every signature, and install
/// it entirely on the Rust side without exposing raw `tauri-plugin-updater` IPC
/// to the webview.
#[derive(Default)]
pub struct PendingUpdateState {
    #[cfg(desktop)]
    pending: Mutex<Option<tauri_plugin_updater::Update>>,
    #[cfg(not(desktop))]
    _mobile: Mutex<()>,
}

#[derive(Debug, Serialize)]
pub struct UpdateManifestInfo {
    /// Version string from the manifest (e.g. `"0.4.5-alpha"`).
    pub version: String,
    /// Release notes, if the manifest carries any.
    pub notes: String,
    /// Where to send the user to download it manually (mobile has no
    /// self-install path).
    pub releases_url: String,
}

#[derive(Debug, Serialize)]
pub struct DesktopUpdateInfo {
    /// Version announced by `latest.json`.
    pub version: String,
    /// Currently running application version.
    pub current_version: String,
    /// Release notes, if present.
    pub body: Option<String>,
}

#[cfg(desktop)]
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum DesktopUpdateProgress {
    Started { content_length: Option<u64> },
    Progress { chunk_length: usize },
    Finished,
}

/// The release an offered update has to be: the version the updater offered, on
/// the platform this build was compiled for. The platform never comes from the
/// manifest.
#[cfg(desktop)]
fn offered_release(offered_version: &str) -> Result<UpdateRelease, String> {
    let platform = tauri_plugin_updater::target()
        .ok_or_else(|| "refusing update: this platform has no updates".to_string())?;
    UpdateRelease::new(offered_version, &platform).map_err(|e| format!("refusing update: {e}"))
}

/// Derive the deterministic detached signature URL `<artifact_url><suffix>`.
///
/// Fails closed if `require_https` is set and the artifact URL is not HTTPS, or
/// if the artifact URL does not point to a concrete filename path.
pub fn detached_signature_url(
    artifact_url: &Url,
    suffix: &str,
    require_https: bool,
) -> Result<Url, String> {
    if require_https && artifact_url.scheme() != "https" {
        return Err(format!(
            "refusing update: artifact URL must use HTTPS (got `{}`)",
            artifact_url.scheme()
        ));
    }

    let path = artifact_url.path();
    if path.is_empty() || path.ends_with('/') {
        return Err(format!(
            "refusing update: artifact URL `{artifact_url}` has no filename"
        ));
    }

    let mut sig_url = artifact_url.clone();
    sig_url.set_path(&format!("{path}{suffix}"));
    sig_url.set_query(None);
    sig_url.set_fragment(None);
    Ok(sig_url)
}

/// Build an HTTP client for fetching detached signature files.
///
/// When `require_https` is true, redirects that attempt to downgrade from HTTPS
/// to any other scheme are rejected.
pub fn build_signature_http_client(require_https: bool) -> Result<reqwest::Client, String> {
    crate::install_tls_provider();

    let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects while fetching detached SLH-DSA signature");
        }
        if require_https && attempt.url().scheme() != "https" {
            return attempt.error("refusing non-HTTPS redirect for detached SLH-DSA signature");
        }
        attempt.follow()
    });

    reqwest::Client::builder()
        .timeout(DETACHED_SIG_TIMEOUT)
        .redirect(redirect_policy)
        .build()
        .map_err(|e| format!("failed to build HTTP client for detached SLH-DSA signature: {e}"))
}

/// Fetch `<artifact_url><suffix>`, a text file of at most [`MAX_SIG_FILE_BYTES`].
async fn fetch_detached_signature(
    client: &reqwest::Client,
    artifact_url: &Url,
    suffix: &str,
    require_https: bool,
) -> Result<String, String> {
    let sig_url = detached_signature_url(artifact_url, suffix, require_https)?;

    let mut resp = client.get(sig_url.clone()).send().await.map_err(|e| {
        format!("refusing update: failed to fetch detached SLH-DSA signature from {sig_url}: {e}")
    })?;

    if !resp.status().is_success() {
        return Err(format!(
            "refusing update: detached SLH-DSA signature missing or unreachable at {sig_url} (HTTP {})",
            resp.status().as_u16()
        ));
    }

    if let Some(len) = resp.content_length() {
        if len > MAX_SIG_FILE_BYTES as u64 {
            return Err(format!(
                "refusing update: detached SLH-DSA signature at {sig_url} exceeds maximum size ({len} > {MAX_SIG_FILE_BYTES} bytes)"
            ));
        }
    }

    let mut raw_sig = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        format!("refusing update: failed to read detached SLH-DSA signature body: {e}")
    })? {
        if raw_sig.len().saturating_add(chunk.len()) > MAX_SIG_FILE_BYTES {
            return Err(format!(
                "refusing update: detached SLH-DSA signature at {sig_url} exceeds maximum size ({MAX_SIG_FILE_BYTES} bytes)"
            ));
        }
        raw_sig.extend_from_slice(&chunk);
    }

    String::from_utf8(raw_sig)
        .map_err(|e| format!("refusing update: detached SLH-DSA signature is not valid UTF-8: {e}"))
}

/// Fetch both detached signatures of an artifact and verify them against
/// `pubkey`: the one over `artifact_bytes`, and the one saying these bytes are
/// `release`.
pub async fn fetch_and_verify_detached_signatures(
    client: &reqwest::Client,
    artifact_url: &Url,
    artifact_bytes: &[u8],
    release: &UpdateRelease,
    pubkey: &UpdatePublicKey,
    require_https: bool,
) -> Result<(), String> {
    let sig =
        fetch_detached_signature(client, artifact_url, DETACHED_SIG_SUFFIX, require_https).await?;
    verify_bytes(artifact_bytes, &sig, pubkey).map_err(|e| format!("refusing update: {e}"))?;

    let sig =
        fetch_detached_signature(client, artifact_url, RELEASE_SIG_SUFFIX, require_https).await?;
    verify_release(&mut &*artifact_bytes, release, &sig, pubkey)
        .map_err(|e| format!("refusing update: {e}"))
}

/// Verify both detached `SLH-DSA-SHA2-192s` signatures of `artifact_bytes` and
/// invoke `install` **only** if verification succeeds.
pub async fn verify_detached_and_install<F>(
    client: &reqwest::Client,
    artifact_url: &Url,
    artifact_bytes: &[u8],
    release: &UpdateRelease,
    pubkey: &UpdatePublicKey,
    require_https: bool,
    install: F,
) -> Result<(), String>
where
    F: FnOnce(&[u8]) -> Result<(), String>,
{
    fetch_and_verify_detached_signatures(
        client,
        artifact_url,
        artifact_bytes,
        release,
        pubkey,
        require_https,
    )
    .await?;
    install(artifact_bytes)
}

/// Check for an available desktop update via `tauri-plugin-updater` and store
/// the pending handle in Rust-managed state.
#[tauri::command]
pub async fn check_desktop_update(
    #[cfg_attr(not(desktop), allow(unused_variables))] app: tauri::AppHandle,
    #[cfg_attr(not(desktop), allow(unused_variables))] pending: tauri::State<
        '_,
        PendingUpdateState,
    >,
) -> Result<Option<DesktopUpdateInfo>, String> {
    #[cfg(not(desktop))]
    {
        Ok(None)
    }

    #[cfg(desktop)]
    {
        crate::install_tls_provider();

        let updater = app
            .updater()
            .map_err(|e| format!("updater initialization failed: {e}"))?;
        let update = updater
            .check()
            .await
            .map_err(|e| format!("update check failed: {e}"))?;

        let info = update.as_ref().map(|u| DesktopUpdateInfo {
            version: u.version.clone(),
            current_version: u.current_version.clone(),
            body: u.body.clone(),
        });

        *pending.pending.lock().unwrap() = update;
        Ok(info)
    }
}

/// Download the pending desktop update, verify Tauri's minisign (Ed25519)
/// signature and both detached `SLH-DSA-SHA2-192s` signatures over the
/// downloaded bytes, and install only when all pass.
#[tauri::command]
pub async fn install_desktop_update(
    #[cfg_attr(not(desktop), allow(unused_variables))] app: tauri::AppHandle,
    #[cfg_attr(not(desktop), allow(unused_variables))] pending: tauri::State<
        '_,
        PendingUpdateState,
    >,
) -> Result<(), String> {
    #[cfg(not(desktop))]
    {
        Err("In-app updates are only supported on desktop.".to_string())
    }

    #[cfg(desktop)]
    {
        // Fail closed immediately before downloading anything if the pinned
        // SLH-DSA-SHA2-192s public key has not been provisioned in this build.
        let pubkey = pinned_public_key().map_err(|e| format!("refusing update: {e}"))?;

        let update = pending
            .pending
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "no pending desktop update; check for updates first".to_string())?;

        // Validate the offered release and the detached signature URL before
        // spending bandwidth on the artifact download.
        let release = offered_release(&update.version)?;
        let _ = detached_signature_url(&update.download_url, DETACHED_SIG_SUFFIX, true)?;
        let sig_client = build_signature_http_client(true)?;

        // 1. Download artifact and verify Tauri's classical minisign signature.
        let app_for_progress = app.clone();
        let app_for_finish = app.clone();
        let mut first_chunk = true;
        let bytes = update
            .download(
                move |chunk_length, content_length| {
                    if first_chunk {
                        first_chunk = false;
                        let _ = app_for_progress.emit(
                            UPDATE_PROGRESS_EVENT,
                            DesktopUpdateProgress::Started { content_length },
                        );
                    }
                    let _ = app_for_progress.emit(
                        UPDATE_PROGRESS_EVENT,
                        DesktopUpdateProgress::Progress { chunk_length },
                    );
                },
                move || {
                    let _ =
                        app_for_finish.emit(UPDATE_PROGRESS_EVENT, DesktopUpdateProgress::Finished);
                },
            )
            .await
            .map_err(|e| format!("update download or minisign verification failed: {e}"))?;

        // 2. Fetch both detached signatures and verify SLH-DSA-SHA2-192s over
        //    the exact downloaded bytes, and that they are the offered version
        //    for this platform, before calling `update.install`.
        verify_detached_and_install(
            &sig_client,
            &update.download_url,
            &bytes,
            &release,
            &pubkey,
            true,
            |verified_bytes| {
                update
                    .install(verified_bytes)
                    .map_err(|e| format!("update installation failed: {e}"))
            },
        )
        .await?;

        *pending.pending.lock().unwrap() = None;
        Ok(())
    }
}

/// Fetch the published updater manifest and return its version. Returns `Ok(None)`
/// when the manifest can't be reached or parsed — a best-effort check must never
/// surface an error to the user (they simply see no update notice).
#[tauri::command]
pub async fn fetch_update_manifest() -> Result<Option<UpdateManifestInfo>, String> {
    crate::install_tls_provider();

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            log::warn!("update check: client build failed: {e}");
            return Ok(None);
        }
    };

    let resp = match client.get(MANIFEST_URL).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            log::debug!("update check: manifest status {}", r.status());
            return Ok(None);
        }
        Err(e) => {
            log::debug!("update check: fetch failed: {e}");
            return Ok(None);
        }
    };

    let value: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            log::debug!("update check: manifest not JSON: {e}");
            return Ok(None);
        }
    };

    let Some(version) = value.get("version").and_then(|v| v.as_str()) else {
        return Ok(None);
    };

    Ok(Some(UpdateManifestInfo {
        version: version.to_string(),
        notes: value
            .get("notes")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        releases_url: RELEASES_URL.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use alexandria_update_sign::{
        format_detached_signature, parse_detached_signature, UpdateSecretKey,
    };
    use http_body_util::Full;
    use hyper::body::Bytes;
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper::{Request, Response, StatusCode};
    use hyper_util::rt::TokioIo;
    use tokio::net::TcpListener;

    async fn spawn_fixture_server(
        routes: HashMap<String, (StatusCode, Vec<u8>)>,
    ) -> (Url, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let routes = Arc::new(routes);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let routes = Arc::clone(&routes);
                tokio::spawn(async move {
                    let io = TokioIo::new(stream);
                    let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                        let routes = Arc::clone(&routes);
                        async move {
                            let resp = match routes.get(req.uri().path()) {
                                Some((status, body)) => Response::builder()
                                    .status(*status)
                                    .body(Full::new(Bytes::from(body.clone())))
                                    .unwrap(),
                                None => Response::builder()
                                    .status(StatusCode::NOT_FOUND)
                                    .body(Full::new(Bytes::from_static(b"not found")))
                                    .unwrap(),
                            };
                            Ok::<_, Infallible>(resp)
                        }
                    });
                    let _ = http1::Builder::new().serve_connection(io, svc).await;
                });
            }
        });

        let base = Url::parse(&format!("http://{addr}/releases/Alexandria-1.0.0.AppImage"))
            .expect("fixture url");
        (base, handle)
    }

    const RELEASE_SIG_PATH: &str = "/releases/Alexandria-1.0.0.AppImage.release.slhdsa.sig";

    fn release() -> UpdateRelease {
        UpdateRelease::new("1.0.0", "linux-x86_64").expect("release")
    }

    #[test]
    fn detached_signature_url_derivation_and_https_gate() {
        let https_url = Url::parse(
            "https://github.com/ifftu-dev/alexandria/releases/download/v0.12.0/Alexandria.app.tar.gz",
        )
        .unwrap();
        let sig_url = detached_signature_url(&https_url, DETACHED_SIG_SUFFIX, true).unwrap();
        assert_eq!(
            sig_url.as_str(),
            "https://github.com/ifftu-dev/alexandria/releases/download/v0.12.0/Alexandria.app.tar.gz.slhdsa.sig"
        );

        let http_url = Url::parse("http://example.com/Alexandria.app.tar.gz").unwrap();
        assert!(detached_signature_url(&http_url, DETACHED_SIG_SUFFIX, true).is_err());
        assert!(detached_signature_url(&http_url, DETACHED_SIG_SUFFIX, false).is_ok());

        let trailing_slash = Url::parse("https://example.com/releases/").unwrap();
        assert!(detached_signature_url(&trailing_slash, DETACHED_SIG_SUFFIX, true).is_err());
    }

    #[tokio::test]
    async fn valid_artifact_and_detached_signature_installs() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"valid-signed-alexandria-desktop-installer-bytes".to_vec();
        let sig = sk.sign_bytes(&artifact).expect("sign");

        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, sig.into_bytes()),
        );
        let named = sk.sign_release(&mut artifact.as_slice(), &release());
        routes.insert(
            RELEASE_SIG_PATH.to_string(),
            (StatusCode::OK, named.expect("sign release").into_bytes()),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let client = build_signature_http_client(false).expect("client");

        let installed = Arc::new(AtomicBool::new(false));
        let installed_flag = Arc::clone(&installed);
        let expected = artifact.clone();

        verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            move |bytes| {
                assert_eq!(bytes, expected.as_slice());
                installed_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .expect("valid detached signature must allow install");

        assert!(installed.load(Ordering::SeqCst));
        server.abort();
    }

    #[tokio::test]
    async fn tampered_artifact_refuses_install() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let mut artifact = b"valid-signed-alexandria-desktop-installer-bytes".to_vec();
        let sig = sk.sign_bytes(&artifact).expect("sign");
        artifact[0] ^= 0xFF;

        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, sig.into_bytes()),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let client = build_signature_http_client(false).expect("client");

        let installed = Arc::new(AtomicBool::new(false));
        let installed_flag = Arc::clone(&installed);

        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            move |_| {
                installed_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .expect_err("tampered artifact must be refused");

        assert!(
            err.contains("verification failed"),
            "unexpected error: {err}"
        );
        assert!(!installed.load(Ordering::SeqCst), "install must not run");
        server.abort();
    }

    #[tokio::test]
    async fn tampered_detached_signature_refuses_install() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"valid-signed-alexandria-desktop-installer-bytes".to_vec();
        let sig_text = sk.sign_bytes(&artifact).expect("sign");
        let mut raw = parse_detached_signature(&sig_text).expect("parse sig");
        raw[42] ^= 0x01;
        let bad_sig = format_detached_signature(&raw);

        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, bad_sig.into_bytes()),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let client = build_signature_http_client(false).expect("client");

        let installed = Arc::new(AtomicBool::new(false));
        let installed_flag = Arc::clone(&installed);

        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            move |_| {
                installed_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .expect_err("tampered signature must be refused");

        assert!(
            err.contains("verification failed"),
            "unexpected error: {err}"
        );
        assert!(!installed.load(Ordering::SeqCst), "install must not run");
        server.abort();
    }

    #[tokio::test]
    async fn missing_detached_signature_404_refuses_install() {
        let (pk, _sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"unsigned-artifact-bytes".to_vec();

        // Empty route map -> 404 for .slhdsa.sig.
        let (artifact_url, server) = spawn_fixture_server(HashMap::new()).await;
        let client = build_signature_http_client(false).expect("client");

        let installed = Arc::new(AtomicBool::new(false));
        let installed_flag = Arc::clone(&installed);

        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            move |_| {
                installed_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .expect_err("missing .slhdsa.sig must be refused");

        assert!(err.contains("HTTP 404"), "unexpected error: {err}");
        assert!(!installed.load(Ordering::SeqCst), "install must not run");
        server.abort();
    }

    #[tokio::test]
    async fn wrong_public_key_refuses_install() {
        let (_pk1, sk1) = UpdateSecretKey::generate().expect("keygen 1");
        let (pk2, _sk2) = UpdateSecretKey::generate().expect("keygen 2");
        let artifact = b"valid-signed-alexandria-desktop-installer-bytes".to_vec();
        let sig = sk1.sign_bytes(&artifact).expect("sign");

        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, sig.into_bytes()),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let client = build_signature_http_client(false).expect("client");

        let installed = Arc::new(AtomicBool::new(false));
        let installed_flag = Arc::clone(&installed);

        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk2,
            false,
            move |_| {
                installed_flag.store(true, Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .expect_err("wrong public key must be refused");

        assert!(
            err.contains("verification failed"),
            "unexpected error: {err}"
        );
        assert!(!installed.load(Ordering::SeqCst), "install must not run");
        server.abort();
    }

    #[tokio::test]
    async fn invalid_encoding_and_oversized_signature_refuse_install() {
        let (pk, _sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"artifact".to_vec();

        // Invalid encoding (e.g. HTML page served with 200 OK).
        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, b"<html>error</html>".to_vec()),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let client = build_signature_http_client(false).expect("client");

        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            |_| panic!("install must not run for malformed signature"),
        )
        .await
        .expect_err("malformed signature must be refused");
        assert!(
            err.contains("invalid detached SLH-DSA signature"),
            "err: {err}"
        );
        server.abort();

        // Oversized response body (> MAX_SIG_FILE_BYTES).
        let mut routes = HashMap::new();
        routes.insert(
            "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
            (StatusCode::OK, vec![b'A'; MAX_SIG_FILE_BYTES + 128]),
        );
        let (artifact_url, server) = spawn_fixture_server(routes).await;
        let err = verify_detached_and_install(
            &client,
            &artifact_url,
            &artifact,
            &release(),
            &pk,
            false,
            |_| panic!("install must not run for oversized signature"),
        )
        .await
        .expect_err("oversized signature must be refused");
        assert!(err.contains("maximum size"), "err: {err}");
        server.abort();
    }

    /// The artifact's own signature is genuine in every case; only the release
    /// signature differs.
    #[tokio::test]
    async fn only_the_offered_release_installs() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let (_, other_sk) = UpdateSecretKey::generate().expect("other keygen");
        let artifact = b"genuine-installer".to_vec();
        let plain = sk.sign_bytes(&artifact).expect("sign");
        let named = |key: &UpdateSecretKey, bytes: &[u8], version, platform| {
            let release = UpdateRelease::new(version, platform).expect("release");
            key.sign_release(&mut &*bytes, &release)
                .expect("sign release")
                .into_bytes()
        };
        let mismatch = "not for version 1.0.0 on linux-x86_64";
        let cases = [
            (
                "older artifact",
                Some(named(&sk, &artifact, "0.9.0", "linux-x86_64")),
                mismatch,
            ),
            (
                "another platform",
                Some(named(&sk, &artifact, "1.0.0", "windows-x86_64")),
                mismatch,
            ),
            (
                "signature of other bytes",
                Some(named(&sk, b"other", "1.0.0", "linux-x86_64")),
                mismatch,
            ),
            (
                "another key",
                Some(named(&other_sk, &artifact, "1.0.0", "linux-x86_64")),
                mismatch,
            ),
            (
                "the other kind of signature",
                Some(plain.clone().into_bytes()),
                "invalid SLH-DSA release signature format",
            ),
            ("missing", None, "HTTP 404"),
            (
                "oversized",
                Some(vec![b'A'; MAX_SIG_FILE_BYTES + 1]),
                "maximum size",
            ),
            ("not text", Some(vec![0xff, 0xfe]), "is not valid UTF-8"),
        ];
        let client = build_signature_http_client(false).expect("client");
        for (name, release_sig, message) in cases {
            let mut routes = HashMap::from([(
                "/releases/Alexandria-1.0.0.AppImage.slhdsa.sig".to_string(),
                (StatusCode::OK, plain.clone().into_bytes()),
            )]);
            if let Some(sig) = release_sig {
                routes.insert(RELEASE_SIG_PATH.to_string(), (StatusCode::OK, sig));
            }
            let (url, server) = spawn_fixture_server(routes).await;
            let err = verify_detached_and_install(
                &client,
                &url,
                &artifact,
                &release(),
                &pk,
                false,
                |_| panic!("install must not run: {name}"),
            )
            .await
            .expect_err(name);
            assert!(
                err.starts_with("refusing update: ") && err.contains(message),
                "{name}: {err}"
            );
            server.abort();
        }
    }

    #[cfg(desktop)]
    #[test]
    fn offered_release_names_the_platform_of_this_build() {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let platform = format!("{os}-{}", std::env::consts::ARCH);
        assert_eq!(
            offered_release("1.0.0-alpha").unwrap(),
            UpdateRelease::new("1.0.0-alpha", &platform).unwrap()
        );
        assert!(offered_release("1.0.0\n").is_err());
    }
}
