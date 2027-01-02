use serde::{Deserialize, Serialize};

use crate::domain::course_credit::{LessonSource, Licence};

/// A course in the local database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub author_address: String,
    pub author_name: Option<String>,
    pub content_cid: Option<String>,
    pub thumbnail_cid: Option<String>,
    pub thumbnail_svg: Option<String>,
    pub tags: Option<Vec<String>>,
    pub skill_ids: Option<Vec<String>>,
    pub version: i64,
    pub status: String,
    pub published_at: Option<String>,
    pub on_chain_tx: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// `"course"` or `"tutorial"`. Defaults to `"course"` for rows
    /// that predate migration 020.
    #[serde(default = "default_course_kind")]
    pub kind: String,
    /// Where this content came from. `"ai_generated"` marks seeded
    /// example content; `None` means user-created. Free-form TEXT so
    /// future provenance values do not require a schema change.
    /// Added in migration 031.
    #[serde(default)]
    pub provenance: Option<String>,
    /// Short-form DID of the course owner: `courses.creator_did`, or this
    /// profile's DID for a course it authored and has not yet published.
    #[serde(default)]
    pub creator_did: Option<String>,
    /// The owner's `@username` as published with the course (never set for a
    /// private profile). `author_name` holds their display name.
    #[serde(default)]
    pub author_username: Option<String>,
    /// Co-instructors from the course's public teaching roster. Teaching
    /// assistants are never listed.
    #[serde(default)]
    pub co_instructors: Vec<crate::domain::people::PersonRef>,
    /// What others may do with the course; `None` for one that arrived
    /// without saying.
    #[serde(default)]
    pub licence: Option<Licence>,
}

fn default_course_kind() -> String {
    "course".to_string()
}

/// Request to create a new course.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCourseRequest {
    pub title: String,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub skill_ids: Option<Vec<String>>,
    /// `"course"` (default) or `"tutorial"` — the composer creates
    /// draft tutorials as one-implicit-chapter courses.
    #[serde(default)]
    pub kind: Option<String>,
    /// A cover drawn in the app (`src/utils/courseCover.ts`). Checked by
    /// `validate_cover_svg`; rendering sanitises it again.
    #[serde(default)]
    pub thumbnail_svg: Option<String>,
}

/// Request to update an existing course.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCourseRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub skill_ids: Option<Vec<String>>,
    pub status: Option<String>,
    /// Replaces the drawn cover; an empty string removes it. Refused while
    /// the course has an image cover (`thumbnail_cid`), which takes precedence.
    #[serde(default)]
    pub thumbnail_svg: Option<String>,
    #[serde(default)]
    pub licence: Option<Licence>,
}

/// A chapter within a course.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chapter {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub description: Option<String>,
    pub position: i64,
}

/// Request to create a new chapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChapterRequest {
    pub title: String,
    pub description: Option<String>,
}

/// Request to update an existing chapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateChapterRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub position: Option<i64>,
}

/// An element (learning item) within a chapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Element {
    pub id: String,
    pub chapter_id: String,
    pub title: String,
    pub element_type: String,
    pub content_cid: Option<String>,
    pub content_inline: Option<String>,
    pub position: i64,
    pub duration_seconds: Option<i64>,
    /// Manifest id (`did:key:<author>#<slug>`) of the plugin this element
    /// dispatches to. `None` for built-in element types. When
    /// `element_type == "plugin"`, this must be set.
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// Oldest plugin version the lesson accepts. Any compatible installed
    /// version (semver caret) at least this one plays it; see
    /// [`crate::plugins::identity`].
    #[serde(default)]
    pub plugin_min_version: Option<String>,
    /// CID of per-element plugin configuration (lesson content passed to
    /// the plugin at `init`). `None` means the plugin uses its defaults.
    #[serde(default)]
    pub plugin_config_cid: Option<String>,
    /// The work this lesson builds on.
    #[serde(default)]
    pub sources: Vec<LessonSource>,
    /// What AI did in this lesson. Worked out, never set by a request.
    #[serde(default)]
    pub made_with: Vec<alexandria_studio::credit::MadeWith>,
    /// A plugin lesson whose answers travel with it, so it earns no credential.
    #[serde(default)]
    pub practice: bool,
    /// A video's captions, one file for each language.
    #[serde(default)]
    pub captions: Vec<alexandria_studio::captions::Track>,
}

