// SPDX-License-Identifier: AGPL-3.0-or-later
//! Guardian approval: one queue for every kind of request a supervised
//! profile makes. A remote model connection, a record destination, an
//! organisation grant and an application from a learner under 18 all wait for
//! a linked guardian's Allow, given on the guardian's own device, and behave
//! the same: notifications, several guardians, withdrawal.
//!
//! - **Who is supervised** ([`supervised`]): the holder is a minor by
//!   birthdate, or the profile has an active guardian link as a ward.
//! - **Ward side.** [`ask`] queues a request; it travels sealed over the
//!   guardian link on the next guardian sync ([`outgoing`], [`mark_sent`]),
//!   to every active guardian link. [`apply_answer`] applies an answer that
//!   arrives: only to a pending request with the same binding (a model
//!   connection's endpoint, else a digest of the exact payload the guardian
//!   saw), only before it expires. The first answer applied settles it; the
//!   other guardians hear that it was answered. A guardian can withdraw an
//!   allowed request, and [`guardian_left`] does so for what they allowed
//!   and has not happened yet when their link ends. [`cancel`] takes back a
//!   pending one.
//! - **Guardian side.** [`receive_request`] and [`receive_update`] store
//!   what the ward sends; [`answer`] records Allow, Don't allow or Withdraw
//!   until [`undelivered`] / [`mark_delivered`] report it reached the ward.
//! - **Kinds end things.** When a request settles, its kind finishes the job
//!   on the ward's device ([`hooks`]): nothing for a model connection (the
//!   rules in `crate::ai_access` read the queue), adding or removing a
//!   destination, signing or revoking a grant, sending or withdrawing an
//!   application.
//! - **Notifications.** A new request raises one on the guardian's device;
//!   an answer or a withdrawal one on the ward's. Local only, once each.
//!
//! The tables never device-sync; the only transport is the sealed guardian
//! link (`crate::p2p::guardian`).

pub mod grants;
mod hooks;
#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

pub use crate::domain::guardian_approval::*;
use crate::notifications::NewNotification;

/// Why a guardian approval operation failed. Displays as `code: detail`.
#[derive(Debug, thiserror::Error)]
pub enum ApprovalError {
    /// A request needs a linked guardian to answer it.
    #[error("no_guardian: link a guardian first; they answer requests on their own device")]
    NoGuardian,
    #[error("not_found: this request is no longer available")]
    NotFound,
    /// A payload out of bounds, or an answer that does not fit the request.
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("database: {0}")]
    Database(String),
}

impl From<rusqlite::Error> for ApprovalError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<serde_json::Error> for ApprovalError {
    fn from(error: serde_json::Error) -> Self {
        Self::Database(error.to_string())
    }
}

/// Emitted to the webview when a request changed here over the guardian
/// link (arrived, settled, or an answer applied), notifications on or off.
pub const EVENT_CHANGED: &str = "guardian-approvals:changed";

/// Tells the webview a request changed under `session`, unless a lock or
/// profile switch came in between.
pub fn announce_changed<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    session: &crate::profile::scope::ProfileSession,
) {
    use tauri::{Emitter, Manager};
    let Some(state) = app.try_state::<crate::AppState>() else {
        return;
    };
    let Some(announcement) = crate::notifications::announcement(&state, session) else {
        return;
    };
    if let Err(error) = app.emit(
        EVENT_CHANGED,
        serde_json::json!({ "session": announcement.session }),
    ) {
        log::debug!("guardian approval: emit failed: {error}");
    }
}

/// Most requests or updates one guardian sync sends on one link.
pub const SYNC_BATCH: u32 = 20;

/// Whether the profile is supervised: its holder is a minor by birthdate,
/// or a guardian link to it is active. Record destinations and organisation
/// grants on such a profile go through its guardian.
pub fn supervised(conn: &Connection) -> rusqlite::Result<bool> {
    supervised_on(conn, Utc::now().date_naive())
}

