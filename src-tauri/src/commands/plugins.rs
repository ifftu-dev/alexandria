//! IPC commands for the community plugin system.
//!
//! Phase 1 — install, uninstall, list, inspect, capability consent.
//! Phase 2 — submit-and-grade against deterministic WASM graders.
//! Phase 3 (later) — discovery/gossip commands alongside these.

use std::path::PathBuf;

use std::collections::HashSet;

use crate::profile::scope::ProfileState as State;
use rusqlite::{params, OptionalExtension};
use tauri::{AppHandle, Emitter};

use crate::credentials::Issuer;
use crate::crypto::hash::entity_id;
use crate::db::{executor::DatabaseWorkload, Database};
use crate::domain::plugin::{
    InstalledPlugin, IrlSubmission, PluginCapability, PluginCatalogEntry, PluginManifest,
    PluginPermissionRecord, ReviewQueueItem,
};
use crate::plugins::files::{self, DeviceStore};
use crate::plugins::identity::PluginRef;
use crate::plugins::irl_attempts::{self, review, Attempt, Evidence, SaveResult};
use crate::plugins::lifecycle;
use crate::plugins::settings as plugin_settings;
#[cfg(grader)]
use crate::plugins::wasm_runtime::{GraderBudgets, ScoreRecord};
use crate::plugins::{builtins, catalog, irl_review, manifest, registry, verifier};
use crate::AppState;

pub(super) async fn plugin_db<T, F>(
    state: &State<'_, AppState>,
    workload: DatabaseWorkload,
    label: &'static str,
    operation: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Database) -> Result<T, String> + Send + 'static,
{
    state
        .db_executor
        .execute(workload, state.profile_lease(), label, operation)
        .await
}

/// Install a plugin from a directory on the user's local filesystem.
/// The directory must contain `manifest.json`, `manifest.sig`, and the
/// `entry` HTML file the manifest references. Phase 3 will add P2P
/// install from a gossip-announced CID.
#[tauri::command]
pub async fn plugin_install_from_file(
    state: State<'_, AppState>,
    directory: String,
) -> Result<InstalledPlugin, String> {
    check_rate_limit(&state, "plugin_install_from_file")?;

    // The webview may only name a directory inside the places a person picks
    // files from — the same set the `fs:allow-read-file` capability is scoped
    // to. Without this the path is arbitrary, and although the signature check
    // stops a hostile bundle from *installing*, walking an arbitrary directory
    // is still a small disclosure primitive a compromised frontend should not
    // have. Canonicalise first so `..` and symlinks cannot escape.
    let src = std::fs::canonicalize(&directory)
        .map_err(|e| format!("plugin source directory is not readable: {e}"))?;
    let allowed_roots: Vec<PathBuf> = [
        dirs::download_dir(),
        dirs::document_dir(),
        dirs::desktop_dir(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|d| std::fs::canonicalize(d).ok())
    .collect();
    if !allowed_roots.iter().any(|root| src.starts_with(root)) {
        return Err(
            "plugin bundles can only be installed from Downloads, Documents or Desktop".into(),
        );
    }
    let plugins_dir = state.plugins_dir()?;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.install-from-file",
        move |db| registry::install_from_directory(db, &plugins_dir, &src),
    )
    .await
}

/// A plugin a course requires, plus whether it is already installed on this
/// machine. Powers the enrollment pre-flight dialog: the user sees which
/// plugins a course uses and which will be installed before continuing.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RequiredPlugin {
    /// Manifest id the course's lessons name.
    pub plugin_id: String,
    /// The highest minimum version among those lessons.
    pub min_version: String,
    pub name: String,
    pub icon_path: Option<String>,
    /// `"global"` or `"course"`.
    pub scope: String,
    /// Whether this app can provide it: installed, or a built-in satisfies
    /// `min_version`. When false, enrolling cannot make its activities work.
    pub available: bool,
    pub installed: bool,
    /// Bytes enrolling downloads for this plugin: its screen files and those
    /// of the dependencies it brings, less any file an earlier plugin in the
    /// list already brings or this device already holds. Zero once
    /// installed. The course's download size is the sum.
    pub size_bytes: u64,
}

/// Progress emitted on `plugin-download-progress` while opening an activity
/// downloads its plugin: `done` of `total` bytes.
#[derive(Debug, Clone, serde::Serialize)]
struct PluginDownloadProgress {
    plugin_id: String,
    done: u64,
    total: u64,
}

/// What opening an activity would download, for the activity's download
/// states (`plugin_download_state`).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PluginDownloadState {
    /// The plugin's display name.
    pub name: String,
    /// Bytes still to download before the activity can open; zero when
    /// everything it needs is on this device.
    pub bytes: u64,
    /// The installed version serves an earlier build's screen while this
    /// build's downloads; a graded activity on it runs as practice.
    pub updating: bool,
}

/// Download progress callback: `(downloaded, total)` bytes.
pub(crate) type Progress<'a> = &'a (dyn Fn(u64, u64) + Send + Sync);

/// Marks on a download error the activity shows as its own state: short of
/// space (followed by the extra bytes needed) or no source had the files.
pub const DOWNLOAD_NEED_SPACE: &str = "plugin-download:need-space:";
pub const DOWNLOAD_UNAVAILABLE: &str = "plugin-download:unavailable:";

/// A download failure as a command error, marked for the UI.
pub(crate) fn download_error(error: files::FilesError) -> String {
    match &error {
        files::FilesError::NeedSpace { needed } => format!("{DOWNLOAD_NEED_SPACE}{needed} {error}"),
        files::FilesError::Unavailable { .. } => format!("{DOWNLOAD_UNAVAILABLE} {error}"),
        files::FilesError::Io(_) => error.to_string(),
    }
}

/// Per-plugin progress emitted on the `plugin-install-progress` event while a
/// course's plugins install on enrollment. `step` is one of `installing`,
/// `done`, or `failed`.
#[derive(Debug, Clone, serde::Serialize)]
struct PluginInstallProgress {
    /// The course whose batch this is; two courses can install at once.
    course_id: String,
    plugin_id: String,
    name: String,
    /// 1-based position of this plugin in the install batch.
    index: usize,
    total: usize,
    step: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// The installed version `plugin_ref` resolves to, if its screen is on disk.
/// A released plugin (row kept, screen removed) resolves to nothing, so the
/// next use downloads its screen again.
fn resolve_ready(db: &Database, plugin_ref: &PluginRef) -> Result<Option<InstalledPlugin>, String> {
    Ok(registry::resolve(db, plugin_ref)?.filter(lifecycle::screen_present))
}

/// Release the screens this profile no longer keeps (see
/// [`lifecycle::release_unused`]). Best effort: failures are logged.
pub(crate) fn release_unused_plugins(db: &Database, store: &DeviceStore) {
    match lifecycle::release_unused(db, store, lifecycle::STORE_GRACE) {
        Ok(report) if !report.released.is_empty() || report.deleted_files > 0 => log::info!(
            "plugins: released {:?}; deleted {} stored files",
            report.released,
            report.deleted_files
        ),
        Ok(_) => {}
        Err(e) => log::warn!("plugins: release failed: {e}"),
    }
}

/// The built-in bundles to store so every reference in `wanted` resolves:
/// for each reference no installed version satisfies, the built-in that does,
/// plus the built-ins it depends on that are not installed in any version.
/// Ordered so a dependency always precedes the plugin that needs it (the
/// `BUILTIN_PLUGINS` declaration order is topological). Bundles already
/// stored are left out; a reference the app ships nothing for is skipped.
fn builtin_install_plan(
    db: &Database,
    wanted: &[PluginRef],
) -> Result<Vec<&'static registry::BuiltinBundle<'static>>, String> {
    let mut chosen: HashSet<String> = HashSet::new();
    let mut stack: Vec<&'static registry::BuiltinBundle<'static>> = Vec::new();
    for plugin_ref in wanted {
        if resolve_ready(db, plugin_ref)?.is_some() {
            continue;
        }
        if let Some(bundle) = builtins::find_bundle_for(plugin_ref) {
            stack.push(bundle);
        }
    }
    while let Some(bundle) = stack.pop() {
        if !chosen.insert(verifier::compute_plugin_cid(bundle.manifest_json)) {
            continue;
        }
        let m = manifest::parse_and_validate(bundle.manifest_json)?;
        for dep_id in &m.dependencies {
            if registry::installed_versions(db, dep_id)?
                .iter()
                .any(lifecycle::screen_present)
            {
                continue;
            }
            if let Some(dep) = builtins::find_bundle_by_id(dep_id) {
                stack.push(dep);
            }
        }
    }
    let mut pending: Vec<&'static registry::BuiltinBundle<'static>> = Vec::new();
    for bundle in builtins::BUILTIN_PLUGINS {
        let cid = verifier::compute_plugin_cid(bundle.manifest_json);
        let stored =
            registry::get_installed(db, &cid)?.is_some_and(|p| lifecycle::screen_present(&p));
        if chosen.contains(&cid) && !stored {
            pending.push(bundle);
        }
    }
    sort_bundles_topologically(pending)
}

/// Order bundles so every dependency installs before any bundle that depends
/// on it, breaking ties alphabetically by display name (then plugin id).
fn sort_bundles_topologically(
    bundles: Vec<&'static registry::BuiltinBundle<'static>>,
) -> Result<Vec<&'static registry::BuiltinBundle<'static>>, String> {
    use std::collections::{BTreeMap, HashMap};

    if bundles.len() <= 1 {
        return Ok(bundles);
    }

    struct Node {
        bundle: &'static registry::BuiltinBundle<'static>,
        sort_key: (String, String),
        deps: Vec<String>,
    }

    let mut nodes: HashMap<String, Node> = HashMap::with_capacity(bundles.len());
    for bundle in bundles {
        let m = manifest::parse_and_validate(bundle.manifest_json)?;
        let sort_key = (m.name.to_lowercase(), m.id.clone());
        nodes.insert(
            m.id,
            Node {
                bundle,
                sort_key,
                deps: m.dependencies,
            },
        );
    }

    let mut in_degree: HashMap<String, usize> = HashMap::with_capacity(nodes.len());
    let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
    for (id, node) in &nodes {
        let mut deg = 0usize;
        for dep in &node.deps {
            if nodes.contains_key(dep) && dep != id {
                deg += 1;
                dependents.entry(dep.clone()).or_default().push(id.clone());
            }
        }
        in_degree.insert(id.clone(), deg);
    }

    let mut ready: BTreeMap<(String, String), String> = BTreeMap::new();
    for (id, &deg) in &in_degree {
        if deg == 0 {
            ready.insert(nodes[id].sort_key.clone(), id.clone());
        }
    }

    let mut ordered = Vec::with_capacity(nodes.len());
    while let Some((_, id)) = ready.pop_first() {
        ordered.push(nodes[&id].bundle);
        if let Some(children) = dependents.get(&id) {
            for child in children {
                if let Some(d) = in_degree.get_mut(child) {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        ready.insert(nodes[child].sort_key.clone(), child.clone());
                    }
                }
            }
        }
    }

    // Fallback in the unlikely event of a cycle: append remaining alphabetically.
    if ordered.len() < nodes.len() {
        let placed: HashSet<&str> = ordered.iter().map(|b| b.slug).collect();
        let mut rest: Vec<&Node> = nodes
            .values()
            .filter(|n| !placed.contains(n.bundle.slug))
            .collect();
        rest.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        ordered.extend(rest.into_iter().map(|n| n.bundle));
    }

    Ok(ordered)
}

/// The built-in bundles enrolling in `course_id` stores: what its plugin
/// lessons name (for a network course, as its signed document carries them)
/// and no installed version satisfies, plus their missing dependencies.
pub(crate) fn course_install_plan(
    db: &Database,
    course_id: &str,
) -> Result<Vec<&'static registry::BuiltinBundle<'static>>, String> {
    let required = registry::course_plugin_refs(db, course_id)?;
    builtin_install_plan(db, &required)
}

/// The plugins a course's lessons name, whether each is installed, and what
/// enrolling downloads for it.
fn required_plugins(
    db: &Database,
    course_id: &str,
    store: &DeviceStore,
) -> Result<Vec<RequiredPlugin>, String> {
    let refs = registry::course_plugin_refs(db, course_id)?;
    let install_plan = builtin_install_plan(db, &refs)?;
    let plan_rank: std::collections::HashMap<String, usize> = install_plan
        .iter()
        .enumerate()
        .filter_map(|(idx, b)| {
            manifest::parse_and_validate(b.manifest_json)
                .ok()
                .map(|m| (m.id, idx))
        })
        .collect();

    let mut ordered_refs = refs;
    ordered_refs.sort_by(|a, b| {
        let rank_a = plan_rank.get(&a.plugin_id).copied().unwrap_or(usize::MAX);
        let rank_b = plan_rank.get(&b.plugin_id).copied().unwrap_or(usize::MAX);
        rank_a
            .cmp(&rank_b)
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
    });

    let mut counted: HashSet<&'static str> = HashSet::new();
    let mut out = Vec::with_capacity(ordered_refs.len());
    for plugin_ref in ordered_refs {
        let plan = builtin_install_plan(db, std::slice::from_ref(&plugin_ref))?;
        let size_bytes = download_size(&plan, &mut counted, store);
        out.push(required_plugin(db, plugin_ref, size_bytes)?);
    }
    // Keep pending plugins in exact install-plan order (top-to-bottom), and
    // already-installed plugins sorted alphabetically by display name below.
    out.sort_by(|a, b| {
        let rank_a = if a.installed {
            usize::MAX
        } else {
            plan_rank
                .get(&a.plugin_id)
                .copied()
                .unwrap_or(usize::MAX - 1)
        };
        let rank_b = if b.installed {
            usize::MAX
        } else {
            plan_rank
                .get(&b.plugin_id)
                .copied()
                .unwrap_or(usize::MAX - 1)
        };
        rank_a
            .cmp(&rank_b)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
    });
    Ok(out)
}

/// List the plugins a course requires and whether each is already installed.
/// Called before enrollment so the UI can show a pre-flight dialog.
#[tauri::command]
pub async fn course_required_plugins(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Vec<RequiredPlugin>, String> {
    let store = device_store(&state)?;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.course-required",
        move |db| required_plugins(db, &course_id, &store),
    )
    .await
}

/// One row of the enrolment list.
fn required_plugin(
    db: &Database,
    plugin_ref: PluginRef,
    size_bytes: u64,
) -> Result<RequiredPlugin, String> {
    let installed = resolve_ready(db, &plugin_ref)?;
    let bundle = builtins::find_bundle_for(&plugin_ref);
    let available = installed.is_some() || bundle.is_some();
    // Prefer the installed manifest; fall back to the embedded builtin
    // manifest so not-yet-installed plugins still show a name + icon, also
    // when the lesson needs a newer version than this app ships.
    let manifest = match &installed {
        Some(p) => manifest::parse_and_validate(p.manifest_json.as_bytes()).ok(),
        None => bundle
            .or_else(|| builtins::find_bundle_by_id(&plugin_ref.plugin_id))
            .and_then(|b| manifest::parse_and_validate(b.manifest_json).ok()),
    };
    let (name, icon_path, scope) = match manifest {
        Some(m) => {
            let scope = match m.scope {
                crate::domain::plugin::PluginScope::Global => "global",
                crate::domain::plugin::PluginScope::Course => "course",
            };
            (m.name, m.icon_path, scope.to_string())
        }
        None => {
            // Only the id is known, `did#slug`: name it by the slug.
            let id = plugin_ref.plugin_id.as_str();
            let slug = id.rsplit_once('#').map_or(id, |(_, slug)| slug);
            (slug.to_string(), None, "global".to_string())
        }
    };
    Ok(RequiredPlugin {
        plugin_id: plugin_ref.plugin_id,
        min_version: plugin_ref.min_version,
        name,
        icon_path,
        scope,
        available,
        installed: installed.is_some(),
        size_bytes,
    })
}

