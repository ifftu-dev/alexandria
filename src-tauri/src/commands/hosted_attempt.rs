//! Hosted attempts: an assessment request whose organisation holds the
//! answers is taken as an attempt on its hosted service
//! ([`crate::assessment::hosted`]). These commands are thin: they find the
//! Cloud origin and the candidate's key, and pass the service's replies to
//! the screen. Item text goes from the service to the screen and nowhere
//! else.
//!
//! A plugin item is shown in the bundled plugin it names; that plugin and
//! the plugins it depends on are installed from the app's own bundle before
//! the item reaches the screen ([`with_plugin_installed`]).
//!
//! An attested attempt's App Attest key id is kept in the profile database
//! ([`crate::assessment::hosted::keys`]), so an attempt resumed after a
//! restart asserts with the key it registered.
//!
//! Errors read `hosted_attempt:<code>: <message>`
//! ([`HostedError::into_command_error`]), except the verified-device refusal,
//! which keeps its own `verified_device_required:` form.

use serde::Serialize;

use crate::assessment::hosted::keys::{self, AttemptKeyId, AttemptKeys};
use crate::assessment::hosted::refusal::{self, Explanation};
use crate::assessment::hosted::wire::{
    AnswerBody, AttemptResult, AttemptState, CloseReply, Consent, Issuance, TermsReply,
};
use crate::assessment::hosted::{
    CloseInputs, HostedError, HostedService, NativePlatformKey, NoPlatformKey, PlatformKey,
};
use crate::credentials::collect::Outcome;
use crate::credentials::Issuer;
use crate::db::executor::DatabaseWorkload;
use crate::outbound::{self, Counterparty, Purpose};
use crate::plugins::identity::PluginRef;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// What became of a closed hosted attempt, for the screen.
#[derive(Debug, Clone, Serialize)]
pub struct HostedOutcome {
    pub attempt_id: String,
    /// The service's grade and probe outcome.
    pub result: AttemptResult,
    pub issuance: HostedIssuance,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HostedIssuance {
    /// Signed as the organisation. `collected` is what the signed credential
    /// fetch did with it: `stored`, `already_present`, `pending`,
    /// `rejected`, or `null` when the fetch did not reach it.
    Issued {
        credential_id: String,
        collected: Option<String>,
    },
    /// Not issued, and why, in plain words.
    Refused { refusal: Explanation },
    /// Waiting for a live interview before issuing.
    Held { waiting_for: String },
    /// The request carried no issuance policy: the result is recorded only.
    None,
}

async fn service(
    state: &State<'_, AppState>,
    directory_url: &str,
    purpose: Purpose,
) -> Result<HostedService, String> {
    let permit = outbound::permit_for(state, purpose).await?;
    let dir = super::exchange::directory(state, directory_url).await?;
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    HostedService::new(&permit, &dir.url, issuer.into()).map_err(HostedError::into_command_error)
}

/// Opening an attempt starts sending answers to one organisation. On a
/// supervised profile an approved grant has to cover the one that asked;
/// elsewhere it is not looked up.
async fn opening(
    state: &State<'_, AppState>,
    directory_url: &str,
    request_id: &str,
) -> Result<Counterparty, String> {
    let supervised = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hosted_attempt.supervised",
            |db| crate::guardian_approval::supervised(db.conn()).map_err(|e| e.to_string()),
        )
        .await?;
    if supervised {
        super::exchange::asker(state, directory_url, request_id).await
    } else {
        Ok(Counterparty::at(directory_url))
    }
}

/// The service for a later step of an attempt, decided for the organisation
/// it was opened for.
async fn continuing(
    state: &State<'_, AppState>,
    directory_url: &str,
    attempt_id: &str,
) -> Result<HostedService, String> {
    let origin = directory_url.trim_end_matches('/').to_string();
    let attempt = attempt_id.to_string();
    let to = ProfileKeys::new(state)
        .run("hosted_attempt.organisation", move |conn| {
            keys::organisation(conn, &origin, &attempt)
        })
        .await?;
    service(state, directory_url, Purpose::Present(to)).await
}

