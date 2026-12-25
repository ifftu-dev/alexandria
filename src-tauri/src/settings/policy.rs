//! Central typed policy metadata for every settings registry key.
//!
//! This module is the single source of truth for:
//! - sensitivity classification (`Standard`, `PrivacyOrSecurity`, `Internal`, `Secret`)
//! - cross-device sync category (`sync_category_for_key`)
//! - encrypted preference backup eligibility (`backup_category_for_key`)
//! - bulk and single-key reset protection (`ResetPolicy`)
//! - raw Advanced editor access (`RawEditorPolicy`)
//! - role-scoped visibility (`RoleVisibility`)
//! - value validation beyond basic registry primitive types (`ValidationPolicy`)
//! - safe logging / redaction (`LogPolicy`)
//!
//! Unclassified or unknown keys always receive [`RESTRICTIVE_DEFAULT_POLICY`]
//! (internal, unsynced, excluded from backups, forbidden from reset, hidden from
//! the raw editor, and redacted in logs).

use serde::{Deserialize, Serialize};

use crate::domain::sync::SyncCategoryId;
use crate::settings::registry::{self, KeyMeta, Scope};

/// Sensitivity tier for a setting key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    /// Normal user preference.
    Standard,
    /// Privacy, sharing, consent, AI safeguard, plugin permission, or integrity control.
    PrivacyOrSecurity,
    /// Device-internal queue, cache, append-only log, or profile-managed identifier.
    Internal,
    /// Secret or credential material (API keys, tokens, passphrases). Never logged or backed up.
    Secret,
}

/// Whether a setting may be exported/restored in encrypted preference backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupEligibility {
    Eligible,
    Excluded,
}

/// Reset protection policy for a setting key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetPolicy {
    /// Eligible for generic bulk reset ("Reset all changed") and single-key reset.
    AllowBulk,
    /// Protected from generic bulk reset. Requires explicit review/confirmation
    /// when relaxing restrictions, and is managed via its dedicated panel or
    /// explicit confirmed reset.
    Protected,
    /// Never mutable or resettable via generic settings IPC.
    Forbidden,
}

/// How the raw Advanced Settings editor may display or mutate a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RawEditorPolicy {
    /// Directly editable in the Advanced Settings raw editor.
    Editable,
    /// Shown in Advanced Settings as read-only; must be changed in its dedicated panel.
    DedicatedPanelOnly,
    /// Hidden from the Settings hub and Advanced Settings raw editor.
    Hidden,
}

/// Role-based visibility gate for Settings UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleVisibility {
    All,
    Instructor,
    Guardian,
}

/// How a setting's value may appear in logs and error messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogPolicy {
    /// Safe to log key and value.
    Full,
    /// Log key only; omit value (e.g. JSON blobs, identifiers, custom origins).
    KeyOnly,
    /// Never log or echo value (secrets, internal queues, unclassified keys).
    Redacted,
}

/// Additional domain validation rules beyond registry primitive type + `allowed_values`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValidationPolicy {
    /// Only registry primitive parsing and `allowed_values` apply.
    RegistryDefault,
    /// Integer within inclusive `[min, max]`.
    IntRange {
        min: i64,
        max: i64,
    },
    /// Finite float within inclusive `[min, max]`.
    FloatRange {
        min: f64,
        max: f64,
    },
    /// 24-hour clock string `HH:MM` (`00:00`..=`23:59`).
    TimeHHMM,
    /// JSON value must be an array.
    JsonArray,
    /// JSON array whose elements are strings.
    JsonStringArray,
    /// JSON value must be an object.
    JsonObject,
    TopBarPins,
}

/// Complete static policy metadata for a registry key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyPolicy {
    pub sensitivity: Sensitivity,
    pub sync_category: Option<SyncCategoryId>,
    pub backup_eligibility: BackupEligibility,
    pub backup_exclusion_reason: Option<&'static str>,
    pub reset_policy: ResetPolicy,
    pub raw_editor: RawEditorPolicy,
    pub role_visibility: RoleVisibility,
    pub log_policy: LogPolicy,
    pub validation: ValidationPolicy,
    /// Whether this key is a sync/backup policy control kept separate from data categories.
    pub policy_control: bool,
    /// Whether generic settings IPC (`set_setting` / `reset_setting`) may mutate this key.
    /// Rust-only internal caches/queues/identity keys set this to `false`.
    pub ipc_mutable: bool,
    /// Dedicated Settings section ID that owns this control, if any.
    pub dedicated_section: Option<&'static str>,
}

/// Wire-serializable projection of [`KeyPolicy`] attached to [`registry::SettingEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingPolicyView {
    pub sensitivity: Sensitivity,
    pub sync_category: Option<SyncCategoryId>,
    pub backup_eligibility: BackupEligibility,
    pub reset_policy: ResetPolicy,
    pub raw_editor: RawEditorPolicy,
    pub role_visibility: RoleVisibility,
    pub log_policy: LogPolicy,
    pub policy_control: bool,
    pub ipc_mutable: bool,
    pub dedicated_section: Option<&'static str>,
}

impl From<KeyPolicy> for SettingPolicyView {
    fn from(p: KeyPolicy) -> Self {
        Self {
            sensitivity: p.sensitivity,
            sync_category: p.sync_category,
            backup_eligibility: p.backup_eligibility,
            reset_policy: p.reset_policy,
            raw_editor: p.raw_editor,
            role_visibility: p.role_visibility,
            log_policy: p.log_policy,
            policy_control: p.policy_control,
            ipc_mutable: p.ipc_mutable,
            dedicated_section: p.dedicated_section,
        }
    }
}

