//! Model tasks and the content each may disclose. Tiers describe the task's
//! purpose. The saved connection or deployment still selects the actual model.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Embedding,
    Local,
    Decision,
    Cheap,
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyOwner {
    Person,
    Author,
    /// The operator of the hosted service (Cloud or monitoring).
    Operator,
    Nobody,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct TaskRow {
    pub task: ModelTask,
    pub tier: Tier,
    pub key_owner: KeyOwner,
    /// Named content fields, including data interpolated into instructions.
    /// Dotted names describe nested records, irrespective of array length.
    /// Provider protocol settings and fixed rubrics carry no profile content.
    pub fields: &'static [&'static str],
}

macro_rules! tasks {
    ($($task:ident: $tier:ident, $owner:ident, $fields:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
        #[serde(rename_all = "snake_case")]
        pub enum ModelTask { $($task),* }

        impl ModelTask {
            pub const ALL: &'static [Self] = &[$(Self::$task),*];

            pub const fn row(self) -> TaskRow {
                match self {
                    $(Self::$task => TaskRow {
                        task: self, tier: Tier::$tier, key_owner: KeyOwner::$owner, fields: $fields,
                    }),*
                }
            }
        }
    };
}

const LEARNING: &[&str] = &[
    "passages",
    "skills.skill_id",
    "skills.name",
    "skills.description",
    "skills.bloom_level",
    "skills.aliases",
    "task",
];
const LESSON: &[&str] = &["lesson_title", "lesson_text"];

tasks! {
    // The pack is provisioned independently of the rollout of semantic results.
    SemanticSearch: Embedding, Nobody, &[];
    Chat: Cheap, Person, &["mode", "subject_catalog", "source.id", "source.kind", "source.title", "source.text",
        "memory.kind", "memory.content", "history.role", "history.content", "user_text"];
    LessonTutor: Cheap, Person, &["guidance", "initial_prompt", "lesson_title", "published_lesson",
        "conversation.role", "conversation.text", "learner_question"];
    ThreadTitle: Cheap, Person, &["question", "answer"];
    StudioRun: Strong, Author, &["role", "role_instructions", "workflow_instructions",
        "course_instructions", "step_instructions", "run_instructions", "element_title",
        "element_type", "current_draft", "audience", "prerequisites", "learning_outcome",
        "sources.id", "sources.title", "sources.text", "sources.selected",
        "learner_feedback.id", "learner_feedback.course_id", "learner_feedback.element_id",
        "learner_feedback.element_title", "learner_feedback.rating", "learner_feedback.comment",
        "learner_feedback.created_at", "previous_outputs.role", "previous_outputs.output"];
    // The role names the connection. Its credential is held by the profile running the attempt.
    GeneratedProbe: Strong, Person, &["skill.name", "skill.description", "learner_answer"];
    ProbeConfirmation: Strong, Person, &["prompt", "options"];
    ReviewLearningGoal: Decision, Person, LEARNING;
    ReviewJobDescription: Decision, Person, LEARNING;
    ReviewDocumentClaim: Decision, Person, LEARNING;
    ReviewStudioContent: Decision, Author, &["draft", "sources", "outcome", "prerequisites"];
    RankSearchResults: Decision, Person, &["query", "title", "description"];
    ReviewTutorAnswer: Decision, Person, &["lesson", "messages.role", "messages.text", "messages.created_at"];
    DraftSummary: Cheap, Author, LESSON;
    DraftQuiz: Cheap, Author, LESSON;
    DraftFlashcards: Cheap, Author, LESSON;
    DraftHintLadder: Cheap, Author, &["question", "options", "correct_options"];
    DraftImageDescription: Cheap, Author, &["image", "nearby_text"];
    PlanAssessment: Strong, Author, &["lesson_title", "lesson_text", "activities.activity", "activities.name",
        "activities.evidence", "activities.use_when", "activities.avoid_when"];
    // `previous_draft` and `problem` go only with the one retry after the plugin's check.
    WriteActivity: Strong, Author, &["lesson_title", "lesson_text", "goal", "activity.name", "activity.evidence",
        "activity.rules", "activity.example", "previous_draft", "problem"];
    // `scene` is what the author asks one scene to show. `previous_draft` and
    // `problem` go only with the one retry after the reply did not fit.
    DraftVideoScenes: Strong, Author, &["lesson_title", "lesson_text", "scene", "previous_draft", "problem"];
    CloudReadJobDescription: Strong, Operator, &["job_description", "taxonomy.skill_id", "taxonomy.name", "taxonomy.gloss"];
    CloudReviewJobDescription: Decision, Operator, LEARNING;
    RelayIncidentReview: Decision, Operator, &["scrape_status.error", "scrape_status.last_success_unix",
        "counter", "delta", "from", "to", "counter_reset"];
}

/// A provider payload bound to its disclosure row. Only the inner payload
/// crosses the wire; the task stays with the caller for authorization.
#[derive(Debug, Clone)]
pub struct TaskRequest<T> {
    pub task: ModelTask,
    pub payload: T,
}

impl ModelTask {
    pub fn request<T>(self, payload: T) -> TaskRequest<T> {
        TaskRequest {
            task: self,
            payload,
        }
    }
}

impl<T> std::ops::Deref for TaskRequest<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.payload
    }
}
