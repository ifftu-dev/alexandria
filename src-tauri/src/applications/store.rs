//! The application tables. The token is read here and handed only to
//! [`super::portal::Portal`]; nothing that leaves this module for a command
//! carries it.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;

use crate::domain::application::{
    Application, ApplicationDetail, ApplicationEvent, ApplicationForm, ApplicationShare,
    ApplicationState, ListingQuestion, PlannedStage, QuestionCondition, SharePhase,
};

use crate::outbound::{self, Permit, Purpose};

type Result<T> = std::result::Result<T, String>;

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

/// An application with what only the backend sees.
#[derive(Debug, Clone)]
pub struct Held {
    /// Leave to call the application's Cloud, decided when it was read.
    pub permit: Permit,
    pub application: Application,
    pub token: String,
    pub revision: i64,
    pub listing: Value,
    pub form: ApplicationForm,
    pub events: Vec<ApplicationEvent>,
    pub withdraw_key: Option<String>,
    pub withdraw_revision: Option<i64>,
    /// The submission being sent, until its outcome is known.
    pub submit_key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HeldShare {
    pub share: ApplicationShare,
    pub remote_id: Option<String>,
    pub revoke_key: Option<String>,
}

pub struct NewApplication<'a> {
    pub id: &'a str,
    pub opportunity_id: Option<&'a str>,
    pub cloud_origin: &'a str,
    pub org_id: &'a str,
    pub listing_id: &'a str,
    pub listing_revision: i64,
    pub organisation: &'a str,
    pub title: &'a str,
    pub created_at: &'a str,
}

pub fn insert(conn: &Connection, new: &NewApplication<'_>, token: &str) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        conn.execute(
            "INSERT INTO applications (id, opportunity_id, cloud_origin, org_id, listing_id, \
                 listing_revision, organisation, title, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new.id,
                new.opportunity_id,
                new.cloud_origin,
                new.org_id,
                new.listing_id,
                new.listing_revision,
                new.organisation,
                new.title,
                new.created_at
            ],
        )?;
        conn.execute(
            "INSERT INTO application_tokens (application_id, token) VALUES (?1, ?2)",
            params![new.id, token],
        )?;
        Ok::<_, rusqlite::Error>(())
    })
    .map_err(db)
}

pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM applications WHERE id = ?1", [id])
        .map_err(db)?;
    Ok(())
}

