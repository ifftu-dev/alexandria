//! Test councils: five members deciding skill-map additions and pass marks
//! for one subject field, on test networks only.
//!
//! - Everything a council does is a signed public record ([`record`]). Each
//!   profile keeps its own checked copy; a council's state is always computed
//!   from those records, so the order they arrive in does not matter.
//! - Records reach the other profiles on this device through a shared folder
//!   ([`mailbox`]) and other devices through the private review connection
//!   (`crate::p2p::review_delivery`). Both are untrusted: every record is
//!   checked again before it is stored.
//! - Three of five "for" votes pass a proposal. Seat 1 signs the result and
//!   everyone else recounts it from the ballots it lists.
//! - Copying reports are sealed records of their own ([`cases`]).
//! - A decision changes only profiles that follow the council ([`effects`]).
//!
//! This is not the qualification council of `alexandria-verify`, which needs
//! seven members and grants authority. A test council grants none.

pub mod cases;
pub mod courses;
pub mod effects;
pub mod mailbox;
pub mod record;
pub mod setup;
pub mod view;

use std::collections::{BTreeMap, BTreeSet};

use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::domain::council::*;
use crate::network_profile::NetworkProfile;
use crate::settings::{registry::keys::IDENTITY_LOCAL_DID, SettingsStore};

pub const SEATS: usize = 5;
pub const NEEDED: usize = 3;
/// Councils a device accepts from other people, beyond the ones it follows.
const MAX_COUNCILS: i64 = 32;
/// Proposals, and separately comments, one member may add to one council.
/// Votes, early openings and results have a place for every proposal there can
/// be, so they never run out. Counted per person: nobody can use up another's.
const MAX_MEMBER_RECORDS: i64 = 1000;
/// Comments from people who hold no seat: each, and all of them together.
const MAX_GUEST_RECORDS: i64 = 200;
const MAX_ALL_GUEST_RECORDS: i64 = 2000;

/// Errors carry stable codes; the screens translate them.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CouncilError {
    #[error("council.inactive")]
    Inactive,
    #[error("council.not_member")]
    NotMember,
    #[error("council.not_found")]
    NotFound,
    #[error("council.not_voting")]
    NotVoting,
    #[error("council.already_voted")]
    AlreadyVoted,
    #[error("council.closed")]
    Closed,
    #[error("council.invalid")]
    Invalid,
    #[error("council.name_taken")]
    NameTaken,
    #[error("council.bad_record")]
    BadRecord,
    #[error("council.full")]
    Full,
    #[error("council.too_large")]
    TooLarge,
    #[error("council.paused")]
    Paused,
    #[error("council.already_reported")]
    AlreadyReported,
    #[error("council.storage: {0}")]
    Storage(String),
}

