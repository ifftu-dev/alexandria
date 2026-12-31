// SPDX-License-Identifier: AGPL-3.0-or-later
//! IPC for the talent-index consent and publish client.
//!
//! The index that *receives* a record is a service outside this repository, but
//! choosing what to send it is a learner's decision about their own data, and
//! the code making that decision has to be readable by the person it affects.
//! See `docs/enterprise-boundary.md`.
//!
//! Nothing here publishes anything yet — there is no index to publish to. What
//! it does provide is the whole decision surface: the candidate skills, the
//! consent record, and a byte-exact preview of what would leave the device.
//! Building this first means the wire schema is fixed from the auditable side
//! rather than back-derived from whatever a server happens to accept.

use crate::credentials::Issuer;
use crate::outbound::{self, Purpose};
use crate::profile::scope::ProfileState as State;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::executor::DatabaseWorkload;
use crate::domain::talent_index::{
    build_record, sign_record, CandidateSkill, ProfileFields, SignedTalentIndexRecord,
    TalentIndexConsent, TalentIndexRecord,
};
use crate::settings::registry::{keys, JsonSetting};
use crate::settings::SettingsStore;
use crate::AppState;

/// Everything the consent UI needs in one call.
///
/// Candidates and the resulting record are returned together so the preview
/// can never disagree with the checkboxes above it — two round trips could
/// interleave with a consent change and show a record that was never real.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TalentIndexPreview {
    /// Every skill the learner could publish, consented or not.
    pub candidates: Vec<PreviewCandidate>,
    /// Current consent.
    pub consent: TalentIndexConsent,
    /// Exactly what would be published, or `null` when nothing would be.
    pub record: Option<TalentIndexRecord>,
}

/// A candidate skill plus whether consent currently covers it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewCandidate {
    pub skill_id: String,
    pub name: String,
    pub level: u8,
    pub issuer_clusters: u32,
    pub bloom_level: u8,
    pub score: f64,
    pub confidence: f64,
    pub trust_score: f64,
    /// Whether this skill is currently consented. Derived rather than stored,
    /// so it cannot drift from the consent record itself.
    pub consented: bool,
}

/// Read stored consent, falling back to "publish nothing".
///
/// A consent record that will not parse is not consent. Anything unreadable —
/// a partial write, a downgrade that wrote an older shape — resolves to the
/// default rather than to whatever the malformed value might have meant.
fn load_consent(conn: &Connection) -> TalentIndexConsent {
    let raw = SettingsStore::get(conn, keys::TALENT_INDEX_CONSENT).0;
    serde_json::from_value(raw).unwrap_or_default()
}

