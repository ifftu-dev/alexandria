//! IPC commands for selective disclosure + presentations.
//!
//! Spec §18 + §23.3. The MVP encoding is "redact-and-resign", carried as a
//! W3C Verifiable Presentation:
//!
//! 1. Each referenced credential is loaded and its JSON is filtered
//!    to keep only the structural keys (`@context`, `id`, `type`,
//!    `issuer`, `validFrom`, `validUntil`, `credentialSubject.id`) plus any
//!    paths the caller listed in `reveal`.
//! 2. The redacted credentials go into `verifiableCredential` of a
//!    presentation whose holder is the subject.
//! 3. The subject signs the presentation with a `DataIntegrityProof`
//!    (`eddsa-jcs-2022`, purpose `authentication`) whose `domain` is the
//!    audience and `challenge` is the nonce, valid for five minutes.
//!
//! Because we redact, the original issuer signature on each
//! credential no longer covers the visible payload — the
//! presentation's authority is the subject's signature instead.
//! Real BBS+/zk-style selective disclosure that preserves the
//! issuer's signature is the §18.3 follow-up.
//!
//! Replay protection: every successful `verify_presentation_impl`
//! records `(audience, nonce)` in `presentations_seen`. A second
//! verification with the same pair returns `Replayed`.

use crate::profile::scope::ProfileState as State;
use alexandria_verify::vc::presentation::{sign_presentation, VerifiablePresentation};
use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::crypto::did::Did;
use crate::crypto::wallet;
use crate::db::executor::DatabaseWorkload;
use crate::AppState;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CreatePresentationRequest {
    pub credential_ids: Vec<String>,
    /// Dot-separated field paths to reveal (e.g.
    /// `["credentialSubject.level"]`). Paths use the on-disk W3C VC v2
    /// camelCase shape of the VC, matching the storage format.
    pub reveal: Vec<String>,
    pub audience: String,
    pub nonce: String,
}

/// The envelope and its verdicts live in `alexandria-studio`, so this module
/// and the assistant broker verify a presentation one way. Re-exported here
/// to keep this module's public surface, and the IPC payloads, unchanged.
pub use alexandria_studio::credentials::{PresentationEnvelope, PresentationVerification};

/// Always-included structural keys per credential — without these
/// the verifier can't even tell which credential it's looking at.
const STRUCTURAL_KEYS: &[&str] = &[
    "@context",
    "id",
    "type",
    "issuer",
    "validFrom",
    "validUntil",
];

/// Build a presentation envelope. Pure function — no AppState.
pub fn create_presentation_impl(
    conn: &Connection,
    subject_signing_key: &HybridSigningKey,
    subject_did: &Did,
    req: &CreatePresentationRequest,
) -> Result<PresentationEnvelope, String> {
    if req.audience.trim().is_empty() {
        return Err("audience MUST be non-empty (§23.3 audience binding)".into());
    }
    if req.nonce.trim().is_empty() {
        return Err("nonce MUST be non-empty (§23.3 replay resistance)".into());
    }
    crate::credentials::disclosure::ensure_can_present_selective(conn, &req.credential_ids)
        .map_err(|e| e.to_string())?;

    // Load + redact each referenced credential.
    let mut redacted: Vec<serde_json::Value> = Vec::with_capacity(req.credential_ids.len());
    for id in &req.credential_ids {
        let json: Option<String> = conn
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let raw = json.ok_or_else(|| format!("credential {id} not found"))?;
        let value: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| format!("parse VC: {e}"))?;
        // Subject binding (§10): MUST be a presentation by the same
        // subject — refuse to wrap someone else's credential.
        if let Some(cs_id) = value
            .pointer("/credentialSubject/id")
            .and_then(|v| v.as_str())
        {
            if cs_id != subject_did.as_str() {
                return Err(format!(
                    "credential {id} subject {cs_id} does not match presenter {}",
                    subject_did.as_str()
                ));
            }
        }
        redacted.push(redact(&value, &req.reveal));
    }

    let id = format!("urn:uuid:{}", Uuid::new_v4());
    let now = chrono::Utc::now();
    let created = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let expires =
        (now + chrono::Duration::seconds(300)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let presentation = VerifiablePresentation::new(
        Some(id),
        subject_did.clone(),
        redacted,
        &created,
        &expires,
        &req.nonce,
        &req.audience,
    );
    let envelope =
        sign_presentation(presentation, subject_signing_key).map_err(|e| e.to_string())?;
    Ok(envelope)
}

