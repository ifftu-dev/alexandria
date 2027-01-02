//! Lesson videos being made in Studio: the plan, and what keeping one does.
//!
//! The page owns a plan's layouts and checks every field of it
//! (`src/media-studio/model.ts`). Here a plan is a document with a revision,
//! of which only what the app itself needs is read.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::credit::{self, By, MadeWith, Part};
use crate::store::own_lesson;
use crate::{Error, Result};

const MAX_PLAN_BYTES: usize = 512 * 1024;
const MAX_SCENES: usize = 20;
const MAX_CHAPTERS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VideoProject {
    /// The lesson the video is made from.
    pub element_id: String,
    pub revision: i64,
    pub plan: Value,
    /// The video lesson this was last kept as.
    pub kept_element_id: Option<String>,
}

/// The parts of a plan the app reads.
#[derive(Deserialize)]
struct Outline {
    title: String,
    voice: Option<String>,
    scenes: Vec<Scene>,
}

#[derive(Deserialize)]
struct Scene {
    recording: Option<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    cid: String,
}

fn outline(plan: &Value) -> Result<Outline> {
    let outline: Outline = serde_json::from_value(plan.clone())
        .map_err(|_| Error::Invalid("This video plan is not valid".into()))?;
    let hash = |r: &Recording| r.cid.len() == 64 && r.cid.bytes().all(|b| b.is_ascii_hexdigit());
    let recordings = outline.scenes.iter().filter_map(|s| s.recording.as_ref());
    if outline.title.trim().is_empty()
        || outline.scenes.is_empty()
        || outline.scenes.len() > MAX_SCENES
        || !recordings.into_iter().all(hash)
        || plan.to_string().len() > MAX_PLAN_BYTES
    {
        return Err(Error::Invalid("This video plan is not valid".into()));
    }
    Ok(outline)
}

/// The project made from a lesson, or the one a video lesson was kept from.
pub fn load(conn: &Connection, course_id: &str, element_id: &str) -> Result<Option<VideoProject>> {
    crate::store::owns_course(conn, course_id)?;
    let row = conn
        .query_row(
            "SELECT v.element_id, v.revision, v.plan_json, v.kept_element_id
               FROM studio_videos v
               JOIN course_elements e ON e.id = v.element_id
               JOIN course_chapters ch ON ch.id = e.chapter_id
              WHERE (v.element_id = ?1 OR v.kept_element_id = ?1) AND ch.course_id = ?2",
            [element_id, course_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, String>(2)?,
                    row.get(3)?,
                ))
            },
        )
        .optional()?;
    row.map(|(element_id, revision, plan, kept_element_id)| {
        Ok(VideoProject {
            element_id,
            revision,
            plan: serde_json::from_str(&plan)?,
            kept_element_id,
        })
    })
    .transpose()
}

/// Saves a plan over the revision the page last saw (0 for a new one).
/// Returns the recordings the plan stopped using.
pub fn save(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    revision: i64,
    plan: &Value,
) -> Result<(VideoProject, Vec<String>)> {
    own_lesson(conn, course_id, element_id)?;
    outline(plan)?;
    let before = load(conn, course_id, element_id)?;
    if before.as_ref().map_or(0, |p| p.revision) != revision {
        return Err(Error::Conflict);
    }
    conn.execute(
        "INSERT INTO studio_videos (element_id, revision, plan_json) VALUES (?1, 1, ?2)
         ON CONFLICT(element_id) DO UPDATE
            SET revision = revision + 1, plan_json = excluded.plan_json, updated_at = datetime('now')",
        params![element_id, plan.to_string()],
    )?;
    let saved = load(conn, course_id, element_id)?.ok_or(Error::Conflict)?;
    let used = recordings(plan)?;
    let dropped = match before {
        Some(before) => recordings(&before.plan)?
            .into_iter()
            .filter(|cid| !used.contains(cid))
            .collect(),
        None => Vec::new(),
    };
    Ok((saved, dropped))
}

/// The files holding the instructor's own voice.
pub fn recordings(plan: &Value) -> Result<Vec<String>> {
    let scenes = outline(plan)?.scenes;
    Ok(scenes
        .into_iter()
        .filter_map(|scene| scene.recording.map(|recording| recording.cid))
        .collect())
}

