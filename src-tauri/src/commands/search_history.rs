use crate::db::executor::DatabaseWorkload;
use crate::profile::scope::ProfileState as State;
use crate::search_history::{self, OpenedItem, SearchHistory};
use crate::AppState;
use chrono::Utc;

#[tauri::command]
pub async fn search_history_list(state: State<'_, AppState>) -> Result<SearchHistory, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "search_history.list",
            move |db| {
                search_history::list(db.conn(), Utc::now().timestamp_millis())
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn search_history_record(
    state: State<'_, AppState>,
    query: Option<String>,
    item: OpenedItem,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "search_history.record",
            move |db| {
                search_history::record(
                    db.conn(),
                    query.as_deref(),
                    &item,
                    Utc::now().timestamp_millis(),
                )
                .map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn search_history_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "search_history.delete",
            move |db| search_history::delete(db.conn(), &id).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn search_history_clear(state: State<'_, AppState>) -> Result<SearchHistory, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "search_history.clear",
            move |db| {
                search_history::clear(db.conn(), Utc::now().timestamp_millis())
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn search_history_restore(
    state: State<'_, AppState>,
    history: SearchHistory,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "search_history.restore",
            move |db| {
                search_history::restore(db.conn(), &history, Utc::now().timestamp_millis())
                    .map_err(|e| e.to_string())
            },
        )
        .await
}
