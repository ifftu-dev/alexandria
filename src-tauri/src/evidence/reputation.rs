//! Reputation engine (post-VC-first rebuild).
//!
//! The legacy engine (~1400 LOC) computed instructor attribution from
//! `evidence_records` → `skill_assessments` → `courses` joins plus a
//! distribution-metrics pipeline. Those input tables are gone. The
//! VC-first replacement derives the same high-level signal — one
//! `learner` row per (subject, skill, level) and one `instructor` row
//! per (issuer, skill, level) — directly from `credentials`:
//!
//! * **Learner reputation**: for every skill-kind VC that verifies now and
//!   whose signed subject, skill and id match its row, the subject
//!   accumulates a reputation row at (skill, level) whose score mirrors
//!   the highest `SkillClaim.score` observed.
//! * **Instructor reputation**: only credentials classified as verified
//!   issuer-signed — a distinct issuer's valid signature over someone
//!   else's claim — credit that issuer, whose row at (skill, level) is the
//!   mean of the scores they issued. Self-asserted, self-witnessed and
//!   course-endorsed self-claims contribute only to the learner row. Issuer
//!   inequality alone is not the test; the signature is.
//!
//! Samples come from `db::scoring_inputs`, never from stored JSON alone. A
//! row whose verified sample becomes empty is marked excluded rather than
//! rewritten with a zero score. Each row records a fingerprint of the inputs
//! it was computed from, and readers call [`revalidate_rows`] first, so a row
//! whose inputs were revoked, altered or removed is recomputed before it is
//! presented.
//!
//! Distribution metrics (median, p25/p75, variance, learner count)
//! are computed over the sampled scores backing each row — instructor
//! rows distribute over the scores they've issued across distinct
//! learners; learner rows distribute over the scores they've been
//! awarded across distinct issuers. They are persisted to the
//! `median_impact`, `impact_p25`, `impact_p75`, `learner_count`, and
//! `impact_variance` columns; a sample-size confidence is derived from
//! `learner_count` on read (see `commands::reputation`).
//!
//! Entry point: [`on_credential_accepted`]. Callers — the VC
//! acceptance paths in `credentials::issue`, `credentials::receive`, and
//! `credentials::auto` — invoke it after a credential
//! lands. `recompute_for_subject` is available for full rebuild from
//! scratch (seeds/tests).

use rusqlite::{params, Connection, OptionalExtension};

use crate::crypto::hash::entity_id;
use crate::db::opinion_eligibility::verification_time_now;
use crate::db::scoring_inputs::{
    issued_input_fingerprint, scoring_input_fingerprint, verified_issued_skill_inputs,
    verified_skill_inputs, VerifiedSkillInput,
};
use crate::network_profile::embedded_preprod;

/// The computation spec stamped on rows this engine writes. It is part of
/// every row's input fingerprint, so changing it recomputes stored rows.
/// v5: a suspended or flagged session that an issuer or `device_attested`
/// attestation evidence vouches for no longer enters a row.
pub(crate) const COMPUTATION_SPEC: &str = "v5-session-status";

/// Shrinkage smoothing constant for sample-size confidence:
/// `confidence = n / (n + K)` where `n` is the distinct-counterparty
/// (`learner_count`) sample size. Shared by `commands::reputation` and
/// `commands::snapshot` so reads and snapshots report identical confidence.
pub(crate) const CONFIDENCE_SMOOTHING: f64 = 5.0;

pub(crate) fn sample_confidence(learner_count: Option<i64>) -> f64 {
    let n = learner_count.unwrap_or(0).max(0) as f64;
    n / (n + CONFIDENCE_SMOOTHING)
}

/// Map a SkillClaim integer level (0..=5) to the canonical string.
pub fn level_to_str(level: i64) -> &'static str {
    match level {
        0 => "remember",
        1 => "understand",
        2 => "apply",
        3 => "analyze",
        4 => "evaluate",
        5 => "create",
        _ => "remember",
    }
}

