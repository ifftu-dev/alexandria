//! Applying to an opening and taking it back. The flows live in
//! [`crate::applications`]; these commands give them the profile's database
//! and the holder's identity. No result carries the application's token.

use super::opportunities;
use crate::applications::{self, errors, Ctx, Opening};
use crate::credentials::Issuer;
use crate::db::executor::DatabaseWorkload;
use crate::domain::application::{
    Application, ApplicationDetail, ApplicationForm, ApplicationShare, EmployerViewPreview,
    LearningPlan, SharePreview,
};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

async fn holder(state: &State<'_, AppState>) -> Result<String, String> {
    Ok(Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|_| errors::CREDENTIAL)?
        .did()
        .as_str()
        .to_string())
}

macro_rules! ctx {
    ($state:expr, $lease:ident) => {
        let $lease = $state.profile_lease();
        let $lease = Ctx {
            executor: &$state.db_executor,
            lease: &$lease,
            workload: DatabaseWorkload::Learner,
        };
    };
}

/// Apply to an opportunity this device opened. The listing reference,
/// invitation included, is read from the stored opportunity and never
/// crosses to the frontend.
#[tauri::command]
pub async fn application_start(
    state: State<'_, AppState>,
    opportunity_id: String,
) -> Result<ApplicationDetail, String> {
    let opening = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "applications.opening",
            move |db| opening(db.conn(), &opportunity_id),
        )
        .await?;
    ctx!(state, ctx);
    applications::start(ctx, opening).await
}

fn opening(conn: &rusqlite::Connection, opportunity_id: &str) -> Result<Opening, String> {
    let unavailable = |_| errors::UNAVAILABLE.to_string();
    let link = opportunities::stored_ref(conn, opportunity_id)
        .map_err(unavailable)?
        .ok_or(errors::UNAVAILABLE)?;
    let opportunity = opportunities::get(conn, opportunity_id)
        .map_err(unavailable)?
        .ok_or(errors::UNAVAILABLE)?;
    Ok(Opening {
        cloud_origin: link.cloud_origin,
        org_id: link.org_id,
        listing_id: link.listing_id,
        listing_revision: opportunity.revision,
        invite_token: link.invite,
        opportunity_id: Some(opportunity.id),
        organisation: opportunity.organisation,
        title: opportunity.title,
    })
}

#[tauri::command]
pub async fn application_list(state: State<'_, AppState>) -> Result<Vec<Application>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "applications.list",
            |db| applications::store::list(db.conn()),
        )
        .await
}

#[tauri::command]
pub async fn application_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<ApplicationDetail, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "applications.get",
            move |db| applications::store::detail(db.conn(), &id),
        )
        .await
}

#[tauri::command]
pub async fn application_save(
    state: State<'_, AppState>,
    id: String,
    form: ApplicationForm,
) -> Result<ApplicationDetail, String> {
    ctx!(state, ctx);
    applications::save(ctx, &id, form).await
}

#[tauri::command]
pub async fn application_share_preview(
    state: State<'_, AppState>,
    id: String,
    credential_id: String,
) -> Result<SharePreview, String> {
    let holder = holder(&state).await?;
    ctx!(state, ctx);
    applications::preview(ctx, &holder, &id, &credential_id).await
}

#[tauri::command]
pub async fn application_share_stage(
    state: State<'_, AppState>,
    id: String,
    credential_id: String,
    share_days: i64,
) -> Result<ApplicationShare, String> {
    let holder = holder(&state).await?;
    ctx!(state, ctx);
    applications::stage(ctx, &holder, &id, &credential_id, share_days).await
}

#[tauri::command]
pub async fn application_share_unstage(
    state: State<'_, AppState>,
    id: String,
    share_id: String,
) -> Result<(), String> {
    ctx!(state, ctx);
    applications::unstage(ctx, &id, &share_id).await
}

#[tauri::command]
pub async fn application_employer_view(
    state: State<'_, AppState>,
    id: String,
) -> Result<EmployerViewPreview, String> {
    let detail = application_get(state, id).await?;
    Ok(applications::employer_view(&detail))
}

