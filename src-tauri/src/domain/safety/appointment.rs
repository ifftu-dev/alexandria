//! The organisation signs a network- and learner-specific appointment. Its
//! online profile must also authorise each sealed packet to this exact revision.
//!
//! All independent-help traffic seals directly to the recipient's published
//! `#key-xwing` (`EncapsulationKey`, 1,216 bytes) resolved from the hash-verified
//! `did:peer:4` document in each appointment [`Endpoint`]. No sealing key is
//! derived from long-term Ed25519 identity keys.
use alexandria_verify::{
    did::{self, Did, IdentityPublicKeys},
    org::{self, OrgDescriptor, OrgProof},
    vc::sign::HybridSigningKey,
};
use anyhow::{ensure, Context, Result};
use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use x_wing::{DecapsulationKey, Decapsulator as _, EncapsulationKey, KeyExport as _};

use crate::crypto::seal::{self, encapsulation_key_from_identity};
use crate::network_profile::NetworkProfile;

pub const PURPOSE: &str = "alexandria-independent-help-v1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did_document: Option<String>,
    pub peer: String,
    pub addresses: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appointment {
    pub purpose: String,
    pub network_id: String,
    pub authority: Endpoint,
    pub learner: Endpoint,
    pub recipient: Endpoint,
    pub recipient_name: String,
    pub organization: String,
    pub revision: i64,
    pub expires: i64,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub appointment: Appointment,
    pub proof: OrgProof,
}

impl Document {
    pub fn slot(&self) -> String {
        let id = format!("{}\n{}", self.proof.domain, self.appointment.learner.did);
        format!("org:{}", blake3::hash(id.as_bytes()).to_hex())
    }

    pub fn route(&self) -> String {
        format!("{}:{}", self.slot(), self.appointment.revision)
    }
}

/// Resolve and hash-verify an endpoint's `did:peer:4` document and parse its
/// `#key-xwing` encapsulation key (1,216 bytes).
pub(super) fn resolve_endpoint_keys(
    endpoint: &Endpoint,
) -> Result<(IdentityPublicKeys, EncapsulationKey)> {
    let identity = IdentityPublicKeys::resolve_from_did_or_doc(
        &Did(endpoint.did.clone()),
        endpoint.did_document.as_deref(),
    )?;
    ensure!(!identity.ed25519.is_weak(), "invalid appointment key");
    let xwing_pk = encapsulation_key_from_identity(&identity)?;
    Ok((identity, xwing_pk))
}

