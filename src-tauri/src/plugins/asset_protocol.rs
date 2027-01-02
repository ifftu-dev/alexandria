//! Custom `plugin://` URI scheme handler.
//!
//! A Tauri asset protocol that serves files from the installed plugin
//! directory. Each plugin gets its own origin (`plugin://<cid>/`), which
//! means same-origin policy gives us cross-plugin isolation for free.
//!
//! On Android and Windows the webview has no custom schemes: every plugin is
//! under `http://plugin.localhost/<cid>/`, so there the policy names the
//! plugin's own directory instead of its origin.
//!
//! Every response is built by [`respond`] with the policy of its [`Kind`]:
//! - a page gets [`PAGE_POLICY`]: it loads only this plugin's files, connects
//!   to nothing, frames no document, and runs no inline script but the
//!   bootstrap and no `eval`. Its string sinks go through the bootstrap's
//!   default Trusted Types policy;
//! - a script gets the same policy for the worker that may run it, and no
//!   frame shows it;
//! - everything else, errors included, gets [`INERT_POLICY`]: it loads
//!   nothing, runs nothing and, opened as a document, has no origin.
//!
//! Pages have the bootstrap (`untrusted_page`) as their first element. It
//! exposes `window.alex` for the host↔plugin postMessage protocol v1 (see
//! `PluginIframe.vue`) and enforces what a policy header cannot say.

use std::path::Path;

use tauri::http::{Request, Response, StatusCode};

use crate::plugins::registry;
use crate::untrusted_page::{
    document, insert_first, is_for_service_worker, NOT_A_DOCUMENT, PLUGIN_BOOTSTRAP, TRUSTED_TYPES,
};

/// `{own}` is where the plugin's files are, `{nonce}` the bootstrap's. The
/// frame's `plugin://` origin does not always match `'self'`, so `{own}` names
/// it too. `connect-src 'none'`: no network of any kind.
const PAGE_POLICY: &str = "default-src {own}; \
    connect-src 'none'; \
    img-src {own} data: blob:; \
    media-src {own} blob:; \
    style-src {own} 'unsafe-inline'; \
    script-src {own} 'nonce-{nonce}' 'wasm-unsafe-eval'; \
    font-src {own} data:; \
    frame-src 'none'; \
    object-src 'none'; \
    base-uri 'none'; \
    form-action {own}";

/// An SVG keeps its inline styles and embedded pictures.
const INERT_POLICY: &str = "default-src 'none'; \
    style-src 'unsafe-inline'; \
    img-src data:; \
    font-src data:; \
    base-uri 'none'; \
    form-action 'none'; \
    sandbox";

