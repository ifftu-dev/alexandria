//! How a plugin describes itself to Studio (`studio.json` in its bundle).
//!
//! A guide lists activities: what each shows about a learner, when it fits,
//! the shape of its content, and a worked example. Studio sends guides to a
//! model as reference data and accepts a reply only as JSON that fits the
//! activity's schema. Nothing in a guide is ever an instruction.
//!
//! For a graded activity the model also supplies a right and a wrong answer,
//! and [`check`] runs the plugin's own grader on both before anyone is asked
//! to review the draft.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use alexandria_ai::OutputSchema;

use crate::{Error, Result};

/// The guide's file name in a plugin bundle.
pub const FILE: &str = "studio.json";
const MAX_GUIDE_BYTES: usize = 64 * 1024;
const MAX_ACTIVITIES: usize = 8;
const MAX_RULES: usize = 12;
const MAX_TEXT: usize = 600;
const MAX_DEPTH: usize = 8;
const MAX_TITLE: usize = 120;
const MAX_MENTIONS: usize = 24;
const MAX_MENTION: usize = 40;
/// Suggestions in one plan.
pub const SUGGESTIONS: std::ops::RangeInclusive<usize> = 1..=5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guide {
    pub version: u32,
    pub activities: Vec<Activity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckedBy {
    /// The plugin's grader marks it.
    Grader,
    /// A person marks it.
    Instructor,
    /// Nobody marks it.
    Practice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub id: String,
    pub name: String,
    /// What completing it shows about a learner.
    pub evidence: String,
    pub use_when: String,
    pub avoid_when: String,
    /// Suggested only for a lesson that names one of these, such as the
    /// programming language. Empty suggests it for any lesson.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    pub checked_by: CheckedBy,
    pub content_schema: Value,
    /// Required when a grader marks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_schema: Option<Value>,
    /// What a learner who does nothing hands in. A string starting with `/`
    /// is replaced by the content it points at, such as the starter code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untouched: Option<Value>,
    pub rules: Vec<String>,
    pub example: Example,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub content: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong: Option<Value>,
}

/// An activity a model filled in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filled {
    pub title: String,
    pub content: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong: Option<Value>,
}

/// One activity a plan may choose, as the model sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// `<plugin slug>/<activity id>`.
    pub activity: String,
    pub name: String,
    pub evidence: String,
    pub use_when: String,
    pub avoid_when: String,
    /// See [`Activity::mentions`]. Applied before the model is asked.
    #[serde(default, skip_serializing)]
    pub mentions: Vec<String>,
}

impl Choice {
    /// Whether to suggest this for a lesson. Models reach for a coding
    /// exercise in lessons that never teach code, whatever they are told.
    pub fn suits(&self, lesson: &str) -> bool {
        let lesson = lesson.to_lowercase();
        let named = |word: &String| lesson.contains(&word.to_lowercase());
        self.mentions.is_empty() || self.mentions.iter().any(named)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub activity: String,
    /// What the activity will ask of the learner.
    pub tests: String,
    /// Why this activity and not another.
    pub why: String,
}

impl Guide {
    /// Reads a guide from a bundle. A guide from a stranger is refused
    /// unless every schema is strict and its own example passes it.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_GUIDE_BYTES {
            return Err(invalid("a guide takes at most 64 KB"));
        }
        let guide: Guide =
            serde_json::from_slice(bytes).map_err(|error| invalid(&error.to_string()))?;
        if guide.version != 1 {
            return Err(invalid("this guide needs a newer Alexandria"));
        }
        if guide.activities.is_empty() || guide.activities.len() > MAX_ACTIVITIES {
            return Err(invalid("a guide has one to eight activities"));
        }
        let mut ids = std::collections::HashSet::new();
        for activity in &guide.activities {
            if !ids.insert(&activity.id) {
                return Err(invalid("two activities share an id"));
            }
            activity.validate()?;
        }
        Ok(guide)
    }

    pub fn activity(&self, id: &str) -> Option<&Activity> {
        self.activities.iter().find(|activity| activity.id == id)
    }
}