/// Install every not-yet-installed builtin plugin a course requires (plus their
/// dependencies), precompiling graders as part of each install. Emits a
/// `plugin-install-progress` event per plugin so the UI can render a live
/// progress bar. Called on enrollment *before* `enroll`; if it returns an error
/// the caller must not enroll.
///
/// Only builtin plugins install here — community (non-builtin) plugins a course
/// might reference are a follow-up (courses today ship only builtins).
#[tauri::command]
pub async fn install_course_plugins(
    app: AppHandle,
    state: State<'_, AppState>,
    course_id: String,
) -> Result<(), String> {
    let plugins_dir = state.plugins_dir()?;

    // Resolve the ordered install plan (not-installed builtins + their deps)
    // under a short DB lock; the bundles are `'static` so we can hold them
    // across the install loop without borrowing the DB.
    let plan: Vec<&'static registry::BuiltinBundle<'static>> = plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.course-install-plan",
        {
            let course_id = course_id.clone();
            move |db| course_install_plan(db, &course_id)
        },
    )
    .await?;

    let total = plan.len();
    if total == 0 {
        return Ok(());
    }

    for (i, bundle) in plan.iter().enumerate() {
        let (plugin_id, name) = manifest::parse_and_validate(bundle.manifest_json)
            .map(|m| (m.id, m.name))
            .unwrap_or_else(|_| (bundle.slug.to_string(), bundle.slug.to_string()));

        let _ = app.emit(
            "plugin-install-progress",
            PluginInstallProgress {
                course_id: course_id.clone(),
                plugin_id: plugin_id.clone(),
                name: name.clone(),
                index: i + 1,
                total,
                step: "installing".to_string(),
                error: None,
            },
        );

        // Compiling the grader is the slow part and runs off the database
        // lock; the lock is held only to write the bundle. One "installing"
        // step covers both.
        let install_plugins_dir = plugins_dir.clone();
        let result = match prepare_off_lock(&state, bundle, &plugins_dir, &|_, _| {}).await {
            Ok(prepared) => {
                plugin_db(
                    &state,
                    DatabaseWorkload::Learner,
                    "plugin.install-course-builtin",
                    move |db| install_prepared(db, &install_plugins_dir, &prepared),
                )
                .await
            }
            Err(e) => Err(e),
        };

        match result {
            Ok(_) => {
                let _ = app.emit(
                    "plugin-install-progress",
                    PluginInstallProgress {
                        course_id: course_id.clone(),
                        plugin_id,
                        name,
                        index: i + 1,
                        total,
                        step: "done".to_string(),
                        error: None,
                    },
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "plugin-install-progress",
                    PluginInstallProgress {
                        course_id: course_id.clone(),
                        plugin_id,
                        name,
                        index: i + 1,
                        total,
                        step: "failed".to_string(),
                        error: Some(e.clone()),
                    },
                );
                return Err(e);
            }
        }
    }

    Ok(())
}

/// A built-in plugin this device can use but has not stored yet. Listed in the
/// course composer so an author can pick it; saving the lesson installs it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AvailablePlugin {
    /// Manifest id; a lesson stores it with `version` as its minimum.
    pub plugin_id: String,
    pub name: String,
    pub version: String,
    /// Bytes the plugin takes up once installed.
    pub size_bytes: u64,
}

/// Bytes downloading `plan`'s screen files takes, each distinct file once:
/// files `store` holds cost nothing, and files already in `counted` are not
/// counted again (the rest are added to it). The manifest and grader are in
/// the binary, so they cost no download.
fn download_size(
    plan: &[&'static registry::BuiltinBundle<'static>],
    counted: &mut HashSet<&'static str>,
    store: &DeviceStore,
) -> u64 {
    plan.iter()
        .filter_map(|bundle| manifest::parse_and_validate(bundle.manifest_json).ok())
        .flat_map(|m| registry::builtin_screen_files(&m))
        .filter(|file| !store.has(file) && counted.insert(file.blake3.as_str()))
        .map(|file| file.size)
        .sum()
}

fn available_plugins(db: &Database, store: &DeviceStore) -> Result<Vec<AvailablePlugin>, String> {
    let mut out = Vec::new();
    for bundle in builtins::BUILTIN_PLUGINS {
        let bundle_ref = builtins::bundle_ref(bundle)?;
        if resolve_ready(db, &bundle_ref)?.is_some() {
            continue;
        }
        let parsed = manifest::parse_and_validate(bundle.manifest_json)?;
        // Count what choosing it would really store: the plugin and any of
        // the plugins it depends on that are not here yet.
        let plan = builtin_install_plan(db, std::slice::from_ref(&bundle_ref))?;
        let size_bytes = download_size(&plan, &mut HashSet::new(), store);
        out.push(AvailablePlugin {
            plugin_id: bundle_ref.plugin_id,
            name: parsed.name,
            version: parsed.version,
            size_bytes,
        });
    }
    Ok(out)
}

/// A built-in bundle whose grader is already compiled, so installing it under
/// the database lock only writes files and rows.
struct PreparedBuiltin {
    bundle: &'static registry::BuiltinBundle<'static>,
    grader: Option<registry::PreparedGrader>,
    /// The device store holding the bundle's screen files.
    store: DeviceStore,
}

/// Compile a bundle's grader, unless `plugins_dir` holds a usable compiled
/// one. Slow (seconds for the larger graders), so it runs only through
/// [`prepare_off_lock`], never inside a `plugin_db` closure.
fn prepare_builtin(
    bundle: &'static registry::BuiltinBundle<'static>,
    store: DeviceStore,
    plugins_dir: &std::path::Path,
) -> PreparedBuiltin {
    let cid = verifier::compute_plugin_cid(bundle.manifest_json);
    PreparedBuiltin {
        bundle,
        grader: bundle
            .grader_wasm
            .map(|wasm| registry::prepare_grader_cached(plugins_dir, &cid, wasm)),
        store,
    }
}

/// This device's plugin file store, shared by every profile.
pub(crate) fn device_store(state: &State<'_, AppState>) -> Result<DeviceStore, String> {
    DeviceStore::open(&state.app_data_dir).map_err(|e| format!("plugin file store: {e}"))
}

/// Make sure the device store holds `bundle`'s screen files, downloading
/// what is missing (own store, peers, then the network profile's origins).
/// Nothing is downloaded for MCQ, whose screen is in the binary.
pub(crate) async fn fetch_screen(
    state: &State<'_, AppState>,
    bundle: &'static registry::BuiltinBundle<'static>,
) -> Result<DeviceStore, String> {
    fetch_screen_with_progress(state, bundle, &|_, _| {}).await
}

/// [`fetch_screen`], reporting the bytes downloaded to `progress`. A
/// failure to download is marked for the UI ([`download_error`]).
async fn fetch_screen_with_progress(
    state: &State<'_, AppState>,
    bundle: &'static registry::BuiltinBundle<'static>,
    progress: Progress<'_>,
) -> Result<DeviceStore, String> {
    let store = device_store(state)?;
    let m = manifest::parse_and_validate(bundle.manifest_json)?;
    let screens = registry::builtin_screen_files(&m);
    let resolver = state.resolver.lock().await.as_ref().cloned();
    let report = files::fetch_files_with_progress(
        &store,
        &screens,
        &files::ResolverSources::new(resolver),
        progress,
    )
    .await
    .map_err(download_error)?;
    if report.fetched > 0 {
        offer_screen(state, &store, screens);
    }
    Ok(store)
}

/// Offer freshly stored screen files to peers (see [`crate::plugins::sharing`])
/// in the background: the activity waiting for them opens without it.
fn offer_screen(
    state: &State<'_, AppState>,
    store: &DeviceStore,
    screens: Vec<&'static crate::plugins::screen_index::ScreenFile>,
) {
    let node = state.content_node.clone();
    let discovery = state.discovery.clone();
    let store = store.clone();
    tauri::async_runtime::spawn(async move {
        crate::plugins::sharing::offer_and_announce(&node, &discovery, &store, &screens).await;
    });
}

/// Fetch the bundle's screen, then [`prepare_builtin`] on the blocking pool,
/// refused once the profile that asked for it is locked or swapped (as
/// `dev_seeds` does).
async fn prepare_off_lock(
    state: &State<'_, AppState>,
    bundle: &'static registry::BuiltinBundle<'static>,
    plugins_dir: &std::path::Path,
    progress: Progress<'_>,
) -> Result<PreparedBuiltin, String> {
    let store = fetch_screen_with_progress(state, bundle, progress).await?;
    let lease = state.profile_lease();
    let plugins_dir = plugins_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        if !lease.is_current() {
            return Err("Profile session is locked or has changed".to_string());
        }
        let prepared = prepare_builtin(bundle, store, &plugins_dir);
        if !lease.is_current() {
            return Err("Profile session is locked or has changed".to_string());
        }
        Ok(prepared)
    })
    .await
    .map_err(|e| format!("Grader preparation failed: {e}"))?
}

/// The bundles to store so `plugin_ref` resolves (it and what it depends
/// on, dependencies first). Empty when an installed version already
/// satisfies it, or for a plugin the app does not ship.
fn missing_builtins(
    db: &Database,
    plugin_ref: &PluginRef,
) -> Result<Vec<&'static registry::BuiltinBundle<'static>>, String> {
    builtin_install_plan(db, std::slice::from_ref(plugin_ref))
}

/// Write a prepared bundle, unless another call stored it meanwhile. Runs
/// under the database lock and compiles nothing.
fn install_prepared(
    db: &Database,
    plugins_dir: &std::path::Path,
    prepared: &PreparedBuiltin,
) -> Result<(), String> {
    let cid = verifier::compute_plugin_cid(prepared.bundle.manifest_json);
    let ready = registry::get_installed(db, &cid)?.is_some_and(|p| lifecycle::screen_present(&p));
    if !ready {
        registry::install_builtin_prepared(
            db,
            plugins_dir,
            &prepared.store,
            prepared.bundle,
            prepared.grader.as_ref(),
        )?;
    }
    Ok(())
}

/// Built-ins whose screen update is downloading, by manifest id.
static SCREEN_UPDATES: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// When the version `plugin_ref` resolves to holds an earlier build's screen,
/// download this build's in the background and swap once every file has
/// verified (`registry::apply_screen_update`). The earlier screen keeps
/// serving meanwhile; a graded activity on it runs as practice.
async fn update_old_screen(
    state: &State<'_, AppState>,
    plugin_ref: &PluginRef,
) -> Result<(), String> {
    let wanted = plugin_ref.clone();
    let old = plugin_db(
        state,
        DatabaseWorkload::Learner,
        "plugin.screen-check",
        move |db| {
            Ok(registry::resolve(db, &wanted)?
                .filter(|p| registry::screen_state(p) == registry::ScreenState::Old))
        },
    )
    .await?;
    let Some(old) = old else { return Ok(()) };
    let Some(bundle) = builtins::find_bundle_by_id(&old.plugin_id) else {
        return Ok(());
    };
    if !SCREEN_UPDATES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(old.plugin_id.clone())
    {
        return Ok(());
    }
    let executor = state.db_executor.clone();
    let lease = state.profile_lease();
    let plugins_dir = state.plugins_dir()?;
    let store = device_store(state)?;
    let resolver = state.resolver.lock().await.as_ref().cloned();
    let node = state.content_node.clone();
    let discovery = state.discovery.clone();
    let plugin_id = old.plugin_id;
    tauri::async_runtime::spawn(async move {
        let outcome = async {
            let m = manifest::parse_and_validate(bundle.manifest_json)?;
            let screens = registry::builtin_screen_files(&m);
            files::fetch_files(&store, &screens, &files::ResolverSources::new(resolver))
                .await
                .map_err(download_error)?;
            crate::plugins::sharing::offer_and_announce(&node, &discovery, &store, &screens).await;
            let dir = plugins_dir.clone();
            let prepared =
                tokio::task::spawn_blocking(move || prepare_builtin(bundle, store, &dir))
                    .await
                    .map_err(|e| format!("grader preparation failed: {e}"))?;
            executor
                .execute(
                    DatabaseWorkload::Background,
                    lease,
                    "plugin.screen-update",
                    move |db| {
                        registry::apply_screen_update(
                            db,
                            &plugins_dir,
                            &prepared.store,
                            prepared.bundle,
                            prepared.grader.as_ref(),
                        )
                    },
                )
                .await
        }
        .await;
        match outcome {
            Ok(true) => log::info!("plugin {plugin_id}: screen updated"),
            Ok(false) => log::info!("plugin {plugin_id}: screen update incomplete"),
            Err(e) => log::warn!("plugin {plugin_id}: screen update failed: {e}"),
        }
        SCREEN_UPDATES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&plugin_id);
    });
    Ok(())
}

/// Install a built-in plugin and anything it depends on, unless it is already
/// here. Returns whether this call stored anything new. A plugin the app does
/// not ship is left alone: the caller reports it as not installed.
///
/// The database lock is held only to read the plan and to write each bundle;
/// graders compile between the two.
pub(crate) async fn ensure_installed(
    state: &State<'_, AppState>,
    plugin_ref: &PluginRef,
) -> Result<bool, String> {
    ensure_installed_with_progress(state, plugin_ref, &|_, _| {}).await
}

/// [`ensure_installed`], reporting `(downloaded, total)` bytes across every
/// bundle it stores to `progress`.
async fn ensure_installed_with_progress(
    state: &State<'_, AppState>,
    plugin_ref: &PluginRef,
    progress: Progress<'_>,
) -> Result<bool, String> {
    let wanted = plugin_ref.clone();
    let store = device_store(state)?;
    let (missing, total) = plugin_db(
        state,
        DatabaseWorkload::Learner,
        "plugin.ensure-plan",
        move |db| {
            let missing = missing_builtins(db, &wanted)?;
            let total = download_size(&missing, &mut HashSet::new(), &store);
            Ok((missing, total))
        },
    )
    .await?;
    let plugins_dir = state.plugins_dir()?;
    // Bytes the bundles before this one downloaded.
    let done = std::sync::atomic::AtomicU64::new(0);
    for &bundle in &missing {
        let base = done.load(std::sync::atomic::Ordering::Relaxed);
        let report = |downloaded: u64, _: u64| {
            done.store(base + downloaded, std::sync::atomic::Ordering::Relaxed);
            progress((base + downloaded).min(total), total);
        };
        let prepared = prepare_off_lock(state, bundle, &plugins_dir, &report).await?;
        let dir = plugins_dir.clone();
        plugin_db(
            state,
            DatabaseWorkload::Learner,
            "plugin.ensure-installed",
            move |db| install_prepared(db, &dir, &prepared),
        )
        .await?;
    }
    update_old_screen(state, plugin_ref).await?;
    Ok(!missing.is_empty())
}

/// Built-in plugins that are not stored on this device yet.
#[tauri::command]
pub async fn plugin_list_available(
    state: State<'_, AppState>,
) -> Result<Vec<AvailablePlugin>, String> {
    let store = device_store(&state)?;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.list-available",
        move |db| available_plugins(db, &store),
    )
    .await
}