/// Request to create a new element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateElementRequest {
    pub title: String,
    pub element_type: String,
    pub content_hash: Option<String>,
    pub duration_seconds: Option<i64>,
    /// Inline JSON/markdown body (quizzes, text lessons) — the composer
    /// authors these without a round-trip through the blob store.
    #[serde(default)]
    pub content_inline: Option<String>,
    /// Plugin binding for `element_type == "plugin"`: manifest id and
    /// minimum version.
    #[serde(default)]
    pub plugin_id: Option<String>,
    #[serde(default)]
    pub plugin_min_version: Option<String>,
    #[serde(default)]
    pub plugin_config_cid: Option<String>,
}

/// Request to update an existing element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateElementRequest {
    pub title: Option<String>,
    pub element_type: Option<String>,
    pub content_hash: Option<String>,
    pub position: Option<i64>,
    pub duration_seconds: Option<i64>,
    /// `Some(...)` overwrites; `None` leaves untouched. Clearing an
    /// inline body is done by sending `Some("")`.
    #[serde(default)]
    pub content_inline: Option<String>,
    #[serde(default)]
    pub plugin_id: Option<String>,
    #[serde(default)]
    pub plugin_min_version: Option<String>,
    #[serde(default)]
    pub plugin_config_cid: Option<String>,
    /// Replaces the lesson's credits; an empty list removes them.
    #[serde(default)]
    pub sources: Option<Vec<LessonSource>>,
}

/// A single video chapter marker (title + start second), used when
/// creating a tutorial so the timestamp navigation is authored in the
/// same call as the tutorial itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoChapterInput {
    pub title: String,
    pub start_seconds: i64,
}

/// Optional end-of-video quiz attached to a tutorial. When present,
/// it becomes a second `course_elements` row of `element_type='quiz'`
/// with the same skill tags — this is what lets watching + passing
/// the quiz feed the evidence pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TutorialQuizInput {
    /// Quiz body — JSON matching the existing quiz element format
    /// (questions, options, correct answers). Stored inline in the
    /// `course_elements.content_inline` column.
    pub content_json: String,
}

/// Skill tag on a tutorial: a skill ID plus the weight with which
/// completing the tutorial contributes to evidence for that skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillTagInput {
    pub skill_id: String,
    /// Weight in [0.0, 1.0]. Defaults to 1.0 at the DB layer.
    pub weight: Option<f64>,
}

/// Everything needed to publish a standalone video tutorial in one shot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishTutorialRequest {
    pub title: String,
    pub description: Option<String>,
    /// BLAKE3 content hash of the uploaded video blob (produced via
    /// `content_add`). Must already exist in the iroh store.
    pub video_content_hash: String,
    /// Optional BLAKE3 thumbnail hash.
    pub thumbnail_hash: Option<String>,
    /// Video duration in seconds (for UI display + trust_factor logic).
    pub duration_seconds: Option<i64>,
    /// At least one skill tag is required — a tutorial without a
    /// skill is just a video, not a learning artefact.
    pub skill_tags: Vec<SkillTagInput>,
    /// Optional chapter markers for timestamp navigation.
    #[serde(default)]
    pub video_chapters: Vec<VideoChapterInput>,
    /// Optional end-of-video quiz (grants partial skill evidence on pass).
    pub quiz: Option<TutorialQuizInput>,
    /// Free-text tags for discovery.
    #[serde(default)]
    pub tags: Vec<String>,
}