/// This device's platform key: App Attest on an iPhone, none elsewhere (the
/// verified-device check has already refused those).
fn platform() -> &'static dyn PlatformKey {
    if cfg!(target_os = "ios") {
        &NativePlatformKey
    } else {
        &NoPlatformKey
    }
}

/// The active profile's attempt keys, in its database.
struct ProfileKeys<'a, 'b> {
    state: &'a State<'b, AppState>,
    /// The organisation an attempt being opened is for.
    opening: Option<Counterparty>,
}

impl<'a, 'b> ProfileKeys<'a, 'b> {
    fn new(state: &'a State<'b, AppState>) -> Self {
        Self {
            state,
            opening: None,
        }
    }

    async fn run<T: Send + 'static>(
        &self,
        label: &'static str,
        job: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        self.state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                self.state.profile_lease(),
                label,
                move |db| job(db.conn()).map_err(|e| e.to_string()),
            )
            .await
    }
}

impl AttemptKeys for ProfileKeys<'_, '_> {
    async fn find(&self, origin: &str, attempt: &str) -> Result<Option<AttemptKeyId>, String> {
        let (origin, attempt) = (origin.to_string(), attempt.to_string());
        self.run("hosted_attempt.key.find", move |conn| {
            keys::find(conn, &origin, &attempt)
        })
        .await
    }

    async fn opened(
        &self,
        origin: &str,
        attempt: &str,
        key: Option<AttemptKeyId>,
    ) -> Result<(), String> {
        let (origin, attempt) = (origin.to_string(), attempt.to_string());
        let now = chrono::Utc::now().timestamp();
        let opening = self.opening.clone();
        self.run("hosted_attempt.key.opened", move |conn| {
            keys::prune(conn, now)?;
            if let Some(to) = &opening {
                keys::store_organisation(conn, &origin, &attempt, to, now)?;
            }
            match key {
                Some(key) => keys::store(conn, &origin, &attempt, &key, now),
                None => Ok(()),
            }
        })
        .await
    }

    async fn forget(&self, origin: &str, attempt: &str) -> Result<(), String> {
        let (origin, attempt) = (origin.to_string(), attempt.to_string());
        self.run("hosted_attempt.key.forget", move |conn| {
            keys::forget(conn, &origin, &attempt)
        })
        .await
    }
}

/// Install the bundled plugin a plugin item names, and the plugins it depends
/// on, from this app's own bundle when they are not installed yet, so the
/// screen can show the item in it. The client has already refused a plugin
/// the app does not bundle. Graders compile off the database lock
/// ([`super::plugins::ensure_installed`]).
async fn with_plugin_installed(
    state: &State<'_, AppState>,
    mut attempt: AttemptState,
) -> Result<AttemptState, String> {
    if let Some(plugin_ref) = name_item_plugin(&mut attempt)? {
        // Kept on the device until the attempt closes.
        crate::plugins::lifecycle::hold(&plugin_ref.plugin_id);
        super::plugins::ensure_installed(state, &plugin_ref).await?;
    }
    Ok(attempt)
}

/// The plugin the attempt's current item names, if any, as a reference the
/// screen resolves like a lesson's: the item's `id` and `min_version` are
/// filled in when the service named the plugin by `cid`. A plugin the app
/// does not ship is refused as `plugin_not_bundled`.
fn name_item_plugin(attempt: &mut AttemptState) -> Result<Option<PluginRef>, String> {
    use crate::plugins::builtins;
    let Some(plugin) = attempt.item.as_mut().and_then(|i| i.plugin.as_mut()) else {
        return Ok(None);
    };
    let bundled = match (&plugin.id, &plugin.min_version) {
        (Some(id), Some(min)) => builtins::find_bundle_for(&PluginRef::new(id, min)),
        // An exact-manifest name has to be a manifest this app ships.
        _ => builtins::find_bundle_by_cid(&plugin.cid),
    };
    let Some(bundle) = bundled else {
        return Err(HostedError::PluginNotBundled.into_command_error());
    };
    let plugin_ref = match (&plugin.id, &plugin.min_version) {
        (Some(id), Some(min)) => PluginRef::new(id, min),
        _ => builtins::bundle_ref(bundle)?,
    };
    plugin.id = Some(plugin_ref.plugin_id.clone());
    plugin.min_version = Some(plugin_ref.min_version.clone());
    Ok(Some(plugin_ref))
}

