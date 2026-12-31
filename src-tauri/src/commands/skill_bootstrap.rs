//! Bootstrap a learner's current skill graph from uploaded documents.
//!
//! A new user uploads a resume / academic transcript / credential; the text is
//! matched on-device against the taxonomy (reusing the JD parser) and the user
//! confirms which skills to claim. Each confirmed skill becomes a *self-issued*
//! `SelfAssertion` VC carrying a provenance tier — a bare resume yields
//! `DocumentBacked`, an accredited-institution document yields
//! `AccreditedDocument` — so the aggregation confidence (Phase A) ranks
//! accredited evidence above self-made resumes. The uploaded file's content
//! hash is stored in `evidence_refs`. A learner may also pick skills by hand
//! with no document at all; those claims carry the `SelfDeclared` tier.
//!
//! These are low-confidence starting points; dynamic assessments (Phase D)
//! raise them by issuing higher-weight `AssessmentCredential`s.

use crate::credentials::Issuer;
use crate::profile::scope::ProfileState as State;
use rusqlite::Connection;
use serde::Deserialize;

use crate::commands::goal_templates::SkillSuggestion;
use crate::db::executor::DatabaseWorkload;
use crate::domain::vc::{Claim, CredentialType, ProvenanceTier, SkillClaim};
use crate::goals::jd_parser::{extract_skills, SkillEntry};
use crate::AppState;

/// What kind of document the skills were extracted from — sets the provenance
/// tier of the resulting claims. `SelfDeclared` means no document: the learner
/// picked the skills by hand.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocType {
    /// Self-authored resume/CV — a document, but self-made.
    Resume,
    /// Academic transcript from an accredited school/university.
    Transcript,
    /// Other accredited-institution credential document.
    AccreditedCredential,
    /// No document: skills the learner picked by hand.
    SelfDeclared,
}

impl DocType {
    fn provenance(self) -> ProvenanceTier {
        match self {
            DocType::SelfDeclared => ProvenanceTier::SelfDeclared,
            DocType::Resume => ProvenanceTier::DocumentBacked,
            DocType::Transcript | DocType::AccreditedCredential => {
                ProvenanceTier::AccreditedDocument
            }
        }
    }

    /// How the claim was made, recorded on each credential.
    fn assessment_method(self) -> &'static str {
        match self {
            DocType::SelfDeclared => "self_declared",
            _ => "document_bootstrap",
        }
    }
}

/// Self-asserted claims from an uploaded document start at a modest,
/// explicitly-unverified score. The provenance tier + SelfAssertion type
/// weight keep the aggregated confidence low until an assessment verifies it.
const BOOTSTRAP_SCORE: f64 = 0.5;
const BOOTSTRAP_LEVEL: u8 = 2;

fn load_skill_entries(conn: &Connection) -> Result<Vec<SkillEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, synonyms FROM skills
              WHERE id NOT IN (SELECT item_id FROM council_taxonomy WHERE hidden = 1)",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, syn) = row.map_err(|e| e.to_string())?;
        let synonyms = syn
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        out.push(SkillEntry { id, name, synonyms });
    }
    Ok(out)
}

/// Pure: match document text against the taxonomy, returning suggestions with
/// display names. Shared shape with the JD resolver's suggestions.
fn suggest_from_text(conn: &Connection, text: &str) -> Result<Vec<SkillSuggestion>, String> {
    let entries = load_skill_entries(conn)?;
    let names: std::collections::HashMap<&str, &str> = entries
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str()))
        .collect();
    Ok(extract_skills(text, &entries)
        .into_iter()
        .map(|c| SkillSuggestion {
            name: names
                .get(c.skill_id.as_str())
                .copied()
                .unwrap_or("")
                .to_string(),
            skill_id: c.skill_id,
            score: c.score,
            matched: c.matched,
        })
        .collect())
}

// ---- Tauri commands -----------------------------------------------------

/// Extract plain text from an uploaded document's bytes for skill matching.
/// PDFs are parsed on-device; other bytes must be UTF-8 text. A document over
/// [`MAX_DOCUMENT_BYTES`](crate::document_text::MAX_DOCUMENT_BYTES), or one whose parse fails or passes the time limit,
/// returns an error; a scanned PDF returns empty text. Either way the screen
/// asks the user to paste the text. Operates only on bytes the caller already
/// holds — it is not a file-read primitive.
#[tauri::command]
pub async fn bootstrap_extract_text(
    _profile: crate::profile::scope::ProfileLease,
    data: Vec<u8>,
) -> Result<String, String> {
    crate::document_text::extract_document_text(data)
        .await
        .map_err(|e| e.to_string())
}

