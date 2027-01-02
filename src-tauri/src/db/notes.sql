-- The learner's notes. A note stands on its own: `course_id` is where the
-- learner filed it (NULL is the Inbox) and the `source_*` and anchor columns
-- are where it was written. Neither references the course tables, because a
-- note outlives the course, and its lesson may not be on this device yet.
--
-- `versions` counts each device's edits to the text and `filed_at` is the
-- clock of everything around it (course, pin, Trash). `trashed_versions` is
-- the text the learner threw away, so an edit made elsewhere is kept. Rows
-- are written only by `crate::notes`, which keeps `notes_search` in step.
CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    title TEXT,
    body TEXT NOT NULL,
    heading TEXT NOT NULL,
    versions TEXT NOT NULL CHECK (json_valid(versions)),
    updated_at TEXT NOT NULL,
    course_id TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    conflict_of TEXT,
    trashed_at TEXT,
    trashed_versions TEXT CHECK (trashed_versions IS NULL OR json_valid(trashed_versions)),
    purged INTEGER NOT NULL DEFAULT 0,
    filed_at TEXT NOT NULL,
    origin TEXT,
    source_course_id TEXT,
    source_course_title TEXT,
    element_id TEXT,
    element_title TEXT,
    anchor_kind TEXT NOT NULL DEFAULT 'course'
        CHECK (anchor_kind IN ('course', 'element', 'subscreen', 'video_timestamp')),
    anchor_label TEXT,
    anchor_subscreen TEXT,
    video_timestamp_seconds INTEGER,
    quote TEXT,
    created_at TEXT NOT NULL
);

INSERT INTO notes (id, title, body, heading, versions, updated_at, course_id, filed_at, origin,
                   source_course_id, source_course_title, element_id, element_title,
                   anchor_kind, anchor_label, anchor_subscreen, video_timestamp_seconds, created_at)
SELECT n.id, n.preview_text, n.body, COALESCE(n.preview_text, ''), '{"before-notes":1}',
       strftime('%Y-%m-%dT%H:%M:%fZ', n.updated_at), e.course_id,
       strftime('%Y-%m-%dT%H:%M:%fZ', n.updated_at), n.origin,
       e.course_id, c.title, n.element_id, el.title,
       COALESCE(n.anchor_kind, CASE WHEN n.video_timestamp_seconds IS NOT NULL THEN 'video_timestamp'
                                    WHEN n.element_id IS NOT NULL THEN 'element' ELSE 'course' END),
       n.anchor_label, n.anchor_subscreen, n.video_timestamp_seconds,
       strftime('%Y-%m-%dT%H:%M:%fZ', n.created_at)
  FROM course_notes n
  JOIN enrollments e ON e.id = n.enrollment_id
  LEFT JOIN courses c ON c.id = e.course_id
  LEFT JOIN course_elements el ON el.id = n.element_id
 WHERE n.deleted_at IS NULL AND n.body IS NOT NULL;
DROP TABLE course_notes;

CREATE INDEX idx_notes_recent ON notes(pinned DESC, updated_at DESC, id);
CREATE INDEX idx_notes_course ON notes(course_id);
CREATE INDEX idx_notes_source ON notes(source_course_id, element_id);

-- Local only, inside the encrypted profile database. Filled by
-- `crate::notes`, which separates Chinese and Japanese characters so a word
-- inside a sentence can be found. Marks stay inside words: Hindi, Bengali,
-- Telugu, Arabic and Urdu spell vowels with them.
CREATE VIRTUAL TABLE notes_search USING fts5(
    note_id UNINDEXED,
    title,
    body,
    tokenize = "unicode61 remove_diacritics 2 categories 'L* N* Co M*'"
);
INSERT INTO notes_search(note_id, title, body) SELECT id, heading, body FROM notes;
