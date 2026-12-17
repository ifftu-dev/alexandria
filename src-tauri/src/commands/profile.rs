//! IPC commands that manage user profiles.
//!
//! The profile lifecycle:
//!
//! 1. `list_profiles` is called when the app starts.
//! 2. If empty → onboarding (`create_profile` or `restore_profile_with_mnemonic`).
//! 3. If non-empty → picker (`unlock_profile`).
//! 4. `lock_profile` returns to the picker; `delete_profile` removes one.

use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::crypto::keystore::Keystore;
use crate::crypto::wallet;
use crate::domain::identity::{Identity, WalletInfo};
use crate::domain::vc::{Claim, CredentialType, CustomClaim};
use crate::profile::{Avatar, ProfileId, ProfileSummary};
use crate::AppState;

/// Mirror of `commands::identity` constant. NIST SP 800-63B guidance.
const MIN_PASSWORD_LENGTH: usize = 12;

pub(super) fn validate_password(password: &str) -> Result<(), String> {
    if password.len() < MIN_PASSWORD_LENGTH {
        return Err(format!(
            "Your password must be at least {MIN_PASSWORD_LENGTH} characters long."
        ));
    }
    Ok(())
}

#[derive(Clone, Serialize)]
struct VaultProgress {
    step: String,
    detail: String,
}

fn emit_progress(app: &AppHandle, step: &str, detail: &str) {
    let _ = app.emit(
        "vault-progress",
        VaultProgress {
            step: step.to_string(),
            detail: detail.to_string(),
        },
    );
}

/// Validate the onboarding role/birthdate pair and derive the initial
/// activation state. Both are required: everybody is a learner, so everybody
/// gives a birthdate, and an instructor or parent under 18 is gated exactly
/// like any other minor.
fn resolve_account_fields(
    roles: Option<Vec<String>>,
    birthdate: Option<String>,
) -> Result<AccountFields, String> {
    let today = chrono::Utc::now().date_naive();
    let roles = roles.ok_or_else(|| "Roles are required.".to_string())?;
    let roles = crate::domain::identity::normalize_roles(&roles)?;

    let birthdate = birthdate.ok_or_else(|| "A birthdate is required.".to_string())?;
    let birthdate = crate::domain::identity::validate_birthdate(&birthdate, today)?;

    let activation = if crate::domain::identity::is_minor(&birthdate, today) {
        "pending_guardian"
    } else {
        "active"
    };
    Ok(AccountFields {
        account_roles: crate::domain::identity::roles_to_json(&roles),
        birthdate: Some(birthdate),
        activation_state: activation.to_string(),
    })
}

/// What gets written to `local_identity` for a new profile.
struct AccountFields {
    account_roles: String,
    birthdate: Option<String>,
    activation_state: String,
}

/// Record the self-asserted birthdate as a `SelfAssertion` VC (subject =
/// own DID). The credentials table is the canonical local record store;
/// this VC is local-only and must never be announced or exported publicly.
pub(super) fn issue_birthdate_vc(
    conn: &rusqlite::Connection,
    issuer: &crate::credentials::Issuer,
    birthdate: &str,
) -> Result<(), String> {
    let did = issuer.did();
    let mut properties = serde_json::Map::new();
    properties.insert("birthdate".to_string(), birthdate.into());
    let req = crate::credentials::IssueCredentialRequest {
        credential_type: CredentialType::SelfAssertion,
        subject: did.clone(),
        claim: Claim::Custom(CustomClaim { properties }),
        evidence_refs: vec![],
        expiration_date: None,
        supersedes: None,
        integrity_session_id: None,
        integrity_policy: None,
    };
    let now = crate::clock::now_rfc3339();
    crate::credentials::issue(conn, issuer, &req, &now).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct CreateProfileResponse {
    pub summary: ProfileSummary,
    pub mnemonic: String,
    pub wallet: WalletInfo,
    pub profile: Option<Identity>,
}

#[derive(Debug, Serialize)]
pub struct UnlockProfileResponse {
    pub wallet: WalletInfo,
    pub profile: Option<Identity>,
}

/// Snapshot all on-disk profiles. Safe to call before any profile is unlocked.
#[tauri::command]
pub async fn list_profiles(state: State<'_, AppState>) -> Result<Vec<ProfileSummary>, String> {
    Ok(state.profile_manager.list())
}

/// Returns the id of the currently-unlocked profile, if any. Used by the
/// frontend router to decide whether to route into the app or the picker.
#[tauri::command]
pub async fn get_active_profile_id(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(state.active_id().map(|id| id.as_str().to_string()))
}

#[tauri::command]
pub async fn get_profile_cleanup_required(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.profile_operations.cleanup_required().await)
}

