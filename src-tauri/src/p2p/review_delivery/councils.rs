//! Swapping test-council records with connected devices. They are public and
//! signed, so either side may pass on records it did not write.
use super::*;
use crate::council;
use std::collections::{BTreeSet, HashMap};
use tokio::time::Instant;

pub(super) type Turns = Arc<tokio::sync::Mutex<HashMap<PeerId, Instant>>>;

const EVERY: Duration = Duration::from_secs(15);
/// A peer that does not answer, such as an older app, is asked less often.
const AFTER_FAILURE: Duration = Duration::from_secs(300);
/// Records per message. Each is a few kilobytes; charters are larger.
const BATCH: usize = 64;
const MAX_IDS: usize = 20_000;

/// Whether this profile takes part. A learner who still needs a guardian's
/// approval does not, and neither does a build where councils do not exist.
fn takes_part(db: &Database) -> Result<bool> {
    let active: bool = db.conn().query_row(
        "SELECT EXISTS(SELECT 1 FROM local_identity WHERE id=1 AND activation_state='active')",
        [],
        |r| r.get(0),
    )?;
    Ok(active && council::network().is_ok())
}

/// The ids worth sending this device: charters first, then everything else.
fn next(db: &Database, ids: &BTreeSet<String>) -> Result<Vec<String>> {
    let mut stmt = db.conn().prepare(
        "SELECT id FROM council_records WHERE id IN (SELECT value FROM json_each(?1))
          ORDER BY json_extract(record_json,'$.body.type')='charter' DESC, at, id LIMIT ?2",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![serde_json::to_string(ids)?, BATCH as i64],
        |r| r.get(0),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn answer(db: &Database, theirs: Vec<String>) -> Result<Reply> {
    ensure!(takes_part(db)? && theirs.len() <= MAX_IDS, "unavailable");
    let theirs: BTreeSet<_> = theirs.into_iter().collect();
    let held = council::record_ids(db.conn())?;
    let send = next(db, &held.difference(&theirs).cloned().collect())?;
    Ok(Reply::Councils {
        records: council::records_by_id(db.conn(), &send)?,
        wanted: theirs.difference(&held).cloned().collect(),
    })
}

/// Store what a peer sent and apply it. Returns how many were new.
pub(super) fn receive(db: &Database, records: &[CouncilRecord]) -> Result<usize> {
    ensure!(
        takes_part(db)? && records.len() <= BATCH,
        "unexpected council records"
    );
    let conn = db.conn();
    Ok(crate::db::with_typed_transaction(conn, || {
        let added = council::ingest_all(conn, records, chrono::Utc::now().timestamp())?;
        if added > 0 {
            council::effects::rebuild(conn)?;
        }
        Ok::<_, council::CouncilError>(added)
    })?)
}

impl Client {
    pub(super) async fn sync_councils(&self, peer: PeerId, did: &str) {
        let now = Instant::now();
        {
            let mut turns = self.council_turns.lock().await;
            turns.retain(|p, due| *p == peer || *due + AFTER_FAILURE > now);
            if turns.get(&peer).is_some_and(|due| *due > now) {
                return;
            }
            turns.insert(peer, now + EVERY);
        }
        if let Err(e) = self.swap_councils(peer, did).await {
            log::debug!("councils: swap with {peer} failed: {e}");
            self.council_turns
                .lock()
                .await
                .insert(peer, now + AFTER_FAILURE);
        }
    }

    async fn swap_councils(&self, peer: PeerId, did: &str) -> Result<()> {
        let key = self.key.clone();
        let held = self
            .run(move |db, _| {
                if !takes_part(db)? {
                    return Ok(None);
                }
                // Seat 1's device signs results even while Community is shut.
                council::close_finished(db.conn(), &key, chrono::Utc::now().timestamp())?;
                Ok(Some(council::record_ids(db.conn())?))
            })
            .await?;
        let Some(mut held) = held else {
            return Ok(());
        };
        loop {
            let ids = held.iter().cloned().collect();
            let Reply::Councils { records, wanted } = self
                .exchange(peer, Some(did), Request::CouncilSync(ids))
                .await?
                .1
            else {
                return Err(anyhow!("council records refused"));
            };
            let full = records.len() == BATCH;
            let sending = self
                .run(move |db, _| {
                    receive(db, &records)?;
                    let wanted = wanted.into_iter().collect();
                    Ok(council::records_by_id(db.conn(), &next(db, &wanted)?)?)
                })
                .await?;
            let more = full || sending.len() == BATCH;
            if !sending.is_empty() {
                self.exchange(peer, Some(did), Request::CouncilRecords(sending))
                    .await?;
            }
            // Stop when nothing is left, or when a batch taught us nothing:
            // what it held was refused and would come again.
            let after = self
                .run(|db, _| Ok(council::record_ids(db.conn())?))
                .await?;
            if !more || after == held {
                return Ok(());
            }
            held = after;
        }
    }
}
