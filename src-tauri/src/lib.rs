pub mod aggregation;
pub mod ai_access;
pub mod ai_auth;
pub mod ai_chat;
pub mod applications;
pub mod assessment;
pub mod automation;
pub mod av_permissions;
pub mod cardano;
pub mod classroom;
pub mod clock;
pub mod cloud;
pub mod command_gate;
pub mod commands;
pub mod content_store;
pub mod council;
pub mod course_notes;
pub mod course_staff;
pub mod course_timing;
pub mod credentials;
pub mod crypto;
pub mod db;
pub(crate) mod demo_videos;
pub mod diag;
pub mod document_text;
pub mod domain;
pub mod enrollment;
pub mod evidence;
pub mod example_courses;
pub(crate) mod exchange_requests;
pub mod goals;
pub mod guardian_activation;
pub mod guardian_approval;
pub mod guardian_notebooks;
pub mod interview_booking;
mod interview_choices;
pub mod interview_panel;
pub(crate) mod jobs;
#[cfg(test)]
mod json_limit_boundaries;
pub mod launch_window;
pub mod learner_notebook;
pub use alexandria_studio::keyword_search;
pub mod learning_records;
mod media_grants;
pub mod model_packs;
#[cfg(test)]
mod model_payload_tests;
pub mod net;
pub mod network_profile;
pub mod notifications;
pub mod org_trust;
pub mod outbound;
pub mod overlap;
pub mod p2p;
pub mod package_serving;
pub mod packages;
pub mod plugins;
pub mod presence;
pub mod profile;
pub mod ratelimit;
pub mod record_sending;
pub mod search_history;
pub mod sentinel;
pub mod settings;
pub mod speech;
pub mod studio;
pub mod studio_drafts;
pub mod tutoring;
#[cfg(desktop)]
mod unit_window;
mod untrusted_page;
mod video_signals;
pub(crate) mod vocabulary;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod media_delegate;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
mod webkit_network;

#[cfg(target_os = "macos")]
mod macos_secure_input;

use db::Database;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::Mutex;

use classroom::ClassroomManager;
use content_store::http::HttpClient;
use content_store::node::ContentNode;
use content_store::resolver::ContentResolver;
use crypto::keystore::Keystore;
use jobs::ProfileJob;
use p2p::network::P2pNode;
use profile::{ProfileId, ProfileManager, ProfilePaths};
use tutoring::TutoringManager;

/// Metadata for the currently-unlocked profile. Held inside
/// [`AppState::active`]; `None` while the picker / unlock screen is
/// showing.
#[derive(Debug, Clone)]
pub struct ActiveProfile {
    pub id: ProfileId,
    pub paths: ProfilePaths,
    pub(crate) offline_family_session: bool,
    /// Whether it waits for its guardian, as its open database last said.
    pub(crate) activation: db::Activation,
}

/// Shared application state accessible from all Tauri commands.
///
/// State is split into two tiers:
///
/// * **Per-device singletons** — initialized once at app launch and
///   shared across every profile (`ProfileManager`, `TutoringManager`,
///   `ClassroomManager`, `last_activity`, `ipc_limiter`, grader runtime).
/// * **Per-profile resources** — created when a profile is unlocked
///   via [`AppState::start_active_profile`] and torn down on
///   [`AppState::stop_active_profile`]. The `Option`-wrapped fields
///   below (`db`, `keystore`, `content_node`, `resolver`, `p2p_node`)
///   are populated only while a profile is active.
///
/// The database uses `std::sync::Mutex` (not `tokio::sync::Mutex`)
/// for short synchronous critical sections. rusqlite's `Connection` is
/// `Send` but not `Sync`, so all access must remain exclusive. Both mutex
/// types provide exclusivity; migration of an async guard between threads
/// does not by itself permit concurrent access. Blocking SQL on runtime
/// workers is a separate responsiveness concern to measure and address.
pub struct AppState {
    pub studio: Arc<studio::StudioRuntime>,
    /// Live chat generations, so they can be stopped and recovered.
    pub ai_chat: Arc<ai_chat::ChatRuntime>,
    // ─── per-device singletons ──────────────────────────────────────
    pub app_data_dir: PathBuf,
    pub profile_manager: Arc<ProfileManager>,
    pub active: Arc<std::sync::RwLock<Option<ActiveProfile>>>,
    pub(crate) profile_operations: profile::operations::ProfileOperations,
    /// The Cloud discovery pass in flight, which an overlapping caller joins.
    pub(crate) cloud_discovery: notifications::cloud_pull::Passes,
    pub tutoring: Arc<TutoringManager>,
    pub classroom: Arc<ClassroomManager>,
    /// Deterministic Wasmtime grader runtime for community plugins (Phase 2).
    /// Cheap to clone; the underlying engine and module cache are shared.
    /// Present on every platform: desktop and Android run the Cranelift JIT,
    /// iOS runs the Pulley bytecode interpreter (JIT is forbidden there). See
    /// `grader_config` in plugins/wasm_runtime.rs and the `grader` cfg in
    /// build.rs.
    #[cfg(grader)]
    pub grader_runtime: Arc<plugins::wasm_runtime::GraderRuntime>,
    /// Last IPC activity timestamp for session timeout (auto-lock).
    pub last_activity: Arc<std::sync::Mutex<std::time::Instant>>,
    /// IPC rate limiter for sensitive commands.
    pub ipc_limiter: Arc<std::sync::Mutex<crate::ratelimit::IpcRateLimiter>>,
    /// Sentinel appeal evidence awaiting a learner's consent decision. Held in
    /// memory only and cleared on lock — nothing here has been persisted, and
    /// nothing will be unless the learner says yes. See `sentinel::evidence`.
    pub evidence_staging: Arc<crate::sentinel::evidence::EvidenceStaging>,
    /// Open standards package launches, read by the `package` scheme
    /// handler. Emptied when the profile stops.
    pub package_launches: Arc<package_serving::Launches>,
    /// Open cmi5 sessions and their loopback endpoints. Every endpoint stops
    /// when the profile stops.
    pub cmi5_sessions: Arc<packages::attempts::cmi5::Cmi5Sessions>,
    /// Open package previews (an author running their own package element
    /// without an enrolment). In memory only; emptied when the profile stops.
    pub package_previews: Arc<packages::preview::Previews>,

    // ─── per-profile resources (populated while active) ─────────────
    pub db: Arc<std::sync::Mutex<Option<Database>>>,
    pub(crate) db_executor: db::executor::DatabaseExecutor,
    pub keystore: Arc<Mutex<Option<Keystore>>>,
    /// Singleton iroh node — repointed at the active profile's blob
    /// directory on each unlock. Never replaced, so existing call sites
    /// that take `&state.content_node` keep working unchanged.
    pub content_node: Arc<ContentNode>,
    pub resolver: Arc<Mutex<Option<ContentResolver>>>,
    /// iroh content-provider discovery, shared with the resolver so cache-misses
    /// are served from peers (pinners) over iroh before the public URL origin.
    pub discovery: Arc<content_store::discovery::ContentDiscovery>,
    pub p2p_node: Arc<Mutex<Option<P2pNode>>>,
}

impl AppState {
    // ─── active-profile accessors ───────────────────────────────────

    /// Identifier of the currently-active profile, if any.
    pub fn active_id(&self) -> Option<ProfileId> {
        self.active
            .read()
            .expect("active profile lock poisoned")
            .as_ref()
            .map(|a| a.id.clone())
    }

    /// Path bundle for the active profile, or `Err` when none is unlocked.
    pub fn active_paths(&self) -> Result<ProfilePaths, String> {
        self.active
            .read()
            .map_err(|e| e.to_string())?
            .as_ref()
            .map(|a| a.paths.clone())
            .ok_or_else(|| "no active profile".to_string())
    }

    pub fn vault_dir(&self) -> Result<PathBuf, String> {
        self.active_paths().map(|p| p.vault_dir)
    }

    pub fn db_path(&self) -> Result<PathBuf, String> {
        self.active_paths().map(|p| p.db_path)
    }

    pub fn plugins_dir(&self) -> Result<PathBuf, String> {
        self.active_paths().map(|p| p.plugins_dir)
    }

    pub fn video_cache_dir(&self) -> Result<PathBuf, String> {
        self.active_paths().map(|p| p.video_cache_dir)
    }

    pub fn iroh_dir(&self) -> Result<PathBuf, String> {
        self.active_paths().map(|p| p.iroh_dir)
    }

    /// Convenience accessor used by callers that want to fail fast when
    /// no profile is active. The singleton `content_node` itself is
    /// always present; this asserts that it has been wired up to a
    /// concrete profile's blob directory and started.
    pub async fn content_node_required(&self) -> Result<Arc<ContentNode>, String> {
        if self.active_id().is_none() {
            return Err("no active profile".to_string());
        }
        Ok(self.content_node.clone())
    }

    // ─── per-profile lifecycle ──────────────────────────────────────

    /// Bring a freshly-unlocked profile online: open its SQLCipher
    /// database, start its iroh node, install builtin plugins, and
    /// register the keystore. Idempotent if the profile is already
    /// active.
    pub async fn start_active_profile(
        &self,
        paths: ProfilePaths,
        keystore: Keystore,
    ) -> Result<(), String> {
        self.start_profile(paths, keystore, false).await
    }

    /// Initialize defaults only for profile creation and mnemonic restoration.
    pub(crate) async fn start_new_profile(
        &self,
        paths: ProfilePaths,
        keystore: Keystore,
    ) -> Result<(), String> {
        self.start_profile(paths, keystore, true).await
    }

