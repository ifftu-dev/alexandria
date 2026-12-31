//! Sending an application from a learner aged 16 or 17: a guardian allows
//! its exact content first.
//!
//! [`prepare`] decides, in one database job, whether an application may be
//! sent now with the content it holds. For an adult it may. For a learner
//! aged 16 or 17 it may once a guardian allowed that content; otherwise it
//! asks, and the application waits ([`ApplicationState::AwaitingGuardian`]).
//! What was asked is bound to a digest of everything that will be sent, so an
//! edit, another credential, another share length or a newer version of the
//! opening needs a new request ([`review`], [`reopen`]). The same job that
//! decides also records that the application is being sent, so its content
//! stays as decided until the outcome is known. [`settled`] runs when the
//! request settles: a decline, cancellation or expiry leaves the draft, and a
//! withdrawal after submission withdraws the application like the learner's own
//! withdrawal. When the approval ends while the application is being sent,
//! [`sent`] withdraws it once Cloud is found to have it. Nothing about the
//! guardian or the holder's age is sent.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::store::{self, Held, HeldShare};
use crate::domain::application::{ApplicationState, SharePhase};
use crate::guardian_approval::{
    self as approval, ApplicationAsk, ApplicationCredentialAsk, ApprovalPayload,
    GuardianRequestKind, GuardianRequestStatus, WardApproval,
};
use crate::outbound::{self, AgeBand, Purpose, SubmitPermit};

/// An application that may be sent, with exactly what will be sent.
pub(super) struct Ready {
    pub held: Held,
    pub staged: Vec<HeldShare>,
    pub permit: SubmitPermit,
    /// The submission recorded for it.
    pub key: Uuid,
    /// A guardian allowed this content.
    pub approved: bool,
}

impl Ready {
    /// Records the submission in the job that decided it.
    fn begin(
        conn: &Connection,
        held: Held,
        staged: Vec<HeldShare>,
        permit: SubmitPermit,
        approved: bool,
    ) -> Result<Submission, String> {
        let key = Uuid::new_v4();
        store::begin_submission(conn, &held.application.id, &key.to_string())?;
        Ok(Submission::Send(Box::new(Self {
            held,
            staged,
            permit,
            key,
            approved,
        })))
    }
}

pub(super) enum Submission {
    Send(Box<Ready>),
    /// A guardian has been asked and has not answered.
    Waiting,
}

fn db(error: rusqlite::Error) -> String {
    error.to_string()
}

fn staged(conn: &Connection, id: &str) -> Result<Vec<HeldShare>, String> {
    Ok(store::shares(conn, id)?
        .into_iter()
        .filter(|s| s.share.phase == SharePhase::Staged)
        .collect())
}

/// What this device holds of the opening an application answers.
struct Opening {
    version: String,
    domain: Option<String>,
    verification_level: Option<String>,
    pay_range: String,
    pay_basis: Option<String>,
    closes_at: Option<String>,
}

fn opening(conn: &Connection, id: &str) -> Result<Option<Opening>, String> {
    conn.query_row(
        "SELECT version_id, domain, verification_level, \
                COALESCE(details_json ->> '$.pay_range', ''), \
                details_json ->> '$.pay_basis', details_json ->> '$.closes_at' \
         FROM opportunities WHERE id = ?1",
        [id],
        |row| {
            Ok(Opening {
                version: row.get(0)?,
                domain: row.get(1)?,
                verification_level: row.get(2)?,
                pay_range: row.get(3)?,
                pay_basis: row.get(4)?,
                closes_at: row.get(5)?,
            })
        },
    )
    .optional()
    .map_err(db)
}

/// What the guardian sees of the application as it stands, and when asking
/// about it lapses.
fn ask_for(
    conn: &Connection,
    held: &Held,
    staged: &[HeldShare],
    now: DateTime<Utc>,
) -> Result<(ApplicationAsk, Option<String>), String> {
    let application = &held.application;
    let opening = match &application.opportunity_id {
        Some(id) => opening(conn, id)?,
        None => None,
    };
    let view = super::employer_view(&store::detail(conn, &application.id)?);
    let mut content = blake3::Hasher::new();
    let mut add = |part: &str| {
        content.update(&(part.len() as u64).to_le_bytes());
        content.update(part.as_bytes());
    };
    add(&application.cloud_origin);
    add(&application.org_id);
    add(&application.listing_id);
    add(&serde_json::to_string(&held.form).map_err(|e| e.to_string())?);
    let mut credentials = Vec::new();
    for share in staged {
        let id = &share.share.credential_id;
        let (name, issuer, body): (String, String, String) = conn
            .query_row(
                "SELECT COALESCE(s.name, c.credential_type), c.issuer_did, c.signed_vc_json \
                 FROM credentials c LEFT JOIN skills s ON s.id = c.skill_id WHERE c.id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(db)?
            .ok_or(super::errors::CREDENTIAL)?;
        add(id);
        add(share.remote_id.as_deref().unwrap_or_default());
        add(&body);
        credentials.push(ApplicationCredentialAsk {
            credential_id: id.clone(),
            name,
            issuer,
            decision: share.share.decision.clone(),
        });
    }
    let expires_at = opening
        .as_ref()
        .and_then(|o| o.closes_at.clone())
        .filter(|at| DateTime::parse_from_rfc3339(at).is_ok_and(|at| at.with_timezone(&Utc) > now));
    let ask = ApplicationAsk {
        title: application.title.clone(),
        organisation: application.organisation.clone(),
        domain: opening.as_ref().and_then(|o| o.domain.clone()),
        verification_level: opening.as_ref().and_then(|o| o.verification_level.clone()),
        pay_range: opening
            .as_ref()
            .map(|o| o.pay_range.clone())
            .unwrap_or_default(),
        pay_basis: opening.as_ref().and_then(|o| o.pay_basis.clone()),
        opening_version: opening
            .map(|o| o.version)
            .filter(|version| !version.is_empty())
            .or_else(|| application.version_id.clone()),
        display_name: view.display_name,
        email: view.email,
        summary: view.summary,
        answers: view.answers,
        credentials,
        share_days: view.share_days,
        content_digest: content.finalize().to_hex().to_string(),
    };
    Ok((ask, expires_at))
}

fn set_waiting(conn: &Connection, id: &str, request_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE applications SET state = 'awaiting_guardian', guardian_request_id = ?2 \
         WHERE id = ?1 AND state IN ('draft', 'awaiting_guardian')",
        params![id, request_id],
    )
    .map_err(db)?;
    Ok(())
}