#[tauri::command]
pub async fn application_submit(
    state: State<'_, AppState>,
    id: String,
) -> Result<Application, String> {
    let holder = holder(&state).await?;
    ctx!(state, ctx);
    applications::submit(ctx, &holder, &id).await
}

/// Send the applications a guardian allowed. Called when an answer arrives;
/// the background pass sends them too. Answers how many were sent.
#[tauri::command]
pub async fn application_guardian_finish(state: State<'_, AppState>) -> Result<usize, String> {
    let holder = holder(&state).await?;
    ctx!(state, ctx);
    applications::submit_approved(ctx, &holder, None).await
}

#[tauri::command]
pub async fn application_share_revoke(
    state: State<'_, AppState>,
    id: String,
    share_id: String,
) -> Result<ApplicationShare, String> {
    ctx!(state, ctx);
    applications::revoke_share(ctx, &id, &share_id).await
}

#[tauri::command]
pub async fn application_withdraw(
    state: State<'_, AppState>,
    id: String,
) -> Result<Application, String> {
    ctx!(state, ctx);
    applications::withdraw(ctx, &id).await
}

/// Retry what waits, then read the application's stage, messages, rounds and
/// feedback. New events also become inbox rows, announced here.
#[tauri::command]
pub async fn application_sync(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ApplicationDetail, String> {
    let lease = state.profile_lease();
    let holder = holder(&state).await?;
    ctx!(state, ctx);
    if let Err(error) = applications::submit_approved(ctx, &holder, Some(&id)).await {
        log::debug!("approved application: {error}");
    }
    let (detail, news) = applications::sync(ctx, &id).await?;
    for row in &news {
        crate::notifications::announce(&app, lease.session_id(), row);
    }
    Ok(detail)
}

/// Report that the employer did not join a booked interview.
#[tauri::command]
pub async fn application_report_no_show(
    state: State<'_, AppState>,
    id: String,
    round_id: String,
) -> Result<ApplicationDetail, String> {
    ctx!(state, ctx);
    applications::report_no_show(ctx, &id, &round_id).await
}

/// The learning plan from received feedback, computed on this device.
#[tauri::command]
pub async fn application_learning_plan(
    state: State<'_, AppState>,
    id: String,
) -> Result<LearningPlan, String> {
    ctx!(state, ctx);
    applications::learning_plan(ctx, &id).await
}

#[tauri::command]
pub async fn application_learning_plan_made(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    ctx!(state, ctx);
    applications::plan_made(ctx, &id).await
}

#[tauri::command]
pub async fn application_messages_read(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    ctx!(state, ctx);
    applications::messages_read(ctx, &id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn the_opening_comes_from_the_stored_opportunity_with_its_invitation() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO opportunities (id, cloud_origin, org_id, listing_id, invite_token,
                     version_id, revision, organisation, title, details_json, stages_json,
                     groups_json, notices_json, source, opened_at, refreshed_at)
                 VALUES ('opp-1', 'https://cloud.example', 'org-1', 'listing-1', 'invite',
                     'v-1', 4, 'Example Org', 'Engineer', '{}', '[]', '[]', '[]', 'link',
                     '2026-12-20T00:00:00Z', '2026-12-20T00:00:00Z')",
                [],
            )
            .unwrap();
        let found = opening(db.conn(), "opp-1").unwrap();
        assert_eq!(found.cloud_origin, "https://cloud.example");
        assert_eq!(
            (found.org_id.as_str(), found.listing_id.as_str()),
            ("org-1", "listing-1")
        );
        assert_eq!(found.listing_revision, 4);
        assert_eq!(found.invite_token.as_deref(), Some("invite"));
        assert_eq!(found.opportunity_id.as_deref(), Some("opp-1"));
        assert_eq!(found.organisation, "Example Org");
        assert_eq!(
            opening(db.conn(), "missing").unwrap_err(),
            errors::UNAVAILABLE
        );
    }
}
