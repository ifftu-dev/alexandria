//! Creates the test people and their councils on this device: seven ordinary
//! profiles with their own keys, so one person can play every part.

use alexandria_verify::vc::sign::HybridSigningKey;

use rusqlite::{params, Connection};

use super::{effects, ingest, mailbox, network, record, CouncilError, Result, SEATS};
use crate::crypto::{hash::entity_id, keystore::Keystore, wallet};
use crate::db::Database;
use crate::domain::council::*;
use crate::domain::people::NameSnapshot;
use crate::profile::{ProfileManager, ProfilePaths};

const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;

struct Person {
    name: &'static str,
    username: &'static str,
    birthdate: &'static str,
    roles: &'static str,
}

const LEARNER: &str = r#"["learner"]"#;
const AUTHOR: &str = r#"["learner","instructor"]"#;

const fn person(
    name: &'static str,
    username: &'static str,
    birthdate: &'static str,
    roles: &'static str,
) -> Person {
    Person {
        name,
        username,
        birthdate,
        roles,
    }
}

/// The five members in seat order, then two course authors off the council.
const PEOPLE: [Person; 7] = [
    person("Amara Okafor", "amara", "1984-03-14", LEARNER),
    person("Mateo Álvarez", "mateo", "1990-07-02", LEARNER),
    person("Mei Lin", "meilin", "1987-11-23", LEARNER),
    person("Priya Raghavan", "priya", "1992-01-30", LEARNER),
    person("Ravi Kumar", "ravi_k", "1981-09-09", LEARNER),
    person("Leo Fischer", "leo", "1994-05-18", AUTHOR),
    person("Sana Malik", "sana", "1989-12-05", AUTHOR),
];