    async fn start_profile(
        &self,
        paths: ProfilePaths,
        keystore: Keystore,
        initialize_defaults: bool,
    ) -> Result<(), String> {
        // Refuse to switch into a profile while another is active —
        // callers must stop the prior one first.
        {
            let guard = self.active.read().map_err(|e| e.to_string())?;
            if let Some(current) = guard.as_ref() {
                if current.id == paths.id {
                    log::debug!("profile {} already active", paths.id);
                    return Ok(());
                } else {
                    return Err(format!(
                        "profile {} is already active — lock it first",
                        current.id
                    ));
                }
            }
        }

        // 1. Open the encrypted DB and run migrations.
        let db_key = zeroize::Zeroizing::new(keystore.derive_db_key());
        self.open_database(&paths, &db_key, initialize_defaults)?;

        notifications::opens::prepare(&paths, &keystore).map_err(|e| e.to_string())?;

        // 2. Stash keystore in shared state so background workers see it.
        {
            let mut guard = self.keystore.lock().await;
            *guard = Some(keystore);
        }

        // Local family learning and handover need only the encrypted notebook.
        // Pairing starts its own transport when the learner opens the invite gate.
        if crypto::is_family_vault(&paths.vault_dir).map_err(|e| e.to_string())? {
            let pending = {
                let guard = self.db.lock().map_err(|e| e.to_string())?;
                let db = guard.as_ref().ok_or("notebook unavailable")?;
                db.conn()
                    .query_row(
                        "SELECT activation_state != 'active' FROM local_identity WHERE id=1",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(|e| e.to_string())?
            };
            if pending {
                self.publish_active_profile(paths, true)?;
                return Ok(());
            }
        }

        // 3. Repoint and start the singleton iroh content node.
        self.content_node
            .set_data_dir(paths.iroh_dir.clone())
            .await
            .map_err(|e| e.to_string())?;
        let (node_enc_key, content_key) = {
            let ks = self.keystore.lock().await;
            let k = ks.as_ref().ok_or("keystore vanished mid-start")?;
            (
                zeroize::Zeroizing::new(k.derive_node_key()),
                k.derive_content_key(),
            )
        };
        self.content_node.set_content_key(content_key).await;
        self.content_node
            .start(Some(&node_enc_key))
            .await
            .map_err(|e| format!("failed to start iroh content node: {e}"))?;
        log::info!("iroh content node started for profile {}", paths.id);

        // 4. Start iroh content discovery (gossip ingest) so cache-misses can be
        //    served from peers, then build the resolver wired to it (peer fetch
        //    first, public URL as last resort).
        if let (Some(gossip), Some(endpoint)) = (
            self.content_node.gossip().await,
            self.content_node.endpoint().await,
        ) {
            if let Err(e) = self.discovery.start_for_endpoint(&gossip, &endpoint).await {
                log::warn!("content discovery gossip start failed: {e}");
            }
        }
        match HttpClient::with_defaults() {
            Ok(http) => {
                let r = ContentResolver::with_discovery(
                    self.content_node.clone(),
                    http,
                    self.db.clone(),
                    self.discovery.clone(),
                );
                *self.resolver.lock().await = Some(r);
            }
            Err(e) => log::error!("failed to create HTTP content client: {e}"),
        }

        // Offer this device's stored plugin files to peers (plugins::sharing).
        match plugins::files::DeviceStore::open(&self.app_data_dir) {
            Ok(store) => {
                plugins::sharing::set_device_store(store.clone());
                let node = self.content_node.clone();
                let discovery = self.discovery.clone();
                self.profile_operations
                    .spawn_job(ProfileJob::PluginFileOffer, async move {
                        plugins::sharing::offer_all_stored(&node, &discovery, &store).await;
                    })
                    .await;
            }
            Err(e) => log::warn!("plugin file store unavailable for sharing: {e}"),
        }

        // 5. Best-effort startup eviction.
        let result = content_store::storage::maybe_evict(&self.content_node, &self.db).await;
        if result.blobs_evicted > 0 {
            log::info!(
                "startup eviction: freed {} bytes from {} blobs",
                result.bytes_freed,
                result.blobs_evicted
            );
        }

        // 6. Backfill pins for older DBs.
        if let Ok(guard) = self.db.lock() {
            if let Some(db) = guard.as_ref() {
                content_store::storage::backfill_pins(db.conn());
            }
        }

        // 6b. Recompute derived skill states on unlock. Confidence decays with
        // time, but recompute otherwise only runs after a passing assessment,
        // so without this a learner's displayed confidence would be frozen at
        // their last credential. Running it here means every app open reflects
        // the current decay, and records a dated history snapshot. Best-effort.
        if let Ok(guard) = self.db.lock() {
            if let Some(db) = guard.as_ref() {
                let now = crate::clock::now_rfc3339();
                match crate::aggregation::store::recompute_all_impl(db.conn(), &now) {
                    Ok(n) if n > 0 => log::info!("recomputed {n} derived skill states on unlock"),
                    Ok(_) => {}
                    Err(e) => log::warn!("skill-state recompute on unlock failed: {e}"),
                }
            }
        }

        // 6c. Package cache: clear what an interrupted import or extraction
        // left behind, then drop extracted files not launched within the idle
        // period. Archives are kept. Runs before commands are admitted, so no
        // extraction is under way. Best-effort.
        let package_dirs = packages::PackageDirs::for_profile(&paths);
        match package_dirs
            .ensure()
            .map_err(packages::PackageError::from)
            .and_then(|()| packages::clear_scratch(&package_dirs))
        {
            Ok(()) => match packages::drop_idle(&*self.db, &package_dirs, chrono::Utc::now()).await
            {
                Ok(dropped) if !dropped.is_empty() => {
                    log::info!("dropped extracted files of {} idle packages", dropped.len())
                }
                Ok(_) => {}
                Err(e) => log::warn!("package idle check failed: {e}"),
            },
            Err(e) => log::warn!("package cache cleanup failed: {e}"),
        }
        // Draft archives a cancelled or replaced pick in the editor left.
        match packages::sweep_unused_drafts(&*self.db, &package_dirs).await {
            Ok(swept) if !swept.is_empty() => {
                log::info!("removed {} unused draft packages", swept.len())
            }
            Ok(_) => {}
            Err(e) => log::warn!("unused draft sweep failed: {e}"),
        }

        // 6d. Cache the profile's DID, which learning records name the
        // learner by and readers without the keystore look up. Best-effort.
        match credentials::issuer::Issuer::from_keystore(&self.keystore).await {
            Ok(issuer) => {
                if let Ok(guard) = self.db.lock() {
                    if let Some(db) = guard.as_ref() {
                        if let Err(e) = settings::SettingsStore::set(
                            db.conn(),
                            settings::registry::keys::IDENTITY_LOCAL_DID,
                            issuer.did().as_str().to_string(),
                        ) {
                            log::warn!("caching the profile DID failed: {e}");
                        }
                    }
                }
            }
            Err(e) => log::warn!("profile DID unavailable at start: {e}"),
        }

        self.start_registry_refresh().await;
        self.start_record_sender().await;
        commands::discussions::start_relay(self).await?;
        tutoring::presence::start(self).await?;

        {
            let _guard = self.db.lock().map_err(|_| "storage_error".to_string())?;
            self.studio.activate();
        }
        self.publish_active_profile(paths, false)
    }

    fn publish_active_profile(
        &self,
        paths: ProfilePaths,
        offline_family_session: bool,
    ) -> Result<(), String> {
        let activation = {
            let guard = self.db.lock().map_err(|e| e.to_string())?;
            guard.as_ref().map(db::Database::activation)
        }
        .unwrap_or_default();
        log::info!("profile {} initialized", paths.id);
        let profile = ActiveProfile {
            id: paths.id.clone(),
            paths,
            offline_family_session,
            activation,
        };
        *self.active.write().map_err(|e| e.to_string())? = Some(profile);
        self.renew_activation()
    }

    /// Makes sure the state commands are admitted by is known, after writing
    /// the profile's identity outside the executor.
    pub(crate) fn renew_activation(&self) -> Result<(), String> {
        if let Some(db) = self.db.lock().map_err(|e| e.to_string())?.as_ref() {
            db.renew_activation();
        }
        Ok(())
    }

    /// Sends learning records to the learner's record destinations while the
    /// profile is open. Fenced like the registry refresh: the job starts
    /// before admission opens and is joined by profile cleanup.
    async fn start_record_sender(&self) {
        let db = p2p::inbound::InboundDatabase::pin_on_first_use(
            self.db_executor.clone(),
            self.profile_operations.clone(),
        );
        self.profile_operations
            .spawn_job(
                ProfileJob::RecordSender,
                record_sending::destinations::run(db, self.keystore.clone()),
            )
            .await;
    }

    async fn start_registry_refresh(&self) {
        // This job starts during profile startup, before admission opens, so
        // its database work is fenced to the first session it is admitted
        // under; profile cleanup joins it before any later session exists.
        let registry_db = p2p::inbound::InboundDatabase::pin_on_first_use(
            self.db_executor.clone(),
            self.profile_operations.clone(),
        );
        let ledger_factory = |settings: &p2p::registry_chain::RefreshSettings| {
            if settings.endpoints.is_empty() {
                return None;
            }
            cardano::ledger::from_endpoints(settings.endpoints.clone()).ok()
        };
        self.profile_operations
            .spawn_job(
                ProfileJob::RegistryRefresh,
                p2p::registry_chain::refresh_loop(
                    registry_db,
                    cardano::stake_pubkey::Network::Preprod,
                    ledger_factory,
                ),
            )
            .await;
    }

    /// Tear down the active profile's resources. Safe to call when no
    /// profile is active (becomes a no-op).
    pub async fn stop_active_profile(&self) -> Result<(), String> {
        let _broker_gate = self.studio.broker_gate.write().await;
        {
            let _guard = self.db.lock().map_err(|_| "storage_error".to_string())?;
            self.studio.invalidate();
        }
        // Chat answers hold the profile lease and stop when it closes; asking
        // them first lets each record itself as cancelled.
        self.ai_chat.cancel_all();
        #[cfg(all(desktop, unix))]
        {
            commands::studio_mcp::close(self).await;
            commands::studio_mcp::remove_connection_files(&self.app_data_dir);
        }
        // Revoke active-profile access immediately, but retain the path needed
        // to purge plaintext asset-protocol material after native media users
        // have stopped.
        let active_paths = self
            .active
            .write()
            .map_err(|e| e.to_string())?
            .take()
            .map(|profile| profile.paths);
        let mut errors = Vec::new();
        // 0. Drop any Sentinel evidence staged but never consented to. It has
        // not been written anywhere, and it must not survive into the next
        // profile's session — see `sentinel::evidence`.
        self.evidence_staging.clear_all();
        // Camera and microphone consent was this profile's.
        media_grants::revoke();
        // Package launches belong to this profile's session; their prefixes
        // must not serve anything once it ends.
        self.package_launches.close_all();
        // Extractions under way for this profile stop and remove what they
        // wrote; the next launch extracts again.
        if let Some(paths) = active_paths.as_ref() {
            packages::stop_extractions_under(&paths.package_cache_dir).await;
        }
        // cmi5 endpoints go with them; a session left open is abandoned at
        // the attempt's next launch.
        self.cmi5_sessions.close_all();
        self.package_previews.clear();

        // Seeding can write through the shared DB/content handles. Join it
        // before either resource can be closed or repointed at another user.
        self.profile_operations.stop_jobs().await;

        // Admission has drained and profile jobs have joined. Independent
        // services can stop together. Join every branch even on failure before
        // purging media, closing the content store or dropping the database.
        let (tutoring, (), (), ()) = tokio::join!(
            self.tutoring.shutdown(),
            async {
                let mut guard = self.p2p_node.lock().await;
                if let Some(mut node) = guard.take() {
                    node.shutdown().await;
                }
            },
            self.discovery.stop(),
            self.classroom.clear_subscriptions(),
        );
        if let Err(error) = tutoring {
            errors.push(format!("tutoring shutdown failed: {error}"));
        }

        if let Some(paths) = active_paths {
            if let Err(error) = paths.clear_video_cache() {
                errors.push(format!("media cache cleanup failed: {error}"));
            }
        }

        // 2. Stop iroh + clear its content key. The singleton instance
        // is preserved; `set_data_dir` repoints it on the next unlock.
        match self.content_node.shutdown().await {
            Ok(()) | Err(content_store::node::NodeError::NotRunning) => {}
            Err(e) => errors.push(format!("iroh shutdown failed: {e}")),
        }
        self.content_node.clear_content_key().await;

        // 3. Drop resolver (holds Arc<ContentNode>).
        {
            let mut guard = self.resolver.lock().await;
            *guard = None;
        }

        // 4. Lock keystore — zeroizes the in-memory password.
        {
            let mut guard = self.keystore.lock().await;
            if let Some(ks) = guard.as_mut() {
                match ks.clear_secrets() {
                    Ok(()) => *guard = None,
                    Err(e) => errors.push(format!("keystore lock failed: {e}")),
                }
            }
        }

        // 5. Close DB, once the next profile can see council records that
        // arrived here in the background.
        {
            let mut guard = self.db.lock().map_err(|e| e.to_string())?;
            if let Some(db) = guard.as_ref() {
                let now = chrono::Utc::now().timestamp();
                if let Err(e) = council::refresh(db.conn(), &self.app_data_dir, now) {
                    log::warn!("councils: refresh on lock failed: {e}");
                }
            }
            *guard = None;
        }

        if errors.is_empty() {
            log::info!("active profile stopped");
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Open the encrypted database for the given profile.
    ///
    /// Runs migrations and installs bundled taxonomy, banks, and global plugins.
    /// Profile commands install owned demo courses after identity initialization.
    fn open_database(
        &self,
        paths: &ProfilePaths,
        db_key: &[u8; 32],
        initialize_defaults: bool,
    ) -> Result<(), String> {
        {
            let guard = self.db.lock().map_err(|e| e.to_string())?;
            if guard.is_some() {
                return Err(
                    "profile database is already open — finish locking before retrying".to_string(),
                );
            }
        }

        // Pre-launch: no legacy plaintext DBs exist in the wild. SQLCipher is the
        // only supported on-disk format. If we ever see a plaintext file, refuse
        // to touch it — silent deletion would lose data, silent open as encrypted
        // would corrupt the keystore mapping. Surface the error and let the user
        // (or `alexandria db reset`) deal with it explicitly.
        if Database::is_plaintext(&paths.db_path) {
            return Err(format!(
                "refusing to open: {} is an unencrypted SQLite database. \
                 This build only supports SQLCipher-encrypted profiles. \
                 Move or delete the file and run onboarding again.",
                paths.db_path.display()
            ));
        }

        let database = Database::open_encrypted(&paths.db_path, db_key)
            .map_err(|e| format!("failed to open encrypted database: {e}"))?;
        database
            .run_migrations()
            .map_err(|e| format!("database migrations failed: {e}"))?;

        let profile = network_profile::embedded_preprod().map_err(|error| error.to_string())?;
        domain::safety::appointment::retire_outside_policy(database.conn(), profile)
            .map_err(|e| e.to_string())?;
        if initialize_defaults {
            let owner = self
                .profile_manager
                .get(&paths.id)
                .ok_or_else(|| "new profile is missing from the profile index".to_string())?;
            if owner.network_id != profile.network_id {
                return Err(
                    "new profile network does not match the bundled governance anchor".into(),
                );
            }
            crate::db::governance_genesis::pin_default_genesis(database.conn(), profile)?;
        }

        // Expire Sentinel appeal evidence whose window has closed. Done on
        // unlock rather than only on a timer, so evidence expires on schedule
        // even when the app has been shut for the whole window — the deadline
        // is an absolute timestamp, not elapsed uptime.
        {
            let now = crate::clock::now_rfc3339();
            match crate::sentinel::evidence::purge_expired(database.conn(), &now) {
                Ok(n) if n > 0 => log::info!("sentinel evidence: purged {n} expired row(s)"),
                Ok(_) => {}
                Err(e) => log::warn!("sentinel evidence: purge failed: {e}"),
            }
        }

        // A tombstone of a deleted record is needed only while something can
        // still report an event under its registration.
        match crate::learning_records::sweep_tombstones(database.conn()) {
            Ok(n) if n > 0 => log::info!("learning records: swept {n} tombstone(s)"),
            Ok(_) => {}
            Err(e) => log::warn!("learning records: tombstone sweep failed: {e}"),
        }

        // A profile must not activate under a bootstrap trust document that
        // fails the network profile's pinned verifier configuration.
        let seeded = crate::p2p::registry::load_embedded_bootstrap(database.conn())
            .map_err(|e| format!("stake-pubkey registry bootstrap is invalid: {e}"))?;
        if seeded > 0 {
            log::info!("stake-pubkey registry: seeded {seeded} rows from bootstrap");
        }

        // Install the labelled built-in taxonomy, goal templates and question
        // banks. No personas, credentials, courses or governance rows are
        // created, and nothing is downloaded. The same in every build: a
        // development build used to install the taxonomy alone and leave the
        // banks to Settings → Developer → Test data, which made a fresh
        // debug-build profile say "no assessment available" until somebody
        // remembered — a step a demo operator must never have to remember.
        crate::db::bundled::install_bundled_data(database.conn())
            .map_err(|e| format!("bundled data install failed: {e}"))?;

        // Council decisions another profile on this device signed since this
        // one was last open, so its skill map and pass marks start current.
        if let Err(e) = council::refresh(
            database.conn(),
            &self.app_data_dir,
            chrono::Utc::now().timestamp(),
        ) {
            log::warn!("councils: refresh on unlock failed: {e}");
        }

        {
            let mut guard = self.db.lock().map_err(|e| e.to_string())?;
            *guard = Some(database);
        }
        log::info!("encrypted database opened for profile {}", paths.id);

        {
            let guard = self.db.lock().map_err(|e| e.to_string())?;
            if let Some(db) = guard.as_ref() {
                match plugins::files::DeviceStore::open(&self.app_data_dir) {
                    Ok(store) => {
                        let stats = plugins::builtins::install_all(db, &paths.plugins_dir, &store);
                        log::info!(
                            "builtin plugins: installed={} failed={}",
                            stats.installed,
                            stats.failed
                        );
                        commands::plugins::release_unused_plugins(db, &store);
                    }
                    Err(e) => log::error!("builtin plugins: plugin file store unavailable: {e}"),
                }

                // Tutoring presence reconciles after reconnecting; a profile
                // restart alone must not end a room that peers still occupy.
                if let Err(e) = db.conn().execute(
                    "UPDATE classroom_calls SET status = 'ended', ended_at = datetime('now') WHERE status = 'active'",
                    [],
                ) {
                    log::warn!("classroom: failed to clean up orphaned calls: {e}");
                }
            }
        }

        Ok(())
    }
}

/// Initialize `ndk_context` with the JVM and Application context as soon as
/// this native library loads.
///
/// Tauri's Android entry (`TauriActivity` → wry) does not initialize
/// `ndk_context`, and `android-activity` — which normally would — is bypassed.
/// Left uninitialized, iroh's internal `DnsResolver::new()` calls (net_report,
/// the relay actor) read Android system DNS through `ndk_context` on a tokio
/// worker right after wallet unlock and panic with "android context was not
/// initialized"; under `panic = "abort"` that aborts the process.
///
/// `JNI_OnLoad` runs once, on library load, before any app code — well before
/// the P2P node starts — so the context is ready when the resolver needs it.
/// The Application context is fetched via `ActivityThread.currentApplication()`
/// (valid from any thread once the process's Application object exists) and
/// held in a leaked global ref so the pointer stays valid for the process's
/// lifetime, as `ndk_context` requires.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn JNI_OnLoad(vm: jni::JavaVM, _reserved: *mut std::ffi::c_void) -> jni::sys::jint {
    let initialized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let vm_ptr = vm.get_java_vm_pointer() as *mut std::ffi::c_void;
        let mut env = vm.attach_current_thread().map_err(|_| ())?;
        let app = env
            .call_static_method(
                "android/app/ActivityThread",
                "currentApplication",
                "()Landroid/app/Application;",
                &[],
            )
            .and_then(|v| v.l())
            .map_err(|_| ())?;
        if app.is_null() {
            return Err(());
        }
        let global = env.new_global_ref(&app).map_err(|_| ())?;
        let ctx_ptr = global.as_raw() as *mut std::ffi::c_void;
        // SAFETY: `vm_ptr` is the process JavaVM (valid for the process
        // lifetime) and `ctx_ptr` refers to a global ref deliberately leaked
        // below. JNI invokes JNI_OnLoad once; a duplicate initialization panic
        // is contained by the outer FFI boundary and reported as JNI_ERR.
        unsafe { ndk_context::initialize_android_context(vm_ptr, ctx_ptr) };
        std::mem::forget(global);
        Ok(())
    }));

    match initialized {
        Ok(Ok(())) => jni::sys::JNI_VERSION_1_6,
        Ok(Err(())) | Err(_) => jni::sys::JNI_ERR,
    }
}

