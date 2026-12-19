//! Demo people for the opt-in dev seed picker in `dev_seeds.rs`, so a seeded
//! profile shows co-instructors, moderators, hosts and other authors.
//!
//! The cast are display rows only. None of them has a key, wallet, profile or
//! credential, so nothing here can sign, log in or be looked up, and no row
//! written here is announced to the network:
//!
//! - DIDs use the reserved `did:example` method and stake addresses are not
//!   bech32, so neither can resolve. Courses credited to a cast member keep
//!   `creator_did` empty, and calls they hosted record no host DID.
//! - Discussion rows are written without a signed `discussion_events` row (the
//!   only thing the gossip relay re-shares) and carry a
//!   [`LOCAL_EXAMPLE_EVENT_PREFIX`] event id, which `act_on_discussion`
//!   refuses to vote on, answer, edit or report.
//! - `fetch_user_profile` answers a cast DID or username with an error before
//!   it asks the DHT, a relay or a peer.
//!
//! Release built-in data (`db/bundled.rs`, `demo_courses.rs`,
//! `demo_resources.rs`) never uses this module and creates no people.

use rusqlite::{params, Connection};

use crate::crypto::hash::entity_id;
use crate::db::discussions::LOCAL_EXAMPLE_EVENT_PREFIX;
use crate::domain::discussions::PostContent;
use crate::domain::people::{self, NameSnapshot, PersonRef};

/// One dev-seed demo person: a name for cards, nothing else.
pub(crate) struct DemoPerson {
    key: &'static str,
    display_name: Option<&'static str>,
    username: Option<&'static str>,
}

const AMARA: DemoPerson = DemoPerson {
    key: "amara",
    display_name: Some("Amara Okafor"),
    username: Some("amara_okafor"),
};
const MATEO: DemoPerson = DemoPerson {
    key: "mateo",
    display_name: Some("Mateo Álvarez"),
    username: Some("mateo_alvarez"),
};
const MEI: DemoPerson = DemoPerson {
    key: "mei",
    display_name: Some("Mei Lin"),
    username: Some("meilin"),
};
const PRIYA: DemoPerson = DemoPerson {
    key: "priya",
    display_name: Some("Priya Raghavan"),
    username: Some("priya_r"),
};
/// Shows the `@username` fallback.
const RAVI: DemoPerson = DemoPerson {
    key: "ravi",
    display_name: None,
    username: Some("ravi_k"),
};
/// Shows the neutral role label.
const UNNAMED: DemoPerson = DemoPerson {
    key: "unnamed",
    display_name: None,
    username: None,
};

pub(crate) const CAST: &[&DemoPerson] = &[&AMARA, &MATEO, &MEI, &PRIYA, &RAVI, &UNNAMED];

/// Every placeholder DID starts with this, cast and anonymous voters alike.
const DID_PREFIX: &str = "did:example:alexandria-dev-seed-";

impl DemoPerson {
    fn did(&self) -> String {
        format!("{DID_PREFIX}{}", self.key)
    }
    fn stake_address(&self) -> String {
        format!("dev-seed-person-{}", self.key)
    }
    fn snapshot(&self) -> NameSnapshot {
        NameSnapshot::sanitized(self.display_name, self.username)
    }
    fn person(&self) -> PersonRef {
        self.snapshot().person(Some(&self.did()))
    }
    /// The name a call would have heard them announce.
    fn call_name(&self) -> Option<String> {
        self.display_name
            .map(str::to_owned)
            .or_else(|| self.username.map(|u| format!("@{u}")))
    }
}

/// Whether `did` is a dev-seed placeholder, which nothing may look up.
pub(crate) fn is_placeholder_did(did: &str) -> bool {
    did.starts_with(DID_PREFIX)
}

/// Whether `username` belongs to the dev-seed cast. Only dev builds hold
/// cast rows, so release builds never refuse a real username this way.
pub(crate) fn is_cast_username(username: &str) -> bool {
    super::dev_seeds::enabled() && CAST.iter().any(|p| p.username == Some(username))
}

