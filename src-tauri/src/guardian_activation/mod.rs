//! The guardian activation tracker: where each guardian link that is still
//! being made stands, on the learner's device and on the adult's.
//!
//! [`list`] reads the link and invite rows and says, for each, whose turn it
//! is ([`Step`]), when the other device was last heard from, and the three
//! matching pictures both screens show. [`Pacer`] decides when the adult's
//! device sends its link request again (and when the learner's device tells
//! the adult's it is open): every few seconds while the tracker is on screen,
//! at once on a learner's yes or a "Try now", and otherwise not at all, which
//! leaves the app's minute-long background round. [`driver`] runs both.
//!
//! Presence is between the two linking devices only. Each records when it last
//! exchanged anything with the other on that link; nothing about it is
//! announced to anyone else or leaves either device.

pub mod driver;
pub mod link;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::p2p::guardian::parse_timestamp_utc;

/// The other device counts as open when heard from this recently.
pub const OPEN_WINDOW: chrono::Duration = chrono::Duration::seconds(15);
/// How often the adult's device tries again while the tracker is on screen.
pub const FAST_RETRY: chrono::Duration = chrono::Duration::seconds(5);
/// How long fast retries last before falling back to the background round.
pub const FAST_WINDOW: chrono::Duration = chrono::Duration::minutes(10);
/// A learner's yes moves the adult's device at most this often.
pub const NUDGE_GAP: chrono::Duration = chrono::Duration::seconds(3);
/// How long a link that just finished stays on the tracker as linked.
pub const LINKED_SHOWN: chrono::Duration = chrono::Duration::minutes(2);
/// How long one "tracker is on screen" report lasts.
pub const WATCH_TTL: chrono::Duration = chrono::Duration::seconds(20);
/// How long a learner's yes shows as finishing on the adult's device.
const ANSWER_SHOWN: chrono::Duration = chrono::Duration::seconds(30);

/// The pictures both screens show. Words are translated in the app; the key
/// is what both devices agree on.
pub const PICTURES: [&str; 32] = [
    "fox", "moon", "apple", "star", "fish", "tree", "boat", "kite", "bell", "leaf", "sun", "cake",
    "drum", "frog", "owl", "key", "shell", "rocket", "snail", "cloud", "house", "whale", "flower",
    "bee", "car", "hat", "book", "lion", "duck", "pear", "train", "ball",
];

/// Three distinct pictures for one link, from what both devices hold for it:
/// the invite code's hash and both DIDs. About 15 bits: enough to catch the
/// wrong adult on the other end, and nothing anyone could use as a secret.
pub fn match_pictures(code_hash: &str, guardian_did: &str, child_did: &str) -> Vec<&'static str> {
    let mut input = Vec::new();
    for part in [
        "alexandria-guardian-match/1",
        code_hash,
        guardian_did,
        child_did,
    ] {
        input.extend_from_slice(part.as_bytes());
        input.push(0);
    }
    let digest = crate::crypto::hash::blake2b_256(&input);
    let mut left: Vec<&'static str> = PICTURES.to_vec();
    digest[..3]
        .iter()
        .map(|byte| left.remove(usize::from(*byte) % left.len()))
        .collect()
}

/// Whose turn it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Learner: the code is made and waits for the adult.
    Code,
    /// The adult entered the code and the devices are reaching each other.
    Reaching,
    /// Both screens show the pictures; the learner says yes or no.
    Confirm,
    /// The learner said yes; the devices are finishing.
    Finishing,
    /// Done.
    Linked,
    /// The other device closed part-way; linking finishes once both are open.
    Away,
}

/// When the other device was last heard from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Open,
    Seen,
    Never,
}