/// Installs the process-wide `rustls` crypto provider (`aws-lc-rs`, with
/// `X25519MLKEM768` preferred first) for HTTPS clients (`reqwest`) and any
/// other consumer of the default provider. Safe to call more than once.
pub fn install_tls_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
}

/// What was withdrawn on this device and others still hold: applications,
/// stopped shares, organisation grants and record stores. Runs in any state
/// the profile is in, because a guardian can withdraw as they leave.
async fn take_back_pass(
    app: &tauri::AppHandle,
    lease: &profile::scope::ProfileLease,
    operations: &profile::operations::ProfileOperations,
) {
    let state = app.state::<AppState>();
    let applications = applications::Ctx::new(
        &state.db_executor,
        lease,
        db::executor::DatabaseWorkload::Background,
    );
    if let Err(e) = applications::take_back(applications).await {
        log::debug!("withdrawn applications: {e}");
    }
    let records = p2p::inbound::InboundDatabase::pinned(
        state.db_executor.clone(),
        operations.clone(),
        lease.session_id().clone(),
    );
    if let Err(e) = record_sending::destinations::take_back(&records, &state.keystore).await {
        log::debug!("withdrawn record destinations: {e}");
    }
    let state = profile::scope::ProfileState::under(state, lease.clone());
    if let Err(e) = commands::organisations::finish_withdrawn(&state).await {
        log::debug!("withdrawn grants: {e}");
    }
}

