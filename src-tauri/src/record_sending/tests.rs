//! Host-seam tests: a learner with learning records approves record
//! destinations, the background sender's pass runs, and what comes out is
//! what a small in-process xAPI store received, the destinations' status
//! and the access log.

use std::sync::{Arc, Mutex};

use alexandria_studio::xapi::{
    self, ActivityRef, Interaction, InteractionType, LearningEvent, Outcome, Profile,
};
use chrono::{DateTime, Duration, TimeZone, Utc};
use ed25519_dalek::SigningKey;
use serde_json::Value;

use super::access_log::{self, AccessAction};
use super::destinations;
use super::xapi_stub::XapiStub;
use super::*;
use crate::crypto::hash::entity_id;
use crate::db::Database;
use crate::domain::enrollment::UpdateProgressRequest;
use crate::domain::guardian_approval::{ApprovalAnswer, GuardianAnswer, GuardianRequestStatus};
use crate::domain::record_sending::{
    DestinationAdded, DestinationRequest, IdentifierChoice, NewDestinationRequest,
    RecordDestination,
};
use crate::settings::{registry::keys, SettingsStore};

pub(super) const LEARNER_SEED: u8 = 1;
const CREATOR_SEED: u8 = 9;
/// The identifiers a cmi5 unit is given in place of the learner's.
pub(super) const UNIT_PSEUDONYM: &str = "unit-pseudonym-7f3a";
pub(super) const UNIT_REGISTRATION: &str = "11111111-1111-4111-8111-111111111111";
const UNIT_PACKAGE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
pub(super) const UNIT_OBJECT: &str = "https://example.org/forklift/q1";

pub(super) fn did(seed: u8) -> String {
    crate::crypto::did::test_did(&SigningKey::from_bytes(&[seed; 32]))
        .as_str()
        .to_string()
}

pub(super) fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 9, 0, 0).unwrap()
}

/// A learner enrolled in two courses, with learning records written by the
/// real host functions: a registration in each, and in the first an element
/// launched and completed (which also records course progress).
pub(super) struct Learner {
    pub(super) handle: Arc<Mutex<Option<Database>>>,
    pub(super) db: InboundDatabase,
    pub(super) secret: [u8; 32],
    pub(super) did: String,
    pub(super) course: String,
    pub(super) other_course: String,
    pub(super) video: String,
    pub(super) enrollment: String,
}

