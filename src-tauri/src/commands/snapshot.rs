//! IPC commands for signed, as-of reputation snapshots.
//!
//! New snapshots are self-issued `DerivedCredential` VCs. Their signed payload
//! freezes every score and contributing eligible credential, and the existing
//! credential-hash queue optionally anchors the VC integrity hash. Historical
//! CIP-68 rows are retained only to reconcile an already-signed transaction.

use crate::profile::scope::ProfileState as State;
use rusqlite::params;

use crate::cardano::{anchor_queue, snapshot_recovery};
use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::reputation::{CreateSnapshotParams, ReputationRole, SnapshotRecord};
use crate::domain::vc::{Claim, CredentialType, CustomClaim};
use crate::AppState;

const SNAPSHOT_SCOPE: &str = "as_of_all_eligible_evidence";
const SCORE_SCALE: i64 = 1_000_000;
const CONFIDENCE_SCALE: i64 = 10_000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotEvidenceRef {
    credential_id: String,
    integrity_hash: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotSkill {
    skill_id: String,
    proficiency_level: String,
    impact_score_ppm: i64,
    confidence_bps: i64,
    confidence_method: String,
    evidence_count: i64,
    computation_spec: String,
    evidence: Vec<SnapshotEvidenceRef>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReputationSnapshotClaim {
    snapshot_kind: String,
    version: u32,
    snapshot_id: String,
    scope: String,
    as_of: String,
    subject_id: String,
    role: String,
    score_scale: i64,
    confidence_scale: i64,
    skills: Vec<SnapshotSkill>,
}

/// Create a reputation snapshot for on-chain anchoring.
///
/// Gathers the current reputation assertions and their complete eligible VC
/// inputs, signs that immutable claim, and queues its hash without waiting for
/// a chain provider.
#[tauri::command]
pub async fn snapshot_reputation(
    state: State<'_, AppState>,
    params: CreateSnapshotParams,
) -> Result<SnapshotRecord, String> {
    let wallet = {
        let guard = state.keystore.lock().await;
        let keystore = guard.as_ref().ok_or("vault is locked — unlock first")?;
        let mnemonic = keystore.retrieve_mnemonic().map_err(|e| e.to_string())?;
        crate::crypto::wallet::wallet_from_mnemonic(&mnemonic).map_err(|e| e.to_string())?
    };
    let workload = if params.role == ReputationRole::Instructor.as_str() {
        DatabaseWorkload::Instructor
    } else {
        DatabaseWorkload::Learner
    };
    let now_ms = chrono::Utc::now().timestamp_millis();
    state
        .db_executor
        .execute(
            workload,
            state.profile_lease(),
            "snapshot.create",
            move |db| create_snapshot(db.conn(), &wallet, &params, now_ms),
        )
        .await
}

fn create_snapshot(
    conn: &rusqlite::Connection,
    wallet: &crate::crypto::wallet::Wallet,
    request: &CreateSnapshotParams,
    now_ms: i64,
) -> Result<SnapshotRecord, String> {
    let role = ReputationRole::from_str(&request.role)
        .filter(|role| matches!(role, ReputationRole::Instructor | ReputationRole::Learner))
        .ok_or("only learner and instructor snapshot roles are supported")?;
    let actor_did = wallet.did.clone();
    let now = chrono::DateTime::from_timestamp_millis(now_ms)
        .ok_or("invalid snapshot time")?
        .to_rfc3339();
    let snapshot_id = entity_id(&[actor_did.as_str(), &request.subject_id, &request.role, &now]);
    crate::db::with_transaction(conn, || {
        crate::evidence::reputation::revalidate_rows(conn, Some(actor_did.as_str()))?;
        let skills = collect_scores(conn, actor_did.as_str(), &request.subject_id, role)?;
        let computation_specs = skills
            .iter()
            .map(|skill| skill.computation_spec.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let computation_spec = if computation_specs.is_empty() {
            crate::evidence::reputation::COMPUTATION_SPEC.to_string()
        } else {
            computation_specs.into_iter().collect::<Vec<_>>().join("+")
        };
        let claim = ReputationSnapshotClaim {
            snapshot_kind: "reputation_snapshot".into(),
            version: 2,
            snapshot_id: snapshot_id.clone(),
            scope: SNAPSHOT_SCOPE.into(),
            as_of: now.clone(),
            subject_id: request.subject_id.clone(),
            role: role.as_str().into(),
            score_scale: SCORE_SCALE,
            confidence_scale: CONFIDENCE_SCALE,
            skills,
        };
        let properties = serde_json::to_value(&claim)
            .map_err(|error| error.to_string())?
            .as_object()
            .cloned()
            .ok_or("snapshot claim must serialize as an object")?;
        let credential = crate::credentials::issue(
            conn,
            &crate::credentials::Issuer::from_wallet(wallet),
            &crate::credentials::IssueCredentialRequest {
                credential_type: CredentialType::DerivedCredential,
                subject: actor_did.clone(),
                claim: Claim::Custom(CustomClaim { properties }),
                evidence_refs: Vec::new(),
                expiration_date: None,
                supersedes: None,
                integrity_session_id: None,
                integrity_policy: None,
            },
            &now,
        )
        .map_err(|e| e.to_string())?;
        let credential_id = credential.id.ok_or("snapshot credential has no id")?;
        // The common issuance path currently treats queue insertion as a soft
        // convenience. A snapshot explicitly promises this optional path, so
        // require the local durable queue row in the same transaction.
        anchor_queue::enqueue(conn, &credential_id)?;
        conn.execute(
            "INSERT INTO reputation_snapshots
             (id, actor_address, subject_id, role, skill_count, tx_status,
              snapshot_at, computation_spec, credential_id)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7, ?8)",
            params![
                snapshot_id,
                wallet.stake_address,
                request.subject_id,
                role.as_str(),
                claim.skills.len() as i64,
                now,
                computation_spec,
                credential_id,
            ],
        )
        .map_err(|error| error.to_string())?;
        conn.execute(
            "INSERT INTO reputation_snapshot_inputs (snapshot_id, context_json)
             VALUES (?1, ?2)",
            params![
                snapshot_id,
                serde_json::to_string(&claim).map_err(|error| error.to_string())?
            ],
        )
        .map_err(|error| error.to_string())?;
        snapshot_recovery::record(conn, &snapshot_id)
    })
}

fn collect_scores(
    conn: &rusqlite::Connection,
    actor_did: &str,
    subject_id: &str,
    role: ReputationRole,
) -> Result<Vec<SnapshotSkill>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT ra.skill_id, ra.proficiency_level, ra.score, ra.evidence_count,
                    ra.learner_count, ra.computation_spec
         FROM current_reputation_assertions ra JOIN skills s ON s.id = ra.skill_id
         WHERE ra.actor_address = ?1 AND ra.role = ?2 AND s.subject_id = ?3
         ORDER BY ra.skill_id, ra.proficiency_level",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![actor_did, role.as_str(), subject_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    rows.into_iter()
        .map(
            |(skill_id, level, score, count, learner_count, computation_spec)| {
                if !score.is_finite()
                    || !(0.0..=1.0).contains(&score)
                    || count < 0
                    || computation_spec.is_empty()
                    || ![
                        "remember",
                        "understand",
                        "apply",
                        "analyze",
                        "evaluate",
                        "create",
                    ]
                    .contains(&level.as_str())
                {
                    return Err("invalid reputation score in snapshot input".into());
                }
                let evidence = collect_evidence(conn, actor_did, role, &skill_id, &level)?;
                if i64::try_from(evidence.len()).ok() != Some(count) {
                    return Err(format!(
                        "reputation input count changed for {skill_id}/{level}; recompute before snapshotting"
                    ));
                }
                let confidence = crate::evidence::reputation::sample_confidence(learner_count);
                Ok(SnapshotSkill {
                    skill_id,
                    proficiency_level: level,
                    impact_score_ppm: (score * SCORE_SCALE as f64).round() as i64,
                    confidence_bps: (confidence * CONFIDENCE_SCALE as f64).round() as i64,
                    confidence_method: "distinct_counterparties_over_plus_5".into(),
                    evidence_count: count,
                    computation_spec,
                    evidence,
                })
            },
        )
        .collect()
}

/// Proficiency level string to reputation enum index (0-5).
fn proficiency_to_index(level: &str) -> u8 {
    match level {
        "remember" => 0,
        "understand" => 1,
        "apply" => 2,
        "analyze" => 3,
        "evaluate" => 4,
        "create" => 5,
        _ => 2, // default to apply
    }
}

fn collect_evidence(
    conn: &rusqlite::Connection,
    actor_did: &str,
    role: ReputationRole,
    skill_id: &str,
    level: &str,
) -> Result<Vec<SnapshotEvidenceRef>, String> {
    let role_name = match role {
        ReputationRole::Learner => "learner",
        ReputationRole::Instructor => "instructor",
        _ => return Err("unsupported reputation snapshot role".into()),
    };
    let level = proficiency_to_index(level) as i64;
    // Freeze exactly the verified set that produced the reputation row, so a
    // snapshot can never cite an unverified or self-issued instructor input.
    let evidence = crate::evidence::reputation::verified_reputation_inputs(
        conn, role_name, actor_did, skill_id, level,
    )?
    .into_iter()
    .map(|input| SnapshotEvidenceRef {
        credential_id: input.credential_id,
        integrity_hash: input.integrity_hash,
    })
    .collect::<Vec<_>>();
    for item in &evidence {
        if hex::decode(&item.integrity_hash)
            .ok()
            .is_none_or(|bytes| bytes.len() != 32)
        {
            return Err(format!(
                "credential {} has an invalid integrity hash",
                item.credential_id
            ));
        }
    }
    Ok(evidence)
}

/// List reputation snapshots with optional status filter.
#[tauri::command]
pub async fn list_snapshots(
    state: State<'_, AppState>,
    status: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<SnapshotRecord>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "snapshot.list",
            move |db| list_snapshots_db(db.conn(), status, limit),
        )
        .await
}

