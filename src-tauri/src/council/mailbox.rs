//! The folder this device's profiles use to pass council records to each
//! other, since only one of them is unlocked at a time.
//!
//! It holds signed public records and nothing else. Anything that can write
//! to the app's folder can write here, so records are checked on the way in
//! exactly as if they came from the network.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{network, record::MAX_RECORD_BYTES, record_ids, records_by_id, Result};
use crate::domain::council::CouncilRecord;

/// More files than honest use can produce. Past this, new ones are ignored.
const MAX_FILES: usize = 50_000;
/// New records read in one go. The next exchange continues.
const MAX_NEW: usize = 5_000;
/// Records held in memory at a time.
const BATCH: usize = 64;

fn folder(app_data_dir: &Path) -> Result<PathBuf> {
    Ok(app_data_dir.join("council-mailbox").join(network()?))
}

/// Records by id, which puts charters first.
fn files(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e.into()),
    };
    Ok(entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let id = path
                .file_name()?
                .to_str()?
                .strip_suffix(".json")?
                .to_owned();
            Some((id, path))
        })
        .take(MAX_FILES)
        .collect())
}

/// Bring in records other profiles left, and leave the ones only this profile
/// has. Returns how many were new here.
pub fn exchange(conn: &Connection, app_data_dir: &Path, now: i64) -> Result<usize> {
    let folder = folder(app_data_dir)?;
    let mut files = files(&folder)?;
    let held = record_ids(conn, &[])?;
    let unread: Vec<_> = files
        .keys()
        .filter(|id| !held.contains(*id))
        .take(MAX_NEW)
        .cloned()
        .collect();
    let mut added = 0;
    for batch in unread.chunks(BATCH) {
        let mut records = Vec::with_capacity(batch.len());
        for id in batch {
            match read(&files[id]).filter(|record| record.id().is_ok_and(|real| real == *id)) {
                Some(record) => records.push(record),
                // Not the record its name says. Out of the way, so a profile
                // that holds the real one leaves it again.
                None => {
                    if let Some(path) = files.remove(id) {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
        added += super::ingest_all(conn, &records, now)?;
    }
    let missing: Vec<_> = held.iter().filter(|id| !files.contains_key(*id)).collect();
    write(&folder, &records_by_id(conn, missing)?)?;
    Ok(added)
}

fn read(path: &Path) -> Option<CouncilRecord> {
    let size = std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())?
        .len();
    if size > 2 * MAX_RECORD_BYTES as u64 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Leave records for the other profiles. Each file appears whole or not at
/// all, so a profile never reads half a record.
pub fn leave(app_data_dir: &Path, records: &[CouncilRecord]) -> Result<()> {
    write(&folder(app_data_dir)?, records)
}

fn write(folder: &Path, records: &[CouncilRecord]) -> Result<()> {
    if records.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    for record in records {
        let id = record.id()?;
        let partial = folder.join(format!("{id}.{}.partial", uuid::Uuid::new_v4()));
        std::fs::write(&partial, serde_json::to_vec(record)?)?;
        std::fs::rename(&partial, folder.join(format!("{id}.json")))?;
    }
    Ok(())
}

/// Remove one council's records, so a new profile does not find them.
pub fn clear(app_data_dir: &Path, council_id: &str) -> Result<()> {
    for path in files(&folder(app_data_dir)?)?.into_values() {
        if read(&path).is_some_and(|record| record.council_id == council_id) {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}
