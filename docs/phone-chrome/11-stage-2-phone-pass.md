# Stage 2 real-phone pass

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/06-stage-1-phone-pass.md, docs/phone-chrome/07-reading-mode.md, docs/phone-chrome/08-resume-last-lesson.md, docs/phone-chrome/09-reading-position.md, docs/phone-chrome/10-haptics.md

Spec: Testing Decisions → Manual device checklist.

## What to build

Needs the owner. Run a build of the stage 2 integration branch on a notched iPhone and an Android phone, after the simulator and emulator checks. Anything that fails becomes a new ticket under this spec; stage 2 merges when the list is clear.

## Acceptance criteria

- [ ] Reading mode in a text lesson in portrait and landscape: bars hide on reading down, return on tap, scroll up and the end of the lesson; the keyboard over a note field keeps them shown.
- [ ] Resume: a course reopens at the last lesson after switching between two paired devices, and at the reading position on the same device.
- [ ] Haptics on both phones: completion and tab change are felt; the switch silences them; with the system haptics setting off nothing is felt.
- [ ] Stage 2 pull request merged.
