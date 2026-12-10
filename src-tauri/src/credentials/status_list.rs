//! Status lists: per issuer per host, one Bitstring Status List for
//! revocation and one for suspension.
//!
//! Issuing a credential takes the next slot, the same index in both of its
//! issuer's lists ([`ensure`], [`allocate`]); revoking it sets that slot's
//! bit in the revocation list, suspending it sets the bit in the suspension
//! list and reinstating clears it. Each change is signed once as the list's
//! `BitstringStatusListCredential` ([`sign_changed`]), kept, and gossiped;
//! that one signed document is also what a host is sent. A list named at a
//! host is a URL the host serves, so a verifier can fetch it, and every
//! version the host has not acknowledged is [`pending`] until [`push`]
//! delivers it and [`mark_published`] records that.

use rusqlite::{params, Connection, OptionalExtension};

use super::{CredentialError, Issuer};
use crate::clock::now_rfc3339;
use crate::crypto::did::Did;
use crate::db::executor::{DatabaseExecutor, DatabaseWorkload};
use crate::domain::vc::{
    CredentialStatus, CredentialStatuses, VerifiableCredential, STATUS_PURPOSE_REVOCATION,
    STATUS_PURPOSE_SUSPENSION,
};
use crate::profile::scope::ProfileLease;

/// Slots per list: a 16 KiB bitmap.
pub const BITS: usize = alexandria_verify::vc::status::MIN_BITS;
/// The `credentialStatus` type of an entry in a list.
pub const ENTRY_TYPE: &str = "BitstringStatusListEntry";

/// The origin this identity's status lists are served from, if any.
///
/// The `credentials.status_host` setting wins; the Alexandria Cloud the app
/// talks to ([`crate::cloud::origin`], already checked) stands in when it is
/// empty. A configured host must be an allowed origin
/// ([`crate::cloud::is_allowed_origin`]) — a list named at a plain `http`
/// host could be swapped on the wire, and a verifier would believe it.
pub fn host(conn: &Connection) -> Option<String> {
    use crate::settings::{registry::keys, SettingsStore};
    let configured = SettingsStore::get(conn, keys::CREDENTIAL_STATUS_HOST);
    if configured.trim().is_empty() {
        return crate::cloud::origin(conn);
    }
    Some(configured.trim().trim_end_matches('/').to_string()).filter(|origin| {
        crate::cloud::is_allowed_origin(origin)
            && alexandria_verify::vc::status::parse_list_url(
                &alexandria_verify::vc::status::list_url(
                    origin,
                    &Did("did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G".into()),
                    1,
                ),
            )
            .is_some()
    })
}

/// The list number of an issuer's revocation list at a host.
pub const REVOCATION_LIST_NUMBER: u32 = 1;
/// The list number of the issuer's suspension list at the same host.
pub const SUSPENSION_LIST_NUMBER: u32 = 2;

/// The pair of lists a credential issued now takes a slot in: one per
/// status purpose, the same index in each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusLists {
    pub revocation: String,
    pub suspension: String,
}

impl StatusLists {
    /// The credential's `credentialStatus`: a revocation entry and a
    /// suspension entry, each a `BitstringStatusListEntry` at `index`.
    pub fn entries(&self, index: i64) -> CredentialStatuses {
        let entry = |purpose: &str, list_id: &str| CredentialStatus {
            id: format!("{list_id}#{index}"),
            type_: ENTRY_TYPE.into(),
            status_purpose: purpose.into(),
            status_list_index: index.to_string(),
            status_list_credential: list_id.to_string(),
        };
        vec![
            entry(STATUS_PURPOSE_REVOCATION, &self.revocation),
            entry(STATUS_PURPOSE_SUSPENSION, &self.suspension),
        ]
        .into()
    }
}