/// [`supervised`] as of `today`.
pub fn supervised_on(conn: &Connection, today: chrono::NaiveDate) -> rusqlite::Result<bool> {
    let (birthdate, ward): (Option<String>, bool) = conn.query_row(
        "SELECT (SELECT birthdate FROM local_identity WHERE id = 1), \
                EXISTS (SELECT 1 FROM guardian_links WHERE side = 'ward' AND status = 'active')",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let minor = birthdate
        .as_deref()
        .is_some_and(|birthdate| crate::domain::identity::is_minor(birthdate, today));
    Ok(minor || ward)
}

fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn expired(expires_at: Option<&str>, now: DateTime<Utc>) -> bool {
    expires_at
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .is_some_and(|at| at.with_timezone(&Utc) <= now)
}

/// What an answer to `payload` is bound to: a model connection's endpoint,
/// as approvals always were, else a digest of the exact payload, so any
/// change to what the guardian saw needs a new request.
pub fn binding_of(payload: &ApprovalPayload) -> Result<String, ApprovalError> {
    Ok(match payload {
        ApprovalPayload::AiConnection { endpoint, .. } => endpoint.clone(),
        other => blake3::hash(&serde_json::to_vec(other)?)
            .to_hex()
            .to_string(),
    })
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max
}

fn bounded_titles(titles: &[String]) -> bool {
    titles.len() <= 64 && titles.iter().all(|title| bounded(title, 200))
}

/// The bounds both sides hold a request to, so a ward never asks what its
/// guardian would refuse to store.
pub fn check(request: &ApprovalRequest) -> Result<(), ApprovalError> {
    let out = |what: &str| Err(ApprovalError::Invalid(format!("{what} out of bounds")));
    if !bounded(&request.request_id, 64) || !bounded(&request.binding, 2048) {
        return out("request");
    }
    if !bounded(&request.requested_at, 64)
        || request
            .expires_at
            .as_deref()
            .is_some_and(|at| !bounded(at, 64))
    {
        return out("request times");
    }
    match &request.payload {
        ApprovalPayload::AiConnection {
            connection_name,
            endpoint,
            model,
        } => {
            if !bounded(connection_name, 200) || !bounded(endpoint, 2048) || !bounded(model, 200) {
                return out("model connection");
            }
        }
        ApprovalPayload::RecordDestination(ask) => {
            if !bounded(&ask.endpoint, 2048)
                || !bounded(&ask.location, 32)
                || !bounded(&ask.identifier, 32)
                || !bounded(&ask.actor_name, 512)
                || !bounded_titles(&ask.course_titles)
            {
                return out("record destination");
            }
        }
        ApprovalPayload::OrgGrant(ask) => {
            let skills_ok = ask.skills.len() <= 64
                && ask
                    .skills
                    .iter()
                    .all(|skill| bounded(&skill.name, 200) && skill.bloom_level.len() <= 64);
            let records_ok = ask.records.as_ref().is_none_or(|records| {
                bounded_titles(&records.course_titles)
                    && bounded(&records.identifier, 32)
                    && records
                        .proposed_home_page
                        .as_deref()
                        .is_none_or(|page| bounded(page, 2048))
            });
            if !bounded(&ask.organisation, 200)
                || !bounded(&ask.domain, 253)
                || ask.purpose.len() > 2000
                || !skills_ok
                || !records_ok
            {
                return out("organisation grant");
            }
        }
        ApprovalPayload::Application(ask) => {
            let answers_ok = ask.answers.len() <= 64
                && ask
                    .answers
                    .iter()
                    .all(|a| bounded(&a.label, 2000) && bounded(&a.answer, 32 * 1024));
            let credentials_ok = ask.credentials.len() <= 64
                && ask.credentials.iter().all(|c| {
                    bounded(&c.credential_id, 2048)
                        && bounded(&c.name, 500)
                        && bounded(&c.issuer, 2048)
                        && c.decision.as_deref().is_none_or(|d| bounded(d, 32))
                });
            let optional = |value: &Option<String>, max| {
                value.as_deref().is_none_or(|value| bounded(value, max))
            };
            if !bounded(&ask.title, 1000)
                || !bounded(&ask.organisation, 1000)
                || !optional(&ask.domain, 253)
                || !optional(&ask.verification_level, 32)
                || ask.pay_range.len() > 4000
                || !optional(&ask.pay_basis, 32)
                || !optional(&ask.opening_version, 64)
                || ask.display_name.len() > 1000
                || ask.email.len() > 1000
                || ask.summary.len() > 32 * 1024
                || !bounded(&ask.content_digest, 128)
                || !answers_ok
                || !credentials_ok
                || serde_json::to_vec(ask)?.len() > 256 * 1024
            {
                return out("application");
            }
        }
    }
    Ok(())
}

// ─── the ward's side ─────────────────────────────────────────────────────

const WARD_COLUMNS: &str = "id, kind, subject, payload_json, status, requested_at, expires_at, \
                            decided_at, decided_by_name, note, dismissed";

fn ward_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WardApproval> {
    let json: String = row.get(3)?;
    Ok(WardApproval {
        id: row.get(0)?,
        kind: stored(row, 1, GuardianRequestKind::parse)?,
        subject: row.get(2)?,
        payload: serde_json::from_str(&json).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, e.into())
        })?,
        status: stored(row, 4, GuardianRequestStatus::parse)?,
        requested_at: row.get(5)?,
        expires_at: row.get(6)?,
        decided_at: row.get(7)?,
        decided_by_name: row.get(8)?,
        note: row.get(9)?,
        dismissed: row.get(10)?,
    })
}

