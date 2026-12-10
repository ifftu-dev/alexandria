//! Local, durable transaction identity across cancellation and profile locking.
//!
//! The first signed transaction binds an operation permanently. Commit its
//! exact bytes before sending; even a crash before the POST leaves an uncertain
//! outcome. Recovery only queries that identity, never constructs or submits a
//! replacement. Callers must check `lookup` before invoking builders or
//! applying local side effects.
//!
//! Every database phase runs as a short synchronous job on the profile-fenced
//! [`DatabaseExecutor`] through a [`Journal`]; network I/O happens only between
//! those jobs. The journal holds its profile lease for the whole operation.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use futures::stream::{FuturesUnordered, StreamExt};
use pallas_traverse::MultiEraTx;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::relay_submit::{self, RelaySubmitLimits, RelayTarget};
use super::reservations::{Outpoint, ReservedOutpoints};
use super::{chain_http::TransactionReceipt, ledger::Ledger, tx_builder};
use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::db::Database;
use crate::profile::scope::ProfileLease;

// The production chain HTTP client and transaction builders only support
// preprod. Network identity is not a project/API key or a particular provider.
const NETWORK: &str = "cardano-preprod";
const MAX_ERROR_CHARS: usize = 2048;

/// Slots past a transaction's validity upper bound before the journal treats
/// it as settled: its outpoints are released and, with no receipt, it can be
/// marked expired. Covers provider catch-up and short rollbacks. The only
/// expiry margin; every feature uses this one.
pub const EXPIRY_MARGIN_SLOTS: u64 = 1_800;

#[derive(Debug, Clone, Copy)]
pub struct Operation<'a> {
    pub kind: &'a str,
    pub id: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Member<'a> {
    pub kind: &'a str,
    pub id: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionStatus {
    OutcomeUnknown,
    Submitted,
    Confirmed,
    FailedOnChain,
    /// The tip passed the validity upper bound plus [`EXPIRY_MARGIN_SLOTS`]
    /// with no receipt, so ledger rules forbid including it. Terminal; it
    /// reserves nothing.
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    pub tx_hash: String,
    pub status: SubmissionStatus,
    /// Caller-owned, versioned recovery context; never replaced on retry.
    pub context_json: String,
    pub last_error: Option<String>,
    pub confirmed_slot: Option<u64>,
}

/// Why a submission was not handed to the network. No request was sent in
/// either case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitError {
    /// The profile database did not run the pre-send checkpoint (overloaded,
    /// locking, closed, or shutting down). Nothing was journaled; retry the
    /// same operation later without treating this as a failed attempt.
    Retryable(String),
    /// The operation was invalid, or its checkpoint was refused or failed to
    /// commit.
    Failed(String),
}

impl SubmitError {
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Retryable(_))
    }
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Retryable(message) | Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<SubmitError> for String {
    fn from(error: SubmitError) -> Self {
        error.to_string()
    }
}

/// Profile-fenced access to the submission journal and its domain projections.
///
/// Each phase is a short synchronous job on the profile's database executor,
/// in the lane of the work that initiated it; no job awaits network I/O. The
/// journal owns a clone of the profile lease, so profile resources cannot be
/// replaced while an operation still holds it, and queued phases of a locked
/// profile are refused before they start.
#[derive(Clone)]
pub(crate) struct Journal {
    executor: DatabaseExecutor,
    lease: ProfileLease,
    workload: DatabaseWorkload,
}

impl Journal {
    pub(crate) fn new(
        executor: DatabaseExecutor,
        lease: ProfileLease,
        workload: DatabaseWorkload,
    ) -> Self {
        Self {
            executor,
            lease,
            workload,
        }
    }

    /// Run one local phase. The outer error means the executor did not run the
    /// phase to completion (busy, profile changed, database closed, shutting
    /// down, or a panic that was rolled back); the inner result is the phase's.
    pub(crate) async fn try_run<T, F>(
        &self,
        label: &'static str,
        work: F,
    ) -> Result<Result<T, String>, String>
    where
        T: Send + 'static,
        F: FnOnce(&Database) -> Result<T, String> + Send + 'static,
    {
        self.executor
            .execute(self.workload, self.lease.clone(), label, move |database| {
                Ok(work(database))
            })
            .await
    }

    pub(crate) async fn run<T, F>(&self, label: &'static str, work: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&Database) -> Result<T, String> + Send + 'static,
    {
        self.try_run(label, work).await?
    }

    /// Map a phase that precedes sending onto [`SubmitError`].
    pub(crate) async fn before_send<T, F>(
        &self,
        label: &'static str,
        work: F,
    ) -> Result<T, SubmitError>
    where
        T: Send + 'static,
        F: FnOnce(&Database) -> Result<T, String> + Send + 'static,
    {
        self.try_run(label, work)
            .await
            .map_err(SubmitError::Retryable)?
            .map_err(SubmitError::Failed)
    }
}

#[derive(Clone)]
struct OwnedOperation {
    kind: String,
    id: String,
}

impl OwnedOperation {
    fn new(operation: Operation<'_>) -> Self {
        Self {
            kind: operation.kind.to_owned(),
            id: operation.id.to_owned(),
        }
    }

    fn get(&self) -> Operation<'_> {
        Operation {
            kind: &self.kind,
            id: &self.id,
        }
    }
}

