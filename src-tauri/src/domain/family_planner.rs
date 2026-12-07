use anyhow::{ensure, Result};
use chrono::{Days, NaiveDate};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlannerChild {
    pub child_key: String,
    pub display_name: String,
    #[serde(flatten)]
    pub cover: crate::domain::guardian::NotebookCover,
}

fn list_children(conn: &Connection) -> Result<Vec<PlannerChild>> {
    // Pairing uses the same DID as the locally created notebook. A renewed link
    // can change its link ID without changing the family's existing activities.
    let mut stmt = conn.prepare(
        "
        WITH members(did) AS (
            SELECT child_key FROM guardian_child_identities WHERE local_profile_id IS NOT NULL
            UNION SELECT peer_did FROM guardian_links WHERE side = 'guardian' AND status = 'active'
        )
        SELECT did, coalesce(i.display_name, (
            SELECT g.peer_display_name FROM guardian_links g WHERE g.peer_did = did
            AND g.side = 'guardian' AND g.status = 'active' ORDER BY g.updated_at DESC, g.id LIMIT 1
        ), did), coalesce(i.accent_color,'copper'), coalesce(i.chart_pattern,'solid'), coalesce(i.cover_preset,'paper_fox'), i.cover_image, coalesce(i.cover_story,'')
        FROM members LEFT JOIN guardian_child_identities i ON i.child_key = did
        ORDER BY 2 COLLATE NOCASE, did",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlannerChild {
            child_key: r.get(0)?,
            display_name: r.get(1)?,
            cover: crate::domain::guardian::NotebookCover {
                accent_color: r.get(2)?,
                chart_pattern: r.get(3)?,
                cover_preset: r.get(4)?,
                cover_image: r.get(5)?,
                cover_story: r.get(6)?,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Deserialize)]
pub struct RoleInput {
    child_key: String,
    role_title: String,
    role_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    ComeBackLater,
    AskForHelp,
    DoneForToday,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalIntent {
    LearnerPersonal,
    AdultAssigned,
    LearnerProposal,
    GuardianProposal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    Learner,
    Guardian,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlannerEdit {
    Goal {
        child_key: String,
        title: String,
        intent: GoalIntent,
    },
    AcceptGoal {
        goal_id: String,
        child_key: String,
        actor: Actor,
    },
    Observe {
        child_key: String,
        observed_on: NaiveDate,
        body: String,
    },
    Start {
        activity_id: String,
    },
    End {
        activity_id: String,
    },
    Finish {
        activity_id: String,
        child_key: String,
    },
    Resume {
        activity_id: String,
        child_key: String,
    },
    Respond {
        activity_id: String,
        child_key: String,
        response: Response,
        note: Option<String>,
    },
    Swap {
        activity_id: String,
        first: String,
        second: String,
    },
    Plan {
        title: String,
        scheduled_day: NaiveDate,
        duration_minutes: u32,
        materials: Vec<String>,
        roles: Vec<RoleInput>,
    },
}

#[derive(Debug, Serialize)]
pub struct Participant {
    child_key: String,
    role_title: String,
    role_prompt: String,
    completion_state: String,
    learner_response: Option<String>,
    learner_note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Activity {
    id: String,
    title: String,
    scheduled_day: String,
    duration_minutes: u32,
    materials: Vec<String>,
    status: String,
    participants: Vec<Participant>,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    id: String,
    child_key: String,
    observed_on: String,
    body: String,
}
#[derive(Debug, Serialize)]
pub struct FamilyGoal {
    id: String,
    child_key: String,
    title: String,
    proposed_by: String,
    authorship: String,
    status: String,
    learner_accepted: bool,
    guardian_accepted: bool,
}
#[derive(Debug, Serialize)]
pub struct PlannerWeek {
    goals: Vec<FamilyGoal>,
    observations: Vec<Observation>,
    children: Vec<PlannerChild>,
    activities: Vec<Activity>,
    carry_over: Vec<Activity>,
    duration_minutes: u64,
}

pub(super) fn require_guardian(conn: &Connection) -> Result<()> {
    let roles: String = conn.query_row(
        "SELECT account_roles FROM local_identity WHERE id=1 AND activation_state='active'",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        crate::domain::identity::roles_from_json(&roles)
            .iter()
            .any(|role| role == "parent"),
        "Family planner requires an active parent profile"
    );
    Ok(())
}

pub fn apply(conn: &Connection, edit: PlannerEdit) -> Result<()> {
    match &edit {
        PlannerEdit::Goal {
            intent: GoalIntent::LearnerPersonal | GoalIntent::LearnerProposal,
            ..
        }
        | PlannerEdit::AcceptGoal {
            actor: Actor::Learner,
            ..
        }
        | PlannerEdit::Respond { .. } => anyhow::bail!("Use the learner's own notebook"),
        _ => {}
    }
    crate::db::with_typed_transaction(conn, || apply_edit(conn, edit))
}

fn apply_edit(tx: &Connection, edit: PlannerEdit) -> Result<()> {
    require_guardian(tx)?;
    let children = list_children(tx)?;
    match edit {
        PlannerEdit::Goal {
            child_key,
            title,
            intent,
        } => {
            require_member(&children, &child_key)?;
            ensure!(!title.trim().is_empty(), "Enter a goal");
            let (author, status, origin) = match intent {
                GoalIntent::AdultAssigned => ("guardian", "active", "adult_assigned"),
                GoalIntent::LearnerPersonal => ("learner", "active", "learner_personal"),
                GoalIntent::GuardianProposal => ("guardian", "proposed", "adult_assigned"),
                GoalIntent::LearnerProposal => ("learner", "proposed", "learner_personal"),
            };
            tx.execute("INSERT INTO family_goals(id,child_key,title,proposed_by,authorship,status,learner_accepted,guardian_accepted) VALUES(?,?,?,?,?,?,?,?)",
                params![Uuid::new_v4().to_string(), child_key, title.trim(), author, origin, status, author == "learner", author == "guardian"])?;
        }
        PlannerEdit::AcceptGoal {
            goal_id,
            child_key,
            actor,
        } => {
            require_member(&children, &child_key)?;
            let author = match actor {
                Actor::Learner => "learner",
                Actor::Guardian => "guardian",
            };
            let changed = tx.execute("UPDATE family_goals SET authorship='shared',status='active',learner_accepted=1,guardian_accepted=1,updated_at=datetime('now')
                WHERE id=? AND child_key=? AND proposed_by!=? AND is_private=0 AND status='proposed'
                AND ((proposed_by='guardian' AND guardian_accepted=1) OR (proposed_by='learner' AND learner_accepted=1))",
                params![goal_id, child_key, author])?;
            ensure!(
                changed == 1,
                "Only the other participant can accept a pending proposal"
            );
        }
        PlannerEdit::Observe {
            child_key,
            observed_on,
            body,
        } => {
            require_member(&children, &child_key)?;
            ensure!(!body.trim().is_empty(), "Enter an observation");
            tx.execute(
                "INSERT INTO guardian_observations(id,child_key,observed_on,body) VALUES(?,?,?,?)",
                params![
                    Uuid::new_v4().to_string(),
                    child_key,
                    observed_on.to_string(),
                    body.trim()
                ],
            )?;
        }
        PlannerEdit::End { activity_id } => {
            let status = session_status(tx, &children, &activity_id)?;
            ensure!(status != "planned", "Start this activity first");
            tx.execute("UPDATE family_activities SET status='ended',ended_at=datetime('now'),updated_at=datetime('now') WHERE id=? AND status='in_progress'",[activity_id])?;
        }
        PlannerEdit::Finish {
            ref activity_id,
            ref child_key,
        }
        | PlannerEdit::Resume {
            ref activity_id,
            ref child_key,
        } => {
            require_member(&children, child_key)?;
            let (state, from) = match edit {
                PlannerEdit::Finish { .. } => ("finished", "open"),
                _ => ("open", "come_back_later"),
            };
            let changed = tx.execute("UPDATE family_activity_participants SET completion_state=?,updated_at=datetime('now')
                WHERE activity_id=? AND child_key=? AND completion_state IN (?,?) AND activity_id IN
                (SELECT id FROM family_activities WHERE status!='planned')",params![state, activity_id, child_key, from, state])?;
            ensure!(changed == 1, "This role is unavailable");
        }
        PlannerEdit::Respond {
            activity_id,
            child_key,
            response,
            note,
        } => {
            require_member(&children, &child_key)?;
            let (answer, state) = match response {
                Response::ComeBackLater => ("come_back_later", "come_back_later"),
                Response::AskForHelp => ("ask_for_help", "open"),
                Response::DoneForToday => ("done_for_today", "open"),
            };
            let changed = tx.execute(
                "UPDATE family_activity_participants SET learner_response=?,learner_note=?,
                completion_state=?,responded_at=datetime('now'),updated_at=datetime('now')
                WHERE activity_id=? AND child_key=? AND completion_state='open' AND activity_id IN
                (SELECT id FROM family_activities WHERE status!='planned')",
                params![
                    answer,
                    note.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                    state,
                    activity_id,
                    child_key
                ],
            )?;
            ensure!(changed == 1, "This role is unavailable");
        }
        PlannerEdit::Start { activity_id } => {
            let status = session_status(tx, &children, &activity_id)?;
            ensure!(status != "ended", "This session has ended");
            tx.execute("UPDATE family_activities SET status='in_progress',updated_at=datetime('now') WHERE id=? AND status='planned'",[activity_id])?;
        }
        PlannerEdit::Swap {
            activity_id,
            first,
            second,
        } => {
            let status = session_status(tx, &children, &activity_id)?;
            ensure!(
                status != "ended" && first != second,
                "Choose two open sibling roles"
            );
            let role = |child: &str| -> Result<(String, String)> {
                require_member(&children, child)?;
                Ok(tx.query_row(
                    "SELECT role_title, role_prompt FROM family_activity_participants
                     WHERE activity_id=? AND child_key=? AND completion_state='open'",
                    params![activity_id, child],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            };
            let first_role = role(&first)?;
            let second_role = role(&second)?;
            for (child, (title, prompt)) in [(first, second_role), (second, first_role)] {
                tx.execute(
                    "UPDATE family_activity_participants SET role_title=?, role_prompt=?, updated_at=datetime('now')
                     WHERE activity_id=? AND child_key=?",
                    params![title, prompt, activity_id, child],
                )?;
            }
        }
        PlannerEdit::Plan {
            title,
            scheduled_day,
            duration_minutes,
            materials,
            roles,
        } => {
            ensure!(
                !title.trim().is_empty() && !roles.is_empty(),
                "An activity needs a title and a participant"
            );
            let id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO family_activities(id,title,scheduled_day,duration_minutes,materials_json) VALUES(?,?,?,?,?)",
                params![id, title.trim(), scheduled_day.to_string(), duration_minutes, serde_json::to_string(&materials)?])?;
            for (order, role) in roles.iter().enumerate() {
                require_member(&children, &role.child_key)?;
                ensure!(
                    !role.role_title.trim().is_empty(),
                    "Enter a role for each participant"
                );
                tx.execute("INSERT INTO family_activity_participants(activity_id,child_key,display_order,role_title,role_prompt) VALUES(?,?,?,?,?)",
                    params![id, role.child_key, i64::try_from(order)?, role.role_title.trim(), role.role_prompt.trim()])?;
            }
        }
    }
    Ok(())
}

fn session_status(conn: &Connection, children: &[PlannerChild], id: &str) -> Result<String> {
    let status = conn.query_row(
        "SELECT status FROM family_activities WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let mut stmt =
        conn.prepare("SELECT child_key FROM family_activity_participants WHERE activity_id=?")?;
    let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
    let mut members = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    members.retain(|key| children.iter().any(|c| &c.child_key == key));
    ensure!(
        !members.is_empty(),
        "No current family members on this activity"
    );
    Ok(status)
}

fn require_member(children: &[PlannerChild], key: &str) -> Result<()> {
    ensure!(
        children.iter().any(|c| c.child_key == key),
        "Child is unavailable in this family"
    );
    Ok(())
}

pub fn read_week(conn: &Connection, start: NaiveDate) -> Result<PlannerWeek> {
    let tx = conn.unchecked_transaction()?;
    require_guardian(&tx)?;
    let children = list_children(&tx)?;
    let end = start
        .checked_add_days(Days::new(7))
        .ok_or_else(|| anyhow::anyhow!("Invalid week"))?;
    let start = start.to_string();
    let end = end.to_string();
    let mut activities = Vec::new();
    let mut carry_over = Vec::new();
    let mut duration_minutes = 0;
    {
        let mut stmt = tx.prepare("SELECT id,title,scheduled_day,duration_minutes,materials_json,status FROM family_activities
            WHERE scheduled_day < ?2 AND (scheduled_day >= ?1 OR (status!='planned' AND EXISTS (
                SELECT 1 FROM family_activity_participants p WHERE p.activity_id=family_activities.id AND p.completion_state!='finished'))) ORDER BY scheduled_day,created_at,id")?;
        let mut participants = tx.prepare(
            "SELECT child_key,role_title,role_prompt,completion_state,learner_response,learner_note
            FROM family_activity_participants WHERE activity_id=? ORDER BY display_order,child_key",
        )?;
        let mut rows = stmt.query(params![start, end])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let roles = participants.query_map([&id], |r| {
                Ok(Participant {
                    child_key: r.get(0)?,
                    role_title: r.get(1)?,
                    role_prompt: r.get(2)?,
                    completion_state: r.get(3)?,
                    learner_response: r.get(4)?,
                    learner_note: r.get(5)?,
                })
            })?;
            let mut roles = roles.collect::<rusqlite::Result<Vec<_>>>()?;
            roles.retain(|r| children.iter().any(|c| c.child_key == r.child_key));
            let day: String = row.get(2)?;
            let earlier = day < start;
            if earlier {
                roles.retain(|r| r.completion_state != "finished");
            }
            if roles.is_empty() {
                continue;
            }
            let minutes: u32 = row.get(3)?;
            let list = if earlier {
                &mut carry_over
            } else {
                duration_minutes += u64::from(minutes);
                &mut activities
            };
            list.push(Activity {
                id,
                title: row.get(1)?,
                scheduled_day: day,
                duration_minutes: minutes,
                materials: serde_json::from_str(&row.get::<_, String>(4)?)?,
                status: row.get(5)?,
                participants: roles,
            });
        }
    }
    let mut observations = {
        let mut stmt = tx.prepare("SELECT id,child_key,observed_on,body FROM guardian_observations WHERE observed_on>=? AND observed_on<? ORDER BY observed_on DESC,created_at DESC,id")?;
        let rows = stmt.query_map(params![start, end], |r| {
            Ok(Observation {
                id: r.get(0)?,
                child_key: r.get(1)?,
                observed_on: r.get(2)?,
                body: r.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    observations.retain(|o| children.iter().any(|c| c.child_key == o.child_key));
    let mut goals = {
        let mut stmt = tx.prepare("SELECT id,child_key,title,proposed_by,authorship,status,learner_accepted,guardian_accepted FROM family_goals WHERE is_private=0 ORDER BY created_at,id")?;
        let rows = stmt.query_map([], |r| {
            Ok(FamilyGoal {
                id: r.get(0)?,
                child_key: r.get(1)?,
                title: r.get(2)?,
                proposed_by: r.get(3)?,
                authorship: r.get(4)?,
                status: r.get(5)?,
                learner_accepted: r.get(6)?,
                guardian_accepted: r.get(7)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    goals.retain(|g| children.iter().any(|c| c.child_key == g.child_key));
    tx.commit()?;
    Ok(PlannerWeek {
        children,
        activities,
        carry_over,
        duration_minutes,
        observations,
        goals,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LearnerChoice {
    Propose {
        title: String,
    },
    Accept {
        goal_id: String,
    },
    Respond {
        activity_id: String,
        response: Response,
        note: Option<String>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LearnerRequest {
    pub id: Uuid,
    pub choice: LearnerChoice,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LearnerRole {
    pub id: String,
    pub title: String,
    pub role: String,
    pub prompt: String,
    pub can_respond: bool,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct LearnerGoal {
    pub id: String,
    pub title: String,
    pub authorship: String,
    pub can_accept: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LearnerPlan {
    pub guardian_name: String,
    pub roles: Vec<LearnerRole>,
    pub goals: Vec<LearnerGoal>,
}

pub fn learner_plan(conn: &Connection, learner: &str) -> Result<LearnerPlan> {
    require_guardian(conn)?;
    let guardian_name = conn.query_row(
        "SELECT coalesce(NULLIF(display_name,''),stake_address) FROM local_identity WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare("SELECT a.id,a.title,p.role_title,p.role_prompt,
      a.status!='planned' AND p.completion_state='open' FROM family_activity_participants p
      JOIN family_activities a ON a.id=p.activity_id WHERE child_key=? AND completion_state!='finished'
      ORDER BY a.scheduled_day,a.id")?;
    let roles = stmt
        .query_map([learner], |r| {
            Ok(LearnerRole {
                id: r.get(0)?,
                title: r.get(1)?,
                role: r.get(2)?,
                prompt: r.get(3)?,
                can_respond: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare(
        "SELECT id,title,authorship,status='proposed' AND proposed_by='guardian'
      FROM family_goals WHERE child_key=? AND is_private=0 ORDER BY created_at,id",
    )?;
    let goals = stmt
        .query_map([learner], |r| {
            Ok(LearnerGoal {
                id: r.get(0)?,
                title: r.get(1)?,
                authorship: r.get(2)?,
                can_accept: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(LearnerPlan {
        guardian_name,
        roles,
        goals,
    })
}

pub fn receive_learner_choice(
    conn: &Connection,
    learner: &str,
    request: &LearnerRequest,
) -> Result<()> {
    crate::db::with_typed_transaction(conn, || {
        require_guardian(conn)?;
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO family_planner_receipts(child_key,id) VALUES(?,?)",
            params![learner, request.id.to_string()],
        )?;
        if inserted == 0 {
            return Ok(());
        }
        let child_key = learner.to_string();
        let edit = match &request.choice {
            LearnerChoice::Accept { goal_id } => PlannerEdit::AcceptGoal {
                child_key,
                goal_id: goal_id.clone(),
                actor: Actor::Learner,
            },
            LearnerChoice::Propose { title } => {
                ensure!(title.chars().count() <= 500, "Goal too long");
                PlannerEdit::Goal {
                    child_key,
                    title: title.clone(),
                    intent: GoalIntent::LearnerProposal,
                }
            }
            LearnerChoice::Respond {
                activity_id,
                response,
                note,
            } => {
                ensure!(
                    note.as_ref()
                        .is_none_or(|text| text.chars().count() <= 1000),
                    "Response too long"
                );
                PlannerEdit::Respond {
                    child_key,
                    activity_id: activity_id.clone(),
                    response: response.clone(),
                    note: note.clone(),
                }
            }
        };
        apply_edit(conn, edit)
    })
}

pub mod local;

#[derive(Serialize, Deserialize)]
pub struct PlannerReply {
    pub plan: LearnerPlan,
    pub waiting: i64,
    pub declined: i64,
}

#[cfg(test)]
#[path = "family_planner_tests.rs"]
mod tests;
