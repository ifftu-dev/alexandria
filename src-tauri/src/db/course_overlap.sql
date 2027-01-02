ALTER TABLE courses ADD COLUMN fingerprint_cid TEXT;

-- What this device knows of each published course's text.
CREATE TABLE course_prints (
    id INTEGER PRIMARY KEY,
    course_id TEXT NOT NULL UNIQUE REFERENCES courses(id) ON DELETE CASCADE,
    -- The release it was made from.
    release TEXT NOT NULL,
    -- 'text': worked out here. 'published': the author's. 'missing': neither
    -- could be had yet.
    source TEXT NOT NULL CHECK (source IN ('text', 'published', 'missing')),
    letters INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    checked_at INTEGER NOT NULL
);

-- A sample of their hashes: those whose low `bits` bits are zero.
CREATE TABLE course_marks (
    hash INTEGER NOT NULL,
    print_id INTEGER NOT NULL REFERENCES course_prints(id) ON DELETE CASCADE,
    PRIMARY KEY (hash, print_id)
) WITHOUT ROWID;
CREATE TABLE course_marks_sample (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    bits INTEGER NOT NULL
);
INSERT INTO course_marks_sample VALUES (1, 3);
