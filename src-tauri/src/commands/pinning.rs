//! IPC commands for PinBoard management + quota introspection.
//!
//! Per spec §12 + §20.4: a node can opt-in to pin specific subjects'
//! content, and observe other peers' commitments. The IPC handlers
//! are thin adapters around `content_store::pinboard` + `crypto::wallet` —
//! unit tests hit the impls directly.

use crate::profile::scope::ProfileState as State;
use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::Connection;

use crate::content_store::pinboard::{declare_commitment, list_pinners_for, revoke_commitment};
use crate::crypto::did::Did;
use crate::crypto::wallet;
use crate::db::executor::DatabaseWorkload;
use crate::p2p::pinboard::PinboardCommitment;
use crate::AppState;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QuotaBreakdown {
    pub subject_authored_bytes: u64,
    pub pinboard_bytes: u64,
    pub cache_bytes: u64,
    pub enrollment_bytes: u64,
    pub total_quota_bytes: u64,
}

/// Pure-function declare path. Inserts the commitment via
/// `content_store::pinboard::declare_commitment`, signs the row with the
/// profile's key, and returns it ready to broadcast on `TOPIC_PINBOARD`.
/// Receivers verify that signature against the pinner DID, so an unsigned row
/// is one every peer drops.
pub fn declare_my_commitment_impl(
    conn: &Connection,
    pinner_did: &Did,
    subject_did: &Did,
    scope: &[String],
    signing_key: &HybridSigningKey,
) -> Result<PinboardCommitment, String> {
    declare_commitment(conn, pinner_did, subject_did, scope, signing_key)
}

pub fn list_my_commitments_impl(
    conn: &Connection,
    pinner_did: &Did,
) -> Result<Vec<PinboardCommitment>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, pinner_did, subject_did, scope, commitment_since, \
                    revoked_at, signature, public_key \
             FROM pinboard_observations WHERE pinner_did = ?1 \
             ORDER BY commitment_since DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![pinner_did.as_str()], |r| {
            let scope_json: String = r.get(3)?;
            let scope: Vec<String> = serde_json::from_str(&scope_json).unwrap_or_default();
            Ok(PinboardCommitment {
                id: r.get(0)?,
                pinner_did: r.get(1)?,
                pinner_did_document: None,
                subject_did: r.get(2)?,
                scope,
                commitment_since: r.get(4)?,
                revoked_at: r.get(5)?,
                signature: r.get(6)?,
                public_key: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn list_incoming_commitments_impl(
    conn: &Connection,
    self_did: &Did,
) -> Result<Vec<PinboardCommitment>, String> {
    // "Incoming" = commitments made by OTHERS to pin OUR content.
    list_pinners_for(conn, self_did)
}

pub fn quota_breakdown_impl(conn: &Connection) -> Result<QuotaBreakdown, String> {
    // Per-tier byte accounting via SQL aggregates on the `pins`
    // table. Mirrors the 5-tier eviction classification in
    // `content_store::storage::list_evictable_pins`:
    //   - subject_authored: auto_unpin = 0
    //   - pinboard:         pin_type = 'pinboard'
    //   - enrollment:       pin_type = 'course' (regardless of
    //                       active/completed — the hot vs cold split
    //                       is an eviction-order concern, not a
    //                       quota-category one)
    //   - cache:            pin_type = 'cache'
    let sum = |pred: &str| -> Result<u64, String> {
        let sql = format!("SELECT COALESCE(SUM(size_bytes), 0) FROM pins WHERE {pred}");
        conn.query_row(&sql, [], |row| row.get::<_, i64>(0))
            .map(|n| n.max(0) as u64)
            .map_err(|e| format!("quota sum: {e}"))
    };
    let subject_authored_bytes = sum("auto_unpin = 0")?;
    let pinboard_bytes = sum("pin_type = 'pinboard' AND auto_unpin = 1")?;
    let cache_bytes = sum("pin_type = 'cache' AND auto_unpin = 1")?;
    let enrollment_bytes = sum("pin_type = 'course' AND auto_unpin = 1")?;
    let total_quota_bytes: u64 = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'storage_quota_bytes'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok(QuotaBreakdown {
        subject_authored_bytes,
        pinboard_bytes,
        cache_bytes,
        enrollment_bytes,
        total_quota_bytes,
    })
}

async fn load_pinner_key(state: &State<'_, AppState>) -> Result<(HybridSigningKey, Did), String> {
    let ks_guard = state.keystore.lock().await;
    let ks = ks_guard.as_ref().ok_or("vault is locked — unlock first")?;
    let mnemonic = ks.retrieve_mnemonic().map_err(|e| e.to_string())?;
    drop(ks_guard);
    let w = wallet::wallet_from_mnemonic(&mnemonic).map_err(|e| e.to_string())?;
    let signing_key = w.hybrid_signing_key();
    let did = w.did.clone();
    Ok((signing_key, did))
}

#[tauri::command]
pub async fn declare_pinboard_commitment(
    state: State<'_, AppState>,
    subject_did: String,
    scope: Vec<String>,
) -> Result<PinboardCommitment, String> {
    let (signing_key, pinner) = load_pinner_key(&state).await?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "pinboard.declare",
            move |db| {
                declare_my_commitment_impl(
                    db.conn(),
                    &pinner,
                    &Did(subject_did),
                    &scope,
                    &signing_key,
                )
            },
        )
        .await
}

#[tauri::command]
pub async fn revoke_pinboard_commitment(
    state: State<'_, AppState>,
    commitment_id: String,
) -> Result<(), String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "pinboard.revoke",
            move |db| revoke_commitment(db.conn(), &commitment_id),
        )
        .await
}

