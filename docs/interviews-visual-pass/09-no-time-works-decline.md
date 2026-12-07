# "None of these work" on the wire and in Cloud's store

Triage: done
Type: task
Repos: both
Part of: docs/interviews-visual-pass-spec.md

Spec: Implementation Decisions → Lists and the candidate's Interviews page ("None of these work"); Further Notes (steps 3 and 8 change what travels); Testing Decisions → Rust command tests, Cloud HTTP integration tests.

## What to build

One wire change that the app and Cloud make together. No screens change here: the candidate's button is ticket 10 and the console's display is ticket 13.

- **Wire.** The signed interview response (`InterviewResponse` in the app's `commands/hiring.rs` and in Cloud's `src/hiring.rs`) gains an optional decline reason with the one value "no time works". It is valid only on a decline, and a decline carrying it requires a non-empty note. The response format version (`FORMAT`) advances in both copies together; both copies keep refusing unknown fields, and an unknown reason value is refused.
- **App.** The command that answers an invitation can send a decline with this reason and its note, signed as today.
- **Cloud.** Stores the answer as declined with its reason and note (a new migration), returns both on the interview's console API, and refuses the reason without a note. An ordinary decline is stored and returned exactly as today. A new invitation is a new interview record; nothing reopens the old one.
- Merge the app and Cloud pull requests together, since both sides must speak the same format version.
- Propose matching edits to Cloud's organisations guide (the response format) and wait for the owner's go-ahead.

## Acceptance criteria

- [x] App Rust tests: a signed "None of these work" response verifies; a response with an unknown reason, with the reason on an accept, or with the reason and no note is refused; an ordinary decline is unchanged.
- [x] Cloud unit tests in `src/hiring.rs`: the same refusals and acceptances against Cloud's copy, and the app's signed bytes verify in Cloud (shared vector or matching fixture).
- [x] Cloud HTTP integration tests beside `tests/hiring.rs`: a decline with the reason is stored as declined with its reason and note and is returned to the console; the same decline without a note is refused; an ordinary decline is stored and returned as before.
- [x] App: `cargo fmt --check`, `cargo clippy -- -D warnings`, the hiring tests, `npm run check:tauri-commands` if the command signature changed, and the iOS `cargo check` with `--features tutoring-video-ios` pass.
- [x] Cloud: `cargo fmt --check`, `cargo clippy -- -D warnings` and the HTTP integration suite against Postgres pass.

## Notes

2026-12-05. Built in both repos; merge the app and Cloud pull requests together.

**For tickets 10 and 13: the field, values and stored shape.**

- Wire: `InterviewResponse` (app `src-tauri/src/commands/hiring.rs`, Cloud `src/hiring.rs`) has an optional `decline_reason`. Its only value is the string `"no_time_works"` (Rust `DeclineReason::NoTimeWorks`). The field is left out of the JSON when absent, so an ordinary decline signs the same fields as before. `FORMAT` is now `alexandria-hiring-response/2` in both copies. It is shared with offer responses. Both copies refuse unknown fields, unknown reason values, the reason on an accept, and the reason without a non-blank note (2000-character cap). Version 1 is refused.
- App command (ticket 10): `hiring_interview_respond` takes an optional `declineReason: 'no_time_works'` next to `decision: 'decline'` and a required `note`. Its other arguments are unchanged. The note is trimmed and a blank one counts as missing. The local `HiringRecord` has no new column. The reason is in `payload_json`, the stored signed response, at `response.decline_reason`.
- Cloud store: migration `0072_interview_decline_reason.sql` adds `interviews.decline_reason TEXT` (NULL or `'no_time_works'`) and `interviews.decline_note TEXT`. A check constraint allows a reason only on `status = 'declined'` with a note. The row's status stays `declined`, and a new invitation is a new row.
- Cloud console API (ticket 13): `GET /api/interviews` and `GET /api/interviews/{id}` add `declineReason: "no_time_works"` and `declineNote: "<the signed note>"` only when the reason is set. An ordinary decline returns exactly the old fields (its note stays inside `response`). A reason without a note is refused with 400.

Commits: app `177dbca4` feat(hiring): sign requests for other interview times; Cloud `34a395d` feat(hiring): record signed requests for other interview times, `fe7dfa8` chore(hiring): move the decline reason migration to 0072. Deviation: the migration was renumbered from 0071 because the Cloud small-models stream (`t3/small-models-ticket-10`) already takes 0071.

Test evidence: the app signer test failed on the version 1 prefix before the change. Cloud verifies the app's fixed Ed25519 signature `7F6vgpMC…` with its own types. App `cargo test -p alexandria-node --lib --features personhood-lab,dev-seeding hiring`: 16 passed. Cloud full `cargo test` against fresh PostgreSQL 19 and 18 databases: 727 passed, 2 ignored, 2 failed. All the hiring, interview-panel, hosted-attempts and push suites passed.

The two failures are `ratelimit::a_scan_of_the_public_index_is_cut_off` and `ratelimit::a_caller_cannot_escape_their_bucket_by_forging_a_header` (500 where 429 is expected). The same two fail on the Cloud integration tip `a7f8c1a` without this ticket's commits, so they existed before this ticket. That suite uses no database and depends on timing. The earlier run's `idempotency` failure did not come back in any run here, and idempotency passes on the integration tip.

App checks: `cargo fmt --check`; `cargo clippy --workspace --exclude moq-media --exclude live --exclude iroh-moq --all-targets --features personhood-lab,dev-seeding -- -D warnings`; `cargo check -p alexandria-node --target aarch64-apple-ios --features tutoring-video-ios`; `npm run check:tauri-commands`; `scripts/check-docs.sh` all pass. Cloud checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `scripts/check-docs.sh` pass. The Cloud box is ticked because every database-backed suite passed. The two ratelimit failures above existed before this ticket.

Not run locally: app `tutoring-video` builds (Homebrew ffmpeg 9.1), so app Clippy excluded the video crates `moq-media`, `live` and `iroh-moq`.

Proposed, awaiting owner go-ahead (not made): in Cloud `docs/assessment-exchange.md`, which is where the response format is described (not `organisations.md`), change `alexandria-hiring-response/1` to `/2`. Also add that a decline may carry `decline_reason: "no_time_works"` with a required note, and that the console returns `declineReason`/`declineNote`.
