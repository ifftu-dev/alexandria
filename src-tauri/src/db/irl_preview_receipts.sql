-- Preview verification receipts for IRL Review activities, keyed by
-- (element_id, config_hash). Any edit to assessment-significant fields changes
-- config_hash and invalidates prior verification until re-previewed.
CREATE TABLE plugin_irl_preview_receipts (
    element_id TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    learner_previewed_at TEXT,
    reviewer_previewed_at TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (element_id, config_hash)
);
