//! IPC commands for a video lesson's captions.
//!
//! The draft names one WebVTT file for each language. Files are read and
//! rewritten by `alexandria_studio::captions`, so the page only ever gets
//! times and plain text.

use alexandria_studio::captions::{self, Cue, Track};
use rusqlite::{params, Connection, OptionalExtension};

use super::authorship::{require_author, CourseRow};
use super::content::{decode_utf8, resolve_and_track};
use crate::content_store::{content, storage};
use crate::db::executor::DatabaseWorkload;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

/// Sets the captions of an author's video in one language from a WebVTT or
/// SubRip file, or removes them when `file` is absent. Returns every language
/// the video now has.
#[tauri::command]
pub async fn set_video_captions(
    state: State<'_, AppState>,
    element_id: String,
    lang: String,
    file: Option<String>,
) -> Result<Vec<Track>, String> {
    if !captions::is_language(&lang) {
        return Err("Choose the language of the captions".into());
    }
    let added = match file {
        Some(file) => {
            let cues = captions::parse(&file).map_err(|e| e.to_string())?;
            let stored = captions::to_webvtt(&cues);
            Some(
                content::add_bytes(&state.content_node, stored.as_bytes())
                    .await
                    .map_err(|e| e.to_string())?,
            )
        }
        None => None,
    };
    state
        .db_executor
        .execute(
            DatabaseWorkload::Instructor,
            state.profile_lease(),
            "captions.set",
            move |db| {
                let tracks = set_track(db.conn(), &element_id, &lang, added.as_ref())?;
                Ok(tracks)
            },
        )
        .await
}

fn set_track(
    conn: &Connection,
    element_id: &str,
    lang: &str,
    added: Option<&content::AddResult>,
) -> Result<Vec<Track>, String> {
    require_author(conn, CourseRow::Element(element_id))?;
    let text = |e: rusqlite::Error| e.to_string();
    let current: Option<Option<String>> = conn
        .query_row(
            "SELECT captions_json FROM course_elements WHERE id = ?1 AND element_type = 'video'",
            [element_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(text)?;
    let mut tracks = captions::from_json(current.ok_or("Only a video can have captions")?);
    tracks.retain(|track| track.lang != lang);
    if let Some(added) = added {
        // Written by hand or checked by the author, so never evicted.
        storage::upsert_pin(conn, &added.hash, "course", added.size, false)?;
        tracks.push(Track {
            lang: lang.into(),
            cid: added.hash.clone(),
        });
    }
    tracks.sort_by(|a, b| a.lang.cmp(&b.lang));
    captions::validate(&tracks).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE course_elements SET captions_json = ?1 WHERE id = ?2",
        params![
            captions::to_json(&tracks).map_err(|e| e.to_string())?,
            element_id
        ],
    )
    .map_err(text)?;
    Ok(tracks)
}

/// The captions in a stored file, fetched from a peer when this device does
/// not hold it.
#[tauri::command]
pub async fn read_video_captions(
    state: State<'_, AppState>,
    cid: String,
) -> Result<Vec<Cue>, String> {
    let file = decode_utf8(resolve_and_track(&state, &cid).await?.bytes)?;
    captions::parse(&file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::elements::list_elements_db;
    use crate::db::Database;

    fn author() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO local_identity (id, stake_address, payment_address) VALUES (1, 'stake1a', 'addr1a');
                 INSERT INTO courses (id, title, author_address) VALUES ('mine', 'Mine', 'stake1a'), ('theirs', 'Theirs', 'stake1b');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES ('m', 'mine', 'One', 0), ('t', 'theirs', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES
                   ('film', 'm', 'Film', 'video', 0), ('text', 'm', 'Text', 'text', 1), ('other', 't', 'Film', 'video', 0);",
            )
            .unwrap();
        db
    }

    #[test]
    fn each_language_has_one_file_that_can_be_replaced_and_removed() {
        let db = author();
        let file = |byte: &str| content::AddResult {
            hash: byte.repeat(64),
            size: 9,
        };
        let set = |element: &str, lang: &str, added: Option<content::AddResult>| {
            set_track(db.conn(), element, lang, added.as_ref())
        };
        set("film", "hi", Some(file("a"))).unwrap();
        set("film", "en", Some(file("b"))).unwrap();
        let tracks = set("film", "hi", Some(file("c"))).unwrap();
        let listed = list_elements_db(&db, "m").unwrap().remove(0).captions;
        assert_eq!(listed, tracks);
        let named: Vec<_> = tracks.iter().map(|t| (&*t.lang, &t.cid[..1])).collect();
        assert_eq!(named, [("en", "b"), ("hi", "c")]);
        assert_eq!(set("film", "en", None).unwrap().len(), 1);
        assert!(set("film", "hi", None).unwrap().is_empty());

        assert!(set("text", "en", Some(file("a"))).is_err());
        assert!(set("other", "en", Some(file("a"))).is_err());
    }
}