#[tauri::command]
pub async fn list_my_commitments(
    state: State<'_, AppState>,
) -> Result<Vec<PinboardCommitment>, String> {
    let (signing_key, pinner) = load_pinner_key(&state).await?;
    drop(signing_key);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "pinboard.list-mine",
            move |db| list_my_commitments_impl(db.conn(), &pinner),
        )
        .await
}

#[tauri::command]
pub async fn list_incoming_commitments(
    state: State<'_, AppState>,
) -> Result<Vec<PinboardCommitment>, String> {
    let (signing_key, self_did) = load_pinner_key(&state).await?;
    drop(signing_key);
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "pinboard.list-incoming",
            move |db| list_incoming_commitments_impl(db.conn(), &self_did),
        )
        .await
}

#[tauri::command]
pub async fn get_quota_breakdown(state: State<'_, AppState>) -> Result<QuotaBreakdown, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "pinboard.quota-breakdown",
            move |db| quota_breakdown_impl(db.conn()),
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_breakdown_preserves_ui_wire_keys() {
        // The frontend dashboard reads these exact snake_case keys to render
        // the tiered storage breakdown; pin the wire object shape rather than
        // a self-referential struct round-trip.
        let q = QuotaBreakdown {
            subject_authored_bytes: 1_000,
            pinboard_bytes: 2_000,
            cache_bytes: 3_000,
            enrollment_bytes: 4_000,
            total_quota_bytes: 10_000,
        };
        let wire = serde_json::to_value(&q).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "subject_authored_bytes": 1_000,
                "pinboard_bytes": 2_000,
                "cache_bytes": 3_000,
                "enrollment_bytes": 4_000,
                "total_quota_bytes": 10_000,
            })
        );
    }

    #[test]
    fn declare_then_list_my_commitments_round_trips() {
        use crate::db::Database;
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let sk = ed25519_dalek::SigningKey::from_bytes(&[3u8; 32]);
        let pinner = crate::crypto::did::test_did(&sk);
        let subject = Did("did:key:zSubject".into());
        let c = declare_my_commitment_impl(
            db.conn(),
            &pinner,
            &subject,
            &["credentials".into()],
            &crate::crypto::did::test_hybrid(&sk),
        )
        .unwrap();
        let mine = list_my_commitments_impl(db.conn(), &pinner).unwrap();
        assert!(mine.iter().any(|x| x.id == c.id));
    }

    #[test]
    fn list_incoming_commitments_returns_others_pinning_us() {
        // Someone else commits to pin OUR content ⇒ shows up in
        // incoming. Our OWN commitments to pin our own content also
        // surface here (subject == self).
        use crate::db::Database;
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let me = Did("did:key:zMe".into());
        let other_sk = ed25519_dalek::SigningKey::from_bytes(&[4u8; 32]);
        let other = crate::crypto::did::test_did(&other_sk);
        declare_my_commitment_impl(
            db.conn(),
            &other,
            &me,
            &["credentials".into()],
            &crate::crypto::did::test_hybrid(&other_sk),
        )
        .unwrap();
        let incoming = list_incoming_commitments_impl(db.conn(), &me).unwrap();
        assert!(incoming.iter().any(|c| c.pinner_did == other.as_str()));
    }
}
