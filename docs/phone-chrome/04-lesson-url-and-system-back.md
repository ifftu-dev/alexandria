# The lesson in the URL, and system Back

Triage: done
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

- [x] Desktop UI: entering the player from the course page and pressing Next twice leaves the URL naming the third lesson; history Back from any lesson lands on the course page in one step.
- [x] Opening the player with `?element=` naming a lesson opens that lesson; the arrow keys change lesson and update the URL.
- [x] Desktop UI with the back-button listener stubbed in the fixture: a listener exists only while a sheet is open; firing it closes that sheet and leaves the URL unchanged; closing the sheet removes the listener.
- [x] In a call, firing the back-button listener opens the leave confirmation, and cancelling keeps the call.
- [x] Android emulator: system Back closes an open outline sheet, then from a lesson lands on the course page; noted in the ticket Notes.
- [x] `vue-tsc` and the desktop UI suite pass.

## Notes

### 2026-12-05

- `1cb354c8` replaces the current player history entry on selection, including the first lesson. The browser test first reached Merge sort with an unqualified URL. In Chromium and WebKit, Next twice now names the third lesson, and one history Back restores the course overview. Opening a link to the second lesson and using both arrow keys preserves the other query parameters.
- `c94a0bb1` gives Android one native Back listener while a lesson sheet is open. The fixture initially found zero listeners with the outline visible. It now checks the outline, chat and tutor individually, checks the address after Back, and checks that closing the outline with its own button releases the listener. `11896e1b` keeps dispatch compatible with the project's WebView target.
- `f69beedf` shares the tutoring leave confirmation across the four live call roles. Interviewer and panel controls previously ended an interview immediately. Back and the visible end button now ask before ending it. In the fixture, all four calls initially lacked a Back listener. Each now stays open after choosing Stay. All 14 new browser cases passed across Chromium and WebKit using fixture data.
- `7c3db8c0` opens the first lesson explicitly in the existing motion and chapter-sheet fixtures.
- The Android 16 emulator was claimed by the safe-area ticket's device session. Native system Back and its animation still need a device pass. Enter from the course overview, open the outline and press system Back twice. The outline should close first, then the course overview should return.
- The complete fixture suite passed with `npm run test:desktop-ui -- --workers=3 --timeout=90000 --retries=1`, with reports and results on the external build volume. Of 976 cases, 972 passed on their first attempt and four were skipped. The run included both browsers and the performance project.
- `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `bash scripts/check-docs.sh` passed. `npm test -- --maxWorkers=2 --testTimeout=30000 --hookTimeout=30000` passed all 1,220 tests.

### 2026-12-06

- Native Android check passed on the Android 16 emulator (WebView 133, gesture navigation, tall cutout), using a debug build of `6602cc5d` on the safe-area branch, which contains the integration tip `43faa884`. The seeded algorithms course was opened from its overview with Continue Learning, then Next was pressed. The address named the second lesson and the history length stayed at 8. The outline opened. The first system Back closed it, the player stayed on the same lesson and the address did not change. The second system Back returned to the course overview. The history length was still 8.
