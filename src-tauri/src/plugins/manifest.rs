//! Plugin manifest parsing and semantic validation.
//!
//! The manifest is the authoritative declaration of a plugin's identity,
//! capabilities, and kinds. It is signed by the author's DID-Key and
//! content-addressed by BLAKE3 of its raw bytes. The shape is frozen at
//! `api_version = "1"` — a manifest written in 2026 must still parse in 2046.

use crate::crypto::did::{parse_short_did, Did, IdentityPublicKeys};
use crate::domain::plugin::{PluginCapability, PluginKind, PluginManifest};

/// Current host-supported manifest API version.
pub const SUPPORTED_API_VERSION: &str = "1";

/// Default iframe entry if the manifest doesn't override it.
pub const DEFAULT_ENTRY: &str = "ui/index.html";

/// Every platform the app runs on, in manifest spelling.
pub const ALL_PLATFORMS: [&str; 5] = ["macos", "windows", "linux", "ios", "android"];

/// Longest accepted `test_record` reference.
pub const MAX_TEST_RECORD_LEN: usize = 2048;

/// The platforms a manifest leaves out, in [`ALL_PLATFORMS`] order.
pub fn missing_platforms(manifest: &PluginManifest) -> Vec<&'static str> {
    ALL_PLATFORMS
        .iter()
        .copied()
        .filter(|p| !manifest.platforms.iter().any(|q| q == p))
        .collect()
}

/// Community plugins must declare every platform (spec decision 16): a
/// learner on any device can take a course that uses one. Installing one
/// that does not is refused, and a publishing tool can run the same check.
pub fn require_every_platform(manifest: &PluginManifest) -> Result<(), String> {
    let missing = missing_platforms(manifest);
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "this plugin does not declare every platform Alexandria runs on; its manifest leaves out: {}",
        missing.join(", ")
    ))
}

/// Parse the manifest JSON bytes and run structural validation.
/// Does *not* verify the signature — that's `verifier::verify_manifest`.
pub fn parse_and_validate(bytes: &[u8]) -> Result<PluginManifest, String> {
    let manifest: PluginManifest =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid plugin manifest JSON: {e}"))?;
    validate(&manifest)?;
    Ok(manifest)
}