/// Why the on-disk profile data was refused at startup, if it still is.
/// While this returns a reason the profile list is empty and no profile can
/// be created.
#[tauri::command]
pub async fn get_incompatible_profile_data(
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    Ok(state.profile_manager.incompatible_data())
}

/// Move refused profile data into a timestamped directory under the app data
/// directory and unblock profile creation. Returns that directory's path.
#[tauri::command]
pub async fn move_incompatible_profile_data(state: State<'_, AppState>) -> Result<String, String> {
    state
        .profile_manager
        .move_incompatible_data_aside()
        .map(|path| path.display().to_string())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_profile_session_token(
    state: State<'_, AppState>,
) -> Result<Option<crate::profile::scope::ProfileSession>, String> {
    Ok(state.profile_operations.session())
}

/// Create a brand-new profile: reserves an index entry, creates the vault,
/// generates a wallet, opens the DB, and marks the profile active. Returns
/// the mnemonic once so the user can write it down.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_profile(
    app: AppHandle,
    username: String,
    display_name: String,
    network_id: String,
    password: String,
    #[allow(non_snake_case)] avatar: Option<Avatar>,
    roles: Option<Vec<String>>,
    birthdate: Option<String>,
) -> Result<CreateProfileResponse, String> {
    let operations = app.state::<AppState>().profile_operations.clone();
    let cleanup_app = app.clone();
    let ready_app = app.clone();
    let response = operations
        .activate(async move {
            let state = app.state::<AppState>();
            // Username (@handle) and display name are both mandatory.
            let username = crate::domain::identity::validate_username(&username)?;
            let display_name = display_name.trim().to_string();
            if display_name.is_empty() {
                return Err("A display name is required to create a profile.".to_string());
            }
            validate_password(&password)?;
            let AccountFields {
                account_roles,
                birthdate,
                activation_state,
            } = resolve_account_fields(roles, birthdate)?;

            // Refuse if another profile is already active — caller must lock first.
            if state.active_id().is_some() {
                return Err("lock the active profile before creating a new one".to_string());
            }

            emit_progress(&app, "profile", "Reserving profile slot...");
            let avatar = avatar.unwrap_or_default();
            let paths = state
                .profile_manager
                .create_on_network(&display_name, avatar, &network_id)
                .map_err(|e| e.to_string())?;

            // All cryptographic work happens on a blocking thread.
            let paths_for_blocking = paths.clone();
            let password_for_blocking = password.clone();
            emit_progress(&app, "vault", "Creating encrypted vault...");
            let (ks, w) = tokio::task::spawn_blocking(move || {
                #[allow(unused_mut)]
                let mut ks = Keystore::create(&paths_for_blocking.vault_dir, &password_for_blocking)
                    .map_err(|e| e.to_string())?;
                let w = wallet::generate_wallet().map_err(|e| e.to_string())?;
                ks.store_mnemonic(&w.mnemonic).map_err(|e| e.to_string())?;
                Ok::<_, String>((ks, w))
            })
            .await
            .map_err(|e| format!("blocking task failed: {e}"))?
            .map_err(|e: String| e)?;

            emit_progress(&app, "db", "Opening encrypted database...");
            state
                .start_new_profile(paths.clone(), ks)
                .await
                .map_err(|e| format!("failed to bring profile online: {e}"))?;

            // Insert the wallet identity row.
            emit_progress(&app, "db", "Storing identity in local database...");
            {
                let db_guard = state
                    .db
                    .lock()
                    .map_err(|_| "database lock poisoned".to_string())?;
                let db = db_guard.as_ref().ok_or("database not initialized")?;
                db.conn()
                    .execute(
                        "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address, username, display_name, visibility, account_roles, birthdate, activation_state) \
                         VALUES (1, ?1, ?2, ?3, ?4, 'public', ?5, ?6, ?7)",
                        params![
                            w.stake_address.clone(),
                            w.payment_address.clone(),
                            username.clone(),
                            display_name.clone(),
                            account_roles,
                            birthdate,
                            activation_state
                        ],
                    )
                    .map_err(|e| e.to_string())?;

                // Cache the local did:peer:4 short DID + verified 4-key document.
                cache_local_did(db.conn(), &w)?;

                // The birthdate doubles as a self-asserted record in the
                // credentials store (VC-first). Local-only — never gossiped.
                if let Some(b) = &birthdate {
                    issue_birthdate_vc(db.conn(), &crate::credentials::Issuer::from_wallet(&w), b)?;
                }
            }

            emit_progress(&app, "content", "Preparing bundled courses and plugins...");
            crate::commands::demo_courses::install_for_profile(&state).await?;

            state
                .profile_manager
                .touch_unlocked(&paths.id)
                .map_err(|e| e.to_string())?;

            let summary = state
                .profile_manager
                .get(&paths.id)
                .ok_or("just-created profile vanished from index")?;

            emit_progress(&app, "done", "Profile ready");

            Ok(CreateProfileResponse {
                summary,
                mnemonic: w.mnemonic.clone(),
                wallet: WalletInfo {
                    stake_address: w.stake_address.clone(),
                    payment_address: w.payment_address.clone(),
                    has_mnemonic_backup: true,
                },
                profile: read_profile_from_db(&state)?,
            })
        }, async move { cleanup_app.state::<AppState>().stop_active_profile().await })
        .await?;
    profile_ready(&ready_app);
    Ok(response)
}

