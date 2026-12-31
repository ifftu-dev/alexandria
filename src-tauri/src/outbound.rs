// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether this profile may send personal data to an outside party.
//!
//! Every request to an Alexandria Cloud needs a [`Permit`]
//! ([`crate::cloud::client`] takes one), and only this module makes one, from
//! the profile's own database: whether a guardian has activated it, the
//! holder's age by birthdate, and what a guardian approved
//! ([`crate::guardian_approval`]). Age is worked out each time from the
//! birthdate; nothing about it is stored or sent. A profile that cannot be
//! read gets no permit.
//!
//! | Purpose | Under 16 | 16 and 17 | 18 and over |
//! |---|---|---|---|
//! | [`Purpose::Account`] | yes | yes | yes |
//! | [`Purpose::Opportunities`] | no | yes | yes |
//! | [`Purpose::HiringReply`] | no | after an approved application or grant | yes |
//! | [`Purpose::Listing`] | no | no | yes |
//! | [`Purpose::Present`] | with an approved grant | with an approved grant | yes, unless supervised |
//!
//! Sending an application is decided with its exact content in
//! [`crate::applications::guardian`], which holds the only other way to a
//! permit ([`SubmitPermit`]).

use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::identity::is_younger_than;
use crate::profile::scope::ProfileLease;

/// From this age a profile has Opportunities.
pub const OPPORTUNITIES_AGE: i32 = 16;
/// From this age an application is sent without a guardian.
pub const ADULT_AGE: i32 = 18;

/// Leave to contact an outside party. Made only by this module.
#[derive(Debug, Clone)]
pub struct Permit(());

/// Leave to send one application with the content it was decided on.
#[derive(Debug)]
pub struct SubmitPermit(());

/// The organisation a request goes to: its service, and what is known of who
/// it is. The most exact fact known decides whether an approval covers it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counterparty {
    pub cloud: String,
    /// The organisation's id on that service.
    pub org_id: Option<String>,
    /// The domain the organisation proved it owns.
    pub domain: Option<String>,
    pub name: Option<String>,
}

impl Counterparty {
    /// Any organisation at `cloud`: for the later steps of something that was
    /// decided for one organisation when it began.
    pub fn at(cloud: &str) -> Self {
        Self {
            cloud: cloud.into(),
            ..Self::default()
        }
    }

    pub fn organisation(cloud: &str, domain: Option<String>, name: &str) -> Self {
        Self {
            domain,
            name: Some(name.into()),
            ..Self::at(cloud)
        }
    }
}

/// Why something outside this device is contacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// The holder's own account: reading what a service holds or asks,
    /// taking back what was shared, push registration, status lists.
    Account,
    /// Openings, applications, interviews and offers: reading them,
    /// preparing an application, taking one back.
    Opportunities,
    /// Answering an interview or offer, or sending an interview's result.
    HiringReply(Counterparty),
    /// The public talent listing.
    Listing,
    /// Credentials, evidence or answers for an organisation.
    Present(Counterparty),
}

/// Why a permit was refused. Displays as `code: message`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("awaiting_guardian: a guardian has to activate this profile first")]
    AwaitingGuardian,
    #[error("openings_not_available: openings aren't available on this profile yet")]
    TooYoung,
    #[error("listing_adults_only: a public listing is available from the age of 18")]
    ListingAdultsOnly,
    #[error("guardian_approval_needed: a guardian's approval is needed before this can be sent")]
    GuardianNeeded,
    #[error("profile_unreadable: this profile's details could not be read, so nothing was sent")]
    Unreadable,
}

impl From<rusqlite::Error> for Refusal {
    fn from(error: rusqlite::Error) -> Self {
        log::warn!("outbound: {error}");
        Self::Unreadable
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        refusal.to_string()
    }
}

/// Whether the profile is in use, rather than waiting for its guardian.
pub fn active(conn: &Connection) -> Result<bool, Refusal> {
    Ok(conn.query_row(
        "SELECT activation_state = 'active' FROM local_identity WHERE id = 1",
        [],
        |row| row.get(0),
    )?)
}

fn require_active(conn: &Connection) -> Result<(), Refusal> {
    if active(conn)? {
        Ok(())
    } else {
        Err(Refusal::AwaitingGuardian)
    }
}

/// The holder's birthdate. One that is missing or not a date is an error
/// here, because an age has to be known.
fn birthdate(conn: &Connection) -> Result<NaiveDate, Refusal> {
    let stored: Option<String> = conn.query_row(
        "SELECT birthdate FROM local_identity WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    stored
        .and_then(|date| NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok())
        .ok_or(Refusal::Unreadable)
}

/// Which of the two age rules apply today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeBand {
    /// Under [`OPPORTUNITIES_AGE`].
    Younger,
    /// Old enough for Opportunities, with a guardian's approval to apply.
    WithGuardian,
    Adult,
}

pub fn age_band(conn: &Connection, today: NaiveDate) -> Result<AgeBand, Refusal> {
    let born = birthdate(conn)?.to_string();
    Ok(if is_younger_than(&born, OPPORTUNITIES_AGE, today) {
        AgeBand::Younger
    } else if is_younger_than(&born, ADULT_AGE, today) {
        AgeBand::WithGuardian
    } else {
        AgeBand::Adult
    })
}

/// Whether the holder can act as a child's guardian: an adult by birthdate,
/// with the parent role, on a profile in use.
pub fn adult_parent(conn: &Connection, today: NaiveDate) -> Result<bool, Refusal> {
    if !active(conn)? || age_band(conn, today)? != AgeBand::Adult {
        return Ok(false);
    }
    let roles: String = conn.query_row(
        "SELECT account_roles FROM local_identity WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    Ok(crate::domain::identity::roles_from_json(&roles)
        .iter()
        .any(|role| role == "parent"))
}

