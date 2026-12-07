//! Staff IPC chooses the authoritative course inbox using the active profile.
//! The local draft and decision queue remain available through a disconnect.
use super::plugins::{plugin_db, profile_did};
use crate::profile::scope::ProfileState as State;
use crate::{
    course_staff,
    db::executor::DatabaseWorkload,
    domain::course_staff::StaffAction as Permission,
    p2p::review_delivery::{Client, Reply, Request},
    plugins::irl_attempts::{delivery::staff, review},
    AppState,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::params;

pub(super) async fn owner(
    state: &State<'_, AppState>,
    course: &str,
) -> Result<Option<String>, String> {
    let course = course.to_owned();
    plugin_db(
        state,
        DatabaseWorkload::Instructor,
        "irl.review-owner",
        move |db| {
            let actor = profile_did(db)?;
            course_staff::verify_staff_action(db.conn(), &course, &actor, Permission::ReadEvidence)
                .map_err(|e| e.to_string())?;
            let did = course_staff::resolve_course_owner_did(db.conn(), &course)
                .map_err(|e| e.to_string())?
                .0;
            Ok((did != actor).then_some(did))
        },
    )
    .await
}
async fn client(state: &State<'_, AppState>) -> Result<Client, String> {
    state
        .p2p_node
        .lock()
        .await
        .as_ref()
        .and_then(|n| n.review_client.clone())
        .ok_or_else(|| "course inbox offline".into())
}
async fn rpc(state: &State<'_, AppState>, owner: &str, req: Request) -> Result<Reply, String> {
    client(state)
        .await?
        .request(owner, req)
        .await
        .map_err(|e| e.to_string())
}

pub(super) async fn act(
    state: &State<'_, AppState>,
    owner: &str,
    course: String,
    id: String,
    action: review::StaffAction,
) -> Result<review::Review, String> {
    if let review::StaffAction::SaveDraft { draft } = action {
        return plugin_db(
            state,
            DatabaseWorkload::Instructor,
            "irl.remote-draft",
            move |db| {
                staff::save_draft(db, &profile_did(db)?, &course, &id, draft)
                    .map_err(|e| e.to_string())
            },
        )
        .await;
    }
    let opening = matches!(action, review::StaffAction::Open);
    let claiming = matches!(action, review::StaffAction::Claim);
    let result = rpc(
        state,
        owner,
        Request::Act {
            course: course.clone(),
            id: id.clone(),
            action,
        },
    )
    .await;
    plugin_db(
        state,
        DatabaseWorkload::Instructor,
        "irl.remote-review",
        move |db| {
            let actor = profile_did(db)?;
            match result {
                Ok(Reply::Review(view))
                    if view.attempt.id == id && view.attempt.course_id == course =>
                {
                    staff::remember(db, &actor, *view).map_err(|e| e.to_string())
                }
                Err(_) if claiming => {
                    if let Ok(view) = staff::snapshot(db, &actor, &course, &id) {
                        return Ok(view);
                    }
                    course_staff::verify_staff_action(
                        db.conn(),
                        &course,
                        &actor,
                        Permission::ClaimAttempt,
                    )
                    .map_err(|e| e.to_string())?;
                    let visible: bool = db.conn().query_row(
                        "SELECT EXISTS(SELECT 1 FROM irl_remote_queue q, json_each(q.rows_json) r
                         WHERE q.course=?1 AND json_extract(r.value,'$.id')=?2)",
                        params![course, id], |r| r.get(0),
                    ).map_err(|e| e.to_string())?;
                    if !visible {
                        return Err("review unavailable".into());
                    }
                    db.conn()
                        .execute(
                            "INSERT OR IGNORE INTO irl_pending_claims VALUES(?1,?2)",
                            params![course, id],
                        )
                        .map_err(|e| e.to_string())?;
                    Err("Claim queued. Reopen the review after the course inbox connects.".into())
                }
                Err(_) if opening => staff::snapshot(db, &actor, &course, &id)
                    .map_err(|_| "course inbox offline".into()),
                Ok(Reply::Denied) if opening => {
                    db.conn()
                        .execute(
                            "DELETE FROM irl_remote_drafts WHERE course=?1 AND attempt=?2 AND reviewer=?3",
                            params![course, id, actor],
                        )
                        .map_err(|e| e.to_string())?;
                    Err("review unavailable".into())
                }
                Ok(_) => Err("review unavailable".into()),
                Err(e) => Err(e),
            }
        },
    )
    .await
}