pub fn lookup(conn: &Connection, operation: Operation<'_>) -> Result<Option<Submission>, String> {
    conn.query_row(
        "SELECT tx_hash, status, context_json, last_error, confirmed_slot FROM chain_submissions
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3",
        params![NETWORK, operation.kind, operation.id],
        |row| {
            let status: String = row.get(1)?;
            let status = match status.as_str() {
                "outcome_unknown" => SubmissionStatus::OutcomeUnknown,
                "submitted" => SubmissionStatus::Submitted,
                "confirmed" => SubmissionStatus::Confirmed,
                "failed_on_chain" => SubmissionStatus::FailedOnChain,
                "expired" => SubmissionStatus::Expired,
                _ => return Err(rusqlite::Error::InvalidQuery),
            };
            Ok(Submission {
                tx_hash: row.get(0)?,
                status,
                context_json: row.get(2)?,
                last_error: row.get(3)?,
                confirmed_slot: row
                    .get::<_, Option<i64>>(4)?
                    .map(|slot| {
                        u64::try_from(slot)
                            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(4, slot))
                    })
                    .transpose()?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Direct access for tests that arrange or inspect state outside executor jobs.
#[cfg(test)]
pub(crate) fn with_database<T>(
    db: &std::sync::Arc<std::sync::Mutex<Option<Database>>>,
    work: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    let guard = db.lock().map_err(|_| "database lock poisoned")?;
    let database = guard.as_ref().ok_or("database closed")?;
    work(database.conn())
}

/// Bounded, fair recovery scan. Final results remain here until their domain
/// projection and `mark_applied` commit together.
pub fn unapplied_operations(
    conn: &Connection,
    kind: &str,
    limit: u32,
) -> Result<Vec<String>, String> {
    let mut statement = conn
        .prepare(
            "SELECT operation_id FROM chain_submissions WHERE network = ?1
         AND operation_kind = ?2 AND applied_at IS NULL ORDER BY updated_at, operation_id LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![NETWORK, kind, limit], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

/// Finish a final result's domain projection: a verified receipt, or proof
/// of expiry.
pub fn mark_applied(
    tx: &rusqlite::Transaction<'_>,
    operation: Operation<'_>,
) -> Result<(), String> {
    if tx
        .execute(
            "UPDATE chain_submissions SET applied_at = COALESCE(applied_at, datetime('now'))
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3
           AND ((status IN ('confirmed', 'failed_on_chain') AND confirmed_slot IS NOT NULL)
                OR status = 'expired')",
            params![NETWORK, operation.kind, operation.id],
        )
        .map_err(|e| e.to_string())?
        != 1
    {
        return Err("cannot finish projection before a verified ledger receipt or expiry".into());
    }
    Ok(())
}

/// Submit `signed_cbor` concurrently to the HTTP chain provider and every
/// configured Cardano N2N relay.
///
/// The transaction hash is deterministic, so duplicate reception across routes
/// is harmless. Returns `Ok(tx_hash)` as soon as either the provider (with a
/// matching transaction hash) or at least one relay acknowledges the
/// transaction. Refused handshakes, unreachable relays, or a blocked provider
/// submit route are logged as individual route failures and only fail the
/// submission if every route fails. Inclusion observed through
/// [`Ledger::receipt`] remains the sole confirmation signal.
pub(crate) async fn fanout_submit<F, Fut>(
    provider_submit: F,
    relays: &[RelayTarget],
    network_magic: u64,
    relay_limits: RelaySubmitLimits,
    signed_cbor: &[u8],
) -> Result<String, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<String, String>> + Send,
{
    if relays.is_empty() {
        return provider_submit().await;
    }

    let prepared = match relay_submit::prepare_tx(signed_cbor) {
        Ok(prepared) => prepared,
        Err(err) => {
            log::warn!("skipping Cardano relay fan-out: {err}");
            return provider_submit().await;
        }
    };
    let expected_hash = prepared.tx_hash_hex.clone();

    type RouteFuture<'a> =
        Pin<Box<dyn Future<Output = (&'static str, String, Result<String, String>)> + Send + 'a>>;
    let mut routes: FuturesUnordered<RouteFuture<'_>> = FuturesUnordered::new();

    let provider_fut = provider_submit();
    let provider_expected = expected_hash.clone();
    routes.push(Box::pin(async move {
        let outcome = match provider_fut.await {
            Ok(hash) if hash.eq_ignore_ascii_case(&provider_expected) => Ok(provider_expected),
            Ok(_) => Err("submission response transaction hash mismatch".to_owned()),
            Err(err) => Err(err),
        };
        ("provider", "http".to_owned(), outcome)
    }));

    for relay in relays {
        let label = relay.to_string();
        let tx = prepared.clone();
        routes.push(Box::pin(async move {
            let outcome =
                relay_submit::submit_prepared_to_relay(relay, network_magic, &tx, relay_limits)
                    .await
                    .map_err(|err| err.to_string());
            ("relay", label, outcome)
        }));
    }

    let mut errors = Vec::new();
    while let Some((kind, label, outcome)) = routes.next().await {
        match outcome {
            Ok(hash) => {
                log::debug!("transaction {hash} accepted via {kind} ({label})");
                return Ok(hash);
            }
            Err(err) => {
                log::warn!("transaction submission route {kind} ({label}) failed: {err}");
                errors.push(format!("{kind}({label}): {err}"));
            }
        }
    }

    Err(errors.join("; "))
}

/// Submit only if this operation has never been journaled. A repeated call
/// returns the original identity, even if its caller built different bytes.
/// Different recovery context for the same operation is an error.
pub(crate) async fn submit_once<L: Ledger>(
    journal: &Journal,
    ledger: &L,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
) -> Result<Submission, SubmitError> {
    submit_with(
        journal,
        operation,
        signed_cbor,
        context_json,
        |bytes| async move { ledger.submit(&bytes).await },
    )
    .await
}

pub(crate) async fn submit_once_with_members<L: Ledger>(
    journal: &Journal,
    ledger: &L,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
) -> Result<Submission, SubmitError> {
    submit_members_with(
        journal,
        operation,
        signed_cbor,
        context_json,
        members,
        |bytes| async move { ledger.submit(&bytes).await },
    )
    .await
}

async fn submit_with<F, Fut>(
    journal: &Journal,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
    send: F,
) -> Result<Submission, SubmitError>
where
    F: FnOnce(Vec<u8>) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    submit_members_with(journal, operation, signed_cbor, context_json, &[], send).await
}

/// Durable pre-send checkpoint: one committed IMMEDIATE transaction on a
/// FULL-synchronous connection. Returns whether this call created the binding.
fn checkpoint(
    conn: &Connection,
    operation: Operation<'_>,
    tx_hash: &str,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
) -> Result<(bool, Submission), String> {
    // A surrounding uncommitted transaction cannot serve as a durable
    // pre-send checkpoint. Refuse it, rather than silently using a savepoint.
    if !conn.is_autocommit() {
        return Err("submission requires a committed database boundary".into());
    }
    let synchronous: i64 = conn
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if synchronous < 2 {
        return Err("submission checkpoint requires SQLite synchronous FULL or stronger".into());
    }
    let bound = stored_bound(signed_cbor)?;
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let inserted = tx
        .execute(
            "INSERT INTO chain_submissions
             (network, operation_kind, operation_id, tx_hash, signed_cbor, invalid_from_slot, context_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(network, operation_kind, operation_id) DO NOTHING",
            params![
                NETWORK,
                operation.kind,
                operation.id,
                tx_hash,
                signed_cbor,
                bound,
                context_json
            ],
        )
        .map_err(|e| e.to_string())?
        == 1;
    let original = lookup(&tx, operation)?.ok_or("submission checkpoint missing")?;
    if original.context_json != context_json {
        return Err("operation is already bound to different recovery context".into());
    }
    let mut expected: Vec<(&str, &str)> = members.iter().map(|m| (m.kind, m.id)).collect();
    expected.sort_unstable();
    if expected.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("duplicate submission member".into());
    }
    if inserted {
        insert_members(&tx, operation, members)?;
    } else {
        require_members(&tx, operation, &expected)?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok((inserted, original))
}

fn insert_members(
    conn: &Connection,
    operation: Operation<'_>,
    members: &[Member<'_>],
) -> Result<(), String> {
    for member in members {
        conn.execute(
            "INSERT INTO chain_submission_members
             (network, member_kind, member_id, operation_kind, operation_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                NETWORK,
                member.kind,
                member.id,
                operation.kind,
                operation.id
            ],
        )
        .map_err(|e| format!("submission member already reserved or invalid: {e}"))?;
    }
    Ok(())
}

fn holds_members(conn: &Connection, operation: Operation<'_>) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM chain_submission_members WHERE network = ?1
         AND operation_kind = ?2 AND operation_id = ?3)",
        params![NETWORK, operation.kind, operation.id],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

/// Unbind the members of an expired operation, so another operation may take
/// them, and finish its projection. The operation stays expired; a later
/// [`replace_expired`] for it binds the members it names again.
pub fn release_expired_members(
    tx: &rusqlite::Transaction<'_>,
    operation: Operation<'_>,
) -> Result<(), String> {
    let expired = lookup(tx, operation)?
        .is_some_and(|submission| submission.status == SubmissionStatus::Expired);
    if !expired {
        return Err("only an expired operation can release its members".into());
    }
    tx.execute(
        "DELETE FROM chain_submission_members
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3",
        params![NETWORK, operation.kind, operation.id],
    )
    .map_err(|e| e.to_string())?;
    mark_applied(tx, operation)
}

/// Refuse unless `operation` is bound to exactly `expected` (sorted) members.
fn require_members(
    conn: &Connection,
    operation: Operation<'_>,
    expected: &[(&str, &str)],
) -> Result<(), String> {
    let mut statement = conn
        .prepare(
            "SELECT member_kind, member_id FROM chain_submission_members WHERE network = ?1
             AND operation_kind = ?2 AND operation_id = ?3 ORDER BY member_kind, member_id",
        )
        .map_err(|e| e.to_string())?;
    let actual = statement
        .query_map(params![NETWORK, operation.kind, operation.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if actual
        .iter()
        .map(|(kind, id)| (kind.as_str(), id.as_str()))
        .collect::<Vec<_>>()
        != expected
    {
        return Err("operation is already bound to different members".into());
    }
    Ok(())
}

/// Validate producer output before persisting it; the hash is derived
/// locally and never accepted on the authority of an HTTP response.
fn validate_signed(signed_cbor: &[u8], context_json: &str) -> Result<String, SubmitError> {
    let tx_hash =
        tx_builder::compute_tx_hash(signed_cbor).map_err(|e| SubmitError::Failed(e.to_string()))?;
    validity_upper_bound(signed_cbor).map_err(SubmitError::Failed)?;
    serde_json::from_str::<serde_json::Value>(context_json)
        .map_err(|e| SubmitError::Failed(e.to_string()))?;
    Ok(tx_hash)
}

fn owned_members(members: &[Member<'_>]) -> Vec<(String, String)> {
    members
        .iter()
        .map(|member| (member.kind.to_owned(), member.id.to_owned()))
        .collect()
}

async fn submit_members_with<F, Fut>(
    journal: &Journal,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
    send: F,
) -> Result<Submission, SubmitError>
where
    F: FnOnce(Vec<u8>) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let tx_hash = validate_signed(signed_cbor, context_json)?;
    let owned = OwnedOperation::new(operation);
    let checkpoint_job = {
        let operation = owned.clone();
        let tx_hash = tx_hash.clone();
        let signed_cbor = signed_cbor.to_vec();
        let context_json = context_json.to_owned();
        let members = owned_members(members);
        move |database: &Database| {
            let members: Vec<Member<'_>> = members
                .iter()
                .map(|(kind, id)| Member { kind, id })
                .collect();
            checkpoint(
                database.conn(),
                operation.get(),
                &tx_hash,
                &signed_cbor,
                &context_json,
                &members,
            )
        }
    };
    // Only a committed checkpoint authorizes sending. An executor refusal is
    // retryable and a failed commit is an error; neither is an uncertain outcome.
    let (inserted, original) = journal
        .before_send("submission.checkpoint", checkpoint_job)
        .await?;
    if !inserted {
        return Ok(original);
    }
    send_and_record(journal, owned, &tx_hash, signed_cbor, original, send).await
}

/// Send checkpointed bytes and record the response. Only called after the
/// checkpoint committed.
async fn send_and_record<F, Fut>(
    journal: &Journal,
    owned: OwnedOperation,
    tx_hash: &str,
    signed_cbor: &[u8],
    original: Submission,
    send: F,
) -> Result<Submission, SubmitError>
where
    F: FnOnce(Vec<u8>) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    // Cancellation anywhere after the durable checkpoint leaves outcome_unknown.
    let response = send(signed_cbor.to_vec()).await;
    let (acknowledged, error) = match response {
        Ok(hash) if hash == tx_hash => (true, None),
        Ok(_) => (
            false,
            Some("submission response transaction hash mismatch".to_owned()),
        ),
        Err(error) => (
            false,
            Some(error.chars().take(MAX_ERROR_CHARS).collect::<String>()),
        ),
    };
    let recorded_error = error.clone();
    let recorded = journal
        .run("submission.acknowledge", move |database| {
            let conn = database.conn();
            let operation = owned.get();
            conn.execute(
                "UPDATE chain_submissions SET
                 status = CASE WHEN status = 'outcome_unknown' AND ?4
                               THEN 'submitted' ELSE status END,
                 last_error = CASE WHEN status IN ('confirmed', 'failed_on_chain', 'expired') THEN last_error ELSE ?5 END,
                 updated_at = datetime('now')
             WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3",
                params![
                    NETWORK,
                    operation.kind,
                    operation.id,
                    acknowledged,
                    recorded_error
                ],
            )
            .map_err(|e| e.to_string())?;
            lookup(conn, operation)?.ok_or_else(|| "submission checkpoint missing".into())
        })
        .await;
    Ok(recorded.unwrap_or_else(|failure| {
        // The request may have reached the network. The committed checkpoint
        // still records outcome_unknown, which recovery reconciles.
        let reason = match error {
            Some(error) => format!("{error}; response not recorded: {failure}"),
            None => format!("response not recorded: {failure}"),
        };
        Submission {
            status: SubmissionStatus::OutcomeUnknown,
            last_error: Some(reason.chars().take(MAX_ERROR_CHARS).collect()),
            ..original
        }
    }))
}

/// An expired transaction an operation once had, kept after replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredSubmission {
    pub tx_hash: String,
    pub signed_cbor: Vec<u8>,
    pub last_error: Option<String>,
}

/// Expired transactions replaced for `operation`, oldest first.
pub fn history(
    conn: &Connection,
    operation: Operation<'_>,
) -> Result<Vec<ExpiredSubmission>, String> {
    let mut statement = conn
        .prepare(
            "SELECT tx_hash, signed_cbor, last_error FROM chain_submission_history
             WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3
             ORDER BY replaced_at, rowid",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![NETWORK, operation.kind, operation.id], |row| {
            Ok(ExpiredSubmission {
                tx_hash: row.get(0)?,
                signed_cbor: row.get(1)?,
                last_error: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

/// Give an operation whose journaled transaction is
/// [`SubmissionStatus::Expired`] a new transaction, the one exception to
/// "never rebuilt". The recovery context must be the one already bound, and
/// so must the members, unless [`release_expired_members`] unbound them; then
/// the members given are bound again. The expired bytes move to [`history`]
/// and the new bytes are checkpointed in the same committed transaction
/// before sending, as with a first submission. Anything else is refused
/// without sending.
pub(crate) async fn replace_expired<L: Ledger>(
    journal: &Journal,
    ledger: &L,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
) -> Result<Submission, SubmitError> {
    replace_with(
        journal,
        operation,
        signed_cbor,
        context_json,
        members,
        |bytes| async move { ledger.submit(&bytes).await },
    )
    .await
}

async fn replace_with<F, Fut>(
    journal: &Journal,
    operation: Operation<'_>,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
    send: F,
) -> Result<Submission, SubmitError>
where
    F: FnOnce(Vec<u8>) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let tx_hash = validate_signed(signed_cbor, context_json)?;
    let owned = OwnedOperation::new(operation);
    let checkpoint_job = {
        let operation = owned.clone();
        let tx_hash = tx_hash.clone();
        let signed_cbor = signed_cbor.to_vec();
        let context_json = context_json.to_owned();
        let members = owned_members(members);
        move |database: &Database| {
            let members: Vec<Member<'_>> = members
                .iter()
                .map(|(kind, id)| Member { kind, id })
                .collect();
            replace_checkpoint(
                database.conn(),
                operation.get(),
                &tx_hash,
                &signed_cbor,
                &context_json,
                &members,
            )
        }
    };
    let replaced = journal
        .before_send("submission.replace-checkpoint", checkpoint_job)
        .await?;
    send_and_record(journal, owned, &tx_hash, signed_cbor, replaced, send).await
}

/// Durable pre-send checkpoint for a replacement, under the same rules as
/// [`checkpoint`].
fn replace_checkpoint(
    conn: &Connection,
    operation: Operation<'_>,
    tx_hash: &str,
    signed_cbor: &[u8],
    context_json: &str,
    members: &[Member<'_>],
) -> Result<Submission, String> {
    if !conn.is_autocommit() {
        return Err("submission requires a committed database boundary".into());
    }
    let synchronous: i64 = conn
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if synchronous < 2 {
        return Err("submission checkpoint requires SQLite synchronous FULL or stronger".into());
    }
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let current = lookup(&tx, operation)?.ok_or("no journaled transaction to replace")?;
    if current.status != SubmissionStatus::Expired {
        return Err(
            "the operation's journaled transaction has not expired; it cannot be replaced".into(),
        );
    }
    if current.context_json != context_json {
        return Err("operation is already bound to different recovery context".into());
    }
    let mut expected: Vec<(&str, &str)> = members.iter().map(|m| (m.kind, m.id)).collect();
    expected.sort_unstable();
    if holds_members(&tx, operation)? {
        require_members(&tx, operation, &expected)?;
    } else {
        // Its members were released; bind the same ones again, unless another
        // operation has taken one of them since.
        if expected.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("duplicate submission member".into());
        }
        insert_members(&tx, operation, members)?;
    }
    if current.tx_hash == tx_hash {
        return Err("a replacement must be a new transaction".into());
    }
    tx.execute(
        "INSERT INTO chain_submission_history
         (network, operation_kind, operation_id, tx_hash, signed_cbor, status, last_error, submitted_at)
         SELECT network, operation_kind, operation_id, tx_hash, signed_cbor, status, last_error, created_at
         FROM chain_submissions
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3 AND status = 'expired'",
        params![NETWORK, operation.kind, operation.id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE chain_submissions SET tx_hash = ?4, signed_cbor = ?5, invalid_from_slot = ?6,
             status = 'outcome_unknown', confirmed_slot = NULL, applied_at = NULL, last_error = NULL,
             created_at = datetime('now'), updated_at = datetime('now')
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3 AND status = 'expired'",
        params![
            NETWORK,
            operation.kind,
            operation.id,
            tx_hash,
            signed_cbor,
            stored_bound(signed_cbor)?
        ],
    )
    .map_err(|e| e.to_string())?;
    let replaced = lookup(&tx, operation)?.ok_or("submission checkpoint missing")?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(replaced)
}

/// Outpoints reserved at `tip`: the inputs and collateral inputs of every
/// journaled transaction on this network whose validity upper bound plus
/// [`EXPIRY_MARGIN_SLOTS`] is at or after `tip`, whatever its status. Inside
/// that window a transaction is on chain, so its inputs are spent, or may
/// still land; after it, the provider's view of them is accurate either way.
/// The window is read from the stored bound; only transactions inside it are
/// decoded. No network request.
pub fn reserved_outpoints(conn: &Connection, tip: u64) -> Result<ReservedOutpoints, String> {
    let earliest_bound = i64::try_from(tip.saturating_sub(EXPIRY_MARGIN_SLOTS))
        .map_err(|_| "tip exceeds storage range")?;
    let mut statement = conn
        .prepare(
            "SELECT signed_cbor FROM chain_submissions
             WHERE network = ?1 AND invalid_from_slot >= ?2 AND status != 'expired'",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![NETWORK, earliest_bound], |row| {
            row.get::<_, Vec<u8>>(0)
        })
        .map_err(|e| e.to_string())?;
    let mut reserved = ReservedOutpoints::default();
    for bytes in rows {
        let bytes = bytes.map_err(|e| e.to_string())?;
        let tx = MultiEraTx::decode(&bytes).map_err(|e| format!("decode journaled tx: {e}"))?;
        for input in tx.inputs().iter().chain(tx.collateral().iter()) {
            reserved.insert(Outpoint {
                tx_hash: input.hash().to_string(),
                index: input.index(),
            });
        }
    }
    Ok(reserved)
}

/// Mark a transaction without a receipt expired once `tip` is past its
/// validity upper bound plus the margin. Never touches a receipt-backed row.
fn expire_if_past_window(
    conn: &Connection,
    operation: Operation<'_>,
    tip: u64,
) -> Result<(), String> {
    let bound: Option<i64> = conn
        .query_row(
            "SELECT invalid_from_slot FROM chain_submissions
             WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3
               AND status IN ('outcome_unknown', 'submitted') AND confirmed_slot IS NULL",
            params![NETWORK, operation.kind, operation.id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(bound) = bound else {
        return Ok(());
    };
    let bound = u64::try_from(bound).map_err(|_| "stored validity bound is negative")?;
    if tip <= bound.saturating_add(EXPIRY_MARGIN_SLOTS) {
        return Ok(());
    }
    conn.execute(
        "UPDATE chain_submissions SET status = 'expired', updated_at = datetime('now')
         WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3
           AND status IN ('outcome_unknown', 'submitted') AND confirmed_slot IS NULL",
        params![NETWORK, operation.kind, operation.id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The slot from which `signed_cbor` can no longer be included. Every
/// journaled transaction must have one, so each reservation ends and each
/// transaction can expire.
fn validity_upper_bound(signed_cbor: &[u8]) -> Result<u64, String> {
    MultiEraTx::decode(signed_cbor)
        .map_err(|e| format!("decode signed transaction: {e}"))?
        .ttl()
        .ok_or_else(|| "transaction has no validity upper bound; refusing to journal it".into())
}

/// [`validity_upper_bound`] as the journal stores it, in
/// `chain_submissions.invalid_from_slot`.
fn stored_bound(signed_cbor: &[u8]) -> Result<i64, String> {
    i64::try_from(validity_upper_bound(signed_cbor)?)
        .map_err(|_| "validity upper bound exceeds storage range".into())
}

/// Reconcile the journaled identity at `tip`, read from the ledger before
/// this call (`None` when the tip is unavailable). A receipt confirms or fails
/// the transaction. Not found, unavailable, or timed out is not proof of
/// rejection and never makes the operation eligible to rebuild. With no
/// receipt, and only when the tip is known and past the validity upper bound
/// plus [`EXPIRY_MARGIN_SLOTS`], the transaction becomes
/// [`SubmissionStatus::Expired`]. A provider error never expires anything.
pub(crate) async fn reconcile_at<L: Ledger>(
    journal: &Journal,
    ledger: &L,
    operation: Operation<'_>,
    tip: Option<u64>,
) -> Result<Option<Submission>, String> {
    reconcile_at_with(journal, operation, tip, |hash| async move {
        ledger.receipt(&hash).await
    })
    .await
}

fn is_final(submission: &Submission) -> bool {
    match submission.status {
        SubmissionStatus::Confirmed | SubmissionStatus::FailedOnChain => {
            submission.confirmed_slot.is_some()
        }
        SubmissionStatus::Expired => true,
        SubmissionStatus::OutcomeUnknown | SubmissionStatus::Submitted => false,
    }
}

#[cfg(test)]
async fn reconcile_with<F, Fut>(
    journal: &Journal,
    operation: Operation<'_>,
    check: F,
) -> Result<Option<Submission>, String>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Option<TransactionReceipt>, String>>,
{
    reconcile_at_with(journal, operation, None, check).await
}

async fn reconcile_at_with<F, Fut>(
    journal: &Journal,
    operation: Operation<'_>,
    tip: Option<u64>,
    check: F,
) -> Result<Option<Submission>, String>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<Option<TransactionReceipt>, String>>,
{
    let owned = OwnedOperation::new(operation);
    let read = owned.clone();
    let original = journal
        .run("submission.reconcile-read", move |database| {
            let conn = database.conn();
            let operation = read.get();
            let Some(original) = lookup(conn, operation)? else {
                return Ok(None);
            };
            if !is_final(&original) {
                // Rotate the fair recovery scan before the provider query.
                conn.execute(
                    "UPDATE chain_submissions SET updated_at = datetime('now')
                     WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3",
                    params![NETWORK, operation.kind, operation.id],
                )
                .map_err(|e| e.to_string())?;
            }
            Ok(Some(original))
        })
        .await?;
    let Some(original) = original else {
        return Ok(None);
    };
    if is_final(&original) {
        return Ok(Some(original));
    }
    let Some(receipt) = check(original.tx_hash.clone()).await? else {
        return journal
            .run("submission.reconcile-expire", move |database| {
                let conn = database.conn();
                let operation = owned.get();
                if let Some(tip) = tip {
                    expire_if_past_window(conn, operation, tip)?;
                }
                lookup(conn, operation)
            })
            .await;
    };
    if receipt.hash != original.tx_hash {
        return Err("transaction receipt hash mismatch".into());
    }
    let slot = i64::try_from(receipt.slot).map_err(|_| "transaction slot exceeds storage range")?;
    journal
        .run("submission.reconcile-receipt", move |database| {
            let conn = database.conn();
            let operation = owned.get();
            conn.execute(
                "UPDATE chain_submissions SET status = ?4, last_error = ?5,
                     confirmed_slot = ?6, updated_at = datetime('now')
                 WHERE network = ?1 AND operation_kind = ?2 AND operation_id = ?3 AND confirmed_slot IS NULL",
                params![NETWORK, operation.kind, operation.id,
                    if receipt.valid_contract { "confirmed" } else { "failed_on_chain" },
                    if receipt.valid_contract { None } else { Some("transaction included but script execution failed") }, slot],
            )
            .map_err(|e| e.to_string())?;
            lookup(conn, operation)
        })
        .await
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::cardano::fake_ledger::FakeLedger;
    use crate::cardano::test_chain::{self, FakeChain, Reply, TestProfile};
    use pallas_addresses::Address;
    use pallas_crypto::{hash::Hash, key::ed25519::SecretKey};
    use pallas_txbuilder::{BuildConway, Input, Output, StagingTransaction};
    use pallas_wallet::PrivateKey;

    const OPERATION: Operation<'static> = Operation {
        kind: "test",
        id: "operation-1",
    };
    const CONTEXT: &str = r#"{"version":1}"#;

    /// Validity upper bound of the transactions these tests sign.
    const TTL: u64 = 10_000;

    fn signed_transaction(fee: u64) -> Vec<u8> {
        transaction(fee, Some(TTL), &[(0x42, 0)], &[])
    }

    /// Signed bytes spending `inputs` and pledging `collateral`, each given as
    /// `(tx hash byte, output index)`.
    fn transaction(
        fee: u64,
        ttl: Option<u64>,
        inputs: &[(u8, u64)],
        collateral: &[(u8, u64)],
    ) -> Vec<u8> {
        let mut staging = StagingTransaction::new()
            .output(Output::new(Address::from_bech32(
                "addr_test1qz2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzer3jcu5d8ps7zex2k2xt3uqxgjqnnj83ws8lhrn648jjxtwq2ytjqp"
            ).unwrap(), 2_000_000))
            .fee(fee)
            .network_id(0);
        for (byte, index) in inputs {
            staging = staging.input(Input::new(Hash::from([*byte; 32]), *index));
        }
        for (byte, index) in collateral {
            staging = staging.collateral_input(Input::new(Hash::from([*byte; 32]), *index));
        }
        if let Some(ttl) = ttl {
            staging = staging.invalid_from_slot(ttl);
        }
        let built = staging.build_conway_raw().unwrap();
        tx_builder::sign_raw_tx(
            &built.tx_bytes.0,
            &PrivateKey::Normal(SecretKey::from([7; 32])),
        )
        .unwrap()
    }

    fn saved(profile: &TestProfile, operation: Operation<'_>) -> Option<Submission> {
        with_database(&profile.db, |conn| lookup(conn, operation)).unwrap()
    }

    async fn uncertain(journal: &Journal) -> Submission {
        submit_with(
            journal,
            OPERATION,
            &signed_transaction(200_000),
            CONTEXT,
            |_| async { Err("response timed out".into()) },
        )
        .await
        .unwrap()
    }

    /// Occupy the single database thread until the returned sender fires.
    async fn block_database(
        profile: &TestProfile,
    ) -> (
        std::sync::mpsc::Sender<()>,
        tokio::task::JoinHandle<Result<(), String>>,
    ) {
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let journal = profile.journal(DatabaseWorkload::Learner);
        let blocker = tokio::spawn(async move {
            journal
                .run("test.block", move |_| {
                    started_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    Ok(())
                })
                .await
        });
        started_rx.await.unwrap();
        (release_tx, blocker)
    }

    fn poll_once<F: Future + ?Sized>(future: Pin<&mut F>) -> Poll<F::Output> {
        future.poll(&mut Context::from_waker(Waker::noop()))
    }

    #[tokio::test]
    async fn cancellation_preserves_exact_bytes_after_encrypted_database_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.db");
        let key = [9; 32];
        let database = Database::open_encrypted(&path, &key).unwrap();
        database.run_migrations().unwrap();
        let profile = TestProfile::new(database);
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected_hash = tx_builder::compute_tx_hash(&bytes).unwrap();
        let (started, receiving) = tokio::sync::oneshot::channel();
        let task_journal = journal.clone();
        let task_bytes = bytes.clone();
        let task = tokio::spawn(async move {
            submit_with(
                &task_journal,
                OPERATION,
                &task_bytes,
                CONTEXT,
                |sent| async move {
                    started.send(sent).unwrap();
                    std::future::pending::<Result<String, String>>().await
                },
            )
            .await
        });
        assert_eq!(receiving.await.unwrap(), bytes);
        // A separate connection already sees committed data while the
        // response is still outstanding, not just after dropping the task.
        let reader = Database::open_encrypted(&path, &key).unwrap();
        let stored: Vec<u8> = reader
            .conn()
            .query_row("SELECT signed_cbor FROM chain_submissions", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored, bytes);
        drop(reader);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        *profile.db.lock().unwrap() = None;
        *profile.db.lock().unwrap() = Some(Database::open_encrypted(&path, &key).unwrap());
        let restored = saved(&profile, OPERATION).unwrap();
        assert_eq!(restored.status, SubmissionStatus::OutcomeUnknown);
        assert_eq!(restored.tx_hash, expected_hash);
        let confirmed = reconcile_with(&journal, OPERATION, |hash| async move {
            assert_eq!(hash, expected_hash);
            Ok(Some(TransactionReceipt {
                hash,
                slot: 42,
                valid_contract: true,
                block_height: None,
                block_time: None,
            }))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(confirmed.status, SubmissionStatus::Confirmed);
    }

    #[tokio::test]
    async fn repeated_operation_never_sends_or_replaces_original_transaction() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let original = uncertain(&journal).await;
        let replacement = signed_transaction(300_000);
        assert_ne!(
            original.tx_hash,
            tx_builder::compute_tx_hash(&replacement).unwrap()
        );
        let repeated = submit_with(&journal, OPERATION, &replacement, CONTEXT, |_| async {
            panic!("must not POST again")
        })
        .await
        .unwrap();
        assert_eq!(original, repeated);
        let stored = with_database(&profile.db, |conn| {
            conn.query_row("SELECT signed_cbor FROM chain_submissions", [], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(stored, signed_transaction(200_000));
    }

    #[tokio::test]
    async fn not_found_and_provider_failure_do_not_authorize_a_replacement() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let original = uncertain(&journal).await;
        assert_eq!(
            reconcile_with(&journal, OPERATION, |_| async { Ok(None) })
                .await
                .unwrap(),
            Some(original.clone())
        );
        assert!(reconcile_with(&journal, OPERATION, |_| async {
            Err("provider unavailable".into())
        })
        .await
        .is_err());
        assert_eq!(saved(&profile, OPERATION), Some(original));
    }

    #[tokio::test]
    async fn acknowledgement_must_match_locally_derived_hash_and_is_not_confirmation() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected = tx_builder::compute_tx_hash(&bytes).unwrap();
        let acknowledged = submit_with(&journal, OPERATION, &bytes, CONTEXT, |_| async move {
            Ok(expected)
        })
        .await
        .unwrap();
        assert_eq!(acknowledged.status, SubmissionStatus::Submitted);
        let other = Operation {
            id: "operation-2",
            ..OPERATION
        };
        let mismatched = submit_with(&journal, other, &bytes, CONTEXT, |_| async {
            Ok("0".repeat(64))
        })
        .await
        .unwrap();
        assert_eq!(mismatched.status, SubmissionStatus::OutcomeUnknown);
        assert!(mismatched.last_error.unwrap().contains("hash mismatch"));
    }

    #[tokio::test]
    async fn concurrent_retry_and_late_error_do_not_resend_or_downgrade_confirmation() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let (started, receiving) = tokio::sync::oneshot::channel();
        let (finish, response) = tokio::sync::oneshot::channel();
        let task_journal = journal.clone();
        let task = tokio::spawn(async move {
            submit_with(
                &task_journal,
                OPERATION,
                &signed_transaction(200_000),
                CONTEXT,
                |_| async move {
                    started.send(()).unwrap();
                    response.await.unwrap()
                },
            )
            .await
        });
        receiving.await.unwrap();
        let repeated = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(300_000),
            CONTEXT,
            |_| async { panic!("duplicate POST") },
        )
        .await
        .unwrap();
        assert_eq!(repeated.status, SubmissionStatus::OutcomeUnknown);
        reconcile_with(&journal, OPERATION, |hash| async {
            Ok(Some(TransactionReceipt {
                hash,
                slot: 42,
                valid_contract: true,
                block_height: None,
                block_time: None,
            }))
        })
        .await
        .unwrap();
        finish.send(Err("late transport error".into())).unwrap();
        let terminal = task.await.unwrap().unwrap();
        assert_eq!(terminal.status, SubmissionStatus::Confirmed);
        assert_eq!(terminal.last_error, None);
    }

    #[tokio::test]
    async fn uncommitted_or_failed_checkpoint_never_calls_transport() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        with_database(&profile.db, |conn| {
            conn.execute_batch("BEGIN IMMEDIATE")
                .map_err(|e| e.to_string())
        })
        .unwrap();
        let result = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(200_000),
            CONTEXT,
            |_| async { panic!("uncommitted checkpoint must not send") },
        )
        .await;
        let error = result.unwrap_err();
        assert!(!error.is_retryable());
        assert!(error.to_string().contains("committed database boundary"));
        with_database(&profile.db, |conn| {
            conn.execute_batch(
                "ROLLBACK; CREATE TRIGGER reject_checkpoint BEFORE INSERT ON chain_submissions
             BEGIN SELECT RAISE(ABORT, 'injected disk failure'); END;",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        let result = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(200_000),
            CONTEXT,
            |_| async { panic!("failed checkpoint must not send") },
        )
        .await;
        let error = result.unwrap_err();
        assert!(
            matches!(&error, SubmitError::Failed(message) if message.contains("injected disk failure"))
        );
        assert!(saved(&profile, OPERATION).is_none());
    }

    #[tokio::test]
    async fn executor_overload_prevents_sending_and_is_retryable() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let (release, blocker) = block_database(&profile).await;
        // Fill the background lane; each first poll enqueues its job.
        let mut queued = Vec::new();
        let busy = loop {
            let mut filler = Box::pin(journal.run("test.fill", |_| Ok(())));
            match poll_once(filler.as_mut()) {
                Poll::Pending => queued.push(filler),
                Poll::Ready(result) => break result,
            }
            assert!(queued.len() <= 64, "background lane never filled");
        };
        assert_eq!(busy, Err("database is busy; retry the operation".into()));
        let error = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(200_000),
            CONTEXT,
            |_| async { panic!("an overloaded checkpoint must not send") },
        )
        .await
        .unwrap_err();
        assert!(error.is_retryable(), "{error}");
        assert!(error.to_string().contains("busy"));
        release.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        for filler in queued {
            filler.await.unwrap();
        }
        assert!(saved(&profile, OPERATION).is_none());
        // Once the pressure clears, the same operation is checkpointed and sent.
        let sent = uncertain(&journal).await;
        assert_eq!(sent.status, SubmissionStatus::OutcomeUnknown);
    }

    #[tokio::test]
    async fn stale_profile_lease_cancels_queued_checkpoint_before_send() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let (release, blocker) = block_database(&profile).await;
        let bytes = signed_transaction(200_000);
        let mut submit = Box::pin(submit_with(
            &journal,
            OPERATION,
            &bytes,
            CONTEXT,
            |_| async { panic!("a locked profile must not send") },
        ));
        // The first poll queues the checkpoint behind the blocked job.
        assert!(poll_once(submit.as_mut()).is_pending());
        let _ = profile.admission.close();
        release.send(()).unwrap();
        let error = submit.await.unwrap_err();
        assert!(error.is_retryable(), "{error}");
        assert!(error.to_string().contains("profile session changed"));
        blocker.await.unwrap().unwrap();
        assert!(saved(&profile, OPERATION).is_none());
    }

    #[tokio::test]
    async fn acknowledgement_after_profile_lock_is_not_recorded_and_stays_uncertain() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let hash = tx_builder::compute_tx_hash(&bytes).unwrap();
        let admission = profile.admission.clone();
        let result = submit_with(&journal, OPERATION, &bytes, CONTEXT, |_| async move {
            let _ = admission.close();
            Ok(hash)
        })
        .await
        .unwrap();
        assert_eq!(result.status, SubmissionStatus::OutcomeUnknown);
        assert!(result
            .last_error
            .unwrap()
            .contains("profile session changed"));
        let stored = saved(&profile, OPERATION).unwrap();
        assert_eq!(stored.status, SubmissionStatus::OutcomeUnknown);
        assert_eq!(stored.last_error, None);
    }

    #[tokio::test]
    async fn client_timeout_after_post_is_uncertain_and_recovery_never_reposts() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected = tx_builder::compute_tx_hash(&bytes).unwrap();
        let known = expected.clone();
        let chain = FakeChain::start(move |method, path, _| {
            if (method, path) == ("POST", "/tx/submit") {
                Reply::Stall
            } else if method == "GET" && path == format!("/txs/{known}") {
                Reply::Json(
                    200,
                    serde_json::json!({"hash": known, "slot": 42, "valid_contract": true})
                        .to_string(),
                )
            } else {
                Reply::Json(404, "{}".into())
            }
        })
        .await;
        let client = chain.client(test_chain::SHORT_LIMITS);
        let uncertain = submit_once(&journal, &client, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        assert_eq!(uncertain.status, SubmissionStatus::OutcomeUnknown);
        assert_eq!(uncertain.tx_hash, expected);
        assert!(uncertain.last_error.is_some());
        let retry = submit_once(
            &journal,
            &client,
            OPERATION,
            &signed_transaction(300_000),
            CONTEXT,
        )
        .await
        .unwrap();
        assert_eq!(retry, uncertain);
        let recovered = reconcile_at(&journal, &client, OPERATION, None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(recovered.status, SubmissionStatus::Confirmed);
        assert_eq!(recovered.confirmed_slot, Some(42));
        assert_eq!(
            chain.requests(),
            vec![
                "POST /tx/submit".to_string(),
                format!("GET /txs/{expected}")
            ]
        );
    }

    #[tokio::test]
    async fn conflicting_recovery_context_does_not_replace_original() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let original = uncertain(&journal).await;
        let result = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(200_000),
            r#"{"version":2}"#,
            |_| async { panic!("conflicting intent must not send") },
        )
        .await;
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("different recovery context"));
        assert_eq!(saved(&profile, OPERATION), Some(original));
        assert!(!crate::domain::sync::SYNCABLE_TABLES.contains(&"chain_submissions"));
    }

    #[tokio::test]
    async fn disabled_durable_commits_refuse_submission_before_transport() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        with_database(&profile.db, |conn| {
            conn.pragma_update(None, "synchronous", "NORMAL")
                .map_err(|e| e.to_string())
        })
        .unwrap();
        let result = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(200_000),
            CONTEXT,
            |_| async { panic!("weak checkpoint must not send") },
        )
        .await;
        assert!(result.unwrap_err().to_string().contains("synchronous FULL"));
        assert!(saved(&profile, OPERATION).is_none());
    }

    #[tokio::test]
    async fn overlapping_batch_rolls_back_checkpoint_and_new_members_before_sending() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let (started, receiving) = tokio::sync::oneshot::channel();
        let task_journal = journal.clone();
        let task_bytes = bytes.clone();
        let first = tokio::spawn(async move {
            submit_members_with(
                &task_journal,
                OPERATION,
                &task_bytes,
                CONTEXT,
                &[Member {
                    kind: "claim",
                    id: "shared",
                }],
                |_| async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<String, String>>().await
                },
            )
            .await
        });
        receiving.await.unwrap();
        let other = Operation {
            id: "overlapping-batch",
            ..OPERATION
        };
        let result = submit_members_with(
            &journal,
            other,
            &bytes,
            CONTEXT,
            &[
                Member {
                    kind: "claim",
                    id: "fresh",
                },
                Member {
                    kind: "claim",
                    id: "shared",
                },
            ],
            |_| async { panic!("overlapping batch must not POST") },
        )
        .await;
        assert!(result.unwrap_err().to_string().contains("already reserved"));
        assert!(saved(&profile, other).is_none());
        let members: i64 = with_database(&profile.db, |conn| {
            conn.query_row("SELECT COUNT(*) FROM chain_submission_members", [], |row| {
                row.get(0)
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(members, 1, "the fresh reservation must roll back too");
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        assert!(saved(&profile, OPERATION).is_some());
    }

    #[tokio::test]
    async fn repeated_batch_cannot_change_its_member_set() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let member = Member {
            kind: "claim",
            id: "original",
        };
        let first =
            submit_members_with(&journal, OPERATION, &bytes, CONTEXT, &[member], |_| async {
                Err("response lost".into())
            })
            .await
            .unwrap();
        let retry =
            submit_members_with(&journal, OPERATION, &bytes, CONTEXT, &[member], |_| async {
                panic!("duplicate send")
            })
            .await
            .unwrap();
        assert_eq!(retry, first);
        assert!(submit_members_with(
            &journal,
            OPERATION,
            &bytes,
            CONTEXT,
            &[Member {
                kind: "claim",
                id: "different"
            }],
            |_| async { panic!("different members must not send") }
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("different members"));
        assert!(!crate::domain::sync::SYNCABLE_TABLES.contains(&"chain_submission_members"));
    }

    #[tokio::test]
    async fn failed_script_receipt_is_terminal_but_never_successful_execution() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        uncertain(&journal).await;
        let failed = reconcile_with(&journal, OPERATION, |hash| async {
            Ok(Some(TransactionReceipt {
                hash,
                slot: 42,
                valid_contract: false,
                block_height: None,
                block_time: None,
            }))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(failed.status, SubmissionStatus::FailedOnChain);
        assert_eq!(failed.confirmed_slot, Some(42));
        assert!(failed
            .last_error
            .as_ref()
            .unwrap()
            .contains("script execution failed"));
        let repeated = submit_with(
            &journal,
            OPERATION,
            &signed_transaction(300_000),
            CONTEXT,
            |_| async { panic!("failed execution must not authorize automatic replacement") },
        )
        .await
        .unwrap();
        assert_eq!(repeated, failed);
        let repeated = reconcile_with(&journal, OPERATION, |_| async {
            panic!("terminal receipt is already saved")
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(repeated, failed);
    }

    #[tokio::test]
    async fn legacy_confirmation_without_receipt_requires_revalidation() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        uncertain(&journal).await;
        with_database(&profile.db, |conn| {
            conn.execute("UPDATE chain_submissions SET status = 'confirmed'", [])
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .unwrap();
        let failed = reconcile_with(&journal, OPERATION, |hash| async {
            Ok(Some(TransactionReceipt {
                hash,
                slot: 42,
                valid_contract: false,
                block_height: None,
                block_time: None,
            }))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(failed.status, SubmissionStatus::FailedOnChain);
    }

    #[tokio::test]
    async fn unrelated_receipt_cannot_certify_original_transaction() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let original = uncertain(&journal).await;
        let result = reconcile_with(&journal, OPERATION, |_| async {
            Ok(Some(TransactionReceipt {
                hash: "0".repeat(64),
                slot: 42,
                valid_contract: true,
                block_height: None,
                block_time: None,
            }))
        })
        .await;
        assert!(result.unwrap_err().contains("hash mismatch"));
        assert_eq!(saved(&profile, OPERATION), Some(original));
    }

    #[tokio::test]
    async fn interrupted_http_post_recovers_with_get_of_original_hash_only() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected = tx_builder::compute_tx_hash(&bytes).unwrap();
        let (posted, receiving) = tokio::sync::oneshot::channel();
        let posted = std::sync::Mutex::new(Some(posted));
        let known = expected.clone();
        let chain = FakeChain::start(move |method, path, body| {
            if (method, path) == ("POST", "/tx/submit") {
                // Keep the first connection open without an acknowledgement.
                if let Some(posted) = posted.lock().unwrap().take() {
                    posted.send(body.to_vec()).unwrap();
                }
                Reply::Stall
            } else if method == "GET" && path == format!("/txs/{known}") {
                Reply::Json(
                    200,
                    serde_json::json!({"hash": known, "slot": 42, "valid_contract": true})
                        .to_string(),
                )
            } else {
                Reply::Json(404, "{}".into())
            }
        })
        .await;
        let client = chain.client(crate::cardano::chain_http::RequestLimits::PRODUCTION);
        let task_journal = journal.clone();
        let task_client = client.clone();
        let task_bytes = bytes.clone();
        let submit = tokio::spawn(async move {
            submit_once(&task_journal, &task_client, OPERATION, &task_bytes, CONTEXT).await
        });
        let received = tokio::time::timeout(std::time::Duration::from_secs(5), receiving)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(received, bytes);
        submit.abort();
        assert!(submit.await.unwrap_err().is_cancelled());
        let stored = saved(&profile, OPERATION).unwrap();
        assert_eq!(stored.status, SubmissionStatus::OutcomeUnknown);
        assert_eq!(stored.tx_hash, expected);
        let recovered = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reconcile_at(&journal, &client, OPERATION, None),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap();
        assert_eq!(recovered.status, SubmissionStatus::Confirmed);
        assert_eq!(
            chain.requests(),
            vec![
                "POST /tx/submit".to_string(),
                format!("GET /txs/{expected}")
            ]
        );
    }
    #[tokio::test]
    async fn transaction_without_validity_upper_bound_is_never_journaled() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let unbounded = transaction(200_000, None, &[(0x42, 0)], &[]);
        let error = submit_with(&journal, OPERATION, &unbounded, CONTEXT, |_| async {
            panic!("an unbounded transaction must not send")
        })
        .await
        .unwrap_err();
        assert!(!error.is_retryable());
        assert!(
            error.to_string().contains("validity upper bound"),
            "{error}"
        );
        assert!(saved(&profile, OPERATION).is_none());
    }

    fn outpoint(byte: u8, index: u64) -> Outpoint {
        Outpoint {
            tx_hash: format!("{byte:02x}").repeat(32),
            index,
        }
    }

    fn reserved_at(profile: &TestProfile, tip: u64) -> Vec<Outpoint> {
        let reserved = with_database(&profile.db, |conn| reserved_outpoints(conn, tip)).unwrap();
        let mut outpoints: Vec<Outpoint> = reserved.iter().cloned().collect();
        outpoints.sort();
        outpoints
    }

    async fn journal_spending(
        journal: &Journal,
        id: &'static str,
        ttl: u64,
        inputs: &[(u8, u64)],
        collateral: &[(u8, u64)],
        accepted: bool,
    ) -> Submission {
        let bytes = transaction(200_000, Some(ttl), inputs, collateral);
        let hash = tx_builder::compute_tx_hash(&bytes).unwrap();
        let operation = Operation { kind: "test", id };
        submit_with(journal, operation, &bytes, CONTEXT, |_| async move {
            if accepted {
                Ok(hash)
            } else {
                Err("BadInputsUTxO".into())
            }
        })
        .await
        .unwrap()
    }

    async fn include(journal: &Journal, id: &'static str, valid_contract: bool) -> Submission {
        reconcile_with(journal, Operation { kind: "test", id }, |hash| async move {
            Ok(Some(TransactionReceipt {
                hash,
                slot: 42,
                valid_contract,
                block_height: None,
                block_time: None,
            }))
        })
        .await
        .unwrap()
        .unwrap()
    }

    #[tokio::test]
    async fn every_status_reserves_inputs_and_collateral_until_its_window_ends() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let unknown = journal_spending(&journal, "unknown", TTL, &[(1, 0)], &[(2, 1)], false).await;
        assert_eq!(unknown.status, SubmissionStatus::OutcomeUnknown);
        let submitted = journal_spending(&journal, "submitted", TTL, &[(3, 0)], &[], true).await;
        assert_eq!(submitted.status, SubmissionStatus::Submitted);
        journal_spending(&journal, "confirmed", TTL, &[(4, 0)], &[], true).await;
        assert_eq!(
            include(&journal, "confirmed", true).await.status,
            SubmissionStatus::Confirmed
        );
        journal_spending(&journal, "script-failed", TTL, &[(5, 0)], &[(6, 0)], true).await;
        assert_eq!(
            include(&journal, "script-failed", false).await.status,
            SubmissionStatus::FailedOnChain
        );
        let later = TTL * 2;
        journal_spending(&journal, "later", later, &[(7, 2)], &[], true).await;

        let all = vec![
            outpoint(1, 0),
            outpoint(2, 1),
            outpoint(3, 0),
            outpoint(4, 0),
            outpoint(5, 0),
            outpoint(6, 0),
            outpoint(7, 2),
        ];
        assert_eq!(reserved_at(&profile, 0), all);
        // 1,800 slots past the bound is still inside the window.
        assert_eq!(reserved_at(&profile, TTL + 1_800), all);
        assert_eq!(reserved_at(&profile, TTL + 1_801), vec![outpoint(7, 2)]);
        assert_eq!(reserved_at(&profile, later + 1_801), Vec::new());
    }

    #[tokio::test]
    async fn reservations_decode_only_transactions_inside_their_window() {
        let profile = TestProfile::migrated();
        journal_spending(&profile.background(), "live", TTL, &[(1, 0)], &[], true).await;
        // A long-settled row whose bytes no longer decode: outside the
        // window, it is never read.
        profile.with_conn(|conn| {
            conn.execute(
                "INSERT INTO chain_submissions (network, operation_kind, operation_id, tx_hash,
                     signed_cbor, invalid_from_slot, context_json, status)
                 VALUES ('cardano-preprod', 'test', 'settled', ?1, X'00', 10, '{}', 'confirmed')",
                ["e".repeat(64)],
            )
            .unwrap()
        });
        assert_eq!(reserved_at(&profile, TTL), vec![outpoint(1, 0)]);
    }

    #[tokio::test]
    async fn reservations_survive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.db");
        let key = [9; 32];
        let database = Database::open_encrypted(&path, &key).unwrap();
        database.run_migrations().unwrap();
        let before = TestProfile::new(database);
        // The node crashes after sending, before any response is recorded.
        let bytes = transaction(200_000, Some(TTL), &[(1, 0)], &[(2, 0)]);
        let task_journal = before.background();
        let (started, sending) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            submit_with(&task_journal, OPERATION, &bytes, CONTEXT, |_| async move {
                started.send(()).unwrap();
                std::future::pending::<Result<String, String>>().await
            })
            .await
        });
        sending.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        drop(before);

        let after = TestProfile::new(Database::open_encrypted(&path, &key).unwrap());
        assert_eq!(
            reserved_at(&after, TTL),
            vec![outpoint(1, 0), outpoint(2, 0)]
        );
    }

    #[tokio::test]
    async fn rejected_transaction_expires_only_after_its_window_and_releases_its_outpoints() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let ledger = FakeLedger::at_tip(TTL - 100);
        ledger.reject_submissions("BadInputsUTxO");
        let bytes = transaction(200_000, Some(TTL), &[(1, 0)], &[(2, 0)]);
        let rejected = submit_once(&journal, &ledger, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        assert_eq!(rejected.status, SubmissionStatus::OutcomeUnknown);

        for tip in [None, Some(TTL), Some(TTL + EXPIRY_MARGIN_SLOTS)] {
            let pending = reconcile_at(&journal, &ledger, OPERATION, tip)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(pending.status, SubmissionStatus::OutcomeUnknown, "{tip:?}");
        }
        assert_eq!(
            reserved_at(&profile, TTL),
            vec![outpoint(1, 0), outpoint(2, 0)]
        );

        let expired = reconcile_at(
            &journal,
            &ledger,
            OPERATION,
            Some(TTL + EXPIRY_MARGIN_SLOTS + 1),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(expired.status, SubmissionStatus::Expired);
        assert_eq!(expired.tx_hash, rejected.tx_hash);
        // Released at once, even at a tip still inside the original window.
        assert_eq!(reserved_at(&profile, TTL), Vec::new());

        // Terminal: no more receipt queries, and the operation is not resent.
        let again = reconcile_with(&journal, OPERATION, |_| async {
            panic!("an expired transaction is not polled")
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(again, expired);
        let repeated = submit_with(&journal, OPERATION, &bytes, CONTEXT, |_| async {
            panic!("an expired operation is not resent by submit_once")
        })
        .await
        .unwrap();
        assert_eq!(repeated, expired);
        assert_eq!(ledger.submissions().len(), 1);
    }

    #[tokio::test]
    async fn provider_error_never_expires() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let original = uncertain(&journal).await;
        let result = reconcile_at_with(&journal, OPERATION, Some(TTL * 10), |_| async {
            Err("provider timed out".into())
        })
        .await;
        assert!(result.is_err());
        assert_eq!(saved(&profile, OPERATION), Some(original));
    }

    #[tokio::test]
    async fn receipt_inside_the_margin_confirms_instead_of_expiring() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let ledger = FakeLedger::at_tip(TTL - 100);
        let bytes = signed_transaction(200_000);
        let sent = submit_once(&journal, &ledger, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        // Included late but before its bound; seen only once the tip is past
        // the bound, inside the margin.
        ledger.include(&sent.tx_hash, TTL - 1);
        let confirmed = reconcile_at(&journal, &ledger, OPERATION, Some(TTL + 900))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(confirmed.status, SubmissionStatus::Confirmed);
        assert_eq!(confirmed.confirmed_slot, Some(TTL - 1));
        let later = reconcile_at(&journal, &ledger, OPERATION, Some(TTL * 10))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(later, confirmed);
    }

    #[tokio::test]
    async fn expired_entry_leaves_the_recovery_scan_once_its_projection_commits() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        uncertain(&journal).await;
        let expired =
            reconcile_at_with(&journal, OPERATION, Some(TTL * 10), |_| async { Ok(None) })
                .await
                .unwrap()
                .unwrap();
        assert_eq!(expired.status, SubmissionStatus::Expired);
        let unapplied = |profile: &TestProfile| {
            with_database(&profile.db, |conn| {
                unapplied_operations(conn, OPERATION.kind, 10)
            })
            .unwrap()
        };
        assert_eq!(unapplied(&profile), vec![OPERATION.id.to_owned()]);
        with_database(&profile.db, |conn| {
            let tx = rusqlite::Transaction::new_unchecked(
                conn,
                rusqlite::TransactionBehavior::Immediate,
            )
            .map_err(|e| e.to_string())?;
            mark_applied(&tx, OPERATION)?;
            tx.commit().map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(unapplied(&profile).is_empty());
    }

    const CLAIM: Member<'static> = Member {
        kind: "claim",
        id: "alice",
    };

    /// Journal `bytes` with one member, rejected on send, then expire it.
    async fn expired_with_member(journal: &Journal, bytes: &[u8]) -> Submission {
        submit_members_with(journal, OPERATION, bytes, CONTEXT, &[CLAIM], |_| async {
            Err("BadInputsUTxO".into())
        })
        .await
        .unwrap();
        let expired = reconcile_at_with(journal, OPERATION, Some(TTL * 10), |_| async { Ok(None) })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(expired.status, SubmissionStatus::Expired);
        expired
    }

    #[tokio::test]
    async fn replacing_an_expired_operation_keeps_the_expired_bytes_as_history() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let old_bytes = transaction(200_000, Some(TTL), &[(1, 0)], &[(2, 0)]);
        let expired = expired_with_member(&journal, &old_bytes).await;

        let ledger = FakeLedger::at_tip(TTL * 10);
        let new_ttl = TTL * 20;
        let new_bytes = transaction(200_000, Some(new_ttl), &[(3, 0)], &[(4, 0)]);
        let replaced = replace_expired(&journal, &ledger, OPERATION, &new_bytes, CONTEXT, &[CLAIM])
            .await
            .unwrap();
        assert_eq!(replaced.status, SubmissionStatus::Submitted);
        assert_eq!(
            replaced.tx_hash,
            tx_builder::compute_tx_hash(&new_bytes).unwrap()
        );
        assert_eq!(replaced.context_json, CONTEXT);
        assert_eq!(saved(&profile, OPERATION), Some(replaced.clone()));
        assert_eq!(ledger.submissions(), vec![(replaced.tx_hash, new_bytes)]);

        let history = with_database(&profile.db, |conn| history(conn, OPERATION)).unwrap();
        assert_eq!(
            history,
            vec![ExpiredSubmission {
                tx_hash: expired.tx_hash,
                signed_cbor: old_bytes,
                last_error: expired.last_error,
            }]
        );
        // The replacement reserves its own outpoints; the expired ones stay free.
        assert_eq!(
            reserved_at(&profile, TTL),
            vec![outpoint(3, 0), outpoint(4, 0)]
        );
        // Its member stays bound to the operation.
        let other = Operation {
            id: "other-batch",
            ..OPERATION
        };
        assert!(submit_members_with(
            &journal,
            other,
            &transaction(200_000, Some(new_ttl), &[(5, 0)], &[]),
            CONTEXT,
            &[CLAIM],
            |_| async { panic!("a bound member must not send") },
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("already reserved"));
    }

    #[tokio::test]
    async fn only_an_expired_operation_with_the_same_intent_can_be_replaced() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let ledger = FakeLedger::at_tip(TTL);
        let new_bytes = transaction(200_000, Some(TTL * 20), &[(3, 0)], &[]);
        let refused = |result: Result<Submission, SubmitError>, reason: &str| {
            let error = result.unwrap_err();
            assert!(!error.is_retryable(), "{error}");
            assert!(error.to_string().contains(reason), "{error}");
        };

        refused(
            replace_expired(&journal, &ledger, OPERATION, &new_bytes, CONTEXT, &[CLAIM]).await,
            "no journaled transaction",
        );
        let old_bytes = transaction(200_000, Some(TTL), &[(1, 0)], &[]);
        let pending = submit_members_with(
            &journal,
            OPERATION,
            &old_bytes,
            CONTEXT,
            &[CLAIM],
            |_| async { Err("response lost".into()) },
        )
        .await
        .unwrap();
        refused(
            replace_expired(&journal, &ledger, OPERATION, &new_bytes, CONTEXT, &[CLAIM]).await,
            "has not expired",
        );
        assert_eq!(saved(&profile, OPERATION), Some(pending));

        let expired =
            reconcile_at_with(&journal, OPERATION, Some(TTL * 10), |_| async { Ok(None) })
                .await
                .unwrap()
                .unwrap();
        refused(
            replace_expired(
                &journal,
                &ledger,
                OPERATION,
                &new_bytes,
                r#"{"version":2}"#,
                &[CLAIM],
            )
            .await,
            "different recovery context",
        );
        refused(
            replace_expired(&journal, &ledger, OPERATION, &new_bytes, CONTEXT, &[]).await,
            "different members",
        );
        refused(
            replace_expired(&journal, &ledger, OPERATION, &old_bytes, CONTEXT, &[CLAIM]).await,
            "new transaction",
        );
        refused(
            replace_expired(
                &journal,
                &ledger,
                OPERATION,
                &transaction(200_000, None, &[(3, 0)], &[]),
                CONTEXT,
                &[CLAIM],
            )
            .await,
            "validity upper bound",
        );
        assert_eq!(saved(&profile, OPERATION), Some(expired));
        assert!(with_database(&profile.db, |conn| history(conn, OPERATION))
            .unwrap()
            .is_empty());
        assert!(ledger.submissions().is_empty());
    }

    type RecordedRelayTxs = std::sync::Arc<std::sync::Mutex<Vec<(u16, Vec<u8>)>>>;

    /// Spawn a loopback Ouroboros N2N relay that accepts one transaction via
    /// `TxSubmission` v2 and records `(era_tag, raw_tx_cbor)`.
    async fn spawn_accepting_loopback_relay(
        magic: u64,
    ) -> (RelayTarget, RecordedRelayTxs, tokio::task::JoinHandle<()>) {
        use pallas_network::facades::PeerServer;
        use pallas_network::miniprotocols::txsubmission;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded_server = recorded.clone();
        let handle = tokio::spawn(async move {
            let mut peer = PeerServer::accept(&listener, magic).await.unwrap();
            let txsub = peer.txsubmission();
            txsub.wait_for_init().await.unwrap();
            txsub
                .acknowledge_and_request_tx_ids(true, 0, 10)
                .await
                .unwrap();
            let ids = match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::TxIds(ids) => ids,
                _ => panic!("expected Reply::TxIds"),
            };
            txsub
                .request_txs(ids.into_iter().map(|entry| entry.0).collect())
                .await
                .unwrap();
            let bodies = match txsub.receive_next_reply().await.unwrap() {
                txsubmission::Reply::Txs(bodies) => bodies,
                _ => panic!("expected Reply::Txs"),
            };
            {
                let mut guard = recorded_server.lock().unwrap();
                for body in bodies {
                    guard.push((body.0, body.1));
                }
            }
            txsub
                .acknowledge_and_request_tx_ids(true, 1, 10)
                .await
                .unwrap();
            let _ = txsub.receive_next_reply().await;
            peer.abort().await;
        });
        (RelayTarget::new("127.0.0.1", port), recorded, handle)
    }

    /// Spawn a loopback N2N relay configured with a different network magic so
    /// it refuses the client's handshake with `MsgRefuse`.
    async fn spawn_refusing_loopback_relay(
        server_magic: u64,
    ) -> (RelayTarget, tokio::task::JoinHandle<()>) {
        use pallas_network::facades::PeerServer;
        use pallas_network::miniprotocols::handshake::n2n;
        use pallas_network::multiplexer::Bearer;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (bearer, _) = Bearer::accept_tcp(&listener).await.unwrap();
            let mut peer = PeerServer::new(bearer);
            let _ = peer
                .handshake()
                .handshake(n2n::VersionTable::v7_and_above(server_magic))
                .await;
            // Allow the muxer task to flush MsgRefuse before aborting.
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            peer.abort().await;
        });
        (RelayTarget::new("127.0.0.1", port), handle)
    }

    fn fast_relay_limits() -> RelaySubmitLimits {
        RelaySubmitLimits {
            connect: std::time::Duration::from_secs(2),
            handshake: std::time::Duration::from_secs(2),
            total: std::time::Duration::from_secs(5),
        }
    }

    #[tokio::test]
    async fn submission_succeeds_via_loopback_relay_when_http_provider_fails() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected_hash = tx_builder::compute_tx_hash(&bytes).unwrap();

        let provider_failed = std::sync::Arc::new(tokio::sync::Notify::new());
        let notify_failed = provider_failed.clone();
        let chain = FakeChain::start(move |_, _, _| {
            notify_failed.notify_one();
            Reply::Json(503, r#"{"error":"submit route blocked"}"#.into())
        })
        .await;

        let (relay_target, recorded, server) = spawn_accepting_loopback_relay(1).await;
        let client = chain
            .client(test_chain::SHORT_LIMITS)
            .with_relays(vec![relay_target], 1)
            .with_relay_limits(fast_relay_limits());

        let submitted = submit_once(&journal, &client, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        server.await.unwrap();
        // Wait briefly in case the loopback relay beat the loopback HTTP 503.
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            provider_failed.notified(),
        )
        .await;

        assert_eq!(submitted.status, SubmissionStatus::Submitted);
        assert_eq!(submitted.tx_hash, expected_hash);
        assert_eq!(submitted.last_error, None);
        let captured = recorded.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].0, 6, "Conway N2N era tag");
        assert_eq!(captured[0].1, bytes);
    }

    #[tokio::test]
    async fn refused_relay_handshake_is_non_fatal_when_another_route_succeeds() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected_hash = tx_builder::compute_tx_hash(&bytes).unwrap();

        // Case 1: provider fails + one relay refuses handshake + second relay accepts.
        let chain =
            FakeChain::start(|_, _, _| Reply::Json(500, r#"{"error":"provider error"}"#.into()))
                .await;
        let (bad_relay, bad_server) = spawn_refusing_loopback_relay(764_824_073).await;
        let (good_relay, recorded, good_server) = spawn_accepting_loopback_relay(1).await;

        let client = chain
            .client(test_chain::SHORT_LIMITS)
            .with_relays(vec![bad_relay, good_relay], 1)
            .with_relay_limits(fast_relay_limits());

        let submitted = submit_once(&journal, &client, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        bad_server.await.unwrap();
        good_server.await.unwrap();

        assert_eq!(submitted.status, SubmissionStatus::Submitted);
        assert_eq!(submitted.tx_hash, expected_hash);
        assert_eq!(recorded.lock().unwrap().as_slice(), &[(6, bytes.clone())]);

        // Case 2: relay refuses handshake first, then HTTP provider accepts.
        let (bad_relay_2, bad_server_2) = spawn_refusing_loopback_relay(764_824_073).await;
        let expected_for_provider = expected_hash.clone();
        let accepted = fanout_submit(
            || async move {
                // Ensure the relay handshake refusal completes before the HTTP
                // provider answers, proving a refused relay never aborts the
                // submission.
                bad_server_2.await.unwrap();
                Ok(expected_for_provider)
            },
            &[bad_relay_2],
            1,
            fast_relay_limits(),
            &bytes,
        )
        .await
        .unwrap();

        assert_eq!(accepted, expected_hash);
    }

    #[tokio::test]
    async fn all_routes_failing_records_outcome_unknown_until_receipt_confirms() {
        let profile = TestProfile::migrated();
        let journal = profile.background();
        let bytes = signed_transaction(200_000);
        let expected_hash = tx_builder::compute_tx_hash(&bytes).unwrap();

        let chain = FakeChain::start(|_, _, _| {
            Reply::Json(503, r#"{"error":"submit unavailable"}"#.into())
        })
        .await;
        let (bad_relay, bad_server) = spawn_refusing_loopback_relay(764_824_073).await;

        let client = chain
            .client(test_chain::SHORT_LIMITS)
            .with_relays(vec![bad_relay], 1)
            .with_relay_limits(fast_relay_limits());

        let unknown = submit_once(&journal, &client, OPERATION, &bytes, CONTEXT)
            .await
            .unwrap();
        bad_server.await.unwrap();

        assert_eq!(unknown.status, SubmissionStatus::OutcomeUnknown);
        let err = unknown.last_error.as_deref().unwrap_or("");
        assert!(
            err.contains("provider(http)"),
            "missing provider error: {err}"
        );
        assert!(
            err.contains("refused N2N handshake"),
            "missing refused handshake error: {err}"
        );

        // Inclusion observed through receipt remains the confirmation authority.
        let confirmed = reconcile_with(&journal, OPERATION, |hash| async move {
            assert_eq!(hash, expected_hash);
            Ok(Some(TransactionReceipt {
                hash,
                slot: 123,
                valid_contract: true,
                block_time: None,
                block_height: None,
            }))
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(confirmed.status, SubmissionStatus::Confirmed);
    }
}
