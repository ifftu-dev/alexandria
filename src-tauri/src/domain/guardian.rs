// SPDX-License-Identifier: AGPL-3.0-or-later
//! Per-recipient guardian access, sanitized activity payloads, assessment
//! disclosure locking, pause/resume previews, and selective one-time sharing.
//!
//! Mirrors the `Guardian*` interfaces in `src/types/index.ts` (`snake_case` in both).

use serde::{Deserialize, Serialize};

/// One sanitized learning update computed for a specific linked adult.
/// Never carries raw answers, private notes, private goals, retries,
/// private saved questions, or unselected content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SanitizedActivityItem {
    pub idempotency_key: String,
    /// `enrollment` | `course` | `progress` | `assessment_outcome` | `submission_outcome`
    /// | `classroom` | `share_item` | `learner_response` | `pause_notice` | `resume_notice`
    /// | `help_request`
    pub item_kind: String,
    pub source_entity_id: String,
    pub title: String,
    pub summary: String,
    /// `summary` | `score_only` | `feedback` | `evidence` | `shared_item` | `notice` | `help_request`
    pub evidence_level: String,
    pub data: serde_json::Value,
    pub occurred_at: String,
}

/// The child's sealed per-recipient activity payload carried over `/alexandria/guardian/1.0`.
/// Full-row table snapshots are deliberately absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardianActivityPayload {
    pub resume_from: Option<String>,
    pub child_did: String,
    pub display_name: Option<String>,
    /// The child's self-reported birthdate — carried only inside the
    /// sealed link payload, never published.
    pub birthdate: Option<String>,
    /// Per-recipient sanitized items eligible for this link.
    pub items: Vec<SanitizedActivityItem>,
}

/// Wire payload for an explicit one-time item share (`GuardianRequest::ShareItem`).
/// Routed solely to the selected recipient's link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareItemPayload {
    pub share_id: String,
    pub idempotency_key: String,
    /// `drawing` | `note` | `attempt` | `work_sample` | `activity_response`
    pub item_kind: String,
    pub title: String,
    pub summary: String,
    pub learner_words: Option<String>,
    /// `let_me_try_first` | `work_it_out_with_me` | `just_showing`
    pub help_style: Option<String>,
    pub attachment_cid: Option<String>,
    pub shared_at: String,
}

/// Wire payload notifying a linked adult that ongoing updates were paused or resumed.
/// Never carries the learner's optional private pause reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkAccessNotice {
    pub idempotency_key: String,
    /// `paused` | `resumed`
    pub action: String,
    pub effective_at: String,
    pub notice_text: String,
}

/// Preview shown to the learner before pausing one linked adult.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PauseNoticePreview {
    pub link_id: String,
    pub recipient_name: String,
    pub notice_text: String,
    pub effective_at: String,
    pub already_delivered_count: i64,
    pub pending_discard_count: i64,
    pub reason_stays_private: bool,
}

/// Input entry for locking one linked adult's disclosure scope on an assessment attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessmentDisclosureInput {
    #[serde(default)]
    pub share_breakdown: bool,
    pub link_id: String,
    /// `none` | `outcome_only` | `outcome_and_feedback` | `outcome_and_evidence`
    pub disclosure_scope: String,
    #[serde(default)]
    pub preview_summary: String,
}

/// Pre-attempt disclosure preview shown to the learner for one named linked adult.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessmentDisclosurePreview {
    #[serde(default)]
    pub share_breakdown: bool,
    pub link_id: String,
    pub recipient_name: String,
    pub link_status: String,
    pub disclosure_scope: String,
    pub will_share: bool,
    pub example_summary: String,
    pub locked: bool,
}

/// Locked per-attempt disclosure row stored on the learner's device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessmentDisclosureRecord {
    pub id: String,
    pub attempt_id: String,
    pub link_id: String,
    pub disclosure_scope: String,
    pub is_practice: bool,
    pub preview_summary: String,
    pub locked_at: String,
}

