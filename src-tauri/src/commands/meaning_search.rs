use crate::profile::scope::ProfileState as State;
use crate::{db::executor::DatabaseWorkload, model_packs::SearchPackStore, AppState};
use alexandria_studio::{
    keyword_search::KeywordHit,
    meaning_search::{search, Results},
};
use std::sync::Arc;

use crate::settings::{registry::keys::UI_SEARCH_PACK_OFFER_SEEN, SettingsStore};

#[tauri::command]
pub async fn claim_search_pack_offer(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    store: tauri::State<'_, SearchPackStore>,
) -> Result<Option<u64>, String> {
    if !cfg!(feature = "meaning-search-preview") {
        return Ok(None);
    }
    let Some(bytes) = store.offer_size_if_absent().map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let claimed = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "palette.claim_offer",
            |db| claim_offer(db.conn()).map_err(|e| e.to_string()),
        )
        .await?;
    if claimed {
        super::settings::emit_changed(&app, Some(UI_SEARCH_PACK_OFFER_SEEN.key));
    }
    Ok(claimed.then_some(bytes))
}

// The executor holds the profile database lock across both operations.
fn claim_offer(conn: &rusqlite::Connection) -> Result<bool, crate::settings::store::SettingsError> {
    if SettingsStore::try_get(conn, &UI_SEARCH_PACK_OFFER_SEEN)? {
        return Ok(false);
    }
    SettingsStore::set(conn, UI_SEARCH_PACK_OFFER_SEEN, true)?;
    Ok(true)
}

/// The caller supplies the existing substring results in their display order.
/// No search text, candidates, correction or vectors enter a transport.
#[tauri::command]
pub async fn meaning_search(
    state: State<'_, AppState>,
    store: tauri::State<'_, SearchPackStore>,
    query: String,
    substrings: Vec<KeywordHit>,
) -> Result<Results, String> {
    run(
        &state.db_executor,
        state.profile_lease(),
        &store,
        query,
        substrings,
        cfg!(feature = "meaning-search-preview"),
    )
    .await
}

async fn run(
    executor: &crate::db::executor::DatabaseExecutor,
    lease: crate::profile::scope::ProfileLease,
    store: &SearchPackStore,
    query: String,
    substrings: Vec<KeywordHit>,
    enabled: bool,
) -> Result<Results, String> {
    store.record_query();
    let mut embedding = None;
    if enabled && !query.trim().is_empty() {
        if let Some(model) = store.ready_encoder() {
            let worker = model.clone();
            let text = query.clone();
            let result = tokio::task::spawn_blocking(move || worker.query(&text)).await;
            if store
                .ready_encoder()
                .is_some_and(|current| Arc::ptr_eq(&current, &model))
            {
                embedding = result
                    .ok()
                    .flatten()
                    .map(|vector| (model.revision.clone(), vector));
            }
        }
    }
    executor
        .execute(
            DatabaseWorkload::Learner,
            lease,
            "palette.meaning_search",
            move |db| {
                let mut results = search(
                    db.conn(),
                    &query,
                    embedding.as_ref().map(|(r, v)| (r.as_str(), v)),
                    substrings,
                );
                let stopped = crate::council::effects::stopped_courses(db.conn())
                    .map_err(|e| e.to_string())?;
                let found = results.hits.len();
                results
                    .hits
                    .retain(|hit| !super::keyword_search::is_one_of(&stopped, &hit.entry));
                if results.hits.len() < found {
                    // The correction may be a word only that course has.
                    results.corrected_query = None;
                }
                let later =
                    crate::overlap::arrival::later_matches(db.conn()).map_err(|e| e.to_string())?;
                results
                    .hits
                    .sort_by_key(|hit| super::keyword_search::is_one_of(&later, &hit.entry));
                Ok(results)
            },
        )
        .await
}

#[cfg(test)]
mod tests;
