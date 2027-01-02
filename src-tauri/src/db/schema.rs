//! The baseline schema.
//!
//! One migration creates the whole schema. It is not a concatenation of the
//! 94 migrations it replaces: those were replayed into a database, the result
//! was dumped, and the dead tables and columns were removed from that dump, so
//! what follows is what the old chain actually produced rather than a reading
//! of its SQL. Parity was checked table by table — columns with their types,
//! nullability, defaults and primary keys, plus every foreign key, index
//! definition, trigger and view — and differed only by the deliberate
//! omissions below.
//!
//! What is deliberately absent, because the code that gave it authority was
//! deleted in D01 and D02:
//!
//! * the credential challenge and escrow tables, and plugin attestations and
//!   advisories — retired authority, and a stored row granted nothing even
//!   before the tables went;
//! * the Sentinel kill switch, weights blocklist and priors, and integrity
//!   attestations;
//! * the on-chain governance queue and the local governance DAO, proposal and
//!   election tables. `governance_genesis_trust_anchors` stays: genesis trust
//!   anchors are current, not retired;
//! * `bank_questions` and `question_bank_versions`, superseded by
//!   `assessment_items`, which is what an attempt actually draws from;
//! * `local_identity.account_role`, superseded by the `account_roles` set, and
//!   the CIP-68 columns on `reputation_snapshots` — `policy_id`,
//!   `ref_asset_name`, `user_asset_name`, `snapshot_format` and
//!   `snapshot_scope` — whose minting path is deleted.
//!
//! The runner is unchanged and still applies migrations atomically, one
//! transaction each. A fresh baseline is a starting point, not permission to
//! stop managing schema change.
//!
//! An old database is NOT upgraded to this schema. Disposable pre-launch data
//! is what makes that acceptable; the identity check in [`crate::db`] refuses
//! an unrecognised schema family with an actionable message rather than
//! migrating it or deleting it.

