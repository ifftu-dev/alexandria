# Database Schema

Status: live

> Alexandria — SQLite (local-first)

> **Generated** from `src-tauri/src/db/schema.rs` by
> `scripts/db/generate-schema-doc.py`. Do not edit by hand; regenerate, or run
> it with `--check` to see whether this file is stale.

**Engine**: SQLCipher (rusqlite, `bundled-sqlcipher`) — each profile is its own encrypted database, opened with `PRAGMA key`.
**Schema**: 103 migrations from a baseline, family `alexandria.profile`, epoch 1.
**Objects**: 237 tables, 169 indexes, 3 views, 33 triggers.

---

## How the schema is managed

Migration 1, `MIGRATION_001_BASELINE`, creates the core schema. It replaced a
chain of 94 migrations: that chain was replayed into a database, the result
was dumped, the retired tables and columns were removed, and parity was checked
object by object. Later migrations append to it. The runner in `db/mod.rs`
applies them atomically, one transaction each, records them in `_migrations`,
and requires a database's history to be an exact prefix of this list:

1. `baseline`
2. `instructor_studio`
3. `private_personhood_receipts`
4. `decision_shadow_samples`
5. `assessment_submission`
6. `demo_opinion_examples`
7. `opinion_threads`
8. `tutoring_presence`
9. `developer_discussion_drafts`
10. `developer_draft_subject_field`
11. `hiring_responses`
12. `status_list_publication`
13. `attempt_role_target`
14. `session_device_attestation`
15. `organisation_access`
16. `interview_panel_link`
17. `interview_integrity_reports`
18. `call_kinds`
19. `ai_chat`
20. `ai_chat_practice`
21. `learning_memory`
22. `ai_connection_approvals`
23. `ai_chat_search`
24. `ai_chat_goal_bindings`
25. `ai_chat_artifacts`
26. `course_notes_body`
27. `ai_chat_actions`
28. `notifications`
29. `notification_recipient_lifecycle`
30. `notification_mutation_body`
31. `push_error_codes`
32. `subject_field_atlas_slot`
33. `anchor_batches`
34. `probe_contract`
35. `integrity_response_items`
36. `trust_profiles`
37. `interview_criterion_followups`
38. `llm_probes`
39. `integrity_observed_items`
40. `integrity_pending_flags`
41. `key_registry_lookup_only`
42. `status_list_valid_from`
43. `exchange_requests`
44. `packages`
45. `package_attempts`
46. `learning_records`
47. `record_sending`
48. `cmi5_sessions`
49. `plugin_identity`
50. `attempt_item_manifest`
51. `hosted_attempt_keys`
52. `learning_record_tombstones`
53. `guardian_approvals`
54. `guardian_approval_subjects`
55. `unit_statement_outbox`
56. `status_list_documents`
57. `interview_panel_sent_scorecard`
58. `search_history`
59. `enrollment_last_lesson`
60. `interview_consent_provenance`
61. `chat_message_cached_input`
62. `chat_title_origin`
63. `reading_positions`
64. `ranked_keyword_search`
65. `meaning_search_vectors`
66. `enrollment_bookmarks`
67. `authenticated_interview_choices`
68. `guardian_family_learning`
69. `guardian_notebook_covers`
70. `safety_delivery`
71. `guardian_link_offers`
72. `guardian_assessment_breakdown`
73. `family_planner_receipts`
74. `guardian_offer_identity`
75. `course_staff_lists`
76. `irl_preview_receipts`
77. `irl_attempts`
78. `irl_reviews`
79. `irl_delivery`
80. `submission_review_context`
81. `irl_replacement_receipt`
82. `content_names`
83. `classroom_sync`
84. `guardian_activation`
85. `classroom_identity`
86. `demo_governance`
87. `opportunities`
88. `applications`
89. `hiring_messages`
90. `hiring_followups`
91. `presence`
92. `status_list_purposes`
93. `notebook_anchors_and_video_signals`
94. `councils`
95. `council_cases`
96. `application_guardian_approval`
97. `course_credit`
98. `course_overlap`
99. `course_overlap_whole`
100. `lesson_made_with`
101. `practice_lessons`
102. `lesson_captions`
103. `studio_videos`

A database is stamped with its schema family before any normal query runs:

- `PRAGMA application_id` = `162_114_141` — the first four bytes of `sha256("alexandria.profile")`, masked positive. A file carrying any other value was written by something else.
- `PRAGMA user_version` = `1` — the family epoch. A new baseline bumps it; ordinary migrations never do.
- `_schema_identity` — one row naming the family and epoch, so a refusal can say what a file belongs to.

`validate_or_stamp_identity` in `db/mod.rs` stamps an empty file and refuses
everything else that does not match: a file with tables but no stamp (the old
chain), a foreign `application_id`, an epoch ahead of this build, an epoch
behind it, or a header that disagrees with `_schema_identity`. A refusal
never converts or deletes the file. Pre-launch data is disposable, which is
why there is no upgrade path from the old chain.

## Deliberately absent

These tables existed in the old chain and are not created by the baseline.
Each lost the code that gave it authority; `forbidden_tables_are_absent` in
`db/schema_tests.rs` fails if one returns.

- `credential_challenges`
- `credential_challenge_votes`
- `plugin_attestations`
- `plugin_advisories`
- `sentinel_kill_switch`
- `sentinel_weights_blocklist`
- `sentinel_priors`
- `integrity_attestations`
- `onchain_governance_queue`
- `governance_daos`
- `governance_dao_members`
- `governance_proposals`
- `governance_elections`
- `governance_election_nominees`
- `governance_election_votes`
- `governance_proposal_votes`
- `bank_questions`
- `question_bank_versions`
- `opinion_withdrawals`

Columns dropped with them: `local_identity.account_role` (superseded by the
`account_roles` set) and the CIP-68 columns on `reputation_snapshots`
(`policy_id`, `ref_asset_name`, `user_asset_name`, `snapshot_format`,
`snapshot_scope`).

---

## Design principles

- **Deterministic IDs**: most entities use `hex(blake2b_256(parts.join("|")))` rather than generated UUIDs.
- **Singleton identity per profile**: `local_identity` has `CHECK (id = 1)`. Each profile is its own database file, so the singleton is per profile, not per device.
- **No server tables**: the app is profile-based and local-first.
- **External content**: course content, published profiles and evidence bundles live in the iroh content store as BLAKE3-addressed blobs; SQLite holds metadata, references and caches.
- **Standards packages**: a package archive lives in the content store, or as a draft in the profile's `packages/` directory, and its extracted files in `packagecache/`; SQLite holds package descriptions and attempt state.
- **Package results never reach grading**: the four `package_element_*` triggers refuse a submission, a skill tag, a plugin or a plugin configuration on a package element, because a package's result is a self-report from untrusted script.
- **Text timestamps**: ISO-8601 `TEXT`, for portability and inspection.
- **Canonical source**: exact DDL, defaults, `CHECK` constraints and indexes are in `src-tauri/src/db/schema.rs`. This document is a rendering of it.

---

## Tables by domain

### Private synthetic receipts (1)

#### `personhood_private_challenges`

- `nonce` TEXT PK
- `session_id` TEXT NOT NULL
- `subject_did` TEXT NOT NULL
- `network_id` TEXT NOT NULL
- `challenge_json` TEXT NOT NULL
- `created_at` INTEGER NOT NULL
- `expires_at` INTEGER NOT NULL
- `state` TEXT NOT NULL
- `submission_digest` TEXT
- `receipt_json` TEXT

### Identity (1)

#### `local_identity`

- `id` INTEGER PK — Singleton
- `stake_address` TEXT NOT NULL
- `payment_address` TEXT NOT NULL
- `display_name` TEXT
- `bio` TEXT
- `avatar_cid` TEXT
- `mnemonic_enc` BLOB — Encrypted mnemonic (OS keychain preferred, this is fallback)
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `profile_hash` TEXT
- `device_id` TEXT
- `x25519_public_key` BLOB
- `username` TEXT
- `visibility` TEXT NOT NULL default `'public'`
- `birthdate` TEXT
- `activation_state` TEXT NOT NULL default `'active'`
- `account_roles` TEXT NOT NULL default `'["learner"]'`

### Guardianship (13)

#### `guardian_activity_items`

- `id` TEXT PK
- `link_id` TEXT NOT NULL → `guardian_links.id`
- `idempotency_key` TEXT NOT NULL
- `item_kind` TEXT NOT NULL
- `source_entity_id` TEXT NOT NULL
- `title` TEXT NOT NULL default `''`
- `summary` TEXT NOT NULL default `''`
- `evidence_level` TEXT NOT NULL default `'summary'`
- `payload_json` TEXT NOT NULL
- `occurred_at` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`
- `seen_at` TEXT

#### `guardian_activity_rows`

- `link_id` TEXT PK → `guardian_links.id`
- `table_name` TEXT PK
- `entity_id` TEXT PK
- `payload_json` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

#### `guardian_approval_deliveries`

- `request_id` TEXT PK → `guardian_approval_requests.id`
- `link_id` TEXT PK → `guardian_links.id`
- `status` TEXT NOT NULL

#### `guardian_approval_requests`

- `id` TEXT PK — the request id both sides use
- `kind` TEXT NOT NULL
- `subject` TEXT NOT NULL — what it is about here: the connection, the pending destination or the access request
- `payload_json` TEXT NOT NULL — what the guardian sees, as sent
- `binding` TEXT NOT NULL — an answer applies only with this binding: a connection's endpoint, else a digest of the payload
- `status` TEXT NOT NULL
- `expires_at` TEXT — when it lapses (a grant's access request), RFC 3339
- `decided_by_link` TEXT — the guardian link whose answer or withdrawal settled it
- `decided_by_name` TEXT — that guardian's name as the link knew it
- `note` TEXT — how its kind ended it, such as allowed_after_expiry
- `requested_at` TEXT NOT NULL
- `decided_at` TEXT
- `dismissed` INTEGER NOT NULL default `0` — the ward dismissed the notice of its outcome

#### `guardian_assessment_disclosures`

- `id` TEXT PK
- `attempt_id` TEXT NOT NULL
- `link_id` TEXT NOT NULL → `guardian_links.id`
- `disclosure_scope` TEXT NOT NULL
- `is_practice` INTEGER NOT NULL default `0`
- `preview_summary` TEXT NOT NULL default `''`
- `locked_at` TEXT NOT NULL default `datetime('now')`
- `share_breakdown` INTEGER NOT NULL default `0`
- `graded_items` INTEGER
- `full_credit_items` INTEGER

#### `guardian_attempt_audiences`

- `attempt_id` TEXT PK

#### `guardian_child_identities`

- `child_key` TEXT PK
- `link_id` TEXT → `guardian_links.id`
- `local_profile_id` TEXT
- `display_name` TEXT NOT NULL
- `cover_preset` TEXT NOT NULL default `'paper_fox'`
- `cover_image_cid` TEXT
- `cover_story` TEXT NOT NULL default `''`
- `accent_color` TEXT NOT NULL default `'copper'`
- `chart_pattern` TEXT NOT NULL default `'solid'`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `cover_image` TEXT
- `cover_revision` TEXT

#### `guardian_links`

- `id` TEXT PK
- `side` TEXT NOT NULL
- `peer_did` TEXT NOT NULL
- `peer_stake_address` TEXT
- `peer_peer_id` TEXT
- `peer_display_name` TEXT
- `shared_key` BLOB NOT NULL
- `status` TEXT NOT NULL
- `guardian_vc_id` TEXT
- `revoke_pending` INTEGER NOT NULL default `0`
- `access_revision` INTEGER NOT NULL default `0`
- `invite_code_hash` TEXT
- `child_birthdate` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `last_sync_at` TEXT
- `linked_from` TEXT
- `boundary_items` TEXT
- `paused_at` TEXT
- `resume_from` TEXT
- `pause_reason_private` TEXT
- `link_label` TEXT NOT NULL default `'linked_adult'`
- `offer_adult_name` TEXT
- `peer_seen_at` TEXT
- `activated_at` TEXT
- `offer_seen_at` TEXT
- `presence_audience` TEXT
- `presence_last_seen` TEXT
- `presence_rules_at` INTEGER
- `presence_rules_sent` INTEGER NOT NULL default `0`

#### `guardian_observations`

- `id` TEXT PK
- `child_key` TEXT NOT NULL
- `activity_id` TEXT → `family_activities.id`
- `observed_on` TEXT NOT NULL
- `body` TEXT NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `guardian_outbox`

- `id` TEXT PK
- `link_id` TEXT NOT NULL → `guardian_links.id`
- `idempotency_key` TEXT NOT NULL
- `item_kind` TEXT NOT NULL
- `source_entity_id` TEXT
- `payload_json` TEXT NOT NULL
- `status` TEXT NOT NULL default `'queued'`
- `auth_state` TEXT NOT NULL default `'authorized'`
- `attempts` INTEGER NOT NULL default `0`
- `last_error` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `delivered_at` TEXT

#### `guardian_pending_invites`

- `code_hash` TEXT PK
- `shared_key` BLOB NOT NULL
- `expires_at` TEXT NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`
- `offer_id` TEXT
- `offer_name` TEXT
- `offer_did` TEXT
- `offer_digest` TEXT
- `confirmed` INTEGER NOT NULL default `0`
- `code` TEXT
- `offer_link_id` TEXT
- `offer_peer_id` TEXT
- `offer_seen` INTEGER NOT NULL default `0`
- `peer_seen_at` TEXT

#### `guardian_shares`

- `id` TEXT PK
- `share_group_id` TEXT NOT NULL
- `link_id` TEXT NOT NULL → `guardian_links.id`
- `item_kind` TEXT NOT NULL
- `source_id` TEXT
- `title` TEXT NOT NULL
- `summary` TEXT NOT NULL default `''`
- `learner_words` TEXT
- `help_style` TEXT
- `attachment_cid` TEXT
- `payload_json` TEXT NOT NULL
- `delivery_status` TEXT NOT NULL default `'waiting_for_connection'`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `delivered_at` TEXT
- `seen_at` TEXT

#### `guardian_ward_requests`