/// Who wrote, hosted or joined something: the local profile or a cast member.
#[derive(Clone, Copy)]
enum Who {
    Me,
    Cast(&'static DemoPerson),
}

struct Local {
    did: String,
    stake_address: String,
    name: NameSnapshot,
}

fn local(conn: &Connection) -> Result<Local, String> {
    Ok(Local {
        did: people::own_did(conn)
            .ok_or("This profile has no DID yet. Unlock it and try again.")?,
        stake_address: super::dev_seeds::owner(conn)?,
        name: people::own_snapshot(conn),
    })
}

// ── Courses and tutorials ──────────────────────────────────────────

struct CourseCredit {
    seed: &'static str,
    /// `None` keeps the local profile as author.
    author: Option<&'static DemoPerson>,
    co_instructors: &'static [&'static DemoPerson],
}

const COURSE_CREDITS: &[CourseCredit] = &[
    CourseCredit {
        seed: "course:course_algo_101",
        author: None,
        co_instructors: &[&AMARA],
    },
    CourseCredit {
        seed: "course:course_web_fullstack",
        author: None,
        co_instructors: &[&MATEO, &RAVI, &UNNAMED, &MEI],
    },
    CourseCredit {
        seed: "course:course_civics_101",
        author: None,
        co_instructors: &[&PRIYA],
    },
    CourseCredit {
        seed: "course:course_ml_foundations",
        author: Some(&MEI),
        co_instructors: &[&PRIYA],
    },
    CourseCredit {
        seed: "course:course_ux_design",
        author: Some(&AMARA),
        co_instructors: &[],
    },
    CourseCredit {
        seed: "video:web-video-lab",
        author: Some(&MATEO),
        co_instructors: &[&AMARA, &MEI, &RAVI],
    },
];

/// Credit a just-seeded course to its demo team, when it has one. A course
/// moved to a cast author stays on this device: it has no owner DID, so it
/// cannot be published, and a later publish of a course the profile still
/// owns signs the real staff roster, not these names.
pub(super) fn credit_course(conn: &Connection, seed: &str, course_id: &str) -> Result<(), String> {
    match COURSE_CREDITS.iter().find(|c| c.seed == seed) {
        Some(credit) => apply_credit(conn, course_id, credit.author, credit.co_instructors),
        None => Ok(()),
    }
}

fn apply_credit(
    conn: &Connection,
    course_id: &str,
    author: Option<&DemoPerson>,
    co_instructors: &[&DemoPerson],
) -> Result<(), String> {
    let co = serde_json::to_string(
        &co_instructors
            .iter()
            .map(|p| p.person())
            .collect::<Vec<_>>(),
    )
    .map_err(|e| e.to_string())?;
    match author {
        Some(author) => {
            let name = author.snapshot();
            conn.execute(
                "UPDATE courses SET author_address=?2, author_name=?3, author_username=?4, creator_did=NULL, co_instructors_json=?5 WHERE id=?1",
                params![course_id, author.stake_address(), name.display_name, name.username, co],
            )
        }
        None => conn.execute(
            "UPDATE courses SET co_instructors_json=?2 WHERE id=?1",
            params![course_id, co],
        ),
    }
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// A one-video tutorial built from a corpus tutorial's title, description
/// and cover, playing a bundled teaching clip.
pub(super) struct Tutorial {
    pub(super) key: &'static str,
    corpus_id: &'static str,
    pub(super) media_id: &'static str,
    author: Option<&'static DemoPerson>,
    co_instructors: &'static [&'static DemoPerson],
}

pub(super) const TUTORIALS: &[Tutorial] = &[
    Tutorial {
        key: "big-o",
        corpus_id: "course_tut_bigO",
        media_id: "counting",
        author: None,
        co_instructors: &[&MEI],
    },
    Tutorial {
        key: "async-await",
        corpus_id: "course_tut_asyncawait",
        media_id: "state",
        author: Some(&RAVI),
        co_instructors: &[&MATEO],
    },
];

