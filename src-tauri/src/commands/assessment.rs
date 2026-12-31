//! Dynamic-assessment commands: start a randomized attempt and grade it
//! host-side. The correct-answer key lives in `assessment_items.grader_private`
//! and is loaded only inside grading — it is never part of a returned payload.
//!
//! Grading runs through [`crate::assessment::items`], so an attempt is scored
//! by the same deterministic grader that scores every other item kind, and
//! each item records the `(grader_cid, content_cid, submission_cid)` triple
//! that lets a third party re-derive the score without trusting this device.
//! Those triples are written to `attempt_items` and referenced from the
//! issued credential's `evidence_refs`.
//!
//! Sentinel is started by the frontend before an attempt (mirroring the course
//! player); its `integrity_session_id` is stored on the attempt and embedded in
//! the issued `AssessmentCredential`, so a consumer can see the attempt was
//! proctored. Passing raises the skill's confidence via aggregation (assessment
//! type weight 0.90 >> self-assertion 0.25).

use crate::credentials::Issuer;
use crate::profile::scope::ProfileState as State;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::assessment::items::{self, GradeEngine};
use crate::assessment::policy::{
    evaluate_attempt_policy, AttemptPolicy, AttemptRecord, PolicyDecision, ScorePolicy,
};
use crate::assessment::randomizer::{draw, DifficultyBand, DrawContext, QuestionMeta};
use crate::db::executor::DatabaseWorkload;
use crate::domain::vc::{Claim, CredentialType, SkillClaim};
use crate::sentinel::attestation::{
    require_device_attested, require_verified_device, requires_device_attested, AttemptDevice,
    VerifiedAssuranceLevel,
};
#[cfg(test)]
use crate::sentinel::attestation::{DeviceKind, VERIFIED_DEVICE_REQUIRED};
use crate::sentinel::trust_profile::{self, PolicyFloor};
use crate::settings::{registry::keys, SettingsStore};
use crate::AppState;

/// A question as served to the client — options already shuffled, NO key.
#[derive(Debug, Clone, Serialize)]
pub struct ServedQuestion {
    pub id: String,
    pub prompt: String,
    pub options: Vec<String>,
    /// More than one option may be correct. A single-answer item scores zero
    /// unless exactly one option is selected, so the client must know which
    /// control to render.
    pub multiple: bool,
    /// Bank difficulty (1 to 5). Not a secret: the collector uses it with
    /// the item's length for the response-process reading floor.
    pub difficulty: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct StartedAttempt {
    pub private_retry: bool,
    pub audience_locked: bool,
    pub attempt_id: String,
    pub skill_id: String,
    pub pass_threshold: f64,
    pub questions: Vec<ServedQuestion>,
    /// Locally saved selections when the same live monitoring session retries
    /// the start request.
    pub draft_answers: Vec<SubmittedAnswer>,
    /// The sponsor role this attempt is for, when the learner chose one.
    /// Fixed at the first start; a resumed attempt reports the stored role
    /// regardless of what the retry asked for.
    pub role: Option<AttemptRoleTarget>,
    /// The role's (or the answered credential request's) minimum trust
    /// profile judged against the session, before the first item. An
    /// attempt is only started when it is satisfied; issuance judges it
    /// again and must agree.
    pub policy_floor: PolicyFloor,
}

/// A published sponsor role a learner can assess for. Chosen before the
/// attempt starts so the role's camera requirement is enforced from the first
/// question rather than refused at issuance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttemptRoleTarget {
    pub role_assessment_id: String,
    pub role_title: String,
    pub org_name: String,
    /// True when the role's minimum trust profile runs the camera.
    pub camera_required: bool,
    /// True when the role's follow-up probes are written by its model
    /// connection (`llm` probe policy). The learner is asked before the
    /// attempt whether their chosen answers may leave the device for that.
    pub generated_probes: bool,
    /// True when the role requires `device_attested`: the attempt must be
    /// taken on a phone that can attest itself, and a desktop refuses to
    /// start it ([`require_verified_device`]).
    pub verified_device_required: bool,
}

/// `(id, question_ids, option_orders, draft_answers_json, role_assessment_id,
/// request_policy_json)` of the one open attempt a retry resumes.
type OpenAttemptRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

struct RoleRow {
    target: AttemptRoleTarget,
    status: String,
    skill_ids: Vec<String>,
}

const ROLE_ROW_SELECT: &str = "SELECT ra.id, ra.role_title, o.name, ra.issuance_policy_json, \
                                     ra.status, ra.skill_ids, ra.required_assurance_level \
                                FROM role_assessments ra \
                                JOIN organizations o ON o.id = ra.org_id";

fn map_role_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RoleRow> {
    // A policy that does not parse must not silently become "no camera
    // required": surface it so the row errors instead of under-enforcing.
    let policy: Option<crate::credentials::IssuancePolicy> = r
        .get::<_, Option<String>>(3)?
        .map(|s| {
            serde_json::from_str(&s).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    3,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })
        .transpose()?;
    let floor = policy.as_ref().and_then(|p| p.min_trust_profile);
    let generated_probes = policy.as_ref().and_then(|p| p.probe_policy)
        == Some(crate::assessment::probes::ProbePolicy::Llm);
    // The role's column overrides its policy's level at issuance
    // (`role_assessment`), so it does here too.
    let required_level = r.get::<_, Option<String>>(6)?.or_else(|| {
        policy
            .as_ref()
            .and_then(|p| p.required_assurance_level.clone())
    });
    let verified_device_required = requires_device_attested(
        required_level
            .as_deref()
            .and_then(VerifiedAssuranceLevel::parse),
    );
    Ok(RoleRow {
        target: AttemptRoleTarget {
            role_assessment_id: r.get(0)?,
            role_title: r.get(1)?,
            org_name: r.get(2)?,
            camera_required: floor
                .is_some_and(|f| f.includes(crate::sentinel::scoring::ProfileSignal::Camera)),
            generated_probes,
            verified_device_required,
        },
        status: r.get(4)?,
        skill_ids: r
            .get::<_, Option<String>>(5)?
            .map(|s| parse_json_vec(&s))
            .unwrap_or_default(),
    })
}

/// Published roles whose required skills include `skill_id`, for the
/// learner's pre-attempt chooser. Sponsor-side policy detail stays out of
/// the payload; the learner needs the name and the camera requirement.
pub(crate) fn open_roles_for_skill(
    conn: &rusqlite::Connection,
    skill_id: &str,
) -> Result<Vec<AttemptRoleTarget>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{ROLE_ROW_SELECT} WHERE ra.status = 'published' ORDER BY o.name, ra.role_title"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_role_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("role assessment row unreadable: {e}"))?;
    Ok(rows
        .into_iter()
        .filter(|row| row.skill_ids.iter().any(|s| s == skill_id))
        .map(|row| row.target)
        .collect())
}

fn load_role_row(
    conn: &rusqlite::Connection,
    role_assessment_id: &str,
) -> Result<Option<RoleRow>, String> {
    conn.query_row(
        &format!("{ROLE_ROW_SELECT} WHERE ra.id = ?1"),
        params![role_assessment_id],
        map_role_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Validate a learner's chosen role for a new attempt: it must exist, be
/// published, and list the skill being assessed.
pub(crate) fn resolve_role_target(
    conn: &rusqlite::Connection,
    skill_id: &str,
    role_assessment_id: &str,
) -> Result<AttemptRoleTarget, String> {
    let row = load_role_row(conn, role_assessment_id)?.ok_or("role assessment not found")?;
    if row.status != "published" {
        return Err("role assessment is not open for attempts".into());
    }
    if !row.skill_ids.iter().any(|s| s == skill_id) {
        return Err(format!("role assessment does not cover skill '{skill_id}'"));
    }
    Ok(row.target)
}

/// The role stored on a resumed attempt, if it still exists. Status is not
/// rechecked: the attempt was admitted under it and is reported as it was.
fn stored_role_target(
    conn: &rusqlite::Connection,
    role_assessment_id: Option<&str>,
) -> Result<Option<AttemptRoleTarget>, String> {
    match role_assessment_id {
        Some(id) => Ok(load_role_row(conn, id)?.map(|row| row.target)),
        None => Ok(None),
    }
}

/// One submitted answer: the served option POSITIONS the learner selected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittedAnswer {
    pub question_id: String,
    pub selected: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GradeResult {
    pub score: f64,
    pub passed: bool,
    pub credential_id: Option<String>,
    /// What attestation evidence the credential issued by this grading
    /// carries, and why it is only session-bound when it is. Absent when
    /// nothing was issued in this call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation_evidence: Option<crate::credentials::EvidenceBinding>,
}

/// What grading issues with: the ratio manifest that scores the attempt's
/// consistency, and where the credential's attestation evidence comes from.
pub(crate) struct GradeIssuance<'a> {
    pub manifest: crate::sentinel::scoring::RatioManifest,
    pub evidence: crate::credentials::EvidenceSource<'a>,
}

impl GradeIssuance<'static> {
    /// The active manifest and this device's own platform.
    pub(crate) fn native() -> Self {
        Self {
            manifest: crate::sentinel::scoring::active_manifest(),
            evidence: crate::credentials::EvidenceSource::native(),
        }
    }
}

fn parse_json_vec<T: serde::de::DeserializeOwned>(s: &str) -> Vec<T> {
    serde_json::from_str(s).unwrap_or_default()
}

/// Prior attempts for one learner and skill, newest first.
///
/// Scoped by skill rather than by bank: a skill may be backed by more than
/// one ratified bank, and switching between them must not reset the
/// cooldown — that would be the same re-roll by another route.
pub(crate) fn load_attempt_history(
    conn: &rusqlite::Connection,
    subject_did: &str,
    skill_id: &str,
) -> Result<Vec<AttemptRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT started_at, graded_at, ended_at, passed FROM assessment_attempts \
              WHERE subject_did = ?1 AND skill_id = ?2 \
              ORDER BY started_at DESC LIMIT 200",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![subject_did, skill_id], |r| {
            Ok(AttemptRecord {
                started_at: r.get(0)?,
                graded_at: r.get(1)?,
                ended_at: r.get(2)?,
                passed: r.get::<_, Option<i64>>(3)?.map(|p| p != 0),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|x| x.ok())
        .collect();

    Ok(rows)
}

/// Resolve a skill's ratified bank and its attempt policy, if one exists.
///
/// Returns the same bank-selection query `assessment_start_attempt` uses, so
/// the plan and the start path agree on which bank is in play.
pub(crate) fn resolve_bank_policy(
    conn: &rusqlite::Connection,
    skill_id: &str,
) -> Result<Option<(String, AttemptPolicy)>, String> {
    conn.query_row(
        "SELECT id, max_attempts, cooldown_hours, attempt_window_days, score_policy \
           FROM question_banks \
          WHERE skill_id = ?1 AND ratified = 1 ORDER BY created_at LIMIT 1",
        params![skill_id],
        |r| {
            let cooldowns: String = r.get(2)?;
            let window: i64 = r.get(3)?;
            let score_policy: String = r.get(4)?;
            Ok((
                r.get::<_, String>(0)?,
                AttemptPolicy {
                    max_attempts: r.get::<_, Option<i64>>(1)?.map(|m| m.max(0) as u32),
                    cooldown_hours: serde_json::from_str(&cooldowns)
                        .unwrap_or_else(|_| AttemptPolicy::default().cooldown_hours),
                    attempt_window_days: (window > 0).then_some(window as u32),
                    score_policy: ScorePolicy::parse_lenient(&score_policy),
                },
            ))
        },
    )
    .map(Some)
    .or_else(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => Ok(None),
        other => Err(other.to_string()),
    })
}

/// Validate the monitoring lease supplied by the assessment UI. An ended or
/// invented session cannot be attached to a credential-bearing attempt.
pub(crate) fn require_live_integrity_session<'a>(
    conn: &rusqlite::Connection,
    integrity_session_id: Option<&'a str>,
) -> Result<&'a str, String> {
    let session_id = integrity_session_id.ok_or("assessment monitoring session is required")?;
    let live: bool = conn
        .query_row(
            "SELECT ended_at IS NULL FROM integrity_sessions WHERE id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    if !live {
        return Err("assessment monitoring session is missing or already ended".into());
    }
    Ok(session_id)
}

/// Consume open attempts whose monitoring continuity has been lost. Seeing a
/// question under one session and later presenting an answer under another
/// must not be represented as one continuously monitored attempt.
pub(crate) fn end_interrupted_attempts(
    conn: &rusqlite::Connection,
    subject_did: &str,
    skill_id: &str,
    current_integrity_session_id: &str,
    now: &str,
) -> Result<u32, String> {
    conn.execute(
        "UPDATE assessment_attempts \
            SET ended_at = ?1, end_reason = 'interrupted' \
          WHERE subject_did = ?2 AND skill_id = ?3 \
            AND graded_at IS NULL AND ended_at IS NULL \
            AND integrity_session_id IS NOT ?4
            AND NOT (submitted_at IS NOT NULL AND EXISTS (
                SELECT 1 FROM integrity_sessions s WHERE s.id=assessment_attempts.integrity_session_id
                  AND s.ended_at IS NOT NULL AND s.status IN ('completed','review','flagged','suspended')))",
        params![now, subject_did, skill_id, current_integrity_session_id],
    )
    .map(|changed| changed as u32)
    .map_err(|e| e.to_string())
}

/// Build a goal assessment plan: order the goal's skills by prerequisite,
/// then annotate each with whether it can be assessed right now.
///
/// A goal assessment is a sequence of ordinary single-skill attempts, so
/// this is planning and navigation — the learner walks the plan and each
/// assessable skill runs through `assessment_start_attempt` /
/// `assessment_grade` unchanged. See `assessment::goal_plan`.
#[tauri::command]
pub async fn assessment_plan_goal(
    state: State<'_, AppState>,
    goal_skill_ids: Vec<String>,
) -> Result<crate::assessment::goal_plan::GoalAssessmentPlan, String> {
    let now = crate::clock::now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.plan_goal",
            move |db| {
                let conn = db.conn();
                let subject_did = SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID);
                plan_goal_impl(conn, &subject_did, &goal_skill_ids, &now)
            },
        )
        .await
}

/// Planning core, separated from Tauri state so the DB glue — bank
/// resolution, earned-skill lookup, per-skill policy evaluation — is
/// testable without a running app.
pub fn plan_goal_impl(
    conn: &rusqlite::Connection,
    subject_did: &str,
    goal_skill_ids: &[String],
    now: &str,
) -> Result<crate::assessment::goal_plan::GoalAssessmentPlan, String> {
    use crate::assessment::goal_plan::{assemble_goal_plan, AssessInfo, PlanStepInput};

    // Skills already proven — same query the learning path uses.
    let earned: std::collections::HashSet<String> = if subject_did.is_empty() {
        std::collections::HashSet::new()
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT skill_id FROM credentials \
                  WHERE subject_did = ?1 AND skill_id IS NOT NULL AND revoked = 0",
            )
            .map_err(|e| e.to_string())?;
        let set = stmt
            .query_map([subject_did], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .filter_map(|x| x.ok())
            .collect();
        set
    };

    // Reuse the learning path: prerequisite-ordered, cycle-guarded.
    let path = crate::commands::graph::compute_path(conn, goal_skill_ids, &earned)?;

    // Per-skill assessability: does a ratified bank exist, and what does the
    // attempt policy say for this learner right now.
    let mut info = std::collections::HashMap::new();
    for step in &path.steps {
        let entry = match resolve_bank_policy(conn, &step.skill_id)? {
            None => AssessInfo {
                has_bank: false,
                decision: None,
            },
            Some((_bank_id, policy)) => {
                let history = load_attempt_history(conn, subject_did, &step.skill_id)?;
                AssessInfo {
                    has_bank: true,
                    decision: Some(evaluate_attempt_policy(&history, &policy, now)),
                }
            }
        };
        info.insert(step.skill_id.clone(), entry);
    }

    let inputs: Vec<PlanStepInput> = path
        .steps
        .iter()
        .map(|s| PlanStepInput {
            skill_id: s.skill_id.clone(),
            name: s.name.clone(),
            bloom_level: crate::domain::bloom::BloomLevel::parse_lenient(&s.bloom_level),
            status: s.status.clone(),
            is_goal: s.is_goal,
        })
        .collect();

    Ok(assemble_goal_plan(&inputs, &info))
}

// ---- start attempt ------------------------------------------------------

