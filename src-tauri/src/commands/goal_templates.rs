//! Goal templates + goal → ideal-skill-graph resolution.
//!
//! Curated exam / curriculum / job-role templates map a goal to a set of
//! target skill IDs. Stored templates take precedence over the bundled offline
//! catalog; reading the catalog does not seed the active profile. A
//! free-text job description is matched on-device against the taxonomy by
//! [`crate::goals::jd_parser`] and returned as *suggestions* the user
//! confirms. The resolved skill IDs then feed the existing learning-path
//! pipeline (`commands::graph::compute_path`) via the `learner.targets`
//! setting — this module only produces the IDs, it does not persist goals.

use crate::profile::scope::ProfileState as State;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::content_store::http::HttpClient;
use crate::content_store::resolver::url_is_publicly_routable;
use crate::db::executor::DatabaseWorkload;
use crate::goals::jd_parser::{extract_skills, SkillEntry};
use crate::outbound::{self, Purpose};
use crate::AppState;

/// A curated goal → skill map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalTemplate {
    pub id: String,
    pub kind: String, // exam | curriculum | job_role
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    pub skill_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxonomy_version: Option<String>,
    pub ratified: bool,
}

/// The goal the learner is setting. Untagged variants keep the frontend
/// payload small (`{ kind: "exam", key: "jee_main" }`, etc.).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GoalInput {
    Exam {
        key: String,
    },
    Curriculum {
        board: String,
        grade: String,
    },
    JobRole {
        key: String,
    },
    JdText {
        text: String,
    },
    LearningGoal {
        text: String,
    },
    JdLink {
        url: String,
    },
    /// An opening this device keeps: every skill it asks for.
    Opportunity {
        opportunity_id: String,
    },
}

/// One extracted candidate skill for the confirm-suggestions step.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillSuggestion {
    pub skill_id: String,
    pub name: String,
    pub score: f64,
    pub matched: String,
}

/// Result of resolving a goal. For curated templates `goal_skill_ids` is the
/// authoritative target set. For a parsed JD it is empty and `suggestions`
/// carries the on-device matches — the user picks which become the goal.
#[derive(Debug, Clone, Serialize)]
pub struct GoalResolution {
    pub label: String,
    pub goal_skill_ids: Vec<String>,
    pub suggestions: Vec<SkillSuggestion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxonomy_version: Option<String>,
    /// `template` for a curated map, `jd_parsed` for a JD, or `goal_parsed` for an objective.
    pub resolution_provenance: String,
}

// ---- pure helpers (conn-based, unit-testable) ---------------------------

fn parse_skill_ids(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

const TEMPLATE_COLS: &str =
    "id, kind, key, label, board, grade, skill_ids, taxonomy_version, ratified";

/// Build a `GoalTemplate` from a row selected with [`TEMPLATE_COLS`].
fn map_template_row(r: &rusqlite::Row) -> rusqlite::Result<GoalTemplate> {
    let skill_ids_json: String = r.get(6)?;
    Ok(GoalTemplate {
        id: r.get(0)?,
        kind: r.get(1)?,
        key: r.get(2)?,
        label: r.get(3)?,
        board: r.get(4)?,
        grade: r.get(5)?,
        skill_ids: parse_skill_ids(&skill_ids_json),
        taxonomy_version: r.get(7)?,
        ratified: r.get::<_, i64>(8)? != 0,
    })
}

fn list_stored_templates(
    conn: &Connection,
    kind: Option<&str>,
) -> Result<Vec<GoalTemplate>, String> {
    let mut sql = format!("SELECT {TEMPLATE_COLS} FROM goal_templates");
    if kind.is_some() {
        sql.push_str(" WHERE kind = ?1");
    }
    sql.push_str(" ORDER BY label");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = if let Some(k) = kind {
        stmt.query_map(params![k], map_template_row)
    } else {
        stmt.query_map([], map_template_row)
    }
    .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
}

pub fn list_goal_templates_impl(
    conn: &Connection,
    kind: Option<&str>,
) -> Result<Vec<GoalTemplate>, String> {
    let mut templates = list_stored_templates(conn, kind)?;
    let source = crate::db::bundled::bundled_snapshot()?;
    for template in list_stored_templates(source.conn(), kind)? {
        if !templates.iter().any(|stored| {
            stored.id == template.id || (stored.kind == template.kind && stored.key == template.key)
        }) {
            templates.push(template);
        }
    }
    templates.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(templates)
}

fn get_template_by_key(
    conn: &Connection,
    kind: &str,
    key: &str,
) -> Result<Option<GoalTemplate>, String> {
    Ok(list_goal_templates_impl(conn, Some(kind))?
        .into_iter()
        .find(|template| template.key == key))
}

/// Load every skill's matchable surface for on-device JD/document matching.
fn load_skill_entries(conn: &Connection) -> Result<Vec<SkillEntry>, String> {
    alexandria_studio::skills::skill_entries(conn).map_err(|error| error.to_string())
}

pub(super) fn parse_jd_text(conn: &Connection, text: &str) -> Result<GoalResolution, String> {
    let entries = load_skill_entries(conn)?;
    let by_name: std::collections::HashMap<&str, &str> = entries
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str()))
        .collect();
    let suggestions = extract_skills(text, &entries)
        .into_iter()
        .map(|c| SkillSuggestion {
            name: by_name
                .get(c.skill_id.as_str())
                .copied()
                .unwrap_or("")
                .to_string(),
            skill_id: c.skill_id,
            score: c.score,
            matched: c.matched,
        })
        .collect();
    Ok(GoalResolution {
        label: "Custom role (from job description)".into(),
        goal_skill_ids: Vec::new(), // filled by the user's confirmation
        suggestions,
        taxonomy_version: None,
        resolution_provenance: "jd_parsed".into(),
    })
}

