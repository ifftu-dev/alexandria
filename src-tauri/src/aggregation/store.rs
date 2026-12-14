//! Derived skill state, stored: the cache in `derived_skill_states` and its
//! dated history.
//!
//! The math in [`super::aggregate_skill_state`] is pure. This module:
//!   1. Loads accepted credentials from the local store
//!   2. Converts each into an [`AggregationInput`]
//!   3. Runs the pipeline
//!   4. Caches the explainable output in `derived_skill_states`
//!
//! Persistence lets recruiter / consumer queries (§17) hit a fast
//! point-lookup; recompute is cheap (~ms per skill) so callers can
//! invalidate by deleting the row and re-querying. The derived state
//! commands, the background recompute and every issuance path that must
//! refresh scores call it.

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    aggregate_skill_state, antigaming, AggregationConfig, AggregationInput, DerivedSkillState,
};
use crate::clock::now_rfc3339;
use crate::crypto::did::Did;
use crate::db::scoring_inputs::{
    scoring_input_fingerprint, verified_skill_inputs, VerifiedSkillInput,
};
use crate::domain::vc::{CredentialType, VerifiableCredential};
use crate::network_profile::{embedded_preprod, NetworkProfileError};

/// Why derived skill state could not be read or refreshed.
#[derive(Debug, thiserror::Error)]
pub enum AggregationError {
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    /// A cached state could not be encoded or decoded.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// The verified scoring inputs (`db::scoring_inputs`) could not be read.
    #[error("{0}")]
    Inputs(String),
    /// The embedded network profile, whose network the inputs must verify
    /// on, is invalid.
    #[error(transparent)]
    NetworkProfile(&'static NetworkProfileError),
}

/// Read a cached `DerivedSkillState` for `(subject, skill)` if one
/// exists for the current calculation version, else recompute live
/// from the local credentials and cache the result.
pub fn get_derived_skill_state_impl(
    conn: &Connection,
    subject_did: &Did,
    skill_id: &str,
    now: &str,
) -> Result<Option<DerivedSkillState>, AggregationError> {
    crate::db::with_typed_transaction(conn, || {
        get_derived_skill_state_in_transaction(conn, subject_did, skill_id, now)
    })
}

fn state_fingerprint(
    conn: &Connection,
    subject_did: &str,
    skill_id: &str,
    version: &str,
) -> Result<String, AggregationError> {
    let base = scoring_input_fingerprint(conn, subject_did, skill_id, version)
        .map_err(AggregationError::Inputs)?;
    let inflation = antigaming::inflation_fingerprint(conn)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"alexandria/derived-state-fingerprint/v1");
    hasher.update(base.as_bytes());
    hasher.update(&[0]);
    hasher.update(inflation.as_bytes());
    Ok(hasher.finalize().to_hex().to_string())
}

fn get_derived_skill_state_in_transaction(
    conn: &Connection,
    subject_did: &Did,
    skill_id: &str,
    now: &str,
) -> Result<Option<DerivedSkillState>, AggregationError> {
    let cfg = AggregationConfig::default();
    let fingerprint = state_fingerprint(conn, subject_did.as_str(), skill_id, &cfg.version)?;

    // A cached state is served only while its inputs are unchanged.
    if let Some(state) = read_cached(conn, subject_did, skill_id, &cfg.version, &fingerprint)? {
        return Ok(Some(state));
    }
    refresh_pair(conn, subject_did, skill_id, now, &cfg, &fingerprint)
}

/// Recompute one pair from verified inputs and cache it with the fingerprint
/// it was computed from. No verified input removes the cached state rather
/// than leaving an old score behind.
fn refresh_pair(
    conn: &Connection,
    subject: &Did,
    skill_id: &str,
    now: &str,
    cfg: &AggregationConfig,
    fingerprint: &str,
) -> Result<Option<DerivedSkillState>, AggregationError> {
    let (evidence, dominant_provenance) = load_evidence_for(conn, subject, skill_id, now, cfg)?;
    if evidence.is_empty() {
        conn.execute(
            "DELETE FROM derived_skill_states WHERE subject_did = ?1 AND skill_id = ?2",
            params![subject.as_str(), skill_id],
        )?;
        return Ok(None);
    }
    let state = aggregate_skill_state(subject, skill_id, &evidence, now, cfg);
    upsert_cached(conn, &state, fingerprint, dominant_provenance)?;
    Ok(Some(state))
}