/// Synchronous handler for the `plugin://` scheme. Wired in via Tauri's
/// builder (`.register_uri_scheme_protocol`) and called on every request
/// the plugin iframe makes.
pub fn handle(plugins_dir: &Path, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if is_for_service_worker(&request) {
        return error_response(StatusCode::FORBIDDEN, "service workers are not allowed");
    }
    let uri = request.uri();
    let host = match uri.host() {
        Some(h) => h.to_string(),
        None => return error_response(StatusCode::BAD_REQUEST, "missing plugin host"),
    };
    let raw_path = uri.path().trim_start_matches('/');

    // Two URL shapes reach this handler:
    //   * WKWebView / webkit2gtk: `plugin://<cid>/<asset>` — CID is the host.
    //   * Android / Windows WebView: the iframe loads
    //     `http://plugin.localhost/<cid>/<asset>`, but Tauri normalizes that
    //     back to the `plugin` scheme before it reaches us, so the host is a
    //     bare `localhost` (or `plugin.localhost`) and the CID rides in the
    //     path. Recover the CID and asset path from whichever shape applies.
    let host_is_placeholder = host == "localhost" || host == "plugin.localhost";
    let (plugin_cid, raw_path) = if host_is_placeholder {
        match raw_path.split_once('/') {
            Some((cid, rest)) => (cid.to_string(), rest),
            None => (raw_path.to_string(), ""),
        }
    } else {
        (host, raw_path)
    };

    // Validate the CID before it is used as a path component or interpolated
    // into the CSP header below. `registry::resolve_asset` checks this too;
    // doing it here as well means the header build never sees an unchecked
    // value, and the two checks are independent rather than one relying on the
    // other's ordering.
    if !registry::is_valid_plugin_cid(&plugin_cid) {
        log::warn!("plugin asset refused: malformed cid {plugin_cid:?}");
        return error_response(StatusCode::BAD_REQUEST, "invalid plugin cid");
    }

    // Normalize the path: strip leading slash, default to entry file
    // when the URL is just `plugin://<cid>/`.
    let asset_path = if raw_path.is_empty() {
        "ui/index.html".to_string()
    } else {
        raw_path.to_string()
    };

    // Decode percent-encoded path components. We accept only ASCII paths
    // in plugin bundles, but querystrings and URL-encoded spaces still
    // need to round-trip. Use a tiny inline decoder to avoid a new dep.
    let decoded_path = match percent_decode(&asset_path) {
        Some(p) => p,
        None => return error_response(StatusCode::BAD_REQUEST, "invalid plugin asset path"),
    };

    let resolved = match registry::resolve_asset(plugins_dir, &plugin_cid, &decoded_path) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("plugin asset refused cid={plugin_cid} path={decoded_path}: {e}");
            return error_response(StatusCode::NOT_FOUND, "plugin asset not found");
        }
    };

    let bytes = match registry::read_file_with_limit(&resolved, max_asset_bytes(&plugin_cid)) {
        Ok(b) => b,
        Err(e) => {
            log::warn!(
                "plugin asset read failed cid={plugin_cid} path={}: {e}",
                resolved.display()
            );
            return error_response(StatusCode::NOT_FOUND, "plugin asset read failed");
        }
    };

    let kind = Kind::of(&resolved);
    let own = if host_is_placeholder {
        format!("http://plugin.localhost/{plugin_cid}/")
    } else {
        format!("'self' plugin://{plugin_cid}")
    };
    // The nonce lets the inline bootstrap run. Inline scripts the plugin
    // author writes stay blocked: they would need this nonce, which is new
    // for every response.
    let nonce = generate_nonce();
    let page_policy = PAGE_POLICY
        .replace("{own}", &own)
        .replace("{nonce}", &nonce);
    let with = |policy: String, (name, value): &(&str, &str)| format!("{policy}; {name} {value}");
    match kind {
        Kind::Page | Kind::Inert(SVG_TYPE) => {
            let Some((page, utf8)) = document(bytes) else {
                log::warn!("plugin document refused: {}", resolved.display());
                return error_response(StatusCode::NOT_FOUND, "plugin asset refused");
            };
            if let Kind::Inert(_) = kind {
                let kind = if utf8 {
                    Kind::Inert(SVG_UTF_8_TYPE)
                } else {
                    kind
                };
                return respond(StatusCode::OK, kind, INERT_POLICY, page);
            }
            let script = format!("<script nonce=\"{nonce}\">{PLUGIN_BOOTSTRAP}</script>");
            let policy = TRUSTED_TYPES.iter().fold(page_policy, with);
            respond(StatusCode::OK, kind, &policy, insert_first(&page, &script))
        }
        Kind::Script => {
            let policy = with(page_policy, &NOT_A_DOCUMENT);
            respond(StatusCode::OK, kind, &policy, bytes)
        }
        Kind::Inert(_) => respond(StatusCode::OK, kind, INERT_POLICY, bytes),
    }
}

/// Every response of the scheme is built here.
fn respond(status: StatusCode, kind: Kind, policy: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", kind.content_type())
        .header("Content-Security-Policy", policy)
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("X-DNS-Prefetch-Control", "off")
        // The iframe uses `allow-same-origin`, so its origin is
        // `plugin://<cid>` and module/asset fetches are same-origin already.
        // These headers keep ES-module plugins working even if the sandbox is
        // ever tightened back to an opaque origin (module scripts fetch in
        // CORS mode with `Origin: null`). Cross-plugin loads are still blocked
        // by the page policy, which names only this plugin's files.
        .header("Access-Control-Allow-Origin", "*")
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        // CID-addressed bundles can't collide, but a user re-installing the
        // same CID during development should still see fresh bytes.
        .header("Cache-Control", "no-store")
        .body(body)
        .expect("plugin response headers are valid")
}

