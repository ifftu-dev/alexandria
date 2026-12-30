//! On-disk plugin bundle store + SQLite-backed install registry.
//!
//! Install, list, uninstall, and capability grant/revoke operations. All
//! paths are rooted at `plugins_dir` (typically `app_data_dir/plugins/`).
//! Installed bundles live at `plugins_dir/<plugin_cid>/` where the cid is
//! the hex-encoded BLAKE3 of the manifest bytes: the CID names one exact
//! installed version. Everything else that points at a plugin names it by
//! manifest id and minimum version, and [`resolve`] picks the installed
//! version that serves it.

use std::borrow::Cow;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};

use crate::db::Database;
use crate::domain::plugin::{
    InstalledPlugin, PluginCapability, PluginManifest, PluginPermissionRecord,
};
use crate::plugins::files::DeviceStore;
use crate::plugins::identity::PluginRef;
use crate::plugins::screen_index::{self, ScreenFile};
use crate::plugins::{manifest, verifier};

pub(crate) const MANIFEST_FILENAME: &str = "manifest.json";
const SIGNATURE_FILENAME: &str = "manifest.sig";
pub const GRADER_FILENAME: &str = "grader.wasm";

/// Resource envelope for an untrusted community plugin bundle. Embedded
/// built-ins have a separate compile-time trust and packaging path.
pub const COMMUNITY_MAX_MANIFEST_BYTES: u64 = 256 * 1024;
pub const COMMUNITY_SIGNATURE_BYTES: u64 = 64;
pub const COMMUNITY_MAX_FILES: u64 = 512;
pub const COMMUNITY_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const COMMUNITY_MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

/// The largest single file a plugin by `author_did` may carry: the community
/// per-file cap, or `None` for a first-party publisher, whose files are pinned
/// by hash in the binary's screen index (spec decision 9). Every other limit
/// still applies.
pub fn max_file_bytes(author_did: &str) -> Option<u64> {
    max_file_bytes_for(crate::plugins::publisher::is_first_party(author_did))
}

fn max_file_bytes_for(first_party: bool) -> Option<u64> {
    (!first_party).then_some(COMMUNITY_MAX_FILE_BYTES)
}

/// Read a plugin file with a hard byte ceiling that remains effective if the
/// file grows after its metadata is inspected.
pub fn read_file_with_limit(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > limit {
        return Err(format!("file exceeds the {limit} byte limit"));
    }

    let input = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(limit)).unwrap_or(0));
    input
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "file grew beyond the {limit} byte limit while reading"
        ));
    }
    Ok(bytes)
}
/// Backend tag baked into the `.cwasm` filename. iOS runs the Pulley
/// interpreter; every other target runs the native Cranelift JIT. A `.cwasm`
/// serialized by one backend fails to `deserialize` into the other (Wasmtime
/// fingerprints the config into the artifact), so the two must not collide on
/// one filename. Defined here (always compiled) rather than in the
/// `#[cfg(grader)]` runtime module so the non-grader install path still builds.
#[cfg(target_os = "ios")]
const GRADER_BACKEND: &str = "pulley";
#[cfg(not(target_os = "ios"))]
const GRADER_BACKEND: &str = "cranelift";

/// Filename for a grader's precompiled `.cwasm` in its plugin directory,
/// written at install time so the first grade of a session is a fast
/// `deserialize` instead of a cranelift compile. Host/arch/wasmtime-version
/// specific and always regenerable from the grader bytes, so it is never shipped
/// or verified.
///
/// Made unique per OS + arch + backend: Wasmtime already refuses to
/// `deserialize` an artifact whose config/arch doesn't match the engine, but a
/// single fixed name means a plugins dir that ever holds another target's
/// artifact (a cross-platform backup/restore, a synced dir, a dev machine
/// building two targets) would deserialize-fail on every cold load, recompile,
/// and rewrite it — only for the other target to do the same next time.
/// Distinct names keep the fast `deserialize` path hot for each target.
pub fn grader_cwasm_filename() -> String {
    format!(
        "grader.{}-{}-{}.cwasm",
        std::env::consts::OS,
        std::env::consts::ARCH,
        GRADER_BACKEND
    )
}

pub const SOURCE_LOCAL_FILE: &str = "local_file";
pub const SOURCE_BUILTIN: &str = "builtin";

/// Aggregate result of an `install_all` builtin pass. Logs only — the
/// caller doesn't take action on these counts in v1.
#[derive(Debug, Default, Clone, Copy)]
pub struct InstallStats {
    pub installed: usize,
    pub failed: usize,
}

/// Install a plugin from an already-extracted directory on disk. In Phase 1
/// the caller hands over the directory path directly (the app file picker
/// in `plugins/Installed.vue` is what talks to this). Phase 3 adds a P2P
/// fetch path that resolves a CID to bytes and then calls through to here.
/// Best-effort: ahead-of-time compile a grader's wasm into its `.cwasm`
/// sibling so the first grade of a session is a fast `deserialize` rather than
/// a cranelift compile. Never fails the install — a precompile error just means
/// grading falls back to JIT (and rewrites the `.cwasm`) on first use.
fn write_precompiled_grader(dest_dir: &Path, grader_bytes: &[u8]) {
    // The Wasmtime grader sandbox is gated on the `grader` cfg, now set on
    // every platform. The `#[cfg(not(grader))]` arm is retained only as a
    // fallback for any future target that cannot run Pulley, where there is no
    // runtime to precompile for.
    #[cfg(grader)]
    persist_precompiled_grader(
        dest_dir,
        grader_bytes,
        &crate::plugins::wasm_runtime::precompile_grader(grader_bytes),
    );
    #[cfg(not(grader))]
    let _ = (dest_dir, grader_bytes);
}

pub(crate) struct PreparedGrader {
    source_cid: String,
    compiled: Result<Vec<u8>, String>,
    /// `compiled` is the cache the plugin's directory already holds.
    from_cache: bool,
}

/// [`prepare_grader`], taking the compiled grader `plugins_dir` already holds
/// for `plugin_cid` when grading would load it. Leaving a course keeps that
/// cache, so joining again need not compile. The directory is the profile's
/// own: another profile's cache is not looked for.
pub(crate) fn prepare_grader_cached(
    plugins_dir: &Path,
    plugin_cid: &str,
    grader_bytes: &[u8],
) -> PreparedGrader {
    #[cfg(grader)]
    {
        let cache = plugins_dir.join(plugin_cid).join(grader_cwasm_filename());
        if let Some(cwasm) = crate::plugins::wasm_runtime::usable_cwasm(&cache, grader_bytes) {
            return PreparedGrader {
                source_cid: blake3::hash(grader_bytes).to_hex().to_string(),
                compiled: Ok(cwasm),
                from_cache: true,
            };
        }
    }
    #[cfg(not(grader))]
    let _ = (plugins_dir, plugin_cid);
    prepare_grader(grader_bytes)
}

pub(crate) fn prepare_grader(grader_bytes: &[u8]) -> PreparedGrader {
    #[cfg(grader)]
    let compiled = crate::plugins::wasm_runtime::precompile_grader(grader_bytes);
    #[cfg(not(grader))]
    let compiled = Err("Grader runtime is unavailable on this platform".into());
    PreparedGrader {
        source_cid: blake3::hash(grader_bytes).to_hex().to_string(),
        compiled,
        from_cache: false,
    }
}

fn persist_precompiled_grader(
    dest_dir: &Path,
    grader_bytes: &[u8],
    compiled: &Result<Vec<u8>, String>,
) {
    match compiled {
        Ok(cwasm) => {
            let cwasm_path = dest_dir.join(grader_cwasm_filename());
            if let Err(e) = fs::write(&cwasm_path, cwasm) {
                log::warn!("failed to write precompiled grader: {e}");
                // A half-written or absent artifact must not be left where the
                // loader will `deserialize` it.
                purge_precompiled_graders(dest_dir);
            } else if let Err(e) = fs::write(
                cwasm_digest_path(&cwasm_path),
                cwasm_digest_record(blake3::hash(grader_bytes).to_hex().as_str(), cwasm),
            ) {
                // Without the digest the loader will refuse the artifact and
                // JIT instead, which is slow but correct. Remove it anyway so
                // the state on disk is one thing rather than two.
                log::warn!("failed to write precompiled grader digest: {e}");
                purge_precompiled_graders(dest_dir);
            }
        }
        Err(e) => {
            log::warn!("failed to precompile grader (will JIT on first grade): {e}");
            // The failure branch is the one that used to be exploitable: it
            // left whatever `.cwasm` the bundle shipped exactly where the
            // loader prefers to find it.
            purge_precompiled_graders(dest_dir);
        }
    }
}

fn write_builtin_grader(
    dest_dir: &Path,
    grader_bytes: &[u8],
    prepared: Option<&PreparedGrader>,
) -> Result<(), String> {
    if let Some(prepared) = prepared {
        if prepared.source_cid != blake3::hash(grader_bytes).to_hex().as_str() {
            return Err("Prepared grader does not match the bundled source".into());
        }
        persist_precompiled_grader(dest_dir, grader_bytes, &prepared.compiled);
    } else {
        write_precompiled_grader(dest_dir, grader_bytes);
    }
    Ok(())
}

/// Filename suffix for the digest recorded beside a `.cwasm`.
///
/// Lives here rather than in `wasm_runtime` because `purge_precompiled_graders`
/// must run on every platform, and `wasm_runtime` is `#[cfg(grader)]`.
pub const CWASM_DIGEST_SUFFIX: &str = ".blake3";

/// Written beside a downloaded built-in screen once every file of it is in
/// place: the [`screen_digest`] of the build's screen it holds. A screen whose
/// marker differs is an earlier build's (see [`screen_state`]).
pub const SCREEN_MARKER_FILENAME: &str = ".screen";

/// Versioned sidecar that binds native code to the exact WebAssembly source
/// from which it was compiled.
///
/// Recording only the native artifact hash detects corruption, but does not
/// stop one valid locally compiled artifact from being moved beside a
/// different `grader.wasm`. The loader checks both fields before deserializing
/// the already-verified bytes.
pub fn cwasm_digest_record(grader_cid: &str, cwasm: &[u8]) -> String {
    format!("v1\n{grader_cid}\n{}\n", blake3::hash(cwasm).to_hex())
}

/// Where the digest for `cwasm_path` lives.
pub fn cwasm_digest_path(cwasm_path: &Path) -> PathBuf {
    let mut name = cwasm_path.as_os_str().to_os_string();
    name.push(CWASM_DIGEST_SUFFIX);
    PathBuf::from(name)
}

/// Delete every `.cwasm` under `dest_dir`.
///
/// A `.cwasm` is serialized **compiled code**, and Wasmtime deserialization is
/// `unsafe` precisely because Wasmtime trusts those bytes to be its own output
/// — the version header it checks is a compatibility check, not an
/// authenticity one. So a `.cwasm` in a bundle is arbitrary machine code with
/// a filename that gets it executed, and no bundle has a legitimate reason to
/// ship one: the host always compiles its own from the CID-verified
/// `grader.wasm`.
///
/// Called at two moments, and both matter:
///
/// 1. Immediately after `copy_tree`, so an attacker-supplied artifact never
///    survives installation even briefly.
/// 2. On every `write_precompiled_grader` failure path. That is the hole this
///    closes: precompilation was best-effort, so a bundle shipping a
///    deliberately uncompilable `grader.wasm` (whose BLAKE3 still matches its
///    manifest, since the check compares hashes rather than validity)
///    alongside a crafted `.cwasm` left the crafted file in place, and the
///    first grade ran it as native code in the process holding the unlocked
///    vault.
fn purge_precompiled_graders(dest_dir: &Path) {
    let Ok(entries) = fs::read_dir(dest_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_artifact = path.extension().is_some_and(|e| e == "cwasm")
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(CWASM_DIGEST_SUFFIX));
        if is_artifact {
            match fs::remove_file(&path) {
                Ok(()) => log::info!("removed precompiled grader artifact {}", path.display()),
                Err(e) => log::warn!("could not remove {}: {e}", path.display()),
            }
        }
    }
}