/// Begin an attempt for `skill_id`: pick a ratified bank, draw a randomized,
/// difficulty-stratified subset with shuffled options, persist the attempt, and
/// return the served questions (without answers). The draw skips items this
/// profile has seen, adds the bank's transfer items, and centres on the
/// learner's difficulty band; see [`crate::assessment::randomizer`].
#[tauri::command]
pub async fn assessment_start_attempt(
    state: State<'_, AppState>,
    skill_id: String,
    integrity_session_id: Option<String>,
    role_assessment_id: Option<String>,
    llm_probe_consent: Option<bool>,
) -> Result<StartedAttempt, String> {
    let seed: u64 = rand::random();
    let attempt_id = crate::clock::now_rfc3339() + "-" + &seed.to_string();
    let now = crate::clock::now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.start_attempt",
            move |db| {
                start_attempt_with_consent_db(
                    db,
                    skill_id,
                    integrity_session_id,
                    role_assessment_id,
                    seed,
                    attempt_id,
                    now,
                    llm_probe_consent.unwrap_or(false),
                )
            },
        )
        .await
}

fn item_fingerprint(db: &crate::db::Database, id: &str) -> Result<String, String> {
    let item = items::load_item(db, id)?.ok_or("assessment item disappeared")?;
    let value = serde_json::json!([
        item.item_kind,
        item.skill_id,
        item.plugin,
        item.content_public,
        item.grader_private,
        item.points
    ]);
    Ok(blake3::hash(value.to_string().as_bytes())
        .to_hex()
        .to_string())
}

#[tauri::command]
pub async fn assessment_recover(
    state: State<'_, AppState>,
    skill_id: String,
    request_id: Option<String>,
) -> Result<Option<GradeResult>, String> {
    let pending = state.db_executor.execute(DatabaseWorkload::Learner, state.profile_lease(), "assessment.recover", move |db| {
        let did = SettingsStore::get(db.conn(), keys::IDENTITY_LOCAL_DID);
        let binding = request_id.map(|id| format!("request:{id}:%"));
        db.conn().query_row(
            "SELECT a.id,a.submitted_answers_json FROM assessment_attempts a JOIN integrity_sessions s ON s.id=a.integrity_session_id
             WHERE a.subject_did=?1 AND a.skill_id=?2 AND a.submitted_at IS NOT NULL AND a.graded_at IS NULL AND a.ended_at IS NULL
             AND s.ended_at IS NOT NULL AND s.status IN ('completed','review','flagged','suspended')
             AND ((?3 IS NULL AND a.exchange_binding IS NULL) OR a.exchange_binding LIKE ?3)
             ORDER BY a.started_at DESC LIMIT 1",
            params![did, skill_id, binding], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))
            .optional().map_err(|e| e.to_string())
    }).await?;
    let Some((id, json)) = pending else {
        return Ok(None);
    };
    let answers = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assessment_grade(state, id, answers).await.map(Some)
}

/// [`start_attempt_with_consent_db`] without generated-probe consent. Tests
/// only: the commands start through the consent-taking or request paths.
#[cfg(test)]
pub(crate) fn start_attempt_db(
    db: &crate::db::Database,
    skill_id: String,
    integrity_session_id: Option<String>,
    role_assessment_id: Option<String>,
    seed: u64,
    attempt_id: String,
    now: String,
) -> Result<StartedAttempt, String> {
    start_attempt_with_consent_db(
        db,
        skill_id,
        integrity_session_id,
        role_assessment_id,
        seed,
        attempt_id,
        now,
        false,
    )
}

/// [`start_attempt_db`] with the learner's answer to the generated-probe
/// consent (`llm` probe policy): whether their chosen answers and the skill
/// description may leave the device after submission. Recorded when the
/// attempt is first started; a resumed attempt keeps the first answer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start_attempt_with_consent_db(
    db: &crate::db::Database,
    skill_id: String,
    integrity_session_id: Option<String>,
    role_assessment_id: Option<String>,
    seed: u64,
    attempt_id: String,
    now: String,
    llm_probe_consent: bool,
) -> Result<StartedAttempt, String> {
    start_attempt_core(
        db,
        skill_id,
        integrity_session_id,
        AttemptPolicySource::Role(role_assessment_id),
        seed,
        attempt_id,
        now,
        llm_probe_consent,
        AttemptDevice::current(),
    )
}

/// Start (or resume) an attempt answering an organisation's credential
/// request, under the request's issuance policy as this device verified it
/// (`commands::exchange`): its trust profile floor is judged before any item,
/// as a sponsor role's is, and its probe policy runs after submission
/// ([`crate::assessment::probes::effective_probe_policy`]). The policy is
/// stored on the attempt. A request carries no model connection, so an
/// `llm` probe policy is skipped as unavailable and no consent is asked.
pub(crate) fn start_request_attempt_db(
    db: &crate::db::Database,
    skill_id: String,
    integrity_session_id: Option<String>,
    request_policy: Option<&crate::credentials::IssuancePolicy>,
    seed: u64,
    attempt_id: String,
    now: String,
) -> Result<StartedAttempt, String> {
    start_attempt_core(
        db,
        skill_id,
        integrity_session_id,
        AttemptPolicySource::Request(request_policy),
        seed,
        attempt_id,
        now,
        false,
        AttemptDevice::current(),
    )
}

/// Start an attempt as `device`, without generated-probe consent. Tests only:
/// the commands start on this device.
#[cfg(test)]
fn start_attempt_on_db(
    db: &crate::db::Database,
    skill_id: String,
    integrity_session_id: Option<String>,
    source: AttemptPolicySource<'_>,
    device: AttemptDevice,
) -> Result<StartedAttempt, String> {
    start_attempt_core(
        db,
        skill_id,
        integrity_session_id,
        source,
        7,
        "att_device".into(),
        "2026-10-09T00:00:00Z".into(),
        false,
        device,
    )
}

/// Whose issuance policy governs an attempt: a sponsor role the learner
/// chose, or the organisation's credential request it answers.
enum AttemptPolicySource<'a> {
    Role(Option<String>),
    Request(Option<&'a crate::credentials::IssuancePolicy>),
}