/// Verify an envelope and consume its (audience, nonce) slot. Idempotent
/// for the rejection path; the first acceptance records the pair, so
/// any replay returns `Replayed`.
pub fn verify_presentation_impl(
    conn: &Connection,
    envelope: &PresentationEnvelope,
    expected_audience: &str,
) -> Result<PresentationVerification, String> {
    alexandria_studio::credentials::verify_presentation(conn, envelope, expected_audience)
        .map_err(|error| error.to_string())
}

// ---- helpers -------------------------------------------------------------

/// Build a redacted JSON copy keeping only the structural keys plus
/// the dot-separated `reveal` paths. Paths can target nested keys
/// inside objects — `credentialSubject.level` keeps `level` inside
/// `credentialSubject`. Arrays pass through the same path filter
/// element-wise.
fn redact(value: &serde_json::Value, reveal: &[String]) -> serde_json::Value {
    let mut keep_paths: Vec<Vec<String>> = STRUCTURAL_KEYS
        .iter()
        .map(|k| vec![(*k).to_string()])
        .collect();
    // Subject id is always preserved (§10) — without it, the
    // verifier can't bind the presentation to a presenter.
    keep_paths.push(vec!["credentialSubject".into(), "id".into()]);
    for r in reveal {
        keep_paths.push(r.split('.').map(String::from).collect());
    }
    redact_recursive(value, &[], &keep_paths)
}

fn redact_recursive(
    value: &serde_json::Value,
    here: &[String],
    keep: &[Vec<String>],
) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                let mut child = here.to_vec();
                child.push(k.clone());
                if path_is_kept(&child, keep) {
                    out.insert(k.clone(), v.clone());
                } else if path_has_descendant_kept(&child, keep) {
                    out.insert(k.clone(), redact_recursive(v, &child, keep));
                }
            }
            serde_json::Value::Object(out)
        }
        // Arrays inherit the parent's path-filter context.
        serde_json::Value::Array(items) => {
            let kept: Vec<_> = items
                .iter()
                .map(|v| redact_recursive(v, here, keep))
                .collect();
            serde_json::Value::Array(kept)
        }
        _ => value.clone(),
    }
}

fn path_is_kept(path: &[String], keep: &[Vec<String>]) -> bool {
    keep.iter().any(|p| p == path)
}

/// True if any kept path starts with `path` (i.e. `path` is an
/// ancestor of something we want to reveal).
fn path_has_descendant_kept(path: &[String], keep: &[Vec<String>]) -> bool {
    keep.iter()
        .any(|p| p.len() > path.len() && p[..path.len()] == path[..])
}

async fn load_subject_key(state: &State<'_, AppState>) -> Result<(HybridSigningKey, Did), String> {
    let ks_guard = state.keystore.lock().await;
    let ks = ks_guard.as_ref().ok_or("vault is locked — unlock first")?;
    let mnemonic = ks.retrieve_mnemonic().map_err(|e| e.to_string())?;
    drop(ks_guard);
    let w = wallet::wallet_from_mnemonic(&mnemonic).map_err(|e| e.to_string())?;
    let signing_key = w.hybrid_signing_key();
    let did = w.did.clone();
    Ok((signing_key, did))
}

#[tauri::command]
pub async fn create_presentation(
    state: State<'_, AppState>,
    req: CreatePresentationRequest,
) -> Result<PresentationEnvelope, String> {
    let (signing_key, subject_did) = load_subject_key(&state).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "presentation.create",
            move |db| create_presentation_impl(db.conn(), &signing_key, &subject_did, &req),
        )
        .await
}