fn corpus_tutorial(id: &str) -> Result<serde_json::Value, String> {
    let corpus: serde_json::Value =
        serde_json::from_str(include_str!("../../../demo-world/content/courses.json"))
            .map_err(|e| e.to_string())?;
    corpus["courses"]
        .as_array()
        .and_then(|courses| courses.iter().find(|c| c["id"] == id))
        .cloned()
        .ok_or_else(|| format!("Missing corpus tutorial: {id}"))
}

/// Title and picker description of a tutorial seed.
pub(super) fn tutorial_summary(tutorial: &Tutorial) -> Result<(String, String), String> {
    let source = corpus_tutorial(tutorial.corpus_id)?;
    let text = |key: &str| source[key].as_str().unwrap_or_default().to_owned();
    Ok((text("title"), text("description")))
}

pub(super) fn install_tutorial(
    conn: &Connection,
    key: &str,
    course_id: &str,
) -> Result<(), String> {
    let tutorial = TUTORIALS
        .iter()
        .find(|t| t.key == key)
        .ok_or("Unknown tutorial")?;
    let source = corpus_tutorial(tutorial.corpus_id)?;
    let owner = super::dev_seeds::owner(conn)?;
    let owner_name = people::own_snapshot(conn);
    let (lesson_title, duration) = super::demo_resources::media_info(tutorial.media_id)?;
    let skills = source["skill_ids"].to_string();
    crate::db::with_transaction(conn, || {
        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO courses (id,title,description,author_address,tags,skill_ids,thumbnail_svg,kind,status,provenance,author_name,author_username) VALUES (?1,?2,?3,?4,?5,?6,?7,'tutorial','draft','ai_generated',?8,?9)",
                params![
                    course_id,
                    source["title"].as_str(),
                    format!(
                        "AI-generated example for review. One narrated video with a synthetic voice. {}",
                        source["description"].as_str().unwrap_or_default()
                    ),
                    owner,
                    source["tags"].to_string(),
                    skills,
                    source["thumbnail_svg"].as_str(),
                    owner_name.display_name,
                    owner_name.username
                ],
            )
            .map_err(|e| e.to_string())?;
        if inserted == 0 {
            return Ok(());
        }
        let chapter_id = entity_id(&[course_id, "lesson"]);
        let element_id = entity_id(&[&chapter_id, tutorial.media_id]);
        conn.execute(
            "INSERT INTO course_chapters (id,course_id,title,position) VALUES (?1,?2,?3,0)",
            params![chapter_id, course_id, source["title"].as_str()],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO course_elements (id,chapter_id,title,element_type,content_cid,position,duration_seconds) VALUES (?1,?2,?3,'video',?4,0,?5)",
            params![
                element_id,
                chapter_id,
                lesson_title,
                super::demo_resources::media_cid(tutorial.media_id)?,
                duration
            ],
        )
        .map_err(|e| e.to_string())?;
        for skill in source["skill_ids"].as_array().into_iter().flatten() {
            conn.execute(
                "INSERT INTO element_skill_tags (element_id,skill_id,weight) VALUES (?1,?2,1.0)",
                params![element_id, skill.as_str()],
            )
            .map_err(|e| e.to_string())?;
        }
        apply_credit(conn, course_id, tutorial.author, tutorial.co_instructors)
    })
}

// ── Discussions ────────────────────────────────────────────────────

struct Comment {
    by: Who,
    body: &'static str,
    hours_ago: i64,
    /// Index of the comment this one answers; `None` answers the post.
    reply_to: Option<usize>,
}

pub(super) struct Thread {
    pub(super) key: &'static str,
    pub(super) field: &'static str,
    by: Who,
    pub(super) title: &'static str,
    pub(super) body: &'static str,
    link: Option<&'static str>,
    hours_ago: i64,
    /// Net votes, including the local profile's own.
    score: i64,
    my_vote: i64,
    comments: &'static [Comment],
}

