use crate::crypto::keystore::Keystore;
use crate::profile::Avatar;
use crate::ActiveProfile;

pub(crate) use super::fixture::state_in;

#[tokio::test]
async fn lock_cancels_stalled_peer_read_before_reopening() {
    let directory = tempfile::TempDir::new().unwrap();
    let state = state_in(directory.path());
    let paths = state
        .profile_manager
        .create("Learner", Avatar::default())
        .unwrap();
    super::fixture::activate(&state, paths.clone()).await;
    let operations = &state.profile_operations;
    let original = operations.session().unwrap();
    let lease = operations.admit(&original).unwrap();
    let reader = state.clone();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let read = tokio::spawn(async move {
        let _guard = reader.p2p_node.lock().await;
        lease
            .network_read(async {
                started.send(()).unwrap();
                std::future::pending::<()>().await
            })
            .await
    });
    waiting.await.unwrap();
    let cleanup = state.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        operations.lock(async move { cleanup.stop_active_profile().await }),
    )
    .await
    .expect("locking must not wait for a peer timeout")
    .unwrap();
    assert_eq!(read.await.unwrap().unwrap_err(), "profile session closed");
    assert!(state.p2p_node.try_lock().is_ok());
    assert!(state.active_id().is_none());
    super::fixture::activate(&state, paths).await;
    assert!(operations.admit(&original).is_err());
    assert!(operations.admit(&operations.session().unwrap()).is_ok());
}

#[tokio::test]
async fn profile_cleanup_clears_classroom_subscriptions() {
    let directory = tempfile::TempDir::new().expect("temporary profile directory");
    let state = state_in(directory.path());
    state
        .classroom
        .mark_subscribed("old-profile-classroom")
        .await;
    let cleanup_state = state.clone();
    state
        .profile_operations
        .lock(async move { cleanup_state.stop_active_profile().await })
        .await
        .expect("cleanup without an active content node");
    assert!(!state.classroom.is_subscribed("old-profile-classroom").await);
    state
        .stop_active_profile()
        .await
        .expect("idempotent cleanup");
}

