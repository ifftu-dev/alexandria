//! Global AI chat commands.
//!
//! The flow is prepare → review → start, and the chat turn
//! ([`crate::ai_chat::turn`]) owns it:
//!
//! * `chat_prepare_message` gathers the turn, fetches lesson bodies outside
//!   the database, and prepares the request as a stored snapshot. Nothing is
//!   sent. The result tells the UI where the request would go, what it
//!   contains, and whether the learner must review it.
//! * `chat_start_run` takes the snapshot id and the digest the learner saw,
//!   begins the turn (the request is rebuilt and refused if anything it
//!   depends on changed), and hands it to a run
//!   ([`crate::ai_chat::run`]) that streams the answer over a
//!   request-scoped channel while saving checkpoints; the turn completes
//!   the answer.
//!
//! While an assessment is in progress (see
//! [`crate::ai_access::no_attempt_in_progress`]):
//!
//! * Refused and flagged as an integrity event: the requests that reach a
//!   model or show model or practice content (prepare, start, practice
//!   attempt, hint and reveal, allowing a proposal).
//! * Refused without a flag: every other command that reads or changes
//!   chat state (threads, search, attachments, mode and model, listing
//!   models, guardian approval requests, memory writes, notes, declining a
//!   proposal, saved artifacts). The webview learns of an attempt only at
//!   its next status refresh, so a click in flight must not flag a learner.
//! * Open: status, listing threads, listing guardian approvals, listing
//!   memory, drafts, and cancelling a run, so the panel can still show its
//!   state, keep unsent text, and stop.

use std::time::Duration;

use alexandria_ai::model::Limits;
use alexandria_ai::{ModelChoices, Protocol};
use alexandria_studio::{gate, provider as studio_provider};
use serde::Serialize;
use tauri::ipc::Channel;

use super::with_conn;
use crate::ai_access::{self, GuardianApproval};
use crate::ai_chat::run::{self, ChatEvent};
use crate::ai_chat::store::{self, ChatBinding, ChatThread};
use crate::ai_chat::turn::{self, PreparedMessage, StartedRun};
use crate::ai_chat::vocab::{refuse, refused, ChatErrorCode};
use crate::ai_chat::{action, error_code, now, ops};
use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::profile::scope::ProfileLease;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

const CONTENT_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Serialize)]
pub struct ChatStatus {
    pub assessment_active: bool,
}

#[tauri::command]
pub async fn chat_status(state: State<'_, AppState>) -> Result<ChatStatus, String> {
    with_conn(&state, "chat.status", |conn| {
        Ok(ChatStatus {
            assessment_active: gate::assessment_in_progress(conn).map_err(|e| e.to_string())?,
        })
    })
    .await
}

#[tauri::command]
pub async fn chat_list_threads(state: State<'_, AppState>) -> Result<Vec<ChatThread>, String> {
    let runtime = state.ai_chat.clone();
    with_conn(&state, "chat.list-threads", move |conn| {
        ops::recover(conn, &runtime).map_err(|e| e.to_string())?;
        store::list_threads(conn, 200).map_err(|e| e.to_string())
    })
    .await
}

