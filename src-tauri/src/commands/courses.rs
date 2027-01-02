use super::authorship::{require_author, CourseRow};
use crate::profile::scope::ProfileState as State;
use rusqlite::{params, OptionalExtension};

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course::{Course, CreateCourseRequest, UpdateCourseRequest};
use crate::AppState;

use crate::content_store::course as content_course;
use crate::content_store::node::ContentNode;
use crate::crypto::did::Did;
use crate::crypto::wallet;
use crate::domain::catalog::CatalogAnnouncement;
use crate::domain::course_credit::{sources_from_json, Licence};
use crate::domain::course_document::PACKAGE_ELEMENT_TYPE;
use crate::domain::course_document::{
    CourseCompletionPolicy, CourseDocumentPayload, DocumentChapter, DocumentElement,
    PublishCourseResult,
};
use crate::domain::irl_review_config::{IrlReviewConfig, IRL_REVIEW_PLUGIN_ID};
use crate::p2p::catalog;
use crate::p2p::types::SignedGossipMessage;
use crate::packages::{self, ExecutorDb, PackageDb, PackageDirs};
use crate::plugins::identity::PluginRef;
use ed25519_dalek::SigningKey;

/// List all courses in the local database.
#[tauri::command]
pub async fn list_courses(
    state: State<'_, AppState>,
    status: Option<String>,
) -> Result<Vec<Course>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "courses.list",
            move |db| list_courses_db(db, status),
        )
        .await
}

fn list_courses_db(
    db: &crate::db::Database,
    status: Option<String>,
) -> Result<Vec<Course>, String> {
    let sql =
        format!("{COURSE_SELECT} WHERE ?1 IS NULL OR c.status = ?1 ORDER BY c.updated_at DESC");
    let mut stmt = db.conn().prepare(&sql).map_err(|e| e.to_string())?;
    let courses = stmt
        .query_map(params![status], map_course_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let stopped = crate::council::effects::stopped_courses(db.conn()).map_err(|e| e.to_string())?;
    Ok(courses
        .into_iter()
        .filter(|course| !stopped.contains(&course.id))
        .collect())
}

/// The columns [`map_course_row`] reads. The owner DID falls back to this
/// profile's own DID for a course it authored and has not yet published.
pub(crate) const COURSE_SELECT: &str = "SELECT c.id, c.title, c.description, c.author_address, \
     c.author_name, c.content_cid, c.thumbnail_cid, c.thumbnail_svg, c.tags, c.skill_ids, c.version, \
     c.status, c.published_at, c.on_chain_tx, c.created_at, c.updated_at, c.kind, c.provenance, \
     COALESCE(c.creator_did, CASE WHEN c.author_address = li.stake_address \
         THEN NULLIF((SELECT value FROM app_settings WHERE key = 'identity.local_did'), '') END), \
     c.author_username, c.co_instructors_json, c.licence \
     FROM courses c LEFT JOIN local_identity li ON li.id = 1";

pub(crate) fn map_course_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Course> {
    let json_list = |index: usize| -> rusqlite::Result<Option<Vec<String>>> {
        Ok(row
            .get::<_, Option<String>>(index)?
            .and_then(|json| serde_json::from_str(&json).ok()))
    };
    Ok(Course {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        author_address: row.get(3)?,
        author_name: row.get(4)?,
        content_cid: row.get(5)?,
        thumbnail_cid: row.get(6)?,
        thumbnail_svg: row.get(7)?,
        tags: json_list(8)?,
        skill_ids: json_list(9)?,
        version: row.get(10)?,
        status: row.get(11)?,
        published_at: row.get(12)?,
        on_chain_tx: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
        kind: row
            .get::<_, Option<String>>(16)?
            .unwrap_or_else(|| "course".into()),
        provenance: row.get(17)?,
        creator_did: row.get(18)?,
        author_username: row.get(19)?,
        co_instructors: row
            .get::<_, Option<String>>(20)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        licence: row
            .get::<_, Option<String>>(21)?
            .and_then(|value| Licence::parse(&value)),
    })
}

/// Get a single course by ID.
#[tauri::command]
pub async fn get_course(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Option<Course>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "courses.get",
            move |db| get_course_db(db, &course_id),
        )
        .await
}

fn get_course_db(db: &crate::db::Database, course_id: &str) -> Result<Option<Course>, String> {
    db.conn()
        .query_row(
            &format!("{COURSE_SELECT} WHERE c.id = ?1"),
            params![course_id],
            map_course_row,
        )
        .optional()
        .map_err(|e| e.to_string())
}

/// Create a new course (authored by the local user).
#[tauri::command]
pub async fn create_course(
    state: State<'_, AppState>,
    req: CreateCourseRequest,
) -> Result<Course, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.create",
            move |db| create_course_db(db, req),
        )
        .await
}

pub(super) fn create_course_db(
    db: &crate::db::Database,
    req: CreateCourseRequest,
) -> Result<Course, String> {
    // Get the local user's stake address
    let author_address: String = db
        .conn()
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("no identity found — generate a wallet first: {}", e))?;

    // Generate deterministic ID
    let id = entity_id(&[
        &author_address,
        &req.title,
        &chrono::Utc::now().to_rfc3339(),
    ]);

    let tags_json = req.tags.as_ref().map(|t| serde_json::to_string(t).unwrap());
    let skill_ids_json = req
        .skill_ids
        .as_ref()
        .map(|s| serde_json::to_string(s).unwrap());

    let kind = match req.kind.as_deref() {
        None | Some("course") => "course",
        Some("tutorial") => "tutorial",
        Some(other) => return Err(format!("unknown course kind '{other}'")),
    };
    let thumbnail_svg = match req.thumbnail_svg.as_deref() {
        None | Some("") => None,
        Some(svg) => Some(validate_cover_svg(svg)?),
    };

    let author = crate::domain::people::own_snapshot(db.conn());
    db.conn()
        .execute(
            "INSERT INTO courses (id, title, description, author_address, tags, skill_ids, kind, thumbnail_svg, author_name, author_username, licence) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                req.title,
                req.description,
                author_address,
                tags_json,
                skill_ids_json,
                kind,
                thumbnail_svg,
                author.display_name,
                author.username,
                DEFAULT_LICENCE.as_str(),
            ],
        )
        .map_err(|e| e.to_string())?;

    // Return the created course
    get_course_by_id(db.conn(), &id)
}

/// The licence a new draft starts with; the author confirms or changes it
/// where they publish.
const DEFAULT_LICENCE: Licence = Licence::CcBy;

/// Largest drawn cover accepted; generated covers are under 8 KiB.
const MAX_COVER_SVG_BYTES: usize = 64 * 1024;

/// Accepts a drawn cover: one `<svg>` element of shapes, with no script,
/// embedded document, event handler, style or external reference. The
/// renderer sanitises it again; this keeps such content out of storage.
fn validate_cover_svg(svg: &str) -> Result<String, String> {
    if svg.len() > MAX_COVER_SVG_BYTES {
        return Err("cover image is too large".into());
    }
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("<svg ")
        || !lower.ends_with("</svg>")
        || lower.matches("<svg").count() != 1
    {
        return Err("cover must be a single SVG image".into());
    }
    const REFUSED: [&str; 8] = [
        "<script",
        "<foreignobject",
        "<style",
        "<image",
        "<use",
        "href",
        "url(",
        "<!",
    ];
    let has_handler = lower
        .split(|c: char| c.is_ascii_whitespace())
        .any(|token| token.starts_with("on") && token.contains('='));
    if has_handler || REFUSED.iter().any(|needle| lower.contains(needle)) {
        return Err("cover may only contain shapes".into());
    }
    Ok(trimmed.to_owned())
}

/// Update an existing course.
#[tauri::command]
pub async fn update_course(
    state: State<'_, AppState>,
    course_id: String,
    req: UpdateCourseRequest,
) -> Result<Course, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.update",
            move |db| update_course_db(db, &course_id, req),
        )
        .await
}

fn update_course_db(
    db: &crate::db::Database,
    course_id: &str,
    req: UpdateCourseRequest,
) -> Result<Course, String> {
    require_author(db.conn(), CourseRow::Course(course_id))?;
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
    if let Some(ref tags) = req.tags {
        set_clauses.push("tags = ?");
        values.push(Box::new(serde_json::to_string(tags).unwrap()));
    }
    if let Some(ref skill_ids) = req.skill_ids {
        set_clauses.push("skill_ids = ?");
        values.push(Box::new(serde_json::to_string(skill_ids).unwrap()));
    }
    if let Some(ref status) = req.status {
        set_clauses.push("status = ?");
        values.push(Box::new(status.clone()));
        if status == "published" {
            set_clauses.push("published_at = datetime('now')");
        }
    }
    if let Some(licence) = req.licence {
        set_clauses.push("licence = ?");
        values.push(Box::new(licence.as_str()));
    }
    if let Some(ref svg) = req.thumbnail_svg {
        let has_image: bool = db
            .conn()
            .query_row(
                "SELECT COALESCE(TRIM(thumbnail_cid), '') <> '' FROM courses WHERE id = ?1",
                [course_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if has_image {
            return Err("this course has an image cover, which is shown instead".into());
        }
        set_clauses.push("thumbnail_svg = ?");
        values.push(Box::new(if svg.is_empty() {
            None
        } else {
            Some(validate_cover_svg(svg)?)
        }));
    }

    if set_clauses.is_empty() {
        return Err("no fields to update".into());
    }

    set_clauses.push("updated_at = datetime('now')");
    values.push(Box::new(course_id.to_owned()));

    let sql = format!("UPDATE courses SET {} WHERE id = ?", set_clauses.join(", "));

    let params: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();

    let rows = db
        .conn()
        .execute(&sql, params.as_slice())
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("course not found".into());
    }

    get_course_by_id(db.conn(), course_id)
}

/// Delete a course.
#[tauri::command]
pub async fn delete_course(state: State<'_, AppState>, course_id: String) -> Result<(), String> {
    let store = super::plugins::device_store(&state)?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.delete",
            move |db| {
                delete_course_db(db, &course_id)?;
                super::plugins::release_unused_plugins(db, &store);
                Ok(())
            },
        )
        .await
}

fn delete_course_db(db: &crate::db::Database, course_id: &str) -> Result<(), String> {
    require_author(db.conn(), CourseRow::Course(course_id))?;
    let rows = db
        .conn()
        .execute("DELETE FROM courses WHERE id = ?1", params![course_id])
        .map_err(|e| e.to_string())?;

    if rows == 0 {
        return Err("course not found".into());
    }

    Ok(())
}

/// Publish a course to the iroh blob store.
///
/// Reads the course, its chapters, and elements from SQLite, uploads any
/// inline text lessons, builds a CourseDocumentPayload, signs it with the
/// wallet key, stores it on iroh, and updates the course's `content_cid` with
/// the BLAKE3 hash.
///
/// Requires the vault to be unlocked (wallet key needed for signing), and
/// refuses a course the signer did not author.
#[tauri::command]
pub async fn publish_course(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<PublishCourseResult, String> {
    store_demo_videos(&state, &course_id).await?;
    prepare_course_document(state, course_id, true).await
}

/// Download the demo videos the course plays that this device does not hold,
/// so a published course never names a video its author cannot serve.
async fn store_demo_videos(state: &State<'_, AppState>, course_id: &str) -> Result<(), String> {
    let id = course_id.to_string();
    let videos: Vec<String> = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.publish.videos",
            move |db| {
                db.conn()
                    .prepare(
                        "SELECT DISTINCT e.content_cid FROM course_elements e \
                         JOIN course_chapters c ON c.id = e.chapter_id \
                         WHERE c.course_id = ?1 AND e.element_type = 'video' \
                           AND e.content_cid IS NOT NULL",
                    )
                    .and_then(|mut stmt| {
                        stmt.query_map([id], |row| row.get(0))?
                            .collect::<Result<_, _>>()
                    })
                    .map_err(|e| e.to_string())
            },
        )
        .await?;
    for hash in videos {
        super::content::ensure_demo_video(state, &hash, &|_, _| {}).await?;
    }
    Ok(())
}

