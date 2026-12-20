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
            Self::Submitted => "submitted",
            Self::WithdrawPending => "withdraw_pending",
            Self::Withdrawn => "withdrawn",
            Self::Closed => "closed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "draft" => Self::Draft,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
