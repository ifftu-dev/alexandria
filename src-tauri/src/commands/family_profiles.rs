use crate::profile::scope::ProfileLease;
use crate::profile::scope::ProfileState as State;
use crate::profile::{ProfileManager, ProfileSummary, UnlockMode};
use crate::AppState;
use tauri::{AppHandle, Manager};

use crate::crypto::{family_unlock, keystore::Keystore, wallet};
use crate::db::Database;
use crate::domain::identity::{is_minor, roles_from_json, validate_birthdate};
use crate::settings::{registry::keys::IDENTITY_LOCAL_DID, SettingsStore};
use rusqlite::{params, Connection};

#[tauri::command]
pub async fn create_local_child_profile(
    state: State<'_, AppState>,
    display_name: String,
    birthdate: String,
    password: String,
) -> Result<ProfileSummary, String> {
    let manager = state.profile_manager.clone();
    super::with_conn(&state, "profile.create-local-child", move |adult| {
        create_child(adult, &manager, &display_name, &birthdate, &password)
    })
    .await
}

fn create_child(
    adult: &Connection,
    manager: &ProfileManager,
    display_name: &str,
    birthdate: &str,
    password: &str,
) -> Result<ProfileSummary, String> {
    let today = chrono::Utc::now().date_naive();
    let (roles, parent_birthdate, activation): (String, String, String) = adult
        .query_row(
            "SELECT account_roles, birthdate, activation_state FROM local_identity WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let parent_birthdate = validate_birthdate(&parent_birthdate, today)?;
    if activation != "active"
        || is_minor(&parent_birthdate, today)
        || !roles_from_json(&roles).iter().any(|r| r == "parent")
    {
        return Err("Open an adult parent profile to create a local child notebook.".into());
    }
    let birthdate = validate_birthdate(birthdate, today)?;
    if !is_minor(&birthdate, today) {
        return Err("A local child notebook requires a child's birthdate.".into());
    }
    super::profile::validate_password(password)?;
    let display_name = display_name.trim();
    let mut created = None;
    let result = crate::db::with_transaction(adult, || {
        let paths = manager.create_local_child(display_name, |paths| {
            let inner = family_unlock::random_vault_password();
            #[allow(unused_mut)]
            let mut vault = Keystore::create(&paths.vault_dir, &inner).map_err(|e| e.to_string())?;
            let wallet = wallet::generate_wallet().map_err(|e| e.to_string())?;
            vault.store_mnemonic(&wallet.mnemonic).map_err(|e| e.to_string())?;
            family_unlock::install(&paths.vault_dir, UnlockMode::AdultAssisted, password, &inner)
                .map_err(|e| e.to_string())?;
            let db = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).map_err(|e| e.to_string())?;
            db.run_migrations().map_err(|e| e.to_string())?;
            let conn = db.conn();
            let network = crate::network_profile::embedded_preprod().map_err(|e| e.to_string())?;
            crate::db::governance_genesis::pin_default_genesis(conn, network)?;
            let issuer = crate::credentials::Issuer::from_wallet(&wallet);
            let did = issuer.did().as_str().to_owned();
            conn.execute(
                "INSERT INTO local_identity(id,stake_address,payment_address,display_name,visibility,account_roles,birthdate,activation_state)
                 VALUES (1,?1,?2,?3,'private','[\"learner\"]',?4,'pending_guardian')",
                params![wallet.stake_address, wallet.payment_address, display_name, birthdate],
            ).map_err(|e| e.to_string())?;
            crate::profile::identity::issue_birthdate_vc(conn, &issuer, &birthdate)?;
            SettingsStore::set(conn, IDENTITY_LOCAL_DID, did.clone()).map_err(|e| e.to_string())?;
            crate::crypto::did::store_did_document(conn, wallet.did_long.as_str())
                .map_err(|e| e.to_string())?;
            crate::crypto::did::store_did_document(adult, wallet.did_long.as_str())
                .map_err(|e| e.to_string())?;
            adult.execute(
                "INSERT INTO guardian_child_identities(child_key,local_profile_id,display_name) VALUES (?1,?2,?3)",
                params![did, paths.id.as_str(), display_name],
            ).map_err(|e| e.to_string())?;
            Ok(())
        }).map_err(|e| e.to_string())?;
        created = Some(paths.id.clone());
        manager
            .get(&paths.id)
            .ok_or_else(|| "New profile missing from picker".to_string())
    });
    if result.is_err() {
        if let Some(id) = created {
            manager.delete(&id).map_err(|e| e.to_string())?;
        }
    }
    result
}

