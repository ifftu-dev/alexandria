//! Organisation grants on a supervised profile: a guardian allows them
//! first (learning standards follow-ups, ticket 07).
//!
//! - [`ask`] keeps what the learner chose and asks the guardians. Nothing is
//!   signed or sent to the organisation while the request waits.
//! - [`settled`] runs when it settles: a decline, cancellation or expiry
//!   deletes the choices; an allowed one waits to be sent; a withdrawal of a
//!   grant already made stops its record sends at once and waits for the
//!   revoke to reach the organisation.
//! - [`due`] is what `commands::organisations` sends while the profile is
//!   unlocked: allowed grants (unless their access request expired, which
//!   leaves a notice instead), allowed changes, and revokes after a
//!   withdrawal. Each outcome is recorded with [`done`] or [`failed`].
//!
//! Narrowing and revoking share less, so they never need a guardian
//! ([`needs_guardian`]).

use alexandria_verify::access::AccessRequest;
use alexandria_verify::org::OrgProof;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{
    ApprovalError, ApprovalPayload, GrantAsk, GuardianRequestKind, GuardianRequestStatus,
    WardApproval,
};
use crate::domain::record_sending::RecordShareDecision;

/// A change to what an organisation can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantChange {
    /// A new grant answering an access request.
    Grant,
    /// Keeping a grant up to date: the organisation receives new copies.
    KeepInSync,
    /// Stopping keeping it up to date.
    StopSync,
    /// Fewer courses, or no per-answer records.
    Narrow,
    Revoke,
}

/// Whether `change` waits for a guardian on a profile that is (or is not)
/// supervised. Only what shares more does.
pub fn needs_guardian(supervised: bool, change: GrantChange) -> bool {
    supervised && matches!(change, GrantChange::Grant | GrantChange::KeepInSync)
}

/// What the learner chose, kept until a guardian allows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrantChoices {
    pub directory_url: String,
    pub request: AccessRequest,
    pub org_proof: Option<OrgProof>,
    pub skill_ids: Vec<String>,
    pub sync: bool,
    pub records: Option<RecordShareDecision>,
    /// The organisation's `grantTermsV1` as it asked, if it did. The grant
    /// command reads it again when it signs.
    #[serde(default)]
    pub grant_terms: Option<serde_json::Value>,
}

fn rfc3339(unix: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix, 0)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Asks the guardians to allow a grant. The request lapses with the
/// organisation's access request.
pub fn ask(
    conn: &Connection,
    choices: &GrantChoices,
    payload: GrantAsk,
    now: DateTime<Utc>,
) -> Result<WardApproval, ApprovalError> {
    // Waiting for an answer, or allowed and not sent yet.
    let open: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM org_grant_requests \
                        WHERE access_request_id = ?1 AND state IN ('waiting', 'allowed'))",
        [&choices.request.id],
        |row| row.get(0),
    )?;
    if open {
        return Err(ApprovalError::Invalid(
            "a guardian has already been asked about this request".into(),
        ));
    }
    crate::db::with_typed_transaction(conn, || {
        let asked = super::ask(
            conn,
            &choices.request.id,
            ApprovalPayload::OrgGrant(payload),
            Some(rfc3339(choices.request.expires_at)),
            now,
        )?;
        conn.execute(
            "INSERT INTO org_grant_requests \
             (request_id, change, access_request_id, choices_json, created_at) \
             VALUES (?1, 'grant', ?2, ?3, ?4)",
            params![
                asked.id,
                choices.request.id,
                serde_json::to_string(choices)?,
                asked.requested_at
            ],
        )?;
        Ok(asked)
    })
}

