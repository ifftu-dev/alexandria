//! IPC commands for chapter CRUD.
//!
//! Chapters belong to courses and contain elements. Ordered by
//! `position` (0-indexed).

use super::authorship::{require_author, CourseRow};
use crate::profile::scope::ProfileState as State;
use rusqlite::params;

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course::{Chapter, CreateChapterRequest, UpdateChapterRequest};
use crate::AppState;

/// List all chapters for a course, ordered by position.
#[tauri::command]
pub async fn list_chapters(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Vec<Chapter>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "chapters.list",
            move |db| list_chapters_db(db, &course_id),
        )
        .await
}

fn list_chapters_db(db: &crate::db::Database, course_id: &str) -> Result<Vec<Chapter>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, course_id, title, description, position \
             FROM course_chapters WHERE course_id = ?1 ORDER BY position ASC",
        )
        .map_err(|e| e.to_string())?;

    let chapters = stmt
        .query_map(params![course_id], |row| {
            Ok(Chapter {
                id: row.get(0)?,
                course_id: row.get(1)?,
                title: row.get(2)?,
                description: row.get(3)?,
                position: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(chapters)
}

/// Create a new chapter in a course.
///
/// The chapter is appended at the end (highest position + 1).
#[tauri::command]
pub async fn create_chapter(
    state: State<'_, AppState>,
    course_id: String,
    req: CreateChapterRequest,
) -> Result<Chapter, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "chapters.create",
            move |db| create_chapter_db(db, course_id, req),
        )
        .await
}

fn create_chapter_db(
    db: &crate::db::Database,
    course_id: String,
    req: CreateChapterRequest,
) -> Result<Chapter, String> {
    require_author(db.conn(), CourseRow::Course(&course_id))?;
    // Get the next position
    let next_pos: i64 = db
        .conn()
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM course_chapters WHERE course_id = ?1",
            params![course_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    let id = entity_id(&[&course_id, &req.title, &next_pos.to_string()]);

    db.conn()
        .execute(
            "INSERT INTO course_chapters (id, course_id, title, description, position) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, course_id, req.title, req.description, next_pos],
        )
        .map_err(|e| e.to_string())?;

    // Mark course as modified
    db.conn()
        .execute(
            "UPDATE courses SET updated_at = datetime('now') WHERE id = ?1",
            params![course_id],
        )
        .map_err(|e| e.to_string())?;

    Ok(Chapter {
        id,
        course_id,
        title: req.title,
        description: req.description,
        position: next_pos,
    })
}

/// Update an existing chapter.
#[tauri::command]
pub async fn update_chapter(
    state: State<'_, AppState>,
    chapter_id: String,
    req: UpdateChapterRequest,
) -> Result<Chapter, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "chapters.update",
            move |db| update_chapter_db(db, &chapter_id, req),
        )
        .await
}

fn update_chapter_db(
    db: &crate::db::Database,
    chapter_id: &str,
    req: UpdateChapterRequest,
) -> Result<Chapter, String> {
    require_author(db.conn(), CourseRow::Chapter(chapter_id))?;
    let mut set_clauses = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(ref title) = req.title {
        set_clauses.push("title = ?");
        values.push(Box::new(title.clone()));
    }
    if let Some(ref desc) = req.description {
        set_clauses.push("description = ?");
        values.push(Box::new(desc.clone()));
    }
    if let Some(pos) = req.position {
        set_clauses.push("position = ?");
        values.push(Box::new(pos));
    }

    if set_clauses.is_empty() {
        return Err("no fields to update".into());
    }

    values.push(Box::new(chapter_id.to_owned()));

    let sql = format!(
        "UPDATE course_chapters SET {} WHERE id = ?",
        set_clauses.join(", ")
    );

    let params: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();

    let rows = db
        .conn()
        .execute(&sql, params.as_slice())
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("chapter not found".into());
    }

    // Return updated chapter
    db.conn()
        .query_row(
            "SELECT id, course_id, title, description, position \
             FROM course_chapters WHERE id = ?1",
            params![chapter_id],
            |row| {
                Ok(Chapter {
                    id: row.get(0)?,
                    course_id: row.get(1)?,
                    title: row.get(2)?,
                    description: row.get(3)?,
                    position: row.get(4)?,
                })
            },
        )
        .map_err(|e| e.to_string())
}

