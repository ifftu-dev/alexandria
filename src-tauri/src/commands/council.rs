//! Commands for test councils. See `crate::council`.

use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::Connection;

use crate::council::{self, Action, CouncilError};
use crate::db::{executor::DatabaseWorkload, with_typed_transaction};
use crate::domain::council::*;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

async fn signing_key(state: &AppState) -> Result<HybridSigningKey, String> {
    let guard = state.keystore.lock().await;
    let mnemonic = guard
        .as_ref()
        .ok_or("profile is locked")?
        .retrieve_mnemonic()
        .map_err(|e| e.to_string())?;
    crate::crypto::wallet::wallet_from_mnemonic(&mnemonic)
        .map(|w| w.hybrid_signing_key())
        .map_err(|e| e.to_string())
}

/// Run `operation` between two swaps with this device's other profiles: the
/// first so it sees their records, the second so they see what it signed.
async fn run<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    operation: impl FnOnce(&Connection, i64) -> Result<T, CouncilError> + Send + 'static,
) -> Result<T, String> {
    council::network().map_err(|e| e.to_string())?;
    let app_data_dir = state.app_data_dir.clone();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            label,
            move |db| {
                let conn = db.conn();
                with_typed_transaction(conn, || {
                    let now = now();
                    council::mailbox::exchange(conn, &app_data_dir, now)?;
                    let result = operation(conn, now)?;
                    council::effects::rebuild(conn)?;
                    council::mailbox::exchange(conn, &app_data_dir, now)?;
                    Ok::<_, CouncilError>(result)
                })
                .map_err(|e| e.to_string())
            },
        )
        .await
}

/// `run` for work that signs. Deriving the key is slow, so reads avoid it.
/// Seat 1's results are signed before and after: the last vote may settle one.
async fn run_signed<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    operation: impl FnOnce(&Connection, &HybridSigningKey, i64) -> Result<T, CouncilError>
        + Send
        + 'static,
) -> Result<T, String> {
    let key = signing_key(state).await?;
    run(state, label, move |conn, now| {
        council::close_finished(conn, &key, now)?;
        let result = operation(conn, &key, now)?;
        council::close_finished(conn, &key, now)?;
        Ok(result)
    })
    .await
}

/// Every council this profile knows, brought up to date first.
#[tauri::command]
pub async fn council_list(state: State<'_, AppState>) -> Result<CouncilsView, String> {
    if council::network().is_err() {
        return Ok(CouncilsView {
            active: false,
            can_set_up: false,
            councils: Vec::new(),
            now: now(),
        });
    }
    let read =
        |conn: &Connection, now| council::view::councils(conn, now, super::dev_seeds::enabled());
    let view = run(&state, "council.list", read).await?;
    let awaits_you = view.councils.iter().any(|council| {
        council.people.first().is_some_and(|seat_1| seat_1.is_you)
            && council
                .proposals
                .iter()
                .any(|p| p.status == ProposalStatus::Counting)
    });
    if !awaits_you {
        return Ok(view);
    }
    run_signed(&state, "council.close", |_, _, _| Ok(())).await?;
    run(&state, "council.list", read).await
}

/// Create the seven test people as profiles on this device, and the three
/// councils five of them sit on.
#[tauri::command]
pub async fn council_set_up(
    state: State<'_, AppState>,
    password: String,
    short: bool,
) -> Result<(), String> {
    super::dev_seeds::require_enabled()?;
    super::profile::validate_password(&password)?;
    let view = council_list(state.clone()).await?;
    if !view.can_set_up {
        return Err(CouncilError::Inactive.to_string());
    }
    let manager = state.profile_manager.clone();
    tokio::task::spawn_blocking(move || {
        council::setup::create(&manager, &password, short, now()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn council_follow(
    state: State<'_, AppState>,
    council_id: String,
    following: bool,
) -> Result<(), String> {
    run(&state, "council.follow", move |conn, _| {
        council::set_following(conn, &council_id, following)
    })
    .await
}

/// Remove a council from this profile and from this device's shared folder.
#[tauri::command]
pub async fn council_forget(state: State<'_, AppState>, council_id: String) -> Result<(), String> {
    let app_data_dir = state.app_data_dir.clone();
    run(&state, "council.forget", move |conn, _| {
        council::forget(conn, &council_id)?;
        council::mailbox::clear(&app_data_dir, &council_id)
    })
    .await
}

async fn act(
    state: State<'_, AppState>,
    label: &'static str,
    council_id: String,
    action: Action,
) -> Result<String, String> {
    run_signed(&state, label, move |conn, key, now| {
        council::act(conn, key, &council_id, action, now)
    })
    .await
}

#[tauri::command]
pub async fn council_propose(
    state: State<'_, AppState>,
    council_id: String,
    draft: ProposalDraft,
    summary: String,
) -> Result<String, String> {
    let action = Action::Propose { draft, summary };
    act(state, "council.propose", council_id, action).await
}

#[tauri::command]
pub async fn council_vote(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
    ballot: Ballot,
) -> Result<String, String> {
    let action = Action::Vote {
        proposal_id,
        ballot,
    };
    act(state, "council.vote", council_id, action).await
}

#[tauri::command]
pub async fn council_comment(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
    parent_id: Option<String>,
    body: String,
) -> Result<String, String> {
    let action = Action::Comment {
        proposal_id,
        parent_id,
        body,
    };
    act(state, "council.comment", council_id, action).await
}

#[tauri::command]
pub async fn council_open_voting(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
) -> Result<String, String> {
    act(
        state,
        "council.open_voting",
        council_id,
        Action::Open { proposal_id },
    )
    .await
}

/// The assessments whose pass mark this council can change.
#[tauri::command]
pub async fn council_assessments(
    state: State<'_, AppState>,
    council_id: String,
) -> Result<Vec<CouncilAssessment>, String> {
    run(&state, "council.assessments", move |conn, now| {
        let council = council::Council::load(conn, &council_id)?;
        council::effects::assessments(conn, &council.charter.subject_field_id, now)
    })
    .await
}
