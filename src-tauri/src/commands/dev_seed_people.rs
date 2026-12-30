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
pub(super) const DID_PREFIX: &str = "did:example:alexandria-dev-seed-";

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

pub(super) fn teaching_example(did: &str) -> Option<(String, PersonRef)> {
    if !super::dev_seeds::enabled() {
        return None;
    }
    CAST.iter()
        .find(|person| person.did() == did)
        .map(|person| (person.stake_address(), person.person()))
}

/// Whether a lookup of `username` should be refused as a dev-seed cast member.
/// Only development builds refuse by name: in a published build the name may
/// belong to a real person, and links to the cast always carry their DID.
pub(crate) fn is_cast_username(username: &str) -> bool {
    super::dev_seeds::development_build() && CAST.iter().any(|p| p.username == Some(username))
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
/// and cover, playing a bundled teaching clip. Open-licence clips are silent,
/// so their notes follow as a second lesson.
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
    Tutorial {
        key: "linear-regression",
        corpus_id: "course_tut_ml_regression",
        media_id: "ov_regression_errors",
        author: None,
        co_instructors: &[&MEI],
    },
    Tutorial {
        key: "aes",
        corpus_id: "course_tut_aes",
        media_id: "ov_xor_key",
        author: None,
        co_instructors: &[&RAVI],
    },
    Tutorial {
        key: "user-interviews",
        corpus_id: "course_tut_ux_interviews",
        media_id: "ov_typing_fluent",
        author: None,
        co_instructors: &[&AMARA],
    },
    Tutorial {
        key: "constitution",
        corpus_id: "course_tut_civ_constitution",
        media_id: "ov_constitution_care",
        author: None,
        co_instructors: &[&PRIYA],
    },
    Tutorial {
        key: "national-budget",
        corpus_id: "course_tut_civ_budget",
        media_id: "ov_mint_quarters",
        author: None,
        co_instructors: &[&PRIYA],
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
    let notes = super::demo_resources::video_notes(tutorial.media_id)?;
    let format = if notes.is_some() {
        "One silent open-licence video clip with notes."
    } else {
        "One narrated video with a synthetic voice."
    };
    crate::db::with_transaction(conn, || {
        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO courses (id,title,description,author_address,tags,skill_ids,thumbnail_svg,kind,status,provenance,author_name,author_username) VALUES (?1,?2,?3,?4,?5,?6,?7,'tutorial','draft','ai_generated',?8,?9)",
                params![
                    course_id,
                    source["title"].as_str(),
                    format!(
                        "AI-generated example for review. {format} {}",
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
        if let Some(notes) = &notes {
            conn.execute(
                "INSERT INTO course_elements (id,chapter_id,title,element_type,content_inline,position) VALUES (?1,?2,'Notes and credit','text',?3,1)",
                params![entity_id(&[&chapter_id, tutorial.media_id, "notes"]), chapter_id, notes],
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
    title: &'static str,
    pub(super) body: &'static str,
    link: Option<&'static str>,
    hours_ago: i64,
    /// Net votes, including the local profile's own.
    score: i64,
    my_vote: i64,
    comments: &'static [Comment],
    comment_votes: &'static [(usize, &'static DemoPerson, i64)],
}

impl Thread {
    pub(super) fn example_title(&self) -> String {
        format!("{} (Example)", self.title)
    }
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
        comment_votes: &[],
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
        comment_votes: &[],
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
        comment_votes: &[],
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
        comment_votes: &[],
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
        comment_votes: &[],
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
        comment_votes: &[],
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
        comment_votes: &[],
    },
    Thread {
        key: "feedback-with-a-retry",
        field: "sf_leadership",
        by: Who::Cast(&PRIYA),
        title: "What makes feedback worth acting on before the next shift?",
        body: "Our library volunteers get one observation after each desk shift. Last week I wrote 'be more welcoming' and realised I had given Noor nothing she could try. This week I asked her to greet the next person before turning back to the returns cart. What would you write instead?",
        link: None,
        hours_ago: 40,
        score: 8,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Cast(&AMARA), body: "I would describe the effect first: two visitors waited by the cart because they couldn't tell the desk was open.", hours_ago: 38, reply_to: None },
            Comment { by: Who::Cast(&PRIYA), body: "That helps. The feedback is about what visitors could see, which Noor can check herself.", hours_ago: 36, reply_to: Some(0) },
            Comment { by: Who::Cast(&MEI), body: "Could the desk have an OPEN sign too? We might be asking Noor to compensate for the room layout.", hours_ago: 34, reply_to: Some(1) },
            Comment { by: Who::Cast(&MATEO), body: "We use a five-minute replay with a second volunteer. The first person gets to try their own wording before I offer mine.", hours_ago: 30, reply_to: None },
            Comment { by: Who::Cast(&RAVI), body: "I'd schedule the replay before the lunch rush. Our volunteers started skipping it when it was tacked onto closing.", hours_ago: 27, reply_to: Some(3) },
            Comment { by: Who::Cast(&PRIYA), body: "Friday update: the sign helped. Noor also moved the cart so she could see both the entrance and the returns shelf.", hours_ago: 4, reply_to: None },
        ],
        comment_votes: &[(0, &MEI, 1), (0, &MATEO, 1), (2, &AMARA, 1), (3, &PRIYA, 1)],
    },
    Thread {
        key: "language-listening-pass",
        field: "sf_languages",
        by: Who::Cast(&MEI),
        title: "Which words do you hand out before a listening exercise?",
        body: "My beginner group is listening to a short café order. Two learners stopped writing when they heard a word they didn't know, even though they had already heard the drink and the size. I'm trying to help them keep listening. How much vocabulary would you give them up front?",
        link: None,
        hours_ago: 94,
        score: 6,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Cast(&MATEO), body: "First pass: just circle the drink on a picture menu. Second pass: add the size. Leave the unfamiliar word alone until they have an answer.", hours_ago: 92, reply_to: None },
            Comment { by: Who::Cast(&RAVI), body: "Do you show the pictures before playing it? I'd need a moment to work out which cup was which.", hours_ago: 89, reply_to: Some(0) },
            Comment { by: Who::Cast(&MATEO), body: "Yes. I give them a silent ten seconds with the menu before pressing play.", hours_ago: 88, reply_to: Some(1) },
            Comment { by: Who::Cast(&AMARA), body: "I would include one order that corrects itself: 'a large tea, actually make that small.' Ask which size the customer ends up with.", hours_ago: 69, reply_to: None },
            Comment { by: Who::Cast(&MEI), body: "Tried the two passes. Next time I'll put the correction in the second clip so it doesn't crowd the first exercise.", hours_ago: 12, reply_to: Some(3) },
        ],
        comment_votes: &[(0, &MEI, 1), (1, &AMARA, 1)],
    },
    Thread {
        key: "missing-bike-counts",
        field: "sf_data",
        by: Who::Cast(&RAVI),
        title: "A bike counter went quiet on the wettest day",
        body: "I'm making a fictional dataset for a chart workshop. One counter is blank for three hours during a storm, while the other shows four riders. Should beginners draw a gap first or try filling it in? I want them to notice what they're assuming.",
        link: None,
        hours_ago: 51,
        score: 5,
        my_vote: 0,
        comments: &[
            Comment { by: Who::Cast(&PRIYA), body: "Leave the gap in the first chart. Put a real zero elsewhere in the same series so learners can explain what makes the two different.", hours_ago: 49, reply_to: None },
            Comment { by: Who::Cast(&AMARA), body: "Would a note under the gap give the answer away? I'd have pairs sketch the gap and a zero before showing the maintenance log.", hours_ago: 47, reply_to: Some(0) },
            Comment { by: Who::Cast(&RAVI), body: "The log now says 'power lost' and gives the time it came back. That lets them mark when the counter was unavailable without inventing counts.", hours_ago: 45, reply_to: Some(1) },
            Comment { by: Who::Cast(&MEI), body: "Add a question about totals: which route can you report a full-day count for? The two charts can both look complete at a glance.", hours_ago: 16, reply_to: None },
        ],
        comment_votes: &[(0, &RAVI, 1), (1, &PRIYA, 1), (3, &MATEO, 1)],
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
        if conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM discussion_items WHERE id=?1 AND event_id != ?2)",
                params![id, event],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
        {
            return Err("A different discussion already uses this ID".into());
        }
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
            title: thread.example_title(),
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
        let inserted = conn.execute(
            "INSERT INTO discussion_items (id,thread_id,parent_id,subject_field_id,author_did,content_json,body,created_at,revision,event_id,credential_proof_ids,author_display_name,author_username) VALUES (?1,?1,NULL,?2,?3,?4,?5,?6,0,?7,'[]',?8,?9) ON CONFLICT(id) DO NOTHING",
            params![id, thread.field, did, serde_json::to_string(&content).map_err(|e| e.to_string())?, thread.body, now - thread.hours_ago * 3600, event, name.display_name, name.username],
        )
        .map_err(|e| e.to_string())?;
        if inserted == 0 {
            return Ok(());
        }
        let comment_ids: Vec<String> = (0..thread.comments.len())
            .map(|n| entity_id(&[&id, &n.to_string()]))
            .collect();
        for (n, comment) in thread.comments.iter().enumerate() {
            let parent = comment
                .reply_to
                .map_or(id.clone(), |index| comment_ids[index].clone());
            let (did, name) = author(comment.by);
            conn.execute(
                "INSERT INTO discussion_items (id,thread_id,parent_id,subject_field_id,author_did,body,created_at,revision,event_id,credential_proof_ids,author_display_name,author_username) VALUES (?1,?2,?3,?4,?5,?6,?7,0,?8,'[]',?9,?10)",
                params![comment_ids[n], id, parent, thread.field, did, comment.body, now - comment.hours_ago * 3600, format!("{LOCAL_EXAMPLE_EVENT_PREFIX}{}", comment_ids[n]), name.display_name, name.username],
            )
            .map_err(|e| e.to_string())?;
        }
        for &(index, voter, value) in thread.comment_votes {
            let comment_id = &comment_ids[index];
            conn.execute(
                "INSERT INTO discussion_votes (item_id,actor_did,value,revision,event_id) VALUES (?1,?2,?3,0,?4)",
                params![comment_id, voter.did(), value, format!("{LOCAL_EXAMPLE_EVENT_PREFIX}{comment_id}")],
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
                "INSERT INTO discussion_votes (item_id,actor_did,value,revision,event_id) VALUES (?1,?2,?3,0,?4)",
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
            "INSERT OR IGNORE INTO classroom_members (classroom_id,did,role,display_name,username) VALUES (?1,?2,?3,?4,?5)",
            params![classroom_id, person.did(), role, name.display_name, name.username],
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
    channels: &'static [ClassChannel],
}

struct ClassChannel {
    name: &'static str,
    announcement: bool,
    messages: &'static [ClassMessage],
}

struct ClassMessage {
    by: &'static DemoPerson,
    minutes_ago: i64,
    text: &'static str,
}

pub(super) const JOINED_CLASSROOMS: &[JoinedClassroom] = &[
    JoinedClassroom {
        key: "paper-circle",
        name: "Paper Reading Circle (Example)",
        description: "A fictional reading group compares learning research and plans a classroom trial.",
        owner: &MEI,
        moderators: &[&MATEO, &PRIYA],
        members: &[&AMARA, &RAVI],
        channels: &[
            ClassChannel {
                name: "general",
                announcement: false,
                messages: &[
                    ClassMessage { by: &MEI, minutes_ago: 4300, text: "For Thursday, read through the results table of the practice-quiz paper. Bring one claim you'd be comfortable putting on a staff-room noticeboard." },
                    ClassMessage { by: &AMARA, minutes_ago: 4240, text: "Is the appendix required? I'm covering the desk until six and can get through the main paper first." },
                    ClassMessage { by: &MATEO, minutes_ago: 4210, text: "Main paper is enough. I'll bring the one appendix chart that separates the Tuesday and Friday groups." },
                    ClassMessage { by: &RAVI, minutes_ago: 1150, text: "I can take notes on Thursday. I'll leave a column for questions we couldn't settle." },
                ],
            },
            ClassChannel {
                name: "papers",
                announcement: false,
                messages: &[
                    ClassMessage { by: &PRIYA, minutes_ago: 1420, text: "Table 2 surprised me. The groups looked alike right after class, then split on the quiz a week later. Did everyone read that as retention?" },
                    ClassMessage { by: &AMARA, minutes_ago: 1390, text: "Maybe. Four learners missed the second quiz in one group. I'd like to know how the authors treated those blanks." },
                    ClassMessage { by: &RAVI, minutes_ago: 1360, text: "Page 8 says they kept everyone in the first comparison and used only people who sat both quizzes in the second. Those are different denominators." },
                    ClassMessage { by: &MEI, minutes_ago: 1290, text: "Let's put the attendance counts beside both scores when we discuss it. Then we can decide what we'd measure in our own class." },
                    ClassMessage { by: &PRIYA, minutes_ago: 1100, text: "I'll draft a one-question follow-up for next week. You should be able to answer it on paper before the laptops come out." },
                ],
            },
        ],
    },
    JoinedClassroom {
        key: "field-notes",
        name: "Neighbourhood Field Notes (Example)",
        description: "A fictional data class turns imperfect observations into a chart the next class can audit.",
        owner: &PRIYA,
        moderators: &[&AMARA],
        members: &[&MEI, &RAVI],
        channels: &[
            ClassChannel {
                name: "announcements",
                announcement: true,
                messages: &[
                    ClassMessage { by: &PRIYA, minutes_ago: 2900, text: "Bring your tally sheet for the north gate to our next session. Mark the start and end of each observation window. We'll pair up to compare what we counted." },
                    ClassMessage { by: &AMARA, minutes_ago: 315, text: "Tomorrow we'll put the gate counts on the same chart. If your observation stopped early, leave a note on the sheet so the next person can see where." },
                ],
            },
            ClassChannel {
                name: "field-log",
                announcement: false,
                messages: &[
                    ClassMessage { by: &RAVI, minutes_ago: 460, text: "My 8:15–8:30 row is blank because I moved under the shelter. The 8:30–8:45 row is a real zero. How should I write that in the sheet?" },
                    ClassMessage { by: &MEI, minutes_ago: 430, text: "I'd write 'not observed' next to the blank and put 0 in the next row. I used 0 for the whole break last week and the chart made it look like nobody came through." },
                    ClassMessage { by: &AMARA, minutes_ago: 405, text: "Yes. Keep the observation window and use a separate status column. We'll have two blank windows to compare when we draw the chart." },
                    ClassMessage { by: &RAVI, minutes_ago: 382, text: "Done. I also found that I had written the gate name differently on two tabs. Both now say north gate." },
                    ClassMessage { by: &PRIYA, minutes_ago: 370, text: "Thanks for logging both changes. Can you bring the original sheet too? I'd like to show how we can trace a point all the way back to the tally." },
                ],
            },
        ],
    },
    JoinedClassroom {
        key: "interface-studio",
        name: "Interface Studio (Example)",
        description: "A fictional web class reviews a small project with keyboard-only testing and peer feedback.",
        owner: &MATEO,
        moderators: &[&MEI],
        members: &[&AMARA, &UNNAMED, &RAVI],
        channels: &[
            ClassChannel {
                name: "general",
                announcement: false,
                messages: &[
                    ClassMessage { by: &MATEO, minutes_ago: 1450, text: "Pick one screen for this week's review. Include the action you want a first-time visitor to finish and where you expect the keyboard focus to land." },
                    ClassMessage { by: &AMARA, minutes_ago: 1390, text: "I'll bring the volunteer sign-up form. The whole flow is three fields and a reminder checkbox." },
                    ClassMessage { by: &UNNAMED, minutes_ago: 1370, text: "I can review the form on a narrow screen before class. Can you send the text for the error state too?" },
                ],
            },
            ClassChannel {
                name: "peer-review",
                announcement: false,
                messages: &[
                    ClassMessage { by: &AMARA, minutes_ago: 298, text: "Sign-up review: leave the email blank and press Submit, then try to recover with only the keyboard. I'm watching for where focus goes." },
                    ClassMessage { by: &RAVI, minutes_ago: 275, text: "Focus stayed on Submit. At 200% zoom the error was above the part of the form I could see, so I tried pressing Submit again." },
                    ClassMessage { by: &MEI, minutes_ago: 248, text: "Try moving focus to the email field and linking its error message to it. Ravi, can you repeat the same steps after the change?" },
                    ClassMessage { by: &AMARA, minutes_ago: 205, text: "Updated. The error now says 'Enter an email so we can confirm your shift.' I kept the other values on the form." },
                    ClassMessage { by: &RAVI, minutes_ago: 186, text: "Retested at 200%. Focus moved to email, I heard the error, and my preferred shift was still selected. I could submit without going back." },
                ],
            },
        ],
    },
];

pub(super) fn joined_classroom_id(owner: &str, key: &str) -> String {
    entity_id(&["dev-seed-classroom-v1", owner, key])
}

fn joined_classroom(key: &str) -> Result<&'static JoinedClassroom, String> {
    JOINED_CLASSROOMS
        .iter()
        .find(|r| r.key == key)
        .ok_or_else(|| "Unknown classroom".into())
}

fn channel_id(classroom_id: &str, channel: &ClassChannel) -> String {
    entity_id(&[classroom_id, channel.name])
}

fn message_id(channel_id: &str, index: usize) -> String {
    entity_id(&[
        "dev-seed-classroom-message-v1",
        channel_id,
        &index.to_string(),
    ])
}

/// What this profile holds of an example class it joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum JoinedClassroomState {
    Absent,
    /// Installed before classes carried channel history.
    MissingHistory,
    Complete,
}

