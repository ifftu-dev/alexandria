-- The release last compared with the other courses, and when to try again
-- because one of them could not be read (0: no need).
ALTER TABLE course_prints ADD COLUMN compared TEXT;
ALTER TABLE course_prints ADD COLUMN compare_after INTEGER NOT NULL DEFAULT 0;

-- Two published courses by different people that share passages neither
-- credits to the other. One row for each side.
CREATE TABLE course_overlaps (
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    other_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    passages INTEGER NOT NULL,
    -- The part of this course's written lessons that is shared, from 0 to 1.
    share REAL NOT NULL,
    PRIMARY KEY (course_id, other_id)
) WITHOUT ROWID;
CREATE INDEX course_overlaps_other ON course_overlaps(other_id);
