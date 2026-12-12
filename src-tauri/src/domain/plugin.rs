//! Plugin domain types.
//!
//! Phase 1 of the community plugin system (see `docs/plugins.md`). A plugin is an
//! iroh blob with a signed manifest plus a `ui/` bundle that renders inside
//! a sandboxed iframe. In Phase 2 a `grader.wasm` is added for credential-
//! eligible assessments. For Phase 1 we only deal with interactive plugins,
//! so manifest parsing is the only authoritative contract the backend needs.
//!
//! The manifest shape is frozen at `api_version = "1"` — the permanence
//! guarantee requires a pinned manifest from 2026 to still parse in 2046.
//! New fields are always additive and optional.

use serde::{Deserialize, Serialize};

/// A capability a plugin can declare and that the host can enforce at the
/// sandbox boundary. Only the capabilities listed here are declarable in v1;
/// adding more requires a host release (the protocol-level allowlist is
/// the "no shell, no arbitrary net" invariant from the design doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginCapability {
    Microphone,
    Camera,
    Midi,
    Fullscreen,
    Clipboard,
    Storage,
    MlInference,
    /// The plugin may post learner submissions to the instructor's review inbox
    /// and provide its own review UI there (rendered with `mode: "review"`).
    /// Gates the generalized submit-for-review routing in the host — a plugin
    /// without this capability cannot land rows in the review queue.
    InstructorReview,
}

impl PluginCapability {
    pub fn as_str(self) -> &'static str {
        match self {
            PluginCapability::Microphone => "microphone",
            PluginCapability::Camera => "camera",
            PluginCapability::Midi => "midi",
            PluginCapability::Fullscreen => "fullscreen",
            PluginCapability::Clipboard => "clipboard",
            PluginCapability::Storage => "storage",
            PluginCapability::MlInference => "ml_inference",
            PluginCapability::InstructorReview => "instructor_review",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "microphone" => Some(Self::Microphone),
            "camera" => Some(Self::Camera),
            "midi" => Some(Self::Midi),
            "fullscreen" => Some(Self::Fullscreen),
            "clipboard" => Some(Self::Clipboard),
            "storage" => Some(Self::Storage),
            "ml_inference" => Some(Self::MlInference),
            "instructor_review" => Some(Self::InstructorReview),
            _ => None,
        }
    }
}

/// Kind of element a plugin provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    /// UI only. Progress-tracked, never credential-eligible.
    Interactive,
    /// Requires a deterministic WASM grader (Phase 2+). Credential
    /// eligibility is a separate host policy; today it requires exact
    /// bundled manifest and grader bytes.
    Graded,
}

/// When a plugin is stored on a device. Author-declared and covered by the
/// signed manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PluginScope {
    /// Installed for everyone at startup. MCQ is the only global built-in.
    #[default]
    Global,
    /// Installed on use: on enrolment in a course that requires it, when an
    /// author saves a lesson with it, when one of its activities opens, or
    /// when a hosted attempt needs it. Once installed it is shared by every
    /// course on the profile naming the same plugin (manifest id). Every
    /// built-in except MCQ is course-scoped.
    Course,
}

