//! Studio drafts: small machine-made pieces an author asks for while editing
//! a lesson or practice quiz (summary with key terms, quiz, three-step hint
//! ladder, flashcards).
//!
//! A draft is made only when the author asks, with the author's own
//! connection, and never for a learner: every entry point checks that the
//! profile's holder wrote the course. The host adds the age rules and the
//! attempt gate (`ai_access`) around [`prepare`], [`begin_send`] and
//! [`record_reply`]. For a plugin activity ([`Brief::Write`]) it also runs
//! the plugin's own grader on a reply, before [`record_reply`] and [`keep`].
//!
//! A draft is a [`StudioRun`] with [`StudioRun::draft`] set, stored with the
//! other runs. Its one step holds the connection it goes to, the
//! instructions, and (once answered) the validated reply; its `context` is
//! exactly what leaves the device, built by the kind's one payload function.
//! Its identifier is the hash of the element, item, payload, kind, and the
//! connection's endpoint and model, so asking again with the same input and
//! model finds the stored draft instead of making a second request. Each
//! profile has its own database, so nothing is shared across profiles.
//!
//! Lifecycle: `prepared` (destination and payload visible, nothing sent) →
//! `review` (a reply that passed local validation, labelled machine-made)
//! or `failed` (nothing kept, the lesson untouched) → `applied` by [`keep`]
//! (Keep or Edit; the draft becomes ordinary course content, reviewed).
//! [`discard`] deletes the draft. A course with a draft in `review` cannot
//! be published ([`unreviewed`]).

mod activity;
pub use activity::{prepare_activity, second_try, ActivityPlugin, Brief};

mod image;
pub use image::{image_description_payload, LessonImage};

mod kinds;
mod practice;
mod scenes;

pub(crate) use kinds::same_quiz;

pub use practice::{practice_release, reviewed_practice_items, PracticeRelease};

pub use kinds::{
    hint_ladder_payload, lesson_payload, DraftLabels, DraftSource, Flashcard, Flashcards,
    HintLadder, Kept, KeyTerm, Quiz, QuizQuestion, Summary, HINT_STEPS,
};

use alexandria_ai::ChatRequest;
use alexandria_learning_contracts::model_tasks::TaskRequest;
use rusqlite::{params, Connection};
use serde_json::Value;

use crate::model::{
    bounded, DraftKind, DraftMeta, StudioConnection, StudioDocument, StudioRun, StudioRunStep,
};
use crate::store::{self, authoring_target, fingerprint, AuthoringTarget};
use crate::{Error, Result};

/// Most output tokens a draft request asks for.
const MAX_OUTPUT_TOKENS: u32 = 2_048;
/// An activity carries its tests and two sample answers, a video its scenes.
const MAX_LONG_TOKENS: u32 = 8_192;
/// Largest lesson or quiz a draft request reads or writes.
const MAX_LESSON_BYTES: usize = 128_000;
// Leave room in the Studio run for its review image and the undo snapshot.
const MAX_IMAGE_LESSON_BYTES: usize = 950_000;
fn lesson_limit(kind: DraftKind) -> usize {
    if kind == DraftKind::ImageDescription {
        MAX_IMAGE_LESSON_BYTES
    } else {
        MAX_LESSON_BYTES
    }
}

/// What a failed draft says. The reply itself is not kept.
const DISCARDED: &str =
    "The reply did not match the draft format, so it was discarded. The lesson is unchanged.";

pub use kinds::lesson_payload as summary_payload;

/// Local image choices for a saved lesson authored by this profile.
pub fn lesson_images(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
) -> Result<Vec<LessonImage>> {
    let target = authoring_target(conn, course_id, element_id)?;
    let body = target.content.as_deref().unwrap_or_default();
    bounded(body, MAX_IMAGE_LESSON_BYTES, "Lesson")?;
    Ok(image::choices(body))
}

/// Prepares a whole-lesson draft.
pub fn prepare(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    kind: DraftKind,
    connection_id: &str,
) -> Result<StudioDocument<StudioRun>> {
    prepare_for_item(conn, course_id, element_id, kind, None, connection_id, None)
}

