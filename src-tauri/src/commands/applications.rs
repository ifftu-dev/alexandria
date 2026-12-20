//! Applying to an opening and taking it back. The flows live in
//! [`crate::applications`]; these commands give them the profile's database
//! and the holder's identity. No result carries the application's token.

use crate::applications::{self, errors, Ctx, Opening};
use crate::credentials::Issuer;
use crate::db::executor::DatabaseWorkload;
use crate::domain::application::{
    Application, ApplicationDetail, ApplicationForm, ApplicationShare, EmployerViewPreview,
    SharePreview,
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

#[tauri::command]
pub async fn application_start(
    state: State<'_, AppState>,
    opening: Opening,
) -> Result<ApplicationDetail, String> {
    ctx!(state, ctx);
    applications::start(ctx, opening).await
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

#[tauri::command]
pub async fn application_sync(
    state: State<'_, AppState>,
    id: String,
) -> Result<ApplicationDetail, String> {
    ctx!(state, ctx);
    applications::sync(ctx, &id).await
}