pub(super) const THREADS: &[Thread] = &[
    Thread {
        key: "arrays-first",
        field: "sf_cs",
        by: Who::Cast(&AMARA),
        title: "Should arrays come before objects in a first course?",
        body: "I have taught both orders. Starting with arrays made loops click sooner, but students then wrote parallel arrays for everything. What order works for you, and what do you do about the bad habits each one leaves?",
        link: None,
        hours_ago: 26,
        score: 31,
        my_vote: 1,
        comments: &[
            Comment { by: Who::Cast(&MATEO), body: "Arrays first, then one lesson that rewrites a parallel-array program with objects. The rewrite is the lesson.", hours_ago: 24, reply_to: None },
            Comment { by: Who::Me, body: "We tried objects first last term. Fewer parallel arrays, but loops took a week longer to land.", hours_ago: 20, reply_to: None },
            Comment { by: Who::Cast(&RAVI), body: "Did the extra week pay off later, in the data structures unit?", hours_ago: 18, reply_to: Some(1) },
            Comment { by: Who::Cast(&PRIYA), body: "I start with a list of strings and only introduce indexes when someone asks for the third item.", hours_ago: 9, reply_to: None },
        ],
    },
    Thread {
        key: "grid-first",
        field: "sf_web",
        by: Who::Cast(&MATEO),
        title: "Grid first, flexbox second: has anyone tried it?",
        body: "Page layout is a grid problem; flexbox is for the row of buttons inside it. I am rewriting my layout unit in that order and would like to hear from anyone who already has.",
        link: Some("https://example.org/layout-unit-outline"),
        hours_ago: 72,
        score: 12,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Cast(&MEI), body: "Yes, and the questions changed from 'why won't this centre' to 'which track is this in'. Better questions.", hours_ago: 70, reply_to: None },
            Comment { by: Who::Cast(&UNNAMED), body: "Keep one flexbox exercise early: a nav bar. Otherwise people force grid onto it.", hours_ago: 50, reply_to: None },
        ],
    },
    Thread {
        key: "budget-literacy",
        field: "sf_civics",
        by: Who::Me,
        title: "Budget literacy before the constitution?",
        body: "Learners ask where the money goes long before they ask how a bill becomes law. I am considering opening the civics course with reading a city budget. What would you cut to make room?",
        link: None,
        hours_ago: 5,
        score: 4,
        my_vote: 0,
        comments: &[Comment { by: Who::Cast(&PRIYA), body: "Cut the timeline of amendments. Nobody remembers it, and the budget unit teaches the same separation of powers.", hours_ago: 3, reply_to: None }],
    },
    Thread {
        key: "gentle-critique",
        field: "sf_design",
        by: Who::Cast(&MEI),
        title: "How do you run a critique that beginners don't dread?",
        body: "My first critique session of the term went quiet after the second student. I want a format that keeps it honest without anyone feeling ambushed.",
        link: None,
        hours_ago: 216,
        score: 18,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Cast(&AMARA), body: "Students write two questions about their own work before anyone else speaks. The critique answers those first.", hours_ago: 210, reply_to: None },
            Comment { by: Who::Cast(&MATEO), body: "Critique the work of last year's class first. Nobody in the room owns it.", hours_ago: 200, reply_to: None },
            Comment { by: Who::Me, body: "Silent critique on sticky notes for ten minutes, then talk. Quieter students get heard.", hours_ago: 190, reply_to: None },
            Comment { by: Who::Cast(&MEI), body: "Trying the sticky notes on Thursday. Thank you.", hours_ago: 188, reply_to: Some(2) },
            Comment { by: Who::Cast(&PRIYA), body: "Ban 'I like it'. Ask what it does instead.", hours_ago: 120, reply_to: None },
        ],
    },
    Thread {
        key: "proof-by-contradiction",
        field: "sf_math",
        by: Who::Cast(&RAVI),
        title: "Is proof by contradiction ever the wrong choice?",
        body: "A student proved a direct statement by contradiction and the grader took marks off for style. The proof was valid. Should style ever cost marks?",
        link: None,
        hours_ago: 336,
        score: -2,
        my_vote: 0,
        comments: &[],
    },
    Thread {
        key: "first-disclosure",
        field: "sf_cyber",
        by: Who::Cast(&UNNAMED),
        title: "My first responsible disclosure: what I wish I had known",
        body: "Write down every step as you go, agree on a date before you share details, and expect silence for a while. Happy to answer questions.",
        link: None,
        hours_ago: 1,
        score: 0,
        my_vote: 0,
        comments: &[],
    },
    Thread {
        key: "dataset-licences",
        field: "sf_data",
        by: Who::Cast(&PRIYA),
        title: "Where do you find datasets with clear licences?",
        body: "Half the datasets my students find have no licence at all. Where do you look for ones you can use in graded work?",
        link: None,
        hours_ago: 1008,
        score: 7,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Me, body: "Government open-data portals usually state a licence on every dataset page.", hours_ago: 1000, reply_to: None },
            Comment { by: Who::Cast(&MEI), body: "Generate a synthetic set when nothing fits, and say so in the exercise.", hours_ago: 990, reply_to: None },
        ],
    },
];