- `id` TEXT PK
- `link_id` TEXT PK → `guardian_links.id`
- `kind` TEXT NOT NULL
- `payload_json` TEXT NOT NULL
- `binding` TEXT NOT NULL
- `requested_at` TEXT NOT NULL
- `expires_at` TEXT
- `status` TEXT NOT NULL
- `by_other` INTEGER NOT NULL default `0` — another guardian answered or withdrew it
- `by_name` TEXT — that guardian, as the ward knows them
- `answer` TEXT — this guardian's latest answer
- `delivered` INTEGER NOT NULL default `0` — that answer reached the ward
- `received_at` TEXT NOT NULL
- `decided_at` TEXT

### Family planner (4)

#### `family_activities`

- `id` TEXT PK
- `title` TEXT NOT NULL
- `description` TEXT NOT NULL default `''`
- `scheduled_day` TEXT NOT NULL
- `duration_minutes` INTEGER NOT NULL default `15`
- `materials_json` TEXT NOT NULL default `'[]'`
- `status` TEXT NOT NULL default `'planned'`
- `evidence_ref` TEXT
- `guardian_guide` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `ended_at` TEXT

#### `family_activity_participants`

- `activity_id` TEXT PK → `family_activities.id`
- `child_key` TEXT PK
- `display_order` INTEGER NOT NULL default `0`
- `role_title` TEXT NOT NULL default `''`
- `role_prompt` TEXT NOT NULL default `''`
- `completion_state` TEXT NOT NULL default `'open'`
- `learner_response` TEXT
- `learner_note` TEXT
- `responded_at` TEXT
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `family_goals`

- `id` TEXT PK
- `child_key` TEXT NOT NULL
- `title` TEXT NOT NULL
- `description` TEXT NOT NULL default `''`
- `skill_ids_json` TEXT NOT NULL default `'[]'`
- `authorship` TEXT NOT NULL
- `proposed_by` TEXT NOT NULL
- `learner_accepted` INTEGER NOT NULL default `0`
- `guardian_accepted` INTEGER NOT NULL default `0`
- `is_private` INTEGER NOT NULL default `0`
- `status` TEXT NOT NULL default `'active'`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `family_planner_receipts`

- `child_key` TEXT PK
- `id` TEXT PK

### Child safety (8)

#### `blocked_hosts`

- `host_id` TEXT PK
- `host_display_name` TEXT
- `reason` TEXT
- `blocked_at` TEXT NOT NULL default `datetime('now')`

#### `safety_appointments`

- `slot` TEXT PK
- `revision` INTEGER NOT NULL
- `policy_retired` INTEGER NOT NULL default `0`
- `document` TEXT NOT NULL
- `side` TEXT NOT NULL
- `sealing_key` BLOB
- `issuer_signing_key` BLOB

#### `safety_contacts`

- `id` TEXT PK
- `contact_kind` TEXT NOT NULL
- `display_name` TEXT NOT NULL
- `organisation_name` TEXT
- `peer_did` TEXT
- `peer_id` TEXT
- `link_id` TEXT → `guardian_links.id`
- `managed_by` TEXT NOT NULL
- `verified` INTEGER NOT NULL default `0`
- `delivery_tested` INTEGER NOT NULL default `0`
- `delivery_tested_at` TEXT
- `available` INTEGER NOT NULL default `1`
- `external_help_guidance` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `safety_family_availability`

- `link_id` TEXT PK → `guardian_links.id`
- `available` INTEGER NOT NULL

#### `safety_help_requests`

- `id` TEXT PK
- `contact_id` TEXT NOT NULL → `safety_contacts.id`
- `recipient_kind` TEXT NOT NULL
- `link_id` TEXT → `guardian_links.id`
- `message_text` TEXT NOT NULL
- `delivery_status` TEXT NOT NULL default `'waiting_for_connection'`
- `is_simulated_pilot` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `delivered_at` TEXT
- `seen_at` TEXT
- `stopped_at` TEXT

#### `safety_host_plan`

- `id` INTEGER PK
- `ticket` TEXT NOT NULL

#### `safety_inbox`

- `route` TEXT PK
- `request_id` TEXT PK
- `sender` TEXT NOT NULL
- `message` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `CURRENT_TIMESTAMP`
- `seen_at` TEXT

#### `tutor_room_approvals`

- `id` TEXT PK
- `room_id` TEXT
- `host_id` TEXT NOT NULL
- `host_display_name` TEXT
- `link_id` TEXT → `guardian_links.id`
- `status` TEXT NOT NULL default `'pending'`
- `requested_at` TEXT NOT NULL default `datetime('now')`
- `decided_at` TEXT

### Palette search (3)

#### `keyword_documents`

- `rowid` INTEGER PK
- `kind` TEXT NOT NULL
- `entry_id` TEXT NOT NULL
- `title` TEXT NOT NULL
- `body` TEXT NOT NULL

#### `keyword_search_fts`

- `title` ANY
- `body` ANY

#### `meaning_vectors`

- `document_id` INTEGER PK → `keyword_documents.rowid`
- `input_hash` BLOB NOT NULL
- `revision` TEXT NOT NULL
- `vector` BLOB NOT NULL

### Taxonomy (6)

#### `skill_prerequisites`

- `skill_id` TEXT PK → `skills.id`
- `prerequisite_id` TEXT PK → `skills.id`

#### `skill_relations`

- `skill_id` TEXT PK → `skills.id`
- `related_skill_id` TEXT PK → `skills.id`
- `relation_type` TEXT NOT NULL default `'related'` — related|complementary|alternative

#### `skills`

- `id` TEXT PK
- `name` TEXT NOT NULL
- `description` TEXT
- `subject_id` TEXT NOT NULL → `subjects.id`
- `bloom_level` TEXT NOT NULL default `'apply'` — remember|understand|apply|analyze|evaluate|create
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `synonyms` TEXT

#### `subject_fields`

- `id` TEXT PK
- `name` TEXT NOT NULL
- `description` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `icon_emoji` TEXT
- `atlas_slot` INTEGER

#### `subjects`

- `id` TEXT PK
- `name` TEXT NOT NULL
- `description` TEXT
- `subject_field_id` TEXT NOT NULL → `subject_fields.id`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `taxonomy_versions`

- `version` INTEGER PK
- `cid` TEXT NOT NULL — content ID (BLAKE3 hash) of the full taxonomy document
- `previous_cid` TEXT — CID of the previous version
- `ratified_by` TEXT — DAO committee multisig info
- `ratified_at` TEXT
- `signature` TEXT — Ed25519 signature
- `applied_at` TEXT NOT NULL default `datetime('now')`

### Courses and learning (16)

#### `catalog`

- `course_id` TEXT PK
- `title` TEXT NOT NULL
- `description` TEXT
- `author_address` TEXT NOT NULL
- `content_cid` TEXT NOT NULL
- `thumbnail_cid` TEXT
- `tags` TEXT — JSON array
- `skill_ids` TEXT — JSON array of skill IDs
- `version` INTEGER NOT NULL default `1`
- `published_at` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`
- `pinned` INTEGER default `0`
- `on_chain_tx` TEXT
- `signature` TEXT NOT NULL — Author's signature over the record
- `kind` TEXT NOT NULL default `'course'`

#### `course_chapters`

- `id` TEXT PK
- `course_id` TEXT NOT NULL → `courses.id`
- `title` TEXT NOT NULL
- `description` TEXT
- `position` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `course_elements`

- `id` TEXT PK
- `chapter_id` TEXT NOT NULL → `course_chapters.id`
- `title` TEXT NOT NULL
- `element_type` TEXT NOT NULL — video|text|quiz|interactive|assessment
- `content_cid` TEXT — content ID (BLAKE3 hash) of element content
- `position` INTEGER NOT NULL default `0`
- `duration_seconds` INTEGER
- `created_at` TEXT NOT NULL default `datetime('now')`
- `content_inline` TEXT
- `plugin_config_cid` TEXT
- `plugin_id` TEXT
- `plugin_min_version` TEXT
- `sources_json` TEXT
- `made_with_json` TEXT
- `practice` INTEGER NOT NULL default `0`
- `captions_json` TEXT

#### `course_notes`

- `id` TEXT PK
- `enrollment_id` TEXT NOT NULL → `enrollments.id`
- `chapter_id` TEXT → `course_chapters.id`
- `element_id` TEXT → `course_elements.id`
- `content_cid` TEXT — content ID (BLAKE3 hash) of note content
- `preview_text` TEXT
- `video_timestamp_seconds` INTEGER
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `body` TEXT
- `origin` TEXT
- `deleted_at` TEXT
- `anchor_kind` TEXT
- `anchor_label` TEXT
- `anchor_subscreen` TEXT

#### `course_staff_grants`

- `course_id` TEXT PK → `courses.id`
- `staff_did` TEXT PK
- `role` TEXT NOT NULL
- `can_release_grades` INTEGER NOT NULL default `0`
- `granted_at` TEXT NOT NULL
- `list_version` INTEGER NOT NULL

#### `course_staff_handoffs`

- `id` TEXT PK
- `course_id` TEXT NOT NULL → `courses.id`
- `from_staff_did` TEXT NOT NULL
- `to_owner_did` TEXT NOT NULL
- `attempt_id` TEXT
- `reason` TEXT NOT NULL
- `list_version` INTEGER NOT NULL
- `handed_off_at` TEXT NOT NULL

#### `course_staff_lists`

- `course_id` TEXT PK → `courses.id`
- `owner_did` TEXT NOT NULL
- `version` INTEGER NOT NULL
- `updated_at` TEXT NOT NULL
- `staff_list_json` TEXT NOT NULL

#### `courses`

- `id` TEXT PK — blake2b(author_stake_address + content_cid)
- `title` TEXT NOT NULL
- `description` TEXT
- `author_address` TEXT NOT NULL — Cardano stake address of the author
- `content_cid` TEXT — content ID (BLAKE3 hash) of course content root
- `thumbnail_cid` TEXT
- `tags` TEXT — JSON array
- `skill_ids` TEXT — JSON array of skill IDs
- `version` INTEGER NOT NULL default `1`
- `status` TEXT NOT NULL default `'draft'` — draft|published|archived
- `published_at` TEXT
- `on_chain_tx` TEXT — Cardano tx hash (if registered on-chain)
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `author_name` TEXT
- `thumbnail_svg` TEXT
- `kind` TEXT NOT NULL default `'course'`
- `provenance` TEXT
- `course_document_version` INTEGER
- `completion_policy_json` TEXT
- `draft_completion_policy_json` TEXT
- `creator_did` TEXT
- `author_username` TEXT
- `co_instructors_json` TEXT
- `licence` TEXT
- `fingerprint_cid` TEXT

#### `element_progress`

- `id` TEXT PK
- `enrollment_id` TEXT NOT NULL → `enrollments.id`
- `element_id` TEXT NOT NULL → `course_elements.id`
- `status` TEXT NOT NULL default `'not_started'` — not_started|in_progress|completed
- `score` REAL — 0.0 to 1.0 for assessments
- `time_spent` INTEGER default `0` — seconds
- `completed_at` TEXT
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `element_skill_tags`

- `element_id` TEXT PK → `course_elements.id`
- `skill_id` TEXT PK → `skills.id`
- `weight` REAL NOT NULL default `1.0`

#### `enrollment_bookmarks`

- `id` TEXT PK → `enrollments.id`
- `element_id` TEXT
- `updated_at` TEXT NOT NULL

#### `enrollments`

- `id` TEXT PK — blake2b(stake_address + course_id)
- `course_id` TEXT NOT NULL → `courses.id`
- `enrolled_at` TEXT NOT NULL default `datetime('now')`
- `completed_at` TEXT
- `status` TEXT NOT NULL default `'active'` — active|completed|dropped
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `course_document_cid` TEXT
- `course_document_version` INTEGER
- `completion_policy_json` TEXT
- `last_element_id` TEXT

#### `learner_saved_questions`

- `id` TEXT PK
- `question_text` TEXT NOT NULL
- `lesson_ref` TEXT
- `course_id` TEXT
- `element_id` TEXT
- `recall_due_at` TEXT
- `last_recalled_at` TEXT
- `status` TEXT NOT NULL default `'active'`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `reading_positions`

- `course_id` TEXT PK → `courses.id`
- `element_id` TEXT PK → `course_elements.id`
- `scroll_top` REAL NOT NULL
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `video_bucket_signals`

- `course_id` TEXT PK
- `element_id` TEXT PK
- `signal_kind` TEXT PK
- `bucket_index` INTEGER PK
- `sender_token` TEXT PK
- `is_local` INTEGER NOT NULL default `0`
- `recorded_at` TEXT NOT NULL default `datetime('now')`

#### `video_chapters`

- `id` TEXT PK
- `element_id` TEXT NOT NULL → `course_elements.id`
- `title` TEXT NOT NULL
- `start_seconds` INTEGER NOT NULL
- `position` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`

### Copying checks (3)

#### `course_marks`

- `hash` INTEGER PK
- `print_id` INTEGER PK → `course_prints.id`

#### `course_marks_sample`

- `one` INTEGER PK
- `bits` INTEGER NOT NULL

#### `course_prints`

- `id` INTEGER PK
- `course_id` TEXT NOT NULL → `courses.id`
- `release` TEXT NOT NULL
- `source` TEXT NOT NULL
- `letters` INTEGER NOT NULL default `0`
- `attempts` INTEGER NOT NULL default `0`
- `checked_at` INTEGER NOT NULL

### Assessments (9)

#### `assessment_attempts`

- `id` TEXT PK
- `subject_did` TEXT NOT NULL
- `bank_id` TEXT NOT NULL → `question_banks.id`
- `skill_id` TEXT NOT NULL
- `seed` INTEGER NOT NULL
- `question_ids` TEXT NOT NULL — JSON array of served question ids (in served order)
- `option_orders` TEXT NOT NULL — JSON: per-question shuffled option index order
- `integrity_session_id` TEXT
- `score` REAL
- `passed` INTEGER
- `credential_id` TEXT — issued AssessmentCredential, if passed
- `started_at` TEXT NOT NULL default `datetime('now')`
- `graded_at` TEXT
- `attempt_ordinal` INTEGER
- `ended_at` TEXT
- `end_reason` TEXT
- `draft_answers_json` TEXT
- `submitted_answers_json` TEXT
- `submitted_at` TEXT
- `exchange_binding` TEXT
- `item_fingerprints` TEXT
- `assessed_bloom_level` INTEGER
- `pass_threshold_snapshot` REAL
- `role_assessment_id` TEXT → `role_assessments.id`
- `llm_probe_consent` INTEGER NOT NULL default `0`
- `request_policy_json` TEXT

