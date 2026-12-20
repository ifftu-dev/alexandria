use ed25519_dalek::SigningKey;

use super::network::{NetworkError, P2pNode};
use super::protocols::TopicKind;
use super::signing::sign_gossip_message;
use super::types::SignedGossipMessage;

/// High-level gossip operations for publishing typed messages.
///
/// These functions construct signed envelopes from raw payloads, then
/// serialize and publish them. The sender's Cardano signing key provides
/// the Ed25519 signature, and the stake address links the message to
/// an on-chain identity.
///
/// Each `publish_*` method:
/// 1. Wraps the payload in a `SignedGossipMessage` envelope (signed)
/// 2. Serializes the envelope to JSON bytes
/// 3. Publishes via the node's network-scoped GossipSub topic
impl P2pNode {
    /// Publish a course announcement to the catalog topic.
    pub async fn publish_catalog(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Catalog),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a governance announcement to the governance topic.
    pub async fn publish_governance(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Governance),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a profile CID announcement to the profiles topic.
    pub async fn publish_profile(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Profiles),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a Field Commentary opinion to the opinions topic.
    pub async fn publish_opinion(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Opinions),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    // ---- VC-first migration (PRs 9, 10, 11) -----------------------------

    /// Publish a DID announcement. Receivers promote credentials that were
    /// waiting on that issuer; nothing is written to their key registry.
    pub async fn publish_vc_did(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::VcDid),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a status list snapshot or delta, revocation or suspension (§11.2).
    pub async fn publish_vc_status(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::VcStatus),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a selective-disclosure presentation envelope (§18).
    pub async fn publish_vc_presentation(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::VcPresentation),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish a PinBoard pinning commitment (§12 + §20.4).
    pub async fn publish_pinboard(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Pinboard),
            payload,
            signing_key,
            stake_address,
        )
        .await
    }

    /// Publish an online status to the presence topic. The envelope carries
    /// no stake address: it is signed with the sender's `#key-ed25519`, and
    /// the payload carries the DID that key belongs to.
    pub async fn publish_presence(
        &self,
        payload: Vec<u8>,
        signing_key: &SigningKey,
    ) -> Result<(), NetworkError> {
        self.sign_and_publish(
            self.protocols().topic(TopicKind::Presence),
            payload,
            signing_key,
            "",
        )
        .await
    }

    /// Sign a payload, wrap it in an envelope, and publish to the topic.
    async fn sign_and_publish(
        &self,
        topic: &str,
        payload: Vec<u8>,
        signing_key: &SigningKey,
        stake_address: &str,
    ) -> Result<(), NetworkError> {
        let envelope = sign_gossip_message(topic, payload, signing_key, stake_address);
        let data = serde_json::to_vec(&envelope)
            .map_err(|e| NetworkError::Publish(format!("serialize envelope: {e}")))?;
        self.publish(topic, data).await
    }

    /// Publish a pre-signed envelope (for advanced use cases where
    /// the caller has already constructed and signed the message).
    pub async fn publish_signed(&self, message: &SignedGossipMessage) -> Result<(), NetworkError> {
        let data = serde_json::to_vec(message)
            .map_err(|e| NetworkError::Publish(format!("serialize: {e}")))?;
        self.publish(&message.topic, data).await
    }
}
