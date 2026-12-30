use rusqlite::params;
use serde::Deserialize;

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::opinions::OpinionExample;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

const RESOURCES: &str = include_str!("../../../demo-world/content/resources.json");
const LESSON_VIDEOS: &str = include_str!("../../../demo-world/content/english-videos.json");
const OPEN_VIDEOS: &str = include_str!("../../../demo-world/content/open-videos.json");

macro_rules! media {
    ($($extension:literal: [$($id:literal),+ $(,)?]),+ $(,)?) => {
        const MEDIA: &[(&str, &[u8])] = &[$($(($id, include_bytes!(concat!("../../../demo-world/content/videos/", $id, ".", $extension)))),+),+];
    };
}
media!(
    "mp4": [
        "counting",
        "binary-search",
        "merge-sort",
        "hash-tables",
        "http",
        "state",
        "validation",
        "sql",
        "op_cs_01",
        "op_cs_02",
        "op_web_01",
        "op_cyber_01",
        "op_design_01",
        "op_design_02",
        "op_civics_01",
        "eng_v_1_1",
        "eng_v_1_2",
        "eng_v_1_3",
        "eng_v_1_4",
        "eng_v_2_1",
        "eng_v_2_2",
        "eng_v_2_3",
        "eng_v_2_4",
        "eng_v_3_1",
        "eng_v_3_2",
        "eng_v_3_3",
        "eng_v_3_4",
        "eng_v_4_1",
        "eng_v_4_2",
        "eng_v_4_3",
        "eng_v_5_1",
        "eng_v_5_2",
        "eng_v_5_3",
        "eng_v_6_1",
        "eng_v_6_2",
        "eng_v_6_3",
        "ov_selection_sort",
        "ov_quick_sort",
        "ov_shortest_path",
        "ov_web_request",
        "ov_scatter_plot",
        "ov_regression_errors",
        "ov_perceptron",
        "ov_public_key",
        "ov_xor_key",
        "ov_typing_search",
        "ov_typing_fluent",
        "ov_binary_tree",
        "ov_dice",
        "ov_orlyk_constitution",
        "ov_constitution_care",
        "ov_mint_quarters",
        "ov_rowing_crews",
        "ov_piano_hand_mp4",
        "ov_river_portrait",
    ],
    "webm": [
        "ov_piano_hand_webm",
    ],
);

const THUMBNAILS: &[(&str, &[u8])] = &[
    (
        "op_cs_01",
        include_bytes!("../../../demo-world/content/thumbnails/op_cs_01.jpg"),
    ),
    (
        "op_cs_02",
        include_bytes!("../../../demo-world/content/thumbnails/op_cs_02.jpg"),
    ),
    (
        "op_web_01",
        include_bytes!("../../../demo-world/content/thumbnails/op_web_01.jpg"),
    ),
    (
        "op_cyber_01",
        include_bytes!("../../../demo-world/content/thumbnails/op_cyber_01.jpg"),
    ),
    (
        "op_design_01",
        include_bytes!("../../../demo-world/content/thumbnails/op_design_01.jpg"),
    ),
    (
        "op_design_02",
        include_bytes!("../../../demo-world/content/thumbnails/op_design_02.jpg"),
    ),
    (
        "op_civics_01",
        include_bytes!("../../../demo-world/content/thumbnails/op_civics_01.jpg"),
    ),
];

#[derive(Deserialize)]
struct Resources {
    media: Vec<Media>,
    courses: Vec<VideoCourse>,
    classrooms: Vec<Classroom>,
}
#[derive(Deserialize)]
struct Media {
    id: String,
    title: String,
    skill_id: Option<String>,
    duration_seconds: i64,
    scenes: Vec<Scene>,
}
#[derive(Deserialize)]
struct LessonVideoSpec {
    videos: Vec<LessonVideo>,
}

/// A bundled video that an example course plays (`media_id` on a corpus
/// `video` element). Its bytes are in `MEDIA`. Narrated ones have their script
/// in `english-videos.json`; open-licence footage is in `open-videos.json`.
#[derive(Deserialize)]
pub(super) struct LessonVideo {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) duration_seconds: i64,
}

pub(super) fn lesson_videos() -> Result<Vec<LessonVideo>, String> {
    let narrated: LessonVideoSpec =
        serde_json::from_str(LESSON_VIDEOS).map_err(|e| e.to_string())?;
    let open: LessonVideoSpec = serde_json::from_str(OPEN_VIDEOS).map_err(|e| e.to_string())?;
    Ok(narrated.videos.into_iter().chain(open.videos).collect())
}

