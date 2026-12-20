-- Opportunities the learner opened and the employer facts read with them.
-- Device-local; never synced. See `crate::commands::opportunities`.
-- The invitation token of a private listing is kept for later reads of the
-- same listing and never leaves this table through a command result.
CREATE TABLE opportunities (
    id TEXT PRIMARY KEY,
    cloud_origin TEXT NOT NULL,
    org_id TEXT NOT NULL,
    listing_id TEXT NOT NULL,
    invite_token TEXT,
    version_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    organisation TEXT NOT NULL,
    title TEXT NOT NULL,
    details_json TEXT NOT NULL CHECK (json_valid(details_json)),
    stages_json TEXT NOT NULL CHECK (json_valid(stages_json)),
    groups_json TEXT NOT NULL CHECK (json_valid(groups_json)),
    notices_json TEXT NOT NULL CHECK (json_valid(notices_json)),
    domain TEXT,
    verification_level TEXT CHECK (verification_level IS NULL OR verification_level IN ('unverified', 'domain_verified', 'entity_verified')),
    domain_checked_at TEXT,
    source TEXT NOT NULL CHECK (source IN ('link', 'directory')),
    opened_at TEXT NOT NULL,
    refreshed_at TEXT NOT NULL,
    closed_at TEXT,
    UNIQUE (cloud_origin, listing_id)
);
CREATE INDEX idx_opportunities_opened ON opportunities(opened_at DESC);

CREATE TABLE employer_facts (
    cloud_origin TEXT NOT NULL,
    org_id TEXT NOT NULL,
    facts_json TEXT NOT NULL CHECK (json_valid(facts_json)),
    fetched_at TEXT NOT NULL,
    PRIMARY KEY (cloud_origin, org_id)
);