#### `assessment_item_probes`

- `id` TEXT PK
- `item_id` TEXT NOT NULL → `assessment_items.id`
- `probe_kind` TEXT NOT NULL
- `content_public` TEXT NOT NULL
- `grader_private` TEXT
- `time_box_ms` INTEGER
- `author_did` TEXT NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `assessment_item_skills`

- `item_id` TEXT PK → `assessment_items.id`
- `skill_id` TEXT PK
- `weight` REAL NOT NULL default `1.0`

#### `assessment_items`

- `id` TEXT PK
- `item_kind` TEXT NOT NULL
- `skill_id` TEXT NOT NULL — Plugin providing the UI and grader. NULL for `mcq`, which resolves the built-in mcq-grader at grade time (it is installed at startup, so its CID is not knowable when this migration runs).
- `content_public` TEXT NOT NULL — NEVER sent to a client. Answer keys, hidden test cases. Merged into the grade envelope host-side as `content.grader_private`.
- `grader_private` TEXT
- `difficulty` INTEGER NOT NULL default `2` — 1 (easy) .. 5 (hard) Populated in a follow-up once BloomLevel becomes a real enum; orthogonal to difficulty (an easy "create" item is possible).
- `bloom_level` TEXT
- `points` REAL NOT NULL default `1.0` — Provenance: the bank this item came from, when it came from one.
- `bank_id` TEXT → `question_banks.id`
- `author_did` TEXT
- `taxonomy_version` TEXT
- `ratified` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `plugin_id` TEXT
- `plugin_min_version` TEXT

#### `assessment_probes`

- `id` TEXT PK
- `attempt_id` TEXT NOT NULL → `assessment_attempts.id`
- `ordinal` INTEGER NOT NULL
- `item_id` TEXT NOT NULL
- `policy` TEXT NOT NULL
- `source` TEXT NOT NULL
- `source_id` TEXT
- `item_kind` TEXT NOT NULL
- `question_json` TEXT NOT NULL
- `expectation_json` TEXT
- `option_order` TEXT
- `time_box_ms` INTEGER NOT NULL
- `pass_score` REAL NOT NULL
- `rendered_at_ms` INTEGER
- `answered_at_ms` INTEGER
- `first_input_ms` INTEGER
- `response_json` TEXT
- `score` REAL
- `grader_cid` TEXT
- `content_cid` TEXT
- `submission_cid` TEXT
- `outcome` TEXT
- `generation_json` TEXT
- `plugin_id` TEXT
- `plugin_min_version` TEXT

#### `attempt_items`

- `attempt_id` TEXT PK → `assessment_attempts.id`
- `ordinal` INTEGER PK — 0-based served order
- `item_id` TEXT NOT NULL
- `option_order` TEXT — JSON: served position -> original index
- `submission_json` TEXT — what the learner submitted
- `grader_cid` TEXT — grader that actually produced `score`
- `content_cid` TEXT
- `submission_cid` TEXT
- `score` REAL — [0,1] for this item
- `score_details` TEXT — grader `details` blob
- `theta_after` REAL
- `se_after` REAL
- `graded_at` TEXT
- `plugin_manifest_cid` TEXT

#### `hosted_attempt_keys`

- `origin` TEXT PK
- `attempt_id` TEXT PK
- `key_id` TEXT NOT NULL
- `created_at` INTEGER NOT NULL

#### `hosted_attempt_organisations`

- `origin` TEXT PK
- `attempt_id` TEXT PK
- `org_domain` TEXT — the domain the organisation proved, if any
- `org_name` TEXT NOT NULL
- `created_at` INTEGER NOT NULL — unix seconds; pruned with the attempt's key

#### `question_banks`

- `id` TEXT PK
- `skill_id` TEXT NOT NULL
- `label` TEXT NOT NULL
- `pass_threshold` REAL NOT NULL default `0.7` — fraction correct to pass
- `draw_count` INTEGER NOT NULL default `5` — questions per attempt
- `taxonomy_version` TEXT
- `dao_id` TEXT
- `ratified` INTEGER NOT NULL default `0`
- `content_cid` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `max_attempts` INTEGER
- `cooldown_hours` TEXT NOT NULL default `'[0,24,72,168]'`
- `attempt_window_days` INTEGER NOT NULL default `90`
- `score_policy` TEXT NOT NULL default `'best'`
- `delivery_mode` TEXT NOT NULL default `'fixed'`
- `adaptive_se_target` REAL NOT NULL default `0.3`
- `adaptive_min_items` INTEGER NOT NULL default `5`
- `adaptive_max_items` INTEGER NOT NULL default `20`
- `probe_policy` TEXT NOT NULL default `'none'`

### Goals (2)

#### `goal_template_versions`

- `version` INTEGER PK
- `content_cid` TEXT NOT NULL
- `previous_cid` TEXT
- `ratified_by` TEXT — DAO multisig / committee id
- `signature` TEXT
- `taxonomy_version` TEXT
- `published_at` TEXT NOT NULL default `datetime('now')`

#### `goal_templates`

- `id` TEXT PK
- `kind` TEXT NOT NULL
- `key` TEXT NOT NULL — stable slug, e.g. 'cbse.grade10', 'jee_main', 'engineering_manager'
- `label` TEXT NOT NULL — human label, e.g. 'CBSE — Grade 10'
- `board` TEXT — curriculum only: 'CBSE' | 'ICSE' | 'IB' | ...
- `grade` TEXT — curriculum only: '10'
- `skill_ids` TEXT NOT NULL — JSON array of target skill ids
- `taxonomy_version` TEXT — skill-graph version these ids were authored against
- `dao_id` TEXT — ratifying DAO (NULL for genesis-seeded)
- `ratified` INTEGER NOT NULL default `0`
- `content_cid` TEXT — published version doc CID (NULL for genesis)
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

### Community plugins (29)

#### `element_submissions`

- `id` TEXT PK
- `element_id` TEXT NOT NULL → `course_elements.id`
- `enrollment_id` TEXT NOT NULL → `enrollments.id`
- `submission_cid` TEXT NOT NULL — BLAKE3 of the submission bytes (in iroh store)
- `grader_cid` TEXT NOT NULL — BLAKE3 of the grader.wasm
- `content_cid` TEXT NOT NULL — BLAKE3 of the content bytes the grader saw
- `score` REAL NOT NULL
- `score_details_json` TEXT — plugin-defined `details` payload
- `learner_did` TEXT NOT NULL
- `signed_attestation` BLOB — Ed25519 signature over the bundle (NULL until signed)
- `created_at` TEXT NOT NULL default `datetime('now')`
- `grader_version` TEXT NOT NULL default `''`
- `answers_json` TEXT
- `evidence_published` INTEGER NOT NULL default `0`
- `plugin_manifest_cid` TEXT

#### `irl_attempts`

- `id` TEXT PK
- `learner_did` TEXT NOT NULL
- `enrollment_id` TEXT NOT NULL
- `element_id` TEXT NOT NULL → `course_elements.id`
- `number` INTEGER NOT NULL
- `course_id` TEXT NOT NULL
- `course_document_cid` TEXT
- `course_document_version` INTEGER
- `course_version` INTEGER
- `activity_version` TEXT NOT NULL
- `plugin_cid` TEXT NOT NULL
- `plugin_version` TEXT NOT NULL
- `config_json` TEXT NOT NULL
- `started_at` TEXT NOT NULL
- `submitted_at` TEXT
- `review_state` TEXT
- `replacement_requested_at` TEXT
- `reviewer_did` TEXT
- `revision_of_attempt_id` TEXT → `irl_attempts.id`
- `decision_version` INTEGER NOT NULL default `0`
- `conflicted` INTEGER NOT NULL default `0`
- `remote` INTEGER NOT NULL default `0`
- `published_config` TEXT
- `replacement_ack` INTEGER NOT NULL default `0`

#### `irl_chunks`

- `id` TEXT PK → `irl_incoming.id`
- `revision` INTEGER PK → `irl_incoming.revision`
- `position` INTEGER PK
- `offset` INTEGER PK
- `bytes` BLOB NOT NULL

#### `irl_evidence_revisions`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `number` INTEGER PK
- `submitted_at` TEXT NOT NULL
- `late` INTEGER NOT NULL
- `receipt` TEXT NOT NULL default `'saved_local'`
- `received_at` TEXT
- `evidence_hash` TEXT NOT NULL
- `comment` TEXT NOT NULL
- `skills_json` TEXT NOT NULL
- `replacement_blocked` INTEGER NOT NULL default `0`

#### `irl_feedback_delivery`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `receipt` TEXT NOT NULL

#### `irl_incoming`

- `id` TEXT PK
- `revision` INTEGER PK
- `course` TEXT NOT NULL
- `learner` TEXT NOT NULL
- `manifest` TEXT NOT NULL
- `position` INTEGER NOT NULL default `0`
- `offset` INTEGER NOT NULL default `0`

#### `irl_learner_outcomes`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `version` INTEGER PK
- `outcome_json` TEXT NOT NULL

#### `irl_notification_events`

- `id` TEXT PK → `notifications.id`
- `row_json` TEXT NOT NULL

#### `irl_pending_claims`

- `course` TEXT PK
- `attempt` TEXT PK

#### `irl_pending_decisions`

- `course` TEXT PK
- `attempt` TEXT PK
- `operation` TEXT PK
- `decision` TEXT NOT NULL
- `status` TEXT NOT NULL default `'queued'`

#### `irl_private_files`

- `attempt_id` TEXT PK → `irl_evidence_revisions.attempt_id`
- `revision` INTEGER PK → `irl_evidence_revisions.number`
- `position` INTEGER PK
- `name` TEXT NOT NULL
- `mime` TEXT NOT NULL
- `bytes` BLOB NOT NULL
- `file_hash` TEXT

#### `irl_published_terms`

- `course` TEXT PK
- `release` TEXT PK
- `element` TEXT PK
- `version` INTEGER NOT NULL
- `config_hash` TEXT NOT NULL

#### `irl_release_proofs`

- `release` TEXT PK
- `document` TEXT NOT NULL

#### `irl_remote_drafts`

- `course` TEXT PK
- `attempt` TEXT PK
- `reviewer` TEXT PK
- `snapshot` TEXT NOT NULL

#### `irl_remote_queue`

- `course` TEXT PK
- `rows_json` TEXT NOT NULL

#### `irl_review_drafts`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `reviewer_did` TEXT PK
- `draft_json` TEXT NOT NULL

#### `irl_review_notes`

- `id` INTEGER PK
- `attempt_id` TEXT NOT NULL → `irl_attempts.id`
- `author_did` TEXT NOT NULL
- `revision` INTEGER
- `clock` TEXT
- `disputed_at` TEXT
- `text` TEXT NOT NULL
- `created_at` TEXT NOT NULL

#### `irl_review_observations`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `reviewer_did` TEXT PK
- `base_version` INTEGER PK
- `revision` INTEGER PK

#### `irl_review_resolutions`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `base_version` INTEGER PK
- `reviewer_did` TEXT NOT NULL
- `selected_id` TEXT NOT NULL
- `reason` TEXT NOT NULL
- `created_at` TEXT NOT NULL

#### `irl_reviewer_chunks`

- `course` TEXT PK → `irl_remote_drafts.course`
- `attempt` TEXT PK → `irl_remote_drafts.attempt`
- `reviewer` TEXT PK → `irl_remote_drafts.reviewer`
- `revision` INTEGER PK
- `position` INTEGER PK
- `offset` INTEGER PK
- `bytes` BLOB NOT NULL
- `file_hash` TEXT NOT NULL
- `complete` INTEGER NOT NULL

#### `irl_staff_decisions`

- `attempt_id` TEXT PK → `irl_attempts.id`
- `operation_id` TEXT PK
- `reviewer_did` TEXT NOT NULL
- `request_json` TEXT NOT NULL
- `candidate` INTEGER NOT NULL default `0`
- `applied_version` INTEGER
- `created_at` TEXT NOT NULL

#### `irl_staff_sync`

- `course` TEXT PK
- `recipient` TEXT PK
- `version` INTEGER NOT NULL

#### `plugin_catalog`

- `plugin_cid` TEXT PK — BLAKE3 of manifest.json
- `name` TEXT NOT NULL
- `version` TEXT NOT NULL
- `author_did` TEXT NOT NULL
- `description` TEXT
- `api_version` TEXT NOT NULL
- `kinds_json` TEXT NOT NULL — JSON array
- `capabilities_json` TEXT NOT NULL — JSON array
- `subject_tags_json` TEXT NOT NULL — JSON array
- `platforms_json` TEXT NOT NULL — JSON array
- `has_grader` INTEGER NOT NULL default `0`
- `grader_cid` TEXT — NULL for interactive-only
- `source` TEXT NOT NULL — 'gossip' | 'builtin' | 'local'
- `announced_at` TEXT NOT NULL — author-stamped time from announcement
- `last_seen_at` TEXT NOT NULL default `datetime('now')`

#### `plugin_dependencies`

- `plugin_cid` TEXT PK → `plugin_installed.plugin_cid`
- `dependency_id` TEXT PK — manifest id: did:key:<author>#<slug>
- `dependency_min_version` TEXT NOT NULL

#### `plugin_element_state`

- `element_id` TEXT PK
- `plugin_id` TEXT NOT NULL
- `state_json` TEXT NOT NULL
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `plugin_installed`

- `plugin_cid` TEXT PK
- `name` TEXT NOT NULL
- `version` TEXT NOT NULL
- `author_did` TEXT NOT NULL
- `install_path` TEXT NOT NULL — filesystem path under app_data/plugins/
- `source` TEXT NOT NULL — 'local_file' | 'p2p' | 'builtin'
- `manifest_json` TEXT NOT NULL — full manifest at install time
- `installed_at` TEXT NOT NULL default `datetime('now')`
- `enabled` INTEGER NOT NULL default `1`
- `plugin_id` TEXT NOT NULL default `''`

#### `plugin_irl_preview_receipts`