/// Store a built-in plugin the first time something needs it: an author
/// saving a lesson with it, or an activity being opened outside enrolment
/// (an author previewing their own course, an instructor opening a review).
/// Plugins take up space only from this point or from enrolment. Nothing is
/// stored when an installed version already satisfies the reference.
///
/// Emits `plugin-download-progress` while the plugin's files download. A
/// download that runs out of space or finds no source fails with a marked
/// error ([`DOWNLOAD_NEED_SPACE`], [`DOWNLOAD_UNAVAILABLE`]).
#[tauri::command]
pub async fn plugin_ensure_installed(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
    min_version: String,
) -> Result<bool, String> {
    let plugin_ref = PluginRef::new(plugin_id, min_version);
    let id = plugin_ref.plugin_id.clone();
    let progress = move |done: u64, total: u64| {
        let _ = app.emit(
            "plugin-download-progress",
            PluginDownloadProgress {
                plugin_id: id.clone(),
                done,
                total,
            },
        );
    };
    ensure_installed_with_progress(&state, &plugin_ref, &progress).await
}

/// What opening an activity with this plugin would download, and whether an
/// update to it is downloading. Read before `plugin_ensure_installed` so the
/// activity can wait for Wi-Fi or show the size it is getting.
#[tauri::command]
pub async fn plugin_download_state(
    state: State<'_, AppState>,
    plugin_id: String,
    min_version: String,
) -> Result<PluginDownloadState, String> {
    let store = device_store(&state)?;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.download-state",
        move |db| download_state(db, &PluginRef::new(plugin_id, min_version), &store),
    )
    .await
}

fn download_state(
    db: &Database,
    plugin_ref: &PluginRef,
    store: &DeviceStore,
) -> Result<PluginDownloadState, String> {
    let missing = missing_builtins(db, plugin_ref)?;
    let bytes = download_size(&missing, &mut HashSet::new(), store);
    let resolved = registry::resolve(db, plugin_ref)?;
    let updating = resolved
        .as_ref()
        .is_some_and(|p| registry::screen_state(p) == registry::ScreenState::Old);
    let name = required_plugin(db, plugin_ref.clone(), bytes)?.name;
    Ok(PluginDownloadState {
        name,
        bytes,
        updating,
    })
}

/// The installed version that serves a lesson's plugin reference (see
/// [`registry::resolve`]), or `None` when no installed version satisfies it.
/// The player mounts the bundle this names.
#[tauri::command]
pub async fn plugin_resolve(
    state: State<'_, AppState>,
    plugin_id: String,
    min_version: String,
) -> Result<Option<InstalledPlugin>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.resolve",
        move |db| resolve_ready(db, &PluginRef::new(plugin_id, min_version)),
    )
    .await
}

/// Uninstall a plugin by CID. Removes the bundle directory and cascades
/// deletion of `plugin_permissions`. Does *not* affect any course elements
/// that reference the plugin — they will simply fail to mount with a
/// "plugin not installed" message until the user re-installs it.
#[tauri::command]
pub async fn plugin_uninstall(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<(), String> {
    let plugins_dir = state.plugins_dir()?;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.uninstall",
        move |db| {
            // Keep the dependency check and removal on the same serialized
            // database owner so another install cannot invalidate the check.
            let dependents = registry::list_dependents(db, &plugin_cid)?;
            if !dependents.is_empty() {
                let names: Vec<String> = dependents.into_iter().map(|p| p.name).collect();
                return Err(format!(
                    "cannot uninstall: still required by {}",
                    names.join(", ")
                ));
            }
            registry::uninstall(db, &plugins_dir, &plugin_cid)
        },
    )
    .await
}

fn save_element_state_in_db(
    db: &Database,
    element_id: &str,
    plugin_id: &str,
    state_json: &str,
) -> Result<(), String> {
    registry::ensure_plugin_id_allowed_in_safe_mode(db, plugin_id)?;
    db.conn()
        .execute(
            "INSERT INTO plugin_element_state (element_id, plugin_id, state_json, updated_at) \
             VALUES (?1, ?2, ?3, datetime('now')) \
             ON CONFLICT(element_id) DO UPDATE SET \
               plugin_id = excluded.plugin_id, \
               state_json = excluded.state_json, \
               updated_at = excluded.updated_at",
            params![element_id, plugin_id, state_json],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Persist a plugin's opaque per-element state (the `alex.persistState` blob —
/// e.g. a code editor's unsubmitted source). Upserts one row per element
/// so the latest write wins; the state is returned to the plugin in its `init`
/// payload by [`plugin_load_element_state`].
#[tauri::command]
pub async fn plugin_save_element_state(
    state: State<'_, AppState>,
    element_id: String,
    plugin_id: String,
    state_json: String,
) -> Result<(), String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.save-element-state",
        move |db| save_element_state_in_db(db, &element_id, &plugin_id, &state_json),
    )
    .await
}

/// Load a plugin's saved per-element state, if any. Returns the opaque
/// `state_json` string the plugin last persisted for this element.
#[tauri::command]
pub async fn plugin_load_element_state(
    state: State<'_, AppState>,
    element_id: String,
) -> Result<Option<String>, String> {
    use rusqlite::OptionalExtension;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.load-element-state",
        move |db| {
            db.conn()
                .query_row(
                    "SELECT state_json FROM plugin_element_state WHERE element_id = ?1",
                    params![element_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())
        },
    )
    .await
}

/// List the plugins that an installed plugin depends on (its resolved
/// dependency bundles).
#[tauri::command]
pub async fn plugin_list_dependencies(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<Vec<InstalledPlugin>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.list-dependencies",
        move |db| registry::list_dependencies(db, &plugin_cid),
    )
    .await
}

/// List every plugin installed on this node, newest first.
#[tauri::command]
pub async fn plugin_list(state: State<'_, AppState>) -> Result<Vec<InstalledPlugin>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.list",
        registry::list_installed,
    )
    .await
}

/// Return the parsed manifest for an installed plugin.
#[tauri::command]
pub async fn plugin_get_manifest(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<PluginManifest, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.get-manifest",
        move |db| registry::get_manifest(db, &plugin_cid),
    )
    .await
}

/// Current values of a plugin's manifest-declared settings, defaults filled
/// in. Host widgets and unknown setting types are left out. The plugin host
/// passes this map to the plugin as `init.settings`.
#[tauri::command]
pub async fn plugin_get_settings(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.get-settings",
        move |db| {
            let manifest = registry::get_manifest(db, &plugin_cid)?;
            Ok(plugin_settings::get_settings(db.conn(), &manifest))
        },
    )
    .await
}

/// Store one plugin setting. Validated against the manifest: unknown keys,
/// host widgets and out-of-spec values are refused. Stored per manifest id,
/// so the value survives plugin upgrades.
#[tauri::command]
pub async fn plugin_set_setting(
    state: State<'_, AppState>,
    plugin_cid: String,
    key: String,
    value: serde_json::Value,
) -> Result<(), String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.set-setting",
        move |db| {
            let manifest = registry::get_manifest(db, &plugin_cid)?;
            plugin_settings::set_setting(db.conn(), &manifest, &key, &value)
        },
    )
    .await
}

/// Restore every setting of a plugin to its default. Returns the resulting
/// values (the defaults).
#[tauri::command]
pub async fn plugin_reset_settings(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.reset-settings",
        move |db| {
            let manifest = registry::get_manifest(db, &plugin_cid)?;
            plugin_settings::reset_settings(db.conn(), &manifest)?;
            Ok(plugin_settings::get_settings(db.conn(), &manifest))
        },
    )
    .await
}

/// Every installed plugin with its renderable settings, for the global
/// Settings search.
#[tauri::command]
pub async fn plugin_settings_index(
    state: State<'_, AppState>,
) -> Result<Vec<plugin_settings::PluginSettingsIndexEntry>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.settings-index",
        plugin_settings::settings_index,
    )
    .await
}

/// Grant a capability to a plugin (by manifest id: the grant follows the
/// plugin across versions). Scope is `"once"`, `"session"`, or `"always"`.
/// Calling twice for the same `(plugin_id, capability)` pair overwrites the
/// previous grant. The frontend is expected to call this *after* presenting
/// a consent prompt to the user.
#[tauri::command]
pub async fn plugin_grant_capability(
    state: State<'_, AppState>,
    plugin_id: String,
    capability: String,
    scope: String,
) -> Result<(), String> {
    let cap = PluginCapability::parse(&capability)
        .ok_or_else(|| format!("unknown capability '{capability}'"))?;

    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.grant-capability",
        move |db| registry::grant_capability(db, &plugin_id, cap, &scope, None),
    )
    .await
}

/// Revoke a previously-granted capability. Safe to call when no grant
/// exists (no-op). Revoking the camera or the microphone also ends what the
/// mounted plugin was granted.
#[tauri::command]
pub async fn plugin_revoke_capability(
    state: State<'_, AppState>,
    plugin_id: String,
    capability: String,
) -> Result<(), String> {
    let cap = PluginCapability::parse(&capability)
        .ok_or_else(|| format!("unknown capability '{capability}'"))?;

    let revoked = plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.revoke-capability",
        move |db| registry::revoke_capability(db, &plugin_id, cap),
    )
    .await;
    if matches!(cap, PluginCapability::Camera | PluginCapability::Microphone) {
        crate::media_grants::revoke();
    }
    revoked
}

/// A capture is granted to a plugin this profile has installed, under the CID
/// of one of its own versions, and not to a community one in safe mode.
fn check_media_grant_allowed(
    db: &Database,
    camera: bool,
    microphone: bool,
    plugin_id: &str,
    plugin_cid: &str,
) -> Result<(), String> {
    if !camera && !microphone {
        return Ok(());
    }
    let installed = registry::installed_versions(db, plugin_id)?;
    if !installed
        .iter()
        .any(|version| version.plugin_cid == plugin_cid)
    {
        return Err("a media grant names an installed version of the plugin it is for".into());
    }
    registry::ensure_plugin_id_allowed_in_safe_mode(db, plugin_id)
}

/// Tell the platform which media captures the user has consented to for the
/// plugin currently mounted, and which plugin that is.
///
/// On macOS and iOS WebKit asks the app whether a frame may capture
/// (`media_delegate`), and the answer cannot reach the Vue consent state on
/// its own, so the host pushes it here whenever the granted set changes. A
/// grant names the plugin's CID: it answers for that plugin's frame and no
/// other. Elsewhere the frame's `allow` attribute, built from the same grants,
/// decides.
///
/// `generation` comes from [`plugin_clear_media_grants`]. A grant is stored
/// only if nothing was cleared since; the answer says whether it was.
#[tauri::command]
pub async fn plugin_set_media_grants(
    state: State<'_, AppState>,
    generation: u64,
    camera: bool,
    microphone: bool,
    plugin_id: String,
    plugin_cid: String,
) -> Result<bool, String> {
    let cid = plugin_cid.clone();
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.set-media-grants",
        move |db| check_media_grant_allowed(db, camera, microphone, &plugin_id, &cid),
    )
    .await?;
    Ok(crate::media_grants::grant(
        generation,
        crate::media_grants::MediaGrant {
            plugin_cid,
            camera,
            microphone,
        },
    ))
}

/// Drop every media grant, so consent given to one plugin cannot be inherited
/// by the next. Returns the generation the next grant is stored under.
#[tauri::command]
pub async fn plugin_clear_media_grants(
    _profile: crate::profile::scope::ProfileLease,
) -> Result<u64, String> {
    Ok(crate::media_grants::revoke())
}

/// Enable or disable an installed plugin. Disabled plugins remain on
/// disk and keep their capability grants, but the player refuses to
/// mount them. Used by Settings → Plugins.
#[tauri::command]
pub async fn plugin_set_enabled(
    state: State<'_, AppState>,
    plugin_cid: String,
    enabled: bool,
) -> Result<(), String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.set-enabled",
        move |db| registry::set_enabled(db, &plugin_cid, enabled),
    )
    .await
}

/// Return the README markdown bundled with a plugin (empty string if
/// none). The Settings page renders this in the docs viewer.
#[tauri::command]
pub async fn plugin_get_docs(
    state: State<'_, AppState>,
    plugin_cid: String,
) -> Result<String, String> {
    let plugins_dir = state.plugins_dir()?;
    registry::read_docs(&plugins_dir, &plugin_cid)
}

/// Read an arbitrary in-bundle asset (icon, README screenshot, …) and
/// return it as a `data:` URL. The main app window's CSP forbids the
/// `plugin://` scheme for `<img>`, so thumbnails and README images are
/// inlined as data URLs instead. Path-traversal is guarded by
/// `registry::resolve_asset`. Returns an empty string if the path is
/// missing.
#[tauri::command]
pub async fn plugin_read_asset_data_url(
    state: State<'_, AppState>,
    plugin_cid: String,
    path: String,
) -> Result<String, String> {
    use base64::Engine as _;

    let plugins_dir = state.plugins_dir()?;
    let resolved = match registry::resolve_asset(&plugins_dir, &plugin_cid, &path) {
        Ok(p) => p,
        Err(_) => return Ok(String::new()),
    };
    const MAX_INLINE_ASSET_BYTES: u64 = 8 * 1024 * 1024;
    let bytes = match registry::read_file_with_limit(&resolved, MAX_INLINE_ASSET_BYTES) {
        Ok(b) => b,
        Err(error) if error.contains("byte limit") => {
            return Err("plugin asset too large to inline (8 MiB cap)".into());
        }
        Err(_) => return Ok(String::new()),
    };
    let mime = mime_for_path(&path);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

fn mime_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".avif") {
        "image/avif"
    } else {
        "application/octet-stream"
    }
}

/// List all current capability grants for a plugin (by manifest id). Used by
/// the Installed Plugins page to show revoke buttons.
#[tauri::command]
pub async fn plugin_list_permissions(
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<Vec<PluginPermissionRecord>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.list-permissions",
        move |db| registry::list_permissions(db, &plugin_id),
    )
    .await
}

