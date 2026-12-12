//! Private safety delivery over authenticated peers. Independent traffic uses
//! per-message X-Wing hybrid sealing to the recipient's published `#key-xwing`
//! (`did:peer:4`), signed organisation permits, inbox and acknowledgement.
pub mod appointment;

use crate::{
    crypto::seal as xwing_seal,
    notifications,
    p2p::guardian::{self, GuardianResponse},
};
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use anyhow::{anyhow, ensure, Context, Result};
use appointment::{current, resolve_endpoint_keys};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;
use x_wing::{EncapsulationKey, KeyExport as _};
use zeroize::Zeroizing;

const SAFETY_CHALLENGE_DOMAIN: &[u8] = b"alexandria:seal:safety-challenge:v1";
const SAFETY_PERMIT_DOMAIN: &[u8] = b"alexandria:seal:safety-permit:v1";
const SAFETY_PACKET_DOMAIN: &[u8] = b"alexandria:seal:safety-packet:v1";
const SAFETY_REPLY_MAGIC: [u8; 4] = *b"AXR1";
const SAFETY_PERMIT_SIGN_PREFIX: &[u8] = b"alexandria:safety:permit-sig:v1\0";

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
struct FamilyPacket {
    route: String,
    nonce: Uuid,
    action: Action,
}

#[derive(Serialize, Deserialize)]
struct IndependentPacket {
    route: String,
    nonce: Uuid,
    reply_key: [u8; 32],
    action: Action,
}

#[derive(Serialize, Deserialize)]
struct Permit {
    route: String,
    digest: String,
    expires: i64,
}

#[derive(Serialize, Deserialize)]
struct SignedPermit {
    permit: Permit,
    signature: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Challenge {
    route: String,
    digest: String,
    nonce: Uuid,
    reply_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Receipt {
    Ready,
    Delivered,
    Seen,
    Unavailable,
}

fn family_seal<T: Serialize>(key: &[u8; 32], data: &T) -> Result<Vec<u8>> {
    guardian::seal(key, data).map_err(anyhow::Error::msg)
}
fn family_open<T: DeserializeOwned>(key: &[u8; 32], data: &[u8]) -> Result<T> {
    guardian::open(key, data).map_err(anyhow::Error::msg)
}

fn random_reply_key() -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(key.as_mut());
    key
}

fn appointment_aad(
    network_id: &str,
    route: &str,
    sender_did: &str,
    recipient_did: &str,
) -> Vec<u8> {
    format!("{network_id}\0{route}\0{sender_did}\0{recipient_did}").into_bytes()
}

fn reply_aad(kind: &str, network_id: &str, route: &str, nonce: Uuid) -> Vec<u8> {
    format!("alexandria:safety:{kind}:v1\0{network_id}\0{route}\0{nonce}").into_bytes()
}

fn seal_reply<T: Serialize>(key: &[u8; 32], aad: &[u8], data: &T) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| anyhow!("invalid reply key"))?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let plaintext = Zeroizing::new(serde_json::to_vec(data)?);
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad,
            },
        )
        .map_err(|_| anyhow!("reply encryption failed"))?;
    let mut out = Vec::with_capacity(SAFETY_REPLY_MAGIC.len() + 12 + ciphertext.len());
    out.extend_from_slice(&SAFETY_REPLY_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn open_reply<T: DeserializeOwned>(key: &[u8; 32], aad: &[u8], data: &[u8]) -> Result<T> {
    ensure!(
        data.len() >= SAFETY_REPLY_MAGIC.len() + 12 + 16
            && data[..SAFETY_REPLY_MAGIC.len()] == SAFETY_REPLY_MAGIC,
        "unsupported safety reply envelope"
    );
    let nonce = Nonce::from_slice(&data[4..16]);
    let ciphertext = &data[16..];
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| anyhow!("invalid reply key"))?;
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|_| anyhow!("safety reply authentication failed"))?,
    );
    Ok(serde_json::from_slice(&plaintext)?)
}