/// The terms of a hosted attempt from the request `request_id`: what goes to
/// the organisation, the device requirement, the retake rule and retention,
/// shown before the first item; and whether an attempt can open or resume.
#[tauri::command]
pub async fn hosted_attempt_terms(
    state: State<'_, AppState>,
    directory_url: String,
    request_id: String,
) -> Result<TermsReply, String> {
    service(&state, &directory_url, Purpose::Account)
        .await?
        .terms(&request_id)
        .await
        .map_err(HostedError::into_command_error)
}

/// Open the attempt once the candidate accepted the terms they were shown.
/// Nothing is sent without acceptance. A role requiring `device_attested` is
/// refused on a device that cannot reach it before anything opens.
#[tauri::command]
pub async fn hosted_attempt_open(
    state: State<'_, AppState>,
    directory_url: String,
    request_id: String,
    consent: Consent,
) -> Result<AttemptState, String> {
    if !consent.accepted {
        return Err(HostedError::ConsentRequired.into_command_error());
    }
    let to = opening(&state, &directory_url, &request_id).await?;
    let service = service(&state, &directory_url, Purpose::Present(to.clone())).await?;
    let terms = service
        .terms(&request_id)
        .await
        .map_err(HostedError::into_command_error)?;
    // The terms changed since they were shown: show them again.
    if terms.terms_digest != consent.terms_digest {
        return Err(HostedError::ConsentRequired.into_command_error());
    }
    let attested = terms.terms.requires_device_attested();
    if attested {
        crate::sentinel::attestation::require_device_attested(
            crate::sentinel::attestation::AttemptDevice::current(),
        )?;
    }
    let opened = keys::open(
        &service,
        &ProfileKeys {
            state: &state,
            opening: Some(to),
        },
        &request_id,
        &consent,
        attested,
        platform(),
    )
    .await
    .map_err(HostedError::into_command_error)?;
    with_plugin_installed(&state, opened).await
}

/// The item the candidate is on: after a dropped connection the attempt
/// resumes here, its clock having kept running. `not_found` once the
/// attempt is closed or abandoned.
#[tauri::command]
pub async fn hosted_attempt_resume(
    state: State<'_, AppState>,
    directory_url: String,
    attempt_id: String,
) -> Result<AttemptState, String> {
    let service = continuing(&state, &directory_url, &attempt_id).await?;
    let resumed = keys::resume(&service, &ProfileKeys::new(&state), &attempt_id)
        .await
        .map_err(HostedError::into_command_error)?;
    with_plugin_installed(&state, resumed).await
}

/// Answer the current item: displayed positions for a choice item, the
/// plugin's submission for a plugin item. `device_timings` is stored beside
/// the service's own timings and decides nothing.
#[tauri::command]
pub async fn hosted_attempt_answer(
    state: State<'_, AppState>,
    directory_url: String,
    attempt_id: String,
    answer: AnswerBody,
) -> Result<AttemptState, String> {
    let service = continuing(&state, &directory_url, &attempt_id).await?;
    let next = keys::answer(
        &service,
        &ProfileKeys::new(&state),
        &attempt_id,
        &answer,
        platform(),
    )
    .await
    .map_err(HostedError::into_command_error)?;
    with_plugin_installed(&state, next).await
}

/// Start the probe the last reply said is waiting, once the candidate has
/// read its time limit and pressed Start: its text arrives and its clock
/// starts now (story 15).
#[tauri::command]
pub async fn hosted_attempt_start_probe(
    state: State<'_, AppState>,
    directory_url: String,
    attempt_id: String,
) -> Result<AttemptState, String> {
    let probe = continuing(&state, &directory_url, &attempt_id)
        .await?
        .start_probe(&attempt_id)
        .await
        .map_err(HostedError::into_command_error)?;
    with_plugin_installed(&state, probe).await
}

