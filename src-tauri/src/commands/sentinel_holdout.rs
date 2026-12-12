//! Sentinel DAO holdout evaluation set — encrypted, Shamir-split.
//!
//! The holdout is an unpublished labeled-samples blob the DAO uses to
//! measure Sentinel's classifier accuracy and false-positive rate
//! without leaking evaluation criteria to attackers (decision 7 in
//! `docs/sentinel-federation.md`).
//!
//! Crypto stack:
//!   1. Random AES-256 key → AES-256-GCM encrypt the blob
//!   2. Shamir-split the key into N shares over GF(256)
//!   3. Seal each share to one committee member's published `#key-xwing`
//!      encapsulation key (1,216 bytes, resolved from their hash-verified
//!      `did:peer:4` document) via [`crate::crypto::seal`] using fresh
//!      ephemeral randomness per share
//!   4. Pin the encrypted blob; store metadata + versioned key policy in SQL
//!
//! Decrypt flow (out-of-band coordination between ≥ `threshold` members):
//!   1. Each member calls [`sentinel_holdout_unseal_share`] locally; the
//!      backend decapsulates their share using their unlocked profile's
//!      `Wallet::sealing_xwing_key` (no secret material crosses IPC)
//!   2. The evaluator collects ≥ `threshold` shares (via P2P, DMs,
//!      whatever the DAO coordinates on) and calls
//!      [`sentinel_holdout_evaluate`] with them
//!   3. Shamir combines → AES decrypts → parsed [`PriorBlob`] is returned
//!      for client-side evaluation against the local classifier

use std::collections::BTreeSet;

use alexandria_verify::did::{long_to_short, Did, IdentityPublicKeys};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use x_wing::DecapsulationKey;
use zeroize::{Zeroize, Zeroizing};

use crate::content_store::{content, storage};
use crate::crypto::group_key::{decrypt_message, encrypt_message, generate_group_key};
use crate::crypto::hash::entity_id;
use crate::crypto::seal;
use crate::crypto::shamir::{self, Share};
use crate::crypto::wallet;
use crate::db::executor::DatabaseWorkload;
use crate::profile::scope::ProfileState as State;
use crate::sentinel::prior_blob::{validate_prior_blob, ModelKind, PriorBlob};
use crate::AppState;

/// Pin type for encrypted holdout blobs, kept apart from cache pins so
/// eviction never drops a holdout set.
const PIN_TYPE_SENTINEL_HOLDOUT: &str = "sentinel_holdout";

/// Policy schema version 2 seals each Shamir share with X-Wing (`AXW1`) to
/// the member's `#key-xwing` from their `did:peer:4` document. Legacy v1
/// classical X25519 policies are rejected.
const KEY_POLICY_VERSION: u8 = 2;

/// HKDF/AAD domain separation string for Sentinel holdout share sealing.
const SENTINEL_HOLDOUT_SEAL_DOMAIN: &[u8] = b"alexandria:seal:sentinel-holdout:v1";

// ============================================================================
// Types
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSealRequest {
    pub stake_address: String,
    /// Committee member's long-form `did:peer:4zQm...:z...`, from which their
    /// hash-verified `#key-xwing` encapsulation key (1,216 bytes) is resolved.
    pub did_document: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedShare {
    pub share_index: u8,
    pub stake_address: String,
    /// Short-form `did:peer:4zQm...` of the committee member.
    pub member_did: String,
    /// Hex-encoded `AXW1` X-Wing sealed Shamir share envelope.
    pub sealed_share_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyPolicy {
    pub version: u8,
    pub model_kind: String,
    pub threshold: u8,
    pub shares: Vec<SealedShare>,
}

#[derive(Deserialize)]
pub struct UploadHoldoutRequest {
    pub model_kind: String,
    pub threshold: u8,
    pub members: Vec<MemberSealRequest>,
    /// The labeled-samples blob bytes. Must parse under the prior-blob
    /// envelope with the same `model_kind`. Keep this in memory only —
    /// it's the plaintext holdout.
    pub plaintext: Vec<u8>,
}

impl std::fmt::Debug for UploadHoldoutRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadHoldoutRequest")
            .field("model_kind", &self.model_kind)
            .field("threshold", &self.threshold)
            .field("member_count", &self.members.len())
            .field("plaintext", &"<redacted>")
            .finish()
    }
}

