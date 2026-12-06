//! Guardian link protocol (`/alexandria/guardian/1.0`).
//!
//! Cross-USER by design — unlike device sync there is no stake-address
//! match. The authentication chain:
//!
//!   1. The counterparty's libp2p `PeerId` is authenticated by the
//!      Noise transport handshake.
//!   2. `Link` is authorised by possession of a single-use invite code
//!      the child generated (consumed on first use, replay-proof).
//!   3. Everything else is authorised by the per-link 32-byte AEAD
//!      key: a payload that does not open under the stored key is
//!      rejected, and replies seal under the same key.
//!
//! The child pushes sealed activity snapshots to the guardian; the
//! guardian can also pull on demand. Guardianship is recorded as a
//! parent-issued `RoleCredential` (`role = "guardian"`, subject =
//! child DID) verified by the child before activation.
//!
//! Privacy invariant: guardian data NEVER rides gossip or device sync.
//! This request-response protocol, sealed under the link key, is the
//! only transport.

use rusqlite::{Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::domain::guardian_approval::{ApprovalAnswer, ApprovalRequest, ApprovalUpdate};
use crate::domain::vc::{verify_credential_db, VerifiableCredential, VerificationPolicy};

/// Tables mirrored to the guardian. Deliberately independent of the
/// device-sync allowlist: adding a table here means a parent sees it.
pub const GUARDIAN_SYNC_TABLES: &[&str] = &[
    "enrollments",
    "element_progress",
    "element_submissions",
    "plugin_irl_submissions",
    "classroom_members",
    // Course metadata so the guardian can render titles for the
    // child's enrollments (rows land in the mirror, not the parent's
    // own courses table).
    "courses",
];

/// One synced entity: a full-row JSON snapshot, LWW on `updated_at`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityRow {
    pub entity_id: String,
    pub data: serde_json::Value,
    pub updated_at: String,
}

/// The child's sealed activity snapshot.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GuardianActivityPayload {
    pub child_did: String,
    pub display_name: Option<String>,
    /// The child's self-reported birthdate — carried only inside the
    /// sealed link payload, never published.
    pub birthdate: Option<String>,
    pub tables: Vec<(String, Vec<ActivityRow>)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GuardianRequest {
    /// Parent → child: accept an invite and establish the link.
    Link {
        /// Hash of the invite code (proves possession; single use).
        code_hash: String,
        /// The link id the parent generated; both sides store it.
        link_id: String,
        guardian_did: String,
        guardian_stake_address: String,
        guardian_display_name: Option<String>,
        /// Parent-issued `RoleCredential` (role = "guardian",
        /// subject = child DID), JSON-serialised.
        guardian_vc_json: String,
    },
    /// Child → guardian: sealed [`GuardianActivityPayload`].
    ActivityPush { link_id: String, sealed: Vec<u8> },
    /// Guardian → child: request a fresh sealed snapshot. `sealed_marker`
    /// must open to `b"pull:<link_id>"` under the link key, proving the caller
    /// holds it — otherwise knowing a `link_id` would be enough to make a ward
    /// serialise and seal its whole synced dataset on demand.
    ActivityPull {
        link_id: String,
        #[serde(default)]
        sealed_marker: Vec<u8>,
    },
    /// Either side: revoke the link. `sealed_marker` must open to
    /// `b"revoke:<link_id>"` under the link key (proves key possession).
    Revoke {
        link_id: String,
        sealed_marker: Vec<u8>,
    },
    /// Child → guardian: sealed [`ApprovalRequest`], asking the guardian to
    /// allow something (see `crate::guardian_approval`).
    ApprovalRequest { link_id: String, sealed: Vec<u8> },
    /// Child → guardian: sealed [`ApprovalUpdate`]: a request settled other
    /// than by this guardian's answer (cancelled, answered or withdrawn by
    /// another guardian, expired).
    ApprovalUpdate { link_id: String, sealed: Vec<u8> },
    /// Guardian → child: sealed [`ApprovalAnswer`]: Allow, Don't allow or
    /// Withdraw.
    ApprovalAnswer { link_id: String, sealed: Vec<u8> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GuardianResponse {
    /// Link established; carries the child's initial sealed snapshot.
    Linked {
        sealed_snapshot: Vec<u8>,
        #[serde(skip)]
        notification: Option<Box<crate::notifications::Recorded>>,
    },
    /// Push applied; how many entity rows merged.
    Merged {
        rows: i64,
    },
    /// Pull result: a sealed [`GuardianActivityPayload`].
    Sealed {
        sealed: Vec<u8>,
    },
    /// An approval request, update or answer was taken. Carries the
    /// notification it raised here, for the app to announce, and whether it
    /// changed a request here, so the app acts on it even with
    /// notifications off.
    Acknowledged {
        #[serde(skip)]
        notification: Option<Box<crate::notifications::Recorded>>,
        #[serde(skip)]
        approvals_changed: bool,
    },
    Unauthorized,
    Error(String),
}

// ── sealing helpers (generic over the payload type) ─────────────────

pub fn seal<T: Serialize>(key: &[u8; 32], value: &T) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(value).map_err(|e| format!("serialize: {e}"))?;
    crate::crypto::content_crypto::encrypt(key, &json).map_err(|e| format!("seal: {e}"))
}

pub fn open<T: DeserializeOwned>(key: &[u8; 32], sealed: &[u8]) -> Result<T, String> {
    let plaintext = crate::crypto::content_crypto::decrypt(key, sealed)
        .map_err(|e| format!("open: {e}"))?
        .ok_or_else(|| "payload not encrypted / wrong key".to_string())?;
    serde_json::from_slice(&plaintext).map_err(|e| format!("parse: {e}"))
}

// ── link persistence ────────────────────────────────────────────────

pub fn record_pending_invite(
    conn: &Connection,
    code_hash: &str,
    shared_key: &[u8; 32],
    ttl_secs: i64,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM guardian_pending_invites WHERE expires_at < datetime('now')",
        [],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO guardian_pending_invites (code_hash, shared_key, expires_at) \
         VALUES (?1, ?2, datetime('now', ?3))",
        rusqlite::params![code_hash, &shared_key[..], format!("{ttl_secs} seconds")],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Consume a still-valid pending invite (single use).
pub fn take_pending_invite(conn: &Connection, code_hash: &str) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_pending_invites \
             WHERE code_hash = ?1 AND expires_at >= datetime('now')",
            rusqlite::params![code_hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM guardian_pending_invites WHERE code_hash = ?1",
        rusqlite::params![code_hash],
    )
    .map_err(|e| e.to_string())?;
    match blob {
        Some(b) if b.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&b);
            Ok(Some(key))
        }
        _ => Ok(None),
    }
}

/// Fetch a link's shared key, constrained to the expected side and a
/// non-revoked status.
pub fn get_link_key(
    conn: &Connection,
    link_id: &str,
    side: &str,
) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_links \
             WHERE id = ?1 AND side = ?2 AND status != 'revoked'",
            rusqlite::params![link_id, side],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match blob {
        Some(b) if b.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&b);
            Ok(Some(key))
        }
        Some(_) => Err("stored guardian key is not 32 bytes".into()),
        None => Ok(None),
    }
}

// ── snapshot build / apply ──────────────────────────────────────────

/// Read one local-DID-adjacent identity fields + serialise every
/// guardian-synced table into activity rows.
pub fn build_activity_snapshot(conn: &Connection) -> Result<GuardianActivityPayload, String> {
    let (display_name, birthdate): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT display_name, birthdate FROM local_identity WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or((None, None));
    let child_did: String = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    let mut tables = Vec::with_capacity(GUARDIAN_SYNC_TABLES.len());
    for table in GUARDIAN_SYNC_TABLES {
        tables.push((
            table.to_string(),
            table_activity_rows(conn, table, &child_did)?,
        ));
    }
    Ok(GuardianActivityPayload {
        child_did,
        display_name,
        birthdate,
        tables,
    })
}