impl From<rusqlite::Error> for CouncilError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<serde_json::Error> for CouncilError {
    fn from(error: serde_json::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<std::io::Error> for CouncilError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CouncilError>;

/// Test councils exist on test networks only. Read from the profile so a
/// mainnet profile can never show them.
pub fn is_test_network(profile: &NetworkProfile) -> bool {
    profile.cardano_network != "mainnet"
}

/// The network id when councils exist on it.
pub fn network() -> Result<&'static str> {
    crate::network_profile::embedded_preprod()
        .ok()
        .filter(|profile| is_test_network(profile))
        .map(|profile| profile.network_id.as_str())
        .ok_or(CouncilError::Inactive)
}

/// Check and store one record. Returns whether it was new. A record whose
/// proposal has not arrived yet is stored; it counts once the proposal does.
pub fn ingest(conn: &Connection, record: &CouncilRecord, now: i64) -> Result<bool> {
    let network = network()?;
    let known: Option<(String, String)> = conn
        .query_row(
            "SELECT charter_json, state FROM councils WHERE id = ?1",
            [&record.council_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if known
        .as_ref()
        .is_some_and(|(_, state)| state == "forgotten")
    {
        return Ok(false);
    }
    let charter: Option<Charter> = known
        .map(|(json, _)| serde_json::from_str(&json))
        .transpose()?;
    let id = record.verify(charter.as_ref(), network, now)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM council_records WHERE id = ?1)",
        [&id],
        |r| r.get(0),
    )?;
    if exists {
        return Ok(false);
    }
    match (&record.body, &charter) {
        // One charter record is enough; seat 1 could sign another envelope
        // around the same charter.
        (Body::Charter { .. }, Some(_)) => return Ok(false),
        (Body::Charter { charter, .. }, None) => {
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM councils", [], |r| r.get(0))?;
            let local = local_did(conn);
            let member = charter.members.iter().any(|m| m.did == local);
            if count >= MAX_COUNCILS && !member {
                return Err(CouncilError::Full);
            }
            // Members follow their own council; everyone else chooses.
            conn.execute(
                "INSERT INTO councils (id, charter_json, state) VALUES (?1, ?2, ?3)",
                params![
                    record.council_id,
                    serde_json::to_string(charter)?,
                    if member { "following" } else { "available" }
                ],
            )?;
        }
        (_, Some(charter)) => {
            if record.in_case() {
                if !cases::admit(conn, charter, record)? {
                    return Ok(false);
                }
            } else if !has_room(conn, charter, record)? {
                return Err(CouncilError::Full);
            }
        }
        (_, None) => return Err(CouncilError::NotFound),
    }
    conn.execute(
        "INSERT INTO council_records (id, council_id, actor, at, record_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            record.council_id,
            record.actor,
            record.at,
            serde_json::to_string(record)?
        ],
    )?;
    Ok(true)
}

fn has_room(conn: &Connection, charter: &Charter, record: &CouncilRecord) -> Result<bool> {
    let member = |did: &str| charter.members.iter().any(|m| m.did == did);
    if member(&record.actor) {
        let every_proposal = MAX_MEMBER_RECORDS * SEATS as i64;
        let (kind, most) = match record.body {
            Body::Charter { .. } => ("charter", 1),
            Body::Proposal { .. } => ("proposal", MAX_MEMBER_RECORDS),
            Body::Comment { .. } => ("comment", MAX_MEMBER_RECORDS),
            Body::Vote { .. } => ("vote", every_proposal),
            Body::Open { .. } => ("open", every_proposal),
            Body::Close { .. } => ("close", every_proposal),
            Body::Sealed { .. } | Body::Reveal { .. } => return Ok(false),
        };
        let mine: i64 = conn.query_row(
            "SELECT COUNT(*) FROM council_records WHERE council_id = ?1 AND actor = ?2
                AND json_extract(record_json, '$.body.type') = ?3",
            params![record.council_id, record.actor, kind],
            |r| r.get(0),
        )?;
        return Ok(mine < most);
    }
    let count = |sql: &str, who: &str| -> Result<i64> {
        Ok(conn.query_row(sql, params![record.council_id, who], |r| r.get(0))?)
    };
    let members: Vec<_> = charter.members.iter().map(|m| &m.did).collect();
    let mine = count(
        "SELECT COUNT(*) FROM council_records WHERE council_id = ?1 AND actor = ?2",
        &record.actor,
    )?;
    let guests = count(
        "SELECT COUNT(*) FROM council_records WHERE council_id = ?1
            AND actor NOT GLOB 'case:*'
            AND actor NOT IN (SELECT value FROM json_each(?2))",
        &serde_json::to_string(&members)?,
    )?;
    Ok(mine < MAX_GUEST_RECORDS && guests < MAX_ALL_GUEST_RECORDS)
}

/// Store what is valid in a batch from an untrusted source and skip the rest.
/// Send them in id order, so a batch can introduce a council.
pub fn ingest_all(conn: &Connection, records: &[CouncilRecord], now: i64) -> Result<usize> {
    let mut added = 0;
    for record in records {
        match ingest(conn, record, now) {
            Ok(new) => added += usize::from(new),
            Err(CouncilError::Storage(e)) => return Err(CouncilError::Storage(e)),
            Err(e) => log::debug!("council record skipped: {e}"),
        }
    }
    Ok(added)
}

