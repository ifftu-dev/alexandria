CREATE TABLE course_staff_lists (
    course_id TEXT PRIMARY KEY REFERENCES courses(id) ON DELETE CASCADE,
    owner_did TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    updated_at TEXT NOT NULL,
    staff_list_json TEXT NOT NULL CHECK (json_valid(staff_list_json))
);

CREATE TABLE course_staff_grants (
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    staff_did TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('owner', 'co_instructor', 'teaching_assistant')),
    can_release_grades INTEGER NOT NULL DEFAULT 0 CHECK (can_release_grades IN (0, 1)),
    granted_at TEXT NOT NULL,
    list_version INTEGER NOT NULL CHECK (list_version >= 1),
    PRIMARY KEY (course_id, staff_did)
) WITHOUT ROWID;

CREATE INDEX idx_course_staff_grants_staff
    ON course_staff_grants(staff_did, course_id);

CREATE TABLE course_staff_handoffs (
    id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    from_staff_did TEXT NOT NULL,
    to_owner_did TEXT NOT NULL,
    attempt_id TEXT,
    reason TEXT NOT NULL,
    list_version INTEGER NOT NULL CHECK (list_version >= 1),
    handed_off_at TEXT NOT NULL
);

CREATE INDEX idx_course_staff_handoffs_course
    ON course_staff_handoffs(course_id, handed_off_at);