/// Whether the application may be sent as it stands, recorded as being sent
/// when it may. Asks the guardians when the learner is 16 or 17 and nobody
/// allowed this content.
pub(super) fn prepare(
    conn: &Connection,
    id: &str,
    now: DateTime<Utc>,
) -> Result<Submission, String> {
    crate::db::with_transaction(conn, || decide(conn, id, now))
}

fn decide(conn: &Connection, id: &str, now: DateTime<Utc>) -> Result<Submission, String> {
    let held = store::held(conn, id, &Purpose::Opportunities)?;
    super::require(
        &held,
        &[ApplicationState::Draft, ApplicationState::AwaitingGuardian],
    )?;
    let staged = staged(conn, id)?;
    let today = now.date_naive();
    if outbound::age_band(conn, today)? == AgeBand::Adult {
        let permit = outbound::submit(conn, false, today)?;
        reopen(conn, id, now)?;
        return Ready::begin(conn, held, staged, permit, false);
    }
    approval::expire_due(conn, now).map_err(|e| e.to_string())?;
    let (ask, expires_at) = ask_for(conn, &held, &staged, now)?;
    let payload = ApprovalPayload::Application(ask);
    let binding = approval::binding_of(&payload).map_err(|e| e.to_string())?;
    let kind = GuardianRequestKind::Application;
    let found = approval::latest(conn, kind, id, Some(&binding)).map_err(|e| e.to_string())?;
    match found {
        Some(request) if request.status == GuardianRequestStatus::Approved => {
            set_waiting(conn, id, &request.id)?;
            let permit = outbound::submit(conn, true, today)?;
            Ready::begin(conn, held, staged, permit, true)
        }
        Some(request) if request.status == GuardianRequestStatus::Pending => {
            set_waiting(conn, id, &request.id)?;
            Ok(Submission::Waiting)
        }
        _ => {
            reopen(conn, id, now)?;
            let asked =
                approval::ask(conn, id, payload, expires_at, now).map_err(|e| e.to_string())?;
            set_waiting(conn, id, &asked.id)?;
            Ok(Submission::Waiting)
        }
    }
}