pub struct Decision {
    pub learner: Endpoint,
    pub recipient: Endpoint,
    pub recipient_name: String,
    pub enabled: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn issue(
    conn: &Connection,
    profile: &NetworkProfile,
    desc: &OrgDescriptor,
    key: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
    authority: Endpoint,
    decision: Decision,
    now: i64,
) -> Result<Document> {
    ensure!(
        desc.keys.contains(&authority.did),
        "this profile is not an organisation signer"
    );
    let previous: Option<i64> = conn.query_row(
        "SELECT MAX(revision) FROM safety_appointments WHERE side='issuer'
             AND json_extract(document,'$.proof.domain')=?1
             AND json_extract(document,'$.appointment.learner.did')=?2",
        params![desc.domain, decision.learner.did],
        |row| row.get(0),
    )?;
    let appointment = Appointment {
        purpose: PURPOSE.into(),
        network_id: profile.network_id.clone(),
        authority: authority.clone(),
        learner: decision.learner,
        recipient: decision.recipient,
        recipient_name: decision.recipient_name,
        organization: desc.name.clone(),
        revision: previous.unwrap_or(0) + 1,
        expires: now + 30 * 86400,
        enabled: decision.enabled,
    };
    let proof = alexandria_verify::org::sign(
        &serde_json::to_value(&appointment)?,
        &desc.domain,
        key,
        &crate::clock::now_rfc3339(),
    )
    .map_err(anyhow::Error::msg)?;
    let doc = Document { appointment, proof };
    install(
        conn,
        profile,
        desc,
        &doc,
        key,
        sealing_key,
        &authority.peer,
        now,
    )?;
    Ok(doc)
}

/// Applied before a profile opens its transport. Keep the revision so that an
/// old signed appointment cannot revive when a domain is later reinstated.
pub fn retire_outside_policy(conn: &Connection, profile: &NetworkProfile) -> Result<()> {
    conn.execute(
        "UPDATE safety_appointments SET policy_retired=1 WHERE policy_retired=0 AND
         (json_extract(document,'$.appointment.network_id') != ?1 OR
          json_extract(document,'$.proof.domain') NOT IN (SELECT value FROM json_each(?2)))",
        params![
            profile.network_id,
            serde_json::to_string(&profile.safety_organisation_domains)?
        ],
    )?;
    Ok(())
}

/// The admitted learner operation can only apply a decision to this learner.
#[allow(clippy::too_many_arguments)]
pub fn install_learner(
    conn: &Connection,
    profile: &NetworkProfile,
    descriptor: &OrgDescriptor,
    document: &Document,
    key: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
    peer: &str,
    now: i64,
) -> Result<()> {
    let learner = &document.appointment.learner;
    ensure!(
        learner.peer == peer && learner.did == key.short_did().as_str(),
        "appointment belongs to another learner or device"
    );
    install(
        conn,
        profile,
        descriptor,
        document,
        key,
        sealing_key,
        peer,
        now,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn install(
    conn: &Connection,
    profile: &NetworkProfile,
    descriptor: &OrgDescriptor,
    document: &Document,
    key: &HybridSigningKey,
    sealing_key: &DecapsulationKey,
    local_peer: &str,
    now: i64,
) -> Result<()> {
    let a = &document.appointment;
    ensure!(
        profile
            .safety_organisation_domains
            .contains(&descriptor.domain),
        "organisation has no appointment authority on this network"
    );
    org::check_descriptor(descriptor, &document.proof.domain)?;
    org::verify(&serde_json::to_value(a)?, &document.proof, descriptor)?;
    ensure!(
        document.proof.verification_method == a.authority.did
            && a.network_id == profile.network_id
            && a.purpose == PURPOSE,
        "wrong appointment authority or purpose"
    );
    ensure!(
        a.revision > 0 && a.expires > now && a.expires <= now + 31 * 86400,
        "appointment expired or outside its validity window"
    );
    ensure!(
        !a.recipient_name.trim().is_empty() && a.recipient_name.chars().count() <= 100,
        "invalid contact name"
    );
    for endpoint in [&a.authority, &a.learner, &a.recipient] {
        let _: libp2p::PeerId = endpoint.peer.parse()?;
        ensure!(endpoint.addresses.len() <= 16, "too many device addresses");
        for address in &endpoint.addresses {
            ensure!(address.len() <= 512, "address too long");
            let _: libp2p::Multiaddr = address.parse()?;
        }
        did::parse_short_did(&endpoint.did)?;
        resolve_endpoint_keys(endpoint)?;
    }
    ensure!(
        a.learner.did != a.recipient.did
            && a.learner.did != a.authority.did
            && a.learner.peer != a.recipient.peer
            && a.learner.peer != a.authority.peer
            && a.recipient.peer != a.authority.peer
            && a.recipient.did != a.authority.did,
        "appointment requires distinct profiles"
    );
    ensure!(
        sealing_key.encapsulation_key().to_bytes().as_slice()
            == key.identity_keys().xwing.as_slice(),
        "sealing key does not match local did:peer:4 identity"
    );
    let local_did = key.short_did();
    let matches = |e: &Endpoint| e.did == local_did.as_str() && e.peer == local_peer;
    let side = if matches(&a.authority) {
        "issuer"
    } else if matches(&a.learner) {
        ensure_independent(conn, a)?;
        "learner"
    } else if matches(&a.recipient) {
        ensure_independent(conn, a)?;
        "recipient"
    } else {
        anyhow::bail!("appointment is for a different profile or device")
    };
    let stored_sealing_key: Option<&[u8]> = match side {
        "issuer" | "recipient" => Some(sealing_key.as_bytes().as_slice()),
        _ => None,
    };
    let issuer_key_bytes = zeroize::Zeroizing::new(key.ed25519().to_bytes());
    let stored_issuer_signing_key: Option<&[u8]> = if side == "issuer" {
        Some(issuer_key_bytes.as_slice())
    } else {
        None
    };
    let encoded = serde_json::to_string(document)?;
    let old: Option<(i64, String, bool)> = conn
        .query_row(
            "SELECT revision,document,policy_retired FROM safety_appointments WHERE slot=?1",
            [document.slot()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((revision, old, retired)) = &old {
        if *revision == a.revision && *old == encoded {
            ensure!(!retired, "appointment retired by network policy");
            return Ok(());
        }
        ensure!(*revision < a.revision, "superseded appointment");
    }
    let tx = conn.unchecked_transaction()?;
    if side == "learner" {
        tx.execute(
            "UPDATE safety_help_requests SET stopped_at=COALESCE(stopped_at,CURRENT_TIMESTAMP)
            WHERE contact_id=?1 AND delivery_status='waiting_for_connection'",
            [format!(
                "{}:{}",
                document.slot(),
                old.as_ref().map_or(0, |(version, _, _)| *version)
            )],
        )?;
    }
    tx.execute(
        "INSERT INTO safety_appointments(slot,revision,document,side,sealing_key,issuer_signing_key)
         VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(slot) DO UPDATE SET policy_retired=0,revision=excluded.revision,
         document=excluded.document,side=excluded.side,sealing_key=excluded.sealing_key,
         issuer_signing_key=excluded.issuer_signing_key",
        params![
            document.slot(),
            a.revision,
            encoded,
            side,
            stored_sealing_key,
            stored_issuer_signing_key
        ],
    )?;
    tx.commit()?;
    Ok(())
}

pub(super) fn ensure_independent(conn: &Connection, a: &Appointment) -> Result<()> {
    let linked: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM guardian_links WHERE
        (side='ward' AND (peer_did IN (?1,?2) OR peer_peer_id IN (?3,?4))) OR
        (side='guardian' AND (peer_did=?5 OR peer_peer_id=?6)))",
        params![
            a.recipient.did,
            a.authority.did,
            a.recipient.peer,
            a.authority.peer,
            a.learner.did,
            a.learner.peer
        ],
        |r| r.get(0),
    )?;
    ensure!(
        !linked,
        "independent support must be outside the family link"
    );
    Ok(())
}

pub(super) struct Installed {
    pub doc: Document,
    pub sealing_key: Option<DecapsulationKey>,
    pub issuer_signing_key: Option<SigningKey>,
}

pub(super) fn current(conn: &Connection, route: &str, side: &str, now: i64) -> Result<Installed> {
    let slot = route
        .rsplit_once(':')
        .context("invalid appointment route")?
        .0;
    let (json, sealing_bytes, signing_bytes): (String, Option<Vec<u8>>, Option<Vec<u8>>) = conn
        .query_row(
            "SELECT document,sealing_key,issuer_signing_key FROM safety_appointments
             WHERE slot=?1 AND side=?2 AND policy_retired=0",
            [slot, side],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
    let doc: Document = serde_json::from_str(&json)?;
    ensure!(
        doc.route() == route && doc.appointment.expires > now && doc.appointment.enabled,
        "appointment is no longer current"
    );
    ensure_independent(conn, &doc.appointment)?;
    let sealing_key = sealing_bytes
        .as_deref()
        .map(seal::parse_decapsulation_key)
        .transpose()?;
    let issuer_signing_key = signing_bytes
        .as_deref()
        .map(|bytes| {
            let arr: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid issuer signing key length"))?;
            Ok::<_, anyhow::Error>(SigningKey::from_bytes(&arr))
        })
        .transpose()?;
    Ok(Installed {
        doc,
        sealing_key,
        issuer_signing_key,
    })
}