/// Run a graded plugin's WASM grader against a learner's submission and
/// persist the reproducibility bundle to `element_submissions`. Phase 2.
///
/// The host loads the plugin's grader (embedded bytes for a built-in, the
/// bundle's `grader.wasm` for a community plugin), hands
/// `(content, submission)` to the deterministic Wasmtime runtime, and
/// returns the resulting `ScoreRecord`. Any verifier — anywhere on the
/// network, any time later — can fetch the persisted CIDs and re-run
/// the grader to confirm the score reproduces.
///
/// `content_json` and `submission_json` are UTF-8 JSON strings. They are
/// stored as bytes (currently in-memory only — Phase 2 of the iroh blob
/// integration adds CID-based persistence; for now we hash for the bundle
/// but don't pin the bytes).
///
/// `learner_did` is taken from the caller — Phase 2 keeps the Ed25519
/// signing of the bundle deferred (the keystore is unlocked in the host
/// already, but signing a verifiable attestation is best added with the
/// VC-issuance code in §10.x). The persisted row carries `signed_attestation
/// = NULL` until that lands.
#[cfg(grader)]
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri command; each arg is a distinct IPC field.
pub async fn plugin_submit_and_grade(
    state: State<'_, AppState>,
    // The lesson's plugin reference; the installed version it resolves to
    // grades, and the credential records that version's exact hashes.
    plugin_id: String,
    min_version: String,
    element_id: String,
    enrollment_id: String,
    content_json: String,
    submission_json: String,
    // Active Sentinel integrity session for this attempt (if any). When set, the
    // issued credential is bound to it, so its assurance reflects how closely the
    // learner was monitored while solving.
    integrity_session_id: Option<String>,
    // Opt-in to publish this submission's evidence unencrypted so a third party
    // can re-derive the score. Off by default: publishing makes the submission
    // world-readable, so it is only ever an explicit choice.
    #[allow(non_snake_case)] publish_evidence: Option<bool>,
) -> Result<GradeOutcome, String> {
    let publish_evidence = publish_evidence.unwrap_or(false);
    check_rate_limit(&state, "plugin_submit_and_grade")?;

    // Derive the learner's DID from the unlocked keystore. The keystore
    // must be open — graded plugin submissions only make sense for an
    // enrolled learner whose vault is unlocked anyway.
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let learner_did_str = issuer.did().0.clone();

    // Resolve the lesson's reference to an installed version in a short
    // DB-lock scope so we don't hold the lock across grader execution.
    let plugin_ref = PluginRef::new(plugin_id, min_version);
    let lesson = element_id.clone();
    let target = plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.grade-resolve",
        move |db| grade_target(db, &plugin_ref, &lesson),
    )
    .await?;
    let GradeTarget {
        plugin_cid,
        manifest,
        manifest_json,
        grader_plugin_cid,
        grader_cid,
        practice,
    } = target;

    // Resolve the bundle directory from the *live* plugins dir rather than the
    // `install_path` recorded in the DB at install time. That column is an
    // absolute path, and the app-data root is not stable: on iOS the data
    // container path changes across reinstalls, so a stored path goes stale and
    // grading dies with "failed to read grader.wasm: No such file or directory"
    // even though the bundle is sitting right there under the current root.
    // Every other consumer (asset serving, docs, uninstall) already derives
    // paths this way; this was the last one that did not.
    let bundle_dir = state.plugins_dir()?.join(&plugin_cid);

    // Built-ins grade from the bytes embedded in the binary; community
    // plugins from their on-disk `grader.wasm`. Either way the bytes are
    // checked against the manifest's grader CID before anything runs.
    let wasm_bytes = registry::load_grader(&bundle_dir, &grader_plugin_cid, &grader_cid)?;
    let cwasm_path = bundle_dir.join(registry::grader_cwasm_filename());

    let issuance_block = issuance_block(
        practice,
        &plugin_cid,
        manifest_json.as_bytes(),
        &grader_cid,
        &wasm_bytes,
    )?;

    // Build the input envelope. Pre-canonicalize via serde_json::Value
    // so the bytes the grader sees match what we hash for content_cid /
    // submission_cid — the verifier needs to feed identical bytes back.
    let content_value: serde_json::Value = serde_json::from_str(&content_json)
        .map_err(|e| format!("content_json is not valid JSON: {e}"))?;
    let submission_value: serde_json::Value = serde_json::from_str(&submission_json)
        .map_err(|e| format!("submission_json is not valid JSON: {e}"))?;
    let envelope = serde_json::json!({
        "version": "1",
        "content": &content_value,
        "submission": &submission_value,
    });
    let envelope_bytes = serde_json::to_vec(&envelope)
        .map_err(|e| format!("failed to encode grade envelope: {e}"))?;

    let content_bytes = serde_json::to_vec(&content_value)
        .map_err(|e| format!("failed to re-encode content: {e}"))?;
    let submission_bytes = serde_json::to_vec(&submission_value)
        .map_err(|e| format!("failed to re-encode submission: {e}"))?;
    let content_cid = blake3::hash(&content_bytes).to_hex().to_string();
    let submission_cid = blake3::hash(&submission_bytes).to_hex().to_string();

    let (record, fuel_consumed) = state.grader_runtime.grade_with_fuel(
        &grader_cid,
        &wasm_bytes,
        Some(cwasm_path.as_path()),
        &envelope_bytes,
        GraderBudgets::default(),
    )?;

    // Durability: pin the exact grader-input bundle to the content store so the
    // deterministic grade can be re-derived later. Soft-fail — a blob-store
    // hiccup must never fail an otherwise-valid grade. `add_bytes` is async, so
    // this runs BEFORE we take the (non-Send) DB lock below. Note: if a content
    // key is set the bytes are AES-encrypted and the returned hash is of the
    // ciphertext (device-local key), so this provides durability + local
    // reproducibility, not public remote re-verification (that arrives with the
    // unencrypted-evidence path in a later phase).
    let bundle_pin = crate::content_store::content::add_bytes(&state.content_node, &envelope_bytes)
        .await
        .map_err(|e| log::warn!("plugin grade: failed to pin submission bundle: {e}"))
        .ok();

    // On explicit opt-in, also pin the content and submission plaintext
    // unencrypted, each addressable at the content_cid / submission_cid
    // recorded below, so a third party can fetch the exact grader inputs and
    // re-derive the score. Soft-fail like the bundle pin.
    let published_pins: Vec<crate::content_store::content::AddResult> = if publish_evidence {
        let mut pins = Vec::new();
        for (label, bytes) in [
            ("content", &content_bytes),
            ("submission", &submission_bytes),
        ] {
            match crate::content_store::content::add_bytes_unencrypted(&state.content_node, bytes)
                .await
            {
                Ok(p) => pins.push(p),
                Err(e) => log::warn!("plugin grade: failed to publish {label} evidence: {e}"),
            }
        }
        pins
    } else {
        Vec::new()
    };

    let persisted_record = record.clone();
    let persisted_manifest_version = manifest.version.clone();
    let persisted_plugin_cid = plugin_cid.clone();
    let persisted_grader_cid = grader_cid.clone();
    let persisted_element_id = element_id.clone();
    let persisted_enrollment_id = enrollment_id.clone();
    let persisted_submission_cid = submission_cid.clone();
    let persisted_content_cid = content_cid.clone();
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.grade-persist",
        move |db| {
            persist_submission(
                db,
                &SubmissionRow {
                    element_id: &persisted_element_id,
                    enrollment_id: &persisted_enrollment_id,
                    submission_cid: &persisted_submission_cid,
                    grader_cid: &persisted_grader_cid,
                    content_cid: &persisted_content_cid,
                    score: persisted_record.score,
                    details: &persisted_record.details,
                    learner_did: &learner_did_str,
                    grader_version: &persisted_manifest_version,
                    plugin_manifest_cid: &persisted_plugin_cid,
                    evidence_published: publish_evidence && !published_pins.is_empty(),
                },
            )?;

            // Promote the bundle blob to a permanent pin so eviction never reclaims a
            // submission's reproducibility bytes.
            if let Some(pin) = &bundle_pin {
                crate::content_store::storage::upsert_pin(
                    db.conn(),
                    &pin.hash,
                    "submission",
                    pin.size,
                    false,
                )?;
            }
            // Published plaintext evidence is likewise permanent — a verifier may
            // fetch it long after the grade.
            for pin in &published_pins {
                crate::content_store::storage::upsert_pin(
                    db.conn(),
                    &pin.hash,
                    "published_evidence",
                    pin.size,
                    false,
                )?;
            }

            // Issue a signed Verifiable Credential for a passing grade — one per skill
            // the element is tagged with (`element_skill_tags`). Self-issued (subject ==
            // learner), same pipeline as the assessment path. Best-effort: a failure to
            // issue must not fail the grade itself, and each skill is independent.
            // Only a trusted grader may mint a credential. An untrusted grade still
            // ran and its score is returned to the learner (practice is fine); it
            // just carries no weight into the credential graph. See `credential_trust`.
            if let Some(reason) = &issuance_block {
                log::info!(
                    "plugin grade: withholding credential for cid={persisted_plugin_cid} — {reason}"
                );
            }

            if issuance_block.is_none() && persisted_record.score >= PLUGIN_PASS_THRESHOLD {
                issue_plugin_credentials(
                    db,
                    &issuer,
                    &persisted_element_id,
                    &PluginGradeEvidence {
                        manifest_cid: &persisted_plugin_cid,
                        grader_cid: &persisted_grader_cid,
                        content_cid: &persisted_content_cid,
                        submission_cid: &persisted_submission_cid,
                        score: persisted_record.score,
                        manifest_version: &persisted_manifest_version,
                    },
                    integrity_session_id.clone(),
                    &crate::clock::now_rfc3339(),
                );
            }
            Ok(())
        },
    )
    .await?;

    // `fuel` is the wasm-instruction count the grader burned. It is metered by
    // Wasmtime at the wasm level, so it is machine- and backend-independent: the
    // same submission must report the same fuel on a desktop JIT and on the iOS
    // Pulley interpreter. Logging it makes a cross-device determinism check a
    // matter of diffing two log lines.
    log::info!(
        "plugin grade: cid={plugin_cid} element={element_id} score={} fuel={fuel_consumed} backend={} ({})",
        record.score,
        if cfg!(target_os = "ios") { "pulley" } else { "native" },
        manifest.name,
    );

    Ok(GradeOutcome { record, practice })
}

/// Fallback stub for [`plugin_submit_and_grade`] on any target where the
/// `grader` cfg is unset. The wasmtime grader now runs on every platform —
/// desktop and Android via the Cranelift JIT, iOS via the Pulley interpreter —
/// so `grader` is currently set everywhere and this arm is not compiled on any
/// shipping target. It is kept only so a future target that cannot run Pulley
/// still returns a stable, catchable `GraderUnavailable` marker (which the
/// editor plugin UIs match on for a clean message) rather than failing as an
/// unknown command.
#[cfg(not(grader))]
#[tauri::command]
pub async fn plugin_submit_and_grade(
    _profile: crate::profile::scope::ProfileLease,
) -> Result<serde_json::Value, String> {
    Err(
        "GraderUnavailable: graded submission runs on the desktop app; \
         this device can run tests but not submit for a grade"
            .to_string(),
    )
}

/// A grade, and why it issued no credential when it ran as practice.
#[derive(Debug, Clone, serde::Serialize)]
pub struct GradeOutcome {
    #[serde(flatten)]
    pub record: ScoreRecord,
    /// [`PRACTICE_LESSON`] or [`PRACTICE_SCREEN_UPDATING`].
    pub practice: Option<&'static str>,
}

/// [`GradeOutcome::practice`] for an activity on an earlier build's screen.
pub const PRACTICE_SCREEN_UPDATING: &str = "screen_updating";

/// [`GradeOutcome::practice`] for a lesson published with its answers.
pub const PRACTICE_LESSON: &str = "lesson";

/// What grades a lesson's submission: the installed version it resolves to,
/// and the grader this build embeds for it.
#[derive(Debug)]
struct GradeTarget {
    /// The installed version serving the lesson; the credential records it.
    plugin_cid: String,
    manifest: crate::domain::plugin::PluginManifest,
    manifest_json: String,
    /// Whose grader runs: the installed version, or for a built-in installed
    /// under an earlier build's manifest, this build's version of it (built-in
    /// graders live in the binary, so only this build's are present).
    grader_plugin_cid: String,
    grader_cid: String,
    /// Why this grade is practice only, if it is.
    practice: Option<&'static str>,
}

