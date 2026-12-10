//! Each test webview dispatches the same Tauri commands as an unlocked app.
//! Only bootstrap (wallet, installed screens, catalog discovery and explicit
//! peer addresses) is supplied here. No attempt, inbox or grade is seeded.
use app_lib::commands::{
    catalog, chapters, content as content_commands, course_staff, courses, elements, enrollment,
    instructor, plugins,
};
use app_lib::content_store::{content, fetch, http::HttpClient, resolver::ContentResolver};
use app_lib::crypto::{keystore::Keystore, wallet};
use app_lib::db::Database;
use app_lib::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID;
use app_lib::p2p::network::{derive_libp2p_keypair, start_review_loopback_node};
use app_lib::plugins::{builtins, files::DeviceStore, manifest, registry};
use app_lib::profile::{fixture, Avatar};
use app_lib::AppState;
use ed25519_dalek::SigningKey;
use rusqlite::params;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::Manager;
use tempfile::TempDir;

pub struct Actor {
    app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
    session: String,
    key: SigningKey,
    hybrid_key: alexandria_verify::vc::sign::HybridSigningKey,
    pub did: String,
    pub plugin: String,
    root: Arc<TempDir>,
}

impl Actor {
    async fn new(name: &str) -> Self {
        let root = Arc::new(TempDir::new().unwrap());
        let state = fixture::state_in(root.path());
        let paths = state
            .profile_manager
            .create(name, Avatar::default())
            .unwrap();
        let vault = Keystore::create(&paths.vault_dir, "fixture-passphrase").unwrap();
        let wallet = wallet::generate_wallet().unwrap();
        vault.store_mnemonic(&wallet.mnemonic).unwrap();
        let db = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).unwrap();
        db.run_migrations().unwrap();
        let did = wallet.did.0.clone();
        app_lib::crypto::key_registry::store_did_document(db.conn(), wallet.did_long.as_str())
            .unwrap();
        db.conn().execute(
            "INSERT INTO local_identity(id,stake_address,payment_address,display_name) VALUES(1,?1,?2,?3)",
            params![wallet.stake_address, wallet.payment_address, name],
        ).unwrap();
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings(key,value) VALUES('identity.local_did',?1)",
                [&did],
            )
            .unwrap();
        if name == "Author" {
            db.conn().execute("UPDATE local_identity SET account_roles='[\"learner\",\"instructor\"]' WHERE id=1",[]).unwrap();
        }
        let bundle = builtins::find_bundle_by_id(IRL_REVIEW_PLUGIN_ID).unwrap();
        let manifest = manifest::parse_and_validate(bundle.manifest_json).unwrap();
        let store = DeviceStore::open(root.path()).unwrap();
        for file in registry::builtin_screen_files(&manifest) {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../plugins/builtin")
                .join(&file.slug)
                .join(&file.path);
            std::fs::copy(path, store.path_of(&file.blake3)).unwrap();
        }
        let plugin = registry::install_builtin(&db, &paths.plugins_dir, &store, bundle)
            .unwrap()
            .plugin_cid;
        drop(db);
        drop(vault);
        Self::open(root, paths, plugin).await
    }

    async fn open(
        root: Arc<TempDir>,
        paths: app_lib::profile::ProfilePaths,
        plugin: String,
    ) -> Self {
        let state = fixture::state_in(root.path());
        let vault = Keystore::open(&paths.vault_dir, "fixture-passphrase").unwrap();
        let wallet = wallet::wallet_from_mnemonic(&vault.retrieve_mnemonic().unwrap()).unwrap();
        let did = wallet.did.0.clone();
        let db = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).unwrap();
        app_lib::crypto::key_registry::store_did_document(db.conn(), wallet.did_long.as_str())
            .unwrap();
        state
            .content_node
            .set_data_dir(paths.iroh_dir.clone())
            .await
            .unwrap();
        *state.db.lock().unwrap() = Some(db);
        state
            .content_node
            .start_on_loopback_for_test()
            .await
            .unwrap();
        state
            .content_node
            .set_content_key(vault.derive_content_key())
            .await;
        *state.resolver.lock().await = Some(ContentResolver::new(
            state.content_node.clone(),
            HttpClient::with_defaults().unwrap(),
            state.db.clone(),
        ));
        *state.keystore.lock().await = Some(vault);
        let session = fixture::activate(&state, paths).await;
        let app = mock_builder()
            .manage(Arc::try_unwrap(state).unwrap_or_else(|_| panic!("shared state")))
            .invoke_handler(tauri::generate_handler![
                app_lib::commands::studio::studio_get_course,
                app_lib::commands::studio::studio_save_course,
                app_lib::commands::studio::studio_list_drafts,
                app_lib::commands::studio::studio_list_lesson_feedback,
                app_lib::commands::identity::get_account_status,
                app_lib::commands::identity::get_profile,
                app_lib::commands::identity::get_wallet_info,
                app_lib::commands::completion::get_course_completion_status,
                app_lib::commands::taxonomy::list_element_skill_tags,
                courses::get_course_completion_policy,
                plugins::course_required_plugins,
                plugins::plugin_list,
                plugins::plugin_list_available,
                plugins::plugin_capability_summary,
                plugins::plugin_get_settings,
                enrollment::update_progress,
                courses::create_course,
                courses::get_course,
                courses::list_courses,
                courses::publish_course,
                chapters::create_chapter,
                chapters::list_chapters,
                elements::create_element,
                elements::update_element,
                elements::list_elements,
                content_commands::content_add,
                content_commands::content_get_text,
                content_commands::content_resolve_text,
                catalog::hydrate_catalog_courses,
                enrollment::enroll,
                enrollment::list_enrollments,
                enrollment::get_progress,
                enrollment::resume_lesson,
                enrollment::record_last_lesson,
                course_staff::course_staff_set_member,
                course_staff::course_staff_my_capabilities,
                course_staff::course_staff_list_my_courses,
                course_staff::course_staff_get_list,
                instructor::instructor_inbox,
                instructor::instructor_overview,
                plugins::irl_record_preview_step,
                plugins::irl_get_preview_receipt,
                plugins::irl_start_attempt,
                plugins::irl_enrolled_config_cid,
                plugins::irl_save_evidence,
                plugins::irl_read_attachment,
                plugins::irl_attempt_history,
                plugins::irl_list_my_submissions,
                plugins::irl_staff_review,
                plugins::irl_review_attachment,
                plugins::irl_review_decide,
                plugins::plugin_resolve,
                plugins::plugin_get_manifest,
                plugins::plugin_list_permissions
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        Self {
            app,
            window,
            session,
            key: wallet.signing_key.clone(),
            hybrid_key: wallet.hybrid_signing_key(),
            did,
            plugin,
            root,
        }
    }
    pub fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state()
    }
    pub async fn invoke(&self, name: &str, args: Value) -> Result<Value, Value> {
        let window = self.window.clone();
        let cmd = name.to_string();
        let mut headers = tauri::http::HeaderMap::new();
        headers.insert(
            "x-alexandria-profile-session",
            self.session.parse().unwrap(),
        );
        tokio::task::spawn_blocking(move || {
            get_ipc_response(
                &window,
                tauri::webview::InvokeRequest {
                    cmd,
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: if cfg!(any(target_os = "windows", target_os = "android")) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: tauri::ipc::InvokeBody::Json(args),
                    headers,
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
            .map(|body| body.deserialize().unwrap())
        })
        .await
        .unwrap()
    }
    pub async fn call(&self, name: &str, args: Value) -> Value {
        self.invoke(name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    pub async fn online(&self) {
        let state = self.state();
        let keypair = derive_libp2p_keypair(&self.key.to_bytes(), &[3; 32]).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let node =
            start_review_loopback_node(keypair, tx, state.db.clone(), self.hybrid_key.clone())
                .await
                .unwrap();
        *state.p2p_node.lock().await = Some(node);
    }
    pub async fn dial(&self, other: &Actor) {
        let other_state = other.state();
        let guard = other_state.p2p_node.lock().await;
        let other_node = guard.as_ref().unwrap();
        let addr = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(addr) = other_node
                    .status()
                    .await
                    .unwrap()
                    .listening_addresses
                    .first()
                {
                    break addr.parse().unwrap();
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap();
        let state = self.state();
        let guard = state.p2p_node.lock().await;
        let local = guard.as_ref().unwrap();
        local
            .connect_peer(*other_node.peer_id(), vec![addr])
            .await
            .unwrap();
        let peer = other_node.peer_id().to_string();
        tokio::time::timeout(Duration::from_secs(20), async {
            while !local.connected_peers().await.unwrap().contains(&peer) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
    }
    pub async fn restart(&mut self) {
        let paths = self.state().active_paths().unwrap();
        self.stop().await;
        self.state().db.lock().unwrap().take();
        self.state().keystore.lock().await.take();
        *self = Self::open(self.root.clone(), paths, self.plugin.clone()).await;
    }
    pub async fn import(&self, author: &Actor, course: &Course) {
        let target = self.state();
        let source = author.state();
        let endpoint = source.content_node.endpoint().await.unwrap();
        let socket = endpoint
            .bound_sockets()
            .into_iter()
            .find(|s| s.is_ipv4() && s.ip().is_loopback())
            .unwrap();
        let address = iroh::EndpointAddr::new(endpoint.id()).with_ip_addr(socket);
        for hash in [&course.release, &course.config_cid] {
            fetch::fetch_from_peer(
                &target.content_node,
                address.clone(),
                content::parse_hash(hash).unwrap(),
                2_000_000,
            )
            .await
            .unwrap();
        }
        // Reproduce discovery of the author's actual catalog entry. Hydration
        // verifies the signed document fetched from the author's content node.
        let (title, author_address, version, published_at, signature) = source.db.lock().unwrap()
            .as_ref().unwrap().conn().query_row(
                "SELECT title,author_address,version,published_at,signature FROM catalog WHERE course_id=?1",
                [&course.id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?, r.get::<_, String>(4)?)),
            ).unwrap();
        target.db.lock().unwrap().as_ref().unwrap().conn().execute(
            "INSERT OR REPLACE INTO catalog(course_id,title,author_address,content_cid,version,published_at,signature)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![course.id, title, author_address, course.release, version, published_at, signature],
        ).unwrap();
        assert_eq!(self.call("hydrate_catalog_courses", json!({})).await, 1);
    }
    pub async fn stop(&self) {
        let state = self.state();
        if let Some(mut node) = state.p2p_node.lock().await.take() {
            node.shutdown().await;
        }
        state.content_node.shutdown().await.unwrap();
    }
}

pub struct Course {
    pub id: String,
    pub element: String,
    pub release: String,
    pub config_cid: String,
    pub config: String,
}
impl Course {
    pub async fn read_publication(&mut self, author: &Actor) {
        let doc = app_lib::content_store::course::resolve_course_document(
            &author.state().content_node,
            &self.release,
        )
        .await
        .unwrap();
        self.config_cid = doc
            .chapters
            .iter()
            .flat_map(|chapter| &chapter.elements)
            .find(|element| element.id == self.element)
            .unwrap()
            .plugin_config_cid
            .clone()
            .unwrap();
        self.config = author
            .call("content_get_text", json!({"hash":self.config_cid}))
            .await
            .as_str()
            .unwrap()
            .to_owned();
    }
}

pub struct Journey {
    pub author: Actor,
    pub ta: Actor,
    pub learner: Actor,
}
impl Journey {
    pub async fn new() -> Self {
        let author = Actor::new("Author").await;
        let learner = Actor::new("Learner").await;
        let ta = Actor::new("TA").await;
        Self {
            author,
            ta,
            learner,
        }
    }
    pub async fn draft(&self) -> Course {
        let a = &self.author;
        let id = a
            .call("create_course", json!({"req":{"title":"Field botany"}}))
            .await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let chapter = a
            .call(
                "create_chapter",
                json!({"courseId":id,"req":{"title":"Root measurements"}}),
            )
            .await;
        let config = json!({
            "prompt": "Identify the root and its units.",
            "accept": "image/png,text/plain",
            "max_attempts": 1,
            "completion_rule": "released_passing",
            "rubric": [{
                "id": "units", "title": "Measurement units", "weight": 1,
                "levels": [{"id": "clear", "label": "Clear units", "score": 1}]
            }]
        })
        .to_string();
        let config_cid = a
            .call("content_add", json!({"data":config.as_bytes()}))
            .await["hash"]
            .as_str()
            .unwrap()
            .to_owned();
        let element = a.call("create_element", json!({
            "chapterId": chapter["id"],
            "req": {
                "title": "Field notes", "element_type": "plugin", "plugin_id": IRL_REVIEW_PLUGIN_ID,
                "plugin_min_version": "0.1.0", "plugin_config_cid": config_cid,
            }
        })).await["id"].as_str().unwrap().to_owned();
        Course {
            id,
            element,
            config,
            config_cid,
            release: String::new(),
        }
    }
    pub async fn publish(&self) -> Course {
        let mut course = self.draft().await;
        let a = &self.author;
        let Course {
            id,
            element,
            config,
            ..
        } = &course;
        assert!(a
            .invoke("publish_course", json!({"courseId":id}))
            .await
            .unwrap_err()
            .as_str()
            .unwrap()
            .contains("irl_preview_required"));
        for role in ["learner", "reviewer"] {
            let receipt = a
                .call(
                    "irl_record_preview_step",
                    json!({"elementId":element,"configJson":config,"role":role}),
                )
                .await;
            assert_eq!(receipt["verified"], role == "reviewer");
        }
        assert_eq!(a.call("list_enrollments", json!({})).await, json!([]));
        assert_eq!(a.call("instructor_inbox", json!({})).await, json!([]));
        let release = a.call("publish_course", json!({"courseId":id})).await["content_hash"]
            .as_str()
            .unwrap()
            .to_owned();
        a.call("course_staff_set_member",json!({
            "courseId":id, "staffDid":self.ta.did, "role":"teaching_assistant", "canReleaseGrades":false
        })).await;
        course.release = release;
        course.read_publication(a).await;
        course
    }
    pub async fn discover(&self, course: &Course) {
        self.ta.import(&self.author, course).await;
        self.learner.import(&self.author, course).await;
    }
    pub async fn enroll(&self, course: &Course) -> Value {
        self.discover(course).await;
        self.learner
            .call("enroll", json!({"courseId":course.id}))
            .await
    }
}
