//! What the search palette remembers: searches that led somewhere, and the
//! items opened from it ("Jump back in").
//!
//! Both kinds of row live in the per-profile `search_history` table, in the
//! encrypted profile database, and stay on this device: the table is in
//! neither the device-sync nor the guardian-sync allowlist, and no broker
//! operation or chat context source reads it. The rules are enforced here,
//! not in the page:
//!
//! - search text is trimmed, inner whitespace collapsed and cut at
//!   [`MAX_QUERY_CHARS`]; text under [`MIN_QUERY_CHARS`] is not kept;
//! - a search is de-duplicated on its NFKC, lower-cased key, and a repeat
//!   moves to the top; opened items are de-duplicated by item identifier;
//! - at most [`MAX_SEARCHES`] searches and [`MAX_ITEMS`] opened items are
//!   kept, and rows untouched for [`EXPIRY_MS`] are deleted when the list is
//!   read;
//! - while the `search.remember_recent` setting is off, or while an
//!   assessment is in progress, record and restore store nothing and list
//!   returns nothing. Writing the setting off clears the store
//!   ([`crate::settings::SettingsStore`] calls [`wipe`]).
//!
//! Nothing here logs search text, and errors never carry it.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

use crate::settings::{registry::keys, SettingsStore};

/// The surface that records searches. Only the palette records for now.
pub const SURFACE_PALETTE: &str = "omni";
/// Searches kept per profile.
pub const MAX_SEARCHES: usize = 20;
/// Opened items kept per profile ("Jump back in" shows fewer).
pub const MAX_ITEMS: usize = 8;
/// Shortest search text kept, in characters.
pub const MIN_QUERY_CHARS: usize = 2;
/// Longest search text kept, in characters; longer text is cut.
pub const MAX_QUERY_CHARS: usize = 200;
/// Rows untouched for this long (90 days) are deleted when the list is read.
pub const EXPIRY_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// The kinds of item the palette remembers. Notes and people are never kept.
const ITEM_KINDS: [&str; 6] = ["skill", "course", "catalog", "classroom", "lesson", "page"];
#[derive(Debug, Error)]
pub enum SearchHistoryError {
    /// The opened item is malformed. The reason never carries its text.
    #[error("invalid_item: {0}")]
    InvalidItem(&'static str),
    #[error("storage_error: search history could not be accessed")]
    Db(#[from] rusqlite::Error),
    #[error("storage_error: search history could not be accessed")]
    Gate(#[from] alexandria_studio::Error),
}

pub type Result<T> = std::result::Result<T, SearchHistoryError>;

/// A remembered search, as the palette shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentSearch {
    pub id: String,
    pub surface: String,
    pub query: String,
    /// When it was last used, in Unix milliseconds.
    pub used_at: i64,
}

/// A remembered opened item ("Jump back in").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentItem {
    #[serde(flatten)]
    pub item: OpenedItem,
    /// When it was last opened, in Unix milliseconds.
    pub used_at: i64,
}

/// Everything remembered, newest first in each list. Also what clear
/// returns and restore takes back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHistory {
    pub searches: Vec<RecentSearch>,
    pub items: Vec<RecentItem>,
}

/// An item the learner opened from the palette, as the palette reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenedItem {
    /// The item's identifier, e.g. `skill:<id>`.
    pub id: String,
    /// One of [`ITEM_KINDS`].
    pub kind: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub route: String,
}

/// Everything remembered, newest first. Deletes expired rows first. Returns
/// nothing while remembering is off or an assessment is in progress.
pub fn list(conn: &Connection, now: i64) -> Result<SearchHistory> {
    let tx = conn.unchecked_transaction()?;
    if !can_access(&tx)? {
        return Ok(SearchHistory::default());
    }
    let history = read_unexpired(&tx, now)?;
    tx.commit()?;
    Ok(history)
}

fn read_unexpired(conn: &Connection, now: i64) -> Result<SearchHistory> {
    let cutoff = now.saturating_sub(EXPIRY_MS);
    conn.execute(
        "DELETE FROM search_history WHERE used_at < ?1",
        params![cutoff],
    )?;
    read_all(conn)
}

