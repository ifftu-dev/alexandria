CREATE TABLE irl_attempts (
    id TEXT PRIMARY KEY,
    learner_did TEXT NOT NULL,
    enrollment_id TEXT NOT NULL REFERENCES enrollments(id) ON DELETE CASCADE,
    element_id TEXT NOT NULL REFERENCES course_elements(id),
    number INTEGER NOT NULL CHECK(number > 0),
    course_id TEXT NOT NULL,
    course_document_cid TEXT,
    course_document_version INTEGER,
    course_version INTEGER,
    activity_version TEXT NOT NULL,
    plugin_cid TEXT NOT NULL,
    plugin_version TEXT NOT NULL,
    config_json TEXT NOT NULL,
    started_at TEXT NOT NULL,
    submitted_at TEXT,
    review_state TEXT CHECK(review_state IN ('claimed','revision_requested','recommended','released')),
    replacement_requested_at TEXT,
    UNIQUE(learner_did,enrollment_id,element_id,number)
);

-- Each evidence revision is also its own durable delivery job.
CREATE TABLE irl_evidence_revisions (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    number INTEGER NOT NULL CHECK(number > 0),
    submitted_at TEXT NOT NULL,
    late INTEGER NOT NULL,
    receipt TEXT NOT NULL DEFAULT 'saved_local'
        CHECK(receipt IN ('saved_local','transferring','received_by_staff')),
    received_at TEXT,
    evidence_hash TEXT NOT NULL,
    comment TEXT NOT NULL,
    skills_json TEXT NOT NULL,
    PRIMARY KEY(attempt_id, number),
    CHECK((receipt='received_by_staff') = (received_at IS NOT NULL))
);
CREATE INDEX irl_pending_delivery ON irl_evidence_revisions(receipt, submitted_at);

CREATE TABLE irl_private_files (
    attempt_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    bytes BLOB NOT NULL,
    PRIMARY KEY(attempt_id, revision, position),
    FOREIGN KEY(attempt_id, revision) REFERENCES irl_evidence_revisions(attempt_id,number) ON DELETE CASCADE
);