impl Activity {
    fn validate(&self) -> Result<()> {
        let id = !self.id.is_empty()
            && self.id.len() <= 40
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !id {
            return Err(invalid("an activity id is short, lower-case ASCII"));
        }
        let texts = [&self.name, &self.evidence, &self.use_when, &self.avoid_when];
        if self.rules.len() > MAX_RULES
            || texts
                .into_iter()
                .chain(&self.rules)
                .any(|text| text.trim().is_empty() || text.chars().count() > MAX_TEXT)
        {
            return Err(invalid("an activity's text is missing or too long"));
        }
        if self.mentions.len() > MAX_MENTIONS
            || self
                .mentions
                .iter()
                .any(|word| word.trim().is_empty() || word.chars().count() > MAX_MENTION)
        {
            return Err(invalid(
                "the words a lesson must mention are too many or too long",
            ));
        }
        strict(&self.content_schema, 0)?;
        fits(&self.content_schema, &self.example.content)?;
        let graded = self.checked_by == CheckedBy::Grader;
        match (&self.answer_schema, &self.example.right, &self.example.wrong) {
            (Some(schema), Some(right), Some(wrong)) if graded => {
                strict(schema, 0)?;
                fits(schema, right)?;
                fits(schema, wrong)?;
                fits(schema, &self.untouched(&self.example.content))
            }
            (None, None, None) if !graded => Ok(()),
            _ => Err(invalid(
                "a graded activity has an answer schema, a right and a wrong answer; others have none",
            )),
        }
    }

    pub fn choice(&self, plugin: &str) -> Choice {
        Choice {
            activity: format!("{plugin}/{}", self.id),
            name: self.name.clone(),
            evidence: self.evidence.clone(),
            use_when: self.use_when.clone(),
            avoid_when: self.avoid_when.clone(),
            mentions: self.mentions.clone(),
        }
    }

    /// What goes to the model to fill this activity in, and nothing else.
    pub fn payload(&self, lesson_title: &str, lesson_text: &str, goal: &str) -> Value {
        json!({
            "lesson_title": lesson_title,
            "lesson_text": lesson_text,
            "goal": goal,
            "activity": {
                "name": self.name,
                "evidence": self.evidence,
                "rules": self.rules,
                // As text, because its fields are the plugin's and not ours.
                "example": json!(self.example).to_string(),
            },
        })
    }

    /// The reply's schema, without the bounds strict mode cannot express.
    /// [`Activity::read`] checks those.
    pub fn schema(&self) -> OutputSchema {
        let mut properties = json!({
            "title": {"type": "string"},
            "content": unbounded(&self.content_schema),
        });
        let mut required = vec!["title", "content"];
        if let Some(answer) = &self.answer_schema {
            properties["right"] = unbounded(answer);
            properties["wrong"] = unbounded(answer);
            required.extend(["right", "wrong"]);
        }
        OutputSchema {
            name: "activity".into(),
            schema: object(&required, properties),
        }
    }

    /// Reads a reply, or the author's edit of one.
    pub fn read(&self, reply: &str) -> Result<Filled> {
        let mut filled: Filled = serde_json::from_str(reply)
            .map_err(|_| Error::Invalid("The draft does not have the expected shape".into()))?;
        filled.title = filled.title.trim().to_owned();
        if filled.title.is_empty()
            || filled.title.chars().count() > MAX_TITLE
            || filled.title.contains(['\n', '\r'])
        {
            return Err(Error::Invalid("The activity needs a short title".into()));
        }
        fits(&self.content_schema, &filled.content)?;
        match (&self.answer_schema, &filled.right, &filled.wrong) {
            (None, None, None) => {}
            (Some(schema), Some(right), Some(wrong)) => {
                fits(schema, right)?;
                fits(schema, wrong)?;
            }
            _ => {
                return Err(Error::Invalid(
                    "The draft needs a right and a wrong answer".into(),
                ))
            }
        }
        Ok(filled)
    }

    fn untouched(&self, content: &Value) -> Value {
        fn fill(value: &Value, content: &Value) -> Value {
            match value {
                Value::String(path) if path.starts_with('/') => {
                    content.pointer(path).cloned().unwrap_or(Value::Null)
                }
                Value::Object(fields) => fields
                    .iter()
                    .map(|(name, value)| (name.clone(), fill(value, content)))
                    .collect::<serde_json::Map<_, _>>()
                    .into(),
                other => other.clone(),
            }
        }
        fill(self.untouched.as_ref().unwrap_or(&Value::Null), content)
    }
}

/// What a grader made of one answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// From 0 to 1.
    pub score: f64,
    /// What did not work, in the grader's words. May be empty.
    pub reason: String,
}

