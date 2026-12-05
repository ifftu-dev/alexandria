# The lesson in the URL, and system Back

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/03-player-header-and-footer.md

Spec: Lesson player (history entries, no swipe, arrow keys, Android Back); Testing Decisions → Desktop UI suite, Manual device checklist.

## What to build

- Changing lesson in `Player.vue` replaces the current history entry with one that names the lesson (`?element=`), so the URL always identifies the lesson and Back leaves the player in one step. Entering with a lesson in the URL keeps opening that lesson.
- No swipe between lessons. Left and Right arrow keys keep working.
- On Android, system Back (the Tauri API's `onBackButtonPress`) closes an open sheet first: the outline, chat or tutor sheet. The handler is registered only while a sheet is open, so with none open the default history Back leaves the player and the system's own back animation runs elsewhere.
- In a call (tutoring, interview candidate, interviewer, panel), system Back asks before leaving through the existing leave confirmation. The visible Leave control stays; iOS relies on it.

## Acceptance criteria

- [ ] Desktop UI: entering the player from the course page and pressing Next twice leaves the URL naming the third lesson; history Back from any lesson lands on the course page in one step.
- [ ] Opening the player with `?element=` naming a lesson opens that lesson; the arrow keys change lesson and update the URL.
- [ ] Desktop UI with the back-button listener stubbed in the fixture: a listener exists only while a sheet is open; firing it closes that sheet and leaves the URL unchanged; closing the sheet removes the listener.
- [ ] In a call, firing the back-button listener opens the leave confirmation, and cancelling keeps the call.
- [ ] Android emulator: system Back closes an open outline sheet, then from a lesson lands on the course page; noted in the ticket Notes.
- [ ] `vue-tsc` and the desktop UI suite pass.