/// Sign and store an owned draft for local enrollment without a catalog entry
/// or P2P announcement. Enrollment still requires the verified document binding.
#[tauri::command]
pub async fn prepare_local_course(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<PublishCourseResult, String> {
    prepare_course_document(state, course_id, false).await
}

async fn prepare_course_document(
    state: State<'_, AppState>,
    course_id: String,
    publish: bool,
) -> Result<PublishCourseResult, String> {
    // Publication spans several awaits. Database phases are fenced by profile
    // leases; the studio epoch additionally catches a profile switch between
    // them, so a commit can never land in a different profile than the read.
    let studio_epoch = state.studio.epoch.load(std::sync::atomic::Ordering::SeqCst);
    let profile_unchanged =
        || state.studio.epoch.load(std::sync::atomic::Ordering::SeqCst) == studio_epoch;

    // Get the wallet signing key from the vault
    let keystore = state.keystore.lock().await;
    let ks = keystore.as_ref().ok_or("vault is locked — unlock first")?;
    let mnemonic = ks.retrieve_mnemonic().map_err(|e| e.to_string())?;
    drop(keystore);
    let w = wallet::wallet_from_mnemonic(&mnemonic).map_err(|e| e.to_string())?;

    let dirs = PackageDirs::for_profile(&state.active_paths()?);
    dirs.ensure().map_err(|e| e.to_string())?;
    let db = ExecutorDb {
        executor: &state.db_executor,
        lease: state.profile_lease(),
        workload: DatabaseWorkload::Instructor,
    };
    let prepared = prepare_course_document_core(
        &db,
        &state.content_node,
        &dirs,
        CourseSigner {
            key: &w.signing_key,
            did: &w.did,
            did_long: &w.did_long,
            stake_address: &w.stake_address,
        },
        &course_id,
        publish,
        &profile_unchanged,
    )
    .await?;

    // Local preparation intentionally leaves the draft out of the catalog.
    if let Some((announcement, signed_ann)) = prepared.announcement {
        if let Some(endpoint) = state.content_node.endpoint().await {
            for hash in prepared
                .public_lesson_hashes
                .iter()
                .chain(std::iter::once(&prepared.result.content_hash))
            {
                if let Ok(parsed) = crate::content_store::content::parse_hash(hash) {
                    if let Err(error) = state.discovery.announce_have(parsed, &endpoint).await {
                        log::warn!("Could not announce course content {hash}: {error}");
                    }
                }
            }
        }
        let mut shared = prepared.public_lesson_hashes.clone();
        shared.push(prepared.result.content_hash.clone());
        if let Err(e) = crate::council::courses::leave(
            &state.app_data_dir,
            &state.content_node,
            &announcement.course_id,
            &signed_ann,
            shared,
        )
        .await
        {
            log::warn!("Could not pass the course on to this device's other profiles: {e}");
        }
        let p2p_node = state.p2p_node.lock().await;
        if let Some(ref node) = *p2p_node {
            if let Err(e) = node.publish_signed(&signed_ann).await {
                log::warn!("Failed to broadcast catalog announcement via P2P: {e}");
            } else {
                log::info!(
                    "Broadcast catalog announcement for '{}' (v{})",
                    announcement.title,
                    prepared.version
                );
            }
        }
    }

    if publish {
        crate::overlap::job::start(&state).await;
    }
    Ok(prepared.result)
}

/// The author's key and stake address, from the unlocked wallet.
pub(crate) struct CourseSigner<'a> {
    pub key: &'a SigningKey,
    pub did: &'a Did,
    pub did_long: &'a Did,
    pub stake_address: &'a str,
}

/// A signed, stored course document, and for a published course the catalog
/// announcement still to broadcast.
pub(crate) struct PreparedCourse {
    pub result: PublishCourseResult,
    pub announcement: Option<(CatalogAnnouncement, SignedGossipMessage)>,
    public_lesson_hashes: Vec<String>,
    pub version: i64,
}

