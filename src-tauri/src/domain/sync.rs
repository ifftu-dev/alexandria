//! Cross-device sync domain types.
//!
//! Types for multi-device synchronization via the P2P network.
//! Pairing = importing the same mnemonic on both devices. Data
//! is encrypted with XChaCha20-Poly1305 (key derived via HKDF
//! from the wallet signing key).
//!
//! Merge strategy:
//!   - LWW (last-writer-wins): enrollments, element_progress, course_notes,
//!     integrity_sessions, local_identity
//!   - Derived (not synced): reputation_assertions — recomputed locally
//!     from credentials after sync
//!
//! Post-migration 040: `evidence_records` and `skill_proof_evidence`
//! were retired together with the SkillProof pipeline. Auto-earned VCs
//! are the new canonical artifact; `credentials` sync is tracked as
//! follow-up work (see memory: project_vc_first_architecture.md).

use serde::{Deserialize, Serialize};

/// Tables eligible for cross-device sync.
pub const SYNCABLE_TABLES: &[&str] = &[
    "enrollments",
    "enrollment_bookmarks",
    "element_progress",
    "course_notes",
];

/// Information about a known device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Unique device identifier (UUID).
    pub id: String,
    /// User-assigned device name (e.g., "MacBook Pro").
    pub device_name: Option<String>,
    /// Platform: macos, windows, linux.
    pub platform: Option<String>,
    /// When this device was first seen.
    pub first_seen: String,
    /// Last successful sync timestamp.
    pub last_synced: Option<String>,
    /// Whether this is the local device.
    pub is_local: bool,
    /// The device's libp2p PeerId (if known).
    pub peer_id: Option<String>,
}

/// Per-table sync state with a remote device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncTableState {
    /// Remote device ID.
    pub device_id: String,
    /// Table name.
    pub table_name: String,
    /// Timestamp of the last row synced from this device.
    pub last_synced_at: String,
    /// Number of rows synced from this device for this table.
    pub row_count: i64,
}

/// An item in the outbound sync queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncQueueItem {
    /// Auto-increment queue ID.
    pub id: i64,
    /// Which table the change belongs to.
    pub table_name: String,
    /// Primary key of the changed row.
    pub row_id: String,
    /// Type of change: insert, update, or delete.
    pub operation: String,
    /// JSON snapshot of the row data (null for deletes).
    pub row_data: Option<String>,
    /// Timestamp of the change (used as LWW tiebreaker).
    pub updated_at: String,
    /// When the item was queued.
    pub queued_at: String,
    /// Device IDs that have received this item.
    pub delivered_to: Vec<String>,
}

/// A sync message exchanged between devices over the P2P network.
///
/// Encrypted with XChaCha20-Poly1305 before transmission. The
/// key is derived via HKDF-SHA256 from the shared wallet signing
/// key + a fixed salt "alexandria-cross-device-sync-v1".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncMessage {
    /// Message type.
    pub msg_type: SyncMessageType,
    /// Sender device ID.
    pub device_id: String,
    /// Sender device name (for display).
    pub device_name: Option<String>,
    /// Unix timestamp of the message.
    pub timestamp: u64,
}

/// Types of sync messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum SyncMessageType {
    /// Handshake: announce device presence and capabilities.
    Hello {
        platform: String,
        /// Per-table last-synced timestamps (LWW vector).
        sync_vector: Vec<SyncTableState>,
    },
    /// Request rows newer than the given timestamps.
    RequestSync {
        /// Per-table: (table_name, since_timestamp).
        requests: Vec<(String, String)>,
    },
    /// Response with rows to merge.
    SyncData {
        /// Table name → list of row JSON snapshots.
        table_name: String,
        rows: Vec<SyncRow>,
    },
    /// Acknowledgement that sync data was received and merged.
    SyncAck {
        /// Per-table count of rows merged.
        merged: Vec<(String, i64)>,
    },
}

/// A single row to sync (serialized as JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRow {
    /// Primary key of the row.
    pub row_id: String,
    /// Operation that produced this row.
    pub operation: String,
    /// Full row data as JSON (null for deletes).
    pub data: Option<serde_json::Value>,
    /// Timestamp for LWW conflict resolution.
    pub updated_at: String,
}

/// Overall sync status reported to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStatus {
    /// Number of known remote devices.
    pub device_count: i64,
    /// Number of items in the outbound sync queue.
    pub queue_length: i64,
    /// Whether auto-sync is enabled.
    pub auto_sync: bool,
    /// Last sync timestamp (across all devices).
    pub last_sync: Option<String>,
    /// Per-device sync summaries.
    pub devices: Vec<DeviceSyncSummary>,
}