#[cfg(grader)]
fn grade_target(
    db: &Database,
    plugin_ref: &PluginRef,
    element_id: &str,
) -> Result<GradeTarget, String> {
    let installed = registry::resolve(db, plugin_ref)?.ok_or_else(|| {
        format!(
            "plugin not installed: {} {}",
            plugin_ref.plugin_id, plugin_ref.min_version
        )
    })?;
    registry::ensure_plugin_allowed_in_safe_mode(db, &installed)?;
    let manifest = manifest::parse_and_validate(installed.manifest_json.as_bytes())?;
    let practice_lesson = db
        .conn()
        .query_row(
            "SELECT practice FROM course_elements WHERE id = ?1",
            [element_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    let practice = if practice_lesson {
        Some(PRACTICE_LESSON)
    } else if registry::screen_state(&installed) == registry::ScreenState::Old {
        Some(PRACTICE_SCREEN_UPDATING)
    } else {
        None
    };
    let current = (installed.source == registry::SOURCE_BUILTIN)
        .then(|| builtins::find_bundle_by_id(&installed.plugin_id))
        .flatten()
        .map(|bundle| -> Result<_, String> {
            Ok((
                verifier::compute_plugin_cid(bundle.manifest_json),
                manifest::parse_and_validate(bundle.manifest_json)?,
            ))
        })
        .transpose()?;
    let (grader_plugin_cid, grader_manifest) = match current {
        Some((cid, current)) if cid != installed.plugin_cid => (cid, current),
        _ => (installed.plugin_cid.clone(), manifest.clone()),
    };
    let grader_cid = grader_manifest
        .grader
        .as_ref()
        .ok_or_else(|| {
            "plugin manifest has no grader (Phase 2 graded path requires one)".to_string()
        })?
        .cid
        .clone();
    Ok(GradeTarget {
        plugin_cid: installed.plugin_cid,
        manifest,
        manifest_json: installed.manifest_json,
        grader_plugin_cid,
        grader_cid,
        practice,
    })
}

/// Why a grade may not issue a credential, if it may not: a practice lesson,
/// an earlier screen, or a grader the app does not bundle ([`credential_trust`]).
#[cfg(grader)]
fn issuance_block(
    practice: Option<&str>,
    plugin_cid: &str,
    plugin_manifest_bytes: &[u8],
    grader_cid: &str,
    grader_bytes: &[u8],
) -> Result<Option<String>, String> {
    if let Some(reason) = practice {
        return Ok(Some(
            if reason == PRACTICE_LESSON {
                "the lesson is practice only: its answers are published with it"
            } else {
                "the activity ran on an earlier version of the plugin screen; practice only until the update arrives"
            }
            .to_string(),
        ));
    }
    credential_trust(plugin_cid, plugin_manifest_bytes, grader_cid, grader_bytes)
}

/// Minimum grade fraction (0.0–1.0) that earns a skill credential from a graded
/// plugin. A single submission is coarse evidence, so the bar is a strong-but-
/// not-perfect pass; the aggregation layer weighs it by provenance afterward.
const PLUGIN_PASS_THRESHOLD: f64 = 0.7;

/// Whether a passing grade from this grader may mint a credential.
///
/// The MCQ assessment path refuses to even start on an unratified bank; the
/// plugin path had no equivalent gate, so any installed plugin — including a
/// downloaded third-party one whose grader returns 1.0 unconditionally —
/// could mint self-issued `AssessmentCredential`s. That is the governance
/// hole this closes.
///
/// A grader is trusted for issuance only when its plugin manifest and grader
/// bytes exactly match one of the bundles embedded in the signed app.
///
/// Grading itself is never blocked — running an unattested grader is
/// harmless (sandboxed, deterministic) and useful for practice. Only
/// credential *issuance* is gated, which is the thing that carries weight
/// into the credential graph.
///
/// Returns `Ok(None)` when trusted, or `Ok(Some(reason))` explaining the
/// refusal for the log and, later, the UI.
fn credential_trust(
    plugin_cid: &str,
    plugin_manifest_bytes: &[u8],
    grader_cid: &str,
    grader_bytes: &[u8],
) -> Result<Option<String>, String> {
    let Some(bundle) = crate::plugins::builtins::find_bundle_by_cid(plugin_cid) else {
        return Ok(Some(
            "only exact graders bundled with this app may issue credentials".to_string(),
        ));
    };
    if bundle.manifest_json != plugin_manifest_bytes {
        return Ok(Some(
            "the installed manifest does not exactly match the bundled manifest".to_string(),
        ));
    }
    let bundled_manifest = manifest::parse_and_validate(bundle.manifest_json)?;
    let Some(bundled_grader) = bundled_manifest.grader else {
        return Ok(Some(
            "the bundled plugin has no credential grader".to_string(),
        ));
    };
    if bundled_grader.cid != grader_cid {
        return Ok(Some(format!(
            "the bundled plugin requires grader {} but this grade used {grader_cid}",
            bundled_grader.cid
        )));
    }
    let Some(bundled_bytes) = bundle.grader_wasm else {
        return Ok(Some(
            "the bundled plugin's grader bytes are unavailable".to_string(),
        ));
    };
    if bundled_bytes != grader_bytes {
        return Ok(Some(
            "the executed grader bytes do not exactly match the bundled grader".to_string(),
        ));
    }
    let bundled_cid = blake3::hash(bundled_bytes).to_hex().to_string();
    if bundled_cid != grader_cid {
        return Ok(Some(format!(
            "the embedded grader bytes identify as {bundled_cid}, not {grader_cid}"
        )));
    }

    Ok(None)
}

/// The exact bundle and inputs behind one plugin grade.
struct PluginGradeEvidence<'a> {
    /// BLAKE3 of the manifest of the installed version that graded.
    manifest_cid: &'a str,
    grader_cid: &'a str,
    content_cid: &'a str,
    submission_cid: &'a str,
    score: f64,
    manifest_version: &'a str,
}

/// What a plugin credential's evidence carries: the submission, the
/// reproducibility triple (`grade:<grader>:<content>:<submission>`, the same
/// shape as assessment credentials) and the manifest hash of the exact
/// plugin version that graded (`plugin_manifest:<cid>`). The lesson named
/// the plugin by id and minimum version; the credential names the bytes.
fn plugin_credential_evidence(e: &PluginGradeEvidence<'_>) -> Vec<String> {
    vec![
        e.submission_cid.to_string(),
        format!(
            "grade:{}:{}:{}",
            e.grader_cid, e.content_cid, e.submission_cid
        ),
        format!("plugin_manifest:{}", e.manifest_cid),
    ]
}

/// Issue a signed Verifiable Credential for a passing grade — one per skill
/// the element is tagged with (`element_skill_tags`). Self-issued (subject ==
/// learner), same pipeline as the assessment path. Best-effort: a failure to
/// issue must not fail the grade itself, and each skill is independent.
fn issue_plugin_credentials(
    db: &Database,
    issuer: &Issuer,
    element_id: &str,
    grade: &PluginGradeEvidence<'_>,
    integrity_session_id: Option<String>,
    now: &str,
) -> Vec<crate::domain::vc::VerifiableCredential> {
    let evidence = plugin_credential_evidence(grade);
    let mut issued = Vec::new();
    for skill_id in element_skill_ids(db, element_id).unwrap_or_default() {
        let claim = crate::domain::vc::SkillClaim {
            skill_id: skill_id.clone(),
            level: crate::aggregation::level::map_level(grade.score),
            score: grade.score,
            evidence_refs: evidence.clone(),
            rubric_version: Some(grade.manifest_version.to_string()),
            assessment_method: Some("plugin_grader".to_string()),
            provenance: None,
        };
        let req = crate::credentials::IssueCredentialRequest {
            credential_type: crate::domain::vc::CredentialType::AssessmentCredential,
            subject: issuer.did().clone(),
            claim: crate::domain::vc::Claim::Skill(claim),
            evidence_refs: evidence.clone(),
            expiration_date: None,
            supersedes: None,
            integrity_session_id: integrity_session_id.clone(),
            integrity_policy: None,
        };
        match crate::credentials::issue(db.conn(), issuer, &req, now) {
            Ok(vc) => {
                log::info!(
                    "plugin grade: issued credential {:?} for skill {skill_id}",
                    vc.id
                );
                issued.push(vc);
            }
            Err(e) => log::warn!("plugin grade: credential issuance failed for {skill_id}: {e}"),
        }
    }
    issued
}

/// Skills a graded element is tagged with (`element_skill_tags`), highest weight
/// first. Drives which skill(s) a passing grade credentials.
fn element_skill_ids(db: &Database, element_id: &str) -> Result<Vec<String>, String> {
    let conn = db.conn();
    let mut stmt = conn
        .prepare(
            "SELECT skill_id FROM element_skill_tags WHERE element_id = ?1 \
             ORDER BY weight DESC, skill_id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![element_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Bundle of fields the host writes to `element_submissions` per grade.
/// Bundled into a struct so the helper has one parameter (clippy
/// complains about the original 9-arg form, and this makes the caller
/// site readable too).
struct SubmissionRow<'a> {
    element_id: &'a str,
    enrollment_id: &'a str,
    submission_cid: &'a str,
    grader_cid: &'a str,
    content_cid: &'a str,
    score: f64,
    details: &'a serde_json::Value,
    learner_did: &'a str,
    grader_version: &'a str,
    /// Manifest hash of the exact plugin version that graded.
    plugin_manifest_cid: &'a str,
    /// Whether the learner opted to publish this submission's evidence
    /// unencrypted for third-party re-derivation.
    evidence_published: bool,
}

fn persist_submission(db: &Database, row: &SubmissionRow<'_>) -> Result<(), String> {
    let id = entity_id(&[
        row.element_id,
        row.enrollment_id,
        row.submission_cid,
        row.grader_cid,
        row.content_cid,
    ]);
    let details_json = serde_json::to_string(row.details)
        .map_err(|e| format!("failed to serialize score details: {e}"))?;
    db.conn()
        .execute(
            "INSERT INTO element_submissions \
             (id, element_id, enrollment_id, submission_cid, grader_cid, content_cid, \
              score, score_details_json, learner_did, grader_version, evidence_published, \
              plugin_manifest_cid) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                row.element_id,
                row.enrollment_id,
                row.submission_cid,
                row.grader_cid,
                row.content_cid,
                row.score,
                details_json,
                row.learner_did,
                row.grader_version,
                row.evidence_published as i64,
                row.plugin_manifest_cid,
            ],
        )
        .map_err(|e| format!("failed to record element submission: {e}"))?;
    Ok(())
}

fn check_rate_limit(state: &State<'_, AppState>, command: &str) -> Result<(), String> {
    let mut limiter = state
        .ipc_limiter
        .lock()
        .map_err(|_| "rate limiter poisoned".to_string())?;
    limiter.check(command)
}

// ---- IRL Review inbox -----------------------------------------------------

async fn enrolled_activity(
    state: &State<'_, AppState>,
    enrollment: &str,
    element: &str,
) -> Result<irl_attempts::Activity, String> {
    let enrollment_id = enrollment.to_string();
    let element_id = element.to_string();
    let mut activity = plugin_db(
        state,
        DatabaseWorkload::Learner,
        "irl.activity",
        move |db| {
            irl_attempts::activity(db, &enrollment_id, &element_id).map_err(|e| e.to_string())
        },
    )
    .await?;
    if let Some(cid) = &activity.release {
        let document =
            crate::content_store::course::resolve_course_document(&state.content_node, cid)
                .await
                .map_err(|e| e.to_string())?;
        activity
            .bind_document(&document, element)
            .map_err(|e| e.to_string())?;
    }
    Ok(activity)
}

#[tauri::command]
pub async fn irl_enrolled_config_cid(
    state: State<'_, AppState>,
    enrollment_id: String,
    element_id: String,
) -> Result<Option<String>, String> {
    Ok(enrolled_activity(&state, &enrollment_id, &element_id)
        .await?
        .config_cid)
}

#[tauri::command]
pub async fn irl_start_attempt(
    state: State<'_, AppState>,
    enrollment_id: String,
    element_id: String,
    number: u32,
    published_config: Option<String>,
    plugin_cid: String,
) -> Result<Attempt, String> {
    let activity = enrolled_activity(&state, &enrollment_id, &element_id).await?;
    plugin_db(&state, DatabaseWorkload::Learner, "irl.start", move |db| {
        irl_attempts::start(
            db,
            &profile_did(db)?,
            &enrollment_id,
            &element_id,
            number,
            &activity,
            published_config.as_deref(),
            &plugin_cid,
            chrono::Utc::now(),
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn irl_attempt_history(
    state: State<'_, AppState>,
    enrollment_id: String,
    element_id: String,
) -> Result<Vec<Attempt>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "irl.history",
        move |db| {
            irl_attempts::history(db, &profile_did(db)?, &enrollment_id, &element_id)
                .map_err(|e| e.to_string())
        },
    )
    .await
}

#[tauri::command]
pub async fn irl_save_evidence(
    state: State<'_, AppState>,
    attempt_id: String,
    revision: u32,
    evidence: Evidence,
    confirm_late: bool,
) -> Result<SaveResult, String> {
    plugin_db(&state, DatabaseWorkload::Learner, "irl.save", move |db| {
        irl_attempts::save(
            db,
            &profile_did(db)?,
            &attempt_id,
            revision,
            &evidence,
            confirm_late,
            chrono::Utc::now(),
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn irl_request_replacement(
    state: State<'_, AppState>,
    attempt_id: String,
) -> Result<Attempt, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "irl.request-replacement",
        move |db| {
            irl_attempts::request_replacement(
                db,
                &profile_did(db)?,
                &attempt_id,
                chrono::Utc::now(),
            )
            .map_err(|e| e.to_string())
        },
    )
    .await
}

#[tauri::command]
pub async fn irl_read_attachment(
    state: State<'_, AppState>,
    attempt_id: String,
    revision: u32,
    position: u32,
) -> Result<String, String> {
    use base64::Engine;
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "irl.attachment",
        move |db| {
            irl_attempts::attachment(
                db.conn(),
                &profile_did(db)?,
                &attempt_id,
                revision,
                position,
            )
            .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
            .map_err(|e| e.to_string())
        },
    )
    .await
}

#[tauri::command]
pub async fn irl_staff_review(
    state: State<'_, AppState>,
    course_id: String,
    attempt_id: String,
    action: review::StaffAction,
) -> Result<review::Review, String> {
    if let Some(owner) = super::private_reviews::owner(&state, &course_id).await? {
        return super::private_reviews::act(&state, &owner, course_id, attempt_id, action).await;
    }
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "irl.staff-review",
        move |db| {
            review::act(db, &profile_did(db)?, &course_id, &attempt_id, action)
                .map_err(|e| e.to_string())
        },
    )
    .await
}

#[tauri::command]
pub async fn irl_review_attachment(
    state: State<'_, AppState>,
    course_id: String,
    attempt_id: String,
    revision: u32,
    position: u32,
) -> Result<String, String> {
    use base64::Engine;
    if let Some(owner) = super::private_reviews::owner(&state, &course_id).await? {
        return super::private_reviews::attachment(
            &state, &owner, course_id, attempt_id, revision, position,
        )
        .await;
    }
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "irl.staff-attachment",
        move |db| {
            review::read_attachment(
                db,
                &profile_did(db)?,
                &course_id,
                &attempt_id,
                revision,
                position,
            )
            .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
            .map_err(|e| e.to_string())
        },
    )
    .await
}

#[tauri::command]
pub async fn irl_review_decide(
    state: State<'_, AppState>,
    course_id: String,
    attempt_id: String,
    request: review::Decision,
) -> Result<review::DecisionReceipt, String> {
    if let Some(owner) = super::private_reviews::owner(&state, &course_id).await? {
        return super::private_reviews::decide(&state, &owner, course_id, attempt_id, request)
            .await;
    }
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "irl.review-decide",
        move |db| {
            review::decide(
                db,
                &profile_did(db)?,
                &course_id,
                &attempt_id,
                &request,
                chrono::Utc::now(),
            )
            .map_err(|e| e.to_string())
        },
    )
    .await
}

/// Submit a learner's work to the IRL Review local instructor inbox.
/// `submission_json` is the opaque plugin-defined payload (files +
/// comment); `skills_json` is the JSON array of self-declared skill tags.
/// Returns the new submission id.
#[tauri::command]
pub async fn irl_submit_for_review(
    state: State<'_, AppState>,
    plugin_id: String,
    element_id: Option<String>,
    enrollment_id: Option<String>,
    submission_json: String,
    skills_json: String,
    context: Option<irl_review::SubmissionContext>,
) -> Result<String, String> {
    check_rate_limit(&state, "irl_submit_for_review")?;

    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.irl-submit",
        move |db| {
            registry::ensure_plugin_id_allowed_in_safe_mode(db, &plugin_id)?;
            let learner_did = profile_did(db)?;
            let course_id =
                resolve_submission_course_id(db, enrollment_id.as_deref(), element_id.as_deref())?;

            irl_review::submit(
                db,
                &plugin_id,
                element_id.as_deref(),
                enrollment_id.as_deref(),
                course_id.as_deref(),
                &learner_did,
                &submission_json,
                &skills_json,
                context.as_ref(),
            )
        },
    )
    .await
}

fn resolve_submission_course_id(
    db: &Database,
    enrollment_id: Option<&str>,
    element_id: Option<&str>,
) -> Result<Option<String>, String> {
    let enrollment: Option<String> = db
        .conn()
        .query_row(
            "SELECT course_id FROM enrollments WHERE id = ?1",
            [enrollment_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let element: Option<String> = db.conn().query_row(
        "SELECT ch.course_id FROM course_elements el JOIN course_chapters ch ON el.chapter_id = ch.id
         WHERE el.id = ?1", [element_id], |r| r.get(0)
    ).optional().map_err(|e| e.to_string())?;
    if enrollment_id.is_some() && element_id.is_some() && enrollment != element {
        return Err("submission element and enrollment must belong to the same course".into());
    }
    Ok(enrollment.or(element))
}

/// List the caller's own IRL Review submissions, newest first. Optionally
/// filtered to a single plugin (manifest id).
#[tauri::command]
pub async fn irl_list_my_submissions(
    state: State<'_, AppState>,
    plugin_id: Option<String>,
) -> Result<Vec<IrlSubmission>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.irl-list-mine",
        move |db| my_submissions(db, plugin_id.as_deref()),
    )
    .await
}

/// The profile's DID, read from its identity: the review inbox records and
/// lists whose work is whose, and signs nothing, so it needs no keys.
pub(super) fn profile_did(db: &Database) -> Result<String, String> {
    crate::commands::identity::local_did(db.conn())
        .ok_or_else(|| "this profile has no identity yet".to_string())
}

/// The profile holder's own review submissions, newest first.
fn my_submissions(db: &Database, plugin_id: Option<&str>) -> Result<Vec<IrlSubmission>, String> {
    irl_review::list_for_learner(db, &profile_did(db)?, plugin_id)
}

/// List IRL Review submissions awaiting an instructor review. Optional
/// filter by plugin (manifest id). Used by the instructor inbox UI.
#[tauri::command]
pub async fn irl_list_pending(
    state: State<'_, AppState>,
    course_id: Option<String>,
    plugin_id: Option<String>,
) -> Result<Vec<ReviewQueueItem>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "plugin.irl-list-pending",
        move |db| irl_list_pending_impl(db, course_id.as_deref(), plugin_id.as_deref()),
    )
    .await
}

fn irl_list_pending_impl(
    db: &Database,
    course_id: Option<&str>,
    plugin_id: Option<&str>,
) -> Result<Vec<ReviewQueueItem>, String> {
    irl_review::course_queue(db.conn(), &profile_did(db)?, course_id, plugin_id)
        .map_err(|e| e.to_string())
}

/// Fetch a single submission by id (for instructors to open the review
/// form, or learners to view their feedback).
#[tauri::command]
pub async fn irl_get_submission(
    state: State<'_, AppState>,
    submission_id: String,
    claim_if_unassigned: Option<bool>,
) -> Result<Option<IrlSubmission>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.irl-get",
        move |db| irl_get_submission_impl(db, &submission_id, claim_if_unassigned.unwrap_or(false)),
    )
    .await
}

fn irl_get_submission_impl(
    db: &Database,
    submission_id: &str,
    claim_if_unassigned: bool,
) -> Result<Option<IrlSubmission>, String> {
    irl_review::read_submission(db, &profile_did(db)?, submission_id, claim_if_unassigned)
}

