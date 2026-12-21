//! Commands for recording and displaying device-local video timeline activity.

use super::with_conn;
use crate::profile::scope::ProfileState as State;
use crate::video_signals::{self, VideoSignalPayload, VideoSignalsSummary};
use crate::AppState;

#[tauri::command]
pub async fn video_record_signal(
    state: State<'_, AppState>,
    course_id: String,
    element_id: String,
    signal_kind: String,
    timestamp_seconds: f64,
    duration_seconds: f64,
) -> Result<(), String> {
    let Some(bucket) = video_signals::bucket_for_timestamp(timestamp_seconds, duration_seconds)
    else {
        return Ok(());
    };
    let payload = VideoSignalPayload {
        course_id,
        element_id,
        signal_kind,
        bucket,
    };
    with_conn(&state, "video-signals.record", move |conn| {
        video_signals::record_bucket(conn, &payload, "local", true)
    })
    .await
}

/// Fetch aggregated watch/replay buckets and popular note spots for a video.
#[tauri::command]
pub async fn video_get_signals(
    state: State<'_, AppState>,
    course_id: String,
    element_id: String,
) -> Result<VideoSignalsSummary, String> {
    with_conn(&state, "video-signals.get", move |conn| {
        video_signals::summarize(conn, &course_id, &element_id)
    })
    .await
}