/// The draft already open (or waiting for a guardian) on this listing at this Cloud, if any.
pub fn open_draft(
    conn: &Connection,
    origin: &str,
    org_id: &str,
    listing_id: &str,
) -> Result<Option<String>> {
    conn.query_row(
        "SELECT id FROM applications WHERE cloud_origin = ?1 AND org_id = ?2 \
           AND listing_id = ?3 AND state IN ('draft', 'awaiting_guardian') ORDER BY created_at DESC LIMIT 1",
        params![origin, org_id, listing_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(db)
}

const COLUMNS: &str = "a.id, a.opportunity_id, a.cloud_origin, a.org_id, a.listing_id, \
    a.version_id, a.organisation, a.title, a.state, a.public_stage, a.public_stage_label, \
    a.receipt_id, a.share_days, a.created_at, a.submitted_at, a.withdraw_requested_at, \
    a.withdrawn_at, a.last_synced_at";

fn application(r: &Row<'_>) -> rusqlite::Result<Application> {
    let state: String = r.get(8)?;
    Ok(Application {
        id: r.get(0)?,
        opportunity_id: r.get(1)?,
        cloud_origin: r.get(2)?,
        org_id: r.get(3)?,
        listing_id: r.get(4)?,
        version_id: r.get(5)?,
        organisation: r.get(6)?,
        title: r.get(7)?,
        state: ApplicationState::parse(&state).unwrap_or(ApplicationState::Closed),
        public_stage: r.get(9)?,
        public_stage_label: r.get(10)?,
        receipt_id: r.get(11)?,
        share_days: r.get(12)?,
        created_at: r.get(13)?,
        submitted_at: r.get(14)?,
        withdraw_requested_at: r.get(15)?,
        withdrawn_at: r.get(16)?,
        last_synced_at: r.get(17)?,
    })
}

pub fn list(conn: &Connection) -> Result<Vec<Application>> {
    outbound::permit(conn, &Purpose::Opportunities)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM applications a ORDER BY a.created_at DESC, a.id"
        ))
        .map_err(db)?;
    let rows = stmt.query_map([], application).map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

/// One application with its token, to be reached for `purpose`. Refused when
/// the profile may not, so no call can be made for it either.
pub fn held(conn: &Connection, id: &str, purpose: &Purpose) -> Result<Held> {
    let permit = outbound::permit(conn, purpose)?;
    conn.query_row(
        &format!(
            "SELECT {COLUMNS}, t.token, a.revision, a.listing_json, a.form_json, \
                    a.timeline_json, a.withdraw_key, a.withdraw_revision, a.submit_key \
             FROM applications a JOIN application_tokens t ON t.application_id = a.id \
             WHERE a.id = ?1"
        ),
        [id],
        |r| {
            let listing: String = r.get(20)?;
            let form: String = r.get(21)?;
            let events: String = r.get(22)?;
            Ok(Held {
                permit: permit.clone(),
                application: application(r)?,
                token: r.get(18)?,
                revision: r.get(19)?,
                listing: serde_json::from_str(&listing).unwrap_or(Value::Null),
                form: serde_json::from_str(&form).unwrap_or_default(),
                events: serde_json::from_str(&events).unwrap_or_default(),
                withdraw_key: r.get(23)?,
                withdraw_revision: r.get(24)?,
                submit_key: r.get(25)?,
            })
        },
    )
    .optional()
    .map_err(db)?
    .ok_or_else(|| "application not found".to_string())
}

/// Ids of applications with a change Cloud has not acknowledged.
pub fn pending(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT id FROM applications a WHERE a.state = 'withdraw_pending' \
                OR a.submit_key IS NOT NULL \
                OR EXISTS (SELECT 1 FROM application_shares s \
                           WHERE s.application_id = a.id AND s.phase = 'revoke_pending') \
             ORDER BY a.created_at",
        )
        .map_err(db)?;
    let rows = stmt.query_map([], |r| r.get(0)).map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

pub fn shares(conn: &Connection, application_id: &str) -> Result<Vec<HeldShare>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, application_id, credential_id, phase, decision, expires_at, created_at, \
                    revoked_at, remote_id, revoke_key \
             FROM application_shares WHERE application_id = ?1 ORDER BY created_at, id",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([application_id], |r| {
            let phase: String = r.get(3)?;
            Ok(HeldShare {
                share: ApplicationShare {
                    id: r.get(0)?,
                    application_id: r.get(1)?,
                    credential_id: r.get(2)?,
                    phase: SharePhase::parse(&phase).unwrap_or(SharePhase::Revoked),
                    decision: r.get(4)?,
                    expires_at: r.get(5)?,
                    created_at: r.get(6)?,
                    revoked_at: r.get(7)?,
                },
                remote_id: r.get(8)?,
                revoke_key: r.get(9)?,
            })
        })
        .map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

/// The questions the pinned listing asks.
pub fn questions(listing: &Value) -> Vec<ListingQuestion> {
    let Some(items) = listing
        .pointer("/config/questions")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|q| {
            Some(ListingQuestion {
                id: q.get("id")?.as_str()?.to_string(),
                label: q.get("label")?.as_str()?.to_string(),
                kind: q.get("kind")?.as_str()?.to_string(),
                required: q.get("required").and_then(Value::as_bool).unwrap_or(false),
                when: q.get("when").and_then(|w| {
                    Some(QuestionCondition {
                        id: w.get("id")?.as_str()?.to_string(),
                        equals: w.get("equals")?.as_str()?.to_string(),
                    })
                }),
            })
        })
        .collect()
}

/// The stages the pinned listing plans.
pub fn stages(listing: &Value) -> Vec<PlannedStage> {
    let Some(items) = listing.pointer("/config/stages").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|s| {
            Some(PlannedStage {
                key: s.get("key")?.as_str()?.to_string(),
                label: s.get("label")?.as_str()?.to_string(),
            })
        })
        .collect()
}

