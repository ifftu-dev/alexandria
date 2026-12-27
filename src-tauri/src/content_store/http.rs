//! Plain HTTP(S) content fetcher.
//!
//! Fetches raw bytes from a public URL with a hard size cap. Used to pull
//! seeded / imported media into the local iroh store on first access, after
//! which the content is addressed and served purely by its BLAKE3 hash.
//!
//! Read-only: it fetches content but never pins or uploads.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use thiserror::Error;

#[derive(Error, Debug)]
pub enum HttpError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("URL returned non-success status {status} from {url}")]
    BadStatus { status: u16, url: String },
    #[error("response too large from {url}: {size} bytes exceeds {max_bytes}")]
    TooLarge {
        url: String,
        size: u64,
        max_bytes: usize,
    },
}

const MAX_FETCH_BYTES: usize = 64 * 1024 * 1024;

/// How many redirects a fetch may follow. Each one is re-checked against the
/// SSRF guard, so this is a loop bound rather than a security control.
const MAX_REDIRECTS: usize = 5;

/// How long a [`HttpClient::download_with_limit`] may go without receiving
/// anything before the attempt is given up.
const DOWNLOAD_STALL: Duration = Duration::from_secs(10);

/// The most one [`HttpClient::download_with_limit`] attempt may take, however
/// steadily bytes arrive.
const DOWNLOAD_MAX: Duration = Duration::from_secs(15 * 60);

/// Attempts a download makes when the connection fails or stalls.
const DOWNLOAD_ATTEMPTS: usize = 2;

/// Told how many bytes have arrived so far.
pub type OnBytes<'a> = &'a (dyn Fn(u64) + Send + Sync);

#[derive(Debug)]
struct PublicDnsResolver;

impl reqwest::dns::Resolve for PublicDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let resolved = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|error| boxed_dns_error(format!("could not resolve '{host}': {error}")))?;
            let addresses = public_dns_addresses(resolved).map_err(boxed_dns_error)?;
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn public_dns_addresses(
    addresses: impl IntoIterator<Item = SocketAddr>,
) -> Result<Vec<SocketAddr>, String> {
    let addresses = addresses.into_iter().collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err("DNS lookup returned no addresses".into());
    }
    for address in &addresses {
        crate::content_store::resolver::reject_if_not_global(address.ip())
            .map_err(|error| error.to_string())?;
    }
    Ok(addresses)
}

fn boxed_dns_error(message: String) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(std::io::Error::other(message))
}

/// HTTP client that fetches content bytes from a public URL.
#[derive(Clone)]
pub struct HttpClient {
    http: reqwest::Client,
    /// Same timeout and connect-time DNS filtering, but never follows a
    /// redirect. A redirect target is a source nobody reviewed, and the
    /// redirect policy hook can only run the synchronous SSRF check, which
    /// would block inside a caller's cancellable time budget.
    exact: reqwest::Client,
}

impl HttpClient {
    /// Create a new HTTP client with the given per-request timeout.
    pub fn new(timeout: Duration) -> Result<Self, HttpError> {
        Self::build(timeout, Arc::new(PublicDnsResolver))
    }