impl Drop for UploadHoldoutRequest {
    fn drop(&mut self) {
        self.plaintext.zeroize();
    }
}

#[derive(Debug, Serialize)]
pub struct UploadHoldoutResponse {
    pub holdout_id: String,
    pub encrypted_cid: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HoldoutRef {
    pub id: String,
    pub encrypted_cid: String,
    pub model_kind: String,
    pub threshold: u8,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsealShareRequest {
    pub holdout_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct PlaintextShare {
    pub share_index: u8,
    pub y_hex: String,
}

impl std::fmt::Debug for PlaintextShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlaintextShare")
            .field("share_index", &self.share_index)
            .field("y_hex", &"<redacted>")
            .finish()
    }
}

impl Drop for PlaintextShare {
    fn drop(&mut self) {
        self.y_hex.zeroize();
    }
}

#[derive(Debug, Deserialize)]
pub struct EvaluateRequest {
    pub holdout_id: String,
    pub shares: Vec<PlaintextShare>,
}

// ============================================================================
// Pure sealing / policy helpers
// ============================================================================

fn share_aad(
    model_kind: &str,
    threshold: u8,
    share_index: u8,
    member_did: &str,
    stake_address: &str,
) -> Vec<u8> {
    format!("{model_kind}\0{threshold}\0{share_index}\0{member_did}\0{stake_address}").into_bytes()
}

fn parse_policy_json(policy_json: &str) -> Result<KeyPolicy, String> {
    let policy: KeyPolicy =
        serde_json::from_str(policy_json).map_err(|e| format!("policy parse: {e}"))?;
    if policy.version != KEY_POLICY_VERSION {
        return Err(format!(
            "unsupported holdout key policy version {} (expected {KEY_POLICY_VERSION})",
            policy.version
        ));
    }
    Ok(policy)
}

fn seal_holdout_policy(
    model_kind: &str,
    threshold: u8,
    members: &[MemberSealRequest],
    shares: &[Share],
) -> Result<KeyPolicy, String> {
    if members.len() != shares.len() {
        return Err("member count does not match share count".into());
    }

    let mut seen_dids = BTreeSet::new();
    let mut seen_xwing = BTreeSet::new();
    let mut sealed_shares = Vec::with_capacity(members.len());

    for (share, member) in shares.iter().zip(members.iter()) {
        let long_did = Did(member.did_document.clone());
        let identity = IdentityPublicKeys::from_long_did(&long_did).map_err(|e| {
            format!(
                "member {}: invalid did:peer:4 document: {e}",
                member.stake_address
            )
        })?;
        let short_did = long_to_short(member.did_document.as_str())
            .map_err(|e| format!("member {}: invalid did:peer:4: {e}", member.stake_address))?;
        if !seen_dids.insert(short_did.as_str().to_string()) {
            return Err(format!("duplicate member DID: {}", short_did.as_str()));
        }
        if !seen_xwing.insert(*identity.xwing) {
            return Err(format!(
                "duplicate member X-Wing sealing key for {}",
                short_did.as_str()
            ));
        }

        let recipient_pk = seal::encapsulation_key_from_identity(&identity)
            .map_err(|e| format!("member {}: {e}", member.stake_address))?;
        let aad = share_aad(
            model_kind,
            threshold,
            share.x,
            short_did.as_str(),
            &member.stake_address,
        );
        let sealed_bytes = seal::seal(&recipient_pk, SENTINEL_HOLDOUT_SEAL_DOMAIN, &aad, &share.y)
            .map_err(|e| format!("seal share {}: {e}", share.x))?;

        sealed_shares.push(SealedShare {
            share_index: share.x,
            stake_address: member.stake_address.clone(),
            member_did: short_did.0,
            sealed_share_hex: hex::encode(&sealed_bytes),
        });
    }

    Ok(KeyPolicy {
        version: KEY_POLICY_VERSION,
        model_kind: model_kind.to_string(),
        threshold,
        shares: sealed_shares,
    })
}

fn unseal_holdout_share(
    policy: &KeyPolicy,
    member_did: &str,
    sealing_key: &DecapsulationKey,
) -> Result<PlaintextShare, String> {
    if policy.version != KEY_POLICY_VERSION {
        return Err(format!(
            "unsupported holdout key policy version {} (expected {KEY_POLICY_VERSION})",
            policy.version
        ));
    }
    let sealed = policy
        .shares
        .iter()
        .find(|s| s.member_did == member_did)
        .ok_or_else(|| "no share addressed to our DID in this holdout".to_string())?;

    let sealed_bytes =
        hex::decode(&sealed.sealed_share_hex).map_err(|e| format!("invalid hex: {e}"))?;
    let aad = share_aad(
        &policy.model_kind,
        policy.threshold,
        sealed.share_index,
        &sealed.member_did,
        &sealed.stake_address,
    );
    let plaintext_y = Zeroizing::new(
        seal::open(
            sealing_key,
            SENTINEL_HOLDOUT_SEAL_DOMAIN,
            &aad,
            &sealed_bytes,
        )
        .map_err(|e| format!("unseal failed: {e}"))?,
    );

    Ok(PlaintextShare {
        share_index: sealed.share_index,
        y_hex: hex::encode(&*plaintext_y),
    })
}

// ============================================================================
// Commands
// ============================================================================

/// Upload a new holdout evaluation set.
///
/// Encrypts the plaintext blob with a fresh AES-256 key, Shamir-splits
/// the key to the N committee members, seals each share to its
/// member's published `#key-xwing` (`did:peer:4`), pins the encrypted blob,
/// and records the versioned policy envelope in `sentinel_holdout_refs`.
///
/// Only the uploader ever holds the AES key — it's dropped at the end
/// of this function. The plaintext parameter stays in memory only for
/// the duration of the call.
#[tauri::command]
pub async fn sentinel_holdout_upload(
    state: State<'_, AppState>,
    req: UploadHoldoutRequest,
) -> Result<UploadHoldoutResponse, String> {
    // Validate model_kind (rejects 'face' and anything unknown).
    let _kind = <ModelKind as std::str::FromStr>::from_str(&req.model_kind)?;

    // Validate the blob body matches the envelope contract before we
    // commit to encryption + pinning.
    let json = std::str::from_utf8(&req.plaintext)
        .map_err(|_| "holdout bytes are not valid UTF-8 JSON".to_string())?;
    let blob = validate_prior_blob(json)?;
    if blob.model_kind != req.model_kind {
        return Err(format!(
            "blob model_kind={} does not match request model_kind={}",
            blob.model_kind, req.model_kind
        ));
    }

    // Shamir constraints.
    let threshold = req.threshold as usize;
    let n = req.members.len();
    if threshold == 0 || threshold > n || n > 255 {
        return Err(format!(
            "invalid (threshold, n) = ({threshold}, {n}); need 1 <= threshold <= n <= 255"
        ));
    }

    // 1. Generate AES key, encrypt the plaintext. Wrap in Zeroizing
    //    so the stack copy is wiped on drop rather than lingering.
    let aes_key: Zeroizing<[u8; 32]> = Zeroizing::new(generate_group_key());
    let ciphertext =
        encrypt_message(&aes_key, &req.plaintext).map_err(|e| format!("AES encrypt: {e}"))?;

    // 2. Shamir-split the AES key.
    let shares = shamir::split(&*aes_key, threshold, n).map_err(|e| format!("shamir: {e}"))?;

    // 3. Seal each share with X-Wing to its member's published `#key-xwing`.
    let policy = seal_holdout_policy(&req.model_kind, req.threshold, &req.members, &shares)?;
    let policy_json = serde_json::to_string(&policy).map_err(|e| e.to_string())?;

    // 4. Pin the encrypted blob (size = ciphertext.len()).
    let add_result = content::add_bytes(&state.content_node, &ciphertext)
        .await
        .map_err(|e| format!("content_add: {e}"))?;

    // 5. Record the metadata + policy in SQLite.
    let holdout_id = entity_id(&[
        "sentinel-holdout",
        &add_result.hash,
        &req.model_kind,
        &chrono::Utc::now().to_rfc3339(),
    ]);

    let stored_holdout_id = holdout_id.clone();
    let encrypted_cid = add_result.hash.clone();
    let stored_model_kind = req.model_kind.clone();
    let stored_threshold = i64::from(req.threshold);
    let encrypted_size = add_result.size;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "sentinel.holdout.upload",
            move |db| {
                insert_holdout_ref(
                    db.conn(),
                    &stored_holdout_id,
                    &encrypted_cid,
                    &stored_model_kind,
                    stored_threshold,
                    &policy_json,
                    encrypted_size,
                )
            },
        )
        .await?;

