//! The passages an author's course shares with other courses.

use super::authorship::{require_author, CourseRow};
use crate::db::executor::DatabaseWorkload;
use crate::overlap::arrival::{self, CourseOverlap};
use crate::overlap::compare::{self, CourseMatches, LessonMatch};
use crate::packages::{OwnedExecutorDb, PackageDb};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Compares one of the author's courses, as it is saved now, with the other
/// courses this device knows.
#[tauri::command]
pub async fn course_matches(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<CourseMatches, String> {
    let db = OwnedExecutorDb {
        executor: state.db_executor.clone(),
        lease: state.profile_lease(),
        workload: DatabaseWorkload::Instructor,
    };
    let id = course_id.clone();
    db.run("matches.author", move |db| {
        require_author(db.conn(), CourseRow::Course(&id))
    })
    .await?;
    // Courses that still wait are read meanwhile, for the next check.
    crate::overlap::job::start(&state).await;
    let resolver = state.resolver.lock().await.clone();
    compare::course_matches(&db, &state.content_node, resolver.as_ref(), course_id).await
}

/// The course that most of this one's text is also in, with no credit.
#[tauri::command]
pub async fn course_overlap(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Option<CourseOverlap>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "overlap.large",
            move |db| arrival::large_match(db.conn(), &course_id).map_err(|e| e.to_string()),
        )
        .await
}

/// The passages two published courses share, side by side.
#[tauri::command]
pub async fn course_overlap_passages(
    state: State<'_, AppState>,
    course_id: String,
    other_id: String,
) -> Result<Vec<LessonMatch>, String> {
    let db = OwnedExecutorDb {
        executor: state.db_executor.clone(),
        lease: state.profile_lease(),
        workload: DatabaseWorkload::Learner,
    };
    let resolver = state.resolver.lock().await.clone();
    compare::between(
        &db,
        &state.content_node,
        resolver.as_ref(),
        course_id,
        other_id,
    )
    .await
}
