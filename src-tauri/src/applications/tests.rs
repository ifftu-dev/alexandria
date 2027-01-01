//! The apply and withdraw flows against a local stand-in for Cloud's portal
//! routes, asserting what the learner and the employer would observe.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use super::*;
use crate::db::Database;
use crate::domain::application::{NoShowState, SharePhase, SignatureState};
use crate::guardian_approval::{
    self as approval, GuardianAnswer, GuardianRequestKind, GuardianRequestStatus,
};
use crate::profile::operations::ProfileOperations;
use crate::settings::{registry::keys, SettingsStore};

const HOLDER: &str = "did:peer:4zQmV4euD3wSeUjjfYo8C5mVSLFFBkSDg7RNuAkrQAcWoZEA";
const ORG: &str = "11111111-1111-4111-8111-111111111111";
const LISTING: &str = "22222222-2222-4222-8222-222222222222";

/// What the stand-in portal holds and what it was sent.
#[derive(Default)]
struct Portal {
    token_hash: Option<String>,
    tokens_seen: Vec<String>,
    revision: i64,
    status: String,
    form: Value,
    staged: Vec<(Uuid, String)>,
    shared: Vec<(Uuid, String)>,
    submitted: Option<Value>,
    /// Answer withdrawals with 503 while set.
    refuse_withdraw: bool,
    refuse_revoke: bool,
    /// Answer withdrawals with 404, as for an application Cloud dropped.
    forget_withdraw: bool,
    /// Timeline events beyond the submission, as Cloud lists them.
    events: Vec<Value>,
    rounds: Vec<Value>,
    feedback: Option<Value>,
    no_shows: Vec<String>,
    /// Answer no-show reports with 503 while set.
    refuse_no_show: bool,
    /// Take submissions but answer them with 503: the answer is lost.
    lose_submit: bool,
    /// Leave the submission's date out of the timeline while set.
    undated: bool,
    /// Answer `read` and `timeline` with 503 while set.
    unreadable: bool,
    /// Answer disclosure reads with 503 while set.
    lose_disclosures: bool,
    /// Holds a submission back: told when it arrived, answered once released.
    hold: Option<Arc<Hold>>,
    requests: Vec<(String, Value)>,
}

#[derive(Default)]
struct Hold {
    arrived: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

impl Portal {
    fn answer(&mut self, path: &str, body: &Value) -> (u16, Value) {
        self.requests.push((path.to_string(), body.clone()));
        if path == "start" {
            self.token_hash = body["tokenHash"].as_str().map(str::to_string);
            self.revision = 1;
            self.status = "draft".into();
            return (200, json!({"expiresAt": "2027-01-01T00:00:00Z"}));
        }
        let token = body["token"].as_str().unwrap_or_default().to_string();
        if Some(portal::token_hash(&token)) != self.token_hash {
            return (404, json!({"error": "not found"}));
        }
        self.tokens_seen.push(token);
        match (path, body["action"].as_str().unwrap_or_default()) {
            ("read" | "timeline", _) if self.unreadable => (503, json!({})),
            ("disclosures", "read") if self.lose_disclosures => (503, json!({})),
            ("read", _) => (
                200,
                json!({
                    "revision": self.revision,
                    "listing": {
                        "versionId": "v-1",
                        "config": {"questions": [
                            {"id": "why", "label": "Why this role?", "kind": "text", "required": true},
                            {"id": "relocate", "label": "Can you relocate?", "kind": "yesNo", "required": false},
                            {"id": "where", "label": "Where to?", "kind": "text", "required": false,
                             "when": {"id": "relocate", "equals": "yes"}}
                        ]}
                    },
                    "data": self.form.clone(),
                    "status": self.status,
                    "receiptId": if self.status == "draft" { Value::Null } else { json!("ABCD-EFGH-JKMN") },
                    "submittedAt": null,
                }),
            ),
            ("timeline", _) => {
                let mut events = vec![
                    json!({"kind": "milestone", "label": "Application submitted",
                                             "at": "2026-12-20T10:00:00Z"}),
                ];
                events.extend(self.events.iter().cloned());
                (
                    200,
                    json!({
                        "status": self.status,
                        "receiptId": "ABCD-EFGH-JKMN",
                        "submittedAt": if self.undated { Value::Null } else { json!("2026-12-20T10:00:00Z") },
                        "currentStage": {"key": "submitted", "label": "Submitted"},
                        "events": events,
                    }),
                )
            }
            ("schedule", "read") if self.status == "submitted" => {
                (200, json!({"rounds": self.rounds, "canManage": false}))
            }
            ("interview-feedback", _) if self.status != "withdrawn" => (
                200,
                self.feedback.clone().unwrap_or_else(|| {
                    json!({"sent": false, "sentAt": null, "workingDays": 5, "dueAt": null,
                           "country": null, "criteria": [], "signature": null})
                }),
            ),
            ("interview-no-show", _) if self.refuse_no_show => (503, json!({})),
            ("interview-no-show", _) => {
                let round = body["roundId"].as_str().unwrap_or_default().to_string();
                if self.no_shows.contains(&round) {
                    return (409, json!({"code": "no_show_not_recordable"}));
                }
                self.no_shows.push(round.clone());
                (
                    201,
                    json!({"roundId": round, "recordedAt": "2026-12-21T11:00:00Z"}),
                )
            }
            ("change", action) => {
                if body["expectedRevision"].as_i64() != Some(self.revision) {
                    return (
                        409,
                        json!({"code": "revision_conflict", "currentRevision": self.revision}),
                    );
                }
                match action {
                    "submit" | "save" if self.status != "draft" => return (409, json!({})),
                    "save" => self.form = body["data"].clone(),
                    "submit" => {
                        self.submitted = Some(body.clone());
                        self.status = "submitted".into();
                        for (_, credential) in self.staged.drain(..) {
                            self.shared.push((Uuid::new_v4(), credential));
                        }
                    }
                    "withdraw" if self.refuse_withdraw => return (503, json!({})),
                    "withdraw" if self.forget_withdraw => return (404, json!({})),
                    "withdraw" => {
                        self.status = "withdrawn".into();
                        self.shared.clear();
                    }
                    _ => return (400, json!({})),
                }
                self.revision += 1;
                if action == "submit" && self.lose_submit {
                    return (503, json!({}));
                }
                (200, json!({"revision": self.revision}))
            }
            ("pre-disclosures", "preview") => (
                200,
                json!({"decision": "accepted", "acceptable": true,
                       "summary": {"types": ["AssessmentCredential"], "issuer": "did:key:z6MkIssuer",
                                   "validFrom": "2026-01-01T00:00:00Z", "validUntil": null}}),
            ),
            ("pre-disclosures", "stage") => {
                let id = Uuid::new_v4();
                self.staged
                    .push((id, body["credential"].as_str().unwrap().to_string()));
                (200, json!({"id": id}))
            }
            ("pre-disclosures", "remove") => {
                let id: Uuid = serde_json::from_value(body["id"].clone()).unwrap();
                self.staged.retain(|(s, _)| *s != id);
                (200, json!({"id": id}))
            }
            ("disclosures", "read") => (
                200,
                json!({"items": self.shared.iter().map(|(id, c)| json!({
                    "id": id, "credential": c, "decision": "accepted",
                    "expiresAt": "2027-01-19T10:00:00Z", "createdAt": "2026-12-20T10:00:00Z"
                })).collect::<Vec<_>>()}),
            ),
            ("disclosures", "revoke") if self.refuse_revoke => (503, json!({})),
            ("disclosures", "revoke") => {
                let id: Uuid = serde_json::from_value(body["id"].clone()).unwrap();
                self.shared.retain(|(s, _)| *s != id);
                (200, json!({"id": id}))
            }
            _ => (404, json!({})),
        }
    }
}

async fn serve(portal: Arc<Mutex<Portal>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let portal = portal.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 16384];
                let (head, length) = loop {
                    let n = socket.read(&mut chunk).await.unwrap();
                    buffer.extend_from_slice(&chunk[..n]);
                    if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).to_string();
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        buffer.drain(..end + 4);
                        break (head, length);
                    }
                };
                while buffer.len() < length {
                    let n = socket.read(&mut chunk).await.unwrap();
                    buffer.extend_from_slice(&chunk[..n]);
                }
                let path = head
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .trim_start_matches("/api/portal/")
                    .to_string();
                let body: Value = serde_json::from_slice(&buffer).unwrap_or(Value::Null);
                let hold = portal.lock().unwrap().hold.clone();
                if let Some(hold) = hold.filter(|_| path == "change" && body["action"] == "submit")
                {
                    hold.arrived.notify_one();
                    hold.release.notified().await;
                }
                let (status, reply) = portal.lock().unwrap().answer(&path, &body);
                let reply = reply.to_string();
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            });
        }
    });
    origin
}

