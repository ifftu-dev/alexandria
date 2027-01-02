use super::with_conn;
use crate::domain::guardian::{
    NotebookWork, RecallRating, SaveQuestionRequest, SavedRecallQuestion,
};
use crate::learner_notebook;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

#[tauri::command]
pub async fn notebook_questions(
    state: State<'_, AppState>,
) -> Result<Vec<SavedRecallQuestion>, String> {
    with_conn(&state, "notebook.questions", |conn| {
        learner_notebook::questions(conn).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn notebook_save_question(
    state: State<'_, AppState>,
    req: SaveQuestionRequest,
) -> Result<(), String> {
    with_conn(&state, "notebook.save-question", move |conn| {
        learner_notebook::save_question(conn, &req).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn notebook_review_question(
    state: State<'_, AppState>,
    id: String,
    rating: RecallRating,
) -> Result<(), String> {
    with_conn(&state, "notebook.review-question", move |conn| {
        learner_notebook::review_question(conn, &id, rating).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn notebook_work(state: State<'_, AppState>) -> Result<Vec<NotebookWork>, String> {
    with_conn(&state, "notebook.work", |conn| {
        learner_notebook::work(conn, super::identity::local_did(conn)).map_err(|e| e.to_string())
    })
    .await
}
