//! Isolated app state for tests that dispatch production profile commands.
use crate::content_store::{discovery::ContentDiscovery, node::ContentNode};
use crate::profile::ProfileManager;
use crate::{AppState, ClassroomManager, TutoringManager};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;
pub fn state_in(directory: &Path) -> Arc<AppState> {
    let db = Arc::new(std::sync::Mutex::new(None));
    Arc::new(AppState {
        app_data_dir: directory.to_path_buf(),
        profile_manager: Arc::new(ProfileManager::open(directory).expect("profile manager")),
        active: Arc::new(std::sync::RwLock::new(None)),
        profile_operations: super::operations::ProfileOperations::default(),
        cloud_discovery: Default::default(),
        tutoring: Arc::new(TutoringManager::new(
            crate::tutoring::PlatformMedia::new(),
            crate::tutoring::events::RecordedEvents::default(),
        )),
        classroom: Arc::new(ClassroomManager::new()),
        studio: Arc::new(crate::studio::StudioRuntime::default()),
        ai_chat: Arc::new(crate::ai_chat::ChatRuntime::default()),
        #[cfg(grader)]
        grader_runtime: Arc::new(
            crate::plugins::wasm_runtime::GraderRuntime::new().expect("grader"),
        ),
        last_activity: Arc::new(std::sync::Mutex::new(std::time::Instant::now())),
        ipc_limiter: Arc::new(std::sync::Mutex::new(
            crate::ratelimit::IpcRateLimiter::new(),
        )),
        evidence_staging: Arc::new(crate::sentinel::evidence::EvidenceStaging::new()),
        package_launches: Arc::new(crate::package_serving::Launches::new()),
        cmi5_sessions: Arc::new(crate::packages::attempts::cmi5::Cmi5Sessions::new()),
        package_previews: Arc::new(crate::packages::preview::Previews::new()),
        db_executor: crate::db::executor::DatabaseExecutor::new(db.clone()),
        db,
        keystore: Arc::new(Mutex::new(None)),
        content_node: Arc::new(ContentNode::new(&directory.join("unused-content"))),
        resolver: Arc::new(Mutex::new(None)),
        discovery: Arc::new(ContentDiscovery::new()),
        p2p_node: Arc::new(Mutex::new(None)),
    })
}

#[cfg(feature = "review-acceptance")]
pub async fn activate(state: &Arc<AppState>, paths: super::ProfilePaths) -> String {
    let profile = state.clone();
    state
        .profile_operations
        .activate(
            async move {
                profile.studio.activate();
                profile.publish_active_profile(paths, false)
            },
            async { Ok(()) },
        )
        .await
        .unwrap();
    state.profile_operations.session().unwrap().to_string()
}

/// Deliver a proper prefix of one upload while the sender's retry worker is paused.
#[cfg(feature = "review-acceptance")]
pub async fn send_first_chunk(state: &AppState, learner: &str, author: &str, attempt: &str) {
    use crate::p2p::review_delivery::{Reply, Request};
    use crate::plugins::irl_attempts::{delivery, pending};
    let (manifest, chunk) = {
        let guard = state.db.lock().unwrap();
        let db = guard.as_ref().unwrap();
        let job = pending(db.conn())
            .unwrap()
            .into_iter()
            .find(|job| job.attempt_id == attempt)
            .unwrap();
        (
            delivery::Manifest::from_job(db, learner, &job).unwrap(),
            delivery::outgoing_chunk(db, learner, &job, 0, 0).unwrap(),
        )
    };
    let guard = state.p2p_node.lock().await;
    let client = guard.as_ref().unwrap().review_client.as_ref().unwrap();
    assert!(matches!(
        client
            .request(author, Request::Offer(Box::new(manifest)))
            .await
            .unwrap(),
        Reply::Transfer(delivery::Transfer::Next { offset: 0, .. })
    ));
    assert!(
        matches!(client.request(author, Request::Chunk(chunk)).await.unwrap(),
        Reply::Transfer(delivery::Transfer::Next {offset, ..}) if offset as usize == delivery::CHUNK)
    );
}
