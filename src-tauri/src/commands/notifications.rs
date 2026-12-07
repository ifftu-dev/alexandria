// SPDX-License-Identifier: AGPL-3.0-or-later
//! IPC for the notification list and this device's push registration.

use tauri::AppHandle;

use crate::db::executor::DatabaseWorkload;
use crate::notifications::{
    self, NewNotification, NotificationKind, NotificationOpen, NotificationPermissionOutcome,
    NotificationRow, PushStatus,
};
use crate::profile::scope::ProfileLease;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Newest first; `limit` defaults to 100.
#[tauri::command]
pub async fn notifications_list(
    state: State<'_, AppState>,
    limit: Option<u32>,
    unread_only: Option<bool>,
) -> Result<Vec<NotificationRow>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "notifications.list",
            move |db| {
                notifications::list(db.conn(), limit, unread_only.unwrap_or(false))
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

#[tauri::command]
pub async fn notifications_unread_count(state: State<'_, AppState>) -> Result<u32, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "notifications.unread",
            |db| notifications::unread_count(db.conn()).map_err(|e| e.to_string()),
        )
        .await
}

#[tauri::command]
pub async fn notifications_mark_read(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let lease = state.profile_lease();
    let unread = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "notifications.mark_read",
            move |db| {
                let now = crate::clock::now_rfc3339();
                notifications::mark_read(db.conn(), &ids, &now).map_err(|e| e.to_string())?;
                notifications::unread_count(db.conn()).map_err(|e| e.to_string())
            },
        )
        .await?;
    notifications::emit_changed(&app, lease.session_id(), unread);
    Ok(())
}

