-- `key_registry` stores hash-verified long-form `did:peer:4` documents keyed
-- by their 57-character short-form `did:peer:4zQm...` identifier.
--
-- A row can never alter how a DID resolves: the verifier always recomputes
-- SHA2-256 over the encoded document and refuses any mismatch.
DROP INDEX idx_key_registry_active;
DROP INDEX idx_key_registry_did_valid_from;
DROP TABLE key_registry;
CREATE TABLE key_registry (
    did TEXT NOT NULL PRIMARY KEY,
    long_did TEXT NOT NULL CHECK (long_did LIKE 'did:peer:4zQm%:z%')
);
