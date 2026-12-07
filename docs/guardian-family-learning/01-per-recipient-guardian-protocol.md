# Per-recipient guardian protocol, privacy schema, and multi-adult E2E verification

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md

## Work

Establish the database schema (migration 41) for the family learning and guardian access spec, replace full-row table mirroring in the guardian P2P protocol with per-recipient sanitized payloads computed on the sending device, add per-recipient pause/resume/outbox authorization rechecks and explicit one-time item sharing, and extend the guardian-link end-to-end test to verify two independently linked adults.

- Add migration `41` (`guardian_family_learning`) in `src-tauri/src/db/` creating all new family-learning, child notebook identity, planner/goals/observations, private saved questions, per-recipient disclosure/share/outbox, and child safety tables. Keep every new table out of `domain::sync::SYNCABLE_TABLES` so `guardian_tables_never_device_synced` continues to pass.
- Extend `guardian_links` to support `status = 'paused'`, `paused_at`, `resume_from`, `linked_from`, and link label (`linked_adult`), tightening `get_link_key` so active data transfers require `status = 'active'` while revocation/pause notices are handled explicitly.
- Replace `SELECT *` full-row mirroring in `src-tauri/src/p2p/guardian.rs` with per-recipient sanitized projection (`guardian_activity_items` / sealed per-link payload). Never send raw answers (`answers_json`, `submission_json`), private goals, retries, private saved questions, or unselected content. Remove full-row snapshot fallback on `Link` and `ActivityPull`.
- Start new and resumed links fresh (`linked_from` / `resume_from` watermark); never backfill pre-link or paused-interval history automatically.
- Lock per-attempt assessment disclosure terms (`guardian_assessment_disclosures`) before the first answer; changing settings affects only future attempts.
- Implement per-recipient outbound delivery queue (`guardian_outbox`) with idempotency keys: recheck recipient authorization before send, hold while uncertain, discard revoked/paused recipient copies once known while preserving authorized recipients' deliveries, and deduplicate retries to a single visible item.
- Implement per-recipient pause and resume (with notice preview payload and private optional reason that never leaves the learner's device) and explicit one-time item sharing (`ShareItem` wire request routed solely to selected recipients, leaving zero trace on other adults' links).
- Filter legacy full-row `guardian_activity_rows` on read so out-of-scope data from earlier versions cannot enter current summaries, previews, or derived suggestions.
- Expose Tauri commands and TypeScript mirrors for per-recipient pause/resume/preview, one-time selective share, assessment disclosure locking/preview, and sanitized recipient activity queries; regenerate `tauri-commands.ts`.

## Tests

- Extend `src-tauri/tests/guardian_e2e.rs` to a child with two independently linked adults (`adult_a`, `adult_b`) exercising push, pull, offline queue, idempotent retry, pause, offline revocation of one adult while preserving the other's delivery, resume without paused-interval backfill, selective one-adult share isolation, legacy full-row filtering, and verification of both sealed payloads and recipient stores for exact allowed content and absence of private answers/notes/traces.
- Unit tests in `src-tauri/src/p2p/guardian.rs` and `src-tauri/src/db/schema_tests.rs` (including contiguous migrations and `guardian_tables_never_device_synced`).

## Verification on 2026-12-06

Source review of `ba338767` leaves this ticket open. The two-adult test exercises real sealing, recipient stores, selective sharing and retry deduplication through protocol helpers. The following acceptance cases still need fixes and tests through the application paths.

- **Offline revocation.** The revoke command attempts one notification. Sync skips revoked links, and the ward sends queued payloads using its local link status. An `Unauthorized` response discards only the attempted row. Confirm current access before draining on reconnect and persist revocations across disconnects. Test with the adult offline at revoke time, then reconnect both adults. The current test delivers the revoke directly before draining.
- **Concurrent access changes.** A prepared push can wait for the network lock while a pause or revoke commits. A pull can apply its response after local access changes. Coordinate delivery with these transitions and test a waiting push and an in-flight pull across pause, revoke and resume.
- **Older peers.** Link and pull use the previous wire protocol. An older ward responds with its full snapshot before the updated guardian discards the unknown `tables` field. Require agreement on the sanitized protocol before requesting data. Cover mixed versions in both directions.
- **Assessment terms.** The backend lock accepts an answered or graded attempt with no prior disclosure rows. An empty recipient list stores no lock. Enforce a durable audience, including an empty one, before the first answer and reject retroactive changes. Ticket 04 owns the `AssessmentRunner` preview and its call to this backend command.
- **Quiz scores.** The course player writes a completed quiz score to `element_progress`. The guardian projection sends every completed progress row, including the quiz title and score, independently of the recipient’s assessment terms. Exercise a real quiz completion with different audiences and check both sealed payloads and stores.
- **Fresh starts.** Link and resume use whole-second watermarks and accept events at the watermark, which can include work from earlier in that second. Test work on either side of the same-second boundary and check the resumed adult’s store after the normal notice and sync cycle.
- **Legacy reads.** Legacy submission rows expose scores and plugin feedback without per-attempt audience evidence. The current test expects a pre-link legacy score in the result. Exclude these outcomes from current summaries unless permitted for that recipient.

## Notes

2026-12-06 — Closed after `a294dd29` addressed the findings above. The fix rechecks each recipient’s access at delivery, requires the sanitized protocol, enforces assessment disclosure before answering, and filters quiz scores and legacy outcomes by audience. Link and resume boundaries exclude earlier activity. The implementer reported that 129 Rust tests passed, including five guardian end-to-end tests, and that Clippy passed with the CI-pinned toolchain.