struct Fixture {
    executor: DatabaseExecutor,
    lease: ProfileLease,
    portal: Arc<Mutex<Portal>>,
    origin: String,
}

impl Fixture {
    async fn new(backed_up: bool) -> Self {
        Self::of_age(30, backed_up).await
    }

    /// A learner `years` old with a guardian link.
    async fn supervised(years: i32) -> Self {
        let f = Self::of_age(years, true).await;
        f.sql(
            "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status) \
             VALUES ('link', 'ward', 'did:key:zGuardian', 'Priya', zeroblob(32), 'active')",
        )
        .await;
        f
    }

    async fn sql(&self, statement: &'static str) {
        self.ctx()
            .taking_back()
            .db("test.sql", move |c| {
                c.execute_batch(statement).map_err(|e| e.to_string())
            })
            .await
            .unwrap();
    }

    /// The guardian answers what the application last asked.
    async fn answer(&self, id: &str, answer: GuardianAnswer) {
        let id = id.to_string();
        self.ctx()
            .db("test.answer", move |c| {
                let request = approval::latest(c, GuardianRequestKind::Application, &id, None)
                    .unwrap()
                    .expect("the guardian was asked");
                let answer = approval::ApprovalAnswer {
                    request_id: request.id,
                    binding: approval::binding_of(&request.payload).unwrap(),
                    answer,
                };
                approval::apply_answer(c, "link", &answer, chrono::Utc::now()).unwrap();
                Ok(())
            })
            .await
            .unwrap();
    }

    /// What the application asked, newest first.
    async fn asked(&self) -> Vec<approval::WardApproval> {
        self.ctx()
            .db("test.asked", |c| {
                approval::requests(c).map_err(|e| e.to_string())
            })
            .await
            .unwrap()
    }

    async fn state(&self, id: &str) -> ApplicationState {
        self.ctx()
            .taking_back()
            .held(id)
            .await
            .unwrap()
            .application
            .state
    }

    fn submissions(&self) -> usize {
        self.portal
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|(path, body)| path == "change" && body["action"] == "submit")
            .count()
    }

    /// A filled draft with one credential on it.
    async fn drafted(&self) -> String {
        let id = self.started().await.application.id;
        save(self.ctx(), &id, form("Because", "no", ""))
            .await
            .unwrap();
        stage(self.ctx(), HOLDER, &id, "cred-1", 14).await.unwrap();
        id
    }

    async fn of_age(years: i32, backed_up: bool) -> Self {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::outbound::tests::holder_aged(db.conn(), years);
        SettingsStore::set(
            db.conn(),
            keys::SECURITY_RECOVERY_PHRASE_BACKED_UP,
            backed_up,
        )
        .unwrap();
        for (id, body) in [("cred-1", "{\"vc\":1}"), ("cred-2", "{\"vc\":2}")] {
            db.conn()
                .execute(
                    "INSERT INTO credentials (id, issuer_did, subject_did, credential_type, \
                         claim_kind, issuance_date, signed_vc_json, integrity_hash) \
                     VALUES (?1, 'did:key:z6MkIssuer', ?2, 'AssessmentCredential', 'skill', \
                         '2026-01-01T00:00:00Z', ?3, 'h')",
                    rusqlite::params![id, HOLDER, body],
                )
                .unwrap();
        }
        let executor = DatabaseExecutor::new(Arc::new(std::sync::Mutex::new(Some(db))));
        let operations = ProfileOperations::default();
        operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .unwrap();
        let lease = operations.admit(&operations.session().unwrap()).unwrap();
        let portal = Arc::new(Mutex::new(Portal::default()));
        let origin = serve(portal.clone()).await;
        Self {
            executor,
            lease,
            portal,
            origin,
        }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx::new(&self.executor, &self.lease, DatabaseWorkload::Learner)
    }

    fn opening(&self) -> Opening {
        Opening {
            cloud_origin: self.origin.clone(),
            org_id: ORG.into(),
            listing_id: LISTING.into(),
            listing_revision: 3,
            invite_token: None,
            opportunity_id: Some("opp-1".into()),
            organisation: "Example Org".into(),
            title: "Engineer".into(),
        }
    }

    async fn started(&self) -> ApplicationDetail {
        start(self.ctx(), self.opening()).await.unwrap()
    }

    async fn submitted(&self) -> (String, Vec<ApplicationShare>) {
        let detail = self.started().await;
        let id = detail.application.id.clone();
        stage(self.ctx(), HOLDER, &id, "cred-1", 14).await.unwrap();
        submit(self.ctx(), &id).await.unwrap();
        let shares = self.ctx().detail(&id).await.unwrap().shares;
        (id, shares)
    }
}

