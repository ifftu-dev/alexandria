//! The App Attest key of an attested hosted attempt, kept with the profile.
//!
//! An attempt for a role requiring `device_attested` registers an App Attest
//! key when it opens and asserts every answer and the close with it. The key
//! id is stored against the attempt (the service origin and the attempt id)
//! in the profile database, so an attempt resumed after the app restarts
//! asserts with the key it registered. The profile database is the
//! profile's own SQLCipher database: the key id is encrypted at rest and
//! seen by no other profile.
//!
//! The row is written once the service has accepted the open, read for each
//! asserted request, and deleted when the service confirms the attempt
//! closed or reports it gone (`not_found`). Opening an attempt also deletes
//! rows older than [`KEY_RETENTION_SECS`], longer than any attempt stays
//! open, so a lapsed attempt leaves nothing behind.
//!
//! The organisation an attempt was opened for is kept and forgotten with it:
//! every later step is decided for that organisation ([`crate::outbound`]).
//!
//! [`HostedService`] holds no database: the calls here take the key from an
//! [`AttemptKeys`] store and pass it in. The key id never appears in a log
//! line, and [`AttemptKeyId`]'s `Debug` leaves it out.

use std::future::Future;

use rusqlite::{params, Connection, OptionalExtension};

use super::wire::{AnswerBody, AttemptState, CloseBody, CloseReply, Consent};
use super::{HostedError, HostedService, PlatformKey};
use crate::outbound::Counterparty;

/// How long a stored key outlives its attempt at most: a day, longer than
/// any attempt can stay open.
pub const KEY_RETENTION_SECS: i64 = 24 * 60 * 60;

/// The App Attest key id an attested attempt registered. Its `Debug` leaves
/// the id out.
#[derive(Clone, PartialEq, Eq)]
pub struct AttemptKeyId(String);

impl AttemptKeyId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for AttemptKeyId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AttemptKeyId(..)")
    }
}

// ── The table ─────────────────────────────────────────────────────

/// Keep `key` for `attempt` on `origin`, registered at `now` (unix seconds).
pub fn store(
    conn: &Connection,
    origin: &str,
    attempt: &str,
    key: &AttemptKeyId,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO hosted_attempt_keys (origin, attempt_id, key_id, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![origin, attempt, key.as_str(), now],
    )?;
    Ok(())
}

/// The key `attempt` on `origin` registered, if this profile kept one.
pub fn find(
    conn: &Connection,
    origin: &str,
    attempt: &str,
) -> rusqlite::Result<Option<AttemptKeyId>> {
    conn.query_row(
        "SELECT key_id FROM hosted_attempt_keys WHERE origin = ?1 AND attempt_id = ?2",
        params![origin, attempt],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map(|id| id.map(AttemptKeyId))
}

/// Keep which organisation `attempt` on `origin` was opened for.
pub fn store_organisation(
    conn: &Connection,
    origin: &str,
    attempt: &str,
    to: &Counterparty,
    now: i64,
) -> rusqlite::Result<()> {
    let Some(name) = &to.name else {
        return Ok(());
    };
    conn.execute(
        "INSERT OR REPLACE INTO hosted_attempt_organisations
             (origin, attempt_id, org_domain, org_name, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![origin, attempt, to.domain, name, now],
    )?;
    Ok(())
}

/// The organisation `attempt` on `origin` was opened for. One this profile
/// kept none for is an organisation nothing is known of.
pub fn organisation(
    conn: &Connection,
    origin: &str,
    attempt: &str,
) -> rusqlite::Result<Counterparty> {
    conn.query_row(
        "SELECT org_domain, org_name FROM hosted_attempt_organisations
         WHERE origin = ?1 AND attempt_id = ?2",
        params![origin, attempt],
        |r| {
            let name: String = r.get(1)?;
            Ok(Counterparty::organisation(origin, r.get(0)?, &name))
        },
    )
    .optional()
    .map(|to| to.unwrap_or_else(|| Counterparty::at(origin)))
}

/// Forget the key and organisation of `attempt` on `origin`.
pub fn forget(conn: &Connection, origin: &str, attempt: &str) -> rusqlite::Result<()> {
    for table in ["hosted_attempt_keys", "hosted_attempt_organisations"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE origin = ?1 AND attempt_id = ?2"),
            params![origin, attempt],
        )?;
    }
    Ok(())
}

/// Forget every key and organisation stored more than [`KEY_RETENTION_SECS`]
/// before `now`.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    for table in ["hosted_attempt_keys", "hosted_attempt_organisations"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE created_at < ?1"),
            params![now - KEY_RETENTION_SECS],
        )?;
    }
    Ok(())
}

