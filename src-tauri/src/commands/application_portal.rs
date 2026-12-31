// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::outbound::{self, Counterparty, Permit, Purpose};
use crate::profile::scope::ProfileState as State;
use crate::{cloud, credentials::Issuer, db::executor::DatabaseWorkload, AppState};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

const UNAVAILABLE: &str = "application unavailable";
fn resume(link: &str, base: &str) -> Result<(Uuid, String), String> {
    let url = Url::parse(link).map_err(|_| UNAVAILABLE)?;
    let base = Url::parse(base).map_err(|_| UNAVAILABLE)?;
    if url.origin() != base.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.path() != "/apply/resume"
        || base.path() != "/"
        || !cloud::is_allowed_origin(base.as_str())
    {
        return Err(UNAVAILABLE.into());
    }
    let (org, token) = url
        .fragment()
        .and_then(|f| f.strip_prefix("resume="))
        .and_then(|v| v.split_once('.'))
        .ok_or(UNAVAILABLE)?;
    let id = Uuid::parse_str(org).map_err(|_| UNAVAILABLE)?;
    if id.is_nil()
        || id.to_string() != org.to_ascii_lowercase()
        || token.len() != 43
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(UNAVAILABLE.into());
    }
    Ok((id, token.into()))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    organisation: String,
    title: String,
    current_stage: Stage,
    planned_stages: Vec<Plan>,
    events: Vec<Event>,
}
#[derive(Deserialize, Serialize)]
struct Stage {
    key: String,
    label: String,
}
#[derive(Deserialize, Serialize)]
struct Plan {
    label: String,
    timing: String,
    accommodations: String,
}
#[derive(Deserialize, Serialize)]
struct Event {
    label: String,
    detail: Option<String>,
    at: String,
}

async fn post(
    permit: &Permit,
    state: &State<'_, AppState>,
    base: &str,
    link: &str,
    path: &str,
    mut body: Value,
) -> Result<Value, String> {
    let (org, token) = resume(link, base)?;
    let dir = super::exchange::directory(state, base)
        .await
        .map_err(|_| UNAVAILABLE)?;
    body["orgId"] = json!(org);
    body["token"] = json!(token);
    let lease = state.profile_lease();
    if !lease.is_current() {
        return Err(UNAVAILABLE.into());
    }
    let response = cloud::client(permit)?
        .post(format!(
            "{}/api/portal/{path}",
            dir.url.trim_end_matches('/')
        ))
        .header("Cache-Control", "no-store")
        .json(&body)
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if !response.status().is_success() {
        return Err(UNAVAILABLE.into());
    }
    let value = cloud::response_json(response)
        .await
        .map_err(|_| UNAVAILABLE)?;
    if !lease.is_current() {
        return Err(UNAVAILABLE.into());
    }
    Ok(value)
}

#[tauri::command]
pub async fn application_timeline(
    state: State<'_, AppState>,
    directory_url: String,
    link: String,
) -> Result<Timeline, String> {
    let permit = outbound::permit_for(&state, Purpose::Opportunities).await?;
    let value = post(
        &permit,
        &state,
        &directory_url,
        &link,
        "timeline",
        json!({}),
    )
    .await?;
    serde_json::from_value(value).map_err(|_| UNAVAILABLE.into())
}

#[derive(Serialize)]
pub struct Choice {
    id: String,
    issuer: String,
    issued: String,
}
use crate::applications::store::ACTIVE_CREDENTIALS as ACTIVE;

fn selected_body(conn: &rusqlite::Connection, did: &str, id: &str) -> Result<String, String> {
    crate::applications::store::active_body(conn, did, id).map_err(|_| UNAVAILABLE.to_owned())
}

#[tauri::command]
pub async fn application_choices(state: State<'_, AppState>) -> Result<Vec<Choice>, String> {
    let did = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|_| UNAVAILABLE)?
        .did()
        .as_str()
        .to_string();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "portal.choices",
            move |db| {
                outbound::permit(db.conn(), &Purpose::Opportunities)?;
                let mut query = db
                    .conn()
                    .prepare(&format!(
                        "SELECT id,issuer_did,issuance_date{ACTIVE} ORDER BY received_at DESC"
                    ))
                    .map_err(|_| UNAVAILABLE)?;
                let rows = query
                    .query_map([did], |r| {
                        Ok(Choice {
                            id: r.get(0)?,
                            issuer: r.get(1)?,
                            issued: r.get(2)?,
                        })
                    })
                    .map_err(|_| UNAVAILABLE)?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|_| UNAVAILABLE.to_owned())
            },
        )
        .await
}

async fn wallet_body(state: &State<'_, AppState>, id: String) -> Result<String, String> {
    let did = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|_| UNAVAILABLE)?
        .did()
        .as_str()
        .to_string();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "portal.preview",
            move |db| {
                outbound::permit(db.conn(), &Purpose::Opportunities)?;
                selected_body(db.conn(), &did, &id)
            },
        )
        .await
}

#[tauri::command]
pub async fn application_preview(state: State<'_, AppState>, id: String) -> Result<String, String> {
    wallet_body(&state, id).await
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    Stage {
        id: String,
        credential: String,
        confirmed: bool,
        share_days: u8,
    },
    Remove {
        id: Uuid,
    },
}
/// What adding a credential to the application behind a link is: which of
/// this device's applications it is, if any, and its organisation by the
/// domain this device knows for it.
fn attaching(
    conn: &rusqlite::Connection,
    cloud: &str,
    org_id: &str,
    token: &str,
) -> Result<Purpose, String> {
    use crate::applications::store;
    Ok(Purpose::Attach {
        application: store::by_token(conn, cloud, org_id, token)?,
        to: Counterparty {
            domain: store::org_domain(conn, cloud, org_id)?,
            ..Counterparty::at(cloud)
        },
    })
}