/// Every migration, in order. The baseline is number 1 and, for now, the only
/// entry; later schema changes append here and are applied on top.
pub const MIGRATIONS: &[(i64, &str, &str)] = &[
    (1, "baseline", MIGRATION_001_BASELINE),
    // Instructor studio: authoring documents, connection secrets, course tutor
    // policies, tutor threads and lesson feedback. Owned by the studio crate
    // so its tables and the code that reads them change together.
    (2, "instructor_studio", alexandria_studio::store::SCHEMA),
    (3, "private_personhood_receipts", MIGRATION_003_PERSONHOOD),
    (4, "decision_shadow_samples", "CREATE TABLE decision_shadow_samples (id TEXT PRIMARY KEY, created_at INTEGER NOT NULL, sample TEXT NOT NULL);"),
    (5, "assessment_submission", MIGRATION_005_ASSESSMENT),
    (6, "demo_opinion_examples", "CREATE TABLE demo_opinion_examples (id TEXT PRIMARY KEY, subject_field_id TEXT NOT NULL REFERENCES subject_fields(id), title TEXT NOT NULL, summary TEXT NOT NULL, video_cid TEXT NOT NULL, duration_seconds INTEGER NOT NULL);"),
    (7, "opinion_threads", include_str!("discussions.sql")),
    (8, "tutoring_presence", "ALTER TABLE tutoring_sessions ADD COLUMN room_id TEXT; ALTER TABLE tutoring_sessions ADD COLUMN last_occupied_at INTEGER; CREATE TABLE tutoring_presence (room_id TEXT NOT NULL,node_id TEXT NOT NULL,present INTEGER NOT NULL,seen_at INTEGER NOT NULL,PRIMARY KEY(room_id,node_id)); CREATE INDEX idx_tutoring_room ON tutoring_sessions(room_id);"),
    (9, "developer_discussion_drafts", "CREATE TABLE developer_discussion_drafts (id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL);"),
    // Proposal-style developer drafts are bound to the subject field they
    // propose for, so the composer can preselect it. Older drafts stay unbound.
    (10, "developer_draft_subject_field", "ALTER TABLE developer_discussion_drafts ADD COLUMN subject_field_id TEXT REFERENCES subject_fields(id);"),
    // The learner's own record of interview invitations and offers they
    // answered, with the exact signed message. The directory holds the
    // organisation's copy; this one is theirs.
    (11, "hiring_responses", "CREATE TABLE hiring_responses (id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK (kind IN ('interview','offer')), directory_url TEXT NOT NULL, organization TEXT NOT NULL, role_label TEXT NOT NULL, decision TEXT NOT NULL, chosen_slot INTEGER, meeting_url TEXT, responded_at TEXT NOT NULL, payload_json TEXT NOT NULL);"),
    // A status list whose id is a URL is served by that host, and the host
    // only knows what this device has pushed to it. `published_version` is
    // the last version the host acknowledged; a list whose `version` is
    // ahead of it is awaiting publication.
    (12, "status_list_publication", "ALTER TABLE credential_status_lists ADD COLUMN published_version INTEGER NOT NULL DEFAULT 0;"),
    // A learner may choose the sponsor role they are assessing for before an
    // attempt starts, so the role's camera requirement is enforced up front
    // rather than discovered at issuance. Also gives sponsors a per-role
    // attempt list to issue from.
    (13, "attempt_role_target", MIGRATION_013_ATTEMPT_ROLE_TARGET),
    // Device attestation (App Attest / Play Integrity) captured for a
    // Sentinel session; verified again at issuance before a credential may
    // claim `device_attested`.
    (14, "session_device_attestation", MIGRATION_014_DEVICE_ATTESTATION),
    // Organisations: the descriptor each one publishes on its domain, cached
    // so every request does not refetch it, and the access the learner has
    // granted, with what was last sent under each grant.
    (15, "organisation_access", MIGRATION_015_ORGANISATION_ACCESS),
    // An interview session can be a seat on an organisation's panel in
    // Alexandria Cloud: where to reach it, which interview and seat, and the
    // panelist's token for that seat.
    (16, "interview_panel_link", MIGRATION_016_INTERVIEW_PANEL_LINK),
    // The candidate's own copy of each integrity result they sent an
    // organisation: what they signed, and where it went.
    (17, "interview_integrity_reports", MIGRATION_017_INTERVIEW_INTEGRITY),
    // What each call is for (tutoring, classroom, interview seat or
    // candidate, assistant, plugin) and the thing it belongs to.
    (18, "call_kinds", MIGRATION_018_CALL_KINDS),
    // Global AI chat: threads, messages, runs, explicit attachments, prepared
    // request snapshots with content-addressed excerpts, and drafts. Queried by
    // `crate::ai_chat::store`, which includes the same file.
    (19, "ai_chat", include_str!("ai_chat.sql")),
    // Chat practice: validated questions and the learner's attempts, checked
    // locally. Practice never writes progress, credentials, or assessments.
    (20, "ai_chat_practice", include_str!("ai_chat_practice.sql")),
    // Learning memory: learner-approved preferences and observations.
    (21, "learning_memory", include_str!("ai_chat_memory.sql")),
    // Guardian approval of remote model connections for learners under 18,
    // carried over the sealed guardian link.
    (22, "ai_connection_approvals", include_str!("ai_connection_approvals.sql")),
    // Local full-text search over complete chat messages.
    (23, "ai_chat_search", include_str!("ai_chat_search.sql")),
    // Goals as chat attachments.
    (24, "ai_chat_goal_bindings", include_str!("ai_chat_goal_bindings.sql")),
    // Notes and flashcards made from chat.
    (25, "ai_chat_artifacts", include_str!("ai_chat_artifacts.sql")),
    // Course notes keep their text; deletes leave a synced tombstone.
    (26, "course_notes_body", include_str!("course_notes_body.sql")),
    // Chat may propose course notes and enrollments; declined proposals stay.
    (27, "ai_chat_actions", include_str!("ai_chat_actions.sql")),
    // What the app has told the learner about, with what it has already
    // decided not to repeat, and this device's push registration with the
    // network's Cloud. See `crate::notifications`.
    (28, "notifications", MIGRATION_028_NOTIFICATIONS),
    (29, "notification_recipient_lifecycle", include_str!("notification_recipient_lifecycle.sql")),
    (30, "notification_mutation_body", include_str!("notification_mutation_body.sql")),
    // Push failures as a translatable code plus the raw diagnostic text.
    (31, "push_error_codes", include_str!("push_error_codes.sql")),
    // Each subject field's stable atlas slot (colour and map region).
    (32, "subject_field_atlas_slot", include_str!("subject_field_atlas_slot.sql")),
    // Batched credential anchors: Merkle-root batches, per-credential
    // receipts, and cached ledger observations of anchor transactions.
    (33, "anchor_batches", include_str!("anchor_batches.sql")),
    // Sentinel probes: per-assessment probe policy, authored follow-ups and
    // variants, served probes, and verification results in the commitment
    // chain. See `crate::assessment::probes`.
    (34, "probe_contract", include_str!("probe_contract.sql")),
    // How many items each integrity session saw with response timing.
    (35, "integrity_response_items", include_str!("integrity_response_items.sql")),
    // Sentinel trust profiles: the locked profile per integrity session, the
    // inputs to its selection, consent per capability, and the policy floor
    // judged before the first item. See `crate::sentinel::trust_profile`.
    (36, "trust_profiles", include_str!("trust_profiles.sql")),
    // Follow-up questions authored per interview criterion, suggested to the
    // interviewer during the interview.
    (37, "interview_criterion_followups", include_str!("interview_criterion_followups.sql")),
    // Generated probes: the learner's consent at attempt start, the `llm`
    // probe source and each generated probe's record. See
    // `crate::assessment::llm_probe`.
    (38, "llm_probes", include_str!("llm_probes.sql")),
    // The item ids each integrity session's response tracker reported, so
    // the `process` rung counts served items, not visits.
    (39, "integrity_observed_items", include_str!("integrity_observed_items.sql")),
    // Backend flags raised before a session's chain starts, committed after
    // the trust profile selection. See `crate::sentinel::snapshots`.
    (40, "integrity_pending_flags", include_str!("integrity_pending_flags.sql")),
    // Personal key rotation is deleted: the key registry keeps only the key
    // bound to an identifier that is not self-resolving, with no validity
    // window or rotated-by link, and refuses a row without a key.
    (41, "key_registry_lookup_only", include_str!("key_registry_lookup_only.sql")),
    // A status list's copies are ordered by their own signed `validFrom`
    // (unix seconds), never by `version`, which is this device's change
    // counter for lists it issues. Set when a list is signed here or
    // received by gossip or fetch; NULL until then.
    (42, "status_list_valid_from", "ALTER TABLE credential_status_lists ADD COLUMN valid_from INTEGER;"),
    // Credential requests as verified when pulled, and the request's issuance
    // policy on an attempt started from one, so its floor and probe policy
    // apply the way a sponsor role's do. See `crate::commands::exchange`.
    (43, "exchange_requests", include_str!("exchange_requests.sql")),
    // Standards packages: each archive's hash, standard and parsed activity
    // tree, and whether the archive is a draft kept outside the served store
    // or has moved into it. See `crate::packages`.
    (44, "packages", include_str!("packages.sql")),
    // Package attempts and their run-time state, device-local, plus the
    // triggers that keep a package element from ever being graded,
    // skill-tagged or given grading configuration. See
    // `crate::packages::attempts`.
    (45, "package_attempts", include_str!("package_attempts.sql")),
    // Learning records the app writes about the learner's own activity, the
    // per-recipient outbox the sending code fills, and the creator DID their
    // activity identifiers are anchored to. See `crate::learning_records`.
    (46, "learning_records", include_str!("learning_records.sql")),
    // Record sending: the recipients the learner approved and each one's
    // scope and identifier, the stores the learner named with the
    // credentials they issued, and the learner-readable access log of every
    // send. See `crate::record_sending`.
    (47, "record_sending", include_str!("record_sending.sql")),
    // cmi5 sessions: each launch of an assignable unit, the statements its
    // on-device endpoint accepted or the launching system wrote, and the
    // xAPI documents cmi5 needs. See `crate::packages::attempts::cmi5`.
    (48, "cmi5_sessions", include_str!("cmi5_sessions.sql")),
    // Stored plugin references name the plugin (manifest id + minimum
    // version) instead of its manifest hash. See `crate::plugins::identity`.
    (49, "plugin_identity", include_str!("plugin_identity.sql")),
    // Each graded bank item records the manifest hash of the plugin version
    // that graded it, so an adaptive credential can name it.
    (50, "attempt_item_manifest", "ALTER TABLE attempt_items ADD COLUMN plugin_manifest_cid TEXT;"),
    // The App Attest key id an attested hosted attempt registered at open,
    // so it survives an app restart. See `crate::assessment::hosted::keys`.
    (51, "hosted_attempt_keys", include_str!("hosted_attempt_keys.sql")),
    // Deleting an activity log record leaves a tombstone, so a writer that
    // reports the same event again does not bring it back.
    (52, "learning_record_tombstones", include_str!("learning_record_tombstones.sql")),
    // One guardian approval queue for every kind of request (a model
    // connection, a record destination, an organisation grant), replacing
    // the model-connection-only tables. See `crate::guardian_approval`.
    (53, "guardian_approvals", include_str!("guardian_approvals.sql")),
    // What a supervised profile's waiting requests need on this device: a
    // record destination's address and credentials, an organisation grant's
    // choices.
    (54, "guardian_approval_subjects", include_str!("guardian_approval_subjects.sql")),
    // The per-recipient outbox for statements cmi5 units write on their own,
    // which are not learning records. See `crate::record_sending::outbox`.
    (55, "unit_statement_outbox", include_str!("unit_statement_outbox.sql")),
    // A status list keeps the issuer's signed document in place of the old
    // bare signature, and says whether this device issues it or holds a copy
    // received by gossip or fetch. See `crate::credentials::status_list`.
    (56, "status_list_documents", include_str!("status_list_documents.sql")),
    // The last scorecard a panelist sent to Cloud for this seat, and when it
    // arrived, so the review keeps showing it across reloads and offline.
    (
        57,
        "interview_panel_sent_scorecard",
        MIGRATION_057_INTERVIEW_PANEL_SENT_SCORECARD,
    ),
    // What the search palette remembers, on this device only. See
    // `crate::search_history`.
    (58, "search_history", include_str!("search_history.sql")),
    // The lesson the learner last opened in each enrolment, so the player
    // reopens it on any of their devices: the column travels with the
    // enrolment rows device sync already sends. No new synced table.
    (59, "enrollment_last_lesson", "ALTER TABLE enrollments ADD COLUMN last_element_id TEXT;"),
    // Each interview participant answers their own choices on their own
    // device: voice checks join the recorded choices, with where they were
    // given (own device or a hand-over on the interviewer's), the panel
    // member id devices share, and which participant is this device.
    (
        60,
        "interview_consent_provenance",
        MIGRATION_060_INTERVIEW_CONSENT_PROVENANCE,
    ),
    // How much of a chat answer's input the provider read from its prompt
    // cache, when it said. See `crate::ai_chat::store`.
    (61, "chat_message_cached_input", "ALTER TABLE chat_messages ADD COLUMN cached_input_tokens INTEGER;"),
    // Whether a chat thread's title is the placeholder from its first
    // message, a name asked of the model after the first exchange, or one
    // the person typed. A typed title is never replaced. See
    // `crate::ai_chat::title`.
    (62, "chat_title_origin", include_str!("chat_title_origin.sql")),
    // How far down a text lesson the learner has read on this device, per
    // profile. Device-only: outside SYNCABLE_TABLES, settings sync and the
    // guardian snapshot.
    (63, "reading_positions", include_str!("reading_positions.sql")),
    (64, "ranked_keyword_search", alexandria_studio::keyword_search::SCHEMA),
    (65, "meaning_search_vectors", include_str!("meaning_search.sql")),
    (66, "enrollment_bookmarks", include_str!("enrollment_bookmarks.sql")),
    (67, "authenticated_interview_choices", include_str!("authenticated_interview_choices.sql")),
    // Family learning and per-recipient guardian access: paused links and
    // fresh-start watermarks, outbound delivery queue, per-attempt assessment
    // disclosures, one-time selective shares, sanitized activity items, child
    // notebook identities, offline family planner, observations, goals,
    // private saved questions, and child safety tables.
    (68, "guardian_family_learning", include_str!("guardian_family_learning.sql")),
    (69, "guardian_notebook_covers", include_str!("guardian_notebook_covers.sql")),
    (70, "safety_delivery", include_str!("safety_delivery.sql")),
    (71, "guardian_link_offers", include_str!("guardian_link_offers.sql")),
    (72, "guardian_assessment_breakdown", include_str!("guardian_assessment_breakdown.sql")),
    (73, "family_planner_receipts", include_str!("family_planner_receipts.sql")),
    (74, "guardian_offer_identity", include_str!("guardian_offer_identity.sql")),
    // Course-scoped staff lists, active grants, and removal handoff history.
    // See `crate::course_staff`.
    (75, "course_staff_lists", include_str!("course_staff.sql")),
    // IRL Review dual-preview verification receipts per assessment config hash.
    (
        76,
        "irl_preview_receipts",
        include_str!("irl_preview_receipts.sql"),
    ),
    (77, "irl_attempts", include_str!("irl_attempts.sql")),
    (78, "irl_reviews", include_str!("irl_reviews.sql")),
    (79, "irl_delivery", include_str!("irl_delivery.sql")),
    (80, "submission_review_context", "ALTER TABLE plugin_irl_submissions ADD COLUMN frozen_prompt TEXT;
        ALTER TABLE plugin_irl_submissions ADD COLUMN plugin_version TEXT;"),
    (81, "irl_replacement_receipt", "ALTER TABLE irl_evidence_revisions ADD COLUMN replacement_blocked INTEGER NOT NULL DEFAULT 0;"),
    // Name snapshots for course teams, discussion authors and call hosts.
    (82, "content_names", include_str!("content_names.sql")),
    // Classroom sync between members' devices. See `crate::classroom::sync`.
    (83, "classroom_sync", include_str!("classroom_sync.sql")),
    // The guardian activation tracker: the learner's code until it is used,
    // the offer's link and device, and when each linking device last heard
    // from the other. Device-local; never synced. See `crate::guardian_activation`.
    (84, "guardian_activation", include_str!("guardian_activation.sql")),
    // Classroom people by DID and the per-classroom group key. See
    // `crate::classroom::keys`.
    (85, "classroom_identity", include_str!("classroom_identity.sql")),
    // Local demo council and proposals. Dropped by 94.
    (86, "demo_governance", include_str!("demo_governance.sql")),
    // Opportunities the learner opened, with employer facts. Device-local;
    // never synced. See `crate::commands::opportunities`.
    (87, "opportunities", include_str!("opportunities.sql")),
    // Applications to Cloud listings, their private tokens and credential
    // shares. Device-local; never synced. See `crate::applications`.
    (88, "applications", include_str!("applications.sql")),
    // Messages, feedback, interview rounds and no-show reports of those
    // applications. Device-local; never synced. See
    // `crate::applications::messages`.
    (89, "hiring_messages", include_str!("hiring_messages.sql")),
    // Signatures whose signer cannot be confirmed, and no-show reports that
    // wait for Cloud. See `crate::applications::messages`.
    (90, "hiring_followups", include_str!("hiring_followups.sql")),
    // Online status heard from other people, and the rules guardians set for
    // a supervised learner's status. See `crate::presence`.
    (91, "presence", include_str!("presence.sql")),
    // An issuer's one status list serves revocation and suspension; the
    // purposes a list serves are in its signed document, not a column. See
    // `crate::credentials::status_list`.
    (
        92,
        "status_list_purposes",
        "ALTER TABLE credential_status_lists DROP COLUMN status_purpose;",
    ),
    (
        93,
        "notebook_anchors_and_video_signals",
        include_str!("notebook_anchors_and_video_signals.sql"),
    ),
    // Signed test-council records, and what followed councils changed here.
    // Drops the display-only demo council of 86. See `crate::council`.
    (94, "councils", include_str!("councils.sql")),
    // Copying reports: keys to sealed cases, and courses councils stopped.
    (95, "council_cases", include_str!("council_cases.sql")),
    // Applications that wait for a guardian. See
    // `crate::applications::guardian`.
    (
        96,
        "application_guardian_approval",
        include_str!("application_guardian_approval.sql"),
    ),
    // What others may do with a course, and the work each lesson credits.
    // See `crate::domain::course_credit`.
    (
        97,
        "course_credit",
        "ALTER TABLE courses ADD COLUMN licence TEXT CHECK (licence IS NULL OR licence IN
             ('cc-by', 'cc0', 'cc-by-sa', 'cc-by-nc', 'all-rights-reserved'));
         UPDATE courses SET licence = 'cc-by' WHERE status = 'draft';
         ALTER TABLE course_elements ADD COLUMN sources_json TEXT
             CHECK (sources_json IS NULL OR json_valid(sources_json));",
    ),
    // Fingerprints of published courses, and the sampled index that finds
    // courses sharing text. See `crate::overlap::index`.
    (98, "course_overlap", include_str!("course_overlap.sql")),
    // Keep every hash until the index is full, so that a course sharing one
    // paragraph is found. Courses are indexed again.
    (
        99,
        "course_overlap_whole",
        "DELETE FROM course_prints;
         UPDATE course_marks_sample SET bits = 0;",
    ),
    // What AI did in each lesson. See `alexandria_studio::credit`.
    (
        100,
        "lesson_made_with",
        "ALTER TABLE course_elements ADD COLUMN made_with_json TEXT
             CHECK (made_with_json IS NULL OR json_valid(made_with_json));",
    ),
    // A plugin lesson whose answers are published with it earns no credential.
    (
        101,
        "practice_lessons",
        "ALTER TABLE course_elements ADD COLUMN practice INTEGER NOT NULL DEFAULT 0
             CHECK (practice IN (0, 1));",
    ),
    // A video's captions: a language and a WebVTT file for each.
    (
        102,
        "lesson_captions",
        "ALTER TABLE course_elements ADD COLUMN captions_json TEXT
             CHECK (captions_json IS NULL OR json_valid(captions_json));",
    ),
    // Videos being made in Studio, and the sentences its voices have said (the
    // key covers speaker, model and text).
    (
        103,
        "studio_videos",
        "CREATE TABLE studio_videos (
             element_id TEXT PRIMARY KEY REFERENCES course_elements(id) ON DELETE CASCADE,
             revision INTEGER NOT NULL CHECK (revision > 0),
             plan_json TEXT NOT NULL CHECK (json_valid(plan_json)),
             kept_element_id TEXT REFERENCES course_elements(id) ON DELETE SET NULL,
             updated_at TEXT NOT NULL DEFAULT (datetime('now'))
         ) STRICT;
         CREATE INDEX idx_studio_videos_kept ON studio_videos(kept_element_id);
         CREATE TABLE studio_sounds (key TEXT PRIMARY KEY, cid TEXT NOT NULL) STRICT;",
    ),
];

