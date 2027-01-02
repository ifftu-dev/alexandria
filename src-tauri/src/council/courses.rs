//! Passing published courses between this device's profiles.
//!
//! Each profile keeps its own content store and only one is unlocked at a
//! time, so without this a course one test person publishes would never reach
//! another on the same device. What is left here is what a peer would send:
//! the signed announcement, and content named by its hash.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};

use super::{network, Result};
use crate::content_store::content;
use crate::content_store::course::{decode_course_document, verify_course_document};
use crate::content_store::node::ContentNode;
use crate::domain::catalog::CatalogAnnouncement;
use crate::p2p::signing::verify_gossip_signature;
use crate::p2p::types::{topic_catalog, SignedGossipMessage};

/// Larger files stay with the profile that has them.
const MAX_BLOB_BYTES: usize = 1024 * 1024;
const MAX_COURSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// One published course: its announcement and its content, by hash.
#[derive(Serialize, Deserialize)]
struct Shared {
    announcement: SignedGossipMessage,
    blobs: BTreeMap<String, String>,
}

fn folder(app_data_dir: &Path) -> Result<PathBuf> {
    Ok(app_data_dir.join("council-courses").join(network()?))
}

/// Whether this device has a test council, and so people to pass courses to.
fn has_councils(app_data_dir: &Path) -> bool {
    network().is_ok_and(|network| {
        std::fs::read_dir(app_data_dir.join("council-mailbox").join(network))
            .is_ok_and(|mut entries| entries.next().is_some())
    })
}

/// Leave a course this profile just published for the device's other ones.
pub async fn leave(
    app_data_dir: &Path,
    node: &ContentNode,
    course_id: &str,
    announcement: &SignedGossipMessage,
    hashes: Vec<String>,
) -> Result<()> {
    if !has_councils(app_data_dir) {
        return Ok(());
    }
    let mut blobs = BTreeMap::new();
    let mut total = 0;
    for hash in hashes {
        let Ok(bytes) = content::get_bytes_bounded(node, &hash, MAX_BLOB_BYTES).await else {
            continue;
        };
        total += bytes.len();
        if total > MAX_COURSE_BYTES {
            break;
        }
        blobs.insert(hash, STANDARD.encode(bytes));
    }
    let shared = Shared {
        announcement: announcement.clone(),
        blobs,
    };
    let folder = folder(app_data_dir)?;
    std::fs::create_dir_all(&folder)?;
    // Named by hash: a course id is only what its author says it is.
    let name = blake3::hash(course_id.as_bytes()).to_hex();
    let partial = folder.join(format!("{}.partial", uuid::Uuid::new_v4()));
    std::fs::write(&partial, serde_json::to_vec(&shared)?)?;
    std::fs::rename(partial, folder.join(format!("{name}.json")))?;
    Ok(())
}

/// Whether the announcement is signed by the author of the document it names,
/// and that document came with it.
fn announces(message: &SignedGossipMessage, blobs: &BTreeMap<String, Vec<u8>>) -> bool {
    let document = serde_json::from_slice::<CatalogAnnouncement>(&message.payload)
        .ok()
        .and_then(|announced| {
            let document = decode_course_document(blobs.get(&announced.content_cid)?).ok()?;
            (document.course_id == announced.course_id).then_some(document)
        });
    document.is_some_and(|document| {
        message.topic == topic_catalog()
            && message.stake_address == document.author_address
            && hex::encode(&message.public_key) == document.public_key
            && verify_course_document(&document).is_ok()
            && verify_gossip_signature(message).is_ok()
    })
}

