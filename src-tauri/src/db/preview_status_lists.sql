CREATE TABLE credential_status_lists (
    list_id TEXT PRIMARY KEY,                            -- issuer's list identifier
    issuer_did TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,                  -- local change counter for lists issued here
    status_purpose TEXT NOT NULL DEFAULT 'revocation',
    bits BLOB NOT NULL,                                  -- Bitstring Status List bitmap, most significant bit first
    bit_length INTEGER NOT NULL DEFAULT 0,
    document TEXT,                                       -- the issuer's signed BitstringStatusListCredential for these bits; NULL until signed or received
    issued_here INTEGER NOT NULL DEFAULT 1 CHECK (issued_here IN (0, 1)), -- 0 for a list received by gossip or fetch
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
