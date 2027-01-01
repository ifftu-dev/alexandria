//! Record destinations on a supervised profile: the store waits for a
//! guardian to allow it (learning standards follow-ups, ticket 06).
//!
//! - [`ask`] keeps the store's address, credentials and the learner's
//!   choices on this device and asks the guardians through
//!   [`crate::guardian_approval`]. The store is not contacted and nothing is
//!   queued. The guardian sees the address, the courses, whether responses
//!   go, and the identifier, never the key or the secret.
//! - [`settled`] runs when the request settles: a cancelled or declined
//!   request deletes what was kept; an allowed one is marked for adding; a
//!   withdrawn one for removal.
//! - [`finish`] is the sending pass's part: it adds allowed stores (version
//!   negotiation, destination row, records queued) and removes withdrawn
//!   ones exactly as the learner removing them would.

use alexandria_ai::endpoint::Location;
use alexandria_studio::xapi::lrs;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use super::destinations::{self, Destination};
use super::{
    outbox, run_step, Identity, RecipientEntry, RecipientKind, RecordDb, Scope, SendError,
};
use crate::domain::guardian_approval::{
    ApprovalPayload, DestinationAsk, GuardianRequestKind, GuardianRequestStatus, WardApproval,
};
use crate::domain::record_sending::DestinationRequest;
use crate::guardian_approval;

/// What [`ask`] keeps for a store until a guardian answers.
pub(super) struct Waiting {
    pub recipient: RecipientEntry,
    pub endpoint: String,
    pub location: Location,
    pub username: String,
    pub secret: String,
}

/// Asks the profile's guardians to allow a store. Everything needed to add
/// it later stays here; the request carries only what the guardian decides
/// on.
pub(super) fn ask(
    conn: &Connection,
    waiting: &Waiting,
    now: DateTime<Utc>,
) -> Result<DestinationRequest, SendError> {
    let entry = &waiting.recipient;
    let identifier = match entry.identity {
        Identity::Pairwise => "pairwise",
        Identity::RealDid => "real_did",
        Identity::Proposed(_) => {
            return Err(SendError::InvalidCredentials(
                "a store you add yourself has no proposed account".into(),
            ))
        }
    };
    destinations::check_courses(conn, &entry.scope.course_ids)?;
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM record_recipients WHERE label = ?1) \
             OR EXISTS (SELECT 1 FROM record_destination_requests \
                        WHERE endpoint = ?2 AND username = ?3 AND state IN ('waiting', 'adding'))",
        params![entry.label, waiting.endpoint, waiting.username],
        |row| row.get(0),
    )?;
    if taken {
        return Err(SendError::AlreadyAdded(
            "this store and key have already been added or asked for".into(),
        ));
    }
    let payload = ApprovalPayload::RecordDestination(DestinationAsk {
        endpoint: waiting.endpoint.clone(),
        location: waiting.location.as_str().to_string(),
        course_titles: course_titles(conn, &entry.scope.course_ids)?,
        include_interactions: entry.scope.include_interactions,
        identifier: identifier.to_string(),
        actor_name: entry.actor_name.clone(),
    });
    crate::db::with_typed_transaction(conn, || {
        let request = guardian_approval::ask(conn, &entry.id, payload, None, now)?;
        conn.execute(
            "INSERT INTO record_destination_requests \
             (request_id, recipient_id, endpoint, location, username, identifier, actor_name, \
              course_ids, include_interactions, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                request.id,
                entry.id,
                waiting.endpoint,
                waiting.location.as_str(),
                waiting.username,
                identifier,
                entry.actor_name,
                serde_json::to_string(&entry.scope.course_ids)?,
                entry.scope.include_interactions,
                entry.created_at,
            ],
        )?;
        conn.execute(
            "INSERT INTO record_destination_request_secrets (request_id, secret) VALUES (?1, ?2)",
            params![request.id, waiting.secret],
        )?;
        view(conn, &request)
    })
}

fn course_titles(conn: &Connection, course_ids: &[String]) -> Result<Vec<String>, SendError> {
    course_ids
        .iter()
        .map(|id| {
            Ok(
                conn.query_row("SELECT title FROM courses WHERE id = ?1", [id], |row| {
                    row.get(0)
                })?,
            )
        })
        .collect()
}

/// The request settled. Runs in the transaction that settles it, so it only
/// changes local rows; [`finish`] does what needs the store.
pub(crate) fn settled(conn: &Connection, request: &WardApproval) -> Result<(), SendError> {
    match request.status {
        GuardianRequestStatus::Pending => {}
        // Nothing was added or sent: the address, key and secret go.
        GuardianRequestStatus::Cancelled
        | GuardianRequestStatus::Declined
        | GuardianRequestStatus::Expired => {
            conn.execute(
                "DELETE FROM record_destination_requests WHERE request_id = ?1 AND state = 'waiting'",
                [&request.id],
            )?;
        }
        GuardianRequestStatus::Approved => {
            conn.execute(
                "UPDATE record_destination_requests SET state = 'adding' \
                 WHERE request_id = ?1 AND state = 'waiting'",
                [&request.id],
            )?;
            destinations::wake();
        }
        GuardianRequestStatus::Withdrawn => {
            // Not added yet: nothing was sent, so nothing is left to undo.
            conn.execute(
                "DELETE FROM record_destination_requests WHERE request_id = ?1 AND state = 'adding'",
                [&request.id],
            )?;
            // Sending to it stops now; the pass removes it and voids.
            conn.execute(
                "UPDATE record_destination_requests SET state = 'removing' \
                 WHERE request_id = ?1 AND state = 'added'",
                [&request.id],
            )?;
            destinations::wake();
        }
    }
    Ok(())
}