- `element_id` TEXT PK
- `config_hash` TEXT PK
- `learner_previewed_at` TEXT
- `reviewer_previewed_at` TEXT
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `plugin_irl_submissions`

- `id` TEXT PK
- `plugin_id` TEXT NOT NULL
- `element_id` TEXT
- `enrollment_id` TEXT
- `learner_did` TEXT NOT NULL
- `submission_json` TEXT NOT NULL
- `skills_json` TEXT NOT NULL default `'[]'`
- `status` TEXT NOT NULL default `'pending'`
- `reviewer_did` TEXT
- `score` REAL
- `feedback` TEXT
- `skill_ratings_json` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `reviewed_at` TEXT
- `course_id` TEXT
- `frozen_prompt` TEXT
- `plugin_version` TEXT

#### `plugin_permissions`

- `plugin_id` TEXT PK
- `capability` TEXT PK
- `scope` TEXT NOT NULL
- `granted_at` TEXT NOT NULL default `datetime('now')`
- `granted_until` TEXT — NULL for 'always'

### Verifiable credentials (12)

#### `anchor_batches`

- `id` TEXT PK
- `issuer_did` TEXT NOT NULL
- `root` TEXT NOT NULL
- `leaf_count` INTEGER NOT NULL
- `funding` TEXT NOT NULL
- `status` TEXT NOT NULL default `'outcome_unknown'`
- `tx_hash` TEXT NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`
- `confirmed_at` TEXT

#### `anchor_observations`

- `tx_hash` TEXT PK
- `root` TEXT NOT NULL
- `anchor_json` TEXT NOT NULL
- `observed_at` TEXT NOT NULL default `datetime('now')`

#### `anchor_receipts`

- `credential_hash` TEXT PK
- `tx_hash` TEXT PK
- `root` TEXT NOT NULL
- `receipt_json` TEXT NOT NULL
- `source` TEXT NOT NULL
- `verified` INTEGER NOT NULL default `0`
- `next_observe_at` TEXT
- `stored_at` TEXT NOT NULL default `datetime('now')`

#### `credential_allowlist`

- `credential_id` TEXT PK
- `requestor_did` TEXT PK — or the literal 'public'
- `granted_at` TEXT NOT NULL default `datetime('now')`

#### `credential_anchors`

- `credential_id` TEXT PK → `credentials.id`
- `batch_id` TEXT → `anchor_batches.id`
- `leaf_index` INTEGER
- `anchor_tx_hash` TEXT
- `anchor_status` TEXT NOT NULL default `'pending'`
- `attempts` INTEGER NOT NULL default `0`
- `last_error` TEXT
- `next_attempt_at` TEXT
- `enqueued_at` TEXT NOT NULL default `datetime('now')`
- `confirmed_at` TEXT

#### `credential_status_lists`

- `list_id` TEXT PK — issuer's list identifier
- `issuer_did` TEXT NOT NULL
- `version` INTEGER NOT NULL default `1` — monotonic; older versions ignored
- `bits` BLOB NOT NULL — Bitstring Status List bitmap, most significant bit first
- `bit_length` INTEGER NOT NULL default `0`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `published_version` INTEGER NOT NULL default `0`
- `valid_from` INTEGER
- `document` TEXT
- `issued_here` INTEGER NOT NULL default `1`

#### `credentials`

- `id` TEXT PK — e.g. urn:uuid:...
- `issuer_did` TEXT NOT NULL
- `subject_did` TEXT NOT NULL
- `credential_type` TEXT NOT NULL — FormalCredential, etc.
- `claim_kind` TEXT NOT NULL — skill | role | custom
- `skill_id` TEXT — NULL for non-skill claims
- `issuance_date` TEXT NOT NULL
- `expiration_date` TEXT
- `signed_vc_json` TEXT NOT NULL — full JSON-LD VC
- `integrity_hash` TEXT NOT NULL — hex(blake3(JCS bytes))
- `status_list_id` TEXT — FK to credential_status_lists.list_id
- `status_list_index` INTEGER — bit position in the list
- `revoked` INTEGER NOT NULL default `0` — cached from status list for fast queries
- `revoked_at` TEXT
- `revocation_reason` TEXT
- `supersedes` TEXT — prior credential id, §11.4
- `received_at` TEXT NOT NULL default `datetime('now')`
- `suspended` INTEGER NOT NULL default `0`
- `suspended_at` TEXT
- `suspended_until` TEXT
- `suspended_reason` TEXT
- `witness_tx_hash` TEXT
- `witness_validator_script_hash` TEXT
- `witness_validator_name` TEXT
- `auto_issued` INTEGER NOT NULL default `0`
- `provenance` TEXT

#### `credentials_pending_verification`

- `id` TEXT PK
- `issuer_did` TEXT NOT NULL
- `subject_did` TEXT NOT NULL
- `signed_vc_json` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`

#### `exchange_requests`

- `id` TEXT PK
- `directory_url` TEXT NOT NULL
- `request_json` TEXT NOT NULL
- `expires_at` INTEGER NOT NULL
- `verified_at` TEXT NOT NULL

#### `key_registry`

- `did` TEXT PK
- `long_did` TEXT NOT NULL

#### `pinboard_observations`

- `id` TEXT PK
- `pinner_did` TEXT NOT NULL
- `subject_did` TEXT NOT NULL
- `scope` TEXT NOT NULL — JSON array of strings
- `commitment_since` TEXT NOT NULL
- `revoked_at` TEXT
- `signature` TEXT NOT NULL
- `public_key` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`

#### `presentations_seen`

- `audience` TEXT PK
- `nonce` TEXT PK
- `seen_at` TEXT NOT NULL default `datetime('now')`

### Chain journal (3)

#### `chain_submission_history`

- `network` TEXT PK → `chain_submissions.network`
- `operation_kind` TEXT NOT NULL → `chain_submissions.operation_kind`
- `operation_id` TEXT NOT NULL → `chain_submissions.operation_id`
- `tx_hash` TEXT PK
- `signed_cbor` BLOB NOT NULL
- `status` TEXT NOT NULL
- `last_error` TEXT
- `submitted_at` TEXT NOT NULL
- `replaced_at` TEXT NOT NULL default `datetime('now')`

#### `chain_submission_members`

- `network` TEXT PK → `chain_submissions.network`
- `member_kind` TEXT PK
- `member_id` TEXT PK
- `operation_kind` TEXT NOT NULL → `chain_submissions.operation_kind`
- `operation_id` TEXT NOT NULL → `chain_submissions.operation_id`

#### `chain_submissions`

- `network` TEXT PK
- `operation_kind` TEXT PK
- `operation_id` TEXT PK
- `tx_hash` TEXT NOT NULL
- `signed_cbor` BLOB NOT NULL
- `invalid_from_slot` INTEGER NOT NULL
- `context_json` TEXT NOT NULL
- `status` TEXT NOT NULL default `'outcome_unknown'`
- `confirmed_slot` INTEGER
- `applied_at` TEXT
- `last_error` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

### Completion and endorsements (4)

#### `completion_claims`

- `id` TEXT PK
- `subject_did` TEXT NOT NULL
- `course_id` TEXT NOT NULL
- `completion_root` TEXT NOT NULL
- `credential_ids_json` TEXT NOT NULL
- `witness_unavailable` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `course_document_cid` TEXT
- `course_document_version` INTEGER
- `completion_binding_json` TEXT
- `enrollment_id` TEXT → `enrollments.id`

#### `completion_observations`

- `policy_id` TEXT PK
- `asset_name_hex` TEXT PK
- `tx_hash` TEXT NOT NULL
- `subject_pubkey` TEXT NOT NULL — hex, 64 chars (32-byte Ed25519 pubkey)
- `course_id` TEXT NOT NULL — hex
- `completion_root` TEXT NOT NULL — hex, 64 chars (32-byte blake2b-256)
- `completion_time` TEXT NOT NULL — ISO 8601 from CompletionDatum.timestamp
- `credential_id` TEXT — populated once the VC is issued
- `observed_at` TEXT NOT NULL default `datetime('now')`
- `issued_at` TEXT

#### `completion_witness_requests`

- `operation_id` TEXT PK
- `claim_id` TEXT NOT NULL → `completion_claims.id`
- `context_json` TEXT NOT NULL
- `blocked` INTEGER NOT NULL default `0`
- `attempts` INTEGER NOT NULL default `0`
- `next_attempt_at` INTEGER NOT NULL default `0`
- `last_error` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `course_completion_endorsements`

- `id` TEXT PK
- `claim_id` TEXT NOT NULL → `completion_claims.id`
- `attestor_did` TEXT NOT NULL
- `endorsement_json` TEXT NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`

### Discussions (6)

#### `discussion_events`

- `id` TEXT PK
- `entity_id` TEXT NOT NULL
- `actor_did` TEXT NOT NULL
- `signed_json` TEXT NOT NULL
- `accepted` INTEGER NOT NULL default `0`
- `received_at` INTEGER NOT NULL default `unixepoch()`
- `last_shared` INTEGER NOT NULL default `0`

#### `discussion_items`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL
- `parent_id` TEXT
- `subject_field_id` TEXT NOT NULL → `subject_fields.id`
- `author_did` TEXT NOT NULL
- `content_json` TEXT
- `body` TEXT NOT NULL
- `created_at` INTEGER NOT NULL
- `revision` INTEGER NOT NULL
- `event_id` TEXT NOT NULL
- `deleted` INTEGER NOT NULL default `0`
- `credential_proof_ids` TEXT NOT NULL
- `author_display_name` TEXT
- `author_username` TEXT

#### `discussion_reports`

- `item_id` TEXT PK → `discussion_items.id`
- `actor_did` TEXT PK
- `reason` TEXT NOT NULL

#### `discussion_votes`

- `item_id` TEXT PK → `discussion_items.id`
- `actor_did` TEXT PK
- `value` INTEGER NOT NULL
- `revision` INTEGER NOT NULL
- `event_id` TEXT NOT NULL

#### `opinions`