fn form(why: &str, relocate: &str, place: &str) -> ApplicationForm {
    ApplicationForm {
        display_name: "Learner".into(),
        email: "learner@example.org".into(),
        summary: String::new(),
        answers: [("why", why), ("relocate", relocate), ("where", place)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        referral_confirmed: false,
    }
}

#[tokio::test]
async fn applying_needs_a_backed_up_recovery_phrase_and_sends_nothing_before() {
    let f = Fixture::new(false).await;
    let error = start(f.ctx(), f.opening()).await.unwrap_err();
    assert_eq!(error, errors::NOT_BACKED_UP);
    assert!(f.portal.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn starting_sends_only_the_token_hash_and_resumes_the_same_draft() {
    let f = Fixture::new(true).await;
    let first = f.started().await;
    let start_body = f.portal.lock().unwrap().requests[0].1.clone();
    assert!(start_body.get("token").is_none());
    assert_eq!(start_body["listingRevision"], 3);
    assert_eq!(first.questions.len(), 3);
    assert_eq!(first.application.version_id.as_deref(), Some("v-1"));
    let again = f.started().await;
    assert_eq!(first.application.id, again.application.id);
    assert_eq!(
        f.portal
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|(p, _)| p == "start")
            .count(),
        1
    );
}

#[tokio::test]
async fn nothing_is_staged_without_a_choice_and_the_employer_view_is_what_is_sent() {
    let f = Fixture::new(true).await;
    let id = f.started().await.application.id;
    save(f.ctx(), &id, form("Because", "no", "hidden answer"))
        .await
        .unwrap();
    let preview = preview(f.ctx(), HOLDER, &id, "cred-1").await.unwrap();
    assert!(preview.acceptable);
    assert_eq!(preview.fields, ["types", "issuer", "validFrom"]);
    assert!(f.portal.lock().unwrap().staged.is_empty());

    let share = stage(f.ctx(), HOLDER, &id, "cred-1", 14).await.unwrap();
    assert_eq!(share.phase, SharePhase::Staged);
    let view = employer_view(&f.ctx().detail(&id).await.unwrap());
    assert!(view.blind_by_default);
    assert_eq!(view.share_days, 14);
    assert_eq!(
        view.answers.len(),
        2,
        "a hidden question's answer is not shown"
    );
    assert_eq!(view.shares.len(), 1);
    assert_eq!(view.shares[0].credential_id, "cred-1");

    let application = submit(f.ctx(), &id).await.unwrap();
    assert_eq!(application.state, ApplicationState::Submitted);
    assert_eq!(application.receipt_id.as_deref(), Some("ABCD-EFGH-JKMN"));
    let portal = f.portal.lock().unwrap();
    let sent = portal.submitted.clone().unwrap();
    assert_eq!(
        sent["stagedIds"].as_array().unwrap().len(),
        view.shares.len()
    );
    assert_eq!(sent["data"]["answers"]["why"], "Because");
    assert_eq!(portal.shared.len(), 1);
    assert_eq!(portal.shared[0].1, "{\"vc\":1}");
}

#[tokio::test]
async fn unstaging_removes_the_credential_from_the_draft() {
    let f = Fixture::new(true).await;
    let id = f.started().await.application.id;
    let share = stage(f.ctx(), HOLDER, &id, "cred-2", 30).await.unwrap();
    unstage(f.ctx(), &id, &share.id).await.unwrap();
    assert!(f.portal.lock().unwrap().staged.is_empty());
    assert!(f.ctx().detail(&id).await.unwrap().shares.is_empty());
}

#[tokio::test]
async fn a_failed_withdrawal_stays_pending_across_restart_and_retries() {
    let f = Fixture::new(true).await;
    let (id, shares) = f.submitted().await;
    assert_eq!(shares[0].phase, SharePhase::Shared);
    f.portal.lock().unwrap().refuse_withdraw = true;

    let pending = withdraw(f.ctx(), &id).await.unwrap();
    assert_eq!(pending.state, ApplicationState::WithdrawPending);
    assert!(pending.withdrawn_at.is_none());
    // Read back from the database, as after a restart.
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.application.state, ApplicationState::WithdrawPending);
    assert_eq!(detail.shares[0].phase, SharePhase::RevokePending);
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 1);

    f.portal.lock().unwrap().refuse_withdraw = false;
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.application.state, ApplicationState::Withdrawn);
    assert!(detail.application.withdrawn_at.is_some());
    assert_eq!(detail.shares[0].phase, SharePhase::Revoked);
    let portal = f.portal.lock().unwrap();
    assert_eq!(portal.status, "withdrawn");
    // Every attempt carried the same request key.
    let keys: BTreeSet<_> = portal
        .requests
        .iter()
        .filter(|(p, b)| p == "change" && b["action"] == "withdraw")
        .map(|(_, b)| b["requestKey"].to_string())
        .collect();
    assert_eq!(keys.len(), 1);
}

#[tokio::test]
async fn stopping_one_share_does_not_withdraw_and_waits_for_cloud() {
    let f = Fixture::new(true).await;
    let (id, shares) = f.submitted().await;
    f.portal.lock().unwrap().refuse_revoke = true;
    let stopping = revoke_share(f.ctx(), &id, &shares[0].id).await.unwrap();
    assert_eq!(stopping.phase, SharePhase::RevokePending);
    f.portal.lock().unwrap().refuse_revoke = false;
    retry_pending(f.ctx()).await.unwrap();
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.shares[0].phase, SharePhase::Revoked);
    assert_eq!(detail.application.state, ApplicationState::Submitted);
    assert!(f.portal.lock().unwrap().shared.is_empty());
}

#[tokio::test]
async fn the_token_never_appears_in_a_result() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let token = f.portal.lock().unwrap().tokens_seen[0].clone();
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let view = employer_view(&detail);
    let list = f.ctx().db("test.list", store::list).await.unwrap();
    for text in [
        serde_json::to_string(&detail).unwrap(),
        serde_json::to_string(&view).unwrap(),
        serde_json::to_string(&list).unwrap(),
    ] {
        assert!(!text.contains(&token));
    }
}

async fn notifications(f: &Fixture) -> Vec<(String, String)> {
    f.ctx()
        .db("test.notifications", |c| {
            let mut stmt = c
                .prepare(
                    "SELECT kind, COALESCE(route, '') FROM notifications ORDER BY created_at, id",
                )
                .unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            Ok(rows)
        })
        .await
        .unwrap()
}

const ROUND: &str = "33333333-3333-4333-8333-333333333333";
const SLOT: &str = "44444444-4444-4444-8444-444444444444";

fn booked_round(starts_at: &str) -> Value {
    json!({"id": ROUND, "revision": 2, "title": "Skills interview", "zone": "UTC",
           "durationMinutes": 60, "bufferMinutes": 0, "status": "booked",
           "slots": [{"id": SLOT, "startsAt": starts_at, "expiresAt": starts_at}],
           "bookedSlotId": SLOT, "meetingUrl": null, "note": null,
           "interviewId": null, "feedbackWorkingDays": 5})
}

#[tokio::test]
async fn stage_changes_notices_and_closure_become_messages_and_inbox_rows_once() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().events = vec![
        json!({"kind": "milestone", "label": "Under review", "at": "2026-12-21T09:00:00Z"}),
        json!({"kind": "notice", "label": "Pairing moved to stage 3.", "detail": "No change to dates.",
               "category": "process", "at": "2026-12-21T10:00:00Z"}),
    ];
    let (detail, news) = sync(f.ctx(), &id).await.unwrap();
    let kinds: Vec<_> = detail.messages.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["notice", "stage_changed", "milestone"],
        "newest first"
    );
    assert_eq!(detail.messages[1].code.as_deref(), Some("review"));
    assert_eq!(detail.messages[0].body, "No change to dates.");
    assert_eq!(news.len(), 2, "the learner's own step makes no inbox row");

    // Read again, and then closed by the employer.
    sync(f.ctx(), &id).await.unwrap();
    f.portal.lock().unwrap().status = "closed".into();
    let (detail, news) = sync(f.ctx(), &id).await.unwrap();
    assert_eq!(news.len(), 1);
    assert!(detail.messages.iter().any(|m| m.kind.as_str() == "closed"));
    let mut rows = notifications(&f).await;
    rows.sort();
    let route = format!("/applications/{id}");
    assert_eq!(
        rows,
        [
            ("application_closed".to_string(), route.clone()),
            ("application_notice".to_string(), route.clone()),
            ("application_stage_changed".to_string(), route),
        ]
    );
    // The messages stay after the inbox is cleared.
    f.ctx()
        .db("test.clear", |c| {
            c.execute("DELETE FROM notifications", []).unwrap();
            Ok(())
        })
        .await
        .unwrap();
    sync(f.ctx(), &id).await.unwrap();
    assert!(notifications(&f).await.is_empty());
    assert_eq!(f.ctx().detail(&id).await.unwrap().messages.len(), 4);
}

#[tokio::test]
async fn feedback_is_not_owed_before_an_interview_and_overdue_appears_once() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(
        feedback.state,
        crate::domain::application::FeedbackState::NotOwed
    );
    assert!(feedback.criteria.is_empty());

    f.portal.lock().unwrap().feedback = Some(json!({
        "sent": false, "sentAt": null, "workingDays": 7, "dueAt": "2026-12-01T00:00:00Z",
        "country": "in", "criteria": [], "signature": null}));
    let (detail, news) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(
        feedback.state,
        crate::domain::application::FeedbackState::Overdue
    );
    assert_eq!(
        (feedback.working_days, feedback.country.as_deref()),
        (7, Some("IN"))
    );
    assert_eq!(news.len(), 1);
    let (_, news) = sync(f.ctx(), &id).await.unwrap();
    assert!(news.is_empty(), "overdue is told once");
    assert_eq!(
        notifications(&f).await,
        [(
            "interview_feedback_overdue".to_string(),
            format!("/applications/{id}")
        )]
    );
}

