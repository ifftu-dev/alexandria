//! Interview invitations and offers addressed to this identity.
//!
//! The learner polls each configured directory with the same signed GET proof
//! the assessment exchange uses, and answers with a message signed by the
//! key that owns their DID: the whole invitation (or offer), the decision,
//! and a short validity window. The wire contract is mirrored byte for byte
//! in Alexandria Cloud (`src/hiring.rs`): `FORMAT || 0x00 || JCS(response)`.
//!
//! Every answer is also kept locally in `hiring_responses`, so the learner
//! can see what they accepted, when, and where to turn up — the directory's
//! copy is the organisation's record, this is theirs.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::cloud::client;
use crate::commands::exchange::{directory, response_json};
use crate::commands::holder_pull::{Directory, Problem, PullResult};
use crate::credentials::Issuer;
use crate::crypto::did::{Did, IdentityPublicKeys};
use crate::db::executor::DatabaseWorkload;
use crate::org_trust::{self, OrgCheck};
use crate::outbound::{self, Counterparty, Permit, Purpose};
use crate::profile::scope::ProfileState as State;
use crate::AppState;
use alexandria_verify::org::OrgProof;
use alexandria_verify::vc::sign::HybridSigningKey;

pub const FORMAT: &str = "alexandria-hiring-response/2";
pub const RESPONSE_LIFETIME_SECS: i64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InterviewInvite {
    pub id: String,
    pub audience: String,
    pub nonce: String,
    pub organization: String,
    pub subject_did: String,
    pub role_label: String,
    pub message: String,
    pub mode: String,
    pub proposed_slots: Vec<i64>,
    pub meeting_url: Option<String>,
    pub run_id: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
    /// The organisation asks the candidate to run the integrity check during
    /// an interview held in Alexandria. Absent from the signed bytes when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub integrity_check: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InterviewResponse {
    pub format: String,
    pub invite: InterviewInvite,
    pub decision: String,
    pub chosen_slot: Option<i64>,
    pub note: Option<String>,
    /// Optional on declines. Giving a reason requires a non-blank note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decline_reason: Option<DeclineReason>,
    pub issued_at: i64,
    pub expires_at: i64,
}

/// A machine-readable reason on a declined invitation. Unknown values are
/// refused when the response is read.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeclineReason {
    /// "None of these work": the candidate is interested but can make none
    /// of the proposed times, and says which others might suit in the note.
    NoTimeWorks,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignedInterviewResponse {
    pub response: InterviewResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_did_document: Option<String>,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub id: String,
    pub audience: String,
    pub nonce: String,
    pub organization: String,
    pub subject_did: String,
    pub interview_id: String,
    pub role_label: String,
    pub terms: String,
    pub start_date: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OfferResponse {
    pub format: String,
    pub offer: Offer,
    pub decision: String,
    pub note: Option<String>,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignedOfferResponse {
    pub response: OfferResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_did_document: Option<String>,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectoryInterview {
    pub directory_url: String,
    pub invite: InterviewInvite,
    #[serde(rename = "orgProof")]
    pub org_proof: Option<OrgProof>,
    pub org: OrgCheck,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectoryOffer {
    pub directory_url: String,
    pub offer: Offer,
    #[serde(rename = "orgProof")]
    pub org_proof: Option<OrgProof>,
    pub org: OrgCheck,
}

/// An invitation as Cloud serves it, with the organisation's proof.
#[derive(Debug, Clone, Deserialize)]
struct InviteEnvelope {
    invite: InterviewInvite,
    #[serde(rename = "orgProof")]
    org_proof: Option<OrgProof>,
}

#[derive(Debug, Clone, Deserialize)]
struct OfferEnvelope {
    offer: Offer,
    #[serde(rename = "orgProof")]
    org_proof: Option<OrgProof>,
}

/// What the learner keeps: the answer they signed, and where it went.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HiringRecord {
    pub id: String,
    /// `interview` or `offer`.
    pub kind: String,
    pub directory_url: String,
    pub organization: String,
    pub role_label: String,
    pub decision: String,
    pub chosen_slot: Option<i64>,
    pub meeting_url: Option<String>,
    pub responded_at: String,
    pub payload_json: String,
}

pub fn signing_bytes<T: Serialize>(message: &T) -> Result<Vec<u8>, String> {
    signing_bytes_as(FORMAT, message)
}

/// `format || 0x00 || JCS(message)`, so a signature over one kind of message
/// never verifies as another.
pub fn signing_bytes_as<T: Serialize>(format: &str, message: &T) -> Result<Vec<u8>, String> {
    let mut bytes = format.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend(serde_json_canonicalizer::to_vec(message).map_err(|e| e.to_string())?);
    if bytes.len() > 64 * 1024 {
        return Err("hiring response exceeds 64 KiB".into());
    }
    Ok(bytes)
}

fn sign<T: Serialize>(message: &T, key: &SigningKey) -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(key.sign(&signing_bytes(message)?).to_bytes()))
}

fn check_signature<T: Serialize>(
    message: &T,
    signature: &str,
    did: &str,
    did_document: Option<&str>,
) -> Result<(), String> {
    let key = IdentityPublicKeys::resolve_from_did_or_doc(&Did(did.to_string()), did_document)
        .map_err(|e| e.to_string())?
        .ed25519;
    let signature = Signature::from_slice(
        &URL_SAFE_NO_PAD
            .decode(signature)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    key.verify(&signing_bytes(message)?, &signature)
        .map_err(|_| "invalid holder signature".to_string())
}

fn check_request(
    audience: &str,
    nonce: &str,
    subject: &str,
    expires: i64,
    did: &str,
    now: i64,
) -> Result<(), String> {
    if subject != did {
        return Err("this request belongs to another identity".into());
    }
    if audience.is_empty() || nonce.is_empty() {
        return Err("request is not bound to an organisation".into());
    }
    if expires <= now {
        return Err("request has expired".into());
    }
    Ok(())
}

fn check_decision(decision: &str) -> Result<(), String> {
    match decision {
        "accept" | "decline" => Ok(()),
        _ => Err("decision must be accept or decline".into()),
    }
}

/// Build and sign the learner's answer to an invitation. Pure: the caller
/// supplies the key and the clock, which is what makes it testable.
pub fn sign_interview_response(
    invite: InterviewInvite,
    decision: &str,
    chosen_slot: Option<i64>,
    note: Option<String>,
    decline_reason: Option<DeclineReason>,
    key: &HybridSigningKey,
    now: i64,
) -> Result<SignedInterviewResponse, String> {
    let did = key.short_did();
    check_request(
        &invite.audience,
        &invite.nonce,
        &invite.subject_did,
        invite.expires_at,
        did.as_str(),
        now,
    )?;
    check_decision(decision)?;
    match (decision, chosen_slot) {
        ("accept", Some(slot)) if invite.proposed_slots.contains(&slot) => {}
        ("accept", _) => return Err("choose one of the proposed times to accept".into()),
        ("decline", None) => {}
        ("decline", Some(_)) => return Err("a declined invitation has no time".into()),
        _ => unreachable!("decision already validated"),
    }
    let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.len() > 2000) {
        return Err("note is limited to 2000 characters".into());
    }
    if decline_reason.is_some() {
        if decision != "decline" {
            return Err("an accepted invitation has no decline reason".into());
        }
        if note.is_none() {
            return Err("asking for other times requires a note".into());
        }
    }
    let response = InterviewResponse {
        format: FORMAT.into(),
        invite,
        decision: decision.into(),
        chosen_slot,
        note,
        decline_reason,
        issued_at: now,
        expires_at: now + RESPONSE_LIFETIME_SECS,
    };
    let signature = sign(&response, key.ed25519())?;
    let signed = SignedInterviewResponse {
        response,
        signer_did_document: Some(key.long_did().as_str().to_string()),
        signature,
    };
    check_signature(
        &signed.response,
        &signed.signature,
        did.as_str(),
        signed.signer_did_document.as_deref(),
    )?;
    Ok(signed)
}

pub fn sign_offer_response(
    offer: Offer,
    decision: &str,
    note: Option<String>,
    key: &HybridSigningKey,
    did: &str,
    now: i64,
) -> Result<SignedOfferResponse, String> {
    check_request(
        &offer.audience,
        &offer.nonce,
        &offer.subject_did,
        offer.expires_at,
        did,
        now,
    )?;
    check_decision(decision)?;
    let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.len() > 2000) {
        return Err("note is limited to 2000 characters".into());
    }
    let response = OfferResponse {
        format: FORMAT.into(),
        offer,
        decision: decision.into(),
        note,
        issued_at: now,
        expires_at: now + RESPONSE_LIFETIME_SECS,
    };
    let signature = sign(&response, key.ed25519())?;
    let signed = SignedOfferResponse {
        response,
        signer_did_document: Some(key.long_did().as_str().to_string()),
        signature,
    };
    check_signature(
        &signed.response,
        &signed.signature,
        did,
        signed.signer_did_document.as_deref(),
    )?;
    Ok(signed)
}