/// One link being made, as the tracker shows it.
#[derive(Debug, Clone, Serialize)]
pub struct GuardianActivation {
    /// The link id on the adult's side; the invite's hash on the learner's.
    pub id: String,
    /// `child` (this device is the learner's) or `guardian`.
    pub side: &'static str,
    pub step: Step,
    /// The other person's display name (or `@username`); never a DID.
    pub other_name: Option<String>,
    pub presence: Presence,
    pub other_seen_at: Option<String>,
    /// The adult's next try, while it tries every few seconds.
    pub next_retry_at: Option<String>,
    pub pictures: Vec<&'static str>,
    /// The learner's code and when it stops working.
    pub code: Option<String>,
    pub expires_at: Option<String>,
    /// The adult's offer the learner answers.
    pub offer_id: Option<String>,
    /// The learner said yes (as far as this device knows).
    pub answered: bool,
}

/// What the tracker needs from the [`Pacer`] for one entry.
pub trait PaceView {
    fn next_retry_at(&self, id: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>>;
    fn answered(&self, id: &str, now: DateTime<Utc>) -> bool;
}

fn presence(seen_at: Option<&str>, now: DateTime<Utc>) -> (Presence, Option<String>) {
    match seen_at.and_then(parse_timestamp_utc) {
        Some(at) if now - at <= OPEN_WINDOW => (Presence::Open, Some(rfc3339(at))),
        Some(at) => (Presence::Seen, Some(rfc3339(at))),
        None => (Presence::Never, None),
    }
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn recent(at: Option<&str>, now: DateTime<Utc>, within: chrono::Duration) -> bool {
    at.and_then(parse_timestamp_utc)
        .is_some_and(|at| now - at <= within)
}

fn named(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && !name.starts_with("did:"))
}

/// Every link being made on this device, learner side first, with the
/// adult's timing from `pace`.
pub fn list(
    conn: &Connection,
    now: DateTime<Utc>,
    pace: &impl PaceView,
) -> Result<Vec<GuardianActivation>, String> {
    let mut entries = read(conn, now)?;
    apply_pace(&mut entries, now, pace);
    Ok(entries)
}

/// [`list`] without the adult's timing, which lives in memory: the rows alone.
pub fn read(conn: &Connection, now: DateTime<Utc>) -> Result<Vec<GuardianActivation>, String> {
    let local_did: String = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'identity.local_did'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let mut out = learner_invites(conn, now, &local_did)?;
    out.extend(links(conn, now, &local_did)?);
    Ok(out)
}

/// Fill in the adult's side from the pacer: a learner's yes just heard shows
/// as finishing, and fast tries carry their next time.
pub fn apply_pace(entries: &mut [GuardianActivation], now: DateTime<Utc>, pace: &impl PaceView) {
    for entry in entries.iter_mut().filter(|e| e.side == "guardian") {
        if entry.step == Step::Linked {
            continue;
        }
        entry.answered = pace.answered(&entry.id, now);
        if entry.step == Step::Confirm && entry.answered {
            entry.step = Step::Finishing;
        }
        entry.next_retry_at = pace.next_retry_at(&entry.id, now).map(rfc3339);
    }
}

fn learner_invites(
    conn: &Connection,
    now: DateTime<Utc>,
    local_did: &str,
) -> Result<Vec<GuardianActivation>, String> {
    type Row = (
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        bool,
        Option<String>,
    );
    let mut stmt = conn
        .prepare(
            "SELECT code_hash, code, expires_at, offer_id, offer_name, offer_did, confirmed, \
             offer_seen, peer_seen_at FROM guardian_pending_invites \
             WHERE expires_at >= datetime('now') ORDER BY created_at DESC, rowid DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<Row>>>()
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut code_shown = false;
    for (code_hash, code, expires_at, offer_id, name, offer_did, confirmed, offer_seen, seen) in
        rows
    {
        let expires_at = parse_timestamp_utc(&expires_at).map(rfc3339);
        let (presence, other_seen_at) = presence(seen.as_deref(), now);
        let Some(offer_id) = offer_id else {
            // Only the newest unused code is shown; older ones still work.
            if code_shown || code.is_none() {
                continue;
            }
            code_shown = true;
            out.push(GuardianActivation {
                id: code_hash,
                side: "child",
                step: Step::Code,
                other_name: None,
                presence,
                other_seen_at,
                next_retry_at: None,
                pictures: Vec::new(),
                code,
                expires_at,
                offer_id: None,
                answered: false,
            });
            continue;
        };
        let open = presence == Presence::Open;
        let step = match (open, offer_seen, confirmed) {
            (false, _, _) => Step::Away,
            (true, _, true) => Step::Finishing,
            (true, false, false) => Step::Reaching,
            (true, true, false) => Step::Confirm,
        };
        let pictures = offer_did
            .as_deref()
            .map(|guardian| match_pictures(&code_hash, guardian, local_did))
            .unwrap_or_default();
        out.push(GuardianActivation {
            id: code_hash,
            side: "child",
            step,
            other_name: named(name),
            presence,
            other_seen_at,
            next_retry_at: None,
            pictures,
            code: None,
            expires_at,
            offer_id: Some(offer_id),
            answered: confirmed,
        });
    }
    // Offers first: the code is only shown first while nothing else is under way.
    out.sort_by_key(|entry| entry.step == Step::Code);
    Ok(out)
}

fn links(
    conn: &Connection,
    now: DateTime<Utc>,
    local_did: &str,
) -> Result<Vec<GuardianActivation>, String> {
    type Row = (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let mut stmt = conn
        .prepare(
            "SELECT id, side, status, peer_did, peer_display_name, peer_seen_at, activated_at, \
             offer_seen_at, invite_code_hash FROM guardian_links \
             WHERE (side = 'guardian' AND status = 'pending') \
                OR (status = 'active' AND activated_at IS NOT NULL) \
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<Row>>>()
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (id, side, status, peer_did, name, seen, activated_at, offer_seen_at, code_hash) in rows {
        let guardian = side == "guardian";
        let step = if status == "active" {
            if !recent(activated_at.as_deref(), now, LINKED_SHOWN) {
                continue;
            }
            Step::Linked
        } else {
            let open = presence(seen.as_deref(), now).0 == Presence::Open;
            match (offer_seen_at.is_some(), open) {
                (false, _) => Step::Reaching,
                (true, false) => Step::Away,
                (true, true) => Step::Confirm,
            }
        };
        let (presence, other_seen_at) = presence(seen.as_deref(), now);
        let (adult, learner) = if guardian {
            (local_did, peer_did.as_str())
        } else {
            (peer_did.as_str(), local_did)
        };
        let pictures = match (step, code_hash.as_deref()) {
            (Step::Reaching, _) | (_, None) => Vec::new(),
            (_, Some(hash)) => match_pictures(hash, adult, learner),
        };
        out.push(GuardianActivation {
            id,
            side: if guardian { "guardian" } else { "child" },
            step,
            other_name: named(name),
            presence,
            other_seen_at,
            next_retry_at: None,
            pictures,
            code: None,
            expires_at: None,
            offer_id: None,
            answered: step == Step::Linked,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct Pace {
    fast_since: DateTime<Utc>,
    next_at: DateTime<Utc>,
    forced: bool,
    in_flight: bool,
    last_nudge: Option<DateTime<Utc>>,
    answered_at: Option<DateTime<Utc>>,
}

impl Pace {
    fn new(now: DateTime<Utc>) -> Self {
        Self {
            fast_since: now,
            next_at: now,
            forced: false,
            in_flight: false,
            last_nudge: None,
            answered_at: None,
        }
    }
}

#[derive(Default)]
struct PacerState {
    watched_until: Option<DateTime<Utc>>,
    items: HashMap<String, Pace>,
}

impl PacerState {
    fn watching(&self, now: DateTime<Utc>) -> bool {
        self.watched_until.is_some_and(|until| now <= until)
    }

    fn fast(&self, pace: &Pace, now: DateTime<Utc>) -> bool {
        self.watching(now) && now - pace.fast_since < FAST_WINDOW
    }
}

/// When each link being made is tried next. In memory only; a restart starts
/// every link afresh.
#[derive(Default)]
pub struct Pacer {
    state: Mutex<PacerState>,
    wake: tokio::sync::Notify,
}

impl Pacer {
    fn with<T>(&self, f: impl FnOnce(&mut PacerState) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut state)
    }

    /// The tracker reports whether it is on screen. Coming back on screen
    /// starts a fresh fast window.
    pub fn watch(&self, now: DateTime<Utc>, visible: bool) {
        self.with(|state| {
            if !visible {
                state.watched_until = None;
                return;
            }
            if !state.watching(now) {
                for pace in state.items.values_mut() {
                    pace.fast_since = now;
                    pace.next_at = pace.next_at.min(now);
                }
            }
            state.watched_until = Some(now + WATCH_TTL);
        });
        self.wake.notify_one();
    }

    /// Of `ids` (everything being made now), the ones to try now. Each is
    /// marked in flight until [`Self::finished`]. Entries for anything no
    /// longer in `ids` are dropped.
    pub fn due(&self, now: DateTime<Utc>, ids: &[String]) -> Vec<String> {
        self.with(|state| {
            state.items.retain(|id, _| ids.contains(id));
            let mut due = Vec::new();
            for id in ids {
                let pace = state
                    .items
                    .entry(id.clone())
                    .or_insert_with(|| Pace::new(now))
                    .clone();
                let ready = !pace.in_flight && pace.next_at <= now;
                if ready && (pace.forced || state.fast(&pace, now)) {
                    if let Some(entry) = state.items.get_mut(id) {
                        entry.in_flight = true;
                        entry.forced = false;
                    }
                    due.push(id.clone());
                }
            }
            due
        })
    }

    /// A try finished. `again_now` asks for the next one at once.
    pub fn finished(&self, id: &str, now: DateTime<Utc>, again_now: bool) {
        self.with(|state| {
            if let Some(pace) = state.items.get_mut(id) {
                pace.in_flight = false;
                pace.next_at = if again_now { now } else { now + FAST_RETRY };
            }
        });
        if again_now {
            self.wake.notify_one();
        }
    }

    /// The learner said yes on `id`: try at once, unless a yes already did
    /// within [`NUDGE_GAP`]. Returns whether it moved anything.
    pub fn nudge(&self, id: &str, now: DateTime<Utc>) -> bool {
        let moved = self.with(|state| {
            let pace = state
                .items
                .entry(id.to_string())
                .or_insert_with(|| Pace::new(now));
            if pace.last_nudge.is_some_and(|at| now - at < NUDGE_GAP) {
                return false;
            }
            pace.last_nudge = Some(now);
            pace.answered_at = Some(now);
            pace.forced = true;
            pace.fast_since = now;
            pace.next_at = pace.next_at.min(now);
            true
        });
        if moved {
            self.wake.notify_one();
        }
        moved
    }

    /// "Try now" on `id`.
    pub fn try_now(&self, id: &str, now: DateTime<Utc>) {
        self.with(|state| {
            let pace = state
                .items
                .entry(id.to_string())
                .or_insert_with(|| Pace::new(now));
            pace.forced = true;
            pace.fast_since = now;
            pace.next_at = now;
        });
        self.wake.notify_one();
    }

    /// Whether anything could be due: the tracker is on screen, or a try
    /// was asked for.
    pub fn busy(&self, now: DateTime<Utc>) -> bool {
        self.with(|state| state.watching(now) || state.items.values().any(|pace| pace.forced))
    }

    /// Forget everything (the profile locked or switched).
    pub fn clear(&self) {
        self.with(|state| *state = PacerState::default());
    }

    /// Sleep until something asks for a try, or `at_most`.
    pub async fn wait(&self, at_most: Duration) {
        let _ = tokio::time::timeout(at_most, self.wake.notified()).await;
    }
}

impl PaceView for Pacer {
    fn next_retry_at(&self, id: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.with(|state| {
            let pace = state.items.get(id)?;
            if pace.in_flight || pace.forced {
                return Some(now);
            }
            state.fast(pace, now).then(|| pace.next_at.max(now))
        })
    }

    fn answered(&self, id: &str, now: DateTime<Utc>) -> bool {
        self.with(|state| {
            state
                .items
                .get(id)
                .and_then(|pace| pace.answered_at)
                .is_some_and(|at| now - at <= ANSWER_SHOWN)
        })
    }
}

#[cfg(test)]
mod tests;