#[allow(clippy::too_many_arguments)]
fn start_attempt_core(
    db: &crate::db::Database,
    skill_id: String,
    integrity_session_id: Option<String>,
    source: AttemptPolicySource<'_>,
    seed: u64,
    attempt_id: String,
    now: String,
    llm_probe_consent: bool,
    device: AttemptDevice,
) -> Result<StartedAttempt, String> {
    // A request without an issuance policy is still someone else's request.
    let for_request = matches!(source, AttemptPolicySource::Request(_));
    let (role_assessment_id, request_policy) = match source {
        AttemptPolicySource::Role(role) => (role, None),
        AttemptPolicySource::Request(policy) => (None, policy),
    };
    if crate::commands::diagnostics::is_enabled() {
        return Err("exit diagnostics before starting an assessment".into());
    }
    let conn = db.conn();
    let subject_did = SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID);
    if subject_did.is_empty() {
        return Err("no local identity".into());
    }
    let integrity_session_id =
        require_live_integrity_session(conn, integrity_session_id.as_deref())?.to_string();
    end_interrupted_attempts(conn, &subject_did, &skill_id, &integrity_session_id, &now)?;

    // Pick a ratified bank for the skill.
    let (bank_id, pass_threshold, draw_count, policy) = conn
        .query_row(
            "SELECT id, pass_threshold, draw_count, \
                    max_attempts, cooldown_hours, attempt_window_days, score_policy \
               FROM question_banks \
              WHERE skill_id = ?1 AND ratified = 1 ORDER BY created_at LIMIT 1",
            params![skill_id],
            |r| {
                let cooldowns: String = r.get(4)?;
                let window: i64 = r.get(5)?;
                let score_policy: String = r.get(6)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, i64>(2)?,
                    AttemptPolicy {
                        max_attempts: r.get::<_, Option<i64>>(3)?.map(|m| m.max(0) as u32),
                        cooldown_hours: serde_json::from_str(&cooldowns)
                            .unwrap_or_else(|_| AttemptPolicy::default().cooldown_hours),
                        attempt_window_days: (window > 0).then_some(window as u32),
                        score_policy: ScorePolicy::parse_lenient(&score_policy),
                    },
                ))
            },
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                format!("no assessment available for skill '{skill_id}'")
            }
            other => other.to_string(),
        })?;

    // Rate-limit credential-bearing attempts. Study is untouched; this only
    // governs attempts that can mint a credential, because a score built by
    // re-rolling until a favourable draw measures persistence rather than
    // capability. See `assessment::policy`.
    let history = load_attempt_history(conn, &subject_did, &skill_id)?;
    let decision = evaluate_attempt_policy(&history, &policy, &now);
    let attempt_ordinal = match &decision {
        PolicyDecision::Allow { ordinal } => *ordinal,
        refused => return Err(refused.refusal().unwrap_or_default()),
    };

    // Load the bank's items. Reading `assessment_items` rather than
    // `bank_questions` is what routes this attempt through the unified
    // grader; `content_public` is the half that may reach a client, so the
    // key cannot be selected here even by accident.
    let mut stmt = conn
        .prepare(
            "SELECT id, content_public, difficulty, bloom_level FROM assessment_items \
             WHERE bank_id = ?1 ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    struct Q {
        id: String,
        prompt: String,
        options: Vec<String>,
        multiple: bool,
        difficulty: u8,
        bloom: crate::domain::bloom::BloomLevel,
        transfer: bool,
    }
    let all: Vec<Q> = stmt
        .query_map(params![bank_id], |r| {
            let id: String = r.get(0)?;
            let content: serde_json::Value =
                serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default();
            Ok(Q {
                id,
                prompt: content
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                options: content
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .map(|o| o.as_str().unwrap_or_default().to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
                multiple: content.get("kind").and_then(|v| v.as_str()) != Some("single"),
                // Part of the ratified item content, so the item fingerprint
                // covers it and it cannot be toggled without changing the item.
                transfer: content.get("transfer").and_then(|v| v.as_bool()) == Some(true),
                difficulty: r.get::<_, i64>(2)? as u8,
                // Credential-bearing assessments require an explicit cognitive level.
                bloom: r.get::<_, String>(3)?.parse().map_err(|e: String| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        e.into(),
                    )
                })?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("assessment items require explicit Bloom metadata: {e}"))?;
    if all.is_empty() {
        return Err("assessment bank is empty".into());
    }

    let metas: Vec<QuestionMeta> = all
        .iter()
        .map(|q| QuestionMeta {
            id: q.id.clone(),
            difficulty: q.difficulty,
            option_count: q.options.len(),
            bloom: q.bloom,
            transfer: q.transfer,
        })
        .collect();
    // Resume the one open attempt verbatim. Re-drawing here would let a
    // learner refresh until they receive a favourable question set.
    let resumed: Option<OpenAttemptRow> = conn
        .query_row(
            "SELECT id, question_ids, option_orders, draft_answers_json, role_assessment_id, \
                    request_policy_json \
               FROM assessment_attempts \
              WHERE subject_did = ?1 AND skill_id = ?2 \
                AND graded_at IS NULL AND ended_at IS NULL \
              ORDER BY started_at DESC LIMIT 1",
            params![subject_did, skill_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let (attempt_id, drawn, draft_answers, role, policy_floor, is_resumed) = if let Some((
        existing_id,
        question_ids_json,
        option_orders_json,
        draft_json,
        stored_role_id,
        stored_request_policy,
    )) = resumed
    {
        let role = stored_role_target(conn, stored_role_id.as_deref())?;
        // A request's policy stays the one the attempt was started under; an
        // open attempt a request picks up takes the request's from here on.
        let stored_request_policy = stored_request_policy
            .as_deref()
            .map(parse_request_policy)
            .transpose()?;
        // Refused on a device that cannot reach a required `device_attested`,
        // before the attempt is picked up or any item is served.
        require_device_for(
            role.as_ref(),
            stored_request_policy.as_ref().or(request_policy),
            device,
        )?;
        let request_floor = match (stored_request_policy, request_policy) {
            (Some(policy), _) => policy.min_trust_profile,
            (None, Some(policy)) => {
                conn.execute(
                    "UPDATE assessment_attempts SET request_policy_json = ?2 WHERE id = ?1",
                    params![existing_id, request_policy_json(policy)?],
                )
                .map_err(|e| e.to_string())?;
                policy.min_trust_profile
            }
            (None, None) => None,
        };
        let floor = match &role {
            Some(role) => trust_profile::role_floor(conn, &role.role_assessment_id)?,
            None => request_floor,
        };
        // Judged again: the session may have lost what the floor needs.
        let policy_floor = require_policy_floor(conn, &integrity_session_id, floor)?;
        (
            existing_id,
            crate::assessment::randomizer::Draw {
                question_ids: parse_json_vec(&question_ids_json),
                option_orders: parse_json_vec(&option_orders_json),
            },
            draft_json
                .as_deref()
                .map(parse_json_vec)
                .unwrap_or_default(),
            role,
            policy_floor,
            true,
        )
    } else {
        // Validate the chosen role before anything is drawn, so a refused
        // role never costs the learner an attempt.
        let role = role_assessment_id
            .as_deref()
            .map(|id| resolve_role_target(conn, &skill_id, id))
            .transpose()?;
        // A required verified device is judged before anything is drawn too.
        require_device_for(role.as_ref(), request_policy, device)?;
        let floor = match &role {
            Some(role) => trust_profile::role_floor(conn, &role.role_assessment_id)?,
            None => request_policy.and_then(|p| p.min_trust_profile),
        };
        // Judge the floor before anything is drawn, for the same reason.
        let policy_floor = require_policy_floor(conn, &integrity_session_id, floor)?;
        let ctx = load_draw_context(conn, &subject_did, &skill_id)?;
        (
            attempt_id,
            draw(&metas, draw_count.max(1) as usize, seed, &ctx),
            Vec::new(),
            role,
            policy_floor,
            false,
        )
    };

    // A followed council's mark applies to a learner's own new attempts. An
    // attempt someone else asked for keeps the bank's mark, and one already
    // started keeps the mark it started with.
    let pass_threshold = if is_resumed {
        if for_request {
            // Someone else now relies on this open attempt.
            conn.execute(
                "UPDATE assessment_attempts SET pass_threshold_snapshot = ?2
                  WHERE id = ?1 AND exchange_binding IS NULL",
                params![attempt_id, pass_threshold],
            )
            .map_err(|e| e.to_string())?;
        }
        conn.query_row(
            "SELECT COALESCE(pass_threshold_snapshot, ?2) FROM assessment_attempts WHERE id = ?1",
            params![attempt_id, pass_threshold],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?
    } else if role.is_none() && !for_request {
        crate::council::effects::pass_threshold(conn, &bank_id, pass_threshold)
            .map_err(|e| e.to_string())?
    } else {
        pass_threshold
    };

    // Build served questions with options reordered per the shuffle.
    let by_id: std::collections::HashMap<&str, &Q> =
        all.iter().map(|q| (q.id.as_str(), q)).collect();
    let mut served = Vec::with_capacity(drawn.question_ids.len());
    for (qid, order) in drawn.question_ids.iter().zip(drawn.option_orders.iter()) {
        let q = by_id.get(qid.as_str()).ok_or("drawn question vanished")?;
        let options = order
            .iter()
            .filter_map(|&i| q.options.get(i).cloned())
            .collect();
        served.push(ServedQuestion {
            id: qid.clone(),
            prompt: q.prompt.clone(),
            options,
            multiple: q.multiple,
            difficulty: q.difficulty,
        });
    }

    let assessed_bloom = drawn
        .question_ids
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).map(|q| q.bloom.rank()))
        .min()
        .ok_or("assessment has no items")?;
    if !is_resumed {
        let fingerprints = drawn
            .question_ids
            .iter()
            .map(|id| item_fingerprint(db, id))
            .collect::<Result<Vec<_>, _>>()?;
        conn.execute(
            "INSERT INTO assessment_attempts \
             (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, \
              integrity_session_id, started_at, attempt_ordinal, role_assessment_id, \
              assessed_bloom_level, pass_threshold_snapshot, item_fingerprints, \
              llm_probe_consent, request_policy_json) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                attempt_id,
                subject_did,
                bank_id,
                skill_id,
                seed as i64,
                serde_json::to_string(&drawn.question_ids).unwrap_or_default(),
                serde_json::to_string(&drawn.option_orders).unwrap_or_default(),
                integrity_session_id,
                now,
                attempt_ordinal as i64,
                role.as_ref().map(|r| r.role_assessment_id.clone()),
                assessed_bloom,
                pass_threshold,
                serde_json::to_string(&fingerprints).map_err(|e| e.to_string())?,
                llm_probe_consent,
                request_policy.map(request_policy_json).transpose()?,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(StartedAttempt {
        audience_locked: crate::p2p::guardian::audience_closed(conn, &attempt_id)?,
        private_retry: crate::p2p::guardian::private_assessment_retry(conn, &attempt_id)?,
        attempt_id,
        skill_id,
        pass_threshold,
        questions: served,
        draft_answers,
        role,
        policy_floor,
    })
}

/// [`require_verified_device`] for an attempt's role, or else the credential
/// request it answers.
fn require_device_for(
    role: Option<&AttemptRoleTarget>,
    request_policy: Option<&crate::credentials::IssuancePolicy>,
    device: AttemptDevice,
) -> Result<(), String> {
    match role {
        Some(role) if role.verified_device_required => require_device_attested(device),
        Some(_) => Ok(()),
        None => require_verified_device(
            request_policy
                .and_then(|p| p.required_assurance_level.as_deref())
                .and_then(VerifiedAssuranceLevel::parse),
            device,
        ),
    }
}

fn request_policy_json(policy: &crate::credentials::IssuancePolicy) -> Result<String, String> {
    serde_json::to_string(policy).map_err(|e| e.to_string())
}

/// A stored request policy that does not parse must not become "no floor".
fn parse_request_policy(json: &str) -> Result<crate::credentials::IssuancePolicy, String> {
    serde_json::from_str(json).map_err(|e| format!("request policy unreadable: {e}"))
}

/// Judge the policy floor (a sponsor role's or a credential request's)
/// against the monitoring session, record the judgement on the session for
/// issuance to compare with, and refuse when the session does not meet it.
fn require_policy_floor(
    conn: &rusqlite::Connection,
    integrity_session_id: &str,
    floor: Option<crate::sentinel::scoring::TrustProfile>,
) -> Result<PolicyFloor, String> {
    let judged = trust_profile::record_policy_floor(conn, integrity_session_id, floor)?;
    if judged.satisfied {
        return Ok(judged);
    }
    let missing: Vec<&str> = judged.missing.iter().map(|s| s.as_str()).collect();
    Err(format!(
        "policy floor not met: the policy requires the '{}' trust profile, this session runs '{}' (missing: {})",
        judged.required.map_or("none", |p| p.as_str()),
        judged.profile.map_or("none", |p| p.as_str()),
        if missing.is_empty() { "a selected profile".to_string() } else { missing.join(", ") },
    ))
}

/// What the draw needs to know about this learner's history on `skill_id`:
/// how many earlier attempts served each item, and the difficulty band their
/// most recent graded answers point to. Fixed-form attempts list their
/// items in `question_ids`; adaptive attempts store `[]` there and record
/// each served item in `attempt_items`, so both are read and an item counts
/// once per attempt. Ungraded and interrupted attempts count too: the
/// learner still saw the items.
pub(crate) fn load_draw_context(
    conn: &rusqlite::Connection,
    subject_did: &str,
    skill_id: &str,
) -> Result<DrawContext, String> {
    let mut stmt = conn
        .prepare(
            "SELECT item_id, COUNT(*) FROM ( \
                 SELECT a.id AS attempt_id, j.value AS item_id \
                   FROM assessment_attempts a, json_each(a.question_ids) j \
                  WHERE a.subject_did = ?1 AND a.skill_id = ?2 \
                 UNION \
                 SELECT ai.attempt_id, ai.item_id \
                   FROM attempt_items ai \
                   JOIN assessment_attempts a ON a.id = ai.attempt_id \
                  WHERE a.subject_did = ?1 AND a.skill_id = ?2 \
             ) GROUP BY item_id",
        )
        .map_err(|e| e.to_string())?;
    let exposure = stmt
        .query_map(params![subject_did, skill_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as u32))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT i.difficulty, ai.score \
               FROM attempt_items ai \
               JOIN assessment_attempts a ON a.id = ai.attempt_id \
               JOIN assessment_items i ON i.id = ai.item_id \
              WHERE a.subject_did = ?1 AND a.skill_id = ?2 AND ai.score IS NOT NULL \
              ORDER BY ai.graded_at DESC LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let prior: Vec<(u8, f64)> = stmt
        .query_map(
            params![subject_did, skill_id, PRIOR_ANSWERS_FOR_BAND],
            |r| Ok((r.get::<_, i64>(0)?.clamp(1, 5) as u8, r.get::<_, f64>(1)?)),
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(DrawContext {
        exposure,
        band: DifficultyBand::from_prior(&prior),
    })
}

/// How many of the learner's most recent graded answers on a skill set the
/// difficulty band of the next draw. Recent enough to follow improvement,
/// long enough that one bad attempt does not swing the band.
const PRIOR_ANSWERS_FOR_BAND: i64 = 30;

/// Published sponsor roles the learner can assess `skill_id` for. Drives
/// the pre-attempt role chooser; an empty list means no chooser.
#[tauri::command]
pub async fn assessment_open_roles(
    state: State<'_, AppState>,
    skill_id: String,
) -> Result<Vec<AttemptRoleTarget>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.open_roles",
            move |db| open_roles_for_skill(db.conn(), &skill_id),
        )
        .await
}

/// Save fixed-form selections without grading. This is used before entering
/// diagnostics and for idempotent retries within the same monitoring session.
#[tauri::command]
pub async fn assessment_save_draft(
    state: State<'_, AppState>,
    attempt_id: String,
    answers: Vec<SubmittedAnswer>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.save_draft",
            move |db| {
                let conn = db.conn();
                let actor_did = SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID);
                ensure_attempt_owner(conn, &attempt_id, &actor_did)?;
                save_draft_impl(conn, &attempt_id, &answers)
            },
        )
        .await
}

pub(crate) fn save_draft_impl(
    conn: &rusqlite::Connection,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
) -> Result<(), String> {
    let (question_ids_json, option_orders_json): (String, String) = conn
        .query_row(
            "SELECT question_ids, option_orders FROM assessment_attempts \
              WHERE id = ?1 AND graded_at IS NULL AND ended_at IS NULL AND submitted_at IS NULL",
            params![attempt_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "attempt is not open".to_string(),
            other => other.to_string(),
        })?;
    let question_ids: Vec<String> = parse_json_vec(&question_ids_json);
    let option_orders: Vec<Vec<usize>> = parse_json_vec(&option_orders_json);
    let allowed: std::collections::HashMap<&str, usize> = question_ids
        .iter()
        .zip(option_orders.iter())
        .map(|(id, order)| (id.as_str(), order.len()))
        .collect();
    let mut seen = std::collections::HashSet::new();
    for answer in answers {
        let option_count = allowed
            .get(answer.question_id.as_str())
            .ok_or_else(|| format!("question '{}' was not served", answer.question_id))?;
        if !seen.insert(answer.question_id.as_str()) {
            return Err(format!(
                "question '{}' was submitted twice",
                answer.question_id
            ));
        }
        if answer
            .selected
            .iter()
            .any(|position| position >= option_count)
        {
            return Err(format!(
                "question '{}' contains an invalid option position",
                answer.question_id
            ));
        }
    }
    let json = serde_json::to_string(answers).map_err(|e| e.to_string())?;
    let changed = conn
        .execute(
            "UPDATE assessment_attempts SET draft_answers_json = ?1 \
              WHERE id = ?2 AND graded_at IS NULL AND ended_at IS NULL",
            params![json, attempt_id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("attempt is not open".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn assessment_submit_answers(
    state: State<'_, AppState>,
    attempt_id: String,
    answers: Vec<SubmittedAnswer>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.submit",
            move |db| {
                let actor = SettingsStore::get(db.conn(), keys::IDENTITY_LOCAL_DID);
                ensure_attempt_owner(db.conn(), &attempt_id, &actor)?;
                submit_answers_impl(db.conn(), &attempt_id, &answers)
            },
        )
        .await
}

pub(crate) fn submit_answers_impl(
    conn: &rusqlite::Connection,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let (frozen, session): (Option<String>, Option<String>) = conn.query_row(
        "SELECT submitted_answers_json, integrity_session_id FROM assessment_attempts WHERE id=?1 AND ended_at IS NULL",
        [attempt_id], |r| Ok((r.get(0)?,r.get(1)?))).map_err(|e| e.to_string())?;
    let mut normalized = answers.to_vec();
    for answer in &mut normalized {
        answer.selected.sort_unstable();
        answer.selected.dedup();
    }
    normalized.sort_by(|a, b| a.question_id.cmp(&b.question_id));
    let json = serde_json::to_string(&normalized).map_err(|e| e.to_string())?;
    if let Some(frozen) = frozen {
        if frozen != json {
            return Err("answers are already submitted and cannot be changed".into());
        }
        return Ok(());
    }
    require_live_integrity_session(conn, session.as_deref())?;
    save_draft_impl(conn, attempt_id, &normalized)?;
    conn.execute(
        "UPDATE assessment_attempts SET submitted_answers_json=?2, submitted_at=?3 WHERE id=?1",
        params![attempt_id, json, crate::clock::now_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

// ---- grade attempt ------------------------------------------------------

pub(crate) fn ensure_attempt_owner(
    conn: &rusqlite::Connection,
    attempt_id: &str,
    actor_did: &str,
) -> Result<(), String> {
    if actor_did.is_empty() {
        return Err("no local identity".into());
    }
    let owner: String = conn
        .query_row(
            "SELECT subject_did FROM assessment_attempts WHERE id = ?1",
            params![attempt_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if owner != actor_did {
        return Err("assessment attempt belongs to another learner".into());
    }
    Ok(())
}

/// Grade a submitted attempt host-side. On pass, issue an `AssessmentCredential`
/// bound to the attempt's integrity session and recompute derived skill state.
#[tauri::command]
pub async fn assessment_grade(
    state: State<'_, AppState>,
    attempt_id: String,
    answers: Vec<SubmittedAnswer>,
) -> Result<GradeResult, String> {
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let signer = issuer.clone();
    let now = crate::clock::now_rfc3339();
    #[cfg(desktop)]
    let grader_runtime = state.grader_runtime.clone();
    // A paired phone is asked for evidence over the credential before its
    // link closes; any other session uses this device's own platform.
    let attester = crate::sentinel::companion::transport::PairedAttester {
        hub: state.content_node.companion(),
        runtime: tokio::runtime::Handle::current(),
    };
    let manifest = crate::sentinel::scoring::active_manifest();
    let trust = crate::sentinel::attestation::TrustConfig::from_profile();
    // Grading runs in two database jobs with the evidence wait between them,
    // so no write transaction (and no database thread) is held while the
    // phone answers: a rehearsal learns what the credential will ask for,
    // then the committed pass uses the answer.
    let request = {
        #[cfg(desktop)]
        let grader_runtime = grader_runtime.clone();
        let (signer, attempt_id, answers, now) = (
            signer.clone(),
            attempt_id.clone(),
            answers.clone(),
            now.clone(),
        );
        let (manifest, trust) = (manifest.clone(), trust.clone());
        state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "assessment.grade.rehearse",
                move |db| {
                    #[cfg(desktop)]
                    let engine = GradeEngine {
                        runtime: &grader_runtime,
                        budgets: Default::default(),
                    };
                    #[cfg(not(desktop))]
                    let engine = GradeEngine::default();
                    grading_evidence_request(
                        db,
                        &engine,
                        &signer,
                        &attempt_id,
                        &answers,
                        &now,
                        &manifest,
                        &trust,
                    )
                },
            )
            .await?
    };
    let prepared = tokio::task::spawn_blocking(move || {
        crate::credentials::PreparedEvidence::obtain(request, &attester)
    })
    .await
    .map_err(|e| format!("evidence worker failed: {e}"))?;
    let graded = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "assessment.grade",
            move |db| {
                #[cfg(desktop)]
                let engine = GradeEngine {
                    runtime: &grader_runtime,
                    budgets: Default::default(),
                };
                #[cfg(not(desktop))]
                let engine = GradeEngine::default();
                grade_with_prepared(
                    db,
                    &engine,
                    &signer,
                    &attempt_id,
                    &answers,
                    &now,
                    &manifest,
                    &trust,
                    &prepared,
                )
            },
        )
        .await?;
    // A passed attempt may have issued a credential into a list its host has
    // not seen yet; a verifier fetching that list next minute must find it.
    crate::commands::credentials::publish_status_lists_quietly(&state, &issuer, "after grading")
        .await;
    // A new credential can change what a synced grant or listing shows.
    crate::commands::organisations::sync_quietly(&state).await;
    Ok(graded)
}

/// Grading core, separated from Tauri state so it is directly testable.
///
/// Everything that decides whether a credential is earned lives here: the
/// answer key is read, each item is graded, per-item reproducibility triples
/// are persisted, and the attempt is closed exactly once.
pub fn grade_attempt_impl(
    db: &crate::db::Database,
    engine: &GradeEngine<'_>,
    issuer: &Issuer,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
    now: &str,
) -> Result<GradeResult, String> {
    grade_attempt_with(
        db,
        engine,
        issuer,
        attempt_id,
        answers,
        now,
        &GradeIssuance::native(),
    )
}

/// [`grade_attempt_impl`] against an explicit ratio manifest, which scores
/// the attempt's longitudinal consistency before a credential is issued,
/// and an explicit source of attestation evidence. A failure to obtain
/// evidence never fails grading.
///
/// Evidence is obtained with no transaction open
/// ([`crate::credentials::PreparedEvidence`]): a rehearsal learns what the
/// credential will ask for, the attester answers, and the committed pass
/// uses the answer.
pub(crate) fn grade_attempt_with(
    db: &crate::db::Database,
    engine: &GradeEngine<'_>,
    issuer: &Issuer,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
    now: &str,
    issuance: &GradeIssuance<'_>,
) -> Result<GradeResult, String> {
    let request = grading_evidence_request(
        db,
        engine,
        issuer,
        attempt_id,
        answers,
        now,
        &issuance.manifest,
        &issuance.evidence.trust,
    )?;
    let prepared =
        crate::credentials::PreparedEvidence::obtain(request, issuance.evidence.attester);
    grade_with_prepared(
        db,
        engine,
        issuer,
        attempt_id,
        answers,
        now,
        &issuance.manifest,
        &issuance.evidence.trust,
        &prepared,
    )
}

/// The evidence a passing grade's credential will ask its attester for,
/// learned from a grading pass that is rolled back. `None` when the
/// attempt's session carries no stored attestation (no rehearsal is run) or
/// the rehearsal asked for nothing. Errors are the ones grading would give.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grading_evidence_request(
    db: &crate::db::Database,
    engine: &GradeEngine<'_>,
    issuer: &Issuer,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
    now: &str,
    manifest: &crate::sentinel::scoring::RatioManifest,
    trust: &crate::sentinel::attestation::TrustConfig,
) -> Result<Option<crate::credentials::BindRequest>, String> {
    if !attempt_session_attested(db.conn(), attempt_id)? {
        return Ok(None);
    }
    let recorder = crate::credentials::RecordingAttester::default();
    let rehearsal = GradeIssuance {
        manifest: manifest.clone(),
        evidence: crate::credentials::EvidenceSource {
            trust: trust.clone(),
            attester: &recorder,
        },
    };
    grade_pass(
        db, engine, issuer, attempt_id, answers, now, &rehearsal, false,
    )?;
    Ok(recorder.take())
}

/// Grade and commit, answering the credential's evidence request from
/// `prepared`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grade_with_prepared(
    db: &crate::db::Database,
    engine: &GradeEngine<'_>,
    issuer: &Issuer,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
    now: &str,
    manifest: &crate::sentinel::scoring::RatioManifest,
    trust: &crate::sentinel::attestation::TrustConfig,
    prepared: &crate::credentials::PreparedEvidence,
) -> Result<GradeResult, String> {
    let issuance = GradeIssuance {
        manifest: manifest.clone(),
        evidence: crate::credentials::EvidenceSource {
            trust: trust.clone(),
            attester: prepared,
        },
    };
    grade_pass(
        db, engine, issuer, attempt_id, answers, now, &issuance, true,
    )
}

/// Whether the attempt's integrity session carries a stored attestation,
/// the only case in which issuance asks an attester for anything.
pub(crate) fn attempt_session_attested(
    conn: &rusqlite::Connection,
    attempt_id: &str,
) -> Result<bool, String> {
    Ok(conn
        .query_row(
            "SELECT s.attestation_json IS NOT NULL FROM assessment_attempts a \
             JOIN integrity_sessions s ON s.id = a.integrity_session_id WHERE a.id = ?1",
            params![attempt_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false))
}

/// One grading pass in a write transaction, committed only when `commit`
/// is set; a rehearsal's writes are rolled back.
#[allow(clippy::too_many_arguments)]
fn grade_pass(
    db: &crate::db::Database,
    engine: &GradeEngine<'_>,
    issuer: &Issuer,
    attempt_id: &str,
    answers: &[SubmittedAnswer],
    now: &str,
    issuance: &GradeIssuance<'_>,
    commit: bool,
) -> Result<GradeResult, String> {
    let manifest = &issuance.manifest;
    let issuer_did = issuer.did();
    let conn = db.conn();
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    ensure_attempt_owner(conn, attempt_id, issuer_did.as_str())?;

    let completed = conn.query_row(
        "SELECT score, passed, credential_id FROM assessment_attempts WHERE id=?1 AND graded_at IS NOT NULL",
        [attempt_id], |r| Ok(GradeResult { score:r.get(0)?, passed:r.get(1)?, credential_id:r.get(2)?, attestation_evidence: None }))
        .optional().map_err(|e|e.to_string())?;
    if let Some(result) = completed {
        return Ok(result);
    }
    let (frozen, bloom, threshold): (Option<String>, Option<u8>, Option<f64>) = conn.query_row(
        "SELECT submitted_answers_json, assessed_bloom_level, pass_threshold_snapshot FROM assessment_attempts WHERE id=?1 AND ended_at IS NULL",
        [attempt_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|"attempt not found or already graded".to_string())?;
    let frozen = frozen.ok_or("submit answers before grading")?;
    let frozen_answers: Vec<SubmittedAnswer> =
        serde_json::from_str(&frozen).map_err(|e| e.to_string())?;
    let mut submitted = answers.to_vec();
    for answer in &mut submitted {
        answer.selected.sort_unstable();
        answer.selected.dedup();
    }
    submitted.sort_by(|a, b| a.question_id.cmp(&b.question_id));
    if frozen_answers != submitted {
        return Err("grading answers differ from the frozen submission".into());
    }
    let bloom = bloom.ok_or("assessment has no explicit Bloom metadata; start a new attempt")?;
    let threshold = threshold
        .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1.0)
        .ok_or("assessment has no valid pass threshold")?;

    // Load attempt.
    #[allow(clippy::type_complexity)]
    let (
        _bank_id,
        skill_id,
        question_ids_json,
        option_orders_json,
        integrity_session_id,
        attempt_ordinal,
    ): (String, String, String, String, Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT bank_id, skill_id, question_ids, option_orders, integrity_session_id, \
                    attempt_ordinal \
               FROM assessment_attempts \
              WHERE id = ?1 AND graded_at IS NULL AND ended_at IS NULL",
            params![attempt_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            },
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "attempt not found or already graded".into(),
            other => other.to_string(),
        })?;

    let question_ids: Vec<String> = parse_json_vec(&question_ids_json);
    let option_orders: Vec<Vec<usize>> = parse_json_vec(&option_orders_json);
    let fingerprint_json: Option<String> = conn
        .query_row(
            "SELECT item_fingerprints FROM assessment_attempts WHERE id=?1",
            [attempt_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let fingerprints: Vec<String> = serde_json::from_str(
        &fingerprint_json.ok_or("assessment predates item snapshots; start a new attempt")?,
    )
    .map_err(|e| e.to_string())?;
    if fingerprints.len() != question_ids.len()
        || question_ids
            .iter()
            .zip(&fingerprints)
            .any(|(id, expected)| item_fingerprint(db, id).as_ref() != Ok(expected))
    {
        return Err("assessment items changed during the attempt; answers were not graded".into());
    }
    let finalized: bool = conn.query_row(
        "SELECT ended_at IS NOT NULL AND status IN ('completed','review','flagged','suspended') FROM integrity_sessions WHERE id=?1",
        [integrity_session_id.as_deref().ok_or("assessment has no integrity session")?], |r|r.get(0))
        .map_err(|e|e.to_string())?;
    if !finalized {
        return Err("finalize assessment monitoring before grading".into());
    }

    // Grade each item through the unified grader. The key is read inside
    // `items::grade_item` and never reaches a payload.
    let by_answer: std::collections::HashMap<&str, &Vec<usize>> = answers
        .iter()
        .map(|a| (a.question_id.as_str(), &a.selected))
        .collect();

    struct Graded {
        item_id: String,
        points: f64,
        grade: items::ItemGrade,
        option_order: Vec<usize>,
        submission: serde_json::Value,
    }

    let mut graded: Vec<Graded> = Vec::with_capacity(question_ids.len());
    for (item_id, order) in question_ids.iter().zip(option_orders.iter()) {
        let item = items::load_item(db, item_id)?
            .ok_or_else(|| format!("assessment item {item_id} no longer exists"))?;

        let selected = by_answer
            .get(item_id.as_str())
            .map(|v| (*v).clone())
            .unwrap_or_default();
        let submission = serde_json::json!({ "selected_positions": selected });

        let grade = items::grade_item(db, engine, &item, &submission, Some(order))?;
        graded.push(Graded {
            item_id: item_id.clone(),
            points: item.points,
            grade,
            option_order: order.clone(),
            submission,
        });
    }

    // Points-weighted mean, matching the previous host grader's aggregation.
    let total_points: f64 = graded.iter().map(|g| g.points).sum();
    let score = if total_points > 0.0 {
        graded.iter().map(|g| g.grade.score * g.points).sum::<f64>() / total_points
    } else {
        0.0
    };
    let passed = score >= threshold;

    // The score is on the row before issuance (inside this transaction), so
    // the integrity assertion derives the attempt's consistency rung from
    // the attempt itself.
    conn.execute(
        "UPDATE assessment_attempts SET score = ?1 WHERE id = ?2",
        params![score, attempt_id],
    )
    .map_err(|e| e.to_string())?;

    // The outcome against the learner's own history, before the assertion
    // is built: a measured divergence can move the session to review.
    crate::sentinel::consistency::apply_at_grading(conn, attempt_id, score, manifest)?;

    // Persist per-item results, including the reproducibility triple for
    // each one — an attempt total alone cannot be re-derived.
    for (ordinal, g) in graded.iter().enumerate() {
        conn.execute(
            "INSERT OR REPLACE INTO attempt_items \
             (attempt_id, ordinal, item_id, option_order, submission_json, \
              grader_cid, content_cid, submission_cid, score, score_details, graded_at, \
              plugin_manifest_cid) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                attempt_id,
                ordinal as i64,
                g.item_id,
                serde_json::to_string(&g.option_order).unwrap_or_default(),
                serde_json::to_string(&g.submission).unwrap_or_default(),
                g.grade.grader_cid,
                g.grade.content_cid,
                g.grade.submission_cid,
                g.grade.score,
                serde_json::to_string(&g.grade.details).unwrap_or_default(),
                now,
                g.grade.manifest_cid,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    // Issue an AssessmentCredential on pass, bound to the integrity session.
    let mut credential_id = None;
    let mut attestation_evidence = None;
    if passed {
        // Carry each item's reproducibility triple into the credential, so a
        // verifier holding only the VC can re-run the graders and confirm the
        // score without access to this device's database.
        let mut evidence_refs = vec![attempt_id.to_string()];
        let request_binding: Option<String> = conn
            .query_row(
                "SELECT exchange_binding FROM assessment_attempts WHERE id=?1",
                [attempt_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if let Some(binding) = request_binding {
            evidence_refs.push(binding);
        }
        for g in &graded {
            evidence_refs.push(format!(
                "grade:{}:{}:{}",
                g.grade.grader_cid, g.grade.content_cid, g.grade.submission_cid
            ));
        }
        // And the manifest hash of each plugin version that graded, as a
        // plugin credential records it: items name their plugin by id and
        // minimum version, the credential names the bytes.
        for g in &graded {
            let manifest = format!("plugin_manifest:{}", g.grade.manifest_cid);
            if !evidence_refs.contains(&manifest) {
                evidence_refs.push(manifest);
            }
        }

        // Which try this was. A score says nothing about how many attempts
        // preceded it, and "passed on the seventh" is information an
        // employer is entitled to — it is the difference between capability
        // and persistence.
        if let Some(ordinal) = attempt_ordinal {
            evidence_refs.push(format!("attempt_ordinal:{ordinal}"));
        }

        let claim = SkillClaim {
            skill_id: skill_id.clone(),
            level: bloom,
            score,
            evidence_refs: evidence_refs.clone(),
            rubric_version: Some("assessment-items-bloom-v1".into()),
            assessment_method: Some("proctored_quiz".into()),
            provenance: None, // AssessmentCredential type weight already dominates
        };
        let req = crate::credentials::IssueCredentialRequest {
            credential_type: CredentialType::AssessmentCredential,
            subject: issuer_did.clone(),
            claim: Claim::Skill(claim),
            evidence_refs,
            expiration_date: None,
            supersedes: None,
            integrity_session_id: integrity_session_id.clone(),
            integrity_policy: None,
        };
        let issued = crate::credentials::issue_with(conn, issuer, &req, now, &issuance.evidence)
            .map_err(|e| e.to_string())?;
        credential_id = Some(
            issued
                .credential
                .id
                .ok_or("issued assessment credential has no ID")?,
        );
        attestation_evidence = Some(issued.evidence);
    }

    conn.execute(
        "UPDATE assessment_attempts SET score = ?1, passed = ?2, credential_id = ?3, graded_at = ?4 \
         WHERE id = ?5",
        params![score, passed as i64, credential_id, now, attempt_id],
    )
    .map_err(|e| e.to_string())?;

    if !commit {
        // A rehearsal: everything above is rolled back with the transaction.
        drop(tx);
        return Ok(GradeResult {
            score,
            passed,
            credential_id,
            attestation_evidence,
        });
    }
    if passed {
        crate::aggregation::store::recompute_all_impl(conn, now).map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(GradeResult {
        score,
        passed,
        credential_id,
        attestation_evidence,
    })
}

#[cfg(test)]
mod interruption_tests {
    use super::*;
    use crate::db::Database;

    fn setup() -> Database {
        let db = Database::open_in_memory().expect("db");
        db.run_migrations().expect("migrations");
        db.conn()
            .execute_batch(
                "INSERT INTO question_banks (id, skill_id, label, ratified)
                 VALUES ('bank', 'skill', 'Skill', 1);
                 INSERT INTO integrity_sessions (id, status) VALUES ('old', 'active');
                 INSERT INTO integrity_sessions (id, status) VALUES ('current', 'active');
                 INSERT INTO assessment_attempts
                   (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders,
                    integrity_session_id, started_at)
                 VALUES ('attempt', 'did:key:zLearner', 'bank', 'skill', 1, '[]', '[]',
                         'old', '2026-09-14T00:00:00Z');",
            )
            .expect("fixture");
        db
    }

    #[test]
    fn a_different_monitoring_session_consumes_the_open_attempt() {
        let db = setup();
        assert_eq!(
            end_interrupted_attempts(
                db.conn(),
                "did:key:zLearner",
                "skill",
                "current",
                "2026-09-14T01:00:00Z",
            )
            .unwrap(),
            1
        );
        let state: (Option<String>, Option<String>, Option<String>, Option<i64>) = db
            .conn()
            .query_row(
                "SELECT ended_at, end_reason, graded_at, passed
                   FROM assessment_attempts WHERE id = 'attempt'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(state.0.as_deref(), Some("2026-09-14T01:00:00Z"));
        assert_eq!(state.1.as_deref(), Some("interrupted"));
        assert!(state.2.is_none());
        assert!(state.3.is_none());
    }

    #[test]
    fn the_same_monitoring_session_can_retry_without_consuming_again() {
        let db = setup();
        assert_eq!(
            end_interrupted_attempts(
                db.conn(),
                "did:key:zLearner",
                "skill",
                "old",
                "2026-09-14T01:00:00Z",
            )
            .unwrap(),
            0
        );
        let ended: Option<String> = db
            .conn()
            .query_row(
                "SELECT ended_at FROM assessment_attempts WHERE id = 'attempt'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(ended.is_none());
    }

    #[test]
    fn monitoring_session_must_exist_and_remain_open() {
        let db = setup();
        assert!(require_live_integrity_session(db.conn(), None)
            .unwrap_err()
            .contains("required"));
        assert!(require_live_integrity_session(db.conn(), Some("missing"))
            .unwrap_err()
            .contains("missing"));
        db.conn()
            .execute(
                "UPDATE integrity_sessions SET ended_at = '2026-09-14T00:30:00Z'
                  WHERE id = 'current'",
                [],
            )
            .unwrap();
        assert!(require_live_integrity_session(db.conn(), Some("current"))
            .unwrap_err()
            .contains("ended"));
        assert_eq!(
            require_live_integrity_session(db.conn(), Some("old")).unwrap(),
            "old"
        );
    }
}

/// Attempt grading, end to end, against a real database and the real
/// built-in grader.
///
/// Desktop-gated because it drives the wasm runtime. The mobile path is
/// covered by `assessment::mcq`'s equivalence tests, which prove the native
/// scorer produces what this one does.
#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use crate::crypto::did::{test_did as derive_did_key, Did};
    use crate::db::Database;
    use crate::plugins::wasm_runtime::GraderRuntime;
    use crate::plugins::{builtins, registry};
    use ed25519_dalek::SigningKey;
    use tempfile::TempDir;

    const NOW: &str = "2026-07-22T00:00:00Z";

    struct Ctx {
        db: Database,
        runtime: GraderRuntime,
        issuer: Issuer,
        did: Did,
        _dir: TempDir,
    }

    impl Ctx {
        fn engine(&self) -> GradeEngine<'_> {
            GradeEngine {
                runtime: &self.runtime,
                budgets: Default::default(),
            }
        }
    }

    /// A bank of two single-answer items: item 0 correct is option 0, item 1
    /// correct is option 1. Threshold defaults to 0.7, so one of two right
    /// (0.5) fails and both right (1.0) passes.
    fn setup() -> Ctx {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let dir = TempDir::new().unwrap();

        let mcq = builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "mcq")
            .expect("mcq builtin");
        registry::install_builtin(&db, dir.path(), crate::plugins::files::test_store(), mcq)
            .expect("install mcq");

        db.conn()
            .execute_batch(
                r#"
                INSERT INTO question_banks (id, skill_id, label, ratified, draw_count)
                VALUES ('bank_t', 'skill_rust', 'T', 1, 2);
                INSERT INTO integrity_sessions (id,status) VALUES ('test-session','active');
                INSERT INTO assessment_items
                    (id, item_kind, skill_id, content_public, grader_private, bank_id, ratified)
                VALUES
                  ('q1', 'mcq', 'skill_rust',
                   json_object('kind', 'single', 'prompt', 'one?',
                               'options', json('["a","b","c"]')),
                   json_object('correct_indices', json('[0]')), 'bank_t', 1),
                  ('q2', 'mcq', 'skill_rust',
                   json_object('kind', 'single', 'prompt', 'two?',
                               'options', json('["a","b","c"]')),
                   json_object('correct_indices', json('[1]')), 'bank_t', 1);
                "#,
            )
            .unwrap();

        let key = SigningKey::from_bytes(&[7u8; 32]);
        let did = derive_did_key(&key);
        db.conn()
            .execute(
                "INSERT INTO assessment_attempts \
                 (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, \
                  started_at, attempt_ordinal, integrity_session_id, assessed_bloom_level, pass_threshold_snapshot) \
                 VALUES ('att_1', ?1, 'bank_t', 'skill_rust', 1, ?2, ?3, ?4, 1, 'test-session', 0, 0.7)",
                params![
                    did.0,
                    r#"["q1","q2"]"#,
                    // Identity orders: served position == original index.
                    r#"[[0,1,2],[0,1,2]]"#,
                    NOW,
                ],
            )
            .unwrap();

        let fingerprints = ["q1", "q2"]
            .iter()
            .map(|id| item_fingerprint(&db, id).unwrap())
            .collect::<Vec<_>>();
        db.conn()
            .execute(
                "UPDATE assessment_attempts SET item_fingerprints=?1 WHERE id='att_1'",
                [serde_json::to_string(&fingerprints).unwrap()],
            )
            .unwrap();
        Ctx {
            db,
            runtime: GraderRuntime::new().unwrap(),
            issuer: Issuer::from_key(key),
            did,
            _dir: dir,
        }
    }

    #[test]
    fn edited_item_cannot_change_a_frozen_assessment_result() {
        let ctx = setup();
        let answers = vec![answer("q1", &[0]), answer("q2", &[1])];
        prepare(&ctx, &answers);
        ctx.db
            .conn()
            .execute("UPDATE assessment_items SET points=99 WHERE id='q1'", [])
            .unwrap();
        let error = grade_attempt_impl(&ctx.db, &ctx.engine(), &ctx.issuer, "att_1", &answers, NOW)
            .unwrap_err();
        assert!(error.contains("items changed"));
    }

    fn answer(q: &str, selected: &[usize]) -> SubmittedAnswer {
        SubmittedAnswer {
            question_id: q.to_string(),
            selected: selected.to_vec(),
        }
    }

    fn prepare(ctx: &Ctx, answers: &[SubmittedAnswer]) {
        submit_answers_impl(ctx.db.conn(), "att_1", answers).unwrap();
        ctx.db.conn().execute("UPDATE integrity_sessions SET ended_at=?1, status='completed', integrity_score=0.9 WHERE id='test-session'", [NOW]).unwrap();
    }

    fn grade(ctx: &Ctx, answers: &[SubmittedAnswer]) -> GradeResult {
        prepare(ctx, answers);
        grade_attempt_impl(&ctx.db, &ctx.engine(), &ctx.issuer, "att_1", answers, NOW)
            .expect("grading succeeds")
    }

    #[test]
    fn graded_item_counts_follow_the_locked_audience_after_ordinary_submission() {
        use crate::p2p::guardian::{self, AssessmentDisclosureInput};
        let ctx = setup();
        let conn = ctx.db.conn();
        conn.execute_batch(
            "INSERT INTO subject_fields(id,name) VALUES('maths','Maths');
             INSERT INTO subjects(id,name,subject_field_id) VALUES('fractions','Fractions','maths');
             INSERT INTO skills(id,name,subject_id) VALUES('skill_rust','Compare thirds and sixths','fractions')"
        ).unwrap();
        for link in ["A", "B"] {
            conn.execute(
                "INSERT INTO guardian_links(id,side,peer_did,shared_key,status,linked_from)
                VALUES (?1,'ward',?1,zeroblob(32),'active','2024-01-01T00:00:00Z')",
                [link],
            )
            .unwrap();
        }
        let inputs = [
            ("A", "outcome_and_evidence", true),
            ("B", "outcome_only", false),
        ]
        .map(|(id, scope, share_breakdown)| AssessmentDisclosureInput {
            link_id: id.into(),
            disclosure_scope: scope.into(),
            preview_summary: String::new(),
            share_breakdown,
        });
        guardian::lock_assessment_disclosure(conn, "att_1", false, &inputs).unwrap();
        assert_eq!(
            grade(&ctx, &[answer("q1", &[0]), answer("q2", &[2])]).score,
            0.5
        );
        for id in ["A", "B"] {
            let payload = guardian::build_recipient_payload(conn, id).unwrap();
            let evidence = payload
                .items
                .iter()
                .find(|item| item.source_entity_id == "att_1")
                .unwrap();
            assert_eq!(evidence.data["score"], 0.5);
            assert_eq!(
                evidence.data["full_credit_items"].as_i64(),
                (id == "A").then_some(1)
            );
            assert_eq!(
                evidence.data["graded_items"].as_i64(),
                (id == "A").then_some(2)
            );
            assert!(!serde_json::to_string(&payload)
                .unwrap()
                .contains("selected_positions"));
            assert!(evidence.data.get("feedback").is_none());
            let adult = Database::open_in_memory().unwrap();
            adult.run_migrations().unwrap();
            adult
                .conn()
                .execute(
                    "INSERT INTO guardian_links(id,side,peer_did,shared_key,status)
                 VALUES(?,'guardian',?,zeroblob(32),'active')",
                    params![id, ctx.did.as_str()],
                )
                .unwrap();
            guardian::apply_activity_payload(adult.conn(), id, &payload).unwrap();
            let suggestion = crate::guardian_notebooks::notebook(adult.conn(), id)
                .unwrap()
                .recommendation
                .unwrap();
            assert_eq!(suggestion.evidence.data["score"], 0.5);
            assert_eq!(
                suggestion.activity,
                if id == "A" {
                    "paper_strips"
                } else {
                    "review_together"
                }
            );
        }
    }

    #[test]
    fn all_correct_passes_and_issues_a_credential() {
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        assert_eq!(r.score, 1.0);
        assert!(r.passed);
        assert!(
            r.credential_id.is_some(),
            "a passing attempt must credential"
        );
    }

    #[test]
    fn a_pass_issues_even_when_evidence_over_the_credential_cannot_be_obtained() {
        use crate::credentials::{EvidenceBinding, EvidenceSource};
        use crate::sentinel::attestation::{
            apple_app_id, session_nonce, AttestationPayload, BindingAttester, DeviceAttestation,
            Platform, TrustConfig,
        };
        use alexandria_verify::attestation::test_support::{build_world, AAGUID_PROD};
        use alexandria_verify::attestation::{verify_evidence, AttestationOutcome};

        struct PhoneGone;
        impl BindingAttester for PhoneGone {
            fn bind(&self, _: &str, _: &DeviceAttestation, _: &[u8; 32]) -> Result<String, String> {
                Err("the paired phone is no longer linked to this session".into())
            }
        }

        let ctx = setup();
        // The session ran on an iPhone whose App Attest key attested it.
        let started = "2026-07-21T23:00:00Z";
        let w = build_world(
            &apple_app_id(),
            session_nonce("test-session", started),
            AAGUID_PROD,
            0,
        );
        let record = DeviceAttestation {
            platform: Platform::Ios,
            nonce_hex: hex::encode(session_nonce("test-session", started)),
            app_id: apple_app_id(),
            payload: AttestationPayload::AppAttest {
                key_id_b64: w.key_id_b64(),
                attestation_b64: w.attestation_b64(),
                assertion_b64: None,
                asserted_root: None,
            },
            captured_at: started.into(),
            companion: None,
        };
        ctx.db
            .conn()
            .execute(
                "UPDATE integrity_sessions SET started_at = ?1, attestation_json = ?2,
                        assurance_level = 'device_attested' WHERE id = 'test-session'",
                params![started, serde_json::to_string(&record).unwrap()],
            )
            .unwrap();
        let answers = [answer("q1", &[0]), answer("q2", &[1])];
        prepare(&ctx, &answers);
        let trust = TrustConfig {
            apple_root_pem: w.root_pem.clone(),
            ..TrustConfig::default()
        };
        let result = grade_attempt_with(
            &ctx.db,
            &ctx.engine(),
            &ctx.issuer,
            "att_1",
            &answers,
            NOW,
            &GradeIssuance {
                manifest: crate::sentinel::scoring::active_manifest(),
                evidence: EvidenceSource {
                    trust: trust.clone(),
                    attester: &PhoneGone,
                },
            },
        )
        .expect("grading commits");
        assert!(result.passed);
        // The learner is told the credential could only be session-bound.
        assert_eq!(
            result.attestation_evidence,
            Some(EvidenceBinding::Session {
                reason: "the paired phone is no longer linked to this session".into()
            })
        );
        let stored =
            crate::credentials::store::get(ctx.db.conn(), result.credential_id.as_deref().unwrap())
                .unwrap()
                .unwrap();
        assert_eq!(
            verify_evidence(&stored, &trust.inputs()),
            AttestationOutcome::VerifiedSessionBound {
                platform: Platform::Ios,
                companion: false,
            }
        );
    }

    /// Evidence over the credential is obtained with no write transaction
    /// open: a paired phone can take seconds to answer, and a grade's write
    /// transaction would hold the profile's only database thread meanwhile.
    /// The proof obtained outside still binds the committed credential.
    #[test]
    fn evidence_over_the_credential_is_obtained_outside_the_write_transaction() {
        use crate::credentials::{EvidenceBinding, EvidenceSource};
        use crate::sentinel::attestation::{
            apple_app_id, session_nonce, AttestationPayload, BindingAttester, DeviceAttestation,
            Platform, TrustConfig,
        };
        use alexandria_verify::attestation::test_support::{
            b64, build_assertion, build_world, World, AAGUID_PROD,
        };
        use alexandria_verify::attestation::{verify_evidence, AttestationOutcome};

        /// Signs what issuance asks for, noting whether a transaction was
        /// open on the profile's connection when it was asked.
        struct Watcher<'a> {
            world: &'a World,
            conn: &'a rusqlite::Connection,
            in_transaction: std::cell::RefCell<Vec<bool>>,
        }
        impl BindingAttester for Watcher<'_> {
            fn bind(
                &self,
                _: &str,
                _: &DeviceAttestation,
                digest: &[u8; 32],
            ) -> Result<String, String> {
                self.in_transaction
                    .borrow_mut()
                    .push(!self.conn.is_autocommit());
                Ok(b64(&build_assertion(self.world, digest, 2)))
            }
        }

        let ctx = setup();
        let started = "2026-07-21T23:00:00Z";
        let w = build_world(
            &apple_app_id(),
            session_nonce("test-session", started),
            AAGUID_PROD,
            0,
        );
        let record = DeviceAttestation {
            platform: Platform::Ios,
            nonce_hex: hex::encode(session_nonce("test-session", started)),
            app_id: apple_app_id(),
            payload: AttestationPayload::AppAttest {
                key_id_b64: w.key_id_b64(),
                attestation_b64: w.attestation_b64(),
                assertion_b64: None,
                asserted_root: None,
            },
            captured_at: started.into(),
            companion: None,
        };
        ctx.db
            .conn()
            .execute(
                "UPDATE integrity_sessions SET started_at = ?1, attestation_json = ?2,
                        assurance_level = 'device_attested' WHERE id = 'test-session'",
                params![started, serde_json::to_string(&record).unwrap()],
            )
            .unwrap();
        let answers = [answer("q1", &[0]), answer("q2", &[1])];
        prepare(&ctx, &answers);
        let trust = TrustConfig {
            apple_root_pem: w.root_pem.clone(),
            ..TrustConfig::default()
        };
        let watcher = Watcher {
            world: &w,
            conn: ctx.db.conn(),
            in_transaction: Default::default(),
        };
        let result = grade_attempt_with(
            &ctx.db,
            &ctx.engine(),
            &ctx.issuer,
            "att_1",
            &answers,
            NOW,
            &GradeIssuance {
                manifest: crate::sentinel::scoring::active_manifest(),
                evidence: EvidenceSource {
                    trust: trust.clone(),
                    attester: &watcher,
                },
            },
        )
        .expect("grading commits");

        assert_eq!(*watcher.in_transaction.borrow(), vec![false]);
        assert_eq!(
            result.attestation_evidence,
            Some(EvidenceBinding::Credential)
        );
        let stored =
            crate::credentials::store::get(ctx.db.conn(), result.credential_id.as_deref().unwrap())
                .unwrap()
                .unwrap();
        assert_eq!(
            verify_evidence(&stored, &trust.inputs()),
            AttestationOutcome::VerifiedCredentialBound {
                platform: Platform::Ios,
                companion: false,
            }
        );
    }

    /// An earlier attempt on the skill, the day before, with every item wrong.
    fn failed_earlier_attempt(ctx: &Ctx) {
        let conn = ctx.db.conn();
        conn.execute(
            "INSERT INTO assessment_attempts \
             (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, \
              started_at, graded_at, score, passed) \
             VALUES ('att_0', ?1, 'bank_t', 'skill_rust', 1, '[]', '[]', \
                     '2026-07-21T00:00:00Z', '2026-07-21T00:00:00Z', 0.0, 0)",
            [&ctx.did.0],
        )
        .unwrap();
        for ordinal in 0..6 {
            conn.execute(
                "INSERT INTO attempt_items (attempt_id, ordinal, item_id, score, graded_at) \
                 VALUES ('att_0', ?1, 'q1', 0.0, '2026-07-21T00:00:00Z')",
                [ordinal],
            )
            .unwrap();
        }
    }

    fn integrity_status(ctx: &Ctx, credential_id: Option<String>) -> serde_json::Value {
        let json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id=?1",
                [credential_id.expect("a credential")],
                |r| r.get(0),
            )
            .unwrap();
        let vc: serde_json::Value = serde_json::from_str(&json).unwrap();
        vc.pointer("/integrity/status").cloned().unwrap()
    }

    #[test]
    fn a_pass_that_outruns_the_learners_history_is_reviewed_once_divergence_is_measured() {
        use crate::sentinel::scoring::{ProfileRatios, RatioManifest, DEFAULT_PROFILE};
        let ctx = setup();
        failed_earlier_attempt(&ctx);
        let mut measured = RatioManifest::uncertified();
        measured.version = "test-certified".into();
        measured.profiles.insert(
            DEFAULT_PROFILE.into(),
            ProfileRatios {
                threshold: 2.0,
                ratios: [("longitudinal_divergence".to_string(), 3.0)].into(),
            },
        );
        let answers = [answer("q1", &[0]), answer("q2", &[1])];
        prepare(&ctx, &answers);
        let result = grade_attempt_with(
            &ctx.db,
            &ctx.engine(),
            &ctx.issuer,
            "att_1",
            &answers,
            NOW,
            &GradeIssuance {
                manifest: measured,
                ..GradeIssuance::native()
            },
        )
        .unwrap();
        assert!(result.passed, "review is not a verdict");
        assert_eq!(
            integrity_status(&ctx, result.credential_id),
            serde_json::json!("review")
        );
    }

    #[test]
    fn a_pass_in_step_with_the_learners_history_is_issued_on_the_consistent_rung() {
        use crate::sentinel::verification::{
            record_verification, NewVerification, VerificationOutcome,
        };
        let ctx = setup();
        let conn = ctx.db.conn();
        // The day before: an attempt on the skill with every item right.
        failed_earlier_attempt(&ctx);
        conn.execute("UPDATE attempt_items SET score = 1.0", [])
            .unwrap();
        // Both items observed, and a probe asking something new (an authored
        // variant) satisfied in the session.
        conn.execute(
            "INSERT INTO integrity_observed_items (session_id, item_id)
             SELECT 'test-session', value FROM assessment_attempts, json_each(question_ids)
              WHERE assessment_attempts.id = 'att_1'",
            [],
        )
        .unwrap();
        record_verification(
            conn,
            &NewVerification {
                session_id: "test-session",
                attempt_id: Some("att_1"),
                step: "probe",
                policy: "reseed",
                outcome: VerificationOutcome::Satisfied,
                reason: None,
                subject_ref: None,
                detail: serde_json::json!({ "source": "variant" }),
            },
        )
        .unwrap();

        let result = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let json: String = conn
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id=?1",
                [result.credential_id.expect("a credential")],
                |r| r.get(0),
            )
            .unwrap();
        let vc: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            vc.pointer("/integrity/verificationRung"),
            Some(&serde_json::json!("consistent"))
        );
    }

    #[test]
    fn an_unmeasured_divergence_does_not_change_the_issued_integrity() {
        let ctx = setup();
        failed_earlier_attempt(&ctx);
        let result = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        assert_eq!(
            integrity_status(&ctx, result.credential_id),
            serde_json::json!("completed")
        );
    }

    #[test]
    fn issuance_uses_assessed_bloom_and_final_integrity() {
        let ctx = setup();
        let result = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id=?1",
                [result.credential_id.unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        let vc: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            vc.pointer("/credentialSubject/level"),
            Some(&serde_json::json!(0))
        );
        assert_eq!(
            vc.pointer("/integrity/status"),
            Some(&serde_json::json!("completed"))
        );
    }

    #[test]
    fn native_assessment_is_discoverable_and_verifies_as_a_bound_share() {
        use alexandria_verify::exchange::{
            present_credential, verify_share, CredentialRequest, IssuerState,
        };
        let ctx = setup();
        ctx.db.conn().execute("UPDATE assessment_attempts SET exchange_binding='request:demo:nonce' WHERE id='att_1'", []).unwrap();
        let result = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let preview = super::super::talent_index::get_talent_index_preview_impl(
            ctx.db.conn(),
            ctx.did.as_str(),
            NOW,
        )
        .unwrap();
        let skill = preview
            .candidates
            .iter()
            .find(|s| s.skill_id == "skill_rust")
            .expect("earned skill can be published");
        assert_eq!(skill.bloom_level, 0);
        assert_eq!(skill.issuer_clusters, 0);
        let json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id=?1",
                [result.credential_id.unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        let now = chrono::DateTime::parse_from_rfc3339(NOW)
            .unwrap()
            .timestamp();
        let request = CredentialRequest {
            id: "demo".into(),
            audience: "urn:demo".into(),
            nonce: "nonce".into(),
            organization: "Demo".into(),
            subject_did: ctx.did.0.clone(),
            skill_id: "skill_rust".into(),
            network_id: "preprod".into(),
            taxonomy_digest: "test-digest".into(),
            purpose: "Assessment demo".into(),
            role_label: "Engineer".into(),
            require_new_assessment: true,
            created_at: now,
            expires_at: now + 900,
            issuance_policy: None,
        };
        let signed = present_credential(
            request.clone(),
            serde_json::from_str(&json).unwrap(),
            Some(IssuerState {
                revoked: false,
                suspended: false,
                suspended_until: None,
                superseded: false,
            }),
            now,
            ctx.issuer.signing_keys(),
        )
        .unwrap();
        let verdict = verify_share(&signed, &request, now, NOW).unwrap();
        assert_eq!(
            verdict.acceptance_decision,
            alexandria_verify::vc::AcceptanceDecision::Accept
        );
    }

    #[test]
    fn submission_freezes_answers_and_requires_terminal_monitoring() {
        let ctx = setup();
        let answers = [answer("q1", &[0]), answer("q2", &[1])];
        submit_answers_impl(ctx.db.conn(), "att_1", &answers).unwrap();
        assert!(submit_answers_impl(ctx.db.conn(), "att_1", &[])
            .unwrap_err()
            .contains("cannot be changed"));
        assert!(save_draft_impl(ctx.db.conn(), "att_1", &[]).is_err());
        assert!(
            grade_attempt_impl(&ctx.db, &ctx.engine(), &ctx.issuer, "att_1", &answers, NOW)
                .unwrap_err()
                .contains("finalize assessment monitoring")
        );
        prepare(&ctx, &answers);
        assert!(
            grade_attempt_impl(&ctx.db, &ctx.engine(), &ctx.issuer, "att_1", &[], NOW)
                .unwrap_err()
                .contains("frozen submission")
        );
        assert!(grade(&ctx, &answers).passed);
    }

    #[test]
    fn another_learner_or_mismatched_signing_key_cannot_grade_the_attempt() {
        let ctx = setup();
        let other_key = SigningKey::from_bytes(&[88; 32]);
        assert!(grade_attempt_impl(
            &ctx.db,
            &ctx.engine(),
            &Issuer::from_key(other_key.clone()),
            "att_1",
            &[answer("q1", &[0]), answer("q2", &[1])],
            NOW
        )
        .is_err());
        let rows: i64 = ctx
            .db
            .conn()
            .query_row("SELECT COUNT(*) FROM attempt_items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 0);
        assert!(grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]).passed);
    }

    #[test]
    fn failed_grading_rolls_back_items_credential_status_and_derived_state_before_retry() {
        let ctx = setup();
        prepare(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let tables = [
            "attempt_items",
            "credentials",
            "credential_status_lists",
            "credential_anchors",
            "derived_skill_states",
            "derived_skill_state_history",
            "reputation_assertions",
        ];
        let counts = || {
            tables
                .iter()
                .map(|table| {
                    ctx.db
                        .conn()
                        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                            row.get::<_, i64>(0)
                        })
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let baseline = counts();
        for trigger in [
            "BEFORE INSERT ON attempt_items WHEN NEW.ordinal = 1",
            "BEFORE INSERT ON credentials",
            "BEFORE UPDATE OF graded_at ON assessment_attempts",
            "BEFORE INSERT ON derived_skill_states",
        ] {
            ctx.db.conn().execute_batch(&format!(
                "CREATE TEMP TRIGGER fail_grade {trigger} BEGIN SELECT RAISE(ABORT, 'injected grade failure'); END;"
            )).unwrap();
            let result = grade_attempt_impl(
                &ctx.db,
                &ctx.engine(),
                &ctx.issuer,
                "att_1",
                &[answer("q1", &[0]), answer("q2", &[1])],
                NOW,
            );
            assert!(result.unwrap_err().contains("injected grade failure"));
            assert_eq!(counts(), baseline);
            let unchanged: bool = ctx.db.conn().query_row(
                "SELECT graded_at IS NULL AND score IS NULL AND passed IS NULL AND credential_id IS NULL
                 FROM assessment_attempts WHERE id = 'att_1'", [], |row| row.get(0),
            ).unwrap();
            assert!(unchanged);
            ctx.db
                .conn()
                .execute_batch("DROP TRIGGER fail_grade;")
                .unwrap();
        }
        let result = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        assert!(result.passed);
        assert!(result.credential_id.is_some());
        assert_eq!(counts()[0], 2);
        assert_eq!(counts()[1], baseline[1] + 1);
    }

    #[test]
    fn half_correct_fails_and_issues_nothing() {
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[0])]);
        assert_eq!(r.score, 0.5);
        assert!(!r.passed);
        assert!(r.credential_id.is_none());
    }

    #[test]
    fn every_item_records_its_reproducibility_triple() {
        // The point of routing through the unified grader: an attempt total
        // is not re-derivable, but each item is.
        let ctx = setup();
        grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let mut stmt = ctx
            .db
            .conn()
            .prepare(
                "SELECT ordinal, item_id, grader_cid, content_cid, submission_cid, score \
                   FROM attempt_items WHERE attempt_id = 'att_1' ORDER BY ordinal",
            )
            .unwrap();
        let rows: Vec<(i64, String, String, String, String, f64)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect();

        assert_eq!(rows.len(), 2, "one row per served item");
        for (ordinal, item, grader, content, submission, score) in rows {
            assert!(
                ["q1", "q2"].contains(&item.as_str()),
                "unexpected item {item}"
            );
            assert_eq!(grader.len(), 64, "item {ordinal} has no grader cid");
            assert_eq!(content.len(), 64);
            assert_eq!(submission.len(), 64);
            assert_eq!(score, 1.0);
        }
    }

    #[test]
    fn credential_carries_each_grade_triple() {
        // A verifier holding only the VC must be able to re-run the graders,
        // so the triples travel with the credential, not just the local DB.
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let vc_json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                params![r.credential_id.unwrap()],
                |row| row.get(0),
            )
            .unwrap();

        let grade_refs = vc_json.matches("grade:").count();
        assert!(
            grade_refs >= 2,
            "credential should reference both item grades, found {grade_refs} in {vc_json}"
        );
        assert!(
            vc_json.contains("att_1"),
            "credential should reference the attempt"
        );
    }

    /// Like a plugin credential, a bank credential names the exact plugin
    /// version that graded: the manifest hash of the installed MCQ plugin.
    #[test]
    fn credential_records_the_manifest_hash_of_the_plugin_that_graded() {
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let mcq = crate::plugins::builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "mcq")
            .unwrap();
        let manifest = crate::plugins::verifier::compute_plugin_cid(mcq.manifest_json);

        let vc_json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                params![r.credential_id.unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        let reference = format!("plugin_manifest:{manifest}");
        assert!(
            vc_json.contains(&reference),
            "credential should name {reference}: {vc_json}"
        );
    }

    #[test]
    fn the_answer_key_never_enters_the_credential() {
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);
        let vc_json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                params![r.credential_id.unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            !vc_json.contains("correct_indices"),
            "credential leaks the key"
        );
        assert!(
            !vc_json.contains("grader_private"),
            "credential leaks private content"
        );
    }

    #[test]
    fn an_attempt_grades_only_once() {
        // `graded_at IS NULL` is the single-use guard; without it a learner
        // could resubmit until they passed.
        let ctx = setup();
        grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let second = grade_attempt_impl(
            &ctx.db,
            &ctx.engine(),
            &ctx.issuer,
            "att_1",
            &[answer("q1", &[0]), answer("q2", &[1])],
            NOW,
        );
        assert!(second.unwrap().passed);
        let count: i64 = ctx
            .db
            .conn()
            .query_row("SELECT COUNT(*) FROM credentials", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn unanswered_items_score_zero_rather_than_failing() {
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0])]);
        assert_eq!(r.score, 0.5);
        assert!(!r.passed);
    }

    #[test]
    fn attempt_row_is_closed_with_score_and_verdict() {
        let ctx = setup();
        grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let (score, passed, graded_at): (f64, i64, Option<String>) = ctx
            .db
            .conn()
            .query_row(
                "SELECT score, passed, graded_at FROM assessment_attempts WHERE id = 'att_1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(score, 1.0);
        assert_eq!(passed, 1);
        assert!(graded_at.is_some());
        assert!(crate::p2p::guardian::lock_assessment_disclosure(
            ctx.db.conn(),
            "att_1",
            false,
            &[]
        )
        .is_err());
    }

    #[test]
    fn credential_records_which_attempt_succeeded() {
        // "Passed on attempt 1" and "passed on attempt 9" describe very
        // different learners, and only the credential can carry that.
        let ctx = setup();
        let r = grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let vc_json: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT signed_vc_json FROM credentials WHERE id = ?1",
                params![r.credential_id.unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            vc_json.contains("attempt_ordinal:"),
            "credential should record the attempt ordinal: {vc_json}"
        );
    }

    #[test]
    fn attempt_history_is_scoped_to_one_learner_and_skill() {
        // A cooldown must not leak across learners or skills; either would
        // block someone for another person's activity.
        let ctx = setup();
        ctx.db
            .conn()
            .execute_batch(
                "INSERT INTO assessment_attempts
                   (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders, started_at)
                 VALUES
                   ('other_did', 'did:key:zSomeoneElse', 'bank_t', 'skill_rust', 1, '[]', '[]',
                    '2026-07-22T11:00:00Z'),
                   ('other_skill', 'did:key:zSelf', 'bank_t', 'skill_go', 1, '[]', '[]',
                    '2026-07-22T11:00:00Z');",
            )
            .unwrap();

        let mine = load_attempt_history(ctx.db.conn(), &ctx.did.0, "skill_rust").unwrap();
        assert_eq!(
            mine.len(),
            1,
            "only this learner's attempts at this skill should count"
        );
    }

    #[test]
    fn history_reports_ungraded_attempts_as_open() {
        let ctx = setup();
        let history = load_attempt_history(ctx.db.conn(), &ctx.did.0, "skill_rust").unwrap();
        assert_eq!(history.len(), 1);
        assert!(
            history[0].graded_at.is_none(),
            "the seeded attempt has not been graded yet"
        );
        assert!(history[0].passed.is_none());
    }

    #[test]
    fn guardian_retry_preview_and_lock_stay_private_even_if_the_caller_requests_an_outcome() {
        use crate::p2p::guardian::{
            lock_assessment_disclosure, preview_assessment_disclosure, AssessmentDisclosureInput,
        };
        let ctx = setup();
        let conn = ctx.db.conn();
        conn.execute(
            "UPDATE assessment_attempts SET attempt_ordinal = 2 WHERE id = 'att_1'",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO guardian_links (id, side, peer_did, status, shared_key)
             VALUES ('link-fern', 'ward', 'did:key:fern', 'active', zeroblob(32))",
            [],
        )
        .unwrap();
        let preview = preview_assessment_disclosure(conn, "att_1", false).unwrap();
        assert!(!preview[0].will_share);
        let locked = lock_assessment_disclosure(
            conn,
            "att_1",
            false,
            &[AssessmentDisclosureInput {
                share_breakdown: false,
                link_id: "link-fern".into(),
                disclosure_scope: "outcome_only".into(),
                preview_summary: String::new(),
            }],
        )
        .unwrap();
        assert_eq!(locked[0].disclosure_scope, "none");
        assert!(locked[0].is_practice);
    }

    #[test]
    fn first_answer_freezes_an_omitted_guardian_audience_even_if_draft_is_cleared() {
        let ctx = setup();
        let conn = ctx.db.conn();
        save_draft_impl(conn, "att_1", &[answer("q1", &[0])]).unwrap();
        save_draft_impl(conn, "att_1", &[]).unwrap();
        assert!(
            crate::p2p::guardian::lock_assessment_disclosure(conn, "att_1", false, &[]).is_err()
        );
    }

    #[test]
    fn fixed_attempt_draft_is_validated_and_saved() {
        let ctx = setup();
        save_draft_impl(
            ctx.db.conn(),
            "att_1",
            &[answer("q1", &[0, 2]), answer("q2", &[])],
        )
        .unwrap();
        let saved: String = ctx
            .db
            .conn()
            .query_row(
                "SELECT draft_answers_json FROM assessment_attempts WHERE id = 'att_1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let round_trip: Vec<SubmittedAnswer> = serde_json::from_str(&saved).unwrap();
        assert_eq!(round_trip.len(), 2);
        assert_eq!(round_trip[0].question_id, "q1");
        assert_eq!(round_trip[0].selected, vec![0, 2]);

        assert!(
            save_draft_impl(ctx.db.conn(), "att_1", &[answer("not-served", &[0])])
                .unwrap_err()
                .contains("not served")
        );
        assert!(
            save_draft_impl(ctx.db.conn(), "att_1", &[answer("q1", &[3])])
                .unwrap_err()
                .contains("invalid option")
        );
    }

    #[test]
    fn diagnostics_ended_attempt_rejects_draft_and_grading() {
        let ctx = setup();
        ctx.db
            .conn()
            .execute(
                "UPDATE assessment_attempts SET ended_at = ?1, end_reason = 'diagnostics' \
                  WHERE assessment_attempts.id = 'att_1'",
                [NOW],
            )
            .unwrap();

        assert!(save_draft_impl(ctx.db.conn(), "att_1", &[])
            .unwrap_err()
            .contains("not open"));
        assert!(
            grade_attempt_impl(&ctx.db, &ctx.engine(), &ctx.issuer, "att_1", &[], NOW,)
                .unwrap_err()
                .contains("not found or already graded")
        );
    }

    #[test]
    fn history_reflects_a_graded_attempt() {
        let ctx = setup();
        grade(&ctx, &[answer("q1", &[0]), answer("q2", &[1])]);

        let history = load_attempt_history(ctx.db.conn(), &ctx.did.0, "skill_rust").unwrap();
        assert_eq!(history.len(), 1);
        assert!(history[0].graded_at.is_some());
        assert_eq!(history[0].passed, Some(true));
    }

    #[test]
    fn banks_carry_the_default_policy_after_migration() {
        // Existing banks must acquire a sane policy rather than NULLs that
        // would parse into something permissive by accident.
        let ctx = setup();
        let (cooldowns, window, score_policy, max): (String, i64, String, Option<i64>) = ctx
            .db
            .conn()
            .query_row(
                "SELECT cooldown_hours, attempt_window_days, score_policy, max_attempts
                   FROM question_banks WHERE id = 'bank_t'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();

        assert_eq!(cooldowns, "[0,24,72,168]");
        assert_eq!(window, 90);
        assert_eq!(score_policy, "best");
        assert!(
            max.is_none(),
            "no hard cap by default — cooldowns do the work"
        );
    }

    fn hours_before_now(h: i64) -> String {
        (chrono::DateTime::parse_from_rfc3339(NOW).unwrap() - chrono::Duration::hours(h))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    }

    fn seed_taxonomy(ctx: &Ctx) {
        // compute_path joins skills -> subjects; a plan needs real skill rows.
        ctx.db
            .conn()
            .execute_batch(
                "INSERT OR IGNORE INTO subject_fields (id, name) VALUES ('sf', 'Field');
                 INSERT OR IGNORE INTO subjects (id, name, subject_field_id)
                 VALUES ('sub', 'Subject', 'sf');
                 INSERT OR IGNORE INTO skills (id, name, subject_id, bloom_level)
                 VALUES ('skill_rust', 'Rust', 'sub', 'apply'),
                        ('skill_async', 'Async', 'sub', 'analyze');
                 INSERT OR IGNORE INTO skill_prerequisites (skill_id, prerequisite_id)
                 VALUES ('skill_async', 'skill_rust');",
            )
            .unwrap();
    }

    #[test]
    fn plan_marks_a_skill_with_a_ratified_bank_assessable() {
        let ctx = setup();
        seed_taxonomy(&ctx);
        // Clear the seeded open attempt so it doesn't drive a cooldown.
        ctx.db
            .conn()
            .execute_batch("DELETE FROM assessment_attempts")
            .unwrap();

        let plan = plan_goal_impl(ctx.db.conn(), &ctx.did.0, &["skill_rust".into()], NOW).unwrap();
        let rust = plan
            .steps
            .iter()
            .find(|s| s.skill_id == "skill_rust")
            .unwrap();
        assert!(rust.has_assessment);
        assert!(rust.assessable_now);
        assert_eq!(plan.next_skill_id.as_deref(), Some("skill_rust"));
    }

    #[test]
    fn plan_pulls_in_prerequisites_and_orders_them_first() {
        let ctx = setup();
        seed_taxonomy(&ctx);
        ctx.db
            .conn()
            .execute_batch("DELETE FROM assessment_attempts")
            .unwrap();

        // Goal is the advanced skill; its prerequisite must appear, earlier.
        let plan = plan_goal_impl(ctx.db.conn(), &ctx.did.0, &["skill_async".into()], NOW).unwrap();
        let ids: Vec<&str> = plan.steps.iter().map(|s| s.skill_id.as_str()).collect();
        assert!(
            ids.contains(&"skill_rust"),
            "prerequisite should be in the plan"
        );
        let rust_pos = ids.iter().position(|s| *s == "skill_rust").unwrap();
        let async_pos = ids.iter().position(|s| *s == "skill_async").unwrap();
        assert!(
            rust_pos < async_pos,
            "prerequisite must precede its dependent"
        );
    }

    #[test]
    fn plan_locks_a_skill_whose_prerequisite_is_unproven() {
        let ctx = setup();
        seed_taxonomy(&ctx);
        ctx.db
            .conn()
            .execute_batch("DELETE FROM assessment_attempts")
            .unwrap();

        let plan = plan_goal_impl(ctx.db.conn(), &ctx.did.0, &["skill_async".into()], NOW).unwrap();
        let adv = plan
            .steps
            .iter()
            .find(|s| s.skill_id == "skill_async")
            .unwrap();
        assert_eq!(adv.status, "locked");
        assert!(!adv.assessable_now);
        assert_eq!(
            adv.blocked_reason.as_deref(),
            Some("prerequisites not yet met")
        );
    }

    #[test]
    fn plan_reflects_a_cooldown_from_recent_attempts() {
        let ctx = setup();
        seed_taxonomy(&ctx);
        // A graded attempt one hour ago triggers the first (24h) cooldown.
        ctx.db
            .conn()
            .execute_batch("DELETE FROM assessment_attempts")
            .unwrap();
        ctx.db
            .conn()
            .execute(
                "INSERT INTO assessment_attempts
                   (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders,
                    started_at, graded_at, passed, attempt_ordinal)
                 VALUES ('recent', ?1, 'bank_t', 'skill_rust', 1, '[]', '[]', ?2, ?2, 0, 1)",
                params![ctx.did.0, hours_before_now(1)],
            )
            .unwrap();

        let plan = plan_goal_impl(ctx.db.conn(), &ctx.did.0, &["skill_rust".into()], NOW).unwrap();
        let rust = plan
            .steps
            .iter()
            .find(|s| s.skill_id == "skill_rust")
            .unwrap();
        assert!(
            !rust.assessable_now,
            "a skill in cooldown is not assessable"
        );
        assert!(rust.cooldown_until.is_some());
        assert_eq!(rust.blocked_reason.as_deref(), Some("in cooldown"));
    }

    #[test]
    fn plan_says_no_assessment_when_the_bank_is_unratified() {
        let ctx = setup();
        seed_taxonomy(&ctx);
        ctx.db
            .conn()
            .execute_batch(
                "DELETE FROM assessment_attempts;
             UPDATE question_banks SET ratified = 0 WHERE id = 'bank_t';",
            )
            .unwrap();

        let plan = plan_goal_impl(ctx.db.conn(), &ctx.did.0, &["skill_rust".into()], NOW).unwrap();
        let rust = plan
            .steps
            .iter()
            .find(|s| s.skill_id == "skill_rust")
            .unwrap();
        assert!(
            !rust.has_assessment,
            "an unratified bank is not an available assessment"
        );
        assert_eq!(
            rust.blocked_reason.as_deref(),
            Some("no assessment available yet")
        );
    }
}

#[cfg(test)]
mod role_target_tests {
    use super::*;
    use crate::commands::role_assessment::{
        create_organization_impl, create_role_assessment_impl, set_role_assessment_status_impl,
        CreateRoleAssessmentRequest,
    };
    use crate::credentials::IssuancePolicy;
    use crate::db::Database;
    use crate::sentinel::trust_profile::{
        select_for_session, BenchmarkResult, Capabilities, ProfileRequest, TrustProfile,
    };

    const NOW: &str = "2026-10-09T00:00:00Z";

    fn setup() -> Database {
        let db = Database::open_in_memory().expect("db");
        db.run_migrations().expect("migrations");
        SettingsStore::set(
            db.conn(),
            keys::IDENTITY_LOCAL_DID,
            "did:key:zLearner".to_string(),
        )
        .unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO question_banks (id, skill_id, label, ratified, draw_count)
                 VALUES ('bank_t', 'skill_rust', 'T', 1, 1);
                 INSERT INTO assessment_items
                     (id, item_kind, skill_id, content_public, grader_private, bank_id, ratified, bloom_level)
                 VALUES ('q1', 'mcq', 'skill_rust',
                         json_object('kind', 'single', 'prompt', 'one?',
                                     'options', json('[\"a\",\"b\"]')),
                         json_object('correct_indices', json('[0]')), 'bank_t', 1, 'remember');
                 INSERT INTO integrity_sessions (id, status) VALUES ('isess_live', 'active');",
            )
            .expect("fixture");
        db
    }

    fn role(
        conn: &rusqlite::Connection,
        org_id: &str,
        title: &str,
        skills: &[&str],
        floor: Option<TrustProfile>,
    ) -> String {
        let req = CreateRoleAssessmentRequest {
            org_id: org_id.into(),
            role_title: title.into(),
            job_description: None,
            course_id: None,
            skill_ids: skills.iter().map(|s| (*s).to_string()).collect(),
            issuance_policy: Some(IssuancePolicy {
                min_trust_profile: floor,
                ..Default::default()
            }),
            required_assurance_level: None,
        };
        let ra = create_role_assessment_impl(conn, &req, NOW).unwrap();
        set_role_assessment_status_impl(conn, &ra.id, "published", NOW).unwrap();
        ra.id
    }

    #[test]
    fn open_roles_are_published_and_cover_the_skill() {
        let db = setup();
        let conn = db.conn();
        let org = create_organization_impl(conn, "Acme", "stake_owner", None, NOW).unwrap();
        let rust = role(
            conn,
            &org.id,
            "Rust Dev",
            &["skill_rust", "skill_go"],
            Some(TrustProfile::Camera),
        );
        let _go_only = role(conn, &org.id, "Go Dev", &["skill_go"], None);
        let archived = role(conn, &org.id, "Old Rust", &["skill_rust"], None);
        set_role_assessment_status_impl(conn, &archived, "archived", NOW).unwrap();

        let open = open_roles_for_skill(conn, "skill_rust").unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].role_assessment_id, rust);
        assert_eq!(open[0].org_name, "Acme");
        assert!(open[0].camera_required);
        assert!(open_roles_for_skill(conn, "skill_py").unwrap().is_empty());
    }

    #[test]
    fn an_unparseable_policy_is_an_error_not_a_lenient_default() {
        let db = setup();
        let conn = db.conn();
        let org = create_organization_impl(conn, "Acme", "stake_owner", None, NOW).unwrap();
        let id = role(
            conn,
            &org.id,
            "Rust Dev",
            &["skill_rust"],
            Some(TrustProfile::Camera),
        );
        conn.execute(
            "UPDATE role_assessments SET issuance_policy_json = '{not json' WHERE id = ?1",
            params![id],
        )
        .unwrap();
        assert!(open_roles_for_skill(conn, "skill_rust").is_err());
        assert!(resolve_role_target(conn, "skill_rust", &id).is_err());
    }

    #[test]
    fn a_floor_without_the_camera_does_not_require_it() {
        let db = setup();
        let conn = db.conn();
        let org = create_organization_impl(conn, "Acme", "stake_owner", None, NOW).unwrap();
        role(
            conn,
            &org.id,
            "Rust Dev",
            &["skill_rust"],
            Some(TrustProfile::Attested),
        );
        let open = open_roles_for_skill(conn, "skill_rust").unwrap();
        assert!(!open[0].camera_required);
    }

    #[test]
    fn resolve_refuses_unknown_draft_and_non_covering_roles() {
        let db = setup();
        let conn = db.conn();
        let org = create_organization_impl(conn, "Acme", "stake_owner", None, NOW).unwrap();
        assert_eq!(
            resolve_role_target(conn, "skill_rust", "nope").unwrap_err(),
            "role assessment not found"
        );
        let draft = role(conn, &org.id, "Draft", &["skill_rust"], None);
        set_role_assessment_status_impl(conn, &draft, "draft", NOW).unwrap();
        assert_eq!(
            resolve_role_target(conn, "skill_rust", &draft).unwrap_err(),
            "role assessment is not open for attempts"
        );
        let go = role(conn, &org.id, "Go Dev", &["skill_go"], None);
        assert!(resolve_role_target(conn, "skill_rust", &go)
            .unwrap_err()
            .contains("does not cover skill 'skill_rust'"));
    }

    #[test]
    fn a_new_attempt_stores_the_chosen_role_and_a_resume_reports_it() {
        let db = setup();
        let org = create_organization_impl(db.conn(), "Acme", "stake_owner", None, NOW).unwrap();
        let rust = role(db.conn(), &org.id, "Rust Dev", &["skill_rust"], None);

        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            Some(rust.clone()),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        let role = started.role.expect("role target");
        assert_eq!(role.role_assessment_id, rust);
        let stored: Option<String> = db
            .conn()
            .query_row(
                "SELECT role_assessment_id FROM assessment_attempts WHERE id = 'att_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored.as_deref(), Some(rust.as_str()));

        // A retry under the same session resumes the attempt and reports the
        // stored role even when the request names none.
        let resumed = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            8,
            "att_2".into(),
            NOW.into(),
        )
        .unwrap();
        assert_eq!(resumed.attempt_id, "att_1");
        assert_eq!(
            resumed.role.map(|r| r.role_assessment_id).as_deref(),
            Some(rust.as_str())
        );
    }

    #[test]
    fn a_refused_role_does_not_create_an_attempt() {
        let db = setup();
        let err = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            Some("missing".into()),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap_err();
        assert_eq!(err, "role assessment not found");
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM assessment_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn an_attempt_without_a_role_has_none() {
        let db = setup();
        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        assert!(started.role.is_none());
    }

    fn floor_role(conn: &rusqlite::Connection, org_id: &str, floor: TrustProfile) -> String {
        let req = CreateRoleAssessmentRequest {
            org_id: org_id.into(),
            role_title: format!("{} floor", floor.as_str()),
            job_description: None,
            course_id: None,
            skill_ids: vec!["skill_rust".into()],
            issuance_policy: Some(IssuancePolicy {
                min_trust_profile: Some(floor),
                ..Default::default()
            }),
            required_assurance_level: None,
        };
        let ra = create_role_assessment_impl(conn, &req, NOW).unwrap();
        set_role_assessment_status_impl(conn, &ra.id, "published", NOW).unwrap();
        ra.id
    }

    fn camera_request(role: Option<String>) -> ProfileRequest {
        let camera = Capabilities {
            camera: true,
            ..Default::default()
        };
        ProfileRequest {
            capabilities: camera,
            consent: camera,
            role_assessment_id: role,
            exchange_request_id: None,
        }
    }

    #[test]
    fn a_policy_floor_the_session_misses_refuses_the_attempt_before_any_item() {
        let db = setup();
        let org = create_organization_impl(db.conn(), "Acme", "stake_owner", None, NOW).unwrap();
        let camera_role = floor_role(db.conn(), &org.id, TrustProfile::Camera);
        // No camera consent: the session runs `core`.
        let chosen = select_for_session(
            db.conn(),
            "isess_live",
            &ProfileRequest {
                role_assessment_id: Some(camera_role.clone()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(chosen.record.selection.profile, TrustProfile::Core);
        assert!(!chosen.policy_floor.satisfied, "told at selection");

        let err = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            Some(camera_role),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap_err();
        assert!(err.contains("policy floor"), "{err}");
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM assessment_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "a refused floor costs no attempt");

        // Without a role there is no floor to miss.
        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        assert!(started.policy_floor.satisfied);
        assert_eq!(started.policy_floor.required, None);
        assert_eq!(started.policy_floor.profile, Some(TrustProfile::Core));
    }

    fn verified_device_role(conn: &rusqlite::Connection, org_id: &str) -> String {
        let req = CreateRoleAssessmentRequest {
            org_id: org_id.into(),
            role_title: "Verified device".into(),
            job_description: None,
            course_id: None,
            skill_ids: vec!["skill_rust".into()],
            issuance_policy: None,
            required_assurance_level: Some("device_attested".into()),
        };
        let ra = create_role_assessment_impl(conn, &req, NOW).unwrap();
        set_role_assessment_status_impl(conn, &ra.id, "published", NOW).unwrap();
        ra.id
    }

    fn attempts(db: &Database) -> i64 {
        db.conn()
            .query_row("SELECT COUNT(*) FROM assessment_attempts", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_role_requiring_a_verified_device_is_refused_on_a_desktop_before_any_item() {
        let db = setup();
        let org = create_organization_impl(db.conn(), "Acme", "stake_owner", None, NOW).unwrap();
        let role = verified_device_role(db.conn(), &org.id);
        // The learner sees the requirement before choosing the role.
        assert!(open_roles_for_skill(db.conn(), "skill_rust")
            .unwrap()
            .iter()
            .any(|r| r.role_assessment_id == role && r.verified_device_required));

        let start = |device: AttemptDevice| {
            start_attempt_on_db(
                &db,
                "skill_rust".into(),
                Some("isess_live".into()),
                AttemptPolicySource::Role(Some(role.clone())),
                device,
            )
        };
        let err = start(AttemptDevice::DESKTOP).unwrap_err();
        assert!(err.starts_with("verified_device_required:iphone:"), "{err}");
        assert_eq!(attempts(&db), 0, "refused before anything is drawn");
        // With Android attestation enabled, any attesting phone will do.
        let err = start(AttemptDevice {
            android_attestation: true,
            ..AttemptDevice::DESKTOP
        })
        .unwrap_err();
        assert!(err.starts_with("verified_device_required:phone:"), "{err}");
        // An Android phone cannot reach `device_attested` until then.
        let err = start(AttemptDevice {
            kind: DeviceKind::Android,
            android_attestation: false,
        })
        .unwrap_err();
        assert!(err.starts_with("verified_device_required:iphone:"), "{err}");
        assert_eq!(attempts(&db), 0);

        let started = start(AttemptDevice {
            kind: DeviceKind::Iphone,
            android_attestation: false,
        })
        .unwrap();
        assert!(!started.questions.is_empty());
        assert!(started.role.unwrap().verified_device_required);
    }

    #[test]
    fn a_request_requiring_a_verified_device_is_refused_on_a_desktop_and_a_lower_one_is_not() {
        let db = setup();
        let policy = |level: &str| IssuancePolicy {
            required_assurance_level: Some(level.into()),
            ..Default::default()
        };
        let start = |policy: &IssuancePolicy, device: AttemptDevice| {
            start_attempt_on_db(
                &db,
                "skill_rust".into(),
                Some("isess_live".into()),
                AttemptPolicySource::Request(Some(policy)),
                device,
            )
        };
        let err = start(&policy("device_attested"), AttemptDevice::DESKTOP).unwrap_err();
        assert!(err.starts_with(VERIFIED_DEVICE_REQUIRED), "{err}");
        assert_eq!(attempts(&db), 0);
        // A paired phone meets `companion_attested`, so a desktop may start.
        assert!(start(&policy("companion_attested"), AttemptDevice::DESKTOP).is_ok());
    }

    #[test]
    fn a_generated_probe_role_is_announced_and_the_first_starts_consent_is_kept() {
        use crate::assessment::probes::ProbePolicy;
        let db = setup();
        let org = create_organization_impl(db.conn(), "Acme", "stake_owner", None, NOW).unwrap();
        let req = CreateRoleAssessmentRequest {
            org_id: org.id.clone(),
            role_title: "Generated follow-ups".into(),
            job_description: None,
            course_id: None,
            skill_ids: vec!["skill_rust".into()],
            issuance_policy: Some(IssuancePolicy {
                probe_policy: Some(ProbePolicy::Llm),
                probe_connection_id: Some("conn".into()),
                ..Default::default()
            }),
            required_assurance_level: None,
        };
        let role = create_role_assessment_impl(db.conn(), &req, NOW)
            .unwrap()
            .id;
        set_role_assessment_status_impl(db.conn(), &role, "published", NOW).unwrap();
        let open = open_roles_for_skill(db.conn(), "skill_rust").unwrap();
        assert!(open
            .iter()
            .any(|r| r.role_assessment_id == role && r.generated_probes));

        let consent = || -> bool {
            db.conn()
                .query_row(
                    "SELECT llm_probe_consent FROM assessment_attempts WHERE id = 'att_1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let start = |id: &str, consent: bool| {
            start_attempt_with_consent_db(
                &db,
                "skill_rust".into(),
                Some("isess_live".into()),
                Some(role.clone()),
                7,
                id.into(),
                NOW.into(),
                consent,
            )
            .unwrap()
        };
        assert!(start("att_1", true).role.unwrap().generated_probes);
        assert!(consent());
        // A retry resumes the same attempt and keeps the first answer.
        assert_eq!(start("att_2", false).attempt_id, "att_1");
        assert!(consent());
    }

    #[test]
    fn a_session_running_the_camera_meets_a_camera_floor_at_attempt_start() {
        let db = setup();
        let org = create_organization_impl(db.conn(), "Acme", "stake_owner", None, NOW).unwrap();
        let camera_role = floor_role(db.conn(), &org.id, TrustProfile::Camera);
        let fast = BenchmarkResult {
            detect_ms: 10.0,
            liveness_ms: 5.0,
            track_ms: 1.0,
        };
        select_for_session(
            db.conn(),
            "isess_live",
            &camera_request(Some(camera_role.clone())),
            Some(&fast),
        )
        .unwrap();
        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            Some(camera_role),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        assert!(started.policy_floor.satisfied);
        assert_eq!(started.policy_floor.required, Some(TrustProfile::Camera));
        // Unattested, so `full` is out and `camera` is the highest permitted.
        assert_eq!(started.policy_floor.profile, Some(TrustProfile::Camera));
    }

    fn store_request(
        conn: &rusqlite::Connection,
        policy: IssuancePolicy,
    ) -> alexandria_verify::exchange::CredentialRequest {
        let request = crate::exchange_requests::tests::request("req-1", "skill_rust", Some(policy));
        crate::exchange_requests::store(conn, "https://cloud.example", &request, 200, NOW).unwrap();
        request
    }

    #[test]
    fn an_attempt_started_from_a_request_with_a_camera_floor_locks_a_camera_profile() {
        use crate::assessment::probes::{effective_probe_policy, ProbePolicy};
        let db = setup();
        let request = store_request(
            db.conn(),
            IssuancePolicy {
                min_trust_profile: Some(TrustProfile::Camera),
                probe_policy: Some(ProbePolicy::Reseed),
                ..Default::default()
            },
        );
        let fast = BenchmarkResult {
            detect_ms: 10.0,
            liveness_ms: 5.0,
            track_ms: 1.0,
        };
        let chosen = select_for_session(
            db.conn(),
            "isess_live",
            &ProfileRequest {
                exchange_request_id: Some("req-1".into()),
                ..camera_request(None)
            },
            Some(&fast),
        )
        .unwrap();
        assert_eq!(chosen.record.selection.profile, TrustProfile::Camera);
        assert_eq!(chosen.policy_floor.required, Some(TrustProfile::Camera));
        assert!(chosen.policy_floor.satisfied);

        let started = crate::commands::exchange::start_request_attempt(
            &db,
            &request,
            "isess_live".into(),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        assert!(started.role.is_none());
        assert!(started.policy_floor.satisfied);
        assert_eq!(started.policy_floor.required, Some(TrustProfile::Camera));
        assert_eq!(started.policy_floor.profile, Some(TrustProfile::Camera));
        // The attempt keeps the request's policy: its probe policy runs.
        assert_eq!(
            effective_probe_policy(db.conn(), "att_1").unwrap(),
            ProbePolicy::Reseed
        );
        let binding: String = db
            .conn()
            .query_row(
                "SELECT exchange_binding FROM assessment_attempts WHERE id = 'att_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(binding, "request:req-1:req-1-nonce");
    }

    #[test]
    fn a_council_pass_mark_never_reaches_an_attempt_someone_else_asked_for() {
        let mark = |db: &crate::db::Database, id: &str| -> f64 {
            db.conn()
                .query_row(
                    "SELECT pass_threshold_snapshot FROM assessment_attempts WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        // Neither request names an issuance policy.
        let request = |db: &crate::db::Database| {
            let request = crate::exchange_requests::tests::request("req-1", "skill_rust", None);
            crate::commands::exchange::start_request_attempt(
                db,
                &request,
                "isess_live".into(),
                7,
                "att_request".into(),
                NOW.into(),
            )
            .unwrap()
            .attempt_id
        };
        let lowered = || {
            let db = setup();
            let own: f64 = db
                .conn()
                .query_row(
                    "SELECT pass_threshold FROM question_banks
                      WHERE skill_id = 'skill_rust' AND ratified = 1 ORDER BY created_at LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            db.conn()
                .execute(
                    "INSERT INTO council_pass_marks (bank_id, pass_threshold, council_id)
                     SELECT id, 0.3, 'c' FROM question_banks WHERE skill_id = 'skill_rust'",
                    [],
                )
                .unwrap();
            assert_ne!(own, 0.3);
            (db, own)
        };

        let (db, own) = lowered();
        assert_eq!(mark(&db, &request(&db)), own);

        // The learner's own attempt gets it, until a request picks it up.
        let (db, own) = lowered();
        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            7,
            "att_own".into(),
            NOW.into(),
        )
        .unwrap();
        assert_eq!(mark(&db, &started.attempt_id), 0.3);
        assert_eq!(request(&db), started.attempt_id);
        assert_eq!(mark(&db, &started.attempt_id), own);
    }

    #[test]
    fn a_request_floor_the_session_misses_refuses_the_attempt_before_any_item() {
        let db = setup();
        let request = store_request(
            db.conn(),
            IssuancePolicy {
                min_trust_profile: Some(TrustProfile::Camera),
                ..Default::default()
            },
        );
        // A request this device has not verified sets no floor: refused.
        let unknown = ProfileRequest {
            exchange_request_id: Some("unknown".into()),
            ..Default::default()
        };
        assert!(select_for_session(db.conn(), "isess_live", &unknown, None).is_err());
        // Neither a role and a request together.
        let both = ProfileRequest {
            role_assessment_id: Some("role".into()),
            exchange_request_id: Some("req-1".into()),
            ..Default::default()
        };
        assert!(select_for_session(db.conn(), "isess_live", &both, None).is_err());

        // No camera: the session runs `core`, and the learner is told.
        let chosen = select_for_session(
            db.conn(),
            "isess_live",
            &ProfileRequest {
                exchange_request_id: Some("req-1".into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(chosen.record.selection.profile, TrustProfile::Core);
        assert!(!chosen.policy_floor.satisfied);

        let err = crate::commands::exchange::start_request_attempt(
            &db,
            &request,
            "isess_live".into(),
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap_err();
        assert!(err.contains("policy floor"), "{err}");
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM assessment_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "a refused floor costs no attempt");
    }

    #[test]
    fn served_questions_say_whether_several_answers_count() {
        let db = setup();
        db.conn()
            .execute_batch(
                "UPDATE question_banks SET draw_count = 2 WHERE id = 'bank_t';
                 INSERT INTO assessment_items
                     (id, item_kind, skill_id, content_public, grader_private, bank_id, ratified, bloom_level)
                 VALUES ('q2', 'mcq', 'skill_rust',
                         json_object('kind', 'multi', 'prompt', 'two?',
                                     'options', json('[\"a\",\"b\",\"c\"]')),
                         json_object('correct_indices', json('[0,2]')), 'bank_t', 1, 'remember');",
            )
            .unwrap();
        let started = start_attempt_db(
            &db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            7,
            "att_1".into(),
            NOW.into(),
        )
        .unwrap();
        let multiple: std::collections::HashMap<_, _> = started
            .questions
            .iter()
            .map(|q| (q.id.as_str(), q.multiple))
            .collect();
        assert_eq!(multiple.get("q1"), Some(&false));
        assert_eq!(multiple.get("q2"), Some(&true));
    }
}

#[cfg(test)]
mod adaptive_draw_tests {
    //! The fixed-form draw adapts to the learner: it skips items this profile
    //! has already been served, always includes the bank's transfer items,
    //! and centres on the difficulty band their earlier answers suggest.
    use super::*;
    use crate::db::Database;
    use std::collections::HashSet;

    const NOW: &str = "2026-10-09T00:00:00Z";
    const DID: &str = "did:key:zLearner";

    /// A ratified bank with no cooldown, so successive attempts are allowed.
    fn setup(draw_count: i64) -> Database {
        let db = Database::open_in_memory().expect("db");
        db.run_migrations().expect("migrations");
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, DID.to_string()).unwrap();
        db.conn()
            .execute(
                "INSERT INTO question_banks (id, skill_id, label, ratified, draw_count, cooldown_hours)
                 VALUES ('bank_d', 'skill_rust', 'D', 1, ?1, '[0]')",
                params![draw_count],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO integrity_sessions (id, status) VALUES ('isess_live', 'active')",
                [],
            )
            .unwrap();
        db
    }

    fn add_item(db: &Database, id: &str, difficulty: u8, transfer: bool) {
        let content = serde_json::json!({
            "kind": "single",
            "prompt": format!("{id}?"),
            "options": ["a", "b", "c"],
            "transfer": transfer,
        });
        db.conn()
            .execute(
                "INSERT INTO assessment_items
                     (id, item_kind, skill_id, content_public, grader_private, difficulty,
                      bank_id, ratified, bloom_level)
                 VALUES (?1, 'mcq', 'skill_rust', ?2, '{\"correct_indices\":[0]}', ?3,
                         'bank_d', 1, 'remember')",
                params![id, content.to_string(), difficulty],
            )
            .unwrap();
    }

    /// A finished earlier attempt that served `items` with the given scores.
    fn prior_attempt(db: &Database, id: &str, items: &[(&str, f64)]) {
        let ids: Vec<&str> = items.iter().map(|(q, _)| *q).collect();
        let orders: Vec<Vec<usize>> = items.iter().map(|_| vec![0, 1, 2]).collect();
        db.conn()
            .execute(
                "INSERT INTO assessment_attempts
                     (id, subject_did, bank_id, skill_id, seed, question_ids, option_orders,
                      started_at, graded_at, score, passed, attempt_ordinal)
                 VALUES (?1, ?2, 'bank_d', 'skill_rust', 1, ?3, ?4,
                         '2026-10-01T00:00:00Z', '2026-10-01T00:10:00Z', 0.5, 0, 1)",
                params![
                    id,
                    DID,
                    serde_json::to_string(&ids).unwrap(),
                    serde_json::to_string(&orders).unwrap()
                ],
            )
            .unwrap();
        for (ordinal, (item, score)) in items.iter().enumerate() {
            db.conn()
                .execute(
                    "INSERT INTO attempt_items (attempt_id, ordinal, item_id, score, graded_at)
                     VALUES (?1, ?2, ?3, ?4, '2026-10-01T00:10:00Z')",
                    params![id, ordinal as i64, item, score],
                )
                .unwrap();
        }
    }

    fn start(db: &Database, seed: u64) -> StartedAttempt {
        start_attempt_db(
            db,
            "skill_rust".into(),
            Some("isess_live".into()),
            None,
            seed,
            format!("att_{seed}"),
            NOW.into(),
        )
        .unwrap()
    }

    fn drawn(started: &StartedAttempt) -> HashSet<String> {
        started.questions.iter().map(|q| q.id.clone()).collect()
    }

    /// Start a fresh attempt in a fresh database for every seed, so each
    /// draw sees the same history.
    fn draws_over_seeds(build: impl Fn() -> Database) -> Vec<HashSet<String>> {
        (0..12u64)
            .map(|seed| drawn(&start(&build(), seed)))
            .collect()
    }

    #[test]
    fn items_already_served_to_the_profile_are_excluded_while_unseen_ones_remain() {
        let build = || {
            let db = setup(3);
            for i in 0..10 {
                add_item(&db, &format!("q{i}"), 3, false);
            }
            prior_attempt(&db, "prior", &[("q0", 1.0), ("q1", 0.0), ("q2", 1.0)]);
            db
        };
        for set in draws_over_seeds(build) {
            assert_eq!(set.len(), 3);
            for seen in ["q0", "q1", "q2"] {
                assert!(!set.contains(seen), "{seen} was served before: {set:?}");
            }
        }
    }

    #[test]
    fn an_exhausted_bank_falls_back_to_the_least_exposed_items() {
        let build = || {
            let db = setup(2);
            for i in 0..4 {
                add_item(&db, &format!("q{i}"), 3, false);
            }
            // q0 and q1 served twice, q2 once, q3 never.
            prior_attempt(&db, "p1", &[("q0", 1.0), ("q1", 1.0)]);
            prior_attempt(&db, "p2", &[("q0", 0.0), ("q1", 0.0), ("q2", 1.0)]);
            db
        };
        let expected: HashSet<String> = ["q2", "q3"].map(String::from).into();
        for set in draws_over_seeds(build) {
            assert_eq!(set, expected);
        }
    }

    #[test]
    fn every_draw_includes_the_banks_transfer_items_on_top_of_the_standard_draw() {
        let build = || {
            let db = setup(3);
            for i in 0..10 {
                add_item(&db, &format!("q{i}"), 3, false);
            }
            add_item(&db, "t1", 3, true);
            // Served before, yet still required.
            prior_attempt(&db, "prior", &[("t1", 1.0)]);
            db
        };
        for set in draws_over_seeds(build) {
            assert_eq!(
                set.len(),
                4,
                "three standard items plus the transfer item: {set:?}"
            );
            assert!(set.contains("t1"), "transfer item missing: {set:?}");
        }
    }

    /// Four unseen items at every difficulty 1–5 (ids `d<difficulty>_<n>`),
    /// plus six difficulty-3 items an earlier attempt served and scored
    /// `prior_score`.
    fn banded_bank(prior_score: f64) -> Database {
        let db = setup(3);
        for d in 1..=5u8 {
            for n in 0..4 {
                add_item(&db, &format!("d{d}_{n}"), d, false);
            }
        }
        let history: Vec<(String, f64)> = (0..6)
            .map(|n| {
                let id = format!("h{n}");
                add_item(&db, &id, 3, false);
                (id, prior_score)
            })
            .collect();
        let history: Vec<(&str, f64)> = history.iter().map(|(id, s)| (id.as_str(), *s)).collect();
        prior_attempt(&db, "prior", &history);
        db
    }

    fn difficulties(set: &HashSet<String>) -> Vec<u8> {
        set.iter().map(|id| id[1..2].parse().unwrap()).collect()
    }

    #[test]
    fn a_learner_who_answered_correctly_before_draws_from_a_harder_band() {
        for set in draws_over_seeds(|| banded_bank(1.0)) {
            let ds = difficulties(&set);
            assert_eq!(ds.len(), 3);
            assert!(ds.iter().all(|&d| d >= 4), "easy item drawn: {set:?}");
        }
    }

    #[test]
    fn a_learner_who_answered_wrongly_before_draws_from_an_easier_band() {
        for set in draws_over_seeds(|| banded_bank(0.0)) {
            let ds = difficulties(&set);
            assert_eq!(ds.len(), 3);
            assert!(ds.iter().all(|&d| d <= 2), "hard item drawn: {set:?}");
        }
    }

    /// Served order, ids and option order: everything a learner sees.
    fn served(started: &StartedAttempt) -> Vec<(String, Vec<String>)> {
        started
            .questions
            .iter()
            .map(|q| (q.id.clone(), q.options.clone()))
            .collect()
    }

    #[test]
    fn a_seed_reproduces_the_adapted_draw_exactly() {
        let build = || {
            let db = banded_bank(1.0);
            add_item(&db, "t1", 2, true);
            db
        };
        for seed in [3, 41, 977] {
            assert_eq!(
                served(&start(&build(), seed)),
                served(&start(&build(), seed))
            );
        }
        let distinct: HashSet<Vec<(String, Vec<String>)>> =
            (0..8).map(|seed| served(&start(&build(), seed))).collect();
        assert!(
            distinct.len() > 1,
            "different seeds should draw differently"
        );
    }

    #[test]
    fn a_resumed_attempt_keeps_its_original_draw() {
        let db = setup(3);
        for i in 0..10 {
            add_item(&db, &format!("q{i}"), 3, false);
        }
        let first = start(&db, 5);
        // The open attempt's items now count as served; a fresh draw would
        // avoid them. The retry must return the same attempt instead.
        let retry = start(&db, 6);
        assert_eq!(retry.attempt_id, first.attempt_id);
        assert_eq!(served(&retry), served(&first));
    }
}
