//! IPC commands for element CRUD.
//!
//! Elements are the atomic learning items within chapters: videos,
//! text lessons, quizzes, assessments, etc. Ordered by `position`.

use super::authorship::{require_author, CourseRow};
use crate::profile::scope::ProfileState as State;
use alexandria_studio::credit;
use rusqlite::{params, OptionalExtension};

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course::{CreateElementRequest, Element, UpdateElementRequest};
use crate::domain::course_credit::{sources_from_json, sources_to_json, validate_sources};
use crate::domain::course_document::PACKAGE_ELEMENT_TYPE;
use crate::AppState;

/// The refusal code for anything that would grade a package element; the
/// database triggers use the same one.
const SELF_REPORTED: &str = "package_result_self_reported";

/// A package element names its archive by hash; only a package this profile
/// has imported (and so checked) can be attached.
fn require_imported_package(db: &crate::db::Database, hash: &str) -> Result<(), String> {
    let known: bool = db
        .conn()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM packages WHERE hash = ?1)",
            params![hash],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if known {
        Ok(())
    } else {
        Err(format!(
            "not_a_package: no imported package has the hash {hash}"
        ))
    }
}

/// List all elements for a chapter, ordered by position.
#[tauri::command]
pub async fn list_elements(
    state: State<'_, AppState>,
    chapter_id: String,
) -> Result<Vec<Element>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "elements.list",
            move |db| list_elements_db(db, &chapter_id),
        )
        .await
}

pub(crate) fn list_elements_db(
    db: &crate::db::Database,
    chapter_id: &str,
) -> Result<Vec<Element>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, chapter_id, title, element_type, content_cid, content_inline, position, duration_seconds, \
             plugin_id, plugin_min_version, plugin_config_cid, sources_json, made_with_json, practice, captions_json \
             FROM course_elements WHERE chapter_id = ?1 ORDER BY position ASC",
        )
        .map_err(|e| e.to_string())?;

    let mut elements = stmt
        .query_map(params![chapter_id], |row| {
            Ok(Element {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                title: row.get(2)?,
                element_type: row.get(3)?,
                content_cid: row.get(4)?,
                content_inline: row.get(5)?,
                position: row.get(6)?,
                duration_seconds: row.get(7)?,
                plugin_id: row.get(8)?,
                plugin_min_version: row.get(9)?,
                plugin_config_cid: row.get(10)?,
                sources: sources_from_json(row.get(11)?),
                made_with: credit::from_json(row.get(12)?),
                practice: row.get(13)?,
                captions: alexandria_studio::captions::from_json(row.get(14)?),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    // An author sees on their own lessons the credit learners will see.
    for element in &mut elements {
        element.made_with = credit::of_lesson(db.conn(), &element.id).map_err(|e| e.to_string())?;
    }

    Ok(elements)
}

/// Create a new element in a chapter.
///
/// Appended at the end (highest position + 1).
#[tauri::command]
pub async fn create_element(
    state: State<'_, AppState>,
    chapter_id: String,
    req: CreateElementRequest,
) -> Result<Element, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.create",
            move |db| create_element_db(db, chapter_id, req),
        )
        .await
}

fn create_element_db(
    db: &crate::db::Database,
    chapter_id: String,
    req: CreateElementRequest,
) -> Result<Element, String> {
    require_author(db.conn(), CourseRow::Chapter(&chapter_id))?;
    if req.element_type == PACKAGE_ELEMENT_TYPE {
        if let Some(hash) = req.content_hash.as_deref() {
            require_imported_package(db, hash)?;
        }
    }

    // Get the next position
    let next_pos: i64 = db
        .conn()
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM course_elements WHERE chapter_id = ?1",
            params![chapter_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    let id = entity_id(&[
        &chapter_id,
        &req.title,
        &req.element_type,
        &next_pos.to_string(),
    ]);

    db.conn()
        .execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, content_cid, content_inline, position, duration_seconds, plugin_id, plugin_min_version, plugin_config_cid) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                chapter_id,
                req.title,
                req.element_type,
                req.content_hash,
                req.content_inline,
                next_pos,
                req.duration_seconds,
                req.plugin_id,
                req.plugin_min_version,
                req.plugin_config_cid,
            ],
        )
        .map_err(|e| e.to_string())?;

    Ok(Element {
        id,
        chapter_id,
        title: req.title,
        element_type: req.element_type,
        content_cid: req.content_hash,
        content_inline: req.content_inline,
        position: next_pos,
        duration_seconds: req.duration_seconds,
        plugin_id: req.plugin_id,
        plugin_min_version: req.plugin_min_version,
        plugin_config_cid: req.plugin_config_cid,
        sources: Vec::new(),
        made_with: Vec::new(),
        practice: false,
        captions: Vec::new(),
    })
}

