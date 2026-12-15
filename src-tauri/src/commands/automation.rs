// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tauri IPC commands for per-profile automation scheduling, event-driven
//! evaluation, and atomic reminder/review-queue mutations.
//!
//! All state transitions run through [`crate::automation`] inside a
//! `BEGIN IMMEDIATE` SQLite transaction under the active profile's
//! [`crate::profile::scope::ProfileLease`] using the native local clock and
//! persisted notification quiet-hours settings, then emit `settings-changed`
//! when persisted state changed so every open window stays coherent.

use tauri::AppHandle;

use super::settings::emit_changed;
use super::with_conn;
use crate::automation::{
    self, AutomationEvaluationResult, AutomationEvent, ReminderMutation, ReviewItemMutation,
};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Run a foreground scheduled automation check for the active profile using
/// the device's native local wall clock.
///
/// Safe across concurrent windows and retries: SQLite `BEGIN IMMEDIATE`
/// transactions guarantee each due slot commits at most once.
#[tauri::command]
pub async fn automation_run_scheduled(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<AutomationEvaluationResult>, String> {
    let output = with_conn(&state, "automation.run-scheduled", move |conn| {
        automation::run_scheduled_check(conn).map_err(|e| e.to_string())
    })
    .await?;
    if output.state_changed {
        emit_changed(&app, None);
    }
    Ok(output.results)
}

/// Evaluate an event-driven automation trigger (or a single rule when
/// `rule_id` is supplied) using the device's native local clock and
/// settings-derived quiet hours, committing outputs + consumed keys atomically.
#[tauri::command]
pub async fn automation_execute_event(
    app: AppHandle,
    state: State<'_, AppState>,
    event: AutomationEvent,
    rule_id: Option<String>,
) -> Result<Vec<AutomationEvaluationResult>, String> {
    let output = with_conn(&state, "automation.execute-event", move |conn| {
        automation::execute_event(conn, event, rule_id.as_deref()).map_err(|e| e.to_string())
    })
    .await?;
    if output.state_changed {
        emit_changed(&app, None);
    }
    Ok(output.results)
}

/// Complete or dismiss a local private reminder atomically.
#[tauri::command]
pub async fn automation_update_reminder(
    app: AppHandle,
    state: State<'_, AppState>,
    reminder_id: String,
    action: ReminderMutation,
) -> Result<bool, String> {
    let changed = with_conn(&state, "automation.update-reminder", move |conn| {
        automation::update_reminder(conn, &reminder_id, action).map_err(|e| e.to_string())
    })
    .await?;
    if changed {
        emit_changed(&app, None);
    }
    Ok(changed)
}

/// Approve (manual-only) or dismiss an external message review draft atomically.
#[tauri::command]
pub async fn automation_update_review_item(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
    action: ReviewItemMutation,
) -> Result<bool, String> {
    let changed = with_conn(&state, "automation.update-review-item", move |conn| {
        automation::update_review_item(conn, &item_id, action).map_err(|e| e.to_string())
    })
    .await?;
    if changed {
        emit_changed(&app, None);
    }
    Ok(changed)
}
