//! Course notes: the learner's universal notebook across courses, lessons,
//! sub-screens, and video timestamps.
//!
//! Notes can be written directly by the learner from the course player or
//! notebook, or saved from AI chat (when a chat note cites a lesson, or when
//! the learner allows a proposed course note). Notes are hidden while an
//! assessment is in progress, like chat itself, and may never hold assessment
//! items.
//!
//! `course_notes` syncs between the learner's devices as full snapshots
//! without deletions, so a delete keeps the row as a tombstone with its text
//! cleared and a fresh `updated_at`, which wins on the other devices.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::ai_access::{self, Surface};
use crate::ai_chat::vocab::{refuse, refused, ChatErrorCode};
use crate::ai_chat::{artifact, bank_guard, store as chat_store};

/// Most characters of a note shown as its preview.
const PREVIEW_CHARS: usize = 160;
/// Most notes listed in a single query.
const MAX_LISTED: usize = 500;
/// Longest body a learner can store in a single note.
const MAX_BODY_CHARS: usize = 32_000;
/// Longest optional note title / anchor label.
const MAX_LABEL_CHARS: usize = 200;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CourseNote {
    pub id: String,
    pub course_id: String,
    pub course_title: Option<String>,
    pub element_id: Option<String>,
    pub element_title: Option<String>,
    pub title: Option<String>,
    pub body: String,
    pub origin: Option<String>,
    pub anchor_kind: String,
    pub anchor_label: Option<String>,
    pub anchor_subscreen: Option<String>,
    pub video_timestamp_seconds: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCourseNoteRequest {
    pub course_id: String,
    pub element_id: Option<String>,
    pub title: Option<String>,
    pub body: String,
    pub anchor_kind: Option<String>,
    pub anchor_label: Option<String>,
    pub anchor_subscreen: Option<String>,
    pub video_timestamp_seconds: Option<i64>,
    pub video_duration_seconds: Option<f64>,
}

fn preview(body: &str) -> String {
    body.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(PREVIEW_CHARS)
        .collect()
}

fn clean_opt(value: Option<&str>, max_chars: usize) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(max_chars).collect())
}

fn normalize_anchor_kind(
    requested: Option<&str>,
    has_element: bool,
    has_subscreen: bool,
    has_video_ts: bool,
) -> &'static str {
    match requested {
        Some("video_timestamp") if has_video_ts => "video_timestamp",
        Some("subscreen") if has_subscreen => "subscreen",
        Some("element") if has_element => "element",
        Some("course") => "course",
        _ => {
            if has_video_ts {
                "video_timestamp"
            } else if has_subscreen {
                "subscreen"
            } else if has_element {
                "element"
            } else {
                "course"
            }
        }
    }
}

fn format_timestamp(seconds: i64) -> String {
    let s = seconds.max(0);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let rem = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{rem:02}")
    } else {
        format!("{m:02}:{rem:02}")
    }
}

const NOTE_COLUMNS: &str = "\
n.id, e.course_id, c.title, n.element_id, el.title, n.preview_text, n.body, n.origin, \
COALESCE(n.anchor_kind, CASE WHEN n.video_timestamp_seconds IS NOT NULL THEN 'video_timestamp' WHEN n.element_id IS NOT NULL THEN 'element' ELSE 'course' END), \
n.anchor_label, n.anchor_subscreen, n.video_timestamp_seconds, n.created_at, n.updated_at";