    Ok(UploadHoldoutResponse {
        holdout_id,
        encrypted_cid: add_result.hash,
    })
}

fn insert_holdout_ref(
    conn: &rusqlite::Connection,
    holdout_id: &str,
    encrypted_cid: &str,
    model_kind: &str,
    threshold: i64,
    policy_json: &str,
    encrypted_size: u64,
) -> Result<(), String> {
    let transaction = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    transaction
        .execute(
            "INSERT INTO sentinel_holdout_refs
                 (id, encrypted_cid, model_kind, threshold, key_policy)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                holdout_id,
                encrypted_cid,
                model_kind,
                threshold,
                policy_json,
            ],
        )
        .map_err(|e| format!("holdout insert failed: {e}"))?;
    storage::upsert_pin(
        &transaction,
        encrypted_cid,
        PIN_TYPE_SENTINEL_HOLDOUT,
        encrypted_size,
        false,
    )?;
    transaction.commit().map_err(|e| e.to_string())
}

fn list_holdout_refs(conn: &rusqlite::Connection) -> Result<Vec<HoldoutRef>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, encrypted_cid, model_kind, threshold, created_at
             FROM sentinel_holdout_refs ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    rows.map(|row| {
        let (id, encrypted_cid, model_kind, threshold, created_at) =
            row.map_err(|e| e.to_string())?;
        Ok(HoldoutRef {
            id,
            encrypted_cid,
            model_kind,
            threshold: u8::try_from(threshold)
                .map_err(|_| format!("invalid holdout threshold {threshold}"))?,
            created_at,
        })
    })
    .collect()
}

