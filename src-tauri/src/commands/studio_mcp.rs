#[cfg(all(desktop, unix))]
use std::sync::atomic::Ordering;

use crate::profile::scope::ProfileState as State;
use alexandria_studio::{
    grants::{Activity, StudioGrant},
    Error as StudioError,
};
use serde::Serialize;
use std::collections::HashMap;

use super::studio::with_db;
use crate::AppState;

#[derive(Debug, Serialize)]
pub struct StudioAssistantAccess {
    /// Whether this platform supports assistant access. The listener itself
    /// opens with the first grant, which reports a failure to open.
    pub available: bool,
    pub grants: Vec<StudioGrant>,
    /// What each assistant read, newest first, by grant id.
    pub activity: HashMap<String, Vec<Activity>>,
}

#[derive(Debug, Serialize)]
pub struct StudioAssistantGrant {
    pub grant: StudioGrant,
    pub connection_file: String,
}

#[tauri::command]
pub async fn studio_assistant_access(
    state: State<'_, AppState>,
) -> Result<StudioAssistantAccess, String> {
    // The last grant may have expired rather than been revoked.
    #[cfg(all(desktop, unix))]
    if state.studio.broker.lock().await.is_some() && live_grants(&state).is_empty() {
        let _gate = state.studio.broker_gate.write().await;
        close_unless_granted(&state).await;
    }
    with_db(&state, |_| {
        let grants = state
            .studio
            .grants
            .lock()
            .map_err(|_| StudioError::Unavailable("Assistant access unavailable".into()))?;
        let now = chrono::Utc::now().timestamp();
        #[cfg(all(desktop, unix))]
        if let Ok(dir) = alexandria_studio::broker::private_directory(&state.app_data_dir) {
            alexandria_studio::broker::prune_connections(&dir, &grants, now);
        }
        let list = grants.list(now);
        let activity = list
            .iter()
            .map(|g| (g.id.clone(), grants.activity(&g.id)))
            .collect();
        Ok(StudioAssistantAccess {
            available: cfg!(all(desktop, unix)),
            grants: list,
            activity,
        })
    })
}

#[tauri::command]
pub async fn studio_revoke_assistant(
    state: State<'_, AppState>,
    grant_id: String,
) -> Result<(), String> {
    let _gate = state.studio.broker_gate.write().await;
    let revoked = with_db(&state, |_| {
        let mut grants = state
            .studio
            .grants
            .lock()
            .map_err(|_| StudioError::Unavailable("Assistant access unavailable".into()))?;
        #[cfg(all(desktop, unix))]
        if let Ok(dir) = alexandria_studio::broker::private_directory(&state.app_data_dir) {
            alexandria_studio::broker::revoke_connection(&dir, &mut grants, &grant_id);
            return Ok(());
        }
        grants.revoke(&grant_id);
        Ok(())
    });
    #[cfg(all(desktop, unix))]
    close_unless_granted(&state).await;
    revoked
}

#[tauri::command]
pub async fn studio_grant_assistant(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    client_name: String,
    scopes: Vec<String>,
) -> Result<StudioAssistantGrant, String> {
    grant_assistant(app, state, client_name, scopes).await
}

async fn grant_assistant<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    client_name: String,
    scopes: Vec<String>,
) -> Result<StudioAssistantGrant, String> {
    #[cfg(all(desktop, unix))]
    {
        use alexandria_studio::broker;
        let _gate = state.studio.broker_gate.write().await;
        open(&app, &state).await.map_err(|e| e.to_string())?;
        let issued = with_db(&state, |_| {
            let dir =
                broker::private_directory(&state.app_data_dir).map_err(StudioError::Unavailable)?;
            let mut grants = state
                .studio
                .grants
                .lock()
                .map_err(|_| StudioError::Unavailable("Assistant access unavailable".into()))?;
            let (grant, file) = broker::issue_connection(
                &dir,
                &mut grants,
                client_name,
                scopes,
                state.studio.epoch.load(Ordering::SeqCst),
                chrono::Utc::now().timestamp(),
            )?;
            Ok(StudioAssistantGrant {
                grant,
                connection_file: file.to_string_lossy().into_owned(),
            })
        });
        // A refused first grant leaves nothing to listen for.
        close_unless_granted(&state).await;
        issued
    }
    #[cfg(not(all(desktop, unix)))]
    {
        let _ = (app, state, client_name, scopes);
        Err("unavailable: local assistant access currently requires macOS or Linux".into())
    }
}