fn note_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CourseNote> {
    Ok(CourseNote {
        id: r.get(0)?,
        course_id: r.get(1)?,
        course_title: r.get(2)?,
        element_id: r.get(3)?,
        element_title: r.get(4)?,
        title: r.get(5)?,
        body: r.get(6)?,
        origin: r.get(7)?,
        anchor_kind: r.get(8)?,
        anchor_label: r.get(9)?,
        anchor_subscreen: r.get(10)?,
        video_timestamp_seconds: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

fn note(conn: &Connection, id: &str) -> Result<CourseNote, String> {
    get_opt(conn, id)?.ok_or_else(|| refuse(ChatErrorCode::NotFound, "no such note"))
}

/// Reads a single live note by id without failing when absent.
pub fn get_opt(conn: &Connection, id: &str) -> Result<Option<CourseNote>, String> {
    conn.query_row(
        &format!(
            "SELECT {NOTE_COLUMNS} FROM course_notes n
               JOIN enrollments e ON e.id = n.enrollment_id
               LEFT JOIN courses c ON c.id = e.course_id
               LEFT JOIN course_elements el ON el.id = n.element_id
              WHERE n.id = ?1 AND n.deleted_at IS NULL AND n.body IS NOT NULL"
        ),
        [id],
        note_row,
    )
    .optional()
    .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be read"))
}

/// Look up a course's title for notebook attachment labels.
pub fn course_title(conn: &Connection, course_id: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT title FROM courses WHERE id = ?1",
        [course_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|_| refuse(ChatErrorCode::StorageError, "the course could not be read"))
}

/// A course's notes, newest first.
pub fn list(conn: &Connection, course_id: &str) -> Result<Vec<CourseNote>, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {NOTE_COLUMNS} FROM course_notes n
               JOIN enrollments e ON e.id = n.enrollment_id
               LEFT JOIN courses c ON c.id = e.course_id
               LEFT JOIN course_elements el ON el.id = n.element_id
              WHERE e.course_id = ?1 AND n.deleted_at IS NULL AND n.body IS NOT NULL
              ORDER BY n.updated_at DESC, n.id LIMIT {MAX_LISTED}"
        ))
        .map_err(|_| refuse(ChatErrorCode::StorageError, "notes could not be read"))?;
    let rows = stmt
        .query_map([course_id], note_row)
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|_| refuse(ChatErrorCode::StorageError, "notes could not be read"))?;
    Ok(rows)
}

/// All of the learner's notes across every course, newest first.
pub fn list_all(conn: &Connection) -> Result<Vec<CourseNote>, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {NOTE_COLUMNS} FROM course_notes n
               JOIN enrollments e ON e.id = n.enrollment_id
               LEFT JOIN courses c ON c.id = e.course_id
               LEFT JOIN course_elements el ON el.id = n.element_id
              WHERE n.deleted_at IS NULL AND n.body IS NOT NULL
              ORDER BY n.updated_at DESC, n.id LIMIT {MAX_LISTED}"
        ))
        .map_err(|_| refuse(ChatErrorCode::StorageError, "notes could not be read"))?;
    let rows = stmt
        .query_map([], note_row)
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|_| refuse(ChatErrorCode::StorageError, "notes could not be read"))?;
    Ok(rows)
}

