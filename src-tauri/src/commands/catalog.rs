//! IPC commands for the distributed course catalog.
//!
//! The catalog table contains course announcements received from the
//! P2P network (and locally published courses). These commands let the
//! frontend search and browse the catalog.

use crate::profile::scope::ProfileState as State;
use rusqlite::params;

use crate::content_store::course as content_course;
use crate::db::executor::DatabaseWorkload;
use crate::domain::catalog::CatalogEntry;
use crate::domain::course_credit::{sources_to_json, Licence};
use crate::domain::course_document::SignedCourseDocument;
use crate::domain::people::PersonRef;
use crate::AppState;

/// Search the catalog by text query (title, description, tags).
///
/// Performs a case-insensitive LIKE search across title, description,
/// and JSON-encoded tags. Returns up to `limit` results (default 50).
#[tauri::command]
pub async fn search_catalog(
    state: State<'_, AppState>,
    query: Option<String>,
    author: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<CatalogEntry>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "catalog.search",
            move |db| search_catalog_db(db, query, author, limit),
        )
        .await
}

fn search_catalog_db(
    db: &crate::db::Database,
    query: Option<String>,
    author: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<CatalogEntry>, String> {
    let max = limit.unwrap_or(50).min(200) as usize;
    let mut conditions = vec![NOT_STOPPED.to_owned()];
    let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    let mut idx = 1;

    if let Some(ref q) = query {
        conditions.push(format!(
            "(k.title LIKE ?{idx} OR k.description LIKE ?{idx} OR k.tags LIKE ?{idx})"
        ));
        param_values.push(Box::new(format!("%{q}%")));
        idx += 1;
    }
    if let Some(ref a) = author {
        conditions.push(format!("k.author_address = ?{idx}"));
        param_values.push(Box::new(a.clone()));
    }
    let sql = format!(
        "{CATALOG_SELECT} WHERE {} ORDER BY k.published_at DESC LIMIT {max}",
        conditions.join(" AND ")
    );
    let params_ref: Vec<&dyn rusqlite::types::ToSql> =
        param_values.iter().map(|value| value.as_ref()).collect();
    let mut stmt = db.conn().prepare(&sql).map_err(|error| error.to_string())?;
    let entries = stmt
        .query_map(params_ref.as_slice(), map_catalog_row)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(entries)
}

#[derive(serde::Serialize)]
pub struct TeachingCourse {
    course_id: String,
    title: String,
    kind: String,
    instructor: PersonRef,
}

#[tauri::command]
pub async fn list_instructor_courses(
    state: State<'_, AppState>,
    did: String,
) -> Result<Vec<TeachingCourse>, String> {
    if let Some((address, instructor)) = super::dev_seed_people::teaching_example(&did) {
        return state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "catalog.list_example_instructor_courses",
                move |db| example_instructor_courses(db, &address, &instructor, &did),
            )
            .await;
    }

    let lookup_did = did.clone();
    let candidates = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "catalog.list_instructor_courses",
            move |db| instructor_course_candidates(db, &lookup_did),
        )
        .await?;
    let mut courses = Vec::new();
    let mut load_error = None;
    for entry in candidates {
        // Only the signed release can establish a public teaching credit.
        let is_credited = entry.author_did.as_deref() == Some(did.as_str())
            || entry
                .co_instructors
                .iter()
                .any(|person| person.did.as_deref() == Some(did.as_str()));
        let document =
            match content_course::resolve_course_document(&state.content_node, &entry.content_cid)
                .await
            {
                Ok(document) => document,
                Err(error) => {
                    if is_credited {
                        load_error = Some(error.to_string());
                    }
                    continue;
                }
            };
        if let Some(course) = instructor_course_from_release(entry, &document, &did) {
            let instructor = if course.author_did.as_deref() == Some(did.as_str()) {
                Some(PersonRef {
                    did: course.author_did,
                    display_name: course.author_name,
                    username: course.author_username,
                })
            } else {
                course
                    .co_instructors
                    .into_iter()
                    .find(|person| person.did.as_deref() == Some(did.as_str()))
            };
            if let Some(instructor) = instructor {
                courses.push(TeachingCourse {
                    course_id: course.course_id,
                    title: course.title,
                    kind: course.kind,
                    instructor,
                });
            }
        }
    }
    if let Some(error) = load_error.filter(|_| courses.is_empty()) {
        return Err(error);
    }
    Ok(courses)
}

