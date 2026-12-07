use crate::db::executor::DatabaseWorkload;
use crate::domain::guardian::{GuardianNotebook, NotebookCover};
use crate::guardian_notebooks;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

#[tauri::command]
pub async fn guardian_get_notebook(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<GuardianNotebook, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.notebook",
            move |db| guardian_notebooks::notebook(db.conn(), &link_id).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn guardian_get_my_cover(state: State<'_, AppState>) -> Result<NotebookCover, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.cover.get",
            move |db| guardian_notebooks::own_cover(db.conn()).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn guardian_set_my_cover(
    state: State<'_, AppState>,
    cover: NotebookCover,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.cover.set",
            move |db| {
                guardian_notebooks::save_own_cover(db.conn(), &cover).map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn guardian_list_local_notebooks(
    state: State<'_, AppState>,
) -> Result<Vec<crate::domain::guardian::LocalNotebook>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "guardian.notebook.local",
            move |db| guardian_notebooks::local_notebooks(db.conn()).map_err(|e| e.to_string()),
        )
        .await
}