/// Per-device sync summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSyncSummary {
    pub device_id: String,
    pub device_name: Option<String>,
    pub last_synced: Option<String>,
    pub tables_synced: i64,
    pub is_online: bool,
}

/// Result of a sync operation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncResult {
    /// Number of rows sent to remote.
    pub rows_sent: i64,
    /// Number of rows received from remote.
    pub rows_received: i64,
    /// Number of rows merged (with LWW conflict resolution).
    pub rows_merged: i64,
    /// Per-table breakdown.
    pub table_stats: Vec<(String, i64, i64)>,
    /// Duration in milliseconds.
    pub duration_ms: i64,
    /// Per-peer outcome (synced, offline, or error).
    #[serde(default)]
    pub peer_outcomes: Vec<SyncPeerOutcome>,
    /// Number of setting conflicts detected during this sync.
    #[serde(default)]
    pub conflicts_detected: i64,
}

/// Outcome of syncing with a single paired peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPeerOutcome {
    pub device_id: String,
    pub device_name: Option<String>,
    pub peer_id: String,
    /// `"synced"`, `"offline"`, or `"error"`.
    pub status: String,
    pub rows_sent: i64,
    pub rows_received: i64,
    pub rows_merged: i64,
    pub conflicts_detected: i64,
    pub error: Option<String>,
}

/// Sync history entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncHistoryEntry {
    /// Remote device ID.
    pub device_id: String,
    /// Remote device name.
    pub device_name: Option<String>,
    /// When the sync occurred.
    pub synced_at: String,
    /// Rows sent.
    pub rows_sent: i64,
    /// Rows received.
    pub rows_received: i64,
    /// Direction: push, pull, or bidirectional.
    pub direction: String,
}

/// User-selectable sync & preference backup categories.
///
/// Device-scoped settings, secrets, grants, and device layouts are never part
/// of any syncable category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncCategoryId {
    Appearance,
    Input,
    Learning,
    Notifications,
    Chat,
    Guardian,
    Integrity,
    Privacy,
}

impl SyncCategoryId {
    pub const ALL: &'static [SyncCategoryId] = &[
        SyncCategoryId::Appearance,
        SyncCategoryId::Input,
        SyncCategoryId::Learning,
        SyncCategoryId::Notifications,
        SyncCategoryId::Chat,
        SyncCategoryId::Guardian,
        SyncCategoryId::Integrity,
        SyncCategoryId::Privacy,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Input => "input",
            Self::Learning => "learning",
            Self::Notifications => "notifications",
            Self::Chat => "chat",
            Self::Guardian => "guardian",
            Self::Integrity => "integrity",
            Self::Privacy => "privacy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "appearance" => Some(Self::Appearance),
            "input" => Some(Self::Input),
            "learning" => Some(Self::Learning),
            "notifications" => Some(Self::Notifications),
            "chat" => Some(Self::Chat),
            "guardian" => Some(Self::Guardian),
            "integrity" => Some(Self::Integrity),
            "privacy" => Some(Self::Privacy),
            _ => None,
        }
    }
}

/// Per-profile category sync policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCategoryPolicy {
    #[serde(default = "default_true")]
    pub appearance: bool,
    #[serde(default = "default_true")]
    pub input: bool,
    #[serde(default = "default_true")]
    pub learning: bool,
    #[serde(default = "default_true")]
    pub notifications: bool,
    #[serde(default = "default_true")]
    pub chat: bool,
    #[serde(default = "default_true")]
    pub guardian: bool,
    #[serde(default = "default_true")]
    pub integrity: bool,
    #[serde(default = "default_true")]
    pub privacy: bool,
}

fn default_true() -> bool {
    true
}

impl Default for SyncCategoryPolicy {
    fn default() -> Self {
        Self {
            appearance: true,
            input: true,
            learning: true,
            notifications: true,
            chat: true,
            guardian: true,
            integrity: true,
            privacy: true,
        }
    }
}

impl SyncCategoryPolicy {
    pub fn is_enabled(&self, category: SyncCategoryId) -> bool {
        match category {
            SyncCategoryId::Appearance => self.appearance,
            SyncCategoryId::Input => self.input,
            SyncCategoryId::Learning => self.learning,
            SyncCategoryId::Notifications => self.notifications,
            SyncCategoryId::Chat => self.chat,
            SyncCategoryId::Guardian => self.guardian,
            SyncCategoryId::Integrity => self.integrity,
            SyncCategoryId::Privacy => self.privacy,
        }
    }
}

