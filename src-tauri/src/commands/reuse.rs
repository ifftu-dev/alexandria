//! Reusing a lesson: copies a lesson whose licence allows it from someone
//! else's published course into one of the author's own, with the credit
//! already written.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::authorship::{require_author, CourseRow};
use super::chapters::{carried_columns, copy_lesson_rows, LESSON_ROWS};
use super::content::{decode_utf8, ensure_demo_video, resolve_and_track};
use super::courses::create_course_db;
use crate::content_store::storage;
use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::db::Database;
use crate::domain::course::CreateCourseRequest;
use crate::domain::course_credit::{
    sources_from_json, sources_to_json, validate_sources, LessonSource, Licence, SourceKind,
    SourceRef, SourceUse,
};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Why a lesson of a reusable course cannot itself be reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReuseRefusal {
    /// The author used something with permission, which covers only them.
    Permission,
    /// Its content does not travel with the course, such as a graded
    /// activity's questions, or its kind cannot be copied.
    Kind,
}

/// One lesson of a course, as the reuse dialog lists it.
#[derive(Debug, Clone, Serialize)]
pub struct ReusableLesson {
    pub id: String,
    pub title: String,
    pub refusal: Option<ReuseRefusal>,
    /// The credit the copy will carry.
    pub credit: LessonSource,
}

/// A lesson to copy, as read from the source course.
struct Lesson {
    listed: ReusableLesson,
    element_type: String,
    content: Option<String>,
    sources: Vec<LessonSource>,
    captions: Vec<alexandria_studio::captions::Track>,
}

/// The source course, once it is known that it can be reused.
struct Source {
    title: String,
    lessons: Vec<Lesson>,
}

/// The lessons of a course with the credit each copy would carry. Refuses a
/// course that gives no permission to reuse it.
#[tauri::command]
pub async fn reusable_lessons(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Vec<ReusableLesson>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "reuse.list",
            move |db| {
                let source = read_source(db.conn(), &course_id)?;
                Ok(source.lessons.into_iter().map(|l| l.listed).collect())
            },
        )
        .await
}

/// Copy lessons into one of the author's own courses, or into a new draft
/// when `target_course_id` is not given. Returns the course they went into.
#[tauri::command]
pub async fn reuse_lessons(
    state: State<'_, AppState>,
    course_id: String,
    lesson_ids: Vec<String>,
    target_course_id: Option<String>,
) -> Result<String, String> {
    let lease = state.profile_lease();
    let target = target_course_id.clone();
    let source = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            lease.clone(),
            "reuse.read",
            move |db| {
                if let Some(target) = &target {
                    require_author(db.conn(), CourseRow::Course(target))?;
                }
                let mut source = read_source(db.conn(), &course_id)?;
                source.keep(&lesson_ids)?;
                Ok(source)
            },
        )
        .await?;

    // The copy must be complete before it is offered to edit: text goes into
    // the draft, and a file stays on this device for the author to serve.
    let mut contents = Vec::with_capacity(source.lessons.len());
    for lesson in &source.lessons {
        let hash = lesson.content.as_deref().ok_or("lesson has no content")?;
        ensure_demo_video(&state, hash, &|_, _| {}).await?;
        let found = resolve_and_track(&state, hash)
            .await
            .map_err(|error| format!("reuse_unavailable: {error}"))?;
        contents.push(if lesson.is_text() {
            Content::Text(decode_utf8(found.bytes)?)
        } else {
            let mut captions = Vec::with_capacity(lesson.captions.len());
            for track in &lesson.captions {
                let found = resolve_and_track(&state, &track.cid)
                    .await
                    .map_err(|error| format!("reuse_unavailable: {error}"))?;
                captions.push((track.cid.clone(), found.size));
            }
            Content::File {
                size: found.size,
                captions,
            }
        });
    }

    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            lease,
            "reuse.copy",
            move |db| copy_lessons(db, &source, &contents, target_course_id),
        )
        .await
}

enum Content {
    Text(String),
    /// A file of this many bytes, kept by its hash, and its captions by theirs.
    File {
        size: u64,
        captions: Vec<(String, u64)>,
    },
}

impl Lesson {
    /// Whether the published content is the text the editor works on.
    fn is_text(&self) -> bool {
        matches!(self.element_type.as_str(), "text" | "plugin")
    }
}