- `id` TEXT PK — blake2b(author_address + video_cid)
- `author_address` TEXT NOT NULL — Cardano stake address
- `subject_field_id` TEXT NOT NULL → `subject_fields.id`
- `title` TEXT NOT NULL
- `summary` TEXT — soft limit 280 chars at app layer
- `video_cid` TEXT NOT NULL — iroh BLAKE3 of video blob
- `thumbnail_cid` TEXT
- `duration_seconds` INTEGER
- `credential_proof_ids` TEXT NOT NULL — JSON array of skill_proof IDs the author stakes
- `signature` TEXT NOT NULL — Ed25519 over the canonical payload
- `public_key` TEXT — Ed25519 public key (hex) for verification
- `published_at` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`
- `withdrawn` INTEGER NOT NULL default `0`
- `withdrawn_reason` TEXT — e.g. 'challenge_upheld'
- `on_chain_tx` TEXT — optional: future DAO-attested anchor
- `provenance` TEXT

#### `opinions_pending_verification`

- `id` TEXT PK
- `author_address` TEXT NOT NULL
- `subject_field_id` TEXT NOT NULL
- `title` TEXT NOT NULL
- `summary` TEXT
- `video_cid` TEXT NOT NULL
- `thumbnail_cid` TEXT
- `duration_seconds` INTEGER
- `credential_proof_ids` TEXT NOT NULL
- `signature` TEXT NOT NULL
- `public_key` TEXT
- `published_at` TEXT NOT NULL
- `queued_at` TEXT NOT NULL default `datetime('now')`

### Development test data (2)

#### `demo_opinion_examples`

- `id` TEXT PK
- `subject_field_id` TEXT NOT NULL → `subject_fields.id`
- `title` TEXT NOT NULL
- `summary` TEXT NOT NULL
- `video_cid` TEXT NOT NULL
- `duration_seconds` INTEGER NOT NULL
- `thumbnail_cid` TEXT

#### `developer_discussion_drafts`

- `id` TEXT PK
- `title` TEXT NOT NULL
- `body` TEXT NOT NULL
- `subject_field_id` TEXT → `subject_fields.id`

### Test councils (6)

#### `council_cases`

- `case_id` TEXT PK
- `council_id` TEXT NOT NULL → `councils.id`
- `case_key` TEXT — NULL until this person is given it, or it is published
- `offers` INTEGER NOT NULL default `0` — records that hand the key to someone
- `tried` INTEGER NOT NULL default `0` — how many of them this profile has tried to open
- `public` INTEGER NOT NULL default `0`
- `review_json` TEXT — own review, until all three open

#### `council_course_stops`

- `course_id` TEXT NOT NULL
- `cid` TEXT — the version; NULL for every one

#### `council_pass_marks`

- `bank_id` TEXT PK
- `pass_threshold` REAL NOT NULL
- `council_id` TEXT NOT NULL

#### `council_records`

- `id` TEXT PK — hash of the signed bytes
- `council_id` TEXT NOT NULL → `councils.id`
- `actor` TEXT NOT NULL
- `at` INTEGER NOT NULL
- `record_json` TEXT NOT NULL

#### `council_taxonomy`

- `item_id` TEXT PK
- `kind` TEXT NOT NULL
- `council_id` TEXT NOT NULL
- `hidden` INTEGER NOT NULL default `0`

#### `councils`

- `id` TEXT PK — hash of the charter all five members signed
- `charter_json` TEXT NOT NULL
- `state` TEXT NOT NULL

### Decision diagnostics (1)

#### `decision_shadow_samples`

- `id` TEXT PK
- `created_at` INTEGER NOT NULL
- `sample` TEXT NOT NULL

### Reputation (5)

#### `derived_skill_state_history`

- `subject_did` TEXT PK
- `skill_id` TEXT PK
- `snapshot_date` TEXT PK
- `raw_score` REAL NOT NULL
- `confidence` REAL NOT NULL
- `trust_score` REAL NOT NULL
- `level` INTEGER NOT NULL
- `evidence_mass` REAL NOT NULL
- `computed_at` TEXT NOT NULL

#### `derived_skill_states`

- `subject_did` TEXT PK
- `skill_id` TEXT PK
- `calculation_version` TEXT PK
- `raw_score` REAL NOT NULL
- `confidence` REAL NOT NULL
- `trust_score` REAL NOT NULL
- `level` INTEGER NOT NULL
- `evidence_mass` REAL NOT NULL
- `unique_issuer_clusters` INTEGER NOT NULL
- `active_evidence_count` INTEGER NOT NULL
- `state_json` TEXT NOT NULL — full DerivedSkillState
- `computed_at` TEXT NOT NULL
- `dominant_provenance` TEXT
- `input_fingerprint` TEXT

#### `reputation_assertions`

- `id` TEXT PK
- `actor_address` TEXT NOT NULL — Cardano stake address
- `role` TEXT NOT NULL — instructor|learner|assessor|author|mentor
- `skill_id` TEXT → `skills.id`
- `proficiency_level` TEXT
- `score` REAL NOT NULL
- `evidence_count` INTEGER NOT NULL default `0`
- `median_impact` REAL
- `impact_p25` REAL
- `impact_p75` REAL
- `learner_count` INTEGER
- `impact_variance` REAL
- `window_start` TEXT
- `window_end` TEXT
- `computation_spec` TEXT NOT NULL default `'v2'`
- `cid` TEXT — content ID (BLAKE3 hash) of reputation proof
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `input_policy_state` TEXT NOT NULL default `'valid'`
- `input_fingerprint` TEXT

#### `reputation_snapshot_inputs`

- `snapshot_id` TEXT PK → `reputation_snapshots.id`
- `context_json` TEXT NOT NULL

#### `reputation_snapshots`

- `id` TEXT PK
- `actor_address` TEXT NOT NULL
- `subject_id` TEXT NOT NULL
- `role` TEXT NOT NULL
- `skill_count` INTEGER NOT NULL default `0`
- `tx_status` TEXT NOT NULL default `'pending'` — pending|building|submitted|confirmed|failed
- `tx_hash` TEXT
- `error_message` TEXT
- `snapshot_at` TEXT NOT NULL default `datetime('now')`
- `confirmed_at` TEXT
- `computation_spec` TEXT
- `credential_id` TEXT → `credentials.id`

### Integrity (Sentinel) (10)

#### `integrity_evidence`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `integrity_sessions.id` — The flagged snapshot this evidence belongs to.
- `snapshot_id` TEXT → `integrity_snapshots.id` — camera_frame | keystroke | mouse | gaze
- `kind` TEXT NOT NULL — Opaque payload. Camera frames are stored encoded, not as raw RGBA. The database file is SQLCipher-encrypted at rest under the profile vault key, so this inherits that protection and nothing weaker.
- `payload` BLOB NOT NULL
- `captured_at` TEXT NOT NULL
- `expires_at` TEXT NOT NULL

#### `integrity_evidence_consent`

- `session_id` TEXT PK → `integrity_sessions.id` — 1 = learner chose to preserve, 0 = declined. There is no default: a row exists only because a human answered.
- `granted` INTEGER NOT NULL
- `decided_at` TEXT NOT NULL default `datetime('now')` — NULL when declined. Absolute deadline, not a duration, so a device that is offline for a month still expires the evidence on next open.
- `expires_at` TEXT

#### `integrity_evidence_release`

- `session_id` TEXT PK — The service it went to, as the learner's directory list spells it.
- `directory_url` TEXT PK — Their identifier for the assessment, learned from that person's own export. This device does not otherwise have a name for it.
- `run_id` TEXT PK
- `released_at` TEXT NOT NULL default `datetime('now')`
- `item_count` INTEGER NOT NULL default `0` — Set the moment the learner asks for it back. Cleared never; it is the record that they asked.
- `revoke_wanted_at` TEXT — Set when the service confirmed. Until then the withdrawal is still owed.
- `revoked_at` TEXT

#### `integrity_flag_notice`

- `directory_url` TEXT PK — The service's identifier for the assessment.
- `run_id` TEXT PK — What it was for, kept so the notice can name it without another fetch.
- `organisation` TEXT NOT NULL default `''`
- `role_label` TEXT NOT NULL default `''`
- `first_seen_at` TEXT NOT NULL default `datetime('now')` — When the learner was shown it. NULL means they have not been yet.
- `told_at` TEXT

#### `integrity_observed_items`

- `session_id` TEXT PK → `integrity_sessions.id`
- `item_id` TEXT PK

#### `integrity_sessions`

- `id` TEXT PK
- `enrollment_id` TEXT → `enrollments.id`
- `status` TEXT NOT NULL default `'active'` — active|completed|flagged|suspended
- `integrity_score` REAL
- `started_at` TEXT NOT NULL default `datetime('now')`
- `ended_at` TEXT
- `critical_count` INTEGER NOT NULL default `0`
- `warning_count` INTEGER NOT NULL default `0`
- `assurance_level` TEXT NOT NULL default `'local'` — local|companion_attested|device_attested (verified again at issuance)
- `commitment_root` TEXT
- `anchor_ref` TEXT
- `purpose` TEXT NOT NULL default `'assessment'`
- `attestation_json` TEXT
- `response_items` INTEGER NOT NULL default `0`
- `trust_profile` TEXT
- `profile_selection_json` TEXT
- `consent_camera` INTEGER NOT NULL default `0`
- `consent_microphone` INTEGER NOT NULL default `0`
- `consent_companion_phone` INTEGER NOT NULL default `0`
- `policy_floor_json` TEXT
- `pending_backend_flags` TEXT NOT NULL default `'[]'`

#### `integrity_snapshots`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `integrity_sessions.id`
- `typing_score` REAL
- `mouse_score` REAL
- `human_score` REAL
- `tab_score` REAL
- `paste_score` REAL
- `devtools_score` REAL
- `camera_score` REAL
- `composite_score` REAL
- `captured_at` TEXT NOT NULL default `datetime('now')`
- `anomaly_flags` TEXT
- `ai_paste_anomaly` REAL
- `gaze_offscreen_ratio` REAL
- `commitment_hash` TEXT

#### `integrity_verifications`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `integrity_sessions.id`
- `attempt_id` TEXT
- `step` TEXT NOT NULL
- `policy` TEXT NOT NULL
- `outcome` TEXT NOT NULL
- `reason` TEXT
- `subject_ref` TEXT
- `detail_json` TEXT NOT NULL default `'{}'`
- `commitment_hash` TEXT NOT NULL
- `recorded_at` TEXT NOT NULL default `datetime('now')`

#### `sentinel_holdout_refs`

- `id` TEXT PK
- `encrypted_cid` TEXT NOT NULL
- `model_kind` TEXT NOT NULL — 'keystroke' | 'mouse'
- `threshold` INTEGER NOT NULL
- `key_policy` TEXT NOT NULL — JSON: sealed-share envelope
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `sentinel_user_models`

- `user_address` TEXT PK
- `device_fp_prefix` TEXT PK
- `model_kind` TEXT PK
- `weights_json` TEXT NOT NULL
- `train_loss` REAL
- `trained_epochs` INTEGER NOT NULL default `0`
- `training_samples` INTEGER NOT NULL default `0`
- `updated_at` TEXT NOT NULL default `datetime('now')`

### Interviews (8)

#### `interview_criteria`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `interview_sessions.id`
- `label` TEXT NOT NULL
- `position` INTEGER NOT NULL
- `status` TEXT NOT NULL default `'not_covered'`
- `notes` TEXT
- `follow_ups_json` TEXT NOT NULL default `'[]'`

#### `interview_feedback`

- `application_id` TEXT PK → `applications.id`
- `sent` INTEGER NOT NULL default `0`
- `sent_at` TEXT
- `due_at` TEXT
- `working_days` INTEGER NOT NULL default `5`
- `country` TEXT
- `criteria_json` TEXT NOT NULL default `'[]'`
- `record_json` TEXT
- `proof_json` TEXT
- `signature_state` TEXT NOT NULL default `'none'`
- `signed_by` TEXT
- `signed_domain` TEXT
- `plan_made_at` TEXT
- `fetched_at` TEXT NOT NULL

#### `interview_followups`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `interview_sessions.id`
- `source_segment_id` TEXT → `interview_transcript_segments.id`
- `criterion_id` TEXT → `interview_criteria.id`
- `question` TEXT NOT NULL
- `reason` TEXT NOT NULL
- `status` TEXT NOT NULL default `'suggested'`
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `interview_integrity_reports`

- `integrity_session_id` TEXT PK → `integrity_sessions.id`
- `interview_id` TEXT NOT NULL
- `cloud_url` TEXT NOT NULL
- `organization` TEXT NOT NULL
- `sent_at` TEXT NOT NULL
- `payload_json` TEXT NOT NULL

#### `interview_notes`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `interview_sessions.id`
- `text` TEXT NOT NULL
- `is_private` INTEGER NOT NULL default `1`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `interview_participants`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `interview_sessions.id`
- `peer_id` TEXT
- `display_name` TEXT NOT NULL
- `role` TEXT NOT NULL
- `pseudonym` TEXT NOT NULL
- `consent_transcription` INTEGER NOT NULL default `0`
- `consent_audio_recording` INTEGER NOT NULL default `0`
- `consent_video_recording` INTEGER NOT NULL default `0`
- `consent_sentinel` INTEGER NOT NULL default `0`
- `consent_camera` INTEGER NOT NULL default `0`
- `consented_at` TEXT
- `revoked_at` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `consent_voice` INTEGER NOT NULL default `0`
- `consent_source` TEXT
- `member_id` TEXT
- `this_device` INTEGER NOT NULL default `0`
- `consent_message_ms` INTEGER

#### `interview_sessions`

- `id` TEXT PK
- `title` TEXT NOT NULL
- `objective` TEXT
- `role_assessment_id` TEXT → `role_assessments.id`
- `tutoring_session_id` TEXT
- `status` TEXT NOT NULL default `'draft'`
- `duration_minutes` INTEGER NOT NULL default `45`
- `retention_days` INTEGER NOT NULL default `30`
- `record_audio` INTEGER NOT NULL default `0`
- `record_video` INTEGER NOT NULL default `0`
- `sentinel_enabled` INTEGER NOT NULL default `1`
- `integrity_session_id` TEXT → `integrity_sessions.id`
- `summary` TEXT
- `conclusion` TEXT
- `created_at` TEXT NOT NULL default `datetime('now')`
- `started_at` TEXT
- `ended_at` TEXT
- `expires_at` TEXT NOT NULL
- `cloud_url` TEXT
- `cloud_interview_id` TEXT
- `cloud_panelist_id` TEXT
- `cloud_panel_token` TEXT
- `cloud_org` TEXT
- `sent_scorecard_json` TEXT
- `sent_scorecard_at` TEXT
- `consent_opening` TEXT

#### `interview_transcript_segments`

- `id` TEXT PK
- `session_id` TEXT NOT NULL → `interview_sessions.id`
- `participant_id` TEXT NOT NULL → `interview_participants.id`
- `speaker_label` TEXT NOT NULL
- `text` TEXT NOT NULL
- `start_ms` INTEGER NOT NULL default `0`
- `end_ms` INTEGER NOT NULL default `0`
- `is_final` INTEGER NOT NULL default `1`
- `confidence` REAL
- `source` TEXT NOT NULL default `'manual'`
- `created_at` TEXT NOT NULL default `datetime('now')`

### Hiring answers (1)

#### `hiring_responses`

- `id` TEXT PK
- `kind` TEXT NOT NULL
- `directory_url` TEXT NOT NULL
- `organization` TEXT NOT NULL
- `role_label` TEXT NOT NULL
- `decision` TEXT NOT NULL
- `chosen_slot` INTEGER
- `meeting_url` TEXT
- `responded_at` TEXT NOT NULL
- `payload_json` TEXT NOT NULL
- `org_domain` TEXT

### Openings and applications (8)

#### `application_rounds`

- `application_id` TEXT PK → `applications.id`
- `round_id` TEXT PK
- `title` TEXT NOT NULL
- `status` TEXT NOT NULL
- `starts_at` TEXT
- `duration_minutes` INTEGER NOT NULL default `0`
- `updated_at` TEXT NOT NULL

#### `application_shares`

- `id` TEXT PK
- `application_id` TEXT NOT NULL → `applications.id`
- `credential_id` TEXT NOT NULL
- `remote_id` TEXT
- `phase` TEXT NOT NULL
- `decision` TEXT
- `expires_at` TEXT
- `revoke_key` TEXT
- `created_at` TEXT NOT NULL
- `revoked_at` TEXT

#### `application_tokens`

- `application_id` TEXT PK → `applications.id`
- `token` TEXT NOT NULL

#### `applications`

- `id` TEXT PK
- `opportunity_id` TEXT
- `cloud_origin` TEXT NOT NULL
- `org_id` TEXT NOT NULL
- `listing_id` TEXT NOT NULL
- `listing_revision` INTEGER NOT NULL
- `listing_json` TEXT NOT NULL default `'{}'`
- `version_id` TEXT
- `organisation` TEXT NOT NULL
- `title` TEXT NOT NULL
- `state` TEXT NOT NULL default `'draft'`
- `public_stage` TEXT
- `public_stage_label` TEXT
- `receipt_id` TEXT
- `revision` INTEGER NOT NULL default `1`
- `form_json` TEXT NOT NULL default `'{}'`
- `share_days` INTEGER NOT NULL default `30`
- `timeline_json` TEXT NOT NULL default `'[]'`
- `created_at` TEXT NOT NULL
- `submitted_at` TEXT
- `withdraw_requested_at` TEXT
- `withdrawn_at` TEXT
- `last_synced_at` TEXT
- `withdraw_key` TEXT
- `withdraw_revision` INTEGER
- `guardian_request_id` TEXT
- `submit_key` TEXT

#### `employer_facts`

- `cloud_origin` TEXT PK
- `org_id` TEXT PK
- `facts_json` TEXT NOT NULL
- `fetched_at` TEXT NOT NULL

#### `hiring_messages`

- `id` TEXT PK
- `application_id` TEXT NOT NULL → `applications.id`
- `event_key` TEXT NOT NULL
- `kind` TEXT NOT NULL
- `code` TEXT
- `title` TEXT NOT NULL
- `body` TEXT NOT NULL default `''`
- `at` TEXT NOT NULL
- `received_at` TEXT NOT NULL
- `read_at` TEXT

#### `no_show_reports`

- `application_id` TEXT PK → `applications.id`
- `round_id` TEXT PK
- `state` TEXT NOT NULL default `'reported'`
- `requested_at` TEXT NOT NULL
- `reported_at` TEXT

#### `opportunities`

- `id` TEXT PK
- `cloud_origin` TEXT NOT NULL
- `org_id` TEXT NOT NULL
- `listing_id` TEXT NOT NULL
- `invite_token` TEXT
- `version_id` TEXT NOT NULL
- `revision` INTEGER NOT NULL
- `organisation` TEXT NOT NULL
- `title` TEXT NOT NULL
- `details_json` TEXT NOT NULL
- `stages_json` TEXT NOT NULL
- `groups_json` TEXT NOT NULL
- `notices_json` TEXT NOT NULL
- `domain` TEXT
- `verification_level` TEXT
- `domain_checked_at` TEXT
- `source` TEXT NOT NULL
- `opened_at` TEXT NOT NULL
- `refreshed_at` TEXT NOT NULL
- `closed_at` TEXT
- `org_did` TEXT
- `domain_bound_at` TEXT

### Organisation access (4)

#### `listing_publications`

- `cloud_url` TEXT PK
- `digest` TEXT NOT NULL
- `published_at` INTEGER NOT NULL

#### `org_descriptors`

- `domain` TEXT PK
- `descriptor_json` TEXT NOT NULL
- `fetched_at` INTEGER NOT NULL

#### `org_grant_requests`

- `request_id` TEXT PK → `guardian_approval_requests.id`
- `change` TEXT NOT NULL
- `access_request_id` TEXT — the organisation's access request it answers, for a grant
- `grant_id` TEXT — the grant once made, or the grant a change applies to
- `choices_json` TEXT NOT NULL — what the learner chose, to sign once allowed
- `state` TEXT NOT NULL default `'waiting'`
- `last_error` TEXT — why sending failed last time; tried again
- `created_at` TEXT NOT NULL

#### `org_grants`

- `grant_id` TEXT PK
- `cloud_url` TEXT NOT NULL
- `org_domain` TEXT NOT NULL
- `org_name` TEXT NOT NULL
- `purpose` TEXT NOT NULL
- `skill_ids_json` TEXT NOT NULL
- `sync` INTEGER NOT NULL
- `statement_json` TEXT NOT NULL
- `granted_at` INTEGER NOT NULL
- `revoked_at` INTEGER
- `snapshot_digest` TEXT
- `synced_at` INTEGER
- `sync_error` TEXT

### Organizations and role assessments (2)

#### `organizations`

- `id` TEXT PK — blake2b(name + owner_address)
- `name` TEXT NOT NULL
- `owner_address` TEXT NOT NULL — sponsor admin stake address
- `did` TEXT — optional org issuer DID
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `role_assessments`

- `id` TEXT PK
- `org_id` TEXT NOT NULL → `organizations.id`
- `role_title` TEXT NOT NULL — e.g. "SRE L4"
- `job_description` TEXT — JD text
- `course_id` TEXT → `courses.id` — backing assessment
- `skill_ids` TEXT — JSON array of required skill ids
- `issuance_policy_json` TEXT — serialized IssuancePolicy (P0)
- `required_assurance_level` TEXT — local|anchored|high_assurance
- `status` TEXT NOT NULL default `'draft'` — draft|published|archived
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`

