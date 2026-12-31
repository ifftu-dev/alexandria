//! What followed councils change on this device: skills and subjects added to
//! the skill map, pass marks for new attempts, and courses kept out of search
//! because they were copied.
//!
//! All are layers over the built-in data. The bundled taxonomy and every
//! question bank keep their own rows and values, so nothing that names them
//! changes, and leaving a council restores them.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{params, Connection, OptionalExtension};

use super::{cases, record, Council, CouncilError, Result};
use crate::domain::council::*;
use crate::domain::council_case::Finding;

/// The id a council's addition gets on every device.
fn item_id(kind: &str, council_id: &str, parent_id: &str, name: &str) -> String {
    let key =
        crate::crypto::hash::entity_id(&["council-item-v1", council_id, parent_id, &fold(name)]);
    format!("council_{kind}_{}", &key[..32])
}

fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

fn percent(fraction: f64) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Make this device match the passed proposals of the councils it follows.
/// Always recomputed as a whole, so it can run at any time and any number of
/// times.
pub fn rebuild(conn: &Connection) -> Result<()> {
    let mut passed = Vec::new();
    conn.execute("DELETE FROM council_course_stops", [])?;
    for id in following(conn)? {
        let council = Council::load(conn, &id)?;
        stop_courses(conn, &council.charter, &id)?;
        for proposal in council.proposals {
            if let Some(result) = proposal.result.filter(|r| r.outcome == Outcome::Passed) {
                passed.push((
                    result.at,
                    proposal.id,
                    id.clone(),
                    council.charter.subject_field_id.clone(),
                    proposal.change,
                ));
            }
        }
    }
    passed.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));

    let mut marks = BTreeMap::new();
    // Worked out from the decisions alone, never from what an earlier run
    // stored, so every profile with the same records shows the same entries.
    let mut shown = BTreeSet::new();
    for (_, _, council_id, field_id, change) in passed {
        match change {
            Change::PassMark {
                bank_id,
                to_percent,
                ..
            } => {
                if bank_field(conn, &bank_id)?.as_deref() == Some(field_id.as_str()) {
                    marks.insert(bank_id, (to_percent, council_id));
                }
            }
            Change::Subject { name } => {
                let id = add_subject(conn, &council_id, &field_id, &name, &shown)?;
                shown.extend(id);
            }
            Change::Skill {
                name,
                subject_id,
                prerequisite_id,
                ..
            } => {
                let id = add_skill(
                    conn,
                    &council_id,
                    &field_id,
                    &subject_id,
                    &name,
                    prerequisite_id.as_deref(),
                    &shown,
                )?;
                shown.extend(id);
            }
        }
    }

    conn.execute("DELETE FROM council_pass_marks", [])?;
    for (bank_id, (to_percent, council_id)) in marks {
        conn.execute(
            "INSERT INTO council_pass_marks (bank_id, pass_threshold, council_id)
             VALUES (?1, ?2, ?3)",
            params![bank_id, f64::from(to_percent) / 100.0, council_id],
        )?;
    }
    hide_except(conn, &shown)
}

fn stop_courses(conn: &Connection, charter: &Charter, council_id: &str) -> Result<()> {
    for case in cases::all(conn, charter, council_id)? {
        if case.standing() == Some(Finding::Copied) {
            conn.execute(
                "INSERT INTO council_course_stops (case_id, course_id, cited_cid, cleared)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    case.id,
                    case.course.course_id,
                    case.report.course_cid,
                    case.cleared()
                ],
            )?;
        }
    }
    Ok(())
}

/// Courses a followed council keeps out of search and closed to this person.
pub fn stopped_courses(conn: &Connection) -> rusqlite::Result<BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT course_id FROM council_stopped_courses")?;
    let ids = stmt.query_map([], |r| r.get(0))?.collect();
    ids
}

fn following(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM councils WHERE state = 'following'")?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn bank_field(conn: &Connection, bank_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT s.subject_field_id FROM question_banks b
               JOIN skills sk ON sk.id = b.skill_id JOIN subjects s ON s.id = sk.subject_id
              WHERE b.id = ?1",
            [bank_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Every council entry this profile shows now.
fn currently_shown(conn: &Connection) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT item_id FROM council_taxonomy WHERE hidden = 0")?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Whether an entry is in the skill map: built in, or one of `shown`.
fn in_map(conn: &Connection, id: &str, shown: &BTreeSet<String>) -> Result<bool> {
    Ok(shown.contains(id)
        || !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM council_taxonomy WHERE item_id = ?1)",
            [id],
            |r| r.get::<_, bool>(0),
        )?)
}