/// Close the attempt with the ended integrity session's assertion and, for
/// an attested session, evidence over the close digest (a paired phone is
/// asked over its link). An issued credential is collected through the
/// signed credential fetch before this returns.
#[tauri::command]
pub async fn hosted_attempt_close(
    state: State<'_, AppState>,
    directory_url: String,
    attempt_id: String,
    integrity_session_id: String,
) -> Result<HostedOutcome, String> {
    let service = continuing(&state, &directory_url, &attempt_id).await?;
    let trust = crate::sentinel::attestation::TrustConfig::from_profile();
    let now = crate::clock::now_rfc3339();
    let inputs = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hosted_attempt.close.read",
            move |db| {
                CloseInputs::read(db.conn(), &integrity_session_id, &now, &trust)
                    .map_err(HostedError::into_command_error)
            },
        )
        .await?;
    let attester = crate::sentinel::companion::transport::PairedAttester {
        hub: state.content_node.companion(),
        runtime: tokio::runtime::Handle::current(),
    };
    let (did, attempt) = (service.did().clone(), attempt_id.clone());
    // A paired phone answers in seconds: wait with no database job running.
    let body = tokio::task::spawn_blocking(move || inputs.into_body(&did, &attempt, &attester))
        .await
        .map_err(|e| format!("evidence worker failed: {e}"))?;
    let reply = keys::close(
        &service,
        &ProfileKeys::new(&state),
        &attempt_id,
        &body,
        platform(),
    )
    .await
    .map_err(HostedError::into_command_error)?;
    crate::plugins::lifecycle::release_holds();
    Ok(outcome(&state, &directory_url, reply).await)
}

/// What became of a closed attempt, read again: a held attempt issues once
/// its live interview is done.
#[tauri::command]
pub async fn hosted_attempt_result(
    state: State<'_, AppState>,
    directory_url: String,
    attempt_id: String,
) -> Result<HostedOutcome, String> {
    let service = service(&state, &directory_url, Purpose::Account).await?;
    let reply = keys::result(&service, &ProfileKeys::new(&state), &attempt_id)
        .await
        .map_err(HostedError::into_command_error)?;
    Ok(outcome(&state, &directory_url, reply).await)
}

async fn outcome(
    state: &State<'_, AppState>,
    directory_url: &str,
    reply: CloseReply,
) -> HostedOutcome {
    let issuance = match reply.issuance {
        Issuance::Issued { credential_id } => {
            let collected = collect(state, directory_url, &credential_id).await;
            HostedIssuance::Issued {
                credential_id,
                collected,
            }
        }
        Issuance::Refused { refusal } => HostedIssuance::Refused {
            refusal: refusal::explain(&refusal),
        },
        Issuance::Held { waiting_for } => HostedIssuance::Held { waiting_for },
        Issuance::None => HostedIssuance::None,
    };
    HostedOutcome {
        attempt_id: reply.attempt.id,
        result: reply.result,
        issuance,
    }
}

