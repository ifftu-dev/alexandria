//! Creates the test people and their councils on this device: seven ordinary
//! profiles with their own keys, so one person can play every part.

use alexandria_verify::vc::sign::HybridSigningKey;

use super::{effects, ingest, mailbox, network, record, CouncilError, Result, SEATS};
use crate::crypto::{keystore::Keystore, wallet};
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
    let mut created = Vec::new();
    let result = PEOPLE
        .iter()
        .zip(&wallets)
        .try_for_each(|(person, wallet)| {
            let paths = manager
                .create_prepared(person.name, |paths| {
                    prepare(paths, password, person, wallet, &charters, now)
                })
                .map_err(|e| CouncilError::Storage(e.to_string()))?;
            created.push(paths.id);
            Ok(())
        })
        .and_then(|()| mailbox::leave(manager.app_data_dir(), &charters));
    if result.is_err() {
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
        effects::rebuild(conn).map_err(|e| e.to_string())
    })
}

#[cfg(test)]
pub(super) fn test_councils(
    keys: &[HybridSigningKey],
    short: bool,
    now: i64,
) -> Vec<CouncilRecord> {
    found(keys, short, now).unwrap()
}
