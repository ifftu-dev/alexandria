//! Host-seam tests for record shares: an organisation's request reaches a
//! learner with learning records, the learner approves some of it through
//! the grant path, the background pass sends signed batches to the
//! organisation's hosted service (a small in-process stand-in), and
//! narrowing or revoking the grant changes what is sent. On a supervised
//! profile a guardian allows the grant before any of that happens.

use alexandria_studio::xapi;
use alexandria_verify::access::{
    self, AccessRequest, GrantAction, GrantStatement, RecordAccount, RecordKind,
};
use chrono::Duration;
use ed25519_dalek::SigningKey;
use serde_json::Value;

use super::shares::{self, RecordBatch, ShareApproval};
use super::tests::{
    actor_names, did, ids, t0, Learner, LEARNER_SEED, UNIT_OBJECT, UNIT_PSEUDONYM,
    UNIT_REGISTRATION,
};
use super::xapi_stub::XapiStub;
use super::*;
use crate::domain::guardian_approval::{
    GrantAsk, GrantRecordsAsk, GrantSkillAsk, GuardianAnswer, GuardianRequestStatus,
};
use crate::domain::record_sending::{IdentifierChoice, RecordShareDecision};
use crate::guardian_approval::grants::{self, Due, GrantChange, GrantChoices};
use crate::settings::{registry::keys, SettingsStore};

const ORG_DOMAIN: &str = "hr.example.org";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[LEARNER_SEED; 32])
}

fn hr_account() -> RecordAccount {
    RecordAccount {
        home_page: "https://hr.example.org/people".into(),
        name: "E-1042".into(),
    }
}

/// What the organisation's hosted service sends the learner: records from
/// both courses, per-answer detail included, its HR identifier proposed.
fn request(learner: &Learner) -> AccessRequest {
    AccessRequest {
        id: "6f1d0c52-3a8e-4f7b-9d2a-0c1e5b7a9f10".into(),
        audience: alexandria_verify::org::audience(ORG_DOMAIN),
        nonce: "2b7e1516-28ae-4d2a-abf7-158809cf4f3c".into(),
        organization: "Example Org".into(),
        subject_did: learner.did.clone(),
        skill_ids: Vec::new(),
        purpose: "Mandatory safety training reporting".into(),
        network_id: "preprod".into(),
        created_at: t0().timestamp() - 60,
        expires_at: t0().timestamp() + 14 * 86_400,
        records: Some(access::RecordScope {
            course_ids: vec![learner.course.clone(), learner.other_course.clone()],
            kinds: vec![RecordKind::Completion, RecordKind::Interaction],
            account: Some(hr_account()),
        }),
    }
}

fn decision(
    courses: &[&str],
    interactions: bool,
    identifier: IdentifierChoice,
) -> RecordShareDecision {
    RecordShareDecision {
        course_ids: courses.iter().map(|c| c.to_string()).collect(),
        include_interactions: interactions,
        identifier,
    }
}

/// The learner approves: what `org_grant` does, minus the request to the
/// hosted service. The grant statement is built, checked against the
/// request and signed, the grant is stored with the service's address, and
/// the share is set up to send.
fn approve(
    learner: &Learner,
    service: &XapiStub,
    request: &AccessRequest,
    choice: &RecordShareDecision,
) -> GrantStatement {
    let grant_id = uuid::Uuid::new_v4().to_string();
    let ShareApproval { records, entry } = shares::approval(
        request,
        choice,
        &grant_id,
        &learner.secret,
        &learner.did,
        t0(),
    )
    .expect("approval");
    let statement = shares::grant_statement(
        request,
        &grant_id,
        Vec::new(),
        false,
        Some(records),
        t0().timestamp(),
    );
    access::check_answers(request, &statement, t0().timestamp()).expect("answers the request");
    let signed = access::sign(&statement, &crate::crypto::did::test_hybrid(&key())).expect("sign");
    access::verify(&signed, t0().timestamp()).expect("verifies");
    learner.with_conn(|conn| {
        conn.execute(
            "INSERT INTO org_grants (grant_id, cloud_url, org_domain, org_name, purpose, \
             skill_ids_json, sync, statement_json, granted_at) \
             VALUES (?1, ?2, ?3, 'Example Org', ?4, '[]', 0, ?5, ?6)",
            rusqlite::params![
                grant_id,
                service.base(),
                ORG_DOMAIN,
                request.purpose,
                serde_json::to_string(&statement).unwrap(),
                t0().timestamp()
            ],
        )
        .unwrap();
        shares::approve(conn, &entry, t0()).expect("set up the share");
    });
    statement
}