#[tokio::test]
async fn received_feedback_derives_each_result_from_the_levels_and_claims_no_signature() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().feedback = Some(json!({
        "sent": true, "sentAt": "2026-12-22T10:00:00Z", "workingDays": 5,
        "dueAt": "2026-12-24T00:00:00Z", "country": null,
        "criteria": [
            {"skillId": "sk_rust", "shownLevel": 3, "askedLevel": 3, "result": "met", "evidence": "Fixed the race."},
            {"skillId": "sk_vue", "shownLevel": 1, "askedLevel": 2, "result": "met", "evidence": "Needed hints."},
            {"skillId": "sk_p2p", "shownLevel": null, "askedLevel": 2, "result": "notShown", "evidence": "Not reached."}
        ],
        "signature": null}));
    let (detail, news) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    use crate::domain::application::{
        CriterionResult, FeedbackState, ProposalAction, SignatureState,
    };
    assert_eq!(feedback.state, FeedbackState::Sent);
    let results: Vec<_> = feedback.criteria.iter().map(|c| c.result).collect();
    assert_eq!(
        results,
        [
            CriterionResult::Met,
            CriterionResult::Partly,
            CriterionResult::NotShown
        ],
        "a result the wire states is not trusted over the levels"
    );
    assert_eq!(feedback.signature, SignatureState::None);
    assert_eq!(feedback.signed_by, None);
    assert_eq!(news.len(), 1);

    // The plan proposes the partly and not-shown skills; met ones are strengths.
    let plan = learning_plan(f.ctx(), &id).await.unwrap();
    let actions: Vec<_> = plan
        .proposals
        .iter()
        .map(|p| (p.skill_id.as_str(), p.action))
        .collect();
    assert_eq!(
        actions,
        [
            ("sk_rust", ProposalAction::Strength),
            ("sk_vue", ProposalAction::Learn),
            ("sk_p2p", ProposalAction::Learn),
        ]
    );
    assert_eq!(plan.opportunity_id.as_deref(), Some("opp-1"));
    assert_eq!(
        plan.plan_made_at, None,
        "nothing is made before the learner approves"
    );
    plan_made(f.ctx(), &id).await.unwrap();
    assert!(learning_plan(f.ctx(), &id)
        .await
        .unwrap()
        .plan_made_at
        .is_some());
}

#[tokio::test]
async fn a_signature_that_does_not_parse_is_failed_never_verified() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().feedback = Some(json!({
        "sent": true, "sentAt": "2026-12-22T10:00:00Z", "workingDays": 5,
        "dueAt": "2026-12-24T00:00:00Z", "country": null,
        "criteria": [{"skillId": "sk_rust", "shownLevel": 3, "askedLevel": 3, "evidence": "Fine work."}],
        "signature": {"record": {"format": RECORD_FORMAT}, "proof": {"domain": "not a domain"}}}));
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(
        feedback.signature,
        crate::domain::application::SignatureState::Failed
    );
    assert_eq!(feedback.signed_by, None);
}

#[tokio::test]
async fn a_no_show_is_reported_once_and_only_after_the_start() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().rounds = vec![booked_round("2999-01-01T10:00:00Z")];
    sync(f.ctx(), &id).await.unwrap();
    assert_eq!(
        report_no_show(f.ctx(), &id, ROUND).await.unwrap_err(),
        errors::WRONG_STATE
    );
    assert!(
        f.portal.lock().unwrap().no_shows.is_empty(),
        "nothing sent before the start"
    );

    f.portal.lock().unwrap().rounds = vec![booked_round("2026-12-01T10:00:00Z")];
    sync(f.ctx(), &id).await.unwrap();
    let detail = report_no_show(f.ctx(), &id, ROUND).await.unwrap();
    assert!(detail.rounds[0].no_show_reported_at.is_some());
    assert!(detail
        .messages
        .iter()
        .any(|m| m.kind.as_str() == "no_show_reported"));
    assert_eq!(
        report_no_show(f.ctx(), &id, ROUND).await.unwrap_err(),
        errors::WRONG_STATE
    );
    assert_eq!(f.portal.lock().unwrap().no_shows, [ROUND]);
}

#[tokio::test]
async fn a_withdrawal_cloud_no_longer_knows_stops_waiting() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().forget_withdraw = true;
    let application = withdraw(f.ctx(), &id).await.unwrap();
    assert_eq!(application.state, ApplicationState::Withdrawn);
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
}

#[tokio::test]
async fn nothing_is_followed_while_organisations_are_off() {
    let f = Fixture::new(true).await;
    let (_, _) = f.submitted().await;
    f.portal.lock().unwrap().events =
        vec![json!({"kind": "milestone", "label": "Under review", "at": "2026-12-21T09:00:00Z"})];
    f.ctx()
        .db("test.organisations_off", |conn| {
            SettingsStore::set(conn, keys::ORGANISATIONS_ENABLED, false).map_err(|e| e.to_string())
        })
        .await
        .unwrap();
    assert!(follow_all(f.ctx()).await.is_empty());
    f.ctx()
        .db("test.organisations_on", |conn| {
            SettingsStore::set(conn, keys::ORGANISATIONS_ENABLED, true).map_err(|e| e.to_string())
        })
        .await
        .unwrap();
    assert_eq!(follow_all(f.ctx()).await.len(), 1);
}

/// Feedback as Cloud sends it with its signed record and proof.
fn signed_feedback(record: &Value, proof: &Value) -> Value {
    json!({"sent": true, "sentAt": "2026-12-22T10:00:00Z", "workingDays": 5,
           "dueAt": "2026-12-25T00:00:00Z", "country": null,
           "criteria": record["criteria"].clone(),
           "signature": {"record": record, "proof": proof}})
}

impl Fixture {
    /// The opening the application was made to, as stored from its listing:
    /// the organisation's domain and the DID its listing named.
    async fn listing_names(&self, domain: &str, org_did: Option<&str>) {
        let (domain, org_did) = (domain.to_string(), org_did.map(str::to_string));
        self.ctx()
            .db("test.opportunity", move |c| {
                c.execute(
                    "INSERT INTO opportunities (id, cloud_origin, org_id, listing_id, version_id, \
                     revision, organisation, title, details_json, stages_json, groups_json, \
                     notices_json, domain, source, opened_at, refreshed_at, org_did) \
                     VALUES ('opp-1', 'https://c.example', 'org', 'listing', 'v1', 1, 'Org', \
                     'Engineer', '{}', '[]', '[]', '[]', ?1, 'link', 'now', 'now', ?2)",
                    rusqlite::params![domain, org_did],
                )
                .map(drop)
                .map_err(|e| e.to_string())
            })
            .await
            .unwrap();
    }

    /// The domain's descriptor, as this device last fetched it.
    async fn domain_publishes(&self, descriptor: alexandria_verify::org::OrgDescriptor) {
        self.ctx()
            .db("test.descriptor", move |c| {
                crate::org_trust::store(c, &descriptor, chrono::Utc::now().timestamp())
            })
            .await
            .unwrap();
    }
}

/// The Cloud's own feedback vector: signed by its hosted organisation's
/// did:peer:4, which the organisation's TXT record lists.
fn cloud_vector() -> (Value, alexandria_verify::org::OrgDescriptor) {
    let signed: Value =
        serde_json::from_str(include_str!("testdata/cloud_signed_feedback.json")).unwrap();
    let descriptor = crate::org_trust::descriptor_from_records(
        signed["domain"].as_str().unwrap(),
        &[signed["txt"].as_str().unwrap().to_string()],
    )
    .unwrap();
    (signed, descriptor)
}

#[tokio::test]
async fn feedback_the_cloud_signs_is_the_organisations_when_its_listing_named_the_signer() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let (signed, descriptor) = cloud_vector();
    let signer = signed["proof"]["verificationMethod"].as_str().unwrap();
    f.listing_names("cloud-org.example", Some(signer)).await;
    f.domain_publishes(descriptor).await;
    f.portal.lock().unwrap().feedback = Some(signed_feedback(&signed["record"], &signed["proof"]));
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(feedback.signature, SignatureState::Verified);
    assert_eq!(
        feedback.signed_by.as_deref(),
        Some("Cloud Vector Organisation")
    );
    assert_eq!(feedback.signed_domain.as_deref(), Some("cloud-org.example"));
}

