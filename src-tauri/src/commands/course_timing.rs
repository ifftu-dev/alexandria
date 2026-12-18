//! Course lengths and time-based progress. The behaviour lives in
//! [`crate::course_timing`].

use crate::profile::scope::ProfileState as State;

use crate::course_timing;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course_timing::CourseTiming;
use crate::AppState;

/// Length of every local course and tutorial, with the learner's progress by
/// time where they are enrolled.
#[tauri::command]
pub async fn list_course_timings(state: State<'_, AppState>) -> Result<Vec<CourseTiming>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "course_timing.list",
            move |db| course_timing::list(db).map_err(|e| e.to_string()),
        )
        .await
}
