//! Typed registry of every user setting.
//!
//! Add a new setting in [`keys`] below. The registry drives the
//! settings panel UI, the typed accessors, and the sync filter.

use serde::{Deserialize, Serialize};

/// Whether a setting propagates to the user's other devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Replicated across every device of the same user (LWW on `updated_at`).
    Sync,
    /// Stays on this device only.
    Device,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Sync => "sync",
            Scope::Device => "device",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "device" => Scope::Device,
            _ => Scope::Sync,
        }
    }
}

/// Settings value that can round-trip through a TEXT column.
///
/// All variants serialize to a single string for storage. The
/// `kind()` discriminator drives the picker UI on the frontend
/// (toggle / textbox / number stepper / JSON editor).
pub trait SettingValue: Sized + Clone {
    fn to_setting_string(&self) -> String;
    fn from_setting_string(s: &str) -> Option<Self>;
    /// One of: `"bool"`, `"int"`, `"float"`, `"string"`, `"json"`.
    fn kind() -> &'static str;
}

impl SettingValue for bool {
    fn to_setting_string(&self) -> String {
        if *self {
            "true".into()
        } else {
            "false".into()
        }
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        match s {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }
    fn kind() -> &'static str {
        "bool"
    }
}

impl SettingValue for i64 {
    fn to_setting_string(&self) -> String {
        self.to_string()
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        s.parse().ok()
    }
    fn kind() -> &'static str {
        "int"
    }
}

impl SettingValue for u64 {
    fn to_setting_string(&self) -> String {
        self.to_string()
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        s.parse().ok()
    }
    fn kind() -> &'static str {
        "int"
    }
}

impl SettingValue for f64 {
    fn to_setting_string(&self) -> String {
        self.to_string()
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        s.parse().ok()
    }
    fn kind() -> &'static str {
        "float"
    }
}

impl SettingValue for String {
    fn to_setting_string(&self) -> String {
        self.clone()
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        Some(s.to_string())
    }
    fn kind() -> &'static str {
        "string"
    }
}

/// JSON-typed setting backed by `serde_json::Value`. Useful for
/// keyboard-shortcut maps, omni-search recents, etc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonSetting(pub serde_json::Value);

impl SettingValue for JsonSetting {
    fn to_setting_string(&self) -> String {
        self.0.to_string()
    }
    fn from_setting_string(s: &str) -> Option<Self> {
        serde_json::from_str(s).ok().map(JsonSetting)
    }
    fn kind() -> &'static str {
        "json"
    }
}

/// Compile-time declaration for one setting key.
///
/// Generic over the runtime value type. Listed centrally in
/// [`keys`] so the registry can be walked at startup.
#[derive(Debug, Clone, Copy)]
pub struct SettingKey<T: SettingValue + 'static> {
    pub key: &'static str,
    pub scope: Scope,
    pub category: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// The closed set of string values the key accepts, if it has one.
    /// Local writes and inbound sync rows outside it are refused.
    pub allowed_values: Option<&'static [&'static str]>,
    /// Function pointer to the default value — closures cannot be
    /// stored in `const`s.
    pub default: fn() -> T,
}

/// Type-erased view of a [`SettingKey`] for runtime enumeration.
#[derive(Debug, Clone, Serialize)]
pub struct SettingEntry {
    pub key: &'static str,
    pub scope: Scope,
    pub category: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// `"bool" | "int" | "float" | "string" | "json"`.
    pub kind: &'static str,
    /// Default value, already string-encoded for the wire.
    pub default_value: String,
    /// Currently-effective value (the user's override if present,
    /// otherwise `default_value`).
    pub current_value: String,
    /// `true` if the row is absent from `app_settings` and the user
    /// is still seeing the registry default.
    pub is_default: bool,
    /// Central typed policy metadata for this key.
    pub policy: super::policy::SettingPolicyView,
}

/// The workspaces picked while setting up, which a profile may write before its
/// guardian has activated it. For deciding that only: nothing outside this
/// module reads the setting.
pub(crate) const WORKSPACES_KEY: &str = keys::WORKSPACE_ADDED.key;

/// Every setting the app supports. Adding a new line here is the
/// only step required to expose a new user-tunable preference.
pub mod keys {
    use super::{JsonSetting, Scope, SettingKey};

    // ── UI / appearance ────────────────────────────────────────
    pub const GUARDIAN_START_SCREEN: SettingKey<String> = SettingKey {
        key: "guardian.start_screen",
        scope: Scope::Sync,
        allowed_values: Some(&["notebooks", "planner"]),
        category: "Guardian",
        label: "Guardian start screen",
        description: "Open the notebooks or the week planner.",
        default: || "notebooks".into(),
    };
    pub const GUARDIAN_HIGH_CONTRAST: SettingKey<bool> = SettingKey {
        key: "guardian.high_contrast",
        scope: Scope::Device,
        allowed_values: None,
        category: "Guardian",
        label: "High contrast notebooks",
        description: "Use stronger outlines and chart patterns on this device.",
        default: || false,
    };

    pub const UI_THEME: SettingKey<String> = SettingKey {
        key: "ui.theme",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Appearance",
        label: "Theme",
        description: "Light, dark, or follow the operating system.",
        default: || "system".to_string(),
    };

    pub const UI_MOTION: SettingKey<String> = SettingKey {
        key: "ui.motion",
        scope: Scope::Device,
        allowed_values: None,
        category: "Appearance",
        label: "Motion",
        description: "System, reduced or off. System follows the operating system's \
                      reduce-motion preference. A local copy applies before unlock.",
        default: || "system".to_string(),
    };

    pub const UI_HAPTICS: SettingKey<bool> = SettingKey {
        key: "ui.haptics",
        scope: Scope::Device,
        allowed_values: None,
        category: "Appearance",
        label: "Haptics",
        description: "A light tap on lesson completion and tab changes, on phones only. \
                      Independent of the motion level; the phone's own haptics setting \
                      still applies.",
        default: || true,
    };

    pub const UI_SIDEBAR_COLLAPSED: SettingKey<bool> = SettingKey {
        key: "ui.sidebar_collapsed",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Appearance",
        label: "Collapse navigation sidebar",
        description: "When enabled, the main sidebar starts collapsed on launch.",
        default: || false,
    };

    pub const UI_SKILL_GRAPH_VIEW: SettingKey<String> = SettingKey {
        key: "ui.skill_graph_view",
        scope: Scope::Sync,
        allowed_values: Some(&["simple", "detailed"]),
        category: "Appearance",
        label: "Skill graph view",
        description: "Simple or detailed. The skills page opens in the last view you chose.",
        default: || "simple".to_string(),
    };

    pub const UI_SKILL_GRAPH_EXPANDED_VIEW: SettingKey<String> = SettingKey {
        key: "ui.skill_graph_expanded_view",
        scope: Scope::Sync,
        allowed_values: Some(&["simple", "detailed"]),
        category: "Appearance",
        label: "Expanded skill graph view",
        description: "Simple or detailed. The graph expanded from the sidebar opens \
                      in the last view you chose there.",
        default: || "simple".to_string(),
    };

    pub const UI_HOME_CARD_LAYOUT: SettingKey<String> = SettingKey {
        key: "ui.home_card_layout",
        scope: Scope::Sync,
        allowed_values: Some(&["row", "stacked"]),
        category: "Appearance",
        label: "Phone card layout",
        description: "Row (side by side, scrolling sideways) or stacked (full-width \
                      cards). Applies to the course and tutorial cards on Home on a \
                      phone; desktop keeps its grid.",
        default: || "row".to_string(),
    };

    pub const UI_HOME_CARD_LAYOUT_DESKTOP: SettingKey<String> = SettingKey {
        key: "ui.home_card_layout_desktop",
        scope: Scope::Sync,
        allowed_values: UI_HOME_CARD_LAYOUT.allowed_values,
        category: "Appearance",
        label: "Desktop Home card layout",
        description: "Row or stacked course and tutorial cards in narrow desktop windows.",
        default: || "row".to_string(),
    };

    pub const UI_HOME_CARD_LAYOUT_MOBILE: SettingKey<String> = SettingKey {
        key: "ui.home_card_layout_mobile",
        scope: Scope::Sync,
        allowed_values: UI_HOME_CARD_LAYOUT.allowed_values,
        category: "Appearance",
        label: "Mobile Home card layout",
        description: "Row or stacked course and tutorial cards on your mobile devices.",
        default: || "row".to_string(),
    };

    pub const UI_COVER_PROGRESS_COLOR: SettingKey<String> = SettingKey {
        key: "ui.cover_progress_color",
        scope: Scope::Sync,
        allowed_values: Some(&["gold", "accent"]),
        category: "Appearance",
        label: "Progress bar colour",
        description: "Gold, matching the course covers, or the app's accent colour, \
                      for the progress bar along a course or tutorial cover.",
        default: || "gold".to_string(),
    };

    pub const UI_CHAT_ENTRY: SettingKey<String> = SettingKey {
        key: "ui.chat_entry",
        scope: Scope::Sync,
        allowed_values: Some(&["tab", "search", "floating", "hidden"]),
        category: "Appearance",
        label: "Where Ask opens on a phone",
        description: "A raised Ask tab in the middle of the tab bar, inside search, a \
                      floating button, or hidden. Hidden also removes the chat button \
                      on desktop.",
        default: || "tab".to_string(),
    };

    // Which workspaces this device shows. They choose what is on screen and
    // never what a person may do, so nothing outside settings reads them.
    pub const WORKSPACE_ADDED: SettingKey<JsonSetting> = SettingKey {
        key: "workspace.added",
        scope: Scope::Device,
        allowed_values: None,
        category: "Workspaces",
        label: "Added workspaces",
        description: "Workspaces added on this device besides Learn, in the order they were added.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const WORKSPACE_CURRENT: SettingKey<String> = SettingKey {
        key: "workspace.current",
        scope: Scope::Device,
        allowed_values: None,
        category: "Workspaces",
        label: "Current workspace",
        description: "The workspace this device was last in.",
        default: || "learn".to_string(),
    };

