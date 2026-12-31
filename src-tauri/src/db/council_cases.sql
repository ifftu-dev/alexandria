-- Copying reports to test councils. The statements themselves stay encrypted
-- in council_records; these hold the keys this profile has and what followed
-- councils ruled. See `crate::council::cases`.
CREATE TABLE council_cases (
    case_id TEXT PRIMARY KEY,
    council_id TEXT NOT NULL REFERENCES councils(id) ON DELETE CASCADE,
    case_key TEXT,                                        -- NULL until this person is given it, or it is published
    offers INTEGER NOT NULL DEFAULT 0,                    -- records that hand the key to someone
    tried INTEGER NOT NULL DEFAULT 0,                     -- how many of them this profile has tried to open
    public INTEGER NOT NULL DEFAULT 0 CHECK (public IN (0, 1)),
    review_json TEXT CHECK (review_json IS NULL OR json_valid(review_json)) -- own review, until all three open
);
CREATE INDEX idx_council_cases_council ON council_cases(council_id);
CREATE INDEX idx_council_records_actor ON council_records(council_id, actor);

-- Courses a followed council ruled were copied without credit. Out of search
-- and closed to new learners, except in a later version a reviewer accepted.
CREATE TABLE council_course_stops (
    case_id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL,
    cited_cid TEXT NOT NULL,                              -- the version the ruling is about
    cleared INTEGER NOT NULL CHECK (cleared IN (0, 1))    -- 1 when only that version is stopped
);
CREATE INDEX idx_council_course_stops_course ON council_course_stops(course_id);

-- The stopped courses this person neither wrote nor ever joined.
CREATE VIEW council_stopped_courses AS
SELECT s.course_id FROM council_course_stops s
 WHERE (s.cleared = 0
    OR s.cited_cid = (SELECT content_cid FROM courses WHERE id = s.course_id)
    OR s.cited_cid = (SELECT content_cid FROM catalog WHERE course_id = s.course_id))
   AND NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.course_id = s.course_id)
   AND NOT EXISTS (SELECT 1 FROM courses c JOIN local_identity i ON i.stake_address = c.author_address
                    WHERE i.id = 1 AND c.id = s.course_id);