#[derive(Clone, Copy, serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    Keep,
    Pause,
}

#[derive(Clone, serde::Deserialize)]
pub struct LinkReview {
    link_id: String,
    previous_status: String,
    decision: ReviewDecision,
}

fn apply_reviews(conn: &Connection, reviews: &[LinkReview]) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT id,status FROM guardian_links WHERE side='ward' AND status!='revoked'")
        .map_err(|e| e.to_string())?;
    let links = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<std::collections::BTreeMap<_, _>, _>>()
        .map_err(|e| e.to_string())?;
    let mut remaining = links;
    for review in reviews {
        if remaining.remove(&review.link_id).as_deref() != Some(&review.previous_status) {
            return Err("The linked adults changed. Review them again.".into());
        }
        if review.decision == ReviewDecision::Pause && review.previous_status != "paused" {
            crate::p2p::guardian::pause_link(conn, &review.link_id, None)?;
        }
    }
    if !remaining.is_empty() {
        return Err("Review every linked adult.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn complete_profile_handover(
    app: AppHandle,
    lease: ProfileLease,
    current_password: String,
    unlock_mode: UnlockMode,
    new_password: String,
    reviews: Vec<LinkReview>,
) -> Result<(), String> {
    let session = lease.session_id().clone();
    let state = app.state::<AppState>();
    let id = state
        .active_id()
        .ok_or("Unlock the child notebook first.")?;
    let manager = state.profile_manager.clone();
    let operations = state.profile_operations.clone();
    let executor = state.db_executor.clone();
    // A simultaneous lock must be able to drain before we take the transition
    // gate. finish_and_lock re-admits only this exact session inside the gate.
    drop(lease);
    operations
        .finish_and_lock(
            session,
            move |lease| async move {
                executor
                    .execute(
                        crate::db::executor::DatabaseWorkload::Learner,
                        lease,
                        "profile.complete-handover",
                        move |db| {
                            handover(
                                db.conn(),
                                &manager,
                                &id,
                                &current_password,
                                unlock_mode,
                                &new_password,
                                &reviews,
                            )
                        },
                    )
                    .await
            },
            async move {
                super::diagnostics::force_exit(&app);
                app.state::<AppState>().stop_active_profile().await
            },
        )
        .await
}

fn handover(
    conn: &Connection,
    manager: &ProfileManager,
    id: &crate::profile::ProfileId,
    current_password: &str,
    unlock_mode: UnlockMode,
    new_password: &str,
    reviews: &[LinkReview],
) -> Result<(), String> {
    let profile = manager.get(id).ok_or("Notebook missing from picker.")?;
    if !profile.local_child || profile.unlock_mode != UnlockMode::AdultAssisted {
        return Err("Open an adult-managed child notebook for handover.".into());
    }
    match unlock_mode {
        UnlockMode::Password => super::profile::validate_password(new_password)?,
        UnlockMode::AgeAppropriatePin
            if (6..=12).contains(&new_password.len())
                && new_password.bytes().all(|b| b.is_ascii_digit()) => {}
        _ => return Err("Choose a password or a PIN of 6 to 12 digits.".into()),
    }
    let paths = manager.paths_for(id);
    let change = family_unlock::prepare_handover(
        &paths.vault_dir,
        current_password,
        unlock_mode,
        new_password,
    )
    .map_err(|e| e.to_string())?;
    // Persist the learner's privacy decisions before publishing the credential.
    crate::db::with_transaction(conn, || apply_reviews(conn, reviews))?;
    manager.finish_handover(id, unlock_mode, change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::keystore::Keystore;
    use crate::db::Database;

    fn adult_database() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute("INSERT INTO local_identity(id, stake_address, payment_address, account_roles, birthdate) VALUES (1,'adult','pay','[\"learner\",\"parent\"]','1984-06-10')", []).unwrap();
        db
    }

    #[test]
    fn only_an_active_adult_parent_can_provision_a_child_notebook() {
        let dir = tempfile::tempdir().unwrap();
        let manager = ProfileManager::open(dir.path()).unwrap();
        let adult = adult_database();
        let create = |child_birthdate| {
            create_child(
                adult.conn(),
                &manager,
                "Robin",
                child_birthdate,
                "assisted password",
            )
        };
        assert!(create("1980-01-01").is_err());
        for (roles, birthdate, activation) in [
            (r#"["learner"]"#, "1980-01-01", "active"),
            (r#"["parent"]"#, "2020-01-01", "active"),
            (r#"["parent"]"#, "1980-01-01", "pending_guardian"),
        ] {
            adult
                .conn()
                .execute(
                    "UPDATE local_identity SET account_roles=?1,birthdate=?2,activation_state=?3",
                    params![roles, birthdate, activation],
                )
                .unwrap();
            assert!(create("2020-01-01").is_err());
        }
        assert!(manager.list().is_empty());
    }

    #[test]
    fn repeated_local_child_creation_uses_fresh_identities_and_keeps_activation_pending() {
        let dir = tempfile::tempdir().unwrap();
        let manager = ProfileManager::open(dir.path()).unwrap();
        let adult = adult_database();
        let create = || {
            create_child(
                adult.conn(),
                &manager,
                "Robin",
                "2020-04-06",
                "assisted password",
            )
            .unwrap()
        };
        let a = create();
        let b = create();
        assert_ne!(a.id, b.id);
        assert_eq!(a.unlock_mode, UnlockMode::AdultAssisted);
        let mut dids = Vec::new();
        for summary in [a, b] {
            let paths = manager.paths_for(&summary.id);
            let vault = Keystore::open(&paths.vault_dir, "assisted password").unwrap();
            let child = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).unwrap();
            let did = crate::settings::SettingsStore::get(
                child.conn(),
                crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            );
            let adult_key: String = adult.conn().query_row("SELECT child_key FROM guardian_child_identities WHERE local_profile_id=?1 AND link_id IS NULL", [summary.id.as_str()], |r| r.get(0)).unwrap();
            assert_eq!(adult_key, did);
            assert!(did.starts_with("did:peer:4zQm"));
            assert_eq!(
                child
                    .conn()
                    .query_row(
                        "SELECT activation_state FROM local_identity WHERE id=1",
                        [],
                        |r| r.get::<_, String>(0)
                    )
                    .unwrap(),
                "pending_guardian"
            );
            assert!(crate::ai_access::may_use_remote_service(child.conn()).is_err());
            assert_eq!(
                child
                    .conn()
                    .query_row("SELECT count(*) FROM guardian_links", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
            dids.push(did);
        }
        assert_ne!(dids[0], dids[1]);
        let week =
            crate::domain::family_planner::read_week(adult.conn(), chrono::Utc::now().date_naive())
                .unwrap();
        let planner = serde_json::to_value(week).unwrap();
        let children = planner["children"].as_array().unwrap();
        assert_eq!(children.len(), 2);
        for did in dids {
            assert!(children
                .iter()
                .any(|child| child["child_key"] == did && child["display_name"] == "Robin"));
        }
    }
    #[test]
    fn guardian_pairing_joins_a_created_local_notebook_and_its_planner_history() {
        use crate::{domain::guardian::NotebookCover, guardian_notebooks, p2p::guardian};

        let dir = tempfile::tempdir().unwrap();
        let manager = ProfileManager::open(dir.path()).unwrap();
        let adult = adult_database();
        let summary = create_child(
            adult.conn(),
            &manager,
            "Robin",
            "2020-04-06",
            "assisted password",
        )
        .unwrap();
        let local = guardian_notebooks::local_notebooks(adult.conn()).unwrap();
        assert_eq!(local.len(), 1);
        let did = &local[0].child_key;
        assert!(did.starts_with("did:peer:4zQm"));
        adult.conn().execute("INSERT INTO family_activities(id,title,scheduled_day) VALUES ('plan','Seed study','2026-12-07')", []).unwrap();
        adult.conn().execute("INSERT INTO family_activity_participants(activity_id,child_key,role_title) VALUES ('plan',?1,'Draw a seed')", [did]).unwrap();

        // The learner chooses a cover while unlocked in their own notebook.
        let paths = manager.paths_for(&summary.id);
        let vault = Keystore::open(&paths.vault_dir, "assisted password").unwrap();
        let child = Database::open_encrypted(&paths.db_path, &vault.derive_db_key()).unwrap();
        let cover = NotebookCover {
            cover_preset: "garden".into(),
            cover_story: "My seedlings".into(),
            ..Default::default()
        };
        guardian_notebooks::save_own_cover(child.conn(), &cover).unwrap();
        let payload = guardian::build_initial_link_payload(child.conn()).unwrap();
        assert_eq!(&payload.child_did, did);
        assert!(
            guardian_notebooks::local_notebooks(adult.conn()).unwrap()[0]
                .cover
                .cover_story
                .is_empty()
        );

        // The verified link supplies the DID. Receipt processing uses the adult's database.
        adult.conn().execute("INSERT INTO guardian_links (id,side,peer_did,shared_key,status) VALUES ('verified','guardian',?1,zeroblob(32),'active')", [did]).unwrap();
        guardian::apply_activity_payload(adult.conn(), "verified", &payload).unwrap();
        assert!(guardian_notebooks::local_notebooks(adult.conn())
            .unwrap()
            .is_empty());
        assert_eq!(
            guardian_notebooks::notebook(adult.conn(), "verified")
                .unwrap()
                .cover,
            cover
        );
        let profile: String = adult.conn().query_row("SELECT local_profile_id FROM guardian_child_identities WHERE child_key=?1 AND link_id='verified'", [did], |row| row.get(0)).unwrap();
        assert_eq!(profile, summary.id.as_str());
        let week =
            crate::domain::family_planner::read_week(adult.conn(), "2026-12-07".parse().unwrap())
                .unwrap();
        let week = serde_json::to_value(week).unwrap();
        assert_eq!(week["children"].as_array().unwrap().len(), 1);
        assert_eq!(week["children"][0]["child_key"], did.as_str());
        assert_eq!(
            week["activities"][0]["participants"][0]["role_title"],
            "Draw a seed"
        );
    }

    #[test]
    fn handover_changes_the_picker_and_actual_unlock_without_activating_the_child() {
        let dir = tempfile::tempdir().unwrap();
        let manager = ProfileManager::open(dir.path()).unwrap();
        let adult = adult_database();
        let child = create_child(
            adult.conn(),
            &manager,
            "Robin",
            "2020-04-06",
            "assisted password",
        )
        .unwrap();
        let paths = manager.paths_for(&child.id);
        let old = Keystore::open(&paths.vault_dir, "assisted password").unwrap();
        let db = Database::open_encrypted(&paths.db_path, &old.derive_db_key()).unwrap();
        let finish = |current, pin| {
            handover(
                db.conn(),
                &manager,
                &child.id,
                current,
                UnlockMode::AgeAppropriatePin,
                pin,
                &[],
            )
        };
        assert!(finish("wrong current", "247139").is_err());
        assert!(finish("assisted password", "12").is_err());
        finish("assisted password", "247139").unwrap();
        assert!(finish("assisted password", "913742").is_err());
        let summary = ProfileManager::open(dir.path())
            .unwrap()
            .get(&child.id)
            .unwrap();
        assert_eq!(
            summary.management_mode,
            crate::profile::ManagementMode::SelfManaged
        );
        assert_eq!(summary.unlock_mode, UnlockMode::AgeAppropriatePin);
        assert!(Keystore::open(&paths.vault_dir, "assisted password").is_err());
        let new = Keystore::open(&paths.vault_dir, "247139").unwrap();
        let reopened = Database::open_encrypted(&paths.db_path, &new.derive_db_key()).unwrap();
        assert_eq!(
            reopened
                .conn()
                .query_row("SELECT activation_state FROM local_identity", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
            "pending_guardian"
        );
    }

    #[test]
    fn handover_requires_a_current_explicit_review_of_every_adult() {
        let db = adult_database();
        let conn = db.conn();
        for id in ["first", "second"] {
            conn.execute("INSERT INTO guardian_links(id,side,peer_did,shared_key,status) VALUES (?1,'ward',?1,zeroblob(32),'active')", [id]).unwrap();
        }
        let review = |id: &str, decision| LinkReview {
            link_id: id.to_string(),
            previous_status: "active".into(),
            decision,
        };
        let pause = review("first", ReviewDecision::Pause);
        assert!(crate::db::with_transaction(conn, || apply_reviews(
            conn,
            std::slice::from_ref(&pause)
        ))
        .is_err());
        assert!(crate::db::with_transaction(conn, || apply_reviews(
            conn,
            &[pause.clone(), pause.clone()]
        ))
        .is_err());
        apply_reviews(
            conn,
            &[pause.clone(), review("second", ReviewDecision::Keep)],
        )
        .unwrap();
        assert!(apply_reviews(conn, &[pause, review("second", ReviewDecision::Keep)]).is_err());
        let preview =
            crate::p2p::guardian::preview_assessment_disclosure(conn, "after", false).unwrap();
        assert_eq!(
            preview
                .iter()
                .filter(|p| p.will_share)
                .map(|p| p.link_id.as_str())
                .collect::<Vec<_>>(),
            ["second"]
        );
    }
    #[tokio::test]
    async fn local_child_can_use_the_review_ipc_but_cannot_start_guardian_sharing_before_activation(
    ) {
        use crate::profile::scope::tests::request_command;
        use std::sync::Arc;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let directory = tempfile::tempdir().unwrap();
        let state = crate::profile::lifecycle_tests::state_in(directory.path());
        let paths = state
            .profile_manager
            .create_local_child("Learner", |_| Ok(()))
            .unwrap();
        *state.active.write().unwrap() = Some(crate::ActiveProfile {
            id: paths.id.clone(),
            paths,
            offline_family_session: true,
        });
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        *state.db.lock().unwrap() = Some(db);
        let operations = state.profile_operations.clone();
        let app = mock_builder()
            .manage(Arc::try_unwrap(state).unwrap_or_else(|_| panic!("unique app state")))
            .invoke_handler(tauri::generate_handler![
                crate::commands::guardian::guardian_list_links,
                crate::commands::guardian::guardian_sync_now
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        let view = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        operations
            .activate(async { Ok(()) }, async { Ok(()) })
            .await
            .unwrap();
        let token = operations.session().unwrap().to_string();
        assert_eq!(
            request_command(&view, Some(&token), "guardian_list_links")
                .await
                .unwrap(),
            serde_json::json!([])
        );
        let denied = request_command(&view, Some(&token), "guardian_sync_now")
            .await
            .unwrap_err();
        assert!(
            denied.to_string().contains("activated notebook"),
            "{denied}"
        );
    }
}
