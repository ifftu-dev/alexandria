//! Production author, learner and staff commands on independent loopback profiles.
mod review_profiles;

use base64::{engine::general_purpose::STANDARD, Engine};
use review_profiles::{Actor, Journey};
use serde_json::{json, Value};
use std::time::Duration;

async fn until(actor: &Actor, cmd: &str, args: Value, expected: impl Fn(&Value) -> bool) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(55);
    loop {
        let response = actor.call(cmd, args.clone()).await;
        if expected(&response) {
            return response;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {cmd}: {response}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn published_upload_survives_restart_revision_and_release() {
    let mut journey = Journey::new().await;
    let course = journey.publish().await;
    let enrollment = journey.enroll(&course).await;
    assert_eq!(enrollment["course_document_cid"], course.release);
    let (author, learner, ta) = (&journey.author, &mut journey.learner, &mut journey.ta);
    let enrolled = json!({"enrollmentId":enrollment["id"],"elementId":course.element});
    let installed = learner.plugin.clone();
    let start = |number| {
        json!({"enrollmentId":enrollment["id"],"elementId":course.element,
        "number":number,"publishedConfig":course.config,"pluginCid":installed})
    };
    let original = learner.call("irl_start_attempt", start(1)).await;
    assert_eq!(
        original["config"]["rubric"][0]["title"],
        "Measurement units"
    );
    let first = &original["id"];
    let evidence = |id: &Value, bytes: &[u8]| {
        json!({"attemptId":id,"revision":1,"confirmLate":false,
        "evidence":{"files":[{"name":"roots.txt","mime":"text/plain","data_b64":STANDARD.encode(bytes)}]}})
    };
    let original_bytes = b"Field notebook: taproot 37".repeat(4500);
    let save = evidence(first, &original_bytes);
    let saved = learner.call("irl_save_evidence", save.clone()).await;
    assert_eq!(saved["progress"]["status"], "submitted");
    assert_eq!(saved["attempt"]["revisions"][0]["receipt"], "saved_local");
    learner.restart().await;
    let retry = learner.call("irl_save_evidence", save).await;
    assert_eq!(
        retry["attempt"]["submitted_at"],
        saved["attempt"]["submitted_at"]
    );
    assert!(learner.invoke("irl_start_attempt", start(2)).await.is_err());
    assert_eq!(author.call("instructor_inbox", json!({})).await, json!([]));
    author.online().await;
    ta.online().await;
    ta.dial(author).await;
    learner.online().await;
    learner
        .state()
        .p2p_node
        .lock()
        .await
        .as_mut()
        .unwrap()
        .pause_review_retries()
        .await;
    learner.dial(author).await;
    app_lib::profile::fixture::send_first_chunk(
        &learner.state(),
        &learner.did,
        &author.did,
        first.as_str().unwrap(),
    )
    .await;
    assert_eq!(ta.call("instructor_inbox", json!({})).await, json!([]));
    assert!(ta
        .invoke(
            "irl_staff_review",
            json!({"courseId":course.id,"attemptId":first,"action":{"kind":"claim"}})
        )
        .await
        .is_err());
    learner
        .state()
        .p2p_node
        .lock()
        .await
        .as_mut()
        .unwrap()
        .resume_review_retries();
    until(ta, "instructor_inbox", json!({}), |queue| {
        queue
            .as_array()
            .is_some_and(|q| q.len() == 1 && q[0]["target_id"] == *first)
    })
    .await;
    let file = |id: &Value| json!({"courseId":course.id,"attemptId":id,"revision":1,"position":0});
    assert!(ta
        .invoke("irl_review_attachment", file(first))
        .await
        .is_err());
    assert!(learner
        .invoke("irl_review_attachment", file(first))
        .await
        .is_err());
    let action = |id: &Value, a: Value| json!({"courseId":course.id,"attemptId":id,"action":a});
    let view = ta
        .call("irl_staff_review", action(first, json!({"kind":"claim"})))
        .await;
    assert_eq!(view["reviewer_did"], ta.did);
    assert_eq!(
        ta.call("irl_review_attachment", file(first)).await,
        STANDARD.encode(&original_bytes)
    );
    let note = "Staff only: compare lab notebooks";
    let feedback = "Add centimetres to the taproot measurement.";
    let draft = json!({"revision":1,"base_version":view["decision_version"],
        "viewport":{"zoom":1.5,"scrollLeft":40,"pane":"rubric"},"criterion":"units",
        "marks":{"units":"clear"},"manual_score":null,"feedback":feedback,"private_note":""});
    ta.call(
        "irl_staff_review",
        action(first, json!({"kind":"save_draft","draft":draft})),
    )
    .await;
    ta.restart().await;
    ta.online().await;
    ta.dial(author).await;
    let restored = ta
        .call("irl_staff_review", action(first, json!({"kind":"open"})))
        .await;
    assert_eq!(restored["draft"], draft);
    ta.call(
        "irl_staff_review",
        action(first, json!({"kind":"note","text":note})),
    )
    .await;
    let due = (chrono::Utc::now() + chrono::Duration::days(7)).to_rfc3339();
    let decision = |id: &Value, op: &str, kind: Value, draft: &Value| {
        json!({"courseId":course.id,"attemptId":id,
        "request":{"operation_id":op,"decision":kind,"draft":draft}})
    };
    ta.call(
        "irl_review_decide",
        decision(
            first,
            "revise",
            json!({"kind":"revision","new_due_at":due}),
            &draft,
        ),
    )
    .await;
    let history = until(learner, "irl_attempt_history", enrolled.clone(), |h| {
        h[0]["outcomes"][0]["feedback"] == feedback
    })
    .await;
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert!(!history.to_string().contains(note));
    assert_eq!(history[0]["outcomes"][0]["new_due_at"], due);
    assert_eq!(
        learner.call("get_progress", enrolled.clone()).await[0]["status"],
        "submitted"
    );
    let second = learner.call("irl_start_attempt", start(2)).await;
    assert_eq!(second["revision_of_attempt_id"], *first);
    let revised = &second["id"];
    let bytes = b"Field notebook: taproot 37 cm";
    learner
        .call("irl_save_evidence", evidence(revised, bytes))
        .await;
    until(author, "instructor_inbox", json!({}), |q| {
        q.as_array()
            .unwrap()
            .iter()
            .any(|row| row["target_id"] == *revised)
    })
    .await;
    let view = author
        .call(
            "irl_staff_review",
            action(revised, json!({"kind":"assign","reviewer_did":author.did})),
        )
        .await;
    assert_eq!(
        author.call("irl_review_attachment", file(revised)).await,
        STANDARD.encode(bytes)
    );
    let mut final_draft = draft;
    final_draft["feedback"] = "Units verified.".into();
    final_draft["base_version"] = view["decision_version"].clone();
    author
        .call(
            "irl_review_decide",
            decision(
                revised,
                "release",
                json!({"kind":"release","score":1.0}),
                &final_draft,
            ),
        )
        .await;
    let history = until(learner, "irl_attempt_history", enrolled.clone(), |h| {
        h.as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == *revised && a["outcomes"][0]["kind"] == "released")
    })
    .await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert!(!history.to_string().contains(note));
    for (id, expected, feedback) in [
        (first, original_bytes.as_slice(), feedback),
        (revised, bytes.as_slice(), "Units verified."),
    ] {
        let attempt = history
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == *id)
            .unwrap();
        assert_eq!(attempt["outcomes"][0]["feedback"], feedback);
        assert_eq!(attempt["revisions"].as_array().unwrap().len(), 1);
        assert!(attempt["revisions"][0]["received_at"].is_string());
        assert_eq!(
            learner.call("irl_read_attachment", file(id)).await,
            STANDARD.encode(expected)
        );
    }
    let progress = learner.call("get_progress", enrolled).await;
    assert_eq!(progress[0]["element_id"], course.element);
    assert_eq!(progress[0]["status"], "completed");
    assert_eq!(progress[0]["score"], 1.0);
    assert!(progress[0]["completed_at"].is_string());
    for actor in [learner, ta, author] {
        actor.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newly_published_rubric_preserves_the_active_learners_terms() {
    let journey = Journey::new().await;
    let mut course = journey.publish().await;
    let enrolled = journey.enroll(&course).await;
    let args = json!({"enrollmentId":enrolled["id"],"elementId":course.element,"number":1,
        "publishedConfig":course.config,"pluginCid":journey.learner.plugin});
    let initial = journey
        .learner
        .call("irl_start_attempt", args.clone())
        .await;
    let old_cid = course.config_cid.clone();
    let mut edited: Value = serde_json::from_str(&course.config).unwrap();
    edited["rubric"][0]["title"] = "Include a labelled root cross-section".into();
    course.config = edited.to_string();
    course.config_cid = journey
        .author
        .call("content_add", json!({"data":course.config.as_bytes()}))
        .await["hash"]
        .as_str()
        .unwrap()
        .to_owned();
    journey
        .author
        .call(
            "update_element",
            json!({"elementId":course.element,"req":{"plugin_config_cid":course.config_cid}}),
        )
        .await;
    for role in ["learner", "reviewer"] {
        journey
            .author
            .call(
                "irl_record_preview_step",
                json!({"elementId":course.element,"configJson":course.config,"role":role}),
            )
            .await;
    }
    course.release = journey
        .author
        .call("publish_course", json!({"courseId":course.id}))
        .await["content_hash"]
        .as_str()
        .unwrap()
        .to_owned();
    course.read_publication(&journey.author).await;
    assert_ne!(enrolled["course_document_cid"], course.release);
    journey.learner.import(&journey.author, &course).await;
    let cid = journey
        .learner
        .call("irl_enrolled_config_cid", args.clone())
        .await;
    assert_eq!(cid, old_cid);
    let restored = journey.learner.call("irl_start_attempt", args).await;
    assert_eq!(restored["id"], initial["id"]);
    assert_eq!(
        restored["config"]["rubric"][0]["title"],
        "Measurement units"
    );

    journey.ta.import(&journey.author, &course).await;
    let other = journey
        .ta
        .call("enroll", json!({"courseId":course.id}))
        .await;
    let newer = journey
        .ta
        .call(
            "irl_start_attempt",
            json!({"enrollmentId":other["id"],"elementId":course.element,"number":1,
        "publishedConfig":course.config,"pluginCid":journey.ta.plugin}),
        )
        .await;
    assert_eq!(
        newer["config"]["rubric"][0]["title"],
        "Include a labelled root cross-section"
    );
    assert_ne!(newer["activity_version"], initial["activity_version"]);
    for actor in [&journey.ta, &journey.learner, &journey.author] {
        actor.stop().await;
    }
}

// Playwright owns stdin/stdout, file selection, and when peers reconnect.
// Course, review and enrollment commands use exactly the dispatcher above.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "driven by the instructor walkthrough in Playwright"]
async fn browser_profile_host() {
    use std::io::{BufRead, Write};
    let mut journey = Journey::new().await;
    let mut course = journey.draft().await;
    fn reply(id: Value, result: Result<Value, Value>) {
        println!("REVIEW_IPC {}", json!({"id":id,"result":result}));
        std::io::stdout().flush().unwrap();
    }
    reply(
        json!(0),
        Ok(json!({"course":course.id,"ta":journey.ta.did})),
    );
    for line in std::io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let who = &msg["actor"];
        let actor = match who.as_str().unwrap() {
            "author" => &journey.author,
            "learner" => &journey.learner,
            "ta" => &journey.ta,
            _ => panic!("unknown profile"),
        };
        let cmd = msg["command"].as_str().unwrap();
        let result = match cmd {
            "discover" => {
                let author = &journey.author;
                let current = author
                    .call("get_course", json!({"courseId":course.id}))
                    .await;
                course.release = current["content_cid"].as_str().unwrap().to_string();
                course.read_publication(author).await;
                journey.discover(&course).await;
                Ok(Value::Null)
            }
            "reconnect" => {
                journey.author.online().await;
                for peer in [&journey.ta, &journey.learner] {
                    peer.online().await;
                    peer.dial(&journey.author).await;
                }
                Ok(Value::Null)
            }
            "restart_learner" => {
                journey.learner.restart().await;
                Ok(Value::Null)
            }
            _ => actor.invoke(cmd, msg["args"].clone()).await,
        };
        reply(msg["id"].clone(), result);
    }
    for actor in [&journey.ta, &journey.learner, &journey.author] {
        actor.stop().await;
    }
}
