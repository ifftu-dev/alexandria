//! What plugin pages and package pages have in common: untrusted markup and
//! script that the app's own script runs ahead of.
//!
//! - [`insert_first`] puts that script at the start of the document, ahead of
//!   anything the page wrote.
//! - [`document`] renames the attributes no page may use: a `<link>` that
//!   warms up a connection or preloads with `as=fetch`, which engines do not
//!   hold to the content policy, and `shadowrootmode`, which makes a shadow
//!   root the bootstrap would not see.
//! - [`TRUSTED_TYPES`] and [`NOT_A_DOCUMENT`] are the parts of the content
//!   policy both schemes use.
//! - [`FRAME_SCRIPT`] is run by the webview itself in every frame, frames that
//!   load no served page included.
//!
//! On macOS, iOS and Linux `webkit_network` also has WebKit refuse every
//! request to another host, whichever frame or element makes it. Nothing
//! is served before it does or, on Linux, could not ([`when_limited`]).

use std::collections::BTreeSet;
use std::ops::Range;

use tauri::http::Request;

/// A page's bootstrap: the shared limits and the named file in one function.
macro_rules! bootstrap_with_limits {
    ($file:literal) => {
        concat!(
            "(function () {\n'use strict';\n",
            include_str!("network_interfaces.js"),
            include_str!("content_limits.js"),
            include_str!($file),
            "})();\n"
        )
    };
}

pub(crate) const PLUGIN_BOOTSTRAP: &str = bootstrap_with_limits!("plugins/bootstrap.js");
pub(crate) const PACKAGE_BOOTSTRAP: &str = bootstrap_with_limits!("package_serving/bootstrap.js");

/// Runs at the start of every document in every webview, the app's page
/// included: nothing in the app uses these interfaces.
const FRAME_SCRIPT: &str = concat!(
    "(function () {\n'use strict';\n",
    include_str!("network_interfaces.js"),
    "hideNetworkInterfaces(window);\n})();\n"
);

/// Has every webview run [`FRAME_SCRIPT`] in all its frames.
pub fn frame_limits<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("frame-limits")
        .js_init_script_on_all_frames(FRAME_SCRIPT)
        .build()
}

/// For pages, and for a PDF, whose frame is limited like any other: string
/// sinks go through the bootstrap's default policy, and no other policy can be
/// made. Not for a script, which a worker may run without a bootstrap.
pub(crate) const TRUSTED_TYPES: [(&str, &str); 2] = [
    ("require-trusted-types-for", "'script'"),
    ("trusted-types", "default"),
];

/// For script files: a frame shows none. Loading one as a script or a worker
/// does not ask this directive.
pub(crate) const NOT_A_DOCUMENT: (&str, &str) = ("frame-ancestors", "'none'");

/// Whether a request is for a service worker's script, which neither scheme
/// serves: a service worker would answer for the pages under it.
pub(crate) fn is_for_service_worker<T>(request: &Request<T>) -> bool {
    request.headers().contains_key("service-worker")
}

/// Calls `answer` with whether content may be served, once the webview's own
/// limits are in place or have failed; at once where there are none to wait
/// for.
pub(crate) fn when_limited(answer: impl FnOnce(bool) + Send + 'static) {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
    crate::webkit_network::when_installed(answer);
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "linux")))]
    answer(true);
}

/// A document as it may be served: read as the browser will decode it, with
/// every attribute no page may use renamed. The second value says whether it
/// became UTF-8. `None` for one made to take far longer to read than its size.
pub(crate) fn document(page: Vec<u8>) -> Option<(Vec<u8>, bool)> {
    let (page, utf8) = readable(page);
    Some((inert_markup(page)?, utf8))
}

