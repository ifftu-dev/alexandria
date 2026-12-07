//! Private safety delivery over authenticated peers. Independent traffic uses
//! its own pairwise keys, organisation permit, inbox and acknowledgement.
pub mod appointment;

use crate::{
    notifications,
    p2p::guardian::{self, GuardianResponse},
};
use anyhow::{anyhow, ensure, Context, Result};
use appointment::current;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Envelope {
    Permit {
        route: String,
        challenge: Vec<u8>,
    },
    Packet {
        route: String,
        sealed: Vec<u8>,
        permit: Option<Vec<u8>>,
    },
    ApproveRoom {
        link: String,
        sealed: Vec<u8>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Probe,
    Send { id: Uuid, words: String },
    Receipt { id: Uuid },
}

#[derive(Serialize, Deserialize)]
struct Packet {
    route: String,
    nonce: Uuid,
    action: Action,
}
#[derive(Serialize, Deserialize)]
struct Permit {
    route: String,
    digest: String,
    expires: i64,
}
#[derive(Serialize, Deserialize)]
struct Challenge {
    route: String,
    digest: String,
    nonce: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Receipt {
    Ready,
    Delivered,
    Seen,
    Unavailable,
}

fn seal<T: Serialize>(key: &[u8; 32], data: &T) -> Result<Vec<u8>> {
    guardian::seal(key, data).map_err(anyhow::Error::msg)
}
fn open<T: DeserializeOwned>(key: &[u8; 32], data: &[u8]) -> Result<T> {
    guardian::open(key, data).map_err(anyhow::Error::msg)
}

pub struct Destination {
    pub route: String,
    pub peer: String,
    pub name: String,
    key: [u8; 32],
    authority: Option<(appointment::Endpoint, [u8; 32])>,
    addresses: Vec<String>,
    pub signer: Option<(String, String)>,
}

fn family(conn: &Connection, id: &str, side: &str) -> Result<Destination> {
    let (peer,name,key):(String,String,[u8;32])=conn.query_row(
        "SELECT peer_peer_id,COALESCE(NULLIF(peer_display_name,''),peer_did),shared_key FROM guardian_links
         WHERE id=?1 AND side=?2 AND status IN ('active','paused') AND revoke_pending=0",params![id,side],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let addresses: Option<String> = conn
        .query_row(
            "SELECT addresses FROM peers WHERE peer_id=?1",
            [&peer],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(Destination {
        route: format!("family:{id}"),
        peer,
        name,
        key,
        authority: None,
        addresses: addresses
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default(),
        signer: None,
    })
}

pub fn destination(conn: &Connection, route: &str, now: i64) -> Result<Destination> {
    if let Some(id) = route.strip_prefix("family:") {
        return family(conn, id, "ward");
    }
    let a = current(conn, route, "learner", now)?;
    Ok(Destination {
        route: route.into(),
        peer: a.doc.appointment.recipient.peer,
        name: format!(
            "{} · {}",
            a.doc.appointment.recipient_name, a.doc.appointment.organization
        ),
        key: a.recipient,
        signer: Some((a.doc.proof.domain, a.doc.proof.verification_method)),
        authority: Some((a.doc.appointment.authority, a.authority)),
        addresses: a.doc.appointment.recipient.addresses,
    })
}

pub fn candidates(conn: &Connection, now: i64) -> Result<Vec<String>> {
    let mut q=conn.prepare("SELECT 'family:'||id FROM guardian_links WHERE side='ward' AND status IN ('active','paused') AND revoke_pending=0 AND peer_peer_id IS NOT NULL UNION ALL SELECT slot||':'||revision FROM safety_appointments WHERE side='learner'")?;
    let routes = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(routes
        .into_iter()
        .filter(|id| destination(conn, id, now).is_ok())
        .collect())
}

pub struct Exchange {
    pub peer: String,
    route: String,
    nonce: Uuid,
    sealed: Vec<u8>,
    key: [u8; 32],
    authority: Option<(appointment::Endpoint, [u8; 32])>,
    addresses: Vec<String>,
    pub signer: Option<(String, String)>,
}

impl Exchange {
    pub fn new(target: Destination, action: Action) -> Result<Self> {
        let nonce = Uuid::new_v4();
        let sealed = seal(
            &target.key,
            &Packet {
                route: target.route.clone(),
                nonce,
                action,
            },
        )?;
        Ok(Self {
            peer: target.peer,
            route: target.route,
            nonce,
            sealed,
            key: target.key,
            authority: target.authority,
            addresses: target.addresses,
            signer: target.signer,
        })
    }
    pub fn check_destination(&self, conn: &Connection, now: i64) -> Result<()> {
        let current = destination(conn, &self.route, now)?;
        ensure!(
            current.peer == self.peer && current.key == self.key,
            "destination changed"
        );
        Ok(())
    }

    pub fn addresses(&self, peer: &str) -> Vec<libp2p::Multiaddr> {
        let addresses = self
            .authority
            .as_ref()
            .filter(|(endpoint, _)| endpoint.peer == peer)
            .map_or(&self.addresses, |(endpoint, _)| &endpoint.addresses);
        addresses.iter().filter_map(|s| s.parse().ok()).collect()
    }

    pub fn challenge(&self) -> Result<Option<(String, Envelope)>> {
        let Some((peer, key)) = &self.authority else {
            return Ok(None);
        };
        let digest = blake3::hash(&self.sealed).to_hex().to_string();
        Ok(Some((
            peer.peer.clone(),
            Envelope::Permit {
                route: self.route.clone(),
                challenge: seal(
                    key,
                    &Challenge {
                        route: self.route.clone(),
                        digest,
                        nonce: self.nonce,
                    },
                )?,
            },
        )))
    }
    pub fn packet(&self, permission: Option<GuardianResponse>) -> Result<Envelope> {
        let permit = if let Some((_, key)) = &self.authority {
            let reply = permission.context("organisation unavailable")?;
            let (purpose, nonce, permit): (String, Uuid, Vec<u8>) = open(key, &response(reply)?)?;
            ensure!(
                purpose == "authorised" && nonce == self.nonce,
                "invalid organisation response"
            );
            Some(permit)
        } else {
            None
        };
        Ok(Envelope::Packet {
            route: self.route.clone(),
            sealed: self.sealed.clone(),
            permit,
        })
    }
    pub fn finish(&self, reply: GuardianResponse) -> Result<Receipt> {
        let (purpose, nonce, status): (String, Uuid, Receipt) = open(&self.key, &response(reply)?)?;
        ensure!(
            purpose == "safety receipt" && nonce == self.nonce,
            "wrong receipt"
        );
        Ok(status)
    }
}

fn response(reply: GuardianResponse) -> Result<Vec<u8>> {
    match reply {
        GuardianResponse::Safety { sealed, .. } => Ok(sealed),
        _ => Err(anyhow!("no authenticated safety response")),
    }
}

pub struct RoomApproval {
    pub peer: String,
    pub addresses: Vec<libp2p::Multiaddr>,
    pub envelope: Envelope,
    nonce: Uuid,
    key: [u8; 32],
}

impl RoomApproval {
    pub fn confirm(&self, reply: GuardianResponse) -> Result<()> {
        let receipt: (String, Uuid) = open(&self.key, &response(reply)?)?;
        ensure!(
            receipt == ("room approved".into(), self.nonce),
            "approval was not received"
        );
        Ok(())
    }
}

pub fn approve_room(conn: &Connection, id: &str, ticket: &str) -> Result<RoomApproval> {
    let target = family(conn, id, "guardian")?;
    let nonce = Uuid::new_v4();
    let sealed = seal(&target.key, &("approve room", id, ticket, nonce))?;
    Ok(RoomApproval {
        peer: target.peer,
        addresses: target
            .addresses
            .iter()
            .filter_map(|s| s.parse().ok())
            .collect(),
        envelope: Envelope::ApproveRoom {
            link: id.into(),
            sealed,
        },
        nonce,
        key: target.key,
    })
}

pub fn receive(conn: &Connection, peer: &str, envelope: &Envelope) -> GuardianResponse {
    let result = crate::db::with_transaction(conn, || {
        handle(conn, peer, envelope, chrono::Utc::now().timestamp()).map_err(|e| e.to_string())
    });
    result.unwrap_or(GuardianResponse::Unauthorized)
}

fn handle(
    conn: &Connection,
    peer: &str,
    envelope: &Envelope,
    now: i64,
) -> Result<GuardianResponse> {
    let mut notification = None;
    let sealed = match envelope {
        Envelope::ApproveRoom { link, sealed } => {
            let d = family(conn, link, "ward")?;
            ensure!(peer == d.peer, "unexpected guardian");
            let (purpose, id, ticket, nonce): (String, String, String, Uuid) =
                open(&d.key, sealed)?;
            ensure!(purpose == "approve room" && id == *link, "wrong approval");
            crate::tutoring::safety::allow(conn, &ticket, link)?;
            seal(&d.key, &("room approved", nonce))?
        }
        Envelope::Permit { route, challenge } => {
            let a = current(conn, route, "issuer", now)?;
            ensure!(a.doc.appointment.learner.peer == peer, "wrong learner");
            let c: Challenge = open(&a.authority, challenge)?;
            ensure!(c.route == *route && c.digest.len() == 64, "wrong challenge");
            let permit = seal(
                &a.recipient,
                &Permit {
                    route: route.clone(),
                    digest: c.digest,
                    expires: (now + 30).min(a.doc.appointment.expires),
                },
            )?;
            seal(&a.authority, &("authorised", c.nonce, permit))?
        }
        Envelope::Packet {
            route,
            sealed,
            permit,
        } => {
            let family_id = route.strip_prefix("family:");
            let (key, enabled, sender) = if let Some(id) = family_id {
                let d = family(conn, id, "guardian")?;
                ensure!(peer == d.peer && permit.is_none(), "wrong guardian link");
                (d.key, available(conn, id)?, d.name)
            } else {
                let a = current(conn, route, "recipient", now)?;
                ensure!(a.doc.appointment.learner.peer == peer, "wrong learner");
                let grant: Permit = open(
                    &a.authority,
                    permit.as_ref().context("missing organisation permit")?,
                )?;
                ensure!(
                    grant.route == *route
                        && grant.digest == blake3::hash(sealed).to_hex().as_str()
                        && now < grant.expires
                        && grant.expires <= now + 30,
                    "invalid organisation permit"
                );
                (a.recipient, true, a.doc.appointment.learner.did)
            };
            let packet: Packet = open(&key, sealed)?;
            ensure!(packet.route == *route, "wrong recipient");
            let receipt = if !enabled {
                Receipt::Unavailable
            } else {
                match packet.action {
                    Action::Probe => Receipt::Ready,
                    Action::Send { id, words } => {
                        validate_words(&words)?;
                        let id = id.to_string();
                        let added=conn.execute("INSERT OR IGNORE INTO safety_inbox(route,request_id,message,sender) VALUES(?1,?2,?3,?4)",params![route,id,words,sender])?;
                        if let (1, Some(link)) = (added, family_id) {
                            let new = notifications::NewNotification::new(
                                notifications::NotificationKind::GuardianSafetyAlert,
                                "",
                                "",
                            )
                            .route(format!("/guardian/child/{link}"))
                            .dedupe(format!("safety:{link}:{id}"));
                            notification =
                                notifications::record_if_enabled(conn, &new)?.map(Box::new);
                            conn.execute("INSERT INTO guardian_activity_items(id,link_id,idempotency_key,item_kind,source_entity_id,title,summary,evidence_level,payload_json,occurred_at)
                            VALUES(?1,?2,?3,'help_request',?4,'',?5,'help_request','{}',?6)",
                            params![Uuid::new_v4().to_string(),link,format!("safety:{id}"),id,words,guardian::now_utc_rfc3339()])?;
                        }
                        receipt(conn, route, &id)?
                    }
                    Action::Receipt { id } => receipt(conn, route, &id.to_string())?,
                }
            };
            seal(&key, &("safety receipt", packet.nonce, receipt))?
        }
    };
    Ok(GuardianResponse::Safety {
        sealed,
        notification,
    })
}

fn receipt(conn: &Connection, route: &str, id: &str) -> Result<Receipt> {
    let seen: bool = conn.query_row(
        "SELECT seen_at IS NOT NULL FROM safety_inbox WHERE route=?1 AND request_id=?2",
        [route, id],
        |r| r.get(0),
    )?;
    Ok(if seen {
        Receipt::Seen
    } else {
        Receipt::Delivered
    })
}

pub fn available(conn: &Connection, link: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT available FROM safety_family_availability WHERE link_id=?1",
            [link],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false))
}

pub fn set_available(conn: &Connection, link: &str, on: bool) -> Result<()> {
    family(conn, link, "guardian")?;
    conn.execute("INSERT INTO safety_family_availability VALUES(?1,?2) ON CONFLICT(link_id) DO UPDATE SET available=excluded.available",params![link,on])?;
    Ok(())
}

pub fn note_probe(conn: &Connection, route: &str, receipt: Receipt, now: i64) -> Result<()> {
    let d = destination(conn, route, now)?;
    let link = route.strip_prefix("family:");
    let family = link.is_some();
    let available = receipt == Receipt::Ready;
    if receipt == Receipt::Unavailable {
        stop_route(conn, route)?;
    }
    conn.execute("INSERT INTO safety_contacts(id,contact_kind,display_name,peer_id,link_id,managed_by,verified,delivery_tested,delivery_tested_at,available)
        VALUES(?1,?2,?3,?4,?5,?6,1,?7,CURRENT_TIMESTAMP,?7)
        ON CONFLICT(id) DO UPDATE SET display_name=excluded.display_name,peer_id=excluded.peer_id,
        delivery_tested=excluded.delivery_tested,delivery_tested_at=excluded.delivery_tested_at,available=excluded.available",
        params![route,if family{"family"}else{"verified_independent"},d.name,d.peer,link,if family{"guardian"}else{"organisation"},available])?;
    Ok(())
}

#[derive(Serialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Serialize)]
pub struct Sent {
    pub route: String,
    pub id: String,
    pub recipient: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct HelpView {
    pub can_provision: bool,
    pub endpoint: Option<appointment::Endpoint>,
    pub untested: Vec<Contact>,
    pub contacts: Vec<Contact>,
    pub requests: Vec<Sent>,
}

pub fn view(conn: &Connection, now: i64) -> Result<HelpView> {
    let mut q = conn.prepare("SELECT id,display_name,contact_kind,peer_id FROM safety_contacts
        WHERE verified=1 AND available=1 AND delivery_tested=1 AND unixepoch(delivery_tested_at) >= ?1
        ORDER BY contact_kind DESC,display_name")?;
    let contacts = q
        .query_map([now - 86400], |r| {
            Ok((
                Contact {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(2)?,
                },
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let contacts: Vec<Contact> = contacts
        .into_iter()
        .filter_map(|(c, peer)| {
            destination(conn, &c.id, now)
                .ok()
                .filter(|d| d.peer == peer)
                .map(|_| c)
        })
        .collect();
    let mut q=conn.prepare("SELECT r.id,c.display_name,CASE WHEN r.stopped_at IS NOT NULL AND r.delivery_status='waiting_for_connection' THEN 'recipient_unavailable' ELSE r.delivery_status END,r.contact_id FROM safety_help_requests r JOIN safety_contacts c ON c.id=r.contact_id ORDER BY r.created_at DESC,r.rowid DESC")?;
    let requests = q
        .query_map([], |r| {
            Ok((
                Sent {
                    id: r.get(0)?,
                    route: r.get(3)?,
                    recipient: r.get(1)?,
                    status: r.get(2)?,
                },
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(mut item, route)| {
            if item.status == "waiting_for_connection" && destination(conn, &route, now).is_err() {
                item.status = "recipient_unavailable".into();
            }
            item
        })
        .collect();
    let mut untested = Vec::new();
    for id in candidates(conn, now)? {
        if contacts.iter().any(|c| c.id == id) {
            continue;
        }
        let d = destination(conn, &id, now)?;
        let kind = if id.starts_with("family:") {
            "family"
        } else {
            "verified_independent"
        };
        untested.push(Contact {
            id,
            name: d.name,
            kind: kind.into(),
        });
    }
    Ok(HelpView {
        can_provision: false,
        endpoint: None,
        contacts,
        requests,
        untested,
    })
}

fn validate_words(words: &str) -> Result<()> {
    ensure!(
        !words.trim().is_empty() && words.chars().count() <= 2000,
        "use 1 to 2000 characters"
    );
    Ok(())
}

pub fn queue(conn: &Connection, route: &str, words: &str, now: i64) -> Result<String> {
    validate_words(words)?;
    let target = destination(conn, route, now)?;
    let id = Uuid::new_v4().to_string();
    let count=conn.execute("INSERT INTO safety_help_requests(id,contact_id,recipient_kind,link_id,message_text)
      SELECT ?2,id,contact_kind,link_id,?3 FROM safety_contacts WHERE id=?1 AND available=1 AND verified=1 AND delivery_tested=1
      AND peer_id=?4 AND unixepoch(delivery_tested_at)>=?5",params![route,id,words,target.peer,now-86400])?;
    ensure!(count == 1, "no verified delivery path");
    Ok(id)
}

#[derive(Serialize)]
pub struct InboxItem {
    pub sender: String,
    pub route: String,
    pub id: String,
    pub seen: bool,
    pub received_at: String,
}

pub fn inbox(conn: &Connection, link: Option<&str>) -> Result<Vec<InboxItem>> {
    let mut q=conn.prepare("SELECT route,request_id,seen_at IS NOT NULL,received_at,sender FROM safety_inbox WHERE
       (?1 IS NULL AND route LIKE 'org:%') OR route='family:'||?1 ORDER BY seen_at IS NOT NULL,received_at DESC")?;
    let rows = q
        .query_map([link], |r| {
            Ok(InboxItem {
                sender: r.get(4)?,
                route: r.get(0)?,
                id: r.get(1)?,
                seen: r.get(2)?,
                received_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn read(conn: &Connection, route: &str, id: &str) -> Result<String> {
    let tx = conn.unchecked_transaction()?;
    let words = tx.query_row(
        "UPDATE safety_inbox SET seen_at=COALESCE(seen_at,CURRENT_TIMESTAMP)
        WHERE route=?1 AND request_id=?2 RETURNING message",
        [route, id],
        |r| r.get(0),
    )?;
    if let Some(link) = route.strip_prefix("family:") {
        tx.execute(
            "UPDATE guardian_activity_items SET seen_at=COALESCE(seen_at,CURRENT_TIMESTAMP)
            WHERE link_id=?1 AND idempotency_key=?2 AND item_kind='help_request'",
            params![link, format!("safety:{id}")],
        )?;
    }
    tx.commit()?;
    Ok(words)
}

fn stop_route(conn: &Connection, route: &str) -> Result<()> {
    conn.execute(
        "UPDATE safety_help_requests SET stopped_at=COALESCE(stopped_at,CURRENT_TIMESTAMP)
         WHERE contact_id=?1 AND delivery_status!='seen'",
        [route],
    )?;
    conn.execute(
        "UPDATE safety_contacts SET available=0 WHERE id=?1",
        [route],
    )?;
    Ok(())
}

pub fn record_receipt(conn: &Connection, id: &str, route: &str, receipt: Receipt) -> Result<()> {
    match receipt {
        Receipt::Delivered | Receipt::Seen => {
            let seen = receipt == Receipt::Seen;
            conn.execute("UPDATE safety_help_requests SET delivery_status=CASE WHEN ?3 THEN 'seen' ELSE 'delivered' END,
                      delivered_at=COALESCE(delivered_at,CURRENT_TIMESTAMP),seen_at=CASE WHEN ?3 THEN COALESCE(seen_at,CURRENT_TIMESTAMP) ELSE seen_at END
                      WHERE id=?1 AND contact_id=?2 AND delivery_status!='seen'",params![id,route,seen])?;
        }
        Receipt::Unavailable => stop_route(conn, route)?,
        Receipt::Ready => {}
    }
    Ok(())
}
