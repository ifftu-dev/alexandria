use std::future::Future;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tokio::sync::Notify;

use crate::AppState;

const SESSION_HEADER: &str = "x-alexandria-profile-session";

/// One unlock of one profile. A lease holds the session it was admitted
/// under, and work it produced (an event, a notification, a settings
/// follow-up) names that session, so it reaches that unlock and no later one.
/// The webview sees it as a plain string: the session header and the
/// `session` field of profile-bound events.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct ProfileSession(String);

impl ProfileSession {
    fn fresh() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    /// A session as the webview sent it. Admission decides whether it is
    /// current.
    pub(crate) fn from_webview(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProfileSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Default)]
struct AdmissionState {
    session: ProfileSession,
    accepting: bool,
    readers: usize,
}

#[derive(Default)]
struct AdmissionInner {
    state: Mutex<AdmissionState>,
    idle: Notify,
    closed: Notify,
}

#[derive(Clone, Default)]
pub(crate) struct Admission(Arc<AdmissionInner>);

impl Admission {
    pub(crate) fn revision(&self) -> ProfileSession {
        self.0
            .state
            .lock()
            .expect("profile admission poisoned")
            .session
            .clone()
    }

    pub(crate) fn begin_start(&self, expected_revision: &ProfileSession) -> Option<ProfileSession> {
        let mut state = self.0.state.lock().expect("profile admission poisoned");
        if state.session != *expected_revision {
            return None;
        }
        state.accepting = false;
        state.session = ProfileSession::fresh();
        let session = state.session.clone();
        drop(state);
        self.0.closed.notify_waiters();
        Some(session)
    }

    pub(crate) fn close(&self) -> ProfileSession {
        let mut state = self.0.state.lock().expect("profile admission poisoned");
        state.accepting = false;
        state.session = ProfileSession::fresh();
        let session = state.session.clone();
        drop(state);
        self.0.closed.notify_waiters();
        session
    }

    pub(crate) fn open(&self, ticket: &ProfileSession) -> bool {
        let mut state = self.0.state.lock().expect("profile admission poisoned");
        if state.session != *ticket || state.readers != 0 {
            return false;
        }
        state.accepting = true;
        true
    }

    pub(crate) fn session(&self) -> Option<ProfileSession> {
        let state = self.0.state.lock().expect("profile admission poisoned");
        state.accepting.then(|| state.session.clone())
    }

    pub(crate) fn admit(&self, expected: &ProfileSession) -> Result<ProfileLease, String> {
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| "profile admission poisoned")?;
        if !state.accepting || state.session != *expected {
            return Err("profile session is locked or has changed".to_string());
        }
        state.readers = state
            .readers
            .checked_add(1)
            .ok_or("too many profile operations")?;
        Ok(ProfileLease {
            inner: Arc::new(LeaseInner {
                admission: self.0.clone(),
                session: expected.clone(),
            }),
        })
    }

    pub(crate) async fn drain(&self) {
        loop {
            let notified = self.0.idle.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self
                .0
                .state
                .lock()
                .expect("profile admission poisoned")
                .readers
                == 0
            {
                return;
            }
            notified.await;
        }
    }
}

struct LeaseInner {
    admission: Arc<AdmissionInner>,
    session: ProfileSession,
}

impl Drop for LeaseInner {
    fn drop(&mut self) {
        let mut state = self
            .admission
            .state
            .lock()
            .expect("profile admission poisoned");
        state.readers -= 1;
        if state.readers == 0 {
            self.admission.idle.notify_waiters();
        }
    }
}

#[derive(Clone)]
pub struct ProfileLease {
    inner: Arc<LeaseInner>,
}

impl ProfileLease {
    pub(crate) fn session_id(&self) -> &ProfileSession {
        &self.inner.session
    }

    pub(crate) fn with_current<T>(
        &self,
        operation: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let state = self
            .inner
            .admission
            .state
            .lock()
            .map_err(|_| "profile admission poisoned")?;
        if !state.accepting || state.session != self.inner.session {
            return Err("profile session is locked or has changed".into());
        }
        operation()
    }