/// Searches the learner's own threads on this device. Nothing is sent.
#[tauri::command]
pub async fn chat_search_threads(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<store::SearchHit>, String> {
    with_conn(&state, "chat.search", move |conn| {
        ops::search_threads(conn, &query).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_create_thread(
    state: State<'_, AppState>,
    connection_id: Option<String>,
    model_id: Option<String>,
) -> Result<ChatThread, String> {
    with_conn(&state, "chat.create-thread", move |conn| {
        ops::create_thread(conn, connection_id.as_deref(), model_id.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_get_thread(
    state: State<'_, AppState>,
    thread_id: String,
) -> Result<ops::ThreadDetail, String> {
    let runtime = state.ai_chat.clone();
    with_conn(&state, "chat.get-thread", move |conn| {
        ops::thread_detail(conn, &runtime, &thread_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_rename_thread(
    state: State<'_, AppState>,
    thread_id: String,
    title: String,
) -> Result<ChatThread, String> {
    with_conn(&state, "chat.rename-thread", move |conn| {
        ops::rename_thread(conn, &thread_id, &title).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_set_thread_model(
    state: State<'_, AppState>,
    thread_id: String,
    connection_id: Option<String>,
    model_id: Option<String>,
) -> Result<ChatThread, String> {
    with_conn(&state, "chat.set-thread-model", move |conn| {
        ops::set_thread_model(conn, &thread_id, connection_id.as_deref(), model_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_delete_thread(
    state: State<'_, AppState>,
    thread_id: String,
) -> Result<(), String> {
    let runtime = state.ai_chat.clone();
    with_conn(&state, "chat.delete-thread", move |conn| {
        ops::delete_thread(conn, &runtime, &thread_id).map_err(|e| e.to_string())
    })
    .await
}

/// Attaches a published text lesson. Quizzes are monitored like assessments
/// in the course player, so their questions are never attached; neither are
/// assessments, interactive elements, or plugins.
#[tauri::command]
pub async fn chat_attach_lesson(
    state: State<'_, AppState>,
    thread_id: String,
    course_id: String,
    element_id: String,
) -> Result<ChatBinding, String> {
    with_conn(&state, "chat.attach-lesson", move |conn| {
        ops::attach(conn, &thread_id, &course_id, &element_id).map_err(|e| e.to_string())
    })
    .await
}

/// Attaches one of the learner's goals. Its path is recomputed at every
/// prepare, so the model sees proven skills as they are then.
#[tauri::command]
pub async fn chat_attach_goal(
    state: State<'_, AppState>,
    thread_id: String,
    goal_id: String,
) -> Result<ChatBinding, String> {
    with_conn(&state, "chat.attach-goal", move |conn| {
        ops::attach_goal(conn, &thread_id, &goal_id).map_err(|e| e.to_string())
    })
    .await
}

/// Attaches a single learner note from their notebook as chat context.
#[tauri::command]
pub async fn chat_attach_note(
    state: State<'_, AppState>,
    thread_id: String,
    note_id: String,
) -> Result<ChatBinding, String> {
    with_conn(&state, "chat.attach-note", move |conn| {
        ops::attach_note(conn, &thread_id, &note_id).map_err(|e| e.to_string())
    })
    .await
}

/// Attaches the learner's entire notebook (or all notes for a single course
/// when `course_id` is given) as chat context.
#[tauri::command]
pub async fn chat_attach_notebook(
    state: State<'_, AppState>,
    thread_id: String,
    course_id: Option<String>,
) -> Result<ChatBinding, String> {
    with_conn(&state, "chat.attach-notebook", move |conn| {
        ops::attach_notebook(conn, &thread_id, course_id.as_deref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_detach(
    state: State<'_, AppState>,
    thread_id: String,
    binding_id: String,
) -> Result<(), String> {
    with_conn(&state, "chat.detach", move |conn| {
        ops::detach(conn, &thread_id, &binding_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_get_draft(state: State<'_, AppState>, scope: String) -> Result<String, String> {
    with_conn(&state, "chat.get-draft", move |conn| {
        store::draft(conn, &scope).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_save_draft(
    state: State<'_, AppState>,
    scope: String,
    text: String,
) -> Result<(), String> {
    with_conn(&state, "chat.save-draft", move |conn| {
        store::save_draft(conn, &scope, &text, &now()).map_err(|e| e.to_string())
    })
    .await
}

fn resolve_target(
    connection: &alexandria_studio::model::StudioConnection,
) -> Result<alexandria_ai::Connection, String> {
    studio_provider::connection(connection).map_err(|e| {
        let reason = match &e {
            alexandria_studio::Error::Invalid(m) | alexandria_studio::Error::Unavailable(m) => {
                m.clone()
            }
            other => other.to_string(),
        };
        refuse(ChatErrorCode::of_connection(&e), reason)
    })
}

async fn list_saved_models(
    executor: &DatabaseExecutor,
    lease: &ProfileLease,
    connection_id: String,
) -> Result<Vec<String>, String> {
    let (connection, key) = executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "chat.list-models",
            move |db| ops::models_source(db.conn(), &connection_id).map_err(|e| e.to_string()),
        )
        .await?;
    let target = resolve_target(&connection)?;
    // A bad endpoint is refused before a sign-in is renewed.
    let resolved = target
        .resolve()
        .await
        .map_err(|e| format!("{}: {e}", error_code(&e)))?;
    let key = crate::ai_auth::credential::bearer_for(executor, lease, &connection, key, || Ok(()))
        .await?;
    listed_models(resolved, key.as_deref())
        .await
        .map(|choices| choices.models)
}

async fn listed_models(
    resolved: alexandria_ai::Resolved,
    key: Option<&str>,
) -> Result<ModelChoices, String> {
    let adapter = resolved
        .connect(key, Limits::default())
        .map_err(|e| format!("{}: {e}", error_code(&e)))?;
    adapter
        .list_models()
        .await
        .map(ModelChoices::from_listing)
        .map_err(|e| format!("{}: {e}", error_code(&e)))
}

async fn preview_models(
    executor: &DatabaseExecutor,
    lease: &ProfileLease,
    endpoint: String,
    location: String,
    protocol: Protocol,
    api_key: Option<String>,
) -> Result<ModelChoices, String> {
    let draft = executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "chat.preview-models",
            move |db| {
                ops::preview_models_target(db.conn(), &endpoint, &location, protocol)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    let target = resolve_target(&draft)?;
    let resolved = target
        .resolve()
        .await
        .map_err(|e| format!("{}: {e}", error_code(&e)))?;
    let key = api_key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    listed_models(resolved, key).await
}

/// Lists models offered by a saved connection. Sends no learning data.
#[tauri::command]
pub async fn chat_list_models(
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<String>, String> {
    list_saved_models(&state.db_executor, &state.profile_lease(), connection_id).await
}

/// Lists models offered by an unsaved connection during setup and suggests a
/// small model when one is listed. Saves nothing and sends no learning data.
#[tauri::command]
pub async fn chat_preview_models(
    state: State<'_, AppState>,
    endpoint: String,
    location: String,
    protocol: Protocol,
    api_key: Option<String>,
) -> Result<ModelChoices, String> {
    preview_models(
        &state.db_executor,
        &state.profile_lease(),
        endpoint,
        location,
        protocol,
        api_key,
    )
    .await
}

#[tauri::command]
pub async fn chat_request_guardian_approval(
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<GuardianApproval, String> {
    with_conn(&state, "chat.request-approval", move |conn| {
        ops::request_approval(conn, &connection_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_list_guardian_approvals(
    state: State<'_, AppState>,
) -> Result<Vec<GuardianApproval>, String> {
    with_conn(&state, "chat.list-approvals", |conn| {
        ai_access::approvals(conn).map_err(refused)
    })
    .await
}

// ─── prepare ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn chat_prepare_message(
    state: State<'_, AppState>,
    thread_id: String,
    text: Option<String>,
    regenerate_of: Option<String>,
    excluded_bindings: Option<Vec<String>>,
    excluded_memory: Option<Vec<String>>,
    include_history: Option<bool>,
) -> Result<PreparedMessage, String> {
    let gathered = with_conn(&state, "chat.prepare.gather", move |conn| {
        turn::gather(
            conn,
            turn::Inputs {
                thread_id: &thread_id,
                text,
                regenerate_of,
                excluded_bindings: &excluded_bindings.unwrap_or_default(),
                excluded_memory: &excluded_memory.unwrap_or_default(),
                include_history: include_history.unwrap_or(true),
            },
        )
    })
    .await?;

    // Fetch lesson bodies that are not stored inline, outside the database.
    let mut fetched: Vec<turn::Fetched> = Vec::new();
    for blob in gathered.blobs_to_fetch() {
        let Some(blob) = blob else {
            fetched.push(None);
            continue;
        };
        let resolver = state.resolver.lock().await.as_ref().cloned();
        let content = match resolver {
            None => Err("content store unavailable".to_string()),
            Some(resolver) => tokio::time::timeout(CONTENT_FETCH_TIMEOUT, resolver.resolve(blob))
                .await
                .map_err(|_| "timed out".to_string())
                .and_then(|r| {
                    r.map(|r| r.bytes.to_vec())
                        .map_err(|_| "unavailable".to_string())
                }),
        };
        fetched.push(Some(content));
    }

    with_conn(&state, "chat.prepare.snapshot", move |conn| {
        turn::prepare(conn, gathered, &fetched)
    })
    .await
}

// ─── start ───────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn chat_start_run(
    state: State<'_, AppState>,
    prepare_id: String,
    digest: String,
    client_request_id: String,
    on_event: Channel<ChatEvent>,
) -> Result<StartedRun, String> {
    let runtime = state.ai_chat.clone();
    let started = {
        let runtime = runtime.clone();
        let client_request_id = client_request_id.clone();
        with_conn(&state, "chat.start", move |conn| {
            turn::begin(conn, &runtime, &prepare_id, &digest, &client_request_id)
        })
        .await
    };
    let started = match started {
        Ok(started) => started,
        Err(error) if error.starts_with("duplicate:") => {
            // The same send arrived twice. Report the existing run; send nothing.
            let run_id = error.trim_start_matches("duplicate:").to_string();
            return with_conn(&state, "chat.start.existing", move |conn| {
                let run = store::run_by_client_request(conn, &client_request_id)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| refuse(ChatErrorCode::NotFound, "run"))?;
                Ok(StartedRun {
                    run_id,
                    thread_id: run.thread_id,
                    user_message: store::message(conn, &run.user_message_id)
                        .map_err(|e| e.to_string())?,
                    assistant_message: store::message(conn, &run.assistant_message_id)
                        .map_err(|e| e.to_string())?,
                    existing: true,
                })
            })
            .await;
        }
        Err(error) => return Err(error),
    };
    let db = run::ExecutorStore {
        executor: state.db_executor.clone(),
        lease: state.profile_lease(),
    };
    let slot = match runtime.register(&started.run.run_id) {
        Ok(slot) => slot,
        Err(reason) => {
            run::abandon(&db, &started.run, "too_many_runs").await;
            return Err(reason.into());
        }
    };
    let response = started.run.clone();
    let (source, begun) = run::ProviderStream::new(db.clone(), started);
    let sink = move |event: ChatEvent| {
        // The panel may be closed; the answer still completes and is saved.
        let _ = on_event.send(event);
    };
    let lease = db.lease.clone();
    let titles = run::ProviderTitle { db: db.clone() };
    let task = run::Run::new(begun, db, source, sink, slot).titled_by(titles);
    state
        .profile_operations
        .spawn_job(crate::jobs::ProfileJob::ChatAnswer, async move {
            let _ = lease.run_until_closed(task.drive()).await;
        })
        .await;
    Ok(response)
}

#[tauri::command]
pub async fn chat_cancel_run(state: State<'_, AppState>, run_id: String) -> Result<bool, String> {
    Ok(state.ai_chat.cancel(&run_id))
}

#[tauri::command]
pub async fn chat_set_thread_mode(
    state: State<'_, AppState>,
    thread_id: String,
    mode: String,
) -> Result<ChatThread, String> {
    with_conn(&state, "chat.set-mode", move |conn| {
        ops::set_thread_mode(conn, &thread_id, &mode).map_err(|e| e.to_string())
    })
    .await
}

/// Checks a practice answer here, without asking a model.
#[tauri::command]
pub async fn chat_practice_attempt(
    state: State<'_, AppState>,
    item_id: String,
    answer: String,
) -> Result<store::PracticeView, String> {
    with_conn(&state, "chat.practice-attempt", move |conn| {
        ops::practice_attempt(conn, &item_id, &answer).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_practice_hint(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<store::PracticeView, String> {
    with_conn(&state, "chat.practice-hint", move |conn| {
        ops::practice_hint(conn, &item_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_practice_reveal(
    state: State<'_, AppState>,
    item_id: String,
) -> Result<store::PracticeView, String> {
    with_conn(&state, "chat.practice-reveal", move |conn| {
        ops::practice_reveal(conn, &item_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_list_memory(
    state: State<'_, AppState>,
) -> Result<Vec<store::MemoryItem>, String> {
    with_conn(&state, "chat.list-memory", |conn| {
        store::list_memory(conn).map_err(|e| e.to_string())
    })
    .await
}

/// The learner adds an item directly. It is approved: they wrote it.
#[tauri::command]
pub async fn chat_add_memory(
    state: State<'_, AppState>,
    kind: String,
    content: String,
) -> Result<store::MemoryItem, String> {
    with_conn(&state, "chat.add-memory", move |conn| {
        ops::add_memory(conn, &kind, &content).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_approve_memory(
    state: State<'_, AppState>,
    memory_id: String,
    content: Option<String>,
) -> Result<store::MemoryItem, String> {
    with_conn(&state, "chat.approve-memory", move |conn| {
        ops::approve_memory(conn, &memory_id, content.as_deref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn chat_update_memory(
    state: State<'_, AppState>,
    memory_id: String,
    content: Option<String>,
    active: Option<bool>,
) -> Result<store::MemoryItem, String> {
    with_conn(&state, "chat.update-memory", move |conn| {
        ops::update_memory(conn, &memory_id, content.as_deref(), active).map_err(|e| e.to_string())
    })
    .await
}

/// Forgets an item or dismisses a suggestion.
#[tauri::command]
pub async fn chat_forget_memory(
    state: State<'_, AppState>,
    memory_id: String,
) -> Result<(), String> {
    with_conn(&state, "chat.forget-memory", move |conn| {
        ops::forget_memory(conn, &memory_id).map_err(|e| e.to_string())
    })
    .await
}

/// Saves a finished answer as a note.
#[tauri::command]
pub async fn chat_save_note(
    state: State<'_, AppState>,
    message_id: String,
    title: String,
) -> Result<store::Artifact, String> {
    with_conn(&state, "chat.save-note", move |conn| {
        ops::save_note(conn, &message_id, &title).map_err(|e| e.to_string())
    })
    .await
}

/// Carries out a proposal from the chat, once the learner allows it. A new
/// goal carries the skills the learner picked. See [`crate::ai_chat::action`].
#[tauri::command]
pub async fn chat_allow_action(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    artifact_id: String,
    skill_ids: Option<Vec<String>>,
) -> Result<store::Artifact, String> {
    let allowed = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "chat.allow-action",
            move |db| action::allow(db, &artifact_id, skill_ids.as_deref(), &now()),
        )
        .await?;
    if allowed.goals_changed {
        use tauri::Emitter;
        let _ = app.emit(
            "settings-changed",
            serde_json::json!({ "key": "learner.targets" }),
        );
    }
    Ok(allowed.artifact)
}

/// Records that the learner declined a proposal from the chat.
#[tauri::command]
pub async fn chat_decline_action(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<store::Artifact, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "chat.decline-action",
            move |db| action::decline(db, &artifact_id, &now()),
        )
        .await
}

/// Deletes a saved note or flashcard set.
#[tauri::command]
pub async fn chat_delete_artifact(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<(), String> {
    with_conn(&state, "chat.delete-artifact", move |conn| {
        ops::delete_artifact(conn, &artifact_id).map_err(|e| e.to_string())
    })
    .await
}

/// Every saved note and flashcard set, newest first.
#[tauri::command]
pub async fn chat_list_artifacts(
    state: State<'_, AppState>,
) -> Result<Vec<store::Artifact>, String> {
    with_conn(&state, "chat.list-artifacts", |conn| {
        ops::saved_artifacts(conn).map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use alexandria_ai::Protocol;
    use alexandria_studio::model::StudioConnection;
    use alexandria_studio::store as studio_store;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::ai_chat::turn::fixtures::connection;
    use crate::db::executor::DatabaseExecutor;
    use crate::db::Database;
    use crate::profile::scope::{Admission, ProfileLease};

    struct TestEnv {
        shared: Arc<Mutex<Option<Database>>>,
        executor: DatabaseExecutor,
        lease: ProfileLease,
    }

    impl TestEnv {
        fn new() -> Self {
            let db = Database::open_in_memory().unwrap();
            db.run_migrations().unwrap();
            let shared = Arc::new(Mutex::new(Some(db)));
            let admission = Admission::default();
            let session = admission.close();
            assert!(admission.open(&session));
            let lease = admission.admit(&session).unwrap();
            Self {
                executor: DatabaseExecutor::new(shared.clone()),
                shared,
                lease,
            }
        }

        fn conn<T>(&self, f: impl FnOnce(&rusqlite::Connection) -> T) -> T {
            let guard = self.shared.lock().unwrap();
            f(guard.as_ref().unwrap().conn())
        }
    }

    async fn serve_models(body: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        });
        endpoint
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn relisting_models_for_a_saved_connection_leaves_the_saved_model_unchanged() {
        let endpoint = serve_models(
            r#"{"data":[{"id":"qwen3-32b"},{"id":"llama3.2:3b"},{"id":"jev-1.13.0"}]}"#,
        )
        .await;
        let env = TestEnv::new();
        env.conn(|c| connection(c, "c1", "local", &endpoint, None));
        let before = env.conn(|c| studio_store::connection(c, "c1").unwrap());
        assert_eq!(before.value.model, "llama3.1:8b");

        let choices = list_saved_models(&env.executor, &env.lease, "c1".into())
            .await
            .unwrap();
        assert_eq!(choices, ["llama3.2:3b", "qwen3-32b"]);

        let after = env.conn(|c| studio_store::connection(c, "c1").unwrap());
        assert_eq!(after.value.model, before.value.model);
        assert_eq!(after.revision, before.revision);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn previewing_models_for_setup_suggests_a_small_model_without_saving() {
        let endpoint = serve_models(
            r#"{"data":[{"id":"llama3.1:70b"},{"id":"llama3.2:3b"},{"id":"provider/jev-1.14.0"}]}"#,
        )
        .await;
        let env = TestEnv::new();

        let choices = preview_models(
            &env.executor,
            &env.lease,
            endpoint,
            "local".into(),
            Protocol::Compatible,
            None,
        )
        .await
        .unwrap();
        assert_eq!(choices.suggested.as_deref(), Some("llama3.2:3b"));
        assert_eq!(choices.models, vec!["llama3.1:70b", "llama3.2:3b"]);

        let saved: Vec<alexandria_studio::model::StudioDocument<StudioConnection>> =
            env.conn(|c| studio_store::list(c, "connection").unwrap());
        assert!(saved.is_empty());
    }
}
