//! Statuses heard from other people, and the rules guardians set for a
//! supervised learner's status. Device-local: never synced, never in a
//! guardian payload.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection, OptionalExtension};

use super::{
    narrowest, view, ChildAudience, ChildLastSeen, ChildRules, Lapse, PresenceView, Seen, State,
    Status, Stored, MAX_SKEW_SECS, MIN_GAP_SECS, OPEN_TTL_SECS, STATUS_VERSION,
};

/// Bumped whenever a kept status changes what someone may see, so the app
/// knows to ask again.
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn changed() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Statuses older than this are forgotten: no format shows them any longer.
const FORGET_AFTER_SECS: i64 = 31 * 24 * 60 * 60;
/// The most people this device remembers a status for.
const MAX_ROWS: i64 = 5_000;

/// Why a status was not kept.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Version,
    Sender,
    Stale,
    Replayed,
    TooSoon,
}

fn json<T: serde::Serialize>(value: Option<T>) -> Option<String> {
    value.and_then(|value| serde_json::to_string(&value).ok())
}

fn parse<T: serde::de::DeserializeOwned>(value: Option<String>) -> Option<T> {
    serde_json::from_str(&value?).ok()
}

/// Keep `status` from `sender_did` (who the channel says sent it) when it is
/// newer than what is held, fresh, and not too soon after the last one.
/// Returns whether anything changed.
pub fn receive(
    conn: &Connection,
    sender_did: &str,
    status: &Status,
    now: i64,
) -> Result<bool, Refused> {
    if status.v != STATUS_VERSION {
        return Err(Refused::Version);
    }
    if status.did != sender_did || sender_did.is_empty() {
        return Err(Refused::Sender);
    }
    if (status.sent_at - now).abs() > MAX_SKEW_SECS {
        return Err(Refused::Stale);
    }
    let held: Option<(i64, i64, bool)> = conn
        .query_row(
            "SELECT sent_at, received_at, state = 'open' FROM presence_peers WHERE did = ?1",
            params![sender_did],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| Refused::Stale)?;
    if let Some((sent_at, received_at, was_open)) = held {
        if status.sent_at <= sent_at {
            return Err(Refused::Replayed);
        }
        let open = matches!(status.state, State::Open { .. });
        if open == was_open && now - received_at < MIN_GAP_SECS {
            return Err(Refused::TooSoon);
        }
    }
    let write = match status.state {
        State::Withdrawn => conn.execute(
            "DELETE FROM presence_peers WHERE did = ?1",
            params![sender_did],
        ),
        State::Open { lapse } => conn.execute(
            "INSERT INTO presence_peers \
             (did, state, lapse, seen, open_until, sent_at, received_at) \
             VALUES (?1, 'open', ?2, NULL, ?3, ?4, ?5) \
             ON CONFLICT(did) DO UPDATE SET state = 'open', lapse = excluded.lapse, \
               seen = NULL, open_until = excluded.open_until, \
               sent_at = excluded.sent_at, received_at = excluded.received_at",
            params![
                sender_did,
                json(lapse.filter(|l| l.plausible(status.sent_at))),
                status.sent_at.min(now) + OPEN_TTL_SECS,
                status.sent_at,
                now
            ],
        ),
        State::Away { seen } => conn.execute(
            "INSERT INTO presence_peers \
             (did, state, lapse, seen, open_until, sent_at, received_at) \
             VALUES (?1, 'away', NULL, ?2, NULL, ?3, ?4) \
             ON CONFLICT(did) DO UPDATE SET state = 'away', lapse = NULL, \
               seen = excluded.seen, open_until = NULL, \
               sent_at = excluded.sent_at, received_at = excluded.received_at",
            params![
                sender_did,
                json(seen.filter(|s| s.plausible(status.sent_at))),
                status.sent_at,
                now
            ],
        ),
    };
    let rows = write.map_err(|_| Refused::Stale)?;
    if rows > 0 {
        changed();
    }
    Ok(rows > 0)
}