#[tokio::test]
async fn feedback_from_a_signer_the_listing_did_not_name_is_not_confirmed() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let (signed, descriptor) = cloud_vector();
    let other =
        crate::credentials::Issuer::from_key(ed25519_dalek::SigningKey::from_bytes(&[8; 32]));
    f.listing_names("cloud-org.example", Some(other.did().as_str()))
        .await;
    f.domain_publishes(descriptor).await;
    f.portal.lock().unwrap().feedback = Some(signed_feedback(&signed["record"], &signed["proof"]));
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(feedback.signature, SignatureState::Unconfirmed);
    assert_eq!(feedback.signed_by, None, "never named as the organisation");

    // The same record changed after signing is not signed at all.
    let mut changed = signed["record"].clone();
    changed["criteria"][0]["evidence"] = json!("Wrote nothing.");
    f.portal.lock().unwrap().feedback = Some(signed_feedback(&changed, &signed["proof"]));
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    assert_eq!(detail.feedback.unwrap().signature, SignatureState::Failed);
}

#[tokio::test]
async fn feedback_signed_with_a_key_the_domain_lists_is_signed_by_the_organisation() {
    use alexandria_verify::org;
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let key = alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
        ed25519_dalek::SigningKey::from_bytes(&[5; 32]),
    );
    let record = json!({
        "format": RECORD_FORMAT, "audience": org::audience("acme.example"),
        "organization": "Acme Robotics", "applicationId": ROUND,
        "interviewCompletedAt": "2026-12-18T10:00:00Z", "dueAt": "2026-12-25T00:00:00Z",
        "workingDays": 5, "sentAt": "2026-12-22T10:00:00Z",
        "criteria": [{"skillId": "sk_rust", "shownLevel": 2, "askedLevel": 3,
                      "result": "partly", "evidence": "Needed one hint."}]});
    let proof = org::sign(&record, "acme.example", &key, "2026-12-22T10:00:00Z").unwrap();
    f.listing_names("acme.example", Some(&proof.verification_method))
        .await;
    f.domain_publishes(org::OrgDescriptor {
        format: org::DESCRIPTOR_FORMAT.into(),
        domain: "acme.example".into(),
        name: "Acme Robotics".into(),
        keys: vec![proof.verification_method.clone()],
    })
    .await;
    f.portal.lock().unwrap().feedback = Some(signed_feedback(
        &record,
        &serde_json::to_value(&proof).unwrap(),
    ));
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    let feedback = detail.feedback.unwrap();
    assert_eq!(feedback.signature, SignatureState::Verified);
    assert_eq!(feedback.signed_by.as_deref(), Some("Acme Robotics"));
    assert_eq!(feedback.signed_domain.as_deref(), Some("acme.example"));
}

async fn round_state(f: &Fixture, id: &str) -> Option<NoShowState> {
    f.ctx().detail(id).await.unwrap().rounds[0].no_show
}

#[tokio::test]
async fn a_no_show_cloud_cannot_take_now_waits_and_is_sent_again() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().rounds = vec![booked_round("2026-12-01T10:00:00Z")];
    sync(f.ctx(), &id).await.unwrap();
    f.portal.lock().unwrap().refuse_no_show = true;
    let detail = report_no_show(f.ctx(), &id, ROUND).await.unwrap();
    assert_eq!(detail.rounds[0].no_show, Some(NoShowState::Pending));
    assert_eq!(detail.rounds[0].no_show_reported_at, None);
    assert_eq!(
        report_no_show(f.ctx(), &id, ROUND).await.unwrap_err(),
        errors::WRONG_STATE,
        "one report per interview, waiting or not"
    );
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 1);
    assert_eq!(round_state(&f, &id).await, Some(NoShowState::Pending));

    f.portal.lock().unwrap().refuse_no_show = false;
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.rounds[0].no_show, Some(NoShowState::Reported));
    assert!(detail.rounds[0].no_show_reported_at.is_some());
    assert_eq!(f.portal.lock().unwrap().no_shows, [ROUND]);
}

#[tokio::test]
async fn a_no_show_the_interview_already_has_is_shown_as_recorded() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().rounds = vec![booked_round("2026-12-01T10:00:00Z")];
    // The employer recorded a no-show for this interview first.
    f.portal.lock().unwrap().no_shows = vec![ROUND.to_string()];
    sync(f.ctx(), &id).await.unwrap();
    let detail = report_no_show(f.ctx(), &id, ROUND).await.unwrap();
    assert_eq!(detail.rounds[0].no_show, Some(NoShowState::AlreadyRecorded));
    assert!(
        !detail
            .messages
            .iter()
            .any(|m| m.kind.as_str() == "no_show_reported"),
        "not told as the learner's own report"
    );
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
}

#[tokio::test]
async fn a_no_show_whose_answer_was_lost_is_recorded_on_the_retry() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    f.portal.lock().unwrap().rounds = vec![booked_round("2026-12-01T10:00:00Z")];
    sync(f.ctx(), &id).await.unwrap();
    f.portal.lock().unwrap().refuse_no_show = true;
    report_no_show(f.ctx(), &id, ROUND).await.unwrap();
    // Cloud took the report, but its answer never reached this device.
    {
        let mut portal = f.portal.lock().unwrap();
        portal.refuse_no_show = false;
        portal.no_shows.push(ROUND.to_string());
    }
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    assert_eq!(
        round_state(&f, &id).await,
        Some(NoShowState::AlreadyRecorded)
    );
}

#[tokio::test]
async fn an_offered_interview_reaches_the_inbox_once() {
    let f = Fixture::new(true).await;
    let (id, _) = f.submitted().await;
    let mut offered = booked_round("2027-01-10T10:00:00Z");
    offered["status"] = json!("offered");
    offered["bookedSlotId"] = Value::Null;
    f.portal.lock().unwrap().rounds = vec![offered];
    let (detail, news) = sync(f.ctx(), &id).await.unwrap();
    assert!(detail
        .messages
        .iter()
        .any(|m| m.kind.as_str() == "interview_offered"));
    assert_eq!(news.len(), 1);
    let (_, news) = sync(f.ctx(), &id).await.unwrap();
    assert!(news.is_empty());
    assert_eq!(
        notifications(&f).await,
        [(
            "application_interview_offered".to_string(),
            format!("/applications/{id}")
        )]
    );
}

#[tokio::test]
async fn under_sixteen_nothing_is_started_or_submitted_and_no_request_is_made() {
    let f = Fixture::of_age(15, true).await;
    let refused = start(f.ctx(), f.opening()).await.unwrap_err();
    assert!(refused.starts_with("openings_not_available"), "{refused}");
    assert!(submit(f.ctx(), "any").await.is_err());
    assert!(submit_approved(f.ctx(), None).await.is_err());
    assert!(retry_pending(f.ctx()).await.is_err());
    assert!(f.portal.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn at_sixteen_an_application_is_submitted_once_a_guardian_allows_that_content() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    let waiting = submit(f.ctx(), &id).await.unwrap();
    assert_eq!(waiting.state, ApplicationState::AwaitingGuardian);
    assert_eq!(f.submissions(), 0);
    // Asking again is the same request, and a pass sends nothing yet.
    submit(f.ctx(), &id).await.unwrap();
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    let asked = f.asked().await;
    assert_eq!(asked.len(), 1);
    let approval::ApprovalPayload::Application(ask) = &asked[0].payload else {
        panic!("not an application");
    };
    assert_eq!(ask.organisation, "Example Org");
    assert_eq!(ask.title, "Engineer");
    assert_eq!(ask.email, "learner@example.org");
    assert_eq!(ask.share_days, 14);
    assert_eq!(ask.credentials.len(), 1);

    f.answer(&id, GuardianAnswer::Allow).await;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 1);
    assert_eq!(f.state(&id).await, ApplicationState::Submitted);
    assert_eq!(f.submissions(), 1);
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    assert_eq!(f.submissions(), 1);
}