/// Semantic validation: fields within bounds, DID parses, capabilities
/// are in the allowlist, etc. This is what makes the "no shell, no
/// arbitrary net" invariant a runtime check, not a gentleman's agreement.
pub fn validate(manifest: &PluginManifest) -> Result<(), String> {
    if manifest.api_version != SUPPORTED_API_VERSION {
        return Err(format!(
            "unsupported plugin api_version '{}' (host supports '{}')",
            manifest.api_version, SUPPORTED_API_VERSION
        ));
    }

    if manifest.name.trim().is_empty() {
        return Err("plugin manifest 'name' must be non-empty".into());
    }
    if manifest.id.trim().is_empty() {
        return Err("plugin manifest 'id' must be non-empty".into());
    }
    if manifest.version.trim().is_empty() {
        return Err("plugin manifest 'version' must be non-empty".into());
    }
    crate::plugins::identity::parse_version(&manifest.version)?;
    if manifest.kinds.is_empty() {
        return Err("plugin manifest must declare at least one kind".into());
    }

    // Author DID must be a valid short-form did:peer:4zQm...
    let author_did =
        parse_short_did(&manifest.author_did).map_err(|e| format!("invalid author_did: {e}"))?;
    if let Some(doc) = manifest.author_did_document.as_deref() {
        IdentityPublicKeys::from_long_did_matching_short(&author_did, doc)
            .map_err(|e| format!("invalid author_did_document: {e}"))?;
    }
    let _ = Did(manifest.author_did.clone());

    // Plugin id should namespace under the author DID. We require the
    // form `<author_did>#<slug>` so that two authors can't collide on
    // the same slug and so the id tracks the DID for key rotation.
    let Some((did_part, slug)) = manifest.id.split_once('#') else {
        return Err("plugin id must be of the form '<author_did>#<slug>'".into());
    };
    if did_part != manifest.author_did {
        return Err("plugin id's DID portion must match author_did".into());
    }
    if slug.trim().is_empty() || !slug.chars().all(is_slug_char) {
        return Err(
            "plugin id's slug portion must be non-empty and contain only [a-z0-9_-]".into(),
        );
    }

    // Capabilities: serde already parsed them into the enum, so the
    // protocol-level allowlist is enforced structurally — unknown
    // capability strings fail at deserialization with a clear error.
    // But we still reject duplicates to keep the UX predictable.
    let mut seen = std::collections::HashSet::new();
    for cap in &manifest.capabilities {
        if !seen.insert(*cap) {
            return Err(format!("duplicate capability declared: {}", cap.as_str()));
        }
    }

    // Kinds: for Phase 1 only `interactive` is runnable. `graded`
    // is accepted in the manifest (so Phase 1-era plugins can be
    // forward-compatible) but loading it will be refused by the
    // host until Phase 2 ships the Wasmtime grader runtime.
    // We don't reject the manifest here — the *load* path is the
    // right place to decide what a Phase-1 host will actually run.

    // A visual editor runs in the plugin's screen, so it needs one. A graded
    // plugin may have one too: its saved configuration is public (published
    // by hash), so it must hold nothing the grader keeps secret. The host
    // refuses an `author_config` carrying `grader_private`.
    if manifest.authoring && !manifest.kinds.contains(&PluginKind::Interactive) {
        return Err("visual authoring requires an interactive plugin".into());
    }

    // Platforms must be a subset of the known set.
    for p in &manifest.platforms {
        if !ALL_PLATFORMS.contains(&p.as_str()) {
            return Err(format!("unknown platform '{p}' in manifest"));
        }
    }

    if let Some(record) = &manifest.test_record {
        if record.trim().is_empty() || record.len() > MAX_TEST_RECORD_LEN {
            return Err(format!(
                "test_record must be a non-empty reference of at most {MAX_TEST_RECORD_LEN} characters"
            ));
        }
    }

    // Dependencies: each must be a plausible plugin id (`<did>#<slug>`),
    // must not be self-referential, and must not be duplicated. We do not
    // verify the dependency's author DID here — a plugin may legitimately
    // depend on another author's plugin; that the bytes resolve to a real,
    // installed bundle is enforced at install time, not parse time.
    let mut seen_deps = std::collections::HashSet::new();
    for dep in &manifest.dependencies {
        let Some((dep_did, dep_slug)) = dep.split_once('#') else {
            return Err(format!(
                "dependency '{dep}' must be of the form '<author_did>#<slug>'"
            ));
        };
        if dep_did.trim().is_empty()
            || dep_slug.trim().is_empty()
            || !dep_slug.chars().all(is_slug_char)
        {
            return Err(format!("dependency '{dep}' has a malformed id"));
        }
        if dep == &manifest.id {
            return Err("a plugin cannot depend on itself".into());
        }
        if !seen_deps.insert(dep.as_str()) {
            return Err(format!("duplicate dependency declared: {dep}"));
        }
    }

    // Settings: bounded, uniquely keyed, defaults within their own rules.
    // Unknown setting types parse (forward compatibility) and are skipped.
    crate::plugins::settings::validate_specs(&manifest.settings)?;

    // Entry path must be relative, no traversal. This is re-checked
    // at the asset-protocol layer too, but fail early on install.
    validate_relative_path(&manifest.entry, "entry")?;
    if let Some(icon) = &manifest.icon_path {
        validate_relative_path(icon, "icon_path")?;
    }

    if let Some(files) = &manifest.files {
        if files.is_empty() {
            return Err("plugin manifest 'files' must not be empty when present".into());
        }
        for (path, digest) in files {
            validate_relative_path(path, "files path")?;
            if matches!(path.as_str(), "manifest.json" | "manifest.sig") {
                return Err(format!(
                    "manifest 'files' must not include the signed manifest envelope '{path}'"
                ));
            }
            if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(format!(
                    "manifest file '{path}' must have a 64-character BLAKE3 hex digest"
                ));
            }
        }
        if !files.contains_key(&manifest.entry) {
            return Err(format!(
                "manifest entry '{}' must be included in 'files'",
                manifest.entry
            ));
        }
        if manifest.grader.is_some() && !files.contains_key("grader.wasm") {
            return Err("a graded plugin must include 'grader.wasm' in 'files'".into());
        }
    }

    Ok(())
}

/// Phase-1 decision: is this manifest something the host will actually run?
/// Graded plugins require the Phase-2 runtime; we accept them into the
/// installed set (so they don't disappear when the user upgrades) but
/// the player refuses to mount them until the grader runtime is present.
pub fn is_loadable_in_phase_1(manifest: &PluginManifest) -> bool {
    manifest.kinds.contains(&PluginKind::Interactive)
}

pub fn capability_strings(manifest: &PluginManifest) -> Vec<String> {
    manifest
        .capabilities
        .iter()
        .map(|c| c.as_str().to_string())
        .collect()
}