impl Learner {
    pub(super) async fn new() -> Self {
        let database = Database::open_in_memory().expect("in-memory db");
        database.run_migrations().expect("migrations");
        let learner_did = did(LEARNER_SEED);
        let course = entity_id(&["course"]);
        let other_course = entity_id(&["other course"]);
        let video = entity_id(&["video"]);
        {
            let conn = database.conn();
            conn.execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, display_name) \
                 VALUES (1, 'stake_test1ulearner', 'addr_test1q', 'Ada')",
                [],
            )
            .unwrap();
            SettingsStore::set(conn, keys::IDENTITY_LOCAL_DID, learner_did.clone()).unwrap();
            crate::crypto::key_registry::store_did_document(
                conn,
                &crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[LEARNER_SEED; 32]))
                    .long_did()
                    .0,
            )
            .unwrap();
            for (id, title, chapter) in [
                (&course, "Warehouse safety", "ch1"),
                (&other_course, "Forklift basics", "ch2"),
            ] {
                conn.execute(
                    "INSERT INTO courses (id, title, author_address, status, content_cid, \
                     course_document_version, creator_did) \
                     VALUES (?1, ?2, 'stake_test1uauthor', 'published', ?3, 2, ?4)",
                    rusqlite::params![id, title, "11".repeat(32), did(CREATOR_SEED)],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO course_chapters (id, course_id, title, position) \
                     VALUES (?1, ?2, 'Chapter', 0)",
                    rusqlite::params![chapter, id],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position) \
                 VALUES (?1, 'ch1', 'Lifting', 'video', 0)",
                [&video],
            )
            .unwrap();
        }
        let enrollment = crate::enrollment::enroll(&database, &course).unwrap().id;
        crate::enrollment::enroll(&database, &other_course).unwrap();
        for status in ["in_progress", "completed"] {
            crate::enrollment::update_progress(
                &database,
                enrollment.clone(),
                UpdateProgressRequest {
                    element_id: video.clone(),
                    status: status.to_string(),
                    score: None,
                    time_spent: None,
                    integrity_session_id: None,
                    integrity_score: None,
                },
            )
            .unwrap();
        }
        let handle = Arc::new(Mutex::new(Some(database)));
        let db = InboundDatabase::detached(handle.clone()).await.unwrap();
        Self {
            handle,
            db,
            secret: [LEARNER_SEED; 32],
            did: learner_did,
            course,
            other_course,
            video,
            enrollment,
        }
    }

    pub(super) fn with_conn<T>(&self, f: impl FnOnce(&rusqlite::Connection) -> T) -> T {
        let guard = self.handle.lock().unwrap();
        f(guard.as_ref().unwrap().conn())
    }

    /// Local ids of the records in `course`, oldest first.
    pub(super) fn record_ids(&self, course: &str) -> Vec<String> {
        self.with_conn(|conn| {
            let mut ids: Vec<String> = crate::learning_records::list(conn)
                .unwrap()
                .into_iter()
                .filter(|r| r.course_id == course)
                .map(|r| r.id)
                .collect();
            ids.reverse();
            ids
        })
    }

    /// A response a package reported, as the package writer stores it.
    pub(super) fn add_interaction_record(&self) -> String {
        self.add_numbered_interaction_record(0)
    }

    /// The `n`th response a package reported in the attempt.
    pub(super) fn add_numbered_interaction_record(&self, n: usize) -> String {
        let activity = ActivityRef::course(did(CREATOR_SEED), &self.course)
            .element(&self.video)
            .package_activity("ab".repeat(32), "lifting")
            .interaction("q1");
        let event = LearningEvent {
            local_id: format!("package|attempt|lifting|interaction|{n}"),
            timestamp: t0(),
            registration: Some("attempt".into()),
            action: xapi::Action::Responded {
                interaction: Interaction::new(activity.clone(), InteractionType::FillIn),
                outcome: Outcome {
                    response: Some("bend the knees".into()),
                    ..Outcome::default()
                },
            },
            profile: Some(Profile::Scorm),
        };
        let json = serde_json::to_string(&event).unwrap();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO learning_records (id, learner_did, kind, verb, course_id, element_id, \
                 registration, activity_id, event_json, bytes, recorded_at) \
                 VALUES (?1, ?2, 'interaction', 'responded', ?3, ?4, 'attempt', ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    event.local_id,
                    self.did,
                    self.course,
                    self.video,
                    activity.iri().unwrap(),
                    json,
                    json.len() as i64,
                    "2026-11-20T09:00:00.000Z"
                ],
            )
            .unwrap();
        });
        event.local_id
    }

    /// A statement a cmi5 unit at the learner's video element wrote on its
    /// own (no cmi5 defined verb), about `object`, in a session with
    /// `status`. It names the learner by the unit's pseudonym and the
    /// unit's registration, as the on-device endpoint stores it. Returns
    /// its id.
    pub(super) fn add_unit_statement(&self, session: &str, status: &str, object: &str) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let statement = serde_json::json!({
            "id": id,
            "actor": { "objectType": "Agent", "account": { "homePage": "https://example.org", "name": UNIT_PSEUDONYM } },
            "verb": { "id": "http://adlnet.gov/expapi/verbs/answered", "display": { "en-US": "answered" } },
            "object": { "id": object, "definition": { "name": { "en-US": "Lift check" }, "extensions": { "https://example.org/x": 1 } } },
            "result": { "response": "bend the knees", "duration": "PT2.125S" },
            "context": {
                "registration": UNIT_REGISTRATION,
                "contextActivities": { "category": { "id": "https://example.org/category" } },
                "extensions": { "https://w3id.org/xapi/cmi5/context/extensions/sessionid": session }
            },
            "timestamp": "2026-11-20T10:00:00.000+01:00",
            "stored": "2026-11-20T09:00:01.000Z",
            "authority": { "objectType": "Agent", "account": { "homePage": "https://example.org", "name": "endpoint" } },
            "version": "1.0.3"
        });
        self.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO packages (hash, standard, title, description_json, archive_bytes, \
                 location, imported_at) VALUES (?1, 'cmi5', 'Forklift', '{}', 1, 'store', '2026-11-20T00:00:00Z')",
                [UNIT_PACKAGE],
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO package_attempts (id, enrollment_id, element_id, package_hash, \
                 attempt_number, status, started_at, updated_at) \
                 VALUES ('attempt-1', ?1, ?2, ?3, 1, 'in_progress', '2026-11-20T00:00:00Z', '2026-11-20T00:00:00Z')",
                rusqlite::params![self.enrollment, self.video, UNIT_PACKAGE],
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO cmi5_sessions (id, attempt_id, activity_id, status, launched_at) \
                 VALUES (?1, 'attempt-1', 'au-1', ?2, '2026-11-20T00:00:00Z')",
                [session, status],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO cmi5_statements (id, attempt_id, session_id, activity_id, verb, statement_json, stored_at) \
                 VALUES (?1, 'attempt-1', ?2, 'au-1', NULL, ?3, '2026-11-20T09:00:01.000Z')",
                rusqlite::params![id, session, statement.to_string()],
            )
            .unwrap();
        });
        id
    }

    /// The activity a unit at the learner's video element is given at
    /// launch: the package activity under the course.
    pub(super) fn unit_activity(&self) -> String {
        ActivityRef::course(did(CREATOR_SEED), &self.course)
            .element(&self.video)
            .package_activity(UNIT_PACKAGE, "au-1")
            .iri()
            .unwrap()
    }

    pub(super) fn end_sessions(&self) {
        self.with_conn(|conn| {
            conn.execute("UPDATE cmi5_sessions SET status = 'terminated'", [])
                .unwrap()
        });
    }

    pub(super) fn count(&self, table: &str) -> i64 {
        self.with_conn(|conn| {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        })
    }

    fn request(&self, stub: &XapiStub, username: &str, courses: &[&str]) -> NewDestinationRequest {
        NewDestinationRequest {
            address: stub.address(),
            username: username.into(),
            secret: "store-issued-secret".into(),
            course_ids: courses.iter().map(|c| c.to_string()).collect(),
            include_interactions: false,
            identifier: IdentifierChoice::Pairwise,
            confirm_private: true,
        }
    }

    async fn add(&self, request: NewDestinationRequest) -> Result<RecordDestination, String> {
        match self.add_or_ask(request).await? {
            DestinationAdded::Added { destination } => Ok(destination),
            DestinationAdded::Asked { request } => panic!("asked a guardian: {request:?}"),
        }
    }

    async fn add_or_ask(&self, request: NewDestinationRequest) -> Result<DestinationAdded, String> {
        destinations::add(&self.db, request, &self.secret, &self.did, t0())
            .await
            .map_err(|e| e.to_string())
    }

    /// On a supervised profile: asks the guardians to allow a store.
    async fn ask(&self, request: NewDestinationRequest) -> DestinationRequest {
        match self.add_or_ask(request).await.unwrap() {
            DestinationAdded::Asked { request } => request,
            DestinationAdded::Added { destination } => panic!("added: {destination:?}"),
        }
    }

    /// Links a guardian, which makes the profile supervised.
    pub(super) fn link_guardian(&self) {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status) \
                 VALUES ('link-1', 'ward', 'did:key:z6Mkguardian', 'Priya', zeroblob(32), 'active')",
                [],
            )
            .unwrap();
        });
    }

    /// The guardian's answer arriving over the guardian link.
    pub(super) fn guardian_answers(&self, request_id: &str, answer: GuardianAnswer) {
        self.with_conn(|conn| {
            let binding: String = conn
                .query_row(
                    "SELECT binding FROM guardian_approval_requests WHERE id = ?1",
                    [request_id],
                    |row| row.get(0),
                )
                .unwrap();
            let answer = ApprovalAnswer {
                request_id: request_id.into(),
                binding,
                answer,
            };
            crate::guardian_approval::apply_answer(conn, "link-1", &answer, t0()).unwrap();
        });
    }

    fn requests(&self) -> Vec<DestinationRequest> {
        self.with_conn(|conn| super::destination_requests::list(conn).unwrap())
    }

    /// Rows kept for stores waiting on a guardian, and their secrets.
    fn kept(&self) -> (i64, i64) {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT (SELECT COUNT(*) FROM record_destination_requests \
                         WHERE state IN ('waiting', 'adding')), \
                        (SELECT COUNT(*) FROM record_destination_request_secrets)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        })
    }

    fn queued(&self) -> i64 {
        self.with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM learning_record_outbox", [], |row| {
                row.get(0)
            })
            .unwrap()
        })
    }

    async fn pass(&self, at: DateTime<Utc>) -> BatchOutcome {
        destinations::send_pending(&self.db, &self.secret, &self.did, at)
            .await
            .expect("pass")
    }

    fn destinations(&self) -> Vec<RecordDestination> {
        self.with_conn(|conn| destinations::list(conn).unwrap())
    }

    pub(super) fn access_log(&self) -> Vec<access_log::AccessLogEntry> {
        self.with_conn(|conn| access_log::list(conn).unwrap())
    }
}