fn list_snapshots_db(
    conn: &rusqlite::Connection,
    status: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<SnapshotRecord>, String> {
    let max = limit.unwrap_or(50);

    let (sql, param_values): (String, Vec<Box<dyn rusqlite::types::ToSql>>) =
        if let Some(ref s) = status {
            (
                "SELECT rs.id, rs.actor_address, rs.subject_id, rs.role, rs.skill_count,
                 CASE WHEN rs.credential_id IS NULL THEN rs.tx_status ELSE ca.anchor_status END,
                 CASE WHEN rs.credential_id IS NULL THEN rs.tx_hash ELSE ca.anchor_tx_hash END,
                 CASE WHEN rs.credential_id IS NULL THEN rs.error_message ELSE ca.last_error END,
                 rs.snapshot_at,
                 CASE WHEN rs.credential_id IS NULL THEN rs.confirmed_at ELSE ca.confirmed_at END,
                 rs.computation_spec, rs.credential_id
                 FROM reputation_snapshots rs
                 LEFT JOIN credential_anchors ca ON ca.credential_id = rs.credential_id
                 WHERE CASE WHEN rs.credential_id IS NULL THEN rs.tx_status
                            ELSE ca.anchor_status END = ?1
                 ORDER BY rs.snapshot_at DESC LIMIT ?2"
                    .into(),
                vec![Box::new(s.clone()), Box::new(max)],
            )
        } else {
            (
                "SELECT rs.id, rs.actor_address, rs.subject_id, rs.role, rs.skill_count,
                 CASE WHEN rs.credential_id IS NULL THEN rs.tx_status ELSE ca.anchor_status END,
                 CASE WHEN rs.credential_id IS NULL THEN rs.tx_hash ELSE ca.anchor_tx_hash END,
                 CASE WHEN rs.credential_id IS NULL THEN rs.error_message ELSE ca.last_error END,
                 rs.snapshot_at,
                 CASE WHEN rs.credential_id IS NULL THEN rs.confirmed_at ELSE ca.confirmed_at END,
                 rs.computation_spec, rs.credential_id
                 FROM reputation_snapshots rs
                 LEFT JOIN credential_anchors ca ON ca.credential_id = rs.credential_id
                 ORDER BY rs.snapshot_at DESC LIMIT ?1"
                    .into(),
                vec![Box::new(max)],
            )
        };

    let params_ref: Vec<&dyn rusqlite::types::ToSql> =
        param_values.iter().map(|v| v.as_ref()).collect();

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;

    let snapshots = stmt
        .query_map(params_ref.as_slice(), snapshot_recovery::record_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(snapshots)
}

/// Get a specific snapshot by ID.
#[tauri::command]
pub async fn get_snapshot(
    state: State<'_, AppState>,
    snapshot_id: String,
) -> Result<SnapshotRecord, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "snapshot.get",
            move |db| snapshot_recovery::record(db.conn(), &snapshot_id),
        )
        .await
}

