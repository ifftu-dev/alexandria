//! An application to a Cloud listing, made and held on this device, and the
//! credentials it shares.
//!
//! Mirrors `Application`, `ApplicationShare` and their parts in
//! `src/types/index.ts`. Built by [`crate::applications`]; the frontend only
//! renders it. The application's token is not part of any of these.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationState {
    Draft,
    /// A guardian was asked to allow sending it. Nothing is submitted.
    AwaitingGuardian,
    Submitted,
    /// Withdrawal sent; Cloud has not acknowledged it yet.
    WithdrawPending,
    Withdrawn,
    /// The listing closed on a draft, or the employer closed the application.
    Closed,
}

impl ApplicationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::AwaitingGuardian => "awaiting_guardian",
            Self::Submitted => "submitted",
            Self::WithdrawPending => "withdraw_pending",
            Self::Withdrawn => "withdrawn",
            Self::Closed => "closed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "draft" => Self::Draft,
            "awaiting_guardian" => Self::AwaitingGuardian,
            "submitted" => Self::Submitted,
            "withdraw_pending" => Self::WithdrawPending,
            "withdrawn" => Self::Withdrawn,
            "closed" => Self::Closed,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharePhase {
    /// Held by Cloud for the draft; invisible to the employer.
    Staged,
    /// Readable by the employer until it expires.
    Shared,
    /// Stop sent; Cloud has not acknowledged it yet.
    RevokePending,
    Revoked,
}

impl SharePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Shared => "shared",
            Self::RevokePending => "revoke_pending",
            Self::Revoked => "revoked",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "staged" => Self::Staged,
            "shared" => Self::Shared,
            "revoke_pending" => Self::RevokePending,
            "revoked" => Self::Revoked,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Application {
    pub id: String,
    pub opportunity_id: Option<String>,
    pub cloud_origin: String,
    pub org_id: String,
    pub listing_id: String,
    pub version_id: Option<String>,
    pub organisation: String,
    pub title: String,
    pub state: ApplicationState,
    /// Cloud's public stage key (`submitted`, `review`, `interview`, …).
    pub public_stage: Option<String>,
    /// Cloud's label for it, as the employer wrote it.
    pub public_stage_label: Option<String>,
    pub receipt_id: Option<String>,
    pub share_days: i64,
    pub created_at: String,
    pub submitted_at: Option<String>,
    pub withdraw_requested_at: Option<String>,
    pub withdrawn_at: Option<String>,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApplicationShare {
    pub id: String,
    pub application_id: String,
    pub credential_id: String,
    pub phase: SharePhase,
    /// The verdict Cloud's own check gave: `accepted`, `pending`, `rejected`.
    pub decision: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

/// The listing's form, as Cloud stores it (`Form` on the Cloud side).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationForm {
    pub display_name: String,
    pub email: String,
    pub summary: String,
    pub answers: BTreeMap<String, String>,
    pub referral_confirmed: bool,
}

/// One question the listing asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingQuestion {
    pub id: String,
    pub label: String,
    /// `text` or `yesNo`.
    pub kind: String,
    pub required: bool,
    pub when: Option<QuestionCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionCondition {
    pub id: String,
    pub equals: String,
}

/// An application with what its screens show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApplicationDetail {
    pub application: Application,
    pub shares: Vec<ApplicationShare>,
    pub form: ApplicationForm,
    pub questions: Vec<ListingQuestion>,
    /// The events Cloud's timeline last listed, newest first.
    pub events: Vec<ApplicationEvent>,
    /// The stages the pinned listing plans, in order.
    pub stages: Vec<PlannedStage>,
    /// Stages, notices, interview and feedback events, newest first.
    pub messages: Vec<HiringMessage>,
    /// The feedback duty and, once sent, the feedback. `None` until the
    /// application is submitted and read once.
    pub feedback: Option<InterviewFeedback>,
    pub rounds: Vec<InterviewRound>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStage {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationEvent {
    pub label: String,
    pub detail: Option<String>,
    pub at: String,
}

/// Cloud's preview of one credential before it is staged.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SharePreview {
    pub credential_id: String,
    pub decision: String,
    /// Whether Cloud will take it: `accepted` or `pending`.
    pub acceptable: bool,
    /// The parts of the credential Cloud reads for the reviewer.
    pub fields: Vec<String>,
}

/// One answer as the reviewer receives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmployerAnswer {
    pub label: String,
    pub answer: String,
}

/// Exactly what the employer's reviewer receives on submission.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmployerViewPreview {
    pub display_name: String,
    pub email: String,
    pub summary: String,
    pub answers: Vec<EmployerAnswer>,
    pub shares: Vec<ApplicationShare>,
    pub share_days: i64,
    pub blind_by_default: bool,
}

/// What one message on an application's page is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiringMessageKind {
    /// The learner's own step, as Cloud recorded it (started, submitted,
    /// corrected, withdrawn). Shown on the page; no inbox row.
    Milestone,
    /// The employer moved the application to another public stage.
    StageChanged,
    /// The employer published a change notice on the listing.
    Notice,
    /// The employer offered interview times.
    InterviewOffered,
    /// Written feedback arrived.
    FeedbackSent,
    /// The feedback deadline passed without feedback.
    FeedbackOverdue,
    /// The employer closed the application.
    Closed,
    /// This device reported that the employer did not join an interview.
    NoShowReported,
}