/// A vocabulary column. A value this build does not know fails the read
/// rather than reaching the interface as free text.
fn stored<T>(
    row: &rusqlite::Row<'_>,
    index: usize,
    parse: fn(&str) -> Option<T>,
) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    parse(&text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("unknown guardian approval value {text:?}").into(),
        )
    })
}

/// Whether the profile has a guardian who can answer.
pub fn has_guardian(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM guardian_links WHERE side = 'ward' AND status = 'active')",
        [],
        |row| row.get(0),
    )
}

/// Asks the profile's guardians to allow `payload`, about `subject` on this
/// device. The request goes to every active guardian link on the next
/// guardian sync. Refused with [`ApprovalError::NoGuardian`] when there is
/// nobody to ask.
pub fn ask(
    conn: &Connection,
    subject: &str,
    payload: ApprovalPayload,
    expires_at: Option<String>,
    now: DateTime<Utc>,
) -> Result<WardApproval, ApprovalError> {
    if !has_guardian(conn)? {
        return Err(ApprovalError::NoGuardian);
    }
    let request = ApprovalRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        binding: binding_of(&payload)?,
        requested_at: timestamp(now),
        expires_at,
        payload,
    };
    check(&request)?;
    conn.execute(
        "INSERT INTO guardian_approval_requests \
         (id, kind, subject, payload_json, binding, status, expires_at, requested_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7)",
        params![
            request.request_id,
            request.payload.kind().as_str(),
            subject,
            serde_json::to_string(&request.payload)?,
            request.binding,
            request.expires_at,
            request.requested_at,
        ],
    )?;
    request_by_id(conn, &request.request_id)?.ok_or(ApprovalError::NotFound)
}

/// Every request this profile made, newest first.
pub fn requests(conn: &Connection) -> Result<Vec<WardApproval>, ApprovalError> {
    let mut statement = conn.prepare(&format!(
        "SELECT {WARD_COLUMNS} FROM guardian_approval_requests \
         ORDER BY requested_at DESC, id"
    ))?;
    let rows = statement.query_map([], ward_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One request.
pub fn request_by_id(conn: &Connection, id: &str) -> Result<Option<WardApproval>, ApprovalError> {
    Ok(conn
        .query_row(
            &format!("SELECT {WARD_COLUMNS} FROM guardian_approval_requests WHERE id = ?1"),
            [id],
            ward_row,
        )
        .optional()?)
}

/// The latest request of `kind` about `subject`, if its binding is
/// `binding` when one is given.
pub fn latest(
    conn: &Connection,
    kind: GuardianRequestKind,
    subject: &str,
    binding: Option<&str>,
) -> Result<Option<WardApproval>, ApprovalError> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {WARD_COLUMNS} FROM guardian_approval_requests \
                 WHERE kind = ?1 AND subject = ?2 AND (?3 IS NULL OR binding = ?3) \
                 ORDER BY requested_at DESC, rowid DESC LIMIT 1"
            ),
            params![kind.as_str(), subject, binding],
            ward_row,
        )
        .optional()?)
}

