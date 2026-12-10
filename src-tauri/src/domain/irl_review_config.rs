//! Shared configuration schema, capability summary, and preview verification
//! types for the bundled IRL Review plugin.

use serde::{Deserialize, Serialize};

use crate::domain::course_document::ASSESSMENT_PASS_SCORE;

/// Canonical manifest id of the bundled IRL Review plugin.
pub const IRL_REVIEW_PLUGIN_ID: &str =
    "did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#irl-review";

pub const IRL_REVIEW_CONFIG_FORMAT_VERSION: u32 = 1;
pub const DEFAULT_IRL_MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_IRL_FILE_BYTES: u64 = 20 * 1024 * 1024;
pub const DEFAULT_IRL_MAX_FILES: u32 = 5;
pub const MAX_IRL_FILES: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IrlCompletionRule {
    Submission,
    #[default]
    ReleasedPassing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrlRubricLevel {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// Fraction in 0.0..=1.0 (e.g. 0.0, 0.5, 0.8, 1.0)
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrlRubricCriterion {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Positive weight; normalized across criteria.
    pub weight: f64,
    pub levels: Vec<IrlRubricLevel>,
}

fn default_format_version() -> u32 {
    IRL_REVIEW_CONFIG_FORMAT_VERSION
}

fn default_accept() -> String {
    "*/*".to_string()
}

fn default_max_file_bytes() -> u64 {
    DEFAULT_IRL_MAX_FILE_BYTES
}

fn default_max_files() -> u32 {
    DEFAULT_IRL_MAX_FILES
}

fn default_pass_score() -> f64 {
    ASSESSMENT_PASS_SCORE
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrlReviewConfig {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    #[serde(default)]
    pub prompt: String,
    /// Comma-separated MIME/extensions (e.g. "image/*,application/pdf,.png")
    #[serde(default = "default_accept")]
    pub accept: String,
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: u64,
    #[serde(default = "default_max_files")]
    pub max_files: u32,
    #[serde(default)]
    pub rubric: Vec<IrlRubricCriterion>,
    #[serde(default)]
    pub completion_rule: IrlCompletionRule,
    /// Score threshold (0.0..=1.0) for `released_passing`; defaults to 0.6 (`ASSESSMENT_PASS_SCORE`).
    #[serde(default = "default_pass_score")]
    pub pass_score: f64,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub cutoff_at: Option<String>,
    #[serde(default)]
    pub max_attempts: Option<u32>,
    #[serde(default)]
    pub default_skills: Vec<String>,
}

impl IrlReviewConfig {
    pub fn parse_json(raw: &str) -> Result<Self, String> {
        serde_json::from_str::<Self>(raw)
            .map_err(|e| format!("invalid IRL Review configuration JSON: {e}"))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format_version != IRL_REVIEW_CONFIG_FORMAT_VERSION {
            return Err(format!(
                "unsupported IRL Review config format_version: {}",
                self.format_version
            ));
        }
        if self.prompt.trim().is_empty() {
            return Err("IRL Review prompt cannot be empty".into());
        }
        if self.max_file_bytes == 0 || self.max_file_bytes > MAX_IRL_FILE_BYTES {
            return Err(format!(
                "max_file_bytes must be between 1 and {MAX_IRL_FILE_BYTES}"
            ));
        }
        if self.max_files == 0 || self.max_files > MAX_IRL_FILES {
            return Err(format!("max_files must be between 1 and {MAX_IRL_FILES}"));
        }
        if !self.pass_score.is_finite() || !(0.0..=1.0).contains(&self.pass_score) {
            return Err("pass_score must be between 0.0 and 1.0".into());
        }
        if let Some(attempts) = self.max_attempts {
            if attempts == 0 {
                return Err("max_attempts must be at least 1 when set".into());
            }
        }
        let parsed_due = match self.due_at.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => Some(
                chrono::DateTime::parse_from_rfc3339(s)
                    .map_err(|e| format!("invalid due_at timestamp: {e}"))?,
            ),
            _ => None,
        };
        let parsed_cutoff = match self.cutoff_at.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => Some(
                chrono::DateTime::parse_from_rfc3339(s)
                    .map_err(|e| format!("invalid cutoff_at timestamp: {e}"))?,
            ),
            _ => None,
        };
        if let (Some(due), Some(cutoff)) = (parsed_due, parsed_cutoff) {
            if cutoff < due {
                return Err("cutoff_at cannot be earlier than due_at".into());
            }
        }

        let mut seen_criteria = std::collections::HashSet::new();
        for criterion in &self.rubric {
            let cid = criterion.id.trim();
            if cid.is_empty() {
                return Err("rubric criterion id cannot be empty".into());
            }
            if !seen_criteria.insert(cid) {
                return Err(format!("duplicate rubric criterion id: {cid}"));
            }
            if criterion.title.trim().is_empty() {
                return Err(format!("rubric criterion '{cid}' title cannot be empty"));
            }
            if !criterion.weight.is_finite() || criterion.weight <= 0.0 {
                return Err(format!(
                    "rubric criterion '{cid}' weight must be greater than 0"
                ));
            }
            if criterion.levels.is_empty() {
                return Err(format!(
                    "rubric criterion '{cid}' must have at least one level"
                ));
            }
            let mut seen_levels = std::collections::HashSet::new();
            for level in &criterion.levels {
                let lid = level.id.trim();
                if lid.is_empty() {
                    return Err(format!(
                        "rubric level id in criterion '{cid}' cannot be empty"
                    ));
                }
                if !seen_levels.insert(lid) {
                    return Err(format!(
                        "duplicate rubric level id '{lid}' in criterion '{cid}'"
                    ));
                }
                if level.label.trim().is_empty() {
                    return Err(format!(
                        "rubric level '{lid}' in criterion '{cid}' label cannot be empty"
                    ));
                }
                if !level.score.is_finite() || !(0.0..=1.0).contains(&level.score) {
                    return Err(format!(
                        "rubric level '{lid}' in criterion '{cid}' score must be between 0.0 and 1.0"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Canonical BLAKE3 hex hash of the assessment-significant fields.
    /// Changing any of these fields invalidates preview verification.
    pub fn config_hash(&self) -> Result<String, String> {
        // Include each typed term, including the skills the reviewer is asked
        // to rate. Object key order and formatting do not affect verification.
        let bytes = serde_json_canonicalizer::to_vec(self)
            .map_err(|e| format!("failed to canonicalize IRL Review config: {e}"))?;
        Ok(blake3::hash(&bytes).to_hex().to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginEvaluatorKind {
    Human,
    Automatic,
    Mixed,
    Practice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCapabilitySummary {
    pub plugin_id: String,
    pub expected_evidence: String,
    pub evaluator_kind: PluginEvaluatorKind,
    pub platforms: Vec<String>,
    pub mobile_compatibility_declared: bool,
    pub credential_eligible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewReceipt {
    pub element_id: String,
    /// BLAKE3 hex of canonicalized assessment-significant fields of `IrlReviewConfig`.
    pub config_hash: String,
    pub learner_previewed_at: Option<String>,
    pub reviewer_previewed_at: Option<String>,
    pub verified: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> IrlReviewConfig {
        IrlReviewConfig {
            format_version: 1,
            prompt: "Upload a photo of your circuit diagram and explain the current flow.".into(),
            accept: "image/*,application/pdf".into(),
            max_file_bytes: 10 * 1024 * 1024,
            max_files: 3,
            rubric: vec![IrlRubricCriterion {
                id: "clarity".into(),
                title: "Diagram clarity".into(),
                description: "Components and polarities are labelled legibly.".into(),
                weight: 1.0,
                levels: vec![
                    IrlRubricLevel {
                        id: "meets".into(),
                        label: "Meets expectations".into(),
                        description: "All components labelled accurately.".into(),
                        score: 1.0,
                    },
                    IrlRubricLevel {
                        id: "needs-work".into(),
                        label: "Needs revision".into(),
                        description: "Key labels missing or unclear.".into(),
                        score: 0.4,
                    },
                ],
            }],
            completion_rule: IrlCompletionRule::ReleasedPassing,
            pass_score: 0.7,
            due_at: Some("2026-12-20T17:00:00Z".into()),
            cutoff_at: Some("2026-12-22T17:00:00Z".into()),
            max_attempts: Some(2),
            default_skills: vec!["circuits".into()],
        }
    }

    #[test]
    fn valid_config_roundtrips_and_validates() {
        let cfg = sample_config();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed = IrlReviewConfig::parse_json(&json).unwrap();
        assert_eq!(parsed, cfg);
        parsed.validate().unwrap();
    }

    #[test]
    fn config_hash_is_stable_and_sensitive_to_assessment_fields() {
        let base = sample_config();
        let base_hash = base.config_hash().unwrap();
        assert_eq!(base_hash.len(), 64);

        // Changing the default skills changes what the reviewer is asked to rate.
        let mut with_skills = base.clone();
        with_skills.default_skills.push("electronics".into());
        assert_ne!(with_skills.config_hash().unwrap(), base_hash);
        let pretty = serde_json::to_string_pretty(&base).unwrap();
        assert_eq!(
            IrlReviewConfig::parse_json(&pretty)
                .unwrap()
                .config_hash()
                .unwrap(),
            base_hash
        );

        // Each assessment-significant field changes the hash.
        let mut changed_prompt = base.clone();
        changed_prompt.prompt.push_str(" Include resistor values.");
        assert_ne!(changed_prompt.config_hash().unwrap(), base_hash);

        let mut changed_accept = base.clone();
        changed_accept.accept = "image/png".into();
        assert_ne!(changed_accept.config_hash().unwrap(), base_hash);

        let mut changed_rubric = base.clone();
        changed_rubric.rubric[0].levels[0].description = "Updated description".into();
        assert_ne!(changed_rubric.config_hash().unwrap(), base_hash);

        let mut changed_rule = base.clone();
        changed_rule.completion_rule = IrlCompletionRule::Submission;
        assert_ne!(changed_rule.config_hash().unwrap(), base_hash);

        let mut changed_due = base.clone();
        changed_due.due_at = Some("2026-12-21T17:00:00Z".into());
        assert_ne!(changed_due.config_hash().unwrap(), base_hash);

        let mut changed_cutoff = base.clone();
        changed_cutoff.cutoff_at = None;
        assert_ne!(changed_cutoff.config_hash().unwrap(), base_hash);

        let mut changed_attempts = base.clone();
        changed_attempts.max_attempts = Some(3);
        assert_ne!(changed_attempts.config_hash().unwrap(), base_hash);
    }

    #[test]
    fn validation_rejects_invalid_prompt_rubric_and_dates() {
        let mut empty_prompt = sample_config();
        empty_prompt.prompt = "   ".into();
        assert!(empty_prompt.validate().is_err());

        let mut bad_cutoff = sample_config();
        bad_cutoff.cutoff_at = Some("2026-12-19T17:00:00Z".into());
        assert!(bad_cutoff.validate().is_err());

        let mut zero_attempts = sample_config();
        zero_attempts.max_attempts = Some(0);
        assert!(zero_attempts.validate().is_err());

        let mut bad_level_score = sample_config();
        bad_level_score.rubric[0].levels[0].score = 1.5;
        assert!(bad_level_score.validate().is_err());

        let mut zero_weight = sample_config();
        zero_weight.rubric[0].weight = 0.0;
        assert!(zero_weight.validate().is_err());
    }
}