// ── The calls that use it ─────────────────────────────────────────

/// Where the commands keep attempt keys: the profile database, reached
/// through whatever runs database work for the caller.
pub trait AttemptKeys {
    fn find(
        &self,
        origin: &str,
        attempt: &str,
    ) -> impl Future<Output = Result<Option<AttemptKeyId>, String>> + Send;
    /// Prune keys older than [`KEY_RETENTION_SECS`], then keep `key`, if any,
    /// for `attempt`.
    fn opened(
        &self,
        origin: &str,
        attempt: &str,
        key: Option<AttemptKeyId>,
    ) -> impl Future<Output = Result<(), String>> + Send;
    fn forget(
        &self,
        origin: &str,
        attempt: &str,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

/// Forget the attempt's key when `result` says the attempt is gone. A
/// failure to forget is logged and left to the next open's prune.
async fn forget_if_gone<T>(
    keys: &impl AttemptKeys,
    service: &HostedService,
    attempt: &str,
    result: &Result<T, HostedError>,
) {
    if matches!(result, Err(e) if e.is_not_found()) {
        forget_quietly(keys, service, attempt).await;
    }
}

async fn forget_quietly(keys: &impl AttemptKeys, service: &HostedService, attempt: &str) {
    if let Err(error) = keys.forget(service.origin(), attempt).await {
        log::debug!(target: "hosted_attempt", "attempt {attempt}: key not forgotten: {error}");
    }
}

/// Open an attempt and keep the key it registered, if any. Older keys are
/// pruned first.
pub async fn open(
    service: &HostedService,
    keys: &impl AttemptKeys,
    invite: &str,
    consent: &Consent,
    attested: bool,
    platform: &dyn PlatformKey,
) -> Result<AttemptState, HostedError> {
    let opened = service.open(invite, consent, attested, platform).await?;
    let attempt = opened.attempt_id().to_string();
    keys.opened(service.origin(), &attempt, opened.device_key.clone())
        .await
        .map_err(|e| HostedError::Device(format!("the attempt's key was not kept: {e}")))?;
    opened.into_state()
}

/// Resume an attempt; its key is forgotten once the service reports it gone.
pub async fn resume(
    service: &HostedService,
    keys: &impl AttemptKeys,
    attempt: &str,
) -> Result<AttemptState, HostedError> {
    let result = service.resume(attempt).await;
    forget_if_gone(keys, service, attempt, &result).await;
    result
}

/// Answer the current item, asserted with the attempt's stored key.
pub async fn answer(
    service: &HostedService,
    keys: &impl AttemptKeys,
    attempt: &str,
    body: &AnswerBody,
    platform: &dyn PlatformKey,
) -> Result<AttemptState, HostedError> {
    let key = keys
        .find(service.origin(), attempt)
        .await
        .map_err(HostedError::Device)?;
    let result = service.answer(attempt, body, platform, key.as_ref()).await;
    forget_if_gone(keys, service, attempt, &result).await;
    result
}

/// Close the attempt, asserted with its stored key, which is forgotten once
/// the service confirms the close or reports the attempt gone.
pub async fn close(
    service: &HostedService,
    keys: &impl AttemptKeys,
    attempt: &str,
    body: &CloseBody,
    platform: &dyn PlatformKey,
) -> Result<CloseReply, HostedError> {
    let key = keys
        .find(service.origin(), attempt)
        .await
        .map_err(HostedError::Device)?;
    let result = service.close(attempt, body, platform, key.as_ref()).await;
    if result.is_ok() {
        forget_quietly(keys, service, attempt).await;
    } else {
        forget_if_gone(keys, service, attempt, &result).await;
    }
    result
}

/// What became of a closed attempt. A result read after a failed close
/// confirms the close, so the key is forgotten.
pub async fn result(
    service: &HostedService,
    keys: &impl AttemptKeys,
    attempt: &str,
) -> Result<CloseReply, HostedError> {
    let result = service.result(attempt).await;
    match &result {
        Ok(reply) if reply.attempt.status == "closed" => {
            forget_quietly(keys, service, attempt).await
        }
        _ => forget_if_gone(keys, service, attempt, &result).await,
    }
    result
}