/// Input for previewing or sending an explicit one-time selective share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OneTimeShareInput {
    pub recipient_link_ids: Vec<String>,
    /// `drawing` | `note` | `attempt` | `work_sample` | `activity_response`
    pub item_kind: String,
    pub source_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub learner_words: Option<String>,
    /// `let_me_try_first` | `work_it_out_with_me` | `just_showing`
    pub help_style: Option<String>,
    pub attachment_cid: Option<String>,
}

/// Named recipient summary used in share previews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareRecipientSummary {
    pub link_id: String,
    pub display_name: String,
    pub status: String,
}

/// Preview shown to the learner before sending a one-time selective share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OneTimeSharePreview {
    pub recipients: Vec<ShareRecipientSummary>,
    pub excluded_recipients: Vec<ShareRecipientSummary>,
    pub item_kind: String,
    pub title: String,
    pub summary: String,
    pub learner_words: Option<String>,
    pub help_style: Option<String>,
    pub attachment_cid: Option<String>,
}

/// Ward-side record of a one-time selective share to one adult.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuardianShareRecord {
    pub id: String,
    pub share_group_id: String,
    pub link_id: String,
    pub item_kind: String,
    pub source_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub learner_words: Option<String>,
    pub help_style: Option<String>,
    pub attachment_cid: Option<String>,
    pub delivery_status: String,
    pub created_at: String,
    pub delivered_at: Option<String>,
    pub seen_at: Option<String>,
}

/// Guardian-side sanitized received activity item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuardianActivityItemRecord {
    pub id: String,
    pub link_id: String,
    pub idempotency_key: String,
    pub item_kind: String,
    pub source_entity_id: String,
    pub title: String,
    pub summary: String,
    pub evidence_level: String,
    pub data: serde_json::Value,
    pub occurred_at: String,
    pub received_at: String,
    pub seen_at: Option<String>,
}

/// Ward-side outbound queue record for one recipient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuardianOutboxRecord {
    pub id: String,
    pub link_id: String,
    pub idempotency_key: String,
    pub item_kind: String,
    pub source_entity_id: Option<String>,
    pub status: String,
    pub auth_state: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub delivered_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotebookCover {
    pub cover_preset: String,
    pub cover_image: Option<String>,
    pub cover_story: String,
    pub accent_color: String,
    pub chart_pattern: String,
}

impl Default for NotebookCover {
    fn default() -> Self {
        Self {
            cover_preset: "paper_fox".into(),
            cover_image: None,
            cover_story: String::new(),
            accent_color: "copper".into(),
            chart_pattern: "solid".into(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct NotebookRecommendation {
    pub evidence: GuardianActivityItemRecord,
    pub activity: &'static str,
}

#[derive(Debug, Serialize)]
pub struct GuardianNotebook {
    pub display_name: Option<String>,
    pub cover: NotebookCover,
    pub highlight: Option<GuardianActivityItemRecord>,
    pub last_received_at: Option<String>,
    pub recommendation: Option<NotebookRecommendation>,
}

#[derive(Debug, Serialize)]
pub struct LocalNotebook {
    pub child_key: String,
    pub display_name: String,
    pub cover: NotebookCover,
}

#[derive(Debug, Serialize)]
pub struct SavedRecallQuestion {
    pub id: String,
    pub question_text: String,
    pub answer: Option<String>,
    /// The note it came from.
    pub note_id: Option<String>,
    pub course_id: Option<String>,
    pub element_id: Option<String>,
    /// The lesson or note it is about.
    pub lesson_title: String,
    pub due_at: String,
}

/// A question to keep, about a note or a lesson.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveQuestionRequest {
    pub question: String,
    pub answer: Option<String>,
    pub note_id: Option<String>,
    pub course_id: Option<String>,
    pub element_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecallRating {
    Again,
    GotIt,
    Retire,
}

#[derive(Debug, Serialize)]
pub struct NotebookWork {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    pub score: Option<f64>,
}
