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
}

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

    pub const UI_ACTIVE_MODE: SettingKey<String> = SettingKey {
        key: "ui.active_mode",
        scope: Scope::Device,
        allowed_values: None,
        category: "Appearance",
        label: "Active mode",
        description: "Whether the app presents the learner or the instructor surface. \
                      Only instructor accounts can switch; one mode is active at a time.",
        default: || "learner".to_string(),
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

    // ── Cardano integration overrides ──────────────────────────
    pub const CARDANO_BLOCKFROST_KEY: SettingKey<String> = SettingKey {
        key: "cardano.blockfrost_project_id",
        scope: Scope::Device,
        allowed_values: None,
        category: "Cardano",
        label: "Blockfrost project id",
        description:
            "Optional per-device Blockfrost API key. When set, overrides the BLOCKFROST_PROJECT_ID env var.",
        default: || String::new(),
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
             hammering Blockfrost. Default 3600 (1 hour).",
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

    /// Device-local cache of the active profile's `did:key`. Written by
    /// `get_local_did` so the swarm event loop (which has no keystore
    /// access) can answer graph-fetch requests for its own owner.
    pub const IDENTITY_LOCAL_DID: SettingKey<String> = SettingKey {
        key: "identity.local_did",
        scope: Scope::Device,
        allowed_values: None,
        category: "Identity",
        label: "Local DID cache",
        description: "Cached did:key of the active profile (internal).",
        default: String::new,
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
            }
        }};
    }

    vec![
        entry!(GUARDIAN_START_SCREEN),
        entry!(GUARDIAN_HIGH_CONTRAST),
        entry!(UI_THEME),
        entry!(UI_MOTION),
        entry!(UI_HAPTICS),
        entry!(UI_ACTIVE_MODE),
        entry!(UI_SIDEBAR_COLLAPSED),
        entry!(UI_SIDEBAR_SECTIONS),
        entry!(UI_SKILL_GRAPH_VIEW),
        entry!(UI_SKILL_GRAPH_EXPANDED_VIEW),
        entry!(UI_KEYBOARD_SHORTCUTS),
        #[cfg(feature = "meaning-search-preview")]
        entry!(UI_SEARCH_PACK_OFFER_SEEN),
        entry!(SEARCH_REMEMBER_RECENT),
        entry!(SENTINEL_AI_SCORING),
        entry!(SENTINEL_PASTE_CLASSIFIER),
        entry!(SENTINEL_CAMERA_ENABLED),
        entry!(SENTINEL_KEYBOARD_ENABLED),
        entry!(NOTIFICATIONS_ENABLED),
        entry!(NOTIFICATIONS_PUSH_ENABLED),
        entry!(SYNC_AUTO),
        entry!(USER_LANGUAGE),
        entry!(UI_DISMISSED_LOCALE_NOTICES),
        entry!(VIDEO_DEFAULT_VOLUME),
        entry!(VIDEO_DEFAULT_MUTED),
        entry!(CARDANO_BLOCKFROST_KEY),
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
    check!(UI_ACTIVE_MODE);
    check!(UI_SIDEBAR_COLLAPSED);
    check!(UI_SIDEBAR_SECTIONS);
    check!(UI_SKILL_GRAPH_VIEW);
    check!(UI_SKILL_GRAPH_EXPANDED_VIEW);
    check!(UI_KEYBOARD_SHORTCUTS);
    #[cfg(feature = "meaning-search-preview")]
    check!(UI_SEARCH_PACK_OFFER_SEEN);
    check!(SEARCH_REMEMBER_RECENT);
    check!(SENTINEL_AI_SCORING);
    check!(SENTINEL_PASTE_CLASSIFIER);
    check!(SENTINEL_CAMERA_ENABLED);
    check!(SENTINEL_KEYBOARD_ENABLED);
    check!(NOTIFICATIONS_ENABLED);
    check!(NOTIFICATIONS_PUSH_ENABLED);
    check!(SYNC_AUTO);
    check!(USER_LANGUAGE);
    check!(UI_DISMISSED_LOCALE_NOTICES);
    check!(VIDEO_DEFAULT_VOLUME);
    check!(VIDEO_DEFAULT_MUTED);
    check!(CARDANO_BLOCKFROST_KEY);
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
    fn bool_round_trip() {
        assert_eq!(bool::from_setting_string("true"), Some(true));
        assert_eq!(bool::from_setting_string("false"), Some(false));
        assert_eq!(true.to_setting_string(), "true");
    }

    #[test]
    fn scope_round_trip() {
        assert_eq!(Scope::parse("sync"), Scope::Sync);
        assert_eq!(Scope::parse("device"), Scope::Device);
        assert_eq!(Scope::parse("nonsense"), Scope::Sync);
    }

    #[test]
    fn json_round_trip() {
        let v = JsonSetting(serde_json::json!({"a": 1, "b": [2, 3]}));
        let s = v.to_setting_string();
        let back = JsonSetting::from_setting_string(&s).unwrap();
        assert_eq!(back.0, v.0);
    }

    #[test]
    fn all_entries_includes_every_registered_key() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        assert!(entries.iter().any(|e| e.key == "ui.theme"));
        assert!(entries
            .iter()
            .any(|e| e.key == "sentinel.ai_scoring_enabled"));
        assert!(entries.iter().any(|e| e.key == "storage.quota_bytes"));
        // Default values surface even with no overrides.
        let theme = entries.iter().find(|e| e.key == "ui.theme").unwrap();
        assert_eq!(theme.current_value, "system");
        assert!(theme.is_default);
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
    fn locale_settings_registered() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        let lang = entries.iter().find(|e| e.key == "user.language").unwrap();
        assert_eq!(lang.current_value, "system");
        assert_eq!(lang.scope, Scope::Sync);
        let notices = entries
            .iter()
            .find(|e| e.key == "ui.dismissed_locale_notices")
            .unwrap();
        assert_eq!(notices.kind, "json");
        assert_eq!(notices.scope, Scope::Device);
        assert!(lookup_meta("ui.dismissed_locale_notices").is_some());
    }

    #[test]
    fn motion_preference_is_a_device_setting() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        let motion = entries.iter().find(|e| e.key == "ui.motion").unwrap();
        assert_eq!(motion.current_value, "system");
        assert_eq!(motion.scope, Scope::Device);
        assert_eq!(lookup_meta("ui.motion"), Some((Scope::Device, "string")));
    }

    /// Haptics stay on this device (a phone and a tablet can differ) and
    /// start on; the switch, not the motion level, silences them.
    #[test]
    fn haptics_preference_is_a_device_setting_on_by_default() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        let haptics = entries
            .iter()
            .find(|e| e.key == "ui.haptics")
            .expect("ui.haptics is registered");
        assert_eq!(haptics.current_value, "true");
        assert_eq!(haptics.scope, Scope::Device);
        assert_eq!(lookup_meta("ui.haptics"), Some((Scope::Device, "bool")));
    }

    /// The skills page's remembered graph view (Simple or Detailed)
    /// follows the learner across devices and starts on Simple.
    #[test]
    fn skill_graph_view_is_a_synced_preference_defaulting_to_simple() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        let view = entries
            .iter()
            .find(|e| e.key == "ui.skill_graph_view")
            .expect("ui.skill_graph_view is registered");
        assert_eq!(view.default_value, "simple");
        assert_eq!(view.current_value, "simple");
        assert_eq!(view.scope, Scope::Sync);
        assert_eq!(
            lookup_meta("ui.skill_graph_view"),
            Some((Scope::Sync, "string"))
        );
        // The closed value set lives on the key definition.
        assert_eq!(
            lookup("ui.skill_graph_view").and_then(|meta| meta.allowed_values),
            Some(&["simple", "detailed"][..])
        );
        assert_eq!(
            lookup("ui.theme").and_then(|meta| meta.allowed_values),
            None
        );
    }

    /// The graph expanded from the sidebar remembers its own view, with
    /// the same closed value set and default as the skills page.
    #[test]
    fn skill_graph_expanded_view_is_a_synced_preference_defaulting_to_simple() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);
        let view = entries
            .iter()
            .find(|e| e.key == "ui.skill_graph_expanded_view")
            .expect("ui.skill_graph_expanded_view is registered");
        assert_eq!(view.default_value, "simple");
        assert_eq!(view.current_value, "simple");
        assert_eq!(view.scope, Scope::Sync);
        assert_eq!(
            lookup_meta("ui.skill_graph_expanded_view"),
            Some((Scope::Sync, "string"))
        );
        assert_eq!(
            lookup("ui.skill_graph_expanded_view").and_then(|meta| meta.allowed_values),
            Some(&["simple", "detailed"][..])
        );
    }

    #[test]
    fn lookup_unknown_key_returns_none() {
        assert!(lookup_meta("totally.made_up").is_none());
        assert!(lookup_meta("ui.theme").is_some());
    }

    #[test]
    fn guardian_start_screen_and_high_contrast_are_registered() {
        let overrides = std::collections::HashMap::new();
        let entries = all_entries(&overrides);

        let start = entries
            .iter()
            .find(|e| e.key == "guardian.start_screen")
            .expect("guardian.start_screen is registered");
        assert_eq!(start.default_value, "notebooks");
        assert_eq!(start.current_value, "notebooks");
        assert_eq!(start.scope, Scope::Sync);
        assert_eq!(
            lookup_meta("guardian.start_screen"),
            Some((Scope::Sync, "string"))
        );
        assert_eq!(
            lookup("guardian.start_screen").and_then(|meta| meta.allowed_values),
            Some(&["notebooks", "planner"][..])
        );

        let contrast = entries
            .iter()
            .find(|e| e.key == "guardian.high_contrast")
            .expect("guardian.high_contrast is registered");
        assert_eq!(contrast.default_value, "false");
        assert_eq!(contrast.current_value, "false");
        assert_eq!(contrast.scope, Scope::Device);
        assert_eq!(
            lookup_meta("guardian.high_contrast"),
            Some((Scope::Device, "bool"))
        );
        assert_eq!(
            lookup("guardian.high_contrast").and_then(|meta| meta.allowed_values),
            None
        );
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
}