/// Create a profile from an existing BIP-39 mnemonic. Same flow as
/// [`create_profile`] but reuses caller-supplied recovery words.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn restore_profile_with_mnemonic(
    app: AppHandle,
    username: String,
    display_name: String,
    network_id: String,
    mnemonic: String,
    password: String,
    #[allow(non_snake_case)] avatar: Option<Avatar>,
    roles: Option<Vec<String>>,
    birthdate: Option<String>,
) -> Result<UnlockProfileResponse, String> {
    let operations = app.state::<AppState>().profile_operations.clone();
    let cleanup_app = app.clone();
    let ready_app = app.clone();
    let response = operations
        .activate(async move {
            let state = app.state::<AppState>();
            let username = crate::domain::identity::validate_username(&username)?;
            let display_name = display_name.trim().to_string();
            if display_name.is_empty() {
                return Err("A display name is required to create a profile.".to_string());
            }
            validate_password(&password)?;
            let AccountFields {
                account_roles,
                birthdate,
                activation_state,
            } = resolve_account_fields(roles, birthdate)?;
            if state.active_id().is_some() {
                return Err("lock the active profile before restoring a new one".to_string());
            }

            emit_progress(&app, "profile", "Reserving profile slot...");
            let avatar = avatar.unwrap_or_default();
            let paths = state
                .profile_manager
                .create_on_network(&display_name, avatar, &network_id)
                .map_err(|e| e.to_string())?;

            emit_progress(&app, "validate", "Validating recovery phrase...");
            let paths_for_blocking = paths.clone();
            let password_for_blocking = password.clone();
            let mnemonic_for_blocking = mnemonic.clone();
            let (ks, w) = tokio::task::spawn_blocking(move || {
                let w = wallet::wallet_from_mnemonic(&mnemonic_for_blocking).map_err(|e| e.to_string())?;
                #[allow(unused_mut)]
                let mut ks = Keystore::create(&paths_for_blocking.vault_dir, &password_for_blocking)
                    .map_err(|e| e.to_string())?;
                ks.store_mnemonic(&mnemonic_for_blocking)
                    .map_err(|e| e.to_string())?;
                Ok::<_, String>((ks, w))
            })
            .await
            .map_err(|e| format!("blocking task failed: {e}"))?
            .map_err(|e: String| e)?;

            emit_progress(&app, "db", "Opening encrypted database...");
            state
                .start_new_profile(paths.clone(), ks)
                .await
                .map_err(|e| format!("failed to bring profile online: {e}"))?;

            {
                let db_guard = state
                    .db
                    .lock()
                    .map_err(|_| "database lock poisoned".to_string())?;
                let db = db_guard.as_ref().ok_or("database not initialized")?;
                db.conn()
                    .execute(
                        "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address, username, display_name, visibility, account_roles, birthdate, activation_state) \
                         VALUES (1, ?1, ?2, ?3, ?4, 'public', ?5, ?6, ?7)",
                        params![
                            w.stake_address.clone(),
                            w.payment_address.clone(),
                            username.clone(),
                            display_name.clone(),
                            account_roles,
                            birthdate,
                            activation_state
                        ],
                    )
                    .map_err(|e| e.to_string())?;

                cache_local_did(db.conn(), &w)?;

                if let Some(b) = &birthdate {
                    issue_birthdate_vc(db.conn(), &crate::credentials::Issuer::from_wallet(&w), b)?;
                }
            }

            emit_progress(&app, "content", "Preparing bundled courses and plugins...");
            crate::commands::demo_courses::install_for_profile(&state).await?;

            state
                .profile_manager
                .touch_unlocked(&paths.id)
                .map_err(|e| e.to_string())?;

            emit_progress(&app, "done", "Profile restored");

            Ok(UnlockProfileResponse {
                wallet: WalletInfo {
                    stake_address: w.stake_address.clone(),
                    payment_address: w.payment_address.clone(),
                    has_mnemonic_backup: true,
                },
                profile: read_profile_from_db(&state)?,
            })
        }, async move { cleanup_app.state::<AppState>().stop_active_profile().await })
        .await?;
    profile_ready(&ready_app);
    Ok(response)
}