async fn pass(learner: &Learner, at: chrono::DateTime<chrono::Utc>) -> BatchOutcome {
    shares::send_pending(&learner.db, &crate::crypto::did::test_hybrid(&key()), at)
        .await
        .expect("pass")
}

fn courses_of(statements: &[Value]) -> Vec<String> {
    statements
        .iter()
        .map(|s| s["object"]["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_request_alone_sends_nothing_and_the_consent_screen_shows_what_it_asks() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);

    let offer = learner
        .with_conn(|conn| shares::offer(conn, &request, &learner.secret, &learner.did))
        .unwrap()
        .expect("the request asks for records");
    pass(&learner, t0()).await;
    assert!(
        service.requests().is_empty(),
        "nothing is sent before approval"
    );

    let titles: Vec<_> = offer.courses.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["Warehouse safety", "Forklift basics"]);
    assert!(offer.interactions_requested);
    assert_eq!(offer.proposed_account, Some(hr_account()));
    assert_eq!(
        offer.real_did_actor,
        learner.did.trim_start_matches("did:peer:4")
    );
    assert_ne!(offer.pairwise_actor, offer.real_did_actor);
}

#[tokio::test]
async fn the_learner_may_approve_a_narrower_scope_and_only_that_is_sent() {
    let learner = Learner::new().await;
    let interaction = learner.add_interaction_record();
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    let offer = learner
        .with_conn(|conn| shares::offer(conn, &request, &learner.secret, &learner.did))
        .unwrap()
        .unwrap();

    // One of the two courses, completion records only, derived identifier.
    let statement = approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], false, IdentifierChoice::Pairwise),
    );
    let granted = statement.records.clone().unwrap();
    assert_eq!(granted.course_ids, vec![learner.course.clone()]);
    assert_eq!(granted.kinds, vec![RecordKind::Completion]);
    assert_eq!(
        granted.account.as_ref().map(|a| a.name.as_str()),
        Some(offer.pairwise_actor.as_str()),
        "the grant names the identifier the consent screen showed"
    );
    assert!(
        service.requests().is_empty(),
        "approval itself sends no records"
    );

    let outcome = pass(&learner, t0()).await;
    let sent = service.accepted();
    assert_eq!(outcome.sent, 4);
    let course_records: Vec<String> = learner
        .record_ids(&learner.course)
        .into_iter()
        .filter(|id| *id != interaction)
        .collect();
    let label = shares::label(&request);
    let expected: Vec<String> = course_records
        .iter()
        .map(|id| {
            xapi::Recipient::pairwise(&learner.secret, &label)
                .unwrap()
                .statement_id(id)
        })
        .collect();
    assert_eq!(
        ids(&sent),
        expected,
        "the other course and the response stay home"
    );
    assert!(actor_names(&sent)
        .iter()
        .all(|n| n == &offer.pairwise_actor));
    assert!(
        !serde_json::to_string(&sent).unwrap().contains(&learner.did),
        "the learner's DID is not in the records"
    );

    let batches = service.batches();
    assert_eq!(batches.len(), 1);
    let batch: RecordBatch = serde_json::from_value(batches[0]["batch"].clone()).unwrap();
    assert_eq!(batch.grant_id, statement.grant_id);
    assert_eq!(batch.subject_did, learner.did);
    assert_eq!(batch.format, shares::RECORD_BATCH_FORMAT);
    assert_eq!(
        batches[0]["subject_did_document"].as_str(),
        Some(crate::crypto::did::test_hybrid(&key()).long_did().as_str()),
        "the service reads the subject's key out of the long form"
    );
}