    pub const WORKSPACE_OFFERS_DECLINED: SettingKey<JsonSetting> = SettingKey {
        key: "workspace.offers_declined",
        scope: Scope::Device,
        allowed_values: None,
        category: "Workspaces",
        label: "Declined workspace offers",
        description: "Workspaces this device no longer offers to add.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const WORKSPACE_ACCENTS: SettingKey<JsonSetting> = SettingKey {
        key: "workspace.accents",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Workspaces",
        label: "Workspace highlights",
        description: "Highlight chosen for each workspace. Learn uses the accent colour.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const UI_SIDEBAR_SECTIONS: SettingKey<JsonSetting> = SettingKey {
        key: "ui.sidebar_sections",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Appearance",
        label: "Sidebar section expand state",
        description: "Which sidebar sections (tutoring, classrooms, ...) are expanded.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const UI_ACCENT: SettingKey<String> = SettingKey {
        key: "ui.accent",
        scope: Scope::Sync,
        allowed_values: Some(&[
            "indigo", "emerald", "amber", "teal", "rose", "sky", "violet", "lime", "magenta",
            "electric", "orange", "black",
        ]),
        category: "Appearance",
        label: "Accent colour",
        description: "Primary accent palette used for interactive highlights and focus rings.",
        default: || "indigo".to_string(),
    };

    pub const UI_DENSITY: SettingKey<String> = SettingKey {
        key: "ui.density",
        scope: Scope::Device,
        allowed_values: Some(&["compact", "comfortable", "spacious"]),
        category: "Appearance",
        label: "Interface density",
        description: "Controls spacing and card padding on this device.",
        default: || "comfortable".to_string(),
    };

    pub const UI_DARK_DEPTH: SettingKey<String> = SettingKey {
        key: "ui.dark_depth",
        scope: Scope::Device,
        allowed_values: Some(&["pitch", "black"]),
        category: "Appearance",
        label: "Dark style",
        description:
            "Pitch keeps cards near-black; Full black puts everything on black, on this device.",
        default: || "pitch".to_string(),
    };

    pub const UI_FONT_SCALE: SettingKey<String> = SettingKey {
        key: "ui.font_scale",
        scope: Scope::Device,
        allowed_values: Some(&["sm", "md", "lg", "xl"]),
        category: "Appearance",
        label: "Text size",
        description: "Adjusts interface text scale on this device.",
        default: || "md".to_string(),
    };

    pub const UI_HIGH_CONTRAST: SettingKey<bool> = SettingKey {
        key: "ui.high_contrast",
        scope: Scope::Device,
        allowed_values: None,
        category: "Appearance",
        label: "High contrast",
        description: "Strengthens borders, focus outlines, and text contrast on this device.",
        default: || false,
    };

    pub const UI_REDUCE_TRANSPARENCY: SettingKey<bool> = SettingKey {
        key: "ui.reduce_transparency",
        scope: Scope::Device,
        allowed_values: None,
        category: "Appearance",
        label: "Reduce transparency",
        description:
            "Replaces translucent overlays and blur effects with solid surfaces on this device.",
        default: || false,
    };

    // ── Settings hub ───────────────────────────────────────────
    pub const SETTINGS_FAVORITES: SettingKey<JsonSetting> = SettingKey {
        key: "settings.favorites",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Settings",
        label: "Favorite settings",
        description: "Pinned setting keys and section ids for quick access.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const SETTINGS_VIEW_TIER: SettingKey<String> = SettingKey {
        key: "settings.view_tier",
        scope: Scope::Device,
        allowed_values: Some(&["essentials", "advanced", "all"]),
        category: "Settings",
        label: "Settings detail level",
        description:
            "Whether Settings defaults to Essentials, Advanced, or All settings on this device.",
        default: || "essentials".to_string(),
    };