/// Bring profile-language OS surfaces in line once a profile is active: the
/// Android notification channel is renamed in the background.
fn profile_ready(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(lease) = state
        .profile_operations
        .session()
        .and_then(|session| state.profile_operations.admit(&session).ok())
    else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::notifications::refresh_channel(&app, lease).await {
            log::debug!("notification channel refresh failed: {e}");
        }
    });
}

/// Unlock an existing profile with its password.
#[tauri::command]
pub async fn unlock_profile(
    app: AppHandle,
    id: String,
    password: String,
) -> Result<UnlockProfileResponse, String> {
    let operations = app.state::<AppState>().profile_operations.clone();
    let cleanup_app = app.clone();
    let ready_app = app.clone();
    let response = operations
        .activate(async move {
            let state = app.state::<AppState>();
            let id = ProfileId::parse(&id).map_err(|e| e.to_string())?;

            if state.active_id().is_some() {
                return Err("lock the active profile before unlocking another one".to_string());
            }

            let paths = state.profile_manager.paths_for(&id);
            if state.profile_manager.get(&id).is_none() {
                return Err(format!("profile {id} not found"));
            }

            emit_progress(&app, "vault", "Decrypting vault...");
            let paths_for_blocking = paths.clone();
            let password_for_blocking = password.clone();
            let (ks, w) = tokio::task::spawn_blocking(move || {
                let ks = Keystore::open(&paths_for_blocking.vault_dir, &password_for_blocking)
                    .map_err(|e| e.to_string())?;
                let mnemonic = ks.retrieve_mnemonic().map_err(|e| e.to_string())?;
                let w = wallet::wallet_from_mnemonic(&mnemonic).map_err(|e| e.to_string())?;
                Ok::<_, String>((ks, w))
            })
            .await
            .map_err(|e| format!("blocking task failed: {e}"))?
            .map_err(|e: String| e)?;

            emit_progress(&app, "db", "Opening encrypted database...");
            state.start_active_profile(paths.clone(), ks).await?;

            // Re-create identity row if missing (recovery scenario).
            {
                let db_guard = state
                    .db
                    .lock()
                    .map_err(|_| "database lock poisoned".to_string())?;
                let db = db_guard.as_ref().ok_or("database not initialized")?;
                let exists: bool = db
                    .conn()
                    .query_row(
                        "SELECT COUNT(*) > 0 FROM local_identity WHERE id = 1",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|e| e.to_string())?;

                if !exists {
                    db.conn()
                        .execute(
                            "INSERT INTO local_identity (id, stake_address, payment_address) VALUES (1, ?1, ?2)",
                            params![w.stake_address.clone(), w.payment_address.clone()],
                        )
                        .map_err(|e| e.to_string())?;
                }
                cache_local_did(db.conn(), &w)?;
            }

            emit_progress(&app, "content", "Preparing bundled courses and plugins...");
            crate::commands::demo_courses::install_for_profile(&state).await?;

            state
                .profile_manager
                .touch_unlocked(&paths.id)
                .map_err(|e| e.to_string())?;

            emit_progress(&app, "done", "Profile unlocked");

            Ok(UnlockProfileResponse {
                wallet: WalletInfo {
                    stake_address: w.stake_address.clone(),
                    payment_address: w.payment_address.clone(),
                    has_mnemonic_backup: true,
                },
                profile: read_profile_from_db(&state)?,
            })
        }, async move { cleanup_app.state::<AppState>().stop_active_profile().await })
        .await?;
    profile_ready(&ready_app);
    Ok(response)
}

