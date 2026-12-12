use crate::ai_access::{no_attempt_in_progress, Surface};
use crate::ai_chat::vocab::refused;
use crate::crypto::did::Did;
use crate::crypto::wallet;
use crate::db::executor::DatabaseWorkload;
use crate::domain::family_planner::{
    self, local, LearnerPlan, LearnerRequest, PlannerEdit, PlannerReply, PlannerWeek,
};
use crate::p2p::guardian::{self as protocol, GuardianRequest, GuardianResponse};
use crate::profile::scope::ProfileState as State;
use crate::AppState;
use chrono::NaiveDate;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

#[tauri::command]
pub async fn family_planner_week(
    state: State<'_, AppState>,
    start: NaiveDate,
) -> Result<PlannerWeek, String> {
    let w = wallet::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let signer = w.hybrid_signing_key();
    let sealing_key = (*w.sealing_xwing_key).clone();
    let manager = state.profile_manager.clone();
    super::with_conn(&state, "family.planner.week", move |conn| {
        local::sync_parent(conn, &manager, &signer, &sealing_key).map_err(|e| e.to_string())?;
        family_planner::read_week(conn, start).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn family_planner_edit(
    state: State<'_, AppState>,
    edit: PlannerEdit,
) -> Result<(), String> {
    super::with_conn(&state, "family.planner.edit", move |conn| {
        family_planner::apply(conn, edit).map_err(|e| e.to_string())
    })
    .await
}

#[derive(Serialize)]
pub struct PlannerContact {
    route: String,
    name: String,
}

#[tauri::command]
pub async fn family_learner_contacts(
    state: State<'_, AppState>,
) -> Result<Vec<PlannerContact>, String> {
    let w = wallet::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    let signer = w.hybrid_signing_key();
    let sealing_key = (*w.sealing_xwing_key).clone();
    let root = state.active_paths()?.root;
    super::with_conn(&state, "family.learner.contacts", move |conn| {
        no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let mut contacts = Vec::new();
        let mut local_dids = std::collections::HashSet::new();
        for (did, name) in local::owners(&root, &signer, &sealing_key).map_err(|e| e.to_string())? {
            if local_available(conn, &did)? {
                contacts.push(PlannerContact { route: format!("local:{did}"), name });
                local_dids.insert(did);
            }
        }
        let mut stmt = conn.prepare(
            "SELECT id,peer_did,coalesce(peer_display_name,peer_did) FROM guardian_links
             WHERE side='ward' AND status='active'
             AND EXISTS (SELECT 1 FROM local_identity WHERE activation_state='active') ORDER BY created_at,id"
        ).map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (route, did, name) = row.map_err(|e| e.to_string())?;
            if !local_dids.contains(&did) { contacts.push(PlannerContact { route, name }); }
        }
        Ok(contacts)
    }).await
}

fn local_available(conn: &rusqlite::Connection, adult: &str) -> Result<bool, String> {
    conn.query_row("SELECT coalesce((SELECT status='active' FROM guardian_links WHERE side='ward' AND peer_did=? ORDER BY created_at DESC,rowid DESC LIMIT 1),1)",
        [adult],|r|r.get(0)).map_err(|e|e.to_string())
}

#[tauri::command]
pub async fn family_learner_plan(
    state: State<'_, AppState>,
    route: String,
    request: Option<LearnerRequest>,
) -> Result<PlannerReply, String> {
    if let Some(adult) = route.strip_prefix("local:") {
        let root = state.active_paths()?.root;
        let w = wallet::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?;
        let signer = w.hybrid_signing_key();
        let sealing_key = (*w.sealing_xwing_key).clone();
        let adult = Did(adult.into());
        return super::with_conn(&state, "family.learner.local", move |conn| {
            no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
            if !local_available(conn, adult.as_str())? {
                return Err("Planner access changed".into());
            }
            local::learner_exchange(&root, &signer, &sealing_key, &adult, request.as_ref())
                .map_err(|e| e.to_string())
        })
        .await;
    }
    let link = route.clone();
    let (key, peer, revision) = super::with_conn(&state, "family.learner.link", move |conn| {
        no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let key = protocol::get_link_key(conn, &link, "ward")?.ok_or("Link unavailable")?;
        let (peer, revision): (String, i64) = conn
            .query_row(
                "SELECT peer_peer_id,access_revision FROM guardian_links WHERE id=?
             AND EXISTS(SELECT 1 FROM local_identity WHERE activation_state='active')",
                [link],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("Activate the learner profile first")?;
        Ok((
            key,
            peer.parse().map_err(|_| "Invalid planner peer")?,
            revision,
        ))
    })
    .await?;
    let nonce = uuid::Uuid::new_v4();
    let sealed = protocol::seal(&key, &("family-planner", &route, nonce, request))?;
    let packet = GuardianRequest::Planner {
        link_id: route.clone(),
        sealed,
    };
    let reply = super::guardian::send_active_request(
        &state.db_executor,
        &state.profile_lease(),
        DatabaseWorkload::Learner,
        &state.p2p_node,
        peer,
        &route,
        packet,
        "ward",
    )
    .await?;
    let GuardianResponse::Sealed { sealed } = reply else {
        return Err("The linked adult’s planner is unavailable".into());
    };
    super::with_conn(&state, "family.learner.receive", move |conn| {
        no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let current: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM guardian_links WHERE id=? AND side='ward' AND status='active' AND access_revision=?)",
            params![route, revision], |r| r.get(0)
        ).map_err(|e| e.to_string())?;
        if !current {
            return Err("Planner access changed".into());
        }
        let (purpose, link, challenge, plan): (String, String, uuid::Uuid, LearnerPlan) =
            protocol::open(&key, &sealed)?;
        if purpose != "family-planner-reply" || link != route || challenge != nonce {
            return Err("Unexpected planner reply".into());
        }
        Ok(PlannerReply {
            plan,
            waiting: 0,
            declined: 0,
        })
    })
    .await
}

#[tauri::command]
pub async fn family_personal_goals(
    state: State<'_, AppState>,
    title: Option<String>,
) -> Result<Vec<String>, String> {
    super::with_conn(&state, "family.learner.personal", move |conn| {
        no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let did = super::identity::local_did(conn).ok_or("No learner profile")?;
        if let Some(title) = title {
            let title = title.trim();
            if title.is_empty() || title.chars().count() > 500 {
                return Err("Enter a goal of up to 500 characters".into());
            }
            conn.execute(
                "INSERT INTO family_goals(id,child_key,title,proposed_by,authorship,status,learner_accepted,is_private)
                 VALUES(?,?,?,'learner','learner_personal','active',1,1)",
                params![uuid::Uuid::new_v4().to_string(), did, title],
            ).map_err(|e| e.to_string())?;
        }
        let mut stmt = conn.prepare("SELECT title FROM family_goals WHERE child_key=? AND is_private=1 ORDER BY created_at,id")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([did], |r| r.get(0)).map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())
    }).await
}
