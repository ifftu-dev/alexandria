// SPDX-License-Identifier: AGPL-3.0-or-later
//! Guardian approval, on both sides of a guardian link: one queue for every
//! kind of request a supervised profile makes (a remote model connection, a
//! record destination, an organisation grant, an application), what travels over the sealed
//! link, and what each side sees. Mirrors the `Guardian*` approval types in
//! `src/types/index.ts`; `crate::guardian_approval` owns every read and
//! write of them.
//!
//! The wire structs ([`ApprovalRequest`], [`ApprovalUpdate`],
//! [`ApprovalAnswer`] and the [`ApprovalPayload`] they carry) are sealed as
//! they are into the guardian link's messages, so their field names are the
//! peer-to-peer format.

use serde::{Deserialize, Serialize};

use crate::domain::application::EmployerAnswer;
use crate::vocabulary::vocabulary;

vocabulary! {
    /// What a request asks the guardian to allow. Stored as written here.
    GuardianRequestKind {
        /// Sending chat messages to a remote model at one endpoint.
        AiConnection => "ai_connection",
        /// Sending learning records to a store the ward named.
        RecordDestination => "record_destination",
        /// An organisation grant: skills, learning records or both.
        OrgGrant => "org_grant",
        /// Sending one application, with the content the request carries.
        Application => "application",
    }
}

vocabulary! {
    /// Where a request stands. Stored as written here on both sides.
    GuardianRequestStatus {
        /// Nobody has answered yet.
        Pending => "pending",
        /// Allowed (by this guardian, or on the guardian side by another
        /// when `by_other` is set).
        Approved => "approved",
        /// Not allowed. Final: the ward asks again with a new request.
        Declined => "declined",
        /// The ward took the request back before anyone answered.
        Cancelled => "cancelled",
        /// A guardian withdrew what was allowed. It ends as if the ward had
        /// removed or revoked it.
        Withdrawn => "withdrawn",
        /// It lapsed (a grant's access request expired) before it was
        /// allowed.
        Expired => "expired",
    }
}

vocabulary! {
    /// A guardian's answer to a request.
    GuardianAnswer {
        Allow => "allow",
        Decline => "decline",
        /// Ends an allowed request.
        Withdraw => "withdraw",
    }
}

/// A record destination as its guardian sees it. Never the key or secret
/// the store issued, and never a record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DestinationAsk {
    /// The store's xAPI address.
    pub endpoint: String,
    /// `device`, `private_network` or `remote`.
    pub location: String,
    pub course_titles: Vec<String>,
    pub include_interactions: bool,
    /// `pairwise` or `real_did`.
    pub identifier: String,
    /// The account name the records will carry.
    pub actor_name: String,
}

/// A skill an organisation grant would share.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrantSkillAsk {
    pub name: String,
    pub bloom_level: String,
}

/// The learning records part of an organisation grant.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrantRecordsAsk {
    pub course_titles: Vec<String>,
    pub include_interactions: bool,
    /// `pairwise`, `real_did` or `proposed`.
    pub identifier: String,
    /// The proposed account's home page, when `identifier` is `proposed`.
    pub proposed_home_page: Option<String>,
}

/// An organisation grant as the guardian sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrantAsk {
    pub organisation: String,
    /// The domain the organisation proved it owns.
    pub domain: String,
    pub purpose: String,
    pub skills: Vec<GrantSkillAsk>,
    /// Kept up to date whenever these skills change.
    pub keep_in_sync: bool,
    pub records: Option<GrantRecordsAsk>,
}

/// A credential an application shares, with the verdict of the service it
/// goes to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplicationCredentialAsk {
    pub credential_id: String,
    /// The skill it is about, else its type.
    pub name: String,
    pub issuer: String,
    /// `accepted` or `pending`.
    pub decision: Option<String>,
}

/// An application as the guardian sees it: the opening, and what the
/// employer will receive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplicationAsk {
    pub title: String,
    pub organisation: String,
    pub domain: Option<String>,
    /// `unverified`, `domain_verified` or `entity_verified`.
    pub verification_level: Option<String>,
    pub pay_range: String,
    /// `equity_only` or `cofounder` for an opening without pay.
    pub pay_basis: Option<String>,
    pub opening_version: Option<String>,
    pub display_name: String,
    pub email: String,
    pub summary: String,
    pub answers: Vec<EmployerAnswer>,
    pub credentials: Vec<ApplicationCredentialAsk>,
    /// Days the employer can read the credentials.
    pub share_days: i64,
    /// Digest of everything that will be sent, and where to.
    pub content_digest: String,
}

/// What the guardian is asked to allow, per kind.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalPayload {
    AiConnection {
        connection_name: String,
        endpoint: String,
        model: String,
    },
    RecordDestination(DestinationAsk),
    OrgGrant(GrantAsk),
    Application(ApplicationAsk),
}

