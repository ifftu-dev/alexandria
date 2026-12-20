-- What Cloud said about an application after it was sent: messages, the
-- feedback duty and feedback, interview rounds and no-show reports. See
-- `crate::applications::messages`. Device-local: never synced, never mirrored.
CREATE TABLE hiring_messages (
    id TEXT PRIMARY KEY,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    -- The same event read twice keeps one row.
    event_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('milestone', 'stage_changed', 'notice',
        'interview_offered', 'feedback_sent', 'feedback_overdue', 'closed', 'no_show_reported')),
    code TEXT,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    at TEXT NOT NULL,
    received_at TEXT NOT NULL,
    read_at TEXT,
    UNIQUE (application_id, event_key)
);
CREATE INDEX idx_hiring_messages_application ON hiring_messages(application_id, at);

CREATE TABLE interview_feedback (
    application_id TEXT PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
    sent INTEGER NOT NULL DEFAULT 0 CHECK (sent IN (0, 1)),
    sent_at TEXT,
    due_at TEXT,
    working_days INTEGER NOT NULL DEFAULT 5,
    country TEXT,
    criteria_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(criteria_json)),
    -- The organisation's signed interview record and its proof, as received.
    record_json TEXT CHECK (record_json IS NULL OR json_valid(record_json)),
    proof_json TEXT CHECK (proof_json IS NULL OR json_valid(proof_json)),
    signature_state TEXT NOT NULL DEFAULT 'none'
        CHECK (signature_state IN ('none', 'unchecked', 'verified', 'failed')),
    signed_by TEXT,
    signed_domain TEXT,
    plan_made_at TEXT,
    fetched_at TEXT NOT NULL
);

CREATE TABLE application_rounds (
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    round_id TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL,
    starts_at TEXT,
    duration_minutes INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (application_id, round_id)
);

-- One report per interview, kept once Cloud recorded it.
CREATE TABLE no_show_reports (
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    round_id TEXT NOT NULL,
    reported_at TEXT NOT NULL,
    PRIMARY KEY (application_id, round_id)
);
