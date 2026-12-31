// SPDX-License-Identifier: AGPL-3.0-or-later
//! Asking Alexandria Cloud what organisations hold about you, and answering
//! when they ask.
//!
//! # Where requests come from
//!
//! Organisations reach a learner through the network's Alexandria Cloud. The
//! address comes from the network profile (or a developer override in
//! [`keys::CLOUD_ORIGIN`]), and the learner has one switch,
//! [`keys::ORGANISATIONS_ENABLED`], that stops the app contacting it at all.
//! The service is not what the learner has to trust about who is asking: each
//! organisation signs what it sends with a key its own domain publishes, and
//! the app checks that itself (see `crate::org_trust`).
//!
//! # Why the client is here and the server is not
//!
//! Whether to answer a disclosure request is a decision about the learner's own
//! data, made on their machine, with their key. The code that makes it has to
//! be readable by the person it affects, which means it belongs in this
//! repository under this licence. The service on the other end holds records
//! about *other* people and does not. See `docs/enterprise-boundary.md`.
//!
//! # The proof
//!
//! Everything a directory holds about a person is answered only to that person,
//! so each read carries a signature over `METHOD\npath\ntimestamp\nnonce` made
//! with the key behind the DID ([`Holder`]). A DID is public — it is published to a talent index
//! on purpose — so an endpoint keyed by DID alone would tell anybody who had
//! seen a listing who was asking about that person and who had looked at them.
//!
//! The same property that makes this work is why there is no account: each
//! request also carries the long-form `did:peer:4` the short DID commits to by
//! hash, and the key resolves out of that, so a directory needs to store
//! nothing about the holder in order to authenticate them.

use crate::credentials::Issuer;
use crate::profile::scope::ProfileState as State;
use serde::{Deserialize, Serialize};

use crate::cloud::is_allowed_origin;
use crate::db::executor::DatabaseWorkload;
use crate::outbound::{self, Counterparty, Purpose};
use crate::AppState;

pub use crate::cloud::Directory;
pub(crate) use crate::cloud::{directories_db, signed_get, Holder};

/// One entry in a directory's record of who looked at this person.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessEntry {
    pub directory: String,
    pub institution: String,
    /// `console_view` (somebody in the organisation's console looked),
    /// `record_store_read` (a read through its record store) or `forwarded`
    /// (a copy delivered to its own record store).
    pub kind: String,
    /// Who looked, for a console view only.
    pub role: Option<String>,
    pub module_id: Option<String>,
    /// `named` or `aggregate`.
    pub granularity: String,
    pub at: String,
}

/// What a directory answered, or why it did not.
///
/// Failures are per directory and never abort the others. One unreachable
/// server must not hide what a second one is holding, and "we could not ask" is
/// something the learner should see rather than something that looks like
/// "nobody asked about you".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullResult<T> {
    pub items: Vec<T>,
    /// One entry per directory that could not be reached or refused.
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub directory: String,
    pub detail: String,
}

pub(crate) async fn directories(state: &State<'_, AppState>) -> Result<Vec<Directory>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "holder.directories.list",
            |db| directories_db(db.conn()),
        )
        .await
}

// --- tauri command handlers ----------------------------------------------

#[tauri::command]
pub async fn fetch_access_log(
    state: State<'_, AppState>,
) -> Result<PullResult<AccessEntry>, String> {
    let dirs = directories(&state).await?;
    let holder = Holder::from(
        Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?,
    );
    let did = holder.did().clone();
    let client = crate::cloud::client(&outbound::permit_for(&state, Purpose::Account).await?)?;

    let mut items = Vec::new();
    let mut problems = Vec::new();

    for dir in &dirs {
        let path = format!("/api/cohorts/access-log/{}", did.as_str());
        match signed_get(&client, dir, &holder, &path).await {
            Ok(value) => {
                let rows: Vec<serde_json::Value> = value
                    .get("accesses")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                items.extend(rows.iter().map(|r| access_entry(&dir.name, r)));
            }
            Err(detail) => problems.push(Problem {
                directory: dir.name.clone(),
                detail,
            }),
        }
    }

    Ok(PullResult { items, problems })
}

/// One row of a directory's access log as the learner sees it.
fn access_entry(directory: &str, r: &serde_json::Value) -> AccessEntry {
    let optional = |key: &str| r.get(key).and_then(|v| v.as_str()).map(str::to_string);
    AccessEntry {
        directory: directory.to_string(),
        institution: string_at(r, "institution"),
        kind: string_at(r, "kind"),
        role: optional("role"),
        module_id: optional("moduleId"),
        granularity: string_at(r, "granularity"),
        at: string_at(r, "at"),
    }
}

