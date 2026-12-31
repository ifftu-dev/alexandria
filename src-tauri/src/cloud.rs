//! Where the app's HTTP services are, and how it talks to them: the
//! Alexandria Cloud origin, the loopback exception to HTTPS, and the HTTP
//! client for directory and status-list requests.

use std::net::{Ipv4Addr, Ipv6Addr};

use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::credentials::Issuer;
use crate::crypto::did::Did;
use crate::outbound::Permit;
use crate::settings::registry::keys;
use crate::settings::SettingsStore;

/// The Cloud origin this app talks to, whether or not requests are switched
/// on: the developer override, else the network profile's. Only https, or
/// http on loopback, counts.
pub fn origin(conn: &rusqlite::Connection) -> Option<String> {
    let configured = SettingsStore::get(conn, keys::CLOUD_ORIGIN);
    let origin = if !configured.trim().is_empty() {
        configured.trim().to_string()
    } else {
        crate::network_profile::embedded_preprod()
            .ok()
            .and_then(|profile| profile.cloud_https_origin.clone())?
    };
    let origin = origin.trim_end_matches('/').to_string();
    is_allowed_origin(&origin).then_some(origin)
}

/// Loopback is allowed so somebody can run a directory locally and try this
/// without a certificate. Nothing else plaintext is.
///
/// The URL is parsed, and its host has to *be* loopback. A prefix check would
/// accept `http://127.0.0.1.example.com`, a domain somebody else controls
/// wearing a loopback address as a costume, and `http://127.0.0.1:80@evil`,
/// whose host is `evil`; either would receive a proof header over plaintext.
/// A URL with userinfo is refused outright.
pub fn is_loopback(url: &str) -> bool {
    let Some(url) = parse(url) else {
        return false;
    };
    url.scheme() == "http"
        && match url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(ip)) => ip == Ipv4Addr::LOCALHOST,
            Some(Host::Ipv6(ip)) => ip == Ipv6Addr::LOCALHOST,
            None => false,
        }
}

/// Whether the app may send requests to `url`: `https`, or `http` on
/// loopback ([`is_loopback`]), with a host and no userinfo. A status list
/// named at any other origin could be swapped on the wire, and a verifier
/// would believe it.
pub fn is_allowed_origin(url: &str) -> bool {
    parse(url).is_some_and(|parsed| parsed.scheme() == "https" && parsed.host().is_some())
        || is_loopback(url)
}

/// `url` parsed, unless it carries userinfo.
fn parse(url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    (url.username().is_empty() && url.password().is_none()).then_some(url)
}

