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
    /// Exact Ed25519 author identity. Required in v2 and bound to the embedded
    /// document signing key; absent from legacy v1 documents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did: Option<alexandria_verify::Did>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_signed_course_doc() -> SignedCourseDocument {
        SignedCourseDocument {
            version: COURSE_DOCUMENT_VERSION,
            course_id: "course1".into(),
            author_address: "stake_test1u123".into(),
            author_did: None,
            title: "Intro to Rust".into(),
            description: Some("Learn Rust".into()),
            thumbnail_hash: None,
            tags: vec!["rust".into(), "programming".into()],
            skill_ids: vec!["sk1".into()],
            chapters: vec![DocumentChapter {
                id: "ch1".into(),
                position: 0,
                title: "Getting Started".into(),
                description: None,
                elements: vec![DocumentElement {
                    id: "el1".into(),
                    position: 0,
                    title: "Install Rust".into(),
                    element_type: "text".into(),
                    content_hash: Some("hash1".into()),
                    duration_seconds: None,
                    plugin: None,
                    plugin_config_cid: None,
                    video_chapters: vec![],
                }],
            }],
            created_at: 1700000000,
            updated_at: 1700100000,
            kind: "course".into(),
            completion_policy: None,
            tutor_policy: TutorPolicy::default(),
            signature: "deadbeef".into(),
            public_key: "cafebabe".into(),
        }
    }

    #[test]
    fn signed_course_document_payload_extracts() {
        let signed = sample_signed_course_doc();
        let payload = signed.payload();

        assert_eq!(payload.version, COURSE_DOCUMENT_VERSION);
        assert_eq!(payload.course_id, "course1");
        assert_eq!(payload.author_address, "stake_test1u123");
        assert_eq!(payload.title, "Intro to Rust");
        assert_eq!(payload.tags.len(), 2);
        assert_eq!(payload.chapters.len(), 1);
        assert_eq!(payload.chapters[0].elements.len(), 1);
    }

    #[test]
    fn signed_course_document_serde_roundtrip() {
        let signed = sample_signed_course_doc();
        let json = serde_json::to_string(&signed).unwrap();
        let parsed: SignedCourseDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.signature, "deadbeef");
        assert_eq!(parsed.chapters.len(), 1);
        assert_eq!(parsed.chapters[0].elements[0].title, "Install Rust");
    }

    #[test]
    fn course_document_payload_serde_roundtrip() {
        let payload = CourseDocumentPayload {
            version: COURSE_DOCUMENT_VERSION,
            course_id: "c1".into(),
            author_address: "addr1".into(),
            author_did: None,
            title: "Test".into(),
            description: None,
            thumbnail_hash: None,
            tags: vec![],
            skill_ids: vec![],
            chapters: vec![],
            created_at: 0,
            updated_at: 0,
            kind: "course".into(),
            completion_policy: None,
            tutor_policy: TutorPolicy::default(),
        };
        let json = serde_json::to_string(&payload).unwrap();
        let parsed: CourseDocumentPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.course_id, "c1");
        assert!(parsed.chapters.is_empty());
    }

    #[test]
    fn document_chapter_with_elements_serde() {
        let chapter = DocumentChapter {
            id: "ch1".into(),
            position: 0,
            title: "Chapter 1".into(),
            description: Some("First chapter".into()),
            elements: vec![
                DocumentElement {
                    id: "el1".into(),
                    position: 0,
                    title: "Video".into(),
                    element_type: "video".into(),
                    content_hash: Some("hash".into()),
                    duration_seconds: Some(300),
                    plugin: None,
                    plugin_config_cid: None,
                    video_chapters: vec![VideoChapter {
                        title: "Intro".into(),
                        start_seconds: 0,
                        position: 0,
                    }],
                },
                DocumentElement {
                    id: "el2".into(),
                    position: 1,
                    title: "Quiz".into(),
                    element_type: "assessment".into(),
                    content_hash: None,
                    duration_seconds: None,
                    plugin: None,
                    plugin_config_cid: None,
                    video_chapters: vec![],
                },
            ],
        };
        let json = serde_json::to_string(&chapter).unwrap();
        let parsed: DocumentChapter = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.elements.len(), 2);
        assert_eq!(parsed.elements[0].duration_seconds, Some(300));
        assert_eq!(parsed.elements[1].content_hash, None);
    }
}