/// List all holdout sets — returns metadata only, never the policy.
#[tauri::command]
pub async fn sentinel_holdout_list(state: State<'_, AppState>) -> Result<Vec<HoldoutRef>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sentinel.holdout.list",
            |db| list_holdout_refs(db.conn()),
        )
        .await
}

/// Fetch the sealed key policy for a given holdout.
///
/// The policy is public-by-design — it contains only member DIDs and
/// X-Wing sealed-share ciphertexts, which do not leak plaintext shares.
#[tauri::command]
pub async fn sentinel_holdout_get_policy(
    state: State<'_, AppState>,
    holdout_id: String,
) -> Result<KeyPolicy, String> {
    let policy_json = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sentinel.holdout.get-policy",
            move |db| {
                db.conn()
                    .query_row(
                        "SELECT key_policy FROM sentinel_holdout_refs WHERE id = ?1",
                        params![holdout_id],
                        |row| row.get::<_, String>(0),
                    )
                    .map_err(|e| format!("holdout not found: {e}"))
            },
        )
        .await?;

    parse_policy_json(&policy_json)
}

/// Unseal the caller's share of a given holdout using their unlocked
/// profile's `Wallet::sealing_xwing_key`. Returns the plaintext share so
/// the caller can hand it to the evaluator.
#[tauri::command]
pub async fn sentinel_holdout_unseal_share(
    state: State<'_, AppState>,
    req: UnsealShareRequest,
) -> Result<PlaintextShare, String> {
    let policy = sentinel_holdout_get_policy(state.clone(), req.holdout_id.clone()).await?;
    let w = wallet::from_keystore(&state.keystore)
        .await
        .map_err(|e| e.to_string())?;
    unseal_holdout_share(&policy, w.did.as_str(), &w.sealing_xwing_key)
}