#[cfg(all(desktop, unix))]
struct AppBroker<R: tauri::Runtime>(tauri::AppHandle<R>);

#[cfg(all(desktop, unix))]
impl<R: tauri::Runtime> AppBroker<R> {
    fn state(&self) -> &AppState {
        use tauri::Manager;
        self.0.state::<AppState>().inner()
    }
}

#[cfg(all(desktop, unix))]
impl<R: tauri::Runtime> alexandria_studio::broker::BrokerHost for AppBroker<R> {
    fn gate(&self) -> &tokio::sync::RwLock<()> {
        &self.state().studio.broker_gate
    }

    fn grants(&self) -> &std::sync::Mutex<alexandria_studio::grants::Grants> {
        &self.state().studio.grants
    }

    fn epoch(&self) -> u64 {
        self.state().studio.epoch.load(Ordering::SeqCst)
    }

    fn with_db(
        &self,
        f: &mut dyn FnMut(&rusqlite::Connection) -> alexandria_studio::Result<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        with_db(self.state(), |db| f(db))
    }

    fn report_attempt_flag(&self, db: &rusqlite::Connection, flag: &str) {
        if let Err(error) = crate::sentinel::snapshots::record_backend_flag(db, flag) {
            log::warn!("assistant broker: could not record {flag}: {error}");
        }
    }

    fn fetch_content(&self, blob: &str) -> alexandria_studio::broker::ContentFuture<'_> {
        let blob = blob.to_string();
        Box::pin(async move {
            let resolver = self
                .state()
                .resolver
                .lock()
                .await
                .as_ref()
                .cloned()
                .ok_or_else(|| "content resolver unavailable".to_string())?;
            let resolved = resolver
                .resolve(&blob)
                .await
                .map_err(|error| error.to_string())?;
            Ok(resolved.bytes.to_vec())
        })
    }
}

/// Start listening for assistants, unless already listening. A listener that
/// stopped on its own is replaced at the same address, so the connection files
/// of live grants work again. Call with the write side of `broker_gate` held.
#[cfg(all(desktop, unix))]
async fn open<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
) -> alexandria_studio::Result<()> {
    use alexandria_studio::broker;
    let mut listening = state.studio.broker.lock().await;
    if listening.as_ref().is_some_and(|task| !task.is_finished()) {
        return Ok(());
    }
    let dir = broker::private_directory(&state.app_data_dir).map_err(StudioError::Unavailable)?;
    let live: Vec<String> = live_grants(state).into_iter().map(|g| g.id).collect();
    broker::sweep(&dir, &live, None);
    let listener = tokio::net::UnixListener::bind(broker::socket_path(&dir)).map_err(|error| {
        log::warn!("assistant broker socket could not be bound: {error}");
        StudioError::Unavailable("The assistant connection could not be opened".into())
    })?;
    *listening = Some(tokio::spawn(broker::serve(
        listener,
        std::sync::Arc::new(AppBroker(app.clone())),
    )));
    Ok(())
}

/// Stop listening and remove the socket. Returns once the listener is gone.
/// Call with the write side of `broker_gate` held.
#[cfg(all(desktop, unix))]
pub(crate) async fn close(state: &AppState) {
    use alexandria_studio::broker;
    let Some(task) = state.studio.broker.lock().await.take() else {
        return;
    };
    task.abort();
    let _ = task.await;
    if let Ok(dir) = broker::private_directory(&state.app_data_dir) {
        let _ = std::fs::remove_file(broker::socket_path(&dir));
    }
}

