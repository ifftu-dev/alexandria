//! How two devices' copies of one note become one.
//!
//! The text carries a count of edits per device ([`Versions`]), so a newer
//! text is told apart from two texts written at the same time. A newer text
//! replaces an older one. Of two texts written at the same time, the later
//! one stays on the note and the other becomes a note of its own. Where the
//! note is kept (course, pin, Trash) follows the later change.
//!
//! [`merge`] gives the same answer on both devices, whichever copy arrives
//! first and however often.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::crypto::hash::entity_id;

/// Edits to a note's text, counted per device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Versions(BTreeMap<String, u64>);

impl Versions {
    /// The text after one more edit on `device`.
    pub fn bump(&mut self, device: &str) {
        *self.0.entry(device.to_string()).or_default() += 1;
    }

    /// Whether this text was written knowing everything in `other`.
    fn includes(&self, other: &Self) -> bool {
        other
            .0
            .iter()
            .all(|(device, n)| self.0.get(device).is_some_and(|mine| mine >= n))
    }

    fn join(&self, other: &Self) -> Self {
        let mut joined = self.0.clone();
        for (device, n) in &other.0 {
            let mine = joined.entry(device.clone()).or_default();
            *mine = (*mine).max(*n);
        }
        Self(joined)
    }
}

/// What the learner wrote.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Text {
    /// First, so that comparing two texts compares their times first.
    pub updated_at: String,
    pub title: Option<String>,
    pub body: String,
}

/// Where the note is kept. The later `filed_at` wins as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub filed_at: String,
    pub course_id: Option<String>,
    pub pinned: bool,
    /// The note this one was split from, until the learner has compared them.
    pub conflict_of: Option<String>,
    pub trash: Option<Trash>,
}

/// A note the learner threw away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trash {
    pub at: String,
    /// The text that was thrown away.
    pub seen: Versions,
    /// The text is gone for good; the row stays so the deletion syncs.
    pub purged: bool,
}

/// Where the note was written. Never changes, except that purging clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub origin: Option<String>,
    pub course_id: Option<String>,
    pub course_title: Option<String>,
    pub element_id: Option<String>,
    pub element_title: Option<String>,
    pub anchor_kind: String,
    pub anchor_label: Option<String>,
    pub anchor_subscreen: Option<String>,
    pub video_timestamp_seconds: Option<i64>,
    pub quote: Option<String>,
}

/// One stored note, and its form on the wire between paired devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub created_at: String,
    pub text: Text,
    pub versions: Versions,
    pub shelf: Shelf,
    pub source: Source,
}

impl Row {
    pub fn purged(&self) -> bool {
        self.shelf.trash.as_ref().is_some_and(|t| t.purged)
    }

    /// Clears everything the learner wrote or chose to quote.
    pub fn purge(&mut self, at: String) {
        if let Some(trash) = &mut self.shelf.trash {
            trash.purged = true;
            self.shelf.filed_at = at;
            self.clear();
        }
    }

    fn clear(&mut self) {
        self.text = Text {
            updated_at: String::new(),
            title: None,
            body: String::new(),
        };
        self.source = Source {
            anchor_kind: "course".into(),
            ..Source::default()
        };
        self.shelf.course_id = None;
        self.shelf.conflict_of = None;
        self.shelf.pinned = false;
    }
}

/// A key that orders shelves the same way on every device.
fn shelf_key(shelf: &Shelf) -> (&str, String) {
    (
        &shelf.filed_at,
        serde_json::to_string(shelf).unwrap_or_default(),
    )
}

/// Merges the two copies of a note. The second value is the text that was
/// written at the same time as the one kept, as a note of its own.
pub fn merge(a: &Row, b: &Row) -> (Row, Option<Row>) {
    let (text_from, lost) = match (a.purged(), b.purged()) {
        (true, false) => (b, None),
        (false, true) => (a, None),
        _ if a.text.title == b.text.title && a.text.body == b.text.body => {
            (if a.text >= b.text { a } else { b }, None)
        }
        _ => match (
            a.versions.includes(&b.versions),
            b.versions.includes(&a.versions),
        ) {
            (true, false) => (a, None),
            (false, true) => (b, None),
            _ if a.text > b.text => (a, Some(b)),
            _ => (b, Some(a)),
        },
    };
    let shelf_from = if shelf_key(&a.shelf) >= shelf_key(&b.shelf) {
        a
    } else {
        b
    };
    let mut kept = Row {
        id: a.id.clone(),
        created_at: a.created_at.clone().min(b.created_at.clone()),
        text: text_from.text.clone(),
        versions: a.versions.join(&b.versions),
        shelf: shelf_from.shelf.clone(),
        source: text_from.source.clone(),
    };
    // An edit the learner had not seen when they threw the note away brings
    // it back, even after the note was deleted for good.
    if let Some(trash) = &kept.shelf.trash {
        if !trash.seen.includes(&kept.versions) {
            kept.shelf.trash = None;
        } else if trash.purged {
            kept.clear();
        }
    }
    let copy = lost.map(|other| split(&kept, other));
    (kept, copy)
}