fn request_of(conn: &Connection, id: &str) -> Result<Option<WardApproval>, String> {
    let request_id: Option<String> = conn
        .query_row(
            "SELECT guardian_request_id FROM applications WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db)?
        .flatten();
    match request_id {
        Some(request_id) => approval::request_by_id(conn, &request_id).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}

/// Makes a waiting application a draft again, taking back a request nobody
/// answered. Does nothing to one that is not waiting.
pub(super) fn reopen(conn: &Connection, id: &str, now: DateTime<Utc>) -> Result<(), String> {
    let waiting: bool = conn
        .query_row(
            "SELECT state = 'awaiting_guardian' FROM applications WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .map_err(db)?;
    if !waiting {
        return Ok(());
    }
    if let Some(request) = request_of(conn, id)? {
        if request.status == GuardianRequestStatus::Pending {
            approval::cancel(conn, &request.id, now).map_err(|e| e.to_string())?;
        }
    }
    conn.execute(
        "UPDATE applications SET state = 'draft', guardian_request_id = NULL \
         WHERE id = ?1 AND state = 'awaiting_guardian'",
        [id],
    )
    .map_err(db)?;
    Ok(())
}

/// Looks at every waiting application again (or only `only`): one whose
/// content or opening changed, or whose request ended, is a draft again.
/// Answers the ones a guardian allowed, for the caller to send.
pub(super) fn review(
    conn: &Connection,
    only: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Vec<String>, String> {
    approval::expire_due(conn, now).map_err(|e| e.to_string())?;
    let ids: Vec<String> = conn
        .prepare(
            "SELECT id FROM applications WHERE state = 'awaiting_guardian' \
             AND submit_key IS NULL AND (?1 IS NULL OR id = ?1) ORDER BY created_at, id",
        )
        .and_then(|mut s| s.query_map([only], |row| row.get(0))?.collect())
        .map_err(db)?;
    let mut allowed = Vec::new();
    for id in ids {
        let held = store::held(conn, &id, &Purpose::Opportunities)?;
        let current = staged(conn, &id)
            .and_then(|staged| ask_for(conn, &held, &staged, now))
            .map(|(ask, _)| ApprovalPayload::Application(ask));
        let request = request_of(conn, &id)?;
        match (current, request) {
            (Ok(current), Some(request)) if current == request.payload => match request.status {
                GuardianRequestStatus::Approved => allowed.push(id),
                GuardianRequestStatus::Pending => {}
                _ => reopen(conn, &id, now)?,
            },
            _ => reopen(conn, &id, now)?,
        }
    }
    Ok(allowed)
}

fn withdraw_sent(conn: &Connection, id: &str) -> Result<(), String> {
    let revision: Option<i64> = conn
        .query_row(
            "SELECT revision FROM applications WHERE id = ?1 AND state = 'submitted'",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db)?;
    match revision {
        Some(revision) => store::mark_withdraw_pending(
            conn,
            id,
            &Uuid::new_v4().to_string(),
            revision,
            &crate::clock::now_rfc3339(),
        ),
        None => Ok(()),
    }
}

/// Whether a submission of the application still stands: its approval does,
/// or an adult sent it without one.
fn stands(conn: &Connection, id: &str, now: DateTime<Utc>) -> Result<bool, String> {
    Ok(match request_of(conn, id)?.map(|request| request.status) {
        Some(GuardianRequestStatus::Approved) => true,
        Some(GuardianRequestStatus::Withdrawn) => false,
        _ => outbound::age_band(conn, now.date_naive())? == AgeBand::Adult,
    })
}

/// After Cloud was found to have a submission: withdraws it when it no
/// longer stands.
pub(super) fn sent(conn: &Connection, id: &str, now: DateTime<Utc>) -> Result<(), String> {
    if stands(conn, id, now)? {
        Ok(())
    } else {
        withdraw_sent(conn, id)
    }
}

/// After Cloud was found not to have a submission: it may be edited or sent
/// again, and is a draft unless it still waits for or has its approval.
pub(super) fn not_sent(conn: &Connection, id: &str) -> Result<(), String> {
    store::end_submission(conn, id)?;
    let waits = request_of(conn, id)?.is_some_and(|request| {
        matches!(
            request.status,
            GuardianRequestStatus::Approved | GuardianRequestStatus::Pending
        )
    });
    if !waits {
        conn.execute(
            "UPDATE applications SET state = 'draft' \
             WHERE id = ?1 AND state = 'awaiting_guardian'",
            [id],
        )
        .map_err(db)?;
    }
    Ok(())
}

/// After Cloud was found to have ended an application before it was sent:
/// nothing waits any more, and a request nobody answered is taken back. One
/// the learner is withdrawing keeps that state until Cloud acknowledges it.
pub(super) fn ended(
    conn: &Connection,
    id: &str,
    state: ApplicationState,
    revision: Option<i64>,
    now: DateTime<Utc>,
) -> Result<(), String> {
    crate::db::with_transaction(conn, || {
        store::end_submission(conn, id)?;
        reopen(conn, id, now)?;
        let unsent: bool = conn
            .query_row(
                "SELECT state = 'draft' FROM applications WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .map_err(db)?;
        if !unsent {
            return Ok(());
        }
        let at = crate::clock::now_rfc3339();
        match state {
            ApplicationState::Withdrawn => store::mark_withdrawn(conn, id, revision, &at),
            _ => store::set_synced(
                conn,
                id,
                ApplicationState::Closed,
                ("closed", ""),
                None,
                &[],
                &at,
            ),
        }
    })
}

/// The request settled; runs in the transaction that settles it. Sending an
/// allowed application and an owed withdrawal belong to the next pass, which
/// also finds out what became of one being sent.
pub(crate) fn settled(conn: &Connection, request: &WardApproval) -> Result<(), String> {
    let theirs: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM applications \
                            WHERE id = ?1 AND guardian_request_id = ?2)",
            [&request.subject, &request.id],
            |row| row.get(0),
        )
        .map_err(db)?;
    if !theirs {
        return Ok(());
    }
    match request.status {
        GuardianRequestStatus::Pending | GuardianRequestStatus::Approved => Ok(()),
        ended => {
            conn.execute(
                "UPDATE applications SET state = 'draft' \
                 WHERE id = ?1 AND state = 'awaiting_guardian' AND submit_key IS NULL",
                [&request.subject],
            )
            .map_err(db)?;
            if ended == GuardianRequestStatus::Withdrawn {
                withdraw_sent(conn, &request.subject)?;
            }
            Ok(())
        }
    }
}
