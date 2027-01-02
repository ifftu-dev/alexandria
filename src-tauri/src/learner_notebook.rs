//! Questions the learner keeps to remember something, and the work they can
//! choose to show a linked adult.
//!
//! Questions and answers stay on this device. An answer is a copy: editing
//! the note it came from never changes it.

use crate::ai_access::{no_attempt_in_progress, Surface};
use crate::ai_chat::bank_guard;
use crate::ai_chat::vocab::{refuse, refused, ChatErrorCode};
use crate::domain::guardian::{
    NotebookWork, RecallRating, SaveQuestionRequest, SavedRecallQuestion,
};
use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};

const MAX_QUESTION_CHARS: usize = 1000;
const MAX_ANSWER_CHARS: usize = 4000;

/// Days until a question comes back after each "Got it" in a row; the last
/// repeats.
const INTERVAL_DAYS: [i64; 5] = [1, 3, 7, 14, 30];

fn allowed(conn: &Connection) -> Result<()> {
    no_attempt_in_progress(conn, Surface::CourseNotes)
        .map_err(|denied| anyhow::Error::msg(refused(denied)))
}

/// Keeps a question about a lesson, a note, or nothing in particular. It is
/// due at once.
pub fn save_question(conn: &Connection, req: &SaveQuestionRequest) -> Result<()> {
    allowed(conn)?;
    let question = req.question.trim();
    if question.is_empty() || question.chars().count() > MAX_QUESTION_CHARS {
        bail!("a recall question must have 1 to {MAX_QUESTION_CHARS} characters");
    }
    let answer = req
        .answer
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    if answer.is_some_and(|a| a.chars().count() > MAX_ANSWER_CHARS) {
        bail!("an answer can have at most {MAX_ANSWER_CHARS} characters");
    }
    if [Some(question), answer]
        .into_iter()
        .flatten()
        .any(|text| bank_guard::matches_assessment_item(conn, text))
    {
        bail!(refuse(
            ChatErrorCode::AssessmentItem,
            "questions cannot hold assessment questions",
        ));
    }
    let lesson = |course: &str, element: &str| -> Result<Option<(String, String, String)>> {
        Ok(conn
            .query_row(
                "SELECT c.course_id, e.id, e.title FROM course_elements e
                   JOIN course_chapters c ON e.chapter_id = c.id
                  WHERE c.course_id = ?1 AND e.id = ?2",
                [course, element],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    };
    let (course, element, label) = match (&req.note_id, &req.course_id, &req.element_id) {
        (Some(note), _, _) => {
            let Some(note) = crate::notes::get_opt(conn, note).map_err(anyhow::Error::msg)? else {
                bail!("note unavailable");
            };
            let note = note.summary;
            let at = match (&note.source_course_id, &note.element_id) {
                (Some(course), Some(element)) => lesson(course, element)?,
                _ => None,
            };
            match at {
                Some((course, element, title)) => (Some(course), Some(element), title),
                None => (None, None, note.heading),
            }
        }
        (None, Some(course), Some(element)) => match lesson(course, element)? {
            Some((course, element, title)) => (Some(course), Some(element), title),
            None => bail!("lesson unavailable"),
        },
        _ => bail!("choose a lesson or a note"),
    };
    conn.execute(
        "INSERT INTO learner_saved_questions
            (id, question_text, answer, note_id, course_id, element_id, lesson_ref)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            uuid::Uuid::new_v4().to_string(),
            question,
            answer,
            req.note_id,
            course,
            element,
            label
        ],
    )?;
    Ok(())
}

/// The questions being practised, the longest due first.
pub fn questions(conn: &Connection) -> Result<Vec<SavedRecallQuestion>> {
    allowed(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, question_text, answer, note_id, course_id, element_id, COALESCE(lesson_ref, ''),
                strftime('%Y-%m-%dT%H:%M:%SZ', COALESCE(recall_due_at, created_at)) due
           FROM learner_saved_questions
          WHERE status = 'active' ORDER BY due, rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SavedRecallQuestion {
            id: r.get(0)?,
            question_text: r.get(1)?,
            answer: r.get(2)?,
            note_id: r.get(3)?,
            course_id: r.get(4)?,
            element_id: r.get(5)?,
            lesson_title: r.get(6)?,
            due_at: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// How many questions are due now.
pub fn due_count(conn: &Connection) -> Result<u32> {
    allowed(conn)?;
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM learner_saved_questions
          WHERE status = 'active' AND COALESCE(recall_due_at, created_at) <= datetime('now')",
        [],
        |r| r.get(0),
    )?)
}

/// Records how a question went and sets when it comes back.
pub fn review_question(conn: &Connection, id: &str, rating: RecallRating) -> Result<()> {
    allowed(conn)?;
    let step: Option<i64> = conn
        .query_row(
            "SELECT recall_step FROM learner_saved_questions WHERE id = ?1 AND status = 'active'",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(step) = step else {
        bail!("question unavailable");
    };
    let (next_step, wait) = match rating {
        RecallRating::Again => (0, "+10 minutes".to_string()),
        RecallRating::GotIt => {
            let last = INTERVAL_DAYS.len() as i64 - 1;
            let days = INTERVAL_DAYS[step.clamp(0, last) as usize];
            ((step + 1).min(last), format!("+{days} days"))
        }
        RecallRating::Retire => (step, "+0 days".to_string()),
    };
    conn.execute(
        "UPDATE learner_saved_questions
            SET status = ?2, recall_step = ?3, recall_due_at = datetime('now', ?4),
                last_recalled_at = datetime('now'), updated_at = datetime('now')
          WHERE id = ?1",
        params![
            id,
            if rating == RecallRating::Retire {
                "retired"
            } else {
                "active"
            },
            next_step,
            wait
        ],
    )?;
    Ok(())
}

pub fn work(conn: &Connection, did: Option<String>) -> Result<Vec<NotebookWork>> {
    allowed(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, kind, title, body, score FROM (
         SELECT n.id, 'note' kind, n.heading title, n.body, NULL score, n.updated_at at_time
           FROM notes n WHERE n.trashed_at IS NULL
         UNION ALL SELECT a.id, 'attempt', COALESCE(s.name, a.skill_id), NULL, a.score, a.graded_at
           FROM assessment_attempts a LEFT JOIN skills s ON s.id = a.skill_id WHERE a.subject_did = ?1 AND a.graded_at IS NOT NULL AND a.score IS NOT NULL
         UNION ALL SELECT es.id, 'attempt', el.title, NULL, es.score, es.created_at FROM element_submissions es
           JOIN course_elements el ON el.id = es.element_id
         UNION ALL SELECT el.id, 'lesson', el.title, NULL, NULL, en.enrolled_at FROM course_elements el
           JOIN course_chapters ch ON ch.id = el.chapter_id JOIN enrollments en ON en.course_id = ch.course_id
           WHERE en.status != 'dropped'
         UNION ALL SELECT a.id, 'activity', a.title, NULL, NULL, a.scheduled_day FROM family_activities a
           JOIN family_activity_participants p ON p.activity_id = a.id WHERE p.child_key = ?1 AND p.completion_state = 'open'
         ) ORDER BY at_time DESC, id",
    )?;
    let rows = stmt.query_map([did], |r| {
        Ok(NotebookWork {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            body: r.get(3)?,
            score: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_chat::turn::fixtures::{add_bank_item, attempt, db, BANK_ITEM};

    fn ask(conn: &Connection, question: &str, answer: &str) -> Result<()> {
        save_question(
            conn,
            &SaveQuestionRequest {
                question: question.into(),
                answer: Some(answer.into()),
                course_id: Some("course".into()),
                element_id: Some("lesson".into()),
                note_id: None,
            },
        )
    }

    /// Whole days until the only question is due.
    fn days_left(conn: &Connection) -> i64 {
        conn.query_row(
            "SELECT round(julianday(recall_due_at) - julianday('now')) FROM learner_saved_questions",
            [],
            |r| r.get::<_, f64>(0),
        )
        .unwrap() as i64
    }

    #[test]
    fn a_remembered_question_comes_back_later_each_time() {
        let conn = db();
        ask(
            &conn,
            "Why is merge sort stable?",
            "Ties take the left item.",
        )
        .unwrap();
        let id = questions(&conn).unwrap()[0].id.clone();
        assert_eq!(due_count(&conn).unwrap(), 1);
        for days in [1, 3, 7, 14, 30, 30] {
            review_question(&conn, &id, RecallRating::GotIt).unwrap();
            assert_eq!(days_left(&conn), days);
        }
        review_question(&conn, &id, RecallRating::Again).unwrap();
        assert_eq!(days_left(&conn), 0);
        assert_eq!(due_count(&conn).unwrap(), 0, "not for another ten minutes");
        review_question(&conn, &id, RecallRating::GotIt).unwrap();
        assert_eq!(days_left(&conn), 1, "forgetting starts the steps again");
        review_question(&conn, &id, RecallRating::Retire).unwrap();
        assert!(questions(&conn).unwrap().is_empty());
        assert!(review_question(&conn, &id, RecallRating::GotIt).is_err());
    }

    #[test]
    fn an_answer_is_a_copy_of_the_note() {
        let conn = db();
        let note = crate::notes::create(
            &conn,
            &crate::notes::CreateNoteRequest {
                body: "Ties take the left item.".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let id = note.summary.id;
        save_question(
            &conn,
            &SaveQuestionRequest {
                question: "Which item goes first?".into(),
                answer: Some(note.body),
                note_id: Some(id.clone()),
                course_id: None,
                element_id: None,
            },
        )
        .unwrap();
        crate::notes::update(&conn, &id, None, "Something else", None).unwrap();
        let saved = questions(&conn).unwrap().remove(0);
        assert_eq!(saved.answer.as_deref(), Some("Ties take the left item."));
        assert_eq!(saved.note_id, Some(id));
        assert_eq!(saved.course_id, None);
    }

    #[test]
    fn questions_follow_the_assessment_rules() {
        let conn = db();
        add_bank_item(&conn);
        assert!(ask(&conn, BANK_ITEM, "x").is_err());
        assert!(ask(&conn, "x?", BANK_ITEM).is_err());
        ask(&conn, "Why?", "Because.").unwrap();
        let id = questions(&conn).unwrap()[0].id.clone();
        attempt(&conn, "attempt");
        assert!(ask(&conn, "Another?", "No.").is_err());
        assert!(questions(&conn).is_err());
        assert!(review_question(&conn, &id, RecallRating::GotIt).is_err());
    }
}