/// The recipient's statement id for a local record id, worked out the way
/// the destination's label and approval prescribe.
fn statement_id(learner: &Learner, endpoint: &str, username: &str, local_id: &str) -> String {
    let label = destinations::label(endpoint, username);
    let approval = learner
        .destinations()
        .into_iter()
        .find(|d| d.endpoint == endpoint && d.username == username)
        .expect("the destination is approved")
        .id;
    // Its identifier key is derived from the instance label alone.
    xapi::Recipient::pairwise(
        &learner.secret,
        &recipients::instance_label(&label, &approval),
    )
    .unwrap()
    .statement_id(local_id)
}

pub(super) fn actor_names(statements: &[Value]) -> Vec<String> {
    statements
        .iter()
        .map(|s| s["actor"]["account"]["name"].as_str().unwrap().to_string())
        .collect()
}

pub(super) fn ids(statements: &[Value]) -> Vec<String> {
    statements
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn nothing_is_sent_before_the_learner_approves() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["1.0.3", "2.0.0"]).await;

    let preview = destinations::preview(
        &learner.db,
        &store.address(),
        "learner-key",
        &learner.secret,
        &learner.did,
    )
    .await
    .unwrap();
    learner.pass(t0()).await;
    assert!(
        store.requests().is_empty(),
        "the preview and a pass before approval contacted the store"
    );
    assert_eq!(preview.endpoint, store.address());
    assert_eq!(preview.location, "device");
    assert!(preview.needs_confirmation);
    let titles: Vec<_> = preview.courses.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["Forklift basics", "Warehouse safety"]);

    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    assert!(
        store.statement_posts().is_empty(),
        "approval itself sends no records"
    );
    learner.pass(t0()).await;

    let course_records = learner.record_ids(&learner.course);
    assert_eq!(course_records.len(), 4);
    let expected: Vec<String> = course_records
        .iter()
        .map(|id| statement_id(&learner, &store.address(), "learner-key", id))
        .collect();
    assert_eq!(ids(&store.accepted()), expected);
    assert_eq!(
        actor_names(&store.accepted())[0],
        preview.pairwise_actor,
        "records carry the identifier the consent screen showed"
    );
}

#[tokio::test]
async fn a_private_or_local_address_needs_explicit_confirmation() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.confirm_private = false;

    let refused = learner.add(request).await.unwrap_err();
    assert!(refused.starts_with("confirmation_required:"), "{refused}");
    assert!(store.requests().is_empty());
    assert!(learner.destinations().is_empty());
}

