//! Derived skill state aggregation per Alexandria protocol §14.
//!
//! Not to be confused with `evidence::aggregator` — the old
//! `skill_proofs`-based aggregator is retired in PR 6; this new
//! module implements the weighted-mean + saturating-confidence model
//! and emits `DerivedSkillState` objects.

pub mod antigaming;
pub mod config;
pub mod independence;
pub mod level;
pub mod store;
pub mod weights;

use alexandria_verify::attestation::AttestationOutcome;
use serde::{Deserialize, Serialize};

use crate::crypto::did::Did;

pub use config::AggregationConfig;

/// Explainable derived-state output (§16). Every field answers a
/// specific question the consumer might ask: how strong, how sure,
/// how much evidence, how diverse, what sources.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DerivedSkillState {
    pub subject: Did,
    pub skill_id: String,
    /// Q: weighted mean of evidence scores ∈ [0,1] (§14.10).
    pub raw_score: f64,
    /// C: confidence ∈ [0,1] saturating in evidence mass + issuer diversity (§14.12).
    pub confidence: f64,
    /// T = Q · C (§14.13).
    pub trust_score: f64,
    /// Discrete level 1–5 (§14.14).
    pub level: u8,
    /// M: total weighted evidence mass (§14.11).
    pub evidence_mass: f64,
    /// U: number of independent issuer clusters (§14.12).
    pub unique_issuer_clusters: u32,
    pub active_evidence_count: u32,
    pub calculation_version: String,
    pub sources: Vec<String>,
    pub computed_at: String,
}

/// A single piece of evidence fed into aggregation. Built from an
/// accepted VC (not a raw `evidence_records` row) so only valid,
/// unrevoked, unexpired credentials contribute.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregationInput {
    pub credential_id: String,
    pub issuer: Did,
    pub credential_type: crate::domain::vc::CredentialType,
    pub raw_score: f64,
    pub issuance_time: String,
    pub expiration_time: Option<String>,
    pub rubric_completeness: f64,
    pub proctoring_reliability: f64,
    pub evidence_traceability: f64,
    /// The subject signed this claim about themselves. It takes the
    /// self-claim weight whatever `credential_type` declares (see
    /// [`weights::provenance_weight`]) and never counts as an independent
    /// issuer cluster.
    pub self_issued: bool,
    /// What the credential's device attestation evidence proved when it was
    /// verified for scoring. Verified credential-bound evidence raises a
    /// self-issued credential to the attested weight.
    #[serde(default)]
    pub attestation: AttestationOutcome,
    /// The session status the credential's integrity assertion states, if
    /// it carries one. Carried for explanation only: the session-status rule
    /// is applied once, before inputs are built (`store::load_evidence_for`),
    /// so every input that reaches [`aggregate_skill_state`] counts.
    #[serde(default)]
    pub session_status: Option<String>,
    /// Issuer-level inflation penalty `p_I ∈ (0, 1]` (§14.15.3), computed
    /// from the local credential population by `store::load_evidence_for`
    /// (`1.0` when unpenalized or for pure unit callers).
    #[serde(default = "default_inflation_penalty")]
    pub inflation_penalty: f64,
}

fn default_inflation_penalty() -> f64 {
    1.0
}