pub(super) fn thread_id(key: &str) -> String {
    entity_id(&["dev-seed-discussion-v1", key])
}

pub(super) fn install_thread(conn: &Connection, key: &str) -> Result<(), String> {
    let thread = THREADS
        .iter()
        .find(|t| t.key == key)
        .ok_or("Unknown discussion")?;
    let me = local(conn)?;
    let now = chrono::Utc::now().timestamp();
    let author = |who: Who| match who {
        Who::Me => (me.did.clone(), me.name.clone()),
        Who::Cast(person) => (person.did(), person.snapshot()),
    };
    let id = thread_id(key);
    let event = format!("{LOCAL_EXAMPLE_EVENT_PREFIX}{id}");
    crate::db::with_transaction(conn, || {
        if !conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM subject_fields WHERE id=?1)",
                [thread.field],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
        {
            return Err(format!("Subject field {} is not installed", thread.field));
        }
        let content = PostContent {
            title: thread.title.into(),
            body: thread.body.into(),
            post_kind: if thread.link.is_some() {
                "link"
            } else {
                "text"
            }
            .into(),
            url: thread.link.map(str::to_owned),
            video_cid: None,
            thumbnail_cid: None,
        };
        let (did, name) = author(thread.by);
        conn.execute(
            "INSERT OR IGNORE INTO discussion_items (id,thread_id,parent_id,subject_field_id,author_did,content_json,body,created_at,revision,event_id,credential_proof_ids,author_display_name,author_username) VALUES (?1,?1,NULL,?2,?3,?4,?5,?6,0,?7,'[]',?8,?9)",
            params![id, thread.field, did, serde_json::to_string(&content).map_err(|e| e.to_string())?, thread.body, now - thread.hours_ago * 3600, event, name.display_name, name.username],
        )
        .map_err(|e| e.to_string())?;
        let comment_ids: Vec<String> = (0..thread.comments.len())
            .map(|n| entity_id(&[&id, &n.to_string()]))
            .collect();
        for (n, comment) in thread.comments.iter().enumerate() {
            let parent = comment
                .reply_to
                .map_or(id.clone(), |index| comment_ids[index].clone());
            let (did, name) = author(comment.by);
            conn.execute(
                "INSERT OR IGNORE INTO discussion_items (id,thread_id,parent_id,subject_field_id,author_did,body,created_at,revision,event_id,credential_proof_ids,author_display_name,author_username) VALUES (?1,?2,?3,?4,?5,?6,?7,0,?8,'[]',?9,?10)",
                params![comment_ids[n], id, parent, thread.field, did, comment.body, now - comment.hours_ago * 3600, format!("{LOCAL_EXAMPLE_EVENT_PREFIX}{}", comment_ids[n]), name.display_name, name.username],
            )
            .map_err(|e| e.to_string())?;
        }
        // Anonymous placeholder voters make up the score besides our own vote.
        let others = thread.score - thread.my_vote;
        let mut votes: Vec<(String, i64)> = (0..others.abs())
            .map(|n| (format!("{DID_PREFIX}voter-{n}"), others.signum()))
            .collect();
        if thread.my_vote != 0 {
            votes.push((me.did.clone(), thread.my_vote));
        }
        for (voter, value) in votes {
            conn.execute(
                "INSERT OR IGNORE INTO discussion_votes (item_id,actor_did,value,revision,event_id) VALUES (?1,?2,?3,0,?4)",
                params![id, voter, value, event],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

// ── Classrooms ─────────────────────────────────────────────────────

struct ClassroomCredit {
    seed: &'static str,
    moderators: &'static [&'static DemoPerson],
    members: &'static [&'static DemoPerson],
}

const CLASSROOM_CREDITS: &[ClassroomCredit] = &[
    ClassroomCredit {
        seed: "classroom:algorithms",
        moderators: &[&AMARA, &PRIYA],
        members: &[&MATEO, &RAVI],
    },
    ClassroomCredit {
        seed: "classroom:web",
        moderators: &[&UNNAMED],
        members: &[&MEI],
    },
];

fn add_members(
    conn: &Connection,
    classroom_id: &str,
    role: &str,
    people: &[&DemoPerson],
) -> Result<(), String> {
    for person in people {
        let name = person.snapshot();
        conn.execute(
            "INSERT OR IGNORE INTO classroom_members (classroom_id,stake_address,role,display_name,username) VALUES (?1,?2,?3,?4,?5)",
            params![classroom_id, person.stake_address(), role, name.display_name, name.username],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Add the demo moderators and members of a just-seeded example classroom.
pub(super) fn credit_classroom(
    conn: &Connection,
    seed: &str,
    classroom_id: &str,
) -> Result<(), String> {
    let Some(credit) = CLASSROOM_CREDITS.iter().find(|c| c.seed == seed) else {
        return Ok(());
    };
    add_members(conn, classroom_id, "moderator", credit.moderators)?;
    add_members(conn, classroom_id, "member", credit.members)
}

/// A classroom a cast member runs, which the local profile has joined.
pub(super) struct JoinedClassroom {
    pub(super) key: &'static str,
    pub(super) name: &'static str,
    pub(super) description: &'static str,
    owner: &'static DemoPerson,
    moderators: &'static [&'static DemoPerson],
    members: &'static [&'static DemoPerson],
    channels: &'static [&'static str],
}

pub(super) const JOINED_CLASSROOMS: &[JoinedClassroom] = &[JoinedClassroom {
    key: "paper-circle",
    name: "Paper Reading Circle (Example)",
    description: "Example classroom someone else runs, which you have joined as a member.",
    owner: &MEI,
    moderators: &[&MATEO, &PRIYA],
    members: &[&AMARA, &RAVI],
    channels: &["general", "papers"],
}];

pub(super) fn joined_classroom_id(owner: &str, key: &str) -> String {
    entity_id(&["dev-seed-classroom-v1", owner, key])
}

pub(super) fn install_joined_classroom(conn: &Connection, key: &str) -> Result<(), String> {
    let room = JOINED_CLASSROOMS
        .iter()
        .find(|r| r.key == key)
        .ok_or("Unknown classroom")?;
    let me = local(conn)?;
    let id = joined_classroom_id(&me.stake_address, key);
    crate::db::with_transaction(conn, || {
        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO classrooms (id,name,description,owner_address) VALUES (?1,?2,?3,?4)",
                params![id, room.name, room.description, room.owner.stake_address()],
            )
            .map_err(|e| e.to_string())?;
        if inserted == 0 {
            return Ok(());
        }
        add_members(conn, &id, "owner", &[room.owner])?;
        add_members(conn, &id, "moderator", room.moderators)?;
        add_members(conn, &id, "member", room.members)?;
        conn.execute(
            "INSERT INTO classroom_members (classroom_id,stake_address,role,display_name,username) VALUES (?1,?2,'member',?3,?4)",
            params![id, me.stake_address, me.name.display_name, me.name.username],
        )
        .map_err(|e| e.to_string())?;
        for (position, name) in room.channels.iter().enumerate() {
            conn.execute(
                "INSERT INTO classroom_channels (id,classroom_id,name,channel_type,position) VALUES (?1,?2,?3,'text',?4)",
                params![entity_id(&[&id, name]), id, name, position as i64],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

// ── Tutoring ───────────────────────────────────────────────────────

/// A finished call, recorded the way this device records a real one: a
/// hosted call names this profile with its DID; a joined call names the host
/// only by the name they announced, and lists the other names heard.
pub(super) struct Call {
    pub(super) key: &'static str,
    pub(super) title: &'static str,
    host: Who,
    guests: &'static [&'static DemoPerson],
    days_ago: i64,
}

pub(super) const CALLS: &[Call] = &[
    Call {
        key: "graph-review",
        title: "Graph traversal review",
        host: Who::Me,
        guests: &[&AMARA, &RAVI],
        days_ago: 2,
    },
    Call {
        key: "essay-feedback",
        title: "Essay structure feedback",
        host: Who::Cast(&PRIYA),
        guests: &[&MEI],
        days_ago: 5,
    },
    Call {
        key: "office-hours",
        title: "Web project office hours",
        host: Who::Cast(&MATEO),
        guests: &[&AMARA, &MEI, &PRIYA, &RAVI],
        days_ago: 12,
    },
    Call {
        key: "pair-debugging",
        title: "Pair debugging session",
        host: Who::Cast(&UNNAMED),
        guests: &[],
        days_ago: 20,
    },
];

pub(super) fn call_id(key: &str) -> String {
    entity_id(&["dev-seed-call-v1", key])
}

pub(super) fn install_call(conn: &Connection, key: &str) -> Result<(), String> {
    let call = CALLS.iter().find(|c| c.key == key).ok_or("Unknown call")?;
    let (host_did, host_name) = match call.host {
        Who::Me => {
            let me = local(conn)?;
            (Some(me.did), me.name.display_name)
        }
        Who::Cast(person) => (None, person.display_name.map(str::to_owned)),
    };
    let guests = serde_json::to_string(
        &call
            .guests
            .iter()
            .filter_map(|p| p.call_name())
            .collect::<Vec<_>>(),
    )
    .map_err(|e| e.to_string())?;
    let started = format!("-{} days", call.days_ago);
    conn.execute(
        "INSERT OR IGNORE INTO tutoring_sessions (id,title,ticket,status,created_at,ended_at,kind,host_did,host_display_name,participant_names_json) VALUES (?1,?2,NULL,'ended',datetime('now',?3),datetime('now',?3,'+50 minutes'),'tutoring',?4,?5,?6)",
        params![call_id(key), call.title, started, host_did, host_name, guests],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_names_are_clean_and_identifiers_cannot_resolve() {
        for person in CAST {
            assert!(person.snapshot().validate().is_ok());
            assert!(is_placeholder_did(&person.did()));
            assert!(person.did().starts_with("did:example:"));
            assert!(!person.stake_address().starts_with("stake"));
            if let Some(username) = person.username {
                assert_eq!(people::clean_username(username).as_deref(), Some(username));
                assert!(is_cast_username(username));
            }
        }
        assert!(CAST
            .iter()
            .any(|p| p.display_name.is_none() && p.username.is_some()));
        assert!(CAST.iter().any(|p| p.snapshot().is_empty()));
        assert!(!is_placeholder_did("did:peer:4zQmExample"));
        assert!(!is_cast_username("someone_real"));
    }
}