/// Called whenever a credential is accepted into the local store.
/// Pure function — no network, no vault, no async.
pub fn on_credential_accepted(conn: &Connection, credential_id: &str) -> Result<(), String> {
    crate::db::with_transaction(conn, || {
        on_credential_accepted_in_transaction(conn, credential_id)
    })
}

fn on_credential_accepted_in_transaction(
    conn: &Connection,
    credential_id: &str,
) -> Result<(), String> {
    let Some(cred) = load_credential_row(conn, credential_id)? else {
        return Err(format!("credential not found: {credential_id}"));
    };
    // We only reward skill-kind credentials; role and custom claims
    // don't carry proficiency signal.
    if cred.claim_kind != "skill" {
        return Ok(());
    }
    let Some((level, skill_id)) = skill_fields(&cred)? else {
        return Ok(());
    };

    refresh_actor_row(conn, "learner", &cred.subject_did, &skill_id, level)?;

    if cred.issuer_did != cred.subject_did {
        refresh_actor_row(conn, "instructor", &cred.issuer_did, &skill_id, level)?;
    }
    Ok(())
}

/// Rebuild every reputation row that could be derived from `subject_did`
/// (as learner or as issuer) by replaying every accepted credential.
/// Useful for tests and for seed-time reconciliation.
pub fn recompute_for_subject(conn: &Connection, subject_did: &str) -> Result<(), String> {
    // Learner-side: clear and replay rows where actor == subject_did.
    conn.execute(
        "DELETE FROM reputation_assertions WHERE actor_address = ?1 AND role = 'learner'",
        params![subject_did],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM reputation_assertions WHERE actor_address = ?1 AND role = 'instructor'",
        params![subject_did],
    )
    .map_err(|e| e.to_string())?;

    // Pull every credential where subject_did is the subject, plus
    // every credential they've issued to someone else.
    let mut stmt = conn
        .prepare(
            "SELECT id FROM credentials \
             WHERE (subject_did = ?1 OR issuer_did = ?1) \
               AND revoked = 0 \
             ORDER BY issuance_date ASC",
        )
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = stmt
        .query_map(params![subject_did], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    for id in ids {
        on_credential_accepted(conn, &id)?;
    }
    Ok(())
}

// ---------- internal ----------

/// Recompute stored rows whose inputs changed since they were computed, so no
/// reader presents a row backed by a revoked, altered or removed credential.
/// Rows are recomputed in place under their stored id. A row whose verified
/// sample is empty stays stored but excluded, and a row with no recomputable
/// shape is excluded. `actor` limits the pass to one actor's rows.
pub fn revalidate_rows(conn: &Connection, actor: Option<&str>) -> Result<(), String> {
    crate::db::with_transaction(conn, || revalidate_rows_in_transaction(conn, actor))
}

struct StoredRow {
    id: String,
    actor_did: String,
    role: String,
    skill_id: Option<String>,
    level: Option<String>,
    fingerprint: Option<String>,
    excluded: bool,
}

fn revalidate_rows_in_transaction(conn: &Connection, actor: Option<&str>) -> Result<(), String> {
    let mut statement = conn
        .prepare(
            "SELECT id, actor_address, role, skill_id, proficiency_level, \
                    input_fingerprint, input_policy_state \
             FROM reputation_assertions \
             WHERE ?1 IS NULL OR actor_address = ?1 ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([actor], |row| {
            Ok(StoredRow {
                id: row.get(0)?,
                actor_did: row.get(1)?,
                role: row.get(2)?,
                skill_id: row.get(3)?,
                level: row.get(4)?,
                fingerprint: row.get(5)?,
                excluded: row.get::<_, String>(6)? == "excluded",
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(statement);

    for stored in rows {
        let level = stored
            .level
            .as_deref()
            .and_then(|level| (0..=5).find(|n| level_to_str(*n) == level));
        let recomputable = matches!(stored.role.as_str(), "learner" | "instructor");
        let shape = match (stored.skill_id.as_deref(), level) {
            (Some(skill_id), Some(level)) if recomputable => Some((skill_id, level)),
            _ => None,
        };
        let Some((skill_id, level)) = shape else {
            if !stored.excluded {
                conn.execute(
                    "UPDATE reputation_assertions SET input_policy_state = 'excluded' \
                     WHERE id = ?1",
                    [&stored.id],
                )
                .map_err(|e| e.to_string())?;
            }
            continue;
        };
        let fingerprint = row_input_fingerprint(conn, &stored.role, &stored.actor_did, skill_id)?;
        if stored.fingerprint.as_deref() == Some(fingerprint.as_str()) {
            continue;
        }
        recompute_row(
            conn,
            &RowInputs {
                id: &stored.id,
                role: &stored.role,
                actor_did: &stored.actor_did,
                skill_id,
                level,
                fingerprint: &fingerprint,
            },
        )?;
    }
    Ok(())
}

struct CredentialRow {
    issuer_did: String,
    subject_did: String,
    claim_kind: String,
    signed_vc_json: String,
}

fn load_credential_row(
    conn: &Connection,
    credential_id: &str,
) -> Result<Option<CredentialRow>, String> {
    conn.query_row(
        "SELECT issuer_did, subject_did, claim_kind, signed_vc_json \
         FROM credentials WHERE id = ?1 AND revoked = 0",
        params![credential_id],
        |row| {
            Ok(CredentialRow {
                issuer_did: row.get(0)?,
                subject_did: row.get(1)?,
                claim_kind: row.get(2)?,
                signed_vc_json: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Extract `(level, skill_id)` from a SkillClaim VC payload. Reads the W3C VC
/// v2 inline subject properties (`skillId`, `level`); returns `None` when the
/// JSON is a different claim shape. Scores come from the verified sample.
fn skill_fields(cred: &CredentialRow) -> Result<Option<(i64, String)>, String> {
    let value: serde_json::Value = serde_json::from_str(&cred.signed_vc_json)
        .map_err(|e| format!("parse signed_vc_json: {e}"))?;
    let subject = value
        .pointer("/credentialSubject")
        .ok_or_else(|| "missing credentialSubject".to_string())?;
    let Some(skill_id) = subject.get("skillId").and_then(|v| v.as_str()) else {
        // Not a skill credential — no marker property.
        return Ok(None);
    };
    let level = subject
        .get("level")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| "skill claim missing integer level".to_string())?;
    Ok(Some((level, skill_id.to_string())))
}

/// A computed distribution over a set of sampled scores.
#[derive(Debug, Clone, PartialEq)]
pub struct Distribution {
    pub median: f64,
    pub p25: f64,
    pub p75: f64,
    pub variance: f64,
}

/// Compute median / quartiles / population variance over `scores`
/// using linear interpolation between closest ranks (numpy "linear"
/// / Excel `PERCENTILE.INC`). Empty input yields all-zero metrics.
pub fn compute_distribution(scores: &[f64]) -> Distribution {
    if scores.is_empty() {
        return Distribution {
            median: 0.0,
            p25: 0.0,
            p75: 0.0,
            variance: 0.0,
        };
    }
    let mut sorted = scores.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let percentile = |q: f64| -> f64 {
        let n = sorted.len();
        if n == 1 {
            return sorted[0];
        }
        let rank = q * (n - 1) as f64;
        let lo = rank.floor() as usize;
        let hi = rank.ceil() as usize;
        let frac = rank - lo as f64;
        sorted[lo] + (sorted[hi] - sorted[lo]) * frac
    };

    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let variance = sorted.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / sorted.len() as f64;

    Distribution {
        median: percentile(0.5),
        p25: percentile(0.25),
        p75: percentile(0.75),
        variance,
    }
}

/// The verified credentials backing one reputation row, ordered by
/// credential id. `learner` rows use every verified credential about the
/// actor at (skill, level); `instructor` rows use only credentials the actor
/// verifiably issued to someone else. An input the session-status rule rules
/// out (a suspended or flagged session an issuer or credential-bound evidence
/// vouches for) is left out of both. Reputation and snapshot evidence share
/// this set so their counts cannot diverge.
pub(crate) fn verified_reputation_inputs(
    conn: &Connection,
    role: &str,
    actor_did: &str,
    skill_id: &str,
    level: i64,
) -> Result<Vec<VerifiedSkillInput>, String> {
    let network_id = &embedded_preprod()
        .map_err(|error| error.to_string())?
        .network_id;
    let now = verification_time_now();
    let inputs = match role {
        "learner" => verified_skill_inputs(conn, actor_did, skill_id, &now, network_id)?,
        "instructor" => verified_issued_skill_inputs(conn, actor_did, skill_id, &now, network_id)?
            .into_iter()
            .filter(VerifiedSkillInput::issuer_signed)
            .collect(),
        other => return Err(format!("unsupported reputation role: {other}")),
    };
    let mut inputs = inputs
        .into_iter()
        .filter(|input| i64::from(input.claim.level) == level && input.counts())
        .collect::<Vec<_>>();
    inputs.sort_by(|left, right| left.credential_id.cmp(&right.credential_id));
    Ok(inputs)
}

/// Verified `(scores, distinct counterparty count)` for one reputation row.
/// The counterparty is the issuer for a learner row and the subject for an
/// instructor row.
fn verified_samples(
    conn: &Connection,
    role: &str,
    actor_did: &str,
    skill_id: &str,
    level: i64,
) -> Result<(Vec<f64>, i64), String> {
    let inputs = verified_reputation_inputs(conn, role, actor_did, skill_id, level)?;
    let mut distinct = std::collections::HashSet::new();
    let mut scores = Vec::with_capacity(inputs.len());
    for input in &inputs {
        scores.push(input.claim.score.clamp(0.0, 1.0));
        let counterparty = if role == "learner" {
            input.credential.issuer.as_str()
        } else {
            input.credential.credential_subject.id.as_str()
        };
        distinct.insert(counterparty.to_string());
    }
    Ok((scores, distinct.len() as i64))
}

/// One reputation row's identity, the (skill, level) it samples, and the
/// fingerprint of the inputs it is being computed from.
struct RowInputs<'a> {
    id: &'a str,
    role: &'a str,
    actor_did: &'a str,
    skill_id: &'a str,
    level: i64,
    fingerprint: &'a str,
}

/// Fingerprint of the inputs behind a row: the credentials about a learner,
/// or the credentials an instructor signed, for one skill.
fn row_input_fingerprint(
    conn: &Connection,
    role: &str,
    actor_did: &str,
    skill_id: &str,
) -> Result<String, String> {
    match role {
        "learner" => scoring_input_fingerprint(conn, actor_did, skill_id, COMPUTATION_SPEC),
        "instructor" => issued_input_fingerprint(conn, actor_did, skill_id, COMPUTATION_SPEC),
        other => Err(format!("unsupported reputation role: {other}")),
    }
}

/// Recompute the row `actor_did` holds in `role` at (skill, level).
fn refresh_actor_row(
    conn: &Connection,
    role: &str,
    actor_did: &str,
    skill_id: &str,
    level: i64,
) -> Result<(), String> {
    let id = entity_id(&[actor_did, role, skill_id, level_to_str(level)]);
    let fingerprint = row_input_fingerprint(conn, role, actor_did, skill_id)?;
    recompute_row(
        conn,
        &RowInputs {
            id: &id,
            role,
            actor_did,
            skill_id,
            level,
            fingerprint: &fingerprint,
        },
    )
}

/// Recompute one row in place from its verified sample. Learner rows report
/// the highest verified score awarded; instructor rows the mean of the scores
/// the actor verifiably issued. A row whose sample is empty is kept but
/// excluded.
fn recompute_row(conn: &Connection, row: &RowInputs<'_>) -> Result<(), String> {
    let (scores, counterparty_count) =
        verified_samples(conn, row.role, row.actor_did, row.skill_id, row.level)?;
    if scores.is_empty() {
        return exclude_row(conn, row);
    }
    let score = if row.role == "learner" {
        scores.iter().copied().fold(0.0_f64, f64::max)
    } else {
        scores.iter().sum::<f64>() / scores.len() as f64
    };
    upsert_row(conn, row, score, &scores, counterparty_count)
}

/// Keep a row whose verified evidence disappeared, but stop presenting it.
fn exclude_row(conn: &Connection, row: &RowInputs<'_>) -> Result<(), String> {
    conn.execute(
        "UPDATE reputation_assertions \
         SET input_policy_state = 'excluded', input_fingerprint = ?2 WHERE id = ?1",
        params![row.id, row.fingerprint],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Persist a reputation row with its computed distribution and the input
/// fingerprint it was computed from. `score` is the headline scalar (max for
/// learners, mean for instructors); `counterparty_count` is the number of
/// distinct learners (instructor row) or distinct issuers (learner row).
fn upsert_row(
    conn: &Connection,
    row: &RowInputs<'_>,
    score: f64,
    scores: &[f64],
    counterparty_count: i64,
) -> Result<(), String> {
    let dist = compute_distribution(scores);
    conn.execute(
        "INSERT INTO reputation_assertions \
         (id, actor_address, role, skill_id, proficiency_level, \
          score, evidence_count, median_impact, impact_p25, impact_p75, \
          learner_count, impact_variance, computation_spec, input_fingerprint) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) \
         ON CONFLICT(id) DO UPDATE SET \
             score = excluded.score, \
             evidence_count = excluded.evidence_count, \
             median_impact = excluded.median_impact, \
             impact_p25 = excluded.impact_p25, \
             impact_p75 = excluded.impact_p75, \
             learner_count = excluded.learner_count, \
             impact_variance = excluded.impact_variance, \
             computation_spec = excluded.computation_spec, \
             input_policy_state = 'valid', \
             input_fingerprint = excluded.input_fingerprint, \
             updated_at = datetime('now')",
        params![
            row.id,
            row.actor_did,
            row.role,
            row.skill_id,
            level_to_str(row.level),
            score,
            scores.len() as i64,
            dist.median,
            dist.p25,
            dist.p75,
            counterparty_count,
            dist.variance,
            COMPUTATION_SPEC,
            row.fingerprint,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::scoring_inputs::test_support::{
        store_attested_credential, with_test_trust, Evidence, TestCredential,
    };
    use crate::db::Database;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("open");
        db.run_migrations().expect("migrate");
        // Minimal taxonomy so skill FKs in `reputation_assertions`
        // resolve; the reputation engine doesn't use any taxonomy
        // fields beyond the skill_id that was in the credential.
        db.conn()
            .execute(
                "INSERT INTO subject_fields (id, name) VALUES ('sf', 'CS')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO subjects (id, name, subject_field_id) \
                 VALUES ('sub', 'Algo', 'sf')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO skills (id, name, subject_id) VALUES ('skill_a', 'A', 'sub')",
                [],
            )
            .unwrap();
        db
    }

    /// Deterministic test-only signing key for a named party.
    fn key(name: &str) -> ed25519_dalek::SigningKey {
        ed25519_dalek::SigningKey::from_bytes(blake3::hash(name.as_bytes()).as_bytes())
    }

    /// The `did:key` of a named party.
    fn did(name: &str) -> String {
        crate::crypto::did::test_did(&key(name))
            .as_str()
            .to_string()
    }

    /// Stores a credential signed by `issuer` about `subject`, both named
    /// parties. Reputation re-verifies it, so it must be genuinely signed.
    fn insert_skill_credential(
        db: &Database,
        id: &str,
        issuer: &str,
        subject: &str,
        skill_id: &str,
        level: i64,
        score: f64,
    ) {
        crate::db::opinion_eligibility::test_support::store_scored_credential(
            db,
            id,
            &key(issuer),
            &crate::crypto::did::Did(did(subject)),
            skill_id,
            u8::try_from(level).unwrap(),
            score,
            None,
        );
    }

    /// Store a skill_a, level 3 credential with an integrity assertion in
    /// `session_status` and the given attestation evidence, then accept it
    /// under the synthetic attestation trust inputs.
    fn accept_attested(
        db: &Database,
        id: &str,
        issuer: &str,
        subject: &str,
        score: f64,
        session_status: &str,
        evidence: Evidence,
    ) {
        store_attested_credential(
            db,
            &TestCredential {
                id,
                signer: &key(issuer),
                subject: &crate::crypto::did::Did(did(subject)),
                credential_type: "AssessmentCredential",
                skill_id: "skill_a",
                level: 3,
                score,
                valid_from: "2026-01-01T00:00:00Z",
                session_status,
                evidence,
            },
        );
        with_test_trust(|| on_credential_accepted(db.conn(), id)).unwrap();
    }

    /// `(score, evidence_count)` of the actor's valid row in `role`, if any.
    fn row(db: &Database, actor: &str, role: &str) -> Option<(f64, i64)> {
        db.conn()
            .query_row(
                "SELECT score, evidence_count FROM reputation_assertions \
                 WHERE actor_address = ?1 AND role = ?2 AND input_policy_state = 'valid'",
                params![did(actor), role],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .unwrap()
    }

    #[test]
    fn a_relied_on_suspended_or_flagged_session_never_enters_a_row() {
        let db = test_db();
        let learner = "learner";
        let instructor = "instructor";
        accept_attested(
            &db,
            "issued",
            instructor,
            learner,
            0.5,
            "completed",
            Evidence::NotSupplied,
        );
        // The platform vouches for this self-claim's flagged status.
        accept_attested(
            &db,
            "own-flagged",
            learner,
            learner,
            0.95,
            "flagged",
            Evidence::CredentialBound,
        );
        // The issuer vouches for this suspended session.
        accept_attested(
            &db,
            "issued-suspended",
            instructor,
            "other",
            0.1,
            "suspended",
            Evidence::NotSupplied,
        );

        assert_eq!(row(&db, learner, "learner"), Some((0.5, 1)));
        assert_eq!(row(&db, instructor, "instructor"), Some((0.5, 1)));
        assert_eq!(row(&db, "other", "learner"), None);
    }

    #[test]
    fn an_unvouched_session_status_is_ignored_by_reputation() {
        // A suspended session nobody vouches for is the holder's word: the
        // self-claim counts as if the session completed.
        let db = test_db();
        accept_attested(
            &db,
            "own",
            "learner",
            "learner",
            0.7,
            "suspended",
            Evidence::SessionBound,
        );
        assert_eq!(row(&db, "learner", "learner"), Some((0.7, 1)));
    }

    #[test]
    fn a_row_computed_under_the_previous_spec_is_recomputed() {
        // Rows stamped with the previous spec counted relied-on suspended
        // sessions. Their fingerprint embeds the spec, so revalidation
        // recomputes them even though no input changed.
        let db = test_db();
        accept_attested(
            &db,
            "own",
            "learner",
            "learner",
            0.95,
            "completed",
            Evidence::CredentialBound,
        );
        accept_attested(
            &db,
            "own-flagged",
            "learner",
            "learner",
            0.99,
            "flagged",
            Evidence::CredentialBound,
        );
        let previous =
            scoring_input_fingerprint(db.conn(), &did("learner"), "skill_a", "v4-verified-vc")
                .unwrap();
        db.conn()
            .execute(
                "UPDATE reputation_assertions SET score = 0.99, evidence_count = 2, \
                 computation_spec = 'v4-verified-vc', input_fingerprint = ?1",
                [&previous],
            )
            .unwrap();

        with_test_trust(|| revalidate_rows(db.conn(), None)).unwrap();

        assert_eq!(row(&db, "learner", "learner"), Some((0.95, 1)));
    }

    #[test]
    fn learner_score_is_monotonic_max() {
        let db = test_db();
        insert_skill_credential(
            &db,
            "c1",
            "did:key:zLearner",
            "did:key:zLearner",
            "skill_a",
            2,
            0.75,
        );
        on_credential_accepted(db.conn(), "c1").unwrap();

        insert_skill_credential(
            &db,
            "c2",
            "did:key:zLearner",
            "did:key:zLearner",
            "skill_a",
            2,
            0.50,
        );
        on_credential_accepted(db.conn(), "c2").unwrap();

        insert_skill_credential(
            &db,
            "c3",
            "did:key:zLearner",
            "did:key:zLearner",
            "skill_a",
            2,
            0.95,
        );
        on_credential_accepted(db.conn(), "c3").unwrap();

        let (score, count): (f64, i64) = db
            .conn()
            .query_row(
                "SELECT score, evidence_count FROM reputation_assertions \
                 WHERE actor_address = ?1 AND role = 'learner' \
                   AND skill_id = 'skill_a' AND proficiency_level = 'apply'",
                [did("did:key:zLearner")],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!((score - 0.95).abs() < 1e-9);
        assert_eq!(count, 3);
    }

    #[test]
    fn self_asserted_credential_does_not_create_instructor_row() {
        let db = test_db();
        insert_skill_credential(
            &db,
            "c1",
            "did:key:zLearner",
            "did:key:zLearner", // same → self-asserted
            "skill_a",
            2,
            0.85,
        );
        on_credential_accepted(db.conn(), "c1").unwrap();

        let instructor_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM reputation_assertions WHERE role = 'instructor'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(instructor_count, 0);
    }

    #[test]
    fn self_assertion_never_enters_an_existing_instructor_distribution() {
        let db = test_db();
        let instructor = "did:key:zInstructor";
        insert_skill_credential(
            &db,
            "third-party",
            instructor,
            "did:key:zA",
            "skill_a",
            2,
            0.8,
        );
        on_credential_accepted(db.conn(), "third-party").unwrap();
        insert_skill_credential(&db, "self", instructor, instructor, "skill_a", 2, 0.1);
        on_credential_accepted(db.conn(), "self").unwrap();
        recompute_for_subject(db.conn(), &did(instructor)).unwrap();

        let (score, count): (f64, i64) = db
            .conn()
            .query_row(
                "SELECT score, evidence_count FROM reputation_assertions
                 WHERE actor_address = ?1 AND role = 'instructor'",
                [did(instructor)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!((score - 0.8).abs() < 1e-9);
        assert_eq!(count, 1);
    }

    #[test]
    fn third_party_credential_credits_instructor_with_mean_score() {
        let db = test_db();
        let instructor = "did:key:zInstructor";
        insert_skill_credential(&db, "c1", instructor, "did:key:zA", "skill_a", 3, 0.80);
        insert_skill_credential(&db, "c2", instructor, "did:key:zB", "skill_a", 3, 0.90);
        on_credential_accepted(db.conn(), "c1").unwrap();
        on_credential_accepted(db.conn(), "c2").unwrap();

        let (score, count): (f64, i64) = db
            .conn()
            .query_row(
                "SELECT score, evidence_count FROM reputation_assertions \
                 WHERE actor_address = ?1 AND role = 'instructor'",
                [did("did:key:zInstructor")],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!((score - 0.85).abs() < 1e-9);
        assert_eq!(count, 2);
    }

    #[test]
    fn revoked_credential_does_not_count() {
        let db = test_db();
        let instructor = "did:key:zInstructor";
        insert_skill_credential(&db, "c1", instructor, "did:key:zA", "skill_a", 3, 0.80);
        insert_skill_credential(&db, "c2", instructor, "did:key:zB", "skill_a", 3, 0.90);
        on_credential_accepted(db.conn(), "c1").unwrap();
        on_credential_accepted(db.conn(), "c2").unwrap();

        db.conn()
            .execute("UPDATE credentials SET revoked = 1 WHERE id = 'c2'", [])
            .unwrap();

        // Re-run — the revoked row must drop out of the instructor mean.
        recompute_for_subject(db.conn(), &did(instructor)).unwrap();

        let (score, count): (f64, i64) = db
            .conn()
            .query_row(
                "SELECT score, evidence_count FROM reputation_assertions \
                 WHERE actor_address = ?1 AND role = 'instructor'",
                [did("did:key:zInstructor")],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!((score - 0.80).abs() < 1e-9);
        assert_eq!(count, 1);
    }

    #[test]
    fn non_skill_claims_are_ignored() {
        let db = test_db();
        let role_vc = serde_json::json!({
            "@context": ["https://www.w3.org/ns/credentials/v2"],
            "credentialSubject": {
                "id": "did:key:zLearner",
                "role": "mentor",
            }
        });
        db.conn()
            .execute(
                "INSERT INTO credentials ( \
                   id, issuer_did, subject_did, credential_type, claim_kind, \
                   issuance_date, signed_vc_json, integrity_hash, revoked \
                 ) VALUES ('r1', 'did:key:zIssuer', 'did:key:zLearner', \
                    'RoleCredential', 'role', datetime('now'), ?1, 'h', 0)",
                params![serde_json::to_string(&role_vc).unwrap()],
            )
            .unwrap();

        on_credential_accepted(db.conn(), "r1").unwrap();

        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM reputation_assertions", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn compute_distribution_basic_quartiles() {
        // 0.0..1.0 in 0.25 steps → median 0.5, p25 0.25, p75 0.75.
        let d = compute_distribution(&[0.0, 0.25, 0.5, 0.75, 1.0]);
        assert!((d.median - 0.5).abs() < 1e-9);
        assert!((d.p25 - 0.25).abs() < 1e-9);
        assert!((d.p75 - 0.75).abs() < 1e-9);
        // population variance of that set = 0.125.
        assert!((d.variance - 0.125).abs() < 1e-9);
    }

    #[test]
    fn compute_distribution_empty_and_single() {
        let e = compute_distribution(&[]);
        assert_eq!(e.median, 0.0);
        assert_eq!(e.variance, 0.0);
        let s = compute_distribution(&[0.42]);
        assert!((s.median - 0.42).abs() < 1e-9);
        assert!((s.p25 - 0.42).abs() < 1e-9);
        assert!((s.p75 - 0.42).abs() < 1e-9);
        assert_eq!(s.variance, 0.0);
    }

    #[test]
    fn instructor_row_persists_distribution() {
        let db = test_db();
        let instructor = "did:key:zInstructor";
        insert_skill_credential(&db, "c1", instructor, "did:key:zA", "skill_a", 3, 0.60);
        insert_skill_credential(&db, "c2", instructor, "did:key:zB", "skill_a", 3, 0.80);
        insert_skill_credential(&db, "c3", instructor, "did:key:zC", "skill_a", 3, 1.00);
        on_credential_accepted(db.conn(), "c1").unwrap();
        on_credential_accepted(db.conn(), "c2").unwrap();
        on_credential_accepted(db.conn(), "c3").unwrap();

        let (median, p25, p75, learner_count, variance): (f64, f64, f64, i64, f64) = db
            .conn()
            .query_row(
                "SELECT median_impact, impact_p25, impact_p75, learner_count, impact_variance \
                 FROM reputation_assertions \
                 WHERE actor_address = ?1 AND role = 'instructor'",
                [did("did:key:zInstructor")],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .unwrap();
        assert!((median - 0.80).abs() < 1e-9);
        assert!((p25 - 0.70).abs() < 1e-9);
        assert!((p75 - 0.90).abs() < 1e-9);
        assert_eq!(learner_count, 3); // three distinct subjects
        assert!(variance > 0.0);
    }

    #[test]
    fn level_to_str_covers_all_valid_levels() {
        assert_eq!(level_to_str(0), "remember");
        assert_eq!(level_to_str(5), "create");
        assert_eq!(level_to_str(99), "remember"); // fallback
    }
}