#[tokio::test]
async fn the_version_is_negotiated_and_the_learners_credentials_are_used() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["1.0.0", "1.0.3"]).await;
    let added = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    assert_eq!(added.xapi_version, "1.0.3");
    learner.pass(t0()).await;

    let posts = store.statement_posts();
    assert_eq!(posts.len(), 1, "four records go in one batch");
    let post = &posts[0];
    assert_eq!(post.headers["x-experience-api-version"], "1.0.3");
    use base64::Engine;
    let expected =
        base64::engine::general_purpose::STANDARD.encode("learner-key:store-issued-secret");
    assert_eq!(post.headers["authorization"], format!("Basic {expected}"));

    let listed = serde_json::to_string(&learner.destinations()).unwrap();
    assert!(
        !listed.contains("store-issued-secret"),
        "the secret is never returned"
    );
}

#[tokio::test]
async fn only_the_courses_and_kinds_in_scope_are_sent() {
    let learner = Learner::new().await;
    let interaction = learner.add_interaction_record();
    let completion_only = XapiStub::start(&["2.0.0"]).await;
    let with_responses = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&completion_only, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    let mut request = learner.request(&with_responses, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    learner.add(request).await.unwrap();

    learner.pass(t0()).await;

    let verbs = |store: &XapiStub| -> Vec<String> {
        store
            .accepted()
            .iter()
            .map(|s| {
                s["verb"]["id"]
                    .as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect()
    };
    assert_eq!(
        verbs(&completion_only),
        vec!["registered", "launched", "completed", "progressed"],
        "completion-level only, and nothing from the course outside the scope"
    );
    assert_eq!(verbs(&with_responses).len(), 5);
    let responded = statement_id(
        &learner,
        &with_responses.address(),
        "learner-key",
        &interaction,
    );
    assert!(ids(&with_responses.accepted()).contains(&responded));
    let other = learner.record_ids(&learner.other_course);
    assert_eq!(other.len(), 1);
    for store in [&completion_only, &with_responses] {
        let sent = ids(&store.accepted());
        assert!(!sent.contains(&statement_id(
            &learner,
            &store.address(),
            "learner-key",
            &other[0]
        )));
    }
}

#[tokio::test]
async fn each_destination_sees_identifiers_made_only_for_it_unless_the_learner_chooses_their_did() {
    let learner = Learner::new().await;
    let first = XapiStub::start(&["2.0.0"]).await;
    let second = XapiStub::start(&["2.0.0"]).await;
    let real = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&first, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner
        .add(learner.request(&second, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    let mut request = learner.request(&real, "learner-key", &[&learner.course]);
    request.identifier = IdentifierChoice::RealDid;
    let chosen = learner.add(request).await.unwrap();

    learner.pass(t0()).await;

    let learner_name = learner.did.strip_prefix("did:peer:4").unwrap().to_string();
    let (a, b, c) = (first.accepted(), second.accepted(), real.accepted());
    assert_eq!(a.len(), 4);
    let actor = |s: &[Value]| actor_names(s)[0].clone();
    assert_ne!(actor(&a), actor(&b));
    assert_ne!(actor(&a), learner_name);
    assert_ne!(actor(&b), learner_name);
    assert_eq!(actor(&c), learner_name);
    assert_eq!(chosen.actor_name, learner_name);
    assert_eq!(chosen.identifier, "real_did");
    let registrations = |s: &[Value]| -> Vec<String> {
        s.iter()
            .filter_map(|s| s["context"]["registration"].as_str().map(str::to_string))
            .collect()
    };
    for (one, other) in [(&a, &b), (&a, &c), (&b, &c)] {
        assert!(ids(one).iter().all(|id| !ids(other).contains(id)));
        assert!(registrations(one)
            .iter()
            .all(|r| !registrations(other).contains(r)));
    }
}

#[tokio::test]
async fn records_queued_while_the_store_is_unreachable_are_sent_when_it_is_back() {
    let learner = Learner::new().await;
    let mut store = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    store.stop().await;

    let offline = learner.pass(t0()).await;
    assert_eq!(offline.waiting, 4);
    let status = learner.destinations()[0].status.clone();
    assert_eq!((status.queued, status.failed, status.sent), (4, 0, 0));
    assert!(status.last_error.unwrap().starts_with("unreachable:"));
    assert!(status.next_attempt_at.is_some());
    assert!(learner.access_log().is_empty(), "nothing left the device");

    store.restart().await;
    learner.pass(t0() + Duration::seconds(5)).await;
    assert!(
        store.accepted().is_empty(),
        "retried only after the backoff"
    );

    let back = learner.pass(t0() + Duration::minutes(5)).await;
    assert_eq!(back.sent, 4);
    assert_eq!(store.accepted().len(), 4);
    let status = learner.destinations()[0].status.clone();
    assert_eq!((status.queued, status.failed, status.sent), (0, 0, 4));
    assert_eq!(status.last_error, None);
}

#[tokio::test]
async fn a_refused_send_is_visible_and_retried() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    store.refuse(401, "{\"error\":\"bad credentials\"}");

    let refused = learner.pass(t0()).await;
    assert_eq!(refused.failed, 4);
    let status = learner.destinations()[0].status.clone();
    assert_eq!(status.failed, 4);
    let error = status.last_error.unwrap();
    assert!(
        error.contains("401") && error.contains("bad credentials"),
        "{error}"
    );
    let failures = learner.with_conn(|conn| outbox::failures(conn).unwrap());
    assert_eq!(failures.len(), 4);
    let log = learner.access_log();
    assert_eq!(log.len(), 1);
    assert!(!log[0].accepted);
    assert_eq!(log[0].record_count, 4);

    store.accept_all();
    learner.pass(t0() + Duration::seconds(1)).await;
    assert!(store.accepted().is_empty(), "not retried before its time");
    learner.pass(t0() + Duration::minutes(1)).await;
    assert_eq!(store.accepted().len(), 4);
    assert_eq!(learner.destinations()[0].status.failed, 0);
}

#[tokio::test]
async fn one_refused_statement_does_not_hold_back_the_rest_of_its_batch() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    store.refuse_containing("verbs/launched");

    let outcome = learner.pass(t0()).await;
    assert_eq!((outcome.sent, outcome.failed), (3, 1));
    let status = learner.destinations()[0].status.clone();
    assert_eq!((status.sent, status.failed), (3, 1));
}

#[tokio::test]
async fn every_send_is_written_to_the_access_log() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    let added = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner.pass(t0()).await;

    let log = learner.access_log();
    assert_eq!(log.len(), 1);
    let entry = &log[0];
    assert_eq!(entry.action, AccessAction::Send);
    assert_eq!(entry.recipient_kind, RecipientKind::Destination);
    assert_eq!(entry.recipient_name, store.address());
    assert_eq!(entry.record_count, 4);
    assert_eq!(entry.identifier, added.actor_name);
    assert_eq!(entry.scope.course_ids, vec![learner.course.clone()]);
    assert!(!entry.scope.include_interactions);
    assert!(entry.accepted);
    assert_eq!(entry.at, "2026-11-20T09:00:00.000Z");
}

#[tokio::test]
async fn removing_a_destination_stops_sending_and_voids_what_it_was_sent() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    let added = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner.pass(t0()).await;
    let sent = ids(&store.accepted());
    assert_eq!(sent.len(), 4);

    let report = destinations::remove(&learner.db, &added.id, &learner.secret, &learner.did, t0())
        .await
        .unwrap();
    assert_eq!(report.voided, 4);
    assert_eq!(report.void_error, None);
    let voids: Vec<Value> = store.accepted()[4..].to_vec();
    let voided: Vec<String> = voids
        .iter()
        .map(|s| {
            assert_eq!(s["verb"]["id"], "http://adlnet.gov/expapi/verbs/voided");
            s["object"]["id"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(voided, sent);
    assert!(learner.destinations().is_empty());
    let log = learner.access_log();
    assert_eq!(log[0].action, AccessAction::Void);
    assert_eq!(log[0].record_count, 4);
    assert!(log[0].accepted);

    // A record written after removal goes nowhere.
    learner.add_interaction_record();
    let posts_before = store.statement_posts().len();
    learner.pass(t0() + Duration::hours(1)).await;
    assert_eq!(store.statement_posts().len(), posts_before);
}

#[tokio::test]
async fn removal_stops_sending_even_when_voiding_cannot_reach_the_store() {
    let learner = Learner::new().await;
    let mut store = XapiStub::start(&["2.0.0"]).await;
    let added = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner.pass(t0()).await;
    store.stop().await;

    let report = destinations::remove(&learner.db, &added.id, &learner.secret, &learner.did, t0())
        .await
        .unwrap();
    assert_eq!(report.voided, 0);
    assert!(report.void_error.unwrap().starts_with("unreachable:"));
    assert!(learner.destinations().is_empty());
}

#[tokio::test]
async fn a_store_added_again_after_removal_gets_fresh_statement_ids() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    let first = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner.pass(t0()).await;
    let sent = ids(&store.accepted());
    destinations::remove(&learner.db, &first.id, &learner.secret, &learner.did, t0())
        .await
        .unwrap();
    let after_voids = store.accepted().len();

    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    learner.pass(t0() + Duration::hours(1)).await;

    // The voided ids would be duplicates the store ignores; these are new.
    let resent = ids(&store.accepted()[after_voids..]);
    assert_eq!(resent.len(), sent.len());
    for id in &resent {
        assert!(!sent.contains(id), "{id} was voided at this store");
    }
}

#[tokio::test]
async fn a_removal_whose_voiding_stops_partway_reports_what_was_voided() {
    let learner = Learner::new().await;
    for n in 0..60 {
        learner.add_numbered_interaction_record(n);
    }
    let store = XapiStub::start(&["2.0.0"]).await;
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    let added = learner.add(request).await.unwrap();
    learner.pass(t0()).await;
    let sent = ids(&store.accepted());
    assert!(sent.len() > send::BATCH_SIZE, "two void batches");

    // The second void batch is refused; the first went through.
    store.refuse_containing(&sent[send::BATCH_SIZE + 1]);
    let report = destinations::remove(&learner.db, &added.id, &learner.secret, &learner.did, t0())
        .await
        .unwrap();
    assert_eq!(report.voided as usize, send::BATCH_SIZE);
    assert!(report.void_error.is_some());
}

#[tokio::test]
async fn a_supervised_profile_asks_its_guardian_and_nothing_reaches_the_store_before_allow() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();

    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    assert_eq!(asked.status, GuardianRequestStatus::Pending);
    assert_eq!(asked.course_titles, vec!["Warehouse safety"]);
    ward.pass(t0()).await;
    assert!(
        store.requests().is_empty(),
        "asking and a pass before Allow contacted the store"
    );
    assert_eq!(ward.queued(), 0, "nothing is queued before Allow");
    assert!(ward.destinations().is_empty());
    assert_eq!(ward.requests(), vec![asked.clone()]);

    // What the guardian is sent names the store and the choices, never the
    // key or the secret.
    let payload = ward.with_conn(|conn| {
        crate::guardian_approval::outgoing(conn, "link-1")
            .unwrap()
            .into_iter()
            .map(|message| match message {
                crate::guardian_approval::Outgoing::Request(request) => {
                    serde_json::to_string(&request).unwrap()
                }
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(payload.len(), 1);
    assert!(payload[0].contains(&store.address()));
    assert!(!payload[0].contains("learner-key"), "{}", payload[0]);
    assert!(
        !payload[0].contains("store-issued-secret"),
        "{}",
        payload[0]
    );

    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.pass(t0()).await;
    let added = ward.destinations();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].allowed_by.as_deref(), Some("Priya"));
    assert_eq!(added[0].actor_name, asked.actor_name);
    assert_eq!(added[0].xapi_version, "2.0.0");
    assert_eq!(
        ids(&store.accepted()).len(),
        4,
        "records in scope were sent"
    );
    let log = ward.access_log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].action, AccessAction::Send);
    assert_eq!(ward.kept(), (0, 0), "the secret moved to the destination");
    assert!(ward.requests().is_empty());
}

#[tokio::test]
async fn a_store_the_guardian_did_not_allow_leaves_nothing_behind() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    assert_eq!(ward.kept(), (1, 1));

    ward.guardian_answers(&asked.id, GuardianAnswer::Decline);
    ward.pass(t0()).await;
    assert_eq!(ward.kept(), (0, 0), "the address, key and secret are gone");
    assert!(store.requests().is_empty());
    assert!(ward.destinations().is_empty());
    let shown = ward.requests();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].status, GuardianRequestStatus::Declined);
    assert_eq!(shown[0].decided_by_name.as_deref(), Some("Priya"));

    ward.with_conn(|conn| crate::guardian_approval::dismiss(conn, &asked.id).unwrap());
    assert!(ward.requests().is_empty());
}

