//! One encrypted exchange per locally managed child and planner owner. The
//! parent profile keeps the calendar; the exchange contains only this role.
//!
//! The SQLCipher database key is generated randomly from `OsRng` and sealed
//! independently to the adult's and child's published `#key-xwing` keys
//! (resolved from their hash-verified `did:peer:4` documents) in a versioned
//! sidecar `.key` envelope. Legacy static-DH databases without a v2 X-Wing key
//! envelope are rejected.
use super::{learner_plan, receive_learner_choice, LearnerPlan, LearnerRequest};
use crate::crypto::did::{parse_short_did, resolve_identity, Did, IdentityPublicKeys};
use crate::crypto::seal;
use crate::db::Database;
use crate::profile::{ProfileId, ProfileManager};
use alexandria_verify::vc::sign::HybridSigningKey;
use anyhow::{ensure, Context, Result};
use base64::Engine as _;
use ed25519_dalek::{Signature, Signer};
use rand::rngs::OsRng;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use x_wing::{DecapsulationKey, Decapsulator as _, KeyExport as _};
use zeroize::Zeroizing;

/// Version 2 replaces legacy static-static Ed25519->X25519 DH with a random
/// SQLCipher key sealed per recipient via X-Wing (`AXW1`).
const LOCAL_PLAN_KEY_VERSION: u8 = 2;
const LOCAL_PLAN_SEAL_DOMAIN: &[u8] = b"alexandria:seal:family-planner-local:v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPlanKeyEnvelope {
    version: u8,
    adult_did: String,
    adult_long_did: String,
    child_did: String,
    /// Base64-encoded `AXW1` X-Wing envelope sealing the 32-byte DB key to the adult.
    adult_sealed_key: String,
    /// Base64-encoded `AXW1` X-Wing envelope sealing the 32-byte DB key to the child.
    child_sealed_key: String,
}

fn owner_fingerprint(adult: &Did) -> Result<&str> {
    parse_short_did(adult.as_str())?;
    adult
        .as_str()
        .strip_prefix("did:peer:4")
        .ok_or_else(|| anyhow::anyhow!("Invalid planner owner"))
}

fn plan_paths(root: &Path, adult: &Did) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let fingerprint = owner_fingerprint(adult)?;
    let dir = root.join("family-plans");
    let db_path = dir.join(fingerprint).with_extension("db");
    let key_path = dir.join(fingerprint).with_extension("key");
    Ok((dir, db_path, key_path))
}

fn key_aad(adult: &Did, child: &Did, role: &str) -> Vec<u8> {
    format!("{}\0{}\0{role}", adult.as_str(), child.as_str()).into_bytes()
}

fn read_envelope(key_path: &Path, adult: &Did, child: &Did) -> Result<LocalPlanKeyEnvelope> {
    let raw = std::fs::read(key_path)
        .map_err(|_| anyhow::anyhow!("Local planner key envelope unavailable or legacy format"))?;
    let env: LocalPlanKeyEnvelope =
        serde_json::from_slice(&raw).context("Invalid local planner key envelope")?;
    ensure!(
        env.version == LOCAL_PLAN_KEY_VERSION,
        "Unsupported local planner key envelope version {}",
        env.version
    );
    ensure!(
        env.adult_did == adult.as_str() && env.child_did == child.as_str(),
        "Local planner key envelope does not match participants"
    );
    IdentityPublicKeys::from_long_did_matching_short(adult, env.adult_long_did.trim())?;
    Ok(env)
}

fn unseal_db_key(
    sealing_key: &DecapsulationKey,
    adult: &Did,
    child: &Did,
    role: &str,
    sealed_b64: &str,
) -> Result<Zeroizing<[u8; 32]>> {
    let sealed = base64::engine::general_purpose::STANDARD
        .decode(sealed_b64)
        .context("Invalid base64 in local planner key envelope")?;
    let aad = key_aad(adult, child, role);
    let plain = Zeroizing::new(seal::open(
        sealing_key,
        LOCAL_PLAN_SEAL_DOMAIN,
        &aad,
        &sealed,
    )?);
    let key_bytes: [u8; 32] = plain
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid unwrapped local planner key length"))?;
    Ok(Zeroizing::new(key_bytes))
}