/// The lists a credential issued now by `issuer_did` belongs to.
///
/// One revocation list and one suspension list per issuer per host, list
/// numbers [`REVOCATION_LIST_NUMBER`] and [`SUSPENSION_LIST_NUMBER`]. With a
/// host configured each id is the URL the host serves it at (§14.11.2), so
/// any verifier can fetch it; without one it is a URN and the list travels
/// only in exported bundles. A host that changes later starts a fresh pair —
/// ids already written into credentials are never rewritten. A list already
/// held is adopted as issued here.
pub fn ensure(conn: &Connection, issuer_did: &Did) -> Result<StatusLists, CredentialError> {
    let origin = host(conn);
    let ensure_one = |number: u32, purpose: &str| -> Result<String, CredentialError> {
        let list_id = match &origin {
            Some(origin) => alexandria_verify::vc::status::list_url(origin, issuer_did, number),
            None => alexandria_verify::vc::status::list_urn(issuer_did, number),
        };
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM credential_status_lists WHERE list_id = ?1",
            params![list_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            let bits = vec![0u8; BITS / 8];
            conn.execute(
                "INSERT INTO credential_status_lists \
                 (list_id, issuer_did, version, status_purpose, bits, bit_length) \
                 VALUES (?1, ?2, 1, ?3, ?4, ?5)",
                params![list_id, issuer_did.as_str(), purpose, bits, BITS as i64],
            )?;
        } else {
            // A copy of this issuer's own list received from the network
            // (a restored profile) is the device's to issue from now on.
            conn.execute(
                "UPDATE credential_status_lists SET issued_here = 1 \
                 WHERE list_id = ?1 AND issuer_did = ?2",
                params![list_id, issuer_did.as_str()],
            )?;
        }
        Ok(list_id)
    };
    Ok(StatusLists {
        revocation: ensure_one(REVOCATION_LIST_NUMBER, STATUS_PURPOSE_REVOCATION)?,
        suspension: ensure_one(SUSPENSION_LIST_NUMBER, STATUS_PURPOSE_SUSPENSION)?,
    })
}

pub fn allocate(conn: &Connection, list_id: &str) -> Result<i64, CredentialError> {
    // Next free index = max allocated + 1. We read from `credentials`
    // rather than scanning the bitmap because gaps from revocations
    // shouldn't be reused (the revoked state is permanent evidence).
    let next: i64 = conn.query_row(
        "SELECT COALESCE(MAX(status_list_index), -1) + 1 FROM credentials \
             WHERE status_list_id = ?1",
        params![list_id],
        |r| r.get(0),
    )?;
    if next >= BITS as i64 {
        return Err(CredentialError::StatusListFull(list_id.to_string()));
    }
    Ok(next)
}

/// A URL-addressed list whose host has not yet seen its current version.
#[derive(Debug, Clone)]
pub struct PendingStatusList {
    pub list_id: String,
    pub status_purpose: String,
    pub version: i64,
    /// The signed document for `version`, as [`sign_changed`] kept it: the
    /// same copy the list was gossiped as.
    pub document: VerifiableCredential,
}