/// An HTTP client that follows no redirects and gives up after 15 seconds.
/// Every request to a Cloud is made with one, so it needs a [`Permit`].
pub fn client(_permit: &Permit) -> Result<reqwest::Client, String> {
    crate::install_tls_provider();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

/// Read a JSON response of at most 1 MiB, turning an error status into an
/// error that carries the body.
pub async fn response_json(mut response: reqwest::Response) -> Result<serde_json::Value, String> {
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("directory response is too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        return Err(format!(
            "directory returned {status}: {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

// ── Signed directory requests ─────────────────────────────────────

/// The Cloud service the app asks. Kept as a list so callers that fan out
/// over services keep working; today it holds at most one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Directory {
    pub name: String,
    /// Base URL, https only (http on loopback for local testing).
    pub url: String,
}

pub fn directories_db(conn: &rusqlite::Connection) -> Result<Vec<Directory>, String> {
    if !SettingsStore::get(conn, keys::ORGANISATIONS_ENABLED) {
        return Ok(Vec::new());
    }
    Ok(origin(conn)
        .into_iter()
        .map(|url| Directory {
            name: "Alexandria Cloud".into(),
            url,
        })
        .collect())
}

/// A value used once, so two identical requests do not sign identically.
///
/// Ed25519 is deterministic (RFC 8032), so without this a second request to the
/// same path in the same second produces the same 64 bytes as the first. The
/// service treats a proof as single-use — that is what stops a captured header
/// being replayed — and cannot tell "asked twice" from "replayed" unless the
/// client makes them different. Releasing evidence in several batches is
/// exactly that case.
pub fn nonce() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The headers a holder-signed request carries.
pub const TIMESTAMP_HEADER: &str = "x-alexandria-timestamp";
pub const NONCE_HEADER: &str = "x-alexandria-nonce";
pub const PROOF_HEADER: &str = "x-alexandria-proof";
/// The long-form `did:peer:4` whose `#key-ed25519` made the proof. Cloud
/// reads the key out of it after checking it hashes to the short DID the
/// path names, so it stores nothing about the holder.
pub const DID_DOCUMENT_HEADER: &str = "x-alexandria-did-document";

/// Who a holder-signed request comes from: the profile's short `did:peer:4`,
/// the long form that carries its keys, and the Ed25519 key that signs.
///
/// Built only from an [`Issuer`], so the key and the document always belong
/// together, and [`Holder::sign`] is the only way to attach a proof, so no
/// request can carry a signature without the document Cloud needs to check it.
#[derive(Clone)]
pub struct Holder {
    key: SigningKey,
    did: Did,
    long_did: Did,
}

impl From<&Issuer> for Holder {
    fn from(issuer: &Issuer) -> Self {
        Self {
            key: issuer.key().clone(),
            did: issuer.did().clone(),
            long_did: issuer.long_did().clone(),
        }
    }
}

impl From<Issuer> for Holder {
    fn from(issuer: Issuer) -> Self {
        Self::from(&issuer)
    }
}

impl Holder {
    /// The short-form DID paths name.
    pub fn did(&self) -> &Did {
        &self.did
    }

    /// Attach a fresh proof for `method` on `path`.
    pub fn sign(
        &self,
        request: reqwest::RequestBuilder,
        method: &str,
        path: &str,
    ) -> reqwest::RequestBuilder {
        self.sign_at(
            request,
            method,
            path,
            chrono::Utc::now().timestamp(),
            &nonce(),
        )
    }

    /// [`Holder::sign`] with the caller's timestamp and nonce, for a caller
    /// that signs something else over the same challenge.
    pub fn sign_at(
        &self,
        request: reqwest::RequestBuilder,
        method: &str,
        path: &str,
        timestamp: i64,
        nonce: &str,
    ) -> reqwest::RequestBuilder {
        self.headers(method, path, timestamp, nonce)
            .into_iter()
            .fold(request, |request, (name, value)| {
                request.header(name, value)
            })
    }

    /// Every header of one proof.
    ///
    /// The path is signed along with the method, the timestamp and a
    /// per-request nonce, so a proof handed to one endpoint cannot be replayed
    /// against another — including another person's record on the same
    /// server — and cannot be replayed against the same one twice.
    pub(crate) fn headers(
        &self,
        method: &str,
        path: &str,
        timestamp: i64,
        nonce: &str,
    ) -> [(&'static str, String); 4] {
        let challenge = format!("{method}\n{path}\n{timestamp}\n{nonce}");
        let sig = self.key.sign(challenge.as_bytes());
        [
            (TIMESTAMP_HEADER, timestamp.to_string()),
            (NONCE_HEADER, nonce.to_string()),
            (
                PROOF_HEADER,
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sig.to_bytes()),
            ),
            (DID_DOCUMENT_HEADER, self.long_did.as_str().to_string()),
        ]
    }
}

/// GET a path from a directory with a fresh proof attached.
pub async fn signed_get(
    client: &reqwest::Client,
    dir: &Directory,
    holder: &Holder,
    path: &str,
) -> Result<serde_json::Value, String> {
    // https only. This carries a list of who is interested in a named person,
    // and the proof header is a bearer credential for five minutes — neither
    // belongs on a plaintext connection.
    if !is_allowed_origin(&dir.url) {
        return Err("a directory must be https".into());
    }

    let base = dir.url.trim_end_matches('/');
    let resp = holder
        .sign(client.get(format!("{base}{path}")), "GET", path)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    response_json(resp).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder(seed: u8) -> Holder {
        Holder::from(Issuer::from_key(SigningKey::from_bytes(&[seed; 32])))
    }

    fn header(headers: &[(&'static str, String); 4], name: &str) -> String {
        headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("no {name} header"))
    }

    /// What Cloud does with a holder proof (`pull::verify_proof`): read the
    /// Ed25519 key out of the long-form document after checking it hashes to
    /// the short DID in the path, then check the signature over the challenge
    /// it rebuilds. Pinned here because the two halves live in different
    /// repositories, and a format described in prose in both of them drifts.
    fn cloud_accepts(
        did: &str,
        method: &str,
        path: &str,
        headers: &[(&'static str, String); 4],
    ) -> bool {
        if !alexandria_verify::did::is_short_peer_did_4(did) {
            return false;
        }
        let document = header(headers, DID_DOCUMENT_HEADER);
        let Ok(keys) = alexandria_verify::did::IdentityPublicKeys::resolve_from_did_or_doc(
            &alexandria_verify::did::Did(did.to_string()),
            Some(&document),
        ) else {
            return false;
        };
        let Some(sig) = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(header(headers, PROOF_HEADER))
            .ok()
            .and_then(|b| <[u8; 64]>::try_from(b).ok())
        else {
            return false;
        };
        let challenge = format!(
            "{method}\n{path}\n{}\n{}",
            header(headers, TIMESTAMP_HEADER),
            header(headers, NONCE_HEADER)
        );
        keys.ed25519
            .verify_strict(
                challenge.as_bytes(),
                &ed25519_dalek::Signature::from_bytes(&sig),
            )
            .is_ok()
    }

    #[test]
    fn a_holder_proof_carries_the_long_form_document_of_its_did() {
        let me = holder(7);
        let path = format!("/api/cohorts/access-log/{}", me.did().as_str());
        let headers = me.headers("GET", &path, 1_786_600_000, "n0nce");
        let document = header(&headers, DID_DOCUMENT_HEADER);
        assert!(alexandria_verify::did::is_long_peer_did_4(&document));
        assert!(alexandria_verify::did::is_short_peer_did_4(
            me.did().as_str()
        ));
        assert!(cloud_accepts(me.did().as_str(), "GET", &path, &headers));
        assert_eq!(header(&headers, TIMESTAMP_HEADER), "1786600000");
        assert_eq!(header(&headers, NONCE_HEADER), "n0nce");
    }

    /// Every request the app signs goes through [`Holder::sign`], so the
    /// document is on the wire, not only in the headers it computes.
    #[test]
    fn a_signed_request_carries_all_four_headers() {
        let me = holder(7);
        let request = me
            .sign(
                client(&Permit::for_test())
                    .unwrap()
                    .get("http://127.0.0.1:1/x"),
                "GET",
                "/x",
            )
            .build()
            .unwrap();
        for name in [
            TIMESTAMP_HEADER,
            NONCE_HEADER,
            PROOF_HEADER,
            DID_DOCUMENT_HEADER,
        ] {
            assert!(request.headers().contains_key(name), "{name}");
        }
    }

    /// Another holder's document does not carry this holder's DID.
    #[test]
    fn a_proof_is_only_accepted_for_its_own_did() {
        let (me, them) = (holder(7), holder(9));
        let headers = me.headers("GET", "/api/a", 1, "n");
        assert!(!cloud_accepts(
            them.did().as_str(),
            "GET",
            "/api/a",
            &headers
        ));
    }

    /// `holder_release` signs a POST to send evidence and a DELETE to take it
    /// back, and the service binds a proof to its method so that one cannot
    /// be replayed as the other.
    #[test]
    fn a_proof_is_specific_to_its_method_path_and_moment() {
        let me = holder(7);
        let did = me.did().as_str().to_string();
        let path = "/api/runs/0b1e9f4a-0000-4000-8000-000000000000/evidence";
        for method in ["POST", "DELETE"] {
            assert!(cloud_accepts(
                &did,
                method,
                path,
                &me.headers(method, path, 1, "n")
            ));
        }
        let post = me.headers("POST", path, 1, "n");
        assert!(
            !cloud_accepts(&did, "DELETE", path, &post),
            "a release must not withdraw"
        );
        assert!(
            !cloud_accepts(&did, "POST", "/api/b", &post),
            "nor open another path"
        );
        let later = me.headers("POST", path, 2, "n");
        assert_ne!(header(&post, PROOF_HEADER), header(&later, PROOF_HEADER));
    }

    /// Ed25519 is deterministic and the service refuses a proof it has
    /// already seen; without a fresh nonce a release sent in several batches
    /// would be refused as a replay after the first.
    #[test]
    fn the_same_request_twice_produces_different_proofs() {
        let me = holder(7);
        let a = me.headers("POST", "/api/runs/abc/evidence", 1, &nonce());
        let b = me.headers("POST", "/api/runs/abc/evidence", 1, &nonce());
        assert_ne!(header(&a, PROOF_HEADER), header(&b, PROOF_HEADER));
        assert_ne!(nonce(), nonce());
    }

    #[test]
    fn plaintext_is_refused_except_on_loopback() {
        assert!(is_loopback("http://127.0.0.1:8787"));
        assert!(is_loopback("http://localhost:8787"));
        assert!(!is_loopback("http://registry.example.com"));
        assert!(!is_loopback("http://127.0.0.1.example.com"));
    }

    #[test]
    fn a_loopback_address_in_the_userinfo_is_not_loopback() {
        for url in [
            "http://127.0.0.1:80@attacker.example",
            "http://127.0.0.1@attacker.example/status-lists/x/1",
            "http://localhost:8787@attacker.example",
            "http://[::1]:80@attacker.example",
            "http://user:pass@127.0.0.1:8787",
        ] {
            assert!(!is_loopback(url), "{url}");
            assert!(!is_allowed_origin(url), "{url}");
        }
    }

    #[test]
    fn a_loopback_name_inside_a_longer_host_is_not_loopback() {
        for url in [
            "http://127.0.0.1.evil.com",
            "http://127.0.0.1.evil.com:8787/path",
            "http://localhost.evil.com",
            "http://localhost.evil.com:8787",
        ] {
            assert!(!is_loopback(url), "{url}");
            assert!(!is_allowed_origin(url), "{url}");
        }
    }

    #[test]
    fn ipv6_loopback_and_any_scheme_case_count() {
        assert!(is_loopback("http://[::1]"));
        assert!(is_loopback("http://[::1]:8787/status-lists"));
        assert!(is_loopback("HTTP://127.0.0.1:8787"));
        assert!(is_allowed_origin("HTTPS://cloud.example"));
        assert!(
            !is_loopback("https://127.0.0.1:8787"),
            "loopback is the http exception"
        );
    }

    #[test]
    fn an_allowed_origin_is_https_or_http_on_loopback() {
        assert!(is_allowed_origin("https://cloud.example"));
        assert!(is_allowed_origin("https://cloud.example/status-lists/x/1"));
        assert!(is_allowed_origin("http://127.0.0.1:8787"));
        assert!(is_allowed_origin("http://localhost"));
        for url in [
            "http://cloud.example",
            "ftp://cloud.example",
            "cloud.example",
            "",
            "https://user@cloud.example",
            "https://user:pass@cloud.example",
        ] {
            assert!(!is_allowed_origin(url), "{url:?}");
        }
    }

    /// Signed directory requests carry a proof header; a redirect must not
    /// carry it on to another host.
    #[tokio::test]
    async fn the_client_does_not_follow_redirects() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 302 Found\r\nlocation: http://attacker.example/\r\n\
                      content-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        let response = client(&Permit::for_test())
            .unwrap()
            .get(&origin)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::FOUND);
    }
}