/// Settles a request and lets its kind finish the job. `by` is the link
/// that answered or withdrew it and that guardian's name.
fn settle(
    conn: &Connection,
    request: &WardApproval,
    status: GuardianRequestStatus,
    by: Option<&str>,
    note: Option<&str>,
    now: DateTime<Utc>,
) -> Result<WardApproval, ApprovalError> {
    let by_name: Option<String> = match by {
        Some(link_id) => conn
            .query_row(
                "SELECT peer_display_name FROM guardian_links WHERE id = ?1",
                [link_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten(),
        None => None,
    };
    conn.execute(
        "UPDATE guardian_approval_requests \
            SET status = ?2, decided_at = ?3, \
                decided_by_link = COALESCE(?4, decided_by_link), \
                decided_by_name = CASE WHEN ?4 IS NULL THEN decided_by_name ELSE ?5 END, \
                note = COALESCE(?6, note), dismissed = 0 \
          WHERE id = ?1",
        params![
            request.id,
            status.as_str(),
            timestamp(now),
            by,
            by_name,
            note
        ],
    )?;
    let settled = request_by_id(conn, &request.id)?.ok_or(ApprovalError::NotFound)?;
    hooks::settled(conn, &settled)?;
    Ok(settled)
}

/// A guardian's link ended: what they allowed and has not been sent or added
/// yet is taken back, so it needs asking again. What was already done under
/// their approval stays as it is.
pub(crate) fn guardian_left(
    conn: &Connection,
    link_id: &str,
    now: DateTime<Utc>,
) -> Result<(), ApprovalError> {
    let undone: Vec<String> = conn
        .prepare(
            "SELECT r.id FROM guardian_approval_requests r \
             WHERE r.status = 'approved' AND r.decided_by_link = ?1 AND ( \
                 EXISTS (SELECT 1 FROM applications a \
                         WHERE a.guardian_request_id = r.id AND a.state = 'awaiting_guardian') \
                 OR EXISTS (SELECT 1 FROM org_grant_requests g \
                            WHERE g.request_id = r.id AND g.state = 'allowed') \
                 OR EXISTS (SELECT 1 FROM record_destination_requests d \
                            WHERE d.request_id = r.id AND d.state = 'adding')) \
             ORDER BY r.requested_at, r.id",
        )?
        .query_map([link_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    crate::db::with_typed_transaction(conn, || {
        for id in &undone {
            let request = request_by_id(conn, id)?.ok_or(ApprovalError::NotFound)?;
            settle(
                conn,
                &request,
                GuardianRequestStatus::Withdrawn,
                Some(link_id),
                None,
                now,
            )?;
        }
        Ok(())
    })
}

/// The ward takes back a request nobody has answered. Its kind deletes what
/// was pending; the guardians hear on the next sync.
pub fn cancel(
    conn: &Connection,
    id: &str,
    now: DateTime<Utc>,
) -> Result<WardApproval, ApprovalError> {
    let request = request_by_id(conn, id)?.ok_or(ApprovalError::NotFound)?;
    if request.status != GuardianRequestStatus::Pending {
        return Err(ApprovalError::NotFound);
    }
    crate::db::with_typed_transaction(conn, || {
        settle(
            conn,
            &request,
            GuardianRequestStatus::Cancelled,
            None,
            None,
            now,
        )
    })
}

/// The ward dismissed the notice of how a request ended.
pub fn dismiss(conn: &Connection, id: &str) -> Result<(), ApprovalError> {
    let changed = conn.execute(
        "UPDATE guardian_approval_requests SET dismissed = 1 \
         WHERE id = ?1 AND status != 'pending'",
        [id],
    )?;
    if changed == 0 {
        return Err(ApprovalError::NotFound);
    }
    Ok(())
}

/// Marks pending requests past their expiry expired. Returns how many.
pub fn expire_due(conn: &Connection, now: DateTime<Utc>) -> Result<usize, ApprovalError> {
    let due: Vec<WardApproval> = requests(conn)?
        .into_iter()
        .filter(|r| {
            r.status == GuardianRequestStatus::Pending && expired(r.expires_at.as_deref(), now)
        })
        .collect();
    for request in &due {
        crate::db::with_typed_transaction(conn, || {
            settle(
                conn,
                request,
                GuardianRequestStatus::Expired,
                None,
                None,
                now,
            )
        })?;
    }
    Ok(due.len())
}

/// What the ward sends one guardian link on a sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outgoing {
    Request(Box<ApprovalRequest>),
    Update(ApprovalUpdate),
}

impl Outgoing {
    pub fn request_id(&self) -> &str {
        match self {
            Self::Request(request) => &request.request_id,
            Self::Update(update) => &update.request_id,
        }
    }

    /// The status the link will know once it acknowledges this.
    pub fn status(&self) -> GuardianRequestStatus {
        match self {
            Self::Request(_) => GuardianRequestStatus::Pending,
            Self::Update(update) => update.status,
        }
    }
}

/// A delivery status no request has: the link sent an answer that did not
/// apply, so it is told how the request stands, whatever that is.
const UNTOLD: &str = "untold";

/// What `link_id` has not heard yet: pending requests it was never sent,
/// and requests it holds whose status is not what it believes (settled
/// since, or still pending after an answer of its own that did not apply).
/// Oldest first, at most [`SYNC_BATCH`].
pub fn outgoing(conn: &Connection, link_id: &str) -> Result<Vec<Outgoing>, ApprovalError> {
    expire_due(conn, Utc::now())?;
    let mut statement = conn.prepare(
        "SELECT r.id, r.binding, r.requested_at, r.expires_at, r.payload_json, r.status, \
                r.decided_by_link, r.decided_by_name, d.status IS NOT NULL \
           FROM guardian_approval_requests r \
           LEFT JOIN guardian_approval_deliveries d ON d.request_id = r.id AND d.link_id = ?1 \
          WHERE d.status IS NULL AND r.status = 'pending' \
             OR d.status IS NOT NULL AND d.status != r.status \
          ORDER BY r.requested_at, r.id LIMIT ?2",
    )?;
    let rows = statement.query_map(params![link_id, SYNC_BATCH], |row| {
        let status: String = row.get(5)?;
        let decided_by: Option<String> = row.get(6)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            status,
            decided_by,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, bool>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, binding, requested_at, expires_at, json, status, decided_by, by_name, held) = row?;
        let status = GuardianRequestStatus::parse(&status)
            .ok_or_else(|| ApprovalError::Database(format!("unknown status {status:?}")))?;
        out.push(if !held {
            Outgoing::Request(Box::new(ApprovalRequest {
                request_id: id,
                binding,
                requested_at,
                expires_at,
                payload: serde_json::from_str(&json)?,
            }))
        } else {
            let by_you = decided_by.as_deref() == Some(link_id);
            let answered = matches!(
                status,
                GuardianRequestStatus::Approved
                    | GuardianRequestStatus::Declined
                    | GuardianRequestStatus::Withdrawn
            );
            Outgoing::Update(ApprovalUpdate {
                request_id: id,
                status,
                by_you,
                by_name: if answered && !by_you { by_name } else { None },
            })
        });
    }
    Ok(out)
}

/// `link_id` acknowledged a request or update: it now knows `status`.
pub fn mark_sent(
    conn: &Connection,
    link_id: &str,
    request_id: &str,
    status: GuardianRequestStatus,
) -> Result<(), ApprovalError> {
    conn.execute(
        "INSERT INTO guardian_approval_deliveries (request_id, link_id, status) VALUES (?1, ?2, ?3) \
         ON CONFLICT(request_id, link_id) DO UPDATE SET status = excluded.status",
        params![request_id, link_id, status.as_str()],
    )?;
    Ok(())
}

/// What the guardian who answered believes the request's status now is.
fn believed(answer: GuardianAnswer) -> GuardianRequestStatus {
    match answer {
        GuardianAnswer::Allow => GuardianRequestStatus::Approved,
        GuardianAnswer::Decline => GuardianRequestStatus::Declined,
        GuardianAnswer::Withdraw => GuardianRequestStatus::Withdrawn,
    }
}

/// Applies a guardian's answer arriving on `link_id` (already authenticated
/// as one of this profile's guardian links). Allow and Don't allow apply
/// only to a pending, unexpired request with the same binding; Withdraw
/// only to an allowed one. An answer that does not apply changes nothing
/// but what that guardian is told on the next sync: how the request stands,
/// even if that is still pending (its Allow withdrawn before it arrived) or
/// the same answer given by another guardian. Returns the notification to
/// raise, if the answer applied.
pub fn apply_answer(
    conn: &Connection,
    link_id: &str,
    answer: &ApprovalAnswer,
    now: DateTime<Utc>,
) -> Result<Option<NewNotification>, ApprovalError> {
    let Some(request) = request_by_id(conn, &answer.request_id)? else {
        return Err(ApprovalError::NotFound);
    };
    let binding: String = conn.query_row(
        "SELECT binding FROM guardian_approval_requests WHERE id = ?1",
        [&request.id],
        |row| row.get(0),
    )?;
    if binding != answer.binding {
        return Err(ApprovalError::Invalid(
            "the answer is for a different request".into(),
        ));
    }
    crate::db::with_typed_transaction(conn, || {
        let settled = match (answer.answer, request.status) {
            (GuardianAnswer::Allow | GuardianAnswer::Decline, GuardianRequestStatus::Pending)
                if expired(request.expires_at.as_deref(), now) =>
            {
                let note =
                    (answer.answer == GuardianAnswer::Allow).then_some("allowed_after_expiry");
                settle(
                    conn,
                    &request,
                    GuardianRequestStatus::Expired,
                    None,
                    note,
                    now,
                )?;
                None
            }
            (GuardianAnswer::Allow, GuardianRequestStatus::Pending) => Some(settle(
                conn,
                &request,
                GuardianRequestStatus::Approved,
                Some(link_id),
                None,
                now,
            )?),
            (GuardianAnswer::Decline, GuardianRequestStatus::Pending) => Some(settle(
                conn,
                &request,
                GuardianRequestStatus::Declined,
                Some(link_id),
                None,
                now,
            )?),
            (GuardianAnswer::Withdraw, GuardianRequestStatus::Approved) => Some(settle(
                conn,
                &request,
                GuardianRequestStatus::Withdrawn,
                Some(link_id),
                None,
                now,
            )?),
            // Settled already (another guardian answered first, the ward
            // cancelled, it expired) or a withdrawal of something not
            // allowed: nothing changes here.
            _ => None,
        };
        // The guardian believes its own answer. When it applied, that is
        // true; otherwise the next sync tells it how the request stands.
        match &settled {
            Some(settled) => mark_sent(conn, link_id, &settled.id, settled.status)?,
            None => {
                conn.execute(
                    "INSERT INTO guardian_approval_deliveries (request_id, link_id, status) \
                     VALUES (?1, ?2, ?3) \
                     ON CONFLICT(request_id, link_id) DO UPDATE SET status = excluded.status",
                    params![request.id, link_id, UNTOLD],
                )?;
            }
        }
        Ok(settled.map(|settled| crate::notifications::for_guardian_answer(&settled)))
    })
}

// ─── the guardian's side ─────────────────────────────────────────────────

/// Guardian side: stores a request the ward on `link_id` sent (the caller
/// has authenticated the link as one this profile guards). The ward sends
/// until the link acknowledges, so a repeat changes nothing. Returns the
/// notification to raise for a request seen for the first time.
pub fn receive_request(
    conn: &Connection,
    link_id: &str,
    request: &ApprovalRequest,
) -> Result<Option<NewNotification>, ApprovalError> {
    check(request)?;
    if binding_of(&request.payload)? != request.binding {
        return Err(ApprovalError::Invalid(
            "the request's binding does not match what it asks".into(),
        ));
    }
    let inserted = conn.execute(
        "INSERT INTO guardian_ward_requests \
         (id, link_id, kind, payload_json, binding, requested_at, expires_at, status, received_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8) \
         ON CONFLICT(id, link_id) DO NOTHING",
        params![
            request.request_id,
            link_id,
            request.payload.kind().as_str(),
            serde_json::to_string(&request.payload)?,
            request.binding,
            request.requested_at,
            request.expires_at,
            timestamp(Utc::now()),
        ],
    )?;
    Ok((inserted == 1)
        .then(|| crate::notifications::for_guardian_request(&request.request_id, link_id)))
}

/// Guardian side: the ward reports how a request settled. Returns whether
/// this link holds the request.
pub fn receive_update(
    conn: &Connection,
    link_id: &str,
    update: &ApprovalUpdate,
) -> Result<bool, ApprovalError> {
    if !bounded(&update.request_id, 64)
        || update
            .by_name
            .as_deref()
            .is_some_and(|name| name.len() > 200)
    {
        return Err(ApprovalError::Invalid("update out of bounds".into()));
    }
    if update.status == GuardianRequestStatus::Pending {
        // An answer of ours that did not apply: the request still waits, so
        // this guardian can answer it again. A newer Allow or Don't allow
        // not yet delivered stands; it will apply.
        conn.execute(
            "UPDATE guardian_ward_requests \
                SET status = 'pending', by_other = 0, by_name = NULL, answer = NULL, \
                    decided_at = NULL, delivered = 1 \
              WHERE id = ?1 AND link_id = ?2 \
                AND NOT (delivered = 0 AND answer IN ('allow', 'decline'))",
            params![update.request_id, link_id],
        )?;
        return Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM guardian_ward_requests WHERE id = ?1 AND link_id = ?2)",
            params![update.request_id, link_id],
            |row| row.get(0),
        )?);
    }
    // An answer of ours the update overtakes no longer needs delivering.
    let changed = conn.execute(
        "UPDATE guardian_ward_requests \
            SET status = ?3, by_other = ?4, by_name = ?5, \
                decided_at = COALESCE(decided_at, ?6), delivered = 1 \
          WHERE id = ?1 AND link_id = ?2",
        params![
            update.request_id,
            link_id,
            update.status.as_str(),
            !update.by_you,
            if update.by_you {
                None
            } else {
                update.by_name.as_deref()
            },
            timestamp(Utc::now()),
        ],
    )?;
    Ok(changed == 1)
}