### Classrooms and tutoring (13)

#### `classroom_calls`

- `id` TEXT PK
- `classroom_id` TEXT NOT NULL → `classrooms.id`
- `channel_id` TEXT → `classroom_channels.id`
- `title` TEXT NOT NULL
- `ticket` TEXT
- `started_by` TEXT NOT NULL
- `status` TEXT NOT NULL default `'active'`
- `started_at` TEXT NOT NULL default `datetime('now')`
- `ended_at` TEXT

#### `classroom_channels`

- `id` TEXT PK — blake2b(classroom_id + name)
- `classroom_id` TEXT NOT NULL → `classrooms.id`
- `name` TEXT NOT NULL
- `description` TEXT
- `channel_type` TEXT NOT NULL default `'text'`
- `position` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `classroom_group_keys`

- `classroom_id` TEXT PK → `classrooms.id`
- `key_version` INTEGER PK
- `group_key` BLOB NOT NULL
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `classroom_inbox`

- `classroom_id` TEXT PK
- `revision` INTEGER NOT NULL
- `sealed` BLOB NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`

#### `classroom_join_requests`

- `id` TEXT PK
- `classroom_id` TEXT NOT NULL → `classrooms.id`
- `did` TEXT NOT NULL
- `display_name` TEXT
- `message` TEXT
- `status` TEXT NOT NULL default `'pending'`
- `reviewed_by` TEXT
- `requested_at` TEXT NOT NULL default `datetime('now')`
- `reviewed_at` TEXT
- `username` TEXT
- `signing_key` TEXT
- `did_document` TEXT

#### `classroom_joins`

- `classroom_id` TEXT PK
- `owner_key` TEXT NOT NULL
- `nonce` TEXT NOT NULL
- `invite_code` TEXT NOT NULL
- `name` TEXT NOT NULL
- `request_id` TEXT NOT NULL
- `message` TEXT
- `status` TEXT NOT NULL default `'pending'`
- `requested_at` TEXT NOT NULL default `datetime('now')`

#### `classroom_member_events`

- `classroom_id` TEXT PK → `classrooms.id`
- `did` TEXT PK
- `kind` TEXT NOT NULL
- `at` INTEGER NOT NULL

#### `classroom_members`

- `classroom_id` TEXT PK → `classrooms.id`
- `did` TEXT PK
- `role` TEXT NOT NULL default `'member'`
- `display_name` TEXT
- `joined_at` TEXT NOT NULL default `datetime('now')`
- `username` TEXT
- `signing_key` TEXT
- `did_document` TEXT

#### `classroom_messages`

- `id` TEXT PK
- `channel_id` TEXT NOT NULL → `classroom_channels.id`
- `classroom_id` TEXT NOT NULL
- `sender_did` TEXT NOT NULL
- `sender_name` TEXT
- `content` TEXT NOT NULL
- `edited_at` TEXT
- `deleted` INTEGER NOT NULL default `0`
- `sent_at` TEXT NOT NULL
- `received_at` TEXT NOT NULL default `datetime('now')`

#### `classroom_outbox`

- `classroom_id` TEXT PK → `classrooms.id`
- `recipient` TEXT PK
- `kind` TEXT PK
- `did_document` TEXT
- `queued_at` TEXT NOT NULL default `datetime('now')`

#### `classrooms`

- `id` TEXT PK — blake2b(owner_address + name + created_at_ms)
- `name` TEXT NOT NULL
- `description` TEXT
- `icon_emoji` TEXT
- `owner_did` TEXT NOT NULL — Cardano stake address (bech32)
- `invite_code` TEXT — 8-char alphanumeric join code (optional)
- `status` TEXT NOT NULL default `'active'`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `owner_key` TEXT
- `id_nonce` TEXT
- `revision` INTEGER NOT NULL default `0`
- `wanted_revision` INTEGER NOT NULL default `0`
- `announced_revision` INTEGER NOT NULL default `0`

#### `tutoring_presence`

- `room_id` TEXT PK
- `node_id` TEXT PK
- `present` INTEGER NOT NULL
- `seen_at` INTEGER NOT NULL

#### `tutoring_sessions`

- `id` TEXT PK
- `title` TEXT NOT NULL
- `ticket` TEXT
- `status` TEXT NOT NULL default `'active'`
- `created_at` TEXT NOT NULL default `datetime('now')`
- `ended_at` TEXT
- `room_id` TEXT
- `last_occupied_at` INTEGER
- `kind` TEXT NOT NULL default `'tutoring'`
- `context_id` TEXT
- `host_did` TEXT
- `host_display_name` TEXT
- `participant_names_json` TEXT

### Genesis trust (1)

#### `governance_genesis_trust_anchors`

- `dao_id` TEXT PK
- `genesis_hash` TEXT NOT NULL
- `genesis_json` BLOB NOT NULL
- `name` TEXT NOT NULL
- `scope_type` TEXT NOT NULL
- `scope_id` TEXT NOT NULL
- `rules_hash` TEXT NOT NULL
- `pinned_at` TEXT NOT NULL default `datetime('now')`

### P2P, content and sync (12)

#### `content_mappings`

- `external_id` TEXT PK
- `blake3_hash` TEXT NOT NULL
- `size_bytes` INTEGER
- `mapped_at` TEXT NOT NULL default `datetime('now')`

#### `devices`

- `id` TEXT PK — Random UUID per device
- `device_name` TEXT — User-assigned label
- `platform` TEXT — macos|windows|linux
- `first_seen` TEXT NOT NULL default `datetime('now')`
- `last_synced` TEXT
- `is_local` INTEGER NOT NULL default `0` — 1 = this device
- `peer_id` TEXT — libp2p PeerId (if known)
- `stake_address` TEXT
- `shared_key` BLOB
- `paired` INTEGER NOT NULL default `0`

#### `dht_records`

- `key` BLOB PK
- `value` BLOB NOT NULL
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `peer_profiles`

- `did` TEXT PK
- `username` TEXT
- `display_name` TEXT
- `bio` TEXT
- `avatar_cid` TEXT
- `visibility` TEXT NOT NULL default `'public'`
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `peers`

- `peer_id` TEXT PK — libp2p PeerId
- `stake_address` TEXT — Cardano stake address (if known)
- `display_name` TEXT
- `last_seen` TEXT NOT NULL
- `addresses` TEXT NOT NULL — JSON array of multiaddrs
- `roles` TEXT — JSON array: ["instructor", "learner"]
- `reputation` REAL

#### `pending_pairings`

- `code_hash` TEXT PK — BLAKE2b hash of the pairing code
- `shared_key` BLOB NOT NULL — 32-byte key offered to the acceptor
- `created_at` TEXT NOT NULL default `datetime('now')`
- `expires_at` TEXT NOT NULL

#### `pins`

- `cid` TEXT PK
- `pin_type` TEXT NOT NULL — course|evidence|profile|taxonomy
- `size_bytes` INTEGER
- `last_accessed` TEXT
- `auto_unpin` INTEGER default `0` — 1 = ok to unpin under storage pressure
- `pinned_at` TEXT NOT NULL default `datetime('now')`

#### `stake_pubkey_registry`

- `stake_address` TEXT PK — Cardano stake addr (bech32)
- `public_key_hex` TEXT PK — Ed25519 libp2p pubkey, lowercase hex
- `valid_from` INTEGER PK — unix secs
- `valid_until` INTEGER — unix secs, NULL = open-ended
- `source` TEXT NOT NULL
- `on_chain_tx` TEXT — tx hash, NULL for snapshot-only
- `snapshot_sig` TEXT — multisig hex, NULL for chain rows
- `last_verified` INTEGER NOT NULL default `0` — unix secs of last chain re-check

#### `sync_log`

- `id` INTEGER PK
- `entity_type` TEXT NOT NULL — evidence|catalog|taxonomy|governance
- `entity_id` TEXT NOT NULL
- `direction` TEXT NOT NULL — sent|received
- `peer_id` TEXT — Which peer (null = broadcast)
- `signature` TEXT
- `synced_at` TEXT NOT NULL default `datetime('now')`

#### `sync_queue`

- `id` INTEGER PK
- `table_name` TEXT NOT NULL
- `row_id` TEXT NOT NULL — PK of the changed row
- `operation` TEXT NOT NULL — insert|update|delete
- `row_data` TEXT — JSON snapshot of the row (null for delete)
- `updated_at` TEXT NOT NULL — Timestamp of the change (LWW tiebreaker)
- `queued_at` TEXT NOT NULL default `datetime('now')`
- `delivered_to` TEXT default `'[]'` — JSON array of device_ids that received it

#### `sync_state`

- `device_id` TEXT PK → `devices.id`
- `table_name` TEXT PK — enrollments|element_progress|course_notes|evidence_records|skill_proof_evidence
- `last_synced_at` TEXT NOT NULL — ISO 8601 timestamp of last sync
- `row_count` INTEGER NOT NULL default `0` — Number of rows synced

#### `username_claims`

- `username` TEXT PK
- `did` TEXT NOT NULL
- `claimed_at` INTEGER NOT NULL
- `tier` INTEGER NOT NULL default `0` — 0 bare | 1 receipted | 2 anchored
- `claim_json` TEXT NOT NULL — full UsernameClaim
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `anchor_verified` INTEGER NOT NULL default `0`

### Online status (1)

#### `presence_peers`

- `did` TEXT PK
- `state` TEXT NOT NULL
- `lapse` TEXT
- `seen` TEXT
- `open_until` INTEGER
- `sent_at` INTEGER NOT NULL
- `received_at` INTEGER NOT NULL

### Settings (1)

#### `app_settings`

- `key` TEXT PK
- `value` TEXT NOT NULL
- `updated_at` TEXT NOT NULL default `datetime('now')`
- `scope` TEXT NOT NULL default `'sync'`

### Search history (1)

#### `search_history`

- `id` TEXT PK
- `entry` TEXT NOT NULL
- `surface` TEXT
- `query` TEXT
- `query_key` TEXT
- `item_kind` TEXT
- `title` TEXT
- `subtitle` TEXT
- `icon` TEXT
- `route` TEXT
- `used_at` INTEGER NOT NULL

### Instructor studio (7)

#### `course_lesson_feedback`

- `id` TEXT PK
- `enrollment_id` TEXT NOT NULL → `enrollments.id`
- `course_id` TEXT NOT NULL → `courses.id`
- `element_id` TEXT NOT NULL → `course_elements.id`
- `rating` INTEGER NOT NULL
- `comment` TEXT NOT NULL default `''`
- `created_at` TEXT NOT NULL default `datetime('now')`

#### `course_tutor_policies`

- `course_id` TEXT PK → `courses.id`
- `enabled` INTEGER NOT NULL default `0`
- `guidance` TEXT NOT NULL default `'socratic'`
- `initial_prompt` TEXT NOT NULL default `''`

#### `studio_documents`

- `kind` TEXT PK
- `id` TEXT PK
- `revision` INTEGER NOT NULL
- `value` TEXT NOT NULL

#### `studio_secrets`

- `connection_id` TEXT PK
- `secret` TEXT NOT NULL

#### `studio_sounds`

- `key` TEXT PK
- `cid` TEXT NOT NULL

#### `studio_tutor_threads`

- `id` TEXT PK
- `course_id` TEXT NOT NULL → `courses.id`
- `element_id` TEXT NOT NULL → `course_elements.id`
- `connection_id` TEXT NOT NULL
- `messages` TEXT NOT NULL
- `updated_at` TEXT NOT NULL default `datetime('now')`

#### `studio_videos`

- `element_id` TEXT PK → `course_elements.id`
- `revision` INTEGER NOT NULL
- `plan_json` TEXT NOT NULL
- `kept_element_id` TEXT → `course_elements.id`
- `updated_at` TEXT NOT NULL default `datetime('now')`

### AI chat (13)

#### `chat_artifacts`

- `id` TEXT PK
- `kind` TEXT NOT NULL
- `status` TEXT NOT NULL
- `title` TEXT NOT NULL
- `body_json` TEXT NOT NULL
- `sources_json` TEXT NOT NULL default `'[]'`
- `thread_id` TEXT → `chat_threads.id`
- `message_id` TEXT → `chat_messages.id`
- `created_at` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

#### `chat_bindings`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL → `chat_threads.id`
- `kind` TEXT NOT NULL
- `course_id` TEXT NOT NULL
- `element_id` TEXT NOT NULL
- `label` TEXT NOT NULL
- `created_at` TEXT NOT NULL

#### `chat_drafts`

- `scope` TEXT PK
- `text` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

#### `chat_excerpts`

- `hash` TEXT PK
- `text` TEXT NOT NULL

#### `chat_message_search`

- `message_id` ANY
- `content` ANY

#### `chat_messages`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL → `chat_threads.id`
- `position` INTEGER NOT NULL
- `role` TEXT NOT NULL
- `reply_to` TEXT → `chat_messages.id`
- `version` INTEGER NOT NULL default `1`
- `content` TEXT NOT NULL default `''`
- `status` TEXT NOT NULL
- `error` TEXT
- `connection_id` TEXT
- `connection_name` TEXT
- `model_id` TEXT
- `location` TEXT
- `input_tokens` INTEGER
- `output_tokens` INTEGER
- `sources_json` TEXT NOT NULL default `'[]'`
- `created_at` TEXT NOT NULL
- `completed_at` TEXT
- `cached_input_tokens` INTEGER

#### `chat_practice_attempts`

- `id` TEXT PK
- `item_id` TEXT NOT NULL → `chat_practice_items.id`
- `answer` TEXT NOT NULL
- `correct` INTEGER NOT NULL
- `assisted` INTEGER NOT NULL
- `created_at` TEXT NOT NULL

#### `chat_practice_items`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL → `chat_threads.id`
- `message_id` TEXT NOT NULL → `chat_messages.id`
- `question_json` TEXT NOT NULL
- `hints_used` INTEGER NOT NULL default `0`
- `revealed` INTEGER NOT NULL default `0`
- `solved` INTEGER NOT NULL default `0`
- `solved_independently` INTEGER NOT NULL default `0`
- `created_at` TEXT NOT NULL

#### `chat_runs`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL → `chat_threads.id`
- `client_request_id` TEXT NOT NULL
- `user_message_id` TEXT NOT NULL → `chat_messages.id`
- `assistant_message_id` TEXT NOT NULL → `chat_messages.id`
- `snapshot_id` TEXT NOT NULL → `chat_snapshots.id`
- `state` TEXT NOT NULL
- `started_at` TEXT NOT NULL
- `finished_at` TEXT

#### `chat_snapshot_excerpts`

- `snapshot_id` TEXT PK → `chat_snapshots.id`
- `hash` TEXT PK → `chat_excerpts.hash`

#### `chat_snapshots`

- `id` TEXT PK
- `thread_id` TEXT NOT NULL → `chat_threads.id`
- `digest` TEXT NOT NULL
- `manifest_json` TEXT NOT NULL
- `created_at` TEXT NOT NULL
- `expires_at` TEXT NOT NULL
- `consumed_at` TEXT

#### `chat_threads`

- `id` TEXT PK
- `title` TEXT NOT NULL default `''`
- `mode` TEXT NOT NULL default `'ask'`
- `connection_id` TEXT
- `model_id` TEXT
- `revision` INTEGER NOT NULL default `1`
- `reviewed_scope` TEXT
- `created_at` TEXT NOT NULL
- `updated_at` TEXT NOT NULL
- `title_origin` TEXT NOT NULL default `'placeholder'`

#### `learning_memory`

- `id` TEXT PK
- `kind` TEXT NOT NULL
- `content` TEXT NOT NULL
- `status` TEXT NOT NULL
- `active` INTEGER NOT NULL default `1`
- `thread_id` TEXT → `chat_threads.id`
- `source_message_id` TEXT → `chat_messages.id`
- `revision` INTEGER NOT NULL default `1`
- `created_at` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

### Notifications (4)

#### `notification_dedupe`

- `dedupe_key` TEXT PK
- `seen_at` TEXT NOT NULL

#### `notifications`

- `id` TEXT PK
- `kind` TEXT NOT NULL
- `title` TEXT NOT NULL
- `body` TEXT NOT NULL default `''`
- `route` TEXT
- `source` TEXT NOT NULL default `'local'`
- `dedupe_key` TEXT
- `payload_json` TEXT
- `created_at` TEXT NOT NULL
- `read_at` TEXT

#### `push_operation_state`

- `singleton` INTEGER PK
- `revision` INTEGER NOT NULL default `0`
- `last_error` TEXT
- `error_origin` TEXT
- `last_error_detail` TEXT

#### `push_registrations`

- `cloud_origin` TEXT PK
- `device_id` TEXT NOT NULL
- `platform` TEXT NOT NULL
- `token` TEXT NOT NULL
- `registered_at` TEXT NOT NULL
- `recipient` TEXT
- `pending` TEXT NOT NULL default `'put'`
- `revision` INTEGER NOT NULL default `0`
- `last_error` TEXT
- `network_id` TEXT
- `put_body` TEXT
- `last_error_detail` TEXT

### Standards packages (4)

#### `package_activity_state`

- `attempt_id` TEXT PK → `package_attempts.id`
- `activity_id` TEXT PK — activity identifier from the package's activity tree
- `runtime_json` TEXT NOT NULL — the last commit's run-time data, as the content stored it
- `complete` INTEGER NOT NULL default `0` — whether the activity counts as complete under its standard's rule
- `score` REAL — reported score normalised to 0..1, self-reported
- `total_seconds` REAL NOT NULL default `0` — sum of the reported times of finished sessions
- `session_seconds` REAL NOT NULL default `0` — reported time of the session still open, folded into total_seconds when it ends
- `updated_at` TEXT NOT NULL

#### `package_attempts`

- `id` TEXT PK
- `enrollment_id` TEXT NOT NULL → `enrollments.id`
- `element_id` TEXT NOT NULL → `course_elements.id`
- `package_hash` TEXT NOT NULL → `packages.hash` — the archive the element carried when the attempt began
- `attempt_number` INTEGER NOT NULL — 1 for the first attempt at the element under this enrolment
- `status` TEXT NOT NULL — completed: the package reported completion; closed: replaced by a fresh attempt
- `started_at` TEXT NOT NULL
- `ended_at` TEXT — when the attempt completed or was closed
- `updated_at` TEXT NOT NULL

#### `package_sequencing_state`

- `attempt_id` TEXT PK → `package_attempts.id`
- `state_json` TEXT NOT NULL — global objectives and tracking state, as the sequencing engine stores it
- `updated_at` TEXT NOT NULL

#### `packages`

- `hash` TEXT PK — BLAKE3 of the archive's own bytes (hex); a package element's content hash
- `standard` TEXT NOT NULL
- `edition` TEXT — SCORM 2004 only
- `title` TEXT NOT NULL
- `description_json` TEXT NOT NULL — parsed package description, including the activity tree
- `archive_bytes` INTEGER NOT NULL
- `location` TEXT NOT NULL — draft: the profile's packages directory, never served; store: the served content store
- `imported_at` TEXT NOT NULL
- `last_opened_at` TEXT — last extraction for a launch; the idle check drops the extracted files after a period without one

### Learning records (4)

#### `learning_record_outbox`

- `recipient_id` TEXT PK
- `record_id` TEXT PK → `learning_records.id`
- `state` TEXT NOT NULL default `'queued'` — failed: the last try failed; retried at next_attempt_at
- `attempts` INTEGER NOT NULL default `0` — tries so far
- `last_error` TEXT — why the last try failed, shown in the activity log
- `next_attempt_at` TEXT — when to try again after a failure
- `sent_at` TEXT
- `created_at` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

#### `learning_record_tombstones`

- `id_hash` TEXT PK — BLAKE3 of the deleted record's local id (or unit statement id), hex
- `registration` TEXT — the enrolment or package attempt the record belonged to; NULL: kept for the profile's life
- `deleted_at` TEXT NOT NULL — when the learner deleted it, RFC 3339 UTC

#### `learning_records`

- `seq` INTEGER PK — write order; the oldest record has the lowest
- `id` TEXT NOT NULL — the record's stable local id; each recipient's statement id is a keyed hash of it
- `learner_did` TEXT NOT NULL — the learner the record is about, named by DID on the device
- `kind` TEXT NOT NULL — interaction: a response a package reported, sent only under a scope that names it
- `verb` TEXT NOT NULL — the event's verb (registered, launched, progressed, completed, passed, failed, scored, responded)
- `course_id` TEXT NOT NULL
- `element_id` TEXT — NULL for a course-level record
- `registration` TEXT — the local enrolment or package attempt the record belongs to
- `activity_id` TEXT NOT NULL — the activity's identifier (a DID URL under the course's creator)
- `summary` INTEGER NOT NULL default `0` — 1: kept as the one summary of its attempt at this activity when the log was over its limit
- `event_json` TEXT NOT NULL — the learning event, built into a statement per recipient
- `bytes` INTEGER NOT NULL — size counted against the log's limit
- `recorded_at` TEXT NOT NULL — when the event happened, RFC 3339 UTC

#### `unit_statement_outbox`

- `recipient_id` TEXT PK
- `statement_id` TEXT PK → `cmi5_statements.id`
- `state` TEXT NOT NULL default `'queued'` — failed: the last try failed; retried at next_attempt_at. skipped: a record share does not take it (its object is under no course); never tried again
- `attempts` INTEGER NOT NULL default `0` — tries so far
- `last_error` TEXT — why the last try failed, shown in the activity log
- `next_attempt_at` TEXT — when to try again after a failure
- `sent_at` TEXT
- `created_at` TEXT NOT NULL
- `updated_at` TEXT NOT NULL

### Record sending (6)

#### `record_access_log`

- `seq` INTEGER PK — write order
- `at` TEXT NOT NULL — when, RFC 3339 UTC
- `recipient_id` TEXT NOT NULL
- `recipient_kind` TEXT NOT NULL
- `recipient_name` TEXT NOT NULL — what the learner knows the recipient as (a store's address, an organisation)
- `action` TEXT NOT NULL — void: statements withdrawing records already sent, on removal
- `course_ids` TEXT NOT NULL — the scope in force
- `include_interactions` INTEGER NOT NULL
- `record_count` INTEGER NOT NULL
- `record_ids` TEXT NOT NULL — local ids of the records sent or voided; voiding on removal reads them
- `identifier` TEXT NOT NULL — the account name the records carried
- `outcome` TEXT NOT NULL
- `detail` TEXT — why it failed

#### `record_destination_request_secrets`

- `request_id` TEXT PK → `record_destination_requests.request_id`
- `secret` TEXT NOT NULL

#### `record_destination_requests`

- `request_id` TEXT PK → `guardian_approval_requests.id`
- `recipient_id` TEXT NOT NULL — the destination's id once added
- `endpoint` TEXT NOT NULL
- `location` TEXT NOT NULL
- `username` TEXT NOT NULL — the key the store issued to this learner
- `identifier` TEXT NOT NULL
- `actor_name` TEXT NOT NULL
- `course_ids` TEXT NOT NULL
- `include_interactions` INTEGER NOT NULL
- `created_at` TEXT NOT NULL
- `state` TEXT NOT NULL default `'waiting'`
- `last_error` TEXT — why adding failed last time; tried again on the next pass
- `voided` INTEGER — once removed after a withdrawal: records the store was asked to void
- `void_error` TEXT

#### `record_destination_secrets`

- `recipient_id` TEXT PK → `record_destinations.recipient_id`
- `secret` TEXT NOT NULL

#### `record_destinations`

- `recipient_id` TEXT PK → `record_recipients.id`
- `endpoint` TEXT NOT NULL — the store's xAPI base address, normalised to end in a slash
- `location` TEXT NOT NULL — where the address resolved when the learner approved it; sending stops if it resolves elsewhere
- `username` TEXT NOT NULL — the key the store issued to this learner
- `xapi_version` TEXT NOT NULL — the version negotiated with the store (2.0.0 or 1.0.3)

#### `record_recipients`

- `id` TEXT PK — the recipient id in learning_record_outbox
- `kind` TEXT NOT NULL — destination: a store the learner named; share: a record share through the hosted service
- `label` TEXT NOT NULL — every identifier the recipient sees is derived from this label (a destination's statement and registration identifiers from it and this row's id); never changes
- `identifier` TEXT NOT NULL — the actor the recipient sees: one made for it, the learner's DID, or an account it proposed
- `proposed_home_page` TEXT — the proposed account, when identifier = proposed
- `proposed_name` TEXT
- `actor_name` TEXT NOT NULL — the account name records carry at this recipient, as the learner saw it before approving
- `course_ids` TEXT NOT NULL — scope: JSON array of the course ids whose records the recipient receives
- `include_interactions` INTEGER NOT NULL default `0` — scope: 1 also sends interaction-level records (individual responses)
- `created_at` TEXT NOT NULL — when the learner approved it

### cmi5 sessions (3)

#### `cmi5_sessions`

- `id` TEXT PK — the session identifier the unit was given (UUID)
- `attempt_id` TEXT NOT NULL → `package_attempts.id`
- `activity_id` TEXT NOT NULL — the unit's identifier in the course structure
- `status` TEXT NOT NULL default `'open'`
- `launched_at` TEXT NOT NULL
- `last_statement_at` TEXT — when the unit last sent a statement that was accepted
- `ended_at` TEXT

#### `cmi5_statements`

- `seq` INTEGER PK — the order statements were stored in
- `id` TEXT NOT NULL — the statement id (UUID)
- `attempt_id` TEXT NOT NULL → `package_attempts.id`
- `session_id` TEXT NOT NULL
- `activity_id` TEXT NOT NULL — the unit, block or course the statement is about, by course structure identifier
- `verb` TEXT — the cmi5 defined verb (launched, initialized, completed, passed, failed, terminated, abandoned, satisfied); NULL for a cmi5 allowed statement
- `score` REAL — a passed or failed statement's score, normalised
- `duration_seconds` REAL
- `statement_json` TEXT NOT NULL
- `stored_at` TEXT NOT NULL

#### `xapi_documents`

- `package_hash` TEXT PK
- `kind` TEXT PK
- `activity_id` TEXT PK default `''` — '' for an agent profile document
- `registration` TEXT PK default `''` — state documents only; '' when none was named
- `document_id` TEXT PK — the stateId or profileId
- `content_type` TEXT NOT NULL
- `body` BLOB NOT NULL
- `etag` TEXT NOT NULL — SHA-256 of the body, quoted, for concurrency control
- `updated_at` TEXT NOT NULL

---

## View and triggers

**`current_reputation_assertions`**

```sql
CREATE VIEW current_reputation_assertions AS
SELECT * FROM reputation_assertions WHERE input_policy_state = 'valid';
```

**`meaning_documents`**

```sql
CREATE VIEW meaning_documents AS
SELECT d.rowid AS document_id, d.kind, d.entry_id, d.title,
    d.title || CASE WHEN trim(coalesce(s.description, c.description, a.description, r.description, '')) = ''
        THEN '' ELSE '. ' || trim(coalesce(s.description, c.description, a.description, r.description)) END AS passage
