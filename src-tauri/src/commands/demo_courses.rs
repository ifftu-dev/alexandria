use rusqlite::params;
use serde::Deserialize;

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::example_courses::{db_snapshot, hash_lines, snapshot_key};
use crate::profile::scope::ProfileState as State;
use crate::AppState;

// Installs the examples on every profile activation in published builds. Off:
// profiles start empty, so what appears comes from the learner or from peers.
// Turning it off removes nothing that is already installed.
const AUTO_SEED_DEMO_CONTENT: bool = false;

const CORPUS: &str = include_str!("../../../demo-world/content/courses.json");

/// Whether opening a profile installs the examples without being asked.
pub(super) const fn rolls_out() -> bool {
    AUTO_SEED_DEMO_CONTENT && !super::dev_seeds::development_build()
}

pub(crate) async fn install_for_profile(state: &AppState) -> Result<(), String> {
    if !rolls_out() {
        return Ok(());
    }
    let database = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let guard = database.lock().map_err(|e| e.to_string())?;
        let db = guard.as_ref().ok_or("database not initialized")?;
        let created = install_profile_content(db)?;
        log::info!("profile demo content ready: {created} new courses");
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| format!("demo content install task failed: {e}"))??;
    crate::commands::demo_resources::install_for_profile(state).await
}

/// Example courses only. Their plugins are not installed here: each one
/// arrives when its course is enrolled in or one of its activities is opened.
fn install_profile_content(db: &crate::db::Database) -> Result<usize, String> {
    Ok(import_examples(db.conn(), false)? + import_examples(db.conn(), true)?)
}

#[derive(Deserialize)]
struct Corpus {
    courses: Vec<ExampleCourse>,
}

#[derive(Deserialize)]
struct ExampleCourse {
    id: String,
    title: String,
    description: String,
    kind: String,
    tags: Vec<String>,
    skill_ids: Vec<String>,
    thumbnail_svg: Option<String>,
    previous_cover_sha256: String,
    chapters: Vec<ExampleChapter>,
}

#[derive(Deserialize)]
struct ExampleChapter {
    id: String,
    title: String,
    description: Option<String>,
    elements: Vec<ExampleElement>,
}

#[derive(Deserialize)]
struct ExampleElement {
    id: String,
    title: String,
    element_type: String,
    content_inline: Option<String>,
    /// The bundled video this element plays (`demo_resources::lesson_videos`)
    /// or, on a `text` element, the open-licence clip its notes are about.
    #[serde(default)]
    media_id: Option<String>,
    #[serde(default)]
    skill_tags: Vec<ExampleSkillTag>,
}

#[derive(Deserialize)]
struct ExampleSkillTag {
    skill_id: String,
    weight: f64,
}

#[tauri::command]
pub async fn import_demo_courses(state: State<'_, AppState>) -> Result<usize, String> {
    super::demo_resources::prepare_media(&state, course_media(false, None)?).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.import_examples",
            |db| import_examples(db.conn(), false),
        )
        .await
}

#[tauri::command]
pub async fn import_plugin_demo_course(state: State<'_, AppState>) -> Result<String, String> {
    super::demo_resources::prepare_media(&state, course_media(true, None)?).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.import_plugin_example",
            |db| {
                import_examples(db.conn(), true)?;
                let author: String = db
                    .conn()
                    .query_row(
                        "SELECT stake_address FROM local_identity WHERE id=1",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                Ok(entity_id(&[
                    "example-course-v1",
                    &author,
                    "course_plugin_demo",
                ]))
            },
        )
        .await
}

