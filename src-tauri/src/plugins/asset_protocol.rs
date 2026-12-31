//! Custom `plugin://` URI scheme handler.
//!
//! A Tauri asset protocol that serves files from the installed plugin
//! directory. Each plugin gets its own origin (`plugin://<cid>/`), which
//! means same-origin policy gives us cross-plugin isolation for free.
//!
//! Responses carry a per-plugin Content-Security-Policy header:
//! - `default-src 'self' plugin://<cid>`  — only load from this plugin's origin
//! - `connect-src 'none'`                  — no network of any kind
//! - `script-src … plugin://<cid> 'wasm-unsafe-eval'` — the plugin's own
//!   scripts + WASM for on-device inference; no inline scripts (except the
//!   nonce'd bootstrap), no `eval`, no remote scripts
//! - `style-src 'self' plugin://<cid> 'unsafe-inline'` — the plugin's own
//!   stylesheet files plus inline styles (the iframe's opaque sandbox origin
//!   doesn't match `'self'`, so the `plugin://` origin is what actually lets a
//!   bundle ship external CSS, e.g. CodeMirror)
//!
//! HTML responses additionally have a small bootstrap script injected that
//! removes any Tauri globals (defense in depth — see `command_gate`) and
//! exposes `window.alex` for the host↔plugin postMessage
//! protocol v1 (see `PluginIframe.vue`).

use std::path::Path;

use tauri::http::{Request, Response, StatusCode};

use crate::plugins::registry;

/// The bootstrap script injected at the top of every plugin HTML response.
/// Keep this minimal — it defines the v1 `window.alex` API and must not
/// leak any host capability beyond the postMessage channel.
const BOOTSTRAP_JS: &str = include_str!("bootstrap.js");

/// Per-plugin CSP. `{cid}` is replaced with the plugin's content address.
/// `{nonce}` is replaced with a per-response random nonce so the injected
/// bootstrap script can run without enabling broad `'unsafe-inline'`.
const PLUGIN_CSP_TEMPLATE: &str = "default-src 'self' plugin://{cid}; \
    connect-src 'none'; \
    img-src 'self' data: blob:; \
    media-src 'self' blob:; \
    style-src 'self' plugin://{cid} 'unsafe-inline'; \
    script-src 'self' plugin://{cid} 'nonce-{nonce}' 'wasm-unsafe-eval'; \
    font-src 'self' data:; \
    object-src 'none'; \
    base-uri 'none'; \
    form-action 'self'";

/// The policy of a response that is not a plugin file: it loads nothing, runs
/// nothing and embeds nothing.
const ERROR_CSP: &str = "default-src 'none'; base-uri 'none'; form-action 'none'";

/// Synchronous handler for the `plugin://` scheme. Wired in via Tauri's
/// builder (`.register_uri_scheme_protocol`) and called on every request
/// the plugin iframe makes.
pub fn handle(plugins_dir: &Path, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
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

    let content_type = guess_content_type(&resolved);
    let is_html = content_type == "text/html; charset=utf-8";

    // Per-response nonce so the inline bootstrap script can execute under
    // a strict `script-src 'self' 'nonce-…'` policy. Inline scripts the
    // plugin author writes are still blocked (they would need this nonce,
    // which they can't observe), so the no-inline guarantee for plugin
    // authors is preserved.
    let nonce = generate_nonce();
    let body = if is_html {
        inject_bootstrap(&bytes, &nonce)
    } else {
        bytes
    };

    let csp = PLUGIN_CSP_TEMPLATE
        .replace("{cid}", &plugin_cid)
        .replace("{nonce}", &nonce);

    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", content_type)
        .header("Content-Security-Policy", csp)
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        // Defensive: the iframe currently uses `allow-same-origin`, so its
        // origin is `plugin://<cid>` and module/asset fetches are same-origin
        // already. These headers keep ES-module plugins working even if the
        // sandbox is ever tightened back to an opaque origin (module scripts
        // fetch in CORS mode with `Origin: null`). Safe: cross-plugin loads are
        // still blocked by the per-plugin CSP (`script-src` lists only this
        // plugin's origin) and `connect-src 'none'` blocks all other network.
        .header("Access-Control-Allow-Origin", "*")
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        // Prevent this response from being cached across plugin versions.
        // CID-addressed bundles can't collide, but a user re-installing the
        // same CID during development should still see fresh bytes.
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap_or_else(|_| {
            error_response(StatusCode::INTERNAL_SERVER_ERROR, "response build failed")
        })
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
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .header("Content-Security-Policy", ERROR_CSP)
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Cache-Control", "no-store")
        .body(msg.as_bytes().to_vec())
        .expect("static error response must build")
}

fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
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

/// Inject the bootstrap script at the earliest point inside the HTML so
/// plugin authors can rely on `window.alex` being defined before any of
/// their own scripts run. The script carries a per-response nonce that
/// matches the `script-src 'nonce-…'` directive in the CSP header.
fn inject_bootstrap(html_bytes: &[u8], nonce: &str) -> Vec<u8> {
    let html = String::from_utf8_lossy(html_bytes);
    let script_tag = format!(
        "<script nonce=\"{nonce}\">/* alex:bootstrap */\n{}\n</script>",
        BOOTSTRAP_JS
    );

    let lower = html.to_ascii_lowercase();
    // Preferred injection point: right after `<head>` so the bootstrap
    // runs before any author scripts. Fall back to `<html>`, then to
    // prepending if neither is present (malformed HTML).
    let inject_after = if let Some(idx) = lower.find("<head>") {
        Some(idx + "<head>".len())
    } else if let Some(idx) = lower.find("<html>") {
        Some(idx + "<html>".len())
    } else if let Some(idx) = lower.find("<head ") {
        // `<head class="...">` — find the closing `>`.
        html[idx..].find('>').map(|end| idx + end + 1)
    } else {
        None
    };

    match inject_after {
        Some(pos) => {
            let mut out = String::with_capacity(html.len() + script_tag.len());
            out.push_str(&html[..pos]);
            out.push_str(&script_tag);
            out.push_str(&html[pos..]);
            out.into_bytes()
        }
        None => {
            let mut out = script_tag.into_bytes();
            out.extend_from_slice(html_bytes);
            out
        }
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

    #[test]
    fn every_error_response_carries_a_policy_that_loads_nothing() {
        let dir = tempfile::TempDir::new().unwrap();
        let cid = "b".repeat(64);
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
            let policy = response
                .headers()
                .get("Content-Security-Policy")
                .unwrap_or_else(|| panic!("no policy on {:?}", response.body()));
            assert_eq!(
                policy,
                "default-src 'none'; base-uri 'none'; form-action 'none'"
            );
            assert_eq!(response.headers()["X-Content-Type-Options"], "nosniff");
        }
    }

    #[test]
    fn injects_after_head() {
        let html = b"<html><head></head><body></body></html>";
        let out = inject_bootstrap(html, "testnonce");
        let s = String::from_utf8(out).unwrap();
        let head_idx = s.find("<head>").unwrap();
        let script_idx = s.find("<script nonce=").unwrap();
        assert!(script_idx > head_idx);
        // Script must land before </head> closer.
        let close_idx = s.find("</head>").unwrap();
        assert!(script_idx < close_idx);
    }

    #[test]
    fn falls_back_to_prepending_on_malformed_html() {
        let html = b"no tags at all";
        let out = inject_bootstrap(html, "testnonce");
        let s = String::from_utf8(out).unwrap();
        assert!(s.starts_with("<script nonce="));
        assert!(s.ends_with("no tags at all"));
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
