use serde::{Deserialize, Serialize};

use crate::domain::people::NameSnapshot;
use crate::p2p::protocols::WireProtocols;

/// Returns the network-scoped gossip topic for text messages in a classroom.
pub fn classroom_message_topic(classroom_id: &str) -> String {
    WireProtocols::active().classroom_message_topic(classroom_id)
}

/// Returns the network-scoped gossip topic for meta/control events in a classroom.
pub fn classroom_meta_topic(classroom_id: &str) -> String {
    WireProtocols::active().classroom_meta_topic(classroom_id)
}

/// Returns true if the topic is a classroom message or meta topic in the active
/// network namespace.
pub fn is_classroom_topic(topic: &str) -> bool {
    WireProtocols::active().is_classroom_topic(topic)
}

/// Payload for a text message broadcast on the classroom message topic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassroomMessagePayload {
    pub id: String,
    pub classroom_id: String,
    pub channel_id: String,
    pub content: String,
    pub sender_name: Option<String>,
    /// Unix timestamp in milliseconds.
    pub sent_at: u64,
    /// If true, this is a tombstone (soft-delete) for the message with this `id`.
    pub is_delete: bool,
    /// If true, `content` is base64-encoded ciphertext (AES-256-GCM with group key).
    #[serde(default)]
    pub encrypted: bool,
    /// The group key version used for encryption (for key rotation).
    #[serde(default)]
    pub key_version: u32,
}

/// A meta/control event broadcast on the classroom meta topic.
///
/// Used for membership management, classroom sync and call lifecycle.
/// Every event is accepted only from a sender whose envelope key matches
/// the key the classroom has pinned for them (see `classroom::sync`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ClassroomMetaEvent {
    /// A request to join, sent by someone holding the classroom's invite.
    /// Re-sent by the requester's device until the owner admits or turns
    /// them down.
    JoinRequest {
        classroom_id: String,
        request_id: String,
        #[serde(default)]
        name: NameSnapshot,
        message: Option<String>,
        invite_code: String,
        /// The requester's long-form `did:peer:4`. Its `#key-ed25519` must
        /// be the key that signed the envelope; its `#key-xwing` is what the
        /// owner seals the classroom to.
        did_document: String,
    },
    MemberApproved {
        classroom_id: String,
        stake_address: String,
        #[serde(default)]
        name: NameSnapshot,
        /// Hex Ed25519 key the new member signs classroom traffic with.
        signing_key: String,
    },
    MemberDenied {
        classroom_id: String,
        stake_address: String,
    },
    MemberLeft {
        classroom_id: String,
        stake_address: String,
    },
    MemberKicked {
        classroom_id: String,
        stake_address: String,
    },
    RoleChanged {
        classroom_id: String,
        stake_address: String,
        new_role: String,
    },
    ChannelCreated {
        classroom_id: String,
        channel_id: String,
        name: String,
        description: Option<String>,
        channel_type: String,
        position: i64,
    },
    ChannelDeleted {
        classroom_id: String,
        channel_id: String,
    },
    /// The owner's classroom changed; members holding an older copy ask
    /// for the current one.
    Revision { classroom_id: String, revision: u64 },
    /// A member asks the owner for the current classroom.
    SyncRequest {
        classroom_id: String,
        /// The member's long-form `did:peer:4`, as in [`Self::JoinRequest`].
        did_document: String,
    },
    /// The classroom as the owner holds it, sealed to one member.
    Snapshot {
        classroom_id: String,
        recipient: String,
        revision: u64,
        /// The nonce the classroom id commits to with the owner's key.
        nonce: String,
        /// Base64 `AXW1` envelope holding a `ClassroomSnapshot`.
        sealed: String,
    },
    CallStarted {
        classroom_id: String,
        call_id: String,
        ticket: String,
        started_by: String,
    },
    CallEnded {
        classroom_id: String,
        call_id: String,
    },
    /// Distribute a sealed group key to a specific member.
    ///
    /// Sent by the owner/moderator when a member is approved or when
    /// the group key is rotated. The `encrypted_group_key` is sealed
    /// to the target member's published X-Wing encapsulation key
    /// (`#key-xwing` in their `did:peer:4` document) via
    /// [`crate::crypto::group_key::encrypt_key_for_member`].
    KeyDistribution {
        classroom_id: String,
        stake_address: String,
        /// Base64-encoded `AXW1` X-Wing sealed group key (1,184 bytes raw).
        encrypted_group_key: String,
        key_version: u32,
    },
}

impl ClassroomMetaEvent {
    /// Extract the classroom_id from any variant.
    pub fn classroom_id(&self) -> &str {
        match self {
            Self::JoinRequest { classroom_id, .. }
            | Self::MemberApproved { classroom_id, .. }
            | Self::MemberDenied { classroom_id, .. }
            | Self::MemberLeft { classroom_id, .. }
            | Self::MemberKicked { classroom_id, .. }
            | Self::RoleChanged { classroom_id, .. }
            | Self::ChannelCreated { classroom_id, .. }
            | Self::ChannelDeleted { classroom_id, .. }
            | Self::Revision { classroom_id, .. }
            | Self::SyncRequest { classroom_id, .. }
            | Self::Snapshot { classroom_id, .. }
            | Self::CallStarted { classroom_id, .. }
            | Self::CallEnded { classroom_id, .. }
            | Self::KeyDistribution { classroom_id, .. } => classroom_id,
        }
    }

    /// Return the event type name as a string.
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::JoinRequest { .. } => "JoinRequest",
            Self::MemberApproved { .. } => "MemberApproved",
            Self::MemberDenied { .. } => "MemberDenied",
            Self::MemberLeft { .. } => "MemberLeft",
            Self::MemberKicked { .. } => "MemberKicked",
            Self::RoleChanged { .. } => "RoleChanged",
            Self::ChannelCreated { .. } => "ChannelCreated",
            Self::ChannelDeleted { .. } => "ChannelDeleted",
            Self::Revision { .. } => "Revision",
            Self::SyncRequest { .. } => "SyncRequest",
            Self::Snapshot { .. } => "Snapshot",
            Self::CallStarted { .. } => "CallStarted",
            Self::CallEnded { .. } => "CallEnded",
            Self::KeyDistribution { .. } => "KeyDistribution",
        }
    }
}

// ── Tauri event payloads emitted to the webview ────────────────────

/// Emitted as `classroom:message` when a new message arrives via P2P.
#[derive(Debug, Clone, Serialize)]
pub struct ClassroomMessageEvent {
    pub classroom_id: String,
    pub channel_id: String,
    pub message: ClassroomMessageInfo,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClassroomMessageInfo {
    pub id: String,
    pub channel_id: String,
    pub classroom_id: String,
    pub sender_address: String,
    pub sender_name: Option<String>,
    pub content: String,
    pub sent_at: String,
}

/// Emitted as `classroom:meta` when a meta/control event arrives via P2P.
#[derive(Debug, Clone, Serialize)]
pub struct ClassroomMetaTauriEvent {
    pub classroom_id: String,
    pub event_type: String,
    pub data: serde_json::Value,
}
