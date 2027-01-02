//! Guardian link protocol (`{protocol_namespace}/guardian/1.0`).
//!
//! Cross-USER by design — unlike device sync there is no stake-address
//! match. The authentication chain:
//!
//!   1. The counterparty's libp2p `PeerId` is authenticated by the
//!      TLS transport handshake.
//!   2. `Link` is authorised by possession of a single-use invite code
//!      the child generated (consumed on first use, replay-proof).
//!   3. Everything else is authorised by the per-link 32-byte AEAD
//!      key: a payload that does not open under the stored key is
//!      rejected, and replies seal under the same key.
//!
//! Privacy invariants:
//! - Guardian data NEVER rides gossip or device sync.
//! - Every payload is computed per recipient on the sending device with
//!   explicit column projections (never `SELECT *`).
//! - Raw answers (`answers_json`, `submission_json`, `draft_answers_json`,
//!   `submitted_answers_json`, `score_details_json`), private notes,
//!   private goals, retries, private saved questions, private pause reasons,
//!   and unselected shares NEVER leave the learner's device.
//! - New and resumed links start fresh from their watermark (`linked_from` /
//!   `resume_from`); no historical backfill occurs on `Link`, `Resume`, or
//!   `ActivityPull`.
//! - Legacy full-row `guardian_activity_rows` are strictly filtered on read.

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub use crate::domain::guardian::{
    AssessmentDisclosureInput, AssessmentDisclosurePreview, AssessmentDisclosureRecord,
    GuardianActivityItemRecord, GuardianActivityPayload, GuardianOutboxRecord, GuardianShareRecord,
    LinkAccessNotice, OneTimeShareInput, OneTimeSharePreview, PauseNoticePreview,
    SanitizedActivityItem, ShareItemPayload, ShareRecipientSummary,
};
use crate::domain::guardian_approval::{ApprovalAnswer, ApprovalRequest, ApprovalUpdate};
use crate::domain::vc::{verify_credential_db, VerifiableCredential, VerificationPolicy};

/// Logical table names supported by the legacy `guardian_get_child_activity`
/// read adapter. Full-row mirroring is retired; reads return strictly
/// sanitized projections.
pub const GUARDIAN_SYNC_TABLES: &[&str] = &[
    "enrollments",
    "element_progress",
    "element_submissions",
    "plugin_irl_submissions",
    "classroom_members",
    "courses",
];

/// Forbidden keys that must never appear in any guardian-facing payload or
/// read projection (defense in depth on both sender and receiver).
const FORBIDDEN_PAYLOAD_KEYS: &[&str] = &[
    "answers_json",
    "submission_json",
    "draft_answers_json",
    "submitted_answers_json",
    "score_details_json",
    "score_details",
    "signed_attestation",
    "submission_cid",
    "grader_cid",
    "content_cid",
    "x25519_public_key",
    "pause_reason_private",
    "question_ids",
    "option_orders",
    "item_fingerprints",
    "seed",
];

/// Allowed item kinds accepted in [`GuardianActivityPayload`] and stored in
/// `guardian_activity_items`.
const ALLOWED_ACTIVITY_ITEM_KINDS: &[&str] = &[
    "enrollment",
    "course",
    "progress",
    "assessment_outcome",
    "submission_outcome",
    "classroom",
    "share_item",
    "learner_response",
    "pause_notice",
    "resume_notice",
    "help_request",
];

/// Allowed evidence levels accepted in `guardian_activity_items`.
const ALLOWED_EVIDENCE_LEVELS: &[&str] = &[
    "summary",
    "score_only",
    "feedback",
    "evidence",
    "shared_item",
    "notice",
    "help_request",
];

