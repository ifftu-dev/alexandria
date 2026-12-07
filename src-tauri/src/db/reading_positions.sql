-- How far down a text lesson the learner has read on this device, per
-- profile and keyed by course and lesson. Device-only: outside
-- SYNCABLE_TABLES, settings sync and the guardian snapshot.
CREATE TABLE reading_positions (
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    element_id TEXT NOT NULL REFERENCES course_elements(id) ON DELETE CASCADE,
    scroll_top REAL NOT NULL CHECK (scroll_top >= 0),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (course_id, element_id)
) WITHOUT ROWID;

-- Both the local command and paired-device sync can insert or update progress.
-- Clearing the bookmark in the same statement also covers an interrupted save.
CREATE TRIGGER reading_position_on_completed_insert
AFTER INSERT ON element_progress WHEN NEW.status = 'completed'
BEGIN
    DELETE FROM reading_positions
    WHERE element_id = NEW.element_id
      AND course_id = (SELECT course_id FROM enrollments WHERE id = NEW.enrollment_id);
END;

CREATE TRIGGER reading_position_on_completed_update
AFTER UPDATE OF status ON element_progress WHEN NEW.status = 'completed'
BEGIN
    DELETE FROM reading_positions
    WHERE element_id = NEW.element_id
      AND course_id = (SELECT course_id FROM enrollments WHERE id = NEW.enrollment_id);
END;