/// How cross-device setting conflicts are handled on this device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictStrategy {
    /// Apply the newer `updated_at` value automatically (default).
    #[default]
    Lww,
    /// Keep the local value when both sides differ and record the conflict for review.
    KeepLocal,
    /// Prefer the remote value whenever it differs from local.
    KeepRemote,
    /// Hold conflicting remote changes for manual review without overwriting local.
    Manual,
}

impl SyncConflictStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lww => "lww",
            Self::KeepLocal => "keep_local",
            Self::KeepRemote => "keep_remote",
            Self::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "lww" => Some(Self::Lww),
            "keep_local" => Some(Self::KeepLocal),
            "keep_remote" => Some(Self::KeepRemote),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// A detected setting conflict between this device and a paired peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConflict {
    pub key: String,
    pub category: SyncCategoryId,
    pub label: String,
    pub local_value: String,
    pub local_updated_at: String,
    pub remote_value: String,
    pub remote_updated_at: String,
    pub peer_id: String,
    pub detected_at: String,
    /// Revision token binding conflict resolution to the exact reviewed local and remote state.
    #[serde(default)]
    pub review_revision: String,
    /// Whether applying the remote value would relax a privacy, security,
    /// safeguard, graph visibility, or sync category restriction.
    #[serde(default)]
    pub relaxes_restriction: bool,
}

/// User resolution choice for a pending conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictChoice {
    KeepLocal,
    ApplyRemote,
}

/// KDF parameters embedded in an encrypted preference backup envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupKdfParams {
    pub algorithm: String,
    pub version: u32,
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub salt_b64: String,
}

/// Portable encrypted preference backup envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedBackupEnvelope {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    pub kdf: BackupKdfParams,
    pub cipher: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

/// Result returned when creating an encrypted preference backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupExportResult {
    pub bundle_json: String,
    pub created_at: String,
    pub included_categories: Vec<SyncCategoryId>,
    pub setting_count: usize,
    pub excluded_classes: Vec<String>,
    pub cipher: String,
    pub kdf: String,
}

/// Status of a single entry when inspecting a backup against current profile settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupDiffStatus {
    Unchanged,
    Changed,
    Added,
    Rejected,
}

/// Diff row for one preference key inside an inspected backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSettingDiff {
    pub key: String,
    pub category: Option<SyncCategoryId>,
    pub label: String,
    pub current_value: String,
    pub backup_value: String,
    pub default_value: String,
    pub status: BackupDiffStatus,
    pub reject_reason: Option<String>,
}

/// Per-category summary of an inspected backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCategorySummary {
    pub category: SyncCategoryId,
    pub total: usize,
    pub changed: usize,
    pub unchanged: usize,
    pub rejected: usize,
}

/// Verified inspection + diff result for an encrypted preference backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupInspectResult {
    pub verified: bool,
    pub format_version: u32,
    pub created_at: String,
    pub cipher: String,
    pub kdf: String,
    pub excluded_classes: Vec<String>,
    pub categories: Vec<BackupCategorySummary>,
    pub diffs: Vec<BackupSettingDiff>,
    pub changed_count: usize,
    pub unchanged_count: usize,
    pub rejected_count: usize,
}

/// A preference restored from an encrypted backup that is held locally on this
/// device until the user explicitly reviews and releases it for cross-device sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoredLocalHoldEntry {
    pub key: String,
    pub category: SyncCategoryId,
    pub label: String,
    pub restored_value: String,
    pub held_at: String,
    /// Unique revision token for this hold instance (regenerated on every restore).
    #[serde(default)]
    pub hold_revision: String,
    /// Current effective local value that will participate in sync once released.
    #[serde(default)]
    pub current_value: String,
    /// Whether the setting is currently at its default value (override row absent).
    #[serde(default)]
    pub is_default: bool,
    /// Revision token binding release approval to the reviewed value, row revision,
    /// hold revision, and pending conflict state.
    #[serde(default)]
    pub review_revision: String,
}

/// Explicit approval binding a hold release to the exact reviewed value and revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoredHoldReleaseApproval {
    pub key: String,
    pub expected_value: String,
    pub expected_revision: String,
}

/// Outcome of selectively restoring verified preference entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRestoreResult {
    pub applied_keys: Vec<String>,
    pub skipped_keys: Vec<String>,
    pub rejected_keys: Vec<String>,
    /// Applied keys placed on durable local hold until explicit sync review.
    #[serde(default)]
    pub held_keys: Vec<String>,
}