fn plugin_metadata(element: &ExampleElement) -> Result<Option<(String, String)>, String> {
    if element.element_type != "plugin" {
        return Ok(None);
    }
    let slug = match element.id.as_str() {
        "el_plugin_demo_workout" => "workout-assist",
        "el_plugin_demo_model_dna" | "el_plugin_demo_model_anatomy" => "model-explorer",
        "el_plugin_demo_music_reviews" => "music-reviews",
        "el_plugin_demo_irl_review" | "el_eng_6_4" | "el_eng_6_5" => "irl-review",
        "el_plugin_demo_pronunciation"
        | "el_eng_lab_dictation"
        | "el_eng_lab_reading"
        | "el_eng_lab_builder"
        | "el_eng_lab_writing"
        | "el_eng_lab_read_aloud" => "language-lab",
        "el_plugin_demo_chart_explore" | "el_plugin_demo_chart_match" => "chart-maker",
        "el_plugin_demo_editor_js_double" => "editor-javascript",
        "el_plugin_demo_editor_ts_sum" => "editor-typescript",
        "el_plugin_demo_editor_cpp_double" => "editor-cpp",
        "el_plugin_demo_editor_python_double" => "editor-python",
        _ => return Err("Unknown example plugin element".into()),
    };
    let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
        .iter()
        .find(|b| b.slug == slug)
        .ok_or("Example plugin is not bundled")?;
    // A lesson names the plugin by manifest id and the version it was
    // written for, so later compatible bundled versions still play it.
    let plugin_ref = crate::plugins::builtins::bundle_ref(bundle)?;
    Ok(Some((plugin_ref.plugin_id, plugin_ref.min_version)))
}

/// What one imported element stores: inline content, or a bundled video.
struct Lesson {
    kind: &'static str,
    inline: Option<String>,
    cid: Option<String>,
    duration_seconds: Option<i64>,
}

fn lesson(element: &ExampleElement) -> Result<Option<Lesson>, String> {
    if element.element_type == "video" {
        // External videos in the corpus are skipped; bundled ones import.
        let Some(media_id) = element.media_id.as_deref() else {
            return Ok(None);
        };
        let video = super::demo_resources::lesson_videos()?
            .into_iter()
            .find(|v| v.id == media_id)
            .ok_or("Example video is not bundled")?;
        return Ok(Some(Lesson {
            kind: "video",
            inline: None,
            cid: Some(super::demo_resources::media_cid(media_id)?),
            duration_seconds: Some(video.duration_seconds),
        }));
    }
    if let ("text", Some(media_id)) = (element.element_type.as_str(), element.media_id.as_deref()) {
        return Ok(Some(Lesson {
            kind: "text",
            inline: Some(
                super::demo_resources::video_notes(media_id)?
                    .ok_or("Example video has no notes")?,
            ),
            cid: None,
            duration_seconds: None,
        }));
    }
    Ok(lesson_content(element)?.map(|(kind, body)| Lesson {
        kind,
        inline: Some(body),
        cid: None,
        duration_seconds: None,
    }))
}

fn lesson_content(element: &ExampleElement) -> Result<Option<(&'static str, String)>, String> {
    let Some(content) = element.content_inline.as_ref().filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    match element.element_type.as_str() {
        "text" => Ok(Some(("text", content.clone()))),
        "plugin" => {
            plugin_metadata(element)?;
            let mut value: serde_json::Value =
                serde_json::from_str(content).map_err(|e| e.to_string())?;
            if let Some(code) = value["starter_code"].as_str() {
                value["starter_code"] = code.replace("\\n", "\n").into();
            }
            serde_json::to_string(&value)
                .map(|body| Some(("plugin", body)))
                .map_err(|e| e.to_string())
        }
        "quiz" => {
            // The retired corpus uses prompt/correct_indices. Convert it to
            // the current composer/player's single-choice quiz format.
            let mut value: serde_json::Value =
                serde_json::from_str(content).map_err(|e| e.to_string())?;
            let questions = value["questions"]
                .as_array_mut()
                .ok_or("Example quiz is missing questions")?;
            let mut multi = false;
            for question in questions {
                let answers = question["correct_indices"]
                    .as_array()
                    .ok_or("Example quiz is missing its answer")?;
                if answers.is_empty() {
                    return Err("Example quiz must have a correct answer".into());
                }
                let index = answers[0].as_u64().ok_or("Invalid quiz answer index")?;
                let options = question["options"].as_array().ok_or("Missing options")?;
                if index as usize >= options.len() || !options.iter().all(|v| v.is_string()) {
                    return Err("Invalid example quiz options".into());
                }
                if answers.len() > 1 {
                    multi = true;
                    question["type"] = "multiple_choice".into();
                }
                question["question"] = question["prompt"].clone();
                question["correct_index"] = index.into();
            }
            serde_json::to_string(&value)
                .map(|body| Some((if multi { "objective_multi_mcq" } else { "quiz" }, body)))
                .map_err(|e| e.to_string())
        }
        _ => Ok(None),
    }
}

