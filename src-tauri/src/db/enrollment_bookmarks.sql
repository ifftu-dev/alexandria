CREATE TABLE enrollment_bookmarks (
    id TEXT PRIMARY KEY NOT NULL REFERENCES enrollments(id) ON DELETE CASCADE,
    element_id TEXT,
    updated_at TEXT NOT NULL
);
INSERT INTO enrollment_bookmarks (id, element_id, updated_at)
SELECT id, last_element_id, updated_at FROM enrollments WHERE last_element_id IS NOT NULL;