/// Reads an owned course, signs its document and stores it in the content
/// store; when `publish`, also moves every package element's archive into
/// the served store (pinned, never evicted) and records and signs the
/// catalog entry. Local preparation (`publish == false`) records only the
/// document binding a local enrolment needs: no catalog entry, and a
/// package's archive stays a draft file the node cannot serve.
///
/// `profile_unchanged` is checked between phases; publication stops if the
/// active profile changed while it ran.
pub(crate) async fn prepare_course_document_core(
    db: &impl PackageDb,
    node: &ContentNode,
    dirs: &PackageDirs,
    signer: CourseSigner<'_>,
    course_id: &str,
    publish: bool,
    profile_unchanged: &(dyn Fn() -> bool + Sync),
) -> Result<PreparedCourse, String> {
    let author_did = signer.did.clone();
    let author_did_document = signer.did_long.as_str().to_string();
    let signer_address = signer.stake_address.to_string();

    // Read course data off the async runtime before iroh calls.
    let read_course_id = course_id.to_string();
    let (mut payload, inline_lessons, lesson_plugin_ids) = db
        .run("courses.publish.read", move |db| {
            let course = get_course_by_id(db.conn(), &read_course_id)?;
            if course.author_address != signer_address {
                return Err("course not found or not authored by you".into());
            }
            if !publish && course.status != "draft" {
                return Err("only an owned draft can be prepared locally".into());
            }
            if publish {
                ensure_drafts_reviewed(db.conn(), &read_course_id)?;
                if course.licence.is_none() {
                    return Err("licence_required: choose a licence before publishing".into());
                }
            }
            let draft_policy_json: Option<String> = db
                .conn()
                .query_row(
                    "SELECT draft_completion_policy_json FROM courses WHERE id = ?1",
                    params![read_course_id],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;
            let completion_policy = draft_policy_json
                .as_deref()
                .map(serde_json::from_str::<CourseCompletionPolicy>)
                .transpose()
                .map_err(|error| format!("invalid draft completion policy: {error}"))?;
            if let Some(policy) = &completion_policy {
                policy
                    .validate()
                    .map_err(|error| format!("invalid draft completion policy: {error}"))?;
            }

            // Read chapters with their elements
            let chapter_rows: Vec<(String, String, Option<String>, i64)> = {
                let mut stmt = db
                    .conn()
                    .prepare(
                        "SELECT id, title, description, position \
                     FROM course_chapters WHERE course_id = ?1 ORDER BY position ASC",
                    )
                    .map_err(|e| e.to_string())?;

                let rows = stmt
                    .query_map(params![read_course_id], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })
                    .map_err(|e| e.to_string())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                rows
            };

            // Materialize reviewed practice questions, lesson text and visual-editor bodies.
            let mut inline_lessons = Vec::new();
            let mut lesson_plugin_ids = std::collections::HashMap::new();
            let approved = alexandria_studio::drafts::reviewed_practice_items(db.conn(), &read_course_id)
                .map_err(|error| error.to_string())?;
            let mut chapters = Vec::new();
            for (ch_id, ch_title, ch_desc, ch_pos) in &chapter_rows {
                let elements: Vec<DocumentElement> = {
                    let mut el_stmt = db
                        .conn()
                        .prepare(
                            "SELECT e.id, e.title, e.element_type, e.content_cid, e.position, e.duration_seconds, e.content_inline, \
                                    e.plugin_id, e.plugin_min_version, e.plugin_config_cid, e.sources_json, e.practice, e.captions_json \
                                 FROM course_elements e WHERE e.chapter_id = ?1 ORDER BY e.position ASC",
                        )
                        .map_err(|e| e.to_string())?;

                    let els = el_stmt
                        .query_map(params![ch_id], |row| {
                            let el_id: String = row.get(0)?;
                            let element_type: String = row.get(2)?;
                            let plugin_id: Option<String> = row.get(7)?;
                            // Every plugin lesson names its plugin, so a
                            // learner's device knows what to install.
                            let plugin = match (&plugin_id, element_type.as_str()) {
                                (Some(id), "plugin") => {
                                    let min: Option<String> = row.get(8)?;
                                    Some(PluginRef::new(id, min.unwrap_or_default()))
                                }
                                _ => None,
                            };
                            let plugin_config_cid: Option<String> = row
                                .get::<_, Option<String>>(9)?
                                .filter(|_| element_type == "plugin" && plugin_id.as_deref() == Some(IRL_REVIEW_PLUGIN_ID));
                            let practice_lesson: bool = row.get(11)?;
                            if let Some(body) = row.get::<_, Option<String>>(6)? {
                                let practice = match (element_type.as_str(), approved.get(&el_id)) {
                                    ("quiz", Some(items)) => alexandria_studio::drafts::practice_release(&body, items)
                                        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, e.into()))?,
                                    _ => None,
                                };
                                let public_body = match &plugin {
                                    Some(_) if practice_lesson => true,
                                    Some(plugin_ref) => has_visual_editor(db, plugin_ref)
                                        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, e.into()))?,
                                    None => element_type == "text" || practice.is_some(),
                                };
                                if public_body {
                                    lesson_plugin_ids.insert(el_id.clone(), plugin_id);
                                    inline_lessons.push(content_course::InlineLesson { id: el_id.clone(), body, plugin: plugin.clone(), practice });
                                }
                            }
                            Ok(DocumentElement {
                                id: el_id,
                                title: row.get(1)?,
                                element_type,
                                content_hash: row.get(3)?,
                                position: row.get(4)?,
                                duration_seconds: row.get(5)?,
                                // video_chapters are joined in below after the
                                // element list is materialised, to keep the row
                                // closure free of outer borrows.
                                plugin,
                                plugin_config_cid,
                                video_chapters: Vec::new(),
                                sources: sources_from_json(row.get(10)?),
                                made_with: Vec::new(),
                                practice: practice_lesson,
                                captions: alexandria_studio::captions::from_json(row.get(12)?),
                            })
                        })
                        .map_err(|e| e.to_string())?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;

                    // Load chapter markers for any video elements in this
                    // chapter. Small N — a chapter rarely has more than a
                    // handful of videos, so a per-element query is fine.
                    let mut els = els;
                    for el in els.iter_mut() {
                        el.made_with = alexandria_studio::credit::of_lesson(db.conn(), &el.id)
                            .map_err(|error| error.to_string())?;
                        if el.element_type != "video" {
                            continue;
                        }
                        let mut vc_stmt = db
                            .conn()
                            .prepare(
                                "SELECT title, start_seconds, position \
                             FROM video_chapters WHERE element_id = ?1 \
                             ORDER BY position ASC",
                            )
                            .map_err(|e| e.to_string())?;
                        let vcs: Vec<_> = vc_stmt
                            .query_map(params![el.id], |row| {
                                Ok(crate::domain::course_document::VideoChapter {
                                    title: row.get(0)?,
                                    start_seconds: row.get(1)?,
                                    position: row.get(2)?,
                                })
                            })
                            .map_err(|e| e.to_string())?
                            .filter_map(|r| r.ok())
                            .collect();
                        el.video_chapters = vcs;
                    }
                    els
                };

                chapters.push(DocumentChapter {
                    id: ch_id.clone(),
                    position: *ch_pos,
                    title: ch_title.clone(),
                    description: ch_desc.clone(),
                    elements,
                });
            }

            let created_at = parse_datetime_to_unix(&course.created_at);
            let updated_at = chrono::Utc::now().timestamp();
            let tutor_policy = alexandria_studio::store::tutor_policy(db.conn(), &course.id)
                .map_err(|error| error.to_string())?;
            let teaching_roster =
                crate::course_staff::public_teaching_roster(db.conn(), &course.id, &author_did);

            Ok((
                CourseDocumentPayload {
                    version: crate::domain::course_document::COURSE_DOCUMENT_VERSION,
                    course_id: course.id.clone(),
                    author_address: course.author_address.clone(),
                    author_did: Some(author_did),
                    author_did_document: Some(author_did_document),
                    title: course.title.clone(),
                    description: course.description.clone(),
                    thumbnail_hash: course.thumbnail_cid.clone(),
                    tags: course.tags.clone().unwrap_or_default(),
                    skill_ids: course.skill_ids.clone().unwrap_or_default(),
                    chapters,
                    created_at,
                    updated_at,
                    kind: course.kind.clone(),
                    completion_policy,
                    tutor_policy,
                    teaching_roster,
                    licence: course.licence,
                    fingerprint_hash: None,
                },
                inline_lessons,
                lesson_plugin_ids,
            ))
        })
        .await?;

    // Every package element of a course being published must name its
    // archive before anything is stored.
    let package_hashes = if publish {
        package_hashes(&payload)?
    } else {
        Vec::new()
    };

    // The composer stores drafts with the author's device key. Only the
    // reviewed, typed terms can be shared with another profile.
    let mut config_pins = Vec::new();
    let mut published_terms = Vec::new();
    let mut irl_drafts = std::collections::BTreeMap::new();
    if publish {
        for element in payload
            .chapters
            .iter_mut()
            .flat_map(|chapter| &mut chapter.elements)
            .filter(|element| {
                element
                    .plugin
                    .as_ref()
                    .is_some_and(|p| p.plugin_id == IRL_REVIEW_PLUGIN_ID)
            })
        {
            let required = format!(
                "irl_preview_required: configure and preview \"{}\" before publishing",
                element.title
            );
            let draft = element
                .plugin_config_cid
                .as_ref()
                .ok_or_else(|| required.clone())?;
            let bytes = crate::content_store::content::get_bytes_bounded(node, draft, 2_000_000)
                .await
                .map_err(|error| format!("{required}: {error}"))?;
            let config: IrlReviewConfig =
                serde_json::from_slice(&bytes).map_err(|error| format!("{required}: {error}"))?;
            config.validate()?;
            let hash = config.config_hash()?;
            published_terms.push((element.id.clone(), hash.clone()));
            let id = element.id.clone();
            db.run("courses.publish.verify-irl-preview", move |db| {
                if crate::plugins::irl_review::is_preview_verified(db.conn(), &id, &hash)? {
                    Ok(())
                } else {
                    Err(required)
                }
            })
            .await?;
            if !profile_unchanged() {
                return Err("profile changed during publication".into());
            }
            let public = serde_json::to_vec(&config).map_err(|error| error.to_string())?;
            let added = crate::content_store::content::add_bytes_unencrypted(node, &public)
                .await
                .map_err(|error| error.to_string())?;
            irl_drafts.insert(element.id.clone(), draft.clone());
            element.plugin_config_cid = Some(added.hash.clone());
            config_pins.push(added);
        }
    }

    if !profile_unchanged() {
        return Err("profile changed during publication".into());
    }
    content_course::materialize_public_lessons(node, &mut payload, &inline_lessons)
        .await
        .map_err(|error| error.to_string())?;
    let public_lesson_ids: Vec<String> = inline_lessons
        .iter()
        .map(|lesson| lesson.id.clone())
        .collect();
    let uploads = if publish {
        publish_uploads(node, &mut payload).await?
    } else {
        PublishedFiles::default()
    };
    if publish {
        // A package travels like any other file of a published course: its
        // archive goes into the served store, pinned, before the course is
        // announced. Local preparation leaves it a draft nobody is served.
        for hash in &package_hashes {
            packages::publish(db, node, dirs, hash)
                .await
                .map_err(|error| format!("package {hash}: {error}"))?;
        }
    }
    let fingerprint = if publish {
        publish_fingerprint(node, &payload).await?
    } else {
        None
    };
    payload.fingerprint_hash = fingerprint.as_ref().map(|added| added.hash.clone());
    if !profile_unchanged() {
        return Err("profile changed during publication".into());
    }

    // Sign the document
    let signed =
        content_course::sign_course_document(&payload, signer.key).map_err(|e| e.to_string())?;

    // Publish to iroh
    let result = content_course::publish_course_document(node, &signed)
        .await
        .map_err(|e| e.to_string())?;

    if !profile_unchanged() {
        return Err("profile changed during publication".into());
    }

    // Update the course and build the catalog announcement off the runtime.
    let update_course_id = course_id.to_string();
    let content_hash = result.content_hash.clone();
    let content_size = result.size;
    let document_version = i64::from(signed.version);
    let release_proof = serde_json::to_string(&signed).map_err(|e| e.to_string())?;
    let completion_policy_json = signed
        .completion_policy
        .as_ref()
        .map(serde_json_canonicalizer::to_string)
        .transpose()
        .map_err(|error| error.to_string())?;
    let signing_key = signer.key.clone();
    let stake_address = signer.stake_address.to_string();
    let (announcement, version) = db
        .run("courses.publish.commit", move |db| {
            // The signed document carries the lesson text as it was read.
            // If an author edited a lesson while it uploaded, publishing
            // would record a document that no longer matches the draft.
            for lesson in &inline_lessons {
                let matches: bool = db
                    .conn()
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM course_elements e \
                             JOIN course_chapters ch ON ch.id = e.chapter_id \
                             WHERE e.id = ?1 AND ch.course_id = ?2 \
                             AND e.content_inline = ?3 AND e.element_type = ?4 AND e.plugin_id IS ?5)",
                        params![lesson.id, update_course_id, lesson.body, lesson.element_type(), lesson_plugin_ids.get(&lesson.id).cloned().flatten()],
                        |row| row.get(0),
                    )
                    .map_err(|error| error.to_string())?;
                if !matches {
                    return Err(
                        "lesson changed during publication; review and publish again".into(),
                    );
                }
            }

            if publish {
                ensure_drafts_reviewed(db.conn(), &update_course_id)?;
                // A concurrent edit or newly added activity must pass preview
                // before we bind this release to the draft.
                let mut statement = db.conn().prepare(
                    "SELECT e.id, e.plugin_config_cid FROM course_elements e JOIN course_chapters ch ON ch.id = e.chapter_id
                     WHERE ch.course_id = ?1 AND e.element_type = 'plugin' AND e.plugin_id = ?2",
                ).map_err(|error| error.to_string())?;
                let current = statement.query_map(params![update_course_id, IRL_REVIEW_PLUGIN_ID], |row|
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?.unwrap_or_default())))
                    .map_err(|error| error.to_string())?.collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()
                    .map_err(|error| error.to_string())?;
                if current != irl_drafts {
                    return Err("IRL Review activity changed during publication; review and publish again".into());
                }
            }
            record_course_document_binding(
                db.conn(),
                &update_course_id,
                &content_hash,
                document_version,
                completion_policy_json.as_deref(),
                publish,
            )?;
            if publish {
                record_published_names(db.conn(), &update_course_id, &payload.teaching_roster)?;
            }

            if !published_terms.is_empty() {
                db.conn().execute("INSERT OR IGNORE INTO irl_release_proofs VALUES(?1,?2)", params![content_hash, release_proof]).map_err(|e| e.to_string())?;
            }
            for (element, hash) in &published_terms {
                db.conn().execute("INSERT OR IGNORE INTO irl_published_terms(course,release,element,version,config_hash) VALUES (?1,?2,?3,?4,?5)",rusqlite::params![update_course_id,content_hash,element,document_version,hash]).map_err(|e|e.to_string())?;
            }

            // Track as a non-evictable pin (authored content)
            crate::content_store::storage::upsert_pin(
                db.conn(),
                &content_hash,
                "course",
                content_size,
                false, // auto_unpin = false: authored content is never evicted
            )?;
            db.conn()
                .execute(
                    "UPDATE courses SET fingerprint_cid = ?2 WHERE id = ?1",
                    params![update_course_id, payload.fingerprint_hash],
                )
                .map_err(|e| e.to_string())?;
            for PublishedName { column, element_id, draft, public } in &uploads.names {
                // The draft names the published file from now on, so the
                // device-encrypted copy is not kept twice.
                db.conn()
                    .execute(
                        &format!("UPDATE course_elements SET {column} = ?1 WHERE id = ?2 AND {column} = ?3"),
                        params![public, element_id, draft],
                    )
                    .map_err(|e| e.to_string())?;
            }
            for config in config_pins.iter().chain(&fingerprint).chain(&uploads.files) {
                crate::content_store::storage::upsert_pin(
                    db.conn(),
                    &config.hash,
                    "course",
                    config.size,
                    false,
                )?;
            }

            // Read back the updated course to get the new version number
            let updated_course = get_course_by_id(db.conn(), &update_course_id)?;
            let version = updated_course.version;

            if !publish {
                return Ok((None, version));
            }

            // Build a catalog announcement for P2P discovery
            let announcement = catalog::build_catalog_announcement(
                &payload.course_id,
                &payload.author_address,
                &payload.title,
                payload.description.as_deref(),
                &content_hash,
                payload.thumbnail_hash.as_deref(),
                &payload.tags,
                &payload.skill_ids,
                version,
                &payload.kind,
            );

            // Sign the announcement payload to get the signature for the catalog entry
            let ann_json = serde_json::to_vec(&announcement).map_err(|e| e.to_string())?;
            let signed_ann = crate::p2p::signing::sign_gossip_message(
                crate::p2p::types::topic_catalog(),
                ann_json,
                &signing_key,
                &stake_address,
            );
            let signature_hex = hex::encode(&signed_ann.signature);

            // Insert into local catalog table (author's own course, pinned=1)
            catalog::insert_own_catalog_entry(db, &announcement, &signature_hex)
                .map_err(|e| format!("catalog insert: {e}"))?;

            Ok((Some((announcement, signed_ann)), version))
        })
        .await?;

    let mut public_lesson_hashes: Vec<String> = signed
        .chapters
        .iter()
        .flat_map(|c| &c.elements)
        .filter(|e| public_lesson_ids.contains(&e.id) || is_upload(&e.element_type))
        .filter_map(|e| e.content_hash.clone())
        .collect();
    for config_cid in signed
        .chapters
        .iter()
        .flat_map(|c| &c.elements)
        .filter(|e| e.element_type == "plugin")
        .filter_map(|e| e.plugin_config_cid.as_ref())
    {
        if !config_cid.is_empty() && !public_lesson_hashes.iter().any(|h| h == config_cid) {
            public_lesson_hashes.push(config_cid.clone());
        }
    }
    let lessons = signed.chapters.iter().flat_map(|c| &c.elements);
    let captions = lessons.flat_map(|e| &e.captions);
    public_lesson_hashes.extend(captions.map(|track| track.cid.clone()));
    public_lesson_hashes.extend(signed.fingerprint_hash.clone());
    Ok(PreparedCourse {
        public_lesson_hashes,
        result,
        announcement,
        version,
    })
}