/// Serialise every row of one guardian-synced table. The table name is
/// checked against [`GUARDIAN_SYNC_TABLES`] (never interpolate caller
/// input).
fn table_activity_rows(
    conn: &Connection,
    table: &str,
    child_did: &str,
) -> Result<Vec<ActivityRow>, String> {
    use rusqlite::types::ValueRef;
    if !GUARDIAN_SYNC_TABLES.contains(&table) {
        return Err(format!("table '{table}' is not guardian-synced"));
    }
    let (sql, learner) = if table == "plugin_irl_submissions" {
        (
            "SELECT * FROM plugin_irl_submissions WHERE learner_did = ?1 AND learner_did <> ''"
                .to_string(),
            Some(child_did),
        )
    } else {
        (format!("SELECT * FROM {table}"), None)
    };
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let col_names: Vec<String> = stmt
        .column_names()
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    let rows = stmt
        .query_map(rusqlite::params_from_iter(learner), |row| {
            let mut obj = serde_json::Map::new();
            for (i, name) in col_names.iter().enumerate() {
                let v = match row.get_ref(i)? {
                    ValueRef::Null => serde_json::Value::Null,
                    ValueRef::Integer(n) => serde_json::Value::from(n),
                    ValueRef::Real(f) => serde_json::Value::from(f),
                    ValueRef::Text(t) => {
                        serde_json::Value::from(String::from_utf8_lossy(t).to_string())
                    }
                    ValueRef::Blob(b) => {
                        use base64::Engine;
                        serde_json::Value::from(base64::engine::general_purpose::STANDARD.encode(b))
                    }
                };
                obj.insert(name.clone(), v);
            }
            let entity_id = match obj.get("id").and_then(|v| v.as_str()) {
                Some(id) => id.to_string(),
                // classroom_members has a composite key.
                None => {
                    let a = obj
                        .get("classroom_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let b = obj
                        .get("stake_address")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    format!("{a}:{b}")
                }
            };
            let updated_at = obj
                .get("updated_at")
                .or_else(|| obj.get("created_at"))
                .or_else(|| obj.get("enrolled_at"))
                .or_else(|| obj.get("joined_at"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            Ok(ActivityRow {
                entity_id,
                data: serde_json::Value::Object(obj),
                updated_at,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Merge an inbound snapshot into `guardian_activity_rows` (LWW) and
/// refresh the link's cached child metadata. Returns rows merged.
pub fn apply_activity_snapshot(
    conn: &Connection,
    link_id: &str,
    payload: &GuardianActivityPayload,
) -> Result<i64, String> {
    let mut merged = 0i64;
    for (table, rows) in &payload.tables {
        if !GUARDIAN_SYNC_TABLES.contains(&table.as_str()) {
            log::warn!("guardian: ignoring non-synced table '{table}' from ward");
            continue;
        }
        for row in rows {
            let data = serde_json::to_string(&row.data).map_err(|e| e.to_string())?;
            let changed = conn
                .execute(
                    "INSERT INTO guardian_activity_rows (link_id, table_name, entity_id, payload_json, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5) \
                     ON CONFLICT(link_id, table_name, entity_id) DO UPDATE SET \
                         payload_json = excluded.payload_json, \
                         updated_at = excluded.updated_at \
                     WHERE excluded.updated_at >= guardian_activity_rows.updated_at",
                    rusqlite::params![link_id, table, row.entity_id, data, row.updated_at],
                )
                .map_err(|e| e.to_string())?;
            merged += changed as i64;
        }
    }
    conn.execute(
        "UPDATE guardian_links SET \
             child_birthdate = COALESCE(?2, child_birthdate), \
             peer_display_name = COALESCE(?3, peer_display_name), \
             peer_did = CASE WHEN ?4 != '' THEN ?4 ELSE peer_did END, \
             last_sync_at = datetime('now'), updated_at = datetime('now') \
         WHERE id = ?1",
        rusqlite::params![
            link_id,
            payload.birthdate,
            payload.display_name,
            payload.child_did
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(merged)
}

// ── the protocol handler (pure function; unit-testable) ─────────────

/// Handle an inbound guardian request from `peer_id` (authenticated by
/// the transport).
pub fn handle_guardian_request(
    conn: &Connection,
    peer_id: &str,
    req: &GuardianRequest,
) -> GuardianResponse {
    match req {
        GuardianRequest::Link {
            code_hash,
            link_id,
            guardian_did,
            guardian_stake_address,
            guardian_display_name,
            guardian_vc_json,
        } => handle_link(
            conn,
            peer_id,
            code_hash,
            link_id,
            guardian_did,
            guardian_stake_address,
            guardian_display_name.as_deref(),
            guardian_vc_json,
        ),
        GuardianRequest::ActivityPush { link_id, sealed } => {
            let key = match get_link_key(conn, link_id, "guardian") {
                Ok(Some(k)) => k,
                Ok(None) => return GuardianResponse::Unauthorized,
                Err(e) => return GuardianResponse::Error(e),
            };
            let payload: GuardianActivityPayload = match open(&key, sealed) {
                Ok(p) => p,
                Err(e) => return GuardianResponse::Error(format!("open push: {e}")),
            };
            match crate::db::with_transaction(conn, || {
                apply_activity_snapshot(conn, link_id, &payload)
            }) {
                Ok(rows) => GuardianResponse::Merged { rows },
                Err(e) => GuardianResponse::Error(format!("apply push: {e}")),
            }
        }
        GuardianRequest::ActivityPull {
            link_id,
            sealed_marker,
        } => {
            let key = match get_link_key(conn, link_id, "ward") {
                Ok(Some(k)) => k,
                Ok(None) => return GuardianResponse::Unauthorized,
                Err(e) => return GuardianResponse::Error(e),
            };
            // Prove key possession before doing any work. `Revoke` already
            // required this; `ActivityPull` did not, so any peer that learned a
            // link_id could make the ward build and seal a full snapshot across
            // every guardian-synced table on demand. The reply was never
            // readable by them — it is sealed under a key they do not have —
            // but the work was free to demand.
            let marker: String = match open(&key, sealed_marker) {
                Ok(m) => m,
                Err(e) => return GuardianResponse::Error(format!("open pull: {e}")),
            };
            if marker != format!("pull:{link_id}") {
                return GuardianResponse::Unauthorized;
            }
            let snapshot = match build_activity_snapshot(conn) {
                Ok(s) => s,
                Err(e) => return GuardianResponse::Error(format!("snapshot: {e}")),
            };
            match seal(&key, &snapshot) {
                Ok(sealed) => {
                    let _ = conn.execute(
                        "UPDATE guardian_links SET last_sync_at = datetime('now') WHERE id = ?1",
                        rusqlite::params![link_id],
                    );
                    GuardianResponse::Sealed { sealed }
                }
                Err(e) => GuardianResponse::Error(format!("seal: {e}")),
            }
        }
        GuardianRequest::Revoke {
            link_id,
            sealed_marker,
        } => handle_revoke(conn, link_id, sealed_marker),
        GuardianRequest::ApprovalRequest { link_id, sealed } => {
            handle_approval_request(conn, link_id, sealed)
        }
        GuardianRequest::ApprovalUpdate { link_id, sealed } => {
            handle_approval_update(conn, link_id, sealed)
        }
        GuardianRequest::ApprovalAnswer { link_id, sealed } => {
            handle_approval_answer(conn, link_id, sealed)
        }
    }
}

/// Records a notification an approval message raised, and acknowledges.
/// A notification that cannot be recorded never refuses the message.
fn acknowledged(
    conn: &Connection,
    notification: Option<crate::notifications::NewNotification>,
    approvals_changed: bool,
) -> GuardianResponse {
    let notification = notification.and_then(|new| {
        crate::notifications::record_if_enabled(conn, &new)
            .map_err(|e| log::warn!("guardian approval: notification not recorded: {e}"))
            .ok()
            .flatten()
            .map(Box::new)
    });
    GuardianResponse::Acknowledged {
        notification,
        approvals_changed,
    }
}

/// Guardian side: store a ward's request. Only a link on which this profile
/// is the guardian can deliver one, and the payload must open under its key.
fn handle_approval_request(conn: &Connection, link_id: &str, sealed: &[u8]) -> GuardianResponse {
    let key = match get_link_key(conn, link_id, "guardian") {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let request: ApprovalRequest = match open(&key, sealed) {
        Ok(r) => r,
        Err(e) => return GuardianResponse::Error(format!("open approval request: {e}")),
    };
    // Repeats are expected: the ward re-sends until the link acknowledges.
    match crate::guardian_approval::receive_request(conn, link_id, &request) {
        Ok(notification) => {
            let changed = notification.is_some();
            acknowledged(conn, notification, changed)
        }
        Err(e) => GuardianResponse::Error(e.to_string()),
    }
}

/// Guardian side: a request this link holds settled on the ward.
fn handle_approval_update(conn: &Connection, link_id: &str, sealed: &[u8]) -> GuardianResponse {
    let key = match get_link_key(conn, link_id, "guardian") {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let update: ApprovalUpdate = match open(&key, sealed) {
        Ok(u) => u,
        Err(e) => return GuardianResponse::Error(format!("open approval update: {e}")),
    };
    // An update for a request this link never held is acknowledged too:
    // there is nothing to resend it for.
    match crate::guardian_approval::receive_update(conn, link_id, &update) {
        Ok(held) => acknowledged(conn, None, held),
        Err(e) => GuardianResponse::Error(e.to_string()),
    }
}

/// Ward side: apply a guardian's answer to a request this profile made,
/// bound to what the guardian saw. An answer that no longer applies (the
/// request settled first) is acknowledged and changes nothing; the guardian
/// hears how it settled on the next sync.
fn handle_approval_answer(conn: &Connection, link_id: &str, sealed: &[u8]) -> GuardianResponse {
    let key = match get_link_key(conn, link_id, "ward") {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let answer: ApprovalAnswer = match open(&key, sealed) {
        Ok(a) => a,
        Err(e) => return GuardianResponse::Error(format!("open approval answer: {e}")),
    };
    match crate::guardian_approval::apply_answer(conn, link_id, &answer, chrono::Utc::now()) {
        Ok(notification) => {
            let changed = notification.is_some();
            acknowledged(conn, notification, changed)
        }
        Err(e) => GuardianResponse::Error(e.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_link(
    conn: &Connection,
    peer_id: &str,
    code_hash: &str,
    link_id: &str,
    guardian_did: &str,
    guardian_stake_address: &str,
    guardian_display_name: Option<&str>,
    guardian_vc_json: &str,
) -> GuardianResponse {
    let invite_exists = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM guardian_pending_invites \
         WHERE code_hash = ?1 AND expires_at >= datetime('now'))",
        rusqlite::params![code_hash],
        |row| row.get::<_, bool>(0),
    );
    match invite_exists {
        Ok(true) => {}
        Ok(false) => return GuardianResponse::Unauthorized,
        Err(error) => return GuardianResponse::Error(error.to_string()),
    }

    match crate::db::with_transaction(conn, || {
        complete_guardian_link(
            conn,
            peer_id,
            code_hash,
            link_id,
            guardian_did,
            guardian_stake_address,
            guardian_display_name,
            guardian_vc_json,
        )
    }) {
        Ok((sealed_snapshot, notification)) => GuardianResponse::Linked {
            sealed_snapshot,
            notification: notification.map(Box::new),
        },
        Err(error) => GuardianResponse::Error(error),
    }
}

#[allow(clippy::too_many_arguments)]
fn complete_guardian_link(
    conn: &Connection,
    peer_id: &str,
    code_hash: &str,
    link_id: &str,
    guardian_did: &str,
    guardian_stake_address: &str,
    guardian_display_name: Option<&str>,
    guardian_vc_json: &str,
) -> Result<(Vec<u8>, Option<crate::notifications::Recorded>), String> {
    // Consume the invite inside the same transaction as credential verification,
    // link persistence, profile activation, and initial snapshot construction.
    let key = take_pending_invite(conn, code_hash)?
        .ok_or_else(|| "guardian invite expired or was already used".to_string())?;

    // Verify the guardianship credential: signature must check out,
    // issuer must be the claimed guardian, subject must be us.
    let vc: VerifiableCredential =
        alexandria_verify::vc::decode_credential(guardian_vc_json.as_bytes())
            .map_err(|error| format!("bad guardian VC: {error}"))?;
    if vc.issuer.as_str() != guardian_did {
        return Err("guardian VC issuer mismatch".into());
    }
    let local_did: String = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    if !local_did.is_empty() && vc.credential_subject.id.as_str() != local_did {
        return Err("guardian VC subject is not this profile".into());
    }
    let now = chrono::Utc::now().to_rfc3339();
    let policy = VerificationPolicy {
        reject_expired: true,
        require_integrity_anchor: false,
        // Guardianship rides as a RoleCredential (role=guardian); nothing
        // else may be accepted through this path.
        allowed_types: vec![crate::domain::vc::CredentialType::RoleCredential],
        reject_suspended: true,
        reject_superseded: true,
    };
    let result = verify_credential_db(conn, &vc, &now, &policy);
    if !result.valid_signature || !result.issuer_resolved {
        return Err("guardian VC signature verification failed".into());
    }

    // Store the credential locally (private by default — the VC-fetch
    // layer only serves it to the subject/allowlisted peers).
    let vc_id = vc
        .id
        .clone()
        .unwrap_or_else(|| format!("urn:guardian:{link_id}"));
    let integrity_hash = hex::encode(crate::crypto::hash::blake2b_256(
        guardian_vc_json.as_bytes(),
    ));
    conn.execute(
        "INSERT OR REPLACE INTO credentials \
         (id, issuer_did, subject_did, credential_type, claim_kind, \
          issuance_date, signed_vc_json, integrity_hash) \
         VALUES (?1, ?2, ?3, 'RoleCredential', 'role', ?4, ?5, ?6)",
        rusqlite::params![
            vc_id,
            guardian_did,
            vc.credential_subject.id.as_str(),
            vc.valid_from,
            guardian_vc_json,
            integrity_hash
        ],
    )
    .map_err(|error| format!("store guardian VC: {error}"))?;

    // Record the ward-side link and unlock the profile.
    conn.execute(
        "INSERT OR REPLACE INTO guardian_links \
         (id, side, peer_did, peer_stake_address, peer_peer_id, peer_display_name, \
          shared_key, status, guardian_vc_id) \
         VALUES (?1, 'ward', ?2, ?3, ?4, ?5, ?6, 'active', ?7)",
        rusqlite::params![
            link_id,
            guardian_did,
            guardian_stake_address,
            peer_id,
            guardian_display_name,
            &key[..],
            vc_id
        ],
    )
    .map_err(|error| format!("store link: {error}"))?;
    conn.execute(
        "UPDATE local_identity SET activation_state = 'active', updated_at = datetime('now') \
         WHERE id = 1 AND activation_state = 'pending_guardian'",
        [],
    )
    .map_err(|error| format!("activate profile: {error}"))?;

    // Reply with the initial sealed snapshot.
    let snapshot = build_activity_snapshot(conn).map_err(|error| format!("snapshot: {error}"))?;
    let sealed = seal(&key, &snapshot)?;
    let notification = crate::notifications::record_if_enabled(
        conn,
        &crate::notifications::for_guardian_linked(link_id, guardian_display_name),
    )
    .map_err(|e| e.to_string())?;
    Ok((sealed, notification))
}

fn handle_revoke(conn: &Connection, link_id: &str, sealed_marker: &[u8]) -> GuardianResponse {
    // Either side may receive a revoke; find the link whatever side we hold.
    let key = match get_link_key(conn, link_id, "ward").and_then(|k| match k {
        Some(k) => Ok(Some(k)),
        None => get_link_key(conn, link_id, "guardian"),
    }) {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let marker: String = match open(&key, sealed_marker) {
        Ok(m) => m,
        Err(e) => return GuardianResponse::Error(format!("open revoke: {e}")),
    };
    if marker != format!("revoke:{link_id}") {
        return GuardianResponse::Unauthorized;
    }

    match crate::db::with_transaction(conn, || {
        let side: Option<String> = conn
            .query_row(
                "SELECT side FROM guardian_links WHERE id = ?1",
                rusqlite::params![link_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        conn.execute(
            "UPDATE guardian_links SET status = 'revoked', updated_at = datetime('now') WHERE id = ?1",
            rusqlite::params![link_id],
        )
        .map_err(|error| format!("revoke link: {error}"))?;

        // Guardian revoked a still-minor ward → the gate comes back.
        if side.as_deref() == Some("ward") {
            let birthdate: Option<String> = conn
                .query_row(
                    "SELECT birthdate FROM local_identity WHERE id = 1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?
                .flatten();
            let still_minor = birthdate
                .as_deref()
                .map(|b| crate::domain::identity::is_minor(b, chrono::Utc::now().date_naive()))
                .unwrap_or(false);
            let has_other_active: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM guardian_links \
                     WHERE side = 'ward' AND status = 'active' AND id != ?1",
                    rusqlite::params![link_id],
                    |r| r.get(0),
                )
                .map_err(|error| error.to_string())?;
            if still_minor && !has_other_active {
                conn.execute(
                    "UPDATE local_identity SET activation_state = 'pending_guardian', \
                     updated_at = datetime('now') WHERE id = 1",
                    [],
                )
                .map_err(|error| format!("re-gate ward: {error}"))?;
            }
        }
        Ok(())
    }) {
        Ok(()) => GuardianResponse::Merged { rows: 0 },
        Err(error) => GuardianResponse::Error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn test_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn seed_identity(conn: &Connection, birthdate: Option<&str>, activation: &str) {
        conn.execute(
            "INSERT INTO local_identity (id, stake_address, payment_address, birthdate, activation_state) \
             VALUES (1, 'stake_child', 'addr_child', ?1, ?2)",
            rusqlite::params![birthdate, activation],
        )
        .unwrap();
    }

    fn seed_guardian_link(conn: &Connection, link_id: &str, side: &str, key: [u8; 32]) {
        conn.execute(
            "INSERT INTO guardian_links (id, side, peer_did, shared_key, status) \
             VALUES (?1, ?2, 'did:key:zPeer', ?3, 'active')",
            rusqlite::params![link_id, side, &key[..]],
        )
        .unwrap();
    }

    /// Privacy invariant: guardian data must never ride device sync.
    /// If someone adds these tables to SYNCABLE_TABLES, this fails and
    /// forces a deliberate decision.
    #[test]
    fn guardian_tables_never_device_synced() {
        for t in [
            "guardian_links",
            "guardian_pending_invites",
            "guardian_activity_rows",
            "guardian_approval_requests",
            "guardian_approval_deliveries",
            "guardian_ward_requests",
            "record_destination_requests",
            "record_destination_request_secrets",
            "org_grant_requests",
        ] {
            assert!(
                !crate::domain::sync::SYNCABLE_TABLES.contains(&t),
                "guardian table `{t}` must not be device-synced"
            );
        }
    }

    #[test]
    fn guardian_snapshot_only_includes_the_wards_own_review_submissions() {
        let db = test_db();
        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            "ward".to_owned(),
        )
        .unwrap();
        db.conn()
            .execute(
                "INSERT INTO plugin_irl_submissions(id, plugin_id, learner_did, submission_json)
             VALUES ('mine', 'irl', 'ward', '{}'), ('assigned', 'irl', 'peer', '{}')",
                [],
            )
            .unwrap();
        let snapshot = build_activity_snapshot(db.conn()).unwrap();
        let rows = snapshot
            .tables
            .iter()
            .find(|(name, _)| name == "plugin_irl_submissions")
            .unwrap();
        assert_eq!(
            rows.1
                .iter()
                .map(|r| r.entity_id.as_str())
                .collect::<Vec<_>>(),
            ["mine"]
        );
    }

    #[test]
    fn an_authenticated_completed_guardian_link_records_the_ward_inbox_once() {
        use crate::credentials::{IssueCredentialRequest, Issuer};
        use crate::domain::vc::{Claim, CredentialType, RoleClaim};
        let guardian_db = test_db();
        let ward_db = test_db();
        seed_identity(ward_db.conn(), Some("2012-01-01"), "pending_guardian");
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let guardian = crate::crypto::did::did_from_verifying_key(&key.verifying_key());
        let ward_key = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
        let ward = crate::crypto::did::did_from_verifying_key(&ward_key.verifying_key());
        ward_db
            .conn()
            .execute(
                "INSERT INTO app_settings (key,value) VALUES ('identity.local_did',?1)",
                [ward.as_str()],
            )
            .unwrap();
        let vc = crate::credentials::issue(
            guardian_db.conn(),
            &Issuer::from_key(key.clone()),
            &IssueCredentialRequest {
                credential_type: CredentialType::RoleCredential,
                subject: ward,
                claim: Claim::Role(RoleClaim {
                    role: "guardian".into(),
                    scope: Some(guardian.as_str().into()),
                }),
                evidence_refs: vec![],
                expiration_date: None,
                supersedes: None,
                integrity_session_id: None,
                integrity_policy: None,
            },
            &chrono::Utc::now().to_rfc3339(),
        )
        .unwrap();
        record_pending_invite(ward_db.conn(), "hash-valid", &[7; 32], 300).unwrap();
        let request = GuardianRequest::Link {
            code_hash: "hash-valid".into(),
            link_id: "link-valid".into(),
            guardian_did: guardian.as_str().into(),
            guardian_stake_address: "stake_parent".into(),
            guardian_display_name: Some("Parent".into()),
            guardian_vc_json: serde_json::to_string(&vc).unwrap(),
        };
        let response = handle_guardian_request(ward_db.conn(), "parent-peer", &request);
        assert!(
            matches!(response, GuardianResponse::Linked { .. }),
            "{response:?}"
        );
        let inbox = crate::notifications::list(ward_db.conn(), None, false).unwrap();
        assert_eq!(inbox.len(), 1, "the committed link owns its notification");
        assert_eq!(inbox[0].route.as_deref(), Some("/settings/guardian"));
        crate::notifications::clear(ward_db.conn()).unwrap();
        assert!(matches!(
            handle_guardian_request(ward_db.conn(), "parent-peer", &request),
            GuardianResponse::Unauthorized
        ));
        assert!(crate::notifications::list(ward_db.conn(), None, false)
            .unwrap()
            .is_empty());
        assert!(crate::notifications::list(guardian_db.conn(), None, false)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn link_without_pending_invite_is_unauthorized() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "pending_guardian");
        let req = GuardianRequest::Link {
            code_hash: "nope".into(),
            link_id: "l1".into(),
            guardian_did: "did:key:zParent".into(),
            guardian_stake_address: "stake_parent".into(),
            guardian_display_name: None,
            guardian_vc_json: "{}".into(),
        };
        assert!(matches!(
            handle_guardian_request(db.conn(), "12D3KooWParent", &req),
            GuardianResponse::Unauthorized
        ));
    }

    #[test]
    fn invite_is_single_use() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "pending_guardian");
        record_pending_invite(db.conn(), "hash1", &[7u8; 32], 300).unwrap();

        assert_eq!(
            take_pending_invite(db.conn(), "hash1").unwrap(),
            Some([7u8; 32])
        );
        // Consumed — second take fails.
        assert_eq!(take_pending_invite(db.conn(), "hash1").unwrap(), None);
    }

    #[test]
    fn expired_invite_is_rejected() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "pending_guardian");
        record_pending_invite(db.conn(), "hash2", &[7u8; 32], -10).unwrap();
        assert_eq!(take_pending_invite(db.conn(), "hash2").unwrap(), None);
    }

    #[test]
    fn invalid_link_credential_does_not_consume_invite() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "pending_guardian");
        record_pending_invite(db.conn(), "hash-invalid", &[7u8; 32], 300).unwrap();

        let response = handle_guardian_request(
            db.conn(),
            "12D3KooWParent",
            &GuardianRequest::Link {
                code_hash: "hash-invalid".into(),
                link_id: "l-invalid".into(),
                guardian_did: "did:key:zParent".into(),
                guardian_stake_address: "stake_parent".into(),
                guardian_display_name: None,
                guardian_vc_json: "not-json".into(),
            },
        );

        assert!(matches!(response, GuardianResponse::Error(_)));
        assert_eq!(
            take_pending_invite(db.conn(), "hash-invalid").unwrap(),
            Some([7u8; 32]),
            "failed verification must roll back single-use invite consumption"
        );
    }

    #[test]
    fn hostile_link_credential_json_is_refused_without_consuming_invite() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "pending_guardian");
        record_pending_invite(db.conn(), "hash-hostile", &[7u8; 32], 300).unwrap();
        let depth = alexandria_verify::vc::CREDENTIAL_JSON_LIMITS.max_depth + 1;

        for hostile in [
            format!("{}{}", "[".repeat(depth), "]".repeat(depth)),
            "{\"issuer\":\"did:key:zParent\",\"issuer\":\"did:key:zOther\"}".to_string(),
        ] {
            let response = handle_guardian_request(
                db.conn(),
                "12D3KooWParent",
                &GuardianRequest::Link {
                    code_hash: "hash-hostile".into(),
                    link_id: "l-hostile".into(),
                    guardian_did: "did:key:zParent".into(),
                    guardian_stake_address: "stake_parent".into(),
                    guardian_display_name: None,
                    guardian_vc_json: hostile,
                },
            );
            assert!(
                matches!(&response, GuardianResponse::Error(message) if message.starts_with("bad guardian VC")),
                "unexpected response: {response:?}"
            );
        }
        assert_eq!(
            take_pending_invite(db.conn(), "hash-hostile").unwrap(),
            Some([7u8; 32])
        );
    }

    #[test]
    fn push_with_wrong_key_errors_and_unknown_link_unauthorized() {
        let db = test_db();
        seed_identity(db.conn(), None, "active");
        let key = [3u8; 32];
        seed_guardian_link(db.conn(), "l1", "guardian", key);

        // Unknown link.
        let req = GuardianRequest::ActivityPush {
            link_id: "does-not-exist".into(),
            sealed: vec![1, 2, 3],
        };
        assert!(matches!(
            handle_guardian_request(db.conn(), "12D3KooWChild", &req),
            GuardianResponse::Unauthorized
        ));

        // Wrong key / tampered ciphertext.
        let wrong = seal(&[9u8; 32], &GuardianActivityPayload::default()).unwrap();
        let req = GuardianRequest::ActivityPush {
            link_id: "l1".into(),
            sealed: wrong,
        };
        assert!(matches!(
            handle_guardian_request(db.conn(), "12D3KooWChild", &req),
            GuardianResponse::Error(_)
        ));
    }

    #[test]
    fn push_merges_lww_rows() {
        let db = test_db();
        seed_identity(db.conn(), None, "active");
        let key = [4u8; 32];
        seed_guardian_link(db.conn(), "l1", "guardian", key);

        let payload = GuardianActivityPayload {
            child_did: "did:key:zChild".into(),
            display_name: Some("Ada".into()),
            birthdate: Some("2012-05-01".into()),
            tables: vec![(
                "enrollments".into(),
                vec![ActivityRow {
                    entity_id: "en1".into(),
                    data: serde_json::json!({"id": "en1", "course_id": "c1", "status": "active"}),
                    updated_at: "2026-07-01T00:00:00Z".into(),
                }],
            )],
        };
        let sealed = seal(&key, &payload).unwrap();
        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed,
            },
        );
        assert!(matches!(resp, GuardianResponse::Merged { rows: 1 }));

        // Older row does not clobber newer.
        let older = GuardianActivityPayload {
            tables: vec![(
                "enrollments".into(),
                vec![ActivityRow {
                    entity_id: "en1".into(),
                    data: serde_json::json!({"id": "en1", "status": "stale"}),
                    updated_at: "2020-01-01T00:00:00Z".into(),
                }],
            )],
            ..payload.clone()
        };
        let sealed = seal(&key, &older).unwrap();
        let _ = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed,
            },
        );
        let stored: String = db
            .conn()
            .query_row(
                "SELECT payload_json FROM guardian_activity_rows WHERE entity_id = 'en1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stored.contains("\"active\""), "older write must not win");

        // Cached child metadata refreshed.
        let bd: Option<String> = db
            .conn()
            .query_row(
                "SELECT child_birthdate FROM guardian_links WHERE id = 'l1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bd.as_deref(), Some("2012-05-01"));
    }

    #[test]
    fn failed_push_rolls_back_all_activity_rows() {
        let db = test_db();
        seed_identity(db.conn(), None, "active");
        let key = [4u8; 32];
        seed_guardian_link(db.conn(), "l1", "guardian", key);
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_second_guardian_row \
                 BEFORE INSERT ON guardian_activity_rows \
                 WHEN NEW.entity_id = 'en2' \
                 BEGIN SELECT RAISE(FAIL, 'injected guardian row failure'); END;",
            )
            .unwrap();

        let row = |id: &str| ActivityRow {
            entity_id: id.into(),
            data: serde_json::json!({"id": id, "status": "active"}),
            updated_at: "2026-07-01T00:00:00Z".into(),
        };
        let payload = GuardianActivityPayload {
            child_did: "did:key:zChild".into(),
            display_name: Some("Ada".into()),
            birthdate: None,
            tables: vec![("enrollments".into(), vec![row("en1"), row("en2")])],
        };
        let response = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed: seal(&key, &payload).unwrap(),
            },
        );

        assert!(matches!(response, GuardianResponse::Error(_)));
        let stored: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM guardian_activity_rows WHERE link_id = 'l1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, 0, "a partially applied snapshot must roll back");
    }

    #[test]
    fn pull_returns_sealed_snapshot_openable_with_link_key() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [5u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);
        // FK order: the course row must exist before the enrollment.
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'C', 'stake_x')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status) VALUES ('en1', 'c1', 'active')",
                [],
            )
            .unwrap();

        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWParent",
            &GuardianRequest::ActivityPull {
                link_id: "l1".into(),
                sealed_marker: seal(&key, &"pull:l1".to_string()).unwrap(),
            },
        );
        let GuardianResponse::Sealed { sealed } = resp else {
            panic!("expected Sealed, got {resp:?}");
        };
        let snapshot: GuardianActivityPayload = open(&key, &sealed).unwrap();
        assert_eq!(snapshot.birthdate.as_deref(), Some("2012-01-01"));
        let enrollments = snapshot
            .tables
            .iter()
            .find(|(t, _)| t == "enrollments")
            .unwrap();
        assert_eq!(enrollments.1.len(), 1);
        assert_eq!(enrollments.1[0].entity_id, "en1");
    }

    #[test]
    fn revoke_requires_key_possession_and_regates_minor_ward() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [6u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);

        // Bad marker (sealed under the wrong key) → rejected, link intact.
        let bad = seal(&[1u8; 32], &"revoke:l1".to_string()).unwrap();
        assert!(matches!(
            handle_guardian_request(
                db.conn(),
                "12D3KooWParent",
                &GuardianRequest::Revoke {
                    link_id: "l1".into(),
                    sealed_marker: bad,
                }
            ),
            GuardianResponse::Error(_)
        ));

        // Correct marker → revoked, and the still-minor ward re-gates.
        let good = seal(&key, &"revoke:l1".to_string()).unwrap();
        assert!(matches!(
            handle_guardian_request(
                db.conn(),
                "12D3KooWParent",
                &GuardianRequest::Revoke {
                    link_id: "l1".into(),
                    sealed_marker: good,
                }
            ),
            GuardianResponse::Merged { .. }
        ));
        let (status, activation): (String, String) = db
            .conn()
            .query_row(
                "SELECT gl.status, li.activation_state \
                 FROM guardian_links gl, local_identity li WHERE gl.id = 'l1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "revoked");
        assert_eq!(activation, "pending_guardian");
    }

    #[test]
    fn failed_minor_regating_rolls_back_link_revocation() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [6u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_guardian_regating \
                 BEFORE UPDATE OF activation_state ON local_identity \
                 WHEN NEW.activation_state = 'pending_guardian' \
                 BEGIN SELECT RAISE(FAIL, 'injected guardian regating failure'); END;",
            )
            .unwrap();

        let response = handle_guardian_request(
            db.conn(),
            "12D3KooWParent",
            &GuardianRequest::Revoke {
                link_id: "l1".into(),
                sealed_marker: seal(&key, &"revoke:l1".to_string()).unwrap(),
            },
        );

        assert!(matches!(response, GuardianResponse::Error(_)));
        let status: String = db
            .conn()
            .query_row(
                "SELECT status FROM guardian_links WHERE id = 'l1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "active", "failed re-gating must preserve the link");
    }

    #[test]
    fn revoke_leaves_adult_ward_active() {
        let db = test_db();
        // Ward is 18+ now.
        seed_identity(db.conn(), Some("2000-01-01"), "active");
        let key = [8u8; 32];
        seed_guardian_link(db.conn(), "l2", "ward", key);

        let good = seal(&key, &"revoke:l2".to_string()).unwrap();
        let _ = handle_guardian_request(
            db.conn(),
            "12D3KooWParent",
            &GuardianRequest::Revoke {
                link_id: "l2".into(),
                sealed_marker: good,
            },
        );
        let activation: String = db
            .conn()
            .query_row(
                "SELECT activation_state FROM local_identity WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(activation, "active");
    }

    /// The finding: `ActivityPull` took only a `link_id`, so any peer that
    /// learned one could make the ward serialise and seal its whole synced
    /// dataset on demand. The reply was never readable by them, but the work
    /// was free to ask for. `Revoke` already required a marker; this now
    /// matches it.
    #[test]
    fn a_pull_without_the_link_key_is_refused() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [5u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);
        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWGuardian",
            &GuardianRequest::ActivityPull {
                link_id: "l1".into(),
                sealed_marker: Vec::new(),
            },
        );
        assert!(matches!(resp, GuardianResponse::Error(_)));

        // A marker sealed under some other key is no better.
        let wrong = [9u8; 32];
        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWGuardian",
            &GuardianRequest::ActivityPull {
                link_id: "l1".into(),
                sealed_marker: seal(&wrong, &"pull:l1".to_string()).unwrap(),
            },
        );
        assert!(matches!(resp, GuardianResponse::Error(_)));
    }

    /// A marker for a different link must not open this one.
    #[test]
    fn a_pull_marker_does_not_transfer_between_links() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [5u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);
        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWGuardian",
            &GuardianRequest::ActivityPull {
                link_id: "l1".into(),
                sealed_marker: seal(&key, &"pull:some-other-link".to_string()).unwrap(),
            },
        );
        assert!(matches!(resp, GuardianResponse::Unauthorized));
    }

    // ── guardian approval over the link ────────────────────────────────

    use crate::guardian_approval::{
        self as approvals, ApprovalPayload, DestinationAsk, GrantAsk, GrantRecordsAsk,
        GrantSkillAsk, GuardianAnswer, GuardianRequestStatus,
    };

    /// A ward profile with an active link to each `(link id, key, name)`.
    fn ward_with(guardians: &[(&str, [u8; 32], &str)]) -> Database {
        let db = test_db();
        for (link_id, key, name) in guardians {
            db.conn()
                .execute(
                    "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status) \
                     VALUES (?1, 'ward', 'did:key:zGuardian', ?2, ?3, 'active')",
                    rusqlite::params![link_id, name, &key[..]],
                )
                .unwrap();
        }
        db
    }

    /// A guardian profile linked to one ward on `link_id`.
    fn guardian_of(link_id: &str, key: [u8; 32]) -> Database {
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status) \
                 VALUES (?1, 'guardian', 'did:key:zWard', 'Arjun', ?2, 'active')",
                rusqlite::params![link_id, &key[..]],
            )
            .unwrap();
        db
    }

    /// The ward's side of one guardian sync on `link_id`, as
    /// `commands::guardian` runs it: everything that link has not heard.
    fn ward_syncs(ward: &Connection, link_id: &str, key: [u8; 32], guardian: &Connection) {
        for message in approvals::outgoing(ward, link_id).unwrap() {
            let request = match &message {
                approvals::Outgoing::Request(r) => GuardianRequest::ApprovalRequest {
                    link_id: link_id.into(),
                    sealed: seal(&key, r).unwrap(),
                },
                approvals::Outgoing::Update(u) => GuardianRequest::ApprovalUpdate {
                    link_id: link_id.into(),
                    sealed: seal(&key, u).unwrap(),
                },
            };
            let response = handle_guardian_request(guardian, "peer", &request);
            assert!(
                matches!(response, GuardianResponse::Acknowledged { .. }),
                "{response:?}"
            );
            approvals::mark_sent(ward, link_id, message.request_id(), message.status()).unwrap();
        }
    }

    /// The guardian's side of one sync: its undelivered answers.
    fn guardian_syncs(guardian: &Connection, link_id: &str, key: [u8; 32], ward: &Connection) {
        for answer in approvals::undelivered(guardian, link_id).unwrap() {
            let response = handle_guardian_request(
                ward,
                "peer",
                &GuardianRequest::ApprovalAnswer {
                    link_id: link_id.into(),
                    sealed: seal(&key, &answer).unwrap(),
                },
            );
            if matches!(response, GuardianResponse::Acknowledged { .. }) {
                approvals::mark_delivered(guardian, link_id, &answer).unwrap();
            }
        }
    }

    fn guardian_status(
        guardian: &Connection,
        id: &str,
    ) -> (GuardianRequestStatus, bool, Option<String>) {
        let request = approvals::ward_requests(guardian)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .expect("the guardian holds the request");
        (request.status, request.by_other, request.by_name)
    }

    fn ward_status(ward: &Connection, id: &str) -> GuardianRequestStatus {
        approvals::request_by_id(ward, id).unwrap().unwrap().status
    }

    fn notified(conn: &Connection, kind: &str) -> usize {
        crate::notifications::list(conn, None, false)
            .unwrap()
            .iter()
            .filter(|n| n.kind.as_str() == kind)
            .count()
    }

    fn ai_payload() -> ApprovalPayload {
        ApprovalPayload::AiConnection {
            connection_name: "Work OpenAI".into(),
            endpoint: "https://api.openai.com/v1".into(),
            model: "gpt-5.1-mini".into(),
        }
    }

    fn destination_payload() -> ApprovalPayload {
        ApprovalPayload::RecordDestination(DestinationAsk {
            endpoint: "https://lrs.example.org/xapi/".into(),
            location: "remote".into(),
            course_titles: vec!["Algebra I".into()],
            include_interactions: false,
            identifier: "pairwise".into(),
            actor_name: "a7f3c9e2".into(),
        })
    }

    fn grant_payload() -> ApprovalPayload {
        ApprovalPayload::OrgGrant(GrantAsk {
            organisation: "Northwind Academy".into(),
            domain: "northwind.example".into(),
            purpose: "Admissions review".into(),
            skills: vec![GrantSkillAsk {
                name: "Linear equations".into(),
                bloom_level: "apply".into(),
            }],
            keep_in_sync: true,
            records: Some(GrantRecordsAsk {
                course_titles: vec!["Algebra I".into()],
                include_interactions: true,
                identifier: "proposed".into(),
                proposed_home_page: Some("https://sis.northwind.example".into()),
            }),
        })
    }

    fn answer_of(
        guardian: &Connection,
        id: &str,
        answer: GuardianAnswer,
    ) -> approvals::ApprovalAnswer {
        let request = approvals::ward_requests(guardian)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        approvals::ApprovalAnswer {
            request_id: id.into(),
            binding: approvals::binding_of(&request.payload).unwrap(),
            answer,
        }
    }

    #[test]
    fn a_request_of_each_kind_reaches_only_its_guardians_and_the_answer_only_its_ward() {
        let key = [7u8; 32];
        let ward = ward_with(&[("link", key, "Priya")]);
        let w = ward.conn();
        let guardian = guardian_of("link", key);
        let g = guardian.conn();
        let stranger = guardian_of("other-link", [9u8; 32]);
        let now = chrono::Utc::now();

        let mut ids = Vec::new();
        for (subject, payload) in [
            ("c1", ai_payload()),
            ("d1", destination_payload()),
            ("r1", grant_payload()),
        ] {
            ids.push(approvals::ask(w, subject, payload, None, now).unwrap().id);
        }
        ward_syncs(w, "link", key, g);
        // Sent again, nothing changes: each request is held once.
        let again = approvals::outgoing(w, "link").unwrap();
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(approvals::ward_requests(g).unwrap().len(), 3);
        assert!(approvals::ward_requests(stranger.conn())
            .unwrap()
            .is_empty());

        // A request sealed under another key, or sent to a link this profile
        // is not the guardian on, is refused.
        let forged = approvals::ApprovalRequest {
            request_id: "forged".into(),
            binding: approvals::binding_of(&ai_payload()).unwrap(),
            requested_at: "2026-12-04T10:00:00Z".into(),
            expires_at: None,
            payload: ai_payload(),
        };
        assert!(matches!(
            handle_guardian_request(
                g,
                "peer",
                &GuardianRequest::ApprovalRequest {
                    link_id: "link".into(),
                    sealed: seal(&[9u8; 32], &forged).unwrap()
                }
            ),
            GuardianResponse::Error(_)
        ));
        assert!(matches!(
            handle_guardian_request(
                w,
                "peer",
                &GuardianRequest::ApprovalRequest {
                    link_id: "link".into(),
                    sealed: seal(&key, &forged).unwrap()
                }
            ),
            GuardianResponse::Unauthorized
        ));
        // A request whose binding does not match what it asks is refused.
        let mismatched = approvals::ApprovalRequest {
            binding: "not the digest".into(),
            payload: grant_payload(),
            ..forged.clone()
        };
        assert!(matches!(
            handle_guardian_request(
                g,
                "peer",
                &GuardianRequest::ApprovalRequest {
                    link_id: "link".into(),
                    sealed: seal(&key, &mismatched).unwrap()
                }
            ),
            GuardianResponse::Error(_)
        ));

        // An answer reaches only the ward; on the guardian's side of the
        // link it is unauthorised.
        for id in &ids {
            assert!(approvals::answer(g, "link", id, GuardianAnswer::Allow, now).unwrap());
        }
        let answer = approvals::undelivered(g, "link").unwrap().remove(0);
        assert!(matches!(
            handle_guardian_request(
                g,
                "peer",
                &GuardianRequest::ApprovalAnswer {
                    link_id: "link".into(),
                    sealed: seal(&key, &answer).unwrap()
                }
            ),
            GuardianResponse::Unauthorized
        ));
        guardian_syncs(g, "link", key, w);
        for id in &ids {
            assert_eq!(ward_status(w, id), GuardianRequestStatus::Approved);
        }
        assert!(approvals::undelivered(g, "link").unwrap().is_empty());
    }

    #[test]
    fn an_answer_for_a_changed_cancelled_or_expired_request_does_not_apply() {
        let key = [7u8; 32];
        let ward = ward_with(&[("link", key, "Priya")]);
        let w = ward.conn();
        let guardian = guardian_of("link", key);
        let g = guardian.conn();
        let now = chrono::Utc::now();

        // A different binding: an answer for something other than what the
        // ward asked.
        let grant = approvals::ask(w, "r1", grant_payload(), None, now).unwrap();
        ward_syncs(w, "link", key, g);
        let forged = approvals::ApprovalAnswer {
            binding: approvals::binding_of(&destination_payload()).unwrap(),
            ..answer_of(g, &grant.id, GuardianAnswer::Allow)
        };
        assert!(matches!(
            handle_guardian_request(
                w,
                "peer",
                &GuardianRequest::ApprovalAnswer {
                    link_id: "link".into(),
                    sealed: seal(&key, &forged).unwrap()
                }
            ),
            GuardianResponse::Error(_)
        ));
        assert_eq!(ward_status(w, &grant.id), GuardianRequestStatus::Pending);

        // Cancelled: the guardian hears it and cannot allow it any more; an
        // answer already in flight changes nothing.
        let destination = approvals::ask(w, "d1", destination_payload(), None, now).unwrap();
        ward_syncs(w, "link", key, g);
        let in_flight = answer_of(g, &destination.id, GuardianAnswer::Allow);
        approvals::cancel(w, &destination.id, now).unwrap();
        handle_guardian_request(
            w,
            "peer",
            &GuardianRequest::ApprovalAnswer {
                link_id: "link".into(),
                sealed: seal(&key, &in_flight).unwrap(),
            },
        );
        assert_eq!(
            ward_status(w, &destination.id),
            GuardianRequestStatus::Cancelled
        );
        ward_syncs(w, "link", key, g);
        assert_eq!(
            guardian_status(g, &destination.id).0,
            GuardianRequestStatus::Cancelled
        );
        assert!(
            !approvals::answer(g, "link", &destination.id, GuardianAnswer::Allow, now).unwrap()
        );

        // Expired: a grant request lapses with the organisation's access
        // request; an Allow after that sends nothing and leaves a note.
        let soon = (now + chrono::Duration::seconds(2)).to_rfc3339();
        let lapsing = approvals::ask(w, "r2", grant_payload(), Some(soon), now).unwrap();
        ward_syncs(w, "link", key, g);
        assert!(approvals::answer(g, "link", &lapsing.id, GuardianAnswer::Allow, now).unwrap());
        let late = approvals::undelivered(g, "link").unwrap().remove(0);
        let after = now + chrono::Duration::seconds(5);
        assert!(
            approvals::apply_answer(w, "link", &late, after)
                .unwrap()
                .is_none(),
            "no notification for an answer that did not apply"
        );
        let expired = approvals::request_by_id(w, &lapsing.id).unwrap().unwrap();
        assert_eq!(expired.status, GuardianRequestStatus::Expired);
        assert_eq!(expired.note.as_deref(), Some("allowed_after_expiry"));
        // The guardian hears it expired.
        ward_syncs(w, "link", key, g);
        assert_eq!(
            guardian_status(g, &lapsing.id).0,
            GuardianRequestStatus::Expired
        );
    }

    #[test]
    fn with_two_guardians_the_first_answer_settles_it_and_either_can_withdraw() {
        let (priya, sam) = ([7u8; 32], [8u8; 32]);
        let ward = ward_with(&[("priya", priya, "Priya"), ("sam", sam, "Sam")]);
        let w = ward.conn();
        let guardian_p = guardian_of("priya", priya);
        let guardian_s = guardian_of("sam", sam);
        let (p, s) = (guardian_p.conn(), guardian_s.conn());
        let now = chrono::Utc::now();

        let request = approvals::ask(w, "d1", destination_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, p);
        ward_syncs(w, "sam", sam, s);
        // Both answer before hearing of the other: Sam's Allow arrives first.
        assert!(approvals::answer(s, "sam", &request.id, GuardianAnswer::Allow, now).unwrap());
        assert!(approvals::answer(p, "priya", &request.id, GuardianAnswer::Decline, now).unwrap());
        guardian_syncs(s, "sam", sam, w);
        guardian_syncs(p, "priya", priya, w);
        let settled = approvals::request_by_id(w, &request.id).unwrap().unwrap();
        assert_eq!(settled.status, GuardianRequestStatus::Approved);
        assert_eq!(settled.decided_by_name.as_deref(), Some("Sam"));

        // Priya hears that Sam allowed it; she cannot answer it again.
        ward_syncs(w, "priya", priya, p);
        assert_eq!(
            guardian_status(p, &request.id),
            (GuardianRequestStatus::Approved, true, Some("Sam".into()))
        );
        assert!(!approvals::answer(p, "priya", &request.id, GuardianAnswer::Allow, now).unwrap());
        assert!(!approvals::answer(p, "priya", &request.id, GuardianAnswer::Decline, now).unwrap());
        ward_syncs(w, "sam", sam, s);
        assert_eq!(
            guardian_status(s, &request.id),
            (GuardianRequestStatus::Approved, false, None)
        );

        // Either guardian may withdraw it: Priya does.
        assert!(approvals::answer(p, "priya", &request.id, GuardianAnswer::Withdraw, now).unwrap());
        guardian_syncs(p, "priya", priya, w);
        let withdrawn = approvals::request_by_id(w, &request.id).unwrap().unwrap();
        assert_eq!(withdrawn.status, GuardianRequestStatus::Withdrawn);
        assert_eq!(withdrawn.decided_by_name.as_deref(), Some("Priya"));
        ward_syncs(w, "sam", sam, s);
        assert_eq!(
            guardian_status(s, &request.id),
            (GuardianRequestStatus::Withdrawn, true, Some("Priya".into()))
        );
        ward_syncs(w, "priya", priya, p);
        assert_eq!(
            guardian_status(p, &request.id),
            (GuardianRequestStatus::Withdrawn, false, None)
        );

        // Sam can withdraw something Priya allowed, too.
        let second = approvals::ask(w, "c1", ai_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, p);
        ward_syncs(w, "sam", sam, s);
        assert!(approvals::answer(p, "priya", &second.id, GuardianAnswer::Allow, now).unwrap());
        guardian_syncs(p, "priya", priya, w);
        ward_syncs(w, "sam", sam, s);
        assert!(approvals::answer(s, "sam", &second.id, GuardianAnswer::Withdraw, now).unwrap());
        guardian_syncs(s, "sam", sam, w);
        assert_eq!(ward_status(w, &second.id), GuardianRequestStatus::Withdrawn);
    }

    #[test]
    fn a_guardian_whose_answer_did_not_apply_hears_how_the_request_stands() {
        let (priya, sam) = ([7u8; 32], [8u8; 32]);
        let ward = ward_with(&[("priya", priya, "Priya"), ("sam", sam, "Sam")]);
        let w = ward.conn();
        let guardian_p = guardian_of("priya", priya);
        let guardian_s = guardian_of("sam", sam);
        let (p, s) = (guardian_p.conn(), guardian_s.conn());
        let now = chrono::Utc::now();

        // Both allow before hearing of the other: Priya hears it was Sam's.
        let first = approvals::ask(w, "d1", destination_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, p);
        ward_syncs(w, "sam", sam, s);
        assert!(approvals::answer(s, "sam", &first.id, GuardianAnswer::Allow, now).unwrap());
        assert!(approvals::answer(p, "priya", &first.id, GuardianAnswer::Allow, now).unwrap());
        guardian_syncs(s, "sam", sam, w);
        guardian_syncs(p, "priya", priya, w);
        ward_syncs(w, "priya", priya, p);
        assert_eq!(
            guardian_status(p, &first.id),
            (GuardianRequestStatus::Approved, true, Some("Sam".into()))
        );

        // Priya allows and withdraws before the ward heard either: the ward
        // still waits, and so does her copy, so she can answer again.
        let second = approvals::ask(w, "c1", ai_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, p);
        assert!(approvals::answer(p, "priya", &second.id, GuardianAnswer::Allow, now).unwrap());
        assert!(approvals::answer(p, "priya", &second.id, GuardianAnswer::Withdraw, now).unwrap());
        guardian_syncs(p, "priya", priya, w);
        assert_eq!(ward_status(w, &second.id), GuardianRequestStatus::Pending);
        ward_syncs(w, "priya", priya, p);
        assert_eq!(
            guardian_status(p, &second.id),
            (GuardianRequestStatus::Pending, false, None)
        );
        assert!(approvals::undelivered(p, "priya").unwrap().is_empty());
        assert!(approvals::answer(p, "priya", &second.id, GuardianAnswer::Allow, now).unwrap());
        guardian_syncs(p, "priya", priya, w);
        assert_eq!(ward_status(w, &second.id), GuardianRequestStatus::Approved);
        ward_syncs(w, "priya", priya, p);
        assert!(approvals::outgoing(w, "priya").unwrap().is_empty());

        // An Allow whose acknowledgement was lost is sent again; the ward
        // tells Priya it is hers, and she stops sending it.
        let third = approvals::ask(w, "c2", ai_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, p);
        assert!(approvals::answer(p, "priya", &third.id, GuardianAnswer::Allow, now).unwrap());
        let allow = answer_of(p, &third.id, GuardianAnswer::Allow);
        let lost = handle_guardian_request(
            w,
            "peer",
            &GuardianRequest::ApprovalAnswer {
                link_id: "priya".into(),
                sealed: seal(&priya, &allow).unwrap(),
            },
        );
        assert!(matches!(lost, GuardianResponse::Acknowledged { .. }));
        guardian_syncs(p, "priya", priya, w);
        ward_syncs(w, "priya", priya, p);
        assert_eq!(
            guardian_status(p, &third.id),
            (GuardianRequestStatus::Approved, false, None)
        );
        assert!(approvals::undelivered(p, "priya").unwrap().is_empty());
        assert!(approvals::outgoing(w, "priya").unwrap().is_empty());
    }

    #[test]
    fn a_cancellation_reaches_every_guardian_and_leaves_no_way_to_allow() {
        let (priya, sam) = ([7u8; 32], [8u8; 32]);
        let ward = ward_with(&[("priya", priya, "Priya"), ("sam", sam, "Sam")]);
        let w = ward.conn();
        let guardian_p = guardian_of("priya", priya);
        let guardian_s = guardian_of("sam", sam);
        let now = chrono::Utc::now();
        let request = approvals::ask(w, "r1", grant_payload(), None, now).unwrap();
        ward_syncs(w, "priya", priya, guardian_p.conn());
        ward_syncs(w, "sam", sam, guardian_s.conn());

        approvals::cancel(w, &request.id, now).unwrap();
        assert!(
            approvals::cancel(w, &request.id, now).is_err(),
            "only a pending request"
        );
        for (link, key, guardian) in [("priya", priya, &guardian_p), ("sam", sam, &guardian_s)] {
            ward_syncs(w, link, key, guardian.conn());
            assert_eq!(
                guardian_status(guardian.conn(), &request.id),
                (GuardianRequestStatus::Cancelled, true, None)
            );
            assert!(!approvals::answer(
                guardian.conn(),
                link,
                &request.id,
                GuardianAnswer::Allow,
                now
            )
            .unwrap());
            assert!(approvals::undelivered(guardian.conn(), link)
                .unwrap()
                .is_empty());
        }
    }

    #[test]
    fn notifications_are_recorded_once_per_request_answer_and_withdrawal() {
        let key = [7u8; 32];
        let ward = ward_with(&[("link", key, "Priya")]);
        let w = ward.conn();
        let guardian = guardian_of("link", key);
        let g = guardian.conn();
        let now = chrono::Utc::now();

        let allowed = approvals::ask(w, "c1", ai_payload(), None, now).unwrap();
        let declined = approvals::ask(w, "d1", destination_payload(), None, now).unwrap();
        ward_syncs(w, "link", key, g);
        // Requests sent twice (the acknowledgement was lost) notify once.
        w.execute("DELETE FROM guardian_approval_deliveries", [])
            .unwrap();
        ward_syncs(w, "link", key, g);
        assert_eq!(notified(g, "guardian_approval_requested"), 2);

        assert!(approvals::answer(g, "link", &allowed.id, GuardianAnswer::Allow, now).unwrap());
        assert!(approvals::answer(g, "link", &declined.id, GuardianAnswer::Decline, now).unwrap());
        // The acknowledgement is lost, so the answers are delivered twice.
        for answer in approvals::undelivered(g, "link").unwrap() {
            for _ in 0..2 {
                handle_guardian_request(
                    w,
                    "peer",
                    &GuardianRequest::ApprovalAnswer {
                        link_id: "link".into(),
                        sealed: seal(&key, &answer).unwrap(),
                    },
                );
            }
        }
        assert_eq!(notified(w, "guardian_approval_allowed"), 1);
        assert_eq!(notified(w, "guardian_approval_declined"), 1);

        assert!(approvals::answer(g, "link", &allowed.id, GuardianAnswer::Withdraw, now).unwrap());
        guardian_syncs(g, "link", key, w);
        guardian_syncs(g, "link", key, w);
        assert_eq!(notified(w, "guardian_approval_withdrawn"), 1);
        // The guardian's device hears of nothing but new requests.
        ward_syncs(w, "link", key, g);
        assert_eq!(crate::notifications::list(g, None, false).unwrap().len(), 2);
        // The ward's device hears of nothing it did itself.
        let cancelled = approvals::ask(w, "r1", grant_payload(), None, now).unwrap();
        approvals::cancel(w, &cancelled.id, now).unwrap();
        assert_eq!(crate::notifications::list(w, None, false).unwrap().len(), 3);
    }
}