#[tauri::command]
pub async fn notifications_mark_all_read(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let lease = state.profile_lease();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "notifications.mark_all_read",
            |db| {
                let now = crate::clock::now_rfc3339();
                notifications::mark_all_read(db.conn(), &now)
                    .map(drop)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    notifications::emit_changed(&app, lease.session_id(), 0);
    Ok(())
}

/// Delete every notification. What they reported stays reported, so the
/// next background pass does not bring them all back.
#[tauri::command]
pub async fn notifications_clear(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let lease = state.profile_lease();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "notifications.clear",
            |db| {
                notifications::clear(db.conn())
                    .map(drop)
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    notifications::emit_changed(&app, lease.session_id(), 0);
    Ok(())
}

/// Run one Cloud discovery pass for this profile now instead of waiting for
/// the background loop. A phone's webview calls this when the app comes back
/// to the foreground; a pass already running is joined, not repeated.
/// Returns how many notifications the pass recorded.
#[tauri::command]
pub async fn notifications_discover(app: AppHandle, lease: ProfileLease) -> Result<usize, String> {
    notifications::cloud_pull::discover(&app, lease)
        .await
        .map_err(|e| e.to_string())
}

/// Ask the OS for permission to show banners. The desktop needs none and
/// answers `granted`; a phone shows its prompt the first time.
///
/// `granted` or `denied` is the learner's answer; `prompt_unavailable` means
/// the system prompt could not run at all. Errs only when the profile session
/// changed before asking.
#[tauri::command]
pub async fn notifications_permission_request(
    app: AppHandle,
    lease: ProfileLease,
) -> Result<NotificationPermissionOutcome, String> {
    if !lease.is_current() {
        return Err("profile session changed".into());
    }
    // Permission is device-global; do not retain a profile while awaiting the OS.
    drop(lease);
    if !cfg!(mobile) {
        return Ok(NotificationPermissionOutcome::Granted);
    }
    let answer = tauri_plugin_mobile_push::request_permission(&app)
        .await
        .map_err(|e| e.to_string());
    if let Err(error) = &answer {
        log::warn!("notifications: the permission prompt could not run: {error}");
    }
    Ok(NotificationPermissionOutcome::of_prompt(answer))
}

/// Peek at a validated tap even while locked. Only the matching admitted
/// profile can consume it after navigation through notifications_consume_open.
#[tauri::command]
pub async fn notifications_pending_open(
    state: tauri::State<'_, AppState>,
) -> Result<Option<NotificationOpen>, String> {
    notifications::opens::pending(&state)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn notifications_consume_open(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    notifications::opens::consume(&state, &state.profile_lease(), &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn push_status(state: State<'_, AppState>) -> Result<PushStatus, String> {
    notifications::push::status(&state, state.profile_lease())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn push_register(app: AppHandle, lease: ProfileLease) -> Result<PushStatus, String> {
    notifications::push::register(&app, lease)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn push_unregister(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PushStatus, String> {
    notifications::push::unregister(&app, state.profile_lease())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn push_set_enabled(
    app: AppHandle,
    lease: ProfileLease,
    enabled: bool,
) -> Result<PushStatus, String> {
    use tauri::Manager;
    let status = notifications::push::reconcile(
        &app.state::<AppState>(),
        lease.clone(),
        None,
        Some(enabled),
    )
    .await
    .map_err(|e| e.to_string())?;
    use tauri::Emitter;
    if lease.is_current() {
        let _ = app.emit(
            "settings-changed",
            serde_json::json!({ "key": "notifications.push_enabled" }),
        );
    }
    if enabled {
        notifications::push::register(&app, lease)
            .await
            .map_err(|e| e.to_string())
    } else {
        Ok(status)
    }
}

/// The debug-only test emitter runs only when the build is a debug build.
fn test_emitter_allowed(debug_build: bool) -> Result<(), String> {
    if debug_build {
        Ok(())
    } else {
        Err("test notifications exist in debug builds only".into())
    }
}

/// Push a notification of `kind` through the whole pipeline, for trying the
/// list, the badge and the banner by hand. Debug builds only: a release build
/// refuses it (see `test_emitter_allowed`), and nothing in the UI calls it.
#[tauri::command]
pub async fn notifications_emit_test(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
) -> Result<NotificationRow, String> {
    test_emitter_allowed(cfg!(debug_assertions))?;
    let kind =
        NotificationKind::parse(&kind).ok_or(format!("unknown notification kind `{kind}`"))?;
    let id = uuid::Uuid::new_v4().to_string();
    let notification = match notifications::cloud_copy(kind, &id) {
        Some((title, body, route)) => NewNotification::new(kind, title, body)
            .route(notifications::cloud_destination(kind, route, &id)),
        None => NewNotification::new(
            kind,
            format!("Test: {kind}"),
            "A notification produced on request, to see how it looks.",
        )
        .route("/notifications"),
    }
    .payload(serde_json::json!({ "id": id, "test": true }));
    let lease = state.profile_lease();
    let recorded = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            lease.clone(),
            "notifications.emit_test",
            move |db| {
                notifications::record_if_enabled(db.conn(), &notification)
                    .map_err(|e| e.to_string())
            },
        )
        .await?
        .ok_or("notifications are switched off for this profile")?;
    notifications::announce(&app, lease.session_id(), &recorded);
    Ok(recorded.row)
}

#[cfg(test)]
mod tests {
    use crate::notifications::push;

    #[test]
    fn the_test_emitter_is_refused_outside_debug_builds() {
        assert_eq!(
            super::test_emitter_allowed(false),
            Err("test notifications exist in debug builds only".to_string())
        );
        assert_eq!(super::test_emitter_allowed(true), Ok(()));
    }

    #[tokio::test]
    async fn locked_pending_open_ipc_peeks_without_consuming_and_requires_session_for_ack() {
        use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets};
        let directory = tempfile::tempdir().unwrap();
        let state = push::boundary_tests::active(directory.path()).await;
        let profile = state.profile_manager.paths_for(&state.active_id().unwrap());
        state.stop_active_profile().await.unwrap();
        let mut intent = push::tapped(
            &state,
            serde_json::json!({"local": true, "data": {"__EXTRA__": {
                "profileId": profile.id.as_str(), "networkId": crate::notifications::recipients::network().unwrap(),
                "notificationId": "11111111-1111-4111-8111-111111111111", "route": "/notifications"
            }}}),
        )
        .unwrap()
        .unwrap();
        intent.route.clear();
        let state = std::sync::Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique state"));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                super::notifications_pending_open,
                super::notifications_consume_open
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        for command in [
            "notifications_pending_open",
            "notifications_pending_open",
            "notifications_consume_open",
        ] {
            let webview = webview.clone();
            let id = intent.id.clone();
            let response = tokio::task::spawn_blocking(move || {
                get_ipc_response(
                    &webview,
                    tauri::webview::InvokeRequest {
                        cmd: command.into(),
                        callback: tauri::ipc::CallbackFn(0),
                        error: tauri::ipc::CallbackFn(1),
                        url: "tauri://localhost".parse().unwrap(),
                        body: tauri::ipc::InvokeBody::Json(serde_json::json!({"id": id})),
                        headers: Default::default(),
                        invoke_key: tauri::test::INVOKE_KEY.to_string(),
                    },
                )
            })
            .await
            .unwrap();
            if command == "notifications_pending_open" {
                let wire = response
                    .unwrap()
                    .deserialize::<serde_json::Value>()
                    .unwrap();
                assert_eq!(
                    wire,
                    serde_json::json!({
                        "id": intent.id, "profile_id": profile.id.as_str(),
                        "recipient": null, "route": "",
                        "network_id": crate::notifications::recipients::network().unwrap(),
                    })
                );
            } else {
                assert_eq!(
                    response.unwrap_err(),
                    serde_json::json!("profile session header is required")
                );
            }
        }
    }
}