/// Announcements other profiles left, with their content added to this
/// profile's store. Everything is checked as if a peer had sent it.
pub async fn collect(
    app_data_dir: &Path,
    node: &ContentNode,
    known: &BTreeSet<String>,
) -> Result<Vec<SignedGossipMessage>> {
    let entries = match std::fs::read_dir(folder(app_data_dir)?) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let small = entry
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
        if !small || entry.path().extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(shared) = std::fs::read(entry.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Shared>(&bytes).ok())
        else {
            continue;
        };
        if known.contains(&hex::encode(&shared.announcement.signature)) {
            continue;
        }
        let blobs: BTreeMap<String, Vec<u8>> = shared
            .blobs
            .into_iter()
            .filter_map(|(hash, data)| Some((hash, STANDARD.decode(data).ok()?)))
            .filter(|(hash, bytes)| blake3::hash(bytes).to_hex().as_str() == hash)
            .collect();
        if !announces(&shared.announcement, &blobs) {
            log::warn!("ignoring a shared course that does not add up");
            continue;
        }
        for bytes in blobs.values() {
            if let Err(e) = content::add_bytes_unencrypted(node, bytes).await {
                log::warn!("shared course content not stored: {e}");
            }
        }
        found.push(shared.announcement);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_store::course::sign_course_document;
    use crate::domain::course_document::*;
    use crate::domain::people::{NameSnapshot, TeachingRole, TeachingRosterMember};
    use crate::p2p::signing::sign_gossip_message;

    const LESSON: &[u8] = b"<p>Slide it left until it fits.</p>";

    async fn node(dir: &Path) -> ContentNode {
        let node = ContentNode::new(dir);
        node.start(None).await.unwrap();
        node
    }

    fn signed_course(key: &ed25519_dalek::SigningKey) -> Vec<u8> {
        let author = crate::crypto::did::test_hybrid(key);
        let owner = TeachingRosterMember::new(
            author.short_did().as_str(),
            TeachingRole::Owner,
            NameSnapshot::default(),
        );
        let payload = CourseDocumentPayload {
            version: COURSE_DOCUMENT_VERSION,
            course_id: "sorting".into(),
            author_address: "stake_author".into(),
            author_did: Some(author.short_did().clone()),
            author_did_document: Some(author.long_did().as_str().into()),
            title: "Sorting".into(),
            description: None,
            thumbnail_hash: None,
            tags: vec![],
            skill_ids: vec![],
            chapters: vec![],
            created_at: 1,
            updated_at: 1,
            kind: "course".into(),
            completion_policy: None,
            tutor_policy: Default::default(),
            licence: None,
            fingerprint_hash: None,
            teaching_roster: vec![owner],
        };
        serde_json::to_vec(&sign_course_document(&payload, key).unwrap()).unwrap()
    }

    fn announce(cid: &str, key: &ed25519_dalek::SigningKey) -> SignedGossipMessage {
        let announced = CatalogAnnouncement {
            course_id: "sorting".into(),
            title: "Sorting".into(),
            description: None,
            content_cid: cid.into(),
            author_address: "stake_author".into(),
            thumbnail_cid: None,
            tags: vec![],
            skill_ids: vec![],
            version: 1,
            published_at: 1,
            kind: "course".into(),
        };
        let payload = serde_json::to_vec(&announced).unwrap();
        sign_gossip_message(topic_catalog(), payload, key, "stake_author")
    }

    #[tokio::test]
    async fn a_published_course_reaches_the_other_profiles_and_a_forged_one_does_not() {
        let (device, author, reader) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        let (author, reader) = (node(author.path()).await, node(reader.path()).await);
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let document = content::add_bytes_unencrypted(&author, &signed_course(&key))
            .await
            .unwrap()
            .hash;
        let lesson = content::add_bytes_unencrypted(&author, LESSON)
            .await
            .unwrap()
            .hash;
        let hashes = vec![document.clone(), lesson.clone()];
        let message = announce(&document, &key);
        let none = BTreeSet::new();

        // Without test councils there is nobody on this device to pass it to.
        leave(device.path(), &author, "sorting", &message, hashes.clone())
            .await
            .unwrap();
        assert!(collect(device.path(), &reader, &none)
            .await
            .unwrap()
            .is_empty());

        let mailbox = device
            .path()
            .join("council-mailbox")
            .join(network().unwrap());
        std::fs::create_dir_all(mailbox.join("a-council")).unwrap();
        leave(device.path(), &author, "sorting", &message, hashes.clone())
            .await
            .unwrap();
        let found = collect(device.path(), &reader, &none).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(content::get_bytes(&reader, &lesson).await.unwrap(), LESSON);
        let known = BTreeSet::from([hex::encode(&found[0].signature)]);
        assert!(collect(device.path(), &reader, &known)
            .await
            .unwrap()
            .is_empty());

        // Someone else's key cannot announce the author's course.
        let other = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
        leave(
            device.path(),
            &author,
            "sorting",
            &announce(&document, &other),
            hashes,
        )
        .await
        .unwrap();
        assert!(collect(device.path(), &reader, &none)
            .await
            .unwrap()
            .is_empty());
    }
}