/// The panel's view of one request.
fn view(conn: &Connection, request: &WardApproval) -> Result<DestinationRequest, SendError> {
    let ApprovalPayload::RecordDestination(ask) = &request.payload else {
        return Err(SendError::Database(
            "not a record destination request".into(),
        ));
    };
    let row: Option<(Option<String>, Option<u32>, Option<String>)> = conn
        .query_row(
            "SELECT last_error, voided, void_error FROM record_destination_requests \
             WHERE request_id = ?1",
            [&request.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    // A store withdrawn before it was added keeps no row: nothing reached it.
    let never_added = request.status == GuardianRequestStatus::Withdrawn && row.is_none();
    let (last_error, voided, void_error) = row.unwrap_or_default();
    Ok(DestinationRequest {
        id: request.id.clone(),
        endpoint: ask.endpoint.clone(),
        location: ask.location.clone(),
        course_titles: ask.course_titles.clone(),
        include_interactions: ask.include_interactions,
        actor_name: ask.actor_name.clone(),
        status: request.status,
        decided_by_name: request.decided_by_name.clone(),
        requested_at: request.requested_at.clone(),
        decided_at: request.decided_at.clone(),
        last_error,
        voided,
        void_error,
        never_added,
    })
}

/// Drops an allowed store that has not been added yet (adding it keeps
/// failing, say): the address, key and secret go, and it is not tried
/// again. Returns whether there was one.
pub fn drop_allowed(conn: &Connection, request_id: &str) -> Result<bool, SendError> {
    crate::db::with_typed_transaction(conn, || {
        let dropped = conn.execute(
            "DELETE FROM record_destination_requests WHERE request_id = ?1 AND state = 'adding'",
            [request_id],
        )? == 1;
        if dropped {
            conn.execute(
                "UPDATE guardian_approval_requests SET dismissed = 1 WHERE id = ?1",
                [request_id],
            )?;
        }
        Ok(dropped)
    })
}

/// What the destinations panel shows besides the destinations: requests
/// waiting for a guardian, allowed ones not added yet, and the outcome of a
/// declined or withdrawn one until the learner dismisses it.
pub fn list(conn: &Connection) -> Result<Vec<DestinationRequest>, SendError> {
    let mut out = Vec::new();
    for request in guardian_approval::requests(conn)? {
        if request.kind != GuardianRequestKind::RecordDestination || request.dismissed {
            continue;
        }
        let state: Option<String> = conn
            .query_row(
                "SELECT state FROM record_destination_requests WHERE request_id = ?1",
                [&request.id],
                |row| row.get(0),
            )
            .optional()?;
        let shown = match request.status {
            GuardianRequestStatus::Pending
            | GuardianRequestStatus::Declined
            | GuardianRequestStatus::Withdrawn => true,
            // An added store is listed as a destination instead.
            GuardianRequestStatus::Approved => state.as_deref() == Some("adding"),
            GuardianRequestStatus::Cancelled | GuardianRequestStatus::Expired => false,
        };
        if shown {
            out.push(view(conn, &request)?);
        }
    }
    out.reverse();
    Ok(out)
}

/// The guardian who allowed the destination `recipient_id`, if one did.
pub(super) fn allowed_by(
    conn: &Connection,
    recipient_id: &str,
) -> Result<Option<String>, SendError> {
    Ok(conn
        .query_row(
            "SELECT g.decided_by_name FROM record_destination_requests r \
             JOIN guardian_approval_requests g ON g.id = r.request_id \
             WHERE r.recipient_id = ?1 AND g.status = 'approved'",
            [recipient_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// An allowed store, with what adding it needs.
struct Allowed {
    request_id: String,
    recipient: RecipientEntry,
    endpoint: String,
    location: String,
    username: String,
    secret: String,
}

fn allowed(conn: &Connection) -> Result<Vec<Allowed>, SendError> {
    let mut statement = conn.prepare(
        "SELECT r.request_id, r.recipient_id, r.endpoint, r.location, r.username, r.identifier, \
                r.actor_name, r.course_ids, r.include_interactions, r.created_at, s.secret \
         FROM record_destination_requests r \
         JOIN record_destination_request_secrets s USING (request_id) \
         WHERE r.state = 'adding' ORDER BY r.created_at",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, bool>(8)?,
            row.get::<_, String>(9)?,
            row.get::<_, String>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            request_id,
            id,
            endpoint,
            location,
            username,
            identifier,
            actor,
            courses,
            all,
            at,
            secret,
        ) = row?;
        let identity = if identifier == "real_did" {
            Identity::RealDid
        } else {
            Identity::Pairwise
        };
        out.push(Allowed {
            request_id,
            recipient: RecipientEntry {
                id,
                kind: RecipientKind::Destination,
                label: destinations::label(&endpoint, &username),
                identity,
                actor_name: actor,
                scope: Scope {
                    course_ids: serde_json::from_str(&courses)?,
                    include_interactions: all,
                },
                created_at: at,
            },
            endpoint,
            location,
            username,
            secret,
        });
    }
    Ok(out)
}

/// Adds one allowed store: the version is negotiated now, at the address
/// the learner confirmed and on the same kind of network.
async fn add<D: RecordDb>(db: &D, allowed: Allowed, now: DateTime<Utc>) -> Result<(), SendError> {
    let store = lrs::resolve(&allowed.endpoint).await?;
    if store.location().as_str() != allowed.location {
        return Err(SendError::Store(lrs::LrsError::InvalidAddress(
            "the store's address now leads to a different network than the one you asked about; remove it and add it again"
                .into(),
        )));
    }
    let version = lrs::negotiate(&store).await?;
    let destination = Destination {
        recipient: allowed.recipient,
        endpoint: allowed.endpoint,
        location: store.location(),
        username: allowed.username,
        xapi_version: version.to_string(),
    };
    let (request_id, secret) = (allowed.request_id, allowed.secret);
    run_step(db, "records.destinations.add-allowed", move |db| {
        let conn = db.conn();
        crate::db::with_typed_transaction(conn, || {
            // Withdrawn while the store was being asked: leave it.
            let still: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM record_destination_requests \
                                WHERE request_id = ?1 AND state = 'adding')",
                [&request_id],
                |row| row.get(0),
            )?;
            if !still {
                return Ok(());
            }
            destinations::insert(conn, &destination, &secret)?;
            outbox::queue(conn, &destination.recipient, now)?;
            conn.execute(
                "UPDATE record_destination_requests SET state = 'added', last_error = NULL \
                 WHERE request_id = ?1",
                [&request_id],
            )?;
            conn.execute(
                "DELETE FROM record_destination_request_secrets WHERE request_id = ?1",
                [&request_id],
            )?;
            Ok(())
        })
    })
    .await
}

/// The sending pass's part: adds allowed stores and removes withdrawn ones.
/// A store that cannot be added yet keeps its error and is tried again on
/// the next pass.
pub(super) async fn finish<D: RecordDb>(
    db: &D,
    learner_secret: &[u8; 32],
    learner_did: &str,
    now: DateTime<Utc>,
) -> Result<(), SendError> {
    for allowed in run_step(db, "records.destinations.allowed", |db| allowed(db.conn())).await? {
        let request_id = allowed.request_id.clone();
        if let Err(error) = add(db, allowed, now).await {
            let message = error.to_string();
            run_step(db, "records.destinations.add-failed", move |db| {
                db.conn().execute(
                    "UPDATE record_destination_requests SET last_error = ?2 WHERE request_id = ?1",
                    params![request_id, message],
                )?;
                Ok(())
            })
            .await?;
        }
    }
    remove_withdrawn(db, learner_secret, learner_did, now).await
}

/// Whether a store a guardian withdrew is still to be removed.
pub(super) fn removing(conn: &Connection) -> Result<bool, SendError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM record_destination_requests WHERE state = 'removing')",
        [],
        |row| row.get(0),
    )?)
}