/// Run the aggregation pipeline (§22.2) and return an explainable
/// `DerivedSkillState`.
pub fn aggregate_skill_state(
    subject: &Did,
    skill_id: &str,
    evidence: &[AggregationInput],
    verification_time: &str,
    config: &AggregationConfig,
) -> DerivedSkillState {
    use weights::{
        freshness_weight, independence_weight, issuer_weight, provenance_weight, quality_weight,
    };

    let computed_at = verification_time.to_string();

    if evidence.is_empty() {
        return DerivedSkillState {
            subject: subject.clone(),
            skill_id: skill_id.to_string(),
            raw_score: 0.0,
            confidence: 0.0,
            trust_score: 0.0,
            level: level::map_level(0.0),
            evidence_mass: 0.0,
            unique_issuer_clusters: 0,
            active_evidence_count: 0,
            calculation_version: config.version.clone(),
            sources: vec![],
            computed_at,
        };
    }

    // Per-item weights (§14.3, §14.15.3) and cluster influence cap (§14.15.1).
    let mut item_weights: Vec<f64> = Vec::with_capacity(evidence.len());
    let mut cluster_totals: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    let mut sources = Vec::with_capacity(evidence.len());

    for e in evidence {
        let penalty = if e.inflation_penalty.is_finite() {
            e.inflation_penalty.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let w_issuer = issuer_weight(&e.issuer, config) * penalty;
        let w_type = provenance_weight(e, config);
        let w_fresh = freshness_weight(e, skill_id, verification_time, config);
        let w_quality = quality_weight(e, config);
        let w_ind = independence_weight(e, evidence, config);
        let w = w_issuer * w_type * w_fresh * w_quality * w_ind;
        item_weights.push(w);
        *cluster_totals.entry(e.issuer.as_str()).or_insert(0.0) += w;
        sources.push(e.credential_id.clone());
    }

    let mut weights_sum = 0.0_f64;
    let mut weighted_score_sum = 0.0_f64;
    for (e, raw_w) in evidence.iter().zip(item_weights) {
        let cluster_sum = cluster_totals
            .get(e.issuer.as_str())
            .copied()
            .unwrap_or(0.0);
        let capped = antigaming::apply_cluster_cap(cluster_sum, config);
        let scale = if cluster_sum > capped && cluster_sum > 0.0 {
            capped / cluster_sum
        } else {
            1.0
        };
        let w = raw_w * scale;
        weighted_score_sum += w * e.raw_score.clamp(0.0, 1.0);
        weights_sum += w;
    }

    // Q: weighted mean (§14.10). If Σw = 0 no active score exists.
    let raw_score = if weights_sum > 0.0 {
        weighted_score_sum / weights_sum
    } else {
        0.0
    };
    let evidence_mass = weights_sum;

    // U: distinct independent issuer DIDs. A subject's claims about
    // themselves still carry their weighted score but never count as
    // corroboration from another issuer.
    let unique_issuer_clusters = {
        let mut set = std::collections::HashSet::new();
        for e in evidence.iter().filter(|e| !e.self_issued) {
            set.insert(e.issuer.as_str().to_string());
        }
        set.len() as u32
    };

    // C = (1 - e^-β·M)(1 - e^-γ·U) (§14.12).
    let confidence = (1.0 - (-config.beta * evidence_mass).exp())
        * (1.0 - (-config.gamma * unique_issuer_clusters as f64).exp());

    let trust_score = raw_score * confidence;
    let lvl = level::map_level(raw_score);

    DerivedSkillState {
        subject: subject.clone(),
        skill_id: skill_id.to_string(),
        raw_score,
        confidence,
        trust_score,
        level: lvl,
        evidence_mass,
        unique_issuer_clusters,
        active_evidence_count: evidence.len() as u32,
        calculation_version: config.version.clone(),
        sources,
        computed_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::vc::{CredentialType, ProvenanceTier};

    const TEST_NOW: &str = "2026-04-13T00:00:00Z";

    fn ev(credential_id: &str, issuer: &str, t: CredentialType, q: f64) -> AggregationInput {
        AggregationInput {
            credential_id: credential_id.into(),
            issuer: Did(format!("did:key:z{issuer}")),
            credential_type: t,
            raw_score: q,
            issuance_time: TEST_NOW.into(),
            expiration_time: None,
            rubric_completeness: 0.9,
            proctoring_reliability: 0.8,
            evidence_traceability: 0.9,
            self_issued: false,
            attestation: Default::default(),
            session_status: None,
            inflation_penalty: 1.0,
        }
    }

    #[test]
    fn empty_evidence_produces_no_score_state() {
        // Spec §14.10: if Σw = 0 then no active score exists. The
        // explainable output still needs to be well-formed — zero
        // mass, zero confidence, level 1 (floor).
        let cfg = AggregationConfig::default();
        let state = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[],
            TEST_NOW,
            &cfg,
        );
        assert_eq!(state.active_evidence_count, 0);
        assert!((state.evidence_mass).abs() < 1e-9);
        assert!((state.confidence).abs() < 1e-9);
        assert!((state.trust_score).abs() < 1e-9);
    }

    #[test]
    fn higher_provenance_tier_yields_higher_confidence_for_same_score() {
        // Two skills, identical raw score + credential type, differing only
        // in provenance quality: the accredited-document tier must produce a
        // strictly higher trust_score than the self-declared tier. This is
        // the "accredited transcript outranks bare resume" guarantee.
        let cfg = AggregationConfig::default();
        let with_triple = |q: (f64, f64, f64)| AggregationInput {
            credential_id: "c1".into(),
            issuer: Did("did:key:zSelf".into()),
            credential_type: CredentialType::SelfAssertion,
            raw_score: 0.8,
            issuance_time: TEST_NOW.into(),
            expiration_time: None,
            rubric_completeness: q.0,
            proctoring_reliability: q.1,
            evidence_traceability: q.2,
            self_issued: false,
            attestation: Default::default(),
            session_status: None,
            inflation_penalty: 1.0,
        };
        let low = aggregate_skill_state(
            &Did("did:key:zA".into()),
            "s",
            &[with_triple(
                cfg.quality_triple(Some(ProvenanceTier::SelfDeclared)),
            )],
            TEST_NOW,
            &cfg,
        );
        let high = aggregate_skill_state(
            &Did("did:key:zA".into()),
            "s",
            &[with_triple(
                cfg.quality_triple(Some(ProvenanceTier::AccreditedDocument)),
            )],
            TEST_NOW,
            &cfg,
        );
        assert!(
            high.trust_score > low.trust_score && high.confidence > low.confidence,
            "accredited ({}, C={}) must outrank self-declared ({}, C={})",
            high.trust_score,
            high.confidence,
            low.trust_score,
            low.confidence
        );
        // A None-provenance claim reproduces full-quality (1,1,1) exactly.
        let none = aggregate_skill_state(
            &Did("did:key:zA".into()),
            "s",
            &[with_triple(cfg.quality_triple(None))],
            TEST_NOW,
            &cfg,
        );
        let full = aggregate_skill_state(
            &Did("did:key:zA".into()),
            "s",
            &[with_triple((1.0, 1.0, 1.0))],
            TEST_NOW,
            &cfg,
        );
        assert!((none.trust_score - full.trust_score).abs() < 1e-12);
    }

    #[test]
    fn trust_score_equals_raw_times_confidence() {
        // §14.13: T = Q · C, always.
        let cfg = AggregationConfig::default();
        let state = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[
                ev("e1", "Uni", CredentialType::FormalCredential, 0.8),
                ev("e2", "Bootcamp", CredentialType::AssessmentCredential, 0.7),
            ],
            TEST_NOW,
            &cfg,
        );
        let expected = state.raw_score * state.confidence;
        assert!((state.trust_score - expected).abs() < 1e-6);
    }

    #[test]
    fn output_stamps_calculation_version_and_sources() {
        // Spec §16 output MUST be explainable: the version and the
        // source credential IDs are preserved so a verifier can tell
        // which formula produced this state and from which evidence.
        let cfg = AggregationConfig::default();
        let state = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[ev("cred-a", "Uni", CredentialType::FormalCredential, 0.9)],
            TEST_NOW,
            &cfg,
        );
        assert_eq!(state.calculation_version, cfg.version);
        assert!(state.sources.iter().any(|s| s == "cred-a"));
    }

    #[test]
    fn more_diverse_issuers_raise_confidence() {
        // §14.12: confidence increases in U_{s,k} — three distinct
        // clusters should beat three endorsements from one cluster,
        // all else equal.
        let cfg = AggregationConfig::default();
        let diverse = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[
                ev("e1", "Uni", CredentialType::FormalCredential, 0.8),
                ev("e2", "Bootcamp", CredentialType::FormalCredential, 0.8),
                ev("e3", "DAO", CredentialType::FormalCredential, 0.8),
            ],
            TEST_NOW,
            &cfg,
        );
        let monolithic = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[
                ev("e1", "Uni", CredentialType::FormalCredential, 0.8),
                ev("e2", "Uni", CredentialType::FormalCredential, 0.8),
                ev("e3", "Uni", CredentialType::FormalCredential, 0.8),
            ],
            TEST_NOW,
            &cfg,
        );
        assert!(diverse.confidence > monolithic.confidence);
    }

    #[test]
    fn self_issued_claims_add_no_issuer_independence() {
        // A learner's own claims are scored, but they are not corroboration:
        // adding them must not raise the independent issuer count or turn one
        // issuer into apparent diversity.
        let cfg = AggregationConfig::default();
        let subject = Did("did:key:zAlice".into());
        let own = |id: &str| AggregationInput {
            self_issued: true,
            ..ev(id, "Alice", CredentialType::SelfAssertion, 0.9)
        };
        let alone = aggregate_skill_state(
            &subject,
            "skill_x",
            &[ev("e1", "Uni", CredentialType::FormalCredential, 0.8)],
            TEST_NOW,
            &cfg,
        );
        let padded = aggregate_skill_state(
            &subject,
            "skill_x",
            &[
                ev("e1", "Uni", CredentialType::FormalCredential, 0.8),
                own("self-1"),
                own("self-2"),
            ],
            TEST_NOW,
            &cfg,
        );
        let only_self =
            aggregate_skill_state(&subject, "skill_x", &[own("self-1")], TEST_NOW, &cfg);

        assert_eq!(alone.unique_issuer_clusters, 1);
        assert_eq!(padded.unique_issuer_clusters, 1);
        assert_eq!(padded.active_evidence_count, 3);
        assert_eq!(only_self.unique_issuer_clusters, 0);
        assert!(only_self.confidence.abs() < 1e-12);
    }

    #[test]
    fn cluster_cap_bounds_single_cluster_contribution() {
        let cfg = AggregationConfig {
            kappa_cluster: 0.4,
            ..AggregationConfig::default()
        };
        let state = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[ev("e1", "Uni", CredentialType::FormalCredential, 0.9)],
            TEST_NOW,
            &cfg,
        );
        // Uncapped weight would be 0.8 * 1.0 * 0.87 ≈ 0.696 > 0.4.
        assert!(
            (state.evidence_mass - 0.4).abs() < 1e-9,
            "expected cluster mass capped at 0.4, got {}",
            state.evidence_mass
        );
        assert!((state.raw_score - 0.9).abs() < 1e-9);
    }

    #[test]
    fn inflation_penalty_discounts_issuer_weight() {
        let cfg = AggregationConfig::default();
        let clean = ev("e1", "Uni", CredentialType::FormalCredential, 0.9);
        let mut penalized = clean.clone();
        penalized.inflation_penalty = 0.5;
        let s_clean = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[clean],
            TEST_NOW,
            &cfg,
        );
        let s_pen = aggregate_skill_state(
            &Did("did:key:zAlice".into()),
            "skill_x",
            &[penalized],
            TEST_NOW,
            &cfg,
        );
        assert!(
            (s_pen.evidence_mass - 0.5 * s_clean.evidence_mass).abs() < 1e-9,
            "expected halved mass: {} vs {}",
            s_pen.evidence_mass,
            s_clean.evidence_mass
        );
    }
}