/// Fail-closed default policy for any unclassified or unknown key.
pub const RESTRICTIVE_DEFAULT_POLICY: KeyPolicy = KeyPolicy {
    sensitivity: Sensitivity::Internal,
    sync_category: None,
    backup_eligibility: BackupEligibility::Excluded,
    backup_exclusion_reason: Some("unclassified setting is excluded from preference backups"),
    reset_policy: ResetPolicy::Forbidden,
    raw_editor: RawEditorPolicy::Hidden,
    role_visibility: RoleVisibility::All,
    log_policy: LogPolicy::Redacted,
    validation: ValidationPolicy::RegistryDefault,
    policy_control: false,
    ipc_mutable: false,
    dedicated_section: None,
};

// ===================================================================
// Defense-in-depth fragment guards (preserved from p2p/sync_backup.rs)
// ===================================================================

/// Substrings that indicate secrets or credential/access material.
const SECRET_KEY_FRAGMENTS: &[&str] = &[
    "api_key",
    "secret",
    "password",
    "mnemonic",
    "token",
    "private_key",
    "shared_key",
    "passphrase",
    "vault",
];

/// Substrings that indicate access grants, permissions, or link authority.
const GRANT_OR_PERMISSION_FRAGMENTS: &[&str] = &[
    "grant",
    "permission",
    "capability",
    "approval",
    "guardian_link",
    "mcp",
];

/// Substrings that indicate sensitive local history or evidence logs.
const SENSITIVE_HISTORY_FRAGMENTS: &[&str] = &[
    "search_history",
    "search.remember_recent",
    "recent_search",
    "chat_history",
    "session_history",
    "integrity_evidence",
    "audit_log",
    "disclosure_history",
];

/// Explicit UI display toggles whose names contain a blocked fragment
/// (e.g. `grant`) but hold only a benign view filter, not actual grant state.
const BENIGN_DISPLAY_TOGGLE_KEYS: &[&str] = &["organisations.show_revoked_grants"];

const REASON_SECRET: &str = "secrets are excluded from preference backups";
const REASON_GRANT: &str = "grants and permissions are excluded from preference backups";
const REASON_HISTORY: &str = "sensitive history is excluded from preference backups";
const REASON_DEVICE_LAYOUT: &str = "device layout settings are excluded from preference backups";
const REASON_CONSENT_SAFEGUARD: &str =
    "consent, sharing, safeguard, and sync policy settings cannot be restored from backups";
const REASON_DEVICE_INTERNAL: &str = "device-internal setting is excluded from preference backups";
const REASON_DEVICE_SCOPED: &str = "device-scoped settings are excluded from preference backups";

// ===================================================================
// Policy constructors for concise, readable table declarations
// ===================================================================

const fn sync_standard(category: SyncCategoryId) -> KeyPolicy {
    KeyPolicy {
        sensitivity: Sensitivity::Standard,
        sync_category: Some(category),
        backup_eligibility: BackupEligibility::Eligible,
        backup_exclusion_reason: None,
        reset_policy: ResetPolicy::AllowBulk,
        raw_editor: RawEditorPolicy::Editable,
        role_visibility: RoleVisibility::All,
        log_policy: LogPolicy::Full,
        validation: ValidationPolicy::RegistryDefault,
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: None,
    }
}

const fn device_standard() -> KeyPolicy {
    KeyPolicy {
        sensitivity: Sensitivity::Standard,
        sync_category: None,
        backup_eligibility: BackupEligibility::Excluded,
        backup_exclusion_reason: Some(REASON_DEVICE_SCOPED),
        reset_policy: ResetPolicy::AllowBulk,
        raw_editor: RawEditorPolicy::Editable,
        role_visibility: RoleVisibility::All,
        log_policy: LogPolicy::Full,
        validation: ValidationPolicy::RegistryDefault,
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: None,
    }
}

const fn device_layout() -> KeyPolicy {
    KeyPolicy {
        backup_exclusion_reason: Some(REASON_DEVICE_LAYOUT),
        ..device_standard()
    }
}

const fn internal_hidden(reason: &'static str) -> KeyPolicy {
    KeyPolicy {
        sensitivity: Sensitivity::Internal,
        sync_category: None,
        backup_eligibility: BackupEligibility::Excluded,
        backup_exclusion_reason: Some(reason),
        reset_policy: ResetPolicy::Forbidden,
        raw_editor: RawEditorPolicy::Hidden,
        role_visibility: RoleVisibility::All,
        log_policy: LogPolicy::Redacted,
        validation: ValidationPolicy::RegistryDefault,
        policy_control: false,
        ipc_mutable: false,
        dedicated_section: None,
    }
}

const fn protected_sync_safeguard(category: SyncCategoryId, section: &'static str) -> KeyPolicy {
    KeyPolicy {
        sensitivity: Sensitivity::PrivacyOrSecurity,
        sync_category: Some(category),
        backup_eligibility: BackupEligibility::Excluded,
        backup_exclusion_reason: Some(REASON_CONSENT_SAFEGUARD),
        reset_policy: ResetPolicy::Protected,
        raw_editor: RawEditorPolicy::DedicatedPanelOnly,
        role_visibility: RoleVisibility::All,
        log_policy: LogPolicy::Full,
        validation: ValidationPolicy::RegistryDefault,
        policy_control: false,
        ipc_mutable: true,
        dedicated_section: Some(section),
    }
}

