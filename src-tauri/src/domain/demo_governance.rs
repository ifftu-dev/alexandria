//! Wire shapes for the demo council. Mirrors the `DemoGovernance*` interfaces
//! in `src/types/index.ts`. See `crate::demo_governance`.

use serde::{Deserialize, Serialize};

/// Everything the governance screens show, read in one call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoGovernanceView {
    /// False off test networks: the screens then show nothing to vote on.
    pub active: bool,
    /// The network the demo runs on, read from the network profile.
    pub network_id: String,
    /// Whether this device's user holds a council seat.
    pub member: bool,
    pub seats: u32,
    pub needed: u32,
    pub discussion_hours: u32,
    pub voting_hours: u32,
    pub people: Vec<DemoPerson>,
    pub proposals: Vec<DemoProposal>,
    pub now: i64,
}

/// A display-only demo person, or this device's user (`is_you`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoPerson {
    pub id: String,
    pub display_name: Option<String>,
    pub username: Option<String>,
    pub is_you: bool,
    /// Council seat 1–5; seat 1 chairs. `None` for people off the council.
    pub seat: Option<u32>,
    pub joined_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoProposal {
    pub id: String,
    /// `taxonomy` or `pass_mark`.
    pub kind: String,
    /// `discussion`, `voting`, `passed` or `rejected`.
    pub status: String,
    pub change: DemoChange,
    pub summary: String,
    pub proposer_id: String,
    pub created_at: i64,
    pub voting_opens_at: i64,
    pub voting_closes_at: i64,
    /// One row per current council seat, in seat order.
    pub votes: Vec<DemoVote>,
    pub tally: DemoTally,
    pub comments: Vec<DemoComment>,
}

/// What a proposal would change. Names are snapshots taken when it was made;
/// nothing here points the real taxonomy or question banks at anything.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DemoChange {
    /// Taxonomy: `skill` or `subject`.
    #[serde(default)]
    pub adds: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub field_icon: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub prerequisite: Option<String>,
    /// Pass mark: the question bank's label and skill.
    #[serde(default)]
    pub assessment: Option<String>,
    #[serde(default)]
    pub skill: Option<String>,
    #[serde(default)]
    pub from_percent: Option<u32>,
    #[serde(default)]
    pub to_percent: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoVote {
    pub person_id: String,
    /// `for`, `against`, `abstain`, or `None` while still to vote.
    pub ballot: Option<String>,
    pub cast_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DemoTally {
    pub yes: u32,
    pub no: u32,
    pub abstain: u32,
    pub pending: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoComment {
    pub id: String,
    pub parent_id: Option<String>,
    pub author_id: String,
    pub body: String,
    pub created_at: i64,
}

/// A new proposal as the form sends it. The store resolves ids to names and
/// reads the current pass mark itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoProposalDraft {
    pub kind: String,
    pub summary: String,
    #[serde(default)]
    pub adds: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub field_id: Option<String>,
    #[serde(default)]
    pub subject_id: Option<String>,
    #[serde(default)]
    pub prerequisite_id: Option<String>,
    #[serde(default)]
    pub bank_id: Option<String>,
    #[serde(default)]
    pub to_percent: Option<u32>,
}

/// An assessment a pass-mark proposal can target, with this device's recent
/// scores so the form can say how many attempts a new mark would pass.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoAssessmentOption {
    pub bank_id: String,
    pub label: String,
    pub skill_name: Option<String>,
    pub field_icon: Option<String>,
    pub pass_percent: u32,
    /// Scores in [0, 1] of attempts graded in the last 30 days.
    pub recent_scores: Vec<f64>,
}