fn example_instructor_courses(
    db: &crate::db::Database,
    address: &str,
    instructor: &PersonRef,
    did: &str,
) -> Result<Vec<TeachingCourse>, String> {
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, title, kind FROM courses
         WHERE provenance = 'ai_generated' AND status = 'draft' AND content_cid IS NULL
           AND (author_address = ?1 OR EXISTS (
               SELECT 1 FROM json_each(co_instructors_json) AS member
               WHERE json_extract(member.value, '$.did') = ?2
           ))
         ORDER BY title, id",
        )
        .map_err(|error| error.to_string())?;
    let rows = stmt
        .query_map(params![address, did], |row| {
            Ok(TeachingCourse {
                course_id: row.get(0)?,
                title: row.get(1)?,
                kind: row.get(2)?,
                instructor: instructor.clone(),
            })
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<Result<_, _>>()
        .map_err(|error| error.to_string())
}

fn instructor_course_from_release(
    mut entry: CatalogEntry,
    document: &SignedCourseDocument,
    did: &str,
) -> Option<CatalogEntry> {
    if document.course_id != entry.course_id || document.author_address != entry.author_address {
        return None;
    }
    let owner_did = document.author_did.as_ref().map(|owner| owner.as_str());
    if owner_did != Some(did)
        && !document
            .teaching_roster
            .iter()
            .any(|member| member.did == did)
    {
        return None;
    }
    use crate::domain::people::TeachingRole;
    let owner = document.teaching_roster.first();
    entry.author_did = owner_did.map(str::to_owned);
    entry.author_name = owner.and_then(|member| member.display_name.clone());
    entry.author_username = owner.and_then(|member| member.username.clone());
    entry.co_instructors = document
        .teaching_roster
        .iter()
        .filter(|member| member.role == TeachingRole::CoInstructor)
        .map(|member| member.person())
        .collect();
    Some(entry)
}

fn instructor_course_candidates(
    db: &crate::db::Database,
    did: &str,
) -> Result<Vec<CatalogEntry>, String> {
    let sql = format!(
        "{CATALOG_SELECT}
         WHERE {NOT_STOPPED} AND c.status = 'published' AND c.content_cid = k.content_cid
           AND (c.creator_did = ?1 OR EXISTS (
               SELECT 1 FROM course_staff_lists AS staff WHERE staff.course_id = c.id
           ) OR EXISTS (
               SELECT 1 FROM json_each(c.co_instructors_json) AS member
               WHERE json_extract(member.value, '$.did') = ?1
           ))
         ORDER BY k.published_at DESC, k.course_id"
    );
    let mut stmt = db.conn().prepare(&sql).map_err(|error| error.to_string())?;
    let rows = stmt
        .query_map([did], map_catalog_row)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::{
        get_catalog_entry_db, hydrate_catalog_course_db, instructor_course_candidates,
        instructor_course_from_release, search_catalog_db, CatalogHydrateRow,
    };
    use crate::db::Database;
    use crate::domain::course_document::{DocumentChapter, DocumentElement, SignedCourseDocument};
    use rusqlite::params;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn insert_catalog_entry(db: &Database, course_id: &str, title: &str, author: &str, tags: &str) {
        db.conn()
            .execute(
                "INSERT INTO catalog (course_id, title, author_address, content_cid, tags, version, published_at, signature) \
                 VALUES (?1, ?2, ?3, 'cid123', ?4, 1, datetime('now'), 'sig_placeholder')",
                params![course_id, title, author, tags],
            )
            .unwrap();
    }

    #[test]
    fn a_stopped_course_takes_no_place_in_the_results() {
        let db = test_db();
        insert_catalog_entry(&db, "c1", "Sorting one", "author", "[]");
        insert_catalog_entry(&db, "c2", "Sorting two", "author", "[]");
        for stopped in ["c1", "c2"] {
            db.conn()
                .execute_batch(&format!(
                    "DELETE FROM council_course_stops;
                     INSERT INTO council_course_stops (course_id) VALUES ('{stopped}');"
                ))
                .unwrap();
            let found = search_catalog_db(&db, Some("Sorting".into()), None, Some(1)).unwrap();
            assert_eq!(found.len(), 1);
            assert_ne!(found[0].course_id, stopped);
        }
    }

    #[test]
    fn catalog_search_by_title() {
        let db = test_db();
        insert_catalog_entry(&db, "c1", "Intro to Rust", "author1", "[\"rust\"]");
        insert_catalog_entry(&db, "c2", "Advanced Python", "author2", "[\"python\"]");
        let ids: Vec<String> = search_catalog_db(&db, Some("Rust".into()), None, None)
            .unwrap()
            .into_iter()
            .map(|entry| entry.course_id)
            .collect();
        assert_eq!(ids, vec!["c1"]);
    }

    #[test]
    fn catalog_search_by_author() {
        let db = test_db();
        insert_catalog_entry(&db, "c1", "Course 1", "author1", "[]");
        insert_catalog_entry(&db, "c2", "Course 2", "author2", "[]");
        insert_catalog_entry(&db, "c3", "Course 3", "author1", "[]");

        let entries = search_catalog_db(&db, None, Some("author1".into()), None).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|entry| entry.author_address == "author1"));
    }

    #[test]
    fn catalog_entry_not_found() {
        let db = test_db();
        assert!(get_catalog_entry_db(&db, "nonexistent").unwrap().is_none());
    }

    #[test]
    fn catalog_limit_respected() {
        let db = test_db();
        for i in 0..10 {
            insert_catalog_entry(&db, &format!("c{i}"), &format!("Course {i}"), "auth", "[]");
        }

        let entries = search_catalog_db(&db, None, None, Some(3)).unwrap();
        assert_eq!(entries.len(), 3);
    }

    fn hydrate_fixture() -> (CatalogHydrateRow, SignedCourseDocument) {
        let row = CatalogHydrateRow {
            course_id: "course-hydrate".into(),
            author_address: "author-hydrate".into(),
            content_cid: "cid-hydrate".into(),
            version: 1,
        };
        let document = SignedCourseDocument {
            version: 1,
            course_id: row.course_id.clone(),
            author_address: row.author_address.clone(),
            author_did: None,
            author_did_document: None,
            title: "Hydrated course".into(),
            description: None,
            thumbnail_hash: None,
            tags: vec!["test".into()],
            skill_ids: vec!["skill-test".into()],
            chapters: vec![DocumentChapter {
                id: "chapter-hydrate".into(),
                position: 0,
                title: "Chapter".into(),
                description: None,
                elements: vec![DocumentElement {
                    id: "element-hydrate".into(),
                    position: 0,
                    title: "Element".into(),
                    element_type: "text".into(),
                    content_hash: Some("element-cid".into()),
                    duration_seconds: None,
                    plugin: None,
                    plugin_config_cid: None,
                    video_chapters: vec![],
                    sources: vec![],
                    made_with: vec![],
                    practice: false,
                    captions: vec![],
                }],
            }],
            created_at: 1,
            updated_at: 1,
            kind: "course".into(),
            completion_policy: None,
            tutor_policy: Default::default(),
            teaching_roster: vec![],
            licence: None,
            fingerprint_hash: None,
            signature: "verified-before-persistence".into(),
            public_key: "verified-before-persistence".into(),
        };

        (row, document)
    }

    #[test]
    fn instructor_profile_uses_the_published_roster_and_requires_a_catalog_release() {
        use crate::crypto::did::Did;
        use crate::domain::people::{NameSnapshot, TeachingRole, TeachingRosterMember};

        let db = test_db();
        let (row, mut doc) = hydrate_fixture();
        let owner = "did:peer:4owner";
        let co_instructor = "did:peer:4co";
        let unpublished_staff = "did:peer:4unpublished";
        doc.author_did = Some(Did(owner.into()));
        doc.teaching_roster = vec![
            TeachingRosterMember::new(
                owner,
                TeachingRole::Owner,
                NameSnapshot::sanitized(Some("Published teacher"), None),
            ),
            TeachingRosterMember::new(
                co_instructor,
                TeachingRole::CoInstructor,
                NameSnapshot::sanitized(Some("Published co-instructor"), None),
            ),
        ];
        hydrate_catalog_course_db(db.conn(), &row, &doc).unwrap();
        assert!(instructor_course_candidates(&db, co_instructor)
            .unwrap()
            .is_empty());

        db.conn()
            .execute(
                "INSERT INTO catalog (course_id, title, author_address, content_cid, version, published_at, signature)
                 VALUES (?1, 'Public title', ?2, ?3, ?4, datetime('now'), 'fixture')",
                params![row.course_id, row.author_address, row.content_cid, row.version],
            )
            .unwrap();

        let mut entries = instructor_course_candidates(&db, co_instructor).unwrap();
        let entry = entries.pop().unwrap();
        assert_eq!(entry.title, "Public title");
        let mut local_edit = entry.clone();
        local_edit.author_name = Some("Local name".into());
        local_edit.co_instructors[0].did = Some(unpublished_staff.into());
        assert!(
            instructor_course_from_release(local_edit.clone(), &doc, unpublished_staff).is_none()
        );
        let public = instructor_course_from_release(local_edit, &doc, co_instructor).unwrap();
        assert_eq!(public.author_name.as_deref(), Some("Published teacher"));
        assert_eq!(public.author_username, None);
        assert_eq!(public.co_instructors[0].did.as_deref(), Some(co_instructor));

        db.conn()
            .execute(
                "UPDATE courses SET status = 'draft' WHERE id = ?1",
                [row.course_id],
            )
            .unwrap();
        assert!(instructor_course_candidates(&db, owner).unwrap().is_empty());
    }

    #[tokio::test]
    async fn developer_tutorial_credits_resolve_through_profile_scoped_ipc() {
        use crate::commands::dev_seed_people::install_tutorial;
        use serde_json::json;
        use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets};

        if !crate::commands::dev_seeds::enabled() {
            return;
        }

        let directory = tempfile::tempdir().unwrap();
        let state = crate::profile::lifecycle_tests::state_in(directory.path());
        let db = test_db();
        crate::db::bundled::install_foundation(db.conn()).unwrap();
        db.conn().execute(
            "INSERT INTO local_identity (id, stake_address, payment_address) VALUES (1, 'test-stake', 'test-payment')",
            [],
        ).unwrap();
        install_tutorial(db.conn(), "async-await", "seed-tutorial").unwrap();
        install_tutorial(db.conn(), "async-await", "private-tutorial").unwrap();
        db.conn()
            .execute(
                "UPDATE courses SET provenance = 'user' WHERE id = 'private-tutorial'",
                [],
            )
            .unwrap();
        *state.db.lock().unwrap() = Some(db);

        state
            .profile_operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .unwrap();
        let session = state.profile_operations.session().unwrap();
        let state =
            std::sync::Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique app state"));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![super::list_instructor_courses])
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();

        for (key, expected_name, expected_username) in [
            ("ravi", None, "ravi_k"),
            ("mateo", Some("Mateo Álvarez"), "mateo_alvarez"),
        ] {
            let did = format!("did:example:alexandria-dev-seed-{key}");
            let body = json!({"did": did});
            let webview = webview.clone();
            let mut headers = tauri::http::HeaderMap::new();
            headers.insert(
                "x-alexandria-profile-session",
                session.as_str().parse().unwrap(),
            );
            let result = tokio::task::spawn_blocking(move || {
                get_ipc_response(
                    &webview,
                    tauri::webview::InvokeRequest {
                        cmd: "list_instructor_courses".into(),
                        callback: tauri::ipc::CallbackFn(0),
                        error: tauri::ipc::CallbackFn(1),
                        url: if cfg!(any(target_os = "windows", target_os = "android")) {
                            "http://tauri.localhost"
                        } else {
                            "tauri://localhost"
                        }
                        .parse()
                        .unwrap(),
                        body: tauri::ipc::InvokeBody::Json(body),
                        headers,
                        invoke_key: tauri::test::INVOKE_KEY.to_string(),
                    },
                )
                .unwrap()
                .deserialize::<serde_json::Value>()
                .unwrap()
            })
            .await
            .unwrap();

            let courses = result.as_array().unwrap();
            assert_eq!(courses.len(), 1);
            assert_eq!(courses[0]["course_id"], "seed-tutorial");
            assert_eq!(courses[0]["kind"], "tutorial");
            assert_eq!(
                courses[0]["instructor"],
                json!({
                    "did": did, "display_name": expected_name, "username": expected_username,
                })
            );
        }
    }

    #[test]
    fn every_hydrated_plugin_lesson_keeps_its_name_and_minimum_version() {
        let db = test_db();
        let (row, mut doc) = hydrate_fixture();
        let named = |slug| {
            let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
                .iter()
                .find(|b| b.slug == slug)
                .unwrap();
            crate::plugins::builtins::bundle_ref(bundle).unwrap()
        };
        let (workout, editor) = (named("workout-assist"), named("editor-javascript"));
        let element = &mut doc.chapters[0].elements[0];
        element.element_type = "plugin".into();
        element.plugin = Some(workout.clone());
        let mut graded = element.clone();
        graded.id = "graded".into();
        graded.content_hash = None;
        graded.plugin = Some(editor.clone());
        let mut text = element.clone();
        text.id = "text".into();
        text.element_type = "text".into();
        doc.chapters[0].elements.extend([graded, text]);
        hydrate_catalog_course_db(db.conn(), &row, &doc).unwrap();

        let saved = |id: &str| -> (Option<String>, Option<String>, Option<String>) {
            db.conn()
                .query_row(
                    "SELECT plugin_id, plugin_min_version, content_cid FROM course_elements WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
        };
        assert_eq!(
            saved("element-hydrate"),
            (
                Some(workout.plugin_id),
                Some(workout.min_version),
                Some("element-cid".into())
            )
        );
        assert_eq!(
            saved("graded"),
            (Some(editor.plugin_id), Some(editor.min_version), None)
        );
        let (text_plugin, _, _) = saved("text");
        assert!(text_plugin.is_none(), "only plugin elements bind a plugin");
    }

    #[test]
    fn hydrate_course_rolls_back_when_an_element_fails() {
        let db = test_db();
        db.conn()
            .execute_batch(
                "CREATE TRIGGER reject_hydrated_element
                 BEFORE INSERT ON course_elements
                 BEGIN
                     SELECT RAISE(ABORT, 'injected element failure');
                 END;",
            )
            .unwrap();
        let (row, document) = hydrate_fixture();
        let error = hydrate_catalog_course_db(db.conn(), &row, &document).unwrap_err();
        assert!(error.contains("injected element failure"), "got: {error}");
        for table in ["courses", "course_chapters", "course_elements"] {
            let count: i64 = db
                .conn()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |result| {
                    result.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table} must roll back as one hydration unit");
        }
    }

    #[test]
    fn arrival_rechecks_local_drafts_and_versions_before_writing() {
        let db = test_db();
        let (row, doc) = hydrate_fixture();
        insert_catalog_entry(&db, &row.course_id, "Public", &row.author_address, "[]");
        let pending = || super::pending_courses(&db, Some(&row.course_id), 1).unwrap();
        assert_eq!(pending().len(), 1);
        hydrate_catalog_course_db(db.conn(), &row, &doc).unwrap();
        db.conn()
            .execute("UPDATE catalog SET version = 5", [])
            .unwrap();
        db.conn()
            .execute("UPDATE courses SET version = 4, status = 'draft'", [])
            .unwrap();
        assert!(pending().is_empty());
        db.conn()
            .execute("UPDATE courses SET status = 'published'", [])
            .unwrap();
        assert_eq!(pending().len(), 1);
        db.conn()
            .execute("UPDATE courses SET version = 6", [])
            .unwrap();
        assert!(pending().is_empty());
    }

    /// The signed roster's names reach the course row and the catalog entry
    /// cards and search read from.
    #[test]
    fn hydrating_a_course_stores_its_team_names() {
        use crate::domain::people::{NameSnapshot, TeachingRole, TeachingRosterMember};
        let db = test_db();
        let did = |seed: u8| {
            crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[seed; 32]))
        };
        let (row, mut document) = hydrate_fixture();
        document.author_did = Some(did(7));
        document.teaching_roster = vec![
            TeachingRosterMember::new(
                did(7).as_str(),
                TeachingRole::Owner,
                NameSnapshot::sanitized(Some("Asha Rao"), Some("asha")),
            ),
            TeachingRosterMember::new(
                did(8).as_str(),
                TeachingRole::CoInstructor,
                NameSnapshot::sanitized(None, Some("tom")),
            ),
        ];
        insert_catalog_entry(
            &db,
            &row.course_id,
            "Hydrated course",
            &row.author_address,
            "[]",
        );
        hydrate_catalog_course_db(db.conn(), &row, &document).unwrap();

        let entry = get_catalog_entry_db(&db, &row.course_id).unwrap().unwrap();
        assert_eq!(entry.author_did.as_deref(), Some(did(7).as_str()));
        assert_eq!(entry.author_name.as_deref(), Some("Asha Rao"));
        assert_eq!(entry.author_username.as_deref(), Some("asha"));
        assert_eq!(entry.co_instructors.len(), 1);
        assert_eq!(
            entry.co_instructors[0].did.as_deref(),
            Some(did(8).as_str())
        );
        assert_eq!(entry.co_instructors[0].username.as_deref(), Some("tom"));

        // A later release without a co-instructor drops them from the card.
        document.teaching_roster.truncate(1);
        hydrate_catalog_course_db(db.conn(), &row, &document).unwrap();
        let entry = search_catalog_db(&db, None, None, None).unwrap().remove(0);
        assert!(entry.co_instructors.is_empty());
        assert_eq!(entry.author_name.as_deref(), Some("Asha Rao"));
    }

    /// Learning records anchor activity identifiers to the DID that created
    /// the course, so hydration keeps it, and keeps the first one it saw.
    #[test]
    fn hydrating_a_course_keeps_the_did_that_created_it() {
        let db = test_db();
        let row = CatalogHydrateRow {
            course_id: "course-creator".into(),
            author_address: "author-creator".into(),
            content_cid: "cid-creator".into(),
            version: 1,
        };
        let did = |seed: u8| {
            crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[seed; 32]))
        };
        let document = |author: u8| SignedCourseDocument {
            version: 2,
            course_id: row.course_id.clone(),
            author_address: row.author_address.clone(),
            author_did: Some(did(author)),
            author_did_document: None,
            title: "Hydrated course".into(),
            description: None,
            thumbnail_hash: None,
            tags: vec![],
            skill_ids: vec![],
            chapters: vec![],
            created_at: 1,
            updated_at: 1,
            kind: "course".into(),
            completion_policy: None,
            tutor_policy: Default::default(),
            teaching_roster: vec![],
            licence: None,
            fingerprint_hash: None,
            signature: "verified-before-persistence".into(),
            public_key: "verified-before-persistence".into(),
        };
        let creator = || -> Option<String> {
            db.conn()
                .query_row(
                    "SELECT creator_did FROM courses WHERE id = 'course-creator'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };

        hydrate_catalog_course_db(db.conn(), &row, &document(1)).unwrap();
        assert_eq!(creator().as_deref(), Some(did(1).as_str()));
        hydrate_catalog_course_db(db.conn(), &row, &document(2)).unwrap();
        assert_eq!(creator().as_deref(), Some(did(1).as_str()));
    }
}