pub fn detail(conn: &Connection, id: &str) -> Result<ApplicationDetail> {
    let held = held(conn, id, &Purpose::Opportunities)?;
    let now = crate::clock::now_rfc3339();
    Ok(ApplicationDetail {
        stages: stages(&held.listing),
        questions: questions(&held.listing),
        shares: shares(conn, id)?.into_iter().map(|s| s.share).collect(),
        form: held.form,
        events: held.events,
        messages: super::messages::list(conn, id)?,
        feedback: super::messages::feedback(conn, id, &now)?,
        rounds: super::messages::rounds(conn, id)?,
        application: held.application,
    })
}

/// What `read` said after starting: the pinned listing, revision and form.
pub fn set_read(
    conn: &Connection,
    id: &str,
    revision: i64,
    listing: &Value,
    form: &ApplicationForm,
) -> Result<()> {
    let version = listing.get("versionId").and_then(Value::as_str);
    let form = serde_json::to_string(form).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE applications SET revision = ?2, listing_json = ?3, version_id = ?4, \
             form_json = ?5 WHERE id = ?1",
        params![id, revision, listing.to_string(), version, form],
    )
    .map_err(db)?;
    Ok(())
}

pub fn set_form(conn: &Connection, id: &str, revision: i64, form: &ApplicationForm) -> Result<()> {
    let form = serde_json::to_string(form).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE applications SET revision = ?2, form_json = ?3 WHERE id = ?1",
        params![id, revision, form],
    )
    .map_err(db)?;
    Ok(())
}

pub fn set_revision(conn: &Connection, id: &str, revision: i64) -> Result<()> {
    conn.execute(
        "UPDATE applications SET revision = ?2 WHERE id = ?1",
        params![id, revision],
    )
    .map_err(db)?;
    Ok(())
}

pub fn insert_staged(
    conn: &Connection,
    share: &ApplicationShare,
    remote_id: &str,
    share_days: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO application_shares (id, application_id, credential_id, remote_id, phase, \
             decision, created_at) VALUES (?1, ?2, ?3, ?4, 'staged', ?5, ?6)",
        params![
            share.id,
            share.application_id,
            share.credential_id,
            remote_id,
            share.decision,
            share.created_at
        ],
    )
    .map_err(db)?;
    conn.execute(
        "UPDATE applications SET share_days = ?2 WHERE id = ?1",
        params![share.application_id, share_days],
    )
    .map_err(db)?;
    Ok(())
}

pub fn delete_share(conn: &Connection, share_id: &str) -> Result<()> {
    conn.execute("DELETE FROM application_shares WHERE id = ?1", [share_id])
        .map_err(db)?;
    Ok(())
}

/// Record that the application is being sent at its revision under `key`,
/// before it is. Refused while another submission is, or once it was sent.
pub fn begin_submission(conn: &Connection, id: &str, key: &str) -> Result<()> {
    let begun = conn
        .execute(
            "UPDATE applications SET submit_key = ?2 WHERE id = ?1 AND submit_key IS NULL \
                 AND state IN ('draft', 'awaiting_guardian')",
            params![id, key],
        )
        .map_err(db)?;
    if begun == 1 {
        Ok(())
    } else {
        Err(super::errors::WRONG_STATE.into())
    }
}

/// Cloud does not have the submission that was being sent.
pub fn end_submission(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE applications SET submit_key = NULL WHERE id = ?1",
        [id],
    )
    .map_err(db)?;
    Ok(())
}

/// Per local share id: Cloud's disclosure id and expiry.
pub type Shared = Vec<(String, String, String)>;

pub struct Submitted<'a> {
    pub id: &'a str,
    pub revision: i64,
    pub receipt_id: Option<&'a str>,
    pub submitted_at: &'a str,
    pub stage: Option<(&'a str, &'a str)>,
    pub events: &'a [ApplicationEvent],
    /// What Cloud shares, or nothing when it could not be read: the
    /// credentials then stay staged for [`set_shared`] later.
    pub shared: Option<&'a Shared>,
}