#[derive(Deserialize)]
struct OpenVideoSpec {
    sources: std::collections::BTreeMap<String, OpenVideoSource>,
    videos: Vec<OpenVideo>,
}

/// Where a clip's footage came from, as its licence asks us to say.
#[derive(Deserialize)]
struct OpenVideoSource {
    title: String,
    page: String,
    author: String,
    license: String,
    license_url: Option<String>,
}

#[derive(Deserialize)]
struct OpenVideo {
    id: String,
    source: String,
    changes: String,
    summary: Vec<String>,
    watch_for: Vec<String>,
    transcript: Vec<TranscriptLine>,
}

#[derive(Deserialize)]
struct TranscriptLine {
    at: u32,
    text: String,
}

fn open_video(id: &str) -> Result<Option<(OpenVideo, OpenVideoSource)>, String> {
    let mut spec: OpenVideoSpec = serde_json::from_str(OPEN_VIDEOS).map_err(|e| e.to_string())?;
    let Some(video) = spec.videos.into_iter().find(|v| v.id == id) else {
        return Ok(None);
    };
    let source = spec
        .sources
        .remove(&video.source)
        .ok_or_else(|| format!("missing source for bundled video: {id}"))?;
    Ok(Some((video, source)))
}

/// One line naming a bundled video's origin, for the test-data picker.
pub(super) fn media_summary(id: &str) -> Result<String, String> {
    Ok(match open_video(id)? {
        Some((_, source)) => format!(
            "Silent open-licence footage. {}, {}.",
            source.author, source.license
        ),
        None => "Bundled narrated lesson video with synthetic narration.".into(),
    })
}

/// The reading lesson that goes with an open-licence clip: what it teaches,
/// what to look for, a transcript, and the credit its licence requires. It is
/// built here so the credit travels with every published copy of the course.
/// `None` for the narrated videos, which are original.
pub(super) fn video_notes(id: &str) -> Result<Option<String>, String> {
    let Some((video, source)) = open_video(id)? else {
        return Ok(None);
    };
    let list = |items: &[String]| {
        items
            .iter()
            .map(|item| format!("<li>{}</li>", html(item)))
            .collect::<String>()
    };
    let summary: String = video
        .summary
        .iter()
        .map(|p| format!("<p>{}</p>", html(p)))
        .collect();
    let transcript: String = video
        .transcript
        .iter()
        .map(|line| {
            format!(
                "<li><strong>{}:{:02}</strong> {}</li>",
                line.at / 60,
                line.at % 60,
                html(&line.text)
            )
        })
        .collect();
    let licence_url = source
        .license_url
        .map(|url| format!(" ({})", html(&url)))
        .unwrap_or_default();
    Ok(Some(format!(
        "{summary}<h2>Look for</h2><ul>{}</ul><h2>Transcript</h2><p>The clip has no sound.</p><ul>{transcript}</ul><h2>Credit</h2><p>“{}” by {}. Licence: {}{licence_url}. Source: {}. Changes: {}. The author does not endorse this course.</p>",
        list(&video.watch_for),
        html(&source.title),
        html(&source.author),
        html(&source.license),
        html(&source.page),
        html(&video.changes),
    )))
}

#[derive(Deserialize)]
struct Scene {
    title: String,
    body: String,
}
#[derive(Deserialize)]
struct VideoCourse {
    id: String,
    title: String,
    description: String,
    lesson_ids: Vec<String>,
    thumbnail_svg: String,
    previous_cover_sha256: String,
}
#[derive(Deserialize)]
struct Classroom {
    id: String,
    name: String,
    description: String,
    channels: Vec<String>,
}