impl KeyPolicy {
    const fn with_ipc_mutable(mut self, mutable: bool) -> Self {
        self.ipc_mutable = mutable;
        self
    }
    const fn with_role(mut self, role: RoleVisibility) -> Self {
        self.role_visibility = role;
        self
    }

    const fn with_log(mut self, log: LogPolicy) -> Self {
        self.log_policy = log;
        self
    }

    const fn with_validation(mut self, validation: ValidationPolicy) -> Self {
        self.validation = validation;
        self
    }

    const fn with_backup_excluded(mut self, reason: &'static str) -> Self {
        self.backup_eligibility = BackupEligibility::Excluded;
        self.backup_exclusion_reason = Some(reason);
        self
    }

    const fn with_reset(mut self, reset: ResetPolicy) -> Self {
        self.reset_policy = reset;
        self
    }

    const fn with_raw_editor(mut self, raw_editor: RawEditorPolicy) -> Self {
        self.raw_editor = raw_editor;
        self
    }

    const fn with_section(mut self, section: &'static str) -> Self {
        self.dedicated_section = Some(section);
        self
    }

    const fn as_policy_control(mut self) -> Self {
        self.policy_control = true;
        self
    }
}

// ===================================================================
// Explicit per-key policy table
// ===================================================================

/// Explicit policy for a registered key, or `None` if unclassified.
///
/// Callers should normally use [`policy_for_key`] which falls back to
/// [`RESTRICTIVE_DEFAULT_POLICY`] for any unclassified key.
pub fn explicit_policy_for_key(key: &str) -> Option<KeyPolicy> {
    use SyncCategoryId::*;

    let policy = match key {
        // ── Guardian ────────────────────────────────────────────────
        "guardian.start_screen" => sync_standard(Guardian).with_role(RoleVisibility::Guardian),
        "guardian.high_contrast" => device_standard().with_role(RoleVisibility::Guardian),
        "guardian.child_view_overrides" => sync_standard(Guardian)
            .with_role(RoleVisibility::Guardian)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),

        // ── Appearance & UI ─────────────────────────────────────────
        "ui.theme" => sync_standard(Appearance),
        "ui.motion" => sync_standard(Appearance),
        "ui.haptics" => device_standard(),
        "ui.active_mode" => device_layout(),
        "ui.sidebar_collapsed" => {
            sync_standard(Appearance).with_backup_excluded(REASON_DEVICE_LAYOUT)
        }
        "ui.sidebar_sections" => sync_standard(Appearance)
            .with_backup_excluded(REASON_DEVICE_LAYOUT)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "ui.accent" => sync_standard(Appearance),
        "ui.density" => device_standard(),
        "ui.dark_depth" => device_standard(),
        "ui.font_scale" => device_standard(),
        "ui.high_contrast" => device_standard(),
        "ui.reduce_transparency" => device_standard(),
        "ui.skill_graph_view" => sync_standard(Appearance),
        "ui.skill_graph_expanded_view" => sync_standard(Appearance),
        "ui.home_card_layout" | "ui.home_card_layout_desktop" | "ui.home_card_layout_mobile" => {
            sync_standard(Appearance)
        }
        "ui.cover_progress_color" => sync_standard(Appearance),
        "ui.chat_entry" => sync_standard(Appearance),
        "tutoring.planned_sessions" => internal_hidden(REASON_DEVICE_SCOPED)
            .with_ipc_mutable(true)
            .with_role(RoleVisibility::Instructor)
            .with_validation(ValidationPolicy::JsonArray),
        "ui.tour_seen" => internal_hidden(REASON_DEVICE_SCOPED)
            .with_ipc_mutable(true)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "security.recovery_phrase_backed_up" => internal_hidden(REASON_DEVICE_SCOPED)
            .with_ipc_mutable(true)
            .with_log(LogPolicy::KeyOnly),
        "ui.search_pack_offer_seen" => internal_hidden(REASON_DEVICE_SCOPED)
            .with_ipc_mutable(true)
            .with_log(LogPolicy::KeyOnly),
        "ui.dismissed_locale_notices" => internal_hidden(REASON_DEVICE_SCOPED)
            .with_ipc_mutable(true)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "ui.window_geometry" => internal_hidden(REASON_DEVICE_LAYOUT)
            .with_ipc_mutable(true)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),

        // ── Settings hub meta ───────────────────────────────────────
        "settings.favorites" => sync_standard(Appearance)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "settings.view_tier" => device_layout(),

        // ── Navigation ───────────────────────
        "nav.mobile_tabs" => sync_standard(Appearance)
            .with_backup_excluded(REASON_DEVICE_LAYOUT)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "nav.desktop_layout" => sync_standard(Appearance)
            .with_backup_excluded(REASON_DEVICE_LAYOUT)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "nav.topbar_pinned" => sync_standard(Appearance)
            .with_backup_excluded(REASON_DEVICE_LAYOUT)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::TopBarPins),
        "nav.landing_page" => device_layout(),
        "nav.landing_page_desktop" | "nav.landing_page_mobile" => sync_standard(Appearance),
        "home.section_order_desktop" | "home.section_order_mobile" => sync_standard(Appearance)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonStringArray),

        // ── Workspaces ──────────────────────────────────────────────
        // Explicitly mapped to Learning sync/backup category.
        "workspaces.list" => sync_standard(Learning)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "workspaces.active_id" => device_layout(),

        // ── Instructor & Classrooms ─────────────────────────────────
        "instructor.dashboard_density" => {
            sync_standard(Learning).with_role(RoleVisibility::Instructor)
        }
        "instructor.dashboard_sort" => {
            sync_standard(Learning).with_role(RoleVisibility::Instructor)
        }
        "instructor.dashboard_show_drafts" => {
            sync_standard(Learning).with_role(RoleVisibility::Instructor)
        }
        // Skill graph visibility controls which earned skills are public.
        // Protected from generic bulk reset, raw editor bypass, and backups.
        "instructor.graph_prefs" => protected_sync_safeguard(Privacy, "account")
            .with_role(RoleVisibility::Instructor)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "classrooms.default_channel_type" => sync_standard(Learning),
        "classrooms.member_panel_default" => device_layout(),
        "classrooms.classroom_overrides" => sync_standard(Learning)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),

        // ── Learning personalization ────────────────────────────────
        "learning.reader_font_scale" => sync_standard(Learning),
        "learning.reader_line_height" => sync_standard(Learning),
        "learning.reader_measure" => sync_standard(Learning),
        "learning.reader_font_family" => sync_standard(Learning),
        "learning.focus_mode" => device_layout(),
        "learning.focus_auto_hide_chrome" => device_layout(),
        "learning.focus_dim_distractions" => sync_standard(Learning),
        "learning.focus_session_minutes" => {
            sync_standard(Learning).with_validation(ValidationPolicy::IntRange { min: 5, max: 180 })
        }
        "learning.planner_daily_goal_minutes" => {
            sync_standard(Learning).with_validation(ValidationPolicy::IntRange { min: 5, max: 480 })
        }
        "learning.planner_study_days" => sync_standard(Learning)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "learning.planner_pace" => sync_standard(Learning),
        "learning.revision_cadence" => sync_standard(Learning),
        "learning.revision_daily_limit" => {
            sync_standard(Learning).with_validation(ValidationPolicy::IntRange { min: 1, max: 200 })
        }
        "learning.revision_auto_prompt" => sync_standard(Learning),
        "learning.analytics_window_days" => {
            sync_standard(Learning).with_validation(ValidationPolicy::IntRange { min: 7, max: 365 })
        }
        "learning.analytics_show_pace" => sync_standard(Learning),
        "learning.analytics_show_retention" => sync_standard(Learning),
        "learner.targets" => sync_standard(Learning)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),

        // ── Input ───────────────────────────────────────────────────
        "input.keyboard_shortcuts" => sync_standard(Input)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "input.touch_gestures_enabled" => device_standard(),
        "input.touch_gesture_bindings" => device_standard()
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),

        // ── Search privacy ──────────────────────────────────────────
        "search.remember_recent" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_HISTORY),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Full,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: false,
            ipc_mutable: true,
            dedicated_section: Some("security"),
        },

        // ── Online status ───────────────────────────────────────────
        "presence.audience" | "presence.last_seen" | "presence.hide_last_seen" => {
            protected_sync_safeguard(Privacy, "security")
        }
        "presence.show_in" => sync_standard(Privacy)
            .with_section("security")
            .with_validation(ValidationPolicy::JsonArray),
        "presence.children_same" => sync_standard(Guardian).with_role(RoleVisibility::Guardian),

        // ── Integrity / Sentinel safeguards ─────────────────────────
        "sentinel.ai_scoring_enabled" => protected_sync_safeguard(Integrity, "integrity"),
        "sentinel.paste_classifier_enabled" => protected_sync_safeguard(Integrity, "integrity"),
        "sentinel.camera_enabled" => protected_sync_safeguard(Integrity, "integrity"),
        "sentinel.keyboard_enabled" => protected_sync_safeguard(Integrity, "integrity"),

        // ── Notifications ───────────────────────────────────────────
        "notifications.enabled" => sync_standard(Notifications),
        "notifications.push_enabled" => device_standard(),
        "notifications.availability" => sync_standard(Notifications),
        "notifications.quiet_hours_enabled" => sync_standard(Notifications),
        "notifications.quiet_hours_start" => {
            sync_standard(Notifications).with_validation(ValidationPolicy::TimeHHMM)
        }
        "notifications.quiet_hours_end" => {
            sync_standard(Notifications).with_validation(ValidationPolicy::TimeHHMM)
        }
        "notifications.allow_urgent_override" => sync_standard(Notifications),
        "notifications.comm_classroom" => sync_standard(Notifications),
        "notifications.comm_credentials" => sync_standard(Notifications),
        "notifications.comm_interviews" => sync_standard(Notifications),

        // ── AI safeguards & Chat ────────────────────────────────────
        "ai.local_only" => protected_sync_safeguard(Chat, "assistants"),
        "ai.memory_enabled" => protected_sync_safeguard(Chat, "assistants"),
        "ai.memory_proposals_enabled" => protected_sync_safeguard(Chat, "assistants"),
        "chat.review_before_send" => protected_sync_safeguard(Chat, "assistants"),
        "chat.auto_titles" => sync_standard(Chat),

        // ── Privacy, sharing, & disclosure ──────────────────────────
        "privacy.profile_discoverable" => protected_sync_safeguard(Privacy, "security"),
        "privacy.profile_show_bio" => protected_sync_safeguard(Privacy, "security"),
        "privacy.profile_show_avatar" => protected_sync_safeguard(Privacy, "security"),
        "privacy.credential_sharing_enabled" => protected_sync_safeguard(Privacy, "security"),
        "privacy.credential_share_links_enabled" => protected_sync_safeguard(Privacy, "security"),
        "privacy.credential_selective_only" => protected_sync_safeguard(Privacy, "security"),
        "privacy.credential_stopped_ids" => protected_sync_safeguard(Privacy, "security")
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "privacy.credential_disclosure_history" => {
            internal_hidden(REASON_HISTORY).with_validation(ValidationPolicy::JsonArray)
        }

        // ── Organisations & Talent Index ────────────────────────────
        "talent_index.consent" => protected_sync_safeguard(Privacy, "organisations"),
        "talent_index.sync" => protected_sync_safeguard(Privacy, "organisations"),
        "credentials.status_host" => {
            protected_sync_safeguard(Privacy, "organisations").with_log(LogPolicy::KeyOnly)
        }
        "organisations.enabled" => protected_sync_safeguard(Privacy, "organisations"),
        "organisations.cloud_origin" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_DEVICE_SCOPED),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::KeyOnly,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: false,
            ipc_mutable: true,
            dedicated_section: Some("organisations"),
        },
        "organisations.show_revoked_grants" => sync_standard(Privacy),

        // ── Sync policy controls (kept separate from data categories) ──
        "sync.auto" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_CONSENT_SAFEGUARD),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Full,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: true,
            ipc_mutable: true,
            dedicated_section: Some("system"),
        },
        "sync.categories" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_CONSENT_SAFEGUARD),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::KeyOnly,
            validation: ValidationPolicy::JsonObject,
            policy_control: true,
            ipc_mutable: true,
            dedicated_section: Some("system"),
        },
        "sync.conflict_strategy" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_DEVICE_INTERNAL),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Full,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: true,
            ipc_mutable: true,
            dedicated_section: Some("system"),
        },
        "sync.pending_conflicts" => internal_hidden(REASON_DEVICE_INTERNAL)
            .with_validation(ValidationPolicy::JsonArray)
            .as_policy_control(),
        "sync.restored_local_hold" => internal_hidden(REASON_DEVICE_INTERNAL)
            .with_validation(ValidationPolicy::JsonArray)
            .as_policy_control(),

        // ── Plugins, Dashboard & Automation ─────────────────────────
        "plugins.safe_mode" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_DEVICE_SCOPED),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Full,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: false,
            ipc_mutable: true,
            dedicated_section: Some("plugins"),
        },
        "plugins.allow_persistent_grants" => {
            protected_sync_safeguard(Privacy, "plugins").with_backup_excluded(REASON_GRANT)
        }
        "dashboard.widget_config"
        | "dashboard.widget_config_desktop"
        | "dashboard.widget_config_mobile" => sync_standard(Appearance)
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonObject),
        "automation.rules" => sync_standard(Learning)
            .with_reset(ResetPolicy::Protected)
            .with_raw_editor(RawEditorPolicy::DedicatedPanelOnly)
            .with_section("plugins")
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "automation.reminders" => {
            internal_hidden(REASON_DEVICE_SCOPED).with_validation(ValidationPolicy::JsonArray)
        }
        "automation.review_queue" => {
            internal_hidden(REASON_DEVICE_SCOPED).with_validation(ValidationPolicy::JsonArray)
        }
        "automation.consumed_keys" => {
            internal_hidden(REASON_DEVICE_SCOPED).with_validation(ValidationPolicy::JsonArray)
        }

        // ── Locale & Video ──────────────────────────────────────────
        "user.language" => sync_standard(Appearance),
        "video.default_volume" => sync_standard(Appearance)
            .with_validation(ValidationPolicy::FloatRange { min: 0.0, max: 1.0 }),
        "video.default_muted" => sync_standard(Appearance),

        // ── Cardano / Registry / Device / Storage / P2P / Dev / Identity ──
        "cardano.chain_endpoint" => device_standard().with_log(LogPolicy::KeyOnly),
        "cardano.chain_api_key" => KeyPolicy {
            sensitivity: Sensitivity::Secret,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_SECRET),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::Editable,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Redacted,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: false,
            ipc_mutable: true,
            dedicated_section: None,
        },
        "cardano.completion_policy_id" => device_standard(),
        "registry.refresh_secs" => device_standard().with_validation(ValidationPolicy::IntRange {
            min: 10,
            max: 86_400,
        }),
        "device.label" => device_standard(),
        "storage.quota_bytes" => device_standard().with_validation(ValidationPolicy::IntRange {
            min: 0,
            max: i64::MAX,
        }),
        "p2p.extra_relays" => device_standard()
            .with_log(LogPolicy::KeyOnly)
            .with_validation(ValidationPolicy::JsonArray),
        "p2p.dht_server" => device_standard().with_log(LogPolicy::KeyOnly),
        "p2p.relay_registry_cache" => {
            internal_hidden(REASON_DEVICE_SCOPED).with_validation(ValidationPolicy::JsonArray)
        }
        "dev.local_decisions_only" => KeyPolicy {
            sensitivity: Sensitivity::PrivacyOrSecurity,
            sync_category: None,
            backup_eligibility: BackupEligibility::Excluded,
            backup_exclusion_reason: Some(REASON_DEVICE_SCOPED),
            reset_policy: ResetPolicy::Protected,
            raw_editor: RawEditorPolicy::DedicatedPanelOnly,
            role_visibility: RoleVisibility::All,
            log_policy: LogPolicy::Full,
            validation: ValidationPolicy::RegistryDefault,
            policy_control: false,
            ipc_mutable: true,
            dedicated_section: Some("developer"),
        },
        "identity.local_did" => {
            internal_hidden(REASON_DEVICE_INTERNAL).with_log(LogPolicy::KeyOnly)
        }

        _ => return None,
    };

    Some(policy)
}