/// Request background anchoring for a credential-backed snapshot.
///
/// This command never contacts a chain provider. It makes an unsigned failed
/// anchor retryable. A snapshot written before the credential-hash format has
/// no credential to anchor and is refused: the retired CIP-68 minting path
/// cannot be resumed.
#[tauri::command]
pub async fn submit_snapshot_tx(
    state: State<'_, AppState>,
    snapshot_id: String,
) -> Result<SnapshotRecord, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "snapshot.request_anchor",
            move |db| request_snapshot_anchor(db.conn(), &snapshot_id),
        )
        .await
}

fn request_snapshot_anchor(
    conn: &rusqlite::Connection,
    snapshot_id: &str,
) -> Result<SnapshotRecord, String> {
    let record = snapshot_recovery::record(conn, snapshot_id)?;
    let Some(credential_id) = &record.credential_id else {
        return Err(
            "snapshot has no signed credential to anchor: the retired CIP-68 \
                    minting path cannot be resumed"
                .into(),
        );
    };
    anchor_queue::enqueue_or_retry(conn, credential_id)?;
    snapshot_recovery::record(conn, snapshot_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    #[test]
    fn snapshot_uses_wallet_did_and_freezes_original_scores() {
        let db = test_db();
        let wallet = crate::crypto::wallet::wallet_from_mnemonic(
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
        ).unwrap();
        let did = wallet.did.clone();
        setup_reputation_data(&db, &wallet.hybrid_signing_key());
        let request = CreateSnapshotParams {
            subject_id: "sub1".into(),
            role: "instructor".into(),
        };
        let record = create_snapshot(db.conn(), &wallet, &request, 1_714_000_000_000).unwrap();
        assert_eq!(record.actor_address, wallet.stake_address);
        assert_eq!(
            record.skill_count, 1,
            "DID-backed reputation must not be queried by stake address"
        );
        // The seeded row predates its verified inputs, so snapshotting
        // recomputes it under the current spec before freezing it.
        assert_eq!(
            record.computation_spec.as_deref(),
            Some("v5-session-status")
        );
        let credential_id = record.credential_id.as_deref().unwrap();
        let original_json: String = db
            .conn()
            .query_row(
                "SELECT context_json FROM reputation_snapshot_inputs WHERE snapshot_id = ?1",
                [&record.id],
                |row| row.get(0),
            )
            .unwrap();
        let original: ReputationSnapshotClaim = serde_json::from_str(&original_json).unwrap();
        assert_eq!(original.scope, SNAPSHOT_SCOPE);
        assert_eq!(original.as_of, "2024-04-24T23:06:40+00:00");
        assert_eq!(original.skills[0].impact_score_ppm, 850_000);
        assert_eq!(
            original.skills[0].confidence_method,
            "distinct_counterparties_over_plus_5"
        );
        assert_eq!(original.skills[0].confidence_bps, 1_667);
        assert_eq!(original.skills[0].computation_spec, "v5-session-status");
        let source_hash: String = db
            .conn()
            .query_row(
                "SELECT integrity_hash FROM credentials WHERE id = 'source-credential'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            original.skills[0].evidence,
            vec![SnapshotEvidenceRef {
                credential_id: "source-credential".into(),
                integrity_hash: source_hash,
            }]
        );
        let (signed_json, integrity_hash, queued): (String, String, bool) = db
            .conn()
            .query_row(
                "SELECT c.signed_vc_json, c.integrity_hash, EXISTS(
                    SELECT 1 FROM credential_anchors a WHERE a.credential_id = c.id
                 ) FROM credentials c WHERE c.id = ?1",
                [credential_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        let signed: crate::domain::vc::VerifiableCredential =
            serde_json::from_str(&signed_json).unwrap();
        assert_eq!(
            signed
                .credential_subject
                .properties
                .get("scope")
                .and_then(|value| value.as_str()),
            Some(SNAPSHOT_SCOPE)
        );
        assert_eq!(signed.issuer, did);
        assert_eq!(signed.credential_subject.id, did);
        assert!(signed.type_.iter().any(|kind| kind == "DerivedCredential"));
        assert_eq!(
            crate::domain::vc::integrity_hash_of(&signed).unwrap(),
            integrity_hash
        );
        let signed_value: serde_json::Value = serde_json::from_str(&signed_json).unwrap();
        assert_eq!(
            signed_value
                .pointer("/credentialSubject/scope")
                .and_then(|value| value.as_str()),
            Some(SNAPSHOT_SCOPE)
        );
        assert!(queued);
        db.conn()
            .execute("UPDATE reputation_assertions SET score = 0.1", [])
            .unwrap();
        let frozen: String = db
            .conn()
            .query_row(
                "SELECT context_json FROM reputation_snapshot_inputs WHERE snapshot_id = ?1",
                [&record.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(original_json, frozen);
        assert_eq!(
            collect_scores(db.conn(), did.as_str(), "sub1", ReputationRole::Instructor).unwrap()[0]
                .impact_score_ppm,
            100_000
        );
    }

    fn setup_reputation_data(
        db: &Database,
        hybrid: &alexandria_verify::vc::sign::HybridSigningKey,
    ) {
        let conn = db.conn();
        let actor = hybrid.short_did().clone();
        let actor_did = actor.as_str();

        // Identity
        conn.execute(
            "INSERT INTO local_identity (id, stake_address, payment_address) \
             VALUES (1, 'stake_test1ulearner', 'addr_test1q123')",
            [],
        )
        .unwrap();

        // Taxonomy
        conn.execute(
            "INSERT INTO subject_fields (id, name) VALUES ('sf1', 'CS')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO subjects (id, name, subject_field_id) VALUES ('sub1', 'Algo', 'sf1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO skills (id, name, subject_id) VALUES ('sk1', 'Graphs', 'sub1')",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO reputation_assertions \
             (id, actor_address, role, skill_id, proficiency_level, score, evidence_count, \
              computation_spec) \
             VALUES ('ra1', ?1, 'instructor', 'sk1', 'apply', 0.85, 1, 'v3-vc')",
            [actor_did],
        )
        .unwrap();
        // A genuinely signed credential the actor issued to another learner:
        // snapshot evidence is re-verified, so an unsigned row would not count.
        let learner =
            crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[5; 32]));
        crate::db::opinion_eligibility::test_support::store_scored_credential_with_hybrid(
            db,
            "source-credential",
            hybrid,
            &learner,
            "sk1",
            2,
            0.85,
            None,
        );
    }

    #[test]
    fn snapshot_rejects_a_stale_evidence_count() {
        let db = test_db();
        let instructor = ed25519_dalek::SigningKey::from_bytes(&[21; 32]);
        let instructor_hybrid = crate::crypto::did::test_hybrid(&instructor);
        let instructor_did = instructor_hybrid.short_did().clone();
        setup_reputation_data(&db, &instructor_hybrid);
        db.conn()
            .execute(
                "UPDATE reputation_assertions SET evidence_count = 2 WHERE id = 'ra1'",
                [],
            )
            .unwrap();
        let error = collect_scores(
            db.conn(),
            instructor_did.as_str(),
            "sub1",
            ReputationRole::Instructor,
        )
        .unwrap_err();
        assert!(error.contains("recompute before snapshotting"));
    }

    #[test]
    fn preserved_legacy_snapshot_still_reads_but_cannot_be_anchored() {
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO reputation_snapshots
                 (id, actor_address, subject_id, role, skill_count, tx_status, tx_hash)
                 VALUES ('legacy', 'stake', 'subject', 'learner', 0, 'pending', 'original')",
                [],
            )
            .unwrap();

        let preserved = snapshot_recovery::record(db.conn(), "legacy").unwrap();
        assert_eq!(preserved.tx_hash.as_deref(), Some("original"));
        assert_eq!(preserved.tx_status, "pending");

        let error = request_snapshot_anchor(db.conn(), "legacy").unwrap_err();
        assert!(error.contains("cannot be resumed"), "{error}");
    }

    #[test]
    fn proficiency_to_index_all_levels() {
        assert_eq!(proficiency_to_index("remember"), 0);
        assert_eq!(proficiency_to_index("understand"), 1);
        assert_eq!(proficiency_to_index("apply"), 2);
        assert_eq!(proficiency_to_index("analyze"), 3);
        assert_eq!(proficiency_to_index("evaluate"), 4);
        assert_eq!(proficiency_to_index("create"), 5);
        assert_eq!(proficiency_to_index("unknown"), 2); // default
    }

    #[test]
    fn duplicate_snapshot_rolls_back_credential_and_anchor() {
        let db = test_db();
        let wallet = crate::crypto::wallet::wallet_from_mnemonic(
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
        )
        .unwrap();
        setup_reputation_data(&db, &wallet.hybrid_signing_key());
        let request = CreateSnapshotParams {
            subject_id: "sub1".into(),
            role: "instructor".into(),
        };
        create_snapshot(db.conn(), &wallet, &request, 1_714_000_000_000).unwrap();
        let before: (i64, i64) = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM credentials),
                        (SELECT COUNT(*) FROM credential_anchors)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(create_snapshot(db.conn(), &wallet, &request, 1_714_000_000_000).is_err());
        let after: (i64, i64) = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM credentials),
                        (SELECT COUNT(*) FROM credential_anchors)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn snapshot_confidence_uses_distinct_counterparties_for_both_roles() {
        let db = test_db();
        let wallet = crate::crypto::wallet::wallet_from_mnemonic(
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
        )
        .unwrap();
        setup_reputation_data(&db, &wallet.hybrid_signing_key());

        // Issue a second credential to the SAME learner: evidence_count becomes 2,
        // but distinct learner_count remains 1, so confidence must stay 1/6 (1667 bps),
        // matching `commands::reputation::get_reputation`.
        let same_learner =
            crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[5; 32]));
        crate::db::opinion_eligibility::test_support::store_scored_credential_with_hybrid(
            &db,
            "source-credential-2",
            &wallet.hybrid_signing_key(),
            &same_learner,
            "sk1",
            2,
            0.95,
            None,
        );
        let inst_req = CreateSnapshotParams {
            subject_id: "sub1".into(),
            role: "instructor".into(),
        };
        let inst_rec = create_snapshot(db.conn(), &wallet, &inst_req, 1_714_000_001_000).unwrap();
        let inst_json: String = db
            .conn()
            .query_row(
                "SELECT context_json FROM reputation_snapshot_inputs WHERE snapshot_id = ?1",
                [&inst_rec.id],
                |r| r.get(0),
            )
            .unwrap();
        let inst_claim: ReputationSnapshotClaim = serde_json::from_str(&inst_json).unwrap();
        assert_eq!(inst_claim.skills[0].evidence_count, 2);
        assert_eq!(
            inst_claim.skills[0].confidence_method,
            "distinct_counterparties_over_plus_5"
        );
        assert_eq!(inst_claim.skills[0].confidence_bps, 1_667);

        // Learner snapshot must also use distinct issuers / (n + 5), not raw score.
        let issuer =
            crate::crypto::did::test_hybrid(&ed25519_dalek::SigningKey::from_bytes(&[7; 32]));
        crate::db::opinion_eligibility::test_support::store_scored_credential_with_hybrid(
            &db,
            "learner-credential-1",
            &issuer,
            &wallet.did,
            "sk1",
            2,
            0.92,
            None,
        );
        crate::evidence::reputation::recompute_for_subject(db.conn(), wallet.did.as_str()).unwrap();
        let learner_req = CreateSnapshotParams {
            subject_id: "sub1".into(),
            role: "learner".into(),
        };
        let learner_rec =
            create_snapshot(db.conn(), &wallet, &learner_req, 1_714_000_002_000).unwrap();
        let learner_json: String = db
            .conn()
            .query_row(
                "SELECT context_json FROM reputation_snapshot_inputs WHERE snapshot_id = ?1",
                [&learner_rec.id],
                |r| r.get(0),
            )
            .unwrap();
        let learner_claim: ReputationSnapshotClaim = serde_json::from_str(&learner_json).unwrap();
        assert_eq!(learner_claim.skills[0].impact_score_ppm, 920_000);
        assert_eq!(
            learner_claim.skills[0].confidence_method,
            "distinct_counterparties_over_plus_5"
        );
        assert_eq!(learner_claim.skills[0].confidence_bps, 1_667);
    }
}