/// Stores a draft request, nothing sent: the connection it goes to, the
/// instructions, and the payload. Returns the stored draft instead when one
/// exists for the same kind, element/item, input and connection endpoint and
/// model; a draft kept earlier and then undone goes back to review. The caller
/// has checked that the course is the profile holder's and may use the
/// connection.
pub fn prepare_for_item(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    kind: DraftKind,
    item: Option<&str>,
    connection_id: &str,
    image_index: Option<usize>,
) -> Result<StudioDocument<StudioRun>> {
    let target = authoring_target(conn, course_id, element_id)?;
    if let Some(content) = target.content.as_deref() {
        bounded(content, lesson_limit(kind), "Lesson")?;
    }
    let source = DraftSource {
        title: &target.title,
        element_type: &target.kind,
        content: target.content.as_deref(),
        item,
        image_index,
    };
    let payload = kind.source(&source)?;
    let connection = text_connection(conn, connection_id)?;
    if kind == DraftKind::ImageDescription && !connection.supports_images {
        return Err(Error::Unavailable(
            "This connection does not accept images".into(),
        ));
    }
    let context = serde_json::to_string(&payload)?;
    store_request(
        conn,
        Ask {
            course_id,
            element_id,
            target,
            context,
            connection,
            meta: DraftMeta::new(kind, item, image_index, None),
        },
    )
}

fn text_connection(conn: &Connection, connection_id: &str) -> Result<StudioConnection> {
    let connection = store::connection(conn, connection_id)?.value;
    crate::provider::connection(&connection)?;
    if connection.capability != "text" {
        return Err(Error::Unavailable("Choose an enabled text model".into()));
    }
    Ok(connection)
}

/// A checked request: what leaves the device, and where it goes.
struct Ask<'a> {
    course_id: &'a str,
    element_id: &'a str,
    target: AuthoringTarget,
    context: String,
    connection: StudioConnection,
    meta: DraftMeta,
}

/// Stores a request, or returns the draft already stored for the same one.
fn store_request(conn: &Connection, ask: Ask<'_>) -> Result<StudioDocument<StudioRun>> {
    let Ask {
        course_id,
        element_id,
        target,
        context,
        connection,
        meta,
    } = ask;
    let (kind, image_index, item) = (meta.kind, meta.image_index, meta.item.as_deref());
    let key = if let Some(index) = image_index {
        if kind != DraftKind::ImageDescription {
            return Err(Error::Invalid("Choose an image description draft".into()));
        }
        let key = serde_json::to_string(&(
            "draft",
            kind,
            &context,
            &connection.id,
            &connection.endpoint,
            &connection.model,
        ))?;

        serde_json::to_string(&(
            key,
            course_id,
            element_id,
            index,
            connection.protocol,
            connection.auth,
            &connection.location,
        ))?
    } else {
        serde_json::to_string(&(
            "draft",
            element_id,
            kind,
            item,
            &context,
            &connection.id,
            &connection.endpoint,
            &connection.model,
        ))?
    };
    let id = blake3::hash(key.as_bytes()).to_hex().to_string();
    // Summaries saved before item-specific drafts used a payload-only key.
    // Resume those reviews only for the lesson that owns them.
    let mut stored = store::get::<StudioRun>(conn, "run", &id)?;
    if stored.is_none() && kind == DraftKind::Summary {
        let previous_key = serde_json::to_vec(&(
            "draft",
            kind,
            &context,
            &connection.id,
            &connection.endpoint,
            &connection.model,
        ))?;
        let previous_id = blake3::hash(&previous_key).to_hex();
        stored = store::get::<StudioRun>(conn, "run", previous_id.as_str())?
            .filter(|doc| doc.value.course_id == course_id && doc.value.element_id == element_id);
    }
    if let Some(mut stored) = stored {
        if !matches!(stored.value.status.as_str(), "applied" | "undone") {
            if image_index.is_some() && stored.value.target_fingerprint != fingerprint(&target)? {
                stored.value.original_content = target.content.clone();
                stored.value.target_fingerprint = fingerprint(&target)?;
                return store::put(conn, "run", &id, stored.revision, &stored.value);
            }
            return Ok(stored);
        }
        // Keeping a quiz creates a sibling and keeping hints leaves the source
        // question intact. In both cases the same request can find an applied run.
        if stored.value.status == "applied" {
            let still_applied = if let Some(created_id) = stored
                .value
                .draft
                .as_ref()
                .and_then(|meta| meta.kept_element_id.as_deref())
            {
                conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM course_elements e JOIN course_chapters c ON c.id=e.chapter_id WHERE e.id=?1 AND c.course_id=?2)",
                    params![created_id, course_id],
                    |row| row.get::<_, bool>(0),
                )?
            } else {
                Some(fingerprint(&target)?) == stored.value.applied_fingerprint
            };
            if still_applied {
                return Ok(stored);
            }
        }
        stored.value.status = "review".into();
        stored.value.applied_fingerprint = None;
        stored.value.target_fingerprint = fingerprint(&target)?;
        stored.value.original_content = target.content;
        stored.value.draft = Some(meta);
        return store::put(conn, "run", &stored.id, stored.revision, &stored.value);
    }
    let run = StudioRun {
        id: id.clone(),
        course_id: course_id.into(),
        element_id: element_id.into(),
        workflow_name: String::new(),
        workflow_revision: 0,
        target_fingerprint: fingerprint(&target)?,
        original_content: target.content,
        context,
        status: "prepared".into(),
        steps: vec![StudioRunStep {
            role: "draft".into(),
            connection,
            effective_prompt: kind.instructions().into(),
            output: None,
        }],
        error: None,
        created_at: chrono::Utc::now().to_rfc3339(),
        applied_fingerprint: None,
        draft: Some(meta),
    };
    store::put(conn, "run", &id, 0, &run)
}