/// Result of rechecking a queued outbox item's recipient authorization before send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryAuthCheck {
    /// Recipient link is authorized; proceed to seal and send.
    Authorized,
    /// Authorization cannot currently be confirmed; hold the item without sending.
    HoldUncertain,
    /// Recipient link is revoked; discard the pending copy permanently.
    DiscardRevoked,
    /// Recipient link is paused (for routine activity) or notice superseded; discard.
    DiscardPaused,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GuardianRequest {
    Planner {
        link_id: String,
        sealed: Vec<u8>,
    },
    Safety(crate::domain::safety::Envelope),
    SanitizedProtocol,
    CheckAccess {
        link_id: String,
        sealed_challenge: Vec<u8>,
    },
    /// Parent → child: accept an invite and establish the link.
    #[serde(rename = "NamedGuardianOffer")]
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
    /// Child → guardian: sealed per-recipient [`GuardianActivityPayload`].
    #[serde(rename = "SanitizedPush")]
    ActivityPush {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Guardian → child: request a fresh per-recipient sealed payload.
    /// `sealed_marker` must open to `"pull:<link_id>"` under the link key.
    #[serde(rename = "SanitizedPull")]
    ActivityPull {
        link_id: String,
        #[serde(default)]
        sealed_marker: Vec<u8>,
    },
    /// Either side: revoke the link. `sealed_marker` must open to
    /// `"revoke:<link_id>"` under the link key (proves key possession).
    Revoke {
        link_id: String,
        sealed_marker: Vec<u8>,
    },
    /// Child → guardian: sealed [`ApprovalRequest`], asking the guardian to
    /// allow something (see `crate::guardian_approval`).
    ApprovalRequest {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Child → guardian: sealed [`ApprovalUpdate`]: a request settled other
    /// than by this guardian's answer (cancelled, answered or withdrawn by
    /// another guardian, expired).
    ApprovalUpdate {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Guardian → child: sealed [`ApprovalAnswer`]: Allow, Don't allow or
    /// Withdraw.
    ApprovalAnswer {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Child → guardian: explicit one-time selective share ([`ShareItemPayload`]).
    /// Routed solely to the selected recipient's link.
    ShareItem {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Child → guardian: pause/resume access notice ([`LinkAccessNotice`]).
    /// Never contains the learner's private pause reason.
    AccessNotice {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Either side, while linking is shown or on an active link: "this device
    /// is open". `sealed` opens to [`PresenceMarker`] under the link key. From
    /// a learner who has said yes, it also asks the adult's device to send its
    /// link request again now; that request is checked exactly as any other.
    Presence {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Either side of an active link: the sender's online status
    /// (`crate::presence`), sealed under the link key.
    OnlineStatus {
        link_id: String,
        sealed: Vec<u8>,
    },
    /// Guardian → learner: who sees the learner's online status and how
    /// their last seen shows, sealed under the link key.
    PresenceRules {
        link_id: String,
        sealed: Vec<u8>,
    },
}

/// What a [`GuardianRequest::Presence`] seals: purpose, link id, whether the
/// learner has said yes to this link's offer, and when it was sent (Unix
/// seconds).
pub type PresenceMarker = (String, String, bool, i64);

const PRESENCE_PURPOSE: &str = "guardian-presence";

/// How far a presence marker's send time may be from this device's clock.
const PRESENCE_MAX_SKEW_SECS: i64 = 600;

/// Build a sealed [`GuardianRequest::Presence`] for `link_id`.
pub fn presence_request(
    key: &[u8; 32],
    link_id: &str,
    answered: bool,
    sent_at: i64,
) -> Result<GuardianRequest, String> {
    let marker: PresenceMarker = (
        PRESENCE_PURPOSE.to_string(),
        link_id.to_string(),
        answered,
        sent_at,
    );
    Ok(GuardianRequest::Presence {
        link_id: link_id.to_string(),
        sealed: seal(key, &marker)?,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GuardianResponse {
    Safety {
        sealed: Vec<u8>,
        #[serde(skip)]
        notification: Option<Box<crate::notifications::Recorded>>,
    },
    SanitizedProtocol,
    AccessProof {
        sealed: Vec<u8>,
    },
    /// Link established; carries initial sealed child identity metadata (no historical backfill).
    Linked {
        sealed_snapshot: Vec<u8>,
        #[serde(skip)]
        notification: Option<Box<crate::notifications::Recorded>>,
    },
    /// Push or share applied; how many items were newly inserted or updated.
    Merged {
        rows: i64,
    },
    /// Pull result: a sealed per-recipient [`GuardianActivityPayload`].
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
    /// A presence marker was taken. `nudge` is set on the adult's side when
    /// the learner said yes and the link is still pending here.
    Present {
        #[serde(skip)]
        nudge: bool,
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

// ── timestamps & watermarks ─────────────────────────────────────────

/// Current UTC instant for link transitions.
pub fn now_utc_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Nanos, true)
}

/// Parse either an RFC3339 timestamp (`2026-12-06T10:00:00Z`) or a SQLite
/// `datetime('now')` timestamp (`2026-12-06 10:00:00`) as UTC.
pub fn parse_timestamp_utc(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(DateTime::from_naive_utc_and_offset(naive, Utc));
        }
    }
    None
}

fn resume_epoch(conn: &Connection, link_id: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT resume_from FROM guardian_links WHERE id = ?1 AND status = 'active'",
        [link_id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

/// Effective fresh-start watermark for a link: `max(linked_from, resume_from)`.
pub fn effective_watermark(
    conn: &Connection,
    link_id: &str,
) -> Result<Option<DateTime<Utc>>, String> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT linked_from, resume_from FROM guardian_links WHERE id = ?1",
            rusqlite::params![link_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((linked_from, resume_from)) = row else {
        return Ok(None);
    };
    [linked_from, resume_from]
        .into_iter()
        .flatten()
        .try_fold(None, |latest, value| {
            let instant = parse_timestamp_utc(&value).ok_or("invalid guardian link watermark")?;
            Ok(latest.max(Some(instant)))
        })
}

// ── link persistence & key lookup ───────────────────────────────────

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

/// Record a fresh invite and keep its code, so the learner can show it again
/// until an adult uses it. The code carries nothing the stored key does not.
pub fn record_invite(
    conn: &Connection,
    code: &str,
    shared_key: &[u8; 32],
    ttl_secs: i64,
) -> Result<(), String> {
    let code_hash = crate::crypto::guardian::code_hash(code);
    record_pending_invite(conn, &code_hash, shared_key, ttl_secs)?;
    conn.execute(
        "UPDATE guardian_pending_invites SET code = ?2 WHERE code_hash = ?1",
        rusqlite::params![code_hash, code.trim()],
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

fn decode_key_blob(blob: Option<Vec<u8>>) -> Result<Option<[u8; 32]>, String> {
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

/// Fetch a link's shared key for active data transfers.
/// Requires `status = 'active'` so pending, paused, and revoked links cannot
/// exchange routine learning activity or AI approval requests.
pub fn get_link_key(
    conn: &Connection,
    link_id: &str,
    side: &str,
) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_links \
             WHERE id = ?1 AND side = ?2 AND status = 'active'",
            rusqlite::params![link_id, side],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    decode_key_blob(blob)
}

/// Keep the control key available to authenticate revocation and its acknowledgement.
pub fn get_control_link_key(
    conn: &Connection,
    link_id: &str,
    side: &str,
) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_links \
             WHERE id = ?1 AND side = ?2",
            rusqlite::params![link_id, side],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    decode_key_blob(blob)
}

/// Fetch a link's shared key for established links (`active` or `paused`), used
/// for explicit one-time `ShareItem` and `AccessNotice` deliveries.
fn get_established_link_key(
    conn: &Connection,
    link_id: &str,
    side: &str,
) -> Result<Option<[u8; 32]>, String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_links \
             WHERE id = ?1 AND side = ?2 AND status IN ('active','paused')",
            rusqlite::params![link_id, side],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    decode_key_blob(blob)
}

// ── sanitized per-recipient payload build / apply ───────────────────

fn load_child_metadata(
    conn: &Connection,
) -> Result<(String, Option<String>, Option<String>), String> {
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
    Ok((child_did, display_name, birthdate))
}

/// Build an initial identity-only payload for `GuardianResponse::Linked`.
/// Never backfills historical learning records on link creation.
pub fn build_initial_link_payload(conn: &Connection) -> Result<GuardianActivityPayload, String> {
    let (child_did, display_name, birthdate) = load_child_metadata(conn)?;
    Ok(GuardianActivityPayload {
        items: crate::guardian_notebooks::outbound_cover(conn, &child_did)
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect(),
        resume_from: None,
        child_did,
        display_name,
        birthdate,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SharedScope {
    Outcome,
    Feedback,
    Evidence,
}
impl SharedScope {
    fn parse(scope: &str) -> Option<Self> {
        match scope {
            "outcome_only" => Some(Self::Outcome),
            "outcome_and_feedback" => Some(Self::Feedback),
            "outcome_and_evidence" => Some(Self::Evidence),
            _ => None,
        }
    }
    fn evidence_level(self) -> &'static str {
        match self {
            Self::Outcome => "score_only",
            Self::Feedback => "feedback",
            Self::Evidence => "evidence",
        }
    }
    fn shares_feedback(self) -> bool {
        matches!(self, Self::Feedback | Self::Evidence)
    }
}

/// Build a sanitized per-recipient activity payload for `link_id`.
///
/// Computed strictly on the sending (ward) device with explicit column
/// projections (zero `SELECT *`). Applies the link's fresh-start watermark
/// (`max(linked_from, resume_from)`), excludes in-progress retries, private
/// notes, private goals, saved questions, and raw answers, and requires locked
/// per-recipient disclosure for assessment/submission outcomes.
pub fn build_recipient_payload(
    conn: &Connection,
    link_id: &str,
) -> Result<GuardianActivityPayload, String> {
    let link: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT status, boundary_items FROM guardian_links WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let (status, boundary_json) = link.ok_or("guardian link not found")?;
    if status != "active" {
        return Err(format!("guardian link is not active (status: {status})"));
    }

    let (child_did, display_name, birthdate) = load_child_metadata(conn)?;
    let watermark = effective_watermark(conn, link_id)?.ok_or("missing guardian link watermark")?;
    let baseline: Option<std::collections::HashMap<String, String>> = boundary_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| e.to_string())?;
    let is_fresh = |key: &str, time: &str| {
        let Some(ts) = parse_timestamp_utc(time) else {
            return false;
        };
        let Some(existing) = &baseline else {
            // Historical links have only the truncated clock reading.
            return ts.timestamp() > watermark.timestamp();
        };
        if existing.get(key).is_some_and(|old| old == time) {
            return false;
        }
        ts > watermark
            || (ts.timestamp() == watermark.timestamp()
                && (ts.timestamp_subsec_nanos() == 0 || ts == watermark))
    };
    let mut items = Vec::new();
    let mut referenced_course_ids = std::collections::BTreeSet::new();

    // 1. Enrollments (explicit columns only).
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, course_id, enrolled_at, completed_at, status, updated_at \
                 FROM enrollments",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, course_id, enrolled_at, completed_at, status, updated_at) =
                row.map_err(|e| e.to_string())?;
            if !is_fresh(&format!("enrollment:{id}"), &updated_at) {
                continue;
            }
            referenced_course_ids.insert(course_id.clone());
            items.push(SanitizedActivityItem {
                idempotency_key: format!("enrollment:{id}"),
                item_kind: "enrollment".into(),
                source_entity_id: id.clone(),
                title: course_id.clone(),
                summary: status.clone(),
                evidence_level: "summary".into(),
                data: serde_json::json!({
                    "id": id,
                    "course_id": course_id,
                    "enrolled_at": enrolled_at,
                    "completed_at": completed_at,
                    "status": status,
                    "updated_at": updated_at,
                }),
                occurred_at: updated_at,
            });
        }
    }

    // 2. Courses referenced by eligible enrollments (explicit metadata columns only).
    for course_id in &referenced_course_ids {
        let row: Option<(String, String, String, String)> = conn
            .query_row(
                "SELECT id, title, kind, updated_at FROM courses WHERE id = ?1",
                rusqlite::params![course_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((id, title, kind, updated_at)) = row {
            items.push(SanitizedActivityItem {
                idempotency_key: format!("course:{id}"),
                item_kind: "course".into(),
                source_entity_id: id.clone(),
                title: title.clone(),
                summary: kind.clone(),
                evidence_level: "summary".into(),
                data: serde_json::json!({
                    "id": id,
                    "title": title,
                    "kind": kind,
                    "updated_at": updated_at,
                }),
                occurred_at: updated_at,
            });
        }
    }

    // 3. Completed element progress only (in-progress retries stay private).
    {
        let mut stmt = conn
            .prepare(
                "SELECT ep.id, ep.enrollment_id, ep.element_id, ep.status, ep.score, \
                        ep.time_spent, ep.completed_at, ep.updated_at, ce.title \
                 FROM element_progress ep \
                 JOIN course_elements ce ON ce.id = ep.element_id \
                 WHERE ep.status = 'completed' AND ce.element_type IN ('text','pdf','video','downloadable','interactive')",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (
                id,
                enrollment_id,
                element_id,
                status,
                score,
                time_spent,
                completed_at,
                updated_at,
                element_title,
            ) = row.map_err(|e| e.to_string())?;
            let occurred_at = completed_at.clone().unwrap_or_else(|| updated_at.clone());
            if !is_fresh(&format!("progress:{id}"), &occurred_at) {
                continue;
            }
            let title = element_title.unwrap_or_else(|| element_id.clone());
            let summary = match score {
                Some(s) => format!("Completed ({}%)", (s * 100.0).round() as i64),
                None => "Completed".into(),
            };
            items.push(SanitizedActivityItem {
                idempotency_key: format!("progress:{id}"),
                item_kind: "progress".into(),
                source_entity_id: id.clone(),
                title,
                summary,
                evidence_level: if score.is_some() {
                    "score_only".into()
                } else {
                    "summary".into()
                },
                data: serde_json::json!({
                    "id": id,
                    "enrollment_id": enrollment_id,
                    "element_id": element_id,
                    "status": status,
                    "score": score,
                    "time_spent": time_spent,
                    "completed_at": completed_at,
                    "updated_at": updated_at,
                }),
                occurred_at,
            });
        }
    }

    // 4. Disclosed element submissions (strictly no answers_json / score_details_json / attestations).
    {
        let mut stmt = conn
            .prepare(
                "SELECT es.id, es.element_id, es.enrollment_id, es.score, es.created_at, \
                        d.disclosure_scope, d.preview_summary, ce.title, d.share_breakdown, d.graded_items, d.full_credit_items \
                 FROM element_submissions es \
                 INNER JOIN guardian_assessment_disclosures d \
                     ON d.attempt_id = es.id AND d.link_id = ?1 \
                 LEFT JOIN course_elements ce ON ce.id = es.element_id \
                 WHERE d.is_practice = 0 AND d.disclosure_scope != 'none'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![link_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, bool>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (
                id,
                element_id,
                enrollment_id,
                score,
                created_at,
                disclosure_scope,
                preview_summary,
                element_title,
                share_breakdown,
                graded_items,
                full_credit_items,
            ) = row.map_err(|e| e.to_string())?;
            if !is_fresh(&format!("submission:{id}"), &created_at) {
                continue;
            }
            let Some(scope) = SharedScope::parse(&disclosure_scope) else {
                continue;
            };
            let evidence_level = scope.evidence_level();
            let mut data = serde_json::json!({
                "id": id,
                "element_id": element_id,
                "enrollment_id": enrollment_id,
                "score": score,
                "created_at": created_at,
                "disclosure_scope": disclosure_scope,
                "source_table": "element_submissions",
            });
            if scope == SharedScope::Evidence && share_breakdown {
                if let Some((total, full)) = graded_items.zip(full_credit_items) {
                    data["graded_items"] = total.into();
                    data["full_credit_items"] = full.into();
                }
            } else if scope.shares_feedback() && !preview_summary.is_empty() {
                data["feedback"] = serde_json::Value::String(preview_summary.clone());
            }
            let title = element_title.unwrap_or_else(|| element_id.clone());
            let summary = if share_breakdown || preview_summary.is_empty() {
                format!("Score: {}%", (score * 100.0).round() as i64)
            } else {
                preview_summary
            };
            items.push(SanitizedActivityItem {
                idempotency_key: format!("submission:{id}"),
                item_kind: "submission_outcome".into(),
                source_entity_id: id,
                title,
                summary,
                evidence_level: evidence_level.into(),
                data,
                occurred_at: created_at,
            });
        }
    }

    // 5. Disclosed plugin IRL submissions (strictly no submission_json).
    {
        let mut stmt = conn
            .prepare(
                "SELECT ps.id, ps.element_id, ps.enrollment_id, ps.course_id, ps.status, \
                        ps.score, ps.feedback, ps.created_at, ps.reviewed_at, \
                        d.disclosure_scope, d.preview_summary \
                 FROM plugin_irl_submissions ps \
                 INNER JOIN guardian_assessment_disclosures d \
                     ON d.attempt_id = ps.id AND d.link_id = ?1 \
                 WHERE ps.learner_did = ?2 AND ps.learner_did <> '' AND d.is_practice = 0 AND d.disclosure_scope != 'none'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![link_id, child_did], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<f64>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, String>(10)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (
                id,
                element_id,
                enrollment_id,
                course_id,
                status,
                score,
                feedback,
                created_at,
                reviewed_at,
                disclosure_scope,
                preview_summary,
            ) = row.map_err(|e| e.to_string())?;
            let occurred_at = reviewed_at.clone().unwrap_or_else(|| created_at.clone());
            if !is_fresh(&format!("irl_submission:{id}"), &occurred_at) {
                continue;
            }
            let Some(scope) = SharedScope::parse(&disclosure_scope) else {
                continue;
            };
            let evidence_level = scope.evidence_level();
            let allowed_feedback = if scope.shares_feedback() {
                feedback
            } else {
                None
            };
            let summary = allowed_feedback
                .clone()
                .filter(|s| !s.is_empty())
                .or(if preview_summary.is_empty() {
                    None
                } else {
                    Some(preview_summary)
                })
                .unwrap_or_else(|| status.clone());
            items.push(SanitizedActivityItem {
                idempotency_key: format!("irl_submission:{id}"),
                item_kind: "submission_outcome".into(),
                source_entity_id: id.clone(),
                title: element_id.clone().unwrap_or_else(|| id.clone()),
                summary,
                evidence_level: evidence_level.into(),
                data: serde_json::json!({
                    "id": id,
                    "element_id": element_id,
                    "enrollment_id": enrollment_id,
                    "course_id": course_id,
                    "status": status,
                    "score": score,
                    "feedback": allowed_feedback,
                    "created_at": created_at,
                    "reviewed_at": reviewed_at,
                    "disclosure_scope": disclosure_scope,
                    "source_table": "plugin_irl_submissions",
                }),
                occurred_at,
            });
        }
    }

    // 6. Disclosed graded assessment attempts (strictly no draft/submitted answers or item dumps).
    {
        let mut stmt = conn
            .prepare(
                "SELECT aa.id, aa.bank_id, aa.skill_id, aa.score, aa.passed, \
                        aa.credential_id, aa.graded_at, aa.assessed_bloom_level, \
                        d.disclosure_scope, d.preview_summary, d.share_breakdown, (SELECT name FROM skills WHERE id=aa.skill_id) \
                 FROM assessment_attempts aa \
                 INNER JOIN guardian_assessment_disclosures d \
                     ON d.attempt_id = aa.id AND d.link_id = ?1 \
                 WHERE d.is_practice = 0 AND d.disclosure_scope != 'none' \
                   AND aa.graded_at IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![link_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<f64>>(3)?,
                    r.get::<_, Option<bool>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, bool>(10)?,
                    r.get::<_, Option<String>>(11)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (
                id,
                bank_id,
                skill_id,
                score,
                passed,
                credential_id,
                graded_at,
                assessed_bloom_level,
                disclosure_scope,
                preview_summary,
                share_breakdown,
                skill_name,
            ) = row.map_err(|e| e.to_string())?;
            if !is_fresh(&format!("assessment:{id}"), &graded_at) {
                continue;
            }
            let Some(scope) = SharedScope::parse(&disclosure_scope) else {
                continue;
            };
            let evidence_level = scope.evidence_level();
            let mut data = serde_json::json!({
                "attempt_id": id,
                "bank_id": bank_id,
                "skill_id": skill_id,
                "score": score,
                "passed": passed,
                "graded_at": graded_at,
                "disclosure_scope": disclosure_scope,
            });
            if scope.shares_feedback() && !share_breakdown {
                data["assessed_bloom_level"] = serde_json::json!(assessed_bloom_level);
                if !preview_summary.is_empty() {
                    data["feedback"] = serde_json::Value::String(preview_summary.clone());
                }
            }
            if scope == SharedScope::Evidence && !share_breakdown {
                data["credential_id"] = serde_json::json!(credential_id);
            }
            let title = if share_breakdown && scope == SharedScope::Evidence {
                let (graded, full_credit): (i64,i64) = conn.query_row(
                    "SELECT COUNT(score),COUNT(CASE WHEN score=1 THEN 1 END) FROM attempt_items WHERE attempt_id=?1",
                    [&id], |r|Ok((r.get(0)?,r.get(1)?))
                ).map_err(|e|e.to_string())?;
                if graded > 0 {
                    data["graded_items"] = graded.into();
                    data["full_credit_items"] = full_credit.into();
                }
                skill_name.unwrap_or(skill_id)
            } else {
                skill_id
            };
            let summary = if !share_breakdown
                && !preview_summary.is_empty()
                && preview_summary != default_disclosure_example(&disclosure_scope, false)
            {
                preview_summary
            } else if let Some(s) = score {
                format!("Score: {}%", (s * 100.0).round() as i64)
            } else {
                "Assessment graded".into()
            };
            items.push(SanitizedActivityItem {
                idempotency_key: format!("assessment:{id}"),
                item_kind: "assessment_outcome".into(),
                source_entity_id: id,
                title,
                summary,
                evidence_level: evidence_level.into(),
                data,
                occurred_at: graded_at,
            });
        }
    }

    // 7. The ward's own classroom memberships, found by the ward's DID
    // (explicit columns only; never the DID or a key). Other members' rows
    // are theirs.
    {
        let mut stmt = conn
            .prepare(
                "SELECT m.classroom_id, m.role, m.display_name, m.joined_at, c.name \
                 FROM classroom_members m LEFT JOIN classrooms c ON c.id = m.classroom_id \
                 WHERE m.did = (SELECT value FROM app_settings WHERE key = 'identity.local_did')",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (classroom_id, role, display_name, joined_at, classroom_name) =
                row.map_err(|e| e.to_string())?;
            if !is_fresh(&format!("classroom:{classroom_id}"), &joined_at) {
                continue;
            }
            items.push(SanitizedActivityItem {
                idempotency_key: format!("classroom:{classroom_id}"),
                item_kind: "classroom".into(),
                source_entity_id: classroom_id.clone(),
                title: classroom_name.clone().unwrap_or_else(|| "Classroom".into()),
                summary: role.clone(),
                evidence_level: "summary".into(),
                data: serde_json::json!({
                    "classroom_id": classroom_id,
                    "role": role,
                    "display_name": display_name,
                    "classroom_name": classroom_name,
                    "joined_at": joined_at,
                }),
                occurred_at: joined_at,
            });
        }
    }

    items.extend(
        crate::guardian_notebooks::outbound_cover(conn, &child_did).map_err(|e| e.to_string())?,
    );
    Ok(GuardianActivityPayload {
        resume_from: resume_epoch(conn, link_id)?,
        child_did,
        display_name,
        birthdate,
        items,
    })
}

// Capture only events whose timestamps could otherwise cross the boundary. SQLite producers
// often stamp an entire second identically. Presence in this transaction breaks that tie.
fn capture_boundary(conn: &Connection, link_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE guardian_links SET boundary_items = '{}' WHERE id = ?1",
        [link_id],
    )
    .map_err(|e| e.to_string())?;
    let baseline: std::collections::BTreeMap<_, _> = build_recipient_payload(conn, link_id)?
        .items
        .into_iter()
        .filter(|item| item.item_kind != "course")
        .map(|item| (item.idempotency_key, item.occurred_at))
        .collect();
    conn.execute(
        "UPDATE guardian_links SET boundary_items = ?2 WHERE id = ?1",
        rusqlite::params![
            link_id,
            serde_json::to_string(&baseline).map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn pick_keys(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for key in keys {
        if let Some(val) = obj.get(*key) {
            out.insert((*key).to_string(), val.clone());
        }
    }
    serde_json::Value::Object(out)
}

/// Strictly filter a legacy full-row JSON blob from `guardian_activity_rows` on read
/// so out-of-scope data from earlier versions cannot enter current summaries,
/// previews, or derived suggestions.
pub fn sanitize_legacy_activity_row(
    table: &str,
    raw: &serde_json::Value,
) -> Option<serde_json::Value> {
    // Full-row mirrors carry neither an attempt audience nor the type of a completed element.
    match table {
        "element_submissions" | "plugin_irl_submissions" | "element_progress" => None,
        _ => select_activity_fields(table, raw),
    }
}

fn select_activity_fields(table: &str, raw: &serde_json::Value) -> Option<serde_json::Value> {
    let obj = raw.as_object()?;
    match table {
        "enrollments" => Some(pick_keys(
            obj,
            &[
                "id",
                "course_id",
                "enrolled_at",
                "completed_at",
                "status",
                "updated_at",
            ],
        )),
        "courses" => Some(pick_keys(obj, &["id", "title", "kind", "updated_at"])),
        "element_progress" => {
            if obj.get("status").and_then(|v| v.as_str()) != Some("completed") {
                return None;
            }
            Some(pick_keys(
                obj,
                &[
                    "id",
                    "enrollment_id",
                    "element_id",
                    "status",
                    "score",
                    "time_spent",
                    "completed_at",
                    "updated_at",
                ],
            ))
        }
        "element_submissions" => Some(pick_keys(
            obj,
            &["id", "element_id", "enrollment_id", "score", "created_at"],
        )),
        "plugin_irl_submissions" => Some(pick_keys(
            obj,
            &[
                "id",
                "element_id",
                "enrollment_id",
                "course_id",
                "status",
                "score",
                "feedback",
                "created_at",
                "reviewed_at",
            ],
        )),
        "classroom_members" => Some(pick_keys(
            obj,
            &[
                "classroom_id",
                "classroom_name",
                "role",
                "display_name",
                "joined_at",
            ],
        )),
        _ => None,
    }
}

/// Read sanitized child activity for one logical table name, merging new
/// `guardian_activity_items` with strictly read-filtered legacy
/// `guardian_activity_rows` (deduplicated by entity id).
pub fn read_sanitized_child_activity(
    conn: &Connection,
    link_id: &str,
    table: &str,
) -> Result<Vec<serde_json::Value>, String> {
    if !GUARDIAN_SYNC_TABLES.contains(&table) {
        return Err(format!("'{table}' is not a guardian-synced table"));
    }

    let mut seen_ids = std::collections::HashSet::new();
    let mut results = Vec::new();

    // 1. Read sanitized items from `guardian_activity_items`.
    let item_kind = match table {
        "enrollments" => "enrollment",
        "courses" => "course",
        "element_progress" => "progress",
        "element_submissions" | "plugin_irl_submissions" => "submission_outcome",
        "classroom_members" => "classroom",
        _ => return Ok(Vec::new()),
    };
    let mut stmt = conn
        .prepare(
            "SELECT source_entity_id, payload_json FROM guardian_activity_items \
             WHERE link_id = ?1 AND item_kind = ?2 ORDER BY occurred_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let item_rows = stmt
        .query_map(rusqlite::params![link_id, item_kind], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for row in item_rows {
        let (entity_id, payload_json) = row.map_err(|e| e.to_string())?;
        let Ok(raw) = serde_json::from_str::<serde_json::Value>(&payload_json) else {
            continue;
        };
        if matches!(table, "element_submissions" | "plugin_irl_submissions") {
            let source_table = raw
                .get("source_table")
                .and_then(|v| v.as_str())
                .unwrap_or("element_submissions");
            if source_table != table {
                continue;
            }
        }
        if let Some(clean) = select_activity_fields(table, &raw) {
            seen_ids.insert(entity_id);
            results.push(clean);
        }
    }

    // 2. Read and strictly filter any legacy rows stored in `guardian_activity_rows`.
    let mut legacy_stmt = conn
        .prepare(
            "SELECT entity_id, payload_json FROM guardian_activity_rows \
             WHERE link_id = ?1 AND table_name = ?2 ORDER BY updated_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let legacy_rows = legacy_stmt
        .query_map(rusqlite::params![link_id, table], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for row in legacy_rows {
        let (entity_id, payload_json) = row.map_err(|e| e.to_string())?;
        if seen_ids.contains(&entity_id) {
            continue;
        }
        let Ok(raw) = serde_json::from_str::<serde_json::Value>(&payload_json) else {
            continue;
        };
        if let Some(clean) = sanitize_legacy_activity_row(table, &raw) {
            seen_ids.insert(entity_id);
            results.push(clean);
        }
    }

    Ok(results)
}

// ── per-attempt assessment disclosure locking ───────────────────────

const VALID_DISCLOSURE_SCOPES: &[&str] = &[
    "none",
    "outcome_only",
    "outcome_and_feedback",
    "outcome_and_evidence",
];

fn default_disclosure_example(scope: &str, is_practice: bool) -> String {
    if is_practice || scope == "none" {
        return "Stays in your notebook. It will not be sent to this linked adult.".into();
    }
    match scope {
        "outcome_and_feedback" => {
            "Score, pass/fail outcome, and summary feedback (individual answers stay on your device)."
                .into()
        }
        "outcome_and_evidence" => {
            "Score, pass/fail outcome, feedback, and credential evidence reference (individual answers stay on your device)."
                .into()
        }
        _ => "Score and pass/fail outcome only (individual answers stay on your device).".into(),
    }
}

/// Preview what each named linked adult will see before the learner answers
/// the first question of `attempt_id`.
pub(crate) fn audience_closed(conn: &Connection, attempt_id: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM guardian_attempt_audiences WHERE attempt_id = ?1)
             OR EXISTS(SELECT 1 FROM guardian_assessment_disclosures WHERE attempt_id = ?1)
             OR EXISTS(SELECT 1 FROM assessment_attempts WHERE id = ?1 AND
                (draft_answers_json IS NOT NULL AND draft_answers_json != '[]'
                 OR submitted_answers_json IS NOT NULL OR graded_at IS NOT NULL
                 OR score IS NOT NULL OR ended_at IS NOT NULL))
             OR EXISTS(SELECT 1 FROM attempt_items WHERE attempt_id = ?1 AND submission_json IS NOT NULL)
             OR EXISTS(SELECT 1 FROM element_submissions WHERE id = ?1)
             OR EXISTS(SELECT 1 FROM plugin_irl_submissions WHERE id = ?1)",
        [attempt_id], |row| row.get(0),
    ).map_err(|e| e.to_string())
}

// Retries use the host's attempt ordinal. A stale client cannot opt a retry
// into routine updates by treating it as a first attempt.
pub(crate) fn private_assessment_retry(
    conn: &Connection,
    attempt_id: &str,
) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM assessment_attempts
          WHERE id = ?1 AND attempt_ordinal > 1)",
        [attempt_id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub fn preview_assessment_disclosure(
    conn: &Connection,
    attempt_id: &str,
    is_practice: bool,
) -> Result<Vec<AssessmentDisclosurePreview>, String> {
    if attempt_id.trim().is_empty() {
        return Err("attempt_id is required".into());
    }
    let is_practice = is_practice || private_assessment_retry(conn, attempt_id)?;
    let locked = audience_closed(conn, attempt_id)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, COALESCE(peer_display_name, peer_did), status \
             FROM guardian_links \
             WHERE side = 'ward' AND status != 'revoked' \
             ORDER BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let links: Vec<(String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut previews = Vec::with_capacity(links.len());
    for (link_id, recipient_name, link_status) in links {
        let existing: Option<(String, bool, String, bool)> = conn
            .query_row(
                "SELECT disclosure_scope, is_practice, preview_summary,share_breakdown \
                 FROM guardian_assessment_disclosures \
                 WHERE attempt_id = ?1 AND link_id = ?2",
                rusqlite::params![attempt_id, link_id],
                |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        if let Some((scope, locked_practice, summary, share_breakdown)) = existing {
            let will_share =
                !locked_practice && SharedScope::parse(&scope).is_some() && link_status == "active";
            let example_summary = if summary.trim().is_empty() {
                default_disclosure_example(&scope, locked_practice)
            } else {
                summary
            };
            previews.push(AssessmentDisclosurePreview {
                share_breakdown,
                link_id,
                recipient_name,
                link_status,
                disclosure_scope: scope,
                will_share,
                example_summary,
                locked: true,
            });
        } else {
            let scope = if locked || is_practice || link_status != "active" {
                "none".to_string()
            } else {
                "outcome_only".to_string()
            };
            let will_share = !is_practice && scope != "none" && link_status == "active";
            let example_summary = default_disclosure_example(&scope, is_practice);
            previews.push(AssessmentDisclosurePreview {
                share_breakdown: false,
                link_id,
                recipient_name,
                link_status,
                disclosure_scope: scope,
                will_share,
                example_summary,
                locked,
            });
        }
    }
    Ok(previews)
}

/// Lock per-recipient disclosure terms for `attempt_id` before the first answer.
///
/// Once locked, subsequent calls for the same `attempt_id` are rejected so later
/// setting changes affect future attempts only. Personal practice attempts
/// (`is_practice = true`) are always locked to `none`.
pub fn lock_assessment_disclosure(
    conn: &Connection,
    attempt_id: &str,
    is_practice: bool,
    entries: &[AssessmentDisclosureInput],
) -> Result<Vec<AssessmentDisclosureRecord>, String> {
    if attempt_id.trim().is_empty() {
        return Err("attempt_id is required".into());
    }
    let locked_at = now_utc_rfc3339();
    crate::db::with_transaction(conn, || {
        let is_practice = is_practice || private_assessment_retry(conn, attempt_id)?;
        if audience_closed(conn, attempt_id)? {
            return Err(format!(
                "disclosure for attempt '{attempt_id}' is already locked"
            ));
        }
        conn.execute(
            "INSERT INTO guardian_attempt_audiences VALUES (?1)",
            [attempt_id],
        )
        .map_err(|e| e.to_string())?;
        let mut records = Vec::with_capacity(entries.len());
        let mut seen_links = std::collections::HashSet::new();
        for entry in entries {
            if !seen_links.insert(entry.link_id.clone()) {
                return Err(format!(
                    "duplicate link_id '{}' in disclosure",
                    entry.link_id
                ));
            }
            if !VALID_DISCLOSURE_SCOPES.contains(&entry.disclosure_scope.as_str()) {
                return Err(format!(
                    "invalid disclosure_scope '{}'",
                    entry.disclosure_scope
                ));
            }
            let status: String = conn
                .query_row(
                    "SELECT status FROM guardian_links WHERE id = ?1 AND side = 'ward'",
                    [&entry.link_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("ward guardian link '{}' not found", entry.link_id))?;
            if !is_practice && entry.disclosure_scope != "none" && status != "active" {
                return Err(
                    "guardian access changed; preview the assessment audience again".into(),
                );
            }
            let effective_scope = if is_practice {
                "none".to_string()
            } else {
                entry.disclosure_scope.clone()
            };
            let preview_summary = if is_practice {
                default_disclosure_example("none", true)
            } else if entry.preview_summary.trim().is_empty() {
                default_disclosure_example(&effective_scope, false)
            } else {
                entry.preview_summary.clone()
            };
            let id = crate::crypto::hash::entity_id(&["disclosure", attempt_id, &entry.link_id]);
            conn.execute(
                "INSERT INTO guardian_assessment_disclosures \
                 (id, attempt_id, link_id, disclosure_scope, is_practice, preview_summary, locked_at,share_breakdown) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    id,
                    attempt_id,
                    entry.link_id,
                    effective_scope,
                    i64::from(is_practice),
                    preview_summary,
                    locked_at, entry.share_breakdown && effective_scope == "outcome_and_evidence"
                ],
            )
            .map_err(|e| e.to_string())?;
            records.push(AssessmentDisclosureRecord {
                id,
                attempt_id: attempt_id.to_string(),
                link_id: entry.link_id.clone(),
                disclosure_scope: effective_scope,
                is_practice,
                preview_summary,
                locked_at: locked_at.clone(),
            });
        }
        Ok(records)
    })
}

// ── per-recipient pause, resume, and outbound delivery queue ────────

const PAUSE_NOTICE_TEXT: &str =
    "Updates are paused. Earlier shared items stay on your device; new work will not be sent until sharing resumes.";
const RESUME_NOTICE_TEXT: &str =
    "Updates have resumed. New work from this point forward will be shared.";

/// Preview what the adult will see and what pending deliveries will be discarded
/// before the learner confirms pausing `link_id`.
pub fn preview_pause_notice(
    conn: &Connection,
    link_id: &str,
) -> Result<PauseNoticePreview, String> {
    let (recipient_name, status): (String, String) = conn
        .query_row(
            "SELECT COALESCE(peer_display_name, peer_did), status \
             FROM guardian_links WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "ward guardian link not found".to_string())?;
    if status == "revoked" {
        return Err("cannot pause a revoked link".into());
    }
    let already_delivered_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM guardian_outbox WHERE link_id = ?1 AND status = 'delivered'",
            rusqlite::params![link_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let pending_discard_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM guardian_outbox \
             WHERE link_id = ?1 AND item_kind = 'activity_item' AND status IN ('queued','held')",
            rusqlite::params![link_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(PauseNoticePreview {
        link_id: link_id.to_string(),
        recipient_name,
        notice_text: PAUSE_NOTICE_TEXT.to_string(),
        effective_at: now_utc_rfc3339(),
        already_delivered_count,
        pending_discard_count,
        reason_stays_private: true,
    })
}

pub fn pause_link(
    conn: &Connection,
    link_id: &str,
    private_reason: Option<&str>,
) -> Result<(), String> {
    pause_link_at(conn, link_id, private_reason, &now_utc_rfc3339())
}

/// Pause ongoing updates for one recipient (`link_id`).
///
/// The learner's optional `private_reason` is stored strictly locally and NEVER
/// placed into the outbound `LinkAccessNotice`. Pending routine `activity_item`
/// entries for this recipient are discarded without affecting other adults.
pub fn pause_link_at(
    conn: &Connection,
    link_id: &str,
    private_reason: Option<&str>,
    effective_at: &str,
) -> Result<(), String> {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM guardian_links WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match status.as_deref() {
        Some("active") | Some("paused") => {}
        Some("revoked") => return Err("cannot pause a revoked link".into()),
        Some(other) => return Err(format!("cannot pause link in status '{other}'")),
        None => return Err("ward guardian link not found".into()),
    }

    let cleaned_reason = private_reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    crate::db::with_transaction(conn, || {
        conn.execute(
            "UPDATE guardian_links \
             SET status = 'paused', paused_at = ?2, pause_reason_private = ?3, \
                 updated_at = ?2 \
             WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id, effective_at, cleaned_reason],
        )
        .map_err(|e| e.to_string())?;

        // Discard pending routine updates for THIS recipient only.
        conn.execute(
            "UPDATE guardian_outbox \
             SET status = 'discarded', auth_state = 'paused', updated_at = ?2 \
             WHERE link_id = ?1 AND item_kind = 'activity_item' AND status IN ('queued','held')",
            rusqlite::params![link_id, effective_at],
        )
        .map_err(|e| e.to_string())?;

        // Enqueue a neutral pause notice (strictly zero private reason).
        let idempotency_key = format!("pause:{link_id}:{effective_at}");
        let notice = LinkAccessNotice {
            idempotency_key: idempotency_key.clone(),
            action: "paused".into(),
            effective_at: effective_at.to_string(),
            notice_text: PAUSE_NOTICE_TEXT.into(),
        };
        let payload_json = serde_json::to_string(&notice).map_err(|e| e.to_string())?;
        enqueue_outbox_item(
            conn,
            link_id,
            &idempotency_key,
            "pause_notice",
            Some(link_id),
            &payload_json,
        )?;
        Ok(())
    })
}

pub fn resume_link(conn: &Connection, link_id: &str) -> Result<(), String> {
    resume_link_at(conn, link_id, &now_utc_rfc3339())
}

/// Resume updates for one paused recipient (`link_id`).
///
/// Sets `resume_from = effective_at` so future work starts fresh without
/// backfilling anything from the paused interval.
pub fn resume_link_at(conn: &Connection, link_id: &str, effective_at: &str) -> Result<(), String> {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM guardian_links WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match status.as_deref() {
        Some("paused") => {}
        Some("active") => return Ok(()),
        Some("revoked") => return Err("cannot resume a revoked link".into()),
        Some(other) => return Err(format!("cannot resume link in status '{other}'")),
        None => return Err("ward guardian link not found".into()),
    }

    crate::db::with_transaction(conn, || {
        conn.execute(
            "UPDATE guardian_links \
             SET status = 'active', paused_at = NULL, resume_from = ?2, \
                 pause_reason_private = NULL, updated_at = ?2 \
             WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id, effective_at],
        )
        .map_err(|e| e.to_string())?;

        capture_boundary(conn, link_id)?;

        // Discard any unsent pause notice that has now been superseded.
        conn.execute(
            "UPDATE guardian_outbox \
             SET status = 'discarded', auth_state = 'paused', updated_at = ?2 \
             WHERE link_id = ?1 AND item_kind = 'pause_notice' AND status IN ('queued','held')",
            rusqlite::params![link_id, effective_at],
        )
        .map_err(|e| e.to_string())?;

        let idempotency_key = format!("resume:{link_id}:{effective_at}");
        let notice = LinkAccessNotice {
            idempotency_key: idempotency_key.clone(),
            action: "resumed".into(),
            effective_at: effective_at.to_string(),
            notice_text: RESUME_NOTICE_TEXT.into(),
        };
        let payload_json = serde_json::to_string(&notice).map_err(|e| e.to_string())?;
        enqueue_outbox_item(
            conn,
            link_id,
            &idempotency_key,
            "resume_notice",
            Some(link_id),
            &payload_json,
        )?;
        Ok(())
    })
}

pub fn enqueue_outbox_item(
    conn: &Connection,
    link_id: &str,
    idempotency_key: &str,
    item_kind: &str,
    source_entity_id: Option<&str>,
    payload_json: &str,
) -> Result<String, String> {
    let id = crate::crypto::hash::entity_id(&["outbox", link_id, idempotency_key]);
    conn.execute(
        "INSERT OR IGNORE INTO guardian_outbox \
         (id, link_id, idempotency_key, item_kind, source_entity_id, payload_json, status, auth_state) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', 'authorized')",
        rusqlite::params![
            id,
            link_id,
            idempotency_key,
            item_kind,
            source_entity_id,
            payload_json
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Compute sanitized activity for one active ward link and enqueue each item
/// idempotently into `guardian_outbox`. Returns newly queued count.
pub fn enqueue_recipient_activity(conn: &Connection, link_id: &str) -> Result<usize, String> {
    let payload = build_recipient_payload(conn, link_id)?;
    let mut queued = 0usize;
    for item in &payload.items {
        let payload_json = serde_json::to_string(item).map_err(|e| e.to_string())?;
        let id = crate::crypto::hash::entity_id(&["outbox", link_id, &item.idempotency_key]);
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO guardian_outbox \
                 (id, link_id, idempotency_key, item_kind, source_entity_id, payload_json, status, auth_state) \
                 VALUES (?1, ?2, ?3, 'activity_item', ?4, ?5, 'queued', 'authorized')",
                rusqlite::params![
                    id,
                    link_id,
                    item.idempotency_key,
                    item.source_entity_id,
                    payload_json
                ],
            )
            .map_err(|e| e.to_string())?;
        queued += changed;
    }
    Ok(queued)
}

/// Mark queued outbox rows for `link_id` as `uncertain` so they are held without
/// sending until authorization is confirmed.
pub fn mark_outbox_auth_uncertain(conn: &Connection, link_id: &str) -> Result<usize, String> {
    conn.execute(
        "UPDATE guardian_outbox \
         SET status = 'held', auth_state = 'uncertain', updated_at = datetime('now') \
         WHERE link_id = ?1 AND status IN ('queued','held')",
        rusqlite::params![link_id],
    )
    .map_err(|e| e.to_string())
}

/// Confirm authorization for held outbox rows on `link_id`, returning them to
/// `queued` if the link is still authorized.
pub fn confirm_outbox_auth_authorized(conn: &Connection, link_id: &str) -> Result<usize, String> {
    conn.execute(
        "UPDATE guardian_outbox \
         SET status = 'queued', auth_state = 'authorized', updated_at = datetime('now') \
         WHERE link_id = ?1 AND status = 'held' AND auth_state = 'uncertain'",
        rusqlite::params![link_id],
    )
    .map_err(|e| e.to_string())
}

/// Discard pending outbox entries for `link_id`. When `only_routine_activity` is
/// true, only `activity_item` rows are discarded (preserving pause notices / shares).
pub fn discard_outbox_for_link(
    conn: &Connection,
    link_id: &str,
    auth_state: &str,
    only_routine_activity: bool,
) -> Result<usize, String> {
    let sql = if only_routine_activity {
        "UPDATE guardian_outbox \
         SET status = 'discarded', auth_state = ?2, updated_at = datetime('now') \
         WHERE link_id = ?1 AND item_kind = 'activity_item' AND status IN ('queued','held')"
    } else {
        "UPDATE guardian_outbox \
         SET status = 'discarded', auth_state = ?2, updated_at = datetime('now') \
         WHERE link_id = ?1 AND status IN ('queued','held')"
    };
    let count = conn
        .execute(sql, rusqlite::params![link_id, auth_state])
        .map_err(|e| e.to_string())?;
    if !only_routine_activity && auth_state == "revoked" {
        conn.execute(
            "UPDATE guardian_shares SET delivery_status = 'discarded' \
             WHERE link_id = ?1 AND delivery_status = 'waiting_for_connection'",
            rusqlite::params![link_id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(count)
}

/// Recheck whether an outbox row is currently authorized to leave the device.
pub fn evaluate_outbox_delivery_auth(
    conn: &Connection,
    outbox_id: &str,
) -> Result<DeliveryAuthCheck, String> {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT link_id, item_kind, auth_state FROM guardian_outbox WHERE id = ?1",
            rusqlite::params![outbox_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((link_id, item_kind, auth_state)) = row else {
        return Err("outbox item not found".into());
    };

    let link_status: Option<String> = conn
        .query_row(
            "SELECT status FROM guardian_links WHERE id = ?1 AND side = 'ward'",
            rusqlite::params![link_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let Some(link_status) = link_status else {
        return Ok(DeliveryAuthCheck::DiscardRevoked);
    };
    if link_status == "revoked" {
        return Ok(DeliveryAuthCheck::DiscardRevoked);
    }
    if auth_state == "uncertain" || link_status == "pending" {
        return Ok(DeliveryAuthCheck::HoldUncertain);
    }
    match (link_status.as_str(), item_kind.as_str()) {
        ("paused", "activity_item") | ("paused", "resume_notice") => {
            Ok(DeliveryAuthCheck::DiscardPaused)
        }
        ("paused", "pause_notice") | ("paused", "share_item") => Ok(DeliveryAuthCheck::Authorized),
        ("active", "pause_notice") => Ok(DeliveryAuthCheck::DiscardPaused),
        ("active", _) => Ok(DeliveryAuthCheck::Authorized),
        _ => Ok(DeliveryAuthCheck::HoldUncertain),
    }
}

pub struct RecipientAccessCheck {
    link_id: String,
    nonce: String,
}

impl RecipientAccessCheck {
    pub fn begin(conn: &Connection, link_id: &str) -> Result<(Self, GuardianRequest), String> {
        mark_outbox_auth_uncertain(conn, link_id)?;
        let key =
            get_established_link_key(conn, link_id, "ward")?.ok_or("unknown guardian link")?;
        let nonce = uuid::Uuid::new_v4().to_string();
        let request = GuardianRequest::CheckAccess {
            link_id: link_id.to_owned(),
            sealed_challenge: seal(&key, &("check-access", link_id, &nonce))?,
        };
        Ok((
            Self {
                link_id: link_id.to_owned(),
                nonce,
            },
            request,
        ))
    }

    pub fn confirm(self, conn: &Connection, response: GuardianResponse) -> Result<bool, String> {
        let GuardianResponse::AccessProof { sealed } = response else {
            return Err("recipient access unconfirmed".into());
        };
        let key =
            get_control_link_key(conn, &self.link_id, "ward")?.ok_or("unknown guardian link")?;
        let (purpose, link_id, nonce, status): (String, String, String, String) =
            open(&key, &sealed)?;
        if purpose != "access" || link_id != self.link_id || nonce != self.nonce {
            return Err("invalid guardian access proof".into());
        }
        match status.as_str() {
            "active" => Ok(true),
            "paused" => Ok(false),
            "revoked" => {
                apply_revocation(conn, &link_id)?;
                Err("guardian link revoked".into())
            }
            _ => Err("recipient access unconfirmed".into()),
        }
    }
}

/// Release only this queued copy under the peer's fresh proof. A paused adult can
/// still receive a notice or an explicit share before ongoing updates resume.
pub fn prepare_confirmed_delivery(
    conn: &Connection,
    outbox_id: &str,
    remote_active: bool,
) -> Result<Option<(String, GuardianRequest)>, String> {
    let eligible = conn.execute(
        "UPDATE guardian_outbox SET auth_state = 'authorized', status = 'queued'
         WHERE id = ?1 AND status IN ('held','queued') AND (?2 OR item_kind IN ('share_item','pause_notice','resume_notice'))",
        rusqlite::params![outbox_id, remote_active],
    ).map_err(|e| e.to_string())?;
    if eligible == 0 {
        return Ok(None);
    }
    prepare_outbox_request(conn, outbox_id)
}

/// Recheck authorization for `outbox_id` and, if still authorized, seal and
/// return `(link_id, GuardianRequest)`. Holds uncertain items and discards
/// revoked/paused items automatically.
pub fn prepare_outbox_request(
    conn: &Connection,
    outbox_id: &str,
) -> Result<Option<(String, GuardianRequest)>, String> {
    let (link_id, item_kind, payload_json, status): (String, String, String, String) = conn
        .query_row(
            "SELECT link_id, item_kind, payload_json, status FROM guardian_outbox WHERE id = ?1",
            rusqlite::params![outbox_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|e| e.to_string())?;
    if status == "delivered" || status == "discarded" {
        return Ok(None);
    }

    let decision = evaluate_outbox_delivery_auth(conn, outbox_id)?;
    match decision {
        DeliveryAuthCheck::HoldUncertain => {
            conn.execute(
                "UPDATE guardian_outbox \
                 SET status = 'held', auth_state = 'uncertain', updated_at = datetime('now') \
                 WHERE id = ?1",
                rusqlite::params![outbox_id],
            )
            .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        DeliveryAuthCheck::DiscardRevoked => {
            conn.execute(
                "UPDATE guardian_outbox \
                 SET status = 'discarded', auth_state = 'revoked', updated_at = datetime('now') \
                 WHERE id = ?1",
                rusqlite::params![outbox_id],
            )
            .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        DeliveryAuthCheck::DiscardPaused => {
            conn.execute(
                "UPDATE guardian_outbox \
                 SET status = 'discarded', auth_state = 'paused', updated_at = datetime('now') \
                 WHERE id = ?1",
                rusqlite::params![outbox_id],
            )
            .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        DeliveryAuthCheck::Authorized => {}
    }

    let key = match item_kind.as_str() {
        "pause_notice" | "resume_notice" | "share_item" => {
            get_established_link_key(conn, &link_id, "ward")?
        }
        _ => get_link_key(conn, &link_id, "ward")?,
    };
    let Some(key) = key else {
        conn.execute(
            "UPDATE guardian_outbox \
             SET status = 'discarded', auth_state = 'revoked', updated_at = datetime('now') \
             WHERE id = ?1",
            rusqlite::params![outbox_id],
        )
        .map_err(|e| e.to_string())?;
        return Ok(None);
    };

    let request = match item_kind.as_str() {
        "activity_item" => {
            let item: SanitizedActivityItem = serde_json::from_str(&payload_json)
                .map_err(|e| format!("parse outbox item: {e}"))?;
            let (child_did, display_name, birthdate) = load_child_metadata(conn)?;
            let payload = GuardianActivityPayload {
                resume_from: resume_epoch(conn, &link_id)?,
                child_did,
                display_name,
                birthdate,
                items: vec![item],
            };
            GuardianRequest::ActivityPush {
                link_id: link_id.clone(),
                sealed: seal(&key, &payload)?,
            }
        }
        "share_item" => {
            let share: ShareItemPayload = serde_json::from_str(&payload_json)
                .map_err(|e| format!("parse outbox share: {e}"))?;
            GuardianRequest::ShareItem {
                link_id: link_id.clone(),
                sealed: seal(&key, &share)?,
            }
        }
        "pause_notice" | "resume_notice" => {
            let notice: LinkAccessNotice = serde_json::from_str(&payload_json)
                .map_err(|e| format!("parse outbox notice: {e}"))?;
            GuardianRequest::AccessNotice {
                link_id: link_id.clone(),
                sealed: seal(&key, &notice)?,
            }
        }
        other => return Err(format!("unsupported outbox item_kind '{other}'")),
    };

    conn.execute(
        "UPDATE guardian_outbox \
         SET attempts = attempts + 1, updated_at = datetime('now') WHERE id = ?1",
        rusqlite::params![outbox_id],
    )
    .map_err(|e| e.to_string())?;

    Ok(Some((link_id, request)))
}

/// Record the peer's response to an outbox delivery attempt.
pub fn record_outbox_delivery_result(
    conn: &Connection,
    outbox_id: &str,
    response: &GuardianResponse,
) -> Result<(), String> {
    let (link_id, item_kind, source_entity_id): (String, String, Option<String>) = conn
        .query_row(
            "SELECT link_id, item_kind, source_entity_id FROM guardian_outbox WHERE id = ?1",
            rusqlite::params![outbox_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;

    match response {
        GuardianResponse::Merged { .. } | GuardianResponse::Acknowledged { .. } => {
            let changed = conn
                .execute(
                    "UPDATE guardian_outbox \
                 SET status = 'delivered', last_error = NULL, \
                     delivered_at = datetime('now'), updated_at = datetime('now') \
                 WHERE id = ?1 AND status IN ('held','queued')",
                    rusqlite::params![outbox_id],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Ok(());
            }
            if item_kind == "share_item" {
                if let Some(share_id) = source_entity_id {
                    conn.execute(
                        "UPDATE guardian_shares \
                         SET delivery_status = 'delivered', delivered_at = datetime('now') \
                         WHERE id = ?1 AND delivery_status = 'waiting_for_connection'",
                        rusqlite::params![share_id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            conn.execute(
                "UPDATE guardian_links SET last_sync_at = datetime('now') WHERE id = ?1",
                rusqlite::params![link_id],
            )
            .map_err(|e| e.to_string())?;
        }
        GuardianResponse::Unauthorized => {
            // A pause can also refuse data. Hold the whole link until the status probe succeeds.
            mark_outbox_auth_uncertain(conn, &link_id)?;
        }
        GuardianResponse::Error(err) => {
            record_outbox_transport_error(conn, outbox_id, err)?;
        }
        other => {
            record_outbox_transport_error(
                conn,
                outbox_id,
                &format!("unexpected response: {other:?}"),
            )?;
        }
    }
    Ok(())
}

/// Record a retryable transport error while keeping the item queued for reconnection.
pub fn record_outbox_transport_error(
    conn: &Connection,
    outbox_id: &str,
    error: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE guardian_outbox \
         SET status = 'queued', last_error = ?2, updated_at = datetime('now') \
         WHERE id = ?1 AND status NOT IN ('delivered','discarded')",
        rusqlite::params![outbox_id, error],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Return queued/held outbox row IDs for `link_id` in FIFO order.
pub fn pending_outbox_ids_for_link(
    conn: &Connection,
    link_id: &str,
) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id FROM guardian_outbox \
             WHERE link_id = ?1 AND status IN ('queued','held') \
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map(rusqlite::params![link_id], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<String>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

/// List ward-side outbox records (optionally filtered to one `link_id`).
pub fn list_outbox(
    conn: &Connection,
    link_id: Option<&str>,
) -> Result<Vec<GuardianOutboxRecord>, String> {
    let sql = if link_id.is_some() {
        "SELECT id, link_id, idempotency_key, item_kind, source_entity_id, status, \
                auth_state, attempts, last_error, created_at, updated_at, delivered_at \
         FROM guardian_outbox WHERE link_id = ?1 ORDER BY created_at DESC, rowid DESC"
    } else {
        "SELECT id, link_id, idempotency_key, item_kind, source_entity_id, status, \
                auth_state, attempts, last_error, created_at, updated_at, delivered_at \
         FROM guardian_outbox ORDER BY created_at DESC, rowid DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let map_row = |row: &rusqlite::Row<'_>| {
        Ok(GuardianOutboxRecord {
            id: row.get(0)?,
            link_id: row.get(1)?,
            idempotency_key: row.get(2)?,
            item_kind: row.get(3)?,
            source_entity_id: row.get(4)?,
            status: row.get(5)?,
            auth_state: row.get(6)?,
            attempts: row.get(7)?,
            last_error: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            delivered_at: row.get(11)?,
        })
    };
    let rows = match link_id {
        Some(lid) => stmt
            .query_map(rusqlite::params![lid], map_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        None => stmt
            .query_map([], map_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
    };
    Ok(rows)
}

// ── selective one-time item sharing ─────────────────────────────────

const VALID_SHARE_ITEM_KINDS: &[&str] = &[
    "drawing",
    "note",
    "attempt",
    "work_sample",
    "activity_response",
];

const VALID_HELP_STYLES: &[&str] = &["let_me_try_first", "work_it_out_with_me", "just_showing"];

fn bounded_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max
}

fn validate_share_input(input: &OneTimeShareInput) -> Result<(), String> {
    if input.recipient_link_ids.is_empty() {
        return Err("select at least one linked adult to share with".into());
    }
    if !VALID_SHARE_ITEM_KINDS.contains(&input.item_kind.as_str()) {
        return Err(format!("invalid share item_kind '{}'", input.item_kind));
    }
    if !bounded_text(&input.title, 200) {
        return Err("share title must contain 1 to 200 UTF-8 bytes".into());
    }
    if let Some(style) = input.help_style.as_deref() {
        if !VALID_HELP_STYLES.contains(&style) {
            return Err(format!("invalid help_style '{style}'"));
        }
    }
    Ok(())
}

/// Preview who will receive a selective one-time share and which other linked
/// adults will see zero trace of it.
pub fn preview_one_time_share(
    conn: &Connection,
    input: &OneTimeShareInput,
) -> Result<OneTimeSharePreview, String> {
    validate_share_input(input)?;
    let selected: std::collections::HashSet<&str> = input
        .recipient_link_ids
        .iter()
        .map(String::as_str)
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT id, COALESCE(peer_display_name, peer_did), status \
             FROM guardian_links \
             WHERE side = 'ward' AND status IN ('active','paused') \
             ORDER BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let all_links: Vec<ShareRecipientSummary> = stmt
        .query_map([], |r| {
            Ok(ShareRecipientSummary {
                link_id: r.get(0)?,
                display_name: r.get(1)?,
                status: r.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut recipients = Vec::new();
    let mut excluded_recipients = Vec::new();
    for link in all_links {
        if selected.contains(link.link_id.as_str()) {
            recipients.push(link);
        } else {
            excluded_recipients.push(link);
        }
    }
    if recipients.len() != selected.len() {
        return Err("one or more selected recipients are not active or paused ward links".into());
    }

    Ok(OneTimeSharePreview {
        recipients,
        excluded_recipients,
        item_kind: input.item_kind.clone(),
        title: input.title.clone(),
        summary: input.summary.clone(),
        learner_words: input.learner_words.clone(),
        help_style: input.help_style.clone(),
        attachment_cid: input.attachment_cid.clone(),
    })
}

pub fn create_one_time_share(
    conn: &Connection,
    input: &OneTimeShareInput,
) -> Result<Vec<GuardianShareRecord>, String> {
    create_one_time_share_at(conn, input, &now_utc_rfc3339())
}

/// Persist and enqueue a selective one-time share for ONLY the chosen recipients.
/// Unselected adults receive zero rows in `guardian_shares` and `guardian_outbox`.
pub fn create_one_time_share_at(
    conn: &Connection,
    input: &OneTimeShareInput,
    shared_at: &str,
) -> Result<Vec<GuardianShareRecord>, String> {
    let preview = preview_one_time_share(conn, input)?;
    let share_group_id = uuid::Uuid::new_v4().to_string();

    crate::db::with_transaction(conn, || {
        let mut created = Vec::with_capacity(preview.recipients.len());
        for recipient in &preview.recipients {
            let share_id =
                crate::crypto::hash::entity_id(&["share", &share_group_id, &recipient.link_id]);
            let idempotency_key = format!("share:{share_id}");
            let wire_payload = ShareItemPayload {
                share_id: share_id.clone(),
                idempotency_key: idempotency_key.clone(),
                item_kind: input.item_kind.clone(),
                title: input.title.clone(),
                summary: input.summary.clone(),
                learner_words: input.learner_words.clone(),
                help_style: input.help_style.clone(),
                attachment_cid: input.attachment_cid.clone(),
                shared_at: shared_at.to_string(),
            };
            let payload_json = serde_json::to_string(&wire_payload).map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT INTO guardian_shares \
                 (id, share_group_id, link_id, item_kind, source_id, title, summary, \
                  learner_words, help_style, attachment_cid, payload_json, delivery_status, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'waiting_for_connection', ?12)",
                rusqlite::params![
                    share_id,
                    share_group_id,
                    recipient.link_id,
                    input.item_kind,
                    input.source_id,
                    input.title,
                    input.summary,
                    input.learner_words,
                    input.help_style,
                    input.attachment_cid,
                    payload_json,
                    shared_at
                ],
            )
            .map_err(|e| e.to_string())?;

            enqueue_outbox_item(
                conn,
                &recipient.link_id,
                &idempotency_key,
                "share_item",
                Some(&share_id),
                &payload_json,
            )?;

            created.push(GuardianShareRecord {
                id: share_id,
                share_group_id: share_group_id.clone(),
                link_id: recipient.link_id.clone(),
                item_kind: input.item_kind.clone(),
                source_id: input.source_id.clone(),
                title: input.title.clone(),
                summary: input.summary.clone(),
                learner_words: input.learner_words.clone(),
                help_style: input.help_style.clone(),
                attachment_cid: input.attachment_cid.clone(),
                delivery_status: "waiting_for_connection".into(),
                created_at: shared_at.to_string(),
                delivered_at: None,
                seen_at: None,
            });
        }
        Ok(created)
    })
}

/// List ward-side one-time shares (optionally filtered to one `link_id`).
pub fn list_shares(
    conn: &Connection,
    link_id: Option<&str>,
) -> Result<Vec<GuardianShareRecord>, String> {
    let sql = if link_id.is_some() {
        "SELECT id, share_group_id, link_id, item_kind, source_id, title, summary, \
                learner_words, help_style, attachment_cid, delivery_status, \
                created_at, delivered_at, seen_at \
         FROM guardian_shares WHERE link_id = ?1 ORDER BY created_at DESC, rowid DESC"
    } else {
        "SELECT id, share_group_id, link_id, item_kind, source_id, title, summary, \
                learner_words, help_style, attachment_cid, delivery_status, \
                created_at, delivered_at, seen_at \
         FROM guardian_shares ORDER BY created_at DESC, rowid DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok(GuardianShareRecord {
            id: r.get(0)?,
            share_group_id: r.get(1)?,
            link_id: r.get(2)?,
            item_kind: r.get(3)?,
            source_id: r.get(4)?,
            title: r.get(5)?,
            summary: r.get(6)?,
            learner_words: r.get(7)?,
            help_style: r.get(8)?,
            attachment_cid: r.get(9)?,
            delivery_status: r.get(10)?,
            created_at: r.get(11)?,
            delivered_at: r.get(12)?,
            seen_at: r.get(13)?,
        })
    };
    let rows = match link_id {
        Some(lid) => stmt
            .query_map(rusqlite::params![lid], map_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        None => stmt
            .query_map([], map_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
    };
    Ok(rows)
}

pub(crate) const ACTIVITY_FOR_LINK: &str =
    "SELECT id, link_id, idempotency_key, item_kind, source_entity_id, title, summary,
     evidence_level, payload_json, occurred_at, received_at, seen_at
     FROM guardian_activity_items WHERE link_id = ?1";

pub(crate) fn activity_record(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<GuardianActivityItemRecord> {
    let payload_str: String = row.get(8)?;
    let data = serde_json::from_str(&payload_str).unwrap_or(serde_json::Value::Null);
    Ok(GuardianActivityItemRecord {
        id: row.get(0)?,
        link_id: row.get(1)?,
        idempotency_key: row.get(2)?,
        item_kind: row.get(3)?,
        source_entity_id: row.get(4)?,
        title: row.get(5)?,
        summary: row.get(6)?,
        evidence_level: row.get(7)?,
        data,
        occurred_at: row.get(9)?,
        received_at: row.get(10)?,
        seen_at: row.get(11)?,
    })
}

/// List all sanitized received activity items for a link (guardian side).
pub fn list_activity_items(
    conn: &Connection,
    link_id: &str,
) -> Result<Vec<GuardianActivityItemRecord>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{ACTIVITY_FOR_LINK} ORDER BY (item_kind='help_request' AND evidence_level='help_request' AND seen_at IS NULL) DESC, julianday(occurred_at) DESC, received_at DESC, id"
        ))
        .map_err(|e| e.to_string())?;
    let items = stmt
        .query_map(rusqlite::params![link_id], activity_record)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(items)
}

/// Recursively strip any forbidden private keys from a JSON value (defense in depth).
fn strip_forbidden_keys(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut clean = serde_json::Map::new();
            for (k, v) in map {
                if FORBIDDEN_PAYLOAD_KEYS.contains(&k.as_str()) {
                    continue;
                }
                clean.insert(k.clone(), strip_forbidden_keys(v));
            }
            serde_json::Value::Object(clean)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(strip_forbidden_keys).collect())
        }
        other => other.clone(),
    }
}

/// Merge an inbound sanitized payload into `guardian_activity_items` (idempotent + LWW)
/// and refresh the link's cached child metadata. Returns newly inserted or updated rows.
pub fn apply_activity_payload(
    conn: &Connection,
    link_id: &str,
    payload: &GuardianActivityPayload,
) -> Result<i64, String> {
    if resume_epoch(conn, link_id)? != payload.resume_from {
        return Err("guardian access changed while activity was in flight".into());
    }
    let did = crate::guardian_notebooks::bind_link(conn, link_id, payload.display_name.as_deref())
        .map_err(|e| e.to_string())?;
    let mut merged = 0i64;
    for item in &payload.items {
        if item.item_kind == "notebook_cover" {
            crate::guardian_notebooks::receive_cover(conn, &did, item)
                .map_err(|e| e.to_string())?;
            continue;
        }
        if !ALLOWED_ACTIVITY_ITEM_KINDS.contains(&item.item_kind.as_str()) {
            log::warn!(
                "guardian: ignoring unknown activity item_kind '{}' from ward",
                item.item_kind
            );
            continue;
        }
        let evidence_level = if ALLOWED_EVIDENCE_LEVELS.contains(&item.evidence_level.as_str()) {
            item.evidence_level.as_str()
        } else {
            "summary"
        };
        let sanitized_data = strip_forbidden_keys(&item.data);
        let payload_json = serde_json::to_string(&sanitized_data).map_err(|e| e.to_string())?;
        let item_id = crate::crypto::hash::entity_id(&[link_id, &item.idempotency_key]);
        let changed = conn
            .execute(
                "INSERT INTO guardian_activity_items \
                 (id, link_id, idempotency_key, item_kind, source_entity_id, title, summary, \
                  evidence_level, payload_json, occurred_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                 ON CONFLICT(link_id, idempotency_key) DO UPDATE SET \
                     title = excluded.title, \
                     summary = excluded.summary, \
                     evidence_level = excluded.evidence_level, \
                     payload_json = excluded.payload_json, \
                     received_at = datetime('now'), occurred_at = excluded.occurred_at \
                 WHERE excluded.occurred_at > guardian_activity_items.occurred_at",
                rusqlite::params![
                    item_id,
                    link_id,
                    item.idempotency_key,
                    item.item_kind,
                    item.source_entity_id,
                    item.title,
                    item.summary,
                    evidence_level,
                    payload_json,
                    item.occurred_at
                ],
            )
            .map_err(|e| e.to_string())?;
        merged += changed as i64;
    }
    conn.execute(
        "UPDATE guardian_links SET \
             child_birthdate = COALESCE(?2, child_birthdate), \
             peer_display_name = COALESCE(?3, peer_display_name), \
             last_sync_at = datetime('now'), updated_at = datetime('now') \
         WHERE id = ?1",
        rusqlite::params![link_id, payload.birthdate, payload.display_name],
    )
    .map_err(|e| e.to_string())?;
    Ok(merged)
}

// ── the protocol handler (pure function; unit-testable) ─────────────

pub(super) fn receive_and_notify(
    conn: &Connection,
    peer: &str,
    request: &GuardianRequest,
) -> Result<
    (
        GuardianResponse,
        Option<Box<crate::notifications::Recorded>>,
    ),
    String,
> {
    if let GuardianRequest::ActivityPush { link_id, .. }
    | GuardianRequest::ShareItem { link_id, .. } = request
    {
        return crate::db::with_transaction(conn, || {
            let response = handle_guardian_request(conn, peer, request);
            let notification = match &response {
                GuardianResponse::Merged { rows } => {
                    crate::notifications::guardian_learning_update(conn, link_id, *rows)?
                        .map(Box::new)
                }
                GuardianResponse::Error(error) => return Err(error.clone()),
                _ => None,
            };
            Ok((response, notification))
        });
    }
    let response = handle_guardian_request(conn, peer, request);
    let notification = match &response {
        GuardianResponse::Linked { notification, .. }
        | GuardianResponse::Acknowledged { notification, .. }
        | GuardianResponse::Safety { notification, .. } => notification.clone(),
        _ => None,
    };
    Ok((response, notification))
}

/// Handle an inbound guardian request from `peer_id` (authenticated by
/// the transport).
pub fn handle_guardian_request(
    conn: &Connection,
    peer_id: &str,
    req: &GuardianRequest,
) -> GuardianResponse {
    match req {
        GuardianRequest::Safety(envelope) => {
            crate::domain::safety::receive(conn, peer_id, envelope)
        }
        GuardianRequest::SanitizedProtocol => GuardianResponse::SanitizedProtocol,
        GuardianRequest::Planner { link_id, sealed } => {
            let exchange = || -> Result<GuardianResponse, String> {
                use crate::domain::family_planner::{
                    learner_plan, receive_learner_choice, LearnerRequest,
                };
                let Some(key) = get_link_key(conn, link_id, "guardian")? else {
                    return Ok(GuardianResponse::Unauthorized);
                };
                let child: Option<String> = conn
                    .query_row(
                        "SELECT peer_did FROM guardian_links WHERE id=? AND peer_peer_id=?",
                        rusqlite::params![link_id, peer_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                let Some(child) = child else {
                    return Ok(GuardianResponse::Unauthorized);
                };
                let (purpose, link, nonce, request): (
                    String,
                    String,
                    uuid::Uuid,
                    Option<LearnerRequest>,
                ) = open(&key, sealed)?;
                if purpose != "family-planner" || link != *link_id {
                    return Ok(GuardianResponse::Unauthorized);
                }
                if let Some(request) = request {
                    receive_learner_choice(conn, &child, &request).map_err(|e| e.to_string())?;
                }
                let view = learner_plan(conn, &child).map_err(|e| e.to_string())?;
                Ok(GuardianResponse::Sealed {
                    sealed: seal(&key, &("family-planner-reply", link, nonce, view))?,
                })
            };
            exchange().unwrap_or_else(GuardianResponse::Error)
        }
        GuardianRequest::CheckAccess {
            link_id,
            sealed_challenge,
        } => {
            let result = (|| {
                let Some(key) = get_control_link_key(conn, link_id, "guardian")? else {
                    return Ok(GuardianResponse::Unauthorized);
                };
                let (purpose, id, nonce): (String, String, String) = open(&key, sealed_challenge)?;
                if purpose != "check-access" || id != *link_id {
                    return Ok(GuardianResponse::Unauthorized);
                }
                let status: String = conn
                    .query_row(
                        "SELECT status FROM guardian_links WHERE id = ?1",
                        [link_id],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                Ok(GuardianResponse::AccessProof {
                    sealed: seal(&key, &("access", link_id, nonce, status))?,
                })
            })();
            result.unwrap_or_else(GuardianResponse::Error)
        }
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
                apply_activity_payload(conn, link_id, &payload)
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
            let marker: String = match open(&key, sealed_marker) {
                Ok(m) => m,
                Err(e) => return GuardianResponse::Error(format!("open pull: {e}")),
            };
            if marker != format!("pull:{link_id}") {
                return GuardianResponse::Unauthorized;
            }
            let payload = match build_recipient_payload(conn, link_id) {
                Ok(s) => s,
                Err(e) => return GuardianResponse::Error(format!("snapshot: {e}")),
            };
            match seal(&key, &payload) {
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
        GuardianRequest::ShareItem { link_id, sealed } => handle_share_item(conn, link_id, sealed),
        GuardianRequest::AccessNotice { link_id, sealed } => {
            handle_access_notice(conn, link_id, sealed)
        }
        GuardianRequest::Presence { link_id, sealed } => {
            handle_presence(conn, peer_id, link_id, sealed, Utc::now())
                .unwrap_or_else(GuardianResponse::Error)
        }
        GuardianRequest::OnlineStatus { link_id, sealed } => {
            crate::presence::service::handle_guardian_status(conn, peer_id, link_id, sealed)
        }
        GuardianRequest::PresenceRules { link_id, sealed } => {
            crate::presence::service::handle_guardian_rules(conn, peer_id, link_id, sealed)
        }
    }
}

/// Open a presence marker and check it names `link_id` and was sent recently.
/// Returns whether the sender said yes.
fn open_presence(key: &[u8; 32], link_id: &str, sealed: &[u8], now: DateTime<Utc>) -> Option<bool> {
    let (purpose, id, answered, sent_at): PresenceMarker = open(key, sealed).ok()?;
    let fresh = (now.timestamp() - sent_at).abs() <= PRESENCE_MAX_SKEW_SECS;
    (purpose == PRESENCE_PURPOSE && id == link_id && fresh).then_some(answered)
}

/// A presence marker from the device on the other end of `link_id`. Only that
/// device (by transport peer id) holding the link key is heard; it records
/// when the other device was last open here and nothing else.
fn handle_presence(
    conn: &Connection,
    peer_id: &str,
    link_id: &str,
    sealed: &[u8],
    now: DateTime<Utc>,
) -> Result<GuardianResponse, String> {
    let seen = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let link: Option<(String, String, Vec<u8>)> = conn
        .query_row(
            "SELECT side, status, shared_key FROM guardian_links \
             WHERE id = ?1 AND peer_peer_id = ?2 \
               AND (status = 'active' OR (status = 'pending' AND side = 'guardian'))",
            rusqlite::params![link_id, peer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((side, status, key)) = link {
        let Some(key) = decode_key_blob(Some(key))? else {
            return Ok(GuardianResponse::Unauthorized);
        };
        let Some(answered) = open_presence(&key, link_id, sealed, now) else {
            return Ok(GuardianResponse::Unauthorized);
        };
        let pending = status == "pending";
        conn.execute(
            "UPDATE guardian_links SET peer_seen_at = ?2, \
             offer_seen_at = CASE WHEN ?3 THEN COALESCE(offer_seen_at, ?2) ELSE offer_seen_at END \
             WHERE id = ?1",
            rusqlite::params![link_id, seen, pending],
        )
        .map_err(|e| e.to_string())?;
        return Ok(GuardianResponse::Present {
            nudge: side == "guardian" && pending && answered,
        });
    }
    // The learner's side before linking: the invite the offer came in on.
    let invite: Option<Vec<u8>> = conn
        .query_row(
            "SELECT shared_key FROM guardian_pending_invites \
             WHERE offer_link_id = ?1 AND offer_peer_id = ?2 AND expires_at >= datetime('now')",
            rusqlite::params![link_id, peer_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(key) = decode_key_blob(invite)? else {
        return Ok(GuardianResponse::Unauthorized);
    };
    if open_presence(&key, link_id, sealed, now).is_none() {
        return Ok(GuardianResponse::Unauthorized);
    }
    conn.execute(
        "UPDATE guardian_pending_invites SET peer_seen_at = ?3, offer_seen = 1 \
         WHERE offer_link_id = ?1 AND offer_peer_id = ?2",
        rusqlite::params![link_id, peer_id, seen],
    )
    .map_err(|e| e.to_string())?;
    Ok(GuardianResponse::Present { nudge: false })
}

fn handle_share_item(conn: &Connection, link_id: &str, sealed: &[u8]) -> GuardianResponse {
    let key = match get_established_link_key(conn, link_id, "guardian") {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let share: ShareItemPayload = match open(&key, sealed) {
        Ok(s) => s,
        Err(e) => return GuardianResponse::Error(format!("open share item: {e}")),
    };
    if !VALID_SHARE_ITEM_KINDS.contains(&share.item_kind.as_str())
        || !bounded_text(&share.idempotency_key, 128)
        || !bounded_text(&share.title, 200)
    {
        return GuardianResponse::Error("share item out of bounds".into());
    }
    if let Some(style) = share.help_style.as_deref() {
        if !VALID_HELP_STYLES.contains(&style) {
            return GuardianResponse::Error(format!("invalid help_style '{style}'"));
        }
    }

    match crate::db::with_transaction(conn, || {
        let item_id = crate::crypto::hash::entity_id(&[link_id, &share.idempotency_key]);
        let payload_json = serde_json::to_string(&serde_json::json!({
            "share_id": share.share_id,
            "item_kind": share.item_kind,
            "title": share.title,
            "summary": share.summary,
            "learner_words": share.learner_words,
            "help_style": share.help_style,
            "attachment_cid": share.attachment_cid,
            "shared_at": share.shared_at,
        }))
        .map_err(|e| e.to_string())?;

        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO guardian_activity_items \
                 (id, link_id, idempotency_key, item_kind, source_entity_id, title, summary, \
                  evidence_level, payload_json, occurred_at) \
                 VALUES (?1, ?2, ?3, 'share_item', ?4, ?5, ?6, 'shared_item', ?7, ?8)",
                rusqlite::params![
                    item_id,
                    link_id,
                    share.idempotency_key,
                    share.share_id,
                    share.title,
                    share.summary,
                    payload_json,
                    share.shared_at
                ],
            )
            .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE guardian_links SET last_sync_at = datetime('now'), updated_at = datetime('now') \
             WHERE id = ?1",
            rusqlite::params![link_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(changed as i64)
    }) {
        Ok(rows) => GuardianResponse::Merged { rows },
        Err(e) => GuardianResponse::Error(format!("apply share item: {e}")),
    }
}

fn handle_access_notice(conn: &Connection, link_id: &str, sealed: &[u8]) -> GuardianResponse {
    let key = match get_established_link_key(conn, link_id, "guardian") {
        Ok(Some(k)) => k,
        Ok(None) => return GuardianResponse::Unauthorized,
        Err(e) => return GuardianResponse::Error(e),
    };
    let notice: LinkAccessNotice = match open(&key, sealed) {
        Ok(n) => n,
        Err(e) => return GuardianResponse::Error(format!("open access notice: {e}")),
    };
    let (new_status, item_kind, title) = match notice.action.as_str() {
        "paused" => ("paused", "pause_notice", "Updates paused"),
        "resumed" => ("active", "resume_notice", "Updates resumed"),
        other => return GuardianResponse::Error(format!("unknown access notice action '{other}'")),
    };

    match crate::db::with_transaction(conn, || {
        let effective = parse_timestamp_utc(&notice.effective_at)
            .ok_or("invalid guardian access notice timestamp")?;
        let last: Option<String> = conn
            .query_row(
                "SELECT COALESCE(paused_at, resume_from) FROM guardian_links WHERE id = ?1",
                [link_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if last
            .as_deref()
            .and_then(parse_timestamp_utc)
            .is_some_and(|old| old >= effective)
        {
            return Ok(());
        }
        if new_status == "paused" {
            conn.execute(
                "UPDATE guardian_links \
                 SET status = 'paused', paused_at = ?2, updated_at = datetime('now') \
                 WHERE id = ?1 AND side = 'guardian'",
                rusqlite::params![link_id, notice.effective_at],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE guardian_links \
                 SET status = 'active', paused_at = NULL, resume_from = ?2, \
                     updated_at = datetime('now') \
                 WHERE id = ?1 AND side = 'guardian'",
                rusqlite::params![link_id, notice.effective_at],
            )
            .map_err(|e| e.to_string())?;
        }

        let item_id = crate::crypto::hash::entity_id(&[link_id, &notice.idempotency_key]);
        let payload_json = serde_json::to_string(&serde_json::json!({
            "action": notice.action,
            "effective_at": notice.effective_at,
            "notice_text": notice.notice_text,
        }))
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO guardian_activity_items \
             (id, link_id, idempotency_key, item_kind, source_entity_id, title, summary, \
              evidence_level, payload_json, occurred_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'notice', ?8, ?9)",
            rusqlite::params![
                item_id,
                link_id,
                notice.idempotency_key,
                item_kind,
                link_id,
                title,
                notice.notice_text,
                payload_json,
                notice.effective_at
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        Ok(()) => acknowledged(conn, None, false),
        Err(e) => GuardianResponse::Error(e),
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

/// Guardian side: store a ward's request. Only an active link on which this
/// profile is the guardian can deliver one, and the payload must open under its key.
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
    let response = crate::db::with_transaction(conn, || {
        // A lost completion reply can be retrieved only by this same peer on
        // this active link. Older links have no ward-side invite hash.
        let established: Option<Vec<u8>> = conn.query_row(
            "SELECT shared_key FROM guardian_links WHERE id=?1 AND side='ward' AND status='active'
             AND invite_code_hash=?2 AND peer_peer_id=?3 AND peer_did=?4",
            rusqlite::params![link_id,code_hash,peer_id,guardian_did], |r| r.get(0)
        ).optional().map_err(|e| e.to_string())?;
        let seen = now_utc_rfc3339();
        if let Some(key) = decode_key_blob(established)? {
            conn.execute(
                "UPDATE guardian_links SET peer_seen_at = ?2 WHERE id = ?1",
                rusqlite::params![link_id, seen],
            )
            .map_err(|e| e.to_string())?;
            return Ok(GuardianResponse::Linked {
                sealed_snapshot: seal(&key, &build_initial_link_payload(conn)?)?,
                notification: None,
            });
        }
        let offer: Option<(Option<String>, bool)> = conn
            .query_row(
                "SELECT offer_digest,confirmed FROM guardian_pending_invites
             WHERE code_hash=?1 AND expires_at >= datetime('now')",
                [code_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((stored, confirmed)) = offer else {
            return Ok(GuardianResponse::Unauthorized);
        };
        let digest = crate::crypto::hash::entity_id(&[
            peer_id,
            link_id,
            guardian_did,
            guardian_stake_address,
            guardian_display_name.unwrap_or_default(),
            guardian_vc_json,
        ]);
        if stored.as_ref().is_some_and(|saved| saved != &digest) {
            return Ok(GuardianResponse::Unauthorized);
        }
        let vc = verify_guardian_offer(conn, guardian_did, guardian_vc_json)?;
        if stored.is_none() {
            // The code has done its job; the tracker needs it no longer.
            conn.execute("UPDATE guardian_pending_invites SET offer_id=?2,offer_name=?3,offer_did=?4,offer_digest=?5,
                offer_link_id=?6,offer_peer_id=?7,peer_seen_at=?8,code=NULL WHERE code_hash=?1",
                rusqlite::params![code_hash, uuid::Uuid::new_v4().to_string(), guardian_display_name, guardian_did, digest,
                    link_id, peer_id, seen]).map_err(|e| e.to_string())?;
        } else {
            // The adult's device came back after the offer, so it holds the
            // learner's acknowledgement and shows the matching pictures.
            conn.execute(
                "UPDATE guardian_pending_invites SET peer_seen_at=?2, offer_seen=1 WHERE code_hash=?1",
                rusqlite::params![code_hash, seen],
            )
            .map_err(|e| e.to_string())?;
        }
        if !confirmed {
            return Ok(acknowledged(conn, None, false));
        }
        let key = take_pending_invite(conn, code_hash)?.ok_or("invite unavailable")?;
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

        let linked_from = now_utc_rfc3339();
        conn.execute(
            "INSERT INTO guardian_links \
         (id, side, peer_did, peer_stake_address, peer_peer_id, peer_display_name, \
          shared_key, status, guardian_vc_id, linked_from, link_label, invite_code_hash, \
          peer_seen_at, activated_at) \
         VALUES (?1, 'ward', ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?8, 'linked_adult', ?9, ?8, ?8)",
            rusqlite::params![
                link_id,
                guardian_did,
                guardian_stake_address,
                peer_id,
                guardian_display_name,
                &key[..],
                vc_id,
                linked_from,
                code_hash
            ],
        )
        .map_err(|error| format!("store link: {error}"))?;
        conn.execute(
            "UPDATE local_identity SET activation_state = 'active', updated_at = datetime('now') \
         WHERE id = 1 AND activation_state = 'pending_guardian'",
            [],
        )
        .map_err(|error| format!("activate profile: {error}"))?;

        capture_boundary(conn, link_id)?;

        // Fresh start: initial payload carries child metadata only (zero historical backfill).
        let initial =
            build_initial_link_payload(conn).map_err(|error| format!("snapshot: {error}"))?;
        let sealed = seal(&key, &initial)?;
        let notification = crate::notifications::record_if_enabled(
            conn,
            &crate::notifications::for_guardian_linked(link_id, guardian_display_name),
        )
        .map_err(|e| e.to_string())?;
        Ok(GuardianResponse::Linked {
            sealed_snapshot: sealed,
            notification: notification.map(Box::new),
        })
    });
    response.unwrap_or_else(GuardianResponse::Error)
}

fn verify_guardian_offer(
    conn: &Connection,
    guardian_did: &str,
    guardian_vc_json: &str,
) -> Result<VerifiableCredential, String> {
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
    if local_did.is_empty() || vc.credential_subject.id.as_str() != local_did {
        return Err("guardian VC subject is not this profile".into());
    }
    let now = chrono::Utc::now().to_rfc3339();
    let policy = VerificationPolicy {
        reject_expired: true,
        require_integrity_anchor: false,
        allowed_types: vec![crate::domain::vc::CredentialType::RoleCredential],
        reject_suspended: true,
        reject_superseded: true,
        ..VerificationPolicy::default()
    };
    let result = verify_credential_db(conn, &vc, &now, &policy);
    if !result.valid_signature || !result.issuer_resolved {
        return Err("guardian VC signature verification failed".into());
    }

    let role = crate::domain::vc::RoleClaim::extract(&vc.credential_subject);
    if !role.is_some_and(|r| r.role == "guardian" && r.scope.as_deref() == Some(guardian_did))
        || !vc.type_.iter().any(|ty| ty == "RoleCredential")
        || result.expired
        || result.revoked
        || result.suspended
        || result.superseded
        || !result.status_valid
    {
        return Err("guardian credential is not valid for this offer".into());
    }
    Ok(vc)
}

#[derive(Serialize)]
pub struct GuardianOffer {
    pub id: String,
    pub adult_name: String,
    pub adult_did: String,
    pub confirmed: bool,
}

pub fn pending_offers(conn: &Connection) -> Result<Vec<GuardianOffer>, String> {
    let mut stmt = conn.prepare("SELECT offer_id, COALESCE(NULLIF(trim(offer_name),''),offer_did), offer_did, confirmed
        FROM guardian_pending_invites WHERE offer_id IS NOT NULL AND expires_at >= datetime('now') ORDER BY expires_at,offer_id").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(GuardianOffer {
                id: r.get(0)?,
                adult_name: r.get(1)?,
                adult_did: r.get(2)?,
                confirmed: r.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}

pub fn decide_offer(conn: &Connection, id: &str, accept: bool) -> Result<(), String> {
    let sql = if accept {
        "UPDATE guardian_pending_invites SET confirmed=1 WHERE offer_id=?1 AND confirmed=0 AND expires_at >= datetime('now')"
    } else {
        "DELETE FROM guardian_pending_invites WHERE offer_id=?1 AND confirmed=0 AND expires_at >= datetime('now')"
    };
    let changed = conn.execute(sql, [id]).map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("guardian offer is no longer available".into());
    }
    Ok(())
}

fn handle_revoke(conn: &Connection, link_id: &str, sealed_marker: &[u8]) -> GuardianResponse {
    // Either side may receive a revoke (even while paused); find the link whatever side we hold.
    let key = match get_control_link_key(conn, link_id, "ward").and_then(|k| match k {
        Some(k) => Ok(Some(k)),
        None => get_control_link_key(conn, link_id, "guardian"),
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

    match apply_revocation(conn, link_id) {
        Ok(()) => GuardianResponse::Merged { rows: 0 },
        Err(e) => GuardianResponse::Error(e),
    }
}

pub fn revoke_local_link(
    conn: &rusqlite::Connection,
    link: &str,
) -> Result<([u8; 32], Option<String>), String> {
    crate::db::with_transaction(conn, || {
        let (side, key, peer): (String, Vec<u8>, Option<String>) = conn
            .query_row(
                "SELECT side, shared_key, peer_peer_id FROM guardian_links WHERE id = ?1",
                [link],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|e| e.to_string())?;
        if side == "ward" {
            let birthdate: Option<String> = conn
                .query_row(
                    "SELECT birthdate FROM local_identity WHERE id = 1",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if birthdate.as_deref().is_some_and(|b| {
                crate::domain::identity::is_minor(b, chrono::Utc::now().date_naive())
            }) {
                return Err("you can remove your guardian once you turn 18 — until then only your guardian can unlink".into());
            }
        }
        let key = key.try_into().map_err(|_| "invalid guardian link key")?;
        conn.execute("UPDATE guardian_links SET status = 'revoked', revoke_pending = 1, updated_at = datetime('now')
            WHERE id = ?1", [link]).map_err(|e| e.to_string())?;
        discard_outbox_for_link(conn, link, "revoked", false)?;
        if side == "ward" {
            crate::guardian_approval::guardian_left(conn, link, chrono::Utc::now())
                .map_err(|e| e.to_string())?;
        }
        Ok((key, peer))
    })
}

pub(crate) fn apply_revocation(conn: &Connection, link_id: &str) -> Result<(), String> {
    crate::db::with_transaction(conn, || {
        let side: String = conn
            .query_row(
                "SELECT side FROM guardian_links WHERE id = ?1",
                [link_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let changed = conn
            .execute(
                "UPDATE guardian_links SET status = 'revoked', updated_at = datetime('now')
            WHERE id = ?1 AND status != 'revoked'",
                [link_id],
            )
            .map_err(|e| e.to_string())?;
        discard_outbox_for_link(conn, link_id, "revoked", false)?;
        if changed == 0 {
            return Ok(());
        }

        // Guardian revoked a still-minor ward → the gate comes back.
        if side == "ward" {
            crate::guardian_approval::guardian_left(conn, link_id, chrono::Utc::now())
                .map_err(|e| e.to_string())?;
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
    })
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
            "INSERT INTO guardian_links (id, side, peer_did, shared_key, status, linked_from) \
             VALUES (?1, ?2, 'did:key:zPeer', ?3, 'active', '2026-01-01T00:00:00Z')",
            rusqlite::params![link_id, side, &key[..]],
        )
        .unwrap();
    }

    /// Privacy invariant: guardian and family-learning tables must never ride device sync.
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
            "guardian_outbox",
            "guardian_attempt_audiences",
            "guardian_assessment_disclosures",
            "guardian_shares",
            "guardian_activity_items",
            "guardian_child_identities",
            "family_activities",
            "family_activity_participants",
            "guardian_observations",
            "family_goals",
            "learner_saved_questions",
            "blocked_hosts",
            "tutor_room_approvals",
            "safety_contacts",
            "safety_help_requests",
        ] {
            assert!(
                !crate::domain::sync::SYNCABLE_TABLES.contains(&t),
                "guardian/family table `{t}` must not be device-synced"
            );
        }
    }

    #[test]
    fn guardian_receives_only_the_wards_own_disclosed_review_submissions() {
        let db = test_db();
        let conn = db.conn();
        seed_guardian_link(conn, "link", "ward", [1; 32]);
        crate::settings::SettingsStore::set(
            conn,
            crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            "ward".to_owned(),
        )
        .unwrap();
        for (id, learner, disclosed) in [
            ("mine", "ward", true),
            ("assigned", "peer", true),
            ("private", "ward", false),
            ("unknown", "", true),
        ] {
            conn.execute(
                "INSERT INTO plugin_irl_submissions(id, plugin_id, learner_did, submission_json, created_at)
                 VALUES (?1, 'irl', ?2, '{}', '2026-06-01T10:00:00Z')",
                [id, learner],
            )
            .unwrap();
            if disclosed {
                conn.execute(
                    "INSERT INTO guardian_assessment_disclosures(id, attempt_id, link_id, disclosure_scope)
                     VALUES (?1, ?1, 'link', 'outcome_only')",
                    [id],
                )
                .unwrap();
            }
        }
        let payload = build_recipient_payload(conn, "link").unwrap();
        let reviews: Vec<_> = payload
            .items
            .iter()
            .filter(|item| item.item_kind == "submission_outcome")
            .map(|item| item.source_entity_id.as_str())
            .collect();
        assert_eq!(reviews, ["mine"]);
    }

    #[test]
    fn guardian_receives_only_the_wards_own_classroom_memberships() {
        let db = test_db();
        let conn = db.conn();
        seed_identity(conn, Some("2014-04-10"), "active");
        seed_guardian_link(conn, "link", "ward", [1; 32]);
        conn.execute_batch(
            "INSERT INTO app_settings (key, value) VALUES ('identity.local_did', 'did:peer:4child');
             INSERT INTO classrooms (id, name, owner_did) VALUES ('room', 'Room', 'did:peer:4teacher');
             INSERT INTO classroom_members (classroom_id, did, role, display_name, joined_at) VALUES
               ('room', 'did:peer:4teacher', 'owner', 'Teacher', '2026-06-01T10:00:00Z'),
               ('room', 'did:peer:4child', 'member', 'Child', '2026-06-01T10:00:00Z');",
        )
        .unwrap();
        let payload = build_recipient_payload(conn, "link").unwrap();
        let rooms: Vec<_> = payload
            .items
            .iter()
            .filter(|item| item.item_kind == "classroom")
            .map(|item| {
                (
                    item.title.as_str(),
                    item.summary.as_str(),
                    item.data["display_name"].as_str(),
                    item.data["classroom_name"].as_str(),
                )
            })
            .collect();
        assert_eq!(rooms, [("Room", "member", Some("Child"), Some("Room"))]);
    }

    #[test]
    fn sanitized_payload_excludes_raw_answers_private_notes_goals_retries_and_saved_questions() {
        let db = test_db();
        let conn = db.conn();
        seed_identity(conn, Some("2014-04-10"), "active");
        seed_guardian_link(conn, "link-a", "ward", [1u8; 32]);

        conn.execute(
            "INSERT INTO courses (id, title, author_address, updated_at) \
             VALUES ('c1', 'Fractions', 'stake_teacher', '2026-06-01T10:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
             VALUES ('en1', 'c1', 'active', '2026-06-01T10:00:00Z', '2026-06-01T10:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Ch 1', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
             VALUES ('el1', 'ch1', 'Halves', 'quiz', 0), ('el2', 'ch1', 'Thirds retry', 'quiz', 1)",
            [],
        )
        .unwrap();
        // Completed progress (allowed) + in-progress retry (must stay private!).
        conn.execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, time_spent, completed_at, updated_at) \
             VALUES ('p-done', 'en1', 'el1', 'completed', 0.8, 120, '2026-06-01T10:10:00Z', '2026-06-01T10:10:00Z'), \
                    ('p-retry', 'en1', 'el2', 'in_progress', 0.2, 45, NULL, '2026-06-01T10:15:00Z')",
            [],
        )
        .unwrap();
        // Element submission with secret answers (disclosed to link-a as outcome_only)
        // plus an undisclosed private submission.
        conn.execute(
            "INSERT INTO element_submissions \
             (id, element_id, enrollment_id, submission_cid, grader_cid, content_cid, score, \
              score_details_json, learner_did, answers_json, created_at) \
             VALUES ('sub-disclosed', 'el1', 'en1', 'cid1', 'gcid1', 'ccid1', 0.6, \
                     '{\"detail\":\"SECRET_DETAIL\"}', 'did:key:zChild', \
                     '{\"q1\":\"SECRET_ANSWER_ALPHA\"}', '2026-06-01T10:20:00Z'), \
                    ('sub-private', 'el2', 'en1', 'cid2', 'gcid2', 'ccid2', 0.4, \
                     '{\"detail\":\"SECRET_PRIVATE_SUB\"}', 'did:key:zChild', \
                     '{\"q2\":\"SECRET_ANSWER_BETA\"}', '2026-06-01T10:25:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO guardian_assessment_disclosures \
             (id, attempt_id, link_id, disclosure_scope, is_practice, preview_summary, locked_at) \
             VALUES ('disc1', 'sub-disclosed', 'link-a', 'outcome_only', 0, 'Score 3 of 5', '2026-06-01T10:19:00Z')",
            [],
        )
        .unwrap();
        // Private lesson note, private personal goal, and private saved question.
        conn.execute(
            "INSERT INTO notes (id, source_course_id, element_id, body, heading, versions, filed_at, created_at, updated_at) \
             VALUES ('note1', 'c1', 'el1', 'SECRET_PRIVATE_NOTE', '', '{}', '2026', '2026', '2026-06-01T10:30:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO family_goals \
             (id, child_key, title, authorship, proposed_by, learner_accepted, guardian_accepted, is_private) \
             VALUES ('g1', 'self', 'SECRET_PERSONAL_GOAL', 'learner_personal', 'learner', 1, 0, 1)",
            [],
        )
        .unwrap();
        crate::learner_notebook::save_question(
            conn,
            &crate::domain::guardian::SaveQuestionRequest {
                question: "SECRET_SAVED_QUESTION".into(),
                answer: Some("SECRET_SAVED_ANSWER".into()),
                course_id: Some("c1".into()),
                element_id: Some("el1".into()),
                note_id: None,
            },
        )
        .unwrap();
        let questions = crate::learner_notebook::questions(conn).unwrap();
        assert_eq!(questions[0].lesson_title, "Halves");
        assert_eq!(questions[0].element_id.as_deref(), Some("el1"));
        crate::learner_notebook::review_question(
            conn,
            &questions[0].id,
            crate::domain::guardian::RecallRating::GotIt,
        )
        .unwrap();
        assert_eq!(crate::learner_notebook::questions(conn).unwrap().len(), 1);

        let payload = build_recipient_payload(conn, "link-a").expect("build sanitized payload");
        let wire_json = serde_json::to_string(&payload).unwrap();

        crate::learner_notebook::review_question(
            conn,
            &questions[0].id,
            crate::domain::guardian::RecallRating::Retire,
        )
        .unwrap();
        assert!(crate::learner_notebook::questions(conn).unwrap().is_empty());

        for secret in [
            "SECRET_ANSWER_ALPHA",
            "SECRET_ANSWER_BETA",
            "SECRET_DETAIL",
            "SECRET_PRIVATE_SUB",
            "SECRET_PRIVATE_NOTE",
            "SECRET_SAVED_ANSWER",
            "SECRET_PERSONAL_GOAL",
            "SECRET_SAVED_QUESTION",
            "answers_json",
            "submission_json",
            "score_details_json",
            "p-retry",
            "sub-private",
        ] {
            assert!(
                !wire_json.contains(secret),
                "sanitized payload must not leak `{secret}`: {wire_json}"
            );
        }

        // The submission is the only authorized route for a quiz outcome.
        assert!(
            !payload.items.iter().any(|i| i.source_entity_id == "p-done"),
            "quiz progress cannot independently disclose an attempt"
        );
        let sub_item = payload
            .items
            .iter()
            .find(|i| i.item_kind == "submission_outcome" && i.source_entity_id == "sub-disclosed")
            .expect("disclosed submission outcome should be included");
        assert_eq!(sub_item.evidence_level, "score_only");
        assert_eq!(
            sub_item.data.get("score").and_then(|v| v.as_f64()),
            Some(0.6)
        );
    }

    #[test]
    fn new_link_and_pull_never_backfill_pre_link_history() {
        use crate::credentials::{IssueCredentialRequest, Issuer};
        use crate::domain::vc::{Claim, CredentialType, RoleClaim};

        let guardian_db = test_db();
        let ward_db = test_db();
        let w = ward_db.conn();
        seed_identity(w, Some("2012-01-01"), "pending_guardian");
        let g_key = ed25519_dalek::SigningKey::from_bytes(&[11; 32]);
        let guardian_did = crate::crypto::did::test_did(&g_key);
        let w_key = ed25519_dalek::SigningKey::from_bytes(&[12; 32]);
        let ward_did = crate::crypto::did::test_did(&w_key);
        w.execute(
            "INSERT INTO app_settings (key, value) VALUES ('identity.local_did', ?1)",
            [ward_did.as_str()],
        )
        .unwrap();

        // Pre-link work completed long before linking.
        w.execute(
            "INSERT INTO courses (id, title, author_address, updated_at) \
             VALUES ('c-old', 'Pre-Link Course', 'stake_t', '2025-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
             VALUES ('en-old', 'c-old', 'active', '2025-01-01T00:00:00Z', '2025-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch-old', 'c-old', 'Ch', 0)",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
             VALUES ('el-old', 'ch-old', 'Old Lesson', 'text', 0)",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, updated_at) \
             VALUES ('p-old', 'en-old', 'el-old', 'completed', 0.95, '2025-01-01T00:10:00Z')",
            [],
        )
        .unwrap();

        w.execute_batch(
            "INSERT INTO courses (id,title,author_address) VALUES ('c-recent','Latest private course','stake');
             INSERT INTO enrollments (id,course_id) VALUES ('en-recent','c-recent');"
        ).unwrap();

        let vc = crate::credentials::issue(
            guardian_db.conn(),
            &Issuer::from_key(g_key),
            &IssueCredentialRequest {
                credential_type: CredentialType::RoleCredential,
                subject: ward_did,
                claim: Claim::Role(RoleClaim {
                    role: "guardian".into(),
                    scope: Some(guardian_did.as_str().into()),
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
        let link_key = [13u8; 32];
        record_pending_invite(w, "hash-fresh", &link_key, 300).unwrap();

        let request = GuardianRequest::Link {
            code_hash: "hash-fresh".into(),
            link_id: "link-fresh".into(),
            guardian_did: guardian_did.as_str().into(),
            guardian_stake_address: "stake_p".into(),
            guardian_display_name: Some("Adult A".into()),
            guardian_vc_json: serde_json::to_string(&vc).unwrap(),
        };
        assert!(matches!(
            handle_guardian_request(w, "parent-peer", &request),
            GuardianResponse::Acknowledged { .. }
        ));
        let offer = pending_offers(w).unwrap().remove(0);
        decide_offer(w, &offer.id, true).unwrap();
        let link_resp = handle_guardian_request(w, "parent-peer", &request);
        let GuardianResponse::Linked {
            sealed_snapshot, ..
        } = link_resp
        else {
            panic!("expected Linked, got {link_resp:?}");
        };
        let initial: GuardianActivityPayload = open(&link_key, &sealed_snapshot).unwrap();
        assert!(
            initial.items.is_empty(),
            "Link must never backfill pre-link history"
        );

        // ActivityPull immediately after Link must also return zero pre-link items.
        let pull_resp = handle_guardian_request(
            w,
            "parent-peer",
            &GuardianRequest::ActivityPull {
                link_id: "link-fresh".into(),
                sealed_marker: seal(&link_key, &"pull:link-fresh".to_string()).unwrap(),
            },
        );
        let GuardianResponse::Sealed { sealed } = pull_resp else {
            panic!("expected Sealed, got {pull_resp:?}");
        };
        let pulled: GuardianActivityPayload = open(&link_key, &sealed).unwrap();
        assert!(
            pulled.items.is_empty(),
            "ActivityPull must never backfill pre-link history, got {:?}",
            pulled.items
        );
    }

    #[test]
    fn legacy_full_row_guardian_activity_rows_are_filtered_on_read() {
        let db = test_db();
        let conn = db.conn();
        seed_identity(conn, None, "active");
        seed_guardian_link(conn, "l1", "guardian", [2u8; 32]);

        conn.execute(
            "INSERT INTO guardian_activity_rows (link_id, table_name, entity_id, payload_json, updated_at) \
             VALUES ('l1', 'element_submissions', 's1', ?1, '2026-05-01T00:00:00Z'), \
                    ('l1', 'plugin_irl_submissions', 'irl1', ?2, '2026-05-01T00:00:00Z'), \
                    ('l1', 'element_progress', 'p-retry', ?3, '2026-05-01T00:00:00Z'), \
                    ('l1', 'element_progress', 'p-done', ?4, '2026-05-01T00:00:00Z'), \
                    ('l1', 'classroom_members', 'cm1', ?5, '2026-05-01T00:00:00Z')",
            rusqlite::params![
                r#"{"id":"s1","element_id":"el1","enrollment_id":"en1","score":0.8,"answers_json":"{\"q1\":\"LEGACY_SECRET_ANSWER\"}","score_details_json":"{\"hint\":\"LEGACY_SECRET_DETAIL\"}","signed_attestation":"deadbeef","created_at":"2026-05-01T00:00:00Z"}"#,
                r#"{"id":"irl1","element_id":"el1","enrollment_id":"en1","status":"reviewed","score":0.9,"feedback":"Nice work","submission_json":"{\"raw\":\"LEGACY_IRL_SECRET\"}","created_at":"2026-05-01T00:00:00Z"}"#,
                r#"{"id":"p-retry","enrollment_id":"en1","element_id":"el2","status":"in_progress","score":0.2,"updated_at":"2026-05-01T00:00:00Z"}"#,
                r#"{"id":"p-done","enrollment_id":"en1","element_id":"el1","status":"completed","score":0.9,"time_spent":180,"updated_at":"2026-05-01T00:00:00Z"}"#,
                r#"{"classroom_id":"room1","classroom_name":"Maths club","role":"member","display_name":"Mira","joined_at":"2026-05-01T00:00:00Z","did":"did_secret","stake_address":"stake_secret","x25519_public_key":"SECRET_KEY"}"#,
            ],
        )
        .unwrap();

        let subs = read_sanitized_child_activity(conn, "l1", "element_submissions").unwrap();
        assert!(subs.is_empty());
        let irls = read_sanitized_child_activity(conn, "l1", "plugin_irl_submissions").unwrap();
        assert!(irls.is_empty());
        let prog = read_sanitized_child_activity(conn, "l1", "element_progress").unwrap();
        assert!(
            prog.is_empty(),
            "legacy progress cannot establish the element type"
        );

        let members = read_sanitized_child_activity(conn, "l1", "classroom_members").unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["classroom_name"], "Maths club");
        let members_str = serde_json::to_string(&members).unwrap();
        assert!(!members_str.contains("SECRET_KEY"));
        assert!(!members_str.contains("stake_secret"));
        assert!(!members_str.contains("did_secret"));
    }

    #[test]
    fn assessment_disclosure_locks_per_attempt_and_isolates_recipients() {
        let db = test_db();
        let conn = db.conn();
        seed_identity(conn, Some("2014-04-10"), "active");
        conn.execute(
            "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status, linked_from) \
             VALUES ('link-a', 'ward', 'did:key:zAdultA', 'Adult A', ?1, 'active', '2026-01-01T00:00:00Z'), \
                    ('link-b', 'ward', 'did:key:zAdultB', 'Adult B', ?2, 'active', '2026-01-01T00:00:00Z')",
            rusqlite::params![&[1u8; 32][..], &[2u8; 32][..]],
        )
        .unwrap();

        let preview = preview_assessment_disclosure(conn, "att-1", false).unwrap();
        assert_eq!(preview.len(), 2);
        assert!(preview.iter().all(|p| !p.locked));

        let locked = lock_assessment_disclosure(
            conn,
            "att-1",
            false,
            &[
                AssessmentDisclosureInput {
                    share_breakdown: false,
                    link_id: "link-a".into(),
                    disclosure_scope: "outcome_only".into(),
                    preview_summary: "Score 3 of 5".into(),
                },
                AssessmentDisclosureInput {
                    share_breakdown: false,
                    link_id: "link-b".into(),
                    disclosure_scope: "none".into(),
                    preview_summary: String::new(),
                },
            ],
        )
        .unwrap();
        assert_eq!(locked.len(), 2);

        // Once locked, later setting changes must NOT mutate this attempt's audience.
        let relock = lock_assessment_disclosure(
            conn,
            "att-1",
            false,
            &[AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-b".into(),
                disclosure_scope: "outcome_and_evidence".into(),
                preview_summary: "Retroactive".into(),
            }],
        );
        assert!(
            relock.is_err(),
            "locked attempt disclosure must be immutable"
        );

        // Seed graded assessment attempt with secret draft/submitted answers.
        conn.execute(
            "INSERT INTO question_banks (id, skill_id, label) VALUES ('bank1', 'fractions', 'Fractions Bank')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assessment_attempts \
             (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, score, passed, \
              graded_at, draft_answers_json, submitted_answers_json) \
             VALUES ('att-1', 'did:key:zChild', 'bank1', 'fractions', 's1', '[\"q1\"]', '{}', 0.6, 0, \
                     '2026-06-05T12:00:00Z', '{\"q1\":\"SECRET_DRAFT\"}', '{\"q1\":\"SECRET_SUBMITTED\"}')",
            [],
        )
        .unwrap();

        let payload_a = build_recipient_payload(conn, "link-a").unwrap();
        let json_a = serde_json::to_string(&payload_a).unwrap();
        assert!(
            payload_a
                .items
                .iter()
                .any(|i| i.item_kind == "assessment_outcome" && i.source_entity_id == "att-1"),
            "Adult A must receive the disclosed assessment outcome"
        );
        assert!(!json_a.contains("SECRET_DRAFT"));
        assert!(!json_a.contains("SECRET_SUBMITTED"));

        let payload_b = build_recipient_payload(conn, "link-b").unwrap();
        let json_b = serde_json::to_string(&payload_b).unwrap();
        assert!(
            !json_b.contains("att-1") && !json_b.contains("fractions"),
            "Adult B must see zero trace of an assessment locked to none: {json_b}"
        );
    }

    #[test]
    fn an_empty_audience_stays_locked_when_an_adult_is_linked_later() {
        let db = test_db();
        let conn = db.conn();
        lock_assessment_disclosure(conn, "solo", false, &[]).unwrap();
        seed_guardian_link(conn, "new-adult", "ward", [1; 32]);
        let preview = preview_assessment_disclosure(conn, "solo", false).unwrap();
        assert!(preview[0].locked && !preview[0].will_share);
        assert!(lock_assessment_disclosure(conn, "solo", false, &[]).is_err());
    }

    #[test]
    fn practice_assessment_attempts_always_lock_private_and_stay_off_guardian_payloads() {
        let db = test_db();
        let conn = db.conn();
        seed_identity(conn, Some("2014-04-10"), "active");
        seed_guardian_link(conn, "link-a", "ward", [1u8; 32]);

        let locked = lock_assessment_disclosure(
            conn,
            "att-practice",
            true,
            &[AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-a".into(),
                disclosure_scope: "outcome_and_evidence".into(),
                preview_summary: "Should be forced private".into(),
            }],
        )
        .unwrap();
        assert_eq!(locked.len(), 1);
        assert_eq!(locked[0].disclosure_scope, "none");
        assert!(locked[0].is_practice);

        conn.execute(
            "INSERT INTO question_banks (id, skill_id, label) VALUES ('bank1', 'fractions', 'Fractions Bank')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assessment_attempts \
             (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, score, passed, graded_at) \
             VALUES ('att-practice', 'did:key:zChild', 'bank1', 'fractions', 's1', '[\"q1\"]', '{}', 0.4, 0, '2026-06-05T12:00:00Z')",
            [],
        )
        .unwrap();

        let payload_a = build_recipient_payload(conn, "link-a").unwrap();
        assert!(
            !payload_a
                .items
                .iter()
                .any(|i| i.source_entity_id == "att-practice"),
            "practice attempts must never leave the learner's device"
        );
    }

    #[test]
    fn pause_preview_and_pause_keep_reason_private_and_block_pull_while_other_adult_stays_active() {
        let ward_db = test_db();
        let adult_a_db = test_db();
        let w = ward_db.conn();
        let a = adult_a_db.conn();

        let key_a = [21u8; 32];
        let key_b = [22u8; 32];
        seed_identity(w, Some("2014-04-10"), "active");
        seed_identity(a, None, "active");
        w.execute(
            "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status, linked_from) \
             VALUES ('link-a', 'ward', 'did:key:zAdultA', 'Adult A', ?1, 'active', '2026-06-01T00:00:00Z'), \
                    ('link-b', 'ward', 'did:key:zAdultB', 'Adult B', ?2, 'active', '2026-06-01T00:00:00Z')",
            rusqlite::params![&key_a[..], &key_b[..]],
        )
        .unwrap();
        seed_guardian_link(a, "link-a", "guardian", key_a);

        w.execute(
            "INSERT INTO courses (id, title, author_address, updated_at) \
             VALUES ('c1', 'Fractions', 'stake_t', '2026-06-05T10:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
             VALUES ('en1', 'c1', 'active', '2026-06-05T10:00:00Z', '2026-06-05T10:00:00Z')",
            [],
        )
        .unwrap();

        assert!(enqueue_recipient_activity(w, "link-a").unwrap() >= 2);
        assert!(enqueue_recipient_activity(w, "link-b").unwrap() >= 2);

        let preview = preview_pause_notice(w, "link-a").unwrap();
        assert_eq!(preview.recipient_name, "Adult A");
        assert!(preview.reason_stays_private);
        assert!(preview.pending_discard_count >= 2);

        pause_link_at(
            w,
            "link-a",
            Some("PRIVATE_PAUSE_REASON_XYZ"),
            "2026-06-10T10:00:00Z",
        )
        .unwrap();

        // Routine activity for link-a is discarded; link-b's outbox is untouched.
        let outbox_a = list_outbox(w, Some("link-a")).unwrap();
        assert!(
            outbox_a
                .iter()
                .filter(|r| r.item_kind == "activity_item")
                .all(|r| r.status == "discarded" && r.auth_state == "paused"),
            "paused adult's pending routine items must be discarded"
        );
        let pause_notice_row = outbox_a
            .iter()
            .find(|r| r.item_kind == "pause_notice" && r.status == "queued")
            .expect("pause notice must be queued for link-a");

        let outbox_b = list_outbox(w, Some("link-b")).unwrap();
        assert!(
            outbox_b
                .iter()
                .filter(|r| r.item_kind == "activity_item")
                .all(|r| r.status == "queued"),
            "other adult's outbox must remain queued"
        );

        // Deliver the pause notice to Adult A and verify the private reason never crossed.
        let (_, notice_req) = prepare_outbox_request(w, &pause_notice_row.id)
            .unwrap()
            .expect("pause notice must be authorized to send");
        let resp = handle_guardian_request(a, "child-peer", &notice_req);
        assert!(
            matches!(resp, GuardianResponse::Acknowledged { .. }),
            "{resp:?}"
        );
        record_outbox_delivery_result(w, &pause_notice_row.id, &resp).unwrap();

        let adult_a_status: String = a
            .query_row(
                "SELECT status FROM guardian_links WHERE id = 'link-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(adult_a_status, "paused");

        let adult_a_items = list_activity_items(a, "link-a").unwrap();
        let adult_a_json = serde_json::to_string(&adult_a_items).unwrap();
        assert!(
            adult_a_items.iter().any(|i| i.item_kind == "pause_notice"),
            "Adult A should see a pause notice"
        );
        assert!(
            !adult_a_json.contains("PRIVATE_PAUSE_REASON_XYZ"),
            "private pause reason must NEVER leave the learner's device"
        );

        // Paused link refuses ActivityPull; active Adult B still pulls cleanly.
        let pull_a = handle_guardian_request(
            w,
            "peer-a",
            &GuardianRequest::ActivityPull {
                link_id: "link-a".into(),
                sealed_marker: seal(&key_a, &"pull:link-a".to_string()).unwrap(),
            },
        );
        assert!(matches!(pull_a, GuardianResponse::Unauthorized));

        let pull_b = handle_guardian_request(
            w,
            "peer-b",
            &GuardianRequest::ActivityPull {
                link_id: "link-b".into(),
                sealed_marker: seal(&key_b, &"pull:link-b".to_string()).unwrap(),
            },
        );
        assert!(matches!(pull_b, GuardianResponse::Sealed { .. }));
    }

    #[test]
    fn resume_starts_fresh_without_backfilling_paused_interval() {
        let ward_db = test_db();
        let adult_a_db = test_db();
        let w = ward_db.conn();
        let a = adult_a_db.conn();
        let key_a = [23u8; 32];
        seed_identity(w, Some("2014-04-10"), "active");
        seed_identity(a, None, "active");
        w.execute(
            "INSERT INTO guardian_links (id, side, peer_did, shared_key, status, linked_from) \
             VALUES ('link-a', 'ward', 'did:key:zAdultA', ?1, 'active', '2026-06-01T00:00:00Z')",
            rusqlite::params![&key_a[..]],
        )
        .unwrap();
        seed_guardian_link(a, "link-a", "guardian", key_a);

        w.execute(
            "INSERT INTO courses (id, title, author_address, updated_at) \
             VALUES ('c1', 'Science', 'stake_t', '2026-06-01T01:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
             VALUES ('en1', 'c1', 'active', '2026-06-01T01:00:00Z', '2026-06-01T01:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Ch', 0)",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
             VALUES ('el-paused', 'ch1', 'During Pause', 'text', 0), \
                    ('el-after', 'ch1', 'After Resume', 'text', 1)",
            [],
        )
        .unwrap();

        pause_link_at(w, "link-a", None, "2026-06-10T10:00:00Z").unwrap();

        // Work completed during the paused interval.
        w.execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, completed_at, updated_at) \
             VALUES ('p-paused', 'en1', 'el-paused', 'completed', 0.85, '2026-06-10T11:00:00Z', '2026-06-10T11:00:00Z')",
            [],
        )
        .unwrap();

        resume_link_at(w, "link-a", "2026-06-10T12:00:00Z").unwrap();

        // Work completed after resume.
        w.execute(
            "INSERT INTO element_progress (id, enrollment_id, element_id, status, score, completed_at, updated_at) \
             VALUES ('p-after', 'en1', 'el-after', 'completed', 0.95, '2026-06-10T13:00:00Z', '2026-06-10T13:00:00Z')",
            [],
        )
        .unwrap();

        let payload = build_recipient_payload(w, "link-a").unwrap();
        assert!(
            !payload
                .items
                .iter()
                .any(|i| i.source_entity_id == "p-paused"),
            "resume must NEVER backfill the paused interval"
        );
        assert!(
            payload
                .items
                .iter()
                .any(|i| i.source_entity_id == "p-after"),
            "post-resume work must be included"
        );

        // Deliver resume notice to Adult A (who was paused).
        a.execute(
            "UPDATE guardian_links SET status = 'paused' WHERE id = 'link-a'",
            [],
        )
        .unwrap();
        let resume_row = list_outbox(w, Some("link-a"))
            .unwrap()
            .into_iter()
            .find(|r| r.item_kind == "resume_notice" && r.status == "queued")
            .expect("resume notice queued");
        let (_, req) = prepare_outbox_request(w, &resume_row.id)
            .unwrap()
            .expect("resume notice authorized");
        let resp = handle_guardian_request(a, "child-peer", &req);
        assert!(
            matches!(resp, GuardianResponse::Acknowledged { .. }),
            "{resp:?}"
        );
        let status: String = a
            .query_row(
                "SELECT status FROM guardian_links WHERE id = 'link-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "active");
    }

    #[test]
    fn outbox_rechecks_auth_holds_uncertain_discards_revoked_and_deduplicates_retries() {
        let ward_db = test_db();
        let adult_a_db = test_db();
        let adult_b_db = test_db();
        let w = ward_db.conn();
        let a = adult_a_db.conn();
        let b = adult_b_db.conn();
        let key_a = [24u8; 32];
        let key_b = [25u8; 32];

        seed_identity(w, Some("2014-04-10"), "active");
        seed_identity(a, None, "active");
        seed_identity(b, None, "active");
        seed_guardian_link(w, "link-a", "ward", key_a);
        seed_guardian_link(w, "link-b", "ward", key_b);
        seed_guardian_link(a, "link-a", "guardian", key_a);
        seed_guardian_link(b, "link-b", "guardian", key_b);

        w.execute(
            "INSERT INTO courses (id, title, author_address, updated_at) \
             VALUES ('c1', 'Math', 'stake_t', '2026-06-05T10:00:00Z')",
            [],
        )
        .unwrap();
        w.execute(
            "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
             VALUES ('en1', 'c1', 'active', '2026-06-05T10:00:00Z', '2026-06-05T10:00:00Z')",
            [],
        )
        .unwrap();

        enqueue_recipient_activity(w, "link-a").unwrap();
        enqueue_recipient_activity(w, "link-b").unwrap();

        // Hold link-a while authorization is uncertain.
        mark_outbox_auth_uncertain(w, "link-a").unwrap();
        let ids_a = pending_outbox_ids_for_link(w, "link-a").unwrap();
        assert!(!ids_a.is_empty());
        for id in &ids_a {
            assert_eq!(
                evaluate_outbox_delivery_auth(w, id).unwrap(),
                DeliveryAuthCheck::HoldUncertain
            );
            assert!(prepare_outbox_request(w, id).unwrap().is_none());
        }

        // Confirm link-a authorized and simulate a retry (send same request twice).
        confirm_outbox_auth_authorized(w, "link-a").unwrap();
        let first_id = &ids_a[0];
        let (_, req_first) = prepare_outbox_request(w, first_id).unwrap().unwrap();
        let resp1 = handle_guardian_request(a, "child-peer", &req_first);
        assert!(matches!(resp1, GuardianResponse::Merged { rows: 1 }));
        // Simulate lost ack -> transport error -> retry sends again.
        record_outbox_transport_error(w, first_id, "connection reset").unwrap();
        let (_, req_retry) = prepare_outbox_request(w, first_id).unwrap().unwrap();
        let resp2 = handle_guardian_request(a, "child-peer", &req_retry);
        assert!(matches!(resp2, GuardianResponse::Merged { rows: 0 }));
        record_outbox_delivery_result(w, first_id, &resp2).unwrap();
        assert_eq!(
            list_activity_items(a, "link-a").unwrap().len(),
            1,
            "idempotent retry must yield exactly one visible item"
        );

        // Now revoke link-a locally while offline; link-a's remaining outbox item
        // must be discarded while link-b's authorized delivery succeeds.
        w.execute(
            "UPDATE guardian_links SET status = 'revoked' WHERE id = 'link-a'",
            [],
        )
        .unwrap();
        let second_id = &ids_a[1];
        assert_eq!(
            evaluate_outbox_delivery_auth(w, second_id).unwrap(),
            DeliveryAuthCheck::DiscardRevoked
        );
        assert!(prepare_outbox_request(w, second_id).unwrap().is_none());
        let discarded_row = list_outbox(w, Some("link-a"))
            .unwrap()
            .into_iter()
            .find(|r| r.id == *second_id)
            .unwrap();
        assert_eq!(discarded_row.status, "discarded");

        // Adult B's delivery still succeeds cleanly!
        let ids_b = pending_outbox_ids_for_link(w, "link-b").unwrap();
        assert!(!ids_b.is_empty());
        for id in ids_b {
            let (_, req_b) = prepare_outbox_request(w, &id)
                .unwrap()
                .expect("Adult B remains authorized");
            let resp_b = handle_guardian_request(b, "child-peer", &req_b);
            assert!(matches!(resp_b, GuardianResponse::Merged { .. }));
            record_outbox_delivery_result(w, &id, &resp_b).unwrap();
        }
        assert!(list_activity_items(b, "link-b").unwrap().len() >= 2);
    }

    #[test]
    fn one_time_share_routes_only_to_selected_adult_with_zero_trace_for_other_adult() {
        let ward_db = test_db();
        let adult_a_db = test_db();
        let adult_b_db = test_db();
        let w = ward_db.conn();
        let a = adult_a_db.conn();
        let b = adult_b_db.conn();
        let key_a = [31u8; 32];
        let key_b = [32u8; 32];

        seed_identity(w, Some("2014-04-10"), "active");
        seed_identity(a, None, "active");
        seed_identity(b, None, "active");
        w.execute(
            "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status, linked_from) \
             VALUES ('link-a', 'ward', 'did:key:zAdultA', 'Adult A', ?1, 'active', '2026-06-01T00:00:00Z'), \
                    ('link-b', 'ward', 'did:key:zAdultB', 'Adult B', ?2, 'active', '2026-06-01T00:00:00Z')",
            rusqlite::params![&key_a[..], &key_b[..]],
        )
        .unwrap();
        seed_guardian_link(a, "link-a", "guardian", key_a);
        seed_guardian_link(b, "link-b", "guardian", key_b);

        let input = OneTimeShareInput {
            recipient_link_ids: vec!["link-a".into()],
            item_kind: "drawing".into(),
            source_id: Some("draw-leaf-1".into()),
            title: "Leaf sketch".into(),
            summary: "Drawing of oak leaf veins".into(),
            learner_words: Some("Let me try the labels first".into()),
            help_style: Some("let_me_try_first".into()),
            attachment_cid: Some("bafy-leaf-cid".into()),
        };

        let preview = preview_one_time_share(w, &input).unwrap();
        assert_eq!(preview.recipients.len(), 1);
        assert_eq!(preview.recipients[0].link_id, "link-a");
        assert_eq!(preview.excluded_recipients.len(), 1);
        assert_eq!(preview.excluded_recipients[0].link_id, "link-b");

        let shares = create_one_time_share_at(w, &input, "2026-06-08T14:00:00Z").unwrap();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0].link_id, "link-a");
        assert_eq!(shares[0].delivery_status, "waiting_for_connection");

        // Zero trace on link-b's shares, outbox, or payload.
        assert!(list_shares(w, Some("link-b")).unwrap().is_empty());
        assert!(list_outbox(w, Some("link-b")).unwrap().is_empty());
        let payload_b = build_recipient_payload(w, "link-b").unwrap();
        assert!(
            !serde_json::to_string(&payload_b)
                .unwrap()
                .contains("Leaf sketch"),
            "Adult B's payload must have zero trace of Adult A's selective share"
        );

        // Deliver share to Adult A and retry to verify idempotency.
        let outbox_ids = pending_outbox_ids_for_link(w, "link-a").unwrap();
        assert_eq!(outbox_ids.len(), 1);
        let (_, req) = prepare_outbox_request(w, &outbox_ids[0]).unwrap().unwrap();
        let resp1 = handle_guardian_request(a, "child-peer", &req);
        assert!(
            matches!(resp1, GuardianResponse::Merged { rows: 1 }),
            "{resp1:?}"
        );
        let resp2 = handle_guardian_request(a, "child-peer", &req);
        assert!(
            matches!(resp2, GuardianResponse::Merged { rows: 0 }),
            "{resp2:?}"
        );
        record_outbox_delivery_result(w, &outbox_ids[0], &resp1).unwrap();

        let delivered_shares = list_shares(w, Some("link-a")).unwrap();
        assert_eq!(delivered_shares[0].delivery_status, "delivered");

        let items_a = list_activity_items(a, "link-a").unwrap();
        assert_eq!(items_a.len(), 1);
        assert_eq!(items_a[0].item_kind, "share_item");
        assert_eq!(items_a[0].evidence_level, "shared_item");
        assert_eq!(items_a[0].title, "Leaf sketch");
        assert_eq!(
            items_a[0]
                .data
                .get("learner_words")
                .and_then(|v| v.as_str()),
            Some("Let me try the labels first")
        );
        assert!(list_activity_items(b, "link-b").unwrap().is_empty());

        // Revoked link refuses ShareItem.
        a.execute(
            "UPDATE guardian_links SET status = 'revoked' WHERE id = 'link-a'",
            [],
        )
        .unwrap();
        let revoked_resp = handle_guardian_request(a, "child-peer", &req);
        assert!(matches!(revoked_resp, GuardianResponse::Unauthorized));
    }

    #[test]
    fn an_authenticated_completed_guardian_link_records_the_ward_inbox_once() {
        use crate::credentials::{IssueCredentialRequest, Issuer};
        use crate::domain::vc::{Claim, CredentialType, RoleClaim};
        let guardian_db = test_db();
        let ward_db = test_db();
        seed_identity(ward_db.conn(), Some("2012-01-01"), "pending_guardian");
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let guardian = crate::crypto::did::test_did(&key);
        let ward_key = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
        let ward = crate::crypto::did::test_did(&ward_key);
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
        assert!(matches!(
            handle_guardian_request(ward_db.conn(), "parent-peer", &request),
            GuardianResponse::Acknowledged { .. }
        ));
        let offer = pending_offers(ward_db.conn()).unwrap().remove(0);
        decide_offer(ward_db.conn(), &offer.id, true).unwrap();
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
            GuardianResponse::Linked {
                notification: None,
                ..
            }
        ));
        assert!(crate::notifications::list(ward_db.conn(), None, false)
            .unwrap()
            .is_empty());
        assert!(crate::notifications::list(guardian_db.conn(), None, false)
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn legacy_and_sanitized_peers_cannot_request_each_others_snapshots() {
        use libp2p::request_response::{cbor::codec::Codec, Codec as _};

        #[derive(serde::Serialize, serde::Deserialize)]
        enum Legacy {
            Link {
                link_id: String,
                code_hash: String,
                guardian_did: String,
                guardian_stake_address: String,
                guardian_display_name: Option<String>,
                guardian_vc_json: String,
            },
            ActivityPull {
                link_id: String,
                sealed_marker: Vec<u8>,
            },
        }
        let requests = [
            GuardianRequest::Link {
                link_id: "family".into(),
                code_hash: "invite".into(),
                guardian_did: "adult".into(),
                guardian_stake_address: "stake".into(),
                guardian_display_name: None,
                guardian_vc_json: "{}".into(),
            },
            GuardianRequest::ActivityPull {
                link_id: "family".into(),
                sealed_marker: vec![],
            },
        ];
        let protocol = crate::p2p::protocols::WireProtocols::active()
            .guardian
            .clone();
        let mut current = Codec::<GuardianRequest, ()>::default();
        let mut legacy = Codec::<Legacy, ()>::default();
        for req in requests {
            let mut wire = Vec::new();
            current
                .write_request(&protocol, &mut wire, req)
                .await
                .unwrap();
            assert!(legacy
                .read_request(&protocol, &mut wire.as_slice())
                .await
                .is_err());
        }
        let old = [
            Legacy::Link {
                link_id: "family".into(),
                code_hash: "invite".into(),
                guardian_did: "adult".into(),
                guardian_stake_address: "stake".into(),
                guardian_display_name: None,
                guardian_vc_json: "{}".into(),
            },
            Legacy::ActivityPull {
                link_id: "family".into(),
                sealed_marker: vec![],
            },
        ];
        for req in old {
            let mut wire = Vec::new();
            legacy
                .write_request(&protocol, &mut wire, req)
                .await
                .unwrap();
            assert!(current
                .read_request(&protocol, &mut wire.as_slice())
                .await
                .is_err());
        }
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

        let req = GuardianRequest::ActivityPush {
            link_id: "does-not-exist".into(),
            sealed: vec![1, 2, 3],
        };
        assert!(matches!(
            handle_guardian_request(db.conn(), "12D3KooWChild", &req),
            GuardianResponse::Unauthorized
        ));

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
    fn push_merges_lww_items_idempotently() {
        let db = test_db();
        seed_identity(db.conn(), None, "active");
        let key = [4u8; 32];
        seed_guardian_link(db.conn(), "l1", "guardian", key);

        let payload = GuardianActivityPayload {
            resume_from: None,
            child_did: "did:key:zChild".into(),
            display_name: Some("Ada".into()),
            birthdate: Some("2012-05-01".into()),
            items: vec![SanitizedActivityItem {
                idempotency_key: "enrollment:en1".into(),
                item_kind: "enrollment".into(),
                source_entity_id: "en1".into(),
                title: "Algebra".into(),
                summary: "active".into(),
                evidence_level: "summary".into(),
                data: serde_json::json!({"id": "en1", "course_id": "c1", "status": "active"}),
                occurred_at: "2026-07-01T00:00:00Z".into(),
            }],
        };
        let sealed = seal(&key, &payload).unwrap();
        let resp = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed: sealed.clone(),
            },
        );
        assert!(matches!(resp, GuardianResponse::Merged { rows: 1 }));

        // Exact retry produces zero duplicates (one visible item).
        let retry_resp = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed,
            },
        );
        assert!(matches!(retry_resp, GuardianResponse::Merged { rows: 0 }));

        // Older item does not clobber newer.
        let older = GuardianActivityPayload {
            items: vec![SanitizedActivityItem {
                idempotency_key: "enrollment:en1".into(),
                item_kind: "enrollment".into(),
                source_entity_id: "en1".into(),
                title: "Algebra".into(),
                summary: "stale".into(),
                evidence_level: "summary".into(),
                data: serde_json::json!({"id": "en1", "status": "stale"}),
                occurred_at: "2020-01-01T00:00:00Z".into(),
            }],
            ..payload.clone()
        };
        let _ = handle_guardian_request(
            db.conn(),
            "12D3KooWChild",
            &GuardianRequest::ActivityPush {
                link_id: "l1".into(),
                sealed: seal(&key, &older).unwrap(),
            },
        );
        let stored = list_activity_items(db.conn(), "l1").unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].summary, "active", "older write must not win");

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
    fn failed_push_rolls_back_all_activity_items() {
        let db = test_db();
        seed_identity(db.conn(), None, "active");
        let key = [4u8; 32];
        seed_guardian_link(db.conn(), "l1", "guardian", key);
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_second_guardian_item \
                 BEFORE INSERT ON guardian_activity_items \
                 WHEN NEW.source_entity_id = 'en2' \
                 BEGIN SELECT RAISE(FAIL, 'injected guardian item failure'); END;",
            )
            .unwrap();

        let mk = |id: &str| SanitizedActivityItem {
            idempotency_key: format!("enrollment:{id}"),
            item_kind: "enrollment".into(),
            source_entity_id: id.into(),
            title: "Course".into(),
            summary: "active".into(),
            evidence_level: "summary".into(),
            data: serde_json::json!({"id": id, "status": "active"}),
            occurred_at: "2026-07-01T00:00:00Z".into(),
        };
        let payload = GuardianActivityPayload {
            resume_from: None,
            child_did: "did:key:zChild".into(),
            display_name: Some("Ada".into()),
            birthdate: None,
            items: vec![mk("en1"), mk("en2")],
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
                "SELECT COUNT(*) FROM guardian_activity_items WHERE link_id = 'l1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, 0, "a partially applied payload must roll back");
    }

    #[test]
    fn pull_returns_sealed_sanitized_payload_openable_with_link_key() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [5u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address, updated_at) \
                 VALUES ('c1', 'C', 'stake_x', '2026-06-01T00:00:00Z')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id, status, enrolled_at, updated_at) \
                 VALUES ('en1', 'c1', 'active', '2026-06-01T00:00:00Z', '2026-06-01T00:00:00Z')",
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
        assert!(snapshot
            .items
            .iter()
            .any(|i| i.item_kind == "enrollment" && i.source_entity_id == "en1"));
    }

    #[test]
    fn revoke_requires_key_possession_and_regates_minor_ward() {
        let db = test_db();
        seed_identity(db.conn(), Some("2012-01-01"), "active");
        let key = [6u8; 32];
        seed_guardian_link(db.conn(), "l1", "ward", key);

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