impl Source {
    /// Keeps the chosen lessons, in course order.
    fn keep(&mut self, chosen: &[String]) -> Result<(), String> {
        self.lessons.retain(|l| chosen.contains(&l.listed.id));
        if self.lessons.is_empty() || self.lessons.len() != chosen.len() {
            return Err("choose lessons of this course to reuse".into());
        }
        match self.lessons.iter().find(|l| l.listed.refusal.is_some()) {
            Some(lesson) => Err(format!("\"{}\" cannot be reused", lesson.listed.title)),
            None => Ok(()),
        }
    }
}

fn read_source(conn: &Connection, course_id: &str) -> Result<Source, String> {
    let (title, author, document, licence, own): (String, Option<String>, String, Licence, bool) =
        conn.query_row(
            "SELECT title, author_name, content_cid, licence,
                    author_address = (SELECT stake_address FROM local_identity WHERE id = 1)
             FROM courses WHERE id = ?1 AND status = 'published'
               AND content_cid IS NOT NULL AND licence IS NOT NULL",
            params![course_id],
            |row| {
                let licence: String = row.get(3)?;
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    Licence::parse(&licence).unwrap_or(Licence::AllRightsReserved),
                    row.get::<_, Option<bool>>(4)?.unwrap_or(false),
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("this course does not say how it may be reused")?;
    if own {
        return Err("this is your own course; copy it instead".into());
    }
    if !licence.allows_reuse() {
        return Err("the licence of this course does not allow reuse".into());
    }
    let stopped = crate::council::effects::stopped_courses(conn).map_err(|e| e.to_string())?;
    if stopped.contains(course_id) {
        return Err("course.stopped_by_council".into());
    }

    let lessons = conn
        .prepare(
            "SELECT e.id, e.title, e.element_type, e.content_cid, e.plugin_config_cid, e.sources_json, e.captions_json
             FROM course_elements e JOIN course_chapters c ON c.id = e.chapter_id
             WHERE c.course_id = ?1 ORDER BY c.position, e.position",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![course_id], |row| {
                    let id: String = row.get(0)?;
                    let lesson_title: String = row.get(1)?;
                    let element_type: String = row.get(2)?;
                    let content: Option<String> = row.get(3)?;
                    let private_config = row.get::<_, Option<String>>(4)?.is_some();
                    let sources = sources_from_json(row.get(5)?);
                    let copies = matches!(
                        element_type.as_str(),
                        "text" | "video" | "pdf" | "downloadable" | "plugin"
                    );
                    let refusal = if !copies || content.is_none() || private_config {
                        Some(ReuseRefusal::Kind)
                    } else if sources.iter().any(|s| s.used == SourceUse::Permission) {
                        Some(ReuseRefusal::Permission)
                    } else {
                        None
                    };
                    let credit = LessonSource {
                        kind: SourceKind::Course,
                        title: lesson_title.clone(),
                        authors: author.clone(),
                        year: None,
                        url: None,
                        licence: Some(licence),
                        used: SourceUse::Adapted,
                        reference: Some(SourceRef {
                            course_id: course_id.to_string(),
                            course_title: title.clone(),
                            document: document.clone(),
                            lesson_id: id.clone(),
                        }),
                    };
                    Ok(Lesson {
                        listed: ReusableLesson { id, title: lesson_title, refusal, credit },
                        element_type,
                        content,
                        sources,
                        captions: alexandria_studio::captions::from_json(row.get(6)?),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?;
    Ok(Source { title, lessons })
}

/// Writes the copies as one new chapter at the end of the target course.
fn copy_lessons(
    db: &Database,
    source: &Source,
    contents: &[Content],
    target: Option<String>,
) -> Result<String, String> {
    let conn = db.conn();
    crate::db::with_transaction(conn, || {
        let target = match target {
            Some(target) => {
                require_author(conn, CourseRow::Course(&target))?;
                target
            }
            None => {
                let title = match source.lessons.as_slice() {
                    [only] => only.listed.title.clone(),
                    _ => source.title.clone(),
                };
                let request = CreateCourseRequest {
                    title,
                    description: None,
                    tags: None,
                    skill_ids: None,
                    kind: None,
                    thumbnail_svg: None,
                };
                create_course_db(db, request)?.id
            }
        };
        let position: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM course_chapters WHERE course_id = ?1",
                params![target],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        let chapter = entity_id(&[&target, "reuse", &source.title, &position.to_string()]);
        conn.execute(
            "INSERT INTO course_chapters (id, course_id, title, position) VALUES (?1, ?2, ?3, ?4)",
            params![chapter, target, source.title, position],
        )
        .map_err(|e| e.to_string())?;

        let copied = carried_columns(
            conn,
            "course_elements",
            &[
                "id",
                "chapter_id",
                "position",
                "created_at",
                "content_cid",
                "content_inline",
                "sources_json",
            ],
        )?;
        for (position, (lesson, content)) in source.lessons.iter().zip(contents).enumerate() {
            let from = &lesson.listed.id;
            let id = entity_id(&[&chapter, from]);
            let mut sources = lesson.sources.clone();
            sources.push(lesson.listed.credit.clone());
            validate_sources(&sources)?;
            let (hash, text) = match content {
                Content::Text(text) => (None, Some(text)),
                Content::File { size, captions } => {
                    for (hash, size) in captions {
                        storage::upsert_pin(conn, hash, "course", *size, false)?;
                    }
                    let hash = lesson.content.as_deref().unwrap_or_default();
                    storage::upsert_pin(conn, hash, "course", *size, false)?;
                    (Some(hash), None)
                }
            };
            conn.execute(
                &format!(
                    "INSERT INTO course_elements (id, chapter_id, position, content_cid, content_inline, sources_json{copied}) \
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6{copied} FROM course_elements WHERE id = ?7"
                ),
                params![id, chapter, position as i64, hash, text, sources_to_json(&sources)?, from],
            )
            .map_err(|e| e.to_string())?;
            for table in LESSON_ROWS {
                copy_lesson_rows(conn, table, from, &id)?;
            }
        }
        conn.execute(
            "UPDATE courses SET updated_at = datetime('now') WHERE id = ?1",
            params![target],
        )
        .map_err(|e| e.to_string())?;
        Ok(target)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: &str = "abababababababababababababababababababababababababababababababab";

    /// A profile with one draft, and a course by Leo Fischer under `licence`.
    fn profile(licence: Option<&str>) -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let conn = db.conn();
        conn.execute_batch(
            "INSERT INTO local_identity (id, stake_address, payment_address) VALUES (1, 'me', 'pay');
             INSERT INTO courses (id, title, author_address) VALUES ('mine', 'My course', 'me');
             INSERT INTO course_chapters (id, course_id, title, position) VALUES ('m1', 'mine', 'One', 0);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO courses (id, title, author_address, author_name, status, content_cid, licence)
             VALUES ('theirs', 'Graph search', 'leo', 'Leo Fischer', 'published', ?1, ?2)",
            params![DOCUMENT, licence],
        )
        .unwrap();
        conn.execute_batch(
            r#"INSERT INTO course_chapters (id, course_id, title, position) VALUES ('t1', 'theirs', 'One', 0);
             INSERT INTO course_elements (id, chapter_id, title, element_type, content_cid, position, sources_json) VALUES
               ('bfs', 't1', 'Breadth-first search', 'text', 'text-hash', 0, '[{"kind":"paper","title":"Maze","use":"quoted"}]'),
               ('film', 't1', 'Watch it', 'video', 'film-hash', 1, NULL),
               ('quiz', 't1', 'Check', 'quiz', NULL, 2, NULL),
               ('map', 't1', 'The map', 'text', 'map-hash', 3, '[{"kind":"other","title":"Map","use":"permission"}]');"#,
        )
        .unwrap();
        conn.execute(
            r#"UPDATE course_elements SET captions_json = '[{"lang":"hi","cid":"words-hash"}]' WHERE id = 'film'"#,
            [],
        )
        .unwrap();
        conn.execute(
            r#"UPDATE course_elements SET made_with_json = '[{"part":"lesson","by":"ai","model":"m"}]' WHERE id = 'bfs'"#,
            [],
        )
        .unwrap();
        db
    }

    fn chosen(db: &Database, ids: &[&str]) -> Result<Source, String> {
        let mut source = read_source(db.conn(), "theirs")?;
        source.keep(&ids.iter().map(|id| id.to_string()).collect::<Vec<_>>())?;
        Ok(source)
    }

    #[test]
    fn a_reused_lesson_arrives_with_its_text_and_every_credit() {
        let db = profile(Some("cc-by"));
        let source = chosen(&db, &["bfs", "film"]).unwrap();
        let contents = [
            Content::Text("Start at one vertex.".into()),
            Content::File {
                size: 9,
                captions: vec![("words-hash".into(), 3)],
            },
        ];
        let target = copy_lessons(&db, &source, &contents, Some("mine".into())).unwrap();
        assert_eq!(target, "mine");

        type Row = (String, Option<String>, Option<String>, Option<String>);
        let rows: Vec<Row> = db
            .conn()
            .prepare(
                "SELECT e.title, e.content_inline, e.content_cid, e.sources_json FROM course_elements e
                 JOIN course_chapters c ON c.id = e.chapter_id
                 WHERE c.course_id = 'mine' AND c.position = 1 AND c.title = 'Graph search'
                 ORDER BY e.position",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1.as_deref(), Some("Start at one vertex."));
        assert_eq!(rows[0].2, None);
        let ai: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM course_elements WHERE made_with_json LIKE '%\"model\":\"m\"%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ai, 2, "a copy still says what AI made");
        assert_eq!(rows[1].2.as_deref(), Some("film-hash"));
        let credits = sources_from_json(rows[0].3.clone());
        assert_eq!(credits[0].title, "Maze", "what the lesson credited stays");
        assert_eq!(credits[1].title, "Breadth-first search");
        assert_eq!(credits[1].authors.as_deref(), Some("Leo Fischer"));
        assert_eq!(credits[1].licence, Some(Licence::CcBy));
        let reference = credits[1].reference.as_ref().unwrap();
        assert_eq!(
            (reference.document.as_str(), reference.lesson_id.as_str()),
            (DOCUMENT, "bfs")
        );

        let kept: bool = db
            .conn()
            .query_row(
                "SELECT auto_unpin = 0 FROM pins WHERE cid = 'film-hash'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(kept, "the author must be able to serve the file");
        let captioned: bool = db
            .conn()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pins WHERE cid = 'words-hash' AND auto_unpin = 0)
                    AND (SELECT COUNT(*) = 2 FROM course_elements WHERE captions_json LIKE '%words-hash%')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(captioned, "a copied video keeps its captions");
    }

    #[test]
    fn a_new_course_starts_as_an_own_draft_named_after_the_lesson() {
        let db = profile(Some("cc0"));
        let source = chosen(&db, &["bfs"]).unwrap();
        let id = copy_lessons(&db, &source, &[Content::Text("x".into())], None).unwrap();
        let row: (String, String, String) = db
            .conn()
            .query_row(
                "SELECT title, author_address, status FROM courses WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            ("Breadth-first search".into(), "me".into(), "draft".into())
        );
    }

    #[test]
    fn a_licence_that_forbids_reuse_or_is_missing_stops_it() {
        for licence in [None, Some("all-rights-reserved")] {
            assert!(
                read_source(profile(licence).conn(), "theirs").is_err(),
                "{licence:?}"
            );
        }
        assert!(read_source(profile(Some("cc-by")).conn(), "mine").is_err());
    }

    #[test]
    fn permission_given_to_one_author_does_not_pass_on() {
        let db = profile(Some("cc-by-sa"));
        let listed = read_source(db.conn(), "theirs").unwrap().lessons;
        let refusals: Vec<_> = listed.iter().map(|l| l.listed.refusal).collect();
        assert_eq!(
            refusals,
            [
                None,
                None,
                Some(ReuseRefusal::Kind),
                Some(ReuseRefusal::Permission)
            ]
        );
        assert!(chosen(&db, &["map"]).is_err());
        assert!(chosen(&db, &["quiz"]).is_err());
        assert!(chosen(&db, &["bfs", "elsewhere"]).is_err());
        assert!(chosen(&db, &[]).is_err());
    }

    #[test]
    fn lessons_go_only_into_an_own_course() {
        let db = profile(Some("cc-by"));
        let source = chosen(&db, &["bfs"]).unwrap();
        let text = [Content::Text("x".into())];
        assert!(copy_lessons(&db, &source, &text, Some("theirs".into())).is_err());
    }
}