/// The one request a draft makes, and where it goes.
#[derive(Debug)]
pub struct Sending {
    pub draft: StudioDocument<StudioRun>,
    /// The connection as it is saved now, unchanged since the request was
    /// prepared.
    pub connection: StudioConnection,
    pub key: Option<String>,
    pub request: TaskRequest<ChatRequest>,
}

/// The request for a prepared or failed draft. Refuses when the connection
/// changed or was disabled since it was shown, or the target element changed.
pub fn begin_send(conn: &Connection, id: &str, expected: i64) -> Result<Sending> {
    let draft = store::run(conn, id)?;
    let Some(meta) = &draft.value.draft else {
        return Err(Error::Invalid("Not a draft".into()));
    };
    if draft.revision != expected || !matches!(draft.value.status.as_str(), "prepared" | "failed") {
        return Err(Error::Conflict);
    }
    let target = authoring_target(conn, &draft.value.course_id, &draft.value.element_id)?;
    if fingerprint(&target)? != draft.value.target_fingerprint {
        return Err(Error::Conflict);
    }
    let shown = &draft.value.steps[0].connection;
    let connection = store::connection(conn, &shown.id)?.value;
    if !connection.enabled
        || connection.protocol != shown.protocol
        || connection.auth != shown.auth
        || (meta.kind == DraftKind::ImageDescription && !connection.supports_images)
        || connection.endpoint != shown.endpoint
        || connection.model != shown.model
        || connection.location != shown.location
    {
        return Err(Error::Unavailable(
            "The connection changed or is disabled. Ask for the draft again".into(),
        ));
    }
    crate::provider::connection(&connection)?;
    let mut request = crate::provider::request(
        &connection,
        &draft.value.steps[0].effective_prompt,
        &draft.value.context,
    );
    if meta.kind == DraftKind::ImageDescription {
        let payload: Value = serde_json::from_str(&draft.value.context)?;
        let png = payload["image"]
            .as_str()
            .and_then(|s| s.strip_prefix("data:image/png;base64,"))
            .ok_or(Error::Conflict)?;
        let message = request.messages.last_mut().ok_or(Error::Conflict)?;
        message.content = payload["nearby_text"]
            .as_str()
            .ok_or(Error::Conflict)?
            .to_owned();
        message.image_png = Some(png.to_owned());
    }
    request.max_output_tokens = match meta.kind {
        DraftKind::Activity | DraftKind::VideoScenes => MAX_LONG_TOKENS,
        _ => MAX_OUTPUT_TOKENS,
    };
    request.output_schema = Some(meta.schema()?);
    Ok(Sending {
        key: store::secret(conn, &connection.id)?,
        connection,
        request: meta.kind.task().request(request),
        draft,
    })
}

/// Records a reply: kept for review when it passes the kind's validation,
/// discarded (the draft marked failed, the lesson untouched) when not.
pub fn record_reply(
    conn: &Connection,
    id: &str,
    expected: i64,
    reply: &str,
) -> Result<StudioDocument<StudioRun>> {
    let tx = conn.unchecked_transaction()?;
    let mut draft = sendable(&tx, id, expected)?;
    let meta = draft.value.draft.as_ref().ok_or(Error::Conflict)?;
    match meta.validate(reply) {
        Ok(value) => {
            draft.value.steps[0].output = Some(value.to_string());
            draft.value.status = "review".into();
            draft.value.error = None;
        }
        Err(_) => {
            draft.value.steps[0].output = None;
            draft.value.status = "failed".into();
            draft.value.error = Some(DISCARDED.into());
        }
    }
    let saved = store::put(&tx, "run", id, expected, &draft.value)?;
    tx.commit()?;
    Ok(saved)
}