const MIGRATION_060_INTERVIEW_CONSENT_PROVENANCE: &str = r#"
ALTER TABLE interview_participants ADD COLUMN consent_voice INTEGER NOT NULL DEFAULT 0;
ALTER TABLE interview_participants ADD COLUMN consent_source TEXT CHECK (consent_source IS NULL OR consent_source IN ('own_device', 'hand_over'));
ALTER TABLE interview_participants ADD COLUMN member_id TEXT;
ALTER TABLE interview_participants ADD COLUMN this_device INTEGER NOT NULL DEFAULT 0;
"#;

const MIGRATION_057_INTERVIEW_PANEL_SENT_SCORECARD: &str = r#"
ALTER TABLE interview_sessions ADD COLUMN sent_scorecard_json TEXT CHECK (sent_scorecard_json IS NULL OR json_valid(sent_scorecard_json));
ALTER TABLE interview_sessions ADD COLUMN sent_scorecard_at TEXT;
"#;

pub(crate) const MIGRATION_018_CALL_KINDS: &str = r#"
ALTER TABLE tutoring_sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'tutoring'
    CHECK (kind IN ('tutoring', 'classroom', 'interview_panel', 'interview_candidate', 'interview_assistant', 'plugin'));
ALTER TABLE tutoring_sessions ADD COLUMN context_id TEXT;
CREATE INDEX idx_tutoring_sessions_kind ON tutoring_sessions(kind, created_at);
-- Calls made before kinds existed: interview rooms are known through the
-- interview that recorded them (a Cloud link marks a panel seat), and
-- classroom calls through their call id. A candidate's old rows cannot be
-- told apart and stay tutoring.
UPDATE tutoring_sessions
   SET kind = CASE WHEN s.cloud_interview_id IS NOT NULL THEN 'interview_panel' ELSE 'interview_assistant' END,
       context_id = s.id
  FROM interview_sessions AS s
 WHERE s.tutoring_session_id = tutoring_sessions.id;
UPDATE tutoring_sessions
   SET kind = 'classroom',
       context_id = (SELECT c.classroom_id FROM classroom_calls AS c WHERE c.id = tutoring_sessions.id)
 WHERE id IN (SELECT id FROM classroom_calls);
"#;

const MIGRATION_005_ASSESSMENT: &str = r#"
ALTER TABLE assessment_attempts ADD COLUMN submitted_answers_json TEXT CHECK (submitted_answers_json IS NULL OR json_valid(submitted_answers_json));
ALTER TABLE assessment_attempts ADD COLUMN submitted_at TEXT;
ALTER TABLE assessment_attempts ADD COLUMN exchange_binding TEXT;
ALTER TABLE assessment_attempts ADD COLUMN item_fingerprints TEXT;
ALTER TABLE assessment_attempts ADD COLUMN assessed_bloom_level INTEGER CHECK (assessed_bloom_level BETWEEN 0 AND 5);
ALTER TABLE assessment_attempts ADD COLUMN pass_threshold_snapshot REAL;
UPDATE assessment_items SET bloom_level = 'remember'
 WHERE taxonomy_version = 'bundled' AND id IN ('bq_js1','bq_js2','bq_js3','bq_js4','bq_bo1','bq_bo2','bq_bo3','bq_bo4');
"#;

const MIGRATION_003_PERSONHOOD: &str =
    include_str!("../../../crates/alexandria-personhood/src/schema.sql");

const MIGRATION_013_ATTEMPT_ROLE_TARGET: &str = r#"
ALTER TABLE assessment_attempts
    ADD COLUMN role_assessment_id TEXT REFERENCES role_assessments(id) ON DELETE SET NULL;
CREATE INDEX idx_assessment_attempts_role ON assessment_attempts(role_assessment_id);
"#;

const MIGRATION_028_NOTIFICATIONS: &str = r#"
CREATE TABLE notifications (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    route TEXT,
    source TEXT NOT NULL DEFAULT 'local' CHECK (source IN ('local','push')),
    dedupe_key TEXT UNIQUE,
    payload_json TEXT CHECK (payload_json IS NULL OR json_valid(payload_json)),
    created_at TEXT NOT NULL,
    read_at TEXT
);
CREATE INDEX idx_notifications_unread ON notifications(created_at) WHERE read_at IS NULL;
CREATE TABLE notification_dedupe (
    dedupe_key TEXT PRIMARY KEY,
    seen_at TEXT NOT NULL
);
CREATE TABLE push_registrations (
    cloud_origin TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    platform TEXT NOT NULL,
    token TEXT NOT NULL,
    registered_at TEXT NOT NULL
);
"#;

const MIGRATION_017_INTERVIEW_INTEGRITY: &str = r#"
CREATE TABLE interview_integrity_reports (
    integrity_session_id TEXT PRIMARY KEY REFERENCES integrity_sessions(id) ON DELETE CASCADE,
    interview_id TEXT NOT NULL,
    cloud_url TEXT NOT NULL,
    organization TEXT NOT NULL,
    sent_at TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json))
);
CREATE INDEX idx_interview_integrity_reports_interview
    ON interview_integrity_reports(interview_id, sent_at);
"#;

const MIGRATION_016_INTERVIEW_PANEL_LINK: &str = r#"
ALTER TABLE interview_sessions ADD COLUMN cloud_url TEXT;
ALTER TABLE interview_sessions ADD COLUMN cloud_interview_id TEXT;
ALTER TABLE interview_sessions ADD COLUMN cloud_panelist_id TEXT;
ALTER TABLE interview_sessions ADD COLUMN cloud_panel_token TEXT;
ALTER TABLE interview_sessions ADD COLUMN cloud_org TEXT;
CREATE UNIQUE INDEX idx_interview_panel_seat
    ON interview_sessions(cloud_interview_id, cloud_panelist_id)
    WHERE cloud_interview_id IS NOT NULL;
"#;

const MIGRATION_015_ORGANISATION_ACCESS: &str = r#"
CREATE TABLE org_descriptors (
    domain TEXT PRIMARY KEY,
    descriptor_json TEXT NOT NULL CHECK (json_valid(descriptor_json)),
    fetched_at INTEGER NOT NULL
);
CREATE TABLE org_grants (
    grant_id TEXT PRIMARY KEY,
    cloud_url TEXT NOT NULL,
    org_domain TEXT NOT NULL,
    org_name TEXT NOT NULL,
    purpose TEXT NOT NULL,
    skill_ids_json TEXT NOT NULL CHECK (json_valid(skill_ids_json)),
    sync INTEGER NOT NULL CHECK (sync IN (0, 1)),
    statement_json TEXT NOT NULL CHECK (json_valid(statement_json)),
    granted_at INTEGER NOT NULL,
    revoked_at INTEGER,
    snapshot_digest TEXT,
    synced_at INTEGER,
    sync_error TEXT
);
CREATE INDEX idx_org_grants_domain ON org_grants(org_domain);
CREATE TABLE listing_publications (
    cloud_url TEXT PRIMARY KEY,
    digest TEXT NOT NULL,
    published_at INTEGER NOT NULL
);
"#;

const MIGRATION_014_DEVICE_ATTESTATION: &str = r#"
ALTER TABLE integrity_sessions ADD COLUMN attestation_json TEXT;
"#;

const MIGRATION_001_BASELINE: &str = r#"
CREATE TABLE app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    scope TEXT NOT NULL DEFAULT 'sync' CHECK (scope IN ('sync', 'device'))
);

CREATE TABLE assessment_attempts (
    id TEXT PRIMARY KEY,
    subject_did TEXT NOT NULL,
    bank_id TEXT NOT NULL REFERENCES question_banks(id),
    skill_id TEXT NOT NULL,
    seed INTEGER NOT NULL,
    question_ids TEXT NOT NULL,                                                                    -- JSON array of served question ids (in served order)
    option_orders TEXT NOT NULL,                                                                   -- JSON: per-question shuffled option index order
    integrity_session_id TEXT,
    score REAL,
    passed INTEGER,
    credential_id TEXT,                                                                            -- issued AssessmentCredential, if passed
    started_at TEXT NOT NULL DEFAULT (datetime('now')),
    graded_at TEXT,
    attempt_ordinal INTEGER,
    ended_at TEXT,
    end_reason TEXT CHECK (end_reason IS NULL OR end_reason IN ('diagnostics', 'interrupted')),
    draft_answers_json TEXT CHECK (draft_answers_json IS NULL OR json_valid(draft_answers_json))
);

CREATE TABLE assessment_item_skills (
    item_id TEXT NOT NULL REFERENCES assessment_items(id) ON DELETE CASCADE,
    skill_id TEXT NOT NULL,
    weight REAL NOT NULL DEFAULT 1.0,
    PRIMARY KEY (item_id, skill_id)
);

