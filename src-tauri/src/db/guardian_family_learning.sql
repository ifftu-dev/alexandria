-- Family learning and per-recipient guardian access schema (migration 68).
--
-- Rebuilds `guardian_links` to allow per-recipient `paused` links, fresh-start
-- watermarks (`linked_from`, `resume_from`), a strictly local private pause
-- reason (`pause_reason_private`), and recipient link labels (`linked_adult`),
-- preserving any existing rows and foreign-key children atomically.
--
-- Creates all 14 family-learning tables needed by the specification. None of
-- these tables are added to `domain::sync::SYNCABLE_TABLES`.

CREATE TABLE _m68_guardian_activity_rows AS SELECT * FROM guardian_activity_rows;
CREATE TEMP TABLE _m68_deliveries AS SELECT * FROM guardian_approval_deliveries;
CREATE TEMP TABLE _m68_requests AS SELECT * FROM guardian_ward_requests;
CREATE TABLE _m68_guardian_links AS SELECT * FROM guardian_links;

DROP TABLE guardian_activity_rows;
DROP TABLE guardian_links;

CREATE TABLE guardian_links (
    id TEXT PRIMARY KEY,
    side TEXT NOT NULL CHECK (side IN ('ward','guardian')),
    peer_did TEXT NOT NULL,
    peer_stake_address TEXT,
    peer_peer_id TEXT,
    peer_display_name TEXT,
    shared_key BLOB NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending','active','paused','revoked')),
    guardian_vc_id TEXT,
    revoke_pending INTEGER NOT NULL DEFAULT 0,
    access_revision INTEGER NOT NULL DEFAULT 0,
    invite_code_hash TEXT,
    child_birthdate TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_sync_at TEXT,
    linked_from TEXT,
    boundary_items TEXT CHECK (boundary_items IS NULL OR json_valid(boundary_items)),
    paused_at TEXT,
    resume_from TEXT,
    pause_reason_private TEXT,
    link_label TEXT NOT NULL DEFAULT 'linked_adult'
);

INSERT INTO guardian_links (
    id, side, peer_did, peer_stake_address, peer_peer_id, peer_display_name,
    shared_key, status, guardian_vc_id, invite_code_hash, child_birthdate,
    created_at, updated_at, last_sync_at, linked_from, link_label
)
SELECT
    id, side, peer_did, peer_stake_address, peer_peer_id, peer_display_name,
    shared_key, status, guardian_vc_id, invite_code_hash, child_birthdate,
    created_at, updated_at, last_sync_at, created_at, 'linked_adult'
FROM _m68_guardian_links;

CREATE TRIGGER guardian_access_revision
AFTER UPDATE OF status, resume_from ON guardian_links
WHEN OLD.status != NEW.status OR OLD.resume_from IS NOT NEW.resume_from
BEGIN
    UPDATE guardian_links SET access_revision = OLD.access_revision + 1 WHERE id = NEW.id;
END;

CREATE TABLE guardian_activity_rows (
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    table_name TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (link_id, table_name, entity_id)
);

INSERT INTO guardian_activity_rows (link_id, table_name, entity_id, payload_json, updated_at)
SELECT link_id, table_name, entity_id, payload_json, updated_at
FROM _m68_guardian_activity_rows;

-- Dropping the old parent cascaded to these per-link approval records.
INSERT INTO guardian_approval_deliveries SELECT * FROM _m68_deliveries;
INSERT INTO guardian_ward_requests SELECT * FROM _m68_requests;
DROP TABLE _m68_deliveries;
DROP TABLE _m68_requests;
DROP TABLE _m68_guardian_activity_rows;
DROP TABLE _m68_guardian_links;