#[tauri::command]
pub async fn irl_reassign_submission(
    state: State<'_, AppState>,
    submission_id: String,
    reviewer_did: String,
) -> Result<(), String> {
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "irl.reassign-submission",
        move |db| {
            irl_review::reassign_submission(db, &profile_did(db)?, &submission_id, &reviewer_did)
        },
    )
    .await
}

/// Post a review on a pending submission. Score is 0..=1; feedback is
/// freeform; `skill_ratings_json` maps each declared skill to its rating.
#[tauri::command]
pub async fn irl_post_review(
    state: State<'_, AppState>,
    submission_id: String,
    score: f64,
    feedback: String,
    skill_ratings_json: String,
) -> Result<(), String> {
    check_rate_limit(&state, "irl_post_review")?;
    let store = device_store(&state)?;

    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "plugin.irl-post-review",
        move |db| {
            irl_post_review_impl(db, &submission_id, score, &feedback, &skill_ratings_json)?;
            // A plugin installed only for this review goes again.
            release_unused_plugins(db, &store);
            Ok(())
        },
    )
    .await
}

fn irl_post_review_impl(
    db: &Database,
    submission_id: &str,
    score: f64,
    feedback: &str,
    skill_ratings_json: &str,
) -> Result<(), String> {
    irl_review::release_grade(
        db,
        &profile_did(db)?,
        submission_id,
        score,
        feedback,
        skill_ratings_json,
    )
}

/// Author-facing capability summary for a plugin in the composer picker
/// (expected evidence, evaluator kind, platform matrix, mobile support,
/// and credential eligibility).
#[tauri::command]
pub async fn plugin_capability_summary(
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<crate::domain::irl_review_config::PluginCapabilitySummary, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "plugin.capability-summary",
        move |db| crate::plugins::capabilities::capability_summary(db, &plugin_id),
    )
    .await
}

/// Return the current dual-preview verification receipt for an IRL Review
/// activity's configuration JSON. Any change to assessment-significant fields
/// produces a new `config_hash` with `verified == false`.
#[tauri::command]
pub async fn irl_get_preview_receipt(
    state: State<'_, AppState>,
    element_id: String,
    config_json: String,
) -> Result<crate::domain::irl_review_config::PreviewReceipt, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "plugin.irl-preview-get",
        move |db| irl_review::get_preview_receipt(db, &element_id, &config_json),
    )
    .await
}

/// Record completion of either the isolated `"learner"` or `"reviewer"` preview
/// step for an IRL Review activity configuration. Touches only
/// `plugin_irl_preview_receipts` and creates zero enrollments, submissions, grades,
/// or credentials.
#[tauri::command]
pub async fn irl_record_preview_step(
    state: State<'_, AppState>,
    element_id: String,
    config_json: String,
    role: String,
) -> Result<crate::domain::irl_review_config::PreviewReceipt, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Instructor,
        "plugin.irl-preview-record",
        move |db| irl_review::record_preview_step(db, &element_id, &config_json, &role),
    )
    .await
}

// ---- P2P discovery --------------------------------------------------------

/// List every plugin known to this node — built-ins + locally-installed +
/// any plugins seen on the `/alexandria/plugins/1.0` gossip topic. The
/// browse UI reads from this.
#[tauri::command]
pub async fn plugin_browse_catalog(
    state: State<'_, AppState>,
) -> Result<Vec<PluginCatalogEntry>, String> {
    plugin_db(
        &state,
        DatabaseWorkload::Learner,
        "plugin.browse-catalog",
        catalog::list_catalog,
    )
    .await
}

#[cfg(test)]
pub(crate) mod install_on_use_tests {
    use super::*;

    fn fresh() -> (Database, tempfile::TempDir) {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        (db, tempfile::tempdir().unwrap())
    }

