# 05 Private authenticated cross-peer delivery for submissions, attachments, and feedback

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/01-course-staff-grants-and-permissions.md, alexandria/docs/instructor-submissions-and-review/03-durable-offline-submission-and-receipts.md, alexandria/docs/instructor-submissions-and-review/04-review-lifecycle-claims-revisions-and-conflicts.md

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Make receipt truthful in both directions; Protect private work on public and private courses alike), *Testing Decisions*, stories 13, 14, 15, 18, 20, 25, 28, 29, 37.

## What to build

Learner submissions, original attachments, staff claims/decisions, and learner feedback travel privately and reliably between distinct learner, TA, and author nodes over a signed libp2p protocol—never via public gossip, public content discovery, or unauthenticated blob serving.

- Add a signed libp2p CBOR `request_response` protocol (modeled on `p2p/vc_fetch.rs` and dispatched through profile-fenced `p2p/inbound.rs`) authenticating every message with the sender's Ed25519 DID signature and checking course staff grants / attempt ownership before reading or mutating state.
- Implement resumable, chunked, integrity-checked (BLAKE3) attachment transfer paired with attempt submission:
  - Staff cannot open an attempt as received while attachment chunks are incomplete (learner sees `Sending attachment` until full verification and acknowledgment).
  - Re-sending or re-acknowledging the same attempt/chunk/decision is strictly idempotent (one attempt, one allowance charge, one decision).
  - Attachments are stored privately per profile/course and are never announced on `ContentDiscovery` or served via unauthenticated `iroh-blobs`.
- Implement staff-to-staff and staff-to-learner sync for claims, revision requests, escalations, conflicts, and final grade releases (with private staff notes stripped before any learner-bound payload is built), plus delivery receipts tracked separately from the reviewer's local save.
- Emit actionable local notifications addressed only to the participant who owns the next step (course queue for new submission, assigned TA on claim/revision resubmit, author on escalation/conflict, learner on revision request or grade release) without broadcasting private work.

## Acceptance criteria

- [x] Two-node loopback integration tests (real Ed25519 identities, separate SQLite profile stores, production libp2p swarm handlers) prove a full learner → staff → learner round trip including original attachment integrity.
- [x] Deterministic fault tests verify: offline submit + DB restart + reconnect succeeds; partial attachment transfer withholds the attempt from staff until complete; dropped acknowledgments and duplicate retries produce exactly one attempt and one allowance charge.
- [x] Security tests verify: an unrelated learner and staff of another course are denied on every RPC; a removed TA's queued decision is rejected on reconnect; learner-bound feedback payloads never contain private staff notes; attachments are absent from public `ContentDiscovery`.
- [x] Notifications target only the next owner on each handoff.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, and Rust P2P/integration tests pass.

## Verification

2026-12-06 — The private-delivery tests and the three-profile journey passed on real loopback peers. They checked delayed receipt, withheld partial evidence, duplicate retries, original bytes, restricted RPCs, targeted notifications, conflict history and a queued decision after revocation.
