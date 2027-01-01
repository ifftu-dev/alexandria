//! Copying reports to a test council. The view types mirror the
//! `CouncilReport*` interfaces in `src/types/index.ts`. See
//! `crate::council::cases`.

use serde::{Deserialize, Serialize};

use super::people::NameSnapshot;

/// What a reviewer finds, and what a ruling says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finding {
    /// Copied without credit.
    Copied,
    /// Needs credit only.
    Credit,
    NotCopied,
}

/// One pair of matching paragraphs, counted from 0 in each lesson.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub lesson_id: String,
    pub paragraph: u32,
    pub source_lesson_id: String,
    pub source_paragraph: u32,
}

/// What starts a case. Its hash is the key everything else in the case is
/// encrypted with, so only one report can belong to a case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub nonce: String,
    pub council_id: String,
    /// Who wrote the reported course.
    pub author: String,
    /// The signed document of the reported course, and of the reporter's own.
    pub course_cid: String,
    pub source_cid: String,
    pub matches: Vec<Match>,
    pub statement: String,
    /// Commits the reporter to their half of the draw that picks reviewers.
    pub draw_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CaseBody {
    Report {
        report: Report,
    },
    /// A course document or a lesson, compressed. Cited by its own hash.
    Evidence {
        data: String,
    },
    Reply {
        text: String,
    },
    /// The author published a new version.
    Fixed {
        course_cid: String,
    },
    Withdraw,
    /// The reporter asks the council to decide.
    Ask {
        /// The author's reply or new version, which the draw depends on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        response_id: Option<String>,
        draw: String,
    },
    StepAside,
    /// A review nobody can read yet: only its hash.
    Commit {
        ask_id: String,
        hash: String,
    },
    /// Opens the review, once the three listed ones are signed.
    Open {
        commits: Vec<String>,
        finding: Finding,
        reason: String,
        salt: String,
    },
    Appeal {
        reason: String,
    },
    Decide {
        overturn: bool,
    },
    /// Whether a new version settles an upheld report.
    Check {
        fix_id: String,
        ok: bool,
    },
    /// Ends the current wait. Short councils only.
    MoveOn,
}

/// One signed statement inside a case. Outsiders see only its ciphertext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseEntry {
    pub case_id: String,
    pub actor: String,
    /// The actor's long-form DID.
    pub actor_document: String,
    #[serde(default, skip_serializing_if = "NameSnapshot::is_empty")]
    pub actor_name: NameSnapshot,
    pub at: i64,
    pub body: CaseBody,
    pub signature: String,
}

/// What this profile's person can do in a case, as the screens send it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CaseAction {
    Reply {
        text: String,
    },
    Fix,
    Withdraw,
    Ask,
    StepAside,
    Review {
        finding: Finding,
        reason: String,
    },
    Appeal {
        reason: String,
    },
    Decide {
        overturn: bool,
    },
    /// Names the version that was on screen.
    Check {
        fix_id: String,
        ok: bool,
    },
    MoveOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseStage {
    Reply,
    Review,
    /// All three reviews are signed; not enough are opened yet.
    Opening,
    Ruled,
    Appeal,
    /// Three different answers, or not enough reviewers.
    NoRuling,
    Withdrawn,
}

/// The actions open to the reader now, in the vocabulary of [`CaseAction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseCan {
    Reply,
    Fix,
    Withdraw,
    Ask,
    StepAside,
    Review,
    Appeal,
    Decide,
    Check,
    MoveOn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseView {
    pub id: String,
    pub stage: CaseStage,
    /// When the current stage ends by itself.
    pub deadline: Option<i64>,
    pub created_at: i64,
    /// Everyone can read a case once the council upheld it.
    pub public: bool,
    pub course: CaseCourse,
    pub source: CaseCourse,
    pub matches: Vec<MatchView>,
    pub statement: String,
    pub reply: Option<String>,
    /// The new version that matters: the accepted one, or else the last.
    pub fix_id: Option<String>,
    /// When it was sent, before or after the ruling.
    pub fixed_at: Option<i64>,
    pub reviews: Vec<ReviewView>,
    /// This reader's own review while it is still sealed.
    pub own_review: Option<OwnReview>,
    pub ruling: Option<RulingView>,
    /// Set with `no_ruling`: reviewers were there but all three disagreed.
    pub split: bool,
    pub appeal: Option<AppealView>,
    /// Until when the author may appeal.
    pub appeal_until: Option<i64>,
    /// Whether a new version was accepted (`true`), refused, or neither.
    pub fix_accepted: Option<bool>,
    /// The reported lessons as they read in the new version.
    pub fixed_lessons: Vec<LessonText>,
    /// Titles of the reported lessons it no longer has.
    pub removed_lessons: Vec<String>,
    pub can: Vec<CaseCan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseCourse {
    pub id: String,
    pub title: String,
    /// The author, as an id in the council's `people`.
    pub author_id: String,
    pub published_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchView {
    pub lesson: String,
    /// Counted from 1, as people do.
    pub paragraph: u32,
    pub text: String,
    pub source_lesson: String,
    pub source_paragraph: u32,
    pub source_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewView {
    pub person_id: String,
    pub signed: bool,
    pub finding: Option<Finding>,
    pub reason: Option<String>,
}

/// Kept on this device until the three reviews open together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnReview {
    pub finding: Finding,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulingView {
    pub finding: Finding,
    /// How many of the three reviewers said so.
    pub agreed: u32,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppealView {
    pub reason: String,
    pub at: i64,
    /// The members who decide. Fewer than two means nobody could hear it.
    pub panel: Vec<AppealVote>,
    /// `None` while they decide.
    pub overturned: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppealVote {
    pub person_id: String,
    pub signed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonText {
    pub id: String,
    pub title: String,
    pub paragraphs: Vec<String>,
}

/// Everything the report form needs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportOptions {
    pub council_id: String,
    pub reply_secs: i64,
    pub author_name: Option<String>,
    pub course: CitableCourse,
    /// The reader's own published courses.
    pub own: Vec<CitableCourse>,
    /// Set after three reports in 90 days were found not copied.
    pub paused_until: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CitableCourse {
    pub id: String,
    /// The version these lessons are from.
    pub cid: String,
    pub title: String,
    pub published_at: i64,
    pub lessons: Vec<LessonText>,
}

/// What a course page says about copying.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CourseCopying {
    pub can_report: bool,
    /// The reader's own open case about this course, as reporter or author.
    pub report: Option<CaseRef>,
    /// A followed council's standing "copied" ruling on this version.
    pub ruling: Option<CourseRuling>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseRef {
    pub council_id: String,
    pub report_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CourseRuling {
    pub council_id: String,
    pub report_id: String,
    pub council: String,
    pub at: i64,
    pub source_id: String,
    pub source_title: String,
    pub source_author: Option<String>,
    /// Whether the reader already learns here, or wrote the course.
    pub blocks_you: bool,
}
