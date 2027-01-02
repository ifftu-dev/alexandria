use super::*;
use crate::ai_chat::store::SourceRef;
use crate::ai_chat::turn::fixtures::{add_bank_item, attempt, BANK_ITEM};
use crate::p2p::sync::{apply_sync_payload, build_sync_payload};

const NOW: &str = "2026-10-24T12:00:00Z";

fn db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    for (_, _, sql) in crate::db::schema::MIGRATIONS {
        conn.execute_batch(sql).unwrap();
    }
    conn.execute_batch(
        "INSERT INTO courses(id, title, author_address, status)
              VALUES ('course', 'Probability', 'author', 'published');
         INSERT INTO course_chapters(id, course_id, title, position)
              VALUES ('ch', 'course', 'Chapter 2', 0);
         INSERT INTO course_elements(id, chapter_id, title, element_type, content_inline, position)
              VALUES ('lesson', 'ch', 'Conditional probability', 'text', 'P(A|B)', 0);",
    )
    .unwrap();
    conn
}

fn enrol(conn: &Connection) {
    conn.execute_batch("INSERT INTO enrollments(id, course_id) VALUES ('en', 'course');")
        .unwrap();
}

fn write(conn: &Connection, body: &str) -> Note {
    create(
        conn,
        &CreateNoteRequest {
            body: body.into(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn at_lesson(body: &str) -> CreateNoteRequest {
    CreateNoteRequest {
        source_course_id: Some("course".into()),
        element_id: Some("lesson".into()),
        body: body.into(),
        ..Default::default()
    }
}

fn headings(conn: &Connection, req: NotesRequest) -> Vec<String> {
    let page = page(conn, &req).unwrap();
    page.notes.into_iter().map(|n| n.heading).collect()
}

fn search(conn: &Connection, query: &str) -> Vec<NoteSummary> {
    let req = NotesRequest {
        query: query.into(),
        ..Default::default()
    };
    page(conn, &req).unwrap().notes
}

fn exchange(a: &Connection, b: &Connection) {
    let sent = build_sync_payload(a).unwrap();
    apply_sync_payload(b, &sent).unwrap();
    let answer = build_sync_payload(b).unwrap();
    apply_sync_payload(a, &answer).unwrap();
}

#[test]
fn a_note_needs_no_course_and_enrols_in_nothing() {
    let conn = db();
    let loose = write(&conn, "# Try three cards\nWith two matching values.");
    assert_eq!(loose.summary.heading, "Try three cards");
    assert_eq!(loose.summary.title, None);
    assert_eq!(loose.summary.course_id, None);

    // Written in a course the learner only looks at: Inbox, with the lesson.
    let looked = create(&conn, &at_lesson("Bayes updates a prior.")).unwrap();
    assert_eq!(looked.summary.course_id, None);
    assert_eq!(looked.summary.source_course_id.as_deref(), Some("course"));
    assert_eq!(looked.summary.anchor_kind, "element");
    let enrolled: i64 = conn
        .query_row("SELECT COUNT(*) FROM enrollments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(enrolled, 0);

    enrol(&conn);
    let taken = create(&conn, &at_lesson("Now in the course.")).unwrap();
    assert_eq!(taken.summary.course_id.as_deref(), Some("course"));
    assert_eq!(for_course(&conn, "course").unwrap().len(), 2);
}

#[test]
fn a_note_outlives_its_course() {
    let conn = db();
    enrol(&conn);
    create(&conn, &at_lesson("Keep me.")).unwrap();
    conn.execute_batch("DELETE FROM enrollments; DELETE FROM courses WHERE id = 'course';")
        .unwrap();
    let inbox = page(
        &conn,
        &NotesRequest {
            filter: NoteFilter::Inbox,
            ..Default::default()
        },
    )
    .unwrap();
    let note = &inbox.notes[0];
    assert_eq!(note.source_course_title.as_deref(), Some("Probability"));
    assert_eq!(
        note.element_title.as_deref(),
        Some("Conditional probability")
    );
}

#[test]
fn the_notebook_is_read_a_page_at_a_time() {
    let conn = db();
    for n in 0..PAGE + 5 {
        write(&conn, &format!("note {n:03}"));
    }
    // Everything saved within the same millisecond still pages in full.
    conn.execute(
        "UPDATE notes SET updated_at = '2027-01-01T00:00:00.000Z'",
        [],
    )
    .unwrap();
    let last = search(&conn, "007").remove(0);
    pin(&conn, &last.id, true).unwrap();
    for order in [NoteOrder::Recent, NoteOrder::Title] {
        let mut req = NotesRequest {
            order,
            ..Default::default()
        };
        let first = page(&conn, &req).unwrap();
        assert_eq!(first.notes.len(), PAGE);
        if order == NoteOrder::Recent {
            assert_eq!(first.notes[0].heading, "note 007");
        }
        req.cursor = first.next_cursor;
        let second = page(&conn, &req).unwrap();
        assert!(second.next_cursor.is_none());
        let mut seen: Vec<_> = first.notes.into_iter().chain(second.notes).collect();
        if order == NoteOrder::Title {
            assert!(seen.is_sorted_by_key(|n| n.heading.clone()));
        }
        seen.sort_by(|a, b| a.id.cmp(&b.id));
        seen.dedup_by(|a, b| a.id == b.id);
        assert_eq!(seen.len(), PAGE + 5);
    }
}

#[test]
fn search_finds_words_in_every_language() {
    let conn = db();
    for (body, query) in [
        ("A queue visits each layer", "visit"),
        ("हिन्दी में लिखी हुई टिप्पणी", "हिन्दी"),
        ("বাংলা ভাষায় একটি নোট", "ভাষা"),
        ("తెలుగులో ఒక గమనిక", "తెలుగు"),
        ("هذه ملاحظة عن الترتيب", "ملاحظة"),
        ("یہ ترتیب کے بارے میں ہے", "بارے"),
        ("归并排序是稳定的排序算法", "稳定"),
        ("La más rápida de todas", "mas"),
        ("Une idée sur le tri", "idée"),
    ] {
        let note = write(&conn, body);
        let hits = search(&conn, query);
        assert_eq!(hits.len(), 1, "{query}");
        assert_eq!(hits[0].id, note.summary.id, "{query}");
    }
    // Words in another order, and a word that is not there.
    assert_eq!(search(&conn, "layer queue").len(), 1);
    assert!(search(&conn, "layer missing").is_empty());
    assert!(search(&conn, "\" * ( OR").is_empty());
    assert!(search(&conn, "稳定")
        .remove(0)
        .preview
        .contains("\u{2}稳定\u{3}"));
    // The heading counts for more than the text.
    write(&conn, "Other\nA word about heaps.");
    write(&conn, "Heaps\nA tree kept in an array.");
    assert_eq!(search(&conn, "heaps")[0].heading, "Heaps");
}

#[test]
fn an_edited_note_is_found_by_its_new_words_only() {
    let conn = db();
    let note = write(&conn, "first words");
    update(&conn, &note.summary.id, None, "other text", None).unwrap();
    assert!(search(&conn, "first").is_empty());
    assert_eq!(search(&conn, "other").len(), 1);
}

#[test]
fn trash_keeps_a_note_for_thirty_days() {
    let conn = db();
    let note = write(&conn, "Bayes rule");
    let id = note.summary.id.as_str();
    trash(&conn, id).unwrap();
    assert!(headings(&conn, NotesRequest::default()).is_empty());
    assert_eq!(overview(&conn).unwrap().trash, 1);
    assert!(update(&conn, id, None, "changed", None).is_err());
    assert_eq!(restore(&conn, id).unwrap().body, "Bayes rule");

    trash(&conn, id).unwrap();
    conn.execute(
        "UPDATE notes SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-31 days')",
        [],
    )
    .unwrap();
    assert_eq!(overview(&conn).unwrap().trash, 0);
    assert!(get(&conn, id).is_err());
    let (body, searchable): (String, i64) = conn
        .query_row(
            "SELECT body, (SELECT COUNT(*) FROM notes_search) FROM notes",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((body.as_str(), searchable), ("", 0), "the text is gone");
}

#[test]
fn a_note_taken_out_of_trash_elsewhere_outlives_the_thirty_days() {
    let (mac, phone) = (db(), db());
    let id = write(&mac, "keep me").summary.id;
    trash(&mac, &id).unwrap();
    exchange(&mac, &phone);
    for conn in [&mac, &phone] {
        conn.execute_batch(
            "UPDATE notes SET trashed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-31 days'),
                              filed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-31 days');",
        )
        .unwrap();
    }
    // Restored before the thirty days were up, while the Mac was away.
    restore(&phone, &id).unwrap();
    phone
        .execute_batch(
            "UPDATE notes SET filed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-10 days');",
        )
        .unwrap();
    assert_eq!(purge_expired(&mac).unwrap(), 1);
    exchange(&mac, &phone);
    for conn in [&mac, &phone] {
        assert_eq!(get(conn, &id).unwrap().body, "keep me");
    }
}

#[test]
fn typing_in_a_note_deleted_elsewhere_brings_it_back() {
    for forever in [false, true] {
        let (mac, phone) = (db(), db());
        let opened = write(&mac, "draft").summary;
        exchange(&mac, &phone);
        trash(&phone, &opened.id).unwrap();
        if forever {
            delete_forever(&phone, None).unwrap();
        }
        exchange(&mac, &phone);
        let base = Some(opened.updated_at.as_str());
        update(&mac, &opened.id, None, "still typing", base).unwrap();
        exchange(&mac, &phone);
        for conn in [&mac, &phone] {
            assert_eq!(get(conn, &opened.id).unwrap().body, "still typing");
            assert_eq!(overview(conn).unwrap().all, 1, "{forever}");
        }
    }
}

#[test]
fn a_deleted_note_goes_from_every_device() {
    let (mac, phone) = (db(), db());
    let id = write(&mac, "private").summary.id;
    exchange(&mac, &phone);
    assert_eq!(get(&phone, &id).unwrap().body, "private");
    trash(&mac, &id).unwrap();
    exchange(&mac, &phone);
    assert_eq!(overview(&phone).unwrap().trash, 1);
    delete_forever(&mac, Some(&id)).unwrap();
    exchange(&phone, &mac);
    for conn in [&mac, &phone] {
        assert!(get(conn, &id).is_err());
    }
    let kept: i64 = phone
        .query_row(
            "SELECT COUNT(*) FROM notes WHERE body != '' OR title IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 0);
}

#[test]
fn edits_on_two_devices_are_both_kept_until_the_learner_chooses() {
    for choice in [
        ConflictChoice::KeepBoth,
        ConflictChoice::KeepNote,
        ConflictChoice::KeepOther,
    ] {
        let (mac, phone) = (db(), db());
        let id = write(&mac, "draft").summary.id;
        exchange(&mac, &phone);
        update(&mac, &id, None, "from the Mac", None).unwrap();
        update(&phone, &id, None, "from the phone", None).unwrap();
        exchange(&mac, &phone);
        exchange(&phone, &mac);
        let bodies = |conn: &Connection| {
            let mut all: Vec<_> = select(conn, "n.trashed_at IS NULL", &[])
                .unwrap()
                .into_iter()
                .map(|n| n.body)
                .collect();
            all.sort();
            all
        };
        assert_eq!(bodies(&mac), ["from the Mac", "from the phone"]);
        assert_eq!(bodies(&mac), bodies(&phone));

        let other = select(&mac, "n.conflict_of IS NOT NULL", &[])
            .unwrap()
            .remove(0);
        let kept = get(&mac, &id).unwrap().body;
        resolve(&mac, &other.summary.id, choice).unwrap();
        exchange(&mac, &phone);
        let mut expected = match choice {
            ConflictChoice::KeepBoth => vec![kept, other.body],
            ConflictChoice::KeepNote => vec![kept],
            ConflictChoice::KeepOther => vec![other.body],
        };
        expected.sort();
        for conn in [&mac, &phone] {
            assert_eq!(bodies(conn), expected);
            // The text not chosen is in Trash, never gone.
            let thrown = select(conn, "n.trashed_at IS NOT NULL", &[]).unwrap();
            let thrown: Vec<_> = thrown.iter().map(|n| n.body.as_str()).collect();
            match choice {
                ConflictChoice::KeepBoth => assert!(thrown.is_empty()),
                ConflictChoice::KeepNote => assert_eq!(thrown, ["from the Mac"]),
                ConflictChoice::KeepOther => assert_eq!(thrown, ["from the phone"]),
            }
            assert!(select(
                conn,
                "n.trashed_at IS NULL AND n.conflict_of IS NOT NULL",
                &[]
            )
            .unwrap()
            .is_empty());
        }
    }
}

#[test]
fn an_open_editor_never_writes_over_what_arrived_meanwhile() {
    let (mac, phone) = (db(), db());
    let opened = write(&mac, "draft").summary;
    exchange(&mac, &phone);
    update(&phone, &opened.id, None, "from the phone", None).unwrap();
    exchange(&mac, &phone);
    let base = Some(opened.updated_at.as_str());
    let saved = update(&mac, &opened.id, None, "typed on the Mac", base).unwrap();
    assert_eq!(saved.body, "typed on the Mac");
    let other = select(&mac, "n.conflict_of = ?1", &[&opened.id]).unwrap();
    assert_eq!(other[0].body, "from the phone");
    // The next save starts from this one and splits nothing.
    let base = saved.summary.updated_at;
    update(&mac, &opened.id, None, "typed more", Some(&base)).unwrap();
    assert_eq!(overview(&mac).unwrap().all, 2);
}

#[test]
fn syncing_again_changes_nothing() {
    let (mac, phone) = (db(), db());
    write(&mac, "one");
    exchange(&mac, &phone);
    let sent = build_sync_payload(&mac).unwrap();
    assert_eq!(apply_sync_payload(&phone, &sent).unwrap().rows, 0);
}

#[test]
fn one_unreadable_note_does_not_stop_the_rest() {
    let (mac, phone) = (db(), db());
    write(&mac, "one");
    write(&mac, "two");
    let mut rows = sync_rows(&mac).unwrap();
    rows[0].data = Some(serde_json::json!({ "id": rows[0].row_id, "text": 3 }));
    assert_eq!(apply_sync_rows(&phone, &rows).unwrap(), 1);
}

#[test]
fn exported_notes_have_names_every_system_accepts() {
    let conn = db();
    enrol(&conn);
    let mut req = at_lesson("Take the left item first.");
    req.title = Some("What/if: ties?".into());
    req.video_timestamp_seconds = Some(252);
    let first = create(&conn, &req).unwrap();
    req.title = Some("what if ties".into());
    create(&conn, &req).unwrap();
    write(&conn, "con");
    let files = export::files(&conn, None).unwrap();
    let mut paths: Vec<_> = files.iter().map(|f| f.path.to_lowercase()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "con note.md",
            "probability/what if ties 2.md",
            "probability/what if ties.md"
        ]
    );
    let one = export(&conn, Some(&first.summary.id)).unwrap();
    assert_eq!(one.name, "What if ties.md");
    assert_eq!(
        String::from_utf8(one.bytes).unwrap(),
        "# What/if: ties?\n\n*Probability · Conditional probability · 04:12*\n\nTake the left item first.\n"
    );
    let all = export(&conn, None).unwrap();
    let zip = zip::ZipArchive::new(std::io::Cursor::new(all.bytes)).unwrap();
    assert_eq!(zip.len(), 3);
}

fn chat_note(conn: &Connection, id: &str, sources: &[SourceRef]) {
    chat_store::create_thread(conn, "t", Some("c1"), None, NOW).ok();
    let body = serde_json::to_string(&artifact::Body::Note {
        text: "Bayes: update a prior with evidence.".into(),
    })
    .unwrap();
    conn.execute(
        "INSERT INTO chat_artifacts (id, kind, status, title, body_json, sources_json, created_at, updated_at)
         VALUES (?1, 'note', 'saved', 'Bayes rule', ?2, ?3, ?4, ?4)",
        params![id, body, serde_json::to_string(sources).unwrap(), NOW],
    )
    .unwrap();
}

#[test]
fn a_chat_note_is_kept_once_with_or_without_a_lesson() {
    let conn = db();
    enrol(&conn);
    let lesson = SourceRef {
        id: "S1".into(),
        kind: "lesson".into(),
        label: "Conditional probability".into(),
        course_id: "course".into(),
        element_id: "lesson".into(),
    };
    chat_note(&conn, "cited", &[lesson]);
    let saved = save_from_chat(&conn, "cited").unwrap();
    assert_eq!(saved.summary.element_id.as_deref(), Some("lesson"));
    assert_eq!(saved.summary.course_id.as_deref(), Some("course"));
    assert_eq!(saved.summary.title.as_deref(), Some("Bayes rule"));
    assert_eq!(saved.summary.origin.as_deref(), Some("chat"));
    assert_eq!(save_from_chat(&conn, "cited").unwrap(), saved);

    chat_note(&conn, "uncited", &[]);
    assert_eq!(
        save_from_chat(&conn, "uncited").unwrap().summary.course_id,
        None
    );

    conn.execute("UPDATE chat_artifacts SET status = 'proposed'", [])
        .unwrap();
    assert!(save_from_chat(&conn, "uncited").is_err());
    assert!(save_from_chat(&conn, "missing").is_err());
}

#[test]
fn chat_sees_a_note_with_where_it_was_written() {
    let conn = db();
    let mut req = at_lesson("Multiply along branches.");
    req.title = Some("Tree diagram tip".into());
    req.anchor_label = Some("Worked Example".into());
    req.video_timestamp_seconds = Some(142);
    let note = create(&conn, &req).unwrap();
    let (text, truncated) = render_note_for_chat(&conn, &note.summary.id, 10_000)
        .unwrap()
        .unwrap();
    assert!(!truncated);
    for part in ["Tree diagram tip", "Probability", "02:22", "Worked Example"] {
        assert!(text.contains(part), "{part}");
    }
    write(&conn, "A loose thought.");
    let (notebook, _) = render_notebook_for_chat(&conn, "course", 10_000).unwrap();
    assert!(notebook.contains("Tree diagram tip") && !notebook.contains("A loose thought."));
}

#[test]
fn a_note_never_holds_an_assessment_item() {
    let conn = crate::ai_chat::turn::fixtures::db();
    add_bank_item(&conn);
    let note = write(&conn, "Update a prior.");
    let mut quoted = at_lesson("My own words.");
    quoted.quote = Some(BANK_ITEM.into());
    for err in [
        create(&conn, &quoted).unwrap_err(),
        create(&conn, &at_lesson(BANK_ITEM)).unwrap_err(),
        insert(&conn, None, "Q", BANK_ITEM).unwrap_err(),
        update(&conn, &note.summary.id, None, BANK_ITEM, None).unwrap_err(),
        update(&conn, &note.summary.id, Some(BANK_ITEM), "text", None).unwrap_err(),
    ] {
        assert!(err.starts_with("assessment_item"), "{err}");
    }
}

#[test]
fn notes_are_closed_during_an_assessment() {
    let conn = db();
    let id = write(&conn, "Update a prior.").summary.id;
    let id = id.as_str();
    attempt(&conn, "attempt");
    for err in [
        page(&conn, &NotesRequest::default()).unwrap_err(),
        overview(&conn).unwrap_err(),
        for_course(&conn, "course").unwrap_err(),
        get(&conn, id).unwrap_err(),
        create(&conn, &at_lesson("x")).unwrap_err(),
        update(&conn, id, None, "x", None).unwrap_err(),
        insert(&conn, None, "t", "x").unwrap_err(),
        file(&conn, id, None).unwrap_err(),
        pin(&conn, id, true).unwrap_err(),
        trash(&conn, id).unwrap_err(),
        restore(&conn, id).unwrap_err(),
        delete_forever(&conn, None).unwrap_err(),
        resolve(&conn, id, ConflictChoice::KeepBoth).unwrap_err(),
        export(&conn, None).unwrap_err(),
    ] {
        assert!(err.starts_with("assessment_active"), "{err}");
    }
}
