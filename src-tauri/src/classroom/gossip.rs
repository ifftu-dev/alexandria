use ed25519_dalek::SigningKey;

use crate::p2p::network::{NetworkError, P2pNode};
use crate::p2p::signing::sign_gossip_message;

use super::types::{classroom_message_topic, classroom_meta_topic};

/// Sign and publish bytes on a classroom topic. Classroom envelopes carry no
/// stake address: a classroom knows its members by the keys it pinned.
async fn publish(
    node: &P2pNode,
    topic: &str,
    payload: Vec<u8>,
    signing_key: &SigningKey,
) -> Result<(), NetworkError> {
    let envelope = sign_gossip_message(topic, payload, signing_key, "");
    let data = serde_json::to_vec(&envelope)
        .map_err(|e| NetworkError::Publish(format!("serialize envelope: {e}")))?;
    node.publish(topic, data).await
}

/// Publish an encrypted text message ([`super::keys::message_wire`]) on the
/// classroom's message topic.
pub async fn publish_message(
    node: &P2pNode,
    classroom_id: &str,
    wire: Vec<u8>,
    signing_key: &SigningKey,
) -> Result<(), NetworkError> {
    publish(
        node,
        &classroom_message_topic(classroom_id),
        wire,
        signing_key,
    )
    .await
}

/// Publish a meta event ([`super::keys::meta_wire`]) on the classroom's meta
/// topic.
pub async fn publish_meta(
    node: &P2pNode,
    classroom_id: &str,
    wire: Vec<u8>,
    signing_key: &SigningKey,
) -> Result<(), NetworkError> {
    publish(node, &classroom_meta_topic(classroom_id), wire, signing_key).await
}
