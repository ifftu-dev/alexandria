-- Classroom people are known by their short-form did:peer:4, and classroom
-- traffic is encrypted with a per-classroom group key. See
-- `crate::classroom::sync` and `crate::classroom::keys`.
--
-- Classrooms held before this point name people another way; they are
-- removed rather than carried over.
DELETE FROM classroom_messages;
DELETE FROM classroom_calls;
DELETE FROM classroom_channels;
DELETE FROM classroom_join_requests;
DELETE FROM classroom_members;
DELETE FROM classroom_member_events;
DELETE FROM classroom_outbox;
DELETE FROM classroom_inbox;
DELETE FROM classroom_joins;
DELETE FROM classrooms;

DROP VIEW meaning_documents;
DROP INDEX idx_members_address;
DROP INDEX idx_join_req_address;
DROP INDEX idx_join_requests_unique_pending;

ALTER TABLE classrooms RENAME COLUMN owner_address TO owner_did;
ALTER TABLE classroom_members RENAME COLUMN stake_address TO did;
ALTER TABLE classroom_members DROP COLUMN x25519_public_key;
-- On the owner's device: the long-form did:peer:4 a member last proved
-- their key with, so a new group key can be sealed to them.
ALTER TABLE classroom_members ADD COLUMN did_document TEXT;
ALTER TABLE classroom_join_requests RENAME COLUMN stake_address TO did;
ALTER TABLE classroom_messages RENAME COLUMN sender_address TO sender_did;
ALTER TABLE classroom_member_events RENAME COLUMN stake_address TO did;

CREATE INDEX idx_members_did ON classroom_members(did);
CREATE INDEX idx_members_signing_key ON classroom_members(classroom_id, signing_key);
CREATE INDEX idx_join_req_did ON classroom_join_requests(did);
CREATE UNIQUE INDEX idx_join_requests_unique_pending ON classroom_join_requests(classroom_id, did) WHERE status = 'pending';

-- Every version of each classroom's group key this device holds. The
-- newest encrypts what this device sends; older ones open only what was
-- sent under them.
DROP TABLE classroom_group_keys;
CREATE TABLE classroom_group_keys (
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    key_version INTEGER NOT NULL CHECK (key_version > 0),
    group_key BLOB NOT NULL CHECK (length(group_key) = 32),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (classroom_id, key_version)
);

-- Classroom visibility follows this profile's DID.
CREATE VIEW meaning_documents AS
SELECT d.rowid AS document_id, d.kind, d.entry_id, d.title,
    d.title || CASE WHEN trim(coalesce(s.description, c.description, a.description, r.description, '')) = ''
        THEN '' ELSE '. ' || trim(coalesce(s.description, c.description, a.description, r.description)) END AS passage
FROM keyword_documents d
LEFT JOIN skills s ON d.kind = 'skill' AND s.id = d.entry_id
LEFT JOIN courses c ON d.kind = 'course' AND c.id = d.entry_id
LEFT JOIN catalog a ON d.kind = 'catalog' AND a.course_id = d.entry_id
LEFT JOIN classrooms r ON d.kind = 'classroom' AND r.id = d.entry_id
WHERE d.kind <> 'classroom' OR (r.status = 'active' AND EXISTS (
    SELECT 1 FROM classroom_members m
    JOIN app_settings own ON own.key = 'identity.local_did' AND own.value = m.did
    WHERE m.classroom_id = r.id
));
