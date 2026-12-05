# Real-device pass with a live call

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/03-call-shell-on-phones.md, docs/interviews-visual-pass/04-candidate-and-tutoring-calls-in-the-shell.md, docs/interviews-visual-pass/05-per-person-audio-state.md, docs/interviews-visual-pass/06-shared-lobby.md, docs/interviews-visual-pass/07-own-device-consent.md

Spec: Testing Decisions → Manual device checklist; User Stories 7, 15, 17, 31, 44, 45, 47.

## What to build

Needs the owner: automation never starts a live room or a camera, so these checks run by hand on installed builds of the integration branch (a Mac, an iPhone and an Android phone). Record the build, the device and OS, and a screenshot or note per item, as desktop-ui-validation.md's native checklist does.

1. Lobby on each device: the real camera preview starts only after acting on the lobby; the microphone meter moves with speech; device choice works (the sheet on phones, the selects and "Test sound" on desktop).
2. Refuse the camera or microphone permission at the system prompt: the refused state names the right setting, "Open settings" lands there, and "Join with audio only" joins.
3. Two-device interview (interviewer on the Mac, candidate on a phone), then a panel seat taken on a phone from its join link with a live call: video both ways, the control bar always on screen, the bottom sheet's three rests, the muted badge and speaking ring following the real microphones.
4. Each person gives their own choices on their own device; the host sees them arrive; a withdrawn choice stops its capture.
5. Switch camera, microphone and speaker mid-call from More.
6. Type in chat and notes with the on-screen keyboard up: the field stays visible on iPhone and Android.
7. Safe areas: nothing under the notch, the home indicator or the Android gesture bar; no app top bar or tab bar during the lobby or call.
8. Poor connection (throttle or walk out of range): the connection reads "Unstable" then "Reconnecting", and the dropped-call banner's "Rejoin call" recovers.
9. Candidate auto-join with real devices joins in the state the lobby showed, with nothing turned on by surprise.

## Acceptance criteria

- [ ] Items 1–9 pass on the Mac, an iPhone and an Android phone, with evidence recorded in a dated note on this ticket.
- [ ] Any failure is filed as a new ticket under `docs/interviews-visual-pass/` with what was seen.