fn stored(row: &rusqlite::Row<'_>) -> rusqlite::Result<Stored> {
    Ok(Stored {
        did: row.get(0)?,
        open: row.get::<_, String>(1)? == "open",
        lapse: parse::<Lapse>(row.get(2)?),
        seen: parse::<Seen>(row.get(3)?),
        open_until: row.get(4)?,
        sent_at: row.get(5)?,
    })
}

/// What the viewer may see of everyone this device heard from.
pub fn list(conn: &Connection, now: i64, viewer_hides: bool) -> Result<Vec<PresenceView>, String> {
    let mut stmt = conn
        .prepare("SELECT did, state, lapse, seen, open_until, sent_at FROM presence_peers")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], stored)
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows
        .iter()
        .filter_map(|row| view(row, now, viewer_hides))
        .collect())
}

/// Forget statuses no format shows any longer, and the oldest beyond the cap.
pub fn prune(conn: &Connection, now: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM presence_peers WHERE received_at < ?1",
        params![now - FORGET_AFTER_SECS],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM presence_peers WHERE did NOT IN \
         (SELECT did FROM presence_peers ORDER BY received_at DESC LIMIT ?1)",
        params![MAX_ROWS],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ── Guardian rules ─────────────────────────────────────────────────

fn rules_from(audience: Option<String>, last_seen: Option<String>) -> ChildRules {
    let fallback = ChildRules::default();
    ChildRules {
        audience: audience
            .as_deref()
            .and_then(ChildAudience::parse)
            .unwrap_or(fallback.audience),
        last_seen: last_seen
            .as_deref()
            .and_then(ChildLastSeen::parse)
            .unwrap_or(fallback.last_seen),
    }
}

/// On a learner's device: the rules of every guardian looking after it. A
/// guardian who has not picked yet counts with the recommended rules.
pub fn guardian_rules(conn: &Connection) -> Result<Vec<ChildRules>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT presence_audience, presence_last_seen FROM guardian_links \
             WHERE side = 'ward' AND status = 'active'",
        )
        .map_err(|e| e.to_string())?;
    let rules = stmt
        .query_map([], |r| Ok(rules_from(r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rules)
}

/// On a learner's device: the rules that hold, and the guardian who set
/// them (the first, when several look after the account).
pub fn ward_summary(conn: &Connection) -> Result<(ChildRules, Option<String>), String> {
    let rules = narrowest(&guardian_rules(conn)?);
    let guardian = conn
        .query_row(
            "SELECT peer_display_name FROM guardian_links \
             WHERE side = 'ward' AND status = 'active' \
             ORDER BY presence_rules_at IS NULL, created_at LIMIT 1",
            [],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && !name.starts_with("did:"));
    Ok((rules, guardian))
}

/// On a guardian's device: what it chose for the learner behind `link_id`.
pub fn rules_for_link(conn: &Connection, link_id: &str) -> Result<ChildRules, String> {
    conn.query_row(
        "SELECT presence_audience, presence_last_seen FROM guardian_links \
         WHERE id = ?1 AND side = 'guardian'",
        params![link_id],
        |r| Ok(rules_from(r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "no such child link".to_string())
}

/// On a guardian's device: set the rules for each of `link_ids` and queue
/// them for delivery to the learner's device.
pub fn set_rules(
    conn: &Connection,
    link_ids: &[String],
    rules: ChildRules,
    now: i64,
) -> Result<usize, String> {
    let mut changed = 0;
    for link_id in link_ids {
        changed += conn
            .execute(
                "UPDATE guardian_links SET presence_audience = ?2, presence_last_seen = ?3, \
                 presence_rules_at = ?4, presence_rules_sent = 0 \
                 WHERE id = ?1 AND side = 'guardian' AND status IN ('active', 'pending')",
                params![
                    link_id,
                    rules.audience.as_str(),
                    rules.last_seen.as_str(),
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
    }
    Ok(changed)
}

/// On a guardian's device: rules not yet delivered, with where to send them.
pub fn undelivered_rules(conn: &Connection) -> Result<Vec<RulesDelivery>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, peer_peer_id, shared_key, presence_audience, presence_last_seen, \
                    presence_rules_at \
             FROM guardian_links \
             WHERE side = 'guardian' AND status = 'active' AND presence_rules_sent = 0 \
               AND presence_rules_at IS NOT NULL AND peer_peer_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                rules_from(r.get(3)?, r.get(4)?),
                r.get::<_, i64>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .filter_map(|(link_id, peer, key, rules, set_at)| {
            Some(RulesDelivery {
                link_id,
                peer,
                key: key.try_into().ok()?,
                rules,
                set_at,
            })
        })
        .collect())
}

/// Rules on their way to one learner's device.
pub struct RulesDelivery {
    pub link_id: String,
    pub peer: String,
    pub key: [u8; 32],
    pub rules: ChildRules,
    pub set_at: i64,
}

/// On a guardian's device: the learner's device took the rules set at `set_at`.
pub fn mark_rules_delivered(conn: &Connection, link_id: &str, set_at: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE guardian_links SET presence_rules_sent = 1 \
         WHERE id = ?1 AND side = 'guardian' AND presence_rules_at = ?2",
        params![link_id, set_at],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// On a learner's device: keep rules from the guardian on `link_id`, unless
/// newer ones are already held. Returns whether they changed anything.
pub fn receive_rules(
    conn: &Connection,
    link_id: &str,
    rules: ChildRules,
    set_at: i64,
) -> Result<bool, String> {
    let changed = conn
        .execute(
            "UPDATE guardian_links SET presence_audience = ?2, presence_last_seen = ?3, \
             presence_rules_at = ?4 \
             WHERE id = ?1 AND side = 'ward' AND status = 'active' \
               AND (presence_rules_at IS NULL OR presence_rules_at < ?4)",
            params![
                link_id,
                rules.audience.as_str(),
                rules.last_seen.as_str(),
                set_at
            ],
        )
        .map_err(|e| e.to_string())?;
    Ok(changed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::presence::{status_now, withdrawal, Audience, OwnChoices, Shown};

    const NOW: i64 = 1_800_000_000;

    fn db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn open(did: &str, at: i64) -> Status {
        Status {
            v: STATUS_VERSION,
            did: did.into(),
            sent_at: at,
            state: State::Open {
                lapse: Some(Lapse::Exact),
            },
        }
    }

    fn away(did: &str, at: i64, seen: Option<Seen>) -> Status {
        Status {
            v: STATUS_VERSION,
            did: did.into(),
            sent_at: at,
            state: State::Away { seen },
        }
    }

    #[test]
    fn only_the_sender_fresh_and_newer_statuses_are_kept() {
        let db = db();
        let conn = db.conn();
        assert_eq!(
            receive(conn, "did:b", &open("did:a", NOW), NOW),
            Err(Refused::Sender)
        );
        assert_eq!(
            receive(conn, "did:a", &open("did:a", NOW - 900), NOW),
            Err(Refused::Stale)
        );
        assert_eq!(receive(conn, "did:a", &open("did:a", NOW), NOW), Ok(true));
        // The same message again, or an older one, is a replay.
        assert_eq!(
            receive(conn, "did:a", &open("did:a", NOW), NOW + 30),
            Err(Refused::Replayed)
        );
        assert_eq!(
            receive(conn, "did:a", &open("did:a", NOW - 10), NOW + 30),
            Err(Refused::Replayed)
        );
        // Heartbeats faster than the gap are dropped; leaving never is.
        assert_eq!(
            receive(conn, "did:a", &open("did:a", NOW + 1), NOW + 1),
            Err(Refused::TooSoon)
        );
        assert_eq!(
            receive(conn, "did:a", &away("did:a", NOW + 2, None), NOW + 2),
            Ok(true)
        );
        let mut future = open("did:a", NOW + 30);
        future.v = 9;
        assert_eq!(
            receive(conn, "did:a", &future, NOW + 30),
            Err(Refused::Version)
        );
    }

    #[test]
    fn a_last_seen_no_sender_could_send_is_dropped() {
        let db = db();
        let conn = db.conn();
        // Not on a minute: finer than Exact ever sends.
        let precise = Seen::Exact {
            at: NOW - 7 * 60 - 13,
        };
        receive(conn, "did:a", &away("did:a", NOW, Some(precise)), NOW).unwrap();
        assert!(list(conn, NOW, false).unwrap().is_empty());
        // A time after the message was sent.
        let future = Seen::Exact { at: NOW + 600 };
        receive(
            conn,
            "did:a",
            &away("did:a", NOW + 10, Some(future)),
            NOW + 10,
        )
        .unwrap();
        assert!(list(conn, NOW + 10, false).unwrap().is_empty());
    }

    #[test]
    fn a_kept_last_seen_coarsens_until_something_newer_comes() {
        let db = db();
        let conn = db.conn();
        // Wednesday 2027-01-13, 11:30 UTC.
        let noon = NOW - (NOW % 86_400) + 41_400 - 2 * 86_400;
        let policy = crate::presence::effective_policy(OwnChoices::default(), false, &[]);
        let left = status_now(policy, "did:a", noon, 0, false, noon - 12 * 60).unwrap();
        receive(conn, "did:a", &left, noon).unwrap();
        let seen = |at| list(conn, at, false).unwrap().first().and_then(|v| v.seen);
        assert_eq!(seen(noon), Some(Shown::Minutes { minutes: 15 }));
        assert_eq!(seen(noon + 20 * 60), Some(Shown::Minutes { minutes: 35 }));
        assert_eq!(seen(noon + 3_600), Some(Shown::Today));
        assert_eq!(seen(noon + 86_400), Some(Shown::ThisWeek));
        assert_eq!(seen(noon + 6 * 86_400), None);
    }

    #[test]
    fn a_withdrawal_forgets_the_person_and_hiding_is_reciprocal() {
        let db = db();
        let conn = db.conn();
        let policy = crate::presence::effective_policy(OwnChoices::default(), false, &[]);
        let left = status_now(policy, "did:a", NOW, 0, false, NOW - 600).unwrap();
        receive(conn, "did:a", &left, NOW).unwrap();
        receive(conn, "did:b", &open("did:b", NOW), NOW).unwrap();
        assert_eq!(list(conn, NOW, false).unwrap().len(), 2);
        // Hiding my own last seen: only who is open now.
        let hidden = list(conn, NOW, true).unwrap();
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].did, "did:b");
        receive(conn, "did:a", &withdrawal("did:a", NOW + 60), NOW + 60).unwrap();
        assert_eq!(list(conn, NOW + 60, false).unwrap().len(), 1);
        let _ = Audience::Everyone;
    }

    fn link(conn: &Connection, id: &str, side: &str) {
        conn.execute(
            "INSERT INTO guardian_links (id, side, peer_did, peer_peer_id, peer_display_name, \
             shared_key, status) VALUES (?1, ?2, 'did:peer', 'peer', 'Priya', ?3, 'active')",
            params![id, side, vec![7u8; 32]],
        )
        .unwrap();
    }

    #[test]
    fn guardian_rules_travel_once_and_only_newer_rules_replace_older() {
        let db = db();
        let conn = db.conn();
        link(conn, "g1", "guardian");
        let rules = ChildRules {
            audience: ChildAudience::Guardian,
            last_seen: ChildLastSeen::Roughly,
        };
        assert_eq!(set_rules(conn, &["g1".into()], rules, NOW).unwrap(), 1);
        assert_eq!(rules_for_link(conn, "g1").unwrap(), rules);
        let due = undelivered_rules(conn).unwrap();
        assert_eq!(due.len(), 1);
        mark_rules_delivered(conn, "g1", due[0].set_at).unwrap();
        assert!(undelivered_rules(conn).unwrap().is_empty());

        link(conn, "w1", "ward");
        assert_eq!(guardian_rules(conn).unwrap(), vec![ChildRules::default()]);
        assert!(receive_rules(conn, "w1", rules, NOW).unwrap());
        let older = ChildRules {
            audience: ChildAudience::Shared,
            last_seen: ChildLastSeen::Exact,
        };
        assert!(!receive_rules(conn, "w1", older, NOW - 5).unwrap());
        let (held, guardian) = ward_summary(conn).unwrap();
        assert_eq!(held, rules);
        assert_eq!(guardian.as_deref(), Some("Priya"));
        // Rules for a link this device is the guardian on are never taken.
        assert!(!receive_rules(conn, "g1", older, NOW + 5).unwrap());
    }
}