fn permit_sign_message(network_id: &str, permit: &Permit) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(permit)?;
    let mut msg =
        Vec::with_capacity(SAFETY_PERMIT_SIGN_PREFIX.len() + network_id.len() + 1 + body.len());
    msg.extend_from_slice(SAFETY_PERMIT_SIGN_PREFIX);
    msg.extend_from_slice(network_id.as_bytes());
    msg.push(0);
    msg.extend_from_slice(&body);
    Ok(msg)
}

fn sign_permit(network_id: &str, key: &SigningKey, permit: Permit) -> Result<SignedPermit> {
    let msg = permit_sign_message(network_id, &permit)?;
    let sig = key.sign(&msg);
    Ok(SignedPermit {
        permit,
        signature: sig.to_bytes().to_vec(),
    })
}

fn verify_permit(
    network_id: &str,
    authority_vk: &VerifyingKey,
    signed: &SignedPermit,
) -> Result<()> {
    let sig = Signature::from_slice(&signed.signature)
        .map_err(|_| anyhow!("invalid organisation permit signature"))?;
    let msg = permit_sign_message(network_id, &signed.permit)?;
    authority_vk
        .verify_strict(&msg, &sig)
        .map_err(|_| anyhow!("invalid organisation permit signature"))?;
    Ok(())
}

enum DestinationAuth {
    Family([u8; 32]),
    Independent {
        network_id: String,
        learner_did: String,
        recipient_did: String,
        recipient_pk: Box<EncapsulationKey>,
        authority: appointment::Endpoint,
        authority_pk: Box<EncapsulationKey>,
    },
}