/// Update an existing element.
#[tauri::command]
pub async fn update_element(
    state: State<'_, AppState>,
    element_id: String,
    req: UpdateElementRequest,
) -> Result<Element, String> {
    let store = super::plugins::device_store(&state)?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.update",
            move |db| {
                let element = update_element_db(db, &element_id, req)?;
                // A lesson that stopped using a plugin may release it.
                super::plugins::release_unused_plugins(db, &store);
                Ok(element)
            },
        )
        .await
}

fn update_element_db(
    db: &crate::db::Database,
    element_id: &str,
    req: UpdateElementRequest,
) -> Result<Element, String> {
    require_author(db.conn(), CourseRow::Element(element_id))?;
    let current: Option<(String, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT element_type, plugin_id FROM course_elements WHERE id = ?1",
            params![element_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((current_type, previous_plugin)) = current else {
        return Err("element not found".into());
    };
    if let Some(next_type) = req.element_type.as_deref() {
        if next_type != current_type
            && (current_type == PACKAGE_ELEMENT_TYPE || next_type == PACKAGE_ELEMENT_TYPE)
        {
            return Err(format!(
                "{SELF_REPORTED}: a package element keeps its type; its result is self-reported \
                 and can never become an assessed element"
            ));
        }
    }
    let element_type = req.element_type.as_deref().unwrap_or(&current_type);
    if element_type == PACKAGE_ELEMENT_TYPE {
        if req.plugin_id.is_some() || req.plugin_config_cid.is_some() {
            return Err(format!(
                "{SELF_REPORTED}: a package element carries no grading configuration"
            ));
        }
        if let Some(hash) = req.content_hash.as_deref() {
            require_imported_package(db, hash)?;
        }
    }

    let mut set_clauses = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    // Config and media belong to their original plugin. Rebinding the
    // element must not disclose the old lesson to its replacement.
    if req.plugin_id.is_some() && req.plugin_id != previous_plugin {
        if req.content_inline.is_none() {
            set_clauses.push("content_inline = NULL");
        }
        if req.content_hash.is_none() {
            set_clauses.push("content_cid = NULL");
        }
        if req.plugin_config_cid.is_none() {
            set_clauses.push("plugin_config_cid = NULL");
        }
        set_clauses.push("practice = 0");
    }

    if let Some(ref title) = req.title {
        set_clauses.push("title = ?");
        values.push(Box::new(title.clone()));
    }
    if let Some(ref element_type) = req.element_type {
        set_clauses.push("element_type = ?");
        values.push(Box::new(element_type.clone()));
    }
    if let Some(ref content_hash) = req.content_hash {
        set_clauses.push("content_cid = ?");
        // The credit that came with the old file does not fit a new one.
        set_clauses.push("made_with_json = NULL");
        values.push(Box::new(content_hash.clone()));
    }
    if let Some(pos) = req.position {
        set_clauses.push("position = ?");
        values.push(Box::new(pos));
    }
    if let Some(dur) = req.duration_seconds {
        set_clauses.push("duration_seconds = ?");
        values.push(Box::new(dur));
    }
    if let Some(ref inline) = req.content_inline {
        set_clauses.push("content_inline = ?");
        values.push(Box::new(inline.clone()));
    }
    if let Some(ref id) = req.plugin_id {
        set_clauses.push("plugin_id = ?");
        values.push(Box::new(id.clone()));
    }
    if let Some(ref v) = req.plugin_min_version {
        set_clauses.push("plugin_min_version = ?");
        values.push(Box::new(v.clone()));
    }
    if let Some(ref cfg) = req.plugin_config_cid {
        set_clauses.push("plugin_config_cid = ?");
        values.push(Box::new(cfg.clone()));
    }

    if let Some(ref sources) = req.sources {
        validate_sources(sources)?;
        set_clauses.push("sources_json = ?");
        values.push(Box::new(sources_to_json(sources)?));
    }

    if set_clauses.is_empty() {
        return Err("no fields to update".into());
    }

    values.push(Box::new(element_id.to_owned()));

    let sql = format!(
        "UPDATE course_elements SET {} WHERE id = ?",
        set_clauses.join(", ")
    );

    let params: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();

    let rows = db
        .conn()
        .execute(&sql, params.as_slice())
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("element not found".into());
    }

    db.conn()
        .query_row(
            "SELECT id, chapter_id, title, element_type, content_cid, content_inline, position, duration_seconds, \
             plugin_id, plugin_min_version, plugin_config_cid, sources_json, made_with_json, practice, captions_json \
             FROM course_elements WHERE id = ?1",
            params![element_id],
            |row| {
                Ok(Element {
                    id: row.get(0)?,
                    chapter_id: row.get(1)?,
                    title: row.get(2)?,
                    element_type: row.get(3)?,
                    content_cid: row.get(4)?,
                    content_inline: row.get(5)?,
                    position: row.get(6)?,
                    duration_seconds: row.get(7)?,
                    plugin_id: row.get(8)?,
                    plugin_min_version: row.get(9)?,
                    plugin_config_cid: row.get(10)?,
                    sources: sources_from_json(row.get(11)?),
                    made_with: credit::from_json(row.get(12)?),
                    practice: row.get(13)?,
                    captions: alexandria_studio::captions::from_json(row.get(14)?),
                })
            },
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::domain::course_document::ASSESSED_ELEMENT_TYPES;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn setup_chapter(db: &Database) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1u', 'addr_test1q')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c1', 'Course', 'stake_test1u')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'Chapter', 0)",
                [],
            )
            .unwrap();
    }

    fn insert_el(db: &Database, id: &str, chapter: &str, pos: i64) {
        db.conn()
            .execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
                 VALUES (?1, ?2, ?3, 'text', ?4)",
                params![id, chapter, id, pos],
            )
            .unwrap();
    }

    fn positions(db: &Database, chapter: &str) -> Vec<(String, i64)> {
        db.conn()
            .prepare(
                "SELECT id, position FROM course_elements WHERE chapter_id = ?1 ORDER BY position",
            )
            .unwrap()
            .query_map(params![chapter], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn reorder_elements_rewrites_positions() {
        let db = test_db();
        setup_chapter(&db);
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            insert_el(&db, id, "ch1", i as i64);
        }

        reorder_elements_impl(db.conn(), "ch1", &["c".into(), "a".into(), "b".into()]).unwrap();
        assert_eq!(
            positions(&db, "ch1"),
            vec![("c".into(), 0), ("a".into(), 1), ("b".into(), 2)]
        );
    }

    #[test]
    fn only_the_author_changes_the_lessons_of_a_course() {
        let db = test_db();
        setup_chapter(&db);
        insert_el(&db, "a", "ch1", 0);
        insert_el(&db, "b", "ch1", 1);
        db.conn()
            .execute(
                "UPDATE courses SET author_address = 'stake_test1uother'",
                [],
            )
            .unwrap();
        let before = positions(&db, "ch1");

        let mut rename = change(None, None);
        rename.title = Some("Mine now".into());
        let create = CreateElementRequest {
            title: "Extra".into(),
            element_type: "text".into(),
            content_hash: None,
            duration_seconds: None,
            content_inline: None,
            plugin_id: None,
            plugin_min_version: None,
            plugin_config_cid: None,
        };
        let refused = [
            create_element_db(&db, "ch1".into(), create).map(|_| ()),
            update_element_db(&db, "a", rename).map(|_| ()),
            delete_element_db(&db, "a"),
            set_video_chapters_db(&db, "a", &[]),
            reorder_elements_impl(db.conn(), "ch1", &["b".into(), "a".into()]),
            move_element_impl(db.conn(), "a", "ch1", 1),
        ];
        for result in refused {
            assert!(result.unwrap_err().contains("not its author"));
        }
        assert_eq!(positions(&db, "ch1"), before);
    }

    #[test]
    fn reorder_elements_rejects_foreign_and_partial_lists() {
        let db = test_db();
        setup_chapter(&db);
        insert_el(&db, "a", "ch1", 0);
        insert_el(&db, "b", "ch1", 1);

        // Partial list.
        assert!(reorder_elements_impl(db.conn(), "ch1", &["a".into()]).is_err());
        // Foreign id smuggled in.
        assert!(reorder_elements_impl(db.conn(), "ch1", &["a".into(), "zzz".into()]).is_err());
        // Duplicate id.
        assert!(reorder_elements_impl(db.conn(), "ch1", &["a".into(), "a".into()]).is_err());
        // Untouched on failure.
        assert_eq!(
            positions(&db, "ch1"),
            vec![("a".into(), 0), ("b".into(), 1)]
        );
    }

    #[test]
    fn move_element_across_chapters_compacts_both() {
        let db = test_db();
        setup_chapter(&db);
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch2', 'c1', 'Two', 1)",
                [],
            )
            .unwrap();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            insert_el(&db, id, "ch1", i as i64);
        }
        insert_el(&db, "x", "ch2", 0);

        move_element_impl(db.conn(), "b", "ch2", 0).unwrap();
        assert_eq!(
            positions(&db, "ch1"),
            vec![("a".into(), 0), ("c".into(), 1)]
        );
        assert_eq!(
            positions(&db, "ch2"),
            vec![("b".into(), 0), ("x".into(), 1)]
        );
    }

    #[test]
    fn move_element_rejects_cross_course() {
        let db = test_db();
        setup_chapter(&db);
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES ('c2', 'Other', 'stake_test1u')",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('other', 'c2', 'Ch', 0)",
                [],
            )
            .unwrap();
        insert_el(&db, "a", "ch1", 0);

        assert!(move_element_impl(db.conn(), "a", "other", 0).is_err());
    }

    const PACKAGE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// A chapter holding one package element over an imported package.
    fn package_element(db: &Database) -> Element {
        setup_chapter(db);
        db.conn()
            .execute(
                "INSERT INTO packages (hash, standard, title, description_json, archive_bytes, location, imported_at) \
                 VALUES (?1, 'scorm12', 'Induction', '{}', 10, 'draft', '2026-11-20T00:00:00Z')",
                [PACKAGE],
            )
            .unwrap();
        create_element_db(
            db,
            "ch1".into(),
            CreateElementRequest {
                title: "Induction".into(),
                element_type: "package".into(),
                content_hash: Some(PACKAGE.into()),
                duration_seconds: None,
                content_inline: None,
                plugin_id: None,
                plugin_min_version: None,
                plugin_config_cid: None,
            },
        )
        .expect("a package element over an imported package")
    }

    fn change(element_type: Option<&str>, plugin_id: Option<&str>) -> UpdateElementRequest {
        UpdateElementRequest {
            title: None,
            element_type: element_type.map(str::to_string),
            content_hash: None,
            position: None,
            duration_seconds: None,
            content_inline: None,
            plugin_id: plugin_id.map(str::to_string),
            plugin_min_version: None,
            plugin_config_cid: None,
            sources: None,
        }
    }

    fn element_type(db: &Database, id: &str) -> String {
        db.conn()
            .query_row(
                "SELECT element_type FROM course_elements WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_package_element_cannot_be_made_an_assessed_element() {
        let db = test_db();
        let element = package_element(&db);

        for assessed in ASSESSED_ELEMENT_TYPES {
            let error = update_element_db(&db, &element.id, change(Some(assessed), None))
                .expect_err("refused");
            assert!(error.starts_with("package_result_self_reported"), "{error}");
        }
        let error = update_element_db(&db, &element.id, change(None, Some("plugin-grader")))
            .expect_err("no grading plugin on a package element");
        assert!(error.starts_with("package_result_self_reported"), "{error}");
        assert_eq!(element_type(&db, &element.id), "package");

        // Saving it as what it is stays allowed.
        update_element_db(&db, &element.id, change(Some("package"), None)).expect("same type");
    }

    #[test]
    fn an_existing_element_cannot_be_turned_into_a_package() {
        let db = test_db();
        setup_chapter(&db);
        insert_el(&db, "lesson-1", "ch1", 0);

        let error =
            update_element_db(&db, "lesson-1", change(Some("package"), None)).expect_err("refused");

        assert!(error.starts_with("package_result_self_reported"), "{error}");
        assert_ne!(element_type(&db, "lesson-1"), "package");
    }

    #[test]
    fn a_package_element_names_only_a_package_this_profile_imported() {
        let db = test_db();
        let element = package_element(&db);
        let unknown = "f".repeat(64);

        let mut attach = change(None, None);
        attach.content_hash = Some(unknown.clone());
        let error = update_element_db(&db, &element.id, attach).expect_err("unknown package");
        assert!(error.starts_with("not_a_package"), "{error}");

        let error = create_element_db(
            &db,
            "ch1".into(),
            CreateElementRequest {
                title: "Other".into(),
                element_type: "package".into(),
                content_hash: Some(unknown),
                duration_seconds: None,
                content_inline: None,
                plugin_id: None,
                plugin_min_version: None,
                plugin_config_cid: None,
            },
        )
        .expect_err("unknown package");
        assert!(error.starts_with("not_a_package"), "{error}");
    }
}