#[tauri::command]
pub async fn application_disclosure(
    state: State<'_, AppState>,
    directory_url: String,
    link: String,
    request_key: Uuid,
    change: Change,
) -> Result<Uuid, String> {
    if request_key.is_nil() {
        return Err(UNAVAILABLE.into());
    }
    let (org, token) = resume(&link, &directory_url)?;
    let purpose = match &change {
        Change::Stage { .. } => {
            let cloud = directory_url.clone();
            state
                .db_executor
                .execute(
                    DatabaseWorkload::Learner,
                    state.profile_lease(),
                    "portal.attach",
                    move |db| attaching(db.conn(), &cloud, &org.to_string(), &token),
                )
                .await?
        }
        Change::Remove { .. } => Purpose::Opportunities,
    };
    let permit = outbound::permit_for(&state, purpose).await?;
    let body = match change {
        Change::Stage {
            id,
            credential,
            confirmed: true,
            share_days: days @ 1..=30,
        } => {
            if wallet_body(&state, id).await? != credential {
                return Err(UNAVAILABLE.into());
            }
            json!({"action":"stage","credential":credential,"confirmed":true,"shareDays":days,"requestKey":request_key})
        }
        Change::Remove { id } => json!({"action":"remove","id":id,"requestKey":request_key}),
        _ => return Err(UNAVAILABLE.into()),
    };
    let result = post(
        &permit,
        &state,
        &directory_url,
        &link,
        "pre-disclosures",
        body,
    )
    .await?;
    serde_json::from_value(result["id"].clone()).map_err(|_| UNAVAILABLE.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_rechecks_holder_and_standing_at_confirmation() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE credentials(id TEXT, subject_did TEXT, issuer_did TEXT,
            signed_vc_json TEXT, revoked INTEGER DEFAULT 0, suspended INTEGER DEFAULT 0,
            expiration_date TEXT, supersedes TEXT);
            INSERT INTO credentials(id,subject_did,issuer_did,signed_vc_json) VALUES ('a','holder','issuer','original');").unwrap();
        assert_eq!(selected_body(&conn, "holder", "a").unwrap(), "original");
        assert!(selected_body(&conn, "other", "a").is_err());
        for update in [
            "revoked=1",
            "revoked=0,suspended=1",
            "suspended=0,expiration_date='2000-01-01'",
            "expiration_date=NULL,signed_vc_json=zeroblob(131073)",
        ] {
            conn.execute(&format!("UPDATE credentials SET {update}"), [])
                .unwrap();
            assert!(selected_body(&conn, "holder", "a").is_err());
        }
        conn.execute_batch(
            "UPDATE credentials SET signed_vc_json='original';
          INSERT INTO credentials(id,issuer_did,supersedes) VALUES('b','issuer','a');",
        )
        .unwrap();
        assert!(selected_body(&conn, "holder", "a").is_err());
    }

    #[test]
    fn resume_only_accepts_matching_directory_and_fragment() {
        let base = "https://cloud.example";
        let org = Uuid::new_v4();
        let token = "x".repeat(43);
        let link = format!("{base}/apply/resume#resume={org}.{token}");
        assert_eq!(resume(&link, base), Ok((org, token)));
        for bad in [
            link.replace("cloud.", "evil."),
            link.replace("https:", "http:"),
            link.replace("//", "//user@"),
            link.replace("#", "?"),
            link.replace("#", "?token=x#"),
            link.replace("/resume", "/other"),
            format!("{link}&extra=x"),
        ] {
            assert!(resume(&bad, base).is_err());
        }
    }
    #[test]
    fn a_link_is_matched_to_this_devices_application_and_organisation() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let conn = db.conn();
        conn.execute_batch(
            "INSERT INTO applications (id, cloud_origin, org_id, listing_id, listing_revision, \
                 organisation, title, created_at) \
             VALUES ('app', 'https://cloud.example', 'org', 'listing', 1, 'Kestrel', 'Engineer', 't'); \
             INSERT INTO application_tokens VALUES ('app', 'token'); \
             INSERT INTO opportunities (id, cloud_origin, org_id, listing_id, version_id, revision, \
                 organisation, title, details_json, stages_json, groups_json, notices_json, domain, \
                 source, opened_at, refreshed_at) \
             VALUES ('opp', 'https://cloud.example', 'org', 'listing', 'v1', 1, 'Kestrel', 'Engineer', \
                 '{}', '[]', '[]', '[]', 'kestrel.example', 'link', 't', 't');",
        )
        .unwrap();
        let of =
            |org: &str, token: &str| match attaching(conn, "https://cloud.example/", org, token)
                .unwrap()
            {
                Purpose::Attach { application, to } => (application, to.domain),
                other => panic!("{other:?}"),
            };
        let domain = Some("kestrel.example".to_string());
        assert_eq!(of("org", "token"), (Some("app".into()), domain.clone()));
        assert_eq!(of("org", "another"), (None, domain));
        assert_eq!(of("elsewhere", "token"), (None, None));
    }
    #[test]
    fn projection_discards_unrelated_fields() {
        let timeline:Timeline=serde_json::from_value(json!({"organisation":"Demo","title":"Role","currentStage":{"key":"review","label":"Review","private":"secret"},"plannedStages":[],"events":[{"at":"now","label":"Submitted","actor":"secret"}],"notes":"secret"})).unwrap();
        assert!(!serde_json::to_string(&timeline).unwrap().contains("secret"));
    }
}