fn resolve_template(conn: &Connection, kind: &str, key: &str) -> Result<GoalResolution, String> {
    let tpl = get_template_by_key(conn, kind, key)?
        .ok_or_else(|| format!("no {kind} template for '{key}'"))?;
    Ok(GoalResolution {
        label: tpl.label,
        goal_skill_ids: tpl.skill_ids,
        suggestions: Vec::new(),
        taxonomy_version: tpl.taxonomy_version,
        resolution_provenance: "template".into(),
    })
}

/// Strip HTML tags to plain text for JD-link parsing (best-effort; the parser
/// only cares about word tokens, so exact structure doesn't matter).
fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

// ---- Tauri commands -----------------------------------------------------

#[tauri::command]
pub async fn list_goal_templates(
    state: State<'_, AppState>,
    kind: Option<String>,
) -> Result<Vec<GoalTemplate>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "goal_templates.list",
            move |db| list_goal_templates_impl(db.conn(), kind.as_deref()),
        )
        .await
}

#[tauri::command]
pub async fn get_goal_template(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<GoalTemplate>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "goal_templates.get",
            move |db| {
                Ok(list_goal_templates_impl(db.conn(), None)?
                    .into_iter()
                    .find(|template| template.id == id))
            },
        )
        .await
}

/// Largest job-description page fetched for on-device skill extraction.
const MAX_JD_BYTES: usize = 2 * 1024 * 1024;
const JD_FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// Fetch a user-supplied job-description link and reduce it to plain text.
///
/// This used a bare `reqwest::get`, which followed redirects to private
/// addresses, had no timeout, and buffered a body of any size. The link now
/// goes through the same SSRF guard and connect-time DNS filtering as content
/// fetches, with a narrow size cap.
async fn fetch_jd_text(url: &str) -> Result<String, String> {
    // The pre-flight check also refuses IP-literal hosts, which never reach
    // the client's DNS resolver. It resolves names synchronously, so it runs
    // off the async worker.
    let checked = url.to_owned();
    tokio::task::spawn_blocking(move || url_is_publicly_routable(&checked))
        .await
        .map_err(|e| format!("check JD link: {e}"))?
        .map_err(|e| format!("job-description link refused: {e}"))?;

    let client = HttpClient::new(JD_FETCH_TIMEOUT).map_err(|e| format!("fetch JD: {e}"))?;
    let bytes = client
        .fetch_by_url_with_limit(url, MAX_JD_BYTES)
        .await
        .map_err(|e| format!("fetch JD: {e}"))?;
    Ok(strip_html(&String::from_utf8_lossy(&bytes)))
}

/// An opening's goal: its title and organisation, and every skill in every
/// requirement group. The learning path is the planner's as for any goal.
pub(crate) fn resolve_opportunity(conn: &Connection, id: &str) -> Result<GoalResolution, String> {
    let opportunity = crate::commands::opportunities::get(conn, id)?
        .ok_or_else(|| "not_found: no such opportunity on this device".to_string())?;
    let goal_skill_ids = opportunity.skill_ids();
    if goal_skill_ids.is_empty() {
        return Err("invalid_input: the opening asks for no skills".into());
    }
    Ok(GoalResolution {
        label: format!("{} · {}", opportunity.title, opportunity.organisation),
        goal_skill_ids,
        suggestions: Vec::new(),
        taxonomy_version: None,
        resolution_provenance: "opportunity".into(),
    })
}