#[tokio::test]
async fn what_cloud_receives_says_nothing_about_age_or_a_guardian() {
    let f = Fixture::supervised(17).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.answer(&id, GuardianAnswer::Allow).await;
    submit_approved(f.ctx(), None).await.unwrap();
    withdraw(f.ctx(), &id).await.unwrap();

    let adult = Fixture::new(true).await;
    let other = adult.drafted().await;
    submit(adult.ctx(), &other).await.unwrap();
    withdraw(adult.ctx(), &other).await.unwrap();

    let shape = |f: &Fixture| {
        let portal = f.portal.lock().unwrap();
        portal
            .requests
            .iter()
            .map(|(path, body)| {
                let keys: Vec<String> = body.as_object().unwrap().keys().cloned().collect();
                (path.clone(), keys)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&f), shape(&adult), "the same requests as an adult");
    let sent = f.portal.lock().unwrap().requests.clone();
    let sent = serde_json::to_string(&sent).unwrap().to_lowercase();
    for word in ["guardian", "birth", "minor", "priya", "approval"] {
        assert!(!sent.contains(word), "{word}");
    }
}

#[tokio::test]
async fn an_approval_covers_only_the_content_the_guardian_saw() {
    let f = Fixture::supervised(16).await;
    let first = f.drafted().await;
    submit(f.ctx(), &first).await.unwrap();
    f.answer(&first, GuardianAnswer::Allow).await;

    // Another answer: a draft again, and a new request.
    save(f.ctx(), &first, form("Something else", "no", ""))
        .await
        .unwrap();
    assert_eq!(f.state(&first).await, ApplicationState::Draft);
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    let waiting = submit(f.ctx(), &first).await.unwrap();
    assert_eq!(waiting.state, ApplicationState::AwaitingGuardian);
    assert_eq!(f.asked().await.len(), 2);

    // Another credential.
    f.answer(&first, GuardianAnswer::Allow).await;
    stage(f.ctx(), HOLDER, &first, "cred-2", 14).await.unwrap();
    assert_eq!(f.state(&first).await, ApplicationState::Draft);
    submit(f.ctx(), &first).await.unwrap();
    assert_eq!(f.state(&first).await, ApplicationState::AwaitingGuardian);
    assert_eq!(f.submissions(), 0);
}

#[tokio::test]
async fn another_share_length_asks_again() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.answer(&id, GuardianAnswer::Allow).await;
    f.sql("UPDATE applications SET share_days = 30").await;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    submit(f.ctx(), &id).await.unwrap();
    assert_eq!(f.state(&id).await, ApplicationState::AwaitingGuardian);
    assert_eq!(f.submissions(), 0);
}

#[tokio::test]
async fn a_newer_version_of_the_opening_asks_again() {
    let f = Fixture::supervised(16).await;
    f.listing_names("example.org", None).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.answer(&id, GuardianAnswer::Allow).await;
    f.sql("UPDATE opportunities SET version_id = 'v-next'")
        .await;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    assert_eq!(f.submissions(), 0);
}

#[tokio::test]
async fn declined_or_expired_leaves_an_editable_draft() {
    for expire in [false, true] {
        let f = Fixture::supervised(16).await;
        let id = f.drafted().await;
        submit(f.ctx(), &id).await.unwrap();
        let expected = if expire {
            f.sql("UPDATE guardian_approval_requests SET expires_at = '2020-01-01T00:00:00Z'")
                .await;
            submit_approved(f.ctx(), None).await.unwrap();
            GuardianRequestStatus::Expired
        } else {
            f.answer(&id, GuardianAnswer::Decline).await;
            GuardianRequestStatus::Declined
        };
        assert_eq!(f.asked().await[0].status, expected);
        assert_eq!(f.state(&id).await, ApplicationState::Draft);
        let detail = save(f.ctx(), &id, form("Another try", "no", ""))
            .await
            .unwrap();
        assert_eq!(detail.form.answers["why"], "Another try");
        assert_eq!(detail.shares.len(), 1, "the credential is still on it");
        assert_eq!(f.submissions(), 0);
    }
}

#[tokio::test]
async fn a_guardian_taking_approval_back_withdraws_the_application() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.answer(&id, GuardianAnswer::Allow).await;
    submit_approved(f.ctx(), None).await.unwrap();
    f.answer(&id, GuardianAnswer::Withdraw).await;
    assert_eq!(f.state(&id).await, ApplicationState::WithdrawPending);
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
    assert_eq!(f.portal.lock().unwrap().status, "withdrawn");
}

#[tokio::test]
async fn an_approval_taken_back_before_sending_sends_nothing() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.answer(&id, GuardianAnswer::Allow).await;
    f.answer(&id, GuardianAnswer::Withdraw).await;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    assert_eq!(f.submissions(), 0);
}

#[tokio::test]
async fn a_learner_withdraws_without_asking() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    withdraw(f.ctx(), &id).await.unwrap();
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
    assert_eq!(f.asked().await[0].status, GuardianRequestStatus::Cancelled);
}

#[tokio::test]
async fn at_eighteen_an_application_is_submitted_directly_even_one_that_waited() {
    let f = Fixture::supervised(16).await;
    let id = f.drafted().await;
    submit(f.ctx(), &id).await.unwrap();
    f.ctx()
        .db("test.birthday", |c| {
            crate::outbound::tests::holder_aged(c, 18);
            Ok(())
        })
        .await
        .unwrap();
    let submitted = submit(f.ctx(), &id).await.unwrap();
    assert_eq!(submitted.state, ApplicationState::Submitted);

    let adult = Fixture::new(true).await;
    let id = adult.drafted().await;
    let submitted = submit(adult.ctx(), &id).await.unwrap();
    assert_eq!(submitted.state, ApplicationState::Submitted);
    assert!(adult.asked().await.is_empty());
}

impl Fixture {
    /// An application a guardian allowed, not sent yet.
    async fn allowed(&self) -> String {
        let id = self.drafted().await;
        submit(self.ctx(), &id).await.unwrap();
        self.answer(&id, GuardianAnswer::Allow).await;
        id
    }

    fn hold(&self) -> Arc<Hold> {
        let hold = Arc::new(Hold::default());
        self.portal.lock().unwrap().hold = Some(hold.clone());
        hold
    }

    fn cloud_status(&self) -> String {
        self.portal.lock().unwrap().status.clone()
    }
}

#[tokio::test]
async fn a_submission_whose_answer_was_lost_is_found_again() {
    let f = Fixture::new(true).await;
    let id = f.drafted().await;
    {
        let mut portal = f.portal.lock().unwrap();
        portal.lose_submit = true;
        portal.unreadable = true;
    }
    assert!(submit(f.ctx(), &id).await.is_err());
    // Not a draft to edit while nobody knows whether Cloud has it.
    assert!(save(f.ctx(), &id, form("Another", "no", "")).await.is_err());
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 1);

    f.portal.lock().unwrap().unreadable = false;
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.application.state, ApplicationState::Submitted);
    assert!(detail.application.submitted_at.is_some());
    assert_eq!(detail.shares[0].phase, SharePhase::Shared);
    assert_eq!(f.submissions(), 1);
}

#[tokio::test]
async fn a_submission_cloud_never_got_is_a_draft_again() {
    let f = Fixture::new(true).await;
    let id = f.drafted().await;
    // Recorded as being sent, then the app closed.
    f.ctx()
        .db("test.prepare", {
            let id = id.clone();
            move |c| guardian::prepare(c, &id, chrono::Utc::now()).map(drop)
        })
        .await
        .unwrap();
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    save(f.ctx(), &id, form("Another", "no", "")).await.unwrap();
    submit(f.ctx(), &id).await.unwrap();
    assert_eq!(f.state(&id).await, ApplicationState::Submitted);
}