pub(super) fn media_bytes(id: &str) -> Result<&'static [u8], String> {
    MEDIA
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, bytes)| *bytes)
        .ok_or_else(|| format!("missing bundled video: {id}"))
}
pub(super) fn media_cid(id: &str) -> Result<String, String> {
    Ok(blake3::hash(media_bytes(id)?).to_hex().to_string())
}
/// Title and length in seconds of a bundled teaching clip.
pub(super) fn media_info(id: &str) -> Result<(String, i64), String> {
    let resources: Resources = serde_json::from_str(RESOURCES).map_err(|e| e.to_string())?;
    resources
        .media
        .into_iter()
        .map(|m| (m.id, m.title, m.duration_seconds))
        .chain(
            lesson_videos()?
                .into_iter()
                .map(|v| (v.id, v.title, v.duration_seconds)),
        )
        .find(|(media_id, ..)| media_id == id)
        .map(|(_, title, seconds)| (title, seconds))
        .ok_or_else(|| format!("missing bundled video: {id}"))
}
pub(super) fn thumbnail_bytes(id: &str) -> Result<&'static [u8], String> {
    THUMBNAILS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, bytes)| *bytes)
        .ok_or_else(|| format!("Missing bundled thumbnail: {id}"))
}
fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) async fn install_for_profile(state: &AppState) -> Result<(), String> {
    use crate::content_store::content;
    for (_id, bytes) in MEDIA.iter().chain(THUMBNAILS) {
        let cid = blake3::hash(bytes).to_hex().to_string();
        if !content::has(&state.content_node, &cid)
            .await
            .map_err(|e| e.to_string())?
        {
            // These are original bundled examples, safe to address by their
            // public bytes. No profile data is included in a teaching clip.
            content::add_bytes_unencrypted(&state.content_node, bytes)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    let database = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let guard = database.lock().map_err(|e| e.to_string())?;
        let db = guard.as_ref().ok_or("database not initialized")?;
        install_rows(db.conn())?;
        log::info!("profile resources ready: 3 classrooms, 2 video courses, {} local videos; retired viewpoints removed", MEDIA.len());
        Ok::<_, String>(())
    }).await.map_err(|e| format!("resource install task failed: {e}"))?
}

/// Store and pin bundled videos in this profile, so the example lessons that
/// use them play offline and can be published.
pub(super) async fn prepare_media(
    state: &State<'_, AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let lease = state.profile_lease();
    store_media(&state.content_node, &ids, || lease.is_current()).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.pin_example_media",
            move |db| pin_media(db.conn(), &ids),
        )
        .await
}