/// The largest file served for `plugin_cid`: the community per-file cap, or
/// no cap for a built-in this binary ships, whose files are pinned by hash in
/// the screen index (the same rule installs follow, `registry::max_file_bytes`).
fn max_asset_bytes(plugin_cid: &str) -> u64 {
    if crate::plugins::builtins::find_bundle_by_cid(plugin_cid).is_some() {
        u64::MAX
    } else {
        registry::COMMUNITY_MAX_FILE_BYTES
    }
}

/// Every answer of the scheme that is not a plugin file, including the one
/// for no open profile.
pub(crate) fn error_response(status: StatusCode, msg: &'static str) -> Response<Vec<u8>> {
    let kind = Kind::Inert("text/plain; charset=utf-8");
    respond(status, kind, INERT_POLICY, msg.as_bytes().to_vec())
}

/// What a file is, for its content type and its policy.
#[derive(Clone, Copy)]
enum Kind {
    Page,
    Script,
    Inert(&'static str),
}

impl Kind {
    fn of(path: &Path) -> Kind {
        match guess_content_type(path) {
            PAGE_TYPE => Kind::Page,
            SCRIPT_TYPE => Kind::Script,
            other => Kind::Inert(other),
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Kind::Page => PAGE_TYPE,
            Kind::Script => SCRIPT_TYPE,
            Kind::Inert(content_type) => content_type,
        }
    }
}

const PAGE_TYPE: &str = "text/html; charset=utf-8";
const SCRIPT_TYPE: &str = "application/javascript; charset=utf-8";
const SVG_TYPE: &str = "image/svg+xml";
const SVG_UTF_8_TYPE: &str = "image/svg+xml; charset=utf-8";

fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => PAGE_TYPE,
        Some("js" | "mjs") => SCRIPT_TYPE,
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => SVG_TYPE,
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// 128-bit base16 nonce for the per-response bootstrap script tag. The
/// CSP header references this nonce so the inline bootstrap is allowed
/// while arbitrary plugin-author inline scripts remain blocked.
fn generate_nonce() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let mut hex = String::with_capacity(32);
    for b in bytes {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Minimal percent-decoder: only handles `%XX` sequences, returns `None`
/// on invalid escapes. We accept `/` literals through unchanged.
fn percent_decode(input: &str) -> Option<String> {
    let mut out = Vec::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let h = hex_digit(bytes[i + 1])?;
            let l = hex_digit(bytes[i + 2])?;
            out.push((h << 4) | l);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(plugins_dir: &Path, cid: &str, path: &str) -> Response<Vec<u8>> {
        let request = Request::builder()
            .uri(format!("plugin://{cid}/{path}"))
            .body(Vec::new())
            .unwrap();
        handle(plugins_dir, request)
    }

    #[test]
    fn a_builtin_file_over_the_community_cap_is_served_and_a_community_one_is_not() {
        let dir = tempfile::TempDir::new().unwrap();
        let big = vec![b' '; (registry::COMMUNITY_MAX_FILE_BYTES + 1) as usize];
        let builtin = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .map(|b| crate::plugins::verifier::compute_plugin_cid(b.manifest_json))
            .next()
            .expect("the binary ships built-ins");
        let community = "b".repeat(builtin.len());
        for cid in [&builtin, &community] {
            std::fs::create_dir_all(dir.path().join(cid).join("ui")).unwrap();
            std::fs::write(dir.path().join(cid).join("ui/model.js"), &big).unwrap();
        }

        let served = get(dir.path(), &builtin, "ui/model.js");
        assert_eq!(served.status(), StatusCode::OK);
        assert_eq!(served.body().len(), big.len());
        assert_eq!(
            get(dir.path(), &community, "ui/model.js").status(),
            StatusCode::NOT_FOUND
        );
    }

    fn policy(response: &Response<Vec<u8>>) -> &str {
        response.headers()["Content-Security-Policy"]
            .to_str()
            .unwrap()
    }

    fn directive<'a>(policy: &'a str, name: &str) -> &'a str {
        policy
            .split(';')
            .map(str::trim)
            .find(|d| d.split_whitespace().next() == Some(name))
            .unwrap_or_else(|| panic!("policy has no {name}: {policy}"))
    }