    pub(crate) fn is_current(&self) -> bool {
        let state = self
            .inner
            .admission
            .state
            .lock()
            .expect("profile admission poisoned");
        state.accepting && state.session == self.inner.session
    }

    async fn closed(&self) {
        loop {
            let notice = self.inner.admission.closed.notified();
            tokio::pin!(notice);
            notice.as_mut().enable();
            {
                let state = self
                    .inner
                    .admission
                    .state
                    .lock()
                    .expect("profile admission poisoned");
                if !state.accepting || state.session != self.inner.session {
                    return;
                }
            }
            notice.await;
        }
    }

    /// Stop waiting for a read-only network reply when the wallet closes.
    /// Cancellation is distinct from a lookup miss: never start a fallback
    /// request for a closed session. Writes and blocking work must still drain.
    pub(crate) async fn network_read<T>(self, read: impl Future<Output = T>) -> Result<T, String> {
        self.run_until_closed(read)
            .await
            .ok_or_else(|| "profile session closed".to_string())
    }

    /// Cancel only work whose future owns its resources and is safe to drop.
    /// In particular, never use this to detach spawn_blocking or unjoined jobs.
    /// The work future is dropped before this lease is released, so cleanup
    /// cannot replace profile resources underneath its cancellation handlers.
    pub(crate) async fn run_until_closed<T>(self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = self.closed() => None,
            result = work => Some(result),
        }
    }
}

/// The commands a profile can use while it waits for its guardian: what the
/// holding screens, onboarding, help requests and app startup call. Every
/// other command refuses until the guardian has activated the profile.
/// Locking, unlocking and choosing a profile do not go through a lease.
const WHILE_WAITING: &[&str] = &[
    // App startup and the route guard: who this is, and whether it waits.
    "get_account_status",
    "get_profile",
    "get_wallet_info",
    "get_local_did",
    // Language and look, read at startup and chosen in onboarding. Only the
    // keys in `SETTINGS_WHILE_WAITING` can be set.
    "list_settings",
    "set_setting",
    // The guardian link: the invite, its progress, and the answer to it.
    "guardian_list_links",
    "guardian_create_invite",
    "guardian_activation_list",
    "guardian_activation_watch",
    "guardian_decide_offer",
    // The network, which the holding screen starts once linking begins.
    "p2p_start",
    "p2p_status",
    "p2p_stop",
    // Help requests.
    "safety_help_view",
    "safety_help_send",
    "safety_help_refresh",
    // A child's notebook on a parent's device: its cover, what a link would
    // share, the handover, and the plan kept on this device.
    "guardian_get_my_cover",
    "guardian_set_my_cover",
    "guardian_preview_assessment_disclosure",
    "guardian_preview_pause_link",
    "complete_profile_handover",
    "family_learner_contacts",
    "family_learner_plan",
    "family_personal_goals",
    // Onboarding's goals step, which works on this device only.
    "list_subjects",
    "list_skills",
    "list_goal_templates",
    "resolve_goal",
    "list_credentials",
    "content_add",
    "bootstrap_extract_text",
    "bootstrap_extract",
    "bootstrap_confirm",
];

/// The settings a waiting profile can change, which its holding screens and
/// onboarding write: its language, how the app looks and moves, whether its
/// recovery phrase was written down, and the goals and workspaces picked at the
/// start. A workspace changes the menu and grants nothing.
const SETTINGS_WHILE_WAITING: &[&str] = &[
    "user.language",
    "ui.dismissed_locale_notices",
    "ui.theme",
    "ui.accent",
    "ui.density",
    "ui.dark_depth",
    "ui.font_scale",
    "ui.high_contrast",
    "ui.reduce_transparency",
    "ui.motion",
    "ui.haptics",
    "security.recovery_phrase_backed_up",
    "learner.targets",
    crate::settings::registry::WORKSPACES_KEY,
];

