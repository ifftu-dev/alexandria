// SPDX-License-Identifier: AGPL-3.0-or-later
//! Organisations asking for access, and the access the learner has given.
//!
//! An organisation asks to see some of a learner's skills. The learner can
//! share them once, or share them and keep them in sync, and can stop sharing
//! at any time. Every grant is a statement the learner signs
//! ([`alexandria_verify::access`]); the organisation's copy of the data is a
//! signed record narrowed to the granted skills, built here, on this device.
//!
//! "Keep in sync" means this device sends a fresh record whenever what it
//! would send changes, and refreshes it weekly so it never lapses. Stopping
//! is a signed revoke, after which Cloud deletes the record it held.
//!
//! The planning, sending and recording of sync are three separate steps so
//! that the commands, the background pass and the post-issuance hook all run
//! the same code without holding the database across the network.

pub mod terms;
use terms::GrantTerms;

use alexandria_verify::access::{
    self, AccessRequest, GrantAction, GrantStatement, SignedGrantStatement,
};
use alexandria_verify::org::OrgProof;
use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::clock::now_rfc3339;
use crate::cloud::client;
use crate::commands::exchange::{directory, response_json};
use crate::commands::holder_pull::{Problem, PullResult};
use crate::credentials::Issuer;
use crate::db::executor::DatabaseWorkload;
use crate::domain::guardian_approval::{GrantAsk, GrantRecordsAsk, GrantSkillAsk};
use crate::domain::record_sending::{GrantRecords, RecordShareDecision, RecordShareOffer};
use crate::domain::talent_index::{sign_record, SignedTalentIndexRecord, TalentIndexRecord};
use crate::guardian_approval::grants::{
    self as guardian_grants, GrantChange, GrantChoices, GrantRequestView,
};
use crate::org_trust::{self, OrgCheck};
use crate::outbound::{self, Permit, Purpose};
use crate::profile::scope::ProfileState as State;
use crate::record_sending::{self, shares};
use crate::AppState;

/// A synced record is resent at least this often even when nothing changed,
/// so the copy an organisation holds never reaches its 30-day expiry.
pub const RESEND_AFTER_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, Deserialize)]
struct AccessEnvelope {
    #[serde(rename = "grantTermsV1")]
    grant_terms: Option<GrantTerms>,
    request: AccessRequest,
    #[serde(rename = "orgProof")]
    org_proof: Option<OrgProof>,
    /// The Cloud's id for the organisation. Outside the signed request, so a
    /// lookup key only (to its openings), never a claim about who asks.
    #[serde(rename = "orgId", default)]
    org_id: Option<String>,
}

/// One skill an organisation asked about, as the learner can answer it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillChoice {
    pub skill_id: String,
    pub name: String,
    /// Whether there is evidence to share. A skill without any is shown but
    /// cannot be granted: there would be nothing to send.
    pub has_evidence: bool,
    pub bloom_level: Option<u8>,
    pub level: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessRequestItem {
    pub grant_terms: Option<GrantTerms>,
    pub directory_url: String,
    pub request: AccessRequest,
    pub org_proof: Option<OrgProof>,
    pub org: OrgCheck,
    pub skills: Vec<SkillChoice>,
    /// The records part of the request, as the consent screen shows it.
    pub records: Option<RecordShareOffer>,
    /// The Cloud's id for the organisation, as Cloud lists the request: a
    /// lookup key only, not part of what the organisation signed.
    pub cloud_org_id: Option<String>,
}

/// A grant as the learner sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantView {
    pub expires_at: Option<i64>,
    pub grant_id: String,
    /// The Cloud the grant was sent to.
    pub cloud_url: String,
    /// That Cloud's id for the organisation, as it lists the grant; `None`
    /// when the Cloud did not answer. Used to find the organisation's
    /// openings, never as who the organisation is.
    pub org_id: Option<String>,
    pub org_domain: String,
    pub org_name: String,
    pub purpose: String,
    pub skills: Vec<SkillChoice>,
    pub sync: bool,
    pub granted_at: i64,
    pub synced_at: Option<i64>,
    pub sync_error: Option<String>,
    pub revoked_at: Option<i64>,
    /// When the organisation last looked, as Cloud reports it.
    pub last_viewed_at: Option<String>,
    pub view_count: Option<i64>,
    /// The learning records this grant shares, if any.
    pub records: Option<GrantRecords>,
    /// On a supervised profile: the guardian who allowed it.
    pub allowed_by: Option<String>,
    /// The guardian who withdrew it, if one did.
    pub withdrawn_by: Option<String>,
    /// When the guardian withdrew it (RFC 3339).
    pub withdrawn_at: Option<String>,
}

/// What approving an access request did: granted it, or, on a supervised
/// profile, asked a guardian to allow it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum GrantOutcome {
    Granted { grant: Box<GrantView> },
    Asked { request: Box<GrantRequestView> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantsView {
    pub grants: Vec<GrantView>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub sent: usize,
    pub unchanged: usize,
    pub failed: Vec<String>,
}

// --- local records ---------------------------------------------------------

#[derive(Debug, Clone)]
struct GrantRow {
    grant_id: String,
    cloud_url: String,
    org_domain: String,
    org_name: String,
    purpose: String,
    skill_ids: Vec<String>,
    sync: bool,
    statement: GrantStatement,
    granted_at: i64,
    revoked_at: Option<i64>,
    snapshot_digest: Option<String>,
    synced_at: Option<i64>,
    sync_error: Option<String>,
}

const GRANT_COLUMNS: &str = "grant_id, cloud_url, org_domain, org_name, purpose, skill_ids_json, \
     sync, statement_json, granted_at, revoked_at, snapshot_digest, synced_at, sync_error";

fn map_grant(r: &rusqlite::Row<'_>) -> rusqlite::Result<GrantRow> {
    let skills: String = r.get(5)?;
    let statement: String = r.get(7)?;
    let json_err = |e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    };
    Ok(GrantRow {
        grant_id: r.get(0)?,
        cloud_url: r.get(1)?,
        org_domain: r.get(2)?,
        org_name: r.get(3)?,
        purpose: r.get(4)?,
        skill_ids: serde_json::from_str(&skills).map_err(json_err)?,
        sync: r.get(6)?,
        statement: serde_json::from_str(&statement).map_err(json_err)?,
        granted_at: r.get(8)?,
        revoked_at: r.get(9)?,
        snapshot_digest: r.get(10)?,
        synced_at: r.get(11)?,
        sync_error: r.get(12)?,
    })
}

fn grants(conn: &Connection) -> Result<Vec<GrantRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {GRANT_COLUMNS} FROM org_grants ORDER BY revoked_at IS NOT NULL, granted_at DESC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], map_grant).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn grant(conn: &Connection, grant_id: &str) -> Result<GrantRow, String> {
    conn.query_row(
        &format!("SELECT {GRANT_COLUMNS} FROM org_grants WHERE grant_id = ?1"),
        params![grant_id],
        map_grant,
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "no such grant".to_string())
}

