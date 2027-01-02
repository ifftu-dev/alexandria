//! What AI did in a lesson, worked out instead of typed.
//!
//! Studio keeps every reply it was given (`StudioRunStep::output`). A
//! lesson's credit compares those replies with the lesson as it is now, so
//! rewriting a draft removes its credit and pasting it back restores it.
//! Nobody states the credit by hand.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::drafts;
use crate::model::{DraftKind, StudioRun, StudioRunStep};
use crate::{Error, Result};

/// The part of a lesson AI had a hand in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// The lesson's own text, or a whole quiz or essay from a workflow.
    Lesson,
    Summary,
    Quiz,
    Hints,
    Flashcards,
    ImageDescription,
    /// An activity for a plugin.
    Activity,
    /// The words of a video.
    Words,
    /// What a video's pictures show.
    Pictures,
    Voice,
    Captions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Ai,
    /// AI wrote it and a person changed it.
    AiEdited,
}

/// One line of a lesson's credit, as the signed course document carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeWith {
    pub part: Part,
    pub by: By,
    /// The model's public name. Never the name or address of the author's
    /// connection, which are theirs.
    pub model: String,
}

const MAX_ENTRIES: usize = 40;
const MAX_MODEL: usize = 200;

/// Checks a credit received in someone else's course document.
pub fn validate(credit: &[MadeWith]) -> Result<()> {
    if credit.len() > MAX_ENTRIES
        || credit
            .iter()
            .any(|entry| entry.model.trim().is_empty() || entry.model.chars().count() > MAX_MODEL)
    {
        return Err(Error::Invalid("This AI credit is not valid".into()));
    }
    Ok(())
}

/// Less than this share of the AI's phrases left means the work is the
/// author's own: common wording survives any rewrite.
const KEPT_SHARE: (usize, usize) = (1, 5);

/// Compares what AI wrote with the text as it is now. `before` is the text
/// the author had already, whose phrases are never counted as the AI's.
pub fn compare(machine: &[String], before: &str, now: &str) -> Option<By> {
    let before = words(before);
    let now = words(now);
    let written: Vec<Vec<String>> = machine
        .iter()
        .map(|text| words(text))
        .filter(|words| !words.is_empty())
        .collect();
    let known: HashSet<&[String]> = before.windows(PHRASE).collect();
    let phrases: HashSet<&[String]> = written
        .iter()
        .flat_map(|words| words.windows(PHRASE))
        .filter(|phrase| !known.contains(phrase))
        .collect();
    let unchanged = written.iter().all(|text| holds(&now, text));
    if phrases.is_empty() {
        // Too short to have phrases of its own.
        let own = written.iter().any(|text| !holds(&before, text));
        return (own && unchanged).then_some(By::Ai);
    }
    let present: HashSet<&[String]> = now.windows(PHRASE).collect();
    let kept = phrases.iter().filter(|p| present.contains(*p)).count();
    if kept == phrases.len() && unchanged {
        Some(By::Ai)
    } else if kept * KEPT_SHARE.1 >= phrases.len() * KEPT_SHARE.0 {
        Some(By::AiEdited)
    } else {
        None
    }
}

/// Words in a phrase (letters, in scripts written without spaces).
const PHRASE: usize = 3;

fn holds(text: &[String], part: &[String]) -> bool {
    part.is_empty() || text.windows(part.len()).any(|window| window == part)
}

