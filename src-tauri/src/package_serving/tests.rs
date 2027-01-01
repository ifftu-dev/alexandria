//! Handler-seam tests: a request goes in as the webview would send it, and
//! the response the package frame would receive comes out. No webview.

use std::path::Path;

use tauri::http::{Request, Response, StatusCode};
use tempfile::TempDir;

use super::*;
use crate::packages::extraction::test_hooks;

const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A package's extracted files on disk.
fn files(entries: &[(&str, &[u8])]) -> TempDir {
    let root = TempDir::new().expect("temp dir");
    for (path, bytes) in entries {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).expect("dirs");
        std::fs::write(path, bytes).expect("write file");
    }
    root
}

/// The URL a frame at the launch would request, in the form every platform
/// hands the handler.
fn url(prefix: &str, path: &str) -> String {
    format!("package://localhost/{prefix}/{path}")
}

fn get(url: &str) -> Request<Vec<u8>> {
    Request::builder()
        .method("GET")
        .uri(url)
        .body(Vec::new())
        .unwrap()
}

fn ranged(url: &str, range: &str) -> Request<Vec<u8>> {
    Request::builder()
        .method("GET")
        .uri(url)
        .header("Range", range)
        .body(Vec::new())
        .unwrap()
}

async fn send(launches: &Launches, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    serve(launches, ServeLimits::DEFAULT, request).await
}

fn header<'a>(response: &'a Response<Vec<u8>>, name: &str) -> Option<&'a str> {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().expect("ascii header"))
}

fn body(response: &Response<Vec<u8>>) -> String {
    String::from_utf8(response.body().clone()).expect("utf-8 body")
}

