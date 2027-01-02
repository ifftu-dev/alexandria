//! Studio guides of the built-in plugins, and their graders as Studio's check.
//!
//! See `alexandria_studio::guides` for the format. Guides are compiled in
//! like the manifests and graders they belong to.

use alexandria_studio::guides::{Activity, Choice, Guide};
use serde_json::{json, Value};

use super::builtins::{self, BUILTIN_PLUGINS};
use super::manifest;
use super::registry::BuiltinBundle;
#[cfg(grader)]
use super::wasm_runtime::{GraderBudgets, GraderRuntime};

macro_rules! guides {
    ($($slug:literal),* $(,)?) => {
        &[$(($slug, include_bytes!(concat!("../../../plugins/builtin/", $slug, "/studio.json")))),*]
    };
}

const BUILTIN_GUIDES: &[(&str, &[u8])] = guides![
    "mcq",
    "editor-python",
    "editor-javascript",
    "editor-typescript",
    "editor-cpp",
    "chart-maker",
    "language-lab",
    "irl-review",
];

/// An activity Studio can fill in, and the plugin that plays it.
pub struct Offer {
    pub bundle: &'static BuiltinBundle<'static>,
    pub activity: Activity,
}

/// Every activity of the built-in plugins, in the order they are offered.
pub fn offers() -> Result<Vec<Offer>, String> {
    let mut offers = Vec::new();
    for (slug, bytes) in BUILTIN_GUIDES {
        let bundle = BUILTIN_PLUGINS
            .iter()
            .find(|bundle| bundle.slug == *slug)
            .ok_or_else(|| format!("no built-in plugin {slug}"))?;
        let guide = Guide::parse(bytes).map_err(|e| format!("{slug}: {e}"))?;
        offers.extend(
            guide
                .activities
                .into_iter()
                .map(|activity| Offer { bundle, activity }),
        );
    }
    Ok(offers)
}

impl Offer {
    pub fn choice(&self) -> Choice {
        self.activity.choice(self.bundle.slug)
    }

    /// The plugin as a lesson made with this binary names it.
    pub fn plugin(&self) -> Result<super::identity::PluginRef, String> {
        builtins::bundle_ref(self.bundle)
    }

    /// The plugin's own grader, for marking a draft's answers. Nothing is
    /// recorded.
    #[cfg(grader)]
    pub fn grader(&self) -> Result<impl FnMut(&Value, &Value) -> Result<f64, String>, String> {
        let wasm = self.bundle.grader_wasm;
        let cid = manifest::parse_and_validate(self.bundle.manifest_json)?
            .grader
            .map(|grader| grader.cid);
        let runtime = GraderRuntime::new()?;
        Ok(move |content: &Value, submission: &Value| {
            let (Some(cid), Some(wasm)) = (&cid, wasm) else {
                return Err("This plugin has no grader".into());
            };
            let input = json!({"version": "1", "content": content, "submission": submission});
            let record = runtime.grade(
                cid,
                wasm,
                None,
                input.to_string().as_bytes(),
                GraderBudgets::default(),
            )?;
            match record.details.get("error").and_then(Value::as_str) {
                Some(error) => Err(error.to_owned()),
                None => Ok(record.score),
            }
        })
    }
}

#[cfg(all(test, grader))]
mod tests {
    use super::*;
    use crate::domain::course_document::ASSESSMENT_PASS_SCORE;
    use crate::domain::irl_review_config::IrlReviewConfig;
    use alexandria_studio::guides::{check, CheckedBy, Filled};

    fn example(activity: &Activity) -> Filled {
        Filled {
            title: activity.name.clone(),
            content: activity.example.content.clone(),
            right: activity.example.right.clone(),
            wrong: activity.example.wrong.clone(),
        }
    }

    /// A guide teaches by its example, so every example is marked by the
    /// plugin's real grader.
    #[test]
    fn every_example_is_marked_as_it_says() {
        for offer in offers().unwrap() {
            let name = offer.choice().activity;
            if offer.activity.checked_by == CheckedBy::Grader {
                let grade = offer.grader().unwrap();
                check(
                    &offer.activity,
                    &example(&offer.activity),
                    ASSESSMENT_PASS_SCORE,
                    grade,
                )
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            }
        }
    }

    #[test]
    fn a_wrong_answer_key_is_caught_by_the_grader() {
        let offers = offers().unwrap();
        for (activity, path, wrong_key) in [
            ("mcq/choice", "/correct_indices", json!([2])),
            (
                "editor-python/exercise",
                "/tests/0/expected_stdout",
                json!("9"),
            ),
            ("chart-maker/match_graph", "/target", json!("x^2")),
            (
                "language-lab/reading",
                "/grader_private/answers",
                json!([0, 0]),
            ),
        ] {
            let offer = offers
                .iter()
                .find(|offer| offer.choice().activity == activity)
                .unwrap();
            let mut draft = example(&offer.activity);
            *draft.content.pointer_mut(path).unwrap() = wrong_key;
            let result = check(
                &offer.activity,
                &draft,
                ASSESSMENT_PASS_SCORE,
                offer.grader().unwrap(),
            );
            assert!(result.is_err(), "{activity}");
        }
    }

    #[test]
    fn the_reviewed_work_example_is_a_valid_review() {
        let offer = offers()
            .unwrap()
            .into_iter()
            .find(|offer| offer.choice().activity == "irl-review/reviewed_work")
            .unwrap();
        let config = IrlReviewConfig::parse_json(&offer.activity.example.content.to_string());
        config.unwrap().validate().unwrap();
    }
}