#[tokio::test]
async fn an_allowed_store_that_cannot_be_added_can_be_dropped() {
    let store = XapiStub::start(&["0.9.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.pass(t0()).await;
    let shown = ward.requests();
    assert_eq!(shown[0].status, GuardianRequestStatus::Approved);
    assert!(shown[0].last_error.is_some(), "{shown:?}");

    assert!(
        ward.with_conn(|conn| super::destination_requests::drop_allowed(conn, &asked.id).unwrap())
    );
    assert_eq!(ward.kept(), (0, 0), "the address, key and secret are gone");
    assert!(ward.requests().is_empty());
    let contacted = store.requests().len();
    ward.pass(t0()).await;
    assert_eq!(store.requests().len(), contacted, "it is not tried again");
    // Only an allowed store not added yet can be dropped this way.
    assert!(
        !ward.with_conn(|conn| super::destination_requests::drop_allowed(conn, &asked.id).unwrap())
    );
}

#[tokio::test]
async fn a_store_withdrawn_before_it_was_added_says_nothing_reached_it() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    ward.pass(t0()).await;
    assert!(store.requests().is_empty());
    let shown = ward.requests();
    assert_eq!(shown[0].status, GuardianRequestStatus::Withdrawn);
    assert!(shown[0].never_added);
    assert_eq!(ward.kept(), (0, 0));
}

#[tokio::test]
async fn cancelling_a_request_removes_the_waiting_store_and_its_secret() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;

    ward.with_conn(|conn| crate::guardian_approval::cancel(conn, &asked.id, t0()).unwrap());
    assert_eq!(ward.kept(), (0, 0));
    assert!(ward.requests().is_empty());
    // A late Allow finds nothing to add.
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.pass(t0()).await;
    assert!(ward.destinations().is_empty());
    assert!(store.requests().is_empty());
}

