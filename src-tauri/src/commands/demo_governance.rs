//! Commands for the demo council. See `crate::demo_governance`.

use crate::db::{executor::DatabaseWorkload, with_transaction, Database};
use crate::demo_governance::{self as demo, DemoGovernanceError};
use crate::domain::demo_governance::*;
use crate::network_profile::embedded_preprod;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// The network id, and whether the demo runs on it.
fn network() -> Result<(String, bool), String> {
    let profile = embedded_preprod().map_err(|e| e.to_string())?;
    Ok((profile.network_id.clone(), demo::is_demo_network(profile)))
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Every write needs a council that the test-data picker installed, so no
/// command here can create one.
fn when_seeded<T>(
    db: &Database,
    operation: impl FnOnce(&Database) -> Result<T, DemoGovernanceError>,
) -> Result<T, DemoGovernanceError> {
    if !demo::is_seeded(db.conn())? {
        return Err(DemoGovernanceError::Inactive);
    }
    operation(db)
}

/// Run a write against the demo tables in one transaction, refusing it off
/// test networks and before the council is seeded.
async fn write<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    operation: impl FnOnce(&Database) -> Result<T, DemoGovernanceError> + Send + 'static,
) -> Result<T, String> {
    if !network()?.1 {
        return Err(DemoGovernanceError::Inactive.to_string());
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            label,
            move |db| {
                with_transaction(db.conn(), || {
                    when_seeded(db, operation).map_err(|e| e.to_string())
                })
            },
        )
        .await
}

#[tauri::command]
pub async fn demo_governance_view(
    state: State<'_, AppState>,
) -> Result<DemoGovernanceView, String> {
    let (network_id, active) = network()?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "demo_governance.view",
            move |db| {
                with_transaction(db.conn(), || {
                    demo::view(db.conn(), now(), &network_id, active).map_err(|e| e.to_string())
                })
            },
        )
        .await
}

#[tauri::command]
pub async fn demo_governance_vote(
    state: State<'_, AppState>,
    proposal_id: String,
    ballot: String,
) -> Result<(), String> {
    write(&state, "demo_governance.vote", move |db| {
        demo::vote(db.conn(), now(), &proposal_id, &ballot)
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_comment(
    state: State<'_, AppState>,
    proposal_id: String,
    parent_id: Option<String>,
    body: String,
) -> Result<String, String> {
    write(&state, "demo_governance.comment", move |db| {
        demo::comment(db.conn(), now(), &proposal_id, parent_id.as_deref(), &body)
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_propose(
    state: State<'_, AppState>,
    draft: DemoProposalDraft,
) -> Result<String, String> {
    write(&state, "demo_governance.propose", move |db| {
        demo::propose(db.conn(), now(), &draft)
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_advance(
    state: State<'_, AppState>,
    proposal_id: String,
) -> Result<(), String> {
    write(&state, "demo_governance.advance", move |db| {
        demo::advance(db.conn(), now(), &proposal_id)
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_set_member(
    state: State<'_, AppState>,
    member: bool,
) -> Result<(), String> {
    write(&state, "demo_governance.set_member", move |db| {
        demo::set_member(db.conn(), member)
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_clear(state: State<'_, AppState>) -> Result<(), String> {
    write(&state, "demo_governance.clear", |db| demo::clear(db.conn())).await
}

#[tauri::command]
pub async fn demo_governance_reset(state: State<'_, AppState>) -> Result<(), String> {
    write(&state, "demo_governance.reset", |db| {
        demo::reset(db.conn(), now())
    })
    .await
}

#[tauri::command]
pub async fn demo_governance_assessments(
    state: State<'_, AppState>,
) -> Result<Vec<DemoAssessmentOption>, String> {
    if !network()?.1 {
        return Ok(Vec::new());
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "demo_governance.assessments",
            |db| demo::assessment_options(db.conn(), now()).map_err(|e| e.to_string()),
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_write_creates_a_council_that_was_not_seeded() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let reset = |db: &Database| demo::reset(db.conn(), now());
        assert_eq!(when_seeded(&db, reset), Err(DemoGovernanceError::Inactive));
        assert!(!demo::is_seeded(db.conn()).unwrap());
        demo::ensure_seeded(db.conn(), now()).unwrap();
        when_seeded(&db, reset).unwrap();
    }
}
