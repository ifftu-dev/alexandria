//! IPC commands for online status. See [`crate::presence`].

use serde::Serialize;

use crate::presence::{
    self, service::Runtime, store, ChildAudience, ChildLastSeen, ChildRules, LastSeen,
    PresenceView, Reach,
};
use crate::profile::scope::ProfileState as State;
use crate::settings::{registry::keys, SettingsStore};
use crate::AppState;

/// Alexandria came on screen or left it. The app reports this whenever the
/// window's visibility or focus changes.
#[tauri::command]
pub async fn presence_set_on_screen(
    _state: State<'_, AppState>,
    runtime: tauri::State<'_, Runtime>,
    on_screen: bool,
) -> Result<(), String> {
    runtime.set_on_screen(on_screen, chrono::Utc::now().timestamp());
    Ok(())
}

/// What this person may see of everyone this device heard from. Someone who
/// hides their own last seen sees only who is open now.
/// `presence:changed` says when to ask again.
#[tauri::command]
pub async fn presence_list(state: State<'_, AppState>) -> Result<Vec<PresenceView>, String> {
    super::with_conn(&state, "presence.list", |conn| {
        let hides = SettingsStore::get(conn, keys::PRESENCE_HIDE_LAST_SEEN);
        store::list(conn, chrono::Utc::now().timestamp(), hides)
    })
    .await
}

/// This person's own status as others see it.
#[derive(Debug, Serialize)]
pub struct MyPresence {
    /// Whether a guardian decides (the person's own choices count for nothing).
    pub supervised: bool,
    /// Who the status reaches.
    pub reach: Reach,
    /// How the last seen shows; `None` when hidden.
    pub last_seen: Option<LastSeen>,
    /// For a supervised account: the rules that hold.
    pub rules: Option<ChildRules>,
    /// For a supervised account: the guardian's name, never a DID.
    pub guardian_name: Option<String>,
}

#[tauri::command]
pub async fn presence_mine(state: State<'_, AppState>) -> Result<MyPresence, String> {
    super::with_conn(&state, "presence.mine", |conn| {
        let policy = presence::service::policy(conn)?;
        let supervised = presence::service::supervised(conn);
        let (rules, guardian_name) = if supervised {
            let (rules, name) = store::ward_summary(conn)?;
            (Some(rules), name)
        } else {
            (None, None)
        };
        Ok(MyPresence {
            supervised,
            reach: policy.reach,
            last_seen: policy.last_seen,
            rules,
            guardian_name,
        })
    })
    .await
}

/// On a guardian's device: what it chose for the child behind `link_id`.
#[tauri::command]
pub async fn presence_child_rules(
    state: State<'_, AppState>,
    link_id: String,
) -> Result<ChildRules, String> {
    super::with_conn(&state, "presence.child-rules", move |conn| {
        store::rules_for_link(conn, &link_id)
    })
    .await
}

/// On a guardian's device: set who sees each of `link_ids`' children's dots
/// and how their last seen shows. The children's devices get the choice
/// over each guardian link and follow it; a child cannot widen it.
#[tauri::command]
pub async fn presence_set_child_rules(
    state: State<'_, AppState>,
    runtime: tauri::State<'_, Runtime>,
    link_ids: Vec<String>,
    audience: String,
    last_seen: String,
) -> Result<(), String> {
    let rules = ChildRules {
        audience: ChildAudience::parse(&audience).ok_or("unknown audience")?,
        last_seen: ChildLastSeen::parse(&last_seen).ok_or("unknown last seen format")?,
    };
    if link_ids.is_empty() || link_ids.len() > 64 {
        return Err("choose between 1 and 64 children".into());
    }
    let changed = super::with_conn(&state, "presence.set-child-rules", move |conn| {
        store::set_rules(conn, &link_ids, rules, chrono::Utc::now().timestamp())
    })
    .await?;
    if changed == 0 {
        return Err("no such child link".into());
    }
    runtime.poke();
    Ok(())
}