#[tokio::test]
async fn a_guardian_withdrawal_removes_the_store_and_voids_what_it_received() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.pass(t0()).await;
    let sent = ids(&store.accepted());
    assert_eq!(sent.len(), 4);

    ward.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    assert!(
        ward.destinations().is_empty(),
        "sending stops as soon as the withdrawal arrives"
    );
    ward.add_interaction_record();
    ward.pass(t0()).await;

    let voided: Vec<String> = store.accepted()[4..]
        .iter()
        .map(|s| {
            assert_eq!(s["verb"]["id"], "http://adlnet.gov/expapi/verbs/voided");
            s["object"]["id"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(
        voided, sent,
        "only voids reached the store after the withdrawal"
    );
    let log = ward.access_log();
    assert_eq!(log[0].action, AccessAction::Void);
    assert_eq!(log[0].record_count, 4);
    let shown = ward.requests();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].status, GuardianRequestStatus::Withdrawn);
    assert_eq!(shown[0].voided, Some(4));
    assert_eq!(shown[0].void_error, None);
}

#[tokio::test]
async fn a_withdrawn_store_is_removed_while_the_profile_waits_for_a_guardian() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.pass(t0()).await;
    let sent = store.accepted().len();
    ward.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    assert!(!destinations::take_back_due(&ward.db).await.unwrap());
    ward.with_conn(|conn| {
        conn.execute(
            "UPDATE local_identity SET activation_state = 'pending_guardian'",
            [],
        )
        .unwrap();
    });
    ward.add_interaction_record();
    assert!(destinations::take_back_due(&ward.db).await.unwrap());
    destination_requests::remove_withdrawn(&ward.db, &ward.secret, &ward.did, t0())
        .await
        .unwrap();
    assert!(!destinations::take_back_due(&ward.db).await.unwrap());
    assert_eq!(store.accepted().len(), sent * 2);
    assert!(store.accepted()[sent..]
        .iter()
        .all(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/voided"));
}

#[tokio::test]
async fn an_allowed_store_is_not_added_once_the_guardian_who_allowed_it_left() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let ward = Learner::new().await;
    ward.link_guardian();
    let asked = ward
        .ask(ward.request(&store, "learner-key", &[&ward.course]))
        .await;
    ward.guardian_answers(&asked.id, GuardianAnswer::Allow);
    ward.with_conn(|conn| crate::p2p::guardian::apply_revocation(conn, "link-1").unwrap());
    ward.pass(t0()).await;
    assert!(store.accepted().is_empty());
    assert!(ward.destinations().is_empty());
    assert_eq!(ward.kept(), (0, 0));
}