#[tokio::test]
async fn profile_cleanup_closes_every_package_launch() {
    let directory = tempfile::TempDir::new().expect("temporary profile directory");
    let state = state_in(directory.path());
    let files = directory.path().join("package");
    std::fs::create_dir(&files).expect("package files");
    std::fs::write(files.join("index.html"), b"<html></html>").expect("page");
    let hash = "a".repeat(64);
    let launch = state
        .package_launches
        .open(&hash, &files)
        .expect("open launch");

    let cleanup_state = state.clone();
    state
        .profile_operations
        .lock(async move { cleanup_state.stop_active_profile().await })
        .await
        .expect("profile cleanup");

    assert!(!state.package_launches.is_package_open(&hash));
    let request = tauri::http::Request::builder()
        .uri(format!("package://localhost/{}/index.html", launch.prefix))
        .body(Vec::new())
        .expect("request");
    let response = crate::package_serving::serve(
        &state.package_launches,
        crate::package_serving::ServeLimits::DEFAULT,
        request,
    )
    .await;
    assert_eq!(response.status(), tauri::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn profile_cleanup_purges_materialized_media_before_unlock_can_resume() {
    let directory = tempfile::TempDir::new().expect("temporary profile directory");
    let state = state_in(directory.path());
    let paths = state
        .profile_manager
        .create("Test learner", Avatar::default())
        .expect("profile");
    std::fs::write(paths.video_cache_dir.join("lesson.mp4"), b"private media")
        .expect("materialized media");
    let nested = paths.video_cache_dir.join("segments");
    std::fs::create_dir(&nested).expect("nested cache directory");
    std::fs::write(nested.join("segment.bin"), b"private segment").expect("cached segment");
    *state.active.write().expect("active profile lock") = Some(ActiveProfile {
        offline_family_session: false,
        activation: Default::default(),
        id: paths.id.clone(),
        paths: paths.clone(),
    });

    let cleanup_state = state.clone();
    state
        .profile_operations
        .lock(async move { cleanup_state.stop_active_profile().await })
        .await
        .expect("profile cleanup");

    assert!(paths.video_cache_dir.is_dir());
    assert_eq!(
        std::fs::read_dir(&paths.video_cache_dir)
            .expect("cache directory")
            .count(),
        0,
        "locked profiles must retain no asset-protocol media"
    );
}

#[tokio::test]
async fn failed_profile_start_reclaims_database_keystore_and_content_key() {
    let directory = tempfile::TempDir::new().expect("temporary profile directory");
    let state = state_in(directory.path());
    let paths = state
        .profile_manager
        .create("Test learner", Avatar::default())
        .expect("profile");
    let keystore = Keystore::create(&paths.vault_dir, "test-password-123").expect("vault");
    std::fs::create_dir_all(&paths.iroh_dir).expect("content directory");
    std::fs::write(
        paths.iroh_dir.join("node_secret.key"),
        b"invalid-key-fixture",
    )
    .expect("corrupt key fixture");
    let startup_state = state.clone();
    let cleanup_state = state.clone();
    let startup_paths = paths.clone();

    let result = state
        .profile_operations
        .activate(
            async move {
                startup_state
                    .start_active_profile(startup_paths, keystore)
                    .await
            },
            async move { cleanup_state.stop_active_profile().await },
        )
        .await;

    assert!(result
        .expect_err("invalid node key")
        .contains("key persistence"));
    assert!(state.db.lock().expect("database lock").is_none());
    assert!(state.keystore.lock().await.is_none());
    assert!(state.active_id().is_none());
    assert!(state.active_paths().is_err());
    assert!(state.resolver.lock().await.is_none());
    assert!(state.content_node.content_key().await.is_none());
    assert!(!state.content_node.is_running().await);
    assert!(!state.profile_operations.cleanup_required().await);
    assert!(
        paths.db_path.exists(),
        "rollback preserves the profile's database"
    );
    assert!(
        Keystore::exists(&paths.vault_dir),
        "rollback preserves the vault"
    );
}

/// Admission stays closed, so no job reaches the database or the chain.
#[tokio::test]
async fn opening_a_fresh_profile_starts_exactly_the_approved_jobs() {
    use crate::jobs::ProfileJob::*;
    let directory = tempfile::TempDir::new().expect("temporary profile directory");
    let state = state_in(directory.path());
    let paths = state
        .profile_manager
        .create("Test learner", Avatar::default())
        .expect("profile");
    #[allow(unused_mut)]
    let mut keystore = Keystore::create(&paths.vault_dir, "test-password-123").expect("vault");
    let wallet = crate::crypto::wallet::generate_wallet().expect("wallet");
    keystore.store_mnemonic(&wallet.mnemonic).expect("mnemonic");

    state
        .start_new_profile(paths, keystore)
        .await
        .expect("profile opens");

    assert_eq!(
        state.profile_operations.started_jobs(),
        [
            PluginFileOffer,
            RegistryRefresh,
            RecordSender,
            DiscussionRelay,
            TutoringPresence
        ],
        "a new job at profile open needs approval: see `crate::jobs`"
    );
    state.stop_active_profile().await.expect("profile stops");
}

#[test]
fn default_genesis_initializes_each_new_profile_but_not_existing_profile_unlocks() {
    let directory = tempfile::TempDir::new().unwrap();
    let state = state_in(directory.path());
    let profile = crate::network_profile::embedded_preprod().unwrap();
    let expected = profile.embedded_governance_genesis().unwrap().unwrap();
    let dao_id = &profile.default_governance_anchor.as_ref().unwrap().dao_id;
    for (name, initialize) in [("new", true), ("restored", true), ("existing", false)] {
        let paths = state
            .profile_manager
            .create(name, Avatar::default())
            .unwrap();
        state.open_database(&paths, &[81; 32], initialize).unwrap();
        {
            let db = state.db.lock().unwrap();
            let bytes = crate::db::governance_genesis::load_pinned_genesis(
                db.as_ref().unwrap().conn(),
                dao_id,
            )
            .unwrap();
            assert_eq!(
                bytes.as_deref(),
                if initialize { Some(expected) } else { None }
            );
        }
        state.db.lock().unwrap().take();
        state.open_database(&paths, &[81; 32], false).unwrap();
        {
            let db = state.db.lock().unwrap();
            let bytes = crate::db::governance_genesis::load_pinned_genesis(
                db.as_ref().unwrap().conn(),
                dao_id,
            )
            .unwrap();
            assert_eq!(
                bytes.as_deref(),
                if initialize { Some(expected) } else { None }
            );
        }
        state.db.lock().unwrap().take();
    }
}