/// The losing text as a note of its own. Every device derives the same one.
pub(super) fn split(kept: &Row, other: &Row) -> Row {
    let id = entity_id(&[
        "note-conflict",
        &kept.id,
        &other.text.updated_at,
        other.text.title.as_deref().unwrap_or_default(),
        &other.text.body,
    ]);
    let mut versions = Versions::default();
    versions.bump("conflict");
    Row {
        id,
        created_at: other.text.updated_at.clone(),
        text: other.text.clone(),
        versions,
        shelf: Shelf {
            filed_at: other.text.updated_at.clone(),
            course_id: kept.shelf.course_id.clone(),
            pinned: false,
            conflict_of: Some(kept.id.clone()),
            trash: None,
        },
        source: kept.source.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(body: &str, at: &str) -> Row {
        let mut versions = Versions::default();
        versions.bump("mac");
        Row {
            id: "n".into(),
            created_at: "1".into(),
            text: Text {
                updated_at: at.into(),
                title: None,
                body: body.into(),
            },
            versions,
            shelf: Shelf {
                filed_at: "1".into(),
                course_id: Some("sorting".into()),
                pinned: false,
                conflict_of: None,
                trash: None,
            },
            source: Source {
                course_id: Some("sorting".into()),
                anchor_kind: "course".into(),
                ..Source::default()
            },
        }
    }

    fn edit(row: &Row, device: &str, body: &str, at: &str) -> Row {
        let mut next = row.clone();
        next.versions.bump(device);
        next.text.body = body.into();
        next.text.updated_at = at.into();
        next
    }

    fn trash(row: &Row, at: &str) -> Row {
        let mut next = row.clone();
        next.shelf.trash = Some(Trash {
            at: at.into(),
            seen: row.versions.clone(),
            purged: false,
        });
        next.shelf.filed_at = at.into();
        next
    }

    fn purge(row: &Row, at: &str) -> Row {
        let mut next = trash(row, at);
        next.purge(at.into());
        next
    }

    #[test]
    fn a_newer_edit_replaces_the_text_it_was_made_from() {
        let first = note("draft", "1");
        // The phone's clock is behind; its edit still follows the Mac's.
        let phone = edit(&first, "phone", "better", "0");
        let (kept, copy) = merge(&first, &phone);
        assert_eq!(kept.text.body, "better");
        assert!(copy.is_none());
    }

    #[test]
    fn edits_made_apart_keep_both_texts() {
        let first = note("draft", "1");
        let mac = edit(&first, "mac", "from the Mac", "3");
        let phone = edit(&first, "phone", "from the phone", "2");
        let (kept, copy) = merge(&mac, &phone);
        let copy = copy.unwrap();
        assert_eq!(kept.text.body, "from the Mac");
        assert_eq!(copy.text.body, "from the phone");
        assert_eq!(copy.shelf.conflict_of.as_deref(), Some("n"));
        // The phone then takes the merged note without splitting it again.
        assert_eq!(merge(&phone, &kept), (kept.clone(), None));
        // So does a third device that still has the phone's text.
        assert_eq!(merge(&kept, &phone), (kept, None));
    }

    #[test]
    fn the_same_edit_made_twice_is_one_text() {
        let first = note("draft", "1");
        let (kept, copy) = merge(
            &edit(&first, "mac", "same", "2"),
            &edit(&first, "phone", "same", "3"),
        );
        assert_eq!(kept.text.body, "same");
        assert!(copy.is_none());
    }

    #[test]
    fn pinning_on_one_device_keeps_an_edit_on_the_other() {
        let first = note("draft", "1");
        let mut pinned = first.clone();
        pinned.shelf.pinned = true;
        pinned.shelf.filed_at = "5".into();
        let (kept, copy) = merge(&pinned, &edit(&first, "phone", "edited", "2"));
        assert!(kept.shelf.pinned && copy.is_none());
        assert_eq!(kept.text.body, "edited");
    }

    #[test]
    fn an_edit_made_elsewhere_survives_trash_and_deletion() {
        let first = note("draft", "1");
        let phone = edit(&first, "phone", "keep me", "2");
        for gone in [trash(&first, "3"), purge(&first, "3")] {
            let (kept, copy) = merge(&gone, &phone);
            assert_eq!(kept.text.body, "keep me");
            assert!(kept.shelf.trash.is_none() && copy.is_none());
        }
    }

    #[test]
    fn deleting_for_good_removes_the_text_everywhere() {
        let first = note("draft", "1");
        let (kept, copy) = merge(&first, &purge(&first, "3"));
        assert!(kept.purged() && kept.text.body.is_empty() && copy.is_none());
        assert_eq!(kept.source.course_id, None);
    }

    /// Every pair of a small set of histories merges to the same note in
    /// either order, and merging again changes nothing.
    #[test]
    fn devices_agree_whatever_the_order() {
        let first = note("draft", "1");
        let mac = edit(&first, "mac", "mac", "4");
        let phone = edit(&first, "phone", "phone", "4");
        let states = [
            first.clone(),
            mac.clone(),
            phone.clone(),
            edit(&phone, "phone", "phone twice", "3"),
            edit(&mac, "phone", "after the mac", "2"),
            trash(&first, "3"),
            trash(&mac, "5"),
            purge(&first, "4"),
            purge(&phone, "6"),
        ];
        for a in &states {
            for b in &states {
                let (ab, ab_copy) = merge(a, b);
                let (ba, ba_copy) = merge(b, a);
                assert_eq!((&ab, &ab_copy), (&ba, &ba_copy));
                assert_eq!(merge(&ab, a), (ab.clone(), None), "{a:?} {b:?}");
                assert_eq!(merge(&ab, b), (ab.clone(), None), "{a:?} {b:?}");
                for c in &states {
                    let left = merge(&ab, c).0;
                    let right = merge(a, &merge(b, c).0).0;
                    assert_eq!(left.versions, right.versions);
                }
            }
        }
    }
}