/// Whether search history may be read or written right now: the device
/// setting is on and no assessment or interview check is in progress.
fn can_access(conn: &Connection) -> Result<bool> {
    if !SettingsStore::get(conn, keys::SEARCH_REMEMBER_RECENT) {
        return Ok(false);
    }
    match alexandria_studio::gate::require_no_assessment(conn) {
        Ok(()) => Ok(true),
        Err(alexandria_studio::Error::AssessmentActive) => Ok(false),
        Err(other) => Err(SearchHistoryError::Gate(other)),
    }
}

/// Every stored row, newest first, with no rule applied.
fn read_all(conn: &Connection) -> Result<SearchHistory> {
    let mut stmt = conn.prepare(
        "SELECT id, surface, query, used_at FROM search_history
          WHERE entry = 'search' ORDER BY used_at DESC, rowid DESC",
    )?;
    let searches = stmt
        .query_map([], |r| {
            Ok(RecentSearch {
                id: r.get(0)?,
                surface: r.get(1)?,
                query: r.get(2)?,
                used_at: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = conn.prepare(
        "SELECT id, item_kind, title, subtitle, icon, route, used_at FROM search_history
          WHERE entry = 'item' ORDER BY used_at DESC, rowid DESC",
    )?;
    let items = stmt
        .query_map([], |r| {
            Ok(RecentItem {
                item: OpenedItem {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    title: r.get(2)?,
                    subtitle: r.get(3)?,
                    icon: r.get(4)?,
                    route: r.get(5)?,
                },
                used_at: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(SearchHistory { searches, items })
}

/// Remember that the learner opened `item`, found by `query` when given.
/// A query that is too short after cleaning is skipped; the item is still
/// remembered.
pub fn record(conn: &Connection, query: Option<&str>, item: &OpenedItem, now: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    if !can_access(&tx)? {
        return Ok(());
    }
    validate_item(item)?;
    if let Some(query) = query.and_then(clean_query) {
        put_search(&tx, &uuid::Uuid::new_v4().to_string(), &query, now)?;
    }
    put_item(&tx, item, now)?;
    trim_caps(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Collapse runs of whitespace to one space and trim the ends.
fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text as stored: trimmed, inner whitespace collapsed, cut at
/// [`MAX_QUERY_CHARS`]. `None` when what is left is too short to keep.
fn clean_query(text: &str) -> Option<String> {
    let collapsed = collapse_whitespace(text);
    let cut: String = collapsed.chars().take(MAX_QUERY_CHARS).collect();
    let cut = cut.trim_end().to_string();
    (cut.chars().count() >= MIN_QUERY_CHARS).then_some(cut)
}

/// The de-duplication key: Unicode NFKC, whitespace collapsed again (NFKC
/// can turn compatibility spaces into plain ones), lower-cased.
fn query_key(query: &str) -> String {
    collapse_whitespace(&query.nfkc().collect::<String>()).to_lowercase()
}

/// Validate an opened item. Error messages are fixed codes
/// so malformed input is never echoed.
fn validate_item(item: &OpenedItem) -> Result<()> {
    if !ITEM_KINDS.contains(&item.kind.as_str()) {
        return Err(SearchHistoryError::InvalidItem("kind"));
    }
    if !item
        .id
        .split_once(':')
        .is_some_and(|(kind, id)| kind == item.kind && !id.is_empty())
    {
        return Err(SearchHistoryError::InvalidItem("id"));
    }
    if item.title.trim().is_empty() {
        return Err(SearchHistoryError::InvalidItem("title"));
    }
    if !item.route.starts_with('/')
        || item.route.starts_with("//")
        || item.route.chars().any(char::is_control)
    {
        return Err(SearchHistoryError::InvalidItem("route"));
    }
    Ok(())
}

/// Keep at most [`MAX_SEARCHES`] searches and [`MAX_ITEMS`] opened items.
fn trim_caps(conn: &Connection) -> Result<()> {
    for (entry, limit) in [("search", MAX_SEARCHES), ("item", MAX_ITEMS)] {
        conn.execute(
            "DELETE FROM search_history
              WHERE entry = ?1 AND id NOT IN (
                  SELECT id FROM search_history WHERE entry = ?1
                  ORDER BY used_at DESC, rowid DESC LIMIT ?2
              )",
            params![entry, limit as i64],
        )?;
    }
    Ok(())
}

/// Store a cleaned search, replacing any row with the same key, so a repeat
/// moves to the top.
fn put_search(conn: &Connection, id: &str, query: &str, used_at: i64) -> Result<()> {
    let key = query_key(query);
    conn.execute(
        "INSERT OR REPLACE INTO search_history (id, entry, surface, query, query_key, used_at)
         VALUES (COALESCE((SELECT id FROM search_history WHERE surface = ?2 AND query_key = ?4), ?1),
                 'search', ?2, ?3, ?4, ?5)",
        params![id, SURFACE_PALETTE, query, key, used_at],
    )?;
    Ok(())
}

/// Store an opened item, replacing any row for the same item identifier.
fn put_item(conn: &Connection, item: &OpenedItem, used_at: i64) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO search_history (id, entry, item_kind, title, subtitle, icon, route, used_at)
         VALUES (?1, 'item', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            item.id,
            item.kind,
            item.title,
            item.subtitle,
            item.icon,
            item.route,
            used_at
        ],
    )?;
    Ok(())
}

/// Forget one row: a search by its row identifier, or an opened item by its
/// item identifier.
pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM search_history WHERE id = ?1", params![id])?;
    Ok(())
}

/// Delete every stored row without reading it. Called by [`SettingsStore`]
/// when `search.remember_recent` is turned off.
pub(crate) fn wipe(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM search_history", [])?;
    Ok(())
}

/// Forget everything and return what was removed, newest first, so Undo
/// can put exactly that back through [`restore`].
pub fn clear(conn: &Connection, now: i64) -> Result<SearchHistory> {
    let tx = conn.unchecked_transaction()?;
    if !can_access(&tx)? {
        return Ok(SearchHistory::default());
    }
    let removed = read_unexpired(&tx, now)?;
    wipe(&tx)?;
    tx.commit()?;
    Ok(removed)
}

/// Put back a set that [`clear`] returned. Every rule still applies: rows
/// are cleaned and de-duplicated again (the newer row wins), expired rows
/// and rows over the caps are dropped, and nothing is stored while
/// remembering is off or an assessment is in progress.
pub fn restore(conn: &Connection, history: &SearchHistory, now: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    if !can_access(&tx)? {
        return Ok(());
    }
    let cutoff = now.saturating_sub(EXPIRY_MS);

    // Reversed so equal timestamps keep the caller's newest-first order
    // when ordered by `used_at DESC, rowid DESC`.
    for search in history.searches.iter().rev() {
        if search.used_at < cutoff || search.surface != SURFACE_PALETTE {
            continue;
        }
        let Some(cleaned) = clean_query(&search.query) else {
            continue;
        };
        let key = query_key(&cleaned);
        let existing_used_at: Option<i64> = tx
            .query_row(
                "SELECT used_at FROM search_history
                  WHERE entry = 'search' AND surface = ?1 AND query_key = ?2",
                params![SURFACE_PALETTE, key],
                |r| r.get(0),
            )
            .optional()?;
        if existing_used_at.is_some_and(|existing| existing >= search.used_at) {
            continue;
        }
        if uuid::Uuid::parse_str(&search.id).is_ok() {
            put_search(&tx, &search.id, &cleaned, search.used_at.min(now))?;
        }
    }

    for saved in history.items.iter().rev() {
        let used_at = saved.used_at.min(now);
        if used_at < cutoff {
            continue;
        }
        let item = &saved.item;
        validate_item(item)?;
        let existing_used_at: Option<i64> = tx
            .query_row(
                "SELECT used_at FROM search_history WHERE entry = 'item' AND id = ?1",
                params![item.id],
                |r| r.get(0),
            )
            .optional()?;
        if existing_used_at.is_some_and(|existing| existing >= used_at) {
            continue;
        }
        put_item(&tx, item, used_at)?;
    }

    trim_caps(&tx)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const T0: i64 = 1_780_000_000_000;

    fn test_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db
    }

    fn queries(conn: &Connection, now: i64) -> Vec<String> {
        list(conn, now)
            .unwrap()
            .searches
            .into_iter()
            .map(|s| s.query)
            .collect()
    }

    #[test]
    fn a_search_that_opened_a_result_comes_back_with_the_item() {
        let db = test_db();
        let conn = db.conn();
        let item = OpenedItem {
            id: "skill:graphs".into(),
            kind: "skill".into(),
            title: "Graph theory".into(),
            subtitle: Some("Discrete maths".into()),
            icon: None,
            route: "/skills/graphs".into(),
        };
        record(conn, Some("graph theory"), &item, T0).unwrap();

        let history = list(conn, T0 + DAY).unwrap();
        assert_eq!(queries(conn, T0 + DAY), ["graph theory"]);
        assert_eq!(history.searches[0].surface, "omni");
        assert_eq!(history.searches[0].used_at, T0);
        let wire_item = serde_json::json!({
            "id": "skill:graphs", "kind": "skill", "title": "Graph theory",
            "subtitle": "Discrete maths", "icon": null, "route": "/skills/graphs", "used_at": T0
        });
        assert_eq!(
            serde_json::to_value(&history.items).unwrap(),
            serde_json::json!([wire_item])
        );
        assert_eq!(
            serde_json::from_value::<RecentItem>(wire_item).unwrap(),
            RecentItem { item, used_at: T0 }
        );
    }

    #[test]
    fn the_same_search_typed_differently_is_one_row_moved_to_the_top() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some("Graph Theory"), &item("skill:a"), T0).unwrap();
        record(conn, Some("recursion"), &item("skill:a"), T0 + 1).unwrap();
        // Capitals, extra spacing and full-width forms all match the first.
        record(
            conn,
            Some("  graph\u{3000}  theory "),
            &item("skill:a"),
            T0 + 2,
        )
        .unwrap();
        assert_eq!(queries(conn, T0 + 3), ["graph theory", "recursion"]);
        record(conn, Some("ＧＲＡＰＨ THEORY"), &item("skill:a"), T0 + 4).unwrap();
        record(conn, Some("recursion"), &item("skill:a"), T0 + 5).unwrap();
        assert_eq!(queries(conn, T0 + 6), ["recursion", "ＧＲＡＰＨ THEORY"]);
        let history = list(conn, T0 + 6).unwrap();
        assert_eq!(history.searches[0].used_at, T0 + 5);
    }

    #[test]
    fn an_item_opened_again_moves_to_the_top_once() {
        let db = test_db();
        let conn = db.conn();
        let a = item("skill:a");
        let b = item("course:b");
        record(conn, None, &a, T0).unwrap();
        record(conn, None, &b, T0 + 1).unwrap();
        record(conn, None, &a, T0 + 2).unwrap();
        assert_eq!(item_ids(conn, T0 + 3), ["skill:a", "course:b"]);
        assert!(queries(conn, T0 + 3).is_empty());
    }

    #[test]
    fn twenty_searches_and_eight_items_are_kept_newest_first() {
        let db = test_db();
        let conn = db.conn();
        for n in 0..25 {
            let opened = item(&format!("skill:s{n}"));
            record(conn, Some(&format!("query {n}")), &opened, T0 + n).unwrap();
        }
        let kept = queries(conn, T0 + 30);
        assert_eq!(kept.len(), MAX_SEARCHES);
        assert_eq!(kept.first().unwrap(), "query 24");
        assert_eq!(kept.last().unwrap(), "query 5");
        let items = item_ids(conn, T0 + 30);
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items.first().unwrap(), "skill:s24");
        assert_eq!(items.last().unwrap(), "skill:s17");
    }

    #[test]
    fn rows_untouched_for_ninety_days_are_gone_when_the_list_is_read() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some("old search"), &item("skill:old"), T0).unwrap();
        record(conn, Some("newer search"), &item("skill:new"), T0 + DAY).unwrap();
        // Exactly 90 days is still kept; a moment later it is not.
        assert_eq!(queries(conn, T0 + 90 * DAY).len(), 2);
        assert_eq!(queries(conn, T0 + 90 * DAY + 1), ["newer search"]);
        assert_eq!(item_ids(conn, T0 + 90 * DAY + 1), ["skill:new"]);
        // Deleted, not hidden: reading at an earlier time does not bring it back.
        assert_eq!(queries(conn, T0 + 1), ["newer search"]);
    }

    #[test]
    fn text_under_two_characters_is_not_kept_and_long_text_is_cut_at_200() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some(" a "), &item("skill:a"), T0).unwrap();
        record(conn, Some("   "), &item("skill:a"), T0 + 1).unwrap();
        assert!(queries(conn, T0 + 2).is_empty());
        // The item opened from a too-short search is still remembered.
        assert_eq!(item_ids(conn, T0 + 2), ["skill:a"]);

        record(conn, Some("ab"), &item("skill:a"), T0 + 3).unwrap();
        let long = format!("{} tail", "x".repeat(MAX_QUERY_CHARS));
        record(conn, Some(&long), &item("skill:a"), T0 + 4).unwrap();
        let kept = queries(conn, T0 + 5);
        assert_eq!(kept[0], "x".repeat(MAX_QUERY_CHARS));
        assert_eq!(kept[1], "ab");
        // Characters, not bytes: 200 Devanagari letters are kept whole.
        let hindi = "क".repeat(MAX_QUERY_CHARS + 5);
        record(conn, Some(&hindi), &item("skill:a"), T0 + 6).unwrap();
        assert_eq!(queries(conn, T0 + 7)[0].chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn delete_forgets_one_row_of_either_kind() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some("graphs"), &item("skill:g"), T0).unwrap();
        record(conn, Some("sorting"), &item("course:s"), T0 + 1).unwrap();
        let history = list(conn, T0 + 2).unwrap();
        let sorting = &history.searches[0];
        assert_eq!(sorting.query, "sorting");

        delete(conn, &sorting.id).unwrap();
        delete(conn, "skill:g").unwrap();
        assert_eq!(queries(conn, T0 + 2), ["graphs"]);
        assert_eq!(item_ids(conn, T0 + 2), ["course:s"]);
        // Deleting something already gone is not an error.
        delete(conn, "skill:g").unwrap();
    }

    #[test]
    fn clear_returns_the_rows_and_restore_puts_exactly_them_back() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some("graphs"), &item("skill:g"), T0).unwrap();
        record(conn, Some("sorting"), &item("course:s"), T0 + 1).unwrap();
        let before = list(conn, T0 + 2).unwrap();

        let cleared = clear(conn, T0 + 2).unwrap();
        assert_eq!(cleared, before);
        assert_eq!(list(conn, T0 + 2).unwrap(), SearchHistory::default());

        restore(conn, &cleared, T0 + 3).unwrap();
        assert_eq!(list(conn, T0 + 3).unwrap(), before);
    }

    #[test]
    fn restore_obeys_the_rules() {
        let db = test_db();
        let conn = db.conn();
        record(conn, Some("graphs"), &item("skill:g"), T0).unwrap();
        let cleared = clear(conn, T0 + 2).unwrap();
        // Searched again after clearing: the newer row wins over the restored one.
        record(conn, Some("GRAPHS"), &item("skill:g"), T0 + 10).unwrap();
        // A forged set: too-short text, an expired row, a malformed item.
        let mut forged = cleared.clone();
        forged.searches.push(RecentSearch {
            id: "short".into(),
            surface: SURFACE_PALETTE.into(),
            query: "x".into(),
            used_at: T0,
        });
        forged.searches.push(RecentSearch {
            id: "expired".into(),
            surface: SURFACE_PALETTE.into(),
            query: "ancient".into(),
            used_at: T0 - 91 * DAY,
        });
        restore(conn, &forged, T0 + 11).unwrap();
        let history = list(conn, T0 + 11).unwrap();
        assert_eq!(queries(conn, T0 + 11), ["GRAPHS"]);
        assert_eq!(history.searches[0].used_at, T0 + 10);
        assert_eq!(item_ids(conn, T0 + 11), ["skill:g"]);

        let mut bad = SearchHistory::default();
        let mut wrong = cleared.items[0].clone();
        wrong.item.kind = "dao".into();
        bad.items.push(wrong);
        assert!(matches!(
            restore(conn, &bad, T0 + 12),
            Err(SearchHistoryError::InvalidItem(_))
        ));
    }

    #[test]
    fn a_malformed_item_is_refused_without_echoing_it() {
        let db = test_db();
        let conn = db.conn();
        let mut wrong = item("skill:x");
        wrong.kind = "secret-kind".into();
        let err = record(conn, Some("private words"), &wrong, T0).unwrap_err();
        assert!(!err.to_string().contains("secret-kind"));
        assert!(!err.to_string().contains("private words"));
        let mut no_route = item("skill:x");
        no_route.route = "https://elsewhere.example".into();
        assert!(record(conn, None, &no_route, T0).is_err());
        let mut no_title = item("skill:x");
        no_title.title = "   ".into();
        assert!(record(conn, None, &no_title, T0).is_err());
        // Nothing of a refused record is kept, not even its search.
        assert_eq!(list(conn, T0).unwrap(), SearchHistory::default());
    }

    #[test]
    fn switching_off_erases_both_kinds_and_blocks_record_and_undo() {
        let db = test_db();
        let conn = db.conn();
        let opened = item("skill:g");
        record(conn, Some("graphs"), &opened, T0).unwrap();
        let saved = list(conn, T0).unwrap();
        SettingsStore::set_raw(conn, keys::SEARCH_REMEMBER_RECENT.key, "false").unwrap();
        record(conn, Some("sorting"), &opened, T0 + 1).unwrap();
        restore(conn, &saved, T0 + 2).unwrap();
        assert_eq!(list(conn, T0 + 3).unwrap(), SearchHistory::default());
        SettingsStore::set_raw(conn, keys::SEARCH_REMEMBER_RECENT.key, "true").unwrap();
        assert_eq!(list(conn, T0 + 4).unwrap(), SearchHistory::default());
    }

    #[test]
    fn assessment_hides_history_and_blocks_record_clear_and_undo_until_it_ends() {
        let db = test_db();
        let conn = db.conn();
        let opened = item("skill:g");
        record(conn, Some("cleared"), &opened, T0).unwrap();
        let saved = clear(conn, T0).unwrap();
        record(conn, Some("before attempt"), &opened, T0 + 1).unwrap();
        let before = list(conn, T0 + 1).unwrap();
        conn.execute("INSERT INTO integrity_sessions(id) VALUES ('attempt')", [])
            .unwrap();
        assert_eq!(list(conn, T0 + 2).unwrap(), SearchHistory::default());
        assert!(SettingsStore::set_raw(conn, keys::SEARCH_REMEMBER_RECENT.key, "false").is_err());
        assert!(SettingsStore::get(conn, keys::SEARCH_REMEMBER_RECENT));
        record(conn, Some("during attempt"), &item("course:s"), T0 + 3).unwrap();
        assert_eq!(clear(conn, T0 + 3).unwrap(), SearchHistory::default());
        restore(conn, &saved, T0 + 4).unwrap();
        conn.execute(
            "UPDATE integrity_sessions SET ended_at = datetime('now')",
            [],
        )
        .unwrap();
        assert_eq!(list(conn, T0 + 5).unwrap(), before);
    }

    #[test]
    fn history_is_outside_both_replication_allowlists() {
        assert!(!crate::domain::sync::SYNCABLE_TABLES.contains(&"search_history"));
        assert!(!crate::p2p::guardian::GUARDIAN_SYNC_TABLES.contains(&"search_history"));
    }

    fn item(id: &str) -> OpenedItem {
        let (kind, rest) = id.split_once(':').unwrap();
        OpenedItem {
            id: id.into(),
            kind: kind.into(),
            title: format!("Title {rest}"),
            subtitle: None,
            icon: None,
            route: format!("/{kind}s/{rest}"),
        }
    }

    fn item_ids(conn: &Connection, now: i64) -> Vec<String> {
        list(conn, now)
            .unwrap()
            .items
            .into_iter()
            .map(|i| i.item.id)
            .collect()
    }
}
