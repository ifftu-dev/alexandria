CREATE TABLE new_irl_attempts (
    id TEXT PRIMARY KEY,
    learner_did TEXT NOT NULL,
    enrollment_id TEXT NOT NULL,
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
    reviewer_did TEXT,
    revision_of_attempt_id TEXT REFERENCES irl_attempts(id),
    decision_version INTEGER NOT NULL DEFAULT 0,
    conflicted INTEGER NOT NULL DEFAULT 0,
    remote INTEGER NOT NULL DEFAULT 0,
    UNIQUE(learner_did,enrollment_id,element_id,number)
);

INSERT INTO new_irl_attempts (
    id, learner_did, enrollment_id, element_id, number, course_id,
    course_document_cid, course_document_version, course_version, activity_version,
    plugin_cid, plugin_version, config_json, started_at, submitted_at, review_state,
    replacement_requested_at, reviewer_did, revision_of_attempt_id, decision_version, conflicted
)
SELECT
    id, learner_did, enrollment_id, element_id, number, course_id,
    course_document_cid, course_document_version, course_version, activity_version,
    plugin_cid, plugin_version, config_json, started_at, submitted_at, review_state,
    replacement_requested_at, reviewer_did, revision_of_attempt_id, decision_version, conflicted
FROM irl_attempts;
DROP TABLE irl_attempts;
ALTER TABLE new_irl_attempts RENAME TO irl_attempts;
CREATE UNIQUE INDEX irl_one_revision_opportunity ON irl_attempts(revision_of_attempt_id)
    WHERE revision_of_attempt_id IS NOT NULL;
CREATE TRIGGER irl_local_enrollment_deleted AFTER DELETE ON enrollments BEGIN
    DELETE FROM irl_attempts WHERE remote=0 AND enrollment_id=OLD.id;
END;

CREATE TABLE irl_incoming (
    id TEXT NOT NULL, revision INTEGER NOT NULL, course TEXT NOT NULL,
    learner TEXT NOT NULL, manifest TEXT NOT NULL, position INTEGER NOT NULL DEFAULT 0,
    offset INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(id,revision)
);
CREATE TABLE irl_chunks (
    id TEXT NOT NULL, revision INTEGER NOT NULL, position INTEGER NOT NULL, offset INTEGER NOT NULL,
    bytes BLOB NOT NULL, PRIMARY KEY(id,revision,position,offset),
    FOREIGN KEY(id,revision) REFERENCES irl_incoming(id,revision) ON DELETE CASCADE
);
CREATE TABLE irl_published_terms (
    course TEXT NOT NULL, release TEXT NOT NULL, element TEXT NOT NULL,
    version INTEGER NOT NULL, config_hash TEXT NOT NULL,
    PRIMARY KEY(course,release,element)
);
ALTER TABLE irl_attempts ADD COLUMN published_config TEXT;
ALTER TABLE irl_attempts ADD COLUMN replacement_ack INTEGER NOT NULL DEFAULT 0;

CREATE TABLE irl_feedback_delivery (
    attempt_id TEXT PRIMARY KEY REFERENCES irl_attempts(id) ON DELETE CASCADE,
    receipt TEXT NOT NULL
);
CREATE TABLE irl_remote_queue (
    course TEXT PRIMARY KEY, rows_json TEXT NOT NULL
);
CREATE TABLE irl_staff_sync (
    course TEXT NOT NULL, recipient TEXT NOT NULL, version INTEGER NOT NULL,
    PRIMARY KEY(course,recipient)
);
CREATE TABLE irl_pending_decisions (
    course TEXT NOT NULL, attempt TEXT NOT NULL, operation TEXT NOT NULL,
    decision TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'queued',
    PRIMARY KEY(course,attempt,operation)
);
CREATE TABLE irl_remote_drafts (
    course TEXT NOT NULL, attempt TEXT NOT NULL, reviewer TEXT NOT NULL,
    snapshot TEXT NOT NULL,
    PRIMARY KEY(course,attempt,reviewer)
);

CREATE UNIQUE INDEX irl_staged_opportunity ON irl_incoming(learner,course,
    json_extract(manifest,'$.attempt.course_document_cid'),
    json_extract(manifest,'$.attempt.element_id'),json_extract(manifest,'$.attempt.number'),revision);
CREATE TRIGGER irl_check_local_enrollment BEFORE INSERT ON irl_attempts
WHEN NOT NEW.remote AND NOT EXISTS(SELECT 1 FROM enrollments WHERE id=NEW.enrollment_id)
BEGIN SELECT RAISE(ABORT,'missing local enrollment'); END;

CREATE TABLE irl_notification_events (
    id TEXT PRIMARY KEY REFERENCES notifications(id) ON DELETE CASCADE,
    row_json TEXT NOT NULL
);
CREATE TABLE irl_pending_claims (
    course TEXT NOT NULL, attempt TEXT NOT NULL,
    PRIMARY KEY(course,attempt)
);

CREATE TABLE irl_release_proofs (
    release TEXT PRIMARY KEY, document TEXT NOT NULL
);

ALTER TABLE irl_private_files ADD COLUMN file_hash TEXT;
CREATE TABLE irl_reviewer_chunks (
    course TEXT NOT NULL, attempt TEXT NOT NULL, reviewer TEXT NOT NULL,
    revision INTEGER NOT NULL, position INTEGER NOT NULL, offset INTEGER NOT NULL,
    bytes BLOB NOT NULL, file_hash TEXT NOT NULL, complete INTEGER NOT NULL,
    PRIMARY KEY(course,attempt,reviewer,revision,position,offset),
    FOREIGN KEY(course,attempt,reviewer) REFERENCES irl_remote_drafts(course,attempt,reviewer) ON DELETE CASCADE
);