fn string_at(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

/// One institution's standing permission to see this person by name.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub directory: String,
    /// Needed to withdraw it. A learner who can see the grant but cannot name
    /// the institution back to the endpoint has been shown a control they
    /// cannot reach.
    pub organisation_id: String,
    pub institution: String,
    pub visible_to_administrators: bool,
}

/// What this person has granted, per institution, across every directory.
#[tauri::command]
pub async fn fetch_visibility(state: State<'_, AppState>) -> Result<PullResult<Grant>, String> {
    let dirs = directories(&state).await?;
    let holder = Holder::from(
        Issuer::from_keystore(&state.keystore)
            .await
            .map_err(|e| e.to_string())?,
    );
    let did = holder.did().clone();
    let client = crate::cloud::client(&outbound::permit_for(&state, Purpose::Account).await?)?;

    let mut items = Vec::new();
    let mut problems = Vec::new();

    for dir in &dirs {
        let path = format!("/api/cohorts/visibility/{}", did.as_str());
        match signed_get(&client, dir, &holder, &path).await {
            Ok(value) => {
                let rows: Vec<serde_json::Value> = value
                    .get("grants")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                for r in rows {
                    items.push(Grant {
                        directory: dir.name.clone(),
                        organisation_id: string_at(&r, "organisationId"),
                        institution: string_at(&r, "institution"),
                        visible_to_administrators: r
                            .get("visibleToAdministrators")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    });
                }
            }
            Err(detail) => problems.push(Problem {
                directory: dir.name.clone(),
                detail,
            }),
        }
    }

    Ok(PullResult { items, problems })
}

/// The institution a visibility change is about, by the name its directory
/// gives it. Looked up only on a supervised profile, where an approved grant
/// has to cover it; elsewhere the id is enough.
async fn institution(
    state: &State<'_, AppState>,
    directory_url: &str,
    organisation_id: &str,
) -> Result<Counterparty, String> {
    let url = directory_url.trim_end_matches('/').to_string();
    let supervised = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "holder.visibility.supervised",
            |db| crate::guardian_approval::supervised(db.conn()).map_err(|e| e.to_string()),
        )
        .await?;
    let name = if supervised {
        let holder = Holder::from(
            Issuer::from_keystore(&state.keystore)
                .await
                .map_err(|e| e.to_string())?,
        );
        let client = crate::cloud::client(&outbound::permit_for(state, Purpose::Account).await?)?;
        let directory = Directory {
            name: url.clone(),
            url: url.clone(),
        };
        let path = format!("/api/cohorts/visibility/{}", holder.did().as_str());
        let answer = signed_get(&client, &directory, &holder, &path).await?;
        answer
            .get("grants")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .find(|row| string_at(row, "organisationId") == organisation_id)
            .map(|row| string_at(row, "institution"))
    } else {
        None
    };
    Ok(Counterparty {
        org_id: Some(organisation_id.into()),
        name,
        ..Counterparty::at(&url)
    })
}

/// Grant or withdraw an institution's administrators named visibility.
///
/// Signed by the learner, because an institution that could set this for its
/// own students would make the consent decorative. Withdrawal goes through the
/// same call — a control that can only be switched on is not a control.
#[tauri::command]
pub async fn set_visibility(
    state: State<'_, AppState>,
    directory_url: String,
    organisation_id: String,
    visible: bool,
) -> Result<(), String> {
    if !is_allowed_origin(&directory_url) {
        return Err("a directory must be https".into());
    }
    let permit = if visible {
        let to = institution(&state, &directory_url, &organisation_id).await?;
        outbound::permit_for(&state, Purpose::Present(to)).await?
    } else {
        outbound::permit_for(&state, Purpose::Account).await?
    };

    let (sk, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let now = crate::clock::now_rfc3339();

    // A record with no skills in it. The endpoint checks the signature and the
    // subject, and nothing else; sending the published listing would attach a
    // skill disclosure to what is only a consent change.
    let record = crate::domain::talent_index::TalentIndexRecord {
        subject_did: did.as_str().to_string(),
        skills: vec![],
        display_name: None,
        bio: None,
        valid_until: (chrono::Utc::now() + chrono::Duration::minutes(10))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let signed = crate::domain::talent_index::sign_record(&record, &sk, &now)?;

    let base = directory_url.trim_end_matches('/');
    let resp = crate::cloud::client(&permit)?
        .post(format!("{base}/api/cohorts/visibility/{}", did.as_str()))
        .json(&serde_json::json!({
            "org_id": organisation_id,
            "visible": visible,
            "presentation": signed,
        }))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("{code}: {body}"));
    }
    Ok(())
}

