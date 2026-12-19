-- Codes from before the tracker cannot be shown again; they are disposable.
DELETE FROM guardian_pending_invites WHERE offer_id IS NULL;
-- Learner side: the code itself until an adult uses it, which link and device
-- the adult's offer came from, whether the adult's device came back after the
-- offer, and when the two devices last exchanged anything.
ALTER TABLE guardian_pending_invites ADD COLUMN code TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_link_id TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_peer_id TEXT;
ALTER TABLE guardian_pending_invites ADD COLUMN offer_seen INTEGER NOT NULL DEFAULT 0;
ALTER TABLE guardian_pending_invites ADD COLUMN peer_seen_at TEXT;
-- Both sides: when the other device was last heard from on this link, and when
-- the link became active here. Adult side: when the learner's device first
-- confirmed it holds the offer.
ALTER TABLE guardian_links ADD COLUMN peer_seen_at TEXT;
ALTER TABLE guardian_links ADD COLUMN activated_at TEXT;
ALTER TABLE guardian_links ADD COLUMN offer_seen_at TEXT;
