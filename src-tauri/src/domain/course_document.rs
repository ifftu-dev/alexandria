//! Course document types for iroh publication.
//!
//! A course document is a signed JSON blob stored on iroh (or fetched
//! from a public URL origin) that contains the full course structure:
//! metadata, chapters, elements, and asset references.
//!
//! The document format mirrors v1's protobuf structure but uses JSON
//! for universal parseability and human readability.

use serde::{Deserialize, Serialize};

use alexandria_studio::model::TutorPolicy;

use crate::domain::course_credit::{LessonSource, Licence};
use crate::domain::people::TeachingRosterMember;
use crate::plugins::identity::PluginRef;
pub use alexandria_verify::course::CourseCompletionPolicy;

pub const COURSE_DOCUMENT_VERSION: u32 = 2;

/// The element type of a package element: one whole standards package
/// (SCORM 1.2, SCORM 2004 or cmi5), whose `content_hash` is the hash of the
/// package archive. A new value of the free `element_type` string, so the
/// document format version does not change; a node that does not know it
/// shows its unknown-element notice. See `crate::packages`.
pub const PACKAGE_ELEMENT_TYPE: &str = "package";

/// The element types a course's completion is assessed on: each needs a
/// passing graded submission (an `interactive` element, a completion) before
/// a completion witness can be claimed. The one list every reader of
/// "assessed" uses. [`PACKAGE_ELEMENT_TYPE`] is never in it: a package
/// result is a self-report from untrusted script (ADR 0003).
pub const ASSESSED_ELEMENT_TYPES: [&str; 3] = ["quiz", "interactive", "assessment"];

/// The score (0..1) at which an assessed element counts as passed: for a
/// course-completion witness and for the pass or fail a learning record
/// states.
pub const ASSESSMENT_PASS_SCORE: f64 = 0.6;

/// The unsigned course document payload (everything that gets signed).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CourseDocumentPayload {
    /// Document format version. Version 2 is the only supported format; it
    /// carries the author DID and the immutable completion policy.
    pub version: u32,
    /// Deterministic course ID: blake2b(author_address + title + timestamp).
    pub course_id: String,
    /// Cardano stake address of the author.
    pub author_address: String,
    /// Short-form `did:peer:4zQm...` author identity. Required in v2 and bound
    /// to `author_did_document` and the embedded document signing key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did: Option<alexandria_verify::Did>,
    /// Long-form `did:peer:4zQm...:z...` document committing to all four author
    /// keys so peers verify `author_did` offline against `public_key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did_document: Option<String>,
    /// Course title.
    pub title: String,
    /// Course description.
    pub description: Option<String>,
    /// BLAKE3 hash of the thumbnail image (if any).
    pub thumbnail_hash: Option<String>,
    /// Tags for discovery.
    pub tags: Vec<String>,
    /// Skill IDs this course covers.
    pub skill_ids: Vec<String>,
    /// Ordered list of chapters with nested elements.
    pub chapters: Vec<DocumentChapter>,
    /// Unix timestamp of course creation.
    pub created_at: i64,
    /// Unix timestamp of this publication.
    pub updated_at: i64,
    /// Document kind: `"course"` (default) or `"tutorial"`. Serde default
    /// keeps documents from older nodes parseable as regular courses.
    #[serde(default = "default_kind")]
    pub kind: String,
    /// Author-selected endorsement requirements for this exact document.
    /// Absence means completion remains a learner self-claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_policy: Option<CourseCompletionPolicy>,
    /// Public learner-tutor behavior chosen by the instructor. Disabled policies
    /// are omitted so signatures on course documents from older nodes remain valid.
    #[serde(default, skip_serializing_if = "TutorPolicy::is_disabled")]
    pub tutor_policy: TutorPolicy,
    /// The public teaching roster: the owner (the author) first, then the
    /// co-instructors of the owner-signed staff list, each with the name
    /// snapshot they publish. Teaching assistants are never on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teaching_roster: Vec<TeachingRosterMember>,
    /// What others may do with the course. Publishing requires one; a course
    /// published before licences existed has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<Licence>,
    /// BLAKE3 hash of the course's text fingerprint, by which other devices
    /// find passages it shares with other courses. Published courses name
    /// one when they have written lessons. See `crate::overlap::course`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_hash: Option<String>,
}

fn default_kind() -> String {
    "course".to_string()
}

