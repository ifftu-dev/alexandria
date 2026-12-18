//! How long a course or tutorial takes, and how far through it a learner is,
//! measured in time rather than in lessons.
//!
//! An element's length is its recorded `duration_seconds` when it has one
//! (videos, audio, authored lengths). Otherwise it is estimated:
//!
//! - text with an inline body: reading time at [`READING_WORDS_PER_MINUTE`]
//!   for space-separated words plus [`READING_CJK_CHARS_PER_MINUTE`] for
//!   Chinese, Japanese and Korean characters, rounded up to a whole minute;
//! - quizzes and assessments with inline questions: [`SECONDS_PER_QUESTION`]
//!   per objective question and [`SECONDS_PER_OPEN_QUESTION`] per essay or
//!   short-answer question;
//! - anything else, or a body held only by CID: a fixed allowance per element
//!   type ([`default_minutes`]), the same table the study planner uses.
//!
//! Every estimate is at least [`MIN_ESTIMATE_SECONDS`], so every lesson adds
//! to the total. Progress is the time of the completed elements over the
//! total time.

use serde::{Deserialize, Serialize};

/// Reading speed for estimated text lessons, in words per minute.
pub const READING_WORDS_PER_MINUTE: u64 = 200;
/// Reading speed for Chinese, Japanese and Korean text, in characters per
/// minute.
pub const READING_CJK_CHARS_PER_MINUTE: u64 = 300;
/// Allowance for one objective (choice, true/false, matching) question.
pub const SECONDS_PER_QUESTION: i64 = 60;
/// Allowance for one essay or short-answer question.
pub const SECONDS_PER_OPEN_QUESTION: i64 = 300;
/// The shortest length any estimated element is given.
pub const MIN_ESTIMATE_SECONDS: i64 = 60;

/// Length and progress of one course or tutorial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseTiming {
    pub course_id: String,
    /// Sum of every element's recorded or estimated length. Zero for a
    /// course with no elements.
    pub total_seconds: i64,
    pub element_count: i64,
    /// True when at least one element's length is an estimate.
    pub estimated: bool,
    /// The learner's most recently active enrolment in this course, if any.
    pub progress: Option<CourseTimingProgress>,
}

/// How far through a course the learner is, by time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseTimingProgress {
    pub enrollment_id: String,
    /// The enrolment has any recorded activity: a lesson opened, an element
    /// in progress or completed, or the course finished.
    pub started: bool,
    pub completed: bool,
    pub completed_seconds: i64,
    pub remaining_seconds: i64,
    /// Whole percent of the total time completed. `None` when the course
    /// has no elements and is not finished, so no share can be computed.
    pub percent: Option<i64>,
    /// The lesson Resume opens (the same order as `resume_lesson`).
    pub next_element_id: Option<String>,
    pub next_element_title: Option<String>,
    pub next_element_seconds: Option<i64>,
}

/// The parts of an element its length depends on.
#[derive(Debug, Clone, Copy)]
pub struct ElementLengthInput<'a> {
    pub element_type: &'a str,
    pub duration_seconds: Option<i64>,
    pub content_inline: Option<&'a str>,
}

/// An element's length in seconds, and whether it was estimated.
pub fn element_seconds(input: ElementLengthInput<'_>) -> (i64, bool) {
    if let Some(recorded) = input.duration_seconds.filter(|s| *s > 0) {
        return (recorded, false);
    }
    let body = input
        .content_inline
        .map(str::trim)
        .filter(|b| !b.is_empty());
    let estimate = match (input.element_type, body) {
        ("text", Some(body)) => reading_seconds(body),
        (kind, Some(body)) if is_question_type(kind) => {
            question_seconds(body).unwrap_or_else(|| default_minutes(kind) * 60)
        }
        (kind, _) => default_minutes(kind) * 60,
    };
    (estimate.max(MIN_ESTIMATE_SECONDS), true)
}

/// Fixed allowance, in minutes, for an element whose length cannot be read
/// from its data. Mirrors the study planner's table
/// (`src/composables/useLearningInsights.ts`).
pub fn default_minutes(element_type: &str) -> i64 {
    match element_type {
        "text" => 8,
        "video" => 12,
        "pdf" => 10,
        "quiz" | "objective_single_mcq" | "objective_multi_mcq" | "subjective_mcq" => 10,
        "assessment" | "essay" => 15,
        "interactive" => 12,
        "package" => 15,
        "downloadable" => 5,
        "plugin" => 10,
        _ => 8,
    }
}

fn is_question_type(element_type: &str) -> bool {
    matches!(
        element_type,
        "quiz"
            | "assessment"
            | "essay"
            | "objective_single_mcq"
            | "objective_multi_mcq"
            | "subjective_mcq"
    )
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // Hiragana, Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xAC00..=0xD7AF // Hangul syllables
        | 0xF900..=0xFAFF) // CJK Compatibility Ideographs
}

/// Reading time for a text body, rounded up to a whole minute.
pub fn reading_seconds(body: &str) -> i64 {
    let cjk = body.chars().filter(|c| is_cjk(*c)).count() as u64;
    let words = body
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphanumeric() && !is_cjk(c)))
        .count() as u64;
    // Seconds, rounded up, then up to the next whole minute.
    let seconds = (words * 60).div_ceil(READING_WORDS_PER_MINUTE)
        + (cjk * 60).div_ceil(READING_CJK_CHARS_PER_MINUTE);
    let minutes = seconds.div_ceil(60).max(1);
    i64::try_from(minutes * 60).unwrap_or(i64::MAX)
}