/// A course an author has written but not published.
struct Draft {
    author: &'static str,
    title: &'static str,
    description: &'static str,
    chapter: &'static str,
    lessons: [(&'static str, &'static [&'static str]); 2],
}

/// Two drafts that share some sentences, so publishing both leaves a copying
/// report to try.
const DRAFTS: [Draft; 2] = [
    Draft {
        author: "sana",
        title: "Algorithms, Step by Step",
        description: "Sorting methods you can act out by hand, one step at a time.",
        chapter: "Sorting by hand",
        lessons: [
            (
                "Insertion sort",
                &[
                    "Most of us already know a sorting method: the one we use on a hand of cards.",
                    "Insertion sort works the way most people sort a hand of cards: take one, and slide it left until it fits.",
                    "It is quick for short lists, and for lists that are almost in order already.",
                ],
            ),
            (
                "Merge sort",
                &[
                    "Merge sort splits the list in half, sorts each half, and zips the two back together.",
                    "Splitting is free. The zip does all the work.",
                ],
            ),
        ],
    },
    Draft {
        author: "leo",
        title: "Sorting for Beginners",
        description: "Two ways to sort a list, tried first with playing cards.",
        chapter: "Sorting with cards",
        lessons: [
            (
                "Insertion sort",
                &[
                    "Insertion sort works the way most people sort a hand of cards: take one, and slide it left until it fits.",
                    "Try it now with five cards and count how many times you move one.",
                    "It is quick for short lists and for lists that are almost in order already.",
                ],
            ),
            (
                "Merge sort",
                &[
                    "Merge sort splits the list in half, sorts each half, and zips the two back together.",
                    "Splitting costs nothing. All the work happens in the zip.",
                ],
            ),
        ],
    },
];

const COUNCILS: [(&str, &str); 3] = [
    ("Computer Science", "sf_cs"),
    ("Mathematics", "sf_math"),
    ("Languages", "sf_languages"),
];

/// Discussion and voting time in seconds. Short councils are for one person
/// trying every part: voting still ends early once the result is certain.
const fn timing(short: bool) -> (i64, i64) {
    if short {
        (5 * MINUTE, DAY)
    } else {
        (2 * DAY, 3 * DAY)
    }
}

/// The signed charters of the three councils these five people form.
fn found(keys: &[HybridSigningKey], short: bool, now: i64) -> Result<Vec<CouncilRecord>> {
    let seats = keys.get(..SEATS).ok_or(CouncilError::Invalid)?;
    let (discussion_secs, voting_secs) = timing(short);
    COUNCILS
        .iter()
        .map(|(name, subject_field_id)| {
            let charter = Charter {
                network_id: network()?.to_owned(),
                name: (*name).to_owned(),
                subject_field_id: (*subject_field_id).to_owned(),
                members: seats
                    .iter()
                    .zip(&PEOPLE)
                    .map(|(key, person)| Member {
                        did: key.short_did().as_str().to_owned(),
                        name: person.name.to_owned(),
                    })
                    .collect(),
                discussion_secs,
                voting_secs,
                short,
                created_at: now,
            };
            let body = Body::Charter {
                signatures: seats
                    .iter()
                    .map(|key| record::sign_charter(&charter, key))
                    .collect::<Result<_>>()?,
                documents: seats
                    .iter()
                    .map(|key| key.long_did().as_str().to_owned())
                    .collect(),
                charter: charter.clone(),
            };
            let name = NameSnapshot::sanitized(Some(PEOPLE[0].name), Some(PEOPLE[0].username));
            CouncilRecord::sign(&seats[0], &record::council_id(&charter)?, name, now, body)
        })
        .collect()
}

/// Create the seven profiles and three councils. All of them or none.
pub fn create(manager: &ProfileManager, password: &str, short: bool, now: i64) -> Result<()> {
    let wallets = PEOPLE
        .iter()
        .map(|_| wallet::generate_wallet().map_err(|e| CouncilError::Storage(e.to_string())))
        .collect::<Result<Vec<_>>>()?;
    let keys: Vec<_> = wallets.iter().map(|w| w.hybrid_signing_key()).collect();
    let charters = found(&keys, short, now)?;
    let created = manager
        .create_prepared(&PEOPLE.map(|p| p.name), |i, paths| {
            prepare(paths, password, &PEOPLE[i], &wallets[i], &charters, now)
        })
        .map_err(|e| CouncilError::Storage(e.to_string()))?;
    let result = mailbox::leave(manager.app_data_dir(), &charters);
    if result.is_err() {
        for charter in &charters {
            if let Err(e) = mailbox::clear(manager.app_data_dir(), &charter.council_id) {
                log::error!("could not remove a half-made council: {e}");
            }
        }
        for id in created {
            if let Err(e) = manager.delete(&id) {
                log::error!("could not remove a half-made test profile: {e}");
            }
        }
    }
    result
}

/// What creating a profile by hand does, short of unlocking it.
fn prepare(
    paths: &ProfilePaths,
    password: &str,
    person: &Person,
    wallet: &wallet::Wallet,
    charters: &[CouncilRecord],
    now: i64,
) -> std::result::Result<(), String> {
    #[allow(unused_mut)]
    let mut vault = Keystore::create(&paths.vault_dir, password).map_err(|e| e.to_string())?;
    vault
        .store_mnemonic(&wallet.mnemonic)
        .map_err(|e| e.to_string())?;
    let db = Database::open_encrypted(&paths.db_path, &vault.derive_db_key())
        .map_err(|e| e.to_string())?;
    db.run_migrations().map_err(|e| e.to_string())?;
    let conn = db.conn();
    crate::db::with_transaction(conn, || {
        let network = crate::network_profile::embedded_preprod().map_err(|e| e.to_string())?;
        crate::db::governance_genesis::pin_default_genesis(conn, network)?;
        crate::profile::identity::store_identity(
            conn,
            wallet,
            person.username,
            person.name,
            person.roles,
            Some(person.birthdate),
            "active",
        )?;
        crate::db::bundled::install_bundled_data(conn)?;
        for charter in charters {
            ingest(conn, charter, now).map_err(|e| e.to_string())?;
        }
        for draft in DRAFTS.iter().filter(|d| d.author == person.username) {
            write_draft(conn, draft, person, wallet).map_err(|e| e.to_string())?;
        }
        effects::rebuild(conn).map_err(|e| e.to_string())
    })
}

/// Leave a course in its author's drafts, for them to publish.
fn write_draft(
    conn: &Connection,
    draft: &Draft,
    person: &Person,
    wallet: &wallet::Wallet,
) -> rusqlite::Result<()> {
    let id = entity_id(&[&wallet.stake_address, draft.title]);
    conn.execute(
        "INSERT INTO courses (id, title, description, author_address, author_name,
                              author_username, tags, skill_ids, kind, licence)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'course', 'cc-by')",
        params![
            id,
            draft.title,
            draft.description,
            wallet.stake_address,
            person.name,
            person.username,
            r#"["algorithms"]"#,
            r#"["skill_sorting"]"#
        ],
    )?;
    let chapter = entity_id(&[&id, draft.chapter]);
    conn.execute(
        "INSERT INTO course_chapters (id, course_id, title, position) VALUES (?1, ?2, ?3, 0)",
        params![chapter, id, draft.chapter],
    )?;
    for ((title, paragraphs), position) in draft.lessons.iter().zip(0..) {
        let text: String = paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect();
        conn.execute(
            "INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position)
             VALUES (?1, ?2, ?3, 'text', ?4, ?5)",
            params![entity_id(&[&chapter, title]), chapter, title, text, position],
        )?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_councils(
    keys: &[HybridSigningKey],
    short: bool,
    now: i64,
) -> Vec<CouncilRecord> {
    found(keys, short, now).unwrap()
}
