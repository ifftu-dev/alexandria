-- Universal notebook anchors, AI chat note/notebook bindings, and P2P anonymous
-- video replay/note hotspot bucket counts.

-- 1. Structured anchor metadata on course_notes (reusing existing
--    video_timestamp_seconds INTEGER from baseline schema).
ALTER TABLE course_notes ADD COLUMN anchor_kind TEXT
    CHECK (anchor_kind IS NULL OR anchor_kind IN ('course', 'element', 'subscreen', 'video_timestamp'));
ALTER TABLE course_notes ADD COLUMN anchor_label TEXT;
ALTER TABLE course_notes ADD COLUMN anchor_subscreen TEXT;

-- 2. Extend chat_bindings so learners can attach individual notes or their
--    entire notebook (or a single course's notes) as AI chat context.
CREATE TABLE chat_bindings_v2 (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('lesson', 'goal', 'note', 'notebook')),
    course_id TEXT NOT NULL,
    element_id TEXT NOT NULL,
    label TEXT NOT NULL,
    created_at TEXT NOT NULL,
    CHECK ((kind = 'lesson' AND course_id != '') OR (kind = 'goal' AND course_id = '') OR kind IN ('note', 'notebook')),
    UNIQUE (thread_id, kind, course_id, element_id)
);
INSERT INTO chat_bindings_v2 (id, thread_id, kind, course_id, element_id, label, created_at)
SELECT id, thread_id, kind, course_id, element_id, label, created_at FROM chat_bindings;
DROP TABLE chat_bindings;
ALTER TABLE chat_bindings_v2 RENAME TO chat_bindings;

-- 3. Anonymous quantized video bucket signals (watch/replay & note hotspots).
--    sender_token is an unlinkable per-(sender, course, element) BLAKE3 hash so
--    no learner identity or note text is ever stored or shared.
CREATE TABLE video_bucket_signals (
    course_id TEXT NOT NULL,
    element_id TEXT NOT NULL,
    signal_kind TEXT NOT NULL CHECK (signal_kind IN ('watch', 'note')),
    bucket_index INTEGER NOT NULL CHECK (bucket_index >= 0 AND bucket_index < 100),
    sender_token TEXT NOT NULL,
    is_local INTEGER NOT NULL DEFAULT 0,
    recorded_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (course_id, element_id, signal_kind, bucket_index, sender_token)
);
CREATE INDEX idx_video_bucket_signals_lookup
    ON video_bucket_signals (course_id, element_id, signal_kind, bucket_index);
