//! Demo governance: one local council deciding two kinds of proposal, so
//! people on a test network can try proposing, discussing and voting.
//!
//! The demo is deliberately small and self-contained:
//!
//! - it runs only on test networks ([`is_demo_network`] reads the network
//!   profile); elsewhere every read is empty and every write is refused;
//! - its people are display-only names with no keys. They are never
//!   published or looked up on the network. This device's user holds seat 5
//!   and can step off it to see the learner view;
//! - only council members propose and vote, one vote each, never changed;
//!   anyone can comment while a proposal is open. [`NEEDED`] "for" votes of
//!   [`SEATS`] pass a proposal. Discussion lasts [`DISCUSSION_HOURS`], then
//!   voting [`VOTING_HOURS`];
//! - everything stays in the `demo_governance_*` tables on this device: no
//!   sync, no gossip, no chain. A passed proposal changes nothing real; it
//!   records what would change.
//!
//! Removing the demo is one change: this module, its commands, its four
//! tables, the screens under `src/pages/governance/demo/` and the `council`
//! entry in the development test-data picker.

use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::domain::demo_governance::*;
use crate::network_profile::NetworkProfile;

pub const SEATS: u32 = 5;
pub const NEEDED: u32 = 3;
pub const DISCUSSION_HOURS: u32 = 48;
pub const VOTING_HOURS: u32 = 72;
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
const MAX_SUMMARY_CHARS: usize = 2000;
const MAX_COMMENT_CHARS: usize = 4000;
const MAX_NAME_CHARS: usize = 80;
const MIN_PASS_PERCENT: u32 = 30;
const MAX_PASS_PERCENT: u32 = 95;
const YOU: &str = "demo-you";
/// Takes seat 5 while this device's user steps off the council.
const STAND_IN: &str = "demo-ravi";

/// Errors carry stable codes; the screens translate them.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DemoGovernanceError {
    #[error("demo_governance.inactive")]
    Inactive,
    #[error("demo_governance.not_member")]
    NotMember,
    #[error("demo_governance.not_found")]
    NotFound,
    #[error("demo_governance.not_voting")]
    NotVoting,
    #[error("demo_governance.already_voted")]
    AlreadyVoted,
    #[error("demo_governance.closed")]
    Closed,
    #[error("demo_governance.invalid")]
    Invalid,
    #[error("demo_governance.name_taken")]
    NameTaken,
    #[error("demo_governance.storage: {0}")]
    Storage(String),
}

impl From<rusqlite::Error> for DemoGovernanceError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for DemoGovernanceError {
    fn from(error: serde_json::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

type Result<T> = std::result::Result<T, DemoGovernanceError>;

/// The demo runs on test networks only. Read from the profile so a mainnet
/// profile can never show it.
pub fn is_demo_network(profile: &NetworkProfile) -> bool {
    profile.cardano_network != "mainnet"
}

/// Read the demo, recording results of proposals whose voting has closed.
/// Reading never seeds it: until the test-data picker installs the council the
/// demo is inactive, exactly as on a network that has none.
pub fn view(
    conn: &Connection,
    now: i64,
    network_id: &str,
    active: bool,
) -> Result<DemoGovernanceView> {
    let mut view = DemoGovernanceView {
        active: active && is_seeded(conn)?,
        network_id: network_id.to_owned(),
        member: false,
        seats: SEATS,
        needed: NEEDED,
        discussion_hours: DISCUSSION_HOURS,
        voting_hours: VOTING_HOURS,
        people: Vec::new(),
        proposals: Vec::new(),
        now,
    };
    if !view.active {
        return Ok(view);
    }
    settle(conn, now)?;
    view.people = people(conn)?;
    view.member = view.people.iter().any(|p| p.is_you && p.seat.is_some());
    let council: Vec<String> = seat_holders(&view.people);
    let mut stmt = conn.prepare(
        "SELECT id, kind, change_json, summary, proposer_id, created_at, voting_opens_at,
                voting_closes_at, outcome
           FROM demo_governance_proposals ORDER BY created_at DESC, id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (id, kind, change, summary, proposer_id, created_at, opens, closes, outcome) in rows {
        let votes = votes(conn, &id, &council, now.min(closes))?;
        let tally = tally(&votes);
        view.proposals.push(DemoProposal {
            status: status(now, opens, closes, outcome.as_deref()).to_owned(),
            change: serde_json::from_str(&change)?,
            comments: comments(conn, &id, now)?,
            votes,
            tally,
            id,
            kind,
            summary,
            proposer_id,
            created_at,
            voting_opens_at: opens,
            voting_closes_at: closes,
        });
    }
    Ok(view)
}

/// Whether this device already holds the demo council.
pub fn is_seeded(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM demo_governance_people)",
        [],
        |r| r.get(0),
    )?)
}

