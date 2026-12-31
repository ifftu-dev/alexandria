//! The folder this device's profiles use to pass council records to each
//! other, since only one of them is unlocked at a time.
//!
//! It holds signed public records and nothing else. Anything that can write
//! to the app's folder can write here, so records are checked on the way in
//! exactly as if they came from the network.

use std::collections::BTreeSet;
use std::fs::FileType;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{network, record::MAX_RECORD_BYTES, records_by_id, CouncilError, Result};
use crate::domain::council::CouncilRecord;

/// Records held in memory at a time while leaving them.
const BATCH: usize = 64;

/// A record's id and its council's. The id comes first, so a sorted set puts
/// charters before what belongs to them.
type Name = (String, String);

fn folder(app_data_dir: &Path) -> Result<PathBuf> {
    Ok(app_data_dir.join("council-mailbox").join(network()?))
}

fn path(folder: &Path, (id, council_id): &Name) -> PathBuf {
    folder.join(council_id).join(format!("{id}.json"))
}

/// Names of the entries of one kind. Links are neither files nor folders, so
/// nothing outside the shared folder is read or removed.
fn names_in(folder: &Path, kind: fn(&FileType) -> bool) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| kind(&t)))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect())
}

/// What is in the folder, without the councils this profile removed.
fn files(folder: &Path, forgotten: &[String]) -> Result<BTreeSet<Name>> {
    let mut found = BTreeSet::new();
    for council in names_in(folder, FileType::is_dir)? {
        if forgotten.contains(&council) {
            continue;
        }
        // One council's unreadable folder must not hold up the others.
        let files = names_in(&folder.join(&council), FileType::is_file).unwrap_or_else(|e| {
            log::warn!("council folder skipped: {e}");
            Vec::new()
        });
        for file in files {
            if let Some(id) = file.strip_suffix(".json") {
                found.insert((id.to_owned(), council.clone()));
            }
        }
    }
    Ok(found)
}

fn held(conn: &Connection) -> Result<BTreeSet<Name>> {
    let mut stmt = conn.prepare("SELECT id, council_id FROM council_records")?;
    let names = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// Bring in records other profiles left, and leave the ones only this profile
/// has. Returns how many were new here.
pub fn exchange(conn: &Connection, app_data_dir: &Path, now: i64) -> Result<usize> {
    let folder = folder(app_data_dir)?;
    let mut files = files(&folder, &super::forgotten(conn)?)?;
    let held = held(conn)?;
    let unread: Vec<_> = files.difference(&held).cloned().collect();
    let mut added = 0;
    for name in unread {
        let path = path(&folder, &name);
        let result = match read(&path, &name) {
            Some(record) => super::ingest(conn, &record, now),
            None => Err(CouncilError::BadRecord),
        };
        match result {
            Ok(new) => added += usize::from(new),
            // Not the signed record its name says. Out of the way, so a
            // profile that holds the real one leaves it again.
            Err(CouncilError::BadRecord) => {
                files.remove(&name);
                let _ = std::fs::remove_file(path);
            }
            Err(CouncilError::Storage(e)) => return Err(CouncilError::Storage(e)),
            Err(e) => log::debug!("council record skipped: {e}"),
        }
    }
    let missing: Vec<_> = held.difference(&files).map(|(id, _)| id).collect();
    for batch in missing.chunks(BATCH) {
        write(&folder, &records_by_id(conn, batch.iter().copied())?)?;
    }
    Ok(added)
}

/// The record a file is named after, if that is what it holds.
fn read(path: &Path, (id, council_id): &Name) -> Option<CouncilRecord> {
    let size = std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())?
        .len();
    if size > 2 * MAX_RECORD_BYTES as u64 {
        return None;
    }
    let record: CouncilRecord = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let named = record.council_id == *council_id && record.id().is_ok_and(|real| real == *id);
    named.then_some(record)
}

/// Leave records for the other profiles. Each file appears whole or not at
/// all, so a profile never reads half a record.
pub fn leave(app_data_dir: &Path, records: &[CouncilRecord]) -> Result<()> {
    write(&folder(app_data_dir)?, records)
}

fn write(folder: &Path, records: &[CouncilRecord]) -> Result<()> {
    for record in records {
        let name = (record.id()?, record.council_id.clone());
        let path = path(folder, &name);
        std::fs::create_dir_all(folder.join(&record.council_id))?;
        let partial = path.with_extension(format!("{}.partial", uuid::Uuid::new_v4()));
        std::fs::write(&partial, serde_json::to_vec(record)?)?;
        // Something that is not a file has the name. The rest still go out.
        if let Err(e) = std::fs::rename(&partial, &path) {
            log::warn!("council record not passed on: {e}");
            let _ = std::fs::remove_file(partial);
        }
    }
    Ok(())
}

/// Remove one council's records, so a new profile does not find them.
pub fn clear(app_data_dir: &Path, council_id: &str) -> Result<()> {
    match std::fs::remove_dir_all(folder(app_data_dir)?.join(council_id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