/// Publish the consented listing to Alexandria Cloud, where employers search.
///
/// What goes is exactly what the consent screen previews, so the preview stays
/// the audit surface and this is only delivery. Recorded afterwards so the
/// automatic pass does not send the same listing again.
#[tauri::command]
pub async fn publish_listing(state: State<'_, AppState>) -> Result<(), String> {
    let permit = outbound::permit_for(&state, Purpose::Listing).await?;
    let cloud = directories(&state)
        .await?
        .into_iter()
        .next()
        .ok_or("requests from organisations are switched off, or no Alexandria Cloud is set")?;
    let (key, did) = Issuer::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?
        .into_hybrid_parts();
    let now = crate::clock::now_rfc3339();
    let now_unix = chrono::Utc::now().timestamp();
    let (sign_key, subject, at) = (key.clone(), did.as_str().to_string(), now.clone());
    let (digest, signed) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "holder.listing.sign",
            move |db| {
                let record = crate::commands::talent_index::get_talent_index_preview_impl(
                    db.conn(),
                    &subject,
                    &at,
                )?
                .record
                .ok_or(
                    "you have not chosen any skills to publish yet — choose what to share first",
                )?;
                Ok((
                    crate::commands::organisations::snapshot_digest(&record)?,
                    crate::domain::talent_index::sign_record(&record, &sign_key, &at)?,
                ))
            },
        )
        .await?;
    crate::commands::organisations::send_listing(&permit, &cloud.url, &signed).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "holder.listing.record",
            move |db| {
                crate::commands::organisations::record_listing(
                    db.conn(),
                    &cloud.url,
                    &digest,
                    now_unix,
                )
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud;
    use crate::db::Database;
    use crate::settings::{registry::keys, SettingsStore};

    /// Every entry keeps what kind of access it records; only a console
    /// view names a role.
    #[test]
    fn access_log_rows_keep_their_kind_and_only_a_console_view_has_a_role() {
        let forwarded = access_entry(
            "Cloud",
            &serde_json::json!({
                "organisationId": "org", "institution": "Riverside", "kind": "forwarded",
                "role": null, "moduleId": null, "granularity": "named", "at": "2026-12-01T10:00:00Z",
            }),
        );
        assert_eq!(forwarded.kind, "forwarded");
        assert_eq!(forwarded.role, None);
        assert_eq!(forwarded.institution, "Riverside");

        let viewed = access_entry(
            "Cloud",
            &serde_json::json!({
                "organisationId": "org", "institution": "Riverside", "kind": "console_view",
                "role": "instructor", "moduleId": "m1", "granularity": "named", "at": "2026-12-01T10:00:00Z",
            }),
        );
        assert_eq!(viewed.kind, "console_view");
        assert_eq!(viewed.role.as_deref(), Some("instructor"));
        assert_eq!(viewed.module_id.as_deref(), Some("m1"));
    }

    #[test]
    fn cloud_is_the_override_else_the_profile_and_the_switch_stops_it() {
        let db = Database::open_in_memory().expect("database");
        db.run_migrations().expect("migrations");
        let profile_origin = crate::network_profile::embedded_preprod()
            .ok()
            .and_then(|p| p.cloud_https_origin.clone());
        assert_eq!(cloud::origin(db.conn()), profile_origin);

        SettingsStore::set(
            db.conn(),
            keys::CLOUD_ORIGIN,
            "http://127.0.0.1:8787/".into(),
        )
        .expect("override");
        assert_eq!(
            cloud::origin(db.conn()).as_deref(),
            Some("http://127.0.0.1:8787")
        );
        assert_eq!(directories_db(db.conn()).expect("services").len(), 1);

        // Plaintext to anywhere but loopback is not a Cloud the app will use.
        SettingsStore::set(db.conn(), keys::CLOUD_ORIGIN, "http://cloud.example".into())
            .expect("override");
        assert_eq!(cloud::origin(db.conn()), None);

        SettingsStore::set(
            db.conn(),
            keys::CLOUD_ORIGIN,
            "https://cloud.example".into(),
        )
        .expect("override");
        SettingsStore::set(db.conn(), keys::ORGANISATIONS_ENABLED, false).expect("switch");
        assert!(directories_db(db.conn()).expect("services").is_empty());
        // Status lists still have a home: the switch is about requests.
        assert_eq!(
            cloud::origin(db.conn()).as_deref(),
            Some("https://cloud.example")
        );
    }
}
