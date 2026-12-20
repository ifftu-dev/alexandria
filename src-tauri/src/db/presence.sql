-- Online status ("presence dots"). See `crate::presence`.
--
-- The newest status heard from each person, already rounded by their own
-- device to the precision they allow. Device-local: never synced, never in a
-- guardian payload.
CREATE TABLE presence_peers (
    did TEXT PRIMARY KEY,
    state TEXT NOT NULL CHECK (state IN ('open', 'away')),
    -- While open: how the last seen shows if the heartbeats stop.
    lapse_kind TEXT CHECK (lapse_kind IN ('roughly', 'recently', 'exact')),
    -- While away: the last seen, or NULL when it is hidden.
    seen_kind TEXT CHECK (seen_kind IN ('roughly', 'recently', 'exact')),
    seen_at INTEGER,
    open_until INTEGER,
    sent_at INTEGER NOT NULL,
    received_at INTEGER NOT NULL
);
CREATE INDEX idx_presence_peers_received ON presence_peers(received_at);

-- What a guardian chose for a supervised learner's status. On the guardian's
-- side: the choice and whether the learner's device has it. On the learner's
-- side: the choice as received, kept only when newer.
ALTER TABLE guardian_links ADD COLUMN presence_audience TEXT
    CHECK (presence_audience IN ('shared', 'guardian', 'nobody'));
ALTER TABLE guardian_links ADD COLUMN presence_last_seen TEXT
    CHECK (presence_last_seen IN ('hidden', 'recently', 'roughly', 'exact'));
ALTER TABLE guardian_links ADD COLUMN presence_rules_at INTEGER;
ALTER TABLE guardian_links ADD COLUMN presence_rules_sent INTEGER NOT NULL DEFAULT 0;
