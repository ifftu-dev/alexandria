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
//! | [`Purpose::TakeBack`] | yes | yes | yes |
//! | [`Purpose::Account`] | yes | yes | yes |
//! | [`Purpose::Opportunities`] | no | yes | yes |
//! | [`Purpose::HiringReply`] | no | after an approved application or grant | yes |
//! | [`Purpose::Attach`] | no | to that approved application, or with an approved grant | yes |
//! | [`Purpose::Listing`] | no | no | yes |
//! | [`Purpose::Present`] | with an approved grant | with an approved grant | yes, unless supervised |
//!
//! Only [`Purpose::TakeBack`] is also granted while the profile waits for its
//! guardian: its permit reaches nothing but the requests that end what others
//! hold ([`Permit::takes_back_only`]).
//!
//! An approval covers the organisation the guardian saw, and no other: see
//! [`Counterparty`].
//!
//! Sending an application is decided with its exact content in
//! [`crate::applications::guardian`], which holds the only other way to a
//! permit ([`SubmitPermit`]).

use chrono::{NaiveDate, Utc};
use rusqlite::Connection;

use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::identity::is_younger_than;
use crate::profile::scope::ProfileLease;

/// From this age a profile has Opportunities.
pub const OPPORTUNITIES_AGE: i32 = 16;
/// From this age an application is sent without a guardian.
pub const ADULT_AGE: i32 = 18;

/// Leave to contact an outside party. Made only by this module.
#[derive(Debug, Clone)]
pub struct Permit {
    takes_back_only: bool,
}

impl Permit {
    /// Whether it is only for ending what others hold. A client that also
    /// sends refuses everything else under it.
    pub fn takes_back_only(&self) -> bool {
        self.takes_back_only
    }
}

/// Leave to send one application with the content it was decided on.
#[derive(Debug)]
pub struct SubmitPermit(());

/// The organisation a request goes to: its service, and what is known of who
/// it is. An approval covers it on the same service when the domains are the
/// same, or when neither side has a domain and the names are the same.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counterparty {
    pub cloud: String,
    /// The domain the organisation proved it owns.
    pub domain: Option<String>,
    pub name: Option<String>,
}

impl Counterparty {
    /// An organisation at `cloud` this device cannot name. No approval covers
    /// it.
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

    /// Whether this is the organisation an approval on the same service names.
    fn is(&self, domain: Option<&str>, name: &str) -> bool {
        match (self.domain.as_deref(), domain.filter(|d| !d.is_empty())) {
            (Some(own), Some(domain)) => own.eq_ignore_ascii_case(domain),
            (None, None) => self.name.as_deref() == Some(name),
            _ => false,
        }
    }
}

/// Why something outside this device is contacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// Ending what others hold: an application withdrawn, a share stopped, a
    /// grant revoked. Nothing new is sent under it.
    TakeBack,
    /// The holder's own account: reading what a service holds or asks,
    /// ending a disclosure, push registration, status lists.
    Account,
    /// Openings, applications, interviews and offers: reading them,
    /// preparing an application, taking one back.
    Opportunities,
    /// Answering an interview or offer, or sending an interview's result.
    HiringReply(Counterparty),
    /// Adding a credential to an application opened by its private link:
    /// `application` is that application, when this device made it.
    Attach {
        application: Option<String>,
        to: Counterparty,
    },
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
    if *purpose == Purpose::TakeBack {
        return Ok(Permit {
            takes_back_only: true,
        });
    }
    require_active(conn)?;
    match purpose {
        Purpose::TakeBack | Purpose::Account => {}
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
        Purpose::Attach { application, to } => match age_band(conn, today)? {
            AgeBand::Younger => return Err(Refusal::TooYoung),
            AgeBand::WithGuardian => {
                let covered = match application {
                    Some(id) => approved_applications(conn, &to.cloud)?
                        .iter()
                        .any(|approved| approved.id == *id),
                    None => false,
                };
                if !covered && !approved_grant(conn, to)? {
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
            // An age has to be known, also where a guardian link decides.
            age_band(conn, today)?;
            if crate::guardian_approval::supervised_on(conn, today)? && !approved_grant(conn, to)? {
                return Err(Refusal::GuardianNeeded);
            }
        }
    }
    Ok(Permit {
        takes_back_only: false,
    })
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

/// An application a guardian approved, and the organisation they saw.
struct ApprovedApplication {
    id: String,
    domain: Option<String>,
    organisation: Option<String>,
}

/// The applications at `cloud` a guardian approved that were sent and not
/// taken back.
fn approved_applications(
    conn: &Connection,
    cloud: &str,
) -> Result<Vec<ApprovedApplication>, Refusal> {
    let mut statement = conn.prepare(
        "SELECT a.id, g.payload_json ->> '$.domain', g.payload_json ->> '$.organisation' \
         FROM applications a JOIN guardian_approval_requests g ON g.id = a.guardian_request_id \
         WHERE g.kind = 'application' AND g.status = 'approved' \
           AND a.state IN ('submitted', 'closed') AND a.submitted_at IS NOT NULL \
           AND rtrim(a.cloud_origin, '/') = rtrim(?1, '/')",
    )?;
    let rows = statement.query_map([cloud], |row| {
        Ok(ApprovedApplication {
            id: row.get(0)?,
            domain: row.get(1)?,
            organisation: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn approved_application(conn: &Connection, to: &Counterparty) -> Result<bool, Refusal> {
    Ok(approved_applications(conn, &to.cloud)?.iter().any(|a| {
        a.organisation
            .as_deref()
            .is_some_and(|name| to.is(a.domain.as_deref(), name))
    }))
}

/// A guardian approved a grant to this organisation, and it stands.
fn approved_grant(conn: &Connection, to: &Counterparty) -> Result<bool, Refusal> {
    let mut statement = conn.prepare(
        "SELECT o.org_domain, o.org_name FROM org_grants o \
         JOIN org_grant_requests r ON r.grant_id = o.grant_id AND r.change = 'grant' \
         JOIN guardian_approval_requests g ON g.id = r.request_id \
         WHERE g.status = 'approved' AND r.state = 'done' AND o.revoked_at IS NULL \
           AND rtrim(o.cloud_url, '/') = rtrim(?1, '/')",
    )?;
    let granted = statement
        .query_map([&to.cloud], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(granted
        .iter()
        .any(|(domain, name)| to.is(Some(domain), name)))
}

#[cfg(test)]
impl Permit {
    /// For tests of the clients themselves.
    pub fn for_test() -> Self {
        Self {
            takes_back_only: false,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
