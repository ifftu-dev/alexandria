use crate::profile::scope::ProfileState as State;
use rusqlite::{params, OptionalExtension};

use crate::crypto::hash::entity_id;
use crate::db::executor::DatabaseWorkload;
use crate::domain::course::{Course, CreateCourseRequest, UpdateCourseRequest};
use crate::AppState;

use crate::content_store::course as content_course;
use crate::content_store::node::ContentNode;
use crate::crypto::did::did_from_verifying_key;
use crate::crypto::wallet;
use crate::domain::catalog::CatalogAnnouncement;
use crate::domain::course_document::PACKAGE_ELEMENT_TYPE;
use crate::domain::course_document::{
    CourseCompletionPolicy, CourseDocumentPayload, DocumentChapter, DocumentElement,
    PublishCourseResult,
};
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
    let (sql, param_values): (String, Vec<Box<dyn rusqlite::types::ToSql>>) = if let Some(ref s) =
        status
    {
        (
                "SELECT id, title, description, author_address, author_name, content_cid, thumbnail_cid, \
                 thumbnail_svg, tags, skill_ids, version, status, published_at, on_chain_tx, created_at, updated_at, kind, provenance \
                 FROM courses WHERE status = ?1 ORDER BY updated_at DESC"
                    .to_string(),
                vec![Box::new(s.clone())],
            )
    } else {
        (
                "SELECT id, title, description, author_address, author_name, content_cid, thumbnail_cid, \
                 thumbnail_svg, tags, skill_ids, version, status, published_at, on_chain_tx, created_at, updated_at, kind, provenance \
                 FROM courses ORDER BY updated_at DESC"
                    .to_string(),
                vec![],
            )
    };

    let params_ref: Vec<&dyn rusqlite::types::ToSql> =
        param_values.iter().map(|v| v.as_ref()).collect();

    let mut stmt = db.conn().prepare(&sql).map_err(|e| e.to_string())?;

    let courses = stmt
        .query_map(params_ref.as_slice(), |row| {
            let tags_json: Option<String> = row.get(8)?;
            let skill_ids_json: Option<String> = row.get(9)?;

            Ok(Course {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                author_address: row.get(3)?,
                author_name: row.get(4)?,
                content_cid: row.get(5)?,
                thumbnail_cid: row.get(6)?,
                thumbnail_svg: row.get(7)?,
                tags: tags_json.and_then(|j| serde_json::from_str(&j).ok()),
                skill_ids: skill_ids_json.and_then(|j| serde_json::from_str(&j).ok()),
                version: row.get(10)?,
                status: row.get(11)?,
                published_at: row.get(12)?,
                on_chain_tx: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                kind: row
                    .get::<_, Option<String>>(16)?
                    .unwrap_or_else(|| "course".into()),
                provenance: row.get::<_, Option<String>>(17)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(courses)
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
    let result = db.conn().query_row(
        "SELECT id, title, description, author_address, author_name, content_cid, thumbnail_cid, \
         thumbnail_svg, tags, skill_ids, version, status, published_at, on_chain_tx, created_at, updated_at, kind, provenance \
         FROM courses WHERE id = ?1",
        params![course_id],
        |row| {
            let tags_json: Option<String> = row.get(8)?;
            let skill_ids_json: Option<String> = row.get(9)?;

            Ok(Course {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                author_address: row.get(3)?,
                author_name: row.get(4)?,
                content_cid: row.get(5)?,
                thumbnail_cid: row.get(6)?,
                thumbnail_svg: row.get(7)?,
                tags: tags_json
                    .and_then(|j| serde_json::from_str(&j).ok()),
                skill_ids: skill_ids_json
                    .and_then(|j| serde_json::from_str(&j).ok()),
                version: row.get(10)?,
                status: row.get(11)?,
                published_at: row.get(12)?,
                on_chain_tx: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                kind: row.get::<_, Option<String>>(16)?.unwrap_or_else(|| "course".into()),
                provenance: row.get::<_, Option<String>>(17)?,
            })
        },
    );

    match result {
        Ok(course) => Ok(Some(course)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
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

fn create_course_db(db: &crate::db::Database, req: CreateCourseRequest) -> Result<Course, String> {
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

    db.conn()
        .execute(
            "INSERT INTO courses (id, title, description, author_address, tags, skill_ids, kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                req.title,
                req.description,
                author_address,
                tags_json,
                skill_ids_json,
                kind,
            ],
        )
        .map_err(|e| e.to_string())?;

    // Return the created course
    get_course_by_id(db.conn(), &id)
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
    prepare_course_document(state, course_id, true).await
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
                .public_plugin_lessons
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

    Ok(prepared.result)
}

/// The author's key and stake address, from the unlocked wallet.
pub(crate) struct CourseSigner<'a> {
    pub key: &'a SigningKey,
    pub stake_address: &'a str,
}

/// A signed, stored course document, and for a published course the catalog
/// announcement still to broadcast.
pub(crate) struct PreparedCourse {
    pub result: PublishCourseResult,
    pub announcement: Option<(CatalogAnnouncement, SignedGossipMessage)>,
    public_plugin_lessons: Vec<String>,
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
    let author_did = did_from_verifying_key(&signer.key.verifying_key());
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
                // Machine-made text reaches learners only once its author
                // has kept, edited or discarded it.
                let unreviewed = alexandria_studio::drafts::unreviewed(db.conn(), &read_course_id)
                    .map_err(|error| error.to_string())?;
                if !unreviewed.is_empty() {
                    return Err(format!(
                        "unreviewed_drafts: keep, edit or discard the machine-made drafts in {} before publishing",
                        unreviewed.join(", ")
                    ));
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

            // Store lesson text and public visual-editor configurations by hash.
            let mut inline_lessons = Vec::new();
            // Each inline lesson's plugin name, to check the draft did not
            // change while the document was being built.
            let mut lesson_plugin_ids = std::collections::HashMap::new();
            let mut chapters = Vec::new();
            for (ch_id, ch_title, ch_desc, ch_pos) in &chapter_rows {
                let elements: Vec<DocumentElement> = {
                    let mut el_stmt = db
                        .conn()
                        .prepare(
                            "SELECT e.id, e.title, e.element_type, e.content_cid, e.position, e.duration_seconds, e.content_inline, \
                                    e.plugin_id, e.plugin_min_version \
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
                            // Only lesson text and the configuration of a
                            // plugin with a visual editor are made public.
                            let public_body = match &plugin {
                                Some(plugin_ref) => has_visual_editor(db, plugin_ref)
                                    .map_err(|e| rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, e.into()))?,
                                None => element_type == "text",
                            };
                            if public_body {
                                if let Some(text) = row.get::<_, Option<String>>(6)? {
                                    lesson_plugin_ids.insert(el_id.clone(), plugin_id.clone());
                                    inline_lessons.push(content_course::InlineLesson { id: el_id.clone(), body: text, plugin: plugin.clone() });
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
                                video_chapters: Vec::new(),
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

            Ok((
                CourseDocumentPayload {
                    version: crate::domain::course_document::COURSE_DOCUMENT_VERSION,
                    course_id: course.id.clone(),
                    author_address: course.author_address.clone(),
                    author_did: Some(author_did),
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

    if !profile_unchanged() {
        return Err("profile changed during publication".into());
    }
    content_course::materialize_public_lessons(node, &mut payload, &inline_lessons)
        .await
        .map_err(|error| error.to_string())?;
    let public_plugin_lesson_ids: Vec<String> = inline_lessons
        .iter()
        .filter(|lesson| lesson.plugin.is_some())
        .map(|lesson| lesson.id.clone())
        .collect();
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
                        params![lesson.id, update_course_id, lesson.body, if lesson.plugin.is_some() { "plugin" } else { "text" }, lesson_plugin_ids.get(&lesson.id).cloned().flatten()],
                        |row| row.get(0),
                    )
                    .map_err(|error| error.to_string())?;
                if !matches {
                    return Err(
                        "lesson changed during publication; review and publish again".into(),
                    );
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

            // Track as a non-evictable pin (authored content)
            crate::content_store::storage::upsert_pin(
                db.conn(),
                &content_hash,
                "course",
                content_size,
                false, // auto_unpin = false: authored content is never evicted
            )?;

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
                crate::p2p::types::TOPIC_CATALOG,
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

    let public_plugin_lessons = signed
        .chapters
        .iter()
        .flat_map(|c| &c.elements)
        .filter(|e| e.plugin.is_some() && public_plugin_lesson_ids.contains(&e.id))
        .filter_map(|e| e.content_hash.clone())
        .collect();
    Ok(PreparedCourse {
        public_plugin_lessons,
        result,
        announcement,
        version,
    })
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
        "SELECT id, title, description, author_address, author_name, content_cid, thumbnail_cid, \
         thumbnail_svg, tags, skill_ids, version, status, published_at, on_chain_tx, created_at, updated_at, kind, provenance \
         FROM courses WHERE id = ?1",
        params![id],
        |row| {
            let tags_json: Option<String> = row.get(8)?;
            let skill_ids_json: Option<String> = row.get(9)?;

            Ok(Course {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                author_address: row.get(3)?,
                author_name: row.get(4)?,
                content_cid: row.get(5)?,
                thumbnail_cid: row.get(6)?,
                thumbnail_svg: row.get(7)?,
                tags: tags_json
                    .and_then(|j| serde_json::from_str(&j).ok()),
                skill_ids: skill_ids_json
                    .and_then(|j| serde_json::from_str(&j).ok()),
                version: row.get(10)?,
                status: row.get(11)?,
                published_at: row.get(12)?,
                on_chain_tx: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                kind: row.get::<_, Option<String>>(16)?.unwrap_or_else(|| "course".into()),
                provenance: row.get::<_, Option<String>>(17)?,
            })
        },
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
                "INSERT INTO courses (id, title, author_address, status) \
                 VALUES (?1, ?2, 'stake_test1uauthor', ?3)",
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

    #[test]
    fn get_course_by_id_not_found() {
        let db = test_db();
        let result = get_course_by_id(db.conn(), "nonexistent");
        assert!(result.is_err());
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
    fn course_list_with_status_filter() {
        let db = test_db();
        setup_identity(&db);
        insert_course(&db, "c1", "Draft Course", "draft");
        insert_course(&db, "c2", "Published Course", "published");
        insert_course(&db, "c3", "Another Draft", "draft");

        // Count drafts
        let count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM courses WHERE status = 'draft'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);

        // Count published
        let count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM courses WHERE status = 'published'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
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
                node.start(None).await.expect("start node");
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
                prepare_course_document_core(
                    &self.db,
                    &self.node,
                    &self.dirs,
                    CourseSigner {
                        key: &self.key,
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
            assert_eq!(prepared.public_plugin_lessons, std::slice::from_ref(hash));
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
            assert!(prepared.public_plugin_lessons.is_empty());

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
        async fn publishing_refuses_a_course_with_an_unreviewed_machine_made_draft() {
            use alexandria_studio::model::{DraftKind, DraftMeta, StudioRun};
            let author = Author::new().await;
            let package = author.import().await;
            author.course_with(Some(&package.hash));
            let draft = |status: &str| StudioRun {
                id: "draft-1".into(),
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
                    kind: DraftKind::Summary,
                    reviewed: status == "applied",
                    edited: false,
                }),
            };
            {
                let db = author.db.lock().unwrap();
                alexandria_studio::store::put(db.conn(), "run", "draft-1", 0, &draft("review"))
                    .unwrap();
            }

            let error = author.prepare(true).await.err().expect("refused");
            assert!(error.starts_with("unreviewed_drafts"), "{error}");
            assert!(error.contains("Warehouse induction"), "{error}");
            // Preparing it locally for the author's own enrolment is not publishing.
            assert!(author.prepare(false).await.is_ok());

            {
                let db = author.db.lock().unwrap();
                alexandria_studio::store::put(db.conn(), "run", "draft-1", 1, &draft("applied"))
                    .unwrap();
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
    }
}