pub(super) fn joined_classroom_state(
    conn: &Connection,
    owner: &str,
    key: &str,
) -> Result<JoinedClassroomState, String> {
    let room = joined_classroom(key)?;
    let id = joined_classroom_id(owner, key);
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM classrooms WHERE id=?1)",
            [&id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !exists {
        return Ok(JoinedClassroomState::Absent);
    }
    // Messages the person deleted stay as tombstones, so any seeded row,
    // deleted or not, means the history was installed.
    for channel in room.channels {
        let channel_id = channel_id(&id, channel);
        for index in 0..channel.messages.len() {
            let seeded: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM classroom_messages WHERE id=?1)",
                    [message_id(&channel_id, index)],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if seeded {
                return Ok(JoinedClassroomState::Complete);
            }
        }
    }
    Ok(if room.channels.iter().all(|c| c.messages.is_empty()) {
        JoinedClassroomState::Complete
    } else {
        JoinedClassroomState::MissingHistory
    })
}

pub(super) fn install_joined_classroom(conn: &Connection, key: &str) -> Result<(), String> {
    let room = joined_classroom(key)?;
    let me = local(conn)?;
    let id = joined_classroom_id(&me.stake_address, key);
    let now = chrono::Utc::now();
    let created_at = (now - chrono::Duration::weeks(1)).to_rfc3339();
    crate::db::with_transaction(conn, || {
        match joined_classroom_state(conn, &me.stake_address, key)? {
            JoinedClassroomState::Complete => return Ok(()),
            // Add the history beside what the earlier install left; its
            // memberships, channels and any messages stay as they are.
            JoinedClassroomState::MissingHistory => {}
            JoinedClassroomState::Absent => {
                conn.execute(
                    "INSERT INTO classrooms (id,name,description,owner_did,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5)",
                    params![id, room.name, room.description, room.owner.did(), created_at],
                )
                .map_err(|e| e.to_string())?;
                add_members(conn, &id, "owner", &[room.owner])?;
                add_members(conn, &id, "moderator", room.moderators)?;
                add_members(conn, &id, "member", room.members)?;
                conn.execute(
                    "INSERT INTO classroom_members (classroom_id,did,role,display_name,username) VALUES (?1,?2,'member',?3,?4)",
                    params![id, me.did, me.name.display_name, me.name.username],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        for (position, channel) in room.channels.iter().enumerate() {
            let channel_id = channel_id(&id, channel);
            let channel_type = if channel.announcement {
                "announcement"
            } else {
                "text"
            };
            conn.execute(
                "INSERT INTO classroom_channels (id,classroom_id,name,channel_type,position,created_at) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO NOTHING",
                params![channel_id, id, channel.name, channel_type, position as i64, created_at],
            )
            .map_err(|e| e.to_string())?;
            for (index, message) in channel.messages.iter().enumerate() {
                let sent_at = (now - chrono::Duration::minutes(message.minutes_ago)).to_rfc3339();
                conn.execute(
                    "INSERT INTO classroom_messages (id,channel_id,classroom_id,sender_did,sender_name,content,sent_at,received_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7) ON CONFLICT(id) DO NOTHING",
                    params![message_id(&channel_id, index), channel_id, id, message.by.did(), message.by.snapshot().display_name, message.text, sent_at],
                )
                .map_err(|e| e.to_string())?;
            }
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
                assert_eq!(
                    is_cast_username(username),
                    super::super::dev_seeds::development_build()
                );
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
