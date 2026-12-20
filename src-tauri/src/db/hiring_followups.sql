-- Follow-ups to opportunities and hiring_messages.
--
-- opportunities: the signing DID the Cloud names for the organisation, and
-- when this device found it listed by the organisation's own domain.
ALTER TABLE opportunities ADD COLUMN org_did TEXT;
ALTER TABLE opportunities ADD COLUMN domain_bound_at TEXT;

-- Two follow-ups to hiring_messages. SQLite cannot change a CHECK constraint
-- in place, so both tables are rebuilt; nothing references them by key.
--
-- interview_feedback: a signature that verifies under the key it names, when
-- that key cannot be tied to the organisation, is 'unconfirmed'.
CREATE TABLE interview_feedback_next (
    application_id TEXT PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
    sent INTEGER NOT NULL DEFAULT 0 CHECK (sent IN (0, 1)),
    sent_at TEXT,
    due_at TEXT,
    working_days INTEGER NOT NULL DEFAULT 5,
    country TEXT,
    criteria_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(criteria_json)),
    record_json TEXT CHECK (record_json IS NULL OR json_valid(record_json)),
    proof_json TEXT CHECK (proof_json IS NULL OR json_valid(proof_json)),
    signature_state TEXT NOT NULL DEFAULT 'none'
        CHECK (signature_state IN ('none', 'unchecked', 'verified', 'unconfirmed', 'failed')),
    signed_by TEXT,
    signed_domain TEXT,
    plan_made_at TEXT,
    fetched_at TEXT NOT NULL
);
INSERT INTO interview_feedback_next SELECT application_id, sent, sent_at, due_at, working_days,
    country, criteria_json, record_json, proof_json, signature_state, signed_by, signed_domain,
    plan_made_at, fetched_at FROM interview_feedback;
DROP TABLE interview_feedback;
ALTER TABLE interview_feedback_next RENAME TO interview_feedback;

-- no_show_reports: a report is kept from the moment it is made. 'pending'
-- waits for Cloud and is retried on each discovery pass; 'reported' is
-- Cloud's record of it; 'already_recorded' is Cloud's answer that the
-- interview already had a no-show recorded.
CREATE TABLE no_show_reports_next (
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    round_id TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'reported'
        CHECK (state IN ('pending', 'reported', 'already_recorded')),
    requested_at TEXT NOT NULL,
    reported_at TEXT,
    CHECK ((state = 'reported') = (reported_at IS NOT NULL)),
    PRIMARY KEY (application_id, round_id)
);
INSERT INTO no_show_reports_next (application_id, round_id, state, requested_at, reported_at)
SELECT application_id, round_id, 'reported', reported_at, reported_at FROM no_show_reports;
DROP TABLE no_show_reports;
ALTER TABLE no_show_reports_next RENAME TO no_show_reports;