/// Lock the currently-active profile. Idempotent.
#[tauri::command]
pub async fn lock_profile(app: AppHandle) -> Result<(), String> {
    crate::commands::diagnostics::force_exit(&app);
    let operations = app.state::<AppState>().profile_operations.clone();
    operations
        .lock(async move { app.state::<AppState>().stop_active_profile().await })
        .await
}

/// Rename a profile. Works on any profile, active or not.
#[tauri::command]
pub async fn rename_profile(
    state: State<'_, AppState>,
    id: String,
    display_name: String,
) -> Result<ProfileSummary, String> {
    let display_name = display_name.trim().to_string();
    if display_name.is_empty() {
        return Err("A username is required.".to_string());
    }
    let id = ProfileId::parse(&id).map_err(|e| e.to_string())?;
    state
        .profile_manager
        .rename(&id, &display_name)
        .map_err(|e| e.to_string())?;
    state
        .profile_manager
        .get(&id)
        .ok_or_else(|| format!("profile {id} disappeared after rename"))
}

/// Update a profile's avatar. Works on any profile, active or not.
#[tauri::command]
pub async fn set_profile_avatar(
    state: State<'_, AppState>,
    id: String,
    avatar: Avatar,
) -> Result<ProfileSummary, String> {
    let id = ProfileId::parse(&id).map_err(|e| e.to_string())?;
    state
        .profile_manager
        .set_avatar(&id, avatar)
        .map_err(|e| e.to_string())?;
    state
        .profile_manager
        .get(&id)
        .ok_or_else(|| format!("profile {id} disappeared after avatar update"))
}

/// Delete a profile after verifying the supplied password/PIN opens its vault.
/// Verifies credentials *before* stopping an active profile so a mistyped
/// password never locks the user out of their running session.
#[tauri::command]
pub async fn delete_profile(app: AppHandle, id: String, password: String) -> Result<(), String> {
    let operations = app.state::<AppState>().profile_operations.clone();
    operations
        .run(async move {
            let state = app.state::<AppState>();
            let id = ProfileId::parse(&id).map_err(|e| e.to_string())?;
            if state.profile_manager.get(&id).is_none() {
                return Err(format!("profile {id} not found"));
            }

            // Verify the password actually unlocks the vault first. If the
            // directory is corrupt or the password is wrong we refuse the
            // delete without disturbing any active session.
            let paths = state.profile_manager.paths_for(&id);
            let paths_for_blocking = paths.clone();
            let password_for_blocking = password.clone();
            let verify = tokio::task::spawn_blocking(move || {
                let ks = Keystore::open(&paths_for_blocking.vault_dir, &password_for_blocking)
                    .map_err(|e| e.to_string())?;
                let _ = ks.lock();
                Ok::<(), String>(())
            })
            .await
            .map_err(|e| format!("blocking task failed: {e}"))?;
            verify?;

            // Now that credentials are verified, cleanly stop the profile if
            // it is currently active so all DB/P2P file handles are released.
            if state.active_id().as_ref() == Some(&id) {
                crate::commands::diagnostics::force_exit(&app);
                state.stop_active_profile().await?;
            }

            state.profile_manager.delete(&id).map_err(|e| e.to_string())
        })
        .await
}

fn cache_local_did(conn: &rusqlite::Connection, w: &wallet::Wallet) -> Result<(), String> {
    crate::settings::SettingsStore::set(
        conn,
        crate::settings::registry::keys::IDENTITY_LOCAL_DID,
        w.did.as_str().to_string(),
    )
    .map_err(|e| e.to_string())?;
    crate::crypto::did::store_did_document(conn, w.did_long.as_str()).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_profile_from_db(state: &State<'_, AppState>) -> Result<Option<Identity>, String> {
    let db_guard = state
        .db
        .lock()
        .map_err(|_| "database lock poisoned".to_string())?;
    let Some(db) = db_guard.as_ref() else {
        return Ok(None);
    };
    Ok(db
        .conn()
        .query_row(
            "SELECT stake_address, payment_address, username, display_name, bio, avatar_cid, visibility, profile_hash, created_at, updated_at
             FROM local_identity WHERE id = 1",
            [],
            |row| {
                Ok(Identity {
                    stake_address: row.get(0)?,
                    payment_address: row.get(1)?,
                    username: row.get(2)?,
                    display_name: row.get(3)?,
                    bio: row.get(4)?,
                    avatar_cid: row.get(5)?,
                    visibility: row.get(6)?,
                    profile_hash: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            },
        )
        .ok())
}