async fn signed_get<T: serde::de::DeserializeOwned>(
    state: &State<'_, AppState>,
    permit: &Permit,
    dir: &Directory,
    path: &str,
) -> Result<Vec<T>, String> {
    let holder = crate::cloud::Holder::from(
        Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?,
    );
    let response = holder
        .sign(
            client(permit)?.get(format!("{}{path}", dir.url.trim_end_matches('/'))),
            "GET",
            path,
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    serde_json::from_value(response_json(response).await?).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn hiring_interviews(
    state: State<'_, AppState>,
) -> Result<PullResult<DirectoryInterview>, String> {
    let permit = outbound::permit_for(&state, Purpose::Opportunities).await?;
    let did = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .did()
        .clone();
    let path = format!("/api/interviews/for/{}", did.as_str());
    let dirs = super::holder_pull::directories(&state).await?;
    let mut items = Vec::new();
    let mut problems = Vec::new();
    for dir in dirs {
        match async {
            let resolved = directory(&state, &dir.url).await?;
            signed_get::<InviteEnvelope>(&state, &permit, &resolved, &path).await
        }
        .await
        {
            Ok(found) => {
                for envelope in found.into_iter().filter(|e| {
                    e.invite.subject_did == did.as_str()
                        && e.invite.expires_at > chrono::Utc::now().timestamp()
                }) {
                    let org = org_trust::check_item(
                        &state,
                        &envelope.invite,
                        envelope.org_proof.as_ref(),
                    )
                    .await;
                    items.push(DirectoryInterview {
                        directory_url: dir.url.clone(),
                        invite: envelope.invite,
                        org_proof: envelope.org_proof,
                        org,
                    });
                }
            }
            Err(detail) => problems.push(Problem {
                directory: dir.name,
                detail,
            }),
        }
    }
    Ok(PullResult { items, problems })
}

#[tauri::command]
pub async fn hiring_offers(
    state: State<'_, AppState>,
) -> Result<PullResult<DirectoryOffer>, String> {
    let permit = outbound::permit_for(&state, Purpose::Opportunities).await?;
    let did = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .did()
        .clone();
    let path = format!("/api/offers/for/{}", did.as_str());
    let dirs = super::holder_pull::directories(&state).await?;
    let mut items = Vec::new();
    let mut problems = Vec::new();
    for dir in dirs {
        match async {
            let resolved = directory(&state, &dir.url).await?;
            signed_get::<OfferEnvelope>(&state, &permit, &resolved, &path).await
        }
        .await
        {
            Ok(found) => {
                for envelope in found.into_iter().filter(|e| {
                    e.offer.subject_did == did.as_str()
                        && e.offer.expires_at > chrono::Utc::now().timestamp()
                }) {
                    let org =
                        org_trust::check_item(&state, &envelope.offer, envelope.org_proof.as_ref())
                            .await;
                    items.push(DirectoryOffer {
                        directory_url: dir.url.clone(),
                        offer: envelope.offer,
                        org_proof: envelope.org_proof,
                        org,
                    });
                }
            }
            Err(detail) => problems.push(Problem {
                directory: dir.name,
                detail,
            }),
        }
    }
    Ok(PullResult { items, problems })
}

/// Keep an answer with the domain the organisation proved, which a later
/// step of the same interview is decided on.
fn store_record(
    conn: &rusqlite::Connection,
    record: &HiringRecord,
    org_domain: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO hiring_responses (id,kind,directory_url,organization,role_label,decision,chosen_slot,meeting_url,responded_at,payload_json,org_domain) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            record.id, record.kind, record.directory_url, record.organization, record.role_label,
            record.decision, record.chosen_slot, record.meeting_url, record.responded_at, record.payload_json, org_domain
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[allow(clippy::too_many_arguments)] // Keep the IPC fields individually addressable.
#[tauri::command]
pub async fn hiring_interview_respond(
    state: State<'_, AppState>,
    directory_url: String,
    invite: InterviewInvite,
    org_proof: Option<OrgProof>,
    decision: String,
    chosen_slot: Option<i64>,
    note: Option<String>,
    decline_reason: Option<DeclineReason>,
) -> Result<serde_json::Value, String> {
    let dir = directory(&state, &directory_url).await?;
    let org = org_trust::check_item(&state, &invite, org_proof.as_ref()).await;
    let to = Counterparty::organisation(&dir.url, org.domain.clone(), &invite.organization);
    org.require()?;
    let permit = outbound::permit_for(&state, Purpose::HiringReply(to)).await?;
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let signed = sign_interview_response(
        invite,
        &decision,
        chosen_slot,
        note,
        decline_reason,
        issuer.signing_keys(),
        chrono::Utc::now().timestamp(),
    )?;
    let id = uuid::Uuid::parse_str(&signed.response.invite.id).map_err(|e| e.to_string())?;
    if !state.profile_lease().is_current() {
        return Err("profile changed".into());
    }
    let response = client(&permit)?
        .post(format!(
            "{}/api/interviews/{id}/respond",
            dir.url.trim_end_matches('/')
        ))
        .json(&signed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let receipt = response_json(response).await?;
    let record = HiringRecord {
        id: signed.response.invite.id.clone(),
        kind: "interview".into(),
        directory_url: dir.url.clone(),
        organization: signed.response.invite.organization.clone(),
        role_label: signed.response.invite.role_label.clone(),
        decision: signed.response.decision.clone(),
        chosen_slot: signed.response.chosen_slot,
        meeting_url: signed.response.invite.meeting_url.clone(),
        responded_at: crate::clock::now_rfc3339(),
        payload_json: serde_json::to_string(&signed).map_err(|e| e.to_string())?,
    };
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.record",
            move |db| store_record(db.conn(), &record, org.domain.as_deref()),
        )
        .await?;
    Ok(receipt)
}

#[tauri::command]
pub async fn hiring_offer_respond(
    state: State<'_, AppState>,
    directory_url: String,
    offer: Offer,
    org_proof: Option<OrgProof>,
    decision: String,
    note: Option<String>,
) -> Result<serde_json::Value, String> {
    let dir = directory(&state, &directory_url).await?;
    let org = org_trust::check_item(&state, &offer, org_proof.as_ref()).await;
    let to = Counterparty::organisation(&dir.url, org.domain.clone(), &offer.organization);
    org.require()?;
    let permit = outbound::permit_for(&state, Purpose::HiringReply(to)).await?;
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let signed = sign_offer_response(
        offer,
        &decision,
        note,
        &key,
        did.as_str(),
        chrono::Utc::now().timestamp(),
    )?;
    let id = uuid::Uuid::parse_str(&signed.response.offer.id).map_err(|e| e.to_string())?;
    if !state.profile_lease().is_current() {
        return Err("profile changed".into());
    }
    let response = client(&permit)?
        .post(format!(
            "{}/api/offers/{id}/respond",
            dir.url.trim_end_matches('/')
        ))
        .json(&signed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let receipt = response_json(response).await?;
    let record = HiringRecord {
        id: signed.response.offer.id.clone(),
        kind: "offer".into(),
        directory_url: dir.url.clone(),
        organization: signed.response.offer.organization.clone(),
        role_label: signed.response.offer.role_label.clone(),
        decision: signed.response.decision.clone(),
        chosen_slot: None,
        meeting_url: None,
        responded_at: crate::clock::now_rfc3339(),
        payload_json: serde_json::to_string(&signed).map_err(|e| e.to_string())?,
    };
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.record",
            move |db| store_record(db.conn(), &record, org.domain.as_deref()),
        )
        .await?;
    Ok(receipt)
}

/// The Cloud origin to ask for an interview's room: the one that sent the
/// newest notification for that room, else this profile's configured Cloud.
fn interview_room_origin(
    conn: &rusqlite::Connection,
    interview_id: &str,
) -> Result<String, String> {
    use rusqlite::OptionalExtension;
    let sent_by: Option<String> = conn
        .query_row(
            "SELECT json_extract(payload_json, '$.cloud_origin') FROM notifications \
             WHERE route=?1 AND json_extract(payload_json, '$.cloud_origin') IS NOT NULL \
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [crate::notifications::interview_room_route(interview_id)],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    sent_by
        .or_else(|| crate::cloud::origin(conn))
        .ok_or_else(|| "configure a Cloud service before joining".to_string())
}

/// The room for an accepted interview held in Alexandria, once the panel has
/// opened it. Asked with the learner's own proof, so only the candidate the
/// interview is for can learn the ticket.
#[tauri::command]
pub async fn hiring_interview_room(
    state: State<'_, AppState>,
    directory_url: String,
    interview_id: String,
) -> Result<serde_json::Value, String> {
    let permit = outbound::permit_for(&state, Purpose::Opportunities).await?;
    // Notification destinations carry no remote origin. Resolve the origin
    // from this profile's authenticated discovery before falling back to its
    // configured service. The directory guard below still authorizes contact.
    let address = if directory_url.is_empty() {
        let id = interview_id.clone();
        state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "interview.room.origin",
                move |db| interview_room_origin(db.conn(), &id),
            )
            .await?
    } else {
        directory_url
    };
    let dir = directory(&state, &address).await?;
    let id = uuid::Uuid::parse_str(&interview_id).map_err(|e| e.to_string())?;
    let holder = crate::cloud::Holder::from(
        Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?,
    );
    let path = format!("/api/interviews/{id}/room");
    let response = holder
        .sign(
            client(&permit)?.get(format!("{}{path}", dir.url.trim_end_matches('/'))),
            "GET",
            &path,
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let mut room = response_json(response).await?;
    room["directoryUrl"] = serde_json::Value::String(dir.url);
    Ok(room)
}

// ── The candidate's integrity check ─────────────────────────────────────

/// What the app signs when it hands an organisation the result of the
/// integrity check the candidate ran during an interview held in Alexandria.
/// Mirrored in Alexandria Cloud (`src/hiring.rs`).
pub const INTEGRITY_FORMAT: &str = "alexandria-interview-integrity/2";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IntegrityFlag {
    pub flag: String,
    pub severity: String,
    pub count: u32,
}

/// Derived values only. There is no field for video, audio, keystrokes,
/// screenshots or what else was running, and Cloud refuses unknown fields.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IntegrityReport {
    pub format: String,
    pub invite: InterviewInvite,
    /// `clear` or `flagged`.
    pub outcome: String,
    /// 0–100.
    pub score: Option<u8>,
    pub started_at: i64,
    pub ended_at: i64,
    pub snapshots: u32,
    pub camera: bool,
    pub camera_coverage: u8,
    pub flags: Vec<IntegrityFlag>,
    pub commitment_root: Option<String>,
    /// `local`, `device_attested` (the device the check ran on proved
    /// itself) or `companion_attested` (a paired attested phone was present;
    /// nothing is claimed about the desktop).
    pub assurance_level: String,
    /// `live` when the panel marked a live segment done during the call,
    /// otherwise `none`. An interview check has no other rung.
    pub verification_rung: String,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignedIntegrityReport {
    pub report: IntegrityReport,
    /// The long-form `did:peer:4` of the interview's subject, whose
    /// `#key-ed25519` made `signature`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_did_document: Option<String>,
    pub signature: String,
}

/// One finished Sentinel session, as stored.
#[derive(Debug, Clone)]
pub struct CheckRun {
    pub purpose: String,
    pub status: String,
    pub integrity_score: Option<f64>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub commitment_root: Option<String>,
    /// `local`, `device_attested` (a mobile device's own attestation) or
    /// `companion_attested` (a desktop paired with an attested phone).
    pub assurance_level: String,
    /// `live` or `none`, from the session's verification results.
    pub verification_rung: String,
    /// Per snapshot: whether the camera was in use, and the flags it raised.
    pub snapshots: Vec<(bool, Vec<String>)>,
}

/// SQLite's `datetime('now')`, which is UTC.
fn sqlite_time(text: &str) -> Result<i64, String> {
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .map(|t| t.and_utc().timestamp())
        .map_err(|_| format!("unreadable time {text:?}"))
}

/// Turn a finished interview-purpose session into the result the
/// organisation sees. Pure: the caller supplies the clock.
pub fn build_integrity_report(
    invite: InterviewInvite,
    run: &CheckRun,
    now: i64,
) -> Result<IntegrityReport, String> {
    if !invite.integrity_check {
        return Err("this interview did not ask for an integrity check".into());
    }
    // Sentinel sees only the device it runs on. In a video call, a phone call
    // or a room, that device is not where the interview happens, so the
    // check vouches for nothing unless an attested phone was there.
    if invite.mode != "alexandria"
        && !crate::sentinel::attestation::attested_phone_present(&run.assurance_level)
    {
        return Err(
            "an interview held by video call, phone or in person carries no Sentinel \
             assurance unless a paired attested phone was present"
                .into(),
        );
    }
    if run.purpose != "interview" {
        return Err("that check was not run for an interview".into());
    }
    let ended = run
        .ended_at
        .as_deref()
        .ok_or("the check is still running")?;
    let started_at = sqlite_time(&run.started_at)?;
    let ended_at = sqlite_time(ended)?;
    if started_at < invite.created_at {
        return Err("that check ran before this interview existed".into());
    }

    let mut counts: std::collections::BTreeMap<String, u32> = Default::default();
    let mut with_camera = 0usize;
    for (camera, flags) in &run.snapshots {
        with_camera += usize::from(*camera);
        let mut seen = std::collections::HashSet::new();
        for flag in flags {
            // Only the app's own flag vocabulary, counted once per snapshot.
            let word = !flag.is_empty()
                && flag.len() <= 64
                && flag
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if word && seen.insert(flag.as_str()) {
                *counts.entry(flag.clone()).or_default() += 1;
            }
        }
    }
    let flags: Vec<IntegrityFlag> = counts
        .into_iter()
        .take(64)
        .map(|(flag, count)| IntegrityFlag {
            severity: crate::sentinel::snapshots::flag_severity(&flag)
                .as_str()
                .into(),
            flag,
            count,
        })
        .collect();
    let serious = flags.iter().any(|f| f.severity != "info");
    let score = run
        .integrity_score
        .filter(|s| s.is_finite())
        .map(|s| (s.clamp(0.0, 1.0) * 100.0).round() as u8);
    let flagged = serious
        || score.is_some_and(|s| s < 40)
        || matches!(run.status.as_str(), "review" | "flagged" | "suspended");
    let total = run.snapshots.len();
    let camera = with_camera > 0;
    let camera_coverage = if total == 0 {
        0
    } else {
        ((with_camera * 100 + total / 2) / total) as u8
    };
    let commitment_root = run
        .commitment_root
        .clone()
        .filter(|r| !r.is_empty() && r.len() <= 128 && r.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok(IntegrityReport {
        format: INTEGRITY_FORMAT.into(),
        invite,
        outcome: if flagged { "flagged" } else { "clear" }.into(),
        score,
        started_at,
        ended_at,
        snapshots: u32::try_from(total).unwrap_or(u32::MAX),
        camera,
        camera_coverage,
        flags,
        commitment_root,
        assurance_level: run.assurance_level.clone(),
        verification_rung: run.verification_rung.clone(),
        issued_at: now,
        expires_at: now + RESPONSE_LIFETIME_SECS,
    })
}

pub fn sign_integrity_report(
    report: IntegrityReport,
    key: &HybridSigningKey,
) -> Result<SignedIntegrityReport, String> {
    if report.invite.subject_did != key.short_did().as_str() {
        return Err("this interview belongs to another identity".into());
    }
    let signature = URL_SAFE_NO_PAD.encode(
        key.ed25519()
            .sign(&signing_bytes_as(INTEGRITY_FORMAT, &report)?)
            .to_bytes(),
    );
    Ok(SignedIntegrityReport {
        report,
        signer_did_document: Some(key.long_did().as_str().to_string()),
        signature,
    })
}

fn load_check(conn: &rusqlite::Connection, session_id: &str) -> Result<CheckRun, String> {
    let mut run = conn
        .query_row(
            "SELECT purpose, status, integrity_score, started_at, ended_at, commitment_root,
                    assurance_level
             FROM integrity_sessions WHERE id = ?1",
            params![session_id],
            |r| {
                Ok(CheckRun {
                    purpose: r.get(0)?,
                    status: r.get(1)?,
                    integrity_score: r.get(2)?,
                    started_at: r.get(3)?,
                    ended_at: r.get(4)?,
                    commitment_root: r.get(5)?,
                    assurance_level: r.get(6)?,
                    verification_rung: String::new(),
                    snapshots: Vec::new(),
                })
            },
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "no such integrity check".to_string(),
            other => other.to_string(),
        })?;
    let mut stmt = conn
        .prepare(
            "SELECT camera_score IS NOT NULL, anomaly_flags FROM integrity_snapshots
             WHERE session_id = ?1 ORDER BY captured_at",
        )
        .map_err(|e| e.to_string())?;
    run.snapshots = stmt
        .query_map(params![session_id], |r| {
            let flags: Option<String> = r.get(1)?;
            Ok((
                r.get::<_, bool>(0)?,
                flags
                    .and_then(|f| serde_json::from_str(&f).ok())
                    .unwrap_or_default(),
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    run.verification_rung = crate::sentinel::surface::session_surface(
        conn,
        session_id,
        crate::sentinel::attestation::credits_attestation_signal(&run.assurance_level),
        &crate::sentinel::scoring::active_manifest(),
        None,
    )?
    .rung
    .as_str()
    .to_string();
    Ok(run)
}

/// The accepted invitation behind an interview, from the learner's own
/// record of the answer they signed.
fn accepted_invite(
    conn: &rusqlite::Connection,
    interview_id: &str,
) -> Result<(Counterparty, InterviewInvite), String> {
    let (directory_url, payload, domain): (String, String, Option<String>) = conn
        .query_row(
            "SELECT directory_url, payload_json, org_domain FROM hiring_responses
             WHERE id = ?1 AND kind = 'interview' AND decision = 'accept'",
            params![interview_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "you have not accepted this interview".into(),
            other => other.to_string(),
        })?;
    let signed: SignedInterviewResponse =
        serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    let invite = signed.response.invite;
    let from = Counterparty::organisation(&directory_url, domain, &invite.organization);
    Ok((from, invite))
}

/// One result the learner sent, as they keep it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SentIntegrityReport {
    pub integrity_session_id: String,
    pub interview_id: String,
    pub organization: String,
    pub sent_at: String,
    pub report: IntegrityReport,
}

pub fn sent_integrity_reports(
    conn: &rusqlite::Connection,
    interview_id: &str,
) -> Result<Vec<SentIntegrityReport>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT integrity_session_id, interview_id, organization, sent_at, payload_json
             FROM interview_integrity_reports WHERE interview_id = ?1 ORDER BY sent_at",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![interview_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    rows.into_iter()
        .map(|(session, interview, organization, sent_at, payload)| {
            let signed: SignedIntegrityReport =
                serde_json::from_str(&payload).map_err(|e| e.to_string())?;
            Ok(SentIntegrityReport {
                integrity_session_id: session,
                interview_id: interview,
                organization,
                sent_at,
                report: signed.report,
            })
        })
        .collect()
}

/// Verification policy recorded for a live segment: the panel's own mark.
pub const LIVE_SEGMENT_POLICY: &str = "panel";

/// A panelist marked an unscripted live segment of the interview as done,
/// while the candidate's integrity check `session_id` was running.
#[derive(Debug, Clone)]
pub struct LiveSegment<'a> {
    pub session_id: &'a str,
    pub interview_id: &'a str,
    /// The panel's id for the segment; a segment is recorded once.
    pub segment_id: &'a str,
    /// The call participant whose mark arrived, as the call reported them.
    pub marked_by: &'a str,
    pub marked_by_name: Option<&'a str>,
}

/// Record a live segment as a satisfied `interview` verification in the
/// candidate's integrity check, which is the `live` verification rung's
/// evidence. Only an accepted interview held in Alexandria qualifies: in a
/// video call, a phone call or a room, Sentinel is not where the interview
/// happens. Like every result in the check, it is the candidate's app's own
/// record, folded into the session's commitment chain.
pub fn record_live_segment(
    conn: &rusqlite::Connection,
    segment: &LiveSegment<'_>,
) -> Result<crate::sentinel::verification::VerificationResult, String> {
    use crate::sentinel::verification::{
        record_verification, session_verification_summary, NewVerification, VerificationOutcome,
        STEP_INTERVIEW,
    };
    let (_, invite) = accepted_invite(conn, segment.interview_id)?;
    if invite.mode != "alexandria" {
        return Err("only an interview held in Alexandria carries a live segment".into());
    }
    if !invite.integrity_check {
        return Err("this interview did not ask for an integrity check".into());
    }
    let purpose: String = conn
        .query_row(
            "SELECT purpose FROM integrity_sessions WHERE id = ?1",
            params![segment.session_id],
            |r| r.get(0),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "no such integrity check".to_string(),
            other => other.to_string(),
        })?;
    if purpose != "interview" {
        return Err("that check was not run for an interview".into());
    }
    let token = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !token(segment.segment_id) {
        return Err("a segment id is a short token".into());
    }
    if let Some(existing) = session_verification_summary(conn, segment.session_id)?
        .results
        .into_iter()
        .find(|r| r.step == STEP_INTERVIEW && r.subject_ref.as_deref() == Some(segment.segment_id))
    {
        return Ok(existing);
    }
    record_verification(
        conn,
        &NewVerification {
            session_id: segment.session_id,
            attempt_id: None,
            step: STEP_INTERVIEW,
            policy: LIVE_SEGMENT_POLICY,
            outcome: VerificationOutcome::Satisfied,
            reason: None,
            subject_ref: Some(segment.segment_id),
            detail: serde_json::json!({
                "interview_id": segment.interview_id,
                "segment_id": segment.segment_id,
                "marked_by": segment.marked_by,
                "marked_by_name": segment.marked_by_name,
            }),
        },
    )
}

/// The panel marked a live segment done during the interview: record it in
/// the candidate's running integrity check. Only a segment the current call
/// received signed by a member of the interview's panel is recorded, and
/// who marked it comes from that signature, never from the caller.
#[tauri::command]
pub async fn hiring_interview_live_segment(
    state: State<'_, AppState>,
    interview_id: String,
    integrity_session_id: String,
    segment_id: String,
) -> Result<crate::sentinel::verification::VerificationResult, String> {
    let (marked_by, marked_by_name) = state
        .tutoring
        .panel_live_segment(&segment_id)
        .await
        .ok_or("this live segment did not come from the interview's panel in this call")?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.live-segment",
            move |db| {
                outbound::permit(db.conn(), &Purpose::Opportunities)?;
                record_live_segment(
                    db.conn(),
                    &LiveSegment {
                        session_id: &integrity_session_id,
                        interview_id: &interview_id,
                        segment_id: &segment_id,
                        marked_by: &marked_by,
                        marked_by_name: marked_by_name.as_deref(),
                    },
                )
            },
        )
        .await
}

/// Send the organisation the result of the integrity check the learner ran
/// during an interview held in Alexandria, and keep a copy. A check already
/// sent is not sent again.
#[tauri::command]
pub async fn hiring_interview_integrity_send(
    state: State<'_, AppState>,
    interview_id: String,
    integrity_session_id: String,
) -> Result<SentIntegrityReport, String> {
    let id = uuid::Uuid::parse_str(&interview_id).map_err(|e| e.to_string())?;
    let lookup = (interview_id.clone(), integrity_session_id.clone());
    let (to, invite, run, already) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.integrity-load",
            move |db| {
                let (from, invite) = accepted_invite(db.conn(), &lookup.0)?;
                let run = load_check(db.conn(), &lookup.1)?;
                let already = sent_integrity_reports(db.conn(), &lookup.0)?
                    .into_iter()
                    .find(|r| r.integrity_session_id == lookup.1);
                Ok::<_, String>((from, invite, run, already))
            },
        )
        .await?;
    if let Some(sent) = already {
        return Ok(sent);
    }
    let directory_url = to.cloud.clone();
    let permit = outbound::permit_for(&state, Purpose::HiringReply(to)).await?;
    let dir = directory(&state, &directory_url).await?;
    let (key, _) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let report = build_integrity_report(invite, &run, chrono::Utc::now().timestamp())?;
    let signed = sign_integrity_report(report, &key)?;
    if !state.profile_lease().is_current() {
        return Err("profile changed".into());
    }
    let response = client(&permit)?
        .post(format!(
            "{}/api/interviews/{id}/integrity",
            dir.url.trim_end_matches('/')
        ))
        .json(&signed)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    response_json(response).await?;
    let sent = SentIntegrityReport {
        integrity_session_id,
        interview_id,
        organization: signed.report.invite.organization.clone(),
        sent_at: crate::clock::now_rfc3339(),
        report: signed.report.clone(),
    };
    let payload = serde_json::to_string(&signed).map_err(|e| e.to_string())?;
    let row = sent.clone();
    let cloud = dir.url.clone();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.integrity-record",
            move |db| {
                db.conn()
                    .execute(
                        "INSERT OR IGNORE INTO interview_integrity_reports
                         (integrity_session_id, interview_id, cloud_url, organization, sent_at, payload_json)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            row.integrity_session_id,
                            row.interview_id,
                            cloud,
                            row.organization,
                            row.sent_at,
                            payload
                        ],
                    )
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    Ok(sent)
}

/// The integrity results the learner has sent for one interview.
#[tauri::command]
pub async fn hiring_interview_integrity_sent(
    state: State<'_, AppState>,
    interview_id: String,
) -> Result<Vec<SentIntegrityReport>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.integrity-sent",
            move |db| {
                outbound::permit(db.conn(), &Purpose::Opportunities)?;
                sent_integrity_reports(db.conn(), &interview_id)
            },
        )
        .await
}

