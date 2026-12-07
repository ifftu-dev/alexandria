ALTER TABLE irl_attempts ADD COLUMN reviewer_did TEXT;
ALTER TABLE irl_attempts ADD COLUMN revision_of_attempt_id TEXT REFERENCES irl_attempts(id);
CREATE UNIQUE INDEX irl_one_revision_opportunity ON irl_attempts(revision_of_attempt_id)
    WHERE revision_of_attempt_id IS NOT NULL;

ALTER TABLE irl_attempts ADD COLUMN decision_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE irl_attempts ADD COLUMN conflicted INTEGER NOT NULL DEFAULT 0;

CREATE TABLE irl_review_drafts (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    reviewer_did TEXT NOT NULL,
    draft_json TEXT NOT NULL,
    PRIMARY KEY (attempt_id, reviewer_did)
);

CREATE TABLE irl_review_notes (
    id INTEGER PRIMARY KEY,
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    author_did TEXT NOT NULL,
    revision INTEGER,
    clock TEXT CHECK(clock IN ('submitted_at','received_at')),
    disputed_at TEXT,
    text TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE irl_staff_decisions (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    operation_id TEXT NOT NULL,
    reviewer_did TEXT NOT NULL,
    request_json TEXT NOT NULL,
    candidate INTEGER NOT NULL DEFAULT 0,
    applied_version INTEGER,
    created_at TEXT NOT NULL,
    PRIMARY KEY(attempt_id,operation_id)
);

CREATE TABLE irl_learner_outcomes (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    outcome_json TEXT NOT NULL,
    PRIMARY KEY(attempt_id,version)
);

CREATE TABLE irl_review_observations (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    reviewer_did TEXT NOT NULL,
    base_version INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    PRIMARY KEY(attempt_id,reviewer_did,base_version,revision)
);
CREATE TABLE irl_review_resolutions (
    attempt_id TEXT NOT NULL REFERENCES irl_attempts(id) ON DELETE CASCADE,
    base_version INTEGER NOT NULL,
    reviewer_did TEXT NOT NULL,
    selected_id TEXT NOT NULL,
    reason TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY(attempt_id,base_version)
);
