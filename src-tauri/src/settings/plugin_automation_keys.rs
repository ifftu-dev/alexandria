//! Standalone Track 15 setting key declarations for plugin safe mode,
//! permission posture, dashboard widget configuration, and role-scoped
//! automation rules.
//!
//! Integration point: register these constants in
//! `src-tauri/src/settings/registry.rs` (`keys`, `all_entries!`, and
//! `lookup_meta!`) when combining Track 15 with the shared settings registry.

use crate::settings::registry::{JsonSetting, Scope, SettingKey};

/// Device-local plugin safe mode. When enabled, community (non-builtin)
/// plugins are blocked from mounting and new capability grants are refused.
pub const PLUGINS_SAFE_MODE: SettingKey<bool> = SettingKey {
    key: "plugins.safe_mode",
    scope: Scope::Device,
    category: "Plugins",
    label: "Plugin safe mode",
    description: "Pause community plugins on this device while keeping built-in learning activities available.",
    allowed_values: None,
    default: || false,
};

/// Whether plugins may persist 'always' capability grants across sessions.
/// When false, runtime capability grants stay limited to the current session or once.
pub const PLUGINS_ALLOW_PERSISTENT_GRANTS: SettingKey<bool> = SettingKey {
    key: "plugins.allow_persistent_grants",
    scope: Scope::Sync,
    category: "Plugins",
    label: "Allow persistent plugin permissions",
    description: "Allow plugins to remember 'Always allow' capability grants between sessions.",
    allowed_values: None,
    default: || true,
};

/// Per-profile dashboard widget configuration (enabled state, order, and
/// per-widget options). Layout rendering remains owned by the dashboard track.
pub const DASHBOARD_WIDGET_CONFIG: SettingKey<JsonSetting> = SettingKey {
    key: "dashboard.widget_config",
    scope: Scope::Sync,
    category: "Dashboard",
    label: "Dashboard widget configuration",
    description: "Per-profile widget visibility, ordering, and display options.",
    allowed_values: None,
    default: || JsonSetting(serde_json::json!({})),
};

/// Per-profile role-scoped When / If / Then automation rules.
pub const AUTOMATION_RULES: SettingKey<JsonSetting> = SettingKey {
    key: "automation.rules",
    scope: Scope::Sync,
    category: "Automation",
    label: "Automation rules",
    description: "Role-scoped When / If / Then rules for local private reminders and reviewed message drafts.",
    allowed_values: None,
    default: || JsonSetting(serde_json::json!([])),
};

/// Device-local private reminders produced automatically by local automation rules.
pub const AUTOMATION_REMINDERS: SettingKey<JsonSetting> = SettingKey {
    key: "automation.reminders",
    scope: Scope::Device,
    category: "Automation",
    label: "Local automation reminders",
    description: "Private reminders created automatically on this device by your automation rules.",
    allowed_values: None,
    default: || JsonSetting(serde_json::json!([])),
};

/// Device-local review queue for external message drafts created by automation rules.
/// External messaging always requires explicit human review before sending.
pub const AUTOMATION_REVIEW_QUEUE: SettingKey<JsonSetting> = SettingKey {
    key: "automation.review_queue",
    scope: Scope::Device,
    category: "Automation",
    label: "Automation message review queue",
    description: "Draft external messages waiting for explicit review before sending.",
    allowed_values: None,
    default: || JsonSetting(serde_json::json!([])),
};

/// Bounded device-local record of consumed automation dedupe keys (no message
/// body, subject, or reminder text is stored). Prevents dismissed reminders or
/// discarded review drafts from reappearing on subsequent ticks or relaunch.
pub const AUTOMATION_CONSUMED_KEYS: SettingKey<JsonSetting> = SettingKey {
    key: "automation.consumed_keys",
    scope: Scope::Device,
    category: "Automation",
    label: "Consumed automation slots",
    description: "Bounded device-local list of handled automation event keys to prevent duplicate triggers after dismissal.",
    allowed_values: None,
    default: || JsonSetting(serde_json::json!([])),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::registry::SettingValue;

    #[test]
    fn standalone_keys_have_expected_scopes_and_defaults() {
        assert_eq!(PLUGINS_SAFE_MODE.key, "plugins.safe_mode");
        assert_eq!(PLUGINS_SAFE_MODE.scope, Scope::Device);
        assert!(!(PLUGINS_SAFE_MODE.default)());

        assert_eq!(
            PLUGINS_ALLOW_PERSISTENT_GRANTS.key,
            "plugins.allow_persistent_grants"
        );
        assert_eq!(PLUGINS_ALLOW_PERSISTENT_GRANTS.scope, Scope::Sync);
        assert!((PLUGINS_ALLOW_PERSISTENT_GRANTS.default)());

        assert_eq!(DASHBOARD_WIDGET_CONFIG.key, "dashboard.widget_config");
        assert_eq!(DASHBOARD_WIDGET_CONFIG.scope, Scope::Sync);
        assert_eq!(
            (DASHBOARD_WIDGET_CONFIG.default)().to_setting_string(),
            "{}"
        );

        assert_eq!(AUTOMATION_RULES.key, "automation.rules");
        assert_eq!(AUTOMATION_RULES.scope, Scope::Sync);
        assert_eq!((AUTOMATION_RULES.default)().to_setting_string(), "[]");

        assert_eq!(AUTOMATION_REMINDERS.key, "automation.reminders");
        assert_eq!(AUTOMATION_REMINDERS.scope, Scope::Device);
        assert_eq!((AUTOMATION_REMINDERS.default)().to_setting_string(), "[]");

        assert_eq!(AUTOMATION_REVIEW_QUEUE.key, "automation.review_queue");
        assert_eq!(AUTOMATION_REVIEW_QUEUE.scope, Scope::Device);
        assert_eq!(
            (AUTOMATION_REVIEW_QUEUE.default)().to_setting_string(),
            "[]"
        );

        assert_eq!(AUTOMATION_CONSUMED_KEYS.key, "automation.consumed_keys");
        assert_eq!(AUTOMATION_CONSUMED_KEYS.scope, Scope::Device);
        assert_eq!(
            (AUTOMATION_CONSUMED_KEYS.default)().to_setting_string(),
            "[]"
        );
    }
}