pub fn history(conn: &rusqlite::Connection) -> Result<Vec<HiringRecord>, String> {
    let mut stmt = conn
        .prepare("SELECT id,kind,directory_url,organization,role_label,decision,chosen_slot,meeting_url,responded_at,payload_json FROM hiring_responses ORDER BY responded_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(HiringRecord {
                id: r.get(0)?,
                kind: r.get(1)?,
                directory_url: r.get(2)?,
                organization: r.get(3)?,
                role_label: r.get(4)?,
                decision: r.get(5)?,
                chosen_slot: r.get(6)?,
                meeting_url: r.get(7)?,
                responded_at: r.get(8)?,
                payload_json: r.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn hiring_history(state: State<'_, AppState>) -> Result<Vec<HiringRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "hiring.history",
            |db| {
                outbound::permit(db.conn(), &Purpose::Opportunities)?;
                history(db.conn())
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn holder() -> (alexandria_verify::vc::sign::HybridSigningKey, String) {
        let key = crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[42; 32]));
        let did = key.short_did().as_str().to_string();
        (key, did)
    }

    /// The Cloud's cross-repo vector: an invitation as
    /// `GET /api/interviews/for/{did}` serves it, signed by a Cloud-hosted
    /// organisation's did:peer:4. Read as the app reads it, checked against
    /// the TXT record that organisation publishes.
    #[test]
    fn the_clouds_invitation_vector_verifies_against_its_domain() {
        let vector: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/did-peer-4-cloud/invitation.json"
        ))
        .unwrap();
        let envelope: InviteEnvelope = serde_json::from_value(vector.clone()).unwrap();
        let proof = envelope.org_proof.as_ref().expect("signed");
        assert!(alexandria_verify::did::is_short_peer_did_4(
            &proof.verification_method
        ));
        assert!(alexandria_verify::did::is_short_peer_did_4(
            &envelope.invite.subject_did
        ));
        let descriptor = crate::org_trust::descriptor_from_records(
            vector["domain"].as_str().unwrap(),
            &[vector["txt"].as_str().unwrap().to_string()],
        )
        .unwrap();
        let payload = serde_json::to_value(&envelope.invite).unwrap();
        let check = crate::org_trust::judge(&payload, proof, &descriptor);
        assert!(check.verified, "{check:?}");
        assert_eq!(check.name.as_deref(), Some("Cloud Vector Organisation"));

        let mut changed = envelope.invite.clone();
        changed.meeting_url = Some("https://elsewhere.example/room".into());
        let check =
            crate::org_trust::judge(&serde_json::to_value(&changed).unwrap(), proof, &descriptor);
        assert!(!check.verified);
    }

    fn invite(did: &str, now: i64) -> InterviewInvite {
        InterviewInvite {
            id: "11111111-1111-4111-8111-111111111111".into(),
            audience: "urn:alexandria:organization:test".into(),
            nonce: "nonce-1".into(),
            organization: "Alexandria Demo".into(),
            subject_did: did.into(),
            role_label: "Junior engineer".into(),
            message: "Let us talk about the assessment you completed.".into(),
            mode: "video".into(),
            proposed_slots: vec![now + 86_400, now + 2 * 86_400],
            meeting_url: Some("https://meet.example.test/room".into()),
            run_id: None,
            created_at: now - 60,
            expires_at: now + 14 * 86_400,
            integrity_check: false,
        }
    }

    fn checked(did: &str, now: i64) -> InterviewInvite {
        InterviewInvite {
            mode: "alexandria".into(),
            meeting_url: None,
            integrity_check: true,
            ..invite(did, now)
        }
    }

    /// A run that started an hour after `created`, with these snapshots.
    fn run(created: i64, status: &str, snapshots: Vec<(bool, Vec<&str>)>) -> CheckRun {
        let at = |t: i64| {
            chrono::DateTime::from_timestamp(t, 0)
                .unwrap()
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        };
        CheckRun {
            purpose: "interview".into(),
            status: status.into(),
            integrity_score: Some(0.874),
            started_at: at(created + 3600),
            ended_at: Some(at(created + 5400)),
            commitment_root: Some("ab".repeat(32)),
            assurance_level: "local".into(),
            verification_rung: "none".into(),
            snapshots: snapshots
                .into_iter()
                .map(|(c, f)| (c, f.into_iter().map(String::from).collect()))
                .collect(),
        }
    }

    fn offer(did: &str, now: i64) -> Offer {
        Offer {
            id: "22222222-2222-4222-8222-222222222222".into(),
            audience: "urn:alexandria:organization:test".into(),
            nonce: "nonce-2".into(),
            organization: "Alexandria Demo".into(),
            subject_did: did.into(),
            interview_id: "11111111-1111-4111-8111-111111111111".into(),
            role_label: "Junior engineer".into(),
            terms: "Full time, Bengaluru.".into(),
            start_date: Some("2026-11-09".into()),
            created_at: now - 60,
            expires_at: now + 14 * 86_400,
        }
    }

    /// The exact bytes Cloud verifies, so a drift on either side fails here.
    #[test]
    fn signing_bytes_are_format_nul_jcs() {
        let (key, did) = holder();
        let now = 1_800_000_000;
        let signed = sign_interview_response(
            invite(&did, now),
            "accept",
            Some(now + 86_400),
            Some("  Looking forward to it.  ".into()),
            None,
            &key,
            now,
        )
        .unwrap();
        let bytes = signing_bytes(&signed.response).unwrap();
        let prefix = format!("{FORMAT}\0");
        assert!(bytes.starts_with(prefix.as_bytes()));
        let json = std::str::from_utf8(&bytes[prefix.len()..]).unwrap();
        assert!(json.starts_with("{\"chosen_slot\":"), "{json}");
        assert_eq!(
            signed.response.note.as_deref(),
            Some("Looking forward to it.")
        );
        assert_eq!(signed.response.expires_at, now + RESPONSE_LIFETIME_SECS);
        assert_eq!(key.short_did().as_str(), did);
        check_signature(
            &signed.response,
            &signed.signature,
            &did,
            signed.signer_did_document.as_deref(),
        )
        .unwrap();
        let mut tampered = signed.clone();
        tampered.response.decision = "decline".into();
        assert_eq!(
            check_signature(
                &tampered.response,
                &tampered.signature,
                &did,
                tampered.signer_did_document.as_deref(),
            )
            .unwrap_err(),
            "invalid holder signature"
        );
    }

    #[test]
    fn the_learner_cannot_answer_for_someone_else_or_with_a_bad_slot() {
        let (key, did) = holder();
        let now = 1_800_000_000;
        let mut other = invite(&did, now);
        other.subject_did = crate::crypto::did::test_did(&SigningKey::from_bytes(&[99; 32])).0;
        assert!(
            sign_interview_response(other, "decline", None, None, None, &key, now)
                .unwrap_err()
                .contains("another identity")
        );
        let bad_slot = sign_interview_response(
            invite(&did, now),
            "accept",
            Some(now + 99),
            None,
            None,
            &key,
            now,
        )
        .unwrap_err();
        assert!(bad_slot.contains("proposed times"), "{bad_slot}");
        assert!(sign_interview_response(
            invite(&did, now),
            "decline",
            Some(now + 86_400),
            None,
            None,
            &key,
            now
        )
        .is_err());
        assert!(
            sign_interview_response(invite(&did, now), "maybe", None, None, None, &key, now)
                .is_err()
        );
        let mut expired = invite(&did, now);
        expired.expires_at = now - 1;
        assert!(sign_interview_response(expired, "decline", None, None, None, &key, now).is_err());
        let mut unbound = invite(&did, now);
        unbound.nonce.clear();
        assert!(sign_interview_response(unbound, "decline", None, None, None, &key, now).is_err());
        let fine = sign_interview_response(
            invite(&did, now),
            "decline",
            None,
            Some("   ".into()),
            None,
            &key,
            now,
        )
        .unwrap();
        assert_eq!(fine.response.note, None);
    }

    #[test]
    fn none_of_these_work_is_a_signed_decline_with_its_reason_and_note() {
        assert_eq!(FORMAT, "alexandria-hiring-response/2");
        let (key, did) = holder();
        let now = 1_800_000_000;
        let signed = sign_interview_response(
            invite(&did, now),
            "decline",
            None,
            Some("  Could we try the week after?  ".into()),
            Some(DeclineReason::NoTimeWorks),
            &key,
            now,
        )
        .unwrap();
        assert_eq!(signed.response.format, "alexandria-hiring-response/2");
        // Cloud verifies this fixed vector with its own wire types.
        assert_eq!(
            signed.signature,
            "pjMgXutKGeGhE9qDBC-JyiNxxhy7Y_JDjlrUzVyR6sU9xubxzHgzOiwkyFiYaxfoY7RQIZS_up7KQI1Mc5NYCQ"
        );
        assert_eq!(signed.response.decision, "decline");
        assert_eq!(
            signed.response.decline_reason,
            Some(DeclineReason::NoTimeWorks)
        );
        assert_eq!(
            signed.response.note.as_deref(),
            Some("Could we try the week after?")
        );
        let bytes = signing_bytes(&signed.response).unwrap();
        let json = std::str::from_utf8(&bytes[FORMAT.len() + 1..]).unwrap();
        assert!(
            json.contains("\"decline_reason\":\"no_time_works\""),
            "{json}"
        );
        check_signature(
            &signed.response,
            &signed.signature,
            &did,
            signed.signer_did_document.as_deref(),
        )
        .unwrap();

        // Ordinary decline is unchanged: no note required and decline_reason omitted.
        let ordinary =
            sign_interview_response(invite(&did, now), "decline", None, None, None, &key, now)
                .unwrap();
        assert_eq!(ordinary.response.decline_reason, None);
        let ordinary_bytes = signing_bytes(&ordinary.response).unwrap();
        let ordinary_json = std::str::from_utf8(&ordinary_bytes[FORMAT.len() + 1..]).unwrap();
        assert!(!ordinary_json.contains("decline_reason"), "{ordinary_json}");
        check_signature(
            &ordinary.response,
            &ordinary.signature,
            &did,
            ordinary.signer_did_document.as_deref(),
        )
        .unwrap();

        // Reason on an accept is refused.
        assert!(sign_interview_response(
            invite(&did, now),
            "accept",
            Some(now + 86_400),
            Some("Sounds great".into()),
            Some(DeclineReason::NoTimeWorks),
            &key,
            now,
        )
        .is_err());

        // Reason with no note or whitespace-only note is refused.
        for missing in [None, Some(String::new()), Some("   ".into())] {
            assert!(
                sign_interview_response(
                    invite(&did, now),
                    "decline",
                    None,
                    missing,
                    Some(DeclineReason::NoTimeWorks),
                    &key,
                    now,
                )
                .is_err(),
                "reason without a note must be refused"
            );
        }

        // Unknown reason value and unknown fields are refused on deserialize.
        let mut unknown_reason = serde_json::to_value(&signed.response).unwrap();
        unknown_reason["decline_reason"] = serde_json::json!("too_busy");
        assert!(serde_json::from_value::<InterviewResponse>(unknown_reason).is_err());

        let mut unknown_field = serde_json::to_value(&signed.response).unwrap();
        unknown_field["extra"] = serde_json::json!(true);
        assert!(serde_json::from_value::<InterviewResponse>(unknown_field).is_err());
    }

    #[test]
    fn offers_are_signed_the_same_way() {
        let (key, did) = holder();
        let now = 1_800_000_000;
        let signed =
            sign_offer_response(offer(&did, now), "accept", None, &key, &did, now).unwrap();
        assert_eq!(signed.response.format, FORMAT);
        check_signature(
            &signed.response,
            &signed.signature,
            &did,
            signed.signer_did_document.as_deref(),
        )
        .unwrap();
        let long = "x".repeat(2001);
        assert!(
            sign_offer_response(offer(&did, now), "accept", Some(long), &key, &did, now).is_err()
        );
        let wrong = crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[7; 32]));
        assert!(sign_offer_response(offer(&did, now), "accept", None, &wrong, &did, now).is_err());
    }

    #[test]
    fn answers_are_kept_locally_newest_first() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let record = |id: &str, kind: &str, at: &str| HiringRecord {
            id: id.into(),
            kind: kind.into(),
            directory_url: "http://127.0.0.1:8787".into(),
            organization: "Alexandria Demo".into(),
            role_label: "Junior engineer".into(),
            decision: "accept".into(),
            chosen_slot: Some(1_900_000_000),
            meeting_url: Some("https://meet.example.test/room".into()),
            responded_at: at.into(),
            payload_json: "{}".into(),
        };
        store_record(
            db.conn(),
            &record("a", "interview", "2026-10-09T10:00:00Z"),
            None,
        )
        .unwrap();
        store_record(
            db.conn(),
            &record("b", "offer", "2026-10-10T10:00:00Z"),
            None,
        )
        .unwrap();
        store_record(
            db.conn(),
            &record("a", "interview", "2026-10-11T10:00:00Z"),
            None,
        )
        .unwrap();
        let kept = history(db.conn()).unwrap();
        assert_eq!(
            kept.len(),
            2,
            "re-sending the same answer replaces, not duplicates"
        );
        assert_eq!(kept[0].id, "a");
        assert_eq!(kept[0].responded_at, "2026-10-11T10:00:00Z");
        assert_eq!(kept[1].kind, "offer");
    }

    #[test]
    fn an_integrity_result_carries_counts_not_what_was_seen() {
        let (key, did) = holder();
        let now = 1_800_000_000;
        let invite = checked(&did, now - 7200);
        let r = run(
            invite.created_at,
            "completed",
            vec![
                (true, vec!["tab_switching"]),
                (true, vec!["tab_switching", "tab_switching", "Not A Flag"]),
                (false, vec![]),
                (true, vec!["external_display"]),
            ],
        );
        let report = build_integrity_report(invite.clone(), &r, now).unwrap();
        assert_eq!(report.outcome, "clear");
        assert_eq!(report.score, Some(87));
        assert_eq!(report.snapshots, 4);
        assert!(report.camera);
        assert_eq!(report.camera_coverage, 75);
        assert_eq!(report.ended_at - report.started_at, 1800);
        assert_eq!(
            report.flags,
            vec![
                IntegrityFlag {
                    flag: "external_display".into(),
                    severity: "info".into(),
                    count: 1
                },
                IntegrityFlag {
                    flag: "tab_switching".into(),
                    severity: "info".into(),
                    count: 2
                },
            ],
            "counted once per snapshot; a word outside the vocabulary is dropped"
        );
        let signed = sign_integrity_report(report, &key).unwrap();
        let bytes = signing_bytes_as(INTEGRITY_FORMAT, &signed.report).unwrap();
        let sig =
            Signature::from_slice(&URL_SAFE_NO_PAD.decode(&signed.signature).unwrap()).unwrap();
        key.ed25519().verifying_key().verify(&bytes, &sig).unwrap();
        // Not a signature an interview answer would accept.
        assert!(check_signature(
            &signed.report,
            &signed.signature,
            &did,
            Some(key.long_did().as_str())
        )
        .is_err());
        assert_eq!(
            signed.signer_did_document.as_deref(),
            Some(key.long_did().as_str()),
            "Cloud reads the subject's key out of the long form"
        );
        let stranger = crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[9; 32]));
        assert!(sign_integrity_report(signed.report, &stranger).is_err());
    }

    #[test]
    fn a_warning_makes_the_result_flagged() {
        let (_, did) = holder();
        let now = 1_800_000_000;
        let invite = checked(&did, now - 7200);
        let r = run(
            invite.created_at,
            "completed",
            vec![(false, vec!["app_switch"]), (false, vec!["app_switch"])],
        );
        let report = build_integrity_report(invite, &r, now).unwrap();
        assert_eq!(report.outcome, "flagged");
        assert!(!report.camera);
        assert_eq!(report.camera_coverage, 0);
        assert_eq!(report.flags[0].severity, "warning");
        assert_eq!(report.flags[0].count, 2);
    }

    #[test]
    fn only_a_finished_interview_check_for_an_interview_that_asked() {
        let (_, did) = holder();
        let now = 1_800_000_000;
        let asked = checked(&did, now - 7200);
        let mut unasked = asked.clone();
        unasked.integrity_check = false;
        let ok = run(asked.created_at, "completed", vec![]);
        assert!(build_integrity_report(unasked, &ok, now).is_err());

        let mut assessment = ok.clone();
        assessment.purpose = "assessment".into();
        assert!(build_integrity_report(asked.clone(), &assessment, now).is_err());

        let mut running = ok.clone();
        running.ended_at = None;
        assert_eq!(
            build_integrity_report(asked.clone(), &running, now).unwrap_err(),
            "the check is still running"
        );

        let before = run(asked.created_at - 7200, "completed", vec![]);
        assert!(build_integrity_report(asked, &before, now).is_err());
    }

    #[test]
    fn an_interview_held_outside_alexandria_carries_no_assurance_without_an_attested_phone() {
        let (_, did) = holder();
        let now = 1_800_000_000;
        for mode in ["video", "phone", "in_person"] {
            let elsewhere = InterviewInvite {
                mode: mode.into(),
                ..checked(&did, now - 7200)
            };
            let local = run(elsewhere.created_at, "completed", vec![]);
            let refused = build_integrity_report(elsewhere.clone(), &local, now).unwrap_err();
            assert!(refused.contains("paired attested phone"), "{refused}");

            let attested = CheckRun {
                assurance_level: "device_attested".into(),
                ..local
            };
            assert!(
                build_integrity_report(elsewhere, &attested, now).is_ok(),
                "{mode}"
            );
        }
    }

    #[test]
    fn an_invitation_that_never_asked_signs_as_before() {
        let (_, did) = holder();
        let plain = invite(&did, 1_800_000_000);
        assert!(serde_json::to_value(&plain)
            .unwrap()
            .get("integrity_check")
            .is_none());
        let parsed: InterviewInvite =
            serde_json::from_value(serde_json::to_value(checked(&did, 1_800_000_000)).unwrap())
                .unwrap();
        assert!(parsed.integrity_check);
    }

    #[test]
    fn the_learner_keeps_what_they_sent() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let (key, did) = holder();
        let now = 1_800_000_000;
        let invite = checked(&did, now - 7200);
        db.conn()
            .execute(
                "INSERT INTO integrity_sessions (id, status, purpose) VALUES ('s1', 'completed', 'interview')",
                [],
            )
            .unwrap();
        let report = build_integrity_report(
            invite.clone(),
            &run(invite.created_at, "completed", vec![]),
            now,
        )
        .unwrap();
        let signed = sign_integrity_report(report, &key).unwrap();
        db.conn()
            .execute(
                "INSERT INTO interview_integrity_reports VALUES ('s1', ?1, 'https://cloud.test', 'Alexandria Demo', '2026-10-12T10:00:00Z', ?2)",
                params![invite.id, serde_json::to_string(&signed).unwrap()],
            )
            .unwrap();
        let kept = sent_integrity_reports(db.conn(), &invite.id).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].report, signed.report);
        assert!(sent_integrity_reports(db.conn(), "other")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn an_accepted_interview_keeps_the_domain_its_organisation_proved() {
        let invite = invite(&holder().1, 1_800_000_000);
        let db = accepted(&invite, "interview");
        let (from, kept) = accepted_invite(db.conn(), &invite.id).unwrap();
        assert_eq!(kept.id, invite.id);
        assert_eq!(
            from,
            Counterparty::organisation(
                "https://cloud.test",
                Some("acme.example".into()),
                &invite.organization
            )
        );
    }

    /// A database where the learner accepted `invite` and runs a live
    /// integrity check `s1` with purpose `purpose`.
    fn accepted(invite: &InterviewInvite, purpose: &str) -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let (key, _) = holder();
        let signed = sign_interview_response(
            invite.clone(),
            "accept",
            Some(invite.proposed_slots[0]),
            None,
            None,
            &key,
            invite.created_at + 60,
        )
        .unwrap();
        store_record(
            db.conn(),
            &HiringRecord {
                id: invite.id.clone(),
                kind: "interview".into(),
                directory_url: "https://cloud.test".into(),
                organization: invite.organization.clone(),
                role_label: invite.role_label.clone(),
                decision: "accept".into(),
                chosen_slot: signed.response.chosen_slot,
                meeting_url: None,
                responded_at: "2026-11-12T10:00:00Z".into(),
                payload_json: serde_json::to_string(&signed).unwrap(),
            },
            Some("acme.example"),
        )
        .unwrap();
        db.conn()
            .execute(
                "INSERT INTO integrity_sessions (id, status, purpose) VALUES ('s1', 'active', ?1)",
                params![purpose],
            )
            .unwrap();
        db
    }

    fn live_segment(interview_id: &str) -> LiveSegment<'_> {
        LiveSegment {
            session_id: "s1",
            interview_id,
            segment_id: "live-1",
            marked_by: "panelist-node",
            marked_by_name: Some("Panelist"),
        }
    }

    fn live_evidence(db: &Database) -> bool {
        crate::sentinel::surface::session_surface(
            db.conn(),
            "s1",
            false,
            &crate::sentinel::scoring::RatioManifest::uncertified(),
            None,
        )
        .unwrap()
        .evidence
        .live
    }

    #[test]
    fn a_live_segment_the_panel_marks_counts_as_live_evidence() {
        let (_, did) = holder();
        let invite = checked(&did, 1_800_000_000);
        let db = accepted(&invite, "interview");
        assert!(!live_evidence(&db));

        let recorded = record_live_segment(db.conn(), &live_segment(&invite.id)).unwrap();
        assert_eq!(recorded.step, "interview");
        assert_eq!(recorded.outcome.as_str(), "satisfied");
        assert!(live_evidence(&db));

        // The same segment marked twice is one result.
        let again = record_live_segment(db.conn(), &live_segment(&invite.id)).unwrap();
        assert_eq!(again.id, recorded.id);
        let summary =
            crate::sentinel::verification::session_verification_summary(db.conn(), "s1").unwrap();
        assert_eq!(summary.satisfied, 1);
    }

    #[test]
    fn the_report_carries_the_rung_and_assurance_of_the_check() {
        let (_, did) = holder();
        let invite = checked(&did, 1_800_000_000);
        let db = accepted(&invite, "interview");
        let unmarked = load_check(db.conn(), "s1").unwrap();
        assert_eq!(unmarked.verification_rung, "none");

        record_live_segment(db.conn(), &live_segment(&invite.id)).unwrap();
        db.conn()
            .execute(
                "UPDATE integrity_sessions SET started_at = '2027-01-15 09:00:00',
                        ended_at = '2027-01-15 10:00:00', status = 'completed' WHERE id = 's1'",
                [],
            )
            .unwrap();
        let marked = load_check(db.conn(), "s1").unwrap();
        assert_eq!(marked.verification_rung, "live");
        let report = build_integrity_report(invite, &marked, 1_800_000_000).unwrap();
        assert_eq!(report.format, "alexandria-interview-integrity/2");
        assert_eq!(report.verification_rung, "live");
        assert_eq!(report.assurance_level, marked.assurance_level);
    }

    #[test]
    fn an_interview_check_with_a_live_segment_stands_on_the_live_rung() {
        use crate::sentinel::scoring::{RatioManifest, VerificationRung};
        use crate::sentinel::surface::{session_review, session_surface};
        let manifest = RatioManifest::uncertified();
        let rung = |db: &Database| {
            let surface = session_surface(db.conn(), "s1", false, &manifest, None).unwrap();
            let review = session_review(db.conn(), "s1", &manifest, None).unwrap();
            assert_eq!(surface.rung, review.rung);
            surface.rung
        };
        let (_, did) = holder();
        let invite = checked(&did, 1_800_000_000);
        let db = accepted(&invite, "interview");
        // An interview has no attempt, probes or history to climb on.
        assert_eq!(rung(&db), VerificationRung::None);
        record_live_segment(db.conn(), &live_segment(&invite.id)).unwrap();
        assert_eq!(rung(&db), VerificationRung::Live);
    }

    #[test]
    fn only_an_interview_held_in_alexandria_can_carry_a_live_segment() {
        let (_, did) = holder();
        let video = InterviewInvite {
            integrity_check: true,
            ..invite(&did, 1_800_000_000)
        };
        let db = accepted(&video, "interview");
        let refused = record_live_segment(db.conn(), &live_segment(&video.id)).unwrap_err();
        assert!(refused.contains("held in Alexandria"), "{refused}");
        assert!(!live_evidence(&db));

        // Not an interview the learner accepted.
        let checked = checked(&did, 1_800_000_000);
        let db = accepted(&checked, "interview");
        assert!(record_live_segment(db.conn(), &live_segment("someone-else")).is_err());

        // An assessment session is not an interview check.
        let db = accepted(&checked, "assessment");
        assert!(record_live_segment(db.conn(), &live_segment(&checked.id)).is_err());

        // A check that has ended takes no more results.
        let db = accepted(&checked, "interview");
        db.conn()
            .execute(
                "UPDATE integrity_sessions SET ended_at = datetime('now') WHERE id = 's1'",
                [],
            )
            .unwrap();
        assert!(record_live_segment(db.conn(), &live_segment(&checked.id)).is_err());
        assert!(!live_evidence(&db));
    }

    #[test]
    fn interview_room_uses_the_origin_that_sent_the_notification() {
        use crate::notifications::{self, NewNotification, NotificationKind};
        use crate::settings::{registry::keys, SettingsStore};
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let id = "22222222-2222-4222-8222-222222222222";
        SettingsStore::set(
            db.conn(),
            keys::CLOUD_ORIGIN,
            "https://b.example".to_string(),
        )
        .unwrap();
        assert_eq!(
            interview_room_origin(db.conn(), id).unwrap(),
            "https://b.example"
        );
        let opened = NewNotification::new(NotificationKind::InterviewRoomOpened, "t", "b")
            .route(notifications::interview_room_route(id))
            .payload(serde_json::json!({ "cloud_origin": "https://a.example" }));
        notifications::record(db.conn(), &opened, "2026-11-04T00:00:00Z").unwrap();
        assert_eq!(
            interview_room_origin(db.conn(), id).unwrap(),
            "https://a.example"
        );
    }
}
