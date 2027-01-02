//! Studio guides of the built-in plugins, and their graders as Studio's check.
//!
//! See `alexandria_studio::guides` for the format. Guides are compiled in
//! like the manifests and graders they belong to.

use alexandria_studio::drafts::{ActivityPlugin, Brief};
use alexandria_studio::guides::{check, Activity, CheckedBy, Choice, Guide, Mark};
use serde_json::{json, Value};

use super::builtins::{self, BUILTIN_PLUGINS};
use super::manifest;
use super::registry::BuiltinBundle;
#[cfg(grader)]
use super::wasm_runtime::{GraderBudgets, GraderRuntime};
#[cfg(grader)]
use crate::domain::{
    course_document::ASSESSMENT_PASS_SCORE,
    irl_review_config::{IrlReviewConfig, IRL_REVIEW_PLUGIN_ID},
};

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

fn offer(activity: &str) -> Result<Offer, String> {
    offers()?
        .into_iter()
        .find(|offer| offer.choice().activity == activity)
        .ok_or_else(|| "This activity is not available".into())
}

/// A plan chooses among every activity that suits the lesson.
pub fn plan_brief() -> Result<Brief, String> {
    let choices = offers()?.iter().map(Offer::choice).collect();
    Ok(Brief::Plan { choices })
}

/// Writes one activity, `<plugin slug>/<activity id>`, to test `goal`.
pub fn write_brief(activity: &str, goal: &str) -> Result<Brief, String> {
    let offer = offer(activity)?;
    let plugin = offer.plugin()?;
    Ok(Brief::Write {
        activity: activity.into(),
        plugin: ActivityPlugin {
            plugin_id: plugin.plugin_id,
            min_version: plugin.min_version,
        },
        goal: goal.trim().into(),
        guide: Box::new(offer.activity),
    })
}

/// Whether a written activity does what its plugin needs: the grader marks
/// its own right and wrong answers as they say, and a review's terms are
/// complete. The error says what to fix. Runs a grader, so not on a thread
/// that must answer quickly.
#[cfg(grader)]
pub fn verify(brief: &Brief, reply: &str) -> Result<(), String> {
    let Some((guide, filled)) = brief.written(reply).map_err(|e| e.to_string())? else {
        return Ok(());
    };
    let Brief::Write { activity, .. } = brief else {
        return Ok(());
    };
    let offer = offer(activity)?;
    if offer.plugin()?.plugin_id == IRL_REVIEW_PLUGIN_ID {
        IrlReviewConfig::parse_json(&filled.content.to_string())?.validate()?;
    }
    if guide.checked_by != CheckedBy::Grader {
        return Ok(());
    }
    check(guide, &filled, ASSESSMENT_PASS_SCORE, offer.grader()?)
}

#[cfg(not(grader))]
pub fn verify(_: &Brief, _: &str) -> Result<(), String> {
    Err("This device cannot check an activity".into())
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
    pub fn grader(&self) -> Result<impl FnMut(&Value, &Value) -> Result<Mark, String>, String> {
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
                None => Ok(Mark {
                    score: record.score,
                    reason: failed_cases(&record.details),
                }),
            }
        })
    }
}

/// The cases an answer failed, as the coding graders report them. A case the
/// learner cannot see is named without what the answer printed.
#[cfg(grader)]
fn failed_cases(details: &Value) -> String {
    let short = |value: &Value| {
        let text: String = value
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect();
        text
    };
    let cases = details["cases"].as_array().map_or(&[][..], Vec::as_slice);
    let failed = cases.iter().filter(|case| case["passed"] == false).take(3);
    let lines: Vec<String> = failed
        .map(|case| {
            let name = short(&case["name"]);
            match (case["error"].as_str(), case["got"].as_str()) {
                (Some(_), _) => format!("Test \"{name}\" stopped: {}", short(&case["error"])),
                (None, Some(_)) => format!("Test \"{name}\" printed {:?}.", short(&case["got"])),
                (None, None) => format!("Hidden test \"{name}\" failed."),
            }
        })
        .collect();
    lines.join(" ")
}

#[cfg(all(test, grader))]
mod tests {
    use super::*;
    use alexandria_studio::guides::Filled;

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
            let problem = result.expect_err(activity);
            if activity.starts_with("editor-") {
                assert!(problem.contains("printed \"8\""), "{problem}");
            }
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