/// Check every file the manifest pins against what is on disk.
///
/// Both directions are checked. A missing or altered file is the obvious case;
/// an *extra* file is refused too, because "the manifest lists what is in the
/// bundle" is only a useful statement if nothing else can be in it — otherwise
/// an attacker adds `ui/evil.js` and has the entry point import it.
fn verify_bundle_files(
    dest_dir: &Path,
    expected: &std::collections::BTreeMap<String, String>,
    max_file: Option<u64>,
) -> Result<(), String> {
    // Everything actually present, as bundle-relative paths.
    let mut found = std::collections::BTreeSet::new();
    collect_files(dest_dir, dest_dir, &mut found)?;

    for (rel, want) in expected {
        if rel.starts_with('/') || rel.contains("..") {
            return Err(format!("manifest lists an invalid file path '{rel}'"));
        }
        let got = hash_file_bounded(&dest_dir.join(rel), max_file)
            .map_err(|e| format!("manifest lists '{rel}' but it could not be verified: {e}"))?;
        if !got.eq_ignore_ascii_case(want) {
            return Err(format!(
                "bundle file '{rel}' does not match the manifest: expected {want}, got {got}"
            ));
        }
    }

    // `manifest.json` and `manifest.sig` are the statement itself, so they are
    // not listed inside it.
    for rel in &found {
        if rel == MANIFEST_FILENAME || rel == SIGNATURE_FILENAME {
            continue;
        }
        if !expected.contains_key(rel) {
            return Err(format!(
                "bundle contains '{rel}', which the manifest does not list"
            ));
        }
    }

    Ok(())
}

fn hash_file_bounded(path: &Path, max_file: Option<u64>) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or_else(|| "file size overflow".to_string())?;
        if let Some(limit) = max_file.filter(|limit| total > *limit) {
            return Err(format!(
                "file exceeds the {limit} byte community-plugin limit"
            ));
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Validate the complete untrusted source envelope before allocating buffers
/// for the manifest/signature or copying files into the profile directory.
/// `max_file` is the per-file cap ([`max_file_bytes`]); `None` checks every
/// other limit, before the author is known.
fn validate_bundle_limits(root: &Path, max_file: Option<u64>) -> Result<(), String> {
    let mut pending = vec![root.to_path_buf()];
    let mut file_count = 0_u64;
    let mut total_bytes = 0_u64;

    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(&dir)
            .map_err(|e| format!("cannot read plugin bundle directory {}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("cannot read plugin bundle entry: {e}"))?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|e| {
                format!("cannot inspect plugin bundle entry {}: {e}", path.display())
            })?;
            if file_type.is_symlink() {
                return Err(format!(
                    "community plugin bundles must not contain symlinks: {}",
                    path.display()
                ));
            }
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                return Err(format!(
                    "community plugin bundles may contain only files and directories: {}",
                    path.display()
                ));
            }

            let relative = path
                .strip_prefix(root)
                .map_err(|_| "plugin bundle entry escaped its root".to_string())?;
            let relative = relative
                .to_str()
                .ok_or_else(|| "plugin bundle paths must be valid UTF-8".to_string())?
                .replace('\\', "/");
            let size = entry
                .metadata()
                .map_err(|e| format!("cannot inspect plugin file '{relative}': {e}"))?
                .len();

            file_count = file_count
                .checked_add(1)
                .ok_or_else(|| "plugin file count overflow".to_string())?;
            if file_count > COMMUNITY_MAX_FILES {
                return Err(format!(
                    "community plugin bundle exceeds the {} file limit",
                    COMMUNITY_MAX_FILES
                ));
            }
            if let Some(limit) = max_file.filter(|limit| size > *limit) {
                return Err(format!(
                    "community plugin file '{relative}' exceeds the {limit} byte per-file limit"
                ));
            }
            if relative == MANIFEST_FILENAME && size > COMMUNITY_MAX_MANIFEST_BYTES {
                return Err(format!(
                    "community plugin manifest exceeds the {} byte limit",
                    COMMUNITY_MAX_MANIFEST_BYTES
                ));
            }
            if relative == SIGNATURE_FILENAME && size != COMMUNITY_SIGNATURE_BYTES {
                return Err(format!(
                    "community plugin signature must be exactly {} bytes",
                    COMMUNITY_SIGNATURE_BYTES
                ));
            }

            total_bytes = total_bytes
                .checked_add(size)
                .ok_or_else(|| "plugin aggregate size overflow".to_string())?;
            if total_bytes > COMMUNITY_MAX_TOTAL_BYTES {
                return Err(format!(
                    "community plugin bundle exceeds the {} byte aggregate limit",
                    COMMUNITY_MAX_TOTAL_BYTES
                ));
            }
        }
    }

    Ok(())
}

/// Every regular file under `dir`, as paths relative to `root`.
fn collect_files(
    root: &Path,
    dir: &Path,
    out: &mut std::collections::BTreeSet<String>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading {}: {e}", dir.display()))?;
        let path = entry.path();
        let ty = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if ty.is_dir() {
            collect_files(root, &path, out)?;
        } else if ty.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(())
}

pub fn install_from_directory(
    db: &Database,
    plugins_dir: &Path,
    src_dir: &Path,
) -> Result<InstalledPlugin, String> {
    if !src_dir.is_dir() {
        return Err(format!(
            "plugin source is not a directory: {}",
            src_dir.display()
        ));
    }

    let manifest_path = src_dir.join(MANIFEST_FILENAME);
    let signature_path = src_dir.join(SIGNATURE_FILENAME);

    validate_bundle_limits(src_dir, None)?;

    let manifest_bytes = read_file_with_limit(&manifest_path, COMMUNITY_MAX_MANIFEST_BYTES)
        .map_err(|e| format!("cannot read manifest.json: {e}"))?;
    let signature_bytes = read_file_with_limit(&signature_path, COMMUNITY_SIGNATURE_BYTES)
        .map_err(|e| format!("cannot read manifest.sig: {e}"))?;
    if signature_bytes.len() as u64 != COMMUNITY_SIGNATURE_BYTES {
        return Err(format!(
            "community plugin signature must be exactly {} bytes",
            COMMUNITY_SIGNATURE_BYTES
        ));
    }

    let manifest = manifest::parse_and_validate(&manifest_bytes)?;
    manifest::require_every_platform(&manifest)?;

    verifier::verify_manifest_signature(
        &manifest_bytes,
        &signature_bytes,
        &manifest.author_did,
        manifest.author_did_document.as_deref(),
    )?;

    // The per-file cap depends on the publisher, now that the signature
    // proves who it is.
    let max_file = max_file_bytes(&manifest.author_did);
    validate_bundle_limits(src_dir, max_file)?;

    let expected_files = manifest.files.as_ref().ok_or_else(|| {
        "community plugin manifests must include a complete non-empty 'files' hash map".to_string()
    })?;

    let plugin_cid = verifier::compute_plugin_cid(&manifest_bytes);

    // Entry file must exist and be within the bundle.
    let entry_path = src_dir.join(&manifest.entry);
    if !entry_path.is_file() {
        return Err(format!(
            "plugin bundle missing entry file '{}'",
            manifest.entry
        ));
    }

    // Idempotent install: if the CID is already present, just return
    // the existing record. Same content ≠ reinstall — but re-resolve
    // dependency edges in case they were cleared (CASCADE) or are new.
    if let Some(existing) = get_installed(db, &plugin_cid)? {
        resolve_and_record_dependencies(db, &plugin_cid, &manifest.dependencies)?;
        return Ok(existing);
    }

    let dest_dir = plugins_dir.join(&plugin_cid);
    if dest_dir.exists() {
        // Disk has leftovers from a failed previous install — remove
        // and reinstall fresh.
        fs::remove_dir_all(&dest_dir)
            .map_err(|e| format!("failed to clean stale plugin dir: {e}"))?;
    }
    fs::create_dir_all(&dest_dir).map_err(|e| format!("failed to create plugin dir: {e}"))?;

    copy_tree_bounded(src_dir, &dest_dir, max_file)
        .map_err(|e| format!("failed to copy plugin bundle: {e}"))?;

    // Re-check the copied envelope before deleting supplied precompiled
    // artifacts. This catches source mutation during copy and keeps the
    // destination within the same resource limits as the inspected source.
    if let Err(error) = validate_bundle_limits(&dest_dir, max_file) {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(error);
    }

    // `copy_tree` copies the bundle verbatim, so anything the author put in it
    // is now on disk — including a `.cwasm`, which is native code that the
    // grader loader prefers over `grader.wasm` and `deserialize`s unsafely.
    // Delete them before anything else runs. This is unconditional and
    // independent of whether the manifest declares a grader at all: the file
    // that matters is the one on disk, not the one the manifest admits to.
    purge_precompiled_graders(&dest_dir);

    // Safety net: if the manifest we just parsed ever diverged from what
    // we copied, abort. This catches races where the source dir changed
    // mid-install.
    let copied_manifest = match read_file_with_limit(
        &dest_dir.join(MANIFEST_FILENAME),
        COMMUNITY_MAX_MANIFEST_BYTES,
    ) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = fs::remove_dir_all(&dest_dir);
            return Err(format!("failed to re-read copied manifest: {error}"));
        }
    };
    if verifier::compute_plugin_cid(&copied_manifest) != plugin_cid {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err("plugin bundle changed during install".into());
    }

    let copied_signature = match read_file_with_limit(
        &dest_dir.join(SIGNATURE_FILENAME),
        COMMUNITY_SIGNATURE_BYTES,
    ) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = fs::remove_dir_all(&dest_dir);
            return Err(format!("failed to re-read copied signature: {error}"));
        }
    };
    if copied_signature.len() as u64 != COMMUNITY_SIGNATURE_BYTES {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(format!(
            "copied plugin signature must be exactly {} bytes",
            COMMUNITY_SIGNATURE_BYTES
        ));
    }
    if let Err(error) = verifier::verify_manifest_signature(
        &copied_manifest,
        &copied_signature,
        &manifest.author_did,
        manifest.author_did_document.as_deref(),
    ) {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(format!(
            "copied plugin signature verification failed: {error}"
        ));
    }

    // Enforce the manifest's complete file digest map.
    //
    // The plugin CID is BLAKE3 of manifest.json alone, so on its own it
    // identifies the manifest and not the bundle: same manifest, same author
    // signature, same CID, entirely different UI. `files` closes that, and a
    // DAO attestation over the CID starts meaning something about the code
    // that actually runs.
    if let Err(e) = verify_bundle_files(&dest_dir, expected_files, max_file) {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(e);
    }

    // Precompile the grader (if any) from the CID-verified copy on disk. Never
    // trust a `.cwasm` a community bundle might ship — regenerate it locally.
    if manifest.grader.is_some() {
        if let Ok(grader_bytes) = read_file_with_limit(
            &dest_dir.join(GRADER_FILENAME),
            max_file.unwrap_or(COMMUNITY_MAX_TOTAL_BYTES),
        ) {
            write_precompiled_grader(&dest_dir, &grader_bytes);
        }
    }

    let record = InstalledPlugin {
        plugin_cid: plugin_cid.clone(),
        plugin_id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        author_did: manifest.author_did.clone(),
        install_path: dest_dir.to_string_lossy().to_string(),
        source: SOURCE_LOCAL_FILE.to_string(),
        manifest_json: String::from_utf8(manifest_bytes.clone())
            .map_err(|e| format!("manifest is not valid UTF-8: {e}"))?,
        installed_at: chrono::Utc::now().to_rfc3339(),
        enabled: true,
    };

    db.conn()
        .execute(
            "INSERT INTO plugin_installed \
             (plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
            params![
                record.plugin_cid,
                record.plugin_id,
                record.name,
                record.version,
                record.author_did,
                record.install_path,
                record.source,
                record.manifest_json,
                record.installed_at,
            ],
        )
        .map_err(|e| {
            // If the DB insert fails after we copied files, tidy up so
            // the on-disk state can't diverge from the DB.
            let _ = fs::remove_dir_all(&dest_dir);
            format!("failed to record plugin install: {e}")
        })?;

    // Record dependency edges now that the dependent row exists. A missing
    // dependency rolls the whole install back (row + bundle dir) so we never
    // leave a plugin installed whose dependencies aren't satisfied.
    if let Err(e) = resolve_and_record_dependencies(db, &plugin_cid, &manifest.dependencies) {
        let _ = db.conn().execute(
            "DELETE FROM plugin_installed WHERE plugin_cid = ?1",
            params![plugin_cid],
        );
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(e);
    }

    Ok(record)
}