impl HiringMessageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Milestone => "milestone",
            Self::StageChanged => "stage_changed",
            Self::Notice => "notice",
            Self::InterviewOffered => "interview_offered",
            Self::FeedbackSent => "feedback_sent",
            Self::FeedbackOverdue => "feedback_overdue",
            Self::Closed => "closed",
            Self::NoShowReported => "no_show_reported",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "milestone" => Self::Milestone,
            "stage_changed" => Self::StageChanged,
            "notice" => Self::Notice,
            "interview_offered" => Self::InterviewOffered,
            "feedback_sent" => Self::FeedbackSent,
            "feedback_overdue" => Self::FeedbackOverdue,
            "closed" => Self::Closed,
            "no_show_reported" => Self::NoShowReported,
            _ => return None,
        })
    }
}

/// One message on an application's page, kept on this device after its
/// inbox row is cleared. `title` and `body` are as the employer or Cloud
/// wrote them; `code` names a known stage or step so the page can word it in
/// the learner's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HiringMessage {
    pub id: String,
    pub application_id: String,
    pub kind: HiringMessageKind,
    pub code: Option<String>,
    pub title: String,
    pub body: String,
    /// When it happened, as Cloud states it.
    pub at: String,
    /// When this device first saw it.
    pub received_at: String,
    pub read_at: Option<String>,
}

/// How a criterion was shown in the interview, derived from the level the
/// panel saw and the level the opening asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionResult {
    Met,
    Partly,
    NotShown,
}

impl CriterionResult {
    /// `met` at or above the asked level (or at any level when none was
    /// asked), `partly` below it, `not_shown` without a level. Cloud's rule.
    pub fn derive(shown: Option<u8>, asked: Option<u8>) -> Self {
        match (shown, asked) {
            (None, _) => Self::NotShown,
            (Some(shown), Some(asked)) if shown < asked => Self::Partly,
            (Some(_), _) => Self::Met,
        }
    }
}

/// One criterion of sent feedback. Levels are Bloom ranks, 0 Remember to
/// 5 Create.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackCriterion {
    pub skill_id: String,
    pub asked_level: Option<u8>,
    /// `None` when the panel did not see the skill.
    pub shown_level: Option<u8>,
    pub result: CriterionResult,
    /// One sentence, shown as the employer wrote it.
    pub evidence: String,
}

/// Where the employer's feedback duty stands for this application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackState {
    /// No interview took place yet: only status and closure notices are owed.
    NotOwed,
    Due,
    Overdue,
    Sent,
}

/// Whether the sent feedback is a record the organisation signed, as this
/// device checked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureState {
    /// Nothing signed: no feedback yet, or the organisation could not sign.
    None,
    /// A signature arrived and this device has not been able to check it.
    Unchecked,
    /// The signature checks out against the keys the organisation's domain
    /// lists, over exactly the criteria shown.
    Verified,
    /// The signature checks out under a key the domain lists, but not the
    /// DID the listing named for the organisation: signed, signer not
    /// confirmed.
    Unconfirmed,
    /// The signature does not check out.
    Failed,
}

impl SignatureState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unchecked => "unchecked",
            Self::Verified => "verified",
            Self::Unconfirmed => "unconfirmed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "unchecked" => Self::Unchecked,
            "verified" => Self::Verified,
            "unconfirmed" => Self::Unconfirmed,
            "failed" => Self::Failed,
            _ => Self::None,
        }
    }
}

/// The employer's written feedback after an interview, or where its duty
/// stands before it arrives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterviewFeedback {
    pub application_id: String,
    pub state: FeedbackState,
    /// The deadline, counted in working days from the latest interview;
    /// `None` before an interview took place.
    pub due_at: Option<String>,
    /// The working days the invitation gave.
    pub working_days: u32,
    /// ISO 3166-1 alpha-2 country whose public holidays the count skips;
    /// `None` when only weekends are skipped.
    pub country: Option<String>,
    pub sent_at: Option<String>,
    pub criteria: Vec<FeedbackCriterion>,
    pub signature: SignatureState,
    /// The name the organisation's domain publishes, once verified.
    pub signed_by: Option<String>,
    pub signed_domain: Option<String>,
    /// When the learner made a learning plan from it.
    pub plan_made_at: Option<String>,
}

/// One interview round of an application, as the portal schedule lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterviewRound {
    pub round_id: String,
    pub title: String,
    /// `offered`, `booked`, `completed`, `cancelled`, … as Cloud states it.
    pub status: String,
    /// The booked start, when booked.
    pub starts_at: Option<String>,
    pub duration_minutes: i64,
    /// Where this device's report that the employer did not join stands;
    /// `None` before one is made.
    pub no_show: Option<NoShowState>,
    /// When Cloud recorded that report.
    pub no_show_reported_at: Option<String>,
}

/// A report that the employer did not join a booked interview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoShowState {
    /// Sent, or waiting to be sent; Cloud has not confirmed it yet. Retried
    /// on each discovery pass.
    Pending,
    /// Cloud recorded it.
    Reported,
    /// Cloud answered that this interview already has a no-show recorded.
    AlreadyRecorded,
}

impl NoShowState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Reported => "reported",
            Self::AlreadyRecorded => "already_recorded",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "reported" => Some(Self::Reported),
            "already_recorded" => Some(Self::AlreadyRecorded),
            _ => None,
        }
    }
}

/// What a learning plan proposes for one feedback criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalAction {
    /// Partly or not shown: proposed as a skill to learn.
    Learn,
    /// Met: listed as a strength, proposed as nothing.
    Strength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LearningProposal {
    pub skill_id: String,
    pub result: CriterionResult,
    pub asked_level: Option<u8>,
    pub shown_level: Option<u8>,
    pub action: ProposalAction,
}

/// A learning plan worked out on this device from received feedback. Nothing
/// of it leaves the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LearningPlan {
    pub application_id: String,
    pub opportunity_id: Option<String>,
    pub proposals: Vec<LearningProposal>,
    pub plan_made_at: Option<String>,
}