/// Whether the profile may contact somebody for `purpose` on `today`.
pub fn decide(conn: &Connection, purpose: &Purpose, today: NaiveDate) -> Result<Permit, Refusal> {
    require_active(conn)?;
    match purpose {
        Purpose::Account => {}
        Purpose::Opportunities => {
            if age_band(conn, today)? == AgeBand::Younger {
                return Err(Refusal::TooYoung);
            }
        }
        Purpose::HiringReply(to) => match age_band(conn, today)? {
            AgeBand::Younger => return Err(Refusal::TooYoung),
            AgeBand::WithGuardian => {
                if !approved_application(conn, to)? && !approved_grant(conn, to)? {
                    return Err(Refusal::GuardianNeeded);
                }
            }
            AgeBand::Adult => {}
        },
        Purpose::Listing => {
            if age_band(conn, today)? != AgeBand::Adult {
                return Err(Refusal::ListingAdultsOnly);
            }
        }
        Purpose::Present(to) => {
            if crate::guardian_approval::supervised_on(conn, today)? && !approved_grant(conn, to)? {
                return Err(Refusal::GuardianNeeded);
            }
        }
    }
    Ok(Permit(()))
}

/// Leave to send an application whose content the caller has compared with
/// what the guardian approved: `approved` says that it did.
pub(crate) fn submit(
    conn: &Connection,
    approved: bool,
    today: NaiveDate,
) -> Result<SubmitPermit, Refusal> {
    require_active(conn)?;
    match age_band(conn, today)? {
        AgeBand::Younger => Err(Refusal::TooYoung),
        AgeBand::WithGuardian if !approved => Err(Refusal::GuardianNeeded),
        _ => Ok(SubmitPermit(())),
    }
}

/// [`decide`] for today, in words a command returns.
pub fn permit(conn: &Connection, purpose: &Purpose) -> Result<Permit, String> {
    Ok(decide(conn, purpose, Utc::now().date_naive())?)
}

/// [`permit`] on a profile's database job.
pub(crate) async fn permit_on(
    executor: &DatabaseExecutor,
    lease: ProfileLease,
    workload: DatabaseWorkload,
    purpose: Purpose,
) -> Result<Permit, String> {
    executor
        .execute(workload, lease, "outbound.permit", move |db| {
            permit(db.conn(), &purpose)
        })
        .await
}

/// [`permit`] for a command.
pub(crate) async fn permit_for(
    state: &crate::profile::scope::ProfileState<'_, crate::AppState>,
    purpose: Purpose,
) -> Result<Permit, String> {
    permit_on(
        &state.db_executor,
        state.profile_lease(),
        DatabaseWorkload::Learner,
        purpose,
    )
    .await
}

/// Whether the profile is in use, for work that runs without a command. A
/// profile that cannot be read counts as waiting.
pub(crate) async fn active_on(executor: &DatabaseExecutor, lease: &ProfileLease) -> bool {
    permit_on(
        executor,
        lease.clone(),
        DatabaseWorkload::Background,
        Purpose::Account,
    )
    .await
    .is_ok()
}

/// A guardian approved an application to this organisation, and it was sent
/// and not taken back.
fn approved_application(conn: &Connection, to: &Counterparty) -> Result<bool, Refusal> {
    let mut statement = conn.prepare(
        "SELECT a.org_id, o.domain, a.organisation FROM applications a \
         JOIN guardian_approval_requests g ON g.id = a.guardian_request_id \
         LEFT JOIN opportunities o ON o.id = a.opportunity_id \
         WHERE g.kind = 'application' AND g.status = 'approved' \
           AND a.state IN ('submitted', 'closed') AND a.submitted_at IS NOT NULL \
           AND rtrim(a.cloud_origin, '/') = rtrim(?1, '/')",
    )?;
    let rows = statement
        .query_map([&to.cloud], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.iter().any(|(org_id, domain, name)| {
        if let Some(wanted) = &to.org_id {
            return wanted == org_id;
        }
        match (&to.domain, domain) {
            (Some(wanted), Some(domain)) => wanted.eq_ignore_ascii_case(domain),
            _ => to.name.as_ref() == Some(name),
        }
    }))
}

/// A guardian approved a grant to this organisation, and it stands.
fn approved_grant(conn: &Connection, to: &Counterparty) -> Result<bool, Refusal> {
    // A grant does not record the organisation's id on its service.
    if to.org_id.is_some() && to.domain.is_none() && to.name.is_none() {
        return Ok(false);
    }
    Ok(conn
        .query_row(
            "SELECT 1 FROM org_grants o \
             JOIN org_grant_requests r ON r.grant_id = o.grant_id AND r.change = 'grant' \
             JOIN guardian_approval_requests g ON g.id = r.request_id \
             WHERE g.status = 'approved' AND r.state = 'done' AND o.revoked_at IS NULL \
               AND rtrim(o.cloud_url, '/') = rtrim(?1, '/') \
               AND CASE WHEN ?2 IS NOT NULL THEN lower(o.org_domain) = lower(?2) \
                        WHEN ?3 IS NOT NULL THEN o.org_name = ?3 \
                        ELSE 1 END \
             LIMIT 1",
            params![to.cloud, to.domain, to.name],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

#[cfg(test)]
impl Permit {
    /// For tests of the clients themselves.
    pub fn for_test() -> Self {
        Self(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
