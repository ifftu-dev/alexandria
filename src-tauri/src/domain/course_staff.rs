//! Domain types for course-scoped staff grants, memberships, and handoffs.
//!
//! Mirrors `src/types/index.ts` in `snake_case`.

use serde::{Deserialize, Serialize};

pub use alexandria_verify::course_staff::{
    CourseStaffEntry, CourseStaffList, CourseStaffListPayload, CourseStaffRole, StaffAction,
    StaffCapabilities,
};

/// A course on which the active profile holds owner or staff authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseStaffMembership {
    pub course_id: String,
    pub course_title: String,
    pub owner_did: String,
    pub capabilities: StaffCapabilities,
}

/// Recorded handoff of open review work back to the course owner when a staff
/// member is removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseStaffHandoff {
    pub id: String,
    pub course_id: String,
    pub from_staff_did: String,
    pub to_owner_did: String,
    pub attempt_id: Option<String>,
    pub reason: String,
    pub list_version: u64,
    pub handed_off_at: String,
}

/// Where unclaimed review work for a course routes: directly to the owner when
/// no teaching assistants are appointed (solo-author fallback), or to the active
/// course staff pool (which still includes the owner for oversight).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UnclaimedRouting {
    CourseOwner {
        owner_did: String,
    },
    StaffPool {
        owner_did: String,
        active_staff_dids: Vec<String>,
    },
}