/// Combine ≥ `threshold` plaintext shares, AES-decrypt the holdout,
/// and return the parsed blob so a caller can feed it into their
/// local classifier.
///
/// The returned blob contains the labeled evaluation samples in the
/// clear. It MUST stay on the evaluator's device — re-publishing it
/// would leak the holdout criteria to attackers.
#[tauri::command]
pub async fn sentinel_holdout_evaluate(
    state: State<'_, AppState>,
    req: EvaluateRequest,
) -> Result<PriorBlob, String> {
    // Fetch the policy for threshold + encrypted CID lookup.
    let holdout_id = req.holdout_id.clone();
    let (encrypted_cid, threshold): (String, i64) = state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "sentinel.holdout.evaluate.load",
            move |db| {
                db.conn()
                    .query_row(
                        "SELECT encrypted_cid, threshold FROM sentinel_holdout_refs WHERE id = ?1",
                        params![holdout_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(|e| format!("holdout not found: {e}"))
            },
        )
        .await?;

    if (req.shares.len() as i64) < threshold {
        return Err(format!(
            "insufficient shares: got {}, need >= {}",
            req.shares.len(),
            threshold
        ));
    }

    let shamir_shares: Vec<Share> = req
        .shares
        .into_iter()
        .map(|s| {
            let y = hex::decode(&s.y_hex).map_err(|e| format!("invalid hex: {e}"))?;
            Ok::<_, String>(Share {
                x: s.share_index,
                y,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let aes_key_vec: Zeroizing<Vec<u8>> =
        Zeroizing::new(shamir::combine(&shamir_shares).map_err(|e| format!("shamir: {e}"))?);
    if aes_key_vec.len() != 32 {
        return Err(format!(
            "reconstructed key has wrong length: {}",
            aes_key_vec.len()
        ));
    }
    let aes_key: Zeroizing<[u8; 32]> = {
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&aes_key_vec);
        Zeroizing::new(arr)
    };

    // Fetch the encrypted blob from the content store.
    let ciphertext = content::get_bytes(&state.content_node, &encrypted_cid)
        .await
        .map_err(|e| format!("content_get: {e}"))?;
    let plaintext = decrypt_message(&aes_key, &ciphertext)
        .map_err(|e| format!("AES decrypt failed (wrong shares?): {e}"))?;

    let json = std::str::from_utf8(&plaintext)
        .map_err(|_| "decrypted holdout is not valid UTF-8 JSON".to_string())?;
    validate_prior_blob(json)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::wallet::generate_wallet;
    use crate::db::Database;

    #[test]
    fn xwing_holdout_share_roundtrip_and_shamir_recovery() {
        let m1 = generate_wallet().expect("member 1");
        let m2 = generate_wallet().expect("member 2");
        let m3 = generate_wallet().expect("member 3");

        let secret = generate_group_key();
        let shares = shamir::split(&secret, 2, 3).expect("shamir split");
        let members = vec![
            MemberSealRequest {
                stake_address: m1.stake_address.clone(),
                did_document: m1.did_long.0.clone(),
            },
            MemberSealRequest {
                stake_address: m2.stake_address.clone(),
                did_document: m2.did_long.0.clone(),
            },
            MemberSealRequest {
                stake_address: m3.stake_address.clone(),
                did_document: m3.did_long.0.clone(),
            },
        ];

        let policy = seal_holdout_policy("mouse", 2, &members, &shares).expect("seal policy");
        assert_eq!(policy.version, KEY_POLICY_VERSION);
        assert_eq!(policy.shares.len(), 3);

        // Two of three members unseal their shares and combine via Shamir.
        let p1 = unseal_holdout_share(&policy, m1.did.as_str(), &m1.sealing_xwing_key)
            .expect("m1 unseal");
        let p3 = unseal_holdout_share(&policy, m3.did.as_str(), &m3.sealing_xwing_key)
            .expect("m3 unseal");
        let recovered = shamir::combine(&[
            Share {
                x: p1.share_index,
                y: hex::decode(&p1.y_hex).unwrap(),
            },
            Share {
                x: p3.share_index,
                y: hex::decode(&p3.y_hex).unwrap(),
            },
        ])
        .expect("combine");
        assert_eq!(recovered.as_slice(), secret.as_slice());

        // Sealing the same shares again produces distinct X-Wing ciphertexts.
        let policy2 = seal_holdout_policy("mouse", 2, &members, &shares).expect("seal policy 2");
        assert_ne!(
            policy.shares[0].sealed_share_hex,
            policy2.shares[0].sealed_share_hex
        );
    }

    #[test]
    fn holdout_rejects_wrong_recipient_ed25519_key_tampering_and_legacy_policy() {
        let member = generate_wallet().expect("member");
        let outsider = generate_wallet().expect("outsider");
        let shares = vec![Share {
            x: 1,
            y: vec![0xABu8; 32],
        }];
        let members = vec![MemberSealRequest {
            stake_address: member.stake_address.clone(),
            did_document: member.did_long.0.clone(),
        }];
        let policy = seal_holdout_policy("keystroke", 1, &members, &shares).expect("seal");

        // Wrong recipient X-Wing key fails.
        assert!(
            unseal_holdout_share(&policy, member.did.as_str(), &outsider.sealing_xwing_key)
                .is_err()
        );
        // Outsider DID not present in policy fails.
        assert!(
            unseal_holdout_share(&policy, outsider.did.as_str(), &outsider.sealing_xwing_key)
                .is_err()
        );
        // Ed25519 identity key alone cannot open the share.
        let ed_as_sk = DecapsulationKey::from(member.signing_key.to_bytes());
        assert!(unseal_holdout_share(&policy, member.did.as_str(), &ed_as_sk).is_err());

        // Tampered X-Wing ciphertext fails.
        let mut tampered_ct = policy.clone();
        let mut raw = hex::decode(&tampered_ct.shares[0].sealed_share_hex).unwrap();
        raw[16] ^= 0x01;
        tampered_ct.shares[0].sealed_share_hex = hex::encode(raw);
        assert!(
            unseal_holdout_share(&tampered_ct, member.did.as_str(), &member.sealing_xwing_key)
                .is_err()
        );

        // Tampered AEAD tag fails.
        let mut tampered_tag = policy.clone();
        let mut raw = hex::decode(&tampered_tag.shares[0].sealed_share_hex).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x80;
        tampered_tag.shares[0].sealed_share_hex = hex::encode(raw);
        assert!(unseal_holdout_share(
            &tampered_tag,
            member.did.as_str(),
            &member.sealing_xwing_key
        )
        .is_err());

        // Tampered AAD context (model_kind changed) fails.
        let mut wrong_kind = policy.clone();
        wrong_kind.model_kind = "mouse".into();
        assert!(
            unseal_holdout_share(&wrong_kind, member.did.as_str(), &member.sealing_xwing_key)
                .is_err()
        );

        // Wrong policy version fails.
        let mut wrong_version = policy.clone();
        wrong_version.version = 1;
        assert!(unseal_holdout_share(
            &wrong_version,
            member.did.as_str(),
            &member.sealing_xwing_key
        )
        .is_err());

        // Legacy classical X25519 KeyPolicy JSON is rejected outright.
        let legacy_json = r#"{
            "threshold": 1,
            "shares": [{
                "share_index": 1,
                "stake_address": "stake_test1legacy",
                "x25519_pubkey_hex": "0000000000000000000000000000000000000000000000000000000000000000",
                "sender_x25519_pubkey_hex": "1111111111111111111111111111111111111111111111111111111111111111",
                "sealed_share_hex": "2222222222222222222222222222222222222222222222222222222222222222"
            }]
        }"#;
        assert!(parse_policy_json(legacy_json).is_err());
    }

    #[test]
    fn duplicate_member_did_is_rejected() {
        let member = generate_wallet().expect("member");
        let shares = shamir::split(&[5u8; 32], 2, 2).unwrap();
        let members = vec![
            MemberSealRequest {
                stake_address: member.stake_address.clone(),
                did_document: member.did_long.0.clone(),
            },
            MemberSealRequest {
                stake_address: member.stake_address.clone(),
                did_document: member.did_long.0.clone(),
            },
        ];
        assert!(seal_holdout_policy("mouse", 2, &members, &shares).is_err());
    }

    #[test]
    fn sensitive_request_debug_output_is_redacted() {
        let upload = UploadHoldoutRequest {
            model_kind: "mouse".into(),
            threshold: 1,
            members: Vec::new(),
            plaintext: b"unique-holdout-secret".to_vec(),
        };
        let upload_debug = format!("{upload:?}");
        assert!(upload_debug.contains("<redacted>"));
        assert!(!upload_debug.contains("unique-holdout-secret"));

        let share = PlaintextShare {
            share_index: 3,
            y_hex: "feedfacecafebeef".into(),
        };
        let share_debug = format!("{share:?}");
        assert!(share_debug.contains("share_index: 3"));
        assert!(!share_debug.contains("feedfacecafebeef"));
    }

    #[test]
    fn holdout_reference_and_permanent_pin_commit_atomically() {
        let db = Database::open_in_memory().expect("database");
        db.run_migrations().expect("migrations");
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_holdout_pin BEFORE INSERT ON pins \
                 BEGIN SELECT RAISE(FAIL, 'injected pin failure'); END;",
            )
            .expect("failure trigger");

        let error =
            insert_holdout_ref(db.conn(), "holdout-1", "encrypted-1", "mouse", 5, "{}", 512)
                .expect_err("injected failure");
        assert!(error.contains("injected pin failure"));
        let refs: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sentinel_holdout_refs", [], |row| {
                row.get(0)
            })
            .expect("reference count");
        assert_eq!(refs, 0);

        db.conn()
            .execute_batch("DROP TRIGGER fail_holdout_pin")
            .expect("drop trigger");
        insert_holdout_ref(db.conn(), "holdout-1", "encrypted-1", "mouse", 5, "{}", 512)
            .expect("retry");
        assert_eq!(list_holdout_refs(db.conn()).expect("references").len(), 1);
        let pins: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM pins WHERE cid = 'encrypted-1'",
                [],
                |row| row.get(0),
            )
            .expect("pin count");
        assert_eq!(pins, 1);
    }

    #[test]
    fn holdout_list_rejects_thresholds_outside_the_wire_type() {
        let db = Database::open_in_memory().expect("database");
        db.run_migrations().expect("migrations");
        db.conn()
            .execute(
                "INSERT INTO sentinel_holdout_refs \
                 (id, encrypted_cid, model_kind, threshold, key_policy) \
                 VALUES ('bad-threshold', 'encrypted-2', 'mouse', 300, '{}')",
                [],
            )
            .expect("fixture");
        assert!(list_holdout_refs(db.conn())
            .expect_err("invalid threshold")
            .contains("invalid holdout threshold"));
    }
}