/// Drop states from other calculation versions and recompute cached states
/// whose inputs changed, so cached and direct readers agree.
pub(crate) fn revalidate_cached_states(
    conn: &Connection,
    subject: Option<&str>,
    now: &str,
) -> Result<(), AggregationError> {
    let cfg = AggregationConfig::default();
    conn.execute(
        "DELETE FROM derived_skill_states \
         WHERE calculation_version != ?1 AND (?2 IS NULL OR subject_did = ?2)",
        params![cfg.version, subject],
    )?;
    let mut stmt = conn.prepare(
        "SELECT subject_did, skill_id, input_fingerprint FROM derived_skill_states \
             WHERE ?1 IS NULL OR subject_did = ?1 ORDER BY subject_did, skill_id",
    )?;
    let cached = stmt
        .query_map([subject], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    for (subject, skill, stored) in cached {
        let did = Did(subject);
        let fingerprint = state_fingerprint(conn, did.as_str(), &skill, &cfg.version)?;
        if stored.as_deref() != Some(fingerprint.as_str()) {
            refresh_pair(conn, &did, &skill, now, &cfg, &fingerprint)?;
        }
    }
    Ok(())
}

/// List cached derived states, optionally filtered by subject. States are
/// revalidated against their inputs, but pairs never computed are not
/// computed here; live recomputation is the responsibility of `recompute_all`.
pub fn list_derived_states_impl(
    conn: &Connection,
    subject_did: Option<&str>,
) -> Result<Vec<DerivedSkillState>, AggregationError> {
    crate::db::with_typed_transaction(conn, || {
        let now = now_rfc3339();
        revalidate_cached_states(conn, subject_did, &now)?;
        let mut sql = String::from("SELECT state_json FROM derived_skill_states");
        let mut args: Vec<String> = Vec::new();
        if let Some(s) = subject_did {
            sql.push_str(" WHERE subject_did = ?");
            args.push(s.to_string());
        }
        sql.push_str(" ORDER BY subject_did, skill_id");

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |r| {
            r.get::<_, String>(0)
        })?;
        let mut out = Vec::new();
        for r in rows {
            let json = r?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    })
}

/// Recompute every (subject, skill) pair present in the credentials
/// table and refresh the `derived_skill_states` cache. Returns the
/// number of (subject, skill) pairs processed.
pub fn recompute_all_impl(conn: &Connection, now: &str) -> Result<u32, AggregationError> {
    crate::db::with_typed_transaction(conn, || recompute_all_in_transaction(conn, now))
}

fn recompute_all_in_transaction(conn: &Connection, now: &str) -> Result<u32, AggregationError> {
    let cfg = AggregationConfig::default();
    conn.execute(
        "DELETE FROM derived_skill_states WHERE calculation_version != ?1",
        params![cfg.version],
    )?;
    // Cached pairs are included so a pair whose inputs all disappeared is
    // removed rather than left with its old score.
    let mut stmt = conn.prepare(
        "SELECT subject_did, skill_id FROM credentials \
             WHERE skill_id IS NOT NULL AND revoked = 0 \
             UNION SELECT subject_did, skill_id FROM derived_skill_states \
             ORDER BY 1, 2",
    )?;
    let pairs: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut count = 0u32;
    for (subject, skill) in pairs {
        let did = Did(subject);
        let fingerprint = state_fingerprint(conn, did.as_str(), &skill, &cfg.version)?;
        if refresh_pair(conn, &did, &skill, now, &cfg, &fingerprint)?.is_some() {
            count += 1;
        }
    }
    Ok(count)
}

/// Turn the verified inputs for (subject, skill) into `AggregationInput`s,
/// with the highest provenance tier among them as its snake_case token for
/// UI badges.
/// Only credentials that verify at `verification_time` and whose signed
/// subject, skill and id match their row are scored (see
/// `db::scoring_inputs`). The quality factors (rubric / proctoring /
/// traceability) are derived from the claim's provenance tier via
/// `config.quality_triple`; a claim with no provenance resolves to
/// `(1.0, 1.0, 1.0)`. Inputs the session-status rule rules out are left out
/// here, the one place derived states apply it (see
/// [`super::weights::session_status_counts`]).
fn load_evidence_for(
    conn: &Connection,
    subject: &Did,
    skill_id: &str,
    verification_time: &str,
    config: &AggregationConfig,
) -> Result<(Vec<AggregationInput>, Option<String>), AggregationError> {
    let network_id = &embedded_preprod()
        .map_err(AggregationError::NetworkProfile)?
        .network_id;
    let inputs = verified_skill_inputs(
        conn,
        subject.as_str(),
        skill_id,
        verification_time,
        network_id,
    )
    .map_err(AggregationError::Inputs)?
    .into_iter()
    .filter(VerifiedSkillInput::counts)
    .collect::<Vec<_>>();
    let dominant_provenance = inputs
        .iter()
        .filter_map(|input| input.claim.provenance.as_ref())
        .max()
        .map(|tier| tier.as_str().to_string());
    let evidence = inputs
        .into_iter()
        .map(|input| {
            let self_issued = input.self_issued();
            let attestation = input.attestation();
            let session_status = input.session_status().map(str::to_string);
            let credential_type = parse_credential_type(&input.credential);
            let (rubric, proctoring, traceability) = config.quality_triple(input.claim.provenance);
            let issuer = input.credential.issuer.id().clone();
            let inflation_penalty = if self_issued {
                1.0
            } else {
                let z = antigaming::inflation_z_score(&issuer, conn, credential_type.as_str());
                antigaming::inflation_penalty(z, config)
            };
            AggregationInput {
                credential_id: input.credential_id,
                issuer,
                credential_type,
                raw_score: input.claim.score.clamp(0.0, 1.0),
                issuance_time: input.credential.valid_from,
                expiration_time: input.credential.valid_until,
                rubric_completeness: rubric,
                proctoring_reliability: proctoring,
                evidence_traceability: traceability,
                self_issued,
                attestation,
                session_status,
                inflation_penalty,
            }
        })
        .collect();
    Ok((evidence, dominant_provenance))
}

/// `vc.type_` is `["VerifiableCredential", "<class>"]` per §7. Pull
/// the class string and map it back to `CredentialType` via serde.
fn parse_credential_type(vc: &VerifiableCredential) -> CredentialType {
    for t in &vc.type_ {
        if t == "VerifiableCredential" {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<CredentialType>(&format!("\"{t}\"")) {
            return parsed;
        }
    }
    // Fallback — treat unknown types as the lowest-weight class so
    // they don't accidentally inflate aggregation.
    CredentialType::SelfAssertion
}

fn read_cached(
    conn: &Connection,
    subject: &Did,
    skill_id: &str,
    version: &str,
    fingerprint: &str,
) -> Result<Option<DerivedSkillState>, AggregationError> {
    let row: Option<String> = conn
        .query_row(
            "SELECT state_json FROM derived_skill_states \
             WHERE subject_did = ?1 AND skill_id = ?2 AND calculation_version = ?3 \
               AND input_fingerprint = ?4",
            params![subject.as_str(), skill_id, version, fingerprint],
            |r| r.get(0),
        )
        .optional()?;
    match row {
        Some(s) => Ok(Some(serde_json::from_str(&s)?)),
        None => Ok(None),
    }
}

fn upsert_cached(
    conn: &Connection,
    state: &DerivedSkillState,
    fingerprint: &str,
    dominant_provenance: Option<String>,
) -> Result<(), AggregationError> {
    let json = serde_json::to_string(state)?;
    conn.execute(
        "INSERT INTO derived_skill_states \
         (subject_did, skill_id, calculation_version, raw_score, confidence, \
          trust_score, level, evidence_mass, unique_issuer_clusters, \
          active_evidence_count, state_json, computed_at, dominant_provenance, \
          input_fingerprint) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) \
         ON CONFLICT(subject_did, skill_id, calculation_version) DO UPDATE SET \
            input_fingerprint = excluded.input_fingerprint, \
            raw_score = excluded.raw_score, \
            confidence = excluded.confidence, \
            trust_score = excluded.trust_score, \
            level = excluded.level, \
            evidence_mass = excluded.evidence_mass, \
            unique_issuer_clusters = excluded.unique_issuer_clusters, \
            active_evidence_count = excluded.active_evidence_count, \
            state_json = excluded.state_json, \
            computed_at = excluded.computed_at, \
            dominant_provenance = excluded.dominant_provenance",
        params![
            state.subject.as_str(),
            state.skill_id,
            state.calculation_version,
            state.raw_score,
            state.confidence,
            state.trust_score,
            state.level,
            state.evidence_mass,
            state.unique_issuer_clusters,
            state.active_evidence_count,
            json,
            state.computed_at,
            dominant_provenance,
            fingerprint,
        ],
    )?;

    snapshot_history(conn, state)?;
    Ok(())
}

/// Record a dated snapshot of this state for the decay curve and velocity.
///
/// One row per (subject, skill, day): `INSERT ... ON CONFLICT DO UPDATE` so a
/// second recompute on the same day overwrites that day's snapshot rather
/// than duplicating it, keeping the history one point per day.
fn snapshot_history(conn: &Connection, state: &DerivedSkillState) -> Result<(), AggregationError> {
    conn.execute(
        "INSERT INTO derived_skill_state_history \
         (subject_did, skill_id, snapshot_date, raw_score, confidence, trust_score, \
          level, evidence_mass, computed_at) \
         VALUES (?1, ?2, date(?3), ?4, ?5, ?6, ?7, ?8, ?3) \
         ON CONFLICT(subject_did, skill_id, snapshot_date) DO UPDATE SET \
            raw_score = excluded.raw_score, \
            confidence = excluded.confidence, \
            trust_score = excluded.trust_score, \
            level = excluded.level, \
            evidence_mass = excluded.evidence_mass, \
            computed_at = excluded.computed_at",
        params![
            state.subject.as_str(),
            state.skill_id,
            state.computed_at,
            state.raw_score,
            state.confidence,
            state.trust_score,
            state.level,
            state.evidence_mass,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{self, IssueCredentialRequest};
    use crate::crypto::did::test_did as derive_did_key;
    use crate::db::scoring_inputs::test_support::{
        store_attested_credential, with_test_trust, Evidence, TestCredential,
    };
    use crate::db::Database;
    use crate::domain::vc::{Claim, CredentialType, SkillClaim, VerifiableCredential};
    use ed25519_dalek::SigningKey;

    const NOW: &str = "2026-04-13T00:00:00Z";

    fn key(role: &str) -> SigningKey {
        let mut bytes = [0u8; 32];
        let b = role.as_bytes();
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = b[i % b.len().max(1)];
        }
        SigningKey::from_bytes(&bytes)
    }

    fn setup_with(skill: &str, score: f64) -> (Database, Did, String) {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let issuer_key = key("issuer");
        let issuer = crate::credentials::Issuer::from_key(issuer_key.clone());
        let subject = derive_did_key(&key("subject"));
        let req = IssueCredentialRequest {
            credential_type: CredentialType::FormalCredential,
            subject: subject.clone(),
            claim: Claim::Skill(SkillClaim {
                skill_id: skill.into(),
                level: 4,
                score,
                evidence_refs: vec![],
                rubric_version: Some("v1".into()),
                assessment_method: Some("exam".into()),
                provenance: None,
            }),
            evidence_refs: vec![],
            expiration_date: None,
            supersedes: None,
            integrity_session_id: None,
            integrity_policy: None,
        };
        credentials::issue(db.conn(), &issuer, &req, NOW).unwrap();
        (db, subject, skill.to_string())
    }

    /// Every declared type a scoring input can carry. `EntitlementCredential`
    /// is absent because the default verification policy never accepts it as
    /// a scoring input, whoever signs it.
    const SCORED_TYPES: [CredentialType; 6] = [
        CredentialType::FormalCredential,
        CredentialType::AssessmentCredential,
        CredentialType::AttestationCredential,
        CredentialType::RoleCredential,
        CredentialType::DerivedCredential,
        CredentialType::SelfAssertion,
    ];

    fn skill_request(
        credential_type: CredentialType,
        subject: &Did,
        score: f64,
    ) -> IssueCredentialRequest {
        IssueCredentialRequest {
            credential_type,
            subject: subject.clone(),
            claim: Claim::Skill(SkillClaim {
                skill_id: "skill_provenance".into(),
                level: 3,
                score,
                evidence_refs: vec![],
                rubric_version: None,
                assessment_method: None,
                provenance: None,
            }),
            evidence_refs: vec![],
            expiration_date: None,
            supersedes: None,
            integrity_session_id: None,
            integrity_policy: None,
        }
    }

    /// The derived state for a learner holding the given credentials, each
    /// `(signing key, declared type, score)`, all about the learner.
    fn state_for(credentials: &[(&SigningKey, CredentialType, f64)]) -> DerivedSkillState {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let subject = derive_did_key(&key("subject"));
        for (signer, credential_type, score) in credentials {
            let issuer = crate::credentials::Issuer::from_key((*signer).clone());
            credentials::issue(
                db.conn(),
                &issuer,
                &skill_request(*credential_type, &subject, *score),
                NOW,
            )
            .unwrap();
        }
        get_derived_skill_state_impl(db.conn(), &subject, "skill_provenance", NOW)
            .unwrap()
            .expect("derived state")
    }

    #[test]
    fn a_self_issued_credential_of_any_type_scores_as_a_self_assertion() {
        // Weight follows who signed, not the declared type: a learner who
        // signs their own `AssessmentCredential` must not outweigh an
        // organisation-signed `RoleCredential`.
        let learner = key("subject");
        let organisation = key("organisation");
        let with_own = |declared: CredentialType| {
            state_for(&[
                (&organisation, CredentialType::RoleCredential, 0.5),
                (&learner, declared, 1.0),
            ])
        };
        let baseline = with_own(CredentialType::SelfAssertion);
        for declared in SCORED_TYPES {
            let state = with_own(declared);
            assert!(
                (state.raw_score - baseline.raw_score).abs() < 1e-12
                    && (state.evidence_mass - baseline.evidence_mass).abs() < 1e-12
                    && (state.trust_score - baseline.trust_score).abs() < 1e-12
                    && state.unique_issuer_clusters == baseline.unique_issuer_clusters,
                "self-issued {declared:?} scored {state:?}, a self-assertion {baseline:?}"
            );
        }
        // Worked example (§25.1 weights, default issuer prior 0.8, fresh,
        // full quality): Role 0.8·0.60 = 0.48 at 0.5, self-claim
        // 0.8·0.25 = 0.20 at 1.0 ⇒ Q = (0.24 + 0.20) / 0.68.
        assert!((baseline.evidence_mass - 0.68).abs() < 1e-9);
        assert!((baseline.raw_score - 0.44 / 0.68).abs() < 1e-9);
        assert_eq!(baseline.unique_issuer_clusters, 1);
    }

    #[test]
    fn an_issuer_signed_credential_keeps_its_declared_type_weight() {
        // §25.1 class weights under the default issuer prior 0.8, fresh and
        // at full quality, so the evidence mass is 0.8 · w_type.
        let organisation = key("organisation");
        let expected = [
            (CredentialType::FormalCredential, 1.00),
            (CredentialType::AssessmentCredential, 0.90),
            (CredentialType::AttestationCredential, 0.35),
            (CredentialType::RoleCredential, 0.60),
            (CredentialType::DerivedCredential, 0.00),
            (CredentialType::SelfAssertion, 0.25),
        ];
        for (declared, class_weight) in expected {
            let state = state_for(&[(&organisation, declared, 0.7)]);
            assert!(
                (state.evidence_mass - 0.8 * class_weight).abs() < 1e-9,
                "issuer-signed {declared:?} has mass {}",
                state.evidence_mass
            );
        }
    }

    #[test]
    fn a_state_cached_under_the_type_weight_rule_is_recomputed_on_read() {
        // Calculation version 1.2 weighted a self-issued credential by its
        // declared type. A state it cached, with a fingerprint that still
        // matches its inputs, must not outlive the provenance rule.
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let learner = key("subject");
        let subject = derive_did_key(&learner);
        let issuer = crate::credentials::Issuer::from_key(learner);
        let request = skill_request(CredentialType::AssessmentCredential, &subject, 1.0);
        credentials::issue(db.conn(), &issuer, &request, NOW).unwrap();

        let old_version = "1.2";
        let mut stale = get_derived_skill_state_impl(db.conn(), &subject, "skill_provenance", NOW)
            .unwrap()
            .expect("derived state");
        stale.calculation_version = old_version.into();
        stale.evidence_mass = 0.8 * 0.90;
        db.conn()
            .execute("DELETE FROM derived_skill_states", [])
            .unwrap();
        let fingerprint =
            scoring_input_fingerprint(db.conn(), subject.as_str(), "skill_provenance", old_version)
                .unwrap();
        upsert_cached(db.conn(), &stale, &fingerprint, None).unwrap();

        let read = get_derived_skill_state_impl(db.conn(), &subject, "skill_provenance", NOW)
            .unwrap()
            .expect("derived state");

        assert_ne!(read.calculation_version, old_version);
        assert!(
            (read.evidence_mass - 0.8 * 0.25).abs() < 1e-9,
            "expected the self-claim weight, got mass {}",
            read.evidence_mass
        );
    }

    /// One credential about the learner for [`attested_state`]: who signs
    /// it, the session status its integrity assertion states and the
    /// attestation evidence it carries.
    struct Held<'a> {
        signer: &'a SigningKey,
        session_status: &'a str,
        evidence: Evidence,
        score: f64,
    }

    /// The learner's derived state from credentials carrying integrity
    /// assertions, read with the synthetic attestation trust inputs, or `None`
    /// when nothing counts.
    fn attested_state(held: &[Held<'_>]) -> Option<DerivedSkillState> {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let subject = derive_did_key(&key("subject"));
        for (index, credential) in held.iter().enumerate() {
            store_attested_credential(
                &db,
                &TestCredential {
                    id: &format!("held-{index}"),
                    signer: credential.signer,
                    subject: &subject,
                    credential_type: "AssessmentCredential",
                    skill_id: "skill_attested",
                    level: 3,
                    score: credential.score,
                    valid_from: NOW,
                    session_status: credential.session_status,
                    evidence: credential.evidence,
                },
            );
        }
        with_test_trust(|| {
            get_derived_skill_state_impl(db.conn(), &subject, "skill_attested", NOW).unwrap()
        })
    }

    fn own(session_status: &str, evidence: Evidence) -> Held<'_> {
        static LEARNER: std::sync::OnceLock<SigningKey> = std::sync::OnceLock::new();
        Held {
            signer: LEARNER.get_or_init(|| key("subject")),
            session_status,
            evidence,
            score: 0.9,
        }
    }

    #[test]
    fn credential_bound_evidence_raises_a_self_claim_to_the_attested_weight() {
        // Default issuer prior 0.8, fresh, full quality: the mass is
        // 0.8 · w. The attested weight 0.30 sits above the self-claim
        // weight (0.25) and below the lowest issuer-signed evidence class,
        // AttestationCredential (0.35).
        let state = attested_state(&[own("completed", Evidence::CredentialBound)]).unwrap();
        assert!(
            (state.evidence_mass - 0.8 * 0.30).abs() < 1e-9,
            "mass {}",
            state.evidence_mass
        );
        assert_eq!(state.unique_issuer_clusters, 0, "still no issuer cluster");
    }

    #[test]
    fn a_companion_attested_self_claim_weighs_as_a_plain_self_claim() {
        // A paired phone vouches for itself, not for the desktop that
        // produced the figures: the self-claim weight (mass 0.8 · 0.25), and
        // the session status stays the holder's word.
        let completed = attested_state(&[own("completed", Evidence::CompanionBound)]).unwrap();
        assert!(
            (completed.evidence_mass - 0.8 * 0.25).abs() < 1e-9,
            "mass {}",
            completed.evidence_mass
        );
        for status in ["suspended", "flagged"] {
            let state = attested_state(&[own(status, Evidence::CompanionBound)]).unwrap();
            assert_same_score(&state, &completed, status);
        }
    }

    fn organisation(session_status: &str) -> Held<'_> {
        static ORGANISATION: std::sync::OnceLock<SigningKey> = std::sync::OnceLock::new();
        Held {
            signer: ORGANISATION.get_or_init(|| key("organisation")),
            session_status,
            evidence: Evidence::NotSupplied,
            score: 0.5,
        }
    }

    /// Two states score identically: same score, mass, confidence and
    /// active evidence.
    fn assert_same_score(left: &DerivedSkillState, right: &DerivedSkillState, context: &str) {
        assert!(
            (left.raw_score - right.raw_score).abs() < 1e-12
                && (left.evidence_mass - right.evidence_mass).abs() < 1e-12
                && (left.trust_score - right.trust_score).abs() < 1e-12
                && left.unique_issuer_clusters == right.unique_issuer_clusters
                && left.active_evidence_count == right.active_evidence_count,
            "{context}: {left:?} vs {right:?}"
        );
    }

    #[test]
    fn a_credential_bound_self_claim_in_a_suspended_or_flagged_session_contributes_nothing() {
        let baseline = attested_state(&[organisation("completed")]).unwrap();
        for status in ["suspended", "flagged"] {
            let state = attested_state(&[
                organisation("completed"),
                own(status, Evidence::CredentialBound),
            ])
            .unwrap();
            assert_same_score(&state, &baseline, status);
        }
        // Alone, nothing counts: no derived state at all.
        assert!(attested_state(&[own("flagged", Evidence::CredentialBound)]).is_none());
        // A session under review counts in full.
        let review = attested_state(&[own("review", Evidence::CredentialBound)]).unwrap();
        assert!(
            (review.evidence_mass - 0.8 * 0.30).abs() < 1e-9,
            "review mass {}",
            review.evidence_mass
        );
    }

    #[test]
    fn a_self_claim_nobody_vouches_for_ignores_its_session_status() {
        // Without credential-bound evidence the status is the holder's word:
        // a suspended session scores exactly as a completed one, at the
        // self-claim weight (mass 0.8 · 0.25).
        for evidence in [Evidence::NotSupplied, Evidence::SessionBound] {
            let completed = attested_state(&[own("completed", evidence)]).unwrap();
            assert!(
                (completed.evidence_mass - 0.8 * 0.25).abs() < 1e-9,
                "{evidence:?} mass {}",
                completed.evidence_mass
            );
            for status in ["suspended", "flagged", "review"] {
                let state = attested_state(&[own(status, evidence)]).unwrap();
                assert_same_score(&state, &completed, &format!("{evidence:?} {status}"));
            }
        }
    }

    #[test]
    fn an_issuer_signed_credential_from_a_suspended_or_flagged_session_contributes_nothing() {
        let baseline = attested_state(&[own("completed", Evidence::NotSupplied)]).unwrap();
        for status in ["flagged", "suspended"] {
            let state = attested_state(&[
                own("completed", Evidence::NotSupplied),
                organisation(status),
            ])
            .unwrap();
            assert_same_score(&state, &baseline, status);
        }
        let review = attested_state(&[organisation("review")]).unwrap();
        assert!(
            (review.evidence_mass - 0.8 * 0.90).abs() < 1e-9,
            "review mass {}",
            review.evidence_mass
        );
        assert_eq!(review.unique_issuer_clusters, 1);
    }

    #[test]
    fn a_state_cached_before_the_attested_weight_is_recomputed_on_read() {
        // Calculation version 1.3 weighed a credential-bound self-claim as a
        // plain self-claim and ignored session status. A state it cached,
        // with a fingerprint that still matches its inputs, must not outlive
        // the attested rule.
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let learner = key("subject");
        let subject = derive_did_key(&learner);
        store_attested_credential(
            &db,
            &TestCredential {
                id: "attested",
                signer: &learner,
                subject: &subject,
                credential_type: "AssessmentCredential",
                skill_id: "skill_attested",
                level: 3,
                score: 0.9,
                valid_from: NOW,
                session_status: "completed",
                evidence: Evidence::CredentialBound,
            },
        );
        with_test_trust(|| {
            let old_version = "1.3";
            let mut stale =
                get_derived_skill_state_impl(db.conn(), &subject, "skill_attested", NOW)
                    .unwrap()
                    .expect("derived state");
            stale.calculation_version = old_version.into();
            stale.evidence_mass = 0.8 * 0.25;
            db.conn()
                .execute("DELETE FROM derived_skill_states", [])
                .unwrap();
            let fingerprint = scoring_input_fingerprint(
                db.conn(),
                subject.as_str(),
                "skill_attested",
                old_version,
            )
            .unwrap();
            upsert_cached(db.conn(), &stale, &fingerprint, None).unwrap();

            let read = get_derived_skill_state_impl(db.conn(), &subject, "skill_attested", NOW)
                .unwrap()
                .expect("derived state");

            assert_ne!(read.calculation_version, old_version);
            assert!(
                (read.evidence_mass - 0.8 * 0.30).abs() < 1e-9,
                "expected the attested weight, got mass {}",
                read.evidence_mass
            );
        });
    }

    #[test]
    fn get_derived_skill_state_with_no_credentials_returns_none() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let s = get_derived_skill_state_impl(
            db.conn(),
            &Did("did:key:zUnknown".into()),
            "skill_x",
            NOW,
        )
        .unwrap();
        assert!(s.is_none());
    }

    #[test]
    fn get_derived_skill_state_caches_first_call() {
        // First call computes + caches; second call hits the cache.
        // Verify the row is present in derived_skill_states.
        let (db, subject, skill) = setup_with("skill_cache_test", 0.85);
        let first = get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
            .unwrap()
            .expect("derived state");
        let cached: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM derived_skill_states \
                 WHERE subject_did = ?1 AND skill_id = ?2",
                params![subject.as_str(), skill],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cached, 1);
        assert!(first.raw_score > 0.0);
        // Idempotent re-call.
        let second = get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
            .unwrap()
            .expect("re-call");
        assert_eq!(first.raw_score, second.raw_score);
    }

    fn cached_rows(db: &Database, subject: &Did, skill: &str) -> i64 {
        db.conn()
            .query_row(
                "SELECT COUNT(*) FROM derived_skill_states \
                 WHERE subject_did = ?1 AND skill_id = ?2",
                params![subject.as_str(), skill],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn revoking_the_last_input_removes_the_cached_state_for_every_reader() {
        let (db, subject, skill) = setup_with("skill_revoked", 0.8);
        assert!(
            get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
                .unwrap()
                .is_some()
        );
        assert_eq!(cached_rows(&db, &subject, &skill), 1);

        db.conn()
            .execute("UPDATE credentials SET revoked = 1", [])
            .unwrap();

        // The cached reader notices the changed inputs instead of serving the
        // old score, and agrees with a direct recomputation.
        assert!(list_derived_states_impl(db.conn(), Some(subject.as_str()))
            .unwrap()
            .is_empty());
        assert_eq!(cached_rows(&db, &subject, &skill), 0);
        assert!(
            get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
                .unwrap()
                .is_none()
        );
        assert_eq!(recompute_all_impl(db.conn(), NOW).unwrap(), 0);
    }

    #[test]
    fn a_row_whose_signed_body_was_altered_is_not_scored() {
        let (db, subject, skill) = setup_with("skill_tampered", 0.3);
        let before = get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
            .unwrap()
            .expect("verified state");

        db.conn()
            .execute(
                "UPDATE credentials SET signed_vc_json = \
                 json_set(signed_vc_json, '$.credentialSubject.score', 1.0)",
                [],
            )
            .unwrap();

        assert!(before.raw_score < 0.5);
        assert!(
            get_derived_skill_state_impl(db.conn(), &subject, &skill, NOW)
                .unwrap()
                .is_none()
        );
        assert_eq!(cached_rows(&db, &subject, &skill), 0);
    }

    #[test]
    fn stale_cached_states_from_other_versions_are_dropped() {
        let (db, subject, skill) = setup_with("skill_versions", 0.8);
        recompute_all_impl(db.conn(), NOW).unwrap();
        db.conn()
            .execute(
                "UPDATE derived_skill_states SET calculation_version = 'retired'",
                [],
            )
            .unwrap();

        let states = list_derived_states_impl(db.conn(), Some(subject.as_str())).unwrap();

        assert!(states.is_empty());
        assert_eq!(cached_rows(&db, &subject, &skill), 0);
    }

    #[test]
    fn list_derived_states_returns_cached_only() {
        // list_* MUST NOT trigger recomputation — it surfaces the
        // cached snapshot. Calling it without get_* first should
        // return empty even though credentials exist.
        let (db, _subject, _skill) = setup_with("skill_list_test", 0.9);
        let empty = list_derived_states_impl(db.conn(), None).unwrap();
        assert!(empty.is_empty(), "list must not auto-compute");
    }

    #[test]
    fn an_unreadable_cached_state_is_a_decoding_error() {
        let (db, subject, skill) = setup_with("skill_corrupt_test", 0.9);
        get_derived_skill_state_impl(db.conn(), &subject, &skill, &now_rfc3339()).unwrap();
        db.conn()
            .execute(
                "UPDATE derived_skill_states SET state_json = 'not json'",
                [],
            )
            .unwrap();
        assert!(matches!(
            list_derived_states_impl(db.conn(), None),
            Err(AggregationError::Json(_))
        ));
    }

    #[test]
    fn recompute_all_populates_cache_for_every_pair() {
        let (db, subject, skill) = setup_with("skill_recompute_test", 0.75);
        let n = recompute_all_impl(db.conn(), NOW).unwrap();
        assert_eq!(n, 1);
        let states = list_derived_states_impl(db.conn(), Some(subject.as_str())).unwrap();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].skill_id, skill);
        assert_eq!(
            states[0].calculation_version,
            AggregationConfig::default().version
        );
    }

    #[test]
    fn parse_credential_type_handles_known_classes() {
        let claim = Claim::Skill(SkillClaim {
            skill_id: "x".into(),
            level: 1,
            score: 0.0,
            evidence_refs: vec![],
            rubric_version: None,
            assessment_method: None,
            provenance: None,
        });
        let vc = VerifiableCredential {
            issuer_did_document: None,
            context: vec![],
            id: Some("x".into()),
            type_: vec![
                "VerifiableCredential".into(),
                "AttestationCredential".into(),
            ],
            issuer: Did("did:key:zI".into()).into(),
            valid_from: NOW.into(),
            valid_until: None,
            credential_subject: claim.into_subject(Did("did:key:zS".into())),
            credential_status: None,
            terms_of_use: None,
            witness: None,
            integrity: None,
            evidence: Vec::new(),
            related_resource: Vec::new(),
            proof: crate::domain::vc::Proof::unsigned_set(NOW),
        };
        assert_eq!(
            parse_credential_type(&vc),
            CredentialType::AttestationCredential
        );
    }

    fn history(db: &Database, subject: &Did, skill: &str) -> Vec<(String, f64)> {
        db.conn()
            .prepare(
                "SELECT snapshot_date, trust_score FROM derived_skill_state_history                   WHERE subject_did = ?1 AND skill_id = ?2 ORDER BY snapshot_date",
            )
            .unwrap()
            .query_map(params![subject.as_str(), skill], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect()
    }

    #[test]
    fn recompute_at_a_later_time_lowers_confidence() {
        // The whole point of 1.6: a credential earned long ago is worth less
        // now. Recomputing at a later `now` must decay trust, with no new
        // evidence — otherwise displayed confidence is frozen at issuance.
        let (db, subject, skill) = setup_with("skill_decay", 0.9);

        recompute_all_impl(db.conn(), "2026-04-13T00:00:00Z").unwrap();
        let fresh =
            get_derived_skill_state_impl(db.conn(), &subject, &skill, "2026-04-13T00:00:00Z")
                .unwrap()
                .unwrap()
                .trust_score;

        // Four years later, same evidence.
        recompute_all_impl(db.conn(), "2030-04-13T00:00:00Z").unwrap();
        let stale =
            get_derived_skill_state_impl(db.conn(), &subject, &skill, "2030-04-13T00:00:00Z")
                .unwrap()
                .unwrap()
                .trust_score;

        assert!(
            stale < fresh,
            "trust should decay over time: {stale} !< {fresh}"
        );
    }

    #[test]
    fn recompute_records_a_dated_history_snapshot() {
        let (db, subject, skill) = setup_with("skill_hist", 0.8);
        recompute_all_impl(db.conn(), "2026-04-13T00:00:00Z").unwrap();

        let h = history(&db, &subject, &skill);
        assert_eq!(h.len(), 1, "one snapshot after one recompute");
        assert_eq!(h[0].0, "2026-04-13", "snapshot dated to the recompute day");
    }

    #[test]
    fn same_day_recompute_overwrites_rather_than_duplicates() {
        let (db, subject, skill) = setup_with("skill_sameday", 0.8);
        recompute_all_impl(db.conn(), "2026-04-13T09:00:00Z").unwrap();
        recompute_all_impl(db.conn(), "2026-04-13T18:00:00Z").unwrap();

        let h = history(&db, &subject, &skill);
        assert_eq!(
            h.len(),
            1,
            "two recomputes on one day are one history point"
        );
    }

    #[test]
    fn history_accumulates_one_point_per_day() {
        let (db, subject, skill) = setup_with("skill_curve", 0.9);
        for day in ["2026-04-13", "2027-04-13", "2028-04-13"] {
            recompute_all_impl(db.conn(), &format!("{day}T00:00:00Z")).unwrap();
        }
        let h = history(&db, &subject, &skill);
        assert_eq!(h.len(), 3, "three distinct days, three points");
        // Trust falls across the snapshots as the evidence ages.
        assert!(h[0].1 > h[2].1, "the curve should decline: {:?}", h);
    }

    #[test]
    fn inflating_issuer_is_penalized_and_cache_refreshes_when_population_shifts() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let inflater = crate::credentials::Issuer::from_key(key("inflater"));
        let strict = crate::credentials::Issuer::from_key(key("strict-peer"));
        let alice = derive_did_key(&key("alice"));

        // Alice holds one credential from `inflater` (0.99); with no peer baseline yet,
        // inflation z-score is 0 so mass is full 0.8 * 0.90 = 0.72.
        credentials::issue(
            db.conn(),
            &inflater,
            &skill_request(CredentialType::AssessmentCredential, &alice, 0.99),
            NOW,
        )
        .unwrap();
        let before = get_derived_skill_state_impl(db.conn(), &alice, "skill_provenance", NOW)
            .unwrap()
            .expect("initial derived state");
        assert!((before.evidence_mass - 0.8 * 0.90).abs() < 1e-9);

        // Give `inflater` a second high score (for another learner) and seed a larger
        // baseline of normal-scoring credentials from `strict` so `inflater` has z > 1.5.
        let bob = derive_did_key(&key("bob"));
        credentials::issue(
            db.conn(),
            &inflater,
            &skill_request(CredentialType::AssessmentCredential, &bob, 0.99),
            "2026-04-13T00:01:00Z",
        )
        .unwrap();
        for i in 0..10 {
            let learner = derive_did_key(&key(&format!("peer-learner-{i}")));
            let score = 0.40 + (i % 3) as f64 * 0.05;
            credentials::issue(
                db.conn(),
                &strict,
                &skill_request(CredentialType::AssessmentCredential, &learner, score),
                &format!("2026-04-13T00:{:02}:00Z", i + 2),
            )
            .unwrap();
        }

        // Reading Alice's cached state must detect the shifted inflation fingerprint
        // and apply `inflation_penalty` < 1.0.
        let after = get_derived_skill_state_impl(db.conn(), &alice, "skill_provenance", NOW)
            .unwrap()
            .expect("recomputed derived state");
        assert!(
            after.evidence_mass < before.evidence_mass - 1e-3,
            "expected penalized mass < {}, got {}",
            before.evidence_mass,
            after.evidence_mass
        );
    }
}