#[tokio::test]
async fn an_approved_proposed_account_is_what_records_carry() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    let statement = approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.other_course], false, IdentifierChoice::Proposed),
    );
    assert_eq!(statement.records.unwrap().account, Some(hr_account()));
    pass(&learner, t0()).await;
    let sent = service.accepted();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["actor"]["account"]["homePage"],
        "https://hr.example.org/people"
    );
    assert_eq!(sent[0]["actor"]["account"]["name"], "E-1042");
}

#[tokio::test]
async fn an_approval_cannot_reach_past_the_request() {
    let learner = Learner::new().await;
    let mut request = request(&learner);
    let approval = |request: &AccessRequest, choice: RecordShareDecision| {
        shares::approval(
            request,
            &choice,
            "grant",
            &learner.secret,
            &learner.did,
            t0(),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    };
    let stranger = "dd".repeat(32);
    let refused = approval(
        &request,
        decision(&[&stranger], false, IdentifierChoice::Pairwise),
    )
    .unwrap_err();
    assert!(refused.starts_with("invalid_scope:"), "{refused}");
    assert!(approval(&request, decision(&[], false, IdentifierChoice::Pairwise)).is_err());

    request.records.as_mut().unwrap().kinds = vec![RecordKind::Completion];
    request.records.as_mut().unwrap().account = None;
    assert!(
        approval(
            &request,
            decision(&[&learner.course], true, IdentifierChoice::Pairwise)
        )
        .is_err(),
        "per-answer records were not asked for"
    );
    assert!(
        approval(
            &request,
            decision(&[&learner.course], false, IdentifierChoice::Proposed)
        )
        .is_err(),
        "no account was proposed"
    );
    request.records = None;
    assert!(approval(
        &request,
        decision(&[&learner.course], false, IdentifierChoice::Pairwise)
    )
    .is_err());
}

#[tokio::test]
async fn narrowing_a_share_stops_sending_what_falls_outside_it() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    let current = approve(
        &learner,
        &service,
        &request,
        &decision(
            &[&learner.course, &learner.other_course],
            true,
            IdentifierChoice::Pairwise,
        ),
    );

    let (next, scope) = shares::narrowed(
        &current,
        vec![learner.other_course.clone()],
        false,
        t0().timestamp() + 10,
    )
    .expect("narrowed");
    assert_eq!(next.action, GrantAction::Update);
    access::check_follows(&current, &next).expect("an update that narrows");
    access::verify(
        &access::sign(&next, &crate::crypto::did::test_hybrid(&key())).unwrap(),
        t0().timestamp() + 10,
    )
    .unwrap();
    learner.with_conn(|conn| shares::narrow(conn, &current.grant_id, &scope).unwrap());

    pass(&learner, t0()).await;
    let sent = service.accepted();
    assert_eq!(
        sent.len(),
        1,
        "only the other course's registration is left"
    );
    assert!(courses_of(&sent)[0].contains(&learner.other_course));

    // Widening is not narrowing.
    let widened = shares::narrowed(
        &next,
        vec![learner.course.clone(), learner.other_course.clone()],
        false,
        t0().timestamp() + 20,
    );
    assert!(widened.is_err());
}

#[tokio::test]
async fn revoking_a_share_stops_further_sends() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    let grant = approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], true, IdentifierChoice::Pairwise),
    );
    pass(&learner, t0()).await;
    assert_eq!(service.accepted().len(), 4);

    learner.with_conn(|conn| assert!(shares::stop(conn, &grant.grant_id).unwrap()));
    learner.add_interaction_record();
    pass(&learner, t0() + Duration::minutes(5)).await;
    assert_eq!(
        service.accepted().len(),
        4,
        "nothing is sent after revoking"
    );
}

#[tokio::test]
async fn a_revoked_grant_sends_nothing_even_if_its_share_lingers() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    let grant = approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], false, IdentifierChoice::Pairwise),
    );
    learner.with_conn(|conn| {
        conn.execute(
            "UPDATE org_grants SET revoked_at = ?2 WHERE grant_id = ?1",
            rusqlite::params![grant.grant_id, t0().timestamp()],
        )
        .unwrap();
    });
    pass(&learner, t0()).await;
    assert!(service.requests().is_empty());
}

