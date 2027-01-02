//! Tauri commands: the adapter between the webview and the app's modules.
//!
//! Commands depend on the modules below them and never the other way round:
//! a module outside `commands` must not import from here (the command guard,
//! `scripts/check-tauri-commands.mjs`, fails if one does). Behaviour another
//! module needs belongs in the module named for it, with the command as a
//! thin wrapper over it. `lib.rs` is the one exception, because it registers
//! the commands and runs the background tasks.

use crate::db::executor::DatabaseWorkload;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

pub mod adaptive;
pub mod aggregation;
pub mod application_portal;
pub mod applications;
pub mod assessment;
pub mod attestation;
pub(crate) mod authorship;
pub mod automation;
pub mod captions;
pub mod catalog;
pub mod chapters;
pub mod classroom;
pub mod cli_install;
pub mod completion;
pub mod council;
pub mod course_notes;
pub mod course_staff;
pub mod course_timing;
pub mod courses;
pub mod credentials;
pub mod demo_courses;
pub mod demo_resources;
pub mod dev_seed_people;
pub mod dev_seed_reset;
pub mod dev_seeds;
pub mod diagnostics;
pub mod elements;
pub mod enrollment;
pub mod evidence;
pub mod family_planner;
pub mod family_profiles;
pub mod goal_templates;
pub mod governance_genesis;
pub mod graph;
pub mod guardian;
pub mod guardian_activation;
pub mod guardian_notebooks;
pub mod health;
pub mod holder_pull;
pub mod holder_release;
pub mod identity;
pub mod import;
pub mod instructor;
pub mod integrity;
pub mod integrity_companion;
pub mod interview;
pub mod interview_booking;
pub mod keyword_search;
pub mod learner_notebook;
pub mod learning_records;
#[cfg(all(test, feature = "live-demo"))]
mod live_demo;
pub mod matches;
pub mod meaning_search;
pub mod network;
pub mod notifications;
pub mod opinions;
pub mod opportunities;
pub mod package_attempts;
pub mod package_cmi5;
pub mod package_launches;
pub mod package_previews;
pub mod packages;
pub mod personhood_lab;
pub mod personhood_receipts;
pub mod pinning;
pub mod plugins;
pub mod presence;
pub mod presentation;
pub mod probes;
pub mod profile;
pub mod record_destinations;
pub mod reputation;
pub mod reuse;
pub mod role_assessment;
pub mod safety;
pub mod search_history;
pub mod search_pack;
pub mod sentinel_display;
pub mod sentinel_environment;
pub mod sentinel_evidence;
pub mod sentinel_gaze;
pub mod sentinel_holdout;
pub mod sentinel_hotkeys;
pub mod sentinel_ml;
pub mod sentinel_overlay;
pub mod sentinel_processes;
pub mod settings;
pub mod skill_bootstrap;
pub mod snapshot;
pub mod speech;
pub mod talent_index;
pub mod taxonomy;
pub mod updater;
pub mod username_registry;
pub mod users;
pub mod video_signals;

pub mod content;
pub mod p2p;
pub mod pairing;
pub mod storage;
pub mod sync;

pub mod tutoring;

pub mod ai_chat;
pub mod ai_signin;
pub mod studio;
pub mod studio_videos;
pub mod studio_voice;

pub mod studio_mcp;

pub mod decisions;
#[cfg(test)]
mod model_payload_tests;

pub mod exchange;
pub mod hiring;
pub mod hosted_attempt;
pub mod interview_panel;
pub mod organisations;

pub mod discussions;

/// The active profile's database as the standards modules take it
/// ([`crate::packages::PackageDb`]): work of `workload`, under the command's
/// profile lease.
pub(crate) fn executor_db<'a>(
    state: &'a State<'_, AppState>,
    workload: DatabaseWorkload,
) -> crate::packages::ExecutorDb<'a> {
    crate::packages::ExecutorDb {
        executor: &state.db_executor,
        lease: state.profile_lease(),
        workload,
    }
}

/// Runs `f` on the active profile's database as learner work, under the
/// command's profile lease, so it is refused once the profile it started
/// for has been locked or switched. `label` names the work in the
/// executor's timing logs. Errors are the command's own `code: reason`
/// strings, returned unchanged.
pub(crate) async fn with_conn<T, F>(
    state: &State<'_, AppState>,
    label: &'static str,
    f: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&rusqlite::Connection) -> Result<T, String> + Send + 'static,
{
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            label,
            move |db| f(db.conn()),
        )
        .await
}

mod private_reviews;
