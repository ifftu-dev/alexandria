-- Applications to Cloud listings made from this device. See
-- `crate::applications`. Device-local: never synced, never mirrored.
CREATE TABLE applications (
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
        CHECK (state IN ('draft', 'submitted', 'withdraw_pending', 'withdrawn', 'closed')),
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
    withdraw_revision INTEGER
);
CREATE INDEX idx_applications_listing ON applications(cloud_origin, org_id, listing_id);

-- The application's only key. Never returned by a command, never logged.
CREATE TABLE application_tokens (
    application_id TEXT PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
    token TEXT NOT NULL
);

CREATE TABLE application_shares (
    id TEXT PRIMARY KEY,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    credential_id TEXT NOT NULL,
    -- Cloud's id: the staged item before submission, the disclosure after.
    remote_id TEXT,
    phase TEXT NOT NULL CHECK (phase IN ('staged', 'shared', 'revoke_pending', 'revoked')),
    decision TEXT,
    expires_at TEXT,
    revoke_key TEXT,
    created_at TEXT NOT NULL,
    revoked_at TEXT,
    UNIQUE (application_id, credential_id)
);
