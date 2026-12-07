-- What the search palette remembers, on this device only: searches that led
-- somewhere and the items opened from it. Never device-synced, never in the
-- guardian allowlist. See `crate::search_history`.
CREATE TABLE search_history (
    id TEXT PRIMARY KEY,
    entry TEXT NOT NULL CHECK (entry IN ('search', 'item')),
    surface TEXT,
    query TEXT,
    query_key TEXT,
    item_kind TEXT,
    title TEXT,
    subtitle TEXT,
    icon TEXT,
    route TEXT,
    used_at INTEGER NOT NULL,
    CHECK (
        (entry = 'search'
            AND surface IS NOT NULL AND query IS NOT NULL AND query_key IS NOT NULL
            AND item_kind IS NULL AND title IS NULL AND subtitle IS NULL
            AND icon IS NULL AND route IS NULL)
        OR (entry = 'item'
            AND item_kind IS NOT NULL AND title IS NOT NULL AND route IS NOT NULL
            AND surface IS NULL AND query IS NULL AND query_key IS NULL)
    )
);
CREATE UNIQUE INDEX idx_search_history_query
    ON search_history(surface, query_key) WHERE entry = 'search';
CREATE INDEX idx_search_history_used ON search_history(entry, used_at);

-- Drop the old synced cache when an existing profile opens.
DELETE FROM app_settings WHERE key = 'ui.omni_recents';
