//! Studio drafts in the app: the age rules and the attempt gate around
//! `alexandria_studio::drafts`, whose lifecycle they wrap.
//!
//! A draft request is AI assistance for an author. It runs only when the
//! author asks: [`prepare`] stores the request with its destination and
//! payload, nothing sent; [`begin_send`] hands the host the one request to
//! make; [`record_reply`] keeps the reply only if it passes local
//! validation. Each phase refuses during an assessment attempt or interview
//! check ([`Surface::StudioRun`], not flagged), and each send asks
//! [`may_use`]: under 13 no hosted connection is reached, 13 to 17 needs the
//! guardian's approval for that endpoint. Drafts are never made for a
//! learner: the course must be the profile holder's own.

use alexandria_studio::access::run_error;
use alexandria_studio::drafts::{self, Sending};
use alexandria_studio::model::{DraftKind, StudioDocument, StudioRun};
use alexandria_studio::store;
use rusqlite::Connection;

use crate::ai_access::{may_use, no_attempt_in_progress, Surface};

/// Stores a draft request for `element_id` to `connection_id`, or returns
/// the stored draft for the same lesson text and model.
pub fn prepare(
    db: &Connection,
    course_id: &str,
    element_id: &str,
    kind: DraftKind,
    connection_id: &str,
) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    store::owns_course(db, course_id)?;
    may_use(db, &store::connection(db, connection_id)?.value).map_err(run_error)?;
    drafts::prepare(db, course_id, element_id, kind, connection_id)
}

/// The request to send for a prepared (or failed) draft, after the gates.
pub fn begin_send(db: &Connection, id: &str, expected: i64) -> alexandria_studio::Result<Sending> {
    no_attempt_in_progress(db, Surface::StudioRun).map_err(run_error)?;
    let sending = drafts::begin_send(db, id, expected)?;
    may_use(db, &sending.connection).map_err(run_error)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_chat::turn::fixtures::{attempt, born_years_ago, connection, db};
    use alexandria_studio::drafts::DraftLabels;
    use alexandria_studio::Error;

    const GOOD: &str = r#"{"summary":"Conditional probability narrows the sample space.","key_terms":[{"term":"Conditional probability","definition":"The chance of A once B is known."}]}"#;

    /// The fixture profile, as the author of its course.
    fn author() -> Connection {
        let conn = db();
        conn.execute("UPDATE courses SET author_address = 'learner'", [])
            .unwrap();
        conn
    }

    fn lesson(conn: &Connection) -> Option<String> {
        conn.query_row(
            "SELECT content_inline FROM course_elements WHERE id = 'lesson'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn ask(
        conn: &Connection,
        connection_id: &str,
    ) -> alexandria_studio::Result<StudioDocument<StudioRun>> {
        prepare(conn, "course", "lesson", DraftKind::Summary, connection_id)
    }

    /// Prepares (or finds the failed draft to try again), then sends
    /// through the stub connection that answers `reply`.
    fn draft(conn: &Connection, reply: &str) -> StudioDocument<StudioRun> {
        let prepared = ask(conn, "c1").unwrap();
        assert!(matches!(
            prepared.value.status.as_str(),
            "prepared" | "failed"
        ));
        begin_send(conn, &prepared.id, prepared.revision).unwrap();
        record_reply(conn, &prepared.id, prepared.revision, reply).unwrap()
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
        let sent: serde_json::Value = serde_json::from_str(&request.messages[1].content).unwrap();
        assert_eq!(
            sent,
            drafts::summary_payload("Conditional probability", &lesson(&conn).unwrap())
        );
        assert_eq!(
            request.messages[1].content, prepared.value.context,
            "shown before sending"
        );
        assert_eq!(request.output_schema, Some(DraftKind::Summary.schema()));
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
        let review = draft(&conn, GOOD);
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
        let review = draft(&conn, GOOD);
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
        let review = draft(&conn, GOOD);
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
        assert!(lesson(&conn).unwrap().contains("My own words."));
    }

    #[test]
    fn discard_stores_nothing() {
        let conn = author();
        let before = lesson(&conn);
        let review = draft(&conn, GOOD);
        drafts::discard(&conn, &review.id, review.revision).unwrap();
        assert_eq!(lesson(&conn), before);
        assert!(drafts::list(&conn, "course").unwrap().is_empty());
        assert!(store::get::<StudioRun>(&conn, "run", &review.id)
            .unwrap()
            .is_none());
        assert!(drafts::unreviewed(&conn, "course").unwrap().is_empty());
    }

    #[test]
    fn asking_again_with_the_same_lesson_and_model_reuses_the_stored_draft() {
        let conn = author();
        let review = draft(&conn, GOOD);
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
    fn a_draft_cannot_be_applied_as_a_whole_lesson_by_the_run_review() {
        let conn = author();
        let review = draft(&conn, GOOD);
        let output = review.value.steps[0].output.clone().unwrap();
        assert!(store::apply_run(&conn, &review.id, review.revision, &output).is_err());
    }

    #[test]
    fn no_draft_is_made_for_a_learner() {
        let conn = db(); // The fixture profile takes the course; it did not write it.
        assert!(matches!(ask(&conn, "c1"), Err(Error::Permission)));
        assert!(drafts::list(&conn, "course").is_err());
    }

    #[test]
    fn under_13_no_hosted_draft_request_is_made() {
        let conn = author();
        connection(&conn, "c2", "cloud", "https://api.openai.com/v1", None);
        let hosted = ask(&conn, "c2").unwrap();
        born_years_ago(&conn, 12);
        assert!(ask(&conn, "c2").is_err());
        assert!(begin_send(&conn, &hosted.id, hosted.revision).is_err());
        // A model on the device is fine at any age.
        assert!(ask(&conn, "c1").is_ok());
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
        let before = lesson(&conn);
        let prepared = ask(&conn, "c1").unwrap();
        begin_send(&conn, &prepared.id, prepared.revision).unwrap();
        attempt(&conn, "attempt");
        assert!(matches!(ask(&conn, "c1"), Err(Error::AssessmentActive)));
        assert!(matches!(
            begin_send(&conn, &prepared.id, prepared.revision),
            Err(Error::AssessmentActive)
        ));
        // A reply that arrives once the attempt began is not kept.
        assert!(matches!(
            record_reply(&conn, &prepared.id, prepared.revision, GOOD),
            Err(Error::AssessmentActive)
        ));
        assert_eq!(
            store::run(&conn, &prepared.id).unwrap().value.status,
            "prepared"
        );
        assert_eq!(lesson(&conn), before);
    }
}