/// Rewrite the positions of a chapter's elements to match `ordered_ids`.
/// The list must be exactly the chapter's element ids (a permutation) —
/// anything else is rejected so a stale composer can't corrupt ordering.
pub(crate) fn reorder_elements_impl(
    conn: &rusqlite::Connection,
    chapter_id: &str,
    ordered_ids: &[String],
) -> Result<(), String> {
    require_author(conn, CourseRow::Chapter(chapter_id))?;
    let existing: Vec<String> = conn
        .prepare("SELECT id FROM course_elements WHERE chapter_id = ?1")
        .map_err(|e| e.to_string())?
        .query_map(params![chapter_id], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut expected: Vec<&str> = existing.iter().map(String::as_str).collect();
    let mut given: Vec<&str> = ordered_ids.iter().map(String::as_str).collect();
    expected.sort_unstable();
    given.sort_unstable();
    if expected != given {
        return Err("ordered_ids must be a permutation of the chapter's element ids".into());
    }

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (pos, id) in ordered_ids.iter().enumerate() {
        tx.execute(
            "UPDATE course_elements SET position = ?1 WHERE id = ?2 AND chapter_id = ?3",
            params![pos as i64, id, chapter_id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// Reorder all elements within a chapter (drag-and-drop persistence).
#[tauri::command]
pub async fn reorder_elements(
    state: State<'_, AppState>,
    chapter_id: String,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.reorder",
            move |db| reorder_elements_impl(db.conn(), &chapter_id, &ordered_ids),
        )
        .await
}

/// Move an element into another chapter of the same course at `position`.
/// Both chapters' positions are compacted in one transaction.
pub(crate) fn move_element_impl(
    conn: &rusqlite::Connection,
    element_id: &str,
    target_chapter_id: &str,
    position: i64,
) -> Result<(), String> {
    require_author(conn, CourseRow::Element(element_id))?;
    let (source_chapter, source_course): (String, String) = conn
        .query_row(
            "SELECT e.chapter_id, c.course_id FROM course_elements e \
             JOIN course_chapters c ON c.id = e.chapter_id WHERE e.id = ?1",
            params![element_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| "element not found".to_string())?;

    let target_course: String = conn
        .query_row(
            "SELECT course_id FROM course_chapters WHERE id = ?1",
            params![target_chapter_id],
            |row| row.get(0),
        )
        .map_err(|_| "target chapter not found".to_string())?;

    if source_course != target_course {
        return Err("cannot move an element across courses".into());
    }

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;

    // Detach: close the gap in the source chapter.
    let old_pos: i64 = tx
        .query_row(
            "SELECT position FROM course_elements WHERE id = ?1",
            params![element_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE course_elements SET position = position - 1 \
         WHERE chapter_id = ?1 AND position > ?2",
        params![source_chapter, old_pos],
    )
    .map_err(|e| e.to_string())?;

    // Attach: open a slot in the target chapter (clamped to its length).
    let target_len: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM course_elements WHERE chapter_id = ?1 AND id != ?2",
            params![target_chapter_id, element_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let position = position.clamp(0, target_len);
    tx.execute(
        "UPDATE course_elements SET position = position + 1 \
         WHERE chapter_id = ?1 AND position >= ?2 AND id != ?3",
        params![target_chapter_id, position, element_id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE course_elements SET chapter_id = ?1, position = ?2 WHERE id = ?3",
        params![target_chapter_id, position, element_id],
    )
    .map_err(|e| e.to_string())?;

    tx.commit().map_err(|e| e.to_string())
}

/// Move an element to another chapter (cross-chapter drag).
#[tauri::command]
pub async fn move_element(
    state: State<'_, AppState>,
    element_id: String,
    target_chapter_id: String,
    position: i64,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.move",
            move |db| move_element_impl(db.conn(), &element_id, &target_chapter_id, position),
        )
        .await
}

/// Replace a video element's chapter markers wholesale — the composer
/// edits them standalone.
#[tauri::command]
pub async fn set_video_chapters(
    state: State<'_, AppState>,
    element_id: String,
    chapters: Vec<crate::domain::course::VideoChapterInput>,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.set_video_chapters",
            move |db| set_video_chapters_db(db, &element_id, &chapters),
        )
        .await
}

fn set_video_chapters_db(
    db: &crate::db::Database,
    element_id: &str,
    chapters: &[crate::domain::course::VideoChapterInput],
) -> Result<(), String> {
    require_author(db.conn(), CourseRow::Element(element_id))?;
    let conn = db.conn();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM video_chapters WHERE element_id = ?1",
        params![element_id],
    )
    .map_err(|e| e.to_string())?;
    for (pos, ch) in chapters.iter().enumerate() {
        if ch.start_seconds < 0 {
            return Err("chapter start_seconds cannot be negative".into());
        }
        let id = entity_id(&[
            element_id,
            &ch.title,
            &ch.start_seconds.to_string(),
            &pos.to_string(),
        ]);
        tx.execute(
            "INSERT INTO video_chapters (id, element_id, title, start_seconds, position) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, element_id, ch.title, ch.start_seconds, pos as i64],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// List a video element's chapter markers, ordered by position.
#[tauri::command]
pub async fn list_video_chapters(
    state: State<'_, AppState>,
    element_id: String,
) -> Result<Vec<crate::domain::course::VideoChapterInput>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "elements.list_video_chapters",
            move |db| list_video_chapters_db(db, &element_id),
        )
        .await
}

fn list_video_chapters_db(
    db: &crate::db::Database,
    element_id: &str,
) -> Result<Vec<crate::domain::course::VideoChapterInput>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT title, start_seconds FROM video_chapters \
             WHERE element_id = ?1 ORDER BY position ASC",
        )
        .map_err(|e| e.to_string())?;
    let chapters = stmt
        .query_map(params![element_id], |row| {
            Ok(crate::domain::course::VideoChapterInput {
                title: row.get(0)?,
                start_seconds: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(chapters)
}

/// Delete an element.
#[tauri::command]
pub async fn delete_element(state: State<'_, AppState>, element_id: String) -> Result<(), String> {
    let store = super::plugins::device_store(&state)?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "elements.delete",
            move |db| {
                delete_element_db(db, &element_id)?;
                super::plugins::release_unused_plugins(db, &store);
                Ok(())
            },
        )
        .await
}

fn delete_element_db(db: &crate::db::Database, element_id: &str) -> Result<(), String> {
    require_author(db.conn(), CourseRow::Element(element_id))?;
    let rows = db
        .conn()
        .execute(
            "DELETE FROM course_elements WHERE id = ?1",
            params![element_id],
        )
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("element not found".into());
    }

    Ok(())
}