pub(super) async fn attachment(
    state: &State<'_, AppState>,
    owner: &str,
    course: String,
    id: String,
    revision: u32,
    position: u32,
) -> Result<String, String> {
    let file = staff::File {
        course,
        attempt: id,
        revision,
        position,
    };
    loop {
        let f = file.clone();
        let (offset, complete) = plugin_db(
            state,
            DatabaseWorkload::Instructor,
            "irl.file-cursor",
            move |db| f.cursor(db, &profile_did(db)?).map_err(|e| e.to_string()),
        )
        .await?;
        let req = Request::File {
            course: file.course.clone(),
            id: file.attempt.clone(),
            revision,
            position,
            offset,
        };
        match rpc(state, owner, req).await {
            Ok(Reply::Bytes(part)) => {
                let end = part.end;
                if complete && (!end || !part.data.is_empty()) {
                    return Err("received file no longer matches the course inbox".into());
                }
                if !complete {
                    let f = file.clone();
                    plugin_db(
                        state,
                        DatabaseWorkload::Instructor,
                        "irl.receive-review-file",
                        move |db| {
                            f.append(db, &profile_did(db)?, offset, part)
                                .map_err(|e| e.to_string())
                        },
                    )
                    .await?;
                }
                if end {
                    break;
                }
            }
            Err(_) if complete => break,
            Err(error) => return Err(error),
            Ok(Reply::Denied) => {
                plugin_db(
                    state,
                    DatabaseWorkload::Instructor,
                    "irl.remove-private-review",
                    move |db| {
                        db.conn()
                            .execute(
                                "DELETE FROM irl_remote_drafts WHERE course=?1 AND attempt=?2 AND reviewer=?3",
                                params![file.course, file.attempt, profile_did(db)?],
                            )
                            .map_err(|e| e.to_string())?;
                        Ok(())
                    },
                )
                .await?;
                return Err("attachment unavailable".into());
            }
            Ok(_) => return Err("unexpected attachment response".into()),
        }
    }
    plugin_db(
        state,
        DatabaseWorkload::Instructor,
        "irl.read-reviewed-file",
        move |db| {
            file.read(db, &profile_did(db)?)
                .map(|b| STANDARD.encode(b))
                .map_err(|e| e.to_string())
        },
    )
    .await
}

pub(super) async fn decide(
    state: &State<'_, AppState>,
    owner: &str,
    course: String,
    id: String,
    decision: review::Decision,
) -> Result<review::DecisionReceipt, String> {
    let (c, i, d) = (course.clone(), id.clone(), decision.clone());
    let receipt = plugin_db(
        state,
        DatabaseWorkload::Instructor,
        "irl.queue-decision",
        move |db| staff::enqueue(db, &profile_did(db)?, &c, &i, &d).map_err(|e| e.to_string()),
    )
    .await?;
    let op = decision.operation_id.clone();
    let ack = rpc(
        state,
        owner,
        Request::Decide {
            course: course.clone(),
            id: id.clone(),
            decision,
        },
    )
    .await;
    let updated = match ack {
        Ok(Reply::Decision(r)) => r,
        Ok(Reply::Denied) => review::DecisionReceipt {
            delivery: "rejected".into(),
            ..receipt
        },
        _ => return Ok(receipt),
    };
    plugin_db(state, DatabaseWorkload::Instructor, "irl.decision-ack", move |db| {
        db.conn().execute(
            "UPDATE irl_pending_decisions SET status=?4 WHERE course=?1 AND attempt=?2 AND operation=?3 AND status!='delivered'",
            params![course, id, op, updated.delivery],
        ).map_err(|e| e.to_string())?;
        Ok(updated)
    }).await
}