/// Puts `script` where the document's first element goes: at the very start,
/// after only a byte-order mark and, when there is a doctype, the whitespace,
/// comments and doctype before it (so the page keeps its rendering mode).
/// Nothing later in the page is looked at, so a `<head` inside a comment, in
/// a string or after the page's own script cannot move it.
pub(crate) fn insert_first(page: &[u8], script: &str) -> Vec<u8> {
    let at = document_start(page);
    let mut out = Vec::with_capacity(page.len() + script.len());
    out.extend_from_slice(&page[..at]);
    out.extend_from_slice(script.as_bytes());
    out.extend_from_slice(&page[at..]);
    out
}

/// Where the document's first element may go: past a UTF-8 byte-order mark
/// and, when a doctype follows only whitespace, comments and processing
/// instructions, past that doctype. Otherwise right after the byte-order
/// mark: a script there is still the document's first element.
fn document_start(page: &[u8]) -> usize {
    let bom = if page.starts_with(b"\xef\xbb\xbf") {
        3
    } else {
        0
    };
    let mut at = bom;
    loop {
        while matches!(page.get(at), Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')) {
            at += 1;
        }
        let rest = &page[at..];
        let skipped = if let Some(body) = rest.strip_prefix(b"<!--") {
            comment_length(body).map(|length| 4 + length)
        } else if rest.starts_with(b"<?") {
            // The HTML parser reads `<?...>` (an XML prolog) as a comment.
            rest.iter().position(|&b| b == b'>').map(|close| close + 1)
        } else if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case(b"<!doctype") {
            // A doctype ends at its first `>`, quoted identifiers or not.
            return match rest.iter().position(|&b| b == b'>') {
                Some(close) => at + close + 1,
                None => bom,
            };
        } else {
            None
        };
        match skipped {
            Some(length) => at += length,
            None => return bom,
        }
    }
}