/// The signed manifest that identifies a plugin bundle. Parsed from
/// `manifest.json` inside the bundle directory.
///
/// The `manifest_sig_b64` field is populated separately from the bundle's
/// `manifest.sig` file during install — it is not part of the manifest JSON
/// itself because the signature is over the canonical JSON bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// `<short did:peer:4>#<slug>` — uniquely names the plugin within its author's DID.
    pub id: String,
    /// Semver. Human-facing; pinning is by CID.
    pub version: String,
    /// Host ABI version the plugin targets. Frozen at `"1"` for v1.
    pub api_version: String,
    /// Minimum host version required (semver).
    pub host_min_version: String,
    /// Display name.
    pub name: String,
    /// One-line summary.
    pub description: Option<String>,
    /// Short-form `did:peer:4zQm...` of the plugin author.
    pub author_did: String,
    /// Optional long-form `did:peer:4zQm...:z...` document committing to the
    /// author's four keys, used to verify `manifest.sig` offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_did_document: Option<String>,
    /// Which element kinds the plugin provides.
    pub kinds: Vec<PluginKind>,
    /// Offers a visual editor for public lesson content in author mode.
    #[serde(default)]
    pub authoring: bool,
    /// When the plugin is stored on a device: `Global` installs at startup,
    /// `Course` installs on use (see [`PluginScope`]). Author-declared,
    /// covered by the signed manifest. Defaults to `Global` so pre-scope
    /// manifests are unchanged.
    #[serde(default)]
    pub scope: PluginScope,
    /// Declared capabilities. Per-capability consent is required at runtime.
    #[serde(default)]
    pub capabilities: Vec<PluginCapability>,
    /// Optional grader reference (Phase 2+). Ignored in Phase 1 even if set.
    pub grader: Option<PluginGraderRef>,
    /// CID of the JSON Schema that describes the content payload. Optional.
    pub content_schema_cid: Option<String>,
    /// CID of the JSON Schema that describes the submission payload. Optional.
    pub submission_schema_cid: Option<String>,
    /// Taxonomy hints for discovery UI (Phase 3).
    #[serde(default)]
    pub subject_tags: Vec<String>,
    /// Advertised platform support matrix. Each string is one of
    /// `macos`, `windows`, `linux`, `ios`, `android`. An empty list is
    /// treated as "best effort everywhere" but the UI surfaces it.
    #[serde(default)]
    pub platforms: Vec<String>,
    /// Where store review finds the plugin's test record: the runs that back
    /// its platform claims (a URL or content hash). Optional.
    #[serde(default)]
    pub test_record: Option<String>,
    /// Relative path to a small icon inside the bundle (optional).
    pub icon_path: Option<String>,
    /// BLAKE3 (hex) of every executable, grader, UI, and supporting file in
    /// the bundle, keyed by bundle-relative path. Embedded built-ins may omit
    /// the map because their bytes are compiled into the trusted host binary;
    /// community installation requires a complete, non-empty map.
    ///
    /// Without it, `plugin_cid = BLAKE3(manifest.json)` identifies the
    /// manifest and nothing else — so two bundles with identical manifests,
    /// identical author signatures and identical CIDs could ship completely
    /// different `ui/index.html`, while any policy that named only
    /// `(plugin_cid, grader_cid)` would say nothing about the code the learner
    /// actually runs. `grader.wasm` is also required in this map even though
    /// `PluginGraderRef::blake3` independently covers it.
    #[serde(default)]
    pub files: Option<std::collections::BTreeMap<String, String>>,
    /// Relative path to the iframe entry HTML. Defaults to `ui/index.html`.
    #[serde(default = "default_entry")]
    pub entry: String,
    /// Optional external URL where users can donate to the plugin author.
    /// Surfaced as a button in the Settings → Plugins page.
    pub donate_url: Option<String>,
    /// Plugin ids this plugin depends on (`did:key:<author>#<slug>` each).
    /// When this plugin is installed the host installs every listed
    /// dependency first; uninstalling a still-depended-on plugin is refused.
    /// Additive/optional — empty for plugins with no dependencies.
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Author-declared user settings, rendered as a form on the plugin's
    /// settings page and delivered to the plugin in its `init` payload.
    /// Additive/optional — empty for plugins with no settings. See
    /// `plugins::settings` for the validation rules.
    #[serde(default)]
    pub settings: Vec<PluginSettingSpec>,
}

/// One setting a plugin declares in its manifest `settings` array.
///
/// `type` is kept as a string so a manifest naming a type this host does not
/// know still parses (forward compatibility): unknown types are skipped by the
/// settings page and never reach the plugin. Known types are listed in
/// [`PluginSettingType`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSettingSpec {
    /// Stable storage key, `[a-z0-9_]{1,40}`, unique within the manifest.
    pub key: String,
    /// `toggle`, `select`, `number`, `text`, or a host widget such as
    /// `speech_packs`.
    #[serde(rename = "type")]
    pub setting_type: String,
    /// Author-supplied label (plain text, not translated by the host).
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Default value; type depends on `type`. Optional: toggles default to
    /// `false`, selects to their first option, text to `""`, numbers to 0
    /// clamped into `min..=max`.
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// `select` choices.
    #[serde(default)]
    pub options: Vec<PluginSettingOption>,
    /// `number` bounds and step.
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    /// `text` maximum length in characters (default 200).
    #[serde(default)]
    pub max_length: Option<u32>,
    /// Extra search terms for the global Settings search.
    #[serde(default)]
    pub keywords: Vec<String>,
}

/// One choice of a `select` setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSettingOption {
    pub value: String,
    pub label: String,
}

/// The setting types this host understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginSettingType {
    Toggle,
    Select,
    Number,
    Text,
    /// Host widget: the pronunciation language-pack manager. Stores no value.
    SpeechPacks,
}

impl PluginSettingType {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "toggle" => Some(Self::Toggle),
            "select" => Some(Self::Select),
            "number" => Some(Self::Number),
            "text" => Some(Self::Text),
            "speech_packs" => Some(Self::SpeechPacks),
            _ => None,
        }
    }

    /// Whether settings of this type store a value the plugin receives.
    /// Host widgets render host UI and store nothing.
    pub fn has_value(self) -> bool {
        !matches!(self, Self::SpeechPacks)
    }
}

impl PluginSettingSpec {
    /// The known type, or `None` for a type this host does not understand.
    pub fn known_type(&self) -> Option<PluginSettingType> {
        PluginSettingType::parse(&self.setting_type)
    }
}

fn default_entry() -> String {
    "ui/index.html".to_string()
}

/// Reference to a Phase-2 WASM grader. Kept here so Phase 1 manifests can
/// already carry it forward without breaking the type — but Phase 1 does
/// not execute graders.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginGraderRef {
    pub cid: String,
    pub blake3: String,
    #[serde(default = "default_grader_entrypoint")]
    pub entrypoint: String,
}

fn default_grader_entrypoint() -> String {
    "grade".to_string()
}