#[tokio::test]
async fn shares_wait_while_organisations_are_switched_off() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], false, IdentifierChoice::Pairwise),
    );
    learner.with_conn(|conn| SettingsStore::set(conn, keys::ORGANISATIONS_ENABLED, false).unwrap());
    pass(&learner, t0()).await;
    assert!(service.requests().is_empty());

    learner.with_conn(|conn| SettingsStore::set(conn, keys::ORGANISATIONS_ENABLED, true).unwrap());
    assert_eq!(pass(&learner, t0()).await.sent, 4);
}

#[tokio::test]
async fn a_refused_batch_is_visible_and_logged_as_a_share() {
    let learner = Learner::new().await;
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], false, IdentifierChoice::Pairwise),
    );
    service.refuse(403, "{\"error\":\"share revoked\"}");
    let outcome = pass(&learner, t0()).await;
    assert_eq!(outcome.failed, 4);
    let log = learner.access_log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].recipient_kind, RecipientKind::Share);
    assert_eq!(log[0].recipient_name, "Example Org");
    assert!(!log[0].accepted);
    assert!(log[0].detail.as_deref().unwrap_or_default().contains("403"));
}

#[test]
fn a_signed_batch_matches_the_shared_vector() {
    let vector = shares::tests_support::vector();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/record-share/signed-batch.json");
    if std::env::var("ALEXANDRIA_REGENERATE_VECTORS").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&vector).unwrap()),
        )
        .unwrap();
    }
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(&vector).unwrap(),
        "the batch wire format moved; regenerate and copy to the hosted service"
    );
    assert_eq!(on_disk["batch"]["subject_did"], did(LEARNER_SEED));
    assert!(
        super::xapi_stub::batch_signature_checks(&on_disk),
        "the signature checks from the JSON alone, as the service checks it"
    );
    let mut tampered = on_disk.clone();
    tampered["batch"]["grant_id"] = Value::from("another-grant");
    assert!(!super::xapi_stub::batch_signature_checks(&tampered));
}

// A supervised learner's grants (learning standards follow-ups, ticket 07):
// the guardian allows them before anything is signed or sent.

const SKILLS: [&str; 2] = ["skill-fractions", "skill-ratios"];

/// The request, asking for skills, records or both.
fn mixed_request(learner: &Learner, skills: bool, records: bool) -> AccessRequest {
    let mut request = request(learner);
    if skills {
        request.skill_ids = SKILLS.iter().map(|s| s.to_string()).collect();
    }
    if !records {
        request.records = None;
    }
    request
}

fn choices(request: &AccessRequest, records: Option<RecordShareDecision>) -> GrantChoices {
    GrantChoices {
        directory_url: "https://cloud.example.org".into(),
        request: request.clone(),
        org_proof: None,
        skill_ids: request.skill_ids.clone(),
        sync: false,
        records,
        grant_terms: None,
    }
}

fn grant_ask(choices: &GrantChoices) -> GrantAsk {
    GrantAsk {
        organisation: "Example Org".into(),
        domain: ORG_DOMAIN.into(),
        purpose: choices.request.purpose.clone(),
        skills: choices
            .skill_ids
            .iter()
            .map(|name| GrantSkillAsk {
                name: name.clone(),
                bloom_level: "apply".into(),
            })
            .collect(),
        keep_in_sync: choices.sync,
        records: choices.records.as_ref().map(|r| GrantRecordsAsk {
            course_titles: r.course_ids.clone(),
            include_interactions: r.include_interactions,
            identifier: "pairwise".into(),
            proposed_home_page: None,
        }),
    }
}