/// A lesson that is a file its author uploaded.
fn is_upload(element_type: &str) -> bool {
    matches!(element_type, "video" | "pdf" | "downloadable")
}

/// What publishing stored in the clear, and where the draft names it.
#[derive(Default)]
struct PublishedFiles {
    files: Vec<crate::content_store::content::AddResult>,
    names: Vec<PublishedName>,
}

struct PublishedName {
    column: &'static str,
    element_id: String,
    draft: Option<String>,
    public: Option<String>,
}

/// Stores the course's uploaded files and captions so that learners can open
/// them.
///
/// An upload is encrypted with a key that never leaves the author's device, so
/// a release that named it as stored would only open there. A file this device
/// does not hold keeps its name.
async fn publish_uploads(
    node: &ContentNode,
    payload: &mut CourseDocumentPayload,
) -> Result<PublishedFiles, String> {
    use alexandria_studio::captions;
    let mut published = PublishedFiles::default();
    for element in payload.chapters.iter_mut().flat_map(|c| &mut c.elements) {
        if let (true, Some(hash)) = (is_upload(&element.element_type), &mut element.content_hash) {
            let draft = hash.clone();
            publish_file(node, hash, &mut published.files)
                .await
                .map_err(|error| format!("\"{}\": {error}", element.title))?;
            published.names.push(PublishedName {
                column: "content_cid",
                element_id: element.id.clone(),
                draft: Some(draft),
                public: Some(hash.clone()),
            });
        }
        if element.captions.is_empty() {
            continue;
        }
        let draft = captions::to_json(&element.captions).map_err(|e| e.to_string())?;
        for track in &mut element.captions {
            publish_file(node, &mut track.cid, &mut published.files)
                .await
                .map_err(|error| format!("\"{}\": {error}", element.title))?;
        }
        published.names.push(PublishedName {
            column: "captions_json",
            element_id: element.id.clone(),
            draft,
            public: captions::to_json(&element.captions).map_err(|e| e.to_string())?,
        });
    }
    Ok(published)
}