/// A plugin installed on this node. Mirrors the `plugin_installed` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPlugin {
    /// BLAKE3 of the bundle's `manifest.json`: identifies this exact
    /// version on disk and is what credentials record. Stored references
    /// name the plugin by `plugin_id` instead.
    pub plugin_cid: String,
    /// The manifest `id` (`did:key:<author>#<slug>`), shared by every
    /// version of the plugin. See [`crate::plugins::identity`].
    pub plugin_id: String,
    /// Display name lifted from the manifest for convenience.
    pub name: String,
    pub version: String,
    pub author_did: String,
    /// Where the extracted bundle lives on disk. Absolute path, inside
    /// `app_data_dir/plugins/<plugin_cid>/`.
    pub install_path: String,
    /// How the plugin got here. `"local_file"` in Phase 1;
    /// `"p2p"` / `"builtin"` in later phases.
    pub source: String,
    /// Full manifest JSON as stored at install time. Re-parsing on load
    /// means the in-memory shape can evolve without re-encoding rows.
    pub manifest_json: String,
    /// Installed-at ISO timestamp.
    pub installed_at: String,
    /// Whether the plugin is currently enabled. Disabled plugins remain
    /// installed but the player refuses to mount them. Default true at
    /// install time; user toggles from the Settings → Plugins page.
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewReason {
    Conflict,
    Recommended,
    Escalated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewQueueItem {
    pub review_reason: Option<ReviewReason>,
    pub reviewer_did: Option<String>,
    pub course_id: Option<String>,
    pub review_type: String,
    pub review_course_id: Option<String>,
    pub id: String,
    pub activity_title: String,
    pub created_at: String,
}

/// One row in `plugin_irl_submissions` — a learner's submission to the
/// local instructor inbox for the IRL Review plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IrlSubmission {
    pub frozen_prompt: Option<String>,
    pub plugin_version: Option<String>,
    pub id: String,
    /// The reviewing plugin's manifest id.
    pub plugin_id: String,
    pub element_id: Option<String>,
    pub enrollment_id: Option<String>,
    pub learner_did: String,
    /// Opaque JSON: { files: [{name, mime, data_b64}], comment }
    pub submission_json: String,
    /// JSON array of skill tags the learner self-declared.
    pub skills_json: String,
    pub status: String,
    pub reviewer_did: Option<String>,
    pub score: Option<f64>,
    pub feedback: Option<String>,
    /// JSON object mapping skill tag → 0..=1 rating, set by the instructor.
    pub skill_ratings_json: Option<String>,
    pub created_at: String,
    pub reviewed_at: Option<String>,
    /// Course this submission belongs to, when resolvable. Scopes the row to an
    /// instructor's inbox. `None` for legacy rows / when it couldn't be derived.
    pub course_id: Option<String>,
}

/// A persisted per-plugin permission record. Mirrors `plugin_permissions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginPermissionRecord {
    /// Grants follow the plugin's manifest id across versions.
    pub plugin_id: String,
    pub capability: String,
    /// `"once"`, `"session"`, `"always"`.
    pub scope: String,
    pub granted_at: String,
    /// ISO timestamp; `None` for `"always"`.
    pub granted_until: Option<String>,
}

// ---- Phase 3: plugin discovery + DAO attestation ------------------------

/// Plugin announcement payload broadcast on `/alexandria/plugins/1.0`.
///
/// Authors send one of these per published plugin version. The full bundle
/// bytes are *not* on the gossip topic — only the manifest CID + summary
/// metadata. Receivers fetch the bundle on demand via the iroh blob store
/// when the user clicks Install.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginAnnouncement {
    pub plugin_cid: String,
    pub manifest_cid: String,
    pub author_did: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    pub description: Option<String>,
    pub kinds: Vec<PluginKind>,
    pub capabilities: Vec<PluginCapability>,
    pub subject_tags: Vec<String>,
    pub platforms: Vec<String>,
    pub has_grader: bool,
    pub grader_cid: Option<String>,
    /// Author-stamped publish time (ISO-8601). Receivers compare against
    /// any existing row to keep the latest announcement.
    pub announced_at: String,
}

/// A row in the local `plugin_catalog` table — what the discovery UI reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginCatalogEntry {
    pub plugin_cid: String,
    pub name: String,
    pub version: String,
    pub author_did: String,
    pub description: Option<String>,
    pub api_version: String,
    pub kinds: Vec<PluginKind>,
    pub capabilities: Vec<PluginCapability>,
    pub subject_tags: Vec<String>,
    pub platforms: Vec<String>,
    pub has_grader: bool,
    pub grader_cid: Option<String>,
    /// `"gossip"` | `"builtin"` | `"local"`.
    pub source: String,
    pub announced_at: String,
    pub last_seen_at: String,
    /// The author is a first-party publisher
    /// ([`crate::plugins::publisher::is_first_party`]). Derived on read, not
    /// stored; only as trustworthy as the entry's `author_did`.
    pub first_party: bool,
    /// The manifest `id` (`did:key:<author>#<slug>`) when this entry is a
    /// built-in shipped in this binary, read from its embedded manifest; `None`
    /// otherwise. Lets a link name a plugin across versions.
    pub plugin_id: Option<String>,
}