#[tokio::test]
async fn a_supervised_profile_with_no_guardian_is_told_to_link_one() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let minor = Learner::new().await;
    minor.with_conn(|conn| {
        let birthdate = (Utc::now() - Duration::days(365 * 12)).format("%Y-%m-%d");
        conn.execute(
            "UPDATE local_identity SET birthdate = ?1 WHERE id = 1",
            [birthdate.to_string()],
        )
        .unwrap();
    });
    let refused = minor
        .add_or_ask(minor.request(&store, "learner-key", &[&minor.course]))
        .await
        .unwrap_err();
    assert!(refused.starts_with("no_guardian:"), "{refused}");
    assert_eq!(minor.kept(), (0, 0));
    assert!(store.requests().is_empty());
}

#[tokio::test]
async fn an_unsupervised_profile_adds_a_store_without_asking_anyone() {
    let store = XapiStub::start(&["2.0.0"]).await;
    let learner = Learner::new().await;
    let added = learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    assert_eq!(added.allowed_by, None);
    let asked: i64 = learner.with_conn(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM guardian_approval_requests",
            [],
            |row| row.get(0),
        )
        .unwrap()
    });
    assert_eq!(asked, 0);
}

#[tokio::test]
async fn the_same_store_and_key_cannot_be_added_twice() {
    let learner = Learner::new().await;
    let store = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&store, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    let again = learner
        .add(learner.request(&store, "learner-key", &[&learner.other_course]))
        .await
        .unwrap_err();
    assert!(again.starts_with("already_added:"), "{again}");
}

// --- statements cmi5 units write on their own -------------------------------

/// The recipient a destination's identifiers are built for.
fn built_for(learner: &Learner, endpoint: &str, username: &str) -> xapi::Recipient {
    let label = destinations::label(endpoint, username);
    let approval = learner
        .destinations()
        .into_iter()
        .find(|d| d.endpoint == endpoint && d.username == username)
        .expect("the destination is approved")
        .id;
    xapi::Recipient::pairwise(
        &learner.secret,
        &recipients::instance_label(&label, &approval),
    )
    .unwrap()
}