/// A chapter in the course document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentChapter {
    /// Chapter ID.
    pub id: String,
    /// Display position (0-indexed).
    pub position: i64,
    /// Chapter title.
    pub title: String,
    /// Chapter description.
    pub description: Option<String>,
    /// Ordered list of learning elements.
    pub elements: Vec<DocumentElement>,
}

/// A learning element in the course document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentElement {
    /// Element ID.
    pub id: String,
    /// Display position (0-indexed).
    pub position: i64,
    /// Element title.
    pub title: String,
    /// Element type: video, text, quiz, interactive, assessment, plugin,
    /// [`PACKAGE_ELEMENT_TYPE`], among others.
    pub element_type: String,
    /// BLAKE3 hash of the element content blob (video, PDF, package
    /// archive, etc.).
    pub content_hash: Option<String>,
    /// The plugin a `plugin` element plays in: its manifest id
    /// (`did:key:<publisher>#<slug>`) and the oldest version the lesson
    /// accepts. Present for every plugin element, so a learner's device can
    /// install what the course needs. For a plugin with a visual editor
    /// (`authoring`), `content_hash` is the public lesson configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRef>,
    /// BLAKE3 hash of a non-visual plugin's public configuration blob (such as
    /// IRL Review's authored prompt, accepted formats, rubric, and terms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_config_cid: Option<String>,
    /// Duration in seconds (for video/audio elements).
    pub duration_seconds: Option<i64>,
    /// Optional timestamp-based chapter markers for video elements.
    /// Empty/absent for non-video elements or videos without chapters.
    /// Serde-default keeps older documents parseable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub video_chapters: Vec<VideoChapter>,
    /// The work this lesson builds on, as its author credits it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<LessonSource>,
    /// What AI did in this lesson, as Alexandria worked it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made_with: Vec<alexandria_studio::credit::MadeWith>,
    /// A plugin lesson published with the answers its self-check needs. It
    /// gives feedback and never earns a credential.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub practice: bool,
    /// A video's captions, one WebVTT file for each language.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captions: Vec<alexandria_studio::captions::Track>,
}

/// A single chapter marker within a video element (used for
/// timestamp-based navigation in tutorials).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoChapter {
    /// Chapter title (shown in the UI).
    pub title: String,
    /// Timestamp in seconds from the start of the video.
    pub start_seconds: i64,
    /// Display position / ordering (0-indexed).
    pub position: i64,
}

/// A signed course document (payload + Ed25519 signature).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedCourseDocument {
    // -- Payload fields (flattened) --
    pub version: u32,
    pub course_id: String,
    pub author_address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did: Option<alexandria_verify::Did>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did_document: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub thumbnail_hash: Option<String>,
    pub tags: Vec<String>,
    pub skill_ids: Vec<String>,
    pub chapters: Vec<DocumentChapter>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_policy: Option<CourseCompletionPolicy>,
    #[serde(default, skip_serializing_if = "TutorPolicy::is_disabled")]
    pub tutor_policy: TutorPolicy,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teaching_roster: Vec<TeachingRosterMember>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<Licence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_hash: Option<String>,

    // -- Cryptographic fields --
    /// Ed25519 signature over the payload JSON (hex-encoded, 128 chars).
    pub signature: String,
    /// Ed25519 public key of the signer (hex-encoded, 64 chars).
    pub public_key: String,
}

impl SignedCourseDocument {
    /// Extract the unsigned payload for signature verification.
    pub fn payload(&self) -> CourseDocumentPayload {
        CourseDocumentPayload {
            version: self.version,
            course_id: self.course_id.clone(),
            author_address: self.author_address.clone(),
            author_did: self.author_did.clone(),
            author_did_document: self.author_did_document.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            thumbnail_hash: self.thumbnail_hash.clone(),
            tags: self.tags.clone(),
            skill_ids: self.skill_ids.clone(),
            chapters: self.chapters.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            kind: self.kind.clone(),
            completion_policy: self.completion_policy.clone(),
            tutor_policy: self.tutor_policy.clone(),
            teaching_roster: self.teaching_roster.clone(),
            licence: self.licence,
            fingerprint_hash: self.fingerprint_hash.clone(),
        }
    }
}

/// Result of publishing a course document to iroh.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishCourseResult {
    /// BLAKE3 hash of the stored document (64-char hex).
    pub content_hash: String,
    /// Size of the document in bytes.
    pub size: u64,
}