/// Get a single catalog entry by course_id.
#[tauri::command]
pub async fn get_catalog_entry(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<Option<CatalogEntry>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "catalog.get",
            move |db| get_catalog_entry_db(db, &course_id),
        )
        .await
}

fn get_catalog_entry_db(
    db: &crate::db::Database,
    course_id: &str,
) -> Result<Option<CatalogEntry>, String> {
    let result = db.conn().query_row(
        &format!("{CATALOG_SELECT} WHERE k.course_id = ?1"),
        params![course_id],
        map_catalog_row,
    );
    match result {
        Ok(entry) => Ok(Some(entry)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Catalog rows with the team named by the course document, once this device
/// has verified and stored it.
/// Courses a followed council ruled were copied are left out.
const NOT_STOPPED: &str = "k.course_id NOT IN (SELECT course_id FROM council_stopped_courses)";

const CATALOG_SELECT: &str = "SELECT k.course_id, k.title, k.description, k.author_address, \
     k.content_cid, k.thumbnail_cid, k.tags, k.skill_ids, k.version, k.published_at, \
     k.received_at, k.pinned, k.on_chain_tx, k.kind, c.creator_did, c.author_name, \
     c.author_username, c.co_instructors_json \
     FROM catalog k LEFT JOIN courses c ON c.id = k.course_id";

fn map_catalog_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CatalogEntry> {
    let json = |index: usize| -> rusqlite::Result<Option<String>> { row.get(index) };
    Ok(CatalogEntry {
        course_id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        author_address: row.get(3)?,
        content_cid: row.get(4)?,
        thumbnail_cid: row.get(5)?,
        tags: json(6)?.and_then(|json| serde_json::from_str(&json).ok()),
        skill_ids: json(7)?.and_then(|json| serde_json::from_str(&json).ok()),
        version: row.get(8)?,
        published_at: row.get(9)?,
        received_at: row.get(10)?,
        pinned: row.get::<_, i64>(11)? != 0,
        on_chain_tx: row.get(12)?,
        kind: row
            .get::<_, Option<String>>(13)?
            .unwrap_or_else(|| "course".into()),
        author_did: row.get(14)?,
        author_name: row.get(15)?,
        author_username: row.get(16)?,
        co_instructors: json(17)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
    })
}

#[derive(Debug, PartialEq)]
pub(crate) struct CatalogHydrateRow {
    pub(crate) course_id: String,
    pub(crate) author_address: String,
    pub(crate) content_cid: String,
    pub(crate) version: i64,
}

fn pending_courses(
    db: &crate::db::Database,
    course_id: Option<&str>,
    max: usize,
) -> Result<Vec<CatalogHydrateRow>, String> {
    let mut stmt = db
                    .conn()
                    .prepare(
                        "SELECT course_id, author_address, content_cid, version \
                         FROM catalog WHERE (?2 IS NULL OR course_id = ?2) \
                         AND NOT EXISTS (SELECT 1 FROM courses c WHERE c.id = catalog.course_id \
                            AND (c.author_address <> catalog.author_address OR c.status = 'draft' \
                            OR c.version > catalog.version OR (c.content_cid = catalog.content_cid AND c.version = catalog.version))) \
                         ORDER BY version DESC, published_at DESC LIMIT ?1",
                    )
                    .map_err(|e| e.to_string())?;
    let mapped = stmt
        .query_map(params![max as i64, course_id], |row| {
            Ok(CatalogHydrateRow {
                course_id: row.get(0)?,
                author_address: row.get(1)?,
                content_cid: row.get(2)?,
                version: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    mapped
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// Hydrate local course/chapter/element tables from catalog announcements.
///
/// This command turns public catalog metadata into local, queryable course
/// rows by resolving each catalog `content_cid` as a signed course document,
/// verifying it, and upserting the full structure.
///
/// Returns number of courses successfully hydrated.
#[tauri::command]
pub async fn hydrate_catalog_courses(
    state: State<'_, AppState>,
    limit: Option<u32>,
    course_id: Option<String>,
) -> Result<u32, String> {
    let targeted = course_id.is_some();
    if !targeted {
        if let Err(e) = collect_shared_courses(&state).await {
            log::warn!("courses from this device's other profiles skipped: {e}");
        }
    }
    let max = limit.unwrap_or(200).min(500) as usize;
    let rows: Vec<CatalogHydrateRow> = state
        .db_executor
        .execute(
            DatabaseWorkload::Background,
            state.profile_lease(),
            "catalog.hydrate-list",
            move |db| pending_courses(db, course_id.as_deref(), max),
        )
        .await?;

    if rows.is_empty() {
        crate::overlap::job::start(&state).await;
        return Ok(0);
    }
    let resolver = {
        let resolver_guard = state.resolver.lock().await;
        resolver_guard
            .as_ref()
            .cloned()
            .ok_or_else(|| "content resolver not initialized".to_string())?
    };

    let mut hydrated = 0u32;

    for row in rows {
        let Ok(hash) = crate::content_store::content::parse_hash(&row.content_cid) else {
            continue;
        };
        if targeted {
            for _ in 0..24 {
                if !state.profile_lease().is_current() {
                    return Err("profile changed".into());
                }
                if !state.discovery.find_providers(hash).await.is_empty() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        let resolved = match resolver
            .resolve_with_stated_size(
                &row.content_cid,
                Some(content_course::COURSE_DOCUMENT_JSON_LIMITS.max_bytes as u64),
            )
            .await
        {
            Ok(value) => value,
            Err(_) => continue,
        };
        let Ok(signed_doc) = content_course::decode_course_document(&resolved.bytes) else {
            continue;
        };
        if signed_doc.author_address != row.author_address
            || signed_doc.course_id != row.course_id
            || content_course::verify_course_document(&signed_doc).is_err()
        {
            log::warn!("ignoring an invalid catalog document");
            continue;
        }

        if state
            .db_executor
            .execute(
                DatabaseWorkload::Background,
                state.profile_lease(),
                "catalog.hydrate-course",
                move |db| {
                    if pending_courses(db, Some(&row.course_id), 1)?.first() != Some(&row) {
                        return Ok(false);
                    }
                    hydrate_catalog_course_db(db.conn(), &row, &signed_doc)?;
                    Ok(true)
                },
            )
            .await?
        {
            hydrated += 1;
        }
    }

    crate::overlap::job::start(&state).await;
    Ok(hydrated)
}

/// Add the courses this device's other profiles published to the catalog.
async fn collect_shared_courses(state: &State<'_, AppState>) -> Result<(), String> {
    let known = state
        .db_executor
        .execute(
            DatabaseWorkload::Background,
            state.profile_lease(),
            "catalog.shared-known",
            |db| {
                let mut stmt = db
                    .conn()
                    .prepare("SELECT signature FROM catalog")
                    .map_err(|e| e.to_string())?;
                let known = stmt
                    .query_map([], |r| r.get(0))
                    .and_then(|rows| rows.collect())
                    .map_err(|e| e.to_string());
                known
            },
        )
        .await?;
    let found = crate::council::courses::collect(&state.app_data_dir, &state.content_node, &known)
        .await
        .map_err(|e| e.to_string())?;
    if found.is_empty() {
        return Ok(());
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Background,
            state.profile_lease(),
            "catalog.shared-courses",
            move |db| {
                for message in &found {
                    crate::p2p::catalog::handle_catalog_message(db, message)?;
                }
                Ok(())
            },
        )
        .await
}

pub(crate) fn hydrate_catalog_course_db(
    conn: &rusqlite::Connection,
    row: &CatalogHydrateRow,
    signed_doc: &SignedCourseDocument,
) -> Result<(), String> {
    crate::db::with_transaction(conn, || {
        let tags_json = serde_json::to_string(&signed_doc.tags).map_err(|e| e.to_string())?;
        let skill_ids_json =
            serde_json::to_string(&signed_doc.skill_ids).map_err(|e| e.to_string())?;
        let completion_policy_json = signed_doc
            .completion_policy
            .as_ref()
            .map(serde_json_canonicalizer::to_string)
            .transpose()
            .map_err(|error| error.to_string())?;

        // The signed roster names the team. A document without one still
        // names nobody else, so the previous names are cleared with it.
        let owner = signed_doc.teaching_roster.first();
        conn.execute(
            "INSERT INTO courses (id, title, description, author_address, content_cid, thumbnail_cid, tags, skill_ids, version, course_document_version, completion_policy_json, creator_did, kind, author_name, author_username, licence, fingerprint_cid, status, published_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, 'published', datetime('now'), datetime('now')) \
             ON CONFLICT(id) DO UPDATE SET \
             creator_did = COALESCE(courses.creator_did, excluded.creator_did), \
             author_name = excluded.author_name, author_username = excluded.author_username, \
             title = excluded.title, description = excluded.description, kind = excluded.kind, \
             author_address = excluded.author_address, content_cid = excluded.content_cid, \
             thumbnail_cid = excluded.thumbnail_cid, tags = excluded.tags, \
             skill_ids = excluded.skill_ids, version = excluded.version, \
             course_document_version = excluded.course_document_version, \
             completion_policy_json = excluded.completion_policy_json, licence = excluded.licence, \
             fingerprint_cid = excluded.fingerprint_cid, \
             status = 'published', published_at = datetime('now'), updated_at = datetime('now')",
            params![
                signed_doc.course_id,
                signed_doc.title,
                signed_doc.description,
                signed_doc.author_address,
                row.content_cid,
                signed_doc.thumbnail_hash,
                tags_json,
                skill_ids_json,
                row.version,
                i64::from(signed_doc.version),
                completion_policy_json,
                signed_doc.author_did.as_ref().map(|did| did.as_str()),
                signed_doc.kind,
                owner.and_then(|owner| owner.display_name.as_deref()),
                owner.and_then(|owner| owner.username.as_deref()),
                signed_doc.licence.map(Licence::as_str),
                signed_doc.fingerprint_hash,
            ],
        )
        .map_err(|e| format!("upsert course failed: {e}"))?;
        crate::course_staff::store_co_instructors(
            conn,
            &signed_doc.course_id,
            &signed_doc.teaching_roster,
        )
        .map_err(|e| format!("store course team failed: {e}"))?;

        alexandria_studio::store::write_tutor_policy(
            conn,
            &signed_doc.course_id,
            &signed_doc.tutor_policy,
        )
        .map_err(|e| format!("save tutor policy failed: {e}"))?;

        let mut chapters = std::collections::BTreeSet::new();
        let mut elements = std::collections::BTreeSet::new();
        for chapter in &signed_doc.chapters {
            if !chapters.insert(&chapter.id) {
                return Err("duplicate chapter in course document".into());
            }
            let updated = conn.execute(
                "INSERT INTO course_chapters (id, course_id, title, description, position) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, description=excluded.description,
                     position=excluded.position WHERE course_chapters.course_id=excluded.course_id",
                params![
                    chapter.id,
                    signed_doc.course_id,
                    chapter.title,
                    chapter.description,
                    chapter.position,
                ],
            )
            .map_err(|e| format!("insert chapter failed: {e}"))?;
            if updated == 0 {
                return Err("chapter belongs to another course".into());
            }

            for element in &chapter.elements {
                if !elements.insert(&element.id) {
                    return Err("duplicate element in course document".into());
                }
                // A plugin lesson stores the name and minimum version the
                // signed document carries, so enrolling installs the plugin
                // and the lesson resolves like one authored here. Its public
                // configuration (`content_hash`) reaches the plugin only when
                // the resolved manifest has a visual editor (`PluginHost`).
                let binding = element
                    .plugin
                    .as_ref()
                    .filter(|_| element.element_type == "plugin");
                let plugin_config_cid = element
                    .plugin_config_cid
                    .as_deref()
                    .filter(|_| element.element_type == "plugin");
                let updated = conn.execute(
                    "INSERT INTO course_elements (id, chapter_id, title, element_type, content_cid, position, duration_seconds, plugin_id, plugin_min_version, plugin_config_cid, sources_json, made_with_json, practice, captions_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?12, ?13, ?14, ?15)
                     ON CONFLICT(id) DO UPDATE SET chapter_id=excluded.chapter_id, title=excluded.title,
                         element_type=excluded.element_type, content_cid=excluded.content_cid, position=excluded.position,
                         duration_seconds=excluded.duration_seconds, plugin_id=excluded.plugin_id,
                         plugin_min_version=excluded.plugin_min_version, plugin_config_cid=excluded.plugin_config_cid,
                         sources_json=excluded.sources_json, made_with_json=excluded.made_with_json, practice=excluded.practice, captions_json=excluded.captions_json,
                         content_inline=NULL
                     WHERE course_elements.chapter_id IN (SELECT id FROM course_chapters WHERE course_id=?11)",
                    params![
                        element.id,
                        chapter.id,
                        element.title,
                        element.element_type,
                        element.content_hash,
                        element.position,
                        element.duration_seconds,
                        binding.as_ref().map(|b| &b.plugin_id),
                        binding.as_ref().map(|b| &b.min_version),
                        plugin_config_cid,
                        signed_doc.course_id,
                        sources_to_json(&element.sources)?,
                        alexandria_studio::credit::to_json(&element.made_with).map_err(|e| e.to_string())?,
                        element.practice,
                        alexandria_studio::captions::to_json(&element.captions).map_err(|e| e.to_string())?,
                    ],
                )
                .map_err(|e| format!("insert element failed: {e}"))?;
                if updated == 0 {
                    return Err("element belongs to another course".into());
                }
            }
        }
        // Update retained rows in place so frozen attempts and progress keep their
        // foreign keys when a catalog release changes the rubric or the outline.
        conn.execute(
            "DELETE FROM course_elements WHERE chapter_id IN (SELECT id FROM course_chapters WHERE course_id=?1)
             AND id NOT IN (SELECT value FROM json_each(?2))",
            params![signed_doc.course_id, serde_json::to_string(&elements).map_err(|e| e.to_string())?],
        ).map_err(|e| format!("clear removed elements failed: {e}"))?;
        conn.execute(
            "DELETE FROM course_chapters WHERE course_id=?1 AND id NOT IN (SELECT value FROM json_each(?2))",
            params![signed_doc.course_id, serde_json::to_string(&chapters).map_err(|e| e.to_string())?],
        ).map_err(|e| format!("clear removed chapters failed: {e}"))?;
        Ok(())
    })
}