fn about(statements: &[Value], object: &str) -> Vec<Value> {
    statements
        .iter()
        .filter(|s| s["object"]["id"] == object)
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_unit_statement_from_a_closed_session_reaches_a_destination_as_the_recipients_own() {
    let learner = Learner::new().await;
    let unit = learner.add_unit_statement("session-1", "terminated", UNIT_OBJECT);
    let completion_only = XapiStub::start(&["2.0.0"]).await;
    let store = XapiStub::start(&["2.0.0"]).await;
    learner
        .add(learner.request(&completion_only, "learner-key", &[&learner.course]))
        .await
        .unwrap();
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    learner.add(request).await.unwrap();

    learner.pass(t0()).await;

    assert!(
        about(&completion_only.accepted(), UNIT_OBJECT).is_empty(),
        "a completion-level scope sends no unit statement"
    );
    let sent = about(&store.accepted(), UNIT_OBJECT);
    assert_eq!(sent.len(), 1);
    let statement = &sent[0];
    let recipient = built_for(&learner, &store.address(), "learner-key");
    assert_eq!(
        statement["id"],
        recipient
            .statement_id(&format!("cmi5-unit|{unit}"))
            .as_str()
    );
    assert_eq!(
        statement["actor"]["account"]["name"],
        actor_names(&store.accepted())[0].as_str(),
        "the actor the destination sees on every record"
    );
    assert_eq!(
        statement["context"]["registration"],
        recipient.registration("attempt-1").as_str()
    );
    let text = statement.to_string();
    for unit_only in [
        UNIT_PSEUDONYM,
        UNIT_REGISTRATION,
        unit.as_str(),
        "session-1",
    ] {
        assert!(!text.contains(unit_only), "{unit_only} left the device");
    }
    assert_eq!(statement["timestamp"], "2026-11-20T09:00:00.000Z");
    assert_eq!(statement["result"]["response"], "bend the knees");
    assert_eq!(
        statement["context"]["contextActivities"]["grouping"][0]["id"],
        learner.unit_activity().as_str(),
        "named under the course through the unit's package activity"
    );
    let log = learner.access_log();
    let to_store = log
        .iter()
        .find(|e| e.scope.include_interactions)
        .expect("logged");
    assert_eq!(
        to_store.record_count, 5,
        "four records and the unit's statement"
    );
}

#[tokio::test]
async fn a_unit_statement_that_names_the_unit_activity_gets_no_grouping() {
    let learner = Learner::new().await;
    let activity = learner.unit_activity();
    learner.add_unit_statement("session-1", "terminated", &activity);
    let store = XapiStub::start(&["2.0.0"]).await;
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    learner.add(request).await.unwrap();

    learner.pass(t0()).await;

    let sent = about(&store.accepted(), &activity);
    assert_eq!(sent.len(), 1);
    assert!(sent[0]["context"]["contextActivities"]
        .get("grouping")
        .is_none());
}

#[tokio::test]
async fn a_unit_statement_from_a_session_still_open_is_not_queued() {
    let learner = Learner::new().await;
    learner.add_unit_statement("session-1", "open", UNIT_OBJECT);
    let store = XapiStub::start(&["2.0.0"]).await;
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    learner.add(request).await.unwrap();

    learner.pass(t0()).await;
    assert!(about(&store.accepted(), UNIT_OBJECT).is_empty());
    assert_eq!(learner.count("unit_statement_outbox"), 0);

    learner.end_sessions();
    learner.pass(t0() + Duration::minutes(1)).await;
    assert_eq!(about(&store.accepted(), UNIT_OBJECT).len(), 1);
}

#[tokio::test]
async fn a_queued_unit_statement_that_cannot_be_built_never_holds_up_the_ones_behind_it() {
    let learner = Learner::new().await;
    learner.add_unit_statement("session-1", "terminated", UNIT_OBJECT);
    let behind = learner.add_unit_statement("session-2", "terminated", UNIT_OBJECT);
    let store = XapiStub::start(&["2.0.0"]).await;
    let mut request = learner.request(&store, "learner-key", &[&learner.course]);
    request.include_interactions = true;
    learner.add(request).await.unwrap();
    store.refuse(503, "busy");
    learner.pass(t0()).await;
    assert_eq!(learner.count("unit_statement_outbox"), 2);

    // The first statement's session reads as open again: it cannot be built.
    let due = learner.with_conn(|conn| {
        conn.execute(
            "UPDATE cmi5_sessions SET status = 'open' WHERE id = 'session-1'",
            [],
        )
        .unwrap();
        let recipient: String = conn
            .query_row(
                "SELECT DISTINCT recipient_id FROM unit_statement_outbox",
                [],
                |row| row.get(0),
            )
            .unwrap();
        outbox::due_units(conn, &recipient, t0() + Duration::days(30), 1).unwrap()
    });
    assert_eq!(due.len(), 1, "the batch place goes to the next statement");
    assert_eq!(due[0].id, behind);
}

#[tokio::test]
async fn a_unit_statement_deleted_before_it_is_sent_is_dropped_and_removal_voids_those_sent() {
    let learner = Learner::new().await;
    let deleted = learner.add_unit_statement("session-1", "terminated", UNIT_OBJECT);
    let store = XapiStub::start(&["2.0.0"]).await;
    let other = XapiStub::start(&["2.0.0"]).await;
    let mut destinations_added = Vec::new();
    for stub in [&store, &other] {
        let mut request = learner.request(stub, "learner-key", &[&learner.course]);
        request.include_interactions = true;
        destinations_added.push(learner.add(request).await.unwrap());
    }
    store.refuse(503, "busy");
    other.refuse(503, "busy");
    learner.pass(t0()).await;
    assert_eq!(learner.count("unit_statement_outbox"), 2, "queued for both");

    learner.with_conn(|conn| {
        crate::learning_records::activity_log::delete(conn, std::slice::from_ref(&deleted)).unwrap()
    });
    assert_eq!(
        learner.count("unit_statement_outbox"),
        0,
        "dropped from every outbox"
    );
    learner.add_unit_statement("session-2", "terminated", "https://example.org/forklift/q2");
    store.accept_all();
    learner.pass(t0() + Duration::hours(1)).await;
    assert!(about(&store.accepted(), UNIT_OBJECT).is_empty());
    let sent = about(&store.accepted(), "https://example.org/forklift/q2");
    assert_eq!(sent.len(), 1);

    let report = destinations::remove(
        &learner.db,
        &destinations_added[0].id,
        &learner.secret,
        &learner.did,
        t0() + Duration::hours(1),
    )
    .await
    .unwrap();
    assert_eq!(report.voided, 5);
    let voided: Vec<Value> = store
        .accepted()
        .into_iter()
        .filter(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/voided")
        .map(|s| s["object"]["id"].clone())
        .collect();
    assert!(
        voided.contains(&sent[0]["id"]),
        "the unit statement is voided"
    );
}
