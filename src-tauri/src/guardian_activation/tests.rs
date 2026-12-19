use super::*;
use crate::db::Database;
use chrono::TimeZone;

fn at(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + secs, 0).unwrap()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn pictures_are_three_distinct_known_words_fixed_per_link() {
    let one = match_pictures("hash-a", "did:adult", "did:child");
    assert_eq!(one.len(), 3);
    assert!(one.iter().all(|word| PICTURES.contains(word)));
    assert_ne!(one[0], one[1]);
    assert_ne!(one[1], one[2]);
    assert_ne!(one[0], one[2]);
    assert_eq!(one, match_pictures("hash-a", "did:adult", "did:child"));
    // The order of the DIDs matters: each side passes them as adult, learner.
    let distinct: std::collections::HashSet<_> = (0..20)
        .map(|n| match_pictures(&format!("hash-{n}"), "did:adult", "did:child"))
        .collect();
    assert!(distinct.len() > 15, "links get their own pictures");
}

#[test]
fn nothing_is_tried_until_the_tracker_is_on_screen() {
    let pacer = Pacer::default();
    let links = ids(&["link"]);
    assert!(pacer.due(at(0), &links).is_empty());
    assert!(!pacer.busy(at(0)));
    pacer.watch(at(1), true);
    assert!(pacer.busy(at(1)));
    assert_eq!(pacer.due(at(1), &links), links);
    // In flight: not offered twice.
    assert!(pacer.due(at(2), &links).is_empty());
    pacer.finished("link", at(2), false);
    assert!(pacer.due(at(3), &links).is_empty());
    assert_eq!(pacer.next_retry_at("link", at(3)), Some(at(7)));
    pacer.watch(at(6), true);
    assert_eq!(pacer.due(at(7), &links), links);
}

#[test]
fn fast_tries_stop_when_hidden_and_back_off_after_the_window() {
    let pacer = Pacer::default();
    let links = ids(&["link"]);
    pacer.watch(at(0), true);
    assert_eq!(pacer.due(at(0), &links), links);
    pacer.finished("link", at(0), false);
    pacer.watch(at(1), false);
    assert!(pacer.due(at(10), &links).is_empty());
    assert_eq!(pacer.next_retry_at("link", at(10)), None);

    // On screen the whole time: after the fast window, the background round.
    pacer.watch(at(20), true);
    let mut now = 20;
    let mut tries = 0;
    while now < 20 + 11 * 60 {
        pacer.watch(at(now), true);
        for id in pacer.due(at(now), &links) {
            tries += 1;
            pacer.finished(&id, at(now), false);
        }
        now += 1;
    }
    assert_eq!(tries, 120, "one try every five seconds for ten minutes");
    assert_eq!(pacer.next_retry_at("link", at(now)), None);
    // A watch report that never lapsed does not restart the window.
    pacer.watch(at(now), true);
    assert!(pacer.due(at(now + 10), &links).is_empty());
    // Coming back on screen does.
    pacer.watch(at(now + 100), false);
    pacer.watch(at(now + 101), true);
    assert_eq!(pacer.due(at(now + 101), &links), links);
}

#[test]
fn a_yes_or_try_now_tries_at_once_even_off_screen_and_yes_is_rate_limited() {
    let pacer = Pacer::default();
    let links = ids(&["link"]);
    assert!(pacer.due(at(0), &links).is_empty());
    assert!(pacer.nudge("link", at(1)));
    assert!(pacer.answered("link", at(1)));
    assert_eq!(pacer.due(at(1), &links), links);
    pacer.finished("link", at(1), false);
    assert!(!pacer.nudge("link", at(2)), "a second yes inside the gap");
    assert!(pacer.due(at(2), &links).is_empty());
    assert!(pacer.nudge("link", at(5)));
    assert_eq!(pacer.due(at(6), &links), links);
    pacer.finished("link", at(6), false);
    assert!(!pacer.answered("link", at(60)));

    pacer.try_now("link", at(70));
    assert_eq!(pacer.next_retry_at("link", at(70)), Some(at(70)));
    assert_eq!(pacer.due(at(70), &links), links);
    // Gone from the pending set: forgotten.
    assert!(pacer.due(at(71), &[]).is_empty());
    assert_eq!(pacer.next_retry_at("link", at(71)), None);
}

fn db() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    db.conn()
        .execute(
            "INSERT INTO app_settings (key, value, scope, updated_at) \
             VALUES ('identity.local_did', 'did:me', 'device', datetime('now'))",
            [],
        )
        .unwrap();
    db
}