pub(super) fn open_for_adult(
    root: &Path,
    adult_sealing_key: &DecapsulationKey,
    adult: &Did,
    adult_long_did: &str,
    child: &Did,
    child_identity: &IdentityPublicKeys,
    create: bool,
) -> Result<Database> {
    let (dir, db_path, key_path) = plan_paths(root, adult)?;
    let adult_identity = IdentityPublicKeys::from_long_did_matching_short(adult, adult_long_did)?;
    ensure!(
        adult_sealing_key.encapsulation_key().to_bytes().as_slice()
            == adult_identity.xwing.as_slice(),
        "Adult sealing key does not match did:peer:4 identity"
    );

    let key = if key_path.is_file() {
        let env = read_envelope(&key_path, adult, child)?;
        unseal_db_key(
            adult_sealing_key,
            adult,
            child,
            "adult",
            &env.adult_sealed_key,
        )?
    } else {
        ensure!(
            !db_path.is_file(),
            "Legacy local family planner database without X-Wing key envelope is unsupported"
        );
        ensure!(create, "Local plan unavailable");
        std::fs::create_dir_all(&dir)?;

        let mut db_key = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(db_key.as_mut());

        let adult_pk = seal::encapsulation_key_from_identity(&adult_identity)?;
        let child_pk = seal::encapsulation_key_from_identity(child_identity)?;
        let adult_sealed = seal::seal(
            &adult_pk,
            LOCAL_PLAN_SEAL_DOMAIN,
            &key_aad(adult, child, "adult"),
            &*db_key,
        )?;
        let child_sealed = seal::seal(
            &child_pk,
            LOCAL_PLAN_SEAL_DOMAIN,
            &key_aad(adult, child, "child"),
            &*db_key,
        )?;

        let env = LocalPlanKeyEnvelope {
            version: LOCAL_PLAN_KEY_VERSION,
            adult_did: adult.as_str().to_string(),
            adult_long_did: adult_long_did.to_string(),
            child_did: child.as_str().to_string(),
            adult_sealed_key: base64::engine::general_purpose::STANDARD.encode(&adult_sealed),
            child_sealed_key: base64::engine::general_purpose::STANDARD.encode(&child_sealed),
        };
        let tmp_path = key_path.with_extension("key.tmp");
        std::fs::write(&tmp_path, serde_json::to_vec(&env)?)?;
        std::fs::rename(&tmp_path, &key_path)?;
        db_key
    };

    let db = Database::open_encrypted(&db_path, &key)?;
    if create {
        db.conn().execute_batch("CREATE TABLE IF NOT EXISTS plan (id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL, access TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS choices (id TEXT PRIMARY KEY, data TEXT NOT NULL, signature BLOB NOT NULL, declined INTEGER NOT NULL DEFAULT 0);")?;
    }
    Ok(db)
}

fn open_for_child(
    root: &Path,
    child_sealing_key: &DecapsulationKey,
    child: &Did,
    adult: &Did,
) -> Result<Database> {
    let (_dir, db_path, key_path) = plan_paths(root, adult)?;
    ensure!(db_path.is_file(), "Local plan unavailable");
    let env = read_envelope(&key_path, adult, child)?;
    let key = unseal_db_key(
        child_sealing_key,
        adult,
        child,
        "child",
        &env.child_sealed_key,
    )?;
    Ok(Database::open_encrypted(&db_path, &key)?)
}

fn confirmation(adult: &Did, learner: &Did, access: &str, data: &str) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&(
        "family-planner-choice-v1",
        adult,
        learner,
        access,
        data,
    ))?)
}