-- Ward side: per-recipient outbound delivery queue with idempotency keys.
-- Authorization is rechecked before every send; uncertain items are held and
-- revoked/paused routine copies are discarded without affecting other links.
CREATE TABLE guardian_outbox (
    id TEXT PRIMARY KEY,
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    idempotency_key TEXT NOT NULL,
    item_kind TEXT NOT NULL CHECK (item_kind IN (
        'activity_item',
        'share_item',
        'pause_notice',
        'resume_notice',
        'learner_response',
        'help_request'
    )),
    source_entity_id TEXT,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','held','delivered','discarded')),
    auth_state TEXT NOT NULL DEFAULT 'authorized' CHECK (auth_state IN ('authorized','uncertain','revoked','paused')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    delivered_at TEXT,
    UNIQUE (link_id, idempotency_key)
);
CREATE INDEX idx_guardian_outbox_link_status
    ON guardian_outbox(link_id, status, created_at);

-- Ward side: per-attempt locked disclosure terms established before the first
-- answer. Later setting changes affect future attempts only.
CREATE TABLE guardian_attempt_audiences (
    attempt_id TEXT PRIMARY KEY NOT NULL
);

-- A caller which records an answer without choosing an audience chooses nobody.
-- Remember that choice even if the learner later clears their draft.
CREATE TRIGGER guardian_freeze_attempt_audience
AFTER UPDATE OF draft_answers_json, submitted_at, graded_at ON assessment_attempts
WHEN NEW.submitted_at IS NOT NULL OR NEW.graded_at IS NOT NULL
     OR (NEW.draft_answers_json IS NOT NULL AND NEW.draft_answers_json != '[]')
BEGIN
    INSERT OR IGNORE INTO guardian_attempt_audiences VALUES (NEW.id);
END;

CREATE TRIGGER guardian_freeze_adaptive_audience
AFTER UPDATE OF submission_json ON attempt_items
WHEN NEW.submission_json IS NOT NULL
BEGIN
    INSERT OR IGNORE INTO guardian_attempt_audiences VALUES (NEW.attempt_id);
END;

CREATE TABLE guardian_assessment_disclosures (
    id TEXT PRIMARY KEY,
    attempt_id TEXT NOT NULL,
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    disclosure_scope TEXT NOT NULL CHECK (disclosure_scope IN (
        'none',
        'outcome_only',
        'outcome_and_feedback',
        'outcome_and_evidence'
    )),
    is_practice INTEGER NOT NULL DEFAULT 0 CHECK (is_practice IN (0, 1)),
    preview_summary TEXT NOT NULL DEFAULT '',
    locked_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (attempt_id, link_id)
);
CREATE INDEX idx_guardian_assessment_disclosures_attempt
    ON guardian_assessment_disclosures(attempt_id);

-- Ward side: explicit one-time item shares routed solely to selected adults.
CREATE TABLE guardian_shares (
    id TEXT PRIMARY KEY,
    share_group_id TEXT NOT NULL,
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    item_kind TEXT NOT NULL CHECK (item_kind IN (
        'drawing',
        'note',
        'attempt',
        'work_sample',
        'activity_response'
    )),
    source_id TEXT,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    learner_words TEXT,
    help_style TEXT CHECK (help_style IS NULL OR help_style IN (
        'let_me_try_first',
        'work_it_out_with_me',
        'just_showing'
    )),
    attachment_cid TEXT,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    delivery_status TEXT NOT NULL DEFAULT 'waiting_for_connection' CHECK (delivery_status IN (
        'waiting_for_connection',
        'delivered',
        'seen',
        'discarded'
    )),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    delivered_at TEXT,
    seen_at TEXT
);
CREATE INDEX idx_guardian_shares_link
    ON guardian_shares(link_id, created_at);

-- Guardian side: sanitized, idempotent per-link received items.
CREATE TABLE guardian_activity_items (
    id TEXT PRIMARY KEY,
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    idempotency_key TEXT NOT NULL,
    item_kind TEXT NOT NULL CHECK (item_kind IN (
        'enrollment',
        'course',
        'progress',
        'assessment_outcome',
        'submission_outcome',
        'classroom',
        'share_item',
        'learner_response',
        'pause_notice',
        'resume_notice',
        'help_request'
    )),
    source_entity_id TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    summary TEXT NOT NULL DEFAULT '',
    evidence_level TEXT NOT NULL DEFAULT 'summary' CHECK (evidence_level IN (
        'summary',
        'score_only',
        'feedback',
        'evidence',
        'shared_item',
        'notice',
        'help_request'
    )),
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    occurred_at TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now')),
    seen_at TEXT,
    UNIQUE (link_id, idempotency_key)
);
CREATE INDEX idx_guardian_activity_items_link_occurred
    ON guardian_activity_items(link_id, occurred_at DESC);

-- Child notebook visual identity (consistent cover, colour, pattern, story).
CREATE TABLE guardian_child_identities (
    child_key TEXT PRIMARY KEY,
    link_id TEXT REFERENCES guardian_links(id) ON DELETE SET NULL,
    local_profile_id TEXT,
    display_name TEXT NOT NULL,
    cover_preset TEXT NOT NULL DEFAULT 'paper_fox',
    cover_image_cid TEXT,
    cover_story TEXT NOT NULL DEFAULT '',
    accent_color TEXT NOT NULL DEFAULT 'copper',
    chart_pattern TEXT NOT NULL DEFAULT 'solid' CHECK (chart_pattern IN ('solid','striped','dotted')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Offline-first family planner: one entry, one materials list, one duration.
CREATE TABLE family_activities (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    scheduled_day TEXT NOT NULL,
    duration_minutes INTEGER NOT NULL DEFAULT 15 CHECK (duration_minutes >= 0),
    materials_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(materials_json)),
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned','in_progress','ended')),
    evidence_ref TEXT,
    guardian_guide TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at TEXT
);
CREATE INDEX idx_family_activities_day
    ON family_activities(scheduled_day);

-- Separate per-child roles, learner responses, and completion outcomes for one activity.
CREATE TABLE family_activity_participants (
    activity_id TEXT NOT NULL REFERENCES family_activities(id) ON DELETE CASCADE,
    child_key TEXT NOT NULL,
    display_order INTEGER NOT NULL DEFAULT 0,
    role_title TEXT NOT NULL DEFAULT '',
    role_prompt TEXT NOT NULL DEFAULT '',
    completion_state TEXT NOT NULL DEFAULT 'open' CHECK (completion_state IN ('open','finished','come_back_later')),
    learner_response TEXT CHECK (learner_response IS NULL OR learner_response IN (
        'come_back_later',
        'ask_for_help',
        'done_for_today'
    )),
    learner_note TEXT,
    responded_at TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (activity_id, child_key)
);

-- Guardian dated observations, stored separately from the child's own words.
CREATE TABLE guardian_observations (
    id TEXT PRIMARY KEY,
    child_key TEXT NOT NULL,
    activity_id TEXT REFERENCES family_activities(id) ON DELETE SET NULL,
    observed_on TEXT NOT NULL,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_guardian_observations_child
    ON guardian_observations(child_key, observed_on DESC);

-- Learning goals with explicit authorship and mutual acceptance state.
CREATE TABLE family_goals (
    id TEXT PRIMARY KEY,
    child_key TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    skill_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(skill_ids_json)),
    authorship TEXT NOT NULL CHECK (authorship IN ('learner_personal','adult_assigned','shared')),
    proposed_by TEXT NOT NULL CHECK (proposed_by IN ('learner','guardian')),
    learner_accepted INTEGER NOT NULL DEFAULT 0 CHECK (learner_accepted IN (0, 1)),
    guardian_accepted INTEGER NOT NULL DEFAULT 0 CHECK (guardian_accepted IN (0, 1)),
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('proposed','active','completed','retired')),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_family_goals_child
    ON family_goals(child_key, status);

-- Strictly private learner "Ask me again" recall queue. Never leaves the notebook.
CREATE TABLE learner_saved_questions (
    id TEXT PRIMARY KEY,
    question_text TEXT NOT NULL,
    lesson_ref TEXT,
    course_id TEXT,
    element_id TEXT,
    recall_due_at TEXT,
    last_recalled_at TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','retired')),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Child safety: hosts blocked by the learner from sending future room invitations.
CREATE TABLE blocked_hosts (
    host_id TEXT PRIMARY KEY,
    host_display_name TEXT,
    reason TEXT,
    blocked_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Child safety: guardian approval required for new tutors or live rooms.
CREATE TABLE tutor_room_approvals (
    id TEXT PRIMARY KEY,
    room_id TEXT,
    host_id TEXT NOT NULL,
    host_display_name TEXT,
    link_id TEXT REFERENCES guardian_links(id) ON DELETE SET NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','declined','revoked')),
    requested_at TEXT NOT NULL DEFAULT (datetime('now')),
    decided_at TEXT
);
CREATE INDEX idx_tutor_room_approvals_host
    ON tutor_room_approvals(host_id, status);

-- Child safety: family contacts vs organisation-managed verified independent contacts.
CREATE TABLE safety_contacts (
    id TEXT PRIMARY KEY,
    contact_kind TEXT NOT NULL CHECK (contact_kind IN ('family','verified_independent')),
    display_name TEXT NOT NULL,
    organisation_name TEXT,
    peer_did TEXT,
    peer_id TEXT,
    link_id TEXT REFERENCES guardian_links(id) ON DELETE SET NULL,
    managed_by TEXT NOT NULL CHECK (managed_by IN ('guardian','organisation')),
    verified INTEGER NOT NULL DEFAULT 0 CHECK (verified IN (0, 1)),
    delivery_tested INTEGER NOT NULL DEFAULT 0 CHECK (delivery_tested IN (0, 1)),
    delivery_tested_at TEXT,
    available INTEGER NOT NULL DEFAULT 1 CHECK (available IN (0, 1)),
    external_help_guidance TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Child safety: help requests with honest delivery states and independent-route isolation.
CREATE TABLE safety_help_requests (
    id TEXT PRIMARY KEY,
    contact_id TEXT NOT NULL REFERENCES safety_contacts(id) ON DELETE RESTRICT,
    recipient_kind TEXT NOT NULL CHECK (recipient_kind IN ('family','verified_independent')),
    link_id TEXT REFERENCES guardian_links(id) ON DELETE SET NULL,
    message_text TEXT NOT NULL,
    delivery_status TEXT NOT NULL DEFAULT 'waiting_for_connection' CHECK (delivery_status IN (
        'waiting_for_connection',
        'delivered',
        'seen'
    )),
    is_simulated_pilot INTEGER NOT NULL DEFAULT 0 CHECK (is_simulated_pilot IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    delivered_at TEXT,
    seen_at TEXT
);
CREATE INDEX idx_safety_help_requests_contact
    ON safety_help_requests(contact_id, created_at DESC);