/// Stores the file `hash` names in the clear and names that copy instead.
async fn publish_file(
    node: &ContentNode,
    hash: &mut String,
    files: &mut Vec<crate::content_store::content::AddResult>,
) -> Result<(), crate::content_store::content::ContentError> {
    use crate::content_store::content::{publish_copy, ContentError};
    match publish_copy(node, hash).await {
        Ok(public) => {
            hash.clone_from(&public.hash);
            files.push(public);
            Ok(())
        }
        Err(ContentError::NotFound(_) | ContentError::InvalidHash(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Stores the fingerprint of the course's written lessons beside them.
async fn publish_fingerprint(
    node: &ContentNode,
    payload: &CourseDocumentPayload,
) -> Result<Option<crate::content_store::content::AddResult>, String> {
    let mut lessons = Vec::new();
    for element in payload.chapters.iter().flat_map(|c| &c.elements) {
        let (true, Some(hash)) = (element.element_type == "text", &element.content_hash) else {
            continue;
        };
        if let Some(text) = crate::overlap::job::stored_lesson(node, hash).await {
            lessons.push((element.id.clone(), text));
        }
    }
    let Some(fingerprint) = crate::overlap::job::fingerprint_of(lessons).await else {
        return Ok(None);
    };
    crate::content_store::content::add_bytes_unencrypted(node, &fingerprint.encode())
        .await
        .map(Some)
        .map_err(|error| error.to_string())
}

fn ensure_drafts_reviewed(conn: &rusqlite::Connection, course_id: &str) -> Result<(), String> {
    let pending = alexandria_studio::drafts::unreviewed(conn, course_id)
        .map_err(|error| error.to_string())?;
    if pending.is_empty() {
        return Ok(());
    }
    Err(format!(
        "unreviewed_drafts: keep, edit or discard the machine-made drafts in {} before publishing",
        pending.join(", ")
    ))
}

/// Whether a plugin lesson's configuration is public: only for a plugin with
/// a visual editor (`authoring`), judged by the version the lesson resolves
/// to (installed, else the one this app bundles). A graded plugin's lesson
/// configuration can hold what a learner must not see, so it stays private.
fn has_visual_editor(db: &crate::db::Database, plugin_ref: &PluginRef) -> Result<bool, String> {
    let manifest_json = match crate::plugins::registry::resolve(db, plugin_ref)? {
        Some(installed) => installed.manifest_json.into_bytes(),
        None => match crate::plugins::builtins::find_bundle_for(plugin_ref) {
            Some(bundle) => bundle.manifest_json.to_vec(),
            None => return Ok(false),
        },
    };
    Ok(crate::plugins::manifest::parse_and_validate(&manifest_json)
        .map(|m| m.authoring)
        .unwrap_or(false))
}

/// The archive hash of every package element in a course document, refused
/// when a package element has none.
fn package_hashes(payload: &CourseDocumentPayload) -> Result<Vec<String>, String> {
    let mut hashes = Vec::new();
    for element in payload
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.elements)
        .filter(|element| element.element_type == PACKAGE_ELEMENT_TYPE)
    {
        match element.content_hash.as_deref() {
            Some(hash) if !hash.is_empty() => {
                if !hashes.iter().any(|known| known == hash) {
                    hashes.push(hash.to_string());
                }
            }
            _ => {
                return Err(format!(
                    "the package element \"{}\" has no package attached",
                    element.title
                ))
            }
        }
    }
    Ok(hashes)
}

fn record_course_document_binding(
    conn: &rusqlite::Connection,
    course_id: &str,
    content_hash: &str,
    document_version: i64,
    completion_policy_json: Option<&str>,
    publish: bool,
) -> Result<(), String> {
    let updated = conn
        .execute(
            "UPDATE courses SET content_cid=?1, course_document_version=?2,
         completion_policy_json=?3, status=CASE WHEN ?5 THEN 'published' ELSE status END,
         version=version+1, published_at=CASE WHEN ?5 THEN datetime('now') ELSE published_at END,
         updated_at=datetime('now') WHERE id=?4 AND (?5 OR status='draft')",
            params![
                content_hash,
                document_version,
                completion_policy_json,
                course_id,
                publish
            ],
        )
        .map_err(|e| e.to_string())?;
    if updated != 1 {
        return Err("course changed; review before preparing it again".into());
    }
    Ok(())
}

/// Keep the author's own card in step with the roster it just signed.
fn record_published_names(
    conn: &rusqlite::Connection,
    course_id: &str,
    roster: &[crate::domain::people::TeachingRosterMember],
) -> Result<(), String> {
    if let Some(owner) = roster.first() {
        conn.execute(
            "UPDATE courses SET author_name = ?2, author_username = ?3 WHERE id = ?1",
            params![course_id, owner.display_name, owner.username],
        )
        .map_err(|e| e.to_string())?;
    }
    crate::course_staff::store_co_instructors(conn, course_id, roster).map_err(|e| e.to_string())
}

/// Update the local draft policy that will be covered by the next signed
/// course publication. Passing `None` clears it. Published documents and
/// existing enrollments remain immutable.
#[tauri::command]
pub async fn set_course_completion_policy(
    state: State<'_, AppState>,
    course_id: String,
    policy: Option<CourseCompletionPolicy>,
) -> Result<(), String> {
    let canonical = policy
        .as_ref()
        .map(|policy| {
            policy.validate().map_err(|error| error.to_string())?;
            serde_json_canonicalizer::to_string(policy).map_err(|error| error.to_string())
        })
        .transpose()?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.completion-policy.update",
            move |db| {
                set_course_completion_policy_impl(db.conn(), &course_id, canonical.as_deref())
            },
        )
        .await
}

/// Read the active author's unpublished policy for the next course version.
#[tauri::command]
pub async fn get_course_completion_policy(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Option<CourseCompletionPolicy>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "courses.completion-policy.read",
            move |db| get_course_completion_policy_impl(db.conn(), &course_id),
        )
        .await
}

fn get_course_completion_policy_impl(
    conn: &rusqlite::Connection,
    course_id: &str,
) -> Result<Option<CourseCompletionPolicy>, String> {
    let row = conn
        .query_row(
            "SELECT draft_completion_policy_json FROM courses \
             WHERE id = ?1 AND author_address = \
               (SELECT stake_address FROM local_identity WHERE id = 1)",
            [course_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or("course not found or active profile is not its author")?;
    row.map(|json| {
        serde_json::from_str(&json)
            .map_err(|error| format!("invalid draft completion policy: {error}"))
    })
    .transpose()
}

fn set_course_completion_policy_impl(
    conn: &rusqlite::Connection,
    course_id: &str,
    canonical_policy: Option<&str>,
) -> Result<(), String> {
    let rows = conn
        .execute(
            "UPDATE courses SET draft_completion_policy_json = ?1, \
             updated_at = datetime('now') \
             WHERE id = ?2 AND author_address = \
               (SELECT stake_address FROM local_identity WHERE id = 1)",
            params![canonical_policy, course_id],
        )
        .map_err(|error| error.to_string())?;
    if rows != 1 {
        return Err("course not found or active profile is not its author".into());
    }
    Ok(())
}

/// Parse a SQLite datetime string to a Unix timestamp.
/// Falls back to current time if parsing fails.
fn parse_datetime_to_unix(datetime_str: &str) -> i64 {
    chrono::NaiveDateTime::parse_from_str(datetime_str, "%Y-%m-%d %H:%M:%S")
        .map(|dt| dt.and_utc().timestamp())
        .unwrap_or_else(|_| chrono::Utc::now().timestamp())
}

/// Internal helper: fetch a course by ID from the connection.
fn get_course_by_id(conn: &rusqlite::Connection, id: &str) -> Result<Course, String> {
    conn.query_row(
        &format!("{COURSE_SELECT} WHERE c.id = ?1"),
        params![id],
        map_course_row,
    )
    .map_err(|e| e.to_string())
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

    fn setup_identity(db: &Database) {
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, 'stake_test1uauthor', 'addr_test1q123')",
                [],
            )
            .unwrap();
    }

    fn insert_course(db: &Database, id: &str, title: &str, status: &str) {
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address, status, licence) \
                 VALUES (?1, ?2, 'stake_test1uauthor', ?3, 'cc-by')",
                params![id, title, status],
            )
            .unwrap();
    }

    #[test]
    fn local_document_binding_keeps_draft_private_and_refuses_published_courses() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "local", "Local example", "draft");
        let cid = "a".repeat(64);
        record_course_document_binding(db.conn(), "local", &cid, 3, None, false).unwrap();
        let (status,stored,version,date): (String,String,i64,Option<String>) = db.conn().query_row("SELECT status,content_cid,course_document_version,published_at FROM courses WHERE id='local'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(
            (status.as_str(), stored.as_str(), version, date),
            ("draft", cid.as_str(), 3, None)
        );
        record_course_document_binding(db.conn(), "local", &cid, 3, None, true).unwrap();
        assert!(record_course_document_binding(
            db.conn(),
            "local",
            &"b".repeat(64),
            3,
            None,
            false
        )
        .is_err());
        assert_eq!(
            get_course_by_id(db.conn(), "local").unwrap().content_cid,
            Some(cid)
        );
    }

    #[test]
    fn get_course_by_id_returns_course() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "c1", "Test Course", "draft");

        let course = get_course_by_id(db.conn(), "c1").unwrap();
        assert_eq!(course.title, "Test Course");
        assert_eq!(course.status, "draft");
        assert_eq!(course.version, 1);
    }

    const COVER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="100%" height="100%" aria-hidden="true"><rect x="0" y="0" width="640" height="360" rx="0" fill="#393e83" opacity="1"/></svg>"##;

    fn cover_request(svg: &str) -> UpdateCourseRequest {
        UpdateCourseRequest {
            title: None,
            description: None,
            tags: None,
            skill_ids: None,
            status: None,
            thumbnail_svg: Some(svg.into()),
            licence: None,
        }
    }

    #[test]
    fn drawn_covers_are_created_replaced_and_removed() {
        let db = test_db();
        setup_identity(&db);
        let created = create_course_db(
            &db,
            CreateCourseRequest {
                title: "Covered".into(),
                description: None,
                tags: None,
                skill_ids: None,
                kind: Some("tutorial".into()),
                thumbnail_svg: Some(COVER.into()),
            },
        )
        .unwrap();
        assert_eq!(created.thumbnail_svg.as_deref(), Some(COVER));
        assert_eq!(created.kind, "tutorial");

        let other = COVER.replace("#393e83", "#195656");
        let updated = update_course_db(&db, &created.id, cover_request(&other)).unwrap();
        assert_eq!(updated.thumbnail_svg, Some(other));
        let cleared = update_course_db(&db, &created.id, cover_request("")).unwrap();
        assert_eq!(cleared.thumbnail_svg, None);
    }

    #[test]
    fn drawn_covers_refuse_active_content_and_never_replace_an_image_cover() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "c1", "Course", "draft");
        for bad in [
            "<div></div>",
            "<svg ><script>alert(1)</script></svg>",
            "<svg ><foreignObject></foreignObject></svg>",
            "<svg ><rect onclick=\"x()\"/></svg>",
            "<svg ><image href=\"https://x\"/></svg>",
            "<svg ><rect fill=\"url(#g)\"/></svg>",
            "<svg ></svg><svg ></svg>",
        ] {
            assert!(
                update_course_db(&db, "c1", cover_request(bad)).is_err(),
                "{bad}"
            );
        }
        let large = format!("<svg >{}</svg>", "<rect/>".repeat(10_000));
        assert!(update_course_db(&db, "c1", cover_request(&large)).is_err());
        assert_eq!(
            get_course_by_id(db.conn(), "c1").unwrap().thumbnail_svg,
            None
        );

        db.conn()
            .execute(
                "UPDATE courses SET thumbnail_cid = 'image-cid' WHERE id = 'c1'",
                [],
            )
            .unwrap();
        assert!(update_course_db(&db, "c1", cover_request(COVER)).is_err());
        assert_eq!(
            get_course_by_id(db.conn(), "c1").unwrap().thumbnail_svg,
            None
        );
    }

    #[test]
    fn get_course_by_id_not_found() {
        let db = test_db();
        let result = get_course_by_id(db.conn(), "nonexistent");
        assert!(result.is_err());
    }

    #[test]
    fn only_the_author_changes_or_deletes_a_course() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "foreign", "Theirs", "published");
        db.conn()
            .execute(
                "UPDATE courses SET author_address = 'stake_test1uother'",
                [],
            )
            .unwrap();

        for result in [
            update_course_db(&db, "foreign", cover_request(COVER)).map(|_| ()),
            delete_course_db(&db, "foreign"),
        ] {
            assert!(result.unwrap_err().contains("not its author"));
        }
        let kept = get_course_by_id(db.conn(), "foreign").unwrap();
        assert_eq!(kept.thumbnail_svg, None);
    }

    #[test]
    fn draft_completion_policy_is_author_scoped_and_clearable() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "owned", "Owned", "draft");
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) \
                 VALUES ('foreign', 'Foreign', 'stake_test1uother')",
                [],
            )
            .unwrap();

        set_course_completion_policy_impl(db.conn(), "owned", Some("{}"))
            .expect("owned draft policy");
        assert!(
            get_course_completion_policy_impl(db.conn(), "owned").is_err(),
            "invalid stored policy must fail closed"
        );
        let stored: Option<String> = db
            .conn()
            .query_row(
                "SELECT draft_completion_policy_json FROM courses WHERE id = 'owned'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored.as_deref(), Some("{}"));

        assert!(
            set_course_completion_policy_impl(db.conn(), "foreign", Some("{}"))
                .unwrap_err()
                .contains("not found or active profile is not its author")
        );
        set_course_completion_policy_impl(db.conn(), "owned", None).expect("clear policy");
        assert!(get_course_completion_policy_impl(db.conn(), "owned")
            .expect("read cleared policy")
            .is_none());
        let cleared: Option<String> = db
            .conn()
            .query_row(
                "SELECT draft_completion_policy_json FROM courses WHERE id = 'owned'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(cleared.is_none());
        assert!(get_course_completion_policy_impl(db.conn(), "foreign").is_err());
    }

    #[test]
    fn course_crud_lifecycle() {
        let db = test_db();
        setup_identity(&db);

        // Create
        let id = entity_id(&["stake_test1uauthor", "Test", "2025"]);
        let tags = serde_json::to_string(&vec!["rust", "programming"]).unwrap();
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, description, author_address, tags) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, "Test", "A test course", "stake_test1uauthor", tags],
            )
            .unwrap();

        let course = get_course_by_id(db.conn(), &id).unwrap();
        assert_eq!(course.title, "Test");
        assert_eq!(course.tags.unwrap(), vec!["rust", "programming"]);

        // Update
        db.conn()
            .execute(
                "UPDATE courses SET title = 'Updated', updated_at = datetime('now') WHERE id = ?1",
                params![id],
            )
            .unwrap();
        let updated = get_course_by_id(db.conn(), &id).unwrap();
        assert_eq!(updated.title, "Updated");

        // Delete
        let rows = db
            .conn()
            .execute("DELETE FROM courses WHERE id = ?1", params![id])
            .unwrap();
        assert_eq!(rows, 1);
        assert!(get_course_by_id(db.conn(), &id).is_err());
    }

    #[test]
    fn course_json_columns_null_handling() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "c1", "No Tags", "draft");

        let course = get_course_by_id(db.conn(), "c1").unwrap();
        assert!(course.tags.is_none());
        assert!(course.skill_ids.is_none());
        assert!(course.content_cid.is_none());
    }

    /// Publishing a course that holds a standards package, at the host seam:
    /// a migrated database, a running content node and the profile's package
    /// directories, driven through the function the publish command uses.
    mod packages_in_courses {
        use std::sync::Mutex;

        use ed25519_dalek::SigningKey;
        use tempfile::TempDir;

        use super::*;
        use crate::content_store::content;
        use crate::content_store::node::ContentNode;
        use crate::domain::package::{Package, PackageArchiveLocation};
        use crate::packages::tests::induction_package;
        use crate::packages::{self, PackageDirs};

        const AUTHOR: &str = "stake_test1uauthor";

        struct Author {
            db: Mutex<Database>,
            node: ContentNode,
            dirs: PackageDirs,
            key: SigningKey,
            root: TempDir,
        }

        impl Author {
            async fn new() -> Self {
                let root = TempDir::new().expect("temp dir");
                let dirs = PackageDirs {
                    archives: root.path().join("packages"),
                    cache: root.path().join("packagecache"),
                };
                dirs.ensure().expect("package dirs");
                let node = ContentNode::new(&root.path().join("iroh"));
                node.start_on_loopback_for_test().await.expect("start node");
                let db = test_db();
                setup_identity(&db);
                Self {
                    db: Mutex::new(db),
                    node,
                    dirs,
                    key: SigningKey::from_bytes(&[7u8; 32]),
                    root,
                }
            }

            async fn import(&self) -> Package {
                let source = self.root.path().join("induction.zip");
                std::fs::write(&source, induction_package()).expect("write package");
                packages::import(&self.db, &self.dirs, &source)
                    .await
                    .expect("import")
            }

            /// A draft course whose one chapter holds a package element.
            fn course_with(&self, package_hash: Option<&str>) {
                let db = self.db.lock().unwrap();
                insert_course(&db, "course-induction", "Induction", "draft");
                db.conn()
                    .execute(
                        "INSERT INTO course_chapters (id, course_id, title, position) \
                         VALUES ('chapter-1', 'course-induction', 'Start', 0)",
                        [],
                    )
                    .unwrap();
                db.conn()
                    .execute(
                        "INSERT INTO course_elements \
                         (id, chapter_id, title, element_type, content_cid, position) \
                         VALUES ('element-package', 'chapter-1', 'Warehouse induction', 'package', ?1, 0)",
                        params![package_hash],
                    )
                    .unwrap();
            }

            async fn prepare(&self, publish: bool) -> Result<PreparedCourse, String> {
                let hybrid = crate::crypto::did::test_hybrid(&self.key);
                prepare_course_document_core(
                    &self.db,
                    &self.node,
                    &self.dirs,
                    CourseSigner {
                        key: &self.key,
                        did: hybrid.short_did(),
                        did_long: hybrid.long_did(),
                        stake_address: AUTHOR,
                    },
                    "course-induction",
                    publish,
                    &|| true,
                )
                .await
            }

            fn pin(&self, hash: &str) -> Option<(String, i64)> {
                self.db
                    .lock()
                    .unwrap()
                    .conn()
                    .query_row(
                        "SELECT pin_type, auto_unpin FROM pins WHERE cid = ?1",
                        [hash],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .unwrap()
            }
        }

        /// An upload is stored under the author's own key. What a release
        /// names must open on a device that does not have it.
        #[tokio::test]
        async fn an_uploaded_video_is_published_as_a_file_learners_can_open() {
            use crate::content_store::content::{add_bytes, get_bytes};
            let author = Author::new().await;
            author.node.set_content_key([7; 32]).await;
            let film = b"not really a film";
            let upload = add_bytes(&author.node, film).await.unwrap().hash;
            let answers = add_bytes(&author.node, b"the answers").await.unwrap().hash;
            let spoken = b"WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nHello\n";
            let words = add_bytes(&author.node, spoken).await.unwrap().hash;
            author.course_with(None);
            {
                let db = author.db.lock().unwrap();
                db.conn()
                    .execute("UPDATE courses SET licence = 'cc-by'", [])
                    .unwrap();
                db.conn()
                    .execute(
                        "UPDATE course_elements SET element_type = 'video', content_cid = ?1,
                            captions_json = json_array(json_object('lang', 'hi', 'cid', ?2))",
                        [&upload, &words],
                    )
                    .unwrap();
                db.conn()
                    .execute(
                        "INSERT INTO course_elements (id, chapter_id, title, element_type, content_cid, position) \
                         VALUES ('quiz', 'chapter-1', 'Quiz', 'quiz', ?1, 1)",
                        [&answers],
                    )
                    .unwrap();
            }
            let named = |release: &PreparedCourse| {
                let hash = release.result.content_hash.clone();
                let node = &author.node;
                async move {
                    let document = content_course::resolve_course_document(node, &hash)
                        .await
                        .unwrap();
                    let lessons = document.chapters[0].elements.iter();
                    lessons
                        .map(|lesson| lesson.content_hash.clone().unwrap())
                        .collect::<Vec<_>>()
                }
            };
            let local = author.prepare(false).await.unwrap();
            assert_eq!(named(&local).await, [upload.clone(), answers.clone()]);

            let release = author.prepare(true).await.unwrap();
            let public = blake3::hash(film).to_hex().to_string();
            assert_eq!(
                named(&release).await,
                [public.clone(), answers],
                "the film is readable and the answers are not"
            );
            assert!(release.public_lesson_hashes.contains(&public));
            assert_eq!(author.pin(&public), Some(("course".into(), 0)));
            let caption_file = blake3::hash(spoken).to_hex().to_string();
            let listed: String = author
                .db
                .lock()
                .unwrap()
                .conn()
                .query_row(
                    "SELECT captions_json FROM course_elements WHERE element_type = 'video'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(listed.contains(&caption_file), "{listed}");
            assert!(release.public_lesson_hashes.contains(&caption_file));
            assert_eq!(author.pin(&caption_file), Some(("course".into(), 0)));
            author.node.set_content_key([9; 32]).await;
            assert_eq!(get_bytes(&author.node, &public).await.unwrap(), film);
            assert_eq!(
                get_bytes(&author.node, &caption_file).await.unwrap(),
                spoken
            );
            assert!(get_bytes(&author.node, &upload).await.is_err());

            author.node.set_content_key([7; 32]).await;
            let again = author.prepare(true).await.unwrap();
            assert_eq!(named(&again).await[0], public, "the draft names it too");
            author.node.shutdown().await.unwrap();
        }

        /// What a learner may do with the course, and who it credits, reach a
        /// second profile as the author signed them.
        #[tokio::test]
        async fn publishing_needs_a_licence_and_carries_it_with_the_credits() {
            let author = Author::new().await;
            author.course_with(None);
            let credits = r#"[{"kind":"book","title":"Graph Theory","authors":"R. Diestel","use":"adapted"}]"#;
            {
                let db = author.db.lock().unwrap();
                db.conn()
                    .execute(
                        "UPDATE course_elements SET element_type = 'text', content_inline = 'Hello', sources_json = ?1",
                        [credits],
                    )
                    .unwrap();
                db.conn()
                    .execute("UPDATE courses SET licence = NULL", [])
                    .unwrap();
            }
            let refused = author.prepare(true).await.err().unwrap();
            assert!(refused.contains("licence_required"), "{refused}");
            author
                .prepare(false)
                .await
                .expect("a private copy needs no licence");

            author
                .db
                .lock()
                .unwrap()
                .conn()
                .execute("UPDATE courses SET licence = 'cc-by-sa'", [])
                .unwrap();
            let prepared = author.prepare(true).await.unwrap();
            let release = content_course::resolve_course_document(
                &author.node,
                &prepared.result.content_hash,
            )
            .await
            .unwrap();

            let learner = test_db();
            crate::commands::catalog::hydrate_catalog_course_db(
                learner.conn(),
                &crate::commands::catalog::CatalogHydrateRow {
                    course_id: release.course_id.clone(),
                    author_address: release.author_address.clone(),
                    content_cid: prepared.result.content_hash.clone(),
                    version: 1,
                },
                &release,
            )
            .unwrap();
            let course = get_course_by_id(learner.conn(), &release.course_id).unwrap();
            assert_eq!(course.licence, Some(Licence::CcBySa));
            let stored: String = learner
                .conn()
                .query_row("SELECT sources_json FROM course_elements", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let credit = &sources_from_json(Some(stored))[0];
            assert_eq!(credit.authors.as_deref(), Some("R. Diestel"));
            author.node.shutdown().await.unwrap();
        }

        /// A learner sees the same AI credit as the author, and nothing about
        /// the author's connection but its model.
        #[tokio::test]
        async fn publishing_credits_ai_for_what_it_wrote() {
            use crate::commands::elements::list_elements_db;
            use serde_json::json;
            let author = Author::new().await;
            author.course_with(None);
            let reply = "A sale is not proof that the offer worked. Compare similar customers.";
            let run = json!({
                "id": "run", "course_id": "course-induction", "element_id": "element-package",
                "workflow_name": "Draft", "workflow_revision": 1, "target_fingerprint": "",
                "original_content": "", "context": "{}", "status": "applied", "error": null,
                "created_at": "2027-01-02T00:00:00Z", "applied_fingerprint": null,
                "steps": [{
                    "role": "writer", "effective_prompt": "", "output": reply,
                    "connection": {
                        "id": "c1", "name": "Private name", "endpoint": "https://private.example/v1",
                        "model": "open-model-8b", "location": "network", "capability": "text",
                        "enabled": true
                    }
                }]
            });
            let credit = {
                let db = author.db.lock().unwrap();
                db.conn()
                    .execute(
                        "UPDATE course_elements SET element_type = 'text', content_inline = ?1",
                        [reply],
                    )
                    .unwrap();
                db.conn()
                    .execute("UPDATE courses SET licence = 'cc-by'", [])
                    .unwrap();
                alexandria_studio::store::put(db.conn(), "run", "run", 0, &run).unwrap();
                let chapter: String = db
                    .conn()
                    .query_row("SELECT chapter_id FROM course_elements", [], |r| r.get(0))
                    .unwrap();
                list_elements_db(&db, &chapter).unwrap()[0]
                    .made_with
                    .clone()
            };
            assert_eq!(
                json!(credit),
                json!([{"part": "lesson", "by": "ai", "model": "open-model-8b"}])
            );

            let prepared = author.prepare(true).await.unwrap();
            let hash = &prepared.result.content_hash;
            let bytes = content::get_bytes(&author.node, hash).await.unwrap();
            let document = String::from_utf8(bytes).unwrap();
            assert!(!document.contains("Private name") && !document.contains("private.example"));

            let release = content_course::resolve_course_document(&author.node, hash)
                .await
                .unwrap();
            let learner = test_db();
            crate::commands::catalog::hydrate_catalog_course_db(
                learner.conn(),
                &crate::commands::catalog::CatalogHydrateRow {
                    course_id: release.course_id.clone(),
                    author_address: release.author_address.clone(),
                    content_cid: hash.clone(),
                    version: 1,
                },
                &release,
            )
            .unwrap();
            let chapter = &release.chapters[0].id;
            let seen = list_elements_db(&learner, chapter).unwrap();
            assert_eq!(seen[0].made_with, credit);
            author.node.shutdown().await.unwrap();
        }

        /// A practice activity reaches a learner whole, marked so that it
        /// earns no credential. Without the mark its answers stay home.
        #[tokio::test]
        async fn a_practice_activity_is_published_with_what_its_self_check_needs() {
            use crate::commands::elements::list_elements_db;
            let author = Author::new().await;
            author.course_with(None);
            let body = r#"{"prompt":"Double it","grader_private":{"tests":[]}}"#;
            let plugin = crate::plugins::guides::write_brief("editor-python/exercise", "Loop");
            let alexandria_studio::drafts::Brief::Write { plugin, .. } = plugin.unwrap() else {
                unreachable!()
            };
            let mark = |practice: bool| {
                let db = author.db.lock().unwrap();
                db.conn()
                    .execute(
                        "UPDATE course_elements SET element_type = 'plugin', content_inline = ?1,
                            plugin_id = ?2, plugin_min_version = ?3, practice = ?4",
                        params![body, plugin.plugin_id, plugin.min_version, practice],
                    )
                    .unwrap();
                db.conn()
                    .execute("UPDATE courses SET licence = 'cc-by'", [])
                    .unwrap();
            };
            for practice in [false, true] {
                mark(practice);
                let prepared = author.prepare(true).await.unwrap();
                let hash = prepared.result.content_hash;
                let release = content_course::resolve_course_document(&author.node, &hash)
                    .await
                    .unwrap();
                let learner = test_db();
                crate::commands::catalog::hydrate_catalog_course_db(
                    learner.conn(),
                    &crate::commands::catalog::CatalogHydrateRow {
                        course_id: release.course_id.clone(),
                        author_address: release.author_address.clone(),
                        content_cid: hash,
                        version: 1,
                    },
                    &release,
                )
                .unwrap();
                let lesson = list_elements_db(&learner, &release.chapters[0].id)
                    .unwrap()
                    .remove(0);
                assert_eq!(lesson.practice, practice);
                match lesson.content_cid {
                    Some(cid) if practice => {
                        let bytes = content::get_bytes(&author.node, &cid).await.unwrap();
                        assert_eq!(bytes, body.as_bytes());
                    }
                    other => assert!(!practice && other.is_none(), "{other:?}"),
                }
            }
            author.node.shutdown().await.unwrap();
        }

        /// Other devices compare a course by the fingerprint its document
        /// names, so the author keeps and serves it. A draft has none.
        #[tokio::test]
        async fn a_published_course_names_its_fingerprint_and_a_draft_does_not() {
            use crate::overlap::course::{CourseFingerprint, MAX_BYTES};
            let author = Author::new().await;
            author.course_with(None);
            let text: String = (0..300).map(|n| format!("word{} ", n * n)).collect();
            author
                .db
                .lock()
                .unwrap()
                .conn()
                .execute(
                    "UPDATE course_elements SET element_type = 'text', content_inline = ?1",
                    [&text],
                )
                .unwrap();
            let named = |prepared: &PreparedCourse| {
                let hash = prepared.result.content_hash.clone();
                let node = &author.node;
                async move {
                    content_course::resolve_course_document(node, &hash)
                        .await
                        .unwrap()
                        .fingerprint_hash
                }
            };
            let draft = author.prepare(false).await.unwrap();
            assert_eq!(named(&draft).await, None);

            let release = author.prepare(true).await.unwrap();
            let hash = named(&release).await.expect("a fingerprint is named");
            assert!(release.public_lesson_hashes.contains(&hash));
            assert_eq!(author.pin(&hash), Some(("course".into(), 0)));
            let bytes =
                crate::content_store::content::get_bytes_bounded(&author.node, &hash, MAX_BYTES)
                    .await
                    .unwrap();
            let fingerprint = CourseFingerprint::decode(&bytes).unwrap();
            let expected =
                crate::overlap::job::fingerprint_of(vec![("element-package".into(), text)]).await;
            assert_eq!(Some(fingerprint), expected);
            author.node.shutdown().await.unwrap();
        }

        #[tokio::test]
        async fn workout_reference_is_public_and_bound_to_its_interactive_plugin() {
            let author = Author::new().await;
            author.course_with(None);
            let config = r#"{"preset":"arm-raise"}"#;
            let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
                .iter()
                .find(|b| b.slug == "workout-assist")
                .unwrap();
            let workout = crate::plugins::builtins::bundle_ref(bundle).unwrap();
            {
                let db = author.db.lock().unwrap();
                crate::plugins::registry::install_builtin(
                    &db,
                    author.root.path(),
                    crate::plugins::files::test_store(),
                    bundle,
                )
                .unwrap();
                db.conn()
                    .execute("DELETE FROM course_elements", [])
                    .unwrap();
                let workout = crate::plugins::builtins::bundle_ref(bundle).unwrap();
                db.conn().execute("INSERT INTO course_elements (id,chapter_id,title,element_type,position,plugin_id,plugin_min_version,content_inline) VALUES ('workout','chapter-1','Arm raise','plugin',0,?1,?2,?3)", params![workout.plugin_id,workout.min_version,config]).unwrap();
            }
            author.node.set_content_key([11; 32]).await;
            let prepared = author.prepare(true).await.unwrap();
            author.node.clear_content_key().await;
            let release = content_course::resolve_course_document(
                &author.node,
                &prepared.result.content_hash,
            )
            .await
            .unwrap();
            let lesson = &release.chapters[0].elements[0];
            assert_eq!(lesson.plugin.as_ref(), Some(&workout));
            let hash = lesson.content_hash.as_ref().unwrap();
            assert_eq!(prepared.public_lesson_hashes, std::slice::from_ref(hash));
            assert_eq!(
                content::get_bytes(&author.node, hash).await.unwrap(),
                config.as_bytes()
            );
            author.node.shutdown().await.unwrap();
        }

        /// A graded plugin's lesson travels by name and minimum version: a
        /// second profile that imports the published course and enrols
        /// installs the editor. Its lesson configuration stays private.
        #[tokio::test]
        async fn enrolling_in_a_published_course_with_an_editor_lesson_installs_the_editor() {
            let author = Author::new().await;
            author.course_with(None);
            let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
                .iter()
                .find(|b| b.slug == "editor-javascript")
                .unwrap();
            let editor = crate::plugins::builtins::bundle_ref(bundle).unwrap();
            {
                let db = author.db.lock().unwrap();
                db.conn()
                    .execute("DELETE FROM course_elements", [])
                    .unwrap();
                db.conn()
                    .execute(
                        "INSERT INTO course_elements \
                         (id, chapter_id, title, element_type, position, plugin_id, plugin_min_version, content_inline) \
                         VALUES ('editor', 'chapter-1', 'Double it', 'plugin', 0, ?1, ?2, '{\"tests\":\"hidden\"}')",
                        params![editor.plugin_id, editor.min_version],
                    )
                    .unwrap();
            }
            let prepared = author.prepare(true).await.unwrap();
            let release = content_course::resolve_course_document(
                &author.node,
                &prepared.result.content_hash,
            )
            .await
            .unwrap();
            let lesson = &release.chapters[0].elements[0];
            assert_eq!(lesson.plugin.as_ref(), Some(&editor));
            assert!(
                lesson.content_hash.is_none(),
                "graded configuration stays private"
            );
            assert!(prepared.public_lesson_hashes.is_empty());

            // A second profile imports the course and enrols.
            let learner = test_db();
            let plugins_dir = TempDir::new().unwrap();
            crate::commands::catalog::hydrate_catalog_course_db(
                learner.conn(),
                &crate::commands::catalog::CatalogHydrateRow {
                    course_id: release.course_id.clone(),
                    author_address: release.author_address.clone(),
                    content_cid: prepared.result.content_hash.clone(),
                    version: 1,
                },
                &release,
            )
            .unwrap();
            let required =
                crate::plugins::registry::course_plugin_refs(&learner, &release.course_id).unwrap();
            assert_eq!(required, vec![editor.clone()]);
            assert!(crate::plugins::registry::resolve(&learner, &editor)
                .unwrap()
                .is_none());

            for bundle in
                crate::commands::plugins::course_install_plan(&learner, &release.course_id).unwrap()
            {
                crate::plugins::registry::install_builtin(
                    &learner,
                    plugins_dir.path(),
                    crate::plugins::files::test_store(),
                    bundle,
                )
                .unwrap();
            }
            let installed = crate::plugins::registry::resolve(&learner, &editor)
                .unwrap()
                .expect("enrolling installs the editor");
            assert_eq!(installed.plugin_id, editor.plugin_id);
            author.node.shutdown().await.unwrap();
        }

        #[tokio::test]
        async fn kept_image_alt_travels_in_the_lesson_a_second_profile_imports() {
            use alexandria_studio::{drafts, model::DraftKind};
            let author = Author::new().await;
            author.course_with(None);
            {
                let db = author.db.lock().unwrap();
                let conn = db.conn();
                let png =
                    include_str!("../../../crates/alexandria-studio/tests/fixtures/red-pixel.txt")
                        .trim();
                let html = format!(r#"<img src="{png}"><p>A red lever</p>"#);
                conn.execute("UPDATE course_elements SET element_type='text',content_inline=?1 WHERE id='element-package'", [html]).unwrap();
                crate::ai_access::test_connection(
                    conn,
                    "vision",
                    "local",
                    "http://127.0.0.1:8000/v1",
                    None,
                );
                let mut model = alexandria_studio::store::connection(conn, "vision").unwrap();
                model.value.supports_images = true;
                alexandria_studio::store::save_connection(conn, &model, None).unwrap();
                let prepared = crate::studio_drafts::prepare(
                    conn,
                    "course-induction",
                    "element-package",
                    DraftKind::ImageDescription,
                    "vision",
                    Some(0),
                )
                .unwrap();
                let request =
                    crate::studio_drafts::begin_send(conn, &prepared.id, prepared.revision)
                        .unwrap();
                assert!(request.request.messages[1].image_png.is_some());
                let reply = r#"{"description":"A red lever."}"#;
                let review = crate::studio_drafts::record_reply(
                    conn,
                    &prepared.id,
                    prepared.revision,
                    reply,
                )
                .unwrap();
                drafts::keep(
                    conn,
                    &review.id,
                    review.revision,
                    r#"{"description":"A red emergency lever."}"#,
                    &drafts::DraftLabels::default(),
                )
                .unwrap();
            }
            let published = author.prepare(true).await.unwrap();
            let release = content_course::resolve_course_document(
                &author.node,
                &published.result.content_hash,
            )
            .await
            .unwrap();
            let learner = test_db();
            crate::commands::catalog::hydrate_catalog_course_db(
                learner.conn(),
                &crate::commands::catalog::CatalogHydrateRow {
                    course_id: release.course_id.clone(),
                    author_address: release.author_address.clone(),
                    content_cid: published.result.content_hash,
                    version: 1,
                },
                &release,
            )
            .unwrap();
            let hash: String = learner
                .conn()
                .query_row(
                    "SELECT content_cid FROM course_elements WHERE id='element-package'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let html =
                String::from_utf8(content::get_bytes(&author.node, &hash).await.unwrap()).unwrap();
            assert!(html.contains(r#"alt="A red emergency lever.""#));
            author.node.shutdown().await.unwrap();
        }

        #[tokio::test]
        async fn a_published_course_carries_its_package_by_content_hash_and_serves_the_archive() {
            let author = Author::new().await;
            let package = author.import().await;
            author.course_with(Some(&package.hash));

            let prepared = author.prepare(true).await.expect("publish");

            let document = content_course::resolve_course_document(
                &author.node,
                &prepared.result.content_hash,
            )
            .await
            .expect("the signed document is in the store");
            let element = &document.chapters[0].elements[0];
            assert_eq!(element.element_type, "package");
            assert_eq!(
                element.content_hash.as_deref(),
                Some(package.hash.as_str()),
                "the document names the archive by its content hash"
            );
            assert_eq!(
                content::get_bytes(&author.node, &package.hash)
                    .await
                    .expect("the served store holds the archive"),
                induction_package()
            );
            let stored = packages::get(&author.db, &package.hash)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(stored.location, PackageArchiveLocation::Store);
            assert_eq!(
                author.pin(&package.hash),
                Some(("course".to_string(), 0)),
                "pinned and never evicted"
            );
            assert!(
                prepared.announcement.is_some(),
                "a published course is announced"
            );
        }

        #[tokio::test]
        async fn publishing_refuses_a_package_element_with_no_package_attached() {
            let author = Author::new().await;
            author.course_with(None);

            let error = author.prepare(true).await.err().expect("refused");

            assert!(error.contains("Warehouse induction"), "{error}");
            let status: String = author
                .db
                .lock()
                .unwrap()
                .conn()
                .query_row(
                    "SELECT status FROM courses WHERE id = 'course-induction'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(status, "draft");
        }

        #[tokio::test]
        async fn reviewed_practice_and_flashcards_travel_in_the_signed_course() {
            use alexandria_studio::{drafts, model::DraftKind};
            use serde_json::{json, Value};

            let author = Author::new().await;
            author.course_with(None);
            {
                let db = author.db.lock().unwrap();
                let conn = db.conn();
                conn.execute("UPDATE course_elements SET element_type='text',content_inline='Fractions name parts of a whole.' WHERE id='element-package'", []).unwrap();
                crate::ai_access::test_connection(
                    conn,
                    "local",
                    "local",
                    "http://127.0.0.1:11434/v1",
                    None,
                );
                let keep = |element: &str,
                            kind: DraftKind,
                            item: Option<&str>,
                            reply: Value,
                            edited: Value| {
                    let draft = drafts::prepare_for_item(
                        conn,
                        "course-induction",
                        element,
                        kind,
                        item,
                        "local",
                        None,
                    )
                    .unwrap();
                    let review =
                        drafts::record_reply(conn, &draft.id, draft.revision, &reply.to_string())
                            .unwrap();
                    drafts::keep(
                        conn,
                        &review.id,
                        review.revision,
                        &edited.to_string(),
                        &Default::default(),
                    )
                    .unwrap()
                };
                let kept = keep(
                    "element-package",
                    DraftKind::Quiz,
                    None,
                    json!({"questions":[{"question":"What is a half?","options":["One of two parts","Two wholes"],"correct_index":0}]}),
                    json!({"questions":[{"question":"How many halves make a whole?","options":["Two","Three"],"correct_index":0}]}),
                );
                let quiz_id = kept.value.draft.unwrap().kept_element_id.unwrap();
                keep(
                    &quiz_id,
                    DraftKind::HintLadder,
                    Some("q1"),
                    json!({"hints":["Sketch.","Divide.","Count."]}),
                    json!({"hints":["Draw a circle.","Divide it equally.","Count the halves."]}),
                );
                keep(
                    "element-package",
                    DraftKind::Flashcards,
                    None,
                    json!({"cards":[{"front":"Whole","back":"One full unit."}]}),
                    json!({"cards":[{"front":"Half","back":"One of two equal parts."}]}),
                );
                let hand_written = json!({"questions":[
                    {"id":"selected","question":"Which fraction is a half?","options":["1/2","1/3"],"correct_index":0},
                    {"id":"other","question":"Which fraction is a third?","options":["1/2","1/3"],"correct_index":1}
                ]});
                conn.execute("INSERT INTO course_elements (id,chapter_id,title,element_type,position,content_inline) VALUES ('hand','chapter-1','More fractions','quiz',2,?1)", [hand_written.to_string()]).unwrap();
                keep(
                    "hand",
                    DraftKind::HintLadder,
                    Some("selected"),
                    json!({"hints":["Sketch.","Divide.","Count."]}),
                    json!({"hints":["Draw two pieces.","Keep them equal.","Take one piece."]}),
                );
                // Authoring metadata and an unrelated, unreviewed question stay local.
                conn.execute("UPDATE course_elements SET content_inline=json_insert(content_inline, '$.questions[0].private_note','local only', '$.questions[#]', json_object('id','private','question','Unreviewed')) WHERE id=?1", [&quiz_id]).unwrap();
            }
            author.node.set_content_key([11; 32]).await;
            let published = author.prepare(true).await.unwrap();
            author.node.clear_content_key().await;
            let course = content_course::resolve_course_document(
                &author.node,
                &published.result.content_hash,
            )
            .await
            .unwrap();
            let elements = &course.chapters[0].elements;
            let text = content::get_bytes(&author.node, elements[0].content_hash.as_ref().unwrap())
                .await
                .unwrap();
            assert!(String::from_utf8(text)
                .unwrap()
                .contains("<summary>Half</summary>"));
            let hash = elements[1]
                .content_hash
                .as_ref()
                .expect("reviewed practice is in the release");
            let quiz: Value =
                serde_json::from_slice(&content::get_bytes(&author.node, hash).await.unwrap())
                    .unwrap();
            assert_eq!(quiz["questions"].as_array().unwrap().len(), 1);
            let question = &quiz["questions"][0];
            assert_eq!(question["prompt"], "How many halves make a whole?");
            assert_eq!(question["correct_indices"], json!([0]));
            assert_eq!(
                question["hints"],
                json!(["Draw a circle.", "Divide it equally.", "Count the halves."])
            );
            assert!(question.get("private_note").is_none());
            let hand_hash = elements[2].content_hash.as_ref().unwrap();
            let hand: Value =
                serde_json::from_slice(&content::get_bytes(&author.node, hand_hash).await.unwrap())
                    .unwrap();
            assert_eq!(hand["questions"].as_array().unwrap().len(), 1);
            assert_eq!(hand["questions"][0]["id"], "selected");
            assert_eq!(hand["questions"][0]["hints"][0], "Draw two pieces.");
            assert!(published.public_lesson_hashes.contains(hash));
            assert!(published.public_lesson_hashes.contains(hand_hash));
            author.node.shutdown().await.unwrap();
        }

        #[tokio::test]
        async fn publishing_refuses_a_course_with_an_unreviewed_machine_made_draft() {
            use alexandria_studio::model::{DraftKind, DraftMeta, StudioRun};
            let author = Author::new().await;
            let package = author.import().await;
            author.course_with(Some(&package.hash));
            let draft = |id: &str, kind: DraftKind, status: &str| StudioRun {
                id: id.into(),
                course_id: "course-induction".into(),
                element_id: "element-package".into(),
                workflow_name: String::new(),
                workflow_revision: 0,
                target_fingerprint: String::new(),
                original_content: None,
                context: "{}".into(),
                status: status.into(),
                steps: Vec::new(),
                error: None,
                created_at: "2026-12-06T00:00:00Z".into(),
                applied_fingerprint: None,
                draft: Some(DraftMeta {
                    kind,
                    image_index: None,
                    reviewed: status == "applied",
                    edited: false,
                    reviewed_output: None,
                    item: matches!(kind, DraftKind::HintLadder).then(|| "q1".into()),
                    kept_element_id: None,
                    brief: None,
                }),
            };
            for (index, kind) in [
                DraftKind::Summary,
                DraftKind::Quiz,
                DraftKind::HintLadder,
                DraftKind::Flashcards,
                DraftKind::ImageDescription,
            ]
            .into_iter()
            .enumerate()
            {
                let id = format!("draft-{index}");
                {
                    let db = author.db.lock().unwrap();
                    alexandria_studio::store::put(
                        db.conn(),
                        "run",
                        &id,
                        0,
                        &draft(&id, kind, "review"),
                    )
                    .unwrap();
                }

                let error = author.prepare(true).await.err().expect("refused");
                assert!(error.starts_with("unreviewed_drafts"), "{kind:?}: {error}");
                assert!(error.contains("Warehouse induction"), "{kind:?}: {error}");
                // Preparing it locally for the author's own enrolment is not publishing.
                author
                    .prepare(false)
                    .await
                    .expect("local preparation during review");

                {
                    let db = author.db.lock().unwrap();
                    alexandria_studio::store::put(
                        db.conn(),
                        "run",
                        &id,
                        1,
                        &draft(&id, kind, "applied"),
                    )
                    .unwrap();
                }
            }
            author.prepare(true).await.expect("publishes once reviewed");
            author.node.shutdown().await.unwrap();
        }

        #[tokio::test]
        async fn preparing_a_draft_locally_leaves_its_package_off_the_served_store() {
            let author = Author::new().await;
            let package = author.import().await;
            author.course_with(Some(&package.hash));

            let prepared = author.prepare(false).await.expect("prepare locally");

            assert!(prepared.announcement.is_none());
            assert!(!content::has(&author.node, &package.hash).await.unwrap());
            assert_eq!(author.pin(&package.hash), None);
            let stored = packages::get(&author.db, &package.hash)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(stored.location, PackageArchiveLocation::Draft);
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn irl_review_config_publishes_to_fresh_learner_profile_after_dual_preview_in_course_and_tutorial(
        ) {
            use crate::domain::irl_review_config::{
                IrlCompletionRule, IrlReviewConfig, IrlRubricCriterion, IrlRubricLevel,
                IRL_REVIEW_PLUGIN_ID,
            };

            for kind in ["course", "tutorial"] {
                let author = Author::new().await;
                author.course_with(None);
                author.node.set_content_key([11; 32]).await;
                let config = IrlReviewConfig {
                    format_version: 1,
                    prompt: format!("Submit your {kind} prototype photo and notes."),
                    accept: "image/*,application/pdf".into(),
                    max_file_bytes: 8 * 1024 * 1024,
                    max_files: 3,
                    rubric: vec![IrlRubricCriterion {
                        id: "craft".into(),
                        title: "Craftsmanship".into(),
                        description: "Clean assembly and clear documentation.".into(),
                        weight: 1.0,
                        levels: vec![
                            IrlRubricLevel {
                                id: "strong".into(),
                                label: "Strong".into(),
                                description: "Meets every requirement.".into(),
                                score: 1.0,
                            },
                            IrlRubricLevel {
                                id: "revise".into(),
                                label: "Needs revision".into(),
                                description: "Missing required annotations.".into(),
                                score: 0.4,
                            },
                        ],
                    }],
                    completion_rule: IrlCompletionRule::ReleasedPassing,
                    pass_score: 0.7,
                    due_at: Some("2026-12-20T17:00:00Z".into()),
                    cutoff_at: Some("2026-12-22T17:00:00Z".into()),
                    max_attempts: Some(2),
                    default_skills: vec!["prototyping".into()],
                };
                let config_json = serde_json::to_string(&config).unwrap();
                let added = content::add_bytes(&author.node, config_json.as_bytes())
                    .await
                    .unwrap();

                {
                    let db = author.db.lock().unwrap();
                    db.conn()
                        .execute(
                            "UPDATE courses SET kind = ?1 WHERE id = 'course-induction'",
                            [kind],
                        )
                        .unwrap();
                    db.conn()
                        .execute(
                            "UPDATE course_elements \
                             SET element_type = 'plugin', content_cid = NULL, content_inline = NULL, \
                                 plugin_id = ?1, plugin_min_version = '0.1.0', plugin_config_cid = ?2 \
                             WHERE id = 'element-package'",
                            params![IRL_REVIEW_PLUGIN_ID, added.hash],
                        )
                        .unwrap();
                }

                // Publish must be refused until both learner & reviewer preview verify this config.
                let err = author
                    .prepare(true)
                    .await
                    .err()
                    .expect("refused before preview");
                assert!(err.starts_with("irl_preview_required"), "{kind}: {err}");

                // Record learner then reviewer preview.
                {
                    let db = author.db.lock().unwrap();
                    crate::plugins::irl_review::record_preview_step(
                        &db,
                        "element-package",
                        &config_json,
                        "learner",
                    )
                    .unwrap();
                    crate::plugins::irl_review::record_preview_step(
                        &db,
                        "element-package",
                        &config_json,
                        "reviewer",
                    )
                    .unwrap();
                }

                // Publish now succeeds and carries plugin_config_cid + announces blob hash.
                let published = author
                    .prepare(true)
                    .await
                    .expect("publishes after dual preview");
                let learner_root = TempDir::new().unwrap();
                let learner_node = ContentNode::new(learner_root.path());
                learner_node.start_on_loopback_for_test().await.unwrap();
                learner_node.set_content_key([22; 32]).await;
                let endpoint = author.node.endpoint().await.unwrap();
                let socket = endpoint
                    .bound_sockets()
                    .into_iter()
                    .find(|addr| addr.is_ipv4())
                    .unwrap();
                assert!(socket.ip().is_loopback());
                let provider = iroh::EndpointAddr::new(endpoint.id()).with_ip_addr(socket);
                crate::content_store::fetch::fetch_from_peer(
                    &learner_node,
                    provider.clone(),
                    content::parse_hash(&published.result.content_hash).unwrap(),
                    2_000_000,
                )
                .await
                .unwrap();
                let release = content_course::resolve_course_document(
                    &learner_node,
                    &published.result.content_hash,
                )
                .await
                .unwrap();
                assert_eq!(release.kind, kind);
                let released_cid = release.chapters[0].elements[0]
                    .plugin_config_cid
                    .as_ref()
                    .unwrap();
                assert!(published.public_lesson_hashes.contains(released_cid));
                assert_eq!(author.pin(released_cid), Some(("course".to_string(), 0)));

                // Hydrating on a separate fresh learner profile preserves plugin_config_cid
                // and delivers the exact prompt, accepted formats, rubric, and terms.
                let learner = test_db();
                crate::commands::catalog::hydrate_catalog_course_db(
                    learner.conn(),
                    &crate::commands::catalog::CatalogHydrateRow {
                        course_id: release.course_id.clone(),
                        author_address: release.author_address.clone(),
                        content_cid: published.result.content_hash,
                        version: 1,
                    },
                    &release,
                )
                .unwrap();
                let learner_cid: Option<String> = learner
                    .conn()
                    .query_row(
                        "SELECT plugin_config_cid FROM course_elements WHERE id = 'element-package'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                let learner_cid = learner_cid.unwrap();
                let hydrated = get_course_by_id(learner.conn(), &release.course_id).unwrap();
                assert_eq!(hydrated.kind, kind);
                assert_eq!(&learner_cid, released_cid);
                crate::content_store::fetch::fetch_from_peer(
                    &learner_node,
                    provider,
                    content::parse_hash(&learner_cid).unwrap(),
                    2_000_000,
                )
                .await
                .unwrap();
                let learner_bytes = content::get_bytes(&learner_node, &learner_cid)
                    .await
                    .unwrap();
                let learner_cfg =
                    IrlReviewConfig::parse_json(std::str::from_utf8(&learner_bytes).unwrap())
                        .unwrap();
                assert_eq!(learner_cfg, config);

                // Editing the prompt invalidates verification and blocks republishing until re-verified.
                let mut edited = config.clone();
                edited.prompt.push_str(" Include scale bar.");
                let edited_json = serde_json::to_string(&edited).unwrap();
                let edited_blob = content::add_bytes(&author.node, edited_json.as_bytes())
                    .await
                    .unwrap();
                {
                    let db = author.db.lock().unwrap();
                    db.conn()
                        .execute(
                            "UPDATE course_elements SET plugin_config_cid = ?1 WHERE id = 'element-package'",
                            [&edited_blob.hash],
                        )
                        .unwrap();
                }
                let edit_err = author
                    .prepare(true)
                    .await
                    .err()
                    .expect("refused after config edit");
                assert!(
                    edit_err.starts_with("irl_preview_required"),
                    "{kind}: {edit_err}"
                );

                learner_node.shutdown().await.unwrap();
                author.node.shutdown().await.unwrap();
            }
        }
    }
}