pub fn sync_parent(
    conn: &Connection,
    manager: &ProfileManager,
    signer: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
) -> Result<()> {
    super::require_guardian(conn)?;
    let adult = signer.short_did().clone();
    let adult_long = signer.long_did().as_str();
    let mut stmt = conn.prepare(
        "SELECT child_key,local_profile_id FROM guardian_child_identities
         WHERE local_profile_id IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (child, profile) = row?;
        let id = ProfileId::parse(&profile)?;
        if manager.get(&id).is_none() {
            continue;
        }
        let link = conn.query_row(
            "SELECT id,access_revision,status FROM guardian_links WHERE side='guardian' AND peer_did=?
             ORDER BY created_at DESC,rowid DESC LIMIT 1", [&child],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        ).optional()?;
        let (access, available) = match link {
            Some((link_id, revision, status)) => {
                (format!("{link_id}:{revision}"), status == "active")
            }
            None => ("local".to_string(), true),
        };
        let path = manager.paths_for(&id);
        let learner = Did(child);
        let child_identity = resolve_identity(conn, &learner)?
            .ok_or_else(|| anyhow::anyhow!("No verified did:peer:4 document cached for child"))?;
        let db = open_for_adult(
            &path.root,
            sealing_key,
            &adult,
            adult_long,
            &learner,
            &child_identity,
            true,
        )?;
        let tx = db.conn().unchecked_transaction()?;
        if !available {
            tx.execute("DELETE FROM plan", [])?;
            tx.execute(
                "UPDATE choices SET declined=1,data='',signature=x'' WHERE declined=0",
                [],
            )?;
            tx.commit()?;
            continue;
        }
        {
            let mut pending = tx
                .prepare("SELECT id,data,signature FROM choices WHERE declined=0 ORDER BY rowid")?;
            let entries = pending
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, data, signature) in entries {
                let result = (|| -> Result<()> {
                    child_identity.ed25519.verify_strict(
                        &confirmation(&adult, &learner, &access, &data)?,
                        &Signature::from_slice(&signature)?,
                    )?;
                    let request: LearnerRequest = serde_json::from_str(&data)?;
                    ensure!(request.id.to_string() == id, "Mismatched confirmation");
                    receive_learner_choice(conn, learner.as_str(), &request)
                })();
                match result {
                    Ok(()) => {
                        tx.execute("DELETE FROM choices WHERE id=?", [id])?;
                    }
                    Err(e) if e.downcast_ref::<rusqlite::Error>().is_some() => return Err(e),
                    Err(_) => {
                        tx.execute(
                            "UPDATE choices SET declined=1,data='',signature=x'' WHERE id=?",
                            [id],
                        )?;
                    }
                }
            }
        }
        let plan = learner_plan(conn, learner.as_str())?;
        tx.execute(
            "INSERT INTO plan VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data,access=excluded.access",
            params![serde_json::to_string(&plan)?, access],
        )?;
        tx.commit()?;
    }
    Ok(())
}

pub fn owners(
    root: &Path,
    signer: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
) -> Result<Vec<(String, String)>> {
    let dir = root.join("family-plans");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut owners = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("db") {
            continue;
        }
        let Some(key) = path.file_stem().and_then(|e| e.to_str()) else {
            continue;
        };
        let did = Did(format!("did:peer:4{key}"));
        let db = open_for_child(root, sealing_key, signer.short_did(), &did)?;
        let name: Option<String> = db
            .conn()
            .query_row(
                "SELECT json_extract(data,'$.guardian_name') FROM plan WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(name) = name {
            owners.push((did.0, name));
        }
    }
    owners.sort();
    Ok(owners)
}

pub fn learner_exchange(
    root: &Path,
    signer: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
    adult: &Did,
    request: Option<&LearnerRequest>,
) -> Result<super::PlannerReply> {
    let db = open_for_child(root, sealing_key, signer.short_did(), adult)?;
    let tx = db.conn().unchecked_transaction()?;
    let (data, access): (String, String) =
        tx.query_row("SELECT data,access FROM plan WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let plan: LearnerPlan = serde_json::from_str(&data)?;
    if let Some(req) = request {
        let data = serde_json::to_string(req)?;
        let signature =
            signer
                .ed25519()
                .sign(&confirmation(adult, signer.short_did(), &access, &data)?);
        tx.execute(
            "INSERT OR IGNORE INTO choices(id,data,signature) VALUES(?,?,?)",
            params![req.id.to_string(), data, signature.to_bytes().as_slice()],
        )?;
    }
    let (waiting, declined) = tx.query_row(
        "SELECT COUNT(CASE WHEN declined=0 THEN 1 END),COUNT(CASE WHEN declined=1 THEN 1 END)
         FROM choices",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.commit()?;
    Ok(super::PlannerReply {
        plan,
        waiting,
        declined,
    })
}
