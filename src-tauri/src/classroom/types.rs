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

/// A text message or its deletion on a classroom's message topic. It always
/// travels encrypted with the classroom's group key (see [`SealedPayload`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassroomMessagePayload {
    pub id: String,
    pub classroom_id: String,
    pub channel_id: String,
    pub content: String,
    /// Unix timestamp in milliseconds.
    pub sent_at: u64,
    /// If true, this is a tombstone (soft-delete) for the message with this `id`.
    pub is_delete: bool,
}

/// What travels on a classroom topic for members only: a payload encrypted
/// with the classroom's group key of `key_version`.
///
/// `sealed` is base64 of `nonce || ciphertext`, AES-256-GCM with associated
/// data naming the classroom, the topic and the key version
/// (`crate::classroom::keys`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedPayload {
    pub classroom_id: String,
    pub key_version: u32,
    pub sealed: String,
}

/// What a classroom meta topic carries: an encrypted event, or one of the
/// few events that are addressed to someone without the group key
/// ([`ClassroomMetaEvent::travels_open`]).
#[derive(Debug, Clone)]
pub enum MetaWire {
    Sealed(SealedPayload),
    Open(ClassroomMetaEvent),
}

/// What an owner's notice tells one person's device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeOutcome {
    /// Their request to join was turned down.
    Denied,
    /// They are no longer a member.
    Removed,
}

/// A meta/control event on the classroom meta topic.
///
/// Used for membership management, classroom sync and call lifecycle.
/// People are named by their short-form `did:peer:4`. Every event is
/// accepted only from a signer whose envelope key matches the key the
/// classroom has pinned for them (see `classroom::sync`). All events but
/// the ones [`Self::travels_open`] lists are encrypted with the group key.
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
        /// be the key that signed the envelope, and its short form is who
        /// the requester is in the classroom; its `#key-xwing` is what the
        /// owner seals the classroom to.
        did_document: String,
    },
    MemberApproved {
        classroom_id: String,
        did: String,
        #[serde(default)]
        name: NameSnapshot,
        /// Hex Ed25519 key the new member signs classroom traffic with.
        signing_key: String,
    },
    /// A moderator turned a request down; other moderators settle it.
    MemberDenied {
        classroom_id: String,
        did: String,
    },
    MemberLeft {
        classroom_id: String,
        did: String,
    },
    MemberKicked {
        classroom_id: String,
        did: String,
    },
    RoleChanged {
        classroom_id: String,
        did: String,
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
    Revision {
        classroom_id: String,
        revision: u64,
    },
    /// A member asks the owner for the current classroom.
    SyncRequest {
        classroom_id: String,
        /// The member's long-form `did:peer:4`, as in [`Self::JoinRequest`].
        did_document: String,
    },
    /// The classroom as the owner holds it, with its current group key,
    /// sealed to one member.
    Snapshot {
        classroom_id: String,
        /// [`recipient_tag`] of the member it is sealed to.
        recipient: String,
        revision: u64,
        /// The nonce the classroom id commits to with the owner's key.
        nonce: String,
        /// Base64 `AXW1` envelope holding a `ClassroomSnapshot`.
        sealed: String,
    },
    /// The owner's answer to someone who is not a member.
    Notice {
        classroom_id: String,
        /// [`recipient_tag`] of the person it answers.
        recipient: String,
        outcome: NoticeOutcome,
    },
    CallStarted {
        classroom_id: String,
        call_id: String,
        ticket: String,
        /// DID of the member who started the call.
        started_by: String,
    },
    CallEnded {
        classroom_id: String,
        call_id: String,
    },
    /// A member's online status (`crate::presence`), for the classroom's
    /// members only. Its `did` must be the sender's.
    OnlineStatus {
        classroom_id: String,
        status: crate::presence::Status,
    },
}

/// The opaque name of one person in one classroom, for events addressed to
/// them on the meta topic. Only someone who already knows the person's DID
/// can tell whom it names.
pub fn recipient_tag(classroom_id: &str, did: &str) -> String {
    crate::crypto::hash::entity_id(&["alexandria-classroom-recipient-v1", classroom_id, did])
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
            | Self::Notice { classroom_id, .. }
            | Self::CallStarted { classroom_id, .. }
            | Self::CallEnded { classroom_id, .. }
            | Self::OnlineStatus { classroom_id, .. } => classroom_id,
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
            Self::Notice { .. } => "Notice",
            Self::CallStarted { .. } => "CallStarted",
            Self::CallEnded { .. } => "CallEnded",
            Self::OnlineStatus { .. } => "OnlineStatus",
        }
    }

    /// Events sent without the group key: a request from someone who is not
    /// a member yet, and the owner's answers addressed to one person (a
    /// sealed copy of the classroom, or a notice). Everything else travels
    /// encrypted, and arrives encrypted or not at all.
    pub fn travels_open(&self) -> bool {
        matches!(
            self,
            Self::JoinRequest { .. } | Self::Snapshot { .. } | Self::Notice { .. }
        )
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
    /// DID of the member who sent it.
    pub sender_did: String,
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