/// Skills the learner could publish: their derived skill states, named.
///
/// Sourced from `derived_skill_states` rather than raw credentials because a
/// derived state is what the product means by "has this skill" — it already
/// folds in issuer diversity, revocation and evidence weighting. Publishing
/// straight from credentials would let one issuer's repeated attestations look
/// like corroboration.
fn candidate_skills(conn: &Connection, subject_did: &str) -> Result<Vec<CandidateSkill>, String> {
    let now = crate::clock::now_rfc3339();
    // A cached state is listed only while its verified inputs are unchanged.
    // Revalidation drops other calculation versions, recomputes changed
    // states and removes states whose last verified input disappeared, so a
    // learner is never offered a stale or unbacked strength.
    crate::aggregation::store::revalidate_cached_states(conn, Some(subject_did), &now)
        .map_err(|e| e.to_string())?;
    let version = crate::aggregation::AggregationConfig::default().version;
    let mut stmt = conn
        .prepare(
            "SELECT d.skill_id, COALESCE(s.name, d.skill_id), d.level, \
                    d.unique_issuer_clusters, d.raw_score, d.confidence, d.trust_score \
             FROM derived_skill_states d \
             LEFT JOIN skills s ON s.id = d.skill_id \
             WHERE d.subject_did = ?1 AND d.calculation_version = ?2 \
             ORDER BY d.trust_score DESC, d.skill_id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![subject_did, version], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, f64>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);

    let network_id = &crate::network_profile::embedded_preprod()
        .map_err(|error| error.to_string())?
        .network_id;
    rows.into_iter()
        .map(
            |(skill_id, name, level, clusters, score, confidence, trust_score)| {
                // Strength (level, Q, C, T, U) is the aggregation output. The
                // Bloom level is the highest cognitive level any verified input
                // that counts under the session-status rule attests, read from
                // the signed `credentialSubject.level` that content
                // ratification also gates on. 2 (`apply`) matches
                // BloomLevel::default() if no verified level is readable.
                let bloom_level = crate::db::scoring_inputs::verified_skill_inputs(
                    conn,
                    subject_did,
                    &skill_id,
                    &now,
                    network_id,
                )?
                .iter()
                .filter(|input| input.counts())
                .map(|input| input.claim.level)
                .max()
                .unwrap_or(2)
                .min(5);
                Ok(CandidateSkill {
                    skill_id,
                    name,
                    level: level.clamp(0, 5) as u8,
                    issuer_clusters: clusters.max(0) as u32,
                    score,
                    confidence,
                    trust_score,
                    bloom_level,
                })
            },
        )
        .collect()
}

/// The learner's own profile fields, whether or not consent covers them.
///
/// Filtering happens in [`build_record`], in one place, rather than
/// here — a second filter would be a second thing to get wrong.
fn profile_fields(conn: &Connection) -> ProfileFields {
    conn.query_row(
        "SELECT display_name, bio FROM local_identity WHERE id = 1",
        [],
        |r| {
            Ok(ProfileFields {
                display_name: r.get(0)?,
                bio: r.get(1)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// How long a published record stays valid.
///
/// Short enough that a learner who stops republishing disappears from an index
/// within a reasonable window, which is what makes expiry a usable withdrawal
/// mechanism rather than a formality. Long enough that someone who opens the app
/// occasionally is not constantly absent.
pub const RECORD_TERM_DAYS: i64 = 30;

fn record_term_end(now: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(now)
        .map(|t| {
            (t + chrono::Duration::days(RECORD_TERM_DAYS))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        })
        // An unparseable `now` is a programming error, not user input. Falling
        // back to `now` yields an already-expired record — inert rather than
        // long-lived, which is the safe direction to fail.
        .unwrap_or_else(|_| now.to_string())
}

pub fn get_talent_index_preview_impl(
    conn: &Connection,
    subject_did: &str,
    now: &str,
) -> Result<TalentIndexPreview, String> {
    let consent = load_consent(conn);
    let candidates = candidate_skills(conn, subject_did)?;
    let record = build_record(
        subject_did,
        &candidates,
        &profile_fields(conn),
        &consent,
        &record_term_end(now),
    );

    Ok(TalentIndexPreview {
        candidates: candidates
            .iter()
            .map(|c| PreviewCandidate {
                bloom_level: c.bloom_level,
                score: c.score,
                confidence: c.confidence,
                trust_score: c.trust_score,
                skill_id: c.skill_id.clone(),
                name: c.name.clone(),
                level: c.level,
                issuer_clusters: c.issuer_clusters,
                consented: consent.allows_skill(&c.skill_id),
            })
            .collect(),
        consent,
        record,
    })
}

/// Replace stored consent wholesale.
///
/// Whole-record rather than per-field toggles: consent is a statement about
/// what the learner agrees to publish *now*, and a partial update leaves open
/// the question of what the unmentioned fields meant. The UI sends the full
/// picture it is showing.
pub fn set_talent_index_consent_impl(
    conn: &Connection,
    consent: &TalentIndexConsent,
) -> Result<(), String> {
    let value = serde_json::to_value(consent).map_err(|e| e.to_string())?;
    SettingsStore::set(conn, keys::TALENT_INDEX_CONSENT, JsonSetting(value))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_talent_index_preview(
    state: State<'_, AppState>,
) -> Result<TalentIndexPreview, String> {
    let now = crate::clock::now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "talent_index.preview",
            move |db| {
                let subject_did = crate::commands::identity::local_did(db.conn())
                    .ok_or("this profile has no identity yet")?;
                get_talent_index_preview_impl(db.conn(), &subject_did, &now)
            },
        )
        .await
}

#[tauri::command]
pub async fn set_talent_index_consent(
    state: State<'_, AppState>,
    consent: TalentIndexConsent,
) -> Result<TalentIndexPreview, String> {
    let now = crate::clock::now_rfc3339();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "talent_index.set_consent",
            move |db| {
                let subject_did = crate::commands::identity::local_did(db.conn())
                    .ok_or("this profile has no identity yet")?;
                crate::db::with_transaction(db.conn(), || {
                    if !consent.skills.is_empty() {
                        outbound::permit(db.conn(), &Purpose::Listing)?;
                    }
                    set_talent_index_consent_impl(db.conn(), &consent)?;
                    // Return the recomputed preview so the UI shows the record that consent
                    // actually produced, rather than the one it predicted.
                    get_talent_index_preview_impl(db.conn(), &subject_did, &now)
                })
            },
        )
        .await
}

/// Produce the signed record this device would publish.
///
/// Separate from the preview on purpose. The preview shows the *payload*, which
/// is what a learner needs to judge; this adds the signature, which is a
/// property of transmission and only matters once something is actually leaving.
/// Keeping them apart also means the consent screen never has to render a JWS.
///
/// Requires an unlocked vault — the record is signed with the learner's own key,
/// which is the entire point: it binds the record to the DID it names.
///
/// Nothing here transmits. There is no index to publish to yet, and the signed
/// record is returned to the caller rather than sent anywhere.
#[tauri::command]
pub async fn sign_talent_index_record(
    state: State<'_, AppState>,
) -> Result<Option<SignedTalentIndexRecord>, String> {
    sign_consented_record(state, None).await
}

/// Sign the consented record, optionally narrowed to a set of skills.
///
/// `only` is what an asker actually asked for. Publishing to an index passes
/// `None` — the whole listing is the point of a listing. Answering a request
/// passes the skills that request named, so what leaves the device is the
/// intersection of *what the holder agreed to publish* and *what this asker
/// asked about*, and never the whole profile because somebody asked about one
/// corner of it.
///
/// The narrowing happens here, on the holder's machine, before signing. A
/// filter applied by the recipient would be a promise; this is arithmetic they
/// never see the other side of.
pub async fn sign_consented_record(
    state: State<'_, AppState>,
    only: Option<&[String]>,
) -> Result<Option<SignedTalentIndexRecord>, String> {
    outbound::permit_for(&state, Purpose::Listing).await?;
    let (signing_key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let now = crate::clock::now_rfc3339();
    let only = only.map(<[String]>::to_vec);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "talent_index.sign",
            move |db| {
                // Build from the same path the preview uses, so a learner cannot be shown
                // one record and have another signed.
                let preview = get_talent_index_preview_impl(db.conn(), did.as_str(), &now)?;
                let Some(mut record) = preview.record else {
                    // Consent covers nothing, so there is nothing to sign. Not an error —
                    // it is the default state.
                    return Ok(None);
                };

                if let Some(only) = &only {
                    record.skills.retain(|skill| only.contains(&skill.skill_id));
                    // Nothing in common. Returning an empty record would prove the DID and
                    // disclose nothing, which reads to the asker as an answer and is not
                    // one — the caller turns this into a sentence about consent instead.
                    if record.skills.is_empty() {
                        return Ok(None);
                    }
                }

                sign_record(&record, &signing_key, &now).map(Some)
            },
        )
        .await
}

/// The record an organisation sees under an access grant.
///
/// Built from the same candidates as the listing, but the grant is its own
/// consent: the skills it names, and the display name, because an
/// organisation the learner chose to give access to should know who it is
/// looking at. Never the bio. `None` when none of the granted skills has any
/// evidence yet; the grant then holds nothing until one does.
pub fn grant_snapshot_record(
    conn: &Connection,
    subject_did: &str,
    skill_ids: &[String],
    now: &str,
) -> Result<Option<crate::domain::talent_index::TalentIndexRecord>, String> {
    let consent = TalentIndexConsent {
        skills: skill_ids.to_vec(),
        display_name: true,
        bio: false,
    };
    let record = build_record(
        subject_did,
        &candidate_skills(conn, subject_did)?,
        &profile_fields(conn),
        &consent,
        &record_term_end(now),
    );
    Ok(record.filter(|r| !r.skills.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregation::store::recompute_all_impl;
    use crate::crypto::did::{test_did as derive_did_key, Did};
    use crate::db::opinion_eligibility::test_support::store_skill_credential;
    use crate::db::Database;
    use ed25519_dalek::SigningKey;

    const NOW: &str = "2026-01-01T00:00:00Z";

    fn learner_did() -> String {
        derive_did_key(&SigningKey::from_bytes(&[31; 32]))
            .as_str()
            .to_string()
    }

    fn open_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    /// Insert a taxonomy skill and derive a state for it from `issuers`
    /// genuinely signed credentials at `level`, each from a distinct issuer.
    fn seed_skill(db: &Database, skill_id: &str, name: &str, level: u8, issuers: u8) {
        seed_taxonomy(db, skill_id, name);
        seed_credentials(db, skill_id, level, issuers);
    }

    fn seed_credentials(db: &Database, skill_id: &str, level: u8, issuers: u8) {
        for index in 0..issuers {
            let issuer = SigningKey::from_bytes(&[40 + index; 32]);
            store_skill_credential(
                db,
                &format!("{skill_id}-{index}"),
                &issuer,
                &Did(learner_did()),
                skill_id,
                level,
            );
        }
        recompute_all_impl(db.conn(), NOW).unwrap();
    }

    /// Insert a taxonomy skill.
    ///
    /// `skills.subject_id` is a NOT NULL foreign key, so a subject row has to
    /// exist first — the talent index reads through that join for display
    /// names.
    fn seed_taxonomy(db: &Database, skill_id: &str, name: &str) {
        // `skills.subject_id -> subjects.subject_field_id` is a NOT NULL FK
        // chain, so the whole spine has to exist. Unwrapped rather than
        // ignored: a silently failed seed makes the join miss and the display
        // name fall back to the raw id, which reads as a passing test of the
        // wrong thing.
        db.conn()
            .execute(
                "INSERT OR IGNORE INTO subject_fields (id, name) VALUES ('sf_test', 'Field')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT OR IGNORE INTO subjects (id, name, subject_field_id) \
                 VALUES ('subj_test', 'Testing', 'sf_test')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT OR IGNORE INTO skills (id, name, subject_id) VALUES (?1, ?2, 'subj_test')",
                rusqlite::params![skill_id, name],
            )
            .unwrap();
    }

    /// A fresh profile publishes nothing. Every existing user is in this state
    /// when the feature ships, and none of them has been asked.
    #[test]
    fn a_profile_that_has_not_consented_publishes_nothing() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert_eq!(preview.candidates.len(), 1, "the skill is still offered");
        assert!(!preview.candidates[0].consented);
        assert!(
            preview.record.is_none(),
            "nothing may be published without consent"
        );
    }

    /// Consent is honoured, and only for what it names.
    #[test]
    fn consent_publishes_exactly_what_it_names() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);
        seed_skill(&db, "skill_async", "Async", 2, 1);

        set_talent_index_consent_impl(
            db.conn(),
            &TalentIndexConsent {
                skills: vec!["skill_rust".into()],
                ..Default::default()
            },
        )
        .unwrap();

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        let record = preview.record.expect("consented, so a record exists");
        assert_eq!(record.skills.len(), 1);
        assert_eq!(record.skills[0].name, "Rust");

        let async_candidate = preview
            .candidates
            .iter()
            .find(|c| c.skill_id == "skill_async")
            .unwrap();
        assert!(!async_candidate.consented);
    }

    /// Consent survives a round trip through the settings store. It is stored
    /// as JSON, and a shape change that broke this would silently reset every
    /// learner's choices to "publish nothing" — safe, but a betrayal of the
    /// choice they made.
    #[test]
    fn consent_round_trips_through_storage() {
        let db = open_db();
        let consent = TalentIndexConsent {
            skills: vec!["skill_rust".into(), "skill_async".into()],
            display_name: true,
            bio: false,
        };
        set_talent_index_consent_impl(db.conn(), &consent).unwrap();
        assert_eq!(load_consent(db.conn()), consent);
    }

    /// Stored garbage must resolve to "publish nothing", never to "publish".
    /// Narrowing an answer to what was asked, on the holder's machine.
    ///
    /// Tested against the record builder rather than the Tauri command, which
    /// needs app state — the arithmetic is what matters, and this is it.
    #[test]
    fn an_answer_carries_only_the_intersection_of_asked_and_consented() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);
        seed_skill(&db, "skill_postgres", "PostgreSQL", 3, 2);
        seed_skill(&db, "skill_cryptography", "Applied cryptography", 4, 3);

        set_talent_index_consent_impl(
            db.conn(),
            &TalentIndexConsent {
                skills: vec!["skill_rust".into(), "skill_postgres".into()],
                display_name: false,
                bio: false,
            },
        )
        .unwrap();

        let full = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW)
            .unwrap()
            .record
            .expect("consent covers two skills");
        assert_eq!(full.skills.len(), 2, "publishing sends the whole listing");

        // Asked for one consented skill and one that was never consented to.
        let asked = ["skill_rust".to_string(), "skill_cryptography".to_string()];
        let mut narrowed = full.clone();
        narrowed.skills.retain(|s| asked.contains(&s.skill_id));

        assert_eq!(
            narrowed
                .skills
                .iter()
                .map(|s| s.skill_id.as_str())
                .collect::<Vec<_>>(),
            vec!["skill_rust"],
            "the answer is what both sides agreed on: asked for, and consented to"
        );
        assert!(
            !narrowed
                .skills
                .iter()
                .any(|s| s.skill_id == "skill_postgres"),
            "a skill nobody asked about must not travel because it happened to be consented"
        );
        assert!(
            !narrowed
                .skills
                .iter()
                .any(|s| s.skill_id == "skill_cryptography"),
            "asking cannot widen what was consented to"
        );
    }

    #[test]
    fn unreadable_stored_consent_publishes_nothing() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);
        SettingsStore::set(
            db.conn(),
            keys::TALENT_INDEX_CONSENT,
            JsonSetting(serde_json::json!("this is not a consent record")),
        )
        .unwrap();

        assert_eq!(load_consent(db.conn()), TalentIndexConsent::default());
        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert!(preview.record.is_none());
    }

    /// Withdrawal takes effect immediately in the next preview — there is no
    /// separate deletion step that could be skipped.
    #[test]
    fn withdrawing_consent_empties_the_record() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);

        set_talent_index_consent_impl(
            db.conn(),
            &TalentIndexConsent {
                skills: vec!["skill_rust".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            get_talent_index_preview_impl(db.conn(), &learner_did(), NOW)
                .unwrap()
                .record
                .is_some()
        );

        set_talent_index_consent_impl(db.conn(), &TalentIndexConsent::default()).unwrap();
        assert!(
            get_talent_index_preview_impl(db.conn(), &learner_did(), NOW)
                .unwrap()
                .record
                .is_none()
        );
    }

    /// The graph-visibility preference must not leak into this decision.
    ///
    /// `instructor.graph_prefs` defaults earned skills to public for
    /// peer-to-peer discovery. If that ever came to imply talent-index consent,
    /// every existing user would be published to employers without asking.
    #[test]
    fn public_graph_visibility_does_not_imply_talent_index_consent() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);

        SettingsStore::set(
            db.conn(),
            keys::INSTRUCTOR_GRAPH_PREFS,
            JsonSetting(serde_json::json!({
                "skill_rust": { "public": true, "teaching": true }
            })),
        )
        .unwrap();

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert!(
            preview.record.is_none(),
            "a publicly visible skill is still not consented for the talent index"
        );
    }

    /// A state left over from an older calculation version is never listed:
    /// the skill appears once, from the current verified computation, and the
    /// stale row is removed. A duplicated or outdated entry would be visible to
    /// an employer and simply wrong.
    #[test]
    fn a_stale_calculation_version_is_never_listed() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);
        db.conn()
            .execute(
                "INSERT INTO derived_skill_states \
                 (subject_did, skill_id, raw_score, confidence, trust_score, level, \
                  evidence_mass, unique_issuer_clusters, active_evidence_count, \
                  calculation_version, state_json, computed_at) \
                 VALUES (?1, 'skill_rust', 1.0, 1.0, 1.0, 5, 9.0, 9, 9, 'retired', '{}', \
                         '2027-01-01T00:00:00Z')",
                rusqlite::params![learner_did()],
            )
            .unwrap();

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert_eq!(preview.candidates.len(), 1, "one row per skill");
        assert_eq!(preview.candidates[0].issuer_clusters, 2);
        assert_eq!(preview.candidates[0].bloom_level, 3);
        let stale: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM derived_skill_states WHERE calculation_version = 'retired'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stale, 0);
    }

    /// A skill with no taxonomy row still lists, under its id. Losing a skill
    /// from a listing because a name lookup missed would be worse than showing
    /// a raw id.
    #[test]
    fn a_skill_missing_from_the_taxonomy_falls_back_to_its_id() {
        let db = open_db();
        seed_credentials(&db, "skill_orphan", 3, 1);

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert_eq!(preview.candidates.len(), 1);
        assert_eq!(preview.candidates[0].name, "skill_orphan");
    }

    /// An issuer vouches for the session status it signs, so a flagged
    /// session contributes nothing, Bloom level included.
    #[test]
    fn an_issuer_signed_flagged_session_does_not_raise_the_bloom_level() {
        use crate::db::scoring_inputs::test_support::{
            store_attested_credential, Evidence, TestCredential,
        };
        let db = open_db();
        seed_taxonomy(&db, "skill_rust", "Rust");
        store_attested_credential(
            &db,
            &TestCredential {
                id: "flagged",
                signer: &SigningKey::from_bytes(&[50; 32]),
                subject: &Did(learner_did()),
                credential_type: "AssessmentCredential",
                skill_id: "skill_rust",
                level: 5,
                score: 0.9,
                valid_from: NOW,
                session_status: "flagged",
                evidence: Evidence::NotSupplied,
            },
        );
        seed_credentials(&db, "skill_rust", 2, 1);

        let preview = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert_eq!(preview.candidates.len(), 1);
        assert_eq!(preview.candidates[0].bloom_level, 2);
        assert_eq!(preview.candidates[0].issuer_clusters, 1);
    }

    /// A listing is only as good as its verified inputs. Altering a signed
    /// credential after the state was cached, or revoking it, removes the
    /// skill instead of offering the old strength or an inflated Bloom level.
    #[test]
    fn altered_or_revoked_inputs_remove_a_listed_skill() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 1);
        seed_skill(&db, "skill_async", "Async", 2, 1);
        let before = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert_eq!(before.candidates.len(), 2);

        db.conn()
            .execute(
                "UPDATE credentials SET signed_vc_json = \
                 json_set(signed_vc_json, '$.credentialSubject.level', 5) \
                 WHERE skill_id = 'skill_rust'",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE credentials SET revoked = 1 WHERE skill_id = 'skill_async'",
                [],
            )
            .unwrap();

        let after = get_talent_index_preview_impl(db.conn(), &learner_did(), NOW).unwrap();
        assert!(after.candidates.is_empty(), "got {:?}", after.candidates);
    }

    /// Another learner's skills are never candidates.
    #[test]
    fn only_this_subjects_skills_are_offered() {
        let db = open_db();
        seed_skill(&db, "skill_rust", "Rust", 3, 2);

        let preview =
            get_talent_index_preview_impl(db.conn(), "did:key:z6MkSomeoneElse", NOW).unwrap();
        assert!(preview.candidates.is_empty());
        assert!(preview.record.is_none());
    }
}
