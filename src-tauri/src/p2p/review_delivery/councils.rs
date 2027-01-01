//! Swapping test-council records with connected devices. They are public and
//! signed, so either side may pass on records it did not write.
use super::*;
use crate::council;
use std::collections::{BTreeSet, HashMap};
use tokio::time::Instant;

pub(super) type Turns = Arc<tokio::sync::Mutex<HashMap<PeerId, Turn>>>;

pub(super) struct Turn {
    due: Instant,
    /// How far a swap that ran out of time got. The next one goes on there.
    after: String,
}

const EVERY: Duration = Duration::from_secs(15);
/// A peer that does not answer, such as an older app, is asked less often.
const AFTER_FAILURE: Duration = Duration::from_secs(300);
/// Records per message. Each is a few kilobytes; charters are larger.
const BATCH: usize = 64;
/// Ids per message.
const PAGE: usize = 2_000;
/// One swap's time, so a slow peer cannot keep the others waiting. A large
/// swap continues on the next turn.
const SWAP_TIME: Duration = Duration::from_secs(20);

/// The ids held after `after`, up to and including `upto` (to the end when
/// `None`), in order. Ranges always move forward, so a record one side
/// refuses can never hold up the ones behind it.
#[derive(Debug, Clone, Serialize, Deserialize)]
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

    fn covers(&self, id: &String) -> bool {
        *id > self.after && self.upto.as_ref().is_none_or(|end| id <= end)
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
    let theirs: BTreeSet<_> = page
        .held
        .iter()
        .filter(|id| page.covers(id))
        .cloned()
        .collect();
    let held = council::record_ids(db.conn(), &[])?;
    let offered: Vec<_> = council::record_ids(db.conn(), &page.skip)?
        .into_iter()
        .filter(|id| page.covers(id) && !theirs.contains(id))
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

/// A peer's answer to one page.
struct Answer {
    records: Vec<CouncilRecord>,
    wanted: Vec<String>,
    upto: Option<String>,
    skip: Vec<String>,
}

impl Answer {
    /// The answer must stay inside the page asked for and stop short only
    /// where a full message ends. Otherwise a peer could keep a swap going
    /// with tiny steps.
    fn check(&self, asked: &Page) -> Result<()> {
        let sent = self
            .records
            .iter()
            .map(CouncilRecord::id)
            .collect::<Result<Vec<_>, _>>()?;
        let ascending = |ids: &[String]| ids.windows(2).all(|pair| pair[0] < pair[1]);
        let ends_message = |ids: &[String]| ids.len() == BATCH && ids.last() == self.upto.as_ref();
        ensure!(
            sent.len() <= BATCH
                && self.wanted.len() <= BATCH
                && self.skip.len() <= PAGE
                && ascending(&sent)
                && ascending(&self.wanted)
                && sent.iter().all(|id| asked.covers(id))
                && self.wanted.iter().all(|id| asked.held.contains(id))
                && (self.upto == asked.upto || ends_message(&sent) || ends_message(&self.wanted)),
            "unexpected council answer"
        );
        Ok(())
    }
}

struct Step {
    stored: usize,
    sending: Vec<CouncilRecord>,
    next: Option<Page>,
}

/// Store what a peer answered; work out what it wants and what to ask next.
fn take(db: &Database, answer: Answer) -> Result<Step> {
    let stored = receive(db, &answer.records)?;
    let mut held = council::record_ids(db.conn(), &answer.skip)?;
    held.retain(|id| answer.wanted.contains(id));
    Ok(Step {
        stored,
        sending: council::records_by_id(db.conn(), &held)?,
        next: answer.upto.map(|end| Page::of(db, end)).transpose()?,
    })
}

impl Client {
    /// Sign and open what this device owes its councils, even while Community
    /// is shut: results, reviews that open together, reports to answer.
    pub(super) async fn settle_councils(&self) {
        let (key, open) = (self.key.clone(), self.open.clone());
        let settled = self
            .run(move |db, _| {
                if !takes_part(db)? {
                    return Ok(());
                }
                let conn = db.conn();
                Ok(crate::db::with_typed_transaction(conn, || {
                    council::settle(conn, &key, open.as_ref(), chrono::Utc::now().timestamp())
                })?)
            })
            .await;
        if let Err(e) = settled {
            log::debug!("councils: {e}");
        }
    }

    pub(super) async fn sync_councils(&self, peer: PeerId, did: &str) {
        let now = Instant::now();
        let from = {
            let mut turns = self.council_turns.lock().await;
            turns.retain(|p, turn| *p == peer || turn.due + AFTER_FAILURE > now);
            let turn = turns.entry(peer).or_insert_with(|| Turn {
                due: now,
                after: String::new(),
            });
            if turn.due > now {
                return;
            }
            turn.due = now + SWAP_TIME + EVERY;
            turn.after.clone()
        };
        let swap = self.swap_councils(peer, did, from.clone());
        let swap = tokio::time::timeout(SWAP_TIME, swap).await;
        let mut turns = self.council_turns.lock().await;
        let Some(turn) = turns.get_mut(&peer) else {
            return;
        };
        // Nothing gained from what a peer sent, or no answer in time, means
        // asking again soon would only repeat it.
        let wait = match &swap {
            Ok(Ok(Swapped { received, stored })) => *received > 0 && *stored == 0,
            Ok(Err(e)) => {
                log::debug!("councils: swap with {peer} failed: {e}");
                true
            }
            Err(_) => turn.after == from,
        };
        // Only a swap that ran out of time goes on from where it stopped.
        if swap.is_ok() {
            turn.after.clear();
        }
        turn.due = Instant::now() + if wait { AFTER_FAILURE } else { EVERY };
    }

    async fn swap_councils(&self, peer: PeerId, did: &str, from: String) -> Result<Swapped> {
        let mut swapped = Swapped::default();
        let mut page = self
            .run(move |db, _| {
                if !takes_part(db)? {
                    return Ok(None);
                }
                Page::of(db, from).map(Some)
            })
            .await?;
        while let Some(asked) = page.take() {
            let Reply::Councils {
                records,
                wanted,
                upto,
                skip,
            } = self
                .exchange(peer, Some(did), Request::CouncilSync(asked.clone()))
                .await?
                .1
            else {
                return Err(anyhow!("council records refused"));
            };
            let answer = Answer {
                records,
                wanted,
                upto,
                skip,
            };
            answer.check(&asked)?;
            swapped.received += answer.records.len();
            let step = self.run(move |db, _| take(db, answer)).await?;
            swapped.stored += step.stored;
            if !step.sending.is_empty() {
                self.exchange(peer, Some(did), Request::CouncilRecords(step.sending))
                    .await?;
            }
            page = step.next;
            if let (Some(next), Some(turn)) =
                (&page, self.council_turns.lock().await.get_mut(&peer))
            {
                turn.after.clone_from(&next.after);
            }
        }
        Ok(swapped)
    }
}

#[derive(Default)]
struct Swapped {
    received: usize,
    stored: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        council::{Body, Change},
        people::NameSnapshot,
    };

    const AT: i64 = 1_790_000_000;

    fn keys() -> Vec<HybridSigningKey> {
        (1..=7)
            .map(|n| {
                crate::crypto::did::test_hybrid(&ed25519_dalek::SigningKey::from_bytes(&[n; 32]))
            })
            .collect()
    }

    fn profile(records: &[CouncilRecord]) -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, activation_state)
                 VALUES (1, 'stake', 'addr', 'active')",
                [],
            )
            .unwrap();
        council::ingest_all(db.conn(), records, AT).unwrap();
        db
    }

    fn charter(keys: &[HybridSigningKey]) -> CouncilRecord {
        council::setup::test_councils(keys, true, AT).remove(0)
    }

    fn proposals(
        charter: &CouncilRecord,
        key: &HybridSigningKey,
        count: usize,
    ) -> Vec<CouncilRecord> {
        (0..count)
            .map(|n| {
                let body = Body::Proposal {
                    nonce: n.to_string(),
                    change: Change::Subject {
                        name: format!("Subject {n}"),
                    },
                    summary: "It is missing.".into(),
                };
                let name = NameSnapshot::default();
                CouncilRecord::sign(key, &charter.council_id, name, AT, body).unwrap()
            })
            .collect()
    }

    /// One page between two profiles, as `swap_councils` does it.
    fn step(from: &Database, to: &Database, page: Page) -> Option<Page> {
        let asked = page.clone();
        let Reply::Councils {
            records,
            wanted,
            upto: end,
            skip,
        } = answer(to, page).unwrap()
        else {
            panic!("not an answer")
        };
        let answer = Answer {
            records,
            wanted,
            upto: end,
            skip,
        };
        answer.check(&asked).unwrap();
        let step = take(from, answer).unwrap();
        receive(to, &step.sending).unwrap();
        step.next
    }

    fn ids(db: &Database) -> BTreeSet<String> {
        council::record_ids(db.conn(), &[]).unwrap()
    }

    #[test]
    fn two_devices_end_with_the_same_records_even_when_a_swap_is_cut_short() {
        let keys = keys();
        let charter = charter(&keys);
        let mut left = vec![charter.clone()];
        left.extend(proposals(&charter, &keys[1], 150));
        let mut right = vec![charter.clone()];
        right.extend(proposals(&charter, &keys[2], 90));
        let (left, right) = (profile(&left), profile(&right));

        let first = Page::of(&left, String::new()).unwrap();
        let cut_at = step(&left, &right, first).unwrap().after;
        // The next turn starts from the place the last one reached.
        let mut page = Some(Page::of(&left, cut_at).unwrap());
        let mut turns = 1;
        while let Some(asked) = page.take() {
            page = step(&left, &right, asked);
            turns += 1;
        }
        assert_eq!(ids(&left).len(), 241);
        assert_eq!(ids(&left), ids(&right));
        assert!(turns <= 6, "{turns} pages");
    }

    #[test]
    fn a_new_device_gets_the_council_and_everything_in_it() {
        let keys = keys();
        let charter = charter(&keys);
        let mut records = vec![charter.clone()];
        records.extend(proposals(&charter, &keys[1], 70));
        let (new, old) = (profile(&[]), profile(&records));
        let mut page = Some(Page::of(&new, String::new()).unwrap());
        while let Some(asked) = page.take() {
            page = step(&new, &old, asked);
        }
        assert_eq!(ids(&new), ids(&old));
    }

    #[test]
    fn an_answer_that_would_keep_a_swap_going_is_refused() {
        let id = |n: usize| format!("r{n:03}");
        let asked = |upto: Option<usize>| Page {
            after: id(0),
            upto: upto.map(id),
            held: (1..=100).map(id).collect(),
            skip: vec![],
        };
        let answer = |upto: Option<String>, wanted: Vec<String>| Answer {
            records: vec![],
            wanted,
            upto,
            skip: vec![],
        };
        let ids = |range: std::ops::RangeInclusive<usize>| range.map(id).collect::<Vec<_>>();
        let page = asked(Some(100));
        // The whole page, or a full message that ends inside it.
        assert!(answer(None, vec![]).check(&asked(None)).is_ok());
        assert!(answer(Some(id(100)), ids(3..=5)).check(&page).is_ok());
        assert!(answer(Some(id(64)), ids(1..=64)).check(&page).is_ok());
        assert!(answer(Some(id(64)), ids(1..=64))
            .check(&asked(None))
            .is_ok());
        for (upto, wanted) in [
            // A small step, a step back, no end, or too much at once.
            (Some(id(2)), ids(1..=2)),
            (Some(id(0)), ids(1..=64)),
            (None, ids(1..=64)),
            (Some(id(65)), ids(1..=65)),
            // A full message that is one id repeated, or ends elsewhere.
            (Some(id(1)), vec![id(1); BATCH]),
            (Some(id(2)), ids(1..=64)),
            // Ids that were never offered.
            (Some(id(164)), ids(101..=164)),
        ] {
            assert!(answer(upto, wanted).check(&page).is_err());
        }
    }
}