    fn bundle(slug: &str) -> &'static registry::BuiltinBundle<'static> {
        builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == slug)
            .unwrap()
    }

    fn cid(slug: &str) -> String {
        verifier::compute_plugin_cid(bundle(slug).manifest_json)
    }

    /// The reference a lesson authored against this built-in stores.
    pub(crate) fn plugin_ref(slug: &str) -> PluginRef {
        builtins::bundle_ref(bundle(slug)).unwrap()
    }

    /// `ensure_installed` without the executor: plan, compile, write.
    pub(crate) fn install_now(
        db: &Database,
        dir: &std::path::Path,
        plugin_ref: &PluginRef,
    ) -> Result<bool, String> {
        let missing = missing_builtins(db, plugin_ref)?;
        for &bundle in &missing {
            let store = crate::plugins::files::test_store().clone();
            install_prepared(db, dir, &prepare_builtin(bundle, store, dir))?;
        }
        Ok(!missing.is_empty())
    }

    /// Compiling a grader takes seconds. Done inside a `plugin_db` closure it
    /// holds the database executor that long, so every install command
    /// compiles first (`prepare_off_lock`) and only writes under the lock.
    #[test]
    fn installing_never_compiles_a_grader_under_the_database_lock() {
        let source = include_str!("plugins.rs");
        let commands = source.split("#[cfg(test)]").next().unwrap();
        // `install_builtin` compiles the grader itself; only the prepared
        // variant, handed an already compiled grader, may run under the lock.
        assert!(!commands.contains("registry::install_builtin("));
        // The one prepared install takes a `PreparedBuiltin`, whose grader
        // was compiled before the lock was taken.
        assert_eq!(commands.matches("install_builtin_prepared(").count(), 1);
    }

    #[test]
    fn a_plugin_takes_up_space_only_once_it_is_used() {
        let (db, dir) = fresh();
        builtins::install_all(&db, dir.path(), crate::plugins::files::test_store());
        let empty_dir = tempfile::TempDir::new().unwrap();
        let empty = DeviceStore::open(empty_dir.path()).unwrap();
        let waiting = available_plugins(&db, &empty).unwrap();
        assert_eq!(waiting.len(), builtins::BUILTIN_PLUGINS.len() - 1);
        assert!(waiting.iter().all(|p| p.size_bytes > 0));
        // A collection costs what it brings with it, not just its own page.
        let size = |slug: &str| {
            let wanted = plugin_ref(slug).plugin_id;
            waiting
                .iter()
                .find(|p| p.plugin_id == wanted)
                .unwrap()
                .size_bytes
        };
        for language in [
            "editor-javascript",
            "editor-typescript",
            "editor-cpp",
            "editor-python",
        ] {
            assert!(size("editors") > size(language));
        }

        let irl = cid("irl-review");
        let irl_ref = plugin_ref("irl-review");
        assert!(!dir.path().join(&irl).exists());
        assert!(install_now(&db, dir.path(), &irl_ref).unwrap());
        assert!(dir.path().join(&irl).join("ui/index.html").exists());
        // Asking again stores nothing new.
        assert!(!install_now(&db, dir.path(), &irl_ref).unwrap());
        assert!(available_plugins(&db, &empty)
            .unwrap()
            .iter()
            .all(|p| p.plugin_id != irl_ref.plugin_id));
        // Nothing else arrived with it.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn using_a_collection_brings_what_it_depends_on() {
        let (db, dir) = fresh();
        assert!(install_now(&db, dir.path(), &plugin_ref("editors")).unwrap());
        for slug in [
            "editor-javascript",
            "editor-typescript",
            "editor-cpp",
            "editor-python",
        ] {
            assert!(registry::get_installed(&db, &cid(slug)).unwrap().is_some());
        }
    }

    /// Chart Maker installed for a profile that has since left its last course:
    /// the row and compiled grader stay, the screen is gone. Returns the
    /// profile, the device store (holding the screen again) and the cache path.
    #[cfg(grader)]
    fn released_chart_maker() -> (
        Database,
        tempfile::TempDir,
        tempfile::TempDir,
        DeviceStore,
        std::path::PathBuf,
    ) {
        let (db, dir) = fresh();
        let root = tempfile::tempdir().unwrap();
        let store = DeviceStore::open(root.path()).unwrap();
        let m = manifest::parse_and_validate(bundle("chart-maker").manifest_json).unwrap();
        let screens = registry::builtin_screen_files(&m);
        store.fill_from_source(&screens);
        reinstall(&db, dir.path(), &store);
        let report = lifecycle::release_unused(&db, &store, std::time::Duration::ZERO).unwrap();
        assert_eq!(report.released, [m.id]);
        store.fill_from_source(&screens);
        let cache = dir
            .path()
            .join(cid("chart-maker"))
            .join(registry::grader_cwasm_filename());
        assert!(cache.is_file(), "the compiled grader outlives the screen");
        (db, dir, root, store, cache)
    }

    #[cfg(grader)]
    fn reinstall(db: &Database, dir: &std::path::Path, store: &DeviceStore) {
        let prepared = prepare_builtin(bundle("chart-maker"), store.clone(), dir);
        install_prepared(db, dir, &prepared).unwrap();
        assert!(resolve_ready(db, &plugin_ref("chart-maker"))
            .unwrap()
            .is_some());
    }

    #[cfg(grader)]
    fn compiles_during(work: impl FnOnce()) -> usize {
        let count = || crate::plugins::wasm_runtime::PRECOMPILES.with(|n| n.get());
        let before = count();
        work();
        count() - before
    }

    /// Compiling takes seconds per plugin on a phone, so a course joined again
    /// uses the grader this profile already compiled.
    #[test]
    #[cfg(grader)]
    fn reinstalling_reuses_the_grader_this_profile_compiled() {
        let (db, dir, _root, store, cache) = released_chart_maker();
        let compiled = std::fs::read(&cache).unwrap();
        assert_eq!(compiles_during(|| reinstall(&db, dir.path(), &store)), 0);
        assert!(std::fs::read(&cache).unwrap() == compiled);
    }

    /// Only a cache grading would load counts: right record, right bytes, and
    /// an engine that accepts them. Anything else is compiled again and
    /// replaced on disk.
    #[test]
    #[cfg(grader)]
    fn reinstalling_replaces_a_grader_cache_grading_would_refuse() {
        let (db, dir, _root, store, cache) = released_chart_maker();
        let record_path = registry::cwasm_digest_path(&cache);
        let good = std::fs::read(&cache).unwrap();
        let record = std::fs::read_to_string(&record_path).unwrap();
        let source = blake3::hash(bundle("chart-maker").grader_wasm.unwrap())
            .to_hex()
            .to_string();
        // Compiled by an engine without this one's determinism settings.
        let foreign = wasmtime::Engine::default()
            .precompile_module(bundle("chart-maker").grader_wasm.unwrap())
            .unwrap();
        let cases: [(&str, Vec<u8>, Option<String>); 4] = [
            ("altered bytes", foreign.clone(), Some(record.clone())),
            ("no record", good.clone(), None),
            (
                "another grader's record",
                good.clone(),
                Some(registry::cwasm_digest_record(&"0".repeat(64), &good)),
            ),
            (
                "another engine's artifact, recorded",
                foreign.clone(),
                Some(registry::cwasm_digest_record(&source, &foreign)),
            ),
        ];
        for (case, bytes, sidecar) in cases {
            lifecycle::release_unused(&db, &store, std::time::Duration::from_secs(3600)).unwrap();
            std::fs::write(&cache, bytes).unwrap();
            match sidecar {
                Some(text) => std::fs::write(&record_path, text).unwrap(),
                None => std::fs::remove_file(&record_path).unwrap(),
            }
            assert_eq!(
                compiles_during(|| reinstall(&db, dir.path(), &store)),
                1,
                "{case}"
            );
            assert!(std::fs::read(&cache).unwrap() == good, "{case}");
            assert_eq!(
                std::fs::read_to_string(&record_path).unwrap(),
                record,
                "{case}"
            );
        }
    }

    /// A course whose lessons use JavaScript and the editor collection
    /// (which depends on JavaScript too): the enrolment list says what each
    /// plugin will store, counting a shared dependency once, and the total
    /// is what enrolling stores.
    #[test]
    fn the_enrolment_size_is_what_enrolling_stores() {
        let (db, dir) = fresh();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('c', 'Code', 'a');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch', 'c', 'Ch', 0);",
            )
            .unwrap();
        for (id, slug) in [("e1", "editor-javascript"), ("e2", "editors")] {
            let r = plugin_ref(slug);
            db.conn()
                .execute(
                    "INSERT INTO course_elements (id, chapter_id, title, element_type, position, plugin_id, plugin_min_version) \
                     VALUES (?1, 'ch', ?1, 'plugin', 0, ?2, ?3)",
                    rusqlite::params![id, r.plugin_id, r.min_version],
                )
                .unwrap();
        }

        let empty_dir = tempfile::TempDir::new().unwrap();
        let empty = DeviceStore::open(empty_dir.path()).unwrap();
        let required = required_plugins(&db, "c", &empty).unwrap();
        assert_eq!(required.len(), 2);
        let plan = course_install_plan(&db, "c").unwrap();
        let stored = download_size(&plan, &mut HashSet::new(), &empty);
        assert_eq!(plan.len(), 5, "four editors and the collection");
        assert!(required.iter().all(|p| p.size_bytes > 0));
        assert_eq!(required.iter().map(|p| p.size_bytes).sum::<u64>(), stored);
        // Files another profile on this device already downloaded cost nothing.
        let held = required_plugins(&db, "c", crate::plugins::files::test_store()).unwrap();
        assert!(held.iter().all(|p| !p.installed && p.size_bytes == 0));

        for bundle in plan {
            install_prepared(
                &db,
                dir.path(),
                &prepare_builtin(
                    bundle,
                    crate::plugins::files::test_store().clone(),
                    dir.path(),
                ),
            )
            .unwrap();
        }
        let required = required_plugins(&db, "c", &empty).unwrap();
        assert!(required.iter().all(|p| p.installed && p.size_bytes == 0));
    }

    /// A plugin the app does not ship, or ships only below the version a
    /// lesson needs, downloads nothing because it cannot be had at all.
    #[test]
    fn a_requirement_the_app_cannot_meet_is_reported_unavailable() {
        let (db, _dir) = fresh();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('c', 'Mixed', 'a');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch', 'c', 'Ch', 0);",
            )
            .unwrap();
        let chart = plugin_ref("chart-maker");
        let too_new = PluginRef::new(plugin_ref("irl-review").plugin_id, "99.0.0");
        let unknown = PluginRef::new("did:key:z6MkOther#nothing", "1.0.0");
        for (id, r) in [("e1", &chart), ("e2", &too_new), ("e3", &unknown)] {
            db.conn()
                .execute(
                    "INSERT INTO course_elements (id, chapter_id, title, element_type, position, plugin_id, plugin_min_version) \
                     VALUES (?1, 'ch', ?1, 'plugin', 0, ?2, ?3)",
                    rusqlite::params![id, r.plugin_id, r.min_version],
                )
                .unwrap();
        }
        let required = required_plugins(&db, "c", crate::plugins::files::test_store()).unwrap();
        let of = |r: &PluginRef| {
            required
                .iter()
                .find(|p| p.plugin_id == r.plugin_id)
                .unwrap()
        };
        assert!(of(&chart).available && !of(&chart).installed);
        for r in [&too_new, &unknown] {
            assert!(!of(r).available && !of(r).installed, "{}", r.plugin_id);
            assert_eq!(of(r).size_bytes, 0);
        }
        // Named, never by the publisher's DID.
        assert_eq!(of(&unknown).name, "nothing");
        assert!(!of(&too_new).name.contains("did:"));
    }

    /// Two courses can install at once; the course page tells their events
    /// apart by `course_id`.
    #[test]
    fn install_progress_names_its_course() {
        let event = serde_json::to_value(PluginInstallProgress {
            course_id: "c".into(),
            plugin_id: "p".into(),
            name: "P".into(),
            index: 1,
            total: 2,
            step: "installing".into(),
            error: None,
        })
        .unwrap();
        assert_eq!(event["course_id"], "c");
        assert_eq!(event["plugin_id"], "p");
    }

    #[test]
    fn required_plugins_and_install_plan_share_sorted_topological_order() {
        let (db, _dir) = fresh();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('c-order', 'Order', 'a');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch-order', 'c-order', 'Ch', 0);",
            )
            .unwrap();
        // Insert out of alphabetical order with a dependency-bearing plugin
        // (`editors` depends on the four language editors).
        for (idx, slug) in ["workout-assist", "chart-maker", "editors", "music-reviews"]
            .iter()
            .enumerate()
        {
            let r = plugin_ref(slug);
            db.conn()
                .execute(
                    "INSERT INTO course_elements (id, chapter_id, title, element_type, position, plugin_id, plugin_min_version) \
                     VALUES (?1, 'ch-order', ?1, 'plugin', ?2, ?3, ?4)",
                    rusqlite::params![format!("el-{idx}"), idx as i64, r.plugin_id, r.min_version],
                )
                .unwrap();
        }

        let plan = course_install_plan(&db, "c-order").unwrap();
        let plan_slugs: Vec<&str> = plan.iter().map(|b| b.slug).collect();
        let pos = |slug: &str| plan_slugs.iter().position(|s| *s == slug).unwrap();
        // Every language editor dependency precedes the `editors` collection.
        for dep in [
            "editor-cpp",
            "editor-javascript",
            "editor-python",
            "editor-typescript",
        ] {
            assert!(pos(dep) < pos("editors"), "{dep} must precede editors");
        }
        // Independent plugins install strictly alphabetically by display name:
        // Chart Maker < Music Reviews < Workout Assist.
        assert!(pos("chart-maker") < pos("music-reviews"));
        assert!(pos("music-reviews") < pos("workout-assist"));

        // Displayed required_plugins order matches the exact install-plan order.
        let required =
            required_plugins(&db, "c-order", crate::plugins::files::test_store()).unwrap();
        let req_ids: Vec<&str> = required.iter().map(|r| r.plugin_id.as_str()).collect();
        let plan_ids: Vec<String> = plan
            .iter()
            .map(|b| manifest::parse_and_validate(b.manifest_json).unwrap().id)
            .collect();
        let filtered_plan_ids: Vec<&str> = plan_ids
            .iter()
            .map(String::as_str)
            .filter(|id| req_ids.contains(id))
            .collect();
        assert_eq!(req_ids, filtered_plan_ids);
    }

    #[test]
    fn a_failed_download_is_marked_for_the_activity() {
        let space = download_error(files::FilesError::NeedSpace { needed: 3_100_000 });
        assert!(space.starts_with("plugin-download:need-space:3100000 "));
        let none = download_error(files::FilesError::Unavailable {
            path: "ui/app.js".into(),
            blake3: "ab".into(),
        });
        assert!(none.starts_with(DOWNLOAD_UNAVAILABLE));
        let io = download_error(files::FilesError::Io("denied".into()));
        assert!(!io.starts_with("plugin-download:"));
    }

    /// An activity reads what it would download before opening, and
    /// whether the screen it runs is an earlier build's.
    #[test]
    fn an_activity_knows_what_it_would_download() {
        let (db, dir) = fresh();
        let empty_dir = tempfile::TempDir::new().unwrap();
        let empty = DeviceStore::open(empty_dir.path()).unwrap();
        let irl = plugin_ref("irl-review");

        let before = download_state(&db, &irl, &empty).unwrap();
        assert!(before.bytes > 0);
        assert!(!before.updating);
        assert_ne!(before.name, irl.plugin_id, "the display name, not the id");
        let held = download_state(&db, &irl, crate::plugins::files::test_store()).unwrap();
        assert_eq!(
            held.bytes, 0,
            "files already on the device download nothing"
        );

        assert!(install_now(&db, dir.path(), &irl).unwrap());
        let after = download_state(&db, &irl, &empty).unwrap();
        assert_eq!(after.bytes, 0);
        assert!(!after.updating);
    }

    #[test]
    fn a_plugin_the_app_does_not_ship_is_left_alone() {
        let (db, dir) = fresh();
        let elsewhere = PluginRef::new("did:key:z6MkOther#nothing", "1.0.0");
        assert!(!install_now(&db, dir.path(), &elsewhere).unwrap());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[cfg(test)]
mod grade_credential_tests {
    use super::*;
    use crate::crypto::did::test_did as derive_did_key;
    use crate::db::Database;
    use ed25519_dalek::SigningKey;

    /// Seed a minimal skill taxonomy plus one plugin element tagged with two
    /// skills at different weights, so the credential path has real
    /// `element_skill_tags`. Built from raw inserts rather than production
    /// fixtures.
    fn seed_tagged_element(db: &Database) {
        let c = db.conn();
        c.execute(
            "INSERT INTO subject_fields (id, name) VALUES ('sf_cs', 'Computer Science')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO subjects (id, name, subject_field_id) VALUES ('sub_lang', 'Languages', 'sf_cs')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO skills (id, name, subject_id) VALUES \
             ('skill_javascript', 'JavaScript', 'sub_lang'), \
             ('skill_python', 'Python', 'sub_lang')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO courses (id, title, author_address) VALUES ('c_grade', 'Grade test', 'addr1')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch_grade', 'c_grade', 'Ch', 0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
             VALUES ('el_grade', 'ch_grade', 'Double', 'plugin', 0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO element_skill_tags (element_id, skill_id, weight) \
             VALUES ('el_grade', 'skill_python', 0.5), ('el_grade', 'skill_javascript', 1.0)",
            [],
        )
        .unwrap();
    }

    /// A credential names the exact bytes that graded it, even though the
    /// lesson named the plugin only by id and minimum version.
    #[test]
    fn an_issued_plugin_credential_records_the_manifest_and_grader_hashes() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        seed_tagged_element(&db);
        let issuer = Issuer::from_key(SigningKey::from_bytes(&[7u8; 32]));
        let (manifest, grader, content, submission) = (
            "a".repeat(64),
            "b".repeat(64),
            "c".repeat(64),
            "d".repeat(64),
        );

        let issued = issue_plugin_credentials(
            &db,
            &issuer,
            "el_grade",
            &PluginGradeEvidence {
                manifest_cid: &manifest,
                grader_cid: &grader,
                content_cid: &content,
                submission_cid: &submission,
                score: 0.9,
                manifest_version: "0.1.1",
            },
            None,
            "2026-12-03T00:00:00Z",
        );

        assert_eq!(issued.len(), 2, "one per tagged skill");
        for vc in issued {
            let claim = crate::domain::vc::SkillClaim::extract(&vc.credential_subject).unwrap();
            assert!(claim
                .evidence_refs
                .contains(&format!("plugin_manifest:{manifest}")));
            assert!(claim
                .evidence_refs
                .contains(&format!("grade:{grader}:{content}:{submission}")));
            assert_eq!(claim.rubric_version.as_deref(), Some("0.1.1"));
        }
    }

    #[test]
    fn element_skill_ids_orders_by_weight_desc() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        seed_tagged_element(&db);
        let skills = element_skill_ids(&db, "el_grade").unwrap();
        assert_eq!(
            skills,
            vec!["skill_javascript".to_string(), "skill_python".to_string()]
        );
        // Untagged element yields nothing (no spurious credentials).
        assert!(element_skill_ids(&db, "el_missing").unwrap().is_empty());
    }

    #[test]
    fn passing_grade_issues_one_credential_per_tagged_skill() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        seed_tagged_element(&db);

        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let learner = derive_did_key(&signing_key);
        let now = "2026-07-13T00:00:00Z";
        let score = 0.9_f64;
        assert!(score >= PLUGIN_PASS_THRESHOLD);

        let skills = element_skill_ids(&db, "el_grade").unwrap();
        for skill_id in &skills {
            let claim = crate::domain::vc::SkillClaim {
                skill_id: skill_id.clone(),
                level: crate::aggregation::level::map_level(score),
                score,
                evidence_refs: vec!["sub_cid".into()],
                rubric_version: Some("0.1.0".into()),
                assessment_method: Some("plugin_grader".into()),
                provenance: None,
            };
            let req = crate::credentials::IssueCredentialRequest {
                credential_type: crate::domain::vc::CredentialType::AssessmentCredential,
                subject: learner.clone(),
                claim: crate::domain::vc::Claim::Skill(claim),
                evidence_refs: vec!["sub_cid".into()],
                expiration_date: None,
                supersedes: None,
                integrity_session_id: None,
                integrity_policy: None,
            };
            let vc = crate::credentials::issue(
                db.conn(),
                &Issuer::from_key(signing_key.clone()),
                &req,
                now,
            )
            .expect("issue credential");
            // Self-issued: subject == issuer == learner.
            assert_eq!(vc.credential_subject.id.0, learner.0);
        }

        let n: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM credentials", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, skills.len() as i64);
    }

    // ---- credential_trust: exact bundled identity gate -------------------

    fn bundled_mcq_identity() -> (String, &'static [u8], String, &'static [u8]) {
        let plugin_cid = crate::plugins::builtins::mcq_plugin_cid();
        let bundle = crate::plugins::builtins::find_bundle_by_cid(&plugin_cid).unwrap();
        let grader_cid = manifest::parse_and_validate(bundle.manifest_json)
            .unwrap()
            .grader
            .unwrap()
            .cid;
        (
            plugin_cid,
            bundle.manifest_json,
            grader_cid,
            bundle.grader_wasm.unwrap(),
        )
    }

    #[test]
    fn exact_bundled_plugin_and_grader_are_trusted() {
        let (plugin_cid, manifest, grader_cid, grader) = bundled_mcq_identity();
        assert_eq!(
            credential_trust(&plugin_cid, manifest, &grader_cid, grader).unwrap(),
            None
        );
    }

    #[test]
    fn every_bundled_grader_may_issue_credentials() {
        for bundle in crate::plugins::builtins::BUILTIN_PLUGINS {
            let Some(grader) = manifest::parse_and_validate(bundle.manifest_json)
                .unwrap()
                .grader
            else {
                continue;
            };
            let plugin_cid = crate::plugins::verifier::compute_plugin_cid(bundle.manifest_json);
            assert_eq!(
                credential_trust(
                    &plugin_cid,
                    bundle.manifest_json,
                    &grader.cid,
                    bundle.grader_wasm.unwrap()
                )
                .unwrap(),
                None,
                "{}",
                bundle.slug
            );
        }
    }

    #[test]
    fn bundled_plugin_with_a_swapped_grader_is_blocked() {
        let (plugin_cid, manifest, _, grader) = bundled_mcq_identity();
        let reason = credential_trust(&plugin_cid, manifest, &"f".repeat(64), grader)
            .unwrap()
            .expect("swapped grader must be blocked");
        assert!(reason.contains("bundled plugin requires grader"));
    }

    #[test]
    fn bundled_plugin_cid_mismatch_is_blocked() {
        let (plugin_cid, manifest, grader_cid, grader) = bundled_mcq_identity();
        let mut mismatched_cid = plugin_cid;
        let replacement = if mismatched_cid.ends_with('0') {
            "1"
        } else {
            "0"
        };
        mismatched_cid.replace_range(mismatched_cid.len() - 1.., replacement);

        let reason = credential_trust(&mismatched_cid, manifest, &grader_cid, grader)
            .unwrap()
            .expect("a near-match plugin CID must be blocked");
        assert!(reason.contains("only exact graders bundled"));
    }

    /// This once inserted a forged `plugin_attestations` row to prove a
    /// stored attestation granted no authority. The baseline schema has no
    /// such table, so that authority cannot be persisted at all -- a stronger
    /// guarantee than ignoring it, and one worth asserting directly.
    #[test]
    fn plugin_attestation_authority_cannot_be_persisted_or_claimed() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let storable: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'plugin_attestations'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(storable, 0, "attestation authority must not be storable");

        let reason = credential_trust("plugin", b"forged", "grader", b"forged")
            .unwrap()
            .expect("an unknown plugin must be blocked");
        assert!(reason.contains("only exact graders bundled"));
    }

    #[test]
    fn forged_manifest_for_a_bundled_cid_is_blocked() {
        let (plugin_cid, _, grader_cid, grader) = bundled_mcq_identity();
        let reason = credential_trust(&plugin_cid, b"{}", &grader_cid, grader)
            .unwrap()
            .expect("forged persisted manifest must be blocked");
        assert!(reason.contains("manifest does not exactly match"));
    }

    #[test]
    fn copied_grader_cid_with_different_bytes_is_blocked() {
        let (plugin_cid, manifest, grader_cid, _) = bundled_mcq_identity();
        let reason = credential_trust(&plugin_cid, manifest, &grader_cid, b"copied-key grader")
            .unwrap()
            .expect("copied identity with different bytes must be blocked");
        assert!(reason.contains("grader bytes do not exactly match"));
    }

    /// A graded built-in on an earlier build's screen grades with this
    /// build's grader and is held back from issuing a credential.
    #[test]
    fn a_grade_on_an_old_screen_is_practice_and_issues_no_credential() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "editor-javascript")
            .unwrap();
        let installed =
            registry::install_builtin(&db, dir.path(), crate::plugins::files::test_store(), bundle)
                .unwrap();
        let lesson = crate::plugins::builtins::bundle_ref(bundle).unwrap();

        let current = grade_target(&db, &lesson, "lesson").unwrap();
        assert_eq!(current.practice, None);
        let grader = registry::load_grader(
            std::path::Path::new(&installed.install_path),
            &current.grader_plugin_cid,
            &current.grader_cid,
        )
        .unwrap();
        let trusted = issuance_block(
            current.practice,
            &current.plugin_cid,
            current.manifest_json.as_bytes(),
            &current.grader_cid,
            &grader,
        )
        .unwrap();
        assert_eq!(trusted, None);

        // A lesson published with its answers, on the current screen.
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('c', 'C', 'a');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch', 'c', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position, practice)
                 VALUES ('open', 'ch', 'Open', 'plugin', 0, 1);",
            )
            .unwrap();
        let open = grade_target(&db, &lesson, "open").unwrap();
        assert_eq!(open.practice, Some(PRACTICE_LESSON));
        let blocked = issuance_block(
            open.practice,
            &open.plugin_cid,
            open.manifest_json.as_bytes(),
            &open.grader_cid,
            &grader,
        )
        .unwrap();
        assert!(blocked.unwrap().contains("practice only"));

        // An earlier build's screen: same plugin, another screen digest.
        std::fs::write(
            std::path::Path::new(&installed.install_path).join(registry::SCREEN_MARKER_FILENAME),
            "earlier",
        )
        .unwrap();
        let old = grade_target(&db, &lesson, "lesson").unwrap();
        assert_eq!(old.practice, Some(PRACTICE_SCREEN_UPDATING));
        assert_eq!(old.grader_cid, current.grader_cid);
        let blocked = issuance_block(
            old.practice,
            &old.plugin_cid,
            old.manifest_json.as_bytes(),
            &old.grader_cid,
            &grader,
        )
        .unwrap();
        assert!(blocked.unwrap().contains("practice only"));

        // Installed under an earlier manifest: this build's grader runs.
        db.conn()
            .execute(
                "UPDATE plugin_installed SET plugin_cid = 'earlier' WHERE plugin_cid = ?1",
                [&installed.plugin_cid],
            )
            .unwrap();
        let earlier = grade_target(&db, &lesson, "lesson").unwrap();
        assert_eq!(earlier.practice, Some(PRACTICE_SCREEN_UPDATING));
        assert_eq!(earlier.plugin_cid, "earlier");
        assert_eq!(earlier.grader_plugin_cid, installed.plugin_cid);
        assert!(registry::load_grader(
            std::path::Path::new(&installed.install_path),
            &earlier.grader_plugin_cid,
            &earlier.grader_cid,
        )
        .is_ok());
    }

    /// The grade command's own path: install a built-in, load its grader the
    /// way the command does, and hand those bytes to the credential gate.
    /// The embedded grader is trusted; an altered one is not.
    #[test]
    fn a_builtin_grader_loaded_from_the_binary_is_trusted_and_an_altered_one_is_not() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (plugin_cid, _, grader_cid, _) = bundled_mcq_identity();
        let bundle = crate::plugins::builtins::find_bundle_by_cid(&plugin_cid).unwrap();
        let installed =
            registry::install_builtin(&db, dir.path(), crate::plugins::files::test_store(), bundle)
                .unwrap();

        let loaded = registry::load_grader(
            std::path::Path::new(&installed.install_path),
            &plugin_cid,
            &grader_cid,
        )
        .unwrap();
        assert_eq!(
            credential_trust(
                &plugin_cid,
                installed.manifest_json.as_bytes(),
                &grader_cid,
                &loaded
            )
            .unwrap(),
            None
        );

        let mut altered = loaded.into_owned();
        let last = altered.len() - 1;
        altered[last] ^= 0xff;
        let reason = credential_trust(
            &plugin_cid,
            installed.manifest_json.as_bytes(),
            &grader_cid,
            &altered,
        )
        .unwrap()
        .expect("an altered grader must not issue credentials");
        assert!(reason.contains("grader bytes do not exactly match"));
    }

    #[test]
    fn persist_submission_records_the_evidence_publication_flag() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        seed_tagged_element(&db);
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id) VALUES ('enr1', 'c_grade')",
                [],
            )
            .unwrap();

        persist_submission(
            &db,
            &SubmissionRow {
                element_id: "el_grade",
                enrollment_id: "enr1",
                submission_cid: "s".repeat(64).as_str(),
                grader_cid: "g".repeat(64).as_str(),
                content_cid: "c".repeat(64).as_str(),
                score: 0.9,
                details: &serde_json::json!({}),
                learner_did: "did:key:zL",
                grader_version: "1.0.0",
                plugin_manifest_cid: "m",
                evidence_published: true,
            },
        )
        .unwrap();

        let published: i64 = db
            .conn()
            .query_row(
                "SELECT evidence_published FROM element_submissions WHERE element_id = 'el_grade'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(published, 1, "opt-in must be recorded on the submission");
    }

    #[test]
    fn submissions_are_private_by_default() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        seed_tagged_element(&db);
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id) VALUES ('enr1', 'c_grade')",
                [],
            )
            .unwrap();
        persist_submission(
            &db,
            &SubmissionRow {
                element_id: "el_grade",
                enrollment_id: "enr1",
                submission_cid: "s".repeat(64).as_str(),
                grader_cid: "g".repeat(64).as_str(),
                content_cid: "c".repeat(64).as_str(),
                score: 0.9,
                details: &serde_json::json!({}),
                learner_did: "did:key:zL",
                grader_version: "1.0.0",
                plugin_manifest_cid: "m",
                evidence_published: false,
            },
        )
        .unwrap();
        let published: i64 = db
            .conn()
            .query_row(
                "SELECT evidence_published FROM element_submissions WHERE element_id = 'el_grade'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(published, 0, "evidence stays private unless opted in");
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::settings::{registry::keys, SettingsStore};

    #[test]
    fn a_learner_lists_their_own_reviews_from_the_profile_identity_alone() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        // No identity yet: nothing is anyone's.
        assert!(my_submissions(&db, None).is_err());
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, "did:key:zMe".into()).unwrap();
        db.conn()
            .execute(
                "INSERT INTO plugin_installed \
                 (plugin_cid, name, version, author_did, install_path, source, manifest_json) \
                 VALUES ('cid', 'Review', '1.0.0', 'did:key:zAuthor', '/p', 'builtin', '{}')",
                [],
            )
            .unwrap();
        for learner in ["did:key:zMe", "did:key:zOther"] {
            irl_review::submit(
                &db,
                "did:key:zAuthor#review",
                None,
                None,
                None,
                learner,
                "{}",
                "[]",
                None,
            )
            .unwrap();
        }
        // There is no keystore here: listing needs the profile, not its keys.
        let mine = my_submissions(&db, None).unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].learner_did, "did:key:zMe");
        assert!(my_submissions(&db, Some("another-plugin"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn irl_review_enforces_course_scoped_staff_grants_and_immediate_revocation() {
        use crate::crypto::did::test_did as derive_did_key;
        use ed25519_dalek::SigningKey;

        use crate::course_staff;
        use crate::domain::course_staff::CourseStaffRole;

        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();

        let owner_key = SigningKey::from_bytes(&[21u8; 32]);
        let ta_key = SigningKey::from_bytes(&[22u8; 32]);
        let other_ta_key = SigningKey::from_bytes(&[23u8; 32]);
        let learner_key = SigningKey::from_bytes(&[24u8; 32]);
        let unrelated_learner_key = SigningKey::from_bytes(&[25u8; 32]);

        let owner_did = derive_did_key(&owner_key);
        let ta_did = derive_did_key(&ta_key);
        let other_ta_did = derive_did_key(&other_ta_key);
        let learner_did = derive_did_key(&learner_key);
        let unrelated_did = derive_did_key(&unrelated_learner_key);

        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address, creator_did, status) \
                 VALUES ('course-public', 'Public Course', 'stake_owner', ?1, 'published'), \
                        ('course-other', 'Other Course', 'stake_owner', ?1, 'published')",
                params![owner_did.as_str()],
            )
            .unwrap();

        let solo = irl_review::submit(
            &db,
            "irl",
            None,
            None,
            Some("course-public"),
            learner_did.as_str(),
            "{}",
            "[]",
            None,
        )
        .unwrap();
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, owner_did.0.clone()).unwrap();
        assert_eq!(
            irl_get_submission_impl(&db, &solo, false)
                .unwrap()
                .unwrap()
                .reviewer_did
                .as_deref(),
            Some(owner_did.as_str())
        );
        irl_post_review_impl(&db, &solo, 1.0, "solo grade", "{}").unwrap();

        // Appoint TA on course-public (no grade release yet) and other_ta on course-other.
        course_staff::set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-public",
            ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            false,
        )
        .unwrap();
        course_staff::set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-other",
            other_ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            true,
        )
        .unwrap();

        let sub_id = irl_review::submit(
            &db,
            "did:key:zAuthor#irl-review",
            None,
            None,
            Some("course-public"),
            learner_did.as_str(),
            r#"{"comment":"private work"}"#,
            "[]",
            Some(&irl_review::SubmissionContext {
                prompt: Some("Record the original cadence".into()),
                plugin_version: "1.2.0".into(),
            }),
        )
        .unwrap();

        // Unrelated learner cannot list queue, read evidence, or post review on public course.
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            unrelated_did.as_str().to_string(),
        )
        .unwrap();
        assert!(irl_list_pending_impl(&db, None, None).unwrap().is_empty());
        assert!(irl_get_submission_impl(&db, &sub_id, true).is_err());
        assert!(irl_get_submission_impl(&db, &sub_id, false).is_err());
        assert!(irl_post_review_impl(&db, &sub_id, 0.9, "hi", "{}").is_err());

        // Staff from another course cannot list queue, read evidence, or post review on course-public.
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            other_ta_did.as_str().to_string(),
        )
        .unwrap();
        assert!(irl_list_pending_impl(&db, None, None).unwrap().is_empty());
        assert!(irl_get_submission_impl(&db, &sub_id, true).is_err());
        assert!(irl_get_submission_impl(&db, &sub_id, false).is_err());
        assert!(irl_post_review_impl(&db, &sub_id, 0.9, "hi", "{}").is_err());

        // Submitting learner can read their own submission, but cannot list staff queue or review it.
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            learner_did.as_str().to_string(),
        )
        .unwrap();
        assert!(irl_list_pending_impl(&db, None, None).unwrap().is_empty());
        assert!(irl_get_submission_impl(&db, &sub_id, false)
            .unwrap()
            .is_some());
        assert!(irl_post_review_impl(&db, &sub_id, 1.0, "self-grade", "{}").is_err());

        // Course TA can list and read evidence, but cannot release grade without delegation.
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            ta_did.as_str().to_string(),
        )
        .unwrap();
        assert_eq!(irl_list_pending_impl(&db, None, None).unwrap().len(), 1);
        assert!(irl_get_submission_impl(&db, &sub_id, false).is_err());
        let queue = serde_json::to_value(irl_list_pending_impl(&db, None, None).unwrap()).unwrap();
        assert!(queue[0].get("submission_json").is_none());
        assert!(queue[0].get("learner_did").is_none());
        let claim = irl_get_submission_impl(&db, &sub_id, true)
            .unwrap()
            .unwrap();
        assert_eq!(claim.reviewer_did.as_deref(), Some(ta_did.as_str()));
        assert_eq!(claim.submission_json, r#"{"comment":"private work"}"#);
        assert_eq!(
            claim.frozen_prompt.as_deref(),
            Some("Record the original cadence")
        );
        assert_eq!(claim.plugin_version.as_deref(), Some("1.2.0"));
        assert!(irl_review::reassign_submission(
            &db,
            ta_did.as_str(),
            &sub_id,
            other_ta_did.as_str()
        )
        .is_err());
        assert!(irl_review::reassign_submission(
            &db,
            other_ta_did.as_str(),
            &sub_id,
            owner_did.as_str()
        )
        .is_err());
        irl_review::reassign_submission(&db, ta_did.as_str(), &sub_id, owner_did.as_str()).unwrap();
        assert!(irl_get_submission_impl(&db, &sub_id, false).is_err());
        irl_review::reassign_submission(&db, owner_did.as_str(), &sub_id, ta_did.as_str()).unwrap();
        assert!(irl_get_submission_impl(&db, &sub_id, false)
            .unwrap()
            .is_some());
        assert!(irl_post_review_impl(&db, &sub_id, 0.85, "good", "{}").is_err());

        // Release delegation is course-specific and rechecked when posting.
        let to_release = irl_review::submit(
            &db,
            "did:key:zAuthor#irl-review",
            None,
            None,
            Some("course-public"),
            learner_did.as_str(),
            "{}",
            "[]",
            None,
        )
        .unwrap();
        course_staff::set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-public",
            ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            true,
        )
        .unwrap();
        assert!(irl_post_review_impl(&db, &to_release, 0.85, "good", "{}").is_err());
        irl_get_submission_impl(&db, &to_release, true)
            .unwrap()
            .unwrap();
        irl_post_review_impl(&db, &to_release, 0.85, "good", "{}").unwrap();
        course_staff::set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-public",
            ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            false,
        )
        .unwrap();
        assert!(irl_post_review_impl(&db, &sub_id, 0.85, "good", "{}").is_err());

        // Remove the TA -> immediate denial of queue listing and evidence reads!
        course_staff::remove_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-public",
            ta_did.as_str(),
        )
        .unwrap();
        assert!(irl_list_pending_impl(&db, None, None).unwrap().is_empty());
        assert!(irl_get_submission_impl(&db, &sub_id, true).is_err());
        assert!(irl_get_submission_impl(&db, &sub_id, false).is_err());

        assert!(irl_post_review_impl(&db, &sub_id, 0.85, "late", "{}").is_err());

        // Course owner can list, read, and release grade cleanly.
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            owner_did.as_str().to_string(),
        )
        .unwrap();
        assert_eq!(irl_list_pending_impl(&db, None, None).unwrap().len(), 1);
        assert!(irl_get_submission_impl(&db, &sub_id, false)
            .unwrap()
            .is_some());
        irl_post_review_impl(&db, &sub_id, 0.9, "great work", "{}").unwrap();
    }

    #[test]
    fn safe_mode_boundaries_refuse_community_writes_and_media_while_keeping_builtins() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let plugins_dir = tempfile::TempDir::new().unwrap();
        let store = DeviceStore::open(plugins_dir.path()).unwrap();
        let mcq = builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "mcq")
            .expect("mcq builtin");
        let builtin = registry::install_builtin(&db, plugins_dir.path(), &store, mcq).unwrap();

        let community_id = "did:peer:4zQmCommunity#quiz";
        let community_cid = "c".repeat(64);
        let community_manifest = serde_json::json!({
            "id": community_id,
            "version": "1.0.0",
            "api_version": "1",
            "host_min_version": "0.1.0",
            "name": "Community Quiz",
            "author_did": "did:peer:4zQmCommunity",
            "kinds": ["graded"],
            "platforms": ["macos", "windows", "linux", "ios", "android"],
            "entry": "ui/index.html",
            "grader": { "cid": "d".repeat(64) }
        })
        .to_string();
        db.conn()
            .execute(
                "INSERT INTO plugin_installed \
                 (plugin_cid, plugin_id, name, version, author_did, install_path, source, manifest_json, installed_at, enabled) \
                 VALUES (?1, ?2, 'Community Quiz', '1.0.0', 'did:peer:4zQmCommunity', '/tmp/c', 'local_file', ?3, datetime('now'), 1)",
                params![community_cid, community_id, community_manifest],
            )
            .unwrap();

        // With safe mode off (default), community plugin writes and media grants succeed.
        save_element_state_in_db(&db, "el-comm-ok", community_id, "{}").unwrap();
        check_media_grant_allowed(&db, true, false, community_id, &community_cid).unwrap();
        // A grant is for an installed plugin, under its own CID.
        for (id, cid) in [
            (community_id, &builtin.plugin_cid),
            (&builtin.plugin_id, &community_cid),
            (community_id, &"e".repeat(64)),
            ("did:peer:4zQmNobody#quiz", &community_cid),
            ("", &community_cid),
        ] {
            assert!(check_media_grant_allowed(&db, true, false, id, cid).is_err());
        }

        SettingsStore::set(db.conn(), keys::PLUGINS_SAFE_MODE, true).unwrap();

        // Built-in activities continue working in safe mode.
        save_element_state_in_db(&db, "el-builtin", &builtin.plugin_id, "{}").unwrap();
        check_media_grant_allowed(&db, true, false, &builtin.plugin_id, &builtin.plugin_cid)
            .unwrap();
        #[cfg(grader)]
        {
            let builtin_ref = builtins::bundle_ref(mcq).unwrap();
            assert!(grade_target(&db, &builtin_ref, "lesson").is_ok());
        }

        // Community plugin state writes, media grants, and grading are refused.
        assert!(save_element_state_in_db(&db, "el-comm", community_id, "{}").is_err());
        assert!(check_media_grant_allowed(&db, true, false, community_id, &community_cid).is_err());
        // Clearing media grants is always permitted.
        check_media_grant_allowed(&db, false, false, community_id, &community_cid).unwrap();
        #[cfg(grader)]
        assert!(grade_target(&db, &PluginRef::new(community_id, "1.0.0"), "lesson").is_err());

        // Corrupt safe-mode setting fails closed for community plugins.
        db.conn()
            .execute(
                "UPDATE app_settings SET value = 'corrupt' WHERE key = ?1",
                params![keys::PLUGINS_SAFE_MODE.key],
            )
            .unwrap();
        assert!(save_element_state_in_db(&db, "el-comm", community_id, "{}").is_err());
        assert!(check_media_grant_allowed(&db, true, false, community_id, &community_cid).is_err());
        check_media_grant_allowed(&db, false, false, community_id, &community_cid).unwrap();
        #[cfg(grader)]
        assert!(grade_target(&db, &PluginRef::new(community_id, "1.0.0"), "lesson").is_err());
    }
}