async fn store_media(
    node: &crate::content_store::node::ContentNode,
    ids: &[String],
    session_is_current: impl Fn() -> bool,
) -> Result<(), String> {
    use crate::content_store::content;
    for id in ids {
        if !session_is_current() {
            return Err("Profile session is locked or has changed".into());
        }
        if !content::has(node, &media_cid(id)?)
            .await
            .map_err(|e| e.to_string())?
        {
            content::add_bytes_unencrypted(node, media_bytes(id)?)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn pin_media(conn: &rusqlite::Connection, ids: &[String]) -> Result<(), String> {
    for id in ids {
        install_selected_rows(conn, Some(&format!("media:{id}")))?;
    }
    Ok(())
}

fn install_rows(conn: &rusqlite::Connection) -> Result<(), String> {
    install_selected_rows(conn, None)
}

pub(super) fn install_selected_rows(
    conn: &rusqlite::Connection,
    selected: Option<&str>,
) -> Result<(), String> {
    let resources: Resources = serde_json::from_str(RESOURCES).map_err(|e| e.to_string())?;
    let author: String = conn
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    // Examples are the profile's own, so they carry its own name, and its
    // classrooms are known by its DID.
    let owner_name = crate::domain::people::own_snapshot(conn);
    let owner_did = crate::commands::identity::local_did(conn);
    crate::db::with_transaction(conn, || {
        for item in resources
            .media
            .iter()
            .filter(|m| selected.is_none_or(|s| s == format!("media:{}", m.id)))
        {
            let cid = media_cid(&item.id)?;
            crate::content_store::storage::upsert_pin(
                conn,
                &cid,
                "course",
                media_bytes(&item.id)?.len() as u64,
                false,
            )
            .map_err(|e| e.to_string())?;
        }
        for video in lesson_videos()?
            .iter()
            .filter(|v| selected.is_none_or(|s| s == format!("media:{}", v.id)))
        {
            let cid = media_cid(&video.id)?;
            crate::content_store::storage::upsert_pin(
                conn,
                &cid,
                "course",
                media_bytes(&video.id)?.len() as u64,
                false,
            )
            .map_err(|e| e.to_string())?;
        }
        for (_, bytes) in THUMBNAILS
            .iter()
            .filter(|(id, _)| selected.is_none_or(|s| s == format!("thumbnail:{id}")))
        {
            let cid = blake3::hash(bytes).to_hex().to_string();
            crate::content_store::storage::upsert_pin(
                conn,
                &cid,
                "opinion",
                bytes.len() as u64,
                false,
            )
            .map_err(|e| e.to_string())?;
        }
        // Retire only the seven bundled viewpoints. Keep their media pinned:
        // existing signed discussions can reference these same public clips.
        for (id, _) in THUMBNAILS {
            conn.execute("DELETE FROM demo_opinion_examples WHERE id=?1", [id])
                .map_err(|e| e.to_string())?;
        }
        for course in resources
            .courses
            .iter()
            .filter(|c| selected.is_none_or(|s| s == format!("video:{}", c.id)))
        {
            let id = entity_id(&["example-video-course-v1", &author, &course.id]);
            let lessons = course
                .lesson_ids
                .iter()
                .map(|key| {
                    resources
                        .media
                        .iter()
                        .find(|m| &m.id == key)
                        .ok_or("course video missing")
                })
                .collect::<Result<Vec<_>, _>>()?;
            let skills: Vec<&str> = lessons
                .iter()
                .filter_map(|m| m.skill_id.as_deref())
                .collect();
            let inserted = conn.execute("INSERT OR IGNORE INTO courses (id,title,description,author_address,tags,skill_ids,kind,status,provenance,author_name,author_username) VALUES (?1,?2,?3,?4,'[\"video\",\"bundled\"]',?5,'course','draft','ai_generated',?6,?7)", params![id,course.title,format!("AI-generated teaching videos with synthetic narration. {}",course.description),author,serde_json::to_string(&skills).map_err(|e|e.to_string())?,owner_name.display_name,owner_name.username]).map_err(|e| e.to_string())?;
            crate::commands::demo_courses::backfill_thumbnail(
                conn,
                &id,
                Some(&course.thumbnail_svg),
                &course.previous_cover_sha256,
            )?;
            if inserted == 0 {
                continue;
            }
            let chapter_id = entity_id(&[&id, "lessons"]);
            conn.execute("INSERT INTO course_chapters (id,course_id,title,position) VALUES (?1,?2,'Video lessons and transcripts',0)",params![chapter_id,id]).map_err(|e| e.to_string())?;
            for (position, lesson) in lessons.iter().enumerate() {
                let element_id = entity_id(&[&chapter_id, &lesson.id]);
                conn.execute("INSERT INTO course_elements (id,chapter_id,title,element_type,content_cid,position,duration_seconds) VALUES (?1,?2,?3,'video',?4,?5,?6)",params![element_id,chapter_id,lesson.title,media_cid(&lesson.id)?,(position*2) as i64,lesson.duration_seconds]).map_err(|e|e.to_string())?;
                if let Some(skill) = &lesson.skill_id {
                    conn.execute("INSERT INTO element_skill_tags (element_id,skill_id,weight) VALUES (?1,?2,1.0)",params![element_id,skill]).map_err(|e|e.to_string())?;
                }
                let transcript = lesson
                    .scenes
                    .iter()
                    .map(|s| format!("<h2>{}</h2><p>{}</p>", html(&s.title), html(&s.body)))
                    .collect::<Vec<_>>()
                    .join("\n");
                let transcript_id = entity_id(&[&element_id, "transcript"]);
                conn.execute("INSERT INTO course_elements (id,chapter_id,title,element_type,content_inline,position) VALUES (?1,?2,?3,'text',?4,?5)",params![transcript_id,chapter_id,format!("{} — transcript",lesson.title),transcript,(position*2+1) as i64]).map_err(|e|e.to_string())?;
            }
        }
        for room in resources
            .classrooms
            .iter()
            .filter(|r| selected.is_none_or(|s| s == format!("classroom:{}", r.id)))
        {
            let Some(owner_did) = owner_did.as_deref() else {
                log::debug!("example classrooms wait for the profile's DID");
                break;
            };
            let id = entity_id(&["example-classroom-v1", &author, &room.id]);
            let invite = format!("{:08X}", rand::random::<u32>());
            let inserted = conn.execute("INSERT OR IGNORE INTO classrooms (id,name,description,owner_did,invite_code) VALUES (?1,?2,?3,?4,?5)",params![id,format!("{} (Example)",room.name),room.description,owner_did,invite]).map_err(|e|e.to_string())?;
            if inserted == 0 {
                continue;
            }
            conn.execute("INSERT INTO classroom_members (classroom_id,did,role,display_name) VALUES (?1,?2,'owner',?3)",params![id,owner_did,owner_name.display_name]).map_err(|e|e.to_string())?;
            crate::classroom::keys::create_first(conn, &id)?;
            for (position, name) in room.channels.iter().enumerate() {
                let channel_id = entity_id(&[&id, name]);
                conn.execute("INSERT INTO classroom_channels (id,classroom_id,name,channel_type,position) VALUES (?1,?2,?3,'text',?4)",params![channel_id,id,name,position as i64]).map_err(|e|e.to_string())?;
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn list_demo_opinions(state: State<'_, AppState>) -> Result<Vec<OpinionExample>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "opinions.list-examples",
            |db| list_examples(db.conn()),
        )
        .await
}

fn list_examples(conn: &rusqlite::Connection) -> Result<Vec<OpinionExample>, String> {
    let mut stmt = conn.prepare("SELECT id,subject_field_id,title,summary,video_cid,duration_seconds,thumbnail_cid FROM demo_opinion_examples ORDER BY subject_field_id,id").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(OpinionExample {
                id: r.get(0)?,
                subject_field_id: r.get(1)?,
                title: r.get(2)?,
                summary: r.get(3)?,
                video_cid: r.get(4)?,
                duration_seconds: r.get(5)?,
                thumbnail_cid: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_licence_clips_are_credited_silent_files_in_the_format_they_claim() {
        let manifest: serde_json::Value = serde_json::from_str(OPEN_VIDEOS).unwrap();
        let clips = manifest["videos"].as_array().unwrap();
        let mut total = 0;
        let mut shapes = std::collections::BTreeSet::new();
        let mut formats = std::collections::BTreeSet::new();
        for clip in clips {
            let id = clip["id"].as_str().unwrap();
            let bytes = media_bytes(id).unwrap();
            total += bytes.len();
            match clip["format"].as_str().unwrap() {
                "mp4" => assert_eq!(&bytes[4..8], b"ftyp", "{id}"),
                "webm" => assert_eq!(&bytes[..4], [0x1A, 0x45, 0xDF, 0xA3], "{id}"),
                other => panic!("{id}: unexpected format {other}"),
            }
            formats.insert(clip["format"].as_str().unwrap());
            shapes.insert((clip["width"].as_u64(), clip["height"].as_u64()));
            // An MP4 sound track is a handler of type `soun`.
            assert!(!bytes.windows(4).any(|w| w == b"soun"), "{id} has sound");
            assert!(clip["duration_seconds"].as_i64().unwrap() > 0, "{id}");

            let (video, source) = open_video(id).unwrap().unwrap();
            assert!(!video.watch_for.is_empty() && !video.transcript.is_empty());
            assert!(source
                .page
                .starts_with("https://commons.wikimedia.org/wiki/File:"));
            assert!(
                source.license == "CC0"
                    || source.license == "Public domain"
                    || (source.license.starts_with("CC BY ") && source.license_url.is_some()),
                "{id}: {}",
                source.license
            );
            let notes = video_notes(id).unwrap().unwrap();
            for credit in [
                &source.author,
                &source.license,
                &source.page,
                &video.changes,
            ] {
                assert!(notes.contains(&html(credit)), "{id} notes omit {credit}");
            }
            // Nothing in a lesson may load from another site.
            for remote in ["src=", "href=", "<iframe", "<img"] {
                assert!(!notes.contains(remote), "{id}: {remote}");
            }
        }
        assert_eq!(formats.len(), 2);
        assert!(shapes.len() >= 8, "clips come in varied sizes");
        assert!(
            total < 22_000_000,
            "clips add {total} bytes to every install"
        );
        assert!(video_notes("eng_v_1_1").unwrap().is_none());
    }
    #[tokio::test]
    async fn loading_example_courses_stores_and_pins_every_video_they_play() {
        use crate::commands::demo_courses::{course_media, import_selected};
        let directory = tempfile::tempdir().unwrap();
        let node = crate::content_store::node::ContentNode::new(directory.path());
        node.start_on_loopback_for_test().await.unwrap();
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_foundation(db.conn()).unwrap();
        db.conn().execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,'loader','key')", []).unwrap();
        for plugin_only in [false, true] {
            let ids = course_media(plugin_only, None).unwrap();
            // A locked or switched profile receives nothing.
            assert_eq!(
                store_media(&node, &ids, || false).await.is_err(),
                !ids.is_empty()
            );
            store_media(&node, &ids, || true).await.unwrap();
            pin_media(db.conn(), &ids).unwrap();
            import_selected(db.conn(), plugin_only, None).unwrap();
        }
        let mut stmt = db
            .conn()
            .prepare("SELECT e.content_cid, EXISTS(SELECT 1 FROM pins p WHERE p.cid=e.content_cid) FROM course_elements e WHERE e.element_type='video'")
            .unwrap();
        let videos: Vec<(String, bool)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!videos.is_empty());
        for (cid, pinned) in videos {
            assert!(pinned, "{cid} is not pinned");
            let bytes = crate::content_store::content::get_bytes(&node, &cid)
                .await
                .unwrap();
            assert_eq!(blake3::hash(&bytes).to_hex().to_string(), cid);
        }
        let _ = node.shutdown().await;
    }
    #[test]
    fn resources_are_local_owned_idempotent_and_have_real_bundled_media() {
        for author in ["first-profile", "second-profile"] {
            let db = crate::db::Database::open_in_memory().unwrap();
            db.run_migrations().unwrap();
            crate::db::bundled::install_bundled_data(db.conn()).unwrap();
            db.conn().execute("INSERT INTO local_identity (id,stake_address,payment_address) VALUES (1,?1,'key')",[author]).unwrap();
            crate::settings::SettingsStore::set(
                db.conn(),
                crate::settings::registry::keys::IDENTITY_LOCAL_DID,
                author.to_string(),
            )
            .unwrap();
            install_rows(db.conn()).unwrap();
            let count = |table: &str| {
                db.conn()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap()
            };
            assert!(list_examples(db.conn()).unwrap().is_empty());
            assert_eq!(count("classrooms"), 3);
            assert_eq!(count("classroom_members"), 3);
            assert_eq!(count("classroom_channels"), 7);
            assert_eq!(count("courses"), 2);
            assert_eq!(count("course_elements"), 16);
            assert_eq!(count("pins"), 22 + lesson_videos().unwrap().len() as i64);
            for table in [
                "opinions",
                "credentials",
                "enrollments",
                "tutoring_sessions",
                "classroom_messages",
                "pinboard_observations",
            ] {
                assert_eq!(count(table), 0, "unexpected rows in {table}");
            }
            let owner: String = db
                .conn()
                .query_row("SELECT owner_did FROM classrooms LIMIT 1", [], |r| r.get(0))
                .unwrap();
            assert_eq!(owner, author);
            db.conn()
                .execute("UPDATE courses SET title='My edited title'", [])
                .unwrap();
            db.conn()
                .execute("UPDATE classrooms SET name='My edited room'", [])
                .unwrap();
            db.conn()
                .execute("UPDATE courses SET thumbnail_svg=NULL", [])
                .unwrap();
            install_rows(db.conn()).unwrap();
            let thumbnails: i64 = db
                .conn()
                .query_row(
                    "SELECT count(*) FROM courses WHERE thumbnail_svg LIKE '<svg%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(thumbnails, 2);
            db.conn()
                .execute("UPDATE courses SET thumbnail_svg='custom artwork'", [])
                .unwrap();
            install_rows(db.conn()).unwrap();
            let custom: i64 = db
                .conn()
                .query_row(
                    "SELECT count(*) FROM courses WHERE thumbnail_svg='custom artwork'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(custom, 2);
            assert_eq!(count("courses"), 2);
            assert_eq!(count("classrooms"), 3);
            let edits: i64 = db
                .conn()
                .query_row(
                    "SELECT count(*) FROM courses WHERE title='My edited title'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(edits, 2);
            // Upgrading a previously seeded profile removes retired rows and
            // preserves independently added data and all existing media pins.
            for id in ["op_cs_01", "custom-example"] {
                db.conn().execute("INSERT INTO demo_opinion_examples (id,subject_field_id,title,summary,video_cid,duration_seconds) VALUES (?1,'sf_cs','Saved example','Summary','saved-video',30)", [id]).unwrap();
            }
            install_rows(db.conn()).unwrap();
            let remaining = list_examples(db.conn()).unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].id, "custom-example");
            assert_eq!(count("pins"), 22 + lesson_videos().unwrap().len() as i64);
        }
    }
}