/// Removes the withdrawn stores, asking each to void what it received.
pub(super) async fn remove_withdrawn<D: RecordDb>(
    db: &D,
    learner_secret: &[u8; 32],
    learner_did: &str,
    now: DateTime<Utc>,
) -> Result<(), SendError> {
    let withdrawn: Vec<(String, String)> = run_step(db, "records.destinations.withdrawn", |db| {
        let mut statement = db.conn().prepare(
            "SELECT request_id, recipient_id FROM record_destination_requests \
                 WHERE state = 'removing'",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .await?;
    for (request_id, recipient_id) in withdrawn {
        let report =
            match destinations::remove(db, &recipient_id, learner_secret, learner_did, now).await {
                Ok(report) => report,
                // The learner removed it already.
                Err(SendError::NotFound(_)) => crate::domain::record_sending::RemovalReport {
                    voided: 0,
                    void_error: None,
                },
                Err(error) => return Err(error),
            };
        run_step(db, "records.destinations.withdrawal-done", move |db| {
            db.conn().execute(
                "UPDATE record_destination_requests \
                 SET state = 'removed', voided = ?2, void_error = ?3 WHERE request_id = ?1",
                params![request_id, report.voided, report.void_error],
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(())
}

/// Whether sending to `recipient_id` stopped because a guardian withdrew it.
pub(super) fn withdrawn(conn: &Connection, recipient_id: &str) -> Result<bool, SendError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM record_destination_requests \
                        WHERE recipient_id = ?1 AND state = 'removing')",
        [recipient_id],
        |row| row.get(0),
    )?)
}
