//! The apply and withdraw flows against a local stand-in for Cloud's portal
//! routes, asserting what the learner and the employer would observe.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use super::*;
use crate::db::Database;
use crate::domain::application::SharePhase;
use crate::profile::operations::ProfileOperations;
use crate::settings::{registry::keys, SettingsStore};

const HOLDER: &str = "did:key:z6MkHolder";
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
    requests: Vec<(String, Value)>,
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
            ("timeline", _) => (
                200,
                json!({
                    "status": self.status,
                    "receiptId": "ABCD-EFGH-JKMN",
                    "submittedAt": "2026-12-20T10:00:00Z",
                    "currentStage": {"key": "submitted", "label": "Submitted"},
                    "events": [{"label": "Submitted", "detail": null, "at": "2026-12-20T10:00:00Z"}],
                }),
            ),
            ("change", action) => {
                if body["expectedRevision"].as_i64() != Some(self.revision) {
                    return (
                        409,
                        json!({"code": "revision_conflict", "currentRevision": self.revision}),
                    );
                }
                match action {
                    "save" => self.form = body["data"].clone(),
                    "submit" => {
                        self.submitted = Some(body.clone());
                        self.status = "submitted".into();
                        for (_, credential) in self.staged.drain(..) {
                            self.shared.push((Uuid::new_v4(), credential));
                        }
                    }
                    "withdraw" if self.refuse_withdraw => return (503, json!({})),
                    "withdraw" => {
                        self.status = "withdrawn".into();
                        self.shared.clear();
                    }
                    _ => return (400, json!({})),
                }
                self.revision += 1;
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
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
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
        Ctx {
            executor: &self.executor,
            lease: &self.lease,
            workload: DatabaseWorkload::Learner,
        }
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
        submit(self.ctx(), HOLDER, &id).await.unwrap();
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

    let application = submit(f.ctx(), HOLDER, &id).await.unwrap();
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
    let detail = sync(f.ctx(), &id).await.unwrap();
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
