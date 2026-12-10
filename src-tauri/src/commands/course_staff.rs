//! Tauri IPC commands for course-scoped staff grants and capabilities.

use crate::credentials::Issuer;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course_staff::{
    CourseStaffList, CourseStaffMembership, CourseStaffRole, StaffCapabilities,
};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Return the verified owner-signed `CourseStaffList` for `course_id`, or `None`
/// if no staff list has been created yet (solo-author fallback).
#[tauri::command]
pub async fn course_staff_get_list(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Option<CourseStaffList>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "course_staff.get_list",
            move |db| {
                let actor = crate::commands::identity::local_did(db.conn())
                    .ok_or_else(|| "this profile has no identity yet".to_string())?;
                crate::course_staff::verify_staff_action(
                    db.conn(),
                    &course_id,
                    &actor,
                    crate::domain::course_staff::StaffAction::ListQueue,
                )
                .map_err(|e| e.to_string())?;
                crate::course_staff::get_staff_list(db.conn(), &course_id)
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Appoint or update a staff member on `course_id` (including toggling
/// `can_release_grades` delegation on a named TA). Signed by the course owner.
#[tauri::command]
pub async fn course_staff_set_member(
    state: State<'_, AppState>,
    course_id: String,
    staff_did: String,
    role: CourseStaffRole,
    can_release_grades: bool,
) -> Result<CourseStaffList, String> {
    let (owner_key, _) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "course_staff.set_member",
            move |db| {
                crate::course_staff::set_staff_member(
                    db.conn(),
                    &owner_key,
                    &course_id,
                    &staff_did,
                    role,
                    can_release_grades,
                )
                .map_err(|e| e.to_string())
            },
        )
        .await
}

/// Remove a staff member from `course_id`. Bumps the owner-signed list version
/// and hands any open claims back to the course owner with preserved history.
#[tauri::command]
pub async fn course_staff_remove_member(
    state: State<'_, AppState>,
    course_id: String,
    staff_did: String,
) -> Result<CourseStaffList, String> {
    let (owner_key, _) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "course_staff.remove_member",
            move |db| {
                let (list, _handoffs) = crate::course_staff::remove_staff_member(
                    db.conn(),
                    &owner_key,
                    &course_id,
                    &staff_did,
                )
                .map_err(|e| e.to_string())?;
                Ok(list)
            },
        )
        .await
}

/// Evaluate the active profile's verified staff capabilities on `course_id`.
#[tauri::command]
pub async fn course_staff_my_capabilities(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<StaffCapabilities, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "course_staff.my_capabilities",
            move |db| {
                let actor_did = crate::commands::identity::local_did(db.conn())
                    .ok_or_else(|| "this profile has no identity yet".to_string())?;
                crate::course_staff::capabilities_for_actor(db.conn(), &course_id, &actor_did)
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

/// List every course on which the active profile holds verified owner or staff
/// authority.
#[tauri::command]
pub async fn course_staff_list_my_courses(
    state: State<'_, AppState>,
) -> Result<Vec<CourseStaffMembership>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "course_staff.list_my_courses",
            move |db| {
                let actor_did = crate::commands::identity::local_did(db.conn())
                    .ok_or_else(|| "this profile has no identity yet".to_string())?;
                crate::course_staff::list_courses_for_staff(db.conn(), &actor_did)
                    .map_err(|e| e.to_string())
            },
        )
        .await
}
