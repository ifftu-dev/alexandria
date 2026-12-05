# Stage 1 real-phone pass

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/01-full-screen-task-routes.md, docs/phone-chrome/02-phone-top-bar.md, docs/phone-chrome/03-player-header-and-footer.md, docs/phone-chrome/04-lesson-url-and-system-back.md, docs/phone-chrome/05-android-safe-area-insets.md

Spec: Testing Decisions → Manual device checklist; Further Notes.

## What to build

Needs the owner. Run a build of the stage 1 integration branch on a notched iPhone and an Android phone, after the simulator and emulator checks in tickets 04 and 05. Check the three figures most likely to differ on a device first. Anything that fails becomes a new ticket under this spec; stage 1 merges when the list is clear.

## Acceptance criteria

- [ ] The live-call height, the tutor entry against Next, and the search overlay's top edge under the Dynamic Island look right.
- [ ] Safe areas on the iPhone, and on the Android phone with gesture and with three-button navigation, in portrait and landscape.
- [ ] Top bar targets, Back placement and the avatar menu on both phones, light and dark.
- [ ] Android system Back: closes a sheet, leaves a lesson to the course page, asks before leaving a call; the system back animation still plays elsewhere.
- [ ] The keyboard over a note or answer field in a lesson leaves the footer usable.
- [ ] Stage 1 pull request merged.
