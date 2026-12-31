//! Signing and checking single records. Nothing here reads the database.

use alexandria_verify::did::{Did, IdentityPublicKeys};
use alexandria_verify::vc::sign::HybridSigningKey;
use ed25519_dalek::{Signature, Signer};
use serde::Serialize;

use super::{CouncilError, Result, NEEDED, SEATS};
use crate::domain::council::*;

/// Largest record accepted from a peer or the device mailbox. A charter with
/// five long-form DIDs is the biggest honest one.
pub const MAX_RECORD_BYTES: usize = 128 * 1024;
const MAX_OTHER_BYTES: usize = 48 * 1024;
pub const MAX_SUMMARY_CHARS: usize = 2000;
pub const MAX_COMMENT_CHARS: usize = 4000;
pub const MAX_NAME_CHARS: usize = 80;
pub const PASS_PERCENT: std::ops::RangeInclusive<u32> = 30..=95;
const MAX_ID_CHARS: usize = 128;
const MAX_PERIOD_SECS: i64 = 90 * 24 * 3600;
const RECORD_DOMAIN: &[u8] = b"alexandria-test-council-record/1\n";
const CHARTER_DOMAIN: &[u8] = b"alexandria-test-council-charter/1\n";

fn canonical(domain: &[u8], value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = domain.to_vec();
    bytes.extend(serde_json_canonicalizer::to_vec(value)?);
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn sign_bytes(key: &HybridSigningKey, bytes: &[u8]) -> String {
    hex::encode(key.ed25519().sign(bytes).to_bytes())
}

fn check_signature(did: &str, document: Option<&str>, bytes: &[u8], signature: &str) -> Result<()> {
    let key = IdentityPublicKeys::resolve_from_did_or_doc(&Did(did.to_owned()), document)
        .map_err(|_| CouncilError::BadRecord)?
        .ed25519;
    let signature = hex::decode(signature)
        .ok()
        .and_then(|bytes| Signature::from_slice(&bytes).ok())
        .ok_or(CouncilError::BadRecord)?;
    key.verify_strict(bytes, &signature)
        .map_err(|_| CouncilError::BadRecord)
}

pub fn council_id(charter: &Charter) -> Result<String> {
    Ok(hash(&canonical(CHARTER_DOMAIN, charter)?))
}

/// One member's signature over the charter.
pub fn sign_charter(charter: &Charter, key: &HybridSigningKey) -> Result<String> {
    Ok(sign_bytes(key, &canonical(CHARTER_DOMAIN, charter)?))
}

impl CouncilRecord {
    /// The signed bytes: the record without its signature.
    fn signing_bytes(&self) -> Result<Vec<u8>> {
        canonical(
            RECORD_DOMAIN,
            &(
                self.v,
                &self.council_id,
                &self.actor,
                &self.actor_document,
                &self.actor_name,
                self.at,
                &self.body,
            ),
        )
    }

    /// Charters sort before everything else, so reading or sending records in
    /// id order introduces a council before what belongs to it.
    pub fn id(&self) -> Result<String> {
        Ok(self.id_of(&self.signing_bytes()?))
    }

    fn id_of(&self, bytes: &[u8]) -> String {
        let kind = match self.body {
            Body::Charter { .. } => 'c',
            _ => 'r',
        };
        format!("{kind}{}", hash(bytes))
    }

    pub fn sign(
        key: &HybridSigningKey,
        council_id: &str,
        actor_name: crate::domain::people::NameSnapshot,
        at: i64,
        body: Body,
    ) -> Result<Self> {
        let mut record = Self {
            v: 1,
            council_id: council_id.to_owned(),
            actor: key.short_did().as_str().to_owned(),
            actor_document: Some(key.long_did().as_str().to_owned()),
            actor_name,
            at,
            body,
            signature: String::new(),
        };
        record.signature = sign_bytes(key, &record.signing_bytes()?);
        Ok(record)
    }

    /// Check everything that needs no other record: size, shape, bounds,
    /// signatures, and who may say this. `charter` is the council's; a
    /// charter record brings its own.
    pub fn verify(&self, charter: Option<&Charter>, network_id: &str, now: i64) -> Result<String> {
        let bytes = self.signing_bytes()?;
        let max_bytes = match self.body {
            Body::Charter { .. } => MAX_RECORD_BYTES,
            _ => MAX_OTHER_BYTES,
        };
        if self.v != 1 || bytes.len() > max_bytes || self.at < 0 || self.at > now + 300 {
            return Err(CouncilError::BadRecord);
        }
        self.actor_name
            .validate()
            .map_err(|_| CouncilError::BadRecord)?;
        check_signature(
            &self.actor,
            self.actor_document.as_deref(),
            &bytes,
            &self.signature,
        )?;
        if let Body::Charter {
            charter,
            signatures,
            documents,
        } = &self.body
        {
            check_charter(charter, signatures, documents, network_id)?;
            if self.council_id != council_id(charter)? || self.actor != charter.members[0].did {
                return Err(CouncilError::BadRecord);
            }
            return Ok(self.id_of(&bytes));
        }
        let charter = charter.ok_or(CouncilError::NotFound)?;
        let member = charter.members.iter().any(|m| m.did == self.actor);
        let allowed = match &self.body {
            Body::Proposal {
                nonce,
                change,
                summary,
            } => member && is_id(nonce) && text(summary, MAX_SUMMARY_CHARS) && change_ok(change),
            Body::Comment {
                nonce,
                proposal_id,
                parent_id,
                body,
            } => {
                is_id(nonce)
                    && is_id(proposal_id)
                    && parent_id.as_deref().is_none_or(is_id)
                    && text(body, MAX_COMMENT_CHARS)
            }
            Body::Vote { proposal_id, .. } => member && is_id(proposal_id),
            Body::Open { proposal_id } => member && charter.short && is_id(proposal_id),
            Body::Close {
                proposal_id,
                ballots,
                ..
            } => {
                self.actor == charter.members[0].did
                    && is_id(proposal_id)
                    && ballots.len() <= SEATS
                    && ballots.iter().all(|b| is_id(b))
            }
            Body::Charter { .. } => false,
        };
        if allowed {
            Ok(self.id_of(&bytes))
        } else {
            Err(CouncilError::BadRecord)
        }
    }
}

fn check_charter(
    charter: &Charter,
    signatures: &[String],
    documents: &[String],
    network_id: &str,
) -> Result<()> {
    let distinct: std::collections::BTreeSet<_> = charter.members.iter().map(|m| &m.did).collect();
    if charter.network_id != network_id
        || charter.members.len() != SEATS
        || distinct.len() != SEATS
        || signatures.len() != SEATS
        || documents.len() != SEATS
        || !text(&charter.name, MAX_NAME_CHARS)
        || !is_id(&charter.subject_field_id)
        || charter
            .members
            .iter()
            .any(|m| !text(&m.name, MAX_NAME_CHARS))
        || !(1..=MAX_PERIOD_SECS).contains(&charter.discussion_secs)
        || !(1..=MAX_PERIOD_SECS).contains(&charter.voting_secs)
    {
        return Err(CouncilError::BadRecord);
    }
    let bytes = canonical(CHARTER_DOMAIN, charter)?;
    for ((member, signature), document) in charter.members.iter().zip(signatures).zip(documents) {
        check_signature(&member.did, Some(document), &bytes, signature)?;
    }
    Ok(())
}

fn change_ok(change: &Change) -> bool {
    match change {
        Change::Skill {
            name,
            subject_id,
            subject,
            prerequisite_id,
            prerequisite,
        } => {
            text(name, MAX_NAME_CHARS)
                && is_id(subject_id)
                && text(subject, 200)
                && prerequisite_id.is_some() == prerequisite.is_some()
                && prerequisite_id.as_deref().is_none_or(is_id)
                && prerequisite.as_deref().is_none_or(|p| text(p, 200))
        }
        Change::Subject { name } => text(name, MAX_NAME_CHARS),
        Change::PassMark {
            bank_id,
            assessment,
            from_percent,
            to_percent,
        } => {
            is_id(bank_id)
                && text(assessment, 200)
                && *from_percent <= 100
                && from_percent != to_percent
                && pass_percent_ok(*to_percent)
        }
    }
}

pub fn pass_percent_ok(percent: u32) -> bool {
    PASS_PERCENT.contains(&percent) && percent.is_multiple_of(5)
}

/// Trimmed, not empty, no control characters except line breaks, and bounded.
pub fn text(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= max_chars
        && !value.chars().any(|c| c.is_control() && c != '\n')
}

fn is_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ID_CHARS && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Three "for" votes pass a proposal.
pub fn outcome(ballots: impl IntoIterator<Item = Ballot>) -> Outcome {
    let yes = ballots.into_iter().filter(|b| *b == Ballot::For).count();
    if yes >= NEEDED {
        Outcome::Passed
    } else {
        Outcome::Rejected
    }
}

/// Whether the votes still to come cannot change the result.
pub fn decided(ballots: &[Ballot]) -> bool {
    let yes = ballots.iter().filter(|b| **b == Ballot::For).count();
    yes >= NEEDED || yes + (SEATS - ballots.len().min(SEATS)) < NEEDED
}
