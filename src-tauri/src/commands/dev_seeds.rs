use std::collections::BTreeSet;

use rusqlite::{params, params_from_iter, types::Value, Connection};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::crypto::hash::entity_id;
use crate::db::{bundled::bundled_snapshot, executor::DatabaseWorkload, Database};
use crate::demo_governance;
use crate::plugins::registry::PreparedGrader;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

use super::dev_seed_people as people;

/// Debug and `dev-seeding` builds. Everything meant only for developers asks
/// this; the test-data picker asks [`enabled`].
pub(crate) const fn development_build() -> bool {
    cfg!(any(debug_assertions, feature = "dev-seeding"))
}
/// Whether this build offers the test-data picker: every development build,
/// and published alphas on a test network. Stable releases, other prereleases
/// and mainnet builds never do.
pub(crate) fn enabled() -> bool {
    picker_available(
        development_build(),
        env!("CARGO_PKG_VERSION_PRE"),
        crate::network_profile::embedded_preprod().ok(),
    )
}
fn picker_available(
    development: bool,
    prerelease: &str,
    network: Option<&crate::network_profile::NetworkProfile>,
) -> bool {
    let alpha = prerelease == "alpha" || prerelease.starts_with("alpha.");
    development || (alpha && network.is_some_and(demo_governance::is_demo_network))
}
pub(super) fn require_enabled() -> Result<(), String> {
    if enabled() {
        Ok(())
    } else {
        Err("Test data is not available in this build".into())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedResource {
    pub id: String,
    pub title: String,
    pub category: String,
    pub description: String,
    pub dependencies: Vec<String>,
    pub installed: bool,
}
/// What Settings shows under Developer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeveloperAccess {
    /// The test-data picker.
    pub test_data: bool,
    /// The other developer tools, which published builds never have.
    pub tools: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedCatalog {
    pub enabled: bool,
    pub resources: Vec<SeedResource>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedResult {
    pub id: String,
    pub status: String,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeedPhase {
    Installing,
    Compiling,
    Completed,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedProgress {
    pub id: String,
    pub title: String,
    pub completed: usize,
    pub total: usize,
    pub phase: SeedPhase,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedDraft {
    pub id: String,
    pub title: String,
    pub body: String,
    pub subject_field_id: Option<String>,
}
const DRAFTS: &[(&str, &str, &str)] = &[
    ("algorithms", "When is a simple algorithm the better choice?", "Testing prompt: compare a straightforward solution with an optimized one. What input size makes the added complexity worthwhile? Replace this prompt with your own analysis before publishing."),
    ("web-state", "Where should application state live?", "Testing prompt: compare local component state, shared state, and server state. Describe a concrete example and the tradeoffs."),
    ("testing", "Which tests earn their maintenance cost?", "Testing prompt: share one regression that a focused test would catch. How would you avoid testing implementation details?"),
    ("accessibility", "What makes a form accessible?", "Testing prompt: review keyboard navigation, labels, validation messages, and focus. Add your own example before publishing."),
    ("cryptography", "How should applications explain key recovery?", "Testing prompt: discuss the usability and security tradeoffs of account recovery without sharing keys or recovery phrases."),
    ("learning", "What evidence demonstrates understanding?", "Testing prompt: compare recall questions, projects, and explanations. What would convince you that someone can apply a concept?"),
];

/// Proposal-style discussion drafts: one per bundled subject field, keyed by
/// the field so the composer preselects it. These are local drafts in the same
/// table as `DRAFTS`; there is no proposal, ballot or tally table to seed since
/// local governance was retired, and publishing still requires an accepted
/// topic credential. Row id is `proposal-{key}`; seed id is `proposal:{key}`.
pub(super) const PROPOSALS: &[(&str, &str, &str, &str)] = &[
    ("cs", "sf_cs", "Proposal: require a complexity note on every algorithm lesson", "Testing proposal: every published Computer Science lesson that introduces an algorithm should state its time and space complexity and one input size where it matters. Argue for or against, and say who reviews compliance. Replace this prompt with your own proposal before publishing."),
    ("cyber", "sf_cyber", "Proposal: add a responsible-disclosure module to every security course", "Testing proposal: Cybersecurity courses should include a short module on coordinated disclosure, legal boundaries and safe lab practice before any hands-on exploitation content. Describe what the module must cover and how instructors would show it."),
    ("data", "sf_data", "Proposal: publish the dataset provenance for graded data exercises", "Testing proposal: graded Data Science exercises should name their dataset source, licence and collection date. Discuss the burden on instructors and what to do with synthetic data."),
    ("design", "sf_design", "Proposal: adopt a shared accessibility checklist for design critiques", "Testing proposal: Design critiques and graded design submissions should use one shared checklist covering contrast, focus order, target size and copy. Propose the checklist items and who maintains them."),
    ("math", "sf_math", "Proposal: accept multiple valid proof styles in graded mathematics items", "Testing proposal: Mathematics graders should accept direct, contrapositive and inductive proofs where each is valid, with a published rubric for partial credit. Discuss how graders would be calibrated."),
    ("web", "sf_web", "Proposal: set a performance budget for published web development projects", "Testing proposal: Web Development capstone submissions should ship under an agreed performance budget measured on a mid-range phone. Propose the budget, the measurement tool and the exceptions process."),
    ("civics", "sf_civics", "Proposal: require a source list on civic engagement discussion posts", "Testing proposal: posts in Civic Engagement that make factual claims should link their sources, with moderators able to request them before a post is promoted. Discuss the trade-off between rigour and participation."),
    ("leadership", "sf_leadership", "Proposal: require a written decision record for team-wide changes", "Testing proposal: Leadership & Management courses should teach a short decision record (options, choice, reasons, who decided) and ask learners to write one for any change that affects a whole team. Discuss how long it should be and when it is overkill."),
    ("languages", "sf_languages", "Proposal: pair every spoken-English review task with a peer reviewer", "Testing proposal: Languages courses that ask learners to record speaking tasks should let a peer who has finished the course review them when no tutor is available, using the same pronunciation, fluency and grammar rubric. Discuss how peer reviews should count and how to keep them kind and useful."),
];

/// The demo council that **Community** shows on test networks. Its module owns
/// the people, proposals and votes; the picker only asks it to seed them.
pub(super) const COUNCIL: &str = "council:demo";

fn council_available() -> Result<bool, String> {
    crate::network_profile::embedded_preprod()
        .map(demo_governance::is_demo_network)
        .map_err(|e| e.to_string())
}

fn subject_field_name(conn: &Connection, id: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT name FROM subject_fields WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .map(Some)
    .or_else(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => Ok(None),
        e => Err(e.to_string()),
    })
}

fn exists(conn: &Connection, table: &str, column: &str, id: &str) -> Result<bool, String> {
    conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE {column}=?1)"),
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}
pub(super) fn owner(conn: &Connection) -> Result<String, String> {
    conn.query_row(
        "SELECT stake_address FROM local_identity WHERE id=1",
        [],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}
/// The `courses` row id a course, video course or tutorial seed installs.
pub(super) fn course_row_id(conn: &Connection, seed: &str) -> Result<String, String> {
    let (kind, key) = seed.split_once(':').ok_or("Invalid seed")?;
    let namespace = match kind {
        "video" => "example-video-course-v1",
        "tutorial" => "dev-seed-tutorial-v1",
        _ => "example-course-v1",
    };
    Ok(entity_id(&[namespace, &owner(conn)?, key]))
}
pub(super) fn classroom_row_id(conn: &Connection, seed: &str) -> Result<String, String> {
    let (kind, key) = seed.split_once(':').ok_or("Invalid seed")?;
    let owner = owner(conn)?;
    Ok(if kind == "joined-classroom" {
        people::joined_classroom_id(&owner, key)
    } else {
        entity_id(&["example-classroom-v1", &owner, key])
    })
}
pub(super) fn catalog(db: &Database) -> Result<Vec<SeedResource>, String> {
    let author = owner(db.conn())?;
    let mut items = vec![];
    let mut add = |id: String,
                   title: String,
                   category: &str,
                   description: String,
                   dependencies: Vec<String>,
                   installed: bool| {
        items.push(SeedResource {
            id,
            title,
            category: category.into(),
            description,
            dependencies,
            installed,
        });
    };
    let corpus: serde_json::Value =
        serde_json::from_str(include_str!("../../../demo-world/content/courses.json"))
            .map_err(|e| e.to_string())?;
    for c in corpus["courses"]
        .as_array()
        .ok_or("Invalid course corpus")?
        .iter()
        .filter(|c| c["kind"] == "course")
    {
        let id = c["id"].as_str().ok_or("Missing course ID")?;
        let mut dependencies: Vec<String> = match id {
            "course_plugin_demo" => vec![
                "plugin:music-reviews",
                "plugin:workout-assist",
                "plugin:model-explorer",
                "plugin:chart-maker",
                "plugin:language-lab",
                "plugin:irl-review",
                "plugin:editors",
            ],
            "course_english_hindi_101" => vec!["plugin:irl-review", "plugin:language-lab"],
            _ => vec![],
        }
        .into_iter()
        .map(str::to_owned)
        .collect();
        dependencies.extend(
            super::demo_courses::course_media(id == "course_plugin_demo", Some(id))?
                .iter()
                .map(|media_id| format!("media:{media_id}")),
        );
        add(
            format!("course:{id}"),
            c["title"].as_str().unwrap_or(id).into(),
            "Courses",
            c["description"].as_str().unwrap_or("").into(),
            dependencies,
            exists(
                db.conn(),
                "courses",
                "id",
                &entity_id(&["example-course-v1", &author, id]),
            )?,
        );
    }
    for tutorial in people::TUTORIALS {
        let id = format!("tutorial:{}", tutorial.key);
        let (title, description) = people::tutorial_summary(tutorial)?;
        let installed = exists(db.conn(), "courses", "id", &course_row_id(db.conn(), &id)?)?;
        add(
            id,
            format!("{title} (tutorial)"),
            "Courses",
            format!("Demo teaching team. {description}"),
            vec![format!("media:{}", tutorial.media_id)],
            installed,
        );
    }
    let resources: serde_json::Value =
        serde_json::from_str(include_str!("../../../demo-world/content/resources.json"))
            .map_err(|e| e.to_string())?;
    for (key, prefix, category, table, namespace, title_key) in [
        (
            "courses",
            "video",
            "Courses",
            "courses",
            "example-video-course-v1",
            "title",
        ),
        (
            "classrooms",
            "classroom",
            "Classes",
            "classrooms",
            "example-classroom-v1",
            "name",
        ),
        ("media", "media", "Media", "pins", "", "title"),
    ] {
        for r in resources[key].as_array().ok_or("Invalid resource corpus")? {
            let id = r["id"].as_str().ok_or("Missing resource ID")?;
            let deps = r["lesson_ids"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .filter_map(|v| v.as_str())
                        .map(|id| format!("media:{id}"))
                        .collect()
                })
                .unwrap_or_default();
            let (column, row_id) = if prefix == "media" {
                ("cid", super::demo_resources::media_cid(id)?)
            } else {
                ("id", entity_id(&[namespace, &author, id]))
            };
            add(
                format!("{prefix}:{id}"),
                r[title_key].as_str().unwrap_or(id).into(),
                category,
                r["description"]
                    .as_str()
                    .unwrap_or("Bundled local teaching video with synthetic narration.")
                    .into(),
                deps,
                exists(db.conn(), table, column, &row_id)?,
            );
        }
    }
    for room in people::JOINED_CLASSROOMS {
        let state = people::joined_classroom_state(db.conn(), &author, room.key)?;
        let description = if state == people::JoinedClassroomState::MissingHistory {
            format!("{} Adds the channel history missing from your earlier copy. Keeps its members and messages.", room.description)
        } else {
            format!("{} Includes local channel history.", room.description)
        };
        add(
            format!("joined-classroom:{}", room.key),
            room.name.into(),
            "Classes",
            description,
            vec![],
            state == people::JoinedClassroomState::Complete,
        );
    }
    for video in super::demo_resources::lesson_videos()? {
        let cid = super::demo_resources::media_cid(&video.id)?;
        add(
            format!("media:{}", video.id),
            video.title,
            "Media",
            super::demo_resources::media_summary(&video.id)?,
            vec![],
            exists(db.conn(), "pins", "cid", &cid)?,
        );
    }
    for r in resources["media"]
        .as_array()
        .ok_or("Invalid media corpus")?
    {
        let id = r["id"].as_str().ok_or("Missing media ID")?;
        if let Ok(bytes) = super::demo_resources::thumbnail_bytes(id) {
            let cid = blake3::hash(bytes).to_hex().to_string();
            add(
                format!("thumbnail:{id}"),
                format!("{} — thumbnail", r["title"].as_str().unwrap_or(id)),
                "Media",
                "Bundled JPEG thumbnail.".into(),
                vec![],
                exists(db.conn(), "pins", "cid", &cid)?,
            );
        }
    }
    for b in crate::plugins::builtins::BUILTIN_PLUGINS {
        let manifest = crate::plugins::manifest::parse_and_validate(b.manifest_json)?;
        let deps = manifest
            .dependencies
            .iter()
            .map(|id| {
                crate::plugins::builtins::BUILTIN_PLUGINS
                    .iter()
                    .find(|b| {
                        crate::plugins::manifest::parse_and_validate(b.manifest_json)
                            .is_ok_and(|m| m.id == *id)
                    })
                    .map(|b| format!("plugin:{}", b.slug))
                    .ok_or_else(|| format!("Unbundled dependency: {id}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let cid = crate::plugins::verifier::compute_plugin_cid(b.manifest_json);
        add(
            format!("plugin:{}", b.slug),
            manifest.name,
            "Plugins",
            "Exact bundled plugin and grader bytes.".into(),
            deps,
            crate::plugins::registry::get_installed(db, &cid)?.is_some(),
        );
    }
    let source = bundled_snapshot()?;
    for (table, prefix, category) in [
        ("question_banks", "bank", "Assessments"),
        ("goal_templates", "goal", "Core data"),
    ] {
        let mut stmt = source
            .conn()
            .prepare(&format!("SELECT id,label FROM {table} ORDER BY label"))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, title) = row.map_err(|e| e.to_string())?;
            add(
                format!("{prefix}:{id}"),
                title,
                category,
                if prefix == "bank" {
                    "Question bank and assessment items. No attempts or credentials."
                } else {
                    "Bundled goal template. No learner progress."
                }
                .into(),
                vec![],
                exists(db.conn(), table, "id", &id)?,
            );
        }
    }
    for (id, title, body) in DRAFTS {
        add(
            format!("draft:{id}"),
            (*title).into(),
            "Discussions",
            (*body).into(),
            vec![],
            exists(db.conn(), "developer_discussion_drafts", "id", id)?,
        );
    }
    for thread in people::THREADS {
        let field_name =
            subject_field_name(db.conn(), thread.field)?.unwrap_or_else(|| thread.field.into());
        add(
            format!("thread:{}", thread.key),
            thread.example_title(),
            "Discussions",
            format!("{field_name} · Example post with demo authors, comments and votes. Stays on this device."),
            vec![],
            exists(
                db.conn(),
                "discussion_items",
                "id",
                &people::thread_id(thread.key),
            )?,
        );
    }
    for call in people::CALLS {
        add(
            format!("call:{}", call.key),
            call.title.into(),
            "Tutoring",
            "Finished example call with a demo host or guests.".into(),
            vec![],
            exists(
                db.conn(),
                "tutoring_sessions",
                "id",
                &people::call_id(call.key),
            )?,
        );
    }
    for (key, field, title, body) in PROPOSALS {
        let field_name = subject_field_name(db.conn(), field)?.unwrap_or_else(|| (*field).into());
        add(
            format!("proposal:{key}"),
            (*title).into(),
            "Proposal drafts",
            format!("{field_name} · {body}"),
            vec![],
            exists(
                db.conn(),
                "developer_discussion_drafts",
                "id",
                &format!("proposal-{key}"),
            )?,
        );
    }
    if council_available()? {
        add(
            COUNCIL.into(),
            "Community council (demo)".into(),
            "Governance",
            "Five demo seats and four example proposals: in discussion, voting, passed and rejected. Stays on this device and changes nothing real.".into(),
            vec![],
            demo_governance::is_seeded(db.conn()).map_err(|e| e.to_string())?,
        );
    }
    Ok(items)
}
pub(super) fn plan(
    items: &[SeedResource],
    selected: &[String],
) -> Result<Vec<SeedResource>, String> {
    fn visit(
        id: &str,
        items: &[SeedResource],
        visiting: &mut BTreeSet<String>,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<SeedResource>,
    ) -> Result<(), String> {
        if seen.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.into()) {
            return Err("Seed dependency cycle".into());
        }
        let item = items
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("Unknown seed: {id}"))?;
        for dep in &item.dependencies {
            visit(dep, items, visiting, seen, out)?;
        }
        visiting.remove(id);
        seen.insert(id.into());
        out.push(item.clone());
        Ok(())
    }
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for id in selected {
        visit(id, items, &mut BTreeSet::new(), &mut seen, &mut out)?;
    }
    Ok(out)
}

// Copies only rows from our embedded, migrated fixture, never caller-supplied SQL.
fn copy_rows(
    source: &Connection,
    dest: &Connection,
    table: &str,
    filter: &str,
    id: &str,
) -> Result<(), String> {
    let mut stmt = source
        .prepare(&format!("SELECT * FROM {table} WHERE {filter}"))
        .map_err(|e| e.to_string())?;
    let count = stmt.column_count();
    let columns = stmt
        .column_names()
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(",");
    let placeholders = vec!["?"; count].join(",");
    let insert = format!("INSERT OR IGNORE INTO {table} ({columns}) VALUES ({placeholders})");
    let rows = stmt
        .query_map([id], |r| {
            (0..count)
                .map(|i| r.get::<_, Value>(i))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        dest.execute(&insert, params_from_iter(row.map_err(|e| e.to_string())?))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[cfg(test)]
pub(super) fn install(
    db: &Database,
    plugins_dir: &std::path::Path,
    item: &SeedResource,
) -> Result<(), String> {
    install_prepared(
        db,
        plugins_dir,
        crate::plugins::files::test_store(),
        item,
        None,
    )
}

fn install_prepared(
    db: &Database,
    plugins_dir: &std::path::Path,
    store: &crate::plugins::files::DeviceStore,
    item: &SeedResource,
    prepared: Option<&PreparedGrader>,
) -> Result<(), String> {
    let (kind, id) = item.id.split_once(':').ok_or("Invalid seed ID")?;
    match kind {
        "course" => {
            super::demo_courses::import_selected(db.conn(), id == "course_plugin_demo", Some(id))?;
            people::credit_course(db.conn(), &item.id, &course_row_id(db.conn(), &item.id)?)?;
        }
        "video" | "classroom" | "media" | "thumbnail" => {
            super::demo_resources::install_selected_rows(db.conn(), Some(&item.id))?;
            if kind == "video" {
                people::credit_course(db.conn(), &item.id, &course_row_id(db.conn(), &item.id)?)?;
            } else if kind == "classroom" {
                people::credit_classroom(
                    db.conn(),
                    &item.id,
                    &classroom_row_id(db.conn(), &item.id)?,
                )?;
            }
        }
        "tutorial" => {
            people::install_tutorial(db.conn(), id, &course_row_id(db.conn(), &item.id)?)?
        }
        "joined-classroom" => people::install_joined_classroom(db.conn(), id)?,
        "thread" => people::install_thread(db.conn(), id)?,
        "call" => people::install_call(db.conn(), id)?,
        "plugin" => {
            let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
                .iter()
                .find(|b| b.slug == id)
                .ok_or("Unknown plugin")?;
            crate::plugins::registry::install_builtin_prepared(
                db,
                plugins_dir,
                store,
                bundle,
                prepared,
            )?;
            let manifest = crate::plugins::manifest::parse_and_validate(bundle.manifest_json)?;
            let cid = crate::plugins::verifier::compute_plugin_cid(bundle.manifest_json);
            let announcement = crate::plugins::catalog::announcement_from_manifest(
                &cid,
                &manifest,
                &chrono::Utc::now().to_rfc3339(),
            );
            crate::plugins::catalog::upsert_announcement(db, &announcement, "builtin")?;
        }
        "bank" | "goal" => {
            let source = bundled_snapshot()?;
            crate::db::with_transaction(db.conn(), || {
                if kind == "goal" {
                    copy_rows(source.conn(), db.conn(), "goal_templates", "id=?1", id)?;
                } else {
                    copy_rows(source.conn(), db.conn(), "question_banks", "id=?1", id)?;
                    copy_rows(
                        source.conn(),
                        db.conn(),
                        "assessment_items",
                        "bank_id=?1",
                        id,
                    )?;
                    copy_rows(
                        source.conn(),
                        db.conn(),
                        "assessment_item_skills",
                        "item_id IN (SELECT id FROM assessment_items WHERE bank_id=?1)",
                        id,
                    )?;
                }
                Ok(())
            })?;
        }
        "draft" => {
            let (_, title, body) = DRAFTS.iter().find(|d| d.0 == id).ok_or("Unknown draft")?;
            db.conn().execute("INSERT OR IGNORE INTO developer_discussion_drafts (id,title,body) VALUES (?1,?2,?3)", params![id,title,body]).map_err(|e| e.to_string())?;
        }
        "proposal" => {
            let (_, field, title, body) = PROPOSALS
                .iter()
                .find(|p| p.0 == id)
                .ok_or("Unknown proposal")?;
            if !exists(db.conn(), "subject_fields", "id", field)? {
                return Err(format!("Subject field {field} is not installed"));
            }
            db.conn().execute("INSERT OR IGNORE INTO developer_discussion_drafts (id,title,body,subject_field_id) VALUES (?1,?2,?3,?4)", params![format!("proposal-{id}"),title,body,field]).map_err(|e| e.to_string())?;
        }
        "council" => {
            if item.id != COUNCIL || !council_available()? {
                return Err("The demo council is not available on this network".into());
            }
            crate::db::with_transaction(db.conn(), || {
                demo_governance::ensure_seeded(db.conn(), chrono::Utc::now().timestamp())
                    .map_err(|e| e.to_string())
            })?;
        }
        _ => return Err("Unknown seed kind".into()),
    }
    Ok(())
}

/// Constant for a build, so opening Settings does not read the catalogue.
#[tauri::command]
pub fn developer_access() -> DeveloperAccess {
    DeveloperAccess {
        test_data: enabled(),
        tools: development_build(),
    }
}
#[tauri::command]
pub async fn dev_seed_catalog(state: State<'_, AppState>) -> Result<SeedCatalog, String> {
    if !enabled() {
        return Ok(SeedCatalog {
            enabled: false,
            resources: vec![],
        });
    }
    let resources = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "dev_seeds.catalog",
            catalog,
        )
        .await?;
    Ok(SeedCatalog {
        enabled: true,
        resources,
    })
}
#[tauri::command]
pub async fn dev_seed_plan(
    state: State<'_, AppState>,
    selected: Vec<String>,
) -> Result<Vec<SeedResource>, String> {
    require_enabled()?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "dev_seeds.plan",
            move |db| plan(&catalog(db)?, &selected),
        )
        .await
}
#[tauri::command]
pub async fn dev_seed_run(
    state: State<'_, AppState>,
    selected: Vec<String>,
    on_progress: Channel<SeedProgress>,
) -> Result<Vec<SeedResult>, String> {
    require_enabled()?;
    let items = state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "dev_seeds.validate",
            move |db| plan(&catalog(db)?, &selected),
        )
        .await?;
    let plugins_dir = state.plugins_dir()?;
    let store = super::plugins::device_store(&state)?;
    let mut results = vec![];
    let mut failed = BTreeSet::new();
    let total = items.len();
    for item in items {
        if !state.profile_lease().is_current() {
            return Err("Profile session is locked or has changed".into());
        }
        let id = item.id.clone();
        let started = std::time::Instant::now();
        let report = |completed, phase| {
            let _ = on_progress.send(SeedProgress {
                id: id.clone(),
                title: item.title.clone(),
                completed,
                total,
                phase,
            });
        };
        report(results.len(), SeedPhase::Installing);
        let result = async {
            if item.dependencies.iter().any(|id| failed.contains(id)) {
                return Err("A required resource failed. Retry after resolving its error.".into());
            }
            let prepared = if let Some(slug) = id.strip_prefix("plugin:") {
                let bundle = crate::plugins::builtins::BUILTIN_PLUGINS
                    .iter()
                    .find(|bundle| bundle.slug == slug)
                    .ok_or("Unknown plugin")?;
                let cid = crate::plugins::verifier::compute_plugin_cid(bundle.manifest_json);
                let existing = state
                    .db_executor
                    .execute(
                        DatabaseWorkload::Instructor,
                        state.profile_lease(),
                        "dev_seeds.plugin-status",
                        move |db| Ok(crate::plugins::registry::get_installed(db, &cid)?.is_some()),
                    )
                    .await?;
                if existing {
                    return Ok("kept".to_string());
                }
                super::plugins::fetch_screen(&state, bundle).await?;
                if let Some(bytes) = bundle.grader_wasm {
                    report(results.len(), SeedPhase::Compiling);
                    let lease = state.profile_lease();
                    let prepared = tokio::task::spawn_blocking(move || {
                        if !lease.is_current() {
                            return Err("Profile session is locked or has changed".to_string());
                        }
                        let prepared = crate::plugins::registry::prepare_grader(bytes);
                        if !lease.is_current() {
                            return Err("Profile session is locked or has changed".to_string());
                        }
                        Ok(prepared)
                    })
                    .await
                    .map_err(|e| format!("Grader preparation failed: {e}"))??;
                    report(results.len(), SeedPhase::Installing);
                    Some(prepared)
                } else {
                    None
                }
            } else {
                None
            };
            // Repair an evicted blob even when its pin row is still present.
            let bytes = if let Some(media_id) = id.strip_prefix("media:") {
                Some(super::demo_resources::media_bytes(media_id)?)
            } else if let Some(thumbnail_id) = id.strip_prefix("thumbnail:") {
                Some(super::demo_resources::thumbnail_bytes(thumbnail_id)?)
            } else {
                None
            };
            if let Some(bytes) = bytes {
                let cid = blake3::hash(bytes).to_hex().to_string();
                if !crate::content_store::content::has(&state.content_node, &cid)
                    .await
                    .map_err(|e| e.to_string())?
                {
                    crate::content_store::content::add_bytes_unencrypted(
                        &state.content_node,
                        bytes,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                }
            }
            let dir = plugins_dir.clone();
            let store = store.clone();
            let item = item.clone();
            state
                .db_executor
                .execute(
                    DatabaseWorkload::Instructor,
                    state.profile_lease(),
                    "dev_seeds.install",
                    move |db| {
                        let existing = catalog(db)?
                            .into_iter()
                            .find(|r| r.id == item.id)
                            .ok_or("Resource no longer available")?
                            .installed;
                        if !existing {
                            install_prepared(db, &dir, &store, &item, prepared.as_ref())?;
                        }
                        Ok(if existing { "kept" } else { "added" }.to_string())
                    },
                )
                .await
        }
        .await;
        report(results.len() + 1, SeedPhase::Completed);
        log::info!(
            "seed {id} completed in {:?}: {}",
            started.elapsed(),
            result.as_deref().unwrap_or("failed")
        );
        match result {
            Ok(status) => results.push(SeedResult {
                id,
                status,
                error: None,
            }),
            Err(error) => {
                failed.insert(id.clone());
                results.push(SeedResult {
                    id,
                    status: "failed".into(),
                    error: Some(error),
                });
            }
        }
    }
    Ok(results)
}
#[tauri::command]
pub async fn dev_seed_drafts(state: State<'_, AppState>) -> Result<Vec<SeedDraft>, String> {
    require_enabled()?;
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "dev_seeds.drafts",
            |db| {
                let mut stmt = db
                    .conn()
                    .prepare("SELECT id,title,body,subject_field_id FROM developer_discussion_drafts ORDER BY title")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok(SeedDraft {
                            id: r.get(0)?,
                            title: r.get(1)?,
                            body: r.get(2)?,
                            subject_field_id: r.get(3)?,
                        })
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile(author: &str) -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_foundation(db.conn()).unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id,stake_address,payment_address,display_name,username,visibility) VALUES (1,?1,'key','Local Tester','local_tester','public')",
                [author],
            )
            .unwrap();
        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            format!("did:peer:4test-{author}"),
        )
        .unwrap();
        db
    }
    fn query<T: rusqlite::types::FromSql>(db: &Database, sql: &str) -> T {
        db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }
    fn count(db: &Database, table: &str) -> i64 {
        db.conn()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
    #[test]
    fn selected_seeds_resolve_dependencies_preserve_edits_and_isolate_profiles() {
        let first = profile("first");
        let second = profile("second");
        let dir = tempfile::tempdir().unwrap();
        let items = catalog(&first).unwrap();
        assert_eq!(count(&first, "question_banks"), 0);
        assert!(plan(&items, &["bogus".into()]).is_err());
        let selected = plan(
            &items,
            &[
                "video:algorithm-video-lab".into(),
                "course:course_plugin_demo".into(),
                "bank:qb_js".into(),
                "draft:testing".into(),
            ],
        )
        .unwrap();
        assert!(selected.iter().any(|r| r.id == "media:binary-search"));
        let editor = selected
            .iter()
            .position(|r| r.id == "plugin:editor-javascript")
            .unwrap();
        let collection = selected
            .iter()
            .position(|r| r.id == "plugin:editors")
            .unwrap();
        assert!(editor < collection);
        for item in &selected {
            install(&first, dir.path(), item).unwrap();
        }
        assert_eq!(count(&first, "courses"), 2);
        assert_eq!(count(&first, "question_banks"), 1);
        assert_eq!(count(&first, "assessment_items"), 4);
        assert_eq!(count(&first, "developer_discussion_drafts"), 1);
        assert_eq!(count(&second, "courses"), 0);
        assert_eq!(count(&second, "developer_discussion_drafts"), 0);
        first
            .conn()
            .execute("UPDATE courses SET title='My edited course'", [])
            .unwrap();
        for item in &selected {
            install(&first, dir.path(), item).unwrap();
        }
        assert_eq!(count(&first, "courses"), 2);
        assert!(first
            .conn()
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM courses WHERE title != 'My edited course')",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
        assert!(plan(
            &catalog(&first).unwrap(),
            &selected.iter().map(|i| i.id.clone()).collect::<Vec<_>>()
        )
        .unwrap()
        .iter()
        .all(|i| i.installed));
        assert_eq!(count(&first, "assessment_attempts"), 0);
    }
    #[test]
    fn a_course_brings_its_own_videos_and_no_others() {
        let db = profile("videos");
        let dir = tempfile::tempdir().unwrap();
        let items = catalog(&db).unwrap();
        let media = |id: &str| -> Vec<String> {
            let mut media: Vec<_> = plan(&items, &[id.into()])
                .unwrap()
                .into_iter()
                .filter(|i| i.category == "Media")
                .map(|i| i.id)
                .collect();
            media.sort();
            media
        };
        let english = media("course:course_english_hindi_101");
        assert_eq!(english.len(), 21);
        assert!(english.iter().all(|id| id.starts_with("media:eng_v_")));
        for item in items
            .iter()
            .filter(|i| i.id.starts_with("course:") || i.id.starts_with("tutorial:"))
        {
            assert!(!media(&item.id).is_empty(), "{} has no video", item.id);
        }
        assert_eq!(media("course:course_ux_design"), ["media:ov_typing_search"]);
        assert_eq!(media("tutorial:aes"), ["media:ov_xor_key"]);

        for item in plan(&items, &["tutorial:aes".into()]).unwrap() {
            install(&db, dir.path(), &item).unwrap();
        }
        let unpinned: i64 = query(&db, "SELECT count(*) FROM course_elements WHERE element_type='video' AND content_cid NOT IN (SELECT cid FROM pins)");
        assert_eq!(unpinned, 0);
        let lessons: String = query(&db, "SELECT group_concat(element_type) FROM (SELECT element_type FROM course_elements ORDER BY position)");
        assert_eq!(lessons, "video,text");
        assert_eq!(count(&db, "pins"), 1);
    }

    #[test]
    fn everything_installs_without_publication_or_fabricated_authority() {
        let db = profile("all-resources");
        let dir = tempfile::tempdir().unwrap();
        let items = catalog(&db).unwrap();
        let selected = plan(
            &items,
            &items.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
        )
        .unwrap();
        for item in &selected {
            install(&db, dir.path(), item).unwrap();
        }
        assert_eq!(count(&db, "courses"), 19);
        assert_eq!(count(&db, "classrooms"), 6);
        assert_eq!(
            count(&db, "plugin_installed"),
            crate::plugins::builtins::BUILTIN_PLUGINS.len() as i64
        );
        assert_eq!(count(&db, "question_banks"), 25);
        assert_eq!(count(&db, "developer_discussion_drafts"), 15);
        assert_eq!(count(&db, "discussion_items"), 39);
        assert_eq!(count(&db, "tutoring_sessions"), 4);
        assert_eq!(count(&db, "demo_governance_proposals"), 4);
        assert_eq!(count(&db, "discussion_events"), 0);
        assert_eq!(count(&db, "classroom_outbox"), 0);
        assert_eq!(count(&db, "assessment_attempts"), 0);
        assert_eq!(count(&db, "credentials"), 0);
        assert_eq!(count(&db, "enrollments"), 0);
        assert_eq!(count(&db, "peer_profiles"), 0);
        assert!(catalog(&db).unwrap().iter().all(|i| i.installed));
    }

    fn install_all(db: &Database) {
        let dir = tempfile::tempdir().unwrap();
        let items = catalog(db).unwrap();
        for item in plan(
            &items,
            &items.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
        )
        .unwrap()
        {
            install(db, dir.path(), &item).unwrap();
        }
    }
    const PEOPLE_TABLES: &[&str] = &[
        "courses",
        "course_chapters",
        "course_elements",
        "classrooms",
        "classroom_members",
        "classroom_channels",
        "classroom_messages",
        "discussion_items",
        "discussion_votes",
        "tutoring_sessions",
    ];

    #[test]
    fn seeded_classrooms_stay_off_the_classroom_sync() {
        use crate::classroom::sync;
        let db = profile("people");
        install_all(&db);
        assert_eq!(
            count(&db, "classrooms"),
            query::<i64>(
                &db,
                "SELECT count(*) FROM classrooms WHERE owner_key IS NULL AND id_nonce IS NULL"
            ),
            "no seeded classroom has an owner key to sync under"
        );
        assert_eq!(
            query::<i64>(
                &db,
                "SELECT count(*) FROM classroom_group_keys k JOIN classrooms c ON c.id = k.classroom_id \
                 WHERE c.owner_did != 'did:peer:4test-people'"
            ),
            0,
            "a classroom a demo person runs holds no group key"
        );
        assert!(sync::wanted_topics(db.conn(), "did:peer:4test-people")
            .unwrap()
            .is_empty());
        let wallet = crate::crypto::wallet::generate_wallet().unwrap();
        let mut keys = sync::LocalKeys::from_wallet(&wallet);
        keys.did = "did:peer:4test-people".into();
        let events = sync::plan(
            db.conn(),
            &keys,
            &mut sync::Pacing::default(),
            sync::now_secs(),
        )
        .unwrap();
        assert!(events.is_empty(), "nothing is announced or requested");
        assert_eq!(
            members_with_username(&db),
            vec![
                ("amara_okafor".to_string(), Some("Amara Okafor".to_string())),
                ("ravi_k".to_string(), None)
            ]
        );
    }

    fn members_with_username(db: &Database) -> Vec<(String, Option<String>)> {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT DISTINCT username, display_name FROM classroom_members \
                 WHERE username IN ('amara_okafor', 'ravi_k') ORDER BY username",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn demo_people_show_on_cards_and_reseeding_never_duplicates() {
        let db = profile("people");
        install_all(&db);
        let before: Vec<i64> = PEOPLE_TABLES.iter().map(|t| count(&db, t)).collect();
        install_all(&db);
        let after: Vec<i64> = PEOPLE_TABLES.iter().map(|t| count(&db, t)).collect();
        assert_eq!(before, after, "re-running every seed adds no rows");

        let courses =
            |sql: &str| -> i64 { query(&db, &format!("SELECT count(*) FROM courses WHERE {sql}")) };
        assert_eq!(courses("json_array_length(co_instructors_json) = 1"), 10);
        assert_eq!(
            courses("json_array_length(co_instructors_json) >= 3"),
            2,
            "two cards show +N"
        );
        assert_eq!(
            courses("author_address != 'people'"),
            4,
            "four courses are someone else's"
        );
        assert_eq!(
            courses("author_address != 'people' AND creator_did IS NOT NULL"),
            0
        );
        assert_eq!(courses("kind = 'tutorial'"), 7);
        assert_eq!(
            courses("kind = 'tutorial' AND author_address != 'people'"),
            1
        );
        let ml: (String, String) = db
            .conn()
            .query_row(
                "SELECT author_name, author_username FROM courses WHERE title LIKE 'Machine Learning%'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(ml, ("Mei Lin".into(), "meilin".into()));
        let roster: Vec<crate::domain::people::PersonRef> = serde_json::from_str(&query::<String>(
            &db,
            "SELECT co_instructors_json FROM courses WHERE json_array_length(co_instructors_json) = 4",
        ))
        .unwrap();
        assert!(roster
            .iter()
            .any(|p| p.display_name.is_none() && p.username.as_deref() == Some("ravi_k")));
        assert!(roster
            .iter()
            .any(|p| p.display_name.is_none() && p.username.is_none()));
        assert!(roster
            .iter()
            .all(|p| p.did.as_deref().is_some_and(people::is_placeholder_did)));

        let members = |sql: &str| -> i64 {
            query(
                &db,
                &format!("SELECT count(*) FROM classroom_members WHERE {sql}"),
            )
        };
        assert_eq!(
            query::<i64>(&db, "SELECT max(n) FROM (SELECT count(*) n FROM classroom_members WHERE role='moderator' GROUP BY classroom_id)"),
            2
        );
        assert_eq!(
            members("did = 'did:peer:4test-people' AND role = 'member'"),
            3
        );
        assert_eq!(
            query::<i64>(
                &db,
                "SELECT count(*) FROM classrooms WHERE owner_did != 'did:peer:4test-people'"
            ),
            3
        );

        let threads =
            crate::db::discussions::list(db.conn(), "did:peer:4test-people", None, None, "new", 0)
                .unwrap();
        assert_eq!(threads.len(), people::THREADS.len());
        assert!(threads
            .iter()
            .any(|t| t.author_did == "did:peer:4test-people"));
        assert!(threads
            .iter()
            .any(|t| t.score == 31 && t.my_vote == 1 && t.comment_count == 4));
        assert!(threads.iter().any(|t| t.score < 0));
        assert!(threads
            .iter()
            .all(|t| crate::db::discussions::is_local_example(db.conn(), &t.id).unwrap()));
        assert!(
            query::<i64>(
                &db,
                "SELECT count(DISTINCT author_did) FROM discussion_items"
            ) >= 6,
            "several people write posts and comments"
        );

        assert_eq!(
            query::<i64>(
                &db,
                "SELECT count(*) FROM tutoring_sessions WHERE host_did = 'did:peer:4test-people'"
            ),
            1
        );
        assert_eq!(
            query::<i64>(&db, "SELECT count(*) FROM tutoring_sessions WHERE host_did IS NOT NULL AND host_did != 'did:peer:4test-people'"),
            0
        );
        assert_eq!(count(&db, "discussion_events"), 0);
        assert_eq!(count(&db, "peer_profiles"), 0);
        assert_eq!(count(&db, "credentials"), 0);
        assert_eq!(count(&db, "enrollments"), 0);
    }

    #[test]
    fn selective_conversation_examples_are_visible_and_local() {
        let db = profile("conversations");
        let dir = tempfile::tempdir().unwrap();
        let selected = plan(
            &catalog(&db).unwrap(),
            &[
                "thread:feedback-with-a-retry".into(),
                "joined-classroom:field-notes".into(),
            ],
        )
        .unwrap();
        assert_eq!(selected.len(), 2);
        for item in &selected {
            install(&db, dir.path(), item).unwrap();
            install(&db, dir.path(), item).unwrap();
        }

        let thread = people::thread_id("feedback-with-a-retry");
        let items = crate::db::discussions::list(
            db.conn(),
            "did:peer:4test-conversations",
            Some(&thread),
            Some("sf_leadership"),
            "new",
            0,
        )
        .unwrap();
        let root = items.iter().find(|item| item.id == thread).unwrap();
        assert!(root.content.as_ref().unwrap().title.ends_with("(Example)"));
        assert_eq!(root.comment_count, 6);
        assert!(items
            .iter()
            .any(|item| item.score == 2 && item.id != thread));
        for item in items.iter().filter(|item| item.id != thread) {
            let parent = items
                .iter()
                .find(|p| Some(&p.id) == item.parent_id.as_ref())
                .unwrap();
            assert!(parent.created_at < item.created_at);
        }
        assert!(items.iter().any(|item| {
            let parent = items
                .iter()
                .find(|p| Some(&p.id) == item.parent_id.as_ref());
            parent.is_some_and(|p| {
                items.iter().any(|grandparent| {
                    Some(&grandparent.id) == p.parent_id.as_ref() && grandparent.parent_id.is_some()
                })
            })
        }));
        assert!(items.iter().all(|item| {
            people::is_placeholder_did(&item.author_did)
                && crate::db::discussions::is_local_example(db.conn(), &item.id).unwrap()
        }));
        assert_eq!(count(&db, "discussion_events"), 0);

        assert_eq!(count(&db, "classrooms"), 1);
        assert_eq!(count(&db, "classroom_messages"), 7);
        assert_eq!(query::<i64>(&db, "SELECT count(*) FROM classrooms WHERE owner_key IS NULL AND id_nonce IS NULL AND invite_code IS NULL"), 1);
        assert_eq!(
            query::<i64>(
                &db,
                "SELECT count(*) FROM classroom_messages msg
                 JOIN classroom_channels c ON c.id=msg.channel_id
                 JOIN classroom_members m ON m.classroom_id=msg.classroom_id AND m.did=msg.sender_did
                 WHERE c.channel_type='announcement' AND m.role IN ('owner','moderator')",
            ),
            2
        );
        assert_eq!(count(&db, "classroom_group_keys"), 0);
        assert_eq!(count(&db, "classroom_outbox"), 0);
        assert!(
            crate::classroom::sync::wanted_topics(db.conn(), "did:peer:4test-conversations")
                .unwrap()
                .is_empty()
        );
    }

    /// Mirrors `dev_seed_run`: resources the catalog calls present are kept.
    fn seed(db: &Database, selected: &[&str]) -> Vec<(String, &'static str)> {
        let dir = tempfile::tempdir().unwrap();
        let selected: Vec<String> = selected.iter().map(|s| (*s).into()).collect();
        plan(&catalog(db).unwrap(), &selected)
            .unwrap()
            .into_iter()
            .map(|item| {
                let present = catalog(db)
                    .unwrap()
                    .into_iter()
                    .find(|r| r.id == item.id)
                    .unwrap()
                    .installed;
                if !present {
                    install(db, dir.path(), &item).unwrap();
                }
                (item.id, if present { "kept" } else { "added" })
            })
            .collect()
    }

    #[test]
    fn earlier_seeds_gain_new_conversations_without_losing_changes() {
        let db = profile("legacy");
        let me = "did:peer:4test-legacy";
        let room = classroom_row_id(db.conn(), "joined-classroom:paper-circle").unwrap();
        // A profile seeded before classes carried channel history: the class,
        // its members and channels, the first seven threads, and the person's
        // own changes since.
        let legacy_threads = &people::THREADS[..7];
        let mut first: Vec<String> = legacy_threads
            .iter()
            .map(|t| format!("thread:{}", t.key))
            .collect();
        first.push("joined-classroom:paper-circle".into());
        let first: Vec<&str> = first.iter().map(String::as_str).collect();
        seed(&db, &first);
        db.conn()
            .execute("DELETE FROM classroom_messages", [])
            .unwrap();
        db.conn()
            .execute(
                "UPDATE classrooms SET description='Earlier description' WHERE id=?1",
                [&room],
            )
            .unwrap();
        let general = query::<String>(
            &db,
            "SELECT id FROM classroom_channels WHERE name='general' LIMIT 1",
        );
        db.conn()
            .execute(
                "INSERT INTO classroom_messages (id,channel_id,classroom_id,sender_did,sender_name,content,sent_at,received_at) VALUES ('mine',?1,?2,?3,'Local Tester','My own note','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
                params![general, room, me],
            )
            .unwrap();
        let edited = people::thread_id(legacy_threads[1].key);
        db.conn()
            .execute(
                "UPDATE discussion_items SET body='My edit' WHERE id=?1",
                [&edited],
            )
            .unwrap();
        let comments_before = count(&db, "discussion_items");

        let listed = catalog(&db).unwrap();
        let class = listed
            .iter()
            .find(|r| r.id == "joined-classroom:paper-circle")
            .unwrap();
        assert_eq!(class.category, "Classes");
        assert!(!class.installed);
        assert!(class.description.contains("channel history missing"));
        let new_threads: Vec<String> = people::THREADS[7..]
            .iter()
            .map(|t| format!("thread:{}", t.key))
            .collect();
        assert!(!new_threads.is_empty());
        for id in &new_threads {
            assert!(!listed.iter().find(|r| &r.id == id).unwrap().installed);
        }

        let mut everything: Vec<String> = people::THREADS
            .iter()
            .map(|t| format!("thread:{}", t.key))
            .collect();
        everything.extend(
            people::JOINED_CLASSROOMS
                .iter()
                .map(|r| format!("joined-classroom:{}", r.key)),
        );
        let everything: Vec<&str> = everything.iter().map(String::as_str).collect();
        let results = seed(&db, &everything);
        for (id, status) in &results {
            let legacy = legacy_threads
                .iter()
                .any(|t| *id == format!("thread:{}", t.key));
            assert_eq!(*status, if legacy { "kept" } else { "added" }, "{id}");
        }

        // The class gains its history beside the person's own message.
        let visible = |classroom: &str| -> i64 {
            db.conn()
                .query_row(
                    "SELECT count(*) FROM classroom_messages msg
                     JOIN classroom_channels c ON c.id=msg.channel_id
                     JOIN classroom_members m ON m.classroom_id=msg.classroom_id AND m.did=?2
                     WHERE msg.classroom_id=?1 AND msg.deleted=0",
                    params![classroom, me],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(visible(&room), 10);
        assert_eq!(
            query::<String>(
                &db,
                "SELECT content FROM classroom_messages WHERE id='mine'"
            ),
            "My own note"
        );
        assert_eq!(
            query::<String>(
                &db,
                &format!("SELECT description FROM classrooms WHERE id='{room}'")
            ),
            "Earlier description"
        );
        assert_eq!(
            query::<i64>(
                &db,
                &format!("SELECT count(*) FROM classroom_channels WHERE classroom_id='{room}'")
            ),
            2
        );
        for key in ["field-notes", "interface-studio"] {
            let id = classroom_row_id(db.conn(), &format!("joined-classroom:{key}")).unwrap();
            assert!(visible(&id) > 0, "{key}");
        }
        let threads = crate::db::discussions::list(db.conn(), me, None, None, "new", 0).unwrap();
        assert_eq!(threads.len(), people::THREADS.len());
        assert_eq!(
            query::<String>(
                &db,
                &format!("SELECT body FROM discussion_items WHERE id='{edited}'")
            ),
            "My edit"
        );
        assert!(count(&db, "discussion_items") > comments_before);

        // Seeding again adds nothing, and a message the person deleted stays deleted.
        let hidden = query::<String>(
            &db,
            &format!("SELECT id FROM classroom_messages WHERE classroom_id='{room}' AND id != 'mine' LIMIT 1"),
        );
        db.conn()
            .execute(
                "UPDATE classroom_messages SET deleted=1 WHERE id=?1",
                [&hidden],
            )
            .unwrap();
        let (items, messages) = (
            count(&db, "discussion_items"),
            count(&db, "classroom_messages"),
        );
        assert!(seed(&db, &everything).iter().all(|(_, s)| *s == "kept"));
        assert!(
            catalog(&db)
                .unwrap()
                .iter()
                .find(|r| r.id == "joined-classroom:paper-circle")
                .unwrap()
                .installed
        );
        assert_eq!(count(&db, "discussion_items"), items);
        assert_eq!(count(&db, "classroom_messages"), messages);
        assert_eq!(visible(&room), 9);
        assert_eq!(count(&db, "discussion_events"), 0);
        assert_eq!(count(&db, "classroom_outbox"), 0);
        assert!(crate::classroom::sync::wanted_topics(db.conn(), me)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn published_builds_offer_test_data_only_as_alphas_on_a_test_network() {
        let preprod = crate::network_profile::embedded_preprod().unwrap();
        let mut mainnet = preprod.clone();
        mainnet.cardano_network = "mainnet".into();
        for (prerelease, network, expected) in [
            ("alpha", Some(preprod), true),
            ("alpha.2", Some(preprod), true),
            ("", Some(preprod), false),
            ("beta", Some(preprod), false),
            ("rc.1", Some(preprod), false),
            ("alphabet", Some(preprod), false),
            ("alpha", Some(&mainnet), false),
            ("", Some(&mainnet), false),
            ("alpha", None, false),
        ] {
            assert_eq!(
                picker_available(false, prerelease, network),
                expected,
                "{prerelease:?} on {:?}",
                network.map(|n| &n.cardano_network)
            );
        }
        assert!(picker_available(true, "", Some(preprod)));
    }
    /// Also true with debug assertions off, where this is a published build.
    #[test]
    fn builds_seed_only_on_request_and_published_ones_keep_every_other_developer_gate() {
        let access = developer_access();
        assert_eq!(access.tools, development_build());
        assert_eq!(access.test_data, enabled());
        assert_eq!(require_enabled().is_ok(), enabled());
        assert!(!super::super::demo_courses::rolls_out());
        // A real person may hold the name of a demo person.
        assert_eq!(people::is_cast_username("meilin"), development_build());
        assert!(people::is_placeholder_did(
            "did:example:alexandria-dev-seed-mei"
        ));
    }
    fn roll_out(db: &Database) {
        super::super::demo_courses::import_selected(db.conn(), false, None).unwrap();
        super::super::demo_courses::import_selected(db.conn(), true, None).unwrap();
        super::super::demo_resources::install_selected_rows(db.conn(), None).unwrap();
    }
    #[test]
    fn the_picker_and_examples_from_an_earlier_rollout_share_one_set() {
        let db = profile("alpha");
        roll_out(&db);
        let (courses, classes) = (count(&db, "courses"), count(&db, "classrooms"));
        db.conn()
            .execute("UPDATE courses SET title='My edit'", [])
            .unwrap();
        install_all(&db);
        let (all_courses, all_classes) = (count(&db, "courses"), count(&db, "classrooms"));
        assert_eq!(all_courses, courses + people::TUTORIALS.len() as i64);
        assert_eq!(
            all_classes,
            classes + people::JOINED_CLASSROOMS.len() as i64
        );
        // Installing them again adds nothing twice and keeps edits.
        roll_out(&db);
        assert_eq!(count(&db, "courses"), all_courses);
        assert_eq!(count(&db, "classrooms"), all_classes);
        assert_eq!(
            query::<i64>(&db, "SELECT count(*) FROM courses WHERE title='My edit'"),
            courses
        );
        assert!(
            crate::classroom::sync::wanted_topics(db.conn(), "did:peer:4test-alpha")
                .unwrap()
                .is_empty()
        );
        assert_eq!(count(&db, "discussion_events"), 0);
    }
    #[test]
    fn release_built_in_data_creates_no_people() {
        let db = profile("release");
        roll_out(&db);
        crate::db::bundled::install_foundation(db.conn()).unwrap();
        assert!(count(&db, "courses") > 0);
        assert!(count(&db, "classrooms") > 0);
        for (what, sql) in [
            ("course by someone else", "SELECT count(*) FROM courses WHERE author_address != 'release'"),
            ("co-instructor", "SELECT count(*) FROM courses WHERE co_instructors_json IS NOT NULL AND co_instructors_json != '[]'"),
            ("classroom member", "SELECT count(*) FROM classroom_members WHERE did != 'did:peer:4test-release'"),
            ("classroom message", "SELECT count(*) FROM classroom_messages"),
            ("discussion post", "SELECT count(*) FROM discussion_items"),
            ("call", "SELECT count(*) FROM tutoring_sessions"),
            ("profile", "SELECT count(*) FROM peer_profiles"),
            ("credential", "SELECT count(*) FROM credentials"),
            ("enrollment", "SELECT count(*) FROM enrollments"),
        ] {
            assert_eq!(query::<i64>(&db, sql), 0, "release data created a {what}");
        }
    }
    #[test]
    fn everything_fills_discussions_classes_and_governance() {
        let db = profile("community");
        let resources = catalog(&db).unwrap();
        for category in ["Discussions", "Classes", "Governance"] {
            assert!(
                resources
                    .iter()
                    .any(|r| r.category == category && !r.installed),
                "{category}"
            );
        }
        install_all(&db);
        let me = "did:peer:4test-community";
        assert!(
            !crate::db::discussions::list(db.conn(), me, None, None, "new", 0)
                .unwrap()
                .is_empty()
        );
        assert!(
            query::<i64>(
                &db,
                "SELECT count(DISTINCT classroom_id) FROM classroom_messages"
            ) >= 3
        );
        let now = chrono::Utc::now().timestamp();
        let view = demo_governance::view(db.conn(), now, "test", true).unwrap();
        let states: BTreeSet<&str> = view.proposals.iter().map(|p| p.status.as_str()).collect();
        assert_eq!(
            states,
            BTreeSet::from(["discussion", "passed", "rejected", "voting"])
        );

        // The person's own vote survives seeding again.
        demo_governance::vote(db.conn(), now, "demo-p-ownership", "for").unwrap();
        let votes = count(&db, "demo_governance_votes");
        install_all(&db);
        assert_eq!(count(&db, "demo_governance_votes"), votes);
        assert_eq!(count(&db, "demo_governance_people"), 7);
        assert_eq!(count(&db, "demo_governance_proposals"), 4);
        assert_eq!(count(&db, "credentials"), 0);
    }
    #[test]
    fn proposal_drafts_cover_every_bundled_subject_field_and_bind_to_it() {
        let db = profile("proposals");
        let dir = tempfile::tempdir().unwrap();
        let mut stmt = db
            .conn()
            .prepare("SELECT id FROM subject_fields ORDER BY id")
            .unwrap();
        let fields: BTreeSet<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let covered: BTreeSet<String> = PROPOSALS.iter().map(|p| p.1.to_string()).collect();
        assert_eq!(
            covered, fields,
            "every bundled subject field needs one proposal seed"
        );
        assert_eq!(
            PROPOSALS.len(),
            fields.len(),
            "one proposal per subject field"
        );
        let items = catalog(&db).unwrap();
        let proposals: Vec<_> = items
            .iter()
            .filter(|r| r.category == "Proposal drafts")
            .collect();
        assert_eq!(proposals.len(), PROPOSALS.len());
        assert!(proposals
            .iter()
            .all(|r| !r.installed && r.dependencies.is_empty()));
        assert!(proposals
            .iter()
            .any(|r| r.id == "proposal:cs" && r.description.starts_with("Computer Science · ")));
        for item in plan(&items, &["proposal:cs".into(), "proposal:civics".into()]).unwrap() {
            install(&db, dir.path(), &item).unwrap();
        }
        assert_eq!(count(&db, "developer_discussion_drafts"), 2);
        let bound: String = db
            .conn()
            .query_row(
                "SELECT subject_field_id FROM developer_discussion_drafts WHERE id='proposal-civics'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bound, "sf_civics");
        assert_eq!(count(&db, "discussion_events"), 0);
        assert_eq!(count(&db, "opinions"), 0);
        let installed: Vec<_> = catalog(&db)
            .unwrap()
            .into_iter()
            .filter(|r| r.installed)
            .map(|r| r.id)
            .collect();
        assert_eq!(installed, vec!["proposal:cs", "proposal:civics"]);
    }
}