    // ── Home customization ──────────────────────────────────────
    pub const HOME_SECTION_ORDER_DESKTOP: SettingKey<JsonSetting> = SettingKey {
        key: "home.section_order_desktop",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Dashboard",
        label: "Desktop Home section order",
        description: "Order of Home sections on your desktop devices.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const DASHBOARD_WIDGET_CONFIG_DESKTOP: SettingKey<JsonSetting> = SettingKey {
        key: "dashboard.widget_config_desktop",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Dashboard",
        label: "Desktop Home widgets",
        description: "Widget visibility, order, and options on your desktop devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const HOME_SECTION_ORDER_MOBILE: SettingKey<JsonSetting> = SettingKey {
        key: "home.section_order_mobile",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Dashboard",
        label: "Mobile Home section order",
        description: "Order of Home sections on your mobile devices.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const DASHBOARD_WIDGET_CONFIG_MOBILE: SettingKey<JsonSetting> = SettingKey {
        key: "dashboard.widget_config_mobile",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Dashboard",
        label: "Mobile Home widgets",
        description: "Widget visibility, order, and options on your mobile devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    // ── Navigation ───────────────────────────────────────────────
    pub const NAV_MOBILE_TABS: SettingKey<JsonSetting> = SettingKey {
        key: "nav.mobile_tabs",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Navigation",
        label: "Mobile tab bar layout",
        description:
            "Per-workspace mobile bottom tabs (3-5 tabs, More always last) on your mobile devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const NAV_DESKTOP_LAYOUT: SettingKey<JsonSetting> = SettingKey {
        key: "nav.desktop_layout",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Navigation",
        label: "Desktop sidebar layout",
        description:
            "Per-workspace desktop sidebar item order and hidden items on your desktop devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const NAV_TOPBAR_PINNED: SettingKey<JsonSetting> = SettingKey {
        key: "nav.topbar_pinned",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Navigation",
        label: "Pinned top bar shortcuts",
        description:
            "Per-workspace shortcuts pinned to the desktop top bar on your desktop devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const NAV_START_PAGES_DESKTOP: SettingKey<JsonSetting> = SettingKey {
        key: "nav.start_pages_desktop",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Navigation",
        label: "Desktop start pages",
        description: "Where each workspace opens on your desktop devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const NAV_START_PAGES_MOBILE: SettingKey<JsonSetting> = SettingKey {
        key: "nav.start_pages_mobile",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Navigation",
        label: "Mobile start pages",
        description: "Where each workspace opens on your mobile devices.",
        default: || JsonSetting(serde_json::json!({})),
    };

    // ── Home dashboard ────────────────────────────
    // ── Role-scoped preferences (Instructor / Classrooms / Guardian / Organisations) ──
    pub const INSTRUCTOR_DASHBOARD_DENSITY: SettingKey<String> = SettingKey {
        key: "instructor.dashboard_density",
        scope: Scope::Sync,
        allowed_values: Some(&["comfortable", "compact"]),
        category: "Instructor",
        label: "Instructor dashboard row density",
        description: "Comfortable or compact table spacing on the instructor dashboard.",
        default: || "comfortable".to_string(),
    };

    pub const INSTRUCTOR_DASHBOARD_SORT: SettingKey<String> = SettingKey {
        key: "instructor.dashboard_sort",
        scope: Scope::Sync,
        allowed_values: Some(&["recent_activity", "pending_reviews", "enrollments", "title"]),
        category: "Instructor",
        label: "Instructor dashboard default sort",
        description:
            "Default sort order for the course overview table on the instructor dashboard.",
        default: || "recent_activity".to_string(),
    };

    pub const INSTRUCTOR_DASHBOARD_SHOW_DRAFTS: SettingKey<bool> = SettingKey {
        key: "instructor.dashboard_show_drafts",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Instructor",
        label: "Show draft courses on instructor dashboard",
        description:
            "Include unpublished drafts alongside published courses on the instructor dashboard.",
        default: || true,
    };

    pub const CLASSROOMS_DEFAULT_CHANNEL_TYPE: SettingKey<String> = SettingKey {
        key: "classrooms.default_channel_type",
        scope: Scope::Sync,
        allowed_values: Some(&["text", "announcement"]),
        category: "Classrooms",
        label: "Default new channel type",
        description: "Preferred channel type pre-selected when creating a classroom channel.",
        default: || "text".to_string(),
    };

    pub const CLASSROOMS_MEMBER_PANEL_DEFAULT: SettingKey<bool> = SettingKey {
        key: "classrooms.member_panel_default",
        scope: Scope::Device,
        allowed_values: None,
        category: "Classrooms",
        label: "Show classroom member panel by default",
        description:
            "Keep the desktop member sidebar open when entering a classroom on this device.",
        default: || true,
    };

    pub const CLASSROOMS_OVERRIDES: SettingKey<JsonSetting> = SettingKey {
        key: "classrooms.classroom_overrides",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Classrooms",
        label: "Per-classroom personal overrides",
        description: "Personal per-classroom display preferences (pinned, compact messages, default channel type) keyed by classroom id.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const GUARDIAN_CHILD_VIEW_OVERRIDES: SettingKey<JsonSetting> = SettingKey {
        key: "guardian.child_view_overrides",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Guardian",
        label: "Per-child guardian viewing overrides",
        description:
            "Guardian-side per-child viewing preferences (default tab) keyed by guardian link id.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const ORGANISATIONS_SHOW_REVOKED_GRANTS: SettingKey<bool> = SettingKey {
        key: "organisations.show_revoked_grants",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Organisations",
        label: "Expand revoked access grants by default",
        description: "Keep the list of stopped or withdrawn organisation grants expanded in Organisations access.",
        default: || false,
    };

    // ── Learning personalization (reader, focus, planner, revision, analytics) ──
    pub const LEARNING_READER_FONT_SCALE: SettingKey<String> = SettingKey {
        key: "learning.reader_font_scale",
        scope: Scope::Sync,
        allowed_values: Some(&["compact", "default", "large", "xlarge"]),
        category: "Learning",
        label: "Reader text size",
        description: "Text size inside reading lessons: compact, default, large, or xlarge.",
        default: || "default".to_string(),
    };

    pub const LEARNING_READER_LINE_HEIGHT: SettingKey<String> = SettingKey {
        key: "learning.reader_line_height",
        scope: Scope::Sync,
        allowed_values: Some(&["tight", "comfortable", "relaxed"]),
        category: "Learning",
        label: "Reader line spacing",
        description: "Line height inside reading lessons: tight, comfortable, or relaxed.",
        default: || "comfortable".to_string(),
    };

    pub const LEARNING_READER_MEASURE: SettingKey<String> = SettingKey {
        key: "learning.reader_measure",
        scope: Scope::Sync,
        allowed_values: Some(&["narrow", "medium", "wide"]),
        category: "Learning",
        label: "Reader line width",
        description: "Maximum line measure for reading lessons: narrow, medium, or wide.",
        default: || "medium".to_string(),
    };

    pub const LEARNING_READER_FONT_FAMILY: SettingKey<String> = SettingKey {
        key: "learning.reader_font_family",
        scope: Scope::Sync,
        allowed_values: Some(&["sans", "serif", "mono"]),
        category: "Learning",
        label: "Reader typeface",
        description: "Preferred reading font family: sans, serif, or mono.",
        default: || "sans".to_string(),
    };

    pub const LEARNING_FOCUS_MODE: SettingKey<bool> = SettingKey {
        key: "learning.focus_mode",
        scope: Scope::Device,
        allowed_values: None,
        category: "Learning",
        label: "Course player focus mode",
        description:
            "Hide the chapter sidebar and secondary header chrome while studying on this device.",
        default: || false,
    };

    pub const LEARNING_FOCUS_AUTO_HIDE_CHROME: SettingKey<bool> = SettingKey {
        key: "learning.focus_auto_hide_chrome",
        scope: Scope::Device,
        allowed_values: None,
        category: "Learning",
        label: "Auto-hide reading bars",
        description:
            "Hide the mobile player header and footer when scrolling down a reading lesson.",
        default: || true,
    };

    pub const LEARNING_FOCUS_DIM_DISTRACTIONS: SettingKey<bool> = SettingKey {
        key: "learning.focus_dim_distractions",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Dim secondary controls",
        description: "Soften surrounding player controls until hovered or focused.",
        default: || false,
    };

    pub const LEARNING_FOCUS_SESSION_MINUTES: SettingKey<i64> = SettingKey {
        key: "learning.focus_session_minutes",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Focus session length",
        description: "Default study focus timer length in minutes (15, 25, 45, or 60).",
        default: || 25,
    };

    pub const LEARNING_PLANNER_DAILY_GOAL_MINUTES: SettingKey<i64> = SettingKey {
        key: "learning.planner_daily_goal_minutes",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Daily study goal (minutes)",
        description: "Target study minutes per planned study day.",
        default: || 30,
    };

    pub const LEARNING_PLANNER_STUDY_DAYS: SettingKey<JsonSetting> = SettingKey {
        key: "learning.planner_study_days",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Planned study days",
        description: "JSON array of weekday codes (mon..sun) included in the weekly study plan.",
        default: || JsonSetting(serde_json::json!(["mon", "tue", "wed", "thu", "fri"])),
    };

    pub const LEARNING_PLANNER_PACE: SettingKey<String> = SettingKey {
        key: "learning.planner_pace",
        scope: Scope::Sync,
        allowed_values: Some(&["steady", "balanced", "intensive"]),
        category: "Learning",
        label: "Study pace",
        description: "Scheduling pace across active courses: steady, balanced, or intensive.",
        default: || "balanced".to_string(),
    };

    pub const LEARNING_REVISION_CADENCE: SettingKey<String> = SettingKey {
        key: "learning.revision_cadence",
        scope: Scope::Sync,
        allowed_values: Some(&["daily", "every_two_days", "weekly"]),
        category: "Learning",
        label: "Revision cadence",
        description: "How often revision sessions surface due recall questions and review lessons.",
        default: || "daily".to_string(),
    };

    pub const LEARNING_REVISION_DAILY_LIMIT: SettingKey<i64> = SettingKey {
        key: "learning.revision_daily_limit",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Daily revision limit",
        description: "Maximum revision items queued per study session (5, 10, 15, or 20).",
        default: || 10,
    };

    pub const LEARNING_REVISION_AUTO_PROMPT: SettingKey<bool> = SettingKey {
        key: "learning.revision_auto_prompt",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Prompt revision automatically",
        description: "Highlight due recall questions and low-score lessons in the notebook.",
        default: || true,
    };

    pub const LEARNING_ANALYTICS_WINDOW_DAYS: SettingKey<i64> = SettingKey {
        key: "learning.analytics_window_days",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Analytics window (days)",
        description: "Time window for learning analytics summaries: 7, 30, or 90 days.",
        default: || 30,
    };

    pub const LEARNING_ANALYTICS_SHOW_PACE: SettingKey<bool> = SettingKey {
        key: "learning.analytics_show_pace",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Show pace forecast",
        description: "Display study pace progress and completion forecast in learning analytics.",
        default: || true,
    };

    pub const LEARNING_ANALYTICS_SHOW_RETENTION: SettingKey<bool> = SettingKey {
        key: "learning.analytics_show_retention",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Learning",
        label: "Show mastery and retention",
        description: "Display quiz mastery and revision retention breakdown in learning analytics.",
        default: || true,
    };

    // ── Input ──────────────────────────────────────────────────
    pub const UI_KEYBOARD_SHORTCUTS: SettingKey<JsonSetting> = SettingKey {
        key: "input.keyboard_shortcuts",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Input",
        label: "Custom keyboard shortcuts",
        description: "User-overridden bindings, keyed by action id.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const INPUT_TOUCH_GESTURES_ENABLED: SettingKey<bool> = SettingKey {
        key: "input.touch_gestures_enabled",
        scope: Scope::Device,
        allowed_values: None,
        category: "Input",
        label: "Touch gesture shortcuts",
        description:
            "Enable opt-in two-finger touch gesture shortcuts on this device for safe navigation actions.",
        default: || false,
    };

    pub const INPUT_TOUCH_GESTURE_BINDINGS: SettingKey<JsonSetting> = SettingKey {
        key: "input.touch_gesture_bindings",
        scope: Scope::Device,
        allowed_values: None,
        category: "Input",
        label: "Touch gesture bindings",
        description:
            "Per-device mapping from two-finger touch gestures to safe navigation actions.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const TUTORING_PLANNED_SESSIONS: SettingKey<JsonSetting> = SettingKey {
        key: "tutoring.planned_sessions",
        scope: Scope::Device,
        allowed_values: None,
        category: "Tutoring",
        label: "Planned tutoring sessions",
        description: "Private session plans for this profile on this device.",
        default: || JsonSetting(serde_json::json!([])),
    };

    pub const UI_TOUR_SEEN: SettingKey<JsonSetting> = SettingKey {
        key: "ui.tour_seen",
        scope: Scope::Device,
        allowed_values: None,
        category: "Interface",
        label: "Guided tours seen",
        description: "Which first-run guides (the tour of each mode, the Sentinel introduction) \
                      this profile has finished or dismissed on this device.",
        default: || JsonSetting(serde_json::json!([])),
    };

    /// Whether the learner has seen and kept the recovery phrase on this
    /// device: confirmed at onboarding, restored from it, or shown it in
    /// Settings. Applying to an opening needs it.
    pub const SECURITY_RECOVERY_PHRASE_BACKED_UP: SettingKey<bool> = SettingKey {
        key: "security.recovery_phrase_backed_up",
        scope: Scope::Device,
        allowed_values: None,
        category: "Security",
        label: "Recovery phrase backed up",
        description: "Whether this profile's recovery phrase was written down or used to restore \
                      it on this device.",
        default: || false,
    };

    // ── Search ─────────────────────────────────────────────────
    pub const UI_SEARCH_PACK_OFFER_SEEN: SettingKey<bool> = SettingKey {
        key: "ui.search_pack_offer_seen",
        scope: Scope::Device,
        allowed_values: None,
        category: "Search",
        label: "On-device search pack offered",
        description: "Whether this profile has seen the search pack offer on this device.",
        default: || false,
    };

    /// Whether the search palette remembers recent searches and opened items
    /// on this device. Device-scoped: search history never leaves the device,
    /// and turning this off clears the `search_history` table in the same
    /// backend action.
    pub const SEARCH_REMEMBER_RECENT: SettingKey<bool> = SettingKey {
        key: "search.remember_recent",
        scope: Scope::Device,
        allowed_values: None,
        category: "Privacy",
        label: "Remember recent searches",
        description: "Keep recent searches and opened items on this device only. Turning this off clears what is saved.",
        default: || true,
    };

    // ── Online status (presence dots) ──────────────────────────
    /// Who sees my dot. A supervised account sends under its guardians'
    /// rules instead (`crate::presence::effective_policy`).
    pub const PRESENCE_AUDIENCE: SettingKey<String> = SettingKey {
        key: "presence.audience",
        scope: Scope::Sync,
        allowed_values: Some(&["everyone", "shared", "nobody"]),
        category: "Privacy",
        label: "Who sees my dot",
        description: "Everyone, people I share with (classmates, teachers, family), or nobody.",
        default: || "shared".into(),
    };

    /// How precisely my last seen shows to the people who see my dot.
    pub const PRESENCE_LAST_SEEN: SettingKey<String> = SettingKey {
        key: "presence.last_seen",
        scope: Scope::Sync,
        allowed_values: Some(&["roughly", "recently", "exact"]),
        category: "Privacy",
        label: "How my last seen shows",
        description: "Roughly, just \"recently\", or the exact time.",
        default: || "roughly".into(),
    };

    /// Hide my last seen. It works both ways: I stop seeing other people's.
    pub const PRESENCE_HIDE_LAST_SEEN: SettingKey<bool> = SettingKey {
        key: "presence.hide_last_seen",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Hide my last seen",
        description: "My green dot still shows. I stop seeing when others were last here.",
        default: || false,
    };

    /// Where I see other people's dots.
    pub const PRESENCE_SHOW_IN: SettingKey<JsonSetting> = SettingKey {
        key: "presence.show_in",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Show other people's dots in",
        description: "The places that show other people's online dots.",
        default: || {
            JsonSetting(serde_json::json!([
                "members", "chat", "tutoring", "team", "guardian"
            ]))
        },
    };

    /// A guardian with several children sets one online status choice for
    /// all of them.
    pub const PRESENCE_CHILDREN_SAME: SettingKey<bool> = SettingKey {
        key: "presence.children_same",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Guardian",
        label: "Same online status choices for all children",
        description: "One choice for every child, or one for each.",
        default: || true,
    };

    // ── Sentinel (integrity ML) ────────────────────────────────
    pub const SENTINEL_AI_SCORING: SettingKey<bool> = SettingKey {
        key: "sentinel.ai_scoring_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Integrity",
        label: "Enable Sentinel AI scoring",
        description: "Run the per-user keystroke + mouse models during sessions.",
        default: || true,
    };

    pub const SENTINEL_PASTE_CLASSIFIER: SettingKey<bool> = SettingKey {
        key: "sentinel.paste_classifier_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Integrity",
        label: "Enable paste classifier",
        description: "Run the bundled tract ONNX paste classifier on text input.",
        default: || true,
    };

    pub const SENTINEL_CAMERA_ENABLED: SettingKey<bool> = SettingKey {
        key: "sentinel.camera_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Integrity",
        label: "Allow webcam access during assessments",
        description: "If disabled, Sentinel skips face-embedding signals.",
        default: || true,
    };

    pub const SENTINEL_KEYBOARD_ENABLED: SettingKey<bool> = SettingKey {
        key: "sentinel.keyboard_enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Integrity",
        label: "Allow keystroke capture during assessments",
        description: "If disabled, Sentinel skips per-user keystroke autoencoder scoring.",
        default: || true,
    };

    // ── Notifications / sync / locale ──────────────────────────
    pub const NOTIFICATIONS_ENABLED: SettingKey<bool> = SettingKey {
        key: "notifications.enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Notifications",
        label: "Show in-app notifications",
        description: "Surface badges and toasts for new credentials, classroom invites, etc.",
        default: || true,
    };

    /// Device-scoped: a push token belongs to one installation, so whether
    /// this one registers for remote wake-ups is not something another
    /// device should inherit through sync. Registration also needs
    /// [`ORGANISATIONS_ENABLED`]; while that is off push is paused and this
    /// preference is kept unchanged.
    pub const NOTIFICATIONS_PUSH_ENABLED: SettingKey<bool> = SettingKey {
        key: "notifications.push_enabled",
        scope: Scope::Device,
        allowed_values: None,
        category: "Notifications",
        label: "Push notifications on this device",
        description: "Let Alexandria Cloud wake this device for interview invitations, offers and requests while the app is closed. Mobile only.",
        default: || true,
    };

    pub const SYNC_AUTO: SettingKey<bool> = SettingKey {
        key: "sync.auto",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Sync",
        label: "Automatic cross-device sync",
        description: "If disabled, the user must trigger sync manually.",
        default: || true,
    };

    pub use crate::p2p::sync::backup::setting_keys::{
        SYNC_CATEGORIES, SYNC_CONFLICT_STRATEGY, SYNC_PENDING_CONFLICTS, SYNC_RESTORED_LOCAL_HOLD,
    };

    pub use crate::settings::plugin_automation_keys::{
        AUTOMATION_CONSUMED_KEYS, AUTOMATION_REMINDERS, AUTOMATION_REVIEW_QUEUE, AUTOMATION_RULES,
        DASHBOARD_WIDGET_CONFIG, PLUGINS_ALLOW_PERSISTENT_GRANTS, PLUGINS_SAFE_MODE,
    };

    pub const USER_LANGUAGE: SettingKey<String> = SettingKey {
        key: "user.language",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Locale",
        label: "Display language",
        description: "Interface language. `system` follows the operating system; \
                      otherwise a supported locale code (e.g. `en`, `es`, `hi`, `ur`).",
        default: || "system".to_string(),
    };

    /// Locale codes whose machine-translation "unreviewed" banner the user has
    /// already dismissed. Device-scoped — dismissal is a per-device UI decision.
    /// Shape: `["es", "hi", …]`.
    pub const UI_DISMISSED_LOCALE_NOTICES: SettingKey<JsonSetting> = SettingKey {
        key: "ui.dismissed_locale_notices",
        scope: Scope::Device,
        allowed_values: None,
        category: "Locale",
        label: "Dismissed translation notices",
        description: "Languages whose machine-translation review banner has been dismissed.",
        default: || JsonSetting(serde_json::json!([])),
    };

    // ── Video playback defaults ────────────────────────────────
    pub const VIDEO_DEFAULT_VOLUME: SettingKey<f64> = SettingKey {
        key: "video.default_volume",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Video",
        label: "Default playback volume",
        description: "Initial volume (0.0–1.0) applied when a video element mounts.",
        default: || 1.0,
    };

    pub const VIDEO_DEFAULT_MUTED: SettingKey<bool> = SettingKey {
        key: "video.default_muted",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Video",
        label: "Start videos muted",
        description: "When enabled, new video elements start muted by default.",
        default: || false,
    };

    pub const VIDEO_CAPTIONS: SettingKey<bool> = SettingKey {
        key: "video.captions",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Video",
        label: "Show captions",
        description: "Show captions on every video that has them.",
        default: || false,
    };

    pub const VIDEO_CAPTION_LANGUAGE: SettingKey<String> = SettingKey {
        key: "video.caption_language",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Video",
        label: "Caption language",
        description:
            "The language tag last chosen for captions, such as hi. Empty follows the app language.",
        default: String::new,
    };

    // ── Cardano integration overrides ──────────────────────────
    pub const CARDANO_CHAIN_ENDPOINT: SettingKey<String> = SettingKey {
        key: "cardano.chain_endpoint",
        scope: Scope::Device,
        allowed_values: None,
        category: "Cardano",
        label: "Chain API endpoint",
        description:
            "Optional per-device Cardano chain HTTP base URL. When set, overrides the network profile's provider list and the ALEXANDRIA_CHAIN_ENDPOINT env var.",
        default: String::new,
    };

    pub const CARDANO_CHAIN_API_KEY: SettingKey<String> = SettingKey {
        key: "cardano.chain_api_key",
        scope: Scope::Device,
        allowed_values: None,
        category: "Cardano",
        label: "Chain API key",
        description:
            "Optional per-device API key sent with requests to the chain endpoint override. Leave empty for keyless nodes; overrides the ALEXANDRIA_CHAIN_API_KEY env var.",
        default: String::new,
    };

    pub const CARDANO_COMPLETION_POLICY: SettingKey<String> = SettingKey {
        key: "cardano.completion_policy_id",
        scope: Scope::Device,
        allowed_values: None,
        category: "Cardano",
        label: "Completion validator policy id",
        description:
            "Cardano policy id observed by the auto-issuance observer. Empty disables the observer.",
        default: || String::new(),
    };

    pub const REGISTRY_REFRESH_SECS: SettingKey<u64> = SettingKey {
        key: "registry.refresh_secs",
        scope: Scope::Device,
        allowed_values: None,
        category: "Cardano",
        label: "Stake-pubkey registry refresh interval (seconds)",
        description: "Cadence at which the stake-pubkey registry reconciles against on-chain \
             stake_pubkey_registration UTxOs. Clamped up to 60s at runtime to avoid \
             hammering the chain provider. Default 3600 (1 hour).",
        default: || crate::p2p::registry_chain::DEFAULT_REFRESH_SECS,
    };

    // ── Per-device ────────────────────────────────────────────
    pub const DEVICE_LABEL: SettingKey<String> = SettingKey {
        key: "device.label",
        scope: Scope::Device,
        allowed_values: None,
        category: "Device",
        label: "Device label",
        description: "Friendly name shown for this device in cross-device sync.",
        default: || String::new(),
    };

    pub const STORAGE_QUOTA_BYTES: SettingKey<u64> = SettingKey {
        key: "storage.quota_bytes",
        scope: Scope::Device,
        allowed_values: None,
        category: "Storage",
        label: "Local content quota (bytes)",
        description: "Maximum bytes Alexandria may pin on this device. 0 means unlimited.",
        default: || 0,
    };

    pub const WINDOW_GEOMETRY: SettingKey<JsonSetting> = SettingKey {
        key: "ui.window_geometry",
        scope: Scope::Device,
        allowed_values: None,
        category: "Window",
        label: "Window position and size",
        description: "Persisted across launches as {x, y, width, height} JSON.",
        default: || JsonSetting(serde_json::json!(null)),
    };

    // ── Skill graph / reputation ───────────────────────────────
    /// Per-skill visibility + teaching preferences for the owner's
    /// skill graph. Shape: `{ "<skill_id>": { "public": bool,
    /// "teaching": bool } }`. Earned skills are public by default; an
    /// absent entry means public + not-teaching.
    /// Talent-index publication consent. Shape:
    /// `{ "skills": ["<skill_id>"], "displayName": bool, "bio": bool }`.
    ///
    /// Opt-in, and deliberately **not** derived from
    /// [`INSTRUCTOR_GRAPH_PREFS`]. That preference defaults earned skills to
    /// public for peer-to-peer discovery, which is right for a learning
    /// network and wrong for an employer-facing commercial index — reusing it
    /// would publish every existing user without asking. Default `{}` means
    /// publish nothing.
    pub const TALENT_INDEX_CONSENT: SettingKey<JsonSetting> = SettingKey {
        key: "talent_index.consent",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Talent index publication",
        description: "Which verified skills you have agreed to publish to a talent index.",
        default: || JsonSetting(serde_json::json!({})),
    };

    /// Where this identity's revocation lists are served from. When set, a
    /// credential issued here names `<host>/status-lists/<issuer>/<n>` as its
    /// `statusListCredential`, and the list is pushed there whenever it
    /// changes, so a verifier anywhere can fetch the current list without
    /// this device or a bundle. Empty means lists are named by URN and travel
    /// only in exported bundles. The Alexandria Cloud the app talks to stands
    /// in when this is empty.
    pub const CREDENTIAL_STATUS_HOST: SettingKey<String> = SettingKey {
        key: "credentials.status_host",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Status list host",
        description: "Service that serves the revocation lists for credentials you issue. Leave empty to publish lists only in exported bundles.",
        default: String::new,
    };

    /// Whether the app asks Alexandria Cloud for requests addressed to this
    /// person: organisations asking for access, assessments, interviews and
    /// offers. One switch rather than a list of servers: every organisation
    /// reaches a learner through the network's Cloud, and each one proves its
    /// name with a TXT record on its own domain, so there is nothing for the learner
    /// to configure. Off means the app never contacts Cloud on its own, beyond
    /// the signed request that removes this device's push registration.
    pub const ORGANISATIONS_ENABLED: SettingKey<bool> = SettingKey {
        key: "organisations.enabled",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Receive requests from organisations",
        description: "Let organisations ask for access to your skills, invite you to assessments and interviews, and send offers.",
        default: || true,
    };

    /// Developer override for the Alexandria Cloud address. Empty means the
    /// network profile's. Per device, because it points at a local test server.
    pub const CLOUD_ORIGIN: SettingKey<String> = SettingKey {
        key: "organisations.cloud_origin",
        scope: Scope::Device,
        allowed_values: None,
        category: "Developer",
        label: "Alexandria Cloud address",
        description: "Use a different Alexandria Cloud, such as one running locally. Leave empty for the network's.",
        default: String::new,
    };

    /// Whether a changed talent-index listing is republished without asking.
    /// Off by default: publishing is the learner's decision each time until
    /// they say otherwise.
    pub const TALENT_INDEX_SYNC: SettingKey<bool> = SettingKey {
        key: "talent_index.sync",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Privacy",
        label: "Keep my listing up to date",
        description: "Republish your listing automatically when your skills change.",
        default: || false,
    };

    pub const INSTRUCTOR_GRAPH_PREFS: SettingKey<JsonSetting> = SettingKey {
        key: "instructor.graph_prefs",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Skill graph",
        label: "Skill graph visibility",
        description: "Which earned skills are public and which you teach, keyed by skill id.",
        default: || JsonSetting(serde_json::json!({})),
    };

    pub const DEV_LOCAL_DECISIONS_ONLY: SettingKey<bool> = SettingKey {
        key: "dev.local_decisions_only",
        scope: Scope::Device,
        allowed_values: None,
        category: "Developer",
        label: "Use local decisions only",
        description: "Use Alexandria’s built-in logic for features that ordinarily consult Jev.",
        default: || false,
    };

    /// Whether chat shows what it will send, and to which provider, before
    /// the first message of a chat and whenever that changes. Off by default:
    /// the destination and attachments stay visible in the message box, and
    /// a request too large for the model is always shown for trimming.
    pub const CHAT_REVIEW_BEFORE_SEND: SettingKey<bool> = SettingKey {
        key: "chat.review_before_send",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Chat",
        label: "Review before sending",
        description: "Show what chat will send, and to which provider, before the first message of each chat and whenever that changes.",
        default: || false,
    };

    /// Whether a chat names itself after its first exchange, with one short
    /// extra request on the same connection. On by default; off, no title
    /// request is made.
    pub const CHAT_AUTO_TITLES: SettingKey<bool> = SettingKey {
        key: "chat.auto_titles",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Chat",
        label: "Automatic titles",
        description: "Name each chat after its first exchange, with one short extra request to the same model.",
        default: || true,
    };

    /// The learner's targeted skill graphs. Shape: array of
    /// `{ id, label, source_did?, goal_skill_ids: [..], created_at }`.
    pub const LEARNER_TARGETS: SettingKey<JsonSetting> = SettingKey {
        key: "learner.targets",
        scope: Scope::Sync,
        allowed_values: None,
        category: "Skill graph",
        label: "Learning goals",
        description: "Skill graphs you are working toward, with their goal skills.",
        default: || JsonSetting(serde_json::json!([])),
    };

    /// Additional relay nodes (federation): `[{ peer_id, host, port }]`.
    /// Merged into bootstrap, circuit, receipt, and availability
    /// surfaces at p2p start. Device-scoped — relay trust is a
    /// per-device decision.
    pub const P2P_EXTRA_RELAYS: SettingKey<JsonSetting> = SettingKey {
        key: "p2p.extra_relays",
        scope: Scope::Device,
        allowed_values: None,
        category: "Network",
        label: "Additional relay nodes",
        description: "Extra alexandria-relay servers to bootstrap through, as JSON: [{\"peer_id\", \"host\", \"port\"}].",
        default: || JsonSetting(serde_json::json!([])),
    };

    /// Desktop-only: contribute to running the network — relay traffic
    /// for NATted peers (circuit relay) and serve the Kademlia DHT
    /// (server mode + persistent record mirror). Mobile is always a pure
    /// client: backgrounded apps churn the routing table, degrade
    /// everyone's lookups, and can't be reached to relay. Defaults on so
    /// the network has capacity; users can opt out to save bandwidth.
    pub const P2P_DHT_SERVER: SettingKey<bool> = SettingKey {
        key: "p2p.dht_server",
        scope: Scope::Device,
        allowed_values: None,
        category: "Network",
        label: "Help run the network",
        description: "Relay traffic for peers behind NAT and serve the directory (DHT). Uses some bandwidth and keeps connections open while the app is running, and peers you relay can see your IP address. Desktop only — turning this off still lets you use the network normally.",
        default: || true,
    };

    /// Last-known-good on-chain relay registry, cached so the authorized
    /// receipt-issuer set survives a cold start before the chain fetch
    /// completes (and an offline session entirely). JSON:
    /// `{ "seq": N, "issuers": ["<peer_id>", …] }`. Internal — written by
    /// the relay-registry refresh, read at p2p start.
    pub const P2P_RELAY_REGISTRY_CACHE: SettingKey<JsonSetting> = SettingKey {
        key: "p2p.relay_registry_cache",
        scope: Scope::Device,
        allowed_values: None,
        category: "Network",
        label: "Relay registry cache",
        description: "Cached on-chain relay registry (internal).",
        default: || JsonSetting(serde_json::json!({ "seq": 0, "issuers": [] })),
    };

    /// Device-local cache of the active profile's `did:peer:4` short DID. Written by
    /// `get_local_did` so the swarm event loop (which has no keystore
    /// access) can answer graph-fetch requests for its own owner.
    pub const IDENTITY_LOCAL_DID: SettingKey<String> = SettingKey {
        key: "identity.local_did",
        scope: Scope::Device,
        allowed_values: None,
        category: "Identity",
        label: "Local DID cache",
        description: "Cached did:peer:4 short DID of the active profile (internal).",
        default: String::new,
    };

    pub use crate::ai_access::settings::{
        AI_LOCAL_ONLY, AI_MEMORY_ENABLED, AI_MEMORY_PROPOSALS_ENABLED,
    };
    pub use crate::credentials::disclosure::settings::{
        PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY, PRIVACY_CREDENTIAL_SELECTIVE_ONLY,
        PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED, PRIVACY_CREDENTIAL_SHARING_ENABLED,
        PRIVACY_CREDENTIAL_STOPPED_IDS, PRIVACY_PROFILE_DISCOVERABLE, PRIVACY_PROFILE_SHOW_AVATAR,
        PRIVACY_PROFILE_SHOW_BIO,
    };
    pub use crate::notifications::preferences::settings::{
        NOTIFICATIONS_ALLOW_URGENT_OVERRIDE, NOTIFICATIONS_AVAILABILITY,
        NOTIFICATIONS_COMM_CLASSROOM, NOTIFICATIONS_COMM_CREDENTIALS,
        NOTIFICATIONS_COMM_INTERVIEWS, NOTIFICATIONS_QUIET_HOURS_ENABLED,
        NOTIFICATIONS_QUIET_HOURS_END, NOTIFICATIONS_QUIET_HOURS_START,
    };
}

/// Walk every declared setting and produce its type-erased entry.
/// The order is the declaration order in [`keys`].
pub fn all_entries(
    overrides: &std::collections::HashMap<String, (String, super::Scope)>,
) -> Vec<SettingEntry> {
    use keys::*;

    macro_rules! entry {
        ($key:expr) => {{
            let k = $key;
            let default_value = (k.default)().to_setting_string();
            let (current_value, is_default, scope) = match overrides.get(k.key) {
                Some((v, s)) => (v.clone(), false, *s),
                None => (default_value.clone(), true, k.scope),
            };
            SettingEntry {
                key: k.key,
                scope,
                category: k.category,
                label: k.label,
                description: k.description,
                kind: kind_of_default(&k),
                default_value,
                current_value,
                is_default,
                policy: super::policy::SettingPolicyView::from(super::policy::policy_for_key(
                    k.key,
                )),
            }
        }};
    }

    vec![
        entry!(GUARDIAN_START_SCREEN),
        entry!(GUARDIAN_HIGH_CONTRAST),
        entry!(UI_THEME),
        entry!(UI_MOTION),
        entry!(UI_HAPTICS),
        entry!(WORKSPACE_ADDED),
        entry!(WORKSPACE_CURRENT),
        entry!(WORKSPACE_OFFERS_DECLINED),
        entry!(WORKSPACE_ACCENTS),
        entry!(UI_SIDEBAR_COLLAPSED),
        entry!(UI_SIDEBAR_SECTIONS),
        entry!(UI_ACCENT),
        entry!(UI_DENSITY),
        entry!(UI_DARK_DEPTH),
        entry!(UI_FONT_SCALE),
        entry!(UI_HIGH_CONTRAST),
        entry!(UI_REDUCE_TRANSPARENCY),
        entry!(SETTINGS_FAVORITES),
        entry!(SETTINGS_VIEW_TIER),
        entry!(NAV_MOBILE_TABS),
        entry!(NAV_DESKTOP_LAYOUT),
        entry!(NAV_TOPBAR_PINNED),
        entry!(NAV_START_PAGES_DESKTOP),
        entry!(NAV_START_PAGES_MOBILE),
        entry!(HOME_SECTION_ORDER_DESKTOP),
        entry!(DASHBOARD_WIDGET_CONFIG_DESKTOP),
        entry!(HOME_SECTION_ORDER_MOBILE),
        entry!(DASHBOARD_WIDGET_CONFIG_MOBILE),
        entry!(UI_HOME_CARD_LAYOUT_DESKTOP),
        entry!(UI_HOME_CARD_LAYOUT_MOBILE),
        entry!(INSTRUCTOR_DASHBOARD_DENSITY),
        entry!(INSTRUCTOR_DASHBOARD_SORT),
        entry!(INSTRUCTOR_DASHBOARD_SHOW_DRAFTS),
        entry!(CLASSROOMS_DEFAULT_CHANNEL_TYPE),
        entry!(CLASSROOMS_MEMBER_PANEL_DEFAULT),
        entry!(CLASSROOMS_OVERRIDES),
        entry!(GUARDIAN_CHILD_VIEW_OVERRIDES),
        entry!(ORGANISATIONS_SHOW_REVOKED_GRANTS),
        entry!(LEARNING_READER_FONT_SCALE),
        entry!(LEARNING_READER_LINE_HEIGHT),
        entry!(LEARNING_READER_MEASURE),
        entry!(LEARNING_READER_FONT_FAMILY),
        entry!(LEARNING_FOCUS_MODE),
        entry!(LEARNING_FOCUS_AUTO_HIDE_CHROME),
        entry!(LEARNING_FOCUS_DIM_DISTRACTIONS),
        entry!(LEARNING_FOCUS_SESSION_MINUTES),
        entry!(LEARNING_PLANNER_DAILY_GOAL_MINUTES),
        entry!(LEARNING_PLANNER_STUDY_DAYS),
        entry!(LEARNING_PLANNER_PACE),
        entry!(LEARNING_REVISION_CADENCE),
        entry!(LEARNING_REVISION_DAILY_LIMIT),
        entry!(LEARNING_REVISION_AUTO_PROMPT),
        entry!(LEARNING_ANALYTICS_WINDOW_DAYS),
        entry!(LEARNING_ANALYTICS_SHOW_PACE),
        entry!(LEARNING_ANALYTICS_SHOW_RETENTION),
        entry!(UI_SKILL_GRAPH_VIEW),
        entry!(UI_SKILL_GRAPH_EXPANDED_VIEW),
        entry!(UI_HOME_CARD_LAYOUT),
        entry!(UI_COVER_PROGRESS_COLOR),
        entry!(UI_CHAT_ENTRY),
        entry!(UI_KEYBOARD_SHORTCUTS),
        entry!(INPUT_TOUCH_GESTURES_ENABLED),
        entry!(INPUT_TOUCH_GESTURE_BINDINGS),
        entry!(UI_TOUR_SEEN),
        entry!(SECURITY_RECOVERY_PHRASE_BACKED_UP),
        entry!(TUTORING_PLANNED_SESSIONS),
        #[cfg(feature = "meaning-search-preview")]
        entry!(UI_SEARCH_PACK_OFFER_SEEN),
        entry!(SEARCH_REMEMBER_RECENT),
        entry!(PRESENCE_AUDIENCE),
        entry!(PRESENCE_LAST_SEEN),
        entry!(PRESENCE_HIDE_LAST_SEEN),
        entry!(PRESENCE_SHOW_IN),
        entry!(PRESENCE_CHILDREN_SAME),
        entry!(SENTINEL_AI_SCORING),
        entry!(SENTINEL_PASTE_CLASSIFIER),
        entry!(SENTINEL_CAMERA_ENABLED),
        entry!(SENTINEL_KEYBOARD_ENABLED),
        entry!(NOTIFICATIONS_ENABLED),
        entry!(NOTIFICATIONS_PUSH_ENABLED),
        entry!(NOTIFICATIONS_AVAILABILITY),
        entry!(NOTIFICATIONS_QUIET_HOURS_ENABLED),
        entry!(NOTIFICATIONS_QUIET_HOURS_START),
        entry!(NOTIFICATIONS_QUIET_HOURS_END),
        entry!(NOTIFICATIONS_ALLOW_URGENT_OVERRIDE),
        entry!(NOTIFICATIONS_COMM_CLASSROOM),
        entry!(NOTIFICATIONS_COMM_CREDENTIALS),
        entry!(NOTIFICATIONS_COMM_INTERVIEWS),
        entry!(AI_LOCAL_ONLY),
        entry!(AI_MEMORY_ENABLED),
        entry!(AI_MEMORY_PROPOSALS_ENABLED),
        entry!(PRIVACY_PROFILE_DISCOVERABLE),
        entry!(PRIVACY_PROFILE_SHOW_BIO),
        entry!(PRIVACY_PROFILE_SHOW_AVATAR),
        entry!(PRIVACY_CREDENTIAL_SHARING_ENABLED),
        entry!(PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED),
        entry!(PRIVACY_CREDENTIAL_SELECTIVE_ONLY),
        entry!(PRIVACY_CREDENTIAL_STOPPED_IDS),
        entry!(PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY),
        entry!(SYNC_AUTO),
        entry!(SYNC_CATEGORIES),
        entry!(SYNC_CONFLICT_STRATEGY),
        entry!(SYNC_PENDING_CONFLICTS),
        entry!(SYNC_RESTORED_LOCAL_HOLD),
        entry!(PLUGINS_SAFE_MODE),
        entry!(PLUGINS_ALLOW_PERSISTENT_GRANTS),
        entry!(DASHBOARD_WIDGET_CONFIG),
        entry!(AUTOMATION_RULES),
        entry!(AUTOMATION_REMINDERS),
        entry!(AUTOMATION_REVIEW_QUEUE),
        entry!(AUTOMATION_CONSUMED_KEYS),
        entry!(USER_LANGUAGE),
        entry!(UI_DISMISSED_LOCALE_NOTICES),
        entry!(VIDEO_DEFAULT_VOLUME),
        entry!(VIDEO_DEFAULT_MUTED),
        entry!(VIDEO_CAPTIONS),
        entry!(VIDEO_CAPTION_LANGUAGE),
        entry!(CARDANO_CHAIN_ENDPOINT),
        entry!(CARDANO_CHAIN_API_KEY),
        entry!(CARDANO_COMPLETION_POLICY),
        entry!(REGISTRY_REFRESH_SECS),
        entry!(DEVICE_LABEL),
        entry!(STORAGE_QUOTA_BYTES),
        entry!(WINDOW_GEOMETRY),
        entry!(P2P_EXTRA_RELAYS),
        entry!(P2P_DHT_SERVER),
        entry!(P2P_RELAY_REGISTRY_CACHE),
        entry!(INSTRUCTOR_GRAPH_PREFS),
        entry!(TALENT_INDEX_CONSENT),
        entry!(CREDENTIAL_STATUS_HOST),
        entry!(ORGANISATIONS_ENABLED),
        entry!(CLOUD_ORIGIN),
        entry!(TALENT_INDEX_SYNC),
        entry!(LEARNER_TARGETS),
        entry!(CHAT_REVIEW_BEFORE_SEND),
        entry!(CHAT_AUTO_TITLES),
        #[cfg(any(debug_assertions, feature = "dev-seeding"))]
        entry!(DEV_LOCAL_DECISIONS_ONLY),
        entry!(IDENTITY_LOCAL_DID),
    ]
}

/// What validation needs to know about a registered key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyMeta {
    pub scope: Scope,
    /// `"bool" | "int" | "float" | "string" | "json"`.
    pub kind: &'static str,
    /// The key's closed value set, if it declares one.
    pub allowed_values: Option<&'static [&'static str]>,
}