/// The length of a comment's body after `<!--`, up to and including its
/// end, as the HTML parser ends it: at once for `<!-->` and `<!--->`, else
/// at the first `-->` or `--!>`. `None` when it never ends.
fn comment_length(body: &[u8]) -> Option<usize> {
    if body.starts_with(b">") {
        return Some(1);
    }
    if body.starts_with(b"->") {
        return Some(2);
    }
    let close = body.windows(3).position(|w| w == b"-->").map(|i| i + 3);
    let bang = body.windows(4).position(|w| w == b"--!>").map(|i| i + 4);
    match (close, bang) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// A page as bytes that read the same here and in the browser, which finds
/// tags after decoding. UTF-16 and ISO-2022-JP, the encodings in which ASCII
/// text is not ASCII bytes in a row, become UTF-8, and the second value says
/// so; every other page keeps its own encoding. UTF-16 needs no byte-order
/// mark: an XML document's first `<` tells. An escape byte outside ISO-2022-JP
/// has no meaning in a page and becomes a space.
fn readable(page: Vec<u8>) -> (Vec<u8>, bool) {
    const ESCAPE: u8 = 0x1b;
    let declares_2022_jp = || {
        let label = |label: &[u8]| {
            page.windows(label.len())
                .any(|w| w.eq_ignore_ascii_case(label))
        };
        label(b"iso-2022-jp") || label(b"csiso2022jp")
    };
    let encoding = match page.as_slice() {
        [0xff, 0xfe, ..] | [b'<', 0, ..] => encoding_rs::UTF_16LE,
        [0xfe, 0xff, ..] | [0, b'<', ..] => encoding_rs::UTF_16BE,
        _ if !page.contains(&ESCAPE) => return (page, false),
        _ if declares_2022_jp() => encoding_rs::ISO_2022_JP,
        _ => {
            let spaced = page.iter().map(|&b| if b == ESCAPE { b' ' } else { b });
            return (spaced.collect(), false);
        }
    };
    (encoding.decode(&page).0.into_owned().into_bytes(), true)
}

/// What a refused attribute's name is given in front.
const PREFIX: &[u8] = b"data-alexandria-";

/// `page` with every attribute no page may use renamed (see the module
/// docs). Every `<link` and `<template` is read as a tag of its own, wherever
/// it stands, so what surrounds one cannot hide it. A document type's
/// declaration that could hold either unseen is spoiled ([`hides_markup`]).
/// The rest of the page is left byte for byte. `None` for a page made to take
/// far longer to read than its size.
fn inert_markup(page: Vec<u8>) -> Option<Vec<u8>> {
    let mut refused = BTreeSet::new();
    let mut budget = page.len().saturating_mul(16).saturating_add(1 << 20);
    for at in 0..page.len() {
        if page[at] != b'<' {
            continue;
        }
        let end = if let Some((tag, after)) = tag_at(&page, at) {
            read_tag(&page, after, tag, &mut refused)
        } else if let Some((hides, end)) = hides_markup(&page, at) {
            if hides {
                refused.insert(at + 2);
            }
            end
        } else {
            continue;
        };
        budget = budget.checked_sub(end - at)?;
    }
    if refused.is_empty() {
        return Some(page);
    }
    let mut out = Vec::with_capacity(page.len() + refused.len() * PREFIX.len());
    let mut copied = 0;
    for at in refused {
        out.extend_from_slice(&page[copied..at]);
        out.extend_from_slice(PREFIX);
        copied = at;
    }
    out.extend_from_slice(&page[copied..]);
    Some(out)
}

#[derive(Clone, Copy)]
enum Tag {
    Link,
    Template,
}

/// The tag that starts at `at` and where its attributes start. The name may
/// carry a namespace prefix, as in an XML document.
fn tag_at(page: &[u8], at: usize) -> Option<(Tag, usize)> {
    // Up to the next `<` at most, so however long the names are, each byte is
    // looked at a fixed number of times.
    let named = |from: usize| {
        let length = page[from..]
            .iter()
            .position(|&b| is_space(b) || matches!(b, b'/' | b'>' | b':' | b'<'))?;
        (page[from + length] != b'<').then_some((&page[from..from + length], from + length))
    };
    let (mut name, mut after) = named(at + 1)?;
    if page[after] == b':' {
        (name, after) = named(after + 1)?;
    }
    if name.eq_ignore_ascii_case(b"link") {
        Some((Tag::Link, after))
    } else if name.eq_ignore_ascii_case(b"template") {
        Some((Tag::Template, after))
    } else {
        None
    }
}

/// For a document type's `<!ATTLIST` or `<!ENTITY` at `at`: whether it could
/// hold markup or attributes [`tag_at`] does not see, and where reading ended.
/// Default attributes do, and so does an entity written with a character
/// reference or a parameter entity. HTML has no such declarations.
fn hides_markup(page: &[u8], at: usize) -> Option<(bool, usize)> {
    let rest = &page[at..];
    if rest.starts_with(b"<!ATTLIST") {
        return Some((true, at + 9));
    }
    if !rest.starts_with(b"<!ENTITY") {
        return None;
    }
    let find = |from: usize, wanted: &dyn Fn(u8) -> bool| {
        let length = page[from..].iter().position(|&b| wanted(b));
        length.map(|length| from + length)
    };
    let end = find(at, &|b| matches!(b, b'"' | b'\''))
        .and_then(|open| find(open + 1, &|b| b == page[open]));
    let declaration = &page[at..end.unwrap_or(page.len())];
    let hides =
        end.is_none() || declaration.contains(&b'%') || declaration.windows(2).any(|w| w == b"&#");
    Some((hides, at + declaration.len()))
}

/// Reads the attributes from `i` as the HTML parser does, adds where each
/// refused one starts, and returns where the tag ends.
fn read_tag(page: &[u8], mut i: usize, tag: Tag, refused: &mut BTreeSet<usize>) -> usize {
    let skip = |mut i: usize, skipped: fn(u8) -> bool| {
        while page.get(i).is_some_and(|&b| skipped(b)) {
            i += 1;
        }
        i
    };
    loop {
        i = skip(i, |b| is_space(b) || b == b'/');
        if i >= page.len() || page[i] == b'>' {
            return i;
        }
        let start = i;
        i = skip(i + 1, |b| !is_space(b) && !matches!(b, b'/' | b'>' | b'='));
        let name = start..i;
        i = skip(i, is_space);
        let mut value: Range<usize> = i..i;
        if page.get(i) == Some(&b'=') {
            i = skip(i + 1, is_space);
            value = match page.get(i) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let from = i + 1;
                    let length = page[from..].iter().position(|&b| b == quote);
                    let to = length.map_or(page.len(), |length| from + length);
                    i = (to + 1).min(page.len());
                    from..to
                }
                _ => {
                    let from = i;
                    i = skip(i, |b| !is_space(b) && b != b'>');
                    from..i
                }
            };
        }
        if is_refused(tag, &page[name], &page[value]) {
            refused.insert(start);
        }
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Whether an attribute, as written, is left out. A character reference in
/// `as` or `rel` is never needed, so it is not read.
fn is_refused(tag: Tag, name: &[u8], value: &[u8]) -> bool {
    let named = |wanted: &[u8]| name.eq_ignore_ascii_case(wanted);
    match tag {
        Tag::Template => named(b"shadowrootmode"),
        Tag::Link if named(b"as") => {
            value.contains(&b'&') || value.trim_ascii().eq_ignore_ascii_case(b"fetch")
        }
        Tag::Link if named(b"rel") => {
            value.contains(&b'&')
                || value.split(|&b| is_space(b)).any(|token| {
                    token.eq_ignore_ascii_case(b"preconnect")
                        || token.eq_ignore_ascii_case(b"dns-prefetch")
                })
        }
        Tag::Link => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inert(page: &str) -> String {
        String::from_utf8(inert_markup(page.into()).expect("page is read")).unwrap()
    }

    #[test]
    fn links_that_connect_ahead_lose_their_rel_or_as() {
        for (page, expected) in [
            (
                "<link rel=preconnect href=//a.example>",
                "<link data-alexandria-rel=preconnect href=//a.example>",
            ),
            (
                "<LINK href=x REL='icon DNS-Prefetch'/>",
                "<LINK href=x data-alexandria-REL='icon DNS-Prefetch'/>",
            ),
            (
                "<link rel=preload as = \" fetch \" href=x>",
                "<link rel=preload data-alexandria-as = \" fetch \" href=x>",
            ),
            // Written with a character reference.
            (
                "<link rel=\"pre&#99;onnect\" href=x>",
                "<link data-alexandria-rel=\"pre&#99;onnect\" href=x>",
            ),
            // After another attribute's `>` and quotes.
            (
                "<link title=\">'\" rel=preconnect>",
                "<link title=\">'\" data-alexandria-rel=preconnect>",
            ),
            // Both of two, and with no space between attributes.
            (
                "<link rel=\"preconnect\"rel=dns-prefetch>",
                "<link data-alexandria-rel=\"preconnect\"data-alexandria-rel=dns-prefetch>",
            ),
            // Inside what looks like another tag's text.
            (
                "<p title=\"<link x='\"><link rel=preconnect><p title=\"'\">",
                "<p title=\"<link x='\"><link data-alexandria-rel=preconnect><p title=\"'\">",
            ),
            (
                "<x:link rel=\"preconnect\"/>",
                "<x:link data-alexandria-rel=\"preconnect\"/>",
            ),
        ] {
            assert_eq!(inert(page), expected);
        }
    }

    #[test]
    fn a_template_never_makes_a_shadow_root() {
        for (page, expected) in [
            (
                "<template shadowrootmode=open>",
                "<template data-alexandria-shadowrootmode=open>",
            ),
            (
                "<TEMPLATE/ShadowRootMode='closed'>",
                "<TEMPLATE/data-alexandria-ShadowRootMode='closed'>",
            ),
            (
                "<template\nid=\"a>b\"\tshadowrootmode>",
                "<template\nid=\"a>b\"\tdata-alexandria-shadowrootmode>",
            ),
        ] {
            assert_eq!(inert(page), expected);
        }
    }

    #[test]
    fn everything_else_is_left_byte_for_byte() {
        for page in [
            "<link rel=\"stylesheet\" href=\"a.css\"><link rel=preload as=style href=b.css>",
            "<template id=t><p rel=preconnect as=fetch></template>",
            "<linking rel=preconnect><p>rel=preconnect</p>",
            "<script>if ('shadowRootMode' in t && t.shadowrootmode) { a = '<link' }</script>",
            "a:link { color: red } <",
            "",
        ] {
            assert_eq!(inert(page), page);
        }
        let bytes = b"<p>caf\xe9</p><link rel=icon>";
        assert_eq!(inert_markup(bytes.to_vec()).as_deref(), Some(&bytes[..]));
    }

    #[test]
    fn a_page_made_to_be_slow_to_read_is_refused() {
        assert!(inert_markup("<link rel=icon>".repeat(100_000).into()).is_some());
        assert_eq!(inert_markup("<link x=".repeat(100_000).into()), None);
        assert_eq!(inert_markup("<!ENTITY a ".repeat(100_000).into()), None);
    }

    #[test]
    fn a_namespace_prefix_of_any_length_is_read() {
        let prefix = "p".repeat(5_000);
        assert_eq!(
            inert(&format!("<{prefix}:link rel=\"preconnect\"/>")),
            format!("<{prefix}:link data-alexandria-rel=\"preconnect\"/>")
        );
    }

    #[test]
    fn a_declaration_that_could_hold_markup_unseen_is_spoiled() {
        for (page, expected) in [
            (
                "<!ATTLIST link rel CDATA \"x\">",
                "<!data-alexandria-ATTLIST link rel CDATA \"x\">",
            ),
            (
                "<!ENTITY a \"&#60;link/>\">",
                "<!data-alexandria-ENTITY a \"&#60;link/>\">",
            ),
            ("<!ENTITY % a 'x'>", "<!data-alexandria-ENTITY % a 'x'>"),
            // An entity is otherwise text like any other.
            (
                "<!ENTITY a '<link rel=\"preconnect\"/>'>",
                "<!ENTITY a '<link data-alexandria-rel=\"preconnect\"/>'>",
            ),
            (
                "<!ENTITY ns_svg \"http://www.w3.org/2000/svg\"><g>100% &#169;</g>",
                "<!ENTITY ns_svg \"http://www.w3.org/2000/svg\"><g>100% &#169;</g>",
            ),
        ] {
            assert_eq!(inert(page), expected);
        }
    }

    #[test]
    fn a_page_is_read_as_the_browser_will_decode_it() {
        let (page, utf8) = readable(
            b"<meta charset=iso-2022-jp><template shadow\x1b(Brootmode=open>\x1b$B$\"\x1b(B"
                .to_vec(),
        );
        assert!(utf8);
        assert_eq!(
            String::from_utf8(page).unwrap(),
            "<meta charset=iso-2022-jp><template shadowrootmode=open>\u{3042}"
        );
        let (page, utf8) = readable(b"caf\xe9 shadow\x1b(Brootmode".to_vec());
        assert!(!utf8);
        assert_eq!(page, b"caf\xe9 shadow (Brootmode");
        assert_eq!(readable(b"caf\xe9".to_vec()), (b"caf\xe9".to_vec(), false));
        let xml = "<?xml version=\"1.0\"?><a/>";
        for bytes in [u16::to_le_bytes, u16::to_be_bytes] {
            let utf_16 = xml.encode_utf16().flat_map(bytes).collect();
            assert_eq!(readable(utf_16), (xml.as_bytes().to_vec(), true));
        }
    }

    #[test]
    fn both_bootstraps_start_with_the_shared_limits_and_the_frame_script_with_its_part() {
        let limits = include_str!("content_limits.js");
        for script in [FRAME_SCRIPT, PLUGIN_BOOTSTRAP, PACKAGE_BOOTSTRAP] {
            assert!(script.starts_with("(function () {\n'use strict';\n"));
            assert!(script.contains(include_str!("network_interfaces.js")));
            assert_eq!(script.contains(limits), script != FRAME_SCRIPT);
        }
        // Served inline, so it must not close its own element.
        assert!(!PLUGIN_BOOTSTRAP.to_ascii_lowercase().contains("</script"));
        assert!(!PLUGIN_BOOTSTRAP.contains("<!--"));
    }

    #[test]
    fn every_webview_runs_the_frame_script_in_every_frame() {
        use tauri::plugin::Plugin;
        let plugin = frame_limits::<tauri::test::MockRuntime>();
        let script = plugin.initialization_script_2().expect("a script");
        assert!(!script.for_main_frame_only);
        assert_eq!(script.script, FRAME_SCRIPT);
    }

    /// The browser checks build their responses themselves, from the same
    /// sources (`tests/desktop-ui/contentLimits.ts`). This records what the
    /// handlers answer, for them to be compared with.
    ///
    /// `UPDATE_SERVED_RESPONSES=1 cargo test -p alexandria-node served_responses`
    #[tokio::test]
    async fn served_responses_are_the_ones_the_browser_checks_use() {
        use tauri::http::Response;

        let files = [
            ("index.html", "<!-- saved --><!doctype html><link rel=preload as=fetch href=a><template shadowrootmode=open>"),
            ("headless.html", "<!--<head>--><script src=\"app.js\"></script>"),
            ("app.js", "1"),
            ("handout.pdf", "%PDF-1.7"),
            ("drawing.svg", "<svg><x:link rel=\"preconnect\"/></svg>"),
            ("notes.txt", "<link rel=preconnect>"),
            ("style.css", "a {}"),
            ("missing.html", ""),
        ];
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cid = "b".repeat(64);
        std::fs::create_dir(root.join(&cid)).unwrap();
        for (name, text) in files.iter().filter(|(name, _)| *name != "missing.html") {
            std::fs::write(root.join(&cid).join(name), text).unwrap();
        }
        let launches = crate::package_serving::Launches::new();
        let prefix = launches.open("hash", &root.join(&cid)).unwrap().prefix;

        let answer = |response: Response<Vec<u8>>, own: &str| {
            let header = |name| {
                response.headers()[name]
                    .to_str()
                    .unwrap()
                    .replace(own, "OWN")
            };
            let policy = header("Content-Security-Policy");
            let nonce = policy
                .split("'nonce-")
                .nth(1)
                .and_then(|rest| rest.split('\'').next());
            let nonce = nonce.unwrap_or("none").to_string();
            let inline = format!("<script nonce=\"{nonce}\">{PLUGIN_BOOTSTRAP}</script>");
            let body = String::from_utf8(response.body().clone()).unwrap();
            serde_json::json!({
                "type": header("Content-Type"),
                "policy": policy.replace(&format!("'nonce-{nonce}'"), "'nonce-harness'"),
                "body": body.replace(&inline, "BOOTSTRAP").replace(own, "PREFIX"),
            })
        };
        let mut recorded = Vec::new();
        for (name, text) in files {
            let get = |uri: String| Request::builder().uri(uri).body(Vec::new()).unwrap();
            let package = crate::package_serving::serve(
                &launches,
                crate::package_serving::ServeLimits::DEFAULT,
                get(format!("package://localhost/{prefix}/{name}")),
            )
            .await;
            let plugin = crate::plugins::asset_protocol::handle(
                &root,
                get(format!("plugin://localhost/{cid}/{name}")),
            );
            recorded.push(serde_json::json!({
                "file": name,
                "text": text,
                "package": answer(package, &prefix),
                "plugin": answer(plugin, &format!("http://plugin.localhost/{cid}/")),
            }));
        }
        let recorded = serde_json::to_string_pretty(&recorded).unwrap() + "\n";
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/desktop-ui/served-responses.json"
        );
        if std::env::var_os("UPDATE_SERVED_RESPONSES").is_some() {
            std::fs::write(path, &recorded).unwrap();
        }
        assert_eq!(std::fs::read_to_string(path).unwrap_or_default(), recorded);
    }
}