/// Extract candidate skills from document text (the frontend supplies the text
/// — pasted, or read from a `.txt`/`.md` file). Suggestions only; nothing is
/// claimed until `bootstrap_confirm`.
#[tauri::command]
pub async fn bootstrap_extract(
    state: State<'_, AppState>,
    text: String,
) -> Result<Vec<SkillSuggestion>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "skill_bootstrap.extract",
            move |db| suggest_from_text(db.conn(), &text),
        )
        .await
}

/// Issue self-asserted skill VCs for the confirmed skills, tagged with the
/// document's provenance tier and the uploaded file's content hash, then
/// recompute derived skill states. Returns the number of skills claimed.
#[tauri::command]
pub async fn bootstrap_confirm(
    state: State<'_, AppState>,
    skill_ids: Vec<String>,
    doc_type: DocType,
    content_hash: Option<String>,
) -> Result<u32, String> {
    if skill_ids.is_empty() {
        return Ok(0);
    }
    let issuer = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let issuer_did = issuer.did().clone();
    let now = crate::clock::now_rfc3339();
    let provenance = doc_type.provenance();
    let assessment_method = doc_type.assessment_method();
    // A hand-picked claim has no document to point at.
    let evidence_refs: Vec<String> = match doc_type {
        DocType::SelfDeclared => Vec::new(),
        _ => content_hash.into_iter().collect(),
    };

    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "skill_bootstrap.confirm",
            move |db| {
                let conn = db.conn();
                let mut claimed = 0u32;
                for skill_id in skill_ids {
                    let claim = SkillClaim {
                        skill_id,
                        level: BOOTSTRAP_LEVEL,
                        score: BOOTSTRAP_SCORE,
                        evidence_refs: evidence_refs.clone(),
                        rubric_version: None,
                        assessment_method: Some(assessment_method.into()),
                        provenance: Some(provenance),
                    };
                    let req = crate::credentials::IssueCredentialRequest {
                        credential_type: CredentialType::SelfAssertion,
                        subject: issuer_did.clone(), // self-issued
                        claim: Claim::Skill(claim),
                        evidence_refs: evidence_refs.clone(),
                        expiration_date: None,
                        supersedes: None,
                        integrity_session_id: None,
                        integrity_policy: None,
                    };
                    match crate::credentials::issue(conn, &issuer, &req, &now) {
                        Ok(_) => claimed += 1,
                        Err(error) => log::warn!("bootstrap: skipping skill claim: {error}"),
                    }
                }

                // Refresh derived confidence so the new (low-tier) skills appear.
                let _ = crate::aggregation::store::recompute_all_impl(conn, &now);
                Ok(claimed)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE skills (id TEXT PRIMARY KEY, name TEXT, synonyms TEXT);
             INSERT INTO skills VALUES ('skill_js','JavaScript','js,node.js');
             INSERT INTO skills VALUES ('skill_sql','SQL','postgres');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn doc_type_maps_to_provenance_tier() {
        assert_eq!(DocType::Resume.provenance(), ProvenanceTier::DocumentBacked);
        assert_eq!(
            DocType::Transcript.provenance(),
            ProvenanceTier::AccreditedDocument
        );
        assert!(DocType::Transcript.provenance() > DocType::Resume.provenance());
        assert_eq!(
            DocType::SelfDeclared.provenance(),
            ProvenanceTier::SelfDeclared
        );
        assert!(DocType::Resume.provenance() > DocType::SelfDeclared.provenance());
        assert_eq!(DocType::SelfDeclared.assessment_method(), "self_declared");
        assert_eq!(DocType::Resume.assessment_method(), "document_bootstrap");
    }

    #[test]
    fn suggests_skills_from_document_text() {
        let conn = setup();
        let s = suggest_from_text(&conn, "Built services in JavaScript and Postgres.").unwrap();
        let ids: Vec<_> = s.iter().map(|x| x.skill_id.as_str()).collect();
        assert!(ids.contains(&"skill_js") && ids.contains(&"skill_sql"));
        assert!(s.iter().any(|x| x.name == "JavaScript"));
    }
}