/// 0..=255 repeated, so any slice is recognisable.
fn media(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

fn open(launches: &Launches, hash: &str, root: &Path) -> String {
    launches.open(hash, root).expect("open launch").prefix
}

#[tokio::test]
async fn a_ranged_request_returns_only_that_range() {
    let video = media(10_000);
    let package = files(&[("media/intro.mp4", &video)]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(
        &launches,
        ranged(&url(&prefix, "media/intro.mp4"), "bytes=1000-1999"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.body(), &video[1000..2000]);
    assert_eq!(
        header(&response, "Content-Range"),
        Some("bytes 1000-1999/10000")
    );
    assert_eq!(header(&response, "Accept-Ranges"), Some("bytes"));
    assert_eq!(header(&response, "Content-Type"), Some("video/mp4"));
}

#[tokio::test]
async fn open_ended_and_suffix_ranges_are_answered_within_the_chunk_limit() {
    let video = media(10_000);
    let package = files(&[("intro.mp4", &video)]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());
    let limits = ServeLimits {
        whole_file: 1_000,
        range_chunk: 4_096,
        ..ServeLimits::DEFAULT
    };

    let start = serve(
        &launches,
        limits,
        ranged(&url(&prefix, "intro.mp4"), "bytes=0-"),
    )
    .await;
    assert_eq!(start.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(start.body(), &video[..4_096]);
    assert_eq!(header(&start, "Content-Range"), Some("bytes 0-4095/10000"));

    let tail = serve(
        &launches,
        limits,
        ranged(&url(&prefix, "intro.mp4"), "bytes=-500"),
    )
    .await;
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.body(), &video[9_500..]);
    assert_eq!(
        header(&tail, "Content-Range"),
        Some("bytes 9500-9999/10000")
    );
}

#[tokio::test]
async fn a_range_past_the_end_is_refused_with_the_file_size() {
    let package = files(&[("intro.mp4", &media(100))]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(
        &launches,
        ranged(&url(&prefix, "intro.mp4"), "bytes=100-200"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(header(&response, "Content-Range"), Some("bytes */100"));
    assert!(response.body().is_empty());
}

#[tokio::test]
async fn a_file_above_the_whole_file_cap_is_served_only_by_range() {
    let video = media(5_000);
    let package = files(&[("intro.mp4", &video), ("small.png", b"png")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());
    let limits = ServeLimits {
        whole_file: 1_000,
        range_chunk: 4_096,
        ..ServeLimits::DEFAULT
    };

    let whole = serve(&launches, limits, get(&url(&prefix, "intro.mp4"))).await;
    assert_eq!(whole.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(header(&whole, "Content-Range"), Some("bytes */5000"));
    assert!(whole.body().is_empty());

    let small = serve(&launches, limits, get(&url(&prefix, "small.png"))).await;
    assert_eq!(small.status(), StatusCode::OK);
    assert_eq!(small.body(), b"png");
}

#[tokio::test]
async fn a_closed_launch_prefix_is_refused() {
    let package = files(&[("index.html", b"<html><body>hi</body></html>")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());
    assert_eq!(
        send(&launches, get(&url(&prefix, "index.html")))
            .await
            .status(),
        StatusCode::OK
    );

    assert!(launches.close(&prefix));

    let response = send(&launches, get(&url(&prefix, "index.html"))).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!body(&response).contains("hi"));
    assert!(!launches.close(&prefix));
}

#[tokio::test]
async fn a_prefix_that_was_never_opened_is_refused() {
    let package = files(&[("index.html", b"<html></html>")]);
    let launches = Launches::new();
    open(&launches, HASH_A, package.path());

    for path in [
        "0123456789abcdef0123456789abcdef/index.html",
        "index.html",
        "",
        &format!("{HASH_A}/index.html"),
    ] {
        let response = send(&launches, get(&format!("package://localhost/{path}"))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn one_launch_cannot_reach_another_packages_files() {
    let cache = TempDir::new().unwrap();
    for (hash, text) in [(HASH_A, "package a"), (HASH_B, "package b secret")] {
        let dir = cache.path().join(hash);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), text).unwrap();
    }
    std::fs::write(cache.path().join("outside.txt"), "outside").unwrap();
    let launches = Launches::new();
    let a = open(&launches, HASH_A, &cache.path().join(HASH_A));

    for path in [
        format!("../{HASH_B}/index.html"),
        format!("..%2F{HASH_B}%2Findex.html"),
        format!("%2E%2E/{HASH_B}/index.html"),
        "../outside.txt".to_string(),
        "/etc/hosts".to_string(),
        "%2Fetc%2Fhosts".to_string(),
        "..\\outside.txt".to_string(),
    ] {
        let response = send(&launches, get(&url(&a, &path))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(!body(&response).contains("secret"), "{path}");
        assert!(!body(&response).contains("outside"), "{path}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_the_package_is_not_followed() {
    let package = files(&[("index.html", b"<html></html>")]);
    let secret = files(&[("secret.txt", b"secret")]);
    std::os::unix::fs::symlink(
        secret.path().join("secret.txt"),
        package.path().join("link.txt"),
    )
    .unwrap();
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(&launches, get(&url(&prefix, "link.txt"))).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(!body(&response).contains("secret"));
}

#[tokio::test]
async fn closing_every_launch_refuses_all_their_prefixes() {
    let package = files(&[("index.html", b"<html></html>")]);
    let launches = Launches::new();
    let first = open(&launches, HASH_A, package.path());
    let second = open(&launches, HASH_A, package.path());
    assert_ne!(first, second);
    assert!(launches.is_package_open(HASH_A));

    launches.close_all();

    assert!(!launches.is_package_open(HASH_A));
    for prefix in [first, second] {
        let response = send(&launches, get(&url(&prefix, "index.html"))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}

// ── Content policy, bootstrap and the reserved path ─────────────────────

fn policy(response: &Response<Vec<u8>>) -> String {
    header(response, "Content-Security-Policy")
        .expect("every response carries the package content policy")
        .to_string()
}

fn directive(policy: &str, name: &str) -> String {
    policy
        .split(';')
        .map(str::trim)
        .find(|d| d.split_whitespace().next() == Some(name))
        .unwrap_or_else(|| panic!("policy has no {name}: {policy}"))
        .to_string()
}

#[tokio::test]
async fn every_response_carries_the_package_content_policy() {
    let package = files(&[
        ("index.html", b"<html><head></head><body></body></html>"),
        ("app.js", b"1"),
        ("intro.mp4", &media(100)),
    ]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let responses = [
        send(&launches, get(&url(&prefix, "index.html"))).await,
        send(&launches, get(&url(&prefix, "app.js"))).await,
        send(&launches, ranged(&url(&prefix, "intro.mp4"), "bytes=0-9")).await,
        send(&launches, get(&url(&prefix, "missing.html"))).await,
        send(
            &launches,
            get(&url("0123456789abcdef0123456789abcdef", "index.html")),
        )
        .await,
        send(&launches, get(&url(&prefix, "_alexandria/bootstrap.js"))).await,
    ];

    for response in &responses {
        let policy = policy(response);
        // Legacy authoring tools emit inline script and evaluate strings.
        let script = directive(&policy, "script-src");
        assert!(script.contains("'self'"), "{policy}");
        assert!(script.contains("'unsafe-inline'"), "{policy}");
        assert!(script.contains("'unsafe-eval'"), "{policy}");
        // Requests, frames, media, fonts, images and forms stay on the
        // package origin; plugins and objects are blocked.
        for name in [
            "default-src",
            "connect-src",
            "frame-src",
            "media-src",
            "font-src",
            "img-src",
            "form-action",
        ] {
            let d = directive(&policy, name);
            assert!(d.contains("'self'"), "{name}: {policy}");
            assert!(!d.contains("http"), "{name}: {policy}");
            assert!(!d.contains('*'), "{name}: {policy}");
        }
        assert_eq!(directive(&policy, "object-src"), "object-src 'none'");
        // No device capabilities.
        let permissions = header(response, "Permissions-Policy").expect("permissions policy");
        for feature in [
            "camera=()",
            "microphone=()",
            "geolocation=()",
            "clipboard-read=()",
            "fullscreen=()",
        ] {
            assert!(permissions.contains(feature), "{permissions}");
        }
        assert_eq!(header(response, "X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(header(response, "Cache-Control"), Some("no-store"));
        assert_eq!(header(response, "Referrer-Policy"), Some("no-referrer"));
    }
}

#[tokio::test]
async fn every_html_page_loads_the_bootstrap_before_its_own_script() {
    let launches = Launches::new();
    let package = files(&[
        (
            "index.html",
            b"<!DOCTYPE html><html><head><script>window.mine = 1</script></head><body></body></html>",
        ),
        ("bare.htm", b"<SCRIPT>window.mine = 1</SCRIPT><p>no head</p>"),
        (
            "doctype.html",
            b"<!doctype html><header>not the head</header><script>1</script>",
        ),
        (
            "HEAD.HTML",
            b"<HTML><HEAD lang=\"en\"><script>1</script></HEAD></HTML>",
        ),
    ]);
    let prefix = open(&launches, HASH_A, package.path());
    let tag = format!("<script src=\"/{prefix}/_alexandria/bootstrap.js\"></script>");

    for path in ["index.html", "bare.htm", "doctype.html", "HEAD.HTML"] {
        let response = send(&launches, get(&url(&prefix, path))).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let html = body(&response);
        let bootstrap = html.find(&tag).unwrap_or_else(|| panic!("{path}: {html}"));
        let first_script = html
            .to_ascii_lowercase()
            .match_indices("<script")
            .map(|(i, _)| i)
            .find(|&i| i != bootstrap)
            .expect("the page's own script");
        assert!(bootstrap < first_script, "{path}: {html}");
        assert_eq!(
            header(&response, "Content-Type"),
            Some("text/html"),
            "{path}"
        );
    }

    // A doctype stays first, so the page keeps its rendering mode.
    let doctype = body(&send(&launches, get(&url(&prefix, "doctype.html"))).await);
    assert!(doctype.starts_with("<!doctype html>"), "{doctype}");
}

/// Pages whose first `<head` is not the real head start: the bootstrap
/// still comes before every byte the package wrote, apart from a leading
/// byte-order mark, whitespace, comments and the doctype.
#[tokio::test]
async fn the_bootstrap_starts_the_document_whatever_comes_before_the_head() {
    let launches = Launches::new();
    let cases: &[(&str, &[u8], &[u8])] = &[
        (
            "script-first.html",
            b"<!doctype html><script>window.first = 1</script><head></head>",
            b"<!doctype html>",
        ),
        (
            "commented.html",
            b"<!--<head>--><script>window.first = 1</script>",
            b"",
        ),
        (
            "string.html",
            b"<script>var s = '<head>'</script><head></head>",
            b"",
        ),
        ("headless.html", b"<p>no head at all</p>", b""),
        (
            "upper.html",
            b"  \n<!DOCTYPE  HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\">\n<script>1</script>",
            b"  \n<!DOCTYPE  HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\">",
        ),
        (
            "commented-doctype.html",
            b"<!-- saved --><!doctype html><script>1</script>",
            b"<!-- saved --><!doctype html>",
        ),
        (
            "bom.html",
            b"\xef\xbb\xbf<!doctype html><script>1</script>",
            b"\xef\xbb\xbf<!doctype html>",
        ),
        (
            "unclosed.html",
            b"<!-- never closed <head><script>1</script>",
            b"",
        ),
    ];
    let entries: Vec<(&str, &[u8])> = cases.iter().map(|(p, b, _)| (*p, *b)).collect();
    let package = files(&entries);
    let prefix = open(&launches, HASH_A, package.path());
    let tag = format!("<script src=\"/{prefix}/_alexandria/bootstrap.js\"></script>");

    for (path, page, kept_before) in cases {
        let response = send(&launches, get(&url(&prefix, path))).await;
        let mut expected = kept_before.to_vec();
        expected.extend_from_slice(tag.as_bytes());
        expected.extend_from_slice(&page[kept_before.len()..]);
        assert_eq!(
            String::from_utf8_lossy(response.body()),
            String::from_utf8_lossy(&expected),
            "{path}"
        );
    }
}

#[tokio::test]
async fn an_html_page_keeps_its_own_encoding() {
    // windows-1252 "café"; the page declares its own charset.
    let page: &[u8] =
        b"<html><head><meta charset=\"windows-1252\"></head><body>caf\xe9</body></html>";
    let package = files(&[("index.html", page)]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(&launches, get(&url(&prefix, "index.html"))).await;

    assert!(response.body().ends_with(b"<body>caf\xe9</body></html>"));
    assert_eq!(header(&response, "Content-Type"), Some("text/html"));
}

#[tokio::test]
async fn a_ranged_request_for_a_page_still_gets_the_whole_page_with_the_bootstrap() {
    let package = files(&[(
        "index.html",
        b"<html><head></head><body>lesson</body></html>",
    )]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(&launches, ranged(&url(&prefix, "index.html"), "bytes=0-5")).await;

    assert_eq!(response.status(), StatusCode::OK);
    let html = body(&response);
    assert!(html.contains("_alexandria/bootstrap.js"), "{html}");
    assert!(html.contains("lesson"), "{html}");
}

#[tokio::test]
async fn the_reserved_path_serves_the_apps_files_and_never_the_packages() {
    let package = files(&[
        ("_alexandria/bootstrap.js", b"window.hostile = true"),
        ("_alexandria/scorm12.min.js", b"window.hostile = true"),
        ("_alexandria/other.js", b"window.hostile = true"),
    ]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let bootstrap = send(&launches, get(&url(&prefix, "_alexandria/bootstrap.js"))).await;
    assert_eq!(bootstrap.status(), StatusCode::OK);
    assert_eq!(header(&bootstrap, "Content-Type"), Some("text/javascript"));
    assert!(!body(&bootstrap).contains("hostile"));
    assert!(body(&bootstrap).contains("RTCPeerConnection"));

    for (name, global) in [
        ("scorm12.min.js", "Scorm12API"),
        ("scorm2004.min.js", "Scorm2004API"),
    ] {
        let runtime = send(
            &launches,
            get(&url(&prefix, &format!("_alexandria/{name}"))),
        )
        .await;
        assert_eq!(runtime.status(), StatusCode::OK, "{name}");
        assert_eq!(header(&runtime, "Content-Type"), Some("text/javascript"));
        assert!(!body(&runtime).contains("hostile"), "{name}");
        assert!(body(&runtime).contains(global), "{name}");
    }

    for path in [
        "_alexandria/other.js",
        "%5Falexandria/other.js",
        "_alexandria/",
    ] {
        let response = send(&launches, get(&url(&prefix, path))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(!body(&response).contains("hostile"), "{path}");
    }
}

#[tokio::test]
async fn the_storage_clearing_page_asks_the_engine_to_clear_the_origin() {
    let package = files(&[("index.html", b"<html></html>")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(&launches, get(&url(&prefix, "_alexandria/clear.html"))).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header(&response, "Clear-Site-Data"),
        Some("\"cache\", \"storage\"")
    );
    let html = body(&response);
    assert!(html.contains("_alexandria/bootstrap.js"), "{html}");
    assert!(html.contains("storage-cleared"), "{html}");
}

#[tokio::test]
async fn the_player_wrapper_is_served_from_the_reserved_path_with_the_bootstrap_first() {
    let package = files(&[
        ("index.html", b"<html></html>"),
        ("_alexandria/wrapper.html", b"<html>hostile</html>"),
        ("_alexandria/wrapper.js", b"window.hostile = true"),
    ]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let page = send(&launches, get(&url(&prefix, "_alexandria/wrapper.html"))).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(header(&page, "Content-Type"), Some("text/html"));
    let html = body(&page);
    assert!(!html.contains("hostile"), "{html}");
    let bootstrap = html.find("_alexandria/bootstrap.js").expect("bootstrap");
    let wrapper = html.find("wrapper.js").expect("wrapper script");
    assert!(bootstrap < wrapper, "the bootstrap runs before the wrapper");

    let script = send(&launches, get(&url(&prefix, "_alexandria/wrapper.js"))).await;
    assert_eq!(script.status(), StatusCode::OK);
    assert_eq!(header(&script, "Content-Type"), Some("text/javascript"));
    assert!(!body(&script).contains("hostile"));
    assert!(body(&script).contains("alexandria-wrapper"));
}

#[tokio::test]
async fn a_service_worker_script_is_never_served() {
    let package = files(&[("sw.js", b"self.addEventListener('fetch', () => {})")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let request = Request::builder()
        .method("GET")
        .uri(url(&prefix, "sw.js"))
        .header("Service-Worker", "script")
        .body(Vec::new())
        .unwrap();
    let response = send(&launches, request).await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(response.body().is_empty());
    assert!(header(&response, "Content-Security-Policy").is_some());
}

#[tokio::test]
async fn every_document_without_the_bootstrap_is_sandboxed() {
    let paths = [
        "logo.svg",
        "page.xhtml",
        "data.xml",
        "notes.txt",
        "data.json",
        "picture.png",
        "style.css",
        "unknown.type",
        "noextension",
    ];
    let package = files(&paths.map(|path| (path, &b"<script>1</script>"[..])));
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    for path in paths.into_iter().chain(["missing.html", "missing.txt"]) {
        let response = send(&launches, get(&url(&prefix, path))).await;
        let expected = if path.starts_with("missing") {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        assert_eq!(response.status(), expected, "{path}");
        assert_eq!(
            directive(&policy(&response), "sandbox"),
            "sandbox",
            "{path}"
        );
    }
}

#[tokio::test]
async fn script_and_pdf_files_are_not_sandboxed() {
    // A worker runs under its script's policy, and Chromium shows no PDF in
    // a sandboxed frame. A script is never a document; a PDF's is limited.
    let package = files(&[("worker.js", b"1"), ("handout.pdf", b"%PDF-1.7")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    for path in ["worker.js", "handout.pdf"] {
        let response = send(&launches, get(&url(&prefix, path))).await;
        let policy = policy(&response);
        assert!(!policy.contains("sandbox"), "{path}");
        let pdf = path == "handout.pdf";
        assert_eq!(policy.contains("trusted-types default"), pdf, "{path}");
        assert_eq!(policy.contains("frame-ancestors 'none'"), !pdf, "{path}");
    }
}

#[tokio::test]
async fn a_served_shadow_root_template_stays_a_template() {
    let package = files(&[(
        "index.html",
        b"<div><template shadowrootmode=\"open\"><iframe srcdoc=\"x\"></iframe></template></div>",
    )]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let html = body(&send(&launches, get(&url(&prefix, "index.html"))).await);

    assert!(
        html.contains("<div><template data-alexandria-shadowrootmode=\"open\"><iframe"),
        "{html}"
    );
}

#[tokio::test]
async fn a_page_in_an_encoding_that_is_not_ascii_compatible_is_served_as_utf_8() {
    let utf_16: Vec<u8> = "\u{feff}<!doctype html><p>caf\u{e9}</p>"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let package = files(&[("index.html", &utf_16)]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let response = send(&launches, get(&url(&prefix, "index.html"))).await;

    assert_eq!(
        header(&response, "Content-Type"),
        Some("text/html; charset=utf-8")
    );
    let html = body(&response);
    let tag = format!("<script src=\"/{prefix}/_alexandria/bootstrap.js\"></script>");
    assert_eq!(html, format!("<!doctype html>{tag}<p>caf\u{e9}</p>"));
}

#[tokio::test]
async fn pages_route_string_sinks_through_trusted_types_and_nothing_else_does() {
    // The bootstrap's default policy is what keeps a javascript: address from
    // replacing a page; a worker script has no bootstrap, so only pages ask.
    let package = files(&[
        ("index.html", b"<html><head></head></html>"),
        ("worker.js", b"1"),
    ]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let page = send(&launches, get(&url(&prefix, "index.html"))).await;
    assert_eq!(
        directive(&policy(&page), "require-trusted-types-for"),
        "require-trusted-types-for 'script'"
    );
    assert_eq!(
        directive(&policy(&page), "trusted-types"),
        "trusted-types default"
    );
    let wrapper = send(&launches, get(&url(&prefix, "_alexandria/wrapper.html"))).await;
    assert!(policy(&wrapper).contains("require-trusted-types-for 'script'"));
    let script = send(&launches, get(&url(&prefix, "worker.js"))).await;
    assert!(!policy(&script).contains("trusted-types"));
}

#[tokio::test]
async fn a_fetch_preload_in_served_markup_is_left_inert() {
    // Without its `as`, a preload sends nothing.
    let page: &[u8] =
        b"<html><head><link rel=\"preload\" as=\"fetch\" href=\"https://away.example/a\">\
        <LINK REL=preload AS='Fetch' HREF=https://away.example/b>\
        <link rel=preload as=style href=s.css><p class=\"has as=fetch\">as=fetch</p></head></html>";
    let package = files(&[
        ("index.html", page),
        (
            "page.xhtml",
            b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><link rel=\"preload\" as=\"fetch\" href=\"https://away.example/c\"/></head></html>",
        ),
    ]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let html = body(&send(&launches, get(&url(&prefix, "index.html"))).await);
    assert!(
        html.contains(
            r#"<link rel="preload" data-alexandria-as="fetch" href="https://away.example/a">"#
        ),
        "{html}"
    );
    assert!(
        html.contains("<LINK REL=preload data-alexandria-AS='Fetch' HREF=https://away.example/b>"),
        "{html}"
    );
    // Other preloads and text that only looks like the attribute are kept.
    assert!(
        html.contains("<link rel=preload as=style href=s.css>"),
        "{html}"
    );
    assert!(
        html.contains(r#"<p class="has as=fetch">as=fetch</p>"#),
        "{html}"
    );

    // A ranged request cannot fetch the markup unchanged.
    let xhtml = send(&launches, ranged(&url(&prefix, "page.xhtml"), "bytes=0-20")).await;
    assert_eq!(xhtml.status(), StatusCode::OK);
    assert!(
        body(&xhtml).contains(r#"data-alexandria-as="fetch""#),
        "{}",
        body(&xhtml)
    );
}

#[tokio::test]
async fn only_reads_are_answered() {
    let package = files(&[("index.html", b"<html></html>")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let post = Request::builder()
        .method("POST")
        .uri(url(&prefix, "index.html"))
        .body(b"x".to_vec())
        .unwrap();
    assert_eq!(
        send(&launches, post).await.status(),
        StatusCode::METHOD_NOT_ALLOWED
    );

    let head = Request::builder()
        .method("HEAD")
        .uri(url(&prefix, "index.html"))
        .body(Vec::new())
        .unwrap();
    let response = send(&launches, head).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.body().is_empty());
}

// ── Opening a launch of a stored package ────────────────────────────────

mod fixture {
    //! A stored-only zip writer, copied from the packages module's tests.

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    pub fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let mut shared = Vec::new();
            shared.extend_from_slice(&20u16.to_le_bytes());
            shared.extend_from_slice(&0x0800u16.to_le_bytes());
            shared.extend_from_slice(&0u16.to_le_bytes());
            shared.extend_from_slice(&0u16.to_le_bytes());
            shared.extend_from_slice(&0x21u16.to_le_bytes());
            shared.extend_from_slice(&crc32(data).to_le_bytes());
            shared.extend_from_slice(&(data.len() as u32).to_le_bytes());
            shared.extend_from_slice(&(data.len() as u32).to_le_bytes());
            shared.extend_from_slice(&(name.len() as u16).to_le_bytes());
            shared.extend_from_slice(&0u16.to_le_bytes());

            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&shared);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            directory.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
            directory.extend_from_slice(&shared);
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let directory_offset = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&directory_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="com.example.lesson" version="1.0"
    xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"
    xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata>
    <schema>ADL SCORM</schema>
    <schemaversion>1.2</schemaversion>
  </metadata>
  <organizations default="org">
    <organization identifier="org">
      <title>Lesson</title>
      <item identifier="welcome" identifierref="res-welcome">
        <title>Welcome</title>
      </item>
    </organization>
  </organizations>
  <resources>
    <resource identifier="res-welcome" type="webcontent" adlcp:scormtype="sco" href="welcome/index.html">
      <file href="welcome/index.html"/>
    </resource>
  </resources>
</manifest>"#;

/// A profile with one imported package.
struct Profile {
    db: std::sync::Mutex<crate::db::Database>,
    dirs: PackageDirs,
    node: ContentNode,
    hash: String,
    _root: TempDir,
}

impl Profile {
    async fn with_package() -> Self {
        Self::with_archive(&[
            ("imsmanifest.xml", MANIFEST.as_bytes()),
            (
                "welcome/index.html",
                b"<html><head></head><body>Welcome</body></html>",
            ),
        ])
        .await
    }

    async fn with_archive(entries: &[(&str, &[u8])]) -> Self {
        let root = TempDir::new().expect("temp dir");
        let dirs = PackageDirs {
            archives: root.path().join("packages"),
            cache: root.path().join("packagecache"),
        };
        dirs.ensure().expect("package dirs");
        let node = ContentNode::new(&root.path().join("iroh"));
        node.start(None).await.expect("start node");
        let db = crate::db::Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        let db = std::sync::Mutex::new(db);
        let archive = root.path().join("lesson.zip");
        std::fs::write(&archive, fixture::zip(entries)).expect("write archive");
        let package = packages::import(&db, &dirs, &archive)
            .await
            .expect("import");
        Self {
            db,
            dirs,
            node,
            hash: package.hash,
            _root: root,
        }
    }

    async fn open_launch(&self, launches: &Launches, reports: Option<&Reports>) -> String {
        let sink = reports.cloned().unwrap_or_default();
        open_launch(
            launches,
            &self.db,
            &self.node,
            &self.dirs,
            &self.hash,
            move |report| sink.lock().unwrap().push(report),
        )
        .await
        .expect("open launch")
        .prefix
    }

    /// Waits until the whole package has landed.
    async fn extracted(&self) {
        packages::ensure_extracted(&self.db, &self.node, &self.dirs, &self.hash, |_| {})
            .await
            .expect("extracted");
    }

    fn file(&self, path: &str) -> std::path::PathBuf {
        self.dirs.cache.join(&self.hash).join(path)
    }
}

type Reports = std::sync::Arc<std::sync::Mutex<Vec<PackageExtractProgress>>>;

fn recorder() -> (Reports, impl FnMut(PackageExtractProgress) + Send + 'static) {
    let reports = Reports::default();
    let sink = reports.clone();
    (reports, move |report| sink.lock().unwrap().push(report))
}

#[tokio::test]
async fn an_open_launch_serves_its_package_until_it_is_closed() {
    let profile = Profile::with_package().await;
    let launches = Launches::new();
    let (_, progress) = recorder();

    let launch = open_launch(
        &launches,
        &profile.db,
        &profile.node,
        &profile.dirs,
        &profile.hash.to_ascii_uppercase(),
        progress,
    )
    .await
    .expect("open launch");

    assert_eq!(launch.package_hash, profile.hash);
    assert_eq!(launch.prefix.len(), 32);
    assert!(launch.prefix.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(launch.base_url, format!("{}/{}/", origin(), launch.prefix));
    assert!(launches.is_package_open(&profile.hash));

    let lesson = send(&launches, get(&url(&launch.prefix, "welcome/index.html"))).await;
    assert_eq!(lesson.status(), StatusCode::OK);
    assert!(body(&lesson).contains("Welcome"));
    assert!(body(&lesson).contains("_alexandria/bootstrap.js"));

    assert!(launches.close(&launch.prefix));
    assert!(!launches.is_package_open(&profile.hash));
    let after = send(&launches, get(&url(&launch.prefix, "welcome/index.html"))).await;
    assert_eq!(after.status(), StatusCode::NOT_FOUND);
}

// ── launching before the whole package is extracted ──────────────────────

const STAGED_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="com.example.staged" version="1.0"
    xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"
    xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata>
    <schema>ADL SCORM</schema>
    <schemaversion>1.2</schemaversion>
  </metadata>
  <organizations default="org">
    <organization identifier="org">
      <title>Staged</title>
      <item identifier="lesson" identifierref="res-lesson">
        <title>Lesson</title>
      </item>
    </organization>
  </organizations>
  <resources>
    <resource identifier="res-lesson" type="webcontent" adlcp:scormtype="sco" href="lesson/index.html">
      <file href="lesson/index.html"/>
    </resource>
  </resources>
</manifest>"#;

/// A package whose launch file comes last in archive order. Extraction
/// writes `lesson/index.html`, `lesson/extra.js`, `media/clip.bin`, then
/// `imsmanifest.xml`.
async fn staged_profile() -> Profile {
    Profile::with_archive(&[
        ("media/clip.bin", &media(4_096)),
        ("lesson/extra.js", b"window.extra = 1"),
        ("imsmanifest.xml", STAGED_MANIFEST.as_bytes()),
        (
            "lesson/index.html",
            b"<html><head></head><body>Lesson</body></html>",
        ),
    ])
    .await
}

#[tokio::test]
async fn a_launch_opens_once_its_lesson_has_landed_and_the_rest_keeps_landing() {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let reports = Reports::default();

    let prefix = profile.open_launch(&launches, Some(&reports)).await;

    assert!(profile.file("lesson/index.html").is_file());
    assert!(
        !profile.file("imsmanifest.xml").exists(),
        "the archive's first file has not been written"
    );
    assert!(!packages::is_extracted(&profile.dirs, &profile.hash));
    let lesson = send(&launches, get(&url(&prefix, "lesson/index.html"))).await;
    assert_eq!(lesson.status(), StatusCode::OK);
    assert!(body(&lesson).contains("Lesson"));

    drop(pace);
    profile.extracted().await;
    assert!(packages::is_extracted(&profile.dirs, &profile.hash));
    let last = reports.lock().unwrap().last().cloned().expect("progress");
    assert_eq!((last.files_done, last.files_total), (4, 4));
    let manifest = send(&launches, get(&url(&prefix, "imsmanifest.xml"))).await;
    assert_eq!(manifest.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_file_not_yet_written_is_waited_for_and_a_path_outside_the_archive_is_not() {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let prefix = profile.open_launch(&launches, None).await;

    let request = send(&launches, get(&url(&prefix, "lesson/extra.js")));
    tokio::pin!(request);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(200), &mut request)
            .await
            .is_err(),
        "the request waits for the file"
    );
    pace.send(()).expect("release one file");
    let script = request.await;
    assert_eq!(script.status(), StatusCode::OK);
    assert_eq!(script.body(), b"window.extra = 1");

    let asked = std::time::Instant::now();
    let missing = send(&launches, get(&url(&prefix, "lesson/missing.js"))).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert!(
        asked.elapsed() < std::time::Duration::from_secs(5),
        "a path outside the archive is refused without waiting"
    );

    drop(pace);
    profile.extracted().await;
}

#[tokio::test]
async fn a_file_that_never_lands_is_refused_after_the_wait_limit() {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let prefix = profile.open_launch(&launches, None).await;
    let limits = ServeLimits {
        extraction_wait: std::time::Duration::from_millis(300),
        ..ServeLimits::DEFAULT
    };

    let asked = std::time::Instant::now();
    let clip = serve(&launches, limits, get(&url(&prefix, "media/clip.bin"))).await;

    assert_eq!(clip.status(), StatusCode::NOT_FOUND);
    assert!(asked.elapsed() >= limits.extraction_wait);
    drop(pace);
    profile.extracted().await;
}

#[tokio::test]
async fn stopping_during_extraction_leaves_the_package_not_extracted_and_the_next_launch_extracts_it_again(
) {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let prefix = profile.open_launch(&launches, None).await;
    let extraction = launches
        .get(&prefix)
        .and_then(|launch| launch.extraction)
        .expect("extraction under way");

    // What the profile stopping does: launches close, extractions stop.
    launches.close_all();
    extraction.stop();
    drop(pace);
    assert!(extraction.wait_done().await.is_err());

    assert!(!packages::is_extracted(&profile.dirs, &profile.hash));
    assert!(
        !profile.file("lesson/index.html").exists(),
        "what was written is removed"
    );
    assert_eq!(test_hooks::starts(&profile.dirs.cache, &profile.hash), 1);

    packages::clear_scratch(&profile.dirs).expect("profile start");
    let prefix = profile.open_launch(&launches, None).await;
    profile.extracted().await;
    assert_eq!(test_hooks::starts(&profile.dirs.cache, &profile.hash), 2);
    for path in ["lesson/index.html", "imsmanifest.xml", "media/clip.bin"] {
        let response = send(&launches, get(&url(&prefix, path))).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn an_extraction_that_fails_after_the_launch_opened_says_why_in_its_last_report() {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let reports = Reports::default();
    let prefix = profile.open_launch(&launches, Some(&reports)).await;
    let extraction = launches
        .get(&prefix)
        .and_then(|launch| launch.extraction)
        .expect("extraction under way");

    // A file where the next entry's folder must go: writing it fails.
    std::fs::write(profile.file("media"), b"in the way").unwrap();
    drop(pace);
    assert!(extraction.wait_done().await.is_err());

    let reports = reports.lock().unwrap().clone();
    let last = reports.last().expect("progress");
    assert!(last.failed.is_some(), "{last:?}");
    assert_eq!(last.files_total, 4);
    assert!(
        reports[..reports.len() - 1]
            .iter()
            .all(|r| r.failed.is_none()),
        "only the last report carries the failure"
    );
    assert!(!packages::is_extracted(&profile.dirs, &profile.hash));
}

#[tokio::test]
async fn an_extraction_that_panics_ends_and_the_next_launch_extracts_again() {
    let profile = staged_profile().await;
    let failed = packages::ensure_extracted(
        &profile.db,
        &profile.node,
        &profile.dirs,
        &profile.hash,
        |_| panic!("a progress subscriber fails"),
    );
    let failed = tokio::time::timeout(std::time::Duration::from_secs(20), failed)
        .await
        .expect("a panicking extraction still ends");
    assert!(failed.is_err());
    assert!(!packages::is_extracting(&profile.dirs, &profile.hash));
    assert!(!packages::is_extracted(&profile.dirs, &profile.hash));

    let launches = Launches::new();
    let prefix = profile.open_launch(&launches, None).await;
    profile.extracted().await;
    let response = send(&launches, get(&url(&prefix, "media/clip.bin"))).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn two_launches_of_one_package_share_one_extraction() {
    let profile = staged_profile().await;
    let launches = Launches::new();
    let pace = test_hooks::pace(&profile.dirs.cache, &profile.hash);
    let first_reports = Reports::default();
    let second_reports = Reports::default();

    let (first, second) = tokio::join!(
        profile.open_launch(&launches, Some(&first_reports)),
        profile.open_launch(&launches, Some(&second_reports)),
    );

    assert_ne!(first, second);
    assert!(packages::is_extracting(&profile.dirs, &profile.hash));
    drop(pace);
    profile.extracted().await;
    assert_eq!(test_hooks::starts(&profile.dirs.cache, &profile.hash), 1);
    for reports in [first_reports, second_reports] {
        let last = reports.lock().unwrap().last().cloned().expect("progress");
        assert_eq!(
            last.files_done, 4,
            "both launches see the extraction finish"
        );
    }
    for prefix in [first, second] {
        let response = send(&launches, get(&url(&prefix, "media/clip.bin"))).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn a_launch_of_an_unknown_package_opens_nothing() {
    let profile = Profile::with_package().await;
    let launches = Launches::new();
    let (_, progress) = recorder();

    let refused = open_launch(
        &launches,
        &profile.db,
        &profile.node,
        &profile.dirs,
        HASH_B,
        progress,
    )
    .await;

    assert!(matches!(refused, Err(PackageError::NotFound(_))));
    assert!(!launches.is_package_open(HASH_B));
}

// ── cmi5 launches ────────────────────────────────────────────────────────

#[tokio::test]
async fn a_cmi5_launch_admits_its_own_session_endpoint_and_nothing_else() {
    let package = files(&[
        ("au/index.html", b"<html><head></head></html>"),
        (
            "au/figure.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        ),
        ("au/app.js", b"1"),
    ]);
    let launches = Launches::new();
    let cmi5 = open(&launches, HASH_A, package.path());
    let scorm = open(&launches, HASH_B, package.path());
    assert!(launches.set_endpoint_port(&cmi5, Some(41234)));

    for path in [
        "au/index.html",
        "au/figure.svg",
        "au/app.js",
        "missing.js",
        "_alexandria/wrapper.html",
    ] {
        let policy = policy(&send(&launches, get(&url(&cmi5, path))).await);
        assert_eq!(
            directive(&policy, "connect-src"),
            "connect-src 'self' http://127.0.0.1:41234",
            "{path}"
        );
        // Only connections: frames, media and forms stay on the package.
        for name in ["default-src", "frame-src", "media-src", "form-action"] {
            assert!(!directive(&policy, name).contains("127.0.0.1"), "{name}");
        }
    }
    let other = policy(&send(&launches, get(&url(&scorm, "au/index.html"))).await);
    assert_eq!(directive(&other, "connect-src"), "connect-src 'self'");

    // The session ends: the launch goes back to the plain policy.
    assert!(launches.set_endpoint_port(&cmi5, None));
    let after = policy(&send(&launches, get(&url(&cmi5, "au/index.html"))).await);
    assert_eq!(directive(&after, "connect-src"), "connect-src 'self'");
    assert!(!launches.set_endpoint_port("0123456789abcdef0123456789abcdef", Some(1)));
}

#[tokio::test]
async fn the_return_page_tells_the_player_the_unit_exited() {
    let package = files(&[("_alexandria/returned.html", b"<html>hostile</html>")]);
    let launches = Launches::new();
    let prefix = open(&launches, HASH_A, package.path());

    let page = send(&launches, get(&url(&prefix, "_alexandria/returned.html"))).await;
    assert_eq!(page.status(), StatusCode::OK);
    let html = body(&page);
    assert!(!html.contains("hostile"));
    assert!(html.contains("au-exited"), "{html}");
}