/// Answer time for an inline quiz body (`{"questions": [...]}` or a bare
/// array). `None` when the body holds no questions this can count.
pub fn question_seconds(body: &str) -> Option<i64> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let questions = match &value {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(map) => map.get("questions")?.as_array()?,
        _ => return None,
    };
    if questions.is_empty() {
        return None;
    }
    Some(
        questions
            .iter()
            .map(|q| {
                let kind = q
                    .get("type")
                    .or_else(|| q.get("kind"))
                    .and_then(|k| k.as_str())
                    .unwrap_or("");
                if matches!(kind, "essay" | "short_answer" | "open" | "free_text") {
                    SECONDS_PER_OPEN_QUESTION
                } else {
                    SECONDS_PER_QUESTION
                }
            })
            .sum(),
    )
}

/// Whole percent of `total` that `completed` covers, by time. Never shows
/// 100 before every element is done, nor 0 once any time is done.
pub fn percent_by_time(completed: i64, total: i64, course_completed: bool) -> Option<i64> {
    if course_completed {
        return Some(100);
    }
    if total <= 0 {
        return None;
    }
    if completed >= total {
        return Some(100);
    }
    let raw = completed.max(0) * 100 / total;
    Some(if completed > 0 { raw.clamp(1, 99) } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(
        element_type: &'a str,
        duration_seconds: Option<i64>,
        content_inline: Option<&'a str>,
    ) -> ElementLengthInput<'a> {
        ElementLengthInput {
            element_type,
            duration_seconds,
            content_inline,
        }
    }

    #[test]
    fn recorded_length_wins_over_any_estimate() {
        assert_eq!(
            element_seconds(input("video", Some(492), None)),
            (492, false)
        );
        assert_eq!(
            element_seconds(input("text", Some(90), Some("one two three"))),
            (90, false)
        );
    }

    #[test]
    fn zero_or_negative_recorded_length_is_treated_as_missing() {
        assert_eq!(
            element_seconds(input("video", Some(0), None)),
            (12 * 60, true)
        );
        assert_eq!(
            element_seconds(input("video", Some(-5), None)),
            (12 * 60, true)
        );
    }

    #[test]
    fn text_reads_at_two_hundred_words_a_minute_rounded_up() {
        let words = vec!["word"; 1000].join(" ");
        // 1000 words / 200 wpm = 5 minutes exactly.
        assert_eq!(
            element_seconds(input("text", None, Some(&words))),
            (300, true)
        );
        let words = vec!["word"; 1001].join(" ");
        assert_eq!(element_seconds(input("text", None, Some(&words))).0, 360);
    }

    #[test]
    fn short_text_still_takes_a_minute_and_markdown_symbols_are_not_words() {
        assert_eq!(reading_seconds("# Title\n\n- a"), 60);
        assert_eq!(reading_seconds("## --- ***"), 60);
    }

    #[test]
    fn cjk_text_reads_by_character() {
        let body: String = std::iter::repeat_n('学', 600).collect();
        // 600 characters / 300 per minute = 2 minutes.
        assert_eq!(reading_seconds(&body), 120);
    }

    #[test]
    fn quizzes_get_a_minute_per_question_and_five_per_essay() {
        let quiz = r#"{"questions":[{"question":"a"},{"question":"b"},{"type":"essay"}]}"#;
        assert_eq!(
            element_seconds(input("quiz", None, Some(quiz))),
            (60 + 60 + 300, true)
        );
        let bare = r#"[{"q":1},{"q":2}]"#;
        assert_eq!(
            element_seconds(input("objective_multi_mcq", None, Some(bare))).0,
            120
        );
    }

    #[test]
    fn unreadable_quiz_bodies_fall_back_to_the_type_allowance() {
        assert_eq!(
            element_seconds(input("quiz", None, Some("not json"))).0,
            600
        );
        assert_eq!(
            element_seconds(input("quiz", None, Some(r#"{"questions":[]}"#))).0,
            600
        );
        assert_eq!(element_seconds(input("assessment", None, None)).0, 900);
    }

    #[test]
    fn every_type_has_an_allowance_and_unknown_types_get_eight_minutes() {
        assert_eq!(element_seconds(input("pdf", None, None)).0, 600);
        assert_eq!(element_seconds(input("plugin", None, Some("{}"))).0, 600);
        assert_eq!(element_seconds(input("downloadable", None, None)).0, 300);
        assert_eq!(element_seconds(input("something_new", None, None)).0, 480);
        // Text held only by CID cannot be counted here.
        assert_eq!(element_seconds(input("text", None, None)).0, 480);
    }

    #[test]
    fn percent_is_by_time_and_honest_at_the_edges() {
        assert_eq!(percent_by_time(0, 3600, false), Some(0));
        assert_eq!(percent_by_time(1512, 3600, false), Some(42));
        // A sliver of progress shows as 1, not 0.
        assert_eq!(percent_by_time(1, 3600, false), Some(1));
        // Nearly done is 99 until the last element is done.
        assert_eq!(percent_by_time(3599, 3600, false), Some(99));
        assert_eq!(percent_by_time(3600, 3600, false), Some(100));
        // A finished course is 100 whatever its lessons say.
        assert_eq!(percent_by_time(0, 3600, true), Some(100));
        assert_eq!(percent_by_time(0, 0, true), Some(100));
        // No lessons and not finished: nothing to compute.
        assert_eq!(percent_by_time(0, 0, false), None);
    }
}