/// Whether `name` is already listed under `parent_id`.
fn name_taken(
    conn: &Connection,
    kind: &str,
    parent_id: &str,
    name: &str,
    shown: &BTreeSet<String>,
) -> Result<bool> {
    let sql = if kind == "skill" {
        "SELECT id, name FROM skills WHERE subject_id = ?1"
    } else {
        "SELECT id, name FROM subjects WHERE subject_field_id = ?1"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([parent_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let wanted = fold(name);
    for (id, existing) in rows {
        if fold(&existing) == wanted && in_map(conn, &id, shown)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn hidden(conn: &Connection, item_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM council_taxonomy WHERE item_id = ?1 AND hidden = 1)",
        [item_id],
        |r| r.get(0),
    )?)
}

fn subject_field(conn: &Connection, subject_id: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT subject_field_id, name FROM subjects WHERE id = ?1",
            [subject_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// A skill's name, if it is in the skill map under this subject field.
fn skill_name(
    conn: &Connection,
    skill_id: &str,
    field_id: &str,
    shown: &BTreeSet<String>,
) -> Result<Option<String>> {
    if !in_map(conn, skill_id, shown)? {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT sk.name FROM skills sk JOIN subjects s ON s.id = sk.subject_id
              WHERE sk.id = ?1 AND s.subject_field_id = ?2",
            [skill_id, field_id],
            |r| r.get(0),
        )
        .optional()?)
}

fn add_subject(
    conn: &Connection,
    council_id: &str,
    field_id: &str,
    name: &str,
    shown: &BTreeSet<String>,
) -> Result<Option<String>> {
    let id = item_id("subject", council_id, field_id, name);
    let field: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM subject_fields WHERE id = ?1)",
        [field_id],
        |r| r.get(0),
    )?;
    if !field || name_taken(conn, "subject", field_id, name, shown)? {
        return Ok(None);
    }
    conn.execute(
        "INSERT OR IGNORE INTO subjects (id, name, subject_field_id) VALUES (?1, ?2, ?3)",
        params![id, name, field_id],
    )?;
    track(conn, &id, "subject", council_id)?;
    Ok(Some(id))
}

fn add_skill(
    conn: &Connection,
    council_id: &str,
    field_id: &str,
    subject_id: &str,
    name: &str,
    prerequisite_id: Option<&str>,
    shown: &BTreeSet<String>,
) -> Result<Option<String>> {
    let id = item_id("skill", council_id, subject_id, name);
    // An older app may not have the subject yet; the skill joins when it does.
    let in_field = subject_field(conn, subject_id)?.is_some_and(|(field, _)| field == field_id);
    if !in_field
        || !in_map(conn, subject_id, shown)?
        || name_taken(conn, "skill", subject_id, name, shown)?
    {
        return Ok(None);
    }
    conn.execute(
        "INSERT OR IGNORE INTO skills (id, name, subject_id) VALUES (?1, ?2, ?3)",
        params![id, name, subject_id],
    )?;
    track(conn, &id, "skill", council_id)?;
    if let Some(prerequisite) = prerequisite_id {
        if skill_name(conn, prerequisite, field_id, shown)?.is_some() {
            conn.execute(
                "INSERT OR IGNORE INTO skill_prerequisites (skill_id, prerequisite_id)
                 VALUES (?1, ?2)",
                params![id, prerequisite],
            )?;
        }
    }
    Ok(Some(id))
}

fn track(conn: &Connection, id: &str, kind: &str, council_id: &str) -> Result<()> {
    let was_hidden = hidden(conn, id)?;
    conn.execute(
        "INSERT INTO council_taxonomy (item_id, kind, council_id) VALUES (?1, ?2, ?3)
         ON CONFLICT(item_id) DO UPDATE SET hidden = 0",
        params![id, kind, council_id],
    )?;
    if was_hidden && kind == "skill" {
        // Puts it back in the search index, which `hide_except` took it from.
        conn.execute("UPDATE skills SET name = name WHERE id = ?1", [id])?;
    }
    Ok(())
}

fn hide_except(conn: &Connection, shown: &BTreeSet<String>) -> Result<()> {
    let shown = serde_json::to_string(shown)?;
    let mut stmt = conn.prepare(
        "UPDATE council_taxonomy SET hidden = 1
          WHERE hidden = 0 AND item_id NOT IN (SELECT value FROM json_each(?1))
          RETURNING item_id",
    )?;
    let gone = stmt
        .query_map([shown], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in gone {
        conn.execute(
            "DELETE FROM skill_prerequisites WHERE skill_id = ?1 OR prerequisite_id = ?1",
            [&id],
        )?;
        conn.execute(
            "DELETE FROM keyword_documents WHERE kind = 'skill' AND entry_id = ?1",
            [&id],
        )?;
    }
    Ok(())
}

/// The pass mark for a new attempt: the one a followed council set, or the
/// bank's own.
pub fn pass_threshold(conn: &Connection, bank_id: &str, own: f64) -> Result<f64> {
    Ok(conn
        .query_row(
            "SELECT pass_threshold FROM council_pass_marks WHERE bank_id = ?1",
            [bank_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(own))
}

/// Turn a draft into a change, checked against this device's skill map and
/// question banks. A council decides only for its own subject field.
pub fn resolve(conn: &Connection, charter: &Charter, draft: ProposalDraft) -> Result<Change> {
    let field_id = &charter.subject_field_id;
    let shown = currently_shown(conn)?;
    match draft {
        ProposalDraft::Skill {
            name,
            subject_id,
            prerequisite_id,
        } => {
            let name = checked_name(&name)?;
            let subject = match subject_field(conn, &subject_id)? {
                Some((field, subject))
                    if field == *field_id && in_map(conn, &subject_id, &shown)? =>
                {
                    subject
                }
                _ => return Err(CouncilError::Invalid),
            };
            if name_taken(conn, "skill", &subject_id, &name, &shown)? {
                return Err(CouncilError::NameTaken);
            }
            let prerequisite = prerequisite_id
                .as_deref()
                .map(|id| skill_name(conn, id, field_id, &shown)?.ok_or(CouncilError::Invalid))
                .transpose()?;
            Ok(Change::Skill {
                name,
                subject_id,
                subject,
                prerequisite_id,
                prerequisite,
            })
        }
        ProposalDraft::Subject { name } => {
            let name = checked_name(&name)?;
            if name_taken(conn, "subject", field_id, &name, &shown)? {
                return Err(CouncilError::NameTaken);
            }
            Ok(Change::Subject { name })
        }
        ProposalDraft::PassMark {
            bank_id,
            to_percent,
        } => {
            let bank = assessments(conn, field_id, 0)?
                .into_iter()
                .find(|a| a.bank_id == bank_id)
                .ok_or(CouncilError::Invalid)?;
            if !record::pass_percent_ok(to_percent) || to_percent == bank.pass_percent {
                return Err(CouncilError::Invalid);
            }
            Ok(Change::PassMark {
                bank_id,
                assessment: bank.label,
                from_percent: bank.pass_percent,
                to_percent,
            })
        }
    }
}

fn checked_name(name: &str) -> Result<String> {
    let name = name.trim().to_owned();
    if name.chars().count() < 2
        || name.contains('\n')
        || !record::text(&name, record::MAX_NAME_CHARS)
    {
        return Err(CouncilError::Invalid);
    }
    Ok(name)
}

/// The assessments in one subject field, each with its current pass mark and
/// this device's scores from the 30 days before `now`.
pub fn assessments(conn: &Connection, field_id: &str, now: i64) -> Result<Vec<CouncilAssessment>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.label, COALESCE(m.pass_threshold, b.pass_threshold)
           FROM question_banks b
           JOIN skills sk ON sk.id = b.skill_id JOIN subjects s ON s.id = sk.subject_id
           LEFT JOIN council_pass_marks m ON m.bank_id = b.id
          WHERE s.subject_field_id = ?1 AND b.ratified = 1 ORDER BY b.label, b.id",
    )?;
    let banks = stmt
        .query_map([field_id], |r| {
            Ok(CouncilAssessment {
                bank_id: r.get(0)?,
                label: r.get(1)?,
                pass_percent: percent(r.get(2)?),
                recent_scores: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut scores = conn.prepare(
        "SELECT score FROM assessment_attempts
          WHERE bank_id = ?1 AND score IS NOT NULL AND graded_at IS NOT NULL
            AND julianday(graded_at) >= julianday(?2, 'unixepoch') - 30",
    )?;
    banks
        .into_iter()
        .map(|mut bank| {
            bank.recent_scores = scores
                .query_map(params![bank.bank_id, now], |r| r.get::<_, f64>(0))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(bank)
        })
        .collect()
}