/// Create a learner-authored note anchored to a course, element, sub-screen,
/// or video timestamp. Automatically creates an active enrollment row if the
/// learner is taking a tutorial or course not yet explicitly enrolled.
pub fn create_note(conn: &Connection, req: &CreateCourseNoteRequest) -> Result<CourseNote, String> {
    if !conn.is_autocommit() {
        return create_note_checked(conn, req);
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    let created = create_note_checked(&tx, req)?;
    tx.commit()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    Ok(created)
}

fn create_note_checked(
    conn: &Connection,
    req: &CreateCourseNoteRequest,
) -> Result<CourseNote, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(refuse(
            ChatErrorCode::InvalidInput,
            "write something before saving a note",
        ));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(refuse(ChatErrorCode::InvalidInput, "this note is too long"));
    }
    if bank_guard::matches_assessment_item(conn, body) {
        return Err(refuse(
            ChatErrorCode::AssessmentItem,
            "notes cannot hold assessment questions",
        ));
    }
    if let Some(ts) = req.video_timestamp_seconds {
        if ts < 0 {
            return Err(refuse(
                ChatErrorCode::InvalidInput,
                "video timestamp must be non-negative",
            ));
        }
    }

    let enrollment_id = match conn
        .query_row(
            "SELECT id FROM enrollments WHERE course_id = ?1 AND status != 'dropped'
              ORDER BY enrolled_at DESC, id LIMIT 1",
            [&req.course_id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "enrollments could not be read"))?
    {
        Some(id) => id,
        None => {
            let course_exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM courses WHERE id = ?1)",
                    [&req.course_id],
                    |r| r.get(0),
                )
                .map_err(|_| refuse(ChatErrorCode::StorageError, "the course could not be read"))?;
            if !course_exists {
                return Err(refuse(ChatErrorCode::NotFound, "no such course"));
            }
            let new_enrollment = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO enrollments (id, course_id, status) VALUES (?1, ?2, 'active')",
                params![new_enrollment, req.course_id],
            )
            .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
            new_enrollment
        }
    };

    let (element_id, chapter_id): (Option<String>, Option<String>) = match req
        .element_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(el_id) => conn
            .query_row(
                "SELECT el.id, el.chapter_id FROM course_elements el
                   JOIN course_chapters ch ON ch.id = el.chapter_id
                  WHERE el.id = ?1 AND ch.course_id = ?2",
                params![el_id, req.course_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| refuse(ChatErrorCode::StorageError, "the lesson could not be read"))?
            .unzip(),
        None => (None, None),
    };

    let anchor_subscreen = clean_opt(req.anchor_subscreen.as_deref(), MAX_LABEL_CHARS);
    let anchor_label = clean_opt(req.anchor_label.as_deref(), MAX_LABEL_CHARS);
    let video_ts = req.video_timestamp_seconds;
    let anchor_kind = normalize_anchor_kind(
        req.anchor_kind.as_deref(),
        element_id.is_some(),
        anchor_subscreen.is_some(),
        video_ts.is_some(),
    );
    let title = clean_opt(req.title.as_deref(), MAX_LABEL_CHARS).unwrap_or_else(|| preview(body));
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO course_notes
            (id, enrollment_id, chapter_id, element_id, video_timestamp_seconds,
             preview_text, body, origin, anchor_kind, anchor_label, anchor_subscreen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'learner', ?8, ?9, ?10)",
        params![
            id,
            enrollment_id,
            chapter_id,
            element_id,
            video_ts,
            title,
            body,
            anchor_kind,
            anchor_label,
            anchor_subscreen,
        ],
    )
    .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    note(conn, &id)
}

/// Update an existing note's title and body.
pub fn update_note(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
    body: &str,
) -> Result<CourseNote, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    let body = body.trim();
    if body.is_empty() {
        return Err(refuse(
            ChatErrorCode::InvalidInput,
            "write something before saving a note",
        ));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(refuse(ChatErrorCode::InvalidInput, "this note is too long"));
    }
    if bank_guard::matches_assessment_item(conn, body) {
        return Err(refuse(
            ChatErrorCode::AssessmentItem,
            "notes cannot hold assessment questions",
        ));
    }
    let title = clean_opt(title, MAX_LABEL_CHARS).unwrap_or_else(|| preview(body));
    let changed = conn
        .execute(
            "UPDATE course_notes
                SET preview_text = ?2, body = ?3, updated_at = datetime('now')
              WHERE id = ?1 AND deleted_at IS NULL AND body IS NOT NULL",
            params![id, title, body],
        )
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    if changed == 0 {
        return Err(refuse(ChatErrorCode::NotFound, "no such note"));
    }
    note(conn, id)
}

/// Deletes a note, leaving a tombstone that syncs.
pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    let changed = conn
        .execute(
            "UPDATE course_notes
                SET body = NULL, preview_text = NULL, content_cid = NULL,
                    anchor_label = NULL, anchor_subscreen = NULL, video_timestamp_seconds = NULL,
                    deleted_at = datetime('now'), updated_at = datetime('now')
              WHERE id = ?1 AND deleted_at IS NULL",
            [id],
        )
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be deleted"))?;
    if changed == 0 {
        return Err(refuse(ChatErrorCode::NotFound, "no such note"));
    }
    Ok(())
}