pub struct Destination {
    pub route: String,
    pub peer: String,
    pub name: String,
    auth: DestinationAuth,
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
        auth: DestinationAuth::Family(key),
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
    let (_, recipient_pk) = resolve_endpoint_keys(&a.doc.appointment.recipient)?;
    let (_, authority_pk) = resolve_endpoint_keys(&a.doc.appointment.authority)?;
    Ok(Destination {
        route: route.into(),
        peer: a.doc.appointment.recipient.peer,
        name: format!(
            "{} · {}",
            a.doc.appointment.recipient_name, a.doc.appointment.organization
        ),
        auth: DestinationAuth::Independent {
            network_id: a.doc.appointment.network_id,
            learner_did: a.doc.appointment.learner.did,
            recipient_did: a.doc.appointment.recipient.did,
            recipient_pk: Box::new(recipient_pk),
            authority: a.doc.appointment.authority,
            authority_pk: Box::new(authority_pk),
        },
        signer: Some((a.doc.proof.domain, a.doc.proof.verification_method)),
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

enum ExchangeAuth {
    Family([u8; 32]),
    Independent {
        network_id: String,
        learner_did: String,
        recipient_pk_bytes: Box<[u8; xwing_seal::XWING_ENCAPSULATION_KEY_LEN]>,
        authority: appointment::Endpoint,
        authority_pk: Box<EncapsulationKey>,
        packet_reply_key: Zeroizing<[u8; 32]>,
        challenge_reply_key: Zeroizing<[u8; 32]>,
    },
}

pub struct Exchange {
    pub peer: String,
    route: String,
    nonce: Uuid,
    sealed: Vec<u8>,
    auth: ExchangeAuth,
    addresses: Vec<String>,
    pub signer: Option<(String, String)>,
}

impl Exchange {
    pub fn new(target: Destination, action: Action) -> Result<Self> {
        let nonce = Uuid::new_v4();
        let (sealed, auth) = match target.auth {
            DestinationAuth::Family(key) => {
                let sealed = family_seal(
                    &key,
                    &FamilyPacket {
                        route: target.route.clone(),
                        nonce,
                        action,
                    },
                )?;
                (sealed, ExchangeAuth::Family(key))
            }
            DestinationAuth::Independent {
                network_id,
                learner_did,
                recipient_did,
                recipient_pk,
                authority,
                authority_pk,
            } => {
                let packet_reply_key = random_reply_key();
                let challenge_reply_key = random_reply_key();
                let aad = appointment_aad(&network_id, &target.route, &learner_did, &recipient_did);
                let sealed = xwing_seal::seal_json(
                    &recipient_pk,
                    SAFETY_PACKET_DOMAIN,
                    &aad,
                    &IndependentPacket {
                        route: target.route.clone(),
                        nonce,
                        reply_key: *packet_reply_key,
                        action,
                    },
                )?;
                let mut recipient_pk_bytes =
                    Box::new([0u8; xwing_seal::XWING_ENCAPSULATION_KEY_LEN]);
                recipient_pk_bytes.copy_from_slice(recipient_pk.to_bytes().as_slice());
                (
                    sealed,
                    ExchangeAuth::Independent {
                        network_id,
                        learner_did,
                        recipient_pk_bytes,
                        authority,
                        authority_pk,
                        packet_reply_key,
                        challenge_reply_key,
                    },
                )
            }
        };
        Ok(Self {
            peer: target.peer,
            route: target.route,
            nonce,
            sealed,
            auth,
            addresses: target.addresses,
            signer: target.signer,
        })
    }
    pub fn check_destination(&self, conn: &Connection, now: i64) -> Result<()> {
        let current = destination(conn, &self.route, now)?;
        let same_auth = match (&self.auth, &current.auth) {
            (ExchangeAuth::Family(a), DestinationAuth::Family(b)) => a == b,
            (
                ExchangeAuth::Independent {
                    recipient_pk_bytes,
                    authority_pk,
                    authority,
                    ..
                },
                DestinationAuth::Independent {
                    recipient_pk: cur_recipient_pk,
                    authority_pk: cur_authority_pk,
                    authority: cur_authority,
                    ..
                },
            ) => {
                recipient_pk_bytes.as_slice() == cur_recipient_pk.to_bytes().as_slice()
                    && authority_pk.to_bytes().as_slice() == cur_authority_pk.to_bytes().as_slice()
                    && authority.peer == cur_authority.peer
            }
            _ => false,
        };
        ensure!(
            current.peer == self.peer && same_auth,
            "destination changed"
        );
        Ok(())
    }

    pub fn addresses(&self, peer: &str) -> Vec<libp2p::Multiaddr> {
        let addresses = match &self.auth {
            ExchangeAuth::Independent { authority, .. } if authority.peer == peer => {
                &authority.addresses
            }
            _ => &self.addresses,
        };
        addresses.iter().filter_map(|s| s.parse().ok()).collect()
    }

    pub fn challenge(&self) -> Result<Option<(String, Envelope)>> {
        let ExchangeAuth::Independent {
            network_id,
            learner_did,
            authority,
            authority_pk,
            challenge_reply_key,
            ..
        } = &self.auth
        else {
            return Ok(None);
        };
        let digest = blake3::hash(&self.sealed).to_hex().to_string();
        let aad = appointment_aad(network_id, &self.route, learner_did, &authority.did);
        let challenge = xwing_seal::seal_json(
            authority_pk,
            SAFETY_CHALLENGE_DOMAIN,
            &aad,
            &Challenge {
                route: self.route.clone(),
                digest,
                nonce: self.nonce,
                reply_key: **challenge_reply_key,
            },
        )?;
        Ok(Some((
            authority.peer.clone(),
            Envelope::Permit {
                route: self.route.clone(),
                challenge,
            },
        )))
    }
    pub fn packet(&self, permission: Option<GuardianResponse>) -> Result<Envelope> {
        let permit = match &self.auth {
            ExchangeAuth::Independent {
                network_id,
                challenge_reply_key,
                ..
            } => {
                let reply = permission.context("organisation unavailable")?;
                let aad = reply_aad("authorised", network_id, &self.route, self.nonce);
                let (purpose, nonce, permit): (String, Uuid, Vec<u8>) =
                    open_reply(challenge_reply_key, &aad, &response(reply)?)?;
                ensure!(
                    purpose == "authorised" && nonce == self.nonce,
                    "invalid organisation response"
                );
                Some(permit)
            }
            ExchangeAuth::Family(_) => None,
        };
        Ok(Envelope::Packet {
            route: self.route.clone(),
            sealed: self.sealed.clone(),
            permit,
        })
    }
    pub fn finish(&self, reply: GuardianResponse) -> Result<Receipt> {
        let (purpose, nonce, status): (String, Uuid, Receipt) = match &self.auth {
            ExchangeAuth::Family(key) => family_open(key, &response(reply)?)?,
            ExchangeAuth::Independent {
                network_id,
                packet_reply_key,
                ..
            } => {
                let aad = reply_aad("receipt", network_id, &self.route, self.nonce);
                open_reply(packet_reply_key, &aad, &response(reply)?)?
            }
        };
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
        let receipt: (String, Uuid) = family_open(&self.key, &response(reply)?)?;
        ensure!(
            receipt == ("room approved".into(), self.nonce),
            "approval was not received"
        );
        Ok(())
    }
}

pub fn approve_room(conn: &Connection, id: &str, ticket: &str) -> Result<RoomApproval> {
    let target = family(conn, id, "guardian")?;
    let DestinationAuth::Family(key) = target.auth else {
        anyhow::bail!("unexpected family destination");
    };
    let nonce = Uuid::new_v4();
    let sealed = family_seal(&key, &("approve room", id, ticket, nonce))?;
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
        key,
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
            let DestinationAuth::Family(key) = d.auth else {
                anyhow::bail!("unexpected family destination");
            };
            ensure!(peer == d.peer, "unexpected guardian");
            let (purpose, id, ticket, nonce): (String, String, String, Uuid) =
                family_open(&key, sealed)?;
            ensure!(purpose == "approve room" && id == *link, "wrong approval");
            crate::tutoring::safety::allow(conn, &ticket, link)?;
            family_seal(&key, &("room approved", nonce))?
        }
        Envelope::Permit { route, challenge } => {
            let a = current(conn, route, "issuer", now)?;
            let appt = &a.doc.appointment;
            ensure!(appt.learner.peer == peer, "wrong learner");
            let sealing_key = a
                .sealing_key
                .as_ref()
                .context("missing issuer sealing key")?;
            let issuer_signing_key = a
                .issuer_signing_key
                .as_ref()
                .context("missing issuer signing key")?;
            let challenge_aad = appointment_aad(
                &appt.network_id,
                route,
                &appt.learner.did,
                &appt.authority.did,
            );
            let c: Challenge = xwing_seal::open_json(
                sealing_key,
                SAFETY_CHALLENGE_DOMAIN,
                &challenge_aad,
                challenge,
            )?;
            ensure!(c.route == *route && c.digest.len() == 64, "wrong challenge");
            let (_, recipient_pk) = resolve_endpoint_keys(&appt.recipient)?;
            let signed_permit = sign_permit(
                &appt.network_id,
                issuer_signing_key,
                Permit {
                    route: route.clone(),
                    digest: c.digest,
                    expires: (now + 30).min(appt.expires),
                },
            )?;
            let permit_aad = appointment_aad(
                &appt.network_id,
                route,
                &appt.authority.did,
                &appt.recipient.did,
            );
            let permit = xwing_seal::seal_json(
                &recipient_pk,
                SAFETY_PERMIT_DOMAIN,
                &permit_aad,
                &signed_permit,
            )?;
            let auth_aad = reply_aad("authorised", &appt.network_id, route, c.nonce);
            seal_reply(&c.reply_key, &auth_aad, &("authorised", c.nonce, permit))?
        }
        Envelope::Packet {
            route,
            sealed,
            permit,
        } => {
            if let Some(id) = route.strip_prefix("family:") {
                let d = family(conn, id, "guardian")?;
                let DestinationAuth::Family(key) = d.auth else {
                    anyhow::bail!("unexpected family destination");
                };
                ensure!(peer == d.peer && permit.is_none(), "wrong guardian link");
                let enabled = available(conn, id)?;
                let packet: FamilyPacket = family_open(&key, sealed)?;
                ensure!(packet.route == *route, "wrong recipient");
                let receipt = apply_action(
                    conn,
                    route,
                    Some(id),
                    &d.name,
                    enabled,
                    packet.action,
                    &mut notification,
                )?;
                family_seal(&key, &("safety receipt", packet.nonce, receipt))?
            } else {
                let a = current(conn, route, "recipient", now)?;
                let appt = &a.doc.appointment;
                ensure!(appt.learner.peer == peer, "wrong learner");
                let sealing_key = a
                    .sealing_key
                    .as_ref()
                    .context("missing recipient sealing key")?;
                let permit_bytes = permit.as_ref().context("missing organisation permit")?;
                let permit_aad = appointment_aad(
                    &appt.network_id,
                    route,
                    &appt.authority.did,
                    &appt.recipient.did,
                );
                let signed_permit: SignedPermit = xwing_seal::open_json(
                    sealing_key,
                    SAFETY_PERMIT_DOMAIN,
                    &permit_aad,
                    permit_bytes,
                )?;
                let (authority_identity, _) = resolve_endpoint_keys(&appt.authority)?;
                verify_permit(
                    &appt.network_id,
                    &authority_identity.ed25519,
                    &signed_permit,
                )?;
                let grant = &signed_permit.permit;
                ensure!(
                    grant.route == *route
                        && grant.digest == blake3::hash(sealed).to_hex().as_str()
                        && now < grant.expires
                        && grant.expires <= now + 30,
                    "invalid organisation permit"
                );
                let packet_aad = appointment_aad(
                    &appt.network_id,
                    route,
                    &appt.learner.did,
                    &appt.recipient.did,
                );
                let packet: IndependentPacket =
                    xwing_seal::open_json(sealing_key, SAFETY_PACKET_DOMAIN, &packet_aad, sealed)?;
                ensure!(packet.route == *route, "wrong recipient");
                let receipt = apply_action(
                    conn,
                    route,
                    None,
                    &appt.learner.did,
                    true,
                    packet.action,
                    &mut notification,
                )?;
                let rcpt_aad = reply_aad("receipt", &appt.network_id, route, packet.nonce);
                seal_reply(
                    &packet.reply_key,
                    &rcpt_aad,
                    &("safety receipt", packet.nonce, receipt),
                )?
            }
        }
    };
    Ok(GuardianResponse::Safety {
        sealed,
        notification,
    })
}

fn apply_action(
    conn: &Connection,
    route: &str,
    family_id: Option<&str>,
    sender: &str,
    enabled: bool,
    action: Action,
    notification: &mut Option<Box<crate::notifications::Recorded>>,
) -> Result<Receipt> {
    if !enabled {
        return Ok(Receipt::Unavailable);
    }
    match action {
        Action::Probe => Ok(Receipt::Ready),
        Action::Send { id, words } => {
            validate_words(&words)?;
            let id = id.to_string();
            let added = conn.execute(
                "INSERT OR IGNORE INTO safety_inbox(route,request_id,message,sender) VALUES(?1,?2,?3,?4)",
                params![route, id, words, sender],
            )?;
            if let (1, Some(link)) = (added, family_id) {
                let new = notifications::NewNotification::new(
                    notifications::NotificationKind::GuardianSafetyAlert,
                    "",
                    "",
                )
                .route(format!("/guardian/child/{link}"))
                .dedupe(format!("safety:{link}:{id}"));
                *notification = notifications::record_if_enabled(conn, &new)?.map(Box::new);
                conn.execute(
                    "INSERT INTO guardian_activity_items(id,link_id,idempotency_key,item_kind,source_entity_id,title,summary,evidence_level,payload_json,occurred_at)
                     VALUES(?1,?2,?3,'help_request',?4,'',?5,'help_request','{}',?6)",
                    params![
                        Uuid::new_v4().to_string(),
                        link,
                        format!("safety:{id}"),
                        id,
                        words,
                        guardian::now_utc_rfc3339()
                    ],
                )?;
            }
            receipt(conn, route, &id)
        }
        Action::Receipt { id } => receipt(conn, route, &id.to_string()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::did::test_sealing_identity;
    use crate::db::Database;
    use crate::domain::safety::appointment::{self, Decision, Endpoint};
    use crate::p2p::network::derive_libp2p_keypair;
    use alexandria_verify::org;

    fn endpoint(
        seed: u8,
    ) -> (
        alexandria_verify::vc::sign::HybridSigningKey,
        x_wing::DecapsulationKey,
        Endpoint,
    ) {
        let (hybrid, seal_sk) = test_sealing_identity(seed);
        let peer = derive_libp2p_keypair(&hybrid.ed25519().to_bytes(), &[9; 32])
            .unwrap()
            .public()
            .to_peer_id()
            .to_string();
        let ep = Endpoint {
            did: hybrid.short_did().0.clone(),
            did_document: Some(hybrid.long_did().0.clone()),
            peer,
            addresses: Vec::new(),
        };
        (hybrid, seal_sk, ep)
    }

    fn fresh_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    #[test]
    fn independent_appointment_xwing_roundtrip_ephemeral_and_negative_checks() {
        let now = 1_800_000_000i64;
        let (l_key, l_seal, learner) = endpoint(101);
        let (a_key, a_seal, authority) = endpoint(102);
        let (r_key, r_seal, recipient) = endpoint(103);
        let (_e_key, e_seal, _outsider) = endpoint(104);

        let mut profile = crate::network_profile::embedded_preprod().unwrap().clone();
        let desc = org::OrgDescriptor {
            format: org::DESCRIPTOR_FORMAT.into(),
            domain: "safety-test.example".into(),
            name: "Safety Test Org".into(),
            keys: vec![authority.did.clone()],
        };
        profile
            .safety_organisation_domains
            .push(desc.domain.clone());

        let issuer_db = fresh_db();
        let learner_db = fresh_db();
        let recipient_db = fresh_db();

        let doc = appointment::issue(
            issuer_db.conn(),
            &profile,
            &desc,
            &a_key,
            &a_seal,
            authority.clone(),
            Decision {
                learner: learner.clone(),
                recipient: recipient.clone(),
                recipient_name: "Trusted Listener".into(),
                enabled: true,
            },
            now,
        )
        .unwrap();
        appointment::install_learner(
            learner_db.conn(),
            &profile,
            &desc,
            &doc,
            &l_key,
            &l_seal,
            &learner.peer,
            now,
        )
        .unwrap();
        appointment::install(
            recipient_db.conn(),
            &profile,
            &desc,
            &doc,
            &r_key,
            &r_seal,
            &recipient.peer,
            now,
        )
        .unwrap();

        // Learner DB must not persist any private sealing key or issuer signing key.
        let (stored_seal, stored_sign): (Option<Vec<u8>>, Option<Vec<u8>>) = learner_db
            .conn()
            .query_row(
                "SELECT sealing_key, issuer_signing_key FROM safety_appointments WHERE slot=?1",
                [doc.slot()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(stored_seal.is_none());
        assert!(stored_sign.is_none());

        let route = doc.route();
        let msg_id = Uuid::new_v4();
        let action = Action::Send {
            id: msg_id,
            words: "confidential child safety message".into(),
        };

        // Two Exchange instances for the exact same action must produce distinct X-Wing ciphertexts.
        let x1 = Exchange::new(
            destination(learner_db.conn(), &route, now).unwrap(),
            action.clone(),
        )
        .unwrap();
        let x2 =
            Exchange::new(destination(learner_db.conn(), &route, now).unwrap(), action).unwrap();
        assert_ne!(x1.sealed, x2.sealed);

        // Two challenge() calls on the same Exchange also produce distinct X-Wing ciphertexts.
        let (_, env_c1) = x1.challenge().unwrap().unwrap();
        let (_, env_c2) = x1.challenge().unwrap().unwrap();
        let (c1_bytes, c2_bytes) = match (&env_c1, &env_c2) {
            (Envelope::Permit { challenge: a, .. }, Envelope::Permit { challenge: b, .. }) => {
                (a.clone(), b.clone())
            }
            _ => panic!("expected Permit envelope"),
        };
        assert_ne!(c1_bytes, c2_bytes);

        // Full round-trip: Learner -> Authority (Permit) -> Learner -> Recipient (Packet) -> Receipt.
        let permit_reply = handle(issuer_db.conn(), &learner.peer, &env_c1, now).unwrap();
        let packet_env = x1.packet(Some(permit_reply)).unwrap();
        let receipt_reply = handle(recipient_db.conn(), &learner.peer, &packet_env, now).unwrap();
        assert_eq!(x1.finish(receipt_reply).unwrap(), Receipt::Delivered);
        assert_eq!(
            read(recipient_db.conn(), &route, &msg_id.to_string()).unwrap(),
            "confidential child safety message"
        );

        // Negative 1: Recorded traffic cannot be opened with either party's Ed25519 key alone,
        // nor with an outsider's X-Wing key.
        let pkt_aad = appointment_aad(&profile.network_id, &route, &learner.did, &recipient.did);
        let learner_ed_sk = x_wing::DecapsulationKey::from(l_key.ed25519().to_bytes());
        let recipient_ed_sk = x_wing::DecapsulationKey::from(r_key.ed25519().to_bytes());
        assert!(
            xwing_seal::open(&learner_ed_sk, SAFETY_PACKET_DOMAIN, &pkt_aad, &x1.sealed).is_err()
        );
        assert!(
            xwing_seal::open(&recipient_ed_sk, SAFETY_PACKET_DOMAIN, &pkt_aad, &x1.sealed).is_err()
        );
        assert!(xwing_seal::open(&e_seal, SAFETY_PACKET_DOMAIN, &pkt_aad, &x1.sealed).is_err());

        // Negative 2: Legacy guardian::seal envelope (old static-DH scheme) is rejected by
        // both issuer (Challenge) and recipient (Packet/Permit).
        let legacy_challenge = Envelope::Permit {
            route: route.clone(),
            challenge: family_seal(&[7u8; 32], &("legacy", &route)).unwrap(),
        };
        assert!(handle(issuer_db.conn(), &learner.peer, &legacy_challenge, now).is_err());

        let legacy_packet = Envelope::Packet {
            route: route.clone(),
            sealed: family_seal(&[7u8; 32], &("legacy-pkt", &route)).unwrap(),
            permit: Some(family_seal(&[7u8; 32], &("legacy-permit", &route)).unwrap()),
        };
        assert!(handle(recipient_db.conn(), &learner.peer, &legacy_packet, now).is_err());

        // Negative 3: Tampered X-Wing ciphertext and tampered AEAD tag are rejected.
        let mut tampered_challenge = c1_bytes.clone();
        tampered_challenge[42] ^= 0x01;
        assert!(handle(
            issuer_db.conn(),
            &learner.peer,
            &Envelope::Permit {
                route: route.clone(),
                challenge: tampered_challenge,
            },
            now
        )
        .is_err());

        let (sealed_pkt, sealed_permit) = match packet_env {
            Envelope::Packet {
                sealed,
                permit: Some(permit),
                ..
            } => (sealed, permit),
            _ => panic!("expected Packet envelope with permit"),
        };
        let mut tampered_tag = sealed_pkt.clone();
        let last = tampered_tag.len() - 1;
        tampered_tag[last] ^= 0x80;
        assert!(handle(
            recipient_db.conn(),
            &learner.peer,
            &Envelope::Packet {
                route: route.clone(),
                sealed: tampered_tag,
                permit: Some(sealed_permit.clone()),
            },
            now
        )
        .is_err());

        // Negative 4: A learner cannot forge an Authority Permit even though Recipient's
        // `#key-xwing` public key is public!
        let (_, recipient_pk) = resolve_endpoint_keys(&recipient).unwrap();
        let forged_signed = sign_permit(
            &profile.network_id,
            l_key.ed25519(), // Learner signs instead of Authority!
            Permit {
                route: route.clone(),
                digest: blake3::hash(&x2.sealed).to_hex().to_string(),
                expires: now + 20,
            },
        )
        .unwrap();
        let permit_aad =
            appointment_aad(&profile.network_id, &route, &authority.did, &recipient.did);
        let forged_permit = xwing_seal::seal_json(
            &recipient_pk,
            SAFETY_PERMIT_DOMAIN,
            &permit_aad,
            &forged_signed,
        )
        .unwrap();
        assert!(handle(
            recipient_db.conn(),
            &learner.peer,
            &Envelope::Packet {
                route: route.clone(),
                sealed: x2.sealed.clone(),
                permit: Some(forged_permit),
            },
            now
        )
        .is_err());

        // Negative 5: Wrong version magic on Challenge is rejected.
        let mut wrong_ver = c1_bytes;
        wrong_ver[3] = b'0';
        assert!(handle(
            issuer_db.conn(),
            &learner.peer,
            &Envelope::Permit {
                route,
                challenge: wrong_ver,
            },
            now
        )
        .is_err());
    }
}