/// Lower-case words without punctuation or markup. Chinese and Japanese
/// characters count as one word each.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let alone = matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}');
        if alone || !c.is_alphanumeric() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            if alone {
                words.push(c.to_string());
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The words a lesson shows: markup removed, and the strings of a JSON body.
fn readable(content: &str) -> String {
    if let Ok(value @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str(content) {
        return strings(&value).join("\n");
    }
    let mut text = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        let (before, tag) = rest.split_at(start);
        text.push_str(before);
        let markup = tag[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match tag.find('>').filter(|_| markup) {
            Some(end) => rest = &tag[end + 1..],
            None => {
                text.push('<');
                rest = &tag[1..];
            }
        }
    }
    text.push_str(rest);
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Every string in a JSON value, in order.
pub fn strings(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => vec![text.clone()],
        Value::Array(items) => items.iter().flat_map(strings).collect(),
        Value::Object(fields) => fields.values().flat_map(strings).collect(),
        _ => Vec::new(),
    }
}

/// The credit of one lesson in the author's own course: what came with it
/// when it was copied from another course, and what Studio's replies left in
/// it since.
pub fn of_lesson(conn: &Connection, element_id: &str) -> Result<Vec<MadeWith>> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT content_inline, made_with_json FROM course_elements WHERE id=?1",
            [element_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((content, stored)) = row else {
        return Ok(Vec::new());
    };
    let mut credit: Vec<MadeWith> = from_json(stored);
    let Some(content) = content else {
        return Ok(credit);
    };
    let mut statement = conn.prepare(
        "SELECT value FROM studio_documents
          WHERE kind='run' AND json_extract(value,'$.status') IN ('applied','undone')
            AND (json_extract(value,'$.element_id')=?1
                 OR json_extract(value,'$.draft.kept_element_id')=?1)
          ORDER BY json_extract(value,'$.created_at')",
    )?;
    let runs = statement
        .query_map(params![element_id], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for run in runs {
        let run: StudioRun = serde_json::from_str(&run)?;
        if let Some((entry, whole)) = of_run(&run, element_id, &content)? {
            add(&mut credit, entry, whole);
        }
    }
    Ok(credit)
}

/// One run's credit in `content`, and whether it covers the whole part.
fn of_run(run: &StudioRun, element_id: &str, content: &str) -> Result<Option<(MadeWith, bool)>> {
    let Some(step) = run.steps.iter().rev().find(|step| step.output.is_some()) else {
        return Ok(None);
    };
    let output = step.output.as_deref().unwrap_or_default();
    let before = run.original_content.as_deref().unwrap_or_default();
    let model = model_of(step);
    let (part, by) = match &run.draft {
        None => {
            let by = compare(&[readable(output)], &readable(before), &readable(content));
            let whole = words(&readable(output)) == words(&readable(content));
            let by = by.map(|by| if whole { by } else { By::AiEdited });
            return Ok(by.map(|by| {
                let part = Part::Lesson;
                (MadeWith { part, by, model }, whole)
            }));
        }
        Some(meta) => {
            let separate = matches!(meta.kind, DraftKind::Quiz | DraftKind::Activity);
            if separate != (run.element_id != element_id) {
                return Ok(None);
            }
            let machine: Value = serde_json::from_str(output)?;
            let text = strings(&machine);
            match meta.kind {
                // Alt text lives in an attribute, so the markup stays.
                DraftKind::ImageDescription => {
                    (Part::ImageDescription, compare(&text, before, content))
                }
                DraftKind::Quiz => {
                    let by = compare(&text, "", &readable(content));
                    let same = drafts::same_quiz(&machine, content);
                    (
                        Part::Quiz,
                        by.map(|by| if same { by } else { By::AiEdited }),
                    )
                }
                // A plan is never part of a lesson, and a video has its own credit.
                DraftKind::ActivityPlan | DraftKind::VideoScenes => return Ok(None),
                // The sample answers stay in the draft, so only the content counts.
                DraftKind::Activity => {
                    let made = &machine["content"];
                    let now: Value = serde_json::from_str(content).unwrap_or_default();
                    let by = compare(&strings(made), "", &strings(&now).join("\n"));
                    (
                        Part::Activity,
                        by.map(|by| if *made == now { by } else { By::AiEdited }),
                    )
                }
                kind => {
                    let part = match kind {
                        DraftKind::Summary => Part::Summary,
                        DraftKind::Flashcards => Part::Flashcards,
                        _ => Part::Hints,
                    };
                    (part, compare(&text, &readable(before), &readable(content)))
                }
            }
        }
    };
    Ok(by.map(|by| (MadeWith { part, by, model }, false)))
}

/// A run with no model of ours came from an assistant the author connected.
fn model_of(step: &StudioRunStep) -> String {
    match step.connection.endpoint.as_str() {
        "" if step.connection.location == "external" => &step.connection.name,
        _ => &step.connection.model,
    }
    .clone()
}

/// What AI wrote in the scenes of a video made from a lesson. Every draft of
/// the lesson's scenes is compared, whichever of them the author used.
pub(crate) fn of_scenes(
    conn: &Connection,
    element_id: &str,
    scenes: &[Value],
) -> Result<Vec<MadeWith>> {
    let mut statement = conn.prepare(
        "SELECT value FROM studio_documents
          WHERE kind='run' AND json_extract(value,'$.element_id')=?1
            AND json_extract(value,'$.draft.kind')='video_scenes'
          ORDER BY json_extract(value,'$.created_at')",
    )?;
    let runs = statement
        .query_map(params![element_id], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    // Each model's scenes, and the lesson they were drafted from.
    let mut drafted: Vec<(String, String, Vec<Value>)> = Vec::new();
    for run in runs {
        let run: StudioRun = serde_json::from_str(&run)?;
        let Some((step, output)) = run.steps.iter().find_map(|s| Some((s, s.output.as_ref()?)))
        else {
            continue;
        };
        let reply: Value = serde_json::from_str(output)?;
        let lesson = readable(run.original_content.as_deref().unwrap_or_default());
        let scenes = reply["scenes"].as_array().cloned().unwrap_or_default();
        drafted.push((model_of(step), lesson, scenes));
    }
    let mut credit: Vec<MadeWith> = Vec::new();
    for (part, text) in [
        (Part::Words, narration as fn(&Value) -> String),
        (Part::Pictures, shown),
    ] {
        // Who wrote each scene: the newest draft it matches best.
        let written: Vec<Option<(&String, By)>> = scenes
            .iter()
            .map(|scene| {
                let now = text(scene);
                let mut best = None;
                for (model, lesson, scenes) in drafted.iter().rev() {
                    for machine in scenes.iter().map(text) {
                        match compare(std::slice::from_ref(&machine), lesson, &now) {
                            Some(_) if words(&machine) == words(&now) => {
                                return Some((model, By::Ai))
                            }
                            Some(_) if best.is_none() => best = Some((model, By::AiEdited)),
                            _ => {}
                        }
                    }
                }
                best
            })
            .collect();
        for (model, by) in written.iter().flatten() {
            // A line that speaks for the whole video is the model's alone
            // only when every scene is.
            let all = written
                .iter()
                .all(|w| w.is_some_and(|(m, by)| m == *model && by == By::Ai));
            let by = if all { *by } else { By::AiEdited };
            add(
                &mut credit,
                MadeWith {
                    part,
                    by,
                    model: (*model).clone(),
                },
                false,
            );
        }
    }
    Ok(credit)
}

fn narration(scene: &Value) -> String {
    scene["narration"].as_str().unwrap_or_default().to_owned()
}

/// What a picture shows, in an order that does not depend on who wrote it.
/// Not when things appear, which is no one's words.
fn shown(scene: &Value) -> String {
    fn collect(value: &Value, into: &mut Vec<String>) {
        match value {
            Value::String(text) => into.push(text.clone()),
            // 20 and 20.0 are the same bar.
            Value::Number(number) => into.push(number.as_f64().unwrap_or_default().to_string()),
            Value::Array(items) => items.iter().for_each(|item| collect(item, into)),
            Value::Object(fields) => {
                let mut fields: Vec<_> = fields.iter().filter(|(name, _)| *name != "at").collect();
                fields.sort_by_key(|(name, _)| *name);
                fields
                    .into_iter()
                    .for_each(|(_, value)| collect(value, into));
            }
            _ => {}
        }
    }
    let mut parts = Vec::new();
    collect(&scene["picture"], &mut parts);
    parts.join("\n")
}

/// Adds one line, joining it with a line for the same part and model.
fn add(credit: &mut Vec<MadeWith>, entry: MadeWith, whole: bool) {
    match credit
        .iter_mut()
        .find(|known| known.part == entry.part && known.model == entry.model)
    {
        Some(known) if whole || entry.by == By::AiEdited => known.by = entry.by,
        Some(_) => {}
        None => credit.push(entry),
    }
}

/// Reads the `made_with_json` column.
pub fn from_json(json: Option<String>) -> Vec<MadeWith> {
    json.and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Writes the `made_with_json` column: no credit is no value.
pub fn to_json(credit: &[MadeWith]) -> Result<Option<String>> {
    if credit.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string(credit)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(machine: &str, before: &str, now: &str) -> Option<By> {
        compare(&[machine.to_owned()], before, now)
    }

    /// The same paragraph as AI wrote it, lightly edited, and rewritten.
    const TEXTS: [(&str, &str, &str, &str); 9] = [
        ("en", "A sale is not proof that the offer worked. Compare customers who saw it with similar customers who did not.", "A sale is not proof that the offer worked. Always compare buyers who saw it with similar customers who did not.", "Did the discount do anything? Find a group that never heard of it, then look at both."),
        ("hi", "बिक्री बढ़ना इस बात का सबूत नहीं कि ऑफ़र काम कर गया। जिन ग्राहकों ने उसे देखा उनकी तुलना बाकी ग्राहकों से करें।", "बिक्री बढ़ना इस बात का सबूत नहीं कि ऑफ़र काम कर गया। जिन लोगों ने उसे देखा उनकी तुलना दूसरों से करें।", "क्या छूट से फ़ायदा हुआ? एक ऐसा समूह लीजिए जिसे पता ही न था।"),
        ("bn", "বিক্রি বাড়া মানেই অফারটি কাজ করেছে তা নয়। যারা দেখেছেন তাদের সঙ্গে অন্য ক্রেতাদের তুলনা করুন।", "বিক্রি বাড়া মানেই অফারটি কাজ করেছে তা নয়। যারা দেখেছেন তাদের সঙ্গে বাকিদের মেলান।", "ছাড়ে কি লাভ হলো? এমন একটি দল নিন যারা কিছুই জানত না।"),
        ("mr", "विक्री वाढली म्हणजे ऑफर यशस्वी झाली असे नाही. ज्यांनी ती पाहिली त्यांची तुलना इतर ग्राहकांशी करा.", "विक्री वाढली म्हणजे ऑफर यशस्वी झाली असे नाही. ज्यांनी ती पाहिली त्यांची इतरांशी तुलना करा.", "सवलतीचा फायदा झाला का? ज्यांना माहीतच नव्हते असा गट घ्या."),
        ("te", "అమ్మకాలు పెరగడం ఆఫర్ పనిచేసిందనడానికి రుజువు కాదు. దాన్ని చూసిన వారిని మిగతా కొనుగోలుదారులతో పోల్చండి.", "అమ్మకాలు పెరగడం ఆఫర్ పనిచేసిందనడానికి రుజువు కాదు. దాన్ని చూసిన వారిని ఇతరులతో పోల్చి చూడండి.", "తగ్గింపు వల్ల లాభం కలిగిందా? ఏమీ తెలియని ఒక బృందాన్ని తీసుకోండి."),
        ("ur", "فروخت بڑھنا اس بات کا ثبوت نہیں کہ پیشکش کامیاب رہی۔ جن گاہکوں نے اسے دیکھا ان کا موازنہ باقی گاہکوں سے کریں۔", "فروخت بڑھنا اس بات کا ثبوت نہیں کہ پیشکش کامیاب رہی۔ جن لوگوں نے اسے دیکھا ان کا موازنہ دوسروں سے کریں۔", "کیا رعایت سے فائدہ ہوا؟ ایک ایسا گروہ لیں جسے خبر ہی نہ تھی۔"),
        ("zh", "销量上升并不能证明优惠有效。请把看到优惠的顾客与没有看到的同类顾客进行比较。", "销量上升并不能证明优惠有效。应当把看到优惠的顾客与没看到的顾客比较。", "打折到底有没有用？找一群完全不知情的人，再看两边差多少。"),
        ("es", "Que suban las ventas no prueba que la oferta funcionara. Compara a los clientes que la vieron con otros similares.", "Que suban las ventas no prueba que la oferta funcionara. Compara a quienes la vieron con otros clientes.", "¿Sirvió el descuento? Busca un grupo que no supiera nada y mira ambos."),
        ("fr", "Une hausse des ventes ne prouve pas que l’offre a marché. Comparez les clients qui l’ont vue à des clients semblables.", "Une hausse des ventes ne prouve pas que l’offre a marché. Comparez ceux qui l’ont vue à d’autres clients.", "La remise a-t-elle servi ? Prenez un groupe qui n’en savait rien, puis regardez."),
    ];

    #[test]
    fn unchanged_edited_and_rewritten_work_differ_in_every_language() {
        for (language, machine, edited, rewritten) in TEXTS {
            let lesson = |text: &str| format!("# 1\n\n{text}\n");
            assert_eq!(
                by(machine, "", &lesson(machine)),
                Some(By::Ai),
                "{language}"
            );
            assert_eq!(
                by(machine, "", &lesson(edited)),
                Some(By::AiEdited),
                "{language}"
            );
            assert_eq!(by(machine, "", &lesson(rewritten)), None, "{language}");
        }
    }

    #[test]
    fn the_authors_own_words_are_never_credited_to_ai() {
        let lesson = "A budget is a plan for money. Spending more than the plan is a deficit.";
        let summary = "A budget is a plan for money. Spending more than the plan is a deficit.";
        assert_eq!(by(summary, lesson, lesson), None);
        let longer = format!("{summary} Review it every month with the whole team.");
        assert_eq!(by(&longer, lesson, lesson), None);
        assert_eq!(by(&longer, lesson, &longer), Some(By::Ai));
    }

    #[test]
    fn markup_and_case_do_not_hide_what_ai_wrote() {
        let machine = "Costs & benefits are both measured in rupees per month.";
        let saved =
            "<p>Costs &amp; benefits are <strong>both</strong> measured in Rupees per month.</p>";
        assert_eq!(by(machine, "", &readable(saved)), Some(By::Ai));
        assert_eq!(readable("if a < b and c > d"), "if a < b and c > d");
    }

    #[test]
    fn a_credit_from_another_author_is_bounded() {
        let entry = |model: &str| MadeWith {
            part: Part::Lesson,
            by: By::Ai,
            model: model.into(),
        };
        assert!(validate(&[entry("some-model")]).is_ok());
        assert!(validate(&[entry(" ")]).is_err());
        assert!(validate(&[entry(&"m".repeat(MAX_MODEL + 1))]).is_err());
        assert!(validate(&vec![entry("m"); MAX_ENTRIES + 1]).is_err());
    }
}