/// Asks the guardians to allow keeping `grant_id` up to date.
pub fn ask_keep_in_sync(
    conn: &Connection,
    grant_id: &str,
    payload: GrantAsk,
    now: DateTime<Utc>,
) -> Result<WardApproval, ApprovalError> {
    let open: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM org_grant_requests \
                        WHERE grant_id = ?1 AND change = 'keep_in_sync' \
                          AND state IN ('waiting', 'allowed'))",
        [grant_id],
        |row| row.get(0),
    )?;
    if open {
        return Err(ApprovalError::Invalid(
            "a guardian has already been asked about keeping this grant up to date".into(),
        ));
    }
    crate::db::with_typed_transaction(conn, || {
        let asked = super::ask(
            conn,
            grant_id,
            ApprovalPayload::OrgGrant(payload),
            None,
            now,
        )?;
        conn.execute(
            "INSERT INTO org_grant_requests (request_id, change, grant_id, choices_json, created_at) \
             VALUES (?1, 'keep_in_sync', ?2, '{}', ?3)",
            params![asked.id, grant_id, asked.requested_at],
        )?;
        Ok(asked)
    })
}

/// The request settled; runs in the transaction that settles it.
pub(super) fn settled(conn: &Connection, request: &WardApproval) -> Result<(), ApprovalError> {
    match request.status {
        GuardianRequestStatus::Pending => {}
        GuardianRequestStatus::Cancelled
        | GuardianRequestStatus::Declined
        | GuardianRequestStatus::Expired => {
            // What the learner chose goes; the row only remembers what it was about.
            conn.execute(
                "UPDATE org_grant_requests SET state = 'closed', choices_json = '{}' \
                 WHERE request_id = ?1 AND state = 'waiting'",
                [&request.id],
            )?;
        }
        GuardianRequestStatus::Approved => {
            conn.execute(
                "UPDATE org_grant_requests SET state = 'allowed' \
                 WHERE request_id = ?1 AND state = 'waiting'",
                [&request.id],
            )?;
        }
        GuardianRequestStatus::Withdrawn => {
            let row: Option<(String, Option<String>, String)> = conn
                .query_row(
                    "SELECT change, grant_id, state FROM org_grant_requests WHERE request_id = ?1",
                    [&request.id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            match row {
                // Not sent yet: nothing reached the organisation.
                Some((_, _, state)) if state == "allowed" => {
                    conn.execute(
                        "UPDATE org_grant_requests SET state = 'closed', choices_json = '{}' \
                         WHERE request_id = ?1",
                        [&request.id],
                    )?;
                }
                // Keeping it up to date was allowed: it stops being kept up
                // to date as soon as the organisation can be told.
                Some((change, Some(_), state)) if change == "keep_in_sync" && state == "done" => {
                    conn.execute(
                        "UPDATE org_grant_requests SET state = 'withdrawing', last_error = NULL \
                         WHERE request_id = ?1",
                        [&request.id],
                    )?;
                }
                // Made: record sends stop now, and the grant is revoked as
                // soon as the organisation can be told.
                Some((_, Some(grant_id), state)) if state == "done" => {
                    crate::record_sending::shares::stop(conn, &grant_id)
                        .map_err(|e| ApprovalError::Database(e.to_string()))?;
                    conn.execute(
                        "UPDATE org_grant_requests SET state = 'withdrawing', last_error = NULL \
                         WHERE request_id = ?1",
                        [&request.id],
                    )?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Something allowed (or withdrawn) that still has to reach the
/// organisation.
#[derive(Debug, Clone, PartialEq)]
pub enum Due {
    /// Sign and send this grant.
    Grant {
        request_id: String,
        choices: Box<GrantChoices>,
    },
    /// Turn keeping `grant_id` up to date on.
    KeepInSync {
        request_id: String,
        grant_id: String,
    },
    /// Stop keeping `grant_id` up to date: a guardian withdrew that.
    StopSync {
        request_id: String,
        grant_id: String,
    },
    /// Revoke `grant_id`: a guardian withdrew it.
    Revoke {
        request_id: String,
        grant_id: String,
    },
}

impl Due {
    pub fn request_id(&self) -> &str {
        match self {
            Self::Grant { request_id, .. }
            | Self::KeepInSync { request_id, .. }
            | Self::StopSync { request_id, .. }
            | Self::Revoke { request_id, .. } => request_id,
        }
    }

    /// Whether it ends something a guardian withdrew.
    pub fn takes_back(&self) -> bool {
        matches!(self, Self::StopSync { .. } | Self::Revoke { .. })
    }
}

/// What has to be sent now. An allowed grant whose access request expired
/// before it could be sent lapses instead: nothing is sent, and the
/// learner sees it.
pub fn due(conn: &Connection, now: DateTime<Utc>) -> Result<Vec<Due>, ApprovalError> {
    let mut statement = conn.prepare(
        "SELECT request_id, change, grant_id, choices_json, state FROM org_grant_requests \
         WHERE state IN ('allowed', 'withdrawing') ORDER BY created_at",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (request_id, change, grant_id, json, state) in rows {
        // The learner revoked the grant meanwhile: nothing is left to send.
        if let Some(grant_id) = &grant_id {
            if revoked(conn, grant_id)? {
                let end = if state == "withdrawing" {
                    "withdrawn"
                } else {
                    "closed"
                };
                conn.execute(
                    "UPDATE org_grant_requests SET state = ?2, last_error = NULL \
                     WHERE request_id = ?1",
                    params![request_id, end],
                )?;
                continue;
            }
        }
        match (state.as_str(), change.as_str(), grant_id) {
            ("withdrawing", "keep_in_sync", Some(grant_id)) => out.push(Due::StopSync {
                request_id,
                grant_id,
            }),
            ("withdrawing", _, Some(grant_id)) => out.push(Due::Revoke {
                request_id,
                grant_id,
            }),
            ("allowed", "keep_in_sync", Some(grant_id)) => out.push(Due::KeepInSync {
                request_id,
                grant_id,
            }),
            ("allowed", "grant", _) => {
                let choices: GrantChoices = serde_json::from_str(&json)?;
                if choices.request.expires_at <= now.timestamp() {
                    conn.execute(
                        "UPDATE org_grant_requests SET state = 'lapsed' WHERE request_id = ?1",
                        [&request_id],
                    )?;
                    // The learner sees it again, as a notice.
                    conn.execute(
                        "UPDATE guardian_approval_requests SET dismissed = 0 WHERE id = ?1",
                        [&request_id],
                    )?;
                    continue;
                }
                out.push(Due::Grant {
                    request_id,
                    choices: Box::new(choices),
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

fn revoked(conn: &Connection, grant_id: &str) -> Result<bool, ApprovalError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM org_grants WHERE grant_id = ?1 AND revoked_at IS NOT NULL)",
        [grant_id],
        |row| row.get(0),
    )?)
}

/// It reached the organisation. A grant records the id it was made under.
pub fn done(conn: &Connection, due: &Due, grant_id: Option<&str>) -> Result<(), ApprovalError> {
    crate::db::with_typed_transaction(conn, || {
        let current: Option<String> = conn
            .query_row(
                "SELECT state FROM org_grant_requests WHERE request_id = ?1",
                [due.request_id()],
                |row| row.get(0),
            )
            .optional()?;
        let state = match (due, current.as_deref()) {
            (Due::Revoke { .. } | Due::StopSync { .. }, _) => "withdrawn",
            // A guardian withdrew it while it was being sent: it was made,
            // so it is stopped and revoked like any withdrawn grant.
            (Due::Grant { .. }, Some("closed")) => {
                if let Some(grant_id) = grant_id {
                    crate::record_sending::shares::stop(conn, grant_id)
                        .map_err(|e| ApprovalError::Database(e.to_string()))?;
                }
                "withdrawing"
            }
            // Withdrawn while syncing was being turned on: it goes off again.
            (Due::KeepInSync { .. }, Some("closed")) => "withdrawing",
            _ => "done",
        };
        conn.execute(
            "UPDATE org_grant_requests SET state = ?2, last_error = NULL, \
             grant_id = COALESCE(?3, grant_id) WHERE request_id = ?1",
            params![due.request_id(), state, grant_id],
        )?;
        Ok(())
    })
}

/// It could not be sent; it is tried again.
pub fn failed(conn: &Connection, due: &Due, error: &str) -> Result<(), ApprovalError> {
    conn.execute(
        "UPDATE org_grant_requests SET last_error = ?2 WHERE request_id = ?1",
        params![due.request_id(), error],
    )?;
    Ok(())
}

/// Whether a guardian withdrew `grant_id`: nothing more goes to the
/// organisation under it, even before the revoke reaches it.
pub fn withdrawn(conn: &Connection, grant_id: &str) -> Result<bool, ApprovalError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM org_grant_requests \
                        WHERE grant_id = ?1 AND ( \
                            (change = 'grant' AND state IN ('withdrawing', 'withdrawn')) \
                            OR (change = 'keep_in_sync' AND state = 'withdrawing')))",
        [grant_id],
        |row| row.get(0),
    )?)
}

/// Which guardian allowed a grant, or withdrew it and when.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrantGuardians {
    pub allowed_by: Option<String>,
    pub withdrawn_by: Option<String>,
    /// RFC 3339.
    pub withdrawn_at: Option<String>,
}

/// Who allowed `grant_id`, and who withdrew it, by name.
pub fn guardians_of(conn: &Connection, grant_id: &str) -> Result<GrantGuardians, ApprovalError> {
    let row: Option<(String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT g.status, g.decided_by_name, g.decided_at FROM org_grant_requests o \
             JOIN guardian_approval_requests g ON g.id = o.request_id \
             WHERE o.grant_id = ?1 AND o.change = 'grant'",
            [grant_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((status, name, _)) if status == "approved" => GrantGuardians {
            allowed_by: name,
            ..GrantGuardians::default()
        },
        Some((status, name, at)) if status == "withdrawn" => GrantGuardians {
            allowed_by: None,
            withdrawn_by: name,
            withdrawn_at: at,
        },
        _ => GrantGuardians::default(),
    })
}

/// A grant request as the organisations screens show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantRequestView {
    pub id: String,
    /// `grant` or `keep_in_sync`.
    pub change: String,
    pub access_request_id: Option<String>,
    pub grant_id: Option<String>,
    pub payload: GrantAsk,
    pub status: GuardianRequestStatus,
    pub decided_by_name: Option<String>,
    /// `allowed_after_expiry` when the answer came too late.
    pub note: Option<String>,
    pub requested_at: String,
    pub expires_at: Option<String>,
    pub decided_at: Option<String>,
    /// `waiting`, `closed` (declined, cancelled or expired: the choices are
    /// gone), `allowed`, `done`, `lapsed`, `withdrawing` or `withdrawn`.
    pub state: String,
    pub last_error: Option<String>,
}

/// Every grant request whose outcome the learner has not dismissed.
pub fn list(conn: &Connection, now: DateTime<Utc>) -> Result<Vec<GrantRequestView>, ApprovalError> {
    // A request that lapsed with its access request reads as expired.
    super::expire_due(conn, now)?;
    let mut out = Vec::new();
    for request in super::requests(conn)? {
        if request.kind != GuardianRequestKind::OrgGrant || request.dismissed {
            continue;
        }
        let ApprovalPayload::OrgGrant(payload) = request.payload else {
            continue;
        };
        let Some((change, access_request_id, grant_id, state, last_error)) = conn
            .query_row(
                "SELECT change, access_request_id, grant_id, state, last_error \
                 FROM org_grant_requests WHERE request_id = ?1",
                [&request.id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?
        else {
            continue;
        };
        out.push(GrantRequestView {
            id: request.id,
            change,
            access_request_id,
            grant_id,
            payload,
            status: request.status,
            decided_by_name: request.decided_by_name,
            note: request.note,
            requested_at: request.requested_at,
            expires_at: request.expires_at,
            decided_at: request.decided_at,
            state,
            last_error,
        });
    }
    Ok(out)
}