/// What `org_guardian_grants_finish` does with an allowed grant, minus the
/// request to the hosted service: signs the chosen answer, then stores it,
/// sets up its share and records it sent in one transaction.
fn send_allowed(
    learner: &Learner,
    service: &XapiStub,
    allowed: &Due,
    choices: &GrantChoices,
) -> GrantStatement {
    let grant_id = uuid::Uuid::new_v4().to_string();
    let approval = choices.records.as_ref().map(|choice| {
        shares::approval(
            &choices.request,
            choice,
            &grant_id,
            &learner.secret,
            &learner.did,
            t0(),
        )
        .expect("approval")
    });
    let statement = shares::grant_statement(
        &choices.request,
        &grant_id,
        choices.skill_ids.clone(),
        choices.sync,
        approval.as_ref().map(|a| a.records.clone()),
        t0().timestamp(),
    );
    access::check_answers(&choices.request, &statement, t0().timestamp())
        .expect("answers the request");
    access::sign(&statement, &crate::crypto::did::test_hybrid(&key())).expect("sign");
    learner.with_conn(|conn| {
        let tx = conn.unchecked_transaction().unwrap();
        conn.execute(
            "INSERT INTO org_grants (grant_id, cloud_url, org_domain, org_name, purpose, \
             skill_ids_json, sync, statement_json, granted_at) \
             VALUES (?1, ?2, ?3, 'Example Org', ?4, ?5, 0, ?6, ?7)",
            rusqlite::params![
                grant_id,
                service.base(),
                ORG_DOMAIN,
                choices.request.purpose,
                serde_json::to_string(&choices.skill_ids).unwrap(),
                serde_json::to_string(&statement).unwrap(),
                t0().timestamp()
            ],
        )
        .unwrap();
        if let Some(approval) = &approval {
            shares::approve(conn, &approval.entry, t0()).expect("set up the share");
        }
        grants::done(conn, allowed, Some(&grant_id)).unwrap();
        tx.commit().unwrap();
    });
    statement
}

fn grants_stored(learner: &Learner) -> i64 {
    learner.with_conn(|conn| {
        conn.query_row("SELECT COUNT(*) FROM org_grants", [], |row| row.get(0))
            .unwrap()
    })
}

fn guardian_request(learner: &Learner, id: &str) -> grants::GrantRequestView {
    learner.with_conn(|conn| {
        grants::list(conn, t0())
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .expect("listed")
    })
}

fn due(learner: &Learner, at: chrono::DateTime<chrono::Utc>) -> Vec<Due> {
    learner.with_conn(|conn| grants::due(conn, at).unwrap())
}

#[tokio::test]
async fn a_supervised_grant_waits_for_its_guardian_then_sends_what_was_chosen() {
    for (skills, records) in [(true, false), (false, true), (true, true)] {
        let learner = Learner::new().await;
        learner.link_guardian();
        let service = XapiStub::start(&["2.0.0"]).await;
        let request = mixed_request(&learner, skills, records);
        let choice =
            records.then(|| decision(&[&learner.course], false, IdentifierChoice::Pairwise));
        let chosen = choices(&request, choice);
        let asked = learner.with_conn(|conn| {
            assert!(crate::guardian_approval::supervised(conn).unwrap());
            assert!(grants::needs_guardian(true, GrantChange::Grant));
            grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap()
        });

        // Waiting: nothing signed, stored or sent, and nothing is due.
        pass(&learner, t0() + Duration::minutes(1)).await;
        assert_eq!(
            grants_stored(&learner),
            0,
            "skills {skills}, records {records}"
        );
        assert!(service.accepted().is_empty());
        assert!(due(&learner, t0()).is_empty());
        let waiting = guardian_request(&learner, &asked.id);
        assert_eq!(
            (waiting.state.as_str(), waiting.status),
            ("waiting", GuardianRequestStatus::Pending)
        );
        assert_eq!(waiting.payload.skills.len(), if skills { 2 } else { 0 });
        assert_eq!(waiting.payload.records.is_some(), records);
        // The same request cannot be asked about twice.
        learner.with_conn(|conn| {
            assert!(grants::ask(conn, &chosen, grant_ask(&chosen), t0()).is_err())
        });

        // Allowed: the grant carries what was chosen, and records follow.
        learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
        let due_now = due(&learner, t0() + Duration::minutes(2));
        let [Due::Grant {
            choices: allowed, ..
        }] = due_now.as_slice()
        else {
            panic!("{due_now:?}");
        };
        assert_eq!(**allowed, chosen);
        let statement = send_allowed(&learner, &service, &due_now[0], allowed);
        assert_eq!(statement.skill_ids.len(), if skills { 2 } else { 0 });
        assert_eq!(statement.records.is_some(), records);
        assert!(due(&learner, t0() + Duration::minutes(3)).is_empty());
        pass(&learner, t0() + Duration::minutes(4)).await;
        assert_eq!(!service.accepted().is_empty(), records);
        let done = guardian_request(&learner, &asked.id);
        assert_eq!(done.state, "done");
        assert_eq!(done.decided_by_name.as_deref(), Some("Priya"));
        learner.with_conn(|conn| {
            assert_eq!(
                grants::guardians_of(conn, &statement.grant_id)
                    .unwrap()
                    .allowed_by
                    .as_deref(),
                Some("Priya")
            )
        });
    }
}

