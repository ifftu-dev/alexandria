use crate::ai_access::{no_attempt_in_progress, Surface};
use crate::ai_chat::vocab::refused;
use crate::domain::guardian::{NotebookWork, SavedRecallQuestion};
use anyhow::{bail, Result};
use rusqlite::{params, Connection};

pub fn save_question(conn: &Connection, course: &str, element: &str, question: &str) -> Result<()> {
    let question = question.trim();
    if question.is_empty() || question.chars().count() > 1000 {
        bail!("a recall question must have 1 to 1000 characters");
    }
    let changed = conn.execute(
        "INSERT INTO learner_saved_questions (id, question_text, course_id, element_id, lesson_ref)
         SELECT ?1, ?2, c.course_id, e.id, e.title FROM course_elements e
         JOIN course_chapters c ON e.chapter_id = c.id WHERE c.course_id = ?3 AND e.id = ?4",
        params![uuid::Uuid::new_v4().to_string(), question, course, element],
    )?;
    if changed == 0 {
        bail!("lesson unavailable");
    }
    Ok(())
}

pub fn questions(conn: &Connection) -> Result<Vec<SavedRecallQuestion>> {
    no_attempt_in_progress(conn, Surface::CourseNotes)
        .map_err(|denied| anyhow::Error::msg(refused(denied)))?;
    let mut stmt = conn.prepare(
        "SELECT id, question_text, course_id, element_id, COALESCE(lesson_ref, '') FROM learner_saved_questions
         WHERE status = 'active' ORDER BY COALESCE(last_recalled_at, created_at), rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SavedRecallQuestion {
            id: r.get(0)?,
            question_text: r.get(1)?,
            course_id: r.get(2)?,
            element_id: r.get(3)?,
            lesson_title: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn review_question(conn: &Connection, id: &str, retire: bool) -> Result<()> {
    let updated = conn.execute(
        "UPDATE learner_saved_questions SET status = ?2, last_recalled_at = datetime('now'), updated_at = datetime('now')
         WHERE id = ?1 AND status = 'active'", params![id, if retire { "retired" } else { "active" }],
    )?;
    if updated == 0 {
        bail!("question unavailable");
    }
    Ok(())
}

pub fn work(conn: &Connection, did: Option<String>) -> Result<Vec<NotebookWork>> {
    no_attempt_in_progress(conn, Surface::CourseNotes)
        .map_err(|denied| anyhow::Error::msg(refused(denied)))?;
    let mut stmt = conn.prepare(
        "SELECT id, kind, title, body, score FROM (
         SELECT n.id, 'note' kind, COALESCE(el.title, c.title) title, n.body, NULL score, n.updated_at at_time
           FROM course_notes n JOIN enrollments en ON en.id = n.enrollment_id JOIN courses c ON c.id = en.course_id
           LEFT JOIN course_elements el ON el.id = n.element_id WHERE n.deleted_at IS NULL AND n.body IS NOT NULL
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
