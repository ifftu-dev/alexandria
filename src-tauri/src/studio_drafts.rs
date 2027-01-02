//! Studio drafts in the app: the age rules and the attempt gate around
//! `alexandria_studio::drafts`, whose lifecycle they wrap.
//!
//! A draft request is AI assistance for an author. It runs only when the
//! author asks: [`prepare_for_item`] stores the request with its destination and
//! payload, nothing sent; [`begin_send`] hands the host the one request to
//! make; [`record_reply`] keeps the reply only if it passes local
//! validation. Each phase refuses during an assessment attempt or interview
//! check ([`Surface::StudioRun`], not flagged), and each send asks
//! [`may_send`]: under 13 no hosted connection is reached, 13 to 17 needs the
//! guardian's approval for that endpoint. Drafts are never made for a
//! learner: the course must be the profile holder's own.

use alexandria_studio::access::run_error;
use alexandria_studio::drafts::{self, Sending};
use alexandria_studio::model::{DraftKind, StudioDocument, StudioRun};
use alexandria_studio::store;
use rusqlite::Connection;

use crate::ai_access::{may_send, no_attempt_in_progress, Destination, Surface};

/// Prepares a whole-lesson draft using the author's selected connection.
#[cfg(test)]
pub fn prepare(
    db: &Connection,
    course_id: &str,
    element_id: &str,
    kind: DraftKind,
    connection_id: &str,
    image_index: Option<usize>,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    prepare_for_item(
        db,
        course_id,
        element_id,
        kind,
        None,
        connection_id,
        image_index,
    )
}

/// Stores a draft request for `element_id` (and optional `item`, such as a
/// question id for a hint ladder) to `connection_id`, or returns the stored
/// draft for the same input and model.
pub fn prepare_for_item(
    db: &Connection,
    course_id: &str,
    element_id: &str,
    kind: DraftKind,
    item: Option<&str>,
    connection_id: &str,
    image_index: Option<usize>,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    store::owns_course(db, course_id)?;
    may_send(
        db,
        kind.task(),
        Destination::Connection(&store::connection(db, connection_id)?.value),
    )
    .map_err(run_error)?;
    drafts::prepare_for_item(
        db,
        course_id,
        element_id,
        kind,
        item,
        connection_id,
        image_index,
    )
}

/// Stores a request to plan an assessment or write one activity, after the
/// same gates as any other draft.
pub fn prepare_activity(
    db: &Connection,
    course_id: &str,
    element_id: &str,
    brief: drafts::Brief,
    connection_id: &str,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    store::owns_course(db, course_id)?;
    may_send(
        db,
        brief.kind().task(),
        Destination::Connection(&store::connection(db, connection_id)?.value),
    )
    .map_err(run_error)?;
    drafts::prepare_activity(db, course_id, element_id, brief, connection_id)
}

/// The request to send for a prepared (or failed) draft, after the gates.
pub fn begin_send(db: &Connection, id: &str, expected: i64) -> alexandria_studio::Result<Sending> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    let sending = drafts::begin_send(db, id, expected)?;
    may_send(
        db,
        sending.request.task,
        Destination::Connection(&sending.connection),
    )
    .map_err(run_error)?;
    Ok(sending)
}

/// Keeps a reply that passes validation; a reply that does not is discarded
/// and the lesson is untouched. A reply that arrives after an attempt began
/// is discarded too.
pub fn record_reply(
    db: &Connection,
    id: &str,
    expected: i64,
    reply: &str,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    drafts::record_reply(db, id, expected, reply)
}