/// Guardian side: every request from a ward on an active link, newest
/// first. A pending request past its expiry reads as expired.
pub fn ward_requests(conn: &Connection) -> Result<Vec<GuardianWardRequest>, ApprovalError> {
    let now = Utc::now();
    let mut statement = conn.prepare(
        "SELECT r.id, r.link_id, l.peer_display_name, r.kind, r.payload_json, r.status, \
                r.by_other, r.by_name, r.requested_at, r.expires_at, r.received_at, \
                r.decided_at, r.delivered \
           FROM guardian_ward_requests r \
           JOIN guardian_links l ON l.id = r.link_id \
          WHERE l.side = 'guardian' AND l.status = 'active' \
          ORDER BY r.requested_at DESC, r.id",
    )?;
    let rows = statement.query_map([], |row| {
        let json: String = row.get(4)?;
        Ok(GuardianWardRequest {
            id: row.get(0)?,
            link_id: row.get(1)?,
            ward_name: row.get(2)?,
            kind: stored(row, 3, GuardianRequestKind::parse)?,
            payload: serde_json::from_str(&json).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, e.into())
            })?,
            status: stored(row, 5, GuardianRequestStatus::parse)?,
            by_other: row.get(6)?,
            by_name: row.get(7)?,
            requested_at: row.get(8)?,
            expires_at: row.get(9)?,
            received_at: row.get(10)?,
            decided_at: row.get(11)?,
            delivered: row.get(12)?,
        })
    })?;
    let mut requests: Vec<GuardianWardRequest> = rows.collect::<Result<_, _>>()?;
    for request in &mut requests {
        if request.status == GuardianRequestStatus::Pending
            && expired(request.expires_at.as_deref(), now)
        {
            request.status = GuardianRequestStatus::Expired;
        }
    }
    Ok(requests)
}