/// Refuse to change setting `key` on a profile that waits for its guardian,
/// unless it is one of those.
pub(crate) fn setting_allowed(conn: &rusqlite::Connection, key: &str) -> Result<(), String> {
    if SETTINGS_WHILE_WAITING.contains(&key) || crate::outbound::active(conn)? {
        Ok(())
    } else {
        Err(WAITING.into())
    }
}

const WAITING: &str = "This feature requires guardian activation.";

fn available_while_waiting(command: &str) -> bool {
    WHILE_WAITING.contains(&command)
}

/// Refuse `command` on a profile that waits for its guardian, or whose state
/// cannot be read. Judged for each command, because a profile waits again
/// when its last guardian link ends, by the state kept in memory
/// ([`crate::db::Activation`]): a long database job must not hold up the
/// thread commands arrive on. Only a state that is not known is read.
fn require_activated(state: &AppState, command: &str) -> Result<(), String> {
    if available_while_waiting(command) {
        return Ok(());
    }
    // A child's notebook opened offline goes online only by unlocking again.
    let known = {
        let profile = state.active.read().map_err(|_| "notebook unavailable")?;
        if profile.as_ref().is_some_and(|p| p.offline_family_session) {
            return Err("Unlock the activated notebook before using this feature.".into());
        }
        profile.as_ref().and_then(|p| p.activation.known())
    };
    let active = match known {
        Some(active) => active,
        None => {
            let guard = state.db.lock().map_err(|_| "database unavailable")?;
            guard.as_ref().ok_or("notebook locked")?.read_activation()?
        }
    };
    if !active {
        return Err(WAITING.into());
    }
    Ok(())
}

impl<'de, R: tauri::Runtime> CommandArg<'de, R> for ProfileLease {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let state = command
            .message
            .state_ref()
            .try_get::<AppState>()
            .ok_or_else(|| InvokeError::from("application state unavailable"))?;
        let session = command
            .message
            .headers()
            .get(SESSION_HEADER)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| InvokeError::from("profile session header is required"))?;
        let lease = state
            .profile_operations
            .admit(&ProfileSession::from_webview(session))
            .map_err(InvokeError::from)?;
        require_activated(&state, command.name).map_err(InvokeError::from)?;
        Ok(lease)
    }
}

pub struct ProfileState<'a, T: Send + Sync + 'static> {
    state: tauri::State<'a, T>,
    lease: ProfileLease,
}

impl<T: Send + Sync + 'static> Clone for ProfileState<'_, T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            lease: self.lease.clone(),
        }
    }
}

impl<'a, T: Send + Sync + 'static> Deref for ProfileState<'a, T> {
    type Target = tauri::State<'a, T>;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl<'de, R: tauri::Runtime> CommandArg<'de, R> for ProfileState<'de, AppState> {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let state = command
            .message
            .state_ref()
            .try_get::<AppState>()
            .ok_or_else(|| InvokeError::from("application state unavailable"))?;
        let lease = ProfileLease::from_command(command)?;
        Ok(Self { state, lease })
    }
}

impl<'a, T: Send + Sync + 'static> ProfileState<'a, T> {
    /// The state for work that runs in the background under `lease`.
    pub(crate) fn under(state: tauri::State<'a, T>, lease: ProfileLease) -> Self {
        Self { state, lease }
    }
}

