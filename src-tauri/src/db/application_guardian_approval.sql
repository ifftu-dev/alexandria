-- What an approval covers is decided by organisation, so the later steps of a
-- hosted attempt and of an interview keep whose they are.
CREATE TABLE hosted_attempt_organisations (
    origin TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    org_domain TEXT,                                                                -- the domain the organisation proved, if any
    org_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,                                                    -- unix seconds; pruned with the attempt's key
    PRIMARY KEY (origin, attempt_id)
) WITHOUT ROWID;
ALTER TABLE hiring_responses ADD COLUMN org_domain TEXT;                            -- the domain the organisation proved when it was answered

-- An application from a learner aged 16 or 17 waits for a guardian: the new
-- state, the request it waits for or was sent under, and the `application`
-- request kind; and the submission being sent. Tables whose CHECK changes are
-- rebuilt with their rows. See
-- `crate::applications::guardian` and `crate::guardian_approval`.
CREATE TABLE applications_next (
    id TEXT PRIMARY KEY,
    -- The opportunity page's id, where the application was opened from one.
    opportunity_id TEXT,
    cloud_origin TEXT NOT NULL,
    org_id TEXT NOT NULL,
    listing_id TEXT NOT NULL,
    listing_revision INTEGER NOT NULL,
    -- The pinned public listing Cloud keeps for this application.
    listing_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(listing_json)),
    version_id TEXT,
    organisation TEXT NOT NULL,
    title TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'draft'
        CHECK (state IN ('draft', 'awaiting_guardian', 'submitted', 'withdraw_pending', 'withdrawn', 'closed')),
    public_stage TEXT,
    public_stage_label TEXT,
    receipt_id TEXT,
    -- Cloud's participant revision, which every change names.
    revision INTEGER NOT NULL DEFAULT 1,
    form_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(form_json)),
    share_days INTEGER NOT NULL DEFAULT 30 CHECK (share_days BETWEEN 1 AND 30),
    timeline_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(timeline_json)),
    created_at TEXT NOT NULL,
    submitted_at TEXT,
    withdraw_requested_at TEXT,
    withdrawn_at TEXT,
    last_synced_at TEXT,
    -- Request key and revision of a withdrawal Cloud has not acknowledged,
    -- so a retry replays the same change.
    withdraw_key TEXT,
    withdraw_revision INTEGER,
    -- The guardian request this application waits for or was sent under.
    guardian_request_id TEXT,
    -- Request key of a submission sent at `revision` whose outcome this
    -- device does not know yet. Cloud is asked before anything else happens.
    submit_key TEXT
);
INSERT INTO applications_next (id, opportunity_id, cloud_origin, org_id, listing_id, listing_revision, listing_json, version_id, organisation, title, state, public_stage, public_stage_label, receipt_id, revision, form_json, share_days, timeline_json, created_at, submitted_at, withdraw_requested_at, withdrawn_at, last_synced_at, withdraw_key, withdraw_revision)
    SELECT id, opportunity_id, cloud_origin, org_id, listing_id, listing_revision, listing_json, version_id, organisation, title, state, public_stage, public_stage_label, receipt_id, revision, form_json, share_days, timeline_json, created_at, submitted_at, withdraw_requested_at, withdrawn_at, last_synced_at, withdraw_key, withdraw_revision FROM applications;
DROP TABLE applications;
ALTER TABLE applications_next RENAME TO applications;
CREATE INDEX idx_applications_listing ON applications(cloud_origin, org_id, listing_id);

CREATE TABLE guardian_approval_requests_next (
    id TEXT PRIMARY KEY,                                                            -- the request id both sides use
    kind TEXT NOT NULL CHECK (kind IN ('ai_connection', 'record_destination', 'org_grant', 'application')),
    subject TEXT NOT NULL,                                                          -- what it is about here: the connection, the pending destination or the access request
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),                    -- what the guardian sees, as sent
    binding TEXT NOT NULL,                                                          -- an answer applies only with this binding: a connection's endpoint, else a digest of the payload
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'declined', 'cancelled', 'withdrawn', 'expired')),
    expires_at TEXT,                                                                -- when it lapses (a grant's access request), RFC 3339
    decided_by_link TEXT,                                                           -- the guardian link whose answer or withdrawal settled it
    decided_by_name TEXT,                                                           -- that guardian's name as the link knew it
    note TEXT,                                                                      -- how its kind ended it, such as allowed_after_expiry
    requested_at TEXT NOT NULL,
    decided_at TEXT,
    dismissed INTEGER NOT NULL DEFAULT 0 CHECK (dismissed IN (0, 1))               -- the ward dismissed the notice of its outcome
);
INSERT INTO guardian_approval_requests_next (id, kind, subject, payload_json, binding, status, expires_at, decided_by_link, decided_by_name, note, requested_at, decided_at, dismissed)
    SELECT id, kind, subject, payload_json, binding, status, expires_at, decided_by_link, decided_by_name, note, requested_at, decided_at, dismissed FROM guardian_approval_requests;
DROP TABLE guardian_approval_requests;
ALTER TABLE guardian_approval_requests_next RENAME TO guardian_approval_requests;
CREATE INDEX idx_guardian_approval_requests_subject
    ON guardian_approval_requests(kind, subject, requested_at);

CREATE TABLE guardian_ward_requests_next (
    id TEXT NOT NULL,
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('ai_connection', 'record_destination', 'org_grant', 'application')),
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    binding TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    expires_at TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'declined', 'cancelled', 'withdrawn', 'expired')),
    by_other INTEGER NOT NULL DEFAULT 0 CHECK (by_other IN (0, 1)),                 -- another guardian answered or withdrew it
    by_name TEXT,                                                                   -- that guardian, as the ward knows them
    answer TEXT CHECK (answer IN ('allow', 'decline', 'withdraw')),                 -- this guardian's latest answer
    delivered INTEGER NOT NULL DEFAULT 0 CHECK (delivered IN (0, 1)),               -- that answer reached the ward
    received_at TEXT NOT NULL,
    decided_at TEXT,
    PRIMARY KEY (id, link_id)
) WITHOUT ROWID;
INSERT INTO guardian_ward_requests_next (id, link_id, kind, payload_json, binding, requested_at, expires_at, status, by_other, by_name, answer, delivered, received_at, decided_at)
    SELECT id, link_id, kind, payload_json, binding, requested_at, expires_at, status, by_other, by_name, answer, delivered, received_at, decided_at FROM guardian_ward_requests;
DROP TABLE guardian_ward_requests;
ALTER TABLE guardian_ward_requests_next RENAME TO guardian_ward_requests;