/// Lookup the registered scope + kind for a key, used by the
/// `set_setting` IPC to refuse unknown keys (so a stale frontend
/// cannot smuggle arbitrary rows into `app_settings`).
pub fn lookup_meta(key: &str) -> Option<(Scope, &'static str)> {
    lookup(key).map(|meta| (meta.scope, meta.kind))
}

/// Everything validation needs for a registered key, or `None` for
/// an unknown one.
pub fn lookup(key: &str) -> Option<KeyMeta> {
    use keys::*;
    macro_rules! check {
        ($k:expr) => {
            if $k.key == key {
                return Some(KeyMeta {
                    scope: $k.scope,
                    kind: kind_of_default(&$k),
                    allowed_values: $k.allowed_values,
                });
            }
        };
    }
    check!(GUARDIAN_START_SCREEN);
    check!(GUARDIAN_HIGH_CONTRAST);
    check!(UI_THEME);
    check!(UI_MOTION);
    check!(UI_HAPTICS);
    check!(WORKSPACE_ADDED);
    check!(WORKSPACE_CURRENT);
    check!(WORKSPACE_OFFERS_DECLINED);
    check!(WORKSPACE_ACCENTS);
    check!(UI_SIDEBAR_COLLAPSED);
    check!(UI_SIDEBAR_SECTIONS);
    check!(UI_ACCENT);
    check!(UI_DENSITY);
    check!(UI_DARK_DEPTH);
    check!(UI_FONT_SCALE);
    check!(UI_HIGH_CONTRAST);
    check!(UI_REDUCE_TRANSPARENCY);
    check!(SETTINGS_FAVORITES);
    check!(SETTINGS_VIEW_TIER);
    check!(NAV_MOBILE_TABS);
    check!(NAV_DESKTOP_LAYOUT);
    check!(NAV_TOPBAR_PINNED);
    check!(NAV_START_PAGES_DESKTOP);
    check!(NAV_START_PAGES_MOBILE);
    check!(HOME_SECTION_ORDER_DESKTOP);
    check!(DASHBOARD_WIDGET_CONFIG_DESKTOP);
    check!(HOME_SECTION_ORDER_MOBILE);
    check!(DASHBOARD_WIDGET_CONFIG_MOBILE);
    check!(UI_HOME_CARD_LAYOUT_DESKTOP);
    check!(UI_HOME_CARD_LAYOUT_MOBILE);
    check!(INSTRUCTOR_DASHBOARD_DENSITY);
    check!(INSTRUCTOR_DASHBOARD_SORT);
    check!(INSTRUCTOR_DASHBOARD_SHOW_DRAFTS);
    check!(CLASSROOMS_DEFAULT_CHANNEL_TYPE);
    check!(CLASSROOMS_MEMBER_PANEL_DEFAULT);
    check!(CLASSROOMS_OVERRIDES);
    check!(GUARDIAN_CHILD_VIEW_OVERRIDES);
    check!(ORGANISATIONS_SHOW_REVOKED_GRANTS);
    check!(LEARNING_READER_FONT_SCALE);
    check!(LEARNING_READER_LINE_HEIGHT);
    check!(LEARNING_READER_MEASURE);
    check!(LEARNING_READER_FONT_FAMILY);
    check!(LEARNING_FOCUS_MODE);
    check!(LEARNING_FOCUS_AUTO_HIDE_CHROME);
    check!(LEARNING_FOCUS_DIM_DISTRACTIONS);
    check!(LEARNING_FOCUS_SESSION_MINUTES);
    check!(LEARNING_PLANNER_DAILY_GOAL_MINUTES);
    check!(LEARNING_PLANNER_STUDY_DAYS);
    check!(LEARNING_PLANNER_PACE);
    check!(LEARNING_REVISION_CADENCE);
    check!(LEARNING_REVISION_DAILY_LIMIT);
    check!(LEARNING_REVISION_AUTO_PROMPT);
    check!(LEARNING_ANALYTICS_WINDOW_DAYS);
    check!(LEARNING_ANALYTICS_SHOW_PACE);
    check!(LEARNING_ANALYTICS_SHOW_RETENTION);
    check!(UI_SKILL_GRAPH_VIEW);
    check!(UI_SKILL_GRAPH_EXPANDED_VIEW);
    check!(UI_HOME_CARD_LAYOUT);
    check!(UI_COVER_PROGRESS_COLOR);
    check!(UI_CHAT_ENTRY);
    check!(UI_KEYBOARD_SHORTCUTS);
    check!(INPUT_TOUCH_GESTURES_ENABLED);
    check!(INPUT_TOUCH_GESTURE_BINDINGS);
    check!(UI_TOUR_SEEN);
    check!(SECURITY_RECOVERY_PHRASE_BACKED_UP);
    check!(TUTORING_PLANNED_SESSIONS);
    #[cfg(feature = "meaning-search-preview")]
    check!(UI_SEARCH_PACK_OFFER_SEEN);
    check!(SEARCH_REMEMBER_RECENT);
    check!(PRESENCE_AUDIENCE);
    check!(PRESENCE_LAST_SEEN);
    check!(PRESENCE_HIDE_LAST_SEEN);
    check!(PRESENCE_SHOW_IN);
    check!(PRESENCE_CHILDREN_SAME);
    check!(SENTINEL_AI_SCORING);
    check!(SENTINEL_PASTE_CLASSIFIER);
    check!(SENTINEL_CAMERA_ENABLED);
    check!(SENTINEL_KEYBOARD_ENABLED);
    check!(NOTIFICATIONS_ENABLED);
    check!(NOTIFICATIONS_PUSH_ENABLED);
    check!(NOTIFICATIONS_AVAILABILITY);
    check!(NOTIFICATIONS_QUIET_HOURS_ENABLED);
    check!(NOTIFICATIONS_QUIET_HOURS_START);
    check!(NOTIFICATIONS_QUIET_HOURS_END);
    check!(NOTIFICATIONS_ALLOW_URGENT_OVERRIDE);
    check!(NOTIFICATIONS_COMM_CLASSROOM);
    check!(NOTIFICATIONS_COMM_CREDENTIALS);
    check!(NOTIFICATIONS_COMM_INTERVIEWS);
    check!(AI_LOCAL_ONLY);
    check!(AI_MEMORY_ENABLED);
    check!(AI_MEMORY_PROPOSALS_ENABLED);
    check!(PRIVACY_PROFILE_DISCOVERABLE);
    check!(PRIVACY_PROFILE_SHOW_BIO);
    check!(PRIVACY_PROFILE_SHOW_AVATAR);
    check!(PRIVACY_CREDENTIAL_SHARING_ENABLED);
    check!(PRIVACY_CREDENTIAL_SHARE_LINKS_ENABLED);
    check!(PRIVACY_CREDENTIAL_SELECTIVE_ONLY);
    check!(PRIVACY_CREDENTIAL_STOPPED_IDS);
    check!(PRIVACY_CREDENTIAL_DISCLOSURE_HISTORY);
    check!(SYNC_AUTO);
    check!(SYNC_CATEGORIES);
    check!(SYNC_CONFLICT_STRATEGY);
    check!(SYNC_PENDING_CONFLICTS);
    check!(SYNC_RESTORED_LOCAL_HOLD);
    check!(PLUGINS_SAFE_MODE);
    check!(PLUGINS_ALLOW_PERSISTENT_GRANTS);
    check!(DASHBOARD_WIDGET_CONFIG);
    check!(AUTOMATION_RULES);
    check!(AUTOMATION_REMINDERS);
    check!(AUTOMATION_REVIEW_QUEUE);
    check!(AUTOMATION_CONSUMED_KEYS);
    check!(USER_LANGUAGE);
    check!(UI_DISMISSED_LOCALE_NOTICES);
    check!(VIDEO_DEFAULT_VOLUME);
    check!(VIDEO_DEFAULT_MUTED);
    check!(VIDEO_CAPTIONS);
    check!(VIDEO_CAPTION_LANGUAGE);
    check!(CARDANO_CHAIN_ENDPOINT);
    check!(CARDANO_CHAIN_API_KEY);
    check!(CARDANO_COMPLETION_POLICY);
    check!(REGISTRY_REFRESH_SECS);
    check!(DEVICE_LABEL);
    check!(STORAGE_QUOTA_BYTES);
    check!(WINDOW_GEOMETRY);
    check!(P2P_EXTRA_RELAYS);
    check!(P2P_DHT_SERVER);
    check!(P2P_RELAY_REGISTRY_CACHE);
    check!(INSTRUCTOR_GRAPH_PREFS);
    check!(TALENT_INDEX_CONSENT);
    check!(CREDENTIAL_STATUS_HOST);
    check!(ORGANISATIONS_ENABLED);
    check!(CLOUD_ORIGIN);
    check!(TALENT_INDEX_SYNC);
    check!(LEARNER_TARGETS);
    check!(CHAT_REVIEW_BEFORE_SEND);
    check!(CHAT_AUTO_TITLES);
    #[cfg(any(debug_assertions, feature = "dev-seeding"))]
    check!(DEV_LOCAL_DECISIONS_ONLY);
    check!(IDENTITY_LOCAL_DID);
    None
}