/// Rewrite the positions of a course's chapters to match `ordered_ids`.
/// Must be an exact permutation of the course's chapter ids.
pub(crate) fn reorder_chapters_impl(
    conn: &rusqlite::Connection,
    course_id: &str,
    ordered_ids: &[String],
) -> Result<(), String> {
    require_author(conn, CourseRow::Course(course_id))?;
    let existing: Vec<String> = conn
        .prepare("SELECT id FROM course_chapters WHERE course_id = ?1")
        .map_err(|e| e.to_string())?
        .query_map(params![course_id], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut expected: Vec<&str> = existing.iter().map(String::as_str).collect();
    let mut given: Vec<&str> = ordered_ids.iter().map(String::as_str).collect();
    expected.sort_unstable();
    given.sort_unstable();
    if expected != given {
        return Err("ordered_ids must be a permutation of the course's chapter ids".into());
    }

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (pos, id) in ordered_ids.iter().enumerate() {
        tx.execute(
            "UPDATE course_chapters SET position = ?1 WHERE id = ?2 AND course_id = ?3",
            params![pos as i64, id, course_id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// Reorder all chapters within a course (drag-and-drop persistence).
#[tauri::command]
pub async fn reorder_chapters(
    state: State<'_, AppState>,
    course_id: String,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "chapters.reorder",
            move |db| reorder_chapters_impl(db.conn(), &course_id, &ordered_ids),
        )
        .await
}

/// Copy every lesson of one of the author's own courses or tutorials into a
/// new chapter at the end of another of their own courses, titled after the
/// source. The source is left as it is. Lessons keep their content, plugin
/// binding, skill tags and video chapter markers.
#[tauri::command]
pub async fn copy_course_into_chapter(
    state: State<'_, AppState>,
    source_course_id: String,
    target_course_id: String,
) -> Result<Chapter, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "chapters.copy-course",
            move |db| copy_course_into_chapter_db(db.conn(), &source_course_id, &target_course_id),
        )
        .await
}

/// Rows keyed by a lesson that travel with it when it is copied.
pub(super) const LESSON_ROWS: [&str; 2] = ["element_skill_tags", "video_chapters"];

fn copy_course_into_chapter_db(
    conn: &rusqlite::Connection,
    source_course_id: &str,
    target_course_id: &str,
) -> Result<Chapter, String> {
    use rusqlite::OptionalExtension;

    if source_course_id == target_course_id {
        return Err("a course cannot be copied into itself".into());
    }
    let author: String = conn
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("no identity found: {e}"))?;
    let own_title = |course_id: &str| -> Result<Option<String>, String> {
        conn.query_row(
            "SELECT title FROM courses WHERE id = ?1 AND author_address = ?2",
            params![course_id, author],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    };
    let title = own_title(source_course_id)?
        .ok_or_else(|| "only your own courses and tutorials can be copied".to_string())?;
    own_title(target_course_id)?
        .ok_or_else(|| "lessons can only be copied into your own course".to_string())?;

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let position: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM course_chapters WHERE course_id = ?1",
            params![target_course_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let chapter_id = entity_id(&[
        target_course_id,
        source_course_id,
        &title,
        &position.to_string(),
    ]);
    tx.execute(
        "INSERT INTO course_chapters (id, course_id, title, position) VALUES (?1, ?2, ?3, ?4)",
        params![chapter_id, target_course_id, title, position],
    )
    .map_err(|e| e.to_string())?;

    let lessons: Vec<String> = tx
        .prepare(
            "SELECT e.id FROM course_elements e JOIN course_chapters c ON c.id = e.chapter_id \
             WHERE c.course_id = ?1 ORDER BY c.position, e.position",
        )
        .and_then(|mut stmt| {
            stmt.query_map(params![source_course_id], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    let copied = carried_columns(
        &tx,
        "course_elements",
        &["id", "chapter_id", "position", "created_at"],
    )?;
    for (index, lesson) in lessons.iter().enumerate() {
        let id = entity_id(&[&chapter_id, lesson, &index.to_string()]);
        tx.execute(
            &format!(
                "INSERT INTO course_elements (id, chapter_id, position{copied}) \
                 SELECT ?1, ?2, ?3{copied} FROM course_elements WHERE id = ?4"
            ),
            params![id, chapter_id, index as i64, lesson],
        )
        .map_err(|e| e.to_string())?;
        for table in LESSON_ROWS {
            copy_lesson_rows(&tx, table, lesson, &id)?;
        }
    }
    tx.execute(
        "UPDATE courses SET updated_at = datetime('now') WHERE id = ?1",
        params![target_course_id],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;

    Ok(Chapter {
        id: chapter_id,
        course_id: target_course_id.to_string(),
        title,
        description: None,
        position,
    })
}

/// `, "a", "b"` for every column of `table` not in `skip`, so a copy keeps
/// columns added after this was written.
pub(super) fn carried_columns(
    conn: &rusqlite::Connection,
    table: &str,
    skip: &[&str],
) -> Result<String, String> {
    let columns: Vec<String> = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .and_then(|mut stmt| {
            stmt.query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    Ok(columns
        .iter()
        .filter(|name| !skip.contains(&name.as_str()))
        .map(|name| format!(", \"{name}\""))
        .collect())
}

pub(super) fn copy_lesson_rows(
    conn: &rusqlite::Connection,
    table: &str,
    from: &str,
    to: &str,
) -> Result<(), String> {
    let copied = carried_columns(conn, table, &["id", "element_id"])?;
    let has_id = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = 'id'"),
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| e.to_string())?
        > 0;
    if !has_id {
        conn.execute(
            &format!(
                "INSERT INTO {table} (element_id{copied}) SELECT ?1{copied} FROM {table} WHERE element_id = ?2"
            ),
            params![to, from],
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    let rows: Vec<String> = conn
        .prepare(&format!("SELECT id FROM {table} WHERE element_id = ?1"))
        .and_then(|mut stmt| {
            stmt.query_map(params![from], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        conn.execute(
            &format!(
                "INSERT INTO {table} (id, element_id{copied}) SELECT ?1, ?2{copied} FROM {table} WHERE id = ?3"
            ),
            params![entity_id(&[to, &row]), to, row],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn setup_course(db: &Database) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1u', 'addr_test1q')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) \
                 VALUES ('c1', 'Test Course', 'stake_test1u')",
                [],
            )
            .unwrap();
    }

    #[test]
    fn copying_a_tutorial_appends_one_chapter_with_its_lessons() {
        let db = test_db();
        setup_course(&db);
        let conn = db.conn();
        conn.execute_batch(
            "INSERT INTO courses (id, title, author_address, kind) VALUES ('t1', 'Big-O', 'stake_test1u', 'tutorial');
             INSERT INTO courses (id, title, author_address) VALUES ('other', 'Theirs', 'stake_test1other');
             INSERT INTO course_chapters (id, course_id, title, position) VALUES ('c1-ch', 'c1', 'Intro', 0);
             INSERT INTO course_chapters (id, course_id, title, position) VALUES ('t1-ch', 't1', 'Content', 0);
             INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position, duration_seconds)
               VALUES ('t1-v', 't1-ch', 'Watch', 'video', NULL, 0, 480),
                      ('t1-q', 't1-ch', 'Check', 'quiz', '{\"q\":1}', 1, NULL);
             INSERT INTO video_chapters (id, element_id, title, start_seconds, position) VALUES ('vc1', 't1-v', 'Loops', 60, 0);",
        )
        .unwrap();

        let chapter = copy_course_into_chapter_db(conn, "t1", "c1").unwrap();
        assert_eq!(chapter.title, "Big-O");
        assert_eq!(chapter.position, 1);
        let lessons: Vec<(String, String, Option<String>, Option<i64>)> = conn
            .prepare("SELECT title, element_type, content_inline, duration_seconds FROM course_elements WHERE chapter_id = ?1 ORDER BY position")
            .unwrap()
            .query_map(params![chapter.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(lessons.len(), 2);
        assert_eq!(lessons[0].0, "Watch");
        assert_eq!(lessons[0].3, Some(480));
        assert_eq!(lessons[1].2.as_deref(), Some("{\"q\":1}"));
        let markers: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM video_chapters v JOIN course_elements e ON e.id = v.element_id WHERE e.chapter_id = ?1",
                params![chapter.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(markers, 1);
        // The source is untouched.
        let source: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM course_elements WHERE chapter_id = 't1-ch'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(source, 2);

        assert!(copy_course_into_chapter_db(conn, "other", "c1").is_err());
        assert!(copy_course_into_chapter_db(conn, "t1", "other").is_err());
        assert!(copy_course_into_chapter_db(conn, "c1", "c1").is_err());
    }

    #[test]
    fn only_the_author_changes_the_chapters_of_a_course() {
        let db = test_db();
        setup_course(&db);
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES ('other', 'Theirs', 'stake_test1other');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch', 'other', 'Intro', 0);",
            )
            .unwrap();
        let create = CreateChapterRequest {
            title: "Extra".into(),
            description: None,
        };
        let rename = UpdateChapterRequest {
            title: Some("Mine now".into()),
            description: None,
            position: None,
        };
        let refused = [
            create_chapter_db(&db, "other".into(), create).map(|_| ()),
            update_chapter_db(&db, "ch", rename).map(|_| ()),
            reorder_chapters_impl(db.conn(), "other", &["ch".into()]),
            delete_chapter_db(&db, "ch"),
        ];
        for result in refused {
            assert!(result.unwrap_err().contains("not its author"));
        }
        let chapters = list_chapters_db(&db, "other").unwrap();
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].title, "Intro");
    }

    #[test]
    fn reorder_chapters_rewrites_positions_and_validates() {
        let db = test_db();
        setup_course(&db);
        for (i, id) in ["ch_a", "ch_b", "ch_c"].iter().enumerate() {
            db.conn()
                .execute(
                    "INSERT INTO course_chapters (id, course_id, title, position) VALUES (?1, 'c1', ?1, ?2)",
                    params![id, i as i64],
                )
                .unwrap();
        }

        reorder_chapters_impl(
            db.conn(),
            "c1",
            &["ch_b".into(), "ch_c".into(), "ch_a".into()],
        )
        .unwrap();
        let order: Vec<String> = db
            .conn()
            .prepare("SELECT id FROM course_chapters WHERE course_id = 'c1' ORDER BY position")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(order, vec!["ch_b", "ch_c", "ch_a"]);

        // Partial / foreign lists rejected.
        assert!(reorder_chapters_impl(db.conn(), "c1", &["ch_a".into()]).is_err());
        assert!(reorder_chapters_impl(
            db.conn(),
            "c1",
            &["ch_a".into(), "ch_b".into(), "nope".into()]
        )
        .is_err());
    }
}

/// Delete a chapter and all its elements.
#[tauri::command]
pub async fn delete_chapter(state: State<'_, AppState>, chapter_id: String) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "chapters.delete",
            move |db| delete_chapter_db(db, &chapter_id),
        )
        .await
}

fn delete_chapter_db(db: &crate::db::Database, chapter_id: &str) -> Result<(), String> {
    require_author(db.conn(), CourseRow::Chapter(chapter_id))?;
    let rows = db
        .conn()
        .execute(
            "DELETE FROM course_chapters WHERE id = ?1",
            params![chapter_id],
        )
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("chapter not found".into());
    }

    Ok(())
}