impl ApprovalPayload {
    pub fn kind(&self) -> GuardianRequestKind {
        match self {
            Self::AiConnection { .. } => GuardianRequestKind::AiConnection,
            Self::RecordDestination(_) => GuardianRequestKind::RecordDestination,
            Self::OrgGrant(_) => GuardianRequestKind::OrgGrant,
            Self::Application(_) => GuardianRequestKind::Application,
        }
    }
}

/// Ward → guardian: a request, as the guardian sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub request_id: String,
    /// What an answer is bound to: a model connection's endpoint, else a
    /// digest of the exact payload.
    pub binding: String,
    pub requested_at: String,
    /// When the request lapses (a grant's access request), RFC 3339.
    pub expires_at: Option<String>,
    pub payload: ApprovalPayload,
}

/// Ward → guardian: a request settled other than by this guardian's own
/// answer arriving, or settled differently from it: cancelled by the ward,
/// answered or withdrawn by another guardian, expired.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalUpdate {
    pub request_id: String,
    pub status: GuardianRequestStatus,
    /// The answer or withdrawal came from the guardian this update goes to.
    pub by_you: bool,
    /// Who answered or withdrew, as the ward knows them, when another
    /// guardian did.
    pub by_name: Option<String>,
}

/// Guardian → ward: an answer, bound to what the guardian saw.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalAnswer {
    pub request_id: String,
    pub binding: String,
    pub answer: GuardianAnswer,
}

/// A request, as the ward sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WardApproval {
    pub id: String,
    pub kind: GuardianRequestKind,
    /// What it is about on this device: the connection, the pending
    /// destination, the organisation's access request or the application.
    pub subject: String,
    pub payload: ApprovalPayload,
    pub status: GuardianRequestStatus,
    pub requested_at: String,
    pub expires_at: Option<String>,
    pub decided_at: Option<String>,
    /// The guardian who answered or withdrew it.
    pub decided_by_name: Option<String>,
    /// A kind's note on how it ended, such as `allowed_after_expiry`.
    pub note: Option<String>,
    /// The ward dismissed the notice of its outcome.
    pub dismissed: bool,
}

/// A ward's request, as a guardian sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GuardianWardRequest {
    pub id: String,
    pub link_id: String,
    pub ward_name: Option<String>,
    pub kind: GuardianRequestKind,
    pub payload: ApprovalPayload,
    pub status: GuardianRequestStatus,
    /// Another guardian answered or withdrew it.
    pub by_other: bool,
    /// That guardian, as the ward knows them.
    pub by_name: Option<String>,
    pub requested_at: String,
    pub expires_at: Option<String>,
    pub received_at: String,
    pub decided_at: Option<String>,
    /// This guardian's latest answer reached the ward.
    pub delivered: bool,
}

/// A model connection's latest request, as chat reads it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuardianApproval {
    pub id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub endpoint: String,
    pub model: String,
    pub status: GuardianRequestStatus,
    pub requested_at: String,
    pub decided_at: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vocabularies_cross_the_bridge_as_their_stored_strings() {
        for status in GuardianRequestStatus::ALL {
            let text = serde_json::to_value(status).unwrap();
            assert_eq!(
                GuardianRequestStatus::parse(text.as_str().unwrap()),
                Some(*status)
            );
        }
        assert!(serde_json::from_value::<GuardianRequestStatus>("answered".into()).is_err());
        assert_eq!(GuardianRequestKind::OrgGrant.as_str(), "org_grant");
        assert_eq!(GuardianAnswer::Withdraw.as_str(), "withdraw");
    }

    #[test]
    fn a_request_keeps_the_peer_to_peer_field_names() {
        let request = ApprovalRequest {
            request_id: "req".into(),
            binding: "https://api.openai.com/v1".into(),
            requested_at: "2026-12-04T10:00:00Z".into(),
            expires_at: None,
            payload: ApprovalPayload::AiConnection {
                connection_name: "Work OpenAI".into(),
                endpoint: "https://api.openai.com/v1".into(),
                model: "gpt-5.1-mini".into(),
            },
        };
        let wire = serde_json::json!({
            "request_id": "req",
            "binding": "https://api.openai.com/v1",
            "requested_at": "2026-12-04T10:00:00Z",
            "expires_at": null,
            "payload": {
                "kind": "ai_connection",
                "connection_name": "Work OpenAI",
                "endpoint": "https://api.openai.com/v1",
                "model": "gpt-5.1-mini",
            },
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<ApprovalRequest>(wire).unwrap(),
            request
        );
    }

    #[test]
    fn an_answer_keeps_the_peer_to_peer_field_names() {
        let answer = ApprovalAnswer {
            request_id: "req".into(),
            binding: "abc".into(),
            answer: GuardianAnswer::Allow,
        };
        let wire = serde_json::json!({ "request_id": "req", "binding": "abc", "answer": "allow" });
        assert_eq!(serde_json::to_value(&answer).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<ApprovalAnswer>(wire).unwrap(),
            answer
        );
    }
}