/// Records a request that failed before any reply arrived.
pub fn record_failure(
    conn: &Connection,
    id: &str,
    expected: i64,
    error: &str,
) -> Result<StudioDocument<StudioRun>> {
    let tx = conn.unchecked_transaction()?;
    let mut draft = sendable(&tx, id, expected)?;
    draft.value.status = "failed".into();
    draft.value.error = Some(error.chars().take(500).collect());
    let saved = store::put(&tx, "run", id, expected, &draft.value)?;
    tx.commit()?;
    Ok(saved)
}

fn sendable(conn: &Connection, id: &str, expected: i64) -> Result<StudioDocument<StudioRun>> {
    let draft = store::run(conn, id)?;
    if draft.value.draft.is_none()
        || draft.revision != expected
        || !matches!(draft.value.status.as_str(), "prepared" | "failed")
    {
        return Err(Error::Conflict);
    }
    Ok(draft)
}

/// Keep (the reply as it is) or Edit (the author's version, passed as the
/// same JSON shape): validated like a reply, written into the course, and
/// marked reviewed. Refuses when the target element changed since the draft
/// was asked for.
pub fn keep(
    conn: &Connection,
    id: &str,
    expected: i64,
    text: &str,
    labels: &DraftLabels,
) -> Result<StudioDocument<StudioRun>> {
    let tx = conn.unchecked_transaction()?;
    let mut draft = store::run(&tx, id)?;
    let Some(meta) = draft.value.draft.clone() else {
        return Err(Error::Invalid("Not a draft".into()));
    };
    if draft.revision != expected || draft.value.status != "review" {
        return Err(Error::Conflict);
    }
    let target = authoring_target(&tx, &draft.value.course_id, &draft.value.element_id)?;
    if fingerprint(&target)? != draft.value.target_fingerprint {
        return Err(Error::Conflict);
    }
    let value = meta.validate(text)?;
    let machine = draft.value.steps[0]
        .output
        .as_deref()
        .map(serde_json::from_str::<Value>)
        .transpose()?;
    let source = DraftSource {
        title: &target.title,
        element_type: &target.kind,
        content: target.content.as_deref(),
        item: meta.item.as_deref(),
        image_index: meta.image_index,
    };
    let kept = meta.apply_to(&source, &value, labels)?;
    let (applied_fingerprint, kept_element_id) = match kept {
        Kept::InPlace(updated) => {
            bounded(&updated, lesson_limit(meta.kind), "Lesson")?;
            tx.execute(
                "UPDATE course_elements SET content_inline=?1,content_cid=NULL WHERE id=?2",
                params![updated, draft.value.element_id],
            )?;
            (
                fingerprint(&AuthoringTarget {
                    title: target.title,
                    content: Some(updated),
                    kind: target.kind,
                })?,
                None,
            )
        }
        Kept::NewElement {
            element_type,
            title,
            content,
            plugin,
        } => {
            bounded(&content, MAX_LESSON_BYTES, "Assessment")?;
            let (chapter_id, position): (String, i64) = tx.query_row(
                "SELECT chapter_id, position FROM course_elements WHERE id=?1",
                [&draft.value.element_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            tx.execute(
                "UPDATE course_elements SET position = position + 1 WHERE chapter_id=?1 AND position > ?2",
                params![chapter_id, position],
            )?;
            let new_id = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![new_id, chapter_id, title, element_type, content, position + 1],
            )?;
            if let Some(plugin) = plugin {
                let practice = meta.brief.as_ref().is_some_and(Brief::practice);
                tx.execute(
                    "UPDATE course_elements SET plugin_id=?1, plugin_min_version=?2, practice=?3 WHERE id=?4",
                    params![plugin.plugin_id, plugin.min_version, practice, new_id],
                )?;
            }
            (
                fingerprint(&AuthoringTarget {
                    title,
                    content: Some(content),
                    kind: element_type.into(),
                })?,
                Some(new_id),
            )
        }
    };
    tx.execute(
        "UPDATE courses SET status='draft',updated_at=datetime('now') WHERE id=?1",
        [&draft.value.course_id],
    )?;
    draft.value.status = "applied".into();
    draft.value.applied_fingerprint = Some(applied_fingerprint);
    let edited = machine.as_ref() != Some(&value);
    draft.value.draft = Some(DraftMeta {
        kind: meta.kind,
        reviewed: true,
        edited,
        reviewed_output: edited.then_some(value),
        item: meta.item,
        image_index: meta.image_index,
        kept_element_id,
        brief: meta.brief,
    });
    let saved = store::put(&tx, "run", id, expected, &draft.value)?;
    tx.commit()?;
    Ok(saved)
}

/// Discards a draft: it is deleted and nothing reaches the course. A kept
/// draft is undone instead (`store::undo_run`).
pub fn discard(conn: &Connection, id: &str, expected: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let draft = store::run(&tx, id)?;
    if draft.value.draft.is_none() {
        return Err(Error::Invalid("Not a draft".into()));
    }
    if draft.revision != expected || draft.value.status == "applied" {
        return Err(Error::Conflict);
    }
    tx.execute(
        "DELETE FROM studio_documents WHERE kind='run' AND id=?1",
        [id],
    )?;
    tx.commit()?;
    Ok(())
}

/// The author's drafts for a course, newest first. Scenes are reviewed in
/// their video and not here.
pub fn list(conn: &Connection, course_id: &str) -> Result<Vec<StudioDocument<StudioRun>>> {
    store::owns_course(conn, course_id)?;
    let mut stmt = conn.prepare(
        "SELECT id FROM studio_documents
          WHERE kind='run' AND json_extract(value,'$.course_id')=?1
            AND json_extract(value,'$.draft') IS NOT NULL
            AND json_extract(value,'$.draft.kind')<>'video_scenes'
          ORDER BY rowid DESC LIMIT 200",
    )?;
    let ids = stmt
        .query_map([course_id], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    ids.iter().map(|id| store::run(conn, id)).collect()
}

/// The titles of the lessons or quizzes in `course_id` with machine-made text
/// still waiting for review. Publishing refuses while there are any. A plan
/// and a video's scenes are not text in the course, so they never hold
/// publishing back.
pub fn unreviewed(conn: &Connection, course_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT e.title FROM studio_documents d
           JOIN course_elements e ON e.id = json_extract(d.value,'$.element_id')
          WHERE d.kind='run' AND json_extract(d.value,'$.course_id')=?1
            AND json_extract(d.value,'$.draft') IS NOT NULL
            AND json_extract(d.value,'$.status')='review'
            AND json_extract(d.value,'$.draft.kind') NOT IN ('activity_plan','video_scenes')
          ORDER BY e.title",
    )?;
    let titles = stmt
        .query_map([course_id], |row| row.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(titles)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    const PNG: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/red-pixel.txt"
    ));

    #[test]
    fn image_payload_contains_only_the_selected_pixels_and_adjacent_text() {
        let png = PNG.trim();
        let html = format!(
            r#"<p>Private opening</p><img src="https://private.example/other"><figure><img src="{png}" title="private label"><figcaption>A lever</figcaption></figure><p>Private ending</p>"#
        );
        let payload = image_description_payload(&html, 1).unwrap();
        let image = payload["image"].as_str().unwrap();
        use base64::{engine::general_purpose::STANDARD, Engine};
        let bytes = STANDARD
            .decode(image.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        assert!(!bytes
            .windows(b"Private fixture metadata".len())
            .any(|s| s == b"Private fixture metadata"));
        let pixel = ::image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(pixel.dimensions(), (1, 1));
        assert_eq!(pixel.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(payload, json!({"image":image, "nearby_text":"A lever"}));
        assert!(image_description_payload(&html, 0).is_err());
    }

    #[test]
    fn a_neighbor_that_contains_another_embedded_image_cannot_forward_its_bytes_as_text() {
        let png = PNG.trim();
        let lesson = format!(r#"![another image]({png})<img src="{png}"><p>Selected caption</p>"#);
        let payload = image_description_payload(&lesson, 0).unwrap();
        assert_eq!(payload["nearby_text"], "Selected caption");
    }

    #[test]
    fn markdown_image_selection_ignores_examples_and_keeps_an_accessible_image() {
        let png = PNG.trim();
        let lesson = format!("Private opening.\n\n`![example]({png})`\n\nA lever: ![old]({png}) for lifting.\n\nPrivate ending.");
        let choices = image::choices(&lesson);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].alt, "old");
        let payload = image_description_payload(&lesson, choices[0].index).unwrap();
        assert_eq!(payload["nearby_text"], "A lever:\nfor lifting.");
        let kept = image::set_alt(&lesson, choices[0].index, "A red lever").unwrap();
        assert!(kept.contains("alt=\"A red lever\""));
        assert!(kept.contains(&format!("`![example]({png})`")));
    }

    use super::*;

    #[test]
    fn the_lesson_payload_carries_the_lesson_title_and_text_only() {
        let payload = lesson_payload("Fractions", "A fraction is part of a whole.");
        let mut fields: Vec<_> = payload.as_object().unwrap().keys().cloned().collect();
        fields.sort();
        assert_eq!(fields, ["lesson_text", "lesson_title"]);
        assert_eq!(payload["lesson_title"], "Fractions");
        assert_eq!(payload["lesson_text"], "A fraction is part of a whole.");
    }

    #[test]
    fn the_hint_ladder_payload_carries_only_the_question_options_and_correct_options() {
        let options = vec!["GET".into(), "DELETE".into(), "PUT".into()];
        let correct = vec!["GET".into()];
        let payload = hint_ladder_payload("Which HTTP verb reads a resource?", &options, &correct);
        let mut fields: Vec<_> = payload.as_object().unwrap().keys().cloned().collect();
        fields.sort();
        assert_eq!(fields, ["correct_options", "options", "question"]);
        assert_eq!(payload["question"], "Which HTTP verb reads a resource?");
        assert_eq!(payload["options"], json!(["GET", "DELETE", "PUT"]));
        assert_eq!(payload["correct_options"], json!(["GET"]));
    }

    const GOOD_SUMMARY: &str = r#"{"summary":" A fraction names part of a whole. ","key_terms":[{"term":"Numerator","definition":"The parts taken."},{"term":"Denominator","definition":"The parts in the whole."}]}"#;
    const GOOD_QUIZ: &str = r#"{"questions":[{"question":" What does the denominator name? ","options":[" Parts taken "," Parts in the whole "," The remainder "],"correct_index":1}]}"#;
    const GOOD_HINTS: &str = r#"{"hints":[" Think about the bottom number. "," Compare it to cutting a pie into equal slices. "," It counts how many equal slices make one whole. "]}"#;
    const GOOD_CARDS: &str = r#"{"cards":[{"front":" Numerator ","back":" The number of parts taken. "},{"front":" Denominator ","back":" The number of equal parts in one whole. "}]}"#;

    #[test]
    fn a_reply_in_the_summary_shape_is_accepted_and_trimmed() {
        let value = DraftKind::Summary.validate(GOOD_SUMMARY).unwrap();
        assert_eq!(value["summary"], "A fraction names part of a whole.");
        assert_eq!(value["key_terms"][1]["term"], "Denominator");
        let fenced = format!("```json\n{GOOD_SUMMARY}\n```");
        assert_eq!(DraftKind::Summary.validate(&fenced).unwrap(), value);
    }

    #[test]
    fn a_reply_that_breaks_the_summary_shape_is_rejected() {
        let term = |t: &str, d: &str| json!({"term": t, "definition": d});
        let cases = [
            "not json".to_string(),
            "[]".into(),
            json!({"summary": "s"}).to_string(),
            json!({"summary": "", "key_terms": [term("a", "b")]}).to_string(),
            json!({"summary": "s", "key_terms": []}).to_string(),
            json!({"summary": "s", "key_terms": [term("", "b")]}).to_string(),
            json!({"summary": "s", "key_terms": [term("a", " ")]}).to_string(),
            json!({"summary": "s", "key_terms": [term("a\nb", "c")]}).to_string(),
            json!({"summary": "s", "key_terms": [term("A", "x"), term("a", "y")]}).to_string(),
            json!({"summary": "s", "key_terms": [term("a", "b")], "extra": 1}).to_string(),
            json!({"summary": "s", "key_terms": (0..13).map(|i| term(&i.to_string(), "d")).collect::<Vec<_>>()}).to_string(),
            json!({"summary": "x".repeat(4_001), "key_terms": [term("a", "b")]}).to_string(),
        ];
        for case in cases {
            assert!(
                matches!(DraftKind::Summary.validate(&case), Err(Error::Invalid(_))),
                "accepted {case}"
            );
        }
    }

    #[test]
    fn quiz_validation_accepts_trimmed_questions_and_rejects_broken_shapes() {
        let value = DraftKind::Quiz.validate(GOOD_QUIZ).unwrap();
        assert_eq!(
            value["questions"][0]["question"],
            "What does the denominator name?"
        );
        assert_eq!(value["questions"][0]["options"][1], "Parts in the whole");
        assert_eq!(value["questions"][0]["correct_index"], 1);
        let fenced = format!("```json\n{GOOD_QUIZ}\n```");
        assert_eq!(DraftKind::Quiz.validate(&fenced).unwrap(), value);

        let q = |prompt: &str, options: Vec<&str>, idx: usize| json!({"question": prompt, "options": options, "correct_index": idx});
        let bad_cases = [
            "not json".to_string(),
            json!({"questions": []}).to_string(),
            json!({"questions": [q("", vec!["A", "B"], 0)]}).to_string(),
            json!({"questions": [q("Q?", vec!["Only one"], 0)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A", "B"], 2)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A", "a"], 0)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A", " "], 0)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A\nB", "C"], 0)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A", "B"], 0), q("q?", vec!["C", "D"], 1)]}).to_string(),
            json!({"questions": [q("Q?", vec!["A", "B"], 0)], "extra": true}).to_string(),
            json!({"questions": (0..11).map(|i| q(&format!("Q{i}?"), vec!["A", "B"], 0)).collect::<Vec<_>>()}).to_string(),
            json!({"questions": [q("Q?", vec!["1", "2", "3", "4", "5", "6", "7"], 0)]}).to_string(),
        ];
        for case in bad_cases {
            assert!(
                matches!(DraftKind::Quiz.validate(&case), Err(Error::Invalid(_))),
                "accepted {case}"
            );
        }
    }

    #[test]
    fn hint_ladder_validation_requires_exactly_three_distinct_hints() {
        let value = DraftKind::HintLadder.validate(GOOD_HINTS).unwrap();
        assert_eq!(value["hints"][0], "Think about the bottom number.");
        assert_eq!(value["hints"].as_array().unwrap().len(), HINT_STEPS);
        let fenced = format!("```\n{GOOD_HINTS}\n```");
        assert_eq!(DraftKind::HintLadder.validate(&fenced).unwrap(), value);

        let bad_cases = [
            "not json".to_string(),
            json!({"hints": []}).to_string(),
            json!({"hints": ["One", "Two"]}).to_string(),
            json!({"hints": ["One", "Two", "Three", "Four"]}).to_string(),
            json!({"hints": ["One", "", "Three"]}).to_string(),
            json!({"hints": ["One", "two\nline", "Three"]}).to_string(),
            json!({"hints": ["Same", "same", "Three"]}).to_string(),
            json!({"hints": ["One", "Two", "Three"], "extra": 1}).to_string(),
        ];
        for case in bad_cases {
            assert!(
                matches!(
                    DraftKind::HintLadder.validate(&case),
                    Err(Error::Invalid(_))
                ),
                "accepted {case}"
            );
        }
    }

    #[test]
    fn flashcards_validation_accepts_valid_cards_and_rejects_empty_or_duplicate_cards() {
        let value = DraftKind::Flashcards.validate(GOOD_CARDS).unwrap();
        assert_eq!(value["cards"][0]["front"], "Numerator");
        assert_eq!(value["cards"][0]["back"], "The number of parts taken.");

        let card = |f: &str, b: &str| json!({"front": f, "back": b});
        let bad_cases = [
            "not json".to_string(),
            json!({"cards": []}).to_string(),
            json!({"cards": [card("", "answer")]}).to_string(),
            json!({"cards": [card("prompt", " ")]}).to_string(),
            json!({"cards": [card("a\nb", "answer")]}).to_string(),
            json!({"cards": [card("a", "b\nc")]}).to_string(),
            json!({"cards": [card("Front", "1"), card("front", "2")]}).to_string(),
            json!({"cards": [card("a", "b")], "extra": 1}).to_string(),
            json!({"cards": (0..21).map(|i| card(&format!("F{i}"), "B")).collect::<Vec<_>>()})
                .to_string(),
        ];
        for case in bad_cases {
            assert!(
                matches!(
                    DraftKind::Flashcards.validate(&case),
                    Err(Error::Invalid(_))
                ),
                "accepted {case}"
            );
        }
    }

    fn assert_strict_schema(schema: &Value) {
        if let Some(obj) = schema.as_object() {
            if obj.get("type").and_then(Value::as_str) == Some("object") {
                assert_eq!(obj.get("additionalProperties"), Some(&json!(false)));
                let props = obj["properties"].as_object().unwrap();
                let required: std::collections::HashSet<&str> = obj["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect();
                let prop_keys: std::collections::HashSet<&str> =
                    props.keys().map(String::as_str).collect();
                assert_eq!(required, prop_keys);
                for value in props.values() {
                    assert_strict_schema(value);
                }
            }
            if let Some(items) = obj.get("items") {
                assert_strict_schema(items);
            }
        }
    }

    #[test]
    fn every_draft_schema_is_strict_and_matches_its_validator() {
        for (kind, expected_name) in [
            (DraftKind::Summary, "lesson_summary"),
            (DraftKind::Quiz, "lesson_quiz"),
            (DraftKind::HintLadder, "hint_ladder"),
            (DraftKind::Flashcards, "lesson_flashcards"),
        ] {
            let schema = kind.schema().unwrap();
            assert_eq!(schema.name, expected_name);
            assert_strict_schema(&schema.schema);
        }
    }

    #[test]
    fn kept_summary_quiz_hints_and_flashcards_become_ordinary_course_content() {
        let text_source = DraftSource {
            title: "Fractions",
            element_type: "text",
            content: Some("Intro.\n\n"),
            item: None,
            image_index: None,
        };
        let summary = DraftKind::Summary.validate(GOOD_SUMMARY).unwrap();
        let Kept::InPlace(lesson) = DraftKind::Summary
            .apply_to(&text_source, &summary, &DraftLabels::default())
            .unwrap()
        else {
            panic!("summary should apply in place");
        };
        assert_eq!(
            lesson,
            "Intro.\n\n## Summary\n\nA fraction names part of a whole.\n\n### Key terms\n\n- **Numerator**: The parts taken.\n- **Denominator**: The parts in the whole.\n"
        );

        let quiz = DraftKind::Quiz.validate(GOOD_QUIZ).unwrap();
        let Kept::NewElement {
            element_type,
            title,
            content,
            ..
        } = DraftKind::Quiz
            .apply_to(&text_source, &quiz, &DraftLabels::default())
            .unwrap()
        else {
            panic!("quiz should create a new element");
        };
        assert_eq!(element_type, "quiz");
        assert_eq!(title, "Fractions quiz");
        let parsed_quiz: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            parsed_quiz["questions"][0],
            json!({
                "id": "q1",
                "question": "What does the denominator name?",
                "options": ["Parts taken", "Parts in the whole", "The remainder"],
                "correct_index": 1,
                "points": 1,
                "prompt": "What does the denominator name?",
                "type": "single_choice",
                "correct_indices": [1],
            })
        );

        let quiz_source = DraftSource {
            title: "Fractions quiz",
            element_type: "quiz",
            content: Some(&content),
            item: Some("q1"),
            image_index: None,
        };
        let hints = DraftKind::HintLadder.validate(GOOD_HINTS).unwrap();
        let Kept::InPlace(updated_quiz) = DraftKind::HintLadder
            .apply_to(&quiz_source, &hints, &DraftLabels::default())
            .unwrap()
        else {
            panic!("hint ladder should apply in place");
        };
        let parsed_with_hints: Value = serde_json::from_str(&updated_quiz).unwrap();
        assert_eq!(
            parsed_with_hints["questions"][0]["hints"],
            json!([
                "Think about the bottom number.",
                "Compare it to cutting a pie into equal slices.",
                "It counts how many equal slices make one whole."
            ])
        );
        assert_eq!(
            parsed_with_hints["questions"][0]["correct_indices"],
            json!([1])
        );

        let cards = DraftKind::Flashcards.validate(GOOD_CARDS).unwrap();
        let Kept::InPlace(with_cards) = DraftKind::Flashcards
            .apply_to(&text_source, &cards, &DraftLabels::default())
            .unwrap()
        else {
            panic!("flashcards should apply in place");
        };
        assert!(with_cards.contains("<h2>Flashcards</h2>"));
        assert!(with_cards.contains("<details>\n<summary>Numerator</summary>\n<p>The number of parts taken.</p>\n</details>"));
    }

    #[test]
    fn flashcards_escape_html_and_reject_invalid_headings() {
        let source = DraftSource {
            title: "HTML",
            element_type: "text",
            content: Some("Intro."),
            item: None,
            image_index: None,
        };
        let cards = DraftKind::Flashcards
            .validate(r#"{"cards":[{"front":"<script>","back":"A & \"B\""}]}"#)
            .unwrap();
        let Kept::InPlace(lesson) = DraftKind::Flashcards
            .apply_to(&source, &cards, &DraftLabels::default())
            .unwrap()
        else {
            panic!("expected in-place");
        };
        assert!(lesson.contains("<summary>&lt;script&gt;</summary>"));
        assert!(lesson.contains("<p>A &amp; &quot;B&quot;</p>"));
        let bad = DraftLabels {
            flashcards_heading: "Two\nlines".into(),
            ..DraftLabels::default()
        };
        assert!(DraftKind::Flashcards
            .apply_to(&source, &cards, &bad)
            .is_err());
    }
}