/// Formats a single note as plain markdown for AI chat context.
fn format_note_markdown(n: &CourseNote) -> String {
    let mut out = String::new();
    let heading = n
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("Untitled note");
    out.push_str(&format!("### {heading}\n"));
    let mut meta: Vec<String> = Vec::new();
    if let Some(course) = n.course_title.as_deref() {
        meta.push(format!("Course: {course}"));
    }
    if let Some(el) = n.element_title.as_deref() {
        meta.push(format!("Lesson: {el}"));
    }
    if let Some(ts) = n.video_timestamp_seconds {
        let mut anchor = format!("Timestamp: {}", format_timestamp(ts));
        if let Some(lbl) = n.anchor_label.as_deref() {
            anchor.push_str(&format!(" ({lbl})"));
        }
        meta.push(anchor);
    } else if let Some(lbl) = n.anchor_label.as_deref() {
        meta.push(format!("Section: {lbl}"));
    }
    if !meta.is_empty() {
        out.push_str(&format!("*{}*\n\n", meta.join(" · ")));
    }
    out.push_str(&n.body);
    out
}

/// Renders one note for AI chat context, returning `(text, truncated)`.
pub fn render_note_for_chat(
    conn: &Connection,
    note_id: &str,
    max_chars: usize,
) -> Result<Option<(String, bool)>, String> {
    let Some(n) = get_opt(conn, note_id)? else {
        return Ok(None);
    };
    let rendered = format_note_markdown(&n);
    if rendered.chars().count() > max_chars {
        Ok(Some((rendered.chars().take(max_chars).collect(), true)))
    } else {
        Ok(Some((rendered, false)))
    }
}

/// Renders the learner's entire notebook (or one course's notes) for AI chat
/// context, returning `(text, truncated)`.
pub fn render_notebook_for_chat(
    conn: &Connection,
    course_id: Option<&str>,
    max_chars: usize,
) -> Result<(String, bool), String> {
    let notes = match course_id {
        Some(cid) => list(conn, cid)?,
        None => list_all(conn)?,
    };
    if notes.is_empty() {
        return Ok((
            "The learner's notebook currently has no saved notes.".to_string(),
            false,
        ));
    }
    let mut out = String::new();
    let mut chars_used = 0usize;
    let mut truncated = false;
    for (idx, n) in notes.iter().enumerate() {
        let entry = format_note_markdown(n);
        let sep = if idx == 0 { "" } else { "\n\n---\n\n" };
        let needed = sep.chars().count() + entry.chars().count();
        if chars_used + needed > max_chars {
            let remaining = max_chars.saturating_sub(chars_used + sep.chars().count());
            if remaining > 32 {
                out.push_str(sep);
                out.extend(entry.chars().take(remaining));
            }
            truncated = true;
            break;
        }
        out.push_str(sep);
        out.push_str(&entry);
        chars_used += needed;
    }
    Ok((out, truncated))
}

/// Copies a saved chat note into the course of the first lesson it cites.
/// Copying the same note to the same lesson twice keeps one course note.
pub fn save_from_chat(conn: &Connection, artifact_id: &str) -> Result<CourseNote, String> {
    ai_access::no_attempt_in_progress(conn, Surface::ChatState).map_err(refused)?;
    let item = chat_store::artifact(conn, artifact_id).map_err(|e| e.to_string())?;
    let artifact::Body::Note { text } = &item.body else {
        return Err(refuse(
            ChatErrorCode::InvalidInput,
            "only a note can be saved to a course",
        ));
    };
    if item.status != "saved" {
        return Err(refuse(ChatErrorCode::InvalidInput, "save the note first"));
    }
    let Some(lesson) = item.sources.iter().find(|s| s.kind == "lesson") else {
        return Err(refuse(
            ChatErrorCode::NoLesson,
            "this note does not cite a lesson",
        ));
    };
    let title = if item.title.is_empty() {
        preview(text)
    } else {
        item.title.clone()
    };
    insert(conn, &lesson.course_id, &lesson.element_id, &title, text)
}