/// Cloud holds the submission. One being withdrawn keeps that state.
pub fn set_submitted(conn: &Connection, s: &Submitted<'_>) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        conn.execute(
            "UPDATE applications SET state = 'submitted', revision = ?2, receipt_id = ?3, \
                 submitted_at = ?4, public_stage = ?5, public_stage_label = ?6, \
                 timeline_json = ?7, last_synced_at = ?4, submit_key = NULL \
             WHERE id = ?1 AND state IN ('draft', 'awaiting_guardian')",
            params![
                s.id,
                s.revision,
                s.receipt_id,
                s.submitted_at,
                s.stage.map(|(k, _)| k),
                s.stage.map(|(_, l)| l),
                serde_json::to_string(s.events).unwrap_or_else(|_| "[]".into()),
            ],
        )?;
        Ok::<_, rusqlite::Error>(())
    })
    .map_err(db)?;
    match s.shared {
        Some(shared) => set_shared(conn, s.id, shared),
        None => Ok(()),
    }
}

/// The staged credentials of a submitted application are the shares Cloud
/// lists; one it does not list was not shared.
pub fn set_shared(conn: &Connection, id: &str, shared: &Shared) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        for (share_id, remote_id, expires_at) in shared {
            conn.execute(
                "UPDATE application_shares SET phase = 'shared', remote_id = ?2, expires_at = ?3 \
                 WHERE id = ?1 AND phase = 'staged'",
                params![share_id, remote_id, expires_at],
            )?;
        }
        conn.execute(
            "DELETE FROM application_shares WHERE application_id = ?1 AND phase = 'staged' \
                 AND EXISTS (SELECT 1 FROM applications WHERE id = ?1 AND state = 'submitted')",
            [id],
        )?;
        Ok::<_, rusqlite::Error>(())
    })
    .map_err(db)
}

/// The latest public state Cloud reported. An application waiting for a
/// guardian is a draft to Cloud and keeps waiting; one being withdrawn, or
/// already sent, is not taken back by an older answer, and the stage of one
/// withdrawn or being withdrawn stays.
pub fn set_synced(
    conn: &Connection,
    id: &str,
    state: ApplicationState,
    stage: (&str, &str),
    receipt_id: Option<&str>,
    events: &[ApplicationEvent],
    now: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE applications SET state = CASE \
                 WHEN ?2 = 'draft' AND state <> 'draft' THEN state \
                 WHEN state = 'withdraw_pending' AND ?2 <> 'closed' THEN state \
                 WHEN state = 'withdrawn' THEN state ELSE ?2 END, \
             public_stage = CASE WHEN state = 'withdrawn' \
                     OR (state = 'withdraw_pending' AND ?2 <> 'closed') \
                 THEN public_stage ELSE ?3 END, \
             public_stage_label = CASE WHEN state = 'withdrawn' \
                     OR (state = 'withdraw_pending' AND ?2 <> 'closed') \
                 THEN public_stage_label ELSE ?4 END, \
             receipt_id = COALESCE(?5, receipt_id), timeline_json = ?6, last_synced_at = ?7 \
         WHERE id = ?1",
        params![
            id,
            state.as_str(),
            stage.0,
            stage.1,
            receipt_id,
            serde_json::to_string(events).unwrap_or_else(|_| "[]".into()),
            now
        ],
    )
    .map_err(db)?;
    if matches!(
        state,
        ApplicationState::Withdrawn | ApplicationState::Closed
    ) {
        // Cloud clears every share of a withdrawn or closed application.
        conn.execute(
            "UPDATE application_shares SET phase = 'revoked', revoked_at = COALESCE(revoked_at, ?2), \
                 revoke_key = NULL WHERE application_id = ?1 AND phase <> 'revoked'",
            params![id, now],
        )
        .map_err(db)?;
    }
    Ok(())
}

/// Record a withdrawal before it is sent, so it survives a restart and is
/// retried with the same key. Live shares show as stopping meanwhile.
pub fn mark_withdraw_pending(
    conn: &Connection,
    id: &str,
    key: &str,
    revision: i64,
    now: &str,
) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        conn.execute(
            "UPDATE applications SET state = 'withdraw_pending', withdraw_key = ?2, \
                 withdraw_revision = ?3, withdraw_requested_at = COALESCE(withdraw_requested_at, ?4), \
                 submit_key = NULL \
             WHERE id = ?1 AND state <> 'withdrawn'",
            params![id, key, revision, now],
        )?;
        conn.execute(
            "UPDATE application_shares SET phase = 'revoke_pending' \
             WHERE application_id = ?1 AND phase = 'shared'",
            [id],
        )?;
        Ok::<_, rusqlite::Error>(())
    })
    .map_err(db)
}

