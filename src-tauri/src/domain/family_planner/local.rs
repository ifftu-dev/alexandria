//! One encrypted exchange per locally managed child and planner owner. The
//! parent profile keeps the calendar; the exchange contains only this role.
use super::{learner_plan, receive_learner_choice, LearnerPlan, LearnerRequest};
use crate::crypto::did::{parse_short_did, resolve_ed25519_with_doc, Did, IdentityPublicKeys};
use crate::db::Database;
use crate::profile::{ProfileId, ProfileManager};
use alexandria_verify::vc::sign::HybridSigningKey;
use anyhow::{ensure, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

fn owner_fingerprint(adult: &Did) -> Result<&str> {
    parse_short_did(adult.as_str())?;
    adult
        .as_str()
        .strip_prefix("did:peer:4")
        .ok_or_else(|| anyhow::anyhow!("Invalid planner owner"))
}

pub(super) fn open(
    root: &Path,
    signer: &SigningKey,
    peer_key: &VerifyingKey,
    adult: &Did,
    adult_long_did: Option<&str>,
    create: bool,
) -> Result<Database> {
    let fingerprint = owner_fingerprint(adult)?;
    let dir = root.join("family-plans");
    let path = dir.join(fingerprint).with_extension("db");
    let did_path = dir.join(fingerprint).with_extension("did");
    if create {
        std::fs::create_dir_all(&dir)?;
        if let Some(long_did) = adult_long_did {
            IdentityPublicKeys::from_long_did_matching_short(adult, long_did)?;
            std::fs::write(&did_path, long_did)?;
        }
    } else {
        ensure!(path.is_file(), "Local plan unavailable");
    }
    let secret = x25519_dalek::StaticSecret::from(signer.to_scalar_bytes());
    let shared = secret.diffie_hellman(&x25519_dalek::PublicKey::from(
        peer_key.to_montgomery().to_bytes(),
    ));
    ensure!(shared.was_contributory(), "Invalid planner identity");
    let mut key = zeroize::Zeroizing::new([0u8; 32]);
    hkdf::Hkdf::<sha2::Sha256>::new(None, shared.as_bytes())
        .expand(b"Alexandria local family planner v1", key.as_mut())
        .map_err(|_| anyhow::anyhow!("Cannot derive planner key"))?;
    let db = Database::open_encrypted(&path, &key)?;
    if create {
        db.conn().execute_batch("CREATE TABLE IF NOT EXISTS plan (id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL, access TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS choices (id TEXT PRIMARY KEY, data TEXT NOT NULL, signature BLOB NOT NULL, declined INTEGER NOT NULL DEFAULT 0);")?;
    }
    Ok(db)
}

fn read_owner_ed25519(root: &Path, adult: &Did) -> Result<VerifyingKey> {
    let fingerprint = owner_fingerprint(adult)?;
    let did_path = root
        .join("family-plans")
        .join(fingerprint)
        .with_extension("did");
    let long_did = std::fs::read_to_string(&did_path)
        .map_err(|_| anyhow::anyhow!("Local planner owner document unavailable"))?;
    let identity = IdentityPublicKeys::from_long_did_matching_short(adult, long_did.trim())?;
    Ok(identity.ed25519)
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
        let child_key = resolve_ed25519_with_doc(conn, &learner, None)?;
        let db = open(
            &path.root,
            signer.ed25519(),
            &child_key,
            &adult,
            Some(adult_long),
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
                    child_key.verify_strict(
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

pub fn owners(root: &Path, signer: &HybridSigningKey) -> Result<Vec<(String, String)>> {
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
        let owner_key = read_owner_ed25519(root, &did)?;
        let db = open(root, signer.ed25519(), &owner_key, &did, None, false)?;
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
    adult: &Did,
    request: Option<&LearnerRequest>,
) -> Result<super::PlannerReply> {
    let owner_key = read_owner_ed25519(root, adult)?;
    let db = open(root, signer.ed25519(), &owner_key, adult, None, false)?;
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