/// Return the policy for `key`, defaulting to [`RESTRICTIVE_DEFAULT_POLICY`]
/// for any unknown or unclassified key.
pub fn policy_for_key(key: &str) -> KeyPolicy {
    explicit_policy_for_key(key).unwrap_or(RESTRICTIVE_DEFAULT_POLICY)
}

// ===================================================================
// Coordinated sync & backup classification contract
// ===================================================================

/// Map a registered setting key to its [`SyncCategoryId`], if it is eligible
/// for cross-device sync under a user-selectable category.
///
/// Returns `None` for device-scoped, unknown, unclassified, internal, or
/// sync-policy control keys (`sync.categories`, `sync.auto`).
pub fn sync_category_for_key(key: &str) -> Option<SyncCategoryId> {
    let meta = registry::lookup(key)?;
    if meta.scope != Scope::Sync {
        return None;
    }
    let policy = explicit_policy_for_key(key)?;
    if policy.policy_control {
        return None;
    }
    policy.sync_category
}

/// Check whether a key is eligible for encrypted preference backup & restore.
///
/// Explicitly rejects secrets, grants, permissions, device layouts, sensitive
/// history, safeguards/consents (including `instructor.graph_prefs`), sync
/// policy controls, device-scoped keys, internal keys, and unknown/unclassified
/// keys.
pub fn backup_category_for_key(key: &str) -> Result<SyncCategoryId, &'static str> {
    let lower = key.to_ascii_lowercase();
    if SECRET_KEY_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return Err(REASON_SECRET);
    }
    if !BENIGN_DISPLAY_TOGGLE_KEYS.contains(&key)
        && GRANT_OR_PERMISSION_FRAGMENTS
            .iter()
            .any(|f| lower.contains(f))
    {
        return Err(REASON_GRANT);
    }
    if SENSITIVE_HISTORY_FRAGMENTS
        .iter()
        .any(|f| lower.contains(f))
    {
        return Err(REASON_HISTORY);
    }

    let Some(meta) = registry::lookup(key) else {
        return Err("unknown setting key");
    };

    let policy = policy_for_key(key);
    if policy.backup_eligibility == BackupEligibility::Excluded {
        return Err(policy
            .backup_exclusion_reason
            .unwrap_or("setting is excluded from preference backups"));
    }

    if meta.scope != Scope::Sync {
        return Err(REASON_DEVICE_SCOPED);
    }

    sync_category_for_key(key).ok_or("setting is not eligible for preference backup")
}

