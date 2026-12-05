# Each person gives their own choices on their own device

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/04-candidate-and-tutoring-calls-in-the-shell.md, docs/interviews-visual-pass/05-per-person-audio-state.md, docs/interviews-visual-pass/06-shared-lobby.md

Spec: Implementation Decisions → Consent; Lobby (consent rows, auto-join needing answered choices); Call shell ("Checks on" chip, More); Further Notes (build order step 3, consent half); Testing Decisions → Rust command tests, Vitest, Desktop UI suite.

## What to build

- **Own device only.** A participant answers their choices (transcript, integrity check, camera checks, voice checks) in their own lobby. The answer travels to the others as one new message kind on the call's encrypted room channel, signed by the sending device the way the interview signal feed is, and each host records it against the matching participant. A choice is accepted only from that participant's own device.
- **Capabilities follow the record.** A capability for a participant stays off until their answer is recorded; a remote participant's answers apply from the moment they arrive. Start is enabled once the interviewer's own choices are made, and its waiting reason names whose choices are outstanding.
- **Status only for the host.** The interviewer's and panelist's lobby and People panel show one row per participant, each choice as answered, declined or not answered yet. They cannot answer for a remote participant.
- **In-person hand-over.** A participant with no device of their own in the call answers in a hand-over step on the interviewer's device. The stored consent gains a provenance field recording where each choice was given (own device or hand-over).
- **Change or withdraw.** During the call a participant changes a choice from the "Checks on" chip or More; the change is sent and recorded the same way, and a withdrawn choice stops further capture.
- **Auto-join** (ticket 06) waits for the candidate's choices to be answered under this model.
- Every device in a call must understand the new message kind, so it ships in one app release; pre-launch data needs no migration path beyond the schema change itself.
- Translate consent wording first when ticket 14 runs; here, new strings go into the English catalogs.
- Propose matching edits to interview-assistant.md (consent), sentinel.md and the database schema guide, and wait for the owner's go-ahead.

## Acceptance criteria

- [ ] Rust command tests (in-memory database plus migrations, in the style of `transcript_requires_active_participant_consent`): a choice is recorded only for the participant whose device sent it, and one sent for another participant is refused; a capability stays off until that participant's choice exists; a withdrawn choice stops further capture; provenance is stored for own-device and hand-over answers.
- [ ] Rust: the new room channel message round-trips, a message with a bad signature or from a node bound to a different participant is dropped, and it does not collide with the signal feed, chat or captions.
- [ ] Vitest, `Session.test.ts`: the host sees answered, declined and not-answered-yet per participant and has no control that answers for a remote participant; Start is enabled once the interviewer's own choices are made. Existing cases stay green.
- [ ] Vitest, `CandidateRoom.test.ts`: the candidate's own choices are sent from the lobby; auto-join waits for them. Existing cases stay green.
- [ ] Desktop UI (call fixture, extended so the fake room channel delivers consent messages): a choice arriving for a fake participant updates that participant's row only; the candidate's "Checks on" chip offers change and withdraw.
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings`, the interview and tutoring tests, the iOS `cargo check` with `--features tutoring-video-ios`, `npm run check:tauri-commands`, `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.
