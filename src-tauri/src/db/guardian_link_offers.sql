-- Unconsumed codes from a previous version predate the named-adult preview.
DELETE FROM guardian_pending_invites;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_id TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_name TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_did TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_digest TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN confirmed INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX guardian_offer_ids ON guardian_pending_invites(offer_id);