/// Install a built-in plugin from in-memory bytes. Phase 2 — the host
/// binary embeds first-party plugin bundles via `include_bytes!` and
/// installs them at startup so they're available without P2P fetch.
///
/// Distinct from [`install_from_directory`] in two ways:
///  * No `manifest.sig` — the binary itself is the trust root for
///    built-ins, so signature verification would be tautological.
///  * Source is recorded as `SOURCE_BUILTIN` so the UI can distinguish.
///
/// Idempotent: same `plugin_cid` (BLAKE3 of manifest bytes) → no-op.
/// Install a built-in. Its screen files must already be in `store`
/// (fetched with [`crate::plugins::files::fetch_files`]); MCQ's are embedded.
pub fn install_builtin(
    db: &Database,
    plugins_dir: &Path,
    store: &DeviceStore,
    bundle: &BuiltinBundle<'_>,
) -> Result<InstalledPlugin, String> {
    install_builtin_prepared(db, plugins_dir, store, bundle, None)
}

pub(crate) fn install_builtin_prepared(
    db: &Database,
    plugins_dir: &Path,
    store: &DeviceStore,
    bundle: &BuiltinBundle<'_>,
    prepared: Option<&PreparedGrader>,
) -> Result<InstalledPlugin, String> {
    let manifest = manifest::parse_and_validate(bundle.manifest_json)?;
    let plugin_cid = verifier::compute_plugin_cid(bundle.manifest_json);
    let screens = builtin_screen_files(&manifest);

    if let Some(existing) = get_installed(db, &plugin_cid)? {
        // The manifest (and therefore the CID) often stays the same across
        // screen edits, so the early return would leave stale files on
        // disk. Startup only gets here when the build changed.
        refresh_builtin_files(plugins_dir, &plugin_cid, bundle, &screens, store, prepared)?;
        resolve_and_record_dependencies(db, &plugin_cid, &manifest.dependencies)?;
        return Ok(existing);
    }

    let dest_dir = plugins_dir.join(&plugin_cid);
    if dest_dir.exists() {
        fs::remove_dir_all(&dest_dir)
            .map_err(|e| format!("failed to clean stale builtin dir: {e}"))?;
    }
    fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("failed to create builtin plugin dir: {e}"))?;

    fs::write(dest_dir.join(MANIFEST_FILENAME), bundle.manifest_json)
        .map_err(|e| format!("failed to write builtin manifest: {e}"))?;

    if let Some(grader_bytes) = bundle.grader_wasm {
        // The manifest's grader.cid must match the actual bytes — same
        // sanity check the grade IPC enforces. A mismatch here means
        // the manifest is stale relative to the embedded grader.
        let computed = blake3::hash(grader_bytes).to_hex().to_string();
        let declared = manifest
            .grader
            .as_ref()
            .map(|g| g.cid.as_str())
            .unwrap_or("");
        if !declared.is_empty() && declared != computed {
            return Err(format!(
                "builtin grader hash mismatch: manifest declared {declared}, embedded is {computed}"
            ));
        }
        // The grader itself stays in the binary (see `load_grader`); only
        // the regenerable compiled cache goes on disk.
        write_builtin_grader(&dest_dir, grader_bytes, prepared)?;
    }

    if let Err(e) = write_embedded_ui(&dest_dir, bundle) {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(e);
    }
    if let Err(e) = store
        .link_into(&screens, &dest_dir)
        .map_err(|e| e.to_string())
        .and_then(|()| write_screen_marker(&dest_dir, &screens))
    {
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(format!("plugin '{}' screen: {e}", bundle.slug));
    }

    let record = InstalledPlugin {
        plugin_cid: plugin_cid.clone(),
        plugin_id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        author_did: manifest.author_did.clone(),
        install_path: dest_dir.to_string_lossy().to_string(),
        source: SOURCE_BUILTIN.to_string(),
        manifest_json: String::from_utf8(bundle.manifest_json.to_vec())
            .map_err(|e| format!("builtin manifest is not UTF-8: {e}"))?,
        installed_at: chrono::Utc::now().to_rfc3339(),
        enabled: true,
    };

    db.conn()
        .execute(
            "INSERT INTO plugin_installed \
             (plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
            params![
                record.plugin_cid,
                record.plugin_id,
                record.name,
                record.version,
                record.author_did,
                record.install_path,
                record.source,
                record.manifest_json,
                record.installed_at,
            ],
        )
        .map_err(|e| {
            let _ = fs::remove_dir_all(&dest_dir);
            format!("failed to record builtin install: {e}")
        })?;

    if let Err(e) = resolve_and_record_dependencies(db, &plugin_cid, &manifest.dependencies) {
        let _ = db.conn().execute(
            "DELETE FROM plugin_installed WHERE plugin_cid = ?1",
            params![plugin_cid],
        );
        let _ = fs::remove_dir_all(&dest_dir);
        return Err(e);
    }

    Ok(record)
}

/// Overwrite the on-disk copy of a builtin's bundle files with the
/// embedded bytes. Used at startup when the DB row for a builtin
/// already exists (idempotent CID install) but the embedded UI may
/// have changed in this build. Manifest CID is recomputed from the
/// embedded bytes by the caller, so paths line up.
fn refresh_builtin_files(
    plugins_dir: &Path,
    plugin_cid: &str,
    bundle: &BuiltinBundle<'_>,
    screens: &[&ScreenFile],
    store: &DeviceStore,
    prepared: Option<&PreparedGrader>,
) -> Result<(), String> {
    let dest_dir = plugins_dir.join(plugin_cid);
    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("failed to recreate builtin dir: {e}"))?;
    }
    fs::write(dest_dir.join(MANIFEST_FILENAME), bundle.manifest_json)
        .map_err(|e| format!("failed to refresh builtin manifest: {e}"))?;

    if let Some(grader_bytes) = bundle.grader_wasm {
        // Builds before graders ran from the binary copied `grader.wasm`
        // here; nothing reads it now, so drop it.
        match fs::remove_file(dest_dir.join(GRADER_FILENAME)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("failed to remove stale builtin grader: {e}")),
        }
        // The grader bytes are keyed by the (stable) manifest CID, so the
        // `.cwasm` from the initial install is normally still valid. Write it
        // when it's missing, or when preparation compiled a new one because
        // the one here would be refused. Startup prepares nothing and checks
        // only that it exists, so it never pays a multi-MB cranelift compile
        // for a present one; a stale artifact is rebuilt lazily at grade time.
        let recompiled = prepared.is_some_and(|p| !p.from_cache);
        if recompiled || !dest_dir.join(grader_cwasm_filename()).exists() {
            write_builtin_grader(&dest_dir, grader_bytes, prepared)?;
        }
    }

    write_embedded_ui(&dest_dir, bundle)?;
    // A downloaded screen is replaced only once every file of this build's
    // screen is in the store; until then the installed one keeps working.
    if screens.iter().all(|file| store.has(file)) {
        store
            .link_into(screens, &dest_dir)
            .map_err(|e| e.to_string())
            .and_then(|()| write_screen_marker(&dest_dir, screens))
            .map_err(|e| format!("plugin '{}' screen: {e}", bundle.slug))?;
    } else {
        log::info!(
            "builtin '{}': this build's screen is not downloaded yet; keeping the installed one",
            bundle.slug
        );
    }
    Ok(())
}

/// Write the screen files embedded in the binary (MCQ's).
fn write_embedded_ui(dest_dir: &Path, bundle: &BuiltinBundle<'_>) -> Result<(), String> {
    for (rel_path, bytes) in bundle.ui_files {
        // Same path-traversal guard as install_from_directory.
        if rel_path.starts_with('/') || rel_path.contains("..") {
            return Err(format!("invalid builtin ui path '{rel_path}'"));
        }
        let dest_path = dest_dir.join(rel_path);
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create builtin ui subdir: {e}"))?;
        }
        fs::write(&dest_path, bytes)
            .map_err(|e| format!("failed to write builtin ui file '{rel_path}': {e}"))?;
    }
    Ok(())
}

/// Load the grader bytes for an installed plugin, checked against the grader
/// CID its manifest declares.
///
/// A built-in's grader runs straight from the bytes embedded in the binary;
/// nothing executable is written to its plugin directory (Apple guideline
/// 2.5.2 forbids running downloaded code outside WebKit, and the binary is
/// the trust root anyway). The `plugin_cid` is BLAKE3 of the manifest, so a
/// CID that names an embedded bundle pins that bundle's exact grader.
/// Community plugins grade from the `grader.wasm` in `bundle_dir`, whose
/// bytes are re-hashed here so a file swapped after install is refused.
///
/// The compiled `.cwasm` cache stays in `bundle_dir` either way, bound to
/// the grader CID by its digest record.
pub fn load_grader(
    bundle_dir: &Path,
    plugin_cid: &str,
    grader_cid: &str,
) -> Result<Cow<'static, [u8]>, String> {
    let bytes = match crate::plugins::builtins::find_bundle_by_cid(plugin_cid) {
        Some(bundle) => Cow::Borrowed(
            bundle
                .grader_wasm
                .ok_or_else(|| format!("built-in plugin '{}' has no grader", bundle.slug))?,
        ),
        None => {
            let grader_path = bundle_dir.join(GRADER_FILENAME);
            Cow::Owned(
                read_file_with_limit(&grader_path, COMMUNITY_MAX_FILE_BYTES).map_err(|e| {
                    format!(
                        "failed to read grader.wasm at {}: {e}",
                        grader_path.display()
                    )
                })?,
            )
        }
    };
    let computed = blake3::hash(&bytes).to_hex().to_string();
    if computed != grader_cid {
        return Err(format!(
            "grader hash mismatch: manifest declared {grader_cid}, loaded grader is {computed}"
        ));
    }
    Ok(bytes)
}

/// Static descriptor of a built-in plugin bundle. The host embeds these
/// via `include_bytes!`; see `src/plugins/builtins.rs`.
pub struct BuiltinBundle<'a> {
    /// Identifier for logs/errors only — the canonical id is the manifest's.
    pub slug: &'a str,
    pub manifest_json: &'a [u8],
    pub grader_wasm: Option<&'a [u8]>,
    /// Screen files embedded in the binary. Only MCQ has any; every other
    /// built-in's screen is in [`screen_index`] and comes from the device
    /// store ([`builtin_screen_files`]).
    pub ui_files: &'a [(&'a str, &'a [u8])],
}

/// The screen files this binary indexes for a built-in manifest: none for
/// MCQ (embedded) or for a manifest version this build does not ship.
pub fn builtin_screen_files(manifest: &PluginManifest) -> Vec<&'static ScreenFile> {
    screen_index::files_of(&manifest.id, &manifest.version).collect()
}

/// One digest for a screen: its files' paths and hashes, in path order.
pub fn screen_digest(screens: &[&ScreenFile]) -> String {
    let mut lines: Vec<String> = screens
        .iter()
        .map(|f| format!("{}:{}\n", f.path, f.blake3))
        .collect();
    lines.sort();
    blake3::hash(lines.concat().as_bytes()).to_hex().to_string()
}

fn write_screen_marker(dir: &Path, screens: &[&ScreenFile]) -> Result<(), String> {
    fs::write(dir.join(SCREEN_MARKER_FILENAME), screen_digest(screens))
        .map_err(|e| format!("failed to record the installed screen: {e}"))
}

/// Which screen an installed plugin holds, against this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenState {
    /// This build's screen (always, for community plugins and MCQ).
    Current,
    /// A whole earlier screen: it still works, and this build's is due.
    Old,
    /// No complete screen on disk (released, or never fully installed).
    Missing,
}