pub fn local_did(conn: &Connection) -> String {
    SettingsStore::get(conn, IDENTITY_LOCAL_DID)
}

/// Ids of every record this profile holds, except of the councils in `skip`.
/// Forgotten councils have none.
pub fn record_ids(conn: &Connection, skip: &[String]) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM council_records
          WHERE council_id NOT IN (SELECT value FROM json_each(?1))",
    )?;
    let ids = stmt
        .query_map([serde_json::to_string(skip)?], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Councils this profile removed and wants no records of.
pub fn forgotten(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM councils WHERE state = 'forgotten'")?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

pub fn records_by_id<'a>(
    conn: &Connection,
    ids: impl IntoIterator<Item = &'a String>,
) -> Result<Vec<CouncilRecord>> {
    let mut stmt = conn.prepare("SELECT record_json FROM council_records WHERE id = ?1")?;
    ids.into_iter()
        .filter_map(|id| {
            stmt.query_row([id], |r| r.get::<_, String>(0))
                .optional()
                .transpose()
        })
        .map(|json| Ok(serde_json::from_str(&json?)?))
        .collect()
}

/// One council as this profile knows it, with every proposal's state worked
/// out from the records.
pub struct Council {
    pub id: String,
    pub charter: Charter,
    pub following: bool,
    pub proposals: Vec<Proposal>,
    /// Names people signed into their own records, latest last.
    names: BTreeMap<String, crate::domain::people::NameSnapshot>,
}

pub struct Proposal {
    pub id: String,
    pub proposer: String,
    pub at: i64,
    pub change: Change,
    pub summary: String,
    pub opens_at: i64,
    pub closes_at: i64,
    /// Every ballot cast, earliest first. A member's first one stands.
    ballots: Vec<Cast>,
    pub comments: Vec<CommentView>,
    pub result: Option<Closed>,
}

#[derive(Clone)]
struct Cast {
    id: String,
    seat: usize,
    ballot: Ballot,
    at: i64,
}

/// A signed result this profile has recounted.
pub struct Closed {
    pub at: i64,
    pub outcome: Outcome,
    counted: BTreeSet<String>,
}

impl Council {
    pub fn load(conn: &Connection, id: &str) -> Result<Self> {
        let (charter, state): (String, String) = conn
            .query_row(
                "SELECT charter_json, state FROM councils WHERE id = ?1 AND state != 'forgotten'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(CouncilError::NotFound)?;
        let mut stmt = conn.prepare(
            "SELECT id, record_json FROM council_records
              WHERE council_id = ?1 AND actor NOT GLOB 'case:*' ORDER BY at, id",
        )?;
        let records = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .map(|row| {
                let (id, json): (String, String) = row?;
                Ok((id, serde_json::from_str(&json)?))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::fold(
            id.to_owned(),
            serde_json::from_str(&charter)?,
            state == "following",
            records,
        ))
    }

    /// `records` are verified and sorted by time, then id.
    fn fold(
        id: String,
        charter: Charter,
        following: bool,
        records: Vec<(String, CouncilRecord)>,
    ) -> Self {
        let mut names = BTreeMap::new();
        let mut proposals: BTreeMap<String, Proposal> = BTreeMap::new();
        for (id, record) in &records {
            names.insert(record.actor.clone(), record.actor_name.clone());
            if let Body::Proposal {
                change, summary, ..
            } = &record.body
            {
                let opens_at = record.at + charter.discussion_secs;
                proposals.insert(
                    id.clone(),
                    Proposal {
                        id: id.clone(),
                        proposer: record.actor.clone(),
                        at: record.at,
                        change: change.clone(),
                        summary: summary.clone(),
                        opens_at,
                        closes_at: opens_at + charter.voting_secs,
                        ballots: Vec::new(),
                        comments: Vec::new(),
                        result: None,
                    },
                );
            }
        }
        let mut openings: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
        let mut closes = Vec::new();
        for (id, record) in records {
            let seat = charter.members.iter().position(|m| m.did == record.actor);
            match record.body {
                Body::Vote {
                    proposal_id,
                    ballot,
                } => {
                    if let (Some(proposal), Some(seat)) = (proposals.get_mut(&proposal_id), seat) {
                        proposal.ballots.push(Cast {
                            id,
                            seat,
                            ballot,
                            at: record.at,
                        });
                    }
                }
                Body::Comment {
                    proposal_id,
                    parent_id,
                    body,
                    ..
                } => {
                    if let Some(proposal) = proposals.get_mut(&proposal_id) {
                        proposal.comments.push(CommentView {
                            id,
                            parent_id,
                            author_id: record.actor,
                            body,
                            created_at: record.at,
                        });
                    }
                }
                Body::Open { proposal_id } => {
                    openings.entry(proposal_id).or_default().insert(record.at);
                }
                Body::Close {
                    proposal_id,
                    opened_at,
                    ballots,
                    outcome,
                } => closes.push((record.at, proposal_id, opened_at, ballots, outcome)),
                Body::Charter { .. }
                | Body::Proposal { .. }
                | Body::Sealed { .. }
                | Body::Reveal { .. } => {}
            }
        }
        for proposal in proposals.values_mut() {
            let scheduled = proposal.at + charter.discussion_secs;
            let mut valid_openings: BTreeSet<i64> = openings
                .remove(&proposal.id)
                .unwrap_or_default()
                .into_iter()
                .filter(|at| (proposal.at..scheduled).contains(at))
                .collect();
            valid_openings.insert(scheduled);
            proposal.opens_at = *valid_openings.first().unwrap_or(&scheduled);
            proposal.closes_at = proposal.opens_at + charter.voting_secs;
            proposal.result = closes
                .iter()
                .filter(|(_, id, opened_at, ..)| {
                    *id == proposal.id && valid_openings.contains(opened_at)
                })
                .find_map(|(at, _, opened_at, ballots, outcome)| {
                    proposal.recount(*at, *opened_at, charter.voting_secs, ballots, *outcome)
                });
            if let Some(result) = &proposal.result {
                proposal.comments.retain(|c| c.created_at <= result.at);
            }
            // A reply shows once the comment it answers is here.
            loop {
                let ids: BTreeSet<_> = proposal.comments.iter().map(|c| c.id.clone()).collect();
                let before = ids.len();
                proposal
                    .comments
                    .retain(|c| c.parent_id.as_ref().is_none_or(|p| ids.contains(p)));
                if proposal.comments.len() == before {
                    break;
                }
            }
        }
        let mut proposals: Vec<_> = proposals.into_values().collect();
        proposals.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
        Self {
            id,
            charter,
            following,
            proposals,
            names,
        }
    }

    pub fn seat(&self, did: &str) -> Option<usize> {
        self.charter.members.iter().position(|m| m.did == did)
    }

    fn proposal(&self, id: &str) -> Result<&Proposal> {
        self.proposals
            .iter()
            .find(|p| p.id == id)
            .ok_or(CouncilError::NotFound)
    }
}

impl Proposal {
    /// Accept seat 1's result only when this profile holds every ballot it
    /// lists, they add up to it, and voting could really end then.
    fn recount(
        &self,
        at: i64,
        opened_at: i64,
        voting_secs: i64,
        listed: &[String],
        outcome: Outcome,
    ) -> Option<Closed> {
        let deadline = opened_at + voting_secs;
        let mut seats = BTreeSet::new();
        let mut ballots = Vec::new();
        for id in listed {
            let cast = self.ballots.iter().find(|c| c.id == *id)?;
            if !(opened_at..deadline).contains(&cast.at) || cast.at > at || !seats.insert(cast.seat)
            {
                return None;
            }
            ballots.push(cast.ballot);
        }
        let over = at >= deadline || record::decided(&ballots);
        (over && record::outcome(ballots) == outcome).then(|| Closed {
            at,
            outcome,
            counted: listed.iter().cloned().collect(),
        })
    }

    /// Each member's first vote in time, in seat order.
    fn standing(&self) -> [Option<&Cast>; SEATS] {
        let mut seats = [None; SEATS];
        for cast in &self.ballots {
            let in_time = (self.opens_at..self.closes_at).contains(&cast.at);
            if in_time && seats[cast.seat].is_none() {
                seats[cast.seat] = Some(cast);
            }
        }
        seats
    }

    pub fn status(&self, now: i64) -> ProposalStatus {
        if let Some(result) = &self.result {
            return match result.outcome {
                Outcome::Passed => ProposalStatus::Passed,
                Outcome::Rejected => ProposalStatus::Rejected,
            };
        }
        if now < self.opens_at {
            return ProposalStatus::Discussion;
        }
        let ballots: Vec<_> = self.standing().iter().flatten().map(|c| c.ballot).collect();
        if now >= self.closes_at || record::decided(&ballots) {
            ProposalStatus::Counting
        } else {
            ProposalStatus::Voting
        }
    }
}

/// Bring this profile up to date with the others on this device and make its
/// skill map and pass marks match the councils it follows.
pub fn refresh(conn: &Connection, app_data_dir: &std::path::Path, now: i64) -> Result<()> {
    if network().is_err() {
        return Ok(());
    }
    crate::db::with_typed_transaction(conn, || {
        mailbox::exchange(conn, app_data_dir, now)?;
        effects::rebuild(conn)
    })
}

/// What this profile's person can do on a council.
pub enum Action {
    Propose {
        draft: ProposalDraft,
        summary: String,
    },
    Vote {
        proposal_id: String,
        ballot: Ballot,
    },
    Comment {
        proposal_id: String,
        parent_id: Option<String>,
        body: String,
    },
    Open {
        proposal_id: String,
    },
}

/// Sign and store one action, returning the new record's id.
pub fn act(
    conn: &Connection,
    key: &HybridSigningKey,
    council_id: &str,
    action: Action,
    now: i64,
) -> Result<String> {
    let council = Council::load(conn, council_id)?;
    let member = council.seat(key.short_did().as_str()).is_some();
    let nonce = || uuid::Uuid::new_v4().to_string();
    let body = match action {
        Action::Propose { draft, summary } => {
            if !member {
                return Err(CouncilError::NotMember);
            }
            let summary = summary.trim().to_owned();
            if !record::text(&summary, record::MAX_SUMMARY_CHARS) {
                return Err(CouncilError::Invalid);
            }
            Body::Proposal {
                nonce: nonce(),
                change: effects::resolve(conn, &council.charter, draft)?,
                summary,
            }
        }
        Action::Vote {
            proposal_id,
            ballot,
        } => {
            if !member {
                return Err(CouncilError::NotMember);
            }
            let proposal = council.proposal(&proposal_id)?;
            if proposal.status(now) != ProposalStatus::Voting {
                return Err(CouncilError::NotVoting);
            }
            let seat = council.seat(key.short_did().as_str());
            if proposal.ballots.iter().any(|c| Some(c.seat) == seat) {
                return Err(CouncilError::AlreadyVoted);
            }
            Body::Vote {
                proposal_id,
                ballot,
            }
        }
        Action::Comment {
            proposal_id,
            parent_id,
            body,
        } => {
            let body = body.trim().to_owned();
            if !record::text(&body, record::MAX_COMMENT_CHARS) {
                return Err(CouncilError::Invalid);
            }
            let proposal = council.proposal(&proposal_id)?;
            if proposal.result.is_some() {
                return Err(CouncilError::Closed);
            }
            if parent_id
                .as_ref()
                .is_some_and(|parent| proposal.comments.iter().all(|c| c.id != *parent))
            {
                return Err(CouncilError::NotFound);
            }
            Body::Comment {
                nonce: nonce(),
                proposal_id,
                parent_id,
                body,
            }
        }
        Action::Open { proposal_id } => {
            if !member {
                return Err(CouncilError::NotMember);
            }
            let proposal = council.proposal(&proposal_id)?;
            if !council.charter.short || proposal.status(now) != ProposalStatus::Discussion {
                return Err(CouncilError::Closed);
            }
            Body::Open { proposal_id }
        }
    };
    publish(conn, key, council_id, body, now)
}

fn publish(
    conn: &Connection,
    key: &HybridSigningKey,
    council_id: &str,
    body: Body,
    now: i64,
) -> Result<String> {
    let name = crate::domain::people::own_snapshot(conn);
    let record = CouncilRecord::sign(key, council_id, name, now, body)?;
    ingest(conn, &record, now)?;
    record.id()
}

/// Seat 1's part: sign the result of every vote that is over, and apply it
/// here. Returns how many results were signed; none for anyone else.
pub fn close_finished(conn: &Connection, key: &HybridSigningKey, now: i64) -> Result<usize> {
    let mut signed = 0;
    for id in council_ids(conn)? {
        let council = Council::load(conn, &id)?;
        if council.seat(key.short_did().as_str()) != Some(0) {
            continue;
        }
        for proposal in &council.proposals {
            if proposal.status(now) != ProposalStatus::Counting {
                continue;
            }
            let standing: Vec<_> = proposal.standing().into_iter().flatten().collect();
            let body = Body::Close {
                proposal_id: proposal.id.clone(),
                opened_at: proposal.opens_at,
                ballots: standing.iter().map(|c| c.id.clone()).collect(),
                outcome: record::outcome(standing.iter().map(|c| c.ballot)),
            };
            // Members' clocks differ; never sign a result dated before a
            // ballot it counts.
            let at = standing.iter().map(|c| c.at).fold(now, i64::max);
            match publish(conn, key, &id, body, at) {
                Ok(_) => signed += 1,
                Err(CouncilError::Storage(e)) => return Err(CouncilError::Storage(e)),
                // One council's trouble must not hold up the others.
                Err(e) => log::warn!("council result not signed: {e}"),
            }
        }
    }
    if signed > 0 {
        effects::rebuild(conn)?;
    }
    Ok(signed)
}

/// Everything this device owes its councils: sign the results that are due and
/// do its part in copying reports. `open` reads what was sealed to this
/// person; without it, new reports wait.
pub fn settle(
    conn: &Connection,
    sign: &HybridSigningKey,
    open: Option<&x_wing::DecapsulationKey>,
    now: i64,
) -> Result<()> {
    close_finished(conn, sign, now)?;
    if cases::attend(conn, sign, open, now)? {
        effects::rebuild(conn)?;
    }
    Ok(())
}

pub fn council_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM councils WHERE state != 'forgotten'")?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Follow a council or stop following it, then bring its effects in line.
pub fn set_following(conn: &Connection, council_id: &str, following: bool) -> Result<()> {
    set_state(
        conn,
        council_id,
        if following { "following" } else { "available" },
    )
}

/// Drop a council from this profile and refuse its records from now on.
pub fn forget(conn: &Connection, council_id: &str) -> Result<()> {
    set_state(conn, council_id, "forgotten")?;
    conn.execute(
        "DELETE FROM council_records WHERE council_id = ?1",
        [council_id],
    )?;
    conn.execute(
        "DELETE FROM council_cases WHERE council_id = ?1",
        [council_id],
    )?;
    Ok(())
}

fn set_state(conn: &Connection, council_id: &str, state: &str) -> Result<()> {
    let changed = conn.execute(
        "UPDATE councils SET state = ?2 WHERE id = ?1 AND state != 'forgotten'",
        params![council_id, state],
    )?;
    if changed == 0 {
        return Err(CouncilError::NotFound);
    }
    effects::rebuild(conn)
}

#[cfg(test)]
mod tests;
