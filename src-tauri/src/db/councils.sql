-- Test councils: signed public records, the councils they belong to, and what
-- followed councils changed on this device. Replaces the display-only demo
-- council. See `crate::council`.
DROP TABLE demo_governance_comments;
DROP TABLE demo_governance_votes;
DROP TABLE demo_governance_proposals;
DROP TABLE demo_governance_people;

CREATE TABLE councils (
    id TEXT PRIMARY KEY,                                  -- hash of the charter all five members signed
    charter_json TEXT NOT NULL CHECK (json_valid(charter_json)),
    state TEXT NOT NULL CHECK (state IN ('available', 'following', 'forgotten'))
);

-- Append only. A council's state is always computed from these.
CREATE TABLE council_records (
    id TEXT PRIMARY KEY,                                  -- hash of the signed bytes
    council_id TEXT NOT NULL REFERENCES councils(id) ON DELETE CASCADE,
    actor TEXT NOT NULL,
    at INTEGER NOT NULL,
    record_json TEXT NOT NULL CHECK (json_valid(record_json))
);
CREATE INDEX idx_council_records_council ON council_records(council_id, at, id);

-- Skills and subjects a followed council added to this device's skill map.
-- `hidden` marks one whose council is no longer followed: the row stays, so
-- goals and credentials that name it still read well, but nothing lists it.
CREATE TABLE council_taxonomy (
    item_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('skill', 'subject')),
    council_id TEXT NOT NULL,
    hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1))
);

-- Pass marks set by followed councils. The bank keeps its own mark.
CREATE TABLE council_pass_marks (
    bank_id TEXT PRIMARY KEY,
    pass_threshold REAL NOT NULL CHECK (pass_threshold > 0 AND pass_threshold <= 1),
    council_id TEXT NOT NULL
);