/// Keeps a checked draft. `terms` is the stored review terms of an activity
/// the instructor marks.
pub fn keep(
    db: &Connection,
    id: &str,
    expected: i64,
    text: &str,
    labels: &drafts::DraftLabels,
    terms: Option<&str>,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    let kept = drafts::keep(db, id, expected, text, labels)?;
    let made = kept
        .value
        .draft
        .as_ref()
        .and_then(|meta| meta.kept_element_id.as_deref());
    if let (Some(made), Some(terms)) = (made, terms) {
        db.execute(
            "UPDATE course_elements SET plugin_config_cid = ?1 WHERE id = ?2",
            [terms, made],
        )?;
    }
    Ok(kept)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai_chat::turn::fixtures::{attempt, born_years_ago, connection, db};
    use crate::plugins::guides::{plan_brief, verify, write_brief};
    use alexandria_learning_contracts::model_tasks::ModelTask;
    use alexandria_studio::drafts::DraftLabels;
    use alexandria_studio::Error;
    use serde_json::{json, Value};

    const GOOD_SUMMARY: &str = r#"{"summary":"Conditional probability narrows the sample space.","key_terms":[{"term":"Conditional probability","definition":"The chance of A once B is known."}]}"#;
    const GOOD_QUIZ: &str = r#"{"questions":[{"question":"What happens to the sample space once B is known?","options":["It narrows to outcomes in B","It doubles","It stays unchanged"],"correct_index":0},{"question":"Which formula gives P(A|B)?","options":["P(A) + P(B)","P(A and B) / P(B)","P(A) * P(B)"],"correct_index":1}]}"#;
    const GOOD_HINTS: &str = r#"{"hints":["Look at what knowing B rules out.","Only outcomes where B happened still count.","Focus on the subset of outcomes inside B."]}"#;
    const GOOD_FLASHCARDS: &str = r#"{"cards":[{"front":"Conditional probability","back":"The probability of A given that B occurred."},{"front":"Sample space","back":"The set of all possible outcomes."}]}"#;

    /// The fixture profile, as the author of its course.
    fn author() -> Connection {
        let conn = db();
        conn.execute("UPDATE courses SET author_address = 'learner'", [])
            .unwrap();
        conn
    }

    fn element_content(conn: &Connection, id: &str) -> Option<String> {
        conn.query_row(
            "SELECT content_inline FROM course_elements WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn lesson(conn: &Connection) -> Option<String> {
        element_content(conn, "lesson")
    }

    fn chapter_elements(conn: &Connection) -> Vec<(String, String, String, i64)> {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, element_type, position FROM course_elements ORDER BY position ASC",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap()
    }

    fn seed_practice_questions(conn: &Connection) {
        let body = json!({
            "questions": [
                {
                    "id": "q1",
                    "question": "What happens to the sample space once B is known?",
                    "options": ["It narrows to outcomes in B", "It doubles", "It stays unchanged"],
                    "correct_index": 0,
                    "points": 1,
                    "prompt": "What happens to the sample space once B is known?",
                    "type": "single_choice",
                    "correct_indices": [0]
                },
                {
                    "id": "q2",
                    "question": "Are independent events mutually exclusive?",
                    "options": ["Always", "Not in general"],
                    "correct_index": 1,
                    "points": 1,
                    "prompt": "Are independent events mutually exclusive?",
                    "type": "single_choice",
                    "correct_indices": [1]
                }
            ]
        })
        .to_string();
        conn.execute(
            "UPDATE course_elements SET title='Practice check', content_inline=?1 WHERE id='quiz'",
            [body],
        )
        .unwrap();
    }

    fn ask_kind(
        conn: &Connection,
        element_id: &str,
        kind: DraftKind,
        item: Option<&str>,
        connection_id: &str,
    ) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
        prepare_for_item(conn, "course", element_id, kind, item, connection_id, None)
    }

    fn ask(
        conn: &Connection,
        connection_id: &str,
    ) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
        ask_kind(conn, "lesson", DraftKind::Summary, None, connection_id)
    }

    /// Prepares (or finds the failed draft to try again), then sends
    /// through the stub connection that answers `reply`.
    fn draft_kind(
        conn: &Connection,
        element_id: &str,
        kind: DraftKind,
        item: Option<&str>,
        reply: &str,
    ) -> StudioDocument<StudioRun> {
        let prepared = ask_kind(conn, element_id, kind, item, "c1").unwrap();
        assert!(matches!(
            prepared.value.status.as_str(),
            "prepared" | "failed"
        ));
        begin_send(conn, &prepared.id, prepared.revision).unwrap();
        record_reply(conn, &prepared.id, prepared.revision, reply).unwrap()
    }

    fn draft(conn: &Connection, reply: &str) -> StudioDocument<StudioRun> {
        draft_kind(conn, "lesson", DraftKind::Summary, None, reply)
    }

    pub(crate) fn disclosure(task: ModelTask, fields: &mut crate::model_payload_tests::Fields) {
        use alexandria_ai::Role;
        let conn = author();
        let (kind, element, item, image) = match task {
            ModelTask::DraftSummary => (DraftKind::Summary, "lesson", None, None),
            ModelTask::DraftQuiz => (DraftKind::Quiz, "lesson", None, None),
            ModelTask::DraftFlashcards => (DraftKind::Flashcards, "lesson", None, None),
            ModelTask::DraftHintLadder => {
                seed_practice_questions(&conn);
                (DraftKind::HintLadder, "quiz", Some("q1"), None)
            }
            ModelTask::DraftImageDescription => {
                let png =
                    include_str!("../../crates/alexandria-studio/tests/fixtures/red-pixel.txt")
                        .trim();
                let html = format!(
                    r#"<figure><img src="{png}"><figcaption>A caption</figcaption></figure>"#
                );
                conn.execute(
                    "UPDATE course_elements SET content_inline=?1 WHERE id='lesson'",
                    [html],
                )
                .unwrap();
                let mut model = store::connection(&conn, "c1").unwrap();
                model.value.supports_images = true;
                store::save_connection(&conn, &model, None).unwrap();
                (DraftKind::ImageDescription, "lesson", None, Some(0))
            }
            _ => unreachable!(),
        };
        assert_eq!(kind.task(), task);
        let draft = prepare_for_item(&conn, "course", element, kind, item, "c1", image).unwrap();
        let sending = begin_send(&conn, &draft.id, draft.revision).unwrap();
        let request = sending.request;
        assert_eq!(request.messages[0].content, kind.instructions());
        assert_eq!(request.output_schema, Some(kind.schema().unwrap()));
        crate::model_payload_tests::envelope(
            task,
            &request,
            &[Role::System, Role::User],
            0,
            image.is_some(),
            true,
        );
        let msg = &request.messages[1];
        if image.is_some() {
            fields.rendered(
                &msg.content,
                "{nearby_text}",
                &[("nearby_text", "A caption")],
            );
            assert!(!msg.image_png.as_ref().unwrap().is_empty());
            fields.json(&json!({"image":msg.image_png}));
        } else {
            fields.json(&serde_json::from_str(&msg.content).unwrap());
        }
    }

    const PYTHON: &str = "editor-python/exercise";

    /// What a model would return for [`PYTHON`]: the guide's own example.
    fn activity_reply(brief: &drafts::Brief) -> Value {
        let drafts::Brief::Write { guide, .. } = brief else {
            panic!("a plan has no activity")
        };
        json!({
            "title": "Double a number",
            "content": guide.example.content,
            "right": guide.example.right,
            "wrong": guide.example.wrong,
        })
    }

    pub(crate) fn activity_disclosure(
        task: ModelTask,
        fields: &mut crate::model_payload_tests::Fields,
    ) {
        use alexandria_ai::Role;
        let conn = author();
        let plan = task == ModelTask::PlanAssessment;
        let brief = match task {
            ModelTask::PlanAssessment => plan_brief().unwrap(),
            ModelTask::DraftVideoScenes => drafts::Brief::Scenes {
                scene: Some("The worked example".into()),
                request: "first".into(),
            },
            _ => write_brief(PYTHON, "Write a loop").unwrap(),
        };
        assert_eq!(brief.kind().task(), task);
        let draft = prepare_activity(&conn, "course", "lesson", brief, "c1").unwrap();
        let sending = begin_send(&conn, &draft.id, draft.revision).unwrap();
        let request = if plan {
            sending.request
        } else {
            drafts::second_try(&sending, "{}", "The right answer scored 0.").unwrap()
        };
        let roles = &[Role::System, Role::User];
        crate::model_payload_tests::envelope(task, &request, roles, 0, false, true);
        fields.json(&serde_json::from_str(&request.messages[1].content).unwrap());
    }

    #[test]
    fn a_planned_activity_is_checked_by_its_grader_and_kept_as_a_practice_lesson() {
        let conn = author();
        conn.execute(
            "UPDATE course_elements SET content_inline = 'Loops in Python' WHERE id = 'lesson'",
            [],
        )
        .unwrap();
        let plan =
            prepare_activity(&conn, "course", "lesson", plan_brief().unwrap(), "c1").unwrap();
        let invented =
            json!({"suggestions": [{"activity": "mcq/essay", "tests": "x", "why": "y"}]});
        let refused = record_reply(&conn, &plan.id, plan.revision, &invented.to_string()).unwrap();
        assert_eq!(refused.value.status, "failed", "only offered activities");
        let good = json!({"suggestions": [{"activity": PYTHON, "tests": "Write a loop", "why": "It is code"}]});
        let plan = record_reply(&conn, &plan.id, refused.revision, &good.to_string()).unwrap();
        assert_eq!(plan.value.status, "review");
        assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
        let labels = DraftLabels::default();
        assert!(keep(
            &conn,
            &plan.id,
            plan.revision,
            &good.to_string(),
            &labels,
            None
        )
        .is_err());

        let brief = write_brief(PYTHON, "Write a loop").unwrap();
        let reply = activity_reply(&brief);
        verify(&brief, &reply.to_string()).unwrap();
        let mut wrong_key = reply.clone();
        wrong_key["right"] = wrong_key["wrong"].clone();
        let problem = verify(&brief, &wrong_key.to_string()).unwrap_err();
        assert!(problem.contains("right answer"), "{problem}");

        let draft = prepare_activity(&conn, "course", "lesson", brief, "c1").unwrap();
        let draft = record_reply(&conn, &draft.id, draft.revision, &reply.to_string()).unwrap();
        assert!(!drafts::unreviewed(&conn, "course").unwrap().is_empty());
        let kept = keep(
            &conn,
            &draft.id,
            draft.revision,
            &reply.to_string(),
            &labels,
            None,
        )
        .unwrap();
        let made = kept
            .value
            .draft
            .as_ref()
            .unwrap()
            .kept_element_id
            .clone()
            .unwrap();
        let row: (String, String, String, bool) = conn
            .query_row(
                "SELECT element_type, plugin_id, content_inline, practice FROM course_elements WHERE id = ?1",
                [&made],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row.0, "plugin");
        assert!(row.1.ends_with("#editor-python"), "{}", row.1);
        assert_eq!(
            serde_json::from_str::<Value>(&row.2).unwrap(),
            reply["content"]
        );
        assert!(
            !row.2.contains("n * 2"),
            "the sample answer stays in the draft"
        );
        assert!(row.3);
        let credit = alexandria_studio::credit::of_lesson(&conn, &made).unwrap();
        assert_eq!(json!(credit)[0]["part"], "activity");
        assert_eq!(json!(credit)[0]["by"], "ai");

        store::undo_run(&conn, &kept.id, kept.revision).unwrap();
        assert!(!chapter_elements(&conn).iter().any(|(id, ..)| *id == made));
    }

    #[test]
    fn drafted_scenes_are_credited_for_what_is_left_of_them() {
        use alexandria_studio::videos;
        let reply = include_str!("../../crates/alexandria-studio/tests/fixtures/scene-draft.json");
        let conn = author();
        let brief = || drafts::Brief::Scenes {
            scene: None,
            request: uuid::Uuid::new_v4().to_string(),
        };
        let first = prepare_activity(&conn, "course", "lesson", brief(), "c1").unwrap();
        let again = prepare_activity(&conn, "course", "lesson", brief(), "c1").unwrap();
        assert_ne!(first.id, again.id, "asking again is a new request");
        let sent: Value = serde_json::from_str(&first.value.context).unwrap();
        let sent: Vec<_> = sent.as_object().unwrap().keys().collect();
        assert_eq!(sent, ["lesson_text", "lesson_title"]);

        let brief = first.value.draft.as_ref().unwrap().brief.clone().unwrap();
        brief.drawable(reply).unwrap();
        let draft = record_reply(&conn, &first.id, first.revision, reply).unwrap();
        assert_eq!(draft.value.status, "review");
        assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
        assert!(drafts::list(&conn, "course").unwrap().is_empty());

        let output = draft.value.steps[0].output.as_deref().unwrap();
        let drafted: Value = serde_json::from_str(output).unwrap();
        let mut plan = json!({"title": "Offers", "voice": null, "scenes": drafted["scenes"]});
        let mut revision = 0;
        let mut credit = |plan: &Value| {
            let (saved, _) = videos::save(&conn, "course", "lesson", revision, plan).unwrap();
            revision = saved.revision;
            json!(videos::credit(&conn, &saved, "voice").unwrap())
        };
        let made = credit(&plan);
        assert_eq!(made.as_array().unwrap().len(), 2, "{made}");
        for (line, part) in [(0, "words"), (1, "pictures")] {
            assert_eq!(
                (&made[line]["part"], &made[line]["by"]),
                (&json!(part), &json!("ai"))
            );
        }

        // Timing and the scene's name are neither words nor pictures.
        plan["scenes"][0]["title"] = json!("Opening");
        plan["scenes"][1]["picture"]["people"][0]["at"] = json!(2);
        assert_eq!(credit(&plan), made);

        plan["scenes"][4]["picture"]["groups"][0]["values"][0] = json!(21);
        let edited = credit(&plan);
        assert_eq!(edited[0]["by"], "ai");
        assert_eq!(edited[1]["by"], "ai_edited");

        for scene in plan["scenes"].as_array_mut().unwrap() {
            scene["narration"] = json!("I said this in my own way.");
            scene["picture"] = json!({"layout": "title", "heading": "My own", "detail": ""});
        }
        assert_eq!(credit(&plan), json!([]));
    }

    #[test]
    fn an_activity_an_instructor_marks_keeps_its_terms_and_is_not_practice() {
        let conn = author();
        let brief = write_brief("irl-review/reviewed_work", "Advise the shop").unwrap();
        let drafts::Brief::Write { guide, .. } = &brief else {
            unreachable!()
        };
        let reply =
            json!({"title": "Advise the shop", "content": guide.example.content}).to_string();
        verify(&brief, &reply).unwrap();
        let draft = prepare_activity(&conn, "course", "lesson", brief, "c1").unwrap();
        let draft = record_reply(&conn, &draft.id, draft.revision, &reply).unwrap();
        let labels = DraftLabels::default();
        let kept = keep(
            &conn,
            &draft.id,
            draft.revision,
            &reply,
            &labels,
            Some("terms"),
        )
        .unwrap();
        let made = kept.value.draft.unwrap().kept_element_id.unwrap();
        let row: (Option<String>, bool) = conn
            .query_row(
                "SELECT plugin_config_cid, practice FROM course_elements WHERE id = ?1",
                [&made],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(row, (Some("terms".into()), false));
    }

    /// Drafts from real lessons with a model running on this computer, checked
    /// by the real graders. Prints what came back and how often it held up.
    ///
    /// `STUDIO_LESSONS=folder STUDIO_MODEL=qwen2.5:7b`, where each file holds a
    /// title on its first line and the lesson after it.
    #[tokio::test]
    #[ignore = "needs a model running at http://127.0.0.1:11434"]
    async fn a_local_model_plans_and_writes_activities_for_real_lessons() {
        let model = std::env::var("STUDIO_MODEL").expect("STUDIO_MODEL");
        let folder = std::env::var("STUDIO_LESSONS").expect("STUDIO_LESSONS");
        let ask = |request: alexandria_learning_contracts::model_tasks::TaskRequest<
            alexandria_ai::ChatRequest,
        >| async move {
            let local = alexandria_ai::Connection {
                endpoint: "http://127.0.0.1:11434/v1".into(),
                location: alexandria_ai::endpoint::Location::Device,
                protocol: Default::default(),
            };
            let adapter = local.resolve().await.unwrap();
            let adapter = adapter.connect(None, Default::default()).unwrap();
            adapter.complete(&request).await.map(|reply| reply.text)
        };
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().path())
            .collect();
        files.sort();
        let (mut first, mut second, mut failed) = (0, 0, 0);
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let (title, body) = text.split_once('\n').unwrap();
            let conn = author();
            conn.execute(
                "UPDATE course_elements SET title = ?1, content_inline = ?2 WHERE id = 'lesson'",
                [title, body],
            )
            .unwrap();
            let send = |brief: drafts::Brief| {
                let draft = prepare_activity(&conn, "course", "lesson", brief, "c1").unwrap();
                let mut sending = begin_send(&conn, &draft.id, draft.revision).unwrap();
                sending.request.payload.model = model.clone();
                sending
            };
            println!("\n# {title}");
            let plan = plan_brief().unwrap();
            let reply = ask(send(plan.clone()).request).await.unwrap();
            let Ok(suggestions) = plan.validate(&reply) else {
                println!("plan refused: {reply}");
                failed += 1;
                continue;
            };
            for suggestion in suggestions["suggestions"].as_array().unwrap() {
                let (activity, goal) = (&suggestion["activity"], &suggestion["tests"]);
                println!("\n## {activity}: {goal}");
                let brief =
                    write_brief(activity.as_str().unwrap(), goal.as_str().unwrap()).unwrap();
                let sending = send(brief.clone());
                let reply = ask(sending.request.clone()).await.unwrap();
                let Err(problem) = verify(&brief, &reply) else {
                    first += 1;
                    println!("kept at once: {reply}");
                    continue;
                };
                println!("first try: {problem}");
                let retry = drafts::second_try(&sending, &reply, &problem).unwrap();
                let reply = ask(retry).await.unwrap();
                match verify(&brief, &reply) {
                    Ok(()) => {
                        second += 1;
                        println!("kept after one retry: {reply}");
                    }
                    Err(problem) => {
                        failed += 1;
                        println!("refused: {problem}\n{reply}");
                    }
                }
            }
        }
        println!("\nfirst try {first}, after a retry {second}, refused {failed}");
    }

    #[test]
    fn selected_image_requests_are_scoped_gated_and_kept_as_ordinary_alt_text() {
        let conn = author();
        let png =
            include_str!("../../crates/alexandria-studio/tests/fixtures/red-pixel.txt").trim();
        let html = format!(
            r#"<p>Unrelated lesson text</p><figure><img src="{png}"><figcaption>First</figcaption></figure><figure><img src="{png}"><figcaption>Second</figcaption></figure>"#
        );
        conn.execute(
            "UPDATE course_elements SET content_inline=?1 WHERE id='lesson'",
            [&html],
        )
        .unwrap();
        connection(&conn, "host", "cloud", "https://api.openai.com/v1", None);
        let ask_image = |index| {
            prepare(
                &conn,
                "course",
                "lesson",
                DraftKind::ImageDescription,
                "host",
                Some(index),
            )
        };
        assert!(
            ask_image(1).is_err(),
            "text-only model refused before sending"
        );
        let mut model = store::connection(&conn, "host").unwrap();
        model.value.supports_images = true;
        store::save_connection(&conn, &model, None).unwrap();

        let first = ask_image(0).unwrap();
        let second = ask_image(1).unwrap();
        assert_ne!(first.id, second.id);
        for (draft, caption) in [(&first, "First"), (&second, "Second")] {
            let send = begin_send(&conn, &draft.id, draft.revision).unwrap();
            assert_eq!(send.request.messages.len(), 2);
            let message = &send.request.messages[1];
            assert_eq!(message.content, caption);
            assert!(message.image_png.is_some());
        }
        let failed = record_reply(&conn, &first.id, first.revision, r#"{"url":"wrong"}"#).unwrap();
        assert_eq!(failed.value.status, "failed");
        assert_eq!(lesson(&conn).as_deref(), Some(html.as_str()));
        let reply = r#"{"description":"A red lever"}"#;
        let review = record_reply(&conn, &second.id, second.revision, reply).unwrap();
        assert!(begin_send(&conn, &second.id, review.revision).is_err());
        let applied = drafts::keep(
            &conn,
            &second.id,
            review.revision,
            reply,
            &DraftLabels::default(),
        )
        .unwrap();
        let kept = lesson(&conn).unwrap();
        assert_eq!(kept.matches("alt=").count(), 1);
        assert!(kept.contains(r#"alt="A red lever"><figcaption>Second"#));

        store::undo_run(&conn, &applied.id, applied.revision).unwrap();
        assert_eq!(lesson(&conn).as_deref(), Some(html.as_str()));

        let prepared = ask_image(0).unwrap();
        born_years_ago(&conn, 12);
        assert!(ask_image(0).is_err());
        assert!(begin_send(&conn, &prepared.id, prepared.revision).is_err());
        born_years_ago(&conn, 22);
        attempt(&conn, "attempt");
        assert!(matches!(
            begin_send(&conn, &prepared.id, prepared.revision),
            Err(Error::AssessmentActive)
        ));
    }

    #[test]
    fn the_request_sends_the_payload_to_the_chosen_connection_with_the_schema() {
        let conn = author();
        let prepared = ask(&conn, "c1").unwrap();
        let sending = begin_send(&conn, &prepared.id, prepared.revision).unwrap();
        assert_eq!(sending.connection.id, "c1");
        assert_eq!(sending.key.as_deref(), Some("sk-secret"));
        let request = &sending.request;
        assert_eq!(request.model, "llama3.1:8b");
        assert_eq!(request.messages.len(), 2);
        assert_eq!(
            request.messages[0].content,
            DraftKind::Summary.instructions()
        );
        let sent: Value = serde_json::from_str(&request.messages[1].content).unwrap();
        assert_eq!(
            sent,
            drafts::summary_payload("Conditional probability", &lesson(&conn).unwrap())
        );
        assert_eq!(
            request.messages[1].content, prepared.value.context,
            "shown before sending"
        );
        assert_eq!(
            request.output_schema,
            Some(DraftKind::Summary.schema().unwrap())
        );
    }

    #[test]
    fn a_malformed_reply_is_discarded_and_the_lesson_is_untouched() {
        let conn = author();
        let before = lesson(&conn);
        for reply in ["Sure! Here is a summary.", r#"{"summary":"s"}"#] {
            let failed = draft(&conn, reply);
            assert_eq!(failed.value.status, "failed");
            assert!(failed.value.error.is_some());
            assert_eq!(failed.value.steps[0].output, None, "nothing kept");
            assert_eq!(lesson(&conn), before);
            assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
        }
    }

    #[test]
    fn a_valid_reply_waits_for_review_labelled_machine_made() {
        let conn = author();
        let before = lesson(&conn);
        let review = draft(&conn, GOOD_SUMMARY);
        assert_eq!(review.value.status, "review");
        let meta = review.value.draft.clone().unwrap();
        assert_eq!(meta.kind, DraftKind::Summary);
        assert!(!meta.reviewed);
        assert_eq!(lesson(&conn), before, "nothing reaches the course yet");
        assert_eq!(
            drafts::unreviewed(&conn, "course").unwrap(),
            ["Conditional probability"]
        );
    }

    #[test]
    fn keep_writes_the_draft_into_the_lesson_as_reviewed_content() {
        let conn = author();
        let before = lesson(&conn).unwrap();
        let review = draft(&conn, GOOD_SUMMARY);
        let output = review.value.steps[0].output.clone().unwrap();
        let kept = drafts::keep(
            &conn,
            &review.id,
            review.revision,
            &output,
            &DraftLabels::default(),
        )
        .unwrap();
        assert_eq!(kept.value.status, "applied");
        let meta = kept.value.draft.unwrap();
        assert!(meta.reviewed);
        assert!(!meta.edited);
        let after = lesson(&conn).unwrap();
        assert!(after.starts_with(&before));
        assert!(after.contains("## Summary\n\nConditional probability narrows the sample space."));
        assert!(after.contains("- **Conditional probability**: The chance of A once B is known."));
        assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
    }

    #[test]
    fn edit_keeps_the_authors_text_as_reviewed_and_refuses_a_broken_edit() {
        let conn = author();
        let before = lesson(&conn);
        let review = draft(&conn, GOOD_SUMMARY);
        let broken = r#"{"summary":"","key_terms":[]}"#;
        assert!(matches!(
            drafts::keep(
                &conn,
                &review.id,
                review.revision,
                broken,
                &DraftLabels::default()
            ),
            Err(Error::Invalid(_))
        ));
        assert_eq!(lesson(&conn), before);
        let edited = r#"{"summary":"My own words.","key_terms":[{"term":"Event","definition":"An outcome set."}]}"#;
        let kept = drafts::keep(
            &conn,
            &review.id,
            review.revision,
            edited,
            &DraftLabels::default(),
        )
        .unwrap();
        let meta = kept.value.draft.unwrap();
        assert!(meta.reviewed && meta.edited);
        assert_eq!(meta.reviewed_output.unwrap()["summary"], "My own words.");
        assert!(lesson(&conn).unwrap().contains("My own words."));
        store::undo_run(&conn, &kept.id, kept.revision).unwrap();
        assert_eq!(lesson(&conn), before);
    }

    #[test]
    fn discard_stores_nothing() {
        let conn = author();
        let before = lesson(&conn);
        let review = draft(&conn, GOOD_SUMMARY);
        drafts::discard(&conn, &review.id, review.revision).unwrap();
        assert_eq!(lesson(&conn), before);
        assert!(drafts::list(&conn, "course").unwrap().is_empty());
        assert!(store::get::<StudioRun>(&conn, "run", &review.id)
            .unwrap()
            .is_none());
        assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
    }

    #[test]
    fn quiz_draft_validates_creates_a_gradeable_quiz_and_supports_undo() {
        let conn = author();
        seed_practice_questions(&conn);
        let before_lesson = lesson(&conn);
        let before_elements = chapter_elements(&conn);

        // Wrong shape: a quiz with no questions is discarded; nothing changes.
        let failed = draft_kind(
            &conn,
            "lesson",
            DraftKind::Quiz,
            None,
            r#"{"questions":[]}"#,
        );
        assert_eq!(failed.value.status, "failed");
        assert_eq!(failed.value.steps[0].output, None);
        assert_eq!(lesson(&conn), before_lesson);
        assert_eq!(chapter_elements(&conn), before_elements);

        // Valid reply waits for review labelled machine-made.
        let prepared = ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1").unwrap();
        let sending = begin_send(&conn, &prepared.id, prepared.revision).unwrap();
        assert_eq!(
            sending.request.output_schema,
            Some(DraftKind::Quiz.schema().unwrap())
        );
        let review = record_reply(&conn, &prepared.id, prepared.revision, GOOD_QUIZ).unwrap();
        assert_eq!(review.value.status, "review");
        assert!(!review.value.draft.as_ref().unwrap().reviewed);
        assert_eq!(chapter_elements(&conn), before_elements);
        assert_eq!(
            drafts::unreviewed(&conn, "course").unwrap(),
            ["Conditional probability"]
        );

        // Repeated request with same lesson & model reuses the stored quiz draft.
        let again = ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1").unwrap();
        assert_eq!(again.id, review.id);
        assert_eq!(again.value.status, "review");

        // Keep creates a new quiz element right after the lesson, shifting later elements.
        let output = review.value.steps[0].output.clone().unwrap();
        let kept = drafts::keep(
            &conn,
            &review.id,
            review.revision,
            &output,
            &DraftLabels::default(),
        )
        .unwrap();
        assert_eq!(kept.value.status, "applied");
        let meta = kept.value.draft.clone().unwrap();
        assert!(meta.reviewed && !meta.edited);
        let new_quiz_id = meta.kept_element_id.clone().expect("created quiz id");

        let after_elements = chapter_elements(&conn);
        assert_eq!(after_elements.len(), before_elements.len() + 1);
        assert_eq!(after_elements[0].0, "lesson");
        assert_eq!(after_elements[1].0, new_quiz_id);
        assert_eq!(after_elements[1].1, "Conditional probability quiz");
        assert_eq!(after_elements[1].2, "quiz");
        assert_eq!(after_elements[1].3, 1);
        assert_eq!(after_elements[2].0, "exam");
        assert_eq!(after_elements[2].3, 2);
        assert_eq!(after_elements[3].0, "quiz");
        assert_eq!(after_elements[3].3, 3);

        // The kept quiz question is stored in the hand-written quiz shape and
        // grades identically through the existing MCQ grader.
        let stored_quiz: Value =
            serde_json::from_str(&element_content(&conn, &new_quiz_id).unwrap()).unwrap();
        let hand_written: Value =
            serde_json::from_str(&element_content(&conn, "quiz").unwrap()).unwrap();
        let kept_q = &stored_quiz["questions"][0];
        let hand_q = &hand_written["questions"][0];
        assert_eq!(
            kept_q, hand_q,
            "kept quiz question matches hand-written shape"
        );

        let to_mcq = |q: &Value| {
            json!({
                "kind": "single",
                "options": q["options"],
                "correct_indices": q["correct_indices"],
            })
        };
        for pick in [vec![0u32], vec![1u32], vec![2u32], vec![]] {
            let sub = json!({ "selected_indices": pick });
            let kept_score = crate::assessment::mcq::score(&to_mcq(kept_q), &sub);
            let hand_score = crate::assessment::mcq::score(&to_mcq(hand_q), &sub);
            assert_eq!(kept_score.score, hand_score.score);
            assert_eq!(kept_score.details, hand_score.details);
        }
        assert_eq!(
            crate::assessment::mcq::score(&to_mcq(kept_q), &json!({"selected_indices": [0]})).score,
            1.0
        );
        assert_eq!(
            crate::assessment::mcq::score(&to_mcq(kept_q), &json!({"selected_indices": [1]})).score,
            0.0
        );

        // Asking for the same quiz again must keep the reviewed element and its Undo.
        let again = ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1").unwrap();
        assert_eq!(again.value.status, "applied");
        assert_eq!(again.revision, kept.revision);

        // Undo removes the newly created quiz and restores element positions.
        let undone = store::undo_run(&conn, &kept.id, kept.revision).unwrap();
        assert_eq!(undone.value.status, "undone");
        assert_eq!(chapter_elements(&conn), before_elements);
    }

    #[test]
    fn hint_ladder_draft_sends_one_question_validates_three_steps_and_attaches_to_item() {
        let conn = author();
        seed_practice_questions(&conn);
        let before_quiz = element_content(&conn, "quiz");

        // Wrong shape: a ladder with 2 steps (not exactly 3) is discarded; quiz untouched.
        let failed = draft_kind(
            &conn,
            "quiz",
            DraftKind::HintLadder,
            Some("q1"),
            r#"{"hints":["Only one","Only two"]}"#,
        );
        assert_eq!(failed.value.status, "failed");
        assert_eq!(failed.value.steps[0].output, None);
        assert_eq!(element_content(&conn, "quiz"), before_quiz);

        // Request sends only that one question, its options and its correct options.
        let prepared = ask_kind(&conn, "quiz", DraftKind::HintLadder, Some("q1"), "c1").unwrap();
        let sending = begin_send(&conn, &prepared.id, prepared.revision).unwrap();
        assert_eq!(
            sending.request.output_schema,
            Some(DraftKind::HintLadder.schema().unwrap())
        );
        let sent: Value = serde_json::from_str(&sending.request.messages[1].content).unwrap();
        assert_eq!(
            sent,
            drafts::hint_ladder_payload(
                "What happens to the sample space once B is known?",
                &[
                    "It narrows to outcomes in B".into(),
                    "It doubles".into(),
                    "It stays unchanged".into()
                ],
                &["It narrows to outcomes in B".into()],
            )
        );
        assert!(!sending.request.messages[1]
            .content
            .contains("mutually exclusive"));

        // Valid 3-step ladder waits for review.
        let review = record_reply(&conn, &prepared.id, prepared.revision, GOOD_HINTS).unwrap();
        assert_eq!(review.value.status, "review");
        assert_eq!(
            drafts::unreviewed(&conn, "course").unwrap(),
            ["Practice check"]
        );

        // Different question id produces a distinct cached draft.
        let other_q = ask_kind(&conn, "quiz", DraftKind::HintLadder, Some("q2"), "c1").unwrap();
        assert_ne!(other_q.id, review.id);

        // Keep attaches hints to q1 only, leaving q2 unchanged.
        let output = review.value.steps[0].output.clone().unwrap();
        let kept = drafts::keep(
            &conn,
            &review.id,
            review.revision,
            &output,
            &DraftLabels::default(),
        )
        .unwrap();
        assert_eq!(kept.value.status, "applied");
        assert!(kept.value.draft.as_ref().unwrap().reviewed);
        let updated: Value =
            serde_json::from_str(&element_content(&conn, "quiz").unwrap()).unwrap();
        assert_eq!(
            updated["questions"][0]["hints"],
            json!([
                "Look at what knowing B rules out.",
                "Only outcomes where B happened still count.",
                "Focus on the subset of outcomes inside B."
            ])
        );
        assert!(updated["questions"][1].get("hints").is_none());

        // Undo removes the hints cleanly.
        store::undo_run(&conn, &kept.id, kept.revision).unwrap();
        assert_eq!(element_content(&conn, "quiz"), before_quiz);
    }

    #[test]
    fn flashcards_draft_rejects_empty_cards_and_writes_offline_disclosures() {
        let conn = author();
        let before = lesson(&conn);

        // Wrong shape: empty card is discarded; lesson untouched.
        let failed = draft_kind(
            &conn,
            "lesson",
            DraftKind::Flashcards,
            None,
            r#"{"cards":[{"front":"","back":"Nothing"}]}"#,
        );
        assert_eq!(failed.value.status, "failed");
        assert_eq!(failed.value.steps[0].output, None);
        assert_eq!(lesson(&conn), before);

        // Valid reply waits for review and becomes offline course content on Keep.
        let review = draft_kind(
            &conn,
            "lesson",
            DraftKind::Flashcards,
            None,
            GOOD_FLASHCARDS,
        );
        assert_eq!(review.value.status, "review");
        assert_eq!(
            drafts::unreviewed(&conn, "course").unwrap(),
            ["Conditional probability"]
        );

        let output = review.value.steps[0].output.clone().unwrap();
        let kept = drafts::keep(
            &conn,
            &review.id,
            review.revision,
            &output,
            &DraftLabels::default(),
        )
        .unwrap();
        assert_eq!(kept.value.status, "applied");
        let after = lesson(&conn).unwrap();
        assert!(after.contains("<h2>Flashcards</h2>"));
        assert!(after.contains("<summary>Conditional probability</summary>"));
        assert!(after.contains("<p>The probability of A given that B occurred.</p>"));

        // Undo restores original lesson content.
        store::undo_run(&conn, &kept.id, kept.revision).unwrap();
        assert_eq!(lesson(&conn), before);
    }

    #[test]
    fn asking_again_with_the_same_lesson_and_model_reuses_the_stored_draft() {
        let conn = author();
        let review = draft(&conn, GOOD_SUMMARY);
        let again = ask(&conn, "c1").unwrap();
        assert_eq!(again.id, review.id);
        assert_eq!(again.value.status, "review");
        assert_eq!(again.value.steps[0].output, review.value.steps[0].output);
        assert!(
            matches!(
                begin_send(&conn, &again.id, again.revision),
                Err(Error::Conflict)
            ),
            "no second request"
        );
        // Another model is another draft.
        connection(
            &conn,
            "c2",
            "private_network",
            "http://192.168.1.40:1234/v1",
            None,
        );
        assert_ne!(ask(&conn, "c2").unwrap().id, review.id);
        // So is another lesson text.
        conn.execute(
            "UPDATE course_elements SET content_inline = 'Changed.' WHERE id = 'lesson'",
            [],
        )
        .unwrap();
        assert_ne!(ask(&conn, "c1").unwrap().id, review.id);
    }

    #[test]
    fn an_existing_summary_review_is_resumed_only_for_its_own_lesson() {
        let conn = author();
        let review = draft(&conn, GOOD_SUMMARY);
        let connection = &review.value.steps[0].connection;
        let old_key = json!([
            "draft",
            "summary",
            review.value.context,
            connection.id,
            connection.endpoint,
            connection.model
        ]);
        let old_id = blake3::hash(old_key.to_string().as_bytes())
            .to_hex()
            .to_string();
        let mut existing = serde_json::to_value(&review.value).unwrap();
        existing["id"] = json!(old_id);
        existing["draft"] = json!({"kind":"summary","reviewed":false,"edited":false});
        drafts::discard(&conn, &review.id, review.revision).unwrap();
        store::put(&conn, "run", &old_id, 0, &existing).unwrap();

        let resumed = ask(&conn, "c1").unwrap();
        assert_eq!(resumed.id, old_id);
        assert_eq!(resumed.value.status, "review");

        conn.execute("INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position)
                      SELECT 'copy', chapter_id, title, element_type, content_inline, 1 FROM course_elements WHERE id='lesson'", []).unwrap();
        let other = ask_kind(&conn, "copy", DraftKind::Summary, None, "c1").unwrap();
        assert_ne!(other.id, old_id);
        assert_eq!(other.value.element_id, "copy");
    }

    #[test]
    fn a_draft_cannot_be_applied_as_a_whole_lesson_by_the_run_review() {
        let conn = author();
        let review = draft(&conn, GOOD_SUMMARY);
        let output = review.value.steps[0].output.clone().unwrap();
        assert!(store::apply_run(&conn, &review.id, review.revision, &output).is_err());
    }

    #[test]
    fn no_draft_is_made_for_a_learner() {
        let conn = db(); // The fixture profile takes the course; it did not write it.
        assert!(matches!(ask(&conn, "c1"), Err(Error::Permission)));
        assert!(matches!(
            ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1"),
            Err(Error::Permission)
        ));
        assert!(drafts::list(&conn, "course").is_err());
    }

    #[test]
    fn under_13_no_hosted_draft_request_is_made() {
        let conn = author();
        seed_practice_questions(&conn);
        connection(&conn, "c2", "cloud", "https://api.openai.com/v1", None);
        let hosted = ask(&conn, "c2").unwrap();
        born_years_ago(&conn, 12);
        assert!(ask(&conn, "c2").is_err());
        assert!(ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c2").is_err());
        assert!(ask_kind(&conn, "quiz", DraftKind::HintLadder, Some("q1"), "c2").is_err());
        assert!(ask_kind(&conn, "lesson", DraftKind::Flashcards, None, "c2").is_err());
        assert!(begin_send(&conn, &hosted.id, hosted.revision).is_err());
        // A model on the device is fine at any age.
        assert!(ask(&conn, "c1").is_ok());
        assert!(ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1").is_ok());
    }

    #[test]
    fn aged_13_to_17_a_hosted_draft_follows_the_guardians_approval() {
        let conn = author();
        connection(&conn, "c2", "cloud", "https://api.openai.com/v1", None);
        born_years_ago(&conn, 15);
        let refused = ask(&conn, "c2").unwrap_err().to_string();
        assert!(refused.contains("guardian"), "{refused}");
        conn.execute(
            "INSERT INTO guardian_approval_requests (id, kind, subject, payload_json, binding, status, requested_at)
             VALUES ('a', 'ai_connection', 'c2', json_object('kind', 'ai_connection', 'connection_name', 'Ollama', 'endpoint', 'https://api.openai.com/v1', 'model', 'm'), 'https://api.openai.com/v1', 'approved', '2026-10-24T00:00:00Z')",
            [],
        )
        .unwrap();
        let prepared = ask(&conn, "c2").unwrap();
        assert!(begin_send(&conn, &prepared.id, prepared.revision).is_ok());
    }

    #[test]
    fn during_an_attempt_a_draft_request_is_refused() {
        let conn = author();
        seed_practice_questions(&conn);
        let before = lesson(&conn);
        let prepared = ask(&conn, "c1").unwrap();
        begin_send(&conn, &prepared.id, prepared.revision).unwrap();
        attempt(&conn, "attempt");
        assert!(matches!(ask(&conn, "c1"), Err(Error::AssessmentActive)));
        assert!(matches!(
            ask_kind(&conn, "lesson", DraftKind::Quiz, None, "c1"),
            Err(Error::AssessmentActive)
        ));
        assert!(matches!(
            ask_kind(&conn, "quiz", DraftKind::HintLadder, Some("q1"), "c1"),
            Err(Error::AssessmentActive)
        ));
        assert!(matches!(
            ask_kind(&conn, "lesson", DraftKind::Flashcards, None, "c1"),
            Err(Error::AssessmentActive)
        ));
        assert!(matches!(
            begin_send(&conn, &prepared.id, prepared.revision),
            Err(Error::AssessmentActive)
        ));
        // A reply that arrives once the attempt began is not kept.
        assert!(matches!(
            record_reply(&conn, &prepared.id, prepared.revision, GOOD_SUMMARY),
            Err(Error::AssessmentActive)
        ));
        assert_eq!(
            store::run(&conn, &prepared.id).unwrap().value.status,
            "prepared"
        );
        assert_eq!(lesson(&conn), before);
    }
}
