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
/// Ids per message.
const PAGE: usize = 2_000;
/// One swap's time. A large first swap continues on the next turn.
const SWAP_TIME: Duration = Duration::from_secs(60);

/// The ids held after `after`, up to and including `upto` (to the end when
/// `None`), in order. Ranges always move forward, so a record one side
/// refuses can never hold up the ones behind it.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Page {
    after: String,
    upto: Option<String>,
    held: Vec<String>,
    /// Councils the sender removed and wants no records of.
    skip: Vec<String>,
}

impl Page {
    fn of(db: &Database, after: String) -> Result<Self> {
        let mut held: Vec<_> = council::record_ids(db.conn(), &[])?
            .split_off(&format!("{after}\0"))
            .into_iter()
            .take(PAGE + 1)
            .collect();
        let more = held.len() > PAGE;
        held.truncate(PAGE);
        Ok(Self {
            upto: held.last().filter(|_| more).cloned(),
            after,
            held,
            skip: council::forgotten(db.conn())?,
        })
    }
}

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

pub(super) fn answer(db: &Database, page: Page) -> Result<Reply> {
    ensure!(
        takes_part(db)? && page.held.len() <= PAGE && page.skip.len() <= PAGE,
        "unavailable"
    );
    let in_range = |id: &String| *id > page.after && page.upto.as_ref().is_none_or(|end| id <= end);
    let theirs: BTreeSet<_> = page
        .held
        .iter()
        .filter(|id| in_range(id))
        .cloned()
        .collect();
    let held = council::record_ids(db.conn(), &[])?;
    let offered: Vec<_> = council::record_ids(db.conn(), &page.skip)?
        .into_iter()
        .filter(|id| in_range(id) && !theirs.contains(id))
        .collect();
    let missing: Vec<_> = theirs.difference(&held).cloned().collect();
    // Stop at whichever side fills its message first; the next page goes on
    // from there.
    let full = |ids: &[String]| ids.get(BATCH - 1).filter(|_| ids.len() > BATCH).cloned();
    let upto = [full(&offered), full(&missing), page.upto]
        .into_iter()
        .flatten()
        .min();
    let within = |id: &String| upto.as_ref().is_none_or(|end| id <= end);
    Ok(Reply::Councils {
        records: council::records_by_id(db.conn(), offered.iter().filter(|id| within(id)))?,
        wanted: missing.into_iter().filter(within).collect(),
        upto,
        skip: council::forgotten(db.conn())?,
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
        let swap = tokio::time::timeout(SWAP_TIME, self.swap_councils(peer, did));
        // Nothing gained from what a peer sent means asking again soon would
        // only fetch it again.
        let wait = match swap.await {
            Ok(Ok(Swapped { received, stored })) => received > 0 && stored == 0,
            Ok(Err(e)) => {
                log::debug!("councils: swap with {peer} failed: {e}");
                true
            }
            Err(_) => false,
        };
        if wait {
            self.council_turns
                .lock()
                .await
                .insert(peer, now + AFTER_FAILURE);
        }
    }

    async fn swap_councils(&self, peer: PeerId, did: &str) -> Result<Swapped> {
        let key = self.key.clone();
        let mut swapped = Swapped::default();
        let mut page = self
            .run(move |db, _| {
                if !takes_part(db)? {
                    return Ok(None);
                }
                // Seat 1's device signs results even while Community is shut.
                let conn = db.conn();
                crate::db::with_typed_transaction(conn, || {
                    council::close_finished(conn, &key, chrono::Utc::now().timestamp())
                })?;
                Page::of(db, String::new()).map(Some)
            })
            .await?;
        while let Some(asked) = page.take() {
            let after = asked.after.clone();
            let Reply::Councils {
                records,
                wanted,
                upto,
                skip,
            } = self
                .exchange(peer, Some(did), Request::CouncilSync(asked))
                .await?
                .1
            else {
                return Err(anyhow!("council records refused"));
            };
            ensure!(
                wanted.len() <= BATCH && upto.as_ref().is_none_or(|end| *end > after),
                "unexpected council answer"
            );
            swapped.received += records.len();
            let (stored, sending, next) = self
                .run(move |db, _| {
                    let stored = receive(db, &records)?;
                    let mut held = council::record_ids(db.conn(), &skip)?;
                    held.retain(|id| wanted.contains(id));
                    let sending = council::records_by_id(db.conn(), &held)?;
                    let next = upto.map(|end| Page::of(db, end)).transpose()?;
                    Ok((stored, sending, next))
                })
                .await?;
            swapped.stored += stored;
            if !sending.is_empty() {
                self.exchange(peer, Some(did), Request::CouncilRecords(sending))
                    .await?;
            }
            page = next;
        }
        Ok(swapped)
    }
}

#[derive(Default)]
struct Swapped {
    received: usize,
    stored: usize,
}
