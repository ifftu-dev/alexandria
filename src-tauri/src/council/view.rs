//! What the Community screens read.

use rusqlite::{Connection, OptionalExtension};

use super::{cases, council_ids, local_did, network, Council, Proposal, Result, NEEDED};
use crate::domain::council::*;

pub fn councils(conn: &Connection, now: i64, may_set_up: bool) -> Result<CouncilsView> {
    if network().is_err() {
        return Ok(CouncilsView {
            active: false,
            can_set_up: false,
            councils: Vec::new(),
            now,
        });
    }
    let you = local_did(conn);
    let mut councils = council_ids(conn)?
        .iter()
        .map(|id| council(conn, Council::load(conn, id)?, &you, now))
        .collect::<Result<Vec<_>>>()?;
    councils.sort_by(|a, b| {
        (!a.following, a.created_at, &a.name, &a.id).cmp(&(
            !b.following,
            b.created_at,
            &b.name,
            &b.id,
        ))
    });
    Ok(CouncilsView {
        active: true,
        can_set_up: may_set_up && councils.is_empty(),
        councils,
        now,
    })
}

fn council(conn: &Connection, council: Council, you: &str, now: i64) -> Result<CouncilView> {
    let field_icon = conn
        .query_row(
            "SELECT icon_emoji FROM subject_fields WHERE id = ?1",
            [&council.charter.subject_field_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let proposals: Vec<_> = council
        .proposals
        .iter()
        .map(|p| proposal(&council, p, now))
        .collect();
    let mut people: Vec<_> = council
        .charter
        .members
        .iter()
        .zip(1..)
        .map(|(member, seat)| CouncilPerson {
            id: member.did.clone(),
            display_name: Some(member.name.clone()),
            username: None,
            is_you: member.did == you,
            seat: Some(seat),
        })
        .collect();
    let mut names = council.names.clone();
    let mut reports = Vec::new();
    for case in cases::all(conn, &council.charter, &council.id)? {
        reports.push(cases::view(conn, &case, you, now)?);
        names.extend(case.names);
    }
    for (did, name) in &names {
        if council.seat(did).is_none() {
            people.push(CouncilPerson {
                id: did.clone(),
                display_name: name.display_name.clone(),
                username: name.username.clone(),
                is_you: did == you,
                seat: None,
            });
        }
    }
    Ok(CouncilView {
        member: council.seat(you).is_some(),
        id: council.id,
        name: council.charter.name,
        subject_field_id: council.charter.subject_field_id,
        field_icon,
        following: council.following,
        short: council.charter.short,
        needed: NEEDED as u32,
        discussion_secs: council.charter.discussion_secs,
        voting_secs: council.charter.voting_secs,
        created_at: council.charter.created_at,
        people,
        proposals,
        reports,
    })
}

fn proposal(council: &Council, p: &Proposal, now: i64) -> ProposalView {
    let standing = p.standing();
    let votes = council
        .charter
        .members
        .iter()
        .enumerate()
        .map(|(seat, member)| {
            let counted = p.result.as_ref().and_then(|result| {
                p.ballots
                    .iter()
                    .find(|c| c.seat == seat && result.counted.contains(&c.id))
            });
            let cast = counted
                .or(standing[seat])
                .or_else(|| p.ballots.iter().find(|c| c.seat == seat));
            VoteView {
                person_id: member.did.clone(),
                ballot: cast.map(|c| c.ballot),
                cast_at: cast.map(|c| c.at),
                counted: match p.result {
                    Some(_) => counted.is_some(),
                    None => cast.is_some() && standing[seat].is_some(),
                },
            }
        })
        .collect();
    ProposalView {
        id: p.id.clone(),
        status: p.status(now),
        change: p.change.clone(),
        summary: p.summary.clone(),
        proposer_id: p.proposer.clone(),
        created_at: p.at,
        voting_opens_at: p.opens_at,
        voting_closes_at: p.closes_at,
        closed_at: p.result.as_ref().map(|r| r.at),
        votes,
        comments: p.comments.clone(),
    }
}