fn insert_grant(conn: &Connection, row: &GrantRow) -> Result<(), String> {
    conn.execute(
        &format!("INSERT INTO org_grants ({GRANT_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)"),
        params![
            row.grant_id,
            row.cloud_url,
            row.org_domain,
            row.org_name,
            row.purpose,
            serde_json::to_string(&row.skill_ids).map_err(|e| e.to_string())?,
            row.sync,
            serde_json::to_string(&row.statement).map_err(|e| e.to_string())?,
            row.granted_at,
            row.revoked_at,
            row.snapshot_digest,
            row.synced_at,
            row.sync_error,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn record_statement(conn: &Connection, statement: &GrantStatement) -> Result<(), String> {
    let revoked = (statement.action == GrantAction::Revoke).then_some(statement.created);
    conn.execute(
        "UPDATE org_grants SET statement_json = ?2, sync = ?3,
                revoked_at = COALESCE(revoked_at, ?4)
          WHERE grant_id = ?1",
        params![
            statement.grant_id,
            serde_json::to_string(statement).map_err(|e| e.to_string())?,
            statement.sync,
            revoked,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// What the record says, without when it expires. Two records with the same
/// digest show an organisation the same thing, so only a change is resent.
pub fn snapshot_digest(record: &TalentIndexRecord) -> Result<String, String> {
    let value = json!({
        "subjectDid": record.subject_did,
        "skills": record.skills,
        "displayName": record.display_name,
    });
    let bytes = serde_json_canonicalizer::to_vec(&value).map_err(|e| e.to_string())?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

fn skill_choices(conn: &Connection, did: &str, ids: &[String]) -> Result<Vec<SkillChoice>, String> {
    let now = now_rfc3339();
    let preview = super::talent_index::get_talent_index_preview_impl(conn, did, &now)?;
    ids.iter()
        .map(|id| {
            if let Some(c) = preview.candidates.iter().find(|c| &c.skill_id == id) {
                return Ok(SkillChoice {
                    skill_id: id.clone(),
                    name: c.name.clone(),
                    has_evidence: true,
                    bloom_level: Some(c.bloom_level),
                    level: Some(c.level),
                });
            }
            let name: Option<String> = conn
                .query_row("SELECT name FROM skills WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(|e| e.to_string())?;
            Ok(SkillChoice {
                skill_id: id.clone(),
                name: name.unwrap_or_else(|| id.clone()),
                has_evidence: false,
                bloom_level: None,
                level: None,
            })
        })
        .collect()
}

// --- sync: plan, send, record ------------------------------------------------

/// One record that needs sending.
#[derive(Debug, Clone)]
pub struct PendingSnapshot {
    pub grant_id: String,
    pub cloud_url: String,
    pub digest: String,
    pub signed: SignedTalentIndexRecord,
}

/// Decide which synced grants need a fresh record, and sign those records.
pub fn plan_sync(
    conn: &Connection,
    key: &alexandria_verify::vc::sign::HybridSigningKey,
    did: &str,
    now_unix: i64,
    now: &str,
) -> Result<(Vec<PendingSnapshot>, usize), String> {
    let mut pending = Vec::new();
    let mut unchanged = 0;
    for row in grants(conn)?
        .into_iter()
        // A record-only share has no snapshot to keep current.
        .filter(|g| g.sync && g.revoked_at.is_none() && !g.skill_ids.is_empty())
        .filter(|g| !terms::expired(&g.grant_id, now_unix))
    {
        // A guardian withdrew it: nothing more goes, even before the revoke
        // reaches the organisation.
        if guardian_grants::withdrawn(conn, &row.grant_id).map_err(|e| e.to_string())? {
            continue;
        }
        let Some(record) =
            super::talent_index::grant_snapshot_record(conn, did, &row.skill_ids, now)?
        else {
            unchanged += 1;
            continue;
        };
        let digest = snapshot_digest(&record)?;
        let fresh = row
            .synced_at
            .is_some_and(|t| now_unix - t < RESEND_AFTER_SECS);
        if row.snapshot_digest.as_deref() == Some(digest.as_str())
            && fresh
            && row.sync_error.is_none()
        {
            unchanged += 1;
            continue;
        }
        pending.push(PendingSnapshot {
            grant_id: row.grant_id,
            cloud_url: row.cloud_url,
            digest,
            signed: sign_record(&record, key, now)?,
        });
    }
    Ok((pending, unchanged))
}

/// Send planned records. Never touches the database.
pub async fn send_snapshots(
    permit: &Permit,
    pending: &[PendingSnapshot],
) -> Vec<(String, Result<(), String>)> {
    let mut results = Vec::new();
    let Ok(http) = client(permit) else {
        return pending
            .iter()
            .map(|p| (p.grant_id.clone(), Err("no HTTP client".to_string())))
            .collect();
    };
    for p in pending {
        let outcome = async {
            let response = http
                .put(format!(
                    "{}/api/grants/{}/snapshot",
                    p.cloud_url.trim_end_matches('/'),
                    p.grant_id
                ))
                .json(&p.signed)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            response_json(response).await.map(|_| ())
        }
        .await;
        results.push((p.grant_id.clone(), outcome));
    }
    results
}

/// Record what was sent.
pub fn record_sync(
    conn: &Connection,
    pending: &[PendingSnapshot],
    results: &[(String, Result<(), String>)],
    now_unix: i64,
) -> Result<SyncReport, String> {
    let mut report = SyncReport::default();
    for (grant_id, outcome) in results {
        match outcome {
            Ok(()) => {
                let digest = pending
                    .iter()
                    .find(|p| &p.grant_id == grant_id)
                    .map(|p| p.digest.clone());
                conn.execute(
                    "UPDATE org_grants SET snapshot_digest = ?2, synced_at = ?3, sync_error = NULL
                      WHERE grant_id = ?1",
                    params![grant_id, digest, now_unix],
                )
                .map_err(|e| e.to_string())?;
                report.sent += 1;
            }
            Err(e) => {
                conn.execute(
                    "UPDATE org_grants SET sync_error = ?2 WHERE grant_id = ?1",
                    params![grant_id, e],
                )
                .map_err(|e| e.to_string())?;
                report.failed.push(format!("{grant_id}: {e}"));
            }
        }
    }
    Ok(report)
}

/// A listing to send, with the leave to send it.
#[derive(Debug)]
pub struct PlannedListing {
    pub permit: Permit,
    pub cloud_url: String,
    pub digest: String,
    pub signed: SignedTalentIndexRecord,
}

/// The listing a learner asked to keep up to date, when it changed.
pub fn plan_listing(
    conn: &Connection,
    key: &alexandria_verify::vc::sign::HybridSigningKey,
    did: &str,
    now_unix: i64,
    now: &str,
) -> Result<Option<PlannedListing>, String> {
    use crate::settings::{registry::keys, SettingsStore};
    if !SettingsStore::get(conn, keys::TALENT_INDEX_SYNC) {
        return Ok(None);
    }
    // Kept as a setting, but not sent, on a profile that may not be listed.
    let Ok(permit) = outbound::permit(conn, &Purpose::Listing) else {
        return Ok(None);
    };
    let Some(cloud) = super::holder_pull::directories_db(conn)?.into_iter().next() else {
        return Ok(None);
    };
    let Some(record) = super::talent_index::get_talent_index_preview_impl(conn, did, now)?.record
    else {
        return Ok(None);
    };
    let digest = snapshot_digest(&record)?;
    let last: Option<(String, i64)> = conn
        .query_row(
            "SELECT digest, published_at FROM listing_publications WHERE cloud_url = ?1",
            params![cloud.url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if last.is_some_and(|(d, at)| d == digest && now_unix - at < RESEND_AFTER_SECS) {
        return Ok(None);
    }
    Ok(Some(PlannedListing {
        permit,
        cloud_url: cloud.url,
        digest,
        signed: sign_record(&record, key, now)?,
    }))
}

pub fn record_listing(
    conn: &Connection,
    cloud_url: &str,
    digest: &str,
    now_unix: i64,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO listing_publications (cloud_url, digest, published_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(cloud_url) DO UPDATE SET digest = excluded.digest,
                                              published_at = excluded.published_at",
        params![cloud_url, digest, now_unix],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn send_listing(
    permit: &Permit,
    cloud_url: &str,
    signed: &SignedTalentIndexRecord,
) -> Result<(), String> {
    let response = client(permit)?
        .post(format!(
            "{}/api/index/records",
            cloud_url.trim_end_matches('/')
        ))
        .json(signed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    response_json(response).await.map(|_| ())
}

/// Run one sync pass for the open profile: grants, then the listing.
pub(crate) async fn sync_for(state: &State<'_, AppState>) -> Result<SyncReport, String> {
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let now_unix = chrono::Utc::now().timestamp();
    let now = now_rfc3339();
    let (plan_key, plan_did, plan_now) = (key.clone(), did.as_str().to_string(), now.clone());
    let (permit, pending, unchanged, listing) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.sync.plan",
            move |db| {
                let permit = outbound::permit(db.conn(), &Purpose::Account)?;
                let (pending, unchanged) =
                    plan_sync(db.conn(), &plan_key, &plan_did, now_unix, &plan_now)?;
                let listing = plan_listing(db.conn(), &plan_key, &plan_did, now_unix, &plan_now)?;
                Ok((permit, pending, unchanged, listing))
            },
        )
        .await?;
    let results = send_snapshots(&permit, &pending).await;
    let listing_result = match &listing {
        Some(l) => Some(send_listing(&l.permit, &l.cloud_url, &l.signed).await),
        None => None,
    };
    let mut report = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.sync.record",
            move |db| {
                let mut report = record_sync(db.conn(), &pending, &results, now_unix)?;
                if let (Some(listing), Some(outcome)) = (&listing, &listing_result) {
                    match outcome {
                        Ok(()) => {
                            record_listing(
                                db.conn(),
                                &listing.cloud_url,
                                &listing.digest,
                                now_unix,
                            )?;
                            report.sent += 1;
                        }
                        Err(e) => report.failed.push(format!("listing: {e}")),
                    }
                }
                Ok(report)
            },
        )
        .await?;
    report.unchanged += unchanged;
    Ok(report)
}

/// Sync after something changed, logging rather than failing the caller.
pub(crate) async fn sync_quietly(state: &State<'_, AppState>) {
    match sync_for(state).await {
        Ok(r) if r.failed.is_empty() => {}
        Ok(r) => log::warn!("organisation sync: {:?}", r.failed),
        Err(e) => log::debug!("organisation sync skipped: {e}"),
    }
}

// --- talking to Cloud ----------------------------------------------------------

async fn signed_get(
    state: &State<'_, AppState>,
    cloud_url: &str,
    path: &str,
) -> Result<Value, String> {
    let permit = outbound::permit_for(state, Purpose::Account).await?;
    let holder = crate::cloud::Holder::from(
        Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?,
    );
    let response = holder
        .sign(
            client(&permit)?.get(format!("{}{path}", cloud_url.trim_end_matches('/'))),
            "GET",
            path,
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    response_json(response).await
}

async fn post(
    permit: &Permit,
    cloud_url: &str,
    path: &str,
    body: &impl Serialize,
) -> Result<Value, String> {
    let response = client(permit)?
        .post(format!("{}{path}", cloud_url.trim_end_matches('/')))
        .json(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    response_json(response).await
}

// --- commands --------------------------------------------------------------------

/// Organisations asking for access, with who they really are.
#[tauri::command]
pub async fn org_access_requests(
    state: State<'_, AppState>,
) -> Result<PullResult<AccessRequestItem>, String> {
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_parts();
    let path = format!("/api/access-requests/for/{}", did.as_str());
    let mut items = Vec::new();
    let mut problems = Vec::new();
    for cloud in super::holder_pull::directories(&state).await? {
        let fetched = async {
            let resolved = directory(&state, &cloud.url).await?;
            let raw = signed_get(&state, &resolved.url, &path).await?;
            serde_json::from_value::<Vec<AccessEnvelope>>(raw).map_err(|e| e.to_string())
        }
        .await;
        let envelopes = match fetched {
            Ok(found) => found,
            Err(detail) => {
                problems.push(Problem {
                    directory: cloud.name,
                    detail,
                });
                continue;
            }
        };
        let now = chrono::Utc::now().timestamp();
        for envelope in envelopes {
            if envelope.request.subject_did != did.as_str() || envelope.request.expires_at <= now {
                continue;
            }
            let org =
                org_trust::check_item(&state, &envelope.request, envelope.org_proof.as_ref()).await;
            let request = envelope.request.clone();
            let subject = did.as_str().to_string();
            let secret = zeroize::Zeroizing::new(key.to_bytes());
            let (skills, records) = state
                .db_executor
                .execute(
                    DatabaseWorkload::Learner,
                    state.profile_lease(),
                    "organisations.request.skills",
                    move |db| {
                        let skills = skill_choices(db.conn(), &subject, &request.skill_ids)?;
                        let records = shares::offer(db.conn(), &request, &secret, &subject)
                            .map_err(|e| e.to_string())?;
                        Ok((skills, records))
                    },
                )
                .await?;
            items.push(AccessRequestItem {
                grant_terms: envelope.grant_terms,
                directory_url: cloud.url.clone(),
                request: envelope.request,
                org_proof: envelope.org_proof,
                org,
                skills,
                records,
                cloud_org_id: envelope
                    .org_id
                    .filter(|id| uuid::Uuid::parse_str(id).is_ok()),
            });
        }
    }
    Ok(PullResult { items, problems })
}

/// Share some of the requested skills, learning records, or both, with the
/// organisation that asked. `records` is the learner's answer to the
/// request's records part: a scope no wider than asked, and the identifier
/// the records carry. Nothing is sent before this. On a supervised profile
/// nothing is signed or sent either: the choices are kept and the guardians
/// are asked to allow them.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn org_grant(
    state: State<'_, AppState>,
    directory_url: String,
    request: AccessRequest,
    org_proof: Option<OrgProof>,
    skill_ids: Vec<String>,
    sync: bool,
    records: Option<RecordShareDecision>,
    grant_terms: Option<GrantTerms>,
) -> Result<GrantOutcome, String> {
    let cloud = directory(&state, &directory_url).await?;
    let org = org_trust::check_item(&state, &request, org_proof.as_ref()).await;
    let org_name = org.require()?.to_string();
    let org_domain = org.domain.clone().unwrap_or_default();
    let supervised = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grant.supervised",
            |db| crate::guardian_approval::supervised(db.conn()).map_err(|e| e.to_string()),
        )
        .await?;
    if guardian_grants::needs_guardian(supervised, GrantChange::Grant) {
        let (key, did) = Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?
            .into_parts();
        // What the guardian allows must be something that can be sent: the
        // same checks as an unsupervised grant, before anyone is asked.
        answer(
            &request,
            &key,
            did.as_str(),
            &uuid::Uuid::new_v4().to_string(),
            &skill_ids,
            sync,
            records.as_ref(),
            chrono::Utc::now(),
        )?;
        let choices = GrantChoices {
            directory_url: cloud.url.clone(),
            request,
            org_proof,
            skill_ids,
            sync,
            records,
            grant_terms: grant_terms
                .as_ref()
                .map(serde_json::to_value)
                .transpose()
                .map_err(|e| e.to_string())?,
        };
        let subject = did.as_str().to_string();
        let asked = state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "organisations.grant.ask",
                move |db| {
                    let conn = db.conn();
                    if !choices.skill_ids.is_empty()
                        && super::talent_index::grant_snapshot_record(
                            conn,
                            &subject,
                            &choices.skill_ids,
                            &now_rfc3339(),
                        )?
                        .is_none()
                    {
                        return Err("none of these skills has evidence to share yet".into());
                    }
                    let payload = grant_ask(conn, &subject, &choices, &org_name, &org_domain)?;
                    let asked = guardian_grants::ask(conn, &choices, payload, chrono::Utc::now())
                        .map_err(|e| e.to_string())?;
                    guardian_grants::list(conn, chrono::Utc::now())
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .find(|r| r.id == asked.id)
                        .ok_or_else(|| "the request was not kept".to_string())
                },
            )
            .await?;
        return Ok(GrantOutcome::Asked {
            request: Box::new(asked),
        });
    }
    let grant = grant_now(
        &state,
        &cloud.url,
        org_name,
        org_domain,
        &request,
        skill_ids,
        sync,
        records,
        grant_terms,
        None,
    )
    .await?;
    Ok(GrantOutcome::Granted {
        grant: Box::new(grant),
    })
}

/// The skills as the guardian sees them: each name, and its Bloom level
/// where it has evidence (empty where it has none).
fn skill_asks(
    conn: &Connection,
    did: &str,
    skill_ids: &[String],
) -> Result<Vec<GrantSkillAsk>, String> {
    Ok(skill_choices(conn, did, skill_ids)?
        .into_iter()
        .map(|s| GrantSkillAsk {
            name: s.name,
            bloom_level: s
                .bloom_level
                .and_then(|rank| crate::domain::bloom::BloomLevel::ALL.get(usize::from(rank)))
                .map(|level| level.as_str().to_string())
                .unwrap_or_default(),
        })
        .collect())
}

/// What the guardian is shown about a grant: who asks and why, the skills
/// and whether they stay up to date, and for records the courses, whether
/// responses go and the identifier.
fn grant_ask(
    conn: &Connection,
    did: &str,
    choices: &GrantChoices,
    org_name: &str,
    org_domain: &str,
) -> Result<GrantAsk, String> {
    let skills = skill_asks(conn, did, &choices.skill_ids)?;
    let records = match &choices.records {
        Some(decision) => {
            let mut course_titles = Vec::new();
            for id in &decision.course_ids {
                let title: Option<String> = conn
                    .query_row("SELECT title FROM courses WHERE id = ?1", [id], |r| {
                        r.get(0)
                    })
                    .optional()
                    .map_err(|e| e.to_string())?;
                course_titles.push(title.unwrap_or_else(|| id.clone()));
            }
            let proposed = choices
                .request
                .records
                .as_ref()
                .and_then(|r| r.account.as_ref());
            Some(GrantRecordsAsk {
                course_titles,
                include_interactions: decision.include_interactions,
                identifier: match decision.identifier {
                    crate::domain::record_sending::IdentifierChoice::Pairwise => "pairwise",
                    crate::domain::record_sending::IdentifierChoice::RealDid => "real_did",
                    crate::domain::record_sending::IdentifierChoice::Proposed => "proposed",
                }
                .to_string(),
                proposed_home_page: match decision.identifier {
                    crate::domain::record_sending::IdentifierChoice::Proposed => {
                        proposed.map(|a| a.home_page.clone())
                    }
                    _ => None,
                },
            })
        }
        None => None,
    };
    Ok(GrantAsk {
        organisation: org_name.to_string(),
        domain: org_domain.to_string(),
        purpose: choices.request.purpose.clone(),
        skills,
        keep_in_sync: choices.sync,
        records,
    })
}

/// Signs the grant and sends it to the organisation's Cloud, then stores it
/// and sets up its record share. A grant a guardian allowed (`allowed`) is
/// recorded as sent in the same transaction, so a withdrawal that landed
/// meanwhile stops its record share before any sending pass can see it.
#[allow(clippy::too_many_arguments)]
async fn grant_now(
    state: &State<'_, AppState>,
    cloud_url: &str,
    org_name: String,
    org_domain: String,
    request: &AccessRequest,
    skill_ids: Vec<String>,
    sync: bool,
    records: Option<RecordShareDecision>,
    grant_terms: Option<GrantTerms>,
    allowed: Option<guardian_grants::Due>,
) -> Result<GrantView, String> {
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let at = chrono::Utc::now();
    let now_unix = at.timestamp();
    let now = now_rfc3339();
    let grant_id = match grant_terms {
        Some(terms) => terms.grant_id(&request.id, &request.purpose, now_unix)?,
        None => uuid::Uuid::new_v4().to_string(),
    };

    let (approval, statement) = answer(
        request,
        key.ed25519(),
        did.as_str(),
        &grant_id,
        &skill_ids,
        sync,
        records.as_ref(),
        at,
    )?;
    let signed = access::sign(&statement, &key).map_err(|e| e.to_string())?;

    // A snapshot only for skills: a record-only share shows no profile.
    let snapshot = if skill_ids.is_empty() {
        None
    } else {
        let (subject, ids, at) = (did.as_str().to_string(), skill_ids.clone(), now.clone());
        let record = state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "organisations.grant.snapshot",
                move |db| {
                    super::talent_index::grant_snapshot_record(db.conn(), &subject, &ids, &at)
                },
            )
            .await?
            .ok_or("none of these skills has evidence to share yet")?;
        let digest = snapshot_digest(&record)?;
        let snapshot = sign_record(&record, &key, &now)?;
        access::check_snapshot(&statement, &snapshot, &now).map_err(|e| e.to_string())?;
        Some((digest, snapshot))
    };

    if !state.profile_lease().is_current() {
        return Err("profile changed".into());
    }
    let mut body = json!({ "statement": signed });
    if let Some((_, snapshot)) = &snapshot {
        body["snapshot"] = json!(snapshot);
    }
    let permit = outbound::permit_for(state, Purpose::Account).await?;
    post(&permit, cloud_url, "/api/grants", &body).await?;

    let row = GrantRow {
        grant_id: statement.grant_id.clone(),
        cloud_url: cloud_url.to_string(),
        org_domain,
        org_name,
        purpose: request.purpose.clone(),
        skill_ids,
        sync,
        statement,
        granted_at: now_unix,
        revoked_at: None,
        synced_at: snapshot.as_ref().map(|_| now_unix),
        snapshot_digest: snapshot.map(|(digest, _)| digest),
        sync_error: None,
    };
    let subject = did.as_str().to_string();
    let share = approval.map(|a| a.entry);
    let view = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grant.store",
            move |db| {
                let conn = db.conn();
                crate::db::with_transaction(conn, || {
                    insert_grant(conn, &row)?;
                    if let Some(entry) = &share {
                        shares::approve(conn, entry, at).map_err(|e| e.to_string())?;
                    }
                    if let Some(allowed) = &allowed {
                        guardian_grants::done(conn, allowed, Some(&row.grant_id))
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(())
                })?;
                view(conn, &subject, row, None)
            },
        )
        .await?;
    if view.records.is_some() && view.withdrawn_by.is_none() {
        record_sending::destinations::wake();
    }
    Ok(view)
}

/// The grant statement answering `request` with what the learner chose,
/// and the record share it sets up, checked against the request.
#[allow(clippy::too_many_arguments)]
fn answer(
    request: &AccessRequest,
    key: &SigningKey,
    did: &str,
    grant_id: &str,
    skill_ids: &[String],
    sync: bool,
    records: Option<&RecordShareDecision>,
    at: chrono::DateTime<chrono::Utc>,
) -> Result<(Option<shares::ShareApproval>, GrantStatement), String> {
    let approval = match records {
        Some(decision) => {
            let secret = zeroize::Zeroizing::new(key.to_bytes());
            Some(
                shares::approval(request, decision, grant_id, &secret, did, at)
                    .map_err(|e| e.to_string())?,
            )
        }
        None => None,
    };
    let statement = shares::grant_statement(
        request,
        grant_id,
        skill_ids.to_vec(),
        sync,
        approval.as_ref().map(|a| a.records.clone()),
        at.timestamp(),
    );
    access::check_answers(request, &statement, at.timestamp()).map_err(|e| e.to_string())?;
    Ok((approval, statement))
}

fn view(
    conn: &Connection,
    did: &str,
    row: GrantRow,
    remote: Option<&Value>,
) -> Result<GrantView, String> {
    let skills = skill_choices(conn, did, &row.skill_ids)?;
    let records = shares::view(conn, &row.grant_id, row.statement.records.as_ref())
        .map_err(|e| e.to_string())?;
    let field = |name: &str| remote.and_then(|r| r.get(name));
    let guardians =
        guardian_grants::guardians_of(conn, &row.grant_id).map_err(|e| e.to_string())?;
    let hosted = field("expiresAt")
        .and_then(Value::as_str)
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
        .map(|at| at.timestamp());
    let expires_at = terms::expiry(&row.grant_id).into_iter().chain(hosted).min();
    Ok(GrantView {
        expires_at,
        grant_id: row.grant_id,
        cloud_url: row.cloud_url,
        org_id: field("org")
            .and_then(|org| org.get("id"))
            .and_then(Value::as_str)
            .filter(|id| uuid::Uuid::parse_str(id).is_ok())
            .map(str::to_string),
        org_domain: row.org_domain,
        org_name: row.org_name,
        purpose: row.purpose,
        skills,
        sync: row.sync,
        granted_at: row.granted_at,
        synced_at: row.synced_at,
        sync_error: row.sync_error,
        revoked_at: row.revoked_at,
        last_viewed_at: field("lastViewedAt")
            .and_then(Value::as_str)
            .map(str::to_string),
        view_count: field("viewCount").and_then(Value::as_i64),
        records,
        allowed_by: guardians.allowed_by,
        withdrawn_by: guardians.withdrawn_by,
        withdrawn_at: guardians.withdrawn_at,
    })
}

/// Every organisation the learner has given access to, newest first, with
/// when each last looked.
#[tauri::command]
pub async fn org_grants(state: State<'_, AppState>) -> Result<GrantsView, String> {
    let did = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .did()
        .clone();
    let mut problems = Vec::new();
    let mut remote: Vec<Value> = Vec::new();
    for cloud in super::holder_pull::directories(&state).await? {
        let path = format!("/api/grants/for/{}", did.as_str());
        match signed_get(&state, &cloud.url, &path).await {
            Ok(Value::Array(found)) => remote.extend(found),
            Ok(_) => {}
            Err(detail) => problems.push(Problem {
                directory: cloud.name,
                detail,
            }),
        }
    }
    let subject = did.as_str().to_string();
    let grants = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grants",
            move |db| {
                grants(db.conn())?
                    .into_iter()
                    .map(|row| {
                        let theirs = remote.iter().find(|r| {
                            r.get("grantId")
                                .or_else(|| r.get("id"))
                                .and_then(Value::as_str)
                                == Some(row.grant_id.as_str())
                        });
                        view(db.conn(), &subject, row, theirs)
                    })
                    .collect::<Result<Vec<_>, _>>()
            },
        )
        .await?;
    Ok(GrantsView { grants, problems })
}

async fn read_grant(
    state: &State<'_, AppState>,
    grant_id: String,
) -> Result<
    (
        alexandria_verify::vc::sign::HybridSigningKey,
        String,
        GrantRow,
    ),
    String,
> {
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let current = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grant.read",
            move |db| grant(db.conn(), &grant_id),
        )
        .await?;
    if current.revoked_at.is_some() {
        return Err("you already stopped sharing with this organisation".into());
    }
    Ok((key, did.as_str().to_string(), current))
}

/// Whether `next` only ends what the organisation has under `current`: it
/// revokes the grant, or stops keeping it up to date and changes nothing else.
fn takes_back(current: &GrantStatement, next: &GrantStatement) -> bool {
    match next.action {
        GrantAction::Revoke => true,
        _ => !next.sync && next.skill_ids == current.skill_ids && next.records == current.records,
    }
}

/// Sign `next`, send it to the grant's Cloud, and record it here. A narrowed
/// record scope is applied to the share once Cloud has accepted it.
async fn send_statement(
    state: &State<'_, AppState>,
    key: &alexandria_verify::vc::sign::HybridSigningKey,
    subject: String,
    current: &GrantRow,
    next: GrantStatement,
    narrowed: Option<record_sending::Scope>,
) -> Result<GrantView, String> {
    access::check_follows(&current.statement, &next).map_err(|e| e.to_string())?;
    let signed: SignedGrantStatement = access::sign(&next, key).map_err(|e| e.to_string())?;
    let purpose = if takes_back(&current.statement, &next) {
        Purpose::TakeBack
    } else {
        Purpose::Account
    };
    let permit = outbound::permit_for(state, purpose).await?;
    post(
        &permit,
        &current.cloud_url,
        &format!("/api/grants/{}/statement", current.grant_id),
        &signed,
    )
    .await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grant.update",
            move |db| {
                let conn = db.conn();
                crate::db::with_transaction(conn, || {
                    record_statement(conn, &next)?;
                    if let Some(scope) = &narrowed {
                        shares::narrow(conn, &next.grant_id, scope).map_err(|e| e.to_string())?;
                    }
                    Ok(())
                })?;
                view(conn, &subject, grant(conn, &next.grant_id)?, None)
            },
        )
        .await
}

async fn follow_up(
    state: &State<'_, AppState>,
    grant_id: String,
    action: GrantAction,
    sync: bool,
) -> Result<GrantView, String> {
    let (key, subject, current) = read_grant(state, grant_id).await?;
    let revoke = action == GrantAction::Revoke;
    let next = GrantStatement {
        action,
        sync,
        skill_ids: if revoke {
            Vec::new()
        } else {
            current.skill_ids.clone()
        },
        records: if revoke {
            None
        } else {
            current.statement.records.clone()
        },
        created: chrono::Utc::now()
            .timestamp()
            .max(current.statement.created),
        ..current.statement.clone()
    };
    if revoke {
        // Revoking stops record sends here first, whether or not Cloud can
        // be reached to hear about it.
        let id = current.grant_id.clone();
        state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "organisations.grant.stop-records",
                move |db| shares::stop(db.conn(), &id).map_err(|e| e.to_string()),
            )
            .await?;
    }
    let view = send_statement(state, &key, subject, &current, next, None).await?;
    if action == GrantAction::Update && sync {
        sync_quietly(state).await;
    }
    Ok(view)
}

/// Share learning records from fewer courses, or stop sharing per-answer
/// records, under an existing grant. A record scope can only narrow; the
/// identifier records carry stays the same.
#[tauri::command]
pub async fn org_grant_narrow_records(
    state: State<'_, AppState>,
    grant_id: String,
    course_ids: Vec<String>,
    include_interactions: bool,
) -> Result<GrantView, String> {
    let (key, subject, current) = read_grant(&state, grant_id).await?;
    let (next, scope) = shares::narrowed(
        &current.statement,
        course_ids,
        include_interactions,
        chrono::Utc::now().timestamp(),
    )
    .map_err(|e| e.to_string())?;
    send_statement(&state, &key, subject, &current, next, Some(scope)).await
}

/// Turn keeping a grant in sync on or off. On a supervised profile turning
/// it on asks the guardians first: the grant is answered as it stands, and
/// it changes once a guardian allows it.
#[tauri::command]
pub async fn org_grant_set_sync(
    state: State<'_, AppState>,
    grant_id: String,
    sync: bool,
) -> Result<GrantView, String> {
    let change = if sync {
        GrantChange::KeepInSync
    } else {
        GrantChange::StopSync
    };
    let (_, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_parts();
    let subject = did.as_str().to_string();
    let id = grant_id.clone();
    let asked = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.grant.sync-ask",
            move |db| {
                let conn = db.conn();
                let supervised =
                    crate::guardian_approval::supervised(conn).map_err(|e| e.to_string())?;
                if !guardian_grants::needs_guardian(supervised, change) {
                    return Ok(None);
                }
                let row = grant(conn, &id)?;
                let mut payload = GrantAsk {
                    organisation: row.org_name.clone(),
                    domain: row.org_domain.clone(),
                    purpose: row.purpose.clone(),
                    skills: Vec::new(),
                    keep_in_sync: true,
                    records: None,
                };
                payload.skills = skill_asks(conn, &subject, &row.skill_ids)?;
                guardian_grants::ask_keep_in_sync(conn, &id, payload, chrono::Utc::now())
                    .map_err(|e| e.to_string())?;
                Ok(Some(view(conn, &subject, row, None)?))
            },
        )
        .await?;
    if let Some(unchanged) = asked {
        return Ok(unchanged);
    }
    follow_up(&state, grant_id, GrantAction::Update, sync).await
}

/// Grant requests a supervised learner made, with their outcome until it is
/// dismissed.
#[tauri::command]
pub async fn org_guardian_grants(
    state: State<'_, AppState>,
) -> Result<Vec<GrantRequestView>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.guardian-grants.list",
            |db| guardian_grants::list(db.conn(), chrono::Utc::now()).map_err(|e| e.to_string()),
        )
        .await
}

/// Sends what guardians allowed or withdrew: allowed grants are signed and
/// sent, allowed changes made, and withdrawn grants revoked. Runs whenever
/// the interface sees the profile unlocked or a guardian's answer arrive;
/// anything that cannot reach the organisation is tried again next time.
/// Returns how many went through.
#[tauri::command]
pub async fn org_guardian_grants_finish(state: State<'_, AppState>) -> Result<usize, String> {
    let sent = finish(&state, false).await?;
    if sent > 0 {
        sync_quietly(&state).await;
    }
    Ok(sent)
}

/// Sends what guardians withdrew, and nothing else, in any state the profile
/// is in.
pub(crate) async fn finish_withdrawn(state: &State<'_, AppState>) -> Result<usize, String> {
    finish(state, true).await
}

async fn finish(state: &State<'_, AppState>, only_withdrawn: bool) -> Result<usize, String> {
    // One pass at a time: two at once would both send the same grant.
    static FINISHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Ok(_finishing) = FINISHING.try_lock() else {
        return Ok(0);
    };
    let due = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "organisations.guardian-grants.due",
            |db| guardian_grants::due(db.conn(), chrono::Utc::now()).map_err(|e| e.to_string()),
        )
        .await?;
    let mut sent = 0;
    for item in due {
        if only_withdrawn && !item.takes_back() {
            continue;
        }
        // Whether it still needs recording as sent: a grant records that
        // itself, in the transaction that stores it.
        let outcome = match &item {
            guardian_grants::Due::Grant { choices, .. } => {
                finish_grant(state, &item, choices).await.map(|_| false)
            }
            guardian_grants::Due::KeepInSync { grant_id, .. } => {
                follow_up(state, grant_id.clone(), GrantAction::Update, true)
                    .await
                    .map(|_| true)
            }
            guardian_grants::Due::StopSync { grant_id, .. } => {
                follow_up(state, grant_id.clone(), GrantAction::Update, false)
                    .await
                    .map(|_| true)
            }
            guardian_grants::Due::Revoke { grant_id, .. } => {
                follow_up(state, grant_id.clone(), GrantAction::Revoke, false)
                    .await
                    .map(|_| true)
            }
        };
        let record = item.clone();
        let ok = outcome.is_ok();
        if outcome == Ok(false) {
            sent += 1;
            continue;
        }
        state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "organisations.guardian-grants.record",
                move |db| {
                    match &outcome {
                        Ok(_) => guardian_grants::done(db.conn(), &record, None),
                        Err(error) => guardian_grants::failed(db.conn(), &record, error),
                    }
                    .map_err(|e| e.to_string())
                },
            )
            .await?;
        if ok {
            sent += 1;
        }
    }
    Ok(sent)
}

/// Signs and sends a grant a guardian allowed, checking who the
/// organisation is again first.
async fn finish_grant(
    state: &State<'_, AppState>,
    allowed: &guardian_grants::Due,
    choices: &GrantChoices,
) -> Result<GrantView, String> {
    let cloud = directory(state, &choices.directory_url).await?;
    let org = org_trust::check_item(state, &choices.request, choices.org_proof.as_ref()).await;
    let org_name = org.require()?.to_string();
    let org_domain = org.domain.clone().unwrap_or_default();
    grant_now(
        state,
        &cloud.url,
        org_name,
        org_domain,
        &choices.request,
        choices.skill_ids.clone(),
        choices.sync,
        choices.records.clone(),
        choices
            .grant_terms
            .clone()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| e.to_string())?,
        Some(allowed.clone()),
    )
    .await
}