/// What AI did in the video this plan makes.
pub fn credit(
    conn: &Connection,
    project: &VideoProject,
    voice_model: &str,
) -> Result<Vec<MadeWith>> {
    let outline = outline(&project.plan)?;
    let scenes = project.plan["scenes"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let mut made_with = credit::of_scenes(conn, &project.element_id, scenes)?;
    let spoken = outline.scenes.iter().any(|scene| scene.recording.is_none());
    if outline.voice.is_some() && spoken {
        made_with.push(MadeWith {
            part: Part::Voice,
            by: By::Ai,
            model: voice_model.into(),
        });
    }
    Ok(made_with)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chapter {
    pub title: String,
    pub start_seconds: i64,
}

/// A finished video, as its maker accepted it.
pub struct Finished<'a> {
    pub video: &'a str,
    pub captions: Option<crate::captions::Track>,
    pub chapters: &'a [Chapter],
    pub seconds: i64,
    pub credit: &'a [MadeWith],
}

/// Puts a finished video in the course: in place of the one kept before, or
/// as a new video lesson just before the lesson it was made from, which keeps
/// its text. Returns the video lesson's id.
pub fn keep(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
    revision: i64,
    finished: &Finished<'_>,
) -> Result<String> {
    let lesson = own_lesson(conn, course_id, element_id)?;
    let project = load(conn, course_id, element_id)?.ok_or(Error::Conflict)?;
    if project.revision != revision || project.element_id != element_id {
        return Err(Error::Conflict);
    }
    let title = outline(&project.plan)?.title;
    if finished.chapters.len() > MAX_CHAPTERS
        || finished.chapters.iter().any(|c| c.start_seconds < 0)
        || finished.seconds < 1
    {
        return Err(Error::Invalid("This video is not valid".into()));
    }
    let tx = conn.unchecked_transaction()?;
    let kept = match project.kept_element_id {
        Some(kept) => kept,
        None if lesson.kind == "video" => element_id.to_owned(),
        None => insert_before(&tx, element_id, title.trim())?,
    };
    let captions: Vec<_> = finished.captions.iter().cloned().collect();
    tx.execute(
        "UPDATE course_elements
            SET content_cid = ?1, duration_seconds = ?2, captions_json = ?3, made_with_json = ?4
          WHERE id = ?5 AND element_type = 'video'",
        params![
            finished.video,
            finished.seconds,
            crate::captions::to_json(&captions)?,
            credit::to_json(finished.credit)?,
            kept
        ],
    )?;
    tx.execute("DELETE FROM video_chapters WHERE element_id = ?1", [&kept])?;
    for (position, chapter) in finished.chapters.iter().enumerate() {
        tx.execute(
            "INSERT INTO video_chapters (id, element_id, title, start_seconds, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![uuid::Uuid::new_v4().to_string(), kept, chapter.title, chapter.start_seconds, position as i64],
        )?;
    }
    tx.execute(
        "UPDATE studio_videos SET kept_element_id = ?1 WHERE element_id = ?2",
        [&kept, element_id],
    )?;
    tx.execute(
        "UPDATE courses SET status = 'draft', updated_at = datetime('now') WHERE id = ?1",
        [course_id],
    )?;
    tx.commit()?;
    Ok(kept)
}

fn insert_before(conn: &Connection, element_id: &str, title: &str) -> Result<String> {
    let (chapter, position): (String, i64) = conn.query_row(
        "SELECT chapter_id, position FROM course_elements WHERE id = ?1",
        [element_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    conn.execute(
        "UPDATE course_elements SET position = position + 1 WHERE chapter_id = ?1 AND position >= ?2",
        params![chapter, position],
    )?;
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES (?1, ?2, ?3, 'video', ?4)",
        params![id, chapter, title, position],
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE local_identity (id INTEGER PRIMARY KEY, stake_address TEXT);
             INSERT INTO local_identity VALUES (1, 'me');
             CREATE TABLE courses (id TEXT PRIMARY KEY, author_address TEXT, status TEXT, updated_at TEXT);
             INSERT INTO courses VALUES ('mine', 'me', 'published', ''), ('theirs', 'them', 'draft', '');
             CREATE TABLE course_chapters (id TEXT PRIMARY KEY, course_id TEXT);
             INSERT INTO course_chapters VALUES ('ch', 'mine'), ('other', 'theirs');
             CREATE TABLE course_elements (id TEXT PRIMARY KEY, chapter_id TEXT, title TEXT, element_type TEXT,
                 content_inline TEXT, content_cid TEXT, position INTEGER, duration_seconds INTEGER,
                 captions_json TEXT, made_with_json TEXT);
             INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position) VALUES
                 ('intro', 'ch', 'Intro', 'text', 'Hello', 0), ('lesson', 'ch', 'Retention', 'text', 'Words', 1),
                 ('quiz', 'ch', 'Quiz', 'quiz', '{}', 2), ('film', 'ch', 'Film', 'video', NULL, 3),
                 ('foreign', 'other', 'Theirs', 'text', 'Words', 0);
             CREATE TABLE video_chapters (id TEXT PRIMARY KEY, element_id TEXT, title TEXT, start_seconds INTEGER, position INTEGER);
             CREATE TABLE studio_videos (element_id TEXT PRIMARY KEY, revision INTEGER, plan_json TEXT, kept_element_id TEXT, updated_at TEXT);
             CREATE TABLE studio_documents (kind TEXT, id TEXT, revision INTEGER, value TEXT);",
        )
        .unwrap();
        conn
    }

    fn plan(voice: Option<&str>, recordings: &[Option<&str>]) -> Value {
        let scene = |cid: &Option<&str>| match cid {
            Some(cid) => json!({"recording": {"cid": cid.repeat(64), "cuts": []}}),
            None => json!({}),
        };
        json!({"title": "Who comes back?", "voice": voice, "scenes": recordings.iter().map(scene).collect::<Vec<_>>()})
    }

    fn finished<'a>(video: &'a str, credit: &'a [MadeWith]) -> Finished<'a> {
        Finished {
            video,
            captions: None,
            chapters: &[],
            seconds: 90,
            credit,
        }
    }

    #[test]
    fn a_plan_is_saved_over_the_one_the_page_saw() {
        let conn = db();
        let save = |element: &str, revision, plan: &Value| {
            super::save(&conn, "mine", element, revision, plan)
        };
        let (first, _) = save("lesson", 0, &plan(None, &[Some("a"), Some("b")])).unwrap();
        assert_eq!(first.revision, 1);
        assert!(matches!(
            save("lesson", 0, &plan(None, &[None])),
            Err(Error::Conflict)
        ));
        let (second, dropped) = save("lesson", 1, &plan(None, &[Some("b"), None])).unwrap();
        assert_eq!((second.revision, dropped), (2, vec!["a".repeat(64)]));
        assert!(save("lesson", 2, &plan(None, &[Some("../")])).is_err());
        assert!(save("foreign", 0, &plan(None, &[None])).is_err());
        assert!(super::load(&conn, "theirs", "foreign").is_err());
    }

    #[test]
    fn a_kept_video_goes_before_its_lesson_and_is_replaced_in_place() {
        let conn = db();
        save(&conn, "mine", "lesson", 0, &plan(Some("af_heart"), &[None])).unwrap();
        let voice = credit(
            &conn,
            &load(&conn, "mine", "lesson").unwrap().unwrap(),
            "Kokoro 82M",
        )
        .unwrap();
        assert_eq!(voice[0].part, Part::Voice);
        let first = keep(&conn, "mine", "lesson", 1, &finished("one", &voice)).unwrap();
        let again = keep(&conn, "mine", "lesson", 1, &finished("two", &[])).unwrap();
        assert_eq!(first, again);
        let order: Vec<(String, String, Option<String>)> = conn
            .prepare("SELECT title, element_type, content_cid FROM course_elements WHERE chapter_id = 'ch' ORDER BY position")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        let titles: Vec<&str> = order.iter().map(|row| row.0.as_str()).collect();
        assert_eq!(
            titles,
            ["Intro", "Who comes back?", "Retention", "Quiz", "Film"]
        );
        assert_eq!(
            order[1],
            ("Who comes back?".into(), "video".into(), Some("two".into()))
        );
        let found = load(&conn, "mine", &first).unwrap().unwrap();
        assert_eq!(found.element_id, "lesson", "the video opens its project");
    }

    #[test]
    fn a_video_lesson_keeps_its_own_video() {
        let conn = db();
        save(&conn, "mine", "film", 0, &plan(None, &[Some("a")])).unwrap();
        let project = load(&conn, "mine", "film").unwrap().unwrap();
        assert!(credit(&conn, &project, "Kokoro 82M").unwrap().is_empty());
        assert!(
            keep(&conn, "mine", "film", 9, &finished("one", &[])).is_err(),
            "not the plan that was watched"
        );
        assert_eq!(
            keep(&conn, "mine", "film", 1, &finished("one", &[])).unwrap(),
            "film"
        );
    }
}