/// The bundled videos the example courses play, or one course's when
/// `selected` names it.
pub(super) fn course_media(
    plugin_only: bool,
    selected: Option<&str>,
) -> Result<Vec<String>, String> {
    let corpus: Corpus = serde_json::from_str(CORPUS).map_err(|e| e.to_string())?;
    Ok(corpus
        .courses
        .into_iter()
        .filter(|c| {
            c.kind == "course"
                && (c.id == "course_plugin_demo") == plugin_only
                && selected.is_none_or(|id| c.id == id)
        })
        .flat_map(|c| c.chapters)
        .flat_map(|c| c.elements)
        .filter(|e| e.element_type == "video")
        .filter_map(|e| e.media_id)
        .collect())
}

fn import_examples(conn: &rusqlite::Connection, plugin_only: bool) -> Result<usize, String> {
    import_selected(conn, plugin_only, None)
}

pub(crate) fn import_selected(
    conn: &rusqlite::Connection,
    plugin_only: bool,
    selected: Option<&str>,
) -> Result<usize, String> {
    let corpus: Corpus = serde_json::from_str(CORPUS).map_err(|e| e.to_string())?;
    let author: String = conn
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    // Examples are the profile's own drafts, so they carry its own name.
    let owner_name = crate::domain::people::own_snapshot(conn);
    crate::db::with_transaction(conn, || {
        let mut created = 0;
        for course in corpus.courses.iter().filter(|c| {
            c.kind == "course"
                && (c.id == "course_plugin_demo") == plugin_only
                && selected.is_none_or(|id| c.id == id)
        }) {
            let id = entity_id(&["example-course-v1", &author, &course.id]);
            let description = if plugin_only {
                format!("Bundled plugin example for review. {}", course.description)
            } else if course
                .chapters
                .iter()
                .flat_map(|chapter| &chapter.elements)
                .any(|element| element.element_type == "plugin")
            {
                format!(
                    "AI-generated example for review. Narrated videos with synthetic voices, notes, quizzes and review tasks. {}",
                    course.description
                )
            } else {
                format!(
                    "AI-generated example for review. Lessons, quizzes and silent open-licence video clips. {}",
                    course.description
                )
            };
            let chapters = plan_chapters(&id, course)?;
            let inserted = conn.execute(
                "INSERT OR IGNORE INTO courses (id,title,description,author_address,tags,skill_ids,thumbnail_svg,kind,status,provenance,author_name,author_username) VALUES (?1,?2,?3,?4,?5,?6,?7,'course','draft','ai_generated',?8,?9)",
                params![id,course.title,description,author,serde_json::to_string(&course.tags).map_err(|e|e.to_string())?,serde_json::to_string(&course.skill_ids).map_err(|e|e.to_string())?,course.thumbnail_svg,owner_name.display_name,owner_name.username],
            ).map_err(|e|e.to_string())?;
            backfill_thumbnail(
                conn,
                &id,
                course.thumbnail_svg.as_deref(),
                &course.previous_cover_sha256,
            )?;
            if inserted == 1 {
                created += 1;
                write_chapters(conn, &id, &chapters)?;
            } else if refresh_wanted(conn, &id, course, &description, &chapters)? {
                conn.execute(
                    "UPDATE courses SET title=?2,description=?3,tags=?4,skill_ids=?5,updated_at=datetime('now') WHERE id=?1",
                    params![id,course.title,description,serde_json::to_string(&course.tags).map_err(|e|e.to_string())?,serde_json::to_string(&course.skill_ids).map_err(|e|e.to_string())?],
                ).map_err(|e|e.to_string())?;
                write_chapters(conn, &id, &chapters)?;
                log::info!("refreshed unedited example course {}", course.id);
            } else {
                continue;
            }
            let snapshot = db_snapshot(conn, &id)?;
            conn.execute(
                "INSERT INTO app_settings (key,value,scope) VALUES (?1,?2,'device') ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=datetime('now')",
                params![snapshot_key(&id), snapshot],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(created)
    })
}

/// One corpus element as this build imports it.
struct PlannedElement {
    id: String,
    title: String,
    lesson: Lesson,
    plugin: Option<(String, String)>,
    tags: Vec<(String, f64)>,
}

struct PlannedChapter {
    id: String,
    title: String,
    description: Option<String>,
    position: i64,
    elements: Vec<PlannedElement>,
}

fn plan_chapters(course_id: &str, course: &ExampleCourse) -> Result<Vec<PlannedChapter>, String> {
    let mut chapters = Vec::new();
    for (position, chapter) in course.chapters.iter().enumerate() {
        let id = entity_id(&[course_id, &chapter.id]);
        let mut elements = Vec::new();
        for element in &chapter.elements {
            let Some(lesson) = lesson(element)? else {
                continue;
            };
            elements.push(PlannedElement {
                id: entity_id(&[&id, &element.id]),
                title: element.title.clone(),
                lesson,
                plugin: plugin_metadata(element)?,
                tags: element
                    .skill_tags
                    .iter()
                    .map(|t| (t.skill_id.clone(), t.weight))
                    .collect(),
            });
        }
        if elements.is_empty() {
            continue;
        }
        chapters.push(PlannedChapter {
            id,
            title: chapter.title.clone(),
            description: chapter.description.clone(),
            position: position as i64,
            elements,
        });
    }
    Ok(chapters)
}

/// Insert the planned chapters and elements, or bring existing rows with the
/// same ids up to date. Upserts keep learner progress, notes and submissions,
/// which reference element ids without cascading.
fn write_chapters(
    conn: &rusqlite::Connection,
    course_id: &str,
    chapters: &[PlannedChapter],
) -> Result<(), String> {
    let mut keep = Vec::new();
    for chapter in chapters {
        conn.execute(
            "INSERT INTO course_chapters (id,course_id,title,description,position) VALUES (?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET title=excluded.title,description=excluded.description,position=excluded.position",
            params![chapter.id, course_id, chapter.title, chapter.description, chapter.position],
        )
        .map_err(|e| e.to_string())?;
        for (position, element) in chapter.elements.iter().enumerate() {
            let lesson = &element.lesson;
            conn.execute(
                "INSERT INTO course_elements (id,chapter_id,title,element_type,content_inline,position,plugin_id,plugin_min_version,content_cid,duration_seconds) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET chapter_id=excluded.chapter_id,title=excluded.title,element_type=excluded.element_type,content_inline=excluded.content_inline,position=excluded.position,plugin_id=excluded.plugin_id,plugin_min_version=excluded.plugin_min_version,content_cid=excluded.content_cid,duration_seconds=excluded.duration_seconds",
                params![element.id,chapter.id,element.title,lesson.kind,lesson.inline,position as i64,element.plugin.as_ref().map(|p| &p.0),element.plugin.as_ref().map(|p| &p.1),lesson.cid,lesson.duration_seconds],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM element_skill_tags WHERE element_id=?1",
                [&element.id],
            )
            .map_err(|e| e.to_string())?;
            for (skill_id, weight) in &element.tags {
                conn.execute(
                    "INSERT INTO element_skill_tags (element_id,skill_id,weight) VALUES (?1,?2,?3)",
                    params![element.id, skill_id, weight],
                )
                .map_err(|e| e.to_string())?;
            }
            keep.push(element.id.clone());
        }
    }
    // Elements the corpus no longer has go, unless a learner record points at
    // them; chapters left empty go with them.
    let keep = serde_json::to_string(&keep).map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM course_elements WHERE chapter_id IN (SELECT id FROM course_chapters WHERE course_id=?1)
           AND id NOT IN (SELECT value FROM json_each(?2))
           AND id NOT IN (SELECT element_id FROM element_progress)
           AND id NOT IN (SELECT element_id FROM element_submissions)
           AND id NOT IN (SELECT element_id FROM course_notes WHERE element_id IS NOT NULL)",
        params![course_id, keep],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM course_chapters WHERE course_id=?1
           AND id NOT IN (SELECT chapter_id FROM course_elements)
           AND id NOT IN (SELECT chapter_id FROM course_notes WHERE chapter_id IS NOT NULL)",
        [course_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// [`db_snapshot`] of the rows [`write_chapters`] would leave behind.
fn planned_snapshot(title: &str, description: &str, chapters: &[PlannedChapter]) -> String {
    let mut lines = vec![serde_json::json!(["course", title, description]).to_string()];
    for chapter in chapters {
        lines.push(
            serde_json::json!([
                "chapter",
                chapter.id,
                chapter.title,
                chapter.description,
                chapter.position
            ])
            .to_string(),
        );
        for (position, element) in chapter.elements.iter().enumerate() {
            let lesson = &element.lesson;
            lines.push(
                serde_json::json!([
                    "element",
                    element.id,
                    chapter.id,
                    element.title,
                    lesson.kind,
                    lesson.inline,
                    lesson.cid,
                    lesson.duration_seconds,
                    position as i64
                ])
                .to_string(),
            );
        }
    }
    hash_lines(lines)
}

/// Whether an existing example draft should be brought up to this build's
/// corpus: only while nobody has edited it since it was imported.
fn refresh_wanted(
    conn: &rusqlite::Connection,
    course_id: &str,
    course: &ExampleCourse,
    description: &str,
    chapters: &[PlannedChapter],
) -> Result<bool, String> {
    let (title, status): (String, String) = conn
        .query_row(
            "SELECT title,status FROM courses WHERE id=?1",
            [course_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if status != "draft" {
        return Ok(false);
    }
    let current = db_snapshot(conn, course_id)?;
    let recorded: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            [snapshot_key(course_id)],
            |r| r.get(0),
        )
        .ok();
    if let Some(recorded) = recorded {
        // Edited since import: keep the author's version.
        return Ok(recorded == current
            && current != planned_snapshot(&course.title, description, chapters));
    }
    // Imported before snapshots were recorded. Treat it as unedited when the
    // course title matches and every chapter and element is still a corpus
    // row under its corpus title.
    if title != course.title {
        return Ok(false);
    }
    let planned: std::collections::HashMap<&str, &str> = chapters
        .iter()
        .map(|c| (c.id.as_str(), c.title.as_str()))
        .chain(
            chapters
                .iter()
                .flat_map(|c| &c.elements)
                .map(|e| (e.id.as_str(), e.title.as_str())),
        )
        .collect();
    let mut rows = conn
        .prepare("SELECT id,title FROM course_chapters WHERE course_id=?1 UNION ALL SELECT e.id,e.title FROM course_elements e JOIN course_chapters c ON c.id=e.chapter_id WHERE c.course_id=?1")
        .map_err(|e| e.to_string())?;
    let rows = rows
        .query_map([course_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows
        .iter()
        .all(|(id, title)| planned.get(id.as_str()) == Some(&title.as_str())))
}

pub(crate) fn backfill_thumbnail(
    conn: &rusqlite::Connection,
    id: &str,
    svg: Option<&str>,
    previous_cover_sha256: &str,
) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let Some(svg) = svg else { return Ok(()) };
    let (current, cid): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT thumbnail_svg,thumbnail_cid FROM courses WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let old = current.as_deref().unwrap_or_default();
    if cid.is_some_and(|v| !v.trim().is_empty()) || old == svg {
        return Ok(());
    }
    // Refresh only the exact previous bundled image for this example.
    if old.trim().is_empty() || hex::encode(Sha256::digest(old.as_bytes())) == previous_cover_sha256
    {
        conn.execute(
            "UPDATE courses SET thumbnail_svg=?2 WHERE id=?1",
            params![id, svg],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_matching_bundled_covers_are_replaced() {
        use sha2::{Digest, Sha256};
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE courses(id TEXT, thumbnail_svg TEXT, thumbnail_cid TEXT);
        INSERT INTO courses VALUES ('example','old',NULL),('custom','user',NULL),('cid','old','custom-cid'),('empty',NULL,NULL);").unwrap();
        let digest = hex::encode(Sha256::digest(b"old"));
        for (id, expected) in [
            ("example", "new"),
            ("empty", "new"),
            ("custom", "user"),
            ("cid", "old"),
        ] {
            for _ in 0..2 {
                backfill_thumbnail(&conn, id, Some("new"), &digest).unwrap();
                let stored: String = conn
                    .query_row("SELECT thumbnail_svg FROM courses WHERE id=?1", [id], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(stored, expected);
            }
        }
    }

    #[test]
    fn every_profile_gets_owned_content_without_plugins_or_learner_results() {
        let mut course_ids = Vec::new();
        for author in ["profile-one", "profile-two"] {
            let db = crate::db::Database::open_in_memory().unwrap();
            db.run_migrations().unwrap();
            crate::db::bundled::install_bundled_data(db.conn()).unwrap();
            db.conn().execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,?1,'key')", [author]).unwrap();
            assert_eq!(install_profile_content(&db).unwrap(), 10);
            let id = entity_id(&["example-course-v1", author, "course_algo_101"]);
            db.conn()
                .execute("UPDATE courses SET title='Keep my edit' WHERE id=?1", [&id])
                .unwrap();
            assert_eq!(install_profile_content(&db).unwrap(), 0);
            let title: String = db
                .conn()
                .query_row("SELECT title FROM courses WHERE id=?1", [&id], |r| r.get(0))
                .unwrap();
            assert_eq!(title, "Keep my edit");
            let owned: i64 = db
                .conn()
                .query_row(
                    "SELECT count(*) FROM courses WHERE author_address=?1 AND status='draft'",
                    [author],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(owned, 10);
            let installed: i64 = db
                .conn()
                .query_row("SELECT count(*) FROM plugin_installed", [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                installed, 0,
                "example courses must not install their plugins"
            );
            let results: i64 = db.conn().query_row("SELECT (SELECT count(*) FROM credentials) + (SELECT count(*) FROM enrollments)", [], |r| r.get(0)).unwrap();
            assert_eq!(results, 0);
            course_ids.push(id);
        }
        assert_ne!(course_ids[0], course_ids[1]);
    }

    #[test]
    fn every_example_course_and_tutorial_has_its_own_bundled_video() {
        let corpus: Corpus = serde_json::from_str(CORPUS).unwrap();
        assert_eq!(corpus.courses.len(), 17);
        let bundled = crate::commands::demo_resources::lesson_videos().unwrap();
        let mut played = Vec::new();
        for course in &corpus.courses {
            let before = played.len();
            for chapter in &course.chapters {
                for (at, element) in chapter.elements.iter().enumerate() {
                    let Some(media_id) = &element.media_id else {
                        continue;
                    };
                    if element.element_type != "video" {
                        assert_eq!(element.element_type, "text", "{}", element.id);
                        continue;
                    }
                    crate::commands::demo_resources::media_cid(media_id).unwrap();
                    played.push(media_id.clone());
                    if !media_id.starts_with("ov_") {
                        continue;
                    }
                    let video = bundled.iter().find(|v| &v.id == media_id).unwrap();
                    assert_eq!(element.title, video.title);
                    // The credit comes straight after the clip it is for.
                    let notes = &chapter.elements[at + 1];
                    assert_eq!(notes.media_id.as_ref(), Some(media_id), "{}", element.id);
                    let lesson = lesson(notes).unwrap().unwrap();
                    assert_eq!(lesson.kind, "text");
                    assert!(lesson.inline.unwrap().contains("Licence: "));
                }
            }
            assert!(played.len() > before, "{} has no video", course.id);
        }
        let all = played.len();
        played.sort();
        played.dedup();
        assert_eq!(played.len(), all, "no clip is used twice");
        assert!(bundled.iter().all(|v| played.contains(&v.id)));
    }

    #[test]
    fn plugin_showcase_uses_current_bundles_and_preserves_edits() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        db.conn().execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'plugin-owner','demo-key')", []).unwrap();
        assert_eq!(import_examples(db.conn(), true).unwrap(), 1);
        let mut query = db.conn().prepare("SELECT element_type,plugin_id,plugin_min_version,content_inline FROM course_elements WHERE element_type='plugin' ORDER BY id").unwrap();
        let elements = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(elements.len(), 12);
        let mut read_aloud = 0;
        let mut editors = 0;
        let mut charts = Vec::new();
        for (kind, id, version, content) in elements {
            assert_eq!(kind, "plugin");
            let lesson = crate::plugins::identity::PluginRef::new(&id, &version);
            let bundle =
                crate::plugins::builtins::find_bundle_for(&lesson).expect("a bundled plugin");
            let manifest =
                crate::plugins::manifest::parse_and_validate(bundle.manifest_json).unwrap();
            assert_eq!(version, manifest.version);
            let config: serde_json::Value = serde_json::from_str(&content).unwrap();
            if bundle.slug == "language-lab" {
                assert_eq!(config["activity"], "read_aloud");
                assert_eq!(config["lang"], "en");
                let items = config["items"].as_array().unwrap();
                assert!(!items.is_empty());
                assert!(items
                    .iter()
                    .all(|item| item["text"].as_str().is_some_and(|s| !s.trim().is_empty())));
                read_aloud += 1;
            }
            if bundle.slug == "chart-maker" {
                charts.push(config.clone());
            }
            if let Some(code) = config["starter_code"].as_str() {
                editors += 1;
                assert!(code.contains('\n'));
                assert!(!code.contains("\\n"));
                assert!(!config["grader_private"]["tests"]
                    .as_array()
                    .unwrap()
                    .is_empty());
                assert!(bundle.grader_wasm.is_some());
            }
        }
        assert_eq!(read_aloud, 1);
        assert_eq!(editors, 4);
        // Chart Maker: a free explorer and a graded match-the-graph challenge
        // whose target and range are what the grader reads.
        assert_eq!(charts.len(), 2);
        assert!(charts.iter().any(|c| c.get("target").is_none()));
        let challenge = charts
            .iter()
            .find(|c| c["target"].is_string())
            .expect("a challenge");
        assert!(challenge["x_min"].as_f64() < challenge["x_max"].as_f64());
        assert!(challenge.get("grader_private").is_none());
        let id = entity_id(&["example-course-v1", "plugin-owner", "course_plugin_demo"]);
        // An earlier showcase has no pronunciation chapter or recorded snapshot.
        let chapter_id = entity_id(&[&id, "ch_plugin_demo_language_lab"]);
        let imported = db_snapshot(db.conn(), &id).unwrap();
        db.conn()
            .execute("DELETE FROM course_chapters WHERE id=?1", [&chapter_id])
            .unwrap();
        db.conn()
            .execute("DELETE FROM app_settings WHERE key=?1", [snapshot_key(&id)])
            .unwrap();
        assert_ne!(db_snapshot(db.conn(), &id).unwrap(), imported);
        assert_eq!(import_examples(db.conn(), true).unwrap(), 0);
        assert_eq!(db_snapshot(db.conn(), &id).unwrap(), imported);
        db.conn()
            .execute("UPDATE courses SET title='My showcase' WHERE id=?1", [&id])
            .unwrap();
        assert_eq!(import_examples(db.conn(), true).unwrap(), 0);
        let (title, author, status): (String, String, String) = db
            .conn()
            .query_row(
                "SELECT title,author_address,status FROM courses WHERE id=?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (title.as_str(), author.as_str(), status.as_str()),
            ("My showcase", "plugin-owner", "draft")
        );
    }

    #[test]
    fn examples_are_owned_drafts_and_reimport_preserves_edits() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        db.conn().execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'demo-owner','demo-key')",[]).unwrap();
        assert_eq!(import_examples(db.conn(), false).unwrap(), 9);
        let bad:i64=db.conn().query_row("SELECT count(*) FROM courses WHERE author_address!='demo-owner' OR status!='draft' OR provenance!='ai_generated' OR content_cid IS NOT NULL",[],|r|r.get(0)).unwrap();
        assert_eq!(bad, 0);
        let external:i64=db.conn().query_row("SELECT count(*) FROM course_elements WHERE element_type NOT IN ('text','quiz','objective_multi_mcq','plugin','video') OR (content_cid IS NOT NULL) != (element_type='video')",[],|r|r.get(0)).unwrap();
        assert_eq!(external, 0);
        // Every imported video is a bundled lesson video, with its duration.
        let bundled = crate::commands::demo_resources::lesson_videos().unwrap();
        let mut query = db
            .conn()
            .prepare("SELECT content_cid,duration_seconds FROM course_elements WHERE element_type='video'")
            .unwrap();
        let videos: Vec<(String, i64)> = query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(videos.len(), course_media(false, None).unwrap().len());
        for (cid, seconds) in videos {
            let video = bundled
                .iter()
                .find(|v| crate::commands::demo_resources::media_cid(&v.id).unwrap() == cid)
                .expect("bundled video");
            assert_eq!(seconds, video.duration_seconds);
        }
        // Plugin elements outside the showcase are the English course's two
        // IRL Review speaking tasks and its five Language Lab activities, all
        // on the current bundled plugins.
        let mut query = db
            .conn()
            .prepare("SELECT plugin_id,plugin_min_version,content_inline FROM course_elements WHERE element_type='plugin' ORDER BY id")
            .unwrap();
        let rows: Vec<(Option<String>, Option<String>, String)> = query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut slugs = Vec::new();
        let mut activities = Vec::new();
        for (id, version, content) in rows {
            let lesson = crate::plugins::identity::PluginRef::new(
                id.expect("plugin id"),
                version.expect("minimum version"),
            );
            let bundle =
                crate::plugins::builtins::find_bundle_for(&lesson).expect("a bundled plugin");
            slugs.push(bundle.slug);
            if bundle.slug == "language-lab" {
                let config: serde_json::Value = serde_json::from_str(&content).unwrap();
                activities.push(config["activity"].as_str().unwrap().to_owned());
            }
        }
        slugs.sort_unstable();
        assert_eq!(
            slugs,
            [
                "irl-review",
                "irl-review",
                "language-lab",
                "language-lab",
                "language-lab",
                "language-lab",
                "language-lab",
            ]
        );
        activities.sort();
        assert_eq!(
            activities,
            ["builder", "dictation", "read_aloud", "reading", "writing"]
        );
        let id = entity_id(&["example-course-v1", "demo-owner", "course_algo_101"]);
        db.conn()
            .execute(
                "UPDATE courses SET title='My edited course' WHERE id=?1",
                [&id],
            )
            .unwrap();
        assert_eq!(import_examples(db.conn(), false).unwrap(), 0);
        let title: String = db
            .conn()
            .query_row("SELECT title FROM courses WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "My edited course");
        let quiz: String = db
            .conn()
            .query_row(
                "SELECT content_inline FROM course_elements WHERE element_type='quiz' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let quiz: serde_json::Value = serde_json::from_str(&quiz).unwrap();
        assert!(quiz["questions"][0]["question"].is_string());
        assert!(quiz["questions"][0]["correct_index"].is_u64());
    }

    #[test]
    fn unedited_examples_follow_the_corpus_and_edited_ones_stay() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        let conn = db.conn();
        conn.execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'demo-owner','demo-key')",[]).unwrap();
        assert_eq!(import_examples(conn, false).unwrap(), 9);
        let id = entity_id(&[
            "example-course-v1",
            "demo-owner",
            "course_english_hindi_101",
        ]);
        let videos = |conn: &rusqlite::Connection| -> i64 {
            conn.query_row("SELECT count(*) FROM course_elements e JOIN course_chapters c ON c.id=e.chapter_id WHERE c.course_id=?1 AND e.element_type='video'", [&id], |r| r.get(0)).unwrap()
        };
        let drop_videos = |conn: &rusqlite::Connection| {
            conn.execute("DELETE FROM course_elements WHERE element_type='video' AND chapter_id IN (SELECT id FROM course_chapters WHERE course_id=?1)", [&id]).unwrap();
        };
        let record = |conn: &rusqlite::Connection| {
            conn.execute(
                "UPDATE app_settings SET value=?2 WHERE key=?1",
                params![snapshot_key(&id), db_snapshot(conn, &id).unwrap()],
            )
            .unwrap();
        };
        assert_eq!(videos(conn), 21);
        let imported = db_snapshot(conn, &id).unwrap();

        // A copy imported before snapshots existed, without the videos.
        drop_videos(conn);
        conn.execute("DELETE FROM app_settings WHERE key=?1", [snapshot_key(&id)])
            .unwrap();
        assert_eq!(import_examples(conn, false).unwrap(), 0);
        assert_eq!(videos(conn), 21);
        assert_eq!(db_snapshot(conn, &id).unwrap(), imported);

        // A copy recorded by an earlier build, left as imported.
        drop_videos(conn);
        record(conn);
        assert_eq!(import_examples(conn, false).unwrap(), 0);
        assert_eq!(videos(conn), 21);
        let first: String = conn.query_row("SELECT e.element_type FROM course_elements e JOIN course_chapters c ON c.id=e.chapter_id WHERE c.course_id=?1 ORDER BY c.position,e.position LIMIT 1", [&id], |r| r.get(0)).unwrap();
        assert_eq!(first, "video");

        // An edited copy keeps the author's version.
        drop_videos(conn);
        record(conn);
        conn.execute(
            "UPDATE courses SET title='My English course' WHERE id=?1",
            [&id],
        )
        .unwrap();
        assert_eq!(import_examples(conn, false).unwrap(), 0);
        assert_eq!(videos(conn), 0);
        let title: String = conn
            .query_row("SELECT title FROM courses WHERE id=?1", [&id], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "My English course");
    }
}
