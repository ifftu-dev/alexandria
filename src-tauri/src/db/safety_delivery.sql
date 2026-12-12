-- Per-profile only. Signed appointment revisions never reuse a queued audience.
CREATE TABLE safety_appointments (
    slot TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    policy_retired INTEGER NOT NULL DEFAULT 0 CHECK(policy_retired IN (0,1)),
    document TEXT NOT NULL,
    side TEXT NOT NULL CHECK (side IN ('issuer','learner','recipient')),
    sealing_key BLOB CHECK(sealing_key IS NULL OR length(sealing_key)=32),
    issuer_signing_key BLOB CHECK(issuer_signing_key IS NULL OR length(issuer_signing_key)=32)
);
CREATE TABLE safety_inbox (
    route TEXT NOT NULL,
    request_id TEXT NOT NULL,
    sender TEXT NOT NULL,
    message TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    seen_at TEXT,
    PRIMARY KEY(route,request_id)
);
CREATE TABLE safety_family_availability (
    link_id TEXT PRIMARY KEY REFERENCES guardian_links(id),
    available INTEGER NOT NULL CHECK(available IN (0,1))
);

CREATE TABLE safety_host_plan (
    id INTEGER PRIMARY KEY CHECK(id=1),
    ticket TEXT NOT NULL
);

ALTER TABLE safety_help_requests ADD COLUMN stopped_at TEXT;