/// The [`ScreenState`] of an installed plugin. A built-in installed under an
/// earlier build's manifest, or holding an earlier build's files, is
/// [`ScreenState::Old`] while its files are all there.
pub fn screen_state(installed: &InstalledPlugin) -> ScreenState {
    if installed.source != SOURCE_BUILTIN {
        return ScreenState::Current;
    }
    let Ok(m) = manifest::parse_and_validate(installed.manifest_json.as_bytes()) else {
        return ScreenState::Current;
    };
    let dir = Path::new(&installed.install_path);
    let held = builtin_screen_files(&m);
    let current = crate::plugins::builtins::find_bundle_by_id(&m.id);
    let current_cid = current.map(|b| verifier::compute_plugin_cid(b.manifest_json));
    if current_cid.as_deref() != Some(installed.plugin_cid.as_str()) {
        // An earlier manifest: this build indexes no files for its version,
        // so the recorded marker says whether its screen is all there.
        return if dir.join(SCREEN_MARKER_FILENAME).is_file() {
            ScreenState::Old
        } else {
            ScreenState::Missing
        };
    }
    if held.is_empty() {
        return ScreenState::Current;
    }
    if !held.iter().all(|file| dir.join(&file.path).is_file()) {
        return ScreenState::Missing;
    }
    match fs::read_to_string(dir.join(SCREEN_MARKER_FILENAME)) {
        Ok(marker) if marker == screen_digest(&held) => ScreenState::Current,
        _ => ScreenState::Old,
    }
}

/// Bring `bundle` up to this build's screen once the device store holds all
/// of it: install or refresh the current version, then remove the earlier
/// versions of the same built-in, so the swap happens in one step. Returns
/// `false`, changing nothing, while any file is still missing from the store.
pub(crate) fn apply_screen_update(
    db: &Database,
    plugins_dir: &Path,
    store: &DeviceStore,
    bundle: &BuiltinBundle<'_>,
    prepared: Option<&PreparedGrader>,
) -> Result<bool, String> {
    let m = manifest::parse_and_validate(bundle.manifest_json)?;
    let screens = builtin_screen_files(&m);
    if !screens.iter().all(|file| store.has(file)) {
        return Ok(false);
    }
    let current = install_builtin_prepared(db, plugins_dir, store, bundle, prepared)?;
    for earlier in installed_versions(db, &m.id)? {
        if earlier.plugin_cid != current.plugin_cid && earlier.source == SOURCE_BUILTIN {
            uninstall(db, plugins_dir, &earlier.plugin_cid)?;
        }
    }
    Ok(true)
}