/// Cloud acknowledged the withdrawal: the application and every share end.
pub fn mark_withdrawn(conn: &Connection, id: &str, revision: Option<i64>, now: &str) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        conn.execute(
            "UPDATE applications SET state = 'withdrawn', withdrawn_at = ?2, \
                 public_stage = 'withdrawn', revision = COALESCE(?3, revision), \
                 withdraw_key = NULL, withdraw_revision = NULL WHERE id = ?1",
            params![id, now, revision],
        )?;
        conn.execute(
            "UPDATE application_shares SET phase = 'revoked', revoked_at = COALESCE(revoked_at, ?2), \
                 revoke_key = NULL WHERE application_id = ?1 AND phase <> 'revoked'",
            params![id, now],
        )?;
        Ok::<_, rusqlite::Error>(())
    })
    .map_err(db)
}

pub fn mark_revoke_pending(conn: &Connection, share_id: &str, key: &str) -> Result<()> {
    conn.execute(
        "UPDATE application_shares SET phase = 'revoke_pending', revoke_key = ?2 \
         WHERE id = ?1 AND phase IN ('shared', 'revoke_pending')",
        params![share_id, key],
    )
    .map_err(db)?;
    Ok(())
}

pub fn mark_revoked(conn: &Connection, share_id: &str, now: &str) -> Result<()> {
    conn.execute(
        "UPDATE application_shares SET phase = 'revoked', revoked_at = ?2, revoke_key = NULL \
         WHERE id = ?1",
        params![share_id, now],
    )
    .map_err(db)?;
    Ok(())
}

/// The holder's live credentials: the same filter for the picker, the
/// preview and the final confirmation.
pub const ACTIVE_CREDENTIALS: &str = " FROM credentials c
    WHERE c.subject_did = ?1 AND c.revoked = 0 AND c.suspended = 0
      AND (c.expiration_date IS NULL OR julianday(c.expiration_date) > julianday('now'))
      AND length(CAST(c.signed_vc_json AS BLOB)) BETWEEN 1 AND 131072
      AND NOT EXISTS (SELECT 1 FROM credentials n WHERE n.supersedes = c.id AND n.issuer_did = c.issuer_did)";

/// The application on this device that `token` opens.
pub fn by_token(
    conn: &Connection,
    origin: &str,
    org_id: &str,
    token: &str,
) -> Result<Option<String>> {
    conn.query_row(
        "SELECT a.id FROM applications a JOIN application_tokens t ON t.application_id = a.id \
         WHERE t.token = ?3 AND a.org_id = ?2 AND rtrim(a.cloud_origin, '/') = rtrim(?1, '/')",
        params![origin, org_id, token],
        |row| row.get(0),
    )
    .optional()
    .map_err(db)
}

/// The one domain the openings this device holds name for an organisation.
pub fn org_domain(conn: &Connection, origin: &str, org_id: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT CASE WHEN COUNT(DISTINCT lower(domain)) = 1 THEN MIN(domain) END \
         FROM opportunities WHERE org_id = ?2 AND rtrim(cloud_origin, '/') = rtrim(?1, '/')",
        params![origin, org_id],
        |row| row.get(0),
    )
    .map_err(db)
}

/// The signed body a share was made from, live or not.
pub fn body(conn: &Connection, credential_id: &str) -> Result<Option<String>> {
    conn.query_row(
        "SELECT signed_vc_json FROM credentials WHERE id = ?1",
        [credential_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(db)
}

/// The signed body of one of the holder's own live credentials.
pub fn active_body(conn: &Connection, did: &str, id: &str) -> rusqlite::Result<String> {
    conn.query_row(
        &format!("SELECT signed_vc_json{ACTIVE_CREDENTIALS} AND c.id = ?2"),
        [did, id],
        |row| row.get(0),
    )
}