fn ts(at: DateTime<Utc>) -> String {
    at.to_rfc3339()
}

#[test]
fn learner_steps_follow_the_offer_and_the_adults_device() {
    let db = db();
    let conn = db.conn();
    let now = Utc::now();
    crate::p2p::guardian::record_invite(conn, "old-code", &[1; 32], 3600).unwrap();
    crate::p2p::guardian::record_invite(conn, "new-code", &[2; 32], 3600).unwrap();
    conn.execute(
        "UPDATE guardian_pending_invites SET created_at = datetime('now', '-1 minute') WHERE code = 'old-code'",
        [],
    )
    .unwrap();
    let entries = read(conn, now).unwrap();
    assert_eq!(entries.len(), 1, "only the newest unused code");
    assert_eq!(entries[0].step, Step::Code);
    assert_eq!(entries[0].code.as_deref(), Some("new-code"));
    assert!(entries[0].expires_at.is_some());

    let hash = crate::crypto::guardian::code_hash("old-code");
    conn.execute(
        "UPDATE guardian_pending_invites SET offer_id = 'offer', offer_name = 'Maya', \
         offer_did = 'did:adult', offer_link_id = 'link', offer_peer_id = 'peer', code = NULL, \
         peer_seen_at = ?2 WHERE code_hash = ?1",
        rusqlite::params![hash, ts(now)],
    )
    .unwrap();
    let step = |now| {
        read(conn, now)
            .unwrap()
            .into_iter()
            .find(|e| e.offer_id.is_some())
            .unwrap()
    };
    let offer = step(now);
    assert_eq!(offer.step, Step::Reaching);
    assert_eq!(offer.other_name.as_deref(), Some("Maya"));
    assert_eq!(offer.presence, Presence::Open);
    assert_eq!(offer.pictures, match_pictures(&hash, "did:adult", "did:me"));
    assert_eq!(read(conn, now).unwrap()[1].step, Step::Code);

    conn.execute("UPDATE guardian_pending_invites SET offer_seen = 1", [])
        .unwrap();
    assert_eq!(step(now).step, Step::Confirm);
    conn.execute("UPDATE guardian_pending_invites SET confirmed = 1", [])
        .unwrap();
    assert_eq!(step(now).step, Step::Finishing);
    let later = step(now + chrono::Duration::seconds(20));
    assert_eq!(later.step, Step::Away);
    assert_eq!(later.presence, Presence::Seen);
}

#[test]
fn adult_steps_and_names_never_show_a_did() {
    let db = db();
    let conn = db.conn();
    let now = Utc::now();
    conn.execute(
        "INSERT INTO guardian_links (id, side, peer_did, peer_peer_id, peer_display_name, \
         shared_key, status, invite_code_hash) \
         VALUES ('link', 'guardian', 'did:child', 'peer', 'did:child', zeroblob(32), 'pending', 'hash')",
        [],
    )
    .unwrap();
    let entry = |now| read(conn, now).unwrap().remove(0);
    let first = entry(now);
    assert_eq!(
        (first.side, first.step, first.presence),
        ("guardian", Step::Reaching, Presence::Never)
    );
    assert_eq!(first.other_name, None);
    assert!(first.pictures.is_empty());

    conn.execute(
        "UPDATE guardian_links SET offer_seen_at = ?1, peer_seen_at = ?1, peer_display_name = 'River'",
        [ts(now)],
    )
    .unwrap();
    let confirm = entry(now);
    assert_eq!(confirm.step, Step::Confirm);
    assert_eq!(confirm.other_name.as_deref(), Some("River"));
    assert_eq!(
        confirm.pictures,
        match_pictures("hash", "did:me", "did:child")
    );
    assert_eq!(entry(now + chrono::Duration::seconds(16)).step, Step::Away);

    let pacer = Pacer::default();
    pacer.nudge("link", now);
    let mut entries = read(conn, now).unwrap();
    apply_pace(&mut entries, now, &pacer);
    assert_eq!(entries[0].step, Step::Finishing);
    assert!(entries[0].next_retry_at.is_some());

    conn.execute(
        "UPDATE guardian_links SET status = 'active', activated_at = ?1",
        [ts(now)],
    )
    .unwrap();
    assert_eq!(entry(now).step, Step::Linked);
    assert!(read(conn, now + chrono::Duration::minutes(3))
        .unwrap()
        .is_empty());
}
