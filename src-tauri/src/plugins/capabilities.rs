//! Plugin capability summaries shown in the composer's plugin picker so
//! authors see expected evidence, evaluator kind, device support, and
//! credential eligibility before adding an activity.

use crate::db::Database;
use crate::domain::irl_review_config::{
    PluginCapabilitySummary, PluginEvaluatorKind, IRL_REVIEW_PLUGIN_ID,
};
use crate::domain::plugin::{PluginCapability, PluginKind, PluginManifest};
use crate::plugins::{builtins, manifest, registry};

/// Derive the author-facing capability summary for a plugin by manifest id.
/// Checks installed plugins first, then embedded built-ins so available (not yet
/// downloaded) course-scoped plugins still report accurate summaries in the picker.
pub fn capability_summary(
    db: &Database,
    plugin_id: &str,
) -> Result<PluginCapabilitySummary, String> {
    let trimmed = plugin_id.trim();
    if trimmed.is_empty() {
        return Err("plugin_id cannot be empty".into());
    }

    let (parsed, bundled_exact_grader) = resolve_manifest_for_summary(db, trimmed)?;
    let has_grader = parsed.grader.is_some();
    let has_human_review = parsed.id == IRL_REVIEW_PLUGIN_ID
        || parsed
            .capabilities
            .contains(&PluginCapability::InstructorReview);
    let is_graded_kind = parsed.kinds.contains(&PluginKind::Graded);

    let evaluator_kind = match (has_human_review, is_graded_kind && has_grader) {
        (true, true) => PluginEvaluatorKind::Mixed,
        (true, false) => PluginEvaluatorKind::Human,
        (false, true) => PluginEvaluatorKind::Automatic,
        (false, false) => PluginEvaluatorKind::Practice,
    };

    let mobile_compatibility_declared = parsed.platforms.is_empty()
        || parsed
            .platforms
            .iter()
            .any(|p| matches!(p.as_str(), "ios" | "android"));

    // Until the policy-backed community grader path exists, credential
    // eligibility requires exact bundled manifest + grader bytes.
    let credential_eligible = is_graded_kind && has_grader && bundled_exact_grader;

    let expected_evidence = describe_expected_evidence(&parsed);

    Ok(PluginCapabilitySummary {
        plugin_id: parsed.id,
        expected_evidence,
        evaluator_kind,
        platforms: parsed.platforms,
        mobile_compatibility_declared,
        credential_eligible,
    })
}

fn resolve_manifest_for_summary(
    db: &Database,
    plugin_id: &str,
) -> Result<(PluginManifest, bool), String> {
    let installed = registry::installed_versions(db, plugin_id)?
        .into_iter()
        .filter(|plugin| plugin.enabled)
        .filter_map(|plugin| {
            let version = crate::plugins::identity::parse_version(&plugin.version).ok()?;
            Some((version, plugin))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b));
    if let Some((_, plugin)) = installed {
        let bytes = plugin.manifest_json.as_bytes();
        let parsed = manifest::parse_and_validate(bytes)?;
        // The runtime loads a matching built-in CID's embedded grader.
        let eligible = builtins::find_bundle_by_cid(&plugin.plugin_cid)
            .is_some_and(|bundle| bundle.manifest_json == bytes && bundle.grader_wasm.is_some());
        return Ok((parsed, eligible));
    }

    for bundle in builtins::BUILTIN_PLUGINS {
        let parsed = manifest::parse_and_validate(bundle.manifest_json)?;
        if parsed.id == plugin_id {
            return Ok((parsed, bundle.grader_wasm.is_some()));
        }
    }

    Err(format!("plugin '{plugin_id}' not found"))
}

fn describe_expected_evidence(manifest: &PluginManifest) -> String {
    let slug = manifest.id.rsplit('#').next().unwrap_or("");
    match slug {
        "irl-review" => {
            "Uploaded work (image, audio, video, or document) with learner note".to_string()
        }
        "mcq" => "Selected answer choice".to_string(),
        "chart-maker" => "Plotted mathematical function".to_string(),
        "language-lab" => "Written language response or spoken audio recording".to_string(),
        "music-trainer" | "music-reviews" => "Live audio instrument performance".to_string(),
        "workout-assist" => "Guided movement recording".to_string(),
        "model-explorer" => "3D model identification and assembly".to_string(),
        s if s.starts_with("editor-") => "Source code solution".to_string(),
        _ => manifest
            .description
            .clone()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| "Interactive activity response".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::builtins;

    fn fresh_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    #[test]
    fn irl_review_summary_reports_human_review_mobile_support_and_not_credential_eligible() {
        let db = fresh_db();
        let summary = capability_summary(&db, IRL_REVIEW_PLUGIN_ID).unwrap();
        assert_eq!(summary.plugin_id, IRL_REVIEW_PLUGIN_ID);
        assert_eq!(summary.evaluator_kind, PluginEvaluatorKind::Human);
        assert!(summary.mobile_compatibility_declared);
        assert!(!summary.credential_eligible);
        assert!(summary.platforms.contains(&"ios".to_string()));
        assert!(summary.platforms.contains(&"android".to_string()));
        assert!(
            summary.expected_evidence.to_lowercase().contains("upload")
                || summary.expected_evidence.to_lowercase().contains("file")
        );
    }

    #[test]
    fn bundled_graded_plugin_reports_automatic_and_credential_eligible() {
        let db = fresh_db();
        let mcq = builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "mcq")
            .unwrap();
        let mcq_ref = builtins::bundle_ref(mcq).unwrap();
        let summary = capability_summary(&db, &mcq_ref.plugin_id).unwrap();
        assert_eq!(summary.evaluator_kind, PluginEvaluatorKind::Automatic);
        assert!(summary.credential_eligible);
    }

    #[test]
    fn interactive_practice_plugin_reports_practice_and_not_credential_eligible() {
        let db = fresh_db();
        let music = builtins::BUILTIN_PLUGINS
            .iter()
            .find(|b| b.slug == "music-trainer")
            .unwrap();
        let music_ref = builtins::bundle_ref(music).unwrap();
        let summary = capability_summary(&db, &music_ref.plugin_id).unwrap();
        assert_eq!(summary.evaluator_kind, PluginEvaluatorKind::Practice);
        assert!(!summary.credential_eligible);
    }
}