#[tokio::test]
async fn a_grant_its_guardian_does_not_allow_keeps_nothing_and_stays_unanswered() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, true);
    let chosen = choices(
        &request,
        Some(decision(
            &[&learner.course],
            true,
            IdentifierChoice::Proposed,
        )),
    );
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Decline);

    assert!(due(&learner, t0()).is_empty());
    assert_eq!(grants_stored(&learner), 0);
    let declined = guardian_request(&learner, &asked.id);
    assert_eq!(
        (declined.state.as_str(), declined.status),
        ("closed", GuardianRequestStatus::Declined)
    );
    let kept: String = learner.with_conn(|conn| {
        conn.query_row(
            "SELECT choices_json FROM org_grant_requests WHERE request_id = ?1",
            [&asked.id],
            |row| row.get(0),
        )
        .unwrap()
    });
    assert_eq!(kept, "{}", "the learner's choices are deleted");
    // The access request itself was never answered, so it can be asked
    // about again.
    learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
}

#[tokio::test]
async fn an_allow_after_the_request_expired_sends_nothing_and_says_so() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, false);
    let chosen = choices(&request, None);
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    learner.with_conn(|conn| crate::guardian_approval::dismiss(conn, &asked.id).unwrap());

    // The learner's device next unlocks after the access request expired.
    let late = chrono::DateTime::from_timestamp(request.expires_at + 60, 0).unwrap();
    assert!(due(&learner, late).is_empty(), "nothing is sent");
    assert_eq!(grants_stored(&learner), 0);
    let lapsed = guardian_request(&learner, &asked.id);
    assert_eq!(lapsed.state, "lapsed", "it is listed again, as a notice");
}

#[tokio::test]
async fn a_request_nobody_answered_before_the_access_request_expired_reads_as_expired() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, false);
    let chosen = choices(&request, None);
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    let late = chrono::DateTime::from_timestamp(request.expires_at + 60, 0).unwrap();
    let listed = learner.with_conn(|conn| {
        grants::list(conn, late)
            .unwrap()
            .into_iter()
            .find(|r| r.id == asked.id)
            .unwrap()
    });
    assert_eq!(
        (listed.state.as_str(), listed.status),
        ("closed", GuardianRequestStatus::Expired)
    );
}

#[tokio::test]
async fn a_guardian_withdrawal_stops_sends_at_once_and_revokes_when_reachable() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = mixed_request(&learner, false, true);
    let chosen = choices(
        &request,
        Some(decision(
            &[&learner.course],
            true,
            IdentifierChoice::Pairwise,
        )),
    );
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    let due_now = due(&learner, t0());
    let statement = send_allowed(&learner, &service, &due_now[0], &chosen);
    pass(&learner, t0() + Duration::minutes(1)).await;
    let sent = service.accepted().len();
    assert!(sent > 0);

    // Offline: the withdrawal alone stops sending.
    learner.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    learner.add_interaction_record();
    pass(&learner, t0() + Duration::minutes(5)).await;
    assert_eq!(
        service.accepted().len(),
        sent,
        "nothing is sent after a withdrawal"
    );
    learner.with_conn(|conn| {
        assert!(grants::withdrawn(conn, &statement.grant_id).unwrap());
        let guardians = grants::guardians_of(conn, &statement.grant_id).unwrap();
        assert_eq!(
            (guardians.allowed_by, guardians.withdrawn_by.as_deref()),
            (None, Some("Priya"))
        );
        assert!(guardians.withdrawn_at.is_some());
    });

    // The revoke stays due until it reaches the organisation.
    let revoke = due(&learner, t0() + Duration::minutes(6));
    let [Due::Revoke { grant_id, .. }] = revoke.as_slice() else {
        panic!("{revoke:?}");
    };
    assert_eq!(grant_id, &statement.grant_id);
    learner.with_conn(|conn| grants::failed(conn, &revoke[0], "unreachable").unwrap());
    assert_eq!(due(&learner, t0() + Duration::minutes(7)).len(), 1);
    assert_eq!(
        guardian_request(&learner, &asked.id).last_error.as_deref(),
        Some("unreachable")
    );
    learner.with_conn(|conn| grants::done(conn, &revoke[0], None).unwrap());
    assert!(due(&learner, t0() + Duration::minutes(8)).is_empty());
    assert_eq!(guardian_request(&learner, &asked.id).state, "withdrawn");
}