/// Seed the council and its example proposals unless they are already here.
/// Callers check [`is_demo_network`] first.
pub fn ensure_seeded(conn: &Connection, now: i64) -> Result<()> {
    if is_seeded(conn)? {
        return Ok(());
    }
    seed(conn, now)
}

fn status(now: i64, opens: i64, closes: i64, outcome: Option<&str>) -> &'static str {
    match outcome {
        Some("passed") => "passed",
        Some(_) => "rejected",
        None if now < opens => "discussion",
        None if now < closes => "voting",
        // `settle` records every closed result before a read, so this is only
        // reached for a proposal that closed during the read itself.
        None => "voting",
    }
}

fn people(conn: &Connection) -> Result<Vec<DemoPerson>> {
    let mut stmt = conn.prepare(
        "SELECT id, display_name, username, is_you, seat, joined_at
           FROM demo_governance_people ORDER BY seat IS NULL, seat, joined_at, id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(DemoPerson {
                id: r.get(0)?,
                display_name: r.get(1)?,
                username: r.get(2)?,
                is_you: r.get::<_, i64>(3)? == 1,
                seat: r.get(4)?,
                joined_at: r.get(5)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn seat_holders(people: &[DemoPerson]) -> Vec<String> {
    people
        .iter()
        .filter(|p| p.seat.is_some())
        .map(|p| p.id.clone())
        .collect()
}

/// One row per council seat holder; ballots cast after `until` are not shown
/// (scripted demo votes wait for voting to open).
fn votes(
    conn: &Connection,
    proposal_id: &str,
    council: &[String],
    until: i64,
) -> Result<Vec<DemoVote>> {
    let mut stmt = conn.prepare(
        "SELECT ballot, cast_at FROM demo_governance_votes
          WHERE proposal_id = ?1 AND person_id = ?2 AND cast_at <= ?3",
    )?;
    council
        .iter()
        .map(|person| {
            let row = stmt
                .query_row(params![proposal_id, person, until], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .optional()?;
            Ok(DemoVote {
                person_id: person.clone(),
                ballot: row.as_ref().map(|(b, _)| b.clone()),
                cast_at: row.map(|(_, at)| at),
            })
        })
        .collect()
}

fn tally(votes: &[DemoVote]) -> DemoTally {
    let mut tally = DemoTally::default();
    for vote in votes {
        match vote.ballot.as_deref() {
            Some("for") => tally.yes += 1,
            Some("against") => tally.no += 1,
            Some(_) => tally.abstain += 1,
            None => tally.pending += 1,
        }
    }
    tally
}

fn comments(conn: &Connection, proposal_id: &str, now: i64) -> Result<Vec<DemoComment>> {
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, author_id, body, created_at FROM demo_governance_comments
          WHERE proposal_id = ?1 AND created_at <= ?2 ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map(params![proposal_id, now], |r| {
            Ok(DemoComment {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                author_id: r.get(2)?,
                body: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Record the result of every proposal whose voting has closed, counting the
/// current council's votes cast before the close.
fn settle(conn: &Connection, now: i64) -> Result<()> {
    let council = seat_holders(&people(conn)?);
    let mut stmt = conn.prepare(
        "SELECT id, voting_closes_at FROM demo_governance_proposals
          WHERE outcome IS NULL AND voting_closes_at <= ?1",
    )?;
    let due = stmt
        .query_map([now], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (id, closes) in due {
        let passed = tally(&votes(conn, &id, &council, closes)?).yes >= NEEDED;
        conn.execute(
            "UPDATE demo_governance_proposals SET outcome = ?2 WHERE id = ?1",
            params![id, if passed { "passed" } else { "rejected" }],
        )?;
    }
    Ok(())
}

fn require_member(conn: &Connection) -> Result<()> {
    let seat: Option<i64> = conn
        .query_row(
            "SELECT seat FROM demo_governance_people WHERE id = ?1",
            [YOU],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    seat.map(|_| ()).ok_or(DemoGovernanceError::NotMember)
}

fn timeline(conn: &Connection, proposal_id: &str) -> Result<(i64, i64, Option<String>)> {
    conn.query_row(
        "SELECT voting_opens_at, voting_closes_at, outcome FROM demo_governance_proposals WHERE id = ?1",
        [proposal_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .ok_or(DemoGovernanceError::NotFound)
}

/// Cast this device's user's vote. One vote per member, never changed.
pub fn vote(conn: &Connection, now: i64, proposal_id: &str, ballot: &str) -> Result<()> {
    require_member(conn)?;
    if !matches!(ballot, "for" | "against" | "abstain") {
        return Err(DemoGovernanceError::Invalid);
    }
    let (opens, closes, outcome) = timeline(conn, proposal_id)?;
    if outcome.is_some() || now < opens || now >= closes {
        return Err(DemoGovernanceError::NotVoting);
    }
    let inserted = conn.execute(
        "INSERT OR IGNORE INTO demo_governance_votes (proposal_id, person_id, ballot, cast_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![proposal_id, YOU, ballot, now],
    )?;
    if inserted == 0 {
        return Err(DemoGovernanceError::AlreadyVoted);
    }
    Ok(())
}

/// Comment on an open proposal as this device's user. Anyone may comment.
pub fn comment(
    conn: &Connection,
    now: i64,
    proposal_id: &str,
    parent_id: Option<&str>,
    body: &str,
) -> Result<String> {
    let body = body.trim();
    if body.is_empty() || body.chars().count() > MAX_COMMENT_CHARS {
        return Err(DemoGovernanceError::Invalid);
    }
    let (_, closes, outcome) = timeline(conn, proposal_id)?;
    if outcome.is_some() || now >= closes {
        return Err(DemoGovernanceError::Closed);
    }
    if let Some(parent) = parent_id {
        let same: bool = conn
            .query_row(
                "SELECT proposal_id = ?2 FROM demo_governance_comments WHERE id = ?1",
                params![parent, proposal_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        if !same {
            return Err(DemoGovernanceError::NotFound);
        }
    }
    let id = format!("demo-c-{}", uuid::Uuid::new_v4());
    conn.execute(
        "INSERT INTO demo_governance_comments (id, proposal_id, parent_id, author_id, body, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, proposal_id, parent_id, YOU, body, now],
    )?;
    Ok(id)
}

fn bounded_text(value: Option<&str>, max: usize) -> Result<String> {
    let value = value.map(str::trim).unwrap_or_default();
    let chars = value.chars().count();
    if chars < 2 || chars > max {
        return Err(DemoGovernanceError::Invalid);
    }
    Ok(value.to_owned())
}

/// Resolve a draft against the real taxonomy and question banks, reading
/// them only. The stored change keeps names, not references.
fn resolve(conn: &Connection, draft: &DemoProposalDraft) -> Result<DemoChange> {
    match (draft.kind.as_str(), draft.adds.as_deref()) {
        ("taxonomy", Some("skill")) => {
            let name = bounded_text(draft.name.as_deref(), MAX_NAME_CHARS)?;
            let subject_id = draft
                .subject_id
                .as_deref()
                .ok_or(DemoGovernanceError::Invalid)?;
            let (subject, field, icon): (String, String, Option<String>) = conn
                .query_row(
                    "SELECT s.name, sf.name, sf.icon_emoji FROM subjects s
                       JOIN subject_fields sf ON sf.id = s.subject_field_id WHERE s.id = ?1",
                    [subject_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(DemoGovernanceError::Invalid)?;
            let taken: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM skills WHERE subject_id = ?1 AND lower(name) = lower(?2))",
                params![subject_id, name],
                |r| r.get(0),
            )?;
            if taken {
                return Err(DemoGovernanceError::NameTaken);
            }
            let prerequisite = match draft.prerequisite_id.as_deref() {
                Some(id) => Some(
                    conn.query_row("SELECT name FROM skills WHERE id = ?1", [id], |r| r.get(0))
                        .optional()?
                        .ok_or(DemoGovernanceError::Invalid)?,
                ),
                None => None,
            };
            Ok(DemoChange {
                adds: Some("skill".into()),
                name: Some(name),
                field: Some(field),
                field_icon: icon,
                subject: Some(subject),
                prerequisite,
                ..DemoChange::default()
            })
        }
        ("taxonomy", Some("subject")) => {
            let name = bounded_text(draft.name.as_deref(), MAX_NAME_CHARS)?;
            let field_id = draft
                .field_id
                .as_deref()
                .ok_or(DemoGovernanceError::Invalid)?;
            let (field, icon): (String, Option<String>) = conn
                .query_row(
                    "SELECT name, icon_emoji FROM subject_fields WHERE id = ?1",
                    [field_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or(DemoGovernanceError::Invalid)?;
            let taken: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM subjects WHERE subject_field_id = ?1 AND lower(name) = lower(?2))",
                params![field_id, name],
                |r| r.get(0),
            )?;
            if taken {
                return Err(DemoGovernanceError::NameTaken);
            }
            Ok(DemoChange {
                adds: Some("subject".into()),
                name: Some(name),
                field: Some(field),
                field_icon: icon,
                ..DemoChange::default()
            })
        }
        ("pass_mark", None) => {
            let bank_id = draft
                .bank_id
                .as_deref()
                .ok_or(DemoGovernanceError::Invalid)?;
            let to = draft.to_percent.ok_or(DemoGovernanceError::Invalid)?;
            let (label, skill, icon, threshold): (String, Option<String>, Option<String>, f64) =
                conn.query_row(
                    "SELECT qb.label, sk.name, sf.icon_emoji, qb.pass_threshold
                       FROM question_banks qb
                       LEFT JOIN skills sk ON sk.id = qb.skill_id
                       LEFT JOIN subjects s ON s.id = sk.subject_id
                       LEFT JOIN subject_fields sf ON sf.id = s.subject_field_id
                      WHERE qb.id = ?1",
                    [bank_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?
                .ok_or(DemoGovernanceError::Invalid)?;
            let from = percent(threshold);
            if !(MIN_PASS_PERCENT..=MAX_PASS_PERCENT).contains(&to) || to % 5 != 0 || to == from {
                return Err(DemoGovernanceError::Invalid);
            }
            Ok(DemoChange {
                assessment: Some(label),
                skill,
                field_icon: icon,
                from_percent: Some(from),
                to_percent: Some(to),
                ..DemoChange::default()
            })
        }
        _ => Err(DemoGovernanceError::Invalid),
    }
}

fn percent(fraction: f64) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Scripted ballots the demo people cast once voting opens on a proposal
/// made on this device, spaced over the first day of voting. The stand-in
/// votes too, so stepping off the council never leaves a seat silent.
const SCRIPTED: [(&str, &str, i64); 5] = [
    ("demo-amara", "for", 2),
    ("demo-mateo", "for", 5),
    ("demo-mei", "against", 9),
    ("demo-priya", "abstain", 20),
    (STAND_IN, "for", 12),
];

/// Propose a change as this device's user. Council members only.
pub fn propose(conn: &Connection, now: i64, draft: &DemoProposalDraft) -> Result<String> {
    require_member(conn)?;
    let summary = draft.summary.trim();
    if summary.is_empty() || summary.chars().count() > MAX_SUMMARY_CHARS {
        return Err(DemoGovernanceError::Invalid);
    }
    let change = resolve(conn, draft)?;
    let id = format!("demo-p-{}", uuid::Uuid::new_v4());
    let opens = now + i64::from(DISCUSSION_HOURS) * HOUR;
    insert_proposal(conn, &id, &draft.kind, &change, summary, YOU, now, opens)?;
    for (person, ballot, after) in SCRIPTED {
        cast(conn, &id, person, ballot, opens + after * HOUR)?;
    }
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn insert_proposal(
    conn: &Connection,
    id: &str,
    kind: &str,
    change: &DemoChange,
    summary: &str,
    proposer: &str,
    created_at: i64,
    opens: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO demo_governance_proposals
           (id, kind, change_json, summary, proposer_id, created_at, voting_opens_at, voting_closes_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            kind,
            serde_json::to_string(change)?,
            summary,
            proposer,
            created_at,
            opens,
            opens + i64::from(VOTING_HOURS) * HOUR
        ],
    )?;
    Ok(())
}

fn cast(conn: &Connection, proposal: &str, person: &str, ballot: &str, at: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO demo_governance_votes (proposal_id, person_id, ballot, cast_at) VALUES (?1, ?2, ?3, ?4)",
        params![proposal, person, ballot, at],
    )?;
    Ok(())
}

/// Demo shortcut: move an open proposal to its next stage now, so a member
/// can try the whole flow without waiting days. Opening voting brings the
/// scripted ballots forward; closing records the result.
pub fn advance(conn: &Connection, now: i64, proposal_id: &str) -> Result<()> {
    require_member(conn)?;
    let (opens, closes, outcome) = timeline(conn, proposal_id)?;
    if outcome.is_some() || now >= closes {
        return Err(DemoGovernanceError::Closed);
    }
    if now < opens {
        conn.execute(
            "UPDATE demo_governance_proposals SET voting_opens_at = ?2, voting_closes_at = ?3,
                    created_at = MIN(created_at, ?2) WHERE id = ?1",
            params![proposal_id, now, now + i64::from(VOTING_HOURS) * HOUR],
        )?;
        conn.execute(
            "UPDATE demo_governance_votes SET cast_at = ?2 WHERE proposal_id = ?1 AND cast_at > ?2",
            params![proposal_id, now],
        )?;
    } else {
        conn.execute(
            "UPDATE demo_governance_proposals SET voting_closes_at = ?2 WHERE id = ?1",
            params![proposal_id, now],
        )?;
        settle(conn, now)?;
    }
    Ok(())
}

/// Take or give up this device's user's council seat. The stand-in fills
/// seat 5 while the user is off the council.
pub fn set_member(conn: &Connection, member: bool) -> Result<()> {
    let (on, off) = if member {
        (YOU, STAND_IN)
    } else {
        (STAND_IN, YOU)
    };
    conn.execute(
        "UPDATE demo_governance_people SET seat = NULL WHERE id = ?1",
        [off],
    )?;
    conn.execute(
        "UPDATE demo_governance_people SET seat = ?2 WHERE id = ?1",
        params![on, SEATS],
    )?;
    Ok(())
}

/// Remove every demo proposal, vote and comment. The council stays.
pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM demo_governance_proposals", [])?;
    Ok(())
}

/// Remove everything and seed the demo again.
pub fn reset(conn: &Connection, now: i64) -> Result<()> {
    conn.execute("DELETE FROM demo_governance_proposals", [])?;
    conn.execute("DELETE FROM demo_governance_people", [])?;
    seed(conn, now)
}

/// Assessments a pass-mark proposal can target, with this device's scores
/// from the last 30 days.
pub fn assessment_options(conn: &Connection, now: i64) -> Result<Vec<DemoAssessmentOption>> {
    let mut stmt = conn.prepare(
        "SELECT qb.id, qb.label, sk.name, sf.icon_emoji, qb.pass_threshold
           FROM question_banks qb
           LEFT JOIN skills sk ON sk.id = qb.skill_id
           LEFT JOIN subjects s ON s.id = sk.subject_id
           LEFT JOIN subject_fields sf ON sf.id = s.subject_field_id
          ORDER BY qb.label, qb.id",
    )?;
    let banks = stmt
        .query_map([], |r| {
            Ok(DemoAssessmentOption {
                bank_id: r.get(0)?,
                label: r.get(1)?,
                skill_name: r.get(2)?,
                field_icon: r.get(3)?,
                pass_percent: percent(r.get(4)?),
                recent_scores: Vec::new(),
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut scores = conn.prepare(
        "SELECT score FROM assessment_attempts
          WHERE bank_id = ?1 AND score IS NOT NULL AND graded_at IS NOT NULL
            AND julianday(graded_at) >= julianday(?2, 'unixepoch') - 30",
    )?;
    banks
        .into_iter()
        .map(|mut bank| {
            bank.recent_scores = scores
                .query_map(params![bank.bank_id, now], |r| r.get::<_, f64>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(bank)
        })
        .collect()
}

/// One seeded person: id, display name, username, is you, seat, days since
/// joining.
type SeedPerson = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    bool,
    Option<u32>,
    i64,
);

/// The demo council and a few proposals in each state. Names are the
/// project's display-only demo people; none of them has a key.
fn seed(conn: &Connection, now: i64) -> Result<()> {
    let people: [SeedPerson; 7] = [
        (
            "demo-amara",
            Some("Amara Okafor"),
            Some("amara"),
            false,
            Some(1),
            18,
        ),
        (
            "demo-mateo",
            Some("Mateo Álvarez"),
            Some("mateo"),
            false,
            Some(2),
            18,
        ),
        (
            "demo-mei",
            Some("Mei Lin"),
            Some("meilin"),
            false,
            Some(3),
            17,
        ),
        (
            "demo-priya",
            Some("Priya Raghavan"),
            Some("priya"),
            false,
            Some(4),
            16,
        ),
        (YOU, None, None, true, Some(SEATS), 11),
        (STAND_IN, None, Some("ravi_k"), false, None, 11),
        ("demo-unnamed", None, None, false, None, 9),
    ];
    for (id, name, username, you, seat, days_ago) in people {
        conn.execute(
            "INSERT INTO demo_governance_people (id, display_name, username, is_you, seat, joined_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, username, you, seat, now - days_ago * DAY],
        )?;
    }
    let h = |hours: i64| now + hours * HOUR;
    let comment = |id: &str,
                   proposal: &str,
                   parent: Option<&str>,
                   author: &str,
                   at: i64,
                   body: &str| {
        conn.execute(
            "INSERT INTO demo_governance_comments (id, proposal_id, parent_id, author_id, body, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, proposal, parent, author, body, at],
        )
    };

    // Voting now: two for, one against, two still to vote (one is you).
    let skill = DemoChange {
        adds: Some("skill".into()),
        name: Some("Ownership and Borrowing".into()),
        field: Some("Computer Science".into()),
        field_icon: Some("💻".into()),
        subject: Some("Programming Languages".into()),
        prerequisite: Some("Rust Programming".into()),
        ..DemoChange::default()
    };
    insert_proposal(conn, "demo-p-ownership", "taxonomy", &skill,
        "Ownership is where most learners get stuck in Rust. A separate skill lets courses teach and assess it on its own.",
        "demo-mateo", h(-80), h(-32))?;
    cast(conn, "demo-p-ownership", "demo-amara", "for", h(-30))?;
    cast(conn, "demo-p-ownership", "demo-mateo", "for", h(-29))?;
    cast(conn, "demo-p-ownership", "demo-mei", "against", h(-20))?;
    comment(
        "demo-c-1",
        "demo-p-ownership",
        None,
        "demo-mei",
        h(-70),
        "Should this sit under Rust Programming, or be a general memory-safety skill?",
    )?;
    comment("demo-c-2", "demo-p-ownership", Some("demo-c-1"), "demo-mateo", h(-66),
        "Rust first. A general memory-safety skill could be its own proposal, so this one stays small.")?;
    comment(
        "demo-c-3",
        "demo-p-ownership",
        None,
        STAND_IN,
        h(-40),
        "As a learner: yes please. The borrow checker took me weeks.",
    )?;
    comment(
        "demo-c-4",
        "demo-p-ownership",
        None,
        "demo-priya",
        h(-26),
        "Rust Programming as the prerequisite makes sense.",
    )?;

    // In discussion: voting opens tomorrow; scripted ballots wait for it.
    let pass_mark = DemoChange {
        assessment: Some("Big-O & complexity".into()),
        field_icon: Some("💻".into()),
        from_percent: Some(70),
        to_percent: Some(80),
        ..DemoChange::default()
    };
    insert_proposal(conn, "demo-p-bigo", "pass_mark", &pass_mark,
        "Learners can pass the current check without the questions on recursion. 80% matches the other algorithm checks.",
        "demo-priya", h(-20), h(28))?;
    for (person, ballot, after) in SCRIPTED {
        cast(conn, "demo-p-bigo", person, ballot, h(28) + after * HOUR)?;
    }
    comment(
        "demo-c-5",
        "demo-p-bigo",
        None,
        "demo-amara",
        h(-10),
        "Could we see how many recent attempts would fail at 80% first?",
    )?;
    comment(
        "demo-c-6",
        "demo-p-bigo",
        None,
        "demo-unnamed",
        h(-6),
        "80% feels fair if the practice set covers recursion too.",
    )?;

    // Passed: everyone for.
    let subject = DemoChange {
        adds: Some("subject".into()),
        name: Some("Compilers".into()),
        field: Some("Computer Science".into()),
        field_icon: Some("💻".into()),
        ..DemoChange::default()
    };
    insert_proposal(conn, "demo-p-compilers", "taxonomy", &subject,
        "Three courses already teach parsing and code generation, with nowhere to file their skills.",
        "demo-amara", h(-300), h(-252))?;
    for (i, person) in [
        "demo-amara",
        "demo-mateo",
        "demo-mei",
        "demo-priya",
        YOU,
        STAND_IN,
    ]
    .iter()
    .enumerate()
    {
        cast(
            conn,
            "demo-p-compilers",
            person,
            "for",
            h(-250 + i as i64 * 3),
        )?;
    }
    comment(
        "demo-c-7",
        "demo-p-compilers",
        None,
        "demo-mei",
        h(-290),
        "Long overdue. Happy to review the first course.",
    )?;

    // Rejected: one for.
    let easier = DemoChange {
        assessment: Some("JavaScript fundamentals".into()),
        field_icon: Some("🌐".into()),
        from_percent: Some(70),
        to_percent: Some(50),
        ..DemoChange::default()
    };
    insert_proposal(
        conn,
        "demo-p-javascript",
        "pass_mark",
        &easier,
        "Make the first JavaScript check easier for beginners.",
        "demo-mei",
        h(-260),
        h(-212),
    )?;
    for (i, (person, ballot)) in [
        ("demo-amara", "against"),
        ("demo-mateo", "against"),
        ("demo-mei", "for"),
        ("demo-priya", "against"),
        (YOU, "abstain"),
        (STAND_IN, "abstain"),
    ]
    .iter()
    .enumerate()
    {
        cast(
            conn,
            "demo-p-javascript",
            person,
            ballot,
            h(-210 + i as i64 * 4),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    const NOW: i64 = 1_800_000_000;

    fn test_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn open(conn: &Connection) -> DemoGovernanceView {
        ensure_seeded(conn, NOW).unwrap();
        view(conn, NOW, "test", true).unwrap()
    }

    fn proposal<'a>(v: &'a DemoGovernanceView, id: &str) -> &'a DemoProposal {
        v.proposals.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn seeds_a_five_seat_council_with_you_and_proposals_in_each_state() {
        let db = test_db();
        let v = open(db.conn());
        assert!(v.member);
        assert_eq!(v.people.iter().filter(|p| p.seat.is_some()).count(), 5);
        let statuses: Vec<&str> = v.proposals.iter().map(|p| p.status.as_str()).collect();
        for s in ["discussion", "voting", "passed", "rejected"] {
            assert!(statuses.contains(&s), "missing {s}");
        }
        // Scripted ballots on a proposal still in discussion stay hidden.
        assert_eq!(proposal(&v, "demo-p-bigo").tally.pending, 5);
        assert_eq!(
            proposal(&v, "demo-p-ownership").tally,
            DemoTally {
                yes: 2,
                no: 1,
                abstain: 0,
                pending: 2
            }
        );
        // A second read does not seed again.
        assert_eq!(open(db.conn()).proposals.len(), v.proposals.len());
    }

    #[test]
    fn inactive_networks_read_nothing() {
        let db = test_db();
        let v = view(db.conn(), NOW, "main", false).unwrap();
        assert!(!v.active && v.proposals.is_empty() && v.people.is_empty());
    }

    #[test]
    fn reading_never_seeds_the_council() {
        let db = test_db();
        for _ in 0..2 {
            let v = view(db.conn(), NOW, "test", true).unwrap();
            assert!(!v.active && !v.member && v.proposals.is_empty() && v.people.is_empty());
            assert!(!is_seeded(db.conn()).unwrap());
        }
        ensure_seeded(db.conn(), NOW).unwrap();
        assert!(view(db.conn(), NOW, "test", true).unwrap().active);
        // Clearing the proposals keeps the council, so the demo stays open.
        clear(db.conn()).unwrap();
        assert!(view(db.conn(), NOW, "test", true).unwrap().active);
    }

    #[test]
    fn a_member_votes_once_and_only_while_voting() {
        let db = test_db();
        let conn = db.conn();
        open(conn);
        assert_eq!(
            vote(conn, NOW, "demo-p-bigo", "for"),
            Err(DemoGovernanceError::NotVoting)
        );
        assert_eq!(
            vote(conn, NOW, "demo-p-ownership", "maybe"),
            Err(DemoGovernanceError::Invalid)
        );
        vote(conn, NOW, "demo-p-ownership", "for").unwrap();
        assert_eq!(
            vote(conn, NOW, "demo-p-ownership", "against"),
            Err(DemoGovernanceError::AlreadyVoted)
        );
        let v = open(conn);
        assert_eq!(proposal(&v, "demo-p-ownership").tally.yes, 3);
    }

    #[test]
    fn learners_cannot_propose_or_vote_but_can_comment() {
        let db = test_db();
        let conn = db.conn();
        open(conn);
        set_member(conn, false).unwrap();
        let v = open(conn);
        assert!(!v.member);
        assert!(v
            .people
            .iter()
            .any(|p| p.id == STAND_IN && p.seat == Some(SEATS)));
        assert_eq!(
            vote(conn, NOW, "demo-p-ownership", "for"),
            Err(DemoGovernanceError::NotMember)
        );
        let draft = DemoProposalDraft {
            kind: "pass_mark".into(),
            summary: "why".into(),
            adds: None,
            name: None,
            field_id: None,
            subject_id: None,
            prerequisite_id: None,
            bank_id: Some("qb_js".into()),
            to_percent: Some(80),
        };
        assert_eq!(
            propose(conn, NOW, &draft),
            Err(DemoGovernanceError::NotMember)
        );
        comment(
            conn,
            NOW,
            "demo-p-ownership",
            Some("demo-c-1"),
            "Learner question",
        )
        .unwrap();
        assert_eq!(
            comment(conn, NOW, "demo-p-compilers", None, "late"),
            Err(DemoGovernanceError::Closed)
        );
        set_member(conn, true).unwrap();
        assert!(open(conn).member);
    }

    #[test]
    fn a_proposal_runs_discussion_voting_and_passes_on_three_for_votes() {
        let db = test_db();
        let conn = db.conn();
        crate::db::bundled::install_bundled_data(conn).unwrap();
        open(conn);
        let draft = DemoProposalDraft {
            kind: "pass_mark".into(),
            summary: "Harder".into(),
            adds: None,
            name: None,
            field_id: None,
            subject_id: None,
            prerequisite_id: None,
            bank_id: Some("qb_js".into()),
            to_percent: Some(85),
        };
        let id = propose(conn, NOW, &draft).unwrap();
        let p = proposal(&open(conn), &id).clone();
        assert_eq!(p.status, "discussion");
        assert_eq!(
            (p.change.from_percent, p.change.to_percent),
            (Some(70), Some(85))
        );
        advance(conn, NOW, &id).unwrap();
        let p = proposal(&open(conn), &id).clone();
        assert_eq!(p.status, "voting");
        assert_eq!(
            p.tally,
            DemoTally {
                yes: 2,
                no: 1,
                abstain: 1,
                pending: 1
            }
        );
        vote(conn, NOW, &id, "for").unwrap();
        advance(conn, NOW, &id).unwrap();
        assert_eq!(proposal(&open(conn), &id).status, "passed");
        // The real pass mark is untouched.
        let real: f64 = conn
            .query_row(
                "SELECT pass_threshold FROM question_banks WHERE id = 'qb_js'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!((real - 0.7).abs() < f64::EPSILON);
    }

    #[test]
    fn taxonomy_drafts_resolve_names_and_refuse_existing_ones() {
        let db = test_db();
        let conn = db.conn();
        crate::db::bundled::install_bundled_data(conn).unwrap();
        open(conn);
        let mut draft = DemoProposalDraft {
            kind: "taxonomy".into(),
            summary: "Why".into(),
            adds: Some("skill".into()),
            name: Some("Rust Programming".into()),
            field_id: None,
            subject_id: Some("sub_lang".into()),
            prerequisite_id: Some("skill_memory".into()),
            bank_id: None,
            to_percent: None,
        };
        assert_eq!(
            propose(conn, NOW, &draft),
            Err(DemoGovernanceError::NameTaken)
        );
        draft.name = Some("Zig Programming".into());
        let id = propose(conn, NOW, &draft).unwrap();
        let p = proposal(&open(conn), &id).clone();
        assert_eq!(p.change.subject.as_deref(), Some("Programming Languages"));
        assert_eq!(p.change.prerequisite.as_deref(), Some("Memory Management"));
        let skills: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM skills WHERE name = 'Zig Programming'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(skills, 0);
    }

    #[test]
    fn a_rejected_result_is_recorded_and_clear_and_reset_work() {
        let db = test_db();
        let conn = db.conn();
        let v = open(conn);
        assert_eq!(proposal(&v, "demo-p-javascript").status, "rejected");
        assert_eq!(proposal(&v, "demo-p-compilers").status, "passed");
        clear(conn).unwrap();
        let v = open(conn);
        assert!(v.proposals.is_empty());
        assert_eq!(v.people.len(), 7);
        reset(conn, NOW).unwrap();
        assert_eq!(open(conn).proposals.len(), 4);
    }
}
