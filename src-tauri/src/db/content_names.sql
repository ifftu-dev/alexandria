-- Names that travel with content, so cards can say who teaches, wrote or
-- hosted something without a network round trip. See `crate::domain::people`.
ALTER TABLE courses ADD COLUMN author_username TEXT;
ALTER TABLE courses ADD COLUMN co_instructors_json TEXT
    CHECK (co_instructors_json IS NULL OR json_valid(co_instructors_json));
ALTER TABLE discussion_items ADD COLUMN author_display_name TEXT;
ALTER TABLE discussion_items ADD COLUMN author_username TEXT;
ALTER TABLE tutoring_sessions ADD COLUMN host_did TEXT;
ALTER TABLE tutoring_sessions ADD COLUMN host_display_name TEXT;
ALTER TABLE tutoring_sessions ADD COLUMN participant_names_json TEXT
    CHECK (participant_names_json IS NULL OR json_valid(participant_names_json));