#[tokio::test]
async fn a_withdrawal_while_the_grant_is_being_sent_still_revokes_it() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = mixed_request(&learner, false, true);
    let chosen = choices(
        &request,
        Some(decision(
            &[&learner.course],
            false,
            IdentifierChoice::Pairwise,
        )),
    );
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    let due_now = due(&learner, t0());
    // The withdrawal lands while the grant is on its way.
    learner.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    send_allowed(&learner, &service, &due_now[0], &chosen);

    pass(&learner, t0() + Duration::minutes(1)).await;
    assert!(service.accepted().is_empty(), "the share was stopped");
    assert!(matches!(
        due(&learner, t0() + Duration::minutes(2)).as_slice(),
        [Due::Revoke { .. }]
    ));
}

#[tokio::test]
async fn a_keep_up_to_date_withdrawn_while_it_is_being_sent_is_turned_off_again() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, false);
    let chosen = choices(&request, None);
    let payload = grant_ask(&chosen);
    let asked = learner.with_conn(|conn| {
        let asked = grants::ask_keep_in_sync(conn, "grant-1", payload.clone(), t0()).unwrap();
        // One question at a time about the same thing.
        assert!(grants::ask_keep_in_sync(conn, "grant-1", payload.clone(), t0()).is_err());
        asked
    });
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    learner.with_conn(|conn| {
        assert!(
            grants::ask_keep_in_sync(conn, "grant-1", payload.clone(), t0()).is_err(),
            "allowed and not sent yet"
        )
    });
    let due_now = due(&learner, t0());
    assert!(matches!(due_now.as_slice(), [Due::KeepInSync { .. }]));
    // The withdrawal lands while the update is on its way.
    learner.guardian_answers(&asked.id, GuardianAnswer::Withdraw);
    learner.with_conn(|conn| grants::done(conn, &due_now[0], None).unwrap());
    assert!(matches!(
        due(&learner, t0()).as_slice(),
        [Due::StopSync { .. }]
    ));
    assert!(learner.with_conn(|conn| grants::withdrawn(conn, "grant-1").unwrap()));
}

#[tokio::test]
async fn an_allowed_grant_not_sent_yet_is_not_asked_about_again() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, false);
    let chosen = choices(&request, None);
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    learner.with_conn(|conn| {
        assert!(grants::ask(conn, &chosen, grant_ask(&chosen), t0()).is_err());
    });
}

#[test]
fn narrowing_revoking_and_unsupervised_grants_need_no_guardian() {
    for change in [
        GrantChange::Narrow,
        GrantChange::Revoke,
        GrantChange::StopSync,
    ] {
        assert!(!grants::needs_guardian(true, change), "{change:?}");
    }
    for change in [
        GrantChange::Grant,
        GrantChange::KeepInSync,
        GrantChange::Narrow,
        GrantChange::Revoke,
        GrantChange::StopSync,
    ] {
        assert!(!grants::needs_guardian(false, change), "{change:?}");
    }
    assert!(grants::needs_guardian(true, GrantChange::KeepInSync));
}