#[tauri::command]
pub async fn resolve_goal(
    state: State<'_, AppState>,
    input: GoalInput,
) -> Result<GoalResolution, String> {
    // JD-link fetch happens outside the DB lock (async network I/O), once the
    // profile is in use.
    if let GoalInput::JdLink { url } = &input {
        outbound::permit_for(&state, Purpose::Account).await?;
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("job-description link must be an http(s) URL".into());
        }
        let text = fetch_jd_text(url).await?;
        return state
            .db_executor
            .execute(
                DatabaseWorkload::Learner,
                state.profile_lease(),
                "goal_templates.resolve_link",
                move |db| parse_jd_text(db.conn(), &text),
            )
            .await;
    }

    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "goal_templates.resolve",
            move |db| {
                let conn = db.conn();
                match input {
                    GoalInput::Exam { key } => resolve_template(conn, "exam", &key),
                    GoalInput::JobRole { key } => resolve_template(conn, "job_role", &key),
                    GoalInput::Curriculum { board, grade } => {
                        // Curriculum templates key on `<board>.grade<grade>` (lowercased).
                        let key = format!("{}.grade{}", board.to_lowercase(), grade);
                        resolve_template(conn, "curriculum", &key)
                    }
                    GoalInput::JdText { text } => parse_jd_text(conn, &text),
                    GoalInput::LearningGoal { text } => {
                        let mut result = parse_jd_text(conn, &text)?;
                        result.label = text.trim().chars().take(160).collect();
                        result.resolution_provenance = "goal_parsed".into();
                        Ok(result)
                    }
                    GoalInput::Opportunity { opportunity_id } => {
                        outbound::permit(conn, &Purpose::Opportunities)?;
                        resolve_opportunity(conn, &opportunity_id)
                    }
                    GoalInput::JdLink { .. } => unreachable!("handled above"),
                }
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE skills (id TEXT PRIMARY KEY, name TEXT, synonyms TEXT);
             CREATE TABLE council_taxonomy (item_id TEXT PRIMARY KEY, hidden INTEGER);
             CREATE TABLE goal_templates (id TEXT PRIMARY KEY, kind TEXT, key TEXT, label TEXT,
                board TEXT, grade TEXT, skill_ids TEXT, taxonomy_version TEXT, ratified INTEGER);
             INSERT INTO skills VALUES ('skill_js','JavaScript','js,node.js');
             INSERT INTO skills VALUES ('skill_sql','SQL','postgres');
             INSERT INTO skills VALUES ('skill_algo','Algorithms',NULL);
             INSERT INTO goal_templates VALUES ('t1','curriculum','cbse.grade10','CBSE — Grade 10',
                'CBSE','10','[\"skill_algo\",\"skill_js\"]','tax_v1',1);
             INSERT INTO goal_templates VALUES ('t2','job_role','engineering_manager',
                'Engineering Manager',NULL,NULL,'[\"skill_algo\"]','tax_v1',1);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn resolves_curriculum_template_to_skill_ids() {
        let conn = setup();
        let r = resolve_template(&conn, "curriculum", "cbse.grade10").unwrap();
        assert_eq!(r.goal_skill_ids, vec!["skill_algo", "skill_js"]);
        assert_eq!(r.resolution_provenance, "template");
        assert_eq!(r.taxonomy_version.as_deref(), Some("tax_v1"));
        assert!(r.suggestions.is_empty());
    }

    #[test]
    fn missing_template_errors() {
        let conn = setup();
        assert!(resolve_template(&conn, "exam", "nope").is_err());
    }

    #[test]
    fn jd_text_returns_suggestions_not_committed_goals() {
        let conn = setup();
        let r = parse_jd_text(&conn, "We use JavaScript and Postgres heavily.").unwrap();
        assert_eq!(r.resolution_provenance, "jd_parsed");
        assert!(
            r.goal_skill_ids.is_empty(),
            "JD goals must be user-confirmed"
        );
        let ids: Vec<_> = r.suggestions.iter().map(|s| s.skill_id.as_str()).collect();
        assert!(ids.contains(&"skill_js") && ids.contains(&"skill_sql"));
        // suggestions carry the display name for the confirm UI
        assert!(r.suggestions.iter().any(|s| s.name == "JavaScript"));
    }

    #[test]
    fn list_filters_by_kind() {
        let conn = setup();
        let jobs = list_goal_templates_impl(&conn, Some("job_role")).unwrap();
        assert!(jobs.iter().all(|template| template.kind == "job_role"));
        let managers: Vec<_> = jobs
            .iter()
            .filter(|template| template.key == "engineering_manager")
            .collect();
        assert_eq!(managers.len(), 1);
        assert_eq!(managers[0].id, "t2");
        assert_eq!(managers[0].skill_ids, vec!["skill_algo"]);
        assert!(list_goal_templates_impl(&conn, None).unwrap().len() > jobs.len());
    }

    #[test]
    fn a_leadership_goal_finds_leadership_skills() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        let found = parse_jd_text(
            db.conn(),
            "Lead a team of engineers: run one-on-ones, give feedback, and hire well.",
        )
        .unwrap();
        let ids: Vec<&str> = found
            .suggestions
            .iter()
            .map(|s| s.skill_id.as_str())
            .collect();
        for skill in [
            "skill_delegation",
            "skill_one_on_ones",
            "skill_giving_feedback",
            "skill_hiring_interviews",
        ] {
            assert!(ids.contains(&skill), "{skill} missing from {ids:?}");
        }
    }

    #[test]
    fn a_spoken_english_goal_finds_english_skills() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        let found = parse_jd_text(
            db.conn(),
            "Customer support associate: fluent spoken English, clear pronunciation, and good email writing.",
        )
        .unwrap();
        let ids: Vec<&str> = found
            .suggestions
            .iter()
            .map(|s| s.skill_id.as_str())
            .collect();
        for skill in [
            "skill_english_conversation",
            "skill_english_pronunciation",
            "skill_english_writing",
        ] {
            assert!(ids.contains(&skill), "{skill} missing from {ids:?}");
        }
    }

    #[test]
    fn fresh_development_profile_can_choose_and_resolve_goals_without_seeding() {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        crate::db::bundled::install_foundation(db.conn()).unwrap();
        let count = || {
            db.conn()
                .query_row("SELECT COUNT(*) FROM goal_templates", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap()
        };
        assert_eq!(count(), 0);
        for kind in ["job_role", "exam", "curriculum"] {
            let templates = list_goal_templates_impl(db.conn(), Some(kind)).unwrap();
            assert!(!templates.is_empty(), "missing {kind} onboarding choices");
            for template in templates {
                let resolved = resolve_template(db.conn(), kind, &template.key).unwrap();
                assert!(!resolved.goal_skill_ids.is_empty());
                assert_eq!(resolved.taxonomy_version.as_deref(), Some("bundled"));
                for skill in resolved.goal_skill_ids {
                    assert!(db
                        .conn()
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM skills WHERE id=?1)",
                            [skill],
                            |r| r.get::<_, bool>(0)
                        )
                        .unwrap());
                }
            }
        }
        assert_eq!(count(), 0, "reading choices must not seed the profile");
        crate::db::bundled::install_bundled_data(db.conn()).unwrap();
        assert_eq!(
            list_goal_templates_impl(db.conn(), None).unwrap().len() as i64,
            count()
        );
        db.conn().execute("DELETE FROM goal_templates", []).unwrap();
        assert!(!list_goal_templates_impl(db.conn(), Some("job_role"))
            .unwrap()
            .is_empty());
        assert_eq!(
            count(),
            0,
            "reset templates must stay removed from the profile"
        );
    }

    #[tokio::test]
    async fn jd_link_to_a_non_public_address_is_refused_before_fetching() {
        for url in [
            "http://127.0.0.1/jd",
            "http://[::1]/jd",
            "http://192.168.1.1/jd",
            "http://169.254.169.254/latest/meta-data/",
            "http://localhost:8080/jd",
        ] {
            let error = fetch_jd_text(url)
                .await
                .expect_err("a non-public link must be refused");
            assert!(
                error.starts_with("job-description link refused"),
                "{url}: {error}"
            );
        }
    }

    #[test]
    fn strip_html_extracts_text() {
        assert_eq!(
            strip_html("<p>Hello <b>world</b></p>").trim(),
            "Hello world"
        );
    }
}