#[tauri::command]
pub async fn verify_presentation(
    state: State<'_, AppState>,
    envelope: PresentationEnvelope,
    audience: String,
) -> Result<PresentationVerification, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "presentation.verify",
            move |db| verify_presentation_impl(db.conn(), &envelope, &audience),
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{self, IssueCredentialRequest};
    use crate::db::Database;
    use crate::domain::vc::{Claim, CredentialType, SkillClaim};
    use ed25519_dalek::SigningKey;

    const NOW: &str = "2026-04-13T00:00:00Z";

    #[test]
    fn create_presentation_request_round_trips() {
        let req = CreatePresentationRequest {
            credential_ids: vec!["urn:uuid:c1".into(), "urn:uuid:c2".into()],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer.example".into(),
            nonce: "nonce-1234".into(),
        };
        let s = serde_json::to_string(&req).unwrap();
        let back: CreatePresentationRequest = serde_json::from_str(&s).unwrap();
        assert_eq!(back.credential_ids, req.credential_ids);
        assert_eq!(back.reveal, req.reveal);
        assert_eq!(back.audience, req.audience);
        assert_eq!(back.nonce, req.nonce);
    }

    #[test]
    fn presentation_envelope_round_trips() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec![],
            audience: "did:web:hirer".into(),
            nonce: "nonce-rt".into(),
        };
        let env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();
        let s = serde_json::to_string(&env).unwrap();
        let back: PresentationEnvelope = serde_json::from_str(&s).unwrap();
        assert_eq!(back.id, env.id);
        assert_eq!(back.holder, subject);
        assert_eq!(back.proof.challenge.as_deref(), Some("nonce-rt"));
        assert_eq!(back.proof.domain.as_deref(), Some("did:web:hirer"));
        assert_eq!(back.proof.proof_purpose, "authentication");
        assert_eq!(back.type_, vec!["VerifiablePresentation".to_string()]);
    }

    fn test_key(role: &str) -> SigningKey {
        let mut bytes = [0u8; 32];
        let b = role.as_bytes();
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = b[i % b.len().max(1)];
        }
        SigningKey::from_bytes(&bytes)
    }

    fn setup_with_credential() -> (Database, SigningKey, Did, String) {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let issuer_key = test_key("issuer");
        let issuer = crate::credentials::Issuer::from_key(issuer_key.clone());
        let subject_key = test_key("subject");
        let subject = crate::crypto::did::test_did(&subject_key);
        let req = IssueCredentialRequest {
            credential_type: CredentialType::FormalCredential,
            subject: subject.clone(),
            claim: Claim::Skill(SkillClaim {
                skill_id: "skill_pres".into(),
                level: 4,
                score: 0.92,
                evidence_refs: vec!["urn:uuid:e1".into()],
                rubric_version: Some("v1".into()),
                assessment_method: Some("exam".into()),
                provenance: None,
            }),
            evidence_refs: vec!["urn:uuid:e1".into()],
            expiration_date: None,
            supersedes: None,
            integrity_session_id: None,
            integrity_policy: None,
        };
        let vc = credentials::issue(db.conn(), &issuer, &req, NOW).unwrap();
        (db, subject_key, subject, vc.id.unwrap())
    }

    #[test]
    fn presentation_redacts_unrevealed_fields() {
        // `reveal = ["credentialSubject.level"]` keeps `level`
        // but drops `score` and `evidenceRefs` from the payload.
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-1".into(),
        };
        let env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();
        let payload = serde_json::to_string(&env.verifiable_credential).unwrap();
        assert!(!payload.contains("\"score\""));
        assert!(!payload.contains("evidenceRefs"));
        assert!(payload.contains("\"level\""));
    }

    #[test]
    fn presentation_verify_round_trip_accepts() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-2".into(),
        };
        let env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();
        let outcome = verify_presentation_impl(db.conn(), &env, "did:web:hirer").unwrap();
        assert_eq!(outcome, PresentationVerification::Accepted);
    }

    #[test]
    fn replay_with_same_audience_nonce_is_rejected() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-replay".into(),
        };
        let env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();
        assert_eq!(
            verify_presentation_impl(db.conn(), &env, "did:web:hirer").unwrap(),
            PresentationVerification::Accepted
        );
        assert_eq!(
            verify_presentation_impl(db.conn(), &env, "did:web:hirer").unwrap(),
            PresentationVerification::Replayed
        );
    }

    #[test]
    fn audience_mismatch_is_rejected() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer-A".into(),
            nonce: "n-aud".into(),
        };
        let env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();
        let outcome = verify_presentation_impl(db.conn(), &env, "did:web:hirer-B").unwrap();
        assert_eq!(outcome, PresentationVerification::AudienceMismatch);
    }

    #[test]
    fn rejects_empty_audience_or_nonce() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id.clone()],
            reveal: vec!["credentialSubject.level".into()],
            audience: "".into(),
            nonce: "n".into(),
        };
        assert!(create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req
        )
        .is_err());

        let req2 = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "".into(),
        };
        assert!(create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req2
        )
        .is_err());
    }

    #[test]
    fn refuses_to_present_other_subjects_credential() {
        // §10 non-transferability: the presenter MUST be the subject
        // of every credential they wrap.
        let (db, _other_key, _other_did, cred_id) = setup_with_credential();
        let imposter_key = test_key("imposter");
        let imposter_did = crate::crypto::did::test_did(&imposter_key);
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-imposter".into(),
        };
        assert!(create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&imposter_key),
            &imposter_did,
            &req
        )
        .is_err());
    }

    #[test]
    fn create_presentation_preparation_does_not_record_disclosure_history() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id.clone()],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-prep".into(),
        };
        let _env = create_presentation_impl(
            db.conn(),
            &crate::crypto::did::test_hybrid(&subject_key),
            &subject,
            &req,
        )
        .unwrap();

        assert!(crate::credentials::disclosure::list_history(db.conn())
            .unwrap()
            .is_empty());

        crate::credentials::disclosure::record_confirmed_disclosure(
            db.conn(),
            &crate::credentials::disclosure::RecordDisclosureRequest {
                credential_ids: vec![cred_id.clone()],
                kind: crate::credentials::disclosure::DisclosureKind::SelectivePresentationCopied,
                audience: Some("did:web:hirer".into()),
                revealed_fields: vec!["credentialSubject.level".into()],
            },
            NOW,
        )
        .unwrap();
        let history = crate::credentials::disclosure::list_history(db.conn()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].credential_id, cred_id);
        assert_eq!(
            history[0].kind,
            crate::credentials::disclosure::DisclosureKind::SelectivePresentationCopied
        );
        assert_eq!(history[0].audience.as_deref(), Some("did:web:hirer"));
        assert_eq!(history[0].revealed_fields, vec!["credentialSubject.level"]);
    }

    #[test]
    fn create_presentation_enforces_stopped_credential_and_disabled_sharing() {
        let (db, subject_key, subject, cred_id) = setup_with_credential();
        let hybrid = crate::crypto::did::test_hybrid(&subject_key);
        let req = CreatePresentationRequest {
            credential_ids: vec![cred_id.clone()],
            reveal: vec!["credentialSubject.level".into()],
            audience: "did:web:hirer".into(),
            nonce: "n-restrict".into(),
        };

        crate::credentials::disclosure::stop_future_sharing(db.conn(), &cred_id).unwrap();
        assert!(create_presentation_impl(db.conn(), &hybrid, &subject, &req).is_err());

        crate::credentials::disclosure::resume_future_sharing(db.conn(), &cred_id).unwrap();
        assert!(create_presentation_impl(db.conn(), &hybrid, &subject, &req).is_ok());

        crate::settings::SettingsStore::set(
            db.conn(),
            crate::credentials::disclosure::settings::PRIVACY_CREDENTIAL_SHARING_ENABLED,
            false,
        )
        .unwrap();
        assert!(create_presentation_impl(db.conn(), &hybrid, &subject, &req).is_err());
    }
}