/// Help requests and the guardian link, which work while a profile waits for
/// its guardian as well as after.
async fn family_pass(
    app: &tauri::AppHandle,
    executor: &db::executor::DatabaseExecutor,
    lease: &profile::scope::ProfileLease,
    node: &Arc<Mutex<Option<P2pNode>>>,
) {
    let _ = commands::safety::check_routes(executor, lease, node).await;
    if let Ok(profile) = network_profile::embedded_preprod() {
        let state = app.state::<AppState>();
        let _ = commands::safety::sync(
            executor,
            lease,
            node,
            commands::p2p::profile_transport_identity(&state),
            profile,
        )
        .await;
    }

    // Wards push activity to their guardians, guardians pull from wards, and
    // pending link exchanges retry. No-op without guardian links.
    match commands::guardian::guardian_sync_all(
        executor,
        lease,
        db::executor::DatabaseWorkload::Background,
        node,
    )
    .await
    {
        Ok(rows) if rows > 0 => log::info!("guardian-sync: exchanged {rows} row(s)"),
        Ok(_) => {}
        Err(e) => log::debug!("guardian-sync: {e}"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_tls_provider();

    // Load a local `.env` if present (dev convenience) so config like
    // ALEXANDRIA_CHAIN_ENDPOINT is picked up by `resolve_endpoints`.
    // No-op in a packaged build with no `.env`.
    let _ = dotenvy::dotenv();

    // Bridge tracing → log so that tracing events from iroh / the live crate
    // are forwarded to tauri_plugin_log and become visible in the console.
    // We install a tracing Subscriber that converts tracing events into
    // log::log!() calls.  tauri_plugin_log then picks those up as normal
    // `log` crate records.
    use tracing_log::NormalizeEvent;
    struct TracingToLog;
    impl tracing::Subscriber for TracingToLog {
        fn enabled(&self, _meta: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _attrs: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let normalized = event.normalized_metadata();
            let meta = normalized.as_ref().unwrap_or_else(|| event.metadata());
            let level = match *meta.level() {
                tracing::Level::ERROR => log::Level::Error,
                tracing::Level::WARN => log::Level::Warn,
                tracing::Level::INFO => log::Level::Info,
                tracing::Level::DEBUG => log::Level::Debug,
                tracing::Level::TRACE => log::Level::Trace,
            };
            // Format the event message + fields
            struct Visitor(String);
            impl tracing::field::Visit for Visitor {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message" {
                        self.0.push_str(&format!("{:?}", value));
                    } else {
                        if !self.0.is_empty() {
                            self.0.push(' ');
                        }
                        self.0.push_str(&format!("{}={:?}", field.name(), value));
                    }
                }
            }
            let mut visitor = Visitor(String::new());
            event.record(&mut visitor);
            log::log!(target: meta.target(), level, "{}", visitor.0);

            // Also write live-crate / moq-media diagnostic events to diag.log
            // so they appear in the in-app diagnostics modal alongside our own logs.
            let target = meta.target();
            if matches!(
                *meta.level(),
                tracing::Level::ERROR | tracing::Level::WARN | tracing::Level::INFO
            ) && (target.starts_with("moq_media")
                || target.starts_with("live")
                || target.starts_with("hang")
                || target.starts_with("moq_lite"))
            {
                crate::diag::log(&format!("[{target}] {}", visitor.0));
            }
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }
    tracing::subscriber::set_global_default(TracingToLog).ok();

    let context = app_context();
    let gate = command_gate::CommandGate::new(context.config());

    let builder = tauri::Builder::default().on_window_event(|window, event| {
        use tauri::Emitter;
        match event {
            // Native app-focus signal for Sentinel: when the assessment
            // window loses focus, report which OS app took the
            // foreground (webview can't see this). Emitted to the
            // frontend, which folds it into the integrity snapshot.
            tauri::WindowEvent::Focused(focused) => {
                let app = if *focused {
                    None
                } else {
                    crate::sentinel::active_app::frontmost_app()
                };
                let _ = window.emit(
                    "sentinel://focus",
                    serde_json::json!({ "focused": *focused, "app": app }),
                );
            }
            // Display-topology nudge: a window that moved to another
            // monitor or changed scale factor is the moment to resample
            // `sentinel_display_topology` instead of waiting for the next
            // snapshot window. The frontend debounces drags.
            tauri::WindowEvent::Moved(_) => {
                let _ = window.emit(
                    "sentinel://display",
                    serde_json::json!({ "reason": "moved" }),
                );
            }
            tauri::WindowEvent::ScaleFactorChanged { .. } => {
                let _ = window.emit(
                    "sentinel://display",
                    serde_json::json!({ "reason": "scale_changed" }),
                );
            }
            // A suspended app's listening sockets may be reclaimed (iOS):
            // bring every open cmi5 session's endpoint back on its port.
            // `Suspended` also fires for a call banner or control centre, so
            // nothing is closed there.
            #[cfg(mobile)]
            tauri::WindowEvent::Resumed => {
                commands::package_cmi5::revive_endpoints(window.app_handle().clone());
            }
            _ => {}
        }
    });

    // Single-instance handling is desktop-only.
    #[cfg(desktop)]
    let builder = builder
        // Single-instance MUST be the first plugin registered. With the
        // `deep-link` feature it re-emits an OnOpenUrl when a second launch
        // carries an `alexandria://` URL (how Windows/Linux deliver deep
        // links); here we just surface the already-running window.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }));

    // Haptics run on iOS only (a success tap on lesson completion and a
    // selection tick on tab change; `src/composables/useHaptics.ts`). The
    // plugin's Android success pattern ignores the system Touch feedback
    // setting, so Android does not load it.
    #[cfg(target_os = "ios")]
    let builder = builder.plugin(tauri_plugin_haptics::init());

    // macOS uses the system menu bar. Windows and Linux use the in-app
    // navigation without adding a native menu strip to the window.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(|handle| {
        // Diagnostics are entered explicitly in-app and are deliberately
        // absent from the normal release menu.
        let menu = tauri::menu::Menu::default(handle)?;

        // Drop the empty Help submenu on macOS.
        //
        // Tauri's default menu builds a Help submenu whose only item —
        // About — is `#[cfg(not(target_os = "macos"))]`, because macOS puts
        // About in the app menu. So on macOS it renders an empty menu whose
        // sole effect is that AppKit attaches its search field to it and
        // claims Cmd+Shift+/ system-wide. That is the chord for Cmd+?,
        // which the in-app keyboard shortcut sheet is bound to, and the OS
        // wins before the webview ever sees the key.
        //
        // Removing a menu with nothing in it costs no functionality and
        // hands the chord back to the app.
        if let Some(help) = menu.get(tauri::menu::HELP_SUBMENU_ID) {
            menu.remove(&help)?;
        }

        Ok(menu)
    });

    builder
        .setup(|app| {
            // Watch the connection's cost from launch (iOS reports it by
            // callback), so download and sharing decisions have an answer.
            net::start();

            // Initialize logging (always enabled so we can diagnose mobile crashes)
            //
            // The defaults are unusable for diagnosis: tauri-plugin-log caps a
            // log file at 40 KB and keeps one rotation, so roughly 80 KB of
            // history total. A connected session fills that in minutes, and by
            // the time anyone reports a problem the lines that explain it have
            // already been rotated away.
            //
            // Per-module levels matter as much as the size. The transport
            // crates narrate every unreachable host and every stray datagram
            // at WARN, which is noise the user cannot act on, and it competes
            // for the same file as the events that actually explain a failure.
            // Raising the ceiling without quietening those would just buy more
            // room for them.
            app.handle().plugin(
                tauri_plugin_log::Builder::default()
                    .level(log::LevelFilter::Info)
                    // Our own crates keep their detail.
                    .level_for("app_lib", log::LevelFilter::Debug)
                    .level_for("alexandria_verify", log::LevelFilter::Debug)
                    // Transport chatter: errors only.
                    .level_for("quinn_udp", log::LevelFilter::Error)
                    .level_for("quinn_proto", log::LevelFilter::Error)
                    .level_for("iroh_quinn_udp", log::LevelFilter::Error)
                    .level_for("iroh_quinn_proto", log::LevelFilter::Error)
                    .level_for("netdev", log::LevelFilter::Error)
                    .level_for("libp2p_quic", log::LevelFilter::Warn)
                    .level_for("libp2p_tcp", log::LevelFilter::Warn)
                    .level_for("hickory_proto", log::LevelFilter::Error)
                    .level_for("hickory_resolver", log::LevelFilter::Error)
                    .max_file_size(5_000_000)
                    .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                    .build(),
            )?;

            // The main window starts hidden; give it the theme background
            // and arm the fallback that shows it if the frontend cannot. The
            // iOS webview takes the launch screen's colour instead.
            #[cfg(any(desktop, target_os = "ios"))]
            launch_window::install(app.handle());

            // If the user installed the CLI, keep its symlink pointing at this
            // build. Repair only — never creates a link the user did not ask
            // for. See commands::cli_install.
            #[cfg(desktop)]
            commands::cli_install::refresh_link_if_installed();

            // Deep links (`alexandria://…` + https app-links) are consumed on
            // the frontend via the plugin's JS `onOpenUrl`/`getCurrent` API,
            // which parses + routes them and queues until a profile unlocks
            // (see `src/deeplink/`). In dev the app isn't installed, so the OS
            // has no scheme association — register it at runtime so
            // `open alexandria://…` reaches this instance. Release installs
            // register the scheme via the app bundle.
            #[cfg(all(desktop, debug_assertions))]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let _ = app.deep_link().register_all();
            }

            // Initialize app-data dir + diagnostic logger.
            //
            // `ALEXANDRIA_DATA_DIR` overrides the OS app-data location. This
            // lets several instances run side by side on one host with fully
            // isolated vaults / DBs / P2P identities — used for local
            // cross-device testing (e.g. a "child" and a "parent" instance
            // that pair over LAN mDNS). Desktop-only; ignored on mobile.
            let app_dir = match std::env::var_os("ALEXANDRIA_DATA_DIR") {
                Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir),
                _ => app
                    .path()
                    .app_data_dir()
                    .expect("failed to resolve app data directory"),
            };
            profile::at_rest::prepare(&app_dir).expect("failed to create app data directory");

            diag::init(&app_dir);
            diag::install_panic_hook();
            diag::log("app setup started");
            diag::log("app data directory resolved");

            let network_profile = network_profile::embedded_preprod()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            network_profile
                .verify_embedded_resources()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            diag::log(&format!(
                "network profile validated: {} revision {}",
                network_profile.network_id, network_profile.profile_revision
            ));

            // Profile data this build refuses (an older index version, or a
            // profile bound to another network) opens blocked rather than
            // failing: the frontend shows it and lets the user move it aside.
            let profile_manager = Arc::new(
                profile::ProfileManager::open_for_app(&app_dir)
                    .expect("failed to open profile manager"),
            );
            if let Some(reason) = profile_manager.incompatible_data() {
                log::error!("{reason}");
                diag::log(&format!("incompatible profile data: {reason}"));
            }

            // The pre-profile single-vault layout is unsupported. It is never
            // migrated, converted or deleted: report it and continue into
            // onboarding, leaving the old files available to copy out by hand.
            let legacy_entries = profile::legacy_layout::detect(&app_dir);
            if !legacy_entries.is_empty() {
                let report = profile::legacy_layout::report(&legacy_entries);
                log::error!("{report}");
                diag::log(&report);
            }

            // Per-profile resources start empty — populated when a
            // profile is unlocked via `start_active_profile`.
            let db: Arc<std::sync::Mutex<Option<Database>>> = Arc::new(std::sync::Mutex::new(None));
            let db_executor = db::executor::DatabaseExecutor::new(db.clone());
            let keystore: Arc<Mutex<Option<Keystore>>> = Arc::new(Mutex::new(None));
            // Singleton iroh node — initialized to a sentinel path inside
            // app_dir/iroh-staging. The real per-profile blob directory is
            // installed by `start_active_profile` before the first start.
            let content_node = Arc::new(ContentNode::new(&app_dir.join("iroh-staging")));
            let resolver: Arc<Mutex<Option<ContentResolver>>> = Arc::new(Mutex::new(None));
            let discovery = Arc::new(content_store::discovery::ContentDiscovery::new());
            let p2p_node: Arc<Mutex<Option<P2pNode>>> = Arc::new(Mutex::new(None));
            let active: Arc<std::sync::RwLock<Option<ActiveProfile>>> =
                Arc::new(std::sync::RwLock::new(None));
            let profile_operations = profile::operations::ProfileOperations::default();

            // Spawn on-chain queue processor (runs every 60s). Uses the
            // network profile's chain providers or a device/env endpoint
            // override when configured.
            {
                let db_for_queue = db.clone();
                let db_executor_for_queue = db_executor.clone();
                let ks_for_queue = keystore.clone();
                let node_for_sync = p2p_node.clone();
                let operations_for_queue = profile_operations.clone();
                let app_for_notifications = app.handle().clone();
                diag::log("spawning on-chain queue processor");
                jobs::spawn_app_job(jobs::AppJob::ProfilePass, async move {
                    // Wait for app to fully initialize before processing
                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;

                    loop {
                        let lease = operations_for_queue
                            .session()
                            .and_then(|session| operations_for_queue.admit(&session).ok());
                        let Some(lease) = lease else {
                            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                            continue;
                        };
                        let guardian_lease = lease.clone();
                        let chain_lease = lease.clone();
                        // What this pass records is announced to this
                        // session only; a switch in between drops it.
                        let session = lease.session_id().to_owned();
                        // This pass contains cancellation-safe provider/P2P
                        // awaits and synchronous local transactions, not detached
                        // blocking jobs. Stop on lock before releasing its lease;
                        // signed transactions already have durable checkpoints.
                        let completed = lease
                            .run_until_closed(async {
                                take_back_pass(
                                    &app_for_notifications,
                                    &guardian_lease,
                                    &operations_for_queue,
                                )
                                .await;
                                // A profile waiting for its guardian (or one
                                // that cannot be read) keeps only its guardian
                                // link and help requests going.
                                let permit = outbound::permit_on(
                                    &db_executor_for_queue,
                                    guardian_lease.clone(),
                                    db::executor::DatabaseWorkload::Background,
                                    outbound::Purpose::Account,
                                )
                                .await;
                                let Ok(permit) = permit else {
                                    family_pass(
                                        &app_for_notifications,
                                        &db_executor_for_queue,
                                        &guardian_lease,
                                        &node_for_sync,
                                    )
                                    .await;
                                    return;
                                };

                                // Resolve chain endpoints fresh each tick from
                                // the active profile's `cardano.chain_endpoint`
                                // override, `ALEXANDRIA_CHAIN_ENDPOINT`, or the
                                // network profile's `chain_providers`.
                                let endpoints = {
                                    let guard = db_for_queue.lock().ok();
                                    let conn = guard
                                        .as_deref()
                                        .and_then(|opt| opt.as_ref())
                                        .map(|db| db.conn());
                                    cardano::chain_http::resolve_endpoints(conn)
                                };
                                let chain_client = if endpoints.is_empty() {
                                    None
                                } else {
                                    match cardano::ledger::from_endpoints(endpoints) {
                                        Ok(client) => Some(client),
                                        Err(error) => {
                                            log::warn!("chain client: {error}");
                                            None
                                        }
                                    }
                                };

                                // Derive wallet from the unlocked keystore.
                                let wallet: Option<crypto::wallet::Wallet> = {
                                    let guard = ks_for_queue.lock().await;
                                    guard.as_ref().and_then(|ks| {
                                        ks.retrieve_mnemonic().ok().and_then(|m| {
                                            crypto::wallet::wallet_from_mnemonic(&m).ok()
                                        })
                                    })
                                };

                                // One issuer for the passes below that sign.
                                let issuer = wallet.as_ref().map(credentials::Issuer::from_wallet);

                                // Chain submission/recovery database phases run as
                                // background-lane executor jobs. The journal owns a
                                // lease clone that is released with this pass.
                                let chain_journal = cardano::submission::Journal::new(
                                    db_executor_for_queue.clone(),
                                    chain_lease,
                                    db::executor::DatabaseWorkload::Background,
                                );
                                if let Some(client) = chain_client.as_ref() {
                                    if let Some(wallet) = wallet.as_ref() {
                                        if let Err(error) = cardano::completion_queue::tick(
                                            &chain_journal,
                                            client,
                                            wallet,
                                        )
                                        .await
                                        {
                                            log::debug!("completion queue: {error}");
                                        }
                                    }
                                    if let Err(error) =
                                        cardano::completion_recovery::tick(&chain_journal, client)
                                            .await
                                    {
                                        log::debug!("completion recovery: {error}");
                                    }

                                    // Credential anchors: batched Merkle roots, paid by the
                                    // network profile's anchor sponsor when one is deployed.
                                    let anchor_sponsor = network_profile::embedded_preprod()
                                        .ok()
                                        .and_then(|profile| profile.anchor_sponsor.clone());
                                    match cardano::anchor_queue::tick(
                                        &chain_journal,
                                        client,
                                        wallet.as_ref(),
                                        anchor_sponsor.as_ref(),
                                        &cardano::anchor_queue::BatchPolicy::default(),
                                        &clock::now_rfc3339(),
                                    )
                                    .await
                                    {
                                        Ok(n) if n > 0 => {
                                            log::info!("anchor queue: processed {n} items");
                                        }
                                        Err(e) => {
                                            log::debug!("anchor queue: {e}");
                                        }
                                        _ => {}
                                    }

                                    // Username claim batch anchoring (registry phase 3):
                                    // one metadata tx (label 1698) anchors up to 80
                                    // unanchored claims. Claims anchored before a later
                                    // error in the pass are committed and republish all
                                    // the same.
                                    let anchored = match cardano::username_anchor::tick(
                                        &chain_journal,
                                        client,
                                        wallet.as_ref(),
                                    )
                                    .await
                                    {
                                        Ok(anchored) => anchored,
                                        Err(stopped) => {
                                            log::debug!("username anchors: {stopped}");
                                            stopped.anchored
                                        }
                                    };
                                    if !anchored.is_empty() {
                                        log::info!(
                                            "username anchors: {} claims anchored",
                                            anchored.len()
                                        );
                                        // Republish enriched (tier 2) claims to the DHT.
                                        let node_guard = node_for_sync.lock().await;
                                        if let Some(node) = node_guard.as_ref() {
                                            for claim in anchored {
                                                if let Ok(payload) = serde_json::to_vec(&claim) {
                                                    let key =
                                                        crate::domain::username_claim::dht_key(
                                                            &claim.username,
                                                        );
                                                    let _ = node.put_dht_record(key, payload).await;
                                                }
                                            }
                                        }
                                    }

                                    // Completion-witness observer + auto-issuance pipeline.
                                    if let Some(learner) = issuer.as_ref() {
                                        if let Ok(policy_id_raw) =
                                            std::env::var("ALEXANDRIA_COMPLETION_POLICY_ID")
                                        {
                                            let policy_id = policy_id_raw.trim().to_string();
                                            if !policy_id.is_empty() {
                                                // Observer: takes the shared DB handle
                                                // so locks stay short across awaits.
                                                match cardano::completion::tick(
                                                    &db_for_queue,
                                                    client,
                                                    &policy_id,
                                                )
                                                .await
                                                {
                                                    Ok(n) if n > 0 => log::info!(
                                                        "completion observer: ingested {n} new mint(s)"
                                                    ),
                                                    Err(e) => {
                                                        log::debug!("completion observer: {e}")
                                                    }
                                                    _ => {}
                                                }
                                            }
                                        }

                                        // Auto-issuance over the ingested rows.
                                        let issuance = {
                                            let guard = db_for_queue.lock();
                                            match guard.as_deref() {
                                                Ok(Some(db)) => {
                                                    Some(credentials::auto::tick(db.conn(), learner))
                                                }
                                                _ => None,
                                            }
                                        };
                                        let issued_notifications = match issuance {
                                            Some(Ok(report)) => {
                                                if report.issued > 0 {
                                                    log::info!(
                                                        "auto-issuance: issued {} VC(s)",
                                                        report.issued,
                                                    );
                                                }
                                                if !report.errors.is_empty() {
                                                    log::warn!(
                                                        "auto-issuance: {} error(s): {:?}",
                                                        report.errors.len(),
                                                        report.errors
                                                    );
                                                }
                                                report.notifications
                                            }
                                            Some(Err(e)) => {
                                                log::debug!("auto-issuance: {e}");
                                                Vec::new()
                                            }
                                            None => Vec::new(),
                                        };
                                        // Each new credential is something to tell
                                        // the learner about.
                                        for recorded in issued_notifications {
                                            notifications::announce(
                                                &app_for_notifications,
                                                &session,
                                                &recorded,
                                            );
                                        }
                                    }
                                }

                                // Status lists changed but not yet signed, and
                                // signed lists a host has not yet seen. Every
                                // issuance site creates or changes a list; the
                                // commands that do so publish inline, and this
                                // pass catches the rest and any push that failed.
                                // Timed suspensions that have come due are
                                // lifted first, so the lists signed carry it.
                                if let Some(issuer) = issuer.as_ref() {
                                    let (signed, pending) = {
                                        let guard = db_for_queue.lock();
                                        match guard.as_deref() {
                                            Ok(Some(db)) => credentials::status_list::prepare(
                                                db.conn(),
                                                issuer,
                                                &crate::clock::now_rfc3339(),
                                            )
                                            .unwrap_or_else(|e| {
                                                log::warn!("status lists not signed: {e}");
                                                (Vec::new(), Vec::new())
                                            }),
                                            _ => (Vec::new(), Vec::new()),
                                        }
                                    };
                                    if let (false, Some(wallet)) =
                                        (signed.is_empty(), wallet.as_ref())
                                    {
                                        let node_guard = node_for_sync.lock().await;
                                        if let Some(node) = node_guard.as_ref() {
                                            p2p::vc_status::publish_documents(
                                                node, wallet, &signed,
                                            )
                                            .await;
                                        }
                                    }
                                    if !pending.is_empty() {
                                        let (accepted, errors) =
                                            credentials::status_list::push(&permit, &pending, issuer)
                                                .await;
                                        if !errors.is_empty() {
                                            log::debug!("status list publication: {errors:?}");
                                        }
                                        if !accepted.is_empty() {
                                            let guard = db_for_queue.lock();
                                            if let Ok(Some(db)) = guard.as_deref() {
                                                if let Err(e) =
                                                    credentials::status_list::mark_published(
                                                        db.conn(),
                                                        &accepted,
                                                    )
                                                {
                                                    log::warn!("status list publication: {e}");
                                                } else {
                                                    log::info!(
                                                        "status lists: published {}",
                                                        accepted.len()
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }

                                // Organisations the learner keeps in sync, and a
                                // listing they asked to keep current. Planned
                                // against the database, sent without holding it,
                                // recorded after. Unchanged records are skipped,
                                // so most passes send nothing.
                                if let Some(issuer) = issuer.as_ref() {
                                    let (signing_key, did) =
                                        (issuer.signing_keys(), issuer.did());
                                    let now = crate::clock::now_rfc3339();
                                    let now_unix = chrono::Utc::now().timestamp();
                                    let plan = {
                                        let guard = db_for_queue.lock();
                                        match guard.as_deref() {
                                            Ok(Some(db)) => {
                                                let grants = commands::organisations::plan_sync(
                                                    db.conn(),
                                                    signing_key,
                                                    did.as_str(),
                                                    now_unix,
                                                    &now,
                                                );
                                                let listing = commands::organisations::plan_listing(
                                                    db.conn(),
                                                    signing_key,
                                                    did.as_str(),
                                                    now_unix,
                                                    &now,
                                                );
                                                Some((grants, listing))
                                            }
                                            _ => None,
                                        }
                                    };
                                    if let Some((Ok((pending, _)), listing)) = plan {
                                        let results =
                                            commands::organisations::send_snapshots(&permit, &pending)
                                                .await;
                                        let listing_sent = match &listing {
                                            Ok(Some(planned)) => Some((
                                                planned.cloud_url.clone(),
                                                planned.digest.clone(),
                                                commands::organisations::send_listing(
                                                    &planned.permit,
                                                    &planned.cloud_url,
                                                    &planned.signed,
                                                )
                                                .await,
                                            )),
                                            _ => None,
                                        };
                                        let guard = db_for_queue.lock();
                                        if let Ok(Some(db)) = guard.as_deref() {
                                            match commands::organisations::record_sync(
                                                db.conn(),
                                                &pending,
                                                &results,
                                                now_unix,
                                            ) {
                                                Ok(r) if !r.failed.is_empty() => {
                                                    log::debug!("organisation sync: {:?}", r.failed)
                                                }
                                                Err(e) => log::warn!("organisation sync: {e}"),
                                                _ => {}
                                            }
                                            if let Some((url, digest, Ok(()))) = &listing_sent {
                                                let _ = commands::organisations::record_listing(
                                                    db.conn(),
                                                    url,
                                                    digest,
                                                    now_unix,
                                                );
                                            }
                                        }
                                    }
                                }

                                // Cross-device sync: when auto-sync is enabled,
                                // reconcile with every paired device. No-op if the
                                // toggle is off, no profile is unlocked, or the
                                // node isn't running.
                                let merged = commands::sync::auto_sync_all(
                                    &app_for_notifications,
                                    &guardian_lease,
                                    &node_for_sync,
                                )
                                .await;
                                if merged > 0 {
                                    log::info!(
                                        "auto-sync: merged {merged} row(s) from paired devices"
                                    );
                                }

                                family_pass(
                                    &app_for_notifications,
                                    &db_executor_for_queue,
                                    &guardian_lease,
                                    &node_for_sync,
                                )
                                .await;

                                // What Alexandria Cloud is holding for the
                                // learner — invitations, offers, requests —
                                // reported once each. A phone coming back to
                                // the foreground runs the same pass, and one
                                // that overlaps this joins it.
                                if let Err(e) = notifications::cloud_pull::discover(
                                    &app_for_notifications,
                                    guardian_lease.clone(),
                                )
                                .await
                                {
                                    log::debug!("cloud discovery: {e}");
                                }

                                drop(wallet);
                                drop(chain_client);
                            })
                            .await;
                        // Release every lease clone before sleeping, so a lock
                        // can drain this pass without waiting for the next tick.
                        drop(guardian_lease);
                        if completed.is_none() {
                            log::debug!("profile background pass stopped for locking");
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    }
                });
            }

            diag::log("creating TutoringManager");
            let tutoring = Arc::new(TutoringManager::new(
                tutoring::PlatformMedia::new(),
                app.handle().clone(),
            ));

            diag::log("creating ClassroomManager");
            let classroom = Arc::new(ClassroomManager::new());

            // Deterministic Wasmtime engine for plugin graders (Phase 2).
            // Construction is cheap; the engine + module cache live for
            // the app's lifetime. Present wherever native codegen is allowed
            // — everywhere except iOS (JIT prohibition). See the `grader` cfg
            // in build.rs.
            #[cfg(grader)]
            let grader_runtime = Arc::new(
                plugins::wasm_runtime::GraderRuntime::new()
                    .expect("failed to create grader runtime"),
            );

            let app_state = AppState {
                studio: Arc::new(studio::StudioRuntime::default()),
                ai_chat: Arc::new(ai_chat::ChatRuntime::default()),
                app_data_dir: app_dir.clone(),
                profile_manager,
                active,
                profile_operations,
                cloud_discovery: Default::default(),
                tutoring,
                classroom,
                #[cfg(grader)]
                grader_runtime,
                last_activity: Arc::new(std::sync::Mutex::new(std::time::Instant::now())),
                ipc_limiter: Arc::new(std::sync::Mutex::new(ratelimit::IpcRateLimiter::new())),
                evidence_staging: Arc::new(sentinel::evidence::EvidenceStaging::new()),
                package_launches: Arc::new(package_serving::Launches::new()),
                cmi5_sessions: Arc::new(packages::attempts::cmi5::Cmi5Sessions::new()),
                package_previews: Arc::new(packages::preview::Previews::new()),
                db,
                db_executor,
                keystore,
                content_node,
                resolver,
                discovery,
                p2p_node,
            };

            // Orphaned tutoring/classroom session cleanup is now per-profile
            // and runs from `start_active_profile` once the DB is open.

            diag::log("managing app state in Tauri");
            app.manage(model_packs::SearchPackStore::new(
                app_dir.join("search-models"),
                model_packs::registry::SEARCH_PACK,
            ));
            app.manage(model_packs::voice::VoicePack::new(&app_dir.join("studio-voices")));
            app.manage(app_state);
            app.manage(guardian_activation::Pacer::default());
            guardian_activation::driver::spawn(app.handle().clone());
            app.manage(presence::service::Runtime::default());
            presence::service::spawn(app.handle().clone());
            app.manage(commands::updater::PendingUpdateState::default());
            if cfg!(feature = "meaning-search-preview") {
                model_packs::meaning::start_worker(app.handle().clone());
            }
            // Banner click-through, the Android channel and the push plugin's
            // events. After `manage`: a tap handler reaches the profile's
            // database through the managed state.
            notifications::install(&app.handle().clone());
            // Grants live only in memory, so earlier runs' connection files
            // and sockets are unusable. Nothing listens until a grant.
            #[cfg(all(desktop, unix))]
            commands::studio_mcp::remove_connection_files(&app_dir);
            diag::log("app setup complete — webview should be loading");

            #[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
            let dev_server = webkit_network::dev_server(app.handle());

            #[cfg(target_os = "linux")]
            {
                let wv = app.get_webview_window("main").ok_or(tauri::Error::WindowNotFound);
                let limited = webkit_network::filter_store(app.handle()).and_then(|store| {
                    wv?.with_webview(move |webview| {
                        webkit_network::limit(
                            &webview.inner(),
                            dev_server.as_ref(),
                            &store,
                            webkit_network::installed,
                        );
                    })
                });
                if let Err(e) = limited {
                    log::error!("Linux: failed to limit webview: {e}");
                    webkit_network::installed(false);
                }
            }

            // macOS: WKWebView ships with WKPreferences' `fullScreenEnabled`
            // turned off by default, so HTML5 `Element.requestFullscreen()` is
            // a silent no-op (or throws). Flip the preference on at startup so
            // the video player can fullscreen the <video> wrapper directly,
            // without taking the whole app window into native fullscreen.
            #[cfg(target_os = "macos")]
            {
                if let Some(wv) = app.get_webview_window("main") {
                    wv.with_webview(move |platform_wv| {
                        use objc2::class;
                        use objc2::rc::Retained;
                        use objc2::runtime::AnyObject;

                        let wk_webview = platform_wv.inner();
                        // SAFETY: WRY owns a live WKWebView for the duration of
                        // this callback. The selectors used below are standard
                        // WebKit/Foundation accessors or guarded KVC writes;
                        // Objective-C objects returned as `Retained` remain
                        // alive through the calls that consume them.
                        unsafe {
                            let wk: &AnyObject = &*(wk_webview as *const AnyObject);

                            // WKWebViewConfiguration *config = [wkWebView configuration];
                            let config: Retained<AnyObject> = objc2::msg_send![wk, configuration];
                            // WKPreferences *prefs = [config preferences];
                            let prefs: Retained<AnyObject> =
                                objc2::msg_send![&*config, preferences];

                            let yes: Retained<AnyObject> = objc2::msg_send![
                                class!(NSNumber),
                                numberWithBool: true
                            ];
                            let no: Retained<AnyObject> = objc2::msg_send![
                                class!(NSNumber),
                                numberWithBool: false
                            ];

                            // Helper closure to set a WKPreferences private
                            // value-for-key entry. Most of the WebRTC + media
                            // capture flags live on WKPreferences' KVC surface.
                            let set_pref = |k: &core::ffi::CStr, val: &AnyObject| {
                                let key: Retained<AnyObject> = objc2::msg_send![
                                    class!(NSString),
                                    stringWithUTF8String: k.as_ptr()
                                ];
                                let _: () = objc2::msg_send![
                                    &*prefs,
                                    setValue: val,
                                    forKey: &*key
                                ];
                            };

                            set_pref(c"fullScreenEnabled", &yes);
                            // Enable getUserMedia so plugin iframes can capture
                            // audio/video locally, such as Music Reviews.
                            set_pref(c"mediaDevicesEnabled", &yes);
                            set_pref(c"mediaStreamEnabled", &yes);
                            set_pref(c"mediaCaptureRequiresSecureConnection", &no);

                            // The main app uses WebKit's media permission
                            // prompt; plugin frames require the grants
                            // recorded by PermissionPrompt in PluginHost.
                            crate::media_delegate::install(wk);
                            crate::webkit_network::limit(
                                wk,
                                dev_server.as_ref(),
                                webkit_network::installed,
                            );
                        }

                        log::info!(
                            "macOS: enabled WKPreferences fullScreen + media-capture + UIDelegate"
                        );
                    })
                    .unwrap_or_else(|e| {
                        log::warn!("macOS: failed to configure webview: {e}");
                    });
                }
            }

            // iOS: disable automatic scroll view content inset adjustment so the
            // webview truly renders edge-to-edge.  Without this, WKWebView's
            // UIScrollView adds content insets for the safe area (status bar,
            // home indicator) which creates a visible gap at the bottom even
            // though the webview frame itself covers the full screen.
            // CSS `env(safe-area-inset-*)` handles the insets instead.
            #[cfg(target_os = "ios")]
            {
                if let Some(wv) = app.get_webview_window("main") {
                    wv.with_webview(move |platform_wv| {
                        use objc2::rc::Retained;
                        use objc2::runtime::AnyObject;

                        let wk_webview = platform_wv.inner();

                        // Safety: wk_webview is a valid WKWebView pointer from WRY.
                        // WKWebView responds to `scrollView` (inherited from UIView
                        // category added by WebKit).
                        unsafe {
                            let wk: &AnyObject = &*(wk_webview as *const AnyObject);
                            let _: () = objc2::msg_send![wk, setAllowsBackForwardNavigationGestures: true];
                            crate::media_delegate::install(wk);
                            crate::webkit_network::limit(
                                wk,
                                dev_server.as_ref(),
                                webkit_network::installed,
                            );

                            // UIScrollView *scrollView = [wkWebView scrollView];
                            let scroll_view: Retained<AnyObject> = objc2::msg_send![wk, scrollView];

                            // UIScrollViewContentInsetAdjustmentNever = 2
                            let never: isize = 2;
                            let _: () = objc2::msg_send![
                                &*scroll_view,
                                setContentInsetAdjustmentBehavior: never
                            ];
                        }

                        log::info!("iOS: set scrollView.contentInsetAdjustmentBehavior = .never");
                    })
                    .unwrap_or_else(|e| {
                        log::warn!("iOS: failed to configure webview navigation gestures and scroll insets: {e}");
                    });
                }
            }

            Ok(())
        })
        .plugin(untrusted_page::frame_limits())
        .plugin(tauri_plugin_biometry::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        // iOS shows its own banner for a push that arrives in the foreground
        // (the default presentation); `notifications::should_interrupt` knows
        // not to add a second one. Android shows nothing for a foreground
        // push, so the pipeline's banner is the only one there.
        .plugin(tauri_plugin_mobile_push::init())
        // Community plugin asset protocol — serves files out of
        // `app_data_dir/plugins/<cid>/` with a per-plugin CSP and the
        // alex bootstrap injected into HTML responses. See
        // `src/plugins/asset_protocol.rs` and `docs/plugins.md`.
        .register_asynchronous_uri_scheme_protocol("plugin", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            untrusted_page::when_limited(move |limited| {
                use plugins::asset_protocol::{error_response, handle};
                use tauri::http::StatusCode;
                responder.respond(if !limited {
                    error_response(StatusCode::SERVICE_UNAVAILABLE, "webview not limited")
                } else if let Ok(plugins_dir) = app.state::<AppState>().plugins_dir() {
                    handle(&plugins_dir, request)
                } else {
                    // No profile unlocked — refuse the asset request.
                    error_response(StatusCode::NOT_FOUND, "no active profile")
                });
            });
        })
        // Standards package content: asynchronous and range-aware, and
        // answers only under an open launch prefix (`package_serving`).
        .register_asynchronous_uri_scheme_protocol(
            package_serving::SCHEME,
            |ctx, request, responder| {
                let launches = ctx
                    .app_handle()
                    .state::<AppState>()
                    .package_launches
                    .clone();
                untrusted_page::when_limited(move |limited| {
                    if !limited {
                        return responder.respond(package_serving::unavailable());
                    }
                    tauri::async_runtime::spawn(async move {
                        let response = package_serving::serve(
                            &launches,
                            package_serving::ServeLimits::DEFAULT,
                            request,
                        )
                        .await;
                        responder.respond(response);
                    });
                });
            },
        )
        // Commands answer the app's own page in the main window only.
        .invoke_system(gate.bridge_script())
        .on_page_load({
            let gate = gate.clone();
            move |webview, payload| {
                if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                    gate.page_started(webview.label(), payload.url());
                }
            }
        })
        .invoke_handler(gate.guard(tauri::generate_handler![
            commands::personhood_lab::personhood_lab_status,
            commands::personhood_lab::personhood_lab_action,
            commands::personhood_receipts::personhood_receipt_prepare,
            commands::personhood_receipts::personhood_receipt_prove,
            commands::personhood_receipts::personhood_receipt_cancel,
            commands::personhood_receipts::personhood_receipt_list,
            commands::health::check_health,
            commands::health::read_diag_log,
            commands::health::frontend_log,
            commands::health::release_secure_input,
            commands::updater::check_desktop_update,
            commands::updater::install_desktop_update,
            commands::updater::fetch_update_manifest,
            commands::cli_install::cli_install_status,
            commands::cli_install::cli_install,
            commands::cli_install::cli_uninstall,
            // App settings (per-profile, scope=sync|device)
            commands::search_history::search_history_list,
            commands::search_history::search_history_record,
            commands::search_history::search_history_delete,
            commands::search_history::search_history_clear,
            commands::search_history::search_history_restore,
            commands::settings::list_settings,
            commands::settings::set_setting,
            commands::settings::reset_setting,
            commands::settings::reset_settings_bulk,
            commands::settings::undo_settings_bulk_reset,
            commands::automation::automation_run_scheduled,
            commands::automation::automation_execute_event,
            commands::automation::automation_update_reminder,
            commands::automation::automation_update_review_item,
            // Pronunciation-check language packs (device-wide)
            commands::search_pack::search_pack_status,
            commands::search_pack::search_pack_install,
            commands::search_pack::search_pack_cancel,
            commands::search_pack::search_pack_remove,
            commands::studio_voice::studio_voice_status,
            commands::studio_voice::studio_voice_install,
            commands::studio_voice::studio_voice_cancel,
            commands::studio_voice::studio_voice_remove,
            commands::studio_voice::studio_speak,
            commands::studio_videos::studio_video_load,
            commands::studio_videos::studio_video_save,
            commands::studio_videos::studio_video_credit,
            commands::studio_videos::studio_file_add,
            commands::studio_videos::studio_video_keep,
            commands::speech::speech_packs_list,
            commands::speech::speech_pack_install,
            commands::speech::speech_pack_remove,
            commands::speech::speech_check,
            // Profile lifecycle (multi-user)
            commands::profile::list_profiles,
            commands::profile::get_active_profile_id,
            commands::profile::get_profile_cleanup_required,
            commands::profile::get_incompatible_profile_data,
            commands::profile::move_incompatible_profile_data,
            commands::profile::get_profile_session_token,
            commands::profile::create_profile,
            commands::family_profiles::create_local_child_profile,
            commands::family_profiles::complete_profile_handover,
            commands::profile::restore_profile_with_mnemonic,
            commands::profile::unlock_profile,
            commands::profile::lock_profile,
            commands::profile::rename_profile,
            commands::profile::set_profile_avatar,
            commands::profile::delete_profile,
            // Identity / wallet (operate on active profile)
            commands::identity::export_mnemonic,
            commands::identity::is_biometric_available,
            commands::identity::get_wallet_info,
            commands::identity::get_local_did,
            commands::identity::get_account_status,
            commands::identity::set_account_roles,
            commands::identity::resolve_display_names,
            commands::users::resolve_profiles,
            commands::users::fetch_user_profile,
            commands::users::search_people,
            commands::username_registry::claim_username,
            commands::username_registry::check_username_availability,
            commands::username_registry::resolve_username,
            commands::username_registry::check_my_username_conflict,
            commands::username_registry::set_username,
            commands::identity::get_profile,
            commands::identity::update_profile,
            commands::identity::publish_profile,
            commands::identity::resolve_profile,
            // Courses
            commands::courses::list_courses,
            commands::courses::get_course,
            commands::courses::create_course,
            commands::demo_courses::import_demo_courses,
            commands::dev_seeds::developer_access,
            commands::dev_seeds::dev_seed_catalog,
            commands::dev_seeds::dev_seed_plan,
            commands::dev_seeds::dev_seed_run,
            commands::dev_seeds::dev_seed_drafts,
            commands::dev_seed_reset::dev_seed_reset_plan,
            commands::dev_seed_reset::dev_seed_reset_run,
            commands::demo_resources::list_demo_opinions,
            commands::demo_courses::import_plugin_demo_course,
            commands::courses::update_course,
            commands::courses::delete_course,
            // Enrollment
            commands::enrollment::list_enrollments,
            commands::enrollment::enroll,
            commands::enrollment::leave_course,
            commands::enrollment::restart_course,
            commands::enrollment::update_progress,
            commands::enrollment::get_progress,
            commands::course_timing::list_course_timings,
            commands::enrollment::resume_lesson,
            commands::enrollment::record_last_lesson,
            commands::enrollment::save_reading_position,
            commands::enrollment::get_reading_position,
            commands::enrollment::clear_reading_position,
            commands::enrollment::record_element_submission,
            commands::enrollment::get_element_submission,
            // Standards package launches (package scheme)
            commands::package_launches::package_launch_open,
            commands::package_launches::package_launch_close,
            // Standards packages
            commands::packages::package_import,
            commands::packages::package_open_file,
            commands::packages::package_get,
            commands::packages::package_extract,
            commands::package_attempts::package_attempt_open,
            commands::package_attempts::package_attempt_fresh,
            commands::package_attempts::package_attempt_initialise,
            commands::package_attempts::package_attempt_commit,
            commands::package_attempts::package_attempt_terminate,
            commands::package_attempts::package_attempt_activities,
            commands::package_cmi5::package_cmi5_launch,
            commands::package_cmi5::package_cmi5_end,
            commands::package_cmi5::package_cmi5_focus,
            commands::package_attempts::package_attempt_sequencing,
            commands::package_attempts::package_attempt_sequencing_save,
            commands::package_previews::package_preview_open,
            commands::package_previews::package_preview_fresh,
            commands::package_previews::package_preview_initialise,
            commands::package_previews::package_preview_commit,
            commands::package_previews::package_preview_activities,
            commands::package_previews::package_preview_terminate,
            commands::package_previews::package_preview_sequencing,
            commands::package_previews::package_preview_sequencing_save,
            commands::learning_records::learning_records_usage,
            commands::record_destinations::record_destination_preview,
            commands::record_destinations::record_destination_add,
            commands::record_destinations::record_destinations,
            commands::record_destinations::record_destination_requests,
            commands::record_destinations::record_destination_request_drop,
            commands::record_destinations::record_destination_remove,
            commands::record_destinations::record_destinations_send_now,
            commands::record_destinations::record_access_log,
            commands::record_destinations::record_send_failures,
            commands::learning_records::learning_records_list,
            commands::learning_records::learning_records_export,
            commands::learning_records::learning_records_delete,
            commands::learning_records::learning_records_delete_all,
            // Content (iroh blob store)
            commands::content::content_add,
            commands::content::content_get_text,
            commands::content::content_has,
            commands::content::content_node_status,
            commands::content::content_resolve,
            commands::content::content_resolve_bytes,
            commands::content::content_resolve_text,
            commands::content::content_cache_file,
            // Chapters & Elements
            commands::chapters::list_chapters,
            commands::chapters::create_chapter,
            commands::chapters::copy_course_into_chapter,
            commands::reuse::reusable_lessons,
            commands::reuse::reuse_lessons,
            commands::matches::course_matches,
            commands::chapters::update_chapter,
            commands::chapters::delete_chapter,
            commands::chapters::reorder_chapters,
            commands::elements::list_elements,
            commands::elements::create_element,
            commands::elements::update_element,
            commands::elements::delete_element,
            commands::elements::reorder_elements,
            commands::elements::move_element,
            commands::elements::set_video_chapters,
            commands::elements::list_video_chapters,
            commands::captions::set_video_captions,
            commands::captions::read_video_captions,
            commands::video_signals::video_record_signal,
            commands::video_signals::video_get_signals,
            commands::family_planner::family_learner_contacts,
            commands::family_planner::family_learner_plan,
            commands::family_planner::family_personal_goals,
            commands::family_planner::family_planner_week,
            commands::family_planner::family_planner_edit,
            // Guardian links (parental oversight & per-recipient family access)
            commands::guardian::guardian_create_invite,
            commands::guardian_activation::guardian_activation_list,
            commands::guardian_activation::guardian_activation_watch,
            commands::guardian_activation::guardian_activation_retry,
            commands::presence::presence_set_on_screen,
            commands::presence::presence_list,
            commands::presence::presence_mine,
            commands::presence::presence_child_rules,
            commands::presence::presence_set_child_rules,
            commands::guardian::guardian_decide_offer,
            commands::guardian::guardian_accept_invite,
            commands::guardian::guardian_list_links,
            commands::safety::safety_help_view,
            commands::safety::safety_help_refresh,
            commands::safety::safety_help_send,
            commands::safety::safety_inbox,
            commands::safety::safety_read,
            commands::safety::safety_family_available,
            commands::safety::safety_set_family_available,
            commands::safety::safety_approve_room,
            commands::safety::safety_block_invitation,
            commands::safety::safety_settings,
            commands::safety::safety_install_appointment,
            commands::safety::safety_issue_appointment,
            commands::guardian_notebooks::guardian_get_notebook,
            commands::guardian_notebooks::guardian_get_my_cover,
            commands::guardian_notebooks::guardian_list_local_notebooks,
            commands::guardian_notebooks::guardian_set_my_cover,
            commands::guardian::guardian_sync_now,
            commands::guardian::guardian_revoke_link,
            commands::guardian::guardian_get_child_activity,
            commands::guardian::guardian_preview_pause_link,
            commands::guardian::guardian_pause_link,
            commands::guardian::guardian_resume_link,
            commands::guardian::guardian_preview_one_time_share,
            commands::guardian::guardian_send_one_time_share,
            commands::guardian::guardian_list_shares,
            commands::guardian::guardian_preview_assessment_disclosure,
            commands::guardian::guardian_lock_assessment_disclosure,
            commands::guardian::guardian_list_activity_items,
            commands::guardian::guardian_list_outbox,
            commands::learner_notebook::notebook_questions,
            commands::learner_notebook::notebook_save_question,
            commands::learner_notebook::notebook_review_question,
            commands::learner_notebook::notebook_work,
            // Instructor dashboard + inbox
            commands::studio_mcp::studio_assistant_access,
            commands::studio_mcp::studio_grant_assistant,
            commands::studio_mcp::studio_revoke_assistant,
            commands::decisions::decision_settings,
            commands::decisions::decision_export_shadow,
            commands::decisions::decision_clear_shadow,
            commands::decisions::decision_save_settings,
            commands::decisions::decision_learning_review,
            commands::decisions::decision_content_review,
            commands::decisions::decision_search,
            commands::decisions::decision_tutor_review,
            commands::ai_chat::chat_status,
            commands::ai_chat::chat_list_threads,
            commands::ai_chat::chat_search_threads,
            commands::ai_chat::chat_create_thread,
            commands::ai_chat::chat_get_thread,
            commands::ai_chat::chat_rename_thread,
            commands::ai_chat::chat_set_thread_model,
            commands::ai_chat::chat_delete_thread,
            commands::ai_chat::chat_attach_lesson,
            commands::ai_chat::chat_attach_goal,
            commands::ai_chat::chat_attach_note,
            commands::ai_chat::chat_attach_notebook,
            commands::ai_chat::chat_detach,
            commands::ai_chat::chat_get_draft,
            commands::ai_chat::chat_save_draft,
            commands::ai_chat::chat_list_models,
            commands::ai_chat::chat_preview_models,
            commands::ai_chat::chat_prepare_message,
            commands::ai_chat::chat_start_run,
            commands::ai_chat::chat_cancel_run,
            commands::ai_chat::chat_set_thread_mode,
            commands::ai_chat::chat_practice_attempt,
            commands::ai_chat::chat_practice_hint,
            commands::ai_chat::chat_practice_reveal,
            commands::ai_chat::chat_list_memory,
            commands::ai_chat::chat_add_memory,
            commands::ai_chat::chat_approve_memory,
            commands::ai_chat::chat_update_memory,
            commands::ai_chat::chat_forget_memory,
            commands::ai_chat::chat_save_note,
            commands::ai_chat::chat_allow_action,
            commands::ai_chat::chat_decline_action,
            commands::ai_signin::ai_signin,
            commands::ai_signin::ai_signin_cancel,
            commands::ai_signin::ai_signin_code_start,
            commands::ai_signin::ai_signin_code_finish,
            commands::ai_signin::ai_disconnect,
            commands::ai_signin::ai_open_provider_page,
            commands::course_notes::chat_save_course_note,
            commands::course_notes::course_notes_list,
            commands::course_notes::course_notes_list_all,
            commands::course_notes::course_note_create,
            commands::course_notes::course_note_update,
            commands::course_notes::course_note_delete,
            commands::ai_chat::chat_delete_artifact,
            commands::ai_chat::chat_list_artifacts,
            commands::ai_chat::chat_request_guardian_approval,
            commands::ai_chat::chat_list_guardian_approvals,
            commands::guardian::guardian_list_requests,
            commands::guardian::guardian_answer_request,
            commands::guardian::guardian_my_requests,
            commands::guardian::guardian_cancel_request,
            commands::guardian::guardian_dismiss_request,
            commands::studio::studio_get_course,
            commands::studio::studio_save_course,
            commands::studio::studio_get_tutor_policy,
            commands::studio::studio_get_tutor_thread,
            commands::studio::studio_ask_tutor,
            commands::studio::studio_clear_tutor_thread,
            commands::studio::studio_submit_lesson_feedback,
            commands::studio::studio_list_lesson_feedback,
            commands::studio::studio_get_settings,
            commands::studio::studio_save_settings,
            commands::studio::studio_list_connections,
            commands::studio::studio_save_connection,
            commands::studio::studio_list_workflows,
            commands::studio::studio_save_workflow,
            commands::studio::studio_prepare_run,
            commands::studio::studio_list_runs,
            commands::studio::studio_get_run,
            commands::studio::studio_start_run,
            commands::studio::studio_stop_run,
            commands::studio::studio_apply_run,
            commands::studio::studio_undo_run,
            commands::studio::studio_prepare_draft,
            commands::studio::studio_plan_assessment,
            commands::studio::studio_prepare_activity,
            commands::studio::studio_prepare_scenes,
            commands::studio::studio_send_draft,
            commands::studio::studio_keep_draft,
            commands::studio::studio_discard_draft,
            commands::studio::studio_list_lesson_images,
            commands::studio::studio_list_drafts,
            commands::instructor::instructor_overview,
            commands::instructor::instructor_course_learners,
            commands::instructor::instructor_inbox,
            // Course-scoped staff grants and permissions
            commands::course_staff::course_staff_get_list,
            commands::course_staff::course_staff_set_member,
            commands::course_staff::course_staff_remove_member,
            commands::course_staff::course_staff_my_capabilities,
            commands::course_staff::course_staff_list_my_courses,
            // Course publishing (iroh)
            commands::courses::publish_course,
            commands::courses::prepare_local_course,
            commands::courses::get_course_completion_policy,
            commands::courses::set_course_completion_policy,
            // Opinions (Field Commentary)
            commands::council::council_list,
            commands::council::council_set_up,
            commands::council::council_follow,
            commands::council::council_forget,
            commands::council::council_propose,
            commands::council::council_vote,
            commands::council::council_comment,
            commands::council::council_open_voting,
            commands::council::council_assessments,
            commands::council::council_course,
            commands::council::council_report_options,
            commands::council::council_report,
            commands::council::council_report_act,
            commands::discussions::discussion_access,
            commands::discussions::discussion_add_media,
            commands::discussions::list_discussions,
            commands::discussions::act_on_discussion,
            commands::opinions::publish_opinion,
            commands::opinions::list_opinions,
            commands::opinions::get_opinion,
            commands::opinions::list_my_opinions,
            commands::opinions::list_eligible_subject_fields_for_posting,
            commands::opinions::withdraw_own_opinion,
            // Reputation read surface (skill_proofs/evidence listings
            // retired in migration 040; use `list_credentials` instead).
            commands::evidence::list_reputation,
            // P2P (libp2p swarm)
            commands::p2p::p2p_start,
            commands::p2p::p2p_stop,
            commands::p2p::p2p_status,
            commands::p2p::p2p_peers,
            commands::p2p::get_extra_relays,
            commands::p2p::save_extra_relays,
            // Catalog
            commands::catalog::search_catalog,
            commands::catalog::list_instructor_courses,
            commands::catalog::get_catalog_entry,
            commands::catalog::hydrate_catalog_courses,
            // Governance genesis review and trust-anchor pinning
            commands::governance_genesis::governance_preview_genesis,
            commands::governance_genesis::governance_preview_genesis_locator,
            commands::governance_genesis::governance_retrieve_genesis,
            commands::governance_genesis::governance_pin_genesis,
            commands::governance_genesis::governance_get_pinned_genesis,
            commands::governance_genesis::governance_default_genesis_status,
            // Reputation (VC-sourced engine — see commands::reputation).
            commands::reputation::list_reputation_rows,
            commands::reputation::get_reputation,
            commands::reputation::recompute_reputation_for_subject,
            // Skill graph + learning path
            commands::graph::get_my_skill_graph,
            commands::graph::fetch_public_graph,
            commands::graph::compute_learning_path,
            // Goal templates + goal resolution
            commands::goal_templates::list_goal_templates,
            commands::goal_templates::get_goal_template,
            commands::goal_templates::resolve_goal,
            commands::opportunities::opportunity_check_link,
            commands::opportunities::opportunity_open,
            commands::opportunities::opportunity_get,
            commands::opportunities::opportunity_list,
            commands::opportunities::opportunity_refresh,
            commands::opportunities::opportunity_remove,
            commands::opportunities::opportunity_directory,
            commands::opportunities::opportunity_known_organisations,
            commands::opportunities::opportunity_gap,
            commands::interview_booking::interview_schedule,
            commands::interview_booking::interview_schedule_change,
            commands::interview_booking::interview_agenda,
            commands::interview_booking::interview_round_for,
            commands::interview_booking::interview_slot_ics,
            commands::interview_booking::device_calendar_access,
            commands::interview_booking::device_calendar_request,
            commands::interview_booking::device_calendar_busy,
            commands::interview_booking::device_calendar_import_file,
            // Skill-graph bootstrap from uploaded documents
            commands::skill_bootstrap::bootstrap_extract,
            commands::skill_bootstrap::bootstrap_confirm,
            commands::skill_bootstrap::bootstrap_extract_text,
            // Dynamic assessments
            commands::exchange::exchange_requests,
            commands::exchange::exchange_prepare_assessment,
            commands::hosted_attempt::hosted_attempt_terms,
            commands::hosted_attempt::hosted_attempt_open,
            commands::hosted_attempt::hosted_attempt_resume,
            commands::hosted_attempt::hosted_attempt_answer,
            commands::hosted_attempt::hosted_attempt_start_probe,
            commands::hosted_attempt::hosted_attempt_close,
            commands::hosted_attempt::hosted_attempt_result,
            commands::exchange::exchange_start_assessment,
            commands::exchange::exchange_credentials,
            commands::exchange::exchange_preview,
            commands::exchange::exchange_send,
            commands::credentials::publish_status_lists,
            commands::notifications::notifications_list,
            commands::notifications::notifications_unread_count,
            commands::notifications::notifications_mark_read,
            commands::notifications::notifications_mark_all_read,
            commands::notifications::notifications_discover,
            commands::notifications::notifications_clear,
            commands::notifications::notifications_permission_request,
            commands::notifications::notifications_pending_open,
            commands::notifications::notifications_consume_open,
            commands::notifications::notifications_emit_test,
            commands::notifications::push_status,
            commands::notifications::push_register,
            commands::notifications::push_unregister,
            commands::notifications::push_set_enabled,
            commands::hiring::hiring_interviews,
            commands::hiring::hiring_interview_respond,
            commands::hiring::hiring_offers,
            commands::hiring::hiring_offer_respond,
            commands::hiring::hiring_history,
            commands::assessment::assessment_start_attempt,
            commands::assessment::assessment_open_roles,
            commands::assessment::assessment_save_draft,
            commands::assessment::assessment_submit_answers,
            commands::assessment::assessment_recover,
            commands::assessment::assessment_grade,
            commands::assessment::assessment_plan_goal,
            commands::probes::assessment_probes_start,
            commands::probes::assessment_probe_render,
            commands::probes::assessment_probe_answer,
            commands::probes::assessment_probes_finish,
            commands::probes::integrity_verification_summary,
            commands::probes::assessment_item_probes_list,
            commands::probes::assessment_item_probe_save,
            commands::probes::assessment_item_probe_delete,
            commands::diagnostics::diagnostics_status,
            commands::diagnostics::diagnostics_enter,
            commands::diagnostics::diagnostics_exit,
            commands::diagnostics::diagnostics_run_action,
            commands::adaptive::assessment_start_adaptive,
            commands::adaptive::assessment_submit_adaptive_item,
            commands::adaptive::assessment_finalize_adaptive,
            // Snapshots
            commands::snapshot::snapshot_reputation,
            commands::snapshot::submit_snapshot_tx,
            commands::snapshot::list_snapshots,
            commands::snapshot::get_snapshot,
            // Taxonomy
            commands::taxonomy::list_subject_fields,
            commands::taxonomy::list_subjects,
            commands::taxonomy::list_skills,
            commands::keyword_search::keyword_search,
            commands::meaning_search::meaning_search,
            commands::meaning_search::claim_search_pack_offer,
            commands::taxonomy::get_skill,
            commands::taxonomy::list_skill_graph_edges,
            commands::taxonomy::list_skill_graph_relations,
            commands::taxonomy::tag_element_skill,
            commands::taxonomy::untag_element_skill,
            commands::taxonomy::list_element_skill_tags,
            // Sync
            commands::sync::sync_get_device_info,
            commands::sync::sync_set_device_name,
            commands::sync::sync_list_devices,
            commands::sync::sync_remove_device,
            commands::sync::sync_status,
            commands::sync::sync_now,
            commands::sync::sync_set_auto,
            commands::sync::sync_history,
            commands::sync::sync_get_category_policy,
            commands::sync::sync_set_category_policy,
            commands::sync::sync_get_conflict_strategy,
            commands::sync::sync_set_conflict_strategy,
            commands::sync::sync_list_conflicts,
            commands::sync::sync_resolve_conflict,
            commands::sync::sync_export_preference_backup,
            commands::sync::sync_inspect_preference_backup,
            commands::sync::sync_restore_preference_backup,
            commands::sync::sync_list_restored_holds,
            commands::sync::sync_release_restored_holds,
            // Device pairing (bootstraps cross-device sync).
            commands::pairing::pairing_generate_code,
            commands::pairing::pairing_accept_code,
            // Exact course-completion endorsement flow.
            commands::attestation::get_course_completion_endorsement_request,
            commands::attestation::sign_course_completion_endorsement,
            commands::attestation::import_course_completion_endorsement,
            commands::attestation::get_course_completion_endorsement_status,
            commands::attestation::get_credential_trust,
            // Completion-witness flow (Merkle root + tx submission).
            commands::completion::preview_completion_root,
            commands::completion::get_course_completion_status,
            commands::completion::claim_course_completion,
            commands::completion::get_completion_witness_status,
            // Integrity
            commands::integrity::integrity_start_session,
            commands::integrity::integrity_attest_session,
            commands::integrity::integrity_select_profile,
            commands::integrity::integrity_device_support,
            commands::integrity::integrity_coverage_statement,
            commands::integrity::integrity_coverage_statements,
            commands::integrity_companion::integrity_companion_offer,
            commands::integrity_companion::integrity_companion_await,
            commands::integrity_companion::integrity_companion_cancel,
            commands::integrity_companion::integrity_companion_join,
            commands::integrity_companion::integrity_companion_send_camera,
            commands::integrity_companion::integrity_companion_leave,
            commands::integrity::integrity_submit_snapshot,
            commands::integrity::integrity_end_session,
            commands::integrity::integrity_get_session,
            commands::integrity::integrity_list_sessions,
            commands::integrity::integrity_list_snapshots,
            commands::role_assessment::create_organization,
            commands::role_assessment::list_organizations,
            commands::role_assessment::create_role_assessment,
            commands::role_assessment::list_role_assessments,
            commands::role_assessment::get_role_assessment,
            commands::role_assessment::set_role_assessment_status,
            commands::role_assessment::issue_role_credential,
            commands::role_assessment::list_role_attempts,
            commands::role_assessment::list_role_session_reviews,
            // Local-first interview assistant (tutoring media + private record)
            commands::interview::interview_create,
            commands::interview::interview_list,
            commands::interview::interview_get,
            commands::interview::interview_record_consent,
            commands::interview::interview_receive_consent,
            commands::interview::interview_append_transcript,
            commands::interview::interview_recommend_followups,
            commands::interview::interview_set_followup_status,
            commands::interview::interview_set_criterion,
            commands::interview::interview_set_criterion_followups,
            commands::interview::interview_followups_for_signal,
            commands::interview::interview_save_note,
            commands::interview::interview_set_status,
            commands::interview::interview_generate_summary,
            commands::interview::interview_save_review,
            commands::interview::interview_delete,
            commands::interview::interview_purge_expired,
            // Sentinel ML — paste classifier (tract) + per-user models (candle)
            commands::sentinel_ml::sentinel_score_paste,
            commands::sentinel_ml::sentinel_paste_classifier_info,
            commands::sentinel_ml::sentinel_train_keystroke_ae,
            commands::sentinel_ml::sentinel_score_keystroke_ae,
            commands::sentinel_ml::sentinel_extract_digraphs,
            commands::sentinel_ml::sentinel_train_mouse_cnn,
            commands::sentinel_ml::sentinel_score_mouse_cnn,
            commands::sentinel_ml::sentinel_load_behavioral_profile,
            commands::sentinel_ml::sentinel_save_behavioral_profile,
            commands::sentinel_ml::sentinel_user_models_status,
            commands::sentinel_ml::sentinel_reset_user_models,
            // Sentinel gaze / second-device detection
            commands::sentinel_evidence::sentinel_evidence_pending,
            commands::sentinel_evidence::sentinel_evidence_preview,
            commands::sentinel_evidence::sentinel_evidence_stored_preview,
            commands::sentinel_evidence::sentinel_evidence_decide,
            commands::sentinel_evidence::sentinel_evidence_stored,
            commands::sentinel_evidence::sentinel_evidence_delete,
            commands::sentinel_gaze::sentinel_detect_face,
            commands::sentinel_gaze::sentinel_extract_gaze_features,
            commands::sentinel_gaze::sentinel_score_gaze,
            commands::sentinel_gaze::sentinel_train_gaze_calib,
            commands::sentinel_gaze::sentinel_frontmost_app,
            commands::sentinel_display::sentinel_display_topology,
            commands::sentinel_environment::sentinel_android_environment,
            commands::sentinel_environment::sentinel_set_assessment_shield,
            commands::sentinel_environment::sentinel_take_obscured_touches,
            commands::sentinel_overlay::sentinel_hidden_overlay,
            commands::sentinel_processes::sentinel_process_scan,
            commands::sentinel_hotkeys::sentinel_hotkeys_status,
            commands::sentinel_hotkeys::sentinel_hotkeys_request_permission,
            commands::sentinel_hotkeys::sentinel_hotkeys_start,
            commands::sentinel_hotkeys::sentinel_hotkeys_stop,
            commands::sentinel_hotkeys::sentinel_hotkeys_drain,
            // Sentinel holdout evaluation (threshold-sealed)
            commands::sentinel_holdout::sentinel_holdout_upload,
            commands::sentinel_holdout::sentinel_holdout_list,
            commands::sentinel_holdout::sentinel_holdout_get_policy,
            commands::sentinel_holdout::sentinel_holdout_unseal_share,
            commands::sentinel_holdout::sentinel_holdout_evaluate,
            // Live Tutoring (live-crate rooms)
            commands::tutoring::tutoring_host_invitation,
            commands::tutoring::tutoring_create_room,
            commands::tutoring::tutoring_join_room,
            commands::tutoring::tutoring_leave_room,
            commands::tutoring::tutoring_toggle_video,
            commands::tutoring::tutoring_toggle_audio,
            commands::tutoring::tutoring_set_audio_devices,
            commands::tutoring::tutoring_set_camera,
            commands::tutoring::tutoring_toggle_screen_share,
            commands::tutoring::tutoring_send_chat,
            commands::tutoring::tutoring_send_transcript,
            commands::tutoring::tutoring_send_interview_signal,
            commands::tutoring::tutoring_send_interview_consent,
            commands::tutoring::sentinel_voice_listen,
            commands::tutoring::sentinel_voice_stop,
            commands::tutoring::tutoring_status,
            commands::tutoring::tutoring_peers,
            commands::tutoring::tutoring_list_sessions,
            commands::tutoring::tutoring_check_devices,
            commands::tutoring::tutoring_list_devices,
            commands::tutoring::tutoring_test_speaker,
            commands::tutoring::tutoring_open_media_settings,
            commands::tutoring::tutoring_get_audio_level,
            commands::tutoring::tutoring_diagnostics,
            // Classrooms
            commands::classroom::classroom_create,
            commands::classroom::classroom_list,
            commands::classroom::classroom_get,
            commands::classroom::classroom_archive,
            commands::classroom::classroom_update,
            commands::classroom::classroom_list_members,
            commands::classroom::classroom_join_with_invite,
            commands::classroom::classroom_list_joins,
            commands::classroom::classroom_cancel_join,
            commands::classroom::classroom_approve_member,
            commands::classroom::classroom_deny_member,
            commands::classroom::classroom_leave,
            commands::classroom::classroom_kick_member,
            commands::classroom::classroom_set_role,
            commands::classroom::classroom_list_join_requests,
            commands::classroom::classroom_list_channels,
            commands::classroom::classroom_create_channel,
            commands::classroom::classroom_delete_channel,
            commands::classroom::classroom_get_messages,
            commands::classroom::classroom_send_message,
            commands::classroom::classroom_delete_message,
            commands::classroom::classroom_subscribe,
            commands::classroom::classroom_start_call,
            commands::classroom::classroom_join_call,
            commands::classroom::classroom_end_call,
            commands::classroom::classroom_get_active_call,
            // Storage management
            commands::storage::storage_get_quota,
            commands::storage::storage_set_quota,
            commands::storage::storage_stats,
            commands::storage::storage_evict_now,
            // Verifiable Credentials (VC-first migration, PRs 2–12)
            commands::credentials::issue_credential,
            commands::credentials::list_credentials,
            commands::credentials::get_credential,
            commands::credentials::revoke_credential,
            commands::credentials::suspend_credential,
            commands::credentials::reinstate_credential,
            commands::credentials::allow_credential_fetch,
            commands::credentials::disallow_credential_fetch,
            commands::credentials::verify_credential_cmd,
            commands::credentials::list_credential_anchors,
            commands::credentials::get_credential_anchor,
            commands::credentials::retry_credential_anchor,
            commands::credentials::export_credentials_bundle,
            commands::credentials::share_credential,
            commands::credentials::check_credential_disclosure,
            commands::credentials::record_credential_disclosure,
            commands::talent_index::get_talent_index_preview,
            commands::talent_index::set_talent_index_consent,
            commands::talent_index::sign_talent_index_record,
            commands::holder_pull::fetch_access_log,
            commands::holder_pull::fetch_visibility,
            commands::holder_pull::set_visibility,
            commands::holder_pull::publish_listing,
            commands::organisations::org_access_requests,
            commands::organisations::org_grant,
            commands::application_portal::application_timeline,
            commands::application_portal::application_choices,
            commands::application_portal::application_preview,
            commands::application_portal::application_disclosure,
            commands::applications::application_start,
            commands::applications::application_list,
            commands::applications::application_get,
            commands::applications::application_save,
            commands::applications::application_share_preview,
            commands::applications::application_share_stage,
            commands::applications::application_share_unstage,
            commands::applications::application_employer_view,
            commands::applications::application_submit,
            commands::applications::application_guardian_finish,
            commands::applications::application_share_revoke,
            commands::applications::application_withdraw,
            commands::applications::application_sync,
            commands::applications::application_report_no_show,
            commands::applications::application_learning_plan,
            commands::applications::application_learning_plan_made,
            commands::applications::application_messages_read,
            commands::organisations::org_grants,
            commands::organisations::org_grant_set_sync,
            commands::organisations::org_guardian_grants,
            commands::organisations::org_guardian_grants_finish,
            commands::organisations::org_grant_revoke,
            commands::organisations::org_grant_narrow_records,
            commands::organisations::org_sync_now,
            commands::interview_panel::interview_panel_check_link,
            commands::interview_panel::interview_panel_open,
            commands::interview_panel::interview_panel_status,
            commands::interview_panel::interview_panel_seats,
            commands::interview_panel::interview_panel_set_room,
            commands::interview_panel::interview_panel_scorecard,
            commands::hiring::hiring_interview_room,
            commands::hiring::hiring_interview_integrity_send,
            commands::hiring::hiring_interview_live_segment,
            commands::hiring::hiring_interview_integrity_sent,
            commands::organisations::org_cloud,
            commands::holder_release::holder_contestable_runs,
            commands::holder_release::holder_release_evidence,
            commands::holder_release::holder_withdraw_evidence,
            commands::holder_release::holder_retry_withdrawals,
            commands::holder_release::holder_unseen_flags,
            commands::holder_release::holder_mark_flags_seen,
            commands::import::import_credential,
            commands::import::import_credentials,
            commands::import::import_credential_from_peer,
            // Selective-disclosure presentations (§18)
            commands::presentation::create_presentation,
            commands::presentation::verify_presentation,
            // PinBoard (§12 + §20.4)
            commands::pinning::declare_pinboard_commitment,
            commands::pinning::revoke_pinboard_commitment,
            commands::pinning::list_my_commitments,
            commands::pinning::list_incoming_commitments,
            commands::pinning::get_quota_breakdown,
            // Derived skill state (§14 aggregation)
            commands::aggregation::get_derived_skill_state,
            commands::aggregation::list_derived_states,
            commands::aggregation::recompute_all,
            commands::aggregation::get_skill_state_history,
            // Community plugin system (Phase 1 — local-file install,
            // iframe-sandboxed interactive plugins)
            commands::plugins::plugin_install_from_file,
            commands::plugins::plugin_uninstall,
            commands::plugins::plugin_list,
            commands::plugins::plugin_get_manifest,
            commands::plugins::plugin_get_settings,
            commands::plugins::plugin_set_setting,
            commands::plugins::plugin_reset_settings,
            commands::plugins::plugin_settings_index,
            commands::plugins::plugin_list_dependencies,
            commands::plugins::plugin_save_element_state,
            commands::plugins::plugin_load_element_state,
            commands::plugins::plugin_grant_capability,
            commands::plugins::plugin_set_media_grants,
            commands::plugins::plugin_clear_media_grants,
            commands::plugins::plugin_revoke_capability,
            commands::plugins::plugin_list_permissions,
            commands::plugins::plugin_set_enabled,
            commands::plugins::plugin_get_docs,
            commands::plugins::plugin_read_asset_data_url,
            // Enrollment-gated install: course-scoped plugins install on first
            // enrollment, with a per-plugin progress event.
            commands::plugins::course_required_plugins,
            commands::plugins::install_course_plugins,
            commands::plugins::plugin_list_available,
            commands::plugins::plugin_ensure_installed,
            commands::plugins::plugin_resolve,
            commands::plugins::plugin_download_state,
            commands::network::network_is_metered,
            // IRL Review — local instructor inbox & authoring capability/preview
            commands::plugins::plugin_capability_summary,
            commands::plugins::irl_get_preview_receipt,
            commands::plugins::irl_record_preview_step,
            commands::plugins::irl_enrolled_config_cid,
            commands::plugins::irl_start_attempt,
            commands::plugins::irl_attempt_history,
            commands::plugins::irl_staff_review,
            commands::plugins::irl_review_decide,
            commands::plugins::irl_review_attachment,
            commands::plugins::irl_save_evidence,
            commands::plugins::irl_request_replacement,
            commands::plugins::irl_read_attachment,
            commands::plugins::irl_submit_for_review,
            commands::plugins::irl_list_my_submissions,
            commands::plugins::irl_list_pending,
            commands::plugins::irl_get_submission,
            commands::plugins::irl_post_review,
            commands::plugins::irl_reassign_submission,
            // Phase 2 — submit-and-grade against deterministic WASM graders.
            // The real wasmtime grader runs on every platform now (desktop and
            // Android via the Cranelift JIT, iOS via the Pulley interpreter);
            // the `#[cfg(not(grader))]` stub that returned a GraderUnavailable
            // marker remains only as a fallback for any future target that
            // cannot run Pulley.
            commands::plugins::plugin_submit_and_grade,
            // P2P plugin discovery. Committee attestation remains disabled
            // until the replacement certificate protocol lands.
            commands::plugins::plugin_browse_catalog,
        ]))
        .run(context)
        .expect("error while running tauri application");
}

/// The app's configuration, assets, permission manifest and capabilities.
fn app_context<R: tauri::Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}
