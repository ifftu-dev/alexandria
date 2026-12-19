-- Classroom sync between members' devices. See `crate::classroom::sync`.
--
-- A classroom id commits to its owner's signing key and a nonce, so a
-- member's device can check who may speak for the classroom. Each member
-- row pins the key that member signs classroom traffic with.
ALTER TABLE classrooms ADD COLUMN owner_key TEXT;
ALTER TABLE classrooms ADD COLUMN id_nonce TEXT;
-- The owner's change counter. On a member's device: the revision of the
-- copy held, the newest revision the owner announced, and on the owner's
-- device the revision last announced.
ALTER TABLE classrooms ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE classrooms ADD COLUMN wanted_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE classrooms ADD COLUMN announced_revision INTEGER NOT NULL DEFAULT 0;

ALTER TABLE classroom_members ADD COLUMN username TEXT;
ALTER TABLE classroom_members ADD COLUMN signing_key TEXT;

ALTER TABLE classroom_join_requests ADD COLUMN username TEXT;
ALTER TABLE classroom_join_requests ADD COLUMN signing_key TEXT;
ALTER TABLE classroom_join_requests ADD COLUMN did_document TEXT;

-- This device's own requests to join, kept until the owner admits or
-- turns them down. The classroom itself is not known here yet.
CREATE TABLE classroom_joins (
    classroom_id TEXT PRIMARY KEY,
    owner_key TEXT NOT NULL,
    nonce TEXT NOT NULL,
    invite_code TEXT NOT NULL,
    name TEXT NOT NULL,
    request_id TEXT NOT NULL,
    message TEXT,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'denied')),
    requested_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- The latest verified membership change seen for each person, by the
-- signer's clock (unix seconds). An owner's copy older than a change seen
-- here does not undo it.
CREATE TABLE classroom_member_events (
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    stake_address TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('added', 'removed')),
    at INTEGER NOT NULL,
    PRIMARY KEY (classroom_id, stake_address)
);

-- On the owner's device: what to send to whom. `did_document` is the
-- recipient's long-form did:peer:4 for a sealed copy of the classroom.
CREATE TABLE classroom_outbox (
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    recipient TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('snapshot', 'removed', 'denied')),
    did_document TEXT,
    queued_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (classroom_id, recipient, kind)
);

-- On a member's device: the newest sealed copy received, opened by the
-- sync task, which holds the key to open it.
CREATE TABLE classroom_inbox (
    classroom_id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    sealed BLOB NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);