#[tokio::test]
async fn a_share_sends_unit_statements_in_its_signed_batch_only_when_interactions_are_in_scope() {
    let learner = Learner::new().await;
    let object = format!("{}/q1", learner.unit_activity());
    let unit = learner.add_unit_statement("session-1", "terminated", &object);
    let service = XapiStub::start(&["2.0.0"]).await;
    let completion_only = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    approve(
        &learner,
        &completion_only,
        &request,
        &decision(&[&learner.course], false, IdentifierChoice::Pairwise),
    );
    let mut second = request.clone();
    second.id = "7a2e1d63-4b9f-4a8c-8e3b-1d2f6c8b0a21".into();
    approve(
        &learner,
        &service,
        &second,
        &decision(&[&learner.course], true, IdentifierChoice::Proposed),
    );

    pass(&learner, t0()).await;

    let units = |stub: &XapiStub| -> Vec<Value> {
        stub.accepted()
            .into_iter()
            .filter(|s| s["object"]["id"] == object.as_str())
            .collect()
    };
    assert!(
        units(&completion_only).is_empty(),
        "the default completion-level scope sends none"
    );
    let sent = units(&service);
    assert_eq!(sent.len(), 1);
    let statement = &sent[0];
    assert_eq!(
        statement["id"],
        xapi::Recipient::proposed(
            &learner.secret,
            xapi::Account {
                home_page: hr_account().home_page,
                name: hr_account().name
            },
            &shares::label(&second)
        )
        .unwrap()
        .statement_id(&format!("cmi5-unit|{unit}"))
        .as_str()
    );
    assert_eq!(statement["actor"]["account"]["name"], "E-1042");
    let text = statement.to_string();
    for unit_only in [UNIT_PSEUDONYM, UNIT_REGISTRATION, unit.as_str()] {
        assert!(!text.contains(unit_only), "{unit_only} left the device");
    }

    let batch = service
        .batches()
        .into_iter()
        .find(|b| b.to_string().contains(&object))
        .expect("in a signed batch");
    assert!(super::xapi_stub::batch_signature_checks(&batch));
    let batch: RecordBatch = serde_json::from_value(batch["batch"].clone()).unwrap();
    assert_eq!(batch.statements.len(), 5, "with the share's other records");
}

#[tokio::test]
async fn a_share_does_not_take_a_unit_statement_about_an_activity_under_no_course_and_the_learner_sees_it_was_not_sent(
) {
    let learner = Learner::new().await;
    let inside = format!("{}/q1", learner.unit_activity());
    let stray = learner.add_unit_statement("session-1", "terminated", UNIT_OBJECT);
    learner.add_unit_statement("session-2", "terminated", &inside);
    let service = XapiStub::start(&["2.0.0"]).await;
    let request = request(&learner);
    approve(
        &learner,
        &service,
        &request,
        &decision(&[&learner.course], true, IdentifierChoice::Pairwise),
    );

    let outcome = pass(&learner, t0()).await;

    let objects = courses_of(&service.accepted());
    assert!(objects.contains(&inside), "one under the course is sent");
    assert!(
        !objects.iter().any(|o| o == UNIT_OBJECT),
        "one about an activity under no course is not: {objects:?}"
    );
    assert_eq!(outcome.failed, 0, "not taking it is not a failure");
    let shown = learner.with_conn(|conn| outbox::failures(conn).unwrap());
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].record_id, stray);
    assert!(shown[0].skipped, "shown as not sent to that share");

    // It is not tried again.
    let batches = service.batches().len();
    pass(&learner, t0() + Duration::hours(7)).await;
    assert_eq!(service.batches().len(), batches);
    assert_eq!(
        learner.with_conn(|conn| outbox::next_retry(conn).unwrap()),
        None
    );
}

#[tokio::test]
async fn an_allowed_grant_is_not_sent_once_the_guardian_who_allowed_it_left() {
    let learner = Learner::new().await;
    learner.link_guardian();
    let request = mixed_request(&learner, true, true);
    let chosen = choices(
        &request,
        Some(decision(
            &[&learner.course],
            true,
            IdentifierChoice::Proposed,
        )),
    );
    let asked =
        learner.with_conn(|conn| grants::ask(conn, &chosen, grant_ask(&chosen), t0()).unwrap());
    learner.guardian_answers(&asked.id, GuardianAnswer::Allow);
    assert_eq!(due(&learner, t0()).len(), 1);
    learner.with_conn(|conn| crate::p2p::guardian::apply_revocation(conn, "link-1").unwrap());
    assert!(due(&learner, t0()).is_empty());
}
