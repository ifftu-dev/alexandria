pub mod access;
#[cfg(unix)]
pub mod broker;
pub mod captions;
pub mod credentials;
pub mod credit;
pub mod drafts;
pub mod gate;
pub mod grants;
pub mod guides;
pub mod integrity;
pub mod jd_parser;
pub mod keyword_search;
pub mod learning;
#[cfg(feature = "meaning-search")]
pub mod meaning_search;
pub mod model;
pub mod package;
pub mod provider;
pub mod skills;
pub mod store;
pub mod videos;
pub mod xapi;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("permission_denied: course not found or not authored by you")]
    Permission,
    #[error("not_found: no published course or lesson with that identifier")]
    NotFound,
    #[error("profile_locked: unlock your profile")]
    Locked,
    #[error("conflict: this draft changed; reload before saving")]
    Conflict,
    #[error("assessment_active: AI assistance is paused while an assessment is in progress")]
    AssessmentActive,
    #[error("invalid_input: {0}")]
    Invalid(String),
    #[error("unavailable: {0}")]
    Unavailable(String),
    #[error("storage_error: studio data could not be accessed")]
    Storage(#[from] rusqlite::Error),
    #[error("invalid_data: studio data could not be decoded")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
