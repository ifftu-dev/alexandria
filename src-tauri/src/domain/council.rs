//! Wire shapes for test councils. The view types mirror the `Council*`
//! interfaces in `src/types/index.ts`. See `crate::council`.

use serde::{Deserialize, Serialize};

use super::council_case::CaseView;
use super::people::NameSnapshot;

/// Five people agreeing on who they are, what they decide and how long they
/// take. Every member signs the same bytes; their hash is the council's id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charter {
    pub network_id: String,
    pub name: String,
    pub subject_field_id: String,
    /// In seat order. Seat 1 signs each result.
    pub members: Vec<Member>,
    pub discussion_secs: i64,
    pub voting_secs: i64,
    /// Short waiting times: a member may open voting early.
    pub short: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub did: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ballot {
    For,
    Against,
    Abstain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Passed,
    Rejected,
}

/// What a proposal changes. Ids say what to change; names are the labels the
/// proposer saw, so the proposal reads the same on every device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "adds", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Skill {
        name: String,
        subject_id: String,
        subject: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prerequisite_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prerequisite: Option<String>,
    },
    Subject {
        name: String,
    },
    PassMark {
        bank_id: String,
        assessment: String,
        from_percent: u32,
        to_percent: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Body {
    /// `signatures` are the members' over the charter, in seat order.
    Charter {
        charter: Charter,
        signatures: Vec<String>,
        /// The members' long-form DIDs, in seat order.
        documents: Vec<String>,
    },
    Proposal {
        nonce: String,
        change: Change,
        summary: String,
    },
    Comment {
        nonce: String,
        proposal_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_id: Option<String>,
        body: String,
    },
    Vote {
        proposal_id: String,
        ballot: Ballot,
    },
    /// Opens voting before the discussion time is over. Short councils only.
    Open {
        proposal_id: String,
    },
    /// The coordinator's signed result. Everyone recounts it from the listed
    /// ballots before accepting it.
    Close {
        proposal_id: String,
        opened_at: i64,
        ballots: Vec<String>,
        outcome: Outcome,
    },
    /// One statement in a copying report, encrypted. Signed with the case's
    /// own key, so it does not say who is involved. `keys` are the case key,
    /// sealed to each person who may read it from here on.
    Sealed {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keys: Vec<String>,
        data: String,
    },
    /// Publishes an upheld report by giving out the key to it.
    Reveal {
        key: String,
    },
}

/// One signed statement about a council. All are public; a copying report's
/// are encrypted until it is upheld.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CouncilRecord {
    pub v: u32,
    pub council_id: String,
    pub actor: String,
    /// The actor's long-form DID, for people who are not council members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_document: Option<String>,
    #[serde(default, skip_serializing_if = "NameSnapshot::is_empty")]
    pub actor_name: NameSnapshot,
    pub at: i64,
    pub body: Body,
    pub signature: String,
}

/// Everything the Community screens show, read in one call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouncilsView {
    /// False off test networks, where councils do not exist.
    pub active: bool,
    /// Whether this build can create the test people and their councils here.
    pub can_set_up: bool,
    pub councils: Vec<CouncilView>,
    pub now: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouncilView {
    pub id: String,
    pub name: String,
    pub subject_field_id: String,
    pub field_icon: Option<String>,
    pub following: bool,
    /// Whether this profile holds a seat.
    pub member: bool,
    pub short: bool,
    pub needed: u32,
    pub discussion_secs: i64,
    pub voting_secs: i64,
    pub created_at: i64,
    /// Members in seat order, then everyone else who took part.
    pub people: Vec<CouncilPerson>,
    pub proposals: Vec<ProposalView>,
    /// Copying reports this profile can read, newest first.
    pub reports: Vec<CaseView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouncilPerson {
    pub id: String,
    pub display_name: Option<String>,
    pub username: Option<String>,
    pub is_you: bool,
    /// 1–5; seat 1 signs results. `None` for people off the council.
    pub seat: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Discussion,
    Voting,
    /// Voting is over and this profile does not hold the signed result yet.
    Counting,
    Passed,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposalView {
    pub id: String,
    pub status: ProposalStatus,
    pub change: Change,
    pub summary: String,
    pub proposer_id: String,
    pub created_at: i64,
    pub voting_opens_at: i64,
    pub voting_closes_at: i64,
    /// When seat 1 signed the result.
    pub closed_at: Option<i64>,
    /// One row per seat, in seat order.
    pub votes: Vec<VoteView>,
    pub comments: Vec<CommentView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoteView {
    pub person_id: String,
    pub ballot: Option<Ballot>,
    pub cast_at: Option<i64>,
    /// False for a vote the signed result left out, such as a late one.
    pub counted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentView {
    pub id: String,
    pub parent_id: Option<String>,
    pub author_id: String,
    pub body: String,
    pub created_at: i64,
}

/// A new proposal as the form sends it. The backend resolves ids to names and
/// reads the current pass mark itself.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "adds", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProposalDraft {
    Skill {
        name: String,
        subject_id: String,
        #[serde(default)]
        prerequisite_id: Option<String>,
    },
    Subject {
        name: String,
    },
    PassMark {
        bank_id: String,
        to_percent: u32,
    },
}

/// An assessment a pass-mark proposal can target, with this device's recent
/// scores so the form can say how many attempts a new mark would pass.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouncilAssessment {
    pub bank_id: String,
    pub label: String,
    pub pass_percent: u32,
    /// Scores in [0, 1] of attempts graded in the last 30 days.
    pub recent_scores: Vec<f64>,
}