CREATE TABLE assessment_items (
    id TEXT PRIMARY KEY,
    item_kind TEXT NOT NULL CHECK (item_kind IN ('mcq', 'plugin')),
    skill_id TEXT NOT NULL,                                          -- Plugin providing the UI and grader. NULL for `mcq`, which resolves the built-in mcq-grader at grade time (it is installed at startup, so its CID is not knowable when this migration runs).
    plugin_cid TEXT,                                                 -- Safe to send to a client: prompt, options, kind, starter code.
    content_public TEXT NOT NULL,                                    -- NEVER sent to a client. Answer keys, hidden test cases. Merged into the grade envelope host-side as `content.grader_private`.
    grader_private TEXT,
    difficulty INTEGER NOT NULL DEFAULT 2,                           -- 1 (easy) .. 5 (hard) Populated in a follow-up once BloomLevel becomes a real enum; orthogonal to difficulty (an easy "create" item is possible).
    bloom_level TEXT,
    points REAL NOT NULL DEFAULT 1.0,                                -- Provenance: the bank this item came from, when it came from one.
    bank_id TEXT REFERENCES question_banks(id) ON DELETE CASCADE,
    author_did TEXT,
    taxonomy_version TEXT,
    ratified INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE attempt_items (
    attempt_id TEXT NOT NULL REFERENCES assessment_attempts(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,                                                       -- 0-based served order
    item_id TEXT NOT NULL,
    option_order TEXT,                                                              -- JSON: served position -> original index
    submission_json TEXT,                                                           -- what the learner submitted
    grader_cid TEXT,                                                                -- grader that actually produced `score`
    content_cid TEXT,
    submission_cid TEXT,
    score REAL,                                                                     -- [0,1] for this item
    score_details TEXT,                                                             -- grader `details` blob
    theta_after REAL,
    se_after REAL,
    graded_at TEXT,
    PRIMARY KEY (attempt_id, ordinal)
);

CREATE TABLE catalog (
    course_id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    description TEXT,
    author_address TEXT NOT NULL,
    content_cid TEXT NOT NULL,
    thumbnail_cid TEXT,
    tags TEXT,                                            -- JSON array
    skill_ids TEXT,                                       -- JSON array of skill IDs
    version INTEGER NOT NULL DEFAULT 1,
    published_at TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now')),
    pinned INTEGER DEFAULT 0,
    on_chain_tx TEXT,
    signature TEXT NOT NULL,                              -- Author's signature over the record
    kind TEXT NOT NULL DEFAULT 'course'
);

-- Expired transactions an operation had before replace-expired gave it new
-- bytes. History only: nothing here reserves outpoints or is reconciled.
CREATE TABLE chain_submission_history (
    network TEXT NOT NULL,
    operation_kind TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    tx_hash TEXT NOT NULL CHECK (length(tx_hash) = 64),
    signed_cbor BLOB NOT NULL CHECK (length(signed_cbor) > 0),
    status TEXT NOT NULL CHECK (status = 'expired'),
    last_error TEXT,
    submitted_at TEXT NOT NULL,
    replaced_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (network, tx_hash),
    FOREIGN KEY (network, operation_kind, operation_id) REFERENCES chain_submissions(network, operation_kind, operation_id)
);

CREATE TABLE chain_submission_members (
    network TEXT NOT NULL,
    member_kind TEXT NOT NULL CHECK (length(member_kind) > 0),
    member_id TEXT NOT NULL CHECK (length(member_id) > 0),
    operation_kind TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    PRIMARY KEY (network, member_kind, member_id),
    FOREIGN KEY (network, operation_kind, operation_id) REFERENCES chain_submissions(network, operation_kind, operation_id)
);

CREATE TABLE chain_submissions (
    network TEXT NOT NULL,
    operation_kind TEXT NOT NULL CHECK (length(operation_kind) > 0),
    operation_id TEXT NOT NULL CHECK (length(operation_id) > 0),
    tx_hash TEXT NOT NULL CHECK (length(tx_hash) = 64),
    signed_cbor BLOB NOT NULL CHECK (length(signed_cbor) > 0),
    -- The transaction's validity upper bound, from its signed bytes: the
    -- first slot it can no longer be included. Reservations and expiry
    -- read it here instead of decoding every row.
    invalid_from_slot INTEGER NOT NULL CHECK (invalid_from_slot >= 0),
    context_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'outcome_unknown' CHECK (status IN ('outcome_unknown', 'submitted', 'confirmed', 'failed_on_chain', 'expired')),
    confirmed_slot INTEGER CHECK (confirmed_slot >= 0),
    applied_at TEXT,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (network, operation_kind, operation_id)
);

CREATE TABLE classroom_calls (
    id TEXT PRIMARY KEY,
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    channel_id TEXT REFERENCES classroom_channels(id),
    title TEXT NOT NULL,
    ticket TEXT,
    started_by TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'ended')),
    started_at TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at TEXT
);

CREATE TABLE classroom_channels (
    id TEXT PRIMARY KEY,                                                                         -- blake2b(classroom_id + name)
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT,
    channel_type TEXT NOT NULL DEFAULT 'text' CHECK (channel_type IN ('text', 'announcement')),
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (classroom_id, name)
);

CREATE TABLE classroom_group_keys (
    classroom_id TEXT PRIMARY KEY,
    group_key_enc BLOB NOT NULL,
    key_version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE classroom_join_requests (
    id TEXT PRIMARY KEY,
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    stake_address TEXT NOT NULL,
    display_name TEXT,
    message TEXT,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'denied')),
    reviewed_by TEXT,
    requested_at TEXT NOT NULL DEFAULT (datetime('now')),
    reviewed_at TEXT
);

CREATE TABLE classroom_members (
    classroom_id TEXT NOT NULL REFERENCES classrooms(id) ON DELETE CASCADE,
    stake_address TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'moderator', 'member')),
    display_name TEXT,
    joined_at TEXT NOT NULL DEFAULT (datetime('now')),
    x25519_public_key BLOB,
    PRIMARY KEY (classroom_id, stake_address)
);

