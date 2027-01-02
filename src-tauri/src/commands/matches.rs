//! The passages an author's course shares with other courses.

use super::authorship::{require_author, CourseRow};
use crate::db::executor::DatabaseWorkload;
use crate::overlap::compare::{self, CourseMatches};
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