/// The plugins a course's lessons name, one reference per plugin. Where two
/// lessons name the same plugin with different minimums, the higher minimum
/// is kept, since a version that satisfies it satisfies both within a major.
pub fn course_plugin_refs(db: &Database, course_id: &str) -> Result<Vec<PluginRef>, String> {
    let conn = db.conn();
    let mut stmt = conn
        .prepare(
            "SELECT e.plugin_id, COALESCE(e.plugin_min_version, '0.0.0') FROM course_elements e \
             JOIN course_chapters c ON e.chapter_id = c.id \
             WHERE c.course_id = ?1 AND e.element_type = 'plugin' \
               AND e.plugin_id IS NOT NULL AND e.plugin_id <> '' \
             ORDER BY e.plugin_id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![course_id], |r| {
            Ok(PluginRef::new(
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out: Vec<PluginRef> = Vec::new();
    for r in rows {
        let wanted = r.map_err(|e| e.to_string())?;
        match out.iter_mut().find(|p| p.plugin_id == wanted.plugin_id) {
            Some(existing) => {
                if PluginRef::new(&wanted.plugin_id, &existing.min_version)
                    .accepts(&wanted.min_version)
                {
                    existing.min_version = wanted.min_version;
                }
            }
            None => out.push(wanted),
        }
    }
    Ok(out)
}

/// The installed version that serves `plugin_ref`: of the installed versions
/// with its manifest id, the newest compatible one (semver caret, see
/// [`PluginRef::accepts`]) at least its minimum. `None` when no installed version satisfies it.
///
/// This is the one place a stored plugin reference becomes an installed
/// bundle; every caller that plays, grades or grants goes through it.
pub fn resolve(db: &Database, plugin_ref: &PluginRef) -> Result<Option<InstalledPlugin>, String> {
    let versions = installed_versions(db, &plugin_ref.plugin_id)?;
    Ok(plugin_ref
        .newest(versions.iter().map(|p| (p.version.as_str(), p)))
        .cloned())
}

/// Every installed version of the plugin with this manifest id.
pub(crate) fn installed_versions(
    db: &Database,
    plugin_id: &str,
) -> Result<Vec<InstalledPlugin>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled \
             FROM plugin_installed WHERE plugin_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![plugin_id], row_to_installed)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Look up a single installed plugin by CID.
pub fn get_installed(db: &Database, plugin_cid: &str) -> Result<Option<InstalledPlugin>, String> {
    db.conn()
        .query_row(
            "SELECT plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled \
             FROM plugin_installed WHERE plugin_cid = ?1",
            params![plugin_cid],
            row_to_installed,
        )
        .optional()
        .map_err(|e| e.to_string())
}

/// List every installed plugin, newest first.
pub fn list_installed(db: &Database) -> Result<Vec<InstalledPlugin>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled \
             FROM plugin_installed ORDER BY installed_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_installed)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Return the parsed manifest for an installed plugin. The manifest is
/// re-parsed from the stored JSON each call — that way if we evolve
/// `PluginManifest` backward-compatibly, old installs pick up new fields
/// with no schema migration needed.
pub fn get_manifest(db: &Database, plugin_cid: &str) -> Result<PluginManifest, String> {
    let record = get_installed(db, plugin_cid)?
        .ok_or_else(|| format!("plugin not installed: {plugin_cid}"))?;
    manifest::parse_and_validate(record.manifest_json.as_bytes())
}

/// The reference a manifest dependency (declared by id, without a version)
/// stands for: the newest installed version's major, at least that version.
/// Recorded at install time, so the dependency then resolves like any other
/// reference.
fn dependency_ref(db: &Database, plugin_id: &str) -> Result<Option<PluginRef>, String> {
    let newest = installed_versions(db, plugin_id)?
        .into_iter()
        .filter_map(|p| {
            crate::plugins::identity::parse_version(&p.version)
                .ok()
                .map(|v| (v, p.version))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b));
    Ok(newest.map(|(_, version)| PluginRef::new(plugin_id, version)))
}

/// Resolve a freshly-installed plugin's declared dependencies and record the
/// edges. Each dependency must already be installed (a built-in, or installed
/// earlier in the same pass / by the user). Phase 1 has no on-demand bundle
/// fetch, so an unresolved dependency is a hard error listing what's missing.
///
/// Idempotent: edges are upserted, so re-running on an already-recorded
/// plugin is a no-op. Call *after* the dependent's `plugin_installed` row
/// exists (both columns are FKs into it).
pub fn resolve_and_record_dependencies(
    db: &Database,
    dependent_cid: &str,
    dependencies: &[String],
) -> Result<(), String> {
    let mut missing = Vec::new();
    let mut resolved: Vec<PluginRef> = Vec::new();
    for dep_id in dependencies {
        match dependency_ref(db, dep_id)? {
            Some(dep) => resolved.push(dep),
            None => missing.push(dep_id.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "missing plugin dependencies (install them first): {}",
            missing.join(", ")
        ));
    }
    for dep in resolved {
        db.conn()
            .execute(
                "INSERT INTO plugin_dependencies (plugin_cid, dependency_id, dependency_min_version) \
                 VALUES (?1, ?2, ?3) \
                 ON CONFLICT(plugin_cid, dependency_id) DO UPDATE SET dependency_min_version = excluded.dependency_min_version",
                params![dependent_cid, dep.plugin_id, dep.min_version],
            )
            .map_err(|e| format!("failed to record plugin dependency: {e}"))?;
    }
    Ok(())
}

/// The installed bundles `plugin_cid`'s dependencies resolve to.
pub fn list_dependencies(db: &Database, plugin_cid: &str) -> Result<Vec<InstalledPlugin>, String> {
    let mut out = Vec::new();
    for dep in dependency_refs(db, plugin_cid)? {
        if let Some(p) = resolve(db, &dep)? {
            out.push(p);
        }
    }
    Ok(out)
}

fn dependency_refs(db: &Database, plugin_cid: &str) -> Result<Vec<PluginRef>, String> {
    let conn = db.conn();
    let mut stmt = conn
        .prepare(
            "SELECT dependency_id, dependency_min_version FROM plugin_dependencies WHERE plugin_cid = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![plugin_cid], |row| {
            Ok(PluginRef::new(
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// The installed plugins whose dependencies resolve to the bundle
/// `dependency_cid`. Used to refuse uninstalling a plugin others still need.
pub fn list_dependents(
    db: &Database,
    dependency_cid: &str,
) -> Result<Vec<InstalledPlugin>, String> {
    let Some(dependency) = get_installed(db, dependency_cid)? else {
        return Ok(Vec::new());
    };
    let dependent_cids: Vec<String> = {
        let conn = db.conn();
        let mut stmt = conn
            .prepare("SELECT plugin_cid FROM plugin_dependencies WHERE dependency_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![dependency.plugin_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut out = Vec::new();
    for cid in dependent_cids {
        let mut served_here = false;
        for dep in dependency_refs(db, &cid)? {
            if dep.plugin_id == dependency.plugin_id
                && resolve(db, &dep)?.is_some_and(|p| p.plugin_cid == dependency_cid)
            {
                served_here = true;
            }
        }
        if served_here {
            if let Some(p) = get_installed(db, &cid)? {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// Remove a plugin bundle from disk and its rows from the DB. Removing the
/// last installed version of a plugin also clears its capability grants.
pub fn uninstall(db: &Database, plugins_dir: &Path, plugin_cid: &str) -> Result<(), String> {
    let Some(installed) = get_installed(db, plugin_cid)? else {
        return Err(format!("plugin not installed: {plugin_cid}"));
    };
    // DB side first — if it fails, disk is untouched.
    db.conn()
        .execute(
            "DELETE FROM plugin_installed WHERE plugin_cid = ?1",
            params![plugin_cid],
        )
        .map_err(|e| e.to_string())?;
    if installed_versions(db, &installed.plugin_id)?.is_empty() {
        db.conn()
            .execute(
                "DELETE FROM plugin_permissions WHERE plugin_id = ?1",
                params![installed.plugin_id],
            )
            .map_err(|e| e.to_string())?;
    }

    // Disk side.
    let dir = plugins_dir.join(plugin_cid);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("failed to remove plugin dir: {e}"))?;
    }
    Ok(())
}

/// Read the device-local plugin safe mode setting strictly.
///
/// Uses `SettingsStore::try_get` so an absent row yields the registry default
/// (`false`), while a corrupt value or unreadable `app_settings` table fails
/// closed instead of silently allowing community plugin execution or grants.
pub fn read_safe_mode(db: &Database) -> Result<bool, String> {
    crate::settings::SettingsStore::try_get(
        db.conn(),
        &crate::settings::registry::keys::PLUGINS_SAFE_MODE,
    )
    .map_err(|e| format!("unable to verify plugin safe mode policy: {e}"))
}

/// Read the persistent capability grant preference strictly.
///
/// Uses `SettingsStore::try_get` so an absent row yields the registry default
/// (`true`), while a corrupt value or unreadable `app_settings` table fails
/// closed instead of silently writing a persistent `'always'` grant.
pub fn read_allow_persistent_grants(db: &Database) -> Result<bool, String> {
    crate::settings::SettingsStore::try_get(
        db.conn(),
        &crate::settings::registry::keys::PLUGINS_ALLOW_PERSISTENT_GRANTS,
    )
    .map_err(|e| format!("unable to verify persistent plugin permission policy: {e}"))
}

/// Whether `plugin` is an embedded built-in activity shipped by this binary.
pub fn is_builtin(plugin: &InstalledPlugin) -> bool {
    plugin.source == SOURCE_BUILTIN
}

/// Enforce plugin safe mode for a resolved installed plugin.
///
/// Built-in activities remain available when safe mode is enabled. Community
/// (non-builtin) plugins are refused when safe mode is enabled or when the
/// safe-mode setting is unavailable or corrupt.
pub fn ensure_plugin_allowed_in_safe_mode(
    db: &Database,
    plugin: &InstalledPlugin,
) -> Result<(), String> {
    if is_builtin(plugin) {
        return Ok(());
    }
    if read_safe_mode(db)? {
        return Err("community plugins are paused while plugin safe mode is enabled".into());
    }
    Ok(())
}

/// Enforce plugin safe mode for a plugin identified only by manifest id.
///
/// Built-in plugins stay allowed in safe mode. Any non-builtin or unknown
/// plugin id requires safe mode to be readable and disabled.
pub fn ensure_plugin_id_allowed_in_safe_mode(db: &Database, plugin_id: &str) -> Result<(), String> {
    let versions = installed_versions(db, plugin_id)?;
    if !versions.is_empty() && versions.iter().all(is_builtin) {
        return Ok(());
    }
    if read_safe_mode(db)? {
        return Err("community plugins are paused while plugin safe mode is enabled".into());
    }
    Ok(())
}

/// Grant a capability on a plugin (by manifest id, so the grant follows it
/// across versions). Upserts — calling twice with different scopes
/// overwrites the previous grant.
pub fn grant_capability(
    db: &Database,
    plugin_id: &str,
    capability: PluginCapability,
    scope: &str,
    granted_until: Option<&str>,
) -> Result<(), String> {
    if !matches!(scope, "once" | "session" | "always") {
        return Err(format!("invalid permission scope '{scope}'"));
    }
    if read_safe_mode(db)? {
        return Err("new capability grants are blocked while plugin safe mode is enabled".into());
    }
    if scope == "always" && !read_allow_persistent_grants(db)? {
        return Err("persistent 'always' plugin permissions are disabled".into());
    }
    // Some version of the plugin must actually be installed.
    if installed_versions(db, plugin_id)?.is_empty() {
        return Err(format!("plugin not installed: {plugin_id}"));
    }

    db.conn()
        .execute(
            "INSERT INTO plugin_permissions \
             (plugin_id, capability, scope, granted_at, granted_until) \
             VALUES (?1, ?2, ?3, datetime('now'), ?4) \
             ON CONFLICT(plugin_id, capability) DO UPDATE SET \
               scope = excluded.scope, \
               granted_at = excluded.granted_at, \
               granted_until = excluded.granted_until",
            params![plugin_id, capability.as_str(), scope, granted_until],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn revoke_capability(
    db: &Database,
    plugin_id: &str,
    capability: PluginCapability,
) -> Result<(), String> {
    db.conn()
        .execute(
            "DELETE FROM plugin_permissions WHERE plugin_id = ?1 AND capability = ?2",
            params![plugin_id, capability.as_str()],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list_permissions(
    db: &Database,
    plugin_id: &str,
) -> Result<Vec<PluginPermissionRecord>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT plugin_id, capability, scope, granted_at, granted_until \
             FROM plugin_permissions WHERE plugin_id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![plugin_id], |row| {
            Ok(PluginPermissionRecord {
                plugin_id: row.get(0)?,
                capability: row.get(1)?,
                scope: row.get(2)?,
                granted_at: row.get(3)?,
                granted_until: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

fn row_to_installed(row: &rusqlite::Row<'_>) -> rusqlite::Result<InstalledPlugin> {
    let enabled_int: i64 = row.get(9)?;
    Ok(InstalledPlugin {
        plugin_cid: row.get(0)?,
        plugin_id: row.get(1)?,
        name: row.get(2)?,
        version: row.get(3)?,
        author_did: row.get(4)?,
        install_path: row.get(5)?,
        source: row.get(6)?,
        manifest_json: row.get(7)?,
        installed_at: row.get(8)?,
        enabled: enabled_int != 0,
    })
}

/// Point every install's recorded `install_path` at `plugins_dir/<cid>`,
/// where every bundle is written. iOS moves an app's data container when the
/// app is reinstalled or updated, so a path recorded by an earlier install no
/// longer exists and the plugin's screen reads as missing. Run on profile
/// open, before anything reads the paths. Returns the number of rows moved.
pub fn rebase_install_paths(db: &Database, plugins_dir: &Path) -> Result<usize, String> {
    let rows: Vec<(String, String)> = {
        let conn = db.conn();
        let mut stmt = conn
            .prepare("SELECT plugin_cid, install_path FROM plugin_installed")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut moved = 0;
    for (cid, recorded) in rows {
        let current = plugins_dir.join(&cid).to_string_lossy().to_string();
        if recorded != current {
            db.conn()
                .execute(
                    "UPDATE plugin_installed SET install_path = ?1 WHERE plugin_cid = ?2",
                    params![current, cid],
                )
                .map_err(|e| e.to_string())?;
            moved += 1;
        }
    }
    Ok(moved)
}

/// Remove every `source = 'builtin'` install whose CID is not in
/// `keep_cids` — used at startup to drop stale builtin rows left behind
/// when a builtin's manifest (and therefore its CID) changes between
/// releases. Community plugins are never touched. Returns the count
/// pruned.
pub fn prune_builtins_except(
    db: &Database,
    plugins_dir: &Path,
    keep_cids: &[String],
) -> Result<usize, String> {
    let stale: Vec<String> = {
        let conn = db.conn();
        let mut stmt = conn
            .prepare("SELECT plugin_cid FROM plugin_installed WHERE source = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![SOURCE_BUILTIN], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows.into_iter()
            .filter(|cid| !keep_cids.iter().any(|k| k == cid))
            .collect()
    };

    let mut pruned = 0;
    for cid in &stale {
        match uninstall(db, plugins_dir, cid) {
            Ok(()) => pruned += 1,
            Err(e) => log::warn!("failed to prune stale builtin {cid}: {e}"),
        }
    }
    Ok(pruned)
}

/// Enable or disable a plugin. Disabled plugins remain installed but the
/// player refuses to mount them. Capabilities are preserved across the
/// flip — re-enabling restores grants without prompting again.
pub fn set_enabled(db: &Database, plugin_cid: &str, enabled: bool) -> Result<(), String> {
    let rows = db
        .conn()
        .execute(
            "UPDATE plugin_installed SET enabled = ?1 WHERE plugin_cid = ?2",
            params![enabled as i64, plugin_cid],
        )
        .map_err(|e| e.to_string())?;
    if rows == 0 {
        return Err(format!("plugin not installed: {plugin_cid}"));
    }
    Ok(())
}

/// Read the plugin bundle's README markdown if one exists. Returns an
/// empty string if the bundle ships no README. The asset-path traversal
/// guard in [`resolve_asset`] is reused.
pub fn read_docs(plugins_dir: &Path, plugin_cid: &str) -> Result<String, String> {
    for candidate in ["README.md", "readme.md", "README.txt"] {
        let path = match resolve_asset(plugins_dir, plugin_cid, candidate) {
            Ok(p) => p,
            Err(_) => continue,
        };
        match read_file_with_limit(&path, COMMUNITY_MAX_FILE_BYTES) {
            Ok(bytes) => {
                return String::from_utf8(bytes)
                    .map_err(|e| format!("plugin docs are not valid UTF-8: {e}"));
            }
            Err(e) => return Err(format!("failed to read plugin docs: {e}")),
        }
    }
    Ok(String::new())
}

/// Copy an already-inspected community bundle while enforcing the same limits
/// against bytes actually read. The second bound prevents a mutable source
/// file from growing without limit between metadata inspection and copying.
fn copy_tree_bounded(src: &Path, dst: &Path, max_file: Option<u64>) -> Result<(), String> {
    let file_limit = max_file.unwrap_or(COMMUNITY_MAX_TOTAL_BYTES);
    let mut pending = vec![(src.to_path_buf(), dst.to_path_buf())];
    let mut file_count = 0_u64;
    let mut total_bytes = 0_u64;

    while let Some((source_dir, destination_dir)) = pending.pop() {
        for entry in fs::read_dir(&source_dir)
            .map_err(|e| format!("cannot read {}: {e}", source_dir.display()))?
        {
            let entry = entry.map_err(|e| format!("cannot read bundle entry: {e}"))?;
            let file_type = entry
                .file_type()
                .map_err(|e| format!("cannot inspect {}: {e}", entry.path().display()))?;
            let source = entry.path();
            let destination = destination_dir.join(entry.file_name());

            if file_type.is_symlink() {
                return Err(format!("bundle changed to a symlink: {}", source.display()));
            }
            if file_type.is_dir() {
                fs::create_dir_all(&destination)
                    .map_err(|e| format!("cannot create {}: {e}", destination.display()))?;
                pending.push((source, destination));
                continue;
            }
            if !file_type.is_file() {
                return Err(format!("unsupported bundle entry: {}", source.display()));
            }

            file_count = file_count
                .checked_add(1)
                .ok_or_else(|| "plugin file count overflow".to_string())?;
            if file_count > COMMUNITY_MAX_FILES {
                return Err(format!(
                    "bundle changed while copying and exceeds the {} file limit",
                    COMMUNITY_MAX_FILES
                ));
            }

            let mut input = fs::File::open(&source)
                .map_err(|e| format!("cannot open {}: {e}", source.display()))?;
            let mut output = fs::File::create(&destination)
                .map_err(|e| format!("cannot create {}: {e}", destination.display()))?;
            let copied = io::copy(&mut input.by_ref().take(file_limit + 1), &mut output)
                .map_err(|e| format!("cannot copy {}: {e}", source.display()))?;
            if copied > file_limit {
                return Err(format!(
                    "bundle file grew beyond the {file_limit} byte per-file limit while copying"
                ));
            }
            total_bytes = total_bytes
                .checked_add(copied)
                .ok_or_else(|| "plugin aggregate size overflow".to_string())?;
            if total_bytes > COMMUNITY_MAX_TOTAL_BYTES {
                return Err(format!(
                    "bundle grew beyond the {} byte aggregate limit while copying",
                    COMMUNITY_MAX_TOTAL_BYTES
                ));
            }
        }
    }

    Ok(())
}

/// Public helper for the asset protocol handler: resolve
/// `plugins_dir/<cid>/<relative_path>` with path-traversal guard.
/// Whether `cid` is the shape [`verifier::compute_plugin_cid`] produces.
///
/// A plugin CID is the hex of a BLAKE3 digest: exactly 64 lowercase hex
/// characters, nothing else. Checking that before the value is used as a path
/// component or interpolated into a header closes two things at once —
/// directory traversal (the containment check in [`resolve_asset`] compares
/// against a root derived from this same untrusted value, so an escaping CID
/// moves the goalposts with it), and CSP injection via a `;` in the
/// `plugin://{cid}` substitution in `asset_protocol`.
pub fn is_valid_plugin_cid(cid: &str) -> bool {
    cid.len() == 64
        && cid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn resolve_asset(
    plugins_dir: &Path,
    plugin_cid: &str,
    relative_path: &str,
) -> Result<PathBuf, String> {
    // The CID is the first thing checked, because everything below builds on
    // it: `plugins_dir.join(plugin_cid)` becomes the root that the containment
    // check itself uses, so an unvalidated CID that escapes takes the check
    // with it and the comparison passes trivially.
    if !is_valid_plugin_cid(plugin_cid) {
        return Err("invalid plugin cid".into());
    }

    // Reject traversal and absolute paths outright. Mirrors the
    // manifest::validate_relative_path check, but we don't trust the
    // request URL.
    if relative_path.starts_with('/') || relative_path.contains("..") {
        return Err("invalid plugin asset path".into());
    }

    let root = plugins_dir.join(plugin_cid);
    let requested = root.join(relative_path);

    // Canonicalize to resolve any `.` segments and confirm the resolved
    // path is still inside the plugin root. If canonicalize fails the
    // file probably doesn't exist — return the error unchanged.
    let canonical_requested =
        fs::canonicalize(&requested).map_err(|e| format!("plugin asset not found: {e}"))?;
    let canonical_root =
        fs::canonicalize(&root).map_err(|e| format!("plugin root not found: {e}"))?;

    if !canonical_requested.starts_with(&canonical_root) {
        return Err("plugin asset path escapes bundle root".into());
    }

    Ok(canonical_requested)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use rand::rngs::OsRng;
    use tempfile::TempDir;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("db");
        db.run_migrations().expect("migrations");
        db
    }

    #[test]
    fn grader_cwasm_filename_is_target_scoped() {
        let name = grader_cwasm_filename();
        // grader.<os>-<arch>-<backend>.cwasm — carries this build's OS + arch so
        // a cranelift artifact and a pulley artifact never share a filename.
        assert!(name.starts_with("grader."), "unexpected prefix: {name}");
        assert!(name.ends_with(".cwasm"), "unexpected suffix: {name}");
        assert!(
            name.contains(std::env::consts::OS) && name.contains(std::env::consts::ARCH),
            "filename must encode os + arch: {name}"
        );
        let backend = if cfg!(target_os = "ios") {
            "pulley"
        } else {
            "cranelift"
        };
        assert!(
            name.contains(backend),
            "filename must encode backend: {name}"
        );
    }

    fn build_bundle(dir: &Path) -> (String, SigningKey) {
        let sk = SigningKey::generate(&mut OsRng);
        let hybrid = crate::crypto::did::test_hybrid(&sk);
        let did = hybrid.short_did();
        let did_doc = hybrid.long_did();

        let manifest_json = format!(
            r#"{{
                "id": "{}#demo",
                "version": "0.1.0",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "Demo",
                "author_did": "{}",
                "author_did_document": "{}",
                "kinds": ["interactive"],
                "platforms": ["macos", "windows", "linux", "ios", "android"],
                "entry": "ui/index.html"
            }}"#,
            did.as_str(),
            did.as_str(),
            did_doc.as_str()
        );

        fs::write(dir.join(MANIFEST_FILENAME), &manifest_json).unwrap();
        let sig = sk.sign(manifest_json.as_bytes());
        fs::write(dir.join(SIGNATURE_FILENAME), sig.to_bytes()).unwrap();

        fs::create_dir_all(dir.join("ui")).unwrap();
        fs::write(dir.join("ui/index.html"), "<html></html>").unwrap();

        let digest = blake3::hash(&fs::read(dir.join("ui/index.html")).unwrap())
            .to_hex()
            .to_string();
        add_files_map(dir, &sk, &[("ui/index.html", &digest)]);

        (fs::read_to_string(dir.join(MANIFEST_FILENAME)).unwrap(), sk)
    }

    /// Build a signed bundle with a given slug + declared dependencies.
    /// Returns the plugin's manifest id (`did:key:...#slug`).
    fn build_bundle_slug(dir: &Path, slug: &str, deps: &[String]) -> String {
        build_bundle_with_key(dir, slug, deps).0
    }

    /// As [`build_bundle_slug`], but hands back the author key so a test can
    /// re-sign the manifest after editing it.
    fn build_bundle_with_key(dir: &Path, slug: &str, deps: &[String]) -> (String, SigningKey) {
        let sk = SigningKey::generate(&mut OsRng);
        let id = build_versioned(dir, &sk, slug, "0.1.0", deps);
        (id, sk)
    }

    /// A signed bundle at `version`, by the author `sk`. Bundles built with
    /// the same key and slug are versions of one plugin (same manifest id).
    fn build_versioned(
        dir: &Path,
        sk: &SigningKey,
        slug: &str,
        version: &str,
        deps: &[String],
    ) -> String {
        let hybrid = crate::crypto::did::test_hybrid(sk);
        let did = hybrid.short_did();
        let did_doc = hybrid.long_did();
        let id = format!("{}#{}", did.as_str(), slug);
        let deps_json = serde_json::to_string(deps).unwrap();
        let manifest_json = format!(
            r#"{{
                "id": "{id}",
                "version": "{version}",
                "api_version": "1",
                "host_min_version": "0.1.0",
                "name": "Plugin {slug}",
                "author_did": "{did}",
                "author_did_document": "{did_doc}",
                "kinds": ["interactive"],
                "platforms": ["macos", "windows", "linux", "ios", "android"],
                "entry": "ui/index.html",
                "dependencies": {deps_json}
            }}"#,
            did = did.as_str(),
            did_doc = did_doc.as_str()
        );
        fs::write(dir.join(MANIFEST_FILENAME), &manifest_json).unwrap();
        let sig = sk.sign(manifest_json.as_bytes());
        fs::write(dir.join(SIGNATURE_FILENAME), sig.to_bytes()).unwrap();
        fs::create_dir_all(dir.join("ui")).unwrap();
        fs::write(dir.join("ui/index.html"), "<html></html>").unwrap();
        let digest = blake3::hash(&fs::read(dir.join("ui/index.html")).unwrap())
            .to_hex()
            .to_string();
        add_files_map(dir, sk, &[("ui/index.html", &digest)]);
        id
    }

    #[test]
    fn a_lesson_pinned_to_1_2_resolves_to_installed_1_9_and_refuses_2_0() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let author = SigningKey::generate(&mut OsRng);
        let mut id = String::new();
        let mut installed = std::collections::HashMap::new();
        for version in ["1.0.0", "1.9.0", "2.0.0"] {
            let src = TempDir::new().unwrap();
            id = build_versioned(src.path(), &author, "editor", version, &[]);
            let plugin = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
            installed.insert(version, plugin.plugin_cid);
        }

        let lesson = PluginRef::new(&id, "1.2.0");
        let resolved = resolve(&db, &lesson).unwrap().expect("1.9 satisfies 1.2");
        assert_eq!(resolved.version, "1.9.0");
        assert_eq!(resolved.plugin_cid, installed["1.9.0"]);
        assert_eq!(resolved.plugin_id, id);

        // Without 1.9, neither the older 1.0 nor the breaking 2.0 will do.
        uninstall(&db, plugins_dir.path(), &installed["1.9.0"]).unwrap();
        assert!(resolve(&db, &lesson).unwrap().is_none());
        assert_eq!(
            resolve(&db, &PluginRef::new(&id, "2.0.0"))
                .unwrap()
                .map(|p| p.version),
            Some("2.0.0".to_string())
        );
    }

    /// Before 1.0 the minor version is the breaking one (semver caret):
    /// a lesson pinned to 0.1 takes 0.1.5 but not 0.2.0.
    #[test]
    fn a_lesson_pinned_to_0_1_resolves_to_installed_0_1_5_and_refuses_0_2_0() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let author = SigningKey::generate(&mut OsRng);
        let mut id = String::new();
        let mut installed = std::collections::HashMap::new();
        for version in ["0.1.5", "0.2.0"] {
            let src = TempDir::new().unwrap();
            id = build_versioned(src.path(), &author, "editor", version, &[]);
            let plugin = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
            installed.insert(version, plugin.plugin_cid);
        }

        let lesson = PluginRef::new(&id, "0.1.0");
        let resolved = resolve(&db, &lesson).unwrap().expect("0.1.5 satisfies 0.1");
        assert_eq!(resolved.version, "0.1.5");

        uninstall(&db, plugins_dir.path(), &installed["0.1.5"]).unwrap();
        assert!(
            resolve(&db, &lesson).unwrap().is_none(),
            "0.2.0 may break a lesson written for 0.1"
        );
    }

    #[test]
    fn camera_consent_survives_a_version_bump_and_the_old_version_leaving() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let author = SigningKey::generate(&mut OsRng);
        let old_src = TempDir::new().unwrap();
        let id = build_versioned(old_src.path(), &author, "camera", "1.0.0", &[]);
        let old = install_from_directory(&db, plugins_dir.path(), old_src.path()).unwrap();
        grant_capability(&db, &id, PluginCapability::Camera, "always", None).unwrap();

        let new_src = TempDir::new().unwrap();
        build_versioned(new_src.path(), &author, "camera", "1.1.0", &[]);
        install_from_directory(&db, plugins_dir.path(), new_src.path()).unwrap();
        uninstall(&db, plugins_dir.path(), &old.plugin_cid).unwrap();

        let grants: Vec<String> = list_permissions(&db, &id)
            .unwrap()
            .into_iter()
            .map(|p| p.capability)
            .collect();
        // The camera grant carries; the microphone was never granted, so a
        // version that adds it is asked.
        assert_eq!(grants, vec!["camera".to_string()]);
    }

    #[test]
    fn install_with_satisfied_dependency_records_edges() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();

        let dep_src = TempDir::new().unwrap();
        let dep_id = build_bundle_slug(dep_src.path(), "dep", &[]);
        let dep = install_from_directory(&db, plugins_dir.path(), dep_src.path()).unwrap();

        let parent_src = TempDir::new().unwrap();
        build_bundle_slug(parent_src.path(), "parent", std::slice::from_ref(&dep_id));
        let parent = install_from_directory(&db, plugins_dir.path(), parent_src.path()).unwrap();

        let deps = list_dependencies(&db, &parent.plugin_cid).unwrap();
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].plugin_cid, dep.plugin_cid);

        let dependents = list_dependents(&db, &dep.plugin_cid).unwrap();
        assert_eq!(dependents.len(), 1);
        assert_eq!(dependents[0].plugin_cid, parent.plugin_cid);

        // The dependency is recorded by name and resolves to the bundle.
        let by_id = resolve(&db, &PluginRef::new(&dep_id, "0.1.0"))
            .unwrap()
            .unwrap();
        assert_eq!(by_id.plugin_cid, dep.plugin_cid);
    }

    #[test]
    fn install_with_missing_dependency_is_rejected_and_rolled_back() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();

        let parent_src = TempDir::new().unwrap();
        let bogus = "did:key:z6MkubM4drVzMMYqS5wyWo2tqtWgLrGCMY4qNsEaUjHbLbAN#nope".to_string();
        build_bundle_slug(parent_src.path(), "parent", &[bogus]);

        let err = install_from_directory(&db, plugins_dir.path(), parent_src.path());
        assert!(err.is_err());
        // Rolled back: nothing installed, no bundle dir left behind.
        assert_eq!(list_installed(&db).unwrap().len(), 0);
    }

    #[test]
    fn dependency_edges_cascade_when_dependency_removed() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();

        let dep_src = TempDir::new().unwrap();
        let dep_id = build_bundle_slug(dep_src.path(), "dep", &[]);
        let dep = install_from_directory(&db, plugins_dir.path(), dep_src.path()).unwrap();

        let parent_src = TempDir::new().unwrap();
        build_bundle_slug(parent_src.path(), "parent", &[dep_id]);
        let parent = install_from_directory(&db, plugins_dir.path(), parent_src.path()).unwrap();

        // Mechanical uninstall of the dependency cascades its edges away.
        uninstall(&db, plugins_dir.path(), &dep.plugin_cid).unwrap();
        assert!(list_dependencies(&db, &parent.plugin_cid)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn install_then_list() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());

        let installed =
            install_from_directory(&db, plugins_dir.path(), src.path()).expect("install");
        assert_eq!(installed.name, "Demo");
        assert_eq!(installed.source, SOURCE_LOCAL_FILE);

        let list = list_installed(&db).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].plugin_cid, installed.plugin_cid);
    }

    #[test]
    fn reinstall_is_idempotent() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());

        let a = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
        let b = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
        assert_eq!(a.plugin_cid, b.plugin_cid);

        assert_eq!(list_installed(&db).unwrap().len(), 1);
    }

    #[test]
    fn uninstall_removes_row_and_dir() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());

        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
        let dir = plugins_dir.path().join(&installed.plugin_cid);
        assert!(dir.exists());

        uninstall(&db, plugins_dir.path(), &installed.plugin_cid).unwrap();
        assert!(!dir.exists());
        assert_eq!(list_installed(&db).unwrap().len(), 0);
    }

    #[test]
    fn rejects_bad_signature() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        // Corrupt the signature.
        let mut sig = fs::read(src.path().join(SIGNATURE_FILENAME)).unwrap();
        sig[0] ^= 0xFF;
        fs::write(src.path().join(SIGNATURE_FILENAME), sig).unwrap();

        let err = install_from_directory(&db, plugins_dir.path(), src.path());
        assert!(err.is_err());
    }

    #[test]
    fn rejects_signature_with_wrong_length_before_verification() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        fs::write(src.path().join(SIGNATURE_FILENAME), [0_u8; 63]).unwrap();

        let error = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap_err();
        assert!(error.contains("signature must be exactly 64 bytes"));
    }

    #[test]
    fn rejects_oversized_manifest_before_parsing() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        fs::File::create(src.path().join(MANIFEST_FILENAME))
            .unwrap()
            .set_len(COMMUNITY_MAX_MANIFEST_BYTES + 1)
            .unwrap();
        fs::write(
            src.path().join(SIGNATURE_FILENAME),
            [0_u8; COMMUNITY_SIGNATURE_BYTES as usize],
        )
        .unwrap();

        let error = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap_err();
        assert!(error.contains("manifest exceeds the 262144 byte limit"));
    }

    #[test]
    fn rejects_more_than_512_bundle_files() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        for index in 0..510 {
            fs::write(src.path().join(format!("extra-{index}")), []).unwrap();
        }

        let error = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap_err();
        assert!(error.contains("exceeds the 512 file limit"));
    }

    #[test]
    fn rejects_file_larger_than_16_mib_without_reading_it() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        fs::File::create(src.path().join("oversized.bin"))
            .unwrap()
            .set_len(COMMUNITY_MAX_FILE_BYTES + 1)
            .unwrap();

        let error = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap_err();
        assert!(error.contains("exceeds the 16777216 byte per-file limit"));
    }

    #[test]
    fn first_party_publishers_have_no_per_file_cap() {
        assert_eq!(max_file_bytes_for(false), Some(COMMUNITY_MAX_FILE_BYTES));
        assert_eq!(max_file_bytes_for(true), None);
        let first_party = &crate::network_profile::embedded_preprod()
            .unwrap()
            .first_party_plugin_publishers[0];
        assert_eq!(max_file_bytes(first_party), None);
        assert_eq!(
            max_file_bytes("did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK"),
            Some(COMMUNITY_MAX_FILE_BYTES)
        );

        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        fs::File::create(src.path().join("large.bin"))
            .unwrap()
            .set_len(COMMUNITY_MAX_FILE_BYTES + 1)
            .unwrap();
        assert!(validate_bundle_limits(src.path(), Some(COMMUNITY_MAX_FILE_BYTES)).is_err());
        validate_bundle_limits(src.path(), None).unwrap();
        let path = src.path().join("large.bin");
        assert!(hash_file_bounded(&path, Some(COMMUNITY_MAX_FILE_BYTES)).is_err());
        hash_file_bounded(&path, None).unwrap();
    }

    #[test]
    fn rejects_bundle_larger_than_32_mib_in_aggregate() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        for name in ["large-a.bin", "large-b.bin"] {
            fs::File::create(src.path().join(name))
                .unwrap()
                .set_len(COMMUNITY_MAX_FILE_BYTES)
                .unwrap();
        }

        let error = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap_err();
        assert!(error.contains("exceeds the 33554432 byte aggregate limit"));
    }

    #[test]
    fn grant_and_revoke() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();

        grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Microphone,
            "always",
            None,
        )
        .unwrap();
        let perms = list_permissions(&db, &installed.plugin_id).unwrap();
        assert_eq!(perms.len(), 1);
        assert_eq!(perms[0].capability, "microphone");
        assert_eq!(perms[0].scope, "always");

        revoke_capability(&db, &installed.plugin_id, PluginCapability::Microphone).unwrap();
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());
    }

    /// A `.cwasm` is serialized compiled code, and Wasmtime deserialization
    /// executes it — Wasmtime's version header is a compatibility check, not
    /// an authenticity one. So a bundle shipping one is shipping machine code
    /// with a filename that gets it run, and install must not keep it.
    ///
    /// The exploitable shape was: a bundle with a `grader.wasm` that fails to
    /// compile (its BLAKE3 still matches the manifest, because the check
    /// compares hashes rather than validity) plus a crafted `.cwasm`.
    /// Precompilation was best-effort, so it logged a warning and left the
    /// crafted file exactly where the loader prefers to find it.
    #[test]
    fn a_bundle_cannot_smuggle_in_a_precompiled_grader() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle_slug(src.path(), "smuggler", &[]);

        // The attacker's artifact, named exactly what the loader looks for.
        let planted = src.path().join(grader_cwasm_filename());
        fs::write(&planted, b"\x00this-would-be-native-code").unwrap();
        fs::write(cwasm_digest_path(&planted), "attacker-controlled sidecar").unwrap();
        // And one for another target, to prove the purge is not name-specific.
        fs::write(src.path().join("grader.other-arch-cranelift.cwasm"), b"x").unwrap();

        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
        let dest = plugins_dir.path().join(&installed.plugin_cid);

        let leftovers: Vec<_> = fs::read_dir(&dest)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".cwasm") || n.ends_with(CWASM_DIGEST_SUFFIX))
            .collect();
        assert!(
            leftovers.is_empty(),
            "a bundle-supplied .cwasm survived install: {leftovers:?}"
        );
        // The rest of the bundle is untouched — this is a targeted purge, not
        // a refusal to install.
        assert!(dest.join("ui/index.html").is_file());
    }

    /// The digest sidecar records both source and compiled output. Its path is
    /// deterministic so the loader can require it beside the artifact.
    #[test]
    fn a_cwasm_digest_sits_beside_its_artifact() {
        let dir = TempDir::new().unwrap();
        let cwasm = dir.path().join(grader_cwasm_filename());
        assert_eq!(
            cwasm_digest_path(&cwasm)
                .file_name()
                .unwrap()
                .to_string_lossy(),
            format!("{}{}", grader_cwasm_filename(), CWASM_DIGEST_SUFFIX)
        );
    }

    #[test]
    #[cfg(grader)]
    fn prepared_grader_installs_with_source_bound_artifact() {
        let db = test_db();
        let dir = TempDir::new().unwrap();
        let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .find(|bundle| bundle.slug == "mcq")
            .unwrap();
        let wasm = bundle.grader_wasm.unwrap();
        let prepared = prepare_grader(wasm);
        let expected = prepared.compiled.as_ref().unwrap().clone();
        let installed = install_builtin_prepared(
            &db,
            dir.path(),
            crate::plugins::files::test_store(),
            bundle,
            Some(&prepared),
        )
        .unwrap();
        let cwasm = Path::new(&installed.install_path).join(grader_cwasm_filename());
        assert_eq!(fs::read(&cwasm).unwrap(), expected);
        assert_eq!(
            fs::read_to_string(cwasm_digest_path(&cwasm)).unwrap(),
            cwasm_digest_record(&prepared.source_cid, &expected)
        );
        assert!(get_installed(&db, &installed.plugin_cid).unwrap().is_some());
    }

    #[test]
    fn failed_preparation_does_not_retry_compilation_during_install() {
        let db = test_db();
        let dir = TempDir::new().unwrap();
        let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .find(|bundle| bundle.slug == "mcq")
            .unwrap();
        let prepared = PreparedGrader {
            source_cid: blake3::hash(bundle.grader_wasm.unwrap())
                .to_hex()
                .to_string(),
            compiled: Err("test compilation failure".into()),
            from_cache: false,
        };
        let installed = install_builtin_prepared(
            &db,
            dir.path(),
            crate::plugins::files::test_store(),
            bundle,
            Some(&prepared),
        )
        .unwrap();
        assert!(!Path::new(&installed.install_path)
            .join(grader_cwasm_filename())
            .exists());
        // The install still succeeds; grading loads the embedded grader and
        // compiles it on first use.
        assert!(get_installed(&db, &installed.plugin_cid).unwrap().is_some());
    }

    #[test]
    fn prepared_artifact_cannot_be_written_for_a_different_source() {
        let dir = TempDir::new().unwrap();
        let prepared = PreparedGrader {
            source_cid: blake3::hash(b"original").to_hex().to_string(),
            compiled: Ok(b"compiled original".to_vec()),
            from_cache: false,
        };
        assert!(write_builtin_grader(dir.path(), b"different", Some(&prepared)).is_err());
        assert!(!dir.path().join(grader_cwasm_filename()).exists());
    }

    /// `plugin_cid` is BLAKE3 of manifest.json alone. A manifest that pins its
    /// bundle's file digests is what makes the CID — and any DAO attestation
    /// over it — a statement about the code that runs, rather than about one
    /// JSON file.
    #[test]
    fn a_manifest_that_pins_files_rejects_a_swapped_bundle() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(src.path(), "pinned", &[]);

        // Pin the entry file as it stands, then swap it — same manifest, same
        // signature, same CID, different code.
        let entry = src.path().join("ui/index.html");
        let digest = blake3::hash(&fs::read(&entry).unwrap())
            .to_hex()
            .to_string();
        add_files_map(src.path(), &sk, &[("ui/index.html", &digest)]);
        fs::write(&entry, "<html><script>stealTheVault()</script></html>").unwrap();

        let err = install_from_directory(&db, plugins_dir.path(), src.path())
            .expect_err("a bundle whose files do not match its manifest must be refused");
        assert!(err.contains("does not match the manifest"), "{err}");
        assert_eq!(list_installed(&db).unwrap().len(), 0);
    }

    /// An unlisted file is refused too — otherwise "the manifest lists what is
    /// in the bundle" means nothing and an attacker just adds a file for the
    /// entry point to import.
    #[test]
    fn a_manifest_that_pins_files_rejects_an_extra_file() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(src.path(), "extra", &[]);

        let entry = src.path().join("ui/index.html");
        let digest = blake3::hash(&fs::read(&entry).unwrap())
            .to_hex()
            .to_string();
        add_files_map(src.path(), &sk, &[("ui/index.html", &digest)]);
        fs::write(src.path().join("ui/evil.js"), "stealTheVault()").unwrap();

        let err = install_from_directory(&db, plugins_dir.path(), src.path())
            .expect_err("an unlisted bundle file must be refused");
        assert!(err.contains("does not list"), "{err}");
    }

    /// A community plugin has no embedded bytes, so it keeps grading from the
    /// `grader.wasm` it shipped, and a file swapped after install is refused.
    #[test]
    #[cfg(grader)]
    fn a_community_plugin_grades_from_its_on_disk_grader() {
        use crate::plugins::wasm_runtime::{GraderBudgets, GraderRuntime};

        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(src.path(), "quiz", &[]);

        // A community copy of the MCQ grader under its own manifest.
        let wasm = include_bytes!("../../../plugins/builtin/mcq-grader/dist/mcq_grader.wasm");
        let grader_cid = blake3::hash(wasm).to_hex().to_string();
        fs::write(src.path().join(GRADER_FILENAME), wasm).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(src.path().join(MANIFEST_FILENAME)).unwrap()).unwrap();
        manifest["kinds"] = serde_json::json!(["graded"]);
        manifest["grader"] = serde_json::json!({
            "cid": grader_cid,
            "blake3": grader_cid,
            "entrypoint": "alex_grade",
        });
        fs::write(
            src.path().join(MANIFEST_FILENAME),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let ui_digest = blake3::hash(&fs::read(src.path().join("ui/index.html")).unwrap())
            .to_hex()
            .to_string();
        add_files_map(
            src.path(),
            &sk,
            &[
                ("ui/index.html", &ui_digest),
                (GRADER_FILENAME, &grader_cid),
            ],
        );

        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();
        let bundle_dir = Path::new(&installed.install_path);
        assert!(bundle_dir.join(GRADER_FILENAME).exists());

        let bytes = load_grader(bundle_dir, &installed.plugin_cid, &grader_cid).unwrap();
        assert_eq!(&*bytes, &wasm[..]);
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": { "kind": "single", "options": ["A", "B"], "correct_indices": [1] },
            "submission": { "selected_indices": [1] },
        }))
        .unwrap();
        let record = GraderRuntime::new()
            .unwrap()
            .grade(
                &grader_cid,
                &bytes,
                Some(&bundle_dir.join(grader_cwasm_filename())),
                &input,
                GraderBudgets::default(),
            )
            .unwrap();
        assert_eq!(record.score, 1.0);

        fs::write(bundle_dir.join(GRADER_FILENAME), b"\0asm swapped").unwrap();
        let error = load_grader(bundle_dir, &installed.plugin_cid, &grader_cid)
            .expect_err("a swapped community grader must be refused");
        assert!(error.contains("hash mismatch"), "{error}");
    }

    /// A built-in's grader comes from the binary, so a `grader.wasm` planted
    /// in its directory is never what runs.
    #[test]
    fn a_planted_grader_beside_a_builtin_is_ignored() {
        let db = test_db();
        let dir = TempDir::new().unwrap();
        let bundle = crate::plugins::builtins::find_bundle_by_cid(
            &crate::plugins::builtins::mcq_plugin_cid(),
        )
        .unwrap();
        let installed =
            install_builtin(&db, dir.path(), crate::plugins::files::test_store(), bundle).unwrap();
        let bundle_dir = Path::new(&installed.install_path);
        fs::write(bundle_dir.join(GRADER_FILENAME), b"\0asm planted").unwrap();

        let grader_cid = get_manifest(&db, &installed.plugin_cid)
            .unwrap()
            .grader
            .unwrap()
            .cid;
        let bytes = load_grader(bundle_dir, &installed.plugin_cid, &grader_cid).unwrap();
        assert_eq!(&*bytes, bundle.grader_wasm.unwrap());

        // A later startup refresh clears the stray file away.
        install_builtin(&db, dir.path(), crate::plugins::files::test_store(), bundle).unwrap();
        assert!(!bundle_dir.join(GRADER_FILENAME).exists());
    }

    /// A bundle whose files match installs normally.
    #[test]
    fn a_manifest_that_pins_matching_files_installs() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(src.path(), "honest", &[]);

        let entry = src.path().join("ui/index.html");
        let digest = blake3::hash(&fs::read(&entry).unwrap())
            .to_hex()
            .to_string();
        add_files_map(src.path(), &sk, &[("ui/index.html", &digest)]);

        install_from_directory(&db, plugins_dir.path(), src.path())
            .expect("a bundle matching its manifest must install");
    }

    /// Community bundles without a complete file map fail closed. There are no
    /// launched legacy installs to preserve; embedded built-ins use their
    /// separate trusted installation path.
    #[test]
    fn a_manifest_without_a_files_map_is_rejected() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(src.path(), "unpinned", &[]);
        remove_files_map(src.path(), &sk);

        let error = install_from_directory(&db, plugins_dir.path(), src.path())
            .expect_err("an unpinned community bundle must be refused");
        assert!(error.contains("must include"), "{error}");
        assert!(list_installed(&db).unwrap().is_empty());
    }

    /// Rewrite the bundle's manifest with a `files` map and re-sign it.
    fn add_files_map(dir: &Path, sk: &SigningKey, files: &[(&str, &str)]) {
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(MANIFEST_FILENAME)).unwrap()).unwrap();
        let map: serde_json::Map<String, serde_json::Value> = files
            .iter()
            .map(|(k, v)| ((*k).to_string(), serde_json::json!(v)))
            .collect();
        manifest["files"] = serde_json::Value::Object(map);
        let json = serde_json::to_string_pretty(&manifest).unwrap();
        fs::write(dir.join(MANIFEST_FILENAME), &json).unwrap();
        let sig = sk.sign(json.as_bytes());
        fs::write(dir.join(SIGNATURE_FILENAME), sig.to_bytes()).unwrap();
    }

    fn remove_files_map(dir: &Path, sk: &SigningKey) {
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(MANIFEST_FILENAME)).unwrap()).unwrap();
        manifest.as_object_mut().unwrap().remove("files");
        let json = serde_json::to_string_pretty(&manifest).unwrap();
        fs::write(dir.join(MANIFEST_FILENAME), &json).unwrap();
        let sig = sk.sign(json.as_bytes());
        fs::write(dir.join(SIGNATURE_FILENAME), sig.to_bytes()).unwrap();
    }

    /// Re-sign the manifest in `dir` after setting `field` to `value`.
    fn set_manifest_field(dir: &Path, sk: &SigningKey, field: &str, value: serde_json::Value) {
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(MANIFEST_FILENAME)).unwrap()).unwrap();
        manifest[field] = value;
        let json = serde_json::to_string_pretty(&manifest).unwrap();
        fs::write(dir.join(MANIFEST_FILENAME), &json).unwrap();
        let sig = sk.sign(json.as_bytes());
        fs::write(dir.join(SIGNATURE_FILENAME), sig.to_bytes()).unwrap();
    }

    #[test]
    fn a_four_platform_community_plugin_is_refused_and_a_five_platform_one_installs() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();

        let four = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(four.path(), "four", &[]);
        set_manifest_field(
            four.path(),
            &sk,
            "platforms",
            serde_json::json!(["macos", "windows", "linux", "ios"]),
        );
        let err = install_from_directory(&db, plugins_dir.path(), four.path()).unwrap_err();
        assert!(err.contains("leaves out: android"), "{err}");
        assert!(list_installed(&db).unwrap().is_empty());

        let none = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(none.path(), "none", &[]);
        set_manifest_field(none.path(), &sk, "platforms", serde_json::json!([]));
        let err = install_from_directory(&db, plugins_dir.path(), none.path()).unwrap_err();
        assert!(err.contains("macos, windows, linux, ios, android"), "{err}");

        let five = TempDir::new().unwrap();
        let (_, sk) = build_bundle_with_key(five.path(), "five", &[]);
        set_manifest_field(
            five.path(),
            &sk,
            "test_record",
            serde_json::json!("https://example.org/five/test-record"),
        );
        let installed = install_from_directory(&db, plugins_dir.path(), five.path()).unwrap();
        let m = manifest::parse_and_validate(installed.manifest_json.as_bytes()).unwrap();
        assert_eq!(
            m.test_record.as_deref(),
            Some("https://example.org/five/test-record")
        );
    }

    #[test]
    fn resolve_asset_rejects_traversal() {
        // A real CID: 64 lowercase hex characters, which is what
        // `compute_plugin_cid` produces.
        let cid = "a".repeat(64);
        let plugins_dir = TempDir::new().unwrap();
        let cid_dir = plugins_dir.path().join(&cid);
        fs::create_dir_all(cid_dir.join("ui")).unwrap();
        fs::write(cid_dir.join("ui/index.html"), "<html></html>").unwrap();

        assert!(resolve_asset(plugins_dir.path(), &cid, "ui/index.html").is_ok());
        assert!(resolve_asset(plugins_dir.path(), &cid, "../outside").is_err());
        assert!(resolve_asset(plugins_dir.path(), &cid, "/etc/passwd").is_err());
    }

    /// The CID is a path component *and* is interpolated into the per-plugin
    /// CSP header, and the containment check in `resolve_asset` compares
    /// against a root built from this same value — so an escaping CID moves
    /// the goalposts with it and the check passes trivially. Validate first.
    #[test]
    fn resolve_asset_rejects_a_malformed_cid() {
        let plugins_dir = TempDir::new().unwrap();

        for bad in [
            "..",
            "../..",
            "abc123",                                     // too short to be a BLAKE3 hex
            &"a".repeat(63),                              // off by one
            &"a".repeat(65),                              // off by one the other way
            &format!("{}; script-src *", "a".repeat(50)), // CSP injection
            &"A".repeat(64),                              // uppercase is not what we emit
            &"g".repeat(64),                              // not hex
            "",
        ] {
            assert!(
                resolve_asset(plugins_dir.path(), bad, "ui/index.html").is_err(),
                "cid {bad:?} should have been refused"
            );
            assert!(!is_valid_plugin_cid(bad), "cid {bad:?} should be invalid");
        }

        assert!(is_valid_plugin_cid(&"0123456789abcdef".repeat(4)));
    }

    #[test]
    fn grant_capability_refuses_when_safe_mode_enabled_or_corrupt_or_unavailable() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();

        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::PLUGINS_SAFE_MODE,
            true,
        )
        .unwrap();
        let err = grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Microphone,
            "always",
            None,
        )
        .unwrap_err();
        assert!(err.contains("safe mode"));
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());

        // Corrupt safe-mode value fails closed.
        db.conn()
            .execute(
                "UPDATE app_settings SET value = 'maybe' WHERE key = ?1",
                params![crate::settings::registry::keys::PLUGINS_SAFE_MODE.key],
            )
            .unwrap();
        let err = grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Microphone,
            "session",
            None,
        )
        .unwrap_err();
        assert!(err.contains("unable to verify plugin safe mode policy"));
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());

        // Unavailable settings table fails closed.
        db.conn().execute("DROP TABLE app_settings", []).unwrap();
        let err = grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Microphone,
            "once",
            None,
        )
        .unwrap_err();
        assert!(err.contains("unable to verify plugin safe mode policy"));
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn grant_capability_enforces_persistent_permission_preference_and_fails_closed() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        let installed = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();

        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::PLUGINS_ALLOW_PERSISTENT_GRANTS,
            false,
        )
        .unwrap();

        // Durable 'always' grant is refused.
        let err = grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Camera,
            "always",
            None,
        )
        .unwrap_err();
        assert!(err.contains("persistent 'always' plugin permissions are disabled"));
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());

        // Non-persistent scopes remain allowed when safe mode is off.
        grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Camera,
            "session",
            None,
        )
        .unwrap();
        revoke_capability(&db, &installed.plugin_id, PluginCapability::Camera).unwrap();

        // Corrupt persistent-grants row fails closed on 'always'.
        db.conn()
            .execute(
                "UPDATE app_settings SET value = 'invalid-bool' WHERE key = ?1",
                params![crate::settings::registry::keys::PLUGINS_ALLOW_PERSISTENT_GRANTS.key],
            )
            .unwrap();
        let err = grant_capability(
            &db,
            &installed.plugin_id,
            PluginCapability::Camera,
            "always",
            None,
        )
        .unwrap_err();
        assert!(err.contains("unable to verify persistent plugin permission policy"));
        assert!(list_permissions(&db, &installed.plugin_id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn safe_mode_allows_builtins_and_refuses_community_plugins() {
        let db = test_db();
        let plugins_dir = TempDir::new().unwrap();
        let src = TempDir::new().unwrap();
        build_bundle(src.path());
        let community = install_from_directory(&db, plugins_dir.path(), src.path()).unwrap();

        let store = DeviceStore::open(plugins_dir.path()).unwrap();
        let mcq = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "mcq")
            .expect("mcq builtin");
        let builtin = install_builtin(&db, plugins_dir.path(), &store, mcq).unwrap();

        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::PLUGINS_SAFE_MODE,
            true,
        )
        .unwrap();

        assert!(ensure_plugin_allowed_in_safe_mode(&db, &builtin).is_ok());
        assert!(ensure_plugin_id_allowed_in_safe_mode(&db, &builtin.plugin_id).is_ok());

        let err = ensure_plugin_allowed_in_safe_mode(&db, &community).unwrap_err();
        assert!(err.contains("safe mode"));
        let err = ensure_plugin_id_allowed_in_safe_mode(&db, &community.plugin_id).unwrap_err();
        assert!(err.contains("safe mode"));

        // Corrupt safe-mode value refuses community plugins while keeping built-ins working.
        db.conn()
            .execute(
                "UPDATE app_settings SET value = 'corrupt' WHERE key = ?1",
                params![crate::settings::registry::keys::PLUGINS_SAFE_MODE.key],
            )
            .unwrap();
        assert!(ensure_plugin_allowed_in_safe_mode(&db, &builtin).is_ok());
        assert!(ensure_plugin_allowed_in_safe_mode(&db, &community).is_err());
        assert!(ensure_plugin_id_allowed_in_safe_mode(&db, &community.plugin_id).is_err());
    }
}