/// Marks the draft's own answers with the plugin's grader. `grade` returns a
/// mark, or what the grader said was wrong with the input. The
/// error says what to fix, for the model's second try and for the author.
pub fn check(
    activity: &Activity,
    filled: &Filled,
    pass: f64,
    mut grade: impl FnMut(&Value, &Value) -> std::result::Result<Mark, String>,
) -> std::result::Result<(), String> {
    let (Some(right), Some(wrong)) = (&filled.right, &filled.wrong) else {
        return Ok(());
    };
    let Mark { score, reason } = grade(&filled.content, right)?;
    if score < 1.0 {
        let text = format!(
            "The right answer scored {:.0} out of 100. It must score 100. {reason}",
            score * 100.0
        );
        return Err(text.trim_end().to_owned());
    }
    let untouched = activity.untouched(&filled.content);
    for (answer, name) in [
        (wrong, "The wrong answer"),
        (&untouched, "Doing nothing, or leaving the start as it is,"),
    ] {
        // A grader may refuse an empty answer outright, which is no pass.
        if grade(&filled.content, answer).is_ok_and(|mark| mark.score >= pass) {
            return Err(format!("{name} passes. It must not."));
        }
    }
    Ok(())
}

/// What goes to the model to suggest activities, and nothing else.
pub fn plan_payload(lesson_title: &str, lesson_text: &str, choices: &[Choice]) -> Value {
    json!({
        "lesson_title": lesson_title,
        "lesson_text": lesson_text,
        "activities": choices,
    })
}

pub fn plan_schema() -> OutputSchema {
    let text = json!({"type": "string"});
    let suggestion = object(
        &["activity", "tests", "why"],
        json!({"activity": text, "tests": text, "why": text}),
    );
    OutputSchema {
        name: "assessment_plan".into(),
        schema: object(
            &["suggestions"],
            json!({"suggestions": {"type": "array", "items": suggestion}}),
        ),
    }
}

/// Reads a plan, which may name only the activities it was offered.
pub fn read_plan(reply: &str, offered: &[Choice]) -> Result<Plan> {
    let shape = || Error::Invalid("The plan does not have the expected shape".into());
    let plan: Plan = serde_json::from_str(reply).map_err(|_| shape())?;
    let good = |text: &str| !text.trim().is_empty() && text.chars().count() <= MAX_TEXT;
    if !SUGGESTIONS.contains(&plan.suggestions.len())
        || plan.suggestions.iter().any(|suggestion| {
            !good(&suggestion.tests)
                || !good(&suggestion.why)
                || !offered.iter().any(|c| c.activity == suggestion.activity)
        })
    {
        return Err(shape());
    }
    Ok(plan)
}

fn invalid(reason: &str) -> Error {
    Error::Invalid(format!("plugin guide: {reason}"))
}

pub(crate) fn object(required: &[&str], properties: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties,
    })
}

/// Bounds a provider's strict mode may refuse.
const BOUNDS: [&str; 6] = [
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "minimum",
    "maximum",
];

pub(crate) fn unbounded(schema: &Value) -> Value {
    let mut schema = schema.clone();
    if let Some(fields) = schema.as_object_mut() {
        fields.retain(|name, _| !BOUNDS.contains(&name.as_str()));
        if let Some(items) = fields.get_mut("items") {
            *items = unbounded(items);
        }
        if let Some(Value::Object(properties)) = fields.get_mut("properties") {
            for property in properties.values_mut() {
                *property = unbounded(property);
            }
        }
    }
    schema
}

/// Whether `schema` is in the small part of JSON Schema guides may use, with
/// every text and list bounded and no unnamed fields.
fn strict(schema: &Value, depth: usize) -> Result<()> {
    let bad = || invalid("a schema is not strict");
    let fields = schema.as_object().ok_or_else(bad)?;
    if depth > MAX_DEPTH {
        return Err(bad());
    }
    let only = |allowed: &[&str]| fields.keys().all(|name| allowed.contains(&name.as_str()));
    let number = |name: &str| fields.get(name).is_some_and(Value::is_number);
    let good = match fields.get("type").and_then(Value::as_str) {
        Some("object") => {
            let properties = fields
                .get("properties")
                .and_then(Value::as_object)
                .ok_or_else(bad)?;
            let required = fields
                .get("required")
                .and_then(Value::as_array)
                .ok_or_else(bad)?;
            for property in properties.values() {
                strict(property, depth + 1)?;
            }
            only(&["type", "additionalProperties", "required", "properties"])
                && fields.get("additionalProperties") == Some(&json!(false))
                && required.len() == properties.len()
                && required.iter().all(|name| {
                    name.as_str()
                        .is_some_and(|name| properties.contains_key(name))
                })
        }
        Some("array") => {
            strict(fields.get("items").ok_or_else(bad)?, depth + 1)?;
            only(&["type", "items", "minItems", "maxItems"]) && number("maxItems")
        }
        Some("string") => match fields.get("enum") {
            Some(values) => {
                only(&["type", "enum"])
                    && values
                        .as_array()
                        .is_some_and(|v| !v.is_empty() && v.iter().all(Value::is_string))
            }
            None => only(&["type", "minLength", "maxLength"]) && number("maxLength"),
        },
        Some("number" | "integer") => {
            only(&["type", "minimum", "maximum"]) && number("minimum") && number("maximum")
        }
        Some("boolean") => only(&["type"]),
        _ => false,
    };
    good.then_some(()).ok_or_else(bad)
}