#[tokio::test]
async fn approval_taken_back_while_the_answer_is_unknown_withdraws_what_cloud_has() {
    for by_sync in [false, true] {
        let f = Fixture::supervised(16).await;
        let id = f.allowed().await;
        {
            let mut portal = f.portal.lock().unwrap();
            portal.lose_submit = true;
            portal.unreadable = true;
        }
        assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
        f.answer(&id, GuardianAnswer::Withdraw).await;
        assert_eq!(f.cloud_status(), "submitted");
        f.portal.lock().unwrap().unreadable = false;
        if by_sync {
            sync(f.ctx(), &id).await.unwrap();
        } else {
            retry_pending(f.ctx()).await.unwrap();
        }
        assert_eq!(f.cloud_status(), "withdrawn");
        assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
    }
}

#[tokio::test]
async fn approval_taken_back_while_the_application_is_sent_withdraws_it() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    let hold = f.hold();
    let (sent, ()) = tokio::join!(submit_approved(f.ctx(), None), async {
        hold.arrived.notified().await;
        f.answer(&id, GuardianAnswer::Withdraw).await;
        hold.release.notify_one();
    });
    sent.unwrap();
    retry_pending(f.ctx()).await.unwrap();
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
}

#[tokio::test]
async fn approval_taken_back_from_a_submission_cloud_never_got_leaves_a_draft() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    f.ctx()
        .db("test.prepare", {
            let id = id.clone();
            move |c| guardian::prepare(c, &id, chrono::Utc::now()).map(drop)
        })
        .await
        .unwrap();
    let before = f.portal.lock().unwrap().revision;
    f.answer(&id, GuardianAnswer::Withdraw).await;
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    assert_eq!(f.submissions(), 0);
    // What was being sent no longer matches the draft's revision.
    assert!(f.portal.lock().unwrap().revision > before);
}

#[tokio::test]
async fn a_submission_seen_on_cloud_without_a_standing_approval_is_withdrawn() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    f.answer(&id, GuardianAnswer::Withdraw).await;
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    f.portal.lock().unwrap().status = "submitted".into();
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(detail.application.state, ApplicationState::Withdrawn);
    assert_eq!(
        detail.application.public_stage.as_deref(),
        Some("withdrawn")
    );
}

#[tokio::test]
async fn a_submission_cloud_gives_no_date_for_is_still_one() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    f.answer(&id, GuardianAnswer::Withdraw).await;
    {
        let mut portal = f.portal.lock().unwrap();
        portal.status = "submitted".into();
        portal.undated = true;
    }
    sync(f.ctx(), &id).await.unwrap();
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
}

#[tokio::test]
async fn an_allowed_application_that_ended_on_cloud_is_over_here_and_not_sent_again() {
    for (status, expected) in [
        ("closed", ApplicationState::Closed),
        ("withdrawn", ApplicationState::Withdrawn),
        ("gone", ApplicationState::Withdrawn),
    ] {
        for newer in [false, true] {
            let f = Fixture::supervised(16).await;
            let id = f.allowed().await;
            {
                let mut portal = f.portal.lock().unwrap();
                match status {
                    "gone" => portal.token_hash = None,
                    status => portal.status = status.into(),
                }
                portal.revision += i64::from(newer);
            }
            // The learner's pages are told to read it again.
            assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 1);
            let detail = f.ctx().detail(&id).await.unwrap();
            assert_eq!(detail.application.state, expected, "{status} {newer}");
            assert!(detail.application.submitted_at.is_none());
            assert!(detail.shares.iter().all(|s| s.phase == SharePhase::Revoked));
            let sent = f.submissions();
            let asked = f.requests();
            assert_eq!(sent, 1);
            assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
            assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
            assert_eq!(f.requests(), asked);
        }
    }
}

#[tokio::test]
async fn an_application_that_ended_while_a_guardian_is_asked_takes_the_request_back() {
    for (status, expected) in [
        ("closed", ApplicationState::Closed),
        ("gone", ApplicationState::Withdrawn),
    ] {
        let f = Fixture::supervised(16).await;
        let id = f.drafted().await;
        submit(f.ctx(), &id).await.unwrap();
        {
            let mut portal = f.portal.lock().unwrap();
            match status {
                "gone" => portal.token_hash = None,
                status => portal.status = status.into(),
            }
        }
        let (detail, _) = sync(f.ctx(), &id).await.unwrap();
        assert_eq!(detail.application.state, expected, "{status}");
        assert_eq!(f.asked().await[0].status, GuardianRequestStatus::Cancelled);
    }
}

#[tokio::test]
async fn a_submission_that_arrives_after_its_outcome_was_settled_is_refused() {
    for years in [16, 30] {
        let f = Fixture::supervised(years).await;
        let id = match years {
            16 => f.allowed().await,
            _ => f.drafted().await,
        };
        let id2 = id.clone();
        let prepared = f
            .ctx()
            .db("test.prepare", move |c| {
                guardian::prepare(c, &id2, chrono::Utc::now())
            })
            .await
            .unwrap();
        let guardian::Submission::Send(late) = prepared else {
            panic!("it may be sent")
        };
        assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
        let submission = Change::Submit {
            form: &late.held.form,
            staged: &[],
            permit: &late.permit,
        };
        assert!(portal(&late.held)
            .change(&submission, late.key, late.held.revision)
            .await
            .is_err());
        assert_eq!(f.cloud_status(), "draft");
        // It is sent as it stands now.
        submit(f.ctx(), &id).await.unwrap();
        assert_eq!(f.state(&id).await, ApplicationState::Submitted);
    }
}

#[tokio::test]
async fn an_application_is_taken_back_at_every_age() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    submit_approved(f.ctx(), None).await.unwrap();
    let share = f.ctx().detail(&id).await.unwrap().shares[0].id.clone();
    f.ctx()
        .db("test.age", |c| {
            crate::outbound::tests::holder_aged(c, 15);
            Ok(())
        })
        .await
        .unwrap();
    let stopped = revoke_share(f.ctx(), &id, &share).await.unwrap();
    assert_eq!(stopped.phase, SharePhase::Revoked);
    let withdrawn = withdraw(f.ctx(), &id).await.unwrap();
    assert_eq!(withdrawn.state, ApplicationState::Withdrawn);
    assert_eq!(f.cloud_status(), "withdrawn");
}

#[tokio::test]
async fn a_learner_withdrawing_while_the_application_is_sent_withdraws_it() {
    let f = Fixture::new(true).await;
    let id = f.drafted().await;
    f.portal.lock().unwrap().refuse_withdraw = true;
    let hold = f.hold();
    let (sent, ()) = tokio::join!(submit(f.ctx(), &id), async {
        hold.arrived.notified().await;
        let pending = withdraw(f.ctx(), &id).await.unwrap();
        assert_eq!(pending.state, ApplicationState::WithdrawPending);
        f.portal.lock().unwrap().refuse_withdraw = false;
        hold.release.notify_one();
    });
    sent.unwrap();
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
    assert!(f.portal.lock().unwrap().shared.is_empty());
}

#[tokio::test]
async fn an_edit_waits_for_the_submission_and_two_passes_send_once() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    let hold = f.hold();
    let edit = save(f.ctx(), &id, form("Another", "no", ""));
    let release = async {
        hold.arrived.notified().await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        hold.release.notify_waiters();
        hold.release.notify_one();
    };
    let late = async {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        tokio::join!(edit, submit_approved(f.ctx(), None))
    };
    let (first, (edited, second), ()) = tokio::join!(submit_approved(f.ctx(), None), late, release);
    first.unwrap();
    second.unwrap();
    assert_eq!(edited.unwrap_err(), errors::WRONG_STATE);
    assert_eq!(f.submissions(), 1);
    assert_eq!(f.state(&id).await, ApplicationState::Submitted);
    let sent = f.portal.lock().unwrap().submitted.clone().unwrap();
    assert_eq!(sent["data"]["answers"]["why"], "Because");
}

