-- Demo governance for test networks: one local council deciding two kinds of
-- proposal. Everything here is display-only demo data on this device: never
-- synced, published or anchored, and it never changes the real skill map or
-- pass marks. Removable in one change together with `crate::demo_governance`.
CREATE TABLE demo_governance_people (
    id TEXT PRIMARY KEY,
    display_name TEXT,
    username TEXT,
    is_you INTEGER NOT NULL DEFAULT 0 CHECK (is_you IN (0, 1)),
    seat INTEGER UNIQUE CHECK (seat IS NULL OR seat BETWEEN 1 AND 5),
    joined_at INTEGER NOT NULL
);

CREATE TABLE demo_governance_proposals (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('taxonomy', 'pass_mark')),
    change_json TEXT NOT NULL CHECK (json_valid(change_json)),
    summary TEXT NOT NULL CHECK (length(summary) BETWEEN 1 AND 2000),
    proposer_id TEXT NOT NULL REFERENCES demo_governance_people(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    voting_opens_at INTEGER NOT NULL,
    voting_closes_at INTEGER NOT NULL,
    outcome TEXT CHECK (outcome IS NULL OR outcome IN ('passed', 'rejected')),
    CHECK (created_at <= voting_opens_at AND voting_opens_at <= voting_closes_at)
);

CREATE TABLE demo_governance_votes (
    proposal_id TEXT NOT NULL REFERENCES demo_governance_proposals(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES demo_governance_people(id) ON DELETE CASCADE,
    ballot TEXT NOT NULL CHECK (ballot IN ('for', 'against', 'abstain')),
    cast_at INTEGER NOT NULL,
    PRIMARY KEY (proposal_id, person_id)
);

CREATE TABLE demo_governance_comments (
    id TEXT PRIMARY KEY,
    proposal_id TEXT NOT NULL REFERENCES demo_governance_proposals(id) ON DELETE CASCADE,
    parent_id TEXT REFERENCES demo_governance_comments(id) ON DELETE CASCADE,
    author_id TEXT NOT NULL REFERENCES demo_governance_people(id) ON DELETE CASCADE,
    body TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 4000),
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_demo_governance_comments_proposal ON demo_governance_comments(proposal_id, created_at);