    /// Test seam: replace connect-time DNS and ignore proxy settings, so a
    /// test controls every name lookup the client performs.
    #[cfg(test)]
    pub(crate) fn with_dns_resolver<R: reqwest::dns::Resolve + 'static>(
        timeout: Duration,
        resolver: Arc<R>,
    ) -> Result<Self, HttpError> {
        Self::build(timeout, resolver)
    }

    fn build<R: reqwest::dns::Resolve + 'static>(
        timeout: Duration,
        resolver: Arc<R>,
    ) -> Result<Self, HttpError> {
        crate::install_tls_provider();
        let builder = |redirect: reqwest::redirect::Policy| {
            reqwest::Client::builder()
                .timeout(timeout)
                .dns_resolver(resolver.clone())
                .redirect(redirect)
                .no_proxy()
                .build()
                .map_err(|e| HttpError::Http(e.to_string()))
        };

        // Redirects are checked, not followed blindly. `resolver`'s SSRF
        // guard runs on the URL the caller supplied; reqwest's default is
        // to follow up to ten hops, so a public URL answering `302
        // Location: http://169.254.169.254/` would reach cloud metadata
        // without the guard ever seeing that address. Every hop is put
        // back through the same check.
        let http = builder(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("too many redirects");
            }
            match crate::content_store::resolver::url_is_publicly_routable(attempt.url().as_str()) {
                Ok(()) => attempt.follow(),
                Err(e) => attempt.error(e),
            }
        }))?;
        let exact = builder(reqwest::redirect::Policy::none())?;

        Ok(Self { http, exact })
    }

    /// Create an HTTP client with the default 30s timeout.
    pub fn with_defaults() -> Result<Self, HttpError> {
        Self::new(Duration::from_secs(30))
    }

    /// Fetch raw bytes from an HTTP(S) URL, capped at [`MAX_FETCH_BYTES`].
    pub async fn fetch_by_url(&self, url: &str) -> Result<Vec<u8>, HttpError> {
        self.fetch_by_url_with_limit(url, MAX_FETCH_BYTES).await
    }

    /// Fetch raw bytes with a caller-specific cap that can only narrow the
    /// process-wide content limit.
    pub async fn fetch_by_url_with_limit(
        &self,
        url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, HttpError> {
        fetch_bounded(self.http.get(url), url, max_bytes, Duration::MAX, &|_| {}).await
    }

    /// Fetch a file whose size is known to be large, reporting the bytes
    /// received so far to `on_bytes`. The client's total timeout would cut off
    /// a slow but working connection, so this gives up only when nothing
    /// arrives for [`DOWNLOAD_STALL`], and tries a broken connection again.
    pub async fn download_with_limit(
        &self,
        url: &str,
        max_bytes: usize,
        on_bytes: OnBytes<'_>,
    ) -> Result<Vec<u8>, HttpError> {
        self.download(url, max_bytes, DOWNLOAD_STALL, on_bytes)
            .await
    }

    async fn download(
        &self,
        url: &str,
        max_bytes: usize,
        stall: Duration,
        on_bytes: OnBytes<'_>,
    ) -> Result<Vec<u8>, HttpError> {
        let mut attempt = 1;
        loop {
            let request = self.http.get(url).timeout(DOWNLOAD_MAX);
            match fetch_bounded(request, url, max_bytes, stall, on_bytes).await {
                Err(HttpError::Http(error)) if attempt < DOWNLOAD_ATTEMPTS => {
                    log::debug!("download attempt {attempt} failed: {error}");
                    attempt += 1;
                }
                done => return done,
            }
        }
    }

    /// Fetch exactly `url` with a caller-specific cap. A redirect response is
    /// returned as a non-success status rather than followed.
    pub async fn fetch_exact_url_with_limit(
        &self,
        url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, HttpError> {
        fetch_bounded(self.exact.get(url), url, max_bytes, Duration::MAX, &|_| {}).await
    }
}

/// Send `request` and read its body up to `max_bytes`, giving up when `stall`
/// passes with nothing received.
async fn fetch_bounded(
    request: reqwest::RequestBuilder,
    url: &str,
    max_bytes: usize,
    stall: Duration,
    on_bytes: OnBytes<'_>,
) -> Result<Vec<u8>, HttpError> {
    let max_bytes = max_bytes.min(MAX_FETCH_BYTES);
    let stalled = |_| HttpError::Http("connection stalled".into());
    let response = tokio::time::timeout(stall, request.send())
        .await
        .map_err(stalled)?
        .map_err(|e| HttpError::Http(e.to_string()))?;

    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(HttpError::BadStatus {
            status,
            url: url.to_string(),
        });
    }
    if let Some(content_length) = response.content_length() {
        if content_length > max_bytes as u64 {
            return Err(HttpError::TooLarge {
                url: url.to_string(),
                size: content_length,
                max_bytes,
            });
        }
    }

    let mut bytes = Vec::new();
    let mut response = response;
    while let Some(chunk) = tokio::time::timeout(stall, response.chunk())
        .await
        .map_err(stalled)?
        .map_err(|e| HttpError::Http(e.to_string()))?
    {
        let new_len = bytes.len().saturating_add(chunk.len());
        if new_len > max_bytes {
            return Err(HttpError::TooLarge {
                url: url.to_string(),
                size: new_len as u64,
                max_bytes,
            });
        }
        bytes.extend_from_slice(&chunk);
        on_bytes(new_len as u64);
    }

    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::process::Command;

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn serve_once(response: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let address = listener.local_addr().expect("test server address");
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept test request");
            // Read the whole request head before answering. Closing with
            // request bytes still unread makes the kernel reset the
            // connection, and a reset can reach the client before it has
            // read the response.
            let mut request = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                let read = stream.read(&mut chunk).await.expect("read test request");
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&chunk[..read]);
            }
            stream
                .write_all(&response)
                .await
                .expect("write test response");
        });
        format!("http://{address}/content")
    }

    /// Serve each connection in turn with one of `responses`: its parts are
    /// written `gap` apart, then the connection is held open.
    async fn serve_slowly(responses: Vec<Vec<&'static [u8]>>, gap: Duration) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let address = listener.local_addr().expect("test server address");
        tokio::spawn(async move {
            let mut open = Vec::new();
            for parts in responses {
                let (mut stream, _) = listener.accept().await.expect("accept test request");
                let mut request = [0_u8; 1024];
                let _ = stream.read(&mut request).await;
                for part in parts {
                    stream.write_all(part).await.expect("write test response");
                    tokio::time::sleep(gap).await;
                }
                open.push(stream);
            }
            std::future::pending::<()>().await;
        });
        format!("http://{address}/content")
    }

    const SIX_BYTES: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n";

    #[tokio::test]
    async fn a_slow_download_outlives_the_total_timeout_and_reports_progress() {
        let url = serve_slowly(
            vec![vec![SIX_BYTES, b"ab", b"cd", b"ef"]],
            Duration::from_millis(120),
        )
        .await;
        // Shorter than the whole transfer, which would cut off a plain fetch.
        let client = HttpClient::new(Duration::from_millis(200)).expect("client");
        let seen = std::sync::Mutex::new(Vec::new());

        let bytes = client
            .download_with_limit(&url, 6, &|n| seen.lock().unwrap().push(n))
            .await
            .expect("download");

        assert_eq!(bytes, b"abcdef");
        assert_eq!(*seen.lock().unwrap(), vec![2, 4, 6]);
    }

    #[tokio::test]
    async fn a_stalled_download_is_tried_again_and_stays_bounded() {
        let url = serve_slowly(
            vec![vec![SIX_BYTES, b"ab"], vec![SIX_BYTES, b"abcdef"]],
            Duration::ZERO,
        )
        .await;
        let client = HttpClient::new(Duration::from_secs(5)).expect("client");
        let stall = Duration::from_millis(200);
        assert_eq!(
            client.download(&url, 6, stall, &|_| {}).await.unwrap(),
            b"abcdef"
        );

        let url = serve_slowly(vec![vec![SIX_BYTES]; 2], Duration::ZERO).await;
        assert!(matches!(
            client.download(&url, 6, stall, &|_| {}).await,
            Err(HttpError::Http(_))
        ));
        let url = serve_slowly(vec![vec![SIX_BYTES, b"abcdef"]], Duration::ZERO).await;
        assert!(matches!(
            client.download(&url, 5, stall, &|_| {}).await,
            Err(HttpError::TooLarge { .. })
        ));
    }

    /// An address nothing listens on: a port the system just handed out and
    /// took back, not a fixed one assumed free.
    fn refused_address() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind spare port");
        format!(
            "http://{}",
            listener.local_addr().expect("spare port address")
        )
    }

    #[test]
    fn client_creates_with_defaults() {
        assert!(HttpClient::with_defaults().is_ok());
    }

    #[test]
    fn production_client_ignores_proxy_environment() {
        const CHILD: &str = "ALEXANDRIA_HTTP_PROXY_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("child runtime");
            runtime.block_on(async {
                let client = HttpClient::new(Duration::from_millis(250)).expect("client");
                let _ = client
                    .fetch_by_url("http://93.184.216.34:9/proxy-isolation")
                    .await;
            });
            return;
        }

        let proxy = TcpListener::bind("127.0.0.1:0").expect("proxy sentinel");
        proxy.set_nonblocking(true).expect("nonblocking sentinel");
        let proxy_url = format!("http://{}", proxy.local_addr().expect("sentinel address"));
        let test_name = "content_store::http::tests::production_client_ignores_proxy_environment";
        let output = Command::new(std::env::current_exe().expect("current test executable"))
            .args(["--exact", test_name, "--nocapture"])
            .env(CHILD, "1")
            .env("HTTP_PROXY", &proxy_url)
            .env("HTTPS_PROXY", &proxy_url)
            .env("ALL_PROXY", &proxy_url)
            .env("http_proxy", &proxy_url)
            .env("https_proxy", &proxy_url)
            .env("all_proxy", &proxy_url)
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .output()
            .expect("run isolated proxy child");
        assert!(
            output.status.success(),
            "proxy child failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            matches!(proxy.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock),
            "the production client connected to the proxy sentinel"
        );
    }

    #[test]
    fn connector_dns_rejects_empty_private_and_mixed_answers() {
        assert!(public_dns_addresses([]).is_err());
        assert!(public_dns_addresses(["127.0.0.1:0".parse().unwrap()]).is_err());
        assert!(public_dns_addresses([
            "93.184.216.34:0".parse().unwrap(),
            "10.0.0.1:0".parse().unwrap(),
        ])
        .is_err());
        assert_eq!(
            public_dns_addresses([
                "93.184.216.34:0".parse().unwrap(),
                "[2001:4860:4860::8888]:0".parse().unwrap(),
            ])
            .unwrap()
            .len(),
            2
        );
    }

    #[tokio::test]
    async fn connector_resolver_rejects_localhost_before_connecting() {
        let name = "localhost".parse::<reqwest::dns::Name>().unwrap();
        let result = reqwest::dns::Resolve::resolve(&PublicDnsResolver, name).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn fetch_from_unreachable_url_fails() {
        let client = HttpClient::new(Duration::from_millis(100)).unwrap();
        let result = client
            .fetch_by_url(&format!("{}/nope", refused_address()))
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn exact_fetch_reports_redirects_instead_of_following_them() {
        let url = serve_once(
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {}/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                refused_address()
            )
            .into_bytes(),
        )
        .await;
        let client = HttpClient::new(Duration::from_secs(2)).expect("client");

        assert!(matches!(
            client.fetch_exact_url_with_limit(&url, 8).await,
            Err(HttpError::BadStatus { status: 302, .. })
        ));
    }

    #[tokio::test]
    async fn caller_limit_rejects_declared_length_before_reading_body() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 999\r\nConnection: close\r\n\r\n".to_vec(),
        )
        .await;
        let client = HttpClient::new(Duration::from_secs(2)).expect("client");

        assert!(matches!(
            client.fetch_by_url_with_limit(&url, 8).await,
            Err(HttpError::TooLarge {
                size: 999,
                max_bytes: 8,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn caller_limit_rejects_chunked_body_without_declared_length() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nabcd\r\n5\r\nefghi\r\n0\r\n\r\n"
                .to_vec(),
        )
        .await;
        let client = HttpClient::new(Duration::from_secs(2)).expect("client");

        assert!(matches!(
            client.fetch_by_url_with_limit(&url, 8).await,
            Err(HttpError::TooLarge {
                size: 9,
                max_bytes: 8,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn caller_limit_accepts_exact_length() {
        let url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\n12345678".to_vec(),
        )
        .await;
        let client = HttpClient::new(Duration::from_secs(2)).expect("client");

        assert_eq!(
            client
                .fetch_by_url_with_limit(&url, 8)
                .await
                .expect("exact limit should pass"),
            b"12345678"
        );
    }
}