#[cfg(all(desktop, unix))]
async fn close_unless_granted(state: &AppState) {
    if live_grants(state).is_empty() {
        close(state).await;
    }
}

#[cfg(all(desktop, unix))]
fn live_grants(state: &AppState) -> Vec<StudioGrant> {
    let now = chrono::Utc::now().timestamp();
    state
        .studio
        .grants
        .lock()
        .map(|grants| grants.list(now))
        .unwrap_or_default()
}

/// Removes every connection file and any socket nothing listens on: at
/// launch, and after profile invalidation cleared the grants.
#[cfg(all(desktop, unix))]
pub fn remove_connection_files(app_data_dir: &std::path::Path) {
    use alexandria_studio::broker;
    if let Ok(dir) = broker::private_directory(app_data_dir) {
        broker::sweep(&dir, &[], None);
    }
}

#[cfg(all(test, desktop, unix))]
mod tests {
    use super::*;
    use crate::profile::fixture;
    use serde_json::{json, Value};
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime};
    use tauri::Manager;

    /// `studio_grant_assistant` for the mock runtime, which its production
    /// `AppHandle` cannot name.
    #[tauri::command]
    async fn grant_on_mock(
        app: tauri::AppHandle<MockRuntime>,
        state: State<'_, AppState>,
        client_name: String,
        scopes: Vec<String>,
    ) -> Result<StudioAssistantGrant, String> {
        grant_assistant(app, state, client_name, scopes).await
    }

    /// An unlocked profile behind the assistant commands.
    struct App {
        webview: tauri::WebviewWindow<MockRuntime>,
        session: String,
        directory: tempfile::TempDir,
    }

    impl App {
        async fn unlocked() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let state = fixture::state_in(directory.path());
            let paths = state
                .profile_manager
                .create("Learner", Default::default())
                .unwrap();
            let database = crate::db::Database::open_in_memory().unwrap();
            database.run_migrations().unwrap();
            database
                .conn()
                .execute(
                    "INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'stake','pay')",
                    [],
                )
                .unwrap();
            *state.db.lock().unwrap() = Some(database);
            let session = fixture::activate(&state, paths).await;
            let app = mock_builder()
                .manage(std::sync::Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique")))
                .invoke_handler(tauri::generate_handler![
                    studio_assistant_access,
                    grant_on_mock,
                    studio_revoke_assistant
                ])
                .build(mock_context(noop_assets()))
                .unwrap();
            let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
                .build()
                .unwrap();
            Self {
                webview,
                session,
                directory,
            }
        }

        async fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
            let webview = self.webview.clone();
            let cmd = cmd.to_string();
            let mut headers = tauri::http::HeaderMap::new();
            headers.insert(
                "x-alexandria-profile-session",
                self.session.parse().unwrap(),
            );
            tokio::task::spawn_blocking(move || {
                get_ipc_response(
                    &webview,
                    tauri::webview::InvokeRequest {
                        cmd,
                        callback: tauri::ipc::CallbackFn(0),
                        error: tauri::ipc::CallbackFn(1),
                        url: "tauri://localhost".parse().unwrap(),
                        body: tauri::ipc::InvokeBody::Json(args),
                        headers,
                        invoke_key: tauri::test::INVOKE_KEY.to_string(),
                    },
                )
                .map(|body| body.deserialize::<Value>().unwrap())
            })
            .await
            .unwrap()
        }

        async fn grant(&self, name: &str) -> Result<Value, Value> {
            self.invoke(
                "grant_on_mock",
                json!({"clientName": name, "scopes": ["drafts:read"]}),
            )
            .await
        }

        async fn revoke(&self, granted: &Value) {
            self.invoke(
                "studio_revoke_assistant",
                json!({"grantId": granted["grant"]["id"]}),
            )
            .await
            .unwrap();
        }

        /// Sockets and connection files an assistant could find.
        fn files(&self) -> Vec<PathBuf> {
            std::fs::read_dir(self.directory.path().join("studio-mcp"))
                .map(|entries| entries.map(|e| e.unwrap().path()).collect())
                .unwrap_or_default()
        }

        fn socket(&self) -> PathBuf {
            alexandria_studio::broker::socket_path(&self.directory.path().join("studio-mcp"))
        }

        fn listening(&self) -> bool {
            UnixStream::connect(self.socket()).is_ok()
        }
    }

    /// One request, as an assistant client sends it from its connection file.
    async fn ask(granted: &Value) -> Value {
        let file = granted["connection_file"].as_str().unwrap().to_string();
        tokio::task::spawn_blocking(move || {
            let connection: Value =
                serde_json::from_slice(&std::fs::read(Path::new(&file)).unwrap()).unwrap();
            let mut stream = UnixStream::connect(connection["socket"].as_str().unwrap()).unwrap();
            let request = json!({"token": connection["token"], "operation": "list_course_drafts"});
            writeln!(stream, "{request}").unwrap();
            let mut line = String::new();
            std::io::BufReader::new(stream)
                .read_line(&mut line)
                .unwrap();
            serde_json::from_str(&line).unwrap()
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn the_connection_opens_on_the_first_grant_and_closes_on_the_last_revoke() {
        let app = App::unlocked().await;
        let access = app
            .invoke("studio_assistant_access", json!({}))
            .await
            .unwrap();
        assert_eq!(access["available"], true, "supported before any grant");
        assert!(app.files().is_empty(), "{:?}", app.files());

        let first = app.grant("First").await.unwrap();
        let second = app.grant("Second").await.unwrap();
        assert!(ask(&first).await["result"]["items"].is_array());

        app.revoke(&first).await;
        assert!(ask(&second).await["result"]["items"].is_array());
        app.revoke(&second).await;
        assert!(!app.listening());
        assert!(app.files().is_empty(), "{:?}", app.files());

        let again = app.grant("Again").await.unwrap();
        assert!(ask(&again).await["result"]["items"].is_array());
    }

    #[tokio::test]
    async fn locking_closes_the_connection_and_removes_its_files() {
        let app = App::unlocked().await;
        app.grant("Assistant").await.unwrap();
        assert!(app.listening());
        let state = app.webview.state::<AppState>();
        state.stop_active_profile().await.unwrap();
        assert!(!app.listening());
        assert!(app.files().is_empty(), "{:?}", app.files());
    }

    #[tokio::test]
    async fn an_expired_last_grant_closes_the_connection_when_access_is_next_shown() {
        let app = App::unlocked().await;
        app.grant("Assistant").await.unwrap();
        {
            let state = app.webview.state::<AppState>();
            let mut grants = state.studio.grants.lock().unwrap();
            grants.clear();
            let expired = chrono::Utc::now().timestamp() - 7200;
            grants
                .issue("Assistant".into(), vec!["drafts:read".into()], 1, expired)
                .unwrap();
        }
        app.invoke("studio_assistant_access", json!({}))
            .await
            .unwrap();
        assert!(!app.listening());
        assert!(app.files().is_empty(), "{:?}", app.files());
    }

    #[tokio::test]
    async fn a_grant_reports_a_connection_that_cannot_open_and_a_refused_grant_leaves_none() {
        let app = App::unlocked().await;
        alexandria_studio::broker::private_directory(app.directory.path()).unwrap();
        std::fs::create_dir(app.socket()).unwrap();
        let error = app.grant("Assistant").await.unwrap_err();
        assert!(error.as_str().unwrap().contains("could not be opened"));
        let access = app
            .invoke("studio_assistant_access", json!({}))
            .await
            .unwrap();
        assert_eq!(access["grants"], json!([]));

        std::fs::remove_dir(app.socket()).unwrap();
        assert!(app.grant("").await.is_err(), "a grant needs a name");
        assert!(!app.listening());
        app.grant("Assistant").await.unwrap();
        assert!(app.listening());
    }
}