/// Collect the issued credential through the signed fetch, verified and
/// stored like every collected credential. `None` when the fetch failed or
/// did not list it; the background pass collects it later.
async fn collect(
    state: &State<'_, AppState>,
    directory_url: &str,
    credential_id: &str,
) -> Option<String> {
    let dir = super::exchange::directory(state, directory_url)
        .await
        .ok()?;
    let holder = crate::cloud::Holder::from(Issuer::from_keystore(&state.keystore).await.ok()?);
    let lease = state.profile_lease();
    let permit = outbound::permit_for(state, Purpose::Account).await.ok()?;
    let collected = match crate::credentials::collect::run(
        &permit,
        &state.db_executor,
        &lease,
        &dir.url,
        &holder,
    )
    .await
    {
        Ok(collected) => collected,
        Err(error) => {
            log::debug!("hosted attempt: credential collection: {error}");
            return None;
        }
    };
    collected
        .into_iter()
        .find(|c| c.credential_id == credential_id)
        .map(|c| match c.outcome {
            Outcome::Stored => "stored".into(),
            Outcome::AlreadyPresent => "already_present".into(),
            Outcome::Pending { .. } => "pending".into(),
            Outcome::Rejected { .. } => "rejected".into(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::plugins::{builtins, registry, verifier};
    use std::path::Path;

    /// [`with_plugin_installed`] without the executor.
    fn install_item_plugin(
        db: &Database,
        plugins_dir: &Path,
        mut attempt: AttemptState,
    ) -> Result<AttemptState, String> {
        if let Some(plugin_ref) = name_item_plugin(&mut attempt)? {
            crate::commands::plugins::install_on_use_tests::install_now(
                db,
                plugins_dir,
                &plugin_ref,
            )?;
        }
        Ok(attempt)
    }

    fn fresh() -> (Database, tempfile::TempDir) {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        (db, tempfile::tempdir().unwrap())
    }

    fn cid(slug: &str) -> String {
        let bundle = builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == slug)
            .unwrap();
        verifier::compute_plugin_cid(bundle.manifest_json)
    }

    fn attempt_on_plugin(plugin_cid: &str) -> AttemptState {
        attempt_with(serde_json::json!({ "cid": plugin_cid, "starter": "" }))
    }

    fn attempt_with(plugin: serde_json::Value) -> AttemptState {
        serde_json::from_value(serde_json::json!({
            "attempt": {
                "id": "a1", "status": "open", "opened_at": "2026-12-03T00:00:00Z",
                "items": 1, "answered": 0, "max_probes": 0,
                "requires_attested": false, "ready_to_close": false
            },
            "item": {
                "seq": 1, "probe": false, "kind": "plugin", "question": "Write it",
                "options": [], "select": "submission", "time_limit_ms": 60000,
                "sent_at": "2026-12-03T00:00:00Z", "remaining_ms": 60000,
                "plugin": plugin
            }
        }))
        .unwrap()
    }

    #[test]
    fn an_item_in_the_editors_collection_brings_every_language_editor() {
        let (db, dir) = fresh();
        let shown =
            install_item_plugin(&db, dir.path(), attempt_on_plugin(&cid("editors"))).unwrap();
        // The screen gets the plugin's name, as a lesson would carry it.
        let plugin = shown.item.unwrap().plugin.unwrap();
        let editors = crate::commands::plugins::install_on_use_tests::plugin_ref("editors");
        assert_eq!(plugin.id.as_deref(), Some(editors.plugin_id.as_str()));
        assert_eq!(
            plugin.min_version.as_deref(),
            Some(editors.min_version.as_str())
        );
        for slug in [
            "editors",
            "editor-javascript",
            "editor-typescript",
            "editor-cpp",
            "editor-python",
        ] {
            assert!(
                registry::get_installed(&db, &cid(slug)).unwrap().is_some(),
                "{slug} not installed"
            );
        }
    }

    #[test]
    fn an_item_in_a_plugin_the_app_does_not_ship_is_refused() {
        let (db, dir) = fresh();
        let error =
            install_item_plugin(&db, dir.path(), attempt_on_plugin(&"0".repeat(64))).unwrap_err();
        assert_eq!(
            error,
            HostedError::PluginNotBundled.into_command_error(),
            "got {error}"
        );
        assert!(error.starts_with("hosted_attempt:plugin_not_bundled:"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// A service that names the plugin by id and minimum version keeps
    /// working when a built-in's manifest changes; a major the app does not
    /// ship is refused.
    #[test]
    fn an_item_naming_its_plugin_by_id_and_version_is_shown_in_it() {
        let (db, dir) = fresh();
        let js = crate::commands::plugins::install_on_use_tests::plugin_ref("editor-javascript");
        install_item_plugin(
            &db,
            dir.path(),
            attempt_with(serde_json::json!({
                "id": js.plugin_id, "min_version": "0.1.0", "starter": ""
            })),
        )
        .unwrap();
        assert!(registry::get_installed(&db, &cid("editor-javascript"))
            .unwrap()
            .is_some());

        let error = install_item_plugin(
            &db,
            dir.path(),
            attempt_with(serde_json::json!({
                "id": js.plugin_id, "min_version": "1.0.0", "starter": ""
            })),
        )
        .unwrap_err();
        assert!(error.starts_with("hosted_attempt:plugin_not_bundled:"));
    }
}