impl ProfileState<'_, AppState> {
    pub(crate) fn profile_lease(&self) -> ProfileLease {
        self.lease.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime};

    fn profile(activation_state: &str) -> crate::db::Database {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, activation_state) \
                 VALUES (1, 'stake', 'payment', ?1)",
                [activation_state],
            )
            .unwrap();
        db
    }

    /// Publishes the database in `state` as the open profile `name`.
    fn open_profile(state: &AppState, name: &str) {
        let paths = state
            .profile_manager
            .create(name, Default::default())
            .unwrap();
        state.publish_active_profile(paths, false).unwrap();
    }

    /// [`require_activated`] while another thread holds the database.
    fn admitted_under_lock(state: &AppState, command: &'static str) -> Result<(), String> {
        std::thread::scope(|scope| {
            let guard = state.db.lock().unwrap();
            let (send, receive) = std::sync::mpsc::channel();
            scope.spawn(move || send.send(require_activated(state, command)));
            let answer = receive.recv_timeout(std::time::Duration::from_secs(5));
            drop(guard);
            answer.expect("admission waited for the database")
        })
    }

    fn waiting_app() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::TempDir::new().unwrap();
        let state = super::super::lifecycle_tests::state_in(directory.path());
        let state = Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique app state"));
        *state.db.lock().unwrap() = Some(profile("pending_guardian"));
        open_profile(&state, "Learner");
        (directory, state)
    }

    #[test]
    fn a_waiting_profile_can_link_seek_help_and_set_up_but_not_share_or_reach_a_service() {
        let (_directory, state) = waiting_app();
        for command in WHILE_WAITING {
            require_activated(&state, command).unwrap();
        }
        for command in [
            "guardian_accept_invite",
            "guardian_send_one_time_share",
            "guardian_get_notebook",
            "guardian_list_local_notebooks",
            "chat_start_run",
            "decision_learning_review",
            "claim_username",
            "publish_profile",
            "set_account_roles",
            "safety_inbox",
            "safety_read",
            "safety_family_available",
            "safety_set_family_available",
            "safety_approve_room",
            "safety_block_invitation",
            "safety_settings",
            "safety_install_appointment",
            "safety_issue_appointment",
            "application_submit",
            "opportunity_open",
            "org_grant",
            "push_register",
            "notifications_discover",
            "exchange_send",
        ] {
            assert_eq!(
                require_activated(&state, command).unwrap_err(),
                "This feature requires guardian activation.",
                "{command}"
            );
        }
    }

    #[test]
    fn every_command_opens_once_the_guardian_has_activated_the_profile() {
        let (_directory, state) = waiting_app();
        assert!(require_activated(&state, "application_submit").is_err());
        state
            .db
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .conn()
            .execute("UPDATE local_identity SET activation_state = 'active'", [])
            .unwrap();
        require_activated(&state, "application_submit").unwrap();
    }

    #[test]
    fn commands_close_again_when_the_profile_waits_again() {
        let (_directory, state) = waiting_app();
        let set = |activation: &str| {
            state
                .db
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .conn()
                .execute(
                    "UPDATE local_identity SET activation_state = ?1",
                    [activation],
                )
                .unwrap();
        };
        for _ in 0..2 {
            set("active");
            require_activated(&state, "chat_start_run").unwrap();
            set("pending_guardian");
            assert!(require_activated(&state, "chat_start_run").is_err());
            require_activated(&state, "guardian_list_links").unwrap();
        }
    }

    #[tokio::test]
    async fn admission_follows_the_guardian_link_without_waiting_for_the_database() {
        let (_directory, state) = waiting_app();
        let operations = state.profile_operations.clone();
        operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .unwrap();
        let session = operations.session().unwrap();
        let job = |run: fn(&rusqlite::Connection) -> Result<(), String>| {
            state.db_executor.execute(
                crate::db::executor::DatabaseWorkload::Background,
                operations.admit(&session).unwrap(),
                "test",
                move |db| run(db.conn()),
            )
        };
        assert!(admitted_under_lock(&state, "application_submit").is_err());
        job(|conn| {
            conn.execute_batch(
                "UPDATE local_identity SET birthdate = '2015-01-01', activation_state = 'active';
                 INSERT INTO guardian_links (id, side, peer_did, shared_key, status)
                     VALUES ('link', 'ward', 'did:key:z', zeroblob(32), 'active');",
            )
            .map_err(|e| e.to_string())
        })
        .await
        .unwrap();
        admitted_under_lock(&state, "application_submit").unwrap();
        job(|conn| crate::p2p::guardian::apply_revocation(conn, "link"))
            .await
            .unwrap();
        assert_eq!(
            admitted_under_lock(&state, "application_submit").unwrap_err(),
            WAITING
        );
        admitted_under_lock(&state, "guardian_list_links").unwrap();
        // A job that changes it back but fails leaves it as it was.
        job(|conn| {
            crate::db::with_transaction(conn, || {
                conn.execute("UPDATE local_identity SET activation_state = 'active'", [])
                    .map_err(|e| e.to_string())?;
                Err::<(), String>("stopped".into())
            })
        })
        .await
        .unwrap_err();
        assert!(admitted_under_lock(&state, "application_submit").is_err());
    }

    #[test]
    fn a_revocation_outside_the_executor_closes_the_next_command() {
        let (_directory, state) = waiting_app();
        {
            let guard = state.db.lock().unwrap();
            guard
                .as_ref()
                .unwrap()
                .conn()
                .execute_batch(
                    "UPDATE local_identity SET birthdate = '2015-01-01', activation_state = 'active';
                     INSERT INTO guardian_links (id, side, peer_did, shared_key, status)
                         VALUES ('link', 'ward', 'did:key:z', zeroblob(32), 'active');",
                )
                .unwrap();
        }
        require_activated(&state, "application_submit").unwrap();
        crate::p2p::guardian::apply_revocation(
            state.db.lock().unwrap().as_ref().unwrap().conn(),
            "link",
        )
        .unwrap();
        assert!(require_activated(&state, "application_submit").is_err());
    }

    #[test]
    fn a_profile_opened_next_is_judged_by_its_own_state() {
        let (_directory, state) = waiting_app();
        *state.db.lock().unwrap() = Some(profile("active"));
        open_profile(&state, "Adult");
        admitted_under_lock(&state, "application_submit").unwrap();
        *state.db.lock().unwrap() = Some(profile("pending_guardian"));
        open_profile(&state, "Child");
        assert!(admitted_under_lock(&state, "application_submit").is_err());
    }

    #[test]
    fn a_waiting_profile_changes_only_what_onboarding_writes() {
        let waiting = profile("pending_guardian");
        let known = crate::settings::SettingsStore::list_all(waiting.conn()).unwrap();
        for key in SETTINGS_WHILE_WAITING {
            assert!(known.iter().any(|entry| entry.key == *key), "{key}");
            setting_allowed(waiting.conn(), key).unwrap();
        }
        let others = [
            "cardano.chain_endpoint",
            "cloud.origin",
            "p2p.extra_relays",
            "p2p.dht_server",
            "organisations.enabled",
            "talent_index.sync",
            "presence.audience",
            "ai.local_only",
            "sync.auto",
            "notifications.push_enabled",
        ];
        let active = profile("active");
        for key in others {
            assert_eq!(setting_allowed(waiting.conn(), key).unwrap_err(), WAITING);
            setting_allowed(active.conn(), key).unwrap();
        }
    }

    #[test]
    fn a_profile_that_cannot_be_read_is_refused() {
        let (_directory, state) = waiting_app();
        state
            .db
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .conn()
            .execute("DELETE FROM local_identity", [])
            .unwrap();
        assert!(require_activated(&state, "application_submit").is_err());
        *state.db.lock().unwrap() = None;
        assert!(require_activated(&state, "application_submit").is_err());
    }

    #[derive(Default)]
    struct Probe {
        calls: AtomicUsize,
        started: Notify,
        release: Notify,
    }

    #[tauri::command]
    async fn scoped_probe(
        state: ProfileState<'_, AppState>,
        probe: tauri::State<'_, Arc<Probe>>,
    ) -> Result<String, String> {
        probe.calls.fetch_add(1, Ordering::SeqCst);
        probe.started.notify_one();
        probe.release.notified().await;
        Ok(state.app_data_dir.to_string_lossy().into_owned())
    }

    async fn request(
        webview: &tauri::WebviewWindow<MockRuntime>,
        session: Option<&str>,
    ) -> Result<String, serde_json::Value> {
        request_command(webview, session, "scoped_probe")
            .await
            .map(|v| v.as_str().unwrap().to_owned())
    }

    pub(crate) async fn request_command(
        webview: &tauri::WebviewWindow<MockRuntime>,
        session: Option<&str>,
        cmd: &'static str,
    ) -> Result<serde_json::Value, serde_json::Value> {
        let mut headers = tauri::http::HeaderMap::new();
        if let Some(session) = session {
            headers.insert(SESSION_HEADER, session.parse().expect("header value"));
        }
        let webview = webview.clone();
        tokio::task::spawn_blocking(move || {
            get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: if cfg!(any(target_os = "windows", target_os = "android")) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .expect("local URL"),
                    body: tauri::ipc::InvokeBody::default(),
                    headers,
                    invoke_key: tauri::test::INVOKE_KEY.to_string(),
                },
            )
            .map(|body| {
                body.deserialize::<serde_json::Value>()
                    .expect("JSON response")
            })
        })
        .await
        .expect("IPC task")
    }

    #[test]
    fn a_session_crosses_the_bridge_as_a_plain_string() {
        let session = ProfileSession::from_webview("s-1");
        assert_eq!(serde_json::to_value(&session).unwrap(), "s-1");
        assert_eq!(
            serde_json::from_value::<ProfileSession>("s-1".into()).unwrap(),
            session
        );
        assert_eq!(session.to_string(), "s-1");
    }

    #[tokio::test]
    async fn tauri_dispatch_rejects_stale_sessions_and_holds_lease_across_await() {
        let directory = tempfile::TempDir::new().expect("temporary app directory");
        let state = super::super::lifecycle_tests::state_in(directory.path());
        *state.db.lock().unwrap() = Some(profile("active"));
        let operations = state.profile_operations.clone();
        let state = Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique app state"));
        let probe = Arc::new(Probe::default());
        let app = mock_builder()
            .manage(state)
            .manage(probe.clone())
            .invoke_handler(tauri::generate_handler![scoped_probe])
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("mock webview");
        operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .expect("activate first profile");
        let first = operations.session().expect("first session");
        assert_eq!(
            request(&webview, None).await,
            Err(serde_json::json!("profile session header is required"))
        );
        assert!(request(&webview, Some("wrong-session")).await.is_err());
        assert_eq!(probe.calls.load(Ordering::SeqCst), 0);

        let mut admitted = Box::pin(request(&webview, Some(first.as_str())));
        assert!(futures::poll!(&mut admitted).is_pending());
        tokio::time::timeout(std::time::Duration::from_secs(5), probe.started.notified())
            .await
            .expect("command admitted");
        let (cleanup_started, mut cleanup) = tokio::sync::oneshot::channel();
        let mut lock = Box::pin(operations.lock(async move {
            cleanup_started.send(()).expect("cleanup signal");
            Ok(())
        }));
        assert!(futures::poll!(&mut lock).is_pending());
        assert!(operations.session().is_none());
        assert!(request(&webview, Some(first.as_str())).await.is_err());
        assert!(matches!(
            cleanup.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
        probe.release.notify_one();
        admitted.await.expect("admitted command finishes");
        lock.await.expect("drained lock completes");
        cleanup.await.expect("cleanup ran after command");

        operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .expect("activate next profile");
        let second = operations.session().expect("second session");
        assert_ne!(first, second);
        assert!(request(&webview, Some(first.as_str())).await.is_err());
        probe.release.notify_one();
        request(&webview, Some(second.as_str()))
            .await
            .expect("new session admitted");
        assert_eq!(probe.calls.load(Ordering::SeqCst), 2);
        operations.lock(async { Ok(()) }).await.expect("final lock");
    }

    #[cfg(feature = "personhood-lab")]
    #[test]
    fn receipt_commit_gate_refuses_a_closed_session() {
        let admission = Admission::default();
        let session = admission.close();
        assert!(admission.open(&session));
        let lease = admission.admit(&session).unwrap();
        assert_eq!(lease.with_current(|| Ok(42)).unwrap(), 42);
        admission.close();
        let calls = AtomicUsize::new(0);
        assert!(lease
            .with_current(|| {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn lock_refuses_new_work_and_waits_for_every_lease_clone() {
        let admission = Admission::default();
        let session = admission.close();
        assert!(admission.open(&session));
        let lease = admission.admit(&session).expect("admitted");
        let clone = lease.clone();
        admission.close();
        assert!(admission.admit(&session).is_err());
        drop(lease);
        let mut drain = Box::pin(admission.drain());
        assert!(futures::poll!(&mut drain).is_pending());
        drop(clone);
        drain.await;
    }

    #[test]
    fn old_session_cannot_access_reopened_profile() {
        let admission = Admission::default();
        let old = admission.close();
        assert!(admission.open(&old));
        let new = admission.close();
        assert!(!admission.open(&old));
        assert!(admission.open(&new));
        assert!(admission.admit(&old).is_err());
        assert!(admission.admit(&new).is_ok());
    }

    #[tokio::test]
    async fn closed_lease_does_not_start_ready_work_or_revive_after_reopen() {
        let admission = Admission::default();
        let first = admission.close();
        assert!(admission.open(&first));
        let lease = admission.admit(&first).unwrap();
        let next = admission.close();
        let calls = AtomicUsize::new(0);
        let result = lease
            .run_until_closed(async { calls.fetch_add(1, Ordering::SeqCst) })
            .await;
        assert!(result.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        admission.drain().await;
        assert!(admission.open(&next));
        assert_eq!(
            admission
                .admit(&next)
                .unwrap()
                .run_until_closed(async { 42 })
                .await,
            Some(42)
        );
    }

    #[tokio::test]
    async fn closing_wakes_every_waiter_and_drops_work_before_draining() {
        struct MarkDropped(Arc<AtomicUsize>);
        impl Drop for MarkDropped {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let admission = Admission::default();
        let session = admission.close();
        assert!(admission.open(&session));
        let lease = admission.admit(&session).unwrap();
        let drops = Arc::new(AtomicUsize::new(0));
        let mut jobs = tokio::task::JoinSet::new();
        let (started_tx, mut started_rx) = tokio::sync::mpsc::channel(2);
        for _ in 0..2 {
            let owned = lease.clone();
            let marker = MarkDropped(drops.clone());
            let started = started_tx.clone();
            jobs.spawn(async move {
                owned
                    .run_until_closed(async move {
                        let _marker = marker;
                        started.send(()).await.unwrap();
                        std::future::pending::<()>().await;
                    })
                    .await
            });
        }
        drop(lease);
        for _ in 0..2 {
            tokio::time::timeout(std::time::Duration::from_secs(5), started_rx.recv())
                .await
                .unwrap()
                .unwrap();
        }
        admission.close();
        tokio::time::timeout(std::time::Duration::from_secs(5), admission.drain())
            .await
            .unwrap();
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        while let Some(result) = jobs.join_next().await {
            assert!(result.unwrap().is_none());
        }
    }

    #[tokio::test]
    async fn cancellation_between_awaits_prevents_the_next_request() {
        let admission = Admission::default();
        let session = admission.close();
        assert!(admission.open(&session));
        let lease = admission.admit(&session).unwrap();
        let (started, receiving) = tokio::sync::oneshot::channel();
        let (release, released) = tokio::sync::oneshot::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let next_calls = calls.clone();
        let job = tokio::spawn(lease.run_until_closed(async move {
            started.send(()).unwrap();
            released.await.unwrap();
            next_calls.fetch_add(1, Ordering::SeqCst);
        }));
        receiving.await.unwrap();
        admission.close();
        let _ = release.send(());
        assert!(job.await.unwrap().is_none());
        admission.drain().await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