FROM keyword_documents d
LEFT JOIN skills s ON d.kind = 'skill' AND s.id = d.entry_id
LEFT JOIN courses c ON d.kind = 'course' AND c.id = d.entry_id
LEFT JOIN catalog a ON d.kind = 'catalog' AND a.course_id = d.entry_id
LEFT JOIN classrooms r ON d.kind = 'classroom' AND r.id = d.entry_id
WHERE d.kind <> 'classroom' OR (r.status = 'active' AND EXISTS (
    SELECT 1 FROM classroom_members m
    JOIN app_settings own ON own.key = 'identity.local_did' AND own.value = m.did
    WHERE m.classroom_id = r.id
));
```

**`council_stopped_courses`**

```sql
CREATE VIEW council_stopped_courses AS
SELECT s.course_id FROM council_course_stops s
 WHERE (s.cid IS NULL
    OR s.cid = (SELECT content_cid FROM courses WHERE id = s.course_id)
    OR s.cid = (SELECT content_cid FROM catalog WHERE course_id = s.course_id))
   AND NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.course_id = s.course_id)
   AND NOT EXISTS (SELECT 1 FROM courses c JOIN local_identity i ON i.stake_address = c.author_address
                    WHERE i.id = 1 AND c.id = s.course_id);
```

Triggers: `chat_message_search_delete`, `chat_message_search_insert`, `chat_message_search_update`, `completion_request_existing_journal`, `completion_request_journal_handoff`, `guardian_access_revision`, `guardian_freeze_adaptive_audience`, `guardian_freeze_attempt_audience`, `invalidate_meaning_vector`, `irl_check_local_enrollment`, `irl_local_enrollment_deleted`, `keyword_catalog_delete`, `keyword_catalog_insert`, `keyword_catalog_update`, `keyword_classroom_delete`, `keyword_classroom_insert`, `keyword_classroom_update`, `keyword_course_delete`, `keyword_course_insert`, `keyword_course_update`, `keyword_document_delete`, `keyword_document_insert`, `keyword_document_update`, `keyword_skill_delete`, `keyword_skill_insert`, `keyword_skill_update`, `package_element_never_graded`, `package_element_never_skill_tagged`, `package_element_no_grading_insert`, `package_element_no_grading_update`, `reading_position_on_completed_insert`, `reading_position_on_completed_update`, `snapshot_submission_checkpoint`.

---

## Entity relationships

Every foreign key in the baseline, parent to child.

```mermaid
erDiagram
    applications ||--o{ application_rounds : application_id
    applications ||--o{ application_shares : application_id
    applications ||--o{ application_tokens : application_id
    role_assessments ||--o{ assessment_attempts : role_assessment_id
    question_banks ||--o{ assessment_attempts : bank_id
    assessment_items ||--o{ assessment_item_probes : item_id
    assessment_items ||--o{ assessment_item_skills : item_id
    question_banks ||--o{ assessment_items : bank_id
    assessment_attempts ||--o{ assessment_probes : attempt_id
    assessment_attempts ||--o{ attempt_items : attempt_id
    chain_submissions ||--o{ chain_submission_history : network
    chain_submissions ||--o{ chain_submission_history : operation_kind
    chain_submissions ||--o{ chain_submission_history : operation_id
    chain_submissions ||--o{ chain_submission_members : network
    chain_submissions ||--o{ chain_submission_members : operation_kind
    chain_submissions ||--o{ chain_submission_members : operation_id
    chat_messages ||--o{ chat_artifacts : message_id
    chat_threads ||--o{ chat_artifacts : thread_id
    chat_threads ||--o{ chat_bindings : thread_id
    chat_messages ||--o{ chat_messages : reply_to
    chat_threads ||--o{ chat_messages : thread_id
    chat_practice_items ||--o{ chat_practice_attempts : item_id
    chat_messages ||--o{ chat_practice_items : message_id
    chat_threads ||--o{ chat_practice_items : thread_id
    chat_snapshots ||--o{ chat_runs : snapshot_id
    chat_messages ||--o{ chat_runs : assistant_message_id
    chat_messages ||--o{ chat_runs : user_message_id
    chat_threads ||--o{ chat_runs : thread_id
    chat_excerpts ||--o{ chat_snapshot_excerpts : hash
    chat_snapshots ||--o{ chat_snapshot_excerpts : snapshot_id
    chat_threads ||--o{ chat_snapshots : thread_id
    classroom_channels ||--o{ classroom_calls : channel_id
    classrooms ||--o{ classroom_calls : classroom_id
    classrooms ||--o{ classroom_channels : classroom_id
    classrooms ||--o{ classroom_group_keys : classroom_id
    classrooms ||--o{ classroom_join_requests : classroom_id
    classrooms ||--o{ classroom_member_events : classroom_id
    classrooms ||--o{ classroom_members : classroom_id
    classroom_channels ||--o{ classroom_messages : channel_id
    classrooms ||--o{ classroom_outbox : classroom_id
    package_attempts ||--o{ cmi5_sessions : attempt_id
    package_attempts ||--o{ cmi5_statements : attempt_id
    enrollments ||--o{ completion_claims : enrollment_id
    completion_claims ||--o{ completion_witness_requests : claim_id
    councils ||--o{ council_cases : council_id
    councils ||--o{ council_records : council_id
    courses ||--o{ course_chapters : course_id
    completion_claims ||--o{ course_completion_endorsements : claim_id
    course_chapters ||--o{ course_elements : chapter_id
    course_elements ||--o{ course_lesson_feedback : element_id
    courses ||--o{ course_lesson_feedback : course_id
    enrollments ||--o{ course_lesson_feedback : enrollment_id
    course_prints ||--o{ course_marks : print_id
    course_elements ||--o{ course_notes : element_id
    course_chapters ||--o{ course_notes : chapter_id
    enrollments ||--o{ course_notes : enrollment_id
    courses ||--o{ course_prints : course_id
    courses ||--o{ course_staff_grants : course_id
    courses ||--o{ course_staff_handoffs : course_id
    courses ||--o{ course_staff_lists : course_id
    courses ||--o{ course_tutor_policies : course_id
    anchor_batches ||--o{ credential_anchors : batch_id
    credentials ||--o{ credential_anchors : credential_id
    subject_fields ||--o{ demo_opinion_examples : subject_field_id
    subject_fields ||--o{ developer_discussion_drafts : subject_field_id
    subject_fields ||--o{ discussion_items : subject_field_id
    discussion_items ||--o{ discussion_reports : item_id
    discussion_items ||--o{ discussion_votes : item_id
    course_elements ||--o{ element_progress : element_id
    enrollments ||--o{ element_progress : enrollment_id
    skills ||--o{ element_skill_tags : skill_id
    course_elements ||--o{ element_skill_tags : element_id
    enrollments ||--o{ element_submissions : enrollment_id
    course_elements ||--o{ element_submissions : element_id
    enrollments ||--o{ enrollment_bookmarks : id
    courses ||--o{ enrollments : course_id
    family_activities ||--o{ family_activity_participants : activity_id
    guardian_links ||--o{ guardian_activity_items : link_id
    guardian_links ||--o{ guardian_activity_rows : link_id
    guardian_links ||--o{ guardian_approval_deliveries : link_id
    guardian_approval_requests ||--o{ guardian_approval_deliveries : request_id
    guardian_links ||--o{ guardian_assessment_disclosures : link_id
    guardian_links ||--o{ guardian_child_identities : link_id
    family_activities ||--o{ guardian_observations : activity_id
    guardian_links ||--o{ guardian_outbox : link_id
    guardian_links ||--o{ guardian_shares : link_id
    guardian_links ||--o{ guardian_ward_requests : link_id
    applications ||--o{ hiring_messages : application_id
    integrity_snapshots ||--o{ integrity_evidence : snapshot_id
    integrity_sessions ||--o{ integrity_evidence : session_id
    integrity_sessions ||--o{ integrity_evidence_consent : session_id
    integrity_sessions ||--o{ integrity_observed_items : session_id
    enrollments ||--o{ integrity_sessions : enrollment_id
    integrity_sessions ||--o{ integrity_snapshots : session_id
    integrity_sessions ||--o{ integrity_verifications : session_id
    interview_sessions ||--o{ interview_criteria : session_id
    applications ||--o{ interview_feedback : application_id
    interview_criteria ||--o{ interview_followups : criterion_id
    interview_transcript_segments ||--o{ interview_followups : source_segment_id
    interview_sessions ||--o{ interview_followups : session_id
    integrity_sessions ||--o{ interview_integrity_reports : integrity_session_id
    interview_sessions ||--o{ interview_notes : session_id
    interview_sessions ||--o{ interview_participants : session_id
    integrity_sessions ||--o{ interview_sessions : integrity_session_id
    role_assessments ||--o{ interview_sessions : role_assessment_id
    interview_participants ||--o{ interview_transcript_segments : participant_id
    interview_sessions ||--o{ interview_transcript_segments : session_id
    irl_attempts ||--o{ irl_attempts : revision_of_attempt_id
    course_elements ||--o{ irl_attempts : element_id
    irl_incoming ||--o{ irl_chunks : id
    irl_incoming ||--o{ irl_chunks : revision
    irl_attempts ||--o{ irl_evidence_revisions : attempt_id
    irl_attempts ||--o{ irl_feedback_delivery : attempt_id
    irl_attempts ||--o{ irl_learner_outcomes : attempt_id
    notifications ||--o{ irl_notification_events : id
    irl_evidence_revisions ||--o{ irl_private_files : attempt_id
    irl_evidence_revisions ||--o{ irl_private_files : revision
    irl_attempts ||--o{ irl_review_drafts : attempt_id
    irl_attempts ||--o{ irl_review_notes : attempt_id
    irl_attempts ||--o{ irl_review_observations : attempt_id
    irl_attempts ||--o{ irl_review_resolutions : attempt_id
    irl_remote_drafts ||--o{ irl_reviewer_chunks : course
    irl_remote_drafts ||--o{ irl_reviewer_chunks : attempt
    irl_remote_drafts ||--o{ irl_reviewer_chunks : reviewer
    irl_attempts ||--o{ irl_staff_decisions : attempt_id
    chat_messages ||--o{ learning_memory : source_message_id
    chat_threads ||--o{ learning_memory : thread_id
    learning_records ||--o{ learning_record_outbox : record_id
    keyword_documents ||--o{ meaning_vectors : document_id
    applications ||--o{ no_show_reports : application_id
    subject_fields ||--o{ opinions : subject_field_id
    guardian_approval_requests ||--o{ org_grant_requests : request_id
    package_attempts ||--o{ package_activity_state : attempt_id
    packages ||--o{ package_attempts : package_hash
    course_elements ||--o{ package_attempts : element_id
    enrollments ||--o{ package_attempts : enrollment_id
    package_attempts ||--o{ package_sequencing_state : attempt_id
    plugin_installed ||--o{ plugin_dependencies : plugin_cid
    course_elements ||--o{ reading_positions : element_id
    courses ||--o{ reading_positions : course_id
    record_destination_requests ||--o{ record_destination_request_secrets : request_id
    guardian_approval_requests ||--o{ record_destination_requests : request_id
    record_destinations ||--o{ record_destination_secrets : recipient_id
    record_recipients ||--o{ record_destinations : recipient_id
    skills ||--o{ reputation_assertions : skill_id
    reputation_snapshots ||--o{ reputation_snapshot_inputs : snapshot_id
    credentials ||--o{ reputation_snapshots : credential_id
    courses ||--o{ role_assessments : course_id
    organizations ||--o{ role_assessments : org_id
    guardian_links ||--o{ safety_contacts : link_id
    guardian_links ||--o{ safety_family_availability : link_id
    guardian_links ||--o{ safety_help_requests : link_id
    safety_contacts ||--o{ safety_help_requests : contact_id
    skills ||--o{ skill_prerequisites : prerequisite_id
    skills ||--o{ skill_prerequisites : skill_id
    skills ||--o{ skill_relations : related_skill_id
    skills ||--o{ skill_relations : skill_id
    subjects ||--o{ skills : subject_id
    course_elements ||--o{ studio_tutor_threads : element_id
    courses ||--o{ studio_tutor_threads : course_id
    course_elements ||--o{ studio_videos : kept_element_id
    course_elements ||--o{ studio_videos : element_id
    subject_fields ||--o{ subjects : subject_field_id
    devices ||--o{ sync_state : device_id
    guardian_links ||--o{ tutor_room_approvals : link_id
    cmi5_statements ||--o{ unit_statement_outbox : statement_id
    course_elements ||--o{ video_chapters : element_id
```