// ===================================================================
// Validation, logging redaction, and restriction-relaxation checks
// ===================================================================

/// Validate `value` against both registry metadata (primitive type + closed
/// value set) and the key's typed [`ValidationPolicy`].
pub fn validate_value(key: &str, meta: KeyMeta, value: &str) -> bool {
    use crate::settings::registry::{JsonSetting, SettingValue};

    let basic_ok = match meta.kind {
        "bool" => bool::from_setting_string(value).is_some(),
        "int" => i64::from_setting_string(value).is_some(),
        "float" => f64::from_setting_string(value).is_some_and(f64::is_finite),
        "string" => meta
            .allowed_values
            .is_none_or(|allowed| allowed.contains(&value)),
        "json" => JsonSetting::from_setting_string(value).is_some(),
        _ => false,
    };
    if !basic_ok {
        return false;
    }

    let policy = policy_for_key(key);
    match policy.validation {
        ValidationPolicy::RegistryDefault => true,
        ValidationPolicy::IntRange { min, max } => {
            i64::from_setting_string(value).is_some_and(|v| v >= min && v <= max)
        }
        ValidationPolicy::FloatRange { min, max } => {
            f64::from_setting_string(value).is_some_and(|v| v.is_finite() && v >= min && v <= max)
        }
        ValidationPolicy::TimeHHMM => is_valid_hhmm(value),
        ValidationPolicy::JsonArray => serde_json::from_str::<serde_json::Value>(value)
            .ok()
            .is_some_and(|v| v.is_array()),
        ValidationPolicy::JsonStringArray => serde_json::from_str::<Vec<String>>(value).is_ok(),
        ValidationPolicy::TopBarPins => {
            let valid_pins = |raw: &serde_json::Value| {
                raw.as_array().is_some_and(|pins| {
                    pins.len() <= 4
                        && pins
                            .iter()
                            .all(|pin| pin.as_str().is_some_and(|id| !id.trim().is_empty()))
                })
            };
            match serde_json::from_str::<serde_json::Value>(value) {
                Ok(serde_json::Value::Object(roles)) => roles.iter().all(|(role, pins)| {
                    matches!(role.as_str(), "learner" | "instructor" | "guardian")
                        && valid_pins(pins)
                }),
                // Existing flat lists are still readable and may be restored by Undo.
                Ok(legacy) => valid_pins(&legacy),
                Err(_) => false,
            }
        }
        ValidationPolicy::JsonObject => serde_json::from_str::<serde_json::Value>(value)
            .ok()
            .is_some_and(|v| v.is_object()),
    }
}