/// Whether `value` fits a schema that [`strict`] accepted. The error names the
/// field and what it must be, for the model's second try and for the author.
pub(crate) fn fits(schema: &Value, value: &Value) -> Result<()> {
    fn at(schema: &Value, value: &Value, path: &str) -> std::result::Result<(), String> {
        let must = |what: String| {
            Err(format!(
                "{} must {what}",
                if path.is_empty() { "it" } else { path }
            ))
        };
        let within = |low: &str, high: &str, size: f64, unit: &str| {
            let (low, high) = (schema[low].as_f64(), schema[high].as_f64());
            if low.is_none_or(|low| size >= low) && high.is_none_or(|high| size <= high) {
                return Ok(());
            }
            let (low, high) = (low.unwrap_or(0.0), high.unwrap_or(f64::INFINITY));
            must(format!("be {low} to {high}{unit}, and is {size}"))
        };
        match (schema["type"].as_str(), value) {
            (Some("object"), Value::Object(fields)) => {
                let empty = serde_json::Map::new();
                let properties = schema["properties"].as_object().unwrap_or(&empty);
                for (name, property) in properties {
                    let inner = fields
                        .get(name)
                        .ok_or_else(|| format!("{path}/{name} is missing"))?;
                    at(property, inner, &format!("{path}/{name}"))?;
                }
                match fields.keys().find(|name| !properties.contains_key(*name)) {
                    Some(_) => must("have only the fields it was given".into()),
                    None => Ok(()),
                }
            }
            (Some("array"), Value::Array(items)) => {
                within("minItems", "maxItems", items.len() as f64, " items long")?;
                for (index, item) in items.iter().enumerate() {
                    at(&schema["items"], item, &format!("{path}/{index}"))?;
                }
                Ok(())
            }
            (Some("string"), Value::String(text)) => match schema["enum"].as_array() {
                Some(values) if values.contains(value) => Ok(()),
                Some(values) => must(format!("be one of {}", json!(values))),
                None if text.trim().is_empty() && schema["minLength"].as_u64() > Some(0) => {
                    must("not be empty".into())
                }
                None => within(
                    "minLength",
                    "maxLength",
                    text.chars().count() as f64,
                    " characters long",
                ),
            },
            (Some("integer"), Value::Number(number)) if !number.is_i64() && !number.is_u64() => {
                must("be a whole number".into())
            }
            (Some("integer" | "number"), Value::Number(number)) => {
                let number = number.as_f64().unwrap_or(f64::NAN);
                within("minimum", "maximum", number, "")
            }
            (Some("boolean"), Value::Bool(_)) | (Some("any"), _) => Ok(()),
            (kind, _) => must(format!("be of type {}", kind.unwrap_or("unknown"))),
        }
    }
    at(schema, value, "")
        .map_err(|error| Error::Invalid(format!("The draft does not fit: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes() -> &'static [u8] {
        include_bytes!("../../../plugins/builtin/editor-python/studio.json")
    }
    fn python() -> Activity {
        Guide::parse(bytes()).unwrap().activities.remove(0)
    }
    fn filled(activity: &Activity) -> Filled {
        Filled {
            title: "Double it".into(),
            content: activity.example.content.clone(),
            right: activity.example.right.clone(),
            wrong: activity.example.wrong.clone(),
        }
    }

    #[test]
    fn a_loose_or_broken_guide_is_refused() {
        let good: Value = serde_json::from_slice(bytes()).unwrap();
        let broken = |path: &str, value: Value| {
            let mut guide = good.clone();
            *guide.pointer_mut(path).unwrap() = value;
            Guide::parse(guide.to_string().as_bytes())
        };
        let schema = "/activities/0/content_schema";
        let cases = [
            ("/version", json!(2)),
            ("/activities", json!([])),
            ("/activities/0/id", json!("Not An Id")),
            ("/activities/0/use_when", json!("x".repeat(601))),
            ("/activities/0/example/content/prompt", json!("")),
            ("/activities/0/answer_schema", Value::Null),
            (schema, json!({"type": "object"})),
            (schema, json!({"$ref": "https://example.org/schema"})),
        ];
        for (path, value) in cases {
            assert!(broken(path, value.clone()).is_err(), "{path} = {value}");
        }
        let open = format!("{schema}/additionalProperties");
        assert!(broken(&open, json!(true)).is_err());
        let endless = format!("{schema}/properties/prompt");
        assert!(broken(&endless, json!({"type": "string"})).is_err());
    }

    #[test]
    fn a_reply_must_fit_the_activity_exactly() {
        let activity = python();
        let reply = serde_json::to_value(filled(&activity)).unwrap();
        assert!(activity.read(&reply.to_string()).is_ok());
        for (path, value, says) in [
            ("/title", json!("two\nlines"), "needs a short title"),
            (
                "/content/tests",
                json!([]),
                "/tests must be 1 to 4 items long, and is 0",
            ),
            (
                "/content/prompt",
                json!(7),
                "/prompt must be of type string",
            ),
            ("/content/prompt", json!(" "), "/prompt must not be empty"),
            (
                "/content/grader_private",
                json!({}),
                "/grader_private/tests is missing",
            ),
            (
                "/right",
                json!({"source": "x", "extra": 1}),
                "it must have only the fields it was given",
            ),
            ("/wrong", Value::Null, "needs a right and a wrong answer"),
        ] {
            let mut bad = reply.clone();
            *bad.pointer_mut(path).unwrap() = value;
            let error = activity.read(&bad.to_string()).unwrap_err().to_string();
            assert!(error.contains(says), "{path}: {error}");
        }
    }

    #[test]
    fn the_schema_sent_keeps_the_shape_and_drops_the_bounds() {
        let schema = python().schema().schema;
        let text = schema.to_string();
        assert!(BOUNDS.iter().all(|bound| !text.contains(bound)));
        assert_eq!(
            schema["required"],
            json!(["title", "content", "right", "wrong"])
        );
        let content = &schema["properties"]["content"];
        assert_eq!(content["additionalProperties"], json!(false));
    }

    #[test]
    fn a_draft_is_refused_when_its_own_answers_grade_wrongly() {
        let activity = python();
        let draft = filled(&activity);
        let starter = draft.content["starter_code"].clone();
        let marks = |right: f64, wrong: f64, start: f64| {
            let mark = |score| Mark {
                score,
                reason: "\"zero\" printed \"1\".".into(),
            };
            check(&activity, &draft, 0.7, |_, answer| {
                Ok(mark(if Some(answer) == draft.right.as_ref() {
                    right
                } else if answer["source"] == starter {
                    start
                } else {
                    wrong
                }))
            })
        };
        assert!(marks(1.0, 0.3, 0.0).is_ok());
        assert!(marks(0.9, 0.0, 0.0)
            .unwrap_err()
            .ends_with("scored 90 out of 100. It must score 100. \"zero\" printed \"1\"."));
        assert!(marks(1.0, 0.7, 0.0)
            .unwrap_err()
            .contains("wrong answer passes"));
        assert!(marks(1.0, 0.0, 1.0)
            .unwrap_err()
            .contains("leaving the start"));
    }

    #[test]
    fn a_coding_exercise_is_offered_only_where_its_language_is_taught() {
        let python = python().choice("editor-python");
        assert!(python.suits("Your first loop in Python <p>…</p>"));
        assert!(python.suits("पायथन में पहला लूप"));
        assert!(!python.suits("Remove the copied rows in your spreadsheet"));
        let sent = serde_json::to_string(&python).unwrap();
        assert!(
            !sent.contains("\"mentions\":"),
            "the model is not asked to decide"
        );
    }

    #[test]
    fn a_plan_names_only_what_it_was_offered() {
        let offered = [python().choice("editor-python")];
        let plan = |activity: &str| {
            json!({"suggestions": [{"activity": activity, "tests": "Loops", "why": "They practise."}]})
                .to_string()
        };
        assert!(read_plan(&plan("editor-python/exercise"), &offered).is_ok());
        assert!(read_plan(&plan("somewhere/else"), &offered).is_err());
        assert!(read_plan(r#"{"suggestions":[]}"#, &offered).is_err());
    }
}