CREATE TABLE classroom_messages (
    id TEXT PRIMARY KEY,
    channel_id TEXT NOT NULL REFERENCES classroom_channels(id) ON DELETE CASCADE,
    classroom_id TEXT NOT NULL,
    sender_address TEXT NOT NULL,
    sender_name TEXT,
    content TEXT NOT NULL,
    edited_at TEXT,
    deleted INTEGER NOT NULL DEFAULT 0,
    sent_at TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE classrooms (
    id TEXT PRIMARY KEY,                                                             -- blake2b(owner_address + name + created_at_ms)
    name TEXT NOT NULL,
    description TEXT,
    icon_emoji TEXT,
    owner_address TEXT NOT NULL,                                                     -- Cardano stake address (bech32)
    invite_code TEXT UNIQUE,                                                         -- 8-char alphanumeric join code (optional)
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE completion_claims (
    id TEXT PRIMARY KEY,
    subject_did TEXT NOT NULL,
    course_id TEXT NOT NULL,
    completion_root TEXT NOT NULL,
    credential_ids_json TEXT NOT NULL CHECK (json_valid(credential_ids_json)),
    witness_unavailable INTEGER NOT NULL DEFAULT 0 CHECK (witness_unavailable IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    course_document_cid TEXT CHECK (course_document_cid IS NULL OR length(course_document_cid) = 64),
    course_document_version INTEGER CHECK (course_document_version IS NULL OR course_document_version > 0),
    completion_binding_json TEXT CHECK (completion_binding_json IS NULL OR json_valid(completion_binding_json)),
    enrollment_id TEXT REFERENCES enrollments(id),
    UNIQUE (subject_did, course_id, completion_root)
);

CREATE TABLE completion_observations (
    policy_id TEXT NOT NULL,
    asset_name_hex TEXT NOT NULL,
    tx_hash TEXT NOT NULL,
    subject_pubkey TEXT NOT NULL,                         -- hex, 64 chars (32-byte Ed25519 pubkey)
    course_id TEXT NOT NULL,                              -- hex
    completion_root TEXT NOT NULL,                        -- hex, 64 chars (32-byte blake2b-256)
    completion_time TEXT NOT NULL,                        -- ISO 8601 from CompletionDatum.timestamp
    credential_id TEXT,                                   -- populated once the VC is issued
    observed_at TEXT NOT NULL DEFAULT (datetime('now')),
    issued_at TEXT,
    PRIMARY KEY (policy_id, asset_name_hex)
);

CREATE TABLE completion_witness_requests (
    operation_id TEXT PRIMARY KEY,
    claim_id TEXT NOT NULL UNIQUE REFERENCES completion_claims(id),
    context_json TEXT NOT NULL CHECK (json_valid(context_json)),
    blocked INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0, 1)),
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE content_mappings (
    external_id TEXT PRIMARY KEY,
    blake3_hash TEXT NOT NULL,
    size_bytes INTEGER,
    mapped_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE course_chapters (
    id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    description TEXT,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE course_completion_endorsements (
    id TEXT PRIMARY KEY CHECK (length(id) = 64),
    claim_id TEXT NOT NULL REFERENCES completion_claims(id) ON DELETE CASCADE,
    attestor_did TEXT NOT NULL,
    endorsement_json TEXT NOT NULL CHECK (json_valid(endorsement_json)),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (claim_id, attestor_did)
);

CREATE TABLE course_elements (
    id TEXT PRIMARY KEY,
    chapter_id TEXT NOT NULL REFERENCES course_chapters(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    element_type TEXT NOT NULL,                                                 -- video|text|quiz|interactive|assessment
    content_cid TEXT,                                                           -- content ID (BLAKE3 hash) of element content
    position INTEGER NOT NULL DEFAULT 0,
    duration_seconds INTEGER,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    content_inline TEXT,
    plugin_cid TEXT,
    plugin_version TEXT,
    plugin_config_cid TEXT
);

CREATE TABLE course_notes (
    id TEXT PRIMARY KEY,
    enrollment_id TEXT NOT NULL REFERENCES enrollments(id) ON DELETE CASCADE,
    chapter_id TEXT REFERENCES course_chapters(id),
    element_id TEXT REFERENCES course_elements(id),
    content_cid TEXT,                                                          -- content ID (BLAKE3 hash) of note content
    preview_text TEXT,
    video_timestamp_seconds INTEGER,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE courses (
    id TEXT PRIMARY KEY,                                                                                                         -- blake2b(author_stake_address + content_cid)
    title TEXT NOT NULL,
    description TEXT,
    author_address TEXT NOT NULL,                                                                                                -- Cardano stake address of the author
    content_cid TEXT,                                                                                                            -- content ID (BLAKE3 hash) of course content root
    thumbnail_cid TEXT,
    tags TEXT,                                                                                                                   -- JSON array
    skill_ids TEXT,                                                                                                              -- JSON array of skill IDs
    version INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'draft',                                                                                        -- draft|published|archived
    published_at TEXT,
    on_chain_tx TEXT,                                                                                                            -- Cardano tx hash (if registered on-chain)
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    author_name TEXT,
    thumbnail_svg TEXT,
    kind TEXT NOT NULL DEFAULT 'course' CHECK (kind IN ('course', 'tutorial')),
    provenance TEXT,
    course_document_version INTEGER CHECK (course_document_version IS NULL OR course_document_version > 0),
    completion_policy_json TEXT CHECK (completion_policy_json IS NULL OR json_valid(completion_policy_json)),
    draft_completion_policy_json TEXT CHECK (draft_completion_policy_json IS NULL OR json_valid(draft_completion_policy_json))
);

CREATE TABLE credential_allowlist (
    credential_id TEXT NOT NULL,
    requestor_did TEXT NOT NULL,                         -- or the literal 'public'
    granted_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (credential_id, requestor_did)
);

CREATE TABLE credential_anchors (
    credential_id TEXT PRIMARY KEY REFERENCES credentials(id),
    anchor_tx_hash TEXT,
    anchor_status TEXT NOT NULL DEFAULT 'pending',              -- pending|submitted|confirmed|failed
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    next_attempt_at TEXT,
    enqueued_at TEXT NOT NULL DEFAULT (datetime('now')),
    confirmed_at TEXT
);

CREATE TABLE credential_status_lists (
    list_id TEXT PRIMARY KEY,                            -- issuer's list identifier
    issuer_did TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,                  -- monotonic; older versions ignored
    status_purpose TEXT NOT NULL DEFAULT 'revocation',
    bits BLOB NOT NULL,                                  -- Bitstring Status List bitmap, most significant bit first
    bit_length INTEGER NOT NULL DEFAULT 0,
    signature TEXT,                                      -- issuer signature over (list_id, version, bits)
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE credentials (
    id TEXT PRIMARY KEY,                                  -- e.g. urn:uuid:...
    issuer_did TEXT NOT NULL,
    subject_did TEXT NOT NULL,
    credential_type TEXT NOT NULL,                        -- FormalCredential, etc.
    claim_kind TEXT NOT NULL,                             -- skill | role | custom
    skill_id TEXT,                                        -- NULL for non-skill claims
    issuance_date TEXT NOT NULL,
    expiration_date TEXT,
    signed_vc_json TEXT NOT NULL,                         -- full JSON-LD VC
    integrity_hash TEXT NOT NULL,                         -- hex(blake3(JCS bytes))
    status_list_id TEXT,                                  -- FK to credential_status_lists.list_id
    status_list_index INTEGER,                            -- bit position in the list
    revoked INTEGER NOT NULL DEFAULT 0,                   -- cached from status list for fast queries
    revoked_at TEXT,
    revocation_reason TEXT,
    supersedes TEXT,                                      -- prior credential id, §11.4
    received_at TEXT NOT NULL DEFAULT (datetime('now')),
    suspended INTEGER NOT NULL DEFAULT 0,
    suspended_at TEXT,
    suspended_until TEXT,
    suspended_reason TEXT,
    witness_tx_hash TEXT,
    witness_validator_script_hash TEXT,
    witness_validator_name TEXT,
    auto_issued INTEGER NOT NULL DEFAULT 0,
    provenance TEXT
);

CREATE TABLE credentials_pending_verification (
    id TEXT PRIMARY KEY,
    issuer_did TEXT NOT NULL,
    subject_did TEXT NOT NULL,
    signed_vc_json TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE derived_skill_state_history (
    subject_did TEXT NOT NULL,
    skill_id TEXT NOT NULL,
    snapshot_date TEXT NOT NULL,
    raw_score REAL NOT NULL,
    confidence REAL NOT NULL,
    trust_score REAL NOT NULL,
    level INTEGER NOT NULL,
    evidence_mass REAL NOT NULL,
    computed_at TEXT NOT NULL,
    PRIMARY KEY (subject_did, skill_id, snapshot_date)
);

CREATE TABLE derived_skill_states (
    subject_did TEXT NOT NULL,
    skill_id TEXT NOT NULL,
    calculation_version TEXT NOT NULL,
    raw_score REAL NOT NULL,
    confidence REAL NOT NULL,
    trust_score REAL NOT NULL,
    level INTEGER NOT NULL,
    evidence_mass REAL NOT NULL,
    unique_issuer_clusters INTEGER NOT NULL,
    active_evidence_count INTEGER NOT NULL,
    state_json TEXT NOT NULL,                                  -- full DerivedSkillState
    computed_at TEXT NOT NULL,
    dominant_provenance TEXT,
    input_fingerprint TEXT,
    PRIMARY KEY (subject_did, skill_id, calculation_version)
);

CREATE TABLE devices (
    id TEXT PRIMARY KEY,                                 -- Random UUID per device
    device_name TEXT,                                    -- User-assigned label
    platform TEXT,                                       -- macos|windows|linux
    first_seen TEXT NOT NULL DEFAULT (datetime('now')),
    last_synced TEXT,
    is_local INTEGER NOT NULL DEFAULT 0,                 -- 1 = this device
    peer_id TEXT,                                        -- libp2p PeerId (if known)
    stake_address TEXT,
    shared_key BLOB,
    paired INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE dht_records (
    key BLOB PRIMARY KEY,
    value BLOB NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE element_progress (
    id TEXT PRIMARY KEY,
    enrollment_id TEXT NOT NULL REFERENCES enrollments(id) ON DELETE CASCADE,
    element_id TEXT NOT NULL REFERENCES course_elements(id),
    status TEXT NOT NULL DEFAULT 'not_started',                                -- not_started|in_progress|completed
    score REAL,                                                                -- 0.0 to 1.0 for assessments
    time_spent INTEGER DEFAULT 0,                                              -- seconds
    completed_at TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(enrollment_id, element_id)
);

CREATE TABLE element_skill_tags (
    element_id TEXT NOT NULL REFERENCES course_elements(id) ON DELETE CASCADE,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    weight REAL NOT NULL DEFAULT 1.0,
    PRIMARY KEY (element_id, skill_id)
);

CREATE TABLE element_submissions (
    id TEXT PRIMARY KEY,
    element_id TEXT NOT NULL REFERENCES course_elements(id),
    enrollment_id TEXT NOT NULL REFERENCES enrollments(id) ON DELETE CASCADE,
    submission_cid TEXT NOT NULL,                                              -- BLAKE3 of the submission bytes (in iroh store)
    grader_cid TEXT NOT NULL,                                                  -- BLAKE3 of the grader.wasm
    content_cid TEXT NOT NULL,                                                 -- BLAKE3 of the content bytes the grader saw
    score REAL NOT NULL CHECK (score >= 0.0 AND score <= 1.0),
    score_details_json TEXT,                                                   -- plugin-defined `details` payload
    learner_did TEXT NOT NULL,
    signed_attestation BLOB,                                                   -- Ed25519 signature over the bundle (NULL until signed)
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    grader_version TEXT NOT NULL DEFAULT '',
    answers_json TEXT,
    evidence_published INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE enrollments (
    id TEXT PRIMARY KEY,                                                                                       -- blake2b(stake_address + course_id)
    course_id TEXT NOT NULL REFERENCES courses(id),
    enrolled_at TEXT NOT NULL DEFAULT (datetime('now')),
    completed_at TEXT,
    status TEXT NOT NULL DEFAULT 'active',                                                                     -- active|completed|dropped
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    course_document_cid TEXT CHECK (course_document_cid IS NULL OR length(course_document_cid) = 64),
    course_document_version INTEGER CHECK (course_document_version IS NULL OR course_document_version > 0),
    completion_policy_json TEXT CHECK (completion_policy_json IS NULL OR json_valid(completion_policy_json))
);

CREATE TABLE goal_template_versions (
    version INTEGER PRIMARY KEY,
    content_cid TEXT NOT NULL,
    previous_cid TEXT,
    ratified_by TEXT,                                      -- DAO multisig / committee id
    signature TEXT,
    taxonomy_version TEXT,
    published_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE goal_templates (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('exam','curriculum','job_role')),
    key TEXT NOT NULL,                                                    -- stable slug, e.g. 'cbse.grade10', 'jee_main', 'engineering_manager'
    label TEXT NOT NULL,                                                  -- human label, e.g. 'CBSE — Grade 10'
    board TEXT,                                                           -- curriculum only: 'CBSE' | 'ICSE' | 'IB' | ...
    grade TEXT,                                                           -- curriculum only: '10'
    skill_ids TEXT NOT NULL,                                              -- JSON array of target skill ids
    taxonomy_version TEXT,                                                -- skill-graph version these ids were authored against
    dao_id TEXT,                                                          -- ratifying DAO (NULL for genesis-seeded)
    ratified INTEGER NOT NULL DEFAULT 0,
    content_cid TEXT,                                                     -- published version doc CID (NULL for genesis)
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE governance_genesis_trust_anchors (
    dao_id TEXT PRIMARY KEY CHECK (length(dao_id) = 64),
    genesis_hash TEXT NOT NULL UNIQUE CHECK (length(genesis_hash) = 64 AND genesis_hash = dao_id),
    genesis_json BLOB NOT NULL CHECK (length(genesis_json) > 0),
    name TEXT NOT NULL CHECK (length(name) > 0),
    scope_type TEXT NOT NULL CHECK (length(scope_type) > 0),
    scope_id TEXT NOT NULL CHECK (length(scope_id) > 0),
    rules_hash TEXT NOT NULL CHECK (length(rules_hash) = 64),
    pinned_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE guardian_activity_rows (
    link_id TEXT NOT NULL REFERENCES guardian_links(id) ON DELETE CASCADE,
    table_name TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (link_id, table_name, entity_id)
);

CREATE TABLE guardian_links (
    id TEXT PRIMARY KEY,
    side TEXT NOT NULL CHECK (side IN ('ward','guardian')),
    peer_did TEXT NOT NULL,
    peer_stake_address TEXT,
    peer_peer_id TEXT,                                                      -- libp2p PeerId once known
    peer_display_name TEXT,
    shared_key BLOB NOT NULL,                                               -- 32-byte AEAD key (profile DB is vault-scoped)
    status TEXT NOT NULL CHECK (status IN ('pending','active','revoked')),
    guardian_vc_id TEXT,                                                    -- parent-issued RoleCredential(role='guardian')
    invite_code_hash TEXT,                                                  -- guardian side: for retrying Link while pending
    child_birthdate TEXT,                                                   -- guardian side only, from sealed payload
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_sync_at TEXT
);

CREATE TABLE guardian_pending_invites (
    code_hash TEXT PRIMARY KEY,
    shared_key BLOB NOT NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE integrity_evidence (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES integrity_sessions(id) ON DELETE CASCADE,  -- The flagged snapshot this evidence belongs to.
    snapshot_id TEXT REFERENCES integrity_snapshots(id) ON DELETE CASCADE,         -- camera_frame | keystroke | mouse | gaze
    kind TEXT NOT NULL,                                                            -- Opaque payload. Camera frames are stored encoded, not as raw RGBA. The database file is SQLCipher-encrypted at rest under the profile vault key, so this inherits that protection and nothing weaker.
    payload BLOB NOT NULL,
    captured_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);

CREATE TABLE integrity_evidence_consent (
    session_id TEXT PRIMARY KEY REFERENCES integrity_sessions(id) ON DELETE CASCADE,  -- 1 = learner chose to preserve, 0 = declined. There is no default: a row exists only because a human answered.
    granted INTEGER NOT NULL CHECK (granted IN (0, 1)),
    decided_at TEXT NOT NULL DEFAULT (datetime('now')),                               -- NULL when declined. Absolute deadline, not a duration, so a device that is offline for a month still expires the evidence on next open.
    expires_at TEXT
);

CREATE TABLE integrity_evidence_release (
    session_id TEXT NOT NULL,                             -- The service it went to, as the learner's directory list spells it.
    directory_url TEXT NOT NULL,                          -- Their identifier for the assessment, learned from that person's own export. This device does not otherwise have a name for it.
    run_id TEXT NOT NULL,
    released_at TEXT NOT NULL DEFAULT (datetime('now')),
    item_count INTEGER NOT NULL DEFAULT 0,                -- Set the moment the learner asks for it back. Cleared never; it is the record that they asked.
    revoke_wanted_at TEXT,                                -- Set when the service confirmed. Until then the withdrawal is still owed.
    revoked_at TEXT,
    PRIMARY KEY (session_id, directory_url, run_id)
);

CREATE TABLE integrity_flag_notice (
    directory_url TEXT NOT NULL,                            -- The service's identifier for the assessment.
    run_id TEXT NOT NULL,                                   -- What it was for, kept so the notice can name it without another fetch.
    organisation TEXT NOT NULL DEFAULT '',
    role_label TEXT NOT NULL DEFAULT '',
    first_seen_at TEXT NOT NULL DEFAULT (datetime('now')),  -- When the learner was shown it. NULL means they have not been yet.
    told_at TEXT,
    PRIMARY KEY (directory_url, run_id)
);

CREATE TABLE integrity_sessions (
    id TEXT PRIMARY KEY,
    enrollment_id TEXT REFERENCES enrollments(id),
    status TEXT NOT NULL DEFAULT 'active',                                                      -- active|completed|flagged|suspended
    integrity_score REAL,
    started_at TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at TEXT,
    critical_count INTEGER NOT NULL DEFAULT 0,
    warning_count INTEGER NOT NULL DEFAULT 0,
    assurance_level TEXT NOT NULL DEFAULT 'local',                                             -- local|companion_attested|device_attested (verified again at issuance)
    commitment_root TEXT,
    anchor_ref TEXT,
    purpose TEXT NOT NULL DEFAULT 'assessment' CHECK (purpose IN ('assessment', 'interview'))
);

CREATE TABLE integrity_snapshots (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES integrity_sessions(id) ON DELETE CASCADE,
    typing_score REAL,
    mouse_score REAL,
    human_score REAL,
    tab_score REAL,
    paste_score REAL,
    devtools_score REAL,
    camera_score REAL,
    composite_score REAL,
    captured_at TEXT NOT NULL DEFAULT (datetime('now')),
    anomaly_flags TEXT,
    ai_paste_anomaly REAL,
    gaze_offscreen_ratio REAL,
    commitment_hash TEXT
);

CREATE TABLE interview_criteria (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES interview_sessions(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    position INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'not_covered' CHECK (status IN ('not_covered', 'partial', 'covered')),
    notes TEXT
);

CREATE TABLE interview_followups (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES interview_sessions(id) ON DELETE CASCADE,
    source_segment_id TEXT REFERENCES interview_transcript_segments(id) ON DELETE SET NULL,
    criterion_id TEXT REFERENCES interview_criteria(id) ON DELETE SET NULL,
    question TEXT NOT NULL,
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'suggested' CHECK (status IN ('suggested', 'asked', 'dismissed')),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE interview_notes (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES interview_sessions(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    is_private INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE interview_participants (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES interview_sessions(id) ON DELETE CASCADE,
    peer_id TEXT,
    display_name TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('interviewer', 'candidate', 'observer')),
    pseudonym TEXT NOT NULL,
    consent_transcription INTEGER NOT NULL DEFAULT 0,
    consent_audio_recording INTEGER NOT NULL DEFAULT 0,
    consent_video_recording INTEGER NOT NULL DEFAULT 0,
    consent_sentinel INTEGER NOT NULL DEFAULT 0,
    consent_camera INTEGER NOT NULL DEFAULT 0,
    consented_at TEXT,
    revoked_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE interview_sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    objective TEXT,
    role_assessment_id TEXT REFERENCES role_assessments(id) ON DELETE SET NULL,
    tutoring_session_id TEXT,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'ready', 'live', 'completed')),
    duration_minutes INTEGER NOT NULL DEFAULT 45 CHECK (duration_minutes > 0),
    retention_days INTEGER NOT NULL DEFAULT 30 CHECK (retention_days BETWEEN 1 AND 365),
    record_audio INTEGER NOT NULL DEFAULT 0,
    record_video INTEGER NOT NULL DEFAULT 0,
    sentinel_enabled INTEGER NOT NULL DEFAULT 1,
    integrity_session_id TEXT REFERENCES integrity_sessions(id) ON DELETE SET NULL,
    summary TEXT,
    conclusion TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    started_at TEXT,
    ended_at TEXT,
    expires_at TEXT NOT NULL
);

CREATE TABLE interview_transcript_segments (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES interview_sessions(id) ON DELETE CASCADE,
    participant_id TEXT NOT NULL REFERENCES interview_participants(id) ON DELETE CASCADE,
    speaker_label TEXT NOT NULL,
    text TEXT NOT NULL,
    start_ms INTEGER NOT NULL DEFAULT 0,
    end_ms INTEGER NOT NULL DEFAULT 0,
    is_final INTEGER NOT NULL DEFAULT 1,
    confidence REAL,
    source TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('local_stt', 'remote_stt', 'manual')),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE key_registry (
    did TEXT NOT NULL,
    key_id TEXT NOT NULL,          -- '<did>#key-N' fragment
    public_key_hex TEXT NOT NULL,  -- raw 32-byte Ed25519 pubkey, hex
    valid_from TEXT NOT NULL,      -- ISO 8601 UTC
    valid_until TEXT,              -- NULL while active
    rotated_by TEXT,               -- DID of successor, if rotated
    PRIMARY KEY (did, key_id)
);

CREATE TABLE local_identity (
    id INTEGER PRIMARY KEY CHECK (id = 1),                                                                      -- Singleton
    stake_address TEXT NOT NULL UNIQUE,
    payment_address TEXT NOT NULL,
    display_name TEXT,
    bio TEXT,
    avatar_cid TEXT,
    mnemonic_enc BLOB,                                                                                          -- Encrypted mnemonic (OS keychain preferred, this is fallback)
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    profile_hash TEXT,
    device_id TEXT,
    x25519_public_key BLOB,
    username TEXT,
    visibility TEXT NOT NULL DEFAULT 'public',
    birthdate TEXT,
    activation_state TEXT NOT NULL DEFAULT 'active' CHECK (activation_state IN ('active','pending_guardian')),
    account_roles TEXT NOT NULL DEFAULT '["learner"]'
);

CREATE TABLE opinions (
    id TEXT PRIMARY KEY,                                           -- blake2b(author_address + video_cid)
    author_address TEXT NOT NULL,                                  -- Cardano stake address
    subject_field_id TEXT NOT NULL REFERENCES subject_fields(id),
    title TEXT NOT NULL,
    summary TEXT,                                                  -- soft limit 280 chars at app layer
    video_cid TEXT NOT NULL,                                       -- iroh BLAKE3 of video blob
    thumbnail_cid TEXT,
    duration_seconds INTEGER,
    credential_proof_ids TEXT NOT NULL,                            -- JSON array of skill_proof IDs the author stakes
    signature TEXT NOT NULL,                                       -- Ed25519 over the canonical payload
    public_key TEXT,                                               -- Ed25519 public key (hex) for verification
    published_at TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now')),
    withdrawn INTEGER NOT NULL DEFAULT 0,
    withdrawn_reason TEXT,                                         -- e.g. 'challenge_upheld'
    on_chain_tx TEXT,                                              -- optional: future DAO-attested anchor
    provenance TEXT
);

CREATE TABLE opinions_pending_verification (
    id TEXT PRIMARY KEY,
    author_address TEXT NOT NULL,
    subject_field_id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT,
    video_cid TEXT NOT NULL,
    thumbnail_cid TEXT,
    duration_seconds INTEGER,
    credential_proof_ids TEXT NOT NULL,
    signature TEXT NOT NULL,
    public_key TEXT,
    published_at TEXT NOT NULL,
    queued_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE organizations (
    id TEXT PRIMARY KEY,                                 -- blake2b(name + owner_address)
    name TEXT NOT NULL,
    owner_address TEXT NOT NULL,                         -- sponsor admin stake address
    did TEXT,                                            -- optional org issuer DID
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE peer_profiles (
    did TEXT PRIMARY KEY,
    username TEXT,
    display_name TEXT,
    bio TEXT,
    avatar_cid TEXT,
    visibility TEXT NOT NULL DEFAULT 'public',
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE peers (
    peer_id TEXT PRIMARY KEY,  -- libp2p PeerId
    stake_address TEXT,        -- Cardano stake address (if known)
    display_name TEXT,
    last_seen TEXT NOT NULL,
    addresses TEXT NOT NULL,   -- JSON array of multiaddrs
    roles TEXT,                -- JSON array: ["instructor", "learner"]
    reputation REAL
);

CREATE TABLE pending_pairings (
    code_hash TEXT PRIMARY KEY,                          -- BLAKE2b hash of the pairing code
    shared_key BLOB NOT NULL,                            -- 32-byte key offered to the acceptor
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    expires_at TEXT NOT NULL
);

CREATE TABLE pinboard_observations (
    id TEXT PRIMARY KEY,
    pinner_did TEXT NOT NULL,
    subject_did TEXT NOT NULL,
    scope TEXT NOT NULL,                                  -- JSON array of strings
    commitment_since TEXT NOT NULL,
    revoked_at TEXT,
    signature TEXT NOT NULL,
    public_key TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE pins (
    cid TEXT PRIMARY KEY,
    pin_type TEXT NOT NULL,                             -- course|evidence|profile|taxonomy
    size_bytes INTEGER,
    last_accessed TEXT,
    auto_unpin INTEGER DEFAULT 0,                       -- 1 = ok to unpin under storage pressure
    pinned_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE plugin_catalog (
    plugin_cid TEXT PRIMARY KEY,                           -- BLAKE3 of manifest.json
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    author_did TEXT NOT NULL,
    description TEXT,
    api_version TEXT NOT NULL,
    kinds_json TEXT NOT NULL,                              -- JSON array
    capabilities_json TEXT NOT NULL,                       -- JSON array
    subject_tags_json TEXT NOT NULL,                       -- JSON array
    platforms_json TEXT NOT NULL,                          -- JSON array
    has_grader INTEGER NOT NULL DEFAULT 0,
    grader_cid TEXT,                                       -- NULL for interactive-only
    source TEXT NOT NULL,                                  -- 'gossip' | 'builtin' | 'local'
    announced_at TEXT NOT NULL,                            -- author-stamped time from announcement
    last_seen_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE plugin_dependencies (
    plugin_cid TEXT NOT NULL REFERENCES plugin_installed(plugin_cid) ON DELETE CASCADE,
    dependency_id TEXT NOT NULL,                                                             -- manifest id: did:key:<author>#<slug>
    dependency_cid TEXT NOT NULL REFERENCES plugin_installed(plugin_cid) ON DELETE CASCADE,
    PRIMARY KEY (plugin_cid, dependency_id)
);

CREATE TABLE plugin_element_state (
    element_id TEXT PRIMARY KEY,
    plugin_cid TEXT NOT NULL,
    state_json TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE plugin_installed (
    plugin_cid TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    author_did TEXT NOT NULL,
    install_path TEXT NOT NULL,                            -- filesystem path under app_data/plugins/
    source TEXT NOT NULL,                                  -- 'local_file' | 'p2p' | 'builtin'
    manifest_json TEXT NOT NULL,                           -- full manifest at install time
    installed_at TEXT NOT NULL DEFAULT (datetime('now')),
    enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE plugin_irl_submissions (
    id TEXT PRIMARY KEY,
    plugin_cid TEXT NOT NULL REFERENCES plugin_installed(plugin_cid) ON DELETE CASCADE,
    element_id TEXT,
    enrollment_id TEXT,
    learner_did TEXT NOT NULL,
    submission_json TEXT NOT NULL,
    skills_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL CHECK (status IN ('pending','reviewed','rejected')) DEFAULT 'pending',
    reviewer_did TEXT,
    score REAL,
    feedback TEXT,
    skill_ratings_json TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    reviewed_at TEXT,
    course_id TEXT
);

CREATE TABLE plugin_permissions (
    plugin_cid TEXT NOT NULL REFERENCES plugin_installed(plugin_cid) ON DELETE CASCADE,
    capability TEXT NOT NULL,
    scope TEXT NOT NULL CHECK (scope IN ('once','session','always')),
    granted_at TEXT NOT NULL DEFAULT (datetime('now')),
    granted_until TEXT,                                                                  -- NULL for 'always'
    PRIMARY KEY (plugin_cid, capability)
);

CREATE TABLE presentations_seen (
    audience TEXT NOT NULL,
    nonce TEXT NOT NULL,
    seen_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (audience, nonce)
);

CREATE TABLE question_banks (
    id TEXT PRIMARY KEY,
    skill_id TEXT NOT NULL,
    label TEXT NOT NULL,
    pass_threshold REAL NOT NULL DEFAULT 0.7,                                                    -- fraction correct to pass
    draw_count INTEGER NOT NULL DEFAULT 5,                                                       -- questions per attempt
    taxonomy_version TEXT,
    dao_id TEXT,
    ratified INTEGER NOT NULL DEFAULT 0,
    content_cid TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    max_attempts INTEGER,
    cooldown_hours TEXT NOT NULL DEFAULT '[0,24,72,168]',
    attempt_window_days INTEGER NOT NULL DEFAULT 90,
    score_policy TEXT NOT NULL DEFAULT 'best',
    delivery_mode TEXT NOT NULL DEFAULT 'fixed' CHECK (delivery_mode IN ('fixed', 'adaptive')),
    adaptive_se_target REAL NOT NULL DEFAULT 0.3,
    adaptive_min_items INTEGER NOT NULL DEFAULT 5,
    adaptive_max_items INTEGER NOT NULL DEFAULT 20
);

CREATE TABLE reputation_assertions (
    id TEXT PRIMARY KEY,
    actor_address TEXT NOT NULL,                                                                                            -- Cardano stake address
    role TEXT NOT NULL,                                                                                                     -- instructor|learner|assessor|author|mentor
    skill_id TEXT REFERENCES skills(id),
    proficiency_level TEXT,
    score REAL NOT NULL,
    evidence_count INTEGER NOT NULL DEFAULT 0,
    median_impact REAL,
    impact_p25 REAL,
    impact_p75 REAL,
    learner_count INTEGER,
    impact_variance REAL,
    window_start TEXT,
    window_end TEXT,
    computation_spec TEXT NOT NULL DEFAULT 'v2',
    cid TEXT,                                                                                                               -- content ID (BLAKE3 hash) of reputation proof
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    input_policy_state TEXT NOT NULL DEFAULT 'valid' CHECK (input_policy_state IN ('valid', 'needs_refresh', 'excluded')),
    input_fingerprint TEXT
);

CREATE TABLE reputation_snapshot_inputs (
    snapshot_id TEXT PRIMARY KEY REFERENCES reputation_snapshots(id),
    context_json TEXT NOT NULL CHECK (json_valid(context_json))
);

CREATE TABLE reputation_snapshots (
    id TEXT PRIMARY KEY,
    actor_address TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    role TEXT NOT NULL,
    skill_count INTEGER NOT NULL DEFAULT 0,
    tx_status TEXT NOT NULL DEFAULT 'pending',            -- pending|building|submitted|confirmed|failed
    tx_hash TEXT,
    error_message TEXT,
    snapshot_at TEXT NOT NULL DEFAULT (datetime('now')),
    confirmed_at TEXT,
    computation_spec TEXT,
    credential_id TEXT REFERENCES credentials(id)
);

CREATE TABLE role_assessments (
    id TEXT PRIMARY KEY,
    org_id TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    role_title TEXT NOT NULL,                                             -- e.g. "SRE L4"
    job_description TEXT,                                                 -- JD text
    course_id TEXT REFERENCES courses(id),                                -- backing assessment
    skill_ids TEXT,                                                       -- JSON array of required skill ids
    issuance_policy_json TEXT,                                            -- serialized IssuancePolicy (P0)
    required_assurance_level TEXT,                                        -- local|anchored|high_assurance
    status TEXT NOT NULL DEFAULT 'draft',                                 -- draft|published|archived
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE sentinel_holdout_refs (
    id TEXT PRIMARY KEY,
    encrypted_cid TEXT NOT NULL,
    model_kind TEXT NOT NULL,                            -- 'keystroke' | 'mouse'
    threshold INTEGER NOT NULL,
    key_policy TEXT NOT NULL,                            -- JSON: sealed-share envelope
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE sentinel_user_models (
    user_address TEXT NOT NULL,
    device_fp_prefix TEXT NOT NULL,
    model_kind TEXT NOT NULL,
    weights_json TEXT NOT NULL,
    train_loss REAL,
    trained_epochs INTEGER NOT NULL DEFAULT 0,
    training_samples INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (user_address, device_fp_prefix, model_kind)
);

CREATE TABLE skill_prerequisites (
    skill_id TEXT NOT NULL REFERENCES skills(id),
    prerequisite_id TEXT NOT NULL REFERENCES skills(id),
    PRIMARY KEY (skill_id, prerequisite_id),
    CHECK (skill_id != prerequisite_id)
);

CREATE TABLE skill_relations (
    skill_id TEXT NOT NULL REFERENCES skills(id),
    related_skill_id TEXT NOT NULL REFERENCES skills(id),
    relation_type TEXT NOT NULL DEFAULT 'related',         -- related|complementary|alternative
    PRIMARY KEY (skill_id, related_skill_id),
    CHECK (skill_id != related_skill_id)
);

CREATE TABLE skills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    subject_id TEXT NOT NULL REFERENCES subjects(id),
    bloom_level TEXT NOT NULL DEFAULT 'apply',           -- remember|understand|apply|analyze|evaluate|create
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    synonyms TEXT
);

CREATE TABLE stake_pubkey_registry (
    stake_address TEXT NOT NULL,                                   -- Cardano stake addr (bech32)
    public_key_hex TEXT NOT NULL,                                  -- Ed25519 libp2p pubkey, lowercase hex
    valid_from INTEGER NOT NULL,                                   -- unix secs
    valid_until INTEGER,                                           -- unix secs, NULL = open-ended
    source TEXT NOT NULL CHECK (source IN ('chain', 'snapshot')),
    on_chain_tx TEXT,                                              -- tx hash, NULL for snapshot-only
    snapshot_sig TEXT,                                             -- multisig hex, NULL for chain rows
    last_verified INTEGER NOT NULL DEFAULT 0,                      -- unix secs of last chain re-check
    PRIMARY KEY (stake_address, public_key_hex, valid_from)
);

CREATE TABLE subject_fields (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    icon_emoji TEXT
);

CREATE TABLE subjects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    subject_field_id TEXT NOT NULL REFERENCES subject_fields(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE sync_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT NOT NULL,                          -- evidence|catalog|taxonomy|governance
    entity_id TEXT NOT NULL,
    direction TEXT NOT NULL,                            -- sent|received
    peer_id TEXT,                                       -- Which peer (null = broadcast)
    signature TEXT,
    synced_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE sync_queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    table_name TEXT NOT NULL,
    row_id TEXT NOT NULL,                               -- PK of the changed row
    operation TEXT NOT NULL,                            -- insert|update|delete
    row_data TEXT,                                      -- JSON snapshot of the row (null for delete)
    updated_at TEXT NOT NULL,                           -- Timestamp of the change (LWW tiebreaker)
    queued_at TEXT NOT NULL DEFAULT (datetime('now')),
    delivered_to TEXT DEFAULT '[]'                      -- JSON array of device_ids that received it
);

CREATE TABLE sync_state (
    device_id TEXT NOT NULL REFERENCES devices(id),
    table_name TEXT NOT NULL,                        -- enrollments|element_progress|course_notes|evidence_records|skill_proof_evidence
    last_synced_at TEXT NOT NULL,                    -- ISO 8601 timestamp of last sync
    row_count INTEGER NOT NULL DEFAULT 0,            -- Number of rows synced
    PRIMARY KEY (device_id, table_name)
);

CREATE TABLE taxonomy_versions (
    version INTEGER PRIMARY KEY,
    cid TEXT NOT NULL,                                   -- content ID (BLAKE3 hash) of the full taxonomy document
    previous_cid TEXT,                                   -- CID of the previous version
    ratified_by TEXT,                                    -- DAO committee multisig info
    ratified_at TEXT,
    signature TEXT,                                      -- Ed25519 signature
    applied_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE tutoring_sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    ticket TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'ended', 'cancelled')),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at TEXT
);

CREATE TABLE username_claims (
    username TEXT PRIMARY KEY,
    did TEXT NOT NULL,
    claimed_at INTEGER NOT NULL,
    tier INTEGER NOT NULL DEFAULT 0,                     -- 0 bare | 1 receipted | 2 anchored
    claim_json TEXT NOT NULL,                            -- full UsernameClaim
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    anchor_verified INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE video_chapters (
    id TEXT PRIMARY KEY,
    element_id TEXT NOT NULL REFERENCES course_elements(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    start_seconds INTEGER NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);


CREATE INDEX idx_app_settings_scope_updated ON app_settings(scope, updated_at);
CREATE INDEX idx_assessment_attempts_history ON assessment_attempts(subject_did, skill_id, started_at DESC);
CREATE INDEX idx_assessment_attempts_open ON assessment_attempts(subject_did, started_at DESC) WHERE graded_at IS NULL AND ended_at IS NULL;
CREATE INDEX idx_assessment_attempts_subject ON assessment_attempts(subject_did, skill_id);
CREATE INDEX idx_assessment_item_skills_skill ON assessment_item_skills(skill_id);
CREATE INDEX idx_assessment_items_bank ON assessment_items(bank_id);
CREATE INDEX idx_assessment_items_skill ON assessment_items(skill_id, ratified);
CREATE INDEX idx_attempt_items_item ON attempt_items(item_id);
CREATE INDEX idx_calls_classroom ON classroom_calls(classroom_id, status);
CREATE INDEX idx_catalog_author ON catalog(author_address);
CREATE INDEX idx_catalog_kind ON catalog(kind);
CREATE INDEX idx_chain_submission_history_operation ON chain_submission_history(network, operation_kind, operation_id);
CREATE INDEX idx_chain_submissions_recovery ON chain_submissions(network, operation_kind, applied_at, updated_at);
CREATE INDEX idx_chain_submissions_status ON chain_submissions(network, status);
CREATE INDEX idx_chain_submissions_window ON chain_submissions(network, invalid_from_slot);
CREATE INDEX idx_channels_classroom ON classroom_channels(classroom_id, position);
CREATE INDEX idx_classrooms_owner ON classrooms(owner_address);
CREATE INDEX idx_classrooms_status ON classrooms(status);
CREATE INDEX idx_completion_obs_pending ON completion_observations(credential_id) WHERE credential_id IS NULL;
CREATE INDEX idx_completion_obs_subject ON completion_observations(subject_pubkey);
CREATE INDEX idx_completion_witness_due ON completion_witness_requests(next_attempt_at, operation_id) WHERE blocked = 0;
CREATE INDEX idx_content_mappings_blake3 ON content_mappings(blake3_hash);
CREATE INDEX idx_course_completion_endorsements_claim ON course_completion_endorsements(claim_id, created_at);
CREATE INDEX idx_courses_author ON courses(author_address);
CREATE INDEX idx_courses_kind ON courses(kind);
CREATE INDEX idx_courses_status ON courses(status);
CREATE INDEX idx_credential_allowlist_cred ON credential_allowlist(credential_id);
CREATE INDEX idx_credential_anchors_status ON credential_anchors(anchor_status, next_attempt_at);
CREATE INDEX idx_credentials_auto_issued ON credentials(auto_issued, subject_did);
CREATE INDEX idx_credentials_issuer ON credentials(issuer_did);
CREATE INDEX idx_credentials_pending_issuer ON credentials_pending_verification(issuer_did);
CREATE INDEX idx_credentials_skill ON credentials(skill_id) WHERE skill_id IS NOT NULL;
CREATE INDEX idx_credentials_status ON credentials(status_list_id, status_list_index) WHERE status_list_id IS NOT NULL;
CREATE INDEX idx_credentials_subject ON credentials(subject_did);
CREATE INDEX idx_credentials_supersedes ON credentials(supersedes) WHERE supersedes IS NOT NULL;
CREATE INDEX idx_credentials_witness_tx ON credentials(witness_tx_hash) WHERE witness_tx_hash IS NOT NULL;
CREATE INDEX idx_derived_skill_states_skill ON derived_skill_states(skill_id);
CREATE INDEX idx_derived_skill_states_subject ON derived_skill_states(subject_did);
CREATE INDEX idx_devices_local ON devices(is_local);
CREATE INDEX idx_dss_history_subject_skill ON derived_skill_state_history(subject_did, skill_id, snapshot_date);
CREATE INDEX idx_element_progress_enrollment ON element_progress(enrollment_id);
CREATE INDEX idx_element_submissions_element ON element_submissions(element_id);
CREATE INDEX idx_element_submissions_enrollment ON element_submissions(enrollment_id);
CREATE INDEX idx_element_submissions_grader ON element_submissions(grader_cid);
CREATE INDEX idx_enrollments_course ON enrollments(course_id);
CREATE INDEX idx_enrollments_course_document ON enrollments(course_id, course_document_cid);
CREATE INDEX idx_evidence_release_owed ON integrity_evidence_release(revoke_wanted_at) WHERE revoke_wanted_at IS NOT NULL AND revoked_at IS NULL;
CREATE INDEX idx_flag_notice_untold ON integrity_flag_notice(told_at) WHERE told_at IS NULL;
CREATE UNIQUE INDEX idx_goal_templates_key ON goal_templates(kind, key);
CREATE INDEX idx_goal_templates_kind ON goal_templates(kind);
CREATE INDEX idx_governance_genesis_trust_scope ON governance_genesis_trust_anchors(scope_type, scope_id);
CREATE INDEX idx_integrity_evidence_expires ON integrity_evidence(expires_at);
CREATE INDEX idx_integrity_evidence_session ON integrity_evidence(session_id);
CREATE INDEX idx_integrity_snapshots_session ON integrity_snapshots(session_id);
CREATE INDEX idx_interview_criteria_session ON interview_criteria(session_id, position);
CREATE INDEX idx_interview_followups_session ON interview_followups(session_id, status, created_at DESC);
CREATE INDEX idx_interview_notes_session ON interview_notes(session_id, created_at);
CREATE INDEX idx_interview_participants_session ON interview_participants(session_id, created_at);
CREATE INDEX idx_interview_sessions_expiry ON interview_sessions(expires_at);
CREATE INDEX idx_interview_sessions_status ON interview_sessions(status, created_at DESC);
CREATE INDEX idx_interview_transcript_session ON interview_transcript_segments(session_id, start_ms, created_at);
CREATE INDEX idx_irl_submissions_course ON plugin_irl_submissions(course_id);
CREATE INDEX idx_irl_submissions_learner ON plugin_irl_submissions(learner_did);
CREATE INDEX idx_irl_submissions_plugin ON plugin_irl_submissions(plugin_cid);
CREATE INDEX idx_irl_submissions_status ON plugin_irl_submissions(status);
CREATE INDEX idx_join_req_address ON classroom_join_requests(stake_address);
CREATE INDEX idx_join_req_classroom ON classroom_join_requests(classroom_id, status);
CREATE UNIQUE INDEX idx_join_requests_unique_pending ON classroom_join_requests(classroom_id, stake_address) WHERE status = 'pending';
CREATE INDEX idx_key_registry_active ON key_registry(did) WHERE valid_until IS NULL;
CREATE INDEX idx_key_registry_did_valid_from ON key_registry(did, valid_from);
CREATE INDEX idx_members_address ON classroom_members(stake_address);
CREATE INDEX idx_members_classroom ON classroom_members(classroom_id);
CREATE INDEX idx_messages_channel ON classroom_messages(channel_id, sent_at);
CREATE INDEX idx_messages_classroom ON classroom_messages(classroom_id, sent_at);
CREATE INDEX idx_opinions_author ON opinions(author_address);
CREATE INDEX idx_opinions_pending_author ON opinions_pending_verification(author_address);
CREATE INDEX idx_opinions_subject ON opinions(subject_field_id, published_at DESC);
CREATE INDEX idx_opinions_withdrawn ON opinions(withdrawn);
CREATE INDEX idx_organizations_owner ON organizations(owner_address);
CREATE INDEX idx_peer_profiles_username ON peer_profiles(username);
CREATE INDEX idx_peers_last_seen ON peers(last_seen);
CREATE INDEX idx_pinboard_observations_active ON pinboard_observations(subject_did) WHERE revoked_at IS NULL;
CREATE INDEX idx_pinboard_observations_pinner ON pinboard_observations(pinner_did);
CREATE INDEX idx_pinboard_observations_subject ON pinboard_observations(subject_did);
CREATE INDEX idx_plugin_catalog_author ON plugin_catalog(author_did);
CREATE INDEX idx_plugin_catalog_source ON plugin_catalog(source);
CREATE INDEX idx_plugin_dependencies_dep ON plugin_dependencies(dependency_cid);
CREATE INDEX idx_plugin_installed_author ON plugin_installed(author_did);
CREATE INDEX idx_presentations_seen_audience ON presentations_seen(audience);
CREATE INDEX idx_question_banks_skill ON question_banks(skill_id);
CREATE INDEX idx_registry_address_window ON stake_pubkey_registry(stake_address, valid_from, valid_until);
CREATE INDEX idx_reputation_actor ON reputation_assertions(actor_address);
CREATE INDEX idx_reputation_role_skill ON reputation_assertions(role, skill_id, proficiency_level);
CREATE INDEX idx_reputation_skill ON reputation_assertions(skill_id);
CREATE UNIQUE INDEX idx_reputation_snapshots_credential ON reputation_snapshots(credential_id) WHERE credential_id IS NOT NULL;
CREATE INDEX idx_role_assessments_org ON role_assessments(org_id);
CREATE INDEX idx_sentinel_holdout_kind ON sentinel_holdout_refs(model_kind);
CREATE INDEX idx_sentinel_user_models_kind ON sentinel_user_models(model_kind);
CREATE INDEX idx_snapshots_actor ON reputation_snapshots(actor_address);
CREATE INDEX idx_snapshots_status ON reputation_snapshots(tx_status);
CREATE INDEX idx_snapshots_subject ON reputation_snapshots(subject_id);
CREATE INDEX idx_status_lists_issuer ON credential_status_lists(issuer_did);
CREATE INDEX idx_sync_log_entity ON sync_log(entity_type, entity_id);
CREATE INDEX idx_sync_queue_queued ON sync_queue(queued_at);
CREATE INDEX idx_sync_queue_table ON sync_queue(table_name);
CREATE INDEX idx_username_claims_did ON username_claims(did);
CREATE INDEX idx_video_chapters_element ON video_chapters(element_id, position);

CREATE VIEW current_reputation_assertions AS
SELECT * FROM reputation_assertions WHERE input_policy_state = 'valid';

CREATE TRIGGER completion_request_existing_journal AFTER INSERT ON completion_witness_requests
WHEN EXISTS (SELECT 1 FROM chain_submissions WHERE network = 'cardano-preprod'
    AND operation_kind = 'completion_witness' AND operation_id = NEW.operation_id)
BEGIN
    UPDATE completion_witness_requests SET blocked = 1 WHERE operation_id = NEW.operation_id;
END;

CREATE TRIGGER completion_request_journal_handoff AFTER INSERT ON chain_submissions
WHEN NEW.network = 'cardano-preprod' AND NEW.operation_kind = 'completion_witness'
BEGIN
    UPDATE completion_witness_requests SET blocked = 1 WHERE operation_id = NEW.operation_id;
END;

CREATE TRIGGER snapshot_submission_checkpoint AFTER INSERT ON chain_submissions
WHEN NEW.network = 'cardano-preprod' AND NEW.operation_kind = 'reputation_snapshot'
BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM reputation_snapshot_inputs WHERE snapshot_id = NEW.operation_id
            AND context_json = NEW.context_json
    ) THEN RAISE(ABORT, 'snapshot checkpoint differs from frozen inputs') END;
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM reputation_snapshots WHERE id = NEW.operation_id
            AND tx_hash IS NOT NULL AND tx_hash != NEW.tx_hash
    ) THEN RAISE(ABORT, 'snapshot already has a different transaction') END;
    UPDATE reputation_snapshots SET tx_status = 'outcome_unknown', tx_hash = NEW.tx_hash,
        error_message = NULL, confirmed_at = NULL WHERE id = NEW.operation_id;
END;
"#;