fn is_valid_hhmm(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    let Ok(hour) = value[0..2].parse::<u8>() else {
        return false;
    };
    let Ok(minute) = value[3..5].parse::<u8>() else {
        return false;
    };
    hour < 24 && minute < 60
}

/// Format a setting value safely for logs or error messages, honoring
/// [`LogPolicy`] and secret-fragment defense-in-depth.
pub fn format_value_for_log(key: &str, value: &str) -> String {
    let lower = key.to_ascii_lowercase();
    if SECRET_KEY_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return "[REDACTED]".to_string();
    }
    match policy_for_key(key).log_policy {
        LogPolicy::Full => value.to_string(),
        LogPolicy::KeyOnly => "[omitted]".to_string(),
        LogPolicy::Redacted => "[REDACTED]".to_string(),
    }
}

/// Whether transitioning `key` from `current_value` to `target_value` weakens
/// or relaxes a privacy, security, plugin, AI, sharing, integrity, or graph
/// restriction.
///
/// Used to require explicit review/confirmation before relaxing restrictions
/// during resets or guarded writes.
pub fn is_relaxing_restriction(key: &str, current_value: &str, target_value: &str) -> bool {
    if current_value == target_value {
        return false;
    }

    let cur_bool = parse_bool(current_value);
    let tgt_bool = parse_bool(target_value);

    match key {
        // Turning OFF a protective restriction relaxes it:
        "ai.local_only"
        | "privacy.credential_selective_only"
        | "plugins.safe_mode"
        | "chat.review_before_send"
        | "sentinel.ai_scoring_enabled"
        | "sentinel.paste_classifier_enabled"
        | "sentinel.camera_enabled"
        | "sentinel.keyboard_enabled" => matches!((cur_bool, tgt_bool), (Some(true), Some(false))),

        // Turning ON external sharing, discovery, memory, persistent grants,
        // search history, or auto-sync relaxes a restriction:
        "ai.memory_enabled"
        | "ai.memory_proposals_enabled"
        | "privacy.profile_discoverable"
        | "privacy.profile_show_bio"
        | "privacy.profile_show_avatar"
        | "privacy.credential_sharing_enabled"
        | "privacy.credential_share_links_enabled"
        | "plugins.allow_persistent_grants"
        | "talent_index.consent"
        | "talent_index.sync"
        | "organisations.enabled"
        | "search.remember_recent"
        | "sync.auto" => matches!((cur_bool, tgt_bool), (Some(false), Some(true))),

        // Hiding my last seen protects it; showing it again relaxes that.
        "presence.hide_last_seen" => matches!((cur_bool, tgt_bool), (Some(true), Some(false))),
        // A wider audience, or a more precise last seen, relaxes a restriction:
        "presence.audience" => {
            let rank = |v: &str| match v {
                "nobody" => 0,
                "shared" => 1,
                _ => 2,
            };
            rank(target_value) > rank(current_value)
        }
        "presence.last_seen" => {
            let rank = |v: &str| match v {
                "recently" => 0,
                "roughly" => 1,
                _ => 2,
            };
            rank(target_value) > rank(current_value)
        }

        // Removing any stopped credential ID relaxes a sharing stop-list:
        "privacy.credential_stopped_ids" => {
            let cur_ids = parse_string_array(current_value);
            let tgt_ids = parse_string_array(target_value);
            cur_ids.iter().any(|id| !tgt_ids.contains(id))
        }

        // Changing non-empty skill graph visibility preferences requires review:
        "instructor.graph_prefs" => {
            let cur_non_empty = current_value.trim() != "{}" && !current_value.trim().is_empty();
            let tgt_non_empty = target_value.trim() != "{}" && !target_value.trim().is_empty();
            cur_non_empty || tgt_non_empty
        }

        _ => false,
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn parse_string_array(value: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(value).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn every_registered_key_has_explicit_policy() {
        let entries = registry::all_entries(&HashMap::new());
        assert!(!entries.is_empty());
        for entry in &entries {
            assert!(
                explicit_policy_for_key(entry.key).is_some(),
                "registered key `{}` is missing an explicit entry in settings::policy",
                entry.key
            );
        }
    }

    #[test]
    fn tour_and_tutoring_plans_are_local_and_managed_by_their_own_controls() {
        for key in ["ui.tour_seen", "tutoring.planned_sessions"] {
            let meta = registry::lookup(key).unwrap();
            let policy = policy_for_key(key);
            assert!(policy.ipc_mutable);
            assert_eq!(policy.raw_editor, RawEditorPolicy::Hidden);
            assert_eq!(policy.reset_policy, ResetPolicy::Forbidden);
            assert_eq!(meta.scope, registry::Scope::Device);
            assert!(backup_category_for_key(key).is_err());
            assert!(sync_category_for_key(key).is_none());
        }
        let key = "tutoring.planned_sessions";
        let meta = registry::lookup(key).unwrap();
        assert!(validate_value(key, meta, "[]"));
        assert!(!validate_value(key, meta, "{}"));
        assert!(!format_value_for_log(key, "personal notes").contains("personal notes"));
    }

    #[test]
    fn unclassified_keys_get_restrictive_defaults() {
        let p = policy_for_key("unknown.future_key");
        assert_eq!(p, RESTRICTIVE_DEFAULT_POLICY);
        assert_eq!(sync_category_for_key("unknown.future_key"), None);
        assert!(backup_category_for_key("unknown.future_key").is_err());
        assert_eq!(
            format_value_for_log("unknown.future_key", "secret123"),
            "[REDACTED]"
        );
    }

    #[test]
    fn workspaces_list_maps_to_learning_for_sync_and_backup() {
        assert_eq!(
            sync_category_for_key("workspaces.list"),
            Some(SyncCategoryId::Learning)
        );
        assert_eq!(
            backup_category_for_key("workspaces.list"),
            Ok(SyncCategoryId::Learning)
        );
    }

    #[test]
    fn instructor_graph_prefs_and_safeguards_are_forbidden_from_backup_and_bulk_reset() {
        let protected_keys = [
            "instructor.graph_prefs",
            "ai.local_only",
            "ai.memory_enabled",
            "ai.memory_proposals_enabled",
            "chat.review_before_send",
            "privacy.profile_discoverable",
            "privacy.profile_show_bio",
            "privacy.profile_show_avatar",
            "privacy.credential_sharing_enabled",
            "privacy.credential_share_links_enabled",
            "privacy.credential_selective_only",
            "privacy.credential_stopped_ids",
            "talent_index.consent",
            "talent_index.sync",
            "organisations.enabled",
            "credentials.status_host",
            "plugins.safe_mode",
            "plugins.allow_persistent_grants",
            "sentinel.ai_scoring_enabled",
            "sentinel.paste_classifier_enabled",
            "sentinel.camera_enabled",
            "sentinel.keyboard_enabled",
            "search.remember_recent",
        ];

        for key in protected_keys {
            assert!(
                backup_category_for_key(key).is_err(),
                "expected `{key}` to be forbidden from backup"
            );
            let policy = policy_for_key(key);
            assert_eq!(
                policy.reset_policy,
                ResetPolicy::Protected,
                "expected `{key}` to be protected from generic bulk reset"
            );
            assert_eq!(
                policy.raw_editor,
                RawEditorPolicy::DedicatedPanelOnly,
                "expected `{key}` to prevent raw editor bypass"
            );
        }
    }

    #[test]
    fn sync_policy_controls_stay_separate_from_sync_categories() {
        for key in [
            "sync.auto",
            "sync.categories",
            "sync.conflict_strategy",
            "sync.pending_conflicts",
            "sync.restored_local_hold",
        ] {
            assert_eq!(sync_category_for_key(key), None, "{key} must stay separate");
            assert!(
                backup_category_for_key(key).is_err(),
                "{key} must not back up"
            );
            assert!(
                policy_for_key(key).policy_control,
                "{key} must be marked policy_control"
            );
        }
    }

    #[test]
    fn benign_display_toggle_is_eligible_for_backup_while_grants_and_secrets_are_excluded() {
        assert_eq!(
            backup_category_for_key("organisations.show_revoked_grants"),
            Ok(SyncCategoryId::Privacy)
        );
        assert!(backup_category_for_key("cardano.chain_api_key").is_err());
        assert!(backup_category_for_key("plugins.allow_persistent_grants").is_err());
        assert!(backup_category_for_key("ui.sidebar_collapsed").is_err());
        assert!(backup_category_for_key("ui.window_geometry").is_err());
        assert!(backup_category_for_key("privacy.credential_disclosure_history").is_err());
    }

    #[test]
    fn secret_values_are_redacted_in_log_formatting() {
        assert_eq!(
            format_value_for_log("cardano.chain_api_key", "super-secret-token"),
            "[REDACTED]"
        );
        assert_eq!(
            format_value_for_log("custom.vault_password", "hunter2"),
            "[REDACTED]"
        );
        assert_eq!(format_value_for_log("ui.theme", "dark"), "dark");
    }

    #[test]
    fn relaxation_detection_catches_weakening_transitions() {
        assert!(is_relaxing_restriction("ai.local_only", "true", "false"));
        assert!(!is_relaxing_restriction("ai.local_only", "false", "true"));
        assert!(is_relaxing_restriction(
            "plugins.safe_mode",
            "true",
            "false"
        ));
        assert!(is_relaxing_restriction(
            "plugins.allow_persistent_grants",
            "false",
            "true"
        ));
        assert!(is_relaxing_restriction(
            "privacy.credential_sharing_enabled",
            "false",
            "true"
        ));
        assert!(is_relaxing_restriction(
            "privacy.credential_selective_only",
            "true",
            "false"
        ));
        assert!(is_relaxing_restriction(
            "privacy.credential_stopped_ids",
            "[\"cred-1\"]",
            "[]"
        ));
        assert!(!is_relaxing_restriction(
            "privacy.credential_stopped_ids",
            "[]",
            "[\"cred-1\"]"
        ));
        assert!(is_relaxing_restriction(
            "organisations.enabled",
            "false",
            "true"
        ));
        assert!(!is_relaxing_restriction(
            "organisations.enabled",
            "true",
            "false"
        ));
        assert!(is_relaxing_restriction(
            "instructor.graph_prefs",
            "{\"s1\":{\"public\":false}}",
            "{}"
        ));
    }

    #[test]
    fn validation_enforces_ranges_time_and_json_shapes() {
        let vol = registry::lookup("video.default_volume").unwrap();
        assert!(validate_value("video.default_volume", vol, "0.5"));
        assert!(!validate_value("video.default_volume", vol, "1.5"));
        assert!(!validate_value("video.default_volume", vol, "NaN"));

        let qh = registry::lookup("notifications.quiet_hours_start").unwrap();
        assert!(validate_value(
            "notifications.quiet_hours_start",
            qh,
            "22:00"
        ));
        assert!(!validate_value(
            "notifications.quiet_hours_start",
            qh,
            "25:99"
        ));

        let favs = registry::lookup("settings.favorites").unwrap();
        assert!(validate_value("settings.favorites", favs, "[\"ui.theme\"]"));
        assert!(!validate_value(
            "settings.favorites",
            favs,
            "{\"not\":\"array\"}"
        ));
    }
}