    fn assert_inert(response: &Response<Vec<u8>>, what: &str) {
        let policy = policy(response);
        assert_eq!(
            directive(policy, "default-src"),
            "default-src 'none'",
            "{what}"
        );
        assert_eq!(directive(policy, "sandbox"), "sandbox", "{what}");
        assert!(!policy.contains("script-src"), "{what}");
        assert!(!policy.contains("connect-src"), "{what}");
        assert_eq!(response.headers()["X-Content-Type-Options"], "nosniff");
    }

    /// An installed community plugin holding `files`.
    fn plugin(files: &[(&str, &[u8])]) -> (tempfile::TempDir, String) {
        let dir = tempfile::TempDir::new().unwrap();
        let cid = "b".repeat(64);
        for (path, bytes) in files {
            let path = dir.path().join(&cid).join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        (dir, cid)
    }

    #[test]
    fn every_error_response_is_inert() {
        let (dir, cid) = plugin(&[]);
        let no_host = Request::builder().uri("/ui/index.html");
        let responses = [
            handle(dir.path(), no_host.body(Vec::new()).unwrap()),
            get(dir.path(), "not-a-cid", "ui/index.html"),
            get(dir.path(), "localhost", "not-a-cid/ui/index.html"),
            get(dir.path(), &cid, "bad%ZZ"),
            get(dir.path(), &cid, "ui/missing.html"),
            get(dir.path(), "localhost", &format!("{cid}/ui/missing.html")),
            // What the scheme answers while no profile is open.
            error_response(StatusCode::NOT_FOUND, "no active profile"),
        ];
        for response in responses {
            assert!(response.status().is_client_error());
            assert_inert(&response, &String::from_utf8_lossy(response.body()));
        }
    }

    #[test]
    fn every_file_that_is_neither_page_nor_script_is_inert() {
        let paths = [
            "ui/a.svg",
            "ui/a.txt",
            "ui/a.json",
            "ui/a.css",
            "ui/a.png",
            "ui/a.wasm",
            "ui/a.mp4",
            "ui/a.xhtml",
            "ui/a.xml",
            "ui/a.pdf",
            "ui/a",
        ];
        let (dir, cid) = plugin(&paths.map(|path| (path, &b"<svg/>"[..])));
        for path in paths {
            let response = get(dir.path(), &cid, path);
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_inert(&response, path);
        }
    }

    #[test]
    fn a_page_and_a_script_load_only_the_plugins_own_files() {
        let (dir, cid) = plugin(&[("ui/index.html", b"<p>"), ("ui/app.js", b"1")]);
        for (host, path, own) in [
            (
                cid.as_str(),
                String::new(),
                format!("'self' plugin://{cid}"),
            ),
            (
                "localhost",
                format!("{cid}/"),
                format!("http://plugin.localhost/{cid}/"),
            ),
        ] {
            for file in ["ui/index.html", "ui/app.js"] {
                let response = get(dir.path(), host, &format!("{path}{file}"));
                assert_eq!(response.status(), StatusCode::OK);
                let policy = policy(&response);
                assert_eq!(
                    directive(policy, "default-src"),
                    format!("default-src {own}")
                );
                assert_eq!(directive(policy, "connect-src"), "connect-src 'none'");
                assert_eq!(directive(policy, "frame-src"), "frame-src 'none'");
                assert_eq!(directive(policy, "object-src"), "object-src 'none'");
                let script = directive(policy, "script-src");
                assert!(script.starts_with(&format!("script-src {own} 'nonce-")));
                assert!(!script.contains("unsafe-inline") && !script.contains("'unsafe-eval'"));
                // Only a page has a bootstrap to meet these, and only a page
                // is a document.
                let page = file == "ui/index.html";
                assert_eq!(
                    policy.contains("; require-trusted-types-for 'script'"),
                    page
                );
                assert_eq!(policy.contains("; trusted-types default"), page);
                assert_eq!(policy.contains("; frame-ancestors 'none'"), !page);
            }
        }
    }

    #[test]
    fn the_bootstrap_starts_every_page_whatever_its_markup() {
        for (page, before) in [
            (
                "<!doctype html><html><head></head></html>",
                "<!doctype html>",
            ),
            ("<!--<head>--><script src=\"x.js\"></script>", ""),
            ("<script src=\"x.js\"></script><head></head>", ""),
            ("<html lang=en><body>", ""),
            ("no tags at all", ""),
        ] {
            let (dir, cid) = plugin(&[("ui/index.html", page.as_bytes())]);
            let response = get(dir.path(), &cid, "ui/index.html");
            let script = directive(policy(&response), "script-src");
            let nonce = script
                .split("'nonce-")
                .nth(1)
                .unwrap()
                .split('\'')
                .next()
                .unwrap();
            let html = String::from_utf8(response.body().clone()).unwrap();
            let start = format!("{before}<script nonce=\"{nonce}\">(function () {{");
            assert!(html.starts_with(&start), "{page}");
            assert!(html.ends_with(&page[before.len()..]), "{page}");
        }
    }

    #[test]
    fn a_page_keeps_no_attribute_pages_may_not_use() {
        let (dir, cid) = plugin(&[(
            "ui/index.html",
            b"<link rel=preload as=fetch href=x><template shadowrootmode=open>",
        )]);
        let response = get(dir.path(), &cid, "ui/index.html");
        let html = String::from_utf8(response.body().clone()).unwrap();
        assert!(html.ends_with(
            "<link rel=preload data-alexandria-as=fetch href=x>\
             <template data-alexandria-shadowrootmode=open>"
        ));
    }

    #[test]
    fn a_drawing_keeps_no_attribute_documents_may_not_use() {
        let svg = "<svg><x:link rel=\"preconnect\" href=\"//a.example\"/></svg>";
        let inert = "<svg><x:link data-alexandria-rel=\"preconnect\" href=\"//a.example\"/></svg>";
        let utf_16: Vec<u8> = svg.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let (dir, cid) = plugin(&[("ui/a.svg", svg.as_bytes()), ("ui/b.svg", &utf_16)]);
        for (path, content_type) in [("ui/a.svg", SVG_TYPE), ("ui/b.svg", SVG_UTF_8_TYPE)] {
            let response = get(dir.path(), &cid, path);
            assert_inert(&response, path);
            assert_eq!(response.headers()["Content-Type"], content_type);
            assert_eq!(String::from_utf8_lossy(response.body()), inert);
        }
    }

    #[test]
    fn a_service_worker_script_is_never_served() {
        let (dir, cid) = plugin(&[("ui/sw.js", b"1")]);
        let request = Request::builder()
            .uri(format!("plugin://localhost/{cid}/ui/sw.js"))
            .header("Service-Worker", "script")
            .body(Vec::new())
            .unwrap();
        let response = handle(dir.path(), request);
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_inert(&response, "service worker");
    }

    #[test]
    fn percent_decode_basic() {
        assert_eq!(percent_decode("hello").unwrap(), "hello");
        assert_eq!(percent_decode("hello%20world").unwrap(), "hello world");
        assert_eq!(percent_decode("a%2Fb").unwrap(), "a/b");
        assert!(percent_decode("bad%").is_none());
        assert!(percent_decode("bad%ZZ").is_none());
    }

    #[test]
    fn content_type_detection() {
        assert_eq!(
            guess_content_type(Path::new("a.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            guess_content_type(Path::new("a.HTML")),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            guess_content_type(Path::new("a.js")),
            "application/javascript; charset=utf-8"
        );
        assert_eq!(guess_content_type(Path::new("a.wasm")), "application/wasm");
        assert_eq!(
            guess_content_type(Path::new("a.unknown")),
            "application/octet-stream"
        );
    }
}
