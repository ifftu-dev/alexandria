use serde::{Deserialize, Serialize};

/// An enrollment in a course.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Enrollment {
    pub id: String,
    pub course_id: String,
    /// Exact verified course document selected when this enrollment began.
    /// Historical rows created before migration 091 remain unbound.
    pub course_document_cid: Option<String>,
    pub course_document_version: Option<i64>,
    /// Canonical author-signed policy projection for this exact CID.
    pub completion_policy_json: Option<String>,
    pub enrolled_at: String,
    pub completed_at: Option<String>,
    pub status: String,
    pub updated_at: String,
    /// The lesson last opened in this enrolment, on any of the learner's
    /// devices. It may name a lesson the course no longer has.
    pub last_element_id: Option<String>,
    pub last_activity_at: Option<String>,
}

/// Progress on a single course element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementProgress {
    pub id: String,
    pub enrollment_id: String,
    pub element_id: String,
    pub status: String,
    pub score: Option<f64>,
    pub time_spent: i64,
    pub completed_at: Option<String>,
    pub updated_at: String,
}

/// Request to update progress on an element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressRequest {
    pub element_id: String,
    pub status: String,
    pub score: Option<f64>,
    pub time_spent: Option<i64>,
    /// Sentinel integrity session ID — linked to evidence records.
    pub integrity_session_id: Option<String>,
    /// Final integrity score from the Sentinel engine (0.0 to 1.0).
    pub integrity_score: Option<f64>,
}