fn kind_of_default<T: SettingValue + 'static>(_: &SettingKey<T>) -> &'static str {
    T::kind()
}

/// Return the string-encoded default value for a registered key, or `None` if unknown.
pub fn default_value_for_key(key: &str) -> Option<String> {
    all_entries(&std::collections::HashMap::new())
        .into_iter()
        .find(|e| e.key == key)
        .map(|e| e.default_value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Custom keyboard bindings must follow a user to their other devices.
    ///
    /// That is entirely a consequence of this scope: `p2p::sync` filters the
    /// outbound settings snapshot to `scope = 'sync'` and refuses inbound
    /// writes to anything else, so flipping this to `Device` would silently
    /// strand a user's bindings on one machine with nothing else failing.
    ///
    /// The frontend half of the contract — that the composable writes to this
    /// exact key — is pinned in `useKeyboardShortcuts.test.ts`.
    #[test]
    fn keyboard_shortcuts_are_sync_scoped() {
        assert_eq!(keys::UI_KEYBOARD_SHORTCUTS.key, "input.keyboard_shortcuts");
        assert_eq!(
            keys::UI_KEYBOARD_SHORTCUTS.scope,
            Scope::Sync,
            "keyboard bindings must sync across a user's devices"
        );
    }

    #[test]
    fn local_decisions_override_is_only_registered_in_development_builds() {
        let key = keys::DEV_LOCAL_DECISIONS_ONLY.key;
        let development = cfg!(any(debug_assertions, feature = "dev-seeding"));
        assert_eq!(
            lookup_meta(key),
            development.then_some((Scope::Device, "bool"))
        );
        let entries = all_entries(&Default::default());
        let entry = entries.iter().find(|entry| entry.key == key);
        assert_eq!(
            entry.map(|entry| entry.default_value.as_str()),
            development.then_some("false")
        );
    }

    #[test]
    fn palette_offer_is_device_scoped_and_only_registered_in_preview_builds() {
        let preview = cfg!(feature = "meaning-search-preview");
        let key = "ui.search_pack_offer_seen";
        assert_eq!(lookup_meta(key), preview.then_some((Scope::Device, "bool")));
        let entries = all_entries(&Default::default());
        let entry = entries.iter().find(|entry| entry.key == key);
        assert_eq!(
            entry.map(|entry| entry.default_value.as_str()),
            preview.then_some("false")
        );
    }

    #[test]
    fn lookup_unknown_key_returns_none() {
        assert!(lookup_meta("totally.made_up").is_none());
        assert!(lookup_meta("ui.theme").is_some());
    }

    #[test]
    fn remember_recent_searches_is_device_scoped_and_legacy_omni_recents_is_gone() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        assert!(lookup("ui.omni_recents").is_none());
        assert!(!entries.iter().any(|e| e.key == "ui.omni_recents"));

        let remember = entries
            .iter()
            .find(|e| e.key == "search.remember_recent")
            .expect("search.remember_recent is registered");
        assert_eq!(remember.scope, Scope::Device);
        assert_eq!(remember.kind, "bool");
        assert_eq!(remember.default_value, "true");
        assert_eq!(remember.current_value, "true");
        assert_eq!(
            lookup_meta("search.remember_recent"),
            Some((Scope::Device, "bool"))
        );
    }

    #[test]
    fn personalization_01_to_06_keys_are_registered_with_expected_scopes() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            ("ui.accent", Scope::Sync, "string"),
            ("ui.density", Scope::Device, "string"),
            ("ui.dark_depth", Scope::Device, "string"),
            ("ui.font_scale", Scope::Device, "string"),
            ("ui.high_contrast", Scope::Device, "bool"),
            ("ui.reduce_transparency", Scope::Device, "bool"),
            ("settings.favorites", Scope::Sync, "json"),
            ("settings.view_tier", Scope::Device, "string"),
            ("nav.mobile_tabs", Scope::Sync, "json"),
            ("nav.desktop_layout", Scope::Sync, "json"),
            ("nav.topbar_pinned", Scope::Sync, "json"),
            ("nav.start_pages_desktop", Scope::Sync, "json"),
            ("nav.start_pages_mobile", Scope::Sync, "json"),
            ("workspace.added", Scope::Device, "json"),
            ("workspace.current", Scope::Device, "string"),
            ("workspace.offers_declined", Scope::Device, "json"),
            ("workspace.accents", Scope::Sync, "json"),
        ];
        for (key, scope, kind) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            assert!(
                entries
                    .iter()
                    .any(|e| e.key == key && e.scope == scope && e.kind == kind),
                "missing entry {key}"
            );
        }
        assert!(lookup("ui.accent")
            .unwrap()
            .allowed_values
            .unwrap()
            .contains(&"indigo"));
    }

    /// A workspace changes what is on screen and never grants a right, so no
    /// command, sync handler or domain rule may read one of its settings.
    #[test]
    fn workspace_settings_are_read_only_by_the_settings_module() {
        fn visit(dir: &std::path::Path, readers: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.ends_with("src/settings") {
                    continue;
                }
                if path.is_dir() {
                    visit(&path, readers);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    if source.contains("\"workspace.") || source.contains("keys::WORKSPACE_") {
                        readers.push(path);
                    }
                }
            }
        }
        let mut readers = Vec::new();
        visit(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut readers,
        );
        assert!(
            readers.is_empty(),
            "workspace settings read outside settings/: {readers:?}"
        );
    }

    #[test]
    fn touch_gesture_settings_are_device_scoped() {
        assert_eq!(
            lookup_meta("input.touch_gestures_enabled"),
            Some((Scope::Device, "bool"))
        );
        assert_eq!(
            lookup_meta("input.touch_gesture_bindings"),
            Some((Scope::Device, "json"))
        );
        let entries = all_entries(&std::collections::HashMap::new());
        let enabled = entries
            .iter()
            .find(|e| e.key == "input.touch_gestures_enabled")
            .expect("input.touch_gestures_enabled registered");
        assert_eq!(enabled.default_value, "false");
        assert_eq!(enabled.scope, Scope::Device);

        let bindings = entries
            .iter()
            .find(|e| e.key == "input.touch_gesture_bindings")
            .expect("input.touch_gesture_bindings registered");
        assert_eq!(bindings.default_value, "{}");
        assert_eq!(bindings.scope, Scope::Device);
    }

    #[test]
    fn role_scoped_preference_keys_match_contract() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            (
                "instructor.dashboard_density",
                Scope::Sync,
                "string",
                "comfortable",
            ),
            (
                "instructor.dashboard_sort",
                Scope::Sync,
                "string",
                "recent_activity",
            ),
            (
                "instructor.dashboard_show_drafts",
                Scope::Sync,
                "bool",
                "true",
            ),
            (
                "classrooms.default_channel_type",
                Scope::Sync,
                "string",
                "text",
            ),
            (
                "classrooms.member_panel_default",
                Scope::Device,
                "bool",
                "true",
            ),
            ("classrooms.classroom_overrides", Scope::Sync, "json", "{}"),
            ("guardian.child_view_overrides", Scope::Sync, "json", "{}"),
            (
                "organisations.show_revoked_grants",
                Scope::Sync,
                "bool",
                "false",
            ),
        ];
        for (key, scope, kind, default_val) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            let entry = entries
                .iter()
                .find(|e| e.key == key)
                .unwrap_or_else(|| panic!("missing entry {key}"));
            assert_eq!(entry.scope, scope, "scope {key}");
            assert_eq!(entry.kind, kind, "kind {key}");
            assert_eq!(entry.default_value, default_val, "default {key}");
        }
        assert_eq!(
            lookup("instructor.dashboard_density")
                .unwrap()
                .allowed_values,
            Some(&["comfortable", "compact"][..])
        );
        assert_eq!(
            lookup("instructor.dashboard_sort").unwrap().allowed_values,
            Some(&["recent_activity", "pending_reviews", "enrollments", "title"][..])
        );
        assert_eq!(
            lookup("classrooms.default_channel_type")
                .unwrap()
                .allowed_values,
            Some(&["text", "announcement"][..])
        );
    }

    #[test]
    fn learning_personalization_17_keys_match_contract() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            (
                "learning.reader_font_scale",
                Scope::Sync,
                "string",
                "default",
            ),
            (
                "learning.reader_line_height",
                Scope::Sync,
                "string",
                "comfortable",
            ),
            ("learning.reader_measure", Scope::Sync, "string", "medium"),
            ("learning.reader_font_family", Scope::Sync, "string", "sans"),
            ("learning.focus_mode", Scope::Device, "bool", "false"),
            (
                "learning.focus_auto_hide_chrome",
                Scope::Device,
                "bool",
                "true",
            ),
            (
                "learning.focus_dim_distractions",
                Scope::Sync,
                "bool",
                "false",
            ),
            ("learning.focus_session_minutes", Scope::Sync, "int", "25"),
            (
                "learning.planner_daily_goal_minutes",
                Scope::Sync,
                "int",
                "30",
            ),
            (
                "learning.planner_study_days",
                Scope::Sync,
                "json",
                "[\"mon\",\"tue\",\"wed\",\"thu\",\"fri\"]",
            ),
            ("learning.planner_pace", Scope::Sync, "string", "balanced"),
            ("learning.revision_cadence", Scope::Sync, "string", "daily"),
            ("learning.revision_daily_limit", Scope::Sync, "int", "10"),
            ("learning.revision_auto_prompt", Scope::Sync, "bool", "true"),
            ("learning.analytics_window_days", Scope::Sync, "int", "30"),
            ("learning.analytics_show_pace", Scope::Sync, "bool", "true"),
            (
                "learning.analytics_show_retention",
                Scope::Sync,
                "bool",
                "true",
            ),
        ];
        assert_eq!(expected.len(), 17);
        for (key, scope, kind, default_val) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            let entry = entries
                .iter()
                .find(|e| e.key == key)
                .unwrap_or_else(|| panic!("missing entry {key}"));
            assert_eq!(entry.scope, scope, "scope {key}");
            assert_eq!(entry.kind, kind, "kind {key}");
            assert_eq!(entry.default_value, default_val, "default {key}");
        }
        assert_eq!(
            lookup("learning.reader_font_scale").unwrap().allowed_values,
            Some(&["compact", "default", "large", "xlarge"][..])
        );
        assert_eq!(
            lookup("learning.planner_pace").unwrap().allowed_values,
            Some(&["steady", "balanced", "intensive"][..])
        );
        assert_eq!(
            lookup("learning.revision_cadence").unwrap().allowed_values,
            Some(&["daily", "every_two_days", "weekly"][..])
        );
    }

    #[test]
    fn sync_backup_keys_are_registered_with_expected_scopes() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            ("sync.categories", Scope::Sync, "json"),
            ("sync.conflict_strategy", Scope::Device, "string"),
            ("sync.pending_conflicts", Scope::Device, "json"),
            ("sync.restored_local_hold", Scope::Device, "json"),
        ];
        for (key, scope, kind) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            assert!(
                entries
                    .iter()
                    .any(|e| e.key == key && e.scope == scope && e.kind == kind),
                "missing entry {key}"
            );
        }
        assert_eq!(
            lookup("sync.conflict_strategy").unwrap().allowed_values,
            Some(&["lww", "keep_local", "keep_remote", "manual"][..])
        );
    }

    #[test]
    fn plugin_automation_keys_are_registered_with_expected_scopes() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            ("plugins.safe_mode", Scope::Device, "bool", "false"),
            (
                "plugins.allow_persistent_grants",
                Scope::Sync,
                "bool",
                "true",
            ),
            ("dashboard.widget_config", Scope::Sync, "json", "{}"),
            ("automation.rules", Scope::Sync, "json", "[]"),
            ("automation.reminders", Scope::Device, "json", "[]"),
            ("automation.review_queue", Scope::Device, "json", "[]"),
            ("automation.consumed_keys", Scope::Device, "json", "[]"),
        ];
        for (key, scope, kind, default_val) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            let entry = entries
                .iter()
                .find(|e| e.key == key)
                .unwrap_or_else(|| panic!("missing entry {key}"));
            assert_eq!(entry.scope, scope, "scope {key}");
            assert_eq!(entry.kind, kind, "kind {key}");
            assert_eq!(entry.default_value, default_val, "default {key}");
        }
    }

    #[test]
    fn ai_notifications_privacy_keys_are_registered_with_expected_scopes() {
        let entries = all_entries(&std::collections::HashMap::new());
        let expected = [
            ("ai.local_only", Scope::Sync, "bool", "false"),
            ("ai.memory_enabled", Scope::Sync, "bool", "true"),
            ("ai.memory_proposals_enabled", Scope::Sync, "bool", "true"),
            (
                "notifications.availability",
                Scope::Sync,
                "string",
                "available",
            ),
            (
                "notifications.quiet_hours_enabled",
                Scope::Sync,
                "bool",
                "false",
            ),
            (
                "notifications.quiet_hours_start",
                Scope::Sync,
                "string",
                "22:00",
            ),
            (
                "notifications.quiet_hours_end",
                Scope::Sync,
                "string",
                "07:00",
            ),
            (
                "notifications.allow_urgent_override",
                Scope::Sync,
                "bool",
                "true",
            ),
            ("notifications.comm_classroom", Scope::Sync, "bool", "true"),
            (
                "notifications.comm_credentials",
                Scope::Sync,
                "bool",
                "true",
            ),
            ("notifications.comm_interviews", Scope::Sync, "bool", "true"),
            ("privacy.profile_discoverable", Scope::Sync, "bool", "false"),
            ("privacy.profile_show_bio", Scope::Sync, "bool", "false"),
            ("privacy.profile_show_avatar", Scope::Sync, "bool", "false"),
            (
                "privacy.credential_sharing_enabled",
                Scope::Sync,
                "bool",
                "true",
            ),
            (
                "privacy.credential_share_links_enabled",
                Scope::Sync,
                "bool",
                "false",
            ),
            (
                "privacy.credential_selective_only",
                Scope::Sync,
                "bool",
                "false",
            ),
            ("privacy.credential_stopped_ids", Scope::Sync, "json", "[]"),
            (
                "privacy.credential_disclosure_history",
                Scope::Device,
                "json",
                "[]",
            ),
        ];
        for (key, scope, kind, default_val) in expected {
            assert_eq!(lookup_meta(key), Some((scope, kind)), "key {key}");
            let entry = entries
                .iter()
                .find(|e| e.key == key)
                .unwrap_or_else(|| panic!("missing entry {key}"));
            assert_eq!(entry.scope, scope, "scope {key}");
            assert_eq!(entry.kind, kind, "kind {key}");
            assert_eq!(entry.default_value, default_val, "default {key}");
        }
        assert_eq!(
            lookup("notifications.availability").unwrap().allowed_values,
            Some(&["available", "focus", "dnd"][..])
        );
    }
}