pub fn parse_capability(s: &str) -> Option<PluginCapability> {
    PluginCapability::parse(s)
}

fn is_slug_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Reject path-traversal and absolute paths at manifest-validate time.
/// Paths are resolved relative to the bundle root.
fn validate_relative_path(p: &str, field: &str) -> Result<(), String> {
    if p.is_empty() {
        return Err(format!("manifest '{field}' must be non-empty"));
    }
    if p.starts_with('/') || p.starts_with('\\') {
        return Err(format!("manifest '{field}' must be relative, got '{p}'"));
    }
    if p.contains('\\') || p.contains(':') {
        return Err(format!(
            "manifest '{field}' must use portable forward-slash paths"
        ));
    }
    for component in p.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(format!(
                "manifest '{field}' must contain only normalized path components"
            ));
        }
        if component.contains('\0') {
            return Err(format!("manifest '{field}' contains a null byte"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest_json(api_version: &str) -> String {
        format!(
            r#"{{
                "id": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#pitch-trainer",
                "version": "0.1.0",
                "api_version": "{api_version}",
                "host_min_version": "0.1.0",
                "name": "Pitch Trainer",
                "description": "Play the shown notes; get real-time feedback.",
                "author_did": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G",
                "kinds": ["interactive"],
                "capabilities": ["microphone"],
                "platforms": ["macos","linux","windows"],
                "entry": "ui/index.html"
            }}"#
        )
    }

    #[test]
    fn parses_valid_manifest() {
        let m = parse_and_validate(sample_manifest_json("1").as_bytes()).unwrap();
        assert_eq!(m.name, "Pitch Trainer");
        assert!(m.kinds.contains(&PluginKind::Interactive));
        assert_eq!(m.capabilities.len(), 1);
    }

    /// Lessons accept newer versions within a major, so a version has to be
    /// comparable.
    #[test]
    fn rejects_a_version_that_is_not_semantic() {
        let json =
            sample_manifest_json("1").replace("\"version\": \"0.1.0\"", "\"version\": \"first\"");
        let err = parse_and_validate(json.as_bytes()).unwrap_err();
        assert!(err.contains("semantic version"), "{err}");
    }

    #[test]
    fn rejects_wrong_api_version() {
        let m = parse_and_validate(sample_manifest_json("2").as_bytes());
        assert!(m.is_err());
    }

    #[test]
    fn rejects_bad_did() {
        let bad = r#"{
            "id": "did:web:example.com#x",
            "version": "0.1.0",
            "api_version": "1",
            "host_min_version": "0.1.0",
            "name": "X",
            "author_did": "did:web:example.com",
            "kinds": ["interactive"]
        }"#;
        assert!(parse_and_validate(bad.as_bytes()).is_err());
    }

    #[test]
    fn rejects_id_not_namespaced_under_author_did() {
        let bad = r#"{
            "id": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#x",
            "version": "0.1.0",
            "api_version": "1",
            "host_min_version": "0.1.0",
            "name": "X",
            "author_did": "did:peer:4zQmTPcR94Bv5cYpydMAztkTrfGiy4twmV5zLamXx9Ba2Kyu",
            "kinds": ["interactive"]
        }"#;
        assert!(parse_and_validate(bad.as_bytes()).is_err());
    }

    #[test]
    fn rejects_path_traversal_in_entry() {
        let bad = r#"{
                "id": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#x",
                "version": "0.1.0",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "X",
                "author_did": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G",
                "kinds": ["interactive"],
                "entry": "../outside/index.html"
            }"#;
        assert!(parse_and_validate(bad.as_bytes()).is_err());
    }

    #[test]
    fn rejects_non_portable_entry_path() {
        let bad = sample_manifest_json("1").replace("ui/index.html", "ui\\index.html");
        assert!(parse_and_validate(bad.as_bytes()).is_err());
    }

    #[test]
    fn rejects_empty_files_map() {
        let bad = sample_manifest_json("1").replace(
            "\"entry\": \"ui/index.html\"",
            "\"files\": {}, \"entry\": \"ui/index.html\"",
        );
        let error = parse_and_validate(bad.as_bytes()).unwrap_err();
        assert!(error.contains("must not be empty"), "{error}");
    }

    #[test]
    fn rejects_files_map_without_entry() {
        let digest = "a".repeat(64);
        let bad = sample_manifest_json("1").replace(
            "\"entry\": \"ui/index.html\"",
            &format!("\"files\": {{\"ui/app.js\": \"{digest}\"}}, \"entry\": \"ui/index.html\""),
        );
        let error = parse_and_validate(bad.as_bytes()).unwrap_err();
        assert!(error.contains("must be included"), "{error}");
    }

    #[test]
    fn rejects_invalid_file_digest() {
        let bad = sample_manifest_json("1").replace(
            "\"entry\": \"ui/index.html\"",
            "\"files\": {\"ui/index.html\": \"not-a-digest\"}, \"entry\": \"ui/index.html\"",
        );
        let error = parse_and_validate(bad.as_bytes()).unwrap_err();
        assert!(error.contains("64-character"), "{error}");
    }

    #[test]
    fn parses_dependencies() {
        let did = "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G";
        let json = format!(
            r#"{{
                "id": "{did}#parent",
                "version": "0.1.0",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "Parent",
                "author_did": "{did}",
                "kinds": ["interactive"],
                "dependencies": ["{did}#child-a", "{did}#child-b"]
            }}"#
        );
        let m = parse_and_validate(json.as_bytes()).unwrap();
        assert_eq!(m.dependencies.len(), 2);
    }

    #[test]
    fn rejects_self_dependency() {
        let did = "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G";
        let json = format!(
            r#"{{
                "id": "{did}#x",
                "version": "0.1.0",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "X",
                "author_did": "{did}",
                "kinds": ["interactive"],
                "dependencies": ["{did}#x"]
            }}"#
        );
        assert!(parse_and_validate(json.as_bytes()).is_err());
    }

    #[test]
    fn rejects_malformed_dependency_id() {
        let did = "did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK";
        let json = format!(
            r#"{{
                "id": "{did}#x",
                "version": "0.1.0",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "X",
                "author_did": "{did}",
                "kinds": ["interactive"],
                "dependencies": ["not-a-plugin-id"]
            }}"#
        );
        assert!(parse_and_validate(json.as_bytes()).is_err());
    }

    #[test]
    fn rejects_unknown_capability() {
        let bad = r#"{
            "id": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#x",
            "version": "0.1.0",
            "api_version": "1",
            "host_min_version": "0.1.0",
            "name": "X",
            "author_did": "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G",
            "kinds": ["interactive"],
            "capabilities": ["shell_exec"]
        }"#;
        assert!(parse_and_validate(bad.as_bytes()).is_err());
    }

    #[test]
    fn a_test_record_reference_is_optional_but_never_blank() {
        let parse = |extra: serde_json::Value| {
            let mut m: serde_json::Value =
                serde_json::from_str(&sample_manifest_json("1")).unwrap();
            m.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse_and_validate(m.to_string().as_bytes())
        };
        let three = parse(serde_json::json!({})).unwrap();
        assert!(three.test_record.is_none());
        assert_eq!(missing_platforms(&three), ["ios", "android"]);
        let err = require_every_platform(&three).unwrap_err();
        assert!(err.ends_with("leaves out: ios, android"), "{err}");

        let five = parse(serde_json::json!({"platforms": ALL_PLATFORMS})).unwrap();
        assert!(require_every_platform(&five).is_ok());

        assert!(parse(serde_json::json!({"test_record": "bafy-record"})).is_ok());
        assert!(parse(serde_json::json!({"test_record": "  "})).is_err());
        let long = "x".repeat(MAX_TEST_RECORD_LEN + 1);
        assert!(parse(serde_json::json!({ "test_record": long })).is_err());
    }

    #[test]
    fn visual_authoring_needs_an_interactive_screen_and_may_be_graded() {
        let grader = format!(
            r#""grader": {{ "cid": "{0}", "blake3": "{0}", "entrypoint": "alex_grade" }},"#,
            "a".repeat(64)
        );
        let with = |kinds: &str, grader: &str| {
            sample_manifest_json("1").replace(
                "\"kinds\": [\"interactive\"],",
                &format!("\"kinds\": {kinds}, \"authoring\": true, {grader}"),
            )
        };
        assert!(parse_and_validate(with(r#"["interactive"]"#, "").as_bytes()).is_ok());
        let graded = parse_and_validate(with(r#"["graded", "interactive"]"#, &grader).as_bytes())
            .expect("an interactive challenge with a grader can carry an editor");
        assert!(graded.authoring && graded.grader.is_some());
        // An editor needs a screen to run in: a grader alone has none.
        assert!(parse_and_validate(with(r#"["graded"]"#, &grader).as_bytes()).is_err());
    }
}