/// Stop sharing with an organisation. Cloud deletes what the grant let it hold.
#[tauri::command]
pub async fn org_grant_revoke(
    state: State<'_, AppState>,
    grant_id: String,
) -> Result<GrantView, String> {
    follow_up(&state, grant_id, GrantAction::Revoke, false).await
}

/// Send whatever synced grants and the listing need now.
#[tauri::command]
pub async fn org_sync_now(state: State<'_, AppState>) -> Result<SyncReport, String> {
    sync_for(&state).await
}

/// The Alexandria Cloud requests come through, or none when requests are
/// switched off or no Cloud is set. Without it an empty inbox reads the same
/// as "nobody asked", and the screen has no address to answer a visibility
/// change to.
#[tauri::command]
pub async fn org_cloud(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(super::holder_pull::directories(&state)
        .await?
        .into_iter()
        .next()
        .map(|cloud| cloud.url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use alexandria_verify::access::GRANT_FORMAT;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[11; 32])
    }

    fn did() -> String {
        crate::crypto::did::test_did(&key()).as_str().to_string()
    }

    fn row(sync: bool) -> GrantRow {
        GrantRow {
            grant_id: "grant-1".into(),
            cloud_url: "http://127.0.0.1:9".into(),
            org_domain: "alexandria.ifftu.dev".into(),
            org_name: "IFFTU".into(),
            purpose: "Engineering Manager".into(),
            skill_ids: vec!["skill_big_o".into()],
            sync,
            statement: GrantStatement {
                format: GRANT_FORMAT.into(),
                action: GrantAction::Grant,
                grant_id: "grant-1".into(),
                request_id: "req-1".into(),
                audience: alexandria_verify::org::audience("alexandria.ifftu.dev"),
                nonce: "n".into(),
                subject_did: did(),
                skill_ids: vec!["skill_big_o".into()],
                sync,
                created: 100,
                records: None,
            },
            granted_at: 100,
            revoked_at: None,
            snapshot_digest: None,
            synced_at: None,
            sync_error: None,
        }
    }

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    #[test]
    fn grants_round_trip_and_a_revoke_sticks() {
        let db = db();
        insert_grant(db.conn(), &row(true)).unwrap();
        let mut revoke = row(true).statement;
        revoke.action = GrantAction::Revoke;
        revoke.sync = false;
        revoke.skill_ids.clear();
        revoke.created = 200;
        record_statement(db.conn(), &revoke).unwrap();
        let stored = grant(db.conn(), "grant-1").unwrap();
        assert_eq!(stored.revoked_at, Some(200));
        assert!(!stored.sync);
        // A later statement cannot un-revoke it.
        let mut later = revoke.clone();
        later.created = 300;
        record_statement(db.conn(), &later).unwrap();
        assert_eq!(grant(db.conn(), "grant-1").unwrap().revoked_at, Some(200));
    }

    #[test]
    fn the_cloud_org_id_is_read_beside_the_request_and_on_the_grant() {
        let envelope: AccessEnvelope = serde_json::from_value(serde_json::json!({
            "request": {
                "id": "req-1", "audience": "urn:alexandria:org:acme.example", "nonce": "n",
                "organization": "Acme", "subject_did": did(), "skill_ids": [], "purpose": "p",
                "network_id": "preprod", "created_at": 1, "expires_at": 2
            },
            "orgProof": null,
            "orgId": "7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a",
            "somethingNew": true
        }))
        .unwrap();
        assert_eq!(
            envelope.org_id.as_deref(),
            Some("7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a")
        );

        let db = db();
        let remote = |id: &str| serde_json::json!({ "org": { "id": id, "name": "IFFTU" } });
        let named = remote("7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a");
        let seen = view(db.conn(), &did(), row(true), Some(&named)).unwrap();
        assert_eq!(
            seen.org_id.as_deref(),
            Some("7c0e8b5e-3f1a-4d2b-9a77-1f1e2d3c4b5a")
        );
        let odd = remote("not an id");
        assert_eq!(
            view(db.conn(), &did(), row(true), Some(&odd))
                .unwrap()
                .org_id,
            None
        );
        assert_eq!(
            view(db.conn(), &did(), row(true), None).unwrap().org_id,
            None
        );
    }

    #[test]
    fn nothing_is_planned_without_evidence_or_with_sync_off() {
        let db = db();
        insert_grant(db.conn(), &row(true)).unwrap();
        let (pending, unchanged) = plan_sync(
            db.conn(),
            &crate::crypto::did::test_hybrid(&key()),
            &did(),
            1_000,
            "2026-10-12T00:00:00Z",
        )
        .unwrap();
        // No derived skill state for skill_big_o in an empty profile.
        assert!(pending.is_empty());
        assert_eq!(unchanged, 1);

        db.conn().execute("DELETE FROM org_grants", []).unwrap();
        insert_grant(db.conn(), &row(false)).unwrap();
        let (pending, unchanged) = plan_sync(
            db.conn(),
            &crate::crypto::did::test_hybrid(&key()),
            &did(),
            1_000,
            "2026-10-12T00:00:00Z",
        )
        .unwrap();
        assert!(pending.is_empty());
        assert_eq!(unchanged, 0);
    }

    #[test]
    fn a_grant_a_guardian_withdrew_is_no_longer_kept_up_to_date() {
        let db = db();
        insert_grant(db.conn(), &row(true)).unwrap();
        let planned = |db: &Database| {
            plan_sync(
                db.conn(),
                &crate::crypto::did::test_hybrid(&key()),
                &did(),
                1_000,
                "2026-10-12T00:00:00Z",
            )
            .unwrap()
            .1
        };
        assert_eq!(planned(&db), 1);
        // The revoke has not reached the organisation yet.
        db.conn()
            .execute_batch("PRAGMA foreign_keys = OFF")
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO org_grant_requests (request_id, change, grant_id, choices_json, state, created_at) \
                 VALUES ('ask-1', 'grant', 'grant-1', '{}', 'withdrawing', '2026-12-04T10:00:00Z')",
                [],
            )
            .unwrap();
        assert_eq!(planned(&db), 0);
    }

    /// A Cloud that accepts everything and keeps what it was sent.
    async fn accepting_cloud() -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<(String, Value)>>>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = received.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                let (path, body) = loop {
                    let n = socket.read(&mut chunk).await.unwrap();
                    bytes.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    if let Ok(body) = serde_json::from_str::<Value>(body) {
                        break (head.split(' ').nth(1).unwrap().to_string(), body);
                    }
                };
                kept.lock().unwrap().push((path, body));
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
                    .await
                    .unwrap();
            }
        });
        (origin, received)
    }

    #[tokio::test]
    async fn a_waiting_profile_revokes_a_withdrawn_grant_and_sends_nothing_else() {
        use tauri::Manager;
        let (origin, received) = accepting_cloud().await;
        let directory = tempfile::TempDir::new().unwrap();
        let state = crate::profile::fixture::state_in(directory.path());
        // Android's keystore stores through `&mut self`.
        #[allow(unused_mut)]
        let mut vault = crate::crypto::keystore::Keystore::create(
            &directory.path().join("vault"),
            "test-password-123",
        )
        .unwrap();
        vault
            .store_mnemonic(&crate::crypto::wallet::generate_wallet().unwrap().mnemonic)
            .unwrap();
        *state.keystore.lock().await = Some(vault);
        let subject = Issuer::from_keystore(&state.keystore)
            .await
            .unwrap()
            .did()
            .as_str()
            .to_string();
        let db = db();
        let mut made = row(true);
        made.cloud_url = origin;
        made.statement.subject_did = subject;
        insert_grant(db.conn(), &made).unwrap();
        db.conn()
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO local_identity (id, stake_address, payment_address, birthdate, activation_state)
                     VALUES (1, 's', 'p', '2015-01-01', 'pending_guardian');
                 INSERT INTO org_grant_requests (request_id, change, grant_id, choices_json, state, created_at)
                     VALUES ('ask-2', 'keep_in_sync', 'grant-1', '{}', 'allowed', '2026-12-04T09:00:00Z');
                 INSERT INTO org_grant_requests (request_id, change, grant_id, choices_json, state, created_at)
                     VALUES ('ask-1', 'grant', 'grant-1', '{}', 'withdrawing', '2026-12-04T10:00:00Z');",
            )
            .unwrap();
        *state.db.lock().unwrap() = Some(db);
        state
            .profile_operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .unwrap();
        let session = state.profile_operations.session().unwrap();
        let lease = state.profile_operations.admit(&session).unwrap();
        let app = tauri::test::mock_builder()
            .manage(std::sync::Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique")))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = State::under(app.state::<AppState>(), lease);
        assert!(
            follow_up(&state, "grant-1".into(), GrantAction::Update, true)
                .await
                .is_err()
        );
        assert!(received.lock().unwrap().is_empty());
        assert_eq!(finish_withdrawn(&state).await.unwrap(), 1);
        let received = received.lock().unwrap();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].0, "/api/grants/grant-1/statement");
        assert!(received[0].1.to_string().contains("\"revoke\""));
        let guard = state.db.lock().unwrap();
        let kept = grant(guard.as_ref().unwrap().conn(), "grant-1").unwrap();
        assert!(kept.revoked_at.is_some());
    }

    #[test]
    fn only_revoking_or_stopping_sync_takes_something_back() {
        let current = row(true).statement;
        let next = |change: fn(&mut GrantStatement)| {
            let mut next = current.clone();
            next.action = GrantAction::Update;
            change(&mut next);
            takes_back(&current, &next)
        };
        assert!(next(|s| s.action = GrantAction::Revoke));
        assert!(next(|s| s.sync = false));
        assert!(!next(|_| {}));
        assert!(!next(|s| {
            s.sync = false;
            s.skill_ids.push("skill_other".into());
        }));
    }

    #[test]
    fn a_failed_send_is_kept_and_a_good_one_clears_it() {
        let db = db();
        insert_grant(db.conn(), &row(true)).unwrap();
        let record = TalentIndexRecord {
            subject_did: did(),
            skills: Vec::new(),
            display_name: None,
            bio: None,
            valid_until: "2027-01-01T00:00:00Z".into(),
        };
        let pending = vec![PendingSnapshot {
            grant_id: "grant-1".into(),
            cloud_url: "http://127.0.0.1:9".into(),
            digest: "d1".into(),
            signed: sign_record(
                &record,
                &crate::crypto::did::test_hybrid(&key()),
                "2026-10-12T00:00:00Z",
            )
            .unwrap(),
        }];
        let report = record_sync(
            db.conn(),
            &pending,
            &[("grant-1".into(), Err("offline".into()))],
            500,
        )
        .unwrap();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(
            grant(db.conn(), "grant-1").unwrap().sync_error.as_deref(),
            Some("offline")
        );

        let report = record_sync(db.conn(), &pending, &[("grant-1".into(), Ok(()))], 600).unwrap();
        assert_eq!(report.sent, 1);
        let stored = grant(db.conn(), "grant-1").unwrap();
        assert_eq!(
            (
                stored.snapshot_digest.as_deref(),
                stored.synced_at,
                stored.sync_error
            ),
            (Some("d1"), Some(600), None)
        );
    }

    #[test]
    fn the_digest_ignores_expiry_but_not_content() {
        let mut a = TalentIndexRecord {
            subject_did: did(),
            skills: Vec::new(),
            display_name: Some("Demo".into()),
            bio: None,
            valid_until: "2027-01-01T00:00:00Z".into(),
        };
        let first = snapshot_digest(&a).unwrap();
        a.valid_until = "2027-02-01T00:00:00Z".into();
        assert_eq!(snapshot_digest(&a).unwrap(), first);
        a.display_name = Some("Someone else".into());
        assert_ne!(snapshot_digest(&a).unwrap(), first);
    }
}