/// Adds a note from chat to a course, at a lesson. The learner must be
/// taking the course. The same text at the same lesson is kept once.
///
/// Refused during an attempt (not flagged here: callers apply their own
/// check first, which flags where it should) and for text that holds an
/// assessment item. Both checks run in the same transaction as the write:
/// the caller's, or one of its own when the caller has none.
pub fn insert(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    title: &str,
    text: &str,
) -> Result<CourseNote, String> {
    if !conn.is_autocommit() {
        return insert_checked(conn, course_id, element_id, title, text);
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    let note = insert_checked(&tx, course_id, element_id, title, text)?;
    tx.commit()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    Ok(note)
}

fn insert_checked(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    title: &str,
    text: &str,
) -> Result<CourseNote, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    if bank_guard::matches_assessment_item(conn, text) {
        return Err(refuse(
            ChatErrorCode::AssessmentItem,
            "notes cannot hold assessment questions",
        ));
    }
    let enrollment: Option<String> = conn
        .query_row(
            "SELECT id FROM enrollments WHERE course_id = ?1 AND status != 'dropped'
              ORDER BY enrolled_at DESC, id LIMIT 1",
            [course_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "enrollments could not be read"))?;
    let Some(enrollment) = enrollment else {
        return Err(refuse(
            ChatErrorCode::NotEnrolled,
            "enroll in the course to keep notes there",
        ));
    };
    // The lesson may have been removed from the course since; the note then
    // belongs to the course without a lesson.
    let element: Option<(String, String)> = conn
        .query_row(
            "SELECT el.id, el.chapter_id FROM course_elements el
               JOIN course_chapters ch ON ch.id = el.chapter_id
              WHERE el.id = ?1 AND ch.course_id = ?2",
            params![element_id, course_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "the lesson could not be read"))?;
    let (element_id, chapter_id) = element.unzip();
    let anchor_kind = if element_id.is_some() {
        "element"
    } else {
        "course"
    };

    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM course_notes
              WHERE enrollment_id = ?1 AND element_id IS ?2 AND body = ?3 AND deleted_at IS NULL",
            params![enrollment, element_id, text],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| refuse(ChatErrorCode::StorageError, "notes could not be read"))?;
    if let Some(id) = existing {
        return note(conn, &id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO course_notes (id, enrollment_id, chapter_id, element_id, preview_text, body, origin, anchor_kind)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'chat', ?7)",
        params![id, enrollment, chapter_id, element_id, title, text, anchor_kind],
    )
    .map_err(|_| refuse(ChatErrorCode::StorageError, "the note could not be saved"))?;
    note(conn, &id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_chat::store::SourceRef;

    const NOW: &str = "2026-10-24T12:00:00Z";

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for (_, _, sql) in crate::db::schema::MIGRATIONS {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO courses(id, title, author_address, status)
                  VALUES ('course', 'Probability', 'author', 'published');
             INSERT INTO course_chapters(id, course_id, title, position)
                  VALUES ('ch', 'course', 'Chapter 2', 0);
             INSERT INTO course_elements(id, chapter_id, title, element_type, content_inline, position)
                  VALUES ('lesson', 'ch', 'Conditional probability', 'text', 'P(A|B)', 0);",
        )
        .unwrap();
        conn
    }

    fn chat_note(conn: &Connection, id: &str, sources: &[SourceRef]) {
        chat_store::create_thread(conn, "t", Some("c1"), None, NOW).ok();
        let body = serde_json::to_string(&artifact::Body::Note {
            text: "Bayes: update a prior with evidence.".into(),
        })
        .unwrap();
        conn.execute(
            "INSERT INTO chat_artifacts (id, kind, status, title, body_json, sources_json, created_at, updated_at)
             VALUES (?1, 'note', 'saved', 'Bayes rule', ?2, ?3, ?4, ?4)",
            params![id, body, serde_json::to_string(sources).unwrap(), NOW],
        )
        .unwrap();
    }

    fn lesson() -> SourceRef {
        SourceRef {
            id: "S1".into(),
            kind: "lesson".into(),
            label: "Conditional probability".into(),
            course_id: "course".into(),
            element_id: "lesson".into(),
        }
    }

    #[test]
    fn a_chat_note_lands_on_its_lesson_once_and_a_delete_leaves_a_tombstone() {
        let conn = db();
        chat_note(&conn, "a1", &[lesson()]);
        let err = save_from_chat(&conn, "a1").unwrap_err();
        assert!(err.starts_with("not_enrolled"), "{err}");

        conn.execute_batch("INSERT INTO enrollments(id, course_id) VALUES ('en', 'course');")
            .unwrap();
        let saved = save_from_chat(&conn, "a1").unwrap();
        assert_eq!(saved.element_id.as_deref(), Some("lesson"));
        assert_eq!(
            saved.element_title.as_deref(),
            Some("Conditional probability")
        );
        assert_eq!(saved.course_title.as_deref(), Some("Probability"));
        assert_eq!(saved.title.as_deref(), Some("Bayes rule"));
        assert_eq!(saved.origin.as_deref(), Some("chat"));
        assert_eq!(saved.anchor_kind, "element");
        assert_eq!(
            save_from_chat(&conn, "a1").unwrap().id,
            saved.id,
            "saved once"
        );
        assert_eq!(list(&conn, "course").unwrap(), vec![saved.clone()]);

        delete(&conn, &saved.id).unwrap();
        assert!(list(&conn, "course").unwrap().is_empty());
        assert!(delete(&conn, &saved.id).is_err());
        let (body, deleted): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT body, deleted_at FROM course_notes WHERE id = ?1",
                [&saved.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(body, None, "the text is gone");
        assert!(deleted.is_some(), "the row stays so the delete syncs");
    }

    #[test]
    fn learner_can_create_anchored_notes_update_and_render_notebook_for_chat() {
        let conn = db();
        // Auto-enrolls if not yet enrolled (e.g., tutorial or reading).
        let video_note = create_note(
            &conn,
            &CreateCourseNoteRequest {
                course_id: "course".into(),
                element_id: Some("lesson".into()),
                title: Some("Tree diagram tip".into()),
                body: "Multiply along branches, add across outcomes.".into(),
                anchor_kind: Some("video_timestamp".into()),
                anchor_label: Some("Worked Example".into()),
                anchor_subscreen: None,
                video_timestamp_seconds: Some(142),
                video_duration_seconds: Some(300.0),
            },
        )
        .unwrap();
        assert_eq!(video_note.anchor_kind, "video_timestamp");
        assert_eq!(video_note.video_timestamp_seconds, Some(142));
        assert_eq!(video_note.anchor_label.as_deref(), Some("Worked Example"));
        assert_eq!(video_note.origin.as_deref(), Some("learner"));

        let sub_note = create_note(
            &conn,
            &CreateCourseNoteRequest {
                course_id: "course".into(),
                element_id: Some("lesson".into()),
                title: None,
                body: "Remember P(B) > 0 for conditioning.".into(),
                anchor_kind: Some("subscreen".into()),
                anchor_label: Some("Definition of P(A|B)".into()),
                anchor_subscreen: Some("definition-of-p-a-b".into()),
                video_timestamp_seconds: None,
                video_duration_seconds: None,
            },
        )
        .unwrap();
        assert_eq!(sub_note.anchor_kind, "subscreen");
        assert_eq!(
            sub_note.anchor_subscreen.as_deref(),
            Some("definition-of-p-a-b")
        );

        let updated = update_note(
            &conn,
            &sub_note.id,
            Some("Non-zero denominator"),
            "Always check P(B) > 0 before dividing.",
        )
        .unwrap();
        assert_eq!(updated.title.as_deref(), Some("Non-zero denominator"));
        assert_eq!(updated.body, "Always check P(B) > 0 before dividing.");

        let all = list_all(&conn).unwrap();
        assert_eq!(all.len(), 2);

        let (single, truncated) = render_note_for_chat(&conn, &video_note.id, 10_000)
            .unwrap()
            .unwrap();
        assert!(!truncated);
        assert!(single.contains("Tree diagram tip"));
        assert!(single.contains("02:22"));
        assert!(single.contains("Worked Example"));

        let (notebook, nb_trunc) = render_notebook_for_chat(&conn, None, 10_000).unwrap();
        assert!(!nb_trunc);
        assert!(notebook.contains("Tree diagram tip"));
        assert!(notebook.contains("Non-zero denominator"));
    }

    #[test]
    fn only_saved_notes_citing_a_lesson_can_go_to_a_course() {
        let conn = db();
        conn.execute_batch("INSERT INTO enrollments(id, course_id) VALUES ('en', 'course');")
            .unwrap();
        chat_note(&conn, "uncited", &[]);
        assert!(save_from_chat(&conn, "uncited")
            .unwrap_err()
            .starts_with("no_lesson"));
        chat_note(&conn, "draft", &[lesson()]);
        conn.execute(
            "UPDATE chat_artifacts SET status = 'proposed' WHERE id = 'draft'",
            [],
        )
        .unwrap();
        assert!(save_from_chat(&conn, "draft").is_err());
        assert!(save_from_chat(&conn, "missing").is_err());
    }

    #[test]
    fn a_note_is_never_written_during_an_attempt_or_with_an_assessment_item() {
        use crate::ai_chat::turn::fixtures::{add_bank_item, attempt, db, BANK_ITEM};
        let conn = db();
        conn.execute_batch("INSERT INTO enrollments(id, course_id) VALUES ('en', 'course');")
            .unwrap();
        add_bank_item(&conn);
        let err = insert(&conn, "course", "lesson", "Q", BANK_ITEM).unwrap_err();
        assert!(err.starts_with("assessment_item"), "{err}");
        let err = create_note(
            &conn,
            &CreateCourseNoteRequest {
                course_id: "course".into(),
                element_id: Some("lesson".into()),
                title: None,
                body: BANK_ITEM.into(),
                anchor_kind: None,
                anchor_label: None,
                anchor_subscreen: None,
                video_timestamp_seconds: None,
                video_duration_seconds: None,
            },
        )
        .unwrap_err();
        assert!(err.starts_with("assessment_item"), "{err}");
        attempt(&conn, "attempt");
        let err = insert(&conn, "course", "lesson", "Bayes", "Update a prior.").unwrap_err();
        assert!(err.starts_with("assessment_active"), "{err}");
        // Inside a caller's transaction too.
        let tx = conn.unchecked_transaction().unwrap();
        assert!(insert(&tx, "course", "lesson", "Bayes", "Update a prior.").is_err());
        drop(tx);
        let notes: i64 = conn
            .query_row("SELECT COUNT(*) FROM course_notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(notes, 0);
    }

    #[test]
    fn notes_are_hidden_during_an_assessment() {
        let conn = db();
        conn.execute("INSERT INTO integrity_sessions(id) VALUES ('attempt')", [])
            .unwrap();
        let err = list(&conn, "course").unwrap_err();
        assert!(err.contains("assessment"), "{err}");
        let err = list_all(&conn).unwrap_err();
        assert!(err.contains("assessment"), "{err}");
    }
}