#[tokio::test]
async fn a_conflict_decides_again_from_what_the_draft_holds_now() {
    // Changed elsewhere: the content the guardian allowed is not the draft's.
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    {
        let mut portal = f.portal.lock().unwrap();
        portal.revision += 1;
        portal.form["answers"]["why"] = json!("Changed elsewhere");
    }
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
    assert_eq!(f.cloud_status(), "draft");
    let detail = f.ctx().detail(&id).await.unwrap();
    assert_eq!(detail.application.state, ApplicationState::Draft);
    assert_eq!(detail.form.answers["why"], "Changed elsewhere");

    // Only the revision moved: what was allowed is sent.
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    f.portal.lock().unwrap().revision += 1;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 1);
    assert_eq!(f.state(&id).await, ApplicationState::Submitted);
}

#[tokio::test]
async fn shares_stay_known_when_cloud_cannot_list_them_yet() {
    let f = Fixture::new(true).await;
    let id = f.drafted().await;
    f.portal.lock().unwrap().lose_disclosures = true;
    submit(f.ctx(), &id).await.unwrap();
    assert_eq!(f.state(&id).await, ApplicationState::Submitted);
    assert_eq!(f.ctx().detail(&id).await.unwrap().shares.len(), 1);
    f.portal.lock().unwrap().lose_disclosures = false;
    let (detail, _) = sync(f.ctx(), &id).await.unwrap();
    assert_eq!(detail.shares[0].phase, SharePhase::Shared);
    let share = detail.shares[0].id.clone();
    let stopped = revoke_share(f.ctx(), &id, &share).await.unwrap();
    assert_eq!(stopped.phase, SharePhase::Revoked);
}

impl Fixture {
    /// The last guardian ends their link, as their device says it.
    async fn guardian_leaves(&self) {
        self.ctx()
            .taking_back()
            .db("test.leave", |c| {
                crate::p2p::guardian::apply_revocation(c, "link")
            })
            .await
            .unwrap();
        let waiting = self
            .ctx()
            .taking_back()
            .db("test.waiting", |c| {
                crate::outbound::active(c).map(|a| !a).map_err(Into::into)
            })
            .await
            .unwrap();
        assert!(waiting);
    }

    /// Another guardian links and activates the profile again.
    async fn guardian_joins(&self) {
        self.sql(
            "INSERT INTO guardian_links (id, side, peer_did, peer_display_name, shared_key, status) \
                 VALUES ('link-2', 'ward', 'did:key:zOther', 'Jo', zeroblob(32), 'active'); \
             UPDATE local_identity SET activation_state = 'active'",
        )
        .await;
    }

    /// What was asked of Cloud since `from`, by path and action.
    fn asked_of_cloud(&self, from: usize) -> Vec<(String, String)> {
        self.portal.lock().unwrap().requests[from..]
            .iter()
            .map(|(path, body)| {
                let action = body["action"].as_str().unwrap_or_default();
                (path.clone(), action.to_string())
            })
            .collect()
    }

    fn requests(&self) -> usize {
        self.portal.lock().unwrap().requests.len()
    }
}

#[tokio::test]
async fn an_owed_withdrawal_goes_out_while_the_profile_waits_for_a_guardian() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 1);
    f.portal.lock().unwrap().refuse_withdraw = true;
    f.answer(&id, GuardianAnswer::Withdraw).await;
    assert_eq!(take_back(f.ctx()).await.unwrap(), 1);
    f.guardian_leaves().await;
    f.portal.lock().unwrap().refuse_withdraw = false;
    let from = f.requests();
    assert_eq!(take_back(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
    assert_eq!(
        f.asked_of_cloud(from),
        [("change".into(), "withdraw".into())]
    );
}

#[tokio::test]
async fn a_stopped_share_goes_out_while_the_profile_waits_for_a_guardian() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    submit_approved(f.ctx(), None).await.unwrap();
    let share = f.ctx().detail(&id).await.unwrap().shares[0].id.clone();
    f.portal.lock().unwrap().refuse_revoke = true;
    revoke_share(f.ctx(), &id, &share).await.unwrap();
    f.guardian_leaves().await;
    f.portal.lock().unwrap().refuse_revoke = false;
    assert_eq!(take_back(f.ctx()).await.unwrap(), 0);
    assert!(f.portal.lock().unwrap().shared.is_empty());
    // The application itself was sent with an approval and stays.
    assert_eq!(f.cloud_status(), "submitted");
}

#[tokio::test]
async fn a_submission_found_on_cloud_while_the_profile_waits_is_withdrawn() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    {
        let mut portal = f.portal.lock().unwrap();
        portal.lose_submit = true;
        portal.unreadable = true;
    }
    submit_approved(f.ctx(), None).await.unwrap();
    f.guardian_leaves().await;
    assert_eq!(take_back(f.ctx()).await.unwrap(), 1);
    f.portal.lock().unwrap().unreadable = false;
    assert_eq!(take_back(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.cloud_status(), "withdrawn");
    assert_eq!(f.state(&id).await, ApplicationState::Withdrawn);
}

#[tokio::test]
async fn a_waiting_profile_only_reads_and_withdraws() {
    let f = Fixture::supervised(16).await;
    let id = f.allowed().await;
    f.ctx()
        .db("test.prepare", {
            let id = id.clone();
            move |c| guardian::prepare(c, &id, chrono::Utc::now()).map(drop)
        })
        .await
        .unwrap();
    f.guardian_leaves().await;
    let from = f.requests();
    // Cloud has a draft: it is not saved again, and what became of the
    // submission is found out once the profile is active.
    assert_eq!(take_back(f.ctx()).await.unwrap(), 1);
    assert_eq!(f.asked_of_cloud(from), [("read".into(), String::new())]);

    assert!(submit(f.ctx(), &id).await.is_err());
    assert!(submit_approved(f.ctx(), None).await.is_err());
    assert!(save(f.ctx(), &id, form("a", "no", "")).await.is_err());
    assert!(stage(f.ctx(), HOLDER, &id, "cred-2", 14).await.is_err());
    let held = f.ctx().taking_back().held(&id).await.unwrap();
    let p = portal(&held);
    let key = Uuid::new_v4();
    assert!(p
        .change(&Change::Save(&held.form), key, held.revision)
        .await
        .is_err());
    assert!(p.stage(key, "{}", 14).await.is_err());
    assert!(p.preview("{}").await.is_err());
    assert!(p.report_no_show(key).await.is_err());
    assert!(f
        .asked_of_cloud(from)
        .iter()
        .all(|(path, _)| path == "read"));

    f.guardian_joins().await;
    assert_eq!(retry_pending(f.ctx()).await.unwrap(), 0);
    assert_eq!(f.state(&id).await, ApplicationState::Draft);
    assert_eq!(f.submissions(), 0);
}

#[tokio::test]
async fn an_unsent_application_needs_a_new_approval_once_the_guardian_who_allowed_it_left() {
    // Whether or not another guardian is linked all along.
    for another in [false, true] {
        let f = Fixture::supervised(16).await;
        let id = f.allowed().await;
        if another {
            f.guardian_joins().await;
            f.sql("DELETE FROM guardian_approval_deliveries").await;
            f.ctx()
                .db("test.leave", |c| {
                    crate::p2p::guardian::apply_revocation(c, "link")
                })
                .await
                .unwrap();
        } else {
            f.guardian_leaves().await;
            f.guardian_joins().await;
        }
        assert_eq!(submit_approved(f.ctx(), None).await.unwrap(), 0);
        assert_eq!(f.submissions(), 0);
        assert_eq!(f.state(&id).await, ApplicationState::Draft);
        // Sending it asks the guardian who is linked now.
        submit(f.ctx(), &id).await.unwrap();
        assert_eq!(f.state(&id).await, ApplicationState::AwaitingGuardian);
        assert_eq!(f.submissions(), 0);
        let asked = f.asked().await;
        assert!(asked
            .iter()
            .any(|r| r.status == GuardianRequestStatus::Pending));
    }
}