/// Guardian side: Allow, Don't allow or Withdraw the request the ward on
/// `link_id` sent. Allow and Don't allow answer a pending, unexpired
/// request; Withdraw ends an allowed one, whoever allowed it. Only while
/// this profile is the link's active guardian. The answer waits for the
/// next guardian sync. Returns whether it was recorded.
pub fn answer(
    conn: &Connection,
    link_id: &str,
    request_id: &str,
    answer: GuardianAnswer,
    now: DateTime<Utc>,
) -> Result<bool, ApprovalError> {
    let row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT r.status, r.expires_at FROM guardian_ward_requests r \
             JOIN guardian_links l ON l.id = r.link_id \
             WHERE r.id = ?1 AND r.link_id = ?2 AND l.side = 'guardian' AND l.status = 'active'",
            params![request_id, link_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((status, expires_at)) = row else {
        return Ok(false);
    };
    let fits = match answer {
        GuardianAnswer::Allow | GuardianAnswer::Decline => {
            status == GuardianRequestStatus::Pending.as_str()
                && !expired(expires_at.as_deref(), now)
        }
        GuardianAnswer::Withdraw => status == GuardianRequestStatus::Approved.as_str(),
    };
    if !fits {
        return Ok(false);
    }
    conn.execute(
        "UPDATE guardian_ward_requests \
            SET status = ?3, by_other = 0, by_name = NULL, answer = ?4, delivered = 0, \
                decided_at = ?5 \
          WHERE id = ?1 AND link_id = ?2",
        params![
            request_id,
            link_id,
            believed(answer).as_str(),
            answer.as_str(),
            timestamp(now),
        ],
    )?;
    Ok(true)
}

/// Guardian side: this guardian's answers on `link_id` the ward has not
/// acknowledged.
pub fn undelivered(conn: &Connection, link_id: &str) -> Result<Vec<ApprovalAnswer>, ApprovalError> {
    let mut statement = conn.prepare(
        "SELECT id, binding, answer FROM guardian_ward_requests \
         WHERE link_id = ?1 AND answer IS NOT NULL AND delivered = 0",
    )?;
    let rows = statement.query_map([link_id], |row| {
        Ok(ApprovalAnswer {
            request_id: row.get(0)?,
            binding: row.get(1)?,
            answer: stored(row, 2, GuardianAnswer::parse)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Guardian side: the ward on `link_id` acknowledged `answer`. Marked only
/// if it is still this guardian's latest answer, so one changed in flight
/// is sent again. Returns whether it was marked.
pub fn mark_delivered(
    conn: &Connection,
    link_id: &str,
    answer: &ApprovalAnswer,
) -> Result<bool, ApprovalError> {
    Ok(conn.execute(
        "UPDATE guardian_ward_requests SET delivered = 1 \
         WHERE id = ?1 AND link_id = ?2 AND answer = ?3",
        params![answer.request_id, link_id, answer.answer.as_str()],
    )? == 1)
}