/// Lists this issuer issues here that are signed and ahead of what their
/// host acknowledged.
///
/// URN-named lists are never pending: nothing serves them. A list whose
/// change is not yet signed waits for [`sign_changed`].
pub fn pending(
    conn: &Connection,
    issuer_did: &Did,
) -> Result<Vec<PendingStatusList>, CredentialError> {
    let mut stmt = conn.prepare(
        "SELECT list_id, status_purpose, version, document FROM credential_status_lists \
         WHERE issuer_did = ?1 AND issued_here = 1 AND document IS NOT NULL \
           AND version > published_version ORDER BY list_id",
    )?;
    let rows = stmt.query_map(params![issuer_did.as_str()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut pending = Vec::new();
    for row in rows {
        let (list_id, status_purpose, version, document) = row?;
        if alexandria_verify::vc::status::parse_list_url(&list_id).is_some() {
            pending.push(PendingStatusList {
                list_id,
                status_purpose,
                version,
                document: serde_json::from_str(&document)?,
            });
        }
    }
    Ok(pending)
}

/// Sign the document of every list `issuer` issues here whose bits changed
/// since it was last signed, keep it, and return the new documents to gossip.
///
/// A list is unsigned when [`ensure`] creates it and again whenever a bit
/// changes, so this signs each change once, dated as [`signing_second`] says.
pub fn sign_changed(
    conn: &Connection,
    issuer: &Issuer,
    now: &str,
) -> Result<Vec<VerifiableCredential>, CredentialError> {
    let now = seconds(now)?;
    let unsigned: Vec<(String, String, Vec<u8>, Option<i64>)> = {
        let mut stmt = conn.prepare(
            "SELECT list_id, status_purpose, bits, valid_from FROM credential_status_lists \
             WHERE issuer_did = ?1 AND issued_here = 1 AND document IS NULL ORDER BY list_id",
        )?;
        let rows = stmt.query_map(params![issuer.did().as_str()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let mut signed = Vec::with_capacity(unsigned.len());
    for (list_id, status_purpose, bits, last) in unsigned {
        let at = signing_second(now, last);
        let document = sign_document(issuer, &list_id, &status_purpose, &bits, at)?;
        conn.execute(
            "UPDATE credential_status_lists SET document = ?2, valid_from = ?3 \
             WHERE list_id = ?1 AND document IS NULL",
            params![list_id, serde_json::to_string(&document)?, at],
        )?;
        signed.push(document);
    }
    Ok(signed)
}

/// The signed document of a list `issuer` issues here, for an export as of
/// `now`; `None` when `list_id` is not such a list.
///
/// A list already signed at or after `now` goes as that copy: its bits are
/// current. Otherwise the list is signed again, dated as [`signing_second`]
/// says, so the copy carries the export date. A signed list's new signing is
/// kept as its stored copy, so later signings are dated after it. A list with
/// an unsigned change is not kept: [`sign_changed`] still signs and gossips
/// that change, dated after the list's last kept signing.
pub(crate) fn export_document(
    conn: &Connection,
    issuer: &Issuer,
    list_id: &str,
    now: &str,
) -> Result<Option<VerifiableCredential>, CredentialError> {
    /// Purpose, bits, last signing and the stored signed copy.
    type Held = (String, Vec<u8>, Option<i64>, Option<String>);
    let row: Option<Held> = conn
        .query_row(
            "SELECT status_purpose, bits, valid_from, document FROM credential_status_lists \
             WHERE list_id = ?1 AND issued_here = 1 AND issuer_did = ?2",
            params![list_id, issuer.did().as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((status_purpose, bits, last, kept)) = row else {
        return Ok(None);
    };
    let now = seconds(now)?;
    if let (Some(kept), Some(last)) = (&kept, last) {
        if last >= now {
            return Ok(Some(serde_json::from_str(kept)?));
        }
    }
    let at = signing_second(now, last);
    let document = sign_document(issuer, list_id, &status_purpose, &bits, at)?;
    if kept.is_some() {
        conn.execute(
            "UPDATE credential_status_lists SET document = ?2, valid_from = ?3 \
             WHERE list_id = ?1 AND document IS NOT NULL",
            params![list_id, serde_json::to_string(&document)?, at],
        )?;
    }
    Ok(Some(document))
}

/// The second a list last signed at `last` is next signed at: `now`, or a
/// second after `last` when `now` is not later. A list's signed `validFrom`
/// is the only ordering between its copies, so it must strictly increase or
/// a holder would keep the earlier copy.
fn signing_second(now: i64, last: Option<i64>) -> i64 {
    last.map_or(now, |last| now.max(last + 1))
}

/// Seconds since the epoch of an RFC 3339 signing time.
fn seconds(now: &str) -> Result<i64, CredentialError> {
    chrono::DateTime::parse_from_rfc3339(now)
        .map(|t| t.timestamp())
        .map_err(|e| CredentialError::SigningTime(format!("{now:?}: {e}")))
}

/// Sign `list_id`'s `BitstringStatusListCredential` as `issuer`, dated `at`.
fn sign_document(
    issuer: &Issuer,
    list_id: &str,
    status_purpose: &str,
    bits: &[u8],
    at: i64,
) -> Result<VerifiableCredential, CredentialError> {
    let created = chrono::DateTime::from_timestamp(at, 0)
        .ok_or_else(|| CredentialError::SigningTime(format!("{at} is out of range")))?
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    alexandria_verify::vc::status::status_list_credential(
        list_id,
        issuer.did(),
        status_purpose,
        bits,
        &created,
        issuer.signing_keys(),
    )
    .map_err(|source| CredentialError::SignStatusList {
        list_id: list_id.to_string(),
        source,
    })
}

/// Record that a host acknowledged `version` of each list.
pub fn mark_published(
    conn: &Connection,
    published: &[(String, i64)],
) -> Result<(), CredentialError> {
    for (list_id, version) in published {
        conn.execute(
            "UPDATE credential_status_lists SET published_version = ?2 \
             WHERE list_id = ?1 AND published_version < ?2",
            params![list_id, version],
        )?;
    }
    Ok(())
}

/// What one publication pass did.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct StatusPublishReport {
    /// List ids the host now serves at their current version.
    pub published: Vec<String>,
    /// One line per list that could not be pushed; the list stays pending.
    pub errors: Vec<String>,
}

/// Push each pending list's signed document to its host.
///
/// Returns the `(list_id, version)` pairs the host accepted, so the caller
/// can mark them, and the failures, which stay pending for the next pass.
pub async fn push(
    pending: &[PendingStatusList],
    issuer: &Issuer,
) -> (Vec<(String, i64)>, Vec<String>) {
    let mut accepted = Vec::new();
    let mut errors = Vec::new();
    for list in pending {
        match push_one(list, issuer).await {
            Ok(()) => accepted.push((list.list_id.clone(), list.version)),
            Err(e) => errors.push(format!("{}: {e}", list.list_id)),
        }
    }
    (accepted, errors)
}

async fn push_one(list: &PendingStatusList, issuer: &Issuer) -> Result<(), CredentialError> {
    let issuer_did = issuer.did();
    let location = alexandria_verify::vc::status::parse_list_url(&list.list_id)
        .ok_or(CredentialError::ListNotHosted)?;
    if &location.issuer != issuer_did {
        return Err(CredentialError::ListOfAnotherIssuer);
    }
    let response = crate::cloud::client()
        .map_err(CredentialError::Cloud)?
        .put(&list.list_id)
        .json(&list.document)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(CredentialError::HostRefused {
            origin: location.origin,
            status,
            body: body.chars().take(200).collect(),
        });
    }
    Ok(())
}

/// What [`publish`] did: the host report, and the documents it signed,
/// which the caller gossips.
#[derive(Debug, Clone, Default)]
pub(crate) struct Publication {
    pub report: StatusPublishReport,
    pub signed: Vec<VerifiableCredential>,
}

/// The local half of a publication pass, run inside one database job: lift
/// the timed suspensions `issuer` set that have come due, so the lists
/// signed carry the cleared bits; sign every changed list ([`sign_changed`]);
/// and read what is [`pending`] for a host. A suspension that cannot be
/// lifted is logged and the rest still goes ahead.
pub(crate) fn prepare(
    conn: &Connection,
    issuer: &Issuer,
    now: &str,
) -> Result<(Vec<VerifiableCredential>, Vec<PendingStatusList>), CredentialError> {
    match super::lifecycle::lift_expired_suspensions(conn, issuer.did(), now) {
        Ok(lifted) => {
            for error in &lifted.errors {
                log::warn!("timed suspension not lifted: {error}");
            }
        }
        Err(e) => log::warn!("timed suspensions: {e}"),
    }
    let signed = sign_changed(conn, issuer, now)?;
    let pending = pending(conn, issuer.did())?;
    Ok((signed, pending))
}

/// Sign every changed list `issuer` issues here, push every pending one to
/// its host, and record what landed.
///
/// Called after anything that creates or changes a list, and on demand.
/// Timed suspensions whose time has come are lifted first, so the lists
/// signed carry the cleared bits. A failed push is reported and left
/// pending; the local change already happened and stands regardless.
pub(crate) async fn publish(
    executor: &DatabaseExecutor,
    lease: &ProfileLease,
    issuer: &Issuer,
) -> Result<Publication, CredentialError> {
    let signer = issuer.clone();
    let now = now_rfc3339();
    let (signed, pending) = executor
        .execute(
            DatabaseWorkload::Instructor,
            lease.clone(),
            "credentials.status_lists.pending",
            move |db| prepare(db.conn(), &signer, &now).map_err(|e| e.to_string()),
        )
        .await
        .map_err(CredentialError::Profile)?;
    if pending.is_empty() {
        return Ok(Publication {
            report: StatusPublishReport::default(),
            signed,
        });
    }
    let (accepted, errors) = push(&pending, issuer).await;
    let published = accepted.iter().map(|(id, _)| id.clone()).collect();
    if !accepted.is_empty() {
        executor
            .execute(
                DatabaseWorkload::Instructor,
                lease.clone(),
                "credentials.status_lists.mark",
                move |db| mark_published(db.conn(), &accepted).map_err(|e| e.to_string()),
            )
            .await
            .map_err(CredentialError::Profile)?;
    }
    Ok(Publication {
        report: StatusPublishReport { published, errors },
        signed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fixtures::{sample_request, setup, test_key, NOW};
    use crate::credentials::{self, lifecycle};
    use crate::crypto::did::test_did as derive_did_key;

    #[test]
    fn only_https_or_loopback_hosts_count() {
        use crate::settings::{registry::keys, SettingsStore};
        let (db, _, _, _) = setup();
        for bad in ["http://cloud.example", "ftp://x", "cloud.example", "   "] {
            SettingsStore::set(db.conn(), keys::CREDENTIAL_STATUS_HOST, bad.to_string()).unwrap();
            assert!(host(db.conn()).is_none(), "{bad} accepted");
        }
        SettingsStore::set(
            db.conn(),
            keys::CREDENTIAL_STATUS_HOST,
            "https://cloud.example/".to_string(),
        )
        .unwrap();
        assert_eq!(host(db.conn()).as_deref(), Some("https://cloud.example"));
    }

    #[test]
    fn the_cloud_stands_in_for_an_unset_host() {
        use crate::settings::{registry::keys, SettingsStore};
        let (db, _, _, _) = setup();
        SettingsStore::set(
            db.conn(),
            keys::CLOUD_ORIGIN,
            "http://localhost:8080".to_string(),
        )
        .unwrap();
        assert_eq!(host(db.conn()).as_deref(), Some("http://localhost:8080"));
    }

    /// A one-request HTTP host: records the PUT it receives and answers 200.
    async fn one_shot_host(
        expected_path: String,
    ) -> (String, tokio::sync::oneshot::Receiver<serde_json::Value>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_string();
                if let Some(split) = text.find("\r\n\r\n") {
                    let head = &text[..split];
                    let length: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if raw.len() >= split + 4 + length {
                        let first = head.lines().next().unwrap().to_string();
                        assert_eq!(first, format!("PUT {expected_path} HTTP/1.1"));
                        let body: serde_json::Value =
                            serde_json::from_slice(&raw[split + 4..split + 4 + length]).unwrap();
                        tx.send(body).unwrap();
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 11\r\nconnection: close\r\n\r\n{\"ok\":true}")
                .await
                .unwrap();
        });
        (origin, rx)
    }

    #[tokio::test]
    async fn pending_lists_are_put_to_their_host_as_signed_credentials() {
        use alexandria_verify::vc::status;
        let key = test_key("issuer");
        let issuer = derive_did_key(&key);
        let (origin, received) =
            one_shot_host(format!("/status-lists/{}/1", issuer.as_str())).await;
        let list_id = status::list_url(&origin, &issuer, 1);
        let mut bits = vec![0u8; status::MIN_BITS / 8];
        status::set_bit(&mut bits, 5, true).unwrap();
        let pending = vec![PendingStatusList {
            list_id: list_id.clone(),
            status_purpose: "revocation".into(),
            version: 3,
            document: status::status_list_credential(
                &list_id,
                &issuer,
                "revocation",
                &bits,
                NOW,
                &alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(key.clone()),
            )
            .unwrap(),
        }];
        let (accepted, errors) = push(&pending, &Issuer::from_key(key.clone())).await;
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(accepted, vec![(list_id.clone(), 3)]);
        let document: VerifiableCredential =
            serde_json::from_value(received.await.unwrap()).unwrap();
        let bits = status::verify_fetched_list(&document, &list_id, &issuer, "revocation").unwrap();
        assert_eq!(status::get_bit(&bits, 5), Some(true));
    }

    #[tokio::test]
    async fn a_host_that_refuses_leaves_the_list_pending() {
        use alexandria_verify::vc::status;
        let key = test_key("issuer");
        let issuer = derive_did_key(&key);
        let other = derive_did_key(&test_key("other"));
        // Nothing listens here: a port the system just handed out and took
        // back, not a fixed one assumed free. The second list is not ours
        // to push.
        let refused = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let list = |did: &Did| {
            let list_id = status::list_url(&refused, did, 1);
            PendingStatusList {
                document: status::status_list_credential(
                    &list_id,
                    &issuer,
                    "revocation",
                    &[0; 16],
                    NOW,
                    &alexandria_verify::vc::sign::HybridSigningKey::from_ed25519_derived(
                        key.clone(),
                    ),
                )
                .unwrap(),
                list_id,
                status_purpose: "revocation".into(),
                version: 1,
            }
        };
        let pending = vec![list(&issuer), list(&other)];
        let (accepted, errors) = push(&pending, &Issuer::from_key(key.clone())).await;
        assert!(accepted.is_empty());
        assert_eq!(errors.len(), 2);
        assert!(errors[1].contains("another issuer"), "{errors:?}");
    }

    #[test]
    fn a_configured_host_makes_status_lists_url_addressed_and_pending() {
        use crate::settings::{registry::keys, SettingsStore};
        use alexandria_verify::vc::status;
        let (db, key, issuer, subject) = setup();
        SettingsStore::set(
            db.conn(),
            keys::CREDENTIAL_STATUS_HOST,
            "http://127.0.0.1:8080/".to_string(),
        )
        .unwrap();
        assert_eq!(host(db.conn()).as_deref(), Some("http://127.0.0.1:8080"));

        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let expected = status::list_url("http://127.0.0.1:8080", &issuer, 1);
        let suspension = status::list_url("http://127.0.0.1:8080", &issuer, 2);
        let reference = vc.status_entry("revocation").expect("revocation entry");
        assert_eq!(reference.status_list_credential, expected);
        assert_eq!(reference.id, format!("{expected}#0"));
        let reference = vc.status_entry("suspension").expect("suspension entry");
        assert_eq!(reference.status_list_credential, suspension);
        assert_eq!(reference.id, format!("{suspension}#0"));

        // New lists are version 1 and nothing has served them: once signed,
        // pending, each signed with its own purpose.
        sign_changed(db.conn(), &key, NOW).unwrap();
        let pending = super::pending(db.conn(), &issuer).unwrap();
        assert_eq!(pending.len(), 2);
        for (list, (id, purpose)) in pending
            .iter()
            .zip([(&expected, "revocation"), (&suspension, "suspension")])
        {
            assert_eq!((&list.list_id, list.version), (id, 1));
            let bits = status::verify_fetched_list(&list.document, id, &issuer, purpose).unwrap();
            assert_eq!(status::get_bit(&bits, 0), Some(false));
        }

        mark_published(db.conn(), &[(expected.clone(), 1), (suspension, 1)]).unwrap();
        assert!(super::pending(db.conn(), &issuer).unwrap().is_empty());

        // Revocation bumps the version past what the host has.
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        sign_changed(db.conn(), &key, NOW).unwrap();
        let pending = super::pending(db.conn(), &issuer).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].version, 2);
        let bits =
            status::verify_fetched_list(&pending[0].document, &expected, &issuer, "revocation")
                .unwrap();
        assert_eq!(status::get_bit(&bits, 0), Some(true));

        // An older acknowledgement never moves the mark backwards.
        mark_published(db.conn(), &[(expected.clone(), 2)]).unwrap();
        mark_published(db.conn(), &[(expected, 1)]).unwrap();
        assert!(super::pending(db.conn(), &issuer).unwrap().is_empty());
    }

    #[test]
    fn without_a_host_lists_are_urns_and_never_pending() {
        let (db, key, issuer, subject) = setup();
        assert!(host(db.conn()).is_none());
        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        lifecycle::revoke(db.conn(), &issuer, vc.id.as_deref().unwrap(), "test", NOW).unwrap();
        assert!(super::pending(db.conn(), &issuer).unwrap().is_empty());
    }

    /// One signed form: the host is sent the very document that was signed
    /// for gossip, never a second signing with its own date. A list not yet
    /// signed is not pending.
    #[test]
    fn the_host_is_sent_the_document_that_was_gossiped() {
        use crate::settings::{registry::keys, SettingsStore};
        let (db, key, issuer, subject) = setup();
        SettingsStore::set(
            db.conn(),
            keys::CREDENTIAL_STATUS_HOST,
            "http://127.0.0.1:8080/".to_string(),
        )
        .unwrap();
        credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        assert!(super::pending(db.conn(), &issuer).unwrap().is_empty());

        let gossiped = sign_changed(db.conn(), &key, NOW).unwrap();
        let pending = super::pending(db.conn(), &issuer).unwrap();
        let sent: Vec<_> = pending
            .iter()
            .map(|list| serde_json::to_value(&list.document).unwrap())
            .collect();
        let gossiped: Vec<_> = gossiped
            .iter()
            .map(|document| serde_json::to_value(document).unwrap())
            .collect();
        assert_eq!(sent, gossiped);
    }

    /// Hand `document` to a holder's gossip handler.
    fn gossip_to(
        holder: &crate::db::Database,
        document: &VerifiableCredential,
    ) -> crate::credentials::received_list::StatusIngest {
        let message = crate::p2p::vc_status::stub_msg(&serde_json::to_vec(document).unwrap());
        crate::p2p::vc_status::handle_status_message(holder, &message).unwrap()
    }

    /// A list of this issuer the device first received from the network is
    /// its own once [`ensure`] takes it: an export signs it again as of the
    /// export, as for any list issued here.
    #[test]
    fn ensure_adopts_a_received_list_as_issued_here() {
        use crate::credentials::received_list::StatusIngest;
        let (db, key, issuer, _) = setup();
        let list_id = format!("urn:alexandria:status-list:{}:1", issuer.as_str());
        let received = alexandria_verify::vc::status::status_list_credential(
            &list_id,
            &issuer,
            STATUS_PURPOSE_REVOCATION,
            &[0u8; BITS / 8],
            NOW,
            key.signing_keys(),
        )
        .unwrap();
        assert_eq!(gossip_to(&db, &received), StatusIngest::Applied);

        assert_eq!(ensure(db.conn(), &issuer).unwrap().revocation, list_id);
        let later = "2026-04-13T00:05:00Z";
        let exported = export_document(db.conn(), &key, &list_id, later)
            .unwrap()
            .expect("a list issued here");
        assert_eq!(exported.valid_from, later);
    }

    /// A list is signed when it is created and again whenever a bit
    /// changes, and each signing is dated after the last, even when both
    /// fall in the same second, so a holder that took one copy takes the
    /// next.
    #[test]
    fn each_change_is_signed_once_and_dated_after_the_last() {
        use crate::credentials::received_list::StatusIngest;
        let (db, key, issuer, subject) = setup();
        let holder = crate::db::Database::open_in_memory().unwrap();
        holder.run_migrations().unwrap();

        let vc = credentials::issue(db.conn(), &key, &sample_request(subject), NOW).unwrap();
        let created = sign_changed(db.conn(), &key, NOW).unwrap();
        assert_eq!(created.len(), 2, "a revocation and a suspension list");
        assert!(
            sign_changed(db.conn(), &key, NOW).unwrap().is_empty(),
            "nothing changed"
        );
        for document in &created {
            assert_eq!(gossip_to(&holder, document), StatusIngest::Applied);
        }

        // Suspend, reinstate and revoke, each signed, all within `NOW`'s
        // second: the suspension list is signed three times in that second.
        let id = vc.id.as_deref().unwrap();
        let changes: [&dyn Fn() -> Result<(), crate::credentials::CredentialError>; 3] = [
            &|| lifecycle::suspend(db.conn(), &issuer, id, None, None, NOW),
            &|| lifecycle::reinstate(db.conn(), &issuer, id, NOW),
            &|| lifecycle::revoke(db.conn(), &issuer, id, "test", NOW),
        ];
        for change in changes {
            change().unwrap();
            let signed = sign_changed(db.conn(), &key, NOW).unwrap();
            assert_eq!(signed.len(), 1, "only the changed list is signed");
            assert_eq!(gossip_to(&holder, &signed[0]), StatusIngest::Applied);
        }
        let reference = vc.status_entry("revocation").unwrap().clone();

        let bits: Vec<u8> = holder
            .conn()
            .query_row(
                "SELECT bits FROM credential_status_lists WHERE list_id = ?1",
                params![reference.status_list_credential],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            alexandria_verify::vc::status::get_bit(&bits, 0),
            Some(true),
            "the holder has the revocation"
        );
    }
}
